//! Dedicated `org.soos.*` polkit actions (GitHub #758, review finding GUI-08 part B; owner
//! decisions Q3–Q5 of 2026-12-10 on #553; ADR 2026-10-13 "First-Run Onboarding Tour", amendment
//! of 2026-12-11 part B; matrix GPA7–GPA11).
//!
//! - `packaging/polkit/org.soos.policy` is a well-formed polkit policy with one action per soos
//!   binary (`soos-admin`, `soos-enroll`), each bound by `org.freedesktop.policykit.exec.path`
//!   to the packaged absolute path, `auth_admin` for any, inactive and active subjects, never
//!   `auth_admin_keep`, and a soos-specific message.
//! - The Arch and RPM recipes and `scripts/install.sh` (the Debian package) install it as
//!   `/usr/share/polkit-1/actions/org.soos.policy` (0644); `scripts/uninstall.sh` removes it.
//! - Under another prefix the binaries are not at the annotated paths: the file is not installed.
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

const POLICY_SRC: &str = "packaging/polkit/org.soos.policy";
const POLICY_STAGE: &str = "usr/share/polkit-1/actions/org.soos.policy";
const EXEC_PATH_KEY: &str = "org.freedesktop.policykit.exec.path";
/// Action id → packaged program (owner decision Q5: one action per binary).
const ACTIONS: [(&str, &str); 2] = [
    ("org.soos.admin", "/usr/bin/soos-admin"),
    ("org.soos.enroll", "/usr/bin/soos-enroll"),
];
const REQUIRED: [&str; 5] = [
    "soos-daemon",
    "soos-admin",
    "soos-enroll",
    "soos",
    "libpam_soos.so",
];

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

// ---------------------------------------------------------------------------------------------
// Minimal XML reader (the invariants crate has no dependency): enough for a polkit policy.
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

fn policy() -> (Option<String>, Element) {
    parse_xml(&read_repo(POLICY_SRC))
}

// ---------------------------------------------------------------------------------------------
// The policy file
// ---------------------------------------------------------------------------------------------

