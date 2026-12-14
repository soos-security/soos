//! LEY1 (spec §3.1, §3.2): the setting codec, the densities and the path rules; LEY16: the
//! densities and the default are the ones of the shared JS core (`core/constants.mjs`).

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use soos_lock_eyes::{
    encode_setting, parse_setting, setting_path, Density, LockEyes, OffReason, ParseError, Setting,
    DEFAULT_DENSITY, DENSITIES, EYES_WATCH_POLL_MS, MAX_SETTING_BYTES, SETTING_DIR_NAME,
    SETTING_FILE_NAME,
};

/// The exact text of spec §3.1 for `enabled = true`, density 124.
const FIXED_ON_124: &str = "# soos lock-screen eyes (Docs/LOCKSCREEN_WIDGET.md section 14). Off by default.\nenabled = true\ndensity = 124\n";

fn density(value: u16) -> Density {
    Density::new(value).unwrap_or_else(|| panic!("{value} is a valid density"))
}

/// LEY1: the constants of §3.2.
#[test]
fn test_ley1_constants() {
    assert_eq!(SETTING_DIR_NAME, "soos");
    assert_eq!(SETTING_FILE_NAME, "lock-eyes.toml");
    assert_eq!(MAX_SETTING_BYTES, 512);
    assert_eq!(DENSITIES, [124, 160, 200]);
    assert_eq!(DEFAULT_DENSITY, 124);
    assert_eq!(EYES_WATCH_POLL_MS, 500);
    assert_eq!(Density::DEFAULT.get(), 124);
    assert_eq!(Density::DEFAULT, density(DEFAULT_DENSITY));
}

/// LEY1: `Density::new` accepts exactly the three densities.
#[test]
fn test_ley1_density_new_accepts_exactly_the_set() {
    for value in DENSITIES {
        assert_eq!(density(value).get(), value);
    }
    let mut accepted = Vec::new();
    for value in 0..=u16::MAX {
        if Density::new(value).is_some() {
            accepted.push(value);
        }
    }
    assert_eq!(accepted, [124, 160, 200], "no other value is a density");
}

/// LEY1: `wire_value` is 0 for every off reason and the density when on.
#[test]
fn test_ley1_wire_value() {
    for reason in [
        OffReason::NotConfigured,
        OffReason::Disabled,
        OffReason::NoConfigDir,
        OffReason::Invalid,
        OffReason::Insecure,
        OffReason::TooLarge,
        OffReason::Unreadable,
    ] {
        assert_eq!(LockEyes::Off(reason).wire_value(), 0, "{reason:?}");
    }
    for value in DENSITIES {
        assert_eq!(LockEyes::On(density(value)).wire_value(), value);
    }
}

/// LEY1: `enabled = true` alone is on at the default density 124.
#[test]
fn test_ley1_parse_enabled_default_density() {
    assert_eq!(
        parse_setting(b"enabled = true\n"),
        Ok(Setting {
            enabled: true,
            density: density(124)
        })
    );
    assert_eq!(
        parse_setting(b"enabled = false\n"),
        Ok(Setting {
            enabled: false,
            density: density(124)
        })
    );
    assert_eq!(
        parse_setting(FIXED_ON_124.as_bytes()),
        Ok(Setting {
            enabled: true,
            density: density(124)
        }),
        "the fixed text of the GUI parses (the comment is ignored)"
    );
}

/// LEY1: 124, 160 and 200 are accepted; 0, 123, 201, -1, a float and a string are invalid.
#[test]
fn test_ley1_parse_each_density() {
    for value in DENSITIES {
        let text = format!("enabled = true\ndensity = {value}\n");
        assert_eq!(
            parse_setting(text.as_bytes()),
            Ok(Setting {
                enabled: true,
                density: density(value)
            }),
            "{text}"
        );
    }
    for bad in [
        "0",
        "123",
        "125",
        "201",
        "-1",
        "1e3",
        "124.0",
        "\"124\"",
        "65660",
        "4294967420",
        "true",
    ] {
        let text = format!("enabled = true\ndensity = {bad}\n");
        assert_eq!(
            parse_setting(text.as_bytes()),
            Err(ParseError::Invalid),
            "{text}"
        );
    }
}

