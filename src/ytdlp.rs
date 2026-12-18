//! Lógica pura: interpretar la salida de yt-dlp y armar sus argumentos.
//! No toca la red, el disco ni la interfaz, así que se prueba con tests unitarios.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Video,
    Audio,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Container {
    #[default]
    Mp4,
    Mkv,
    Webm,
}

impl Container {
    pub const ALL: [Container; 3] = [Container::Mp4, Container::Mkv, Container::Webm];

    pub fn ext(self) -> &'static str {
        match self {
            Container::Mp4 => "mp4",
            Container::Mkv => "mkv",
            Container::Webm => "webm",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Container::Mp4 => "MP4 · se reproduce en casi todo",
            Container::Mkv => "MKV · acepta cualquier códec",
            Container::Webm => "WebM · formato abierto",
        }
    }

    pub fn accepts_video(self, codec: &str) -> bool {
        let c = codec.to_ascii_lowercase();
        let ok: &[&str] = match self {
            Container::Mkv => return true,
            Container::Mp4 => &["avc", "h264", "hev", "hvc", "h265", "av01", "vp09", "vp9"],
            Container::Webm => &["vp8", "vp09", "vp9", "av01"],
        };
        ok.iter().any(|p| c.starts_with(p))
    }

    pub fn accepts_audio(self, codec: &str) -> bool {
        if !has_codec(codec) {
            return true;
        }
        let c = codec.to_ascii_lowercase();
        let ok: &[&str] = match self {
            Container::Mkv => return true,
            Container::Mp4 => &["mp4a", "aac", "opus", "mp3", "ac-3", "ec-3", "flac"],
            Container::Webm => &["opus", "vorbis"],
        };
        ok.iter().any(|p| c.starts_with(p))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AudioOut {
    #[default]
    Mp3,
    M4a,
    Opus,
    Flac,
    Wav,
    Original,
}

impl AudioOut {
    pub const ALL: [AudioOut; 6] = [
        AudioOut::Mp3,
        AudioOut::M4a,
        AudioOut::Opus,
        AudioOut::Flac,
        AudioOut::Wav,
        AudioOut::Original,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AudioOut::Mp3 => "MP3",
            AudioOut::M4a => "M4A (AAC)",
            AudioOut::Opus => "Opus",
            AudioOut::Flac => "FLAC · sin pérdida",
            AudioOut::Wav => "WAV · sin comprimir",
            AudioOut::Original => "Original · sin convertir",
        }
    }

    /// Valor para `--audio-format`. `best` conserva el códec de la fuente.
    fn yt_dlp_format(self) -> &'static str {
        match self {
            AudioOut::Mp3 => "mp3",
            AudioOut::M4a => "m4a",
            AudioOut::Opus => "opus",
            AudioOut::Flac => "flac",
            AudioOut::Wav => "wav",
            AudioOut::Original => "best",
        }
    }

    pub fn is_lossy(self) -> bool {
        matches!(self, AudioOut::Mp3 | AudioOut::M4a | AudioOut::Opus)
    }

    /// yt-dlp copia la pista sin convertir cuando el códec ya coincide.
    pub fn copies(self, acodec: &str) -> bool {
        let c = acodec.to_ascii_lowercase();
        match self {
            AudioOut::Original => true,
            AudioOut::Mp3 => c.starts_with("mp3"),
            AudioOut::M4a => c.starts_with("mp4a") || c.starts_with("aac"),
            AudioOut::Opus => c.starts_with("opus"),
            AudioOut::Flac => c.starts_with("flac"),
            AudioOut::Wav => false,
        }
    }
}

/// Extensión que produce `-x` sin convertir, según el códec de la fuente.
pub fn extracted_ext(acodec: &str, source_ext: &str) -> String {
    let c = acodec.to_ascii_lowercase();
    let ext = if c.starts_with("opus") {
        "opus"
    } else if c.starts_with("mp4a") || c.starts_with("aac") {
        "m4a"
    } else if c.starts_with("vorbis") {
        "ogg"
    } else if c.starts_with("mp3") {
        "mp3"
    } else if c.starts_with("flac") {
        "flac"
    } else {
        source_ext
    };
    ext.to_string()
}

fn has_codec(codec: &str) -> bool {
    !codec.is_empty() && codec != "none"
}