/// GPA7: the policy parses, is a `policyconfig` with the PolicyKit DTD, and declares exactly
/// one action per soos binary; `xmllint` (when installed) agrees it is well formed.
#[test]
fn test_gpa7_policy_parses_with_one_action_per_binary() {
    let (doctype, root) = policy();
    let doctype = doctype.expect("a DOCTYPE");
    assert!(doctype.contains("policyconfig"), "{doctype}");
    assert!(
        doctype.contains("-//freedesktop//DTD PolicyKit Policy Configuration 1.0//EN"),
        "{doctype}"
    );
    assert_eq!(root.name, "policyconfig");
    let vendor = root.child("vendor").expect("vendor");
    assert_eq!(vendor.text, "soos");
    let ids: Vec<&str> = root
        .all("action")
        .iter()
        .map(|a| a.attrs.get("id").expect("action id").as_str())
        .collect();
    let expected: Vec<&str> = ACTIONS.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids, expected);
    for child in &root.children {
        assert!(
            ["vendor", "vendor_url", "action"].contains(&child.name.as_str()),
            "unexpected <{}>",
            child.name
        );
    }

    if let Ok(out) = Command::new("xmllint")
        .args([
            OsStr::new("--noout"),
            workspace_root().join(POLICY_SRC).as_os_str(),
        ])
        .output()
    {
        assert!(
            out.status.success(),
            "xmllint: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

/// GPA8: every action asks for administrator authentication on each use (`auth_admin` for
/// any, inactive and active subjects; never `auth_admin_keep`, `yes` or `no`) and shows a
/// soos-specific description and message.
#[test]
fn test_gpa8_every_action_is_auth_admin_without_keep_and_says_soos() {
    let raw = read_repo(POLICY_SRC);
    assert!(!raw.contains("auth_admin_keep"), "never retained");
    assert!(!raw.contains("auth_self"), "never the user's own password");
    let (_, root) = policy();
    for action in root.all("action") {
        let id = action.attrs["id"].as_str();
        let defaults = action.child("defaults").expect("defaults");
        let mut seen = Vec::new();
        for entry in &defaults.children {
            assert_eq!(entry.text, "auth_admin", "{id} {}", entry.name);
            seen.push(entry.name.as_str());
        }
        assert_eq!(
            seen,
            ["allow_any", "allow_inactive", "allow_active"],
            "{id}"
        );
        for field in ["description", "message"] {
            let element = action
                .child(field)
                .unwrap_or_else(|| panic!("{id} {field}"));
            assert!(
                element.text.contains("soos"),
                "{id} {field}: {}",
                element.text
            );
            assert!(
                element.attrs.is_empty(),
                "{id} {field}: no translation markup"
            );
        }
        assert!(
            action
                .child("message")
                .unwrap()
                .text
                .starts_with("Authentication is required to"),
            "{id}"
        );
    }
}

/// GPA9: the only annotation is `org.freedesktop.policykit.exec.path`, once per action, naming
/// the packaged absolute path of a soos binary, the same path `soos-gui` runs under `pkexec`.
#[test]
fn test_gpa9_exec_path_names_only_soos_binaries() {
    let (_, root) = policy();
    for (action, (id, program)) in root.all("action").into_iter().zip(ACTIONS) {
        assert_eq!(action.attrs["id"], id);
        let annotations = action.all("annotate");
        assert_eq!(
            annotations.len(),
            1,
            "{id}: exactly one annotation (no argv1)"
        );
        assert_eq!(
            annotations[0].attrs.get("key").map(String::as_str),
            Some(EXEC_PATH_KEY)
        );
        assert_eq!(annotations[0].text, program, "{id}");
        let name = Path::new(program).file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with("soos-"), "{program}");
    }
    let privileged = read_repo("crates/gui-onboarding/src/privileged.rs");
    for (_, program) in ACTIONS {
        let name = Path::new(program).file_name().unwrap().to_str().unwrap();
        assert!(
            privileged.contains(&format!("_PROGRAM: &str = \"{program}\";")),
            "soos-gui runs {name} at the annotated path by default"
        );
    }
    for line in read_repo("packaging/arch/PKGBUILD").lines() {
        if line.contains("target/release/soos-admin\"")
            || line.contains("target/release/soos-enroll\"")
        {
            assert!(line.contains("${pkgdir}/usr/bin/soos-"), "{line}");
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Packaging
// ---------------------------------------------------------------------------------------------

/// GPA10: the Arch and RPM recipes install the policy under `/usr/share/polkit-1/actions/`
/// (0644) and the RPM lists it; the Debian package goes through `scripts/install.sh`.
#[test]
fn test_gpa10_arch_and_rpm_install_the_policy() {
    let pkgbuild = read_repo("packaging/arch/PKGBUILD");
    assert!(
        pkgbuild.contains(
            "install -Dm644 \"packaging/polkit/org.soos.policy\" \
             \"${pkgdir}/usr/share/polkit-1/actions/org.soos.policy\""
        ),
        "PKGBUILD installs the policy"
    );
    let spec = read_repo("packaging/rpm/soos.spec");
    assert!(spec.contains("install -d -m 0755 %{buildroot}%{_datadir}/polkit-1/actions"));
    assert!(spec.contains(
        "install -m 0644 packaging/polkit/org.soos.policy \
         %{buildroot}%{_datadir}/polkit-1/actions/org.soos.policy"
    ));
    let files = spec
        .split("\n%files")
        .nth(1)
        .expect("%files section")
        .split("\n%changelog")
        .next()
        .unwrap();
    assert!(files.contains("%{_datadir}/polkit-1/actions/org.soos.policy"));
    let rules = read_repo("packaging/debian/rules");
    assert!(rules.contains("bash scripts/install.sh") && rules.contains("--prefix /usr"));
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("soos_gpa_{tag}_{}", std::process::id()));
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

/// GPA11: `scripts/install.sh` (the Debian package's install step) stages the policy byte for
/// byte with mode 0644, `scripts/uninstall.sh` removes it and the directories it emptied, and a
/// symbolic link in place of the actions directory is never followed.
#[test]
fn test_gpa11_installer_stages_and_uninstaller_removes_the_policy() {
    let dir = scratch("install");
    let (stage, art) = (dir.join("stage"), dir.join("art"));
    artifacts(&art);
    let out = run_install(&stage, &art, &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let staged = stage.join(POLICY_STAGE);
    assert_eq!(
        fs::read(&staged).unwrap(),
        fs::read(workspace_root().join(POLICY_SRC)).unwrap()
    );
    assert_eq!(
        fs::symlink_metadata(&staged).unwrap().permissions().mode() & 0o7777,
        0o644
    );

    let out = run_uninstall(&stage, &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(!staged.exists(), "policy removed: {}", text(&out));
    assert!(
        !stage.join("usr/share/polkit-1").exists(),
        "emptied polkit-1 directories removed from the stage"
    );

    // A foreign action file keeps the directory; a symbolic link is never followed.
    let out = run_install(&stage, &art, &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let foreign = stage.join("usr/share/polkit-1/actions/org.example.policy");
    fs::write(&foreign, "<policyconfig/>\n").unwrap();
    let out = run_uninstall(&stage, &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(foreign.is_file(), "a foreign policy is never removed");
    assert!(!staged.exists());

    let linked = dir.join("linked");
    let elsewhere = dir.join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    fs::create_dir_all(linked.join("usr/share/polkit-1")).unwrap();
    std::os::unix::fs::symlink(&elsewhere, linked.join("usr/share/polkit-1/actions")).unwrap();
    let out = run_install(&linked, &art, &[]);
    assert_ne!(out.status.code(), Some(0), "{}", text(&out));
    assert!(
        !elsewhere.join("org.soos.policy").exists(),
        "never written through a link"
    );
    fs::write(elsewhere.join("org.soos.policy"), "kept\n").unwrap();
    let out = run_uninstall(&linked, &[]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert_eq!(
        fs::read_to_string(elsewhere.join("org.soos.policy")).unwrap(),
        "kept\n",
        "never removed through a link"
    );
    let _ = fs::remove_dir_all(&dir);
}

/// GPA11: under a prefix other than `/usr` the binaries are not at the annotated paths and
/// polkit reads only `/usr/share/polkit-1/actions`: the policy is not installed (the GUI then
/// keeps the generic `pkexec` dialog), and the installer says so.
#[test]
fn test_gpa11_other_prefix_skips_the_policy() {
    let dir = scratch("prefix");
    let (stage, art) = (dir.join("stage"), dir.join("art"));
    artifacts(&art);
    let out = run_install(&stage, &art, &["--prefix", "/usr/local"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    assert!(!stage.join(POLICY_STAGE).exists());
    assert!(!stage.join("usr/local/share/polkit-1").exists());
    assert!(
        text(&out).contains("org.soos.policy not installed"),
        "{}",
        text(&out)
    );
    let _ = fs::remove_dir_all(&dir);
}

/// GPA12: the record: ADR amendment closes AS-2 and the GUI guide describes the dedicated
/// actions.
#[test]
fn test_gpa12_adr_and_gui_guide_record_the_dedicated_actions() {
    let decisions = read_repo("AI/DECISIONS.md");
    let amendment = decisions
        .split("*Amendment of 2026-12-11 (GitHub #758")
        .nth(1)
        .expect("ADR 2026-10-13 amendment for #758");
    for needle in [
        "AS-2",
        "soos-admin face|presence enable|disable",
        "packaging/polkit/org.soos.policy",
        "auth_admin",
    ] {
        assert!(amendment.contains(needle), "amendment: {needle}");
    }
    let guide = read_repo("Docs/GUI_APPLICATION.md");
    for needle in [
        "org.soos.policy",
        "soos-admin face disable",
        "soos-admin presence enable",
    ] {
        assert!(guide.contains(needle), "GUI_APPLICATION.md: {needle}");
    }
    assert!(
        !guide.contains("They\nare tracked in GitHub #758"),
        "the part B deferral note is gone"
    );
}
