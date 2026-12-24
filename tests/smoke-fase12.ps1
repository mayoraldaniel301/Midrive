<#
  Entrega A Parte 3 — editor seguro, versiones, cuota y accesos de teclado.
  Requiere una instancia limpia con config-test.toml.
#>
$ErrorActionPreference = 'Stop'
$base = if ($env:MIDRIVE_TEST_BASE) { "$env:MIDRIVE_TEST_BASE/api" } else { 'http://127.0.0.1:18080/api' }
$root = if ($env:MIDRIVE_TEST_BASE) { $env:MIDRIVE_TEST_BASE } else { 'http://127.0.0.1:18080' }
$tmp = Join-Path $env:TEMP 'midrive-fase12'
New-Item -ItemType Directory -Force $tmp | Out-Null
Remove-Item "$tmp\*.jar", "$tmp\body.json", "$tmp\*.txt", "$tmp\bundle.js" -ErrorAction SilentlyContinue
$aliceJar = "$tmp\alice.jar"; $bobJar = "$tmp\bob.jar"
$pass = 0; $fail = 0
function Check($condition, $label) {
    if ($condition) { $script:pass++; Write-Host "PASS: $label" }
    else { $script:fail++; Write-Host "FAIL: $label" }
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
    $args += "$base$path"
    $lines = (& curl.exe @args) -split "`n"
    return @{ Code = $lines[-1].Trim(); Body = ($lines[0..($lines.Count - 2)] -join "`n") }
}
function J($response) { if ($response.Body) { $response.Body | ConvertFrom-Json } else { $null } }
function TextOf($path, $jar) {
    curl.exe -s -b $jar -o "$tmp\download.txt" "$base$path"
    return (Get-Content "$tmp\download.txt" -Raw)
}

$alice = J (Api POST '/register' $aliceJar ([ordered]@{ username = 'editor-alice'; password = 'editor-alice-123' }))
Check ($alice.username -eq 'editor-alice') 'registro del usuario editor'
[IO.File]::WriteAllText("$tmp\note.md", "# Uno`nContenido inicial")
$file = J (Api POST '/files' $aliceJar $null @('-F', "file=@$tmp\note.md;type=text/markdown"))
Check ($file.name -eq 'note.md' -and $file.mime -eq 'text/markdown') 'subida de Markdown editable'
Check ((Api GET "/files/$($file.id)/versions" $aliceJar).Body.Trim() -eq '[]') 'archivo nuevo empieza sin versiones'

$saved = J (Api PUT "/files/$($file.id)/content" $aliceJar ([ordered]@{ content = "# Dos`n<script>alert(1)</script>" }))
Check ($saved.size -gt 0 -and (TextOf "/files/$($file.id)/download?inline=1" $aliceJar) -match '# Dos') 'guardado seguro actualiza el contenido'
$versions = J (Api GET "/files/$($file.id)/versions" $aliceJar)
Check (@($versions).Count -eq 1) 'el primer guardado crea una versión'
Check ((TextOf "/files/$($file.id)/download?inline=1" $aliceJar) -match '<script>alert\(1\)</script>') 'el texto se conserva como texto, no se ejecuta en el servidor'

1..6 | ForEach-Object {
    $null = Api PUT "/files/$($file.id)/content" $aliceJar ([ordered]@{ content = "versión $_`n# título" })
}
$versions = J (Api GET "/files/$($file.id)/versions" $aliceJar)
Check (@($versions).Count -eq 5) 'se conservan como máximo 5 versiones'
$restoreId = $versions[0].id
Check ((Api POST "/files/$($file.id)/versions/$restoreId/restore" $aliceJar $null).Code -eq '200') 'restaurar una versión desde el menú'
Check ((TextOf "/files/$($file.id)/download?inline=1" $aliceJar) -match 'versión 5') 'la restauración recupera el contenido versionado'
$usage = J (Api GET '/usage' $aliceJar)
Check ($usage.versions_bytes -gt 0 -and $usage.used_bytes -ge ($usage.live_bytes + $usage.versions_bytes)) 'las versiones cuentan en la cuota'

$bob = J (Api POST '/register' $bobJar ([ordered]@{ username = 'editor-bob'; password = 'editor-bob-123' }))
Check ($bob.username -eq 'editor-bob') 'registro de segundo usuario'
Check ((Api GET "/files/$($file.id)/versions" $bobJar).Code -eq '404') 'otro usuario no puede listar versiones'
Check ((Api PUT "/files/$($file.id)/content" $bobJar ([ordered]@{ content = 'intruso' })).Code -eq '404') 'otro usuario no puede editar el archivo'
Check ((Api POST "/files/$($file.id)/versions/$restoreId/restore" $bobJar $null).Code -eq '404') 'otro usuario no puede restaurar versiones'

$big = J (Api POST '/files' $aliceJar $null @('-F', "file=@$tmp\note.md;filename=quota.txt;type=text/plain"))
$fiveMb = 'x' * (5 * 1024 * 1024)
Check ((Api PUT "/files/$($big.id)/content" $aliceJar ([ordered]@{ content = $fiveMb })).Code -eq '200') 'el editor respeta el límite máximo de 5 MiB'
Check ((Api PUT "/files/$($big.id)/content" $aliceJar ([ordered]@{ content = $fiveMb })).Code -eq '200') 'la segunda versión entra dentro de la cuota'
Check ((Api PUT "/files/$($big.id)/content" $aliceJar ([ordered]@{ content = $fiveMb })).Code -eq '200') 'la tercera versión todavía cabe en la cuota'
Check ((Api PUT "/files/$($big.id)/content" $aliceJar ([ordered]@{ content = $fiveMb })).Code -eq '413') 'una versión adicional que excede la cuota se rechaza'

$html = curl.exe -s "$root/"
$asset = [regex]::Match(($html -join "`n"), 'src="(/assets/[^"]+\.js)"').Groups[1].Value
curl.exe -s "$root$asset" -o "$tmp\bundle.js"
$bundle = Get-Content "$tmp\bundle.js" -Raw
Check ($bundle -match 'Paleta de comandos') 'Ctrl+K está incluido en la interfaz'
Check ($bundle -match 'Atajos de teclado') 'la ayuda de atajos está incluida'
Check ($bundle -match 'Editar texto / Markdown' -and $bundle -match 'Versiones anteriores') 'editor y versiones están incluidos en la interfaz'

Write-Host "`nRESULTADO: $pass PASS, $fail FAIL"
if ($fail -gt 0) { exit 1 }
