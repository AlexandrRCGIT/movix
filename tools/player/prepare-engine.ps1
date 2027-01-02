# Run in a Developer PowerShell for VS 2022 (x64) before cargo or tauri dev.
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$target = Join-Path $root 'target'
New-Item -ItemType Directory -Force $target | Out-Null

function Expand-PlayerSdk([string]$Url, [string]$Hash, [string]$Destination, [int]$Strip) {
    $archive = Join-Path $target "$Hash.zip"
    if (!(Test-Path -LiteralPath $archive)) {
        curl.exe --fail --location --retry 3 $Url -o "$archive.part"
        if ($LASTEXITCODE) { throw 'SDK download failed' }
        Move-Item -LiteralPath "$archive.part" -Destination $archive
    }
    if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $Hash) {
        throw "Unexpected SDK checksum in $archive"
    }
    New-Item -ItemType Directory -Force $Destination | Out-Null
    tar.exe -xf $archive -C $Destination "--strip-components=$Strip"
    if ($LASTEXITCODE) { throw 'SDK extraction failed' }
}

$env:FFMPEG_DIR = Join-Path $target 'ffmpeg-8.0.1'
$env:LIBCLANG_PATH = Join-Path $target 'clang-18/libclang-18.1.1.data/platlib/clang/native'
if (!(Test-Path "$env:FFMPEG_DIR/bin/avcodec-62.dll")) {
    Expand-PlayerSdk 'https://github.com/GyanD/codexffmpeg/releases/download/8.0.1/ffmpeg-8.0.1-full_build-shared.zip' 'E4A40B46E3A3F3E5F2ED28352BD1FD6C733AE3808A8743682EF7F0D4E20C7D51' $env:FFMPEG_DIR 1
}
if (!(Test-Path "$env:LIBCLANG_PATH/libclang.dll")) {
    Expand-PlayerSdk 'https://files.pythonhosted.org/packages/0b/2d/3f480b1e1d31eb3d6de5e3ef641954e5c67430d5ac93b7fa7e07589576c7/libclang-18.1.1-py2.py3-none-win_amd64.whl' '4dd2d3b82fab35e2bf9ca717d7b63ac990a3519c7e312f19fa8e86dcc712f7fb' (Join-Path $target 'clang-18') 0
}
$env:Path = "$env:FFMPEG_DIR\bin;$env:Path"
