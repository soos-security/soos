//! The desktop app is the program `soos`; `soos-gui` stays a deprecated alias (GitHub #832 PR 1,
//! ADR 2026-12-18 "Two User-Facing Entry Points: `soos` and `soos-cli`"; matrix AEP3–AEP9).
//!
//! The package keeps its name `soos-gui` (crate `soos_gui`, `cargo -p soos-gui`); only its
//! program is renamed. Every packaging path installs `soos` and a relative symbolic link
//! `soos-gui -> soos`, and removes both. AEP1–AEP2 live in `crates/gui/tests/it/entry_point_tests.rs`.

#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "Contract tests utilize direct assertions and panics"
)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::installer_contract::{
    combined, run_script, scratch_dir, stage_fixture_artifacts, staging_args,
};

const ADR_TITLE: &str = "Two User-Facing Entry Points: `soos` and `soos-cli`";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// Staged install with the fixture artifacts; returns (stage, artifacts).
fn staged_install(tag: &str, pre_existing_gui_file: bool) -> (PathBuf, PathBuf) {
    let stage = scratch_dir(&format!("aep_{tag}_stage"));
    let artifacts = scratch_dir(&format!("aep_{tag}_artifacts"));
    stage_fixture_artifacts(&artifacts);
    if pre_existing_gui_file {
        fs::create_dir_all(stage.join("usr/bin")).expect("bin dir");
        fs::write(stage.join("usr/bin/soos-gui"), b"older soos-gui program\n").expect("old gui");
    }
    let mut args = staging_args(&stage, &artifacts);
    args.push(PathBuf::from("--skip-models"));
    let out = run_script("scripts/install.sh", &args);
    assert!(
        out.status.success(),
        "install.sh must succeed; output:\n{}",
        combined(&out)
    );
    (stage, artifacts)
}

fn assert_app_and_alias(stage: &Path) {
    let app = stage.join("usr/bin/soos");
    let meta = fs::symlink_metadata(&app).expect("usr/bin/soos installed");
    assert!(meta.file_type().is_file(), "usr/bin/soos is a regular file");
    assert_eq!(
        meta.permissions().mode() & 0o7777,
        0o755,
        "usr/bin/soos mode"
    );
    assert_eq!(
        fs::read_to_string(&app).expect("read soos"),
        "fixture:soos\n",
        "usr/bin/soos is the soos artifact"
    );
    let alias = stage.join("usr/bin/soos-gui");
    let meta = fs::symlink_metadata(&alias).expect("usr/bin/soos-gui installed");
    assert!(
        meta.file_type().is_symlink(),
        "usr/bin/soos-gui is a symbolic link"
    );
    assert_eq!(
        fs::read_link(&alias).expect("readlink soos-gui"),
        PathBuf::from("soos"),
        "the alias is the relative link soos-gui -> soos"
    );
}

/// AEP3: `install.sh` installs the app as `soos` (0755) and `soos-gui` as a relative link to it;
/// the required artifact is `soos`, no longer `soos-gui`.
#[test]
fn test_aep3_install_sh_installs_soos_and_the_alias_link() {
    let install = read("scripts/install.sh");
    assert!(
        install.contains(
            "REQUIRED_ARTIFACTS=(soos-daemon soos-admin soos-enroll soos libpam_soos.so)"
        ),
        "install.sh requires the artifact soos"
    );
    assert!(install.contains("tracked_symlink soos \"${TARGET_BIN_DIR}/soos-gui\""));
    let (stage, artifacts) = staged_install("fresh", false);
    assert_app_and_alias(&stage);
    let _ = fs::remove_dir_all(&stage);
    let _ = fs::remove_dir_all(&artifacts);
}

/// AEP4: an older install whose `soos-gui` is a regular program is replaced by the link.
#[test]
fn test_aep4_install_sh_replaces_an_older_soos_gui_program() {
    let (stage, artifacts) = staged_install("upgrade", true);
    assert_app_and_alias(&stage);
    let _ = fs::remove_dir_all(&stage);
    let _ = fs::remove_dir_all(&artifacts);
}

/// AEP5: `uninstall.sh` removes the app and the alias link.
#[test]
fn test_aep5_uninstall_sh_removes_soos_and_the_alias() {
    let (stage, artifacts) = staged_install("uninstall", false);
    let args = [
        PathBuf::from("--destdir"),
        stage.clone(),
        PathBuf::from("--keep-data"),
        PathBuf::from("--skip-systemd"),
    ];
    let out = run_script("scripts/uninstall.sh", &args);
    assert!(
        out.status.success(),
        "uninstall.sh must succeed; output:\n{}",
        combined(&out)
    );
    for name in ["usr/bin/soos", "usr/bin/soos-gui"] {
        assert!(
            fs::symlink_metadata(stage.join(name)).is_err(),
            "{name} must be removed"
        );
    }
    let _ = fs::remove_dir_all(&stage);
    let _ = fs::remove_dir_all(&artifacts);
}

