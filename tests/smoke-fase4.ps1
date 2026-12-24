<#
  Prueba Fase 4 (PWA servida por Rust + subidas reanudables por trozos).
  Requisitos: (1) frontend compilado (npm run build) y cargo run,
  (2) haber ejecutado antes smoke-fase2.ps1 contra el mismo servidor/datos
      (usa usuarios alice y bob ya creados).
  El "corte" se simula dejando un trozo sin subir y consultando el estado;
  la reanudación continúa desde ahí hasta obtener el archivo idéntico.
#>
$ErrorActionPreference = 'Stop'
$base = if ($env:MIDRIVE_TEST_BASE) { $env:MIDRIVE_TEST_BASE } else { 'http://127.0.0.1:18080' }
$api  = "$base/api"
$tmp  = Join-Path $env:TEMP 'midrive-fase4'
New-Item -ItemType Directory -Force $tmp | Out-Null
Remove-Item "$tmp\*.jar", "$tmp\body.json", "$tmp\chunk*.bin" -ErrorAction SilentlyContinue
$aliceJar = "$tmp\alice.jar"; $bobJar = "$tmp\bob.jar"
$pass = 0; $fail = 0
function Check($cond, $label) {
    if ($cond) { $script:pass++; Write-Host "PASS: $label" }
    else       { $script:fail++; Write-Host "FAIL: $label" }
}
function Api($method, $path, $jar, $bodyObj) {
    $args = @('-s', '-w', "`n%{http_code}")
    if ($jar) { $args += @('-b', $jar, '-c', $jar) }
    if ($method -ne 'GET') { $args += @('-X', $method) }
    if ($bodyObj) {
        $bf = "$tmp\body.json"
        ($bodyObj | ConvertTo-Json -Compress) | Set-Content -NoNewline $bf
        $args += @('-H', 'Content-Type: application/json', '-d', "@$bf")
    }
    $args += "$api$path"
    $lines = (& curl.exe @args) -split "`n"
    return @{ Code = $lines[-1].Trim(); Body = ($lines[0..($lines.Count - 2)] -join "`n") }
}
function J($resp) { if ($resp.Body) { $resp.Body | ConvertFrom-Json } else { $null } }
function PutChunk($jar, $uid, $idx, $file) {
    $lines = (& curl.exe -s -w "`n%{http_code}" -b $jar -c $jar -X PUT -H 'Content-Type: application/octet-stream' --data-binary "@$file" "$api/uploads/$uid/chunks/$idx") -split "`n"
    return @{ Code = $lines[-1].Trim(); Body = ($lines[0..($lines.Count - 2)] -join "`n") }
}

# --- Manifiesto, iconos y HTML (instalable) ---
$man = curl.exe -s "$base/manifest.webmanifest"
Check ($man -match '"start_url":"/"' -and $man -match '"display":"standalone"') 'manifest: start_url=/ y display=standalone'
Check ($man -match '192x192' -and $man -match '512x512' -and $man -match 'maskable') 'manifest: iconos 192, 512 y maskable'
Check ($man -match '"theme_color":"#2563eb"') 'manifest: theme_color'
foreach ($icon in 'icons/pwa-192.png', 'icons/pwa-512.png', 'icons/maskable-512.png', 'icons/apple-touch-icon.png') {
    Check ((curl.exe -s -o NUL -w '%{http_code}' "$base/$icon") -eq '200') "GET /$icon -> 200"
}
$idx = curl.exe -s $base/
Check ($idx -match 'apple-touch-icon' -and $idx -match 'apple-mobile-web-app-capable') 'index.html: metas Apple (Añadir a pantalla de inicio)'
Check ($idx -match 'app-splash') 'index.html: splash de carga presente'
Check ((curl.exe -s -o NUL -w '%{http_code}' "$base/sw.js") -eq '200') 'service worker servido'

# --- Sesiones alice/bob ---
Check ((Api POST '/login' $aliceJar ([ordered]@{ username = 'alice'; password = 'alice-pass-1' })).Code -eq '200') 'login alice'
Check ((Api POST '/login' $bobJar ([ordered]@{ username = 'bob'; password = 'bob-pass-123' })).Code -eq '200') 'login bob'

# --- Archivo de 2,5 MiB -> 3 trozos (1 MiB, 1 MiB, 0,5 MiB) ---
if ((Api GET '/me' $aliceJar).Code -ne '200') { Write-Host 'Ejecuta antes smoke-fase2.ps1'; exit 2 }
$src = New-Object byte[] 2621440
for ($i = 0; $i -lt $src.Length; $i++) { $src[$i] = [byte]($i % 251) }
[IO.File]::WriteAllBytes("$tmp\trozo.bin", $src)
[IO.File]::WriteAllBytes("$tmp\chunk0.bin", $src[0..1048575])
[IO.File]::WriteAllBytes("$tmp\chunk1.bin", $src[1048576..2097151])
[IO.File]::WriteAllBytes("$tmp\chunk2.bin", $src[2097152..2621439])
[IO.File]::WriteAllText("$tmp\chunk-corto.bin", '0123456789')

$init = J (Api POST '/uploads' $aliceJar ([ordered]@{ name = 'trozo.bin'; size = 2621440; parent_id = $null }))
$uid = $init.upload_id
Check ($uid -and $init.chunk_size -eq 1048576 -and $init.size -eq 2621440) "init de subida -> upload_id + chunk_size=1MiB"

