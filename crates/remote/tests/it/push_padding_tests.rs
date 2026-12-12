//! GitHub #602 (RPSH-01, matrix PMP3): the push operator must not learn the alert class from
//! the size of a notification. Every payload the companion sends (alert summaries in both
//! preview modes, for every source, account and count magnitude; the test notification; the
//! back-online notice; the activity notice) encrypts to the same `PUSH_ENCRYPTED_BODY_BYTES`.
//!
//! Pure functions only: scripted randomness, no clock, no network.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use crate::common::passkey::sha256;
use crate::common::push::{decrypt_aes128gcm, ua_keys};

use soos_remote::alerts::AttemptKind;
use soos_remote::auth::{RandomError, RandomSource};
use soos_remote::config::PushPreviews;
use soos_remote::journal::{AccountClass, SourceClass};
use soos_remote::offline::{OfflineNotice, OfflineReason};
use soos_remote::push::{
    activity_payload_with, alert_payload, back_online_payload, test_payload, ActivityNotice,
    AlarmNotice, PushSummary,
};
use soos_remote::webpush::encrypt;
use soos_remote::PUSH_ENCRYPTED_BODY_BYTES;

const RP_ID: &str = "pc.tail1234.ts.net";

fn counter_random() -> RandomSource {
    let counter = Arc::new(AtomicU64::new(1));
    Arc::new(move |buf: &mut [u8]| -> Result<(), RandomError> {
        let n = counter.fetch_add(1, Ordering::SeqCst);
        let seed = sha256(&n.to_be_bytes());
        for (i, b) in buf.iter_mut().enumerate() {
            *b = seed[i % 32] ^ (i / 32) as u8;
        }
        Ok(())
    })
}

/// Every payload the companion can push, in both preview modes.
fn every_payload() -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let sources = [
        SourceClass::LockScreen,
        SourceClass::Sudo,
        SourceClass::Login,
        SourceClass::Other,
    ];
    let accounts = [AccountClass::Owner, AccountClass::Root, AccountClass::Other];
    let kinds = [AttemptKind::WrongPassword, AttemptKind::LockedOut];
    let counts: [(u32, u32); 5] = [(1, 0), (999, 0), (0, 1), (0, 999), (999, 999)];
    for previews in [PushPreviews::Detailed, PushPreviews::Generic] {
        for source in sources {
            for account in accounts {
                for kind in kinds {
                    for (wrong_password, locked_out) in counts {
                        let summary = PushSummary {
                            wrong_password,
                            locked_out,
                            newest_source: source,
                            newest_account: account,
                            newest_kind: kind,
                            first_unix_ms: 1_759_700_000_000,
                            last_unix_ms: 1_759_700_999_999,
                        };
                        out.push((
                            format!("alert {previews:?} {source:?} {account:?} {kind:?} {wrong_password}/{locked_out}"),
                            alert_payload(&summary, previews, RP_ID).unwrap(),
                        ));
                    }
                }
            }
        }
        for reason in [
            OfflineReason::NetworkLost,
            OfflineReason::WifiDisabled,
            OfflineReason::Sleep,
            OfflineReason::ShutdownOrCrash,
        ] {
            for intervals in [1u32, 999] {
                let notice = OfflineNotice {
                    reason,
                    intervals,
                    first_start_unix_ms: 1_759_700_000_000,
                    last_end_unix_ms: 1_759_786_400_000,
                    last_duration_ms: 86_400_000,
                };
                out.push((
                    format!("back online {previews:?} {reason:?} {intervals}"),
                    back_online_payload(&notice, previews, RP_ID).unwrap(),
                ));
            }
        }
        for n in [0u32, 1, 999] {
            let notice = ActivityNotice {
                passkeys_added: n,
                passkeys_removed: n,
                funnel_unlocks: n,
                funnel_rings: n,
            };
            let alarm = AlarmNotice {
                alarms: n,
                silent: n,
            };
            out.push((
                format!("activity {previews:?} {n}"),
                activity_payload_with(&notice, &alarm, previews, RP_ID).unwrap(),
            ));
        }
    }
    out.push(("test".to_string(), test_payload(RP_ID).unwrap()));
    out
}

/// PMP3 (GitHub #602, regression test of the issue): the plaintexts differ in length (the
/// detailed labels and the counts), the encrypted bodies do not; each still decrypts to its
/// exact payload.
#[test]
fn test_pmp3_every_push_payload_encrypts_to_one_body_length() {
    let ua_fixture = ua_keys();
    let ua = ua_fixture.ua_keys();
    let random = counter_random();
    let payloads = every_payload();
    let lengths: std::collections::BTreeSet<usize> =
        payloads.iter().map(|(_, p)| p.len()).collect();
    assert!(
        lengths.len() > 1,
        "the fixture covers plaintexts of different lengths"
    );
    for (label, payload) in &payloads {
        let body = encrypt(payload, &ua, &random).unwrap();
        assert_eq!(body.len(), PUSH_ENCRYPTED_BODY_BYTES, "{label}");
        assert_eq!(&decrypt_aes128gcm(&body, &ua_fixture), payload, "{label}");
    }
}
