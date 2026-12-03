use std::path::{Path, PathBuf};

use cli_command_kit::clap::Command;
use cli_command_kit::{HelpOptions, Mode, setup};
use gpui::WindowAppearance;

use super::*;

#[test]
fn theme_conversions_and_parsing() {
    assert_eq!(Theme::Dark.as_str(), "dark");
    assert_eq!(Theme::Light.as_str(), "light");
    assert_eq!(Theme::Dark.to_string(), "dark");
    assert_eq!(Theme::Light.to_string(), "light");
    assert_eq!(WindowAppearance::from(Theme::Dark), WindowAppearance::Dark);
    assert_eq!(
        WindowAppearance::from(Theme::Light),
        WindowAppearance::Light
    );
    assert_eq!(Theme::from(WindowAppearance::Dark), Theme::Dark);
    assert_eq!(Theme::from(WindowAppearance::VibrantDark), Theme::Dark);
    assert_eq!(Theme::from(WindowAppearance::Light), Theme::Light);
    assert_eq!(Theme::from(WindowAppearance::VibrantLight), Theme::Light);

    assert_eq!("dark".parse::<Theme>().unwrap(), Theme::Dark);
    assert_eq!(" LIGHT ".parse::<Theme>().unwrap(), Theme::Light);
    assert!("sepia".parse::<Theme>().is_err());
}

#[test]
fn logical_size_parsing_and_formatting() {
    assert_eq!(
        LogicalSize::default(),
        LogicalSize::new(DEFAULT_WIDTH, DEFAULT_HEIGHT)
    );
    assert_eq!(LogicalSize::default().to_string(), "1400x940");
    assert_eq!(LogicalSize::new(411.5, 840.0).to_string(), "411.5x840");

    assert_eq!(
        "1280x800".parse::<LogicalSize>().unwrap(),
        LogicalSize::new(1280.0, 800.0)
    );
    assert_eq!(
        " 411X840 ".parse::<LogicalSize>().unwrap(),
        LogicalSize::new(411.0, 840.0)
    );
    for bad in [
        "",
        "1280",
        "1280x800x2",
        "0x800",
        "800x0",
        "-10x500",
        "NaNx500",
        "infx500",
        "abcx500",
        "500xdef",
    ] {
        assert!(bad.parse::<LogicalSize>().is_err(), "should reject `{bad}`");
    }
}

#[test]
fn fold_home_handles_exact_nested_sibling_and_outside() {
    let home = Path::new("/home/dev");
    assert_eq!(fold_home(Path::new("/home/dev"), home), "~");
    assert_eq!(
        fold_home(Path::new("/home/dev/projects/app/out.png"), home),
        format!(
            "~{}projects{}app{}out.png",
            std::path::MAIN_SEPARATOR,
            std::path::MAIN_SEPARATOR,
            std::path::MAIN_SEPARATOR
        )
    );
    assert_eq!(
        fold_home(Path::new("/home/developer/app"), home),
        "/home/developer/app"
    );
    assert_eq!(fold_home(Path::new("/tmp/shots"), home), "/tmp/shots");
}

#[test]
fn list_output_formats_human_agent_and_json() {
    let scenes = vec![
        SceneInfo {
            name: "overview".into(),
            logical_width: 1400.0,
            logical_height: 940.0,
            theme: Theme::Dark,
        },
        SceneInfo {
            name: "mobile-home".into(),
            logical_width: 411.0,
            logical_height: 840.0,
            theme: Theme::Light,
        },
    ];

    let mut human = Vec::new();
    write_list(&scenes, false, Mode::Human, &mut human).unwrap();
    let human = String::from_utf8(human).unwrap();
    assert!(human.contains("SCENE"));
    assert!(human.contains("overview"));
    assert!(human.contains("1400x940"));
    assert!(human.contains("mobile-home"));
    assert!(human.contains("411x840"));

    let mut empty = Vec::new();
    write_list(&[], false, Mode::Human, &mut empty).unwrap();
    assert_eq!(String::from_utf8(empty).unwrap(), "No scenes registered.\n");

    let mut agent = Vec::new();
    write_list(&scenes, false, Mode::Agent, &mut agent).unwrap();
    assert_eq!(
        String::from_utf8(agent).unwrap(),
        "overview size:1400x940 theme:dark\nmobile-home size:411x840 theme:light\n"
    );

    let mut json = Vec::new();
    write_list(&scenes, true, Mode::Human, &mut json).unwrap();
    let parsed: Vec<SceneInfo> = serde_json::from_slice(&json).unwrap();
    assert_eq!(parsed, scenes);
}

