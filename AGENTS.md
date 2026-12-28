# Project Rules — soos (Linux Biometric PAM)

## Project Identity
- **Name**: soos (formerly "Zero-Trust Linux Hello" / "ZTLH")
- **Mission**: Local facial verification PAM module for Linux; the macOS port lives in this repository, in isolated `crates/macos-*` crates (ADR 2026-12-01 "macOS Port in This Repository")
- **Language**: Rust, Cargo workspace monorepo

---

## Strict Project-Wide Language Policy: English Only
- **All Deliverables in English**:
  - Source code, function names, docstrings, and inline comments MUST be in English.
  - All documentation in `Docs/` and `AI/` MUST be written in English.
  - All walkthroughs in `AI/walkthroughs/` MUST be numbered and written in English.
  - All Git commit messages, branch names, and Pull Request titles/descriptions MUST be in English.
  - All script outputs, logs, diagnostics, and errors MUST be in English.
  - All directory and file names MUST be in English (e.g. no French words like `ET`, `CYCLE`, etc.).
- **User Language Decoupling**:
  - Even if the user submits tasks, questions, or prompts in French (or any other language), the AI MUST generate ALL project code, documentation, commits, PRs, and walkthroughs exclusively in professional English. (Conversational replies in chat may respond in the user's language, but zero non-English content may enter git).

---

## Mandatory Reference Documents (Full Context Mandate)
Before any implementation, the agent MUST read and ingest the full context from `AI/` and `Docs/`:
1. `AI/ARCHITECTURE.md` — Master architecture, threat model, invariants, latency budget
2. `AI/DECISIONS.md` — ADR register (anti-hallucination)
3. `AI/BACKLOG.md` — Complete development backlog and issue specifications
4. `AI/VERIFICATION_MATRIX.md` — Component acceptance criteria matrix
5. `AI/MOCK_STRATEGY.md` — Hardware-free simulation strategy
6. `AI/ROLES_AND_WORKFLOW.md` — Multi-agent roles and quality guidelines
7. `Docs/SECURITY_AND_QUALITY_GUIDELINES.md` — Security guidelines, compiler profiles, workspace lints
8. `Docs/DEVELOPMENT_WORKFLOW.md` — Complete TDD lifecycle and testing guidelines
9. `Docs/COMMIT_CONVENTION.md` — Conventional Commits 1.0.0 specification
10. `Docs/IPC_PROTOCOL.md` — IPC framing and codec constraints

---

## Strict Test Integrity Invariant (Zero Test Weakening)
- **Tests Are Immutable Contracts**: Tests authored during Phase 2 (Tester Agent) represent the contractual acceptance criteria derived from `AI/BACKLOG.md` and `AI/VERIFICATION_MATRIX.md`.
- **Zero Weakening / Bypassing**: Under **NO circumstances** is an AI agent permitted to modify, weaken, delete, or bypass an existing test to make it pass with broken or incomplete production code.
- **Perseverance Required**: If a test fails, the AI MUST persevere, analyze the root cause, and fix the production implementation until all tests pass cleanly. Artificially weakening tests is considered an architectural invariant violation.

---

## Multi-Agent TDD Workflow (Strict 4-Phase Cycle)
For every functional feature or modification:

### Phase 1 — Architect Agent
- Specify structs, enums, traits, and error types.
- Check alignment with `AI/ARCHITECTURE.md`.
- Identify affected security invariants and bounds.

### Phase 2 — Tester Agent
- Write unit tests BEFORE production code (TDD Red Phase).
- Tests MUST fail initially.
- Every PAM pathway must include an automated test asserting `PAM_IGNORE` fallback.

### Phase 3 — Auditor Agent
- Hunt down panics (`unwrap`, `expect`) in PAM and FFI pathways.
- Ensure bounded memory allocations and zero leaks.
- Validate `#![forbid(unsafe_code)]` in business crates.
- Ensure zero sensitive data (passwords, embeddings, raw frames) is logged or exposed.

### Phase 4 — Developer Agent
- Implement minimal code to turn all tests green.
- Comply with all constraints defined in preceding phases.

---

## Immutable Architectural Decisions
- **IPC**: Unix Domain Socket only (`SOCK_SEQPACKET` / framed `SOCK_STREAM`).
- **PAM Module**: NEVER start an asynchronous runtime (Tokio). Blocking `std::os::unix::net::UnixStream` only. Every blocking PAM operation has an explicit deadline derived from the clamped `timeout_ms` (default 1000 ms, range 10–5000 ms, `crates/pam/src/config.rs`); nothing is ever unbounded (ADR 2026-09-30 "PAM Deadline Derived From Clamped `timeout_ms`"). One narrow exception, approved by the owner on 2026-12-13: the security key PIN prompt (a PAM conversation call, human time, like the password prompt) is not charged to the deadline; a fresh clamped `timeout_ms` budget covers every socket step after it, the daemon bounds its wait for the PIN hash to 60 s, and everything else stays bounded (ADR 2026-12-12 "Physical Security Key PIN Blind Relay and Unlock Modes" item (4)).
- **Panic Safety**: Mandatory `catch_unwind` wrapping all FFI boundaries, systematically returning `PAM_IGNORE`.
- **Camera**: Among soos components, the root daemon owns `/dev/video*` while it runs (`soos-enroll` and the GUI direct mode open it only while the daemon is stopped), and it holds the device exclusively only while it streams. The operating system still lets other seat users (systemd `uaccess` ACL) and members of the `video` group open the camera, for example during auto-standby; a foreign holder makes face authentication fail closed (ADR 2026-12-11 "The Daemon Holds the Camera Exclusively Only While It Streams", GitHub #565). `v4l` crate in production, not `nokhwa`.
- **AI**: `ort` (ONNX Runtime) CPU only. Absolute prohibition against OpenCV.
- **Naming**: Shared object is `pam_soos.so`, background daemon is `soos-daemon`, project is `soos`.
- **Commits**: Strict adherence to Conventional Commits 1.0.0 (enforced via `.githooks/commit-msg`).
- **Platforms**: The decisions above are the Linux architecture and are never relaxed for macOS. macOS-only code lives only in `crates/macos-*` (packages `soos-macos-*`): every dependency table behind `cfg(target_os = "macos")`, `#![cfg(target_os = "macos")]` in `src/lib.rs`, no Linux-only dependency, and no other crate depends on it, so the Linux build is unchanged (ADR 2026-12-01 "macOS Port in This Repository", guarded by `tests/invariants/src/portable_crates_contract.rs` MSR1–MSR4).

---

## Strict Prohibitions
- ❌ NEVER use OpenCV
- ❌ NEVER start Tokio inside the PAM `.so`
- ❌ NEVER use `unwrap()` or `expect()` in PAM production code
- ❌ NEVER accept, store, or transmit passwords over the IPC socket
- ❌ NEVER make the IPC socket world-writable (`0666`)
- ❌ NEVER log frames, biometric embeddings, or credentials
- ❌ NEVER convert an error into `PAM_SUCCESS`

---

## Workspace Monorepo Structure
```
soos/
├── Cargo.toml              # workspace resolver="2"
├── crates/
│   ├── protocol/           # bounded schemas, codec v1, fuzz
│   ├── policy/             # authorization logic, rate limit, zero I/O
│   ├── pam/                # cdylib pam_soos.so
│   ├── daemon/             # root binary, Tokio
│   ├── activity/           # soos-activity pure in-memory history of the locks and unlocks of one session, for the phone page (std only; GitHub #921)
│   ├── admission/          # soos-admission Tokio-free admission logic of soos-daemon: session policy, peer origin, subuid, limits, event gate, last yes of each account (GitHub #671)
│   ├── presence-core/      # soos-presence-core Tokio-free presence state of soos-daemon: config, lock tracker, account guard, display gate (GitHub #671)
│   ├── camera-v4l/         # V4L2, mock-camera feature
│   ├── frame/              # soos-frame pure frame types (portable, shared with the macOS crates)
│   ├── vision/             # preprocessing, alignment, preview frames of the daemon
│   ├── intent/             # soos-intent pure deliberate-gesture machine of the presence intent signal (std only)
│   ├── tflite-onnx/        # soos-tflite-onnx pure bounded in-memory TFLite to ONNX converter of the MediaPipe eye-state bundle (std only, no dependency; GitHub #680)
│   ├── sonar/              # soos-sonar pure DSP of the experimental opt-in ultrasonic sonar presence sensing: chirp, echo profile, calibration SNR gate, verdict; never unlocks (std only; GitHub #819)
│   ├── sonar-helper/       # soos-sonar-helper user-level audio helper of the sonar: internal-speaker rule, fixed-path pw-cat streams pinned to the built-in device, self-test and calibration, wiped buffers, verdict message; off by default (GitHub #819 PR 2)
│   ├── inference-ort/      # isolated ONNX Runtime CPU
│   ├── biometric-store/    # encrypted embeddings at rest
│   ├── evidence-store/     # opt-in intrusion snapshots
│   ├── enrollment-cli/     # root enrollment CLI
│   ├── admin-cli/          # non-biometric diagnostic CLI
│   ├── gui/                # soos-gui package: the desktop app, program `soos` (`soos-gui` is a deprecated alias link; GitHub #832)
│   ├── gui-onboarding/     # soos-gui-onboarding what the desktop app reads and changes on this PC, without drawing: features, service state, administrator actions, settings and preferences (no egui; only soos-gui depends on it; GitHub #920)
│   ├── settings/           # soos-settings pure catalogue of the Settings page of the desktop app: rows, words, ranges, needs, what goes off together, reading of the settings files' text (no I/O; GitHub #920)
│   ├── brand-reveal/       # soos-brand-reveal pure timeline and geometry of the GUI start-up brand reveal (std only)
│   ├── scene/              # soos-scene pure drawings of the desktop interface: cascade, glass, opening, organ pipes, score relief, avatar head (std only; GitHub #920)
│   ├── remote/             # soos-remote user-level lock status, remote lock and opt-in unlock companion
│   ├── web-crypto/         # soos-web-crypto pure WebAuthn verification, Web Push crypto and CSPRNG seam of soos-remote (GitHub #671)
│   ├── preview-jpeg/       # soos-preview-jpeg pure JPEG path of the soos-remote live camera view (GitHub #671)
│   ├── companion-http/     # soos-companion-http bounded HTTP/1.1 head parser, body reader and response encoders of soos-remote (GitHub #671)
│   ├── power-supply/       # soos-power-supply bounded read-only power-supply class reader of the soos-remote battery level (GitHub #671)
│   ├── companion-state/    # soos-companion-state owner-checked state files of soos-remote: bounded reads, atomic writes under a lock (GitHub #671)
│   ├── companion-credentials/ # soos-companion-credentials owner credentials of soos-remote: passkey store, passkey-set watch, enrolment code file, web sessions (GitHub #671)
│   ├── companion-identity/ # soos-companion-identity request identity of soos-remote: host, identity and Funnel checks, Tailscale login, WebAuthn challenge store (GitHub #671)
│   ├── companion-audit/    # soos-companion-audit fixed-text audit lines of soos-remote: static callsites, target soos_remote::audit, fixed-vocabulary fields (GitHub #671)
│   ├── password-alerts/    # soos-password-alerts failed-password alerts of soos-remote: journal parser and classifier, correlation, bounded history (GitHub #671)
│   ├── push-core/          # soos-push-core Tokio-free Web Push domain of soos-remote: subscription store, coalescing scheduler, payloads and notices, view types, offline history (GitHub #671)
│   ├── ring/               # soos-ring find-my-PC ring: alarm tone, audio-sink supervisor and restore guarantee (leaf crate, no Tokio)
│   ├── intruder/           # soos-intruder intruder alarm: pure state machine, armed-state file codec, strobe timing (leaf crate, no Tokio)
│   ├── lights/             # soos-lights intruder alarm lights: minimal blocking OpenRGB SDK client on loopback, strobe drivers, restore record (user service, no Tokio)
│   ├── kbd-backlight/      # soos-kbd-backlight UPower keyboard backlight client of soos-lights: minimal blocking D-Bus client on the pinned system bus, KbdBus seam, dev-only fake bus (GitHub #743 Part 5)
│   ├── locate/             # soos-locate on-request position of the PC: redacted fix, typed errors, request gate, GeoClue2 adapter on the pinned system bus (GitHub #679)
│   ├── locate-types/       # soos-locate-types pure, I/O-free locate mode, error and outcome enums, re-exported by soos-locate (GitHub #671, LOC-S11)
│   ├── proximity/          # soos-proximity BLE proximity token logic: paired device, RSSI filter, Near/Uncertain/Away machine, challenge format, gate decision, walk-away timer (std only)
│   ├── bluez-pairing/      # soos-bluez-pairing BlueZ bonding client of `soos-admin proximity pair | unpair`: bounded calls on the pinned system bus, one-shot agent (GitHub #682)
│   ├── push-protocol/      # soos-push-protocol pure wire contract shared with the push sender
│   ├── push-sender/        # soos-push-sender sandboxed outbound Web Push system service (DynamicUser, per-user socket)
│   ├── lockstatus/         # soos-lockstatus user-level lock-screen scan-state bridge (hyprlock, --watch)
│   ├── lock-widget/        # soos-lock-widget swaylock-plugin layer-shell scan widget
│   ├── lock-eyes/          # soos-lock-eyes opt-in setting of the lock-screen eyes companion: codec, owner-checked read, atomic write (GitHub #840), and the design of the GNOME lock screen (GitHub #924)
│   ├── hwkey/              # soos-hwkey pure physical security key logic: credential store rules, challenges, FIDO2 ES256 assertion verification, plain-stick pad, mode decision, lock on removal (no I/O; GitHub #817)
│   ├── hwkey-adapter/      # soos-hwkey-adapter authenticator seam and mock, CTAPHID hidraw transport, CTAP2, PIN protocol, enrolment, PIN relay, FIDO hidraw discovery, removal monitor, 0600 credential store file (pure Rust, no libfido2; GitHub #817)
│   ├── ctap-pin/           # soos-ctap-pin pure platform side of the CTAP2 PIN/UV auth protocols (ECDH, HKDF, AES-256-CBC, HMAC), shared by the admin CLI and the PIN blind relay of pam_soos.so (no I/O, no randomness; GitHub #817)
│   ├── setup-tui/          # soos-setup-tui setup wizard engine and the soos-setup driver of scripts/setup.sh (GitHub #707)
│   ├── cli/                # soos-cli terminal entry point: small menu, `admin`/`enroll` forwarded unchanged to the sibling soos-admin/soos-enroll (GitHub #832)
│   └── macos-*/            # macOS-only crates, cfg(target_os = "macos") (none yet; ADR 2026-12-01)
├── models/                 # manifest.toml + SHA-256 checksums
├── tests/
│   ├── invariants/         # soos-invariants static repository checks
│   ├── fixtures/           # soos-test-fixtures: synthetic frames, PAD presentations, ONNX graphs
│   ├── docker/             # Dockerized PAM matrix (pam_test_runner)
│   ├── distro/             # per-distribution package validation
│   ├── browser/            # dev-only Playwright bench of the soos-remote web app
│   └── physical/           # real-hardware validation suite
└── AI/                     # AI documentation and walkthroughs
```

---

## Crate Granularity (MANDATORY)
Compile time and peak memory are set by the largest crates: rustc compiles one crate mostly on one core, and any change recompiles the whole crate. Keep the workspace made of small, focused crates (ADR 2026-12-02 "Fast Build and Test Loop and Crate Granularity", GitHub #671).
- A new feature with its own domain (a protocol, a store, a platform adapter, an independent subsystem of the daemon or of the companion) goes into **its own crate** under `crates/`, with a narrow public API, instead of growing an existing crate.
- Split a crate when it passes about **20,000 lines of Rust in its `src/`**, or when one part of it changes often while the rest is stable. The invariant BL7 (`tests/invariants/src/build_loop_contract.rs`) fails the build when any crate under `crates/` passes the threshold, so the split is due before the PR that crosses it merges. Integration tests do not count towards the threshold; their build cost is handled by grouping them into few test binaries (one `tests/it` target per crate, plus separate binaries only for suites with process-global state) and by test-name filters (owner decision Q1 of GitHub #671, ADR 2026-12-10 "Split of `soos-remote` Into Domain Crates"). Today (2026-12-19, `src/` / total lines, `wc -l` of every `*.rs`) `remote` (~18,260 / ~75,390 on 2026-12-26, after PR 1 extracted `soos-web-crypto`, ~1,680 / ~3,500, PR 2 `soos-preview-jpeg`, ~430 / ~1,060, PR 3 `soos-companion-http`, ~760 / ~1,720, PR 4 `soos-power-supply`, ~1,120 / ~2,190, PR 8 `soos-companion-state`, ~270 / ~270, PR 9 `soos-password-alerts`, ~2,100 / ~2,100, the push extraction `soos-push-core`, ~2,250 / ~2,250, the owner-credentials extraction `soos-companion-credentials`, ~1,470 / ~1,470, the request-identity extraction `soos-companion-identity`, ~950 / ~2,030, and the audit extraction `soos-companion-audit`, ~1,030 / ~1,030) is below it with a margin of about 1,740 lines (it had passed it with locate-on-request, GitHub #679, and grown back to ~19,320 by 2026-12-19; ADR 2026-12-19 "Pure Locate Types in `soos-locate-types` and Extraction of `soos-companion-audit` From `soos-remote`" names the next cuts); `daemon` (~19,680 / ~68,210 on 2026-12-27, about 320 lines under the threshold: plan the next extraction, `config.rs` first, before a change that adds much code to it; after PR 5 extracted `soos-admission`, ~2,900 / ~3,610, PR 10 `soos-presence-core`, ~3,200 / ~6,320, and the preview frame preparation, ~430, moved to `soos-vision`, ~4,400 / ~12,840), `gui` (~19,750 / ~45,490 on 2026-12-27, after GitHub #920 put the drawings in `soos-scene`, ~4,270 / ~8,010, the catalogue of the settings in `soos-settings`, ~4,390 / ~6,940, and moved out `soos-gui-onboarding`, ~5,950 / ~6,030) and `admin-cli` (~14,080 / ~28,570) are below it but carry the largest test suites. The split of `remote` and the admission and presence extractions and test-binary consolidation of `daemon` were tracked in GitHub #671 (closed once BL7 enforced the threshold) (spec `AI/architect_spec_split_remote_daemon.md`), and each split PR refreshes these figures. ADR 2026-12-12 "Crate Size Assessment of `soos-daemon`, `soos-gui` and `soos-admin-cli`" records why none of the three is split now, the trigger that reopens each, and the next step for `gui` and `admin-cli`: grouping their per-file integration test binaries into one `tests/it` target each, done by ADR 2026-12-18 "Consolidation of the `soos-gui` and `soos-admin-cli` Integration Test Binaries" (`gui` 45 → 4 integration test binaries, `admin-cli` 41 → 2, allow-lists pinned by SPL16). Test-only members are exempt from the split rule but not from the cost: `tests/invariants` (~111,200 lines) is rebuilt by every full test build, so group new contracts by theme in their own modules and run them with a test-name filter while iterating.
- Pure logic lives in crates without heavy dependencies (no Tokio, egui or `ort`) so it builds and tests fast; adapters (camera, PAM, UI, network) stay thin.
- Dependencies point one way and are documented; no cycles, no catch-all "util" crate that everything depends on.
- Every new crate gets its `Docs/<NAME>_CRATE.md` page, its entry in the workspace trees of this file and `AI/ARCHITECTURE.md`, and, for a business crate, `#![forbid(unsafe_code)]` plus its entry in `test_business_crates_forbid_unsafe_code` (`tests/invariants/src/lib.rs`). It is also classified for the candid review: in `SENSITIVE_PATHS` (`scripts/candid_subagent.sh`) or in `ORDINARY_CRATES` (`tests/invariants/src/artifact_freshness_contract.rs`).
- A PR that creates or splits a crate states the `cargo build --timings` critical path before and after.

---

## Branching & Pull Request Policy (MANDATORY)
- **Never commit directly to `main`**: All work must be conducted on a dedicated topic branch.
- **Branch Naming**:
  - `feat/<name>`: New feature (e.g. `feat/ipc-client`)
  - `fix/<name>`: Bug fix or security patch (e.g. `fix/pam-timeout`)
  - `test/<name>`: Tests, benchmarks, or fixtures (e.g. `test/fuzz-codec`)
  - `chore/<name>`: Tooling, CI, dependencies, docs (e.g. `chore/commit-convention`)
  - No other prefix is allowed (commit types such as `refactor` or `docs` are not branch prefixes). The merged historical branches `refactor/remove-ort-landmark-detector`, `refactor/vision-pipeline-3-model`, `refactor/model-ids-nextgen`, `refactor/mock-backends-nextgen` and `docs/nextgen-model-documentation` stay registered in `scripts/sync_issue.py` as frozen `LEGACY_BRANCHES`; `--check` rejects any new one.
  - The name after the prefix is lowercase kebab-case (`[a-z0-9][a-z0-9._-]*`, at most 100 characters in total). `scripts/check_branch_name.sh` enforces the rule in `save.sh`, `scripts/pr_loop.sh` and the `PR Title (Conventional Commits)` CI job, on the head branch of every pull request (GitHub #715). A pull request from `main`, including a fork's `main`, fails. The only exemption is `dependabot/` branches opened by `dependabot[bot]` from this repository.
- **Maintainers' agents only**: the loop below applies only to an agent that works for a person with write access to `soos-security/soos`, at that person's request. Any other agent never opens a pull request, comments or merges on its own: it follows `CONTRIBUTING.md` ("Rules for external contributors", "Use of AI") and stops at the local commit, so that its user reads, builds and tests the change, then opens the pull request personally.
- **Issue Reference**: `Closes #N` or `Fixes #N` only when the change resolves the whole issue; otherwise `Refs #N`.
- **Autonomous Loop to Merge (MANDATORY)**:
  1. **Phase 0 — Topic Branch**: `git checkout -b <type>/<name>`. Pre-commit hook prevents direct commits to `main`.
  2. **Phases 1 to 4 — TDD Cycle**: Architect → Tester → Auditor → Developer.
  3. **Documentation & Walkthrough**: Update technical docs in `Docs/` and author sequential walkthrough in `AI/walkthroughs/NN_<name>.md`.
  4. **Validation & Candid Pre-Push Review**: Execute local quality pipeline and `./scripts/candid_review.sh` (context-free, impartial audit of the raw diff for logic, security invariants, panic safety, and English policy). A security-sensitive diff (`SENSITIVE_PATHS` in `scripts/candid_subagent.sh`) needs a second, independent review.
  5. **Autonomous Push & PR**: `./save.sh --auto-merge` (or `scripts/pr_loop.sh`) opens PR and monitors CI checks (Quality, Security, PAM Docker).
  6. **Streamlined Auto-Merge**: When all GitHub Actions CI checks are green, the PR is automatically squash-merged into `main` without requiring external review, and local `main` is updated.
  7. **Zero Human Friction**: The AI agent completes the cycle autonomously through merge.

---

## Rust Coding Conventions
- `#![forbid(unsafe_code)]` in every business crate (at least `protocol`, `policy`, `vision`; the authoritative list is `test_business_crates_forbid_unsafe_code` in `tests/invariants/src/lib.rs`).
- `unsafe` isolated, documented with safety invariants, and confined to adapter crates (`pam`, `camera-v4l`).
- `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test` required before any commit (per-crate while iterating, full workspace before the commit: see Fast Build and Test Loop).
- Use `./save.sh` for quality-checked commits.
- Use `./run_tests.sh` for Dockerized PAM integration tests.

---

## Fast Build and Test Loop (MANDATORY)
Agents build and test this workspace many times per task, often on a 16 GB laptop. Follow this loop (ADR 2026-12-02 "Fast Build and Test Loop and Crate Granularity", GitHub #670; tooling and profiles: ADR 2026-12-02 "Release Profile: Thin LTO and Parallel Codegen", GitHub #669):
- **While iterating, build and test only the crates you touch**: `cargo check --locked -p <package>` to type-check, then `cargo nextest run --locked -p <package> --all-features` (or `cargo test --locked -p <package> --all-features` without cargo-nextest; add `--test <name>` or a test-name filter to narrow further). Add the direct consumers of a changed public item (`grep -rn "<Item>" crates/ tests/`). Switching between `-p <package>` and `--workspace` builds can rebuild shared dependencies, because cargo unifies features per build.
- **Run the full gate once, before the commit**: `cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`, `cargo test --locked --workspace --all-targets --all-features`, `cargo deny --locked check`. These are the CI quality jobs; CI also runs the i686 check, the single-threaded latency benchmarks and the Docker PAM matrix. `./save.sh` runs the four steps (it formats in place instead of `--check`, and skips `cargo deny` with a warning when cargo-deny is missing). `cargo test` stays the local reference gate; CI runs the test phase with `cargo nextest run` and the doctests with `cargo test --doc`, because nextest does not run doctests (ADR 2026-12-12 "CI Wall Time" item (4)).
- **Run one heavy build at a time on a machine**: never a `--release` build next to a workspace test build, or two worktrees building at once. They compete for RAM, swap, and every build gets slower.
- **Never wrap a build in a short `timeout`**: a killed build loses all its work. Run long builds in the background and wait for them.
- `cargo check` before `cargo build` when only type errors matter. For a local optimized build use `cargo build --profile release-fast` (inherits every security flag of `[profile.release]`, never packaged); `--release` only for install, packaging, the Docker PAM matrix, or a change to the release path.
- A worktree may reuse the main checkout's build cache with `CARGO_TARGET_DIR=<checkout>/target` when it builds the same toolchain and flags, for check and test builds only: a `--release` build there overwrites `<checkout>/target/release`, which `scripts/install.sh` installs from by default.
- **Developer-only accelerators are shell environment variables**, never in the repository and never in `~/.cargo/config.toml`: `RUSTC_WRAPPER=sccache` (compiler cache shared by every worktree), `CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=clang` with `RUSTFLAGS="-C link-arg=-fuse-ld=mold"` (fast linker), and cargo-nextest (parallel test runner). `scripts/setup.sh` removes every inherited `CARGO_*` and `RUST*` variable and pins `RUSTC_WRAPPER=` / `RUSTC_WORKSPACE_WRAPPER=` empty, so the build it installs never sees them; but it accepts the build user's own `~/.cargo/config.toml` (GitHub #621), so a linker or `rustflags` written there would link the installed binaries, `pam_soos.so` included. `scripts/install.sh --build` does not strip them: run as root with a known invoking user it builds in that user's login shell, otherwise in your own environment. Before a release build that `scripts/install.sh` will install, unset them and remove them from your login profile, or install through `scripts/setup.sh`. Builds with and without these variables do not share artifacts in the same target directory.

---

## Compilation Error Handling
If the user provides raw `cargo check` or compiler output, analyze silently and output the corrected code directly without verbose commentary.
