<#
  Parte 2 — galería: álbumes, aislamiento, enlaces y EXIF.
  Requiere una instancia limpia con config-test.toml.
#>
$ErrorActionPreference = 'Stop'
$base = if ($env:MIDRIVE_TEST_BASE) { "$env:MIDRIVE_TEST_BASE/api" } else { 'http://127.0.0.1:18080/api' }
$tmp = Join-Path $env:TEMP 'midrive-fase10'
New-Item -ItemType Directory -Force $tmp | Out-Null
Remove-Item "$tmp\*.jar", "$tmp\body.json", "$tmp\headers.txt", "$tmp\*.jpg" -ErrorAction SilentlyContinue
$aliceJar = "$tmp\alice.jar"; $bobJar = "$tmp\bob.jar"
$pass = 0; $fail = 0; $skip = 0
function Check($condition, $label) {
    if ($condition) { $script:pass++; Write-Host "PASS: $label" }
    else { $script:fail++; Write-Host "FAIL: $label" }
}
function Skip($label) { $script:skip++; Write-Host "SKIP: $label" }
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

# Genera un JPEG válido y antepone un APP1 EXIF DateTimeOriginal.
Add-Type -AssemblyName System.Drawing
function New-ExifJpeg($path, $date) {
    $bitmap = New-Object Drawing.Bitmap 4, 4
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    $graphics.Clear([Drawing.Color]::SteelBlue)
    $graphics.Dispose()
    $bitmap.Save($path, [Drawing.Imaging.ImageFormat]::Jpeg)
    $bitmap.Dispose()
    $source = [IO.File]::ReadAllBytes($path)
    $dateBytes = [Text.Encoding]::ASCII.GetBytes("$date`0")
    [byte[]]$payload = @(
        0x45,0x78,0x69,0x66,0x00,0x00, # Exif\0\0
        0x49,0x49,0x2A,0x00,0x08,0x00,0x00,0x00,
        0x01,0x00, # one IFD entry
        0x32,0x01,0x02,0x00,0x14,0x00,0x00,0x00, # DateTime ASCII[20]
        0x1A,0x00,0x00,0x00, # value offset
        0x00,0x00,0x00,0x00 # next IFD
    ) + $dateBytes
    $length = $payload.Length + 2
    $segment = [byte[]](@(0xFF,0xE1,[byte]($length -shr 8),[byte]$length) + $payload)
    $stream = New-Object IO.MemoryStream
    $stream.Write($source, 0, 2)
    $stream.Write($segment, 0, $segment.Length)
    $stream.Write($source, 2, $source.Length - 2)
    [IO.File]::WriteAllBytes($path, $stream.ToArray())
    $stream.Dispose()
}

$alice = J (Api POST '/register' $aliceJar ([ordered]@{ username = 'photo-alice'; password = 'photo-alice-123' }))
Check ($alice.username -eq 'photo-alice') 'registro de propietaria'
New-ExifJpeg "$tmp\older.jpg" '2024:01:02 03:04:05'
New-ExifJpeg "$tmp\newer.jpg" '2025:12:31 23:59:59'
$older = J (Api POST '/files' $aliceJar $null @('-F', "file=@$tmp\older.jpg;type=image/jpeg"))
$newer = J (Api POST '/files' $aliceJar $null @('-F', "file=@$tmp\newer.jpg;type=image/jpeg"))
Check ($older.mime -eq 'image/jpeg' -and $newer.mime -eq 'image/jpeg') 'subida de dos JPEG con EXIF'
$photos = J (Api GET '/photos' $aliceJar)
Check (@($photos).Count -eq 2) 'listado de fotos devuelve ambos JPEG'
Check ($photos[0].name -eq 'newer.jpg' -and $photos[0].captured_at -match '^2025-12-31') 'ordenación descendente por DateTimeOriginal EXIF'
Check ($photos[1].month -eq '2024-01') 'mes derivado del EXIF'

$album = J (Api POST '/albums' $aliceJar ([ordered]@{ name = 'Viajes EXIF' }))
Check ($album.name -eq 'Viajes EXIF' -and $album.count -eq 0) 'crear álbum vacío'
$add = J (Api POST "/albums/$($album.id)/photos" $aliceJar ([ordered]@{ file_ids = @($older.id, $newer.id) }))
Check ($add.added -eq 2) 'añadir dos fotos al álbum'
$albumPhotos = J (Api GET "/albums/$($album.id)/photos" $aliceJar)
Check (@($albumPhotos).Count -eq 2) 'álbum lista sus dos fotos'
$remove = Api DELETE "/albums/$($album.id)/photos/$($older.id)" $aliceJar $null
Check ($remove.Code -eq '204') 'quitar una foto del álbum'
$albumPhotos = J (Api GET "/albums/$($album.id)/photos" $aliceJar)
Check (@($albumPhotos).Count -eq 1 -and $albumPhotos[0].id -eq $newer.id) 'álbum conserva solo la foto restante'
Check ((Api GET "/files/$($older.id)" $aliceJar).Code -eq '405' -or (Api GET "/files/$($older.id)/download" $aliceJar).Code -eq '200') 'quitar del álbum no borra el archivo'
$bob = J (Api POST '/register' $bobJar ([ordered]@{ username = 'photo-bob'; password = 'photo-bob-123' }))
Check ($bob.username -eq 'photo-bob') 'registro de segundo usuario'
Check ((Api GET '/albums' $bobJar).Body.Trim() -eq '[]') 'otro usuario no ve mi álbum en su listado'
Check ((Api GET "/albums/$($album.id)/photos" $bobJar).Code -eq '404') 'otro usuario no puede leer mis fotos del álbum'
Check ((Api GET '/photos' $bobJar).Body.Trim() -eq '[]') 'otro usuario no ve mis fotos en la galería'
Check ((Api DELETE "/albums/$($album.id)/photos/$($newer.id)" $bobJar $null).Code -eq '404') 'otro usuario no puede quitar mis fotos'

