<#
  Prueba Fase 6 (extras): papelera, cuota y enlaces para compartir.
  Requisitos: servidor con tests\config-test.toml (cuota 16 MiB) y haber
  ejecutado antes smoke-fase2.ps1 (usuarios alice/bob).
  La purga por antigüedad y la caducidad de shares se prueban atrasando
  fechas en la BD con python3 si está disponible (si no, se saltan).
#>
$ErrorActionPreference = 'Stop'
$base = if ($env:MIDRIVE_TEST_BASE) { $env:MIDRIVE_TEST_BASE } else { 'http://127.0.0.1:18080' }
$api  = "$base/api"
$tmp  = Join-Path $env:TEMP 'midrive-fase6'
New-Item -ItemType Directory -Force $tmp | Out-Null
Remove-Item "$tmp\*.jar", "$tmp\body.json", "$tmp\backdate.py" -ErrorAction SilentlyContinue
$aliceJar = "$tmp\alice.jar"; $bobJar = "$tmp\bob.jar"; $pubJar = "$tmp\pub.jar"
$pass = 0; $fail = 0; $skip = 0
function Check($cond, $label) {
    if ($cond) { $script:pass++; Write-Host "PASS: $label" }
    else       { $script:fail++; Write-Host "FAIL: $label" }
}
function SkipCheck($label) { $script:skip++; Write-Host "SKIP: $label" }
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
    $args += "$api$path"
    $lines = (& curl.exe @args) -split "`n"
    return @{ Code = $lines[-1].Trim(); Body = ($lines[0..($lines.Count - 2)] -join "`n") }
}
function J($resp) { if ($resp.Body) { $resp.Body | ConvertFrom-Json } else { $null } }
function Pub($method, $path, $jar, $bodyObj) {
    return (Api $method $path $jar $bodyObj)
}
function DbPath() {
    if ($env:MIDRIVE_DATA_DIR -and (Test-Path "$env:MIDRIVE_DATA_DIR\metadata.db")) { return "$env:MIDRIVE_DATA_DIR\metadata.db" }
    $alt = Join-Path $PSScriptRoot '..\test-data\metadata.db'
    if (Test-Path $alt) { return $alt }
    return $null
}
function Backdate($sql) {
    $db = DbPath
    $py = Get-Command python -ErrorAction SilentlyContinue
    if (-not $db -or -not $py) { return $false }
    $code = "import sqlite3`ncon = sqlite3.connect(r'$db')`n$($sql -join "`n")`ncon.commit()`ncon.close()`n"
    [IO.File]::WriteAllText("$tmp\backdate.py", $code)
    & python "$tmp\backdate.py" | Out-Null
    return ($LASTEXITCODE -eq 0)
}

Check ((Api POST '/login' $aliceJar ([ordered]@{ username = 'alice'; password = 'alice-pass-1' })).Code -eq '200') 'login alice'
Check ((Api POST '/login' $bobJar ([ordered]@{ username = 'bob'; password = 'bob-pass-123' })).Code -eq '200') 'login bob'
[IO.File]::WriteAllText("$tmp\contenido.txt", 'contenido de prueba fase 6')

# --- Papelera: borrar / restaurar / borrar definitivo ---
$vuelve = J (Api POST '/files' $aliceJar $null @('-F', "file=@$tmp\contenido.txt;filename=vuelve.txt"))
Check ((Api DELETE "/files/$($vuelve.id)" $aliceJar).Code -eq '204') 'borrar vuelve.txt -> 204 (a la papelera)'
Check ((Api GET "/files/$($vuelve.id)/download" $aliceJar).Code -eq '404') 'en papelera, descargar por la vía normal -> 404'
$trash1 = J (Api GET '/trash' $aliceJar)
Check (@($trash1).Count -ge 1 -and ($trash1.name -contains 'vuelve.txt')) 'la papelera lista vuelve.txt'
$restored = J (Api POST "/files/$($vuelve.id)/restore" $aliceJar)
Check ($restored.name -eq 'vuelve.txt') 'restaurar vuelve.txt -> 200'
curl.exe -s -b $aliceJar -o "$tmp\vuelve-desc.txt" "$api/files/$($vuelve.id)/download"
Check ((Get-Content "$tmp\vuelve-desc.txt" -Raw) -match 'contenido de prueba') 'restaurado: contenido íntegro'

