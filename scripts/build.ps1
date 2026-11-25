# Build the Vue web UI (unless -SkipWeb) and compile the release binary into dist/carrel-windows-amd64.exe.
# Usage: scripts/build.ps1 [-SkipWeb] [-ForceWeb]
param(
    [switch]$SkipWeb,
    [switch]$ForceWeb
)
$ErrorActionPreference = "Stop"
$root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$webRoot = (Resolve-Path (Join-Path $root "web")).Path

function Get-WebStamp {
    $inputs = @()
    foreach ($rel in @("package.json", "nuxt.config.ts", "tsconfig.json")) {
        $p = Join-Path $webRoot $rel
        if (Test-Path $p) { $inputs += @(Get-Item $p) }
    }
    $inputs += @(Get-ChildItem (Join-Path $webRoot "bun.lock*") -File -ErrorAction SilentlyContinue)
    foreach ($dir in @("app", "public", "pwa", "scripts")) {
        $sub = Join-Path $webRoot $dir
        if (Test-Path $sub) { $inputs += @(Get-ChildItem $sub -Recurse -File) }
    }
    $lines = foreach ($f in ($inputs | Sort-Object FullName)) {
        $rel = $f.FullName.Substring($webRoot.Length).TrimStart('\', '/')
        "$rel=$((Get-FileHash $f.FullName -Algorithm SHA256).Hash)"
    }
    $bytes = [System.Text.Encoding]::UTF8.GetBytes(($lines -join "`n"))
    $ms = New-Object System.IO.MemoryStream(, $bytes)
    try { (Get-FileHash -InputStream $ms -Algorithm SHA256).Hash } finally { $ms.Dispose() }
}

$distWeb = Join-Path $webRoot "dist"
$stamp = Join-Path $distWeb ".build-stamp"
$hash = Get-WebStamp
$unchanged = (-not $ForceWeb) -and (Test-Path $stamp) -and ((Get-Content $stamp -Raw).Trim() -eq $hash)

if ($SkipWeb) {
    Write-Host "[skip] web-build (-SkipWeb)"
} elseif ($unchanged -and (Test-Path (Join-Path $distWeb "index.html"))) {
    Write-Host "[skip] web-build unchanged"
} else {
    Write-Host "Building web UI in $webRoot"
    Push-Location $webRoot
    try {
        bun install --frozen-lockfile
        if ($LASTEXITCODE -ne 0) { throw "bun install failed" }
        bun run build
        if ($LASTEXITCODE -ne 0) { throw "bun run build failed" }
    } finally { Pop-Location }
    New-Item -ItemType Directory -Force $distWeb | Out-Null
    Set-Content -Path $stamp -Value $hash -NoNewline
}

Set-Location $root
Write-Host "Building carrel-rs release binary..."
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed" }

$candidates = @(
    (Join-Path $root "target\x86_64-pc-windows-gnu\release\carrel-rs.exe"),
    (Join-Path $root "target\release\carrel-rs.exe")
)
$built = $candidates | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $built) {
    throw "Release binary not found in: $($candidates -join ', ')"
}

$distDir = Join-Path $root "dist"
New-Item -ItemType Directory -Force $distDir | Out-Null
$outPath = Join-Path $distDir "carrel-windows-amd64.exe"
Copy-Item -Path $built -Destination $outPath -Force
# Ensure the release binary does not inherit Low Mandatory Level from a
# sandboxed ancestor folder, which would block browser launch and %APPDATA% writes.
if (Get-Command icacls -ErrorAction SilentlyContinue) {
    icacls $outPath /setintegritylevel Medium | Out-Null
}
$sizeMb = [math]::Round((Get-Item $outPath).Length / 1MB, 2)
Write-Host "Built $outPath ($sizeMb MB)"
