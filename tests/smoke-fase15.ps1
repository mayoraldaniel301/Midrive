<# Parte 4 (cierre): vacíos, shimmer, sheets, iconos, estaciones y Arc. #>
$ErrorActionPreference = 'Stop'
$base = if ($env:MIDRIVE_TEST_BASE) { $env:MIDRIVE_TEST_BASE } else { 'http://127.0.0.1:18080' }
$tmp = Join-Path $env:TEMP 'midrive-fase15'
New-Item -ItemType Directory -Force $tmp | Out-Null
$pass = 0; $fail = 0
function Check($ok, $label) { if ($ok) { $script:pass++; "PASS: $label" } else { $script:fail++; "FAIL: $label" } }

$health = curl.exe -s "$base/api/health"
Check ($health -match '"status":"ok"') 'servidor responde para el cierre de la Parte 4'
$html = (curl.exe -s "$base/") -join "`n"
$asset = [regex]::Match($html, 'src="(/assets/[^"]+\.js)"').Groups[1].Value
$cssAsset = [regex]::Match($html, 'href="(/assets/[^"]+\.css)"').Groups[1].Value
curl.exe -s "$base$asset" -o "$tmp\bundle.js"
curl.exe -s "$base$cssAsset" -o "$tmp\styles.css"
$bundle = Get-Content "$tmp\bundle.js" -Raw
$css = Get-Content "$tmp\styles.css" -Raw
Check ($bundle -match 'Archivo comprimido') 'icono por tipo: comprimidos'
Check ($bundle -match 'Hoja de cálculo') 'icono por tipo: hojas de cálculo'
Check ($bundle -match 'daily-empty-state') 'estados vacíos ilustrados en Inicio'
Check ($bundle -match 'Aún no hay fotos') 'estado vacío ilustrado en Fotos'
Check ($bundle -match 'Más opciones') 'bottom sheet de Arc en móvil'
Check ($css -match 'shimmer') 'skeletons con shimmer'
Check ($css -match 'daily-empty-state') 'estilos de vacío ilustrado incluidos'
foreach ($season in 'navidad', 'invierno', 'primavera', 'verano', 'otono') {
    Check ($css -match "data-season=`"?$season") "estación claro/oscuro revisada: $season"
}
Check (([regex]::Matches($css, 'data-theme="?dark')).Count -ge 5) 'variantes oscuras de las 5 estaciones'

Write-Host "`nRESULTADO: $pass PASS, $fail FAIL"
if ($fail -gt 0) { exit 1 }
