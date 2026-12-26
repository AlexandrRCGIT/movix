# Enable the experimental player for one run only.
$exe = Join-Path $PSScriptRoot '..\..\target\release\movex-desktop.exe'
if (!(Test-Path -LiteralPath $exe)) {
    throw 'Build movex-desktop in release mode with custom-protocol first.'
}
$oldAdaptive = $env:MOVEX_PLAYER_ADAPTIVE
$oldEvents = $env:MOVEX_PLAYER_EVENTS
try {
    $env:MOVEX_PLAYER_ADAPTIVE = '1'
    $env:MOVEX_PLAYER_EVENTS = '1'
    & $exe
} finally {
    $env:MOVEX_PLAYER_ADAPTIVE = $oldAdaptive
    $env:MOVEX_PLAYER_EVENTS = $oldEvents
}
