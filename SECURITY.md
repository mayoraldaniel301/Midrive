# Política de seguridad

## Versiones soportadas

Solo la última versión publicada recibe correcciones de seguridad.

## Informar de una vulnerabilidad

**No abras un issue público para vulnerabilidades.** Usa el canal privado de GitHub:

1. Ve a la pestaña **Security** del repositorio.
2. Pulsa **Report a vulnerability** (GitHub Private Vulnerability Reporting).

Incluye: descripción, impacto, pasos para reproducir y, si aplica, la versión afectada. Intentaremos acusar recibo en unos días y coordinar la divulgación tras la corrección.

## Buenas prácticas al desplegar

- Escucha solo en `127.0.0.1` (defecto). Para acceso remoto usa Tailscale Serve (HTTPS solo-tailnet); **nunca** expongas el puerto directamente a internet ni uses Funnel.
- `allow_registration = false` tras crear tus cuentas.
- Activa el 2FA y guarda los códigos de recuperación fuera del servidor.
- Copia de seguridad fuera del disco de datos (una copia en el mismo disco no protege ante un fallo del disco) y prueba su restauración.
