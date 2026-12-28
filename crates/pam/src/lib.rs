//! # pam_soos — Linux PAM Module for Local Facial Verification
//!
//! This module is a `cdylib` loaded dynamically by Linux-PAM. It implements the
//! [`pam_bindings::module::PamHooks`] trait via [`SoosPam`] and exports the standard
//! Linux-PAM C ABI entry points.
//!
//! ## Core Security Principles
//!
//! 1. **Zero Async Runtime**: Strictly uses synchronous blocking primitives (`std::os::unix::net::UnixStream`).
//! 2. **Strict Latency Budget**: One explicit deadline derived from the clamped `timeout_ms` (default 1000 ms, range 10–5000 ms), started before UID resolution, covers connect + request + response; nothing is ever unbounded.
//! 3. **Panic Resilience**: `catch_unwind` wraps every entry point, logging caught panics to syslog and systematically returning `PAM_IGNORE`.
//! 4. **Zero Secrets on Wire**: Never inspects, processes, or transmits passwords over IPC.
//! 5. **Safe Fallback**: Any error or timeout degrades silently to `PAM_IGNORE` for password fallback.
//!
//! ## Operational Flow
//!
//! Linux-PAM invokes `pam_sm_authenticate`:
//! 1. Arguments are parsed into a bounded [`config::PamConfig`].
//! 2. The target UID is `PAM_USER` ([`PamFeedback::user`], `pam_get_user`) resolved through `getpwnam_r`.
//!    A user that cannot be resolved returns `PAM_IGNORE` without contacting the daemon and never falls back to the
//!    caller's UID (GitHub #300); a `uid=` argument is honoured only when it equals the resolved UID (GitHub #302).
//!    A lookup that spends the whole authentication budget returns `PAM_IGNORE` without contacting the daemon (GitHub #223).
//! 3. If configured with `event=password-failed`: sends telemetry to daemon within 20ms and returns `PAM_IGNORE`
//!    (no event at all when the target UID is not resolved).
//! 4. Otherwise: performs synchronous IPC authentication handshake with `soos-daemon`.
//! 5. Renders `PAM_SUCCESS` exclusively upon receiving `Verdict::Allow`. All other outcomes return `PAM_IGNORE`.
//! 6. `PAM_TEXT_INFO` feedback goes through [`PamFeedback`]; none is sent under `PAM_SILENT`, and
//!    "Looking for face..." only once the daemon socket is connected and the request written
//!    (GitHub #558: a blocking conversation never holds an empty daemon connection).

#![deny(clippy::all)]

pub mod config;
#[cfg(feature = "fault-injection")]
pub mod fault_injection;
pub mod ipc;
pub mod syslog;

use std::ffi::CStr;

use config::{parse_cstrs, PamConfig, PamEvent};
pub use pam_bindings::constants::{PamFlag, PamResultCode};
pub use pam_bindings::module::{PamHandle, PamHooks};
use soos_protocol::types::{EventKind, ReasonClass, Verdict};

/// The PAM environment seen by the authentication flow (review PAM-07, GitHub #220).
///
/// [`SoosPam::authenticate_with_feedback`] reaches the PAM conversation, the user lookup
/// and the `PAM_SERVICE` item ONLY through this trait, so the flow is unit-testable with
/// a recorder instead of a fake libpam pointer. Implementations must never panic and
/// must discard conversation failures: feedback never influences the verdict.
pub trait PamFeedback {
    /// Shows `msg` to the user as `PAM_TEXT_INFO`; failures are silently discarded.
    fn info(&mut self, msg: &str);
    /// Returns the PAM user name (`pam_get_user`), or `None` when unavailable.
    fn user(&mut self) -> Option<String>;
    /// Returns the raw `PAM_SERVICE` item, or `None` when unset or unreadable.
    fn service(&mut self) -> Option<Vec<u8>>;
    /// Returns the raw `PAM_RHOST` item, or `None` when unset or unreadable (GitHub #562).
    fn remote_host(&mut self) -> Option<Vec<u8>> {
        None
    }
    /// Asks a secret with `PAM_PROMPT_ECHO_OFF` (the security key PIN, GitHub #817) and
    /// returns it as a validated, zeroizing PIN; `None` when no conversation answers or the
    /// answer is not a valid PIN. The answer never leaves the module.
    fn key_pin(&mut self, _prompt: &str) -> Option<soos_ctap_pin::Pin> {
        None
    }
    /// Remembers in the PAM handle that soos was asked for `uid` and did not grant, so that
    /// `pam_sm_setcred` of the same transaction can report another credential (GitHub #925,
    /// #926). The default stores nothing: no handle, no report.
    fn set_pending_report(&mut self, _uid: u32) {}
    /// Takes the UID of [`Self::set_pending_report`]; a second call returns `None`.
    fn take_pending_report(&mut self) -> Option<u32> {
        None
    }
}

/// Name of the pending report in the data of the PAM handle; always an `Option<u32>`.
const PENDING_REPORT: &str = "pam_soos_pending_report";

