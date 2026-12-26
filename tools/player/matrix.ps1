param(
    [Parameter(Mandatory)][string]$Lab,
    [Parameter(Mandatory)][string]$Fixtures,
    [Parameter(Mandatory)][ValidateSet("cache","presets","threshold","resources","cycles")][string]$Series
)
# Each test has its own files. Existing successful runs are re-used on resume.
$ErrorActionPreference = 'Stop'
function Invoke-PlayerMeasurement([string]$Group, [string]$Profile, [string]$Mode,
                                  [string]$Format, [string]$Version, [int]$Round) {
    $out = Join-Path $Lab "$Group\$Mode-$Format-$Version-$Round.txt"
    if (Test-Path $out) {
        $complete = @(Get-Content $out)
        if ($complete -contains "done" -and !($complete -match '^failed ')) { return }
        throw "Check the incomplete run at $out"
    }
    & "$PSScriptRoot\profile.ps1" -Lab $Lab -Fixtures $Fixtures -Profile $Profile -Mode $Mode -Formats $Format -Revisions $Version -Group $Group -First $Round
}
$names = @("MOVEX_BENCH_FIXED","MOVEX_BENCH_PRESET","MOVEX_READAHEAD","MOVEX_CACHE_MIB","MOVEX_PLAYER_ADAPTIVE","MOVEX_PLAYER_EVENTS","MOVEX_PLAYER_TRACE","MOVEX_FORMAT","MOVEX_BENCH","MOVEX_SAMPLE_PATH")
$saved = @{}
foreach ($key in $names) {
    $saved[$key] = [Environment]::GetEnvironmentVariable($key)
    [Environment]::SetEnvironmentVariable($key, $null)
}
try {
    switch ($Series) {
        "threshold" {
            foreach ($value in 1,2,3) {
                $env:MOVEX_BENCH_FIXED = $value
                foreach ($format in 'mp4','m3u8') {
                    Invoke-PlayerMeasurement "threshold-$value" fast launch $format after 1
                }
            }
        }
        "cache" {
            foreach ($ahead in 10,20,30) {
                $env:MOVEX_READAHEAD = $ahead
                foreach ($cap in 32,64,150) {
                    $env:MOVEX_CACHE_MIB = $cap
                    foreach ($format in 'mp4','m3u8') {
                        Invoke-PlayerMeasurement "cache-$ahead-$cap" fast profile $format after 1
                    }
                }
            }
        }
        "presets" {
            foreach ($value in 'off','mode_a_fast','mode_b_fast','mode_a_hq','mode_c_hq') {
                $env:MOVEX_BENCH_PRESET = $value
                Invoke-PlayerMeasurement "preset-$value" fast preset mp4 after 1
            }
        }
        "resources" {
            foreach ($round in 1..3) {
                foreach ($profile in 'fast','limited','unstable') {
                    foreach ($format in 'mp4','m3u8') {
                        foreach ($version in 'before','after') {
                            Invoke-PlayerMeasurement $profile $profile resources $format $version $round
                        }
                    }
                }
            }
        }
        "cycles" {
            foreach ($version in 'before','after') {
                Invoke-PlayerMeasurement "cycles" fast cycles mp4 $version 1
            }
        }
    }
} finally {
    foreach ($key in $names) { [Environment]::SetEnvironmentVariable($key, $saved[$key]) }
}
