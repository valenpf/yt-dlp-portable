//! Interfaz egui. El trabajo pesado corre en hilos y avisa por canales.

use crate::runner::{self, ProcEvent, Running};
use crate::settings::{self, Settings};
use crate::tools::{self, InstallEvent, ToolPaths};
use crate::ytdlp::{
    self, AudioFormat, AudioOut, Container, Cookies, MediaInfo, Mode, Problem, Target, VideoFormat,
};
use eframe::egui::{self, Color32, RichText};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

const BROWSERS: [&str; 8] = ["Firefox", "Zen", "Chrome", "Edge", "Brave", "Opera", "Vivaldi", "Chromium"];
const LOG_LIMIT: usize = 200_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CookieSource {
    None,
    Browser(&'static str),
    File,
}

impl CookieSource {
    fn label(self) -> String {
        match self {
            CookieSource::None => "Sin cookies".into(),
            CookieSource::Browser(b) => format!("Desde {b}"),
            CookieSource::File => "Archivo cookies.txt".into(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
enum Quality {
    /// En video, compatible y hasta 1080p; en audio, la mejor.
    #[default]
    Recommended,
    Best,
    Format(String),
}

struct Ready {
    info: MediaInfo,
    video_labels: Vec<String>,
    audio_labels: Vec<String>,
}

enum Analysis {
    Idle,
    Running(Receiver<Result<MediaInfo, Problem>>),
    Ready(Box<Ready>),
    Failed(Problem),
}

struct Download {
    running: Running,
    progress: Option<f32>,
    detail: String,
    stage: Option<&'static str>,
    streams: u32,
    cancelled: bool,
}

enum Outcome {
    Ok(String),
    Err(Problem),
}

#[derive(Clone, Copy, PartialEq)]
enum Install {
    First,
    Update,
    /// Actualiza y repite lo que falló.
    Retry,
}

enum Dialog {
    None,
    AskInstall(Install),
    Installing { rx: Receiver<InstallEvent>, status: String, progress: Option<f32>, kind: Install },
    CookieHelp,
    ConfirmClose,
    Message { title: &'static str, text: String },
}

enum DialogAction {
    Close,
    StartInstall(Install),
    Quit,
}

pub struct App {
    data_dir: PathBuf,
    settings_path: PathBuf,
    tools: ToolPaths,
    missing: Vec<&'static str>,

    url: String,
    cookie_source: CookieSource,
    cookie_file: String,
    cookie_warning: Option<String>,
    analysis: Analysis,
    analysis_key: String,

    mode: Mode,
    container: Container,
    audio_output: AudioOut,
    video_choice: Quality,
    audio_choice: Quality,
    out_dir: String,

    download: Option<Download>,
    outcome: Option<Outcome>,
    log: String,
    dialog: Dialog,
    allow_close: bool,
}

impl App {
    pub fn new(ctx: &egui::Context, data_dir: PathBuf) -> Self {
        configure_style(ctx);
        let settings_path = data_dir.join("settings.json");
        let s = Settings::load(&settings_path);
        let out_dir = s
            .output
            .as_deref()
            .and_then(|rel| settings::resolve_output(&data_dir, rel))
            .unwrap_or_else(|| data_dir.join("Downloads"));
        let tools = ToolPaths::new(&data_dir);
        let missing = tools.missing();
        Self {
            dialog: if missing.is_empty() { Dialog::None } else { Dialog::AskInstall(Install::First) },
            missing,
            tools,
            settings_path,
            url: String::new(),
            cookie_source: CookieSource::None,
            cookie_file: String::new(),
            cookie_warning: None,
            analysis: Analysis::Idle,
            analysis_key: String::new(),
            mode: s.mode,
            container: s.container,
            audio_output: s.audio_output,
            video_choice: if s.best_quality { Quality::Best } else { Quality::Recommended },
            audio_choice: Quality::default(),
            out_dir: out_dir.display().to_string(),
            download: None,
            outcome: None,
            log: String::new(),
            allow_close: false,
            data_dir,
        }
    }

    // ---------- Estado ----------

    /// Si cambia el enlace o las cookies, el análisis anterior ya no vale.
    fn key(&self) -> String {
        format!("{}\n{:?}\n{}", self.url.trim(), self.cookie_source, self.cookie_file)
    }

    fn cookies(&self) -> Result<Cookies, String> {
        Ok(match self.cookie_source {
            CookieSource::None => Cookies::None,
            CookieSource::Browser("Zen") => {
                let profiles = std::env::var_os("APPDATA")
                    .map(|d| PathBuf::from(d).join("zen").join("Profiles"))
                    .filter(|p| p.is_dir())
                    .ok_or("No se encontraron perfiles de Zen en %APPDATA%\\zen.")?;
                Cookies::FirefoxProfiles(profiles)
            }
            CookieSource::Browser(b) => Cookies::Browser(b.into()),
            CookieSource::File => {
                let path = PathBuf::from(self.cookie_file.trim());
                if !path.is_file() {
                    return Err("Elegí un archivo cookies.txt que exista.".into());
                }
                Cookies::File(path)
            }
        })
    }

    fn env<'a>(&'a self, cookies: &'a Cookies) -> ytdlp::Env<'a> {
        ytdlp::Env {
            deno: self.tools.deno.is_file().then_some(self.tools.deno.as_path()),
            ffmpeg_dir: self.tools.ffmpeg.is_file().then_some(self.tools.dir.as_path()),
            cookies,
        }
    }

    fn save_settings(&self) {
        let out_dir = Path::new(self.out_dir.trim());
        let output = (!out_dir.as_os_str().is_empty())
            .then(|| settings::relative_inside(&self.data_dir, out_dir).unwrap_or_else(|| out_dir.into()));
        let _ = Settings {
            output: output.map(|p| p.display().to_string()),
            best_quality: self.video_choice == Quality::Best,
            mode: self.mode,
            container: self.container,
            audio_output: self.audio_output,
        }
        .save(&self.settings_path);
    }

    fn append_log(&mut self, line: &str) {
        self.log.push_str(line);
        self.log.push('\n');
        if self.log.len() > LOG_LIMIT {
            let cut = self.log.len() - LOG_LIMIT / 2;
            let cut = self.log[cut..].find('\n').map_or(cut, |i| cut + i + 1);
            self.log.drain(..cut);
        }
    }

    // ---------- Acciones ----------

    fn start_analysis(&mut self, ctx: &egui::Context) {
        let url = self.url.trim().to_string();
        self.outcome = None;
        self.analysis_key = self.key();
        if !is_valid_url(&url) {
            self.analysis = Analysis::Failed("Pegá un enlace que empiece con http:// o https://.".into());
            return;
        }
        if !self.tools.yt_dlp.is_file() {
            self.analysis = Analysis::Failed(missing_tools());
            return;
        }
        let cookies = match self.cookies() {
            Ok(c) => c,
            Err(e) => {
                self.analysis = Analysis::Failed(e.into());
                return;
            }
        };
        let args = ytdlp::analysis_args(&self.env(&cookies), &url);
        let (exe, cwd, envs) = (self.tools.yt_dlp.clone(), self.data_dir.clone(), self.tools.envs());
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = runner::capture(&exe, &args, &cwd, &envs)
                .map_err(|e| format!("No se pudo ejecutar yt-dlp: {e}").into())
                .and_then(|out| {
                    if out.success && !out.stdout.trim().is_empty() {
                        ytdlp::parse_info(&out.stdout).map_err(Problem::from)
                    } else {
                        Err(ytdlp::explain_error(&ytdlp::error_summary(&out.stderr)))
                    }
                });
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        self.analysis = Analysis::Running(rx);
    }

    fn start_download(&mut self, ctx: &egui::Context) {
        let Analysis::Ready(ready) = &self.analysis else { return };
        let out_dir = PathBuf::from(self.out_dir.trim());
        let check = || -> Result<Vec<String>, Problem> {
            if self.out_dir.trim().is_empty() {
                return Err("Elegí una carpeta de destino.".into());
            }
            if !self.tools.yt_dlp.is_file() || !self.tools.ffmpeg.is_file() {
                return Err(missing_tools());
            }
            std::fs::create_dir_all(&out_dir).map_err(|e| format!("No se pudo usar la carpeta: {e}"))?;
            let cookies = self.cookies()?;
            let target = target(self.mode, &ready.info, &self.video_choice, &self.audio_choice, self.container, self.audio_output);
            Ok(ytdlp::download_args(&self.env(&cookies), self.url.trim(), &out_dir, &target))
        };
        let args = match check() {
            Ok(a) => a,
            Err(e) => {
                self.outcome = Some(Outcome::Err(e));
                return;
            }
        };
        let repaint = ctx.clone();
        match runner::spawn_streaming(&self.tools.yt_dlp, &args, &self.data_dir, &self.tools.envs(), move || {
            repaint.request_repaint()
        }) {
            Ok(running) => {
                self.log.clear();
                self.outcome = None;
                self.download = Some(Download {
                    running,
                    progress: None,
                    detail: "Iniciando…".into(),
                    stage: None,
                    streams: 0,
                    cancelled: false,
                });
                self.save_settings();
            }
            Err(e) => self.outcome = Some(Outcome::Err(format!("No se pudo ejecutar yt-dlp: {e}").into())),
        }
    }

    fn cancel_download(&mut self) {
        if let Some(d) = &mut self.download {
            d.cancelled = true;
            runner::kill_tree(d.running.pid);
        }
    }

    fn start_install(&mut self, ctx: &egui::Context, kind: Install) {
        // FFmpeg pesa mucho y casi nunca es lo que falla.
        let only_yt_dlp = kind == Install::Retry && self.tools.missing().is_empty();
        let (tx, rx) = mpsc::channel();
        let (tools, data_dir, ctx) = (self.tools.clone(), self.data_dir.clone(), ctx.clone());
        std::thread::spawn(move || {
            let report = |event| {
                let _ = tx.send(event);
                ctx.request_repaint();
            };
            let result = tools::install(&tools, &data_dir, only_yt_dlp, &report);
            report(InstallEvent::Done(result));
        });
        self.dialog = Dialog::Installing { rx, status: "Preparando…".into(), progress: None, kind };
    }

    /// Reemplaza el enlace por el texto copiado y lo busca.
    fn paste_url(&mut self, ctx: &egui::Context) {
        let text = arboard::Clipboard::new().and_then(|mut c| c.get_text()).unwrap_or_default();
        match ytdlp::first_line(&text) {
            Some(line) => {
                self.url = line.to_string();
                self.start_analysis(ctx);
            }
            None => self.outcome = Some(Outcome::Err("No hay ningún texto copiado para pegar.".into())),
        }
    }

    fn pick_cookie_file(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Elegí el archivo cookies.txt")
            .add_filter("Texto", &["txt"])
            .pick_file()
        else {
            return;
        };
        let first = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| t.trim_start_matches('\u{feff}').lines().next().map(str::to_string))
            .unwrap_or_default();
        self.cookie_warning = (!first.starts_with("# Netscape HTTP Cookie File")
            && !first.starts_with("# HTTP Cookie File"))
        .then(|| "El archivo no parece estar en formato Netscape; yt-dlp podría rechazarlo.".into());
        self.cookie_file = path.display().to_string();
    }

    // ---------- Eventos de los hilos ----------

    fn poll(&mut self, ctx: &egui::Context) {
        if let Analysis::Running(rx) = &self.analysis {
            match rx.try_recv() {
                Ok(Ok(info)) => {
                    let video_labels = ytdlp::unique_labels(&info.video, ytdlp::video_label, |f| &f.id);
                    let audio_labels = ytdlp::unique_labels(&info.audio, ytdlp::audio_label, |f| &f.id);
                    // Los formatos puntuales son de cada video; la preferencia se mantiene.
                    for choice in [&mut self.video_choice, &mut self.audio_choice] {
                        if matches!(choice, Quality::Format(_)) {
                            *choice = Quality::Recommended;
                        }
                    }
                    self.analysis = Analysis::Ready(Box::new(Ready { info, video_labels, audio_labels }));
                }
                Ok(Err(e)) => {
                    self.append_log(&e.detail);
                    self.analysis = Analysis::Failed(e);
                }
                Err(TryRecvError::Disconnected) => {
                    self.analysis = Analysis::Failed("La búsqueda se interrumpió.".into())
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if matches!(self.analysis, Analysis::Ready(_) | Analysis::Failed(_))
            && self.download.is_none()
            && self.key() != self.analysis_key
        {
            self.analysis = Analysis::Idle;
        }

        let mut lines = Vec::new();
        let mut exit = None;
        if let Some(d) = &mut self.download {
            loop {
                match d.running.events.try_recv() {
                    Ok(ProcEvent::Line(line)) => {
                        if let Some(p) = ytdlp::parse_progress(&line) {
                            d.progress = p.fraction();
                            d.detail = p.describe();
                            continue;
                        }
                        if ytdlp::is_new_stream(&line) {
                            d.streams += 1;
                            d.stage = None;
                        }
                        if let Some(stage) = ytdlp::stage_of(&line) {
                            d.stage = Some(stage);
                        }
                        lines.push(line);
                    }
                    Ok(ProcEvent::Exited(code)) => {
                        exit = Some((code, d.cancelled));
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        exit = Some((None, d.cancelled));
                        break;
                    }
                }
            }
        }
        for line in lines {
            self.append_log(&line);
        }
        if let Some((code, cancelled)) = exit {
            self.download = None;
            self.outcome = Some(if cancelled {
                Outcome::Err("Descarga cancelada.".into())
            } else if code == Some(0) {
                Outcome::Ok("Descarga completa.".into())
            } else {
                let last = self.log.lines().rev().find_map(|l| l.strip_prefix("ERROR:")).map(str::trim);
                Outcome::Err(ytdlp::explain_error(last.unwrap_or_default()))
            });
            self.save_settings();
        }

        let mut finished = None;
        if let Dialog::Installing { rx, status, progress, kind } = &mut self.dialog {
            while let Ok(event) = rx.try_recv() {
                match event {
                    InstallEvent::Status(s) => *status = s,
                    InstallEvent::Progress(p) => *progress = p,
                    InstallEvent::Done(r) => finished = Some((r, *kind)),
                }
            }
        }
        if let Some((result, kind)) = finished {
            self.missing = self.tools.missing();
            let retry = result.is_ok() && kind == Install::Retry;
            self.dialog = match result {
                Ok(()) if kind == Install::Update => Dialog::Message {
                    title: "Herramientas actualizadas",
                    text: "Se instalaron las versiones actuales de yt-dlp, FFmpeg y Deno.".into(),
                },
                Ok(()) => Dialog::None,
                Err(text) => Dialog::Message { title: "No se pudieron preparar las herramientas", text },
            };
            if retry && matches!(self.analysis, Analysis::Ready(_)) {
                self.start_download(ctx);
            } else if retry {
                self.start_analysis(ctx);
            }
        }

        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            if self.download.is_some() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.dialog = Dialog::ConfirmClose;
            } else if matches!(self.dialog, Dialog::Installing { .. }) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
        }
    }

    // ---------- Interfaz ----------

    fn main_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let busy = self.download.is_some();
        let analyzing = matches!(self.analysis, Analysis::Running(_));
        let ok_color = if ui.visuals().dark_mode { Color32::from_rgb(110, 200, 130) } else { Color32::from_rgb(30, 130, 60) };
        let err_color = ui.visuals().error_fg_color;
        let warn_color = ui.visuals().warn_fg_color;
        let mut retry = false;

        ui.horizontal(|ui| {
            ui.heading("YT-DLP Portable");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !self.missing.is_empty() {
                    if ui.add_enabled(!busy, egui::Button::new("Instalar lo que falta")).clicked() {
                        self.dialog = Dialog::AskInstall(Install::First);
                    }
                    ui.label(RichText::new(format!("Faltan: {}", self.missing.join(", "))).color(err_color));
                }
            });
        });
        ui.add_space(6.0);

        section(ui, "Enlace", |ui| {
            ui.horizontal(|ui| {
                let button_width = 110.0;
                let paste_width = 80.0;
                let response = ui.add_enabled(
                    !busy,
                    egui::TextEdit::singleline(&mut self.url)
                        .hint_text("Pegá acá el enlace del video")
                        .desired_width(ui.available_width() - button_width - paste_width - 16.0),
                );
                let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let pasted = response.changed()
                    && ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_))));
                if ui
                    .add_enabled(!busy && !analyzing, egui::Button::new("Pegar").min_size(egui::vec2(paste_width, 0.0)))
                    .clicked()
                {
                    self.paste_url(&ctx);
                }
                let clicked = ui
                    .add_enabled(!busy && !analyzing, egui::Button::new("Buscar").min_size(egui::vec2(button_width, 0.0)))
                    .clicked();
                if (clicked || enter || pasted) && !busy && !analyzing {
                    self.start_analysis(&ctx);
                }
            });
            match &self.analysis {
                Analysis::Idle => {}
                Analysis::Running(_) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Buscando el video…");
                    });
                }
                Analysis::Failed(e) => {
                    retry |= problem_ui(ui, e);
                }
                Analysis::Ready(r) => {
                    ui.separator();
                    ui.label(RichText::new(&r.info.title).strong().size(16.0));
                    let mut meta = Vec::new();
                    if let Some(u) = &r.info.uploader {
                        meta.push(u.clone());
                    }
                    if let Some(d) = r.info.duration {
                        meta.push(ytdlp::format_duration(d));
                    }
                    if !meta.is_empty() {
                        ui.label(RichText::new(meta.join(" · ")).weak());
                    }
                }
            }
        });

        if let Analysis::Ready(ready) = &self.analysis {
            let info = &ready.info;
            section(ui, "Qué descargar", |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.mode, Mode::Video, "Video con audio");
                        ui.selectable_value(&mut self.mode, Mode::Audio, "Solo audio");
                    });
                    egui::Grid::new("opciones").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                        ui.label("Calidad");
                        match self.mode {
                            Mode::Video => {
                                let name = |f: Option<&VideoFormat>| f.map(|f| format!(" ({})", ytdlp::short_video(f))).unwrap_or_default();
                                let presets = [
                                    (Quality::Recommended, format!("Recomendada{}", name(ytdlp::recommended_video(&info.video, self.container)))),
                                    (Quality::Best, format!("Mejor calidad{}", name(ytdlp::best_video(&info.video, self.container)))),
                                ];
                                quality_combo(ui, "calidad_video", &mut self.video_choice, &presets, &info.video, &ready.video_labels, |f| &f.id);
                            }
                            Mode::Audio => {
                                let best = ytdlp::best_audio(&info.audio, self.audio_output);
                                let name = best.map(|f| format!(" ({})", ytdlp::short_audio(f))).unwrap_or_default();
                                let presets = [(Quality::Recommended, format!("Mejor calidad{name}"))];
                                quality_combo(ui, "calidad_audio", &mut self.audio_choice, &presets, &info.audio, &ready.audio_labels, |f| &f.id);
                            }
                        }
                        ui.end_row();

                        ui.label("Formato");
                        match self.mode {
                            Mode::Video => {
                                egui::ComboBox::from_id_salt("contenedor")
                                    .width(COMBO_WIDTH)
                                    .selected_text(self.container.label())
                                    .show_ui(ui, |ui| {
                                        for c in Container::ALL {
                                            ui.selectable_value(&mut self.container, c, c.label());
                                        }
                                    });
                            }
                            Mode::Audio => {
                                egui::ComboBox::from_id_salt("salida_audio")
                                    .width(COMBO_WIDTH)
                                    .selected_text(self.audio_output.label())
                                    .show_ui(ui, |ui| {
                                        for o in AudioOut::ALL {
                                            ui.selectable_value(&mut self.audio_output, o, o.label());
                                        }
                                    });
                            }
                        }
                        ui.end_row();
                    });

                    let t = target(self.mode, info, &self.video_choice, &self.audio_choice, self.container, self.audio_output);
                    if let (hint, true) = hint_for(&t, info) {
                        ui.label(RichText::new(hint).color(warn_color));
                    }
                });
            });
        }

        section(ui, "Guardar en", |ui| {
            ui.horizontal(|ui| {
                let response = ui.add_enabled(
                    !busy,
                    egui::TextEdit::singleline(&mut self.out_dir).desired_width(ui.available_width() - 190.0),
                );
                if response.lost_focus() {
                    self.save_settings();
                }
                if ui.add_enabled(!busy, egui::Button::new("Elegir…")).clicked() {
                    if let Some(dir) = rfd::FileDialog::new()
                        .set_title("Elegí la carpeta de descargas")
                        .set_directory(self.out_dir.trim())
                        .pick_folder()
                    {
                        self.out_dir = dir.display().to_string();
                        self.save_settings();
                    }
                }
                if ui.button("Abrir").clicked() {
                    let dir = self.out_dir.trim().to_string();
                    if std::fs::create_dir_all(&dir).is_ok() {
                        runner::open(&dir);
                    }
                }
            });
        });

        ui.add_space(4.0);
        let can_download = matches!(self.analysis, Analysis::Ready(_)) && !busy;
        ui.horizontal(|ui| {
            if busy {
                if ui.add(egui::Button::new("Cancelar").min_size(egui::vec2(160.0, 38.0))).clicked() {
                    self.cancel_download();
                }
            } else {
                let accent = ui.visuals().selection.bg_fill;
                let button = egui::Button::new(RichText::new("Descargar").strong().size(17.0).color(Color32::WHITE))
                    .fill(accent)
                    .min_size(egui::vec2(200.0, 38.0));
                if ui.add_enabled(can_download, button).clicked() {
                    self.start_download(&ctx);
                }
                if !can_download && !analyzing {
                    let next = if self.url.trim().is_empty() { "Primero pegá un enlace." } else { "Ahora tocá «Buscar»." };
                    ui.label(RichText::new(next).weak());
                }
            }
        });

        if let Some(d) = &self.download {
            let text = match d.stage {
                Some(stage) => stage.to_string(),
                None if d.streams > 1 => format!("Pista {} · {}", d.streams, d.detail),
                None => d.detail.clone(),
            };
            let bar = match (d.stage, d.progress) {
                (None, Some(p)) => egui::ProgressBar::new(p),
                _ => egui::ProgressBar::new(0.0).animate(true),
            };
            ui.add(bar.text(text).desired_height(24.0));
        }
        match &self.outcome {
            Some(Outcome::Ok(m)) => {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(m).color(ok_color).strong());
                    if ui.button("Abrir carpeta").clicked() {
                        runner::open(self.out_dir.trim());
                    }
                });
            }
            Some(Outcome::Err(e)) => {
                retry |= problem_ui(ui, e);
            }
            None => {}
        }

        ui.add_space(6.0);
        // Abiertas en las pruebas para comprobar que tampoco se cortan.
        egui::CollapsingHeader::new("Opciones avanzadas").default_open(cfg!(test)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Cookies");
                ui.add_enabled_ui(!busy, |ui| {
                    egui::ComboBox::from_id_salt("cookies")
                        .selected_text(self.cookie_source.label())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.cookie_source, CookieSource::None, CookieSource::None.label());
                            for b in BROWSERS {
                                let source = CookieSource::Browser(b);
                                ui.selectable_value(&mut self.cookie_source, source, source.label());
                            }
                            ui.selectable_value(&mut self.cookie_source, CookieSource::File, CookieSource::File.label());
                        });
                });
                if ui.link("¿Cuándo hacen falta?").clicked() {
                    self.dialog = Dialog::CookieHelp;
                }
            });
            if self.cookie_source == CookieSource::File {
                ui.horizontal(|ui| {
                    if ui.add_enabled(!busy, egui::Button::new("Elegir archivo…")).clicked() {
                        self.pick_cookie_file();
                    }
                    let name = Path::new(&self.cookie_file)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "Ningún archivo elegido".into());
                    ui.add(egui::Label::new(RichText::new(name).weak()).truncate());
                });
                if let Some(w) = &self.cookie_warning {
                    ui.label(RichText::new(w).color(warn_color));
                }
            }
            if let Analysis::Ready(ready) = &self.analysis {
                let t = target(self.mode, &ready.info, &self.video_choice, &self.audio_choice, self.container, self.audio_output);
                if let (hint, false) = hint_for(&t, &ready.info) {
                    ui.label(RichText::new(hint).weak());
                }
            }
            if ui.add_enabled(!busy, egui::Button::new("Actualizar herramientas")).clicked() {
                self.dialog = Dialog::AskInstall(Install::Update);
            }
            ui.label("Registro de yt-dlp");
            egui::ScrollArea::vertical()
                .id_salt("registro")
                .max_height(220.0)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.log.as_str())
                            .font(egui::TextStyle::Monospace)
                            .desired_width(f32::INFINITY)
                            .desired_rows(6),
                    );
                });
        });

        if retry {
            self.start_install(&ctx, Install::Retry);
        }
    }

    fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        egui::CentralPanel::default_margins().show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                // `set_max_width` también agranda: sin el mínimo, el contenido se sale de la ventana.
                ui.set_max_width(ui.available_width().min(MAX_CONTENT_WIDTH));
                self.main_ui(ui);
            });
        });
        self.dialogs(&ctx);
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let mut action = None;
        let modal = |ui_fn: &mut dyn FnMut(&mut egui::Ui)| {
            egui::Modal::new(egui::Id::unique("dialogo")).show(ctx, |ui| {
                ui.set_width(480.0);
                ui_fn(ui);
            });
        };
        match &self.dialog {
            Dialog::None => {}
            Dialog::AskInstall(kind) => {
                let kind = *kind;
                let update = kind == Install::Update;
                modal(&mut |ui| {
                    ui.heading(if update { "Actualizar herramientas" } else { "Preparación inicial" });
                    ui.label(if update {
                        "Se descargan las versiones actuales de yt-dlp, FFmpeg y Deno y reemplazan las copias locales."
                    } else {
                        "Para funcionar hacen falta yt-dlp, FFmpeg y Deno. Se descargan desde sus publicaciones oficiales en GitHub y se verifica el SHA-256 de cada archivo. FFmpeg es lo más pesado: en total puede superar 200 MB."
                    });
                    ui.label(RichText::new(format!("Se guardan en {}", self.tools.dir.display())).weak());
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button(RichText::new("Descargar").strong()).clicked() {
                            action = Some(DialogAction::StartInstall(kind));
                        }
                        if ui.button(if update { "Cancelar" } else { "Ahora no" }).clicked() {
                            action = Some(DialogAction::Close);
                        }
                    });
                });
            }
            Dialog::Installing { status, progress, .. } => {
                modal(&mut |ui| {
                    ui.heading("Preparando herramientas");
                    ui.label(status.as_str());
                    let bar = match progress {
                        Some(p) => egui::ProgressBar::new(*p).show_percentage(),
                        None => egui::ProgressBar::new(0.0).animate(true),
                    };
                    ui.add(bar);
                    ui.label(RichText::new("No cierres la aplicación mientras tanto.").weak());
                });
            }
            Dialog::CookieHelp => {
                modal(&mut |ui| {
                    ui.heading("Cookies");
                    ui.label("Solo hacen falta si el sitio pide iniciar sesión (videos privados, con restricción de edad, para miembros, etc.).");
                    ui.add_space(4.0);
                    ui.label(RichText::new("Desde el navegador").strong());
                    ui.label("Elegí el navegador donde tenés la sesión iniciada. Firefox y Zen funcionan bien. En Windows, Chrome y Edge suelen fallar porque cifran las cookies: si pasa, usá Firefox, Zen o un archivo cookies.txt.");
                    ui.label(RichText::new("Con cookies.txt").strong());
                    ui.label("Iniciá sesión en el sitio, exportá las cookies en formato Netscape con una extensión y elegí el archivo. Para Chrome usá «Get cookies.txt LOCALLY» (no la extensión vieja «Get cookies.txt», que fue reportada como malware). Para Firefox, «cookies.txt».");
                    ui.label(RichText::new("El archivo da acceso a tu sesión: no lo compartas ni lo subas a ningún lado. La app no lo copia ni lo recuerda.").color(ui.visuals().warn_fg_color));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("Extensión para Chrome").clicked() {
                            runner::open("https://chromewebstore.google.com/detail/get-cookiestxt-locally/cclelndahbckbenkjhflpdbgdldlbecc");
                        }
                        if ui.button("Extensión para Firefox").clicked() {
                            runner::open("https://addons.mozilla.org/firefox/addon/cookies-txt/");
                        }
                        if ui.button("Cerrar").clicked() {
                            action = Some(DialogAction::Close);
                        }
                    });
                });
            }
            Dialog::ConfirmClose => {
                modal(&mut |ui| {
                    ui.heading("Hay una descarga en curso");
                    ui.label("Si cerrás ahora se cancela y queda un archivo a medias.");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("Cerrar y cancelar").clicked() {
                            action = Some(DialogAction::Quit);
                        }
                        if ui.button(RichText::new("Seguir descargando").strong()).clicked() {
                            action = Some(DialogAction::Close);
                        }
                    });
                });
            }
            Dialog::Message { title, text } => {
                modal(&mut |ui| {
                    ui.heading(*title);
                    ui.label(text.as_str());
                    ui.add_space(6.0);
                    if ui.button("Aceptar").clicked() {
                        action = Some(DialogAction::Close);
                    }
                });
            }
        }

        match action {
            Some(DialogAction::Close) => self.dialog = Dialog::None,
            Some(DialogAction::StartInstall(kind)) => self.start_install(ctx, kind),
            Some(DialogAction::Quit) => {
                self.cancel_download();
                self.allow_close = true;
                self.dialog = Dialog::None;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            None => {}
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll(&ctx);
        self.draw(ui);
        if self.download.is_some() || matches!(self.analysis, Analysis::Running(_)) {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.cancel_download();
        self.save_settings();
    }
}

const COMBO_WIDTH: f32 = 420.0;
const MAX_CONTENT_WIDTH: f32 = 900.0;

fn configure_style(ctx: &egui::Context) {
    use egui::{FontId, TextStyle};
    ctx.all_styles_mut(|style| {
        style.text_styles.insert(TextStyle::Heading, FontId::proportional(22.0));
        style.text_styles.insert(TextStyle::Body, FontId::proportional(15.0));
        style.text_styles.insert(TextStyle::Button, FontId::proportional(15.0));
        style.text_styles.insert(TextStyle::Small, FontId::proportional(12.0));
        style.text_styles.insert(TextStyle::Monospace, FontId::monospace(13.0));
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 5.0);
        style.spacing.interact_size.y = 28.0;
    });
}

