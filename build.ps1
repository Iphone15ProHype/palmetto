[CmdletBinding()]
param(
    [switch]$Clean,
    [switch]$DebugBuild
)

$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

function Step($msg) { Write-Host "`n==> $msg" -ForegroundColor Cyan }
function Fail($msg) { Write-Host "`nBuild failed: $msg" -ForegroundColor Red; exit 1 }

Step 'Checking tools'
foreach ($tool in 'cargo', 'rustup') {
    if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) {
        Fail "$tool was not found. Install Rust from https://rustup.rs and open a new terminal."
    }
}
Write-Host ("  " + (cargo --version))

$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$haveMsvc = (Test-Path $vswhere) -and
    (& $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath)
if (-not $haveMsvc) {
    Fail ('the Visual Studio C++ build tools were not found. Install "Build Tools for Visual Studio" ' +
          'with the "Desktop development with C++" workload, then run this again.')
}
Write-Host '  MSVC build tools found'

$target = 'x86_64-pc-windows-msvc'
if ((rustup target list --installed) -notcontains $target) {
    Step "Adding Rust target $target"
    rustup target add $target
    if ($LASTEXITCODE) { Fail "could not add the $target target" }
}

$profileArgs = @(if (-not $DebugBuild) { '--release' })
$profileDir  = if ($DebugBuild) { 'debug' } else { 'release' }
$trainerDir  = 'mods/examples/trainer'
$trainerDll  = 'palmetto_trainer.dll'

if ($Clean) {
    Step 'Cleaning'
    Push-Location $trainerDir; cargo clean; Pop-Location
    cargo clean
    if (Test-Path dist) { Remove-Item dist -Recurse -Force }
}

$sep = [char]0x1F
$remap = @(
    "--remap-path-prefix=$PSScriptRoot=palmetto",
    "--remap-path-prefix=$env:USERPROFILE\.cargo=cargo",
    "--remap-path-prefix=$env:USERPROFILE\.rustup=rustup",
    "--remap-path-prefix=$env:USERPROFILE=user"
)
$modFlags = @('-C', 'link-arg=/NOENTRY', '-C', 'link-arg=/NODEFAULTLIB', '-C', 'link-arg=/DYNAMICBASE') + $remap
$exeFlags = @('-C', 'target-feature=+crt-static') + $remap
$savedFlags = $env:RUSTFLAGS
$savedEncoded = $env:CARGO_ENCODED_RUSTFLAGS
$env:RUSTFLAGS = $null

try {
    Step 'Building the trainer'
    $env:CARGO_ENCODED_RUSTFLAGS = $modFlags -join $sep
    Push-Location $trainerDir
    try {
        cargo build @profileArgs
        if ($LASTEXITCODE) { Fail 'the trainer did not build' }
    } finally { Pop-Location }
    $dll = Join-Path $trainerDir "target/$target/$profileDir/$trainerDll"
    if (-not (Test-Path $dll)) { Fail "expected $dll after building the trainer" }

    Step 'Building Palmetto.exe'
    $env:CARGO_ENCODED_RUSTFLAGS = $exeFlags -join $sep
    cargo build @profileArgs -p palmetto-inject
    if ($LASTEXITCODE) { Fail 'Palmetto.exe did not build' }

    Step 'Building Palmetto.dll (native mod for VODKA / Larp)'
    cargo build @profileArgs -p palmetto-native
    if ($LASTEXITCODE) { Fail 'Palmetto.dll did not build' }
} finally {
    $env:RUSTFLAGS = $savedFlags
    $env:CARGO_ENCODED_RUSTFLAGS = $savedEncoded
}

Step 'Copying Palmetto.exe to .\dist'
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item "target/$profileDir/Palmetto.exe" dist -Force
Copy-Item "target/$profileDir/palmetto_native.dll" (Join-Path dist 'Palmetto.dll') -Force

Write-Host "`nDone." -ForegroundColor Green
Get-ChildItem dist -Include *.exe, *.dll -Recurse | ForEach-Object {
    '  {0,-16} {1,8:N0} KB' -f $_.Name, ($_.Length / 1KB)
}
Write-Host "`nStart the game, then run dist\Palmetto.exe (--auto waits for it, --remove takes it out)."
Write-Host "Or put dist\Palmetto.dll in VODKA's mods folder: it loads with the game, its log is Palmetto.log beside it."
