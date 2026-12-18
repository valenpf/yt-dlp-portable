//! Descarga verificada de yt-dlp, FFmpeg y Deno.

use crate::runner::Envs;
use crate::ytdlp::format_bytes;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct ToolPaths {
    pub dir: PathBuf,
    pub yt_dlp: PathBuf,
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub deno: PathBuf,
    deno_cache: PathBuf,
}

impl ToolPaths {
    pub fn new(data_dir: &Path) -> Self {
        let dir = data_dir.join("tools");
        Self {
            yt_dlp: dir.join("yt-dlp.exe"),
            ffmpeg: dir.join("ffmpeg.exe"),
            ffprobe: dir.join("ffprobe.exe"),
            deno: dir.join("deno.exe"),
            deno_cache: data_dir.join("deno-cache"),
            dir,
        }
    }

    pub fn missing(&self) -> Vec<&'static str> {
        [
            ("yt-dlp", &self.yt_dlp),
            ("FFmpeg", &self.ffmpeg),
            ("ffprobe", &self.ffprobe),
            ("Deno", &self.deno),
        ]
        .into_iter()
        .filter(|(_, p)| !p.is_file())
        .map(|(name, _)| name)
        .collect()
    }

    /// Variables para que Deno guarde su caché en la carpeta portable.
    pub fn envs(&self) -> Envs {
        vec![
            ("DENO_DIR", self.deno_cache.clone().into_os_string()),
            ("DENO_NO_UPDATE_CHECK", "1".into()),
        ]
    }
}

pub enum InstallEvent {
    Status(String),
    Progress(Option<f32>),
    Done(Result<(), String>),
}

struct Package {
    repo: &'static str,
    release: &'static str,
    file: &'static str,
    names: &'static [&'static str],
}

const PACKAGES: [Package; 3] = [
    Package { repo: "yt-dlp/yt-dlp", release: "latest", file: "yt-dlp.exe", names: &["yt-dlp.exe"] },
    Package {
        repo: "denoland/deno",
        release: "latest",
        file: "deno-x86_64-pc-windows-msvc.zip",
        names: &["deno.exe"],
    },
    Package {
        repo: "FFmpeg-Builds/FFmpeg-Builds",
        release: "tags/latest",
        file: "ffmpeg-master-latest-win64-gpl.zip",
        names: &["ffmpeg.exe", "ffprobe.exe"],
    },
];

#[derive(Deserialize)]
struct Release {
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    size: u64,
    digest: Option<String>,
}

/// Descarga y verifica todo en una carpeta temporal; solo reemplaza las
/// herramientas si todos los paquetes llegaron bien.
pub fn install(paths: &ToolPaths, data_dir: &Path, only_yt_dlp: bool, report: &dyn Fn(InstallEvent)) -> Result<(), String> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let temp = data_dir.join(format!("tmp-{nanos}"));
    let result = install_into(&temp, paths, if only_yt_dlp { &PACKAGES[..1] } else { &PACKAGES }, report);
    let _ = fs::remove_dir_all(&temp);
    result
}

fn install_into(
    temp: &Path,
    paths: &ToolPaths,
    packages: &[Package],
    report: &dyn Fn(InstallEvent),
) -> Result<(), String> {
    fs::create_dir_all(temp).map_err(|e| format!("No se pudo crear la carpeta temporal: {e}"))?;
    let agent = agent();

    for pkg in packages {
        report(InstallEvent::Status(format!("Consultando {}…", pkg.repo)));
        report(InstallEvent::Progress(None));
        let api = format!("https://api.github.com/repos/{}/releases/{}", pkg.repo, pkg.release);
        let body = agent
            .get(&api)
            .header("Accept", "application/vnd.github+json")
            .call()
            .and_then(|r| r.into_body().read_to_string())
            .map_err(|e| format!("No se pudo consultar GitHub ({}): {e}", pkg.repo))?;
        let release: Release =
            serde_json::from_str(&body).map_err(|e| format!("Respuesta inesperada de GitHub: {e}"))?;
        let asset = release
            .assets
            .iter()
            .find(|a| a.name == pkg.file)
            .ok_or_else(|| format!("GitHub no tiene el archivo {}.", pkg.file))?;
        let expected = asset
            .digest
            .as_deref()
            .and_then(|d| d.strip_prefix("sha256:"))
            .filter(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()))
            .ok_or_else(|| format!("GitHub no publica el SHA-256 de {}.", pkg.file))?;

        let file = temp.join(pkg.file);
        let actual = download(&agent, asset, &file, report)?;
        if !actual.eq_ignore_ascii_case(expected) {
            return Err(format!("El SHA-256 de {} no coincide. No se instaló nada.", pkg.file));
        }
        if pkg.file.ends_with(".zip") {
            report(InstallEvent::Status(format!("Extrayendo {}…", pkg.file)));
            report(InstallEvent::Progress(None));
            extract(&file, pkg.names, temp).map_err(|e| format!("No se pudo extraer {}: {e}", pkg.file))?;
        }
    }

    fs::create_dir_all(&paths.dir).map_err(|e| format!("No se pudo crear la carpeta tools: {e}"))?;
    for pkg in packages {
        for name in pkg.names {
            fs::rename(temp.join(name), paths.dir.join(name))
                .map_err(|e| format!("No se pudo reemplazar {name}: {e}"))?;
        }
    }
    Ok(())
}

fn agent() -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .user_agent("YT-DLP-Portable")
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .build()
        .into()
}

/// Descarga calculando el SHA-256 al vuelo. Devuelve el hash en hexadecimal.
fn download(agent: &ureq::Agent, asset: &Asset, dest: &Path, report: &dyn Fn(InstallEvent)) -> Result<String, String> {
    let fail = |e: &dyn std::fmt::Display| format!("Falló la descarga de {}: {e}", asset.name);
    let response = agent.get(&asset.browser_download_url).call().map_err(|e| fail(&e))?;
    let mut reader = response.into_body().into_reader();
    let mut out = BufWriter::new(File::create(dest).map_err(|e| fail(&e))?);
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut done: u64 = 0;
    let mut last = Instant::now() - Duration::from_secs(1);

    loop {
        let n = reader.read(&mut buf).map_err(|e| fail(&e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n]).map_err(|e| fail(&e))?;
        done += n as u64;
        if last.elapsed() >= Duration::from_millis(150) {
            last = Instant::now();
            report(InstallEvent::Status(format!(
                "Descargando {}… {} de {}",
                asset.name,
                format_bytes(done),
                format_bytes(asset.size)
            )));
            report(InstallEvent::Progress(
                (asset.size > 0).then(|| (done as f32 / asset.size as f32).min(1.0)),
            ));
        }
    }
    out.flush().map_err(|e| fail(&e))?;
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn extract(zip_path: &Path, names: &[&str], dest: &Path) -> io::Result<()> {
    let mut archive = zip::ZipArchive::new(File::open(zip_path)?).map_err(io::Error::other)?;
    for name in names {
        let entry_name = archive
            .file_names()
            .filter_map(Result::ok)
            .find(|n| n.rsplit('/').next() == Some(*name))
            .map(|n| n.into_owned())
            .ok_or_else(|| io::Error::other(format!("falta {name} en el ZIP")))?;
        let mut entry = archive.by_name(&entry_name).map_err(io::Error::other)?;
        let mut out = File::create(dest.join(name))?;
        io::copy(&mut entry, &mut out)?;
    }
    Ok(())
}
