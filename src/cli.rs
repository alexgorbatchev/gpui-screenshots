//! CLI command definitions, `cli-command-kit` help metadata, and output formatting.

use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use cli_command_kit::clap::builder::PossibleValuesParser;
use cli_command_kit::clap::{Arg, ArgAction, Command, value_parser};
use cli_command_kit::{HelpOptions, Mode, QuickstartItem, TechInfo};
use comfy_table::{CellAlignment, ContentArrangement, Table, presets};
use gpui::WindowAppearance;
use serde::{Deserialize, Serialize};

/// Default logical window width in pixels (`1400.0`).
pub const DEFAULT_WIDTH: f32 = 1400.0;
/// Default logical window height in pixels (`940.0`).
pub const DEFAULT_HEIGHT: f32 = 940.0;

pub(crate) const SUBCOMMAND_LIST: &str = "list";
pub(crate) const SUBCOMMAND_CAPTURE: &str = "capture";
pub(crate) const SUBCOMMAND_LIVE: &str = "live";

pub(crate) const ARG_DIR: &str = "dir";
pub(crate) const ARG_SCENES: &str = "scenes";
pub(crate) const ARG_SCENE: &str = "scene";
pub(crate) const ARG_THEME: &str = "theme";
pub(crate) const ARG_SIZE: &str = "size";
pub(crate) const ARG_MANIFEST: &str = "manifest";
pub(crate) const ARG_MANIFEST_PATH: &str = "manifest-path";
pub(crate) const ARG_JSON: &str = "json";

/// Light or dark window theme used for a screenshot scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// Dark window appearance.
    Dark,
    /// Light window appearance.
    Light,
}

impl Theme {
    /// Returns `"dark"` or `"light"`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }

    /// Converts this theme to a GPUI [`WindowAppearance`].
    pub const fn to_appearance(self) -> WindowAppearance {
        match self {
            Self::Dark => WindowAppearance::Dark,
            Self::Light => WindowAppearance::Light,
        }
    }

    /// Derives a [`Theme`] from a GPUI [`WindowAppearance`].
    pub const fn from_appearance(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::Dark,
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::Light,
        }
    }
}

impl From<Theme> for WindowAppearance {
    fn from(value: Theme) -> Self {
        value.to_appearance()
    }
}

impl From<WindowAppearance> for Theme {
    fn from(value: WindowAppearance) -> Self {
        Self::from_appearance(value)
    }
}

impl fmt::Display for Theme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Theme {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "dark" => Ok(Self::Dark),
            "light" => Ok(Self::Light),
            other => Err(format!(
                "invalid theme `{other}`; expected `dark` or `light`"
            )),
        }
    }
}

/// Logical window dimensions in GPUI pixels (`width` x `height`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LogicalSize {
    /// Logical width in pixels.
    pub width: f32,
    /// Logical height in pixels.
    pub height: f32,
}

impl LogicalSize {
    /// Creates logical dimensions from width and height.
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }

    pub(crate) fn validate(self) -> anyhow::Result<()> {
        if !self.width.is_finite() || !self.height.is_finite() {
            anyhow::bail!(
                "window size must be finite, got {}x{}",
                self.width,
                self.height
            );
        }
        if self.width < 1.0 || self.height < 1.0 {
            anyhow::bail!(
                "window size dimensions must be at least 1px, got {}x{}",
                self.width,
                self.height
            );
        }
        Ok(())
    }
}

impl Default for LogicalSize {
    fn default() -> Self {
        Self {
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
        }
    }
}

impl fmt::Display for LogicalSize {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}x{}",
            format_number(self.width),
            format_number(self.height)
        )
    }
}

impl FromStr for LogicalSize {
    type Err = String;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let trimmed = raw.trim();
        let Some((w_str, h_str)) = trimmed.split_once(['x', 'X']) else {
            return Err(format!(
                "invalid size `{raw}`; expected WxH (for example 1280x800)"
            ));
        };
        if h_str.contains(['x', 'X']) {
            return Err(format!(
                "invalid size `{raw}`; expected WxH (for example 1280x800)"
            ));
        }
        let width: f32 = w_str
            .trim()
            .parse()
            .map_err(|_| format!("invalid width `{w_str}` in size `{raw}`"))?;
        let height: f32 = h_str
            .trim()
            .parse()
            .map_err(|_| format!("invalid height `{h_str}` in size `{raw}`"))?;
        let size = Self { width, height };
        size.validate().map_err(|err| err.to_string())?;
        Ok(size)
    }
}

