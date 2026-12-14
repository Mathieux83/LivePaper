<#
.SYNOPSIS
  Identifie quel thread de LivePaper consomme du CPU, avec son nom.

.DESCRIPTION
  Version renforcee du diagnostic P3-00. Par rapport a la premiere version :
  - le nom de chaque thread est lu via GetThreadDescription : les workers
    Rust nommes (livepaper-thumbnails, livepaper-folder-watch,
    livepaper-window-behavior, livepaper-tray-commands, livepaper-diag)
    sont identifies directement, sans passer par l'adresse de demarrage
    (partagee par tous les threads Rust et souvent a 0 via Get-Process) ;
  - l'etat reel des fenetres du processus est affiche (visible / masquee /
    minimisee), pour distinguer un masquage tray (croix) d'une simple
    minimisation, qui ne suivent pas le meme chemin dans le code ;
  - le contexte de configuration est affiche (rotation, comportements
    plein ecran / maximise, taille de bibliotheque, dossiers surveilles,
    extension du fond selectionne) ;
  - la serie d'echantillons CPU du processus (toutes les 500 ms) est
    affichee : plate a un coeur = boucle, decroissante = file de travail ;
  - les dernieres lignes de diag.log sont affichees si le fichier existe
    (compteurs internes retires le 14/12/2026, P3-00 clos : un diag.log
    present date donc d un ancien build instrumente) ;
  - un fichier JSON complet est ecrit a cote du script ;
  - avec -WaitForSymptom, le script attend que le processus depasse un
    demi-coeur avant de mesurer : utile quand le symptome est intermittent,
    on peut declencher le masquage pendant l'attente.

.EXEMPLE
  .\Tools\diag-threads.ps1
  .\Tools\diag-threads.ps1 -Seconds 20
  .\Tools\diag-threads.ps1 -WaitForSymptom
#>
param(
    [int]$Seconds = 10,
    [switch]$WaitForSymptom,
    [int]$WaitTimeoutSec = 120
)

$ErrorActionPreference = 'Stop'
$instances = @(Get-Process livepaper -ErrorAction SilentlyContinue)
if ($instances.Count -eq 0) { throw "livepaper.exe introuvable : lance LivePaper avant de diagnostiquer." }
if ($instances.Count -gt 1) {
    Write-Host "ATTENTION : $($instances.Count) instances de LivePaper en cours :"
    foreach ($inst in $instances) {
        $instPath = ''
        try { $instPath = $inst.MainModule.FileName } catch { $instPath = '?' }
        Write-Host ("  PID {0} demarre {1} : {2}" -f $inst.Id, $inst.StartTime, $instPath)
    }
    Write-Host "La plus recente est mesuree ; quitte les autres via le tray pour un diagnostic propre."
}
$app = $instances | Sort-Object StartTime -Descending | Select-Object -First 1
$cores = [Environment]::ProcessorCount
$exePath = ''
try { $exePath = $app.MainModule.FileName } catch { $exePath = '?' }
Write-Host ("Processus mesure : PID {0}, demarre {1}, {2}" -f $app.Id, $app.StartTime, $exePath)

