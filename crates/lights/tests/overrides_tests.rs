//! Contract of the optional per-device override file `lights.toml` of `soos-lights` (GitHub
//! #743 part 3, architect spec `AI/architect_spec_intruder_alarm.md` §3.4 "Per-device
//! override", Revision 9 and 10 and the round-3 reading note; test contract §3.11 test 8;
//! matrix ITA39): keys are the location-free `id_stable` hash (64 lowercase hex), values
//! `strobe`, `pulse` or `steady`; the read rule is no symlink, a regular file owned by the
//! user, not group- or other-writable (0644 accepted), at most 16 KiB; every refusal is exit
//! 78; a valid hash that matches no device is ignored; an ambiguous hash applies to nobody.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

mod common;

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use soos_lights::overrides::{
    parse_overrides, read_overrides, resolve_overrides, OverrideError, Overrides, Resolution,
    EXIT_CONFIG, MAX_OVERRIDES_BYTES, OVERRIDES_FILE_NAME, WARN_OVERRIDE_AMBIGUOUS,
};
use soos_lights::Pattern;

fn hex(seed: u8) -> String {
    format!("{seed:02x}").repeat(32)
}

fn file(content: &[u8], mode: u32) -> (tempfile::TempDir, PathBuf) {
    let d = common::runtime_dir();
    let path = d.path().join(OVERRIDES_FILE_NAME);
    fs::write(&path, content).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    (d, path)
}

fn one(key: &str, value: &str) -> String {
    format!("[devices]\n\"{key}\" = \"{value}\"\n")
}

/// ITA39 (test 8): the constants of §3.4.
#[test]
fn test_ita39_overrides_constants() {
    assert_eq!(OVERRIDES_FILE_NAME, "lights.toml");
    assert_eq!(MAX_OVERRIDES_BYTES, 16 * 1024);
    assert_eq!(EXIT_CONFIG, 78);
    assert_eq!(WARN_OVERRIDE_AMBIGUOUS, "light override ambiguous");
}

/// ITA39 (test 8): the three values parse, keyed by the hash.
#[test]
fn test_ita39_overrides_parse_three_values() {
    let text = format!(
        "# owner choices after P1\n[devices]\n\"{}\" = \"strobe\"\n\"{}\" = \"pulse\"\n\"{}\" = \"steady\"\n",
        hex(0x3f),
        hex(0xa0),
        hex(0x01)
    );
    let o = parse_overrides(text.as_bytes()).unwrap();
    assert_eq!(o.devices.len(), 3);
    assert_eq!(o.devices[&hex(0x3f)], Pattern::Strobe);
    assert_eq!(o.devices[&hex(0xa0)], Pattern::Pulse);
    assert_eq!(o.devices[&hex(0x01)], Pattern::Steady);
}

/// ITA39 (test 8): an empty file or an empty `[devices]` table means no override.
#[test]
fn test_ita39_overrides_empty_is_no_override() {
    assert_eq!(parse_overrides(b"").unwrap(), Overrides::default());
    assert_eq!(
        parse_overrides(b"[devices]\n").unwrap(),
        Overrides::default()
    );
}

/// ITA39 (test 8): malformed TOML and unknown top-level keys are refused.
#[test]
fn test_ita39_overrides_malformed_or_unknown_key_refused() {
    for bad in [
        "[devices\n".to_owned(),
        "[devices]\n\"abc\" = \n".to_owned(),
        format!("{}[other]\nx = 1\n", one(&hex(1), "pulse")),
        "verbose = true\n".to_owned(),
        "devices = \"pulse\"\n".to_owned(),
    ] {
        assert_eq!(
            parse_overrides(bad.as_bytes()),
            Err(OverrideError::Malformed),
            "{bad:?}"
        );
    }
}

/// ITA39 (test 8): a key that is not exactly 64 lowercase hex characters is refused.
#[test]
fn test_ita39_overrides_bad_key_refused() {
    let good = hex(0xab);
    for key in [
        good.to_uppercase(),
        good[..63].to_owned(),
        format!("{good}0"),
        format!("{}g", &good[..63]),
        String::new(),
        "HID: /dev/hidraw3".to_owned(),
    ] {
        assert_eq!(
            parse_overrides(one(&key, "pulse").as_bytes()),
            Err(OverrideError::BadKey),
            "{key:?}"
        );
    }
}

