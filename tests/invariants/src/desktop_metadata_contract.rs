//! Desktop entry, AppStream metainfo and icon of `soos-gui` (GitHub #361 slice 4, first part;
//! ADR 2026-12-12 "Desktop Entry and AppStream Metadata for soos-gui"; matrix DSK1–DSK9).
//!
//! - `packaging/desktop/` holds exactly three files named after the app id
//!   `io.github.soos_security.soos`: the `.desktop` entry, the `.metainfo.xml` AppStream
//!   component and the scalable `.svg` icon (the brand icon of `Icon_logo.svg`).
//! - `soos-gui` sets the same id as its Wayland app id and X11 window class, so the shell
//!   matches the window to the entry and its icon.
//! - The Arch and RPM recipes and the Nix package install the three files; the Debian package
//!   gets them through `scripts/install.sh`, and `scripts/uninstall.sh` removes them.
//! - CI validates both files with `desktop-file-validate` and `appstreamcli validate --strict`.
//!
//! The installer runs only against a staging directory (`--destdir`, `--skip-systemd`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contract tests utilize direct assertions, panics, and indexing"
)]

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const APP_ID: &str = "io.github.soos_security.soos";
const DESKTOP_SRC: &str = "packaging/desktop/io.github.soos_security.soos.desktop";
const METAINFO_SRC: &str = "packaging/desktop/io.github.soos_security.soos.metainfo.xml";
const ICON_SRC: &str = "packaging/desktop/io.github.soos_security.soos.svg";
/// Source → path under the prefix (`/usr` for the packages).
const STAGED: [(&str, &str); 3] = [
    (
        DESKTOP_SRC,
        "share/applications/io.github.soos_security.soos.desktop",
    ),
    (
        METAINFO_SRC,
        "share/metainfo/io.github.soos_security.soos.metainfo.xml",
    ),
    (
        ICON_SRC,
        "share/icons/hicolor/scalable/apps/io.github.soos_security.soos.svg",
    ),
];
const REQUIRED: [&str; 5] = [
    "soos-daemon",
    "soos-admin",
    "soos-enroll",
    "soos-gui",
    "libpam_soos.so",
];
/// The four blue `d` strings of the owner's `Icon_logo.svg` (same as `remote_brand_contract`).
const ICON_PATHS: [&str; 4] = [
    "M0 0H254V254H0V0Z",
    "M254 254H508V508H254V254Z",
    "M0 254C140.28 254 254 367.72 254 508H0V254Z",
    "M254 0L508 0V254C367.72 254 254 140.28 254 0Z",
];
const RAW_MAIN: &str = "https://raw.githubusercontent.com/soos-security/soos/main/";

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read_repo(rel: &str) -> String {
    fs::read_to_string(workspace_root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// The `[workspace.package]` value of `key` (a quoted string).
fn workspace_package(key: &str) -> String {
    let cargo = read_repo("Cargo.toml");
    let table = cargo
        .split("[workspace.package]")
        .nth(1)
        .expect("[workspace.package]")
        .split("\n[")
        .next()
        .unwrap();
    table
        .lines()
        .find_map(|line| {
            let (k, v) = line.split_once('=')?;
            (k.trim() == key).then(|| v.trim().trim_matches('"').to_string())
        })
        .unwrap_or_else(|| panic!("[workspace.package] {key}"))
}

// ---------------------------------------------------------------------------------------------
// Minimal XML reader (the invariants crate has no dependency; same reader as
// `polkit_actions_contract`): enough for an AppStream component and an SVG icon.
// ---------------------------------------------------------------------------------------------

/// An element: name, attributes, text content (trimmed) and children.
#[derive(Debug, Default)]
struct Element {
    name: String,
    attrs: BTreeMap<String, String>,
    text: String,
    children: Vec<Element>,
}

impl Element {
    fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|c| c.name == name)
    }

    fn all(&self, name: &str) -> Vec<&Element> {
        self.children.iter().filter(|c| c.name == name).collect()
    }

    fn text_of(&self, name: &str) -> String {
        self.child(name)
            .unwrap_or_else(|| panic!("<{name}> in <{}>", self.name))
            .text
            .clone()
    }

    /// Every descendant (depth first), this element excluded.
    fn descendants(&self) -> Vec<&Element> {
        let mut out = Vec::new();
        for child in &self.children {
            out.push(child);
            out.extend(child.descendants());
        }
        out
    }
}

