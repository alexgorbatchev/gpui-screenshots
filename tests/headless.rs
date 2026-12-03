//! End-to-end headless GPUI rendering and interaction integration tests.
//!
//! Configured with `harness = false` so tests execute on the OS main thread on
//! both Linux and macOS (where AppKit requires platform creation on the main thread).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use cli_command_kit::clap::Command;
use cli_command_kit::{HelpOptions, Mode, setup};
use gpui::{
    AppContext as _, Context, FocusHandle, Global, InteractiveElement as _, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement, Render, Styled,
    Window, WindowAppearance, div, px, rgb,
};
use gpui_screenshots::{
    CaptureOptions, CaptureRecord, LogicalSize, Runner, Scene, Theme, register_help, subcommand,
};

#[derive(Clone, Copy)]
struct TestTheme(WindowAppearance);

impl Global for TestTheme {}

struct TestFixture {
    marker: String,
    prepared: Rc<RefCell<Vec<String>>>,
    before_capture_count: Rc<RefCell<usize>>,
    cleaned_up: Arc<AtomicBool>,
}

struct InteractiveView {
    focus: FocusHandle,
    marker: String,
    hovered: bool,
    clicks: usize,
    command_clicks: usize,
    double_clicks: usize,
    right_clicks: usize,
    keys: Vec<String>,
    typed: String,
    timer_fired: bool,
    async_ready: Arc<AtomicBool>,
}

impl InteractiveView {
    fn new(marker: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let async_ready = Arc::new(AtomicBool::new(false));
        Self {
            focus,
            marker,
            hovered: false,
            clicks: 0,
            command_clicks: 0,
            double_clicks: 0,
            right_clicks: 0,
            keys: Vec::new(),
            typed: String::new(),
            timer_fired: false,
            async_ready,
        }
    }

    fn schedule_timer(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            let _ = this.update(cx, |view, cx| {
                view.timer_fired = true;
                cx.notify();
            });
        })
        .detach();
    }

    fn start_background_flag(&self) {
        let ready = self.async_ready.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(25));
            ready.store(true, Ordering::SeqCst);
        });
    }
}

impl Render for InteractiveView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_light = matches!(
            cx.try_global::<TestTheme>()
                .map(|t| t.0)
                .unwrap_or(WindowAppearance::Dark),
            WindowAppearance::Light | WindowAppearance::VibrantLight
        );
        let bg = if is_light { 0xf4f6f8 } else { 0x12141a };
        let card = if is_light { 0xffffff } else { 0x1e2430 };
        let accent = if self.timer_fired { 0x22c55e } else { 0x3b82f6 };
        let fg = if is_light { 0x0f172a } else { 0xf8fafc };

        div()
            .size_full()
            .track_focus(&self.focus)
            .bg(rgb(bg))
            .text_color(rgb(fg))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if let Some(ch) = &event.keystroke.key_char {
                    this.typed.push_str(ch);
                } else {
                    this.keys.push(event.keystroke.key.clone());
                }
                cx.notify();
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let x: f32 = event.position.x.into();
                let y: f32 = event.position.y.into();
                this.hovered = (40.0..=260.0).contains(&x) && (40.0..=160.0).contains(&y);
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    if event.click_count >= 2 {
                        this.double_clicks += 1;
                    } else if event.modifiers.platform || event.modifiers.control {
                        this.command_clicks += 1;
                    } else {
                        this.clicks += 1;
                    }
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    this.right_clicks += 1;
                    cx.notify();
                }),
            )
            .p(px(40.0))
            .child(
                div()
                    .w(px(220.0))
                    .h(px(120.0))
                    .rounded(px(12.0))
                    .bg(rgb(card))
                    .border_2()
                    .border_color(rgb(accent))
                    .p(px(16.0))
                    .child(format!(
                        "{}: c={} cmd={} dbl={} r={}",
                        self.marker,
                        self.clicks,
                        self.command_clicks,
                        self.double_clicks,
                        self.right_clicks
                    )),
            )
    }
}

fn mean_luma(path: &std::path::Path) -> f32 {
    let img = image::open(path).expect("decode saved PNG").to_rgba8();
    let total: u64 = img
        .pixels()
        .map(|p| u64::from(p[0]) + u64::from(p[1]) + u64::from(p[2]))
        .sum();
    total as f32 / (img.width() as f32 * img.height() as f32 * 3.0)
}

