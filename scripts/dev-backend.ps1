Write-Host "YourRemote :: backend development server" -ForegroundColor Cyan

$repo = Split-Path -Parent $PSScriptRoot
$backend = Join-Path $repo "backend"
$python = Join-Path $backend ".venv\Scripts\python.exe"

if (-not $env:DATABASE_URL -and -not (Test-Path (Join-Path $repo ".env"))) {
    $env:DATABASE_URL = "sqlite+aiosqlite:///./yourremote.db"
    Write-Host "No .env or DATABASE_URL found; using local SQLite at backend/yourremote.db." -ForegroundColor Yellow
}

if (-not $env:CORS_ORIGINS -and -not (Test-Path (Join-Path $repo ".env"))) {
    $env:CORS_ORIGINS = '["http://localhost:1420","http://127.0.0.1:1420","http://tauri.localhost","https://tauri.localhost","tauri://localhost"]'
}

if ($env:DEBUG -and $env:DEBUG -notin @("1", "0", "true", "false", "yes", "no", "on", "off")) {
    $env:DEBUG = "true"
    Write-Host "Ignoring invalid inherited DEBUG value; enabling development debug mode." -ForegroundColor Yellow
}

if (-not (Test-Path $python)) {
    Write-Host "Creating virtual environment..." -ForegroundColor Yellow
    python -m venv (Join-Path $backend ".venv")
    & $python -m pip install --upgrade pip
    & $python -m pip install -r (Join-Path $backend "requirements-dev.txt")
}

Push-Location $backend
try {
    & $python -m uvicorn app.main:app --reload --host 127.0.0.1 --port 8000
} finally {
    Pop-Location
}
