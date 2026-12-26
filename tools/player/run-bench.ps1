param(
    [Parameter(Mandatory)][string]$Lab,
    [ValidateSet('launch','controls','cycles','resources','errors','profile','preset','torrent')][string]$Mode = 'launch',
    [string[]]$Formats = @('mp4','m3u8'),
    [string[]]$Revisions = @('before','after'),
    [int]$Repeat = 1,
    [int]$First = 1,
    [string]$ServerLog = 'fast',
    [string]$Group = 'main'
)
$ErrorActionPreference = 'Stop'
$server = "$Lab\$ServerLog.txt"
$folder = "$Lab\$Group"
New-Item -ItemType Directory -Force $folder | Out-Null
$env:MOVEX_PLAYER_ADAPTIVE = '1'
$env:MOVEX_PLAYER_EVENTS = '1'
$env:MOVEX_PLAYER_TRACE = '0'
$env:MOVEX_BENCH = $Mode
foreach ($i in $First..($First+$Repeat-1)) {
    foreach ($format in $Formats) {
        $env:MOVEX_FORMAT = $format
        foreach ($revision in $Revisions) {
            $name = "$Mode-$format-$revision-$i"
            $out = "$folder\$name.txt"
            if (Test-Path $out) { throw "Result exists $out" }
            $lines = @(Get-Content $server).Count
            $exe = "$Lab\$revision\bench.exe"
            $timer = [Diagnostics.Stopwatch]::StartNew()
            $env:MOVEX_SAMPLE_PATH = "$folder\$name.json"
            $measure = $Mode -in 'resources','profile','preset','cycles'
            if ($measure) {
                # Avoid attaching to the browser host of a previous WebView.
                Start-Sleep -Seconds 3
                Get-CimInstance Win32_PerfRawData_GPUPerformanceCounters_GPUEngine | Out-Null
            }
            $p = Start-Process $exe -WindowStyle Hidden -PassThru
            "$name $($p.Id) $(Get-Date -Format o)" | Add-Content "$folder\runs.log"
            try {
                $timeout = switch ($Mode) {
                    'launch' { 50 }
                    'controls' { 360 }
                    'cycles' { 1100 }
                    'resources' { 750 }
                    default { 120 }
                }
                if ($measure) {
                    Start-Sleep -Milliseconds 1600
                    $until = {
                        $p.HasExited -or (@(Get-Content $server | Select-Object -Skip $lines) -contains 'done')
                    }
                    & "$PSScriptRoot\resources.ps1" -RootProcess $p.Id -Seconds $timeout -Gpu -Until $until |
                        ConvertTo-Csv | Set-Content "$folder\$name.csv"
                }
                while ($true) {
                    Start-Sleep -Milliseconds 150
                    $result = @(Get-Content $server | Select-Object -Skip $lines)
                    if ($result -contains 'done') { break }
                    if ($p.HasExited -or $timer.Elapsed.TotalSeconds -gt $timeout) {
                        $result | Set-Content "$folder\$name.incomplete"
                        throw "Failed to finish $name"
                    }
                }
                $result | Set-Content $out
                if ($result -match '^failed ') { throw "Failed $name" }
            } finally {
                if (!$p.HasExited) {
                    [void]$p.CloseMainWindow()
                    if (!$p.WaitForExit(600)) { $p.Kill(); $p.WaitForExit() }
                }
            }
            Start-Sleep -Milliseconds 450
        }
    }
}
