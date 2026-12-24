<# Parte 6 (cierre): asistente de copia, aviso de 7 días, integridad y exportación a carpeta. #>
$ErrorActionPreference = 'Stop'
$base = if ($env:MIDRIVE_TEST_BASE) { "$env:MIDRIVE_TEST_BASE/api" } else { 'http://127.0.0.1:18080/api' }
$root = if ($env:MIDRIVE_TEST_BASE) { $env:MIDRIVE_TEST_BASE } else { 'http://127.0.0.1:18080' }
$dataDir = $env:MIDRIVE_DATA_DIR
$tmp = Join-Path $env:TEMP 'midrive-fase19'
New-Item -ItemType Directory -Force $tmp | Out-Null
Remove-Item "$tmp\*.jar", "$tmp\*.json", "$tmp\*.txt" -ErrorAction SilentlyContinue
$a = "$tmp\alice.jar"; $b = "$tmp\bob.jar"; $pass = 0; $fail = 0
function Check($ok, $label) { if ($ok) { $script:pass++; "PASS: $label" } else { $script:fail++; "FAIL: $label" } }
function Api($method, $path, $jar, $body, $extra = @()) {
  $args = @('-s', '-w', "`n%{http_code}"); if ($jar) { $args += @('-b', $jar, '-c', $jar) }
  if ($method -ne 'GET') { $args += @('-X', $method) }
  if ($body) { $f = "$tmp\body.json"; ($body | ConvertTo-Json -Compress) | Set-Content -NoNewline $f; $args += @('-H', 'Content-Type: application/json', '-d', "@$f") }
  $args += $extra; $args += "$base$path"; $x = (& curl.exe @args) -split "`n"
  @{ Code = $x[-1].Trim(); Body = ($x[0..($x.Count - 2)] -join "`n") }
}
function J($r) { if ($r.Body) { $r.Body | ConvertFrom-Json } }
function Sched($a) {
  $old = $ErrorActionPreference; $ErrorActionPreference = 'Continue'
  & schtasks.exe @a *> $null
  $code = $LASTEXITCODE
  $ErrorActionPreference = $old
  return $code
}

$alice = J (Api POST '/register' $a @{ username = 'wizard-alice'; password = 'wizard-alice-123' })
$bob = J (Api POST '/register' $b @{ username = 'wizard-bob'; password = 'wizard-bob-123' })
Check ($alice.username -eq 'wizard-alice' -and $bob.username -eq 'wizard-bob') 'registro de usuarios del asistente'

# Aviso si la última copia tiene más de 7 días (fecha simulada)
Check ($dataDir -and (Test-Path $dataDir)) 'data_dir de prueba localizado'
$statusFile = Join-Path $dataDir 'backup-status.json'
Remove-Item $statusFile -ErrorAction SilentlyContinue
$health = J (Api GET '/health' $null $null)
Check ($health.backup_stale -eq $false -and $null -eq $health.last_backup_at) 'sin copia registrada no hay aviso de 7 días'
'{"completed_at":"2020-01-01T00:00:00+00:00"}' | Set-Content -NoNewline $statusFile
$health = J (Api GET '/health' $null $null)
Check ($health.backup_stale -eq $true -and $health.backup_age_days -gt 7) 'copia simulada antigua activa el aviso de 7 días'
$now = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ss+00:00')
"{""completed_at"":""$now""}" | Set-Content -NoNewline $statusFile
$health = J (Api GET '/health' $null $null)
Check ($health.backup_stale -eq $false -and $health.backup_age_days -eq 0) 'copia simulada reciente apaga el aviso'

