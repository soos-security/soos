# IPC Protocol v1 Specification

> Crate: `crates/protocol` (`soos-protocol`)  
> Status: Implemented and Tested  

---

## 1. Overview

The IPC protocol provides synchronous, bounded, bidirectional communication between the unprivileged PAM module `pam_soos.so` (executing inside the caller PAM process: `sudo`, `login`, `gdm`, etc.) and the privileged root daemon `soos-daemon`.

```
┌─────────────────────────┐                     ┌─────────────────────────┐
│       pam_soos.so       │  Request (Postcard) │       soos-daemon       │
│  (unprivileged context) │ ──────────────────> │      (root process)     │
│                         │ <────────────────── │                         │
│  deadline: timeout_ms   │  Response (Postcard)│  V4L2 Camera + ONNX IA  │
└─────────────────────────┘                     └─────────────────────────┘
```

---

## 2. Wire Frame Format (Codec v1)

Every message transmitted over the Unix domain stream socket is framed by a 4-byte (`u32`) Big-Endian length prefix, followed by the payload serialized using the compact binary format **Postcard**:

```
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                  Payload Length (u32, Big-Endian)             |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                                                               |
|                  Serialized Payload (Postcard)                |
|                                                               |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
```

### Payload Encoding (Postcard)
Postcard writes the struct fields in declaration order with no field tags and no message-type tag. The field widths are **not fixed**:
- `u8` (`version`, `StatusResponse` booleans, `PreviewResponse::format`, `LockStateResponse::state`, `LockStateResponse::remote_view`) is one raw byte; `[u8; 32]` (`request_id`) is 32 raw bytes.
- Every other integer (`u32` such as `uid_hint`, `pid`, `width`; `u64` such as `*_monotonic_ns`, `uptime_secs`, `sequence`) is an unsigned LEB128 **varint** (1 to 5 bytes for `u32`, 1 to 10 bytes for `u64`): `uid_hint = 1` takes one byte, `uid_hint = 1000` two.
- Every enum discriminant (`RequestKind`, `EventKind`, `Verdict`, `ReasonClass`) is a varint of the variant index listed in the table below (one byte for every current variant).
- A `String` (`service`) and a `Vec<u8>` (`PreviewResponse::data`) are a varint length followed by the bytes; an `Option` is a one-byte tag (`0` = `None`, `1` = `Some`) followed by the value.

