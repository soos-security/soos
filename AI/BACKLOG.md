# soos — Complete Development Backlog

Comprehensive issue backlog derived from `ARCHITECTURE.md` §11 implementation phases,
`VERIFICATION_MATRIX.md` acceptance criteria, and gap analysis of current codebase.

> **Generated**: 2026-09-13  
> **Status**: Approved  
> **Execution order**: Critical path #1 → #2 → #3, then parallel phases

---

## Current State Assessment

### ✅ Completed (Foundation)
| Component | Status | Details |
|-----------|--------|---------|
| **Workspace** | ✅ Complete | `resolver="2"`, `deny.toml`, `rust-toolchain.toml` |
| **`protocol` crate** | ✅ Complete | Types, codec v1, round-trip tests, bounded validation |
| **`pam` crate** | ✅ Skeleton | `PAM_IGNORE` stub, `catch_unwind`, C ABI exports |
| **Invariant tests** | ✅ Solid | `forbid(unsafe)`, no-unwrap, no-tokio, no-opencv, no-secrets |
| **CI/CD** | ✅ Complete | GitHub Actions: quality + security + PAM Docker |
| **Tooling** | ✅ Complete | `save.sh`, `run_tests.sh`, `candid_review.sh`, `pr_loop.sh` |
| **Documentation** | ✅ Complete | Architecture, ADR, Mock Strategy, Verification Matrix, 10 walkthroughs |

### 🔴 Remaining (9 crates, all core functionality)
`policy`, `daemon`, `camera-v4l`, `vision`, `inference-ort`, `biometric-store`, `evidence-store`, `enrollment-cli`, `admin-cli`

---

## Phase 1 — Hardened IPC (Foundation → Real Communication)

> **Goal**: Transform the PAM module from a skeleton into a functional IPC client, and create the daemon skeleton that accepts connections.

---

### Issue #1: `policy` Crate — Authorization Logic (Zero I/O)

> **Branch**: `feat/policy-crate`  
> **Architecture ref**: §3 Request State Matrix, §11 Phase 1  
> **VERIFICATION_MATRIX**: PO1, PO2, PO3, PO4

Pure business logic crate: takes structured inputs (score, PAD result, UID context, rate-limit state) and renders a `Verdict`. Zero filesystem, zero network, zero async.

#### Sub-issues:

- [x] **#1.1** — Scaffold `crates/policy/` with `Cargo.toml`, `#![forbid(unsafe_code)]`, workspace membership
  - Acceptance: `PO4` — `forbid(unsafe_code)` invariant test passes
  - Acceptance: `PO3` — zero I/O deps in `Cargo.toml` (no `std::fs`, `std::net`, `tokio`)

- [x] **#1.2** — Implement `AuthorizationDecision` engine
  - Input: `AuthContext { score: f32, pad_passed: bool, face_count: u8, uid: u32, session_valid: bool }`
  - Output: `(Verdict, ReasonClass)` from `protocol` types
  - Rules: `Allow` only if `score >= threshold AND pad_passed AND face_count == 1 AND session_valid`
  - Acceptance: `PO1` — parametric unit tests cover every branch

- [x] **#1.3** — Implement per-UID rate limiter
  - Sliding window or token-bucket, configurable `max_attempts` and `window_secs`
  - Must be `no_std`-compatible (no system clock — accepts monotonic timestamp as parameter)
  - Acceptance: `PO2` — burst test: 10 rapid requests from same UID, only first N pass

- [x] **#1.4** — Implement cosine threshold configuration
  - `ThresholdConfig { match_threshold: f32, pad_threshold: f32 }` with builder pattern
  - Sane defaults documented from MobileFaceNet literature

---

### Issue #2: `daemon` Crate — Socket Listener Skeleton

> **Branch**: `feat/daemon-skeleton`  
> **Architecture ref**: §4 IPC Architecture, §10 Daemon Hardening  
> **VERIFICATION_MATRIX**: D1, D2, D3, D4, D5

#### Sub-issues:

- [x] **#2.1** — Scaffold `crates/daemon/` with `Cargo.toml` (binary crate), add `tokio` workspace dep
  - `[[bin]] name = "soos-daemon"`
  - Dependencies: `tokio`, `soos-protocol`, `soos-policy`, `nix` (for `SO_PEERCRED`)

- [x] **#2.2** — Implement socket lifecycle manager
  - Validate `/run/soos/` ownership (root:soos, not world-writable, not symlink)
  - Unlink stale socket after `lstat` verification
  - Bind `/run/soos/daemon.sock` with mode `0660`
  - Acceptance: `D1` — socket created with correct permissions

- [x] **#2.3** — Implement `SO_PEERCRED` connection handler
  - On every `accept()`: extract `peer.uid`, `peer.pid` via `getsockopt(SO_PEERCRED)`
  - Cross-reference against target UID from request
  - Acceptance: `D2` — spoofed UID test rejects mismatched peer

- [x] **#2.4** — Implement connection dispatcher with bounded concurrency
  - `tokio::sync::Semaphore` capping concurrent connections (configurable, default 8)
  - Per-connection timeout enforcement
  - Read framed request → validate → dispatch to (stubbed) handler → write framed response

- [x] **#2.5** — Implement health check subsystem
  - Internal struct tracking `socket_ready: bool`, `camera_ready: bool`, `models_verified: bool`
  - Exposed via admin socket or structured logging
  - Acceptance: `D4` — health check reports component readiness

- [x] **#2.6** — Create systemd unit file `packaging/soos-daemon.service`
  - Full sandbox: `NoNewPrivileges`, `PrivateTmp`, `ProtectHome`, `ProtectSystem=strict`, `RestrictAddressFamilies=AF_UNIX`, etc.
  - `RuntimeDirectory=soos`, `RuntimeDirectoryMode=0750`
  - Acceptance: `D3` — systemd restrictions active

- [x] **#2.7** — Implement structured logging with sensitive-data filter
  - Log framework: `tracing` + `tracing-subscriber`
  - MUST never log: frames, embeddings, passwords, raw request payloads
  - Log: connection accepted (peer_uid, pid), verdict rendered, error class
  - Acceptance: `D5` — log audit finds zero sensitive information

---

### Issue #3: PAM Module — IPC Client Integration

> **Branch**: `feat/pam-ipc-client`  
> **Architecture ref**: §5 PAM Module, §4 Async Boundaries  
> **VERIFICATION_MATRIX**: PA1, PA2, PA7, PA8

#### Sub-issues:

- [x] **#3.1** — Implement synchronous IPC client in `crates/pam/src/ipc.rs`
  - `std::os::unix::net::UnixStream::connect()` with `set_read_timeout` / `set_write_timeout`
  - Total budget: 200–250ms (configurable via PAM module argument `timeout_ms=250`)
  - Generate `request_id` via `getrandom` crate (no openssl)
  - Send framed `Request`, receive framed `Response`
  - Close socket immediately after response

- [x] **#3.2** — Integrate IPC client into `pam_sm_authenticate`
  - Parse `timeout_ms` from `argv`
  - Connect → send AuthAttempt → receive verdict → map to `PAM_SUCCESS` or `PAM_IGNORE`
  - All errors (connect fail, timeout, malformed response) → `PAM_IGNORE`

- [x] **#3.3** — Implement `event=password-failed` mode
  - When `argv` contains `event=password-failed`: send `Event::PasswordFailed` to daemon (best-effort, fire-and-forget)
  - 20ms timeout, zero blocking of PAM stack
  - Used in 3rd position of PAM stack (after `pam_unix` failure)

- [x] **#3.4** — Dockerized pamtester validation
  - T1: `.so` loadable by Linux-PAM → `pamtester` reports module found
  - T2: `pam_sm_authenticate` returns `PAM_IGNORE` when daemon is offline → password prompt works
  - T3: Removing `.so` from PAM config → auth still works (non-interference)
  - Acceptance: `PA1`, `PA7`, `PA8`

---

### Issue #4: Protocol Fuzzing

> **Branch**: `test/protocol-fuzzing`  
> **Architecture ref**: VERIFICATION_MATRIX P5

#### Sub-issues:

- [x] **#4.1** — Add `cargo-fuzz` harness for `decode::<Request>`
  - Feed arbitrary bytes, assert zero panics over 10M iterations
  - Acceptance: `P5`

- [x] **#4.2** — Add `cargo-fuzz` harness for `decode::<Response>`
  - Same coverage target

- [x] **#4.3** — Add `proptest` round-trip property test
  - Generate arbitrary valid `Request` values → encode → decode → assert equality

---

## Phase 2 — Camera Pipeline

> **Goal**: Warm V4L2 MMAP streaming with mock support for CI.

---

### Issue #5: `camera-v4l` Crate — V4L2 Capture Manager

> **Branch**: `feat/camera-v4l`  
> **Architecture ref**: §6 Warm Camera Streaming  
> **VERIFICATION_MATRIX**: C1, C2, C3, C4, C5

#### Sub-issues:

- [x] **#5.1** — Scaffold `crates/camera-v4l/` with `Cargo.toml`
  - Dependencies: `v4l = "0.14"`, `arc-swap`
  - Feature flag: `mock-camera = []`

- [x] **#5.2** — Define `CameraManager` trait
  - `fn latest_frame(&self) -> Option<Arc<Frame>>`
  - `fn is_ready(&self) -> bool`
  - `Frame` struct: `data: Vec<u8>`, `width: u32`, `height: u32`, `timestamp_mono_ns: u64`, `format: PixelFormat`

- [x] **#5.3** — Implement `V4lCameraManager` (production)
  - Open device by `/dev/v4l/by-id/...` path (configurable)
  - MMAP streaming with buffer rotation
  - Dedicated blocking thread, `ArcSwap<Frame>` for lock-free reads
  - Discard first 15–30 frames for auto-exposure stabilization
  - Acceptance: `C4`, `C5`

- [x] **#5.4** — Implement `MockCameraManager` (behind `mock-camera` feature)
  - Generate static 640×480 test frames with monotonic timestamps
  - Simulate device errors: `ENODEV`, `EIO`, `EBUSY`
  - Simulate frame starvation (no new frame for N ms)
  - Acceptance: `C1`

- [x] **#5.5** — Implement error recovery with bounded backoff
  - Handle `ENODEV` / `EIO` / `EBUSY` without panic
  - Exponential backoff: 100ms → 200ms → 400ms → cap at 5s
  - Report `Unavailable` to IPC during recovery
  - Acceptance: `C3`

- [x] **#5.6** — Implement idle power management
  - Drop to 5 FPS after 60s of inactivity
  - Resume full FPS on next auth request
  - Acceptance: `C2` (frame available in < 5ms via `ArcSwap`)

---

## Phase 3 — Vision Engine

> **Goal**: Full face detection → alignment → embedding → matching pipeline.

---

### Issue #6: `inference-ort` Crate — ONNX Runtime Wrapper

> **Branch**: `feat/inference-ort`  
> **Architecture ref**: §7 Vision Pipeline

#### Sub-issues:

- [x] **#6.1** — Scaffold `crates/inference-ort/` with `Cargo.toml`
  - Dependencies: `ort = "2.0"` (CPU execution provider only)
  - NO OpenCV dependency (invariant test)

- [x] **#6.2** — Implement `ModelRegistry` with manifest verification
  - Parse `models/manifest.toml`: model ID, license, source URL, SHA-256 checksum
  - Verify checksums at daemon startup before loading any session
  - Acceptance: Global invariant — ONNX model attested by manifest + SHA-256

- [x] **#6.3** — Implement `FaceDetector` (UltraFace Slim 320)
  - Input: raw pixel buffer (RGB, 320×240 or 640×480)
  - Output: `Vec<BoundingBox>` with confidence scores
  - Deterministic Rust NMS (Non-Maximum Suppression)

- [x] **#6.4** — Implement `LandmarkDetector` (5-point landmarks)
  - Input: face crop from bounding box
  - Output: 5 landmark points (eye centers, nose tip, mouth corners)

- [x] **#6.5** — Implement `EmbeddingExtractor` (MobileFaceNet)
  - Input: aligned 112×112 face crop
  - Output: L2-normalized 128D or 512D embedding vector
  - Acceptance: `V2` — norm ≈ 1.0 for all outputs

- [x] **#6.6** — Create `models/manifest.toml` with checksums
  - UltraFace Slim 320 ONNX
  - 5-point landmark ONNX
  - MobileFaceNet ArcFace ONNX
  - Document license, source URL, expected input/output shapes

---

### Issue #7: `vision` Crate — Preprocessing & Matching

> **Branch**: `feat/vision-crate`  
> **Architecture ref**: §7 Models & Verification Pipeline  
> **VERIFICATION_MATRIX**: V1, V2, V3, V4, V5, V6

#### Sub-issues:

- [x] **#7.1** — Scaffold `crates/vision/` with `Cargo.toml`, `#![forbid(unsafe_code)]`
  - Dependencies: `soos-inference-ort`, `soos-protocol`
  - Acceptance: `V6` — `forbid(unsafe_code)` enforced

- [x] **#7.2** — Implement color conversion (YUYV/MJPEG → RGB)
  - Pure Rust, no OpenCV
  - Support common V4L2 output formats

- [x] **#7.3** — Implement affine alignment from 5-point landmarks
  - Standard alignment transform → 112×112 crop
  - Golden test fixtures: known input image → expected aligned output
  - Acceptance: `V1` — golden tests match training pipeline

- [x] **#7.4** — Implement cosine similarity matcher
  - `fn cosine_similarity(a: &[f32], b: &[f32]) -> f32`
  - Known-vector distance tests with precomputed expected values
  - Acceptance: `V3` — correctness verified

- [x] **#7.5** — Implement `VisionPipeline` orchestrator
  - detect → count faces → align → extract embedding → match
  - Reject if 0 or > 1 face detected
  - Acceptance: `V4` — rejection tests for 0 and multi-face

- [x] **#7.6** — Benchmark: full pipeline < 150ms p95
  - On reference hardware (document specs)
  - Acceptance: `V5` — latency budget met

- [x] **#7.7** — Create test fixtures in `tests/fixtures/`
  - Sample facial images (known subjects, unknown subjects)
  - Pre-computed embeddings for regression testing
  - Multi-face and no-face images for rejection tests

---

## Phase 4 — Storage & Evidence

> **Goal**: Encrypted persistence for biometric templates and intrusion evidence.

---

### Issue #8: `biometric-store` Crate — Encrypted Embeddings

> **Branch**: `feat/biometric-store`  
> **Architecture ref**: §9 Privacy & Persistence  
> **VERIFICATION_MATRIX**: B1, B2, B3, B4

#### Sub-issues:

- [x] **#8.1** — Scaffold `crates/biometric-store/` with `Cargo.toml`
  - Dependencies: `aes-gcm`, `serde`, `cbor`, `zeroize`

- [x] **#8.2** — Implement AES-GCM encryption/decryption for embeddings
  - Key derivation from daemon master key (or hardware-backed key)
  - Unique nonce per template write
  - Acceptance: `B1` — encrypted at rest

- [x] **#8.3** — Implement file storage at `/var/lib/soos/biometrics/<uid>.cbor.enc`
  - Mode `0600`, owner `root:root`
  - Atomic writes (write to `.tmp` → `rename`)
  - Acceptance: `B2` — permissions correct

- [x] **#8.4** — Implement metadata storage with each template
  - `model_id`, `model_version`, `enrollment_timestamp`, `embedding_dim`
  - Acceptance: `B3` — model version tracked for migration

- [x] **#8.5** — Implement CRUD operations
  - Enroll (create/replace), verify (read + compare), delete, list enrolled UIDs
  - Acceptance: `B4` — full CRUD tested

- [x] **#8.6** — Implement zeroization on drop
  - All decrypted embedding vectors use `Zeroizing<Vec<f32>>`
  - Raw frames deleted immediately after extraction

---

### Issue #9: `evidence-store` Crate — Anti-Intrusion Snapshots

> **Branch**: `feat/evidence-store`  
> **Architecture ref**: §9 Evidence Snapshots  
> **VERIFICATION_MATRIX**: E1, E2, E3, E4, E5

#### Sub-issues:

- [x] **#9.1** — Scaffold `crates/evidence-store/` with `Cargo.toml`

- [x] **#9.2** — Implement opt-in configuration
  - Disabled by default in daemon config
  - Acceptance: `E1` — disabled by default

- [x] **#9.3** — Implement encrypted evidence storage
  - Path: `/var/lib/soos/evidence/YYYY-MM-DD/<uuid>.webp.enc`
  - Mode `0600`, owner `root:root`
  - Acceptance: `E4` — correct permissions

- [x] **#9.4** — Implement 7-day retention rotation
  - Cron-like cleanup: delete evidence directories older than 7 days
  - Acceptance: `E2` — automatic rotation

- [x] **#9.5** — Implement per-UID daily cap
  - Configurable max snapshots per UID per day (default: 10)
  - Acceptance: `E3` — daily cap enforced

- [x] **#9.6** — Ensure zero network transmission
  - No network dependency in `Cargo.toml`
  - Invariant test: crate has no `std::net`, no `tokio::net`, no `reqwest`
  - Acceptance: `E5` — dependency audit passes

---

## Phase 5 — Enrollment & Admin CLI

