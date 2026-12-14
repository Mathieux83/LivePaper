<#
.SYNOPSIS
  Identifie quel thread de LivePaper consomme du CPU pendant N secondes.

.DESCRIPTION
  A lancer pendant que le symptome est present (fenetre en tray, CPU eleve
  dans le Gestionnaire des taches). Le script photographie le temps CPU de
  chaque thread, attend, puis affiche les deltas tries du plus chaud au plus
  froid, avec le module de l'adresse de demarrage du thread.

  Lecture :
  - un thread avec CpuSec proche de la duree (ex. 9,8 s sur 10 s) est le
    thread fautif (un coeur plein) ;
  - les threads crees par Rust partagent la meme adresse de demarrage
    (trampoline de la bibliotheque standard) : si le thread chaud partage
    son adresse avec plusieurs autres, c'est un worker (miniatures,
    comportements, surveillance de dossiers, commandes tray) ;
  - si son adresse est unique, c'est le thread principal (boucle UI).

.EXEMPLE
  .\Tools\diag-threads.ps1
  .\Tools\diag-threads.ps1 -Seconds 20
#>
param(
    [int]$Seconds = 10
)

$ErrorActionPreference = 'Stop'
$app = Get-Process livepaper -ErrorAction SilentlyContinue
if (-not $app) { throw "livepaper.exe introuvable : lance LivePaper avant de diagnostiquer." }
$cores = [Environment]::ProcessorCount

function Get-ModuleName([int64]$Address, $Modules) {
    foreach ($module in $Modules) {
        $base = $module.BaseAddress.ToInt64()
        if ($Address -ge $base -and $Address -lt ($base + $module.ModuleMemorySize)) {
            return $module.ModuleName
        }
    }
    return '?'
}

$modules = @()
try { $modules = @($app.Modules) } catch { $modules = @() }

# ProcessThread.StartAddress vaut souvent 0 ; Win32_Thread donne l'adresse reelle.
$startById = @{}
try {
    Get-CimInstance Win32_Thread -Filter "ProcessHandle=$($app.Id)" | ForEach-Object {
        $startById[[int]$_.Handle] = [int64]$_.StartAddress
    }
} catch { $startById = @{} }

$before = @{}
foreach ($thread in $app.Threads) {
    $before[$thread.Id] = $thread.TotalProcessorTime.TotalSeconds
}
$procBefore = $app.TotalProcessorTime.TotalSeconds

Write-Host "Diagnostic threads : $Seconds s (ne rouvre pas la fenetre pendant la mesure)"
Start-Sleep -Seconds $Seconds

$app.Refresh()
$procDelta = $app.TotalProcessorTime.TotalSeconds - $procBefore
$procPct = [math]::Round(($procDelta / ($Seconds * $cores)) * 100, 2)
Write-Host ("Processus : {0} s CPU sur {1} s = {2}% ({3} coeurs logiques)" -f [math]::Round($procDelta, 2), $Seconds, $procPct, $cores)

$rows = foreach ($thread in $app.Threads) {
    $start = 0
    try { $start = $thread.StartAddress.ToInt64() } catch { $start = 0 }
    if ($start -eq 0 -and $startById.ContainsKey($thread.Id)) { $start = $startById[$thread.Id] }
    $delta = 0.0
    if ($before.ContainsKey($thread.Id)) {
        $delta = $thread.TotalProcessorTime.TotalSeconds - $before[$thread.Id]
    }
    [pscustomobject]@{
        ThreadId    = $thread.Id
        CpuSec      = [math]::Round($delta, 2)
        CorePct     = [math]::Round(($delta / $Seconds) * 100, 1)
        State       = $thread.ThreadState
        WaitReason  = $thread.WaitReason
        StartModule = Get-ModuleName $start $modules
        StartAddr   = ('0x{0:X}' -f $start)
    }
}

$rows | Sort-Object CpuSec -Descending | Select-Object -First 10 | Format-Table -AutoSize
Write-Host "Thread chaud = CpuSec proche de $Seconds. Adresse partagee par plusieurs threads = worker Rust ; adresse unique = thread principal."
