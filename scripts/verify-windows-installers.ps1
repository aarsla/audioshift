# Unpacks the built MSI and NSIS installers and fails if any packaged binary
# imports a Visual C++ or DirectML DLL that the installer does not ship.
$ErrorActionPreference = "Stop"

$root = Split-Path $PSScriptRoot -Parent
$bundle = Join-Path $root "src-tauri/target/release/bundle"
$work = Join-Path ([IO.Path]::GetTempPath()) "audioshift-verify-$([guid]::NewGuid())"

$vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio/Installer/vswhere.exe"
$dumpbin = & $vswhere -latest -products * -find "VC/Tools/MSVC/**/bin/Hostx64/x64/dumpbin.exe" | Select-Object -Last 1
if (-not $dumpbin) { throw "dumpbin.exe not found" }

$msi = @(Get-ChildItem (Join-Path $bundle "msi/*.msi"))
$nsis = @(Get-ChildItem (Join-Path $bundle "nsis/*-setup.exe"))
if ($msi.Count -ne 1 -or $nsis.Count -ne 1) {
    throw "Expected one MSI and one NSIS installer, found $($msi.Count) and $($nsis.Count)"
}

$msiDir = Join-Path $work "msi"
$nsisDir = Join-Path $work "nsis"
New-Item -ItemType Directory -Force $msiDir, $nsisDir | Out-Null

$process = Start-Process msiexec -ArgumentList "/a `"$($msi[0].FullName)`" /qn TARGETDIR=`"$msiDir`"" -Wait -PassThru
if ($process.ExitCode -ne 0) { throw "MSI extraction failed with exit code $($process.ExitCode)" }
7z x -y "-o$nsisDir" $nsis[0].FullName | Out-Null
if ($LASTEXITCODE -ne 0) { throw "NSIS extraction failed with exit code $LASTEXITCODE" }

$failed = $false
foreach ($dir in $msiDir, $nsisDir) {
    $exe = @(Get-ChildItem $dir -Recurse -Filter "audioshift.exe")
    if ($exe.Count -ne 1) { throw "Expected one audioshift.exe in $dir, found $($exe.Count)" }

    $binaries = @(Get-ChildItem $exe[0].Directory -File | Where-Object { $_.Extension -in ".exe", ".dll" })
    $shipped = $binaries.Name
    "$(Split-Path $dir -Leaf): $($shipped -join ', ')"

    foreach ($binary in $binaries) {
        $output = & $dumpbin /nologo /dependents $binary.FullName
        if ($LASTEXITCODE -ne 0) { throw "dumpbin failed on $($binary.Name)" }
        $needed = $output | ForEach-Object { $_.Trim() } |
            Where-Object { $_ -match '^(msvcp|vcruntime|concrt|vcomp|directml)[^\s]*\.dll$' }
        foreach ($dll in $needed) {
            if ($shipped -notcontains $dll) {
                "::error::$(Split-Path $dir -Leaf) installer: $($binary.Name) needs $dll, which is not shipped"
                $failed = $true
            }
        }
    }
}
if ($failed) { exit 1 }
"All required runtime DLLs are shipped."
