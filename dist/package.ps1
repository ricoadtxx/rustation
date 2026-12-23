# Builds rustation and rustation-gui and packs the Windows release zip and the installer, each with
# its .sha256 (ADR-008). Needs Inno Setup 6.6 or later, and cargo-about on PATH (release.yml pins it). ASCII only: Windows PowerShell 5.1.
param(
    # Folder holding convbin.exe and rnx2rtkp.exe.
    [string]$Rtklib = $env:RUSTATION_RTKLIB,
    # Where the zip and the installer go; the default is git-ignored.
    [string]$OutDir
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$target = 'x86_64-pc-windows-msvc'

function Invoke-Checked {
    param([string]$Program, [string[]]$Arguments)
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Program $($Arguments[0]) failed with exit code $LASTEXITCODE" }
}

# DLL names in the import and delay-import tables of a PE file.
function Get-PeImports {
    param([string]$Path)
    $b = [IO.File]::ReadAllBytes($Path)
    $pe = [BitConverter]::ToInt32($b, 0x3c)
    if ([BitConverter]::ToUInt32($b, $pe) -ne 0x4550) { throw "not a PE file: $Path" }
    $count = [BitConverter]::ToUInt16($b, $pe + 6)
    $opt = $pe + 24
    # data directories start at 112 (PE32+) or 96 (PE32) in the optional header
    $dirs = $opt + 96
    if ([BitConverter]::ToUInt16($b, $opt) -eq 0x20b) { $dirs = $opt + 112 }
    $table = $opt + [BitConverter]::ToUInt16($b, $pe + 20)
    $offset = {
        param($rva)
        for ($i = 0; $i -lt $count; $i++) {
            $s = $table + 40 * $i
            $va = [BitConverter]::ToUInt32($b, $s + 12)
            $size = [BitConverter]::ToUInt32($b, $s + 16)
            if ($rva -ge $va -and $rva -lt $va + $size) { return [int]($rva - $va + [BitConverter]::ToUInt32($b, $s + 20)) }
        }
        throw "bad address in $Path"
    }
    # (directory index, descriptor size, offset of the name address)
    foreach ($d in @(@(1, 20, 12), @(13, 32, 4))) {
        $rva = [BitConverter]::ToUInt32($b, $dirs + 8 * $d[0])
        if ($rva -eq 0) { continue }
        for ($at = & $offset $rva; ; $at += $d[1]) {
            $name = [BitConverter]::ToUInt32($b, $at + $d[2])
            if ($name -eq 0) { break }
            $from = & $offset $name
            $to = [Array]::IndexOf($b, [byte]0, $from)
            [Text.Encoding]::ASCII.GetString($b, $from, $to - $from)
        }
    }
}

if (-not $Rtklib) { throw 'give -Rtklib <folder with convbin.exe and rnx2rtkp.exe>' }
$Rtklib = (Resolve-Path -LiteralPath $Rtklib).Path
# the two programs of RTKLIB_EX_2.5.1.zip (get-rtklib.ps1 pins the zip)
$pinned = @{
    'convbin.exe'  = '245647b373cdc95f369dac2187027b36fe7dd0e035c57e2d48582bfb72f75d0b'
    'rnx2rtkp.exe' = 'e3dcb3d7ebc57ed8fb3d48f6be2de70c0744b6ad56913846e4b303297a348926'
}
foreach ($t in $pinned.Keys) {
    $path = Join-Path $Rtklib $t
    if (-not (Test-Path -LiteralPath $path)) { throw "missing $t in the RTKLIB folder" }
    if ((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne $pinned[$t]) { throw "$t is not the RTKLIB-EX 2.5.1 program (hash mismatch)" }
}
$iscc = @((Get-Command iscc.exe -ErrorAction SilentlyContinue).Source, "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe") | Where-Object { $_ -and (Test-Path -LiteralPath $_) } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup 6 is not installed (winget install JRSoftware.InnoSetup)' }
if (-not $OutDir) { $OutDir = Join-Path $root 'target\dist' }
New-Item -ItemType Directory -Force $OutDir | Out-Null
$OutDir = (Resolve-Path -LiteralPath $OutDir).Path

# accepted licences of the notices must be allowed by deny.toml
$quoted = { param($file, $key) [regex]::Matches([regex]::Match((Get-Content -Raw $file), "(?ms)^$key = \[(.*?)^\]").Groups[1].Value, '(?m)^\s*"([^"]+)"') | ForEach-Object { $_.Groups[1].Value } }
$allowed = @(& $quoted (Join-Path $root 'deny.toml') 'allow')
$accepted = @(& $quoted (Join-Path $PSScriptRoot 'about.toml') 'accepted')
$extra = @($accepted | Where-Object { $allowed -notcontains $_ })
if ($accepted.Count -eq 0 -or $extra.Count -gt 0) { throw "about.toml accepts licences that deny.toml does not: $extra" }

$previous = Get-Location
$oldFlags = $env:CARGO_ENCODED_RUSTFLAGS
try {
    Set-Location $root
    $meta = (Invoke-Checked cargo @('metadata', '--locked', '--format-version', '1', '--no-deps') | Out-String) | ConvertFrom-Json
    $version = ($meta.packages | Where-Object { $_.name -eq 'rustation-cli' }).version
    if (-not $version) { throw 'no version in cargo metadata' }
    $build = $meta.target_directory

    $cargoHome = $env:CARGO_HOME
    if (-not $cargoHome) { $cargoHome = Join-Path $env:USERPROFILE '.cargo' }
    # with the rust-src component installed, panic paths of std point into the toolchain folder
    $sysroot = (Invoke-Checked rustc @('--print', 'sysroot') | Out-String).Trim()
    # Static C runtime: the programs run without the Visual C++ redistributable. The remaps and
    # PDBALTPATH keep the builder's folders out of the binaries. \x1f separates, paths hold spaces.
    $env:CARGO_ENCODED_RUSTFLAGS = @(
        '-Ctarget-feature=+crt-static',
        "--remap-path-prefix=$cargoHome=cargo",
        "--remap-path-prefix=$build=target",
        "--remap-path-prefix=$root=rustation",
        "--remap-path-prefix=$sysroot=rust",
        '-Clink-arg=/PDBALTPATH:%_PDB%'
    ) -join [char]0x1f
    Invoke-Checked cargo @('build', '--release', '--locked', '--target', $target, '-p', 'rustation-cli', '-p', 'rustation-gui')
    $bin = Join-Path $build "$target\release"

    $name = "rustation-$version-$target"
    $stage = Join-Path $OutDir "stage\$name"
    if (Test-Path -LiteralPath $stage) { Remove-Item -Recurse -Force -LiteralPath $stage }
    New-Item -ItemType Directory -Force (Join-Path $stage 'rtklib'), (Join-Path $stage 'docs\user') | Out-Null
    Copy-Item -LiteralPath (Join-Path $bin 'rustation.exe'), (Join-Path $bin 'rustation-gui.exe') -Destination $stage
    Copy-Item -LiteralPath (Join-Path $Rtklib 'convbin.exe'), (Join-Path $Rtklib 'rnx2rtkp.exe') -Destination (Join-Path $stage 'rtklib')
    Copy-Item -LiteralPath 'LICENSE', 'dist\LICENSE-RTKLIB.txt' -Destination $stage
    Copy-Item -LiteralPath 'docs\user\panduan.md', 'docs\user\guide.md' -Destination (Join-Path $stage 'docs\user')

    $notices = Join-Path $stage 'THIRD-PARTY.html'
    Invoke-Checked cargo @('about', 'generate', '--locked', '--fail', '--workspace', '-c', 'dist\about.toml', '-o', $notices, 'dist\about.hbs')
    if (-not (Test-Path -LiteralPath $notices) -or (Get-Item -LiteralPath $notices).Length -lt 10000) { throw 'third-party notices are missing or empty' }
    # a licence text without its holder is no notice: add a clarify entry to about.toml
    if ([IO.File]::ReadAllText($notices) -match '(<|&lt;)\s*(year|copyright holders?|owner)\s*(>|&gt;)') {
        throw "third-party notices hold the placeholder '$($Matches[0])'"
    }

    $user = [Environment]::UserName
    foreach ($exe in 'rustation.exe', 'rustation-gui.exe', 'rtklib\convbin.exe', 'rtklib\rnx2rtkp.exe') {
        $path = Join-Path $stage $exe
        $imports = @(Get-PeImports $path)
        Write-Host "imports of ${exe}: $($imports -join ', ')"
        $runtime = @($imports | Where-Object { $_ -match '^(vcruntime|msvcp|concrt|api-ms-win-crt|ucrtbase)' })
        if ($exe -like 'rustation*') {
            if ($runtime.Count -gt 0) { throw "$exe needs the C runtime: $runtime" }
            $bytes = [IO.File]::ReadAllBytes($path)
            $text = [Text.Encoding]::GetEncoding(28591).GetString($bytes)
            foreach ($secret in $root, $sysroot, $cargoHome, $build, $env:USERPROFILE, "\Users\$user\", "/Users/$user/") {
                if ($secret -and $text.IndexOf($secret, [StringComparison]::OrdinalIgnoreCase) -ge 0) { throw "$exe holds a local path of the build machine" }
            }
        } elseif ($runtime.Count -gt 0) {
            Write-Warning "$exe needs a C runtime DLL: $runtime"
        }
    }

    # Entry by entry: Windows PowerShell 5.1 would otherwise write backslashes into the zip.
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    $zip = Join-Path $OutDir "$name.zip"
    if (Test-Path -LiteralPath $zip) { Remove-Item -Force -LiteralPath $zip }
    $archive = [IO.Compression.ZipFile]::Open($zip, 'Create')
    try {
        foreach ($file in Get-ChildItem -LiteralPath $stage -Recurse -File) {
            $entry = "$name/" + $file.FullName.Substring($stage.Length + 1).Replace('\', '/')
            [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $file.FullName, $entry, 'Optimal') | Out-Null
        }
    } finally { $archive.Dispose() }

    $setup = "rustation-$version-setup"
    Invoke-Checked $iscc @('/Qp', "/DVersion=$version", "/DStage=$stage", "/DOutDir=$OutDir", "/DName=$setup", (Join-Path $PSScriptRoot 'installer.iss'))
    foreach ($file in "$name.zip", "$setup.exe") {
        $path = Join-Path $OutDir $file
        $hash = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLower()
        [IO.File]::WriteAllText("$path.sha256", "$hash  $file`n")
        Write-Host "made $file ($((Get-Item -LiteralPath $path).Length) bytes), sha256 $hash"
    }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $oldFlags
    Set-Location $previous
}
