# Plan Evaluation Report
- **Date**: 2026-12-28
- **Issue**: Password success reports (GitHub #925, F-002, and GitHub #926, F-005)
- **Branch**: `fix/password-success-report`
- **Base commit**: `ca9fcede`
- **Spec**: `AI/architect_spec_password_success_report.md`

Written by the session that wrote the spec, not by an independent evaluator. The independent check of this
change is the candid review.

## 1. Coverage Matrix
| Acceptance line | Spec element | Status |
|---|---|---|
| `setcred` without an authenticate sends nothing (#925, #926) | section 3 | OK |
| One event for the UID that was asked, `PAM_USER` changed or not | section 3 | OK |
| Remote `PAM_RHOST` sends nothing | section 3, both hooks | OK |
| Not after a soos `Allow`, not for `DELETE` or `REFRESH` | section 3 | OK |
| Dead-man countdown only for an enrolled face, through `sudo` too | section 4 | OK |
| Real `ssh`, `cron` and `sudo` | section 7, systemd harness part 8 | OK after F1 |
| Documentation names the hosts that report | section 7 | OK |

## 2. Facts Verified Against Code
| Fact cited by plan | Where | Actual value | Match |
|---|---|---|---|
| `setcred` runs the hook without an authenticate | libpam of the PC, `pending_report_libpam_tests.rs` on the old code | an event was sent | yes |
| `sudo` flag | `sudoers.so` 1.9.15p5 | `0x8`, and `0x8004` at the end | yes |
| `cron` flags | `cron` of Ubuntu 24.04 | `0x8002`, then `0x8008`, no `pam_authenticate` import | yes |
| polkit | `polkit-agent-helper-1` 124 | no `pam_setcred` import | yes |
| GDM | `gdm-session-worker` 46.2 | `0x2` or `0x8`, from one internal bit | the meaning of the bit is inferred (F2) |
| `event=` line runs only after a failure | `packaging/pam/`; `nix/module.nix` with `pam.nix` of the pinned nixpkgs | true for the packages; on NixOS `ldap`, `kanidm`, `sss` and `krb5` come after it | corrected (F3) |
| Size of `crates/daemon/src` | `wc -l` | about 19,690 | yes |

## 3. Pillar Analysis
- **Architecture**: blocking code only, no new exchange, wire format unchanged. PASS.
- **Deadline**: the handle data is memory; the event keeps its 20 ms budget. PASS.
- **Fail closed**: scenario: `pam_set_data` fails. Nothing is reported and the face stays refused. Scenario:
  the template lookup fails. The countdown is not restarted. PASS.
- **Dependencies**: none added. PASS.
- **Confidentiality**: one UID in the memory of the host process. PASS.
- **Test integrity**: four contract tests change, with the owner's explicit agreement (spec section 6). PASS.

## 4. Findings
- **[MAJOR, resolved] F1** The PAM matrix talks to `mock_daemon.py`, which keeps no back-off. The real programs run in the
  systemd harness, with the real daemon, like the `doas` case of GitHub #927.
- **[MINOR] F2** The GNOME unlock is read from machine code only. It stays pending in the matrix (FBO21).

- **[MAJOR, resolved] F3** Found by the second reader of the candid review: the event line dropped the pending report, so a
  network account on NixOS never reported its password. The event line now keeps it.

## 5. Verdict
VALIDATION_VERDICT: APPROVED
