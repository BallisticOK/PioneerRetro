$ErrorActionPreference = 'Stop'
$repo = 'BallisticOK/PioneerRetro'
$root = Split-Path $PSScriptRoot -Parent
$gh = Get-Command gh.exe -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source
if (!$gh) { $gh = Join-Path $env:ProgramFiles 'GitHub CLI\gh.exe' }
if (!(Test-Path $gh)) { throw 'GitHub CLI is required' }
$env:PATH = "$(Split-Path $gh -Parent);$env:PATH"
$login = & $gh api user --jq .login
if ($LASTEXITCODE -or $login -ne 'BallisticOK') { throw 'Authenticate GitHub CLI as BallisticOK before publishing.' }
Push-Location $root
try {
    $remote = git remote get-url origin 2>$null
    if ($LASTEXITCODE -eq 0 -and $remote -notin @("https://github.com/$repo.git", "https://github.com/$repo", "git@github.com:$repo.git")) {
        throw 'Origin points to an unexpected repository'
    }
    & $gh repo view $repo --json nameWithOwner 2>$null
    if ($LASTEXITCODE -ne 0) {
        & $gh repo create $repo --public --description 'RETRO digital audio receiver for Windows and web'
        if ($LASTEXITCODE) { throw 'Repository creation failed' }
    }
    if (!$remote) { git remote add origin "https://github.com/$repo.git"; if ($LASTEXITCODE) { throw 'Could not add origin' } }
    git push -u origin main
    if ($LASTEXITCODE) { throw 'Source push failed' }
    & "$PSScriptRoot\publish-archive.ps1"
} finally { Pop-Location }

