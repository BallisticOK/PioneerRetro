param([string]$Repository = 'BallisticOK/PioneerRetro')
$ErrorActionPreference = 'Stop'
if ($Repository -ne 'BallisticOK/PioneerRetro') { throw 'Unexpected repository' }
$login = gh api user --jq .login
if ($LASTEXITCODE -or $login -ne 'BallisticOK') { throw 'Sign into gh as BallisticOK first' }
$root = Split-Path $PSScriptRoot -Parent
$dist = Join-Path $root 'dist'
$versions = Get-ChildItem $dist -File | ForEach-Object {
    if ($_.Name -match '^PioneerRetro-(\d+\.\d+\.\d+)-x64\.exe$') { $Matches[1] }
} | Where-Object { [version]$_ -le [version]'0.2.12' } | Sort-Object { [version]$_ } -Unique
foreach ($version in $versions) {
    $tag = "v$version"
    $ErrorActionPreference = 'Continue'
    gh release view $tag --repo $Repository --json tagName 2>$null
    $exists = $LASTEXITCODE -eq 0
    $ErrorActionPreference = 'Stop'
    if ($exists) { Write-Host "$tag already exists"; continue }
    $files = @(Get-ChildItem $dist -File | Where-Object {
        $_.Name -in @("PioneerRetro-$version-x64.exe", "PioneerRetro-Setup-$version-x64.exe", "PioneerRetro-Web-$version.zip")
    } | Select-Object -ExpandProperty FullName)
    $notes = 'Historical binary archive from the original local distributions. The source snapshot attached by GitHub represents the repository import, since historical source commits were unavailable.'
    if ($files.Count -lt 2) { $notes += ' Only the original portable build was available.' }
    gh release create $tag @files --repo $Repository --title "Pioneer Retro $tag (archive)" --notes $notes --latest=false
    if ($LASTEXITCODE) { throw "Unable to publish $tag" }
}

