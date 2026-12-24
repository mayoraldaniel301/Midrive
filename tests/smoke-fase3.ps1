<#
  Prueba Fase 3 (web servida por Rust: estáticos+fallback SPA, Range,
  búsqueda, path, lista de carpetas) sobre los endpoints nuevos.
  Requisitos: (1) cargo run desde la raíz del proyecto (sirve frontend/dist),
  (2) haber ejecutado antes tests\smoke-fase2.ps1 contra el MISMO servidor
  y carpeta de datos (usa los usuarios alice y bob ya creados).
#>
$ErrorActionPreference = 'Stop'
$base = if ($env:MIDRIVE_TEST_BASE) { $env:MIDRIVE_TEST_BASE } else { 'http://127.0.0.1:18080' }
$api  = "$base/api"
$tmp  = Join-Path $env:TEMP 'midrive-fase3'
New-Item -ItemType Directory -Force $tmp | Out-Null
Remove-Item "$tmp\*.jar", "$tmp\body.json", "$tmp\headers.txt" -ErrorAction SilentlyContinue
$aliceJar = "$tmp\alice.jar"; $bobJar = "$tmp\bob.jar"
$pass = 0; $fail = 0
function Check($cond, $label) {
    if ($cond) { $script:pass++; Write-Host "PASS: $label" }
    else       { $script:fail++; Write-Host "FAIL: $label" }
}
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
function SliceHash($bytes, $from, $count) {
    $tmpFile = "$tmp\slice.bin"
    [IO.File]::WriteAllBytes($tmpFile, $bytes[$from..($from + $count - 1)])
    return (Get-FileHash $tmpFile -Algorithm SHA256).Hash
}

# --- Frontend servido por Rust (sin Node en ejecución) ---
$idx = curl.exe -s -w "`n%{http_code}" $base/
$idxCode = ($idx -split "`n")[-1].Trim(); $idxBody = ($idx -split "`n")[0..($idx.Length - 1)] -join "`n"
Check ($idxCode -eq '200' -and $idxBody -match 'id="root"') 'GET / sirve index.html del frontend compilado'
Check ($idxBody -match 'assets/index-[^"]+\.js') 'index.html referencia el JS compilado (assets/…)'
$jsPath = [regex]::Match($idxBody, '(assets/index-[^"]+\.js)').Groups[1].Value
Check ((curl.exe -s -o NUL -w '%{http_code}' "$base/$jsPath") -eq '200') "GET /$jsPath -> 200"
$spa = curl.exe -s -w "`n%{http_code}" "$base/alguna/ruta-del-frontend"
Check ((($spa -split "`n")[-1].Trim()) -eq '200') 'fallback SPA: ruta del frontend sin archivo -> index.html'
Check ((curl.exe -s -o NUL -w '%{http_code}' "$base/no-existe.js") -eq '404') 'archivo .js inexistente -> 404 (no HTML)'
$trv = curl.exe -s --path-as-is -w "`n%{http_code}" "$base/static/../config.toml"
Check (($trv -split "`n")[-1].Trim() -eq '404' -and $trv -notmatch 'allow_registration') 'GET /static/../config.toml -> 404 sin filtrar contenido'
$swCode = curl.exe -s -o NUL -w '%{http_code}' "$base/sw.js"
Check ($swCode -eq '200') 'service worker de la PWA servido (sw.js)'

# --- Config pública (para mostrar/ocultar el registro en la web) ---
$cfg = J (Api GET '/config' $null)
Check ($cfg.allow_registration -eq $true) 'GET /api/config público: allow_registration=true'

# --- Sesiones alice/bob (creadas por smoke-fase2) ---
Check ((Api POST '/login' $aliceJar ([ordered]@{ username = 'alice'; password = 'alice-pass-1' })).Code -eq '200') 'login alice'
Check ((Api POST '/login' $bobJar ([ordered]@{ username = 'bob'; password = 'bob-pass-123' })).Code -eq '200') 'login bob'

# --- Archivo de patrón para Range ---
$src = New-Object byte[] 1000
for ($i = 0; $i -lt 1000; $i++) { $src[$i] = [byte]($i % 251) }
[IO.File]::WriteAllBytes("$tmp\rango.bin", $src)
$file = J (Api POST '/files' $aliceJar $null @('-F', "file=@$tmp\rango.bin;filename=rango.bin"))
Check ($file.size -eq 1000) 'subida rango.bin (1000 bytes)'

