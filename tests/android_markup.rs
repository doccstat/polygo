//! Android inline XML is not Android-escaped text; new locales need its namespaces.
use polygo::formats::android;
use quick_xml::events::Event;
use quick_xml::name::ResolveResult;
use quick_xml::reader::NsReader;
use std::{fs, process::Command};

#[test]
fn inline_attributes_survive_encoding_and_decoding() {
    let tag = r#"<xliff:g id="name" example="A &quot;B&quot; > C" note='it&apos;s'>"#;
    let raw = format!("It\\'s {tag}%1$s</xliff:g> &amp; more\\n");
    let text = format!("It's {tag}%1$s</xliff:g> & more\n");
    assert_eq!(android::decode(&raw), text);
    assert_eq!(android::encode(&text), raw);
    assert_eq!(android::encode("a<br/>b"), "a<br/>b");
    assert_eq!(android::encode("a<b>@b</b>"), "a<b>@b</b>");
}

#[test]
fn new_locale_declares_source_namespaces_and_keeps_valid_attributes() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("res/values")).unwrap();
    fs::write(
        dir.path().join("polygo.toml"),
        r#"source_locale = "en"
target_locales = ["de"]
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
    fs::write(dir.path().join("res/values/strings.xml"), r#"<resources xmlns:xliff="urn:oasis:names:tc:xliff:document:1.2" xmlns:tools="http://schemas.android.com/tools" tools:locale="en">
<string name="hello">Hello <xliff:g id="name">%1$s</xliff:g></string>
<string name="fixed" translatable="false">Keep</string>
</resources>"#).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_polygo"))
        .arg("translate")
        .current_dir(dir.path())
        .env("POLYGO_CONFIG_DIR", dir.path().join("cfg"))
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let text = fs::read_to_string(dir.path().join("res/values-de/strings.xml")).unwrap();
    assert!(!text.contains("tools:locale="));
    assert!(!text.contains("name=\"fixed\""));
    let mut reader = NsReader::from_str(&text);
    let mut found = false;
    loop {
        match reader.read_resolved_event().unwrap() {
            (_, Event::Eof) => break,
            (namespace, Event::Start(tag) | Event::Empty(tag)) => {
                for attr in tag.attributes() {
                    attr.unwrap();
                }
                if tag.name().as_ref() == b"xliff:g" {
                    assert!(
                        matches!(namespace, ResolveResult::Bound(ns) if ns.as_ref() == b"urn:oasis:names:tc:xliff:document:1.2")
                    );
                    found = true;
                }
            }
            _ => {}
        }
    }
    assert!(found);
}
