Write-Host "YourRemote :: backend checks" -ForegroundColor Cyan

$repo = Split-Path -Parent $PSScriptRoot
$backend = Join-Path $repo "backend"
$python = Join-Path $backend ".venv\Scripts\python.exe"

if (-not (Test-Path $python)) {
    Write-Error "No virtual environment found. Run scripts\dev-backend.ps1 first."
    exit 1
}

Push-Location $backend
try {
    & $python -m ruff check app tests
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    & $python -m pytest -q
    exit $LASTEXITCODE
} finally {
    Pop-Location
}
