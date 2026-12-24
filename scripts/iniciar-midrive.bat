@echo off
REM MiDrive - arranque con doble clic (no necesita Rust ni Node).
REM El navegador se abre SOLO cuando el servidor ya responde en /api/health.
cd /d "%~dp0"

if not exist midrive.exe (
  echo ERROR: no se encuentra midrive.exe en esta carpeta.
  echo Ejecuta este archivo desde la carpeta entrega, junto a midrive.exe.
  pause
  exit /b 1
)

echo Arrancando MiDrive en http://127.0.0.1:18080 ...
start "MiDrive navegador" /min powershell -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -Command "$ok=$false; for($i=0;$i -lt 30;$i++){ try { $r=Invoke-WebRequest -UseBasicParsing -TimeoutSec 2 http://127.0.0.1:18080/api/health; if($r.StatusCode -eq 200){ $ok=$true; break } } catch { }; Start-Sleep -Seconds 1 }; if($ok){ Start-Process 'http://127.0.0.1:18080' }"

midrive.exe
set "CODIGO=%ERRORLEVEL%"

echo.
echo ============================================================
echo  El servidor MiDrive se ha cerrado con codigo %CODIGO%.
if not "%CODIGO%"=="0" (
  echo  Revisa el mensaje de error de arriba ^(por ejemplo, puerto 18080
  echo  ocupado por otro programa^). Detalle en el README, seccion
  echo  "Resolucion de problemas".
)
echo  Esta ventana NO se cierra sola: pulsa una tecla para salir.
echo ============================================================
pause
exit /b %CODIGO%
