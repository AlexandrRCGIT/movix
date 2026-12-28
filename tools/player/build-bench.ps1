param(
    [Parameter(Mandatory)][string]$Lab,
    [Parameter(Mandatory)][string]$Source,
    [Parameter(Mandatory)][ValidateSet("before","after")] [string]$Revision
)
# Invoke from a developer shell where cl and cargo are configured.
$ErrorActionPreference = 'Stop'
$root = Join-Path $Lab $Revision
if ((Test-Path $root) -and !(Test-Path "$root\.benchmark-copy")) { throw "Use an empty lab directory" }
New-Item -ItemType Directory -Force $root | Out-Null
New-Item -ItemType File -Force "$root\.benchmark-copy" | Out-Null
Copy-Item "$Source\Cargo.toml","$Source\Cargo.lock" $root
Copy-Item -Recurse -Force "$Source\crates","$Source\migrations" $root
New-Item -ItemType Directory -Force "$root\apps\desktop" | Out-Null
Copy-Item -Recurse -Force "$Source\apps\server" "$root\apps"
Get-ChildItem "$Source\apps\desktop" -File | Copy-Item -Destination "$root\apps\desktop"
Copy-Item -Force -Recurse "$Source\apps\desktop\src","$Source\apps\desktop\src-tauri" "$root\apps\desktop"
if (Test-Path "$Source\apps\desktop\public") { Copy-Item -Force -Recurse "$Source\apps\desktop\public" "$root\apps\desktop" }
if (!(Test-Path "$root\apps\desktop\node_modules")) {
    $modules = (Get-Item "$Source\apps\desktop\node_modules").FullName
    if ((Get-Item $modules).Target) { $modules = (Get-Item $modules).Target }
    New-Item -ItemType Junction -Path "$root\apps\desktop\node_modules" -Target $modules | Out-Null
}
node "$PSScriptRoot\instrument.mjs" $root
if ($LASTEXITCODE) { throw 'Instrumentation failed' }
$oldLib = $env:LIB
$env:LIB = "$Lab;$env:LIB"
Push-Location "$root\apps\desktop"
try {
    npm run build
    if ($LASTEXITCODE) { throw 'Vite build failed' }
    cargo build --release --locked -p movex-desktop --features custom-protocol
    if ($LASTEXITCODE) { throw 'Rust build failed' }
    Copy-Item "$env:CARGO_TARGET_DIR\release\movex-desktop.exe" "$root\bench.exe"
    Copy-Item "$Lab\probe.dll","$Lab\libmpv-2.dll" $root
} finally {
    $env:LIB = $oldLib
    Pop-Location
}
