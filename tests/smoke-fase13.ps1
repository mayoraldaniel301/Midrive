<# Entrega B Parte 3: búsqueda avanzada, metadatos, movimiento y administración. #>
$ErrorActionPreference = 'Stop'
$base = if ($env:MIDRIVE_TEST_BASE) { "$env:MIDRIVE_TEST_BASE/api" } else { 'http://127.0.0.1:18080/api' }
$tmp = Join-Path $env:TEMP 'midrive-fase13'
New-Item -ItemType Directory -Force $tmp | Out-Null
Remove-Item "$tmp\*.jar", "$tmp\*.json", "$tmp\*.md", "$tmp\*.txt" -ErrorAction SilentlyContinue
$a = "$tmp\admin.jar"; $b = "$tmp\user.jar"; $pass = 0; $fail = 0
function Check($ok, $label) { if ($ok) { $script:pass++; "PASS: $label" } else { $script:fail++; "FAIL: $label" } }
function Api($method, $path, $jar, $body, $extra=@()) {
  $args=@('-s','-w',"`n%{http_code}"); if($jar){$args+=@('-b',$jar,'-c',$jar)}
  if($method -ne 'GET'){$args+=@('-X',$method)}
  if($body){$f="$tmp\body.json";($body|ConvertTo-Json -Compress)|Set-Content -NoNewline $f;$args+=@('-H','Content-Type: application/json','-d',"@$f")}
  $args += $extra; $args += "$base$path"; $x=(& curl.exe @args)-split "`n"
  @{ Code=$x[-1].Trim(); Body=($x[0..($x.Count-2)] -join "`n") }
}
function J($r){if($r.Body){$r.Body|ConvertFrom-Json}}
function Upload($jar,$file,$name=''){ $arg="file=@$file";if($name){$arg+=";filename=$name"};J(Api POST '/files' $jar $null @('-F',$arg)) }

$admin=J(Api POST '/register' $a @{username='b-admin';password='b-admin-123'})
$bob=J(Api POST '/register' $b @{username='b-normal';password='b-normal-123'})
Check ($admin.username -eq 'b-admin' -and $bob.username -eq 'b-normal') 'registro admin y usuario normal'
Check ((Api GET '/admin/users' $a $null).Code -eq '200') 'el primer usuario puede administrar cuentas'
Check ((Api GET '/admin/users' $b $null).Code -eq '403') 'un usuario normal no accede a administración'
[IO.File]::WriteAllText("$tmp\report.md", "# Informe`ncontenido secreto alpha")
$file=J(Api POST '/files' $a $null @('-F',"file=@$tmp\report.md;type=text/markdown"))
$folder=J(Api POST '/folders' $a @{name='Destino';parent_id=$null})
Check ($file.id -and $folder.id) 'archivo y carpeta para Entrega B'
$meta=J(Api PUT "/files/$($file.id)/metadata" $a @{color_tag='blue';note='revisar alpha'})
Check ($meta.color_tag -eq 'blue' -and $meta.note -eq 'revisar alpha') 'etiqueta de color y nota'
$date=(Get-Date).ToUniversalTime().AddDays(-1).ToString('yyyy-MM-ddTHH:mm:ssZ')
$search=J(Api GET "/search?name=report&type=text%2Fmarkdown&content=alpha&min_size=1&max_size=10000&from=$date" $a $null)
Check (@($search).Count -eq 1 -and $search[0].id -eq $file.id) 'búsqueda avanzada combina nombre, tipo, fecha, tamaño y contenido'
Check ((Api POST "/files/$($file.id)/move" $a @{parent_id=$folder.id}).Code -eq '200') 'mover archivo entre carpetas'
$listed=J(Api GET "/files?parent_id=$($folder.id)" $a $null)
Check (@($listed).Count -eq 1 -and $listed[0].id -eq $file.id) 'el archivo aparece en la carpeta destino'
$bobSearch=J(Api GET "/search?q=alpha" $b $null)
Check ((Api GET "/search?q=alpha" $b $null).Code -eq '200' -and ($null -eq $bobSearch -or @($bobSearch).Count -eq 0)) 'la búsqueda está aislada entre usuarios'
Check ((Api PUT "/files/$($file.id)/metadata" $b @{color_tag='red';note='intruso'}).Code -eq '404') 'otro usuario no puede cambiar etiquetas ni notas'
Check ((Api POST "/files/$($file.id)/move" $b @{parent_id=$null}).Code -eq '404') 'otro usuario no puede mover el archivo'
$set=Api PUT "/admin/users/$($bob.id)/quota" $a @{quota_bytes=1}
Check ($set.Code -eq '204') 'el administrador asigna una cuota individual'
$bobUsage=J(Api GET '/usage' $b $null)
Check ($bobUsage.quota_bytes -eq 1) 'la cuota individual se refleja en uso'
[IO.File]::WriteAllText("$tmp\too-big.txt", 'contenido')
Check ((Api POST '/files' $b $null @('-F',"file=@$tmp\too-big.txt")).Code -eq '413') 'la cuota individual bloquea subidas'
Check ((Api PUT "/admin/users/$($bob.id)/quota" $b @{quota_bytes=999999}).Code -eq '403') 'un usuario normal no puede cambiar cuotas'
Write-Host "`nRESULTADO: $pass PASS, $fail FAIL"
if($fail -gt 0){exit 1}
