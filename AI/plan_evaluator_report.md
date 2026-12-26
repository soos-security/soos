# Plan Evaluation Report
- **Date**: 2026-12-26
- **Issue**: The elevation refusal is a deny list of four PAM services (GitHub #927, F-001)
- **Branch**: `fix/elevation-allow-list`
- **Base commit**: `00d3c555`
- **Spec**: `AI/architect_spec_face_service_allow_list.md`

Written by the session that wrote the spec, not by an independent evaluator. The independent check of this
change is the candid review.

## 1. Coverage Matrix
| Acceptance line | Spec element | Status |
|---|---|---|
| `doas`, `please` and an arbitrary name get `Unavailable` / `PolicyRefused` by default | section 6 | OK |
| Supported login and lock-screen services still reach the face | section 4 | OK |
| `elevation = "allow"` behaves as before | section 7 item 6, section 9 | OK, one side effect stated |
| Docker case with the real `doas` | section 12 | OK after F2 |
| `Docs/DAEMON.md` and the ADR describe the rule | documentation phase | OK |

## 2. Facts Verified Against Code
| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| Only policy use of the list | `dispatcher.rs` step 6f | yes; `is_elevation_service` also decides `session_uid` | corrected (F1) |
| A policy refusal starts no key relay | `hwkey_unlock.rs` `wants_key` | `NotMatched` gives `None` in the three modes, and `key_only` needs an empty answer | yes |
| `ElevationPolicy::Deny` must stay in the dispatcher after the proximity gate | `proximity_adapter_contract.rs` | order pinned | yes |
| Service length bound | `Request::validate` | `MAX_SERVICE_LEN` only, no character rule | yes (F3) |
| Default service of `test-pam` | `admin-cli/src/args.rs` | `soos-admin` | yes |
| Size of `crates/daemon/src` | `wc -l` | 19,862 | yes |

## 3. Pillar Analysis
- **Architecture**: scenario: a peer sends `service = "swaylock"` for itself. It gets a verdict for its own
  UID only, as before; a root PAM host sends its real `PAM_SERVICE`. PASS.
- **Deadline**: the check is a scan of at most 39 short strings, before the pipeline. PASS.
- **Fail closed**: scenario: an owner lists `sudo-i` in the extra key. The alias is resolved and the file is
  refused. Scenario: a name differs by case or by a suffix. Exact match, refused. PASS.
- **Dependencies**: none added. PASS.
- **Confidentiality**: scenario: a peer sends a service with line breaks to forge a journal line. FINDING F3.
- **Test integrity**: the arbitrary-name test and the disjointness test fail against a longer deny list, and
  the lock-screen test fails against "refuse everything". PASS.

## 4. Findings
- **[MINOR] F1** Adding `doas` to the elevation list changes the unlock history. Stated in section 9.
- **[MAJOR, resolved] F2** The PAM matrix talks to `mock_daemon.py`, which has no policy: a `doas` case there
  would prove nothing. The case moves to the systemd harness, which runs the real daemon.
- **[MAJOR, resolved] F3** The refused name becomes peer-controlled text in the log. It is printed escaped, and
  a test sends control characters.

## 5. Verdict
VALIDATION_VERDICT: APPROVED
