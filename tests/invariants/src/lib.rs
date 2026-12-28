//! Automated architectural security invariant test suite for the `soos` workspace.
//!
//! These tests validate on every `cargo test` run that all code (written by humans or AI)
//! strictly adheres to the non-negotiable security invariants defined in `AI/ARCHITECTURE.md`
//! and `AGENTS.md`.
//!
//! All tests fail strictly (fail-closed): if a required file is missing or misplaced,
//! the test immediately fails.

#![forbid(unsafe_code)]

#[cfg(all(test, unix))]
mod installer_contract;

#[cfg(test)]
mod pad_contract;

/// Multi-distribution test infrastructure invariants (GitHub #162, #163, #168).
#[cfg(test)]
mod distro_matrix;

/// Repository-wide verification-matrix citation invariants (GitHub #187, TCI-04).
#[cfg(test)]
mod matrix_citations;

/// Physical validation suite versus the `soos-enroll` CLI (GitHub #186).
#[cfg(test)]
mod physical_contract;

/// PAM deadline wording in the normative documents (GitHub #185).
#[cfg(test)]
mod pam_deadline_contract;

/// Storage CLI deadline, JSON, dead-code and privilege-order hygiene (GitHub #231-#237).
#[cfg(test)]
mod cli_hygiene_contract;

/// Dependency hygiene, Docker sandbox toolchain and `save.sh` commit contract
/// (GitHub #243, #244, #245; matrix DDS1–DDS8).
#[cfg(all(test, unix))]
mod dependency_tooling_contract;

/// PAD startup self-test wiring in the daemon (GitHub #214).
#[cfg(test)]
mod pad_startup_contract;

/// Branch-prefix policy enforced in CI and by `save.sh` / `scripts/pr_loop.sh` (GitHub #715).
#[cfg(all(test, unix))]
mod branch_name_contract;

/// Tag-triggered draft release workflow and its tag gate (GitHub #716 PR 3).
#[cfg(all(test, unix))]
mod release_tag_workflow_contract;

/// Documentation corrections of the 2026-11-10 security review (GitHub #495, #497, #546, #552,
/// #586, #604).
#[cfg(test)]
mod docs_review_findings_contract;

/// Release notes script and CHANGELOG.md (GitHub #716 PR 2).
#[cfg(all(test, unix))]
mod release_notes_contract;

/// Release versioning, changelog, signing and tag workflow decisions (GitHub #716).
#[cfg(test)]
mod release_workflow_contract;

/// CI jobs that need a specific runner image stay pinned (GitHub #725).
#[cfg(test)]
mod ci_runner_contract;

/// One full-SHA pin per GitHub Action across every workflow, shared by the CI contracts so a
/// correct Dependabot bump passes (ADR 2026-12-12 "CI Wall Time", amendment "Dependabot-Safe
/// Action Pins", GitHub #843).
#[cfg(test)]
mod action_pin;

/// CI wall time: system ONNX Runtime job off pull requests, main-only cache writes, no runtime
/// token near a container (GitHub #789).
#[cfg(test)]
mod ci_wall_time_contract;

/// Root daemon library denies `unsafe_code` except in `mod mlock` (GitHub #647).
#[cfg(test)]
mod daemon_unsafe_contract;

/// Every key the daemon reads from `daemon.toml` is a known key of its warning table (GitHub
/// #913 finding 4, matrix THF2).
#[cfg(test)]
mod daemon_known_keys_contract;

/// Presence faillock guard covers the daemon unit's private mounts (GitHub #642).
#[cfg(test)]
mod presence_tally_visibility_contract;

/// Traceability tooling contract for `scripts/sync_issue.py` (GitHub #188).
#[cfg(all(test, unix))]
mod sync_issue_contract;

/// Camera documentation drift invariants (GitHub #197, CAM-15).
#[cfg(test)]
mod camera_docs_contract;

/// Response timestamps are not documented as replay protection (GitHub #219).
#[cfg(test)]
mod pam_response_freshness_contract;

/// PAM feedback seam, `PAM_SILENT` and nightly fuzzing (GitHub #220, #221, #227).
#[cfg(test)]
mod pam_feedback_contract;

/// Strict protocol codec, single-buffer encoding and IPC documentation (GitHub #224–#226).
#[cfg(test)]
mod protocol_codec_contract;

/// Metadata-only template listing in `soos-enroll list` and the GUI (GitHub #235, EFL).
#[cfg(test)]
mod enroll_list_metadata_contract;

/// PAM handle-guard removal and fault-injection ordering (GitHub #220, PHS4, PHS11).
#[cfg(test)]
mod pam_handle_guard_removal_contract;

/// Daemon documentation versus code (GitHub #201, #205, #206).
#[cfg(test)]
mod daemon_docs_contract;

/// Onboarding commands and packaging metadata (GitHub #207, #210).
#[cfg(all(test, unix))]
mod onboarding_packaging_contract;

/// Installer distro templates, model download hardening and first-start guards
/// (GitHub #208, #209, #211).
#[cfg(all(test, unix))]
mod installer_templates_contract;

/// Repository hygiene and documentation-drift contract (GitHub #238, #239, #240).
#[cfg(all(test, unix))]
mod maintainer_hygiene_contract;

/// Shared test-fixture crate contract (GitHub #241, TCI-10).
#[cfg(test)]
mod fixtures_contract;

/// Hardened production-code lexing and PAM panic / async-runtime checks (GitHub #242, TCI-11).
#[cfg(test)]
mod lexing_contract;

/// End-to-end contract of `scripts/candid_review.sh` (GitHub #242, TCI-11).
#[cfg(all(test, unix))]
mod candid_review_contract;

/// Packaging, GDM timeout and PAM camera follow-ups (GitHub #281, rows QFU1–QFU8).
#[cfg(all(test, unix))]
mod quality_followups;

/// Pinned Rust toolchain in rust-toolchain.toml and the sandbox Dockerfiles (rows TCP1–TCP3).
#[cfg(test)]
mod toolchain_pin_contract;

/// Project licence AGPL-3.0-or-later: workspace metadata, LICENSE file, README (rows LIC1–LIC3).
#[cfg(test)]
mod licence_contract;

/// Attested inference path: verified in-memory model bytes, explicit SCRFD score activation,
/// legacy 4-model artefacts removed (GitHub #246, #247, #249).
#[cfg(test)]
mod vision_attestation_contract;

/// Vision threshold single-source and vision documentation invariants (GitHub #215, #250, #251).
#[cfg(test)]
mod vision_threshold_contract;

/// ORT-owned output tensors are wiped in place (GitHub #255).
#[cfg(test)]
mod ort_output_zeroize_contract;

/// Fail-closed PAM UID resolution, `uid=` / PAM_USER match and the 2026-10-02 PAM review
/// follow-ups (GitHub #300, #302, #311, rows PUR13–PUR20).
#[cfg(test)]
mod pam_uid_resolution_contract;

/// PAM module hygiene: panic hook chaining, protocol predicates, config warnings
/// (GitHub #263, #264, #265, rows PHY1–PHY9).
#[cfg(test)]
mod pam_hygiene_contract;

/// Encrypted stores write only AES-GCM AAD-bound payloads (GitHub #266, rows SAD1–SAD6).
#[cfg(test)]
mod storage_aad_contract;

/// Verified, pinned rustup bootstrap for hosts and sandbox images (GitHub #260, rows IRP1–IRP5).
#[cfg(all(test, unix))]
mod rustup_bootstrap_contract;

/// `soos-daemon.service` start conditions evaluated by systemd (GitHub #211, rows IRP6–IRP7).
#[cfg(all(test, unix))]
mod unit_start_guard_contract;

/// `download_models.sh` expected model sizes from the manifest (GitHub #269, rows VMX1–VMX3).
#[cfg(all(test, unix))]
mod model_download_size_contract;

/// The real-face LFW evaluation harness is ignored, env-gated and keeps its data outside the
/// repository (GitHub #278, row EVR6).
#[cfg(all(test, unix))]
mod embedding_evaluation_contract;

/// Camera diagnostics are metadata-only and built on the shared resolver (GitHub #256).
#[cfg(test)]
mod camera_diagnostics_contract;

/// The SFace embedding switch: the retired ArcFace attestation is read by no runtime crate,
/// `download_models.sh` reports unattested model files, and the docs state the shipped model
/// and threshold (GitHub #278, rows SFC12, SFC16, SFC17).
#[cfg(all(test, unix))]
mod embedding_model_docs_contract;

/// SFace switch follow-ups: the biometric-store CRUD example builds a template of the shipped
/// model (GitHub #298, row SGF4).
#[cfg(test)]
mod sface_followups_contract;

/// Release artifacts are always rebuilt by the Docker/distro harnesses and the candid
/// fingerprint ignores both review-report singletons (GitHub #244, #267; rows QFX1–QFX5).
#[cfg(all(test, unix))]
mod artifact_freshness_contract;

/// The Fedora deployment job builds its RPM once and the package harness reuses it only under
/// an explicit `--skip-build` (GitHub #789 C2; rows CIF1–CIF5).
#[cfg(all(test, unix))]
mod ci_fedora_single_build_contract;

/// The rustup bootstrap never edits shell profiles and documents its digest bump procedure
/// (GitHub #287, rows SMI7–SMI9).
#[cfg(all(test, unix))]
mod rustup_path_contract;

/// Non-blocking follow-ups from the P2 batch reviews (GitHub #285, rows RFX1–RFX12).
#[cfg(all(test, unix))]
mod review_followups_contract;

/// Camera / vision follow-ups: v4l panic guard, supervisor hints, zeroizing embedding copy,
/// informational install-time camera report (GitHub #287, rows CVF1–CVF8).
#[cfg(all(test, unix))]
mod camera_vision_followups_contract;

/// Camera ownership wording: no sole-ownership claim on `/dev/video*`, scoped rule in
/// AGENTS.md and ARCHITECTURE, ADR, DAEMON doc, busy resume warning (GitHub #565, rows
/// COW1-COW4, COW8).
#[cfg(test)]
mod camera_ownership_contract;

/// Camera alias lookup of plain capture nodes, silent caught `v4l` panics and guarded stream
/// teardown (GitHub #289, rows CAG1–CAG5).
#[cfg(all(test, unix))]
mod camera_alias_guard_contract;

/// Capture-backend seam below the V4L2 supervisor (GitHub #198, rows CCB11–CCB12).
#[cfg(all(test, unix))]
mod capture_backend_contract;

/// `daemon.toml` `O_PATH` open, `v4l` hook filter re-installation and 32-bit clock conversions
/// (GitHub #291, rows CDF1, CDF3–CDF5).
#[cfg(all(test, unix))]
mod config_open_diagnostics_contract;

/// Diagnostics parity (`test-pam` nonce binding, GUI response freshness) and the shared
/// `daemon.toml` camera reader (GitHub #289, rows DGP1–DGP9).
#[cfg(all(test, unix))]
mod diagnostics_parity_contract;

/// PAM response expiry enforcement and protocol follow-ups (GitHub #287, rows PRE6–PRE9).
#[cfg(all(test, unix))]
mod pam_response_expiry_contract;

/// `soos-daemon.service` driven by a real systemd PID 1 in Docker: the harness exists, is
/// wired in CI and asserts condition failed, start-limit-hit and READY ordering (GitHub #211,
/// rows IRP8, SUA1–SUA6).
#[cfg(all(test, unix))]
mod systemd_unit_acceptance_contract;

/// Packaging ownership, Docker workspace isolation and the Arch PAM stack (GitHub #301, #308,
/// #309, #316; rows POA1–POA12).
#[cfg(all(test, unix))]
mod packaging_ownership_contract;

/// Second PAD model (4.0x MiniFASNetV1SE) attested in `models/optional_models.toml` but
/// disabled by default; `download_models.sh --with-optional` (GitHub #212, rows PVA1–PVA4).
#[cfg(all(test, unix))]
mod pad_second_model_attestation_contract;

/// GUI / camera / vision review fixes of 2026-10-02: manifest layouts, zeroizing face buffers,
/// guarded V4L2 open, absolute privileged program paths (GitHub #313, #314; rows GCV10, GCV11,
/// GCV14, GCV19).
#[cfg(all(test, unix))]
mod gcv_review_contract;

/// Review follow-ups of 2026-10-02 (GitHub #318): Arch face login through faillock `authsucc`,
/// `Dockerfile.systemd` digest pin, cached and retried ONNX Runtime download, `soos-gui`
/// program paths derived from the install prefix (rows AFC1–AFC8).
#[cfg(all(test, unix))]
mod arch_faillock_ci_contract;

/// Presence auto-unlock of locked local sessions through logind (GitHub #323, spec C1–C9;
/// rows PAU2, PAU10, PAU11, PAU16, PAU17, PAU19, PAU20, PAU29).
#[cfg(all(test, unix))]
mod presence_unlock_contract;

/// Presence auto-unlock review follow-ups (GitHub #325; rows PFU2, PFU3, PFU4, PFU6).
#[cfg(all(test, unix))]
mod presence_followups_contract;

/// Upgrade path of local installs: `install.sh` re-run restarts an active daemon, the `.deb`
/// `postinst` keeps an administrator's disabled PAM profile, Docker upgrade cases and the
/// documented procedure (GitHub #327; rows UPG1–UPG9).
#[cfg(all(test, unix))]
mod upgrade_procedure_contract;

/// Install readiness health poll, foreign-owned build directory preflight and the
/// presence-only wake settle (GitHub #329; rows IWP1–IWP7, IWP11, IWP13).
#[cfg(all(test, unix))]
mod install_presence_warmup_contract;

/// Build preflight read-only files and unreadable subtree, readiness helper bound and
/// stderr, relative `CARGO_TARGET_DIR`, presence-only stream settle, physical procedure and
/// GDM shared-rule documentation (GitHub #331; rows IGF1–IGF5, IGF9, IGF10, IGF12, IGF13, IGF19).
#[cfg(all(test, unix))]
mod install_gdm_followups_contract;

/// GDM file single-descriptor read, readiness helper `%q` timeout line, `READY=1` send time
/// ordering of the systemd harness, bounded clamp-test retry and documentation
/// (GitHub #333; rows GHF2, GHF6–GHF9).
#[cfg(all(test, unix))]
mod gdm_hardening_flaky_tests_contract;

/// Remote companion `soos-remote`: leaf crate, Unix socket only, no unlock literal, bus
/// rules of the presence worker, user unit and installer hygiene, web assets, documentation
/// (GitHub #339; spec §8 RMC-S1–RMC-S11 plus R3-2; rows RMC*).
#[cfg(all(test, unix))]
mod remote_companion_contract;

/// Tailscale Funnel access and in-house passkey authentication of `soos-remote` (ADR
/// 2026-10-06; spec AI/architect_spec_remote_passkey_funnel.md §10.8 RMC-S13–RMC-S21;
/// row RMC39).
#[cfg(all(test, unix))]
mod remote_passkey_contract;

/// Failed-password alerts of `soos-remote` from the system journal (ADR 2026-10-06; spec
/// AI/architect_spec_remote_auth_alerts.md §12.8 RMC-S24–RMC-S31; rows RMC45–RMC58).
#[cfg(all(test, unix))]
mod remote_alerts_contract;

/// Web Push notifications of `soos-remote` through the separate `soos-push-sender` unit (ADR
/// 2026-10-06; spec AI/architect_spec_remote_web_push.md §12.9 RMC-S32–RMC-S42; rows
/// RMC60–RMC74).
#[cfg(all(test, unix))]
mod remote_push_contract;

/// soos brand applied to the `soos-remote` web app: tokens equal to the GUI theme, palette-only
/// colors, light and dark roles, WCAG AA contrast, kept ids and labels, wordmark, icons (ADR
/// 2026-10-06; spec AI/architect_spec_remote_brand.md §9 tests 63–74; rows RMC76–RMC87).
#[cfg(all(test, unix))]
mod remote_brand_contract;

/// The SOOS logo is one welded shape everywhere (owner decision of 2026-12-26; spec
/// AI/architect_spec_logo_single_shape.md; rows LOG1–LOG3).
#[cfg(test)]
mod brand_logo_contract;

/// Live PC battery level in the `soos-remote` web app: read-only bounded sysfs reader, single
/// `/sys` source, page line fed only by `event: battery`, documentation, no new dependency,
/// bounded runtime shutdown (GitHub #346, ADR 2026-10-07; spec
/// AI/architect_spec_remote_battery.md §10.5 tests 32-37 and §10.6 test 39; rows RBS6, RBS7,
/// RBS11).
#[cfg(all(test, unix))]
mod remote_battery_contract;
/// Live camera view of `soos-remote` through the daemon preview channel: dependencies, IJG
/// exception, no logging or recording, redacted types, page reader, daemon `remote_view` gate,
/// documentation and installer (ADR 2026-10-07; spec AI/architect_spec_remote_live_camera.md
/// §13.8 tests 50–59 RLC-S1–RLC-S10; rows RLC2, RLC3, RLC10, RLC13, RLC15).
#[cfg(all(test, unix))]
mod remote_camera_contract;

/// Android support for the `soos-remote` phone companion and Web Push: notification options,
/// bounded `pushsubscriptionchange` re-subscription, installable manifest and PNG icons, new
/// routed assets under the unchanged CSP, platform-neutral text, kept unknown-key
/// subscriptions, exhaustive push service classification, documentation (GitHub #349, ADR
/// 2026-10-09; spec AI/architect_spec_remote_android.md §11.1 RAN-S1–RAN-S10; rows RAN1–RAN11).
#[cfg(all(test, unix))]
mod remote_android_contract;

/// soos-remote security hardening (security review of 2026-10-12, ADR "[2026-10-12]
/// soos-remote Security Hardening"; spec AI/architect_spec_remote_security_hardening.md
/// §11.1; rows RSH1, RSH3, RSH5-RSH7, RSH9, RSH10, RSH12-RSH17).
#[cfg(all(test, unix))]
mod remote_security_hardening_contract;

/// Direct biometric prompt of `soos-remote` on Android: discoverable sign-in, named
/// credentials on the authenticated unlock and camera ceremonies only, platform registration
/// with stored transports, documentation (GitHub #354 sub-issue 1, ADR 2026-10-12 "Named
/// Credentials on Authenticated Passkey Ceremonies of `soos-remote`"; spec
/// AI/architect_spec_remote_direct_biometric.md §8.1; rows RDB3-RDB6, RDB9).
#[cfg(all(test, unix))]
mod remote_direct_biometric_contract;

/// Opt-in polkit Wi-Fi lock and `soos-admin network-lock` (GitHub #365; ADR "[2026-10-13]
/// Opt-In polkit Wi-Fi Lock and `soos-admin network-lock`"; rows NLK1-NLK3, NLK9-NLK11).
#[cfg(all(test, unix))]
mod network_lock_contract;

/// UVC extension-unit IR emitter control and strobe classification: one documented `unsafe`
/// ioctl site in `soos-camera-v4l`, read-only probe, no payload in logs, `soos-frame`
/// untouched, mocks behind `mock-camera` (GitHub #378, PR 1 of #353; spec
/// AI/architect_spec_ir_emitter_control.md; rows IRA22-IRA24).
#[cfg(all(test, unix))]
mod ir_emitter_contract;

/// Active-illumination on/off differential liveness cues: zero-I/O, silent `ir_active.rs`,
/// `Zeroizing` crop copies, veto-only result, ADR and docs recorded (GitHub #431, PR 2 of #353;
/// spec AI/architect_spec_ir_active_cues.md; row IRA35).
#[cfg(all(test, unix))]
mod ir_active_contract;

/// Colour cameras only: the `infrared-lab` developer feature never reaches a shipped build, and the
/// two barriers stay in place (spec AI/architect_spec_colour_camera_only.md; rows CCO17-CCO18).
#[cfg(all(test, unix))]
mod colour_camera_contract;

/// Browser capability detection and graceful degradation of the `soos-remote` web app: one pure
/// probe, guarded browser APIs, passkey/push/camera/status degradation with fixed texts, no
/// User-Agent logic, CSS fallbacks, unchanged network surface, documentation (GitHub #366, PR 1
/// of #355, ADR 2026-10-13 "Browser Support Policy for the `soos-remote` Web App"; spec
/// AI/architect_spec_remote_cross_browser.md §8, §14; rows RXB1-RXB11).
#[cfg(all(test, unix))]
mod remote_cross_browser_contract;

/// Portable shared crates for the macOS crates of this repository (`crates/macos-*`, ADR
/// 2026-12-01 "macOS Port in This Repository", rows MSR1-MSR4): dependency guard over the
/// resolved graph, pure `soos-frame`, camera-v4l re-exports, non-required SHA-pinned macOS job,
/// advisory check of `pr_loop.sh`, ADR and bootstrap documentation (GitHub #360 / #367, ADR
/// 2026-10-13 "macOS Port in a Separate Repository"; spec
/// AI/architect_spec_macos_port_foundation.md; rows MAC1-MAC6).
#[cfg(all(test, unix))]
mod portable_crates_contract;

/// Motion specification of `soos-gui` and `soos-remote`: ADR, token table, spring and easing
/// mathematics (overshoot at most 4 %), self-contained on-brand HTML prototype, reduced-motion
/// sources and budgets, documentation pointers (GitHub #377 = PR 1 of #358, ADR 2026-10-13
/// "Motion System for soos-gui and soos-remote"; spec AI/architect_spec_ui_motion.md §8; rows
/// UIM1-UIM6).
#[cfg(test)]
mod ui_motion_spec_contract;

/// Read-only lock-screen state channel: coarse `LockStateResponse`, three owner-approved
/// states, non-biometric daemon snapshot, shared board, PAM untouched, fuzz coverage
/// (GitHub #380, PR 1 of #352; rows LKS14–LKS16).
#[cfg(test)]
mod lock_state_contract;

/// Lock-screen adapters: forbid-unsafe roots, no panic/print path, dependency allow-lists, no
/// seat binding, private coordination file, brand and motion mirrors, hyprlock snippet cadence,
/// documentation and ADR (GitHub #401, PR 2 of #352; ADR 2026-10-15 "Lock-Screen Adapters for
/// swaylock-plugin and hyprlock"; spec AI/architect_spec_lockscreen_adapters.md; rows LKA11,
/// LKA12).
#[cfg(all(test, unix))]
mod lockscreen_adapters_contract;

/// GNOME Shell lock-screen extension: metadata session modes and versions, ESM shape, no unlock
/// path or input signal, subprocess without a shell, three states and fields with bounded lines,
/// `disable()` cleanup and guarded callbacks, kill switch, reduced motion, brand and motion
/// mirrors, untouched PAM/daemon/protocol, documentation (GitHub #405, PR 4 of #352; ADR
/// 2026-10-17 "GNOME Shell Lock-Screen Extension"; spec AI/architect_spec_lockscreen_gnome.md;
/// rows LKG1-LKG8).
#[cfg(all(test, unix))]
mod lockscreen_gnome_contract;

#[cfg(test)]
/// The three GNOME lock-screen designs and their setting (GitHub #924; ADR 2026-12-26 "Three
/// Lock-Screen Designs on GNOME"; spec AI/architect_spec_gnome_lock_designs.md; rows LKD1-LKD10).
mod lockscreen_gnome_designs_contract;

#[cfg(test)]
/// The lock-screen designs outside GNOME (GitHub #1008; ADR 2026-12-26 "The Three Lock-Screen
/// Designs on Every Supported Locker"; rows LDE2-LDE8, LDE10-LDE12).
mod lock_designs_contract;

/// KDE Plasma 6 lock-screen adapter (a `Plasma/Wallpaper` package): metadata and file set,
/// crash-guard root file, no unlock path or input, one Plasma5Support executable source with a
/// fixed command, closed output vocabulary and three states, kill switch, reduced motion, no
/// logging, brand, motion and layout mirrors, QML check script, untouched PAM/daemon/protocol,
/// documentation (GitHub #352 item 5; ADR 2026-12-18 "KDE Plasma 6 Lock-Screen Adapter as a
/// Wallpaper Plugin"; rows LKK1-LKK9).
#[cfg(all(test, unix))]
mod lockscreen_kde_contract;

/// Offline history and back-online push of `soos-remote`: RC-1 kept, read-only bus (four
/// `Properties.Get` reads, no match, no mutating method), no network identifier anywhere,
/// enum-only notice, page card and service worker tag, documentation (GitHub #376, tier 1 of
/// #359 Part B, ADR 2026-10-13 "Offline History and Back-Online Push Notifications in
/// `soos-remote`"; spec AI/architect_spec_remote_offline_alerts.md §7, §10.6; rows ROA1, ROA2,
/// ROA6, ROA9-ROA11).
#[cfg(all(test, unix))]
mod remote_offline_contract;

/// One-command setup `scripts/setup.sh` core: strict bash, package lists only from
/// `check_build_deps.sh`, no PAM/Tailscale/remote action, bounded state file, `--help`,
/// `--dry-run` without any write, detection, privilege flow, local-seat enrollment, idempotence,
/// rollback and exit codes, run without root against a fake root and stub commands (GitHub
/// #372, PR 1 of #362; ADR 2026-10-13 "One-Command Setup `scripts/setup.sh` and Default-On
/// Installer Profile"; spec AI/architect_spec_one_command_install.md; rows SET1-SET18).
#[cfg(all(test, unix))]
mod setup_contract;