# Lotes: hijo borrado antes que su carpeta no revive con ella
$folder = J (Api POST '/folders' $aliceJar ([ordered]@{ name = 'PorRestaurar'; parent_id = $null }))
$inner = J (Api POST '/files' $aliceJar $null @('-F', "file=@$tmp\contenido.txt;filename=hijo.txt", '-F', "parent_id=$($folder.id)"))
$null = Api DELETE "/files/$($inner.id)" $aliceJar
$null = Api DELETE "/files/$($folder.id)" $aliceJar
$trash2 = J (Api GET '/trash' $aliceJar)
Check (($trash2.name -contains 'PorRestaurar') -and -not ($trash2.name -contains 'hijo.txt')) 'papelera: raíz = carpeta (el hijo no sale suelto)'
Check ((Api POST "/files/$($inner.id)/restore" $aliceJar).Code -eq '409') 'restaurar el hijo con el padre borrado -> 409'
$null = Api POST "/files/$($folder.id)/restore" $aliceJar
$inFolder = J (Api GET "/files?parent_id=$($folder.id)" $aliceJar)
Check (@($inFolder).Count -eq 0) 'tras restaurar la carpeta, el hijo sigue borrado (su lote era otro)'
$trash3 = J (Api GET '/trash' $aliceJar)
Check ($trash3.name -contains 'hijo.txt') 'el hijo reaparece en papelera con el padre vivo'
$null = Api POST "/files/$($inner.id)/restore" $aliceJar
$inFolder = J (Api GET "/files?parent_id=$($folder.id)" $aliceJar)
Check (@($inFolder).Count -eq 1) 'restaurado el hijo: vuelve a su carpeta'
$null = Api DELETE "/files/$($folder.id)" $aliceJar
Check ((Api DELETE "/trash/$($folder.id)" $aliceJar).Code -eq '204') 'borrado definitivo de la carpeta -> 204'
Check ((Api GET "/files/$($inner.id)/download" $aliceJar).Code -eq '404') 'definitivo: el hijo ya no existe'
Check ((Api DELETE "/files/$($vuelve.id)" $aliceJar).Code -eq '204') 'vuelve.txt otra vez a la papelera'
Check ((Api DELETE "/files/$($vuelve.id)" $aliceJar).Code -eq '404') 'borrar lo ya borrado por la vía normal -> 404'
Check ((Api POST "/files/$($vuelve.id)/restore" $bobJar).Code -eq '404') 'bob restaura el archivo de alice -> 404'
Check ((J (Api GET '/trash' $bobJar)).name -notcontains 'vuelve.txt') 'bob no ve en su papelera lo de alice'

# Purga automática por antigüedad (atrasa la fecha en BD si hay python)
$expira = J (Api POST '/files' $aliceJar $null @('-F', "file=@$tmp\contenido.txt;filename=expira.txt"))
$null = Api DELETE "/files/$($expira.id)" $aliceJar
if (Backdate @("con.execute(""UPDATE files SET deleted_at='2001-01-01T00:00:00+00:00' WHERE id='$($expira.id)'"")")) {
    $trash4 = J (Api GET '/trash' $aliceJar)
    Check ($trash4.name -notcontains 'expira.txt') 'purga: al listar se borra lo caducado (>30 días)'
} else { SkipCheck 'purga por antigüedad (sin python/BD accesible)' }

