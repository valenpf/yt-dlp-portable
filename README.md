# YT-DLP Portable

Interfaz en español para [yt-dlp](https://github.com/yt-dlp/yt-dlp) en Windows 10 y 11 x64. Es un solo ejecutable nativo: no necesita instalar Python, .NET ni permisos de administrador.

## Uso

1. Descargá `YT-DLP-Portable.exe` de la [última versión](https://github.com/valenpf/yt-dlp-portable/releases/latest) y guardalo en una carpeta con permiso de escritura. En el primer inicio te pide autorización para descargar [yt-dlp](https://github.com/yt-dlp/yt-dlp/releases), [FFmpeg y ffprobe](https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/tag/latest) y [Deno](https://github.com/denoland/deno/releases). Comprueba los SHA-256 publicados por GitHub antes de instalarlos.
2. Pegá un enlace individual y pulsá **Analizar**. Si el sitio pide iniciar sesión, elegí antes el navegador (Firefox, Zen, Chrome, Edge…) o un archivo Netscape `cookies.txt`. **¿Cuándo hacen falta?** explica cómo exportarlo. El archivo da acceso a tu sesión: mantenelo fuera del repositorio.
3. Elegí video o solo audio, la calidad, el formato final y la carpeta. Pulsá **Descargar**.

| Modo | Salidas |
| --- | --- |
| Video con audio | MP4, MKV, WebM |
| Solo audio | MP3, M4A, Opus, FLAC, WAV u original |

**Mejor calidad** elige la mayor resolución y, entre iguales, sigue el orden de yt-dlp: fps, HDR y después códec (AV1 > VP9 > H.265 > H.264). El tamaño no sirve para comparar códecs: AV1 logra una calidad parecida con bastante menos espacio, aunque en PCs viejas puede trabarse al reproducir.

Cuando el códec entra en el formato elegido, el video se guarda sin recodificar. Si no entra, la app avisa antes de descargar: recodificar tarda y pierde algo de calidad, y con MKV se evita. El tamaño mostrado corresponde a la fuente.

## Portabilidad

Mové el EXE junto con `YT-DLP Portable Data`. Esa carpeta contiene las herramientas, las preferencias, la caché de Deno y las descargas predeterminadas. Las carpetas externas y la selección de cookies no se guardan. **Actualizar herramientas** reemplaza yt-dlp, FFmpeg y Deno, no la interfaz.

## Compilar y probar

Requiere [Rust](https://rustup.rs) y las Build Tools de Visual Studio con la carga de trabajo **Desarrollo para el escritorio con C++**. Desde la raíz del repositorio, en PowerShell:

```powershell
cargo test
cargo build --release
```

El resultado es `target/release/YT-DLP-Portable.exe`, sin firma. GitHub Actions lo compila en cada push y lo publica en **Actions → Windows → Artifacts** como `YT-DLP-Portable-x64`. Al subir una etiqueta `vX.Y.Z` (la misma versión que en `Cargo.toml`), además prepara un borrador de Release con el exe.

Los tests cubren la lectura de formatos, la elección de calidad, los argumentos de yt-dlp y las preferencias, sin descargar contenido. Antes de publicar una versión, probá en Windows la preparación inicial, una descarga de cada tipo y la cancelación.

## Licencia

[GPL-3.0](LICENSE).