> **Goal**: User-facing tools for enrollment and system diagnostics.

---

### Issue #10: `enrollment-cli` — Root Enrollment Tool

> **Branch**: `feat/enrollment-cli`  
> **Architecture ref**: §8 Monorepo Structure

#### Sub-issues:

- [x] **#10.1** — Scaffold `crates/enrollment-cli/` with `Cargo.toml` (binary)
  - Dependencies: `clap`, `soos-protocol`, `soos-biometric-store`, `soos-inference-ort`, `soos-camera-v4l`

- [x] **#10.2** — Implement `enroll` command
  - Must be run as root
  - Capture N frames → select best quality → extract embedding → encrypt → store
  - Interactive confirmation with enrollment summary

- [x] **#10.3** — Implement `delete` command
  - Delete enrollment for specified UID
  - Secure erasure of stored template

- [x] **#10.4** — Implement `verify` command (diagnostic)
  - One-shot capture → detect → match against stored template
  - Report: score, face count, PAD result, latency breakdown

- [x] **#10.5** — Implement `list` command
  - List all enrolled UIDs with enrollment metadata (date, model version)

---

### Issue #11: `admin-cli` — Non-Biometric Diagnostics

> **Branch**: `feat/admin-cli`  
> **Architecture ref**: §8 Monorepo Structure

#### Sub-issues:

- [x] **#11.1** — Scaffold `crates/admin-cli/` with `Cargo.toml` (binary)

- [x] **#11.2** — Implement `status` command
  - Query daemon health check: socket_ready, camera_ready, models_verified
  - Report daemon PID, uptime, systemd unit state

- [x] **#11.3** — Implement `test-pam` command
  - Simulate a PAM authentication cycle without affecting the real PAM stack
  - Report: connection latency, daemon response time, verdict

- [x] **#11.4** — Implement `logs` command
  - Filtered view of daemon journal logs (via `journalctl`)
  - Redact any sensitive fields

---

## Phase 6 — Daemon Integration (Wiring Everything Together)

> **Goal**: Connect all crates into the running daemon binary.

---

### Issue #12: Daemon Full Pipeline Integration

> **Branch**: `feat/daemon-pipeline`  
> **Architecture ref**: §3 System Architecture, §7 Latency Budget

#### Sub-issues:

- [x] **#12.1** — Integrate `CameraManager` into daemon startup
  - Initialize camera (or mock) on dedicated thread
  - Report readiness to health check subsystem

- [x] **#12.2** — Integrate `VisionPipeline` as request handler
  - On auth request: grab latest frame → run full pipeline → render verdict
  - Enforce 150ms decision budget with deadline propagation

- [x] **#12.3** — Integrate `BiometricStore` for template loading
  - Load enrolled templates for target UID on auth request
  - Handle missing enrollment gracefully (→ `Unavailable`)

- [x] **#12.4** — Integrate `EvidenceStore` for intrusion capture
  - On `PasswordFailed` event: if opt-in enabled, capture and encrypt current frame
  - Enforce daily cap and retention policy

- [x] **#12.5** — Integrate `Policy` engine for verdict rendering
  - Wire pipeline outputs (score, PAD, face_count) into `AuthorizationDecision`
  - Apply rate limiting per UID

- [x] **#12.6** — End-to-end integration test
  - Mock camera + real codec + real policy → verify full request/response cycle
  - Test all 4 verdict paths: Allow, Deny, Unavailable, ProtocolError

---

## Phase 7 — PAM Validation & Distribution

> **Goal**: Validate PAM integration across distributions and failure scenarios.

---

### Issue #13: Full PAM Docker Test Matrix

> **Branch**: `test/pam-full-matrix`  
> **Architecture ref**: §5 Distribution Adaptation, §11 Phase 5  
> **VERIFICATION_MATRIX**: PA2

#### Sub-issues:

- [x] **#13.1** — Dockerized test: `pam_soos.so` loaded + daemon running → facial auth succeeds (mock camera)
- [x] **#13.2** — Dockerized test: daemon timeout > 250ms → `PAM_IGNORE` → password fallback
- [x] **#13.3** — Dockerized test: daemon crashes mid-request → `PAM_IGNORE`
- [x] **#13.4** — Dockerized test: Debian/Ubuntu PAM stack integration
- [x] **#13.5** — Dockerized test: RHEL/Fedora PAM stack integration
- [x] **#13.6** — Dockerized test: Arch Linux PAM stack integration

---

### Issue #14: PAM Module `pam-bindings` Migration

> **Branch**: `feat/pam-bindings-migration`  
> **Architecture ref**: §5 Crate and ABI

#### Sub-issues:

- [x] **#14.1** — Migrate from raw C ABI exports to `pam-bindings` 0.3.0
  - Implement `PamHooks` trait
  - Maintain `catch_unwind` wrapping

- [x] **#14.2** — Implement syslog logging on caught panics
  - Log panic location and backtrace summary to syslog
  - NEVER log request content or user data

---

## Phase 8 — PAD & Production Hardening

> **Goal**: Presentation Attack Detection and production-grade security.

---

### Issue #15: Presentation Attack Detection (PAD)

> **Branch**: `feat/pad-liveness`  
> **Architecture ref**: §7 step 3

#### Sub-issues:

- [x] **#15.1** — Research and select PAD model (ONNX anti-spoofing)
  - Evaluate: printed photo, smartphone screen, recorded video detection
  - Add to `models/manifest.toml` with checksum

- [x] **#15.2** — Integrate PAD into vision pipeline
  - Insert between alignment and embedding extraction
  - PAD failure → `Deny` with `ReasonClass::PadFailed`

- [x] **#15.3** — PAD test fixtures
  - Real face images vs. screen photos vs. printed photos
  - Benchmark false-accept and false-reject rates

---

### Issue #16: Production Hardening

> **Branch**: `chore/production-hardening`

#### Sub-issues:

- [x] **#16.1** — Memory zeroization audit
  - Verify all decrypted embeddings use `Zeroizing<T>`
  - Verify raw frames are dropped after pipeline completion
  - Verify key material is zeroized on daemon shutdown

- [x] **#16.2** — Swap protection
  - Document `mlock` strategy for sensitive pages
  - Implement for embedding and key buffers

- [x] **#16.3** — Systemd hardening validation
  - Test all sandbox directives in `soos-daemon.service`
  - Verify `MemoryDenyWriteExecute`, `RestrictSUIDSGID`, `SystemCallArchitectures=native`

- [x] **#16.4** — `cargo-deny` audit enforcement
  - Verify license compliance for all transitive deps
  - Ban known-vulnerable advisories
  - Block duplicate dependency versions

---

## Issue Dependency Graph

```mermaid
graph TD
    I1["#1 policy"] --> I2["#2 daemon"]
    I1 --> I3["#3 PAM IPC"]
    I2 --> I3
    I4["#4 protocol fuzz"] -.-> I2
    I5["#5 camera-v4l"] --> I12["#12 daemon pipeline"]
    I6["#6 inference-ort"] --> I7["#7 vision"]
    I7 --> I12
    I8["#8 biometric-store"] --> I12
    I9["#9 evidence-store"] --> I12
    I1 --> I12
    I2 --> I12
    I12 --> I13["#13 PAM test matrix"]
    I3 --> I13
    I12 --> I10["#10 enrollment-cli"]
    I12 --> I11["#11 admin-cli"]
    I13 --> I14["#14 pam-bindings"]
    I12 --> I15["#15 PAD"]
    I15 --> I16["#16 hardening"]

    style I1 fill:#4CAF50,color:#fff
    style I2 fill:#4CAF50,color:#fff
    style I3 fill:#4CAF50,color:#fff
    style I4 fill:#8BC34A,color:#000
    style I5 fill:#FF9800,color:#fff
    style I6 fill:#FF9800,color:#fff
    style I7 fill:#FF9800,color:#fff
    style I8 fill:#FF5722,color:#fff
    style I9 fill:#FF5722,color:#fff
    style I10 fill:#9C27B0,color:#fff
    style I11 fill:#9C27B0,color:#fff
    style I12 fill:#F44336,color:#fff
    style I13 fill:#2196F3,color:#fff
    style I14 fill:#2196F3,color:#fff
    style I15 fill:#795548,color:#fff
    style I16 fill:#795548,color:#fff
```

**Legend**: 🟢 Phase 1 (IPC) → 🟠 Phase 2-3 (Camera+Vision) → 🔴 Phase 4 (Storage) → 🟣 Phase 5 (CLI) → 🔵 Phase 6-7 (Integration) → 🟤 Phase 8 (Production)

---

## Recommended Execution Order

> Each issue follows the mandatory 4-phase TDD cycle: **Architect → Tester → Auditor → Developer**.
> Each issue = 1 topic branch → 1 PR → squash-merge via `save.sh --auto-merge`.

| Priority | Issue | Est. Complexity | Prerequisite |
|----------|-------|----------------|--------------|
| 🔥 P0 | #1 `policy` crate | Medium | None |
| 🔥 P0 | #4 Protocol fuzzing | Low | None |
| 🔥 P1 | #2 `daemon` skeleton | High | #1 |
| 🔥 P1 | #3 PAM IPC client | High | #1, #2 |
| 🔶 P2 | #5 `camera-v4l` | High | None (parallel) |
| 🔶 P2 | #6 `inference-ort` | High | None (parallel) |
| 🔶 P2 | #7 `vision` pipeline | High | #6 |
| 🔷 P3 | #8 `biometric-store` | Medium | None (parallel) |
| 🔷 P3 | #9 `evidence-store` | Medium | None (parallel) |
| 🔷 P3 | #10 `enrollment-cli` | Medium | #5, #6, #7, #8 |
| 🔷 P3 | #11 `admin-cli` | Low | #2 |
| ⚫ P4 | #12 Daemon integration | Very High | #1-9 |
| ⚫ P4 | #13 PAM test matrix | High | #3, #12 |
| ⚫ P5 | #14 `pam-bindings` migration | Medium | #13 |
| ⚫ P5 | #15 PAD liveness | High | #6, #7 |
| ⚫ P5 | #16 Production hardening | Medium | All above |
| 🟢 P1 | #51 Visual Debugging GUI (formerly a second #22) | Low | #5, #6, #7 |


# Phase 9+ Master Implementation Backlog


---

## Phase 9 — Production Pipeline Wiring & Fail-Closed Enforcement

> **Goal**: Transform the daemon from a skeleton that unconditionally grants `Allow` into a production-grade system that initializes all pipeline components at startup and fails closed when any component is missing.

---

### Issue #17 — fix(daemon): Fail-closed dispatcher and production pipeline initialization

> **Branch**: `fix/daemon-fail-closed`  
> **Architecture ref**: §3 System Architecture, §7 Latency Budget, §10 Daemon Hardening  
> **VERIFICATION_MATRIX**: D1–D11 (new: D12, D13)

#### Problem Statement

The daemon's `ConnectionDispatcher::new()` initializes with `pipeline: None`, and the fallback path (L497–506) unconditionally returns `Verdict::Allow` when the socket is ready. This constitutes a complete authentication bypass. The `main.rs` entry point never initializes camera, models, biometric store, evidence store, or vision pipeline. The daemon binary is non-functional on physical hardware.

#### Sub-issues

- [x] **#17.1** — Remove the fail-open skeleton fallback from `dispatcher.rs`
  - Replace L497–506 with `(Verdict::Unavailable, ReasonClass::InternalError)` when `pipeline` is `None`
  - Acceptance: No code path in dispatcher returns `Allow` without a fully initialized pipeline
  - TDD: `test_dispatcher_no_pipeline_returns_unavailable_not_allow`

- [x] **#17.2** — Implement full pipeline initialization in `main.rs`
  - Parse `PipelineConfig` from configuration
  - Initialize `V4lCameraManager::spawn()` (or `MockCameraManager` if `--mock-camera` flag)
  - Load and verify `ModelRegistry` with `verify_integrity()`
  - Create ORT sessions for all 4 models
  - Construct `VisionPipeline` with detectors, extractors, PAD
  - Open `BiometricStore` with master key
  - Initialize `EvidenceStore`
  - Create `AuthorizationEngine`
  - Wire into `PipelineComponents`
  - Call `ConnectionDispatcher::with_pipeline()`
  - Set `health.set_camera_ready(true)` and `health.set_models_verified(true)` after successful init
  - Acceptance: Daemon starts and reports `is_healthy: true` with all components initialized
  - TDD: `test_daemon_startup_initializes_all_pipeline_components`

- [x] **#17.3** — Implement daemon configuration file parser (TOML)
  - Support config path via `--config /etc/soos/daemon.toml`
  - Fields: socket path, camera device, models directory, biometrics directory, key path, evidence config, thresholds, rate limits, log level, mock-camera flag
  - Fall back to `DaemonConfig::default()` when no config file specified
  - Acceptance: All runtime parameters configurable without recompilation
  - TDD: `test_config_file_parsing_complete`, `test_config_defaults_when_file_absent`

- [x] **#17.4** — Add `--mock-camera` CLI flag for development/testing
  - When set, use `MockCameraManager` instead of `V4lCameraManager`
  - Acceptance: CI integration tests can run without hardware
  - TDD: `test_mock_camera_flag_uses_mock_manager`

#### Security & Panic Safety Guardrails
- Zero `unwrap()` or `expect()` in any new code
- All pipeline initialization errors must fail closed (daemon exits with error, never starts accepting connections without a valid pipeline)
- `health.set_socket_ready(true)` must only be set AFTER pipeline is fully initialized

---

### Issue #18 — feat(daemon): ONNX model download, verification, and deployment script

> **Branch**: `feat/model-deployment`  
> **Architecture ref**: §7 Models & Verification Pipeline

#### Problem Statement

Zero `.onnx` files exist in the repository. The manifest specifies SHA-256 checksums and source URLs, but no tooling exists to download, verify, or deploy models to `/var/lib/soos/models/`.

#### Sub-issues

- [x] **#18.1** — Create `scripts/download_models.sh`
  - Download each model from its `source_url` in `manifest.toml`
  - Verify SHA-256 checksum against manifest
  - Install to `/var/lib/soos/models/` with mode `0644 root:root`
  - Copy `manifest.toml` to `/var/lib/soos/models/manifest.toml`
  - Fail loudly if checksum mismatch
  - Acceptance: All 4 ONNX files downloaded and verified
  - TDD: `test_download_script_verifies_checksums`

- [x] **#18.2** — Document model acquisition in `models/README.md`
  - List each model with license, source, and acquisition instructions
  - Include legal notice for redistribution restrictions
  - Acceptance: README is complete and accurate

- [x] **#18.3** — Add model verification to daemon startup (fail-fast)
  - `ModelRegistry::verify_integrity()` at startup
  - Missing or tampered models → daemon refuses to start with clear error
  - Acceptance: `test_daemon_refuses_start_with_missing_models`

- [x] **#18.4** — CI integration: model download in Docker test environment
  - Dockerfile step to download models (or use mock stubs for CI)
  - Acceptance: CI pipeline can run full integration tests

---

### Issue #19 — fix(enrollment-cli): Correct model registry IDs and lazy initialization

> **Branch**: `fix/enrollment-cli-model-ids`  
> **Architecture ref**: §8 Monorepo Structure

#### Problem Statement

The enrollment CLI uses incorrect model registry IDs (`face_detector` instead of `ultraface_slim_320`, etc.) and eagerly initializes camera/models for read-only commands (`list`, `delete`).

#### Sub-issues

- [x] **#19.1** — Fix model ID strings to match `manifest.toml`
  - `face_detector` → `ultraface_slim_320`
  - `facial_landmarks` → `landmark_5point`
  - `face_embedding` → `mobilefacenet_arcface`
  - `minifasnet_pad` remains correct
  - Acceptance: `soos-enroll enroll --uid 1000` loads all 4 models successfully
  - TDD: `test_enrollment_cli_model_ids_match_manifest`

- [x] **#19.2** — Implement lazy initialization: defer camera/model loading to commands that need them
  - `list` and `delete` commands should only require `BiometricStore` (key + directory)
  - `enroll` and `verify` commands need full pipeline
  - Refactor `build_service()` into `build_store_only()` and `build_full_service()`
  - Acceptance: `soos-enroll list` works without camera or models installed
  - TDD: `test_list_command_works_without_camera_or_models`

- [x] **#19.3** — Use stable device path (`/dev/v4l/by-id/`) instead of `/dev/video0` default
  - Acceptance: Camera selection is deterministic across reboots
  - TDD: `test_camera_device_path_uses_stable_by_id`

---

## Phase 10 — Socket & IPC Hardening

> **Goal**: Eliminate TOCTOU races, enforce protocol validation, and harden async cancellation safety.

---

### Issue #20 — fix(daemon): TOCTOU-safe socket binding and permission hardening

> **Branch**: `fix/socket-toctou`  
> **Architecture ref**: §4 Socket Path and Permissions

#### Sub-issues

- [x] **#20.1** — Atomic socket binding: use `flock()` or `O_TMPFILE` + `linkat()` to eliminate TOCTOU race
  - Alternative: open parent directory, `fstatat()` → `unlinkat()` → `bind()` → `fchmod()` using directory fd to prevent symlink races
  - Acceptance: No exploitable TOCTOU window between stale socket check and bind
  - TDD: `test_socket_binding_resists_symlink_race`

