//! HWK7: lock on removal — armed only by a verified key, fires once per removal, never unlocks.

use crate::support::{issue, key_id, store_with, SoftKey};
use soos_hwkey::{
    verify_presence, verify_unlock, ChallengeBook, KeyMode, KeyPolicy, PresenceProof, Purpose,
    RemovalAction, RemovalWatch, UnlockProof, REMOVAL_CONFIRM_POLLS,
};

fn proofs() -> (PresenceProof, UnlockProof) {
    let mut soft = SoftKey::new(0x51, b"credential-alice");
    let store = store_with(&soft, key_id(1));
    let mut book = ChallengeBook::new();
    let p = issue(&mut book, 1, Purpose::Presence, 0);
    let silent = soft.assert(&p.client_data_hash, 0);
    let presence = verify_presence(
        &store,
        &book.consume(&p.nonce, 1).unwrap(),
        &silent.response(),
    )
    .unwrap();
    let u = issue(&mut book, 2, Purpose::Unlock, 0);
    let touched = soft.assert_verified(&u.client_data_hash);
    let unlock = verify_unlock(
        &store,
        &book.consume(&u.nonce, 1).unwrap(),
        &touched.response(),
    )
    .unwrap();
    (presence, unlock)
}

fn enabled() -> KeyPolicy {
    KeyPolicy::new(KeyMode::Off, false, true).unwrap()
}

fn remove(watch: &mut RemovalWatch) -> Vec<RemovalAction> {
    (0..u32::from(REMOVAL_CONFIRM_POLLS) + 5)
        .map(|_| watch.observe(false))
        .collect()
}

#[test]
fn test_hwk7_removal_locks_exactly_once() {
    let (presence, _) = proofs();
    let mut watch = RemovalWatch::new(&enabled());
    watch.arm_presence(&presence);
    assert!(watch.is_armed());
    assert_eq!(watch.observe(true), RemovalAction::None);
    let actions = remove(&mut watch);
    assert_eq!(
        actions
            .iter()
            .filter(|a| **a == RemovalAction::Lock)
            .count(),
        1
    );
    assert_eq!(
        actions[usize::from(REMOVAL_CONFIRM_POLLS) - 1],
        RemovalAction::Lock
    );
    assert!(!watch.is_armed());
    // Plugging the key back in never re-arms by itself, and never unlocks.
    assert_eq!(watch.observe(true), RemovalAction::None);
    assert!(remove(&mut watch).iter().all(|a| *a == RemovalAction::None));
}

#[test]
fn test_hwk7_a_short_glitch_does_not_lock() {
    let (_, unlock) = proofs();
    let mut watch = RemovalWatch::new(&enabled());
    watch.arm_unlock(&unlock);
    for _ in 0..10 {
        for _ in 1..REMOVAL_CONFIRM_POLLS {
            assert_eq!(watch.observe(false), RemovalAction::None);
        }
        assert_eq!(watch.observe(true), RemovalAction::None);
    }
    assert!(watch.is_armed());
}

#[test]
fn test_hwk7_never_armed_without_opt_in_or_verified_key() {
    let (presence, unlock) = proofs();
    let mut watch = RemovalWatch::new(&KeyPolicy::default());
    watch.arm_presence(&presence);
    watch.arm_unlock(&unlock);
    assert!(!watch.is_armed());
    assert!(remove(&mut watch).iter().all(|a| *a == RemovalAction::None));
    // Enabled but never armed: a FIDO device leaving means nothing.
    let mut watch = RemovalWatch::new(&enabled());
    assert!(remove(&mut watch).iter().all(|a| *a == RemovalAction::None));
}

#[test]
fn test_hwk7_revocation_disarms() {
    let (presence, _) = proofs();
    let mut watch = RemovalWatch::new(&enabled());
    watch.arm_presence(&presence);
    watch.disarm_key(&key_id(9));
    assert!(watch.is_armed());
    watch.disarm_key(&key_id(1));
    assert!(!watch.is_armed());
    assert!(remove(&mut watch).iter().all(|a| *a == RemovalAction::None));
}