/// Metadata describing a registered scene, emitted by `list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneInfo {
    /// Unique scene name (also used as the output PNG file stem).
    pub name: String,
    /// Default logical window width in pixels.
    pub logical_width: f32,
    /// Default logical window height in pixels.
    pub logical_height: f32,
    /// Default scene theme (`"dark"` or `"light"`).
    pub theme: Theme,
}

/// Metadata recorded for one captured PNG screenshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaptureRecord {
    /// Scene name.
    pub name: String,
    /// Absolute path to the saved PNG file.
    pub path: PathBuf,
    /// Captured PNG width in physical pixels.
    pub width: u32,
    /// Captured PNG height in physical pixels.
    pub height: u32,
    /// Effective logical window width in pixels.
    pub logical_width: f32,
    /// Effective logical window height in pixels.
    pub logical_height: f32,
    /// Device pixel scale factor (`width / logical_width`).
    pub scale: f32,
    /// Effective theme used for the capture (`"dark"` or `"light"`).
    pub theme: Theme,
}

/// Builds a composable [`cli_command_kit::clap::Command`] hosting `list`,
/// `capture`, and `live` subcommands under `name`.
///
/// Mount the returned command anywhere inside a parent `cli-command-kit` CLI
/// (for example under `debug` or at the root), call [`register_help`] with the
/// mounted command path, and pass the matched subcommand's [`ArgMatches`](cli_command_kit::clap::ArgMatches)
/// to [`Runner::dispatch`](crate::Runner::dispatch).
pub fn subcommand(name: &'static str) -> Command {
    Command::new(name)
        .about("Capture and inspect GPUI screenshots")
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(
            Command::new(SUBCOMMAND_LIST)
                .about("List registered screenshot scenes")
                .arg(
                    Arg::new(ARG_JSON)
                        .long(ARG_JSON)
                        .help("Emit scene metadata as JSON")
                        .action(ArgAction::SetTrue),
                ),
        )
        .subcommand(
            Command::new(SUBCOMMAND_CAPTURE)
                .about("Render scenes headlessly to PNG files")
                .arg(
                    Arg::new(ARG_DIR)
                        .value_name("dir")
                        .required(true)
                        .value_parser(value_parser!(PathBuf))
                        .help("Directory where <scene>.png files are written"),
                )
                .arg(
                    Arg::new(ARG_SCENES)
                        .value_name("scene")
                        .num_args(0..)
                        .help("Scene names to capture in order (all scenes when omitted)"),
                )
                .arg(theme_arg("Override every selected scene's default theme"))
                .arg(size_arg(
                    "Override every selected scene's logical window size (WxH)",
                ))
                .arg(
                    Arg::new(ARG_MANIFEST)
                        .long(ARG_MANIFEST)
                        .help("Write capture metadata JSON to <dir>/manifest.json")
                        .action(ArgAction::SetTrue),
                )
                .arg(
                    Arg::new(ARG_MANIFEST_PATH)
                        .long(ARG_MANIFEST_PATH)
                        .value_name("file")
                        .value_parser(value_parser!(PathBuf))
                        .help("Write capture metadata JSON to a custom path"),
                )
                .arg(
                    Arg::new(ARG_JSON)
                        .long(ARG_JSON)
                        .help("Emit capture metadata as JSON")
                        .action(ArgAction::SetTrue),
                ),
        )
        .subcommand(
            Command::new(SUBCOMMAND_LIVE)
                .about("Open one scene in an interactive desktop window")
                .arg(
                    Arg::new(ARG_SCENE)
                        .value_name("scene")
                        .required(true)
                        .help("Scene name to open"),
                )
                .arg(theme_arg("Override the scene's default theme"))
                .arg(size_arg("Override the scene's logical window size (WxH)")),
        )
}