/// LEY1: unknown key, duplicate key, wrong type, empty, a table, a missing `enabled` and
/// non-UTF-8 bytes are refused.
#[test]
fn test_ley1_parse_rejects_unknown_key_duplicate_wrong_type_empty_non_utf8() {
    for text in [
        "",
        "\n",
        "# only a comment\n",
        "enabled = true\nfoo = 1\n",
        "enabled = true\nEnabled = true\n",
        "enabled = true\nenabled = false\n",
        "enabled = true\ndensity = 124\ndensity = 160\n",
        "enabled = \"yes\"\n",
        "enabled = 1\n",
        "enabled = [true]\n",
        "density = 124\n",
        "[eyes]\nenabled = true\n",
        "enabled = true\n[extra]\n",
        "enabled = true\ndensity = 124\nauto = true\n",
        "enabled = = true\n",
        "enabled = true\ndensity = \"auto\"\n",
    ] {
        assert_eq!(
            parse_setting(text.as_bytes()),
            Err(ParseError::Invalid),
            "{text:?}"
        );
    }
    assert_eq!(
        parse_setting(b"enabled = true\n# \xff\xfe\n"),
        Err(ParseError::Utf8)
    );
    assert_eq!(parse_setting(&[0x80]), Err(ParseError::Utf8));
}

/// LEY1: `encode_setting` writes the fixed text of §3.1 and round-trips every setting.
#[test]
fn test_ley1_encode_roundtrip_fixed_text() {
    assert_eq!(
        encode_setting(Setting {
            enabled: true,
            density: density(124)
        }),
        FIXED_ON_124
    );
    assert_eq!(
        encode_setting(Setting {
            enabled: false,
            density: density(200)
        }),
        "# soos lock-screen eyes (Docs/LOCKSCREEN_WIDGET.md section 14). Off by default.\nenabled = false\ndensity = 200\n"
    );
    for enabled in [false, true] {
        for value in DENSITIES {
            let setting = Setting {
                enabled,
                density: density(value),
            };
            let text = encode_setting(setting);
            assert!(text.len() <= MAX_SETTING_BYTES, "{text}");
            assert!(text.ends_with('\n'));
            assert_eq!(parse_setting(text.as_bytes()), Ok(setting), "{text}");
        }
    }
}

/// LEY1: an absolute non-empty `XDG_CONFIG_HOME` wins; a relative or empty one falls back to
/// an absolute `HOME` + `.config`; a relative `HOME` gives `None`.
#[test]
fn test_ley1_path_rules() {
    let os = |s: &'static str| Some(OsStr::new(s));
    let expect = |p: &str| Some(PathBuf::from(p));
    assert_eq!(
        setting_path(os("/x/config"), os("/home/u")),
        expect("/x/config/soos/lock-eyes.toml")
    );
    assert_eq!(
        setting_path(os("/x/config"), None),
        expect("/x/config/soos/lock-eyes.toml")
    );
    assert_eq!(
        setting_path(os("rel/config"), os("/home/u")),
        expect("/home/u/.config/soos/lock-eyes.toml")
    );
    assert_eq!(
        setting_path(os(""), os("/home/u")),
        expect("/home/u/.config/soos/lock-eyes.toml")
    );
    assert_eq!(
        setting_path(None, os("/home/u")),
        expect("/home/u/.config/soos/lock-eyes.toml")
    );
    assert_eq!(setting_path(None, os("home/u")), None);
    assert_eq!(setting_path(os("rel"), os("home/u")), None);
    assert_eq!(setting_path(os(""), os("")), None);
    assert_eq!(setting_path(None, None), None);
    assert_eq!(setting_path(os("rel"), None), None);
}

/// LEY16: the densities and the default are the ones of the JS core, and the JS core keeps
/// the feed bound of `soos-lockstatus --watch --eyes` (160).
#[test]
fn test_ley16_densities_shared_with_js() {
    let constants = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packaging/quickshell/SoosLockEyes/core/constants.mjs");
    let text = std::fs::read_to_string(&constants)
        .unwrap_or_else(|e| panic!("read {}: {e}", constants.display()));
    let rust = format!(
        "[{}]",
        DENSITIES
            .iter()
            .map(u16::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    );
    assert_eq!(rust, "[124, 160, 200]");
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    assert!(
        compact.contains("exportconstDENSITIES=Object.freeze([124,160,200])")
            || compact.contains("exportconstDENSITIES=[124,160,200]"),
        "core/constants.mjs must export DENSITIES = {rust}"
    );
    assert!(
        compact.contains(&format!("exportconstDEFAULT_DENSITY={DEFAULT_DENSITY};")),
        "core/constants.mjs must export DEFAULT_DENSITY = {DEFAULT_DENSITY}"
    );
}
