<# v0.1.2 seguridad: límites JSON, admin en schedule, cuota en streaming,
   contraseñas de enlaces, cookies Secure, papelera en públicos, 2FA y puerto. #>
$ErrorActionPreference = 'Stop'
$base = if ($env:MIDRIVE_TEST_BASE) { "$env:MIDRIVE_TEST_BASE/api" } else { 'http://127.0.0.1:18080/api' }
$root = if ($env:MIDRIVE_TEST_BASE) { $env:MIDRIVE_TEST_BASE } else { 'http://127.0.0.1:18080' }
$tmp = Join-Path $env:TEMP 'midrive-fase21'
New-Item -ItemType Directory -Force $tmp | Out-Null
Remove-Item "$tmp\*.jar", "$tmp\*.json", "$tmp\*.txt", "$tmp\*.bin" -ErrorAction SilentlyContinue
$a = "$tmp\sec.jar"; $b = "$tmp\bob.jar"; $admJar = "$tmp\admin.jar"; $twoJar = "$tmp\two.jar"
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
function Decode-Base32([string]$s) {
  $alpha = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567'
  $map = @{}; for ($i = 0; $i -lt $alpha.Length; $i++) { $map[$alpha[$i]] = $i }
  $bits = 0; $val = 0; $out = @()
  foreach ($ch in $s.ToUpper().ToCharArray()) {
    if ($ch -eq '=') { break }
    $val = ($val -shl 5) -bor $map[$ch]; $bits += 5
    if ($bits -ge 8) { $out += [byte](($val -shr ($bits - 8)) -band 0xFF); $bits -= 8; $val = $val -band ((1 -shl $bits) - 1) }
  }
  return [byte[]]$out
}
function Get-Totp([string]$secretB32) {
  $key = Decode-Base32 $secretB32
  $counter = [uint64][Math]::Floor(([DateTimeOffset]::UtcNow.ToUnixTimeSeconds()) / 30)
  $msg = New-Object byte[] 8
  for ($i = 7; $i -ge 0; $i--) { $msg[$i] = [byte]($counter -band 0xFF); $counter = $counter -shr 8 }
  $hmac = New-Object System.Security.Cryptography.HMACSHA1; $hmac.Key = $key
  $hash = $hmac.ComputeHash($msg); $off = $hash[19] -band 0x0F
  $code = (([int]$hash[$off] -band 0x7F) -shl 24) -bor (([int]$hash[$off + 1] -band 0xFF) -shl 16) -bor (([int]$hash[$off + 2] -band 0xFF) -shl 8) -bor [int]$hash[$off + 3]
  return '{0:D6}' -f ($code % 1000000)
}

$alice = J (Api POST '/register' $a @{ username = 'sec-alice'; password = 'sec-alice-123' })
$bob = J (Api POST '/register' $b @{ username = 'sec-bob'; password = 'sec-bob-123' })
Check ($alice.username -eq 'sec-alice' -and $bob.username -eq 'sec-bob') 'registro de usuarios de seguridad'

# 1) Límite de tamaño en endpoints JSON (las subidas streaming no)
$bigBody = @{ username = ('x' * (3 * 1024 * 1024)); password = 'whatever-123' }
Check ((Api POST '/login' $null $bigBody).Code -eq '413') 'JSON de más de 2 MiB en login -> 413'
Check ((Api POST '/login' $a @{ username = 'sec-alice'; password = 'sec-alice-123' }).Code -eq '200') 'login JSON normal sigue funcionando'

# 2) schedule_backup: solo admin y destino validado
$dest = Join-Path ([System.IO.Path]::GetPathRoot($env:TEMP)) 'midrive-backup-sec'
Check ((Api POST '/backup/schedule' $b @{ destination = $dest; frequency = 'diario'; keep = 3 }).Code -eq '403') 'usuario normal no puede programar copias (403)'
$admLogin = Api POST '/login' $admJar @{ username = 'alice'; password = 'alice-pass-1' }
if ($admLogin.Code -eq '200') {
  $preview = J (Api POST '/backup/schedule' $admJar @{ destination = $dest; frequency = 'diario'; keep = 3; time = '03:00' })
  Check ($preview.created -eq $false -and $preview.command -match 'schtasks') 'admin sí puede previsualizar la tarea'
  Check ((Api POST '/backup/schedule' $admJar @{ destination = 'ruta-relativa'; frequency = 'diario'; keep = 3 }).Code -eq '400') 'destino relativo rechazado'
  Check ((Api POST '/backup/schedule' $admJar @{ destination = "$dest\..\fuera"; frequency = 'diario'; keep = 3 }).Code -eq '400') 'destino con .. rechazado'
  # 3) Cuota durante el streaming multipart (y sin dejar archivo a medias)
  $null = Api PUT "/admin/users/$($bob.id)/quota" $admJar @{ quota_bytes = 10 }
  $bigFile = "$tmp\grande.bin"; [IO.File]::WriteAllBytes($bigFile, (New-Object byte[] (2 * 1024 * 1024)))
  $code = (Api POST '/files' $b $null @('-F', "file=@$bigFile;filename=grande.bin")).Code
  Check ($code -eq '413') 'subida multipart que excede la cuota en streaming -> 413'
  $found = J (Api GET '/search?q=grande' $b $null)
  Check (@($found).Count -eq 0) 'no queda archivo a medias tras el rechazo'
  if ($env:MIDRIVE_DATA_DIR) {
    $tmpLeft = @(Get-ChildItem (Join-Path $env:MIDRIVE_DATA_DIR 'blobs') -Filter '.tmp-*' -ErrorAction SilentlyContinue)
    Check ($tmpLeft.Count -eq 0) 'el temporal de la subida abortada se borra'
  } else { Skip 'limpieza de temporal (sin MIDRIVE_DATA_DIR)' }
  $null = Api PUT "/admin/users/$($bob.id)/quota" $admJar @{ quota_bytes = $null }
} else {
  Skip 'schedule admin y cuota en streaming (requiere admin alice de la fase 2)'
}

