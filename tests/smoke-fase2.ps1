<#
  Prueba integral Fase 2 (usuarios/seguridad) + regresión Fase 1 autenticada.
  Requisitos: servidor corriendo en http://127.0.0.1:18080 con allow_registration=true
  y una carpeta de datos VACÍA (los usuarios alice/bob/carol no deben existir).
  Uso:  1) cargo run     2) en otra PowerShell: .\tests\smoke-fase2.ps1
#>
$ErrorActionPreference = 'Stop'
$base = if ($env:MIDRIVE_TEST_BASE) { "$env:MIDRIVE_TEST_BASE/api" } else { 'http://127.0.0.1:18080/api' }
$tmp  = Join-Path $env:TEMP 'midrive-fase2'
New-Item -ItemType Directory -Force $tmp | Out-Null
Remove-Item "$tmp\*.jar", "$tmp\body.json", "$tmp\headers.txt" -ErrorAction SilentlyContinue
$aliceJar = "$tmp\alice.jar"; $bobJar = "$tmp\bob.jar"; $carolJar = "$tmp\carol.jar"
$pass = 0; $fail = 0
function Check($cond, $label) {
    if ($cond) { $script:pass++; Write-Host "PASS: $label" }
    else       { $script:fail++; Write-Host "FAIL: $label" }
}

# Llamada a la API con curl.exe. Devuelve @{Code; Body}. $jar = cookie jar (-b/-c).
function Api($method, $path, $jar, $bodyObj, $extraArgs = @()) {
    $args = @('-s', '-w', "`n%{http_code}")
    if ($jar) { $args += @('-b', $jar, '-c', $jar) }
    if ($method -ne 'GET') { $args += @('-X', $method) }
    if ($bodyObj) {
        $bf = "$tmp\body.json"
        ($bodyObj | ConvertTo-Json -Compress) | Set-Content -NoNewline $bf
        $args += @('-H', 'Content-Type: application/json', '-d', "@$bf")
    }
    $args += $extraArgs
    $args += "$base$path"
    $lines = (& curl.exe @args) -split "`n"
    return @{ Code = $lines[-1].Trim(); Body = ($lines[0..($lines.Count - 2)] -join "`n") }
}
function J($resp) { if ($resp.Body) { $resp.Body | ConvertFrom-Json } else { $null } }

# --- Públicos y rechazo sin sesión ---
$h = Invoke-RestMethod "$base/health"
Check ($h.status -eq 'ok' -and $h.phase -eq 2) 'GET /health público responde fase 2'
Check ((Api GET '/files' $null).Code -eq '401') 'GET /files sin sesión -> 401'
Check ((Api GET '/me' $null).Code -eq '401') 'GET /me sin sesión -> 401'

# --- Registro de alice: 201 + atributos de la cookie ---
$r = Api POST '/register' $aliceJar ([ordered]@{ username = 'alice'; password = 'alice-pass-1' }) @('-D', "$tmp\headers.txt")
$alice = J $r
Check ($r.Code -eq '201' -and $alice.username -eq 'alice') "POST /register alice -> 201 (dio $($r.Code))"
$setCookie = (Get-Content "$tmp\headers.txt" | Where-Object { $_ -match '(?i)^set-cookie:' }) -join ' '
Check ($setCookie -match 'midrive_session=') 'cookie de sesión emitida'
Check ($setCookie -match '(?i)HttpOnly') 'cookie HttpOnly'
Check ($setCookie -match '(?i)SameSite=Strict') 'cookie SameSite=Strict'
Check ($setCookie -match '(?i)Path=/') 'cookie Path=/'
Check ($setCookie -notmatch '(?i);\s*Secure(\s|;)') 'cookie SIN Secure por HTTP local (se activa con HTTPS)'
Check ((Api GET '/me' $aliceJar).Code -eq '200') 'GET /me con sesión de alice -> 200'
Check ((J (Api GET '/me' $aliceJar)).username -eq 'alice') 'GET /me devuelve alice'

