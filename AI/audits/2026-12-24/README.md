# Full audit of 2026-12-24

Read-only audit of the whole repository at commit `309fc5b8`, run from 2026-12-24 to 2026-12-26 by independent AI agents: auditors searched, then other agents re-read the code and tried to refute every finding.

- Fix order and progress: tracking issue #997. Every confirmed finding is in one of its issues, with the location, the impact, a proposed fix and acceptance criteria. All of them carry the label `review-2026-12-24`.
- This page adds what the issues do not hold: the index of all findings, the plausible and rejected ones, the method and its limits.
- Line numbers are those of commit `309fc5b8`. Check them again before you edit.

## 1. Result

| | Critical | High | Medium | Low | Informational | Total |
|---|---|---|---|---|---|---|
| Confirmed | 0 | 0 | 37 | 160 | 81 | 278 |
| Plausible | 0 | 0 | 3 | 31 | 1 | 35 |
| Rejected | | | | | | 11 |

**Verdict: not ready for v1.0.0 yet.** No confirmed finding lets a stranger in remotely. Several medium ones touch what v1 promises:

- **Authentication**: `doas` can still get a face approval under the default elevation refusal (F-001, #927); a key-based SSH login resets the face back-off (F-002, #925); `sudo` and polkit never lift the "password required" state (F-005, #926).
- **Security key**: the PIN hash is relayed to a device that was not verified (F-004, #928); the key fallback comes too late when the camera is unavailable (T-degraded-X-01, #929).
- **Install and update**: an update can stop the daemon from starting beside a sealed key (F-023, #933); a setup run can turn Funnel on without asking (F-033, #934) or drop security options (F-037, #935).
- **Data loss**: `soos-enroll rekey` can destroy the key of a relocated store (F-016, #949).

Suggested gate for v1.0.0: the findings above and the rest of the security key and install batches. This is advice; the owner decides.

Decisions the owner has to take: allow list or longer deny list for F-001; whether the residual that the ADR of #621 accepts still stands (F-038); and the change of two contract tests for F-002 and F-005.

## 2. Method and limits

- 34 zones covered every production file, with one auditor each, plus a second independent auditor on 5 critical zones (PAM, daemon authentication, IPC core, stores, remote server) and 6 cross-cutting themes. 45 auditors returned 380 raw findings, 324 after deduplication.
- 27 verifiers. Seven findings (F-001 to F-006 and F-023) had three verifiers: code reading, threat model, reproduction by test. The others had one verifier per batch, so low and informational findings were re-read less deeply than medium ones.
- The previous review (2026-11-10) was not read during the search. It was compared afterwards.
- The search stopped for lack of quota, not because it had run dry. More findings may exist.

**Not tested**: no real hardware (camera, Bluetooth, FIDO key, TPM2, speakers, phone), no running system, no container, no browser, no Android build. The behaviour of `sshd`, `sudo`, `su` and `login` comes from reading; that of `doas`, `cron`, `authselect`, `dpkg` and `rpm` comes from general knowledge and still needs a run.

## 3. Confirmed findings

### 3.1 Medium (37)

| Finding | Severity | Location | Title | Issue |
|---|---|---|---|---|
| F-001 | medium | `crates/protocol/src/service.rs:15` | The elevation refusal is a deny list of four PAM service names (sudo, su, runuser, polkit-1), so doas and any other privilege-granting PAM service still get a face Allow under the default [auth] elevation = "deny" | #927 |
| F-002 | medium | `crates/pam/src/lib.rs:337` | pam_sm_setcred reports PasswordSucceeded for every pam_setcred(PAM_ESTABLISH_CRED), also when no authentication ran in the transaction (cron jobs, SSH key logins, su from root), which resets the terminal face back-off and restarts the dead-man countdown without any credential | #925 |
| F-004 | medium | `crates/hwkey-adapter/src/relay.rs:165` | The PIN relay picks its key on an unverified silent assertion, so a fake FIDO HID device receives the encrypted PIN hash under a key it shares and recovers the owner's PIN-equivalent hash | #928 |
| F-005 | medium | `crates/pam/src/lib.rs:337` | The documented way out of the terminal 'password required' face state does not exist for sudo, polkit and display-manager re-authentication: sudo calls pam_setcred(PAM_REINITIALIZE_CRED) after switching PAM_USER to root, and polkit-agent-helper-1 never calls pam_setcred | #926 |
| F-007 | medium | `crates/admin-cli/src/pam_check.rs:582` | The password-path model of gdm enable and pam check lets every credential module succeed, so a second factor that only the accounts of the second credential module must pass is not seen, and the face rule is inserted in front of it | #948 |
| F-008 | medium | `crates/admin-cli/src/absence_lock_config.rs:138` | absence-lock, sonar and key-unlock check 'every other key unchanged' against the block-stripped text instead of the original file, so keys set by hand under a block-owned [presence] or [hwkey] header are silently moved to another table or deleted | #950 |
| F-009 | medium | `android/app/src/main/java/org/soos/remote/Launcher.kt:17` | The PC unreachable heartbeat is scheduled only by the Pair tap, so after a force stop it never runs again although the documentation says opening the app restores it | #953 |
| F-012 | medium | `crates/companion-identity/src/challenge.rs:213` | The Funnel lost-mode challenge pool is one 4-slot pool shared by every web session and never evicts, so one live (for example stolen) web session can keep every other Funnel session from arming lost mode | #954 |
| F-013 | medium | `crates/daemon/src/dispatcher.rs:2014` | Interactive demand is registered before any admission and has no time bound: a socket client can keep the absence lock and presence scans from ever sampling | #942 |
| F-014 | medium | `crates/daemon/src/config.rs:1859` | A daemon.toml that resolves to nothing (a dangling symbolic link, for example one that points into /home, hidden by ProtectHome=yes) is treated as 'no file': the daemon starts on the built-in defaults and logs nothing about it | #936 |
| F-015 | medium | `scripts/download_models.sh:592` | Every reinstall (and every setup.sh run that sees a hand-edited manifest) replaces the deployed models manifest and silently disables an operator-enabled optional model, including the second PAD member | #937 |
| F-016 | medium | `crates/enrollment-cli/src/rekey.rs:104` | soos-enroll never reads the store locations of daemon.toml, so rekey with default paths commits a rotation that rewrote nothing and destroys the key of a store kept in a relocated directory | #949 |
| F-018 | medium | `crates/gui/src/feature_control.rs:126` | Turning Internet access off in the GUI leaves `locate_funnel = true`, so soos-remote refuses its configuration and stays down | #955 |
| F-021 | medium | `crates/hwkey-adapter/src/stick.rs:273` | The plain-stick mount check takes the first mountinfo line of the device and then demands that exact mount id, which fails when the filesystem is listed twice, as under the shipped ReadWritePaths= drop-in | #930 |
| F-022 | medium | `crates/hwkey-adapter/src/enroll.rs:147` | Enrolment accepts keys that the only unlock path can never use (PIN/UV protocol 1 only), and reports success | #931 |
| F-023 | medium | `scripts/provision_master_key.sh:49` | The key provisioning helper only tests for master.key: it mints a new plain key beside a TPM2-sealed key (or beside existing templates) on every package upgrade, installer re-run or NixOS daemon start, and the daemon then refuses to start | #933 |
| F-025 | medium | `crates/policy/src/face_backoff.rs:174` | Face back-off cool-downs and decay follow the wall clock: a forward time step from an unauthenticated time source releases them without root | #941 |
| F-028 | medium | `crates/presence-core/src/tracker.rs:81` | The per-lock-period spoof-veto cap is tied to a tracker epoch that restarts whenever the locked session is missing from one snapshot, so switching VT away and back at the lock screen resets the cap | #943 |
| F-029 | medium | `crates/daemon/src/proximity/gate.rs:157` | The proximity clocks stop during suspend, so a Near from before the suspend is treated as fresh after resume | #946 |
| F-030 | medium | `crates/daemon/src/proximity/monitor.rs:142` | Discovery is started once and never checked again: after a Bluetooth power cycle or a bluetoothd restart the phone reads Away with a 'working' adapter until soos-daemon restarts | #947 |
| F-031 | medium | `crates/password-alerts/src/alerts.rs:129` | Lock-screen wrong passwords are dropped once the last counted attempt of the lock session is more than one hour old (no history, no push, no intruder alarm) | #944 |
| F-033 | medium | `setup.sh:1039` | ./setup.sh skips its opt-in and its Funnel question whenever any remote.toml exists, then runs the engine with --yes and no --funnel, whose default for a file that setup did not write is Funnel on | #934 |
| F-035 | medium | `crates/setup-tui/src/command.rs:396` | The soos-setup wizard tells the owner that setup never edits the PAM stack, although the engine it drives activates the PAM profile by default, and it reports exit 6 as 'the PAM stack was restored' even when it was not | #938 |
| F-037 | medium | `scripts/setup.sh:157` | A setup re-run removes the hardening keys device_bound_actions, allow_lock and allow_lock_funnel from remote.toml and restarts soos-remote without them | #935 |
| F-038 | medium | `scripts/setup.sh:1578` | The cargo configuration check of GitHub #621 runs once at preflight; a file planted above the checkout afterwards is loaded by both builds | #939 |
| F-039 | medium | `crates/evidence-store/src/store.rs:1170` | Evidence retention trusts the wall clock with no sanity check: a clock set more than 7 days forward or more than 1 day back makes the daemon delete every evidence partition | #945 |
| F-041 | medium | `crates/remote/assets/app.js:2637` | Stop the ring, Stop the alarm and the notification buttons never open the sign-in screen on 403 login_required, so on the tailnet they are refused with no way to sign in | #956 |
| F-043 | medium | `crates/remote/assets/app.js:3756` | resume() never retries: after one failed /api/auth/state the page stays on 'Unreachable' or 'Connecting' with no stream and no poll for as long as it stays in the foreground | #957 |
| F-044 | medium | `crates/remote/assets/app.js:1704` | Passkey enrolment forces authenticatorAttachment 'platform', so a security key cannot be enrolled although the documentation of device_bound_actions tells the owner to choose it in the passkey prompt | #958 |
| F-053 | medium | `crates/admin-cli/src/presence_mode.rs:38` | `soos-admin status` prints 'Absence Lock: ON (locks after N s ...)' from daemon.toml alone while a kill switch that soos-admin itself manages has stopped the absence watch | #951 |
| F-112 | medium | `crates/daemon/src/hwkey.rs:169` | A failed lock action of lock on removal is never retried, and the watch is already disarmed | #932 |
| F-120 | medium | `scripts/install.sh:1290` | install.sh with a prefix other than /usr installs a daemon unit that still starts /usr/libexec/soos/soos-daemon | #940 |
| T-degraded-X-01 | medium | `crates/daemon/src/dispatcher.rs:2348` | Security key fallback mode: the camera-unavailable answer is held to the end of the request before the key relay starts, so the PIN challenge reaches pam_soos.so too late | #929 |
| alarm-ring-intruder-X-01 | medium | `crates/ring/src/pipewire.rs:41` | The internal speaker is recognised only by an ALSA profile named analog-*, so on laptops whose sound card uses UCM (HiFi profiles, most Intel SOF machines) no sink is ever InternalAnalog and the ring stays on the Bluetooth, USB or HDMI default | #961 |
| gui-render-X-02 | medium | `crates/gui/src/app.rs:469` | A failed or refused profile refresh empties the list but keeps it marked as loaded, which skips the replace-template confirmation | #959 |
| gui-render-X-03 | medium | `crates/gui/src/app.rs:561` | The guided enrollment session is kept after a successful save: the Save button stays armed with the previous person's face | #960 |
| sonar-X-01 | medium | `crates/sonar-helper/src/flow.rs:376` | After an output change the monitor restarts its streams at once and forever: no pause, no failure count, while the route still reads as internal | #962 |

### 3.2 Low (160)

| Finding | Severity | Location | Title | Issue |
|---|---|---|---|---|
| F-010 | low | `crates/camera-v4l/src/resolver.rs:350` | On a shared by-id stem the supervisor pins another sensor type than the resolver uses: with sensor_preference rgb or any, a device loss moves the daemon to the IR node | #969 |
| F-011 | low | `.github/workflows/release.yml:34` | The release trust chain names branch protection of main as a control, while the repository itself says main has no branch protection and the owner checklist never enables it | #970 |
| F-017 | low | `crates/enrollment-cli/src/rekey.rs:161` | `rekey` and `keys seal\|unseal` guard the evidence key with a lock derived from the master key path only, so the evidence key can be rotated under a running daemon | #966 |
| F-019 | low | `crates/gui/src/ipc_camera.rs:330` | A transient session or placement refusal of the daemon preview is treated as a permanent authorization refusal: the camera preview stops for good and the banner gives wrong advice | #977 |
| F-020 | low | `crates/proximity/src/tap.rs:185` | The tour says that with face unlock off only passwords unlock the PC, and that with remote unlock off the phone can never unlock it; the tap unlock of the daemon honours neither switch | #981 |
| F-026 | low | `crates/presence-core/src/lost_mode.rs:172` | The persistent lost-mode latch is created without fsync, so a power cut in the seconds after arming undoes it while the phone was already told it is armed | #973 |
| F-027 | low | `crates/daemon/src/dead_man.rs:119` | A dead-man stamp left by an earlier run is trusted at start: turning the rule back on, or restarting a daemon that was down, arms lost mode and locks every session at once | #974 |
| F-032 | low | `crates/remote/src/server.rs:2261` | A stalled request body is closed without being counted and connection permits have no per-session or per-caller bound, so one web session can hold all 8 Funnel permits (one allowed tailnet device all 16 connections) | #988 |
| F-034 | low | `setup.sh:647` | ./setup.sh recognises a PAM stack that could not be restored only from a sentence in its log file; the engine exits 6 in both cases, so a log that cannot be written or was replaced hides the login-at-risk state | #980 |
| F-036 | low | `crates/setup-tui/src/wizard.rs:670` | In the soos-setup wizard, 'Skip this step' after exit 8 runs setup again with --no-remote, which removes nothing: the wizard ends with 'Setup finished' and 'Skipped: Phone companion' while the companion is installed, running and published | #980 |
| F-042 | low | `crates/remote/assets/app.js:1648` | Sign out shows 'Signed out' whatever the answer of the logout request, so a failed logout leaves a valid session cookie behind a screen that says the session ended | #995 |
| F-046 | low | `crates/admin-cli/src/gdm.rs:814` | gdm enable does not apply the tail check of GitHub #574 when GDM reaches a shared soos rule, and still removes the disable flag and reports Enabled | #964 |
| F-047 | low | `crates/admin-cli/src/gdm.rs:203` | The gates copied into the GDM managed block are a snapshot: a gate added later to the shared stack is bypassed by the face login, and gdm status still reports Installed and Enabled | #964 |
| F-048 | low | `crates/admin-cli/src/gdm.rs:790` | gdm enable and gdm status take any pam_soos.so line of the file (the password-failed hook, any group, any control) for the face rule: enable writes nothing, removes the disable flag and reports Installed and Enabled | #965 |
| F-049 | low | `crates/admin-cli/src/pam_check.rs:332` | A second mandatory credential module is never reported as skipped: the face replaces 'required pam_unix.so' plus 'required pam_fprintd.so' or 'required pam_sss.so' without a refusal | #964 |
| F-050 | low | `crates/admin-cli/src/pam_check.rs:752` | pam check analyses only soos rules that end the stack; a jump-form rule ([success=N], the packaged Arch and Debian form) is never compared, yet the report says no rule is skipped | #965 |
| F-052 | low | `crates/admin-cli/src/gdm.rs:332` | gdm enable deletes whatever file --disable-file names, even outside /etc/soos, right after warning that the file is not a flag | #965 |
| F-054 | low | `crates/admin-cli/src/status.rs:171` | `soos-admin status` turns every socket error, including 'permission denied', into 'OFFLINE / UNHEALTHY', and its doc comment promises errors it never returns | #965 |
| F-055 | low | `crates/admin-cli/src/status.rs:190` | The daemon query of `soos-admin status` has no overall deadline: connect() is unbounded and the 500 ms timeout applies to each read, not to the exchange | #965 |
| F-056 | low | `crates/admin-cli/src/logs.rs:259` | `soos-admin logs` pipes the standard error of journalctl and never reads it, so its hints and error messages are lost | #965 |
| F-057 | low | `crates/admin-cli/src/redact.rs:184` | The log redaction misses every secret key with a prefix or a hyphen, common names such as passwd, passphrase and pin, and the tail of a quoted value that contains an escaped quote or of an unquoted value that contains a space | #964 |
| F-059 | low | `crates/cli/src/terminal.rs:154` | The soos-cli menu does not react to SIGINT, SIGTERM or SIGQUIT while it waits for Enter after a run | #965 |
| F-060 | low | `crates/cli/src/terminal.rs:155` | Ctrl-D or a byte that is not UTF-8 at the 'press Enter' prompt ends the soos-cli menu with the hang-up code 129 | #965 |
| F-061 | low | `crates/cli/src/ui.rs:51` | The soos-cli menu never scrolls: on a short terminal the selection moves to entries that are not drawn and Enter runs them | #965 |
| F-062 | low | `crates/cli/src/input.rs:159` | An ESC byte that arrives alone in a read is taken as Quit, so an arrow key split across two reads closes the menu | #965 |
| F-063 | low | `crates/admin-cli/src/user.rs:27` | `soos-admin add-user` (and the setup step that calls it) refuses account names that the system accepts: upper case letters, dots, and directory-service names | #965 |
| F-064 | low | `crates/admin-cli/src/config_write.rs:189` | replace_file reports a failure, and its callers promise 'the file is then unchanged', when the directory sync fails after the rename has already replaced daemon.toml | #966 |
| F-065 | low | `android/app/src/main/java/org/soos/remote/ProximityService.kt:252` | The tap unlock prompt names the PC of the stored web origin for every bonded central, and one live challenge is shared by all centrals, so the owner cannot tell which device a confirmation unlocks | #995 |
| F-069 | low | `crates/camera-v4l/src/v4l_impl.rs:667` | The reopen backoff is never reset by a healthy streaming session | #969 |
| F-071 | low | `crates/camera-v4l/src/capture.rs:438` | No upper bound on the frame size granted by the driver | #968 |
| F-072 | low | `scripts/release_verify_tag.sh:107` | release_verify_tag.sh never checks that the tag signature is an SSH signature, so a PGP-signed tag is verified against the local GnuPG keyring and not against packaging/release_signers | #970 |
| F-073 | low | `.github/workflows/ci.yml:931` | The Fedora and Arch PAM matrix and package deployment jobs run only after the merge and gate nothing: they are not in ci-success-main and no release step requires a green run on the tagged commit | #971 |
| F-074 | low | `scripts/check_no_key_material.sh:36` | The packaging guard against shipped keys matches only names that end in .key | #970 |
| F-075 | low | `scripts/candid_subagent.sh:114` | The candid report is bound to a fingerprint of every untracked file of the working tree, but save.sh commits only tracked changes and six directories, so the commit it creates can be refused at push | #971 |
| F-076 | low | `tests/docker/Dockerfile.fedora:8` | The Fedora leg of the PAM matrix and of the package tests is pinned to Fedora 40, end of life since May 2025, and no automation refreshes the pinned base images | #985 |
| F-077 | low | `scripts/pr_loop.sh:170` | pr_loop.sh gives up after 45 minutes although two pull request jobs may run 60 and 75 minutes; its comment says the longest job timeout is 40 minutes | #971 |
| F-080 | low | `crates/companion-http/src/http.rs:695` | A partly read request body is freed without being wiped on the error and timeout paths of read_body, against the comment above the decoder | #988 |
| F-081 | low | `crates/admission/src/session_policy.rs:150` | An unprivileged peer passes the local-session check with any seatless active session of its UID, so a remote same-UID process can run face scans | #973 |
| F-083 | low | `crates/daemon/src/backoff_store.rs:167` | Face back-off state is written outside the lock, so concurrent writers can persist an older snapshot | #974 |
| F-084 | low | `crates/daemon/src/socket.rs:316` | Single-instance protection of the socket ends when `bind_socket` returns: a second daemon removes the live socket node, and the first one later removes the second's | #974 |
| F-085 | low | `crates/daemon/src/dispatcher.rs:1438` | The dead-man countdown is device-wide and is restarted by any account's success | #974 |
| F-086 | low | `crates/daemon/src/config.rs:264` | The ranges that Docs/DAEMON.md gives for [pipeline.face_backoff] are not enforced: values such as free_vetoes = 4000000000 or decay_secs = 1 are accepted and silently neutralise the spoof back-off | #972 |
| F-087 | low | `crates/daemon/src/main.rs:743` | After SIGTERM the socket stays bound, with nobody accepting, for up to about 2.1 s of worker stop budgets, although the documentation says the listener is dropped first | #974 |
| F-088 | low | `crates/daemon/src/main.rs:568` | With presence_intent = "double_blink" the accept loop starts only after the blocking eye-state model load, although READY=1 is already sent and the socket is bound | #974 |
| F-089 | low | `crates/daemon/src/main.rs:734` | A lost-mode arming that lands in the last second before, or during, a daemon shutdown is never followed by the session lock | #974 |
| F-091 | low | `scripts/onnx_graph_digest.py:132` | onnx_graph_digest.py never checks protobuf wire types, so two files with the same structural digest can load as different graphs in ONNX Runtime | #979 |
| F-092 | low | `nix/models.nix:13` | nix/models.nix carries a second, hand-written copy of the model URLs and SHA-256 digests that nothing compares with models/manifest.toml, while the NixOS page says a manifest digest change propagates by rebuild | #984 |
| F-093 | low | `scripts/download_models.sh:501` | download_models.sh reports a model as deployed and verified from its SHA-256 alone and never repairs owner, mode or a symbolic link, which the root daemon then refuses | #980 |
| F-094 | low | `scripts/download_models.sh:572` | Model deployment is not transactional: files are renamed into place one by one and the manifest is then overwritten in place with cp, so an interrupted or failed run can leave a store the daemon refuses | #980 |
| F-095 | low | `scripts/download_models.sh:533` | The download is not size-bounded during transfer on curl older than 8.4.0, and a file:// source is copied whole before any size check | #979 |
| F-096 | low | `crates/enrollment-cli/src/main.rs:187` | soos-enroll holds the master key, templates and frames but never disables core dumps, unlike soos-daemon, soos-gui and soos-remote | #964 |
| F-097 | low | `crates/enrollment-cli/src/service.rs:1524` | `soos-enroll list` fails as a whole when one template cannot be read | #966 |
| F-098 | low | `crates/enrollment-cli/src/service.rs:1103` | `enroll` aborts and `verify` returns a generic error when one frame is rejected as too close, without landmarks or not alignable | #966 |
| F-099 | low | `crates/enrollment-cli/src/service.rs:2472` | Camera-only commands (`debug-vision`, `presence calibrate-distance`, `presence calibrate-attention`) open the template store and load or mint the master key | #966 |
| F-100 | low | `crates/enrollment-cli/src/service.rs:1218` | `verify` does not check the account binding of the template, so it reports `Allow` for a template soos-daemon refuses | #966 |
| F-101 | low | `crates/enrollment-cli/src/service.rs:1173` | `--mock enroll --yes` can replace a real template created during the capture | #966 |
| F-102 | low | `crates/enrollment-cli/src/service.rs:1776` | `debug-vision --embed-frame` leaves unwiped copies of the camera frame in memory and a partial report on a failed write | #964 |
| F-103 | low | `crates/gui/src/camera_source.rs:119` | The retry bound of the camera source planner is reset by every failed direct open, so a direct open failure is retried every second without end | #977 |
| F-104 | low | `crates/gui/src/onboarding.rs:979` | The atomic user-file write does not sync the directory after the rename, so a remote.toml switch-off reported as saved can be undone by a power loss | #977 |
| F-105 | low | `crates/gui/src/main.rs:92` | The GUI exits before it creates a window when a model or the model store fails its checks, so the pause and feature switches become unreachable without any message on screen | #977 |
| F-107 | low | `crates/hwkey-adapter/src/removal_monitor.rs:321` | Lock on removal can be kept from arming, or from firing, by a device that only adds hidraw nodes | #981 |
| F-110 | low | `crates/daemon/src/hwkey.rs:91` | The lock-on-removal status file and /run/soos/proximity-status are created 0600 under the unit's UMask=0077, so the soos group they are written for cannot read them | #974 |
| F-111 | low | `crates/hwkey/src/record.rs:30` | The store can be written larger than MAX_STORE_BYTES, after which no command and no unlock can load it any more | #982 |
| F-113 | low | `crates/hwkey-adapter/src/relay.rs:193` | One 3 s deadline and a limit of four devices cover the whole key search, so one silent, slow or fake FIDO HID device ahead of the real key denies every key unlock | #981 |
| F-114 | low | `crates/ctap-pin/src/lib.rs:110` | soos-ctap-pin states that every secret is zeroized, but the PIN and the derived keys stay in the working state of the SHA-256, HMAC and AES objects | #981 |
| F-115 | low | `crates/daemon/src/hwkey.rs:200` | A failed write of the removal status file is recorded as written and is not retried until the status changes | #974 |
| F-117 | low | `crates/inference-ort/src/pad.rs:298` | PAD softmax turns non-finite logits into a uniform distribution, so a broken PAD output becomes a spoof verdict instead of an inference error | #969 |
| F-118 | low | `crates/inference-ort/src/registry.rs:111` | The deployed manifest is opened, read and parsed, following symbolic links, before the root-owned-store check, and the parse error that is logged quotes a line of the file | #968 |
| F-121 | low | `scripts/pam_activate.sh:209` | The Arch system-auth edit does not look at numeric jumps of rules placed before its anchor, so such a jump lands two rules early after the edit | #980 |
| F-122 | low | `scripts/uninstall.sh:556` | uninstall.sh restores a stale *.soos-backup when a rule was removed after the backup was taken, bringing the removed rule back | #980 |
| F-123 | low | `nix/module.nix:418` | The NixOS daemon and soos-remote units are not the same sandbox as the packaged units, although the module and the documentation say they are | #979 |
| F-124 | low | `scripts/install.sh:941` | A second Ctrl-C or TERM during the install.sh rollback aborts the rollback half-way | #980 |
| F-126 | low | `crates/policy/src/face_backoff.rs:231` | The terminal 'password required' state is avoided by pausing: decay forgets the whole veto count after one quiet hour | #973 |
| F-128 | low | `crates/lockstatus/src/lost_mode.rs:47` | The lost-mode sign client bypasses the per-user coordination: lock-screen clients of one user can hold two or more daemon connections at once | #978 |
| F-130 | low | `crates/lock-widget/src/lost_sign.rs:88` | The lock widget clips a lost-mode contact line that is wider than the output (for example on portrait outputs) instead of scaling it down, because the text scale comes from the height only | #978 |
| F-132 | low | `crates/daemon/src/proximity/locker.rs:57` | A lock on arming that locks one seat session and fails on another counts as a success, so the session that was not locked is never retried | #974 |
| F-133 | low | `crates/daemon/src/dispatcher.rs:2619` | When only the runtime latch could be written, the daemon still answers a plain Allow and the phone shows 'lost mode armed', although a reboot clears it | #975 |
| F-134 | low | `crates/pam/src/ipc.rs:471` | connect_with_timeout waits for EINPROGRESS, which Linux never returns for AF_UNIX: the poll branch is dead code and a full listen queue fails at once instead of being waited for within the budget, unlike what the documentation says | #984 |
| F-135 | low | `crates/pam/src/ipc.rs:884` | A security key challenge on a stack without key_pin, or an empty or cancelled PIN, is reported as a protocol violation: a LOG_WARNING 'malformed or out-of-sequence message' at every attempt, and the user reads 'Face not recognized' | #982 |
| F-136 | low | `crates/daemon/src/presence/worker.rs:921` | The absence lock can be held off indefinitely from the unlocked session without any credential, because a tick that does not reach the watch forgets the period and the next period counts the owner as seen | #973 |
| F-137 | low | `crates/daemon/src/presence/worker/absence_lock.rs:311` | The absence lock never checks that the session actually locked: when nothing reacts to logind's Lock signal it logs a lock, stays quiet for the whole absence and the session stays open | #975 |
| F-138 | low | `crates/daemon/src/presence/worker.rs:957` | While a locked session is gated by the screen, the lid, PAM demand, the face back-off or the rate limit, every 1 s tick still decrypts the owner's template and reads every PAM stack file and the whole of /etc/shadow | #975 |
| F-139 | low | `crates/daemon/src/presence/worker.rs:1200` | With presence_intent set and no eye-state backend, every scan interval still records a rate-limit attempt and shows 'Blink twice to unlock' although the scan aborts before the camera wakes | #975 |
| F-140 | low | `crates/daemon/src/main.rs:646` | A panic of the presence worker also stops the absence lock until the daemon restarts, and the only message says that auto-unlock is disabled | #975 |
| F-141 | low | `crates/presence-core/src/tracker.rs:73` | A session that is locked again inside one poll interval after a presence unlock keeps its pending-unlock flag, is marked locker_ignored 5 s later and is never scanned in the new lock period | #975 |
| F-142 | low | `crates/daemon/src/proximity/tap_unlock.rs:394` | The tap step verifies an answer with clock values taken before up to 5 s of logind and BlueZ calls | #982 |
| F-144 | low | `crates/remote/src/alerts.rs:474` | A follower restart after a first run that parsed no entry replays the whole journal (--since=@0) instead of the 24 h window | #989 |
| F-149 | low | `crates/password-alerts/src/alerts.rs:855` | The acknowledgement marker is written without the parent-directory check and lock that the push and offline stores use | #988 |
| F-150 | low | `crates/remote/src/server.rs:3723` | Camera stream redeems the view token without re-checking the lock-state gate | #988 |
| F-151 | low | `crates/remote/src/main.rs:222` | Passkey and push maintenance subcommands exit 78 without XDG_RUNTIME_DIR although they never use the socket | #989 |
| F-153 | low | `crates/remote/src/server.rs:3217` | The 2 s unlock flow deadline is shorter than the sum of the bounds of its steps, so a slow logind snapshot turns an authenticated unlock into 503 after the passkey assertion and the daemon permit were already consumed | #989 |
| F-154 | low | `crates/remote/src/server/ring_handlers.rs:393` | A ring started within one watch interval of the previous ring's end aborts the old watcher before it writes its `ring ended` audit line | #989 |
| F-155 | low | `crates/remote/src/server/locate_handlers.rs:82` | An anonymous Funnel client can tell whether `locate` is enabled: the two locate paths answer 404 when it is off and 403 login_required when it is on | #988 |
| F-156 | low | `crates/setup-tui/src/wizard.rs:730` | The soos-setup wizard blames a failure without a mapped marker on the first step that printed no marker: steps that have nothing to do print none, and the pam markers are not mapped at all | #980 |
| F-160 | low | `scripts/setup.sh:1718` | system_up_to_date ignores six files install.sh installs, so a re-run can report 'installed files equal the build' and leave them stale | #980 |
| F-162 | low | `scripts/setup.sh:5497` | Nothing stops two setup runs (or setup and install.sh) from running at the same time | #980 |
| F-163 | low | `scripts/setup.sh:5406` | After a PAM failure whose restore is incomplete, the run goes on to install Tailscale and wait for a sign-in | #980 |
| F-165 | low | `crates/biometric-store/src/rekey.rs:167` | A staged rotation key torn by a crash leaves a stuck state: rekey fails on it for ever and the daemon refuses to start, with no automatic recovery | #994 |
| F-166 | low | `crates/biometric-store/src/sealing.rs:710` | A crash during keys unseal can leave the plain key in <key>.unseal.tmp, and nothing removes it if the owner then keeps the store sealed | #993 |
| F-167 | low | `crates/biometric-store/src/presence.rs:74` | A new user who reuses the UID of a removed account inherits that account's presence auto-unlock opt-in, because 'new enrollment' is decided by the existence of a template file | #993 |
| F-168 | low | `crates/evidence-store/src/store.rs:785` | The eviction index is read back as file names and joined to the partition path without validation before a root unlink | #993 |
| F-169 | low | `crates/evidence-store/src/store.rs:197` | The class of an evidence write is inferred from its headroom, so a telemetry write whose headroom rounds to zero is treated as an observed write and may evict presentation-attack snapshots | #994 |
| F-171 | low | `crates/evidence-store/src/store.rs:816` | No shipped program can decrypt or display an evidence snapshot: load_snapshot and to_rgb24 are called only by tests | #984 |
| F-172 | low | `crates/vision/src/scene.rs:123` | frame_scene_usable leaves an unwiped full RGB copy of the camera frame in the root daemon heap on every zero-face presence capture | #968 |
| F-173 | low | `crates/daemon/src/consensus.rs:717` | One undecodable MJPEG frame aborts the whole face attempt as an internal error instead of being skipped as an unusable capture | #975 |
| F-174 | low | `crates/tflite-onnx/src/convert.rs:392` | The TFLite converter does not bound the attribute lists it emits: TRANSPOSE perm and MEAN axes of any length are copied into every node, outside the MAX_EMITTED_ELEMENTS budget | #968 |
| F-175 | low | `crates/vision/src/pose.rs:65` | estimate_head_pose does not remove the head roll before computing yaw and pitch, so a tilted head looking straight at the screen is reported as turned (and a turned head can read as frontal) | #969 |
| F-176 | low | `crates/remote/assets/app.js:717` | The 1 s tick re-renders from the last view and undoes both the disabled state of Lock, Unlock and Lost mode during a request in flight and the 'Unreachable' marking after a failed request | #996 |
| F-177 | low | `crates/remote/assets/app.js:583` | showLogin() does not hide the Find my PC card, and renderPush and renderPasskeys have no signed-out guard, so app cards can stay or reappear on the sign-in screen | #996 |
| F-178 | low | `crates/remote/assets/app.js:2805` | The intruder alarm card (and the ring and camera cards) are only refreshed on resume or after an own action, so an alarm that goes off while the page stays open is not shown and has no Stop button | #996 |
| F-179 | low | `crates/remote/assets/app.js:3244` | The live camera view has no stall watchdog: when the stream goes silent the last frame stays on screen under 'Live view of the PC camera' | #996 |
| F-180 | low | `crates/remote/assets/app.js:3277` | A camera view whose passkey ceremony finishes while the page is hidden starts anyway and nothing stops it | #996 |
| F-181 | low | `crates/remote/assets/sw.js:211` | The service worker checks no time for activity and test notifications, so a delayed activity notice is shown as current, and with unusable storage these kinds have no replay check at all | #995 |
| F-183 | low | `crates/admin-cli/src/pam_check.rs:815` | pam check lists only the services of /etc/pam.d: a service shipped only in /usr/lib/pam.d or /usr/etc/pam.d is neither checked nor mentioned | #963 |
| T-chains-local-X-01 | low | `crates/presence-core/src/lost_mode.rs:273` | Any member of group soos can arm the machine-wide persistent lost-mode latch, which locks every seat session and turns every soos unlock path off for every account until root clears it | #973 |
| T-chains-local-X-04 | low | `crates/daemon/src/proximity/tap_unlock.rs:533` | The dead-man countdown is not restarted by most real owner authentications (tap unlock, sudo and polkit passwords, user-level locker password), so an owner who uses the PC every day can still get lost mode armed and every session locked | #975 |
| T-chains-local-X-06 | low | `crates/admission/src/event_gate.rs:153` | A wrong su or sudo password typed inside an SSH session can seal a photo of the person at the desk as password-failure evidence: the 'remote never captures' rule looks at the PAM service name, not at the caller's session | #973 |
| T-chains-remote-X-04 | low | `android/app/src/main/java/org/soos/remote/LinkActivity.kt:86` | A soos://pair link from any web page replaces the paired PC after one tap, without saying that a PC is already paired | #988 |
| T-concurrency-X-01 | low | `crates/daemon/src/dispatcher.rs:1828` | Lost mode armed while an unlock decision is in flight does not stop it (key PIN relay, face Auth, tap unlock), and the lock on arming fires only once | #975 |
| T-concurrency-X-02 | low | `crates/remote/src/server.rs:2718` | Remote lost-mode arming is abandoned when the passkey counter cannot be persisted (store lock busy for 500 ms, or a write error) | #976 |
| T-concurrency-X-05 | low | `crates/daemon/src/dead_man.rs:276` | Dead-man stamp writer shares one temp file name between concurrent writers and runs outside the mutex | #976 |
| T-degraded-X-05 | low | `crates/camera-v4l/src/v4l_impl.rs:649` | The camera supervisor retries a missing or busy camera every 5 s for ever and writes a warning each time, even when nothing asks for the camera | #976 |
| T-degraded-X-06 | low | `packaging/soos-daemon.service:28` | No systemd watchdog: a daemon that hangs is never restarted and nothing tells the owner | #976 |
| T-degraded-X-07 | low | `crates/daemon/src/dead_man.rs:267` | A dead-man stamp that cannot be written leaves the older stamp in place: after a daemon restart the rule can arm lost mode although the owner authenticated | #976 |
| T-tests-X-01 | low | `crates/pam/tests/daemon_peer_cred_tests.rs:97` | The three tests that prove a production pam_soos.so ignores the test hooks are compiled out of every CI and gate run, because every test command uses --all-features | #986 |
| T-tests-X-02 | low | `crates/pam/src/lib.rs:950` | The three tests cited for 'catch_unwind wraps all FFI entry points and argument parsing' never make production code panic, and no test covers a panic in the pam_sm_setcred pathway | #986 |
| T-tests-X-03 | low | `crates/daemon/tests/it/logging_audit_test.rs:65` | The log audit behind 'zero sensitive information in logs' reads only the first line of each log macro, so it sees nothing of 185 of the 304 daemon log statements, and it does not scan the crates split out of the daemon | #987 |
| alarm-lights-X-01 | low | `crates/lights/src/lifecycle.rs:794` | A device missing from the OpenRGB list during one restore pass is dropped from the restore record for good | #991 |
| alarm-lights-X-02 | low | `crates/lights/src/lifecycle.rs:278` | The device-list-changed guard of the base-off is lost when the listing reconnects, and SETCUSTOMMODE has no such guard | #991 |
| alarm-lights-X-03 | low | `crates/lights/src/lifecycle.rs:1971` | An OpenRGB server that is not ready when the alarm starts keeps the lights off for the whole alarm | #991 |
| alarm-lights-X-04 | low | `crates/lights/src/lifecycle.rs:1130` | The base copy replay drops an entry while the runtime restore of the same device is still failing | #991 |
| alarm-ring-intruder-X-02 | low | `crates/ring/src/pipewire.rs:85` | A default output whose name fails SinkId validation makes every ring start fail instead of falling back to the internal speaker | #991 |
| alarm-ring-intruder-X-04 | low | `crates/ring/src/supervisor.rs:691` | A ring start is reported as successful as soon as the player process is spawned, so a player that dies at once still gives 'ringing' and an alarm notice that says the PC rang | #991 |
| alarm-ring-intruder-X-05 | low | `crates/remote/src/main.rs:888` | The restore record lives in $XDG_RUNTIME_DIR, which does not survive a power cut or a reboot, although the documentation says the record is replayed after a power cut | #990 |
| alarm-ring-intruder-X-06 | low | `crates/ring/src/supervisor.rs:761` | adopt_leftover_file ignores every error of resolve, so a start can overwrite the only copy of the previous level with the loud state | #991 |
| alarm-ring-intruder-X-07 | low | `crates/remote/src/main.rs:895` | The start-up recovery keeps running after its 3 s timeout, next to the supervisor, and can then write the old level in the middle of a ring and delete the record of that ring | #991 |
| alarm-ring-intruder-X-08 | low | `crates/ring/src/pipewire.rs:407` | A record written by the Pulse family can be replayed through the PipeWire adapter, which then passes raw Pulse volumes (65536 = 100 %) to wpctl as thousandths | #991 |
| alarm-ring-intruder-X-09 | low | `crates/intruder/src/machine.rs:302` | The machine ignores RingEnded while Triggered, so the engine's ring-end detection cannot bring a Triggered machine back and the alarm stays Busy until an unlock or a disarm | #992 |
| alarm-ring-intruder-X-10 | low | `crates/ring/src/supervisor.rs:142` | The ring deadline is counted on a clock that stops during suspend, so a ring interrupted by suspend resumes at the forced volume when the PC wakes | #992 |
| alarm-ring-intruder-X-11 | low | `crates/intruder/src/state_file.rs:283` | write_state and write_threshold return an error after the new file is already in place when the directory fsync fails, and the callers then report that nothing changed | #992 |
| alarm-ring-intruder-X-12 | low | `crates/ring/src/supervisor.rs:990` | A ring supervisor whose thread is gone is never replaced, and the intruder status keeps saying the alarm is watching | #992 |
| daemon-auth-2-X-06 | low | `crates/daemon/src/dispatcher.rs:3123` | Blocking file and procfs I/O runs on the async workers of the dispatcher | #976 |
| gui-render-X-01 | low | `crates/gui/src/app.rs:1646` | Live match test shows "VERDICT: PAM_SUCCESS (UNLOCKED)" for a frame the liveness check rejects | #977 |
| gui-render-X-04 | low | `crates/gui/src/main.rs:106` | The GUI analyses frames with built-in default thresholds, not those of daemon.toml, while a comment says the preview shows exactly what the daemon decides | #977 |
| gui-render-X-05 | low | `crates/gui/src/app.rs:1604` | In Polkit mode the Live 1-to-1 Match Test lists profiles but selecting one silently does nothing | #977 |
| gui-render-X-06 | low | `crates/gui/src/app.rs:1704` | Enrollment feedback is never cleared: stale guidance after Cancel and a stale error at the start of the next session | #977 |
| gui-render-X-08 | low | `crates/gui/src/app.rs:616` | The intruder alarm and lock-eyes rows show the state of the last feature refresh, with no periodic re-read | #978 |
| gui-render-X-10 | low | `crates/gui/src/app.rs:2416` | A pending delete confirmation survives an emptied profile list and can reappear later | #978 |
| lock-eyes-qml-X-01 | low | `packaging/quickshell/SoosLockEyes/core/stage.mjs:485` | Giant wall deep sleep is a stuck state: the pointer never wakes it and an alarm is not shown, although the code says the pointer wakes it | #978 |
| lock-eyes-qml-X-02 | low | `packaging/quickshell/SoosLockEyes/core/index.mjs:133` | Band simulated time runs at half speed whenever the frame interval is 100 ms (asleep, degraded, giant doze): 50 ms step clamp without sub-steps | #978 |
| sonar-X-02 | low | `crates/sonar-helper/src/error.rs:196` | A microphone muted for about half a minute ends the monitor with exit code 2, which the unit never restarts, although the documentation says the unit restarts it | #992 |
| sonar-X-03 | low | `crates/sonar-helper/src/flow.rs:148` | Nothing prevents `--calibrate` from running while the monitor unit is playing pings, and the documented recalibration procedure does exactly that | #992 |
| sonar-X-04 | low | `crates/sonar-helper/src/main.rs:76` | The helper never learns that the daemon ignores its reports: tones and the open microphone go on after `soos-admin sonar off`, and the refused reports fill the daemon's shared rejection log | #992 |
| sonar-X-06 | low | `crates/sonar-helper/src/link.rs:33` | The helper sends to a fixed socket path while the daemon lets the administrator change it | #992 |
| sonar-X-07 | low | `crates/sonar-helper/src/store.rs:200` | FileStore::save reports a failure after the new baseline has already replaced the old one | #992 |
| stores-2-X-03 | low | `crates/evidence-store/src/store.rs:664` | Keep-most-recent eviction lets the photographed person, or any local user, push earlier snapshots of an account out of the store with eight more failed passwords | #993 |
| stores-2-X-04 | low | `crates/evidence-store/src/store.rs:760` | A new evidence snapshot is not made durable: the partition directory is never fsynced after the rename | #994 |
| stores-2-X-07 | low | `crates/daemon/src/pipeline.rs:796` | On a host with a sealed master key, a key created later is written in plain form without notice (evidence.key when evidence is turned on afterwards) | #993 |
| stores-2-X-08 | low | `crates/biometric-store/src/sealing.rs:39` | TPM2 sealing cannot work on NixOS, and the NixOS unit is not identical to the packaged unit as its comment says | #984 |
| stores-2-X-09 | low | `crates/evidence-store/src/frame.rs:289` | Decrypted evidence frames are copied through growing buffers that are freed without being wiped on every read, migration and rekey | #993 |

### 3.3 Informational (81)

| Finding | Severity | Location | Title | Issue |
|---|---|---|---|---|
| F-006 | info | `crates/daemon/src/main.rs:356` | If the key unlock cannot be built in a key-requiring mode, the daemon only logs an error and authenticates with the face alone | #972 |
| F-090 | info | `crates/daemon/src/check_config.rs:63` | --check-config prints only the number of configuration warnings, while Docs/DAEMON.md says it reports each unknown key by its path | #972 |
| F-184 | info | `crates/admin-cli/src/test_pam.rs:270` | test-pam prints PAM_SUCCESS and exits 0 in cases where pam_soos.so returns PAM_IGNORE before it contacts the daemon (disable flags, remote PAM_RHOST) | #963 |
| F-185 | info | `crates/admin-cli/tests/it/add_user_tests.rs:30` | test_add_user_to_soos_group exercises a runner seam that the production path never calls, with a bare program name the production path never uses | #985 |
| F-186 | info | `crates/admin-cli/src/main.rs:398` | `camera ir-emitter configure --dry-run --test-on-device` writes the control on the device and then prints 'Dry run: nothing was written' | #963 |
| F-187 | info | `crates/admin-cli/src/main.rs:918` | `soos-admin presence enable` and `face enable` print 'turned on' after removing one flag although another switch can still keep the feature off | #966 |
| F-188 | info | `android/app/src/main/AndroidManifest.xml:11` | Nothing checks the components of the merged manifest of the built APK, so the statement that only two activities are exported rests on the source manifest alone | #985 |
| F-189 | info | `crates/camera-v4l/src/strobe.rs:247` | The strobe classifier has no production consumer, and its NativeAlternating rule uses the publication sequence, not the hardware frame parity | #967 |
| F-190 | info | `crates/camera-v4l/src/v4l_impl.rs:637` | Stale lifecycle reporting: the status cell keeps an old error after a successful reopen and health keeps its last value after a clean stop | #969 |
| F-191 | info | `crates/camera-v4l/tests/hotunplug_tests.rs:17` | Many lifecycle integration tests exercise only the mock manager; the real supervisor paths behind F-010 and F-068 to F-071 have no test | #985 |
| F-192 | info | `scripts/candid_review.sh:203` | The business crate list of candid layer 1 has 15 crates while the invariant it says it must match has 46 | #983 |
| F-193 | info | `scripts/lock_eyes_qml_check.sh:22` | The QML probes of the lock-screen components exit 0 when quickshell or the Qt tools are missing, and no CI job installs them, so they never run in CI | #985 |
| F-194 | info | `crates/companion-http/src/http.rs:173` | The head parser of routes without a body accepts a signed Content-Length ("+0"), unlike the body-route parser of the same file | #989 |
| F-196 | info | `crates/daemon/src/mlock.rs:195` | LockedBuffer (not used in production) would take the mlockall protection away from the pages it touches when dropped, and locks the wrong address for inline arrays | #972 |
| F-197 | info | `crates/daemon/tests/hardening_tests.rs:41` | Four tests of crates/daemon/tests/hardening_tests.rs cannot fail or do not test what their name says | #985 |
| F-198 | info | `crates/protocol/fuzz/fuzz_targets/decode_preview.rs:11` | The nightly fuzz job starts from an empty corpus with libFuzzer's default 4096-byte input limit, so the decode_preview target can never reach the 2 MiB bound it asserts | #985 |
| F-199 | info | `crates/protocol/fuzz/Cargo.lock:131` | The lock file of the fuzz workspace is outside every dependency gate and already differs from the shipped versions | #970 |
| F-200 | info | `crates/protocol/fuzz/Cargo.toml:21` | The security key PIN relay decoders have no fuzz target although two of them parse rogue-client bytes in the root daemon and one parses daemon bytes inside pam_soos.so | #985 |
| F-201 | info | `crates/protocol/fuzz/README.md:12` | The fuzz README describes decode_lock_state with three states and without the LockStateFace half the target now checks | #983 |
| F-202 | info | `crates/enrollment-cli/src/keys.rs:115` | `keys seal` and `keys unseal` report only an error when the second key fails, although the first key already changed form | #966 |
| F-203 | info | `crates/enrollment-cli/src/service.rs:655` | `migrate` takes neither the key lock nor the unfinished-rotation guard that every other store command takes | #963 |
| F-204 | info | `crates/enrollment-cli/src/service.rs:1162` | `enroll` stores `--model-id` and `--model-version` without the validation `import` applies, and `verify` prints a stored model id unsanitized | #966 |
| F-205 | info | `crates/enrollment-cli/src/service.rs:1147` | The enrollment summary prints the colour PAD threshold even when the selected frame was judged with the stricter IR threshold | #963 |
| F-206 | info | `crates/gui/src/store_mode.rs:173` | A store opened with a custom `--key-file` or `--biometrics-dir` is treated as the system store, and the overlap guard of `--dev-store` compares with those paths, not with the real system paths | #977 |
| F-207 | info | `crates/gui/src/worker.rs:335` | State fields that are never used: a plain `Vec<f32>` slot for the fused embedding, and per-model latencies that are invented fractions of the total | #983 |
| F-208 | info | `crates/gui/src/daemon_control.rs:48` | The daemon state probe runs `systemctl show` with no deadline and bounds its output only after reading all of it | #977 |
| F-209 | info | `Docs/HWKEY_CRATE.md:12` | Docs/HWKEY_CRATE.md still says the daemon is not wired, and the documented arming by an unlock proof does not exist in production | #983 |
| F-210 | info | `crates/hwkey/tests/it/store_tests.rs:157` | The property test of the store decoders can never reach the record or pad decoders | #986 |
| F-211 | info | `crates/ctap-pin/tests/it.rs:36` | The PIN protocol tests check the crate only against itself, with no CTAP2 known-answer vector | #986 |
| F-212 | info | `crates/inference-ort/src/lib.rs:15` | Source comments and the model manifests still say the eye-state model is not wired into the daemon, but the daemon loads it | #967 |
| F-213 | info | `Docs/INFERENCE_ORT_CRATE.md:100` | Docs/INFERENCE_ORT_CRATE.md describes types that no longer exist and makes three statements the code contradicts | #967 |
| F-214 | info | `crates/inference-ort/tests/zeroize_tests.rs:33` | The zeroization tests wipe the buffers themselves and then assert zeros, so they cannot fail if production code stops wiping | #986 |
| F-215 | info | `crates/inference-ort/src/manifest.rs:373` | Public legacy API that no production code calls, part of it weaker than the attested path | #967 |
| F-216 | info | `crates/remote/src/lost_mode.rs:6` | Module documentation of three zone files still describes the behaviour from before GitHub #908 (a reboot clears lost mode, runtime latch, sign near the bottom) | #984 |
| F-217 | info | `crates/pam/src/lib.rs:950` | Tests of the zone that cannot fail or do not test what their name says, and no test runs pam_sm_setcred under a real PAM host | #986 |
| F-218 | info | `Docs/DAEMON.md:852` | The Known-limits paragraph of the presence section in Docs/DAEMON.md contradicts the code in three places | #972 |
| F-219 | info | `Docs/PRESENCE_CORE_CRATE.md:37` | Docs/PRESENCE_CORE_CRATE.md does not list the absence_lock module nor two of the crate's test files | #972 |
| F-220 | info | `crates/daemon/tests/it/proximity_tests.rs:319` | The monitor tests model adapter failures the production backend cannot report, and no test covers an unchanged reading, a power-off after start, or suspend | #986 |
| F-221 | info | `crates/push-sender/src/lib.rs:285` | SendPolicy's https_only, max_redirects and use_env_proxy are never read, and the test of these switches only compares the struct | #986 |
| F-222 | info | `crates/remote/src/camera.rs:617` | The view loops poll the client read arm before the deadline arms of a biased select | #989 |
| F-223 | info | `crates/remote/src/server.rs:10` | The dispatch and route documentation in the code is stale: the dispatch order omits two refusal steps and the route comments still describe two POST routes and four body routes | #984 |
| F-224 | info | `crates/setup-tui/src/steps.rs:78` | The soos-setup wizard and its Docs page say the companion step prints the passkey enrollment code and that the Tailscale sign-in appears in the terminal; under the wizard neither can happen | #984 |
| F-225 | info | `scripts/setup.sh:1424` | Comments in setup.sh still say setup never runs a Tailscale command and never edits the PAM stack | #984 |
| F-226 | info | `scripts/setup.sh:2936` | TSD_TAGGED is set and never read | #984 |
| F-227 | info | `crates/evidence-store/src/store.rs:1259` | Temporary files of the eviction index (.tmp.daily_ring.<uid>.<pid>.<hex>) are not recognised by the start-up sweep | #994 |
| F-228 | info | `crates/biometric-store/tests/zeroize_tests.rs:17` | The tests named after zeroization only check Debug redaction; nothing in the zone tests that a key or an embedding is wiped | #986 |
| F-229 | info | `crates/vision/src/matcher.rs:57` | cosine_similarity returns Ok(NaN) for a non-finite embedding although its contract and the documentation promise a value clamped to [-1, 1] | #969 |
| F-230 | info | `crates/vision/tests/zeroize_tests.rs:34` | The three zeroization tests cannot fail on the property they name: they iterate over vectors that zeroize() has just emptied, and never observe a drop | #987 |
| F-231 | info | `crates/vision/tests/pad_tests.rs:235` | test_pad_latency_budget_compliance checks the 35 ms PAD budget of the architecture against a mock detector | #987 |
| F-232 | info | `crates/vision/src/ir_active.rs:776` | A large part of the public API of the zone has no production caller (811-line active-IR module, Frame staleness helpers, verify/match_embeddings, crop_and_resize, letterbox, face geometry) | #967 |
| F-233 | info | `tests/browser/specs/signin.spec.mjs:23` | The browser bench never drives an action: no test covers lock, unlock, ring, intruder alarm, locate, camera stream, push enable or any 403 login_required answer | #987 |
| T-chains-local-X-05 | info | `crates/daemon/src/hwkey_unlock.rs:331` | In key_and_face, the rule 'a face Allow never leaves without the key' depends on the daemon decoding its own answer: a decode failure reads as 'the face did not run' and the face answer is forwarded unchanged | #975 |
| T-degraded-X-08 | info | `crates/pam/src/lib.rs:420` | The PAM budget starts before pam_get_user: a user-name prompt inside pam_soos.so spends it and the face is never tried | #976 |
| T-docs-X-01 | info | `crates/daemon/src/dispatcher.rs:2348` | Every face refusal after the camera wake, an unavailable camera included, is answered only at the request deadline; the 150 ms latency budget and the 'seamless password fallback' promise ignore it | #983 |
| T-docs-X-02 | info | `AI/ARCHITECTURE.md:233` | The master architecture and the README still describe an always-streaming, warmed-up camera; the code releases the device after 10 s and evaluates the first frame after each wake | #983 |
| T-docs-X-04 | info | `crates/enrollment-cli/src/service.rs:2498` | 'soos-enroll opens the camera only while the daemon is stopped' is not enforced: it depends on the daemon happening to stream | #983 |
| T-docs-X-05 | info | `Docs/SECURITY_AND_QUALITY_GUIDELINES.md:132` | The documented licence policy lists four licences; deny.toml allows thirteen | #983 |
| T-docs-X-06 | info | `AI/ARCHITECTURE.md:49` | Invariant 4 calls an Allow 'cryptographically bound' to nonce, UID, service and deadline; the response carries no MAC and is bound only by echoing the request nonce on a peer-checked socket | #983 |
| T-tests-X-04 | info | `crates/policy/src/decision.rs:108` | The policy crate's authorization decision (AuthorizationEngine::evaluate, evaluate_decision, AuthContext) is never called in production, yet its tests are the matrix evidence for the Allow decision | #987 |
| T-tests-X-07 | info | `crates/ctap-pin/tests/it.rs:36` | The CTAP2 PIN/UV protocol code that runs inside pam_soos.so is tested only against itself: the 'key side' of every test is built from the same functions, and the hand-written AES-256-CBC has no known-answer vector | #987 |
| T-tests-X-08 | info | `tests/invariants/src/lib.rs:911` | The invariant named 'request and response have no sensitive fields' looks at two structs of one file, so it is blind to the PIN hash relay and the other messages of the socket, while the matrix cites it for 'neither reads nor transmits passwords' | #987 |
| T-tests-X-09 | info | `tests/invariants/src/lib.rs:1278` | The PA12 invariant test_pam_crate_has_syslog_panic_logging_without_secrets checks two strings and nothing about secrets, while log_panic writes the panic payload to syslog unchanged | #987 |
| T-tests-X-10 | info | `crates/daemon/tests/it/systemd_test.rs:66` | Several security invariants are substring searches over raw text, satisfied by a comment or by a longer value: the daemon unit sandbox test, the forbid(unsafe_code) list and the PAM Tokio check | #987 |
| alarm-lights-X-05 | info | `crates/lights/tests/common/fake_server.rs:258` | No test sends a device list update to an activation or to a driver | #985 |
| alarm-lights-X-06 | info | `crates/lights/src/lifecycle.rs:1310` | Residual risk R-4 is larger than written: a foreign listener on the port also blocks the restore, not only the flash | #990 |
| alarm-ring-intruder-X-13 | info | `crates/ring/src/supervisor.rs:276` | RingControl::since_last_end and soos_intruder::stamp are public but no production code calls them any more | #990 |
| alarm-ring-intruder-X-14 | info | `crates/ring/src/system.rs:42` | SystemSink (family selection, preferred backend, re-selection) and SystemRunner::class_of have no test, and the leftover-backend regression test uses a record the Pulse adapter never writes | #985 |
| daemon-auth-2-X-07 | info | `crates/daemon/src/dispatcher.rs:2011` | Step 8 of handle_request is not guarded by the request kind (latent) | #976 |
| daemon-auth-2-X-08 | info | `crates/daemon/src/consensus.rs:226` | is_frame_fresh accepts a frame without a timestamp or stamped in the future | #976 |
| gui-render-X-07 | info | `crates/gui/src/app.rs:1232` | Results and errors of the intruder alarm and lock-eyes switches go to a message that only the first-run tour displays | #978 |
| gui-render-X-09 | info | `crates/gui/src/widgets.rs:1098` | Every toggle switch is announced to assistive technology as "soos-daemon" | #978 |
| gui-render-X-11 | info | `crates/gui/src/app.rs:1163` | The remote camera view notice fades in from invisible, although the code comment, the ADR and the documentation say it is never faded | #983 |
| gui-render-X-12 | info | `crates/gui/src/reveal.rs:768` | The start-up reveal covers every banner and security state for several seconds, while UI_MOTION.md says it never hides one | #983 |
| ipc-core-2-X-07 | info | `crates/protocol/src/types.rs:588` | The comment of LOST_MODE_SIGN_MARKER says a Response and a LostModeSignResponse never decode as each other, but a Response can decode as a LostModeSignResponse | #972 |
| lock-eyes-qml-X-03 | info | `packaging/quickshell/SoosLockEyes/LockEyesFeed.qml:17` | The eyes feed runs soos-lockstatus by bare name (PATH) with the locker's whole environment, while the header says 'no environment' and the GNOME and Plasma integrations refuse PATH | #983 |
| lock-eyes-qml-X-04 | info | `packaging/quickshell/SoosLockEyes/LockEyesFeed.qml:56` | The helper back-off is reset by the first valid line, so a helper that dies after one line respawns every second and the eyes module is rebuilt each time | #978 |
| pam-2-X-08 | info | `crates/pam/src/lib.rs:143` | The security key PIN prompt is the only conversation call that ignores PAM_SILENT | #984 |
| remote-server-2-X-04 | info | `AI/ARCHITECTURE.md:456` | AI/ARCHITECTURE.md section 13 and the companion-http module doc describe an older companion (four body routes, soos-protocol as only soos dependency and only for the camera, RemoteUnlockPermit as the unlock question) | #984 |
| sonar-X-08 | info | `crates/sonar-helper/tests/it/tools_tests.rs:185` | The test named for killing and reaping both stream children on drop passes even if drop kills nothing | #986 |
| sonar-X-09 | info | `crates/sonar/src/hint.rs:29` | `hint_for` and `SonarHint`, documented as the only mapping a consumer may use, are not used by the daemon; `change_permille` has no production caller | #990 |
| sonar-X-10 | info | `Docs/NIXOS.md:457` | Stale statements about the helper: the NixOS page says the monitor calibrates at start, the unit says the helper writes no file | #990 |

## 4. Plausible findings (35)

The code reading supports these, but a fact outside the code is missing. They have no issue. File one once the open point is settled.

### F-003: An unchanged BlueZ RSSI property is counted as a new sample every second, so a phone that vanishes is never timed out to Away and one strong reading holds Near

- **Severity**: medium
- **Location**: `crates/daemon/src/proximity/monitor.rs:110`, `crates/daemon/src/proximity/bluez.rs:369`, `crates/proximity/src/machine.rs:118`, `crates/bluez-pairing/src/zbus_client.rs:664`, `Docs/PROXIMITY_CRATE.md:205`
- **Scenario**: Outcome by the last stored value when the phone stops being heard: at or above near_dbm (-65) the state stays Near for ever; inside the hysteresis band the state keeps whatever it was (Near stays Near, machine.rs:125-129); at or below away_dbm (-80) it becomes Away after the dwell. An ordinary slow walk-away usually ends with weak readings and gives Away; the failing cases are the ones where the last reading is strong: phone switched off or out of battery, Bluetooth or the app stopped on the phone, a fast exit, and a PC suspended next to the phone and resumed elsewhere (the daemon's clock for the machine is a tokio Instant, runner.rs:118, which does not advance in suspend, so no time passes for the timeout either).
- **Impact**: With gate = face_and_presence, face and presence unlock keep working without the phone, so the documented protection ('a thief with the PC but not the phone cannot use face or presence unlock', Docs/PROXIMITY_CRATE.md:205) does not hold in these cases. The walk-away lock never fires. The status keeps showing near. The tap context stays Near (the tap still needs the phone's signature, so this alone does not unlock). The result is never worse than the product without the gate, but the owner believes the gate is closed. Second effect in the other direction: one reading stands for many samples, so the median window (5) and the dwell times (2 s, 10 s) filter nothing; a single weak reading that is read ten times can give Away and lock the session. The calibration of `soos-admin proximity pair` has the same pattern (zbus_client.rs:664 pushes one sample per 250 ms read), so its minimum of 5 samples can be one advertisement and the desk median can be one reading.
- **Proposed fix**: Count a reading as a sample only when BlueZ reports it. Subscribe to PropertiesChanged of the device object (with DuplicateData = true BlueZ emits it for every advertisement it processes, as far as I know) and feed the machine from the signals; no signal is silence, so the 15 s timeout works again. If polling is kept, treat a value that BlueZ has not re-announced as no sample, or stop and restart discovery on a period (stopping discovery clears the property). Do the same in the calibration sampler. Add a hardware check to tests/physical: phone Bluetooth off while the status is near must give away within about 15 s.
- **Open point**: Whether BlueZ keeps the RSSI property of a bonded device while discovery stays active and the device is no longer heard. From knowledge of BlueZ (the property is invalidated when the discovery session ends, not when a device goes silent) I expect yes, but it cannot be settled here. Test: status near, switch Bluetooth off on the phone, watch 'soos-admin proximity status' for 60 s; staying near confirms the finding (then medium to high depending on how much the owner relies on the gate), going away within about 15 s leaves only the 'one reading counted many times' part (low). Also test suspend next to the phone and resume away from it.

### F-024: Fedora activation forces the authselect selection and silently discards local changes to the PAM stack; the failure path does not restore them

- **Severity**: medium
- **Location**: `scripts/pam_activate.sh:519`, `scripts/pam_activate.sh:440`, `scripts/pam_activate.sh:317`, `Docs/DISTRIBUTION_DEPLOYMENT.md:670`
- **Scenario**: Affected hosts: the selected profile is `local` (the default of current Fedora; a host on sssd, winbind or nis is skipped at line 321) and a file that authselect generates was edited by hand. Success path: when the edit did not change the arguments of pam_unix.so, setup prints `done` and the hand-made rules (for example a required second factor or a pam_access restriction) are gone from the stack. Failure path: when the edit did change those arguments (for example nullok removed by hand instead of the without-nullok feature), the post-check at 531 fails, the restore reselects the stock `local` profile, the hand edits are lost all the same, soos is not activated, and the message at 463 says the content was restored. From knowledge of authselect only, not checked here: `--force` regenerates every file of the profile, so a hand-edited /etc/nsswitch.conf (also generated by the `local` profile) would be reset as well, and neither the post-check nor the restore looks at it.
- **Impact**: A hand-made hardening of the login stack can disappear during setup, on the default path, with a success message. The Debian branch of the same script deliberately skips a locally modified stack, and the project's own text says --force is only for a host that authselect does not manage yet (Docs/DISTRIBUTION_DEPLOYMENT.md:670; the install.sh hint prints the command without --force and with `authselect check`).
- **Proposed fix**: Run `authselect check` in the read-only phase and end as a skip (exit 3) when it reports changes, as the Debian branch does; then select without --force. On failure, restore the saved bytes of the private copy, or say plainly that the stock profile was reselected.
- **Open point**: The two authselect facts. Test in a Fedora 40 or later image: select `local`, append one auth line to /etc/authselect/system-auth, check that `authselect check` reports the change and that `authselect current --raw` still prints `local`, run scripts/pam_activate.sh --family fedora --sysconfdir /etc --localstatedir /var, and check that the verdict is `done` and the appended line is gone. If `authselect current --raw` fails on an edited stack, the script skips at line 318 and the finding falls.

### alarm-ring-intruder-X-03: The PipeWire player is started with pw-cat --raw without checking that the installed pw-cat knows the option, and there is no fallback to pacat

- **Severity**: medium
- **Location**: `crates/ring/src/pipewire.rs:245`, `crates/ring/src/system.rs:36`, `crates/ring/src/tools.rs:369`
- **Scenario**: playback_args() always passes --playback --raw ... --target <name> - (lines 242-265). SystemSink::available() (system.rs:34-39) picks the PipeWire family as soon as wpctl and pw-cat exist as root-owned files; nothing checks the pw-cat version or its options. As far as I remember, the raw (headerless) mode of pw-cat arrived with PipeWire 1.2; the spec records a verification only on PipeWire 1.6.6 (AI/architect_spec_remote_ring.md lines 56-57 and risk R1), while the project's own distribution matrix targets ubuntu:24.04 and fedora:40, which ship PipeWire 1.0.x. On a pw-cat without --raw the child prints a usage error and exits at once: the start still answers 'ringing' (see alarm-ring-intruder-X-04), the tick restarts the player three times and the ring ends as PlaybackFailed after about four seconds, with the volume forced to the requested level and restored, and no sound. pacat, which would work against pipewire-pulse, is never tried because the family is chosen from the presence of the tools only.
- **Impact**: If the assumption holds, the find-my-PC ring and the intruder siren are silent on Ubuntu 24.04 LTS, Fedora 40 and every distribution with PipeWire older than 1.2, while the phone is told the PC is ringing.
- **Proposed fix**: Probe the player once (pw-cat --help or --version, bounded like every tool) and choose the Pulse family, or a WAV/AU header on stdin without --raw, when raw mode is missing; state the minimum PipeWire version in Docs/REMOTE_COMPANION.md and test it in tests/distro.
- **Open point**: Run `pw-cat --help` (look for --raw) in the ubuntu:24.04, debian:12, fedora:40 and RHEL 9 images of tests/distro. If those versions accept --raw the finding is void. The same question decides the sonar helper, whose two streams also use `pw-cat --raw` with no other path (crates/sonar-helper/src/audio.rs:140-159).

### F-040: A colour webcam whose low-light output is desaturated is treated as an IR sensor, so a dim capture of the owner becomes a counted presentation attack (spoof veto, evidence snapshot, escalating face back-off)

- **Severity**: low
- **Location**: `crates/vision/src/ir_liveness.rs:158`, `crates/vision/src/ir_liveness.rs:73`, `crates/vision/src/pipeline.rs:713`, `crates/daemon/src/consensus.rs:668`, `crates/daemon/src/dispatcher.rs:2535`
- **Scenario**: The auditor's arithmetic on the crop is right (a face on one seventh of the 2.7x crop with a black background gives a mean luma under 20 even for a face luma near 100), so IF a colour camera delivers fully achromatic frames in the dark, Underexposed is the likely result. What is unproven is the 'if'.
- **Impact**: If the camera behaves this way, the legitimate owner in a dim room gets 'presentation attack' vetoes instead of 'no usable face': face authentication is pushed into longer and longer back-off, evidence snapshots of the owner are stored as intrusions, and face unlock stays harder (0.95) even when the gate passes. Password login is unaffected. The accepted risk written in the document (saturation at 0 gives the stricter policy) is smaller than what the code does (a spoof verdict with side effects, triggered by ordinary low-light behaviour).
- **Proposed fix**: Keep the stricter threshold for achromatic content, but do not turn an IR-gate exposure failure into a spoof when the frame is Monochrome only because of its content: for a frame whose sensor stamp is Rgb or Unknown, map Underexposed (and probably LowContrast) to an unusable capture (a distinct error or a flag on IrLivenessGateFailed) so that the daemon records no veto and no evidence. Alternatively decide the content rule once per stream instead of per frame.
- **Open point**: Record low-light YUYV and MJPEG sequences from several colour webcams (screen as the only light) and count the frames for which rgb_is_achromatic is true and the frames that end in IrLivenessGateFailed. Without that the finding is a doubt, not a defect.

### F-045: Every page load runs resume() twice (script end and pageshow), doubling the start-up burst and opening the event stream twice, which can exceed the Funnel cap of 8 requests in flight

- **Severity**: low
- **Location**: `crates/remote/assets/app.js:3823`, `crates/remote/assets/app.js:3826`, `crates/remote/src/lib.rs:218`, `crates/remote/src/lib.rs:230`, `crates/remote/src/server.rs:2002`
- **Scenario**: Certain: two resume() per load, doubled start-up requests, one event stream opened and closed. Possible, not shown: over Funnel with a signed-in session the two bursts overlap at the server, some requests are answered 503 busy (or the second stream 503 too_many_streams when another device holds a stream), and the corresponding card is hidden or the page polls until the next resume.
- **Impact**: Over Funnel, cards can be missing at random after a load and the live stream can fall back to polling; on every path the PC serves each start-up request twice and the second subscribe POST can meet the push route gate (429, ignored).
- **Proposed fix**: Call resume() once at start: keep the pageshow listener only for a restored page (event.persisted === true), or drop a resume() while another one is in flight. Do not hide a card on a 503 busy answer; retry once instead.
- **Open point**: Whether the two bursts overlap at the server. To settle: load the signed-in page over a Funnel-class connection (HTTP/2) with debug logging of soos-remote and count 'funnel capacity reached' and 'funnel stream limit reached' lines, once with one device and once with a second device holding a stream.

### F-051: network-lock install and status reject a rules directory owned by polkitd, the default of polkit before 121 (RHEL 9 and clones), so the Wi-Fi lock cannot be installed there

- **Severity**: low
- **Location**: `crates/admin-cli/src/network_lock.rs:665`, `crates/admin-cli/src/network_lock.rs:473`, `crates/admin-cli/src/network_lock.rs:750`, `crates/admin-cli/src/network_lock.rs:488`
- **Scenario**: walk_dirs requires every component of etc/polkit-1/rules.d to be owned by the required uid (0 in production) and not writable by group or others (is_secure, line 473; check at line 665). polkit releases before 121 install /etc/polkit-1/rules.d with mode 0700, owner polkitd, group root; that is what RHEL 9, AlmaLinux 9 and Rocky 9 (polkit 0.117) ship, and Docs/DISTRIBUTION_DEPLOYMENT.md line 7 lists RHEL 9 as a target. There 'sudo soos-admin network-lock install' (and the GUI switch, which runs the same command through pkexec) fails with '/etc/polkit-1/rules.d must be owned by uid 0 and not writable by group or others', uninstall refuses the same way, and 'network-lock status' reports insecure_permissions on an untouched system.
- **Impact**: The opt-in Wi-Fi lock is unusable on a listed distribution family, and the status command calls the distribution default insecure. It fails closed: nothing is written.
- **Proposed fix**: Accept, for the last component only, the owner polkitd (uid resolved from the passwd database) when the mode is 0700, or state in Docs/NETWORK_LOCK.md that RHEL 9 is not supported by network-lock; add a container test on a RHEL 9 clone.
- **Open point**: Owner and mode of /etc/polkit-1/rules.d on RHEL 9 and its clones: check with `stat -c '%U:%G %a' /etc/polkit-1/rules.d` in a RHEL 9 clone container with polkit installed.

### F-066: The first Keystore key is created by an unsynchronized check-then-generate, so a stop and a new start during key generation can leave the service serving a public key that is not the stored one

- **Severity**: low
- **Location**: `android/app/src/main/java/org/soos/remote/ProximityService.kt:429`, `android/app/src/main/java/org/soos/remote/ProximityService.kt:130`, `android/app/src/main/java/org/soos/remote/ProximityService.kt:87`, `android/app/src/main/java/org/soos/remote/ProximityTapActivity.kt:153`
- **Scenario**: ProximityKey.publicPoint() tests `store.getCertificate(alias) == null`, generates, then reads the certificate (ProximityService.kt:429-438), with no lock. Each service instance has its own single-thread executor (line 74). First use of the token: the owner taps the switch; instance 1 starts generating (a StrongBox key can take seconds, the screen shows "Starting..." and the button reads "Stop using this phone"). The owner taps Stop, then Start again. Instance 1 is destroyed: keys.shutdownNow() (line 87) only interrupts its thread, the Keystore call in progress still completes and stores key K1. Instance 2 runs publicPoint() on its own thread while K1 is not stored yet: it sees no certificate, generates K2 under the same alias and reads K2 back. If K1 is stored after that read, the alias finally holds K1 while the running service serves K2 from `point` over GATT (line 152, 322). A pairing made in that run records K2. Every later tap signs with K1, and TapKey.publicPoint() (ProximityTapActivity.kt:153) puts K1 in the answer.
- **Impact**: After such a pairing the PC refuses every tap as unpaired_key, a refusal that counts towards the lockout: five taps lock the tap path and the remote unlock for five minutes each time, until the owner pairs the phone again. The password is never affected.
- **Proposed fix**: Make the key work atomic for the process: mark ProximityKey.publicPoint() @Synchronized (or run it on one process-wide executor instead of one per service instance), so the second caller waits and then finds the certificate of the first.
- **Open point**: Whether Android Keystore lets two generations of one alias from one app overlap and complete out of order cannot be settled here. Test: an instrumented test with a slow fake generator, or stop/start during the first StrongBox key generation on a device, then compare the served point with the certificate of the alias.

### F-067: The scan preview assumes a portrait screen, but with targetSdk 36 the portrait lock of ScanActivity is ignored on large screens, where the preview is then turned and stretched

- **Severity**: low
- **Location**: `android/app/src/main/java/org/soos/remote/ScanActivity.kt:181`, `android/app/src/main/AndroidManifest.xml:88`, `android/app/build.gradle.kts:27`, `android/app/src/main/java/org/soos/remote/Pairing.kt:132`, `tests/invariants/src/android_pairing_scan_contract.rs:161`
- **Scenario**: ScanActivity is declared android:screenOrientation="portrait" (manifest line 88) and fit() scales the TextureView with ScanGeometry.crop(), whose rule is "the stretched portrait preview of a landscape buffer" (Pairing.kt:128-138); nothing reads the display rotation and no transform rotates the image. The app targets API 36 (build.gradle.kts:27). From Android 16, for apps that target API 36, the system ignores screenOrientation on displays whose smallest width is at least 600 dp (tablets, the inner screen of a foldable). There the scan screen follows the device into landscape; the camera buffer is still drawn as for the natural orientation, so the picture is rotated by 90 degrees and scaled with the portrait factors. The viewfinder overlay adapts (it is drawn from the view size), the picture under it does not.
- **Impact**: Cosmetic but confusing on the owner's own class of device (the first hardware run used a foldable): the preview is sideways and distorted in landscape on a large screen. Decoding is not affected, because the luma buffer is decoded whole and a QR code is read at any rotation.
- **Proposed fix**: Compute the preview transform from the display rotation and the sensor orientation (the usual camera2 TextureView transform: rotate by the display rotation, then centre-crop), and test crop() for the landscape case. The manifest lock can then stay as a preference for phones.
- **Open point**: Depends on the Android 16 behaviour for apps targeting API 36 on displays of 600 dp or more (orientation lock ignored); not run. Test: scan screen on an unfolded foldable or a tablet with Android 16, rotated to landscape.

### F-068: Re-resolution compares path strings: the same camera returned under its other name (by-id alias vs /dev/videoN) counts as a device change and suspends face authentication

- **Severity**: low
- **Location**: `crates/camera-v4l/src/v4l_impl.rs:676`, `crates/camera-v4l/src/resolver.rs:351`, `packaging/soos-daemon.service:4`
- **Scenario**: The resolver returns the by-id alias of the chosen node when one exists and the kernel path otherwise (resolver.rs:351, same rule at start-up). The unit is ordered after systemd-udevd.service only, not after the camera device or udev settle. Case A: the daemon starts before udev created the by-id link, so the accepted path is /dev/video0. Later one DeviceNotFound episode (USB re-enumeration at resume): after the backoff the resolver now returns /dev/v4l/by-id/...-video-index0 for the same node. Case B: the accepted path is the alias, and at the re-resolution the node is back but udev has not re-created the link yet, so the resolver returns /dev/videoN. In both cases new_path != active.device_path is true (v4l_impl.rs:676), record_identity_change() runs, the log says the camera was re-resolved after a device loss, and the daemon suspends face authentication and presence unlock for every account until the next password unlock or login.
- **Impact**: False positive of the camera identity pin: the owner loses face unlock until a password unlock although the camera did not change, and the journal reports a device change that did not happen. Fail closed, no weakening.
- **Proposed fix**: Before counting a change, compare the canonical device nodes (std::fs::canonicalize of both paths, or st_rdev) and treat an equal node as the same device: keep the pin and let the existing bus_info comparison at the next open decide. Alternatively make the resolver return one stable form for a node already in use.
- **Open point**: A fake-backend supervisor test whose resolver returns another name for the same node would show the counter rise; how often the udev window is hit on real boots and resumes needs a real machine.

### F-070: BGR3 and RGB4 are planned as Rgb24 but refused after S_FMT, so a node that offers them with top priority never streams

- **Severity**: low
- **Location**: `crates/camera-v4l/src/v4l_impl.rs:811`, `crates/camera-v4l/src/capture.rs:398`, `crates/camera-v4l/src/deep_grey.rs:106`, `crates/camera-v4l/src/v4l_impl.rs:715`
- **Scenario**: fourcc_to_pixel_format maps RGB3, RGB4 and BGR3 to PixelFormat::Rgb24 (v4l_impl.rs:811). delivered_formats (deep_grey.rs:106) uses it for enumeration and for the format plan, and FORMAT_PRIORITY puts Rgb24 first. A node that advertises BGR3 or RGB4 (not RGB3) next to YUYV is therefore planned as Rgb24; the supervisor requests RGB3, the driver substitutes its own format, and when that is BGR3 or RGB4 layout_pixel_format (capture.rs:398, documented as stricter) refuses it: CameraError::SetFormat. SetFormat does not warrant re-resolution, so the supervisor retries the same node with the same plan for ever, although YUYV on the same node (or another node) would work. A node that advertises only BGR3 or RGB4 is also kept as an auto-selection candidate and can be chosen at start-up.
- **Impact**: On such hardware (some capture devices and uncommon UVC cameras) the camera never becomes ready with the default auto_format: no face authentication, password fallback, a SetFormat error repeated every backoff period.
- **Proposed fix**: Make the planning map agree with the capture map: drop RGB4 and BGR3 from fourcc_to_pixel_format (or use layout_pixel_format for delivered_formats), so the planner picks YUYV/NV12/MJPEG on such nodes and nodes that only offer them are not enumerated.
- **Open point**: A fake-backend supervisor test whose apply_format returns BGR3 for an RGB3 request on a node listing [BGR3, YUYV] settles it; real hardware of this kind is uncommon for face cameras.

### F-078: A manual dispatch of the CI makes the lint job scan the whole history for secrets inside its 10 minute timeout, and every Docker job waits for lint

- **Severity**: low
- **Location**: `.github/workflows/ci.yml:157`, `.github/workflows/ci.yml:115`, `scripts/secret_scan.sh:66`
- **Scenario**: Not a failure today: a manual dispatch still fits in the lint timeout, with a margin that shrinks linearly with the history (about 0.3 s per commit in a local run). When the history has about doubled, or on a slow runner, every manual dispatch fails in lint with a timeout message and the main-only jobs cannot be run on demand.
- **Impact**: If the full scan gets close to 10 minutes, every manual dispatch fails in lint and the main-only jobs can no longer be run on demand, with a message about a timeout and not about a secret. A push to main with an unknown 'before' commit takes the same branch.
- **Proposed fix**: On workflow_dispatch scan the range merge-base(origin/main, sha)..sha as for pull requests, and keep the full history scan for a scheduled job with its own timeout.
- **Open point**: The duration on a GitHub-hosted runner: one timed workflow_dispatch run (or the duration of the secret-scan step of any past dispatch) settles it.

### F-079: The draft job creates the draft release without checking for an existing one, so a full re-run of the release workflow can leave two drafts for the same tag

- **Severity**: low
- **Location**: `.github/workflows/release.yml:184`, `.github/workflows/release.yml:328`
- **Scenario**: The step 'Create the draft release' calls gh release create "$TAG" --draft --verify-tag (line 184) with no earlier lookup of a release for that tag. GitHub accepts several draft releases with the same tag name, because a draft is not bound to the tag until it is published. If the android-apk job fails after the draft was created (a failed SDK download, a missing secret) and the owner uses 'Re-run all jobs', the draft job runs again and creates a second draft with the three source assets. The android-apk job then uploads with gh release upload "$TAG" (line 328), which resolves the tag to one of the drafts. The owner ends with two drafts, one of them without the APK.
- **Impact**: The owner can sign and publish the draft that lacks the APK or that came from the earlier attempt, and a stale draft stays in the repository. The assets of both drafts come from the same verified commit, so integrity is not affected.
- **Proposed fix**: Before the create step, look for a release (draft included) with that tag and stop with a clear error, or delete the earlier draft first. Say in RELEASING.md to use 're-run failed jobs' only.
- **Open point**: Run the release workflow twice on a scratch repository with a v* tag, or call the releases API twice with draft=true and the same tag_name, and see whether two drafts exist and which one gh release upload picks.

### F-082: The intent burst has no suspend guard: a gesture started before a suspend can be confirmed after resume

- **Severity**: low
- **Location**: `crates/daemon/src/intent_burst.rs:174`, `crates/daemon/src/consensus.rs:295`, `crates/daemon/src/presence/worker.rs:1368`, `crates/daemon/src/presence/worker.rs:1401`
- **Scenario**: The consensus loop compares CLOCK_BOOTTIME with CLOCK_MONOTONIC and stops as soon as they diverge by more than 50 ms (`SuspendGuard`, GitHub #532). `run_intent_burst`, which runs right after the consensus when a gesture is configured, has no such check: its budget is an `Instant` (CLOCK_MONOTONIC, stopped during suspend), and its frame freshness and the 100 ms frame-gap rule of the intent machine use the same monotonic clock. If the machine suspends during the burst (lid closed just after the owner looked at the screen and blinked), the task is frozen with its state. On resume the remaining budget is intact, the frames taken before the suspend are not older in monotonic time, and an inference that was in flight completes; if it completes the gesture the burst returns `Confirmed`. The worker reads `allow_boot_ns` only after the burst (line 1401), so its own boot-clock window starts after the resume and does not see the gap. The session is unlocked at resume time.
- **Impact**: A session can be unlocked on resume on the strength of frames taken before the suspend, with nobody in front of the camera at that moment. The window is narrow: the gesture must be complete, or one inference short, when the suspend lands inside the roughly 3 s burst.
- **Proposed fix**: Reuse the consensus `SuspendGuard` in `run_intent_burst` (end the burst as not confirmed when the boot clock ran ahead of the monotonic clock), or take the boot-clock reference before the consensus and check it after the burst in the worker.
- **Open point**: A unit test with the injected boot clock would show Confirmed after a simulated suspend; whether a real suspend can land in that window was not run.

### F-106: A privileged worker that ends without an outcome leaves the close prompt in its resuming state with every button disabled

- **Severity**: low
- **Location**: `crates/gui/src/privileged.rs:420`, `crates/gui/src/daemon_pause.rs:164`, `crates/gui/src/daemon_pause.rs:138`
- **Scenario**: `TaskRunner::poll` notices a worker thread that finished without sending an outcome, logs an error and clears `in_flight`, but returns no outcome (privileged.rs:416-426). `FeatureRunner::poll` and `StoreTaskRunner::poll` synthesize a failed outcome in the same case. `DaemonPauseGuard` leaves `Phase::Resuming` only on `DaemonResumed(Ok)` or `DaemonResumed(Err)` (daemon_pause.rs:138-143); while it is in that phase a close request answers `Ask` again (line 164), `choose` is ignored, and the app disables the three buttons of the prompt. So if the worker of "Resume and close" dies (a panic inside the executor; the workspace builds with unwinding panics), the window cannot be closed from its own controls and the daemon stays paused.
- **Impact**: The owner must kill the app, and face unlock stays paused until they start the daemon by hand. No trigger was found: I saw no panic path in `PkexecExecutor::execute` or in `HandoverExecutor::execute`.
- **Proposed fix**: Make `TaskRunner` remember the operation in flight and return a failed outcome of the matching kind when the worker ends without one, as the two other runners do; add a test with an executor that panics.
- **Open point**: Whether a panic can come from a dependency inside the worker (CameraManager::stop or the drop of a camera manager during release_manager, the child process handling of the pkexec helpers). A unit test with an executor that panics on ResumeDaemon would show the stuck prompt.

### F-108: A hidraw write is not bounded by the deadline: the kernel sends the report synchronously, so a device that stalls its OUT endpoint holds each write for seconds

- **Severity**: low
- **Location**: `crates/hwkey-adapter/src/transport.rs:183`, `crates/hwkey-adapter/src/transport.rs:5`, `crates/hwkey-adapter/tests/it/transport_tests.rs:245`
- **Scenario**: write_report polls for POLLOUT and then calls write(). hidraw reports itself always writable and its write ignores O_NONBLOCK: the kernel submits the output report and waits for the transfer to finish (usbhid_output_report uses a fixed 5 s USB timeout). A device that never acknowledges its interrupt OUT endpoint (a hostile gadget, a hung key) therefore blocks each 64-byte report for about 5 s, whatever `deadline` says. In open_holding that is 5 s per device instead of the shared 3 s, up to 20 s for four devices, during which the daemon holds its key I/O mutex (other accounts get RateLimited) and the account stays `in flight`; in RemovalMonitor::probe it is 5 s instead of PRESENCE_PROBE_TIMEOUT (1.5 s), so step_with_stop outlives a stop request by that much. The module text says `no read or write ever waits past its deadline` (transport.rs:5-7) and the adapter page repeats it. The test test_hwk18_hidraw_file_io_is_bounded_by_poll proves the bound for reads on a socket pair and only a successful write.
- **Impact**: Deadlines of the key path are longer than documented when a device misbehaves: delayed refusals for other accounts and a slower daemon stop. The PAM module has its own deadline, so login is not held.
- **Proposed fix**: State the real bound in the documentation, and keep the consequences small: run the device I/O of one ceremony without holding the global key mutex across devices, and budget per device (F-113). If a hard bound is wanted, do the write in a helper thread that is abandoned at the deadline (the descriptor is closed afterwards), since plain file I/O cannot cancel it.
- **Open point**: Read drivers/hid/hidraw.c and drivers/hid/usbhid/hid-core.c of the running kernel, or use a USB gadget that never acknowledges its OUT endpoint.

### F-109: The removal monitor and the unlock path talk to the same key at the same time without a common lock

- **Severity**: low
- **Location**: `crates/hwkey-adapter/src/removal_monitor.rs:394`, `crates/daemon/src/hwkey_unlock.rs:161`, `crates/hwkey-adapter/src/removal_monitor.rs:298`
- **Scenario**: The monitor only talks to devices while the watch is disarmed (removal_monitor.rs:240-243: an armed watch only reads sysfs), so the overlap exists in the seconds after the key is plugged in (first probe within 500 ms, retries after 1, 2, 4, 8 and 16 s) and after a store change while disarmed, not during every unlock.
- **Impact**: An occasional refused key unlock right after plugging the key, and a lock on removal that silently did not arm. No wrong accept: the counter rule and the single-use challenges hold under this interleaving (a late presence commit fails with a counter regression and the probe is retried).
- **Proposed fix**: Share one per-device (or one global) lock between RemovalMonitor::probe and the unlock phases, or let the daemon skip probing while a key ceremony is in flight; treat a `channel busy` device error as busy and retry inside the remaining deadline instead of failing the unlock.
- **Open point**: Needs a real key with lock_on_removal and a key mode on: unlock at once after plugging the key, and hold a browser touch prompt open for more than 31 s after plugging, then read the status file.

### F-116: The 60 s PIN entry bound and the challenge lifetime run on a clock that stops during suspend, so a face match of key_and_face stays usable across a suspend

- **Severity**: low
- **Location**: `crates/daemon/src/hwkey_unlock.rs:478`, `crates/daemon/src/hwkey_unlock.rs:363`, `crates/pam/src/ipc.rs:892`
- **Scenario**: In key_and_face the face is matched first, then the daemon waits for the PIN hash with tokio's timeout(KEY_PIN_ENTRY_TIMEOUT_MS) (hwkey_unlock.rs:478) and combines the earlier FaceOutcome::Matched with the key at the end (line 650). tokio timers and Instant use CLOCK_MONOTONIC, which does not advance while the machine is suspended. The PAM module starts a fresh ExchangeDeadline only after the PIN was typed (pam/src/ipc.rs:891-892), so its suspend check (verify_not_suspended_at, added for GitHub #561 on the face path) does not see a suspend that happened during the prompt. Sequence: the owner's face matches at a login or greeter prompt with key_pin, the PIN prompt is shown, the machine is suspended with the key left plugged in; any time later someone who knows the PIN resumes it, types the PIN and touches the key within the remaining seconds of awake time: the daemon answers Allow on a face match that may be hours old.
- **Impact**: The 'both factors, now' meaning of key_and_face weakens to 'the face at some earlier time': a person with the PIN and access to the plugged key completes an authentication the owner started before the suspend. Without a suspend the same window exists but is bounded by 60 s.
- **Proposed fix**: Read CLOCK_BOOTTIME when the face outcome is taken and again when the PIN hash arrives and before the final decision; refuse (non-Allow) when more boot time than the allowed PIN window has passed, as the PAM side does for the face path.
- **Open point**: Test on real hardware: key_and_face, suspend (s2idle, USB powered) at the PIN prompt, resume after more than 60 s, enter the PIN: does the daemon answer Allow?

### F-119: A poisoned session mutex disables a model until the daemon is restarted, while the daemon keeps running and reporting its models as verified

- **Severity**: low
- **Location**: `crates/inference-ort/src/detector.rs:774`, `crates/inference-ort/src/embedding.rs:412`, `crates/inference-ort/src/embedding.rs:289`, `crates/inference-ort/src/pad.rs:422`, `crates/inference-ort/src/eye_state_model.rs:236`
- **Scenario**: The daemon treats a panic in an inference job as a survivable event: the job runs in spawn_blocking and a panic is reported as InferenceJobError::Panicked for that request only (crates/daemon/src/inference.rs:414-428). But each Ort* backend holds its Mutex<Session> guard across Session::run, output extraction and decoding (detector.rs:774-860, embedding.rs:412-444, pad.rs:422-445, eye_state_model.rs:282-328 and 337-356), and maps a poisoned lock to an error on every later call ('Session mutex poisoned'). The detector deliberately recovers its scratch mutex from poison (detector.rs:737-740) but not the session. So one panic while a guard is alive (inside the ort crate during run or extraction, or an overflow trapped by overflow-checks = true, which the release profile enables) makes every later detect, extract_embedding, evaluate_liveness or eye_openness fail for the life of the process. Nothing restarts the daemon or rebuilds the session, and health.set_models_verified(true) (main.rs:145) was set once at start.
- **Impact**: After a single panic in an inference job, face authentication and presence unlock (and the double-blink gesture for the eye-state sessions) stay off until someone restarts soos-daemon; every request falls back to the password. Nothing is unlocked wrongly. The owner sees face unlock stop working with a healthy-looking daemon.
- **Proposed fix**: Decide one policy for a poisoned session and apply it to the four backends: either treat it as fatal (log once and exit so that systemd restarts the daemon with fresh sessions) or rebuild the session from the attested registry. At least report it in the daemon health status instead of leaving models_verified true.
- **Open point**: Whether ONNX Runtime / ort 2.0.0-rc can panic during run or extraction for the attested graphs. To settle: a mock backend test that panics while holding the same Mutex<Session> pattern shows the permanent failure; a real trigger needs a fault-injection build of ort.

### F-125: NixOS: the face rule is anchored just before the `unix` rule, which may be after the early password prompt of services with a keyring or home encryption

- **Severity**: low
- **Location**: `nix/module.nix:457`, `nix/module.nix:469`, `Docs/NIXOS.md:202`
- **Scenario**: If the nixpkgs behaviour is as remembered: on a listed service that has a keyring or home-encryption feature (typically the display manager or login), the user is asked for the password first; an empty answer lets the stack go on to the face rule. No weakening: the face rule stays 'sufficient' and nothing is skipped.
- **Impact**: On such services face authentication would not replace the password prompt (the user must at least press Enter), which defeats the feature on the services where it is most wanted. No security weakening.
- **Proposed fix**: Check against the pinned nixpkgs revision; if confirmed, anchor the rule before `unix-early` when that rule is enabled for the service (as fprintd is ordered), and document the behaviour in Docs/NIXOS.md.
- **Open point**: Evaluate config.security.pam.services.<service>.text of a NixOS configuration with services.soos.pam.services = [ <service> ] and enableGnomeKeyring = true, at the pinned revision, and read the order of the auth rules.

### F-143: A local user of another UID can use BlueZ to replace the phone's live challenge, so the owner's taps are refused as suspicious and the fifth starts a lockout that also blocks the remote unlock

- **Severity**: low
- **Location**: `crates/proximity/src/tap.rs:529`, `crates/proximity/src/arbiter.rs:154`, `crates/daemon/src/proximity/bluez.rs:498`, `AI/DECISIONS.md:329`
- **Scenario**: The ADR itself notes that the stock BlueZ bus policy lets every local user send method calls to org.bluez (AI/DECISIONS.md:329). The PC is one central for the phone, whatever local process asks BlueZ. A process of another local UID can therefore call WriteValue on the phone's challenge characteristic with its own well-formed 71-byte challenge, several times per second. On the phone a new challenge replaces the live one, so when the owner taps and authenticates, the phone signs the foreign challenge. The daemon reads that answer and refuses it as unknown_challenge or wrong PC id, both 'suspicious' (tap.rs:529-536). Five such taps start the 300 s lockout, and arbiter.rs:154 refuses the remote unlock during a tap lockout. The same process can also read the answer before the daemon does (one read consumes it).
- **Impact**: Denial of the tap unlock, and for 5 minutes of the remote unlock, by a local unprivileged user; the password is not affected and nothing is unlocked: a signature over a foreign challenge is useless to the daemon. The extra harm is limited because the same BlueZ policy already lets that user disconnect the phone, remove the bond or power the adapter off (which makes the gate 'ignored' by design).
- **Proposed fix**: State in the docs that, with the stock BlueZ policy, every local user can drive BlueZ and so can disturb or switch off the proximity features (multi-user machines should restrict org.bluez to the seat user or a group). Consider not counting unknown_challenge / wrong PC id answers towards the lockout that the remote unlock shares, or keeping the two lockouts separate.
- **Open point**: Test on a machine with two local accounts: from the second account call WriteValue on the phone's challenge characteristic while the first account's session is locked, then tap on the phone and read the daemon's refusal name.

### F-145: Wrong passwords at a setuid polkit agent helper (and at a sudo binary that is not /usr/bin/sudo) are not counted, although the doc says polkit attempts are

- **Severity**: low
- **Location**: `crates/password-alerts/src/journal.rs:686`, `crates/password-alerts/src/journal.rs:43`, `crates/password-alerts/src/journal.rs:694`, `Docs/REMOTE_COMPANION.md:712`
- **Scenario**: line_trust trusts an owner-UID pam_unix line only when _EXE is /usr/bin/sudo or /usr/bin/su, or a configured locker for the lock-screen class. On distributions where /usr/lib/polkit-1/polkit-agent-helper-1 is still setuid root (it is spawned by the owner's polkit agent, so journald records the owner's real uid in _UID), the line 'pam_unix(polkit-1:auth): authentication failure; ...' has _UID=<owner> and _EXE=<the helper>: it falls to '(false, HelperSide::Owner)' and emits nothing. With a Linux-PAM that does not run unix_chkpwd for a process whose effective uid is 0, there is no helper line either, so the attempt is invisible. The same reasoning applies to a sudo implementation whose executable is not /usr/bin/sudo (for example sudo-rs installed under another path with /usr/bin/sudo as a link: _EXE is the resolved path).
- **Impact**: On those hosts a wrong password typed into a polkit prompt (or into that sudo) is never reported, while Docs/REMOTE_COMPANION.md:712 says root-side attempts '(sudo, login, polkit)' are counted. Limited: these prompts are reachable only from an already unlocked session of the owner, where a process running as the owner can guess without any prompt anyway. Where the helper is not setuid but socket-activated, the line has _UID=0 and is trusted.
- **Proposed fix**: Add the setuid polkit helper paths to the root-side trusted programs (as for sudo and su: a setuid-root binary whose _EXE the owner cannot forge except through the documented PID-reuse race), resolve the sudo path the way lock-screen programs are resolved (canonical path of a root-owned file), and say in the doc which authenticators are covered per distribution.
- **Open point**: Depends on third-party packaging: whether the helper is setuid on Debian/Ubuntu, and whether their Linux-PAM runs unix_chkpwd from an effective-UID-0 process. Test: a wrong password in a polkit prompt on Debian 12 and Ubuntu 24.04, then /api/alerts.

### F-146: Repeated wrong passwords on one root-side PAM handle are counted once where pam_unix does not run the helper (the 'N more authentication failures' line is ignored)

- **Severity**: low
- **Location**: `crates/password-alerts/src/journal.rs:734`, `crates/password-alerts/src/alerts.rs:150`
- **Scenario**: classify_failure matches only ':auth): authentication failure;'. pam_unix writes that line for the first failure of a PAM handle and reports the rest at pam_end as 'N more authentication failure(s); logname=...', which the grammar never matches. The correlator counts later failures only through unix_chkpwd check lines. Where pam_unix reads the shadow file directly because the effective uid is 0 (sudo's three tries, console login's retries, sshd's attempts on one connection, on a Linux-PAM that does not always run the helper), no check line exists, so three wrong sudo passwords are one attempt and an SSH password burst is one attempt per connection.
- **Impact**: The counts in the notification and in the page are lower than the real number of wrong passwords for root-side sources on those hosts. The first attempt of each handle is still reported, so the alert itself is not lost. The spec states 'one attempt per real check' (RMC49).
- **Proposed fix**: From trusted lines, also parse 'N more authentication failure(s);' and add N attempts of the same class and account when no check lines were seen for that handle (or document that root-side counts are a lower bound on such hosts).
- **Open point**: Depends on the Linux-PAM version (whether the helper always runs). Test: three wrong sudo passwords on a host with Linux-PAM 1.5.x, then /api/alerts.

### F-147: The sender's sandbox self-check needs mounts at exactly /home and /root, so a host where one of them is a symbolic link gets no push at all

- **Severity**: low
- **Location**: `crates/push-sender/src/lib.rs:828`, `crates/push-sender/src/lib.rs:761`, `packaging/soos-push-sender@.service:59`, `crates/push-sender/src/main.rs:87`
- **Scenario**: evaluate_system_sandbox requires, for each of the literal paths /home and /root, a read-only tmpfs mount whose mount point equals that path. The unit uses ProtectHome=yes; systemd follows symbolic links of the protected paths before it mounts over them. On a host where /home or /root is a symbolic link (image-based Fedora variants use /home -> var/home and /root -> var/roothome; some admins link /home to another disk) the hiding mount appears in /proc/self/mountinfo at the resolved path, the check returns HomeVisible, and the sender exits 78, which the unit never restarts.
- **Impact**: Push notifications never work on such a host even though the sandbox is in place; the only trace is one error line of the sender ('push sender sandbox not detected; refusing to start') and the 'sender unavailable' state in the page. Fail closed, no exposure.
- **Proposed fix**: Canonicalize /home and /root (the root file system is still visible read-only inside the sandbox) before matching mount points, or test the property itself (the directory cannot be listed or is empty and not writable) instead of the mount table shape.
- **Open point**: Depends on systemd resolving the symbolic link before mounting, and such hosts (image-based Fedora variants) are outside the tested distributions. Test: start the unit in a container or VM where /home is a link to /var/home and read /proc/self/mountinfo of the service.

### F-152: A start-up audio recovery that times out keeps running next to the new ring supervisor on the same restore record

- **Severity**: low
- **Location**: `crates/remote/src/main.rs:895`, `crates/remote/src/main.rs:901`, `crates/ring/src/restore_file.rs:306`, `crates/ring/src/restore_file.rs:323`, `crates/ring/src/supervisor.rs:757`
- **Scenario**: ring_wiring runs RestoreFile::recover on the blocking pool and waits START_DEADLINE_MS (3 s) for it (main.rs:891-900). recover chains sink.resolve and sink.restore (restore_file.rs:306-327); each is made of external audio tool calls bounded by TOOL_DEADLINE_MS (1.5 s) apiece, so with a slow audio server (the service starts at login, next to the audio server) the sequence can last longer than 3 s. On the timeout the JoinHandle is dropped, but a blocking closure cannot be cancelled: it continues with its own SystemSink and its own clone of the RestoreFile, while RingSupervisor::spawn is created on the same record file (main.rs:901) and the log says the restore is retried at the next ring. If a ring starts in the remaining seconds of that orphan (a find ring from the phone, or the intruder alarm), the supervisor loads the same record (supervisor.rs:757), restores, clears it, takes its snapshot, writes its own record and raises the volume. The orphan can then (a) write the old, lower level back while the ring plays, so the find ring or the alarm siren sounds at the user's previous level, and (b) reach self.clear() (restore_file.rs:323) and delete the record the running ring has just written, so a crash or kill of the service during that ring leaves the output at ring volume with no record to restore it at the next start.
- **Impact**: Only in the few seconds after a slow start: a quiet alarm or find ring, or a lost restore record (volume left high after an unclean stop). No privilege or authentication effect.
- **Proposed fix**: Do not abandon the recovery. Either await it without the outer timeout before the supervisor is spawned (its steps are already bounded by the tool deadlines), or keep its JoinHandle and make the first ring start wait for it, or move the recovery into the supervisor thread so one thread owns the sink and the record file.
- **Open point**: The race was not run and the supervisor's own handling of a leftover file during a ring (crates/ring/src/supervisor.rs:756-769) was only skimmed. Test: a fake sink that blocks in resolve longer than START_DEADLINE_MS, then a ring start.

### F-157: connect_phone runs the engine once without the owner's Funnel answer when the Tailscale state it read is not Running, NeedsLogin or Stopped

- **Severity**: low
- **Location**: `setup.sh:913`, `setup.sh:912`, `setup.sh:956`, `scripts/setup.sh:958`
- **Scenario**: The owner answers 'On my own devices, through Tailscale (recommended)', so FUNNEL_ARGS is (--funnel off). connect_phone first reads the state through the helper (read_tailscale). When it is anything other than Running, NeedsLogin or Stopped (absent, daemon-down, NoState, unavailable after the 10 s query bound, or a transient value such as Starting), it runs 'engine PHONE_STEP --no-enroll' without FUNNEL_ARGS (setup.sh:913); only the second run (setup.sh:956) carries the answer. The engine reads the state again about a second later, by itself. If Tailscale has become Running in between (tailscaled just started or reconnecting, a slow first answer), the engine detects the identity, sets up the companion with its own default allow_funnel = true (scripts/setup.sh:958; --yes asks nothing), and the root half publishes the socket through Funnel and probes it for up to 90 s, with one possible 'tailscale down, up'. The second run then turns Funnel off. If the second run stops before its system phase (lost sudo ticket, a failure, Quit on the problem page), Funnel stays on.
- **Impact**: A companion that the owner asked to keep on the tailnet is published on the Internet for the length of one or two engine runs, in a rare timing; in a double fault it stays published. Passkey sign-in still applies.
- **Proposed fix**: The answer cannot simply be added to the first run: --funnel sets COMPANION_OPTS (scripts/setup.sh:848-849), and a companion that is skipped for lack of a Tailscale identity then fails the preflight (companion_skip, scripts/setup.sh:2899-2901), which is probably why the option was left out. Either let the engine accept a companion option that only turns a feature off while the companion waits for its identity, or give the first run an internal option that prepares Tailscale without setting up or publishing the companion, so that the exposure is decided only in the run that carries the owner's answer.
- **Open point**: How often the helper reports a transient state (Starting, or 'unavailable' after its 10 s query bound) on a node that is Running a second later.

### F-158: setup_exposure.sh reads the Tailscale state once right after it starts tailscaled, so a node that is still 'Starting' is reported as not connected and the exposure of the same run is skipped with the hint 'the connection is DOWN'

- **Severity**: low
- **Location**: `scripts/setup_exposure.sh:598`, `scripts/setup_exposure.sh:667`, `scripts/setup_exposure.sh:763`, `scripts/setup.sh:5423`
- **Scenario**: mode_prepare with --action start (or install) runs 'systemctl enable --now tailscaled.service' and calls sign_in at once (setup_exposure.sh:667-673). sign_in handles Running, NeedsLogin, NoState and Stopped; any other state, including the transient 'Starting' of a node that is already signed in, prints '[SKIP] tailscale: not connected (state Starting)' and returns (setup_exposure.sh:598-601). The root half of the engine then calls 'expose' directly (scripts/setup.sh:5423-5430): mode_expose reads the state once more, and if it is still not Running prints '[SKIP] tailscale: not connected' and the hint '[FAIL] tailscale: the connection is DOWN - run: sudo tailscale up' (setup_exposure.sh:763-767). The helper already has wait_running, but uses it only after its own 'tailscale up'.
- **Impact**: On a PC where Tailscale is signed in but its daemon was stopped, the first run can end without publishing the companion and with a wrong instruction; a second run works. In ./setup.sh the owner sees 'The link with your phone is not ready' and must choose Try again.
- **Proposed fix**: In sign_in (and at the top of mode_expose), when the state is Starting or NoState right after a start, call wait_running "${TS_RUNNING_WAIT_S}" before deciding.
- **Open point**: Stop tailscaled on a signed-in PC, run the root half with a Tailscale start action, and read the state the helper prints.

### F-159: ./setup.sh accepts the phone link only when the handler reads 'ours', while the engine and the helper accept 'unknown' (a serve configuration the user cannot read): on such a PC the phone step can never succeed

- **Severity**: low
- **Location**: `setup.sh:966`, `scripts/setup_exposure.sh:209`, `scripts/setup.sh:3254`, `AI/research_funnel.md:347`
- **Scenario**: After the engine run, connect_phone requires TS_HANDLER == ours (setup.sh:966) from 'setup_exposure.sh detect' run as the user. read_handler leaves 'unknown' when 'tailscale serve status --json' fails, is empty or cannot be parsed for that user (setup_exposure.sh:209-213). The engine treats that value as acceptable ('Spike 6.c fallback: a handler the user cannot read is judged by the probe alone', scripts/setup.sh:3254), and the research note lists spike 6.c, 'serve status --json and status --json as the non-root user', as PENDING. If a Tailscale version or policy denies that read to a non-root user, the engine exits 0 or 8 with the companion published, and the screen still shows 'The link with your phone is not ready' on every try; the owner can only Skip, and the final page says 'Phone not connected'.
- **Impact**: A dead end in the phone step on hosts where the serve configuration is not readable by the user, with a companion that is in fact published.
- **Proposed fix**: Accept 'unknown' when the engine run ended 0 or 8 and its log holds the companion's own success line ('[OK] companion: https://... is published' or 'answers from the Internet'), or settle spike 6.c and document the supported Tailscale versions.
- **Open point**: Run tailscale serve status --json as an ordinary user on the supported Tailscale versions.

### F-161: phase_pam reports 'the PAM stack was restored' when the helper ends with exit 1 to 3 and no answer line

- **Severity**: low
- **Location**: `scripts/setup.sh:5316`, `scripts/setup.sh:5356`, `scripts/pam_activate.sh:49`, `scripts/pam_activate.sh:528`
- **Scenario**: The case at line 5316 takes '[0-3]:*' as proof that the stack is as before or restored. The helper's contract ties exit 1 to a 'fail' line printed after a verified restore. But pam_activate.sh runs under 'set -euo pipefail', and after its first change not every command is guarded by '|| fail': for example UNIX_AFTER="$(unix_rule_args ...)" at line 528, or any unbound variable. Such an abort ends the helper with a small non-zero status, prints no answer, does not call restore, and its EXIT trap removes the private directory that holds the copy of the original stack. setup then sets PAM_FAIL_REASON to 'scripts/pam_activate.sh failed (exit 1)' and finish_pam_failed prints 'the PAM stack was restored to its content before the step, the password prompt is unchanged'.
- **Impact**: A false statement about the PAM stack at the moment it matters: the stack is in fact the edited one (or half edited on Debian and Fedora, where the tool ran but the post-check aborted), while the user is told it was restored. The read-only probe that follows prints the real state in the summary, so the two lines contradict each other; no login is blocked by this alone.
- **Proposed fix**: Accept only the exact pairs of the contract as proof: 0 with 'active' or 'done', 3 with 'skip' or with no output (signal before the first change), 1 with a 'fail' line, 2 with no output (usage). Treat everything else, exit 1 with an empty answer included, as 'restore not proven'. In the helper, add an ERR or EXIT trap that runs fail once CHANGED is true.
- **Open point**: An abort path in pam_activate.sh after CHANGED=true that I did not see (for example a failing here-string or a bash version difference).

### F-164: soos-enroll rekey re-seals the new key of a sealed store without the signed PCR policy check that keys seal enforces, so the new credential can silently become bound to PCR 11

- **Severity**: low
- **Location**: `crates/biometric-store/src/sealing.rs:936`, `crates/biometric-store/src/sealing.rs:301`, `crates/enrollment-cli/src/rekey.rs:166`, `crates/enrollment-cli/src/keys.rs:91`
- **Scenario**: The 'no PCR binding' decision is enforced only in SystemdCreds::check_available(require_tpm2 = true) (sealing.rs:301 and following), which refuses sealing while a tpm2-pcr-public-key.pem exists because, as the module comment says, systemd-creds encrypt would then use that signed policy automatically. 'keys seal' calls it (enrollment-cli keys.rs:91). The rotation of a sealed store does not: run_rekey_with_sealer builds a SealedKeyCustody (rekey.rs:166-168) and create_staged_bytes calls self.sealer.seal directly (sealing.rs:936). On a host that gained a signed PCR policy key after the first seal (for example a move to a signed unified kernel image), 'soos-enroll rekey' writes master.key.cred.next and evidence.key.cred.next bound to the signed PCR 11 policy and commits them.
- **Impact**: After the rotation the store keys depend on the boot measurement policy although the owner decision and the documentation (Docs/BIOMETRIC_STORE_CRATE.md lines 37 and 50) promise no PCR binding. A later boot outside that policy cannot decrypt the keys: face login falls back to the password and every template and snapshot becomes unreadable until the old boot chain is restored.
- **Proposed fix**: Call sealer.check_available(true) in run_rekey_with_sealer before a sealed custody is used (or inside create_staged_bytes), and refuse the rotation with the same SealingUnavailable message as keys seal.
- **Open point**: On a TPM2 host with /etc/systemd/tpm2-pcr-public-key.pem present, run the exact encrypt argv of sealing.rs:254-263 and check whether the credential is of the with-public-key kind (for example by decrypting after a boot whose PCR 11 has no valid signature).

### F-170: The provisioning helper publishes master.key without any fsync, so a power loss soon after installation can leave an empty key file that the helper then keeps and the daemon refuses

- **Severity**: low
- **Location**: `scripts/provision_master_key.sh:103`, `scripts/provision_master_key.sh:62`, `crates/biometric-store/src/crypto.rs:299`
- **Scenario**: The helper writes 32 bytes to a temporary file and links it to master.key (lines 83-103) without syncing the file or the directory, unlike the Rust path (publish_new_key fsyncs both). After a power loss in the following seconds the directory entry can survive with a zero-length file. At every later run the helper sees a regular file and prints 'master key already present' (lines 62-68); read_validated_key refuses it with 'Invalid key length' (crypto.rs:299), so the daemon never starts until the file is removed by hand. A template enrolled in that window would also be lost with the key.
- **Impact**: Daemon unable to start after a crash during or just after installation; manual repair needed.
- **Proposed fix**: Run 'sync -f' (or 'sync') on the temporary file before the link and on the state directory after it, and make the helper treat an existing key whose size is not 32 bytes as an error to report, or regenerate it when the store holds no template.
- **Open point**: File-system behaviour after power loss for a newly created file published by link(2) without fsync.

### F-182: The whole main element is an aria-live region while 'Updated N s ago' is rewritten every second

- **Severity**: low
- **Location**: `crates/remote/assets/index.html:35`, `crates/remote/assets/app.js:713`, `crates/remote/assets/app.js:620`
- **Scenario**: index.html:35 sets aria-live='polite' on main.page, which contains the status tile. renderUpdated() writes a new 'Updated N s ago' text every second (app.js:713) and render() rewrites the state, activity and battery texts at the same cadence. A screen reader announces changes inside a live region, so VoiceOver or TalkBack users get an announcement every second and the fixed role='status' feedback lines are drowned.
- **Impact**: The page is hard to use with a screen reader. No security impact.
- **Proposed fix**: Remove aria-live from main (the feedback lines already have role='status'), or mark #updated with aria-live='off' and write a text only when it changes.
- **Open point**: Whether VoiceOver and TalkBack announce this change every second was not tried; engines differ. Test: one pass with each screen reader on the status card.

### T-docs-X-03: On the PAM path the first unsettled frames after a camera wake are judged by PAD, and a resulting spoof veto charges the owner's escalating face back-off

- **Severity**: low
- **Location**: `crates/daemon/src/dispatcher.rs:2536`, `crates/daemon/src/inference.rs:108`, `crates/daemon/src/consensus.rs:506`, `crates/daemon/src/config.rs:49`, `crates/camera-v4l/src/capture.rs:905`, `Docs/DAEMON.md:706`, `Docs/CAMERA_V4L_CRATE.md:64`, `AI/DECISIONS.md:118`, `AI/ARCHITECTURE.md:233`
- **Scenario**: Docs/DAEMON.md:706-710 states as a fact that frames taken while the sensor's auto-exposure is still converging after a wake are classified as spoof by MiniFASNet; this is why presence scans skip every capture of the first 1000 ms (`PRESENCE_WAKE_SETTLE_MS`, GitHub #329). The PAM path has no such protection: `RequestDeadline::compute` sets `not_before_ns: 0` (inference.rs:108), the consensus loop skips nothing for a bound of 0 (consensus.rs:506), and the daemon discards 0 warm-up frames (config.rs:49, capture.rs:905). Because the device is released after 10 s of idle, a PAM face request at a login screen or a PAM lock screen almost always starts with a cold wake, and the first frame it evaluates is the first frame of the new stream. A spoof-classified capture ends the consensus at once (`SpoofVetoed`), and dispatcher.rs:2534-2537 then calls `record_spoof_veto`, which arms the escalating back-off of GitHub #507 for that UID (and stores a snapshot of the owner when spoof evidence is on). The ADR that kept the instant PAM wake (AI/DECISIONS.md:118, 2026-10-03) rejected a settle for PAM and accepted 'that scan may be vetoed as before; the next one succeeds'. It was written before the back-off existed: today the next attempt is refused for the cool-down, and repeated vetoes reach the 'password required' state.
- **Impact**: The genuine owner can lose face authentication for growing cool-downs, and in the end until a password is typed, only because the camera was asleep when the request arrived. The password always works, so nothing is opened; the cost is availability, plus a wrong intrusion record (spoof evidence, veto counters) about the owner. It combines with F-005 (no way out of 'password required' for sudo, polkit and display managers) and F-028 (veto cap).
- **Proposed fix**: Give the PAM path a short settle after a cold wake when the request budget allows it (for example skip captures stamped less than a few hundred milliseconds after `stream_started_mono_ns()`), or do not charge the back-off for a veto raised on a capture inside the settle window (still refuse the request). Update the ADR with the back-off interaction.
- **Open point**: To test on real hardware: wake the camera from standby with a PAM request (owner in front, normal light, RGB and IR sensors) some tens of times and count SpoofVetoed outcomes on the first evaluated capture ('Presentation attack detected' debug lines and veto counters).

### pam-2-X-03: The face grant marker is a process-global list keyed by UID, not bound to the PAM transaction

- **Severity**: low
- **Location**: `crates/pam/src/lib.rs:644`, `crates/pam/src/lib.rs:352`, `crates/pam/src/lib.rs:650`, `Docs/IPC_PROTOCOL.md:377`
- **Scenario**: note_face_grant(uid) runs when pam_sm_authenticate returns success and take_face_grant(uid) in setcred_flow consumes it. The store is a static Mutex<Vec<u32>> shared by every PAM handle and thread of the host process, capped at 8 with oldest-first eviction and no expiry; the docs say 'in the same transaction'. Cases where the binding is wrong: (1) a face-granted transaction that never reaches pam_setcred(PAM_ESTABLISH_CRED) (the host uses PAM_REINITIALIZE_CRED or PAM_REFRESH_CRED, the account phase fails, the user cancels) leaves a grant behind, and a later password transaction for the same UID in the same process is swallowed. (2) Two handles for the same UID in one process (a threaded greeter or display manager): the setcred of the password transaction consumes the grant of the face transaction, and the setcred of the face transaction then reports a password success that did not happen. (3) A host that changes PAM_USER between authenticate and setcred (sudo style) looks up another UID: the grant of the authenticated UID is never consumed and, with PAM_ESTABLISH_CRED, a face success is reported as a password success of the target UID. (4) A ninth outstanding grant evicts the oldest.
- **Impact**: Lost or mis-attributed PasswordSucceeded reports in hosts that run more than one transaction per process. Cases 2 and 3 turn a face success into a 'password success' (back-off reset and dead-man refresh without a password); case 1 only keeps face refused. Most PAM hosts run one transaction per process, so the practical reach is small.
- **Proposed fix**: Keep the marker on the PAM handle with pam_set_data and pam_get_data (the cleanup callback frees it at pam_end) and store in it the UID resolved at authenticate time; remove the static.
- **Open point**: Find a root PAM host that keeps two handles for one UID, or that switches PAM_USER and then calls pam_setcred(PAM_ESTABLISH_CRED).

### sonar-X-05: Both streams need the pw-cat option `--raw`, which older PipeWire releases may not have; the failure is then an opaque end-of-stream and a restart loop

- **Severity**: low
- **Location**: `crates/sonar-helper/src/audio.rs:143`, `crates/sonar-helper/src/tools.rs:335`, `packaging/soos-sonar-helper.service:12`, `Docs/SONAR_HELPER_CRATE.md:210`
- **Scenario**: The restart loop does not happen on a normal install: since PR 4 the monitor needs a saved baseline, `--calibrate` fails first with `calibration failed audio end-of-stream`, and a monitor without a baseline exits as a refusal (crates/sonar-helper/src/cli.rs:204-217, error.rs:196-201), which the unit does not restart (packaging/soos-sonar-helper.service:14-16). What remains is that the feature cannot be enabled on such a release and the owner only sees an opaque audio error.
- **Impact**: On such a distribution the feature cannot work and the owner only sees `audio end-of-stream`. Nothing is played (fail closed). Section 9 of the helper documentation lists `--properties` and node.dont-fallback as unverified on older releases but not `--raw`.
- **Proposed fix**: Probe once (`pw-cat --help` output or `--version`, through the bounded query runner) and report a distinct class such as `audio tool-too-old`, mapped to exit code 2 so the unit does not loop; document the minimum PipeWire release.
- **Open point**: Which PipeWire release added `--raw` to pw-cat (the option exists in the current manual page; I believe it came with 1.2, which would exclude the 0.3.x and 1.0.x releases of older stable distributions). Read `man pw-cat` on each supported distribution.

### lock-eyes-qml-X-05: A feed line is bounded only once complete: nothing limits what SplitParser buffers before a newline

- **Severity**: info
- **Location**: `packaging/quickshell/SoosLockEyes/LockEyesFeed.qml:64`, `packaging/quickshell/SoosLockEyes/core/feed.mjs:66`, `packaging/quickshell/SoosLockEyes/core/constants.mjs:7`
- **Scenario**: MAX_FEED_LINE (160 bytes) is checked in feed.mjs after SplitParser has delivered a whole line. The QML sets no limit on the parser, so a helper that writes without a newline makes the locker process buffer the output until memory runs out.
- **Impact**: Only with a faulty or replaced helper (same user, see lock-eyes-qml-X-03): the real one writes lines of at most 160 bytes (crates/lockstatus/src/lib.rs:69, poll.rs:519-520). A locker killed for memory leaves the session locked without a lock client, which touches the availability of the lock screen.
- **Proposed fix**: If Quickshell offers no bound on SplitParser, treat the helper as the trust anchor (absolute root-owned path, lock-eyes-qml-X-03); otherwise set the bound.
- **Open point**: Read the SplitParser implementation of the supported Quickshell versions, or feed a locker test instance a helper that writes without a newline and watch its memory.

## 5. Rejected findings (11)

Do not file these again without new facts.

### T-chains-remote-X-01: Unauthenticated Internet clients can evict the owner's pending Funnel sign-in challenge, so every Funnel sign-in fails and the failures are counted against the owner

- **Location**: `crates/companion-identity/src/challenge.rs:339`
- **Reason**: The code is exactly as the auditor describes, but it is the residual denial of service that the owner accepted in writing, and it is not larger than described. Code: the anonymous (Funnel, Login) pool keeps 16 entries and 2 per hint (crates/companion-identity/src/lib.rs:69-71); a hint at 2 evicts its own oldest entry, any other issuance into a full pool evicts the pool's oldest (crates/companion-identity/src/challenge.rs:323-344); the only rate limit is 10 options per 60 s per limiter key (crates/remote/src/server.rs:1078, crates/remote/src/lib.rs:258-260) and the hint table keeps 64 buckets and evicts the oldest (crates/remote/src/auth.rs:268-279, 289-305); an evicted challenge makes take() answer Unknown, check_assertion answers Rejected (crates/remote/src/auth.rs:417-423) and login_verify records a failure on the caller's own hint (crates/remote/src/server.rs:2448-2449), 5 failures lock that hint for 5 minutes (crates/remote/src/lib.rs:254-256). The hint cannot be forged: it is the single X-Forwarded-For value set by tailscaled (crates/companion-identity/src/identity.rs:367-393), so the attacker needs real distinct source addresses. Accepted risk: ADR 2026-10-06 'Tailscale Funnel Access and In-House Passkey Authentication' (AI/DECISIONS.md:123), 'Accepted risks: ... residual denial of service: a distributed attacker (many public addresses, or one IPv6 /48) can keep the anonymous Funnel capacity busy, evict the owner's pending login challenge or lock buckets it shares with the owner ..., so a Funnel login can fail or be delayed; ... the tailnet path keeps 8 slots and its own limits and stays the fallback (denial of service only, never an authentication bypass)'. The spec repeats it as residual (i) (AI/architect_spec_remote_passkey_funnel.md:1110-1114), states the design rule 'eviction can only fail a ceremony, never admit one' (same file :59), lists every passkey_rejected as a counted failure (:1100) and even names a test for this exact chain: 'Distributed residual: 16 hints each issuing after the owner's options evict it and the owner's verify => passkey_rejected (documents residual (i))' (:1415). ADR 2026-11-20 'Owner Reachability of soos-remote Under Load' (AI/DECISIONS.md:179) reviewed the anonymous residual again and kept it for a distributed attacker. The auditor wrote that no documentation line accepts it after two greps; these lines do. Size check: one flush of the owner's challenge needs 16 pool-evicting requests; 8 hints can do it (each hint evicts two foreign entries per round), but at 10 options per minute per hint that leaves the owner about 12 s, so beating a passkey ceremony needs about 32 or more distinct IPv4 addresses or IPv6 /64s: that is 'many public addresses, or one IPv6 /48', as accepted. Lost-mode angle: Docs/REMOTE_COMPANION.md:1850-1854 says arming from another device 'needs allow_funnel and the PC online'; a thief who holds the PC stops that path more simply by keeping it offline, and the tailnet login uses a per-caller pool that never evicts (crates/companion-identity/src/challenge.rs:286-299).

### T-chains-remote-X-03: A stolen phone still in the tailnet needs no passkey to keep the owner's other devices from arming lost mode, signing in or enrolling a new passkey over the tailnet

- **Location**: `crates/remote/src/server.rs:1779`
- **Reason**: Accepted and documented residual. The code is as described: every tailnet device of one allowed login shares LimitKey::Tailnet(caller) (crates/remote/src/server.rs:1777-1783, :1797-1802); a malformed lost-mode body is a counted failure of that key and needs no credential (server.rs:2672-2686, :2626-2631); a locked key answers 429 on the lost-mode route (server.rs:2665-2671); tailnet challenges share Pool::Caller (crates/companion-identity/src/challenge.rs:194-205, :286-299). But ADR 2026-12-11 'Malformed Tailnet Register Bodies ... Per-Login Keys Accepted as the PTSN-03 Residual' item Q2 (AI/DECISIONS.md:237) and Docs/REMOTE_COMPANION.md:488-489 accept exactly that 'devices that share one login share its keys and pools' until #601 gives a node signal, and the runbook 'Lost or stolen phone' step 1 (Docs/REMOTE_COMPANION.md:1816-1820) tells the owner to remove the phone from the tailnet, which ends it. The auditor reported it as a consequence of that residual.

### T-degraded-X-02: A lock that logind fails to perform once is not tried again: the absence lock and the walk-away lock leave the session open for the whole absence

- **Location**: `crates/daemon/src/presence/worker/absence_lock.rs:361`
- **Reason**: The code is as described, but each of the three behaviours is a recorded design decision, and the code matches the records. Absence lock: the watch sets fired and never decides Lock again until the owner is seen or a new period starts (crates/presence-core/src/absence_lock.rs:272-282); a failed lock action only logs 'not retried until the owner is seen again' (crates/daemon/src/presence/worker/absence_lock.rs:291-370). ADR 2026-12-12 'Presence Absence Lock (Maximum Security Mode)' item (7): 'the whole action is bounded by ABSENCE_LOCK_ACTION_TIMEOUT_MS (3 s); a failure is logged once and never retried for that absence' (AI/DECISIONS.md:290). Walk-away lock: the timer fires once per departure and disarms (crates/proximity/src/walk_away.rs:66-72); a failed lock logs 'the session stays as is' (crates/daemon/src/proximity/runner.rs:168-181). ADR 2026-12-12 'Proximity Gate and Walk-Away Lock' item (5): 'a failure is logged and not retried for the same departure' (AI/DECISIONS.md:263). Lost mode: three attempts, then quiet (crates/presence-core/src/lost_mode.rs:209-231, crates/daemon/src/lost_mode_guard.rs:139-161). ADR 2026-12-23 item (2): 'bounded by 3 s, at most 3 attempts per arming ... A failed lock never touches the latch' (AI/DECISIONS.md:328). Threat model: I found no in-scope actor who can make logind fail or miss the 500 ms bound at the one tick that matters; the auditor says the same. What is left is a robustness wish (retry a failed lock), not a defect of the code against its specification.

### F-058: One polkit action, worded as 'turning face unlock, presence auto-unlock or the Wi-Fi lock on or off', authorizes every soos-admin subcommand with any argument, including root file read, file removal, key enrolment and clearing lost mode

- **Location**: `packaging/polkit/org.soos.policy:26`
- **Reason**: The facts are right: packaging/polkit/org.soos.policy:18-27 declares one action matched by exec.path only, with a message that names the three switches. But this is the recorded owner decision: the amendment of 2026-12-11 to ADR 2026-10-13 (AI/DECISIONS.md:146, item (b)) says 'one action per binary ... with soos-specific descriptions and messages and no other annotation (no argv1 refinement)' (owner decisions Q4 and Q5 of 2026-12-10), repeated in Docs/GUI_APPLICATION.md:226-239. Every use is auth_admin, never retained, so nothing is granted without the administrator password, and the generic pkexec action would authorise the same command lines. The concrete primitive behind the scenario (root file removal through --disable-file) is F-052 and is to be fixed there.

### F-127: Any soos-group account can arm the device-wide, root-only-clearable lost-mode latch for its own UID, with no enrolment or session check

- **Location**: `crates/daemon/src/dispatcher.rs:1762`
- **Reason**: The code is as described (LostMode is answered right after the SO_PEERCRED check, crates/daemon/src/dispatcher.rs:1757-1764,2591-2658), and it is an explicit, recorded owner decision including the cross-account effect: ADR 2026-12-03 'Owner Rulings on the Batch 9 Review Residuals' item (1): 'Accepted trade-off: a soos member can force every account back to the password, which is the pre-soos baseline and never an authentication bypass' (AI/DECISIONS.md:191); ADR 2026-12-23 item (1): 'The soos group can arm the latch for its own UID and it stops face for every account until root clears it', and item (2): 'An arming by any soos member therefore locks every local seat session once, other users' sessions included ... the worst case is still a password prompt' (AI/DECISIONS.md:328); Docs/DAEMON.md:366 and :508 say the same ('no local-seat session required'). Passwords keep working, so login availability is not touched. The only residue is wording: AI/ARCHITECTURE.md:51 says 'armed by root or by the session owner's own UID', narrower than 'any soos member, with or without a session'.

### F-129: Any I/O error of the LockStateFace exchange is taken for an old daemon: face signal dropped for 30 s and a second connection in the same poll

- **Location**: `crates/lockstatus/src/face.rs:239`
- **Reason**: The code is as described, but it is the intended and documented behaviour. shared_fetch_face treats LockStatusError::Io of the face exchange as 'no face signal from this daemon', holds the face request off for FACE_REPROBE_MS and asks the plain way in the same call (crates/lockstatus/src/face.rs:239-250); the module header states it (face.rs:9-12) and Docs/LOCKSCREEN_WIDGET.md:932-935 says in so many words: 'When the daemon closes the connection on the face request (a daemon older than the signal, but also a daemon restarting), the bridge asks the plain way and does not send the face request again for 30 s: the eyes behave as without the signal meanwhile.' The client cannot tell an old daemon from any other close: end of file is Io (crates/lockstatus/src/client.rs:312-315) and a current daemon closes the auth-reserved connection without an answer on a non-Auth request (crates/daemon/src/dispatcher.rs:1247-1261, Docs/LOCKSCREEN_WIDGET.md:320-327). The effect is limited to the opt-in eyes losing a cosmetic bit for 30 s. The clients still back off: when the plain retry is closed too, the view is unavailable and the failure is recorded in the shared record (face.rs:263-273).

### F-148: Blocking fsync and rename run on the only runtime thread (acknowledgement marker flush, push sequence stamp)

- **Location**: `crates/remote/src/alerts.rs:313`
- **Reason**: Documented design choice. The push stamp write inline on the dispatcher is recorded in ADR 2026-12-12 'Web Push Sequence Numbers and Authenticated Delivery Receipts' (AI/DECISIONS.md:278: 'The write runs inline on the dispatcher like its store read (one bounded write per message and subscription)') and in crates/remote/src/push.rs:894-901; the same pattern is an explicitly accepted bound for the credential store (crates/remote/src/server.rs:1139-1145). The marker flush is one small 0600 file write, at most one per ALERTS_MARKER_FLUSH_MIN_INTERVAL_MS, serialised without await on purpose (crates/remote/src/alerts.rs:275-278, :303-313). The stall exists only on a slow or hung file system under the owner's configuration directory.

### T-degraded-X-03: Face back-off state falls back to empty when its file or directory cannot be used, and a failed save is only a warning

- **Location**: `crates/daemon/src/backoff_store.rs:283`
- **Reason**: Traced and true (open() falls back to FaceBackoff::new on a rejected directory or file, crates/daemon/src/backoff_store.rs:75-80,264-285; a failed save is a warning, 137-141,169-173), but it is the documented decision, not a defect: the module doc (backoff_store.rs:9-14) and ADR line AI/DECISIONS.md:192 state that 'a rejected, uncreatable, oversize or malformed state directory/file degrades to a non-persisted, in-process-only back-off and never blocks daemon startup or locks the owner out (G202-01)'. The stated attack does not hold either: a reboot by the person at the lock screen destroys the locked session, and the face never serves an initial login (ADR 2026-09-30 'Local Session Binding', accepted consequences), so a fresh series of presentation attempts 'after each boot' needs a password login first; a daemon restart needs root. The auditor found no way for that person to create the storage failure.

### T-degraded-X-04: A misspelt security key in daemon.toml is only a journal warning: the daemon starts with the shipped default

- **Location**: `crates/daemon/src/config.rs:697`
- **Reason**: The behaviour is the recorded and documented policy, not a defect: Docs/DAEMON.md:36-39 ('Unknown keys and tables are ignored, but each one is reported once at startup ... as a configuration warning naming the key path'), ADR line AI/DECISIONS.md:157 ('unknown keys ignored, hence accepted; no deny_unknown_fields') and AI/DECISIONS.md:290 ('[presence] keeps its warning for unknown keys (DRUN-04, enable = false must stay a warning)'), with the stated reason that a misplaced key must not stop face unlock after an upgrade (AI/DECISIONS.md:142). One claim is wrong: the [camera] table is checked; collect_unknown_keys skips it (crates/daemon/src/config.rs:705-707) because ignored_camera_keys reports its unknown keys as warnings (config.rs:1627-1632). What is left of this entry is F-090 (the check does not name the keys) and the owner's choice of which tables are strict.

### ipc-core-2-X-05: One shared budget of five lines per ten seconds covers every rejection log line, so any socket client can keep policy refusals out of the journal

- **Location**: `crates/admission/src/log_throttle.rs:42`
- **Reason**: The code is as described (one LogThrottle of 5 lines per 10 s shared by every handler, crates/admission/src/log_throttle.rs:16-19,42; used for UID mismatch, session refusal, lost mode, elevation, rate limit at crates/daemon/src/dispatcher.rs:805,1718,1798,1838,1906), but this is a recorded and accepted residual: ADR 2026-11-20 'Account-Keyed Admission Limits ... Bounded Rejection Logging' item (5) lists these very lines as throttled on purpose ('UID mismatches, local-session refusals, ... per-UID rate limits') and its Residuals say 'the rejection throttle is dispatcher-wide, not per UID, so a flood also hides other peers' rejection lines, including a root PAM peer's local-session refusal (counted in suppressed)' (AI/DECISIONS.md:180). A per-UID bound was considered and not taken there. Outcome lines (Allow, spoof veto, no consensus, evidence, presence unlock) stay unthrottled.

### ipc-core-2-X-06: The 'target owns no remote session' rule of the user-manager path only holds while the SSH session is still registered; a deferred user unit runs after it is gone

- **Location**: `crates/admission/src/session_policy.rs:741`
- **Reason**: The code is as described: check_user_manager_records looks at the session records that exist at request time (crates/admission/src/session_policy.rs:734-755), so a user unit scheduled by a remote login and fired after that login closed passes while the owner holds a local seat session. This is inside the residual risk the ADR accepts in so many words: 'malware already running as the target user inside the desktop session (under the user manager) can invoke sudo and have it granted by the face of the legitimate user sitting at the desk' (AI/DECISIONS.md:29, amendment and its 2026-12-02 follow-up) and item (3) of 'Session Policy Hardening Follow-ups' (AI/DECISIONS.md:56: remote access that is not a registered logind session reaching user@<uid>.service 'is accepted ... like malware already running as the target'). A deferred user unit is persistent same-UID code under the user manager; whoever can create it can as well plant an autostart entry or a shell profile line, which no session rule can tell from the owner. The owner's answer to this class is the default [auth] elevation = "deny" (dispatcher.rs:1902-1927), which refuses sudo/su/runuser/polkit-1 before any camera wake; the unlisted elevation tools are F-001.

## 6. Older findings that are not fully fixed

From the comparison with the closed issues of the 2026-11-10 review. "Incomplete": part of the old problem is still true. "Regressed": it is true again after a later change. Accepted residuals are left out.

| Old finding | Old issue | State | New findings |
|---|---|---|---|
| PSTK-01 | #574 | incomplete | F-007 |
| DDEC-01 | #507 | incomplete | F-002, F-025, F-005 |
| DIPC-04 | #512 | incomplete | F-001 |
| CH-LOCAL-02 | #486 | incomplete | F-001 |
| CH-LOCAL-03 | #485 | incomplete | F-002, F-025, F-028 |
| CH-LOCAL-09 | #493 | incomplete | F-011 |
| G202-01 | #507 | incomplete | F-002, F-040 |
| G302-03 | #574 | incomplete | F-007 |
| PPHN-03 | #568 | incomplete | F-181 |
| RCAMC-01 | #595 | incomplete | F-150 |
| PAM-03 | #560 | incomplete | F-001 |
| CAMV-01 | #502 | incomplete | F-010, F-068 |
| ADMN-02 | #496 | incomplete | F-057 |
| ENRL-01 | #524 | incomplete | F-101 |
| ENRL-04 | #527 | incomplete | F-204 |
| GUI-06 | #551 | incomplete | F-206 |
| XDOC-02 | #637 | regressed | F-020 |
| SETAB-01 | #621 | incomplete | F-038 |
| SETB-01 | #625 | incomplete | F-033 |
| RCFG-02 | #597 | incomplete | F-037 |
| PSTK-03 | #576 | incomplete | F-122 |
| PSTKC-01 | #581 | incomplete | F-052, F-048 |
| INFR-02 | #554 | incomplete | F-091 |
| INFR-03 | #555 | incomplete | F-118 |
| EVID-02 | #529 | incomplete | T-chains-local-X-06 |
| DPRS-01 | #515 | incomplete | F-028 |
| DRUN-04 | #522 | incomplete | F-090 |
| DDEC-02 | #512 | incomplete | F-001 |
| INFR-01 | #524 | incomplete | F-101 |
| GUI-02 | #637 | regressed | F-020 |
| SETA-03 | #625 | incomplete | F-033 |
| SETB-05 | #597 | incomplete | F-037 |
| G202-05 | #560 | incomplete | F-001 |

## 7. Proof files

`proofs/` holds the tests and scripts written during verification. They show a defect on mocks, in-memory devices or temporary directories. Nothing builds or runs them here: copy a file to the place named below to run it, and turn it into a real regression test when you fix the finding (the proofs assert today's wrong behaviour). Remove the copy before the full test run: the SPL16 contract rejects extra test targets in `crates/daemon/tests` and `crates/admin-cli/tests`.

| File | Findings | How to run |
|---|---|---|
| `audit_high1_daemon.rs` | F-001, F-002, F-003, F-006 | copy to `crates/daemon/tests/audit_high1_daemon.rs`, then `cargo test -p soos-daemon --all-features --test audit_high1_daemon` |
| `audit_f002_setcred.rs` | F-002, F-005 | copy to `crates/pam/tests/audit_f002_setcred.rs`, then `cargo test -p soos-pam --all-features --test audit_f002_setcred` |
| `audit_f004_relay.rs` | F-004 | copy to `crates/hwkey-adapter/tests/audit_f004_relay.rs`, then `cargo test -p soos-hwkey-adapter --all-features --test audit_f004_relay` |
| `audit_mede.rs` | F-007, F-008 | copy to `crates/admin-cli/tests/audit_mede.rs`, then `cargo test -p soos-admin-cli --all-features --test audit_mede` |
| `audit_f023.rs` | F-023 | copy to `crates/biometric-store/tests/audit_f023.rs`, then `cargo test -p soos-biometric-store --all-features --test audit_f023` |
| `audit_medb_wizard.rs` | F-035, F-036 | copy to `crates/setup-tui/tests/audit_medb_wizard.rs`, then `cargo test -p soos-setup-tui --all-features --test audit_medb_wizard` |
| `audit_sonar.rs` | sonar-X-01, sonar-X-02 | copy to `crates/sonar-helper/tests/audit_sonar.rs`, then `cargo test -p soos-sonar-helper --all-features --test audit_sonar` |
| `audit_manifest_reset.sh` | F-015 | `SOOS_WT=<checkout> bash audit_manifest_reset.sh /tmp/<empty directory>` (refuses a path outside `/tmp`) |
| `mount_order_experiment.sh` | F-021 | `sh mount_order_experiment.sh <empty directory>` (needs unprivileged user namespaces) |
| `audit_pgp_tag.sh` | F-072 | `bash audit_pgp_tag.sh <checkout> <empty directory>`, both absolute |
| `audit_wiretype.py` | F-091 | `python3 -I -B audit_wiretype.py <checkout>/scripts` |
| `audit_trap_model.sh` | F-124 | `TMPDIR=<scratch directory> bash audit_trap_model.sh --drive INT` |