fn parse_attrs(src: &str) -> BTreeMap<String, String> {
    let mut attrs = BTreeMap::new();
    let mut rest = src.trim();
    while !rest.is_empty() {
        let eq = rest
            .find('=')
            .unwrap_or_else(|| panic!("attribute without value: {rest}"));
        let key = rest[..eq].trim().to_string();
        let after = rest[eq + 1..].trim_start();
        let quote = after.chars().next().expect("attribute quote");
        assert!(quote == '"' || quote == '\'', "unquoted attribute {key}");
        let end = after[1..].find(quote).expect("closing attribute quote") + 1;
        assert!(
            attrs
                .insert(key.clone(), after[1..end].to_string())
                .is_none(),
            "duplicate attribute {key}"
        );
        rest = after[end + 1..].trim_start();
    }
    attrs
}

/// Parses `src` into its root element, panicking on any well-formedness error this reader
/// can see: unbalanced or mismatched tags, text or a second element outside the root, an
/// unterminated comment, declaration or tag.
fn parse_xml(src: &str) -> (Option<String>, Element) {
    let mut doctype = None;
    let mut stack: Vec<Element> = Vec::new();
    let mut root: Option<Element> = None;
    let mut rest = src;
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            assert!(rest.trim().is_empty(), "text after the root: {rest}");
            break;
        };
        let text = &rest[..lt];
        match stack.last_mut() {
            Some(open) => open.text.push_str(text.trim()),
            None => assert!(text.trim().is_empty(), "text outside the root: {text}"),
        }
        rest = &rest[lt..];
        if let Some(body) = rest.strip_prefix("<!--") {
            let end = body.find("-->").expect("unterminated comment");
            assert!(!body[..end].contains("--"), "`--` inside a comment");
            rest = &body[end + 3..];
        } else if let Some(body) = rest.strip_prefix("<?") {
            let end = body.find("?>").expect("unterminated declaration");
            rest = &body[end + 2..];
        } else if let Some(body) = rest.strip_prefix("<!DOCTYPE") {
            assert!(root.is_none() && stack.is_empty(), "DOCTYPE after the root");
            let end = body.find('>').expect("unterminated DOCTYPE");
            doctype = Some(body[..end].to_string());
            rest = &body[end + 1..];
        } else if let Some(body) = rest.strip_prefix("</") {
            let end = body.find('>').expect("unterminated end tag");
            let name = body[..end].trim();
            let element = stack.pop().unwrap_or_else(|| panic!("stray </{name}>"));
            assert_eq!(element.name, name, "mismatched end tag");
            match stack.last_mut() {
                Some(parent) => parent.children.push(element),
                None => {
                    assert!(root.is_none(), "second root element");
                    root = Some(element);
                }
            }
            rest = &body[end + 1..];
        } else {
            let body = &rest[1..];
            let end = body.find('>').expect("unterminated start tag");
            let mut tag = &body[..end];
            let self_closing = tag.ends_with('/');
            if self_closing {
                tag = &tag[..tag.len() - 1];
            }
            let (name, attrs) = match tag.find(char::is_whitespace) {
                Some(space) => (&tag[..space], parse_attrs(&tag[space..])),
                None => (tag, BTreeMap::new()),
            };
            assert!(
                !name.is_empty()
                    && name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
                "bad element name {name:?}"
            );
            assert!(
                root.is_none() || !stack.is_empty(),
                "second root element <{name}>"
            );
            let element = Element {
                name: name.to_string(),
                attrs,
                ..Element::default()
            };
            if self_closing {
                match stack.last_mut() {
                    Some(parent) => parent.children.push(element),
                    None => root = Some(element),
                }
            } else {
                stack.push(element);
            }
            rest = &body[end + 1..];
        }
    }
    assert!(stack.is_empty(), "unclosed elements: {stack:?}");
    (doctype, root.expect("a root element"))
}

