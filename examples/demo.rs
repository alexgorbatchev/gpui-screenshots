//! Minimal GPUI app demonstrating `gpui-screenshots` in headless and live modes.
//!
//! Run `cargo run --example demo -- list`, `cargo run --example demo -- capture .tmp/demo`,
//! or `cargo run --example demo -- live overview`.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, Context, FocusHandle, Global, InteractiveElement as _, IntoElement,
    KeyDownEvent, MouseButton, ParentElement, Render, SharedString, Styled, Window,
    WindowAppearance, div, px, rgb,
};
use gpui_screenshots::{Runner, Scene};

#[derive(Clone, Copy)]
struct Palette {
    bg: u32,
    surface: u32,
    border: u32,
    fg: u32,
    muted: u32,
    accent: u32,
    accent_fg: u32,
    badge: u32,
}

impl Palette {
    const DARK: Self = Self {
        bg: 0x111318,
        surface: 0x1b1f29,
        border: 0x2e3545,
        fg: 0xf1f5f9,
        muted: 0x94a3b8,
        accent: 0x3b82f6,
        accent_fg: 0xffffff,
        badge: 0x1e293b,
    };

    const LIGHT: Self = Self {
        bg: 0xf8fafc,
        surface: 0xffffff,
        border: 0xcbd5e1,
        fg: 0x0f172a,
        muted: 0x475569,
        accent: 0x2563eb,
        accent_fg: 0xffffff,
        badge: 0xe2e8f0,
    };
}

struct DemoTheme(WindowAppearance);

impl Global for DemoTheme {}

struct DemoView {
    focus: FocusHandle,
    clicks: usize,
    last_action: SharedString,
    typed: String,
    menu_open: bool,
}

impl DemoView {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            focus,
            clicks: 0,
            last_action: "Ready".into(),
            typed: String::new(),
            menu_open: false,
        }
    }

    fn palette(cx: &App) -> Palette {
        let appearance = cx
            .try_global::<DemoTheme>()
            .map(|theme| theme.0)
            .unwrap_or(WindowAppearance::Dark);
        match appearance {
            WindowAppearance::Light | WindowAppearance::VibrantLight => Palette::LIGHT,
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Palette::DARK,
        }
    }
}

impl Render for DemoView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Self::palette(cx);
        let theme_label = match cx
            .try_global::<DemoTheme>()
            .map(|theme| theme.0)
            .unwrap_or(WindowAppearance::Dark)
        {
            WindowAppearance::Light | WindowAppearance::VibrantLight => "Light theme",
            WindowAppearance::Dark | WindowAppearance::VibrantDark => "Dark theme",
        };
        let note_text = if self.typed.is_empty() {
            "Type anywhere to record a note...".to_owned()
        } else {
            self.typed.clone()
        };

        div()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if let Some(ch) = &event.keystroke.key_char {
                    this.typed.push_str(ch);
                    this.last_action = format!("Typed `{}`", this.typed).into();
                } else {
                    this.last_action = format!("Key `{}`", event.keystroke.key).into();
                }
                cx.notify();
            }))
            .bg(rgb(colors.bg))
            .text_color(rgb(colors.fg))
            .p(px(28.0))
            .flex()
            .flex_col()
            .gap(px(20.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(22.0)).child("gpui-screenshots demo"))
                    .child(
                        div()
                            .px(px(10.0))
                            .py(px(4.0))
                            .rounded(px(6.0))
                            .bg(rgb(colors.badge))
                            .text_color(rgb(colors.muted))
                            .text_size(px(13.0))
                            .child(theme_label),
                    ),
            )
            .child(
                div()
                    .bg(rgb(colors.surface))
                    .border_1()
                    .border_color(rgb(colors.border))
                    .rounded(px(10.0))
                    .p(px(20.0))
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .id("increment-btn")
                                    .px(px(14.0))
                                    .py(px(8.0))
                                    .rounded(px(6.0))
                                    .bg(rgb(colors.accent))
                                    .text_color(rgb(colors.accent_fg))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            this.clicks += 1;
                                            this.last_action =
                                                format!("Clicked ({})", this.clicks).into();
                                            cx.notify();
                                        }),
                                    )
                                    .on_mouse_down(
                                        MouseButton::Right,
                                        cx.listener(|this, _, _, cx| {
                                            this.menu_open = !this.menu_open;
                                            this.last_action = "Context menu".into();
                                            cx.notify();
                                        }),
                                    )
                                    .child(format!("Clicks: {}", self.clicks)),
                            )
                            .child(
                                div()
                                    .text_color(rgb(colors.muted))
                                    .child(format!("Status: {}", self.last_action)),
                            ),
                    )
                    .child(
                        div()
                            .px(px(12.0))
                            .py(px(10.0))
                            .rounded(px(6.0))
                            .bg(rgb(colors.bg))
                            .border_1()
                            .border_color(rgb(colors.border))
                            .text_color(rgb(if self.typed.is_empty() {
                                colors.muted
                            } else {
                                colors.fg
                            }))
                            .child(note_text),
                    )
                    .when(self.menu_open, |panel| {
                        panel.child(
                            div()
                                .px(px(12.0))
                                .py(px(8.0))
                                .rounded(px(6.0))
                                .bg(rgb(colors.badge))
                                .border_1()
                                .border_color(rgb(colors.accent))
                                .child("Context menu open: Reset / Copy / Close"),
                        )
                    }),
            )
    }
}

fn main() -> anyhow::Result<()> {
    Runner::new("demo")
        .about("Render demo GPUI scenes to PNG files or open them live")
        .init(|cx| {
            cx.set_global(DemoTheme(WindowAppearance::Dark));
            Ok(())
        })
        .on_appearance(|appearance, cx| {
            cx.set_global(DemoTheme(appearance));
        })
        .default_view(|_, window, cx| cx.new(|cx| DemoView::new(window, cx)))
        .scene(Scene::new("overview").size(800.0, 420.0).dark())
        .scene(Scene::new("overview-light").size(800.0, 420.0).light())
        .scene(
            Scene::new("interactive")
                .size(800.0, 420.0)
                .dark()
                .step(|driver, _| {
                    driver.click(96.0, 114.0)?;
                    driver.right_click(96.0, 114.0)?;
                    driver.press("enter")?;
                    driver.type_text("hello gpui")?;
                    Ok(())
                }),
        )
        .run()
}
