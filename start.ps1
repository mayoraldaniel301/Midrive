<#
  MiDrive — arranque del servidor.
  Uso:  .\start.ps1        (se sitúa solo en la carpeta del proyecto)
  Deja el servidor en primer plano; Ctrl+C lo para.
  Pensado también para el Programador de tareas de Windows
  (ver README, "Arranque automático con Windows").
  El acceso desde fuera de casa NO se abre aquí: lo publica Tailscale Serve
  por HTTPS solo dentro de tu tailnet (el servidor sigue en 127.0.0.1:18080).
#>
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Write-Host "No se encuentra 'cargo'. Instala Rust desde https://www.rustup.rs" -ForegroundColor Red
    exit 1
}

if (-not (Test-Path 'frontend\dist\index.html')) {
    Write-Host "AVISO: no existe frontend\dist todavía. Compila la web con:" -ForegroundColor Yellow
    Write-Host "  cd frontend; npm install; npm run build"
    Write-Host "Sin eso, Rust responderá 404 al abrir http://127.0.0.1:18080" -ForegroundColor Yellow
}

$enUso = Get-NetTCPConnection -LocalPort 18080 -State Listen -ErrorAction SilentlyContinue
if ($enUso) {
    Write-Host "El puerto 18080 ya está en uso (¿MiDrive ya está en marcha?)." -ForegroundColor Yellow
    exit 1
}

if (Get-Command tailscale -ErrorAction SilentlyContinue) {
    Write-Host "Tailscale Serve (publica 127.0.0.1:18080 solo en tu tailnet):"
    tailscale serve status
} else {
    Write-Host "Sugerencia: instala Tailscale para acceder desde el móvil fuera de casa (ver README, Fase 5)."
}

Write-Host ""
Write-Host "Arrancando MiDrive en http://127.0.0.1:18080  (Ctrl+C para parar)..."
cargo run