# --- Cuota ---
$u0 = J (Api GET '/usage' $aliceJar)
Check ($u0.quota_bytes -eq 16777216) 'usage: cuota de la config (16 MiB)'
Check ($u0.min_free_bytes -eq 0) 'usage: min_free_bytes expuesto (0 en config de pruebas)'
Check ($u0.used_bytes -eq ($u0.live_bytes + $u0.trash_bytes)) 'usage: used = live + trash'
$bigFile = "$tmp\cuota.bin"
[IO.File]::WriteAllBytes($bigFile, (New-Object byte[] 100000))
$mil = J (Api POST '/files' $aliceJar $null @('-F', "file=@$bigFile;filename=cuenta.txt"))
$u1 = J (Api GET '/usage' $aliceJar)
$null = Api DELETE "/files/$($mil.id)" $aliceJar
$u2 = J (Api GET '/usage' $aliceJar)
Check ($u2.used_bytes -eq $u1.used_bytes -and $u2.trash_bytes -ge 100000) 'la papelera cuenta para la cuota (used no baja al borrar)'
$huge = $u2.quota_bytes + 1
$initHuge = Api POST '/uploads' $aliceJar ([ordered]@{ name = 'huge.bin'; size = $huge })
Check ($initHuge.Code -eq '413') 'init por trozos por encima de la cuota -> 413'
$initFit = Api POST '/uploads' $aliceJar ([ordered]@{ name = 'fit.bin'; size = ($u2.quota_bytes - $u2.used_bytes) })
Check ($initFit.Code -eq '201') 'init por trozos que cabe justo -> 201'
if ($initFit.Code -eq '201') {
    $fitId = (J $initFit).upload_id
    $null = Api DELETE "/uploads/$fitId" $aliceJar
}
[IO.File]::WriteAllBytes("$tmp\enorme.bin", (New-Object byte[] $huge))
Check ((Api POST '/files' $aliceJar $null @('-F', "file=@$tmp\enorme.bin;filename=enorme.bin")).Code -eq '413') 'subida clásica por encima de la cuota -> 413'

# --- Enlaces para compartir ---
$shareDir = J (Api POST '/folders' $aliceJar ([ordered]@{ name = 'CarpetaShares'; parent_id = $null }))
Check ((Api POST "/files/$($shareDir.id)/shares" $aliceJar ([ordered]@{})).Code -eq '400') 'compartir una carpeta -> 400 (solo archivos)'
$shareme = J (Api POST '/files' $aliceJar $null @('-F', "file=@$tmp\contenido.txt;filename=shareme.txt"))
$created = Api POST "/files/$($shareme.id)/shares" $aliceJar ([ordered]@{})
$share1 = J $created
Check ($created.Code -eq '201' -and $share1.url_path -match '^/s/[0-9a-f]{64}$') 'crear enlace sin contraseña -> 201 /s/<token>'
$meta = J (Pub GET "/public/shares/$($share1.token)" $null)
Check ($meta.requires_password -eq $false -and $meta.name -eq 'shareme.txt') 'público sin login: metadatos del enlace'
curl.exe -s -o "$tmp\share-desc.txt" "$api/public/shares/$($share1.token)/download"
Check ((Get-Content "$tmp\share-desc.txt" -Raw) -match 'contenido de prueba') 'público sin login: descarga correcta sin cookie'
Check ((Pub GET "/public/shares/token-falso" $null).Code -eq '404') 'token falso -> 404 genérico'
$sharesA = J (Api GET "/files/$($shareme.id)/shares" $aliceJar)
Check (@($sharesA).Count -eq 1 -and $sharesA[0].id -eq $share1.id) 'alice lista los enlaces del archivo'
Check ((Api GET "/files/$($shareme.id)/shares" $bobJar).Code -eq '404') 'bob lista shares de alice -> 404'