/// One-command setup `scripts/setup.sh`, user phase: the phone companion profile written with
/// the owner's default-on features, an explicit `false` kept, prerequisites cascaded, the daemon
/// `[preview]` section created only when `daemon.toml` is absent, the companion installed and
/// started as the user (never root), only `tailscale version` run, companion rollback with exit
/// 5, and the `install_remote.sh` `CARGO_TARGET_DIR` fix (GitHub #400, PR 2 of #362; ADR
/// 2026-10-15 "Setup User Phase: Phone Companion Profile With Default-On Features"; spec
/// AI/architect_spec_setup_user_phase.md; rows SET20-SET39).
#[cfg(all(test, unix))]
mod setup_user_phase_contract;

#[cfg(all(test, unix))]
mod setup_tailscale_daemon_contract;

/// Additive static scanners for `scripts/setup.sh`: a quote-, substitution- and
/// here-document-aware lexer that joins continuation lines, so a daemon `systemctl` call split
/// with a backslash, a Tailscale command by absolute path or quoted name inside a substitution,
/// and a Tailscale command held in a variable are caught (GitHub #459, part of #362; follow-up
/// of the reviews of PR #440 and PR #456; rows SCN1-SCN5; SET40 and SET41 unchanged).
#[cfg(all(test, unix))]
mod setup_scanner_contract;

/// One-command setup, PR A of the owner decisions of 2026-10-23 (GitHub #362; spec
/// AI/architect_spec_one_command_setup.md §5, §6, §19; ADR 2026-10-23 "One Command Without
/// Manual Steps", part 1; rows SDP1-SDP26): the `companion` and `android` package groups, the
/// scoped `REQUIRED_TOOLS` table and its lexer-based coverage check, the preflight of every
/// requested group before the build, the `remote.toml.bak-<UTC>` backup of a user-written
/// `remote.toml`, the trailing `[android]` table of the managed grammar, the Docker package
/// matrix, and the push sender `--prefix` drop-in follow-ups of PR #473.
#[cfg(all(test, unix))]
mod setup_deps_contract;

/// One-command setup, PR B of the owner decisions of 2026-10-23 (GitHub #362 and #707; spec
/// AI/architect_spec_one_command_setup.md §7, §19; ADR 2026-12-18 "Setup Exposes the Phone
/// Companion Through Tailscale"; rows STX1-STX24): `scripts/setup_exposure.sh`, the only file of
/// the setup chain that changes Tailscale (install, sign-in, serve, funnel, one reconnection of a
/// stuck Funnel) or reaches the network (Tailscale's name servers and the public ingress).
#[cfg(all(test, unix))]
mod setup_exposure_contract;

/// The push sender as a sandboxed system service: exact `soos-push-sender@.socket` and
/// `soos-push-sender@.service` template units (`DynamicUser=yes`, socket-activated, instance =
/// the desktop uid), their protocol constants, the system-instance dispatch of `main.rs`,
/// `install.sh`/`uninstall.sh`/RPM staging and documentation (owner hardware report of
/// 2026-10-23, `226/NAMESPACE` on Ubuntu 24.04; ADR 2026-10-23 "Push Sender as a Sandboxed
/// System Service"; spec AI/architect_spec_push_sender_system_service.md; rows PSS1, PSS2,
/// PSS9, PSS11, PSS13).
#[cfg(all(test, unix))]
mod push_sender_system_contract;

/// Distribution build against the system ONNX Runtime: feature tables, MSRV, resolved feature
/// graphs, daemon CPU execution provider check order, offline Arch CI job, PAM isolation and
/// documentation (GitHub #375, PR 1 of #361, ADR 2026-10-13 "Distribution Builds: System ONNX
/// Runtime"; spec AI/architect_spec_system_onnxruntime.md; rows SORT-S1 to SORT-S7).
#[cfg(all(test, unix))]
mod system_onnxruntime_contract;

/// Release dry run: reproducible source and vendor tarballs, vendored crate set equal to
/// Cargo.lock by package checksum, version from [workspace.package], offline build harness and
/// no publish, sign, tag or upload step (GitHub #444, part of #361, ADR 2026-10-18 "Release Dry
/// Run Publishes Nothing"; spec AI/architect_spec_release_dry_run.md; rows RDR1-RDR6,
/// RDR-S1-RDR-S8).
#[cfg(all(test, unix))]
mod release_dry_run_contract;

/// README assets: every README image resolves under `Docs/assets/` with alt text, every asset
/// is listed in `Docs/assets/MANIFEST.toml` with a known generator and a matching SHA-256,
/// size budget, no metadata or animation, dev-only and hardware-free capture tooling (GitHub
/// #381, PR 1 of #356; ADR 2026-10-13 "README Assets Are Generated From Synthetic Data, Never
/// Hand-Edited"; spec AI/architect_spec_readme_capture.md; rows RAC10-RAC16).
#[cfg(all(test, unix))]
mod readme_assets_contract;

/// README landing page: every relative link resolves, at most 6 real badges and no release
/// badge without a tag, no overstated wording, required sections in order with a Mermaid
/// diagram, security section with the password fallback, kill switch and PAD caveat, cited
/// comparison, companion wording tied to the setup defaults (GitHub #408, PR 2 of #356; ADR
/// 2026-10-17 "README Restructure as a Product Landing Page"; spec
/// AI/architect_spec_readme_redesign.md; rows RDM1-RDM8, RDM10-RDM13).
#[cfg(all(test, unix))]
mod readme_contract;

/// Companion off-switch and opt-in wording tied to the setup defaults: `setup.sh` never says
/// every feature has a `soos-gui` switch (none exists for `password_alerts`), the docs no
/// longer call setup-enabled keys opt-in, and the README names every switch (GitHub #423,
/// part of #362; spec AI/architect_spec_companion_wording.md; rows CWD1-CWD5).
#[cfg(all(test, unix))]
mod companion_wording_contract;

/// Android app as a Trusted Web Activity shell plus the heartbeat module: manifest permissions
/// and components, no forbidden dependency, no secret file, release build type not debuggable,
/// at most four small Kotlin sources, Digital Asset Links `handle_all_urls`, no
/// `android:apk-key-hash` login origin left in `soos-remote` (GitHub #735, PR 2; ADR 2026-12-11
/// "Android App as a Trusted Web Activity Shell With a One-QR Install"; spec
/// AI/architect_spec_android_twa.md; rows ATW2-ATW5). Replaces the retired native-app contracts
/// (ANA*, AHB*, AAF*, ATR*; ADR item 6).
#[cfg(all(test, unix))]
mod android_twa_contract;

/// CI signing of the release APK (GitHub #735, owner decision of 2026-12-13; rows ATW10-ATW11):
/// the `android-apk` job of `release.yml` runs only on the owner's tag push, builds like
/// `android.yml`, keeps the keystore in `$RUNNER_TEMP` and removes it in `always()`, checks the
/// signer against the built-in fingerprint before the upload, never echoes a secret, and skips
/// with a notice when the secrets are missing; `scripts/android_release_fingerprint.sh`.
#[cfg(all(test, unix))]
mod android_release_signing_contract;

/// Android proximity token (GitHub #682 phone side, ADR 2026-12-12 "Android Proximity Token
/// Service", rows PXA1-PXA6): Kotlin UUIDs equal `gatt.rs`, manifest permissions exactly the APK
/// allowlist, a non-exported `connectedDevice` service started only by the owner, the GATT,
/// advertising and Keystore rules, nothing logged, docs.
#[cfg(all(test, unix))]
mod android_proximity_contract;

/// Phone side of tap to unlock (GitHub #684, ADR 2026-12-19 "Proximity Tap Unlock: Signed
/// Challenge From the Paired Phone" amendment of 2026-12-20, rows PTA1-PTA10): Kotlin constants
/// equal `soos-proximity`, the shared JVM/daemon vector, the per-use-authenticated v2 key, GATT
/// routing, signing only after the tap and a successful `BiometricPrompt`, docs.
#[cfg(all(test, unix))]
mod android_tap_unlock_contract;

/// Phone findings of the first real-hardware run of the tap unlock (GitHub #913, THF5–THF10): the
/// transparent tap screen, the token's resume after an update or a reboot, the one receiver and
/// one steady notification per PC.
#[cfg(all(test, unix))]
mod android_tap_findings_contract;

/// Pairing scan of the Android app (GitHub #899, ADR 2026-12-11 "Android App as a Trusted Web
/// Activity Shell With a One-QR Install" amendment of 2026-12-22, rows PPF4-PPF12): one `CAMERA`
/// permission, an unexported camera2 scan screen that keeps no frame, QR codes only through the
/// pinned ZXing core, the enrollment code carried once from memory, fixed texts, docs.
#[cfg(all(test, unix))]
mod android_pairing_scan_contract;

/// `#enroll=` landing of the `soos-remote` web app (GitHub #899, rows PPF1-PPF3 and PPF12): one
/// pairing card with the single intent link on every landing, the Funnel line only over Funnel,
/// nothing stored or sent, no passkey prompt.
#[cfg(test)]
mod remote_pairing_landing_contract;

/// Phone onboarding tour of the `soos-remote` web app: the single marked `localStorage` block
/// (one key `soos-remote-tour-v1`, one fixed value, every access in one `try`/`catch`), no
/// other storage API, fixed English text with the `soos-gui` wording, no data read, no request
/// and no switch from the tour, first run, replay and links, brand and motion tokens,
/// documentation (GitHub #414, PR 2 of #363; owner decision of 2026-10-17 on #363; ADR
/// 2026-10-17 "Phone Onboarding Tour in the `soos-remote` Web App and Its Single Storage
/// Exception"; spec AI/architect_spec_phone_onboarding_tour.md; rows PTR1-PTR10, PTR11 being the owner's
/// manual phone check).
#[cfg(all(test, unix))]
mod remote_tour_contract;

/// Find-my-PC ring of `soos-remote` (GitHub #678, architect spec
/// `AI/architect_spec_remote_ring.md`, matrix RNG1 to RNG15), grouped by theme in its own module
/// and runnable with the filter `remote_ring_contract`.
#[cfg(test)]
mod remote_ring_contract;

/// Installer opt-in of the lock-screen adapters: `install.sh` stages `soos-lockstatus`,
/// `soos-lock-widget` (optional artifacts), the GNOME Shell system extension and the hyprlock
/// snippet with rollback, `uninstall.sh` removes them without following links, `setup.sh`
/// `--lock-widget on|off` (default on, kill switch), read-only locker detection, the GNOME
/// enable only as the session owner from a local GNOME seat, printed swaylock-plugin and
/// hyprlock lines, packages and documentation (GitHub #432, PR 6 of #352; ADR 2026-10-18
/// "Installer Opt-In of the Lock-Screen Adapters and the Shipped Widget Build"; spec
/// AI/architect_spec_lockscreen_installer.md; rows LKI1-LKI10, LKI11 and LKI12 being the
/// owner's hardware checks).
#[cfg(all(test, unix))]
mod lockscreen_installer_contract;

/// Web motion system of the `soos-remote` app: tokens and the gated spring in `:root`, token-only
/// timing values, compositor and colour transitions only, keyframes and loops, the single
/// reduced-motion block, brand kept, `@starting-style` entries, class-only `app.js` hooks with one
/// guarded `startViewTransition`, security truth first, the pending star bound to the request
/// flags, the first-render list stagger and the unchanged CSP, assets, ids and labels (GitHub
/// #433, PR 2 of #358; ADR 2026-10-13 "Motion System for soos-gui and soos-remote";
/// `Docs/UI_MOTION.md` §6; tester contract `AI/tester_contract_motion.md` Part B.1; spec
/// AI/architect_spec_remote_motion.md; rows UIM8, RMO1-RMO12, RMO13 being the owner's device check).
#[cfg(all(test, unix))]
mod remote_motion_contract;

/// Playwright cross-engine bench of the `soos-remote` web app: pinned toolchain (exact
/// `@playwright/test`, integrity-hashed lockfile without install script, official image by
/// digest, `npm ci --ignore-scripts`, offline test run), a separate advisory workflow outside
/// `CI Success` and `ADVISORY_CHECKS`, specs covering the RXB behaviours on Chromium, Firefox and
/// WebKit against the loopback fixture server only, dev-only scope and documentation (GitHub
/// #464, PR 2 of #355; amendment of 2026-10-21 to ADR 2026-10-13 "Browser Support Policy for
/// the `soos-remote` Web App"; rows RPW1-RPW9).
#[cfg(all(test, unix))]
mod remote_playwright_contract;