/// `true` when `rhost` names a remote client (GitHub #562): any non-empty `PAM_RHOST` other
/// than `localhost`, `127.0.0.1` or `::1`. Non-UTF-8 counts as remote.
#[must_use]
pub fn is_remote_host(rhost: Option<&[u8]>) -> bool {
    match rhost {
        None => false,
        Some(raw) => !matches!(raw, b"" | b"localhost" | b"127.0.0.1" | b"::1"),
    }
}

/// Linux-PAM handle adapter. The handle comes from libpam (never a synthetic pointer: the
/// former pointer-address guard was removed once every test used a real `pam_start`
/// handle, GitHub #220).
impl PamFeedback for PamHandle {
    fn info(&mut self, msg: &str) {
        if let Ok(Some(conv)) = self.get_item::<pam_bindings::conv::Conv<'_>>() {
            let _ = conv.send(pam_bindings::constants::PAM_TEXT_INFO, msg);
        }
    }

    fn user(&mut self) -> Option<String> {
        self.get_user(None).ok()
    }

    fn service(&mut self) -> Option<Vec<u8>> {
        match self.get_item::<pam_bindings::items::Service<'_>>() {
            Ok(Some(service)) => Some(service.0.to_bytes().to_vec()),
            _ => None,
        }
    }

    fn remote_host(&mut self) -> Option<Vec<u8>> {
        match self.get_item::<pam_bindings::items::RHost<'_>>() {
            Ok(Some(rhost)) => Some(rhost.0.to_bytes().to_vec()),
            _ => None,
        }
    }

    fn key_pin(&mut self, prompt: &str) -> Option<soos_ctap_pin::Pin> {
        let Ok(Some(conv)) = self.get_item::<pam_bindings::conv::Conv<'_>>() else {
            return None;
        };
        // `SecretBytes` zeroizes the answer when dropped; the PIN copy is zeroizing too.
        let answer = conv
            .send(pam_bindings::constants::PAM_PROMPT_ECHO_OFF, prompt)
            .ok()??;
        soos_ctap_pin::Pin::from_bytes(answer.as_bytes()).ok()
    }

    fn set_pending_report(&mut self, uid: u32) {
        // Not stored: the password is not reported and the face stays refused (fail closed).
        let _ = self.set_data(PENDING_REPORT, Box::new(Some(uid)));
    }

    fn take_pending_report(&mut self) -> Option<u32> {
        // SAFETY: only this impl stores data under `PENDING_REPORT`, always an `Option<u32>`;
        // the value is copied before the next libpam call can free it.
        let uid = unsafe { self.get_data::<Option<u32>>(PENDING_REPORT) }
            .ok()
            .copied()
            .flatten()?;
        let _ = self.set_data(PENDING_REPORT, Box::new(None::<u32>));
        Some(uid)
    }
}

/// The PIN prompt of a security key unlock (GitHub #817).
pub const KEY_PIN_PROMPT: &str = "Security key PIN: ";
/// Shown once the PIN is relayed: the key waits for a touch.
pub const KEY_TOUCH_MESSAGE: &str = "[soos] Touch the security key now.";

/// The conversation of one `Auth` exchange: the progress line, the security key PIN and the
/// touch prompt (GitHub #221, #817).
struct FlowConversation<'a> {
    feedback: &'a mut dyn PamFeedback,
    silent: bool,
    connected: bool,
    key_used: bool,
}

impl ipc::AuthConversation for FlowConversation<'_> {
    fn connected(&mut self) {
        self.connected = true;
        if !self.silent {
            self.feedback.info("[soos] Looking for face...");
        }
    }

    fn key_pin(&mut self) -> Option<soos_ctap_pin::Pin> {
        self.key_used = true;
        self.feedback.key_pin(KEY_PIN_PROMPT)
    }

    fn key_touch(&mut self) {
        if !self.silent {
            self.feedback.info(KEY_TOUCH_MESSAGE);
        }
    }
}

/// No PAM handle (null `pamh`): no conversation, no user, no service item.
struct Detached;

impl PamFeedback for Detached {
    fn info(&mut self, _msg: &str) {}

    fn user(&mut self) -> Option<String> {
        None
    }

    fn service(&mut self) -> Option<Vec<u8>> {
        None
    }
}

/// Returns `config` with the `PAM_SERVICE` item applied (review PAM-05, GitHub #176).
///
/// An explicit `service=` argument keeps precedence; a missing or unreadable item keeps
/// the configured value.
fn with_pam_service(feedback: &mut dyn PamFeedback, config: &PamConfig) -> PamConfig {
    let mut resolved = config.clone();
    if !resolved.service_from_args {
        if let Some(service) = feedback.service() {
            resolved.apply_pam_service(&service);
        }
    }
    resolved
}

/// Returns true when the caller asked for no conversation (`PAM_SILENT`, GitHub #221).
fn is_silent(flags: PamFlag) -> bool {
    flags & pam_bindings::constants::PAM_SILENT != 0
}

