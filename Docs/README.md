# Technical Documentation — soos Project

Welcome to the technical documentation for **soos** (local zero-trust facial verification PAM module for Linux).

---

## Documentation Index

| Document | Description | Target Audience |
|---|---|---|
| [**IPC Protocol Specification**](IPC_PROTOCOL.md) | Specification of binary protocol v1 between `pam_soos.so` and `soos-daemon` (types, bounds, codec, invariants). | PAM Developers, Daemon Developers |
| [**PAM Module Specification**](PAM_MODULE.md) | PAM module `pam_soos.so`, `pam-bindings` 0.3.0 architecture, latency budgets, and panic safety. | PAM Developers, Contributors |
| [**Admission Crate**](ADMISSION_CRATE.md) | `soos-admission` Tokio-free admission logic of the root daemon: local-session policy, peer origin, `/etc/subuid`, connection limits, event gate, preview peer classification (GitHub #671). | Daemon Developers, Security Reviewers |
| [**Presence Core Crate**](PRESENCE_CORE_CRATE.md) | `soos-presence-core` Tokio-free presence state of the root daemon: `[presence]` configuration, lock tracker, account guard (`pam_faillock`, shadow), display gate, per-lock-period cap (GitHub #671). | Daemon Developers |
| [**Daemon Reference**](DAEMON.md) | `soos-daemon` configuration (`daemon.toml` keys and defaults), runtime behaviour and status/preview requests. | Administrators, Daemon Developers |
| [**CI/CD & Security Auditing**](CI_CD_AND_SECURITY.md) | Multi-level quality gates, `cargo-deny` dependency audits, and Docker PAM sandbox tests. | All Contributors, DevOps |
| [**Development Workflow & Branching**](DEVELOPMENT_WORKFLOW.md) | Branch strategy, multi-agent TDD cycle, PR loop, and automated Copilot review. | Contributors, AI Agents |
| [**Conventional Commits Specification**](COMMIT_CONVENTION.md) | Standardized commit message format, allowed types and scopes, and hook validation. | Contributors, AI Agents |
| [**GUI Application**](GUI_APPLICATION.md) | The `soos` desktop app (package `soos-gui`; `soos-gui` is its deprecated alias command): threading model (background daemon polling, off-UI-thread `pkexec`), camera error banners, stderr logging and the brand visual design system (palette, header, page layouts). | GUI Developers, Support |
| [**UI Design**](UI_DESIGN.md) | The look of the soos app: direction, colours and their contrast, grid, glass, shell, controls and the drawings that carry a reading. | GUI Developers, Designers |
| [**GUI Onboarding Crate**](GUI_ONBOARDING_CRATE.md) | `soos-gui-onboarding`: what the desktop app reads and changes on this PC, without drawing: features, service state, administrator actions, settings and preferences (GitHub #920). | GUI Developers, Security Reviewers |
| [**Settings Crate**](SETTINGS_CRATE.md) | `soos-settings` pure catalogue of the Settings page of the desktop app: every row with its words, range, needs and place, the reading of the settings files' text and the rules between rows (GitHub #920). | GUI Developers, Security Reviewers |
| [**UI Motion**](UI_MOTION.md) | Motion system of `soos-gui` and the `soos-remote` web app: tokens, spring (overshoot at most 4 %), signature star move, per-component specs, reduced motion (web `prefers-reduced-motion`, GUI XDG portal and overrides), egui repaint budget, static prototype. | GUI Developers, Web Developers, Owner |
| [**Security & Code Quality Guidelines**](SECURITY_AND_QUALITY_GUIDELINES.md) | Compiler profiles, workspace lints, panic safety and secure coding rules. | All Contributors, AI Agents |
| [**PAM Docker Test Matrix**](PAM_DOCKER_TEST_MATRIX.md) | Dockerized PAM matrix T1–T15 (`tests/docker/test_suite.sh`, `pam_test_runner`) and its expected outcomes. | PAM Developers, DevOps |
| [**Policy Crate**](POLICY_CRATE.md) | `soos-policy` zero-I/O authorization, rate limiting and PAD consensus logic. | Daemon Developers |
| [**Camera V4L2 Crate**](CAMERA_V4L_CRATE.md) | `soos-camera-v4l` MMAP capture manager, format negotiation and `mock-camera` feature. | Daemon Developers |
| [**Frame Crate**](FRAME_CRATE.md) | `soos-frame` pure, I/O-free `Frame`, `PixelFormat` and `SensorType` shared by capture and vision. | Vision Developers, Daemon Developers |
| [**Brand Reveal Crate**](BRAND_REVEAL_CRATE.md) | `soos-brand-reveal` pure timeline and geometry of the `soos-gui` start-up brand reveal (V17). | GUI Developers |
| [**Scene Crate**](SCENE_CRATE.md) | `soos-scene` pure drawings of the desktop interface: cascade, glass, opening, organ pipes, score relief, avatar head. | GUI Developers |
| [**soos-cli Crate**](SOOS_CLI_CRATE.md) | `soos-cli`, the terminal entry point: a small menu and the `admin`/`enroll` subcommands, forwarded unchanged to `soos-admin` and `soos-enroll` (GitHub #832). | Users, Operators, Maintainers |
| [**Setup Wizard Crate**](SETUP_TUI_CRATE.md) | `soos-setup-tui` setup wizard: the interactive full-screen `soos-setup` and its non-interactive mode, both driving `scripts/setup.sh` (GitHub #707). | Maintainers, Operators |
| [**Activity Crate**](ACTIVITY_CRATE.md) | `soos-activity` in-memory history of the locks and unlocks of one session, for the phone page: what makes an event, how an unlock gets its method, limits. | Remote Companion Developers, Security Reviewers |
| [**Ring Crate**](RING_CRATE.md) | `soos-ring` find-my-PC ring of the phone companion: generated alarm, audio-sink supervisor, restore guarantee. | Remote Companion Developers, Security Reviewers |
| [**Intruder Crate**](INTRUDER_CRATE.md) | `soos-intruder` intruder alarm of the phone companion: pure state machine, armed-state file codec, strobe timing. | Remote Companion Developers, Security Reviewers |
| [**Keyboard Backlight Crate**](KBD_BACKLIGHT_CRATE.md) | `soos-kbd-backlight` UPower keyboard backlight client of `soos-lights`: minimal blocking D-Bus subset on the pinned system bus, bounded reader, `KbdBus` seam, dev-only fake bus. | Remote Companion Developers, Security Reviewers |
| [**Lights Crate**](LIGHTS_CRATE.md) | `soos-lights` intruder alarm lights: loopback OpenRGB SDK client, strobe drivers, restore record, `lights.toml`, the user unit; photosensitivity warning. | Remote Companion Developers, Security Reviewers, Packagers |
| [**Lock Eyes Crate**](LOCK_EYES_CRATE.md) | `soos-lock-eyes` opt-in setting of the quickshell lock-screen eyes: `lock-eyes.toml` codec, owner-checked bounded read, watcher, atomic write under the lock. | Lock-Screen Developers, Security Reviewers |
| [**Locate Crate**](LOCATE_CRATE.md) | `soos-locate` on-request position of the PC for the phone companion: redacted fix, typed errors, request gate, GeoClue2 adapter on the pinned system bus. | Remote Companion Developers, Security Reviewers |
| [**Locate Types Crate**](LOCATE_TYPES_CRATE.md) | `soos-locate-types` pure, I/O-free locate mode, error and outcome enums, re-exported by `soos-locate` (owner decision of 2026-12-19 on LOC-S1, GitHub #671). | Remote Companion Developers, Security Reviewers |
| [**TFLite to ONNX Crate**](TFLITE_ONNX_CRATE.md) | `soos-tflite-onnx` bounded in-memory converter of the MediaPipe Face Landmarker bundle, the eye-state model of the presence intent gesture. | Inference Developers, Security Reviewers |
| [**Intent Crate**](INTENT_CRATE.md) | `soos-intent` pure deliberate-gesture state machine (double blink, long closure) of the opt-in presence intent signal. | Daemon Developers, Security Reviewers |
| [**Sonar Helper Crate**](SONAR_HELPER_CRATE.md) | `soos-sonar-helper`, the user-level audio helper of the experimental sonar: internal-speaker rule, fixed-path PipeWire / PulseAudio tools, self-test and calibration, wiped buffers; off by default. | Daemon Developers, Security Reviewers, Packagers |
| [**Sonar Crate**](SONAR_CRATE.md) | `soos-sonar` pure DSP of the experimental, opt-in ultrasonic sonar presence sensing (chirp, echo profile, calibration, verdict); the sonar never unlocks. | Daemon Developers, Security Reviewers |
| [**Companion HTTP Crate**](COMPANION_HTTP_CRATE.md) | `soos-companion-http` bounded HTTP/1.1 framing of the phone companion: request-head parser, passkey body reader, response, SSE and camera-stream encoders (GitHub #671). | Remote Companion Developers, Security Reviewers |
| [**Companion State Crate**](COMPANION_STATE_CRATE.md) | `soos-companion-state` owner-checked state files of the phone companion: bounded owner- and mode-checked reads, atomic `0600` writes under an exclusive lock, and the `UnixClock`/`BoxFuture` seam aliases (GitHub #671). | Remote Companion Developers, Security Reviewers |
| [**Password Alerts Crate**](PASSWORD_ALERTS_CRATE.md) | `soos-password-alerts` failed-password alerts of the phone companion: bounded system-journal parser and classifier, attempt correlation, bounded alert history and the `0600` acknowledgement file (GitHub #671). | Remote Companion Developers, Security Reviewers |
| [**Companion Identity Crate**](COMPANION_IDENTITY_CRATE.md) | `soos-companion-identity` request identity of the phone companion: the host, identity and Funnel classification checks, the validated Tailscale login and the single-use WebAuthn challenge store (GitHub #671). | Remote Companion Developers, Security Reviewers |
| [**Companion Audit Crate**](COMPANION_AUDIT_CRATE.md) | `soos-companion-audit` fixed-text audit lines of the phone companion: static callsites with target `soos_remote::audit` and fixed-vocabulary fields only (GitHub #671). | Remote Companion Developers, Security Reviewers |
| [**Companion Credentials Crate**](COMPANION_CREDENTIALS_CRATE.md) | `soos-companion-credentials` owner credentials of the phone companion: the `0600` passkey store file, the passkey-set baseline watch, the one-time enrolment code file and the Funnel web sessions (GitHub #671). | Remote Companion Developers, Security Reviewers |
| [**Push Core Crate**](PUSH_CORE_CRATE.md) | `soos-push-core` Tokio-free Web Push domain of the phone companion: `0600` subscription store, coalescing scheduler, fixed-vocabulary notification payloads and notices, transport seam, view types and the Tokio-free offline history (GitHub #671). | Remote Companion Developers, Security Reviewers |
| [**Power Supply Crate**](POWER_SUPPLY_CRATE.md) | `soos-power-supply` bounded read-only reader of the kernel power-supply class behind the phone companion's battery level (GitHub #671). | Remote Companion Developers, Security Reviewers |
| [**Web Crypto Crate**](WEB_CRYPTO_CRATE.md) | `soos-web-crypto` web cryptography of the phone companion: WebAuthn ES256 verification, Web Push encryption and VAPID, the CSPRNG seam (GitHub #671). | Remote Companion Developers, Security Reviewers |
| [**Proximity Crate**](PROXIMITY_CRATE.md) | `soos-proximity` pure BLE proximity token logic: paired device types, RSSI median filter, `Near`/`Uncertain`/`Away` machine, signed challenge format, calibration, v2 pairing record. | Daemon Developers, Security Reviewers |
| [**Hardware Key Crate**](HWKEY_CRATE.md) | `soos-hwkey` pure physical security key logic: credential store rules, single-use challenges, FIDO2 ES256 assertion verification, plain-stick rotating pad with clone detection, mode decision, lock on removal (GitHub #817). | Daemon Developers, Security Reviewers |
| [**CTAP PIN Crate**](CTAP_PIN_CRATE.md) | `soos-ctap-pin` pure platform side of the CTAP2 PIN/UV auth protocols (ECDH, HKDF, AES-256-CBC, HMAC), shared by `soos-admin key enroll` and the PIN blind relay of `pam_soos.so` (GitHub #817). | PAM Developers, Security Reviewers |
| [**Hardware Key Adapter Crate**](HWKEY_ADAPTER_CRATE.md) | `soos-hwkey-adapter` authenticator seam and mock, CTAPHID framing, FIDO hidraw discovery, root-only `0600` credential store file, CTAP2 transport over hidraw, enrolment, removal monitor, `soos-admin key enroll \| list \| revoke \| purge` (GitHub #817). | Daemon Developers, Security Reviewers, Operators |
| [**Build Your Own FIDO2 Security Key**](DIY_SECURITY_KEY.md) | Raspberry Pi Pico 2 (RP2350) with pico-fido v8.0 (pinned, SHA-256 checked): flashing, presence button, PIN, irreversible secure boot and secure lock, enrolment and use with soos (`soos-admin key enroll`, `[hwkey] mode`, `key_pin`), websites and SSH, honest limits (GitHub #818). | Operators, Security Reviewers |
| [**Proximity Tap Unlock**](PROXIMITY_TAP_UNLOCK.md) | `[proximity] tap_unlock` (off by default): unlock the locked session with a tap on the paired phone, which signs a fresh challenge while `Near`; typed refusals, phone GATT contract, relay residual. | Administrators, Android Developers, Security Reviewers |
| [**Proximity Pairing**](PROXIMITY_PAIRING.md) | `soos-admin proximity pair | unpair`: numeric-comparison bond, soos GATT service check, calibration at the desk, nothing stored on failure; the Android phone contract. | Administrators, Android Developers, Security Reviewers |
| [**BlueZ Pairing Crate**](BLUEZ_PAIRING_CRATE.md) | `soos-bluez-pairing` BlueZ bonding client of the admin CLI: pairing seam, bounded calls, one-shot agent served by hand. | Admin CLI Developers, Security Reviewers |
| [**Preview JPEG Crate**](PREVIEW_JPEG_CRATE.md) | `soos-preview-jpeg` JPEG path of the phone companion's live camera view: frame validation, conversion and bounded baseline JPEG encoding (GitHub #671). | Remote Companion Developers, Security Reviewers |
| [**Vision Crate**](VISION_CRATE.md) | `soos-vision` preprocessing, alignment, PAD wiring and cosine matching. | Vision Developers |
| [**Inference ORT Crate**](INFERENCE_ORT_CRATE.md) | `soos-inference-ort` isolated ONNX Runtime CPU sessions and manifest shape validation. | Vision Developers |
| [**Biometric Store Crate**](BIOMETRIC_STORE_CRATE.md) | `soos-biometric-store` encrypted embeddings at rest. | Daemon Developers, Security Reviewers |
| [**Evidence Store Crate**](EVIDENCE_STORE_CRATE.md) | `soos-evidence-store` opt-in encrypted intrusion snapshots and retention. | Daemon Developers, Security Reviewers |
| [**Enrollment CLI**](ENROLLMENT_CLI.md) | `soos-enroll` root enrollment and diagnostics tool. | Operators, Contributors |
| [**Memory Protection & Swap Hardening**](MEMORY_PROTECTION_AND_SWAP.md) | `mlock` page pinning and zeroization of keys, embeddings and frames. | Security Reviewers |
| [**Packaging & Provisioning**](PACKAGING_AND_PROVISIONING.md) | Build dependencies, installer, packages, runtime paths and modes. | Packagers, Operators |
| [**Releasing**](RELEASING.md) | Release dry run `scripts/release_dry_run.sh` (reproducible source and vendor tarballs, `SHA256SUMS`, offline build from the tarballs; publishes nothing) and the owner-only release checklist (OpenPGP key, signed tag, GitHub Release, channels). | Owner, Packagers |
| [**Distribution Deployment Guide**](DISTRIBUTION_DEPLOYMENT.md) | Per-distribution PAM activation, validation and rollback. | Operators, Packagers |
| [**Network Lock**](NETWORK_LOCK.md) | Opt-in polkit Wi-Fi lock (`soos-admin network-lock`): locked NetworkManager actions, administrator prompt on every request, rfkill option, status diagnostic, documented gaps. | Operators, Security Reviewers |
| [**Lock-Screen Widget**](LOCKSCREEN_WIDGET.md) | Animated soos face-scan state on the lock screen: the `soos-lockstatus` bridge (hyprlock labels, `--watch`), the `soos-lock-widget` swaylock-plugin background, the three designs on GNOME, KDE Plasma, quickshell and swaylock-plugin, the three visible states, per-user coordination, reduced motion, setup and troubleshooting. | Operators, Desktop Users, Security Reviewers |
| [**Remote Companion**](REMOTE_COMPANION.md) | `soos-remote` user-level lock status page, remote lock and passkey remote unlock over Tailscale Serve or Funnel (on after `scripts/setup.sh`, off in a manual install): trust model, accepted unlock risk, `LockedHint` requirements, per-user install, out-of-scope list. | Operators, Security Reviewers |
| [**README Assets**](README_ASSETS.md) | Reproducible, synthetic README screenshots: `Docs/assets` layout, budget and formats, `MANIFEST.toml`, the headless `soos-gui` capture (`readme-capture` feature, CPU rasterizer, drift check) and the optional phone web app capture. | Contributors, AI Agents |
| [**NixOS Support**](NIXOS.md) | `flake.nix` and `nix/`: why the FHS installer, the packages and `scripts/setup.sh` cannot run on NixOS, the package and NixOS module that replace them (system ONNX Runtime, `pam_soos.so` naming, `/usr/bin` helper paths, attested models from fixed-output derivations, generated PAM stacks), the `soos-remote` user service and its `remote.toml` bootstrap, the Tailscale firewall rule, the Android SDK dev shell, the verification checklist and the deliberate gaps. | Packagers, Operators, AI Agents |
| [**macOS Port**](MACOS_PORT.md) | Specification of the macOS crates (`crates/macos-*`) in this repository: unlock surfaces, TCC capture model, RGB-only tier, portable crates and dependency guard, isolation rules, signing, owner checklist. | Owner, Contributors, Security Reviewers |

---

## Project README

The root [`README.md`](../README.md) is the product landing page: hero, Why soos, features, screenshots,
Quick Start, upgrade, How it works (Mermaid diagram), security model, comparison, FAQ, roadmap,
documentation, contributing and license. Its structure and links are checked by
`soos-invariants::readme_contract` (ADR 2026-10-17, rows RDM1–RDM8, RDM10–RDM13), its images by
`readme_assets_contract` ([README Assets](README_ASSETS.md)). Screenshots are regenerated from synthetic
data with [`scripts/capture_readme_assets.sh`](../scripts/capture_readme_assets.sh), never edited by hand;
editing rules are in [Development Workflow](DEVELOPMENT_WORKFLOW.md) §10.

---

## Architectural Reference Documents

For core security requirements, design decisions, and system constraints:
- [`AI/ARCHITECTURE.md`](../AI/ARCHITECTURE.md): Threat model, latency budgets, privilege separation, and non-negotiable security invariants.
- [`AI/DECISIONS.md`](../AI/DECISIONS.md): Architectural Decision Records (ADR) log.
- [`AI/MOCK_STRATEGY.md`](../AI/MOCK_STRATEGY.md): Hardware simulation and mock testing strategy.
- [`AI/ROLES_AND_WORKFLOW.md`](../AI/ROLES_AND_WORKFLOW.md): Multi-agent operational guidelines and responsibilities.
- [`AI/VERIFICATION_MATRIX.md`](../AI/VERIFICATION_MATRIX.md): Acceptance criteria and test coverage matrix per component.
- [`AI/walkthroughs/`](../AI/walkthroughs/): Sequential changelog and technical audit walkthroughs for every step.
