//! Headless window input, clock, polling, and view-update helpers.

use std::time::{Duration, Instant};

use anyhow::Context as _;
use gpui::{
    AnyWindowHandle, App, Context, HeadlessAppContext, KeyDownEvent, KeyUpEvent, Keystroke,
    Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, Render,
    Window, WindowHandle, point, px,
};

const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// Drives one open headless GPUI window during [`Scene::step`](crate::Scene::step)
/// and [`Runner::before_capture`](crate::Runner::before_capture) callbacks.
pub struct Driver<'a, V> {
    cx: &'a mut HeadlessAppContext,
    window: WindowHandle<V>,
}

impl<'a, V: Render + 'static> Driver<'a, V> {
    pub(crate) fn new(cx: &'a mut HeadlessAppContext, window: WindowHandle<V>) -> Self {
        Self { cx, window }
    }

    /// Moves the pointer to logical coordinates `(x, y)` without pressing a button.
    pub fn hover(&mut self, x: f32, y: f32) -> anyhow::Result<()> {
        self.refresh()?;
        self.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent {
            position: point(px(x), px(y)),
            pressed_button: None,
            modifiers: Modifiers::default(),
        }))
    }

    /// Left-clicks at logical coordinates `(x, y)` and moves the pointer away to
    /// `(1.0, 1.0)` so hover highlights do not linger in the screenshot.
    pub fn click(&mut self, x: f32, y: f32) -> anyhow::Result<()> {
        self.left_clicks(x, y, 1, false)
    }

    /// Left-clicks at `(x, y)` while holding the platform command modifier
    /// (`platform` on macOS, `control` elsewhere), then moves the pointer away
    /// to `(1.0, 1.0)`.
    pub fn command_click(&mut self, x: f32, y: f32) -> anyhow::Result<()> {
        self.left_clicks(x, y, 1, true)
    }

    /// Double-clicks the left mouse button at `(x, y)` and moves the pointer away
    /// to `(1.0, 1.0)`.
    pub fn double_click(&mut self, x: f32, y: f32) -> anyhow::Result<()> {
        self.left_clicks(x, y, 2, false)
    }

    /// Right-clicks at logical coordinates `(x, y)`.
    pub fn right_click(&mut self, x: f32, y: f32) -> anyhow::Result<()> {
        self.refresh()?;
        let position = point(px(x), px(y));
        let modifiers = Modifiers::none();
        let events = [
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                pressed_button: None,
                modifiers,
            }),
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Right,
                position,
                modifiers,
                click_count: 1,
                first_mouse: false,
            }),
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Right,
                position,
                modifiers,
                click_count: 1,
            }),
        ];
        for event in events {
            self.dispatch_event(event)?;
        }
        Ok(())
    }

    /// Dispatches space-separated GPUI keystrokes (for example `"up right down enter"`),
    /// sending `KeyDown` and `KeyUp` and parking after each keystroke.
    pub fn press(&mut self, keys: &str) -> anyhow::Result<()> {
        let os = self.cx.update(|cx| cx.platform_info().os);
        for token in keys.split_whitespace() {
            let keystroke = Keystroke::parse_with_os(token, os)
                .with_context(|| format!("invalid keystroke `{token}`"))?;
            let down = KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: false,
                prefer_character_input: false,
            };
            let up = KeyUpEvent { keystroke };
            let handle = self.handle();
            self.cx.update(|cx| {
                handle.update(cx, |_, window, cx| {
                    window.dispatch_event(PlatformInput::KeyDown(down), cx);
                    window.dispatch_event(PlatformInput::KeyUp(up), cx);
                })
            })?;
            self.cx.run_until_parked();
        }
        Ok(())
    }

    /// Types literal text into the focused element by dispatching one keystroke
    /// with `key_char` set per character, then parks.
    pub fn type_text(&mut self, text: &str) -> anyhow::Result<()> {
        let handle = self.handle();
        self.cx.update(|cx| {
            handle.update(cx, |_, window, cx| {
                for character in text.chars() {
                    window.dispatch_keystroke(
                        Keystroke {
                            key: character.to_string(),
                            key_char: Some(character.to_string()),
                            ..Keystroke::default()
                        },
                        cx,
                    );
                }
            })
        })?;
        self.cx.run_until_parked();
        Ok(())
    }

    /// Advances GPUI's simulated application clock by `duration`.
    pub fn advance(&mut self, duration: Duration) {
        self.cx.advance_clock(duration);
    }

    /// Sleeps the current OS thread for `duration` (useful for third-party
    /// animations tied to wall-clock `Instant::now()`).
    pub fn sleep(&mut self, duration: Duration) {
        std::thread::sleep(duration);
    }

    /// Refreshes the window and runs pending tasks until parked.
    pub fn refresh(&mut self) -> anyhow::Result<()> {
        let handle = self.handle();
        self.cx
            .update(|cx| handle.update(cx, |_, window, _| window.refresh()))?;
        self.cx.run_until_parked();
        Ok(())
    }

    /// Runs two `run_until_parked -> window.refresh -> run_until_parked` passes
    /// so newly opened overlays, menus, and deferred frames finish layout.
    pub fn settle(&mut self) -> anyhow::Result<()> {
        for _ in 0..2 {
            self.cx.run_until_parked();
            self.refresh()?;
        }
        Ok(())
    }

    /// Polls `predicate` every 10 ms after parking pending tasks until it returns
    /// `Some(value)` or `timeout` expires.
    pub fn until<T>(
        &mut self,
        timeout: Duration,
        predicate: impl Fn(&WindowHandle<V>, &mut App) -> Option<T>,
    ) -> anyhow::Result<T> {
        let deadline = Instant::now() + timeout;
        loop {
            self.cx.run_until_parked();
            let window = self.window;
            if let Some(found) = self.cx.update(|cx| predicate(&window, cx)) {
                return Ok(found);
            }
            let now = Instant::now();
            if now >= deadline {
                anyhow::bail!("timed out waiting for condition after {timeout:?}");
            }
            let remaining = deadline.saturating_duration_since(now);
            std::thread::sleep(remaining.min(POLL_INTERVAL));
        }
    }

    /// Updates the window's root view directly.
    pub fn update_view<R>(
        &mut self,
        f: impl FnOnce(&mut V, &mut Window, &mut Context<V>) -> R,
    ) -> anyhow::Result<R> {
        let window = self.window;
        self.cx.update(|cx| window.update(cx, f))
    }

    /// Reads the window's root view directly.
    pub fn read_view<R>(&mut self, f: impl FnOnce(&V, &App) -> R) -> anyhow::Result<R> {
        let window = self.window;
        self.cx.update(|cx| {
            let view = window.read(cx)?;
            Ok(f(view, cx))
        })
    }

    /// Returns mutable access to the underlying [`HeadlessAppContext`].
    pub fn cx(&mut self) -> &mut HeadlessAppContext {
        self.cx
    }

    /// Returns the typed [`WindowHandle<V>`] for the open scene window.
    pub fn window(&self) -> WindowHandle<V> {
        self.window
    }

    /// Returns the type-erased [`AnyWindowHandle`] for the open scene window.
    pub fn handle(&self) -> AnyWindowHandle {
        self.window.into()
    }

    fn left_clicks(&mut self, x: f32, y: f32, presses: usize, command: bool) -> anyhow::Result<()> {
        self.refresh()?;
        let position = point(px(x), px(y));
        let is_mac = self.cx.update(|cx| cx.platform_info().is_mac());
        let modifiers = Modifiers {
            platform: command && is_mac,
            control: command && !is_mac,
            ..Default::default()
        };
        let mut events = vec![PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers,
        })];
        for click_count in 1..=presses {
            events.push(PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position,
                modifiers,
                click_count,
                first_mouse: false,
            }));
            events.push(PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position,
                modifiers,
                click_count,
            }));
        }
        // Move away so hover highlights do not stick in the captured frame.
        events.push(PlatformInput::MouseMove(MouseMoveEvent {
            position: point(px(1.0), px(1.0)),
            pressed_button: None,
            modifiers: Modifiers::default(),
        }));
        for event in events {
            self.dispatch_event(event)?;
        }
        Ok(())
    }

    fn dispatch_event(&mut self, event: PlatformInput) -> anyhow::Result<()> {
        let handle = self.handle();
        self.cx.update(|cx| {
            handle.update(cx, |_, window, cx| {
                window.dispatch_event(event, cx);
            })
        })?;
        self.cx.run_until_parked();
        Ok(())
    }
}
