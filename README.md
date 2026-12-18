# YT-DLP Portable

Interfaz en español para [yt-dlp](https://github.com/yt-dlp/yt-dlp) en Windows 10 y 11 x64. Muestra las calidades que ofrece cada enlace y la extensión final antes de descargar.

## Uso

1. Guardá `YT-DLP-Portable.exe` en una carpeta con permiso de escritura. En el primer inicio te pide autorización para descargar [yt-dlp](https://github.com/yt-dlp/yt-dlp/releases), [FFmpeg y ffprobe](https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/tag/latest) y [Deno](https://github.com/denoland/deno/releases). Comprueba los SHA-256 publicados por GitHub.
2. Pegá un enlace individual. Si requiere sesión, elegí el navegador o un archivo Netscape `cookies.txt` antes de pulsar **Analizar**. **Ayuda** explica cómo exportarlo. El archivo permite acceder a tu sesión. Mantenelo fuera del repositorio.
3. Elegí video o audio, calidad de origen, formato final y carpeta. Pulsá **Descargar**.

| Modo | Salidas |
| --- | --- |
| Video con audio | MP4, MKV, WebM |
| Solo audio | MP3, M4A, Opus, FLAC, WAV u original |

El modo audio requiere una pista independiente. El tamaño mostrado corresponde a la fuente. Combinar pistas o convertirlas puede cambiarlo.

## Portabilidad

Mové el EXE junto con `YT-DLP Portable Data`. Esa carpeta contiene las herramientas, las preferencias, la caché de Deno y las descargas predeterminadas. Las carpetas externas y la selección de cookies duran una sesión. **Actualizar** reemplaza las herramientas, no la interfaz.

Requiere Windows PowerShell 5.1 y .NET Framework 4.8. No necesita instalar Python ni tener permisos de administrador. Windows y el navegador pueden conservar sus propios temporales e historial.

## Compilar y probar

En Windows PowerShell 5.1, desde la raíz del repositorio, con el compilador de .NET Framework disponible:

```powershell
.\build.ps1
.\tests\check.ps1
```

El lanzador en `src/Launcher.cs` carga la interfaz de `src/app.ps1` en memoria. El resultado es `dist/YT-DLP-Portable.exe` sin firma. También podés descargarlo desde **Actions → Windows → Artifacts** tras una ejecución exitosa.

Las pruebas verifican el inicio, el traslado, los formatos y las preferencias sin descargar contenido. Antes de publicar, probá la preparación inicial, una descarga de cada tipo y la cancelación en Windows.

## Versión en Rust (en desarrollo)

La carpeta `rust/` reescribe la interfaz como un ejecutable nativo, sin PowerShell ni .NET. Usa [egui](https://github.com/emilk/egui) y conserva la misma carpeta portable y la descarga verificada de herramientas. Además:

- Ofrece **Mejor calidad** por defecto y muestra calidades legibles, como `1080p60 · VP9 · 245,3 MB`.
- Cambia el contenedor sin recodificar cuando el códec lo permite, y avisa cuando hace falta recodificar.
- Analiza y descarga en segundo plano: la ventana no se congela.
- Muestra velocidad y tiempo restante.

Requiere Rust y las Build Tools de Visual Studio con la carga de trabajo **Desarrollo para el escritorio con C++**. Desde `rust/`:

```powershell
cargo test
cargo build --release
```

El resultado es `rust/target/release/YT-DLP-Portable.exe`. GitHub Actions también lo publica en **Artifacts** como `YT-DLP-Portable-Rust-x64`.
