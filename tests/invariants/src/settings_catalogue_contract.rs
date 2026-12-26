//! The catalogue of the Settings page and the owners of its values (GitHub #920, matrix DUI51).
//!
//! `soos-settings` repeats the defaults and the ranges that live in other crates. Every number
//! that it offers is compared here with the constant of its owner, so that this suite fails when
//! one side moves. The numbers are read from `crates/settings/tests/parsers/*.txt`, which the
//! crate proves to be the texts of its catalogue. `soos-daemon`, `soos-remote` and `soos-lights`
//! give the same texts to their real parser (`settings_catalogue_tests.rs` in each): that covers
//! the words, the switches and the ends that have no constant.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions and panics"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

fn read(rel: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("workspace root");
    fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// Every number of the page: its key, which of its numbers, and who says so.
///
/// - A file and a name: the constant of its owner, or the field where the owner writes it.
/// - `refuses` and a number: the page goes as far as it can, the parser of the owner refuses one
///   step more.
/// - `page` and a number: the page chose it. The owner would accept more; for a default, it reads
///   the same without the key.
const NUMBERS: &str = "
presence.attention_dwell_ms default crates/policy/src/attention.rs DEFAULT_ATTENTION_DWELL_MS
presence.attention_dwell_ms least crates/policy/src/attention.rs MIN_ATTENTION_DWELL_MS
presence.attention_dwell_ms most crates/policy/src/attention.rs MAX_ATTENTION_DWELL_MS
presence.attention_max_yaw_deg default crates/policy/src/attention.rs DEFAULT_ATTENTION_MAX_YAW_DEG
presence.attention_max_yaw_deg least crates/policy/src/attention.rs MIN_ATTENTION_YAW_DEG
presence.attention_max_yaw_deg most crates/policy/src/attention.rs MAX_ATTENTION_YAW_DEG
presence.min_face_ratio default crates/presence-core/src/config.rs DEFAULT_PRESENCE_MIN_FACE_RATIO
presence.min_face_ratio least crates/presence-core/src/config.rs PRESENCE_MIN_FACE_RATIO_OFF
presence.min_face_ratio most page 0.18
presence.scan_interval_ms default crates/presence-core/src/config.rs DEFAULT_SCAN_INTERVAL_MS
presence.scan_interval_ms least crates/presence-core/src/config.rs MIN_SCAN_INTERVAL_MS
presence.scan_interval_ms most crates/presence-core/src/config.rs MAX_SCAN_INTERVAL_MS
presence.absence_lock_delay_s default crates/presence-core/src/absence_lock.rs DEFAULT_ABSENCE_LOCK_DELAY_S
presence.absence_lock_delay_s least crates/presence-core/src/absence_lock.rs MIN_ABSENCE_LOCK_DELAY_S
presence.absence_lock_delay_s most crates/presence-core/src/absence_lock.rs MAX_ABSENCE_LOCK_DELAY_S
presence.sonar_max_unconfirmed_s default crates/presence-core/src/sonar.rs DEFAULT_SONAR_MAX_UNCONFIRMED_S
presence.sonar_max_unconfirmed_s least crates/presence-core/src/sonar.rs MIN_SONAR_MAX_UNCONFIRMED_S
presence.sonar_max_unconfirmed_s most crates/presence-core/src/sonar.rs MAX_SONAR_MAX_UNCONFIRMED_S
proximity.walk_away_delay_s default crates/proximity/src/walk_away.rs DEFAULT_WALK_AWAY_DELAY_S
proximity.walk_away_delay_s least crates/proximity/src/walk_away.rs MIN_WALK_AWAY_DELAY_S
proximity.walk_away_delay_s most crates/proximity/src/walk_away.rs MAX_WALK_AWAY_DELAY_S
lost_mode.auto_arm_after_hours default page 0
lost_mode.auto_arm_after_hours least page 0
lost_mode.auto_arm_after_hours most page 720
pipeline.evidence.retention_days default crates/evidence-store/src/config.rs DEFAULT_RETENTION_DAYS
pipeline.evidence.retention_days least refuses 1
pipeline.evidence.retention_days most page 90
pipeline.evidence.daily_cap_per_uid default crates/evidence-store/src/config.rs DEFAULT_DAILY_CAP_PER_UID
pipeline.evidence.daily_cap_per_uid least page 1
pipeline.evidence.daily_cap_per_uid most page 50
pipeline.rate_limit.max_attempts default crates/policy/src/rate_limit.rs DEFAULT_MAX_ATTEMPTS
pipeline.rate_limit.max_attempts least page 6
pipeline.rate_limit.max_attempts most crates/daemon/src/config.rs MAX_RATE_LIMIT_ATTEMPTS_PER_MINUTE
pipeline.rate_limit.window_duration_secs default crates/policy/src/rate_limit.rs DEFAULT_WINDOW_DURATION_NS
pipeline.face_backoff.free_vetoes default crates/policy/src/face_backoff.rs DEFAULT_FREE_VETOES
pipeline.face_backoff.free_vetoes least refuses 0
pipeline.face_backoff.free_vetoes most page 10
pipeline.face_backoff.base_cooldown_secs default crates/policy/src/face_backoff.rs DEFAULT_BASE_COOLDOWN_NS
pipeline.face_backoff.base_cooldown_secs least refuses 10
pipeline.face_backoff.base_cooldown_secs most crates/policy/src/face_backoff.rs DEFAULT_MAX_COOLDOWN_NS
pipeline.face_backoff.max_cooldown_secs default crates/policy/src/face_backoff.rs DEFAULT_MAX_COOLDOWN_NS
pipeline.face_backoff.password_required_vetoes default crates/policy/src/face_backoff.rs DEFAULT_PASSWORD_REQUIRED_VETOES
pipeline.face_backoff.password_required_vetoes least refuses 1
pipeline.face_backoff.password_required_vetoes most page 20
pipeline.idle_timeout_secs default crates/camera-v4l/src/config.rs idle_timeout
pipeline.idle_timeout_secs least page 5
pipeline.idle_timeout_secs most page 120
pipeline.thresholds.match_threshold default crates/policy/src/threshold.rs DEFAULT_MATCH_THRESHOLD
pipeline.thresholds.match_threshold least crates/policy/src/threshold.rs MIN_MATCH_THRESHOLD
pipeline.thresholds.match_threshold most refuses 1.00
pipeline.thresholds.pad_threshold default crates/policy/src/threshold.rs DEFAULT_PAD_THRESHOLD
pipeline.thresholds.pad_threshold least crates/policy/src/threshold.rs MIN_PAD_THRESHOLD
pipeline.thresholds.pad_threshold most refuses 1.00
pipeline.inference_intra_threads least refuses 1
pipeline.inference_intra_threads most crates/inference-ort/src/registry.rs MAX_INTRA_THREADS
dispatcher.connection_timeout_ms default crates/daemon/src/config.rs DEFAULT_CONNECTION_TIMEOUT_MS
dispatcher.connection_timeout_ms least refuses 500
dispatcher.connection_timeout_ms most crates/daemon/src/config.rs MAX_CONNECTION_TIMEOUT_MS
dispatcher.max_concurrent_connections default crates/daemon/src/config.rs max_concurrent_connections
dispatcher.max_concurrent_connections least refuses 3
dispatcher.max_concurrent_connections most page 32
peer_limits.reserved_root_connections default crates/admission/src/limits.rs DEFAULT_RESERVED_ROOT_CONNECTIONS
camera_max_view_s default crates/remote/src/lib.rs DEFAULT_CAMERA_MAX_VIEW_S
camera_max_view_s least crates/remote/src/lib.rs MIN_CAMERA_MAX_VIEW_S
camera_max_view_s most crates/remote/src/lib.rs MAX_CAMERA_MAX_VIEW_S
camera_fps default crates/remote/src/lib.rs DEFAULT_CAMERA_FPS
camera_fps least crates/remote/src/lib.rs MIN_CAMERA_FPS
camera_fps most crates/remote/src/lib.rs MAX_CAMERA_FPS
camera_width default crates/preview-jpeg/src/lib.rs CAMERA_FULL_WIDTH
camera_width least crates/preview-jpeg/src/lib.rs CAMERA_HALF_WIDTH
camera_width most crates/preview-jpeg/src/lib.rs CAMERA_FULL_WIDTH
camera_quality default crates/remote/src/lib.rs DEFAULT_CAMERA_QUALITY
camera_quality least crates/remote/src/lib.rs MIN_CAMERA_QUALITY
camera_quality most crates/remote/src/lib.rs MAX_CAMERA_QUALITY
intruder_alarm_threshold default crates/intruder/src/lib.rs DEFAULT_THRESHOLD
";

/// The number of the constant or of the field `name`, in the unit of the page: `_NS` in seconds.
fn owned(file: &str, name: &str) -> f64 {
    let is_const = name.chars().all(|c| !c.is_ascii_lowercase());
    let source = read(file);
    let numbers: Vec<f64> = source
        .lines()
        .map(str::trim)
        .filter_map(|line| {
            let after = if is_const {
                line.split_once(&format!("const {name}: "))?
                    .1
                    .split_once(" = ")?
                    .1
            } else {
                line.strip_prefix(&format!("{name}: "))?
            };
            let digits = after.trim_start_matches("Duration::from_secs(");
            let end = digits
                .find(|c: char| !c.is_ascii_digit() && c != '_' && c != '.')
                .unwrap_or(digits.len());
            digits[..end].replace('_', "").parse().ok()
        })
        .collect();
    assert_eq!(
        numbers.len(),
        1,
        "{file}: one number for {name}: {numbers:?}"
    );
    if name.ends_with("_NS") {
        numbers[0] / 1e9
    } else {
        numbers[0]
    }
}

/// What the page writes for one key.
#[derive(Debug, Default)]
struct Written {
    default: Option<f64>,
    offered: Vec<f64>,
    refused: Vec<f64>,
}

/// The numbers of every key in the texts of `crates/settings/tests/parsers`.
fn written() -> BTreeMap<String, Written> {
    let mut keys: BTreeMap<String, Written> = BTreeMap::new();
    for file in ["daemon.txt", "remote.txt", "lights.txt"] {
        let texts = read(&format!("crates/settings/tests/parsers/{file}"));
        for text in texts.split("### ").skip(1) {
            let (title, lines) = text.split_once('\n').expect("a title and its lines");
            let (answer, what) = title
                .split_once(": ")
                .expect("an answer and what it is for");
            if what == "every default" {
                let mut table = String::new();
                for line in lines.lines() {
                    if let Some(name) = line.strip_prefix('[') {
                        table = format!("{}.", name.trim_end_matches(']'));
                    } else if let Some((key, value)) = line.split_once(" = ") {
                        if let Ok(number) = value.parse() {
                            keys.entry(format!("{table}{key}")).or_default().default = Some(number);
                        }
                    }
                }
                continue;
            }
            let Some((key, value)) = what.split_once(" = ") else {
                continue;
            };
            let (value, more) = value.split_once(", ").unwrap_or((value, ""));
            if let Ok(number) = value.parse() {
                let key = keys.entry(key.to_owned()).or_default();
                match (answer, more) {
                    ("refused", _) => key.refused.push(number),
                    (_, "") => key.offered.push(number),
                    _ => {}
                }
            }
        }
    }
    keys
}

/// DUI51: every default, every lowest and every highest number of the page is the one of its
/// owner, and none of them is left out.
#[test]
fn test_dui51_every_number_of_the_settings_page_is_the_one_of_its_owner() {
    let written = written();
    let mut said = BTreeSet::new();
    for line in NUMBERS.lines().filter(|line| !line.is_empty()) {
        let [key, which, owner, name] = line.split(' ').collect::<Vec<_>>()[..] else {
            panic!("four words: {line}");
        };
        let row = written
            .get(key)
            .unwrap_or_else(|| panic!("{key} is written"));
        let least = row.offered.iter().copied().fold(f64::INFINITY, f64::min);
        let most = row
            .offered
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);
        let (number, refused) = match which {
            "default" => (row.default.expect("a default"), false),
            "least" => (least, row.refused.iter().any(|n| *n < least)),
            "most" => (most, row.refused.iter().any(|n| *n > most)),
            _ => panic!("{line}"),
        };
        let expected = match owner {
            "page" => {
                assert!(!refused, "{key}, {which}: its owner has a limit of its own");
                name.parse().expect("a number")
            }
            "refuses" => {
                assert!(refused, "{key}, {which}: its owner refuses one step more");
                name.parse().expect("a number")
            }
            file => owned(file, name),
        };
        assert!(
            (number - expected).abs() < 1e-9,
            "{key}, {which}: the page has {number}, {owner} {name} says {expected}"
        );
        assert!(
            said.insert((key.to_owned(), which.to_owned())),
            "{line} twice"
        );
    }
    for (key, row) in &written {
        let ends: &[&str] = if row.offered.is_empty() {
            &[]
        } else {
            &["least", "most"]
        };
        let default = row.default.map(|_| "default");
        for which in ends.iter().copied().chain(default) {
            assert!(
                said.contains(&(key.clone(), which.to_owned())),
                "{key}: say who owns its {which}"
            );
        }
    }
}

