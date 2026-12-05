Write-Host "YourRemote :: create bootstrap admin" -ForegroundColor Cyan

$repo = Split-Path -Parent $PSScriptRoot
$backend = Join-Path $repo "backend"
$python = Join-Path $backend ".venv\Scripts\python.exe"

Push-Location $backend
try {
    & $python -m app.scripts.create_admin
    exit $LASTEXITCODE
} finally {
    Pop-Location
}
