# Test a newly built installer without registering it on the host.
param(
    [Parameter(Mandatory)][string]$Installer,
    [Parameter(Mandatory)][string]$Visual,
    [Parameter(Mandatory)][string]$Results
)
$ErrorActionPreference = 'Stop'
$base = Join-Path ([IO.Path]::GetTempPath()) ('Possu-smoke-' + [guid]::NewGuid().ToString('N'))
$root = Join-Path $base ("Possu " + [char]0x6d4b + [char]0x8bd5)
$exe = Join-Path $root 'bin\possu.exe'
$previous = $env:LOCALAPPDATA
$screen = $env:POSSU_SCREEN
function Invoke-TestProcess([string]$File, [string]$Arguments, [int]$Expected = 0) {
    Write-Output "Testing $File $Arguments"
    $info = New-Object System.Diagnostics.ProcessStartInfo
    $info.FileName = $File
    $info.UseShellExecute = $false
    $info.WorkingDirectory = $base
    $info.Arguments = $Arguments
    $p = [Diagnostics.Process]::Start($info)
    if (!$p.WaitForExit(90000)) { throw "Timeout running $File" }
    if ($p.ExitCode -ne $Expected) { throw "$File $Arguments returned $($p.ExitCode), expected $Expected" }
}
try {
    New-Item -ItemType Directory -Path $base | Out-Null
    Copy-Item $Installer "$base\Setup.exe"
    $Installer = "$base\Setup.exe"
    $env:LOCALAPPDATA = Join-Path $base 'local'
    $old = Join-Path $env:LOCALAPPDATA 'Possu'
    foreach ($name in 'data','Index','Records','Plugins','wsl-build') {
        New-Item -ItemType Directory -Path (Join-Path $old $name) -Force | Out-Null
        Set-Content (Join-Path $old "$name\test.txt") 'test'
    }
    Set-Content (Join-Path $old 'preferences.txt') 'original'
    Set-Content (Join-Path $old 'Favorites.bin') 'test'
    Invoke-TestProcess $Installer "/S /NOINTEGRATION /D=$root"
    Invoke-TestProcess $exe '--check-install'
    if (Test-Path "$root\UserData") { throw 'Unexpected data on fresh install' }
    Write-Output 'Install and integrity validation OK'
    Invoke-TestProcess $exe '--migrate-data'
    foreach ($name in 'data','Index','Records','Plugins') {
        if (!(Test-Path "$root\UserData\$name\test.txt")) { throw "Missing $name" }
    }
    if (Test-Path "$root\UserData\wsl-build") { throw 'Copied developer directory' }
    if (!(Test-Path "$root\UserData\Favorites.bin")) { throw 'Missing favorites' }
    Set-Content "$root\UserData\preferences.txt" 'local'
    Invoke-TestProcess $exe '--migrate-data' 4
    if ((Get-Content "$old\preferences.txt") -ne 'original') { throw 'Changed source' }
    Write-Output 'Copy and migration conflict OK'
    # Same length, different hash in a large mapped resource.
    $font = "$root\fonts\HarmonyOS_Sans_SC_Regular.ttf"
    $bytes = [IO.File]::ReadAllBytes($font)
    $bytes[0] = $bytes[0] -bxor 1
    [IO.File]::WriteAllBytes($font, $bytes)
    Invoke-TestProcess $exe '--check-install' 3
    $bytes[0] = $bytes[0] -bxor 1
    [IO.File]::WriteAllBytes($font, $bytes)
    Invoke-TestProcess $exe '--check-install'
    [IO.File]::WriteAllBytes("$root\resources\icons\tray.rgba", (New-Object byte[] 4096))
    Invoke-TestProcess $exe '--check-install' 3
    Invoke-TestProcess $Installer "/S /NOINTEGRATION /D=$root"
    Invoke-TestProcess $exe '--check-install'
    if ((Get-Content "$root\UserData\preferences.txt") -ne 'local') { throw 'Changed local profile' }
    Write-Output 'Integrity failure and repair OK'
    $fixture = Join-Path $root 'bin\possu-visual.exe'
    Copy-Item $Visual $fixture
    foreach ($state in 'launcher','preview','keys','clips','picker-client','timestamp') {
        $env:POSSU_SCREEN = $state
        Invoke-TestProcess $fixture "--snap `"$base\$state.png`""
        Copy-Item "$base\$state.png" $Results
    }
    Remove-Item -LiteralPath $fixture
    Write-Output 'Installed UI fixtures OK'
    Invoke-TestProcess "$root\Uninstall.exe" "/S _?=$root"
    if ((Get-Content "$root\UserData\preferences.txt") -ne 'local') { throw 'Data lost' }
    foreach ($dir in 'bin','fonts','resources','licenses','PossuUpdate.exe','release.signed','.running.lock','.update.lock') {
        if (Test-Path "$root\$dir") { throw "Leftover $dir" }
    }
    Write-Output 'Uninstall preserved data OK'
    $new = Join-Path $base 'Migrated'
    Invoke-TestProcess $Installer "/S /NOINTEGRATION /MIGRATE /D=$new"
    if ((Get-Content "$new\UserData\preferences.txt") -ne 'original') { throw 'Installer migration failed' }
    Invoke-TestProcess "$new\Uninstall.exe" "/S _?=$new"
    Write-Output 'Installer migration OK'
} finally {
    $env:LOCALAPPDATA = $previous
    $env:POSSU_SCREEN = $screen
    if (Test-Path -LiteralPath $base) { Remove-Item -LiteralPath $base -Recurse -Force }
}
