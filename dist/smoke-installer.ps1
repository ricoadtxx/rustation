# Installs silently into a folder with a space and non-ASCII letters, checks the hash file, the
# files and the shortcut, uninstalls and checks that nothing is left. ASCII only: Windows PowerShell 5.1.
param([Parameter(Mandatory)][string]$Setup)

$ErrorActionPreference = 'Stop'
# AppId of installer.iss
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{3642AB12-8632-4BF2-B900-E3275A821C32}_is1'
if (Test-Path -LiteralPath $key) { throw 'RUSTATION is installed here: this test would remove it' }
if ((Test-Path 'HKCU:\Software\Classes\.rstn') -and -not (Test-Path 'HKCU:\Software\Classes\RUSTATION.Project')) {
    throw 'another program has the .rstn file type: this test would remove it'
}
$Setup = (Resolve-Path -LiteralPath $Setup).Path
$name = [IO.Path]::GetFileName($Setup)
$want = (Get-FileHash -LiteralPath $Setup -Algorithm SHA256).Hash.ToLower() + "  $name`n"
if ([IO.File]::ReadAllText("$Setup.sha256") -cne $want) { throw 'the .sha256 file does not match the installer' }

$temp = $env:RUNNER_TEMP
if (-not $temp) { $temp = [IO.Path]::GetTempPath() }
$dir = Join-Path $temp ("setup " + [char]0xe9 + [char]0xfc + " " + [Guid]::NewGuid().ToString('N'))
$quiet = '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/CURRENTUSER'
$p = Start-Process -FilePath $Setup -ArgumentList ($quiet + "/DIR=`"$dir`"" + '/TASKS=') -Wait -PassThru
if ($p.ExitCode -ne 0) { throw "the installer failed: $($p.ExitCode)" }
foreach ($f in 'rustation.exe', 'rustation-gui.exe', 'rtklib\convbin.exe', 'rtklib\rnx2rtkp.exe', 'LICENSE',
    'LICENSE-RTKLIB.txt', 'THIRD-PARTY.html', 'docs\user\panduan.md', 'docs\user\guide.md') {
    if (-not (Test-Path -LiteralPath (Join-Path $dir $f))) { throw "not installed: $f" }
}
$version = & (Join-Path $dir 'rustation.exe') --version
if ($LASTEXITCODE -ne 0) { throw "rustation.exe --version failed: $LASTEXITCODE" }
if ($name -ne "rustation-$($version -replace '^rustation ', '')-setup.exe") { throw "version mismatch: $version" }
$link = Join-Path ([Environment]::GetFolderPath('Programs')) 'RUSTATION.lnk'
if (-not (Test-Path -LiteralPath $link)) { throw 'no shortcut in the Start menu' }

# the file type as the program sets it at its first start; one of another copy must stay
$type = 'HKCU:\Software\Classes\RUSTATION.Project\shell\open\command'
$other = Test-Path -LiteralPath $type
if (-not $other) {
    New-Item -Force $type -Value "`"$dir\rustation-gui.exe`" `"%1`"" | Out-Null
    New-Item -Force 'HKCU:\Software\Classes\.rstn' -Value 'RUSTATION.Project' | Out-Null
}
$before = if ($other) { (Get-Item -LiteralPath $type).GetValue('') }

$p = Start-Process -FilePath (Join-Path $dir 'unins000.exe') -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -Wait -PassThru
if ($p.ExitCode -ne 0) { throw "the uninstaller failed: $($p.ExitCode)" }
foreach ($left in $dir, $link, $key) { if (Test-Path -LiteralPath $left) { throw "left after uninstalling: $left" } }
if ($other) {
    if ((Get-Item -LiteralPath $type).GetValue('') -cne $before) { throw 'the file type of another copy was changed' }
} elseif ((Test-Path 'HKCU:\Software\Classes\RUSTATION.Project') -or (Test-Path 'HKCU:\Software\Classes\.rstn')) {
    throw 'the file type is left after uninstalling'
}
Write-Host "installer smoke test passed: $version"
exit 0