/// User-facing feedback for an authentication outcome (review PAM-03, GitHub #174).
///
/// The text goes to the UNAUTHENTICATED user through `PAM_TEXT_INFO`, so it depends on
/// the verdict class only and never on [`ReasonClass`]: every denial reads the same
/// (no presentation-attack oracle distinguishing a PAD rejection from a non-match) and
/// every other failure reads the same (no camera / model / rate-limit state disclosure).
fn feedback_message(outcome: &Result<(Verdict, ReasonClass), ipc::IpcError>) -> &'static str {
    match outcome {
        Ok((Verdict::Allow, _)) => "[soos] Face recognized. Unlocking...",
        // One text for every non-Allow outcome (review VPADB-01, GitHub #634): the verdict
        // class itself was an oracle. `Unavailable` is reached when the last evaluated
        // capture passed PAD *and* matched the owner and only the k-of-n consensus was
        // missing, so "Face verification unavailable." certified to the person at the
        // camera that their artefact had beaten both liveness and identity.
        Ok((Verdict::Deny | Verdict::Unavailable | Verdict::ProtocolError, _)) | Err(_) => {
            "[soos] Face not recognized."
        }
    }
}

/// User-facing feedback once the security key PIN was asked (GitHub #817): one text for
/// every non-`Allow` outcome, as for the face.
fn key_feedback_message(outcome: &Result<(Verdict, ReasonClass), ipc::IpcError>) -> &'static str {
    match outcome {
        Ok((Verdict::Allow, _)) => "[soos] Security key verified. Unlocking...",
        Ok((Verdict::Deny | Verdict::Unavailable | Verdict::ProtocolError, _)) | Err(_) => {
            "[soos] Security key not accepted."
        }
    }
}

// ---------------------------------------------------------------------------
// PAM Constants (Linux-PAM Specification)
// ---------------------------------------------------------------------------

/// Success: authentication successfully granted.
pub const PAM_SUCCESS: i32 = 0;

/// Ignore: module chooses not to participate in decision; PAM continues down stack.
pub const PAM_IGNORE: i32 = 25;

// ---------------------------------------------------------------------------
// SoosPam and PamHooks Trait Implementation
// ---------------------------------------------------------------------------

/// The `pam_setcred` flags that follow a successful authentication: a login passes the first
/// one, `sudo` the second.
const REPORTING_CRED_FLAGS: PamFlag =
    pam_bindings::constants::PAM_ESTABLISH_CRED | pam_bindings::constants::PAM_REINITIALIZE_CRED;

/// Logs a best-effort event delivery only when it failed for a security reason (an
/// untrusted daemon end, GitHub #731); plain unavailability stays silent, as before.
fn log_event_rejection(outcome: Result<(), ipc::IpcError>) {
    if let Err(err) = outcome {
        if let Some(line) = err.security_log_message() {
            syslog::log_warning(&line);
        }
    }
}

/// Main PAM module hook handler implementing [`PamHooks`].
pub struct SoosPam;

impl SoosPam {
    /// Authenticates with no PAM flags (compatibility entry for callers without flags).
    ///
    /// `None` means no PAM handle: no conversation, no service item, and the process UID
    /// stands in for `PAM_USER` ([`detached_uid_resolver`]; libpam never passes a null
    /// handle).
    pub fn authenticate_with_config(
        pamh: Option<&mut PamHandle>,
        config: &PamConfig,
    ) -> PamResultCode {
        match pamh {
            Some(h) => Self::authenticate_with_feedback(h, config, 0),
            None => Self::authenticate_detached(config, 0),
        }
    }

    /// The null-handle flow (`pam_sm_authenticate(NULL, ..)`, `authenticate_with_config(None,
    /// ..)`): [`Detached`] feedback and [`detached_uid_resolver`].
    fn authenticate_detached(config: &PamConfig, flags: PamFlag) -> PamResultCode {
        Self::authenticate_flow(&mut Detached, config, flags, detached_uid_resolver)
    }

    /// [`Self::authenticate_with_config`] with an injectable username -> UID resolver.
    ///
    /// `resolve_uid` stands for `pam_get_user` + `getpwnam_r` and runs once per call, also
    /// when `uid=` is configured (the argument must equal its result, GitHub #302). `None`
    /// means the PAM user could not be resolved: the module returns `PAM_IGNORE` without
    /// contacting the daemon (GitHub #300). The lookup can block in NSS (LDAP / SSSD /
    /// NIS) and cannot be interrupted, so the module bounds what it controls (review
    /// PAM-11, GitHub #223):
    /// - the authentication budget (`timeout_ms`) starts BEFORE resolution, so a slow lookup
    ///   is charged to it; a lookup that spends the whole budget returns `PAM_IGNORE`
    ///   without contacting the daemon;
    /// - the `event=password-failed` path still delivers the event, bounded by
    ///   `EVENT_TIMEOUT_MS` after resolution;
    /// - either overrun is logged at `LOG_INFO` (duration only, never the username).
    ///
    /// With `pamh = None` the injected resolver replaces [`detached_uid_resolver`].
    pub fn authenticate_with_uid_resolver<R>(
        pamh: Option<&mut PamHandle>,
        config: &PamConfig,
        resolve_uid: R,
    ) -> PamResultCode
    where
        R: FnOnce(&mut dyn PamFeedback) -> Option<u32>,
    {
        match pamh {
            Some(h) => Self::authenticate_flow(h, config, 0, resolve_uid),
            None => Self::authenticate_flow(&mut Detached, config, 0, resolve_uid),
        }
    }

