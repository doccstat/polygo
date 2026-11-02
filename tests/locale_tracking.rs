//! Source provenance belongs to each locale, including partial and failed updates.
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn cli(root: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_polygo"));
    cmd.current_dir(root)
        .env("POLYGO_CONFIG_DIR", root.join("cfg"))
        .env("POLYGO_NO_BACKOFF", "1");
    cmd
}

fn success(out: Output) -> Output {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

fn source(root: &Path, text: &str) {
    fs::write(
        root.join("res/values/strings.xml"),
        format!("<resources><string name=\"greeting\">{text}</string></resources>\n"),
    )
    .unwrap();
}

fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("res/values")).unwrap();
    fs::write(
        root.join("polygo.toml"),
        r#"source_locale = "en"
target_locales = ["de", "fr"]
context = false
memory = false
[[files]]
format = "android"
path = "res/values/strings.xml"
locale_path = "res/values-{android_locale}/strings.xml"
[provider]
kind = "mock"
"#,
    )
    .unwrap();
    source(root, "Hello");
    success(cli(root).arg("translate").output().unwrap());
    dir
}

fn status(root: &Path) -> serde_json::Value {
    let out = success(cli(root).args(["status", "--json"]).output().unwrap());
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn selected_locale_update_leaves_other_locale_stale_and_preserves_edits() {
    let dir = project();
    let root = dir.path();
    let de = root.join("res/values-de/strings.xml");
    let fr = root.join("res/values-fr/strings.xml");
    let french = fs::read_to_string(&fr).unwrap();
    source(root, "Goodbye");
    success(
        cli(root)
            .args(["translate", "--locale", "de"])
            .output()
            .unwrap(),
    );
    assert_eq!(fs::read_to_string(&fr).unwrap(), french);
    let state = status(root);
    assert_eq!(state["locales"]["de"]["up_to_date"], 1);
    assert_eq!(state["locales"]["fr"]["stale"], 1);
    let corrected = fs::read_to_string(&de)
        .unwrap()
        .replace("⟦de⟧ Goodbye", "Hand correction");
    fs::write(&de, &corrected).unwrap();
    success(cli(root).arg("translate").output().unwrap());
    assert_eq!(fs::read_to_string(&de).unwrap(), corrected);
    assert!(fs::read_to_string(&fr).unwrap().contains("⟦fr⟧ Goodbye"));
    let log = root.join("mock.log");
    success(
        cli(root)
            .env("POLYGO_MOCK_LOG", &log)
            .arg("translate")
            .output()
            .unwrap(),
    );
    assert!(!log.exists(), "a completed run must be a no-op");
}

#[test]
fn interrupted_source_update_resumes_only_the_unfinished_locale() {
    let dir = project();
    let root = dir.path();
    source(root, "Goodbye");
    let out = cli(root)
        .env("POLYGO_MOCK_PANIC_AFTER", "1")
        .arg("translate")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(70));
    let state = status(root);
    assert_eq!(state["locales"]["de"]["up_to_date"], 1);
    assert_eq!(state["locales"]["fr"]["stale"], 1);
    let log = root.join("mock.log");
    success(
        cli(root)
            .env("POLYGO_MOCK_LOG", &log)
            .arg("translate")
            .output()
            .unwrap(),
    );
    assert_eq!(fs::read_to_string(log).unwrap(), "greeting\n");
    assert!(
        fs::read_to_string(root.join("res/values-fr/strings.xml"))
            .unwrap()
            .contains("Goodbye")
    );
}

#[test]
fn failed_update_is_quarantined_without_advancing_other_locales() {
    let dir = project();
    let root = dir.path();
    source(root, "Goodbye");
    let out = cli(root)
        .env("POLYGO_MOCK_DROP_KEY", "greeting")
        .args(["translate", "--locale", "de"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
    let state = status(root);
    assert_eq!(state["locales"]["de"]["needs_review"], 1);
    assert_eq!(state["locales"]["fr"]["stale"], 1);
    let log = root.join("mock.log");
    success(
        cli(root)
            .env("POLYGO_MOCK_LOG", &log)
            .args(["translate", "--locale", "de"])
            .output()
            .unwrap(),
    );
    assert!(!log.exists(), "quarantine must require an explicit retry");
    success(
        cli(root)
            .args(["translate", "--retry-review"])
            .output()
            .unwrap(),
    );
    for locale in ["de", "fr"] {
        assert_eq!(status(root)["locales"][locale]["up_to_date"], 1);
    }
}

#[test]
fn legacy_cli_migration_requires_consent_and_keeps_corrected_xml() {
    let dir = project();
    let root = dir.path();
    let path = root.join("polygo.lock");
    let mut legacy: toml::Value = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    legacy["version"] = toml::Value::Integer(1);
    for (_, key) in legacy["keys"].as_table_mut().unwrap().iter_mut() {
        key.as_table_mut().unwrap().insert(
            "source".into(),
            toml::Value::String(polygo::core::hash("Hello")),
        );
        for (_, locale) in key["locales"].as_table_mut().unwrap().iter_mut() {
            locale.as_table_mut().unwrap().remove("source");
        }
    }
    let text = toml::to_string(&legacy).unwrap();
    fs::write(&path, &text).unwrap();
    let de = root.join("res/values-de/strings.xml");
    let corrected = fs::read_to_string(&de)
        .unwrap()
        .replace("⟦de⟧ Hello", "Hand correction");
    fs::write(&de, &corrected).unwrap();
    for args in [vec!["translate"], vec!["migrate-lock"]] {
        assert!(!cli(root).args(args).output().unwrap().status.success());
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        assert_eq!(fs::read_to_string(&de).unwrap(), corrected);
    }
    success(
        cli(root)
            .args(["migrate-lock", "--retranslate"])
            .output()
            .unwrap(),
    );
    let state = status(root);
    assert_eq!(state["locales"]["de"]["edited"], 1);
    assert_eq!(state["locales"]["fr"]["stale"], 1);
    success(cli(root).arg("translate").output().unwrap());
    assert_eq!(fs::read_to_string(&de).unwrap(), corrected);
    assert_eq!(status(root)["locales"]["fr"]["up_to_date"], 1);
}
