<img src="assets/banner-midrive.png" alt="MiDrive" width="100%" />

# MiDrive — tu nube personal en tu PC

[![CI](https://github.com/mayoraldaniel301/Midrive/actions/workflows/ci.yml/badge.svg)](https://github.com/mayoraldaniel301/Midrive/actions/workflows/ci.yml) [![Licencia: MIT](https://img.shields.io/badge/licencia-MIT-blue.svg)](LICENSE) [![Última release](https://img.shields.io/github/v/release/mayoraldaniel301/Midrive)](https://github.com/mayoraldaniel301/Midrive/releases/latest)

MiDrive es un servidor de archivos personal y monousuario familiar que corre en tu propio PC con Windows: guarda los archivos en tu SSD, los metadatos en SQLite, y sirve una web rápida (React) desde el mismo proceso. Sin cuentas de terceros, sin telemetría y sin exponer nada a internet por defecto: escucha solo en `127.0.0.1` y, si quieres acceder desde el móvil fuera de casa, se publica con **Tailscale Serve** (solo dentro de tu tailnet, nunca Funnel).

## Capturas

**Acceso**

<img src="screenshots/login-escritorio.jpg" alt="Acceso a MiDrive" width="100%" />

**Explorador en escritorio**

<img src="screenshots/explorador-escritorio.png" alt="Explorador en escritorio" width="100%" />

**Explorador en móvil (tema oscuro)**

<img src="screenshots/explorador-movil-oscuro.png" alt="Explorador en móvil, tema oscuro" width="320" />

**Compartir con enlace**

<img src="screenshots/compartir-enlace.png" alt="Compartir con enlace" width="100%" />

**Galería de fotos**

<img src="screenshots/galeria-movil-oscuro.png" alt="Galería de fotos en móvil" width="320" />

**Tema de Navidad**

<img src="screenshots/tema-navidad.jpg" alt="Tema de Navidad" width="100%" />

## Características

- Explorador con carpetas anidadas, búsqueda avanzada (nombre, tipo, fecha, tamaño y contenido de texto), favoritos, recientes, duplicados por SHA-256 y papelera con restauración por lotes.
- Subidas reanudables por trozos (sobreviven a cortes y reinicios), descargas con Range, vista previa de imagen/vídeo/audio/PDF/texto y editor de `.txt`/`.md` con historial de versiones (máx. 5).
- Galería de fotos con EXIF, álbumes y enlaces públicos de solo lectura (con contraseña y caducidad opcionales).
- Carpetas enteras compartidas con enlace público de solo lectura (`/folder/<token>`): mismo sistema de contraseña, caducidad y bloqueo tras intentos que los álbumes, con el árbol completo (subcarpetas incluidas) y descarga de cada archivo.
- Cuentas con login por usuario, sesiones revocables, 2FA TOTP con códigos de recuperación, bloqueo tras intentos fallidos y administración de cuotas por usuario.
- PWA instalable, modo sin conexión para lo que marques, gestos y atajos (`Ctrl+K` paleta de comandos, `?` ayuda).
- Diseño responsive con temas claro/oscuro, temas de temporada, modo compacto y ajuste de animaciones persistente.
- Copia de seguridad con `backup.ps1` (tarea programada asistida), prueba de restauración en carpeta temporal, alertas de disco bajo, copia antigua e integridad SHA-256.

## Requisitos

- **Windows** (el servidor y los scripts están pensados para Windows).
- **Rust** (solo para compilar): <https://www.rustup.rs>
- **Node.js** (solo para compilar el frontend): <https://nodejs.org>. En ejecución, la entrega compilada **no necesita Node ni Rust**.
- Opcional: Tailscale para acceso remoto privado.

## Primeros pasos

```powershell
# 1) Configuración guiada: crea config.toml desde config.example.toml,
#    pregunta la ruta de data_dir y genera los secretos locales en tu máquina.
.\scripts\primer-arranque.ps1

# 2) Compila el frontend (solo la primera vez o si cambia el código web)
cd frontend
npm ci
npm run build
cd ..

# 3) Compila y arranca el servidor
cargo run --release
```

Abre <http://127.0.0.1:18080>, regístrate (el registro solo está abierto mientras `allow_registration = true` en `config.toml`) y entra. Después pon `allow_registration = false` en `config.toml` y reinicia: nadie más podrá registrarse, aunque el login sigue funcionando.

### Arranque diario sin compilar (entrega)

La workflow *Release* (abajo) genera un ZIP con `midrive.exe`, `frontend\` compilado, `config.example.toml`, scripts y este README. Descomprímelo, ejecuta `.\scripts\primer-arranque.ps1` una vez, y arranca con doble clic en `iniciar-midrive.bat` (incluido en el ZIP) o con `.\start.ps1`. No necesita Rust ni Node.

### Arranque automático con Windows

`.\setup-always-on.ps1` crea (pidendo confirmación) una tarea al iniciar sesión que ejecuta `start.ps1`, evita la suspensión con corriente y configura Tailscale Serve.

## Configuración (`config.toml`)

Copia `config.example.toml` como `config.toml` (o usa `scripts\primer-arranque.ps1`). Opciones principales:

| Clave | Qué hace |
|---|---|
| `data_dir` | Carpeta de datos (blobs + `metadata.db`). Ponla en el disco que prefieras; **no** en el disco de sistema si quieres separar datos y SO. |
| `bind_addr` / `port` | Dirección y puerto. Déjalo en `127.0.0.1:18080`. |
| `allow_registration` | `true` solo para crear cuentas; luego `false`. |
| `cookie_secure` | `true` cuando accedes por HTTPS (Tailscale Serve); `false` solo para uso local por HTTP. |
| `quota_per_user_bytes` | Cuota por usuario (la papelera cuenta). Ausente = sin límite. |
| `min_free_bytes` | Reserva de espacio libre: por debajo, las subidas devuelven 507. |
| `trash_retention_days` | Días que sobrevive la papelera (0 = nunca). |
| `[terabox]` | Almacenamiento secundario opcional (**no probado con subida real**; ver Limitaciones). |

Los secretos de TeraBox van en `terabox.secrets.toml` (plantilla en `terabox.secrets.example.toml`), **nunca** en `config.toml` ni en el repositorio: ambos archivos están en `.gitignore`.

## Seguridad

- Contraseñas con argon2id; sesiones con token aleatorio (solo se guarda su SHA-256), cookie `HttpOnly + Secure (HTTPS) + SameSite=Strict`.
- 2FA TOTP opcional con códigos de recuperación de un solo uso. **Guárdalos**: sin ellos no hay recuperación de cuenta.
- Bloqueo temporal tras intentos fallidos (429 con `Retry-After`), por usuario e IP real tras proxy.
- Cabeceras estrictas: CSP `default-src 'self'`, `object-src 'none'`, `frame-ancestors 'none'`, `nosniff` y `Referrer-Policy: no-referrer`.
- Aislamiento por usuario: pedir un archivo ajeno devuelve 404 (nunca se revela que existe). La administración de cuentas/cuotas devuelve 403 a usuarios normales.
- El servidor escucha solo en loopback. El acceso remoto recomendado es **Tailscale Serve** (HTTPS solo-tailnet) — **nunca** `tailscale funnel` ni exposición directa a internet.
- Integridad SHA-256 de blobs con comprobación automática configurable y avisos en la interfaz si algo falla.

## Copias de seguridad

```powershell
# Copia manual (destino en OTRO disco: una copia en el mismo disco no protege ante un fallo del disco)
.\backup.ps1 -Destination "E:\CopiasMiDrive" -Keep 7

# Copia programada asistida (Ajustes: destino, frecuencia, nº de copias, confirmación)
```

En Ajustes tienes además **«Probar restauración»**: copia tus archivos a una carpeta temporal dentro de `data_dir\test-restores`, verifica su SHA-256, borra la copia y confirma que tus datos no han cambiado. Nunca toca tus datos reales.

La interfaz avisa si la última copia registrada tiene más de 7 días y si el disco baja de la reserva configurada.

## Atajos de teclado

| Atajo | Acción |
|---|---|
| `Ctrl+K` | Paleta de comandos |
| `?` | Ayuda de atajos |
| `Ctrl+A` | Seleccionar todo |
| `F2` | Renombrar |
| `Supr` | Mover a la papelera |
| `Esc` | Cerrar el panel abierto |

## Resolución de problemas

- **Puerto ocupado («No se pudo escuchar… os error 10048»)**: otro programa (u otra instancia) usa el 18080. Ciérralo o cambia `port` en `config.toml`.
- **Tailscale no conecta**: `tailscale status` debe decir *Connected* y `tailscale serve status` mostrar *tailnet only*. En el móvil, la VPN de Tailscale debe estar activa.
- **Perdí el 2FA**: usa un código de recuperación en el login y regenera credenciales en Ajustes. Sin códigos ni autenticador, no hay recuperación en la interfaz (guárdalos en tu gestor de contraseñas).
- **Disco lleno (507)**: libera espacio o vacía la papelera; la alerta de disco bajo aparece en la tarjeta de almacenamiento.
- **La copia no se hace**: `schtasks /query /tn "MiDrive Backup"` y ejecuta `.\backup.ps1 -Destination "..."` a mano para ver el error.
- **¿Qué hacer si pierdo el acceso?** Sin sesión ni 2FA no hay «recuperar contraseña» por correo (es un servidor personal): con acceso físico al PC puedes restaurar desde una copia (`backup.ps1` + BD de la misma copia) o eliminar el 2FA en la BD (`UPDATE users SET totp_enabled=0, totp_secret=NULL, totp_pending_secret=NULL`). La contraseña maestra de TeraBox perdida hace irrecuperables solo las copias de TeraBox; tu copia local no depende de ella.

## Limitaciones

- Pensado para Windows y uso personal/familiar (una instancia, pocos usuarios).
- **TeraBox no está probado con una subida real** contra la API: está desactivado por defecto y verificado solo contra un servidor simulado (`cargo test terabox`). Úsalo bajo tu responsabilidad.
- La cuota es orientativa por software (no protege frente a otros procesos que llenen el disco: para eso está `min_free_bytes`).
- Sin app nativa: la «app» es la PWA instalada desde el navegador.

## Desarrollo

```powershell
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
# Suites smoke (Windows + PowerShell + curl): arranca el servidor con
# tests\config-test.toml en un data_dir de prueba y ejecuta tests\smoke-fase*.ps1 en orden.
```

La CI (`.github/workflows/ci.yml`, `windows-latest`) ejecuta fmt, clippy, tests, audit y el build web en cada push/PR, sin secretos.

### Release

```powershell
cargo build --release
cd frontend; npm ci; npm run build; cd ..
# O usa la workflow "Release" al publicar un tag v*: genera el ZIP de entrega.
```

## English (short version)

MiDrive is a personal, self-hosted file server for Windows: a Rust backend (axum + SQLite) serving a React PWA, storing files on your own SSD. Features include resumable chunked uploads, previews, a text/Markdown editor with version history, photo albums with public links, per-user quotas, TOTP 2FA, trash, search (including file contents), scheduled backups with a restore rehearsal, and accessibility/performance-tuned UI. It binds to loopback only; remote access is via Tailscale Serve (tailnet-only, never Funnel).

**Quick start:** run `.\scripts\primer-arranque.ps1`, then `npm ci && npm run build` inside `frontend\`, then `cargo run --release`. Open <http://127.0.0.1:18080>, register the first account, then set `allow_registration = false`. A release ZIP (exe + compiled frontend + scripts, no data) can be built by the *Release* workflow or manually — see “Release” above. TeraBox cloud storage is optional, disabled by default, and **not tested against the real API**.

Licensed under the MIT License. Third-party licenses: see `THIRD_PARTY_LICENSES.md`.

## Estado del proyecto

Proyecto personal en desarrollo y aprendizaje: funciona para uso propio/familiar en Windows, pero sigue evolucionando y puede cambiar. Úsalo bajo tu responsabilidad y mantén copias de seguridad de tus datos (ver `backup.ps1`).