/// Registers `cli-command-kit` help metadata for [`subcommand`] mounted at `prefix`.
///
/// Pass the full command path of the mounted subcommand—for example `"demo"`
/// when used standalone, or `"myapp debug screenshots"` when mounted under
/// `myapp debug`.
pub fn register_help(prefix: &str, options: &mut HelpOptions) {
    let prefix = prefix.trim();
    options.catalog.insert(
        prefix.to_owned(),
        TechInfo {
            summary: "Capture and inspect GPUI screenshots".into(),
            description: "List registered GPUI scenes, render them headlessly to PNG files, or \
                          open a scene in an interactive desktop window."
                .into(),
            quickstart: vec![
                QuickstartItem {
                    command: format!("{prefix} list"),
                    comment: "show all registered scenes".into(),
                },
                QuickstartItem {
                    command: format!("{prefix} capture ./shots --manifest"),
                    comment: "render all scenes and write manifest.json".into(),
                },
            ],
            ..Default::default()
        },
    );

    options.catalog.insert(
        format!("{prefix} {SUBCOMMAND_LIST}"),
        TechInfo {
            summary: "List registered scenes with default sizes and themes".into(),
            description: "Prints every registered scene with its logical window size and default \
                          theme. Read-only."
                .into(),
            quickstart: vec![QuickstartItem {
                command: format!("{prefix} {SUBCOMMAND_LIST} --json"),
                comment: "emit scene metadata as JSON".into(),
            }],
            ..Default::default()
        },
    );

    let mut capture_info = TechInfo {
        summary: "Render selected scenes headlessly to PNG files".into(),
        description: "Creates the output directory if missing and writes one <scene>.png per \
                      selected scene. Unknown scene names fail before any rendering starts."
            .into(),
        quickstart: vec![
            QuickstartItem {
                command: format!("{prefix} {SUBCOMMAND_CAPTURE} ./shots"),
                comment: "capture every registered scene".into(),
            },
            QuickstartItem {
                command: format!(
                    "{prefix} {SUBCOMMAND_CAPTURE} ./shots overview --theme light --size 1280x800 --json"
                ),
                comment: "capture one scene with theme and size overrides".into(),
            },
        ],
        ..Default::default()
    };
    capture_info
        .metadata
        .insert(format!("type:{ARG_SIZE}"), "WxH".into());
    options
        .catalog
        .insert(format!("{prefix} {SUBCOMMAND_CAPTURE}"), capture_info);

    let mut live_info = TechInfo {
        summary: "Open one scene in a live interactive desktop window".into(),
        description: "Launches a desktop window showing the named scene's view without running \
                      headless automation steps. Requires either default `()` setup or a \
                      configured live setup callback."
            .into(),
        quickstart: vec![QuickstartItem {
            command: format!("{prefix} {SUBCOMMAND_LIVE} overview --theme dark"),
            comment: "inspect the overview scene interactively".into(),
        }],
        ..Default::default()
    };
    live_info
        .metadata
        .insert(format!("type:{ARG_SIZE}"), "WxH".into());
    options
        .catalog
        .insert(format!("{prefix} {SUBCOMMAND_LIVE}"), live_info);
}

fn theme_arg(help: &'static str) -> Arg {
    Arg::new(ARG_THEME)
        .long(ARG_THEME)
        .value_name("theme")
        .value_parser(PossibleValuesParser::new(["dark", "light"]))
        .help(help)
}

fn size_arg(help: &'static str) -> Arg {
    Arg::new(ARG_SIZE)
        .long(ARG_SIZE)
        .value_name("WxH")
        .value_parser(LogicalSize::from_str)
        .help(help)
}

pub(crate) fn standalone_command(
    app_name: &'static str,
    about: Option<&'static str>,
    mode: Mode,
) -> anyhow::Result<Command> {
    let mut cmd = subcommand(app_name);
    if let Some(about) = about {
        cmd = cmd.about(about);
    }
    let mut options = HelpOptions {
        disable_completion: true,
        ..Default::default()
    };
    register_help(app_name, &mut options);
    cli_command_kit::setup(cmd, mode, &options).map_err(anyhow::Error::from)
}

/// Folds `home` into `~` for display using whole path segments.
///
/// Exact home paths become `"~"`; paths under `home` replace that prefix with
/// `"~"`; sibling paths that merely share a string prefix remain unchanged.
pub fn fold_home(path: &Path, home: &Path) -> String {
    cli_command_kit::fold_home(path, home)
}

pub(crate) fn display_path(path: &Path) -> String {
    cli_command_kit::display_path(path)
}