# Contraseña: lockout tras 5 fallos en ese enlace
$pwfile = J (Api POST '/files' $aliceJar $null @('-F', "file=@$tmp\contenido.txt;filename=conclave.txt"))
$sharePw = J (Api POST "/files/$($pwfile.id)/shares" $aliceJar ([ordered]@{ password = 'demo1234' }))
$metaPw = J (Pub GET "/public/shares/$($sharePw.token)" $null)
Check ($metaPw.requires_password -eq $true -and $null -eq $metaPw.name) 'con contraseña: la metadata no revela ni el nombre'
Check ((Pub GET "/public/shares/$($sharePw.token)/download" $null).Code -eq '401') 'descarga con contraseña sin desbloquear -> 401'
$codes = @()
1..4 | ForEach-Object { $codes += (Pub POST "/public/shares/$($sharePw.token)/unlock" $null ([ordered]@{ password = 'mal-mal-mal' })).Code }
$codes += (Pub POST "/public/shares/$($sharePw.token)/unlock" $null ([ordered]@{ password = 'mal-mal-mal' })).Code
Check (($codes -join ',') -eq '401,401,401,401,429') "recover contraseña: 401x4 + 429 ($($codes -join ','))"
Check ((Pub POST "/public/shares/$($sharePw.token)/unlock" $null ([ordered]@{ password = 'demo1234' })).Code -eq '429') 'bloqueado: ni con la contraseña correcta entra'

# Segundo enlace con contraseña: desbloqueo correcto y descarga
$pwfile2 = J (Api POST '/files' $aliceJar $null @('-F', "file=@$tmp\contenido.txt;filename=conclave2.txt"))
$sharePw2 = J (Api POST "/files/$($pwfile2.id)/shares" $aliceJar ([ordered]@{ password = 'demo1234' }))
Check ((Pub POST "/public/shares/$($sharePw2.token)/unlock" $pubJar ([ordered]@{ password = 'demo1234' })).Code -eq '200') 'desbloqueo correcto -> 200 + cookie'
curl.exe -s -b $pubJar -o "$tmp\pw-desc.txt" "$api/public/shares/$($sharePw2.token)/download"
Check ((Get-Content "$tmp\pw-desc.txt" -Raw) -match 'contenido de prueba') 'con la cookie de desbloqueo: descarga OK'
Check ((Api DELETE "/shares/$($sharePw2.id)" $bobJar).Code -eq '404') 'bob revoca el enlace de alice -> 404'

# Caducidad (atrasa expires_at en BD si hay python)
$shareExp = J (Api POST "/files/$($shareme.id)/shares" $aliceJar ([ordered]@{ expires_in_days = 1 }))
if (Backdate @("con.execute(""UPDATE shares SET expires_at='2001-01-01T00:00:00+00:00' WHERE id='$($shareExp.id)'"")")) {
    Check ((Pub GET "/public/shares/$($shareExp.token)" $null).Code -eq '404') 'enlace caducado -> 404 genérico'
} else { SkipCheck 'caducidad de share (sin python/BD accesible)' }

# Revocar el primer enlace
Check ((Api DELETE "/shares/$($share1.id)" $aliceJar).Code -eq '204') 'alice revoca su enlace -> 204'
Check ((Pub GET "/public/shares/$($share1.token)" $null).Code -eq '404') 'revocado: el enlace ya no resuelve -> 404'

# --- Auditoría SSD: todo vive dentro de data_dir ---
$dataAudit = if ($env:MIDRIVE_DATA_DIR) { $env:MIDRIVE_DATA_DIR } else { Join-Path $PSScriptRoot '..\test-data' }
Check ((Test-Path "$dataAudit\blobs") -and (Test-Path "$dataAudit\metadata.db") -and (Test-Path "$dataAudit\tmp-uploads")) 'SSD audit: blobs/, metadata.db y tmp-uploads/ dentro de data_dir'