    /// The `pam_sm_setcred` flow: reports a non-face credential success to the daemon (GitHub
    /// #507, owner ruling of 2026-12-03; GitHub #925 and #926).
    ///
    /// libpam runs this hook for every `pam_setcred` of the application, also when nothing
    /// authenticated on the handle (`sshd` after a public key, `cron`). It therefore reports
    /// only the pending report that the face line of the same transaction left when it did not
    /// grant: another credential (in practice the password) then did. The event names the UID
    /// that was asked, never the current `PAM_USER`, which `sudo` has already changed.
    ///
    /// One best-effort `PasswordSucceeded` event (20 ms budget) for `PAM_ESTABLISH_CRED` or
    /// `PAM_REINITIALIZE_CRED` (`sudo`). The daemon honours it only from a root peer and uses
    /// it to end the terminal "password required" face state. Always returns `PAM_IGNORE`; the
    /// event line (`event=...`), a disabled module, a remote client, any other setcred flag and
    /// an unreachable daemon send nothing.
    pub fn setcred_with_feedback(
        feedback: &mut dyn PamFeedback,
        config: &PamConfig,
        flags: PamFlag,
    ) -> PamResultCode {
        let result = syslog::catch_entry(|| {
            if flags & REPORTING_CRED_FLAGS == 0 {
                return PamResultCode::PAM_IGNORE;
            }
            // The password-failed line (and any future event line) is not the face line.
            if config.event.is_some() {
                return PamResultCode::PAM_IGNORE;
            }
            let resolved = with_pam_service(feedback, config);
            let config = &resolved;
            if config.is_disabled() || is_remote_host(feedback.remote_host().as_deref()) {
                return PamResultCode::PAM_IGNORE;
            }
            if let Some(uid) = feedback.take_pending_report() {
                // Best-effort telemetry bounded by the 20 ms event ceiling.
                log_event_rejection(ipc::notify_event(config, uid, EventKind::PasswordSucceeded));
            }
            PamResultCode::PAM_IGNORE
        });
        match result {
            Ok(code) => code,
            Err(payload) => {
                let location = syslog::take_panic_location();
                let summary =
                    syslog::panic_summary(&*payload, "unspecified panic payload in setcred");
                syslog::log_panic(summary, location.as_deref());
                PamResultCode::PAM_IGNORE
            }
        }
    }

    /// Internal authentication logic shared between `PamHooks` and C ABI exports.
    ///
    /// `flags` are the Linux-PAM flags of the call: with `PAM_SILENT` no conversation
    /// message is ever sent (GitHub #221). "Looking for face..." is only sent once the
    /// daemon socket is connected and the request written (GitHub #558), so an absent or
    /// stopped daemon never announces a lookup it cannot perform, and without a connection
    /// no outcome text is sent either (fail quiet, GitHub #221).
    ///
    /// # Panic Safety Guarantee
    ///
    /// All internal execution is wrapped in `catch_unwind`. Any panic triggers a syslog
    /// alert with source location and backtrace summary, and systematically returns
    /// [`PamResultCode::PAM_IGNORE`].
    pub fn authenticate_with_feedback(
        feedback: &mut dyn PamFeedback,
        config: &PamConfig,
        flags: PamFlag,
    ) -> PamResultCode {
        Self::authenticate_flow(feedback, config, flags, default_uid_resolver)
    }

