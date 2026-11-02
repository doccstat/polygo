//! Action installation must use this checkout or an explicitly verified fork release.
#![cfg(unix)]
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

fn executable(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn installer(root: &Path) -> Command {
    let mut cmd = Command::new("bash");
    cmd.arg(concat!(env!("CARGO_MANIFEST_DIR"), "/action/install.sh"))
        .env("RUNNER_TEMP", root)
        .env("GITHUB_PATH", root.join("paths"))
        .env(
            "PATH",
            format!(
                "{}:{}",
                root.join("bin").display(),
                std::env::var("PATH").unwrap()
            ),
        );
    cmd
}

#[test]
fn source_mode_builds_the_action_checkout_with_the_lockfile() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("bin")).unwrap();
    executable(
        &root.join("bin/cargo"),
        r#"#!/bin/bash
set -eu
printf '%s\n' "$PWD" "$*" > "$RUNNER_TEMP/cargo.log"
[ "$1 $2 $3 $4 $5 $6" = 'build --release --locked --bin polygo --target-dir' ]
mkdir -p "$7/release"
printf '#!/bin/sh\nexit 0\n' > "$7/release/polygo"
chmod +x "$7/release/polygo"
"#,
    );
    executable(&root.join("bin/curl"), "#!/bin/sh\nexit 99\n");
    let out = installer(root)
        .env("POLYGO_VERSION", "source")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let log = fs::read_to_string(root.join("cargo.log")).unwrap();
    assert!(
        log.starts_with(&format!("{}\n", env!("CARGO_MANIFEST_DIR"))),
        "{log}"
    );
    assert!(
        fs::read_to_string(root.join("paths"))
            .unwrap()
            .contains("/target/release")
    );
}

#[test]
fn release_download_requires_a_pinned_tag_and_matching_digest() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("bin")).unwrap();
    fs::create_dir(root.join("payload")).unwrap();
    executable(&root.join("payload/polygo"), "#!/bin/sh\nexit 0\n");
    let archive = root.join("fixture.tar.gz");
    assert!(
        Command::new("tar")
            .args(["-czf"])
            .arg(&archive)
            .arg("-C")
            .arg(root.join("payload"))
            .arg(".")
            .status()
            .unwrap()
            .success()
    );
    let sum = Command::new("sha256sum").arg(&archive).output().unwrap();
    let sum = String::from_utf8(sum.stdout)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .to_owned();
    executable(
        &root.join("bin/curl"),
        r#"#!/bin/bash
set -eu
printf '%s\n' "$*" >> "$RUNNER_TEMP/curl.log"
[[ "$*" == *https://github.com/doccstat/polygo/releases/download/v9.9.9/polygo-v9.9.9-* ]]
while [ "$1" != --output ]; do shift; done
cp "$RUNNER_TEMP/fixture.tar.gz" "$2"
"#,
    );
    for (version, sha) in [("latest", sum.as_str()), ("v9.9.9", "")] {
        assert!(
            !installer(root)
                .env("POLYGO_VERSION", version)
                .env("POLYGO_SHA256", sha)
                .output()
                .unwrap()
                .status
                .success()
        );
        assert!(!root.join("curl.log").exists());
    }
    assert!(
        !installer(root)
            .env("POLYGO_VERSION", "v9.9.9")
            .env("POLYGO_SHA256", "0".repeat(64))
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(
        !root.join("paths").exists(),
        "a bad digest must not install a binary"
    );
    let out = installer(root)
        .env("POLYGO_VERSION", "v9.9.9")
        .env("POLYGO_SHA256", sum)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let path = fs::read_to_string(root.join("paths")).unwrap();
    assert!(Path::new(path.trim()).join("polygo").is_file());
}
