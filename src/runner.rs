//! Screenshot runner orchestrating setup, scene execution, CLI dispatch, and live mode.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashSet;
use std::ffi::OsString;
use std::io::Write;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use anyhow::Context as _;
use cli_command_kit::Mode;
use cli_command_kit::clap::ArgMatches;
use gpui::{
    App, AssetSource, Bounds, Entity, HeadlessAppContext, Render, SharedString, Window,
    WindowAppearance, WindowBounds, WindowOptions, px, size,
};

use crate::cli::{
    self, ARG_DIR, ARG_JSON, ARG_MANIFEST, ARG_MANIFEST_PATH, ARG_SCENE, ARG_SCENES, ARG_SIZE,
    CaptureRecord, LogicalSize, SUBCOMMAND_CAPTURE, SUBCOMMAND_LIST, SUBCOMMAND_LIVE, SceneInfo,
    Theme,
};
use crate::driver::Driver;
use crate::scene::{Scene, ViewFn};

type SetupFn<Env> = Box<dyn FnOnce(&mut HeadlessAppContext) -> anyhow::Result<Env>>;
type LiveSetupFn<Env> = Box<dyn FnOnce(&mut App) -> anyhow::Result<Env>>;
type InitFn = Box<dyn FnOnce(&mut App) -> anyhow::Result<()>>;
type AppearanceFn = Box<dyn Fn(WindowAppearance, &mut App)>;
type BeforeCaptureFn<Env, V> = Box<dyn Fn(&mut Driver<'_, V>, &Env) -> anyhow::Result<()>>;
type CleanupFn<Env> = Box<dyn FnOnce(Env) -> anyhow::Result<()>>;

/// Options controlling a headless capture run via [`Runner::capture_headless`].
#[derive(Debug, Clone)]
pub struct CaptureOptions {
    /// Directory where `<scene>.png` files are written.
    pub output_dir: PathBuf,
    /// Optional subset of scene names to capture, in order. Empty captures all scenes.
    pub scenes: Vec<String>,
    /// Optional theme override applied to every selected scene.
    pub theme: Option<Theme>,
    /// Optional logical window size override applied to every selected scene.
    pub size: Option<LogicalSize>,
    /// Optional path to write a JSON manifest array.
    pub manifest_path: Option<PathBuf>,
}

impl CaptureOptions {
    /// Creates capture options targeting `output_dir` with all scenes and no overrides.
    pub fn new(output_dir: impl Into<PathBuf>) -> Self {
        Self {
            output_dir: output_dir.into(),
            scenes: Vec::new(),
            theme: None,
            size: None,
            manifest_path: None,
        }
    }
}

/// Configures and runs headless GPUI screenshot scenes and interactive live views.
///
/// Use [`Runner::new`] when scenes do not need a shared fixture (`Env = ()`), or
/// [`Runner::with_setup`] / [`Runner::setup`] to build shared fixtures once per
/// capture run.
pub struct Runner<Env, V> {
    app_name: &'static str,
    about: Option<&'static str>,
    assets: Arc<dyn AssetSource>,
    init: Option<InitFn>,
    setup: SetupFn<Env>,
    live_setup: Option<LiveSetupFn<Env>>,
    on_appearance: Option<AppearanceFn>,
    default_view: Option<ViewFn<Env, V>>,
    before_capture: Option<BeforeCaptureFn<Env, V>>,
    cleanup: Option<CleanupFn<Env>>,
    exit_after_capture: bool,
    scenes: Vec<Scene<Env, V>>,
}

impl<V: Render + 'static> Runner<(), V> {
    /// Creates a runner with `Env = ()`. Interactive `live` mode is enabled by default.
    pub fn new(app_name: &'static str) -> Self {
        Self {
            app_name,
            about: None,
            assets: Arc::new(()),
            init: None,
            setup: Box::new(|_| Ok(())),
            live_setup: Some(Box::new(|_| Ok(()))),
            on_appearance: None,
            default_view: None,
            before_capture: None,
            cleanup: None,
            exit_after_capture: false,
            scenes: Vec::new(),
        }
    }

    /// Configures a shared headless fixture constructed once after [`Runner::init`]
    /// and passed by reference to every scene and step.
    ///
    /// Call this before registering scenes. Because the setup callback takes a
    /// [`HeadlessAppContext`], interactive `live` mode is disabled until
    /// [`Runner::live_setup`] is also provided.
    pub fn setup<Env: 'static>(
        self,
        setup: impl FnOnce(&mut HeadlessAppContext) -> anyhow::Result<Env> + 'static,
    ) -> Runner<Env, V> {
        Runner {
            app_name: self.app_name,
            about: self.about,
            assets: self.assets,
            init: self.init,
            setup: Box::new(setup),
            live_setup: None,
            on_appearance: self.on_appearance,
            default_view: None,
            before_capture: None,
            cleanup: None,
            exit_after_capture: self.exit_after_capture,
            scenes: Vec::new(),
        }
    }
}

