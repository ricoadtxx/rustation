# Unpacks the release zip into a folder with a space and non-ASCII letters, checks the hash file,
# the expected files and that rustation.exe runs. ASCII only: Windows PowerShell 5.1.
param([Parameter(Mandatory)][string]$Zip)

$ErrorActionPreference = 'Stop'
$Zip = (Resolve-Path -LiteralPath $Zip).Path
$name = [IO.Path]::GetFileNameWithoutExtension($Zip)
$line = [IO.File]::ReadAllText("$Zip.sha256")
$want = (Get-FileHash -LiteralPath $Zip -Algorithm SHA256).Hash.ToLower() + "  $name.zip`n"
if ($line -cne $want) { throw 'the .sha256 file does not match the zip' }

$temp = $env:RUNNER_TEMP
if (-not $temp) { $temp = [IO.Path]::GetTempPath() }
$dir = Join-Path $temp ("smoke " + [char]0xe9 + [char]0xfc + " " + [Guid]::NewGuid().ToString('N'))
Expand-Archive -LiteralPath $Zip -DestinationPath $dir
$top = Join-Path $dir $name
foreach ($f in 'rustation.exe', 'rustation-gui.exe', 'rtklib\convbin.exe', 'rtklib\rnx2rtkp.exe', 'LICENSE',
    'LICENSE-RTKLIB.txt', 'THIRD-PARTY.html', 'README.md', 'docs\user\panduan.md', 'docs\user\guide.md') {
    if (-not (Test-Path -LiteralPath (Join-Path $top $f))) { throw "missing in the zip: $f" }
}
$version = & (Join-Path $top 'rustation.exe') --version
if ($LASTEXITCODE -ne 0) { throw "rustation.exe --version failed: $LASTEXITCODE" }
if ($name -ne "rustation-$($version -replace '^rustation ', '')-x86_64-pc-windows-msvc") { throw "version mismatch: $version" }
Write-Host "smoke test passed: $version"
Remove-Item -Recurse -Force -LiteralPath $dir
