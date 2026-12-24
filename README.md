# MiDrive — tu Google Drive personal en tu PC

Servidor en **Rust** (axum + tokio) que guarda los archivos en tu SSD y los
metadatos en **SQLite**. Subidas y descargas por *streaming*: un archivo de
10 GB no se carga en RAM, se copia chunk a chunk al disco. La interfaz web es
**React + TypeScript + Vite** (`frontend/`), compilada a estáticos que el
propio servidor Rust sirve: en producción **no hace falta Node para ejecutar**.

> **Estado actual: Fase 1 de seguridad/fiabilidad completada** sobre las Fases 1–6.
> Rediseño premium completo (Inter local, temas, miniaturas, bottom-nav)
> y Fase 6: papelera con purga, cuota por usuario, enlaces para compartir
> y `backup.ps1`. El servidor sigue solo en `127.0.0.1:18080`; fuera de
> casa publica `tailscale serve` (HTTPS solo-tailnet, nunca Funnel).
> Verificado: compilación backend/frontend, `cargo test` (4 pruebas) y
> baterías smoke (395 comprobaciones en `tests\smoke-fase2`…`fase19`).
> Rendimiento móvil Lighthouse: 82 antes → 100 después.
> Lighthouse móvil: rendimiento 82, accesibilidad 98, buenas prácticas 96, SEO 100.
> Auditoría completa (Parte 1) y SSD/guardas (Parte 2) incluidas.
> Capturas antes/después del rediseño Arc en `screenshots\`
> (`antes-*` = diseño propio; sin prefijo = con Arc/Tailwind).

## Uso normal (producción, sin Node)

```powershell
cd midrive
.\start.ps1     # empieza el servidor (cargo run) y muestra el estado de Tailscale Serve
# o, a mano:
cargo run
```

Abre **http://127.0.0.1:18080** en el navegador: verás la pantalla de login
(el registro solo aparece si `allow_registration = true`). El servidor sirve
`frontend\dist` directamente. Si cambias el frontend, recompila (abajo).

## Dejar MiDrive siempre disponible

Ejecuta `.\setup-always-on.ps1` desde PowerShell. El asistente pide confirmación
antes de cada cambio: crear la tarea al iniciar sesión, evitar la suspensión
con corriente/batería y configurar Tailscale Serve. La tarea ejecuta
`start.ps1`, se inicia cuando Windows está disponible y se reintenta hasta tres
veces si el proceso termina. Revisa después:

```powershell
Get-ScheduledTask -TaskName MiDrive
tailscale serve status
```

La salida de Tailscale debe indicar `tailnet only`; no debe aparecer Funnel.
El estado de MiDrive (tiempo encendido, última copia y espacio libre) aparece
en **Ajustes**. El modo **Sin conexión** conserva únicamente lo que marques
explícitamente en el dispositivo y nunca cachea `/api`.

## Desarrollo con recarga en vivo

Dos terminales abiertas:

```powershell
# Terminal 1 — backend Rust en :18080 (desde la raíz del proyecto)
cd midrive
cargo run