/// ITA39 (test 8): a value other than `strobe`, `pulse` or `steady` is refused.
#[test]
fn test_ita39_overrides_bad_value_refused() {
    for value in ["blink", "Pulse", "STROBE", "", "off"] {
        assert_eq!(
            parse_overrides(one(&hex(2), value).as_bytes()),
            Err(OverrideError::BadValue),
            "{value:?}"
        );
    }
    let numeric = format!("[devices]\n\"{}\" = 1\n", hex(2));
    assert!(parse_overrides(numeric.as_bytes()).is_err());
}

/// ITA39 (test 8): 32 entries are accepted, 33 refused.
#[test]
fn test_ita39_overrides_entry_bound() {
    let table = |n: u8| {
        let mut t = "[devices]\n".to_owned();
        for i in 0..n {
            t.push_str(&format!("\"{}\" = \"pulse\"\n", hex(i)));
        }
        t
    };
    assert_eq!(
        parse_overrides(table(32).as_bytes()).unwrap().devices.len(),
        32
    );
    assert_eq!(
        parse_overrides(table(33).as_bytes()),
        Err(OverrideError::TooMany)
    );
}

/// ITA39 (test 8): every refusal maps to exit 78.
#[test]
fn test_ita39_overrides_every_error_is_exit_78() {
    for e in [
        OverrideError::NotRegular,
        OverrideError::WrongOwner,
        OverrideError::InsecureMode,
        OverrideError::TooLarge,
        OverrideError::Malformed,
        OverrideError::BadKey,
        OverrideError::BadValue,
        OverrideError::TooMany,
        OverrideError::Io,
    ] {
        assert_eq!(e.exit_code(), 78, "{e:?}");
    }
}

/// ITA39 (test 8): a missing file means no override.
#[test]
fn test_ita39_read_overrides_missing_file() {
    let d = common::runtime_dir();
    assert_eq!(
        read_overrides(&d.path().join(OVERRIDES_FILE_NAME), common::uid()),
        Ok(Overrides::default())
    );
}

/// ITA39 (test 8, Revision 10): 0600 and 0644 files are accepted (exact 0600 is not
/// required).
#[test]
fn test_ita39_read_overrides_accepts_0600_and_0644() {
    for mode in [0o600, 0o644, 0o400] {
        let (_d, path) = file(one(&hex(7), "pulse").as_bytes(), mode);
        let o = read_overrides(&path, common::uid()).unwrap();
        assert_eq!(o.devices[&hex(7)], Pattern::Pulse, "mode {mode:o}");
    }
}

/// ITA39 (test 8): a group- or other-writable file is refused.
#[test]
fn test_ita39_read_overrides_refuses_writable_modes() {
    for mode in [0o620, 0o602, 0o666, 0o664] {
        let (_d, path) = file(one(&hex(7), "pulse").as_bytes(), mode);
        assert_eq!(
            read_overrides(&path, common::uid()),
            Err(OverrideError::InsecureMode),
            "mode {mode:o}"
        );
    }
}

/// ITA39 (test 8): a symlink (even to a valid file) and a non-regular file are refused; a
/// FIFO does not block.
#[test]
fn test_ita39_read_overrides_refuses_symlink_and_non_regular() {
    let (d, target) = file(one(&hex(7), "pulse").as_bytes(), 0o600);
    let link = d.path().join("link.toml");
    symlink(&target, &link).unwrap();
    assert_eq!(
        read_overrides(&link, common::uid()),
        Err(OverrideError::NotRegular)
    );
    let sub = d.path().join("dir.toml");
    fs::create_dir(&sub).unwrap();
    assert_eq!(
        read_overrides(&sub, common::uid()),
        Err(OverrideError::NotRegular)
    );
    let fifo = d.path().join("fifo.toml");
    nix::unistd::mkfifo(&fifo, nix::sys::stat::Mode::from_bits_truncate(0o600)).unwrap();
    let started = Instant::now();
    assert_eq!(
        read_overrides(&fifo, common::uid()),
        Err(OverrideError::NotRegular)
    );
    assert!(started.elapsed() < Duration::from_secs(1));
}

