//! GitHub #913 finding 4 (matrix THF2; spec `AI/architect_spec_tap_unlock_hardware_findings.md`
//! section 2.2): every key the daemon reads from `daemon.toml` is in the known-key table of its
//! unknown-key warning (`KNOWN_DAEMON_KEYS`, GitHub #522), and the table lists no key the daemon
//! does not read. The first real-hardware run of the tap unlock logged "key
//! 'proximity.tap_unlock' is not recognized and is ignored" for a key the daemon applied.
//!
//! The check is static: it reads `crates/daemon/src/config.rs`, takes the field names of each
//! `*ConfigFile` struct (the serde field name is the key: no `rename`, `alias` or `flatten` is
//! allowed in them) and compares them with the table entry of the same `daemon.toml` table.
//! Out of scope: `[pipeline.thresholds]` (`#[serde(transparent)]` over
//! `soos_policy::ThresholdConfigFile`) and `[camera]` (checked by its own parser).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contract tests utilize direct assertions, panics, and indexing"
)]

use std::collections::BTreeSet;
use std::path::PathBuf;

const CONFIG_RS: &str = "crates/daemon/src/config.rs";

/// Each `daemon.toml` table and the struct its keys are read into.
const TABLES: [(&str, &str); 14] = [
    ("", "DaemonConfigFile"),
    ("auth", "AuthConfigFile"),
    ("lost_mode", "LostModeConfigFile"),
    ("proximity", "ProximityConfigFile"),
    ("hwkey", "HwkeyConfigFile"),
    ("presence", "PresenceConfigFile"),
    ("preview", "PreviewConfigFile"),
    ("peer_limits", "PeerLimitsConfigFile"),
    ("socket", "SocketConfigFile"),
    ("dispatcher", "DispatcherConfigFile"),
    ("pipeline", "PipelineConfigFile"),
    ("pipeline.evidence", "EvidenceConfigFile"),
    ("pipeline.rate_limit", "RateLimitConfigFile"),
    ("pipeline.face_backoff", "FaceBackoffConfigFile"),
];

fn config_source() -> String {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::read_to_string(root.join(CONFIG_RS)).unwrap()
}

/// The body of `struct <name> { ... }` (up to the first line that is exactly `}`).
fn struct_body<'a>(source: &'a str, name: &str) -> &'a str {
    let head = format!("\nstruct {name} {{\n");
    let start = source
        .find(&head)
        .unwrap_or_else(|| panic!("{CONFIG_RS} declares struct {name}"))
        + head.len();
    let end = source[start..]
        .find("\n}\n")
        .unwrap_or_else(|| panic!("struct {name} ends"))
        + start;
    &source[start..end]
}

/// The serde attributes right above `struct <name>` (between the previous blank line or item and
/// the struct line).
fn struct_attributes<'a>(source: &'a str, name: &str) -> &'a str {
    let head = format!("\nstruct {name} {{\n");
    let at = source.find(&head).unwrap();
    let before = &source[..at];
    let from = before.rfind("\n\n").map_or(0, |i| i + 2);
    &before[from..]
}

/// The field names of a struct body: lines `    name: Type,` at the struct's indentation.
fn fields(body: &str) -> BTreeSet<String> {
    body.lines()
        .filter_map(|line| {
            let rest = line.strip_prefix("    ")?;
            if rest.starts_with(' ') || rest.starts_with("//") || rest.starts_with('#') {
                return None;
            }
            let rest = rest.strip_prefix("pub ").unwrap_or(rest);
            let (name, _) = rest.split_once(':')?;
            name.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
                .then(|| name.to_string())
        })
        .collect()
}

/// The keys `KNOWN_DAEMON_KEYS` lists for `table`.
fn known_keys(source: &str, table: &str) -> BTreeSet<String> {
    let start = source
        .find("const KNOWN_DAEMON_KEYS: &[(&str, &[&str])] = &[")
        .expect("KNOWN_DAEMON_KEYS");
    let end = source[start..]
        .find("\n];\n")
        .expect("end of KNOWN_DAEMON_KEYS")
        + start;
    let block = &source[start..end];
    let quoted = format!("\"{table}\",");
    let at = block
        .find(&format!("(\n        {quoted}"))
        .or_else(|| block.find(&format!("({quoted}")))
        .unwrap_or_else(|| panic!("KNOWN_DAEMON_KEYS has an entry for {table:?}"));
    let entry = &block[at..];
    let list_start = entry.find("&[").expect("key list") + 2;
    let list_end = entry[list_start..].find(']').expect("end of key list") + list_start;
    entry[list_start..list_end]
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.trim_matches('"').to_string())
        .collect()
}

/// THF2: every field of every `*ConfigFile` struct is a known key of its table, and every known
/// key is a field (fails for `proximity.tap_unlock`, `proximity.tap_unlock_user` and
/// `pipeline.face_backoff.password_required_vetoes` before #913).
#[test]
fn test_thf2_every_key_the_daemon_reads_is_known() {
    let source = config_source();
    for (table, name) in TABLES {
        let body = struct_body(&source, name);
        for forbidden in ["rename", "alias", "flatten"] {
            assert!(
                !body.contains(forbidden) && !struct_attributes(&source, name).contains(forbidden),
                "{name}: the field name must be the key (no serde {forbidden})"
            );
        }
        let read = fields(body);
        assert!(!read.is_empty(), "{name} has fields");
        let known = known_keys(&source, table);
        let missing: Vec<_> = read.difference(&known).collect();
        assert!(
            missing.is_empty(),
            "[{table}] keys read by {name} but reported as unknown: {missing:?}"
        );
        let stale: Vec<_> = known.difference(&read).collect();
        assert!(
            stale.is_empty(),
            "[{table}] keys listed as known but not read by {name}: {stale:?}"
        );
    }
}

/// THF2: the proximity table names both tap keys (the finding itself, stated plainly).
#[test]
fn test_thf2_proximity_tap_keys_are_known() {
    let known = known_keys(&config_source(), "proximity");
    for key in [
        "gate",
        "walk_away_lock",
        "walk_away_delay_s",
        "tap_unlock",
        "tap_unlock_user",
    ] {
        assert!(known.contains(key), "proximity.{key} is known");
    }
}

/// THF2: the mapping covers every table of `KNOWN_DAEMON_KEYS` except the two stated out of
/// scope, so a new table cannot escape the check.
#[test]
fn test_thf2_every_table_is_checked() {
    let source = config_source();
    let start = source
        .find("const KNOWN_DAEMON_KEYS: &[(&str, &[&str])] = &[")
        .unwrap();
    let end = source[start..].find("\n];\n").unwrap() + start;
    let block = &source[start..end];
    let mut tables = BTreeSet::new();
    for (i, _) in block.match_indices('(') {
        let rest = block[i + 1..].trim_start();
        if let Some(rest) = rest.strip_prefix('"') {
            let name = &rest[..rest.find('"').unwrap()];
            tables.insert(name.to_string());
        }
    }
    let checked: BTreeSet<String> = TABLES.iter().map(|(t, _)| (*t).to_string()).collect();
    let mut expected = checked.clone();
    expected.insert("pipeline.thresholds".to_string());
    assert_eq!(tables, expected, "KNOWN_DAEMON_KEYS tables");
}