### Size Limits and Codec Errors (`crates/protocol/src/codec.rs`)
- **`MAX_MESSAGE_SIZE`** = `4,096` bytes (4 KiB): bound of every request, event, `Response` and `StatusResponse` payload (`encode` / `decode`).
- **`MAX_PREVIEW_MESSAGE_SIZE`** = `2 MiB`: bound of the `PreviewResponse` payload only (`encode_preview` / `decode_preview`, §9). No other message may use it.
- Encoding a payload larger than the limit fails with `CodecError::MessageTooLarge`. The payload size is computed first (`postcard::ser_flavors::Size`), so an oversized message is rejected before the frame buffer is allocated, and the message is then serialized in place into that single buffer (no intermediate copy, GitHub #225).
- Decoding checks the 4-byte prefix first: fewer than 4 bytes, or fewer bytes than declared, fail with `CodecError::BufferTooSmall`; a declared length above the limit fails with `CodecError::DeclaredSizeTooLarge` before any body allocation. The daemon additionally rejects a zero length.
- **Strict decoding** (GitHub #224): the declared payload must be consumed exactly. A payload that decodes but leaves bytes inside the declared length fails with `CodecError::TrailingBytes { unconsumed }`; bytes after the end of the declared frame are not part of the frame and are ignored. The only tolerated remainder is the one-byte client message tag of the decoded type (GitHub #204, §12): `codec::decode_payload::<Request>` accepts exactly one trailing `MESSAGE_TAG_REQUEST` (`0xA0`) and `decode_payload::<Event>` exactly one trailing `MESSAGE_TAG_EVENT` (`0xA1`); the other type's tag, any other single byte, two or more bytes, and any byte after a type that is never tagged (`Response`, `PreviewResponse`) still fail with `TrailingBytes`. The daemon dispatcher classifies client payloads with `message::decode_client_message`, which strips the tag and decodes the body through the zero-remainder `codec::decode_payload_exact`, so a doubled tag is `Malformed`. The PAM client (`decode`) and the daemon therefore apply one strictness. Malformed postcard fails with `CodecError::Deserialize`.
- **`MAX_SERVICE_LEN`** = `64` bytes. `Request::validate` rejects a longer service with `ValidationError::ServiceTooLong` (the daemon answers `ProtocolError` / `MalformedRequest`).
- **`CURRENT_VERSION`** = `1`. `Request::validate` rejects any other version with `ValidationError::UnsupportedVersion`; `Response::is_allow` is true only for `CURRENT_VERSION` and `Verdict::Allow`.

### Message Discrimination
Requests and events share the socket and the framing. Since GitHub #204, every client-to-daemon payload ends with a one-byte message tag trailer (`MESSAGE_TAG_REQUEST` = `0xA0`, `MESSAGE_TAG_EVENT` = `0xA1`, `crates/protocol/src/message.rs`); `decode_client_message` strips it and decodes the body strictly as the named type. Untagged legacy frames are still accepted only when they decode strictly as exactly one type, and a legacy payload that decodes as both is refused as ambiguous (fail closed). The former `uid_hint` heuristic is gone; details and compatibility rules are in §12 (ADR 2026-09-30 "Strict Codec v1 Decoding" is superseded in part by the #204 tag trailer).

### Wire Indices of the Enums (`crates/protocol/src/types.rs`)

| Variant | Index |
|---|---|
| `RequestKind::Auth` | 0 |
| `RequestKind::Status` | 1 |
| `RequestKind::PreviewFrame` | 2 |
| `RequestKind::LockState` | 3 |
| `RequestKind::LostMode` | 4 |
| `RequestKind::RemoteUnlockPermit` | 5 |
| `RequestKind::LockStateFace` | 6 |
| `RequestKind::TapUnlockNotice` | 7 |
| `RequestKind::RemoteUnlockGate` | 8 |
| `RequestKind::LostModeSign` | 9 |
| `RequestKind::LastUnlock` | 10 |
| `EventKind::PasswordFailed` | 0 |
| `EventKind::PasswordSucceeded` | 1 |
| `Verdict::Allow` | 0 |
| `Verdict::Deny` | 1 |
| `Verdict::Unavailable` | 2 |
| `Verdict::ProtocolError` | 3 |
| `ReasonClass::FaceMatch` | 0 |
| `ReasonClass::NoFace` | 1 |
| `ReasonClass::MultipleFaces` | 2 |
| `ReasonClass::ScoreBelowThreshold` | 3 |
| `ReasonClass::PadFailed` | 4 |
| `ReasonClass::CameraUnavailable` | 5 |
| `ReasonClass::ModelUnavailable` | 6 |
| `ReasonClass::StaleFrame` | 7 |
| `ReasonClass::Timeout` | 8 |
| `ReasonClass::RateLimited` | 9 |
| `ReasonClass::UidMismatch` | 10 |
| `ReasonClass::MalformedRequest` | 11 |
| `ReasonClass::InternalError` | 12 |
| `ReasonClass::PolicyRefused` | 13 |
| `LockWidgetState::Idle` | 0 |
| `LockWidgetState::Scanning` | 1 |
| `LockWidgetState::NotRecognized` | 2 |
| `LockWidgetState::AwaitingIntent` | 3 |

`LockWidgetState` is the only enum that is **not** a varint: it travels as one raw byte (`#[serde(try_from = "u8", into = "u8")]`), so any byte above 3, and any overlong encoding, is a decode error (§14). `AwaitingIntent` (3) was added by GitHub #680; a reader built before it decodes byte 3 as an error (§14 "Old readers").

Hand-written wire encoders (for example the Docker mock daemon `tests/docker/mock_daemon.py`) must use these indices, and must encode `issued_monotonic_ns` / `expires_monotonic_ns` as real CLOCK_MONOTONIC varints for any response the PAM client should honor (`mock_daemon.py --stamps monotonic`, GitHub #287).

Client-to-daemon payloads (`Request`, `Event`) additionally end with a one-byte message tag trailer that names the message type (§12, GitHub #204).


---

## 3. Message Schemas

### `Request`
Sent by the PAM module to the daemon to request facial verification (and by `soos-admin` / `soos-gui` for `Status` and `PreviewFrame`):
- `version: u8`: Protocol version (`CURRENT_VERSION`).
- `kind: RequestKind`: Request operation (`Auth`, `Status`, or `PreviewFrame` — the latter is reserved for the diagnostic GUI and the `soos-remote` live camera view, and governed by §9).
- `request_id: RequestId`: 256-bit cryptographic random identifier (`[u8; 32]`) sourced via `getrandom`.
- `uid_hint: u32`: Target UID whose face is verified. For an unprivileged peer the daemon requires the kernel `SO_PEERCRED` UID to equal it; for a root peer (`su`, `sudo`, polkit helper, display manager) it is the authoritative target UID, bounded only by the local session binding (ADR 2026-09-30 "Local Session Binding for Facial `Auth`"). `pam_soos.so` therefore sends the UID `PAM_USER` resolves to and returns `PAM_IGNORE` without sending anything when that resolution fails or a `uid=` argument disagrees with it; it never substitutes the caller's real UID (GitHub #300, #302).
- `service: String`: PAM service name (`"sudo"`, `"su"`, `"gdm-password"`...). Bounded to 64 bytes.
- `deadline_monotonic_ns: u64`: Absolute monotonic deadline in nanoseconds. If exceeded, daemon immediately returns `Verdict::Unavailable`. `0` or `u64::MAX` means no client deadline (`DECISION_BUDGET_MS` applies). The daemon stops its decision `RESPONSE_WRITE_MARGIN_MS` (50 ms) before the earlier of this deadline and its own `connection_timeout` (`DEFAULT_CONNECTION_TIMEOUT_MS` = 2500 ms, `crates/daemon/src/config.rs`; measured from the start of request processing), and never starts an inference that its latency estimate says would not finish in time; the response is then `Unavailable`/`Timeout` (or the consensus reached so far), never a silent overrun. An inference that overruns its estimate is cut off at that same instant and the response is `Deny`/`ScoreBelowThreshold`, whatever the captures before it showed (ADR 2026-12-26 "A Face Denial Never Waits for a Late Inference").
  Every client reads this value from `CLOCK_MONOTONIC` (never the wall clock): `pam_soos.so` from its clamped `timeout_ms`, and the `soos-admin test-pam` diagnostic from `--timeout-ms` clamped to the same `10..=5000` ms range, so the diagnostic reproduces the budget PAM applies (GitHub #231, ADR 2026-09-30 "Storage CLI Output and Overwrite Hygiene").

### `Response`
Returned by the daemon to the PAM module (and as the refusal of a `Status` or `PreviewFrame` request):
- `version: u8`: Protocol version (`CURRENT_VERSION`).
- `request_id: RequestId`: Must match the initial request's identifier bit-for-bit.
- `verdict: Verdict`:
  - `Allow`: Single face authenticated successfully (PAD validated, match score >= threshold).
  - `Deny`: Authentication failed (no face, multiple faces, low score, PAD anti-spoof rejected).
  - `Unavailable`: Hardware offline, model uninitialized, or deadline expired.
  - `ProtocolError`: Malformed message, mismatched UID, rate-limit reached.
- `reason_class: ReasonClass`: Internal telemetry diagnostic (must not alter PAM fallback semantics). It is **never** shown to the user: the PAM module maps every `Deny` to one neutral text and every other failure to one generic text, so a PAD rejection is indistinguishable from a non-match at the lock screen (review PAM-03, GitHub #174; see `Docs/PAM_MODULE.md` §8). On the wire, only a root peer receives the detailed reason: every other peer (for example `soos-admin test-pam` run as the user) receives `PadFailed` as `ScoreBelowThreshold`, so no process of the user gets a presentation-attack tuning oracle (review PROT-01, GitHub #573; `ReasonDisclosure` in `crates/daemon/src/dispatcher.rs`). All other reasons are operational and reach every peer unchanged.
- `issued_monotonic_ns: u64`: Generation timestamp (CLOCK_MONOTONIC). `soos-daemon` stamps it from its monotonic clock on every verdict path (always `> 0`); when the clock fails it sends `0` with `expires_monotonic_ns = 0` and never `Allow` (GitHub #258). The PAM client rejects a response issued more than `MAX_RESPONSE_FUTURE_SKEW_NS` (10 ms) after its own clock reading.
- `expires_monotonic_ns: u64`: Daemon-side expiry (`issued + 2 s`, `RESPONSE_VALIDITY_NS`). Enforced by the PAM client since GitHub #287: a response read at or after this instant, or an unstamped one, is `IpcError::StaleResponse` and yields `PAM_IGNORE`. Replay protection itself is described in "Response Freshness" below.

#### Response Freshness (GitHub #219, #287)
The PAM client rejects replayed responses through two mechanisms:
1. **Single-use request binding**: every exchange opens a new connection and sends a fresh 256-bit `request_id` from `getrandom`; a response is accepted only when its `request_id` matches bit-for-bit (`IpcError::RequestIdMismatch` otherwise). A response captured from an earlier exchange can never match a later one (`crates/pam/tests/deadline_uid_tests.rs::test_replayed_allow_response_is_rejected_by_request_id_binding`).
2. **Client deadline**: a verdict whose last byte arrives after the client's cumulative deadline is discarded (`IpcError::Timeout`).

On top of these, a **staleness guard** (GitHub #287, ADR 2026-10-01 "PAM Client Enforces Response Expiry") checks the stamps after the binding and the deadline: `Response::check_freshness(now, MAX_RESPONSE_FUTURE_SKEW_NS)` (`crates/protocol/src/types.rs`), with `now` read from CLOCK_MONOTONIC right after the last byte, the clock the daemon stamps with. It returns the first violated rule as a `ResponseFreshnessError`, mapped to `IpcError::StaleResponse` and therefore `PAM_IGNORE`:

| Rule | Error |
|---|---|
| client clock read failed (`now == 0`) | `ClockUnavailable` |
| `issued_monotonic_ns == 0` or `expires_monotonic_ns == 0` | `Unstamped` |
| `expires < issued` | `Inverted` |
| `issued > now + MAX_RESPONSE_FUTURE_SKEW_NS` (10 ms, `crates/protocol/src/types.rs`, shared by `pam_soos.so` and `soos-admin test-pam`) | `FutureDated` |
| `now >= expires` | `Expired` |

The guard applies to every verdict (an expired `Deny` also degrades to the generic unavailable text). The client and the daemon must share CLOCK_MONOTONIC (same host, same time namespace), which the `deadline_monotonic_ns` contract already assumes. Test daemons must stamp real values: the PAM fixtures use `crates/pam/tests/common/stamps.rs` and the Docker mock daemon stamps from CLOCK_MONOTONIC by default (`--stamps monotonic`; `--stamps zero` sends the unstamped form for Docker case T15). `soos-admin test-pam` runs the same `check_freshness` with the same constant and reports a stale response as `PAM_IGNORE (stale daemon response: <rule>; ...)`. Since GitHub #289 it also binds the response to its nonce with `Response::matches_request` before the stamps, like `pam_soos.so`, and reports a mismatch as `PAM_IGNORE (response request_id does not match the request nonce; ...)` (the nonce is never printed). Since GitHub #291 its report also carries `accepted` (`true` only when the response passed both checks, so that `verdict`, which always shows the raw daemon verdict, is what `pam_soos.so` acts on) and `rejected_reason` (`null`, `"request_id_mismatch"`, `"deadline_exceeded"` or `"stale_response"`, the first failed check), in the JSON output and as the `Response Accepted:` table line. Since GitHub #312 it reproduces the cumulative PAM deadline: one deadline started before a non-blocking `connect`, `SO_SNDTIMEO` / `SO_RCVTIMEO` re-armed with the budget left before every `write()` / `read()` (expiry is `AdminCliError::Timeout`), and a response completed after the deadline is rejected as `deadline_exceeded`; the command exits `0` only when the response is accepted and its verdict is `Allow` (rows SKE9–SKE10). `soos-gui` applies the same `check_freshness` with the same constant to the refusal `Response` of a `PreviewFrame` request (§9): a stale refusal is `IpcPreviewError::Protocol`, never a verdict.

### `Event`
Best-effort telemetry notification sent by PAM following password failures:
- `version: u8`: Protocol version (must be 1).
- `kind: EventKind`: `PasswordFailed` (0) or `PasswordSucceeded` (1, GitHub #507: a non-face credential was accepted; honoured only from a root peer, see §11).
- `request_id: Option<RequestId>`: Related authentication request if applicable.
- `uid: Option<u32>`: Target POSIX user ID whose authentication failed, if known.
- `service: String`: PAM service name.
- `timestamp_monotonic_ns: u64`: Monotonic timestamp.

### Request kinds and their responses

| `RequestKind` (wire value) | Sender | Response |
|---|---|---|
| `RequestKind::Auth` (0) | PAM module | `Response` (above); the daemon closes the connection after it |
| `RequestKind::Status` (1) | `soos-admin status`, any admitted peer | `StatusResponse` |
| `RequestKind::PreviewFrame` (2) | `soos-gui` preview and the `soos-remote` live camera view, authorized peers only (§9) | `PreviewResponse`, or a `Response` with `ProtocolError` on refusal |
| `RequestKind::LockState` (3) | lock-screen widgets (bridge `soos-lockstatus`, later PRs of #352): a peer for its own UID, or root (§14) | `LockStateResponse`, or a `Response` with `ProtocolError` on refusal |
| `RequestKind::LockStateFace` (6) | `soos-lockstatus --watch --eyes`, for the opt-in lock-screen eyes (GitHub #840): same readers as `LockState` (§14.1) | `LockStateFaceResponse`, or a `Response` with `ProtocolError` on refusal |

| `RequestKind::TapUnlockNotice` (7) | `soos-remote`, for the activity notice of a proximity tap unlock (GitHub #684): a peer for its own UID, or root (§18) | `TapUnlockNoticeResponse`, or a `Response` (`Deny`/`PolicyRefused` with tap unlock off, `ProtocolError` on refusal) |
| `RequestKind::RemoteUnlockGate` (8) | `soos-remote`, right before its `UnlockSession`: the remote unlock permit plus the rate limit shared with the proximity tap unlock (GitHub #684): a peer for its own UID, or root (§19) | `Response` (`Allow`/`PolicyRefused`, `Deny`/`PolicyRefused`, `Deny`/`RateLimited`, `Unavailable`/`RateLimited`) |

### `TapUnlockNoticeResponse`
Returned for `RequestKind::TapUnlockNotice` (§18, GitHub #684, bounded by `TAP_UNLOCK_NOTICE_RESPONSE_MAX_PAYLOAD` = 58 bytes): `version: u8`, `request_id: [u8; 32]` (the request it answers), `sequence: u64` (varint; accepted tap unlocks of the UID since the daemon started, `0` when none), `last_unix_ms: u64` (varint; PC wall clock of the newest one), `phone: u32` (varint; the first four bytes of the paired phone's random device id). It carries no key, signature, nonce, address, signal strength or session id. After the version byte and the request id it holds three varints where a `Response` holds four, so the two never decode as each other; it is longer than every lock-state and status answer.

### `LockStateResponse`
Collapsed lock-screen scan state returned for `RequestKind::LockState` (§14, bounded by `LOCK_STATE_RESPONSE_MAX_PAYLOAD` = 13 bytes, far below `MAX_MESSAGE_SIZE`): `version: u8`, `state: LockWidgetState` (one raw byte: `Idle` 0, `Scanning` 1, `NotRecognized` 2, `AwaitingIntent` 3 since GitHub #680), `sequence: u64` (varint), `remote_view: bool` (one raw byte, `0` or `1`, any other value is a decode error; GitHub #763: a `soos-remote` live camera view was admitted within `REMOTE_VIEW_HOLD_MS` = 5 s, device-wide, `false` in every neutral answer). It carries no score, reason class, frame, embedding, template, session id or timestamp.

### `LockStateFaceResponse`
Returned for `RequestKind::LockStateFace` (§14.1, GitHub #840, bounded by `LOCK_STATE_FACE_RESPONSE_MAX_PAYLOAD` = 14 bytes): the four fields of `LockStateResponse` in the same order, then `face_in_view: bool` (one raw byte, `0` or `1`, any other value is a decode error; `false` in every neutral answer). The two layouts never decode as each other (strict codec: one byte more or less).

### `StatusResponse`
Non-biometric health snapshot returned for `RequestKind::Status` (bounded by `MAX_MESSAGE_SIZE`): `version: u8`, `socket_ready`, `camera_ready`, `models_verified`, `is_healthy` (`bool`, one byte each), `pid: u32`, `uptime_secs: u64`, `memory_locked: bool` (whether `mlockall` swap protection is active, GitHub #201; appended last, so the daemon and `soos-admin` / `soos-gui` must be upgraded together). It carries no frame, template, embedding or UID data.

### `PreviewResponse`
Camera frame returned for an authorized `RequestKind::PreviewFrame` (bounded by `MAX_PREVIEW_MESSAGE_SIZE`, encoded with `encode_preview`, decoded with `decode_preview`; §9): `version: u8`, `sequence: u64`, `width: u32`, `height: u32`, `format: u8` (0 = RGB24, 1 = Grey, 2 = YUYV, 3 = NV12, 4 = MJPEG, 255 = no capture), `timestamp_monotonic_ns: u64`, `data: Vec<u8>`. The pixel buffer is biometric data: the struct zeroizes on drop (§ Memory Zeroization).

The preview carries no nonce and no type tag, and about 1 in 290 `Response` payloads with a random nonce also decodes as a `PreviewResponse`. A client therefore decodes a reply of at most `MAX_MESSAGE_SIZE` bytes as a `Response` first, and a reply that decodes as one is never a frame: a nonce of another request or a stale stamp is a protocol error. No served preview is lost: the empty preview is shorter than any `Response` and a frame of 64 bytes or more is longer (63 bytes at most for a `Response`; a frame of 1 to 63 bytes could collide, but no camera has a picture that small).

The daemon-side authorization of each kind and every `daemon.toml` key are specified in `Docs/DAEMON.md`.

### Memory Zeroization (`Zeroize`)
`Request`, `Event`, `Response` and `PreviewResponse` implement `zeroize::Zeroize` manually and call it from a manual `impl Drop` (no derive macro is used): identifiers, service names, timestamps and pixel data are overwritten when a value is dropped, and an erased `Response` is reset to `Verdict::Deny` / `ReasonClass::InternalError` so it can never read as an authorization. `StatusResponse` carries no secret and is `Copy`.

---

## 4. Strict Security Invariants

1. **Zero Secrets on Wire**: Neither PAM passwords nor biometric embeddings ever travel over the IPC socket. Camera frames travel only on the authorized preview stream described in §9 (to `soos-gui` and the `soos-remote` live camera view, for a peer with an active local seat session), never towards the PAM module.
2. **Fail-Closed Fallback (`PAM_IGNORE`)**: Any verdict other than `Allow` (`Deny`, `ProtocolError`, `Unavailable`), network error, or timeout immediately returns `PAM_IGNORE`, seamlessly delegating to fallback modules (`pam_unix.so`).
3. **Single-Use Binding**: Responses are bound to unique 256-bit nonces and cannot be logically replayed.

---

## 5. Fuzzing and Property-Based Verification

To ensure that untrusted or malformed inputs can never trigger memory corruption or daemon/PAM crashes:
1. **Property-Based Testing (`proptest`)**:
   - `prop_request_roundtrip`, `prop_response_roundtrip`, and `prop_event_roundtrip` assert serialization/deserialization idempotency for arbitrary valid messages.
   - `prop_decode_request_never_panics`, `prop_decode_response_never_panics`, and `prop_decode_event_never_panics` feed arbitrary mutated byte streams ($0$ to $8{,}192$ bytes) asserting that `decode` never panics and always returns either `Ok` or a typed `CodecError`.
   - `prop_declared_size_bounds` and `prop_truncated_buffer_bounds` verify zero-allocation fast rejection of oversized ($> 4{,}096$ bytes) or truncated payloads.
   - Single interpretation (GitHub #224, walkthrough 143): `crates/protocol/tests/wire_exclusivity_tests.rs` asserts that a tagged `Request` or `Event` frame is accepted only by its own decoder (never as the other client type, `Response` or `StatusResponse`), that `Response` and `StatusResponse` frames never decode as each other, and that the `Response` decoder rejects every single trailing byte, client tags included.
   - Executed automatically via standard `cargo test` on every commit and CI run.
2. **LLVM libFuzzer Integration (`cargo-fuzz`)**:
   - Targets `decode_request`, `decode_response`, `decode_event` and `decode_client_message` (§12) in `crates/protocol/fuzz/`.
   - Supports continuous coverage-guided fuzzing over millions of iterations:
     ```bash
     cargo +nightly fuzz run decode_request -- -runs=1000000
     cargo +nightly fuzz run decode_response -- -runs=1000000
     ```

---

## 6. Socket Lifecycle, TOCTOU Protection & Permission Hardening

### Socket Path & Permissions
- **Socket Path**: `/run/soos/daemon.sock`
- **File Mode**: `0660` (`srw-rw----`)
- **Ownership**: `root:soos` (UID `0`, GID of `soos` system group)

### TOCTOU-Safe Binding Architecture
To prevent symlink substitution, race conditions, and privilege escalations, `soos-daemon` adheres to a strict descriptor-relative binding sequence:
1. **Directory Descriptor Verification**: Opens the parent runtime directory (`/run/soos`) with `O_RDONLY | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW` and asserts via `fstat` that it is not a symlink, not world-writable, and root-owned.
2. **Critical Section Serialization**: Acquires an exclusive non-blocking file lock (`nix::fcntl::Flock`) on the directory descriptor, serializing socket creation and preventing concurrent daemon startup races.
3. **Descriptor-Relative Stale Check & Cleanup**: Inspects any existing socket node using `fstatat` with `AT_SYMLINK_NOFOLLOW`. Stale symlinks or non-socket files are immediately rejected fail-closed; verified stale sockets are unlinked via `unlinkat(..., NoRemoveDir)`.
4. **Post-Bind Invariant Assertion**: Immediately verifies via `fstatat` that the created filesystem entry is a genuine Unix socket.
5. **Symlink-Safe Permission & Ownership**: Applies mode `0660` using `fchmodat` with `NoFollowSymlink` and assigns `root:soos` ownership using `fchownat` with `AT_SYMLINK_NOFOLLOW`.
6. **Early Dispatcher Wire Validation**: The connection dispatcher invokes `Request::validate()` immediately after decoding, rejecting invalid protocol versions or oversized service names fail-closed with `Verdict::ProtocolError` and `ReasonClass::MalformedRequest`.

---

## 7. Async Cancellation Safety & Response Completeness Validation

### Decoupled Request Processing and Response Transmission
In `soos-daemon`, the connection lifecycle is explicitly decoupled into two non-overlapping phases:
1. **Request Reading & Verification Phase**: Runs under Tokio `timeout(connection_timeout, ...)`. The daemon reads and decodes the message, performs peer credential verification, and executes the vision verification pipeline. The resulting response is fully encoded into an in-memory byte buffer (`Vec<u8>`). Zero socket write syscalls are performed during this phase.
   - If the request processing times out, the future is cancelled *before* any response bytes are written to the socket. The stream is closed with 0 bytes sent, guaranteeing that partial or corrupted response fragments never reach the PAM client.
2. **Response Transmission Phase**: Runs *after* the request processing timeout has completed cleanly. The pre-encoded buffer is transmitted atomically via `tokio::io::AsyncWriteExt::write_all` and `flush` under a dedicated write timeout, protecting worker threads from slow-client stalls.

### Persistent connection loop
The two phases above run once per message, inside a loop (`ConnectionDispatcher::handle_connection`): one connection may carry several `Status`, `PreviewFrame` and `Event` messages, while an `Auth` request is one-shot and the daemon closes the connection after its `Response`. The loop ends when the client closes the stream, when a connection stays idle past `connection_timeout` (an error before the first request, a graceful close afterwards), or when the `[peer_limits]` request or lifetime cap is reached (§11). See `Docs/DAEMON.md` §2.

### Client-Side Response Completeness Validation
In `pam_soos.so`, the synchronous IPC client (`crates/pam/src/ipc.rs`) enforces strict byte-counted frame completeness:
- Both the 4-byte Big-Endian length header and the variable-length body payload are read using a byte-counted stream reader.
- If the socket connection is severed prematurely before the declared frame is fully received, the client detects the discrepancy and raises `IpcError::TruncatedResponse { expected, received }`.
- In accordance with fail-closed security invariants, any truncated response degrades safely to `PAM_IGNORE`.
- The whole exchange shares one cumulative deadline derived from the clamped `timeout_ms`: the socket timeout is re-armed with the remaining budget before every `read()` / `write()` syscall, and a response completed after the deadline is discarded (`IpcError::Timeout`). A peer sending one byte at a time cannot extend the wait (review PAM-02, GitHub #173).

---

## 8. Client Connection Timeout & Memory Zeroization

### Non-Blocking Connection with Timeout
To prevent `pam_soos.so` from blocking indefinitely if `soos-daemon` is unresponsive or its listen queue is full, the client does not use a blocking connect:
1. `connect_with_timeout` creates an `AF_UNIX` socket with `SOCK_NONBLOCK` and `SOCK_CLOEXEC`.
2. `libc::connect` is called; if it returns `EINPROGRESS`, `libc::poll` monitors the socket for writability within the remaining time budget.
3. Socket status is verified using `getsockopt` (`SO_ERROR`).
4. Upon successful connection, `stream.set_nonblocking(false)` restores blocking mode for read and write timeouts (`SO_RCVTIMEO` / `SO_SNDTIMEO`).
5. **Daemon end authentication (GitHub #731)**: before anything is sent, `ipc::verify_daemon_peer` reads `SO_PEERCRED` of the server end and requires its UID to be `PamConfig::daemon_uid` (root by default, `config::DAEMON_UID`). Any other UID, or unreadable credentials, is `IpcError::UntrustedDaemon`: no request or event is written, the module returns `PAM_IGNORE` and logs one warning line with both UIDs. This is the client half of the socket trust: the daemon checks the client's `SO_PEERCRED` UID, the client checks the daemon's, so the client no longer depends on the provisioning of the socket directory (mode, owner, POSIX ACLs). The expected UID is not a PAM argument in production builds; the test-only `test-daemon-uid` feature of `soos-pam` adds `daemon_uid=<uid>` for the unprivileged C entry point tests and is never shipped.

### Memory Zeroization
All sensitive payloads and buffers in the IPC pipeline are scrubbed on drop:
- `Request` implements `zeroize::Zeroize` and `Drop`, zeroing `request_id`, `service`, and metadata.
- `Response` implements `zeroize::Zeroize` and `Drop`, resetting `verdict` to `Deny` and zeroing `request_id` and timestamps.
- `PreviewResponse` implements `zeroize::Zeroize` and `Drop`, erasing the pixel buffer and metadata; the daemon wraps every encoded response (`ResponseOutput::encoded_response`) in `zeroize::Zeroizing`.
- Raw message buffers (`encoded`, `len_buf`, `full_buf`) are wrapped in `zeroize::Zeroizing` to ensure cryptographic hygiene.
- `encode_with_limit` serializes directly into the single frame buffer it returns (sized up front, never reallocated), so the only copy of the encoded request nonce is the `encoded` buffer the caller wraps in `Zeroizing`; on a serialization failure the partially written buffer is zeroized before it is dropped (GitHub #225). The tagged client encoders `message::encode_request` / `encode_event` go through the same path (`codec::encode_with_limit_and_trailer`, the tag written inside the single frame buffer; the oversize check counts the tag and runs before any allocation, GitHub #311).

---

## 9. Camera Preview Stream Authorization (`RequestKind::PreviewFrame`)

Camera frames are protected biometric data (`AI/ARCHITECTURE.md` §1). `RequestKind::PreviewFrame` lets the diagnostic GUI (`soos-gui`) display the daemon-owned camera without opening `/dev/video*` itself. Since GitHub #143 (review findings CAM-01 / DMN-02) the daemon treats it as a privileged operation. Since GitHub #345 (ADR 2026-10-07 "Live Camera View in `soos-remote` Through the Daemon Preview Channel") it has exactly two unprivileged consumers: `soos-gui` and the remote companion `soos-remote` (live camera view, `Docs/REMOTE_COMPANION.md` §2f), which depends on `soos-protocol` for this exchange only and holds at most one daemon connection.

### Daemon configuration (`/etc/soos/daemon.toml`)

```toml
[preview]
enabled = false            # default: only a root peer may request preview frames
allowed_uids = []          # unprivileged peer UIDs allowed when enabled = true (max 64 entries)
max_requests_per_sec = 40  # per peer UID sliding window (root included); 0 refuses every request
remote_view = false        # default: a peer inside the soos-remote.service user unit is refused
```

Constants live in `crates/daemon/src/preview.rs`: `MAX_PREVIEW_ALLOWED_UIDS = 64`, `DEFAULT_PREVIEW_MAX_REQUESTS_PER_SEC = 40`, `PREVIEW_RATE_WINDOW_NS = 1 s`, `PREVIEW_RATE_MAX_TRACKED_UIDS = 64`. A configuration with more than 64 allow-listed UIDs is rejected at startup (`DaemonError::Config`). The dispatcher created without `with_preview_config` uses `PreviewConfig::default()` (fail-closed).

### Dispatcher decision order (`ConnectionDispatcher::handle_preview_request`)

| Step | Check | Refusal (`Response`, zero pixel bytes) |
|---|---|---|
| 6 | Kernel `SO_PEERCRED` UID versus `uid_hint` (`verify_peer_credentials`) | `ProtocolError` / `UidMismatch` |
| 6c-1 | `authorize_preview`: `peer_uid == 0`, or `enabled` and `peer_uid ∈ allowed_uids` and `peer_uid == uid_hint` | `ProtocolError` / `UidMismatch` |
| 6c-1a | Unprivileged peer: origin from its `/proc/<pid>/cgroup`, read once per connection (`classify_preview_peer_cgroup`, `Docs/DAEMON.md` §1.5); missing PID, unreadable or malformed cgroup refuses | `ProtocolError` / `UidMismatch` |
| 6c-1b | Origin `soos-remote.service` and `[preview] remote_view = false` | `ProtocolError` / `UidMismatch` |
| 6c-2 | Unprivileged peer owns an active local seat session (`SessionValidator::has_local_seat_session`: `UID` equal, `ACTIVE=1` or `STATE=active`, `REMOTE=0` exactly, non-empty `SEAT`, `CLASS=user`; the predicate of the root-peer `Auth` path, §10) | `ProtocolError` / `UidMismatch` |
| 6c-2a | Unprivileged peer placement (ADR 2026-10-12 "soos-remote Security Hardening", `LocalSessionPolicy::authorize_preview_placement`, evaluated on every request; placement read with the origin from the same cgroup content): a peer in `session-<id>.scope` needs that session's own record to be a local seat session of its UID (absent record or unreadable logind refuses); a peer under `user@<uid>.service` needs `<uid>` equal to its UID and the user-manager rule of §10 (no record of the UID, or without UID, other than `REMOTE=0`; a local seat session); any other placement keeps 6c-2 alone. A disabled session validator disables this step | `ProtocolError` / `UidMismatch` |
| 6c-3 | Per-peer-UID rate limit (`soos_policy::RateLimiter`, `check_and_record`) | `ProtocolError` / `RateLimited` |
| 6c-4 | Monotonic clock available | `Unavailable` / `InternalError` |

The rate limit is shared by every preview client of one UID (GUI and companion). The first non-empty frame served to a `soos-remote.service` connection logs one `info` line with the peer UID only. Only after these checks does the daemon call `camera.notify_activity()`, wait for readiness and copy the latest capture into a `PreviewResponse` (`format = 255` and empty `data` when no capture is available). The camera is therefore never woken, and the privacy LED never lit, by an unauthorized peer.

#### Preview frame size (GitHub #196, CAM-14)

A raw capture can exceed `MAX_PREVIEW_MESSAGE_SIZE` (2 MiB; a 1920x1080 YUYV frame is 4,147,200 bytes). The daemon therefore prepares every frame with `soos_daemon::preview::preview_image_for_frame` (defined in `soos-vision`, `crates/vision/src/preview_image.rs`) before encoding:

- a frame at most `MAX_PREVIEW_WIDTH` (640) pixels wide, or a compressed MJPEG frame of any width, whose payload fits `MAX_PREVIEW_PIXEL_BYTES` (`MAX_PREVIEW_MESSAGE_SIZE - 1024`) is forwarded unchanged (format, size and bytes);
- a larger frame is downscaled by integer decimation to at most 640 pixels wide and within the budget: `Grey` stays `Grey` (format `1`), `Rgb24` / `YUYV` / `NV12` / `MJPEG` become RGB24 (format `0`; MJPEG is decoded with the bounded `soos_vision::convert_to_rgb`);
- a frame that cannot be converted (truncated buffer, undecodable MJPEG, zero dimension) is answered with an explicit empty preview (`format = 255`, no data), and a `CodecError::MessageTooLarge` from `encode_preview` is also mapped to that empty preview;
- a `soos-remote.service` peer (origin `RemoteCompanion`, ADR 2026-10-12) receives instead `remote_preview_image_for_frame`: Grey, RGB24 and even-width YUYV within 640x480 unchanged; MJPEG (bounded decode), NV12, odd-width YUYV and larger frames decimated by the integer step `max(ceil(w/640), ceil(h/480), 1)` into Grey or RGB24; IR-stamped frames as Grey within the same bounds; anything unconvertible as the empty preview. The output never exceeds 640x480x3 bytes, which `soos-remote` converts without any image decoder;
- a frame stamped `SensorType::Infrared` is always sent as `Grey` (format `1`): the `Y` samples of YUYV / NV12, BT.601 luma of RGB24 and decoded MJPEG, then the rules above (GitHub #305). `PreviewResponse` has no sensor field (no protocol bump), so this keeps the IR stamp: the GUI builds a `Grey` frame and takes the Monochrome PAD path (IR gate, stricter IR threshold, GitHub #169) instead of the colour path. Colour and unknown sensors keep their wire format.

The connection is never closed because of the frame size, so the GUI keeps polling on the same connection instead of reconnecting every 100 ms. Intermediate buffers are zeroized; no pixel data is logged.

Format codes are defined once in `soos_protocol::types` (`PREVIEW_FORMAT_RGB24` = 0, `PREVIEW_FORMAT_GREY` = 1, `PREVIEW_FORMAT_YUYV` = 2, `PREVIEW_FORMAT_NV12` = 3, `PREVIEW_FORMAT_MJPEG` = 4, `PREVIEW_FORMAT_EMPTY` = 255); the daemon's `PREVIEW_FORMAT_EMPTY` and the GUI use these constants.

### Client contract (`soos-remote` `DaemonPreviewClient`)

- One connection at most (`/run/soos/daemon.sock`, `CAMERA_DAEMON_SOCKET_PATH`), connect and peer check within 500 ms; a daemon peer that is not root is refused. Each exchange (write + read) is bounded by 3 s; replies are bounded by `MAX_PREVIEW_MESSAGE_SIZE` and allocated only after the length check.
- The client reconnects before the daemon's caps (after 25 s, below `max_connection_lifetime_ms` = 30 000, and after 1000 requests, below `max_requests_per_connection` = 1024), half-closes the old connection and waits at most 200 ms for the daemon's EOF before connecting the next one; one immediate retry on a fresh connection follows an I/O error on an idle reused connection.
- Any reply that decodes as a `Response` is a refusal, never a frame; one with another request's nonce or a stale stamp is a protocol error. A refusal (`ProtocolError`/`Deny` other than `RateLimited`) ends the view; `RateLimited` backs off 250 ms; `Unavailable`, I/O and protocol errors back off 200..2000 ms (doubling). Only Grey, YUYV and RGB24 frames are accepted (at most 640x480); any other format ends the view (no image decoder). Since ADR 2026-10-12 the daemon converts frames for this client (see *Preview frame size*). Its retry path closes the failed connection gracefully (half-close, bounded drain) before reconnecting.

### Client contract (`soos-gui` `IpcCameraManager`)

- Each request carries a fresh 256-bit `request_id` (`getrandom`) and the caller's real UID as `uid_hint`; any reply that decodes as a `Response` bounded by `MAX_MESSAGE_SIZE` is a refusal, never a frame. Its `request_id` must match the nonce and its CLOCK_MONOTONIC stamps must pass `Response::check_freshness(now, MAX_RESPONSE_FUTURE_SKEW_NS)`; a refusal of another request, or a stale, unstamped or future-dated one, is `IpcPreviewError::Protocol` (reconnect), so the client never acts on a verdict the daemon no longer considers valid (GitHub #289).
- `IpcPreviewError::Unauthorized` stops the polling worker (no reconnect storm); `RateLimited` backs off 250 ms; `Unavailable` backs off 100 ms; `Protocol` / `Io` reconnect after 200 ms.
- `frame_from_preview` validates every `PreviewResponse` (GitHub #314 S2): an unknown format code, `255` with data, a zero dimension with data or a payload whose length differs from the uncompressed size of the geometry is `IpcPreviewError::Protocol`. An empty preview before the first frame means "warming up"; after a frame it withdraws the frame, marks the source not ready and reports `Unavailable` (`SourceUnavailable`) until frames resume (GitHub #306).
- `IpcCameraManager::probe_preview` performs one round-trip at GUI start-up. On refusal the GUI does **not** fall back to direct V4L2 access (GitHub #150): the daemon owns the camera, so the GUI shows an actionable "Camera unavailable" notice (`soos_gui::camera_mode::CameraBlockReason`) instead of fighting the daemon for the device with `EBUSY`.
- Direct V4L2 access is selected only when the daemon is provably not running: `connect(2)` on the socket fails with `ENOENT`/`ECONNREFUSED` **and** the unit's `ActiveState` is `inactive` or `failed` (`activating`, `auto-restart`, `deactivating` and an unreadable state keep the daemon as the owner; GitHub #314, CAM-NEW-7). `EACCES`/`EPERM` (user not in the `soos` group, `/run/soos` is `0750 root:soos`) is reported as "add the user to the `soos` group, then log out and back in".

---

## 10. Local Session Binding for `RequestKind::Auth` (GitHub #160)

After the `SO_PEERCRED` check (Step 6) the dispatcher runs `LocalSessionPolicy::authorize_auth` (Step 6b, `crates/admission/src/session_policy.rs`) on every facial `Auth` request. The kernel peer PID captured at `accept` is passed through; it is never taken from the payload.

| Peer | Requirement | Typical caller |
|---|---|---|
| `peer_uid == 0`, caller in a session scope | The peer PID maps (`/proc/<pid>/cgroup`, first unit below the slices is `session-<id>.scope`, as `sd_pid_get_session` resolves it) to a logind session whose record in `/run/systemd/sessions/<id>` has `UID == uid_hint`, `ACTIVE=1` or `STATE=active`, `REMOTE=0`, a non-empty `SEAT=` and `CLASS=user` | `sudo` in a TTY or in a terminal started inside the session scope, lock-screen worker in the user's session |
| `peer_uid == 0`, caller under the user manager | The peer PID is in no session scope and its cgroup (unified `0::` line and/or v1 `name=systemd` line, all agreeing) is `/user.slice/user-<uid>.slice/user@<uid>.service/<child>...` with both `<uid>` strictly decimal (no sign, no leading zero, fits `u32`) and equal to `uid_hint`; the target owns at least one session with the record requirements above; the target owns **no** session with `REMOTE=1` or an unknown remote flag, in any state (a record without `UID=` counts as possibly the target's) | `sudo` in a GNOME ≥ 3.34 / KDE Plasma ≥ 5.25 terminal (`app.slice/.../vte-spawn-*.scope`, `app-org.kde.konsole-*.scope`), polkit agent of `org.gnome.Shell@wayland.service` |
| `peer_uid == uid_hint` (non-root) | The target owns an active session not flagged `REMOTE=1` | screen lockers running PAM as the user |

Refused (`ProtocolError` / `UidMismatch`, PAM falls back to the password): `sudo` or `su` from an SSH session, `su <victim>` from another user's local session or from another user's desktop terminal (`user@<other>.service`, `user_manager_uid_mismatch`), face `sudo` from the desktop while the same account also has an SSH session (`user_manager_caller_remote_session_active`: that session could reach the user manager through `systemd-run --user`), a malformed user-manager cgroup (`user_manager_cgroup_malformed`), a user-manager caller whose target has no local seat session (`user_manager_no_local_seat_session`), `sshd` logins (sshd is in no session), a remote-only user, a missing or non-positive peer PID, a session that vanished, an unreadable or oversized logind/procfs state. The daemon logs a stable reason code (`SessionDenial::as_str`, e.g. `caller_session_remote`) with the peer and target UIDs only; session contents such as `REMOTE_HOST` are never logged. Session IDs are validated as ASCII alphanumerics of at most 64 bytes before they are joined to the sessions directory, record files are read only if they are regular files (no symlink following) and are bounded to 4 KiB, cgroup files to 16 KiB, and the directory scan to 1024 entries (larger fails closed).

## 11. Per-Peer Connection Limits and Event Quota (GitHub #157, #175)

Since GitHub #157 (review finding DMN-04) connection admission is keyed on the kernel `SO_PEERCRED` UID instead of a single global semaphore, so one `soos`-group account can no longer hold every permit and deny face login to everyone. The PAM module runs inside root processes (`gdm-session-worker`, `sudo`, `su`, `login`, `polkit-agent-helper-1`), which is why root peers get a reserved share of the capacity.

### Daemon configuration (`/etc/soos/daemon.toml`)

```toml
[peer_limits]
max_connections_per_uid = 2          # concurrent connections of one unprivileged UID (root exempt)
reserved_root_connections = 2        # permits of [dispatcher] max_concurrent_connections usable only by root
max_requests_per_connection = 1024   # requests served on one connection before it is closed
max_connection_lifetime_ms = 30000   # a connection is not read again after this age
max_events_per_window = 5            # PasswordFailed events per account (root: per service and target UID); 0 drops all
event_window_ms = 10000              # sliding window of the event quota
```

Constants live in `crates/admission/src/limits.rs` (`DEFAULT_*`, `EVENT_RATE_MAX_TRACKED_UIDS = 256`). `PeerLimitsConfig::validate` rejects at startup (`DaemonError::Config`) a zero capacity, per-UID cap, request cap, lifetime or event window, and a `reserved_root_connections` that is not strictly below `[dispatcher] max_concurrent_connections` (e.g. `max_concurrent_connections = 2` now requires `reserved_root_connections <= 1`). A dispatcher built without `with_peer_limits` uses `PeerLimitsConfig::default()`; the library limiter additionally clamps the reservation so at least one unprivileged permit always remains.

### Admission and connection lifecycle (`ConnectionDispatcher::handle_connection`)

1. `SO_PEERCRED` is read once, before any byte of the stream; failure closes the connection.
2. `PeerConnectionLimiter::try_acquire(peer_uid)` refuses the peer with `GlobalCapacity` (every permit in use), `ReservedForPrivileged` (unprivileged peer and only root-reserved permits remain) or `PerUidCap` (the unprivileged UID already holds `max_connections_per_uid`). The refusal is logged with `peer_uid` and the reason, and the stream is closed immediately without reading or answering: the PAM client sees EOF and returns `PAM_IGNORE` (password fallback), and nothing ever waits on a permit. **Auth-reserved connection** (ADR 2026-10-12 "soos-remote Security Hardening"): after a `PerUidCap` refusal only, `try_acquire_auth_reserve(peer_uid)` admits one extra connection per unprivileged UID (`AUTH_RESERVED_CONNECTIONS_PER_UID = 1`, inside the global and unprivileged capacities, not configurable). Its whole first frame (length prefix and body) must arrive within `AUTH_RESERVE_FIRST_REQUEST_TIMEOUT_MS` (200 ms, nested inside `connection_timeout`), and it must decode as a `Request` with `kind == Auth`: anything else (another request kind, a `PasswordFailed` event, an idle or partial frame) is closed without any answer and the permit released. An admitted `Auth` takes the unchanged path and is one-shot. PAM writes its complete request right after `connect` and only then sends "Looking for face" through the application's conversation (GitHub #558), so a slow conversation no longer matters for the reserve. **Root peers** get the same 200 ms window for the first frame of a connection (`ROOT_FIRST_REQUEST_TIMEOUT_MS`, `limits::first_request_timeout`, GitHub #558): a setuid host whose conversation the invoker can block no longer holds an admitted, empty root connection for `connection_timeout`; later requests of a persistent root connection keep `connection_timeout`. **Per-invoker root connection cap** (security review 2026-11-10 `PAM-01`, GitHub #558): `SO_PEERCRED` reports a peer's *effective* UID, so a setuid-root PAM host (`sudo`, `su -`, `polkit-agent-helper-1`) is an euid-0 peer whatever account launched it, and was previously bounded only by the global capacity — one unprivileged account's setuid hosts could occupy the whole capacity, root reserve included. `crates/admission/src/peer_origin.rs::classify_root_peer_origin` resolves the peer's **real** UID from a bounded 4 KiB prefix of `/proc/<pid>/status` (`Uid:` field 0, `O_NOFOLLOW | O_CLOEXEC`, complete lines only; the `status` effective UID must match the `SO_PEERCRED` UID, a PID-reuse guard) and classifies it `RootPeerOrigin::Root` (real UID 0), `Setuid(uid)` (real UID = the unprivileged invoker) or `Unknown` (unresolvable). `PeerConnectionLimiter::try_acquire_root` admits `Setuid(uid)` origins at `ROOT_CONNECTIONS_PER_INVOKER = 2` concurrent connections per invoking account (not configurable), refusing the `(N+1)`-th with `ConnectionRejection::RootInvokerCap`, which renders as `"per-invoker root connection cap reached"` and goes through the same throttled `warn` as every other rejection; the stream is closed without reading or answering, so `pam_soos.so` reads EOF and returns `PAM_IGNORE`. `Root` and `Unknown` origins are admitted exactly as before — uncapped up to the global capacity, the root reserve still reachable — because every unresolvable case (`MissingPid`, `Unreadable`, `Malformed`, `Mismatch`) **fails open** to `Unknown`: a legitimate root PAM host (`gdm-session-worker`, `login`) is never refused on a procfs anomaly, and a refusal on admission can only ever yield `PAM_IGNORE` (never fails closed on the login path). The `/proc/<pid>/status` read runs synchronously on the Tokio worker before the permit is taken (one `openat` plus a bounded read of at most 4 KiB), so it adds no part of the 200 ms first-frame window. **Subordinate UIDs** (GitHub #514): a member of group `soos` keeps the group in a user namespace, so every UID inside an `/etc/subuid` range (and `(uid_t)-1`) is classified `PeerAccount::Subordinate` before admission; all of them together hold at most one regular connection (`SUBORDINATE_BUCKET_CONNECTIONS`) and never the auth-reserved one (`crates/admission/src/subordinate_ids.rs`: bounded read, re-read only when the file changes, last good set kept on an invalid file; ranges served only by NSS are not seen). Every client-attributable rejection line goes through one dispatcher-wide log throttle (5 lines per 10 s, the next emitted line carries `suppressed`, GitHub #521). The limiter table holds only UIDs with a connection in use, so it is bounded by the capacity.
3. An admitted connection serves requests until the client closes it, it stays idle past `connection_timeout`, `max_requests_per_connection` requests were served, or `max_connection_lifetime` has elapsed (checked before each read, so the worst-case lifetime is the cap plus one request/response cycle).
4. An `Auth` request is one-shot: the daemon closes the connection right after writing its `Response` (the PAM client already drops it). `Status`, `PreviewFrame` and events may share one connection within the caps; `soos-gui` reconnects transparently (200 ms) when the daemon closes its preview connection.

### `PasswordSucceeded` event (face back-off reset, GitHub #507)

`EventKind::PasswordSucceeded` ends the terminal "password required" state of the escalating face back-off (`Docs/DAEMON.md` §1.4 `[pipeline.face_backoff]`). `ConnectionDispatcher::apply_password_succeeded` honours it **only from a root peer** (kernel `SO_PEERCRED` UID 0) and only for the UID the event names in `uid`: a reset signal any peer can send is forgeable (caveat `G202-01`), and an unprivileged peer, even one naming its own UID, is exactly the attacker the escalation exists to stop, so it is ignored (`debug` log, no response, no quota, no evidence). An event without `uid` resets nothing. The event carries no credential and no secret; it consumes none of the `PasswordFailed` quota and never captures a snapshot. The PAM module sends it from `pam_sm_setcred` (`PAM_ESTABLISH_CRED` or `PAM_REINITIALIZE_CRED`) only when the face line of the same PAM transaction was asked for that UID and did not get a soos `Allow` (`Docs/PAM_MODULE.md` §6; GitHub #925, #926), bounded by the same 20 ms budget as every event. A daemon older than this change cannot decode kind `1` and drops the connection, which only keeps face refused (fail closed).

### `PasswordFailed` event quota

`EventKind::PasswordFailed` events go through `soos_daemon::event_gate::EventGate` (GitHub #511, #514, #529; ADR 2026-11-20), in this order: with evidence enabled, a missing camera capture drops the event before any quota is consumed; an event of a remote-login service (`sshd`, `dropbear`, `cockpit`, `xrdp-sesman`, `remote`) never captures and consumes nothing; the target UID is authorized against the kernel peer UID (GitHub #175): a root peer (sudo, su, login, gdm-session-worker, polkit-agent-helper-1) may report for any UID, any other peer only for itself (`uid` absent or equal to its `SO_PEERCRED` UID); the quota (`soos_policy::RateLimiter` sliding windows, 256 tracked keys each) is counted per PAM service (16 limiters plus one shared overflow) and per target UID for root peers, and per account for other peers (one key for every subordinate UID); finally an unprivileged peer must own a local seat session. A dropped event logs a throttled `warn` with `peer_uid` and a value-free reason code, and no camera snapshot is taken. The snapshot reason is `PasswordFailed:<service>` (service reduced to `[A-Za-z0-9._-]`, at most 64 bytes). Events carry no response, so nothing changes on the wire.

---

## 12. Client Message Tag and Frame Classification (GitHub #204)

Client-to-daemon frames (`Request`, `Event`) share one socket and codec v1 has no type field, so the daemon used to double-decode every payload and pick a handler by comparing `uid_hint` with the peer UID (review finding DMN-15). Every first-party client now appends a one-byte **message tag trailer** (`soos_protocol::message`):

```
u32 BE length | postcard(Request | Event) | message_tag:u8
```

| Tag | Constant | Message |
|---|---|---|
| `0xA0` | `MESSAGE_TAG_REQUEST` | `Request` (`Auth`, `Status`, `PreviewFrame`, `LockState`) |
| `0xA1` | `MESSAGE_TAG_EVENT` | `Event` (`PasswordFailed`, `PasswordSucceeded`) |

`encode_request` / `encode_event` produce tagged frames (bounded by `MAX_MESSAGE_SIZE`, trailer included); `pam_soos.so`, `soos-admin` (`status`, `test-pam`) and `soos-gui` (preview) use them. Responses are unchanged.

`decode_client_message` classifies every payload by protocol rule, never by a heuristic:

1. **Last byte `>= 0x80`: tagged frame.** A complete codec v1 `Request` or `Event` always ends with the terminating byte of the `u64` varint of its last field, whose high bit is clear, so a tag can never be mistaken for a legacy frame. The tag alone selects the type; the body must decode exactly (no trailing byte) as that type. Unknown tags (`MessageError::UnknownTag`) and mismatches (`Malformed`) are rejected. The Docker mock daemon (`tests/docker/mock_daemon.py`) drops an unknown-tag frame the same way, without a response (GitHub #285).
2. **Last byte `< 0x80`: legacy untagged v1 frame.** Accepted only when it decodes exactly as one type; a payload decoding as both `Request` and `Event` is rejected (`MessageError::Ambiguous`). Keeping this path is an owner decision (ADR 2026-10-01 "Untagged Legacy Client Frames Stay Accepted", GitHub #287), pinned by `crates/daemon/tests/it/wire_discriminator_tests.rs::test_204_legacy_untagged_status_request_still_served`; removing it requires a new ADR and a change to that test.

A rejected frame closes the connection without running any handler and without a response (the PAM module then returns `PAM_IGNORE`).

**Compatibility and migration.** `CURRENT_VERSION` stays `1` and the message body is byte-identical to codec v1: a lenient v1 reader (`postcard::from_bytes::<Request>`) ignores the trailer and the strict `codec::decode::<Request>` accepts exactly the matching tag (§2), and the daemon keeps serving untagged v1 clients. A tagged client talking to a daemon older than this change is rejected as malformed and fails closed to the password; `pam_soos.so` and `soos-daemon` ship in the same package and must be upgraded together. The fuzz target `decode_client_message` (`crates/protocol/fuzz/`) and the proptest suite `crates/protocol/tests/client_message_tests.rs` cover the classification.

## 13. Atomic `Auth` Rate-Limit Reservation (GitHub #200)

The per-UID `Auth` limit (`soos_policy::RateLimiter` inside the `AuthorizationEngine`) is reserved once per request with `AuthorizationEngine::record_attempt` under the policy **write** lock, after the deadline check and before the camera wake, enrollment lookup and vision work. A rejected reservation answers `ProtocolError` / `RateLimited` immediately. Nothing is recorded after the consensus loop, so concurrent requests can never all pass the last remaining attempt (review finding DMN-10), and requests ending early (not enrolled, camera unavailable, cancelled) still count against the window.

## 14. Read-Only Lock-Screen State (`RequestKind::LockState`, GitHub #380)

PR 1 of the lock-screen widget epic (#352; ADR 2026-10-13 "Read-Only Lock-Screen State Channel"). A widget drawn by the screen locker (the locked user's process) asks the daemon whether a face scan of that user is running or has just failed, so it can animate. It never controls anything.

**Request.** A standard tagged `Request` with `kind = LockState` (wire 3); `uid_hint` is the UID whose state is asked; `service` and `deadline_monotonic_ns` are validated (§2) but not otherwise used. Not one-shot: one persistent connection may poll, within the per-UID connection cap, `max_requests_per_connection` (1024) and `max_connection_lifetime` (30 s) of §11. The auth-reserved connection refuses it like every non-`Auth` message (§11): the refusal happens at first-frame classification, not at accept (the admission class is chosen from `SO_PEERCRED` before any byte is read), and before any `LockState` processing, so no `LockState` quota is consumed, the snapshot is not read, nothing is answered and the reserve permit is released at once (matrix LRR1–LRR3).

**Daemon decision order** (`ConnectionDispatcher::handle_lock_state_request`, after wire validation and the `SO_PEERCRED` check):

| Step | Check | Result on failure |
|---|---|---|
| 1 | Wire validation (`Request::validate`) | `Response` `ProtocolError` / `MalformedRequest` |
| 2 | An unprivileged peer asks only for its own UID (`SO_PEERCRED` UID == `uid_hint`); root may ask for any UID (diagnostics) | `Response` `ProtocolError` / `UidMismatch` |
| 3 | Monotonic clock | `LockStateResponse { Idle, 0 }`, nothing recorded |
| 4 | Per-peer-UID quota `LOCK_STATE_MAX_REQUESTS_PER_SEC` (8) per `LOCK_STATE_RATE_WINDOW_NS` (1 s), `LOCK_STATE_MAX_TRACKED_UIDS` (64, least recently used evicted); its own limiter, never the authentication limiter | `Response` `ProtocolError` / `RateLimited` (logged at `debug` only) |
| 5 | `uid_hint` owns a local seat session (the preview predicate, ADR 2026-10-07 LC-3a), checked on the blocking pool under `LOCK_STATE_SESSION_CHECK_TIMEOUT_MS` (250 ms) | `LockStateResponse { Idle, 0 }` (also on expiry): no data and no hint about any other session |
| 6 | Snapshot view of `uid_hint`, plus the device-wide remote view flag (GitHub #763) | `LockStateResponse` |

The read path never records an authentication attempt, wakes the camera, runs an inference, registers PAM priority, touches presence timing or unlocks anything.

**What publishes.** The PAM `Auth` path publishes `Scanning` after the attempt is reserved and the template is found, right before the camera wake (requests refused earlier publish nothing); the presence worker publishes `Scanning` after it records its attempt. Only `Allow` / a presence unlock ends as recognized, which reads `Idle` (there is no success value; the session unlocking is the signal). Every other end after the scan started (`Deny` of any reason, PAD reject included, no face, multiple faces, low score, camera not ready, aborted consensus, timeout, a presence refusal after a match) reads `NotRecognized`. A preempted, stopped or abandoned scan reads `Idle`.

**Intent prompt** (GitHub #680, ADR 2026-12-12 "Deliberate Eye Gesture as the Presence Intent Signal", amendment "Double Blink Wired Behind an Eye-State Trait"). With `[presence] presence_intent = "double_blink"`, a presence scan publishes `AwaitingIntent` ("Blink twice to unlock") **instead of** `Scanning` for its whole running phase, from its start, whatever the face check decides: the prompt never says that the face matched or passed PAD, so it opens no oracle. Its end follows the same rules as any scan (an unlock reads `Idle`, any other end `NotRecognized`), and its reveal floor and the worker's post-scan hold grow by `INTENT_BURST_BUDGET_MS` (3 090 ms, the gesture window plus one inference and one frame poll), so an early veto during the burst is not observable either. The PAM `Auth` path never publishes it. `MAX_SCANNING_MS` still bounds it (the longest intent scan, about 6.3 s, stays below 10 s).

**Old readers.** The state byte 3 is new: a reader built before GitHub #680 decodes it as an error, which every shipped client renders as unavailable, drawn exactly like `Idle` (`soos-lockstatus`, `soos-lock-widget`), or ignores as a bad line (the GNOME Shell extension keeps its last view). No reader can ever read it as a success: there is no success value on the wire. `CURRENT_VERSION` is unchanged; a daemon only sends byte 3 when the owner opted in.

**Reveal floor and hold** (`crates/daemon/src/lock_state.rs`). Every scan end becomes visible only at `max(end, start + NOT_RECOGNIZED_REVEAL_FLOOR_MS)`; before that the scan reads `Scanning` with the sequence of its begin. `NOT_RECOGNIZED_REVEAL_FLOOR_MS` = `MAX_CAMERA_WAKE_WAIT_MS + PRESENCE_WAKE_SETTLE_MS + DECISION_BUDGET_MS + RESPONSE_WRITE_MARGIN_MS + REVEAL_FLOOR_MARGIN_MS` = 1200 + 1000 + 900 + 50 + 90 = 3240 ms: the longest regular non-matching presence scan plus `REVEAL_FLOOR_MARGIN_MS` (`DEFAULT_INFERENCE_ESTIMATE_MS + FRAME_POLL_INTERVAL_MS` = 90 ms, one inference finishing after its admission estimate plus one frame poll), so a presentation-attack veto (which stops at the first capture) is indistinguishable from a full non-match at the locked screen. **The presence cadence does not leak the end either**: after every presence scan that did not unlock, the worker holds until that scan's start plus the floor before its usual `LOCK_POLL_INTERVAL_MS` pause (`PresenceWorker::post_scan_hold`), so the next scan starts at the same offset from the previous start (about floor + 1 s) whatever the previous end; an unlock is not delayed. The floor covers presence scans ending before a match and PAM scans at the shipped `timeout_ms=2500`; a longer PAM `timeout_ms` or a presence refusal after a match may be revealed later, at its end (accepted in the ADR). A revealed `NotRecognized` reads `Idle` after `NOT_RECOGNIZED_HOLD_MS` (3000 ms); a scan still running after `MAX_SCANNING_MS` (10 000 ms) reads `Idle`.

**Sequence.** `sequence` is per UID: `2 × scans − 1` while the current scan's end is hidden, `2 × scans` once it is visible, `0` when nothing was ever published. A new scan always advances it the same way, whether the scan it replaces had already ended or not. It restarts when the daemon restarts or forgets the UID (the board holds `MAX_LOCK_STATE_UIDS` = 32 UIDs and evicts the least recently active one), so a client treats a **lower** value as a new epoch and never compares values across epochs.

**Client contract** (for the PR 2 bridge). Decode the answer strictly as `LockStateResponse` first, then as `Response` (a refusal); the two never decode as each other (37+ versus at most 13 payload bytes, strict codec). Use at most one connection, reconnect before the 30 s lifetime and the 1024-request cap, poll at most 4 Hz, and back off on a refusal or a closed connection. A daemon older than #380 cannot decode `kind = 3`, closes the connection without an answer and logs a warning: the client must render that as unavailable and back off.

**Client implementation** (GitHub #401, ADR 2026-10-15 "Lock-Screen Adapters for swaylock-plugin and hyprlock"). `soos-lockstatus` (`crates/lockstatus/src/client.rs`) sends one tagged `LockState` request per connection (`service` = `soos-lockstatus`, `uid_hint` = the caller's real UID, `deadline_monotonic_ns` = `CLOCK_MONOTONIC` + the budget left of the 250 ms poll budget after the coordination lock, at least 50 ms) under one cumulative deadline (non-blocking connect, re-armed `SO_SNDTIMEO`/`SO_RCVTIMEO`), refuses a zero or oversize length before allocating, decodes `LockStateResponse` first and a refusal `Response` second (any verdict, `Allow` included, is a refusal), and closes the connection. Every client process of a user (`--once`, `--watch`, `soos-lock-widget`) is serialized by an exclusive `flock` on `$XDG_RUNTIME_DIR/soos-lockstatus.lock`, which also caches the last answer for 250 ms and the 1 s / 2 s / 4 s back-off after failures: at most one connection per user at a time and about 4 requests per second in total. Details: `Docs/LOCKSCREEN_WIDGET.md` §7.

**Verification.** `crates/protocol/tests/lock_state_tests.rs` (wire values, raw state byte, bound, strictness, exclusivity, proptest), the fuzz target `decode_lock_state`, `crates/daemon/tests/it/lock_state_board_tests.rs`, `lock_state_dispatcher_tests.rs`, `lock_state_presence_tests.rs` and `tests/invariants/src/lock_state_contract.rs`.

### 14.1 Face-in-view bit (`RequestKind::LockStateFace`, GitHub #840)

ADR 2026-12-20 "Face-in-View Signal for the Lock-Screen Eyes". The opt-in lock-screen eyes show their scan look only when a face is actually in front of the camera, so the bridge asks with `kind = LockStateFace` (wire 6) instead of `LockState`. The daemon serves it from exactly the read path above (same steps 1 to 6, same per-UID quota shared with `LockState`, same neutral answer) and answers a `LockStateFaceResponse`: the `LockStateResponse` fields plus `face_in_view`.

**What the bit means.** The face detector saw a face during the current scan of `uid_hint`: any capture whose result is a face, whatever follows the detection (one face live or not, matching or not, several faces, a quality-gate rejection, a face too far, a presentation-attack refusal, an error of a later stage). No face, a face below the detector confidence, an input error before the detection and an inference error (stage unknown; it aborts the scan) are not hits. A PAM capture whose inference is cut off by the request deadline (ADR 2026-12-26 "A Face Denial Never Waits for a Late Inference") counts as a hit whatever was in front of the camera: only a live face is slowed by the embedding step, so leaving the bit unset would say that it was not a spoof. The bit never depends on the presentation-attack result, the match, a score or an identity.

**When it is visible.** Only the first hit of a scan counts (at most one rising edge per scan). It becomes visible at `max(inference start + FACE_IN_VIEW_REVEAL_DELAY_MS, result time)`, with `FACE_IN_VIEW_REVEAL_DELAY_MS` = 400 ms (for a capture cut off by the request deadline, that deadline replaces the result time), so the shorter processing of a capture refused by presentation-attack detection (no embedding step) is not observable as long as one inference takes less than 400 ms; a longer inference shows its own duration (accepted in the ADR). It stays set until the scan's end is revealed by the reveal rule above (or the scan goes stale after `MAX_SCANNING_MS`), so an early veto and a full-length non-match have the same face timeline. Only the PAM `Auth` and presence scans produce it (`consensus::observe_faces`), never the absence-lock probe.

**Old daemons and readers.** A daemon older than this kind closes the connection on it; `soos-lockstatus` then asks the same poll with `LockState` (no signal) and does not send `LockStateFace` again for 30 s. `pam_soos.so`, `soos-lock-widget`, `soos-gui` and `soos-remote` never send it.

## 15. Security Key PIN Blind Relay (GitHub #817 PR 3)

ADR 2026-12-12 "Physical Security Key PIN Blind Relay and Unlock Modes"; types in
`crates/protocol/src/key_relay.rs`. With `[hwkey] mode` other than `off` (`Docs/DAEMON.md`), the
daemon may answer an `Auth` request with a relay instead of a `Response`, on the same one-shot
connection. The PIN never crosses the socket in any form: `pam_soos.so` asks it through the PAM
conversation (`PAM_PROMPT_ECHO_OFF`) and runs the CTAP2 PIN/UV auth protocol 2 key agreement
itself; an honest daemon relays ciphertexts it cannot read.

**Threat model.** `pinHashEnc` is encrypted for the key-agreement point the daemon forwards,
and the PAM module cannot authenticate that point: a compromised root daemon could substitute
its own point and learn `LEFT(SHA-256(PIN), 16)`, which is PIN-equivalent towards the key. This
is accepted, since root can read the PAM process memory anyway. The relay protects the PIN
against a daemon that logs or keeps what it relays, and, with the `SO_PEERCRED` root check
below, against a non-root impostor on the socket; it does not protect against a compromised
root. The daemon forwards only the point of a device that first proved, with a verified silent
assertion, that it holds an enrolled credential (GitHub #928). A device that can forward the
probe to the genuine key (placed inline, for example) passes that proof and can still swap the
point.

**Opt-in prompt and retry floor** (review MAJOR-2). The module asks a PIN only on a stack whose
`pam_soos.so` line carries the `key_pin` argument (off by default, `Docs/PAM_MODULE.md`); on any
other stack a `KeyPinChallenge` ends the exchange at once with `PAM_IGNORE`, before any prompt.
Screen lockers that answer every hidden prompt with the typed password (`swaylock`,
`swaylock-plugin`) must never carry `key_pin`. Independently, the daemon reads the key's PIN
retries (`getPinRetries`) before sending the challenge and never relays a PIN to a key with
fewer than `KEY_MIN_PIN_RETRIES` (3) left (`Deny` / `PolicyRefused`, no prompt): wrong PINs can
never block the key.

| Step | Direction | Message | Tag | Payload (fixed size) |
|---|---|---|---|---|
| 1 | PAM → daemon | `Request` (`Auth`) | `0xA0` | unchanged |
| 2 | daemon → PAM | `KeyPinChallenge` | `0xB0` | version, `request_id`, `pin_protocol` (2), key-agreement point x, y (32 + 32 bytes); 99 bytes |
| 3 | PAM → daemon | `KeyPinHash` | `0xA2` | version, `request_id`, platform point x, y, `pinHashEnc` (IV 16 + one AES block); 130 bytes |
| 4 | daemon → PAM | `KeyPinToken` | `0xB1` | version, `request_id`, `clientDataHash` (32), token IV (16), encrypted PIN token (32); 114 bytes |
| 5 | PAM → daemon | `KeyPinParam` | `0xA3` | version, `request_id`, `pinUvAuthParam` (HMAC-SHA-256, 32); 66 bytes |
| 6 | daemon → PAM | `Response` | untagged | the final verdict, checked exactly as today (version, `matches_request`, deadline, suspend, freshness) |

**Framing and strictness.** Every relay message is a length-prefixed codec v1 frame with a
one-byte tag trailer (`>= 0x80`; the last byte of an untagged `Response` is a varint byte
`< 0x80`). `decode_daemon_reply` reads a daemon payload as an untagged `Response` or a tagged
`KeyPinChallenge` / `KeyPinToken`; `decode_key_pin_hash` and `decode_key_pin_param` accept only
their own tag. Bodies are consumed exactly (no trailing byte, no doubled tag). The client
classifier `decode_client_message` refuses `0xA2` and `0xA3` (`UnknownTag`), so a relay message
on a fresh connection is closed without an answer. Each message carries `CURRENT_VERSION` and the
`request_id` of the `Auth` request (`continues`): a message of another exchange is refused.
`Debug` output is redacted and every message is zeroized on drop. Property tests and a
never-panic fuzz of the decoders: `crates/protocol/tests/key_relay_tests.rs` (HWK24).

**Bounds.** The PAM module reads the challenge under the clamped `timeout_ms` budget of the
request; the PIN prompt is human time and is not charged to it; every later socket step (PIN
hash, token, parameter and the final answer, the touch included) runs under a fresh clamped
`timeout_ms` budget. Before the PIN hash is written, the module checks again with `SO_PEERCRED`
that the daemon end runs as root (only the never-shipped `test-daemon-uid` feature relaxes it).
The daemon waits for the PIN hash at most `KEY_PIN_ENTRY_TIMEOUT_MS` (60 s); every other step,
the touch included, is bounded by `connection_timeout`. Any refusal (wrong PIN, blocked key, no
enrolled key plugged, malformed or foreign relay message) is a final `Response` that is not
`Allow`; a failed connection ends without an answer. Both fall back to `PAM_IGNORE`.

**Compatibility.** With `mode = off` (the default) no relay message is ever sent and every `Auth`
answer is byte-identical. A PAM module older than #817 PR 3 cannot decode a `KeyPinChallenge`
and falls back to `PAM_IGNORE`, never to success. The relay is only started by a daemon frame
ending with `0xB0`; any other tagged frame is decoded as before and refused.

## 16. Sonar Verdict Report (GitHub #819 PR 3)

ADR 2026-12-19 "Experimental Ultrasonic Sonar Presence Sensing", amendment "PR 3"; types in
`crates/protocol/src/sonar.rs`. The experimental, opt-in sonar helper `soos-sonar-helper` of the
session owner sends one-way verdict reports on the daemon socket while `[presence]
sonar_enabled = true` (`Docs/DAEMON.md` §6.7). The daemon never answers a report.

**Frame.** 13 bytes: the codec v1 length prefix (`9`), the fixed 8-byte body of PR 2 and the
tag `MESSAGE_TAG_SONAR_REPORT` (`0xA4`):

| Offset | Field | Value |
|---|---|---|
| 0 | magic | `0x53` |
| 1 | version | `1` |
| 2 | verdict | `1` present, `2` absent, `3` approaching, `4` leaving, `5` unknown |
| 3 | cause | `0` on a definite verdict; `1..=8` on unknown (settling, wrong-length, non-finite, clipped, silent, output-changed, route-not-internal, audio-unavailable) |
| 4–7 | `seq` | `u32` little endian |

No sample, level, score, device, time or UID crosses: the daemon takes the UID from
`SO_PEERCRED`. Like the PIN relay messages (§15), a report is not a `ClientMessage`:
`decode_client_message` refuses its tag (`UnknownTag(0xA4)`), and the dispatcher decodes a
payload ending with `0xA4` with `decode_sonar_report` only, strictly (exact body length, header
and codes; a cause on a definite verdict, an unknown without a cause, or any other code is
`Malformed`). On the auth-reserved connection it is refused like every non-`Auth` message.

**Admission** (`crates/daemon/src/sonar_report.rs`, in this order; any refusal closes the
connection without an answer and records nothing): the sonar is on; the peer is neither root
nor a subordinate account; the monotonic and boot clocks read; the per-UID quota
`SONAR_MAX_REPORTS_PER_SEC` (8) per `SONAR_RATE_WINDOW_NS` (1 s), `SONAR_MAX_TRACKED_UIDS` (16);
the peer UID owns a local seat session (blocking pool, `SONAR_SESSION_CHECK_TIMEOUT_MS` = 250 ms);
`seq` is strictly greater than the previous admitted report of the connection (the first one of
a connection is any; the helper opens one connection per report, so the sequence is only a
sanity check on a connection, never a replay guard: every reporter is the owner's own UID). The verdict class is then kept under the peer UID with its
`CLOCK_BOOTTIME` receive time (`SonarBoard`, at most 8 UIDs).

**Client** (`crates/sonar-helper/src/link.rs`). **One connection per report**: connect to
`/run/soos/daemon.sock`, write the 13-byte frame, close. The helper never holds a connection
between two reports, so it never keeps one of the owner's `max_connections_per_uid` (2) slots of
§11 that the GUI preview and the lock-screen pollers share. A frame goes out at once on a verdict
change (at most every 250 ms) and the latest verdict again every second (the daemon treats a
report older than 3 s as stale). The connect is bounded by `CONNECT_TIMEOUT_MS` (250 ms; it runs
on a short-lived thread, at most one at a time, because std has no connect timeout for Unix
sockets), the write by `WRITE_TIMEOUT_MS` (250 ms), and stopping the sender waits at most
`SHUTDOWN_TIMEOUT_MS` (1 s). Any error drops that report; the next due report tries again.

**Verification.** `crates/protocol/tests/sonar_report_tests.rs`, the fuzz target
`decode_sonar_report`, `crates/daemon/tests/it/sonar_intake_tests.rs`,
`crates/sonar-helper/tests/it/link_tests.rs` and `tests/invariants/src/sonar_presence_contract.rs`
(matrix SPI1, SPI9–SPI12).

## 17. Remote Unlock Permit (`RequestKind::RemoteUnlockPermit`, GitHub #817)

Owner decision of 2026-12-19 on #817: with `[hwkey] mode` `key_only` or `key_and_face` the
companion's remote unlock is refused too. `soos-remote` sends one `Request` with
`kind = RemoteUnlockPermit` (wire index 5), its own UID in `uid_hint` and `service =
"soos-remote"`, on a short-lived connection, right before its `UnlockSession`. The daemon applies
wire validation and the `SO_PEERCRED` rule of `Auth`, then answers one standard `Response` from
`KeyMode::allows_remote_unlock`: `Allow`/`PolicyRefused` (permitted; not a biometric match) or
`Deny`/`PolicyRefused` (the mode requires the key). Nothing else happens: no attempt, no camera
wake, no inference, no unlock. The companion checks that the daemon peer is root and that the
reply is bound to the request and fresh; any other answer is an error and the unlock is refused
(`503 unavailable`). **Compatibility**: a daemon older than this change cannot decode index 5
and rejects the request as malformed, so with an older daemon every remote unlock is refused
until both are updated (fail closed); the PAM module never sends this kind. **Since GitHub #684**
(owner decision of 2026-12-23), with `[proximity] tap_unlock = true` a permitting mode is followed
by the rate limit shared with the proximity tap unlock (§19): the permit is then recorded as an
unlock attempt of `uid_hint`, and the answers `Deny`/`RateLimited` and `Unavailable`/`RateLimited`
of §19 can come back. With `tap_unlock = false` (the default) this kind is unchanged. **Since
GitHub #908** (owner decision 3 of 2026-12-23) an armed lost-mode latch, or an expired dead-man
window, is checked first and answers `Unavailable`/`PolicyRefused` (nothing recorded);
`soos-remote` maps it to its existing `403 unlock_disabled`, and an older companion reads it as an
error (`503`, fail closed).

## 18. Tap Unlock Notice (`RequestKind::TapUnlockNotice`, GitHub #684)

ADR 2026-12-19 "Proximity Tap Unlock: Signed Challenge From the Paired Phone", item (15). When the
daemon unlocks the owner's session after a verified tap on the paired phone
(`Docs/PROXIMITY_TAP_UNLOCK.md`), the owner's other devices are told by the activity notice of
`soos-remote`. The daemon has no push path and opens no connection to anyone, so `soos-remote`
asks: one `Request` with `kind = TapUnlockNotice` (wire index 7), its own UID in `uid_hint` and
`service = "soos-remote"`, on its own connection that it closes as soon as the answer is read
(one of the two connections the daemon admits per account, §11, held for a few milliseconds),
every 5 s while the daemon serves the kind and every 60 s otherwise, and only while its Web Push
is active. A request without a usable answer after a served one is retried every 5 s, at most 12
times in a row.

The daemon applies wire validation and the `SO_PEERCRED` rule of `Auth` (a peer only for its own
UID, root for any), then:

| Condition | Answer |
|---|---|
| `[proximity] tap_unlock = false` (the default): no record exists | `Response` `Deny`/`PolicyRefused` |
| the monotonic clock fails | `Response` `Unavailable`/`InternalError` |
| more than `TAP_NOTICE_MAX_REQUESTS_PER_SEC` = 2 requests per second from the peer UID | `Response` `ProtocolError`/`RateLimited` |
| otherwise | `TapUnlockNoticeResponse` of `uid_hint` (all zero for a UID without a tap unlock) |

Nothing else happens: no attempt, no camera wake, no inference, no unlock, no session lookup, and
never an `Allow`. The record is written by the tap driver after its `UnlockSession` call returned
(also after a timed-out call) and holds one entry: memory is constant. `sequence` restarts with
the daemon; `soos-remote` treats a lower value, or the same value with another time, as a new
epoch. The companion checks that the daemon peer is root and that the answer is bound to its
request; a refusal means "not served", any other answer is an error, and both only slow the
polling down. **Compatibility**: a daemon older than this change cannot decode index 7 and closes
the connection: for the companion that is a failed poll, and because such a daemon never served the
kind, the next one follows after 60 s; the PAM module never sends this kind.
Evidence: `crates/protocol/tests/tap_unlock_notice_tests.rs`,
`crates/daemon/tests/it/tap_unlock_notice_tests.rs`, `crates/remote/tests/it/tap_notice_tests.rs`
and `tests/invariants/src/tap_unlock_notice_contract.rs` (matrix PTN1–PTN14).

## 19. Remote Unlock Gate (`RequestKind::RemoteUnlockGate`, GitHub #684)

ADR 2026-12-19 "Proximity Tap Unlock: Signed Challenge From the Paired Phone", item (16) (owner
decision of 2026-12-23, option A). `soos-remote` sends one `Request` with `kind =
RemoteUnlockGate` (wire index 8), its own UID in `uid_hint` and `service = "soos-remote"`, where it
sent `RemoteUnlockPermit` (§17): on a short-lived connection, right before its `UnlockSession`,
only for an authenticated request that would otherwise unlock. The daemon applies wire validation
and the `SO_PEERCRED` rule of `Auth`, then:

| Condition | Answer |
|---|---|
| lost mode is armed, or the dead-man window has expired (GitHub #908; checked first) | `Unavailable`/`PolicyRefused` (no state read or written) |
| `[hwkey] mode` requires the security key | `Deny`/`PolicyRefused` (no state read or written) |
| `[proximity] tap_unlock = false` (the default): no shared state exists | `Allow`/`PolicyRefused` (exactly §17) |
| the monotonic clock fails, or the shared state is unusable | `Unavailable`/`InternalError` |
| the tap path of `uid_hint` is locked out | `Unavailable`/`RateLimited` |
| an unlock attempt of `uid_hint` on either path less than 2 s ago, a tap unlock of `uid_hint` in flight, or 16 other accounts holding a fresh permit | `Deny`/`RateLimited` |
| otherwise | `Allow`/`PolicyRefused`, recorded as an unlock attempt of `uid_hint` |

`RemoteUnlockPermit` (§17) applies the same rows when tap unlock is on, so both kinds answer alike;
this one lets the companion tell a daemon older than it. No camera wake, no inference, no unlock;
logged at `debug` only. **Compatibility**: a daemon older than this change cannot decode index 8
and closes the connection unanswered; only on a connection closed before the first byte of a
reply does `soos-remote` send one `RemoteUnlockPermit` request instead (which, on a daemon that
knows index 8, carries the same limit). A companion older than this change keeps sending
`RemoteUnlockPermit` and reads the two `RateLimited` answers as errors (`503`). The PAM module
never sends this kind. Evidence: `crates/protocol/tests/remote_unlock_gate_tests.rs`,
`crates/daemon/tests/it/remote_unlock_gate_tests.rs`, `crates/remote/tests/it/unlock_gate_tests.rs`
and `tests/invariants/src/tap_unlock_shared_limit_contract.rs` (matrix PTS1–PTS12).

## 20. Lost-Mode Sign (`RequestKind::LostModeSign`, GitHub #908)

ADR 2026-12-23 "Lost Mode Survives a Reboot, Locks on Arming and Refuses the Remote Unlock",
amendment "Lock-screen sign" (owner decision 4 of 2026-12-23: discreet by default).
`soos-lockstatus --lost-mode` and `soos-lock-widget` send one `Request` with `kind =
LostModeSign` (wire index 9), their own UID in `uid_hint` and `service = "soos-lockstatus"`, on a
short-lived connection. The daemon applies wire validation and the `SO_PEERCRED` rule of `Auth`,
then the per-peer-UID lock-screen quota (`LOCK_STATE_MAX_REQUESTS_PER_SEC`, shared with §14;
beyond it, or on a clock failure, `ProtocolError`/`RateLimited`), and answers one
`LostModeSignResponse`: `version`, the 32-byte `request_id`, `marker` (`LOST_MODE_SIGN_MARKER`
= `0x4C4D`, whose varint starts above `0x7F` where a `Response` carries its verdict, so neither
decodes as the other), `show` (one byte) and `contact` (a string). `show` is true only while the
lost-mode latch is armed **and** `[lost_mode] lock_screen_sign = true`; `contact` is the
configured line then, and empty otherwise, so the answer of a daemon with the sign off is the same
bytes armed or not. The payload is at most `LOST_MODE_SIGN_RESPONSE_MAX_PAYLOAD` (295) bytes; the
contact is at most 64 characters and 256 bytes, printable (`lost_mode_contact_is_valid`). Read-only:
no attempt, no camera, no unlock, and the dead-man rule is not evaluated. Clients accept the
answer only when it is current (version, marker, a valid contact that is empty unless `show`) and
bound to their request; anything else shows nothing. **Compatibility**: a daemon older than this
change cannot decode index 9 and closes the connection: the lock screen shows nothing. The PAM
module never sends this kind. Evidence: `crates/protocol/tests/lost_mode_sign_tests.rs`,
`crates/daemon/tests/it/lost_mode_sign_tests.rs`,
`crates/lockstatus/tests/lockstatus_lost_mode_tests.rs` (matrix LMS1–LMS7).

## 21. Last Way of Opening (`RequestKind::LastUnlock`, GitHub #921)

ADR 2026-12-26 "Last Way of Opening, Kept in the Memory of the Daemon". `soos-remote` asks how
soos last opened the session of its account, only with `unlock_history = true`: once per unlock, or one
probe every 10 minutes while the daemon does not answer (`Docs/REMOTE_COMPANION.md` section 2s). One `Request` with `kind = LastUnlock` (wire index 10), its own UID in
`uid_hint` and `service = "soos-remote"`. The daemon applies wire validation and the `SO_PEERCRED`
rule of `Auth`, then the per-peer-UID lock-screen quota (`LOCK_STATE_MAX_REQUESTS_PER_SEC`, shared
with §14 and §20; beyond it, or when the clock of the quota fails, `ProtocolError`/`RateLimited`), and
answers one `LastUnlockResponse`:

| Field | Meaning |
|---|---|
| `version`, `request_id` | as every answer |
| `marker` | `LAST_UNLOCK_MARKER` = `0x4C55`. Its varint starts above `0x7F` where a `Response` carries its verdict, so neither decodes as the other. `LostModeSignResponse` has its own marker at the same place |
| `grant` | absent, or `method` (`UnlockMethod`: `Face` 0, `Arrival` 1, `Tap` 2, `SecurityKey` 3, `UsbStick` 4) and `boot_ms` (`CLOCK_BOOTTIME` in milliseconds, read before the yes was given) |

The payload is at most `LAST_UNLOCK_RESPONSE_MAX_PAYLOAD` (48) bytes. The answer has no `grant` when
soos opened nothing for the account in the last 30 seconds, or when the boot clock fails. No method
names a password, because soos never knows one for certain. The answer is **information, never an
authorization**: it proves that a check passed, not that the session opened. It is never
`Verdict::Allow` and does not say why there is no method. A client accepts it only when
`is_current()` and `matches_request()` hold.

**Compatibility**: `CURRENT_VERSION` stays 1. A daemon older than this change cannot decode index 10,
closes the connection and writes a warning to its journal, so a client must not ask it at each unlock
(section 5.3 of the spec). The PAM module never sends this kind. Evidence:
`crates/protocol/tests/last_unlock_tests.rs`, `crates/daemon/tests/it/last_unlock_tests.rs` (matrix
ACT6–ACT11).
