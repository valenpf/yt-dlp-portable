// Sin ventana de consola en las compilaciones release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod runner;
mod settings;
mod tools;
mod ytdlp;

use eframe::egui;

fn main() {
    let data_dir = settings::data_dir();
    let prepared = std::fs::create_dir_all(data_dir.join("Downloads"))
        .and_then(|_| std::fs::create_dir_all(data_dir.join("tools")));

    // Usado por las pruebas: prepara la carpeta portable y sale.
    if std::env::args().nth(1).as_deref() == Some("--self-test") {
        std::process::exit(if prepared.is_ok() { 0 } else { 1 });
    }
    if let Err(e) = prepared {
        fatal(&format!(
            "No se pudo crear la carpeta de datos en\n{}\n\n{e}\n\nMové el programa a una carpeta con permiso de escritura.",
            data_dir.display()
        ));
        return;
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("YT-DLP Portable")
            .with_icon(icon())
            .with_inner_size([780.0, 760.0])
            .with_min_inner_size([680.0, 560.0]),
        ..Default::default()
    };
    if let Err(e) = eframe::run_native(
        "YT-DLP Portable",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(&cc.egui_ctx, data_dir)))),
    ) {
        fatal(&format!("No se pudo abrir la ventana: {e}"));
    }
}

/// Ícono de la ventana y la barra de tareas. El del archivo lo pone `build.rs`.
fn icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/icono.png")).unwrap_or_default()
}

fn fatal(message: &str) {
    rfd::MessageDialog::new()
        .set_title("YT-DLP Portable")
        .set_description(message)
        .set_level(rfd::MessageLevel::Error)
        .show();
}

#[cfg(test)]
mod tests {
    #[test]
    fn icon_decodes() {
        let icon = super::icon();
        assert_eq!((icon.width, icon.height), (256, 256));
    }
}
