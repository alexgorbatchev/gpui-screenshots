use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use cli_command_kit::clap::Command;
use cli_command_kit::{HelpOptions, Mode, setup};
use gpui::{
    AppContext as _, AssetSource, Context, IntoElement, Render, SharedString, TestAppContext,
    Window, WindowAppearance, div,
};

use super::*;
use crate::{Scene, register_help, subcommand};

struct StubView;

impl Render for StubView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

struct MemoryAssets;

impl AssetSource for MemoryAssets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        if path == "hello.txt" {
            Ok(Some(Cow::Borrowed(b"world")))
        } else {
            Ok(None)
        }
    }

    fn list(&self, _path: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(vec!["hello.txt".into()])
    }
}

#[test]
fn standalone_help_list_and_invalid_args() {
    let runner = Runner::<(), StubView>::new("demo")
        .about("Demo screenshots")
        .scene(
            Scene::new("overview")
                .size(1200.0, 800.0)
                .dark()
                .view(|_, _, cx| cx.new(|_| StubView)),
        )
        .scene(
            Scene::new("settings")
                .size(900.0, 600.0)
                .light()
                .view(|_, _, cx| cx.new(|_| StubView)),
        );

    let mut out = Vec::new();
    runner
        .run_from(["demo", "--help"], Mode::Human, &mut out)
        .unwrap();
    let help = String::from_utf8(out).unwrap();
    assert!(help.contains("Demo screenshots"));
    assert!(help.contains("list"));
    assert!(help.contains("capture"));
    assert!(help.contains("live"));

    let mut out = Vec::new();
    Runner::<(), StubView>::new("demo")
        .scene(Scene::new("overview").size(1200.0, 800.0).dark())
        .scene(Scene::new("settings").size(900.0, 600.0).light())
        .run_from(["demo", "list", "--json"], Mode::Agent, &mut out)
        .unwrap();
    let infos: Vec<SceneInfo> = serde_json::from_slice(&out).unwrap();
    assert_eq!(infos.len(), 2);
    assert_eq!(infos[0].name, "overview");
    assert_eq!(infos[1].theme, Theme::Light);

    let mut out = Vec::new();
    let err = Runner::<(), StubView>::new("demo")
        .run_from(
            ["demo", "capture", "/tmp/out", "--theme", "neon"],
            Mode::Human,
            &mut out,
        )
        .unwrap_err();
    assert!(err.to_string().contains("neon"));
}

#[test]
fn registry_and_selection_validation_errors() {
    let mut out = Vec::new();
    let err = Runner::<(), StubView>::new("demo")
        .scene(Scene::new("dup"))
        .scene(Scene::new("dup"))
        .run_from(["demo", "list"], Mode::Agent, &mut out)
        .unwrap_err();
    assert!(err.to_string().contains("duplicate scene name `dup`"));

    for bad in ["", ".", "..", "a/b", "a\\b", "a\0b"] {
        let mut out = Vec::new();
        let err = Runner::<(), StubView>::new("demo")
            .scene(Scene::new(bad))
            .run_from(["demo", "list"], Mode::Agent, &mut out)
            .unwrap_err();
        assert!(
            err.to_string().contains("invalid scene name"),
            "expected invalid name error for `{bad}`"
        );
    }

    let err = Runner::<(), StubView>::new("demo")
        .scene(Scene::new("overview").view(|_, _, cx| cx.new(|_| StubView)))
        .capture_headless(CaptureOptions {
            output_dir: PathBuf::from("/tmp/unused"),
            scenes: vec!["missing".into()],
            theme: None,
            size: None,
            manifest_path: None,
        })
        .unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("unknown scene `missing`"));
    assert!(msg.contains("overview"));

    let err = Runner::<(), StubView>::new("demo")
        .capture_headless(CaptureOptions {
            output_dir: PathBuf::from("/tmp/unused"),
            scenes: vec!["missing".into()],
            theme: None,
            size: None,
            manifest_path: None,
        })
        .unwrap_err();
    assert!(err.to_string().contains("(none registered)"));

    let err = Runner::<(), StubView>::new("demo")
        .scene(Scene::new("noview"))
        .capture_headless(CaptureOptions::new("/tmp/unused"))
        .unwrap_err();
    assert!(
        err.to_string()
            .contains("scene `noview` has no view builder")
    );

    let err = Runner::<(), StubView>::new("demo")
        .scene(
            Scene::new("badsize")
                .size(0.0, 100.0)
                .view(|_, _, cx| cx.new(|_| StubView)),
        )
        .capture_headless(CaptureOptions::new("/tmp/unused"))
        .unwrap_err();
    assert!(err.to_string().contains("at least 1px"));

    let err = Runner::<(), StubView>::new("demo")
        .scene(Scene::new("ok").view(|_, _, cx| cx.new(|_| StubView)))
        .capture_headless(CaptureOptions {
            output_dir: PathBuf::from("/tmp/unused"),
            scenes: vec![],
            theme: None,
            size: Some(LogicalSize::new(f32::NAN, 100.0)),
            manifest_path: None,
        })
        .unwrap_err();
    assert!(err.to_string().contains("finite"));
}

