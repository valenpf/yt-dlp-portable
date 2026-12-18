# YT-DLP Portable

Interfaz en español para [yt-dlp](https://github.com/yt-dlp/yt-dlp) en Windows 10 y 11 x64. Es un solo ejecutable nativo: no necesita instalar Python, .NET ni permisos de administrador.

## Uso

1. Descargá `YT-DLP-Portable.exe` de la [última versión](https://github.com/valenpf/yt-dlp-portable/releases/latest) y guardalo en una carpeta con permiso de escritura. En el primer inicio te pide autorización para descargar [yt-dlp](https://github.com/yt-dlp/yt-dlp/releases), [FFmpeg y ffprobe](https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/tag/latest) y [Deno](https://github.com/denoland/deno/releases). Comprueba los SHA-256 publicados por GitHub antes de instalarlos.
2. Copiá el enlace de un video y pulsá **Pegar**: la app lo busca sola. Si el sitio pide iniciar sesión, abrí **Opciones avanzadas** y en Cookies elegí el navegador (Firefox, Zen, Chrome, Edge…) o un archivo Netscape `cookies.txt`; después pulsá **Buscar**. **¿Cuándo hacen falta?** explica cómo exportarlo. El archivo da acceso a tu sesión: mantenelo fuera del repositorio.
3. Elegí video o solo audio, la calidad, el formato final y la carpeta. Pulsá **Descargar**.

Si un sitio deja de funcionar, **Actualizar y reintentar** baja la última versión de yt-dlp y repite lo que falló.

| Modo | Salidas |
| --- | --- |
| Video con audio | MP4, MKV, WebM |
| Solo audio | MP3, M4A, Opus, FLAC, WAV u original |

**Recomendada** elige hasta 1080p y prefiere H.264, que se abre en casi cualquier reproductor. **Mejor calidad** elige la mayor resolución y, entre iguales, sigue el orden de yt-dlp: fps, HDR y después códec (AV1 > VP9 > H.265 > H.264). El tamaño no sirve para comparar códecs: AV1 logra una calidad parecida con bastante menos espacio, aunque en PCs viejas puede trabarse al reproducir.

Cuando el códec entra en el formato elegido, el video se guarda sin recodificar. Si no entra, la app avisa antes de descargar: recodificar tarda y pierde algo de calidad, y con MKV se evita. El tamaño mostrado corresponde a la fuente.

## Portabilidad

Mové el EXE junto con `YT-DLP Portable Data`. Esa carpeta contiene las herramientas, las preferencias, la caché de Deno y las descargas predeterminadas. La carpeta de descargas elegida se recuerda aunque esté afuera, mientras exista en esa PC. La selección de cookies no se guarda. **Actualizar herramientas** reemplaza yt-dlp, FFmpeg y Deno, no la interfaz.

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