#[derive(Clone, Debug, PartialEq)]
pub struct VideoFormat {
    pub id: String,
    /// Lado más corto: un video vertical de 1080x1920 también es 1080p.
    pub height: u32,
    pub fps: f64,
    pub vcodec: String,
    pub acodec: String,
    pub ext: String,
    pub size: Option<u64>,
    pub tbr: f64,
    pub hdr: bool,
}

impl VideoFormat {
    pub fn has_audio(&self) -> bool {
        has_codec(&self.acodec)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AudioFormat {
    pub id: String,
    pub abr: f64,
    pub acodec: String,
    pub ext: String,
    pub size: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaInfo {
    pub title: String,
    pub uploader: Option<String>,
    pub duration: Option<f64>,
    /// De mayor a menor resolución.
    pub video: Vec<VideoFormat>,
    /// De mayor a menor bitrate.
    pub audio: Vec<AudioFormat>,
}

/// Interpreta la salida de `yt-dlp --dump-single-json`.
pub fn parse_info(json: &str) -> Result<MediaInfo, String> {
    let v: Value =
        serde_json::from_str(json).map_err(|e| format!("Respuesta inválida de yt-dlp: {e}"))?;
    if v["_type"] == "playlist" {
        return Err("Pegá el enlace de un solo video, no de una lista.".into());
    }

    let mut video = Vec::new();
    let mut audio = Vec::new();
    for f in v["formats"].as_array().into_iter().flatten() {
        let text = |k: &str| f[k].as_str().unwrap_or("").to_string();
        let num = |k: &str| f[k].as_f64().filter(|n| n.is_finite() && *n > 0.0);
        let vcodec = text("vcodec");
        let acodec = text("acodec");
        let size = num("filesize").or_else(|| num("filesize_approx")).map(|n| n as u64);

        if has_codec(&vcodec) {
            if let Some(height) = num("height") {
                let range = text("dynamic_range");
                video.push(VideoFormat {
                    id: text("format_id"),
                    height: num("width").map_or(height, |w| w.min(height)) as u32,
                    fps: num("fps").unwrap_or(0.0),
                    vcodec,
                    acodec,
                    ext: text("ext"),
                    size,
                    tbr: num("tbr").unwrap_or(0.0),
                    hdr: !range.is_empty() && range != "SDR",
                });
            }
        } else if has_codec(&acodec) {
            audio.push(AudioFormat {
                id: text("format_id"),
                abr: num("abr").or_else(|| num("tbr")).unwrap_or(0.0),
                acodec,
                ext: text("ext"),
                size,
            });
        }
    }

    video.sort_by(|a, b| {
        let key = |f: &VideoFormat| (f.height, f.fps, f.hdr, codec_rank(&f.vcodec), f.tbr);
        key(b).partial_cmp(&key(a)).unwrap_or(std::cmp::Ordering::Equal)
    });
    audio.sort_by(|a, b| b.abr.total_cmp(&a.abr));

    Ok(MediaInfo {
        title: v["title"].as_str().unwrap_or("(sin título)").to_string(),
        uploader: v["uploader"]
            .as_str()
            .or_else(|| v["channel"].as_str())
            .map(str::to_string),
        duration: v["duration"].as_f64().filter(|d| *d > 0.0),
        video,
        audio,
    })
}

/// Preferencia de códec de yt-dlp: AV1 > VP9 > H.265 > H.264 > VP8.
/// El bitrate no sirve para comparar códecs distintos: AV1 logra la misma
/// calidad con bastante menos.
pub fn codec_rank(vcodec: &str) -> u8 {
    let c = vcodec.to_ascii_lowercase();
    let order: [&[&str]; 5] = [&["vp8"], &["avc", "h264"], &["hev", "hvc", "h265"], &["vp09", "vp9"], &["av01", "av1"]];
    order
        .iter()
        .position(|prefixes| prefixes.iter().any(|p| c.starts_with(p)))
        .map_or(0, |i| i as u8 + 1)
}

/// Mayor resolución disponible. Entre iguales, como el orden por defecto de
/// yt-dlp (fps, HDR, códec, bitrate), pero antes que nada la que entra en el
/// contenedor sin recodificar.
pub fn best_video(formats: &[VideoFormat], container: Container) -> Option<&VideoFormat> {
    let top = formats.iter().map(|f| f.height).max()?;
    formats.iter().filter(|f| f.height == top).max_by(|a, b| {
        let key = |f: &VideoFormat| {
            (container.accepts_video(&f.vcodec), f.fps, f.hdr, codec_rank(&f.vcodec), f.tbr)
        };
        key(a).partial_cmp(&key(b)).unwrap_or(std::cmp::Ordering::Equal)
    })
}

/// Para reproducir en cualquier lado: hasta 1080p y, si lo hay con calidad razonable, H.264.
pub fn recommended_video(formats: &[VideoFormat], container: Container) -> Option<&VideoFormat> {
    let best_of = |keep: &dyn Fn(&VideoFormat) -> bool| {
        let list = formats.iter().filter(|f| f.height <= 1080 && container.accepts_video(&f.vcodec) && keep(f));
        list.max_by(|a, b| {
            let key = |f: &VideoFormat| (f.height, f.fps, codec_rank(&f.vcodec), f.tbr);
            key(a).partial_cmp(&key(b)).unwrap_or(std::cmp::Ordering::Equal)
        })
    };
    let any = best_of(&|_| true);
    best_of(&|f| codec_name(&f.vcodec) == "H.264")
        .filter(|h| h.height >= 720 || any.is_some_and(|a| h.height >= a.height))
        .or(any)
        .or_else(|| best_video(formats, container))
}

/// Mayor bitrate; entre parecidos, la que se puede copiar sin convertir.
pub fn best_audio(formats: &[AudioFormat], output: AudioOut) -> Option<&AudioFormat> {
    let top = formats.iter().map(|f| f.abr).fold(0.0, f64::max);
    formats
        .iter()
        .filter(|f| f.abr >= top * 0.9)
        .max_by(|a, b| {
            let key = |f: &AudioFormat| (output.copies(&f.acodec) as u8, f.abr);
            key(a).partial_cmp(&key(b)).unwrap_or(std::cmp::Ordering::Equal)
        })
}

pub fn codec_name(codec: &str) -> String {
    let c = codec.to_ascii_lowercase();
    let pairs: [(&[&str], &str); 12] = [
        (&["avc", "h264"], "H.264"),
        (&["hev", "hvc", "h265"], "H.265"),
        (&["vp09", "vp9"], "VP9"),
        (&["vp8"], "VP8"),
        (&["av01", "av1"], "AV1"),
        (&["mp4a", "aac"], "AAC"),
        (&["opus"], "Opus"),
        (&["vorbis"], "Vorbis"),
        (&["mp3"], "MP3"),
        (&["ac-3"], "AC3"),
        (&["ec-3"], "E-AC3"),
        (&["flac"], "FLAC"),
    ];
    pairs
        .iter()
        .find(|(prefixes, _)| prefixes.iter().any(|p| c.starts_with(p)))
        .map(|(_, name)| name.to_string())
        .unwrap_or_else(|| if codec.is_empty() { "?".into() } else { codec.to_string() })
}

/// "1080p60 · VP9"
pub fn short_video(f: &VideoFormat) -> String {
    let fps = if f.fps > 30.5 { format!("{}", f.fps.round() as u32) } else { String::new() };
    format!("{}p{fps} · {}", f.height, codec_name(&f.vcodec))
}

pub fn video_label(f: &VideoFormat) -> String {
    let mut s = short_video(f);
    if f.hdr {
        s.push_str(" · HDR");
    }
    s.push_str(" · ");
    s.push_str(&f.size.map(format_bytes).unwrap_or_else(|| "tamaño ?".into()));
    if f.has_audio() {
        s.push_str(" · ya trae audio");
    }
    s
}

pub fn short_audio(f: &AudioFormat) -> String {
    if f.abr > 0.0 {
        format!("{:.0} kbps · {}", f.abr, codec_name(&f.acodec))
    } else {
        codec_name(&f.acodec)
    }
}

pub fn audio_label(f: &AudioFormat) -> String {
    let size = f.size.map(format_bytes).unwrap_or_else(|| "tamaño ?".into());
    format!("{} · {size}", short_audio(f))
}

/// Etiquetas legibles; si dos coinciden, se distinguen con el id del formato.
pub fn unique_labels<T>(items: &[T], label: impl Fn(&T) -> String, id: impl Fn(&T) -> &str) -> Vec<String> {
    let base: Vec<String> = items.iter().map(&label).collect();
    base.iter()
        .zip(items)
        .map(|(l, item)| {
            if base.iter().filter(|other| *other == l).count() > 1 {
                format!("{l} · #{}", id(item))
            } else {
                l.clone()
            }
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cookies {
    None,
    Browser(String),
    /// Navegadores basados en Firefox (Zen, etc.): yt-dlp toma el
    /// `cookies.sqlite` más reciente dentro de esta carpeta de perfiles.
    FirefoxProfiles(PathBuf),
    File(PathBuf),
}

/// Lo que cambia según qué herramientas y cookies haya.
pub struct Env<'a> {
    pub deno: Option<&'a Path>,
    pub ffmpeg_dir: Option<&'a Path>,
    pub cookies: &'a Cookies,
}

fn push(args: &mut Vec<String>, items: &[&str]) {
    args.extend(items.iter().map(|s| s.to_string()));
}

fn common_args(env: &Env, for_download: bool) -> Vec<String> {
    let mut a = Vec::new();
    push(
        &mut a,
        &[
            "--ignore-config",
            "--no-plugin-dirs",
            "--no-cache-dir",
            "--no-remote-components",
            "--no-playlist",
            "--windows-filenames",
            "--encoding",
            "utf-8",
            "--color",
            "never",
        ],
    );
    if let Some(deno) = env.deno {
        push(&mut a, &["--js-runtimes", &format!("deno:{}", deno.display())]);
    }
    if for_download {
        if let Some(dir) = env.ffmpeg_dir {
            push(&mut a, &["--ffmpeg-location", &dir.display().to_string()]);
        }
    }
    match env.cookies {
        Cookies::None => {}
        Cookies::Browser(b) => push(&mut a, &["--cookies-from-browser", &b.to_lowercase()]),
        Cookies::FirefoxProfiles(dir) => {
            push(&mut a, &["--cookies-from-browser", &format!("firefox:{}", dir.display())])
        }
        Cookies::File(p) => push(&mut a, &["--cookies", &p.display().to_string()]),
    }
    a
}

pub fn analysis_args(env: &Env, url: &str) -> Vec<String> {
    let mut a = common_args(env, false);
    push(&mut a, &["--dump-single-json", "--skip-download", "--", url]);
    a
}

pub enum Target<'a> {
    Video { format: Option<&'a VideoFormat>, container: Container },
    Audio { format: Option<&'a AudioFormat>, output: AudioOut },
}

impl Target<'_> {
    /// El formato elegido no entra en el contenedor y hay que recodificar el video.
    pub fn needs_recode(&self) -> bool {
        match self {
            Target::Video { format: Some(f), container } => {
                !container.accepts_video(&f.vcodec)
                    || (f.has_audio() && !container.accepts_audio(&f.acodec))
            }
            _ => false,
        }
    }

    /// Extensión del archivo final, si se puede saber de antemano.
    pub fn final_ext(&self) -> Option<String> {
        match self {
            Target::Video { container, .. } => Some(container.ext().into()),
            Target::Audio { output: AudioOut::Original, format } => {
                format.map(|f| extracted_ext(&f.acodec, &f.ext))
            }
            Target::Audio { output, .. } => Some(output.yt_dlp_format().into()),
        }
    }
}

pub const PROGRESS_PREFIX: &str = "[progreso] ";
const PROGRESS_TEMPLATE: &str = "download:[progreso] %(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s";

pub fn download_args(env: &Env, url: &str, out_dir: &Path, target: &Target) -> Vec<String> {
    let mut a = common_args(env, true);
    push(
        &mut a,
        &[
            "--newline",
            "--no-overwrites",
            "--progress",
            "--progress-template",
            PROGRESS_TEMPLATE,
            "-P",
            &out_dir.display().to_string(),
        ],
    );
    let kind = target.final_ext().unwrap_or_else(|| "audio".into());
    push(&mut a, &["-o", &format!("%(title).120s [%(id)s] [{kind}-%(format_id)s].%(ext)s")]);

    match target {
        Target::Video { format, container } => {
            let selector = match format {
                Some(f) if f.has_audio() => f.id.clone(),
                Some(f) => match container {
                    // Preferir una pista de audio que entre sin convertir.
                    Container::Mp4 => format!("{0}+ba[ext=m4a]/{0}+ba", f.id),
                    Container::Webm => format!("{0}+ba[acodec^=opus]/{0}+ba", f.id),
                    Container::Mkv => format!("{}+ba", f.id),
                },
                None => "bv*+ba/b".into(),
            };
            let ext = container.ext();
            push(&mut a, &["-f", &selector]);
            if target.needs_recode() {
                push(&mut a, &["--merge-output-format", "mkv", "--recode-video", ext]);
            } else {
                push(&mut a, &["--merge-output-format", ext, "--remux-video", ext]);
            }
        }
        Target::Audio { format, output } => {
            let selector = format.map(|f| f.id.clone()).unwrap_or_else(|| "ba/b".into());
            push(&mut a, &["-f", &selector, "-x", "--audio-format", output.yt_dlp_format()]);
            if output.is_lossy() {
                push(&mut a, &["--audio-quality", "0"]);
            }
        }
    }
    push(&mut a, &["--", url]);
    a
}

#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    pub downloaded: f64,
    pub total: Option<f64>,
    pub speed: Option<f64>,
    pub eta: Option<f64>,
}

impl Progress {
    pub fn fraction(&self) -> Option<f32> {
        self.total.map(|t| (self.downloaded / t).clamp(0.0, 1.0) as f32)
    }

    /// "45% · 3,2 MB/s · quedan 0:42"
    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        match self.fraction() {
            Some(f) => parts.push(format!("{:.0}%", f * 100.0)),
            None => parts.push(format!("{} descargados", format_bytes(self.downloaded as u64))),
        }
        if let Some(s) = self.speed {
            parts.push(format!("{}/s", format_bytes(s as u64)));
        }
        if let Some(e) = self.eta {
            parts.push(format!("quedan {}", format_duration(e)));
        }
        parts.join(" · ")
    }
}

pub fn parse_progress(line: &str) -> Option<Progress> {
    let rest = line.strip_prefix(PROGRESS_PREFIX)?;
    let p: Vec<&str> = rest.split('|').collect();
    if p.len() != 5 {
        return None;
    }
    let n = |s: &str| s.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0);
    Some(Progress {
        downloaded: n(p[0]).unwrap_or(0.0),
        total: n(p[1]).or_else(|| n(p[2])).filter(|t| *t > 0.0),
        speed: n(p[3]),
        eta: n(p[4]),
    })
}

/// Etapa de posprocesado que anuncia una línea del registro.
pub fn stage_of(line: &str) -> Option<&'static str> {
    let stages = [
        ("[Merger]", "Combinando audio y video…"),
        ("[ExtractAudio]", "Extrayendo el audio…"),
        ("[VideoRemuxer]", "Ajustando el contenedor…"),
        ("[VideoConvertor]", "Recodificando el video (puede tardar bastante)…"),
        ("[Fixup", "Corrigiendo el archivo…"),
    ];
    stages.iter().find(|(p, _)| line.starts_with(p)).map(|(_, s)| *s)
}

pub fn is_new_stream(line: &str) -> bool {
    line.starts_with("[download] Destination:")
}

/// Resume el error de yt-dlp: sus líneas `ERROR:` o, si no hay, las últimas.
pub fn error_summary(stderr: &str) -> String {
    let errors: Vec<&str> = stderr
        .lines()
        .filter_map(|l| l.trim().strip_prefix("ERROR:"))
        .map(str::trim)
        .collect();
    if !errors.is_empty() {
        return errors.join("\n");
    }
    let tail: Vec<&str> = stderr.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    if tail.is_empty() {
        "yt-dlp no devolvió información.".into()
    } else {
        tail[tail.len().saturating_sub(3)..].join("\n")
    }
}

/// Un error explicado para quien usa la app.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Problem {
    pub text: String,
    /// Suele arreglarse actualizando yt-dlp.
    pub can_update: bool,
    /// Mensaje original, para el registro.
    pub detail: String,
}

