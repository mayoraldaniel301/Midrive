<#
  Parte 3 — resumen de uso diario.
  Requiere una instancia limpia con config-test.toml.
#>
$ErrorActionPreference = 'Stop'
$base = if ($env:MIDRIVE_TEST_BASE) { "$env:MIDRIVE_TEST_BASE/api" } else { 'http://127.0.0.1:18080/api' }
$tmp = Join-Path $env:TEMP 'midrive-fase11'
New-Item -ItemType Directory -Force $tmp | Out-Null
Remove-Item "$tmp\*.jar", "$tmp\body.json", "$tmp\same-a.txt", "$tmp\same-b.txt" -ErrorAction SilentlyContinue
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

$alice = J (Api POST '/register' $aliceJar ([ordered]@{ username = 'daily-alice'; password = 'daily-alice-123' }))
Check ($alice.username -eq 'daily-alice') 'registro para el resumen diario'
[IO.File]::WriteAllText("$tmp\same-a.txt", 'contenido diario repetido')
[IO.File]::WriteAllText("$tmp\same-b.txt", 'contenido diario repetido')
$first = J (Api POST '/files' $aliceJar $null @('-F', "file=@$tmp\same-a.txt"))
$second = J (Api POST '/files' $aliceJar $null @('-F', "file=@$tmp\same-b.txt"))
Check ($first.id -and $second.id) 'subida de dos archivos para recientes'
Check ((Api POST "/files/$($first.id)/favorite" $aliceJar $null).Code -eq '200') 'marcar favorito desde el flujo diario'
$dailyResponse = Api GET '/daily' $aliceJar
$daily = J $dailyResponse
Check ($dailyResponse.Code -eq '200' -and $null -ne $daily.recent -and $null -ne $daily.favorites -and $null -ne $daily.duplicates) 'GET /daily devuelve las tres secciones'
Check (@($daily.recent).Count -ge 2) 'el resumen incluye archivos recientes'
Check (@($daily.favorites).Count -eq 1 -and $daily.favorites[0].id -eq $first.id) 'el resumen incluye mis favoritos'
Check (@($daily.duplicates).Count -eq 1 -and $daily.duplicates[0].count -eq 2) 'el resumen detecta duplicados'
Check ((Api GET '/daily' $null).Code -eq '401') 'el resumen diario exige sesión'
$bob = J (Api POST '/register' $bobJar ([ordered]@{ username = 'daily-bob'; password = 'daily-bob-123' }))
$bobDaily = J (Api GET '/daily' $bobJar)
Check ($bob.username -eq 'daily-bob' -and @($bobDaily.recent).Count -eq 0 -and @($bobDaily.favorites).Count -eq 0 -and @($bobDaily.duplicates).Count -eq 0) 'el resumen diario está aislado por usuario'

Write-Host "`nRESULTADO: $pass PASS, $fail FAIL"
if ($fail -gt 0) { exit 1 }
