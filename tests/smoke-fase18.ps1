<# Parte 6: copias y seguridad — restauración de prueba, alerta de disco y exportación. #>
$ErrorActionPreference = 'Stop'
$base = if ($env:MIDRIVE_TEST_BASE) { "$env:MIDRIVE_TEST_BASE/api" } else { 'http://127.0.0.1:18080/api' }
$root = if ($env:MIDRIVE_TEST_BASE) { $env:MIDRIVE_TEST_BASE } else { 'http://127.0.0.1:18080' }
$tmp = Join-Path $env:TEMP 'midrive-fase18'
New-Item -ItemType Directory -Force $tmp | Out-Null
Remove-Item "$tmp\*.jar", "$tmp\*.json", "$tmp\*.txt", "$tmp\*.zip" -ErrorAction SilentlyContinue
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
function Upload($jar, $content, $name, $parent) {
  $p = "$tmp\$name"; [IO.File]::WriteAllText($p, $content)
  $extra = @('-F', "file=@$p")
  if ($parent) { $extra = @('-F', "parent_id=$parent", '-F', "file=@$p") }
  J (Api POST '/files' $jar $null $extra)
}

$alice = J (Api POST '/register' $a @{ username = 'copy-alice'; password = 'copy-alice-123' })
$bob = J (Api POST '/register' $b @{ username = 'copy-bob'; password = 'copy-bob-123' })
Check ($alice.username -eq 'copy-alice' -and $bob.username -eq 'copy-bob') 'registro de ambos usuarios'
$exp = J (Api POST '/folders' $a @{ name = 'Exp'; parent_id = $null })
$sub = J (Api POST '/folders' $a @{ name = 'Informe'; parent_id = $exp.id })
$top = Upload $a 'contenido-top' 'top.txt' $exp.id
$inner = Upload $a 'contenido-inner' 'inner.txt' $sub.id
$rootFile = Upload $a 'contenido-raiz' 'root.txt' $null
$bobExp = J (Api POST '/folders' $b @{ name = 'Exp'; parent_id = $null })
$bobFile = Upload $b 'secreto-bob' 'bobfile.txt' $bobExp.id
Check ($exp.id -and $sub.id -and $top.id -and $inner.id -and $bobFile.id) 'estructura de carpetas creada para exportar'

# Exportación ZIP: estructura original y sin archivos de otros usuarios
curl.exe -s -b $a "$base/files/$($exp.id)/download-zip" -o "$tmp\export.zip"
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [System.IO.Compression.ZipFile]::OpenRead("$tmp\export.zip")
$names = @($zip.Entries | ForEach-Object { $_.FullName })
Check ($names -contains 'top.txt' -and $names -contains 'Informe/inner.txt') 'el ZIP conserva la estructura original'
Check (-not ($names -contains 'bobfile.txt') -and -not ($names | Where-Object { $_ -match 'bob' })) 'el ZIP no incluye archivos de otro usuario'
$entry = $zip.Entries | Where-Object { $_.FullName -eq 'Informe/inner.txt' } | Select-Object -First 1
$reader = New-Object System.IO.StreamReader($entry.Open())
$innerText = $reader.ReadToEnd(); $reader.Close(); $zip.Dispose()
Check ($innerText -eq 'contenido-inner') 'el contenido exportado es íntegro'
Check ((Api GET "/files/$($exp.id)/download-zip" $b $null).Code -eq '404') 'otro usuario no puede exportar mi carpeta'

# Probar restauración: solo carpeta temporal, datos reales intactos
$restore = J (Api POST '/backup/test-restore' $a @{})
Check ($restore.ok -eq $true -and $restore.files_verified -eq $restore.checked) 'la restauración de prueba verifica mis archivos'
Check ($restore.checked -ge 3) 'la prueba cubre todos mis archivos'
Check ($restore.source_unchanged -eq $true -and $restore.temp_cleaned -eq $true) 'datos intactos y temporal limpio tras la prueba'
$after = curl.exe -s -b $a "$base/files/$($inner.id)/download?inline=1"
Check ($after -eq 'contenido-inner') 'el archivo real sigue íntegro tras la prueba'
$bobRestore = J (Api POST '/backup/test-restore' $b @{})
Check ($bobRestore.ok -eq $true -and $bobRestore.checked -eq 1 -and $bobRestore.files_verified -eq 1) 'la restauración de otro usuario solo ve lo suyo'
Check ((Api POST '/backup/test-restore' $null @{}).Code -eq '401') 'la prueba de restauración exige sesión'

# Alerta de disco bajo
$usage = J (Api GET '/usage' $a $null)
Check ($null -ne $usage.low_disk -and $usage.disk_free_bytes -gt 0) 'usage expone el estado de disco bajo'
Check ($usage.low_disk -eq $false -and $usage.min_free_bytes -eq 0) 'sin reserva configurada no hay alerta de disco'

# Interfaz: botón de prueba y alerta visibles en el bundle
$html = (curl.exe -s "$root/") -join "`n"
$asset = [regex]::Match($html, 'src="(/assets/[^"]+\.js)"').Groups[1].Value
curl.exe -s "$root$asset" -o "$tmp\bundle.js"
$bundle = Get-Content "$tmp\bundle.js" -Raw
Check ($bundle -match 'Espacio en disco bajo') 'alerta de disco bajo en la interfaz'
$settingsAsset = [regex]::Match($bundle, 'SettingsView-[A-Za-z0-9_-]+\.js').Value
curl.exe -s "$root/assets/$settingsAsset" -o "$tmp\settings.js"
Check ((Get-Content "$tmp\settings.js" -Raw) -match 'Probar restauración') 'botón de probar restauración en Ajustes'

Write-Host "`nRESULTADO: $pass PASS, $fail FAIL"
if ($fail -gt 0) { exit 1 }
