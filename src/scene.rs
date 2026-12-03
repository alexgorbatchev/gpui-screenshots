//! Scene declarations describing a window size, theme, root view, and steps.

use gpui::{App, Entity, HeadlessAppContext, Render, Window, WindowAppearance};

use crate::cli::{LogicalSize, SceneInfo, Theme};
use crate::driver::Driver;

pub(crate) type PrepareFn<Env> = Box<dyn Fn(&Env, &mut HeadlessAppContext) -> anyhow::Result<()>>;
pub(crate) type ViewFn<Env, V> = Box<dyn Fn(&Env, &mut Window, &mut App) -> Entity<V>>;
pub(crate) type StepFn<Env, V> = Box<dyn Fn(&mut Driver<'_, V>, &Env) -> anyhow::Result<()>>;

/// A named screenshot scene with default window size, appearance, view builder,
/// and ordered interaction steps.
///
/// Scenes default to `1400x940` logical pixels and [`WindowAppearance::Dark`].
pub struct Scene<Env, V> {
    pub(crate) name: String,
    pub(crate) size: LogicalSize,
    pub(crate) appearance: WindowAppearance,
    pub(crate) prepare: Option<PrepareFn<Env>>,
    pub(crate) view: Option<ViewFn<Env, V>>,
    pub(crate) steps: Vec<StepFn<Env, V>>,
}

impl<Env, V: Render + 'static> Scene<Env, V> {
    /// Creates a new scene with the default size (`1400x940`) and dark appearance.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            size: LogicalSize::default(),
            appearance: WindowAppearance::Dark,
            prepare: None,
            view: None,
            steps: Vec::new(),
        }
    }

    /// Sets the scene's default logical window size in pixels.
    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.size = LogicalSize::new(width, height);
        self
    }

    /// Sets the scene's default appearance to [`WindowAppearance::Dark`].
    pub fn dark(mut self) -> Self {
        self.appearance = WindowAppearance::Dark;
        self
    }

    /// Sets the scene's default appearance to [`WindowAppearance::Light`].
    pub fn light(mut self) -> Self {
        self.appearance = WindowAppearance::Light;
        self
    }

    /// Sets the scene's default [`WindowAppearance`].
    pub fn appearance(mut self, appearance: WindowAppearance) -> Self {
        self.appearance = appearance;
        self
    }

    /// Registers an optional fallible preparation hook that runs in headless mode
    /// immediately before opening this scene's window.
    ///
    /// Use this when a scene needs fallible per-scene fixture setup (such as
    /// creating temporary files or resetting shared state) before [`Scene::view`]
    /// builds the root view.
    pub fn prepare(
        mut self,
        f: impl Fn(&Env, &mut HeadlessAppContext) -> anyhow::Result<()> + 'static,
    ) -> Self {
        self.prepare = Some(Box::new(f));
        self
    }

    /// Sets the root view builder for this scene.
    ///
    /// GPUI's `open_window` requires an infallible root-view constructor so the
    /// opened window keeps a genuine [`gpui::WindowHandle<V>`] without wrapper
    /// elements. Perform fallible per-scene preparation in [`Scene::prepare`] or
    /// [`Scene::step`]. If omitted, the runner falls back to
    /// [`Runner::default_view`](crate::Runner::default_view).
    pub fn view(mut self, f: impl Fn(&Env, &mut Window, &mut App) -> Entity<V> + 'static) -> Self {
        self.view = Some(Box::new(f));
        self
    }

    /// Appends an interaction step to execute after opening the window and
    /// applying the scene's appearance.
    ///
    /// Steps run in registration order. After each step succeeds, the runner
    /// settles layout with `run_until_parked -> window.refresh -> run_until_parked`.
    pub fn step(
        mut self,
        f: impl Fn(&mut Driver<'_, V>, &Env) -> anyhow::Result<()> + 'static,
    ) -> Self {
        self.steps.push(Box::new(f));
        self
    }

    /// Returns the scene name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns metadata describing this scene.
    pub fn info(&self) -> SceneInfo {
        SceneInfo {
            name: self.name.clone(),
            logical_width: self.size.width,
            logical_height: self.size.height,
            theme: Theme::from_appearance(self.appearance),
        }
    }
}
