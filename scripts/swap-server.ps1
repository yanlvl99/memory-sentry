# Swap the running server for a freshly built one without restarting Spotify: the old
# instance releases its limits and exits, the plugin reconnects on its next poll. Usage:
#   powershell -ExecutionPolicy Bypass -File scripts\swap-server.ps1
#   powershell -ExecutionPolicy Bypass -File scripts\swap-server.ps1 -SkipBuild

param([switch]$SkipBuild)

$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
$Target = Join-Path $Root 'server\target\x86_64-pc-windows-msvc\release\memory-sentry-server.exe'

if (-not $SkipBuild) {
    cargo build --release --manifest-path (Join-Path $Root 'server\Cargo.toml') --target x86_64-pc-windows-msvc --locked
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE." }
}

if (-not (Test-Path -LiteralPath $Target)) { throw "Built server not found at $Target." }

& $Target --swap $Target
exit $LASTEXITCODE