fn test_driver_interactions_and_captures() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let out_dir = tmp.path().join("shots");
    let manifest_path = tmp.path().join("custom-manifest.json");
    let cleaned_up = Arc::new(AtomicBool::new(false));
    let cleaned_flag = cleaned_up.clone();
    let prepared = Rc::new(RefCell::new(Vec::new()));
    let prepared_ref = prepared.clone();
    let before_count = Rc::new(RefCell::new(0usize));
    let before_ref = before_count.clone();

    let records = Runner::with_setup("harness", move |_cx| {
        Ok(TestFixture {
            marker: "demo".into(),
            prepared: prepared_ref,
            before_capture_count: before_ref,
            cleaned_up: cleaned_flag,
        })
    })
    .init(|cx| {
        cx.set_global(TestTheme(WindowAppearance::Dark));
        Ok(())
    })
    .on_appearance(|appearance, cx| {
        cx.set_global(TestTheme(appearance));
    })
    .before_capture(|driver, env| {
        *env.before_capture_count.borrow_mut() += 1;
        driver.sleep(Duration::from_millis(1));
        driver.settle()?;
        Ok(())
    })
    .cleanup(|env| {
        env.cleaned_up.store(true, Ordering::SeqCst);
        Ok(())
    })
    .scene(
        Scene::<TestFixture, _>::new("dark-base")
            .size(400.0, 240.0)
            .dark()
            .prepare(|env, _| {
                env.prepared.borrow_mut().push("dark-base".into());
                Ok(())
            })
            .view(|env, window, cx| {
                cx.new(|cx| InteractiveView::new(env.marker.clone(), window, cx))
            }),
    )
    .scene(
        Scene::<TestFixture, _>::new("light-base")
            .size(400.0, 240.0)
            .light()
            .view(|env, window, cx| {
                cx.new(|cx| InteractiveView::new(env.marker.clone(), window, cx))
            }),
    )
    .scene(
        Scene::<TestFixture, _>::new("driven")
            .size(400.0, 240.0)
            .dark()
            .view(|env, window, cx| {
                cx.new(|cx| InteractiveView::new(env.marker.clone(), window, cx))
            })
            .step(|driver, _| {
                driver.hover(100.0, 80.0)?;
                assert!(driver.read_view(|v, _| v.hovered)?);

                driver.click(100.0, 80.0)?;
                // Pointer moves away to (1, 1) after left click so hover clears.
                assert!(!driver.read_view(|v, _| v.hovered)?);
                assert_eq!(driver.read_view(|v, _| v.clicks)?, 1);

                driver.command_click(100.0, 80.0)?;
                assert_eq!(driver.read_view(|v, _| v.command_clicks)?, 1);

                driver.double_click(100.0, 80.0)?;
                assert_eq!(driver.read_view(|v, _| v.double_clicks)?, 1);

                driver.right_click(100.0, 80.0)?;
                assert_eq!(driver.read_view(|v, _| v.right_clicks)?, 1);

                driver.press("up right enter")?;
                assert_eq!(
                    driver.read_view(|v, _| v.keys.clone())?,
                    vec!["up", "right", "enter"]
                );

                // Invalid keystroke reports an error cleanly.
                assert!(driver.press("not-a-valid-key-sequence-").is_err());

                driver.type_text("abc")?;
                assert_eq!(driver.read_view(|v, _| v.typed.clone())?, "abc");

                driver.update_view(|view, _, cx| {
                    view.schedule_timer(cx);
                    view.start_background_flag();
                })?;
                driver.advance(Duration::from_secs(1));
                driver.refresh()?;
                assert!(driver.read_view(|v, _| v.timer_fired)?);

                let waited = driver.until(Duration::from_secs(2), |window, cx| {
                    window
                        .read(cx)
                        .ok()
                        .filter(|view| view.async_ready.load(Ordering::SeqCst))
                        .map(|_| "done")
                })?;
                assert_eq!(waited, "done");

                let timed_out = driver.until(Duration::from_millis(15), |_, _| Option::<()>::None);
                assert!(timed_out.is_err());

                // Escape hatches return live handles.
                let _ = driver.window();
                let _ = driver.handle();
                driver.cx().run_until_parked();
                Ok(())
            }),
    )
    .capture_headless(CaptureOptions {
        output_dir: out_dir.clone(),
        scenes: vec![],
        theme: None,
        size: None,
        manifest_path: Some(manifest_path.clone()),
    })?;

    assert!(cleaned_up.load(Ordering::SeqCst));
    assert_eq!(prepared.borrow().as_slice(), &["dark-base"]);
    assert_eq!(*before_count.borrow(), 3);
    assert_eq!(records.len(), 3);

    for record in &records {
        assert!(record.path.is_absolute());
        assert!(record.path.exists());
        assert_eq!(record.logical_width, 400.0);
        assert_eq!(record.logical_height, 240.0);
        assert!(record.width >= 400);
        assert!(record.height >= 240);
        assert!((record.scale - (record.width as f32 / record.logical_width)).abs() < 1e-3);
        let decoded = image::open(&record.path)?.to_rgba8();
        assert_eq!(decoded.dimensions(), (record.width, record.height));
    }

    let dark_luma = mean_luma(&records[0].path);
    let light_luma = mean_luma(&records[1].path);
    assert!(
        light_luma > dark_luma + 80.0,
        "expected light scene ({light_luma}) to be much brighter than dark scene ({dark_luma})"
    );

    let on_disk: Vec<CaptureRecord> =
        serde_json::from_str(&std::fs::read_to_string(&manifest_path)?)?;
    assert_eq!(on_disk, records);
    Ok(())
}

