//! Static contracts of the UPower keyboard backlight fallback (GitHub #743 Part 5, architect
//! spec `AI/architect_spec_intruder_alarm.md` §5.1, §5.2, §5.9 "Invariants" and §5.11;
//! matrix ITA56 and ITA61): the new crate `soos-kbd-backlight` is registered and forbids
//! unsafe code, its dependency and feature sets are exact (`thiserror` and `nix`, `fake-bus`
//! only), it has no async runtime or other D-Bus crate, its only connect site sets
//! `SendTimeout` first, it pins `/run/dbus/system_bus_socket` and reads no bus address from
//! the environment, its listener lives only in the dev-only fake bus, it speaks SASL
//! `EXTERNAL` only and never `AddMatch`, it opens no `/sys` or `/dev` path, only
//! `soos-lights` depends on it (with `fake-bus` in `[dev-dependencies]` only), `soos-lights`
//! assigns the pinned socket in `cli.rs` and `probe.rs` only, the NixOS option exists while
//! the packaged unit is unchanged, and the docs page and workspace trees list the crate.
//!
//! Group filter while iterating: `cargo test -p soos-invariants kbd`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]

use std::fs;
use std::path::{Path, PathBuf};

const CRATE_DIR: &str = "crates/kbd-backlight";
const MANIFEST: &str = "crates/kbd-backlight/Cargo.toml";
const LIGHTS_MANIFEST: &str = "crates/lights/Cargo.toml";
const LIGHTS_SRC: &str = "crates/lights/src";
const MODULE_NIX: &str = "nix/module.nix";
const UNIT: &str = "packaging/soos-lights.service";
const CRATE_DOC: &str = "Docs/KBD_BACKLIGHT_CRATE.md";
const PROJECT_FACTS: &str = ".agents/skills/dev-workflow/references/project-facts.md";
const PINNED_SOCKET: &str = "/run/dbus/system_bus_socket";
/// The only members ever encoded (§5.2 table).
const MEMBERS: [&str; 5] = [
    "Hello",
    "EnumerateKbdBacklights",
    "GetMaxBrightness",
    "GetBrightness",
    "SetBrightness",
];