impl<Env: 'static, V: Render + 'static> Runner<Env, V> {
    /// Creates a runner with a shared headless fixture builder `setup`.
    ///
    /// Interactive `live` mode is disabled unless [`Runner::live_setup`] is also provided.
    pub fn with_setup(
        app_name: &'static str,
        setup: impl FnOnce(&mut HeadlessAppContext) -> anyhow::Result<Env> + 'static,
    ) -> Self {
        Self {
            app_name,
            about: None,
            assets: Arc::new(()),
            init: None,
            setup: Box::new(setup),
            live_setup: None,
            on_appearance: None,
            default_view: None,
            before_capture: None,
            cleanup: None,
            exit_after_capture: false,
            scenes: Vec::new(),
        }
    }

    /// Overrides the standalone CLI description printed in `--help`.
    pub fn about(mut self, about: &'static str) -> Self {
        self.about = Some(about);
        self
    }

    /// Configures the GPUI [`AssetSource`] used for both headless capture and live windows.
    pub fn assets(mut self, assets: impl AssetSource + 'static) -> Self {
        self.assets = Arc::new(assets);
        self
    }

    /// Registers an initialization callback invoked once on [`App`] before fixtures
    /// or windows are created.
    pub fn init(mut self, f: impl FnOnce(&mut App) -> anyhow::Result<()> + 'static) -> Self {
        self.init = Some(Box::new(f));
        self
    }

    /// Configures fixture setup for interactive `live` mode when `Env` is not `()`.
    pub fn live_setup(mut self, f: impl FnOnce(&mut App) -> anyhow::Result<Env> + 'static) -> Self {
        self.live_setup = Some(Box::new(f));
        self
    }

    /// Registers a callback applied after `open_window` and `run_until_parked()` on
    /// every scene so themes follow the scene's requested [`WindowAppearance`].
    pub fn on_appearance(mut self, f: impl Fn(WindowAppearance, &mut App) + 'static) -> Self {
        self.on_appearance = Some(Box::new(f));
        self
    }

    /// Registers a fallback root view builder for scenes that do not call [`Scene::view`].
    pub fn default_view(
        mut self,
        f: impl Fn(&Env, &mut Window, &mut App) -> Entity<V> + 'static,
    ) -> Self {
        self.default_view = Some(Box::new(f));
        self
    }

