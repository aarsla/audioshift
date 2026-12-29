# Collects the DLLs that audioshift.exe needs but Windows may not have.
# tauri.windows-bundle.conf.json adds them to the MSI and NSIS installers.
$ErrorActionPreference = "Stop"

$root = Split-Path $PSScriptRoot -Parent
$dest = Join-Path $root "src-tauri/windows-runtime"
New-Item -ItemType Directory -Force $dest | Out-Null

# Visual C++ runtime, from the newest redistributable in Visual Studio.
$vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio/Installer/vswhere.exe"
$vs = & $vswhere -latest -products * -property installationPath
if (-not $vs) { throw "Visual Studio not found" }

$crt = Get-ChildItem (Join-Path $vs "VC/Redist/MSVC") -Directory |
    Where-Object { $_.Name -match '^\d+(\.\d+)+$' } |
    Sort-Object { [version]$_.Name } -Descending |
    ForEach-Object { Get-ChildItem (Join-Path $_.FullName "x64") -Directory -Filter "Microsoft.VC*.CRT" -ErrorAction SilentlyContinue } |
    Select-Object -First 1
if (-not $crt) { throw "Visual C++ redistributable DLLs not found under $vs" }

foreach ($dll in "msvcp140.dll", "msvcp140_1.dll", "vcruntime140.dll", "vcruntime140_1.dll") {
    Copy-Item (Join-Path $crt.FullName $dll) $dest -Force
}

# Must match the DirectML version that the locked ort-sys crate links against.
$version = "1.15.4"
$sha256 = "9c9e6d822561c6c41b90e6994b3e8857cf1d66dbfb1e0c4c799c7c89b4e92da1"
$work = Join-Path ([IO.Path]::GetTempPath()) "directml-$version"
New-Item -ItemType Directory -Force $work | Out-Null
$zip = Join-Path $work "directml.zip"
Invoke-WebRequest "https://api.nuget.org/v3-flatcontainer/microsoft.ai.directml/$version/microsoft.ai.directml.$version.nupkg" -OutFile $zip
Expand-Archive $zip (Join-Path $work "package") -Force
$directml = Join-Path $work "package/bin/x64-win/DirectML.dll"
$actual = (Get-FileHash $directml -Algorithm SHA256).Hash
if ($actual -ne $sha256) { throw "DirectML.dll checksum mismatch: $actual" }
Copy-Item $directml $dest -Force

Get-ChildItem $dest | ForEach-Object { "{0} {1}" -f $_.Name, $_.VersionInfo.FileVersion }
