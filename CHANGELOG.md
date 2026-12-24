# Registro de cambios

Formato basado en [Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/) y versionado [SemVer](https://semver.org/lang/es/).

## Sin publicar

### Añadido
- Plantilla de repositorio lista para publicar: CI, release, documentación de comunidad y `scripts/primer-arranque.ps1`.

## 0.1.2 — Seguridad

### Corregido
- Límite de cuerpo JSON por defecto (2 MiB); sin límite solo en subidas streaming, y máximo propio (8 MiB) en el editor de texto.
- `POST /api/backup/schedule` exige cuenta administradora y valida el destino; `backup.ps1` junto al ejecutable.
- Subida multipart: cuota/espacio durante el streaming y limpieza del temporal en todo error.
- Encolado TeraBox con el `file_id` correcto tras finalizar una subida por trozos.
- Cookies de desbloqueo (álbumes y carpetas) con `Secure` bajo HTTPS.
- Límite de intentos del código al desactivar el 2FA.
- Carpeta compartida en la papelera: enlace público 404.
- Contraseñas de enlaces con máximo de 128 caracteres.
- Puerto por defecto 18080 y aviso si falta `config.toml`.

### Añadido
- Suite `tests/smoke-fase21.ps1` (21 comprobaciones).

## 0.1.1

### Añadido
- Compartir carpetas enteras con enlace público de solo lectura (`/folder/<token>`), reutilizando el sistema de enlaces de álbumes: contraseña opcional, caducidad opcional, bloqueo tras 5 intentos, revocación, y descarga de archivos anidados conservando rutas. Sin cambios en TeraBox.

## 0.1.0

- Primera versión: servidor Rust + PWA React, cuentas con 2FA, subidas reanudables, galería/álbumes, papelera, cuotas, copias programadas con prueba de restauración, temas y diseño premium.