fn workspace_root() -> PathBuf {
    let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set");
    Path::new(&manifest_dir)
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(workspace_root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// Non-comment entries of the TOML table `[name]`.
fn table(toml: &str, name: &str) -> Vec<String> {
    let header = format!("[{name}]");
    toml.lines()
        .skip_while(|l| l.trim() != header)
        .skip(1)
        .take_while(|l| !l.trim_start().starts_with('['))
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

/// A source text without comments (`//` to the end of the line).
fn code_only(text: &str) -> String {
    text.lines()
        .map(|l| match l.find("//") {
            Some(i) => &l[..i],
            None => l,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Every `.rs` file under `dir`, as (path relative to the workspace, text).
fn sources(dir: &str) -> Vec<(String, String)> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, String)>) {
        let mut entries: Vec<PathBuf> = fs::read_dir(dir)
            .unwrap_or_else(|e| panic!("read {}: {e}", dir.display()))
            .map(|e| e.unwrap().path())
            .collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                walk(&p, root, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                let rel = p.strip_prefix(root).unwrap().to_string_lossy().into_owned();
                out.push((rel, fs::read_to_string(&p).unwrap()));
            }
        }
    }
    let root = workspace_root();
    let mut out = Vec::new();
    walk(&root.join(dir), &root, &mut out);
    assert!(!out.is_empty(), "{dir} has Rust files");
    out
}

/// The non-test production sources of the crate: every `src/` file but the dev-only fake
/// bus, comments stripped.
fn production_sources() -> Vec<(String, String)> {
    sources(&format!("{CRATE_DIR}/src"))
        .into_iter()
        .filter(|(rel, _)| !rel.ends_with("src/fake_bus.rs"))
        .map(|(rel, text)| (rel, code_only(&text)))
        .collect()
}

/// Every `"…"` literal of a code text (no escapes handled; enough for paths and names).
fn string_literals(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = code;
    while let Some(start) = rest.find('"') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('"') else { break };
        out.push(after[..end].to_owned());
        rest = &after[end + 1..];
    }
    out
}

/// ITA61: a registered workspace member and workspace dependency, package
/// `soos-kbd-backlight`, `#![forbid(unsafe_code)]`, in `test_business_crates_forbid_unsafe_code`,
/// `publish.workspace = true` and `[lints] workspace = true` (F11).
#[test]
fn test_ita61_kbd_crate_registered_and_forbids_unsafe() {
    let root = read("Cargo.toml");
    assert!(
        root.contains("\"crates/kbd-backlight\""),
        "workspace member"
    );
    assert!(
        root.lines().any(|l| l
            .trim_start()
            .starts_with("soos-kbd-backlight = { path = \"crates/kbd-backlight\"")),
        "[workspace.dependencies] entry"
    );
    let manifest = read(MANIFEST);
    assert!(manifest.contains("name = \"soos-kbd-backlight\""));
    assert!(manifest.contains("publish.workspace = true"));
    assert!(manifest.contains("[lints]\nworkspace = true"));
    assert!(!manifest.contains("[[bin]]"), "lib only");
    assert!(read(&format!("{CRATE_DIR}/src/lib.rs")).contains("#![forbid(unsafe_code)]"));
    let lib = read("tests/invariants/src/lib.rs");
    let start = lib.find("let business_crates = [").unwrap();
    let end = start + lib[start..].find("];").unwrap();
    assert!(
        lib[start..end].contains("\"kbd-backlight\","),
        "kbd-backlight in test_business_crates_forbid_unsafe_code"
    );
}

/// ITA61 (§5.1, F4, F11): `[dependencies]` is exactly `thiserror` and `nix`, both
/// `{ workspace = true }` (no extra nix feature); `[features]` is exactly `fake-bus = []`.
#[test]
fn test_ita61_kbd_dependency_and_feature_sets_are_exact() {
    let manifest = read(MANIFEST);
    let mut deps = table(&manifest, "dependencies");
    deps.sort();
    assert_eq!(
        deps,
        vec![
            "nix = { workspace = true }".to_owned(),
            "thiserror = { workspace = true }".to_owned(),
        ],
        "{MANIFEST} [dependencies]"
    );
    assert_eq!(
        table(&manifest, "features"),
        vec!["fake-bus = []".to_owned()],
        "{MANIFEST} [features]"
    );
}

/// ITA56 (§5.1, F9): no Tokio, zbus, futures, rustbus, dbus or async crate in any dependency
/// table of the manifest.
#[test]
fn test_ita56_kbd_no_async_runtime_or_other_dbus_crate() {
    let manifest = read(MANIFEST);
    for name in ["dependencies", "dev-dependencies", "build-dependencies"] {
        for line in table(&manifest, name) {
            let key = line
                .split(['=', ' ', '.'])
                .next()
                .unwrap_or_default()
                .to_owned();
            assert!(
                !["tokio", "zbus", "futures", "rustbus", "dbus"].contains(&key.as_str())
                    && !key.starts_with("async")
                    && !key.starts_with("tokio")
                    && !key.starts_with("futures"),
                "{MANIFEST} [{name}] must not name {key}"
            );
        }
    }
}

/// ITA56 (§5.2 "Connect", F4): the only connect site of the production sources is one
/// `connect(` call preceded, in the same file, by the `SendTimeout` option; no
/// `UnixStream::connect` (it has no timeout).
#[test]
fn test_ita56_kbd_only_connect_site_sets_send_timeout_first() {
    let mut sites = Vec::new();
    for (rel, code) in production_sources() {
        assert!(
            !code.contains("UnixStream::connect"),
            "{rel}: UnixStream::connect has no deadline"
        );
        for (n, line) in code.lines().enumerate() {
            let t = line.trim();
            if t.contains("connect(")
                && !t.contains("fn connect")
                && !t.contains("UPowerKbd::connect")
                && !t.contains("Self::connect")
                && !t.contains("::reconnect")
            {
                sites.push((rel.clone(), n, t.to_owned()));
            }
        }
    }
    assert_eq!(sites.len(), 1, "exactly one connect site: {sites:?}");
    let (rel, line, _) = &sites[0];
    let code = production_sources()
        .into_iter()
        .find(|(r, _)| r == rel)
        .unwrap()
        .1;
    let send_timeout = code
        .lines()
        .position(|l| l.contains("SendTimeout"))
        .unwrap_or_else(|| panic!("{rel}: SendTimeout is set"));
    assert!(
        send_timeout < *line,
        "{rel}: SendTimeout (line {send_timeout}) before connect (line {line})"
    );
}

/// ITA56 (§5.2, §5.9): exactly one socket path literal, `/run/dbus/system_bus_socket`; no
/// bus address from the environment; no `/sys/` or `/dev/` literal.
#[test]
fn test_ita56_kbd_pinned_system_bus_socket_only() {
    let mut run_paths = Vec::new();
    for (rel, code) in production_sources() {
        for needle in [
            "DBUS_SYSTEM_BUS_ADDRESS",
            "DBUS_SESSION_BUS_ADDRESS",
            "env::var",
            "var_os",
            "/sys/",
            "/dev/",
            "unix:path=",
        ] {
            assert!(!code.contains(needle), "{rel}: `{needle}` is forbidden");
        }
        for lit in string_literals(&code) {
            if lit.starts_with("/run/") || lit.starts_with("/var/run/") || lit.starts_with("/tmp/")
            {
                run_paths.push((rel.clone(), lit));
            }
        }
    }
    assert_eq!(
        run_paths,
        vec![(format!("{CRATE_DIR}/src/lib.rs"), PINNED_SOCKET.to_owned())],
        "one socket path literal"
    );
}

/// ITA61 (§5.2 "Fake bus"): `UnixListener` appears only in `src/fake_bus.rs`, which is
/// compiled only with the `fake-bus` feature.
#[test]
fn test_ita61_kbd_listener_only_in_the_dev_only_fake_bus() {
    for (rel, code) in production_sources() {
        assert!(
            !code.contains("UnixListener"),
            "{rel}: a listener outside the fake bus"
        );
    }
    let lib = code_only(&read(&format!("{CRATE_DIR}/src/lib.rs")));
    let lines: Vec<&str> = lib
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let module = lines
        .iter()
        .position(|l| l.contains("mod fake_bus;"))
        .expect("the fake_bus module");
    assert!(module > 0);
    assert_eq!(
        lines[module - 1],
        "#[cfg(feature = \"fake-bus\")]",
        "fake_bus is gated by the feature"
    );
}

/// ITA56 (§5.2 "SASL", "No signal subscription"): the only `AUTH` mechanism is `EXTERNAL`,
/// no `NEGOTIATE_UNIX_FD`, no `AddMatch` or other bus call; the five members are encoded.
#[test]
fn test_ita56_kbd_external_auth_and_five_members_only() {
    let mut all = String::new();
    for (rel, code) in production_sources() {
        for needle in [
            "NEGOTIATE_UNIX_FD",
            "AddMatch",
            "RemoveMatch",
            "RequestName",
            "BecomeMonitor",
            "org.freedesktop.DBus.Properties",
            "DBUS_COOKIE_SHA1",
            "ANONYMOUS",
        ] {
            assert!(!code.contains(needle), "{rel}: `{needle}` is forbidden");
        }
        for (k, _) in code.match_indices("AUTH ") {
            assert!(
                code[k..].starts_with("AUTH EXTERNAL "),
                "{rel}: the only AUTH mechanism is EXTERNAL"
            );
        }
        all.push_str(&code);
    }
    assert!(
        all.contains("AUTH EXTERNAL "),
        "the EXTERNAL handshake exists"
    );
    for member in MEMBERS {
        assert!(
            all.contains(&format!("\"{member}\"")),
            "member {member} is encoded"
        );
    }
}

/// ITA61 (§5.1): only `soos-lights` depends on the crate (its own self dev-dependency
/// aside); `soos-lights` declares it as `{ workspace = true }` without features and enables
/// `fake-bus` only under `[dev-dependencies]`.
#[test]
fn test_ita61_kbd_only_lights_depends_on_it() {
    let root = workspace_root();
    for parent in ["crates", "tests"] {
        for entry in fs::read_dir(root.join(parent)).unwrap().flatten() {
            let manifest = entry.path().join("Cargo.toml");
            if !manifest.is_file()
                || entry.path().ends_with("lights")
                || entry.path().ends_with("kbd-backlight")
            {
                continue;
            }
            let content = fs::read_to_string(&manifest).unwrap();
            assert!(
                !content
                    .lines()
                    .map(str::trim)
                    .any(|l| l.starts_with("soos-kbd-backlight")),
                "{} must not depend on soos-kbd-backlight",
                manifest.display()
            );
        }
    }
    let lights = read(LIGHTS_MANIFEST);
    let deps: Vec<String> = table(&lights, "dependencies")
        .into_iter()
        .filter(|l| l.starts_with("soos-kbd-backlight"))
        .collect();
    assert_eq!(
        deps,
        vec!["soos-kbd-backlight = { workspace = true }".to_owned()],
        "no feature in [dependencies]"
    );
    let dev: Vec<String> = table(&lights, "dev-dependencies")
        .into_iter()
        .filter(|l| l.starts_with("soos-kbd-backlight"))
        .collect();
    assert_eq!(dev.len(), 1, "{dev:?}");
    assert!(
        dev[0].contains("\"fake-bus\""),
        "fake-bus in [dev-dependencies]: {dev:?}"
    );
    let own = read(MANIFEST);
    assert!(
        !table(&own, "dependencies")
            .iter()
            .any(|l| l.starts_with("soos-kbd-backlight")),
        "no self normal dependency"
    );
    assert!(
        table(&own, "dev-dependencies")
            .iter()
            .any(|l| l.starts_with("soos-kbd-backlight") && l.contains("\"fake-bus\"")),
        "the integration tests enable fake-bus through a self dev-dependency"
    );
}

/// ITA61 (§5.3, §5.9): in `soos-lights`, `SYSTEM_BUS_SOCKET` (the `bus_socket` of the
/// service and the probe) is named in `cli.rs` and `probe.rs` only; no `/sys/` or `/dev/`
/// literal anywhere in its sources; it never names `UnixListener` or a bus address variable.
#[test]
fn test_ita61_kbd_lights_assigns_the_pinned_socket_in_cli_and_probe_only() {
    let mut namers = Vec::new();
    for (rel, text) in sources(LIGHTS_SRC) {
        let code = code_only(&text);
        if code.contains("SYSTEM_BUS_SOCKET") {
            namers.push(rel.clone());
        }
        for needle in [
            "/sys/",
            "/dev/",
            "UnixListener",
            "DBUS_SYSTEM_BUS_ADDRESS",
            "DBUS_SESSION_BUS_ADDRESS",
            "fake_bus",
        ] {
            assert!(!code.contains(needle), "{rel}: `{needle}` is forbidden");
        }
    }
    namers.sort();
    assert_eq!(
        namers,
        vec![
            "crates/lights/src/cli.rs".to_owned(),
            "crates/lights/src/probe.rs".to_owned()
        ]
    );
    for file in ["crates/lights/src/cli.rs", "crates/lights/src/probe.rs"] {
        let code = code_only(&read(file));
        assert!(
            code.lines().any(|l| l.contains("bus_socket")
                && l.contains("Some(")
                && l.contains("SYSTEM_BUS_SOCKET")),
            "{file}: bus_socket: Some(..SYSTEM_BUS_SOCKET..)"
        );
    }
}

/// ITA57, ITA61 (§5.3): the NixOS option `services.soos.lights.keyboardBacklight` (enum,
/// default `"auto"`) appends `--keyboard-backlight`; the packaged unit is unchanged (no
/// flag).
#[test]
fn test_ita61_kbd_nix_option_and_unchanged_unit() {
    let module = read(MODULE_NIX);
    for needle in [
        "keyboardBacklight",
        "lib.types.enum [ \"auto\" \"on\" \"off\" ]",
        "--keyboard-backlight",
    ] {
        assert!(
            module.contains(needle),
            "{MODULE_NIX} must contain {needle}"
        );
    }
    let unit = read(UNIT);
    assert!(
        !unit.contains("keyboard-backlight"),
        "{UNIT} carries no keyboard flag (auto)"
    );
}

/// ITA61 (§5.10): the docs page, the workspace trees of AGENTS.md and ARCHITECTURE.md, and
/// the project facts list the crate.
#[test]
fn test_ita61_kbd_docs_trees_and_facts() {
    let doc = read(CRATE_DOC);
    for needle in [
        "soos-kbd-backlight",
        "#![forbid(unsafe_code)]",
        PINNED_SOCKET,
        "org.freedesktop.UPower.KbdBacklight",
        "EnumerateKbdBacklights",
        "fake-bus",
    ] {
        assert!(doc.contains(needle), "{CRATE_DOC} must mention {needle}");
    }
    for tree in ["AGENTS.md", "AI/ARCHITECTURE.md"] {
        assert!(
            read(tree)
                .lines()
                .any(|l| l.contains("kbd-backlight/") && l.contains("soos-kbd-backlight")),
            "{tree} workspace tree must list crates/kbd-backlight"
        );
    }
    assert!(read(PROJECT_FACTS).contains("crates/kbd-backlight"));
}
