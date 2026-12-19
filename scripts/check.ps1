param(
    # Headless-only gate: skip compiling the Tauri desktop shell.
    [switch]$SkipTauri
)
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')

# The server embeds web/dist; cargo test checks embedded serving directly.
$dist = Join-Path $PSScriptRoot '..\web\dist\index.html'
if (-not (Test-Path $dist)) { Write-Host 'ERROR: web UI not built (run bun run build in web/)'; exit 1 }

Write-Host 'Running format check: cargo fmt --all -- --check'
cargo fmt --all -- --check
if ($LASTEXITCODE -ne 0) { Write-Host 'ERROR: format check failed'; exit $LASTEXITCODE }

Write-Host 'Running cargo check'
cargo check
if ($LASTEXITCODE -ne 0) { Write-Host 'ERROR: cargo check failed'; exit $LASTEXITCODE }

Write-Host 'Running cargo test'
cargo test
if ($LASTEXITCODE -ne 0) { Write-Host 'ERROR: cargo test failed'; exit $LASTEXITCODE }

Write-Host 'Running strict clippy: cargo clippy --all-targets -- -D warnings'
cargo clippy --all-targets -- -D warnings
if ($LASTEXITCODE -ne 0) { Write-Host 'ERROR: strict clippy failed'; exit $LASTEXITCODE }

if ($SkipTauri) {
    Write-Host '[skip] Tauri shell check (-SkipTauri)'
} else {
    Write-Host 'Running Tauri shell check: cargo check -p carrel-tauri'
    cargo check -p carrel-tauri
    if ($LASTEXITCODE -ne 0) { Write-Host 'ERROR: Tauri shell check failed (use -SkipTauri for headless-only checks)'; exit $LASTEXITCODE }
}

Write-Host 'Running frontend typecheck & tests: bun run typecheck && bun run test'
$web = (Resolve-Path (Join-Path $PSScriptRoot '..\web')).Path
bun "--cwd=$web" run typecheck
if ($LASTEXITCODE -ne 0) { Write-Host 'ERROR: frontend typecheck failed'; exit $LASTEXITCODE }
bun "--cwd=$web" run test
if ($LASTEXITCODE -ne 0) { Write-Host 'ERROR: frontend tests failed'; exit $LASTEXITCODE }
bun "--cwd=$web" run check:structure
if ($LASTEXITCODE -ne 0) { Write-Host 'ERROR: frontend structure ratchet failed'; exit $LASTEXITCODE }

Write-Host 'all checks passed'
exit 0
