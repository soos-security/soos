# soos — Master Architecture and Context Document

## 1. Architectural Decisions

### Phase 1 Objective

**soos** adds local facial verification to Linux PAM stacks without modifying the user interface of session managers, lock screens, or `sudo`. A successful facial match authorizes authentication; any unavailability, uncertainty, or anomaly **falls back cleanly to the existing password prompt**. Following a password authentication failure, an anti-intrusion event can notify the daemon to preserve cryptographic evidence under an explicit privacy policy.

The system is not considered a high-assurance biometric factor until robust Presentation Attack Detection (PAD/liveness) and false-accept evaluations are integrated. Photos, digital screens, and 3D masks represent known presentation attacks documented by NIST; NIST SP 800-63B guidelines mandate PAD and measured false-match rates for facial verification.[^nist-63b] Phase 1 is strictly positioned as **convenience + local threat detection** with mandatory password fallback, not as a universal replacement for hardware security keys or master secrets.

### Key Architectural Choices

| Domain | Canonical Choice | Rationale | Prohibited Anti-Patterns |
|---|---|---|---|
| PAM/Daemon Boundary | Local Unix Domain Socket (UDS), `SOCK_SEQPACKET` if available, otherwise framed `SOCK_STREAM` | Zero network exposure, ultra-low latency, kernel-enforced peer credentials (`SO_PEERCRED`) | HTTP, loopback TCP, world-writable socket without peer verification |
| PAM Module Execution | Pure synchronous blocking Rust, `std::os::unix::net::UnixStream`; every blocking PAM operation has an explicit deadline derived from the clamped `timeout_ms` (default 1000 ms, range 10–5000 ms) | Critical authentication path must never spawn a persistent async runtime | AI inference, direct camera access, or network downloads inside `.so` |
| Privileged Daemon | Rust + Tokio root process, the only soos component that opens `/dev/video*` while it runs (it holds the device exclusively while it streams; other seat users and `video` group members can still open it, GitHub #565) and owner of the ONNX sessions | Keeps camera warm and models in memory; central arbitration | Re-opening `/dev/video0` inside PAM on every authentication attempt |
| Linux Camera Capture | `v4l` 0.14, MMAP buffers on dedicated worker thread; `nokhwa` is banned by `deny.toml`[^nokhwa] | Deterministic V4L2 control and predictable zero-copy buffer rotation | Depending on OpenCV or allowing competing camera consumers |
| Local AI Inference | `ort` (ONNX Runtime) CPU execution provider; **SCRFD 500M KPS** (face detection + 5-point landmarks) + **SFace 2021dec** (128D embeddings, manifest id `sface_2021dec`, Apache-2.0; replaced the ArcFace ResNet34 on 2026-10-01, GitHub #278) + **MiniFASNetV2** (anti-spoofing) | Fast 3-model pipeline with unified detection+landmarks, battle-tested ORT runtime, no OpenCV required | Claiming "pure Rust" (ORT is native C/C++); unverified weight downloads; separate landmark model (absorbed into SCRFD) |
| Biometric Storage | AES-GCM encrypted embeddings at rest; intrusion snapshots opt-in and isolated | Minimizes attack surface and persistent biometric risk | Storing raw frames or passwords on disk or sending over socket |

Verified crate versions: `pam-bindings` 0.3.0, `tokio` 1.53.3, `v4l` 0.14.0, `ort` 2.0.0-rc.13, `zeroize` 1.9.0, `zbus` 6.9.0 (`default-features = false`, `tokio`; zbus 6 absorbed `zvariant` and `zbus_names`, GitHub #416; the systemd-logind client of the presence auto-unlock in `soos-daemon`, GitHub #323, and of the remote companion `soos-remote`, GitHub #339, ADR 2026-10-05; never in `pam_soos.so`). Versions are pinned in `Cargo.lock` and audited via `cargo-deny`.[^pam-bindings][^tokio][^v4l][^ort][^zeroize]

---

## 2. Threat Model and Security Invariants

### Protected Assets
- Authorization to authenticate a local UID.
- Biometric templates (embeddings) and encryption keys.
- Camera frames and anti-intrusion evidence snapshots.
- Socket integrity, daemon binary, ONNX model weights, and PAM configuration files.
- System availability of lock screens, console logins, and `sudo`.
- Remote unlock and the live camera view of the phone companion (§13): the passkey store (`remote-passkeys.json`, public keys), the web sessions, the one-time enrollment codes, and the push key and notification devices (`remote-push.json`).

### Threat Actors Considered
- **Local**: local unprivileged users, processes running under an attacker UID, rogue IPC socket clients, tampered ONNX model files, disconnected or captured webcams, and presentation attacks (printed photos, smartphone screens, recorded videos).
- **Malware running as the owner** (same-UID malware) in the owner's desktop session: it can drive a face `sudo` or polkit prompt while the owner sits in view, and reach the companion socket; accepted as equivalent to a compromised session (ADR 2026-09-30 "Local Session Binding" amendment), not defended against.
- **The owner present but not consenting**: presence auto-unlock and face `sudo` need no intent, so a coerced or sleeping owner in front of the camera opens the session. (Security review 2026-11-10 batch 9, GitHub #486/#512: `[auth] elevation` in the daemon scopes face away from privilege-granting PAM services: under `"deny"` only the known logins and lock screens of `soos_protocol::service::FACE_SERVICES`, plus the names an administrator adds with `extra_face_services`, may use the face, and every other service, `sudo` and `doas` included, gets the password (allow list since ADR 2026-12-26, GitHub #927). The shipped default is `"deny"` since ADR 2026-12-03 "Face Is Opt-In For Privilege-Granting Services": the owner opts in with `elevation = "allow"` in `daemon.toml`.)
- **Remote (phone companion, §13)**: an Internet client of the Tailscale Funnel address; the holder of a lost or stolen phone who can pass its user verification; whoever controls the cloud account of a synced passkey (iCloud Keychain, Google Password Manager); a compromised tailnet account, Tailscale control plane, or a `tailscaled` that stops stripping client copies of `Tailscale-User-Login` / `Tailscale-Funnel-Request` (the companion's request classes rely on it); a malicious push service (delivery metadata only, never content).
- **Out of scope**: root attackers, kernel exploits, hardware camera replacement, and physical bus extraction. USB descriptor strings (card name, by-id name, VID:PID, serial) are chosen by the device and are never a camera identity: a USB gadget that clones them and takes the port of the removed camera is not detected. A camera change the daemon does see at runtime (re-resolution to another node, another device on the same path) suspends face authentication and presence until each account's next unlock or login without the face (ADR 2026-12-02 "Camera Identity Pin and Face Suspension After a Camera Change", GitHub #491).

Remote unlock and the camera view are governed by the companion invariants RC-1..RC-5 (§13): never root, never a network socket, never an unlock without `allow_unlock = true` and a fresh passkey assertion with user verification. A remote unlock is a sufficient way into the session on its own, next to the password, the face and presence auto-unlock; the security of a host is that of its weakest enabled path. The per-feature residual risks, and the revocation and incident procedure, are in `Docs/REMOTE_COMPANION.md` §8 and §2l.

### Mandatory Security Invariants
1. The PAM module returns `PAM_SUCCESS` **only** upon receiving a fresh `Allow` response matched to the kernel-verified socket UID (`SO_PEERCRED`); all other scenarios return `PAM_IGNORE`.
2. Zero passwords ever transit to `soos`, are parsed by its module, or are logged.
3. The daemon never trusts the username, PID, PAM service, or UID declared in payload messages: it strictly cross-references the numeric target UID with the kernel `SO_PEERCRED` credentials and the active `logind` session records (no user database lookup is made for a request; the PAM module resolves the username to a UID before the request is sent; the presence account guard reads the shadow and faillock records of a logind session owner, never of a payload identity).
4. An `Allow` verdict is single-use, cryptographically bound to a 256-bit random nonce (`request_id`), target UID, service name, and monotonic deadline; it is never cached inside PAM.
5. Any timeout, panic, disconnected socket, missing camera, ambiguous face, invalid model, or internal error degrades silently to password fallback, never to authorization.
6. The daemon asks `logind` to unlock a session (presence auto-unlock, GitHub #323) only after a fresh, single-use `Allow` consensus of the unchanged pipeline for that session owner's UID, obtained after the lock grace period, and only if a `logind` re-check made after that `Allow` still shows the same session bound (local, active, `REMOTE=0`, seat, `CLASS=user`), locked and owned by that UID, and a fresh account check finds the owner neither locked by `pam_faillock` nor expired (account or password); every error, unknown state or timeout leaves the session locked. (Security review 2026-11-10 batch 9, GitHub #486/#570: the lost-mode latch, armed by root or by the session owner's own UID over the daemon socket and cleared only by root, is an additional precondition of both `Auth` and presence — an armed latch refuses every face attempt until cleared; since GitHub #908 it is persistent under `/var/lib/soos/latch` and survives a reboot, arming locks the local seat sessions, and it refuses the tap, security key and remote unlock too, never the ring, intruder alarm, locate or lock.)

---

## 3. System Architecture

```text
PAM Caller (gdm, swaylock, hyprlock, sudo, login)
  │ pam_soos.so — synchronous path, deadline from clamped timeout_ms, zero camera access
  │ connect + AuthAttempt request (UID authoritatively checked by SO_PEERCRED)
  ▼
/run/soos/daemon.sock ── Local UDS ── soos-daemon (root, Tokio)
                                       │
                         CameraManager (exclusive V4L2 owner)
                                       │ latest fresh frame (RAM)
                                       ▼
                         VisionEngine: detect → align → PAD → embedding → match
                                       │
                   Allow / Deny / Unavailable, cryptographically bound to request_id
                                       │
                         EvidenceStore (opt-in: PasswordFailed events and PadFailed vetoes)

Presence auto-unlock (GitHub #323, daemon-internal, no PAM, nothing crosses the socket):
  PresenceWorker (1 s tick) ── zbus, pinned system bus ── systemd-logind (LockedHint, LidClosed)
        │ one bound, locked, enrolled session past its grace; lid/screen gates; account guard
        ▼
  consensus::run_face_consensus (same pipeline, Background priority, yields to PAM)
        │ Allow → fresh logind re-check + fresh account check + kill-switch re-check
        ▼
  Manager.UnlockSession(id)   (any error, unknown state or timeout: session stays locked)
```

The daemon starts as a systemd service before login prompts, loads and validates model checksums, opens the camera, and stabilizes auto-exposure. The PAM module contains only the lightweight IPC client, response interpreter, and C ABI bindings. This separation guarantees that AI model loading, camera reinitialization, or video processing delays cannot block PAM authentication calls beyond the strictly enforced latency budget.

### Request State Matrix

| Daemon Internal State | PAM Module Return | System Effect |
|---|---|---|
| Single face, PAD passed, match score >= threshold, valid context | `Allow` | `PAM_SUCCESS`; PAM stack short-circuits to grant access |
| No face, multiple faces, low score, failed PAD anti-spoof | `Deny` | `PAM_IGNORE`; PAM proceeds silently to password prompt |
| Camera/model/socket offline, timeout exceeded, internal error | `Unavailable` | `PAM_IGNORE`; seamless password fallback |
| Malformed payload, mismatched UID, rate-limit reached | `ProtocolError` | `PAM_IGNORE`; daemon logs security warning |

`Deny` and `Unavailable` are intentionally indistinguishable to the PAM caller, preventing timing or enumeration attacks.

**Multi-frame consensus (GitHub #147).** The `Allow` row is never satisfied by a single capture. The daemon evaluates successive distinct camera captures within the decision budget and feeds them to the zero-I/O `soos_policy::PadAggregator`: `Allow` requires `k = 3` consecutive captures (window `n = 5`) that are live at or above the PAD threshold and match at or above the cosine threshold, and any capture classified as a spoof vetoes `Allow` for the whole request. A request whose budget expires before consensus returns `Unavailable`/`Timeout`.

**Suspend during the consensus (GitHub #532).** A run reads `CLOCK_MONOTONIC` and `CLOCK_BOOTTIME` when it starts, then again at the top of every iteration and after every inference, before the capture is recorded. If the boot clock moved ahead of the monotonic clock by more than `MAX_SUSPEND_GAP_NS` (50 ms), a system suspend happened during the run: it ends as `Pending` and never returns `Allow`, for PAM `Auth` and presence alike (ADR 2026-12-10 "A Face Consensus Interrupted by a System Suspend Never Returns `Allow`").

---

## 4. IPC Architecture (PAM ↔ Daemon)

### Socket Path and Permissions
The runtime directory is provisioned via systemd, not opportunistic daemon `mkdir`:

```ini
# /etc/systemd/system/soos-daemon.service.d/runtime.conf
[Service]
RuntimeDirectory=soos
RuntimeDirectoryMode=0750
RuntimeDirectoryPreserve=yes
UMask=0077
```

The daemon verifies `/run/soos` is owned by `root:soos` (UID 0 and the configured `socket_group`, checked on the opened directory descriptor by `socket::validate_directory_group`), is not world-writable, and is not a symlink, and refuses a `socket_path` that is not a direct child of `socket_dir`; it unlinks its own socket node following `lstat` verification, then binds `/run/soos/daemon.sock` with mode `0660`, owner `root:soos`. Users permitted to use facial verification are added to the system `soos` group.

On every incoming connection, the daemon queries `getsockopt(..., SO_PEERCRED)`:[^unix7]
- `peer.uid == uid` of target identity (or documented rule for root PAM caller).
- Target UID is an authorized local user and owns the active local graphical session. For a root PAM caller (`su`, `sudo`, `sshd`, display manager) the request is tied to the caller's own logind session through the `SO_PEERCRED` PID; that session must belong to the target UID, be active, local (`REMOTE=0`) and seat-attached (`CLASS=user`). Any lookup failure denies face verification (ADR 2026-09-30 "Local Session Binding", GitHub #160).
- Bounded payload size and protocol version verified before deserialization.
- Strict per-UID rate limits and global concurrent connection caps; a reserved share of the
  capacity (`reserved_root_connections`, default 2) is reachable only by `RootPeerOrigin::Root`
  and `RootPeerOrigin::Unknown` peer origins, and a setuid-root PAM host (`sudo`, `su -`,
  `polkit-agent-helper-1`: an euid-0 peer whose real UID is the unprivileged invoker, resolved
  from `/proc/<pid>/status`) is additionally bounded at `ROOT_CONNECTIONS_PER_INVOKER` = 2
  concurrent connections per invoking account, so one unprivileged account can no longer occupy
  the whole capacity, root reserve included, through setuid hosts (security review 2026-11-10
  `PAM-01`, GitHub #558; `Docs/IPC_PROTOCOL.md` §11).

The socket must never be configured as `0666` or use abstract UDS namespace.

### Wire Protocol Framing
The protocol is binary, versioned, and strictly bounded. Postcard serialization is used over `SOCK_STREAM` with a 4-byte big-endian length prefix (max size 4096 bytes).

```text
Request v1:  version | kind=AUTH | request_id[32] | uid_hint:u32 |
             service_len:u8 | service[<=64] | deadline_monotonic_ns:u64
Response v1: version | request_id[32] | verdict:u8 | reason_class:u8 |
             issued_monotonic_ns:u64 | expires_monotonic_ns:u64
Event v1:    version | kind=PASSWORD_FAILED | request_id[32] |
             peer_uid | service[<=64] | timestamp_monotonic_ns:u64
```

### Async Boundaries (Tokio vs. PAM)
- **Privileged Daemon**: Runs Tokio for IPC connection dispatching. Capture runs on the dedicated `soos-v4l-capture` thread; vision inference runs on the Tokio blocking pool (`spawn_blocking`) behind the `InferenceGate` semaphore (`MAX_CONCURRENT_INFERENCES` = 1, `crates/daemon/src/inference.rs`), so Tokio workers, the accept loop and Status requests never block on inference (GitHub #158). Each authentication request computes one `RequestDeadline` (client deadline and outer `connection_timeout`, each minus the 50ms `RESPONSE_WRITE_MARGIN_MS`) and never starts an inference whose measured estimate exceeds the remaining budget (GitHub #159). The presence auto-unlock worker (GitHub #323) shares the same gate at `InferencePriority::Background`: it never waits for the slot (`try_acquire_background`), never starts an inference while an `Auth` request holds an `InteractiveDemandGuard`, and is preempted between captures, so a PAM request waits at most one in-flight presence inference.
- **PAM Module**: **Strictly forbidden from starting Tokio**. Uses `std::os::unix::net::UnixStream`; every blocking PAM operation has an explicit deadline derived from the clamped `timeout_ms` (`DEFAULT_TIMEOUT_MS` = 1000, clamped to 10–5000 ms): connect, request write and verdict read share one cumulative deadline, and the `event=password-failed` notification uses its own `timeout_ms=20`. Immediately closes socket after response. Packaged console/sudo stacks rely on the module default (ADR 2026-09-30 "PAM Deadline Derived From Clamped `timeout_ms`"); GDM uses `timeout_ms=2500` only when `soos-admin gdm enable` inserts the managed block; when the delegated stack already carries a primary soos rule, GDM uses that rule's deadline (module default 1000 ms), ADR 2026-10-05 "GDM Reuses a Shared Primary soos Rule".

---

## 5. PAM Module Implementation & Universal Stack

### Crate and ABI
The module compiles to a `cdylib` (`pam_soos.so`).
- **Implemented** (matrix PA11): the module implements the `pam-bindings` 0.3.0 `PamHooks` trait (`PamHandle`); every entry point is wrapped in `catch_unwind`, caught panics are logged to syslog, and every error, timeout or panic returns `PAM_IGNORE`. The synchronous IPC client (`crates/pam/src/ipc.rs`) talks to `soos-daemon`.

```rust
// Conceptual authentication flow
match ipc_auth(uid, service, deadline) {
    Ok(Allow { request_id, .. }) => PAM_SUCCESS,
    Ok(Deny | Unavailable | ProtocolError) | Err(_) => PAM_IGNORE,
}
```

### Universal PAM Stack Ordering

```pam
# Placed AFTER the pre-credential gates (e.g. pam_faillock.so preauth), BEFORE the password module.
auth  [success=done default=ignore]  pam_soos.so

# The distribution's password module, unchanged (its success jump widened by one, so a
# correct password still lands where it did: pam_env, pam_faillock.so authsucc, later factors).

# Reached only if the password module fails. Zero secrets accessed.
auth  optional                       pam_soos.so event=password-failed timeout_ms=20

# The distribution's failure accounting and final rules, unchanged
# (e.g. auth [default=die] pam_faillock.so authfail, auth requisite pam_deny.so).
```

This is the ordering, not a template: only the two `pam_soos.so` lines are added, the control of
the primary rule is per distribution (below), and the verbatim per-distribution stacks are in
`Docs/DISTRIBUTION_DEPLOYMENT.md` §2–§5.

**Arch Linux only** (ADR 2026-10-02 "Arch Face Match Runs the Stock Success Path", GitHub #318):
the primary rule of `packaging/pam/arch/system-auth` is `auth  [success=4 default=ignore]  pam_soos.so`.
On a face match it jumps onto the stock pambase success path (`pam_permit.so`, `pam_env.so`,
`pam_faillock.so authsucc`) so the faillock tally is reset as after a correct password; a locked
account still fails at `pam_faillock.so preauth`, which runs first. Fedora/RHEL and GDM keep
`success=done`; Debian/Ubuntu declares `[success=end default=ignore]` (ADR 2026-12-02 "The Debian
Face Rule Jumps Onto the Generated Success Block", GitHub #574), the symbolic end-of-profile
marker `pam-auth-update` rewrites into a numeric jump onto the generated success block, so the
face and password paths land on the same rule and the caller's rules after `@include
common-auth` run on both.

### Distribution Adaptation Guidelines

| Family | Primary Auth File | Integration Strategy |
|---|---|---|
| Debian / Ubuntu | `/etc/pam.d/common-auth` | Managed via `pam-auth-update` profile; preserves `pam_unix` and the lines of the other profiles (the stock `common-auth` has no `pam_faillock`). |
| RHEL / Fedora | `/etc/pam.d/system-auth` | Managed via custom `authselect` profile; avoid direct manual edits. |
| Arch Linux | `/etc/pam.d/system-auth` | Inserted into include chain; preserve `.pacnew` files during system updates. |
| openSUSE | `/etc/pam.d/common-auth` | Managed via `pam-config`; inspect resulting stack before deployment. |

**GDM (`/etc/pam.d/gdm-password`)**: when the auth stack it delegates to already reaches a
primary `pam_soos.so` rule (packaged Arch `system-auth`, Debian `common-auth` with the soos
profile, Fedora `custom/soos`), `soos-admin gdm enable` writes nothing and removes a managed
block left by an earlier release; GDM authenticates through that shared rule (one daemon
request per attempt, the rule's deadline) and `gdm status` reports it in `shared_stack`.
Otherwise `gdm enable` inserts `auth  [success=done default=ignore]  pam_soos.so timeout_ms=2500`
inside a marked block placed before the first credential or shared-stack rule, after every
in-file `pam_nologin`, `pam_succeed_if`, `pam_shells` and `pam_faillock preauth` rule, with the
gates of a delegated stack that run before its credential module copied in front of it (ADR
2026-09-30 "GDM PAM Stack Placement", amended by ADR 2026-10-05;
`Docs/DISTRIBUTION_DEPLOYMENT.md` section 2.1). Since GitHub #333, `enable` and `status` agree
(a successful `enable` always reports `installed: true`; a pre-anchor jump past the delegation
makes both fail closed), a shared `[success=N]` rule counts only when its jump lands on an auth
rule of its own stack file, the analysis opens at most `MAX_PAM_STACK_READS` = 32 stack files,
and `gdm enable` reads `gdm-password` through one `O_NOFOLLOW` descriptor and re-checks it
before the atomic rename, like `gdm restore`. Because `done` ends the whole stack (callers of an
`include` included), `gdm enable` refuses to insert the block when the password path still runs
an enforcing auth rule after the anchor (a second factor after `@include common-auth`), and
`soos-admin pam check` reports the same skip for every service, including the Debian shared
`common-auth` rule (GitHub #574, ADR 2026-11-20). `gdm disable`/`status` use only the flags the
module reads for the service of `--pam-file` (GitHub #581).

Before deployment, always maintain an active root rescue shell, verify fallback to password in a VM, and test screensavers (`swaylock`, `hyprlock`), TTY, SSH, and `sudo`.

---

## 6. Warm Camera Streaming & Low Latency

The daemon exclusively controls the camera by stable hardware ID (`/dev/v4l/by-id/...`), using `v4l` 0.14 MMAP streaming.[^v4l]

```text
CameraManager thread (blocking): dequeue MMAP -> timestamp CLOCK_MONOTONIC
 -> convert/scale -> ArcSwap<LatestFrame> -> requeue MMAP buffer immediately
                                            |
                              PAM request reads RAM snapshot
                              (age <= 100-150ms), never touches camera
```

- Discard first 15–30 frames upon camera initialization for auto-exposure stabilization.
- Fall back to 5 FPS after 60s of inactivity; close camera only upon explicit user policy.
- Handle `ENODEV`, `EIO`, `EBUSY` with bounded exponential backoff and seamless `Unavailable` response; never hang the IPC listener.

---

## 7. Local Vision Pipeline & Latency Budget (150ms Target)

### Models & Verification Pipeline

The soos vision pipeline uses a **3-model architecture** (manifest version 2.0.0), with SCRFD unifying face detection and landmark regression into a single model:

1. **Face Detection + Landmarks**: SCRFD 500M KPS ONNX (~2.4 MB, MIT) → bounding boxes with confidence scores AND 5-point facial keypoints directly, via multi-stride (8/16/32) distance-to-border box decoding. BGR 640×640 input with letterbox padding and `(pixel - 127.5) / 128.0` normalization. Eliminates the separate landmark model of the legacy pipeline.
2. **Presentation Attack Detection (PAD)**: MiniFASNetV2 ONNX (~1.8 MB, Apache-2.0) → `[PrintPhoto, Live, ScreenReplay]` 3-class liveness scores. Receives an **80×80 BGR** crop of the 2.7× expanded bounding box (wider context than the aligned face), built with the upstream Silent-Face-Anti-Spoofing window geometry and `INTER_LINEAR` half-pixel resize (`crop_pad_context`, GitHub #213), fed as raw `[0, 255]` float values exactly like upstream `to_tensor` (no division by 255, ADR 2026-10-01 "PAD Input Range Matches Upstream (0-255)"). The pipeline can fuse additional scale/model members by mean live probability (GitHub #212); the 4.0× MiniFASNetV1SE is attested in `models/optional_models.toml` but disabled until calibrated. Live class index 1 = `DEFAULT_MINIFASNET_LIVE_CLASS_INDEX` (single source of truth in `crates/inference-ort/src/pad.rs`; never overridden in production, see ADR 2026-09-29 and GitHub #146). The model is RGB-trained, so only colour cameras are used: the capture supervisor refuses any other node and a picture without colour is refused before this step (`VisionError::NoColour`, ADR 2026-12-26 "Colour Cameras Only Until Infrared Is Proven"). In a developer build that allows infrared, `PixelFormat::Grey` (IR) frames never take the colour path; they pass a fail-closed IR exposure/contrast/texture gate and a stricter, uncalibrated liveness threshold (`DEFAULT_IR_PAD_THRESHOLD = 0.95`, never looser than `pad_threshold`), see ADR 2026-09-30 and GitHub #169.
3. **Feature Extraction**: OpenCV Zoo **SFace 2021dec** ONNX (MobileFaceNet backbone, SFace loss, 9.7 M parameters, 38.7 MB, Apache-2.0 model file, training data undocumented — owner-accepted risk; manifest id `sface_2021dec`, owner decision 2026-10-01, GitHub #278) → **128D** embedding vector, L2-normalized by the extractor. Graph input `data` is **NCHW** `[1, 3, 112, 112]` (manifest `input_layout = "NCHW"`); it receives the standard **112×112** aligned face crop produced by affine alignment from the 5-point landmarks (the same template as OpenCV `FaceRecognizerSF`), fed as R, G, B planes of raw `[0, 255]` values; the graph applies `(x - 127.5) / 128` itself. Templates are bound to the model id **and** the vector length: a template of the retired ArcFace ResNet34 (`arcface_w600k_mbf`, 512D, now attested only in `models/retired_models.toml`) is refused with `Unavailable` (password fallback) until the user re-enrolls.
4. **Matching**: Cosine similarity (`cosine = dot(a, b)` for L2-normalized vectors). Authorized only if score ≥ calibrated threshold and a single face is verified with PAD passed.

Every model file is tracked in `models/manifest.toml` v2.0.0 with license, source URL, SHA-256 checksum, and tensor shape specifications. `ModelRegistry` enforces both: the SHA-256 before the ONNX Runtime session is built, and the declared input/output shapes (`input_shape`, `input_layout`, `output_shapes`; symbolic graph dims are wildcards) before the session is used.

### 150ms Latency Budget (p95 Target)

| Segment | Budget (p95) |
|---|---:|
| IPC dispatch and RAM snapshot | 5 ms |
| Color conversion & SCRFD face detection + landmarks (640×640 BGR, letterbox) | 40 ms |
| 2.7× bbox expansion + crop-resize to 80×80 + MiniFASNetV2 PAD | 30 ms |
| Affine alignment (112×112) + SFace embedding (128D) | 30 ms (target; embedding alone measured p50 9.8 ms / p95 11.0 ms, see below) |
| OS scheduler margin | 20 ms |
| Cosine matching + policy verdict | 5 ms |
| **Total Decision Budget** | **<= 150 ms** |

Measured on the attested embedding model (GitHub #191,
`embedding_real_model_tests::test_real_embedding_latency_report`, one ORT intra-op thread,
development host): one 112×112 SFace embedding takes p50 9.8 ms, p95 11.0 ms (the retired
ArcFace ResNet34 took p50 127.5 ms, p95 170.9 ms). The bounds actually enforced are the daemon's
`DECISION_BUDGET_MS = 900` per request and its EMA inference admission estimate
(`MAX_INFERENCE_ESTIMATE_MS = 1000`). The model replacement is recorded in ADR 2026-10-01
"SFace Embedding Model Replaces ArcFace ResNet34".

**Presence intent gesture (GitHub #680, opt-in, not on the PAM path).** With `[presence]
presence_intent = "double_blink"` a presence scan that the PAD consensus allowed runs one more
bounded burst (`INTENT_BURST_BUDGET_MS = 3090 ms`: the 3 s gesture window, one inference and one frame
poll) in which every frame takes the whole pipeline above plus an eye-state read on the 112×112
aligned crop, so a confirmed presence unlock takes up to about 3.1 s longer, and the presence reveal
floor and post-scan hold grow by the same amount. The eye-state model is a fourth model of 1 to
4 MB (owner decision 2026-12-12): Google's MediaPipe Face Landmarker v2 bundle (3.76 MB, Apache-2.0),
attested in `models/optional_models.toml` and converted in memory to two pinned ONNX graphs by
`soos-tflite-onnx` (ADR 2026-12-19 "Eye-State Model for the Double-Blink Intent Signal"). One
eye-state read (Face Mesh V2 then Blendshape V2) took about 7 ms on the development laptop. The daemon
builds the backend only when the gesture is configured and the deployed manifest attests the
bundle; otherwise the gesture fails closed (ADR 2026-12-19 "Double-Blink Eye-State Backend Wired
Into `soos-daemon`"). Loading it costs one extra hash of the 3.76 MB bundle, its in-memory
conversion and two session builds at daemon start, off the async threads. The PAM decision budget above is unchanged.

---

## 8. Cargo Monorepo Structure

```text
soos/
├── Cargo.toml                    # workspace resolver="2"
├── Cargo.lock                    # audited and committed
├── rust-toolchain.toml
├── deny.toml                     # cargo-deny rules (licenses, bans, advisories)
├── crates/
│   ├── protocol/                 # bounded schemas, codec v1, fuzz tests
│   ├── policy/                   # authorization, rate-limiting, pure logic
│   ├── pam/                      # cdylib pam_soos.so, synchronous std-only IPC
│   ├── daemon/                   # root binary, Tokio, supervisor
│   ├── activity/                 # soos-activity pure in-memory history of the locks and unlocks of one session (std only; ADR 2026-12-26, GitHub #921)
│   ├── admission/                # soos-admission Tokio-free admission logic of soos-daemon: session policy, peer origin, subuid, limits, event gate, last yes of each account (ADR 2026-12-12, GitHub #671)
│   ├── presence-core/            # soos-presence-core Tokio-free presence state of soos-daemon: config, lock tracker, account guard, display gate (ADR 2026-12-12, GitHub #671)
│   ├── camera-v4l/               # V4L2 MMAP capture, mock-camera feature
│   ├── frame/                    # soos-frame pure Frame/PixelFormat/SensorType (portable)
│   ├── intent/                   # soos-intent pure deliberate-gesture machine of the presence intent signal (std only, ADR 2026-12-12)
│   ├── tflite-onnx/              # soos-tflite-onnx pure bounded in-memory TFLite to ONNX converter of the MediaPipe eye-state bundle (std only, no dependency, ADR 2026-12-19)
│   ├── sonar/                    # soos-sonar pure DSP of the experimental opt-in ultrasonic sonar presence sensing (std only, no I/O; only soos-sonar-helper depends on it; its verdicts never unlock; ADR 2026-12-19, GitHub #819)
│   ├── sonar-helper/             # soos-sonar-helper user-level audio helper of the sonar (user unit, off by default): internal-speaker rule, fixed-path pw-cat streams pinned to the built-in device, self-test and calibration, wiped buffers, no audio on disk or in logs (ADR 2026-12-19, GitHub #819 PR 2)
│   ├── vision/                   # preprocessing, alignment, cosine similarity, preview frames of the daemon
│   ├── inference-ort/            # isolated ONNX Runtime CPU bindings
│   ├── biometric-store/          # encrypted embeddings at rest
│   ├── evidence-store/           # intrusion evidence storage
│   ├── enrollment-cli/           # root enrollment CLI
│   ├── admin-cli/                # non-biometric status diagnostic CLI
│   ├── gui/                      # soos-gui package: the desktop app (eframe), program `soos`; `soos-gui` is a deprecated alias link (GitHub #832)
│   ├── gui-onboarding/           # soos-gui-onboarding what the desktop app reads and changes on this PC, without drawing: features, service state, administrator actions, settings and preferences (no egui; only soos-gui depends on it; GitHub #920)
│   ├── settings/                 # soos-settings pure catalogue of the Settings page of the desktop app: rows, words, ranges, needs, what goes off together, reading of the settings files' text (no I/O; GitHub #920)
│   ├── brand-reveal/             # soos-brand-reveal pure timeline and geometry of the GUI start-up brand reveal (ADR 2026-12-07)
│   ├── scene/                    # soos-scene pure drawings of the desktop interface: cascade, glass, opening, organ pipes, score relief, avatar head (ADR 2026-12-25, GitHub #920)
│   ├── remote/                   # soos-remote user-level lock status, remote lock and opt-in unlock companion (§13)
│   ├── web-crypto/               # soos-web-crypto pure WebAuthn verification, Web Push crypto and CSPRNG seam of soos-remote (ADR 2026-12-12, GitHub #671)
│   ├── preview-jpeg/             # soos-preview-jpeg pure JPEG path of the soos-remote live camera view (ADR 2026-12-12, GitHub #671)
│   ├── companion-http/           # soos-companion-http bounded HTTP/1.1 head parser, body reader and response encoders of soos-remote (ADR 2026-12-12, GitHub #671)
│   ├── power-supply/             # soos-power-supply bounded read-only power-supply class reader of the soos-remote battery level (ADR 2026-12-12, GitHub #671)
│   ├── companion-state/          # soos-companion-state owner-checked state files of soos-remote: bounded reads, atomic writes under a lock (ADR 2026-12-12, GitHub #671)
│   ├── companion-credentials/    # soos-companion-credentials owner credentials of soos-remote: passkey store file, passkey-set baseline watch, enrolment code file, web sessions (ADR 2026-12-17, GitHub #671)
│   ├── companion-identity/       # soos-companion-identity request identity of soos-remote: host, identity and Funnel classification checks, Tailscale login, WebAuthn challenge store (ADR 2026-12-19, GitHub #671)
│   ├── companion-audit/          # soos-companion-audit fixed-text audit lines of soos-remote: static callsites, target soos_remote::audit (ADR 2026-12-19, GitHub #671)
│   ├── password-alerts/          # soos-password-alerts failed-password alerts of soos-remote: journal parser and classifier, correlation, bounded history, acknowledgement file (ADR 2026-12-12, GitHub #671)
│   ├── push-core/                # soos-push-core Tokio-free Web Push domain of soos-remote: subscription store, coalescing scheduler, payloads and notices, transport seam, view types, offline history (ADR 2026-12-12, GitHub #671)
│   ├── ring/                     # soos-ring find-my-PC ring: alarm tone, audio-sink supervisor, restore guarantee (§13, ADR 2026-12-03)
│   ├── intruder/                 # soos-intruder intruder alarm: pure machine, armed-state file codec, strobe timing (§13, ADR 2026-12-10)
│   ├── lights/                   # soos-lights intruder alarm lights: blocking OpenRGB SDK client on loopback, strobe drivers, restore record (ADR 2026-12-12)
│   ├── kbd-backlight/            # soos-kbd-backlight UPower keyboard backlight client of soos-lights: blocking D-Bus subset on the pinned system bus (ADR 2026-12-13, GitHub #743 Part 5)
│   ├── locate/                   # soos-locate on-request position of the PC: redacted fix, gate, GeoClue2 adapter (ADR 2026-12-12, GitHub #679)
│   ├── locate-types/             # soos-locate-types pure, I/O-free locate mode, error and outcome enums, re-exported by soos-locate (ADR 2026-12-19, GitHub #671)
│   ├── proximity/                # soos-proximity BLE proximity token logic, std only: machine, gate decision, walk-away timer; used by soos-daemon and soos-admin-cli (ADR 2026-12-12 "BLE Proximity Token Foundation", "Proximity Gate and Walk-Away Lock")
│   ├── hwkey/                    # soos-hwkey pure physical security key logic: store rules, challenges, ES256 assertion verification, plain-stick pad, mode decision, lock on removal; used by soos-hwkey-adapter and soos-admin-cli (ADR 2026-12-12 "Physical Security Key Unlock (FIDO2) and Lock on Removal")
│   ├── hwkey-adapter/            # soos-hwkey-adapter authenticator seam and mock, CTAPHID framing and poll-bounded hidraw transport, CTAP2 CBOR, PIN/UV auth protocols, enrolment, FIDO hidraw discovery, removal monitor, 0600 credential store file; pure Rust, no libfido2; used by soos-admin-cli and soos-daemon (lock on removal only) (same ADR and ADR 2026-12-12 "Physical Security Key Transport and Enrolment", GitHub #817)
│   ├── ctap-pin/                 # soos-ctap-pin pure platform side of the CTAP2 PIN/UV auth protocols 1 and 2 (P-256 ECDH, HKDF/HMAC-SHA-256, AES-256-CBC), no I/O, no randomness; used by soos-hwkey-adapter and soos-pam (the PIN blind relay) (ADR 2026-12-12 "Physical Security Key PIN Blind Relay and Unlock Modes", GitHub #817)
│   ├── bluez-pairing/            # soos-bluez-pairing BlueZ bonding client of soos-admin proximity pair | unpair: pinned bus, bounded calls, one-shot DisplayYesNo agent (ADR 2026-12-12 "Proximity Pairing, Calibration and the Phone Contract")
│   ├── push-protocol/            # soos-push-protocol pure push wire contract (§13)
│   ├── push-sender/              # soos-push-sender sandboxed outbound Web Push user service (§13)
│   ├── lockstatus/               # soos-lockstatus user-level lock-screen scan-state bridge (ADR 2026-10-15)
│   ├── lock-widget/              # soos-lock-widget swaylock-plugin layer-shell scan widget (ADR 2026-10-15)
│   ├── lock-eyes/                # soos-lock-eyes opt-in setting of the lock-screen eyes companion: codec, owner-checked read, atomic write (ADR 2026-12-14, GitHub #840), and the design of the GNOME lock screen (GitHub #924)
│   ├── setup-tui/                # soos-setup-tui setup wizard engine and the soos-setup driver of scripts/setup.sh (ADR 2026-12-12, GitHub #707)
│   └── cli/                      # soos-cli terminal entry point: small menu, `admin`/`enroll` forwarded unchanged to the sibling soos-admin/soos-enroll (ADR 2026-12-18, GitHub #832)
├── models/
│   ├── manifest.toml             # model IDs, licenses, SHA-256 checksums
│   └── README.md
├── packaging/
├── tests/
│   ├── invariants/               # architectural security invariants (soos-invariants)
│   ├── fixtures/                 # soos-test-fixtures: synthetic frames, PAD presentations, ONNX graphs
│   ├── docker/                   # ephemeral Docker PAM matrix (pam_test_runner)
│   ├── distro/                   # per-distribution package validation
│   ├── browser/                  # dev-only Playwright bench of the soos-remote web app
│   └── physical/                 # real-hardware validation suite
└── AI/                           # AI development guidelines and walkthroughs
```

`#![forbid(unsafe_code)]` is strictly enforced in all business crates; the authoritative list is the invariant test `test_business_crates_forbid_unsafe_code` in `tests/invariants/src/lib.rs` (`protocol`, `policy`, `vision`, `inference-ort`, `biometric-store`, `evidence-store`, `enrollment-cli`, `admin-cli`, `gui`, `remote`, `web-crypto`, `preview-jpeg`, `companion-http`, `power-supply`, `admission`, `companion-state`, `password-alerts`, `presence-core`, `push-core`, `companion-credentials`, `companion-identity`, `companion-audit`, `locate-types`, `activity`, `push-protocol`, `push-sender`, `frame`). The portable subset shared with the macOS crates `crates/macos-*` of this repository (ADR 2026-12-01 "macOS Port in This Repository", isolation rules MSR1–MSR4) is guarded by `tests/invariants/src/portable_crates_contract.rs` (ADR 2026-10-13, `Docs/MACOS_PORT.md`). The adapter crates `pam` and `camera-v4l` confine documented `unsafe`. The root daemon library denies `unsafe_code` at its root with one named exception, `crates/daemon/src/mlock.rs` (the `mlock`/`munlock` of a caller's slice, whose `libc` and `nix` wrappers are both `unsafe`; `mlockall` uses the safe `nix` wrapper), pinned by `tests/invariants/src/daemon_unsafe_contract.rs` (GitHub #647).

---

## 9. Privacy, Persistence, and Anti-Intrusion

- **Biometric Templates**: Stored encrypted at `/var/lib/soos/biometrics/<uid>.cbor.enc` (mode `0600`, owned by `root:root`). Raw enrollment frames are securely deleted immediately after vector extraction.
- **Evidence Snapshots**: Stored encrypted under `/var/lib/soos/evidence/YYYY-MM-DD/<uuid>.frame.enc` (camera frames) or `<uuid>.opaque.enc` (opaque payloads) (mode `0600`, owned by `root:root`) with automatic 7-day retention rotation. Legacy `<uuid>.webp.enc` files from older releases are still counted and purged. Strictly opt-in.

---

## 10. Daemon Hardening & Operational Security

### Systemd Sandboxing

```ini
[Service]
User=root
Group=soos
ExecStart=/usr/libexec/soos/soos-daemon
Restart=on-failure
RestartSec=2
UMask=0077
RuntimeDirectory=soos
RuntimeDirectoryMode=0750
RuntimeDirectoryPreserve=yes
StateDirectory=soos
StateDirectoryMode=0755
NoNewPrivileges=yes
PrivateTmp=yes
ProtectHome=yes
ProtectSystem=strict
ReadWritePaths=/var/lib/soos /run/soos
DevicePolicy=closed
DeviceAllow=char-video4linux rw
# Opt-in TPM2 sealing of the store keys (GitHub #501)
DeviceAllow=/dev/tpmrm0 rw
RestrictAddressFamilies=AF_UNIX
LockPersonality=yes
MemoryDenyWriteExecute=yes
RestrictSUIDSGID=yes
SystemCallArchitectures=native
```

### Memory Hygiene
- **Implemented**: The IPC `Response` struct implements manual `zeroize::Zeroize` and `Drop` to clear nonces and reset verdicts to `Deny` / `InternalError` upon deallocation.
- **Implemented** (matrix H1, VZF1–VZF3): key material, decrypted biometric vectors, raw camera frames, intermediate RGB crops and inference input tensors are held in zeroizing wrappers (`Zeroizing<T>` or manual `Zeroize` + `Drop`) and wiped on drop and on early error exits; see `Docs/MEMORY_PROTECTION_AND_SWAP.md`.

---

## 11. Acceptance Criteria & Implementation Phases

1. **Foundations**: Workspace, protocol v1, skeleton daemon, fail-closed PAM returning `PAM_IGNORE`, invariant tests.
2. **Hardened IPC**: Systemd socket, `SO_PEERCRED`, bounded codec, timeouts, fuzzing.
3. **Camera Pipeline**: Warm V4L2 MMAP streaming, latest frame atomic buffer, hotplug resilience.
4. **Vision Engine**: Verified model manifests, pre-processing golden tests, calibrated cosine threshold.
5. **PAM Validation**: Dockerized PAM matrix (`tests/docker/test_suite.sh`, `pam_test_runner`) across the failure/success cases.
6. **Evidence & Storage**: Encryption at rest, retention rotation, atomic writes.
7. **PAD & Production**: Presentation attack testing, external security review.

---

## 12. Frequent Pitfalls to Avoid

- Directly modifying `/etc/pam.d/system-auth` on an `authselect`-managed distribution.
- Placing facial authentication before `pam_faillock` preauth, bypassing account lockout.
- Using `sufficient` without checking previous stack failures.
- Transmitting biometric embeddings across the IPC socket, or writing frames or embeddings to logs. Camera frames leave the daemon only through the authorized diagnostic preview stream (`RequestKind::PreviewFrame`: root peer or explicit `[preview]` opt-in, active session, rate limited — see ADR 2026-09-29 and walkthrough 81); never through PAM.
- Assuming `/dev/video0` index is static or shareable across processes.
- Downloading unverified ONNX weights at runtime without manifest hash checks.
- Promising presentation attack security without active or dedicated PAD validation.

---

## 13. Remote Companion (`soos-remote`, GitHub #339)

A **user-level** companion that shows the owner's phone the real-time lock status of the desktop
session, offers a remote **lock** and, only when `allow_unlock = true`, a remote **unlock**
(ADR 2026-10-05 "Remote Companion `soos-remote`", ADR 2026-10-06 "Remote Unlock in
`soos-remote`", ADR 2026-10-06 "Tailscale Funnel Access and In-House Passkey Authentication for
`soos-remote`"; operator reference `Docs/REMOTE_COMPANION.md`). Every unlock needs a fresh
WebAuthn passkey assertion with user verification, and the service can be reachable from the
internet through Tailscale Funnel (port 443, behind a passkey login): `allow_funnel` is off in
code and on in the `remote.toml` written by `scripts/setup.sh`, and the public address exists only
once the owner runs the printed `tailscale funnel` command; the manual install stays
tailnet-only. No crate depends on it; its only soos dependency is
`soos-protocol`, used by the opt-in live camera view (below); `pam_soos.so` and the IPC wire
format are untouched.

**Live camera view (opt-in, GitHub #345, ADR 2026-10-07 "Live Camera View in `soos-remote`
Through the Daemon Preview Channel", `Docs/REMOTE_COMPANION.md` §2f).** The phone can watch the
PC camera live without a second camera owner: `soos-remote` asks `soos-daemon` for its latest
frame over `/run/soos/daemon.sock` with `RequestKind::PreviewFrame` (one daemon connection at
most), converts Grey/YUYV/RGB24 frames (no image decoder) and encodes them to baseline JPEG in
pure Rust (`jpeg-encoder`), and streams them as `soosframe` multipart parts (served as
`application/octet-stream`, see the ADR transport amendment) that the page reads
with `fetch` + `ReadableStream` into a canvas (CSP unchanged). Double opt-in, fail closed: the
daemon needs `[preview] enabled`, the UID in `allowed_uids`, `[preview] remote_view = true` (the
companion is recognised by its `soos-remote.service` cgroup, an administrative opt-in, not a
security boundary) and an active local seat session of the UID (now required for every
unprivileged preview peer, GUI included); the companion needs `camera_view = true` (and
`camera_view_funnel = true` over Funnel). Every view needs a fresh UV passkey assertion of
purpose `CameraView`, yields a single-use 256-bit stream token valid 10 s, and is bounded (one
global view, ≤ 300 s, default 120 s, ≤ 10 fps, ≤ 640x480, no cooldown between views since
2026-10-07). No recording: frames
and JPEG buffers stay in memory, the companion's own buffers are zeroized, nothing is written to
disk, logged or pushed; a view sends no push notification (removed at the owner's request on
2026-10-07; the audit lines and the camera LED are the awareness signals). PAM `Auth` latency is unchanged
(the cgroup is read only for `PreviewFrame`); a view holds one of the UID's
`max_connections_per_uid` daemon connections, and one auth-reserved connection per unprivileged
UID still admits a lock-screen face `Auth` whose whole first request arrives within 200 ms
(ADR 2026-10-12 "soos-remote Security Hardening"). Since that ADR an unprivileged preview peer
must also run in its own local seat session, or under its own user manager while the UID owns
no remote session, and the daemon converts MJPEG, NV12 and frames beyond 640x480 into
Grey/RGB24 within 640x480 for the companion origin only.

| Aspect | Decision |
|---|---|
| Process | `systemctl --user` service of the session owner; `check_not_root` refuses uid 0 or euid 0 at start (exit 78, `RestartPreventExitStatus=78`). No polkit rule: the session owner may call `Manager.LockSession` and `Manager.UnlockSession` on their own session. |
| Transport | One `0600` Unix socket in a `0700` directory under `$XDG_RUNTIME_DIR`, proxied by `tailscale serve --bg unix:<path>` and, only when `allow_funnel = true`, published by the owner with `tailscale funnel --bg unix:<path>` on port 443 (same `*.ts.net` name and certificate); no network socket at all in `soos-remote` (`RestrictAddressFamilies=AF_UNIX AF_NETLINK`, invariant RMC-S2/S5; `AF_NETLINK` only for the `getifaddrs` of the self-origin check, never an IP family, ADR 2026-12-22, GitHub #898, RSO8). |
| Push sender (off by default in code; on with `scripts/setup.sh`) | `soos-push-sender` (crates `push-sender`, `push-protocol`): the only network-capable component of the companion, a separate sandboxed system service, one socket-activated instance per desktop user (`soos-push-sender@<uid>.socket` on `/run/soos-push/<uid>/push.sock`, owned by `<uid>`, `0600`; `soos-push-sender@<uid>.service` with `DynamicUser=yes`, no capability, only the peer whose `SO_PEERCRED` uid is `<uid>` served; ADR 2026-10-23 "Push Sender as a Sandboxed System Service", which replaced the user unit that Ubuntu 23.10+ refuses with `226/NAMESPACE`) (`AF_UNIX AF_INET AF_INET6`, `/home`, `/root`, `/run` and the system logs hidden; it refuses to start, exit 78, when it does not detect that sandbox, ADR 2026-10-12); it holds no key and makes one outbound HTTPS `POST` per request to `web.push.apple.com`, `fcm.googleapis.com` or `updates.push.services.mozilla.com`, after refusing any non-public resolved address (ADR 2026-10-06 "Web Push Notifications for Failed-Password Alerts Through a Separate Sender Unit", matrix RMC60–RMC74, walkthrough 189). |
| Request classes | Exactly one allowed `Tailscale-User-Login` and no Funnel marker ⇒ tailnet caller; exactly one `Tailscale-Funnel-Request: ?1` and no identity, with `allow_funnel = true` ⇒ Funnel caller (effective host must equal `rp_id`, else `421`); both, neither, repeated or another value ⇒ `403`. Never derived from `Host`, `X-Forwarded-Host` or `X-Forwarded-For`; `tailscaled` deletes client copies of both headers (verified in the 1.102.4 source). |
| Passkeys | In-house WebAuthn (pure Rust: RustCrypto `p256` ECDSA, `ciborium`, `sha2`, `getrandom`, `base64ct`, `subtle`; no OpenSSL, no `webauthn-rs`): RP ID `rp_id` (full node host), origin exactly `https://<rp_id>`, ES256 only, attestation `none` only, UV required on every ceremony, discoverable credentials; `allowCredentials` only on the authenticated unlock and camera ceremonies (`allow_credentials` of their options; sign-in names no credential); platform attachment and `client-device` hint at registration; stored transports (≤ 6 WebAuthn names, ADR 2026-10-12); `userHandle` required, `signCount` `0/0` accepted. Challenges 32 random bytes, single use, purpose/class/binding scoped, 120 s. Store `remote-passkeys.json` (`0600`, owner-checked, `O_NOFOLLOW`, ≤ 16 KiB, ≤ 4 passkeys, `flock`, atomic rename). Registration only from the tailnet with an allowed identity **and** a local one-time code (`soos-remote enroll-code`: 50 bits, 5 min, single use, 3 attempts). |
| Funnel access | Without a web session a Funnel caller reaches only the page, its assets, `GET /api/auth/state`, the login ceremony and logout; status, events, lock and unlock ⇒ `403 login_required`; registration ⇒ `403`. A passkey login sets `__Host-soos_session` (`Secure; HttpOnly; SameSite=Strict`), stored only as SHA-256 in memory, ≤ 4 sessions, 15 min idle, 8 h absolute, revoked with its passkey. The tailnet path keeps one-tap status and lock. |
| Identity (tailnet class) | Exactly one `Tailscale-User-Login` header in the non-empty `allowed_logins` allowlist, else `403`; trusted only because `tailscaled` strips client copies and only `tailscaled` and the owner can open the socket. The **effective host** (`X-Forwarded-Host` as set by `tailscale serve`, otherwise `Host`; `Host` is not inspected when `X-Forwarded-Host` is present) must be an allowed `*.ts.net` name, and a proxied request must carry exactly one `X-Forwarded-Proto: https` (`421` otherwise; D5a′, verified with Tailscale 1.102.4 on 2026-10-06); `POST /api/lock` needs `X-Soos-Action: lock` plus same-origin `Sec-Fetch-Site`/`Origin` (compared with the effective host). |
| Status | logind `LockedHint` / `IdleHint` / `IdleSinceHint` / `Active` of the owner's local seat `user` session (`Remote == false`, non-empty seat; active first, then the shortest id, then the greatest same-length id), read with fresh `Properties.GetAll` calls over the pinned system bus (same rules as the presence worker: `zbus::connection::Builder::address(SYSTEM_BUS_ADDRESS)`, no proxy, no cache, no signal stream, bounded calls). Server-Sent Events; the poller runs only while a stream is open; with `unlock_history = true` (off by default, GitHub #921, ADR 2026-12-26 "`soos-remote` Reads the Lock Every Five Seconds When the Owner Asks for a History", ACT12–ACT19, ACT24, ACT25) one more task reads the lock every 5 s, stream or not, and keeps the last 24 h in memory for `GET /api/activity`, the one read that needs a web session on the tailnet too; a logind failure is `unavailable`, never `unlocked`; readings carry a monotonic `seq` reserved when the read starts. |
| Lock | `Manager.LockSession(id)` on a fresh snapshot, one per 2 s; success is confirmed through `LockedHint`, not assumed. |
| Unlock (off by default in code; `scripts/setup.sh` asks, off with `--yes` unless `--remote-unlock on`, GitHub #480) | `allow_unlock = true` in `remote.toml` (default `false`, else `403 unlock_disabled` without a logind call); `POST /api/unlock` with `X-Soos-Action: unlock` and the lock's CSRF rules **and a fresh `unlock`-purpose passkey assertion with user verification on every path** (`403 passkey_required` / `passkey_rejected` / `passkeys_not_configured` otherwise; a Funnel unlock also needs a web session); refused with `403 key_required` while the daemon's `[hwkey] mode` requires the security key (`key_only`, `key_and_face`; asked with `RequestKind::RemoteUnlockPermit` right before the call, no answer `503`; GitHub #817, owner decision of 2026-12-19); `Manager.UnlockSession(id)` on a fresh snapshot of the same selected session, one per 2 s (independent of the lock), 2 s flow bound, one `info` audit line without identity. No automatic re-lock (owner decision D-F, accepted risk in the ADR). The crate names `UnlockSession` exactly once and never `Unlock`, `SetLockedHint` or a session-ending method (RMC-S3 as amended). |
| Bounds | 16 connections, 4 streams, 8 KiB head, 32 headers, 256-byte path, 5 s head deadline, 2 s write deadline, 1.5 s snapshot, 2 s lock flow, 2 s unlock flow, 15 s keep-alive, 30 min stream; request bodies only on the four passkey body routes, ≤ 8 KiB (`Content-Length` or strict chunked, ≤ 64 chunks), 5 s body deadline; Funnel ≤ 8 of 16 connections (anonymous ≤ 4, anonymous body reads ≤ 2, 1 per client hint), Funnel streams ≤ 2 of 4, `503 busy` otherwise; ≤ 4 pending challenges per authenticated pool, anonymous login pool ≤ 16 (≤ 2 per hint, oldest evicted); limiters 10 options / 60 s and 5 failures / 5 min per limiter key, ≤ 64 client-hint buckets; store lock wait ≤ 500 ms (`crates/remote/src/lib.rs`). |
| Page design | The phone page follows the project-wide soos brand (ADR 2026-10-06 "soos Brand Direction Applied to the `soos-remote` Web App", `Docs/REMOTE_COMPANION.md` §2e, matrix RMC76–RMC88, walkthrough 190): CSS custom properties mirror the `crates/gui/src/theme.rs` constants by name and value, light by default with a dark variant under `prefers-color-scheme`, WCAG AA text contrast, system fonts with Geist before them (one file that the PC serves, GitHub #921). Presentation only: the CSP, `app.js`, `sw.js`, the routes, the seven embedded assets and every element id and label are unchanged (amended by the Android support, ADR 2026-10-09: eleven embedded assets, the login label "Sign in with your passkey"; amended by the start-up brand reveal, ADR 2026-12-07, GitHub #709 PR 3: twelve embedded assets). Its look and its layout are the ones of the desktop app since GitHub #921 (ADR 2026-12-25 "New Interface of the Phone Page", matrix PHI1–PHI11): five tabs, sheets, and `scene.js` in place of `reveal.js`, the only file that draws and writes a style; the CSP, the routes and the number of assets are unchanged. |
| Privacy | No identity, header value, `Host`, path, session id, body, challenge, session token or its hash, camera view token, frame, JPEG, frame dimension or sequence, cookie, credential id, public key, user handle or enrollment code is ever logged, echoed or shown through `Debug` (RC-5, D-H); the status body has exactly five fields and no identity. |

Companion invariants (matrix rows RMC*): RC-1 never root, never a network socket, never an
unlock unless `allow_unlock = true` and a fresh UV passkey assertion; RC-2 every request needs an allowlisted identity or, with `allow_funnel = true`, the Funnel marker (and a passkey web session beyond the public login surface), and an empty allowlist refuses to start;
RC-3 a logind failure is never `unlocked` and no stale `unlocked` is replayed to a new stream;
RC-4 every read, write, connection count and stream lifetime is bounded; RC-5 no identity or
request data in logs or bodies. Out of scope, each needing its own ADR: an automatic re-lock,
lock/unlock-state push notifications, recording or snapshots of the live camera view and any
other live camera transport, any public exposure other than Tailscale Funnel on port 443. Opt-in Web Push of the failed-password alerts keeps RC-1 for `soos-remote`
(every key and all cryptography stay there; the outbound request is made by the sandboxed,
key-less `soos-push-sender` unit) and never carries a typed password.
Matrix rows RMC1–RMC44 and walkthroughs 185, 186 and 187. Verified by the owner on 2026-10-06:
the Serve forwarding check (RMC20: `tailscale serve unix:` sends `Host: localhost`, the original
name in `X-Forwarded-Host` and `X-Forwarded-Proto: https`); the iPhone web app and *Lock now*
(RMC21, Shortcuts steps still pending); the Funnel reachability, passkey registration, Face ID
login and Face ID unlock on the owner's iPhone (RMC25, RMC40, RMC42–RMC44).

Battery level (ADR 2026-10-07 "Live Battery Level in `soos-remote`", GitHub #346; on by default,
`battery_status = false` turns it off): `soos-remote` reads `/sys/class/power_supply` itself,
read-only and bounded (64 entries, 8 batteries, 32-byte regular files opened with
`O_NOFOLLOW | O_NONBLOCK`, ten allowlisted attributes, no supply name, serial, model or
manufacturer), on the blocking pool under 500 ms with one single-flight read in flight, and
samples every 5 s only while a stream is open. The four-key `BatteryView` (`state`, `percent`,
`charge`, `external_power`) is served by `GET /api/battery` and as a separate `event: battery`
on the existing stream (only on change), with the visibility of `/api/status`; `StatusView`,
`/api/status` and `event: status` are unchanged, and no daemon, D-Bus, UPower or dependency
change is involved. The service runtime shutdown is bounded by `RUNTIME_SHUTDOWN_TIMEOUT_MS`
(1 s). Matrix rows RBS1–RBS12.

Offline history (ADR 2026-10-13 "Offline History and Back-Online Push Notifications in
`soos-remote`", GitHub #376, tier 1 of #359 Part B; `offline_alerts = true` requires
`push_notifications = true`). Every 5 s `soos-remote` asks the bus driver `NameHasOwner` and,
only while NetworkManager is running, reads three of its manager properties (`State`,
`Connectivity`, `WirelessEnabled`) with `Properties.Get`. It installs no signal match and calls
no mutating method, so RMC-S9 and RC-1 are unchanged. A suspend shows as the
`CLOCK_BOOTTIME` − `CLOCK_MONOTONIC` gap. A clean stop reads logind's `PreparingForShutdown`
once and writes a stop marker in `remote-network.json` (`0600`, at most 8 KiB, at most 32
intervals). After an outage, one fixed-vocabulary back-online Web Push shares the alert budget.
No SSID, address or location is ever read. Matrix rows ROA1–ROA14.

Android phones (ADR 2026-10-09 "Android Support for the `soos-remote` Phone Companion and Web
Push", GitHub #349, `Docs/REMOTE_COMPANION.md` §2h): the phone web app is the iPhone home-screen
app or Android Chrome, Samsung Internet or Firefox (in a tab or installed), with full parity. The
wire is unchanged (FCM and Mozilla push hosts were already allowlisted); a `PushHost` enum in
`soos-push-protocol` is the single source of `PUSH_HOSTS` and makes the device classification
exhaustive. The manifest gains `id` `/` and PNG icons 192/512 `any` and 512 `maskable`
(generated deterministically from `icon.svg`), notifications carry `renotify`, a raster icon and
a monochrome badge, and the service worker re-sends a renewed subscription once on
`pushsubscriptionchange` (same-origin, page request shape, 10 s abort, no retry; the worker makes
no request on push). CSP, server checks and routes other than the four new static assets are
unchanged. Matrix rows RAN1–RAN12 (RAN12: owner check on an Android phone), walkthrough 193.

---

## References

[^pam-bindings]: `pam-bindings`, [pam crate 0.3.0 documentation](https://docs.rs/pam-bindings/latest/pam/).
[^pam-conf]: Linux-PAM, [pam.conf(5) manual](https://man7.org/linux/man-pages/man5/pam.conf.5.html).
[^pam-exec]: Linux-PAM, [pam_exec(8) manual](https://man7.org/linux/man-pages/man8/pam_exec.8.html).
[^unix7]: Linux man-pages, [unix(7) — SO_PEERCRED](https://man7.org/linux/man-pages/man7/unix.7.html).
[^nix]: `nix`, [PeerCredentials socket API](https://docs.rs/nix/latest/nix/sys/socket/).
[^tokio]: Tokio, [UnixListener documentation](https://docs.rs/tokio/latest/tokio/net/struct.UnixListener.html).
[^tokio-stream]: Tokio, [UnixStream documentation](https://docs.rs/tokio/latest/tokio/net/struct.UnixStream.html).
[^v4l]: `v4l`, [v4l 0.14.0 documentation](https://docs.rs/v4l/latest/v4l/).
[^nokhwa]: `nokhwa`, [nokhwa 0.10.11 documentation](https://docs.rs/crate/nokhwa/latest/source/README.md).
[^nokhwa-v4l]: `nokhwa`, [V4LCaptureDevice documentation](https://docs.rs/nokhwa/latest/nokhwa/backends/capture/struct.V4LCaptureDevice.html).
[^ort]: `ort`, [ort 2.0.0-rc.13 documentation](https://docs.rs/ort/latest/ort/).
[^zeroize]: RustCrypto, [zeroize 1.9.0 documentation](https://docs.rs/zeroize/latest/zeroize/).
[^scrfd]: Guo et al., [*Sample and Computation Redistribution for Efficient Face Detection*](https://arxiv.org/abs/2105.04714), ICLR 2022. Model: SCRFD 500M KPS ONNX (RuteNL fork, MIT license).
[^arcface-w600k]: Deng et al., [*ArcFace: Additive Angular Margin Loss for Deep Face Recognition*](https://arxiv.org/abs/1801.07698), CVPR 2019. Model shipped until 2026-10-01: Keras ArcFace ResNet34 exported to ONNX with tf2onnx (`garavv/arcface-onnx`), 512D embeddings; replaced by OpenCV Zoo SFace 2021dec (`sface_2021dec`, Zhong et al., [*SFace: Sigmoid-Constrained Hypersphere Loss for Robust Face Recognition*](https://arxiv.org/abs/2205.12010), IEEE TIP 2021), GitHub #278.
[^minifasnetv2]: Zhang et al., [*A Dataset and Benchmark for Large-Scale Multi-Modal Face Anti-Spoofing*](https://arxiv.org/abs/1812.00408), CVPR 2019. Model: MiniFASNetV2 ONNX fork by QingHeYang (Apache-2.0).
[^nist-63b]: NIST, [SP 800-63B Digital Identity Guidelines](https://pages.nist.gov/800-63-4/sp800-63b.html).
[^nist-blog]: NIST, [Facing the Facts to Keep Our Biometrics Secure](https://www.nist.gov/blogs/taking-measure/facing-facts-keep-our-biometrics-secure), 2024.
[^nist-pad]: NIST, [IR 8491 — Face Analysis Technology Evaluation, Part 10](https://nvlpubs.nist.gov/nistpubs/ir/2023/NIST.IR.8491.pdf), 2023.
