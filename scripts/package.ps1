# Run from a checkout with Rust MSVC and Node.js in PATH.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    $version = ((Get-Content Cargo.toml | Select-String '^version = "([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value)
    if (-not $version) { throw 'Missing version' }
    cargo build --release --locked
    if ($LASTEXITCODE) { throw 'Rust build failed' }
    $name = "Schema-Studio-$version"
    $dir = Join-Path $root "dist/$name"
    $null = New-Item -ItemType Directory -Force "$dir/plugins", "$dir/docs"
    Copy-Item -LiteralPath "target/release/schema-studio.exe" -Destination "$dir/$name.exe"
    Copy-Item -LiteralPath README.md,CONTRIBUTING.md,LICENSE -Destination $dir
    Copy-Item -Path docs/*.md,docs/*.svg,docs/*.png,docs/*.mp4,docs/*.gif -Destination "$dir/docs"
    Copy-Item -LiteralPath examples -Destination $dir -Recurse -Force
    Copy-Item -LiteralPath plugins/package.json,plugins/package-lock.json -Destination "$dir/plugins"
    foreach ($folder in 'mysql','mongodb','sequelize','typescript','migration-report') {
        $null = New-Item -ItemType Directory -Force "$dir/plugins/$folder"
        Get-ChildItem -LiteralPath "plugins/$folder" -File | Where-Object { $_.Extension -in '.json','.cjs' } | Copy-Item -Destination "$dir/plugins/$folder"
    }
    npm.cmd ci --prefix "$dir/plugins" --ignore-scripts --no-audit --no-fund
    if ($LASTEXITCODE) { throw 'Plugin dependency install failed' }
    tar.exe -a -cf "dist/$name-windows-x64.zip" -C dist $name
    if ($LASTEXITCODE) { throw 'Archive failed' }
    Get-FileHash "dist/$name-windows-x64.zip"
} finally {
    Pop-Location
}
