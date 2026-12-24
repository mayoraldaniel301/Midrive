# Contribuir a MiDrive

¡Gracias por tu interés! Este documento resume cómo trabajar en el proyecto.

## Antes de empezar

- Requisitos: Windows, Rust estable (`rustup`), Node.js LTS.
- Rama de trabajo desde `main`; cambios pequeños y con un propósito por PR.
- Al participar aceptas nuestro [Código de conducta](CODE_OF_CONDUCT.md).

## Desarrollo local

```powershell
# Backend
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt

# Frontend
cd frontend
npm ci
npm run build

# Pruebas smoke (PowerShell + curl, servidor en :18080 con tests\config-test.toml
# y un data_dir de prueba desechable; nunca contra datos reales):
#   copiar tests\config-test.toml como config.toml en una carpeta de prueba,
#   arrancar el servidor y ejecutar tests\smoke-fase*.ps1 en orden.
```

## Estilo

- Rust: `cargo fmt` sin warnings de clippy. Sin comentarios innecesarios; el código debe ser autoexplicativo.
- TypeScript/React: componentes existentes en `frontend/src/components/arc/` cuando aplique; nada de `dangerouslySetInnerHTML`.
- Seguridad: todo acceso a datos filtrado por `owner`; lo ajeno responde 404. Nada de secretos en el repositorio (ver `.gitignore`).

## Pull requests

1. Describe qué cambia y por qué; enlaza issues relacionadas.
2. Añade/actualiza pruebas (unitarias o smoke) para la lógica nueva.
3. Asegúrate de que CI pasa (fmt, clippy, tests, audit, build web).
4. Actualiza `CHANGELOG.md` en la sección *Sin publicar*.

## Licencia

Las contribuciones se distribuyen bajo la licencia del proyecto (MIT).