if (-not ('LivePaperDiag.Native' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

namespace LivePaperDiag
{
    public static class Native
    {
        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern IntPtr OpenThread(uint dwDesiredAccess, bool bInheritHandle, uint dwThreadId);

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern int GetThreadDescription(IntPtr hThread, out IntPtr ppszThreadDescription);

        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern IntPtr LocalFree(IntPtr hMem);

        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern bool CloseHandle(IntPtr hObject);

        [DllImport("user32.dll")]
        private static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);

        [DllImport("user32.dll", SetLastError = true)]
        private static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);

        [DllImport("user32.dll")]
        private static extern bool IsWindowVisible(IntPtr hWnd);

        [DllImport("user32.dll")]
        private static extern bool IsIconic(IntPtr hWnd);

        [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern int GetWindowTextW(IntPtr hWnd, StringBuilder lpString, int nMaxCount);

        [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern int GetClassNameW(IntPtr hWnd, StringBuilder lpClassName, int nMaxCount);

        private delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

        private const uint THREAD_QUERY_LIMITED_INFORMATION = 0x0800;

        public static string GetThreadName(uint threadId)
        {
            IntPtr handle = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, false, threadId);
            if (handle == IntPtr.Zero) { return ""; }
            try
            {
                IntPtr namePtr;
                int hr = GetThreadDescription(handle, out namePtr);
                if (hr != 0 || namePtr == IntPtr.Zero) { return ""; }
                try { return Marshal.PtrToStringUni(namePtr) ?? ""; }
                finally { LocalFree(namePtr); }
            }
            catch { return ""; }
            finally { CloseHandle(handle); }
        }

        public static string[] GetProcessWindows(uint processId)
        {
            var lines = new List<string>();
            EnumWindows(delegate (IntPtr hWnd, IntPtr lParam)
            {
                uint pid;
                GetWindowThreadProcessId(hWnd, out pid);
                if (pid != processId) { return true; }
                var title = new StringBuilder(256);
                GetWindowTextW(hWnd, title, title.Capacity);
                var cls = new StringBuilder(256);
                GetClassNameW(hWnd, cls, cls.Capacity);
                lines.Add(string.Format(
                    "hwnd=0x{0:X} titre='{1}' classe='{2}' visible={3} minimisee={4}",
                    hWnd.ToInt64(), title.ToString(), cls.ToString(),
                    IsWindowVisible(hWnd), IsIconic(hWnd)));
                return true;
            }, IntPtr.Zero);
            return lines.ToArray();
        }
    }
}
'@
}

function Get-ThreadNameSafe([int]$ThreadId) {
    try { return [LivePaperDiag.Native]::GetThreadName([uint32]$ThreadId) } catch { return '' }
}

function Get-ModuleName([int64]$Address, $Modules) {
    foreach ($module in $Modules) {
        $base = $module.BaseAddress.ToInt64()
        if ($Address -ge $base -and $Address -lt ($base + $module.ModuleMemorySize)) {
            return $module.ModuleName
        }
    }
    return '?'
}

function Get-ProcessCpuSeconds {
    $p = Get-Process -Id $app.Id -ErrorAction SilentlyContinue
    if (-not $p) { return $null }
    return $p.TotalProcessorTime.TotalSeconds
}

function Get-WindowState {
    # Etat de la fenetre principale (titre LivePaper) : visible, minimisee ou masquee (tray).
    try {
        foreach ($line in [LivePaperDiag.Native]::GetProcessWindows([uint32]$app.Id)) {
            if ($line -match "titre='LivePaper'") {
                if ($line -match 'minimisee=True') { return 'minimisee' }
                if ($line -match 'visible=True') { return 'visible' }
                return 'masquee (tray)'
            }
        }
    } catch { return 'inconnu' }
    return 'masquee (tray)'
}

# --- Contexte : fenetres et configuration -------------------------------
Write-Host "== Fenetres du processus =="
try {
    foreach ($line in [LivePaperDiag.Native]::GetProcessWindows([uint32]$app.Id)) {
        Write-Host "  $line"
    }
} catch { Write-Host "  (lecture des fenetres impossible : $($_.Exception.Message))" }

$configPath = Join-Path $env:APPDATA 'LivePaper\config.json'
$configInfo = $null
if (Test-Path $configPath) {
    try {
        $cfg = Get-Content $configPath -Raw | ConvertFrom-Json
        $selectedExt = ''
        if ($cfg.selected) { $selectedExt = [IO.Path]::GetExtension([string]$cfg.selected) }
        $configInfo = [pscustomobject]@{
            bibliotheque       = @($cfg.library | Where-Object { $_ }).Count
            dossiers_surveilles = @($cfg.watched_folders | Where-Object { $_ }).Count
            rotation_minutes   = $cfg.rotation_interval_minutes
            plein_ecran        = $cfg.fullscreen_behavior
            maximise           = $cfg.maximized_behavior
            fond_selectionne   = $selectedExt
        }
        Write-Host "== Configuration ($configPath) =="
        Write-Host ("  bibliotheque={0} dossiers_surveilles={1} rotation_minutes={2} plein_ecran={3} maximise={4} fond={5}" -f `
            $configInfo.bibliotheque, $configInfo.dossiers_surveilles, $configInfo.rotation_minutes, `
            $configInfo.plein_ecran, $configInfo.maximise, $configInfo.fond_selectionne)
    } catch { Write-Host "  (config illisible : $($_.Exception.Message))" }
} else {
    Write-Host "== Configuration : $configPath introuvable =="
}