# --- Validaciones previas ---
Check ((PutChunk $aliceJar $uid 5 "$tmp\chunk-corto.bin").Code -eq '400') 'trozo con índice fuera de rango -> 400'
Check ((PutChunk $aliceJar $uid 0 "$tmp\chunk-corto.bin").Code -eq '400') 'trozo de longitud incorrecta -> 400'

# --- Subir trozos 0 y 2 (fuera de orden) y "cortar" antes del 1 ---
Check ((PutChunk $aliceJar $uid 0 "$tmp\chunk0.bin").Code -eq '200') 'PUT trozo 0 -> 200'
Check ((PutChunk $aliceJar $uid 2 "$tmp\chunk2.bin").Code -eq '200') 'PUT trozo 2 (fuera de orden) -> 200'
$st = J (Api GET "/uploads/$uid" $aliceJar)
Check (@($st.received).Count -eq 2 -and $st.received[0] -eq 0 -and $st.received[1] -eq 2) 'estado tras el corte: recibidos [0,2]'
Check (@($st.missing).Count -eq 1 -and $st.missing[0] -eq 1 -and $st.complete -eq $false) 'estado tras el corte: falta [1], complete=false'
Check ((Api GET "/uploads/$uid" $bobJar).Code -eq '404') 'bob consulta la subida de alice -> 404'
Check ((PutChunk $bobJar $uid 1 "$tmp\chunk1.bin").Code -eq '404') 'bob sube un trozo a la subida de alice -> 404'
Check ((Api POST "/uploads/$uid/finish" $aliceJar).Code -eq '409') 'finalizar con un trozo pendiente -> 409'

# --- Reanudar: solo falta el trozo 1 ---
Check ((PutChunk $aliceJar $uid 1 "$tmp\chunk1.bin").Code -eq '200') 'reanudar: PUT trozo 1 -> 200'
$st = J (Api GET "/uploads/$uid" $aliceJar)
Check ($st.complete -eq $true) 'estado: complete=true'

$fin = Api POST "/uploads/$uid/finish" $aliceJar
$file = J $fin
Check ($fin.Code -eq '201' -and $file.size -eq 2621440) 'finish -> 201 archivo creado (2621440 bytes)'
Check ($file.sha256 -eq (Get-FileHash "$tmp\trozo.bin" -Algorithm SHA256).Hash.ToLower()) 'SHA-256 del archivo reanudado == original'
curl.exe -s -b $aliceJar -o "$tmp\trozo-desc.bin" "$api/files/$($file.id)/download"
Check ((Get-FileHash "$tmp\trozo-desc.bin" -Algorithm SHA256).Hash -eq (Get-FileHash "$tmp\trozo.bin" -Algorithm SHA256).Hash) 'descarga: contenido idéntico al original'
Check ((Api POST "/uploads/$uid/finish" $aliceJar).Code -eq '404') 'finish repetido (sesión ya cerrada) -> 404'

# --- Range sobre el archivo reanudado (descargas reanudables) ---
$hdr = "$tmp\headers.txt"
$code = curl.exe -s -b $aliceJar -D $hdr -o "$tmp\porc.bin" -w '%{http_code}' -H 'Range: bytes=1000000-1000099' "$api/files/$($file.id)/download?inline=1"
$expFile = "$tmp\esperado.bin"
[IO.File]::WriteAllBytes($expFile, $src[1000000..1000099])
Check ($code -eq '206' -and (Get-FileHash "$tmp\porc.bin" -Algorithm SHA256).Hash -eq (Get-FileHash $expFile -Algorithm SHA256).Hash) 'Range en descarga reanudable: bytes 1000000-1000099 exactos'

# --- Aislamiento de carpeta en init + archivo vacío + abortar ---
$folder = J (Api POST '/folders' $aliceJar ([ordered]@{ name = 'CarpetaAlice'; parent_id = $null }))
Check ((Api POST '/uploads' $bobJar ([ordered]@{ name = 'x.bin'; size = 10; parent_id = $folder.id })).Code -eq '404') 'bob inicia subida dentro de carpeta de alice -> 404'
$vacio = J (Api POST '/uploads' $aliceJar ([ordered]@{ name = 'vacio.bin'; size = 0 }))
$finVacio = J (Api POST "/uploads/$($vacio.upload_id)/finish" $aliceJar)
Check ($finVacio.size -eq 0) 'archivo de 0 bytes por trozos: finish OK'
$ab = J (Api POST '/uploads' $aliceJar ([ordered]@{ name = 'abortar.bin'; size = 10 }))
Check ((PutChunk $aliceJar $ab.upload_id 0 "$tmp\chunk-corto.bin").Code -eq '200') 'subida a abortar: trozo 0 OK'
Check ((Api DELETE "/uploads/$($ab.upload_id)" $aliceJar).Code -eq '204') 'abortar subida -> 204'
Check ((Api GET "/uploads/$($ab.upload_id)" $aliceJar).Code -eq '404') 'tras abortar, estado -> 404'

# --- Limpieza ---
$null = Api DELETE "/files/$($file.id)" $aliceJar
$null = Api DELETE "/files/$($finVacio.id)" $aliceJar
$null = Api DELETE "/files/$($folder.id)" $aliceJar

Write-Host "`nRESULTADO: $pass PASS, $fail FAIL"
if ($fail -gt 0) { exit 1 }