$albumDelete = Api DELETE "/albums/$($album.id)" $aliceJar $null
Check ($albumDelete.Code -eq '204') 'borrar álbum'
Check ((Api GET "/files/$($newer.id)/download" $aliceJar).Code -eq '200') 'borrar álbum no borra sus archivos'

# Álbum protegido: metadata y fotos no revelan nombre/conteo antes del desbloqueo.
$protectedAlbum = J (Api POST '/albums' $aliceJar ([ordered]@{ name = 'Privado Secreto' }))
$null = Api POST "/albums/$($protectedAlbum.id)/photos" $aliceJar ([ordered]@{ file_ids = @($newer.id) })
$protected = J (Api POST "/albums/$($protectedAlbum.id)/shares" $aliceJar ([ordered]@{ password = 'album-correct-123' }))
$metaBefore = J (Api GET "/public/albums/$($protected.token)" $null)
Check ($metaBefore.requires_password -eq $true -and [string]::IsNullOrEmpty($metaBefore.name) -and $null -eq $metaBefore.count) 'enlace protegido no revela nombre ni conteo'
Check ((Api GET "/public/albums/$($protected.token)/photos" $null).Code -eq '401') 'fotos protegidas no se leen antes de desbloquear'
1..4 | ForEach-Object { Check ((Api POST "/public/albums/$($protected.token)/unlock" $null ([ordered]@{ password = 'incorrecta-123' })).Code -eq '401') "contraseña incorrecta $_ -> 401" }
$locked = Api POST "/public/albums/$($protected.token)/unlock" $null ([ordered]@{ password = 'incorrecta-123' })
Check ($locked.Code -eq '429') 'quinto intento incorrecto bloquea el enlace'
Check ((Api POST "/public/albums/$($protected.token)/unlock" $null ([ordered]@{ password = 'album-correct-123' })).Code -eq '429') 'contraseña correcta no evita el bloqueo'

$correctAlbum = J (Api POST '/albums' $aliceJar ([ordered]@{ name = 'Compartido' }))
$null = Api POST "/albums/$($correctAlbum.id)/photos" $aliceJar ([ordered]@{ file_ids = @($newer.id) })
$correct = J (Api POST "/albums/$($correctAlbum.id)/shares" $aliceJar ([ordered]@{ password = 'album-correct-456' }))
$correctJar = "$tmp\correct.jar"
Check ((Api POST "/public/albums/$($correct.token)/unlock" $correctJar ([ordered]@{ password = 'album-correct-456' })).Code -eq '204') 'contraseña correcta desbloquea el álbum'
$metaAfter = J (Api GET "/public/albums/$($correct.token)" $correctJar)
Check ($metaAfter.name -eq 'Compartido' -and $metaAfter.requires_password -eq $false) 'metadata aparece después de desbloquear'
Check ((Api GET "/public/albums/$($correct.token)/photos" $correctJar).Code -eq '200') 'fotos aparecen después de desbloquear'

$revoked = J (Api POST "/albums/$($correctAlbum.id)/shares" $aliceJar ([ordered]@{}))
Check ((Api GET "/public/albums/$($revoked.token)" $null).Code -eq '200') 'enlace sin contraseña funciona antes de revocar'
Check ((Api DELETE "/albums/$($correctAlbum.id)/shares/$($revoked.id)" $aliceJar $null).Code -eq '204') 'revocar enlace de álbum'
Check ((Api GET "/public/albums/$($revoked.token)" $null).Code -eq '404') 'enlace revocado deja de resolver'

$expiring = J (Api POST "/albums/$($correctAlbum.id)/shares" $aliceJar ([ordered]@{ expires_in_days = 1 }))
Check ($null -ne $expiring.expires_at) 'enlace de álbum guarda caducidad'
Check ((Api POST "/albums/$($correctAlbum.id)/shares" $aliceJar ([ordered]@{ expires_in_days = 0 })).Code -eq '400') 'caducidad inválida se rechaza'
$python = Get-Command python -ErrorAction SilentlyContinue
if ($python -and $env:MIDRIVE_DATA_DIR) {
    $db = Join-Path $env:MIDRIVE_DATA_DIR 'metadata.db'
    $py = "$tmp\expire.py"
    Set-Content $py "import sqlite3, sys`nconn=sqlite3.connect(sys.argv[1])`nconn.execute('UPDATE album_shares SET expires_at=? WHERE id=?', ('2000-01-01T00:00:00Z', sys.argv[2]))`nconn.commit()"
    & python $py $db $expiring.id
    Check ((Api GET "/public/albums/$($expiring.token)" $null).Code -eq '404') 'enlace caducado deja de resolver'
} else {
    Skip 'caducidad efectiva (requiere Python para adelantar el reloj de SQLite)'
}

Write-Host "`nRESULTADO: $pass PASS, $fail FAIL, $skip SKIP"
if ($fail -gt 0) { exit 1 }