function RangeCall($range, $outName) {
    $hdr = "$tmp\headers.txt"
    $code = curl.exe -s -b $aliceJar -D $hdr -o "$tmp\$outName" -w '%{http_code}' -H "Range: $range" "$api/files/$($file.id)/download?inline=1"
    return @{ Code = $code; Headers = (Get-Content $hdr -Raw); Out = "$tmp\$outName" }
}
$r = RangeCall 'bytes=0-99' 'r0.bin'
Check ($r.Code -eq '206' -and $r.Headers -match '(?i)content-range:\s*bytes 0-99/1000' -and $r.Headers -match '(?i)accept-ranges:\s*bytes') 'Range bytes=0-99 -> 206 + Content-Range + Accept-Ranges'
Check ((Get-FileHash $r.Out -Algorithm SHA256).Hash -eq (SliceHash $src 0 100)) 'bytes 0-99: contenido exacto'
$r = RangeCall 'bytes=900-' 'r1.bin'
Check ($r.Code -eq '206' -and $r.Headers -match '(?i)content-range:\s*bytes 900-999/1000') 'Range bytes=900- -> 206 hasta el final'
Check ((Get-FileHash $r.Out -Algorithm SHA256).Hash -eq (SliceHash $src 900 100)) 'bytes 900-: contenido exacto'
$r = RangeCall 'bytes=-100' 'r2.bin'
Check ($r.Code -eq '206' -and $r.Headers -match '(?i)content-range:\s*bytes 900-999/1000') 'Range bytes=-100 (sufijo) -> últimos 100'
Check ((Get-FileHash $r.Out -Algorithm SHA256).Hash -eq (SliceHash $src 900 100)) 'sufijo: contenido exacto'
$r = RangeCall 'bytes=1000-2000' 'r3.bin'
Check ($r.Code -eq '416' -and $r.Headers -match '(?i)content-range:\s*bytes \*/1000') 'Range fuera del archivo -> 416 con bytes */1000'
$r = RangeCall 'bytes=abc-def' 'r4.bin'
Check ($r.Code -eq '200' -and (Get-Item $r.Out).Length -eq 1000) 'Range inválido -> 200 completo (ignorado)'

# --- Búsqueda (backend) y su aislamiento ---
[IO.File]::WriteAllText("$tmp\playa.txt", 'playa de ejemplo')
$playa = J (Api POST '/files' $aliceJar $null @('-F', "file=@$tmp\playa.txt;filename=vacaciones playa.txt"))
[IO.File]::WriteAllText("$tmp\ciento.txt", 'cien por cien')
$pct = J (Api POST '/files' $aliceJar $null @('-F', "file=@$tmp\ciento.txt;filename=100% real.txt"))
$found = J (Api GET '/search?q=playa' $aliceJar)
Check (@($found).Count -eq 1 -and $found[0].name -eq 'vacaciones playa.txt') 'alice busca "playa" -> encuentra su archivo'
$foundPct = J (Api GET '/search?q=%25' $aliceJar)
Check (@($foundPct).Count -eq 1 -and $foundPct[0].name -eq '100% real.txt') 'buscar "%" es literal (solo "100% real.txt")'
Check ((Api GET '/search?q=playa' $bobJar).Body.Trim() -eq '[]') 'bob busca "playa" -> [] (no ve lo de alice)'
Check ((Api GET '/search?q=playa' $null).Code -eq '401') 'búsqueda sin sesión -> 401'

# --- Path (migas) y lista de carpetas, con aislamiento ---
$viajes = J (Api POST '/folders' $aliceJar ([ordered]@{ name = 'Viajes'; parent_id = $null }))
$foto = J (Api POST '/files' $aliceJar $null @('-F', "file=@$tmp\playa.txt;filename=foto secreta.txt", '-F', "parent_id=$($viajes.id)"))
$path = J (Api GET "/files/$($foto.id)/path" $aliceJar)
Check (@($path).Count -eq 2 -and $path[0].name -eq 'Viajes' -and $path[1].name -eq 'foto secreta.txt') 'path de alice: Viajes > foto secreta.txt'
Check ((Api GET "/files/$($foto.id)/path" $bobJar).Code -eq '404') 'bob pide el path de alice -> 404'
Check ((Api GET '/folders' $aliceJar).Body -match 'Viajes') 'alice lista sus carpetas (Viajes está)'
Check ((Api GET '/folders' $bobJar).Body -notmatch 'Viajes') 'bob NO ve la carpeta Viajes de alice'

# --- Uso de almacenamiento (barra de la UI) ---
$usageA = J (Api GET '/usage' $aliceJar)
$usageB = J (Api GET '/usage' $bobJar)
Check ($usageA.used_bytes -ge 1000 -and $usageA.disk_total_bytes -gt 0) "usage alice: used_bytes=$($usageA.used_bytes), disk_total>0"
Check ($usageB.used_bytes -lt $usageA.used_bytes) 'usage bob < alice (suma por owner)'
Check ((Api GET '/usage' $null).Code -eq '401') 'usage sin sesión -> 401'

# --- Limpieza ---
$null = Api DELETE "/files/$($file.id)" $aliceJar
$null = Api DELETE "/files/$($playa.id)" $aliceJar
$null = Api DELETE "/files/$($pct.id)" $aliceJar
$null = Api DELETE "/files/$($viajes.id)" $aliceJar

Write-Host "`nRESULTADO: $pass PASS, $fail FAIL"
if ($fail -gt 0) { exit 1 }
