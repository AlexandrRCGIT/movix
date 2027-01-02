<#
.SYNOPSIS
  Sample one AnimeView/player process without changing its state.
.EXAMPLE
  .\tools\player\sample-engine.ps1 -ProcessId 1234 -Phase pause -IncludeNvidia
  Start once the requested phase is visibly stable (for example, focus the player and pause).
  CPU is percent of one logical core. NVIDIA readings concern the entire GPU, not this PID.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidateRange(1, 2147483647)]
    [int]$ProcessId,
    [Parameter(Mandatory)]
    [ValidatePattern('^[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}$')]
    [string]$Phase,
    [ValidateRange(1, 3600)]
    [double]$DurationSeconds = 60,
    [ValidateRange(100, 10000)]
    [int]$IntervalMilliseconds = 500,
    [string]$OutputPath,
    [switch]$IncludeNvidia
)

$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
if (-not $OutputPath) {
    $timestamp = [DateTime]::UtcNow.ToString('yyyyMMddTHHmmssfffZ')
    $OutputPath = Join-Path $root "target/qa-metrics/$timestamp-$ProcessId-$Phase.csv"
}
$OutputPath = [IO.Path]::GetFullPath($OutputPath)
if ([IO.Path]::GetExtension($OutputPath) -ne '.csv') { throw 'OutputPath must end in .csv' }
$gpuPath = [IO.Path]::ChangeExtension($OutputPath, '.gpu.csv')
if ([IO.File]::Exists($OutputPath) -or ($IncludeNvidia -and [IO.File]::Exists($gpuPath))) {
    throw 'Output already exists; choose a different OutputPath'
}
[void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($OutputPath))

$previous = Get-Process -Id $ProcessId -ErrorAction Stop
$startTime = $previous.StartTime
$processName = $previous.ProcessName
$nvidia = $null
if ($IncludeNvidia) {
    $nvidia = Get-Command nvidia-smi.exe -CommandType Application -ErrorAction SilentlyContinue
    if (-not $nvidia) { Write-Warning 'nvidia-smi unavailable; GPU data will be absent.' }
}
$rows = [Collections.Generic.List[object]]::new()
$gpuRows = [Collections.Generic.List[object]]::new()
$timer = [Diagnostics.Stopwatch]::StartNew()
$previousCpu = $previous.TotalProcessorTime.TotalSeconds
$previousTime = $timer.Elapsed.TotalSeconds
$next = $IntervalMilliseconds / 1000.0
$gpuFailed = $false
try {
    while ($previousTime -lt $DurationSeconds) {
        $waitMs = [math]::Ceiling(1000 * ($next - $timer.Elapsed.TotalSeconds))
        if ($waitMs -gt 0) { Start-Sleep -Milliseconds ([int]$waitMs) }
        $proc = Get-Process -Id $ProcessId -ErrorAction SilentlyContinue
        if (-not $proc -or $proc.StartTime -ne $startTime) {
            Write-Warning 'Original process exited or PID was reused; ending sample.'
            break
        }
        $elapsed = $timer.Elapsed.TotalSeconds
        $utc = [DateTime]::UtcNow.ToString('o')
        $cpu = $proc.TotalProcessorTime.TotalSeconds
        $dt = $elapsed - $previousTime
        $cpuPct = if ($dt -gt 0) { [math]::Round(100 * ($cpu - $previousCpu) / $dt, 3) } else { $null }
        $rows.Add([pscustomobject]@{
            utc = $utc
            phase = $Phase
            process_id = $ProcessId
            process_name = $processName
            elapsed_s = [math]::Round($elapsed, 3)
            interval_s = [math]::Round($dt, 3)
            cpu_one_core_pct = $cpuPct
            private_mib = [math]::Round($proc.PrivateMemorySize64 / 1MB, 2)
            working_set_mib = [math]::Round($proc.WorkingSet64 / 1MB, 2)
            thread_count = $proc.Threads.Count
        })
        if ($nvidia -and -not $gpuFailed) {
            $gpuElapsed = $timer.Elapsed.TotalSeconds
            $gpuUtc = [DateTime]::UtcNow.ToString('o')
            $raw = & $nvidia.Source '--query-gpu=index,name,utilization.gpu,utilization.decoder,memory.used' '--format=csv,noheader,nounits' 2>$null
            if ($LASTEXITCODE -eq 0 -and $raw) {
                foreach ($gpu in ($raw | ConvertFrom-Csv -Header @('gpu_index','gpu_name','gpu_util_pct','decoder_util_pct','gpu_memory_used_mib'))) {
                    $gpuRows.Add([pscustomobject]@{
                        utc = $gpuUtc
                        phase = $Phase
                        elapsed_s = [math]::Round($gpuElapsed, 3)
                        scope = 'whole_gpu_not_process'
                        gpu_index = $gpu.gpu_index.Trim()
                        gpu_name = $gpu.gpu_name.Trim()
                        gpu_util_pct = $gpu.gpu_util_pct.Trim()
                        decoder_util_pct = $gpu.decoder_util_pct.Trim()
                        gpu_memory_used_mib = $gpu.gpu_memory_used_mib.Trim()
                    })
                }
            } else {
                $gpuFailed = $true
                Write-Warning 'nvidia-smi query failed; GPU data will be incomplete.'
            }
        }
        $previousCpu = $cpu
        $previousTime = $elapsed
        # Do not backfill skipped deadlines with zero-duration measurements.
        $next += $IntervalMilliseconds / 1000.0
        if ($next -le $elapsed) { $next = $elapsed + $IntervalMilliseconds / 1000.0 }
    }
} finally {
    if ($rows.Count -gt 0) {
        $rows | Export-Csv -LiteralPath $OutputPath -NoTypeInformation -NoClobber -Encoding utf8
        Write-Host "Process samples: $OutputPath ($($rows.Count) rows)"
    }
    if ($gpuRows.Count -gt 0) {
        $gpuRows | Export-Csv -LiteralPath $gpuPath -NoTypeInformation -NoClobber -Encoding utf8
        Write-Host "Whole-GPU samples: $gpuPath ($($gpuRows.Count) rows)"
    }
}
if ($rows.Count -eq 0) { throw 'No process samples were collected.' }