fn test_cli_capture_overrides_and_composable_dispatch() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let cli_dir = tmp.path().join("cli-shots");

    let mut out = Vec::new();
    Runner::new("demo")
        .init(|cx| {
            cx.set_global(TestTheme(WindowAppearance::Dark));
            Ok(())
        })
        .on_appearance(|appearance, cx| cx.set_global(TestTheme(appearance)))
        .default_view(|_, window, cx| cx.new(|cx| InteractiveView::new("cli".into(), window, cx)))
        .scene(Scene::new("first").size(300.0, 200.0).dark())
        .scene(Scene::new("second").size(300.0, 200.0).dark())
        .run_from(
            [
                "demo",
                "capture",
                cli_dir.to_str().unwrap(),
                "second",
                "first",
                "--theme",
                "light",
                "--size",
                "520x310",
                "--manifest",
                "--json",
            ],
            Mode::Agent,
            &mut out,
        )?;

    let records: Vec<CaptureRecord> = serde_json::from_slice(&out)?;
    assert_eq!(
        records.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
        vec!["second", "first"]
    );
    for record in &records {
        assert_eq!(record.theme, Theme::Light);
        assert_eq!(record.logical_width, 520.0);
        assert_eq!(record.logical_height, 310.0);
        assert_eq!(record.width as f32 / record.scale, 520.0);
        assert_eq!(record.height as f32 / record.scale, 310.0);
        assert!(mean_luma(&record.path) > 150.0);
    }
    let default_manifest = cli_dir.join("manifest.json");
    assert!(default_manifest.exists());

    // Composable mounting under a parent CLI (`mycli debug screenshots capture ...`).
    let mounted_dir = tmp.path().join("mounted");
    let custom_manifest = tmp.path().join("mounted-manifest.json");
    let root = Command::new("mycli").subcommand_required(true).subcommand(
        Command::new("debug")
            .subcommand_required(true)
            .subcommand(subcommand("screenshots")),
    );
    let mut help = HelpOptions {
        disable_completion: true,
        ..Default::default()
    };
    register_help("mycli debug screenshots", &mut help);
    let cmd = setup(root, Mode::Human, &help)?;
    let matches = cmd.try_get_matches_from([
        "mycli",
        "debug",
        "screenshots",
        "capture",
        mounted_dir.to_str().unwrap(),
        "first",
        "--manifest-path",
        custom_manifest.to_str().unwrap(),
    ])?;
    let (_, debug) = matches.subcommand().unwrap();
    let (_, shots) = debug.subcommand().unwrap();

    let mut text_out = Vec::new();
    Runner::new("mycli")
        .init(|cx| {
            cx.set_global(TestTheme(WindowAppearance::Dark));
            Ok(())
        })
        .on_appearance(|appearance, cx| cx.set_global(TestTheme(appearance)))
        .scene(
            Scene::new("first")
                .size(320.0, 200.0)
                .dark()
                .view(|_, window, cx| cx.new(|cx| InteractiveView::new("m".into(), window, cx))),
        )
        .dispatch(shots, Mode::Human, &mut text_out)?;

    let text = String::from_utf8(text_out)?;
    assert!(text.contains("first.png"));
    assert!(text.contains("Manifest:"));
    assert!(custom_manifest.exists());
    Ok(())
}

