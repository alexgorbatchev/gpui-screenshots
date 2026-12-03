`gpui-screenshots` is a Rust library for rendering [GPUI](https://www.gpui.rs) views to PNG files without a display, built for GPUI applications and component libraries that need reproducible visual captures and an interactive scene launcher without repeating headless harness boilerplate.

# What It Does

- **Headless PNG capture**: Renders registered GPUI scenes to PNG files without a window manager or display server, recording pixel dimensions, logical dimensions, scale factor, and theme per image.
- **Interaction driver**: Simulates pointer hover, single/double/right/command clicks, keystroke sequences, literal typing, simulated clock advances, wall-clock sleeps, layout settling, and async condition polling before capture.
- **Shared fixture lifecycle**: Builds expensive app fixtures once per capture run, shares them across scenes, runs an optional per-scene `prepare` hook and shared `before_capture` settle hook, and always invokes `cleanup` even if a step fails.
- **Interactive live preview**: Launches any registered scene in a real desktop window with the same assets, theme, and dimensions for manual inspection.
- **Standalone and composable CLI**: Exposes `list`, `capture`, and `live` commands with human tables, `AGENT=1` compact output, `--json` output, optional JSON manifests, and drop-in subcommand mounting for existing `cli-command-kit` CLIs.
- **Zero component-library coupling**: Works with any GPUI app or UI kit through caller-supplied `AssetSource`, `init`, and `on_appearance` callbacks.

# How It Works

- Define a `Runner` with your app name, optional `AssetSource`, `init` callback, and `on_appearance` callback (plus `with_setup` or `setup` when scenes share fixtures).
- Register one or more named `Scene` entries specifying default logical window size, light or dark theme, a view builder, and any interaction steps.
- Run the harness standalone with `runner.run()`, mount it inside a larger CLI with `subcommand` + `register_help` + `runner.dispatch(...)`, or invoke `runner.capture_headless(...)` directly from Rust.
- Inspect available scenes with `list`, render PNGs and an optional `manifest.json` with `capture`, or open a scene in a real window with `live`.

# How it Really Works

- Every scene opens a fresh headless window at its effective logical size (`1400x940` by default, or overridden by `--size WxH`), runs pending GPUI tasks, applies `on_appearance` after the window opens so deferred platform defaults do not overwrite the chosen theme, refreshes layout, runs each step followed by a layout settle pass, runs `before_capture` if configured, saves `<dir>/<scene>.png`, and closes the window before starting the next scene.
- Left-button click helpers (`click`, `command_click`, `double_click`) refresh the window before dispatch and move the pointer to `(1, 1)` afterward so hover highlights do not linger in the captured image. `hover` and `right_click` keep the pointer at the target coordinates.
- `command_click` uses the `platform` modifier on macOS and `control` elsewhere; `press` resolves `secondary-` keystrokes for the active platform OS.
- `capture` validates every requested scene name before initializing GPUI or creating the output directory, so unknown names fail immediately without leaving partial directories behind.
- `CaptureRecord.path` in `--json` and manifest files always stores absolute filesystem paths, while human and `AGENT=1` terminal output folds the user's home directory to `~`.
- `AGENT` is the only environment variable read directly by `Runner::run()`; setting `AGENT=1` (or `true`/`yes`) switches help screens and text output to compact, machine-friendly lines.
- `cleanup` always runs once `setup` succeeds, even if a scene step or `before_capture` hook returns an error. Setting `exit_after_capture(true)` flushes stdout and calls `std::process::exit(0)` after cleanup so detached background threads do not hang process exit.
- `live <scene>` opens a real desktop window showing the scene's view without executing headless `Driver` steps; runners configured with headless-only `setup` must also provide `live_setup` to enable `live`.
- Nothing contacts the network or sends telemetry; disk writes are limited to the requested output directory and manifest file.

# Prerequisites

- [Rust](https://www.rust-lang.org) 1.95 or newer.
- A GPUI `0.3` application (`gpui-pre` / `gpui-pre-platform`).
- On Linux: `libxkbcommon`, `libxkbcommon-x11`, and a Vulkan driver (`mesa-vulkan-drivers` provides software Vulkan when no GPU is present).
- On macOS: Metal (and invoke headless capture from the OS main thread, as required by AppKit).

# Installation

```sh
cargo add --dev gpui-screenshots --git https://github.com/alexgorbatchev/gpui-screenshots
```

# Quick Start

```rust
use gpui::{
    AppContext as _, Context, Global, IntoElement, ParentElement, Render, Styled, Window,
    WindowAppearance, div, rgb,
};
use gpui_screenshots::{Runner, Scene};

struct ActiveTheme(WindowAppearance);
impl Global for ActiveTheme {}

struct HelloView;

impl Render for HelloView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let light = matches!(
            cx.try_global::<ActiveTheme>().map(|t| t.0),
            Some(WindowAppearance::Light | WindowAppearance::VibrantLight)
        );
        div()
            .size_full()
            .bg(rgb(if light { 0xf8fafc } else { 0x111318 }))
            .text_color(rgb(if light { 0x0f172a } else { 0xf8fafc }))
            .child("Hello from gpui-screenshots")
    }
}

fn main() -> anyhow::Result<()> {
    Runner::new("hello-shots")
        .init(|cx| {
            cx.set_global(ActiveTheme(WindowAppearance::Dark));
            Ok(())
        })
        .on_appearance(|appearance, cx| cx.set_global(ActiveTheme(appearance)))
        .default_view(|_, _, cx| cx.new(|_| HelloView))
        .scene(Scene::new("overview").size(800.0, 480.0).dark())
        .scene(Scene::new("overview-light").size(800.0, 480.0).light())
        .run()
}
```

Run it as a standalone CLI:

```sh
cargo run --example screenshots -- list
cargo run --example screenshots -- capture ./shots --manifest
cargo run --example screenshots -- capture ./shots overview --theme light --size 1280x800 --json
cargo run --example screenshots -- live overview
```

## Shared Fixtures and Composable CLI Mounting

```rust
use cli_command_kit::clap::Command;
use cli_command_kit::{HelpOptions, Mode, setup};
use gpui::{AppContext as _, Context, IntoElement, Render, Window, div};
use gpui_screenshots::{Runner, Scene, register_help, subcommand};

struct AppView;
impl Render for AppView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

struct Fixture {
    temp_dir: std::path::PathBuf,
}

fn mount_under_debug_cli(args: &[&str]) -> anyhow::Result<()> {
    let root = Command::new("myapp")
        .subcommand_required(true)
        .subcommand(
            Command::new("debug")
                .subcommand_required(true)
                .subcommand(subcommand("screenshots")),
        );
    let mut help = HelpOptions::default();
    register_help("myapp debug screenshots", &mut help);

    let mode = Mode::from_env();
    let matches = setup(root, mode, &help)?.try_get_matches_from(args)?;
    let Some(("debug", debug)) = matches.subcommand() else { return Ok(()) };
    let Some(("screenshots", shots)) = debug.subcommand() else { return Ok(()) };

    let mut stdout = std::io::stdout().lock();
    Runner::with_setup("myapp", |_cx| {
        Ok(Fixture {
            temp_dir: std::env::temp_dir().join("myapp-shots-fixture"),
        })
    })
    .cleanup(|fixture| {
        let _ = std::fs::remove_dir_all(&fixture.temp_dir);
        Ok(())
    })
    .scene(
        Scene::new("home")
            .size(1200.0, 800.0)
            .dark()
            .view(|_env, _window, cx| cx.new(|_| AppView))
            .step(|driver, _env| {
                driver.click(120.0, 80.0)?;
                driver.press("down enter")?;
                Ok(())
            }),
    )
    .dispatch(shots, mode, &mut stdout)
}
```

See [`examples/demo.rs`](examples/demo.rs) for a complete runnable example.

# API

| Export | Signature | Description |
| :--- | :--- | :--- |
| `Runner` | `Runner::new(app_name)` / `Runner::with_setup(app_name, setup)` | Configures `assets`, `init`, `setup`, `live_setup`, `on_appearance`, `default_view`, `before_capture`, `cleanup`, `exit_after_capture`, and scenes; executes via `run`, `run_from`, `dispatch`, or `capture_headless` |
| `Scene` | `Scene::new(name)` | Declares one scene's `size`, `dark`/`light`/`appearance`, optional `prepare`, root `view`, and repeatable `step` callbacks |
| `Driver` | Passed to `Scene::step` and `Runner::before_capture` | Drives `hover`, `click`, `command_click`, `double_click`, `right_click`, `press`, `type_text`, `advance`, `sleep`, `refresh`, `settle`, `until`, `update_view`, `read_view`, `cx`, `window`, and `handle` |
| `CaptureOptions` | `CaptureOptions::new(output_dir)` | Programmatic options for `Runner::capture_headless` (`output_dir`, `scenes`, `theme`, `size`, `manifest_path`) |
| `CaptureRecord` | Struct (`Serialize`, `Deserialize`) | Per-capture metadata: `name`, `path`, `width`, `height`, `logical_width`, `logical_height`, `scale`, `theme` |
| `SceneInfo` | Struct (`Serialize`, `Deserialize`) | Registered scene metadata: `name`, `logical_width`, `logical_height`, `theme` |
| `LogicalSize` | `LogicalSize::new(width, height)` | Logical window dimensions (`FromStr` parses `WxH`; default `1400x940`) |
| `Theme` | `Theme::Dark` \| `Theme::Light` | Scene theme convertible to and from `gpui::WindowAppearance` |
| `subcommand` | `fn subcommand(name: &'static str) -> Command` | Builds the composable `list` / `capture` / `live` `clap::Command` subtree |
| `register_help` | `fn register_help(prefix: &str, options: &mut HelpOptions)` | Populates `cli-command-kit` help metadata for the mounted command path |
| `fold_home` | `fn fold_home(path: &Path, home: &Path) -> String` | Folds a leading home directory path segment to `~` for display |

# Configuration

| Option | Type | Default | Description |
| :--- | :--- | :--- | :--- |
| `list [--json]` | subcommand | text output | Lists registered scenes as a table (human), compact lines (`AGENT=1`), or JSON array |
| `capture <dir> [scene]...` | subcommand | all scenes | Renders selected scenes in order to `<dir>/<scene>.png` |
| `--theme <dark\|light>` | flag (`capture`, `live`) | scene default | Overrides the default theme of every selected scene |
| `--size <WxH>` | flag (`capture`, `live`) | scene default (`1400x940`) | Overrides logical window dimensions (for example `1280x800`) |
| `--manifest` | flag (`capture`) | `false` | Writes capture metadata JSON array to `<dir>/manifest.json` |
| `--manifest-path <file>` | flag (`capture`) | none | Writes capture metadata JSON array to a custom file path |
| `--json` | flag (`list`, `capture`) | `false` | Emits scene or capture metadata as JSON to stdout |
| `live <scene>` | subcommand | none | Opens one scene in an interactive desktop window |
| `AGENT` | env | unset | Truthy values (`1`, `true`, `yes`) enable compact, token-conservative help and text output |

# Compatibility

Supports Linux and macOS on Rust 1.95+ with `gpui-pre` / `gpui-pre-platform` `0.3` (verified against both `0.3.10` and `0.3.15`). Declares open `"0.3"` ranges so downstream applications locked to a specific `0.3.x` patch release unify cleanly.

# License

MIT License (c) 2026 Alex Gorbatchev — see [LICENSE](LICENSE).
