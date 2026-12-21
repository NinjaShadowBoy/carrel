# Build the Vue web UI (unless -SkipWeb) and compile release binary/binaries into dist/.
# Usage: scripts/build.ps1 [-SkipWeb] [-ForceWeb] [-Tauri] [-All]
param(
    [switch]$SkipWeb,
    [switch]$ForceWeb,
    [switch]$Tauri,
    [switch]$All
)
$ErrorActionPreference = "Stop"
$buildHeadless = (-not $Tauri) -or $All
$buildTauri = $Tauri -or $All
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
$cargoArgs = @("build", "--release")
if ($buildHeadless) { $cargoArgs += @("-p", "carrel-rs") }
if ($buildTauri) { $cargoArgs += @("-p", "carrel-tauri") }
Write-Host "Building release target(s): $($cargoArgs -join ' ')"
& cargo @cargoArgs
if ($LASTEXITCODE -ne 0) { throw "cargo $($cargoArgs -join ' ') failed" }

$distDir = Join-Path $root "dist"
New-Item -ItemType Directory -Force $distDir | Out-Null

function Copy-ReleaseBinary {
    param([string]$BinName, [string]$OutName)
    $candidates = @(
        (Join-Path $root "target\x86_64-pc-windows-gnu\release\$BinName"),
        (Join-Path $root "target\release\$BinName")
    )
    $built = $candidates | Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $built) {
        throw "Release binary not found in: $($candidates -join ', ')"
    }
    $outPath = Join-Path $distDir $OutName
    Copy-Item -Path $built -Destination $outPath -Force
    # Ensure the release binary does not inherit Low Mandatory Level from a
    # sandboxed ancestor folder, which would block browser launch and %APPDATA% writes.
    if (Get-Command icacls -ErrorAction SilentlyContinue) {
        icacls $outPath /setintegritylevel Medium | Out-Null
    }
    $sizeMb = [math]::Round((Get-Item $outPath).Length / 1MB, 2)
    Write-Host "Built $outPath ($sizeMb MB)"
}

$versionLine = Select-String -Path (Join-Path $root "Cargo.toml") -Pattern '^version = "([^"]+)"' | Select-Object -First 1
if (-not $versionLine) {
    throw "Could not read version from Cargo.toml"
}
$version = $versionLine.Matches[0].Groups[1].Value

if ($buildHeadless) { Copy-ReleaseBinary -BinName "carrel-rs.exe" -OutName "carrel-v$version-windows-amd64.exe" }
if ($buildTauri) { Copy-ReleaseBinary -BinName "carrel-tauri.exe" -OutName "carrel-desktop-v$version-windows-amd64.exe" }
