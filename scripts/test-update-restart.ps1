# Exercise self-repair on a disposable copy. Never touch an existing Possu process.
param([Parameter(Mandatory)][string]$Archive,[Parameter(Mandatory)][string]$Feed)
$ErrorActionPreference='Stop'
if (Get-Process -Name possu -ErrorAction SilentlyContinue) {
    Write-Output 'Skipped live test because Possu is already running'
    exit 0
}
$base=Join-Path ([IO.Path]::GetTempPath()) ('Possu-Restart-'+[guid]::NewGuid().ToString('N'))
$dir=Join-Path $base 'Possu'
$app=Join-Path $dir 'bin\possu.exe'
function Get-FixtureProcess {
    Get-Process -Name possu -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $app }
}
try {
    Expand-Archive -LiteralPath $Archive -DestinationPath $base
    New-Item "$dir\UserData" -ItemType Directory | Out-Null
    Set-Content "$dir\UserData\preferences.txt" -Encoding Ascii -Value @('manual=true','auto_clipboard=false','low_memory=true','standby=true','key=0|','key=1|','key=7|')
    $old=Start-Process -FilePath $app -ArgumentList '--background' -PassThru
    Start-Sleep -Seconds 2
    if ($old.HasExited) {throw 'Test launcher exited early'}
    Remove-Item -LiteralPath "$dir\licenses\ThirdParty.txt"
    $info=New-Object System.Diagnostics.ProcessStartInfo
    $info.FileName="$dir\PossuUpdate.exe"
    $info.Arguments="--apply --source `"$Feed`""
    $info.UseShellExecute=$false
    $updater=[Diagnostics.Process]::Start($info)
    if (!$updater.WaitForExit(60000)) {throw 'Repair timed out'}
    if ($updater.ExitCode -ne 0) {throw "Repair exited $($updater.ExitCode)"}
    Start-Sleep -Seconds 2
    if (!$old.HasExited -or !(Get-FixtureProcess)) {throw 'Launcher did not restart'}
    if (!(Test-Path "$dir\licenses\ThirdParty.txt")) {throw 'Missing repaired file'}
    Write-Output 'Real standby exit, single-file repair and restart OK'
} finally {
    if (Get-FixtureProcess) {
        $lock=[IO.File]::Open("$dir\.update.lock",'OpenOrCreate','ReadWrite','ReadWrite')
        try {
            $lock.Lock(0,1)
            Start-Process -FilePath $app -ArgumentList '--prepare-update' -Wait
        } finally { $lock.Dispose() }
        Start-Sleep -Seconds 1
    }
    foreach($fixture in (Get-FixtureProcess)) { $fixture.Kill(); $fixture.WaitForExit() }
    if (Test-Path $base) {Remove-Item -LiteralPath $base -Recurse -Force}
}
