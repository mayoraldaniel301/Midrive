<#
  MiDrive — copia de seguridad.

  Uso un solo vez:
    .\backup.ps1 -Destination "E:\CopiasMiDrive"

  Programado (ejemplo diario a las 03:00; ver README):
    schtasks /create /tn "MiDrive Backup" /sc daily /st 03:00 `
      /tr 'powershell.exe -NoProfile -ExecutionPolicy Bypass -File "C:\ruta\midrive\backup.ps1" -Destination "E:\CopiasMiDrive" -Keep 7'

  Qué hace:
   1. Espeja data_dir (blobs) con robocopy /MIR excluyendo los temporales
      de subida y la BD (la BD va aparte, consistente).
   2. Copia metadata.db de forma consistente: sqlite3.exe .backup si está,
      si no la API de backup de python; si no hay ninguno, robocopy simple
      con aviso (SQLite en WAL puede quedar inconsistente: úsalo solo si
      no puedes instalar sqlite3).
   3. Guarda cada copia en <Destination>\AAAAAAA-HHMMSS y conserva las
      últimas -Keep (borra el resto; solo carpetas con ese patrón de nombre).
#>
param(
    [string]$Destination,
    [int]$Keep = 7,
    [string]$DataDir
)
$ErrorActionPreference = 'Stop'

# --- Resolver data_dir (parámetro o config.toml) ---
if (-not $DataDir) {
    $cfgPath = Join-Path $PSScriptRoot 'config.toml'
    $raw = Get-Content $cfgPath -Raw
    if ($raw -match 'data_dir\s*=\s*"([^"]+)"') {
        $DataDir = $Matches[1] -replace '\\\\', '\'
    } else {
        throw "No se encontró data_dir en $cfgPath; pasa -DataDir."
    }
}
if (-not (Test-Path $DataDir)) { throw "No existe la carpeta de datos: $DataDir" }
$dataDirFull = (Resolve-Path $DataDir).Path

if (-not $Destination) {
    $Destination = Read-Host "Carpeta de destino para las copias (p. ej. E:\CopiasMiDrive)"
}
if (-not $Destination) { throw "Falta -Destination." }
New-Item -ItemType Directory -Force -Path $Destination | Out-Null
$destRoot = (Resolve-Path $Destination).Path
if ($destRoot -eq $dataDirFull -or $destRoot.StartsWith($dataDirFull + '\')) {
    throw "El destino no puede estar dentro de data_dir (la copia se copiaría a sí misma)."
}

$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$destPath = Join-Path $destRoot $stamp
New-Item -ItemType Directory -Force -Path $destPath | Out-Null
Write-Host "MiDrive backup -> $destPath"

# --- 1) Espejo de archivos (blobs) sin la BD ni temporales ---
robocopy $dataDirFull $destPath /MIR /XD tmp-uploads /XF metadata.db metadata.db-wal metadata.db-shm /R:2 /W:2 /NFL /NDL /NJH /NJS | Out-Null
if ($LASTEXITCODE -ge 8) { throw "robocopy falló con código $LASTEXITCODE" }

# --- 2) Copia consistente de la base de datos ---
$dbSrc = Join-Path $dataDirFull 'metadata.db'
$dbDst = Join-Path $destPath 'metadata.db'
if (-not (Test-Path $dbSrc)) { throw "No existe $dbSrc (¿está creado el servidor al menos una vez?)" }

$sqlite3 = Get-Command sqlite3 -ErrorAction SilentlyContinue
$python = Get-Command python -ErrorAction SilentlyContinue
if ($sqlite3) {
    & $sqlite3.Source $dbSrc ".backup '$($dbDst -replace "'", "''")'"
    if ($LASTEXITCODE -ne 0) { throw "sqlite3 .backup falló ($LASTEXITCODE)" }
    Write-Host "BD copiada con sqlite3 (.backup)."
} elseif ($python) {
    $py = @'
import sqlite3, sys
src, dst = sys.argv[1], sys.argv[2]
con = sqlite3.connect(src)
bak = sqlite3.connect(dst)
with bak:
    con.backup(bak)
con.close(); bak.close()
'@
    # Temporal DENTRO de data_dir (nada en %TEMP% del sistema):
    $tmpDir = Join-Path $dataDirFull 'tmp'
    New-Item -ItemType Directory -Force -Path $tmpDir | Out-Null
    $pyFile = Join-Path $tmpDir "backup-helper-$PID.py"
    [IO.File]::WriteAllText($pyFile, $py)
    & $python.Source $pyFile $dbSrc $dbDst
    $rc = $LASTEXITCODE
    Remove-Item $pyFile -Force -ErrorAction SilentlyContinue
    if ($rc -ne 0) { throw "python sqlite3 backup falló ($rc)" }
    Write-Host "BD copiada con python (API de backup)."
} else {
    Copy-Item "$dataDirFull\metadata.db*" $destPath -Force
    Write-Host "AVISO: sin sqlite3 ni python se copió la BD con robocopy; con WAL activa puede quedar inconsistente. Instala sqlite3 (https://www.sqlite.org/download.html) para copias garantizadas." -ForegroundColor Yellow
}

# --- 3) Manifiesto y verificación básica ---
$count = (Get-ChildItem $destPath -Recurse -File | Measure-Object).Count
$sizeMb = [math]::Round(((Get-ChildItem $destPath -Recurse -File | Measure-Object Length -Sum).Sum / 1MB), 2)
@(
    "MiDrive backup $stamp"
    "Origen: $dataDirFull"
    "Archivos: $count"
    "Tamano MB: $sizeMb"
) | Set-Content (Join-Path $destPath 'LEEME.txt')
if (-not (Test-Path $dbDst) -or (Get-Item $dbDst).Length -eq 0) { throw "La copia de la BD no se creó bien." }
Write-Host "OK: $count archivos, $sizeMb MB (BD incluida)."

# La interfaz solo necesita un marcador pequeño dentro de data_dir; no contiene
# credenciales ni rutas del destino. Se escribe al final, tras verificar la BD.
$status = @{
    completed_at = (Get-Date).ToUniversalTime().ToString("o")
    files = $count
    size_mb = $sizeMb
} | ConvertTo-Json
[IO.File]::WriteAllText((Join-Path $dataDirFull 'backup-status.json'), $status)

# --- 4) Retención: quédate las últimas $Keep copias ---
$past = Get-ChildItem $destRoot -Directory |
    Where-Object { $_.Name -match '^\d{8}-\d{6}$' } |
    Sort-Object Name -Descending
if ($past.Count -gt $Keep) {
    $past | Select-Object -Skip $Keep | ForEach-Object {
        Write-Host "Borrando copia antigua: $($_.FullName)"
        Remove-Item $_.FullName -Recurse -Force
    }
}
Write-Host "Conservadas las últimas $Keep copias en $destRoot"