# --- Attente optionnelle du symptome ------------------------------------
$symptomSeen = $false
if ($WaitForSymptom) {
    Write-Host "Attente du symptome : CPU >= 0,5 coeur pendant 2 s, fenetre masquee ou minimisee (timeout ${WaitTimeoutSec}s)."
    Write-Host "Clique la croix pour passer en tray ; la mesure demarrera toute seule quand le coeur se reveillera."
    $deadline = (Get-Date).AddSeconds($WaitTimeoutSec)
    $hotStreak = 0
    $tick = 0
    $hintShown = $false
    while ((Get-Date) -lt $deadline) {
        $t0 = Get-ProcessCpuSeconds
        if ($null -eq $t0) { throw "LivePaper s'est arrete pendant l'attente." }
        Start-Sleep -Seconds 1
        $t1 = Get-ProcessCpuSeconds
        if ($null -eq $t1) { throw "LivePaper s'est arrete pendant l'attente." }
        $tick++
        $cpuCore = $t1 - $t0
        $state = Get-WindowState
        if ($state -eq 'visible' -and -not $hintShown) {
            Write-Host "Fenetre encore visible : clique la croix pour passer en tray (le symptome se mesure fenetre masquee)."
            $hintShown = $true
        }
        if ($state -ne 'visible' -and $cpuCore -ge 0.5) { $hotStreak++ } else { $hotStreak = 0 }
        if ($tick % 5 -eq 0) {
            Write-Host ("  ... CPU {0:N2} coeur/s, fenetre {1}, attente {2}s" -f $cpuCore, $state, $tick)
        }
        if ($hotStreak -ge 2) { $symptomSeen = $true; break }
    }
    if ($symptomSeen) {
        Write-Host "Symptome detecte, mesure en cours (ne rouvre pas la fenetre)."
    } else {
        Write-Host "Symptome non observe pendant l'attente (intermittent : reessaie un cycle croix -> tray) ; mesure quand meme."
    }
}

# --- Mesure --------------------------------------------------------------
$modules = @()
try { $modules = @($app.Modules) } catch { $modules = @() }

$startById = @{}
try {
    Get-CimInstance Win32_Thread -Filter "ProcessHandle=$($app.Id)" | ForEach-Object {
        $startById[[int]$_.Handle] = [int64]$_.StartAddress
    }
} catch { $startById = @{} }

$namesById = @{}
$before = @{}
foreach ($thread in $app.Threads) {
    $before[$thread.Id] = $thread.TotalProcessorTime.TotalSeconds
    $namesById[$thread.Id] = Get-ThreadNameSafe $thread.Id
}
$procBefore = $app.TotalProcessorTime.TotalSeconds

Write-Host "Diagnostic threads : $Seconds s (ne rouvre pas la fenetre pendant la mesure)"
$samples = @()
$sampleCount = [math]::Max(1, [int]($Seconds * 2))
$lastSampleCpu = $procBefore
for ($i = 0; $i -lt $sampleCount; $i++) {
    Start-Sleep -Milliseconds 500
    $now = Get-ProcessCpuSeconds
    if ($null -eq $now) { break }
    $samples += [math]::Round((($now - $lastSampleCpu) / 0.5 / $cores) * 100, 2)
    $lastSampleCpu = $now
}

$app.Refresh()
$procDelta = $app.TotalProcessorTime.TotalSeconds - $procBefore
$procPct = [math]::Round(($procDelta / ($Seconds * $cores)) * 100, 2)
Write-Host ("Processus : {0} s CPU sur {1} s = {2}% ({3} coeurs logiques)" -f [math]::Round($procDelta, 2), $Seconds, $procPct, $cores)
Write-Host ("Echantillons app_cpu_pct (500 ms) : " + ($samples -join ', '))

