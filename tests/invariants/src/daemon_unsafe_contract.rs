//! Root daemon `unsafe` guard (GitHub #647, review finding XUNS-01; matrix DUS1-DUS3).
//!
//! The `soos_daemon` library runs as root and parses peer input, yet it was neither in
//! `test_business_crates_forbid_unsafe_code` nor guarded at its crate root. The library now
//! denies `unsafe_code`, and exactly one module, `crates/daemon/src/mlock.rs`, is allowed to
//! hold `unsafe`: the two `mlock`/`munlock` calls on a caller's slice (the `nix` wrappers of
//! those are `unsafe` too). `mlockall`/`munlockall` use the safe `nix` wrappers.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contract tests utilize direct assertions, panics, and indexing"
)]

use std::fs;
use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(workspace_root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// The code of a Rust file without `//` comments (line and doc comments).
fn code(text: &str) -> String {
    text.lines()
        .map(|l| match l.find("//") {
            Some(i) => &l[..i],
            None => l,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `true` when `word` occurs in `text` delimited by non-identifier characters.
fn has_word(text: &str, word: &str) -> bool {
    let is_ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    text.match_indices(word).any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let after = text[i + word.len()..].chars().next();
        !before.is_some_and(is_ident) && !after.is_some_and(is_ident)
    })
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn test_dus1_daemon_library_denies_unsafe_with_one_named_exception() {
    let lib = read("crates/daemon/src/lib.rs");
    assert!(
        lib.contains("#![deny(unsafe_code)]"),
        "the library root denies unsafe_code"
    );
    assert!(lib.contains("#![deny(clippy::undocumented_unsafe_blocks)]"));
    // Attributes as one string, whitespace removed, so a multi-line `#[allow(...)]` counts.
    let compact: String = lib.chars().filter(|c| !c.is_whitespace()).collect();
    assert!(
        !compact.contains("#![allow(unsafe_code"),
        "no crate-wide allow"
    );
    assert_eq!(
        compact.matches("#[allow(unsafe_code").count(),
        1,
        "exactly one module may allow unsafe_code"
    );
    let allow = lib.find("unsafe_code,").expect("the module-level allow");
    let next_mod = lib[allow..].find("pub mod ").map(|i| allow + i).unwrap();
    assert!(
        lib[next_mod..].starts_with("pub mod mlock;"),
        "the single exception is `mod mlock`"
    );
    assert!(read("crates/daemon/src/main.rs").contains("#![forbid(unsafe_code)]"));
}

#[test]
fn test_dus2_unsafe_appears_only_in_mlock_and_every_block_is_documented() {
    // The daemon family: the daemon and every crate extracted from it (GitHub #671, SPL4).
    let mut files = Vec::new();
    for dir in crate::remote_companion_contract::DAEMON_FAMILY_SRC_DIRS {
        rust_files(&workspace_root().join(dir), &mut files);
    }
    if workspace_root().join("crates/daemon/build.rs").exists() {
        files.push(workspace_root().join("crates/daemon/build.rs"));
    }
    assert!(files.len() > 10, "daemon sources found");
    for file in &files {
        let rel = file
            .strip_prefix(workspace_root())
            .unwrap()
            .display()
            .to_string();
        let body = code(&fs::read_to_string(file).unwrap());
        if rel == "crates/daemon/src/mlock.rs" {
            continue;
        }
        // Any whole-word `unsafe` (blocks, fns, impls, traits, `unsafe extern`,
        // `#[unsafe(...)]`, `unsafe{`) and any lint override of `unsafe_code`.
        assert!(
            !has_word(&body, "unsafe"),
            "{rel} must not contain unsafe code"
        );
        // A module may forbid it (stricter) but never allow or expect it.
        if rel != "crates/daemon/src/lib.rs" {
            let compact: String = body.chars().filter(|c| !c.is_whitespace()).collect();
            assert!(
                !compact.contains("allow(unsafe_code") && !compact.contains("expect(unsafe_code"),
                "{rel} must not relax the unsafe_code lint"
            );
        }
    }
    let mlock = read("crates/daemon/src/mlock.rs");
    let body = code(&mlock);
    assert_eq!(
        body.matches("unsafe {").count(),
        2,
        "only mlock and munlock of a slice"
    );
    assert!(!body.contains("unsafe fn") && !body.contains("unsafe impl"));
    assert_eq!(
        body.matches("unsafe").count(),
        2,
        "mlock.rs holds no other unsafe construct"
    );
    assert!(!body.contains("libc::mlockall") && !body.contains("libc::munlockall"));
    assert!(body.contains("nix::sys::mman::mlockall"));
    assert!(body.contains("nix::sys::mman::munlockall"));
    // Each block is directly preceded by a SAFETY comment.
    let lines: Vec<&str> = mlock.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        if code(line).contains("unsafe {") {
            let before = lines[..i]
                .iter()
                .rev()
                .take_while(|l| l.trim_start().starts_with("//"))
                .any(|l| l.contains("SAFETY:"));
            assert!(before, "undocumented unsafe block at mlock.rs:{}", i + 1);
        }
    }
}

#[test]
fn test_dus3_architecture_names_the_daemon_exception() {
    let arch = read("AI/ARCHITECTURE.md");
    assert!(arch.contains("crates/daemon/src/mlock.rs"));
    assert!(arch.contains("daemon_unsafe_contract"));
}

#[test]
fn test_dus2_word_scan_self_test() {
    for hit in [
        "unsafe {",
        "unsafe{",
        "unsafe extern \"C\" {",
        "#[unsafe(no_mangle)]",
        "pub unsafe trait T {}",
    ] {
        assert!(has_word(hit, "unsafe"), "{hit}");
    }
    for miss in ["unsafe_code", "is_unsafe", "deny(unsafe_code)"] {
        assert!(!has_word(miss, "unsafe"), "{miss}");
    }
}

#[test]
fn test_dus2_module_level_forbid_is_still_allowed() {
    let lib = read("crates/daemon/src/camera_trust.rs");
    assert!(
        lib.contains("#![forbid(unsafe_code)]"),
        "stricter module guards stay"
    );
}
