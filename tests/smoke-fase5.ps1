<#
  Prueba Fase 5 (Tailscale Serve): cabeceras de seguridad, configuración
  atada solo a loopback, public_url y la IP real del login tras el proxy.
  Requisitos: servidor con tests\config-test.toml
    $env:MIDRIVE_CONFIG = ".\tests\config-test.toml"; cargo run
  y haber ejecutado antes smoke-fase2.ps1 (crea alice/bob/carol).
#>
$ErrorActionPreference = 'Stop'
$base = if ($env:MIDRIVE_TEST_BASE) { $env:MIDRIVE_TEST_BASE } else { 'http://127.0.0.1:18080' }
$api  = "$base/api"
$tmp  = Join-Path $env:TEMP 'midrive-fase5'
New-Item -ItemType Directory -Force $tmp | Out-Null
Remove-Item "$tmp\*.jar", "$tmp\body.json", "$tmp\headers.txt" -ErrorAction SilentlyContinue
$frankJar = "$tmp\frank.jar"
$pass = 0; $fail = 0
function Check($cond, $label) {
    if ($cond) { $script:pass++; Write-Host "PASS: $label" }
    else       { $script:fail++; Write-Host "FAIL: $label" }
}
function HeadersOf($url) {
    $hdr = "$tmp\headers.txt"
    curl.exe -s -D $hdr -o NUL $url | Out-Null
    return (Get-Content $hdr -Raw)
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
function LoginXff($password, $xff) {
    $bf = "$tmp\body.json"
    ([ordered]@{ username = 'frank'; password = $password } | ConvertTo-Json -Compress) | Set-Content -NoNewline $bf
    $code = curl.exe -s -o NUL -w '%{http_code}' -H 'Content-Type: application/json' -H "X-Forwarded-For: $xff" --data-binary "@$bf" "$api/login"
    return $code.Trim()
}

# --- La configuración de producción NO expone el servidor a la LAN ---
$prodPath = if (Test-Path "$PSScriptRoot\..\config.example.toml") { "$PSScriptRoot\..\config.example.toml" } else { "$PSScriptRoot\..\config.toml" }
$prod = Get-Content $prodPath -Raw
Check ($prod -match 'bind_addr\s*=\s*"127\.0\.0\.1"') 'config de ejemplo: bind SOLO en 127.0.0.1 (nada de 0.0.0.0)'
Check ($prod -match 'cookie_secure\s*=\s*true') 'config de ejemplo: cookie_secure = true (HTTPS vía Tailscale)'

# --- Cabeceras de seguridad en API y en la web ---
$h = HeadersOf "$api/health"
Check ($h -match '(?im)^content-security-policy:.*default-src ''self''') 'CSP en /api/health: default-src ''self'''
Check ($h -match '(?im)object-src ''none''') 'CSP: object-src ''none'''
Check ($h -match '(?im)frame-ancestors ''none''') 'CSP: frame-ancestors ''none'''
Check ($h -match '(?im)^x-content-type-options:\s*nosniff') 'X-Content-Type-Options: nosniff'
Check ($h -match '(?im)^referrer-policy:\s*no-referrer') 'Referrer-Policy: no-referrer'
Check ($h -match '(?im)^permissions-policy:.*camera=\(self\)') 'Permissions-Policy: camera=(self), resto cerrado'
$hw = HeadersOf $base/
Check ($hw -match '(?im)^content-security-policy:') 'CSP también en la web (GET /)'

# --- public_url expuesto por /api/config (config de pruebas) ---
$cfg = J (Api GET '/config' $null)
Check ($cfg.public_url -eq 'https://midrive.example.ts.net') '/api/config expone public_url de la config'

# --- CSRF: Origin ajeno en una petición que cambia datos -> 403 ---
[IO.File]::WriteAllText("$tmp\csrf.json", '{"username":"alice","password":"mala-clave-123"}')
$codeEvil = curl.exe -s -o NUL -w '%{http_code}' -H 'Content-Type: application/json' -H 'Origin: http://evil.example' --data-binary "@$tmp\csrf.json" "$api/login"
Check ($codeEvil -eq '403') 'CSRF: POST con Origin ajeno -> 403'
$codeOk = curl.exe -s -o NUL -w '%{http_code}' -H 'Content-Type: application/json' -H "Origin: $base" --data-binary "@$tmp\csrf.json" "$api/login"
Check ($codeOk -eq '401') 'CSRF: POST con Origin propio -> pasa (401 por credenciales)'

# --- IP real tras el proxy: manda la ÚLTIMA entrada de X-Forwarded-For ---
$reg = Api POST '/register' $frankJar ([ordered]@{ username = 'frank'; password = 'frank-pass-123' })
Check ($reg.Code -eq '201') 'registro de frank (usuario de la prueba XFF)'
$null = Api POST '/logout' $frankJar
$codes = @()
1..4 | ForEach-Object { $codes += LoginXff 'mal-mal-mal' '9.9.9.9, 100.64.9.9' }
$codes += LoginXff 'mal-mal-mal' '9.9.9.9, 100.64.9.9'
Check (($codes -join ',') -eq '401,401,401,401,429') "lockout tras 5 fallos (XFF 9.9.9.9,100.64.9.9): $($codes -join ',')"
Check ((LoginXff 'frank-pass-123' '8.8.8.8, 100.64.9.9') -eq '429') 'misma ÚLTIMA IP con otro primer salto falsificado -> sigue bloqueado (429)'
Check ((LoginXff 'frank-pass-123' '9.9.9.9, 100.64.9.10') -eq '200') 'última IP distinta -> no bloqueado (200): manda la última, no la primera'

Write-Host "`nRESULTADO: $pass PASS, $fail FAIL"
if ($fail -gt 0) { exit 1 }
