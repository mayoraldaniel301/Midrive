$ErrorActionPreference = 'Stop'
$base = if ($env:MIDRIVE_TEST_BASE) { $env:MIDRIVE_TEST_BASE } else { 'http://127.0.0.1:18080' }
$tmp = Join-Path $env:TEMP 'midrive-fase9'
New-Item -ItemType Directory -Force $tmp | Out-Null
$htmlFile = Join-Path $tmp 'index.html'
$headers = Join-Path $tmp 'headers.txt'
$pass = 0
$fail = 0
function Check($condition, $label) {
    if ($condition) { $script:pass++; Write-Host "PASS: $label" }
    else { $script:fail++; Write-Host "FAIL: $label" }
}

curl.exe -s "$base/" -o $htmlFile
$html = Get-Content $htmlFile -Raw
$asset = [regex]::Match($html, 'src="(/assets/[^"]+\.js)"').Groups[1].Value
Check ($asset.Length -gt 0) 'HTML incluye un bundle fingerprinted'

foreach ($encoding in @('br', 'gzip')) {
    curl.exe -s -D $headers -o NUL -H "Accept-Encoding: $encoding" "$base$asset"
    $headerText = Get-Content $headers -Raw
    Check ($headerText -match "(?im)^Content-Encoding:\s*$encoding\s*$") "bundle comprimido con $encoding"
}

curl.exe -s -D $headers -o NUL "$base$asset"
$headerText = Get-Content $headers -Raw
Check ($headerText -match '(?im)^Cache-Control:\s*public,\s*max-age=31536000,\s*immutable\s*$') 'asset hashed con caché immutable'

curl.exe -s -D $headers -o NUL -H 'Accept-Encoding: br, gzip' "$base/icons/pwa-192.png"
$headerText = Get-Content $headers -Raw
Check ($headerText -notmatch '(?im)^Content-Encoding:\s*(br|gzip)\s*$') 'imagen no se comprime'
Check ($headerText -match '(?im)^Cache-Control:\s*no-cache\s*$') 'recurso estable sin hash no usa caché larga'

$health = Invoke-RestMethod "$base/api/health"
Check ($health.uptime_seconds -ge 0 -and $health.disk_free_bytes -gt 0) 'health incluye tiempo encendido y disco'
Check ($null -eq $health.last_backup_at -or $health.last_backup_at -is [string]) 'health incluye estado de última copia'

Write-Host "`nRESULTADO: $pass PASS, $fail FAIL"
if ($fail -gt 0) { exit 1 }
