param([Parameter(Mandatory)][int]$RootProcess, [int]$Seconds = 60, [switch]$Gpu, [scriptblock]$Until)
# Sample all descendants, including WebView2. CPU is normalized by logical CPUs.
$clock = [Diagnostics.Stopwatch]::StartNew()
$previous = @{}
$gpuPrevious = @{}
$gpuFilter = "Name like '%engtype_3D' OR Name like '%engtype_VideoDecode'"
for ($i = 0; $i -le $Seconds; $i++) {
    if ($Until -and (& $Until)) { break }
    $delay = $i * 1000 - $clock.ElapsedMilliseconds
    if ($delay -gt 0) { Start-Sleep -Milliseconds $delay }
    $all = Get-CimInstance Win32_PerfRawData_PerfProc_Process
    $ids = @($RootProcess)
    do {
        $children = @($all | Where-Object { $_.CreatingProcessID -in $ids -and $_.IDProcess -notin $ids })
        $ids += @($children | ForEach-Object { $_.IDProcess })
    } while ($children.Count)
    $tree = @($all | Where-Object { $_.IDProcess -in $ids })
    if ($RootProcess -notin $tree.IDProcess) { throw "Player exited" }
    if ($tree.Count -lt 2) { throw "Missing WebView2 processes. Wait for the previous instance to exit." }
    $cpu = 0.0
    $next = @{}
    foreach ($process in $tree) {
        $old = $previous[$process.IDProcess]
        $next[$process.IDProcess] = $process
        if ($old -and $process.Timestamp_Sys100NS -gt $old.Timestamp_Sys100NS) {
            $cpu += 100 * ($process.PercentProcessorTime - $old.PercentProcessorTime) /
                ($process.Timestamp_Sys100NS - $old.Timestamp_Sys100NS) / [Environment]::ProcessorCount
        }
    }
    $previous = $next
    $decode = $graphics = 0.0
    if ($Gpu) {
        $curr = @{}
        foreach ($engine in Get-CimInstance Win32_PerfRawData_GPUPerformanceCounters_GPUEngine -Filter $gpuFilter) {
            if ($engine.Name -notmatch '^pid_(\d+)_' -or [int]$Matches[1] -notin $ids) { continue }
            $curr[$engine.Name] = $engine
            $last = $gpuPrevious[$engine.Name]
            if ($last -and $engine.Timestamp_Sys100NS -gt $last.Timestamp_Sys100NS) {
                $busy = 100.0 * ($engine.RunningTime - $last.RunningTime) /
                    ($engine.Timestamp_Sys100NS - $last.Timestamp_Sys100NS)
                if ($engine.Name.EndsWith('VideoDecode')) { $decode += $busy } else { $graphics += $busy }
            }
        }
        $gpuPrevious = $curr
    }
    if ($i) {
        [pscustomobject]@{
            qpc = [long]([Diagnostics.Stopwatch]::GetTimestamp() * 10000000.0 / [Diagnostics.Stopwatch]::Frequency)
            gpuDecode = if ($Gpu) { [Math]::Round($decode, 4) }
            gpu3D = if ($Gpu) { [Math]::Round($graphics, 4) }
            elapsedMs = $clock.ElapsedMilliseconds
            cpuPercent = [Math]::Round($cpu, 4)
            privateMiB = [Math]::Round(($tree | Measure-Object WorkingSetPrivate -Sum).Sum / 1MB, 2)
            threads = ($tree | Measure-Object ThreadCount -Sum).Sum
            handles = ($tree | Measure-Object HandleCount -Sum).Sum
            processes = $tree.Count
        }
    }
}
