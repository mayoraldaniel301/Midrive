<# Parte 4: diseño premium — onboarding, modo compacto y accesibilidad. #>
$ErrorActionPreference = 'Stop'
$base = if ($env:MIDRIVE_TEST_BASE) { $env:MIDRIVE_TEST_BASE } else { 'http://127.0.0.1:18080' }
$tmp = Join-Path $env:TEMP 'midrive-fase14'
New-Item -ItemType Directory -Force $tmp | Out-Null
$pass = 0; $fail = 0
function Check($ok, $label) { if ($ok) { $script:pass++; "PASS: $label" } else { $script:fail++; "FAIL: $label" } }

$health = curl.exe -s "$base/api/health"
Check ($health -match '"status":"ok"') 'servidor responde para la Parte 4'
$html = (curl.exe -s "$base/") -join "`n"
$asset = [regex]::Match($html, 'src="(/assets/[^"]+\.js)"').Groups[1].Value
$cssAsset = [regex]::Match($html, 'href="(/assets/[^"]+\.css)"').Groups[1].Value
curl.exe -s "$base$asset" -o "$tmp\bundle.js"
curl.exe -s "$base$cssAsset" -o "$tmp\styles.css"
$bundle = Get-Content "$tmp\bundle.js" -Raw
$css = Get-Content "$tmp\styles.css" -Raw
Check ($bundle -match 'Bienvenido a MiDrive') 'onboarding de bienvenida incluido'
Check ($bundle -match 'midrive\.onboarding\.v1\.') 'onboarding persistente por usuario'
Check ($bundle -match 'Mostrar bienvenida') 'la bienvenida puede reabrirse desde la paleta'
Check ($bundle -match 'Modo compacto') 'botón de modo compacto incluido'
Check ($bundle -match 'midrive\.density') 'modo compacto persistente en localStorage'
Check ($bundle -match 'Saltar al contenido') 'enlace de salto accesible incluido'
Check ($css -match 'data-density="?compact') 'CSS aplica la densidad compacta'
Check ($css -match 'skip-link') 'estilos del enlace de salto incluidos'
Check ($css -match 'prefers-reduced-motion') 'respeto a movimiento reducido incluido'
Check ($css -match 'background-clip: ?text') 'pulido premium de marca incluido'

Write-Host "`nRESULTADO: $pass PASS, $fail FAIL"
if ($fail -gt 0) { exit 1 }