/// Parses the `[Desktop Entry]` group of a desktop file into its keys; panics on a second
/// group, a duplicate key or a line that is neither a comment, a group header nor `key=value`.
fn desktop_entry(src: &str) -> BTreeMap<String, String> {
    let mut lines = src
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'));
    assert_eq!(lines.next(), Some("[Desktop Entry]"), "first group");
    let mut keys = BTreeMap::new();
    for line in lines {
        assert!(
            !line.starts_with('['),
            "a single group (no actions): {line}"
        );
        let (k, v) = line
            .split_once('=')
            .unwrap_or_else(|| panic!("not key=value: {line}"));
        assert!(
            keys.insert(k.to_string(), v.to_string()).is_none(),
            "duplicate key {k}"
        );
    }
    keys
}

fn metainfo() -> Element {
    let (doctype, root) = parse_xml(&read_repo(METAINFO_SRC));
    assert!(doctype.is_none(), "no DOCTYPE in AppStream metadata");
    root
}

// ---------------------------------------------------------------------------------------------
// The three files
// ---------------------------------------------------------------------------------------------

/// DSK1: `packaging/desktop/` holds exactly the entry, the metainfo and the icon, each named
/// after the app id, and the desktop entry launches `soos-gui` with that id as icon and window
/// class, without a terminal, an action group or an elevation wrapper.
#[test]
fn test_dsk1_desktop_entry_matches_the_app_id() {
    let mut names: Vec<String> = fs::read_dir(workspace_root().join("packaging/desktop"))
        .expect("packaging/desktop")
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            format!("{APP_ID}.desktop"),
            format!("{APP_ID}.metainfo.xml"),
            format!("{APP_ID}.svg"),
        ]
    );
    let src = read_repo(DESKTOP_SRC);
    let entry = desktop_entry(&src);
    for (key, value) in [
        ("Type", "Application"),
        ("Name", "soos"),
        ("Exec", "soos-gui"),
        ("Icon", APP_ID),
        ("StartupWMClass", APP_ID),
        ("Terminal", "false"),
    ] {
        assert_eq!(entry.get(key).map(String::as_str), Some(value), "{key}");
    }
    let categories: Vec<&str> = entry["Categories"]
        .split(';')
        .filter(|c| !c.is_empty())
        .collect();
    assert!(
        categories.contains(&"System") && categories.contains(&"Security"),
        "{categories:?}"
    );
    for key in [
        "TryExec",
        "Actions",
        "DBusActivatable",
        "Hidden",
        "NoDisplay",
    ] {
        assert!(!entry.contains_key(key), "no {key}");
    }
    for word in ["pkexec", "sudo", "run0", "su "] {
        assert!(!src.contains(word), "no elevation wrapper: {word}");
    }
}

/// DSK2: the metainfo is one `desktop-application` component with the app id, a CC0 metadata
/// license, the workspace license as project license, the desktop entry as launchable, the
/// `soos-gui` binary, an OARS rating, the workspace repository as homepage and a developer id.
#[test]
fn test_dsk2_metainfo_declares_the_gui_component() {
    let root = metainfo();
    assert_eq!(root.name, "component");
    assert_eq!(
        root.attrs.get("type").map(String::as_str),
        Some("desktop-application")
    );
    assert_eq!(root.text_of("id"), APP_ID);
    assert_eq!(root.text_of("metadata_license"), "CC0-1.0");
    assert_eq!(
        root.text_of("project_license"),
        workspace_package("license")
    );
    assert_eq!(root.text_of("name"), "soos");
    let launchable = root.child("launchable").expect("<launchable>");
    assert_eq!(
        launchable.attrs.get("type").map(String::as_str),
        Some("desktop-id")
    );
    assert_eq!(launchable.text, format!("{APP_ID}.desktop"));
    let binaries: Vec<&str> = root
        .child("provides")
        .expect("<provides>")
        .all("binary")
        .iter()
        .map(|b| b.text.as_str())
        .collect();
    assert_eq!(binaries, ["soos-gui"]);
    let rating = root.child("content_rating").expect("<content_rating>");
    assert_eq!(
        rating.attrs.get("type").map(String::as_str),
        Some("oars-1.1")
    );
    let homepage = root
        .all("url")
        .into_iter()
        .find(|u| u.attrs.get("type").map(String::as_str) == Some("homepage"))
        .expect("homepage url");
    assert_eq!(homepage.text, workspace_package("repository"));
    let developer = root.child("developer").expect("<developer>");
    assert_eq!(
        developer.attrs.get("id").map(String::as_str),
        Some("io.github.soos_security")
    );
    assert_eq!(developer.text_of("name"), "soos-security");
}