/// DUI51: the numbers of the files that `soos-settings` does not read itself, as the page says
/// them (`crates/settings/tests/catalogue.txt`).
#[test]
fn test_dui51_the_numbers_of_the_alarm_and_of_the_eyes() {
    let page = read("crates/settings/tests/catalogue.txt");
    let alarm = |name| owned("crates/intruder/src/lib.rs", name);
    for line in [
        format!(
            "  name: alarm.threshold\n  control: shown, {} to {}, step 1, {}\n",
            alarm("MIN_THRESHOLD"),
            alarm("MAX_THRESHOLD"),
            alarm("DEFAULT_THRESHOLD")
        ),
        format!(
            "  name: lock-eyes.density\n  control: segments, 124 / 160 / 200, {}\n",
            owned("crates/lock-eyes/src/lib.rs", "DEFAULT_DENSITY")
        ),
    ] {
        assert!(page.contains(&line), "the page says: {line}");
    }
    assert!(read("crates/lock-eyes/src/lib.rs")
        .contains("pub const DENSITIES: [u16; 3] = [124, 160, 200];"));
}

/// DUI51: two numbers that the rules about two values repeat.
#[test]
fn test_dui51_the_numbers_of_the_rules_are_those_of_their_owners() {
    let rules = "crates/settings/src/known.rs";
    for (rule, file, name) in [
        (
            "KEY_LEAST_TIMEOUT_MS",
            "crates/hwkey/src/mode.rs",
            "KEY_MODE_MIN_TIMEOUT_MS",
        ),
        (
            "FACE_CHECKS_KEPT",
            "crates/presence-core/src/lib.rs",
            "PRESENCE_RESERVED_ATTEMPTS",
        ),
    ] {
        assert!(
            (owned(rules, rule) - owned(file, name)).abs() < 1e-9,
            "{rule}"
        );
    }
}

