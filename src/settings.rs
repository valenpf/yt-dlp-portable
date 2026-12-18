//! Carpeta de datos portable y preferencias.

use crate::ytdlp::{AudioOut, Container, Mode};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

pub const DATA_DIR_NAME: &str = "YT-DLP Portable Data";

/// `YT-DLP Portable Data`, al lado del ejecutable.
pub fn data_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
        .join(DATA_DIR_NAME)
}

/// `output` es relativa si está en la carpeta de datos, así sobrevive a mover la app. Nunca se guardan cookies.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub output: Option<String>,
    /// "Mejor calidad" en vez de "Recomendada".
    pub best_quality: bool,
    pub mode: Mode,
    pub container: Container,
    pub audio_output: AudioOut,
}

impl Settings {
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        fs::rename(tmp, path)
    }
}

/// Ruta de `path` relativa a `base`, si está adentro (sin distinguir mayúsculas).
pub fn relative_inside(base: &Path, path: &Path) -> Option<PathBuf> {
    let base = std::path::absolute(base).ok()?;
    let full = std::path::absolute(path).ok()?;
    let mut rest = full.components();
    for b in base.components() {
        let f = rest.next()?;
        let same = |c: Component| c.as_os_str().to_string_lossy().to_lowercase();
        if same(b) != same(f) {
            return None;
        }
    }
    let relative: PathBuf = rest.collect();
    relative
        .components()
        .all(|c| matches!(c, Component::Normal(_)))
        .then_some(relative)
}

/// Carpeta de descargas guardada. Una externa solo vale si todavía existe en esta PC.
pub fn resolve_output(base: &Path, saved: &str) -> Option<PathBuf> {
    let external = Path::new(saved);
    resolve_inside(base, saved).or_else(|| (external.is_absolute() && external.is_dir()).then(|| external.into()))
}

/// Inversa de [`relative_inside`]; rechaza rutas que salgan de `base`.
pub fn resolve_inside(base: &Path, relative: &str) -> Option<PathBuf> {
    let rel = Path::new(relative);
    rel.components()
        .all(|c| matches!(c, Component::Normal(_)))
        .then(|| base.join(rel))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths_stay_inside() {
        let base = Path::new(r"C:\Apps\Portable & 1\YT-DLP Portable Data");
        assert_eq!(
            relative_inside(base, Path::new(r"c:\apps\portable & 1\yt-dlp portable data\Downloads\Música")),
            Some(PathBuf::from(r"Downloads\Música"))
        );
        assert_eq!(relative_inside(base, base), Some(PathBuf::new()));
        assert_eq!(relative_inside(base, Path::new(r"C:\Users\x\Videos")), None);
        assert_eq!(relative_inside(base, Path::new(r"C:\Apps\Portable & 1")), None);
        assert_eq!(relative_inside(base, Path::new(r"C:\Apps\Portable & 1\YT-DLP Portable Data2")), None);
    }

    #[test]
    fn resolve_rejects_escapes() {
        let base = Path::new(r"C:\data");
        assert_eq!(resolve_inside(base, "Downloads"), Some(PathBuf::from(r"C:\data\Downloads")));
        assert_eq!(resolve_inside(base, r"..\afuera"), None);
        assert_eq!(resolve_inside(base, r"D:\otro"), None);
        assert_eq!(resolve_inside(base, r"\raiz"), None);
    }

    #[test]
    fn external_output_needs_to_exist() {
        let base = Path::new(r"C:\data");
        let temp = std::env::temp_dir();
        assert_eq!(resolve_output(base, temp.to_str().unwrap()), Some(temp.clone()));
        assert_eq!(resolve_output(base, temp.join("no-existe-ytp").to_str().unwrap()), None);
        assert_eq!(resolve_output(base, "Downloads"), Some(base.join("Downloads")));
        assert_eq!(resolve_output(base, r"..\afuera"), None);
    }

    #[test]
    fn settings_roundtrip_without_local_data() {
        let dir = std::env::temp_dir().join(format!("ytp-settings-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let s = Settings {
            output: Some("Downloads".into()),
            best_quality: true,
            mode: Mode::Audio,
            container: Container::Mkv,
            audio_output: AudioOut::Flac,
        };
        s.save(&path).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("cookie") && !text.contains(":\\"));
        assert_eq!(Settings::load(&path), s);
        fs::write(&path, "{roto").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        fs::remove_dir_all(dir).unwrap();
    }
}
