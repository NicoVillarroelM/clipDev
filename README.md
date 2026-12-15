# ClipDev

<img src="public/clipDev_logo.png" alt="ClipDev" width="96" />

Gestor local de portapapeles y notas para Windows. Guarda texto e imágenes, clasifica código, enlaces y colores, y permite buscar, filtrar y fijar clips. El editor de notas admite formato enriquecido, listas, bloques de código e imágenes redimensionables.

Usa **Ctrl + Mayús + V** para mostrar u ocultar la ventana. El icono de la bandeja permite abrir ClipDev, gestionar el inicio con Windows, buscar actualizaciones y salir.

## Desarrollo en Windows

Instala [Rust estable](https://rustup.rs/), [Node.js 24](https://nodejs.org/), pnpm 11.8.0, Microsoft C++ Build Tools y WebView2. [Requisitos de Tauri para Windows](https://v2.tauri.app/start/prerequisites/#windows)

```powershell
pnpm install --frozen-lockfile
pnpm dev
```

El código Rust está en `src-tauri/src`. Se encarga de la integración con Windows, la base SQLite, la bandeja, el portapapeles y las actualizaciones. La interfaz en `src` usa React y TypeScript, y se ejecuta dentro de WebView2.

## Pruebas y distribución

| Comando | Resultado |
| --- | --- |
| `pnpm build:web` | Verifica TypeScript y compila la interfaz en `dist/` |
| `cargo test --locked --manifest-path src-tauri/Cargo.toml` | Comprueba la compatibilidad y las transacciones SQLite |
| `pnpm dist` | Genera el instalador NSIS en `src-tauri/target/release/bundle/nsis/` |
| `pnpm dist:portable` | Genera `src-tauri/target/release/clipdev.exe` para usar con WebView2 instalado |

Los tags `v*` activan el flujo de publicación de Windows. Las compilaciones estándar detectan nuevas versiones en GitHub y ofrecen un enlace de descarga. Para habilitar las actualizaciones automáticas, configura la variable de repositorio `CLIPDEV_UPDATER_PUBKEY` y el secreto `TAURI_SIGNING_PRIVATE_KEY`. Si la clave está protegida, agrega `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. [Firma de actualizaciones de Tauri](https://v2.tauri.app/plugin/updater/#signing-updates)

## Datos de versiones anteriores

Sal de la versión anterior desde la bandeja antes de abrir la nueva. La aplicación abre **`%APPDATA%\clipDev\clipdev.db`** y usa las tablas existentes, los clips fijados y las imágenes almacenadas como BLOB. Si encuentra `clips.json` o `notes.json`, importa cada archivo cuando su tabla está vacía y conserva el original. La importación queda registrada en SQLite para que los datos eliminados después no reaparezcan.

El idioma, el tema, el acabado y la escala se guardan en el perfil de WebView2. Los valores del perfil local de Electron se deben volver a elegir desde Ajustes.

## Licencia

[MIT](LICENSE)