/// DUI51: a number in a sentence is a reading of the code too.
#[test]
fn test_dui51_the_numbers_in_the_sentences_are_true() {
    let page = read("crates/settings/tests/catalogue.txt");
    for (words, file, name, said) in [
        (
            "Of the last 24 hours:",
            "crates/password-alerts/src/lib.rs",
            "HISTORY_REBUILD_WINDOW_S",
            86_400.0,
        ),
        (
            "Link another phone. Up to four.",
            "crates/companion-credentials/src/lib.rs",
            "MAX_PASSKEYS",
            4.0,
        ),
        (
            "Add a key. Up to eight for each account.",
            "crates/hwkey/src/record.rs",
            "MAX_KEYS_PER_USER",
            8.0,
        ),
        (
            "rings at full volume for 30 seconds",
            "crates/intruder/src/lib.rs",
            "ALARM_DURATION_S",
            30.0,
        ),
        (
            "rings at full volume",
            "crates/intruder/src/lib.rs",
            "ALARM_VOLUME_PERCENT",
            100.0,
        ),
        (
            "Added to the 10 to 15 seconds",
            "crates/proximity/src/config.rs",
            "away_dwell_ms",
            10_000.0,
        ),
        (
            "Added to the 10 to 15 seconds",
            "crates/proximity/src/config.rs",
            "sample_timeout_ms",
            15_000.0,
        ),
        (
            "With an infrared camera, soos never goes below 0.95.",
            "crates/vision/src/ir_liveness.rs",
            "DEFAULT_IR_PAD_THRESHOLD",
            0.95,
        ),
        (
            "Then longer each time, up to 15 minutes.",
            "crates/policy/src/face_backoff.rs",
            "DEFAULT_MAX_COOLDOWN_NS",
            900.0,
        ),
        (
            "Recognition 0.50 and liveness",
            "crates/policy/src/threshold.rs",
            "DEFAULT_MATCH_THRESHOLD",
            0.50,
        ),
        (
            "and liveness 0.85.",
            "crates/policy/src/threshold.rs",
            "DEFAULT_PAD_THRESHOLD",
            0.85,
        ),
        (
            "the number of cores, at most 4",
            "crates/inference-ort/src/registry.rs",
            "DEFAULT_MAX_INTRA_THREADS",
            4.0,
        ),
        (
            "With a security key, at least 5000, here and in the login files.",
            "crates/hwkey/src/mode.rs",
            "KEY_MODE_MIN_TIMEOUT_MS",
            5000.0,
        ),
        (
            "More than 5000 does not help an unlock.",
            "crates/pam/src/config.rs",
            "MAX_TIMEOUT_MS",
            5000.0,
        ),
    ] {
        assert!(page.contains(words), "the page says: {words}");
        let owned = owned(file, name);
        assert!(
            (owned - said).abs() < 1e-9,
            "\"{words}\": {name} is {owned}"
        );
    }
}