# Asistente de copia: vista previa sin confirmación no crea nada; con confirmación sí
$dest = Join-Path ([System.IO.Path]::GetPathRoot($dataDir)) 'midrive-backup-dest-fase19'
$task = 'MiDrive Backup Test Fase19'
$null = Sched @('/delete', '/tn', $task, '/f')
$preview = J (Api POST '/backup/schedule' $a @{ destination = $dest; frequency = 'diario'; keep = 3; time = '03:00'; task_name = $task })
Check ($preview.created -eq $false -and $preview.command -match 'schtasks' -and $preview.command -match [regex]::Escape($dest) -and $preview.command -match '-Keep 3') 'el asistente genera el comando con destino, frecuencia y copias'
$driveLetter = $dest.Substring(0, 1)
$otherDest = if ($driveLetter -eq 'Z') { 'E:\CopiasFase19' } else { 'Z:\CopiasFase19' }
$otherPreview = J (Api POST '/backup/schedule' $a @{ destination = $otherDest; frequency = 'diario'; keep = 3; time = '03:00'; task_name = $task })
Check ($preview.same_disk -eq $true) 'destino en el mismo disco que los datos se marca'
Check ($otherPreview.same_disk -eq $false) 'destino en otro disco no se marca'
$code = Sched @('/query', '/tn', $task)
Check ($code -ne 0) 'sin confirmación no se crea la tarea'
$badFreq = Api POST '/backup/schedule' $a @{ destination = $dest; frequency = 'diaria'; keep = 3 }
Check ($badFreq.Code -eq '400') 'frecuencia no válida devuelve 400'
$inside = Api POST '/backup/schedule' $a @{ destination = (Join-Path $dataDir 'copias'); frequency = 'diario'; keep = 3 }
Check ($inside.Code -eq '400') 'destino dentro de data_dir rechazado'
$created = J (Api POST '/backup/schedule' $a @{ destination = $dest; frequency = 'diario'; keep = 3; time = '03:00'; task_name = $task; confirm = $true })
Check ($created.created -eq $true) 'con confirmación se crea la tarea programada'
$code = Sched @('/query', '/tn', $task)
Check ($code -eq 0) 'la tarea existe en el programador de Windows'
$null = Sched @('/delete', '/tn', $task, '/f')
$code = Sched @('/query', '/tn', $task)
Check ($code -ne 0) 'la tarea de prueba se borra al terminar'

# Exportación también a carpeta del servidor
$exp = J (Api POST '/folders' $a @{ name = 'ParaExportar'; parent_id = $null })
$sub = J (Api POST '/folders' $a @{ name = 'Informe'; parent_id = $exp.id })
[IO.File]::WriteAllText("$tmp\in.txt", 'contenido-exportado')
$null = Api POST '/files' $a $null @('-F', "parent_id=$($sub.id)", '-F', "file=@$tmp\in.txt")
$exported = J (Api POST "/files/$($exp.id)/export-folder" $a @{})
Check ($exported.files -eq 1 -and $exported.export_id) 'exportar a carpeta copia mis archivos'
Check ((Get-Content (Join-Path $exported.path 'Informe\in.txt') -Raw) -eq 'contenido-exportado') 'la carpeta exportada conserva la estructura y el contenido'
Check ((Api POST "/files/$($exp.id)/export-folder" $b @{}).Code -eq '404') 'otro usuario no puede exportar mi carpeta a una carpeta'
Check ((Api POST "/files/$($exp.id)/export-folder" $null @{}).Code -eq '401') 'exportar a carpeta exige sesión'

# Interfaz: asistente, aviso de 7 días, integridad y exportación
$html = (curl.exe -s "$root/") -join "`n"
$asset = [regex]::Match($html, 'src="(/assets/[^"]+\.js)"').Groups[1].Value
curl.exe -s "$root$asset" -o "$tmp\bundle.js"
$bundle = Get-Content "$tmp\bundle.js" -Raw
$settingsAsset = [regex]::Match($bundle, 'SettingsView-[A-Za-z0-9_-]+\.js').Value
curl.exe -s "$root/assets/$settingsAsset" -o "$tmp\settings.js"
$settingsJs = Get-Content "$tmp\settings.js" -Raw
Check ($settingsJs -match 'Asistente de copia') 'asistente de copia en Ajustes'
Check ($settingsJs -match 'más de 7 días') 'aviso de copia antigua en Ajustes'
Check ($settingsJs -match 'no te protege si el disco falla') 'aviso de mismo disco en el asistente'
Check ($bundle -match 'La integridad de algunos archivos ha fallado') 'aviso de integridad en la interfaz'
Check ($bundle -match 'Exportar a carpeta') 'exportar a carpeta en el menú'

Write-Host "`nRESULTADO: $pass PASS, $fail FAIL"
if ($fail -gt 0) { exit 1 }
