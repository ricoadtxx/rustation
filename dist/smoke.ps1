# Unpacks the release zip into a folder with a space and non-ASCII letters, checks the hash file,
# the expected files and that rustation.exe and the RTKLIB programs start. ASCII only: Windows PowerShell 5.1.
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
    'LICENSE-RTKLIB.txt', 'THIRD-PARTY.html', 'docs\user\panduan.md', 'docs\user\guide.md') {
    if (-not (Test-Path -LiteralPath (Join-Path $top $f))) { throw "missing in the zip: $f" }
}
$version = & (Join-Path $top 'rustation.exe') --version
if ($LASTEXITCODE -ne 0) { throw "rustation.exe --version failed: $LASTEXITCODE" }
if ($name -ne "rustation-$($version -replace '^rustation ', '')-x86_64-pc-windows-msvc") { throw "version mismatch: $version" }

# Native stderr must not stop the script; the exit codes of RTKLIB say nothing, so read the output.
$ErrorActionPreference = 'Continue'
foreach ($t in 'convbin', 'rnx2rtkp') {
    $out = & (Join-Path $top "rtklib\$t.exe") '-?' 2>&1 | Out-String
    if ($out -notmatch "$t \[option") { throw "$t.exe did not print its help" }
}
# An empty flight: rustation must find rtklib/ beside itself and get as far as running convbin.
$flight = Join-Path $dir 'flight'
New-Item -ItemType Directory $flight | Out-Null
[IO.File]::WriteAllText((Join-Path $flight 'a.sbg'), '')
[IO.File]::WriteAllText((Join-Path $flight 'a.26o'), '')
$old = $env:RUSTATION_RTKLIB
$env:RUSTATION_RTKLIB = $null
$out = & (Join-Path $top 'rustation.exe') ppk $flight -o (Join-Path $dir 'out.pos') --base-llh '0,0,0' --base-ant-h 0 2>&1 | Out-String
$env:RUSTATION_RTKLIB = $old
$ErrorActionPreference = 'Stop'
if ($out -notmatch 'convbin gave no usable output') { throw "rustation did not run convbin from rtklib/: $out" }
Write-Host "smoke test passed: $version"
Remove-Item -Recurse -Force -LiteralPath $dir
exit 0
