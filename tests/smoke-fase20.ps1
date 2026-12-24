<# v0.1.1: compartir carpetas enteras con enlace público (solo lectura). #>
$ErrorActionPreference = 'Stop'
$base = if ($env:MIDRIVE_TEST_BASE) { "$env:MIDRIVE_TEST_BASE/api" } else { 'http://127.0.0.1:18080/api' }
$root = if ($env:MIDRIVE_TEST_BASE) { $env:MIDRIVE_TEST_BASE } else { 'http://127.0.0.1:18080' }
$tmp = Join-Path $env:TEMP 'midrive-fase20'
New-Item -ItemType Directory -Force $tmp | Out-Null
Remove-Item "$tmp\*.jar", "$tmp\*.json", "$tmp\*.txt" -ErrorAction SilentlyContinue
$a = "$tmp\alice.jar"; $b = "$tmp\bob.jar"; $pubJar = "$tmp\pub.jar"
$pass = 0; $fail = 0; $skip = 0
function Check($ok, $label) { if ($ok) { $script:pass++; "PASS: $label" } else { $script:fail++; "FAIL: $label" } }
function Skip($label) { $script:skip++; "SKIP: $label" }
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
  $extra = @('-F', "file=@$p"); if ($parent) { $extra = @('-F', "parent_id=$parent", '-F', "file=@$p") }
  J (Api POST '/files' $jar $null $extra)
}

$alice = J (Api POST '/register' $a @{ username = 'folder-alice'; password = 'folder-alice-123' })
$bob = J (Api POST '/register' $b @{ username = 'folder-bob'; password = 'folder-bob-123' })
Check ($alice.username -eq 'folder-alice' -and $bob.username -eq 'folder-bob') 'registro de usuarios'
$docs = J (Api POST '/folders' $a @{ name = 'Docs'; parent_id = $null })
$sub = J (Api POST '/folders' $a @{ name = 'Informe'; parent_id = $docs.id })
$top = Upload $a 'contenido-top' 'top.txt' $docs.id
$inner = Upload $a 'contenido-inner' 'inner.txt' $sub.id
$outside = Upload $a 'fuera-de-la-carpeta' 'outside.txt' $null
Check ($docs.id -and $sub.id -and $inner.id) 'carpeta con subcarpeta y archivos creada'

# Enlace sin contraseña
$share = J (Api POST "/files/$($docs.id)/folder-share" $a @{})
Check ($share.token -and $share.url_path -match '^/folder/') 'crear enlace público de carpeta'
$list = J (Api GET "/files/$($docs.id)/folder-shares" $a $null)
Check (@($list).Count -ge 1 -and $list[0].has_password -eq $false) 'listar enlaces de la carpeta'
$meta = J (Api GET "/public/folders/$($share.token)" $null $null)
Check ($meta.requires_password -eq $false -and $meta.name -eq 'Docs' -and $meta.file_count -eq 2) 'metadatos públicos sin contraseña'
$files = J (Api GET "/public/folders/$($share.token)/files" $null $null)
$paths = @($files | ForEach-Object { $_.path })
Check (($paths -contains 'top.txt') -and ($paths -contains 'Informe/inner.txt')) 'el listado conserva rutas anidadas'
Check (($files | Where-Object { $_.path -eq 'Informe' }).is_dir -eq $true) 'las subcarpetas aparecen como directorios'
$downloaded = curl.exe -s "$root/api/public/folders/$($share.token)/files/$($inner.id)"
Check ($downloaded -eq 'contenido-inner') 'descarga pública de un archivo anidado'
Check ((Api GET "/public/folders/$($share.token)/files/$($outside.id)" $null $null).Code -eq '404') 'un archivo fuera de la carpeta no se descarga'
Check ((Api POST "/files/$($docs.id)/folder-share" $b @{}).Code -eq '404') 'otro usuario no puede compartir mi carpeta'
Check ((Api GET "/files/$($docs.id)/folder-shares" $b $null).Code -eq '404') 'otro usuario no puede listar mis enlaces'
Check ((Api POST "/files/$($docs.id)/folder-share" $null @{}).Code -eq '401') 'crear el enlace exige sesión'
Check ((Api POST "/files/$($top.id)/folder-share" $a @{}).Code -eq '400') 'un archivo suelto no se comparte como carpeta'