/// DSK3: every screenshot is an image of this repository's `main` branch that exists in the
/// tree, and exactly one is the default.
#[test]
fn test_dsk3_screenshots_are_tracked_repository_images() {
    let root = metainfo();
    let shots = root
        .child("screenshots")
        .expect("<screenshots>")
        .all("screenshot");
    assert!(!shots.is_empty());
    let defaults = shots
        .iter()
        .filter(|s| s.attrs.get("type").map(String::as_str) == Some("default"))
        .count();
    assert_eq!(defaults, 1, "one default screenshot");
    for shot in shots {
        assert!(!shot.text_of("caption").is_empty());
        let url = shot.text_of("image");
        let rel = url
            .strip_prefix(RAW_MAIN)
            .unwrap_or_else(|| panic!("screenshot outside {RAW_MAIN}: {url}"));
        assert!(
            rel.ends_with(".png") && workspace_root().join(rel).is_file(),
            "screenshot {rel} is a tracked PNG"
        );
    }
}

/// DSK4: the icon is the brand icon (the four blue shapes of `Icon_logo.svg` on the pale
/// square, 508 x 508), and an SVG that the desktop renders carries no script, foreign object,
/// embedded image or external reference.
#[test]
fn test_dsk4_icon_is_the_brand_icon() {
    let src = read_repo(ICON_SRC);
    let (doctype, root) = parse_xml(&src);
    assert!(doctype.is_none());
    assert_eq!(root.name, "svg");
    assert_eq!(
        root.attrs.get("viewBox").map(String::as_str),
        Some("0 0 508 508")
    );
    let all = root.descendants();
    let rects: Vec<&&Element> = all.iter().filter(|e| e.name == "rect").collect();
    assert_eq!(rects.len(), 1, "one background square");
    assert_eq!(
        rects[0].attrs.get("fill").map(String::as_str),
        Some("#EDF1FF")
    );
    let paths: Vec<(&str, &str)> = all
        .iter()
        .filter(|e| e.name == "path")
        .map(|e| (e.attrs["d"].as_str(), e.attrs["fill"].as_str()))
        .collect();
    assert_eq!(
        paths,
        ICON_PATHS.map(|d| (d, "#0047BB")).to_vec(),
        "the four blue shapes of Icon_logo.svg"
    );
    let lower = src.to_ascii_lowercase();
    for needle in [
        "<script",
        "<foreignobject",
        "<image",
        "href",
        "url(",
        "@import",
    ] {
        assert!(!lower.contains(needle), "icon carries no {needle}");
    }
}

