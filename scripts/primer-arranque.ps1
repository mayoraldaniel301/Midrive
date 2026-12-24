<#
  MiDrive — primer arranque guiado.
  Crea config.toml desde config.example.toml, pide la carpeta de datos y
  genera los secretos locales (terabox.secrets.toml con key_salt aleatorio)
  SOLO en esta máquina. Ningún valor secreto va en el repositorio.

  Uso un solo vez:
    .\scripts\primer-arranque.ps1
    .\scripts\primer-arranque.ps1 -DataDir "E:\MiDrive\data" -Force
#>
param(
    [string]$DataDir,
    [switch]$Force
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root

if ((Test-Path 'config.toml') -and -not $Force) {
    Write-Host 'Ya existe config.toml; no se toca (usa -Force para rehacerlo).' -ForegroundColor Yellow
    exit 0
}
if (-not (Test-Path 'config.example.toml')) {
    throw 'No se encuentra config.example.toml. Ejecuta el script desde la raíz del proyecto.'
}

if (-not $DataDir) {
    $DataDir = Read-Host 'Carpeta de datos (blobs + base de datos), p. ej. E:\MiDrive\data [.\data]'
    if (-not $DataDir.Trim()) { $DataDir = '.\data' }
}
New-Item -ItemType Directory -Force -Path $DataDir | Out-Null
$dataDirToml = ($DataDir.Trim() -replace '\\', '\\')

$cfg = Get-Content 'config.example.toml' -Raw
$cfg = $cfg -replace '(?m)^data_dir\s*=.*$', ('data_dir = "' + $dataDirToml + '"')
$cfg = $cfg -replace '(?m)^allow_registration\s*=.*$', 'allow_registration = true'
$cfg = $cfg -replace '(?m)^cookie_secure\s*=.*$', 'cookie_secure = false'
$cfg | Set-Content 'config.toml' -NoNewline
Write-Host "Creado config.toml con data_dir = $DataDir"

if (-not (Test-Path 'terabox.secrets.toml')) {
    $bytes = New-Object byte[] 32
    $rng = [System.Security.Cryptography.RandomNumberGenerator]::Create()
    $rng.GetBytes($bytes)
    $rng.Dispose()
    $salt = ([System.BitConverter]::ToString($bytes) -replace '-', '').ToLowerInvariant()
    @"
# Secretos de TeraBox generados localmente por primer-arranque.ps1.
# NUNCA los subas a git (está en .gitignore) ni los pegues en la UI.
access_token = ""
refresh_token = ""
client_id = ""
client_secret = ""
private_secret = ""
passphrase = ""
key_salt = "$salt"
"@ | Set-Content 'terabox.secrets.toml' -NoNewline
    Write-Host 'Creado terabox.secrets.toml (key_salt aleatorio generado en esta máquina; rellena el resto solo si usas TeraBox).'
}

Write-Host ''
Write-Host 'Siguientes pasos:'
Write-Host '  1. Compila si hace falta:  cargo build --release   y   cd frontend; npm ci; npm run build'
Write-Host '  2. Arranca:                 .\iniciar-midrive.bat  (o .\start.ps1)'
Write-Host '  3. Abre http://127.0.0.1:18080 y registra tu cuenta.'
Write-Host '  4. Después pon allow_registration = false en config.toml y reinicia.'
Write-Host '  5. Configura la copia externa en Ajustes (destino en otro disco).'
