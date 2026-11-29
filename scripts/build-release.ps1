param([switch]$SkipTests)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Push-Location $root
try {
    $version = [regex]::Match((Get-Content desktop/Cargo.toml -Raw), '(?m)^version = "(\d+\.\d+\.\d+)"').Groups[1].Value
    if (!$version) { throw 'Desktop version missing' }
    $cargo = Get-Command cargo -ErrorAction SilentlyContinue
    if ($cargo) {
        if (!$SkipTests) {
            if ($env:GITHUB_ACTIONS -eq 'true') {
                cargo test --locked --manifest-path desktop/Cargo.toml -- --skip real_output_and_transport --skip native_radio_http_playback
            } else {
                cargo test --locked --manifest-path desktop/Cargo.toml
            }
            if ($LASTEXITCODE) { throw 'Rust tests failed' }
        }
        cargo build --locked --release --manifest-path desktop/Cargo.toml
    } else {
        if (!$SkipTests) { cmd /c desktop\build-local.cmd test --locked; if ($LASTEXITCODE) { throw 'Rust tests failed' } }
        cmd /c desktop\build-local.cmd build --locked --release
    }
    if ($LASTEXITCODE) { throw 'Desktop build failed' }
    New-Item -ItemType Directory -Force dist | Out-Null
    Copy-Item desktop/target/release/pioneer-retro.exe "dist/PioneerRetro-$version-x64.exe" -Force
    $iscc = @(
        (Get-Command ISCC.exe -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source),
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
        "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
    ) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
    if (!$iscc) { throw 'Inno Setup 6 compiler is required' }
    & $iscc "/DAppVersion=$version" desktop/installer/PioneerRetro.iss
    if ($LASTEXITCODE) { throw 'Installer compilation failed' }
    Push-Location web
    try {
        npm.cmd ci
        if ($LASTEXITCODE) { throw 'npm ci failed' }
        npm.cmd run build
        if ($LASTEXITCODE) { throw 'Web build failed' }
    } finally { Pop-Location }
    Compress-Archive -Path web/index.html,web/css,web/js,web/radio,web/README.md -DestinationPath "dist/PioneerRetro-Web-$version.zip" -Force
    $assets = @("dist/PioneerRetro-$version-x64.exe", "dist/PioneerRetro-Setup-$version-x64.exe", "dist/PioneerRetro-Web-$version.zip")
    $assets | ForEach-Object { $h = Get-FileHash $_ -Algorithm SHA256; "$($h.Hash.ToLowerInvariant())  $(Split-Path $_ -Leaf)" } |
        Set-Content "dist/SHA256SUMS-$version.txt" -Encoding ascii
    Get-Item -Path ($assets + "dist/SHA256SUMS-$version.txt") | Select-Object Name, Length
} finally { Pop-Location }