- [x] **#20.2** — Set socket ownership to `root:soos` group after binding
  - Create `soos` group if needed
  - `chown(socket_path, 0, soos_gid)`
  - Acceptance: Socket has correct `root:soos` ownership
  - TDD: `test_socket_ownership_root_soos`

- [x] **#20.3** — Validate `Request.validate()` in dispatcher before processing
  - Call `req.validate()` after decoding, reject with `ProtocolError` on failure
  - Acceptance: Requests with invalid version or oversized service names are rejected
  - TDD: `test_dispatcher_rejects_invalid_protocol_version`, `test_dispatcher_rejects_oversized_service_name`

---

### Issue #21 — fix(daemon): Async cancellation safety on socket writes

> **Branch**: `fix/async-cancel-safety`  
> **Architecture ref**: §4 Async Boundaries

#### Sub-issues

- [x] **#21.1** — Ensure response write is atomic or cancellation-safe
  - Option A: Encode full response buffer before entering the timeout, then write with `tokio::io::AsyncWriteExt` after timeout check
  - Option B: Use separate write timeout rather than wrapping entire connection in timeout
  - Acceptance: Partial response writes never reach the PAM client
  - TDD: `test_timeout_during_write_does_not_corrupt_response`

- [x] **#21.2** — Add response completeness validation in PAM IPC client
  - After reading response, verify total received bytes match expected framed size
  - Acceptance: Truncated responses are detected and treated as errors
  - TDD: `test_pam_ipc_detects_truncated_response`

---

## Phase 11 — Hardware Adaptability & Camera Resilience

> **Goal**: Support diverse V4L2 hardware, format negotiation, hot-plug, and IR/dual-sensor cameras.

---

### Issue #22 — feat(camera-v4l): Automatic format negotiation and NV12 support

> **Branch**: `feat/camera-format-negotiation`  
> **Architecture ref**: §6 Warm Camera Streaming

#### Sub-issues

- [x] **#22.1** — Add `NV12` variant to `PixelFormat` enum
  - Implement NV12 → RGB24 conversion in `color.rs`
  - Acceptance: NV12 camera frames are correctly converted
  - TDD: `test_nv12_to_rgb_conversion`, `test_nv12_known_reference_image`

- [x] **#22.2** — Implement automatic format negotiation in `open_and_stream()`
  - Query `VIDIOC_ENUM_FMT` to discover supported formats
  - Prefer: RGB24 → YUYV → NV12 → MJPEG → Grey (in priority order)
  - Fall back gracefully if configured format is unsupported
  - Acceptance: Camera works with any supported format
  - TDD: `test_format_negotiation_prefers_rgb24`, `test_format_fallback_on_unsupported`

- [x] **#22.3** — Implement graceful camera hot-unplug handling
  - When `stream.next()` returns `ENODEV`, signal `is_ready = false`, enter backoff
  - When device reappears, reinitialize stream transparently
  - Acceptance: Camera disconnection doesn't crash daemon
  - TDD: `test_camera_hotunplug_recovery`

- [x] **#22.4** — Add IR camera filtering for dual-sensor devices
  - Query device capabilities to distinguish RGB vs IR sensors
  - Prefer RGB sensor; allow configuration override
  - Acceptance: Correct sensor selected on dual-camera laptops
  - TDD: `test_dual_sensor_prefers_rgb`

---

### Issue #23 — fix(camera-v4l): Graceful capture thread shutdown

> **Branch**: `fix/camera-thread-shutdown`  
> **Architecture ref**: §6 Camera Pipeline

#### Sub-issues

- [x] **#23.1** — Interrupt blocking `stream.next()` on shutdown
  - Set a flag and then close the underlying `v4l::Device` file descriptor from the main thread to unblock `DQBUF`
  - Or: use non-blocking mode with `poll()` + shutdown flag check
  - Acceptance: `Drop` completes within 500ms even if camera is idle
  - TDD: `test_camera_drop_completes_within_timeout`

- [x] **#23.2** — Add `is_ready.load(Ordering::Acquire)` (upgrade from `Relaxed`)
  - Use `Acquire`/`Release` ordering for `is_ready` flag to ensure frame data visibility
  - Acceptance: No stale reads of `is_ready` on weakly-ordered architectures
  - TDD: verified by code review and memory model analysis

---

## Phase 12 — Memory Safety, Zeroization & Secrets Hygiene

> **Goal**: Ensure all sensitive data (frames, embeddings, keys) is deterministically zeroed on all paths.

---

### Issue #24 — fix(vision): Complete zeroization of intermediate frame buffers

> **Branch**: `fix/vision-zeroize-frames`  
> **Architecture ref**: §10 Memory Hygiene

#### Sub-issues

- [x] **#24.1** — Zeroize RGB buffer from `convert_to_rgb()` after pipeline completion
  - Wrap in `Zeroizing<Vec<u8>>` or explicitly zeroize before drop
  - Acceptance: No raw face image data remains in freed heap
  - TDD: `test_rgb_buffer_zeroized_after_pipeline`

- [x] **#24.2** — Implement `Zeroize` for `VerificationOutcome`
  - Delegate to inner `PipelineOutput::zeroize()`
  - Acceptance: Cloned outcomes are zeroized on drop
  - TDD: `test_verification_outcome_zeroize_on_drop`

- [x] **#24.3** — Zeroize ONNX input tensor buffers after inference
  - `input_data` in `OrtFaceDetector::detect()` and `OrtEmbeddingExtractor::extract_embedding()` contain normalized face pixels
  - Zeroize after `session.run()` returns
  - Acceptance: No face data persists in inference input buffers
  - TDD: `test_inference_input_buffers_zeroized`

---

### Issue #25 — fix(biometric-store): Atomic key creation and secure deletion

> **Branch**: `fix/biometric-store-security`  
> **Architecture ref**: §9 Privacy & Persistence

#### Sub-issues

- [x] **#25.1** — Fix master key file creation to set permissions before writing
  - Use `open()` with `O_CREAT | O_EXCL` and explicit mode `0600` rather than `File::create()` + `set_permissions()`
  - Acceptance: Key file is never world-readable, even momentarily
  - TDD: `test_master_key_created_with_0600_from_inception`

- [x] **#25.2** — Implement secure erasure in `BiometricStore::delete()`
  - Overwrite file contents with random bytes before unlinking (3-pass minimum)
  - Acceptance: Deleted template data is irrecoverable from disk sectors
  - TDD: `test_delete_securely_overwrites_before_unlink`

- [x] **#25.3** — Add symlink check in `BiometricStore::template_path()`
  - Before reading or writing, verify path is not a symlink
  - Acceptance: Symlink traversal in biometric store directory is blocked
  - TDD: `test_biometric_store_rejects_symlink_template_path`

---

## Phase 13 — System Packaging & Deployment

> **Goal**: Complete installation tooling, PAM configuration, group management, and distribution packaging.

---

### Issue #26 — feat(packaging): Installation script and system provisioning

> **Branch**: `feat/install-script`  
> **Architecture ref**: §5 Distribution Adaptation, §10 Daemon Hardening

#### Sub-issues

- [x] **#26.1** — Create `scripts/install.sh`
  - Create `soos` system group
  - Create `/var/lib/soos/{biometrics,models,evidence}` with `0700 root:root`
  - Install `soos-daemon` binary to `/usr/libexec/soos/`
  - Install `pam_soos.so` to appropriate PAM module directory (auto-detect: `/lib/security/`, `/lib64/security/`, etc.)
  - Install `soos-enroll` and `soos-admin` to `/usr/bin/`
  - Install systemd unit file
  - Generate master key if absent
  - Run model download and verification
  - Acceptance: Clean install on fresh Debian/Fedora/Arch system
  - TDD: `test_install_script_creates_required_directories`

- [x] **#26.2** — Create PAM configuration files per distribution
  - Debian: `pam-auth-update` profile
  - Fedora: `authselect` custom profile
  - Arch: Direct `/etc/pam.d/system-auth` snippet
  - All: Include soos before `pam_unix`, include password-failed event handler after `pam_unix`
  - Acceptance: PAM stack ordering matches ARCHITECTURE.md §5
  - TDD: `test_pam_config_ordering_matches_spec`

- [x] **#26.3** — Create `scripts/uninstall.sh` with safe rollback
  - Remove PAM configuration (restore backup)
  - Remove binaries and .so
  - Stop and disable systemd unit
  - Optionally preserve biometric data (`--keep-data`)
  - Acceptance: Clean removal without breaking authentication
  - TDD: `test_uninstall_restores_pam_config`

- [x] **#26.4** — Add user to `soos` group enrollment command
  - `soos-admin add-user <username>` → `usermod -aG soos <username>`
  - Acceptance: Added users can authenticate via facial verification
  - TDD: `test_add_user_to_soos_group`

---

### Issue #27 — feat(packaging): Distribution packages (deb, rpm, PKGBUILD)

> **Branch**: `feat/distro-packages`

#### Sub-issues

- [x] **#27.1** — Create Debian `.deb` package spec
  - `debian/control`, `debian/rules`, `debian/postinst`, `debian/prerm`
  - Post-install: create group, provision directories, download models
  - Acceptance: `dpkg -i soos_*.deb` installs complete system
  - TDD: Docker-based package install test

- [x] **#27.2** — Create RPM `.spec` file
  - Acceptance: `rpm -i soos-*.rpm` installs on Fedora/RHEL
  - TDD: Docker-based package install test

- [x] **#27.3** — Create Arch Linux PKGBUILD
  - Acceptance: `makepkg -si` installs on Arch
  - TDD: Docker-based package install test

---

## Phase 14 — Protocol & Policy Hardening

> **Goal**: Tighten protocol validation, rate limiting, and policy engine concurrency.

---

### Issue #28 — fix(daemon): Policy engine lock contention and monotonic clock fallback

> **Branch**: `fix/policy-concurrency`  
> **Architecture ref**: §7 Latency Budget

#### Sub-issues

- [x] **#28.1** — Replace `Arc<Mutex<AuthorizationEngine>>` with `RwLock` or sharded rate limiter
  - Rate limit reads (`check_allowed`) only need read access; rate limit updates need write access
  - Or: use per-UID atomic rate counters
  - Acceptance: 8 concurrent auth requests don't serialize on a single lock
  - TDD: `test_concurrent_auth_requests_no_lock_starvation`

- [x] **#28.2** — Improve `current_monotonic_nanos()` fallback behavior
  - Return `Err` instead of 0 when `clock_gettime` fails
  - Caller handles error by returning `Unavailable` instead of silently disabling deadline checks
  - Acceptance: Clock failure triggers fail-closed behavior
  - TDD: `test_monotonic_clock_failure_returns_unavailable`

- [x] **#28.3** — Add `logind` session validation
  - ARCHITECTURE.md §2.3 requires: "Target UID is an authorized local user and owns the active local graphical session"
  - Query `systemd-logind` (via D-Bus or `/run/systemd/sessions/`) to verify target UID has an active session
  - Acceptance: Auth requests for UIDs without active sessions are rejected
  - TDD: `test_auth_rejected_for_uid_without_active_session`

---

### Issue #29 — fix(pam): Robust UID resolution and buffer safety

> **Branch**: `fix/pam-uid-resolution`  
> **Architecture ref**: §5 PAM Module

#### Sub-issues

- [x] **#29.1** — Implement dynamic buffer growth for `getpwnam_r`
  - Start with 1024, retry with `sysconf(_SC_GETPW_R_SIZE_MAX)` or double on `ERANGE`
  - Cap at 64KB to prevent OOM
  - Acceptance: UID resolution works with LDAP/AD backends
  - TDD: `test_getpwnam_r_handles_erange_retry`

- [x] **#29.2** — Include `uid` in `Event` payload for `PasswordFailed`
  - Use the `_uid` parameter that is currently ignored
  - Acceptance: Evidence store associates snapshots with correct UID
  - TDD: `test_password_failed_event_includes_uid`

---

## Phase 15 — Evidence Store Hardening

> **Goal**: Symlink safety, atomic directory creation, and concurrent access safety.

---

### Issue #30 — fix(evidence-store): Symlink safety and atomic operations

> **Branch**: `fix/evidence-store-safety`  
> **Architecture ref**: §9 Evidence Snapshots

#### Sub-issues

- [x] **#30.1** — Add symlink check before creating date-based directories
  - Use `lstat()` before `mkdir()`, reject if symlink exists at path
  - Acceptance: Symlink traversal blocked in evidence directory
  - TDD: `test_evidence_store_rejects_symlink_date_directory`

- [x] **#30.2** — Add file locking for concurrent retention rotation
  - Use `flock()` on evidence root directory during rotation
  - Acceptance: Concurrent daemon restarts don't corrupt evidence store
  - TDD: `test_concurrent_rotation_does_not_corrupt`

- [x] **#30.3** — Validate UID parameter in `store_snapshot()`
  - Reject negative or excessively large UID values that could cause path traversal (e.g., `../../etc/passwd`)
  - Acceptance: Only valid POSIX UIDs accepted
  - TDD: `test_evidence_store_rejects_path_traversal_uid`

---

## Phase 16 — Live Physical Hardware Validation

> **Goal**: End-to-end validation on physical Linux systems with real cameras and real users.

---

### Issue #31 — test(integration): Physical hardware end-to-end validation suite

> **Branch**: `test/physical-hardware-validation`  
> **Architecture ref**: §11 Acceptance Criteria

#### Sub-issues

- [x] **#31.1** — Create `tests/physical/enrollment_test.sh`
  - Full enrollment lifecycle: enroll → verify → list → delete
  - On physical hardware with real USB webcam
  - Acceptance: Enrollment completes with real face capture and model inference

- [x] **#31.2** — Create `tests/physical/pam_integration_test.sh`
  - Install `pam_soos.so` in test PAM stack
  - Start `soos-daemon` with real camera
  - Run `pamtester` with enrolled user
  - Verify `PAM_SUCCESS` on genuine face, `PAM_IGNORE` on absent/wrong face
  - Test password fallback when daemon is stopped

- [x] **#31.3** — Create `tests/physical/multi_user_test.sh`
  - Enroll 2+ users, verify each user authenticates only as themselves
  - Test cross-user rejection (user A's face doesn't authenticate as user B)

- [x] **#31.4** — Create `tests/physical/screensaver_test.md` (manual test procedure)
  - Test with `swaylock`, `hyprlock`, `gdm`, `login` TTY, `sudo`
  - Document expected behavior for each display manager

- [x] **#31.5** — Create `tests/physical/adversarial_test.sh`
  - Test with printed photo, phone screen, video replay
  - Verify PAD model rejects all presentation attacks
  - Document false-accept rates

---

### Issue #32 — test(integration): Distribution-specific deployment validation

> **Branch**: `test/distro-validation`  
> **Architecture ref**: §5 Distribution Adaptation

#### Sub-issues

- [x] **#32.1** — VM-based Debian 12/Ubuntu 24.04 full deployment test
  - Install via `.deb` package or `install.sh`
  - Enroll user, verify facial auth, test password fallback
  - Document rollback procedure

- [x] **#32.2** — VM-based Fedora 40/RHEL 9 deployment test with `authselect`
  - Verify custom `authselect` profile preserves `pam_faillock`
  - Test `sudo` and `gdm` integration

- [x] **#32.3** — VM-based Arch Linux deployment test
  - Verify PKGBUILD installation
  - Test `swaylock` integration with Hyprland/Sway

---

## Phase 17 — Protocol, PAM, and CLI Security Hardening

> **Goal**: Remediate the new High and Medium security flaws discovered during the complete codebase audit, particularly concerning FFI panic safety, UID rate limiting, systemd configuration, and CLI privilege bypasses.

---

### Issue #33 — fix(policy): Fix f32::INFINITY score bypass and unbounded rate limiter

> **Branch**: `fix/policy-hardening`  
> **Architecture ref**: §6 Zero-Trust Invariants

#### Problem Statement

The decision engine accepts `f32::INFINITY` as a valid biometric match, bypassing authentication. Furthermore, the rate limiter uses a `BTreeMap` with unbounded capacity, leaving the daemon vulnerable to memory exhaustion DoS via spoofed UIDs.

#### Sub-issues

- [x] **#33.1** — Enforce finite score checks in `evaluate()` (`decision.rs`)
- [x] **#33.2** — Implement LRU/Capacity bounds on `RateLimiter` (`rate_limit.rs`)

### Issue #34 — fix(pam): FFI panic safety and IPC blocking timeout

> **Branch**: `fix/pam-ffi-timeout`  
> **Architecture ref**: §10 PAM Module Hardening

#### Problem Statement

The `pam_sm_authenticate` entry point parses arguments outside `catch_unwind`, risking host process termination on OOM. `UnixStream::connect` blocks indefinitely, violating the latency budget if the daemon is frozen. Memory buffers and nonces are not zeroized.

#### Sub-issues

- [x] **#34.1** — Expand `catch_unwind` to encompass `parse_argv`
- [x] **#34.2** — Implement non-blocking `connect()` with strict timeout in `ipc.rs`
- [x] **#34.3** — Add `zeroize` dependency and enforce cleanup for `Request` and IPC buffers

### Issue #35 — fix(cli): Remove root bypass and enforce path validation