# --- Registro: duplicado (incluso con otra capitalización) y validaciones ---
Check ((Api POST '/register' $null ([ordered]@{ username = 'ALICE'; password = 'otra-clave-123' })).Code -eq '409') 'registro duplicado ALICE -> 409'
Check ((Api POST '/register' $null ([ordered]@{ username = 'dave'; password = 'corta' })).Code -eq '400') 'contraseña corta -> 400'
Check ((Api POST '/register' $null ([ordered]@{ username = 'a!'; password = 'clave-larga-1' })).Code -eq '400') 'username inválido -> 400'

# --- Alice crea carpeta y sube archivo SOLO autenticada ---
$folder = J (Api POST '/folders' $aliceJar ([ordered]@{ name = 'Fotos'; parent_id = $null }))
Check ($folder.is_dir -and $folder.owner -eq $alice.id) "alice crea carpeta (owner=ella)"
$folderId = $folder.id
[IO.File]::WriteAllText("$tmp\hola.txt", 'Hola MiDrive')
$up = J (Api POST '/files' $aliceJar $null @('-F', "file=@$tmp\hola.txt", '-F', "parent_id=$folderId"))
Check ($up.name -eq 'hola.txt' -and $up.parent_id -eq $folderId -and $up.owner -eq $alice.id) 'alice sube archivo a su carpeta (parent_id tras file)'
$fileId = $up.id
$inFolder = J (Api GET "/files?parent_id=$folderId" $aliceJar)
Check (@($inFolder).Count -eq 1) 'alice lista su carpeta'

# --- Bob: no ve ni toca nada de alice (ni por ID ni por ruta) ---
$bob = J (Api POST '/register' $bobJar ([ordered]@{ username = 'bob'; password = 'bob-pass-123' }))
Check ($bob.username -eq 'bob') 'bob se registra'
Check (((Api GET '/files' $bobJar).Body.Trim()) -eq '[]') 'bob lista su raíz vacía (no ve lo de alice)'
Check ((Api GET "/files/$fileId/download" $bobJar).Code -eq '404') 'bob descarga por ID el archivo de alice -> 404'
Check ((Api PATCH "/files/$fileId" $bobJar ([ordered]@{ name = 'hackeado.txt' })).Code -eq '404') 'bob renombra archivo de alice -> 404'
Check ((Api POST "/files/$fileId/move" $bobJar ([ordered]@{ parent_id = $null })).Code -eq '404') 'bob mueve archivo de alice -> 404'
Check ((Api DELETE "/files/$fileId" $bobJar).Code -eq '404') 'bob borra archivo de alice -> 404'
Check ((Api GET "/files?parent_id=$folderId" $bobJar).Code -eq '404') 'bob lista por ruta la carpeta de alice -> 404'
Check ((Api POST '/folders' $bobJar ([ordered]@{ name = 'x'; parent_id = $folderId })).Code -eq '404') 'bob crea carpeta dentro de la de alice -> 404'
Check ((Api POST '/files' $bobJar $null @('-F', "file=@$tmp\hola.txt", '-F', "parent_id=$folderId")).Code -eq '404') 'bob sube dentro de la carpeta de alice -> 404'
$bobFile = J (Api POST '/files' $bobJar $null @('-F', "file=@$tmp\hola.txt"))
Check ((Api POST "/files/$($bobFile.id)/move" $bobJar ([ordered]@{ parent_id = $folderId })).Code -eq '404') 'bob mueve SU archivo a la carpeta de alice -> 404'

# --- Alice sigue intacta; regresión Fase 1 (renombrar/mover/descargar/borrar) ---
$ren = J (Api PATCH "/files/$fileId" $aliceJar ([ordered]@{ name = 'saludo.txt' }))
Check ($ren.name -eq 'saludo.txt') 'alice renombra su archivo'
curl.exe -s -b $aliceJar -o "$tmp\descargado.txt" "$base/files/$fileId/download"
Check ((Get-FileHash "$tmp\descargado.txt" -Algorithm SHA256).Hash -eq (Get-FileHash "$tmp\hola.txt" -Algorithm SHA256).Hash) 'alice descarga su archivo íntegro'
Check ((Api GET "/files?parent_id=..%2F..%2Fetc" $aliceJar).Code -eq '404') 'parent_id con ../ codificado -> 404'