/// DUI51: the files, the units and the flags that the rows name are those of the programs.
#[test]
fn test_dui51_the_rows_name_the_real_files() {
    let page = read("crates/settings/tests/catalogue.txt");
    for (named, file, there) in [
        (
            "no file /etc/soos/disabled",
            "crates/remote/src/lib.rs",
            "const KILL_SWITCH_PATH: &str = \"/etc/soos/disabled\";",
        ),
        (
            "no file /etc/soos/gdm.disable",
            "crates/pam/src/config.rs",
            "names.push(\"gdm.disable\".to_string());",
        ),
        (
            "no file /etc/soos/lockwidget.disable",
            "packaging/kde/org.soos.lockscreen/contents/ui/SoosFeed.qml",
            "/etc/soos/lockwidget.disable",
        ),
        (
            "lock-eyes.toml",
            "crates/lock-eyes/src/lib.rs",
            "const SETTING_FILE_NAME: &str = \"lock-eyes.toml\";",
        ),
        (
            "lights.toml",
            "crates/lights/src/overrides.rs",
            "const OVERRIDES_FILE_NAME: &str = \"lights.toml\";",
        ),
        (
            "soos-remote.service",
            "packaging/soos-remote.service",
            "[Service]",
        ),
        (
            "soos-lights.service",
            "packaging/soos-lights.service",
            "[Service]",
        ),
    ] {
        assert!(page.contains(&format!("  stored: {named}")), "{named}");
        assert!(read(file).contains(there), "{file}: {there}");
    }
}