> **Branch**: `fix/cli-security`  
> **Architecture ref**: §11 Installation & CLI

#### Problem Statement

`enrollment-cli` contains a hidden `--skip-root-check` flag bypassing security, omits root checks for `verify` and `list`, and passes unvalidated `PathBuf` arguments risking traversal.

#### Sub-issues

- [x] **#35.1** — Remove `--skip-root-check` and enforce `check_privileges` on all subcommands
- [x] **#35.2** — Validate `PathBuf` arguments against FHS paths or sanitize them
- [x] **#35.3** — Fix systemd `StateDirectory` and correct `Group=soos` ownership in `soos-daemon.service`

---

## Issue Dependency Graph (Phase 9–16)

```mermaid
graph TD
    I17["#17 fail-closed dispatcher"] --> I18["#18 model deployment"]
    I17 --> I19["#19 enrollment-cli fix"]
    I18 --> I19
    I17 --> I20["#20 socket TOCTOU"]
    I17 --> I21["#21 async cancel safety"]
    I18 --> I22["#22 format negotiation"]
    I22 --> I23["#23 thread shutdown"]
    I17 --> I24["#24 zeroize frames"]
    I17 --> I25["#25 biometric security"]
    I17 --> I26["#26 install script"]
    I18 --> I26
    I26 --> I27["#27 distro packages"]
    I17 --> I28["#28 policy concurrency"]
    I17 --> I29["#29 PAM UID resolution"]
    I17 --> I30["#30 evidence safety"]
    I26 --> I31["#31 physical HW tests"]
    I27 --> I32["#32 distro validation"]
    I19 --> I31
    I22 --> I31
    I24 --> I31
    I28 --> I31

    style I17 fill:#F44336,color:#fff
    style I18 fill:#F44336,color:#fff
    style I19 fill:#F44336,color:#fff
    style I20 fill:#FF9800,color:#fff
    style I21 fill:#FF9800,color:#fff
    style I22 fill:#2196F3,color:#fff
    style I23 fill:#2196F3,color:#fff
    style I24 fill:#9C27B0,color:#fff
    style I25 fill:#9C27B0,color:#fff
    style I26 fill:#4CAF50,color:#fff
    style I27 fill:#4CAF50,color:#fff
    style I28 fill:#FF5722,color:#fff
    style I29 fill:#FF5722,color:#fff
    style I30 fill:#FF5722,color:#fff
    style I31 fill:#795548,color:#fff
    style I32 fill:#795548,color:#fff
```

**Legend**: 🔴 Phase 9 (Critical Fix) → 🟠 Phase 10 (IPC Hardening) → 🔵 Phase 11 (Hardware) → 🟣 Phase 12 (Memory Safety) → 🟢 Phase 13 (Packaging) → 🟤 Phase 14–15 (Protocol/Evidence) → ⬛ Phase 16 (Physical Validation)

---

## Recommended Execution Order

> Each issue follows the mandatory 4-phase TDD cycle: **Architect → Tester → Auditor → Developer**.  
> Each issue = 1 topic branch → 1 PR → squash-merge via `save.sh --auto-merge`.

| Priority | Issue | Est. Complexity | Prerequisite |
|----------|-------|----------------|--------------|
| 🔥 P0 | **#17** fail-closed dispatcher + pipeline init | Very High | None (blocks everything) |
| 🔥 P0 | **#18** model download/deploy script | High | None (parallel with #17) |
| 🔥 P0 | **#19** enrollment-cli model ID fix + lazy init | Medium | #17, #18 |
| 🔥 P0 | **#33** policy infinity bypass + rate limiter | Medium | #17 |
| 🔶 P1 | **#20** socket TOCTOU hardening | Medium | #17 |
| 🔶 P1 | **#21** async cancellation safety | Medium | #17 |
| 🔶 P1 | **#28** policy concurrency + clock fallback | Medium | #17 |
| 🔶 P1 | **#34** PAM FFI safety + connect timeout | Medium | #17 |
| 🔷 P2 | **#22** format negotiation + NV12 | High | #18 |
| 🔷 P2 | **#23** camera thread shutdown | Medium | #22 |
| 🔷 P2 | **#24** zeroize frames | Medium | #17 |
| 🔷 P2 | **#25** biometric store security | Medium | #17 |
| 🔷 P2 | **#29** PAM UID resolution | Low | #17 |
| 🔷 P2 | **#30** evidence store safety | Medium | #17 |
| 🔷 P2 | **#35** CLI root check + systemd hardening | Medium | #19 |
| ⚫ P3 | **#26** installation script | High | #17, #18, #35 |
| ⚫ P3 | **#27** distribution packages | High | #26 |
| ⚫ P4 | **#31** physical hardware tests | Very High | #19, #22, #26 |
| ⚫ P4 | **#32** distribution validation | High | #27 |

---

## New Verification Matrix Entries

| # | Criterion | Test Method | Status |
|---|-----------|-------------|--------|
| D12 | Dispatcher returns `Unavailable` (not `Allow`) when pipeline is `None` | Unit test | ⬜ Pending |
| D13 | Daemon `main.rs` initializes all pipeline components at startup | Integration test | ⬜ Pending |
| D14 | ONNX models verified at startup; missing models prevent daemon start | Integration test | ⬜ Pending |
| D15 | Configuration file parsed from TOML; defaults used when absent | Unit test | ✅ Verified |
| D16 | Socket binding is TOCTOU-safe with symlink protection | Security test | ✅ Verified |
| D17 | Async timeout during response write does not corrupt IPC framing | Integration test | ⬜ Pending |
| C6 | Camera format auto-negotiated from device capabilities | Integration test | ⬜ Pending |
| C7 | NV12 pixel format conversion to RGB24 | Unit test | ⬜ Pending |
| C8 | Camera hot-unplug recovery without daemon crash | Integration test | ⬜ Pending |
| C9 | Capture thread shutdown completes within 500ms | Benchmark test | ✅ Verified |
| V7 | Intermediate RGB buffers zeroized after pipeline completion | Memory audit test | ⬜ Pending |
| B5 | Master key file created with `0600` from inception (no permission window) | Security test | ⬜ Pending |
| B6 | Template deletion performs secure erasure before unlink | Destruction test | ⬜ Pending |
| EN7 | Enrollment CLI model IDs match `manifest.toml` registry | Unit test | ⬜ Pending |
| EN8 | `list` and `delete` commands work without camera or models | Unit test | ⬜ Pending |
| PKG1 | Installation script provisions all required system resources | Integration test | ⬜ Pending |
| PKG2 | PAM configuration matches ARCHITECTURE.md §5 stack ordering | Configuration test | ⬜ Pending |
| PKG3 | Uninstall script safely restores original PAM configuration | Integration test | ⬜ Pending |
| PHY1 | End-to-end enrollment + verification on physical hardware | Physical test | ⬜ Pending |
| PHY2 | PAD rejects printed photos and screen replays on real hardware | Physical test | ⬜ Pending |
| POL1 | Decision engine explicitly rejects `f32::INFINITY` scores | Unit test | ✅ Verified |
| POL2 | RateLimiter evicts stale UIDs and maintains capacity bounds | Unit test | ✅ Verified |
| PAM1 | OOM during parsing correctly unwinds without host abort | FFI/Integration test | ✅ Verified |
| PAM2 | IPC connect enforces strict timeout even if socket backlog is full | Integration test | ✅ Verified |
| EN9 | CLI rejects operations by unprivileged users without bypasses | Security test | ⬜ Pending |

---

## Phase 18 — Next-Generation AI Model Migration

> **Goal**: Replace the obsolete 4-model pipeline (UltraFace + landmark_5point + MobileFaceNet 128D + MiniFASNet) with a modern 3-model pipeline (SCRFD 500M KPS + ArcFace w600k 512D + MiniFASNetV2). Full architectural reasoning documented in `AI/walkthroughs/53_nextgen_model_migration_architecture.md`.

---

### Issue #36: `[manifest]` Download and attest next-generation ONNX models

> **Branch**: `feat/nextgen-models-manifest`
> **Architecture ref**: §7 Models & Verification Pipeline, ADR [2026-09-20]
> **VERIFICATION_MATRIX**: NGM1, NGM2
> **Walkthrough**: `AI/walkthroughs/53_nextgen_model_migration_architecture.md` §2

#### Problem Statement

The current `models/manifest.toml` references 4 obsolete ONNX models. The new 3-model architecture requires downloading new models, computing SHA-256 checksums, and updating the manifest with accurate tensor shape specifications.

#### Sub-issues

- [x] **#36.1** — Download SCRFD 500M KPS from `https://huggingface.co/RuteNL/SCRFD-face-detection-ONNX/resolve/main/500m.onnx`, compute SHA-256 checksum, rename to `scrfd_500m_kps.onnx`
  - Acceptance: File exists, checksum matches manifest entry
  - Verify output tensor count == 9 and shapes match expected patterns

- [x] **#36.2** — Download ArcFace w600k MBF from `https://huggingface.co/garavv/arcface-onnx/resolve/main/arc.onnx`, compute SHA-256 checksum, rename to `arcface_w600k_mbf.onnx`
  - Acceptance: File exists, checksum matches, output shape is `[1, 512]`

- [x] **#36.3** — Download MiniFASNetV2 from `https://github.com/QingHeYang/Silent-Face-Anti-Spoofing-onnx/raw/main/models/anti_spoof_models/2.7_80x80_MiniFASNetV2.onnx`, compute SHA-256 checksum, rename to `minifasnet_v2_80x80.onnx`
  - Acceptance: File exists, checksum matches, output shape is `[1, 3]`

- [x] **#36.4** — Replace all 4 entries in `models/manifest.toml` with 3 new entries
  - Bump manifest version to `"2.0.0"`
  - Remove: `ultraface_slim_320`, `landmark_5point`, `mobilefacenet_arcface`, `minifasnet_pad`
  - Add: `scrfd_500m_kps`, `arcface_w600k_mbf`, `minifasnet_v2_pad`
  - Each entry must include: id, filename, sha256, license, source_url, description, input_shape, output_shapes
  - Acceptance: `ModelManifest::from_file()` parses successfully; `NGM1`

- [x] **#36.5** — Update `scripts/download_models.sh` with new URLs, filenames, and checksums
  - Acceptance: Script downloads and verifies all 3 models

- [x] **#36.6** — Update `models/README.md` with new model documentation
  - Document: purpose, license, source, input/output shapes, preprocessing rules

---

### Issue #37: `[inference-ort]` Implement SCRFD face detector with multi-stride output parsing

> **Branch**: `feat/scrfd-face-detector`
> **Architecture ref**: §7 Vision Pipeline, ADR [2026-09-20] SCRFD Detection Architecture
> **VERIFICATION_MATRIX**: NGM3, NGM4, NGM5
> **Walkthrough**: `AI/walkthroughs/53_nextgen_model_migration_architecture.md` §2.1
> **Depends on**: #36

#### Problem Statement

The current `OrtFaceDetector` is built around UltraFace's anchor-prior architecture (4,420 priors, 2-output tensor layout, 320×240 RGB input). SCRFD uses a fundamentally different multi-stride output architecture with 9 output tensors, BGR input, 640×640 resolution, and distance-to-border decoding.

#### Sub-issues

- [x] **#37.1** — Create `OrtScrfdDetector` struct replacing `OrtFaceDetector`
  - Fields: `session`, `conf_threshold`, `iou_threshold`, `input_size: (usize, usize)`, `strides: [usize; 3]`, `anchors_per_cell: usize`
  - Delete `generate_priors()` — SCRFD uses grid-based anchors
  - Acceptance: Struct compiles, implements `FaceDetector` trait

- [x] **#37.2** — Implement letterbox padding utility function
  - `fn letterbox_pad(rgb: &[u8], w: u32, h: u32, target: usize) -> (Zeroizing<Vec<f32>>, f32, f32, f32)`
  - Returns `(padded_tensor, scale, pad_x, pad_y)` for coordinate un-projection
  - Maintain aspect ratio, pad with value 0 (black)
  - Acceptance: Property test — project → unproject round-trip preserves coordinates ±1px
  - TDD: `test_letterbox_preserves_aspect_ratio`, `test_letterbox_unproject_roundtrip`

- [x] **#37.3** — Implement BGR channel ordering in `prepare_input()`
  - Input RGB buffer → write B to channel 0, G to channel 1, R to channel 2
  - Normalization: `(pixel - 127.5) / 128.0`
  - Output tensor shape: `[1, 3, 640, 640]`
  - Acceptance: BGR ordering verified via golden test
  - TDD: `test_prepare_input_bgr_channel_ordering`

- [x] **#37.4** — Implement multi-stride output tensor parsing (9 tensors)
  - Parse outputs by ordinal grouping: 3 tensors per stride (score, bbox, kps)
  - Validate `session.outputs.len() == 9` at construction time
  - For each stride s ∈ {8, 16, 32}: decode grid coordinates, apply distance-to-border for boxes, apply grid-offset for landmarks
  - Apply sigmoid to raw score logits
  - Acceptance: Known synthetic output → expected detections
  - TDD: `test_scrfd_decode_stride8_known_output`, `test_scrfd_decode_all_strides`

- [x] **#37.5** — Implement coordinate un-projection from letterbox space to original image space
  - `fn unproject(x: f32, y: f32, scale: f32, pad_x: f32, pad_y: f32) -> (f32, f32)`
  - Apply to both bounding box corners and landmark coordinates
  - Acceptance: Coordinates map correctly to original image dimensions
  - TDD: `test_unproject_coordinates_match_original_image`

- [x] **#37.6** — Add `FaceLandmarks` to `FaceDetection` struct
  - Change `FaceDetection` to include `pub landmarks: Option<FaceLandmarks>`
  - SCRFD detector always populates landmarks; other backends may return `None`
  - Acceptance: `FaceDetection` carries landmarks when produced by SCRFD
  - TDD: `test_face_detection_carries_landmarks`

- [x] **#37.7** — Add SCRFD startup validation
  - At `OrtScrfdDetector::new()`, verify session has exactly 9 outputs
  - Verify shape patterns: `[1, N, 1]`, `[1, N, 4]`, `[1, N, 10]` for each group of 3
  - Return `InferenceError` if validation fails
  - Acceptance: Malformed model file rejected at construction time
  - TDD: `test_scrfd_rejects_invalid_output_count`

---

### Issue #38: `[inference-ort]` Remove OrtLandmarkDetector (absorbed by SCRFD)

> **Branch**: `refactor/remove-ort-landmark-detector`
> **Architecture ref**: ADR [2026-09-20] Next-Generation AI Models
> **VERIFICATION_MATRIX**: NGM6
> **Depends on**: #37

#### Problem Statement

SCRFD outputs 5-point landmarks as part of detection, making the separate `OrtLandmarkDetector` and its ORT session redundant. The domain types (`FaceLandmarks`, `Point2f`, `LandmarkDetector` trait) must be preserved.

#### Sub-issues

- [x] **#38.1** — Remove `OrtLandmarkDetector` struct and its `impl LandmarkDetector` from `landmarks.rs`
  - Keep: `FaceLandmarks`, `Point2f`, `LandmarkDetector` trait, all methods on these types
  - Remove: `OrtLandmarkDetector` struct, `OrtLandmarkDetector::new()`, `OrtLandmarkDetector::prepare_input()`, `impl LandmarkDetector for OrtLandmarkDetector`
  - Acceptance: `landmarks.rs` contains only domain types and trait definition
  - TDD: Compilation succeeds, existing `FaceLandmarks` tests pass

- [x] **#38.2** — Remove `OrtLandmarkDetector` from `lib.rs` exports
  - Remove from `pub use landmarks::...` line
  - Acceptance: No public export of `OrtLandmarkDetector`

- [x] **#38.3** — Remove landmark session loading from `ModelRegistry` usage sites
  - `crates/daemon/src/pipeline.rs` — remove `landmark_5point` session loading
  - `crates/enrollment-cli/src/service.rs` — remove landmark session loading
  - Acceptance: Only 3 ORT sessions loaded at startup (not 4)

---

### Issue #39: `[inference-ort]` Update embedding extractor for 512D w600k model

> **Branch**: `feat/embedding-512d-w600k`
> **Architecture ref**: ADR [2026-09-20] Embedding Dimensionality
> **VERIFICATION_MATRIX**: NGM7
> **Depends on**: #36

#### Problem Statement

The current `OrtEmbeddingExtractor` uses normalization `(pixel - 127.5) / 128.0` which does not match the w600k model's expected `(pixel - 127.5) / 127.5`. The output dimension changes from 128 to 512 but the extraction code is already dimension-agnostic.

#### Sub-issues

- [x] **#39.1** — Fix normalization denominator in `OrtEmbeddingExtractor::prepare_input()`
  - Change `/ 128.0` to `/ 127.5` on lines 185-187 of `embedding.rs`
  - Acceptance: Normalization produces exact [-1.0, +1.0] range for pixel values 0 and 255
  - TDD: `test_embedding_normalization_symmetric_range`

- [x] **#39.2** — Update `MockEmbeddingExtractor` default dimension from 128 to 512
  - Change `MockEmbeddingExtractor::new(dim)` call sites and documentation
  - Acceptance: Mock produces 512D vectors by default
  - TDD: `test_mock_embedding_default_512d`

