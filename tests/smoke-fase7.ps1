<#
  Prueba Fase 6 · Parte 2 (funcionalidades): ZIP, miniaturas, favoritos,
  recientes, duplicados, ajustes (contraseña/sesiones/actividad/by-type)
  y /api/health ampliado.
  Requisitos: servidor con tests\config-test.toml en MIDRIVE_TEST_BASE
  (defecto http://127.0.0.1:18080). Crea su propio usuario (gina).
#>
$ErrorActionPreference = 'Stop'
$base = if ($env:MIDRIVE_TEST_BASE) { $env:MIDRIVE_TEST_BASE } else { 'http://127.0.0.1:18080' }
$api  = "$base/api"
$tmp  = Join-Path $env:TEMP 'midrive-fase7'
New-Item -ItemType Directory -Force $tmp | Out-Null
Remove-Item "$tmp\*.jar", "$tmp\body.json" -ErrorAction SilentlyContinue
$jar = "$tmp\gina.jar"; $jar2 = "$tmp\gina2.jar"; $jar3 = "$tmp\gina3.jar"
$pass = 0; $fail = 0
function Check($cond, $label) {
    if ($cond) { $script:pass++; Write-Host "PASS: $label" }
    else       { $script:fail++; Write-Host "FAIL: $label" }
}
function Api($method, $path, $jarArg, $bodyObj, $extra = @()) {
    $a = @('-s','-w',"`n%{http_code}")
    if ($jarArg) { $a += @('-b',$jarArg,'-c',$jarArg) }
    if ($method -ne 'GET') { $a += @('-X',$method) }
    if ($bodyObj) { $bf="$tmp\body.json"; ($bodyObj|ConvertTo-Json -Compress)|Set-Content -NoNewline $bf; $a += @('-H','Content-Type: application/json','-d',"@$bf") }
    $a += $extra; $a += "$api$path"
    $lines = (& curl.exe @a) -split "`n"
    return @{ Code=$lines[-1].Trim(); Body=($lines[0..($lines.Count-2)] -join "`n") }
}
function J($r){ if($r.Body){ $r.Body|ConvertFrom-Json } }

$reg = Api POST '/register' $jar ([ordered]@{username='gina';password='gina-pass-123'})
Check ($reg.Code -eq '201') 'registro gina -> 201'
[IO.File]::WriteAllText("$tmp\contenido.txt", 'contenido fase 7 para pruebas')

# --- Health ampliado ---
$h = J (Api GET '/health' $null)
Check ($h.version -and $h.db -eq 'ok' -and $h.disk_total_bytes -gt 0 -and $h.disk_free_bytes -ge 0) 'health: version + db ok + disco'

# --- Miniatura de imagen (y cache en data_dir\thumbs) ---
$icon = Join-Path $PSScriptRoot '..\frontend\public\icons\pwa-512.png'
$img = J (Api POST '/files' $jar $null @('-F', "file=@$icon;filename=foto.png;type=image/png"))
$hdrFile = "$tmp\thumb-h.txt"
$codeT = curl.exe -s -b $jar -D $hdrFile -o "$tmp\thumb.jpg" -w '%{http_code}' "$api/files/$($img.id)/thumbnail"
$tb = [IO.File]::ReadAllBytes("$tmp\thumb.jpg")
Check ($codeT -eq '200' -and ((Get-Content $hdrFile -Raw) -match '(?i)content-type:\s*image/jpeg') -and $tb[0] -eq 0xFF -and $tb[1] -eq 0xD8) 'miniatura: 200 image/jpeg con magic FFD8'
$dataAudit = if ($env:MIDRIVE_DATA_DIR) { $env:MIDRIVE_DATA_DIR } else { Join-Path $PSScriptRoot '..\test-data' }
Check ((Test-Path "$dataAudit\thumbs") -and (Get-ChildItem "$dataAudit\thumbs" -File).Count -ge 1) 'miniatura cacheada en data_dir\thumbs'
$txt = J (Api POST '/files' $jar $null @('-F', "file=@$tmp\contenido.txt;filename=doc.txt;type=text/plain"))
Check ((Api GET "/files/$($txt.id)/thumbnail" $jar).Code -eq '400') 'miniatura de un .txt -> 400'

# --- ZIP de carpeta en streaming ---
$folder = J (Api POST '/folders' $jar ([ordered]@{name='CarpetaZip';parent_id=$null}))
$null = Api POST '/files' $jar $null @('-F', "file=@$tmp\contenido.txt;filename=a.txt", '-F', "parent_id=$($folder.id)")
$null = Api POST '/files' $jar $null @('-F', "file=@$tmp\contenido.txt;filename=b.txt", '-F', "parent_id=$($folder.id)")
$codeZ = curl.exe -s -b $jar -o "$tmp\carpeta.zip" -w '%{http_code}' "$api/files/$($folder.id)/download-zip"
$zb = [IO.File]::ReadAllBytes("$tmp\carpeta.zip")
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [IO.Compression.ZipFile]::OpenRead("$tmp\carpeta.zip")
$names = @($zip.Entries | ForEach-Object { $_.FullName })
$zip.Dispose()
Check ($codeZ -eq '200' -and $zb[0] -eq 0x50 -and $zb[1] -eq 0x4B -and ($names -contains 'a.txt') -and ($names -contains 'b.txt')) "ZIP carpeta -> 200 PK, entradas: $($names -join ', ')"
Check ((Api GET "/files/$($txt.id)/download-zip" $jar).Code -eq '400') 'ZIP de un archivo suelto -> 400'

# --- Favoritos ---
$fav1 = J (Api POST "/files/$($txt.id)/favorite" $jar)
Check ($fav1.favorite -eq $true) 'favorite on -> true'
$favs = J (Api GET '/favorites' $jar)
Check (@($favs).Count -eq 1 -and $favs[0].name -eq 'doc.txt') 'GET /favorites contiene doc.txt'
$fav0 = J (Api POST "/files/$($txt.id)/favorite" $jar)
Check ($fav0.favorite -eq $false) 'favorite off -> false'
Check ((Api GET '/favorites' $jar).Body.Trim() -eq '[]') 'favoritos vacío tras quitar'

# --- Recientes ---
$rec = J (Api POST '/files' $jar $null @('-F', "file=@$tmp\contenido.txt;filename=recien.txt"))
$recents = J (Api GET '/recents?limit=5' $jar)
Check ($recents[0].name -eq 'recien.txt') 'recientes: recien.txt es el más reciente'

# --- Duplicados por SHA-256 ---
$null = Api POST '/files' $jar $null @('-F', "file=@$tmp\contenido.txt;filename=dup1.txt")
$null = Api POST '/files' $jar $null @('-F', "file=@$tmp\contenido.txt;filename=dup2.txt")
$dups = J (Api GET '/duplicates' $jar)
$grupo = $dups | Where-Object { $_.count -ge 2 } | Select-Object -First 1
Check ($grupo -and $grupo.count -ge 2 -and $grupo.size -gt 0) "duplicados: grupo de $($grupo.count) con mismo sha/tamaño"

# --- Ajustes: contraseña, sesiones ---
Check ((Api POST '/me/password' $jar ([ordered]@{current_password='incorrecta';new_password='nueva-clave-123'})).Code -eq '401') 'cambiar contraseña con la actual mal -> 401'
Check ((Api POST '/me/password' $jar ([ordered]@{current_password='gina-pass-123';new_password='nueva-clave-123'})).Code -eq '204') 'cambiar contraseña correcta -> 204'
Check ((Api POST '/login' $jar2 ([ordered]@{username='gina';password='nueva-clave-123'})).Code -eq '200') 'login con la contraseña nueva -> 200'
$sessions = J (Api GET '/me/sessions' $jar2)
Check (@($sessions).Count -ge 1 -and @($sessions | Where-Object { $_.current }).Count -eq 1) 'sesiones: lista con la actual marcada'
$other = $sessions | Where-Object { -not $_.current } | Select-Object -First 1
if ($other) {
    $null = Api DELETE "/me/sessions/$($other.id)" $jar2
    Check ((Api GET '/me' $jar).Code -eq '401') 'revocar la otra sesión -> su /me da 401'
} else { Check ($false) 'había otra sesión para revocar' }
$null = Api POST '/login' $null ([ordered]@{username='gina';password='incorrecta'})

# --- Actividad y uso por tipo ---
$share = J (Api POST "/files/$($img.id)/shares" $jar2 ([ordered]@{}))
$null = Api DELETE "/files/$($txt.id)" $jar2
$act = J (Api GET '/activity?limit=100' $jar2)
$actions = @($act | ForEach-Object { $_.action })
Check (($actions -contains 'upload') -and ($actions -contains 'login_failed') -and ($actions -contains 'share_create') -and ($actions -contains 'trash')) "actividad registra upload/login_failed/share_create/trash: $($actions -join ',')"
$byType = J (Api GET '/usage/by-type' $jar2)
$cats = @($byType | ForEach-Object { $_.category })
Check (($cats -contains 'Imagen') -and ($cats -contains 'Documento')) "uso por tipo: $($cats -join ', ')"

Write-Host "`nRESULTADO: $pass PASS, $fail FAIL"
if ($fail -gt 0) { exit 1 }
