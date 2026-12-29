# PAM Module Specification — `pam_soos.so`

## 1. Overview & Identity

`pam_soos.so` is a Linux-PAM dynamic shared library (`cdylib`) implementing local facial biometric verification.
It acts as a lightweight, unprivileged synchronous IPC client to `soos-daemon`.

- **Crate**: `crates/pam` (`soos-pam`)
- **Shared Object**: `pam_soos.so`
- **Bindings Engine**: `pam-bindings` 0.3.0 ([crates.io/crates/pam-bindings](https://crates.io/crates/pam-bindings))

---

## 2. Architectural Security Principles

1. **Zero Tokio / Asynchronous Runtime**:
   The module executes entirely within the memory and thread space of the calling PAM application (`sudo`, `login`, `gdm`, `swaylock`). Starting an asynchronous runtime (Tokio) inside a PAM shared library is strictly prohibited due to thread lifecycle hazards, signal interference, and process termination deadlocks. All socket operations use synchronous standard library primitives (`std::os::unix::net::UnixStream`).

2. **Strict Latency Budget & Non-Blocking Connection**:
   - Authentication request: one cumulative deadline derived from the clamped `timeout_ms` (default 1000 ms, range 10–5000 ms) covering connect, send request and await verdict; every `read()` / `write()` re-arms the socket timeout with the budget left (see §6).
   - Telemetry notification (`event=password-failed`): strict 20ms ceiling.
   - Connection to the daemon socket utilizes non-blocking `connect()` with `libc::poll` to guarantee the client never hangs on frozen daemons or full backlogs.

3. **Fail-Closed Default (`PAM_IGNORE`)**:
   Any network timeout, protocol error, daemon unavailability, or crash degrades silently to `PAM_IGNORE` (Linux-PAM return code 25). `PAM_SUCCESS` is rendered exclusively upon receiving `Verdict::Allow`. Under no circumstances can an error or panic yield `PAM_SUCCESS`.

4. **Panic Safety & Syslog Alerting**:
   Every entrypoint and argument parsing routine (`parse_argv`, `parse_cstrs`) is wrapped in `catch_unwind(AssertUnwindSafe(...))` via `catch_c_entry`. Caught panics trigger bounded alerting to the system authentication facility (`LOG_AUTHPRIV | LOG_ERR`) and return `PAM_IGNORE`. Stderr output is suppressed to prevent graphical display manager crashes.
   This guarantee depends on the build profile: `catch_unwind` only catches anything when the artifact is compiled with `panic = "unwind"`. The root `Cargo.toml` therefore pins `[profile.release] panic = "unwind"` (ADR 2026-09-29, review finding PAM-01 / GitHub #148); `tests/invariants` fails if any profile reintroduces `abort` or if a packaging script selects another profile, and Docker matrix case T10 loads the release-built shared object with the opt-in `fault-injection` feature (`fault_inject=panic` / `fault_inject=overflow` PAM arguments, see `crates/pam/src/fault_injection.rs`) to prove that an in-module panic yields `PAM_IGNORE` and password fallback rather than killing the PAM host. The feature is never a default and never enabled by packaging or install scripts; production builds ignore the `fault_inject=` argument entirely.

5. **Local Session Binding (daemon-side, GitHub #160)**:
   The module sends only the target UID and the PAM service; the daemon decides whether the caller may use face at all. For a root PAM host (`su`, `sudo`, `sshd`, display manager, polkit helper) the daemon ties the request to the host's own logind session via the `SO_PEERCRED` PID and requires that session to belong to the target user and to be active, local (`REMOTE=0`) and seat-attached (`CLASS=user`). When the host process is in no session scope but under the target's systemd user manager (`user.slice/user-<uid>.slice/user@<uid>.service/`, where GNOME and KDE place terminals and the shell's polkit agent), the daemon allows face only if that `<uid>` is the target, the target owns such a local seat session, and the target owns no remote (SSH) session at that moment. Because `pam_soos.so` sits in the shared `auth` stacks (`common-auth`, `system-auth`), this is what keeps `su <user>` from another user's session, `sudo` over SSH and SSH logins from being verified against whoever sits in front of the camera; those callers get `PAM_IGNORE` and the password prompt. Before the daemon is even contacted, the module itself returns `PAM_IGNORE` silently when the PAM host serves a remote client: a non-empty `PAM_RHOST` other than `localhost`, `127.0.0.1` or `::1` (sshd, xrdp, cockpit). It then opens no connection and sends no conversation message, so an unauthenticated remote client cannot learn that soos is installed or whether the daemon runs (GitHub #562). The daemon session binding stays the authoritative check for every other caller. The initial GDM or TTY login (no session yet) always uses the password. The "no remote session" check only sees remote access that logind registered as a session: remote access **without** a logind session (for example `sshd` configured without `pam_systemd`, a remote shell started by a service, or any other daemon that runs commands as the target without creating a session) can still reach `user@<uid>.service` through the user bus (`systemd-run --user`) while the target sits at the desk, and is not detected. Residual risks (that one, the PID reuse window, a future `ProtectProc=invisible` hardening, lock-screen workers outside the user's session scope and user manager, malware already running as the user in the desktop) are recorded in ADR 2026-09-30 "Local Session Binding" and its amendment ADR 2026-09-30 "Session Policy Hardening Follow-ups" in `AI/DECISIONS.md`. Only the systemd-managed cgroup hierarchies (`0::` and `name=systemd`) are read for both the session scope and the user manager, and any unreadable sessions-directory entry denies (GitHub #276).

   **Hardware validation notes** (to confirm on real hosts, matrix LSB8 and DSF5; corrected by ADR 2026-11-20 "Security Documentation Corrections", GitHub #639): whether the face answers a polkit prompt (`pkexec`, GNOME/KDE authentication dialogs) depends on how `polkit-agent-helper-1` runs.
   - **Socket-activated helper** (polkit 127 or later, and only while `polkit-agent-helper.socket` is enabled): the helper runs as a `polkit-agent-helper@.service` instance in `system.slice`, in no session scope and not under a user manager, so the daemon refuses face (`caller_session_unresolved`) and the prompt falls back to the password.
   - **setuid helper** (polkit older than 127, which includes the polkit shipped by Debian 12, Ubuntu 24.04, Fedora 40 and RHEL 9, or any host where `polkit-agent-helper.socket` is masked or disabled): the user's polkit agent starts the setuid helper inside the user's session or user manager, the daemon accepts it under the rules above (the shell's polkit agent is an intended caller), and the **face can answer** the prompt when `pam_soos.so` is in the stack polkit uses (`common-auth` or `system-auth`).
   Check which mode a host uses with `systemctl is-active polkit-agent-helper.socket`: `active` means the socket mode; no such unit, or a masked or inactive one, means the setuid mode. The opt-in network lock (`Docs/NETWORK_LOCK.md` §7, GitHub #365) asks for the password only in the socket-activated mode; with the setuid helper its prompt also accepts the owner's face.

6. **Daemon End Authenticated With `SO_PEERCRED` (GitHub #731)**:
   Right after `connect_with_timeout` succeeds, and before the request nonce is drawn or a single byte is written, the client reads the kernel credentials of the server end (`getsockopt(SO_PEERCRED)`, `ipc::verify_daemon_peer`). The kernel records them when the listener calls `listen()`, so a process cannot forge them. When the server UID is not `PamConfig::daemon_uid` (`config::DAEMON_UID`, root), or the credentials cannot be read, the exchange stops with `IpcError::UntrustedDaemon`: the module returns `PAM_IGNORE`, shows no "Looking for face" message, sends nothing, and logs one `LOG_AUTHPRIV | LOG_WARNING` line naming the server UID and the expected UID. The same check guards the best-effort events (`event=password-failed`, `PasswordSucceeded` from `pam_sm_setcred`), so a failed-password report (UID, service) never reaches an impostor either. The daemon-side checks of #513 (socket directory mode, `enforce_root_owner`) only cover how `/run/soos` is provisioned; this check holds whatever the provisioning, including POSIX ACLs that grant write access to an otherwise `0750` directory. The check is one non-blocking `getsockopt` inside the existing deadline (ADR 2026-09-30); no Tokio, no `unwrap`. The expected UID is not a PAM argument: unprivileged tests set `PamConfig::daemon_uid` in code, and the C entry point tests use the PAM argument `daemon_uid=<uid>`, which exists only with the test-only `test-daemon-uid` feature of `soos-pam` (never a default, never enabled by packaging, install, Docker or CI build files; `tests/invariants` `pam_daemon_peer_contract`). Production builds report `daemon_uid=` as an unknown argument. The Docker PAM matrix runs its mock daemon as root and keeps passing with the default.

7. **Zero Secrets in Memory or Logs**:
   The module never inspects, captures, or transmits passwords. Syslog panic messages are strictly sanitized and never contain user data or IPC payloads. Requests, responses, nonces, and buffers implement `Zeroize` or `Zeroizing` for automatic, deterministic memory erasure on drop.

---

## 3. Integration with `pam-bindings` 0.3.0

The module implements the `PamHooks` trait provided by `pam-bindings`:

```rust
use pam_bindings::constants::{PamFlag, PamResultCode};
use pam_bindings::module::{PamHandle, PamHooks};

pub struct SoosPam;

impl PamHooks for SoosPam {
    fn sm_authenticate(
        pamh: &mut PamHandle,
        args: Vec<&CStr>,
        flags: PamFlag,
    ) -> PamResultCode {
        // Authenticates user via synchronous IPC to daemon; `flags` carries PAM_SILENT
    }

    fn sm_setcred(
        _pamh: &mut PamHandle,
        _args: Vec<&CStr>,
        _flags: PamFlag,
    ) -> PamResultCode {
        PamResultCode::PAM_IGNORE
    }
}
```

Standard PAM C ABI entrypoints (`pam_sm_authenticate`, `pam_sm_setcred`, `pam_sm_acct_mgmt`, `pam_sm_chauthtok`, `pam_sm_open_session`, `pam_sm_close_session`) are exported as `extern "C"` functions delegating to `SoosPam`. The `pam_hooks!` macro of `pam-bindings` is not used (its generated symbols are `unsafe`, read arguments with an unbounded `CStr::from_ptr` and have no `catch_unwind`); instead `pam_sm_authenticate` reads `argv` with the `MAX_ARG_LEN` bound (`config::collect_argv_logged`) and calls `SoosPam::sm_authenticate` for every non-null handle, so the `PamHooks` implementation is the production path (review PAM-16, GitHub #264). A null handle goes to the detached flow.

Both authentication entry points forward their Linux-PAM `flags` to
`SoosPam::authenticate_with_feedback(feedback, config, flags)`. The flow reaches libpam only
through the `PamFeedback` trait (`info` = `PAM_TEXT_INFO` conversation, `user` =
`pam_get_user`, `service` = `PAM_SERVICE` item; review PAM-07, GitHub #220), implemented for
`PamHandle` and for a detached no-handle value (whose PAM-user stand-in is the process UID,
GitHub #300); tests use a recorder
(`crates/pam/tests/pam_feedback_tests.rs`). `authenticate_with_config(Option<&mut PamHandle>,
config)` remains as the flag-less compatibility entry.

---

## 4. Syslog Panic Logging

Caught panics are dispatched to syslog via POSIX `libc::syslog(LOG_AUTHPRIV | LOG_ERR, ...)`:

```text
soos-pam: authentication panic caught at crates/pam/src/lib.rs:92:9: <panic payload>
```

- Location (file, line, column) is captured by a panic hook installed once per loaded image (`syslog::init_panic_hook`). The hook acts only while a soos entry point runs on the current thread (`syslog::catch_entry`, a thread-local depth counter): it records the location and prints nothing. Every other panic is forwarded to the hook that was installed before, so the module never takes over the host's panic output; the hook is never swapped per call, which stays race-free under concurrent PAM calls (review PAM-09, GitHub #263). `pam_soos.so` links its own libstd statically, so the hook lives in the module image.

Rejected PAM arguments are logged once each at `LOG_AUTHPRIV | LOG_WARNING` (`config::ConfigWarning`, review PAM-17, GitHub #265) and keep the safe default: unparsable `timeout_ms=` / `uid=`, a clamped `timeout_ms=`, an unknown `event=` value, an empty `socket_path=` / `socket=` / `service=` / `disable_if_file=`, an argument of 256 bytes or more, a null `argv` entry, more than 64 arguments, a non-UTF-8 argument, a `service=` longer than 64 bytes (now cut on a UTF-8 character boundary instead of falling back to `pam_soos`) and unknown arguments. A warning names the key only, never the rejected value; an unknown key is echoed only when it has at most 32 bytes of `[A-Za-z0-9_-]`:

```text
soos-pam: configuration: invalid value for PAM argument 'timeout_ms'; the default was kept
```
- All embedded nul characters (`\0`) are replaced to prevent C string truncations.
- Format specifier `"%s"` is used to eliminate format string injection attacks.

---

## 5. PAM Stack Configuration Example

Only the two `pam_soos.so` lines are added to a stack; every other rule keeps its stock control.
This shows the ordering, not a template: the verbatim per-distribution stacks are in
`Docs/DISTRIBUTION_DEPLOYMENT.md` §2–§5.

```pam
# Placed AFTER the pre-credential gates (e.g. pam_faillock.so preauth), BEFORE the password module
auth [success=done default=ignore] pam_soos.so

# The distribution's password module, unchanged (its success jump widened by one so that a
# correct password still reaches pam_env, pam_faillock.so authsucc and any later factor)

# Optional telemetry notification if the password failed
auth optional                      pam_soos.so event=password-failed timeout_ms=20

# The distribution's failure accounting, unchanged: a wrong password is still counted
auth [default=die]                 pam_faillock.so authfail
```

The primary control above is per distribution, not universal: Fedora/RHEL and the GDM managed
block use `[success=done default=ignore]` as shown; Debian/Ubuntu declares
`[success=end default=ignore]`, which `pam-auth-update` rewrites into a numeric jump onto the
generated success block (GitHub #574); Arch uses `[success=4 default=ignore]`. See
`Docs/DISTRIBUTION_DEPLOYMENT.md` §2–§5 for the verbatim per-distribution stacks.

### Security key PIN (`key_pin`, GitHub #817 PR 3)

With a daemon key mode (`[hwkey] mode`, `Docs/DAEMON.md`), the module may have to ask the
security key's PIN (the blind relay of `Docs/IPC_PROTOCOL.md` §15). It does so **only on a stack
whose `pam_soos.so` line carries the bare `key_pin` argument**; it is off by default, and without
it the module never prompts for a PIN and returns `PAM_IGNORE` when the daemon asks for one
(review MAJOR-2 of #817 PR 3).

- Enable it only where the application shows each PAM prompt to the user: `sudo`, `login`, `su`,
  a greeter with a real conversation (for example `greetd` with a proper UI).
- **Never** enable it on a screen locker that answers every hidden prompt with the password the
  user typed (`swaylock`, `swaylock-plugin`): the login password would be sent to the key as its
  PIN and spend its retries. The daemon also refuses to relay a PIN to a key with fewer than 3
  retries left, so such a mistake can never block the key, but it still costs attempts.
- A key mode also needs `timeout_ms` raised (up to 5000) so the touch fits the budget after the
  PIN; the PIN prompt itself is human time and is not charged to `timeout_ms` (ADR 2026-12-12
  "Physical Security Key PIN Blind Relay and Unlock Modes" item (4); the amendment of the
  2026-09-30 deadline ADR was approved by the owner on 2026-12-13).

```pam
auth [success=done default=ignore] pam_soos.so key_pin timeout_ms=5000
```

---

## 6. Non-Blocking Connect & Memory Zeroization

- **Non-Blocking Connect**: `connect_with_timeout` initializes an `AF_UNIX` socket with `SOCK_NONBLOCK` and calls `libc::connect`. In case of `EINPROGRESS`, `libc::poll` is executed with the remaining time budget (`remaining_budget`), ensuring that unresponsive daemons or full socket listen queues cannot block `pam_soos.so` past its configured `timeout_ms`. Once connected, the socket descriptor is converted into a standard `UnixStream` with non-blocking disabled, so subsequent reads/writes use `SO_RCVTIMEO` / `SO_SNDTIMEO`.
- **Cumulative Read/Write Deadline** (review PAM-02, GitHub #173): `SO_RCVTIMEO` / `SO_SNDTIMEO` bound a single syscall, not an exchange. `read_exact_before_deadline` and `write_all_before_deadline` therefore re-arm the socket timeout with the budget left (from one `ExchangeDeadline` started before UID resolution for authentication, or at the start of `notify_event`) before **every** `read()` / `write()`, retry `EINTR` only while budget remains, and a verdict whose last byte arrives after the deadline is discarded (`IpcError::Timeout` → `PAM_IGNORE`). A daemon that drip-feeds its response can no longer extend the PAM wait beyond `timeout_ms`.
- **One Deadline for Client and Daemon** (review PAM-10, GitHub #222): `ipc::ExchangeDeadline` captures the client budget start and the CLOCK_MONOTONIC `deadline_monotonic_ns` sent to the daemon at the same instant, before connect; the request carries exactly that value, so the daemon never keeps the camera busy after the client gave up. `poll()` budgets are rounded up to whole milliseconds (`ipc::poll_timeout_ms`), so a sub-millisecond remainder waits 1 ms instead of timing out immediately.
- **Password-Success Report from `pam_sm_setcred`** (GitHub #507, owner ruling of 2026-12-03; GitHub #925 and #926, owner decisions of 2026-12-28): libpam runs `pam_sm_setcred` for every `pam_setcred` of the application, also when nothing authenticated on the handle (`sshd` after a public key, `cron`), so a `setcred` alone proves nothing. The face line (no `event=` argument) therefore leaves a **pending report** in the PAM handle (`pam_set_data`, the target UID only) when it was asked and did not grant, an absent daemon or a spent budget included. `pam_sm_setcred` with `PAM_ESTABLISH_CRED` (logins) or `PAM_REINITIALIZE_CRED` (`sudo`) takes it and sends one best-effort `PasswordSucceeded` event (strict 20 ms ceiling, `Docs/IPC_PROTOCOL.md` §11): another credential, in practice the password, was accepted. The event names the UID that was asked, never the current `PAM_USER`: `sudo` has changed it to the target user by then. The daemon honours the event only from a root peer and uses it to end the terminal "password required" state of the face back-off. Nothing is sent without a pending report, after a soos `Allow` (face or security key), a second time in one transaction, for `PAM_DELETE_CRED` or `PAM_REFRESH_CRED`, on the `event=` line, with a `disabled` module, for a remote client (`PAM_RHOST`, checked again here), for an unresolvable `PAM_USER` or a `uid=` mismatch; the entry point always returns `PAM_IGNORE`. Every new `pam_sm_authenticate` of the face line forgets the pending report first; the `event=password-failed` line keeps it, because another module may still accept after it (`ldap`, `kanidm`, `sss` and `krb5` on NixOS). A host that calls `pam_setcred` after every credential failed would therefore report; two cases are known: a refused password followed by a key on the same loopback `sshd` handle, and a host that, after a refusal, changes `PAM_USER` on the same handle to an account that a line before the face line accepts, for example `pam_succeed_if` (the report then names the first user). The report lives and ends with the handle: no process-global state. Limitation: the signal exists only for stacks whose application calls `pam_setcred` and runs as a root peer. polkit never calls it, nor does `sudo -v`, a lock screen that runs as the user (`hyprlock`, `swaylock`) is not a root peer, and `su` on Arch Linux does not include the shared stack; `Docs/DAEMON.md` §1.4 lists the hosts. A fingerprint or another credential accepted after the face line counts like a password.
- **UID Resolution Inside the Budget** (review PAM-11, GitHub #223): the module always resolves `PAM_USER` through `getpwnam_r`, which can block in NSS (LDAP, SSSD, NIS) and cannot be interrupted. The authentication budget starts before that lookup (and before the `PAM_SERVICE` read and the disable-flag checks, GitHub #311): a lookup that spends the whole `timeout_ms` returns `PAM_IGNORE` without contacting the daemon and logs its duration at `LOG_INFO` (never the username). On the `event=password-failed` line the event is still sent, with the socket part bounded by 20 ms after the lookup, and a lookup above 20 ms is logged.
- **Fail-Closed UID Resolution** (GitHub #300, #302; owner decisions 2026-10-02): the UID sent as `uid_hint` is the one `PAM_USER` resolves to, which the daemon treats as the authoritative target of a root peer. When `PAM_USER` is missing, not UTF-8 or not a C string, or `getpwnam_r` fails (user not found, `ERANGE` past the 64 KiB buffer cap, NSS error), the module returns `PAM_IGNORE` without contacting the daemon, and the `event=password-failed` line sends no event; it never substitutes the caller's real UID (in `su B` run by A, or `polkit-agent-helper-1 B`, that UID is A's, so A's face would have unlocked B). A `uid=` argument is honoured only when `PAM_USER` resolves to the same UID; any other value returns `PAM_IGNORE` without a request, so a shared stack line with `uid=1000` can no longer let user 1000's face answer `su root`. `uid=` never skips the lookup. Both refusals are logged at `LOG_INFO` without the user name or either UID. The only remaining process-UID stand-in is the null-handle path (`pam_sm_authenticate(NULL, ..)`, `authenticate_with_config(None, ..)`), which libpam never uses; `uid=` must equal that UID there too.
- **Non-Blocking Nonce** (GitHub #311): the 256-bit `request_id` comes from `getrandom(2)` with `GRND_NONBLOCK` (`ipc::fill_random_nonblocking`). Before the kernel CRNG is initialized the call fails with `EAGAIN`, which is `IpcError::Random` and so `PAM_IGNORE`, instead of blocking the PAM host past its deadline; `EINTR` and short reads are retried at most `ipc::MAX_RANDOM_ATTEMPTS` (8) times.
- **Logged Security Rejections** (GitHub #311): a response bound to another request (`RequestIdMismatch`), a stale or future-dated response (`StaleResponse`) and a foreign protocol version (`UnsupportedVersion`) are logged once at `LOG_AUTHPRIV | LOG_WARNING` through `IpcError::security_log_message`, value-free (never the nonce, a stamp or the received version). Ordinary unavailability (daemon absent, timeout) is not logged.
- **Response Freshness** (review PAM-06, GitHub #219, #287): a response is accepted only if its `request_id` equals the fresh 256-bit nonce of the same connection, it arrives before the deadline, and its daemon stamps pass `Response::check_freshness` against a CLOCK_MONOTONIC reading taken after the last byte: both stamps set, `issued <= expires`, `issued` at most `MAX_RESPONSE_FUTURE_SKEW_NS` (10 ms, `crates/protocol/src/types.rs`) ahead of the client clock, and `now < expires`. Any violation, including a failed clock read, is `IpcError::StaleResponse` → `PAM_IGNORE` (ADR 2026-10-01 "PAM Client Enforces Response Expiry"; see `Docs/IPC_PROTOCOL.md` §3 "Response Freshness"). Test daemons must therefore stamp real values (`crates/pam/tests/common/stamps.rs`; `mock_daemon.py` does by default). `soos-admin test-pam` applies the same check and reports a stale response as `PAM_IGNORE (stale daemon response: ...)`.
- **Suspend During an Exchange** (review PAM-04, GitHub #561): `Instant` and CLOCK_MONOTONIC stop while the system is suspended, so an `Allow` written just before the lid closed would otherwise pass both the budget and the freshness check on resume. `ExchangeDeadline` also records CLOCK_BOOTTIME (which counts suspend time) at the start, and before a verdict is honoured `verify_not_suspended_at` refuses it with `IpcError::Timeout` → `PAM_IGNORE` when more boot time than `timeout_ms` has elapsed, or when the boot clock is unreadable or went backwards.

---

## 7. Service Name and Disable Flags

- **Service resolution** (review PAM-05, GitHub #176): an explicit `service=<name>` argument wins. Otherwise the module reads the `PAM_SERVICE` item (`pam_get_item`) of the handle — e.g. `gdm-password`, `sudo`, `login` — validated as UTF-8, trimmed and bounded to `MAX_SERVICE_LEN` (64 bytes). The resolved name is sent to the daemon in `Request.service` / `Event.service` and drives the flags below. The lines installed by `soos-admin gdm enable` and the packaging snippets pass no `service=`, so this lookup is what makes `gdm.disable` effective.
- **Disable flags** (checked before any socket activity; a match returns `PAM_IGNORE` silently):
  - `/etc/soos/disabled` — disables every service.
  - `/etc/soos/gdm.disable` — disables every service whose name contains `gdm` (written by `soos-admin gdm disable`).
  - `/etc/soos/<service>.disable` — disables one service; only honored for names made of `[A-Za-z0-9._-]` that do not start with `.`, so a crafted service name can never reference a path outside `/etc/soos`. Since the security review of 2026-11-10 (PAM-03, GitHub #560) a known alias also probes its canonical service's flag: `sudo-i` additionally checks `sudo.disable`, `su-l` additionally checks `su.disable`, and `runuser-l` additionally checks `runuser.disable` (`soos_protocol::service::canonical_service`, the same table `soos-admin gdm`/`soos-daemon` read, so an operator writing `sudo.disable` also disables `sudo -i`).
  - `disabled` and `disable_if_file=<path>` PAM arguments.
  - Every probe above is **fail closed** (security review 2026-11-10, PAM-02, GitHub #559): the flag file is checked with `symlink_metadata`, not `Path::exists()`, so a dangling symlink, a symlink loop, or a stat error other than "not found" (`EACCES`, `ELOOP`, `ENOTDIR`, `EIO`) counts as the flag being present and disables the service, instead of silently being treated as absent. One diagnostic line (naming the flag path and the `io::ErrorKind`, never a secret) is logged at `LOG_WARNING` when a probe is undeterminable, so the fail-closed path is never silent to an administrator.
  - **`service=<name>` overrides `PAM_SERVICE`** (above): writing an explicit `service=` module argument on the stack line of a privilege tool (`sudo`, `su`, `runuser`, `polkit-1`, `doas`) with the name of a login or lock screen defeats the canonicalisation and the `[auth] elevation` policy of `crates/daemon/src/dispatcher.rs` step 6f (DIPC-04, GitHub #512), because the daemon classifies whatever string the module sends. This needs root to configure and is called out here next to the policy so nobody sets it by accident.

---

## 8. User-Facing Messages

Feedback is sent through `PAM_TEXT_INFO` to the **unauthenticated** user and therefore depends
on the verdict class only, never on `ReasonClass` (review PAM-03, GitHub #174) — and, since
review VPADB-01 (GitHub #634, remediation batch 8), the verdict class itself no longer
distinguishes a denial from an "unavailable" outcome either: every non-`Allow` outcome reads
the same text. Before #634, `Unavailable` read a distinct `[soos] Face verification
unavailable.` text, which certified to the person at the camera that the last evaluated
capture had passed PAD *and* matched the owner and only the k-of-n consensus was missing — a
text oracle on top of the timing oracle VPAD-01 closes (`Docs/DAEMON.md` §3).

| Outcome | Text |
|---|---|
| Request started | `[soos] Looking for face...` |
| `Verdict::Allow` | `[soos] Face recognized. Unlocking...` |
| Security key PIN asked (`key_pin` stacks only) | prompt `Security key PIN: ` (echo off), then `[soos] Touch the security key now.` |
| Security key `Allow` / refusal | `[soos] Security key verified. Unlocking...` / `[soos] Security key not accepted.` |
| `Verdict::Deny`, `Verdict::Unavailable`, `Verdict::ProtocolError`, or any IPC error | `[soos] Face not recognized.` |

Conversation rules (review PAM-08, GitHub #221):

- **`PAM_SILENT`**: when the bit is set in `flags` (`pam_authenticate(pamh, PAM_SILENT)`, used by
  cron and some `su` / `sshd` paths), no message of this table is sent; the verdict and the
  `PAM_IGNORE` fallback are unchanged.
- **Daemon absent or stopped** (fail quiet, user decision 2026-10-01, GitHub #221): "Looking
  for face..." is sent only after the daemon socket is connected and the complete request
  written (`ipc::authenticate_before_with_progress`; order since GitHub #558, so a conversation
  that blocks never holds an admitted daemon connection without a request), inside the
  cumulative deadline. When the
  connection fails (`ENOENT`, `ECONNREFUSED`) no message at all is shown and the module returns
  `PAM_IGNORE`; the next module prompts as if soos were absent (matrix PHS7).

Distinguishing a spoof rejection from a non-match would give a presentation attacker an oracle to iterate spoof material; distinguishing camera or model state would disclose device state to whoever sits at the locked machine; distinguishing a denial from an "unavailable" outcome would disclose whether the last capture passed PAD and matched (GitHub #634). The detailed `ReasonClass` stays in the daemon logs only.
- **Memory Zeroization**: The `soos-protocol` `Request` and `Response` structs implement `zeroize::Zeroize` and `Drop`. In addition, intermediate buffers and cryptographic nonces (`request_id`, `len_buf`, `full_buf`, `encoded`) are wrapped in `Zeroizing` wrappers to guarantee prompt memory erasure when dropped.