    /// Registers a hook executed after each scene's steps and immediately before
    /// `capture_screenshot`.
    pub fn before_capture(
        mut self,
        f: impl Fn(&mut Driver<'_, V>, &Env) -> anyhow::Result<()> + 'static,
    ) -> Self {
        self.before_capture = Some(Box::new(f));
        self
    }

    /// Registers a cleanup callback invoked with the fixture `Env` after capture
    /// finishes (including when a scene step fails).
    pub fn cleanup(mut self, f: impl FnOnce(Env) -> anyhow::Result<()> + 'static) -> Self {
        self.cleanup = Some(Box::new(f));
        self
    }

    /// When `true`, flushes output and exits the process with code `0` after
    /// cleanup completes on a successful `capture` run.
    ///
    /// Useful for applications that spawn detached background connections or
    /// threads that should not block process exit after screenshots are written.
    pub fn exit_after_capture(mut self, exit: bool) -> Self {
        self.exit_after_capture = exit;
        self
    }

    /// Appends one [`Scene`] to the runner.
    pub fn scene(mut self, scene: Scene<Env, V>) -> Self {
        self.scenes.push(scene);
        self
    }

    /// Appends multiple [`Scene`] values to the runner.
    pub fn scenes(mut self, scenes: impl IntoIterator<Item = Scene<Env, V>>) -> Self {
        self.scenes.extend(scenes);
        self
    }

    /// Returns metadata for all registered scenes in registration order.
    pub fn scenes_info(&self) -> Vec<SceneInfo> {
        self.scenes.iter().map(Scene::info).collect()
    }

    /// Runs the standalone CLI reading `std::env::args_os()`, detecting
    /// `AGENT` via [`cli_command_kit::Mode::from_env`], and writing to stdout.
    ///
    /// Closed stdout pipes (`io::ErrorKind::BrokenPipe`, e.g. `| head`) exit
    /// cleanly with `Ok(())`.
    pub fn run(self) -> anyhow::Result<()> {
        let mode = Mode::from_env();
        let mut stdout = std::io::stdout().lock();
        ignore_broken_pipe(self.run_from(std::env::args_os(), mode, &mut stdout))
    }

    /// Runs the standalone CLI against explicit `args`, `mode`, and output writer `out`.
    pub fn run_from<I, T>(self, args: I, mode: Mode, out: &mut impl Write) -> anyhow::Result<()>
    where
        I: IntoIterator<Item = T>,
        T: Into<OsString> + Clone,
    {
        let mut command = cli::standalone_command(self.app_name, self.about, mode)?;
        let matches = match command.try_get_matches_from_mut(args) {
            Ok(matches) => matches,
            Err(error) if !error.use_stderr() => {
                write!(
                    out,
                    "{}",
                    cli_command_kit::display_message(&error.to_string())
                )?;
                return Ok(());
            }
            Err(error) => {
                anyhow::bail!("{}", cli_command_kit::display_message(&error.to_string()));
            }
        };
        self.dispatch(&matches, mode, out)
    }

    /// Dispatches parsed matches from [`cli::subcommand`](crate::subcommand)
    /// (or from [`Runner::run_from`]).
    pub fn dispatch(
        self,
        matches: &ArgMatches,
        mode: Mode,
        out: &mut impl Write,
    ) -> anyhow::Result<()> {
        match matches.subcommand() {
            Some((SUBCOMMAND_LIST, sub)) => {
                self.validate_scene_registry()?;
                let json = sub.get_flag(ARG_JSON);
                let infos = self.scenes_info();
                cli::write_list(&infos, json, mode, out)
            }
            Some((SUBCOMMAND_CAPTURE, sub)) => {
                let output_dir = sub
                    .get_one::<PathBuf>(ARG_DIR)
                    .cloned()
                    .context("missing output directory")?;
                let scenes: Vec<String> = sub
                    .get_many::<String>(ARG_SCENES)
                    .map(|vals| vals.cloned().collect())
                    .unwrap_or_default();
                let theme = cli::parse_theme_match(sub)?;
                let size = sub.get_one::<LogicalSize>(ARG_SIZE).copied();
                let manifest_path = if let Some(path) = sub.get_one::<PathBuf>(ARG_MANIFEST_PATH) {
                    Some(cli::resolve_manifest_path(path)?)
                } else if sub.get_flag(ARG_MANIFEST) {
                    Some(cli::resolve_manifest_path(
                        &output_dir.join("manifest.json"),
                    )?)
                } else {
                    None
                };
                let json = sub.get_flag(ARG_JSON);
                let exit_after = self.exit_after_capture;
                let options = CaptureOptions {
                    output_dir,
                    scenes,
                    theme,
                    size,
                    manifest_path: manifest_path.clone(),
                };
                let records = self.capture_headless_with_observer(options, |record| {
                    if !json {
                        cli::write_capture_record(record, mode, out)?;
                        out.flush()?;
                    }
                    Ok(())
                })?;
                cli::write_capture_summary(&records, manifest_path.as_deref(), json, mode, out)?;
                out.flush()?;
                if exit_after {
                    std::process::exit(0);
                }
                Ok(())
            }
            Some((SUBCOMMAND_LIVE, sub)) => {
                let scene_name = sub
                    .get_one::<String>(ARG_SCENE)
                    .cloned()
                    .context("missing scene name")?;
                let theme = cli::parse_theme_match(sub)?;
                let size = sub.get_one::<LogicalSize>(ARG_SIZE).copied();
                self.run_live(&scene_name, theme, size)
            }
            other => {
                let name = other.map(|(name, _)| name).unwrap_or("<none>");
                anyhow::bail!("unhandled screenshots subcommand `{name}`")
            }
        }
    }

    /// Captures scenes headlessly according to `options` and returns all capture records.
    pub fn capture_headless(self, options: CaptureOptions) -> anyhow::Result<Vec<CaptureRecord>> {
        self.capture_headless_with_observer(options, |_| Ok(()))
    }

    fn capture_headless_with_observer(
        self,
        options: CaptureOptions,
        mut on_record: impl FnMut(&CaptureRecord) -> anyhow::Result<()>,
    ) -> anyhow::Result<Vec<CaptureRecord>> {
        self.validate_scene_registry()?;
        let selected = self.resolve_selection(&options.scenes)?;
        if let Some(size) = options.size {
            size.validate()?;
        }
        for &index in &selected {
            let scene = &self.scenes[index];
            scene.size.validate()?;
            if scene.view.is_none() && self.default_view.is_none() {
                anyhow::bail!("scene `{}` has no view builder", scene.name);
            }
        }

        let abs_output_dir = cli::prepare_output_dir(&options.output_dir)?;

        let Self {
            assets,
            init,
            setup,
            on_appearance,
            default_view,
            before_capture,
            cleanup,
            scenes,
            ..
        } = self;

        let platform = gpui_platform::current_platform(true);
        let mut cx = HeadlessAppContext::with_platform(
            platform.text_system(),
            assets,
            gpui_platform::current_headless_renderer,
        );
        if let Some(init) = init {
            cx.update(init)?;
        }
        let env = setup(&mut cx)?;

        let capture_result = (|| -> anyhow::Result<Vec<CaptureRecord>> {
            let mut records = Vec::with_capacity(selected.len());
            for index in selected {
                let scene = &scenes[index];
                let effective_size = options.size.unwrap_or(scene.size);
                let effective_appearance = options
                    .theme
                    .map(Theme::to_appearance)
                    .unwrap_or(scene.appearance);
                let view_fn = scene
                    .view
                    .as_ref()
                    .or(default_view.as_ref())
                    .context("missing view builder")?;

                if let Some(prepare) = scene.prepare.as_ref()
                    && let Err(err) = prepare(&env, &mut cx)
                {
                    return Err(err.context(format!("prepare scene `{}`", scene.name)));
                }

                let window = match cx.open_window(
                    size(px(effective_size.width), px(effective_size.height)),
                    |window, cx| view_fn(&env, window, cx),
                ) {
                    Ok(window) => window,
                    Err(err) => {
                        return Err(err.context(format!("open window for scene `{}`", scene.name)));
                    }
                };
                let handle = gpui::AnyWindowHandle::from(window);

                let scene_result = (|| -> anyhow::Result<CaptureRecord> {
                    cx.run_until_parked();
                    if let Some(on_appearance) = on_appearance.as_ref() {
                        cx.update(|cx| on_appearance(effective_appearance, cx));
                    }
                    let mut driver = Driver::new(&mut cx, window);
                    driver.refresh()?;

                    for step in &scene.steps {
                        if let Err(err) = step(&mut driver, &env) {
                            return Err(
                                err.context(format!("step failed in scene `{}`", scene.name))
                            );
                        }
                        driver.cx().run_until_parked();
                        driver.refresh()?;
                    }

                    if let Some(before_capture) = before_capture.as_ref() {
                        if let Err(err) = before_capture(&mut driver, &env) {
                            return Err(err.context(format!(
                                "before_capture failed in scene `{}`",
                                scene.name
                            )));
                        }
                        driver.cx().run_until_parked();
                        driver.refresh()?;
                    }

                    let image = match cx.capture_screenshot(handle) {
                        Ok(image) => image,
                        Err(err) => {
                            return Err(
                                err.context(format!("capture screenshot for `{}`", scene.name))
                            );
                        }
                    };
                    let (width, height) = image.dimensions();
                    let path = abs_output_dir.join(format!("{}.png", scene.name));
                    if let Err(err) = image.save(&path) {
                        return Err(anyhow::Error::new(err)
                            .context(format!("write {}", cli::display_path(&path))));
                    }

                    let scale = width as f32 / effective_size.width;
                    Ok(CaptureRecord {
                        name: scene.name.clone(),
                        path,
                        width,
                        height,
                        logical_width: effective_size.width,
                        logical_height: effective_size.height,
                        scale,
                        theme: Theme::from_appearance(effective_appearance),
                    })
                })();

                // Always close the headless window so resources do not accumulate across scenes.
                let _ = cx.update(|cx| handle.update(cx, |_, window, _| window.remove_window()));
                cx.run_until_parked();

                let record = scene_result?;
                on_record(&record)?;
                records.push(record);
            }
            if let Some(manifest_path) = options.manifest_path.as_deref() {
                cli::write_manifest(&records, manifest_path)?;
            }
            Ok(records)
        })();

        let cleanup_result = if let Some(cleanup) = cleanup {
            cleanup(env)
        } else {
            Ok(())
        };

        match (capture_result, cleanup_result) {
            (Ok(records), Ok(())) => Ok(records),
            (Err(err), _) => Err(err),
            (Ok(_), Err(err)) => Err(err),
        }
    }

    fn prepare_live(
        self,
        scene_name: &str,
        theme_override: Option<Theme>,
        size_override: Option<LogicalSize>,
    ) -> anyhow::Result<PreparedLive<Env, V>> {
        self.validate_scene_registry()?;
        let selected = self.resolve_selection(&[scene_name.to_owned()])?;
        let index = selected[0];
        if let Some(size) = size_override {
            size.validate()?;
        }

        let Self {
            app_name,
            assets,
            init,
            live_setup,
            on_appearance,
            default_view,
            cleanup,
            mut scenes,
            ..
        } = self;

        let scene = scenes.swap_remove(index);
        scene.size.validate()?;
        let Some(view_fn) = scene.view.or(default_view) else {
            anyhow::bail!("scene `{}` has no view builder", scene.name);
        };
        let Some(live_setup) = live_setup else {
            anyhow::bail!(
                "live mode is not configured for `{app_name}` (call Runner::live_setup to enable it)"
            );
        };

        let effective_size = size_override.unwrap_or(scene.size);
        let effective_appearance = theme_override
            .map(Theme::to_appearance)
            .unwrap_or(scene.appearance);

        let launch = LiveLaunch {
            init,
            live_setup,
            on_appearance,
            view_fn,
            effective_size,
            effective_appearance,
        };
        Ok(PreparedLive {
            assets,
            launch,
            cleanup,
        })
    }

    fn run_live(
        self,
        scene_name: &str,
        theme_override: Option<Theme>,
        size_override: Option<LogicalSize>,
    ) -> anyhow::Result<()> {
        let PreparedLive {
            assets,
            launch,
            cleanup,
        } = self.prepare_live(scene_name, theme_override, size_override)?;

        let error_slot: Rc<RefCell<Option<anyhow::Error>>> = Rc::new(RefCell::new(None));
        let env_slot: Rc<RefCell<Option<Env>>> = Rc::new(RefCell::new(None));
        let error_out = error_slot.clone();
        let env_out = env_slot.clone();

        gpui_platform::application()
            .with_assets(SharedAssets(assets))
            .run(move |cx| match open_live_window(cx, launch) {
                Ok(env) => *env_slot.borrow_mut() = Some(env),
                Err(err) => {
                    *error_slot.borrow_mut() = Some(err);
                    cx.quit();
                }
            });

        finish_live(
            error_out.borrow_mut().take(),
            cleanup,
            env_out.borrow_mut().take(),
        )
    }

    fn validate_scene_registry(&self) -> anyhow::Result<()> {
        let mut seen = HashSet::with_capacity(self.scenes.len());
        for scene in &self.scenes {
            validate_scene_name(&scene.name)?;
            if !seen.insert(scene.name.as_str()) {
                anyhow::bail!("duplicate scene name `{}`", scene.name);
            }
        }
        Ok(())
    }

    fn resolve_selection(&self, requested: &[String]) -> anyhow::Result<Vec<usize>> {
        if requested.is_empty() {
            return Ok((0..self.scenes.len()).collect());
        }
        let mut indices = Vec::with_capacity(requested.len());
        for name in requested {
            if let Some(pos) = self.scenes.iter().position(|scene| scene.name == *name) {
                indices.push(pos);
            } else {
                let available = if self.scenes.is_empty() {
                    "(none registered)".to_owned()
                } else {
                    self.scenes
                        .iter()
                        .map(Scene::name)
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                anyhow::bail!("unknown scene `{name}`; available scenes: {available}");
            }
        }
        Ok(indices)
    }
}

fn ignore_broken_pipe(result: anyhow::Result<()>) -> anyhow::Result<()> {
    match result {
        Err(err)
            if err.chain().any(|cause| {
                cause
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|io_err| io_err.kind() == std::io::ErrorKind::BrokenPipe)
            }) =>
        {
            Ok(())
        }
        other => other,
    }
}

fn validate_scene_name(name: &str) -> anyhow::Result<()> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
        || name.contains('\0')
    {
        anyhow::bail!("invalid scene name `{name}`; scene names must be safe file stems");
    }
    Ok(())
}

