//! GitHub #573 (review finding PROT-01): which peers receive the detailed `ReasonClass`.

use soos_daemon::dispatcher::{disclosed_reason, ReasonDisclosure};
use soos_protocol::types::ReasonClass;

const ALL: [ReasonClass; 14] = [
    ReasonClass::FaceMatch,
    ReasonClass::NoFace,
    ReasonClass::MultipleFaces,
    ReasonClass::ScoreBelowThreshold,
    ReasonClass::PadFailed,
    ReasonClass::CameraUnavailable,
    ReasonClass::ModelUnavailable,
    ReasonClass::StaleFrame,
    ReasonClass::Timeout,
    ReasonClass::RateLimited,
    ReasonClass::UidMismatch,
    ReasonClass::MalformedRequest,
    ReasonClass::InternalError,
    ReasonClass::PolicyRefused,
];

#[test]
fn test_573_default_policy_is_root_only() {
    assert_eq!(ReasonDisclosure::default(), ReasonDisclosure::RootOnly);
}

#[test]
fn test_573_non_root_peer_receives_a_pad_rejection_as_a_non_match() {
    assert_eq!(
        disclosed_reason(ReasonDisclosure::RootOnly, 1000, ReasonClass::PadFailed),
        ReasonClass::ScoreBelowThreshold
    );
    for uid in [1, 1000, 65_534, u32::MAX] {
        for reason in ALL {
            let wire = disclosed_reason(ReasonDisclosure::RootOnly, uid, reason);
            assert_ne!(
                wire,
                ReasonClass::PadFailed,
                "uid {uid} must never see PadFailed"
            );
            if reason != ReasonClass::PadFailed {
                assert_eq!(wire, reason, "{reason:?} is not part of the oracle");
            }
        }
    }
}

#[test]
fn test_573_root_peer_and_test_policy_keep_the_detail() {
    for reason in ALL {
        assert_eq!(
            disclosed_reason(ReasonDisclosure::RootOnly, 0, reason),
            reason
        );
        assert_eq!(
            disclosed_reason(ReasonDisclosure::AllPeers, 1000, reason),
            reason
        );
    }
}