$bytes = New-Object byte[] (6MB); [Random]::new(42).NextBytes($bytes)
[IO.File]::WriteAllBytes("$tmp\big.bin", $bytes)
$upBig = J (Api POST '/files' $aliceJar $null @('-F', "file=@$tmp\big.bin;filename=big.bin"))
Check ($upBig.size -eq 6MB) 'alice sube 6 MB (streaming sigue OK)'
curl.exe -s -b $aliceJar -o "$tmp\big-desc.bin" "$base/files/$($upBig.id)/download"
Check ((Get-FileHash "$tmp\big-desc.bin" -Algorithm SHA256).Hash -eq (Get-FileHash "$tmp\big.bin" -Algorithm SHA256).Hash) 'descarga de 6 MB íntegra'
$mov = J (Api POST "/files/$fileId/move" $aliceJar ([ordered]@{ parent_id = $null }))
Check ($null -eq $mov.parent_id) 'alice mueve su archivo a la raíz'

# --- Errores de login genéricos (no revelar si la cuenta existe) ---
$e1 = J (Api POST '/login' $null ([ordered]@{ username = 'bob'; password = 'no-es-esta' }))
$e2 = J (Api POST '/login' $null ([ordered]@{ username = 'nadie-xyz'; password = 'no-es-esta' }))
Check ($e1.error -eq $e2.error -and $e1.error -match 'incorrectos') 'login fallido: mismo mensaje exista o no el usuario'

# --- Logout: invalida el token aunque se reutilice la cookie vieja ---
$tokenLine = (Get-Content $aliceJar | Where-Object { $_ -match 'midrive_session' } | Select-Object -Last 1)
$oldToken  = ($tokenLine -split "`t")[-1].Trim()
Check ($oldToken.Length -ge 32) 'token de alice capturado del jar'
Check ((Api POST '/logout' $aliceJar).Code -eq '204') 'POST /logout -> 204'
Check ((Api GET '/me' $aliceJar).Code -eq '401') 'tras logout, /me con el jar -> 401'
$replay = curl.exe -s -o NUL -w '%{http_code}' -H "Cookie: midrive_session=$oldToken" "$base/me"
Check ($replay -eq '401') 'reutilizar el token viejo tras logout -> 401 (sesión borrada en BD)'
Check ((Api POST '/login' $aliceJar ([ordered]@{ username = 'alice'; password = 'alice-pass-1' })).Code -eq '200') 'alice vuelve a entrar con login -> 200'

# --- Fuerza bruta: 5 fallos bloquean a carol (IP+usuario), no a alice ---
$null = Api POST '/register' $carolJar ([ordered]@{ username = 'carol'; password = 'carol-pass-1' })
$null = Api POST '/logout' $carolJar
$codes = @()
1..4 | ForEach-Object { $codes += (Api POST '/login' $null ([ordered]@{ username = 'carol'; password = 'mal-mal-mal' })).Code }
$last = Api POST '/login' $null ([ordered]@{ username = 'carol'; password = 'mal-mal-mal' }) @('-D', "$tmp\headers.txt")
$codes += $last.Code
Check (($codes -join ',') -eq '401,401,401,401,429') "5 fallos de carol: 401x4 y bloqueo 429 (dio $($codes -join ','))"
$hdrs = Get-Content "$tmp\headers.txt" -Raw
Check ($hdrs -match '(?i)retry-after:\s*\d+') 'el 429 trae cabecera Retry-After'
Check ((Api POST '/login' $null ([ordered]@{ username = 'carol'; password = 'carol-pass-1' })).Code -eq '429') 'carol bloqueada incluso con la contraseña correcta'
Check ((Api POST '/login' $aliceJar ([ordered]@{ username = 'alice'; password = 'alice-pass-1' })).Code -eq '200') 'alice NO bloqueada: el límite es por usuario'

# --- Limpieza Fase 1 (alice) ---
Check ((Api DELETE "/files/$($upBig.id)" $aliceJar).Code -eq '204') 'alice borra el archivo grande -> 204'
Check ((Api DELETE "/files/$folderId" $aliceJar).Code -eq '204') 'alice borra su carpeta -> 204'
Check ((Api DELETE "/files/$fileId" $aliceJar).Code -eq '204') 'alice borra saludo.txt -> 204'

Write-Host "`nRESULTADO: $pass PASS, $fail FAIL"
if ($fail -gt 0) { exit 1 }