# --- min_free_bytes: instancia aislada en :18081 con el disco "lleno" ---
$miniTmp = "$tmp\minfree"
if (Test-Path $miniTmp) { Remove-Item -Recurse -Force $miniTmp }
New-Item -ItemType Directory -Force $miniTmp | Out-Null
$miniData = "$miniTmp\data" -replace '\\', '\\'
$miniCfgText = "data_dir = `"$miniData`"`nbind_addr = `"127.0.0.1`"`nport = 18081`nallow_registration = true`ncookie_secure = false`nmin_free_bytes = 999999999999`ntrash_retention_days = 30`n"
[IO.File]::WriteAllText("$miniTmp\config.toml", $miniCfgText)
$exe = Join-Path $PSScriptRoot '..\target\debug\midrive.exe'
$bakCfg = $env:MIDRIVE_CONFIG; $bakData = $env:MIDRIVE_DATA_DIR
$env:MIDRIVE_CONFIG = "$miniTmp\config.toml"
$env:MIDRIVE_DATA_DIR = "$miniTmp\data"
$proc = Start-Process -FilePath $exe -PassThru -WindowStyle Hidden
try {
    $mbase = 'http://127.0.0.1:18081/api'
    $ready = $false
    for ($i = 0; $i -lt 40 -and -not $ready; $i++) {
        Start-Sleep -Milliseconds 300
        $h = curl.exe -s "$mbase/health" 2>$null
        if ($h -match 'ok') { $ready = $true }
    }
    Check ($ready) 'instancia min_free arranca en :18081'
    if ($ready) {
        [IO.File]::WriteAllText("$miniTmp\body.json", '{"username":"minfree","password":"minfree-pass-1"}')
        curl.exe -s -c "$miniTmp\j.txt" -H 'Content-Type: application/json' --data-binary "@$miniTmp\body.json" "$mbase/register" | Out-Null
        $mu = curl.exe -s -b "$miniTmp\j.txt" "$mbase/usage" | ConvertFrom-Json
        Check ($mu.min_free_bytes -eq 999999999999) 'usage expone min_free_bytes (instancia aislada)'
        [IO.File]::WriteAllText("$miniTmp\mini.txt", 'hola')
        $c1 = curl.exe -s -o NUL -w '%{http_code}' -b "$miniTmp\j.txt" -F "file=@$miniTmp\mini.txt;filename=mini.txt" "$mbase/files"
        Check ($c1 -eq '507') "subida clasica con SSD 'lleno' -> 507 (dio $c1)"
        [IO.File]::WriteAllText("$miniTmp\init.json", '{"name":"mini.bin","size":10}')
        $c2 = curl.exe -s -o NUL -w '%{http_code}' -b "$miniTmp\j.txt" -H 'Content-Type: application/json' --data-binary "@$miniTmp\init.json" "$mbase/uploads"
        Check ($c2 -eq '507') "init por trozos con SSD 'lleno' -> 507 (dio $c2)"
    }
} finally {
    if ($proc) { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue }
    $env:MIDRIVE_CONFIG = $bakCfg
    $env:MIDRIVE_DATA_DIR = $bakData
}

# --- Limpieza: vaciar papelera y borrar auxiliares ---
Check ((Api DELETE '/trash' $aliceJar).Code -eq '204') 'vaciar papelera -> 204'
Check ((J (Api GET '/trash' $aliceJar)).Count -eq 0) 'papelera vacía tras vaciar'
foreach ($f in @($vuelve, $shareme, $pwfile, $pwfile2)) {
    $null = Api DELETE "/files/$($f.id)" $aliceJar
    $null = Api DELETE "/trash/$($f.id)" $aliceJar
}
$null = Api DELETE "/files/$($shareDir.id)" $aliceJar
$null = Api DELETE "/trash/$($shareDir.id)" $aliceJar
$null = Api DELETE '/trash' $aliceJar

Write-Host "`nRESULTADO: $pass PASS, $fail FAIL, $skip SKIP"
if ($fail -gt 0) { exit 1 }