- [x] **#39.3** — Update docstrings and module documentation
  - Update `embedding.rs` module doc to reference 512D and w600k
  - Update `lib.rs` crate doc to reference ArcFace w600k instead of MobileFaceNet
  - Acceptance: All doc references mention 512D and w600k model

---

### Issue #40: `[inference-ort]` Rewrite PAD detector for MiniFASNetV2

> **Branch**: `feat/pad-minifasnet-v2`
> **Architecture ref**: ADR [2026-09-20] PAD Crop Strategy, MiniFASNetV2 Class Ordering
> **VERIFICATION_MATRIX**: NGM8, NGM9, NGM10
> **Walkthrough**: `AI/walkthroughs/53_nextgen_model_migration_architecture.md` §2.3
> **Depends on**: #36

#### Problem Statement

MiniFASNetV2 has three critical differences from the current MiniFASNet: input size (80×80 vs 112×112), normalization (`pixel/255.0` vs `(pixel-127.5)/128.0`), and channel ordering (BGR vs RGB). Additionally, the class ordering changes (Class 0 = Live instead of Class 1 = Live). *(Superseded by ADR 2026-09-29 "MiniFASNetV2 Live Class Index": the shipped model uses `[PrintPhoto, Live, ScreenReplay]`, live class index 1.)*

#### Sub-issues

- [x] **#40.1** — Update `OrtPadDetector::prepare_input()` for 80×80 BGR input
  - Change `target_size` from 112 to 80
  - Change normalization from `(pixel - 127.5) / 128.0` to `pixel / 255.0`
  - Swap channel ordering: write B→channel 0, G→channel 1, R→channel 2
  - Update tensor shape in ORT call from `[1, 3, 112, 112]` to `[1, 3, 80, 80]`
  - Acceptance: Input tensor matches MiniFASNetV2 expected format
  - TDD: `test_pad_prepare_input_80x80_bgr`, `test_pad_normalization_0_1_range`

- [x] **#40.2** — Add configurable `live_class_index` to `OrtPadDetector`
  - Add `live_class_index: usize` field to struct, default `0` *(Superseded by ADR 2026-09-29: the default is `DEFAULT_MINIFASNET_LIVE_CLASS_INDEX = 1`.)*
  - Update `evaluate_liveness()` to read `p_live` from `probs[live_class_index]`
  - Determine attack type from remaining non-live classes
  - Acceptance: Class ordering is configurable and defaults correctly for MiniFASNetV2
  - TDD: `test_pad_class_ordering_live_index_0`, `test_pad_class_ordering_configurable`

- [x] **#40.3** — Update `InvalidDimensions` error for 80×80 expected dimensions
  - Change the dimension validation message from `(112, 112)` to `(80, 80)`
  - Acceptance: Error messages reference correct expected dimensions

---

### Issue #41: `[vision]` Restructure VisionPipeline for 3-model architecture

> **Branch**: `refactor/vision-pipeline-3-model`
> **Architecture ref**: §3 System Architecture, ADR [2026-09-20] Pipeline Simplification
> **VERIFICATION_MATRIX**: NGM11, NGM12, NGM13
> **Walkthrough**: `AI/walkthroughs/53_nextgen_model_migration_architecture.md` §3.1, §3.5
> **Depends on**: #37, #38, #39, #40, #42

#### Problem Statement

The current `VisionPipeline` orchestrates 4 inference backends (detector, landmarks, pad, extractor). With SCRFD unifying detection and landmarks, the pipeline must be restructured to:
1. Extract landmarks from detection result (not a separate model call)
2. Feed PAD a 2.7× expanded bbox crop (not the aligned 112×112 crop)
3. Remove the `landmarks` field from `VisionPipeline`

#### Sub-issues

- [x] **#41.1** — Remove `landmarks: Arc<dyn LandmarkDetector>` from `VisionPipeline`
  - Remove from struct fields, constructor, and all references
  - Update `VisionPipeline::new()` signature to take 3 backends instead of 4
  - Acceptance: Pipeline constructs with (detector, pad, extractor)
  - TDD: Pipeline construction tests updated

- [x] **#41.2** — Extract landmarks from `FaceDetection` in `process_frame()`
  - After detection, access `detection.landmarks` (populated by SCRFD)
  - Return error if landmarks are `None` (should not happen with SCRFD)
  - Use extracted landmarks for alignment
  - Acceptance: Landmarks come from detection, not a separate model call
  - TDD: `test_pipeline_extracts_landmarks_from_detection`

- [x] **#41.3** — Implement 2.7× bbox expansion for PAD input crop
  - Add `fn expand_bbox_for_pad(bbox: &BoundingBox, scale: f32, img_w: u32, img_h: u32) -> BoundingBox`
  - Expand from bbox center by `scale` factor (default 2.7), clamp to image bounds
  - Acceptance: Expanded bbox is centered and clamped
  - TDD: `test_expand_bbox_centered`, `test_expand_bbox_clamped_to_image`

- [x] **#41.4** — Implement expanded bbox crop + resize to 80×80 for PAD
  - Crop RGB buffer using expanded bbox, resize to 80×80
  - Feed to `pad.evaluate_liveness()` with width=80, height=80
  - Acceptance: PAD receives 80×80 expanded context crop
  - TDD: `test_pipeline_pad_receives_expanded_crop`

- [x] **#41.5** — Keep alignment and embedding using the original aligned 112×112 crop
  - PAD uses expanded crop; embedding uses standard `align_face_112()` crop
  - Acceptance: Embedding receives correctly aligned 112×112 face
  - TDD: `test_pipeline_embedding_receives_aligned_crop`

- [x] **#41.6** — Update `VisionPipelineConfig` defaults
  - Add `pad_target_width: u32` and `pad_target_height: u32` (default 80)
  - Add `pad_bbox_scale: f32` (default 2.7)
  - Keep existing `target_width/height` (112) for embedding alignment
  - Acceptance: Config distinguishes PAD and embedding target sizes

---

### Issue #42: `[vision]` Add letterbox padding and bbox crop utility functions

> **Branch**: `feat/vision-letterbox-and-bbox-crop`
> **Architecture ref**: ADR [2026-09-20] Letterbox Padding, PAD Crop Strategy
> **VERIFICATION_MATRIX**: NGM14
> **Depends on**: None (pure utility functions)

#### Problem Statement

Two new image utility functions are needed: letterbox padding for SCRFD input, and expanded bounding box cropping for MiniFASNetV2 PAD input.

#### Sub-issues

- [x] **#42.1** — Implement `letterbox_resize()` utility in `vision` crate
  - Compute scale and padding to fit arbitrary W×H into target×target with aspect ratio preserved
  - Return `LetterboxParams { scale, pad_x, pad_y }` for coordinate un-projection
  - Acceptance: Non-square frames are correctly padded
  - TDD: `test_letterbox_640x480_to_640x640`, `test_letterbox_1280x720_to_640x640`, `test_letterbox_square_no_padding`

- [x] **#42.2** — Implement `crop_and_resize()` utility in `vision` crate
  - Crop an RGB buffer by bounding box, resize to target dimensions using nearest-neighbor or bilinear interpolation
  - Handle out-of-bounds regions with black padding
  - Acceptance: Crop + resize produces correct output for known input
  - TDD: `test_crop_and_resize_known_image`, `test_crop_and_resize_out_of_bounds_padding`

---

### Issue #43: `[daemon/enrollment-cli]` Update model registry IDs for 3-model architecture

> **Branch**: `refactor/model-ids-nextgen`
> **Architecture ref**: §7 Models & Verification Pipeline
> **VERIFICATION_MATRIX**: NGM15, EN7 (updated)
> **Depends on**: #36

#### Problem Statement

All model ID string references across the workspace must be updated to match the new `manifest.toml` entries. The daemon loads 3 sessions instead of 4.

#### Sub-issues

- [x] **#43.1** — Update `crates/daemon/src/pipeline.rs` model ID strings
  - Replace `"ultraface_slim_320"` → `"scrfd_500m_kps"`
  - Replace `"mobilefacenet_arcface"` → `"arcface_w600k_mbf"`
  - Replace `"minifasnet_pad"` → `"minifasnet_v2_pad"`
  - Remove `"landmark_5point"` session loading entirely
  - Acceptance: Daemon starts with 3 ORT sessions

- [x] **#43.2** — Update `crates/enrollment-cli/src/service.rs` model ID strings
  - Same ID replacements as daemon
  - Remove landmark session loading
  - Acceptance: Enrollment CLI loads 3 models

- [x] **#43.3** — Search and update any remaining old model ID references across workspace
  - `grep -r 'ultraface_slim_320\|landmark_5point\|mobilefacenet_arcface\|minifasnet_pad' crates/ tests/`
  - Update all matches
  - Acceptance: Zero references to old model IDs in source code

---

### Issue #44: `[inference-ort]` Update mock backends for next-gen model architecture

> **Branch**: `refactor/mock-backends-nextgen`
> **Architecture ref**: AI/MOCK_STRATEGY.md
> **VERIFICATION_MATRIX**: NGM16
> **Depends on**: #37, #39, #40

#### Problem Statement

Mock backends must reflect the new architecture: `MockFaceDetector` must return detections with embedded landmarks, `MockEmbeddingExtractor` must default to 512D, and mock construction in tests must not require a `LandmarkDetector`.

#### Sub-issues

- [x] **#44.1** — Update `MockFaceDetector` to populate `FaceLandmarks` in `FaceDetection`
  - `new_centered_face()` should generate both a bounding box AND canonical landmarks scaled to the box
  - Acceptance: Mock detections include landmarks
  - TDD: `test_mock_detector_returns_landmarks`

- [x] **#44.2** — Update `MockEmbeddingExtractor::new()` default to 512 dimensions
  - Change `MockEmbeddingExtractor::new(128)` usages to `MockEmbeddingExtractor::new(512)` across all test files
  - Acceptance: All mock embeddings are 512D

- [x] **#44.3** — Verify `MockPadDetector` compatibility (no structural change expected)
  - Output shape `[1, 3]` is unchanged; mock returns `PadResult` directly
  - Acceptance: Existing mock PAD tests pass without modification

- [x] **#44.4** — Update all pipeline test construction sites
  - Remove `MockLandmarkDetector` from `VisionPipeline::new()` calls in tests
  - Pass 3 backends instead of 4
  - Acceptance: All pipeline tests compile and pass with 3-backend constructor

---

### Issue #45: `[docs]` Update architecture documentation and verification matrix for next-gen models

> **Branch**: `docs/nextgen-model-documentation`
> **Architecture ref**: All
> **VERIFICATION_MATRIX**: NGM17
> **Depends on**: #36 through #44 (documentation follows implementation)

#### Problem Statement

All project documentation must be updated to reflect the 3-model architecture: ARCHITECTURE.md model list and latency budget, VERIFICATION_MATRIX.md acceptance criteria, and inference crate documentation.

#### Sub-issues

- [x] **#45.1** — Update `AI/ARCHITECTURE.md` §1 Key Architectural Choices table
  - Change "UltraFace Slim 320 + MobileFaceNet" to "SCRFD 500M KPS + ArcFace w600k MBF + MiniFASNetV2"

- [x] **#45.2** — Update `AI/ARCHITECTURE.md` §7 Models & Verification Pipeline
  - Replace 5-step pipeline with 4-step pipeline (detection+landmarks unified)
  - Update latency budget table with new estimates

- [x] **#45.3** — Update `AI/VERIFICATION_MATRIX.md` with next-gen model criteria
  - Add NGM1–NGM17 verification entries
  - Update EN7 to reference new model IDs
  - Update PAD1 for MiniFASNetV2

- [x] **#45.4** — Update `Docs/INFERENCE_ORT_CRATE.md` with new model specifications
  - Document SCRFD multi-stride architecture
  - Document w600k normalization difference
  - Document MiniFASNetV2 preprocessing requirements

- [x] **#45.5** — Update `Docs/VISION_CRATE.md` pipeline flow documentation
  - Reflect 3-model architecture, different PAD crop strategy

---

## New Verification Matrix Entries — Phase 18

| # | Criterion | Test Method | Status |
|---|---|---|---|
| NGM1 | `models/manifest.toml` v2.0.0 contains exactly 3 model entries with valid SHA-256 checksums | Manifest parsing test | ✅ Verified |
| NGM2 | All 3 ONNX model files download successfully and pass SHA-256 verification | Script test | ✅ Verified |
| NGM3 | `OrtScrfdDetector` parses 9 output tensors across 3 strides (8, 16, 32) | Unit test | ✅ Verified |
| NGM4 | SCRFD input is BGR 640×640 with letterbox padding and `(pixel - 127.5) / 128.0` normalization | Golden test | ✅ Verified |
| NGM5 | SCRFD detection includes 5-point landmarks in `FaceDetection` struct | Unit test | ✅ Verified |
| NGM6 | `OrtLandmarkDetector` removed; `FaceLandmarks` and `LandmarkDetector` trait preserved | Compilation test | ✅ Verified |
| NGM7 | Embedding extractor uses `(pixel - 127.5) / 127.5` normalization and produces 512D output | Unit test | ✅ Verified |
| NGM8 | PAD detector accepts 80×80 BGR input with `pixel / 255.0` normalization | Unit test | ✅ Verified |
| NGM9 | PAD class ordering: live class index 1 (`DEFAULT_MINIFASNET_LIVE_CLASS_INDEX`, `[PrintPhoto, Live, ScreenReplay]`; explicit indices are test-only) | Unit test | ✅ Verified |
| NGM10 | PAD detector validates class ordering against known fixture at startup | Integration test | ✅ Verified |
| NGM11 | VisionPipeline constructs with 3 backends (detector, pad, extractor) | Unit test | ✅ Verified |
| NGM12 | Pipeline extracts landmarks from `FaceDetection`, not a separate detector | Unit test | ✅ Verified |
| NGM13 | PAD receives 2.7× expanded bbox crop (80×80); embedding receives aligned 112×112 crop | Unit test | ✅ Verified |
| NGM14 | Letterbox padding preserves aspect ratio with correct coordinate un-projection | Property test | ✅ Verified |
| NGM15 | All model ID strings across workspace match `manifest.toml` v2.0.0 entries | Invariant test | ✅ Verified |
| NGM16 | Mock backends produce detections with landmarks, 512D embeddings, compatible PAD results | Unit test | ✅ Verified |
| NGM17 | ARCHITECTURE.md, VERIFICATION_MATRIX.md, and crate docs reflect 3-model pipeline | Documentation audit | ✅ Verified |

---

### Issue #51: `admin-cli` — Visual Debugging GUI (HTML report generation)

