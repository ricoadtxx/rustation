# Downloads RTKLIB-EX 2.5.1 (ADR-002), checks the zip against the pinned hash and copies
# convbin.exe and rnx2rtkp.exe into -Dir. Used by ci.yml and release.yml; on GitHub Actions
# it also sets RUSTATION_RTKLIB and RUSTATION_REQUIRE_RTKLIB for the later steps.
param([string]$Dir)

$ErrorActionPreference = 'Stop'
$temp = $env:RUNNER_TEMP
if (-not $temp) { $temp = [IO.Path]::GetTempPath() }
if (-not $Dir) { $Dir = Join-Path $temp 'rtklib' }

$zip = Join-Path $temp 'rtklib.zip'
Invoke-WebRequest -UseBasicParsing -Uri 'https://github.com/rtklibexplorer/RTKLIB/releases/download/v2.5.1/RTKLIB_EX_2.5.1.zip' -OutFile $zip
$hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
if ($hash -ne '0b20c940b1939b0701f0ee027daf5225221120dbff50c3f563f8705fd0b496f5') { throw "RTKLIB zip hash mismatch: $hash" }
$tmp = Join-Path $temp 'rtklib-unzip'
Expand-Archive $zip -DestinationPath $tmp -Force
New-Item -ItemType Directory -Force $Dir | Out-Null
Copy-Item -Path "$tmp/RTKLIB_EX_2.5.1/convbin.exe", "$tmp/RTKLIB_EX_2.5.1/rnx2rtkp.exe" -Destination $Dir
foreach ($t in 'convbin.exe', 'rnx2rtkp.exe') { if (-not (Test-Path (Join-Path $Dir $t))) { throw "missing $t" } }
if ($env:GITHUB_ENV) {
    "RUSTATION_RTKLIB=$Dir" | Out-File -Append -Encoding utf8 $env:GITHUB_ENV
    "RUSTATION_REQUIRE_RTKLIB=1" | Out-File -Append -Encoding utf8 $env:GITHUB_ENV
}
