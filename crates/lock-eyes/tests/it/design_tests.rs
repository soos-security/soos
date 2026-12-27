//! LKD1 and LKD2 (GitHub #924, spec `AI/architect_spec_gnome_lock_designs.md` section 2): the
//! setting of the GNOME lock-screen design, read and written with the rules of `lock-eyes.toml`.

use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use soos_lock_eyes::design::{
    design_path, encode_design, parse_design, read_design, set_design, Design, DESIGN_FILE_NAME,
};
use soos_lock_eyes::{OffReason, ParseError, WriteError, MAX_SETTING_BYTES};

use crate::common::{
    entries, mode_of, private_dir, random_failing, random_ok, soos_dir, uid, write_file,
};

fn file_in(root: &Path, mode: u32) -> PathBuf {
    soos_dir(root, mode).with_file_name(DESIGN_FILE_NAME)
}

fn unescape(text: &str) -> String {
    text.replace("\\n", "\n")
        .replace("\\r", "\r")
        .replace("\\t", "\t")
}

/// LKD1: the four words, the default, and the list of cases shared with the extension.
#[test]
fn test_lkd1_codec_follows_the_shared_cases() {
    assert_eq!(Design::default(), Design::Banner);
    let words: Vec<&str> = Design::ALL.iter().map(|d| d.word()).collect();
    assert_eq!(words, ["curtain", "banner", "eyes", "off"]);
    let mut seen = 0;
    for line in include_str!("design_cases.txt")
        .lines()
        .filter(|l| !l.starts_with('#'))
    {
        let (word, text) = line.split_once('\t').expect("a tab");
        let parsed = parse_design(unescape(text).as_bytes());
        match word {
            "-" => assert_eq!(parsed, Err(ParseError::Invalid), "{text:?}"),
            word => assert_eq!(parsed.map(Design::word), Ok(word), "{text:?}"),
        }
        seen += 1;
    }
    assert!(seen > 25, "cases read: {seen}");
    assert_eq!(parse_design(b"design = \"\xff\"\n"), Err(ParseError::Utf8));
}

/// LKD1: what is written is read back, also by a TOML reader, and fits the bound.
#[test]
fn test_lkd1_encoded_text_is_valid_and_small() {
    for design in Design::ALL {
        let text = encode_design(design);
        assert_eq!(parse_design(text.as_bytes()), Ok(design));
        let table: toml::Table = toml::from_str(&text).expect("TOML");
        assert_eq!(
            table.get("design").and_then(toml::Value::as_str),
            Some(design.word())
        );
        assert!(text.len() <= MAX_SETTING_BYTES);
        assert_eq!(Design::from_word(design.word()), Some(design));
    }
    assert_eq!(Design::from_word("card"), None);
}

/// LKD2: the file sits next to `lock-eyes.toml`.
#[test]
fn test_lkd2_path() {
    let os = |s: &'static str| Some(OsStr::new(s));
    assert_eq!(
        design_path(os("/x"), os("/home/a")),
        Some(PathBuf::from("/x/soos/lock-screen.toml"))
    );
    assert_eq!(
        design_path(os("relative"), os("/home/a")),
        Some(PathBuf::from("/home/a/.config/soos/lock-screen.toml"))
    );
    assert_eq!(design_path(None, None), None);
}

/// LKD2: no file is no choice; every unsafe or invalid file is refused with its reason.
#[test]
fn test_lkd2_read_is_owner_checked_and_bounded() {
    let root = private_dir();
    let path = file_in(root.path(), 0o700);
    assert_eq!(read_design(&path, uid()), Ok(None));
    write_file(&path, b"design = \"curtain\"\n", 0o644);
    assert_eq!(read_design(&path, uid()), Ok(Some(Design::Curtain)));
    assert_eq!(
        read_design(&path, uid().wrapping_add(1)),
        Err(OffReason::Insecure)
    );
    for mode in [0o664, 0o646] {
        write_file(&path, b"design = \"curtain\"\n", mode);
        assert_eq!(
            read_design(&path, uid()),
            Err(OffReason::Insecure),
            "{mode:o}"
        );
    }
    write_file(&path, b"design = \"card\"\n", 0o600);
    assert_eq!(read_design(&path, uid()), Err(OffReason::Invalid));
    let mut large = b"design = \"eyes\"\n".to_vec();
    large.resize(MAX_SETTING_BYTES, b'\n');
    write_file(&path, &large, 0o600);
    assert_eq!(read_design(&path, uid()), Ok(Some(Design::Eyes)));
    large.push(b'\n');
    write_file(&path, &large, 0o600);
    assert_eq!(read_design(&path, uid()), Err(OffReason::TooLarge));
    let link = path.with_file_name("link.toml");
    symlink(&path, &link).unwrap();
    assert_eq!(read_design(&link, uid()), Err(OffReason::Insecure));
    assert_eq!(
        read_design(path.parent().unwrap(), uid()),
        Err(OffReason::Insecure)
    );
}

/// LKD2: the write is atomic, 0600, replaces an untrusted file, and leaves nothing behind.
#[test]
fn test_lkd2_write_is_atomic_and_private() {
    let root = private_dir();
    let path = root.path().join("soos").join(DESIGN_FILE_NAME);
    for design in Design::ALL {
        assert_eq!(set_design(&path, uid(), design, &random_ok()), Ok(()));
        assert_eq!(fs::read_to_string(&path).unwrap(), encode_design(design));
        assert_eq!(read_design(&path, uid()), Ok(Some(design)));
        assert_eq!(mode_of(&path), 0o600);
    }
    assert_eq!(mode_of(path.parent().unwrap()), 0o700);
    let names = entries(path.parent().unwrap());
    assert!(
        names
            .iter()
            .all(|n| n == DESIGN_FILE_NAME || n == "lock-screen.toml.lock"),
        "{names:?}"
    );
    let elsewhere = root.path().join("elsewhere");
    fs::write(&elsewhere, "kept").unwrap();
    fs::remove_file(&path).unwrap();
    symlink(&elsewhere, &path).unwrap();
    assert_eq!(set_design(&path, uid(), Design::Off, &random_ok()), Ok(()));
    assert_eq!(fs::read_to_string(&elsewhere).unwrap(), "kept");
    assert_eq!(read_design(&path, uid()), Ok(Some(Design::Off)));
}

/// LKD2: root, a held lock, a directory open to others and a failing source change nothing.
#[test]
fn test_lkd2_write_refusals_change_nothing() {
    let root = private_dir();
    let path = file_in(root.path(), 0o700);
    write_file(&path, b"design = \"eyes\"\n", 0o600);
    assert_eq!(
        set_design(&path, 0, Design::Off, &random_ok()),
        Err(WriteError::Root)
    );
    let lock = soos_companion_state::try_lock_file(&path, uid())
        .unwrap()
        .expect("the lock");
    assert_eq!(
        set_design(&path, uid(), Design::Off, &random_ok()),
        Err(WriteError::Locked)
    );
    drop(lock);
    assert_eq!(
        set_design(&path, uid(), Design::Off, &random_failing()),
        Err(WriteError::Io)
    );
    assert_eq!(read_design(&path, uid()), Ok(Some(Design::Eyes)));

    let open = private_dir();
    let path = file_in(open.path(), 0o777);
    assert_eq!(
        set_design(&path, uid(), Design::Off, &random_ok()),
        Err(WriteError::Insecure)
    );
    assert!(!path.exists());
}
