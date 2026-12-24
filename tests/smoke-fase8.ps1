<#
  Prueba Parte 1 (seguridad/fiabilidad): 2FA TOTP + códigos de recuperación,
  integridad de blobs, y logs locales sin secretos.
  Requisitos: servidor con tests\config-test.toml (MIDRIVE_TEST_BASE,
  defecto http://127.0.0.1:18080).
#>
$ErrorActionPreference = 'Stop'
$base = if ($env:MIDRIVE_TEST_BASE) { $env:MIDRIVE_TEST_BASE } else { 'http://127.0.0.1:18080' }
$api  = "$base/api"
$tmp  = Join-Path $env:TEMP 'midrive-fase8'
New-Item -ItemType Directory -Force $tmp | Out-Null
Remove-Item "$tmp\*.jar", "$tmp\body.json" -ErrorAction SilentlyContinue
$jar = "$tmp\hugo.jar"; $jar2 = "$tmp\hugo2.jar"
$pass = 0; $fail = 0
function Check($cond, $label) {
    if ($cond) { $script:pass++; Write-Host "PASS: $label" }
    else       { $script:fail++; Write-Host "FAIL: $label" }
}
function Api($method, $path, $jarArg, $bodyObj, [Parameter(ValueFromRemainingArguments=$true)]$extra) {
    $a = @('-s','-w',"`n%{http_code}")
    if ($jarArg) { $a += @('-b',$jarArg,'-c',$jarArg) }
    if ($method -ne 'GET') { $a += @('-X',$method) }
    if ($bodyObj) { $bf="$tmp\body.json"; ($bodyObj|ConvertTo-Json -Compress)|Set-Content -NoNewline $bf; $a += @('-H','Content-Type: application/json','-d',"@$bf") }
    if ($extra) { $a += @($extra) }
    $a += "$api$path"
    $lines = (& curl.exe @a) -split "`n"
    return @{ Code=$lines[-1].Trim(); Body=($lines[0..($lines.Count-2)] -join "`n") }
}
function J($r){ if($r.Body){ $r.Body|ConvertFrom-Json } }

function Decode-Base32([string]$s) {
    $alpha = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567'
    $map = @{}; for ($i=0; $i -lt $alpha.Length; $i++) { $map[$alpha[$i]] = $i }
    $bits = 0; $val = 0; $out = @()
    foreach ($ch in $s.ToUpper().ToCharArray()) {
        if ($ch -eq '=') { break }
        $val = ($val -shl 5) -bor $map[$ch]; $bits += 5
        if ($bits -ge 8) {
            $out += [byte](($val -shr ($bits - 8)) -band 0xFF)
            $bits -= 8; $val = $val -band ((1 -shl $bits) - 1)
        }
    }
    return [byte[]]$out
}
function Get-Totp([string]$secretB32) {
    $key = Decode-Base32 $secretB32
    $counter = [uint64][Math]::Floor(([DateTimeOffset]::UtcNow.ToUnixTimeSeconds()) / 30)
    $msg = New-Object byte[] 8
    for ($i = 7; $i -ge 0; $i--) { $msg[$i] = [byte]($counter -band 0xFF); $counter = $counter -shr 8 }
    $hmac = New-Object System.Security.Cryptography.HMACSHA1
    $hmac.Key = $key
    $hash = $hmac.ComputeHash($msg)
    $off = $hash[19] -band 0x0F
    $code = (([int]$hash[$off] -band 0x7F) -shl 24) -bor (([int]$hash[$off+1] -band 0xFF) -shl 16) -bor (([int]$hash[$off+2] -band 0xFF) -shl 8) -bor [int]$hash[$off+3]
    return '{0:D6}' -f ($code % 1000000)
}

$reg = Api POST '/register' $jar ([ordered]@{username='hugo';password='hugo-pass-123'})
Check ($reg.Code -eq '201') 'registro hugo -> 201'

# --- 2FA: setup / enable ---
$st0 = J (Api GET '/me/2fa' $jar)
Check ($st0.enabled -eq $false) '2FA desactivado al principio'
Check ((Api POST '/me/2fa/setup' $jar ([ordered]@{password='incorrecta'})).Code -eq '401') 'setup con contraseña mala -> 401'
$setup = J (Api POST '/me/2fa/setup' $jar ([ordered]@{password='hugo-pass-123'}))
Check ($setup.secret -and $setup.otpauth_url -match '^otpauth://totp/' -and @($setup.recovery_codes).Count -eq 8) 'setup -> secret + otpauth + 8 códigos de recuperación'
$secret = $setup.secret
Check ((Api POST '/me/2fa/enable' $jar ([ordered]@{code='000000'})).Code -eq '401') 'enable con código malo -> 401'
Check ((Api POST '/me/2fa/enable' $jar ([ordered]@{code=(Get-Totp $secret)})).Code -eq '204') 'enable con TOTP correcto -> 204'
$st1 = J (Api GET '/me/2fa' $jar)
Check ($st1.enabled -eq $true) 'estado: 2FA activado'

# --- Login pide el segundo factor ---
$null = Api POST '/logout' $jar
$login1 = J (Api POST '/login' $jar2 ([ordered]@{username='hugo';password='hugo-pass-123'}))
Check ($login1.requires_2fa -eq $true -and $login1.challenge_token) 'login con 2FA -> reto (sin sesión aún)'
Check ((Api GET '/me' $jar2).Code -eq '401') 'con reto pendiente, /me sigue 401'
$codes = @()
1..5 | ForEach-Object { $codes += (Api POST '/login/2fa' $null ([ordered]@{challenge_token=$login1.challenge_token;code='000000'})).Code }
Check (($codes[4] -in '401','429') -and ($codes -join ',') -ne '200,200,200,200,200') "5 códigos malos -> bloqueo/reto muerto ($($codes -join ','))"
Check ((Api POST '/login/2fa' $null ([ordered]@{challenge_token=$login1.challenge_token;code=(Get-Totp $secret)})).Code -in '401','429') 'reto agotado: ni el código bueno entra ya'

$login2 = J (Api POST '/login' $jar2 ([ordered]@{username='hugo';password='hugo-pass-123'}))
Check ($login2.requires_2fa -eq $true) 'segundo login -> nuevo reto'
# (El intento bueno va con otra IP de cliente: la clave anterior quedó bloqueada 15 min.)
$bodyFile = "$tmp\body.json"
([ordered]@{challenge_token=$login2.challenge_token;code=(Get-Totp $secret)} | ConvertTo-Json -Compress) | Set-Content -NoNewline $bodyFile
$codeOk = curl.exe -s -o NUL -w '%{http_code}' -b $jar2 -c $jar2 -H 'Content-Type: application/json' -H 'X-Forwarded-For: 100.64.77.7' --data-binary "@$bodyFile" "$api/login/2fa"
Check ($codeOk -eq '200') 'login/2fa con TOTP correcto -> 200 + cookie'
Check ((Api GET '/me' $jar2).Code -eq '200') 'sesión creada tras 2FA'

# Código de recuperación de un solo uso
$null = Api POST '/logout' $jar2
$login3 = J (Api POST '/login' $jar2 ([ordered]@{username='hugo';password='hugo-pass-123'}))
$recCode = $setup.recovery_codes[0]
([ordered]@{challenge_token=$login3.challenge_token;code=$recCode} | ConvertTo-Json -Compress) | Set-Content -NoNewline $bodyFile
$codeRec = curl.exe -s -o NUL -w '%{http_code}' -b $jar2 -c $jar2 -H 'Content-Type: application/json' -H 'X-Forwarded-For: 100.64.77.8' --data-binary "@$bodyFile" "$api/login/2fa"
Check ($codeRec -eq '200') 'login/2fa con código de recuperación -> 200'
$null = Api POST '/logout' $jar2
$login4 = J (Api POST '/login' $jar2 ([ordered]@{username='hugo';password='hugo-pass-123'}))
([ordered]@{challenge_token=$login4.challenge_token;code=$recCode} | ConvertTo-Json -Compress) | Set-Content -NoNewline $bodyFile
$codeReuse = curl.exe -s -o NUL -w '%{http_code}' -b $jar2 -c $jar2 -H 'Content-Type: application/json' -H 'X-Forwarded-For: 100.64.77.8' --data-binary "@$bodyFile" "$api/login/2fa"
Check ($codeReuse -eq '401') 'reutilizar el mismo código de recuperación -> 401'

# Desactivar (contraseña + TOTP vigente)
$null = Api POST '/logout' $jar2
$null = Api POST '/login' $jar2 ([ordered]@{username='hugo';password='hugo-pass-123'})
$login5 = J (Api POST '/login' $jar2 ([ordered]@{username='hugo';password='hugo-pass-123'}))
# logout de arriba pudo no cerrar si no había sesión; aseguramos sesión con TOTP:
if (-not $login5.requires_2fa) {
    $login5 = J (Api POST '/login' $jar2 ([ordered]@{username='hugo';password='hugo-pass-123'}))
}
if ($login5.requires_2fa) {
    ([ordered]@{challenge_token=$login5.challenge_token;code=(Get-Totp $secret)} | ConvertTo-Json -Compress) | Set-Content -NoNewline $bodyFile
    $null = curl.exe -s -b $jar2 -c $jar2 -H 'Content-Type: application/json' -H 'X-Forwarded-For: 100.64.77.9' --data-binary "@$bodyFile" "$api/login/2fa"
}
Check ((Api POST '/me/2fa/disable' $jar2 ([ordered]@{password='incorrecta';code=(Get-Totp $secret)})).Code -eq '401') 'disable con contraseña mala -> 401'
Check ((Api POST '/me/2fa/disable' $jar2 ([ordered]@{password='hugo-pass-123';code=(Get-Totp $secret)})).Code -eq '204') 'disable correcto -> 204'
$null = Api POST '/logout' $jar2
$login6 = Api POST '/login' $jar2 ([ordered]@{username='hugo';password='hugo-pass-123'})
Check ($login6.Code -eq '200' -and ((J $login6).requires_2fa -ne $true)) 'sin 2FA, login normal -> 200 directo'

# --- Integridad ---
$dataDir = if ($env:MIDRIVE_DATA_DIR) { $env:MIDRIVE_DATA_DIR } else { Join-Path $PSScriptRoot '..\test-data' }
[IO.File]::WriteAllText("$tmp\intok.txt", 'contenido integro para probar')
$intokResp = Api POST '/files' $jar2 $null '-F' "file=@$tmp\intok.txt;filename=intok.txt"
Check ($intokResp.Code -eq '201') "subida para integridad -> 201 (código $($intokResp.Code))"
$intok = J $intokResp
$run1 = J (Api POST '/settings/integrity/run' $jar2 ([ordered]@{}))
Check ($run1.checked -ge 1 -and $run1.ok -ge 1 -and $run1.corrupt -eq 0) "integridad: run ok (checked=$($run1.checked) ok=$($run1.ok))"
$blobOk = Join-Path $dataDir "blobs\$($intok.id)"
[IO.File]::WriteAllText($blobOk, 'basura corrupta')
$run2 = J (Api POST '/settings/integrity/run' $jar2 ([ordered]@{}))
$stInt = J (Api GET '/settings/integrity' $jar2)
Check (@($stInt.issues | Where-Object { $_.name -eq 'intok.txt' -and $_.integrity_status -eq 'corrupt' }).Count -ge 1) 'blob manipulado -> marcado corrupt en Ajustes'
[IO.File]::WriteAllText("$tmp\int2.txt", 'segundo archivo')
$int2Resp = Api POST '/files' $jar2 $null '-F' "file=@$tmp\int2.txt;filename=int2.txt"
Check ($int2Resp.Code -eq '201') "segunda subida -> 201 (código $($int2Resp.Code))"
$int2 = J $int2Resp
Remove-Item (Join-Path $dataDir "blobs\$($int2.id)") -Force
$run3 = J (Api POST '/settings/integrity/run' $jar2 ([ordered]@{}))
$stInt2 = J (Api GET '/settings/integrity' $jar2)
Check (@($stInt2.issues | Where-Object { $_.name -eq 'int2.txt' -and $_.integrity_status -eq 'missing' }).Count -ge 1) 'blob borrado -> marcado missing'

# --- Logs locales sin secretos ---
$logDir = Join-Path $dataDir 'logs'
$logFiles = Get-ChildItem $logDir -File -ErrorAction SilentlyContinue
$logText = ($logFiles | ForEach-Object { Get-Content $_.FullName -Raw }) -join "`n"
Check ($logFiles.Count -ge 1) 'logs existen en data_dir\logs'
Check ($logText -notmatch 'hugo-pass-123') 'los logs no contienen la contraseña'
Check ($logText -notmatch [regex]::Escape($dataDir)) 'los logs no contienen la ruta de data_dir'

Write-Host "`nRESULTADO: $pass PASS, $fail FAIL"
if ($fail -gt 0) { exit 1 }
