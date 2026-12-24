<# Parte 5: animaciones premium — ajuste persistente, pausa y galería. #>
$ErrorActionPreference = 'Stop'
$base = if ($env:MIDRIVE_TEST_BASE) { $env:MIDRIVE_TEST_BASE } else { 'http://127.0.0.1:18080' }
$tmp = Join-Path $env:TEMP 'midrive-fase16'
New-Item -ItemType Directory -Force $tmp | Out-Null
$pass = 0; $fail = 0
function Check($ok, $label) { if ($ok) { $script:pass++; "PASS: $label" } else { $script:fail++; "FAIL: $label" } }

$health = curl.exe -s "$base/api/health"
Check ($health -match '"status":"ok"') 'servidor responde para la Parte 5'
$html = (curl.exe -s "$base/") -join "`n"
$asset = [regex]::Match($html, 'src="(/assets/[^"]+\.js)"').Groups[1].Value
$cssAsset = [regex]::Match($html, 'href="(/assets/[^"]+\.css)"').Groups[1].Value
curl.exe -s "$base$asset" -o "$tmp\bundle.js"
curl.exe -s "$base$cssAsset" -o "$tmp\styles.css"
$bundle = Get-Content "$tmp\bundle.js" -Raw
$css = Get-Content "$tmp\styles.css" -Raw
# SettingsView va en chunk perezoso: se busca también ahí.
$settingsAsset = [regex]::Match($bundle, 'SettingsView-[A-Za-z0-9_-]+\.js').Value
$settingsJs = ''
if ($settingsAsset) {
    curl.exe -s "$base/assets/$settingsAsset" -o "$tmp\settings.js"
    $settingsJs = Get-Content "$tmp\settings.js" -Raw
}
$allJs = $bundle + $settingsJs
Check ($allJs -match 'midrive\.animPref') 'ajuste de animaciones persistente'
Check ($allJs -match 'Animaciones') 'control de animaciones en Ajustes'
Check ($settingsJs -match 'Completas' -and $settingsJs -match 'Reducidas' -and $settingsJs -match 'Desactivadas') 'opciones completas, reducidas y desactivadas'
Check ($css -match 'data-anim="?off') 'CSS desactiva animaciones por ajuste'
Check ($css -match 'data-anim="?reduced') 'CSS reduce animaciones por ajuste'
Check ($css -match 'data-tab-hidden' -and $css -match 'animation-play-state: ?paused') 'animaciones en pausa con la pestaña oculta'
Check ($bundle -match 'no-anim') 'la galería limita su animación de entrada'
Check ($css -match 'photo-card') 'entrada animada de fotos incluida en CSS'

Write-Host "`nRESULTADO: $pass PASS, $fail FAIL"
if ($fail -gt 0) { exit 1 }
