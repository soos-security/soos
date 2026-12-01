//! Contract tests of the passkey-set watch of `soos-remote` (security review 2026-11-10
//! batch 1, GitHub #478; findings #569 `PPHY-01` and #585 `PUID-01`; spec
//! `AI/architect_spec_remote_passkey_visibility.md` §2.2; matrix RPV1–RPV3).
//!
//! The credential store reports every change of its credential-id set, a direct edit of the
//! file included, exactly once, against a baseline file kept next to it. A missing baseline
//! (first start, upgrade) is recorded silently; an unreadable one counts every stored passkey
//! as added. Nothing here touches the network, logind or `~/.config`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::manual_range_contains,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

#[path = "common/passkey.rs"]
mod passkey;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::{Arc, Mutex};

use passkey::*;
use soos_remote::auth::system_random;
use soos_remote::config::resolve_passkey_baseline_path;
use soos_remote::credentials::{credential_fingerprint, credential_hash, CredentialStore};
use soos_remote::passkey_watch::{diff_passkey_sets, PasskeySetChange, PasskeyWatch};
use soos_remote::{CREDENTIALS_FILE_NAME, MAX_PASSKEY_BASELINE_BYTES, PASSKEY_BASELINE_FILE_NAME};

/// The user handle of every fixture store (the harness value).
const OWNER_HANDLE: [u8; 16] = [0x0d; 16];

/// Every change the sink received.
#[derive(Clone, Default)]
struct Seen(Arc<Mutex<Vec<PasskeySetChange>>>);

impl Seen {
    fn all(&self) -> Vec<PasskeySetChange> {
        self.0.lock().unwrap().clone()
    }
}

fn change(added: u32, removed: u32) -> PasskeySetChange {
    PasskeySetChange { added, removed }
}

/// A store over `dir` with a watch whose sink records into the returned `Seen`.
fn watched_store(dir: &Path) -> (CredentialStore, Seen) {
    let seen = Seen::default();
    let sink_seen = seen.clone();
    let watch = PasskeyWatch::new(
        dir.join(PASSKEY_BASELINE_FILE_NAME),
        own_uid(),
        system_random(),
        Arc::new(move |change| sink_seen.0.lock().unwrap().push(change)),
    );
    let store = CredentialStore::new(dir.join(CREDENTIALS_FILE_NAME), own_uid()).with_watch(watch);
    (store, seen)
}

fn owner_and(devices: &[&Authenticator]) -> Vec<StoredPasskey> {
    let mut list = vec![StoredPasskey::of(&Authenticator::owner())];
    list.extend(devices.iter().map(|a| StoredPasskey::of(a)));
    list
}

/// RPV1: the pure set difference counts added and removed ids, ignores order, and is `None`
/// for equal sets (empty included).
#[test]
fn test_rpv_diff_passkey_sets_counts_added_and_removed() {
    let a = sha256(b"a");
    let b = sha256(b"b");
    let c = sha256(b"c");
    assert_eq!(diff_passkey_sets(&[], &[]), None);
    assert_eq!(
        diff_passkey_sets(&[a, b], &[b, a]),
        None,
        "order is ignored"
    );
    assert_eq!(diff_passkey_sets(&[a], &[a, b]), Some(change(1, 0)));
    assert_eq!(diff_passkey_sets(&[a, b], &[a]), Some(change(0, 1)));
    assert_eq!(diff_passkey_sets(&[a, b], &[c]), Some(change(1, 2)));
    assert_eq!(diff_passkey_sets(&[], &[a, b, c]), Some(change(3, 0)));
}

