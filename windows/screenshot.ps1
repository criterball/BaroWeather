# Regenerate docs/screenshots/windows-dashboard.png with the default sample
# location (London) in a throwaway data folder. The app captures its own window
# and writes a PNG without metadata, then this script closes it.
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
$root = Split-Path -Parent $here
$cargo = if ($env:CARGO_BIN) { $env:CARGO_BIN } else { 'cargo' }
Push-Location $here
try {
    & $cargo build --release --quiet
    if ($LASTEXITCODE -ne 0) { throw 'release build failed' }
} finally { Pop-Location }

$data = Join-Path ([IO.Path]::GetTempPath()) ("bw-shot-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $data | Out-Null
$out = if ($args.Count -gt 0) { $args[0] } else { Join-Path $root 'docs\screenshots\windows-dashboard.png' }
Remove-Item $out -ErrorAction SilentlyContinue
$env:BAROWEATHER_DATA = $data
$env:BAROWEATHER_SCREENSHOT = $out
$p = Start-Process -FilePath (Join-Path $here 'target\release\baroweather-win.exe') -PassThru
for ($i = 0; $i -lt 80 -and -not (Test-Path $out); $i++) { Start-Sleep -Milliseconds 500 }
Start-Sleep -Seconds 1
if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }
Remove-Item $data -Recurse -Force
Remove-Item Env:BAROWEATHER_DATA, Env:BAROWEATHER_SCREENSHOT
if (Test-Path $out) { "Updated $out" } else { throw 'No screenshot was written' }