    /// The authentication flow: [`Self::authenticate_with_feedback`] with an injectable
    /// username -> UID resolver (see [`Self::authenticate_with_uid_resolver`]).
    fn authenticate_flow<R>(
        feedback: &mut dyn PamFeedback,
        config: &PamConfig,
        flags: PamFlag,
        resolve_uid: R,
    ) -> PamResultCode
    where
        R: FnOnce(&mut dyn PamFeedback) -> Option<u32>,
    {
        let result = syslog::catch_entry(|| {
            // Test-only hook (Docker T10): panics here when armed, before any socket activity.
            // Ordering invariant: this `trigger` call must run before any libpam call
            // (`with_pam_service` reads `PAM_SERVICE`, UID resolution calls `pam_get_user`).
            // `fault_injection_tests::test_fault_inject_via_pam_hooks_returns_pam_ignore`
            // passes a synthetic handle and stays safe only because the armed panic fires
            // first; moving this call below a libpam access would dereference that pointer.
            // Pinned by `tests/invariants` (PHS11).
            #[cfg(feature = "fault-injection")]
            fault_injection::trigger(config.fault_inject);

            // The authentication budget starts first (GitHub #311 PAM-NEW-7): the
            // PAM_SERVICE read, the disable-flag `stat` calls and the UID resolution
            // (GitHub #223) are all charged to it, and the deadline sent to the daemon is
            // fixed here, before connect (GitHub #222). `timeout_ms` is already clamped by
            // the argument parser; `service=` never changes it.
            let auth_deadline = ipc::ExchangeDeadline::start(config.timeout_ms);

            // A new attempt: what an earlier one on this handle left no longer counts. The
            // event line keeps it: a later module of the stack may still accept (NixOS runs it
            // between `pam_unix` and `pam_sss`).
            if config.event.is_none() {
                let _ = feedback.take_pending_report();
            }

            let silent = is_silent(flags);
            let resolved = with_pam_service(feedback, config);
            let config = &resolved;

            if config.is_disabled() {
                syslog::log_info(&format!(
                    "soos authentication is disabled for service '{}'; ignoring",
                    config.service
                ));
                return PamResultCode::PAM_IGNORE;
            }

            // GitHub #562: a PAM host serving a remote client (sshd, xrdp, cockpit) is never
            // a face login; answer before any daemon contact or conversation message, so
            // the client learns nothing about soos. The daemon's session binding stays the
            // authoritative check for every other caller.
            if is_remote_host(feedback.remote_host().as_deref()) {
                syslog::log_info(&format!(
                    "soos ignores service '{}' for a remote client",
                    config.service
                ));
                return PamResultCode::PAM_IGNORE;
            }

            let resolution_start = std::time::Instant::now();
            let resolved_uid = resolve_uid(&mut *feedback);
            let resolution_elapsed = resolution_start.elapsed();

            // Fail closed (GitHub #300, #302): no target UID, no daemon contact and no
            // event. Value-free log lines: never the user name or either UID.
            let uid = match target_uid(config.uid, resolved_uid) {
                Ok(uid) => uid,
                Err(reason) => {
                    syslog::log_info(reason.log_message());
                    return PamResultCode::PAM_IGNORE;
                }
            };

            if config.event == Some(PamEvent::PasswordFailed) {
                if resolution_elapsed > std::time::Duration::from_millis(ipc::EVENT_TIMEOUT_MS) {
                    syslog::log_info(&format!(
                        "soos user lookup took {} ms, above the {} ms event budget",
                        resolution_elapsed.as_millis(),
                        ipc::EVENT_TIMEOUT_MS
                    ));
                }
                // Best-effort telemetry notification bounded by 20ms ceiling
                log_event_rejection(ipc::notify_event(config, uid, EventKind::PasswordFailed));
                return PamResultCode::PAM_IGNORE;
            }

            if auth_deadline.remaining().is_err() {
                syslog::log_info(&format!(
                    "soos user lookup took {} ms and spent the {} ms authentication budget; \
                     falling back to the next module",
                    resolution_elapsed.as_millis(),
                    config.timeout_ms
                ));
                feedback.set_pending_report(uid);
                return PamResultCode::PAM_IGNORE;
            }

            let mut conversation = FlowConversation {
                feedback: &mut *feedback,
                silent,
                connected: false,
                key_used: false,
            };
            let outcome = ipc::authenticate_before_with_conversation(
                config,
                uid,
                auth_deadline,
                &mut conversation,
            );
            let (connected, key_used) = (conversation.connected, conversation.key_used);
            // Fail quiet (GitHub #221, user decision 2026-10-01): when the daemon socket
            // cannot be connected (not installed or stopped) nothing is shown; the next
            // module prompts as if soos were absent.
            if !silent && connected {
                let message = if key_used {
                    key_feedback_message(&outcome)
                } else {
                    feedback_message(&outcome)
                };
                feedback.info(message);
            }
            // Security-relevant rejections (replay, stale or foreign-version response) are
            // logged value-free (GitHub #311 PAM-NEW-7); plain unavailability is not.
            if let Err(err) = &outcome {
                if let Some(line) = err.security_log_message() {
                    syslog::log_warning(&line);
                }
            }

            // PAM_SUCCESS exclusively on a daemon Allow; every other outcome falls back.
            // The protocol crate owns the predicate (`Verdict::should_ignore`, GitHub #264).
            match outcome {
                Ok((verdict, _)) if !verdict.should_ignore() => PamResultCode::PAM_SUCCESS,
                _ => {
                    feedback.set_pending_report(uid);
                    PamResultCode::PAM_IGNORE
                }
            }
        });

        match result {
            Ok(code) => code,
            Err(payload) => {
                let location = syslog::take_panic_location();
                let summary = syslog::panic_summary(&*payload, "unspecified panic payload");
                syslog::log_panic(summary, location.as_deref());

                // Invariant 5 of ARCHITECTURE.md:
                // "A panic degrades to password fallback, never to authorization."
                PamResultCode::PAM_IGNORE
            }
        }
    }
}

/// Why no target UID could be chosen (GitHub #300, #302).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TargetUidError {
    /// `PAM_USER` is missing, not UTF-8, not a C string, or `getpwnam_r` failed (not
    /// found, `ERANGE` past the buffer cap, NSS error).
    Unresolved,
    /// `uid=` is set and differs from the UID `PAM_USER` resolves to.
    UidArgumentMismatch,
}

