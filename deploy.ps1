# OFV Grain — Build, test and auto-deploy VST3 to FL Studio
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

Write-Host "==> Running DSP unit tests..." -ForegroundColor Cyan
cargo test --lib
if ($LASTEXITCODE -ne 0) {
    throw "DSP unit tests failed (exit code $LASTEXITCODE)"
}

Write-Host "==> Bundling release VST3/CLAP and installing to C:\Program Files\Common Files\VST3\..." -ForegroundColor Cyan
cargo xtask deploy
if ($LASTEXITCODE -ne 0) {
    throw "cargo xtask deploy failed (exit code $LASTEXITCODE)"
}

Write-Host "==> Done! Reload or scan OFV Grain in FL Studio." -ForegroundColor Green