/// `soos-gui` motion system: zbus and Tokio confined to the read-only XDG portal reader thread
/// (`Settings.ReadOne` / `Read` on `org.freedesktop.portal.Desktop` only, no object server, name
/// or match rule), the manifest lines, the portal value never logged, and the security
/// guideline naming the exception (GitHub #438 = PR 3 of #358; ADR 2026-10-13 "Motion System
/// for soos-gui and soos-remote" item (6); spec AI/architect_spec_gui_motion.md; rows GMO15-GMO19).
#[cfg(all(test, unix))]
mod gui_motion_contract;

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Architectural invariant test runner utilizes direct assertions, panics, and indexing"
)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    /// Locates the Cargo workspace root by traversing up to Cargo.toml
    fn workspace_root() -> PathBuf {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        manifest_dir
            .parent()
            .and_then(|p| p.parent())
            .expect("Unable to locate workspace root directory")
            .to_path_buf()
    }

    /// Invariant 1 — #![forbid(unsafe_code)] mandatory in all business crates
    #[test]
    fn test_business_crates_forbid_unsafe_code() {
        let root = workspace_root();
        let business_crates = [
            "protocol",
            "policy",
            "vision",
            "inference-ort",
            "biometric-store",
            "evidence-store",
            "enrollment-cli",
            "admin-cli",
            "gui",
            // GitHub #920: what the desktop app reads and changes, without drawing.
            "gui-onboarding",
            // GitHub #920: the catalogue of the Settings page of the desktop app.
            "settings",
            "remote",
            "push-protocol",
            "push-sender",
            "frame",
            "lockstatus",
            "lock-widget",
            "ring",
            "brand-reveal",
            // GitHub #743: the intruder alarm machine.
            "intruder",
            // GitHub #680: the presence intent gesture machine.
            "intent",
            // GitHub #680: the in-memory TFLite to ONNX converter of the eye-state model.
            "tflite-onnx",
            // GitHub #671 PR 1: the web cryptography extracted from soos-remote.
            "web-crypto",
            // GitHub #682: the BLE proximity token logic.
            "proximity",
            // GitHub #707: the setup wizard engine and its soos-setup driver.
            "setup-tui",
            // GitHub #832 PR 2: soos-cli, the terminal entry point.
            "cli",
            // GitHub #671 PR 2: the JPEG path of the live camera view.
            "preview-jpeg",
            // GitHub #671 PR 3: the HTTP framing extracted from soos-remote.
            "companion-http",
            // GitHub #671 PR 4: the power-supply reader extracted from soos-remote.
            "power-supply",
            // GitHub #671 PR 5: the admission logic extracted from soos-daemon.
            "admission",
            // GitHub #671 PR 8: the owner-checked state files of soos-remote.
            "companion-state",
            // GitHub #671 PR 9: the failed-password alerts of soos-remote.
            "password-alerts",
            // GitHub #671 PR 10: the presence state extracted from soos-daemon.
            "presence-core",
            // GitHub #671: the tokio-free Web Push domain of soos-remote.
            "push-core",
            // GitHub #671: the owner credentials of soos-remote (passkey store, passkey-set
            // watch, enrolment code file, web sessions).
            "companion-credentials",
            // GitHub #671: the request identity of soos-remote (host, identity and Funnel
            // checks, Tailscale login, challenge store).
            "companion-identity",
            // GitHub #671: the fixed-text audit lines of soos-remote.
            "companion-audit",
            // GitHub #743 part 3: the intruder alarm lights through OpenRGB.
            "lights",
            // GitHub #679: locate the PC on request (redacted fix, gate, GeoClue2 adapter).
            "locate",
            // GitHub #671 (owner decision of 2026-12-19 on LOC-S1): the I/O-free locate types.
            "locate-types",
            // GitHub #817: the physical security key logic and its adapter (32 -> 34).
            "hwkey",
            "hwkey-adapter",
            "ctap-pin",
            // GitHub #682: the BlueZ bonding client of `soos-admin proximity pair` (34 -> 35).
            "bluez-pairing",
            // GitHub #743 Part 5: the UPower keyboard backlight client of soos-lights (36 -> 37).
            "kbd-backlight",
            // GitHub #840: the opt-in setting of the lock-screen eyes (37 -> 38).
            "lock-eyes",
            // GitHub #819: the pure DSP of the experimental ultrasonic sonar (40 -> 41).
            "sonar",
            // GitHub #819 PR 2: the user-level audio helper of the sonar (41 -> 42).
            "sonar-helper",
            // GitHub #920: the pure drawings of the desktop interface.
            "scene",
            // GitHub #921: the in-memory history of locks and unlocks of the phone page.
            "activity",
        ];

        for crate_name in business_crates {
            let lib_path = root
                .join("crates")
                .join(crate_name)
                .join("src")
                .join("lib.rs");
            if lib_path.exists() {
                let content = fs::read_to_string(&lib_path)
                    .unwrap_or_else(|e| panic!("Error reading {}: {}", lib_path.display(), e));
                assert!(
                    content.contains("#![forbid(unsafe_code)]"),
                    "INVARIANT VIOLATION: Business crate '{}' in {} MUST declare '#![forbid(unsafe_code)]'!",
                    crate_name,
                    lib_path.display()
                );
            }
        }
    }

    /// Invariant 2 — Zero unwrap() or expect() in PAM module production code
    /// (Fail-closed: fails if crates/pam/src is missing)
    #[test]
    fn test_pam_crate_has_no_unwraps_or_expects_in_production_code() {
        let root = workspace_root();
        let pam_src = root.join("crates").join("pam").join("src");

        assert!(
            pam_src.exists(),
            "STRUCTURE VIOLATION: Required directory '{}' not found!",
            pam_src.display()
        );

        let mut rs_files = Vec::new();
        collect_rs_files(&pam_src, &mut rs_files);
        assert!(
            !rs_files.is_empty(),
            "No .rs source files discovered in '{}'",
            pam_src.display()
        );

        for file in rs_files {
            let content = fs::read_to_string(&file)
                .unwrap_or_else(|e| panic!("Error reading {}: {}", file.display(), e));

            let prod_code = extract_production_code(&content);

            let unwraps: Vec<(usize, &str)> = prod_code
                .lines()
                .enumerate()
                .filter(|(_, line)| {
                    let trimmed = line.trim();
                    !trimmed.starts_with("//")
                        && !trimmed.starts_with("/*")
                        && !trimmed.starts_with('*')
                        && (trimmed.contains(".unwrap()") || trimmed.contains(".expect("))
                })
                .collect();

            assert!(
                unwraps.is_empty(),
                "SECURITY INVARIANT VIOLATION: unwrap() or expect() detected in PAM production code of {}:\n{:#?}",
                file.display(),
                unwraps
            );
        }
    }

    /// Invariant 3 — Absolute prohibition of Tokio runtime in PAM module
    /// (Fail-closed: fails if crates/pam/Cargo.toml is missing)
    #[test]
    fn test_pam_crate_has_no_tokio_dependency() {
        let root = workspace_root();
        let pam_cargo = root.join("crates").join("pam").join("Cargo.toml");

        assert!(
            pam_cargo.exists(),
            "STRUCTURE VIOLATION: Required file '{}' not found!",
            pam_cargo.display()
        );

        let content = fs::read_to_string(&pam_cargo)
            .unwrap_or_else(|e| panic!("Error reading {}: {}", pam_cargo.display(), e));
        assert!(
            !content.contains("tokio"),
            "ARCHITECTURE VIOLATION: The pam_soos crate must NEVER depend on Tokio!"
        );
    }

    /// Invariant 4 — Absolute prohibition of OpenCV across entire workspace
    #[test]
    fn test_no_opencv_in_any_cargo_toml() {
        let root = workspace_root();
        let mut cargo_tomls = Vec::new();
        collect_files_named(&root, "Cargo.toml", &mut cargo_tomls);

        assert!(
            !cargo_tomls.is_empty(),
            "No Cargo.toml files found in project workspace"
        );

        for cargo_file in cargo_tomls {
            let content = fs::read_to_string(&cargo_file)
                .unwrap_or_else(|e| panic!("Error reading {}: {}", cargo_file.display(), e));
            assert!(
                !content.contains("opencv"),
                "ARCHITECTURE VIOLATION: Forbidden reference to 'opencv' in {}!",
                cargo_file.display()
            );
        }
    }

    /// Invariant 5 — Zero password, secret, frame, or embedding fields in Request and Response
    /// (Fail-closed: fails if crates/protocol/src/types.rs is missing)
    #[test]
    fn test_protocol_request_and_response_have_no_sensitive_fields() {
        let root = workspace_root();
        let types_rs = root
            .join("crates")
            .join("protocol")
            .join("src")
            .join("types.rs");

        assert!(
            types_rs.exists(),
            "STRUCTURE VIOLATION: Required file '{}' not found!",
            types_rs.display()
        );

        let content = fs::read_to_string(&types_rs)
            .unwrap_or_else(|e| panic!("Error reading {}: {}", types_rs.display(), e));

        let forbidden_keywords = [
            "password",
            "secret",
            "credential",
            "embedding",
            "frame",
            "image",
        ];

        for struct_keyword in ["struct Request", "struct Response"] {
            let body = extract_struct_body(&content, struct_keyword)
                .unwrap_or_else(|| panic!("Structure '{}' not found in types.rs", struct_keyword));

            for line in body.lines() {
                let trimmed = line.trim();
                if trimmed.starts_with("//")
                    || trimmed.starts_with("/*")
                    || trimmed.starts_with('*')
                    || trimmed.starts_with('#')
                {
                    continue;
                }

                if let Some(colon_idx) = trimmed.find(':') {
                    let field_decl = &trimmed[..colon_idx].to_lowercase();
                    for &forbidden in &forbidden_keywords {
                        let words: Vec<&str> = field_decl.split_whitespace().collect();
                        if let Some(field_name) = words.last() {
                            assert!(
                                !field_name.contains(forbidden),
                                "SECURITY INVARIANT VIOLATION: Struct '{}' contains forbidden field '{}' (declaration: '{}')!",
                                struct_keyword,
                                forbidden,
                                trimmed
                            );
                        }
                    }
                }
            }
        }
    }

    /// Invariant 6 — Absolute prohibition of Nokhwa camera crate across entire workspace
    #[test]
    fn test_no_nokhwa_in_any_cargo_toml() {
        let root = workspace_root();
        let mut cargo_tomls = Vec::new();
        collect_files_named(&root, "Cargo.toml", &mut cargo_tomls);

        assert!(
            !cargo_tomls.is_empty(),
            "No Cargo.toml files found in project workspace"
        );

        for cargo_file in cargo_tomls {
            let content = fs::read_to_string(&cargo_file)
                .unwrap_or_else(|e| panic!("Error reading {}: {}", cargo_file.display(), e));
            assert!(
                !content.contains("nokhwa"),
                "ARCHITECTURE VIOLATION: Forbidden reference to 'nokhwa' in {}!",
                cargo_file.display()
            );
        }
    }

    /// Invariant 7 — Mandatory overflow-checks in both release and dev profiles
    #[test]
    fn test_workspace_cargo_toml_enforces_overflow_checks() {
        let root = workspace_root();
        let root_cargo = root.join("Cargo.toml");
        assert!(
            root_cargo.exists(),
            "STRUCTURE VIOLATION: Root Cargo.toml not found!"
        );

        let content = fs::read_to_string(&root_cargo)
            .unwrap_or_else(|e| panic!("Error reading {}: {}", root_cargo.display(), e));

        assert!(
            content.contains("[profile.release]"),
            "SECURITY VIOLATION: Root Cargo.toml must define [profile.release]!"
        );
        assert!(
            content.contains("overflow-checks = true"),
            "SECURITY VIOLATION: Root Cargo.toml must enforce 'overflow-checks = true'!"
        );
        assert!(
            content.contains("[workspace.lints.clippy]"),
            "SECURITY VIOLATION: Root Cargo.toml must define [workspace.lints.clippy]!"
        );
    }

    /// Invariant 8 — Absolute prohibition of stdout/stderr prints in PAM production code
    #[test]
    fn test_pam_crate_has_no_stdout_or_stderr_prints_in_production_code() {
        let root = workspace_root();
        let pam_src = root.join("crates").join("pam").join("src");
        assert!(
            pam_src.exists(),
            "STRUCTURE VIOLATION: Required directory '{}' not found!",
            pam_src.display()
        );

        let mut rs_files = Vec::new();
        collect_rs_files(&pam_src, &mut rs_files);
        assert!(
            !rs_files.is_empty(),
            "No .rs source files discovered in '{}'",
            pam_src.display()
        );

        for file in rs_files {
            let content = fs::read_to_string(&file)
                .unwrap_or_else(|e| panic!("Error reading {}: {}", file.display(), e));

            let prod_code = extract_production_code(&content);

            let prints: Vec<(usize, &str)> = prod_code
                .lines()
                .enumerate()
                .filter(|(_, line)| {
                    let trimmed = line.trim();
                    !trimmed.starts_with("//")
                        && !trimmed.starts_with("/*")
                        && !trimmed.starts_with('*')
                        && (trimmed.contains("println!(")
                            || trimmed.contains("eprintln!(")
                            || trimmed.contains("print!(")
                            || trimmed.contains("eprint!(")
                            || trimmed.contains("dbg!("))
                })
                .collect();

            assert!(
                prints.is_empty(),
                "SECURITY INVARIANT VIOLATION: stdout/stderr print or dbg! detected in PAM production code of {}:\n{:#?}",
                file.display(),
                prints
            );
        }
    }

    /// Invariant 9 — Zero network dependencies or socket usage in evidence-store crate
    #[test]
    fn test_evidence_store_has_no_network_dependencies() {
        let root = workspace_root();
        let evidence_cargo = root
            .join("crates")
            .join("evidence-store")
            .join("Cargo.toml");

        assert!(
            evidence_cargo.exists(),
            "STRUCTURE VIOLATION: Required file '{}' not found!",
            evidence_cargo.display()
        );

        let cargo_content = fs::read_to_string(&evidence_cargo)
            .unwrap_or_else(|e| panic!("Error reading {}: {}", evidence_cargo.display(), e));

        let forbidden_crates = [
            "reqwest",
            "hyper",
            "curl",
            "ureq",
            "tungstenite",
            "tokio-tungstenite",
            "surf",
        ];

        for &banned in &forbidden_crates {
            assert!(
                !cargo_content.contains(banned),
                "SECURITY INVARIANT VIOLATION: Forbidden network dependency '{}' found in {}!",
                banned,
                evidence_cargo.display()
            );
        }

        let evidence_src = root.join("crates").join("evidence-store").join("src");
        if evidence_src.exists() {
            let mut rs_files = Vec::new();
            collect_rs_files(&evidence_src, &mut rs_files);
            for file in rs_files {
                let content = fs::read_to_string(&file)
                    .unwrap_or_else(|e| panic!("Error reading {}: {}", file.display(), e));
                let prod = extract_production_code(&content);
                assert!(
                    !prod.contains("std::net") && !prod.contains("tokio::net"),
                    "SECURITY INVARIANT VIOLATION: Network namespace usage found in production code of {}!",
                    file.display()
                );
            }
        }
    }

    // --- Lexical Analysis Helpers ---

    /// Extracts struct body between outer `{` and `}` braces
    fn extract_struct_body<'a>(source: &'a str, struct_keyword: &str) -> Option<&'a str> {
        let pos = source.find(struct_keyword)?;
        let after_keyword = &source[pos..];
        let open_brace = after_keyword.find('{')?;
        let struct_content = &after_keyword[open_brace + 1..];

        let mut depth = 1;
        for (idx, ch) in struct_content.char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(&struct_content[..idx]);
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// Filters source code to discard `#[cfg(test)] mod ... { ... }` blocks
    fn extract_production_code(source: &str) -> String {
        let mut result = String::new();
        let lines: Vec<&str> = source.lines().collect();
        let mut i = 0;

        while i < lines.len() {
            let trimmed = lines[i].trim();
            if trimmed.contains("#[cfg(test)]")
                || (trimmed.starts_with("mod tests") && trimmed.contains('{'))
            {
                while i < lines.len() && !lines[i].contains('{') {
                    i += 1;
                }
                if i < lines.len() {
                    let mut depth = 1;
                    while i < lines.len() && depth > 0 {
                        i += 1;
                        if i < lines.len() {
                            for ch in lines[i].chars() {
                                if ch == '{' {
                                    depth += 1;
                                } else if ch == '}' {
                                    depth -= 1;
                                    if depth == 0 {
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
            } else {
                result.push_str(lines[i]);
                result.push('\n');
            }
            i += 1;
        }

        result
    }

    /// Invariant: Full PAM Docker test matrix artifacts must exist and specify supported distributions
    #[test]
    fn test_pam_docker_matrix_files_and_distro_configs_exist() {
        let root = workspace_root();
        let docker_dir = root.join("tests").join("docker");
        assert!(
            docker_dir.exists(),
            "INVARIANT VIOLATION: tests/docker directory must exist for PAM test matrix"
        );

        let required_files = [
            "Dockerfile.ubuntu",
            "Dockerfile.fedora",
            "Dockerfile.arch",
            "run_matrix.sh",
            "test_suite.sh",
            "mock_daemon.py",
            "pam_test_runner.c",
        ];

        for file_name in required_files {
            let path = docker_dir.join(file_name);
            assert!(
                path.exists(),
                "INVARIANT VIOLATION: Required matrix artifact '{}' not found in tests/docker/",
                file_name
            );
            let metadata = fs::metadata(&path).expect("metadata accessible");
            assert!(
                metadata.len() > 0,
                "INVARIANT VIOLATION: Matrix artifact '{}' is empty!",
                file_name
            );
        }

        // Verify multi-distro PAM configuration integration in Dockerfiles
        let ubuntu_df =
            fs::read_to_string(docker_dir.join("Dockerfile.ubuntu")).expect("ubuntu dockerfile");
        assert!(
            ubuntu_df.contains("common-auth") || ubuntu_df.contains("test-soos"),
            "Ubuntu Dockerfile must configure PAM stack (common-auth or test-soos)"
        );

        let fedora_df =
            fs::read_to_string(docker_dir.join("Dockerfile.fedora")).expect("fedora dockerfile");
        assert!(
            fedora_df.contains("system-auth") || fedora_df.contains("test-soos"),
            "Fedora Dockerfile must configure PAM stack (system-auth or test-soos)"
        );

        let arch_df =
            fs::read_to_string(docker_dir.join("Dockerfile.arch")).expect("arch dockerfile");
        assert!(
            arch_df.contains("system-auth") || arch_df.contains("test-soos"),
            "Arch Dockerfile must configure PAM stack (system-auth or test-soos)"
        );
    }

    /// PA11 Invariant: crates/pam must depend on pam-bindings 0.3.0 and implement PamHooks trait.
    #[test]
    fn test_pam_crate_uses_pam_bindings_and_implements_pam_hooks() {
        let root = workspace_root();
        let pam_cargo = root.join("crates").join("pam").join("Cargo.toml");
        assert!(pam_cargo.exists());
        let cargo_content = fs::read_to_string(&pam_cargo).expect("pam Cargo.toml");
        assert!(
            cargo_content.contains("pam_bindings") || cargo_content.contains("pam-bindings"),
            "crates/pam/Cargo.toml must declare pam_bindings dependency"
        );

        let root_cargo = root.join("Cargo.toml");
        let root_content = fs::read_to_string(&root_cargo).expect("root Cargo.toml");
        assert!(
            root_content.contains("pam-bindings") && root_content.contains("0.3.0"),
            "root Cargo.toml must declare pam-bindings version 0.3.0"
        );

        let lib_rs = root.join("crates").join("pam").join("src").join("lib.rs");
        let lib_content = fs::read_to_string(&lib_rs).expect("pam lib.rs");
        assert!(
            lib_content.contains("PamHooks for SoosPam") || lib_content.contains("impl PamHooks"),
            "crates/pam/src/lib.rs must implement PamHooks trait"
        );
    }

    /// PA12 Invariant: crates/pam must include syslog panic logging module and never log secrets.
    #[test]
    fn test_pam_crate_has_syslog_panic_logging_without_secrets() {
        let root = workspace_root();
        let syslog_rs = root
            .join("crates")
            .join("pam")
            .join("src")
            .join("syslog.rs");
        assert!(
            syslog_rs.exists(),
            "crates/pam/src/syslog.rs must exist for panic syslog logging"
        );
        let syslog_content = fs::read_to_string(&syslog_rs).expect("syslog.rs content");
        assert!(
            syslog_content.contains("libc::syslog"),
            "crates/pam/src/syslog.rs must call libc::syslog"
        );
        assert!(
            syslog_content.contains("LOG_AUTHPRIV"),
            "crates/pam/src/syslog.rs must use LOG_AUTHPRIV facility"
        );
    }

    fn collect_rs_files(dir: &Path, files: &mut Vec<PathBuf>) {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    collect_rs_files(&path, files);
                } else if path.extension().and_then(|s| s.to_str()) == Some("rs") {
                    files.push(path);
                }
            }
        }
    }

    fn collect_files_named(dir: &Path, target_name: &str, files: &mut Vec<PathBuf>) {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let file_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
                if file_name == "target" || file_name == ".git" {
                    continue;
                }
                if path.is_dir() {
                    collect_files_named(&path, target_name, files);
                } else if file_name == target_name {
                    files.push(path);
                }
            }
        }
    }

    /// Priority of Debian's stock `unix` pam-auth-update profile (`libpam-runtime`).
    const DEBIAN_UNIX_PROFILE_PRIORITY: u32 = 256;

    /// The single `Priority:` value of a pam-auth-update profile (fails on none, several or a
    /// non-numeric value).
    fn pam_config_priority(content: &str, what: &str) -> u32 {
        let values: Vec<&str> = content
            .lines()
            .filter_map(|l| l.strip_prefix("Priority:"))
            .map(str::trim)
            .collect();
        assert_eq!(
            values.len(),
            1,
            "{what} must declare exactly one Priority: line"
        );
        values[0]
            .parse()
            .unwrap_or_else(|e| panic!("{what}: Priority {:?} is not a number: {e}", values[0]))
    }

    /// Invariant: PAM Configuration Ordering Matches Spec (Sub-issue #26.2)
    /// Validates that Debian, Fedora, and Arch PAM configurations place pam_soos.so
    /// before pam_unix, and password-failed event handler after pam_unix.
    #[test]
    fn test_pam_config_ordering_matches_spec() {
        let root = workspace_root();

        // 1. Debian pam-auth-update profiles
        let debian_soos = root.join("packaging/pam/debian/soos");
        let debian_notify = root.join("packaging/pam/debian/soos-notify");
        assert!(debian_soos.exists(), "packaging/pam/debian/soos must exist");
        assert!(
            debian_notify.exists(),
            "packaging/pam/debian/soos-notify must exist"
        );

        let deb_soos_content = fs::read_to_string(&debian_soos).expect("read debian soos");
        let deb_notify_content = fs::read_to_string(&debian_notify).expect("read debian notify");

        assert!(
            deb_soos_content
                .lines()
                .any(|l| is_default_timeout_soos_rule_with_control(l, DEBIAN_PRIMARY_SOOS_CONTROL)),
            "Debian soos profile must carry the primary rule relying on the default timeout \
             (GitHub #574: control is the symbolic `end` marker, not `done`)"
        );
        // TCI-NEW-2 (GitHub #316, owner approval 2026-10-02): the exact `Priority:` values are
        // parsed; pam-auth-update orders profiles by descending priority, so soos must sort
        // before pam_unix (Debian's `unix` profile, Priority 256) and the notify hook after it.
        let deb_soos_priority = pam_config_priority(&deb_soos_content, "packaging/pam/debian/soos");
        assert!(deb_notify_content.contains("pam_soos.so event=password-failed timeout_ms=20"));
        let deb_notify_priority =
            pam_config_priority(&deb_notify_content, "packaging/pam/debian/soos-notify");
        assert!(
            deb_soos_priority > DEBIAN_UNIX_PROFILE_PRIORITY,
            "soos Priority {deb_soos_priority} must be above pam_unix ({DEBIAN_UNIX_PROFILE_PRIORITY})"
        );
        assert!(
            DEBIAN_UNIX_PROFILE_PRIORITY > deb_notify_priority,
            "soos-notify Priority {deb_notify_priority} must be below pam_unix ({DEBIAN_UNIX_PROFILE_PRIORITY})"
        );

        // 2. Fedora authselect profile
        let fedora_system_auth = root.join("packaging/pam/fedora/soos/system-auth");
        assert!(
            fedora_system_auth.exists(),
            "packaging/pam/fedora/soos/system-auth must exist"
        );
        let fedora_content =
            fs::read_to_string(&fedora_system_auth).expect("read fedora system-auth");

        let soos_pos =
            primary_soos_rule_offset(&fedora_content, "packaging/pam/fedora/soos/system-auth");
        let unix_pos = fedora_content
            .find("pam_unix.so")
            .expect("unix auth in fedora");
        let fail_pos = fedora_content
            .find("pam_soos.so event=password-failed")
            .expect("failed auth in fedora");
        assert!(
            soos_pos < unix_pos,
            "soos must appear before pam_unix in Fedora PAM stack"
        );
        assert!(
            unix_pos < fail_pos,
            "password-failed handler must appear after pam_unix in Fedora PAM stack"
        );

        // 3. Arch Linux system-auth and snippet
        let arch_system_auth = root.join("packaging/pam/arch/system-auth");
        let arch_snippet = root.join("packaging/pam/arch/system-auth.snippet");
        assert!(
            arch_system_auth.exists(),
            "packaging/pam/arch/system-auth must exist"
        );
        assert!(
            arch_snippet.exists(),
            "packaging/pam/arch/system-auth.snippet must exist"
        );

        let arch_content = fs::read_to_string(&arch_system_auth).expect("read arch system-auth");
        // GitHub #318 (owner approval 2026-10-02): the Arch primary rule is
        // `[success=4 default=ignore]` (was `[success=done default=ignore]`); Debian and Fedora
        // above keep `success=done`.
        let arch_soos_pos = soos_rule_offset_with_control(
            &arch_content,
            "packaging/pam/arch/system-auth",
            ARCH_PRIMARY_SOOS_CONTROL,
        );
        let arch_unix_pos = arch_content.find("pam_unix.so").expect("unix auth in arch");
        let arch_fail_pos = arch_content
            .find("pam_soos.so event=password-failed")
            .expect("failed auth in arch");
        assert!(
            arch_soos_pos < arch_unix_pos,
            "soos must appear before pam_unix in Arch PAM stack"
        );
        assert!(
            arch_unix_pos < arch_fail_pos,
            "password-failed handler must appear after pam_unix in Arch PAM stack"
        );

        let snippet_content = fs::read_to_string(&arch_snippet).expect("read arch snippet");
        assert!(snippet_content.lines().any(|l| l.starts_with("auth")
            && is_default_timeout_soos_rule_with_control(l, ARCH_PRIMARY_SOOS_CONTROL)));
        assert!(snippet_content.contains(
            "auth  optional                       pam_soos.so event=password-failed timeout_ms=20"
        ));
    }

    /// Invariant: Install Script Creates Required Directories (Sub-issue #26.1)
    #[test]
    fn test_install_script_creates_required_directories() {
        let root = workspace_root();
        let install_sh = root.join("scripts/install.sh");
        assert!(install_sh.exists(), "scripts/install.sh must exist");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let metadata = fs::metadata(&install_sh).expect("metadata of install.sh");
            assert_ne!(
                metadata.permissions().mode() & 0o111,
                0,
                "scripts/install.sh must be executable"
            );
        }

        // Test running install.sh with --destdir into a temporary directory
        let tmp_dir =
            std::env::temp_dir().join(format!("soos_install_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).expect("create tmp_dir");

        // Contract migration (GitHub #164 / ONB-06): install.sh now fails closed when
        // an artifact is missing, so the staging run is given a complete artifact set.
        let artifact_dir = crate::installer_contract::scratch_dir("install_dirs_artifacts");
        crate::installer_contract::stage_fixture_artifacts(&artifact_dir);
        let status = std::process::Command::new("bash")
            .arg(&install_sh)
            .arg("--destdir")
            .arg(&tmp_dir)
            .arg("--artifact-dir")
            .arg(&artifact_dir)
            .arg("--skip-models")
            .arg("--skip-systemd")
            .status()
            .expect("execute install.sh");
        let _ = fs::remove_dir_all(&artifact_dir);

        assert!(
            status.success(),
            "install.sh must exit successfully with --destdir"
        );

        // Verify required directory hierarchy and permissions
        let biometrics_dir = tmp_dir.join("var/lib/soos/biometrics");
        let evidence_dir = tmp_dir.join("var/lib/soos/evidence");
        let models_dir = tmp_dir.join("var/lib/soos/models");
        let libexec_dir = tmp_dir.join("usr/libexec/soos");
        let master_key = tmp_dir.join("var/lib/soos/master.key");

        assert!(
            biometrics_dir.is_dir(),
            "biometrics directory must be created"
        );
        assert!(evidence_dir.is_dir(), "evidence directory must be created");
        assert!(models_dir.is_dir(), "models directory must be created");
        assert!(libexec_dir.is_dir(), "libexec directory must be created");
        // Contract migration (GitHub #144 / ONB-01): a staged tree is package
        // content, so the master key must be generated on the target host by the
        // post-install scriptlet, never inside the staging root.
        assert!(
            !master_key.exists(),
            "master.key must NOT be generated under --destdir (GitHub #144)"
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let bio_meta = fs::metadata(&biometrics_dir).expect("biometrics meta");
            assert_eq!(
                bio_meta.permissions().mode() & 0o777,
                0o700,
                "biometrics dir must be mode 0700"
            );

            let ev_meta = fs::metadata(&evidence_dir).expect("evidence meta");
            assert_eq!(
                ev_meta.permissions().mode() & 0o777,
                0o700,
                "evidence dir must be mode 0700"
            );
        }

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    /// Recursively collects every regular file below `dir` whose name ends with `.key`.
    fn collect_key_files(dir: &Path, found: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let file_type = entry.file_type().expect("file type");
            if file_type.is_dir() {
                collect_key_files(&path, found);
            } else if path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(".key"))
            {
                found.push(path);
            }
        }
    }

    /// Invariant: `install.sh --destdir` stages a package tree that contains no key
    /// material and ships the key provisioning helper instead (GitHub #144 / ONB-01).
    #[test]
    fn test_install_script_destdir_stages_no_key_material() {
        let root = workspace_root();
        let install_sh = root.join("scripts/install.sh");

        let tmp_dir =
            std::env::temp_dir().join(format!("soos_install_nokey_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).expect("create tmp_dir");

        // Contract migration (GitHub #164 / ONB-06): complete artifact set required.
        let artifact_dir = crate::installer_contract::scratch_dir("install_nokey_artifacts");
        crate::installer_contract::stage_fixture_artifacts(&artifact_dir);
        let status = std::process::Command::new("bash")
            .arg(&install_sh)
            .arg("--destdir")
            .arg(&tmp_dir)
            .arg("--artifact-dir")
            .arg(&artifact_dir)
            .arg("--skip-models")
            .arg("--skip-systemd")
            .status()
            .expect("execute install.sh");
        let _ = fs::remove_dir_all(&artifact_dir);
        assert!(status.success(), "install.sh --destdir must succeed");

        let mut staged_keys = Vec::new();
        collect_key_files(&tmp_dir, &mut staged_keys);
        assert!(
            staged_keys.is_empty(),
            "staged tree must contain no *.key file, found: {staged_keys:?}"
        );
        assert!(
            !tmp_dir.join("var/lib/soos/master.key").exists(),
            "var/lib/soos/master.key must be absent from the staged tree"
        );

        // The helper that generates the key on the target host must be shipped.
        let helper = tmp_dir.join("usr/libexec/soos/provision-master-key");
        assert!(
            helper.is_file(),
            "usr/libexec/soos/provision-master-key must be staged"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let meta = fs::metadata(&helper).expect("helper meta");
            assert_eq!(
                meta.permissions().mode() & 0o777,
                0o755,
                "provision-master-key must be mode 0755"
            );
        }

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    /// Invariant: the shared key provisioning helper generates a 32-byte key with
    /// mode 0600 exactly once and never overwrites an existing key (GitHub #144).
    #[test]
    fn test_provision_master_key_helper_generates_0600_key_once() {
        let root = workspace_root();
        let helper = root.join("scripts/provision_master_key.sh");
        assert!(
            helper.exists(),
            "scripts/provision_master_key.sh must exist"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let meta = fs::metadata(&helper).expect("helper metadata");
            assert_ne!(
                meta.permissions().mode() & 0o111,
                0,
                "scripts/provision_master_key.sh must be executable"
            );
        }
        let helper_content = fs::read_to_string(&helper).expect("read helper");
        assert!(
            helper_content.contains("umask 077"),
            "helper must restrict the creation umask so the key is 0600 from inception"
        );

        let tmp_dir =
            std::env::temp_dir().join(format!("soos_provision_key_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        let state_dir = tmp_dir.join("var/lib/soos");
        let key_path = state_dir.join("master.key");

        // 1. Fresh state directory (created by the helper): key generated.
        let status = std::process::Command::new("sh")
            .arg(&helper)
            .arg("--state-dir")
            .arg(&state_dir)
            .status()
            .expect("execute provision_master_key.sh");
        assert!(status.success(), "helper must succeed on a fresh state dir");
        assert!(key_path.is_file(), "helper must create master.key");
        let first = fs::read(&key_path).expect("read key");
        assert_eq!(first.len(), 32, "master.key must be 32 bytes");
        assert!(
            first.iter().any(|b| *b != 0),
            "master.key must not be all zeros"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let meta = fs::metadata(&key_path).expect("key meta");
            assert_eq!(
                meta.permissions().mode() & 0o777,
                0o600,
                "master.key must be mode 0600"
            );
        }
        assert!(
            !state_dir.join("master.key.tmp").exists()
                && fs::read_dir(&state_dir)
                    .expect("read state dir")
                    .flatten()
                    .all(|e| e.file_name() == "master.key"),
            "helper must leave no temporary file behind"
        );

        // 2. Second run: idempotent, key content unchanged.
        let status = std::process::Command::new("sh")
            .arg(&helper)
            .arg("--state-dir")
            .arg(&state_dir)
            .status()
            .expect("execute provision_master_key.sh twice");
        assert!(status.success(), "helper must succeed when the key exists");
        let second = fs::read(&key_path).expect("read key again");
        assert_eq!(
            first, second,
            "an existing master.key must never be overwritten"
        );

        // 3. Pre-existing key with lax permissions: content kept, mode tightened.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&key_path, fs::Permissions::from_mode(0o644))
                .expect("loosen key mode");
            let status = std::process::Command::new("sh")
                .arg(&helper)
                .arg("--state-dir")
                .arg(&state_dir)
                .status()
                .expect("execute provision_master_key.sh on lax key");
            assert!(status.success(), "helper must succeed on a lax key");
            let meta = fs::metadata(&key_path).expect("key meta");
            assert_eq!(
                meta.permissions().mode() & 0o777,
                0o600,
                "helper must tighten an existing key to mode 0600"
            );
            assert_eq!(
                fs::read(&key_path).expect("read key"),
                first,
                "tightening permissions must not change the key"
            );
        }

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    /// Invariant: the key provisioning helper refuses symlinks and non-regular
    /// files at the key path and fails closed without writing through them.
    #[test]
    fn test_provision_master_key_helper_refuses_symlink_and_non_regular() {
        let root = workspace_root();
        let helper = root.join("scripts/provision_master_key.sh");
        assert!(
            helper.exists(),
            "scripts/provision_master_key.sh must exist"
        );

        let tmp_dir = std::env::temp_dir().join(format!(
            "soos_provision_key_symlink_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp_dir);

        // 1. Dangling symlink at master.key: must not be followed.
        let state_dir = tmp_dir.join("symlink/var/lib/soos");
        fs::create_dir_all(&state_dir).expect("create state dir");
        let target = tmp_dir.join("symlink/escaped.bin");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, state_dir.join("master.key")).expect("symlink");
        let status = std::process::Command::new("sh")
            .arg(&helper)
            .arg("--state-dir")
            .arg(&state_dir)
            .status()
            .expect("execute helper on symlink");
        assert!(
            !status.success(),
            "helper must fail when master.key is a symlink"
        );
        assert!(
            !target.exists(),
            "helper must not write through the symlink target"
        );

        // 2. Directory at master.key: must fail closed.
        let dir_state = tmp_dir.join("dir/var/lib/soos");
        fs::create_dir_all(dir_state.join("master.key")).expect("create dir at key path");
        let status = std::process::Command::new("sh")
            .arg(&helper)
            .arg("--state-dir")
            .arg(&dir_state)
            .status()
            .expect("execute helper on directory");
        assert!(
            !status.success(),
            "helper must fail when master.key is not a regular file"
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    /// Invariant: every native package scriptlet generates the master key on the
    /// target host through the shared helper, and no installer or scriptlet keeps an
    /// inline key generator (one source of truth, GitHub #144 / ONB-01).
    #[test]
    fn test_package_scriptlets_provision_key_via_shared_helper() {
        let root = workspace_root();
        let helper_path = "/usr/libexec/soos/provision-master-key";

        let postinst = fs::read_to_string(root.join("packaging/debian/postinst"))
            .expect("read debian postinst");
        let arch_install = fs::read_to_string(root.join("packaging/arch/soos.install"))
            .expect("read arch soos.install");
        let spec = fs::read_to_string(root.join("packaging/rpm/soos.spec")).expect("read rpm spec");
        let pkgbuild =
            fs::read_to_string(root.join("packaging/arch/PKGBUILD")).expect("read PKGBUILD");
        let install_sh =
            fs::read_to_string(root.join("scripts/install.sh")).expect("read install.sh");
        let uninstall_sh =
            fs::read_to_string(root.join("scripts/uninstall.sh")).expect("read uninstall.sh");

        // 1. Each post-install path invokes the shipped helper.
        let configure_branch = postinst
            .split("configure)")
            .nth(1)
            .expect("postinst configure branch");
        assert!(
            configure_branch.contains(helper_path),
            "debian postinst configure branch must call {helper_path}"
        );
        let post_install = arch_install
            .split("post_install()")
            .nth(1)
            .expect("soos.install post_install body");
        assert!(
            post_install.contains(helper_path),
            "arch post_install must call {helper_path}"
        );
        let post_section = spec.split("%post\n").nth(1).expect("spec %post section");
        assert!(
            post_section.contains(helper_path),
            "rpm %post must call {helper_path}"
        );

        // 2. The helper is shipped by every package recipe and removed on uninstall.
        assert!(
            spec.contains(&format!("%{{buildroot}}{helper_path}"))
                || spec.contains(&format!("%{{buildroot}}/{}", &helper_path[1..])),
            "rpm %install must stage {helper_path}"
        );
        let files_section = spec.split("%files\n").nth(1).expect("spec %files section");
        assert!(
            files_section.contains(helper_path),
            "rpm %files must list {helper_path}"
        );
        // User-approved assertion change (2026-09-30, walkthrough 106): the key must never be
        // owned by the RPM package, not even as `%ghost`, because RPM deletes owned `%ghost`
        // files on `rpm -e` (the key then no longer decrypts enrolled templates).
        assert!(
            !files_section
                .lines()
                .map(str::trim)
                .filter(|l| !l.starts_with('#'))
                .any(|l| l.contains("master.key")),
            "rpm %files must not list master.key in any form (host state, never packaged or owned)"
        );
        assert!(
            pkgbuild.contains("provision-master-key"),
            "PKGBUILD package() must install the provision-master-key helper"
        );
        assert!(
            install_sh.contains("provision-master-key"),
            "install.sh must install the provision-master-key helper"
        );
        assert!(
            uninstall_sh.contains("provision-master-key"),
            "uninstall.sh must remove the provision-master-key helper"
        );

        // 3. One source of truth: no inline key generator outside the helper.
        for (name, content) in [
            ("packaging/debian/postinst", postinst.as_str()),
            ("packaging/arch/soos.install", arch_install.as_str()),
            ("packaging/rpm/soos.spec", spec.as_str()),
            ("packaging/arch/PKGBUILD", pkgbuild.as_str()),
            ("scripts/install.sh", install_sh.as_str()),
        ] {
            assert!(
                !content.contains("openssl rand") && !content.contains("/dev/urandom"),
                "{name} must not generate key material inline (use the shared helper)"
            );
        }

        // 4. install.sh only provisions the key for a live install (empty DESTDIR).
        assert!(
            install_sh.contains("provision_master_key.sh"),
            "install.sh must delegate live key generation to scripts/provision_master_key.sh"
        );
    }

    /// Invariant: package builders refuse to package a staged tree that contains key
    /// material, through a shared, fail-closed guard (GitHub #144 / ONB-01).
    #[test]
    fn test_package_builders_refuse_staged_key_material() {
        let root = workspace_root();
        let guard = root.join("scripts/check_no_key_material.sh");
        assert!(
            guard.exists(),
            "scripts/check_no_key_material.sh must exist"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let meta = fs::metadata(&guard).expect("guard metadata");
            assert_ne!(
                meta.permissions().mode() & 0o111,
                0,
                "scripts/check_no_key_material.sh must be executable"
            );
        }

        // 1. Every builder that stages through install.sh --destdir invokes the guard.
        for builder in [
            "scripts/build_deb.sh",
            "scripts/build_arch.sh",
            "packaging/debian/rules",
        ] {
            let content = fs::read_to_string(root.join(builder)).expect("read builder");
            assert!(
                content.contains("check_no_key_material.sh"),
                "{builder} must run scripts/check_no_key_material.sh on the staged tree"
            );
        }

        // 2. Functional: clean tree passes, a staged key fails closed.
        let tmp_dir =
            std::env::temp_dir().join(format!("soos_key_guard_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        let clean = tmp_dir.join("clean/var/lib/soos/biometrics");
        fs::create_dir_all(&clean).expect("create clean tree");
        fs::write(tmp_dir.join("clean/var/lib/soos/README"), b"no key here").expect("write");
        let status = std::process::Command::new("bash")
            .arg(&guard)
            .arg(tmp_dir.join("clean"))
            .status()
            .expect("execute guard on clean tree");
        assert!(
            status.success(),
            "guard must accept a tree without key material"
        );

        let dirty = tmp_dir.join("dirty/var/lib/soos");
        fs::create_dir_all(&dirty).expect("create dirty tree");
        fs::write(dirty.join("master.key"), [0x5Au8; 32]).expect("write fake key");
        let status = std::process::Command::new("bash")
            .arg(&guard)
            .arg(tmp_dir.join("dirty"))
            .status()
            .expect("execute guard on dirty tree");
        assert!(
            !status.success(),
            "guard must reject a tree containing var/lib/soos/master.key"
        );

        let nested = tmp_dir.join("nested/usr/share/soos");
        fs::create_dir_all(&nested).expect("create nested tree");
        fs::write(nested.join("evidence.key"), [0x11u8; 32]).expect("write nested key");
        let status = std::process::Command::new("bash")
            .arg(&guard)
            .arg(tmp_dir.join("nested"))
            .status()
            .expect("execute guard on nested tree");
        assert!(
            !status.success(),
            "guard must reject any *.key file anywhere in the tree"
        );

        // 3. A missing directory argument is an error, never a silent pass.
        let status = std::process::Command::new("bash")
            .arg(&guard)
            .arg(tmp_dir.join("does-not-exist"))
            .status()
            .expect("execute guard on missing dir");
        assert!(
            !status.success(),
            "guard must fail when the staged tree does not exist"
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    /// Invariant: Uninstall Restores PAM Config and Cleans Up (Sub-issue #26.3)
    #[test]
    fn test_uninstall_restores_pam_config() {
        let root = workspace_root();
        let uninstall_sh = root.join("scripts/uninstall.sh");
        assert!(uninstall_sh.exists(), "scripts/uninstall.sh must exist");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let metadata = fs::metadata(&uninstall_sh).expect("metadata of uninstall.sh");
            assert_ne!(
                metadata.permissions().mode() & 0o111,
                0,
                "scripts/uninstall.sh must be executable"
            );
        }

        let tmp_dir =
            std::env::temp_dir().join(format!("soos_uninstall_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        let bio_dir = tmp_dir.join("var/lib/soos/biometrics");
        let bin_file = tmp_dir.join("usr/bin/soos-admin");
        let gui_bin_file = tmp_dir.join("usr/bin/soos-gui");
        let helper_file = tmp_dir.join("usr/libexec/soos/provision-master-key");
        let service_file = tmp_dir.join("etc/systemd/system/soos-daemon.service");
        let backup_pam = tmp_dir.join("etc/pam.d/system-auth.soos-backup");
        let active_pam = tmp_dir.join("etc/pam.d/system-auth");

        fs::create_dir_all(&bio_dir).expect("create bio_dir");
        fs::create_dir_all(tmp_dir.join("usr/bin")).expect("create bin dir");
        fs::create_dir_all(tmp_dir.join("usr/libexec/soos")).expect("create libexec dir");
        fs::create_dir_all(tmp_dir.join("etc/systemd/system")).expect("create systemd dir");
        fs::create_dir_all(tmp_dir.join("etc/pam.d")).expect("create pam.d dir");

        fs::write(&bin_file, b"binary content").expect("write bin");
        fs::write(&gui_bin_file, b"gui binary content").expect("write gui bin");
        fs::write(&helper_file, b"#!/bin/sh\nexit 0\n").expect("write helper");
        fs::write(&service_file, b"unit content").expect("write service");
        fs::write(
            &backup_pam,
            b"# Original PAM config\nauth required pam_unix.so\n",
        )
        .expect("write backup pam");
        fs::write(&active_pam, b"# Modified PAM config\nauth pam_soos.so\n")
            .expect("write active pam");
        fs::write(tmp_dir.join("var/lib/soos/master.key"), vec![0u8; 32]).expect("write key");

        // Run uninstall.sh with --destdir and --keep-data
        let status = std::process::Command::new("bash")
            .arg(&uninstall_sh)
            .arg("--destdir")
            .arg(&tmp_dir)
            .arg("--keep-data")
            .arg("--skip-systemd")
            .status()
            .expect("execute uninstall.sh");

        assert!(status.success(), "uninstall.sh must succeed");
        assert!(!bin_file.exists(), "binary must be removed");
        assert!(!gui_bin_file.exists(), "gui binary must be removed");
        assert!(
            !helper_file.exists(),
            "provision-master-key helper must be removed (GitHub #144)"
        );
        assert!(!service_file.exists(), "service file must be removed");
        assert!(
            bio_dir.exists(),
            "biometric data must be kept when --keep-data is specified"
        );
        assert!(
            tmp_dir.join("var/lib/soos/master.key").exists(),
            "master.key kept with --keep-data"
        );

        // Verify PAM restoration from backup
        let restored_content = fs::read_to_string(&active_pam).expect("read restored pam");
        assert!(
            restored_content.contains("auth required pam_unix.so"),
            "PAM backup must be restored"
        );
        assert!(
            !restored_content.contains("pam_soos.so"),
            "pam_soos must be gone after restoration"
        );

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    /// Invariant: Debian Packaging Specification (Sub-issue #27.1)
    #[test]
    fn test_debian_packaging_specification() {
        let root = workspace_root();
        let control_path = root.join("packaging/debian/control");
        let rules_path = root.join("packaging/debian/rules");
        let postinst_path = root.join("packaging/debian/postinst");
        let prerm_path = root.join("packaging/debian/prerm");

        assert!(control_path.exists(), "packaging/debian/control must exist");
        assert!(rules_path.exists(), "packaging/debian/rules must exist");
        assert!(
            postinst_path.exists(),
            "packaging/debian/postinst must exist"
        );
        assert!(prerm_path.exists(), "packaging/debian/prerm must exist");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let rules_meta = fs::metadata(&rules_path).expect("rules metadata");
            assert_ne!(
                rules_meta.permissions().mode() & 0o111,
                0,
                "packaging/debian/rules must be executable"
            );

            let postinst_meta = fs::metadata(&postinst_path).expect("postinst metadata");
            assert_ne!(
                postinst_meta.permissions().mode() & 0o111,
                0,
                "packaging/debian/postinst must be executable"
            );

            let prerm_meta = fs::metadata(&prerm_path).expect("prerm metadata");
            assert_ne!(
                prerm_meta.permissions().mode() & 0o111,
                0,
                "packaging/debian/prerm must be executable"
            );
        }

        let control_content = fs::read_to_string(&control_path).expect("read control");
        assert!(
            control_content.contains("Package: soos"),
            "control must declare Package: soos"
        );
        assert!(
            control_content.contains("Architecture:"),
            "control must declare Architecture"
        );
        assert!(
            control_content.contains("pam"),
            "control must specify PAM dependency"
        );
        assert!(
            control_content.contains("systemd"),
            "control must specify systemd dependency"
        );

        let postinst_content = fs::read_to_string(&postinst_path).expect("read postinst");
        assert!(
            postinst_content.contains("soos"),
            "postinst must handle soos system group"
        );
        assert!(
            postinst_content.contains("0700"),
            "postinst must enforce mode 0700 on biometrics/evidence"
        );
        assert!(
            postinst_content.contains("0750"),
            "postinst must enforce mode 0750 on runtime dir"
        );
        assert!(
            postinst_content.contains("master.key") && postinst_content.contains("0600"),
            "postinst must generate/enforce master.key mode 0600"
        );
        assert!(
            postinst_content.contains("pam-auth-update")
                || postinst_content.contains("pam-configs"),
            "postinst must configure Debian PAM stack"
        );

        let prerm_content = fs::read_to_string(&prerm_path).expect("read prerm");
        assert!(
            prerm_content.contains("soos-daemon.service"),
            "prerm must stop/disable soos-daemon.service"
        );
    }

    /// Invariant: RPM Packaging Specification (Sub-issue #27.2)
    #[test]
    fn test_rpm_packaging_specification() {
        let root = workspace_root();
        let spec_path = root.join("packaging/rpm/soos.spec");
        assert!(spec_path.exists(), "packaging/rpm/soos.spec must exist");

        let spec_content = fs::read_to_string(&spec_path).expect("read spec");
        assert!(
            spec_content.contains("Name: soos") || spec_content.contains("Name:\tsoos"),
            "RPM spec must declare Name: soos"
        );
        assert!(
            spec_content.contains("Requires:") && spec_content.contains("pam"),
            "RPM spec must require pam"
        );
        assert!(
            spec_content.contains("systemd"),
            "RPM spec must specify systemd requirement or build requirement"
        );
        assert!(
            spec_content.contains("%pre\n") || spec_content.contains("%pre "),
            "RPM spec must include %pre scriptlet"
        );
        assert!(
            spec_content.contains("%post\n") || spec_content.contains("%post "),
            "RPM spec must include %post scriptlet"
        );
        assert!(
            spec_content.contains("%preun\n") || spec_content.contains("%preun "),
            "RPM spec must include %preun scriptlet"
        );
        assert!(
            spec_content.contains("%files\n") || spec_content.contains("%files "),
            "RPM spec must include %files section"
        );

        // Verify group creation in %pre
        assert!(
            spec_content.contains("groupadd") || spec_content.contains("getent group soos"),
            "RPM spec %pre must create soos group"
        );

        // Verify directory and key permissions in %files or %post
        assert!(
            spec_content.contains("0700") && spec_content.contains("biometrics"),
            "RPM spec must specify 0700 mode for biometrics"
        );
        // User-approved assertion change (2026-09-30, walkthrough 106): the 0600 key mode is
        // enforced by the provisioning helper called from %post, not by a %files entry.
        let helper = fs::read_to_string(root.join("scripts/provision_master_key.sh"))
            .expect("read scripts/provision_master_key.sh");
        assert!(
            spec_content.contains("provision-master-key")
                && helper
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.starts_with('#'))
                    .any(|l| l.starts_with("chmod 0600") || l == "umask 077"),
            "RPM %post must provision the master key through the helper that enforces mode 0600"
        );
        assert!(
            spec_content.contains("0750") && spec_content.contains("soos"),
            "RPM spec must specify 0750 mode for runtime socket directory"
        );

        // Verify authselect integration for Fedora
        assert!(
            spec_content.contains("authselect"),
            "RPM spec must integrate with Fedora authselect"
        );
    }

    /// Invariant: Arch Linux PKGBUILD Specification (Sub-issue #27.3)
    #[test]
    fn test_arch_packaging_specification() {
        let root = workspace_root();
        let pkgbuild_path = root.join("packaging/arch/PKGBUILD");
        let install_path = root.join("packaging/arch/soos.install");

        assert!(pkgbuild_path.exists(), "packaging/arch/PKGBUILD must exist");
        assert!(
            install_path.exists(),
            "packaging/arch/soos.install must exist"
        );

        let pkgbuild_content = fs::read_to_string(&pkgbuild_path).expect("read PKGBUILD");
        assert!(
            pkgbuild_content.contains("pkgname=soos"),
            "PKGBUILD must declare pkgname=soos"
        );
        assert!(
            pkgbuild_content.contains("depends=") && pkgbuild_content.contains("pam"),
            "PKGBUILD must depend on pam"
        );
        assert!(
            pkgbuild_content.contains("install=soos.install"),
            "PKGBUILD must specify install=soos.install"
        );
        assert!(
            pkgbuild_content.contains("build()"),
            "PKGBUILD must define build() function"
        );
        assert!(
            pkgbuild_content.contains("package()"),
            "PKGBUILD must define package() function"
        );

        let install_content = fs::read_to_string(&install_path).expect("read soos.install");
        assert!(
            install_content.contains("post_install()"),
            "soos.install must define post_install()"
        );
        assert!(
            install_content.contains("pre_remove()"),
            "soos.install must define pre_remove()"
        );
        assert!(
            install_content.contains("groupadd") || install_content.contains("getent group soos"),
            "soos.install must create soos system group"
        );
        assert!(
            install_content.contains("0700"),
            "soos.install must enforce mode 0700 on biometrics/evidence"
        );
        assert!(
            install_content.contains("master.key") && install_content.contains("0600"),
            "soos.install must provision master.key with mode 0600"
        );
    }

    /// Invariant: Distribution Package Build Scripts Executable & CLI Help
    #[test]
    fn test_package_build_scripts_executable_and_help() {
        let root = workspace_root();
        let deb_script = root.join("scripts/build_deb.sh");
        let rpm_script = root.join("scripts/build_rpm.sh");
        let arch_script = root.join("scripts/build_arch.sh");
        let pkg_script = root.join("scripts/build_packages.sh");

        assert!(deb_script.exists(), "scripts/build_deb.sh must exist");
        assert!(rpm_script.exists(), "scripts/build_rpm.sh must exist");
        assert!(arch_script.exists(), "scripts/build_arch.sh must exist");
        assert!(pkg_script.exists(), "scripts/build_packages.sh must exist");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for script in [&deb_script, &rpm_script, &arch_script, &pkg_script] {
                let meta = fs::metadata(script).expect("script metadata");
                assert_ne!(
                    meta.permissions().mode() & 0o111,
                    0,
                    "script {:?} must be executable",
                    script.file_name()
                );
            }
        }

        // Test running scripts/build_packages.sh --help
        let status = std::process::Command::new("bash")
            .arg(&pkg_script)
            .arg("--help")
            .status()
            .expect("execute build_packages.sh --help");

        assert!(
            status.success(),
            "build_packages.sh --help must exit successfully"
        );
    }

    /// Invariant: Physical Hardware End-to-End Validation Suite (Issue #31 / GitHub #70)
    #[test]
    fn test_physical_hardware_validation_suite_spec() {
        let root = workspace_root();
        let physical_dir = root.join("tests/physical");
        assert!(
            physical_dir.exists(),
            "tests/physical/ directory must exist for physical validation suite"
        );

        let enrollment_script = physical_dir.join("enrollment_test.sh");
        let pam_script = physical_dir.join("pam_integration_test.sh");
        let multi_user_script = physical_dir.join("multi_user_test.sh");
        let screensaver_doc = physical_dir.join("screensaver_test.md");
        let adversarial_script = physical_dir.join("adversarial_test.sh");

        assert!(
            enrollment_script.exists(),
            "tests/physical/enrollment_test.sh must exist (Sub-issue #31.1)"
        );
        assert!(
            pam_script.exists(),
            "tests/physical/pam_integration_test.sh must exist (Sub-issue #31.2)"
        );
        assert!(
            multi_user_script.exists(),
            "tests/physical/multi_user_test.sh must exist (Sub-issue #31.3)"
        );
        assert!(
            screensaver_doc.exists(),
            "tests/physical/screensaver_test.md must exist (Sub-issue #31.4)"
        );
        assert!(
            adversarial_script.exists(),
            "tests/physical/adversarial_test.sh must exist (Sub-issue #31.5)"
        );

        // Verify executable permissions on shell scripts
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for script in [
                &enrollment_script,
                &pam_script,
                &multi_user_script,
                &adversarial_script,
            ] {
                let meta = fs::metadata(script).expect("script metadata");
                assert_ne!(
                    meta.permissions().mode() & 0o111,
                    0,
                    "Script {:?} must have executable permissions",
                    script.file_name()
                );
            }
        }

        // Verify shell script safety headers
        for script in [
            &enrollment_script,
            &pam_script,
            &multi_user_script,
            &adversarial_script,
        ] {
            let content = fs::read_to_string(script).expect("read script");
            assert!(
                content.starts_with("#!/usr/bin/env bash") || content.starts_with("#!/bin/bash"),
                "Script {:?} must start with bash shebang",
                script.file_name()
            );
            assert!(
                content.contains("set -euo pipefail"),
                "Script {:?} must enable strict bash error flags 'set -euo pipefail'",
                script.file_name()
            );
        }

        // Verify screensaver_test.md contains required display managers and operational procedures
        let doc_content = fs::read_to_string(&screensaver_doc).expect("read screensaver_test.md");
        for dm in ["swaylock", "hyprlock", "gdm", "login", "sudo"] {
            assert!(
                doc_content.contains(dm),
                "screensaver_test.md must document operational validation for '{}'",
                dm
            );
        }

        // Verify enrollment_test.sh covers the full lifecycle
        let enroll_content =
            fs::read_to_string(&enrollment_script).expect("read enrollment_test.sh");
        for cmd in ["enroll", "verify", "list", "delete"] {
            assert!(
                enroll_content.contains(cmd),
                "enrollment_test.sh must exercise '{}' subcommand",
                cmd
            );
        }

        // Verify pam_integration_test.sh tests nominal PAM_SUCCESS and password fallback
        let pam_content = fs::read_to_string(&pam_script).expect("read pam_integration_test.sh");
        assert!(
            pam_content.contains("PAM_SUCCESS") || pam_content.contains("pam_soos.so"),
            "pam_integration_test.sh must test PAM module integration"
        );
        assert!(
            pam_content.contains("PAM_IGNORE") || pam_content.contains("password"),
            "pam_integration_test.sh must test fallback to password authentication"
        );

        // Verify multi_user_test.sh covers multi-user and cross-user rejection
        let multi_content =
            fs::read_to_string(&multi_user_script).expect("read multi_user_test.sh");
        assert!(
            multi_content.contains("cross")
                || multi_content.contains("User B")
                || multi_content.contains("mismatch"),
            "multi_user_test.sh must test cross-user isolation and rejection"
        );

        // Verify adversarial_test.sh covers presentation attacks
        let adv_content =
            fs::read_to_string(&adversarial_script).expect("read adversarial_test.sh");
        for attack in ["photo", "screen", "video"] {
            assert!(
                adv_content.to_lowercase().contains(attack),
                "adversarial_test.sh must evaluate presentation attack type '{}'",
                attack
            );
        }

        // Verify all scripts handle --help cleanly with exit code 0
        for script in [
            &enrollment_script,
            &pam_script,
            &multi_user_script,
            &adversarial_script,
        ] {
            let output = std::process::Command::new("bash")
                .arg(script)
                .arg("--help")
                .output()
                .expect("execute script --help");
            assert!(
                output.status.success(),
                "Script {:?} --help must exit with status 0",
                script.file_name()
            );
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                !stdout.trim().is_empty(),
                "Script {:?} --help must print usage information to stdout",
                script.file_name()
            );
        }
    }

    /// Invariant: `adversarial_test.sh --mock` is a simulation and never fabricates PAD metrics
    /// (review finding PAD-06 / GitHub #172). The mock branch must not assign attack or bona fide
    /// counters, must announce itself as a simulation and must exit before the APCER / BPCER
    /// report; no mode may claim a "100%" rejection rate.
    #[test]
    fn test_adversarial_mock_mode_never_fabricates_pad_metrics() {
        let script = workspace_root().join("tests/physical/adversarial_test.sh");
        let content = fs::read_to_string(&script).expect("read adversarial_test.sh");

        assert!(
            content.contains("SIMULATION \u{2013} no security metrics"),
            "adversarial_test.sh --mock must print 'SIMULATION \u{2013} no security metrics'"
        );
        assert!(
            !content.contains("100% of presentation attacks"),
            "adversarial_test.sh must never claim a 100% presentation attack rejection rate"
        );
        assert!(
            content.contains("pad_real_model_tests"),
            "adversarial_test.sh --mock must point at the real-model PAD evidence target"
        );

        let start = content
            .find("if [[ \"${USE_MOCK}\" == \"true\" ]]; then")
            .expect("adversarial_test.sh must have an explicit mock branch");
        let rest = &content[start..];
        let end = rest
            .find("\nelse\n")
            .expect("mock branch must be followed by the physical branch");
        let mock_branch = &rest[..end];
        for counter in [
            "ATTACKS_TESTED=",
            "ATTACKS_REJECTED=",
            "ATTACKS_ACCEPTED=",
            "BONA_FIDE_TESTED=",
            "BONA_FIDE_ACCEPTED=",
            "BONA_FIDE_REJECTED=",
        ] {
            assert!(
                !mock_branch.contains(counter),
                "adversarial_test.sh mock branch must not fabricate counter '{counter}'"
            );
        }
        assert!(
            mock_branch.contains("exit 0"),
            "adversarial_test.sh mock branch must exit before the APCER / BPCER report"
        );
    }

    /// Invariant: Distribution-Specific Deployment Validation Suite (Issue #32 / GitHub #71)
    #[test]
    fn test_distro_validation_suite_spec() {
        let root = workspace_root();
        let distro_dir = root.join("tests/distro");
        assert!(
            distro_dir.exists(),
            "tests/distro/ directory must exist for distribution validation suite"
        );

        let deb_script = distro_dir.join("debian_ubuntu_test.sh");
        let fedora_script = distro_dir.join("fedora_rhel_test.sh");
        let arch_script = distro_dir.join("arch_linux_test.sh");
        let runner_script = distro_dir.join("run_distro_validation.sh");
        let distro_doc = root.join("Docs/DISTRIBUTION_DEPLOYMENT.md");

        assert!(
            deb_script.exists(),
            "tests/distro/debian_ubuntu_test.sh must exist (Sub-issue #32.1)"
        );
        assert!(
            fedora_script.exists(),
            "tests/distro/fedora_rhel_test.sh must exist (Sub-issue #32.2)"
        );
        assert!(
            arch_script.exists(),
            "tests/distro/arch_linux_test.sh must exist (Sub-issue #32.3)"
        );
        assert!(
            runner_script.exists(),
            "tests/distro/run_distro_validation.sh must exist"
        );
        assert!(
            distro_doc.exists(),
            "Docs/DISTRIBUTION_DEPLOYMENT.md must exist"
        );

        // Verify executable permissions on all shell scripts
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for script in [&deb_script, &fedora_script, &arch_script, &runner_script] {
                let meta = fs::metadata(script).expect("script metadata");
                assert_ne!(
                    meta.permissions().mode() & 0o111,
                    0,
                    "Script {:?} must have executable permissions",
                    script.file_name()
                );
            }
        }

        // Verify strict bash error flags on all scripts
        for script in [&deb_script, &fedora_script, &arch_script, &runner_script] {
            let content = fs::read_to_string(script).expect("read script");
            assert!(
                content.starts_with("#!/usr/bin/env bash") || content.starts_with("#!/bin/bash"),
                "Script {:?} must start with bash shebang",
                script.file_name()
            );
            assert!(
                content.contains("set -euo pipefail"),
                "Script {:?} must enable strict bash error flags 'set -euo pipefail'",
                script.file_name()
            );
        }

        // Verify debian_ubuntu_test.sh covers package/install, enrollment, PAM auth, fallback, rollback
        let deb_content = fs::read_to_string(&deb_script).expect("read debian_ubuntu_test.sh");
        for needle in ["install", "enroll", "PAM_SUCCESS", "password", "rollback"] {
            assert!(
                deb_content.to_lowercase().contains(&needle.to_lowercase()),
                "debian_ubuntu_test.sh must cover '{}'",
                needle
            );
        }

        // Verify fedora_rhel_test.sh covers authselect, pam_faillock, sudo, gdm
        let fedora_content = fs::read_to_string(&fedora_script).expect("read fedora_rhel_test.sh");
        for needle in ["authselect", "pam_faillock", "sudo", "gdm"] {
            assert!(
                fedora_content.contains(needle),
                "fedora_rhel_test.sh must cover '{}'",
                needle
            );
        }

        // Verify arch_linux_test.sh covers PKGBUILD/pacman, system-auth, swaylock/hyprlock
        let arch_content = fs::read_to_string(&arch_script).expect("read arch_linux_test.sh");
        for needle in ["system-auth", "swaylock"] {
            assert!(
                arch_content.contains(needle),
                "arch_linux_test.sh must cover '{}'",
                needle
            );
        }
        assert!(
            arch_content.contains("PKGBUILD") || arch_content.contains("pacman"),
            "arch_linux_test.sh must cover PKGBUILD or pacman"
        );

        // Verify Docs/DISTRIBUTION_DEPLOYMENT.md documents all 3 distribution families and procedures
        let doc_content = fs::read_to_string(&distro_doc).expect("read DISTRIBUTION_DEPLOYMENT.md");
        for topic in [
            "Debian",
            "Ubuntu",
            "Fedora",
            "RHEL",
            "Arch",
            "authselect",
            "pam_faillock",
            "swaylock",
            "rollback",
        ] {
            assert!(
                doc_content.contains(topic),
                "Docs/DISTRIBUTION_DEPLOYMENT.md must document '{}'",
                topic
            );
        }

        // Verify all scripts handle --help cleanly with exit code 0 and non-empty output
        for script in [&deb_script, &fedora_script, &arch_script, &runner_script] {
            let output = std::process::Command::new("bash")
                .arg(script)
                .arg("--help")
                .output()
                .expect("execute script --help");
            assert!(
                output.status.success(),
                "Script {:?} --help must exit with status 0",
                script.file_name()
            );
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                !stdout.trim().is_empty(),
                "Script {:?} --help must print usage information to stdout",
                script.file_name()
            );
        }
    }

    /// Extracts one `[section]` of a TOML document as raw text (up to the next `[` header).
    fn toml_section<'a>(content: &'a str, header: &str) -> &'a str {
        let start = content
            .find(header)
            .unwrap_or_else(|| panic!("TOML section '{}' not found", header));
        let body_start = start + header.len();
        let rest = &content[body_start..];
        let end = rest.find("\n[").unwrap_or(rest.len());
        &rest[..end]
    }

    /// Returns true if a line is TOML/shell content rather than a comment or blank line.
    fn is_code_line(line: &str) -> bool {
        let trimmed = line.trim();
        !trimmed.is_empty() && !trimmed.starts_with('#')
    }

    /// PAM-01 / TCI-01 (GitHub #148) — The shipped `pam_soos.so` must be built with
    /// `panic = "unwind"`: under `panic = "abort"` every `catch_unwind` in the module is a
    /// no-op and a panic aborts the host login process (gdm, sudo, login) instead of
    /// degrading to `PAM_IGNORE` (ARCHITECTURE.md invariant 5).
    ///
    /// The artifact is produced by `[profile.release]` in every packaging path, so that profile
    /// is the single source of truth: it must say `panic = "unwind"` explicitly, and no
    /// packaging or Docker build command may select another profile.
    #[test]
    fn test_release_profile_unwinds_so_pam_catch_unwind_is_effective() {
        let root = workspace_root();
        let root_cargo = root.join("Cargo.toml");
        let content = fs::read_to_string(&root_cargo)
            .unwrap_or_else(|e| panic!("Error reading {}: {}", root_cargo.display(), e));

        let release = toml_section(&content, "[profile.release]");
        let panic_lines: Vec<&str> = release
            .lines()
            .filter(|l| is_code_line(l) && l.trim().starts_with("panic"))
            .collect();

        assert_eq!(
            panic_lines.len(),
            1,
            "SECURITY VIOLATION (PAM-01): [profile.release] must declare the panic strategy exactly once, found: {:?}",
            panic_lines
        );
        assert_eq!(
            panic_lines[0].trim(),
            "panic = \"unwind\"",
            "SECURITY VIOLATION (PAM-01): [profile.release] must set panic = \"unwind\" so that catch_unwind in pam_soos.so is effective (found: {})",
            panic_lines[0].trim()
        );

        // No profile in the workspace may reintroduce abort: the PAM cdylib inherits whatever
        // profile the packaging scripts select, and `panic` cannot be overridden per package.
        let manifests = [
            root_cargo.clone(),
            root.join("crates").join("pam").join("Cargo.toml"),
        ];
        for manifest in manifests {
            let text = fs::read_to_string(&manifest)
                .unwrap_or_else(|e| panic!("Error reading {}: {}", manifest.display(), e));
            let abort_lines: Vec<&str> = text
                .lines()
                .filter(|l| is_code_line(l) && l.replace(' ', "").starts_with("panic=\"abort\""))
                .collect();
            assert!(
                abort_lines.is_empty(),
                "SECURITY VIOLATION (PAM-01): {} must not set panic = \"abort\" in any profile: {:?}",
                manifest.display(),
                abort_lines
            );
        }

        // Every production build path must use the plain release profile (no `--profile <x>`),
        // otherwise the artifact could silently come from a profile with different semantics.
        let build_paths = [
            "scripts/build_deb.sh",
            "scripts/build_rpm.sh",
            "scripts/build_arch.sh",
            "scripts/build_packages.sh",
            "packaging/debian/rules",
            "packaging/rpm/soos.spec",
            "packaging/arch/PKGBUILD",
            "tests/docker/test_suite.sh",
            "tests/docker/test_packages.sh",
        ];
        for rel in build_paths {
            let path = root.join(rel);
            let text = fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("Error reading {}: {}", path.display(), e));
            // Command lines only (usage text such as "Skip cargo build step" is not a build).
            let builds: Vec<&str> = text
                .lines()
                .filter(|l| l.trim_start().starts_with("cargo build"))
                .collect();
            assert!(
                !builds.is_empty(),
                "{} must contain at least one 'cargo build' invocation",
                rel
            );
            for line in builds {
                assert!(
                    line.contains("--release"),
                    "PACKAGING VIOLATION (PAM-01): {} builds without --release: '{}'",
                    rel,
                    line.trim()
                );
                assert!(
                    !line.contains("--profile"),
                    "PACKAGING VIOLATION (PAM-01): {} selects a custom profile; the PAM artifact must come from [profile.release]: '{}'",
                    rel,
                    line.trim()
                );
            }
        }
    }

    /// PAM-01 (GitHub #148) — The test-only fault-injection hook of `soos-pam` must be an
    /// opt-in Cargo feature that is never part of `default`, never referenced by any packaging,
    /// install or CI build command, and whose production call sites are `cfg`-gated.
    #[test]
    fn test_pam_fault_injection_feature_is_opt_in_and_never_packaged() {
        let root = workspace_root();
        let pam_cargo = root.join("crates").join("pam").join("Cargo.toml");
        let content = fs::read_to_string(&pam_cargo)
            .unwrap_or_else(|e| panic!("Error reading {}: {}", pam_cargo.display(), e));

        assert!(
            content.contains("[features]"),
            "crates/pam/Cargo.toml must declare a [features] table for the fault-injection hook"
        );
        let features = toml_section(&content, "[features]");
        let feature_line = features
            .lines()
            .find(|l| is_code_line(l) && l.trim().starts_with("fault-injection"))
            .expect("crates/pam/Cargo.toml must declare the 'fault-injection' feature");
        assert_eq!(
            feature_line.replace(' ', "").trim(),
            "fault-injection=[]",
            "The fault-injection feature must not pull any dependency or other feature"
        );
        let default_line = features
            .lines()
            .find(|l| is_code_line(l) && l.trim().starts_with("default"));
        if let Some(default_line) = default_line {
            assert!(
                !default_line.contains("fault-injection"),
                "SECURITY VIOLATION: fault-injection must never be a default feature: '{}'",
                default_line.trim()
            );
        }

        // Production code: the hook module and its call sites are compiled only under the feature.
        let lib_rs = root.join("crates").join("pam").join("src").join("lib.rs");
        let lib_src = fs::read_to_string(&lib_rs)
            .unwrap_or_else(|e| panic!("Error reading {}: {}", lib_rs.display(), e));
        let prod = extract_production_code(&lib_src);
        assert!(
            prod.contains("#[cfg(feature = \"fault-injection\")]\npub mod fault_injection;"),
            "crates/pam/src/lib.rs must declare `pub mod fault_injection;` guarded by #[cfg(feature = \"fault-injection\")]"
        );
        let hook_calls = prod.matches("fault_injection::").count();
        assert!(
            hook_calls >= 1,
            "crates/pam/src/lib.rs must invoke the fault-injection hook inside the catch_unwind region"
        );
        assert_eq!(
            prod.matches("#[cfg(feature = \"fault-injection\")]").count(),
            hook_calls + 1,
            "Every reference to fault_injection in crates/pam/src/lib.rs must be preceded by #[cfg(feature = \"fault-injection\")]"
        );

        // Packaging, install and CI must never enable the feature.
        let never_enable = [
            "scripts/build_deb.sh",
            "scripts/build_rpm.sh",
            "scripts/build_arch.sh",
            "scripts/build_packages.sh",
            "scripts/install.sh",
            "packaging/debian/rules",
            "packaging/rpm/soos.spec",
            "packaging/arch/PKGBUILD",
            "tests/docker/test_packages.sh",
            ".github/workflows/ci.yml",
            "Dockerfile",
            "tests/docker/Dockerfile.ubuntu",
            "tests/docker/Dockerfile.fedora",
            "tests/docker/Dockerfile.arch",
        ];
        for rel in never_enable {
            let path = root.join(rel);
            let text = fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("Error reading {}: {}", path.display(), e));
            let offending: Vec<&str> = text
                .lines()
                .filter(|l| is_code_line(l) && l.contains("fault-injection"))
                .collect();
            assert!(
                offending.is_empty(),
                "SECURITY VIOLATION: {} must never enable the fault-injection feature: {:?}",
                rel,
                offending
            );
        }
    }

    /// PAM-01 (GitHub #148) — The Docker matrix must load the *release-built* `pam_soos.so`
    /// (same `[profile.release]` as packaging, plus the opt-in fault-injection feature built
    /// into a separate target directory) and prove that a panic inside the module returns
    /// `PAM_IGNORE` with password fallback instead of aborting the PAM host process.
    #[test]
    fn test_pam_docker_suite_proves_release_panic_returns_pam_ignore() {
        let root = workspace_root();
        let suite = root.join("tests").join("docker").join("test_suite.sh");
        let text = fs::read_to_string(&suite)
            .unwrap_or_else(|e| panic!("Error reading {}: {}", suite.display(), e));

        let build_lines: Vec<&str> = text
            .lines()
            .filter(|l| {
                is_code_line(l) && l.contains("cargo build") && l.contains("fault-injection")
            })
            .collect();
        assert_eq!(
            build_lines.len(),
            1,
            "test_suite.sh must build the fault-injection variant of soos-pam exactly once: {:?}",
            build_lines
        );
        let build = build_lines[0];
        for required in [
            "--release",
            "-p soos-pam",
            "--features fault-injection",
            "--target-dir target/fault-injection",
        ] {
            assert!(
                build.contains(required),
                "test_suite.sh fault-injection build must contain '{}': '{}'",
                required,
                build.trim()
            );
        }

        for required in [
            "T10",
            "fault_inject=panic",
            "fault_inject=overflow",
            "pam_soos_fault.so",
            "134",
        ] {
            assert!(
                text.contains(required),
                "test_suite.sh must contain '{}' for the release panic-safety case (T10)",
                required
            );
        }

        let matrix_doc = root.join("Docs").join("PAM_DOCKER_TEST_MATRIX.md");
        let doc = fs::read_to_string(&matrix_doc)
            .unwrap_or_else(|e| panic!("Error reading {}: {}", matrix_doc.display(), e));
        assert!(
            doc.contains("T10") && doc.contains("fault_inject=panic"),
            "Docs/PAM_DOCKER_TEST_MATRIX.md must document the T10 release panic-safety case"
        );
    }

    /// Invariant (GitHub #146, PAD-01): `DEFAULT_MINIFASNET_LIVE_CLASS_INDEX` is the single
    /// source of truth for the MiniFASNet live class. Production code must construct
    /// `OrtPadDetector` with `OrtPadDetector::new`; the explicit-index constructors
    /// (`new_with_class_index`, `with_live_class_index`) are test-only. A production override
    /// silently inverts anti-spoofing (walkthrough 72 fixed the constant, the daemon and the
    /// enrollment CLI kept a literal `2` = ScreenReplay).
    #[test]
    fn test_no_pad_live_class_index_override_outside_tests() {
        let root = workspace_root();
        let crates_dir = root.join("crates");
        assert!(crates_dir.is_dir(), "crates/ directory must exist");

        let definition_file = crates_dir.join("inference-ort/src/pad.rs");
        let definition_source =
            fs::read_to_string(&definition_file).expect("read crates/inference-ort/src/pad.rs");
        assert!(
            definition_source.contains("pub const DEFAULT_MINIFASNET_LIVE_CLASS_INDEX: usize = 1;"),
            "DEFAULT_MINIFASNET_LIVE_CLASS_INDEX must be defined as 1 in crates/inference-ort/src/pad.rs"
        );

        let forbidden = ["new_with_class_index(", "with_live_class_index("];
        let mut src_files = Vec::new();
        for entry in fs::read_dir(&crates_dir).expect("read crates/") {
            let crate_dir = entry.expect("crate dir entry").path();
            let src_dir = crate_dir.join("src");
            if src_dir.is_dir() {
                collect_rs_files(&src_dir, &mut src_files);
            }
        }
        assert!(
            !src_files.is_empty(),
            "At least one production source file must be scanned"
        );

        let mut violations = Vec::new();
        let mut construction_sites = 0usize;
        for file in &src_files {
            let source = fs::read_to_string(file).expect("read production source file");
            let production = extract_production_code(&source);
            let rel = file
                .strip_prefix(&root)
                .unwrap_or(file)
                .display()
                .to_string();
            for (line_no, line) in production.lines().enumerate() {
                let trimmed = line.trim();
                if trimmed.starts_with("//") {
                    continue;
                }
                if trimmed.contains("OrtPadDetector::new(") {
                    construction_sites += 1;
                }
                for pattern in forbidden {
                    if !trimmed.contains(pattern) {
                        continue;
                    }
                    // The definitions in pad.rs are the only permitted occurrences.
                    let is_definition = *file == definition_file
                        && trimmed.starts_with("pub fn ")
                        && trimmed.contains(pattern);
                    if !is_definition {
                        violations.push(format!("{rel}:{}: {trimmed}", line_no + 1));
                    }
                }
            }
        }

        assert!(
            violations.is_empty(),
            "Production code must not override the MiniFASNet live class index \
             (use OrtPadDetector::new so DEFAULT_MINIFASNET_LIVE_CLASS_INDEX is the single source of truth):\n{}",
            violations.join("\n")
        );
        assert!(
            construction_sites >= 3,
            "Expected the daemon, the enrollment CLI and the GUI to construct OrtPadDetector::new, found {construction_sites} site(s)"
        );
    }

    /// Files an authselect custom profile must ship so that activating it never leaves a
    /// generated system file empty (authselect writes every managed file from the profile).
    const AUTHSELECT_PROFILE_FILES: [&str; 10] = [
        "README",
        "REQUIREMENTS",
        "system-auth",
        "password-auth",
        "nsswitch.conf",
        "fingerprint-auth",
        "smartcard-auth",
        "postlogin",
        "dconf-db",
        "dconf-locks",
    ];

    /// Returns the byte offset of `needle` in `haystack`, failing with `what` when absent.
    fn offset_of(haystack: &str, needle: &str, what: &str) -> usize {
        haystack
            .find(needle)
            .unwrap_or_else(|| panic!("{what}: '{needle}' not found"))
    }

    /// `DEFAULT_TIMEOUT_MS` of the PAM module, read from `crates/pam/src/config.rs`
    /// (GitHub #185: packaged rules rely on the module default instead of a literal).
    fn pam_default_timeout_ms() -> u64 {
        let source = fs::read_to_string(workspace_root().join("crates/pam/src/config.rs"))
            .expect("read crates/pam/src/config.rs");
        source
            .lines()
            .find_map(|l| {
                l.trim()
                    .strip_prefix("pub const DEFAULT_TIMEOUT_MS: u64 = ")
                    .and_then(|v| v.trim_end_matches(';').trim().parse().ok())
            })
            .expect("DEFAULT_TIMEOUT_MS must be defined in crates/pam/src/config.rs")
    }

    /// Whether `line` is the primary soos rule (`[success=done default=ignore] pam_soos.so`,
    /// whitespace-insensitive, not the password-failed event rule) and relies on the module
    /// default deadline: no `timeout_ms=` argument, or `timeout_ms=<DEFAULT_TIMEOUT_MS>`
    /// (GitHub #185, user-approved assertion change 2026-09-30).
    fn is_default_timeout_primary_soos_rule(line: &str) -> bool {
        is_default_timeout_soos_rule_with_control(line, PRIMARY_SOOS_CONTROL)
    }

    /// Control of the primary soos rule on Fedora and in the GDM managed block. Fedora keeps
    /// `done` because its stock `pam_unix.so` is `sufficient`, so the password path already
    /// ends a caller that splices `system-auth` (verifier correction on GitHub #574).
    const PRIMARY_SOOS_CONTROL: &str = "[success=done default=ignore]";

    /// Control of the primary soos rule in the Debian/Ubuntu `pam-auth-update` profile
    /// (GitHub #574 PSTK-01): `end` is the symbolic marker pam-auth-update rewrites into a
    /// numeric jump onto the generated success block (`pam_permit.so`), the convention of
    /// Debian's own `unix` profile and of libpam-fprintd. No literal `success=N` is written
    /// (fix-design caveat G302-03).
    const DEBIAN_PRIMARY_SOOS_CONTROL: &str = "[success=end default=ignore]";

    /// Control of the Arch primary soos rule: jumps onto `pam_permit.so` so that `pam_env.so`
    /// and `pam_faillock.so authsucc` run after a face match (GitHub #318, owner-approved
    /// Arch-only change from `success=done`, ADR 2026-10-02 "Arch Face Match Runs the Stock
    /// Success Path").
    const ARCH_PRIMARY_SOOS_CONTROL: &str = "[success=4 default=ignore]";

    /// [`is_default_timeout_primary_soos_rule`] with an explicit `control`.
    fn is_default_timeout_soos_rule_with_control(line: &str, control: &str) -> bool {
        let normalized = line.split_whitespace().collect::<Vec<_>>().join(" ");
        let Some(module_at) = normalized.find("pam_soos.so") else {
            return false;
        };
        if !normalized[..module_at].contains(control) {
            return false;
        }
        let default_arg = format!("timeout_ms={}", pam_default_timeout_ms());
        let args: Vec<&str> = normalized[module_at + "pam_soos.so".len()..]
            .split_whitespace()
            .collect();
        !args.iter().any(|a| a.starts_with("event="))
            && args
                .iter()
                .filter(|a| a.starts_with("timeout_ms="))
                .all(|a| *a == default_arg)
    }

    /// Byte offset of `pam_soos.so` on the primary soos rule of `content` (see
    /// [`is_default_timeout_primary_soos_rule`]); panics with `what` when absent.
    fn primary_soos_rule_offset(content: &str, what: &str) -> usize {
        soos_rule_offset_with_control(content, what, PRIMARY_SOOS_CONTROL)
    }

    /// [`primary_soos_rule_offset`] with an explicit `control`.
    fn soos_rule_offset_with_control(content: &str, what: &str, control: &str) -> usize {
        let mut offset = 0;
        for line in content.split_inclusive('\n') {
            if is_default_timeout_soos_rule_with_control(line, control) {
                let module_at = line.find("pam_soos.so").expect("rule names pam_soos.so");
                return offset + module_at;
            }
            offset += line.len();
        }
        panic!("{what}: no primary `{control} pam_soos.so` rule relying on the default timeout");
    }

    /// Collects the feature names referenced by authselect conditionals
    /// (`{include if "x"}`, `{if "x":...}`, `{exclude if "x"}`, `{continue if "x"}`).
    fn referenced_features(template: &str) -> std::collections::BTreeSet<String> {
        let mut features = std::collections::BTreeSet::new();
        for (idx, _) in template.match_indices("{") {
            let rest = &template[idx..];
            let Some(end) = rest.find('}') else { continue };
            let block = &rest[..end];
            let is_conditional = block.starts_with("{include if ")
                || block.starts_with("{exclude if ")
                || block.starts_with("{continue if ")
                || block.starts_with("{if ");
            if !is_conditional {
                continue;
            }
            let mut parts = block.split('"');
            parts.next();
            while let (Some(name), Some(_)) = (parts.next(), parts.next()) {
                features.insert(name.to_string());
            }
        }
        features
    }

    /// Invariant: Fedora authselect profile is complete (Issue ONB-02 / GitHub #145)
    ///
    /// `authselect select custom/soos` regenerates every managed file from the profile
    /// directory. A profile shipping only `system-auth`/`password-auth` empties
    /// `/etc/nsswitch.conf` on activation. The profile must therefore ship the full
    /// `local` layout and use real authselect conditional syntax.
    #[test]
    fn test_fedora_authselect_profile_is_complete() {
        let root = workspace_root();
        let profile_dir = root.join("packaging/pam/fedora/soos");
        assert!(
            profile_dir.is_dir(),
            "packaging/pam/fedora/soos must be a directory"
        );

        for name in AUTHSELECT_PROFILE_FILES {
            let path = profile_dir.join(name);
            assert!(
                path.is_file(),
                "authselect profile file '{name}' is missing from packaging/pam/fedora/soos"
            );
            let content = fs::read_to_string(&path).expect("read profile file");
            assert!(
                !content.contains("{?"),
                "'{name}' uses the unsupported '{{?feature:...}}' syntax; use \
                 '{{include if \"feature\"}}' (authselect-profiles(5))"
            );
        }

        let nsswitch =
            fs::read_to_string(profile_dir.join("nsswitch.conf")).expect("read nsswitch.conf");
        for database in ["passwd:", "shadow:", "group:", "hosts:", "services:"] {
            assert!(
                nsswitch.lines().any(|l| l.starts_with(database)),
                "nsswitch.conf template must define the '{database}' database"
            );
        }
        assert!(
            nsswitch.contains("hosts:") && nsswitch.contains("resolve [!UNAVAIL=return] dns"),
            "nsswitch.conf template must keep the systemd-resolved hosts chain"
        );

        let readme = fs::read_to_string(profile_dir.join("README")).expect("read README");
        assert!(
            readme.contains("AVAILABLE OPTIONAL FEATURES"),
            "README must declare its optional features under 'AVAILABLE OPTIONAL FEATURES'"
        );
        assert!(
            readme.contains("with-faillock::"),
            "README must declare the 'with-faillock' feature (otherwise \
             'authselect select custom/soos with-faillock' is rejected)"
        );

        // Every feature referenced by a template must be declared in the README,
        // otherwise authselect rejects it with "Unknown profile feature".
        let mut referenced = std::collections::BTreeSet::new();
        for name in AUTHSELECT_PROFILE_FILES {
            if name == "README" {
                continue;
            }
            let content = fs::read_to_string(profile_dir.join(name)).expect("read template");
            referenced.extend(referenced_features(&content));
        }
        assert!(
            referenced.contains("with-faillock"),
            "templates must reference the 'with-faillock' feature"
        );
        for feature in &referenced {
            assert!(
                readme.contains(&format!("{feature}::")),
                "feature '{feature}' is referenced by a template but not declared in README"
            );
        }
    }

    /// Invariant: Fedora authselect profile preserves pam_faillock ordering
    /// (Issue ONB-02 / GitHub #145, auditor checklist item 8)
    ///
    /// Generated stacks must contain `pam_faillock.so preauth` before `pam_soos.so`,
    /// `pam_soos.so` before `pam_unix.so`, `pam_faillock.so authfail` after `pam_unix.so`
    /// and the account-phase `pam_faillock.so`, all gated by `{include if "with-faillock"}`.
    #[test]
    fn test_fedora_authselect_profile_preserves_faillock_ordering() {
        let root = workspace_root();
        let profile_dir = root.join("packaging/pam/fedora/soos");
        let include_if = "{include if \"with-faillock\"}";

        for template in ["system-auth", "password-auth"] {
            let content = fs::read_to_string(profile_dir.join(template)).expect("read template");
            let ctx = format!("packaging/pam/fedora/soos/{template}");

            let preauth = offset_of(&content, "pam_faillock.so preauth silent", &ctx);
            let soos = primary_soos_rule_offset(&content, &ctx);
            let unix = offset_of(&content, "pam_unix.so", &ctx);
            let authfail = offset_of(&content, "pam_faillock.so authfail", &ctx);
            let event = offset_of(&content, "pam_soos.so event=password-failed", &ctx);

            assert!(
                preauth < soos,
                "{ctx}: faillock preauth must precede pam_soos"
            );
            assert!(soos < unix, "{ctx}: pam_soos must precede pam_unix");
            assert!(
                unix < authfail,
                "{ctx}: faillock authfail must follow pam_unix"
            );
            assert!(
                unix < event,
                "{ctx}: password-failed event must follow pam_unix"
            );
            assert!(
                content
                    .lines()
                    .any(|l| l.starts_with("auth") && is_default_timeout_primary_soos_rule(l)),
                "{ctx}: pam_soos primary line must be [success=done default=ignore]"
            );
            assert!(
                content.lines().any(|l| l.starts_with("auth")
                    && l.contains("optional")
                    && l.contains("pam_soos.so event=password-failed timeout_ms=20")),
                "{ctx}: password-failed line must be 'auth optional ... timeout_ms=20'"
            );

            // Each pam_faillock line must be conditional on the declared feature.
            let faillock_lines: Vec<&str> = content
                .lines()
                .filter(|l| l.contains("pam_faillock.so"))
                .collect();
            assert_eq!(
                faillock_lines.len(),
                3,
                "{ctx}: expected preauth, authfail and account pam_faillock lines"
            );
            for line in &faillock_lines {
                assert!(
                    line.trim_end().ends_with(include_if),
                    "{ctx}: pam_faillock line must end with {include_if}: '{line}'"
                );
            }
            assert!(
                faillock_lines
                    .iter()
                    .any(|l| l.starts_with("account") && !l.contains("preauth")),
                "{ctx}: account phase must run pam_faillock.so"
            );

            // The password fallback must remain reachable: pam_unix stays `sufficient`,
            // and no `[default=die]` control can short-circuit the stack before pam_deny.
            assert!(
                content.lines().any(|l| l.starts_with("auth")
                    && l.contains("sufficient")
                    && l.contains("pam_unix.so")),
                "{ctx}: pam_unix.so auth line must be 'sufficient'"
            );
            assert!(
                !content.contains("[default=die]"),
                "{ctx}: '[default=die]' would skip the password-failed event"
            );
            assert!(
                content
                    .lines()
                    .any(|l| l.starts_with("auth") && l.contains("pam_deny.so")),
                "{ctx}: auth stack must end with pam_deny.so"
            );
        }
    }

    /// Invariant: activation, validation and rollback of the Fedora profile are
    /// scripted and documented with commands authselect accepts (Issue ONB-02 / GitHub #145)
    #[test]
    fn test_fedora_authselect_activation_and_rollback_are_scripted() {
        let root = workspace_root();
        let activation = "authselect select custom/soos with-faillock --force";

        // 1. Documentation uses the supported activation command and real syntax.
        for doc in [
            "Docs/DISTRIBUTION_DEPLOYMENT.md",
            "Docs/PACKAGING_AND_PROVISIONING.md",
        ] {
            let content = fs::read_to_string(root.join(doc)).expect("read doc");
            assert!(
                content.contains(activation),
                "{doc} must document '{activation}'"
            );
            assert!(
                !content.contains("{?with-faillock"),
                "{doc} must not show the unsupported '{{?with-faillock:...}}' syntax"
            );
            assert!(
                content.contains("authselect.previous"),
                "{doc} must document the recorded previous profile used for rollback"
            );
        }

        // 2. install.sh records the previously selected profile; uninstall.sh restores it
        //    before deleting the custom profile directory.
        let install = fs::read_to_string(root.join("scripts/install.sh")).expect("read install");
        assert!(
            install.contains("authselect current --raw") && install.contains("authselect.previous"),
            "scripts/install.sh must record 'authselect current --raw' into authselect.previous"
        );
        let uninstall =
            fs::read_to_string(root.join("scripts/uninstall.sh")).expect("read uninstall");
        assert!(
            uninstall.contains("authselect.previous") && uninstall.contains("authselect select"),
            "scripts/uninstall.sh must restore the recorded profile with 'authselect select'"
        );
        let restore_pos = offset_of(&uninstall, "authselect select", "uninstall.sh");
        let remove_pos = offset_of(&uninstall, "rm -rf \"${FEDORA_AUTH_DIR}\"", "uninstall.sh");
        assert!(
            restore_pos < remove_pos,
            "scripts/uninstall.sh must restore the previous profile before removing custom/soos"
        );

        // 3. RPM scriptlets implement the same record/restore contract.
        let spec = fs::read_to_string(root.join("packaging/rpm/soos.spec")).expect("read spec");
        // Section headers start a line; comments may mention other scriptlets.
        let post = offset_of(&spec, "\n%post\n", "soos.spec");
        let preun = offset_of(&spec, "\n%preun\n", "soos.spec");
        let postun = offset_of(&spec, "\n%postun\n", "soos.spec");
        assert!(post < preun && preun < postun, "soos.spec scriptlet order");
        let post_section = &spec[post..preun];
        let preun_section = &spec[preun..postun];
        assert!(
            post_section.contains("authselect current --raw")
                && post_section.contains("authselect.previous"),
            "soos.spec %post must record the current authselect profile"
        );
        assert!(
            preun_section.contains("authselect select")
                && preun_section.contains("authselect.previous"),
            "soos.spec %preun must restore the recorded authselect profile"
        );
        assert!(
            spec.contains("%ghost %{_sysconfdir}/soos/authselect.previous"),
            "soos.spec must own authselect.previous as a %ghost file"
        );

        // 4. The distribution test activates the profile for real instead of tolerating
        //    an `authselect check` failure.
        let fedora_test = fs::read_to_string(root.join("tests/distro/fedora_rhel_test.sh"))
            .expect("read fedora_rhel_test.sh");
        assert!(
            !fedora_test.contains("authselect check || true"),
            "fedora_rhel_test.sh must not ignore 'authselect check' failures"
        );
        assert!(
            fedora_test.contains(activation),
            "fedora_rhel_test.sh must activate the profile with '{activation}'"
        );
        assert!(
            fedora_test.contains("/etc/nsswitch.conf"),
            "fedora_rhel_test.sh must verify /etc/nsswitch.conf after activation"
        );

        // 5. A Dockerized Fedora validation exists, is strict and is wired into run_tests.sh.
        let docker_test = root.join("tests/docker/authselect_profile_test.sh");
        assert!(
            docker_test.is_file(),
            "tests/docker/authselect_profile_test.sh must exist"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let meta = fs::metadata(&docker_test).expect("docker test metadata");
            assert_ne!(
                meta.permissions().mode() & 0o111,
                0,
                "tests/docker/authselect_profile_test.sh must be executable"
            );
        }
        let docker_content = fs::read_to_string(&docker_test).expect("read docker test");
        assert!(
            docker_content.starts_with("#!/usr/bin/env bash")
                && docker_content.contains("set -euo pipefail"),
            "authselect_profile_test.sh must be a strict bash script"
        );
        for needle in [
            activation,
            "authselect check",
            "/etc/nsswitch.conf",
            "pam_faillock.so preauth",
            "pam_faillock.so authfail",
            "pamtester",
            "scripts/uninstall.sh",
        ] {
            assert!(
                docker_content.contains(needle),
                "authselect_profile_test.sh must cover '{needle}'"
            );
        }
        let run_tests = fs::read_to_string(root.join("run_tests.sh")).expect("read run_tests.sh");
        assert!(
            run_tests.contains("authselect_profile_test.sh"),
            "run_tests.sh must expose the authselect profile test"
        );
        let ci = fs::read_to_string(root.join(".github/workflows/ci.yml")).expect("read ci.yml");
        assert!(
            ci.contains("authselect_profile_test.sh"),
            "ci.yml must run the Fedora authselect profile test"
        );
    }

    /// Returns the body of the first `fn <name>(` or `fn <name><` in `source` (brace matched).
    fn function_body<'a>(source: &'a str, name: &str) -> Option<&'a str> {
        let start = source
            .find(&format!("fn {name}("))
            .or_else(|| source.find(&format!("fn {name}<")))?;
        let open = start + source[start..].find('{')?;
        let mut depth = 0usize;
        for (offset, ch) in source[open..].char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(&source[open..=open + offset]);
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// Candid review finding 3 (GitHub #152): the daemon's production camera resolution must
    /// go through `resolve_pipeline_camera`, the function the parity tests exercise, so that the
    /// tested path and the shipped path cannot drift apart.
    #[test]
    fn test_daemon_production_camera_resolution_uses_tested_resolver() {
        let root = workspace_root();
        let source = fs::read_to_string(root.join("crates/daemon/src/pipeline.rs"))
            .expect("read crates/daemon/src/pipeline.rs");
        let production = extract_production_code(&source);

        let init = function_body(&production, "initialize_pipeline")
            .expect("initialize_pipeline must exist in crates/daemon/src/pipeline.rs");
        assert!(
            init.contains("resolve_pipeline_camera("),
            "initialize_pipeline must resolve its camera through resolve_pipeline_camera"
        );

        let resolver = function_body(&production, "resolve_pipeline_camera")
            .expect("resolve_pipeline_camera must exist in crates/daemon/src/pipeline.rs");
        assert!(
            resolver.contains("plan_camera_device("),
            "resolve_pipeline_camera must be built on plan_camera_device (single daemon path)"
        );
        let planner = function_body(&production, "plan_camera_device")
            .expect("plan_camera_device must exist in crates/daemon/src/pipeline.rs");
        assert!(
            !planner.contains("read_dir") && !planner.contains("enumerate_capture_devices"),
            "plan_camera_device must not enumerate devices on its own"
        );
    }

    /// Candid review finding 4 (GitHub #152): exactly one bounded `/dev/v4l/by-id/` scanner.
    /// `stable_device_path` must delegate to the resolver's enumerator instead of scanning the
    /// directory with its own, different bound.
    #[test]
    fn test_single_bounded_by_id_scanner() {
        let root = workspace_root();
        let stable = fs::read_to_string(root.join("crates/camera-v4l/src/stable_path.rs"))
            .expect("read crates/camera-v4l/src/stable_path.rs");
        let stable_production = extract_production_code(&stable);
        assert!(
            !stable_production.contains("read_dir"),
            "stable_path.rs must not scan /dev/v4l/by-id itself"
        );
        assert!(
            !stable_production.contains("const MAX_BY_ID_ENTRIES"),
            "stable_path.rs must not define its own by-id bound"
        );
        assert!(
            stable_production.contains("by_id_aliases"),
            "stable_device_path must delegate to CameraEnumerator::by_id_aliases"
        );

        let resolver = fs::read_to_string(root.join("crates/camera-v4l/src/resolver.rs"))
            .expect("read crates/camera-v4l/src/resolver.rs");
        assert_eq!(
            resolver.matches("pub const MAX_BY_ID_ENTRIES").count(),
            1,
            "the single by-id bound lives in resolver.rs"
        );
    }

    /// Parses a `pam-auth-update` profile (`/usr/share/pam-configs/*`) into its
    /// single-valued header fields and the module lines of each multi-line field
    /// (`Auth`, `Auth-Initial`, ...).
    fn parse_pam_config_profile(
        content: &str,
    ) -> (
        std::collections::BTreeMap<String, String>,
        std::collections::BTreeMap<String, Vec<String>>,
    ) {
        let mut fields = std::collections::BTreeMap::new();
        let mut blocks: std::collections::BTreeMap<String, Vec<String>> =
            std::collections::BTreeMap::new();
        let mut current: Option<String> = None;
        for line in content.lines() {
            if line.starts_with([' ', '\t']) {
                if let Some(name) = &current {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        blocks
                            .entry(name.clone())
                            .or_default()
                            .push(trimmed.to_string());
                    }
                }
                continue;
            }
            let Some((key, value)) = line.split_once(':') else {
                current = None;
                continue;
            };
            let value = value.trim();
            fields.insert(key.trim().to_string(), value.to_string());
            current = Some(key.trim().to_string());
        }
        (fields, blocks)
    }

    /// Returns the bracketed/keyword control of a profile module line
    /// (`[success=done default=ignore]` or `optional`) and the module part.
    fn split_pam_control(line: &str) -> (String, String) {
        if let Some(rest) = line.strip_prefix('[') {
            let end = rest.find(']').expect("unterminated PAM control bracket");
            (
                format!("[{}]", &rest[..end]),
                rest[end + 1..].trim().to_string(),
            )
        } else {
            let mut parts = line.splitn(2, char::is_whitespace);
            let control = parts.next().unwrap_or_default().to_string();
            (control, parts.next().unwrap_or_default().trim().to_string())
        }
    }

    /// Invariant: on Debian/Ubuntu the password-failed notification profile is a
    /// Primary profile placed after pam_unix and before pam_deny, and can never
    /// grant or deny authentication by itself (Issue ONB-03 / GitHub #161).
    ///
    /// pam-auth-update emits every `Additional` profile after
    /// `auth requisite pam_deny.so`, which terminates the stack on a wrong password:
    /// such a hook is only ever reached after a SUCCESSFUL authentication.
    #[test]
    fn test_debian_notify_profile_sits_between_pam_unix_and_pam_deny() {
        const DEBIAN_UNIX_PRIORITY: u32 = 256;
        let root = workspace_root();

        let notify = fs::read_to_string(root.join("packaging/pam/debian/soos-notify"))
            .expect("read soos-notify");
        let (fields, blocks) = parse_pam_config_profile(&notify);
        assert_eq!(
            fields.get("Auth-Type").map(String::as_str),
            Some("Primary"),
            "soos-notify must be a Primary profile: Additional profiles are emitted after \
             'auth requisite pam_deny.so' and are never reached on a wrong password"
        );
        let priority: u32 = fields
            .get("Priority")
            .expect("soos-notify Priority")
            .parse()
            .expect("numeric soos-notify Priority");
        assert!(
            priority > 0 && priority < DEBIAN_UNIX_PRIORITY,
            "soos-notify Priority ({priority}) must sort after pam_unix ({DEBIAN_UNIX_PRIORITY})"
        );
        for block in ["Auth", "Auth-Initial"] {
            let lines = blocks
                .get(block)
                .unwrap_or_else(|| panic!("soos-notify must define {block}"));
            assert_eq!(
                lines.len(),
                1,
                "soos-notify {block} must hold one module line"
            );
            let (control, module) = split_pam_control(&lines[0]);
            assert_eq!(
                control, "[default=ignore]",
                "soos-notify {block}: the event hook must be ignored whatever it returns \
                 (never 'success=...', 'optional' or 'sufficient')"
            );
            assert_eq!(
                module, "pam_soos.so event=password-failed timeout_ms=20",
                "soos-notify {block} module line"
            );
        }

        let soos =
            fs::read_to_string(root.join("packaging/pam/debian/soos")).expect("read soos profile");
        let (soos_fields, soos_blocks) = parse_pam_config_profile(&soos);
        assert_eq!(
            soos_fields.get("Auth-Type").map(String::as_str),
            Some("Primary")
        );
        let soos_priority: u32 = soos_fields
            .get("Priority")
            .expect("soos Priority")
            .parse()
            .expect("numeric soos Priority");
        assert!(
            soos_priority > DEBIAN_UNIX_PRIORITY,
            "the biometric profile must sort before pam_unix"
        );
        for block in ["Auth", "Auth-Initial"] {
            let lines = soos_blocks.get(block).expect("soos Auth block");
            let (control, _) = split_pam_control(&lines[0]);
            // GitHub #574 PSTK-01, contract migration (owner-approved): the Debian primary
            // soos rule now carries the symbolic `end` marker, which pam-auth-update rewrites
            // into a numeric jump onto the generated success block, so the face path lands on
            // the same rule as a correct password and the caller's post-include rules run on
            // both paths (see AI/architect_spec_pam_stack_and_peer_deadline.md §2-3).
            assert_eq!(
                control, DEBIAN_PRIMARY_SOOS_CONTROL,
                "soos {block}: biometric line must carry the symbolic success=end marker"
            );
            // Regression guard for the old bug this migration fixes: the control must never
            // go back to the stack-ending `done` form.
            assert_ne!(
                control, "[success=done default=ignore]",
                "soos {block}: biometric line must not end the caller's stack (regression of \
                 GitHub #574 PSTK-01)"
            );
            // Regression guard for the G302-03 trap: the control must never be a literal
            // numeric jump count hand-written into the pam-config (only pam-auth-update may
            // compute that number, into the *generated* common-auth, never into this source
            // profile).
            let control_body = control
                .trim_start_matches('[')
                .trim_end_matches(']')
                .split(' ')
                .next()
                .unwrap_or("");
            let is_literal_jump = control_body
                .strip_prefix("success=")
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
            assert!(
                !is_literal_jump,
                "soos {block}: biometric control must not be a literal success=<digits> jump \
                 (fix-design caveat G302-03); control was {control:?}"
            );
        }

        // Package scripts enable/remove both profiles non-interactively.
        let postinst =
            fs::read_to_string(root.join("packaging/debian/postinst")).expect("postinst");
        assert!(postinst.contains("pam-auth-update --package --enable soos soos-notify"));
        let prerm = fs::read_to_string(root.join("packaging/debian/prerm")).expect("prerm");
        assert!(prerm.contains("pam-auth-update --package --remove soos soos-notify"));

        // Documentation must not describe the notify profile as an Additional one.
        for doc in [
            "Docs/DISTRIBUTION_DEPLOYMENT.md",
            "Docs/PACKAGING_AND_PROVISIONING.md",
        ] {
            let content = fs::read_to_string(root.join(doc)).expect("read doc");
            assert!(
                !content.contains("Priority `128`"),
                "{doc} still documents the former Additional soos-notify profile (Priority 128)"
            );
            assert!(
                content.contains("pam_deny"),
                "{doc} must explain that the notify line sits before pam_deny"
            );
        }

        // The Docker PAM matrix proves the generated position with the real module.
        let suite = fs::read_to_string(root.join("tests/docker/test_suite.sh")).expect("suite");
        for needle in [
            "T11",
            "pam-auth-update --package --force --enable soos soos-notify",
            "--record",
            "password-failed",
        ] {
            assert!(
                suite.contains(needle),
                "tests/docker/test_suite.sh must cover '{needle}'"
            );
        }
        let mock = fs::read_to_string(root.join("tests/docker/mock_daemon.py")).expect("mock");
        assert!(
            mock.contains("--record"),
            "mock_daemon.py must record received events"
        );
    }

    /// DAL20 (security review 2026-11-10, `PAM-01`, GitHub #558; spec
    /// `AI/architect_spec_pam_stack_and_peer_deadline.md` §4.7, DAL20): a structural guard
    /// that `crates/pam/src/ipc.rs` still writes the complete request before invoking the
    /// application's conversation callback (GitHub #663's fix). A textual/structural check
    /// is sufficient here — `crates/daemon/tests/it/stalled_conversation_tests.rs` (DAL21) is
    /// the real behavioural proof of the same ordering, end to end against a real
    /// dispatcher.
    #[test]
    fn test_dal20_pam_ipc_writes_the_request_before_on_connected() {
        let root = workspace_root();
        let ipc = fs::read_to_string(root.join("crates/pam/src/ipc.rs")).expect("read ipc.rs");
        // GitHub #817 PR 3: the exchange body moved to `authenticate_before_with_conversation`
        // (`authenticate_before_with_progress` wraps it) and the callback is
        // `conversation.connected()`.
        let fn_start = ipc
            .find("pub fn authenticate_before_with_conversation")
            .expect("authenticate_before_with_conversation must exist in crates/pam/src/ipc.rs");
        let body = &ipc[fn_start..];
        let write_at = body.find("write_all_before_deadline").expect(
            "the request write call must exist inside authenticate_before_with_conversation",
        );
        let on_connected_at = body
            .find("conversation.connected();")
            .expect("the connected() call must exist inside authenticate_before_with_conversation");
        assert!(
            write_at < on_connected_at,
            "crates/pam/src/ipc.rs: write_all_before_deadline (offset {write_at}) must precede \
             conversation.connected() (offset {on_connected_at}) inside \
             authenticate_before_with_conversation — regression of GitHub #663 (and of the #558 \
             fix, which assumes the request already reached the daemon before the \
             application's conversation runs)"
        );
    }

    /// Writes `content` to `path`, creating parent directories.
    fn write_fixture(path: &Path, content: &str) {
        fs::create_dir_all(path.parent().expect("fixture parent")).expect("create fixture dir");
        fs::write(path, content).expect("write fixture");
    }

    /// Runs `scripts/pam_snapshot.sh <cmd> --destdir <dir>` and returns the exit code.
    fn run_pam_snapshot(root: &Path, cmd: &str, destdir: &Path) -> i32 {
        std::process::Command::new("bash")
            .arg(root.join("scripts/pam_snapshot.sh"))
            .arg(cmd)
            .arg("--destdir")
            .arg(destdir)
            .output()
            .expect("run pam_snapshot.sh")
            .status
            .code()
            .unwrap_or(-1)
    }

    /// Runs `scripts/uninstall.sh --destdir <dir> --keep-data --skip-systemd`.
    fn run_uninstall_destdir(root: &Path, destdir: &Path) -> std::process::Output {
        std::process::Command::new("bash")
            .arg(root.join("scripts/uninstall.sh"))
            .arg("--destdir")
            .arg(destdir)
            .arg("--keep-data")
            .arg("--skip-systemd")
            .output()
            .expect("execute uninstall.sh")
    }

    const PRISTINE_GDM: &str = "#%PAM-1.0\nauth requisite pam_nologin.so\n@include common-auth\n";
    const PRISTINE_ARCH: &str = "#%PAM-1.0\n-auth [success=2 default=ignore] pam_systemd_home.so\nauth [success=1 default=bad] pam_unix.so try_first_pass nullok\nauth [default=die] pam_faillock.so authfail\nauth optional pam_permit.so\n";

    /// Invariant: the pre-install PAM snapshot helper records every PAM file with a
    /// sha256 manifest in a root-only directory, never overwrites the first snapshot
    /// and detects drift (Issue ONB-08 / GitHub #166).
    #[test]
    fn test_pam_snapshot_helper_records_and_verifies_pre_install_state() {
        let root = workspace_root();
        let helper = root.join("scripts/pam_snapshot.sh");
        assert!(helper.is_file(), "scripts/pam_snapshot.sh must exist");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&helper)
                .expect("helper metadata")
                .permissions()
                .mode();
            assert_ne!(
                mode & 0o111,
                0,
                "scripts/pam_snapshot.sh must be executable"
            );
        }

        let tmp = std::env::temp_dir().join(format!("soos_pam_snapshot_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        write_fixture(&tmp.join("etc/pam.d/gdm-password"), PRISTINE_GDM);
        write_fixture(&tmp.join("etc/pam.d/system-auth"), PRISTINE_ARCH);
        write_fixture(&tmp.join("etc/nsswitch.conf"), "passwd: files\n");

        assert_eq!(
            run_pam_snapshot(&root, "verify", &tmp),
            2,
            "verify without snapshot"
        );
        assert_eq!(run_pam_snapshot(&root, "snapshot", &tmp), 0, "snapshot");

        let snap = tmp.join("var/lib/soos/state/pam-backup");
        assert_eq!(
            fs::read_to_string(snap.join("pam.d/gdm-password")).expect("gdm copy"),
            PRISTINE_GDM
        );
        assert_eq!(
            fs::read_to_string(snap.join("pam.d/system-auth")).expect("system-auth copy"),
            PRISTINE_ARCH
        );
        let manifest = fs::read_to_string(snap.join("SHA256SUMS")).expect("manifest");
        for rel in ["pam.d/gdm-password", "pam.d/system-auth", "nsswitch.conf"] {
            assert!(
                manifest.lines().any(|l| l.ends_with(&format!("  {rel}"))),
                "SHA256SUMS must list {rel}"
            );
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for dir in ["var/lib/soos/state", "var/lib/soos/state/pam-backup"] {
                let mode = fs::metadata(tmp.join(dir))
                    .expect("dir")
                    .permissions()
                    .mode();
                assert_eq!(mode & 0o777, 0o700, "{dir} must be 0700");
            }
            for entry in walk_files(&snap) {
                let mode = fs::metadata(&entry).expect("entry").permissions().mode();
                assert_eq!(
                    mode & 0o002,
                    0,
                    "{} must not be world-writable",
                    entry.display()
                );
            }
        }

        assert_eq!(
            run_pam_snapshot(&root, "verify", &tmp),
            0,
            "verify identical state"
        );

        // Drift is detected, and a second snapshot never replaces the pristine one.
        write_fixture(
            &tmp.join("etc/pam.d/gdm-password"),
            &format!("auth  sufficient  pam_soos.so timeout_ms=2500\n{PRISTINE_GDM}"),
        );
        assert_eq!(
            run_pam_snapshot(&root, "verify", &tmp),
            1,
            "verify must detect drift"
        );
        assert_eq!(
            run_pam_snapshot(&root, "snapshot", &tmp),
            0,
            "second snapshot"
        );
        assert_eq!(
            fs::read_to_string(snap.join("pam.d/gdm-password")).expect("gdm copy"),
            PRISTINE_GDM,
            "an existing snapshot must never be overwritten"
        );

        assert_eq!(run_pam_snapshot(&root, "discard", &tmp), 0, "discard");
        assert!(!snap.exists(), "discard removes the snapshot");
        let _ = fs::remove_dir_all(&tmp);
    }

    /// Recursively lists the regular files below `dir`.
    fn walk_files(dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            for entry in fs::read_dir(&d).expect("read_dir").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else {
                    out.push(path);
                }
            }
        }
        out
    }

    /// Invariant: uninstall removes residual `pam_soos.so` lines (e.g. inserted by
    /// `soos-admin gdm enable` before backups existed, or an Arch snippet added
    /// without touching jump counts), restores the exact pre-install bytes and
    /// discards the snapshot once the PAM state is verified identical
    /// (Issue ONB-08 / GitHub #166).
    #[test]
    fn test_uninstall_restores_pre_install_pam_state_byte_for_byte() {
        let root = workspace_root();
        let tmp = std::env::temp_dir().join(format!("soos_pam_rollback_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let pam_d = tmp.join("etc/pam.d");
        write_fixture(&pam_d.join("gdm-password"), PRISTINE_GDM);
        write_fixture(&pam_d.join("system-auth"), PRISTINE_ARCH);
        write_fixture(&pam_d.join("sudo"), "#%PAM-1.0\nauth include system-auth\n");
        write_fixture(&tmp.join("etc/nsswitch.conf"), "passwd: files\n");
        assert_eq!(run_pam_snapshot(&root, "snapshot", &tmp), 0, "snapshot");

        // Post-install modifications performed by soos.
        let module = tmp.join("usr/lib/security/pam_soos.so");
        write_fixture(&module, "module");
        write_fixture(
            &pam_d.join("gdm-password"),
            "#%PAM-1.0\nauth requisite pam_nologin.so\nauth  sufficient  pam_soos.so timeout_ms=2500\n@include common-auth\n",
        );
        write_fixture(
            &pam_d.join("system-auth"),
            "#%PAM-1.0\n-auth [success=2 default=ignore] pam_systemd_home.so\nauth  [success=done default=ignore]  pam_soos.so timeout_ms=250\nauth [success=1 default=bad] pam_unix.so try_first_pass nullok\nauth  optional  pam_soos.so event=password-failed timeout_ms=20\nauth [default=die] pam_faillock.so authfail\nauth optional pam_permit.so\n",
        );
        write_fixture(&pam_d.join("soos.snippet"), "auth optional pam_soos.so\n");

        let output = run_uninstall_destdir(&root, &tmp);
        assert!(
            output.status.success(),
            "uninstall.sh must succeed: {}",
            String::from_utf8_lossy(&output.stdout)
        );
        assert_eq!(
            fs::read_to_string(pam_d.join("gdm-password")).expect("gdm"),
            PRISTINE_GDM,
            "gdm-password must be restored byte-for-byte"
        );
        assert_eq!(
            fs::read_to_string(pam_d.join("system-auth")).expect("system-auth"),
            PRISTINE_ARCH,
            "system-auth must be restored byte-for-byte"
        );
        assert!(!pam_d.join("soos.snippet").exists(), "snippet removed");
        assert!(
            !module.exists(),
            "pam_soos.so removed once no PAM file references it"
        );
        assert!(
            !tmp.join("var/lib/soos/state/pam-backup").exists(),
            "a verified snapshot is discarded"
        );
        let leftovers: Vec<_> = fs::read_dir(&pam_d)
            .expect("pam.d")
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with('.') || n.ends_with(".soos-backup"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "no temporary or backup file left: {leftovers:?}"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for name in ["gdm-password", "system-auth"] {
                let mode = fs::metadata(pam_d.join(name))
                    .expect("m")
                    .permissions()
                    .mode();
                assert_eq!(
                    mode & 0o022,
                    0,
                    "{name} must not become group/world-writable"
                );
            }
        }
        let _ = fs::remove_dir_all(&tmp);
    }

    /// Invariant: when a residual `pam_soos.so` line cannot be removed safely (the
    /// file uses numeric `success=N` jumps and no pre-install copy matches), the
    /// uninstaller leaves the file untouched, KEEPS `pam_soos.so` installed (a
    /// present module degrades to PAM_IGNORE; a missing one under a `required`
    /// control would break login), keeps the snapshot for the operator and exits
    /// non-zero (Issue ONB-08 / GitHub #166).
    #[test]
    fn test_uninstall_keeps_module_when_pam_rollback_is_unsafe() {
        let root = workspace_root();
        let tmp =
            std::env::temp_dir().join(format!("soos_pam_rollback_unsafe_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let pam_d = tmp.join("etc/pam.d");
        write_fixture(&pam_d.join("common-auth"), PRISTINE_ARCH);
        assert_eq!(run_pam_snapshot(&root, "snapshot", &tmp), 0, "snapshot");

        // The operator adjusted a jump count while inserting the soos line: stripping
        // the line would silently change which module the jump lands on.
        let edited = "#%PAM-1.0\n-auth [success=3 default=ignore] pam_systemd_home.so\nauth [success=done default=ignore] pam_soos.so timeout_ms=250\nauth [success=1 default=bad] pam_unix.so try_first_pass nullok\nauth [default=die] pam_faillock.so authfail\nauth optional pam_permit.so\n";
        write_fixture(&pam_d.join("common-auth"), edited);
        let module = tmp.join("usr/lib/security/pam_soos.so");
        write_fixture(&module, "module");

        let output = run_uninstall_destdir(&root, &tmp);
        assert!(
            !output.status.success(),
            "uninstall.sh must report an incomplete PAM rollback"
        );
        assert_eq!(
            fs::read_to_string(pam_d.join("common-auth")).expect("common-auth"),
            edited,
            "an unsafe file must be left untouched"
        );
        assert!(
            module.exists(),
            "pam_soos.so must be kept while PAM files reference it"
        );
        assert!(
            tmp.join("var/lib/soos/state/pam-backup/pam.d/common-auth")
                .is_file(),
            "the snapshot must be kept for manual restoration"
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    /// Invariant: every PAM edit path records a restorable state and the rescue
    /// procedures only reference files that are actually created (Issue ONB-08 /
    /// GitHub #166).
    #[test]
    fn test_pam_rollback_is_wired_and_documented() {
        let root = workspace_root();

        // 1. install.sh snapshots the live PAM state before installing PAM templates.
        let install = fs::read_to_string(root.join("scripts/install.sh")).expect("install.sh");
        let snap_pos = offset_of(&install, "pam_snapshot.sh", "install.sh");
        let templates_pos = offset_of(
            &install,
            "Installing distribution PAM configuration templates",
            "install.sh",
        );
        assert!(
            snap_pos < templates_pos,
            "install.sh must snapshot PAM state before installing PAM templates"
        );

        // 2. uninstall.sh verifies the rollback against the snapshot, handles residual
        //    pam_soos lines and writes PAM files atomically.
        let uninstall = fs::read_to_string(root.join("scripts/uninstall.sh")).expect("uninstall");
        for needle in ["pam_snapshot.sh", "verify", "mktemp", "mv -f"] {
            assert!(
                uninstall.contains(needle),
                "scripts/uninstall.sh must use '{needle}'"
            );
        }
        assert!(
            !uninstall.contains("cp -f \"${backup}\" \"${orig}\""),
            "backups must be restored atomically (temp file + rename), not with cp -f"
        );

        // 3. soos-admin gdm enable creates a .soos-backup and writes atomically.
        let gdm = fs::read_to_string(root.join("crates/admin-cli/src/gdm.rs")).expect("gdm.rs");
        assert!(
            gdm.contains(".soos-backup"),
            "gdm.rs must create a .soos-backup"
        );
        assert!(
            gdm.contains("sync_all"),
            "gdm.rs must fsync before renaming"
        );
        assert!(
            gdm.contains("fs::rename"),
            "gdm.rs must replace the file atomically"
        );

        // 4. Documentation references the real rescue artifacts.
        for doc in [
            "Docs/DISTRIBUTION_DEPLOYMENT.md",
            "Docs/PACKAGING_AND_PROVISIONING.md",
        ] {
            let content = fs::read_to_string(root.join(doc)).expect("doc");
            assert!(
                content.contains("/var/lib/soos/state/pam-backup"),
                "{doc} must document the pre-install PAM snapshot"
            );
        }
        let deploy = fs::read_to_string(root.join("Docs/DISTRIBUTION_DEPLOYMENT.md")).expect("doc");
        assert!(
            !deploy.contains("sudo cp /etc/pam.d/system-auth.soos-backup /etc/pam.d/system-auth")
                || deploy
                    .contains("sudo cp /etc/pam.d/system-auth /etc/pam.d/system-auth.soos-backup"),
            "the Arch rescue path may only restore a backup the documented procedure creates"
        );

        // 5. A Dockerized rollback test exists and is wired into run_tests.sh and CI.
        let docker_test = root.join("tests/docker/pam_rollback_test.sh");
        assert!(
            docker_test.is_file(),
            "tests/docker/pam_rollback_test.sh must exist"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&docker_test).expect("m").permissions().mode();
            assert_ne!(mode & 0o111, 0, "pam_rollback_test.sh must be executable");
        }
        let docker = fs::read_to_string(&docker_test).expect("docker test");
        for needle in [
            "set -euo pipefail",
            "pam-auth-update --package --enable soos soos-notify",
            "authselect select custom/soos with-faillock --force",
            "scripts/pam_snapshot.sh",
            "scripts/pam_activate.sh",
            "scripts/uninstall.sh",
            "sha256sum",
            "pamtester",
        ] {
            assert!(
                docker.contains(needle),
                "pam_rollback_test.sh must cover '{needle}'"
            );
        }
        let run_tests = fs::read_to_string(root.join("run_tests.sh")).expect("run_tests.sh");
        assert!(run_tests.contains("pam_rollback_test.sh"));
        let ci = fs::read_to_string(root.join(".github/workflows/ci.yml")).expect("ci.yml");
        assert!(
            ci.contains("pam_rollback_test.sh"),
            "ci.yml must run the rollback test"
        );
    }

    /// Runs `scripts/uninstall.sh --destdir <dir> --purge-data --skip-systemd`.
    fn run_uninstall_purge(root: &Path, destdir: &Path) -> std::process::Output {
        std::process::Command::new("bash")
            .arg(root.join("scripts/uninstall.sh"))
            .arg("--destdir")
            .arg(destdir)
            .arg("--purge-data")
            .arg("--skip-systemd")
            .output()
            .expect("execute uninstall.sh --purge-data")
    }

    /// Invariant: `--purge-data` never destroys the pre-install PAM snapshot while the
    /// PAM rollback is incomplete or unverified: the uninstaller tells the operator to
    /// restore from `state/pam-backup`, so that directory must survive the purge. All
    /// other state (templates, key, evidence) is still purged (GitHub #166 review).
    #[test]
    fn test_uninstall_purge_keeps_snapshot_when_pam_rollback_is_incomplete() {
        let root = workspace_root();
        let tmp = std::env::temp_dir().join(format!("soos_purge_unsafe_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let pam_d = tmp.join("etc/pam.d");
        write_fixture(&pam_d.join("common-auth"), PRISTINE_ARCH);
        assert_eq!(run_pam_snapshot(&root, "snapshot", &tmp), 0, "snapshot");

        let edited = "#%PAM-1.0\n-auth [success=3 default=ignore] pam_systemd_home.so\nauth [success=done default=ignore] pam_soos.so timeout_ms=250\nauth [success=1 default=bad] pam_unix.so try_first_pass nullok\nauth [default=die] pam_faillock.so authfail\nauth optional pam_permit.so\n";
        write_fixture(&pam_d.join("common-auth"), edited);
        write_fixture(&tmp.join("usr/lib/security/pam_soos.so"), "module");
        let state = tmp.join("var/lib/soos");
        write_fixture(&state.join("master.key"), "k");
        write_fixture(&state.join("biometrics/1000.cbor.enc"), "t");

        let output = run_uninstall_purge(&root, &tmp);
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            !output.status.success(),
            "an incomplete PAM rollback must still fail: {text}"
        );
        assert_eq!(
            fs::read_to_string(state.join("state/pam-backup/pam.d/common-auth"))
                .expect("the snapshot must survive --purge-data"),
            PRISTINE_ARCH,
            "the pre-install copy must be kept byte-for-byte"
        );
        assert!(
            state.join("state/pam-backup/SHA256SUMS").is_file(),
            "the snapshot manifest must be kept"
        );
        assert!(
            !state.join("master.key").exists() && !state.join("biometrics").exists(),
            "--purge-data must still purge the key and the templates"
        );
        assert!(
            text.contains("Keeping") && text.contains("pam-backup"),
            "the uninstaller must say that the snapshot is kept: {text}"
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    /// Invariant: after a verified PAM rollback, `--purge-data` removes the whole state
    /// directory (the snapshot has been discarded as verified) (GitHub #166 review).
    #[test]
    fn test_uninstall_purge_removes_state_after_verified_rollback() {
        let root = workspace_root();
        let tmp = std::env::temp_dir().join(format!("soos_purge_safe_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let pam_d = tmp.join("etc/pam.d");
        write_fixture(&pam_d.join("gdm-password"), PRISTINE_GDM);
        assert_eq!(run_pam_snapshot(&root, "snapshot", &tmp), 0, "snapshot");
        write_fixture(
            &pam_d.join("gdm-password"),
            "#%PAM-1.0\nauth requisite pam_nologin.so\nauth  sufficient  pam_soos.so timeout_ms=2500\n@include common-auth\n",
        );
        let state = tmp.join("var/lib/soos");
        write_fixture(&state.join("master.key"), "k");

        let output = run_uninstall_purge(&root, &tmp);
        assert!(
            output.status.success(),
            "uninstall.sh --purge-data must succeed: {}",
            String::from_utf8_lossy(&output.stdout)
        );
        assert_eq!(
            fs::read_to_string(pam_d.join("gdm-password")).expect("gdm"),
            PRISTINE_GDM
        );
        assert!(
            !state.exists(),
            "a verified rollback purges the whole state"
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    /// Invariant: a snapshot that fails part-way (here: a PAM entry cannot be copied)
    /// leaves no `state/.pam-backup.*` temporary directory and no partial snapshot
    /// behind, so a journaled install rollback can remove the state directory
    /// (GitHub #166 review).
    #[cfg(unix)]
    #[test]
    fn test_pam_snapshot_failure_leaves_no_temporary_directory() {
        use std::os::unix::fs::PermissionsExt;
        let root = workspace_root();
        let tmp = std::env::temp_dir().join(format!("soos_snap_fail_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        write_fixture(&tmp.join("etc/pam.d/system-auth"), PRISTINE_ARCH);
        write_fixture(&tmp.join("etc/pam.d/sudo"), "auth include system-auth\n");

        // `cp` shim: fails for any copy into a snapshot temp directory, else real cp.
        let shim_dir = tmp.join("shim");
        let shim = shim_dir.join("cp");
        write_fixture(
            &shim,
            "#!/bin/sh\nfor a in \"$@\"; do\n  case \"$a\" in\n    */.pam-backup.*/pam.d/*) echo 'cp: simulated failure' >&2; exit 1 ;;\n  esac\ndone\nfor d in /usr/bin /bin; do\n  [ -x \"$d/cp\" ] && exec \"$d/cp\" \"$@\"\ndone\nexit 127\n",
        );
        fs::set_permissions(&shim, fs::Permissions::from_mode(0o755)).expect("chmod shim");
        let path = format!(
            "{}:{}",
            shim_dir.display(),
            std::env::var("PATH").unwrap_or_default()
        );

        let out = std::process::Command::new("bash")
            .arg(root.join("scripts/pam_snapshot.sh"))
            .arg("snapshot")
            .arg("--destdir")
            .arg(&tmp)
            .env("PATH", &path)
            .output()
            .expect("run pam_snapshot.sh");
        assert!(
            !out.status.success(),
            "a failed copy must fail the snapshot"
        );
        let state = tmp.join("var/lib/soos/state");
        let leftovers: Vec<String> = fs::read_dir(&state)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            leftovers.is_empty(),
            "a failed snapshot must leave nothing in {}: {leftovers:?}",
            state.display()
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    /// Invariant: install.sh journals the PAM snapshot as created BEFORE invoking the
    /// helper when none pre-existed, so a helper that fails part-way is still discarded by
    /// the rollback; and the Docker rollback test drives a failing live install through
    /// install.sh itself (GitHub #166 review).
    #[test]
    fn test_install_journals_pam_snapshot_before_invoking_helper() {
        let root = workspace_root();
        let install = fs::read_to_string(root.join("scripts/install.sh")).expect("install.sh");
        let block = &install[offset_of(&install, "# 6a.", "install.sh")..];
        let flag = offset_of(block, "PAM_SNAPSHOT_CREATED=true", "install.sh block 6a");
        let call = offset_of(block, "pam_snapshot.sh\" snapshot", "install.sh block 6a");
        assert!(
            flag < call,
            "install.sh must mark the snapshot as created before running the helper"
        );
        let docker =
            fs::read_to_string(root.join("tests/docker/pam_rollback_test.sh")).expect("docker");
        for needle in ["scripts/install.sh", ".pam-backup.", "rolled back"] {
            assert!(
                docker.contains(needle),
                "pam_rollback_test.sh must exercise a failing live install ('{needle}')"
            );
        }
    }

    /// Invariant (STO-07, GitHub #180): every `gdm_tests::test_*` /
    /// `gdm_stack_order_tests::test_*` reference in the verification matrix names an
    /// existing test function, and `GDM_PAM_LINE` exists in the admin CLI.
    #[test]
    fn test_matrix_gdm_references_resolve_to_real_tests() {
        let root = workspace_root();
        let matrix = fs::read_to_string(root.join("AI/VERIFICATION_MATRIX.md")).expect("matrix");
        let mut checked = 0_usize;
        for suite in ["gdm_tests", "gdm_stack_order_tests"] {
            let source =
                fs::read_to_string(root.join(format!("crates/admin-cli/tests/it/{suite}.rs")))
                    .expect("gdm test suite");
            let prefix = format!("`{suite}::");
            for (start, _) in matrix.match_indices(&prefix) {
                let rest = &matrix[start + prefix.len()..];
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                assert!(
                    source.contains(&format!("fn {name}(")),
                    "AI/VERIFICATION_MATRIX.md cites {suite}::{name}, which does not exist"
                );
                checked += 1;
            }
        }
        assert!(
            checked >= 10,
            "the GDM rows must cite their tests ({checked} found)"
        );
        let gdm = fs::read_to_string(root.join("crates/admin-cli/src/gdm.rs")).expect("gdm.rs");
        if matrix.contains("`GDM_PAM_LINE`") {
            assert!(gdm.contains("pub const GDM_PAM_LINE"));
        }
    }
}

/// `soos-daemon --check-config` in the setup root half: the created `daemon.toml` is checked by
/// the installed daemon before the restart and removed again, without a restart, when refused;
/// the setup render matches the checked fixture; the real-root Docker cases are wired (GitHub
/// #441, part of #362; ADR 2026-10-18 "`soos-daemon --check-config` and Setup Validation of the
/// Created `daemon.toml`"; spec AI/architect_spec_daemon_check_config.md; rows DCC8-DCC10).
#[cfg(all(test, unix))]
mod daemon_check_config_contract;

/// Security review 2026-11-10 batch 2 (GitHub #479): sign-out push clean-up, per-login tailnet
/// limiter documentation, the tailnet local-listener gap and the sender TCP path (ADR
/// 2026-11-20 "Per-Login Tailnet Limiters, Sign-Out Push Clean-Up and the Tailnet Local Listener
/// Residual"; spec AI/architect_spec_remote_tailnet_identity.md; rows RTI4, RTI6-RTI9).
#[cfg(all(test, unix))]
mod remote_tailnet_identity_contract;

/// The `soos-remote` unit allows `AF_NETLINK` for the self-origin enumeration (GitHub #898,
/// regression of #601 RIDN-01; ADR 2026-12-22 "The `soos-remote` Unit Allows `AF_NETLINK` for
/// the Self-Origin Enumeration"; rows RSO8, RSO9).
#[cfg(all(test, unix))]
mod remote_self_origin_unit_contract;

/// Security review 2026-11-10 batch 10 (GitHub #487): the `custom/soos` authselect profile is
/// local-accounts-only and its activation hint is gated on the recorded profile (#575); the
/// deployment guide documents the post-include skip of `success=done`, `soos-admin pam check`
/// (#574) and the per-service disable flag (#581). Spec AI/architect_spec_pam_success_done.md;
/// rows PSK9-PSK11.
#[cfg(all(test, unix))]
mod pam_success_done_contract;

/// Passkey visibility in `soos-remote`: a fixed log filter, purpose-named passkey prompts, the
/// passkey list card, the activity notice of the service worker, and the documentation of
/// security review batch 1 (GitHub #478; spec AI/architect_spec_remote_passkey_visibility.md;
/// rows RPV1-RPV9).
#[cfg(all(test, unix))]
mod remote_passkey_visibility_contract;

/// `soos-remote sessions revoke-all`: a local-only command that ends every Funnel web session
/// without removing a passkey (GitHub #749; spec AI/architect_spec_remote_sessions_revoke.md;
/// rows RSR6-RSR7).
#[cfg(all(test, unix))]
mod remote_sessions_revoke_contract;

/// Uninstall, purge and update lifecycle: durable, fail-closed PAM rollback writes, include
/// parents with numeric jumps, stale backups, authselect records, the remote companion report,
/// the Debian purge and the push sender restart on update (security review 2026-11-10 batch 7,
/// GitHub #484; spec AI/architect_spec_install_lifecycle.md; rows ILC1-ILC12).
#[cfg(all(test, unix))]
mod install_lifecycle_contract;

/// Opt-in removal of the per-user remote companion by `scripts/uninstall.sh
/// --remove-companion` (`install_remote.sh --uninstall` run as the user through `runuser`,
/// stores purged only with `--purge-data`), GitHub #557; rows UCR1-UCR6.
#[cfg(all(test, unix))]
mod uninstall_companion_contract;

/// What a remote passkey reaches (security review 2026-11-10, batch 4, GitHub #481): exact
/// `pkill -x` unlock hooks and a single-instance `SetLockedHint` wrapper with an `EXIT` trap in
/// the documentation (#517, caveat #539), the camera awareness paragraph naming presence scans
/// (#591), and the kill switch and gates wired by the service binary (#637, #595); spec
/// AI/architect_spec_remote_passkey_reach.md; row RPR9.
#[cfg(all(test, unix))]
mod remote_reach_contract;

/// Unit sandboxing and core-dump protection: both services lower `RLIMIT_CORE` before any
/// secret exists, the `soos-remote` user unit carries the namespace-free seccomp and memory
/// hardening and never a directive that implies `PrivateUsers=`, and the documents record the
/// residuals (GitHub #492, security review 2026-11-10 batch 15; ADR 2026-11-20 "Unit Sandboxing
/// and Core-Dump Protection"; spec AI/architect_spec_unit_hardening.md; rows UHD5, UHD7-UHD9,
/// UHD11).
#[cfg(all(test, unix))]
mod unit_hardening_contract;

/// Security documentation of the 2026-11-10 review, batch 6: ordered remote-unlock revocation
/// and incident section, manual GDM recipe second factors, feature-preserving authselect and
/// pam-auth-update commands, `SECURITY.md`, conditional polkit statements, wlroots presence
/// recipe, lid switch, generic PAM examples, camera-view setup wording, threat model (GitHub
/// #483, refs #477; spec AI/architect_spec_security_docs.md; rows SDC1-SDC11).
#[cfg(all(test, unix))]
mod security_docs_contract;

/// `soos-remote` stays reachable for its owner under load: the web app polls once its event
/// stream is closed for good, the session-table refusal says to wait, and the documentation,
/// ADR and walkthrough record the batch (GitHub #482, security review 2026-11-10 batch 5; ADR
/// 2026-11-20 "Owner Reachability of `soos-remote` Under Load"; spec
/// AI/architect_spec_remote_owner_reachability.md; rows ROR11-ROR13).
#[cfg(all(test, unix))]
mod remote_owner_reachability_contract;

/// The failed-password alert follower reads only root, owner and `su` lines, shows a lag,
/// and the documentation states the logged-out gap (GitHub #490, security review 2026-11-10
/// batch 13; spec AI/architect_spec_remote_journal_alerts.md; row RJA11).
#[cfg(all(test, unix))]
mod remote_journal_alerts_contract;

/// Key protection at rest and the rekey path: honest encryption-at-rest and hibernation
/// documentation, page locking in the root CLIs, the shared key lock, no silent key minting,
/// purge of staged keys and the ADR (GitHub #494, security review 2026-11-10 batch 17; refs
/// #501, #572, #635; spec AI/architect_spec_key_protection.md; rows KPR15-KPR19).
#[cfg(all(test, unix))]
mod key_protection_contract;

/// Opt-in TPM2 sealing of the store keys: the bounded `systemd-creds` adapter, the sealed-first
/// key loads, the unit's TPM node, purge and scan coverage of the credentials, the docs and the
/// ADR (GitHub #501, security review 2026-11-10 batch 17 part B; spec
/// AI/architect_spec_key_sealing.md; rows KSL15-KSL17).
#[cfg(all(test, unix))]
mod key_sealing_contract;

/// Supply-chain and repository hygiene: canonical repository URLs, production registries pinned
/// to the compiled model hashes, the secret scan of the soos-remote state and the ADR (GitHub
/// #493, security review 2026-11-10 batch 16, code part; spec
/// AI/architect_spec_repo_hygiene.md; rows RH1, RH2, RH6, RH7, RH10).
#[cfg(all(test, unix))]
mod repo_hygiene_contract;

/// Fast build and test loop for agents and contributors, and the crate-granularity rule:
/// `CLAUDE.md` imports `AGENTS.md`, the mandatory loop and granularity sections, the developer
/// guide, the shared facts, the architect checklist and the ADR (GitHub #670, #671; spec
/// AI/architect_spec_agent_build_guide.md; rows BL1-BL7).
#[cfg(all(test, unix))]
mod build_loop_contract;

/// Split of `soos-remote` and `soos-daemon` (GitHub #671, split part; spec
/// AI/architect_spec_split_remote_daemon.md; rows SPL18-SPL19): the two split ADRs are Accepted
/// with the owner's answers, and the crate-granularity rule counts `src/` lines.
#[cfg(all(test, unix))]
mod crate_split_contract;

/// `LockedHint` has exactly one writer, the screen locker: no soos component writes it, the
/// deployment guide states the one-writer rule for lockers that set it themselves (Hyprland with
/// hypridle) and the procedure for a hint stuck on `true` after an unlock (GitHub #706; ADR
/// 2026-12-11 "`LockedHint` Belongs to the Screen Locker"; rows LKH1-LKH4).
#[cfg(all(test, unix))]
mod locked_hint_owner_contract;

/// Per-service face scoping, fail-closed PAM kill switches, the alias family rule, the
/// shadow password-lock refusal and the lost-mode latch (GitHub #486, security review
/// 2026-11-10 batch 9; refs #512, #559, #560, #570, #579; spec
/// AI/architect_spec_face_service_scope.md).
#[cfg(all(test, unix))]
mod face_service_scope_contract;

/// Presence defaults and the remote half of lost mode (GitHub #486 batch 9: findings #516,
/// #518 and #570; owner rulings of 2026-12-03; matrix DPRS02-7, DPRSC01-1, RMCLM-3).
#[cfg(all(test, unix))]
mod presence_defaults_contract;

/// Start-up brand reveal specification (GitHub #709, ADR 2026-12-07, matrix BRV1): the ADR, the
/// normative `Docs/UI_MOTION.md` section 12, the architect spec and the self-contained prototype.
#[cfg(test)]
mod brand_reveal_spec_contract;

/// `soos-brand-reveal` crate rules (GitHub #709 PR 2, ADR 2026-12-07, matrix BRV7): forbid unsafe,
/// `std` only, no I/O, only `soos-gui` depends on it, docs page, workspace trees, project facts.
#[cfg(test)]
mod brand_reveal_crate_contract;

/// `soos-scene` crate rules (GitHub #920, ADR 2026-12-25, matrix DUI20 to DUI25): forbid unsafe, `std`
/// only, no clock, no I/O, only `soos-gui` depends on it, docs page, workspace trees, project facts.
#[cfg(test)]
mod scene_crate_contract;

/// Look of the desktop app (GitHub #920, ADR 2026-12-25, matrix DUI26 and DUI27): the colours of
/// `Docs/UI_DESIGN.md` are those of `theme.rs`, and the approved prototype needs no network.
#[cfg(test)]
mod desktop_design_contract;

/// Setup wizard engine `soos-setup-tui` (GitHub #707 first slice, matrix STW12): own crate,
/// forbid unsafe, light dependencies, no shell or privilege, no dependent, every emitted
/// `scripts/setup.sh` option parsed by the script, docs page, workspace trees, project facts.
#[cfg(test)]
mod setup_tui_crate_contract;

/// Web start-up brand reveal of the `soos-remote` app, `crates/remote/assets/reveal.js` (GitHub
/// #709 PR 3, ADR 2026-12-07, matrix BRV8–BRV11): served and embedded, verbatim V17 contours and
/// constants of `crates/brand-reveal`, early returns before any DOM write, one `aria-hidden`
/// canvas, no id/HTML/eval/`Date`/network/storage/inline-style/app-state access, capture
/// listeners, 12 s hard cap, step 12 block list, README captures under reduced motion.
#[cfg(all(test, unix))]
mod remote_brand_reveal_contract;

/// `soos-settings` crate rules (GitHub #920, matrix DUI59): forbid unsafe, two dependencies, no
/// I/O, clock or logging, only the desktop app and `soos-admin` may use it, docs page, trees.
#[cfg(test)]
mod settings_crate_contract;

/// The Settings page and the owners of its values (GitHub #920, matrix DUI51): every default and
/// range equals the constant of its owner, and three real parsers read the texts of the page.
#[cfg(test)]
mod settings_catalogue_contract;

/// `soos-intent` crate rules (GitHub #680, ADR 2026-12-12, matrix DBI14-DBI15): forbid unsafe,
/// `std` only, no I/O or logging, only the daemon may depend on it, docs page, trees, ADR.
#[cfg(test)]
mod intent_crate_contract;

/// Lock and unlock history of the phone page (GitHub #921, ADR 2026-12-26, matrix ACT17-ACT18):
/// in memory only, silent, and out of reach of the daemon, the PAM module and the policy crate.
#[cfg(test)]
mod phone_activity_contract;

/// `soos-sonar` crate rules (GitHub #819, ADR 2026-12-19, matrix SON16-SON20): forbid unsafe,
/// `std` only, no audio, file or network I/O, no dependent yet, the restrict-only rule, docs.
#[cfg(test)]
mod sonar_crate_contract;

/// `soos-sonar-helper` rules (GitHub #819 PR 2, ADR 2026-12-19, matrix SAH15-SAH19): crate
/// registration, no audio on disk or in logs, fixed tool paths, no volume or port change, the
/// user unit hardened and off by default in every package, docs and ADR amendment.
#[cfg(test)]
mod sonar_helper_contract;

/// Sonar presence integration (GitHub #819 PR 3, ADR 2026-12-19 amendment "PR 3", matrix
/// SPI11-SPI12): no unlock or lock path from the sonar input, off by default, wire and docs.
#[cfg(test)]
mod sonar_presence_contract;

/// Experimental sonar switch (GitHub #819 PR 4, ADR 2026-12-19 amendment "PR 4", matrix
/// SSW10-SSW15): the baseline file is the helper's only write, the admin mirror, off by default
/// and Advanced only, the consent text, setup never runs the user helper, docs.
#[cfg(test)]
mod sonar_switch_contract;

/// Intruder alarm (GitHub #743, spec AI/architect_spec_intruder_alarm.md): part 1a `ia1a`, the
/// NixOS stable lock-screen path option (matrix ITA3).
#[cfg(all(test, unix))]
mod intruder_alarm_contract;

/// Intruder alarm lights `soos-lights` (GitHub #743 part 3, spec
/// AI/architect_spec_intruder_alarm.md Part 3, matrix ITA37 and ITA42): crate rules, exact
/// dependency set, loopback-only transport in code, no SAVEMODE, the user unit, the NixOS option
/// and its OpenRGB warnings, docs, trees, install and packaging lists.
#[cfg(all(test, unix))]
mod lights_contract;

/// Fast build and test loop, tooling part: thin-LTO release profile with the security flags
/// pinned, the `release-fast` and line-tables-only profiles, the nextest serial group, the docs
/// and the ADR (GitHub #669; spec AI/architect_spec_build_perf.md; rows BP1-BP9).
#[cfg(all(test, unix))]
mod build_perf_contract;

/// `soos-enroll` applies the `daemon.toml` `[pipeline.thresholds]` through the shared
/// `soos-policy` parser (GitHub #525, ENRL-02; ADR 2026-12-11; matrix ETH21-ETH23).
#[cfg(test)]
mod enroll_thresholds_contract;

/// Root-owned, read-only model store: `ReadOnlyPaths=/var/lib/soos/models` in the daemon unit,
/// the euid-0 owner and mode check in every model loader, docs and ADR (GitHub #555 INFR-03;
/// rows MDH8-MDH10).
#[cfg(all(test, unix))]
mod model_store_contract;

/// Eye-state model of the double-blink intent signal (GitHub #680): the MediaPipe Face
/// Landmarker bundle is attested only in the opt-in manifest, its converted graphs are pinned
/// in code and manifest alike, and the converter crate stays dependency-free and silent
/// (rows EYM10-EYM12).
#[cfg(all(test, unix))]
mod eye_state_model_contract;

/// Structural provenance of third-party ONNX models (GitHub #554, review finding INFR-02): the
/// stdlib-only graph digest tool, the comparison that refuses any structural difference, the
/// per-model provenance rule of both manifests and the documentation (rows OGP1-OGP6).
#[cfg(all(test, unix))]
mod onnx_provenance_contract;

/// Retirement of the legacy push sender user unit `soos-push-sender.service`: no unit, no
/// install, clean-up of an existing install, no runtime-socket fallback in `soos-remote`
/// (GitHub #752; rows LPR1-LPR6).
#[cfg(all(test, unix))]
mod legacy_push_sender_retirement_contract;

/// Dedicated `org.soos.*` polkit actions and their packaging (GitHub #758, GUI-08 part B;
/// rows GPA7-GPA12).
#[cfg(all(test, unix))]
mod polkit_actions_contract;

/// Desktop entry, AppStream metainfo and icon of `soos-gui` and their packaging (GitHub #361
/// slice 4, first part; rows DSK1-DSK9).
#[cfg(all(test, unix))]
mod desktop_metadata_contract;

/// The desktop app is the program `soos`, `soos-gui` a deprecated alias link (GitHub #832 PR 1,
/// ADR 2026-12-18 "Two User-Facing Entry Points: `soos` and `soos-cli`"; rows AEP3-AEP9).
#[cfg(all(test, unix))]
mod app_entry_point_contract;

/// `soos-cli`, the terminal entry point: crate registration, the forwarding rule, packaging and
/// no new privilege (GitHub #832 PR 2; rows SCL9-SCL14).
#[cfg(all(test, unix))]
mod soos_cli_contract;

/// `soos-cli` PR 3: `setup`, `lights` and `lockstatus` forwarded on the PR 2 rule, every menu
/// entry resolved against the real command line of its program, install paths and the ADR
/// amendment (GitHub #832 PR 3; rows SCF5-SCF8).
#[cfg(all(test, unix))]
mod soos_cli_forward_contract;

/// Wording sweep of the entry points: `setup.sh` messages and the README Quick Start name the
/// app `soos` and `soos-cli`, `soos-gui` only as the deprecated alias (GitHub #832 PR 4; rows
/// EPW1-EPW3).
#[cfg(all(test, unix))]
mod entry_point_wording_contract;

/// The PAM client authenticates the daemon end with `SO_PEERCRED` and the test-only
/// `test-daemon-uid` feature is never shipped (GitHub #731; rows DPK8-DPK11).
#[cfg(all(test, unix))]
mod pam_daemon_peer_contract;
/// Calibration helper of the presence attention gate: policy and helper modules print, log and
/// write nothing, the subcommand never writes `daemon.toml`, docs, ADR and walkthrough
/// (GitHub #686; rows PACAL13-PACAL15).
#[cfg(test)]
mod presence_attention_calibration_contract;
/// Calibration helper of the presence face distance gate: daemon bounds mirrored, no output
/// or write from the measurement, docs, ADR and walkthrough (GitHub #766; rows PCAL13-PCAL15).
#[cfg(test)]
mod presence_calibration_contract;
/// Presence face distance gate: presence-only wiring, value-free refusal, docs and ADR
/// (GitHub #685; rows PFD13-PFD16).
#[cfg(test)]
mod presence_face_distance_contract;
/// The remote companion's configuration path is pinned in its user unit: the
/// `soos-config-path.conf` drop-in of `install_remote.sh` and setup, unsafe paths refused,
/// removal on uninstall, docs (GitHub #533, G204-01; rows CPP1-CPP3, CPP8; CPP4-CPP5 in
/// `setup_user_phase_contract`, CPP6-CPP7 in the soos-remote CLI tests).
#[cfg(all(test, unix))]
mod remote_config_path_pinning_contract;

/// `soos-proximity` crate rules (GitHub #682, epic #681, ADR 2026-12-12 "BLE Proximity Token
/// Foundation", rows PXY12-PXY15): registered, forbid unsafe, `std` only, no I/O or logging, only
/// the daemon and the admin CLI as consumers and never PAM, docs page, ADR, workspace trees,
/// project facts, mock strategy.
#[cfg(test)]
mod proximity_crate_contract;

/// BlueZ adapter seam, pairing store, gate and walk-away lock of `soos-daemon` (GitHub #682
/// second slice and #683, ADR 2026-12-12 "BLE Proximity Adapter Seam and Pairing Store" and ADR
/// 2026-12-12 "Proximity Gate and Walk-Away Lock", rows PXY21 and PXY31): wired only through the
/// gate handle, pinned system bus, every BlueZ call under a deadline, nothing sensitive logged,
/// symlink-refusing `0600` store, gate before any camera wake, docs.
#[cfg(test)]
mod proximity_adapter_contract;

/// Proximity pairing (GitHub #682 last PC slice, ADR 2026-12-12 "Proximity Pairing, Calibration
/// and the Phone Contract", rows PXY39 and PXY40): `soos-bluez-pairing` leaf crate on the pinned
/// bus with bounded calls and a sender-checked agent, admin writer, root checks, docs.
#[cfg(test)]
mod proximity_pairing_contract;

/// LE-only proximity link through a BlueZ GATT profile (GitHub #917, ADR 2026-12-24 "LE-Only
/// Proximity Link Through a BlueZ GATT Profile", rows PLE4-PLE8, PLE12-PLE14): the daemon never
/// calls `Device1.Connect`; one static GATT profile application, answered for BlueZ only; the
/// pairing client's guarded connect; the pure module `soos_proximity::gatt_profile`; docs, ADR.
#[cfg(test)]
mod proximity_le_link_contract;

/// Tap to unlock with the paired phone (GitHub #684, ADR 2026-12-19 "Proximity Tap Unlock: Signed
/// Challenge From the Paired Phone", rows PTU21-PTU23): rate limit equal to the remote unlock,
/// bounded calls, one `UnlockSession` site, off by default, phone contract and relay residual
/// documented.
#[cfg(test)]
mod proximity_tap_unlock_contract;

/// Activity notice of a proximity tap unlock (GitHub #684, ADR 2026-12-19 "Proximity Tap Unlock:
/// Signed Challenge From the Paired Phone" item (15), rows PTN12-PTN14): the read-only daemon
/// request behind `tap_unlock`, the record written after `UnlockSession`, the companion poll
/// without logind access, the placement under the closed lists, docs, ADR and matrix.
#[cfg(test)]
mod tap_unlock_notice_contract;

/// Rate limit shared by the proximity tap unlock and the remote unlock (GitHub #684, owner
/// decision of 2026-12-23, option A; ADR 2026-12-19 item (16), rows PTS11-PTS12): the daemon
/// gate kind before the pipeline, key mode first, the board behind `tap_unlock`, the driver
/// feeding it around its one `verify`, the companion fallback and refusals, docs and ADR.
#[cfg(test)]
mod tap_unlock_shared_limit_contract;

/// `soos-admin remote serve-check` wiring (security review 2026-11-10, PWEB-01, GitHub #586,
/// row TSV10): printed by setup after the Serve/Funnel command, documented, NixOS path rewrite.
#[cfg(test)]
mod remote_serve_check_contract;

/// Web Push freshness (security review 2026-11-10, PPHN-03, GitHub #568, rows PFR4-PFR5): the
/// service worker shows a late, undated or replayed alert or back-online notice only as the
/// fixed late text, on the raw and the mutable declarative path; constants mirrored; docs.
#[cfg(test)]
mod remote_push_freshness_contract;

/// Absence lock of the maximum security mode (GitHub #811, ADR 2026-12-12 "Presence Absence
/// Lock (Maximum Security Mode)", row ABL8): the watch never names an unlock call and locks only
/// through the dedicated logind lock path, the off branch is the pre-#811 tick, logs carry enums
/// only, docs and ADR.
#[cfg(test)]
mod absence_lock_contract;
/// Automatic passkey prompt on the web app sign-in screen (GitHub #893, rows RAP-S1 to RAP-S6):
/// first landing and session end prompt once, Sign out never, silent refusal, same ceremony.
#[cfg(test)]
mod remote_auto_sign_in_contract;
/// Device-bound credential policy of `soos-remote` (GitHub #354 Part 1, rows DBA-S1 to DBA-S3):
/// nothing new logged, the refusal wired on unlock and camera start only, docs and ADR.
#[cfg(test)]
mod remote_device_bound_contract;
/// Locate the PC on request (GitHub #679, rows LOC-S1 to LOC-S8): `soos-locate` is a leaf that
/// never logs or writes, `Fix` is redacted and closed, the GeoClue adapter uses the pinned
/// system bus only, a fix reaches the HTTP answer only, the web app loads nothing third-party.
#[cfg(test)]
mod remote_locate_contract;
/// New interface of the phone page (GitHub #921, rows PHI4 to PHI11): weight of a first load, the
/// sheet before a protected action, corners of the tab bar, five tabs, nothing old shown as current,
/// the thread of Activity, a text for each refusal, documents.
#[cfg(test)]
mod remote_phone_interface_contract;

/// Physical security key crates (GitHub #817, ADR 2026-12-12 "Physical Security Key Unlock
/// (FIDO2) and Lock on Removal", rows HWK13-HWK16): registered, forbid unsafe, the pure crate
/// has no I/O, clock, randomness or logging, the adapter has no FFI and its mock is test-only,
/// consumers limited (never PAM, not wired into the daemon yet), docs, ADR, trees, facts.
#[cfg(test)]
mod hwkey_crate_contract;

/// UPower keyboard backlight fallback of the intruder alarm lights (GitHub #743 Part 5, rows
/// ITA56 and ITA61): `soos-kbd-backlight` registered, forbid unsafe, exact dependency and
/// feature sets, no async runtime or other D-Bus crate, bounded connect, pinned system bus
/// socket, dev-only fake bus, SASL EXTERNAL only, only `soos-lights` depends on it, NixOS
/// option, unit unchanged, docs, trees, facts.
#[cfg(test)]
mod kbd_backlight_contract;

/// Opt-in lock-screen eyes companion, PR A (GitHub #840, spec `AI/architect_spec_lock_eyes.md`
/// §9.3; rows LEY0, LEY15, LEY16): QML focus, input, network, sound and process rules, the
/// `Loader` plugging with constant `file:` URLs, densities pinned between Rust and the JS core,
/// packaging, the CI Node step, the crate registration and the owner rulings R1–R3.
#[cfg(test)]
mod lock_eyes_contract;

/// Face-in-view signal of the lock-screen eyes (GitHub #840, owner decisions of 2026-12-20,
/// spec `AI/architect_spec_lock_eyes_face_signal.md`; row LEF10): the coarse
/// `LockStateFaceResponse`, the read path and producers in the daemon, the bridge and module
/// wiring, the documents and the ADR.
#[cfg(test)]
mod lock_eyes_face_contract;

/// Lock-screen mascot, PRs B0 and B1a (GitHub #840, spec `AI/architect_spec_lock_eyes_mascot.md`
/// §11.2; rows LEY28, LEY29, LEY32, LEY55): trimmed reference mockups, the pointer fail-safe,
/// hooks that never throw and their guarded locker calls, the keystroke backstop timer, the
/// gated probe entry point and probe script, and the documented keep-out `Binding`.
#[cfg(test)]
mod lock_eyes_mascot_contract;

/// The PIN blind relay and the unlock modes of a physical security key (GitHub #817 PR 3, ADR
/// 2026-12-12 "Physical Security Key PIN Blind Relay and Unlock Modes", row HWK30).
#[cfg(test)]
mod hwkey_relay_contract;

/// Plain-stick I/O of the physical security key (GitHub #817 PR 4, ADR 2026-12-18 "Physical
/// Security Key Plain-Stick I/O", row HWS10): committed stick factor only, `O_NOFOLLOW` and device
/// checked pad file I/O that never mounts, the stick only after a matched face, docs and ADR.
#[cfg(test)]
mod hwkey_stick_contract;

/// Sandbox drop-ins and review follow-ups of the physical security key (GitHub #817 PR 5, ADR
/// 2026-12-18 "Physical Security Key Sandbox Drop-ins and Review Follow-ups", row HWP7): the two
/// drop-ins relax nothing else, the base unit is unchanged, one claim per stick, the mount root
/// check, the PIN retries read twice, and the proof-less confirmation is test support only.
#[cfg(test)]
mod hwkey_sandbox_contract;

/// The physical security key unlock in setup (GitHub #817 PR 5 second part; ADR 2026-12-18
/// "Physical Security Key Sandbox Drop-ins and Review Follow-ups", amendment; row HWU6): one
/// source for the mode names, the uninstaller removes only marked drop-ins, docs and ADR.
#[cfg(test)]
mod hwkey_setup_contract;

/// The opt-in eye-state model of the double blink in setup (GitHub #881; ADR 2026-12-19
/// "Eye-State Model for the Double-Blink Intent Signal", amendment "Setup download"; rows EMD1,
/// EMD10): `download_models.sh --optional-only` on fixtures, one model id, the official HTTPS
/// prefix, the step rules and the documentation.
#[cfg(test)]
mod eye_model_setup_contract;

/// Lost mode v2 (GitHub #908, owner decisions of 2026-12-23; rows LMV11–LMV14, LMV16): the
/// persistent latch tied to both unit sandboxes, the daemon wiring of the state directory, the
/// upgrade adoption and the lock on arming, the remote unlock refusal and its companion reason,
/// and lost mode read only by the unlock in the companion.
#[cfg(test)]
mod lost_mode_persistence_contract;

/// Lost-mode sign of the lock screen (GitHub #908, owner decision 4 of 2026-12-23; rows
/// LMS9–LMS10): discreet by default, read-only, steady, and the documented snippet.
#[cfg(test)]
mod lost_mode_sign_contract;