/// DSK5: the metainfo lists only releases that `CHANGELOG.md` dates, newest first, and once
/// the newest changelog section is dated (a release pull request), that release is the
/// newest one in the metainfo.
#[test]
fn test_dsk5_metainfo_releases_follow_the_changelog() {
    let changelog = read_repo("CHANGELOG.md");
    let sections: Vec<(String, String)> = changelog
        .lines()
        .filter_map(|l| l.strip_prefix("## ["))
        .map(|l| {
            let (version, rest) = l.split_once("] - ").expect("## [version] - date");
            (version.to_string(), rest.trim().to_string())
        })
        .collect();
    assert!(!sections.is_empty(), "CHANGELOG.md has sections");
    let root = metainfo();
    let releases: Vec<(String, String)> = root
        .child("releases")
        .map(|r| {
            r.all("release")
                .iter()
                .map(|e| (e.attrs["version"].clone(), e.attrs["date"].clone()))
                .collect()
        })
        .unwrap_or_default();
    for release in &releases {
        assert!(
            sections.contains(release),
            "metainfo release {release:?} is a dated CHANGELOG.md section"
        );
    }
    let (newest_version, newest_date) = &sections[0];
    if newest_date != "Unreleased" {
        assert_eq!(
            releases.first(),
            Some(&(newest_version.clone(), newest_date.clone())),
            "the release pull request adds the release to the metainfo"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// The window and the packages
// ---------------------------------------------------------------------------------------------

/// DSK6: `soos-gui` names its window with the app id (Wayland app id and X11 class), from one
/// constant equal to the file names.
#[test]
fn test_dsk6_gui_window_uses_the_app_id() {
    let brand = read_repo("crates/gui/src/brand.rs");
    assert!(
        brand.contains(&format!("pub const APP_ID: &str = \"{APP_ID}\";")),
        "brand::APP_ID"
    );
    let main = read_repo("crates/gui/src/main.rs");
    assert!(
        main.contains(".with_app_id(soos_gui::brand::APP_ID)"),
        "the viewport sets the app id"
    );
}

/// DSK7: the Arch and RPM recipes and the Nix package install the three files (0644) under
/// the standard XDG locations, the RPM lists them, and the Debian package goes through
/// `scripts/install.sh`.
#[test]
fn test_dsk7_recipes_install_the_metadata() {
    let pkgbuild = read_repo("packaging/arch/PKGBUILD");
    let spec = read_repo("packaging/rpm/soos.spec");
    let files = spec
        .split("\n%files")
        .nth(1)
        .expect("%files section")
        .split("\n%changelog")
        .next()
        .unwrap();
    let nix = read_repo("nix/package.nix");
    for (src, dst) in STAGED {
        assert!(
            pkgbuild.contains(&format!(
                "install -Dm644 \"{src}\" \"${{pkgdir}}/usr/{dst}\""
            )),
            "PKGBUILD installs {src}"
        );
        let rpm_dst = dst.replacen("share/", "%{_datadir}/", 1);
        assert!(
            spec.contains(&format!("install -Dpm 0644 {src} %{{buildroot}}{rpm_dst}")),
            "soos.spec installs {src}"
        );
        assert!(
            files.contains(&format!("\n{rpm_dst}\n")),
            "%files lists {rpm_dst}"
        );
        assert!(
            nix.contains(&format!("install -Dm644 {src} \"$out/{dst}\"")),
            "nix/package.nix installs {src}"
        );
    }
    let rules = read_repo("packaging/debian/rules");
    assert!(rules.contains("bash scripts/install.sh") && rules.contains("--prefix /usr"));
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("soos_dsk_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch");
    dir
}

fn artifacts(dir: &Path) {
    fs::create_dir_all(dir).expect("artifact dir");
    for name in REQUIRED {
        let path = dir.join(name);
        fs::write(&path, format!("fixture:{name}\n")).expect("artifact");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod");
    }
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn run_install(stage: &Path, art: &Path, extra: &[&str]) -> Output {
    Command::new("bash")
        .arg(workspace_root().join("scripts/install.sh"))
        .args([
            OsStr::new("--destdir"),
            stage.as_os_str(),
            OsStr::new("--artifact-dir"),
            art.as_os_str(),
            OsStr::new("--pam-dir"),
            OsStr::new("/usr/lib/security"),
            OsStr::new("--skip-systemd"),
            OsStr::new("--skip-models"),
        ])
        .args(extra)
        .output()
        .expect("run install.sh")
}

fn run_uninstall(stage: &Path, extra: &[&str]) -> Output {
    Command::new("bash")
        .arg(workspace_root().join("scripts/uninstall.sh"))
        .args([
            OsStr::new("--destdir"),
            stage.as_os_str(),
            OsStr::new("--keep-data"),
            OsStr::new("--skip-systemd"),
        ])
        .args(extra)
        .output()
        .expect("run uninstall.sh")
}

/// DSK8: `scripts/install.sh` (the Debian package's install step) stages the three files byte
/// for byte with mode 0644 under the prefix (`/usr` and `/usr/local`); `scripts/uninstall.sh`
/// removes them and the staging directories it emptied, keeps a foreign file and its
/// directory, and neither script goes through a symbolic link.
#[test]
fn test_dsk8_installer_stages_and_uninstaller_removes_the_metadata() {
    for prefix in ["/usr", "/usr/local"] {
        let dir = scratch(&format!("install{}", prefix.replace('/', "_")));
        let (stage, art) = (dir.join("stage"), dir.join("art"));
        artifacts(&art);
        let root = stage.join(prefix.trim_start_matches('/'));
        let out = run_install(&stage, &art, &["--prefix", prefix]);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out));
        for (src, dst) in STAGED {
            let staged = root.join(dst);
            assert_eq!(
                fs::read(&staged).unwrap_or_else(|e| panic!("{dst}: {e}")),
                fs::read(workspace_root().join(src)).unwrap()
            );
            assert_eq!(
                fs::symlink_metadata(&staged).unwrap().permissions().mode() & 0o7777,
                0o644
            );
        }
        let out = run_uninstall(&stage, &["--prefix", prefix]);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out));
        for (_, dst) in STAGED {
            assert!(!root.join(dst).exists(), "{dst} removed: {}", text(&out));
        }
        for gone in ["share/applications", "share/metainfo", "share/icons"] {
            assert!(!root.join(gone).exists(), "emptied {gone} removed");
        }

        // A foreign entry keeps its directory.
        let out = run_install(&stage, &art, &["--prefix", prefix]);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out));
        let foreign = root.join("share/applications/org.example.App.desktop");
        fs::write(&foreign, "[Desktop Entry]\n").unwrap();
        let out = run_uninstall(&stage, &["--prefix", prefix]);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out));
        assert!(foreign.is_file(), "a foreign entry is never removed");
        assert!(!root.join(STAGED[0].1).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    // A symbolic link in place of a target directory is never followed.
    let dir = scratch("linked");
    let (linked, art) = (dir.join("stage"), dir.join("art"));
    artifacts(&art);
    let elsewhere = dir.join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    fs::create_dir_all(linked.join("usr/share")).unwrap();
    std::os::unix::fs::symlink(&elsewhere, linked.join("usr/share/applications")).unwrap();
    let out = run_install(&linked, &art, &[]);
    assert_ne!(out.status.code(), Some(0), "{}", text(&out));
    assert!(
        !elsewhere.join(format!("{APP_ID}.desktop")).exists(),
        "never written through a link"
    );
    fs::write(elsewhere.join(format!("{APP_ID}.desktop")), "kept\n").unwrap();
    let out = run_uninstall(&linked, &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert_eq!(
        fs::read_to_string(elsewhere.join(format!("{APP_ID}.desktop"))).unwrap(),
        "kept\n",
        "never removed through a link"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// DSK9: a CI job validates both files with the reference tools in strict mode (no network)
/// and is part of `CI Success`; the ADR and the packaging guide record the app id.
#[test]
fn test_dsk9_ci_validates_the_metadata_and_the_record_exists() {
    let script = read_repo("scripts/validate_desktop_metadata.sh");
    assert!(script.contains("set -euo pipefail"));
    assert!(script.contains("desktop-file-validate \"${DESKTOP}\""));
    assert!(script.contains("appstreamcli validate --strict --no-net \"${METAINFO}\""));
    for src in [DESKTOP_SRC, METAINFO_SRC] {
        assert!(script.contains(src), "the script validates {src}");
    }
    let ci = read_repo(".github/workflows/ci.yml");
    let job = ci
        .split("\n  desktop-metadata:\n")
        .nth(1)
        .expect("CI job desktop-metadata")
        .split("\n  # ----")
        .next()
        .unwrap();
    assert!(job.contains("runs-on: ubuntu-24.04"), "{job}");
    assert!(job.contains("apt-get install -y --no-install-recommends appstream desktop-file-utils"));
    assert!(job.contains("run: ./scripts/validate_desktop_metadata.sh"));
    let needs = ci
        .split("\n  ci-success:\n")
        .nth(1)
        .unwrap()
        .lines()
        .find(|l| l.trim_start().starts_with("needs:"))
        .unwrap()
        .to_string();
    assert!(needs.contains("desktop-metadata"), "{needs}");

    let decisions = read_repo("AI/DECISIONS.md");
    let adr = decisions
        .split("Desktop Entry and AppStream Metadata for soos-gui")
        .nth(1)
        .expect("ADR 2026-12-12");
    for needle in [APP_ID, "StartupWMClass", "CC0-1.0", "Flatpak"] {
        assert!(adr.contains(needle), "ADR: {needle}");
    }
    let guide = read_repo("Docs/PACKAGING_AND_PROVISIONING.md");
    for needle in [
        APP_ID,
        "scripts/validate_desktop_metadata.sh",
        "/usr/share/metainfo",
    ] {
        assert!(guide.contains(needle), "packaging guide: {needle}");
    }
}