fn test_cleanup_runs_on_step_and_cleanup_errors() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let cleaned = Arc::new(AtomicBool::new(false));
    let flag = cleaned.clone();

    let err = Runner::new("fail")
        .setup(move |_| Ok(flag))
        .cleanup(|flag| {
            flag.store(true, Ordering::SeqCst);
            Ok(())
        })
        .scene(
            Scene::new("broken")
                .size(200.0, 200.0)
                .view(|_, window, cx| cx.new(|cx| InteractiveView::new("err".into(), window, cx)))
                .step(|_, _| anyhow::bail!("intentional step failure")),
        )
        .capture_headless(CaptureOptions::new(tmp.path().join("fail-out")))
        .unwrap_err();
    assert!(err.to_string().contains("step failed in scene `broken`"));
    assert!(cleaned.load(Ordering::SeqCst));

    let err = Runner::new("cleanup-fail")
        .cleanup(|_| anyhow::bail!("cleanup exploded"))
        .scene(
            Scene::new("ok")
                .size(200.0, 200.0)
                .view(|_, window, cx| cx.new(|cx| InteractiveView::new("ok".into(), window, cx))),
        )
        .capture_headless(CaptureOptions::new(tmp.path().join("cleanup-out")))
        .unwrap_err();
    assert!(err.to_string().contains("cleanup exploded"));

    let prepare_cleaned = Arc::new(AtomicBool::new(false));
    let prepare_flag = prepare_cleaned.clone();
    let err = Runner::new("prepare-fail")
        .setup(move |_| Ok(prepare_flag))
        .cleanup(|flag| {
            flag.store(true, Ordering::SeqCst);
            Ok(())
        })
        .scene(
            Scene::<Arc<AtomicBool>, _>::new("prep")
                .size(200.0, 200.0)
                .prepare(|_, _| anyhow::bail!("fixture unavailable"))
                .view(|_, window, cx| cx.new(|cx| InteractiveView::new("p".into(), window, cx))),
        )
        .capture_headless(CaptureOptions::new(tmp.path().join("prep-out")))
        .unwrap_err();
    assert!(err.to_string().contains("prepare scene `prep`"));
    assert!(prepare_cleaned.load(Ordering::SeqCst));

    let before_cleaned = Arc::new(AtomicBool::new(false));
    let before_flag = before_cleaned.clone();
    let err = Runner::new("before-fail")
        .setup(move |_| Ok(before_flag))
        .before_capture(|_, _| anyhow::bail!("settle hook failed"))
        .cleanup(|flag| {
            flag.store(true, Ordering::SeqCst);
            Ok(())
        })
        .scene(
            Scene::<Arc<AtomicBool>, _>::new("before")
                .size(200.0, 200.0)
                .view(|_, window, cx| cx.new(|cx| InteractiveView::new("b".into(), window, cx))),
        )
        .capture_headless(CaptureOptions::new(tmp.path().join("before-out")))
        .unwrap_err();
    assert!(
        err.to_string()
            .contains("before_capture failed in scene `before`")
    );
    assert!(before_cleaned.load(Ordering::SeqCst));
    Ok(())
}

fn test_agent_text_capture_and_custom_size_display() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().join("agent-out");
    let mut out = Vec::new();
    Runner::new("agent-demo")
        .scene(
            Scene::new("tiny")
                .size(240.0, 160.0)
                .dark()
                .view(|_, window, cx| cx.new(|cx| InteractiveView::new("a".into(), window, cx))),
        )
        .run_from(
            ["agent-demo", "capture", dir.to_str().unwrap(), "--manifest"],
            Mode::Agent,
            &mut out,
        )?;
    let stdout = String::from_utf8(out)?;
    assert!(stdout.contains("tiny path:"));
    assert!(stdout.contains("logical:240x160"));
    assert!(stdout.contains("theme:dark"));
    assert!(stdout.contains("manifest path:"));
    let _: LogicalSize = "240x160".parse().map_err(anyhow::Error::msg)?;
    let _: PathBuf = dir.join("tiny.png");
    Ok(())
}

fn main() -> anyhow::Result<()> {
    let filters: Vec<String> = std::env::args()
        .skip(1)
        .filter(|arg| !arg.starts_with('-'))
        .collect();
    type Case = (&'static str, fn() -> anyhow::Result<()>);
    let cases: [Case; 4] = [
        (
            "driver_interactions_and_captures",
            test_driver_interactions_and_captures,
        ),
        (
            "cli_capture_overrides_and_composable_dispatch",
            test_cli_capture_overrides_and_composable_dispatch,
        ),
        (
            "cleanup_runs_on_step_and_cleanup_errors",
            test_cleanup_runs_on_step_and_cleanup_errors,
        ),
        (
            "agent_text_capture_and_custom_size_display",
            test_agent_text_capture_and_custom_size_display,
        ),
    ];

    let mut ran = 0usize;
    for (name, func) in cases {
        if !filters.is_empty() && !filters.iter().any(|f| name.contains(f)) {
            continue;
        }
        eprint!("headless::{name} ... ");
        func()?;
        eprintln!("ok");
        ran += 1;
    }
    eprintln!("headless test result: ok. {ran} passed; 0 failed");
    Ok(())
}
