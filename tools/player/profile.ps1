param(
    [Parameter(Mandatory)][string]$Lab,
    [Parameter(Mandatory)][string]$Fixtures,
    [Parameter(Mandatory)][ValidateSet("fast","limited","unstable")][string]$Profile,
    [ValidateSet("controls","resources","profile","preset","cycles","errors","launch","torrent")][string]$Mode,
    [string[]]$Formats = @('mp4','m3u8'),
    [string[]]$Revisions = @('before','after'),
    [int]$First = 1,
    [int]$Repeat = 1,
    [string]$Group = $Profile,
    [int]$Seconds = 690
)
$ErrorActionPreference = 'Stop'
$log = "$Group-$Mode-$First-$([Guid]::NewGuid().ToString('N').Substring(0,8))"
$server = Start-Process node -ArgumentList ('"'+$PSScriptRoot+'\server.mjs" '+$Profile+' '+$Seconds) -WorkingDirectory $Fixtures -WindowStyle Hidden -PassThru -RedirectStandardOutput "$Lab\$log.txt" -RedirectStandardError "$Lab\$log.err"
try {
    Start-Sleep -Milliseconds 750
    if ($server.HasExited) { throw "HTTP server could not start, see $Lab\$log.err" }
    & "$PSScriptRoot\run-bench.ps1" -Lab $Lab -ServerLog $log -Group $Group -Mode $Mode -Formats $Formats -Revisions $Revisions -First $First -Repeat $Repeat
} finally {
    if (!$server.HasExited) { $server.Kill(); $server.WaitForExit() }
}
