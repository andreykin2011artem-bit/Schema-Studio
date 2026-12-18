# Build the standalone 64-bit Windows release executable.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    $versionLine = Get-Content Cargo.toml | Select-String '^version = "([0-9]+\.[0-9]+\.[0-9]+)"$' | Select-Object -First 1
    if (-not $versionLine) { throw 'Missing or invalid release version' }
    $version = $versionLine.Matches[0].Groups[1].Value
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw 'Rust build failed' }
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
    $binary = Join-Path $target 'release/schema-studio.exe'
    $null = New-Item -ItemType Directory -Force (Join-Path $root 'dist')
    $output = Join-Path $root "dist/Schema-Studio-$version-windows-x64.exe"
    Copy-Item -LiteralPath $binary -Destination $output
    Get-FileHash -LiteralPath $output -Algorithm SHA256
} finally {
    Pop-Location
}