struct PreparedLive<Env, V> {
    assets: Arc<dyn AssetSource>,
    launch: LiveLaunch<Env, V>,
    cleanup: Option<CleanupFn<Env>>,
}

struct LiveLaunch<Env, V> {
    init: Option<InitFn>,
    live_setup: LiveSetupFn<Env>,
    on_appearance: Option<AppearanceFn>,
    view_fn: ViewFn<Env, V>,
    effective_size: LogicalSize,
    effective_appearance: WindowAppearance,
}

fn open_live_window<Env, V: Render + 'static>(
    cx: &mut App,
    launch: LiveLaunch<Env, V>,
) -> anyhow::Result<Env> {
    if let Some(init) = launch.init {
        init(cx)?;
    }
    let env = (launch.live_setup)(cx)?;
    let bounds = Bounds::centered(
        None,
        size(
            px(launch.effective_size.width),
            px(launch.effective_size.height),
        ),
        cx,
    );
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        ..Default::default()
    };
    let window = cx.open_window(options, |window, cx| (launch.view_fn)(&env, window, cx))?;
    if let Some(on_appearance) = launch.on_appearance {
        let on_appearance = Rc::new(on_appearance);
        on_appearance(launch.effective_appearance, cx);
        let deferred = on_appearance.clone();
        let effective_appearance = launch.effective_appearance;
        let _ = window.update(cx, |_, window, cx| {
            window.defer(cx, move |_, cx| deferred(effective_appearance, cx));
        });
    }
    cx.activate(true);
    Ok(env)
}

fn finish_live<Env>(
    live_err: Option<anyhow::Error>,
    cleanup: Option<CleanupFn<Env>>,
    env: Option<Env>,
) -> anyhow::Result<()> {
    let cleanup_res = match (cleanup, env) {
        (Some(cleanup), Some(env)) => cleanup(env),
        _ => Ok(()),
    };
    match (live_err, cleanup_res) {
        (Some(err), _) => Err(err),
        (None, Err(err)) => Err(err),
        (None, Ok(())) => Ok(()),
    }
}

struct SharedAssets(Arc<dyn AssetSource>);

impl AssetSource for SharedAssets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        self.0.load(path)
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        self.0.list(path)
    }
}

#[cfg(test)]
mod tests;