# Terminal 2 — frontend Vite en :5173 (proxy /api -> 127.0.0.1:18080)
cd midrive\frontend
npm install   # solo la primera vez (o si cambia package.json)
npm run dev
```

Abre **http://localhost:5173**. Vite recarga al guardar cualquier `.tsx`/`.css`
y reenvía `/api/*` a Rust; la cookie de sesión funciona igual porque el
navegador solo habla con el puerto 5173.

Para dejar el frontend compilado (lo que sirve `cargo run` en :8080):

```powershell
cd midrive\frontend
npm run build   # genera frontend\dist (index.html + assets + sw.js de la PWA)
```

## Acceso desde fuera de casa con Tailscale Serve (Fase 5)

Idea clave: MiDrive **nunca** escucha en `0.0.0.0`. Escucha solo en
`127.0.0.1:18080` (tu propio PC) y **Tailscale Serve** actúa de proxy HTTPS
entrando únicamente desde dispositivos de *tu* tailnet. Nada se publica a
Internet: **no** uses `tailscale funnel` (eso sí sería público).

### Paso a paso (Windows)

1. **Instala Tailscale** desde <https://tailscale.com/download/windows> y
   inicia sesión (Google, Microsoft, GitHub, Apple o tu correo). Confirma
   en el icono de la bandeja que está *Connected*.
2. **Activa los certificados HTTPS** una sola vez: entra en
   <https://login.tailscale.com/admin/dns>, sección *HTTPS Certificates* →
   **Enable HTTPS**. (Sin esto, `serve` no puede darte el certificado
   `*.ts.net`.) MagicDNS normalmente ya viene activado.
3. **(Opcional) Nombre bonito:** en *Machines* renombra esta PC a `midrive`.
   Su dirección pasará a ser `midrive.<tu-tailnet>.ts.net`. (Si no renombras,
   usa el nombre que ya tenga; lo ves con `tailscale status`.)
4. **Configura MiDrive** en `config.toml`:

   ```toml
   bind_addr     = "127.0.0.1"    # déjalo así
   cookie_secure = true           # ya viene así
   public_url    = "https://midrive.<tu-tailnet>.ts.net"   # descomenta y pon la tuya
   ```

   y crea tu cuenta si no la tienes (con `allow_registration` en `true` solo
   mientras registras cuentas; luego `false` y reinicia).
5. **Arranca el servidor** (déjalo en marcha):

   ```powershell
   cd midrive
   .\start.ps1
   ```

6. **Publica con Serve** en otra PowerShell (si te pide permisos, ábrela
   como administrador):

   ```powershell
   tailscale serve --bg http://127.0.0.1:18080
   tailscale serve status
   ```

   La salida debe decir algo como
   `https://midrive.<tu-tailnet>.ts.net/ (tailnet only) -> http://127.0.0.1:18080`
   y **no** debe aparecer ninguna línea de *Funnel*. `--bg` deja la
   publicación guardada: sobrevive a reinicios y no necesitas repetirla.
7. **Desde el móvil:** instala la app de Tailscale, inicia sesión con la
   misma cuenta y activa la VPN. Abre `https://midrive.<tu-tailnet>.ts.net`,
   entra con tu usuario y **instala la PWA** (Android: *Instalar aplicación*;
   iPhone: Compartir → *Añadir a pantalla de inicio*). Funcionará con datos
   móviles, sin abrir puertos en tu router. Con la VPN de Tailscale apagada,
   la dirección no resolverá: es lo deseado.

**Cómo viaja el tráfico y por qué es seguro:** el móvil (tailnet) → HTTPS
con certificado `*.ts.net` → `tailscale serve` en esta PC → `http://127.0.0.1:18080`.
La cookie lleva `Secure` (solo HTTPS) + `HttpOnly` + `SameSite=Strict`, y el
limitador de login usa la IP real del cliente que añade el proxy
(`X-Forwarded-For`, solo se confía si quien conecta es el propio loopback y
se toma la *última* entrada, que es la que escribió Tailscale: las anteriores
las podría falsificar el cliente). Todas las respuestas llevan además
`Content-Security-Policy` estricta, `X-Content-Type-Options: nosniff`,
`Referrer-Policy: no-referrer` y `Permissions-Policy` (cámara solo propia).

**Si algo falla:** `tailscale serve status` (¿está publicado? ¿sin funnel?),
`tailscale status` (¿está arriba?), ¿corre `.\start.ps1`? Error de
certificado en el navegador = paso 2 sin activar. El comando
`tailscale serve reset` borra la publicación si quieres rehacerla.

### Arranque automático con Windows y que no se duerma

- **Programador de tareas:** `Win+R` → `taskschd.msc` → *Crear tarea* →
  *General:* nombre `MiDrive`, «Ejecutar solo cuando el usuario haya iniciado
  sesión» (sin contraseña extra). *Desencadenador:* «Al iniciar sesión»
  (retrásalo 10 s si Tailscale tarda). *Acción:* iniciar un programa,
  `powershell.exe`, argumentos
  `-NoProfile -ExecutionPolicy Bypass -File "C:\ruta\a\midrive\start.ps1"`.
  *Condiciones:* desmarca «Detener… con alimentación de batería» si es un portátil.
  Por línea de comandos (equivalente):

  ```powershell
  schtasks /create /tn "MiDrive" /tr 'powershell.exe -NoProfile -ExecutionPolicy Bypass -File "C:\ruta\a\midrive\start.ps1"' /sc onlogon
  ```

  `start.ps1` se sitúa solo en la carpeta del proyecto, así que la tarea
  puede lanzarse desde cualquier sitio. El servicio de Tailscale ya arranca
  con Windows por defecto y la publicación de `serve --bg` persiste: comprueba
  tras reiniciar con `tailscale serve status`.
- **Que no se suspenda** (un PC dormido es un Drive inalcanzable):

  ```powershell
  powercfg /change standby-timeout-ac 0   # nunca suspender con corriente
  powercfg /change standby-timeout-dc 0   # nunca suspender con batería
  ```

  Y en portátil, *Configuración → Energía → Al cerrar la tapa → No hacer nada*
  si quieres que siga con la tapa bajada. Puedes verificar con
  `powercfg /query SCHEME_CURRENT SUB_SLEEP STANDBYIDLE`.

## La web (qué incluye)

- **Login** (y registro solo si está abierto en config) con la cookie de sesión
  de siempre; al recargar, la sesión persiste.
- **Explorador**: carpetas anidadas, migas de pan, vista en **cuadrícula** y
  en **lista** (se recuerda tu elección), diseño móvil primero con botones ≥44 px.
- **Subir**: botón, arrastrar-y-soltar sobre la ventana, varios archivos a la
  vez, con barra de progreso por archivo (XHR) y refresco al terminar cada uno.
- **Menú contextual** por archivo/carpeta: clic derecho en escritorio, botón
  de tres puntos siempre visible en móvil, o **pulsación larga** (550 ms).
  Acciones: abrir/vista previa, descargar, renombrar, mover a… (selector de
  carpetas, no deja meter una carpeta dentro de sí misma) y borrar (con
  confirmación; las carpetas se borran con su contenido).
- **Buscador** por nombre en todo tu Drive (endpoint del backend, con
  debounce); al abrir un resultado se reconstruyen las migas con `/path`.
- **Vista previa**: imágenes, vídeo y audio (streaming con **Range**: puedes
  avanzar/retroceder), PDF (si el navegador lo permite) y texto plano.
- **Modo oscuro/claro** con selector en la barra superior; se recuerda en
  `localStorage` y por defecto sigue al sistema.
- **Seguridad**: ningún nombre de archivo se inserta como HTML (React lo
  escapa por diseño; no hay `dangerouslySetInnerHTML` en todo el proyecto).
- **PWA instalable** (detalle abajo): manifiesto completo e iconos propios,
  service worker que precachea solo la interfaz, pantalla offline, aviso de
  nueva versión y **subidas reanudables por trozos**.

## PWA en el móvil (Fase 4)

- **Android (Chrome):** abre la dirección desde el móvil, inicia sesión y
  Chrome ofrecerá **«Instalar aplicación»** (o menú ⋮ → *Instalar aplicación*).
  Queda en la pantalla de inicio con su icono y ventana propia
  (`display: standalone`).
- **iPhone (Safari):** botón **Compartir → «Añadir a pantalla de inicio»**.
  Las metas `apple-touch-icon`/`apple-mobile-web-app-capable` hacen el resto.
- **HTTPS para instalar:** los navegadores solo consideran “instalable” una
  PWA en contexto seguro (HTTPS o `localhost`). Con Tailscale Serve
  (Fase 5) la dirección `https://<pc>.<tailnet>.ts.net` lo es de pleno:
  instalación directa en Android e iPhone desde esa URL. Por la IP local en
  HTTP la app funciona, pero Chrome puede no ofrecer instalarla (en iPhone
  sí se puede «Añadir a pantalla de inicio» igualmente). En el propio PC,
  `http://localhost:18080` también es instalable.
- **Qué cachea el service worker:** únicamente la interfaz (HTML, JS, CSS,
  iconos y manifiesto, generados por `vite-plugin-pwa`). Las respuestas de
  `/api` están marcadas `NetworkOnly` de forma explícita: **nunca** se
  cachean ni la API ni tus archivos, para que no veas datos viejos ni de otro.
- **Sin conexión:** la app muestra una pantalla sencilla «Sin conexión» con
  botón de reintentar; las subidas a medias quedan guardadas y continúan
  solas al volver la red.
- **Nueva versión:** cuando despliegues un build nuevo, la app avisa con un
  banner «Nueva versión disponible — Recargar» (service worker en modo
  `prompt`, no se recarga a mitad de una subida).
- **Iconos:** `frontend\scripts\generate-icons.mjs` genera `public\icons\`
  (`pwa-192.png`, `pwa-512.png`, `maskable-512.png`, `apple-touch-icon.png`)
  sin dependencias; vuelve a correrlo si cambias el diseño.

## Subidas reanudables por trozos

La web ya no sube archivos de una vez, sino en **trozos de 1 MiB**:

```
POST   /api/uploads                  {name, size, mime?, parent_id?} -> {upload_id, chunk_size, …}
PUT    /api/uploads/{id}/chunks/{n}   cuerpo: bytes del trozo n (idempotente)
GET    /api/uploads/{id}              {received:[…], missing:[…], complete}
POST   /api/uploads/{id}/finish       -> 201 FileInfo (o 409 si faltan trozos)
DELETE /api/uploads/{id}              cancela y borra el temporal
```

El servidor escribe cada trozo en `data_dir\tmp-uploads\<id>.part` en su
desplazamiento exacto y anota los recibidos en SQLite: sobrevivir a un corte
de red **y a reiniciar `cargo run`** está probado. Al finalizar se comprueba
que están todos, se calcula el SHA-256 en streaming y el temporal pasa a
`blobs\`. Sesiones abandonadas >7 días se limpian al arrancar.

En el cliente, cada trozo se reintenta solo con backoff (1s→10s) ante fallos
de red; y la sesión + el propio archivo se guardan en `localStorage`/
IndexedDB, así que **cerrar la pestaña o recargar** no pierde la subida: al
volver a entrar, la app la reanuda automáticamente (también tienes botones
*Reanudar/Cancelar* en el panel de subidas si algo falla). Las **descargas**
usan el Range del servidor (206), así que el gestor del navegador también
puede reanudarlas. El botón **Foto** abre directamente la cámara
(`capture="environment"`); **Subir** abre galería/archivos.

## Rendimiento

- El servidor responde con Brotli o gzip cuando el navegador lo anuncia.
  Excluye imágenes (incluido SVG), vídeo y ZIP.
- Los assets bajo `/assets/` con fingerprint reciben
  `Cache-Control: public, max-age=31536000, immutable`; HTML y recursos sin
  hash usan `no-cache`.
- Vista previa, Ajustes, Papelera, generador QR y virtualizador se cargan de
  forma diferida. Las carpetas usan virtualización por filas tanto en cuadrícula
  como en lista; la selección sigue ligada al ID de archivo.
- Lighthouse móvil, categoría **Rendimiento**: **82 antes → 100 después**
  (ejecución local con Chrome y perfil móvil simulado).
- `tests\smoke-fase9.ps1` comprueba Brotli/gzip, caché immutable y exclusión
  de imágenes.

## Configuración (`config.toml`)

```toml
data_dir           = "D:\\MiDrive\\data"  # archivos + BD metadata.db
bind_addr          = "127.0.0.1"           # Fase 1-3: solo esta PC. Fase 5: 0.0.0.0
port               = 18080
allow_registration = true                  # false tras crear tu cuenta
cookie_secure      = true                  # HTTPS vía Tailscale Serve (Fase 5)
# public_url       = "https://midrive.tailnet-xxxx.ts.net"   # tu *.ts.net (Fase 5)
quota_per_user_bytes = 107374182400      # 100 GiB/usuario (ausente = sin límite)
min_free_bytes       = 21474836480       # 20 GB siempre libres en el SSD (subidas = 507 si no)
trash_retention_days = 30                  # la papelera se vacía sola a los 30 días (0 = nunca)
integrity_check_interval_hours = 24        # 0 = solo manual desde Ajustes
log_retention_days = 14
log_max_total_bytes = 104857600            # 100 MiB
```

- Dentro de `data_dir`: `blobs\` (contenido, nombre UUID por archivo),
  `metadata.db` (SQLite: archivos, usuarios, sesiones), `thumbs\`, `logs\`
  y temporales de subidas. Copiar esa carpeta
  entera = copia de seguridad completa (script guiado en la Fase 6).
- Desde donde se ejecuta `cargo run` se lee `config.toml` y se sirve
  `frontend\dist`: ejecútalo desde la raíz del proyecto (`midrive\`).
  Sin `D:` en el PC, avisa y usa `.\data`. `$env:MIDRIVE_DATA_DIR` fuerza otra carpeta.
- **Si vienes de la Fase 1:** tus archivos viejos tienen `owner = 'default'`
  y no se ven en la web; reasignarlos con
  `UPDATE files SET owner = '<tu-id>' WHERE owner = 'default'` (tu id sale en `/api/me`).

## Solo tu SSD (data_dir en D:)

Todo lo que MiDrive escribe en tiempo de ejecución vive dentro de
`data_dir` (= `D:\MiDrive\data` en tu PC): `blobs\` (archivos y papelera —
la papelera no mueve nada, solo marca filas), `metadata.db` (+WAL) de
SQLite, `tmp-uploads\` (subidas por trozos a medias y temporales de la
subida clásica) y `tmp\` (auxiliares, p. ej. el script de backup). No hay
miniaturas en servidor (la web usa los originales), así que no hay carpeta
extra. Nada se escribe en `%TEMP%` ni en el perfil de usuario; en `C:`
solo queda el proyecto (código y binarios `target\`, `frontend\node_modules`,
`frontend\dist`), que puedes mover de sitio si quieres.

Dos cinturones para no llenar nunca el SSD de 476 GB (~443 GiB útiles):

| Ajuste | Valor por defecto | Efecto |
|---|---|---|
| `quota_per_user_bytes` | 100 GiB (`107374182400`) | 4 usuarios × 100 GiB = 400 GiB < 443 GiB: imposible llenarlo solo con cuotas. Para N usuarios: `cuota ≤ (443 GiB − 20 GB) / N` |
| `min_free_bytes` | 20 GB (`21474836480`) | Si el libre baja de ahí, toda subida (clásica y por trozos, al iniciar y al finalizar) devuelve **507** con mensaje claro, aunque le quede cuota al usuario |

La tarjeta de almacenamiento muestra siempre el espacio **real** del SSD
(`GET /api/usage`: libres/totales vía `statvfs`) además de tu uso/cuota.

## Diseño: Tailwind + Arc UI (Parte 3)

El frontend está preparado estilo **shadcn/ui**: Tailwind CSS v4 (`@tailwindcss/vite`),
alias `@/` → `src/`, `components.json` y `lib/utils.ts` (`cn`). Los tokens de
utilidad de Tailwind/shadcn apuntan a **nuestras variables** (`styles.css`),
así que el tema claro/oscuro y el acento siguen mandando desde ahí y todo
sigue sin CDN y bajo la CSP `'self'`.

Componentes gratuitos de **Arc** (`npx shadcn@latest add @uiarc/...`, sin
cuenta; registro en `components.json`) ya en uso en `src/components/arc/`:

- **Button** — login, modales, compartir, vaciar papelera (con `loading`).
- **Dialog** — todos los modales (renombrar, mover, borrar, compartir…).
- **BottomSheet** — hoja «Más» en móvil (con detents y arrastre).
- **Select** — caducidad al compartir.
- **Tabs** — selector cuadrícula/lista.
- **Toast** — avisos; **Skeleton** — cargas.
- Sus tokens CSS se mapean en `src/components/arc/foundation.css` (solo alias
  nuevos: los tokens que ya existen en `styles.css` no se redefinen).
- **Login premium:** pantalla dividida (panel visual CSS con malla animada,
  logo y «Tus archivos, en tu SSD» + tarjeta cristal al otro lado; en móvil,
  logo arriba y tarjeta centrada con zonas seguras), campos con icono y
  mostrar/ocultar contraseña, error con sacudida, spinner ArcButton,
  **bloqueo con cuenta atrás** desde el `Retry-After` (429) y medidor de
  fuerza en el registro. Capturas antes/después en `screenshots\`
  (`antes-login-*` / `despues-login-*`, más `despues-registro-movil-oscuro.png`).

Evaluado y **descartado**: el *UsageMeter* de Arc (fuerza textos en inglés
«MB free/used» y redondeo a MB; la barra propia respeta el español y la
precisión) —por eso se retiró— y el menú contextual de librería (el nuestro
soporta pulsación larga táctil, que es lo que importa en móvil).

**Temas de temporada y experiencia (Parte 3):** selector de tema
claro/oscuro/automático y de temporada (automático según la fecha en
hemisferio norte —Navidad 1 dic–6 ene, Primavera desde el 20 mar, Verano
desde el 21 jun, Otoño desde el 23 sep, Invierno el resto—, una estación
fija o desactivado) guardado en el navegador; cada estación tiene su
paleta clara y oscura en variables CSS, y en Navidad el logo lleva gorro,
hay nieve CSS sutil en el login/estados vacíos y un «¡Feliz Navidad!».
La lógica de fechas está en `frontend\src\season.ts` y se prueba con
`node tests\season-check.mjs`. La vista previa es a pantalla casi completa
con navegación por flechas/botones, deslizamiento entre archivos y
zoom/pellizco/doble-toque en imágenes; vídeo y audio con reproductor
propio. Las listas cargan por tandas (200) al hacer scroll.

**21st.dev: saltado.** Su CLI/MCP exige iniciar sesión (`Not signed in. Run
21st login or set TWENTYFIRST_TOKEN`): requiere cuenta/API key. El registro
gratuito da 2 copias/día; si te creas la cuenta, puedes conectar su MCP
(`https://21st.dev/api/mcp`, `npx @21st-dev/cli init`) en tu herramienta de
IA y traer componentes concretos con su CLI. El MCP de Arc
(`https://uiarc.dev/api/mcp`) también pide OAuth de cuenta gratuita; aquí se
usó la vía equivalente sin cuenta: el registro público vía shadcn CLI.
Los componentes **Pro** de Arc (de pago) no se han usado.

## TeraBox (opcional, secundario) — no probado con subida real

> **Estado: desactivado por defecto (`enabled = false`) y no probado con una
> subida real** contra la API de TeraBox. Solo se ha verificado contra un
> servidor simulado en las pruebas. Actívalo bajo tu responsabilidad.

Tu SSD sigue siendo el almacenamiento principal: con `[terabox] enabled = false`
(defecto) la app funciona exactamente igual que sin esto. Activado, un segundo
almacén en TeraBox guarda copias **cifradas en tu PC** (XChaCha20-Poly1305 por
trozos, clave derivada con argon2id de tu contraseña maestra). TeraBox nunca
ve contenido ni nombres reales (partes con nombre UUID). Es almacenamiento de
un **tercero**: sus condiciones y el espacio gratis pueden cambiar/reducirse;
no lo trates como única copia.

**Puesta en marcha:**

1. Abre <https://www.terabox.com/integrations> e inicia sesión en la cuenta
   que quieres vincular. Entra en la plataforma abierta, crea una app y guarda
   `client_id`, `client_secret` y `private_secret` en tu gestor de contraseñas.
   No compartas capturas que muestren estos valores.
2. Desde el panel de esa app, inicia **el flujo OAuth que TeraBox ofrece para
   tu app** (authorization code/device code si el panel lo ofrece). Aprueba
   el acceso para tu cuenta y usa el intercambio de código indicado allí para
   obtener `access_token` y `refresh_token`. No uses cookies de navegador,
   tokens copiados de DevTools ni herramientas/API no oficiales. La pantalla
   de TeraBox puede variar por región/tipo de app; si no muestra un flujo
   OAuth habilitado, pide habilitación al soporte de TeraBox antes de seguir.
3. En PowerShell, desde la raíz de MiDrive, crea el archivo privado:

   ```powershell
   Copy-Item .\terabox.secrets.example.toml .\terabox.secrets.toml
   notepad .\terabox.secrets.toml
   ```

   Rellena los seis campos `access_token`, `refresh_token`, `client_id`,
   `client_secret`, `private_secret` y `passphrase`. Elige una frase maestra
   larga y guárdala aparte: si se pierde, las copias cifradas no se recuperan.
   Deja `key_salt` vacío para que MiDrive lo genere al arrancar. No pegues
   tokens aquí ni los guardes en `config.toml`. El archivo está ignorado por
   Git; mantenlo fuera de carpetas sincronizadas/compartidas y protégelo con
   tu cuenta de Windows.
4. Antes de activar la sincronización, comprueba la cuenta:

   ```powershell
   cargo run -- terabox check
   ```

   El comando consulta `tokeninfo` y la cuota, es de solo lectura y nunca
   imprime los tokens. Debe decir **conexión y token válidos**, mostrar cuota
   usada/total/libre y `Cifrado local listo: sí`. Si falla tokeninfo, revisa
   expiración, que el par de tokens corresponda a esa app y que la hora/red
   del PC estén bien. Si la cuota falla pero tokeninfo pasa, revisa permisos
   de la app/cuota. Si el cifrado no está listo, corrige `passphrase` y deja
   que el servidor genere `key_salt`; no actives subida hasta que vuelva a
   decir sí. Un `errno` es el código de rechazo que puedes dar al soporte
   (sin tokens).
5. En `config.toml`: `[terabox] enabled = true`, `mode = "mirror"` (copia en
   segundo plano con cola persistente y reintentos) u `overflow` (si el libre
   baja de `min_free_bytes`, los archivos más antiguos se *mueven* a la nube
   y se ven «En la nube», descargándose bajo demanda con Range/vista previa).
   Reinicia MiDrive. `access_token` se renueva con `refresh_token` cuando la
   API lo rechaza; comprueba el log si un refresh o la escritura local falla.
   En modo mirror lo que ya tenías se encola la primera vez. En
   **Ajustes** verás el espacio de TeraBox **por separado** del SSD (no se
   suman), el estado del token y botones de resincronizar/restaurar.
5. Archivos grandes: se trocean en partes (536870912 B por defecto, bajo el
   límite de 4 GB/archivo gratis) y cada parte se sube con
   precreate → shards superfile2 (>4 MB) → create. Tras subir, se verifica
   SHA-256 descargando y descifrando; tras descargar/restaurar, también.
   Una tarea periódica comprueba que las partes siguen en la nube y avisa
   (actividad) si falta alguna o el espacio se reduce. Si TeraBox falla, lo
   local sigue funcionando: la cola reintenta con backoff y la UI marca
   cada archivo como *local/sincronizado/pendiente/error/en la nube*.

**Restaurar desde TeraBox:** Ajustes → *Restaurar desde TeraBox* (o
`POST /api/terabox/restore`): descarga, descifra y verifica SHA-256 antes de
devolver el archivo a `blobs\`. **Si pierdes la contraseña maestra, la copia
de TeraBox es irrecuperable** — nadie puede descifrarla por ti (ni TeraBox);
guárdala en tu gestor de contraseñas. Cambiarla exigiría re-cifrar todo lo
subido (no implementado a propósito en esta versión).

**Pruebas:** `cargo test terabox` levanta un servidor TeraBox simulado
(prueba subida en partes, reintentos, token caducado con rotación,
recuperación SHA idéntica y la aritmética de troceo >4 GB). Contra la API
real no se ha podido verificar en este entorno (sin cuenta/token y el host
OAuth no resuelve aquí): el cliente sigue la documentación oficial
(`precreate`, `superfile2`, `create`, `filemetas`, `manage`, `nas/uinfo`).

## Papelera, cuota y enlaces (Fase 6)

- **Papelera:** borrar (menú o papelera) ya no destruye: mueve a la papelera
  con un *lote* de borrado. Pantalla propia (rail en escritorio, botón en la
  barra inferior en móvil): **restaurar** (revive solo lo borrado en ese lote:
  un hijo borrado por su cuenta no revive con su carpeta), **borrar
  definitivamente** y **vaciar**. Lo caducado según `trash_retention_days`
  (30 por defecto; 0 = nunca) se purga al arrancar el servidor y al listar
  la papelera. La papelera **cuenta para la cuota** (ocupa disco).
- **Cuota por usuario:** `quota_per_user_bytes` en `config.toml` (ausente =
  sin límite). Se comprueba al subir (clásico y por trozos, al iniciar y al
  finalizar): lo que no cabe devuelve **413** sin guardar nada. La tarjeta
  de almacenamiento muestra uso/cuota (y lo que ocupa la papelera), en
  ámbar al superar el 75% y rojo al 90%.
- **Enlaces para compartir:** menú *Compartir…* sobre un archivo → enlace
  `/s/<token de 64 hex>` con caducidad opcional (7/30/90 días o ninguna) y
  contraseña opcional (argon2). Abrirlo no pide tu sesión — solo sirve ese
  archivo, con su misma vista previa/descarga (Range incluido) — pero la
  contraseña está anti fuerza bruta (5 fallos → 429 por enlace+IP) y hasta
  desbloquearla ni se revela el nombre. Puedes revocarlos cuando quieras
  desde el mismo modal. **Con Tailscale:** el enlace solo existe dentro de
  tu tailnet (la dirección `*.ts.net` no resuelve fuera, ni hace falta
  abrir puertos): compártelo con familia que esté en *tu* tailnet; un
  desconocido en Internet no puede ni resolver el nombre. Si algún día
  usaras Funnel (público), ahí sí el enlace circularía por Internet: por
  eso aquí no se usa.
- **Copia de seguridad** (`backup.ps1`): espeja `data_dir` (blobs) con
  robocopy a `<Destino>\AAAAMMDD-HHMMSS\`, copia `metadata.db` de forma
  consistente (`sqlite3 .backup`, o la API de backup de python) y conserva
  las últimas N copias (`-Keep`, defecto 7):

  ```powershell
  .\backup.ps1 -Destination "E:\CopiasMiDrive" -Keep 7
  # Programado a diario a las 03:00:
  schtasks /create /tn "MiDrive Backup" /sc daily /st 03:00 `
    /tr 'powershell.exe -NoProfile -ExecutionPolicy Bypass -File "C:\ruta\midrive\backup.ps1" -Destination "E:\CopiasMiDrive" -Keep 7'
  ```

  Restaurar = parar el servidor y copiar el contenido de una copia sobre
  `data_dir` (incluida su `metadata.db`).

## API (resumen)

Públicos: `GET /api/health`, `GET /api/config` (`allow_registration`, `public_url`),
`POST /api/register`, `POST /api/login`, `POST /api/login/2fa`, `POST /api/logout`.
Con sesión (cookie; sin ella, 401):

| Método | Ruta | Notas |
|---|---|---|
| GET | `/api/me` | `{id, username}` en sesión |
| GET/POST | `/api/me/2fa` | Estado; iniciar configuración con `{password}` (devuelve QR URL y 8 códigos una sola vez) |
| POST | `/api/me/2fa/enable` | Confirma el TOTP con `{code}` |
| POST | `/api/me/2fa/disable` | Desactiva con `{password, code}` |
| POST | `/api/me/2fa/recovery` | Regenera 8 códigos con `{password}`; invalida los anteriores |
| GET | `/api/settings/integrity` | Resumen y archivos corruptos/faltantes |
| POST | `/api/settings/integrity/run` | Comprueba ahora los blobs propios |
| POST | `/api/files` | Subida multipart de una vez (`file` + `parent_id`), streaming, SHA-256 (la web usa la de trozos) |
| POST/PUT/GET/DELETE | `/api/uploads…` | Subida reanudable por trozos (ver arriba): init, chunks, estado, finish, abortar |
| GET | `/api/files?parent_id=<uuid>` | Lista una carpeta (sin id, tu raíz) |
| GET | `/api/search?q=texto` | Busca por nombre en todo tu Drive (máx. 200) |
| GET | `/api/files/{id}/path` | Cadena raíz→archivo (migas desde búsqueda) |
| GET | `/api/files/{id}/download` | Descarga; `?inline=1` previsualiza. **Range** 206/416 |
| PATCH | `/api/files/{id}` | Renombra `{name}` |
| POST | `/api/files/{id}/move` | Mueve `{parent_id}` (`null` = raíz) |
| DELETE | `/api/files/{id}` | Mueve a la papelera (recursivo en carpetas) → 204 |
| GET | `/api/trash` | Raíces en tu papelera (purga caducadas antes de listar) |
| POST | `/api/files/{id}/restore` | Restaura de la papelera (solo su lote de borrado) |
| DELETE | `/api/trash/{id}` | Borrado definitivo de un elemento |
| DELETE | `/api/trash` | Vacía toda tu papelera |
| POST/GET | `/api/files/{id}/shares` | Crea (con caducidad/contraseña opcionales) y lista enlaces |
| DELETE | `/api/shares/{id}` | Revoca un enlace |
| GET | `/api/public/shares/{token}` | Metadatos públicos (sin login; sin nombre si hay contraseña) |
| POST | `/api/public/shares/{token}/unlock` | Desbloquea con contraseña (cookie temporal, anti fuerza bruta) |
| GET | `/api/public/shares/{token}/download` | Descarga el archivo (Range; `?inline=1` previsualiza) |
| GET | `/api/usage` | Uso, papelera, cuota y disco |
| POST | `/api/folders` | Crea carpeta `{name, parent_id?}` |
| GET | `/api/folders` | Todas tus carpetas (selector "mover a…") |

Todo filtra por `owner`: el id/ruta de otro usuario responde 404. Errores en
JSON `{"error": "..."}` (400/401/403/404/409/429 según el caso).

## Seguridad (recapitulando Fases 1–5)

- Contraseñas argon2id; sesiones opacas (token de 256 bits en cookie
  `HttpOnly; SameSite=Strict`, solo su SHA-256 en BD, 30 días; `Secure` con HTTPS).
- 2FA TOTP opcional por usuario. El login crea primero un reto de 10 minutos y
  solo emite la cookie después de verificar TOTP o un código de recuperación.
  Los 8 códigos se guardan con hash, son de un solo uso y el límite de intentos
  bloquea el reto; conserva los códigos fuera del equipo.
- La comprobación de integridad compara SHA-256 en streaming con SQLite,
  señala `corrupt`/`missing` en Ajustes y se ejecuta cada 24 horas por defecto
  (configurable; `0` la desactiva, pero sigue disponible manualmente).
- Apagado con Ctrl+C: axum deja terminar las peticiones activas; las subidas
  por trozos confirmadas siguen registradas y pueden reanudarse al arrancar.
- Logs diarios en `data_dir\logs`, con poda por antigüedad y tamaño total
  (`log_retention_days`, `log_max_total_bytes`). No registrar contraseñas,
  tokens ni rutas internas; el token TeraBox se elimina de errores de red.
- Login limitado: 5 fallos/10 min por IP+usuario → 429 (`Retry-After`) 15 min.
  Tras Tailscale Serve la IP es la real del cliente (última entrada de
  `X-Forwarded-For`, solo desde peer loopback: no falsificable desde fuera).
- Cabeceras en todas las respuestas: CSP estricta (`default-src 'self'`,
  `object-src 'none'`, `frame-ancestors 'none'`…), `X-Content-Type-Options:
  nosniff`, `Referrer-Policy: no-referrer`, `Permissions-Policy`
  (cámara solo propia, resto de sensores desactivados).
- Anti path-traversal: blobs con UUID del servidor, nombres validados
  (`..`, `/`, `\`, reservados de Windows…) y rutas resueltas dentro de
  `blobs\`; en la web, `frontend/dist` se sirve con la misma comprobación y
  fallback SPA solo a `index.html`.
- Sin XSS en la web: los nombres se pintan como texto, nunca como HTML.

## Pruebas

Las baterías corren contra `tests\config-test.toml` (datos en `.\test-data`,
`cookie_secure=false` para probar por HTTP con curl; tu `config.toml` real
queda intacto). En una terminal:

```powershell
cd midrive
$env:MIDRIVE_CONFIG = ".\tests\config-test.toml"
cargo run
```

y en otra, en orden (primero en una carpeta de datos vacía):

```powershell
.\tests\smoke-fase2.ps1   # 46 comprobaciones (Fases 1–2)
.\tests\smoke-fase3.ps1   # 27 comprobaciones (web/Range/búsqueda/…)
.\tests\smoke-fase4.ps1   # 34 comprobaciones (PWA + trozos: corte/reanudación/SHA)
.\tests\smoke-fase5.ps1   # 14 comprobaciones (cabeceras, loopback, IP real anti-spoof)
$env:MIDRIVE_DATA_DIR = ".\test-data"
.\tests\smoke-fase6.ps1   # 50 comprobaciones (papelera, cuota 413, shares, SSD/min_free 507)
.\tests\smoke-fase7.ps1   # 20 comprobaciones (extras y ajustes)
.\tests\smoke-fase8.ps1   # 27 comprobaciones (2FA, integridad, logs)
.\tests\smoke-fase9.ps1   # 6 comprobaciones (compresión, caché y exclusiones)
```

## Estructura

```
src/                  # backend Rust (axum)
  main.rs             arranque, rutas API, fallback web
  config.rs           config.toml
  error.rs            ApiError -> JSON (401/403/404/409/429)
  db.rs               SQLite: archivos (por owner), usuarios, sesiones, búsqueda
  auth.rs             argon2, cookies/sesiones, limitador de login
  handlers.rs         endpoints de archivos (Range, búsqueda, path…)
  uploads.rs          subidas reanudables por trozos (Fase 4)
  trash.rs            papelera: restaurar/permanente/vaciar/purga (Fase 6)
  shares.rs           enlaces públicos con token/contraseña/caducidad (Fase 6)
  storage.rs          blobs por UUID y rutas seguras
  web.rs              sirve frontend/dist con fallback SPA
frontend/             Vite + React + TypeScript
  index.html  vite.config.ts (proxy /api, PWA: manifiesto+SW sin /api)
  public/icons/       iconos PWA (generados por scripts/generate-icons.mjs)
  scripts/generate-icons.mjs
  src/main.tsx  src/App.tsx  src/api.ts (gestor reanudable)  src/icons.tsx  src/styles.css
  src/lib/utils.ts (cn)  src/components/arc/ (Button/Dialog/Select/Tabs/BottomSheet/Toast/Skeleton + foundation.css)  components.json
  dist/               salida de `npm run build` (lo sirve Rust)
tests/                smoke-fase2/3/4/5/6.ps1 + config-test.toml
start.ps1             arranque para uso diario y para el Programador de tareas
backup.ps1            copia de seguridad con retención (Fase 6)
screenshots/          capturas del rediseño (móvil/escritorio/oscuro/papelera/share)
```

El frontend usa **Inter** empaquetada (`@fontsource-variable/inter`, sin red:
la CSP sigue en `'self'`) y respeta `prefers-reduced-motion`.

## Fechas y apagado

Las fechas usan la crate Rust `time` (se retiró `chrono`) manteniendo el
formato RFC 3339 comparable que ya utiliza SQLite. No requiere migrar datos.

## Estado final

Las Fases 1–6 están implementadas y probadas (backend + web/PWA + Tailscale
+ extras). Ideas futuras si las quieres: compartir carpetas enteras,
miniaturas de vídeo generadas en servidor, papelera automática también al
restaurar el sistema del backup, o `usage` con histórico.

## Primeros pasos

1. Edita `config.toml`: `data_dir` a una carpeta con espacio (idealmente otro
   disco que el del sistema), `allow_registration = true` solo mientras
   creas tu cuenta.
2. Arranca: `.\start.ps1` (o `cargo run`). Abre <http://127.0.0.1:18080>,
   regístrate y entra.
3. Pon `allow_registration = false` y reinicia.
4. (Opcional) Copia de seguridad: en **Ajustes → Asistente de copia** elige
   destino **en otro disco**, frecuencia y nº de copias; revisa el comando y
   confirma. Guarda los códigos de recuperación del 2FA.
5. (Opcional) Acceso fuera de casa: Tailscale Serve (sección «Acceso desde
   fuera de casa» más arriba). Nunca uses Funnel.
6. Prueba la restauración: **Ajustes → Probar restauración** copia tus
   archivos a una carpeta temporal, verifica su integridad y la borra sin
   tocar tus datos.

## Resolución de problemas

- **Puerto ocupado («No se pudo escuchar»):** otro programa (o una segunda
  instancia) ya usa el puerto. Cierra el otro MiDrive o cambia `port` en
  `config.toml` y reinicia. Comprueba con
  `Get-NetTCPConnection -LocalPort 18080`.
- **Tailscale no conecta:** `tailscale status` debe decir *Connected*;
  `tailscale serve status` debe mostrar *tailnet only* (nunca Funnel). En el
  móvil, la app de Tailscale debe estar abierta con la VPN activa. Si el
  navegador protesta por el certificado, activa *HTTPS Certificates* en
  <https://login.tailscale.com/admin/dns>.
- **Perdí el 2FA:** en el login 2FA se aceptan tus **códigos de recuperación**
  (los 8 que viste al activarlo). Con uno: entra y desactiva/regenera el 2FA
  en Ajustes. Si no tienes ningún código y ningún dispositivo con el
  autenticador, no hay vía de recuperación en la interfaz: conserva los
  códigos en tu gestor de contraseñas junto con la frase maestra de TeraBox.
- **Disco lleno / error 507:** `min_free_bytes` protege el disco; libera
  espacio o vacía la papelera. La tarjeta de almacenamiento y Ajustes muestran
  el aviso «Espacio en disco bajo» y el error de subida dice cuánto falta.
  Si es tu cuota (413), borra archivos/duplicados (Inicio → «Ahorra espacio»).
- **La copia no se hace:** comprueba que la tarea existe
  (`schtasks /query /tn "MiDrive Backup"`), que el destino existe y tiene
  espacio, y ejecuta `.\backup.ps1 -Destination "..."` a mano para ver el
  error. El aviso «tu última copia tiene más de 7 días» aparece en Ajustes
  cuando `backup-status.json` es antiguo. Un destino en el mismo disco que
  los datos **no** protege ante un fallo del disco: el asistente te avisa.

## Atajos de teclado

| Atajo | Acción |
|---|---|
| `Ctrl+K` | Paleta de comandos |
| `?` | Ayuda de atajos |
| `Ctrl+A` | Seleccionar todo |
| `F2` | Renombrar selección |
| `Supr` | Mover selección a la papelera |
| `Esc` | Cerrar el panel abierto |

## Qué hacer si pierdo el acceso

1. **Contraseña:** no hay recuperación por correo (es un servidor personal).
   Si tienes otra sesión abierta, cambia la contraseña en Ajustes. Si no, la
   vía segura es restaurar desde una copia (`backup.ps1` + BD) y volver a
   crear la cuenta; tus archivos quedan en `blobs\` con nombres UUID y la BD
   guarda la correspondencia, así que restaura **datos y BD de la misma
   copia**.
2. **2FA perdido:** usa un código de recuperación en el login; sin ninguno,
   elimina el 2FA directamente en la BD (`UPDATE users SET totp_enabled = 0,
   totp_secret = NULL, totp_pending_secret = NULL`) teniendo acceso físico al
   PC, y vuelve a activarlo después.
3. **PC perdido o disco roto:** la única garantía real es la copia fuera del
   SSD (asistente de copia con destino en otro disco o NAS). Haz una copia
   manual también al cambiar de equipo.
4. **Frase maestra de TeraBox perdida:** las copias cifradas en TeraBox no se
   pueden recuperar por diseño. Tu copia local (`backup.ps1`) no depende de
   ella: priorízala siempre.