#[test]
fn live_validation_errors_before_opening_window() {
    let mut out = Vec::new();
    let err = Runner::<(), StubView>::new("demo")
        .setup(|_| Ok(42usize))
        .scene(Scene::new("overview").view(|_, _, cx| cx.new(|_| StubView)))
        .run_from(
            [
                "demo", "live", "overview", "--theme", "light", "--size", "640x480",
            ],
            Mode::Human,
            &mut out,
        )
        .unwrap_err();
    assert!(err.to_string().contains("live mode is not configured"));

    let prepared = Runner::<(), StubView>::new("demo")
        .scene(
            Scene::new("overview")
                .size(800.0, 600.0)
                .dark()
                .view(|_, _, cx| cx.new(|_| StubView)),
        )
        .prepare_live(
            "overview",
            Some(Theme::Light),
            Some(LogicalSize::new(640.0, 480.0)),
        )
        .unwrap();
    assert_eq!(
        prepared.launch.effective_size,
        LogicalSize::new(640.0, 480.0)
    );
    assert_eq!(
        prepared.launch.effective_appearance,
        WindowAppearance::Light
    );

    assert!(
        Runner::<(), StubView>::new("demo")
            .scene(Scene::new("overview").view(|_, _, cx| cx.new(|_| StubView)))
            .prepare_live("overview", None, Some(LogicalSize::new(0.0, 100.0)))
            .is_err()
    );

    let mut out = Vec::new();
    let err = Runner::<(), StubView>::new("demo")
        .scene(Scene::new("overview"))
        .run_from(["demo", "live", "overview"], Mode::Human, &mut out)
        .unwrap_err();
    assert!(
        err.to_string()
            .contains("scene `overview` has no view builder")
    );

    let mut out = Vec::new();
    let err = Runner::<(), StubView>::new("demo")
        .scene(Scene::new("overview").view(|_, _, cx| cx.new(|_| StubView)))
        .run_from(["demo", "live", "nope"], Mode::Human, &mut out)
        .unwrap_err();
    assert!(err.to_string().contains("unknown scene `nope`"));
}

#[test]
fn open_live_window_and_finish_live_work_on_test_app() {
    let cx = TestAppContext::single();
    let appearances = Rc::new(RefCell::new(Vec::new()));
    let seen = appearances.clone();
    let init_called = Rc::new(RefCell::new(false));
    let init_flag = init_called.clone();

    let env = cx
        .update(|cx| {
            open_live_window(
                cx,
                LiveLaunch {
                    init: Some(Box::new(move |_| {
                        *init_flag.borrow_mut() = true;
                        Ok(())
                    })),
                    live_setup: Box::new(|_| Ok("fixture".to_owned())),
                    on_appearance: Some(Box::new(move |appearance, _| {
                        seen.borrow_mut().push(appearance);
                    })),
                    view_fn: Box::new(|_, _, cx| cx.new(|_| StubView)),
                    effective_size: LogicalSize::new(640.0, 480.0),
                    effective_appearance: WindowAppearance::Light,
                },
            )
        })
        .unwrap();
    cx.run_until_parked();

    assert_eq!(env, "fixture");
    assert!(*init_called.borrow());
    assert!(
        appearances
            .borrow()
            .iter()
            .all(|a| *a == WindowAppearance::Light)
    );
    assert!(!appearances.borrow().is_empty());

    let err = cx
        .update(|cx| {
            open_live_window(
                cx,
                LiveLaunch::<(), StubView> {
                    init: Some(Box::new(|_| anyhow::bail!("init failed"))),
                    live_setup: Box::new(|_| Ok(())),
                    on_appearance: None,
                    view_fn: Box::new(|_, _, cx| cx.new(|_| StubView)),
                    effective_size: LogicalSize::new(640.0, 480.0),
                    effective_appearance: WindowAppearance::Dark,
                },
            )
        })
        .unwrap_err();
    assert!(err.to_string().contains("init failed"));

    let cleaned = Rc::new(RefCell::new(false));
    let flag = cleaned.clone();
    finish_live(
        None,
        Some(Box::new(move |value: String| {
            assert_eq!(value, "fixture");
            *flag.borrow_mut() = true;
            Ok(())
        })),
        Some(env),
    )
    .unwrap();
    assert!(*cleaned.borrow());

    let err = finish_live::<()>(Some(anyhow::anyhow!("boom")), None, None).unwrap_err();
    assert!(err.to_string().contains("boom"));

    let err = finish_live(
        None,
        Some(Box::new(|_: ()| anyhow::bail!("cleanup failed"))),
        Some(()),
    )
    .unwrap_err();
    assert!(err.to_string().contains("cleanup failed"));
}