impl<T: Into<String>> From<T> for Problem {
    fn from(text: T) -> Self {
        Problem { text: text.into(), ..Default::default() }
    }
}

/// Traduce un error de yt-dlp a qué pasó y qué hacer.
pub fn explain_error(raw: &str) -> Problem {
    let known: [(&[&str], &str); 7] = [
        (&["cookie database", "cookies database", "decrypt"], "No se pudieron leer las cookies de ese navegador. Probá con Firefox o con un archivo cookies.txt."),
        (&["private video", "video unavailable", "video is unavailable", "in your country", "has been removed", "no longer available"], "El video no está disponible: puede estar borrado, ser privado o estar bloqueado en tu país."),
        (&["sign in", "log in", "login", "members-only"], "El sitio pide iniciar sesión para ver este video. En «Opciones avanzadas», elegí en Cookies el navegador donde tenés tu cuenta abierta."),
        (&["unsupported url", "is not a valid url"], "Ese enlace no lleva a un video que se pueda descargar. Abrí el video y copiá su enlace."),
        (&["getaddrinfo", "failed to resolve", "timed out", "connection"], "No se pudo conectar. Revisá que haya internet y probá de nuevo."),
        (&["no space left"], "No hay espacio suficiente en el disco."),
        (&["permission denied", "access is denied"], "No se pudo guardar en esa carpeta. Elegí otra en «Guardar en»."),
    ];
    let lower = raw.to_lowercase();
    let text = known.iter().find(|(keys, _)| keys.iter().any(|k| lower.contains(k))).map(|(_, text)| *text);
    Problem {
        can_update: text.is_none(),
        text: text.unwrap_or("No se pudo descargar. Los sitios cambian seguido y suele arreglarse actualizando.").into(),
        detail: raw.into(),
    }
}