$rows = foreach ($thread in $app.Threads) {
    $start = 0
    try { $start = $thread.StartAddress.ToInt64() } catch { $start = 0 }
    if ($start -eq 0 -and $startById.ContainsKey($thread.Id)) { $start = $startById[$thread.Id] }
    $delta = 0.0
    if ($before.ContainsKey($thread.Id)) {
        $delta = $thread.TotalProcessorTime.TotalSeconds - $before[$thread.Id]
    }
    $name = ''
    if ($namesById.ContainsKey($thread.Id)) { $name = $namesById[$thread.Id] }
    if (-not $name) { $name = Get-ThreadNameSafe $thread.Id }
    [pscustomobject]@{
        ThreadId    = $thread.Id
        Nom         = $name
        CpuSec      = [math]::Round($delta, 2)
        CorePct     = [math]::Round(($delta / $Seconds) * 100, 1)
        State       = $thread.ThreadState
        WaitReason  = $thread.WaitReason
        StartModule = Get-ModuleName $start $modules
        StartAddr   = ('0x{0:X}' -f $start)
    }
}

$rows | Sort-Object CpuSec -Descending | Select-Object -First 12 | Format-Table -AutoSize

Write-Host "Lecture : CpuSec proche de $Seconds = thread fautif (un coeur plein)."
Write-Host "  livepaper-thumbnails      -> worker miniatures (decodage images / frames mpv)"
Write-Host "  livepaper-folder-watch    -> surveillance des dossiers (scan toutes les 30 s)"
Write-Host "  livepaper-window-behavior -> comportements fenetres (sondage 1 s, IPC mpv)"
Write-Host "  livepaper-tray-commands   -> commandes du tray (bloque sur recv normalement)"
Write-Host "  nom vide + module livepaper.exe -> thread principal (UI egui/winit) ou thread interne"
Write-Host "  nom vide + autre module   -> thread interne de bibliotheque (winit, tray-icon, GPU...)"

# --- diag.log (ancien build instrumente, si present) --------------------
$diagLog = Join-Path $env:APPDATA 'LivePaper\diag.log'
$diagLines = @()
if (Test-Path $diagLog) {
    $diagAge = ((Get-Date) - (Get-Item $diagLog).LastWriteTime).TotalSeconds
    if ($diagAge -gt 120) {
        Write-Host ("ATTENTION : diag.log date de {0:N0} s : il vient d un ancien build instrumente (compteurs retires le 14/12/2026)." -f $diagAge)
    }
    $diagLines = @(Get-Content $diagLog -Tail 6)
    Write-Host "== diag.log (6 dernieres lignes) =="
    foreach ($line in $diagLines) { Write-Host "  $line" }
} else {
    Write-Host "diag.log absent : normal, les compteurs internes ont ete retires le 14/12/2026 (P3-00 clos)."
}
$windowStateAtMeasure = Get-WindowState
Write-Host "Etat de la fenetre pendant la mesure : $windowStateAtMeasure"

# --- JSON -----------------------------------------------------------------
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$outPath = Join-Path (Get-Location) "diag-threads-$stamp.json"
$report = [pscustomobject]@{
    generated_at   = (Get-Date).ToString('o')
    pid            = $app.Id
    exe_path       = $exePath
    process_start  = $app.StartTime.ToString('o')
    instances      = $instances.Count
    window_state   = $windowStateAtMeasure
    symptom_seen   = $symptomSeen
    seconds        = $Seconds
    cores          = $cores
    process_cpu_pct = $procPct
    samples_app_cpu_pct = $samples
    config         = $configInfo
    diag_log_tail  = $diagLines
    threads        = @($rows | Sort-Object CpuSec -Descending)
}
try {
    $report | ConvertTo-Json -Depth 5 | Set-Content -Path $outPath -Encoding UTF8
    Write-Host "Ecrit : $outPath"
} catch { Write-Host "Ecriture JSON impossible : $($_.Exception.Message)" }