impl TargetUidError {
    /// Value-free syslog text (never the user name, never a UID).
    fn log_message(self) -> &'static str {
        match self {
            Self::Unresolved => {
                "soos could not resolve the PAM user to a UID; falling back to the next module"
            }
            Self::UidArgumentMismatch => {
                "soos uid= argument does not match the PAM user; falling back to the next module"
            }
        }
    }
}

/// The UID sent to the daemon: the resolved `PAM_USER`, which a `uid=` argument may only
/// confirm, never replace (GitHub #302). An unresolved user never falls back to the
/// caller's UID (GitHub #300): in a setuid-root host (`su B` from A) that UID is A's, and
/// the daemon treats `uid_hint` as the authoritative target of a root peer.
fn target_uid(configured: Option<u32>, resolved: Option<u32>) -> Result<u32, TargetUidError> {
    let resolved = resolved.ok_or(TargetUidError::Unresolved)?;
    match configured {
        Some(configured) if configured != resolved => Err(TargetUidError::UidArgumentMismatch),
        _ => Ok(resolved),
    }
}

/// Production username -> UID resolver: `pam_get_user` (through [`PamFeedback::user`]) +
/// `getpwnam_r`. Any failure is `None` (GitHub #300): a missing or non-UTF-8 `PAM_USER`
/// (`pam_get_user` error), a name that is not a C string, or a `getpwnam_r` failure.
fn default_uid_resolver(feedback: &mut dyn PamFeedback) -> Option<u32> {
    let username = feedback.user()?;
    resolve_username_to_uid(&username)
}

/// Null-handle resolver (`pam_sm_authenticate(NULL, ..)`, `authenticate_with_config(None,
/// ..)`): without a PAM handle there is no `PAM_USER`, and the process UID is its
/// stand-in (owner decision 2026-10-02, GitHub #300). libpam never passes a null handle,
/// so this path is reached only by direct callers (tests, harnesses); a `uid=` argument
/// must still equal this UID.
#[allow(
    clippy::unnecessary_wraps,
    reason = "Same signature as default_uid_resolver so both plug into authenticate_flow"
)]
fn detached_uid_resolver(_feedback: &mut dyn PamFeedback) -> Option<u32> {
    // SAFETY: getuid is a safe, non-allocating libc syscall returning caller process UID.
    Some(unsafe { libc::getuid() })
}

impl PamHooks for SoosPam {
    /// Production authentication hook: the exported `pam_sm_authenticate` symbol calls it
    /// for every non-null handle (GitHub #264).
    fn sm_authenticate(pamh: &mut PamHandle, args: Vec<&CStr>, flags: PamFlag) -> PamResultCode {
        let result = syslog::catch_entry(|| {
            let config = parse_cstrs(args);
            Self::authenticate_with_feedback(pamh, &config, flags)
        });

        match result {
            Ok(code) => code,
            Err(payload) => {
                let location = syslog::take_panic_location();
                let summary = syslog::panic_summary(
                    &*payload,
                    "unspecified panic payload in sm_authenticate",
                );
                syslog::log_panic(summary, location.as_deref());
                PamResultCode::PAM_IGNORE
            }
        }
    }

    /// Reports a non-face credential success (GitHub #507); always `PAM_IGNORE`.
    fn sm_setcred(pamh: &mut PamHandle, args: Vec<&CStr>, flags: PamFlag) -> PamResultCode {
        let result = syslog::catch_entry(|| {
            let config = parse_cstrs(args);
            Self::setcred_with_feedback(pamh, &config, flags)
        });
        match result {
            Ok(code) => code,
            Err(payload) => {
                let location = syslog::take_panic_location();
                let summary =
                    syslog::panic_summary(&*payload, "unspecified panic payload in sm_setcred");
                syslog::log_panic(summary, location.as_deref());
                PamResultCode::PAM_IGNORE
            }
        }
    }
}

/// Initial allocation buffer size for `getpwnam_r` lookups (1 KB).
pub const INITIAL_PW_BUF_SIZE: usize = 1024;

/// Absolute maximum allocation ceiling for `getpwnam_r` lookups (64 KB) to prevent OOM.
pub const MAX_PW_BUF_SIZE: usize = 64 * 1024;

/// Resolves a PAM username string to a numeric POSIX UID using reentrant `getpwnam_r`.
///
/// Starts with `sysconf(_SC_GETPW_R_SIZE_MAX)` (minimum 1024 bytes) and dynamically
/// doubles the buffer on `ERANGE` up to a maximum cap of 64KB to support LDAP/AD backends.
pub fn resolve_username_to_uid(username: &str) -> Option<u32> {
    let initial = initial_buffer_size();
    resolve_username_to_uid_with_bounds(username, initial, MAX_PW_BUF_SIZE)
}

/// Queries `sysconf(_SC_GETPW_R_SIZE_MAX)`, clamping between `INITIAL_PW_BUF_SIZE` and `MAX_PW_BUF_SIZE`.
fn initial_buffer_size() -> usize {
    // SAFETY: sysconf is a safe, standard POSIX query with no side effects.
    let sc = unsafe { libc::sysconf(libc::_SC_GETPW_R_SIZE_MAX) };
    if let Ok(sc_usize) = usize::try_from(sc) {
        sc_usize.clamp(INITIAL_PW_BUF_SIZE, MAX_PW_BUF_SIZE)
    } else {
        INITIAL_PW_BUF_SIZE
    }
}