pub(crate) fn format_number(value: f32) -> String {
    if (value - value.round()).abs() < 1e-4 {
        format!("{}", value.round() as i64)
    } else {
        let s = format!("{value:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

pub(crate) fn write_list(
    scenes: &[SceneInfo],
    json: bool,
    mode: Mode,
    out: &mut impl Write,
) -> anyhow::Result<()> {
    if json {
        serde_json::to_writer_pretty(&mut *out, scenes)?;
        writeln!(out)?;
        return Ok(());
    }
    match mode {
        Mode::Agent => {
            for scene in scenes {
                writeln!(
                    out,
                    "{} size:{}x{} theme:{}",
                    scene.name,
                    format_number(scene.logical_width),
                    format_number(scene.logical_height),
                    scene.theme
                )?;
            }
        }
        Mode::Human => {
            if scenes.is_empty() {
                writeln!(out, "No scenes registered.")?;
                return Ok(());
            }
            let mut table = Table::new();
            table
                .load_style(presets::NOTHING)
                .set_content_arrangement(ContentArrangement::Disabled);
            table.set_header(["SCENE", "SIZE", "THEME"]);
            for scene in scenes {
                table.add_row([
                    scene.name.clone(),
                    format!(
                        "{}x{}",
                        format_number(scene.logical_width),
                        format_number(scene.logical_height)
                    ),
                    scene.theme.to_string(),
                ]);
            }
            for (index, column) in table.column_iter_mut().enumerate() {
                column.set_padding((0, 2));
                if index == 1 {
                    column.set_cell_alignment(CellAlignment::Right);
                }
            }
            for line in table.lines() {
                writeln!(out, "{}", line.trim_end())?;
            }
        }
    }
    Ok(())
}

pub(crate) fn write_capture_record(
    record: &CaptureRecord,
    mode: Mode,
    out: &mut impl Write,
) -> anyhow::Result<()> {
    let folded = display_path(&record.path);
    match mode {
        Mode::Agent => writeln!(
            out,
            "{} path:{} size:{}x{} logical:{}x{} scale:{} theme:{}",
            record.name,
            folded,
            record.width,
            record.height,
            format_number(record.logical_width),
            format_number(record.logical_height),
            format_number(record.scale),
            record.theme,
        )?,
        Mode::Human => writeln!(
            out,
            "{}  {}x{}  {}x  {}",
            folded,
            record.width,
            record.height,
            format_number(record.scale),
            record.theme,
        )?,
    }
    Ok(())
}

pub(crate) fn write_capture_summary(
    records: &[CaptureRecord],
    manifest_path: Option<&Path>,
    json: bool,
    mode: Mode,
    out: &mut impl Write,
) -> anyhow::Result<()> {
    if json {
        serde_json::to_writer_pretty(&mut *out, records)?;
        writeln!(out)?;
        return Ok(());
    }
    if let Some(manifest) = manifest_path {
        let folded = display_path(manifest);
        match mode {
            Mode::Agent => writeln!(out, "manifest path:{folded}")?,
            Mode::Human => writeln!(out, "Manifest: {folded}")?,
        }
    }
    Ok(())
}

pub(crate) fn parse_theme_match(
    matches: &cli_command_kit::clap::ArgMatches,
) -> anyhow::Result<Option<Theme>> {
    matches
        .get_one::<String>(ARG_THEME)
        .map(|raw| raw.parse::<Theme>().map_err(anyhow::Error::msg))
        .transpose()
}

pub(crate) fn prepare_output_dir(output_dir: &Path) -> anyhow::Result<PathBuf> {
    if let Err(err) = std::fs::create_dir_all(output_dir) {
        return Err(anyhow::Error::new(err).context(format!(
            "create output directory {}",
            display_path(output_dir)
        )));
    }
    match std::path::absolute(output_dir) {
        Ok(path) => Ok(path),
        Err(err) => Err(anyhow::Error::new(err).context(format!(
            "resolve output directory {}",
            display_path(output_dir)
        ))),
    }
}

pub(crate) fn resolve_manifest_path(path: &Path) -> anyhow::Result<PathBuf> {
    match std::path::absolute(path) {
        Ok(abs) => Ok(abs),
        Err(err) => Err(anyhow::Error::new(err)
            .context(format!("resolve manifest path {}", display_path(path)))),
    }
}

pub(crate) fn write_manifest(records: &[CaptureRecord], path: &Path) -> anyhow::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && let Err(err) = std::fs::create_dir_all(parent)
    {
        return Err(anyhow::Error::new(err).context(format!(
            "create manifest directory {}",
            display_path(parent)
        )));
    }
    let mut json = serde_json::to_string_pretty(records)?;
    json.push('\n');
    if let Err(err) = std::fs::write(path, json) {
        return Err(
            anyhow::Error::new(err).context(format!("write manifest {}", display_path(path)))
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests;