/// RPV1: the fingerprint is the first 8 lowercase hex digits of SHA-256(credential id), the
/// value `soos-remote passkeys list` prints; never the id itself.
#[test]
fn test_rpv_credential_fingerprint_is_the_list_digest_prefix() {
    let id = b"credential-id-bytes";
    let fingerprint = credential_fingerprint(id);
    assert_eq!(fingerprint, to_hex(&sha256(id))[..8]);
    assert_eq!(fingerprint.len(), 8);
    assert!(fingerprint
        .chars()
        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    assert_eq!(credential_hash(id), sha256(id));
    assert!(!fingerprint.contains(&to_hex(id)[..8]));
}

/// RPV2: the baseline lives next to the credential store under its fixed name.
#[test]
fn test_rpv_baseline_path_is_next_to_the_store() {
    let path = resolve_passkey_baseline_path(Path::new("/x/y/remote-passkeys.json")).unwrap();
    assert_eq!(path, Path::new("/x/y").join(PASSKEY_BASELINE_FILE_NAME));
    assert!(resolve_passkey_baseline_path(Path::new("remote-passkeys.json")).is_err());
    assert_eq!(PASSKEY_BASELINE_FILE_NAME, "remote-passkeys-seen.json");
    assert_eq!(MAX_PASSKEY_BASELINE_BYTES, 1024);
}

/// RPV2: without a baseline the first load records the current set silently (first start or
/// upgrade), as a `0600` file holding only SHA-256 digests; loading again says nothing.
#[test]
fn test_rpv_missing_baseline_is_recorded_silently() {
    let dir = tempfile::tempdir().unwrap();
    write_file_mode(
        &dir.path().join(CREDENTIALS_FILE_NAME),
        store_json(&OWNER_HANDLE, &owner_and(&[])).as_bytes(),
        0o600,
    );
    let (mut store, seen) = watched_store(dir.path());
    assert_eq!(store.load().unwrap().unwrap().passkeys.len(), 1);
    assert_eq!(store.load().unwrap().unwrap().passkeys.len(), 1);
    assert!(seen.all().is_empty(), "no notice on a first start");

    let baseline = dir.path().join(PASSKEY_BASELINE_FILE_NAME);
    let mode = fs::metadata(&baseline).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    let text = fs::read_to_string(&baseline).unwrap();
    let owner = Authenticator::owner();
    assert!(
        text.contains(&to_hex(&sha256(&owner.credential_id))),
        "{text}"
    );
    assert!(!text.contains(&owner.credential_id_b64()), "never the id");
    assert!(
        !text.contains(&to_hex(&owner.credential_id)),
        "never the id"
    );
    assert!(text.len() <= MAX_PASSKEY_BASELINE_BYTES);
}

/// RPV2 (PUID-01 regression): a passkey appended by a direct write of the store file, not by
/// the server, is reported once as added; further loads of the same file say nothing; a
/// fresh store (a restarted service) against the updated baseline says nothing either.
#[test]
fn test_rpv_direct_store_edit_is_reported_once() {
    let dir = tempfile::tempdir().unwrap();
    let store_path = dir.path().join(CREDENTIALS_FILE_NAME);
    write_file_mode(
        &store_path,
        store_json(&OWNER_HANDLE, &owner_and(&[])).as_bytes(),
        0o600,
    );
    let (mut store, seen) = watched_store(dir.path());
    store.load().unwrap();
    let planted = Authenticator::device(0x51, b"planted-credential");
    write_file_mode(
        &store_path,
        store_json(&OWNER_HANDLE, &owner_and(&[&planted])).as_bytes(),
        0o600,
    );
    assert_eq!(store.load().unwrap().unwrap().passkeys.len(), 2);
    assert_eq!(store.load().unwrap().unwrap().passkeys.len(), 2);
    assert_eq!(seen.all(), vec![change(1, 0)], "exactly one notice");

    let (mut restarted, again) = watched_store(dir.path());
    restarted.load().unwrap();
    assert!(again.all().is_empty(), "the baseline was updated");
}

/// RPV2: a change made while the service was stopped is reported at the next start, and a
/// removal (store file deleted included) is reported as removed.
#[test]
fn test_rpv_change_while_stopped_and_removal_are_reported() {
    let dir = tempfile::tempdir().unwrap();
    let store_path = dir.path().join(CREDENTIALS_FILE_NAME);
    let second = Authenticator::device(0x52, b"second-credential");
    write_file_mode(
        &store_path,
        store_json(&OWNER_HANDLE, &owner_and(&[&second])).as_bytes(),
        0o600,
    );
    {
        let (mut store, seen) = watched_store(dir.path());
        store.load().unwrap();
        assert!(seen.all().is_empty());
    }
    // Stopped: one passkey removed, then the service starts again.
    write_file_mode(
        &store_path,
        store_json(&OWNER_HANDLE, &owner_and(&[])).as_bytes(),
        0o600,
    );
    let (mut store, seen) = watched_store(dir.path());
    store.load().unwrap();
    assert_eq!(seen.all(), vec![change(0, 1)]);
    // The store file disappears: every passkey is gone.
    fs::remove_file(&store_path).unwrap();
    assert!(store.load().unwrap().is_none());
    assert!(store.load().unwrap().is_none());
    assert_eq!(seen.all(), vec![change(0, 1), change(0, 1)]);
}

/// RPV3: an unreadable baseline (malformed, too large, insecure mode) never fails the load;
/// every stored passkey then counts as added, once, and the baseline is rewritten.
#[test]
fn test_rpv_unreadable_baseline_counts_every_passkey_as_added() {
    let cases: Vec<(&str, Vec<u8>, u32)> = vec![
        ("malformed", b"{not json".to_vec(), 0o600),
        (
            "too large",
            vec![b' '; MAX_PASSKEY_BASELINE_BYTES + 1],
            0o600,
        ),
        (
            "insecure mode",
            b"{\"version\":1,\"seen\":[]}".to_vec(),
            0o644,
        ),
        (
            "unknown key",
            b"{\"version\":1,\"seen\":[],\"x\":1}".to_vec(),
            0o600,
        ),
    ];
    for (name, bytes, mode) in cases {
        let dir = tempfile::tempdir().unwrap();
        let second = Authenticator::device(0x53, b"third-credential");
        write_file_mode(
            &dir.path().join(CREDENTIALS_FILE_NAME),
            store_json(&OWNER_HANDLE, &owner_and(&[&second])).as_bytes(),
            0o600,
        );
        let baseline = dir.path().join(PASSKEY_BASELINE_FILE_NAME);
        write_file_mode(&baseline, &bytes, mode);
        let (mut store, seen) = watched_store(dir.path());
        assert_eq!(store.load().unwrap().unwrap().passkeys.len(), 2, "{name}");
        store.load().unwrap();
        assert_eq!(seen.all(), vec![change(2, 0)], "{name}");
        let mode = fs::metadata(&baseline).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{name}: rewritten");
        let (mut restarted, again) = watched_store(dir.path());
        restarted.load().unwrap();
        assert!(again.all().is_empty(), "{name}: baseline repaired");
    }
}

/// RPV3: a symbolic link at the baseline path is never followed: the load still succeeds,
/// the link target is untouched and the change is reported.
#[test]
fn test_rpv_baseline_symlink_is_not_followed() {
    let dir = tempfile::tempdir().unwrap();
    write_file_mode(
        &dir.path().join(CREDENTIALS_FILE_NAME),
        store_json(&OWNER_HANDLE, &owner_and(&[])).as_bytes(),
        0o600,
    );
    let victim = dir.path().join("victim");
    fs::write(&victim, b"keep").unwrap();
    std::os::unix::fs::symlink(&victim, dir.path().join(PASSKEY_BASELINE_FILE_NAME)).unwrap();
    let (mut store, seen) = watched_store(dir.path());
    assert!(store.load().unwrap().is_some());
    assert_eq!(fs::read(&victim).unwrap(), b"keep");
    assert_eq!(seen.all(), vec![change(1, 0)]);
}

/// RPV2: a store without a watch (the local `passkeys` subcommands) neither reads nor writes
/// a baseline.
#[test]
fn test_rpv_unwatched_store_writes_no_baseline() {
    let dir = tempfile::tempdir().unwrap();
    write_file_mode(
        &dir.path().join(CREDENTIALS_FILE_NAME),
        store_json(&OWNER_HANDLE, &owner_and(&[])).as_bytes(),
        0o600,
    );
    let mut store = CredentialStore::new(dir.path().join(CREDENTIALS_FILE_NAME), own_uid());
    store.load().unwrap();
    assert!(!dir.path().join(PASSKEY_BASELINE_FILE_NAME).exists());
}