#[test]
fn shared_assets_delegates_load_and_list() {
    let assets = SharedAssets(Arc::new(MemoryAssets));
    assert_eq!(
        assets.load("hello.txt").unwrap().unwrap().as_ref(),
        b"world"
    );
    assert!(assets.load("missing.txt").unwrap().is_none());
    assert_eq!(
        assets.list("").unwrap(),
        vec![SharedString::from("hello.txt")]
    );
}

#[test]
fn composable_dispatch_list_and_unhandled_subcommand() {
    let root = Command::new("tool").subcommand_required(true).subcommand(
        Command::new("debug")
            .subcommand_required(true)
            .subcommand(subcommand("screenshots")),
    );
    let mut options = HelpOptions {
        disable_completion: true,
        ..Default::default()
    };
    register_help("tool debug screenshots", &mut options);
    let cmd = setup(root, Mode::Agent, &options).unwrap();

    let matches = cmd
        .clone()
        .try_get_matches_from(["tool", "debug", "screenshots", "list"])
        .unwrap();
    let (_, debug) = matches.subcommand().unwrap();
    let (_, shots) = debug.subcommand().unwrap();

    let mut out = Vec::new();
    Runner::<(), StubView>::new("tool")
        .scene(Scene::new("alpha").size(800.0, 600.0).dark())
        .dispatch(shots, Mode::Agent, &mut out)
        .unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "alpha size:800x600 theme:dark\n"
    );

    // Passing a mismatched ArgMatches (the parent `debug` matches) surfaces a clean error.
    let mut out = Vec::new();
    let err = Runner::<(), StubView>::new("tool")
        .dispatch(debug, Mode::Human, &mut out)
        .unwrap_err();
    assert!(err.to_string().contains("unhandled screenshots subcommand"));
}

#[test]
fn scene_builders_and_runner_chaining() {
    let runner = Runner::with_setup("app", |_| Ok(123u32))
        .assets(MemoryAssets)
        .live_setup(|_| Ok(456u32))
        .init(|_| Ok(()))
        .on_appearance(|_, _| {})
        .default_view(|_, _, cx| cx.new(|_| StubView))
        .before_capture(|_, _| Ok(()))
        .cleanup(|_| Ok(()))
        .exit_after_capture(false)
        .scenes([
            Scene::new("first").appearance(WindowAppearance::VibrantLight),
            Scene::new("second")
                .size(500.0, 400.0)
                .prepare(|_, _| Ok(()))
                .step(|_, _| Ok(())),
        ]);
    let infos = runner.scenes_info();
    assert_eq!(infos.len(), 2);
    assert_eq!(infos[0].theme, Theme::Light);
    assert_eq!(infos[1].logical_width, 500.0);
    assert_eq!(infos[1].logical_height, 400.0);
}

#[test]
fn ignore_broken_pipe_swallows_only_broken_pipe_io_errors() {
    struct FailingWriter(std::io::ErrorKind);
    impl std::io::Write for FailingWriter {
        fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::new(self.0, "simulated write failure"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let broken = Runner::<(), StubView>::new("demo")
        .scene(Scene::new("overview"))
        .run_from(
            ["demo", "list"],
            Mode::Agent,
            &mut FailingWriter(std::io::ErrorKind::BrokenPipe),
        );
    assert!(broken.is_err());
    ignore_broken_pipe(broken).unwrap();

    let denied = Runner::<(), StubView>::new("demo")
        .scene(Scene::new("overview"))
        .run_from(
            ["demo", "list"],
            Mode::Agent,
            &mut FailingWriter(std::io::ErrorKind::PermissionDenied),
        );
    assert!(ignore_broken_pipe(denied).is_err());
    ignore_broken_pipe(Ok(())).unwrap();
}
