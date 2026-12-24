<# Parte 5 (cierre): tokens, transiciones, expansión, sheets, microinteracciones, login, estaciones y tema. #>
$ErrorActionPreference = 'Stop'
$base = if ($env:MIDRIVE_TEST_BASE) { $env:MIDRIVE_TEST_BASE } else { 'http://127.0.0.1:18080' }
$tmp = Join-Path $env:TEMP 'midrive-fase17'
New-Item -ItemType Directory -Force $tmp | Out-Null
$pass = 0; $fail = 0
function Check($ok, $label) { if ($ok) { $script:pass++; "PASS: $label" } else { $script:fail++; "FAIL: $label" } }

$health = curl.exe -s "$base/api/health"
Check ($health -match '"status":"ok"') 'servidor responde para el cierre de la Parte 5'
$html = (curl.exe -s "$base/") -join "`n"
$asset = [regex]::Match($html, 'src="(/assets/[^"]+\.js)"').Groups[1].Value
$cssAsset = [regex]::Match($html, 'href="(/assets/[^"]+\.css)"').Groups[1].Value
curl.exe -s "$base$asset" -o "$tmp\bundle.js"
curl.exe -s "$base$cssAsset" -o "$tmp\styles.css"
$bundle = Get-Content "$tmp\bundle.js" -Raw
$css = Get-Content "$tmp\styles.css" -Raw
Check ($css -match '--dur-fast' -and $css -match '--dur-med' -and $css -match '--ease-spring') 'tokens CSS de animación definidos'
Check ($css -match 'data-anim="?reduced"?\]?\{[^}]*--dur-med') 'los tokens respetan animaciones reducidas'
Check ($css -match '\.items\s*\{animation:fadeUp') 'transición entre pantallas y carpetas'
Check ($css -match 'thumbZoom' -and $css -match 'preview-box') 'la miniatura se expande a la vista previa'
Check ($bundle -match 'Más opciones') 'bottom sheet con arrastre en móvil'
Check ($css -match 'itemOut' -and $css -match '\.leaving') 'animación al borrar (salida)'
Check ($bundle -match '✓ Completado') 'progreso de subidas con check'
Check ($css -match 'loginIn' -and $css -match 'login-card') 'login animado'
Check ($css -match 'data-season="?verano"?\]\s*body' -and $css -match 'data-season="?navidad"?\]\s*body') 'fondos por estación'
Check ($css -match 'background-color var\(--dur-med\)') 'transición de tema'

Write-Host "`nRESULTADO: $pass PASS, $fail FAIL"
if ($fail -gt 0) { exit 1 }