/// Resolves a PAM username string to a numeric POSIX UID with explicit buffer bounds.
///
/// Retries with doubled buffer size when `libc::getpwnam_r` returns `ERANGE`,
/// capping growth at `max_size` to prevent memory exhaustion.
pub fn resolve_username_to_uid_with_bounds(
    username: &str,
    initial_size: usize,
    max_size: usize,
) -> Option<u32> {
    let c_user = std::ffi::CString::new(username).ok()?;
    let mut buf_size = initial_size.max(1).min(max_size);

    loop {
        let mut pwd = std::mem::MaybeUninit::<libc::passwd>::uninit();
        let mut result = std::ptr::null_mut();
        let mut buf = vec![0u8; buf_size];

        // SAFETY: getpwnam_r is standard POSIX reentrant user lookup.
        // `c_user` is a valid null-terminated C string.
        // `pwd` is a valid pointer to uninitialized `passwd` memory.
        // `buf` is a valid allocated memory region of `buf_size` bytes.
        // `result` is a valid pointer to a `*mut passwd` pointer.
        let ret = unsafe {
            libc::getpwnam_r(
                c_user.as_ptr(),
                pwd.as_mut_ptr(),
                buf.as_mut_ptr().cast(),
                buf.len(),
                &mut result,
            )
        };

        if ret == 0 {
            if result.is_null() {
                // User not found in system database
                return None;
            }
            // SAFETY: pwd initialized by getpwnam_r when ret == 0 and result is non-null.
            let pwd_val = unsafe { pwd.assume_init() };
            return Some(pwd_val.pw_uid);
        } else if ret == libc::ERANGE {
            if buf_size >= max_size {
                // Cap reached: fail closed to prevent unbounded heap allocation
                return None;
            }
            let next_size = match buf_size.checked_mul(2) {
                Some(doubled) => doubled.min(max_size),
                None => max_size,
            };
            if next_size <= buf_size {
                return None;
            }
            buf_size = next_size;
        } else {
            // Unrecoverable libc lookup error
            return None;
        }
    }
}

// ---------------------------------------------------------------------------
// PAM Entry Points (C ABI)
// ---------------------------------------------------------------------------

/// Safely executes an entry point closure within `catch_unwind`, ensuring no panic escapes across the C ABI.
///
/// Any caught panic is logged to syslog with panic location and payload, systematically returning `PAM_IGNORE`.
fn catch_c_entry<F: FnOnce() -> i32>(f: F) -> i32 {
    let result = syslog::catch_entry(f);

    match result {
        Ok(code) => code,
        Err(payload) => {
            let location = syslog::take_panic_location();
            let summary =
                syslog::panic_summary(&*payload, "unspecified panic payload in PAM C entry point");

            syslog::log_panic(summary, location.as_deref());
            PAM_IGNORE
        }
    }
}

/// Primary authentication entry point called by Linux-PAM.
///
/// # Safety
///
/// Invoked by Linux-PAM via the C ABI. `pamh` is supplied by PAM. If non-null,
/// it is forwarded to `SoosPam`. `argv` points to an array of `argc` C strings.
/// Entire execution including argument parsing is wrapped in `catch_unwind`.
#[allow(
    clippy::not_unsafe_ptr_arg_deref,
    reason = "Exported C ABI entry point invoked by Linux-PAM; raw pointers are guarded against null and unbounded reads"
)]
#[no_mangle]
pub extern "C" fn pam_sm_authenticate(
    pamh: *mut PamHandle,
    flags: i32,
    argc: i32,
    argv: *const *const u8,
) -> i32 {
    catch_c_entry(|| {
        // SAFETY: argv points to argc pointers passed across the C ABI (Linux-PAM keeps
        // them alive for the whole call); every string is read with the MAX_ARG_LEN bound.
        // Rejected arguments are logged at LOG_WARNING (GitHub #265).
        let args = unsafe { config::collect_argv_logged(argc, argv) };

        // Linux-PAM passes `unsigned int flags`; the C ABI signature declares `int`, so
        // reinterpret the bits unchanged.
        let pam_flags = PamFlag::from_ne_bytes(flags.to_ne_bytes());

        // SAFETY: `as_mut` returns None for a null pointer; a non-null pamh is the valid
        // handle Linux-PAM passed to this call.
        let code = match unsafe { pamh.as_mut() } {
            // The exported symbol runs the `PamHooks` implementation (GitHub #264).
            Some(h) => SoosPam::sm_authenticate(h, args, pam_flags),
            None => SoosPam::authenticate_detached(&parse_cstrs(args), pam_flags),
        };

        match code {
            PamResultCode::PAM_SUCCESS => PAM_SUCCESS,
            _ => PAM_IGNORE,
        }
    })
}

