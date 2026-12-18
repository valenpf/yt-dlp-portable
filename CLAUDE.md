# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project

Spanish-language (Rioplatense, "vos" forms) GUI for yt-dlp on Windows 10/11 x64, shipped as a single portable native EXE written in Rust with egui/eframe 0.38 (glow renderer). All user-facing strings, messages and the README are in Spanish. It replaced an earlier PowerShell/WinForms version (see git history before the move to the repo root).

## Commands

Run from the repo root in PowerShell, not Git Bash: Git Bash's `/usr/bin/link` shadows MSVC's `link.exe`.

```powershell
cargo test                          # all tests
cargo test ytdlp::tests::parses     # a single test (name filter)
cargo build --release               # target\release\YT-DLP-Portable.exe
```

Linking needs the MSVC linker (Visual Studio Build Tools, C++ workload). Without it, `cargo +stable-x86_64-pc-windows-gnu check --all-targets` type-checks but can't link (the windows-rs crates need MinGW's `dlltool` + `as`). CI (`.github/workflows/windows.yml`, `windows-2022`) runs `cargo test --locked`, builds release, runs the EXE with `--self-test` (creates the data folder and exits) and uploads the EXE as artifact `YT-DLP-Portable-x64`.

`.cargo/config.toml` links the CRT statically (`+crt-static`), so the EXE needs no Visual C++ runtime. eframe is built with `default-features = false`: any eframe feature the app needs (e.g. `clipboard`) must be listed explicitly in `Cargo.toml`.

`build.rs` embeds `assets/icono.ico` and version info with `rc.exe`, only on MSVC targets. `assets/icono.png` (256 px) is the window/taskbar icon.

## Architecture

- `ytdlp.rs` is pure logic and holds most tests: parsing `--dump-single-json`, ranking formats, building yt-dlp arguments, parsing progress. Put behavior worth testing here and keep the UI thin.
- `settings.rs` covers the portable data dir (`YT-DLP Portable Data` next to the EXE) and `settings.json`. The download folder is stored relative when it is inside the data dir and absolute otherwise (ignored if it no longer exists). Cookies are never stored.
- `tools.rs` downloads yt-dlp, Deno and FFmpeg/ffprobe from GitHub releases and checks each against the API's `sha256:` digest. It replaces tools only after everything verifies. "Actualizar y reintentar" updates only yt-dlp. It uses ureq on native-tls/SChannel, deliberately not rustls, to avoid building aws-lc in C.
- `runner.rs` spawns tools with `CREATE_NO_WINDOW`, streams stdout/stderr lines over `mpsc`, and cancels with `taskkill /T /F` so ffmpeg children die too.
- `app.rs` is the UI. Background work (analysis, download, tool install) runs on threads that send results over channels and call `ctx.request_repaint()`. `App::poll` drains them each frame.

Design rules:

- **"Mejor calidad" uses our own ranking** (`best_video`/`best_audio`) rather than yt-dlp's selector, so the UI can warn before a re-encode. Video ranking follows yt-dlp's default sort: resolution, fps, HDR, then codec (`codec_rank`: AV1 > VP9 > H.265 > H.264), and bitrate only last. Bitrate is not comparable across codecs. Compatibility with the chosen container comes first.
- **"Recomendada" is the default** (`recommended_video`): up to 1080p, H.264 when available, for playback anywhere.
- **yt-dlp errors go through `explain_error`**, which says in Spanish what to do; the original goes to the log. Unknown errors offer updating yt-dlp.
- **Video is remuxed (`--remux-video`) unless `Target::needs_recode()`.** In that case it merges to MKV and uses `--recode-video`.
- **The URL always goes after `--`.** Progress comes from a custom `--progress-template` prefixed `[progreso] `.
- **Zen browser cookies** go through yt-dlp's Firefox support: `--cookies-from-browser firefox:%APPDATA%\zen\Profiles`.

## Conventions

- Never commit cookie files, `target/`, `tools/` or the data folder (see `.gitignore`).
- Before a release, manually test on Windows: first-run setup, one video and one audio download, and cancellation.