/// ITA39 (test 8): a file owned by another uid than the user is refused.
#[test]
fn test_ita39_read_overrides_refuses_wrong_owner() {
    let (_d, path) = file(one(&hex(7), "pulse").as_bytes(), 0o600);
    assert_eq!(
        read_overrides(&path, common::uid().wrapping_add(1)),
        Err(OverrideError::WrongOwner)
    );
}

/// ITA39 (test 8): exactly 16 KiB is read; 16 KiB + 1 is refused.
#[test]
fn test_ita39_read_overrides_size_bound() {
    let base = one(&hex(7), "pulse");
    let limit = usize::try_from(MAX_OVERRIDES_BYTES).unwrap();
    let mut at_limit = base.clone();
    at_limit.push('#');
    at_limit.push_str(&"x".repeat(limit - at_limit.len()));
    assert_eq!(at_limit.len(), limit);
    let (_d, path) = file(at_limit.as_bytes(), 0o600);
    assert_eq!(
        read_overrides(&path, common::uid()).unwrap().devices[&hex(7)],
        Pattern::Pulse
    );
    let over = format!("{at_limit}x");
    let (_d, path) = file(over.as_bytes(), 0o600);
    assert_eq!(
        read_overrides(&path, common::uid()),
        Err(OverrideError::TooLarge)
    );
}

/// ITA39 (test 8): a file-level refusal propagates the parse errors.
#[test]
fn test_ita39_read_overrides_propagates_parse_errors() {
    let (_d, path) = file(b"[devices\n", 0o600);
    assert_eq!(
        read_overrides(&path, common::uid()),
        Err(OverrideError::Malformed)
    );
}

/// ITA39 (test 8, Revision 10): an entry applies only to the one device with its hash; a
/// hash that matches no device is ignored silently; a hash shared by two devices applies to
/// neither and is reported as ambiguous.
#[test]
fn test_ita39_resolve_overrides_unique_unmatched_ambiguous() {
    let mut o = Overrides::default();
    o.devices.insert(hex(1), Pattern::Pulse);
    o.devices.insert(hex(2), Pattern::Steady);
    o.devices.insert(hex(9), Pattern::Pulse); // unplugged now

    let ids = vec![hex(1), hex(3), hex(2)];
    assert_eq!(
        resolve_overrides(&o, &ids),
        Resolution {
            patterns: vec![Some(Pattern::Pulse), None, Some(Pattern::Steady)],
            ambiguous: false,
        }
    );

    let ids = vec![hex(1), hex(1), hex(2)];
    assert_eq!(
        resolve_overrides(&o, &ids),
        Resolution {
            patterns: vec![None, None, Some(Pattern::Steady)],
            ambiguous: true,
        }
    );

    assert_eq!(
        resolve_overrides(&o, &[hex(4)]),
        Resolution {
            patterns: vec![None],
            ambiguous: false,
        }
    );
    assert_eq!(
        resolve_overrides(&Overrides::default(), &[hex(1), hex(1)]),
        Resolution {
            patterns: vec![None, None],
            ambiguous: false,
        },
        "two equal devices without an entry are not ambiguous"
    );
}

/// ITA54 (Part 3b test 10): the state directory of the durable base copy: an absolute
/// `XDG_STATE_HOME` gives `<it>/soos`; a relative, empty or missing one falls back to
/// `<HOME>/.local/state/soos` when `HOME` is absolute; neither absolute gives `None`.
#[test]
fn test_ita54_state_dir_resolution() {
    use soos_lights::overrides::state_dir;
    assert_eq!(
        state_dir(Some("/x/state"), Some("/home/u")),
        Some(PathBuf::from("/x/state/soos"))
    );
    assert_eq!(
        state_dir(Some("/x/state"), None),
        Some(PathBuf::from("/x/state/soos"))
    );
    let fallback = Some(PathBuf::from("/home/u/.local/state/soos"));
    assert_eq!(state_dir(Some("relative/state"), Some("/home/u")), fallback);
    assert_eq!(state_dir(Some(""), Some("/home/u")), fallback);
    assert_eq!(state_dir(None, Some("/home/u")), fallback);
    assert_eq!(state_dir(None, None), None);
    assert_eq!(state_dir(Some("relative"), Some("home/u")), None);
    assert_eq!(state_dir(None, Some("")), None);
}