/// Primera línea con texto, sin espacios alrededor.
pub fn first_line(text: &str) -> Option<&str> {
    text.lines().map(str::trim).find(|l| !l.is_empty())
}

/// Tamaño con coma decimal: "245,3 MB".
pub fn format_bytes(n: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let n = n as f64;
    let (value, unit, decimals) = if n >= GB {
        (n / GB, "GB", 2)
    } else if n >= MB {
        (n / MB, "MB", 1)
    } else if n >= KB {
        (n / KB, "KB", 0)
    } else {
        (n, "B", 0)
    };
    format!("{value:.decimals$} {unit}").replace('.', ",")
}

pub fn format_duration(seconds: f64) -> String {
    let s = seconds.max(0.0).round() as u64;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{
        "title": "Prueba", "uploader": "Canal", "duration": 125,
        "formats": [
            {"format_id": "sb0", "vcodec": "none", "acodec": "none", "ext": "mhtml"},
            {"format_id": "140", "vcodec": "none", "acodec": "mp4a.40.2", "abr": 129.5, "ext": "m4a", "filesize": 2000000},
            {"format_id": "251", "vcodec": "none", "acodec": "opus", "abr": 135.0, "ext": "webm"},
            {"format_id": "137", "vcodec": "avc1.640028", "acodec": "none", "height": 1080, "fps": 30, "ext": "mp4", "tbr": 4000},
            {"format_id": "248", "vcodec": "vp9", "acodec": "none", "height": 1080, "fps": 30, "ext": "webm", "tbr": 2500},
            {"format_id": "18", "vcodec": "avc1.42001E", "acodec": "mp4a.40.2", "height": 360, "fps": 30, "ext": "mp4", "filesize_approx": 9500000}
        ]
    }"#;

    fn h264(info: &MediaInfo) -> &VideoFormat {
        info.video.iter().find(|f| f.id == "137").unwrap()
    }

    fn env<'a>(cookies: &'a Cookies) -> Env<'a> {
        Env { deno: None, ffmpeg_dir: Some(Path::new(r"C:\data\tools")), cookies }
    }

    #[test]
    fn parses_and_sorts_formats() {
        let info = parse_info(SAMPLE).unwrap();
        assert_eq!(info.title, "Prueba");
        assert_eq!(info.uploader.as_deref(), Some("Canal"));
        let ids: Vec<_> = info.video.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, ["248", "137", "18"]);
        let ids: Vec<_> = info.audio.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, ["251", "140"]);
        assert!(info.video[2].has_audio());
    }

    #[test]
    fn rejects_playlists() {
        assert!(parse_info(r#"{"_type": "playlist", "entries": []}"#).is_err());
    }

    #[test]
    fn best_video_prefers_compatible_codec() {
        let info = parse_info(SAMPLE).unwrap();
        assert_eq!(best_video(&info.video, Container::Webm).unwrap().id, "248");
        assert_eq!(best_video(&info.video, Container::Mp4).unwrap().id, "248");
    }

    #[test]
    fn best_video_follows_yt_dlp_codec_order() {
        let f = |id: &str, vcodec: &str, fps: f64, tbr: f64| VideoFormat {
            id: id.into(),
            height: 1080,
            fps,
            vcodec: vcodec.into(),
            acodec: "none".into(),
            ext: "mp4".into(),
            size: None,
            tbr,
            hdr: false,
        };
        // Más bitrate no gana: AV1 > VP9 > H.264.
        let list = [f("vp9", "vp09.00.40.08", 60.0, 4000.0), f("av1", "av01.0.09M.08", 60.0, 1500.0), f("avc", "avc1.64002a", 60.0, 3000.0)];
        assert_eq!(best_video(&list, Container::Mp4).unwrap().id, "av1");
        assert_eq!(best_video(&list, Container::Webm).unwrap().id, "av1");
        // Los fps pesan más que el códec.
        let list = [f("vp9", "vp9", 60.0, 4000.0), f("av1", "av01", 30.0, 1500.0)];
        assert_eq!(best_video(&list, Container::Mkv).unwrap().id, "vp9");
    }

    #[test]
    fn recommended_is_h264_up_to_1080p() {
        let f = |id: &str, width: u32, height: u32, vcodec: &str| format!(
            r#"{{"format_id": "{id}", "width": {width}, "height": {height}, "vcodec": "{vcodec}", "acodec": "none"}}"#
        );
        let pick = |formats: &[String], c| {
            let info = parse_info(&format!(r#"{{"formats": [{}]}}"#, formats.join(","))).unwrap();
            recommended_video(&info.video, c).unwrap().id.clone()
        };
        let list = [f("4k", 3840, 2160, "av01"), f("av1", 1920, 1080, "av01"), f("avc", 1920, 1080, "avc1")];
        assert_eq!(pick(&list, Container::Mp4), "avc");
        assert_eq!(pick(&list, Container::Webm), "av1"); // H.264 obligaría a recodificar.
        assert_eq!(pick(&[f("vert", 1080, 1920, "avc1"), f("chico", 608, 1080, "avc1")], Container::Mp4), "vert");
        // H.264 solo en baja: mejor otro códec. Nada hasta 1080p: lo que haya.
        assert_eq!(pick(&[f("360", 640, 360, "avc1"), f("vp9", 1920, 1080, "vp9")], Container::Mp4), "vp9");
        assert_eq!(pick(&list[..1], Container::Mp4), "4k");
    }

    #[test]
    fn explains_errors() {
        let private = explain_error("[youtube] x: Private video. Sign in if you've been granted access");
        assert!(private.text.contains("no está disponible") && !private.can_update);
        let login = explain_error("Sign in to confirm your age. Use --cookies-from-browser or --cookies for the authentication");
        assert!(login.text.contains("iniciar sesión"));
        let unknown = explain_error("[youtube] x: Requested format is not available");
        assert!(unknown.can_update && unknown.detail.contains("Requested format"));
    }

    #[test]
    fn best_audio_prefers_copy_when_close() {
        let info = parse_info(SAMPLE).unwrap();
        assert_eq!(best_audio(&info.audio, AudioOut::M4a).unwrap().id, "140");
        assert_eq!(best_audio(&info.audio, AudioOut::Mp3).unwrap().id, "251");
    }

    #[test]
    fn labels_are_readable_and_unique() {
        let info = parse_info(SAMPLE).unwrap();
        assert_eq!(video_label(&info.video[2]), "360p · H.264 · 9,1 MB · ya trae audio");
        assert_eq!(audio_label(&info.audio[1]), "130 kbps · AAC · 1,9 MB");
        let mut twins = info.video.clone();
        twins[1] = twins[0].clone();
        twins[1].id = "999".into();
        let labels = unique_labels(&twins, video_label, |f| &f.id);
        assert!(labels[0].ends_with("#248") && labels[1].ends_with("#999"));
    }

    #[test]
    fn mp4_download_remuxes_and_keeps_url_last() {
        let info = parse_info(SAMPLE).unwrap();
        let cookies = Cookies::None;
        let target = Target::Video { format: Some(h264(&info)), container: Container::Mp4 };
        let a = download_args(&env(&cookies), "https://x.org/?a=1&b=2", Path::new(r"C:\out"), &target);
        assert!(a.windows(2).any(|w| w == ["-f", "137+ba[ext=m4a]/137+ba"]));
        assert!(a.windows(2).any(|w| w == ["--remux-video", "mp4"]));
        assert!(!a.contains(&"--recode-video".to_string()));
        assert_eq!(&a[a.len() - 2..], ["--", "https://x.org/?a=1&b=2"]);
        assert!(a.contains(&"--no-cache-dir".to_string()));
    }

    #[test]
    fn webm_with_h264_needs_recode() {
        let info = parse_info(SAMPLE).unwrap();
        let cookies = Cookies::None;
        let target = Target::Video { format: Some(h264(&info)), container: Container::Webm };
        assert!(target.needs_recode());
        let a = download_args(&env(&cookies), "https://x.org", Path::new("out"), &target);
        assert!(a.windows(2).any(|w| w == ["--recode-video", "webm"]));
        assert!(a.windows(2).any(|w| w == ["--merge-output-format", "mkv"]));
    }

    #[test]
    fn audio_download_extracts() {
        let info = parse_info(SAMPLE).unwrap();
        let cookies = Cookies::Browser("Firefox".into());
        let target = Target::Audio { format: Some(&info.audio[0]), output: AudioOut::Mp3 };
        let a = download_args(&env(&cookies), "https://x.org", Path::new("out"), &target);
        assert!(a.windows(4).any(|w| w == ["-f", "251", "-x", "--audio-format"]));
        assert!(a.windows(2).any(|w| w == ["--audio-quality", "0"]));
        assert!(a.windows(2).any(|w| w == ["--cookies-from-browser", "firefox"]));

        let original = Target::Audio { format: Some(&info.audio[0]), output: AudioOut::Original };
        assert_eq!(original.final_ext().as_deref(), Some("opus"));
    }

    #[test]
    fn analysis_has_no_ffmpeg_or_cookies_by_default() {
        let cookies = Cookies::None;
        let a = analysis_args(&env(&cookies), "https://x.org");
        assert!(!a.iter().any(|s| s == "--ffmpeg-location" || s.starts_with("--cookies")));
        assert!(a.contains(&"--dump-single-json".to_string()));
    }

    #[test]
    fn firefox_based_browsers_pass_profile_folder() {
        let cookies = Cookies::FirefoxProfiles(PathBuf::from(r"C:\Users\x\AppData\Roaming\zen\Profiles"));
        let a = analysis_args(&env(&cookies), "https://x.org");
        assert!(a.windows(2).any(|w| w == ["--cookies-from-browser", r"firefox:C:\Users\x\AppData\Roaming\zen\Profiles"]));
    }

    #[test]
    fn parses_progress_lines() {
        let p = parse_progress("[progreso] 512.0|NA|1024|256.5|2").unwrap();
        assert_eq!(p.fraction(), Some(0.5));
        assert_eq!(p.describe(), "50% · 256 B/s · quedan 0:02");
        assert!(parse_progress("[download] 50%").is_none());
        let unknown = parse_progress("[progreso] 2097152|NA|NA|NA|NA").unwrap();
        assert_eq!(unknown.describe(), "2,0 MB descargados");
    }

    #[test]
    fn summarizes_errors() {
        assert_eq!(error_summary("WARNING: x\nERROR: [youtube] abc: Sign in\n"), "[youtube] abc: Sign in");
        assert_eq!(error_summary(""), "yt-dlp no devolvió información.");
    }

    #[test]
    fn first_line_cleans_pasted_text() {
        assert_eq!(first_line("\r\n  https://x.org/a \r\notra"), Some("https://x.org/a"));
        assert_eq!(first_line(" \n "), None);
    }

    #[test]
    fn formats_numbers_in_spanish() {
        assert_eq!(format_bytes(1536), "2 KB");
        assert_eq!(format_bytes(257_000_000), "245,1 MB");
        assert_eq!(format_duration(3725.0), "1:02:05");
        assert_eq!(format_duration(42.0), "0:42");
    }
}