fn section(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::group(ui.style())
        .inner_margin(12.0)
        .corner_radius(8.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).strong().size(16.0));
            add(ui);
        });
    ui.add_space(8.0);
}

fn missing_tools() -> Problem {
    Problem { can_update: true, ..Problem::from("Faltan programas que la app necesita.") }
}

/// Muestra el error. Devuelve `true` si se pidió actualizar y reintentar.
fn problem_ui(ui: &mut egui::Ui, problem: &Problem) -> bool {
    ui.label(RichText::new(&problem.text).color(ui.visuals().error_fg_color));
    problem.can_update && ui.button("Actualizar y reintentar").clicked()
}

/// Combo con las opciones generales arriba y los formatos debajo.
fn quality_combo<T>(
    ui: &mut egui::Ui,
    id: &str,
    choice: &mut Quality,
    presets: &[(Quality, String)],
    items: &[T],
    labels: &[String],
    id_of: impl Fn(&T) -> &str,
) {
    let formats = items.iter().zip(labels).map(|(f, l)| (Quality::Format(id_of(f).into()), l.clone()));
    let options: Vec<_> = presets.iter().cloned().chain(formats).collect();
    let selected = options.iter().find(|(q, _)| q == choice).unwrap_or(&options[0]).1.clone();
    egui::ComboBox::from_id_salt(id)
        .width(COMBO_WIDTH)
        .selected_text(selected)
        .show_ui(ui, |ui| {
            for (quality, label) in options {
                ui.selectable_value(choice, quality, label);
            }
        });
}

