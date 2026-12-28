# Local Windows development setup. Only start a provider if no MoveX API is up.
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot
$desktop = Join-Path $root "target\release\movex-desktop.exe"
$server = Join-Path $root "target\debug\movex-server.exe"
$editionServer = Join-Path $root "target\edition\release\movex-server.exe"
if ((Test-Path -LiteralPath $editionServer) -and (!(Test-Path -LiteralPath $server) -or
    (Get-Item -LiteralPath $editionServer).LastWriteTimeUtc -gt (Get-Item -LiteralPath $server).LastWriteTimeUtc)) {
    $server = $editionServer
}
$edition = Join-Path $root "target\edition\release\movex-desktop.exe"
if ((Test-Path -LiteralPath $edition) -and (!(Test-Path -LiteralPath $desktop) -or
    (Get-Item -LiteralPath $edition).LastWriteTimeUtc -gt (Get-Item -LiteralPath $desktop).LastWriteTimeUtc)) {
    $desktop = $edition
}
if (Test-Path -LiteralPath (Join-Path $root "movex-desktop.exe")) {
    $desktop = Join-Path $root "movex-desktop.exe"
    $server = Join-Path $root "movex-server.exe"
}
if (!(Test-Path -LiteralPath $desktop)) { throw "Build movex-desktop in release mode first." }

function Test-MoveXHealth {
    try {
        $response = Invoke-RestMethod -Uri "http://127.0.0.1:8080/health" -TimeoutSec 2
        return $response.status -eq "ok"
    } catch { return $false }
}

if (!(Test-MoveXHealth) -and (Test-Path -LiteralPath $server)) {
    $env:SERVER_PORT = "8080"
    $provider = Start-Process -FilePath $server -ArgumentList "--kodik-only" -WorkingDirectory $root -WindowStyle Hidden -PassThru
    for ($i = 0; $i -lt 10 -and !$provider.HasExited; $i++) {
        Start-Sleep -Milliseconds 150
        if (Test-MoveXHealth) { break }
    }
}

# Keep the other sources available even if the local API cannot start.
Start-Process -FilePath $desktop -WorkingDirectory (Split-Path $desktop)