# Enlace con contraseña: bloqueo tras intentos y desbloqueo correcto
$locked = J (Api POST "/files/$($docs.id)/folder-share" $a @{ password = 'carpeta-secreta-1' })
$metaLocked = J (Api GET "/public/folders/$($locked.token)" $null $null)
Check ($metaLocked.requires_password -eq $true -and $null -eq $metaLocked.name -and $null -eq $metaLocked.file_count) 'el enlace protegido no revela nombre ni conteo'
Check ((Api GET "/public/folders/$($locked.token)/files" $null $null).Code -eq '401') 'sin desbloquear no se lista el contenido'
$codes = @()
1..5 | ForEach-Object { $codes += (Api POST "/public/folders/$($locked.token)/unlock" $pubJar @{ password = 'incorrecta-123' }).Code }
Check (($codes[0..3] -join ',') -eq '401,401,401,401' -and $codes[4] -eq '429') 'quinto intento incorrecto bloquea el enlace'
Check ((Api POST "/public/folders/$($locked.token)/unlock" $pubJar @{ password = 'carpeta-secreta-1' }).Code -eq '429') 'ni la contraseña correcta evita el bloqueo'
$second = J (Api POST "/files/$($docs.id)/folder-share" $a @{ password = 'carpeta-secreta-1' })
Check ((Api POST "/public/folders/$($second.token)/unlock" $pubJar @{ password = 'incorrecta-123' }).Code -eq '401') 'contraseña incorrecta en enlace nuevo'
Check ((Api POST "/public/folders/$($second.token)/unlock" $pubJar @{ password = 'carpeta-secreta-1' }).Code -eq '204') 'contraseña correcta desbloquea'
Check ((Api GET "/public/folders/$($second.token)/files" $pubJar $null).Code -eq '200') 'desbloqueado se puede listar'

# Revocación y caducidad
Check ((Api GET "/public/folders/$($share.token)" $null $null).Code -eq '200') 'el enlace funciona antes de revocar'
Check ((Api DELETE "/files/$($docs.id)/folder-shares/$($share.id)" $a $null).Code -eq '204') 'revocar el enlace de carpeta'
Check ((Api GET "/public/folders/$($share.token)" $null $null).Code -eq '404') 'el enlace revocado deja de resolver'
Check ((Api DELETE "/files/$($docs.id)/folder-shares/$($share.id)" $b $null).Code -eq '404') 'otro usuario no puede revocar mi enlace'
$expiring = J (Api POST "/files/$($docs.id)/folder-share" $a @{ expires_in_days = 1 })
Check ($null -ne $expiring.expires_at) 'el enlace guarda caducidad'
Check ((Api POST "/files/$($docs.id)/folder-share" $a @{ expires_in_days = 0 }).Code -eq '400') 'caducidad inválida se rechaza'
$python = Get-Command python -ErrorAction SilentlyContinue
if ($python -and $env:MIDRIVE_DATA_DIR) {
  $dbPath = Join-Path $env:MIDRIVE_DATA_DIR 'metadata.db'
  $py = "$tmp\expire.py"
  Set-Content $py "import sqlite3, sys`nconn=sqlite3.connect(sys.argv[1])`nconn.execute('UPDATE folder_shares SET expires_at=? WHERE id=?', ('2000-01-01T00:00:00Z', sys.argv[2]))`nconn.commit()"
  & python $py $dbPath $expiring.id
  Check ((Api GET "/public/folders/$($expiring.token)" $null).Code -eq '404') 'el enlace caducado deja de resolver'
} else {
  Skip 'caducidad efectiva (requiere Python para adelantar el reloj de SQLite)'
}

# Interfaz: menú y página pública en el bundle
$html = (curl.exe -s "$root/") -join "`n"
$asset = [regex]::Match($html, 'src="(/assets/[^"]+\.js)"').Groups[1].Value
curl.exe -s "$root$asset" -o "$tmp\bundle.js"
$bundle = Get-Content "$tmp\bundle.js" -Raw
Check ($bundle -match 'Compartir carpeta') 'compartir carpeta en el menú'
Check ($bundle -match 'Carpeta compartida') 'página pública de carpeta en la interfaz'

Write-Host "`nRESULTADO: $pass PASS, $fail FAIL, $skip SKIP"
if ($fail -gt 0) { exit 1 }
