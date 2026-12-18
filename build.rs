//! Incrusta el ícono y los datos de versión en el exe.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icono.ico");
    // Necesita `rc.exe`, que viene con las herramientas de MSVC. El toolchain GNU
    // solo se usa para chequear el código, así que ahí se omite.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        winresource::WindowsResource::new()
            .set_icon("assets/icono.ico")
            .set("ProductName", "YT-DLP Portable")
            .set("FileDescription", "YT-DLP Portable")
            .compile()
            .expect("no se pudo incrustar el ícono");
    }
}
