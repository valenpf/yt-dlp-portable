//! Ejecutar las herramientas sin abrir ventanas de consola.

use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub type Envs = Vec<(&'static str, OsString)>;

fn command(exe: &Path, args: &[String], cwd: &Path, envs: &Envs) -> Command {
    let mut c = Command::new(exe);
    c.args(args).current_dir(cwd).stdin(Stdio::null());
    for (k, v) in envs {
        c.env(k, v);
    }
    #[cfg(windows)]
    c.creation_flags(CREATE_NO_WINDOW);
    c
}

pub struct Captured {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

/// Ejecuta y espera. Llamar desde un hilo aparte.
pub fn capture(exe: &Path, args: &[String], cwd: &Path, envs: &Envs) -> io::Result<Captured> {
    let out = command(exe, args, cwd, envs).output()?;
    Ok(Captured {
        success: out.status.success(),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    })
}

pub enum ProcEvent {
    Line(String),
    Exited(Option<i32>),
}

pub struct Running {
    pub pid: u32,
    pub events: Receiver<ProcEvent>,
}

/// Lanza el proceso y manda cada línea de stdout y stderr por el canal.
/// `notify` se llama tras cada evento para que la interfaz se redibuje.
pub fn spawn_streaming(
    exe: &Path,
    args: &[String],
    cwd: &Path,
    envs: &Envs,
    notify: impl Fn() + Send + Sync + 'static,
) -> io::Result<Running> {
    let mut child = command(exe, args, cwd, envs)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let pid = child.id();
    let notify = std::sync::Arc::new(notify);
    let (tx, rx) = mpsc::channel();

    let readers: Vec<_> = [
        child.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>),
        child.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .flatten()
    .map(|stream| {
        let tx = tx.clone();
        let notify = notify.clone();
        thread::spawn(move || read_lines(stream, &tx, &*notify))
    })
    .collect();

    thread::spawn(move || {
        for r in readers {
            let _ = r.join();
        }
        let code = child.wait().ok().and_then(|s| s.code());
        let _ = tx.send(ProcEvent::Exited(code));
        notify();
    });

    Ok(Running { pid, events: rx })
}

fn read_lines(stream: Box<dyn Read + Send>, tx: &Sender<ProcEvent>, notify: &(dyn Fn() + Send + Sync)) {
    let mut reader = BufReader::new(stream);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let line = String::from_utf8_lossy(&buf).trim_end().to_string();
                if !line.is_empty() && tx.send(ProcEvent::Line(line)).is_err() {
                    break;
                }
                notify();
            }
        }
    }
}

/// Termina el proceso y sus hijos (ffmpeg incluido).
pub fn kill_tree(pid: u32) {
    let mut c = Command::new("taskkill");
    c.args(["/PID", &pid.to_string(), "/T", "/F"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    c.creation_flags(CREATE_NO_WINDOW);
    let _ = c.status();
}

/// Abre una carpeta o un enlace con el programa predeterminado de Windows.
pub fn open(target: &str) {
    let _ = Command::new("explorer.exe").arg(target).spawn();
}
