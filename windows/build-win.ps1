# Build BaroWeather for Windows: tests (windows + shared core), release build,
# and a portable single .exe in dist/windows/. Needs Rust stable for
# x86_64-pc-windows-msvc (Visual Studio Build Tools) or x86_64-pc-windows-gnu
# (MinGW-w64 with windres on PATH).
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
$root = Split-Path -Parent $here
$cargo = if ($env:CARGO_BIN) { $env:CARGO_BIN } else { 'cargo' }
$version = (Select-String -Path (Join-Path $here 'Cargo.toml') -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value

# Keep local folder names (user name, home path) out of the binary.
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
# rustc uses the LAST matching prefix, so the most specific comes last.
$env:RUSTFLAGS = "$env:RUSTFLAGS --remap-path-prefix=$env:USERPROFILE=/home --remap-path-prefix=$cargoHome=/cargo --remap-path-prefix=$root=/src".Trim()

Push-Location $here
try {
    & $cargo test --quiet
    if ($LASTEXITCODE -ne 0) { throw 'windows tests failed' }
    Push-Location (Join-Path $root 'core')
    try {
        & $cargo test --quiet   # the shared core must still pass
        if ($LASTEXITCODE -ne 0) { throw 'core tests failed' }
    } finally { Pop-Location }
    & $cargo build --release
    if ($LASTEXITCODE -ne 0) { throw 'release build failed' }
} finally { Pop-Location }

$out = Join-Path $root 'dist\windows'
New-Item -ItemType Directory -Path $out -Force | Out-Null
$exe = Join-Path $out "BaroWeather-$version-windows-x64.exe"
Copy-Item (Join-Path $here 'target\release\baroweather-win.exe') $exe -Force
Get-Item $exe | Select-Object Name, Length, LastWriteTime | Format-Table -AutoSize
