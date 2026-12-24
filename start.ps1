<#
  MiDrive — arranque del servidor.
  Uso:  .\start.ps1        (se sitúa solo en la carpeta del proyecto)
  Si existe midrive.exe junto a este script lo ejecuta directamente
  (entrega compilada, sin Rust ni Node); si no, usa `cargo run` (desarrollo).
  Pensado también para el Programador de tareas de Windows
  (ver README, "Arranque automático con Windows").
#>
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

if (-not (Test-Path 'frontend\dist\index.html')) {
    Write-Host "AVISO: no existe frontend\dist todavía. Compila la web con:" -ForegroundColor Yellow
    Write-Host "  cd frontend; npm install; npm run build"
    Write-Host "Sin eso, el servidor responderá 404 al abrir http://127.0.0.1:18080" -ForegroundColor Yellow
}

$enUso = Get-NetTCPConnection -LocalPort 18080 -State Listen -ErrorAction SilentlyContinue
if ($enUso) {
    Write-Host "El puerto 18080 ya está en uso (¿MiDrive ya está en marcha?)." -ForegroundColor Yellow
    exit 1
}

if (Get-Command tailscale -ErrorAction SilentlyContinue) {
    Write-Host "Tailscale Serve (publica 127.0.0.1:18080 solo en tu tailnet):"
    tailscale serve status
}

Write-Host ""
Write-Host "Arrancando MiDrive en http://127.0.0.1:18080  (Ctrl+C para parar)..."
if (Test-Path 'midrive.exe') {
    & .\midrive.exe
} else {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        Write-Host "No se encuentra 'cargo' ni 'midrive.exe'. Instala Rust desde https://www.rustup.rs o usa la entrega compilada." -ForegroundColor Red
        exit 1
    }
    cargo run
}
