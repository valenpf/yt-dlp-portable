# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project

Spanish-language (Rioplatense, "vos" forms) WinForms GUI for yt-dlp on Windows 10/11 x64, shipped as a single portable EXE. Targets **Windows PowerShell 5.1 and .NET Framework 4.8 only** — no PowerShell 7 syntax (`??`, `?.`, ternary, `&&`), no Python. All user-facing strings, messages and the README are in Spanish.

## Commands

Run from the repo root in Windows PowerShell 5.1 (`powershell.exe`, not `pwsh`):

```powershell
.\build.ps1          # compiles dist\YT-DLP-Portable.exe with the framework's csc.exe
.\tests\check.ps1    # requires a fresh build; runs offline, no downloads
```

There is no test framework or single-test runner: `tests/check.ps1` is one script of sequential `throw`-on-failure assertions. CI (`.github/workflows/windows.yml`) runs exactly these two commands on `windows-2022` and uploads the EXE as an artifact.

`build.ps1` must be re-run after any change to `src/app.ps1`, because the script is embedded into the EXE as a resource and the launch tests run the EXE.

## Architecture

- `src/Launcher.cs` — tiny C# host. Reads the embedded `app.ps1` resource, opens an STA runspace on the current thread, and invokes the script with `-DataDir "<exe dir>\YT-DLP Portable Data"` and `-SelfTest`. The `--self-test` argument makes the EXE build the UI and exit without showing it (errors go to stderr instead of a MessageBox).
- `src/app.ps1` — the entire application (~1200 lines, single file): tool bootstrap, yt-dlp argument building, WinForms layout and event handlers. It is a script, not a module; functions and controls are script-scoped globals. It ends with `if ($SelfTest) { return }` right after the form is built, so everything above that point runs in tests and everything below (load settings, tool install prompt, `ShowDialog`) does not.
- `tests/check.ps1` — copies the EXE to a temp path with `&` and non-ASCII characters, launches it with `--self-test`, moves the folder and relaunches (portability), then **dot-sources `src/app.ps1` with `-SelfTest $true`** and calls its functions/controls directly (`Get-RelativeOutput`, `Get-CommonArgs`, `Run-Capture`, `Populate-Formats`, `Save-Settings`, `$cmbVideoFormat`, etc.). Renaming those functions or controls breaks the tests.

Key design points in `app.ps1`:

- **Portable data dir**: everything lives under `YT-DLP Portable Data` next to the EXE (`tools\`, `Downloads\`, `settings.json`, `deno-cache` via `DENO_DIR`). `settings.json` stores only paths *relative* to the data dir (`Get-RelativeOutput`); external folders and cookie choices are deliberately not persisted, and the test asserts the file contains no `cookies` or drive-letter paths.
- **Tool install** (`Install-Tools`): downloads yt-dlp, Deno and FFmpeg (ffmpeg+ffprobe) from GitHub releases after user confirmation, and verifies each asset against the SHA-256 `digest` from the GitHub API before extracting. The "Actualizar" button forces reinstall of tools only.
- **Process launching**: `Start-Tool` builds a `ProcessStartInfo` with arguments escaped by `Quote-WindowsArg` (MSVCRT rules), UTF-8 redirected stdout/stderr. `Get-CommonArgs` adds isolation flags (`--ignore-config`, `--no-plugin-dirs`, `--no-cache-dir`, `--no-remote-components`, `--no-playlist`), Deno/FFmpeg locations and cookie args. The URL is always passed after `--`.
- **Async download**: `Start-Download` starts yt-dlp and a 500 ms `System.Windows.Forms.Timer` polls `ReadLineAsync` on both streams to append the log and parse `[download] NN%` progress; the UI thread never blocks. Cancel/close kills the process tree with `taskkill /T /F`.
- **Analysis**: `Populate-Formats` splits yt-dlp's JSON `formats` into video (`$script:VideoMap`) and audio-only (`$script:AudioMap`) choices; video-only formats get `+bestaudio` at download time. WebM output merges via MKV then recodes.

## Rust rewrite (`rust/`)

In-progress native rewrite with egui/eframe 0.38 (glow renderer). Same data-folder layout, tool sources and SHA-256 checks as the PowerShell app; both coexist until the Rust one replaces it.

```powershell
cd rust
cargo test                          # all tests
cargo test ytdlp::tests::parses     # a single test (name filter)
cargo build --release               # target\release\YT-DLP-Portable.exe
```

Needs the MSVC linker (Visual Studio Build Tools, C++ workload). Without it, `cargo +stable-x86_64-pc-windows-gnu check --all-targets` type-checks but can't link (the windows-rs crates need MinGW's `dlltool` + `as`). Running cargo from Git Bash fails because its `/usr/bin/link` shadows MSVC's `link.exe`: use PowerShell. CI job `rust` builds with MSVC and runs `--self-test`.

Layout: `ytdlp.rs` is pure logic (JSON parsing, format ranking, yt-dlp argument building, progress parsing) and holds most tests; `settings.rs` is the portable data dir + relative-path settings; `tools.rs` downloads/verifies tools (ureq on native-tls/SChannel, deliberately not rustls to avoid building aws-lc in C); `runner.rs` spawns tools with `CREATE_NO_WINDOW` and streams lines over channels; `app.rs` is the UI. Background work runs on threads that send results over `mpsc` and call `ctx.request_repaint()`; the UI polls in `App::poll`. Keep the UI layer thin and put behavior worth testing in `ytdlp.rs`.

Design rules carried over: "Mejor calidad" is resolved by our own ranking (`best_video`/`best_audio`) rather than yt-dlp's selector, so the UI can warn before a re-encode; video uses `--remux-video` unless `Target::needs_recode()`; the URL always goes after `--`; progress comes from a custom `--progress-template` prefixed `[progreso] `.

## Conventions

- `*.ps1` files are CRLF (`.gitattributes`). `src/app.ps1` is UTF-8 **with BOM** — keep the BOM, PowerShell 5.1 misreads non-ASCII Spanish text without it. Keep other `.ps1` files ASCII.
- Use `-LiteralPath` for file operations (paths with `&`, brackets and accents are tested).
- Never commit cookie files, `dist/`, `tools/` or the data folder (see `.gitignore`).
- Before a release, manually test on Windows: first-run setup, one video and one audio download, and cancellation (not covered by `check.ps1`).