fn target<'a>(
    mode: Mode,
    info: &'a MediaInfo,
    video_choice: &Quality,
    audio_choice: &Quality,
    container: Container,
    audio_output: AudioOut,
) -> Target<'a> {
    match mode {
        Mode::Video => Target::Video {
            format: pick(&info.video, video_choice, |f: &VideoFormat| &f.id)
                .or_else(|| match video_choice {
                    Quality::Recommended => ytdlp::recommended_video(&info.video, container),
                    _ => ytdlp::best_video(&info.video, container),
                }),
            container,
        },
        Mode::Audio => Target::Audio {
            format: pick(&info.audio, audio_choice, |f: &AudioFormat| &f.id)
                .or_else(|| ytdlp::best_audio(&info.audio, audio_output)),
            output: audio_output,
        },
    }
}

fn pick<'a, T>(items: &'a [T], choice: &Quality, id_of: impl Fn(&T) -> &str) -> Option<&'a T> {
    let Quality::Format(c) = choice else { return None };
    items.iter().find(|f| id_of(f) == c)
}

/// Explicación de lo que va a pasar con el formato elegido. El bool indica advertencia.
fn hint_for(t: &Target, info: &MediaInfo) -> (String, bool) {
    match t {
        Target::Video { format: None, .. } => {
            ("No se pudieron listar las calidades; se baja la mejor disponible.".into(), false)
        }
        Target::Video { container, .. } if t.needs_recode() => (
            format!(
                "Este formato no entra en {} tal cual: hay que recodificarlo, tarda bastante y pierde algo de calidad. Con MKV se evita.",
                container.ext().to_uppercase()
            ),
            true,
        ),
        Target::Video { format: Some(f), .. } if ytdlp::codec_name(&f.vcodec) == "AV1" => (
            "Este video viene en AV1: puede no abrirse en algunos reproductores o trabarse en PCs de antes de 2020. VLC lo reproduce bien.".into(),
            true,
        ),
        Target::Video { .. } => ("Se guarda sin recodificar: misma calidad que la fuente.".into(), false),
        Target::Audio { format: None, .. } if info.audio.is_empty() => {
            ("No hay una pista de audio separada; se extrae del video.".into(), false)
        }
        Target::Audio { format: None, .. } => ("Se usa la mejor pista de audio disponible.".into(), false),
        Target::Audio { format: Some(f), output } => {
            let source = ytdlp::codec_name(&f.acodec);
            if output.copies(&f.acodec) {
                (format!("Se copia el audio {source} tal cual, sin convertir."), false)
            } else if output.is_lossy() {
                (format!("Se convierte de {source} a {}. Convertir no mejora la calidad de la fuente.", output.label()), false)
            } else {
                (format!("La fuente es {source}: {} da un archivo más grande, pero suena igual.", output.label()), false)
            }
        }
    }
}