/// AEP6: the Arch and RPM recipes and the Nix package install `soos` and link `soos-gui` to it;
/// the RPM `%files` lists both; the Docker packaging tests stage `soos`, not `soos-gui`.
#[test]
fn test_aep6_package_recipes_ship_soos_and_the_alias() {
    let pkgbuild = read("packaging/arch/PKGBUILD");
    assert!(pkgbuild.contains("install -Dm755 \"target/release/soos\" \"${pkgdir}/usr/bin/soos\""));
    assert!(pkgbuild.contains("ln -s soos \"${pkgdir}/usr/bin/soos-gui\""));
    assert!(!pkgbuild.contains("target/release/soos-gui"));

    let spec = read("packaging/rpm/soos.spec");
    assert!(spec.contains("install -m 0755 target/release/soos %{buildroot}%{_bindir}/soos\n"));
    assert!(spec.contains("ln -s soos %{buildroot}%{_bindir}/soos-gui\n"));
    assert!(!spec.contains("target/release/soos-gui"));
    let files = spec.split("%files").nth(1).expect("soos.spec %files");
    for entry in ["%{_bindir}/soos", "%{_bindir}/soos-gui"] {
        assert!(
            files.lines().any(|l| l.trim() == entry),
            "soos.spec %files must list {entry}"
        );
    }

    let nix = read("nix/package.nix");
    assert!(nix.contains("wrapProgram \"$out/bin/soos\" \\"));
    assert!(nix.contains("ln -s soos \"$out/bin/soos-gui\""));
    assert!(nix.contains("mainProgram = \"soos\";"));
    assert!(!nix.contains("wrapProgram \"$out/bin/soos-gui\""));

    for rel in [
        "tests/docker/pam_rollback_test.sh",
        "tests/docker/push_sender_system_unit_test.sh",
    ] {
        let text = read(rel);
        assert!(
            text.contains("soos-admin soos-enroll soos libpam_soos.so"),
            "{rel} stages the soos artifact"
        );
        assert!(
            !text.contains("soos-enroll soos-gui libpam_soos.so"),
            "{rel} no longer stages a soos-gui artifact"
        );
    }
}

/// AEP7: `setup.sh` treats the system as up to date only with the `soos` program and the alias
/// link in place, so an older install with a `soos-gui` program is reinstalled.
#[test]
fn test_aep7_setup_up_to_date_check_knows_the_app_and_the_alias() {
    let setup = read("scripts/setup.sh");
    let body = setup
        .split("system_up_to_date() {")
        .nth(1)
        .and_then(|rest| rest.split("\n}\n").next())
        .expect("system_up_to_date in setup.sh");
    assert!(body.contains("for name in soos-admin soos-enroll soos; do"));
    assert!(body.contains(
        "[[ -L \"${PREFIX}/bin/soos-gui\" && \"$(readlink -- \"${PREFIX}/bin/soos-gui\")\" == \"soos\" ]] || return 1"
    ));
    assert!(!body.contains("soos-enroll soos-gui"));
}

/// AEP8: the package keeps its name and builds exactly one program, `soos`; the desktop entry and
/// the AppStream metadata launch and provide `soos`.
#[test]
fn test_aep8_gui_package_program_and_desktop_metadata() {
    let manifest = read("crates/gui/Cargo.toml");
    let package = manifest.split("\n[").next().expect("[package]");
    assert!(
        package.contains("name = \"soos-gui\""),
        "the package name stays soos-gui"
    );
    assert!(package.contains("autobins = false"));
    assert_eq!(
        manifest.matches("[[bin]]").count(),
        1,
        "exactly one program"
    );
    let bin = manifest.split("[[bin]]").nth(1).expect("[[bin]]");
    let bin = bin.split("\n[").next().unwrap_or(bin);
    assert!(bin.contains("name = \"soos\""));
    assert!(bin.contains("path = \"src/main.rs\""));

    let args = read("crates/gui/src/args.rs");
    assert!(
        args.contains("    name = \"soos\","),
        "--help and --version name soos"
    );

    let desktop = read("packaging/desktop/io.github.soos_security.soos.desktop");
    assert!(desktop.lines().any(|l| l == "Exec=soos"));
    assert!(desktop.lines().any(|l| l == "Name=soos"));
    let metainfo = read("packaging/desktop/io.github.soos_security.soos.metainfo.xml");
    assert!(metainfo.contains("<binary>soos</binary>"));
    assert!(!metainfo.contains("<binary>soos-gui</binary>"));
}

/// AEP9: the ADR records the three answers and the PR plan; the README and the user pages name
/// the app `soos` and the deprecated alias.
#[test]
fn test_aep9_adr_and_documentation() {
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .lines()
        .find(|l| l.contains(ADR_TITLE))
        .expect("the ADR is registered in AI/DECISIONS.md");
    for needle in [
        "GitHub #832",
        "non-interactive subcommands",
        "deprecated alias",
        "at least one release",
        "crates/setup-tui",
        "ncurses",
        "PR 1",
        "PR 2",
        "autobins = false",
    ] {
        assert!(adr.contains(needle), "the ADR must cover `{needle}`");
    }

    let readme = read("README.md");
    assert!(readme.contains("Desktop app `soos`"));
    assert!(
        readme.contains("`soos-gui`"),
        "the README names the deprecated alias"
    );
    assert!(!readme.contains("Desktop app `soos-gui`"));

    let gui = read("Docs/GUI_APPLICATION.md");
    assert!(gui.contains(ADR_TITLE));
    assert!(gui.contains("deprecated alias"));
    let packaging = read("Docs/PACKAGING_AND_PROVISIONING.md");
    assert!(packaging.contains("/usr/bin/soos-gui -> soos"));
}