# 13) Máximo de caracteres en contraseñas de enlaces
$docs = J (Api POST '/folders' $a @{ name = 'SecDocs'; parent_id = $null })
$pw129 = 'x' * 129
Check ((Api POST "/files/$($docs.id)/folder-share" $a @{ password = $pw129 }).Code -eq '400') 'contraseña de carpeta de 129 caracteres -> 400'
[IO.File]::WriteAllText("$tmp\dummy.txt", 'x')
$fileShareTarget = J (Api POST '/files' $a $null @('-F', "file=@$tmp\dummy.txt"))
Check ((Api POST "/files/$($fileShareTarget.id)/shares" $a @{ password = $pw129 }).Code -eq '400') 'contraseña de archivo de 129 caracteres -> 400'
$album = J (Api POST '/albums' $a @{ name = 'SecAlbum' })
Check ((Api POST "/albums/$($album.id)/shares" $a @{ password = $pw129 }).Code -eq '400') 'contraseña de álbum de 129 caracteres -> 400'

# 10) Cookie Secure cuando llega por HTTPS (X-Forwarded-Proto)
$pwShare = J (Api POST "/files/$($docs.id)/folder-share" $a @{ password = 'carpeta-secreta-1' })
$unlockBody = "$tmp\unlock.json"
'{"password":"carpeta-secreta-1"}' | Set-Content -NoNewline $unlockBody
curl.exe -s -D "$tmp\hdr-https.txt" -o NUL -b "$tmp\pub1.jar" -c "$tmp\pub1.jar" -H 'Content-Type: application/json' -H 'X-Forwarded-Proto: https' -d "@$unlockBody" "$base/public/folders/$($pwShare.token)/unlock"
Check ((Get-Content "$tmp\hdr-https.txt" -Raw) -match '(?i)Secure') 'cookie de carpeta con Secure tras HTTPS'
$pwShare2 = J (Api POST "/files/$($docs.id)/folder-share" $a @{ password = 'carpeta-secreta-1' })
curl.exe -s -D "$tmp\hdr-http.txt" -o NUL -b "$tmp\pub2.jar" -c "$tmp\pub2.jar" -H 'Content-Type: application/json' -d "@$unlockBody" "$base/public/folders/$($pwShare2.token)/unlock"
$cookieLine = (Get-Content "$tmp\hdr-http.txt" | Select-String 'midrive_folder').Line
Check ($cookieLine -notmatch 'Secure') 'cookie sin Secure en HTTP local'

# 12) Carpeta en papelera: el enlace público devuelve 404
$plainShare = J (Api POST "/files/$($docs.id)/folder-share" $a @{})
Check ((Api GET "/public/folders/$($plainShare.token)" $null $null).Code -eq '200') 'enlace de carpeta vivo antes de borrar'
$null = Api DELETE "/files/$($docs.id)" $a $null
Check ((Api GET "/public/folders/$($plainShare.token)" $null $null).Code -eq '404') 'carpeta en papelera -> enlace público 404'
$null = Api POST "/files/$($docs.id)/restore" $a @{}
Check ((Api GET "/public/folders/$($plainShare.token)" $null $null).Code -eq '200') 'restaurada la carpeta, el enlace vuelve'

# 11) Límite de intentos del código al desactivar 2FA
$null = Api POST '/register' $twoJar @{ username = 'sec-2fa'; password = 'sec-2fa-pass-123' }
$setup = J (Api POST '/me/2fa/setup' $twoJar @{ password = 'sec-2fa-pass-123' })
$null = Api POST '/me/2fa/enable' $twoJar @{ code = (Get-Totp $setup.secret) }
$codes = @()
1..5 | ForEach-Object { $codes += (Api POST '/me/2fa/disable' $twoJar @{ password = 'sec-2fa-pass-123'; code = '000000' }).Code }
Check (($codes[0..3] -join ',') -eq '401,401,401,401' -and $codes[4] -eq '429') "códigos malos al desactivar 2FA bloquean al quinto ($($codes -join ','))"

# 21) Puerto por defecto 18080 y aviso si falta config.toml (lógica en config.rs)
$cfgSrc = Get-Content (Join-Path $PSScriptRoot '..\src\config.rs') -Raw
Check ($cfgSrc -match 'fn default_port\(\) -> u16 \{\s*18080') 'puerto por defecto 18080'
Check ($cfgSrc -match 'no se encuentra \{cfg_path\}; se usan los valores por defecto') 'aviso si falta config.toml'

Write-Host "`nRESULTADO: $pass PASS, $fail FAIL, $skip SKIP"
if ($fail -gt 0) { exit 1 }