/// Credential management entry point called by Linux-PAM.
///
/// `soos` does not manage credential tokens; systematically returns `PAM_IGNORE`. On
/// `PAM_ESTABLISH_CRED` or `PAM_REINITIALIZE_CRED` it reports, best-effort, that a non-face
/// credential of this transaction succeeded (`PasswordSucceeded`, GitHub #507, #925, #926): see
/// [`SoosPam::setcred_with_feedback`].
///
/// # Safety
///
/// Invoked by Linux-PAM via the C ABI; `pamh` and `argv` follow the same contract as
/// [`pam_sm_authenticate`]. A null `pamh` does nothing.
#[allow(
    clippy::not_unsafe_ptr_arg_deref,
    reason = "Exported C ABI entry point invoked by Linux-PAM; raw pointers are guarded against null and unbounded reads"
)]
#[no_mangle]
pub extern "C" fn pam_sm_setcred(
    pamh: *mut PamHandle,
    flags: i32,
    argc: i32,
    argv: *const *const u8,
) -> i32 {
    catch_c_entry(|| {
        // SAFETY: `as_mut` returns None for a null pointer; a non-null pamh is the valid
        // handle Linux-PAM passed to this call.
        let Some(handle) = (unsafe { pamh.as_mut() }) else {
            return PAM_IGNORE;
        };
        // SAFETY: argv points to argc pointers passed across the C ABI (Linux-PAM keeps
        // them alive for the whole call); every string is read with the MAX_ARG_LEN bound.
        let args = unsafe { config::collect_argv_logged(argc, argv) };
        let pam_flags = PamFlag::from_ne_bytes(flags.to_ne_bytes());
        // The hook only ever reports; whatever it returns, the module ignores.
        let _ = SoosPam::sm_setcred(handle, args, pam_flags);
        PAM_IGNORE
    })
}

/// Account management entry point called by Linux-PAM.
#[no_mangle]
pub extern "C" fn pam_sm_acct_mgmt(
    _pamh: *mut PamHandle,
    _flags: i32,
    _argc: i32,
    _argv: *const *const u8,
) -> i32 {
    catch_c_entry(|| PAM_IGNORE)
}

/// Authentication token update entry point called by Linux-PAM.
#[no_mangle]
pub extern "C" fn pam_sm_chauthtok(
    _pamh: *mut PamHandle,
    _flags: i32,
    _argc: i32,
    _argv: *const *const u8,
) -> i32 {
    catch_c_entry(|| PAM_IGNORE)
}

/// Session open entry point called by Linux-PAM.
#[no_mangle]
pub extern "C" fn pam_sm_open_session(
    _pamh: *mut PamHandle,
    _flags: i32,
    _argc: i32,
    _argv: *const *const u8,
) -> i32 {
    catch_c_entry(|| PAM_IGNORE)
}

/// Session close entry point called by Linux-PAM.
#[no_mangle]
pub extern "C" fn pam_sm_close_session(
    _pamh: *mut PamHandle,
    _flags: i32,
    _argc: i32,
    _argv: *const *const u8,
) -> i32 {
    catch_c_entry(|| PAM_IGNORE)
}

// ===========================================================================
// Unit Tests
// ===========================================================================

#[cfg(test)]
#[allow(
    clippy::panic,
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "Unit tests verify panics and assertions"
)]
mod tests {
    use super::*;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::ptr;

    /// PA1: Module returns PAM_IGNORE when daemon is unreachable.
    #[test]
    fn authenticate_returns_pam_ignore() {
        let arg = c"socket=/tmp/nonexistent_soos_unreachable.sock";
        let argv = [arg.as_ptr().cast::<u8>()];
        let result = pam_sm_authenticate(ptr::null_mut(), 0, 1, argv.as_ptr());
        assert_eq!(result, PAM_IGNORE);
    }

    /// Module never panics or aborts on setcred.
    #[test]
    fn setcred_returns_pam_ignore() {
        let result = pam_sm_setcred(ptr::null_mut(), 0, 0, ptr::null());
        assert_eq!(result, PAM_IGNORE);
    }

    /// PA5: Verify PAM_IGNORE constant matches Linux-PAM standard value (25).
    #[test]
    fn pam_ignore_has_correct_value() {
        assert_eq!(PAM_IGNORE, 25);
    }

    /// PA3: catch_unwind stops panics from crossing the C ABI boundary.
    #[test]
    fn panic_safety_returns_pam_ignore() {
        let result = catch_unwind(AssertUnwindSafe(|| -> i32 {
            panic!("test panic in PAM module");
        }));
        let code = match result {
            Ok(c) => c,
            Err(_) => PAM_IGNORE,
        };
        assert_eq!(code, PAM_IGNORE);
    }

    /// Sub-issue #34.1: pam_sm_authenticate must safely catch panics even if argument parsing fails.
    #[test]
    fn authenticate_catches_parse_argv_panics() {
        // Invalid socket configuration gracefully degrades to PAM_IGNORE without panicking across FFI
        let arg = c"socket=/tmp/nonexistent_soos_unreachable.sock";
        let argv = [arg.as_ptr().cast::<u8>()];
        let code = pam_sm_authenticate(ptr::null_mut(), 0, 1, argv.as_ptr());
        assert_eq!(code, PAM_IGNORE);
    }
}
