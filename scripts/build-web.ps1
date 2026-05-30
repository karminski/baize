# Build Baize Web UI static export + Rust release binary
param(
    [switch]$SkipRust
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)

Write-Host "==> Building Next.js static export..."
Push-Location (Join-Path $Root "web")
if (-not (Test-Path "node_modules")) {
    npm install
}
npm run build
Pop-Location

if (-not (Test-Path (Join-Path $Root "web/out/index.html"))) {
    throw "web/out/index.html not found after build"
}

if (-not $SkipRust) {
    Write-Host "==> Building baize-cli release..."
    Push-Location $Root
    cargo build --release -p baize-cli
    Pop-Location
    Write-Host "Done. Run: .\target\release\baize.exe"
} else {
    Write-Host "Skipped Rust build. Static UI at web/out/"
}
