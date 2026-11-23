$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')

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

Write-Host 'all checks passed'
exit 0