> **Branch**: `feat/admin-debug-gui`  
> **Architecture ref**: §8 Monorepo Structure  
> **Numbering**: renumbered from a duplicate `#22` (GitHub #188, TCI-05); no GitHub issue exists for this work.

#### Problem Statement

Users experience issues enrolling their face due to environmental factors (lighting, camera crop, PAD failure). We need a tool to visualize the exact output of the vision pipeline (bounding boxes, landmarks, crop) overlaid on the captured frame to assist with debugging.

#### Sub-issues

- [x] **#51.1** — Implement `Base64` and `BMP` encoding in `enrollment-cli`
  - Zero heavy external dependencies for image encoding.
  - Ability to convert RGB frame to a base64-encoded BMP string.

- [x] **#51.2** — Implement native desktop GUI crate `soos-gui`
  - High-performance `eframe` (egui + glow/OpenGL) application supporting X11 and Wayland.
  - Live 30 FPS camera feed with authentic ONNX model overlays (SCRFD bounding boxes, 5-point landmarks, MiniFASNetV2 PAD confidence, ArcFace 112×112 aligned face crop).
  - Decoupled multithreaded worker architecture preventing UI stuttering.

- [x] **#51.3** — Implement Apple FaceID / Samsung-style multi-pose guided enrollment
  - Robust state machine (`GuidedEnrollmentSession`) guiding user through Frontal, Turn Left, Turn Right, and Tilt Up poses.
  - Real-time guidance cards, oval reticle, head pose estimation (yaw, pitch, roll), centering, and PAD liveness validation.
  - Composite multi-angle vector fusion yielding robust reference template for lightning-fast PAM unlocking.

- [x] **#51.4** — Profile management and real-time PAM unlock simulator
  - List and inspect enrolled biometric templates with creation timestamps.
  - Live 1-to-1 face verification simulator showing real-time cosine similarity against selected user template and PAM decision verdict.
  - Secure template shredding with multi-pass zeroization before unlinking.

---

### Issue #46: `[biometric/camera/proxy]` Biometric Reliability, Camera Power Lifecycle, IR Prioritization, and Daemon-Proxied GUI Preview

> **Branch**: `feat/biometric-reliability-and-camera-lifecycle`  
> **Architecture ref**: §6 Warm Camera Streaming, §7 Models & Verification Pipeline, §8 Monorepo Structure  
> **VERIFICATION_MATRIX**: BIO1, CAM1, PRX1, PRX2

#### Problem Statement

Hardware testing on dual-sensor laptops revealed false accepts under loose default threshold (0.45) and inverted RGB channels in ArcFace, continuous battery/LED drain from background camera streaming, absence of automatic IR camera prioritization, and V4L2 device conflicts (`EBUSY`) when launching `soos-gui` alongside `soos-daemon`.

#### Sub-issues

- [x] **#46.1** — Biometric separability & threshold calibration
  - Fix ArcFace ONNX input channel ordering: supply BGR (`b`, `g`, `r`) instead of RGB in `soos-inference-ort`
  - Synchronize `VisionPipelineConfig::default()` thresholds to `match_threshold: 0.70` and `pad_threshold: 0.85`
  - Safe clamping and scale retention in `expand_bbox_for_pad`
  - Acceptance: ArcFace receives BGR layout; default match threshold is 0.70; zero false accepts on mismatched identities
  - TDD: `test_arcface_input_bgr_ordering`, `test_vision_pipeline_default_thresholds_match_policy`

- [x] **#46.2** — Hardware IR camera prioritization & grey ingestion
  - Expose `sensor_preference = "prefer_ir"` in daemon configuration
  - Use `select_camera_device(&candidates, SensorPreference::PreferIr)` to prioritize IR sensors
  - Ensure clean `PixelFormat::Grey` pipeline ingestion and template enrollment consistency under IR
  - Acceptance: IR camera selected when preference configured; Grey frames processed correctly
  - TDD: `test_select_camera_device_prefers_ir`, `test_grey_frame_pipeline_ingestion`

- [x] **#46.3** — Camera power lifecycle & on-demand auto-standby
  - Implement worker state machine: `Active` -> `Idle` -> `Suspended`
  - Drop V4L2 device handle after `idle_timeout` (10s) to extinguish privacy LED and eliminate battery drain
  - Re-initialize stream on-demand upon incoming auth request or `notify_activity()`
  - Adjust default PAM timeout configuration to 1000ms (`DEFAULT_TIMEOUT_MS = 1000`)
  - Acceptance: Camera closes handle after 10s idle; wakes cleanly on auth within latency budget
  - TDD: `test_camera_auto_suspend_after_idle_timeout`, `test_camera_resumes_on_activity`, `test_pam_default_timeout_1000ms`

- [x] **#46.4** — Daemon video proxy for GUI (eliminate V4L2 EBUSY lock)
  - Add `RequestKind::PreviewFrame` and `PreviewResponse` to `soos-protocol`
  - Define `MAX_PREVIEW_MESSAGE_SIZE = 2 * 1024 * 1024` and `encode_preview` / `decode_preview`
  - Handle `RequestKind::PreviewFrame` in `soos-daemon` dispatcher, returning latest acquired frame
  - Implement `IpcCameraManager` in `soos-gui` streaming preview frames directly from `/run/soos/daemon.sock`
  - Remove direct V4L2 device lock and Polkit shutdown commands from `soos-gui`
  - Acceptance: `soos-gui` renders live video stream while `soos-daemon` runs with zero EBUSY error or Polkit prompts
  - TDD: `test_preview_request_and_response_roundtrip`, `test_dispatcher_handles_preview_frame_request`

---

### Issue #47: `[anti-spoof/ir-default/verification-stability/gdm]` MiniFASNet Anti-Spoofing Class Alignment, Automatic IR Selection, Decision Latency Calibration, and Safe GDM Test Integration

> **Branch**: `feat/anti-spoof-ir-gdm-integration`  
> **Architecture ref**: §6 Warm Camera Streaming, §7 Models & Verification Pipeline, §8 Monorepo Structure, §10 Hardening  
> **VERIFICATION_MATRIX**: PAD1, CAM2, DEC1, GDM1

#### Problem Statement

Hardware validation revealed that:
1. Anti-spoofing is bypassed by smartphone screen replays because `DEFAULT_MINIFASNET_LIVE_CLASS_INDEX` was inverted (set to 2 instead of 1), and `expand_bbox_for_pad` lacked translation-preserving aspect ratio bounds from Minivision `CropImage`.
2. Hardware IR cameras are not prioritized by default (`SensorPreference::PreferRgb` was the default), so dual-sensor laptops continued using RGB sensors rather than IR sensors which naturally defeat 2D screen reflections.
3. Face verification fails intermittently on cold start / wake from auto-standby because `DECISION_BUDGET_MS` was constrained to 220ms while PAM allows 1000ms, and `warmup_frames` was 20 frames (667ms).
4. Safe GDM login integration requires an easy disable mechanism (`soos-admin gdm enable/disable/status` and disable flag check) to ensure seamless fallback without user lockout.

#### Sub-issues

- [x] **#47.1** — MiniFASNet PAD class alignment and Bounding Box context shifting
  - Set `DEFAULT_MINIFASNET_LIVE_CLASS_INDEX = 1` in `soos-inference-ort` (Class 0: PrintPhoto, Class 1: Genuine/Live, Class 2: ScreenReplay).
  - Update non-live attack type mapping: class 0 maps to `PrintPhoto`, class 2 maps to `ScreenReplay`.
  - Implement translation-preserving ROI shifting in `expand_bbox_for_pad` matching Minivision `_get_new_box` logic.
  - Acceptance: Screen replay attacks are classified as `AttackType::ScreenReplay` with high spoof score; genuine live faces are classified as `is_live = true`.
  - TDD: `test_minifasnet_live_class_is_index_one`, `test_screen_replay_detected_as_spoof`, `test_expand_bbox_shifts_roi_without_distortion`.

- [x] **#47.2** — Automatic IR sensor prioritization and capture device filtering
  - Change default `SensorPreference` to `PreferIr` in `CameraConfig` and `PipelineConfig`.
  - Filter out capture devices with empty `supported_formats` (metadata nodes like `video1`, `video3`) in `enumerate_capture_devices()`.
  - Detect 31-character truncated V4L2 device names (e.g. `...: USB2.0 I` truncated from `IR`) in `classify_sensor`.
  - Ensure seamless format negotiation for `Grey` sensors at 640x360.
  - Acceptance: IR camera is selected automatically by default when present; metadata nodes are ignored.
  - TDD: `test_default_sensor_preference_is_prefer_ir`, `test_sensor_classification_truncated_ir_card_name`, `test_enumerate_filters_empty_format_nodes`.

- [x] **#47.3** — Decision latency budget calibration and camera wake acceleration
  - Increase `DECISION_BUDGET_MS` in `crates/daemon/src/pipeline.rs` to 900ms (calibrated within the 1000ms PAM deadline).
  - Decrease `warmup_frames` in `CameraConfig` to 5 (166ms at 30 fps), accelerating auto-exposure stabilization upon waking from auto-standby.
  - Fix `auth_start` in `dispatcher.rs` to account for camera wake-up properly and prevent spurious timeouts.
  - Acceptance: Verification requests waking from auto-standby succeed cleanly on the first attempt within latency budget without `CameraUnavailable` or `Timeout`.
  - TDD: `test_decision_budget_calibrated_to_pam_deadline`, `test_warmup_frames_fast_stabilization`.

- [x] **#47.4** — Safe GDM PAM integration and CLI toggle management
  - Support disable flag file checking in `pam_soos`: `/etc/soos/gdm.disable` or `/etc/soos/disabled` or PAM argument `disabled`.
  - When disabled, `pam_soos` logs to syslog and immediately returns `PAM_IGNORE` (0ms, 0 socket activity, no camera wake).
  - Add `gdm` command group to `soos-admin`: `soos-admin gdm enable`, `soos-admin gdm disable`, `soos-admin gdm status`.
  - Configure `/etc/pam.d/gdm-password` with `auth sufficient pam_soos.so timeout_ms=1000`.
  - Acceptance: GDM face login works when enabled; easily disabled with single CLI command; password fallback is 100% reliable.
  - TDD: `test_pam_returns_ignore_when_gdm_disabled_file_present`, `test_admin_cli_gdm_status_and_toggle`.

---

### Issue #48: `[gdm/lockscreen/feedback/multi-frame]` Lock Screen Status Feedback, Multi-Frame Evaluation, and Camera Warmup Calibration

> **Branch**: `feat/gdm-lockscreen-feedback-and-stability`  
> **Architecture ref**: §2 Threat Model & Invariants, §4 IPC Protocol, §6 Warm Camera Streaming, §11 Implementation Phases  
> **VERIFICATION_MATRIX**: LSF1, LSF2, LSF3, LSF4

#### Problem Statement

On physical hardware lock screens (GDM):
1. Users lack visible feedback indicating biometric authentication status ("Looking for face...", "Face recognized...", "Timed out").
2. Authentication times out prematurely or fails on the first attempt because only a single frame is evaluated before immediately returning Deny or Unavailable.
3. If the user blinks, shifts slightly, or auto-exposure is converging, a single-frame evaluation fails-closed without giving subsequent frames an opportunity.
4. Auto-standby wake needs reliable warmup and deadline handling calibrated to display manager lockscreens (2500ms default timeout in GDM).

#### Sub-issues

- [x] **#48.1** — Implement PAM conversation status messages (`Conv` / `PAM_TEXT_INFO`) in `pam_soos`
  - In `crates/pam/src/lib.rs` and `ipc.rs`: retrieve `Conv` from `pamh.get_item::<Conv>()`.
  - Send non-blocking progress message `"[soos] Looking for face..."` when verification begins.
  - *(Superseded by review PAM-03 / GitHub #174, walkthrough 94: the texts below leaked `ReasonClass`; every `Deny` now reads `"[soos] Face not recognized."` and every other failure `"[soos] Face verification unavailable."`.)*
  - Return `(Verdict, ReasonClass)` from `ipc::authenticate()` to provide informative completion feedback:
    - `Verdict::Allow` -> `"[soos] Face recognized. Unlocking..."`
    - `Verdict::Deny` (PadFailed) -> `"[soos] Biometric spoof detected."`
    - `Verdict::Deny` (ScoreBelowThreshold) -> `"[soos] Face not recognized."`
    - `Verdict::Unavailable` (Timeout/NoFace) -> `"[soos] Face verification timed out."`
  - Acceptance: PAM conversation handler receives text info messages without blocking or panicking.
  - TDD: `test_pam_conversation_sends_progress_and_verdict_messages`, `test_authenticate_returns_verdict_and_reason`.

- [x] **#48.2** — Implement multi-frame evaluation loop in daemon dispatcher until deadline or match
  - In `crates/daemon/src/dispatcher.rs`: instead of evaluating 1 single frame, loop over frames while remaining time exists before `req.deadline_monotonic_ns`.
  - If a frame achieves `Verdict::Allow`, break immediately and return Allow with minimum latency.
  - If a frame has `NoFaceDetected` or `FaceBelowConfidence`, sleep briefly (25-30ms) and retry with the next frame until match or deadline.
  - Acceptance: A face appearing on frame 2 or 3 is successfully authenticated; auth does not prematurely abort on frame 1.
  - TDD: `test_dispatcher_multi_frame_evaluation_succeeds_on_subsequent_frame`.

- [x] **#48.3** — Calibrate camera warmup frames (5 frames, ~166ms) and dynamic deadline handling
  - In `crates/camera-v4l/src/config.rs`: set default `warmup_frames` to 5 (166ms at 30 fps), accelerating stabilization upon waking from auto-standby.
  - In `crates/daemon/src/dispatcher.rs`: wait up to 1000ms for camera wake, and respect client `deadline_monotonic_ns` dynamically rather than hardcoding a strict 900ms decision cutoff when a larger deadline (e.g. 2500ms) is supplied.
  - Acceptance: Camera wakes smoothly from auto-standby and becomes ready within ~300-500ms; requests with 2500ms budget utilize the full available window.
  - TDD: `test_camera_config_warmup_frames_calibrated`, `test_dispatcher_respects_client_deadline_budget`.

- [x] **#48.4** — Calibrate GDM PAM default timeout to 2500ms and support 'camera_device = "auto"' in daemon config
  - In `crates/admin-cli/src/gdm.rs`: update `GDM_PAM_LINE` to configure `timeout_ms=2500`.
  - In `crates/daemon/src/config.rs`: support `camera_device = "auto"` in `daemon.toml` to automatically trigger `select_camera_device(&candidates, sensor_preference)`.
  - Acceptance: `soos-admin gdm enable` writes `timeout_ms=2500`; `daemon.toml` with `camera_device = "auto"` selects IR sensor `/dev/video2`.
  - TDD: `test_gdm_enable_configures_2500ms_timeout`, `test_daemon_config_camera_device_auto_resolution`.

---

### Issue #49: Camera Latency, Auto-Standby Disable, Lockscreen Persistence & GUI Preview Streaming

> **Component**: `crates/camera-v4l`, `crates/daemon`, `crates/gui`  
> **Type**: Bugfix / Feature / Performance Hardening  
> **Status**: Completed  
> **Branch**: `feat/camera-latency-lockscreen-gui-preview`  
> **Architecture ref**: §2 Threat Model & Invariants, §4 IPC Protocol, §6 Warm Camera Streaming, §11 Implementation Phases  
> **VERIFICATION_MATRIX**: CLP1, CLP2, CLP3, CLP4

#### Problem Statement

1. Camera activation often experiences delay or responds "Camera unavailable" because the camera manager discards warmup frames upon waking from auto-standby and times out.
2. Auto-standby `idle_timeout_secs = 0` was broken: setting `0` caused immediate and perpetual suspension (`Instant::now() > Duration::ZERO` always true), making it impossible to disable auto-standby and keep the camera permanently streaming.
3. On physical lock screens (GDM), users require the camera to remain active without aggressive auto-standby so verification is instantaneous as soon as the screen is on.
4. The GUI (`soos-gui`) no longer activates the camera or shows live preview frames because the daemon closes the Unix socket after each response, causing `BrokenPipe` on subsequent frames and flipping `is_ready` to false, while falling back to direct V4L2 conflicts with the running daemon holding `/dev/video2`.

#### Sub-issues

- [x] **#49.1** — Fix auto-standby disable (`idle_timeout_secs = 0` / `Duration::ZERO`) across `camera-v4l`
  - In `crates/camera-v4l/src/v4l_impl.rs` and `mock.rs`: check `!self.config.idle_timeout.is_zero()` before comparing elapsed idle time.
  - When `idle_timeout` is `Duration::ZERO`, auto-standby is completely disabled: `is_ready()` always reports active status, and `open_and_stream` never yields `SupervisorAction::Suspend`.
  - Acceptance: `idle_timeout: Duration::ZERO` keeps camera actively streaming indefinitely without suspend.
  - TDD: `test_idle_timeout_zero_disables_auto_standby`.

- [x] **#49.2** — Calibrate default warmup frames to 0 and idle timeout to 60-120s in daemon config
  - In `crates/daemon/src/config.rs`: set default `camera.warmup_frames` to 0 in `PipelineConfig::default()`, eliminating the 700-1300ms warmup discard on wake.
  - Set default `camera.idle_timeout` to 60s (or 120s) instead of 10s.
  - In `crates/daemon/src/dispatcher.rs`: when authenticating lockscreen services (`gdm-password`, `swaylock`, `hyprlock`), refresh activity so the camera stays awake for the full lockscreen interaction.
  - Acceptance: Resuming from standby takes < 150ms instead of 800ms+; camera does not prematurely shut down during user interaction.
  - TDD: `test_daemon_pipeline_default_warmup_frames_is_zero`, `test_dispatcher_lockscreen_service_extends_activity`.

- [x] **#49.3** — Implement persistent connection streaming in daemon dispatcher for GUI preview frames
  - In `crates/daemon/src/dispatcher.rs`: update `handle_connection` to loop over incoming requests on a persistent stream until clean EOF (`UnexpectedEof`) or connection timeout.
  - In `PreviewFrame` handling: raise wake timeout from 200ms to 1000ms so initial wake smoothly serves the first frame.
  - Acceptance: A single Unix domain socket connection can send multiple `PreviewFrame` requests sequentially and receive responses without `BrokenPipe` or connection teardown.
  - TDD: `test_dispatcher_persistent_preview_stream_roundtrip`.

- [x] **#49.4** — Enhance GUI IPC camera manager to maintain persistent streaming without frame drops
  - In `crates/gui/src/ipc_camera.rs`: reuse the open stream across frames at 30 FPS, reconnect with backoff on error without clearing `latest_frame`, and prevent premature `is_ready` flapping.
  - In `crates/gui/src/main.rs`: ensure when `daemon.sock` is present, GUI exclusively uses `IpcCameraManager` without falling back to conflicting direct V4L2 device open.
  - Acceptance: `soos-gui` connects to `soos-daemon`, activates preview immediately, and maintains continuous 30 FPS video feedback.
  - TDD: `test_ipc_camera_persistent_stream_maintains_ready_flag`.

---

### Issue #50: `[gui/camera/install]` Camera Auto-Device Resolution, GUI Video Feed Fallback & Packaging Synchronization

> **Component**: `crates/enrollment-cli`, `crates/camera-v4l`, `crates/gui`, `scripts/`  
> **Type**: Bugfix / Feature / Hardware Hardening  
> **Status**: In Progress  
> **Branch**: `fix/gui-camera-auto-resolution-and-packaging`  
> **Architecture ref**: §6 Warm Camera Streaming, §8 Monorepo Structure, §11 Implementation Phases  
> **VERIFICATION_MATRIX**: CAM3, GUI1, GUI2, INST1

#### Problem Statement

1. When `camera_device = "auto"` in `/etc/soos/daemon.toml`, `resolve_camera_device_from_config()` literally returns `PathBuf::from("auto")`. When the daemon is not running, `soos-gui` attempts to open direct V4L2 device node `"auto"` which fails with `No such file or directory`, leaving the GUI permanently stuck on the loading spinner. Furthermore, `soos-enroll` rejects `"auto"` as an invalid path not residing under `/dev/`.
2. When `camera_device` is `"auto"`, `"default"`, or omitted, `resolve_camera_device_from_config()` must parse `sensor_preference` and invoke hardware enumeration (`enumerate_capture_devices()`) and device selection (`select_camera_device()`) to find the actual physical camera node (prioritizing IR if configured, else RGB).
3. In `crates/camera-v4l/src/v4l_impl.rs`, `stream.next()` ignored `meta.bytesused` and took `buf.to_vec()`. For formats like `Mjpeg` on `/dev/video0`, the buffer contained trailing uninitialized MMAP bytes beyond `meta.bytesused`, causing corrupt frames or decoder failures. Exact slicing to `&buf[..meta.bytesused as usize]` guarantees valid frame boundaries.
4. In `crates/gui/src/worker.rs`, the worker thread silently dropped frames if `pipeline.analyze_frame(&frame)` failed. It should provide a resilient fallback: if full pipeline analysis errors, convert the frame to RGB via `convert_to_rgb` and still populate `LatestFrameData` with empty detections, ensuring live video feedback never drops.
5. In `crates/gui/src/main.rs`, `OrtPadDetector` was initialized with `live_class_index = 2` instead of 1 (`DEFAULT_MINIFASNET_LIVE_CLASS_INDEX`). Direct camera capture in `soos-gui` must configure `warmup_frames: 0` and `idle_timeout: Duration::ZERO` so capture starts immediately and never auto-suspends during GUI inspection.
6. In `scripts/install.sh` and `scripts/uninstall.sh`, `soos-gui` was omitted from installation targets, leaving an obsolete binary on the system that lacked `IpcCameraManager` and constantly conflicted with the daemon.

#### Sub-issues

- [x] **#50.1** — Implement hardware auto-detection in `resolve_camera_device_from_config()`
  - Parse `sensor_preference` from `daemon.toml` (defaulting to `SensorPreference::PreferIr`).
  - When `camera_device` is `"auto"`, `"default"`, or empty, invoke `enumerate_capture_devices()` and `select_camera_device(&candidates, sensor_pref)`.
  - Fall back to first deterministic entry in `/dev/v4l/by-id/`, then `/dev/video0`, then default sentinel.
  - Acceptance: `resolve_camera_device_from_config(None, Some("/etc/soos/daemon.toml"))` resolves to an existing physical device node (e.g. `/dev/video2`) instead of literal `"auto"`.
  - TDD: `test_resolve_camera_device_auto_resolution_with_config`, `test_resolve_camera_device_ignores_literal_auto`.

- [x] **#50.2** — Bound V4L2 frame buffers to exact `meta.bytesused` in `v4l_impl.rs`
  - In `crates/camera-v4l/src/v4l_impl.rs`: when reading from MMAP stream, slice `&buf[..meta.bytesused as usize]` when `bytesused > 0 && bytesused <= buf.len()`.
  - Acceptance: Compressed MJPEG frames and raw frames are precisely bounded to declared `bytesused` without MMAP padding.
  - TDD: `test_v4l_frame_bytesused_slicing`.

- [x] **#50.3** — Resilient GUI video feed fallback and configuration alignment
  - In `crates/gui/src/worker.rs`: if `pipeline.analyze_frame(&frame)` errors, convert the frame to RGB via `convert_to_rgb` and push `LatestFrameData` with empty detections and `det_latency_ms: 0.0`.
  - In `crates/gui/src/main.rs`: align `OrtPadDetector` to `DEFAULT_MINIFASNET_LIVE_CLASS_INDEX` (1), configure `warmup_frames: 0` and `idle_timeout: Duration::ZERO` for direct V4L2 capture, and set IPC stream read timeout to 2500ms.
  - Acceptance: GUI displays continuous live camera feed regardless of pipeline inference errors or daemon presence.
  - TDD: `test_gui_worker_fallback_renders_raw_rgb_on_pipeline_error`.

- [x] **#50.4** — Synchronize packaging and installer for `soos-gui`
  - In `scripts/install.sh`: install `soos-gui` to `${TARGET_BIN_DIR}/soos-gui` if built.
  - In `scripts/uninstall.sh`: clean up `${TARGET_BIN_DIR}/soos-gui`.
  - Acceptance: Running `install.sh` installs the current `soos-gui` binary to `/usr/bin/soos-gui`.
  - TDD: `test_install_script_includes_gui_binary`.

---

## Full Project Review Remediation (2026-09-29)

> Findings from `AI/reviews/FULL_PROJECT_REVIEW_2026-09-29.md` tracked as GitHub issues. Review-issue branches are not registered in `scripts/sync_issue.py`.

### GitHub #144 — fix(packaging): Never ship `/var/lib/soos/master.key` inside a package (ONB-01)

> **Branch**: `fix/package-master-key`  
> **Architecture ref**: §9 Privacy & Persistence (encrypted at rest, root-only key), §5 Distribution Adaptation  
> **VERIFICATION_MATRIX**: PK1, PMK1–PMK6

#### Problem Statement

`scripts/install.sh` generated the master key whenever it was absent, including under `--destdir`. `build_deb.sh`, `build_arch.sh` and `debian/rules` stage through `install.sh --destdir`, so every `.deb` / Arch package shipped a shared AES-256-GCM master key, the package-owned file was overwritten on upgrade and deleted on removal, and `postinst` / `post_install` skipped generation because the file already existed.

#### Sub-issues

- [x] **#144.1** — Staging mode never produces key material
  - `install.sh` skips key generation when `DESTDIR` is non-empty and ships `/usr/libexec/soos/provision-master-key` instead
  - Acceptance: the staged tree contains no `*.key` file (contract migration of `test_install_script_creates_required_directories`, which previously asserted the opposite)
  - TDD: `test_install_script_destdir_stages_no_key_material`, `test_install_script_creates_required_directories`

- [x] **#144.2** — One shared, hardened key generator on the target host
  - `scripts/provision_master_key.sh`: 32 bytes from the CSPRNG, `umask 077`, atomic hard-link publish, idempotent, symlink-safe, `0600 root:root`
  - Called by `debian/postinst` (`configure`), `arch/soos.install` (`post_install`), `rpm/soos.spec` (`%post`) and `install.sh` (live install)
  - Acceptance: each post-install path generates the key if absent and never overwrites an existing key
  - TDD: `test_provision_master_key_helper_generates_0600_key_once`, `test_provision_master_key_helper_refuses_symlink_and_non_regular`, `test_package_scriptlets_provision_key_via_shared_helper`

- [x] **#144.3** — Fail-closed packaging guard and Docker evidence
  - `scripts/check_no_key_material.sh` run by `build_deb.sh`, `build_arch.sh`, `debian/rules`; `tests/docker/test_packages.sh` asserts no key entry in the archive, key survival on removal and distinct keys across fresh installs
  - Acceptance: a staged key aborts the build; two fresh installs of one artifact yield different keys
  - TDD: `test_package_builders_refuse_staged_key_material`, `tests/docker/test_packages.sh`

### GitHub #164 / #165 / #167 — fix(install): fail-closed transactional installer, complete dependency lists, Python-free model download (ONB-06, ONB-07, ONB-09)

> **Branch**: `fix/installer-preflight-and-deps`  
> **Architecture ref**: §5 Distribution Adaptation, §7 Models & Pipeline, §9 Privacy & Persistence  
> **VERIFICATION_MATRIX**: INS1–INS9 (PK1 staging tests migrated)

#### Problem Statement

`scripts/install.sh` searched `target/release` then `target/debug`, only warned about missing artifacts and still exited 0 ("completed successfully"), never built, had no root check for live installs, re-moded pre-existing system directories, enabled the unit before models were fetched and left a half-installed system on failure. The build and runtime dependency lists omitted OpenSSL headers, libclang, curl and the dlopen'ed GUI libraries. `scripts/download_models.sh` required Python >= 3.11 (`tomllib`, with a nonexistent fallback module), had no tool preflight, and accepted manifest file names such as `../escape.onnx` (writing outside the target directory).

#### Sub-issues

- [x] **#164.1** — Fail-closed preflight and explicit release build
  - Every artifact required unless `--allow-missing`; `--artifact-dir` (default `target/release`), `target/debug` never searched, debug profile directories refused unless `--allow-debug-artifacts`; `--build` runs `scripts/check_build_deps.sh` and `cargo build --release --locked --workspace`; root required for a live install; `--dry-run` runs the same read-only preflight
  - Acceptance: missing or debug artifacts exit non-zero with nothing written (contract migration of `test_install_script_creates_required_directories` and `test_install_script_destdir_stages_no_key_material`, which now stage a complete fixture artifact set)
  - TDD: `test_install_fails_closed_when_artifact_dir_is_empty`, `test_install_fails_closed_when_one_artifact_is_missing`, `test_install_refuses_debug_profile_artifacts`, `test_install_live_mode_requires_root`, `test_install_dry_run_runs_preflight_without_mutation`

- [x] **#164.2** — Transactional install with rollback
  - Journal of created files/directories and saved copies of overwritten files; atomic writes; replay on any failure or signal; models verified before `systemctl enable`; pre-existing system directories never re-moded; unit restarts bounded
  - Acceptance: a late failure (model checksum mismatch) restores the destination exactly, exit `60`
  - TDD: `test_install_rolls_back_every_change_on_failure`, `test_install_never_chmods_preexisting_system_dirs`, `test_install_stages_every_artifact_with_expected_modes`, `test_install_orders_models_before_unit_enable_and_builds_release`

- [x] **#165.1** — Complete, single-sourced dependency lists
  - `scripts/check_build_deps.sh` (lists + read-only preflight); `debian/control`, `build_deb.sh`, `soos.spec`, `PKGBUILD` updated; GUI runtime libraries as Debian `Recommends:`; `Docs/PACKAGING_AND_PROVISIONING.md` §3.1 and `README.md` document the lists and the `ort-sys` ONNX Runtime download (`ORT_LIB_LOCATION`)
  - Acceptance: the documented build lists build the whole workspace in bare `ubuntu:24.04`, `fedora:40` and `archlinux`
  - TDD: `test_check_build_deps_lists_required_packages`, `test_packaging_and_docs_declare_complete_dependencies`

- [x] **#167.1** — Python-free, preflighted model download
  - Bash parser for the fixed manifest schema with strict validation (bare file names, 64-hex digests, `https://`/`file://` sources); `sha256sum`/`curl` preflight and `--preflight` mode before any write; `https`-only downloads
  - Acceptance: deploy, `--check-only` and tamper detection work with neither `python3` nor `curl` on PATH; malformed entries rejected before the target directory exists
  - TDD: `test_download_models_deploys_and_verifies_without_python`, `test_download_models_parses_repository_manifest_without_python`, `test_download_models_rejects_malformed_or_unsafe_entries`, `test_download_models_preflight_requires_curl_for_remote_sources`

### GitHub #444 — chore(release): reproducible source and vendor tarballs with a release dry run that never publishes (part of #361)

> **Branch**: `chore/release-dry-run`  
> **Architecture ref**: ADR 2026-10-18 "Release Dry Run Publishes Nothing" (amends item (6) of ADR 2026-10-13 "Distribution Builds: System ONNX Runtime")  
> **VERIFICATION_MATRIX**: RDR1–RDR6, RDR-S1–RDR-S8, RDR-O1–RDR-O4 (owner, pending)

#### Problem Statement

Epic #361 item 2 asks for signed tags, source and vendor tarballs and a release workflow. Nothing on `main` built a source tarball, a vendor tarball or `SHA256SUMS`, and the signing, tag and upload steps need the owner's key and decisions. The repository is public, so this step must build and check everything without publishing anything.

#### Sub-issues

- [x] **#444.1** — Reproducible release dry run
  - `scripts/release_dry_run.sh` (`--dry-run`, `--offline`, `--out-dir`, `--check-vendor`): `soos-<version>.tar.gz` (`git archive` of HEAD, mtime = commit time, `gzip -n`), `soos-<version>-vendor.tar.zst` (`cargo vendor --locked --offline` + `.cargo/config.toml`, sorted, owner 0/0, fixed mtime, `zstd -12`), `SHA256SUMS`; version from `[workspace.package]` of `HEAD:Cargo.toml`
  - Acceptance: two runs on one commit are byte-identical; every vendored `.cargo-checksum.json` package checksum equals `Cargo.lock`; nothing is tagged, signed, uploaded or published
  - TDD: `test_rdr1_two_runs_are_byte_identical_and_normalized`, `test_rdr_s2_check_vendor_accepts_matching_set`, `test_rdr_s2_check_vendor_rejects_mismatches`, `test_rdr_s3_version_comes_from_head_workspace_package`, `test_rdr_s3_dry_run_plan_uses_workspace_package_version_and_commit_time`, `test_rdr_s4_usage_errors_exit_2`, `test_rdr_s5_script_pins_determinism_and_step_order`, `test_rdr_s1_script_and_harness_never_publish_sign_or_upload`

- [x] **#444.2** — Offline build from the tarballs in CI, no artifact
  - `tests/docker/release_dry_run_test.sh` in the `system-onnxruntime` job: two runs `cmp`-identical, then `--network none` in `tests/docker/Dockerfile.system-ort` with only the tarballs (no repository, no `.git`, no cargo registry) builds `--release --workspace --no-default-features --features system-onnxruntime`
  - Acceptance: advisory on pull requests (existing `ADVISORY_CHECKS` entry), required on `main` (`ci-success-main`); no `upload-artifact`, cache save, tag or release
  - TDD: `test_rdr_s6_harness_builds_offline_from_tarballs_only`, `test_rdr_s7_ci_runs_dry_run_in_advisory_system_job_without_upload`

- [x] **#444.3** — Documentation and owner-only checklist
  - `Docs/RELEASING.md` (dry run usage, offline build from the tarballs, owner-only checklist: OpenPGP key, version, signed tag, signed `SHA256SUMS`, GitHub Release, packaging sources, channels), pointers from `Docs/PACKAGING_AND_PROVISIONING.md` §7.5 and `Docs/CI_CD_AND_SECURITY.md`, ADR
  - TDD: `test_rdr_s8_adr_and_docs`

- [ ] **#444.4** — Owner-only release steps (deferred; not automated)
  - OpenPGP release key, signed `v*` tag, GitHub Release upload, packaging `source=()`/`Source0` URLs, AUR/COPR/PPA/OBS (matrix RDR-O1–RDR-O4)

### GitHub #361 (slice 4, first part) — feat(packaging): soos-gui desktop entry, AppStream metainfo and icon

> **Branch**: `feat/packaging-release-artifacts`  
> **Architecture ref**: ADR 2026-12-12 "Desktop Entry and AppStream Metadata for soos-gui"  
> **VERIFICATION_MATRIX**: DSK1–DSK9

#### Problem Statement

No package installed a `.desktop` entry, AppStream metadata or an icon for `soos-gui`: it had no launcher, software
centres could not list it, and its window had no app id the shell could match.

#### Sub-issues

- [x] **#361.4a** — Desktop entry, metainfo and icon named `io.github.soos_security.soos`, the GUI window app id,
  installed by the Arch, RPM, Nix and Debian (`scripts/install.sh`) packages, removed by `scripts/uninstall.sh`,
  validated in CI (`scripts/validate_desktop_metadata.sh`)
  - TDD: `desktop_metadata_contract::test_dsk1_*` to `test_dsk9_*`, `brand_layout_tests::test_dsk6_app_id_is_a_valid_reverse_dns_id`
- [ ] **#361.4b** — `soos-remote` and its user unit in the packages (deferred: packaged unit path, the #533
  configuration drop-in and the opt-in rules need a design; walkthrough 363 §4)

## Active-IR Anti-Spoofing (epic #353)

> GitHub-only sub-issues of epic #353 (owner feature intake of 2026-10-12). Their branches are not registered in `scripts/sync_issue.py`. Split item 1 (#378, emitter control and strobe classification) is recorded in `AI/DECISIONS.md` and matrix IRA1–IRA28.

### GitHub #431 — feat(vision): active-illumination on/off differential liveness cues (split item 2 of #353)

> **Branch**: `feat/ir-active-cues`  
> **Architecture ref**: ADR 2026-09-30 "Format-Aware PAD and Short-Term IR Liveness Policy" (amended), ADR 2026-10-18 "Active-Illumination Differential Liveness Cues"  
> **VERIFICATION_MATRIX**: IRA29–IRA37 (IRA36, IRA37 pending on IR hardware)

#### Problem Statement

The IR path only had a loose exposure/contrast/texture gate on one frame and an RGB-trained PAD model, so a static IR image (CVE-2021-34466 class), a screen or a flat print was not specifically defended against. Comparing a frame lit by the emitter with an unlit frame of the same scene measures the response to light that `soos` controls.

#### Sub-issues

- [x] **#431.1** — Zero-I/O cue module in `soos-vision`
  - `crates/vision/src/ir_active.rs`: static pair, response ratio, saturation, skin NIR reflectance band, inverse-square relief, corneal glint; veto-only `IrActiveCuesClear`; validated, provisional and uncalibrated `IrActiveConfig`; `Zeroizing` crop copies; fail-closed input checks
  - Acceptance: only the synthetic shaded head passes; every malformed input or configuration rejects; no input panics
  - TDD: `ir_active_cues_tests::*`, `soos-invariants::ir_active_contract::*`

- [x] **#431.2** — Synthetic lit/unlit fixtures
  - `tests/fixtures` `ir_strobe::active_pair`: shaded head (accepted), flat print, screen, no glint, saturated, unlit, static injection (rejected), non-biometric
  - Acceptance: each attack fixture is rejected by its intended cue
  - TDD: `test_ira_active_only_the_shaded_head_passes` and the per-fixture tests of IRA30

- [ ] **#431.3** — Calibration on a real IR module (owner decision 2026-10-12: another project member's IR PC)
  - Measure the cue statistics on bona fide and attack lit/unlit pairs and replace the provisional constants through an ADR
  - Acceptance: matrix IRA36, IRA37

---

## Find My PC From the Phone (GitHub #678)

### GitHub #678 — feat(remote): ring the PC from the phone at a forced volume (PR 1 of 2)

> **Branch**: `feat/remote-ring`
> **Spec**: `AI/architect_spec_remote_ring.md`; audit `AI/auditor_constraints_remote_ring.md`
> **ADR**: 2026-12-03 "Find-My-PC Ring in `soos-remote` Through the New `soos-ring` Crate"
> **VERIFICATION_MATRIX**: RNG1–RNG18
> **Status**: PR 1 delivered on this branch (`Refs #678`, the issue stays open); PR 2 pending. R1 and R9 owe physical evidence (RNG18).

- [x] **#678.1** — `soos-ring` crate: request bounds, tone, output routing, bounded tool spawn, PipeWire and PulseAudio adapters, restore file, supervisor with the restore guarantee
- [x] **#678.2** — `soos-remote`: `ring` config key, four routes, `Ring` challenge pools, rate gate, unlock-edge watcher, shutdown restore inside `serve`, audit lines, Funnel activity push
- [x] **#678.3** — Web app card and tour step, `setup.sh` and `install_remote.sh`, README, `Docs/RING_CRATE.md`, `Docs/REMOTE_COMPANION.md` section 2m
- [ ] **#678.4 (PR 2)** — lock-screen notice through `soos-lockstatus` and `soos-lock-widget`, Android app ring button (#357); the Android tour step `FIND_MY_PC` already landed in PR 1

---

## Start-Up Brand Reveal (GitHub #709)

### GitHub #709 — feat: start-up brand reveal (V17) in soos-gui and the soos-remote web app

> **Branch**: `feat/logo-reveal` (PR 1), `feat/gui-brand-reveal` (PR 2), `feat/remote-brand-reveal` (PR 3)
> **Spec**: `AI/architect_spec_brand_reveal.md`; normative text `Docs/UI_MOTION.md` section 12
> **ADR**: 2026-12-07 "Start-Up Brand Reveal (V17 "Pinwheel Exit") in soos-gui and the soos-remote Web App"
> **VERIFICATION_MATRIX**: BRV1–BRV12
> **Status**: PR 1 (docs) and PR 2 (`soos-brand-reveal` crate and the `soos-gui` reveal, BRV2–BRV7 verified, walkthrough 294) merged; PR 3 (web app `crates/remote/assets/reveal.js` and the recorded contract migrations, BRV8–BRV11 verified, walkthrough 295) delivered on its branch (`Refs #709`, the issue stays open); the owner device check (BRV12) pending.

- [x] **#709.1** — ADR amending the Motion System ADR, `Docs/UI_MOTION.md` section 12, architect spec, self-contained prototype `Docs/prototypes/brand_reveal_prototype.html`, invariant `brand_reveal_spec_contract.rs`
- [x] **#709.2 (PR 2)** — `soos-brand-reveal` crate and the `soos-gui` reveal (BRV2–BRV7)
- [x] **#709.3 (PR 3)** — web app reveal `reveal.js` and the recorded contract migrations (BRV8–BRV11)
- [ ] **#709.4** — owner device check (BRV12)

## Android App as a Trusted Web Activity Shell (GitHub #735)

### GitHub #735 — feat(android): rebuild the phone app as a TWA shell with a one-QR install (epic)

> **Branch**: `feat/android-twa-spec` (PR 1)
> **Spec**: `AI/architect_spec_android_twa.md`
> **ADR**: 2026-12-11 "Android App as a Trusted Web Activity Shell With a One-QR Install"
> **VERIFICATION_MATRIX**: ATW1–ATW8
> **Status**: PR 1 (decision and spec, docs only) in review; PRs 2–4 planned.

- [ ] **#735.1 (PR 1)** — ADR, architect spec, matrix component `android-twa`
- [ ] **#735.2 (PR 2)** — TWA shell and heartbeat app, server assetlinks and origin changes, `app.js` pairing links, invariant and test migration (ATW2–ATW5)
- [ ] **#735.3 (PR 3)** — `soos-remote phone` one-QR pairing (ATW6)
- [x] **#735.4 (PR 4)** — reproducible release APK, owner signing, built-in fingerprint, setup cleanup, three-step install guide (ATW7–ATW8)

## One-Command Setup Wizard (GitHub #707)

### GitHub #707 — feat: rework the CLI setup into one interactive TUI wizard that installs, configures and enrolls end to end (epic)

> **Branch**: `feat/setup-tui-wizard-slice` (slice 1), `feat/setup-tui-screen` (slice 2)
> **Spec**: `AI/architect_spec_setup_wizard.md`, `AI/architect_spec_setup_tui_screen.md`; record `Docs/SETUP_TUI_CRATE.md`
> **ADR**: 2026-12-12 "Setup Wizard Crate Drives `scripts/setup.sh` (First Slice)", 2026-12-12 "Setup Wizard Full-Screen Front End With ratatui"
> **VERIFICATION_MATRIX**: STW1–STW17
> **Superseded for the screen** by GitHub #901 (`./setup.sh`, ADR 2026-12-23 "One Command, One Screen: `./setup.sh`", SSC1–SSC34): #707.5, #707.6 and the one-line install of #707.7 are covered there.
> **Status**: slice 1 (engine and non-interactive mode, walkthrough 361) merged (#771); slice 2 (full-screen front end, walkthrough 392) merged (#797); slice 3 (failed enrollment retried alone, walkthrough 399) merged (#806); #707.8 first PR (phone companion and lock screen run alone, walkthrough 401) merged (#807); #707.8 second PR (root flag phases run alone, walkthrough 404) delivered on its branch (`Refs #707`, the issue stays open).

- [x] **#707.1** — crate `soos-setup-tui` and binary `soos-setup`: strict answers file, decision and step catalogues, retry/skip/abort flow, non-interactive driver of `scripts/setup.sh` (never root, no shell), NixOS detection (STW1–STW12)
- [x] **#707.2** — full-screen `ratatui` front end on the `Flow` (step list, progress, questions with recommended defaults, Normal/Advanced, retry/skip/abort on a failed run) (STW13–STW17)
- [x] **#707.3** — enrollment retried inside its step without the other phases: `setup.sh --only-phase enrollment` (allow-list, enrollment only) and the wizard's "Retry enrollment only" with camera tips; every other failed step keeps the full idempotent re-run (SET44, STW18–STW19)
- [ ] **#707.4** — PAM service selection with a rollback (non-critical test service first)
- [ ] **#707.5** — companion inside the loop: passkey enrollment code wait, Tailscale Funnel version gate (>= 1.102.4), `tailscale funnel status`
- [ ] **#707.6** — final live verification and the "how to turn it off" summary
- [ ] **#707.7** — NixOS user-level steps, packaging of `soos-setup`, one-line README install
- [ ] **#707.8** — per-step execution of the other `setup.sh` phases (owner decision of 2026-12-12: any phase retried on its own). First PR (`feat/setup-phase-model`, walkthrough 401, spec `AI/architect_spec_setup_phase_model.md`, ADR 2026-12-12 "Setup Phase Model: Explicit Phase Inputs and an Enumerated `--only-phase` Allow-List"): `--only-phase companion|lockscreen` with read-only preconditions and the wizard's "Retry the phone companion only" (SET45–SET47, STW21–STW22). Second PR (`feat/setup-root-phase-retry`, walkthrough 404, spec `AI/architect_spec_setup_root_phase_retry.md`, ADR 2026-12-12 "Setup Root Flag Phases Retried Alone With a Phase-Scoped Journal", owner decisions of 2026-12-12): `--only-phase access|presence|lock-widget`, each with its own rollback journal and an installed-and-verified precondition, the wizard's root-phase retry followed by the full run without a second confirmation, and the review findings of the first PR (SET47 updated, SET48–SET52, STW23–STW25). Remaining: nothing planned; packages, toolchain, build, system, push sender and the camera view daemon side stay refused alone (ADRs of both PRs: owner decision 2 keeps the companion retry without escalation).

## Lock-Screen Eyes Companion (GitHub #840)

### GitHub #840 — feat(lockscreen): animated eyes companion on the lock screen (Linear SOOS-63)

> **Branch**: `feat/lock-eyes-companion` (PR A)
> **Spec**: `AI/architect_spec_lock_eyes.md` (revision 2)
> **ADR**: 2026-12-14 "Opt-In Lock-Screen Eyes Companion" (added with PR A)
> **VERIFICATION_MATRIX**: LEY0–LEY19 (PR A); mascot PRs of `AI/architect_spec_lock_eyes_mascot.md`: LEY32 mockup part (B0), LEY20–LEY22, LEY26, LEY28–LEY32 and LEY58 (B1a), LEY22 landing part, LEY23–LEY25, LEY27 and LEY33 (B1b), LEY34–LEY41 (B2), LEY42–LEY45 (B3), LEY46–LEY56 (C), LEY57 (the owner's `mono-lock` integration)
> **Status**: specified; owner rulings of 2026-12-14: opt-in, off by default; toggles are the `soos-gui` switch and the config file only; main monitor only; sunglasses easter egg dropped.

- [ ] **#840.A** — opt-in setting crate `soos-lock-eyes`, `soos-lockstatus --watch --eyes`, `soos-gui` switch, quickshell `Loader`-plugged band with eyes and every soos-state reaction, shared JS core with the Node contract suite (LEY0–LEY19)
- [ ] **#840.B0** — trimmed reference mockups in `AI/reference/` (LEY32 mockup part)
- [x] **#840.B1a** — the padlock companion stage: one Canvas that switches band and surface, the ordered pointer queue and gesture core, the pointer fail-safe and guarded hooks, keep-out rectangles, the Classic padlock and its parameter morphs, the shackle, poke 5 to peel off, fall, land, drag, throw and fly home, a minimal brain, the stage watchdog and the paint discipline (LEY20–LEY22, LEY26, LEY28–LEY32, LEY58) — removed by GitHub #1045 (fixed bar)
- [x] **#840.B1b** — IK limbs, the arm rule, grounded poses, gait, landings with limbs, sit and look (LEY22 landing part, LEY23–LEY25, LEY27, LEY33) — removed by GitHub #1045 (fixed bar)
- [x] **#840.B2** — the behaviour library, soos-state reactions and the clock and field extras (LEY34–LEY41) — removed by GitHub #1045 (fixed bar)
- [x] **#840.B3** — pointer games and the notch paw swipe (LEY42–LEY45) — removed by GitHub #1045 (fixed bar)
- [x] **#840.C** — giant LED wall mode and its safeguards (LEY46–LEY56) — removed by GitHub #1045 (fixed bar)

## New Interface of the App (GitHub #904)

### GitHub #920 — feat(gui): new interface of the desktop app (umbrella #904)

> **Branch**: `feat/gui-interface-rework` (#920.1 to #920.5 and #920.8); one branch of its own for #920.6 and for #920.7
> **Spec**: `AI/architect_spec_desktop_interface.md`
> **ADR**: 2026-12-25 "New Interface of the soos App"
> **VERIFICATION_MATRIX**: DUI1–DUI149 (49, 75 to 79, 107 and 134 to 139 are not used); migrated rows GUX3, GUX4, GUX8–GUX12, GFP3, GRE6, GLP2, GLP3, GLP6, GMO7–GMO9, GMO11, GMO13, GMO21, GMO22, BRV2, BRV6
> **Status**: owner's go-ahead of 2026-12-25; in progress on its branch (draft pull request until every box below that belongs to it is checked).

- [x] **#920.1** — rules and foundations: ADR, `Docs/UI_DESIGN.md`, `Docs/UI_MOTION.md` section 13, prototype, architect spec and plan evaluation, crate `soos-scene` (DUI1–DUI27)
- [x] **#920.2** — shell and Live: cascade, glass, tabs, service menu, notices, change of page, picture with its layers, analysis, score, avatar, every state of the camera (DUI30–DUI48)
- [x] **#920.3** — Enrollment with one pipe per sample, and Profiles read only on request (DUI80–DUI99)
- [x] **#920.4** — Settings (crate `soos-settings`, eleven sections, search, every value that was read) and the tour of four pages (DUI50–DUI69, DUI100–DUI106, DUI110)
- [x] **#920.5** — start-up "Orgue", its preference and "Play now" (DUI70–DUI74)
- [x] **#920.6, step 1** — the app writes the settings of the person itself: `remote.toml`, `lights.toml`, the lights and the eyes (ADR 2026-12-28, DUI140–DUI149, `feat/gui-own-settings`)
- [x] **#920.6, step 2** — one Save, one administrator password for the settings of root (ADR 2026-12-28 "One Save and One Administrator Password for the Settings of the PC", DUI150–DUI163, `feat/gui-one-save`)
- [ ] **#920.7** — phone tile: state, list of the linked phones, code, options and removal are done with #920.8, at the owner's request (DUI125–DUI133). Left: the battery, once GitHub #921 sends it
- [ ] **#920.8** — finish: README pictures, documentation, measures after with the budget met or accepted by the owner (DUI108), removal of every drawing function that nothing uses, the owner's check on real hardware (DUI109)

## Phone Activity Page: Locks and Unlocks (GitHub #921 step P2)

> **Spec**: `AI/architect_spec_phone_activity.md`
> **ADR**: 2026-12-26 "History of Locks and Unlocks in Memory"
> **VERIFICATION_MATRIX**: ACT1–ACT5, ACT17 and ACT18 (S1); the other ACT rows come with their steps

- [x] **#921.P2.S1** — crate `soos-activity`: pure in-memory history, no consumer (walkthrough 489)
- [x] **#921.P2.S2** — request for the last way of opening, one slot per account in `soos-daemon` (walkthrough 496)
- [x] **#921.P2.S3** — reading, `unlock_history` switch and `GET /api/activity` in `soos-remote` (walkthrough 497)
- [ ] **#921.P2.S4** — the page: comments shortened first, then the thread and "since"
- [ ] **#921.P2.S5** — row in the settings of the desktop app
- [ ] **#921.P2.S6** — check on real hardware

## New Interface of the Phone Page (GitHub #904)

### GitHub #921 — feat(remote): new interface of the phone app (umbrella #904)

> **Branch**: `feat/remote-interface-rework` (#921.1); one branch of its own for each other part
> **Spec**: `AI/architect_spec_phone_interface.md`
> **ADR**: 2026-12-25 "New Interface of the Phone Page"
> **VERIFICATION_MATRIX**: PHI1–PHI12; migrated rows BRV8–BRV11, RMC, RMO, RXB, PTR, LOC, PPF, ITA, RPW
> **Status**: owner's go-ahead of 2026-12-25; in progress on its branch (draft pull request until the owner has used it).

- [x] **#921.1** — the page: five tabs, sheets, light and dark, start-up, monitor, reach, corners by style sheet, buttons of the map apps, thread of the attempts and offline periods, the three yes-or-no fields for a signed-in phone (PHI1–PHI11, PHI13)
- [ ] **#921.2** — Activity: crate `soos-activity`, record of the daemon, `GET /api/activity`, methods, "since", lost mode (separate pull request, security audit first)
- [ ] **#921.3** — map drawn from data that the PC downloads: decoder, protocol, sandboxed service, setting (separate pull request, security audit first)
- [ ] **#921.4** — corner of the screen given by the Android app, battery of the phone for the desktop app
- [ ] **#921.5** — finish: README pictures, measures after, the owner's check on an iPhone and on an Android phone (PHI12)

## Password Success Reports (GitHub #925 and #926, audit of 2026-12-24)

> **Branch**: `fix/password-success-report`
> **Spec**: `AI/architect_spec_password_success_report.md`
> **ADR**: 2026-12-28 "A Password Success Is Reported Only by the Transaction That Had One"
> **VERIFICATION_MATRIX**: FBO15, FBO18–FBO21, DMR15, DMR18

- [x] **#925** — no report without an authenticate of the same transaction, none for a remote client; a password restarts the dead-man countdown only for an enrolled face
- [x] **#926** — `sudo` reports the user who typed the password; the documentation names the hosts that do not report
- [ ] **#926** — the owner's check of the GNOME unlock on real hardware (FBO21)
