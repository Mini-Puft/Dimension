# Builds Dimension: a program folder under build-out\ and installer-out\Dimension-Setup.exe.
# Each run builds into a fresh folder, so a file left locked by a running copy can never make the installer pick up an old build.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$env:Path += ";$env:USERPROFILE\.cargo\bin"
$env:CARGO_TARGET_DIR = "$root\rust\target"
# The programs must not carry the folders, and with them the user name, of the computer they were built on.
$env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$env:USERPROFILE\.cargo=cargo", "--remap-path-prefix=$env:USERPROFILE\.rustup=rustup", "--remap-path-prefix=$root=Dimension", '-Clink-arg=/PDBALTPATH:%_PDB%') -join [char]0x1f
$out = "$root\build-out\rust-$(Get-Date -Format 'yyyyMMdd-HHmmss')\Dimension"
New-Item -ItemType Directory $out | Out-Null
function Assert-Done($what) { if ($LASTEXITCODE -ne 0) { Write-Host "BUILD FAILED: $what. No installer was made."; exit 1 } }

Push-Location "$root\rust"
try {
  # cargo reports progress on stderr, which must not count as a failure here
  $ErrorActionPreference = 'Continue'
  cargo build --release --locked -p dimension-window -p dimension-program -p dimension-splash -p dimension-workshop; Assert-Done 'the programs did not compile'
  $version = ((cargo pkgid -p dimension-window) -split '[#@]')[-1]
  cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-msvc | Out-File -Encoding utf8 "$out\..\metadata.json"; Assert-Done 'the list of libraries was not made'
  $ErrorActionPreference = 'Stop'
} finally { Pop-Location }

Copy-Item "$root\rust\target\release\Dimension.exe", "$root\rust\target\release\Dimension-mcp.exe", "$root\rust\target\release\Dimension-splash.exe" $out
# The Visual C++ runtime, from the newest redistributable folder of the build tools (not the debug one, which may not be passed on).
$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -property installationPath
$crt = Get-ChildItem "$vs\VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT" -Directory | Sort-Object { [version]$_.Parent.Parent.Name } | Select-Object -Last 1
foreach ($n in 'vcruntime140.dll', 'vcruntime140_1.dll') { Copy-Item "$($crt.FullName)\$n" $out }
# The licensed standards stay on this computer: only what may be given to anyone goes into the program (see data\library).
robocopy "$root\data" "$out\data" /E /XD __pycache__ "$root\data\standards" /XF *.py *.pyc /NFL /NDL /NJH /NJS | Out-Null
if ($LASTEXITCODE -ge 8) { Write-Host 'BUILD FAILED: the data folder was not copied.'; exit 1 }
$workshop = "$root\rust\target\release\workshop.exe"  # the chores around the program; it is not part of it
& $workshop shareable $out; Assert-Done 'something in the folder may not be passed on'
& $workshop licences "$out\..\metadata.json" "$out\RUST_LIBRARIES.txt"; Assert-Done 'the licences were not gathered'

# The folder must work by itself: no libraries or data from the source tree, no Python.
$env:Path = "$env:SystemRoot\System32;$env:SystemRoot"
$tools = & "$out\Dimension-mcp.exe" tools; Assert-Done 'the program does not start from its folder'
if (-not $tools) { Write-Host 'BUILD FAILED: the program lists no tools.'; exit 1 }

if ($args -notcontains '-FolderOnly') {
  $iscc = @("$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
  if (-not $iscc) { Write-Host 'Inno Setup 6 not found: winget install JRSoftware.InnoSetup'; exit 1 }
  & $iscc /Qp "/DDistDir=build-out\$(Split-Path (Split-Path $out) -Leaf)" "/DAppVersion=$version" "$root\packaging\Dimension.iss"; Assert-Done 'the installer was not made'
  Write-Host "Installer: $root\installer-out\Dimension-Setup.exe"
}
Write-Host "Program folder: $out (version $version, $([math]::Round((Get-ChildItem $out -Recurse | Measure-Object Length -Sum).Sum / 1MB)) MB)"