#[test]
fn capture_output_and_manifest_writing() {
    let tmp = tempfile::tempdir().unwrap();
    let png = tmp.path().join("overview.png");
    let manifest = tmp.path().join("nested").join("manifest.json");
    let record = CaptureRecord {
        name: "overview".into(),
        path: png.clone(),
        width: 2800,
        height: 1880,
        logical_width: 1400.0,
        logical_height: 940.0,
        scale: 2.0,
        theme: Theme::Dark,
    };

    let mut human = Vec::new();
    write_capture_record(&record, Mode::Human, &mut human).unwrap();
    write_capture_summary(
        std::slice::from_ref(&record),
        Some(&manifest),
        false,
        Mode::Human,
        &mut human,
    )
    .unwrap();
    let human = String::from_utf8(human).unwrap();
    assert!(human.contains("2800x1880"));
    assert!(human.contains("2x"));
    assert!(human.contains("Manifest:"));

    let mut agent = Vec::new();
    write_capture_record(&record, Mode::Agent, &mut agent).unwrap();
    write_capture_summary(
        std::slice::from_ref(&record),
        Some(&manifest),
        false,
        Mode::Agent,
        &mut agent,
    )
    .unwrap();
    let agent = String::from_utf8(agent).unwrap();
    assert!(agent.contains("overview path:"));
    assert!(agent.contains("size:2800x1880"));
    assert!(agent.contains("logical:1400x940"));
    assert!(agent.contains("scale:2"));
    assert!(agent.contains("theme:dark"));
    assert!(agent.contains("manifest path:"));

    let mut json = Vec::new();
    write_capture_summary(
        std::slice::from_ref(&record),
        Some(&manifest),
        true,
        Mode::Agent,
        &mut json,
    )
    .unwrap();
    let parsed: Vec<CaptureRecord> = serde_json::from_slice(&json).unwrap();
    assert_eq!(parsed, vec![record.clone()]);

    write_manifest(std::slice::from_ref(&record), &manifest).unwrap();
    let disk: Vec<CaptureRecord> =
        serde_json::from_str(&std::fs::read_to_string(&manifest).unwrap()).unwrap();
    assert_eq!(disk, vec![record.clone()]);

    // Summary without manifest path in non-JSON mode writes nothing.
    let mut empty = Vec::new();
    write_capture_summary(
        std::slice::from_ref(&record),
        None,
        false,
        Mode::Human,
        &mut empty,
    )
    .unwrap();
    assert!(empty.is_empty());

    // Relative manifest paths resolve to absolute paths.
    let resolved = resolve_manifest_path(Path::new("relative/manifest.json")).unwrap();
    assert!(resolved.is_absolute());
    assert!(resolved.ends_with("relative/manifest.json"));

    // Error paths: file blocking directory creation, directory blocking file write.
    let blocker = tmp.path().join("blocker");
    std::fs::write(&blocker, b"file").unwrap();
    assert!(prepare_output_dir(&blocker).is_err());
    assert!(
        write_manifest(
            std::slice::from_ref(&record),
            &blocker.join("manifest.json")
        )
        .is_err()
    );
    assert!(write_manifest(std::slice::from_ref(&record), tmp.path()).is_err());
}

#[test]
fn composable_subcommand_parses_and_renders_help() {
    let root = Command::new("myapp")
        .about("Example parent CLI")
        .subcommand_required(true)
        .subcommand(
            Command::new("debug")
                .about("Debug helpers")
                .subcommand_required(true)
                .subcommand(subcommand("screenshots")),
        );
    let mut options = HelpOptions {
        disable_completion: true,
        ..Default::default()
    };
    register_help("myapp debug screenshots", &mut options);

    let agent_cmd = setup(root.clone(), Mode::Agent, &options).unwrap();
    let err = agent_cmd
        .clone()
        .try_get_matches_from(["myapp", "debug", "screenshots", "capture", "--help"])
        .unwrap_err();
    let help = err.to_string();
    assert!(help.contains("command: myapp debug screenshots capture"));
    assert!(help.contains("--size WxH:"));
    assert!(help.contains("--theme string:"));
    assert!(help.contains("(values: dark,light)"));

    let matches = agent_cmd
        .try_get_matches_from([
            "myapp",
            "debug",
            "screenshots",
            "capture",
            "/tmp/out",
            "first",
            "second",
            "--theme",
            "light",
            "--size",
            "1280x800",
            "--manifest",
            "--json",
        ])
        .unwrap();
    let (_, debug) = matches.subcommand().unwrap();
    let (_, shots) = debug.subcommand().unwrap();
    let (name, capture) = shots.subcommand().unwrap();
    assert_eq!(name, SUBCOMMAND_CAPTURE);
    assert_eq!(
        capture.get_one::<PathBuf>(ARG_DIR).unwrap(),
        &PathBuf::from("/tmp/out")
    );
    let scenes: Vec<_> = capture
        .get_many::<String>(ARG_SCENES)
        .unwrap()
        .cloned()
        .collect();
    assert_eq!(scenes, vec!["first", "second"]);
    assert_eq!(capture.get_one::<String>(ARG_THEME).unwrap(), "light");
    assert_eq!(
        capture.get_one::<LogicalSize>(ARG_SIZE).unwrap(),
        &LogicalSize::new(1280.0, 800.0)
    );
    assert!(capture.get_flag(ARG_MANIFEST));
    assert!(capture.get_flag(ARG_JSON));
}
