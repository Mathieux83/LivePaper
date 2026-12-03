<#
.SYNOPSIS
  Mesure CPU / RAM / GPU (VRAM et decode) de LivePaper et de son mpv pendant N secondes,
  puis ecrit un fichier JSON.

.EXEMPLE
  .\monitor-livepaper.ps1 -Media video -Window open
  .\monitor-livepaper.ps1 -Media image -Window tray
#>
param(
    [ValidateSet('video','image')][string]$Media = 'video',
    [ValidateSet('open','tray')][string]$Window = 'open',
    [int]$Seconds = 10,
    [int]$IntervalMs = 500,
    [int]$WarmupSeconds = 2,
    [string]$OutDir = '.'
)

$ErrorActionPreference = 'Stop'
$cores = [Environment]::ProcessorCount
$app = Get-Process livepaper -ErrorAction SilentlyContinue
if (-not $app) { throw "livepaper.exe introuvable : lance LivePaper avant de mesurer." }
$mpv = Get-Process mpv -ErrorAction SilentlyContinue
$appPid = $app.Id
$mpvPid = if ($mpv) { $mpv.Id } else { 0 }

function Get-CpuSeconds([int]$ProcessId) {
    if ($ProcessId -eq 0) { return 0 }
    $p = Get-Process -Id $ProcessId -ErrorAction SilentlyContinue
    if (-not $p) { return 0 }
    return $p.TotalProcessorTime.TotalSeconds
}
function Get-RamMb([int]$ProcessId) {
    if ($ProcessId -eq 0) { return 0 }
    $p = Get-Process -Id $ProcessId -ErrorAction SilentlyContinue
    if (-not $p) { return 0 }
    return [math]::Round($p.WorkingSet64 / 1MB, 2)
}

function Get-GpuSample([int]$ProcessId) {
    $result = [pscustomobject]@{ engine = 0.0; decode = 0.0; vram_mb = 0.0 }
    if ($ProcessId -eq 0) { return $result }
    $pattern = "pid_${ProcessId}_"
    try {
        $engines = Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine -ErrorAction Stop |
            Where-Object { $_.Name -like "*$pattern*" }
        if ($engines) {
            $total = 0.0; $decode = 0.0
            foreach ($e in $engines) {
                $usage = [double]$e.UtilizationPercentage
                $total += $usage
                if ($e.Name -like '*engtype_VideoDecode*') { $decode += $usage }
            }
            $result.engine = [math]::Round($total, 2)
            $result.decode = [math]::Round($decode, 2)
        }
        $memory = Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUProcessMemory -ErrorAction Stop |
            Where-Object { $_.Name -like "*$pattern*" } |
            Measure-Object -Property DedicatedUsage -Sum
        if ($memory.Sum) { $result.vram_mb = [math]::Round($memory.Sum / 1MB, 2) }
    } catch {
        $result.engine = -1; $result.decode = -1; $result.vram_mb = -1
    }
    return $result
}

function Get-AdapterVramMb {
    try {
        $adapters = Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUAdapterMemory -ErrorAction Stop
        $sum = ($adapters | Measure-Object -Property DedicatedUsage -Sum).Sum
        if ($sum) { return [math]::Round($sum / 1MB, 2) }
    } catch {}
    return 0
}

Write-Host "Preparation ($WarmupSeconds s) : $Media, fenetre $Window"
Start-Sleep -Seconds $WarmupSeconds

$samples = New-Object System.Collections.Generic.List[object]
$prevAppCpu = Get-CpuSeconds $appPid
$prevMpvCpu = Get-CpuSeconds $mpvPid
$prevTime = Get-Date

