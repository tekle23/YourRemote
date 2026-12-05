Write-Host "YourRemote :: full local dev stack" -ForegroundColor Cyan

$repo = Split-Path -Parent $PSScriptRoot
Push-Location $repo
try {
    if (Get-Command docker -ErrorAction SilentlyContinue) {
        Write-Host "Starting PostgreSQL and Redis..." -ForegroundColor Yellow
        docker compose up -d postgres redis
    } else {
        Write-Host "Docker not found; ensure DATABASE_URL points at a reachable PostgreSQL." -ForegroundColor Yellow
    }

    Write-Host "Launching backend window..." -ForegroundColor Yellow
    Start-Process powershell -ArgumentList "-NoExit", "-ExecutionPolicy", "Bypass", "-File", (Join-Path $PSScriptRoot "dev-backend.ps1")

    Write-Host "Launching desktop dev server on http://localhost:1420 ..." -ForegroundColor Yellow
    npm run dev:desktop
} finally {
    Pop-Location
}