fn is_valid_url(url: &str) -> bool {
    (url.starts_with("http://") || url.starts_with("https://"))
        && url.len() > 8
        && !url.chars().any(char::is_whitespace)
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO: &str = r#"{"title": "Un título bastante largo para comprobar que se parte en varias líneas y no empuja los botones fuera de la ventana", "uploader": "Canal", "duration": 754,
        "formats": [
            {"format_id": "140", "vcodec": "none", "acodec": "mp4a.40.2", "abr": 129.5, "ext": "m4a", "filesize": 12000000},
            {"format_id": "399", "vcodec": "av01.0.09M.08", "acodec": "none", "height": 1080, "fps": 60, "ext": "mp4", "filesize": 187700000},
            {"format_id": "299", "vcodec": "avc1.64002a", "acodec": "none", "height": 1080, "fps": 60, "ext": "mp4", "filesize": 351400000}
        ]}"#;

    fn ready() -> Analysis {
        let info = ytdlp::parse_info(INFO).unwrap();
        Analysis::Ready(Box::new(Ready {
            video_labels: ytdlp::unique_labels(&info.video, ytdlp::video_label, |f| &f.id),
            audio_labels: ytdlp::unique_labels(&info.audio, ytdlp::audio_label, |f| &f.id),
            info,
        }))
    }

    fn downloading() -> Download {
        Download {
            running: Running { pid: 0, events: mpsc::channel().1 },
            progress: Some(0.45),
            detail: "45% · 3,2 MB/s · quedan 0:42".into(),
            stage: None,
            streams: 1,
            cancelled: false,
        }
    }

    /// Estados representativos de la ventana.
    fn scenes() -> Vec<(&'static str, fn(&mut App))> {
        vec![
            ("inicio", |_| {}),
            ("faltan", |a| a.missing = vec!["yt-dlp", "FFmpeg", "ffprobe", "Deno"]),
            ("cookies", |a| {
                a.cookie_source = CookieSource::File;
                a.cookie_file = format!("C:\\x\\{}.txt", "cookies_exportadas_".repeat(12));
                a.cookie_warning = Some("El archivo no parece estar en formato Netscape; yt-dlp podría rechazarlo.".into());
            }),
            ("video", |a| a.analysis = ready()),
            ("recodificar", |a| {
                a.analysis = ready();
                a.container = Container::Webm;
                a.video_choice = Quality::Format("299".into());
            }),
            ("audio", |a| {
                a.analysis = ready();
                a.mode = Mode::Audio;
            }),
            ("descargando", |a| {
                a.analysis = ready();
                a.download = Some(downloading());
            }),
            ("mejor", |a| {
                a.analysis = ready();
                a.video_choice = Quality::Best;
            }),
            ("error", |a| {
                a.url = "https://example.org".into();
                a.analysis = Analysis::Failed(ytdlp::explain_error("algo cambió"));
            }),
            ("instalar", |a| a.dialog = Dialog::AskInstall(Install::First)),
            ("ayuda", |a| a.dialog = Dialog::CookieHelp),
        ]
    }

    fn render(setup: fn(&mut App), width: f32, height: f32) -> (egui::Context, egui::FullOutput) {
        let ctx = egui::Context::default();
        let mut app = App::new(&ctx, PathBuf::from(r"C:\Users\Alguien\Documents\YT-DLP Portable Data"));
        app.missing.clear();
        app.dialog = Dialog::None;
        setup(&mut app);
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height))),
            ..Default::default()
        };
        // Varios cuadros: egui ajusta tamaños y posiciones después del primero.
        for i in 0..8 {
            let mut raw = input();
            raw.time = Some(i as f64);
            let mut out = ctx.run_ui(raw, |ui| app.draw(ui));
            out.textures_delta.clear(); // No hay pantalla que las use.
            if i == 7 {
                return (ctx, out);
            }
        }
        unreachable!()
    }

    #[test]
    fn nothing_is_cut_off() {
        for (name, setup) in scenes() {
            for width in [680.0, 780.0, 1400.0] {
                let (_, out) = render(setup, width, 760.0);
                let mut texts = 0;
                for clipped in &out.shapes {
                    if let egui::Shape::Text(t) = &clipped.shape {
                        if t.galley.text().trim().is_empty() {
                            continue;
                        }
                        let r = t.visual_bounding_rect();
                        texts += 1;
                        assert!(
                            r.left() >= 0.0 && r.right() <= width && r.right() <= clipped.clip_rect.right() + 1.0,
                            "«{}» se corta en la escena {name} a {width} px: {r:?}",
                            t.galley.text()
                        );
                    }
                }
                assert!(texts > 5, "la escena {name} no dibujó nada");
            }
        }
    }
}