$iterations = [math]::Ceiling(($Seconds * 1000) / $IntervalMs)
for ($i = 1; $i -le $iterations; $i++) {
    Start-Sleep -Milliseconds $IntervalMs
    $now = Get-Date
    $dt = ($now - $prevTime).TotalSeconds
    if ($dt -le 0) { $dt = $IntervalMs / 1000 }

    $appCpuNow = Get-CpuSeconds $appPid
    $mpvCpuNow = Get-CpuSeconds $mpvPid
    $appCpuPct = [math]::Round((($appCpuNow - $prevAppCpu) / ($dt * $cores)) * 100, 2)
    $mpvCpuPct = [math]::Round((($mpvCpuNow - $prevMpvCpu) / ($dt * $cores)) * 100, 2)

    $appGpu = Get-GpuSample $appPid
    $mpvGpu = Get-GpuSample $mpvPid

    $samples.Add([pscustomobject]@{
        t = [math]::Round(($i * $IntervalMs) / 1000, 2)
        app_cpu_pct = $appCpuPct
        app_ram_mb = (Get-RamMb $appPid)
        app_gpu_pct = $appGpu.engine
        app_vram_mb = $appGpu.vram_mb
        mpv_cpu_pct = $mpvCpuPct
        mpv_ram_mb = (Get-RamMb $mpvPid)
        mpv_gpu_pct = $mpvGpu.engine
        mpv_decode_pct = $mpvGpu.decode
        mpv_vram_mb = $mpvGpu.vram_mb
        gpu_total_vram_mb = (Get-AdapterVramMb)
        mpv_running = ($mpvPid -ne 0 -and [bool](Get-Process -Id $mpvPid -ErrorAction SilentlyContinue))
    })

    $prevAppCpu = $appCpuNow
    $prevMpvCpu = $mpvCpuNow
    $prevTime = $now
}

function Get-Stat($values) {
    $clean = @($values | Where-Object { $_ -ge 0 })
    if ($clean.Count -eq 0) { return [pscustomobject]@{ avg = -1; max = -1; min = -1 } }
    return [pscustomobject]@{
        avg = [math]::Round((($clean | Measure-Object -Average).Average), 2)
        max = [math]::Round((($clean | Measure-Object -Maximum).Maximum), 2)
        min = [math]::Round((($clean | Measure-Object -Minimum).Minimum), 2)
    }
}

$summary = [pscustomobject]@{
    app_cpu_pct    = Get-Stat $samples.app_cpu_pct
    app_ram_mb     = Get-Stat $samples.app_ram_mb
    app_gpu_pct    = Get-Stat $samples.app_gpu_pct
    app_vram_mb    = Get-Stat $samples.app_vram_mb
    mpv_cpu_pct    = Get-Stat $samples.mpv_cpu_pct
    mpv_ram_mb     = Get-Stat $samples.mpv_ram_mb
    mpv_gpu_pct    = Get-Stat $samples.mpv_gpu_pct
    mpv_decode_pct = Get-Stat $samples.mpv_decode_pct
    mpv_vram_mb    = Get-Stat $samples.mpv_vram_mb
    gpu_total_vram_mb = Get-Stat $samples.gpu_total_vram_mb
}

$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$name = "livepaper-$Media-$Window-$stamp.json"
if (-not (Test-Path $OutDir)) { New-Item -ItemType Directory -Path $OutDir | Out-Null }
$path = Join-Path $OutDir $name

$report = [pscustomobject]@{
    meta = [pscustomobject]@{
        generated_at = (Get-Date).ToString('o')
        media = $Media
        window = $Window
        duration_seconds = $Seconds
        interval_ms = $IntervalMs
        warmup_seconds = $WarmupSeconds
        logical_cores = $cores
        livepaper_pid = $appPid
        mpv_pid = $mpvPid
        livepaper_version = $app.ProductVersion
        gpu_counters_available = ($samples[0].mpv_gpu_pct -ge 0)
    }
    summary = $summary
    samples = $samples
}

$report | ConvertTo-Json -Depth 6 | Set-Content -Path $path -Encoding UTF8 -NoNewline
Write-Host "Ecrit : $path"
Write-Host ("Moyennes  app CPU {0}%  RAM {1} Mo  GPU {2}%  VRAM {3} Mo" -f $summary.app_cpu_pct.avg, $summary.app_ram_mb.avg, $summary.app_gpu_pct.avg, $summary.app_vram_mb.avg)
Write-Host ("          mpv CPU {0}%  RAM {1} Mo  GPU {2}%  decode {3}%  VRAM {4} Mo" -f $summary.mpv_cpu_pct.avg, $summary.mpv_ram_mb.avg, $summary.mpv_gpu_pct.avg, $summary.mpv_decode_pct.avg, $summary.mpv_vram_mb.avg)