/// DUI51: the keys that a command of `soos-admin` writes in its marked block of `daemon.toml`. A
/// line written by hand beside the block makes the command refuse, so the page gives none.
#[test]
fn test_dui51_the_marked_blocks_of_the_settings_file_are_known() {
    let page = read("crates/settings/src/change.rs");
    let (_, marked) = page
        .split_once("const MARKED: [&str; 6] = [")
        .expect("the list");
    let (marked, _) = marked.split_once("];").expect("its end");
    let mut blocks = Vec::new();
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/admin-cli/src");
    for file in fs::read_dir(folder).unwrap().flatten() {
        let source = fs::read_to_string(file.path()).unwrap();
        blocks.extend(source.lines().filter_map(|line| {
            let (_, block) = line.split_once("_BLOCK_BEGIN: &str = \"# BEGIN soos-admin ")?;
            Some(block.trim_end_matches("\";").to_owned())
        }));
    }
    blocks.sort();
    assert_eq!(
        blocks,
        [
            // The page has no row for this one.
            "camera.ir_emitter",
            // A block of a PAM file.
            "gdm enable (managed block, do not edit)",
            "hwkey.mode",
            "presence.absence_lock",
            "presence.sonar",
        ]
    );
    for (writer, keys) in [
        (
            "absence_lock_config.rs",
            ["presence.absence_lock", "presence.absence_lock_delay_s"],
        ),
        (
            "sonar_config.rs",
            ["presence.sonar_enabled", "presence.sonar_max_unconfirmed_s"],
        ),
        ("key_unlock_config.rs", ["hwkey.mode", "hwkey.plain_stick"]),
    ] {
        let writer = read(&format!("crates/admin-cli/src/{writer}"));
        for name in keys {
            assert!(marked.contains(&format!("\"{name}\"")), "{name}");
            let (_, key) = name.split_once('.').expect("a table and a key");
            assert!(writer.contains(&format!("{key} = ")), "{name}");
        }
    }
}

/// DUI51: the three owners give the texts of the page to their real parser.
#[test]
fn test_dui51_the_owners_read_the_texts_of_the_page() {
    for (suite, file, main) in [
        (
            "crates/daemon/tests/it/settings_catalogue_tests.rs",
            "../../../settings/tests/parsers/daemon.txt",
            Some("crates/daemon/tests/it/main.rs"),
        ),
        (
            "crates/remote/tests/it/settings_catalogue_tests.rs",
            "../../../settings/tests/parsers/remote.txt",
            Some("crates/remote/tests/it/main.rs"),
        ),
        (
            "crates/lights/tests/settings_catalogue_tests.rs",
            "../../settings/tests/parsers/lights.txt",
            None,
        ),
    ] {
        assert!(
            read(suite).contains(&format!("include_str!(\"{file}\")")),
            "{suite} reads {file}"
        );
        if let Some(main) = main {
            assert!(
                read(main).contains("\nmod settings_catalogue_tests;\n"),
                "{main}"
            );
        }
    }
}
