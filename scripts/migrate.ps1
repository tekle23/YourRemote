param(
    [string]$Revision = "head"
)

Write-Host "YourRemote :: alembic upgrade $Revision" -ForegroundColor Cyan

$repo = Split-Path -Parent $PSScriptRoot
$backend = Join-Path $repo "backend"
$python = Join-Path $backend ".venv\Scripts\python.exe"

Push-Location $backend
try {
    & $python -m alembic upgrade $Revision
    exit $LASTEXITCODE
} finally {
    Pop-Location
}
