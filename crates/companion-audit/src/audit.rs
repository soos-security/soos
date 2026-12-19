//! Fixed-text audit lines of the passkey ceremonies, of the remote unlock and of the remote
//! lock (`remote login accepted`, `passkey registered`, `remote unlock requested`, `remote
//! lock requested` (GitHub #607); ADR 2026-10-06 "Tailscale Funnel Access and In-House Passkey Authentication
//! for `soos-remote`", constraint C15), and of the failed-password alerts (`password alerts
//! active`, `password alerts unavailable`, `password alert acknowledgement not persisted`;
//! ADR 2026-10-06 "Failed-Password Alerts in `soos-remote` From the System Journal", A-11), and of
//! Web Push (`push subscription added`, `push subscription removed`, `push delivery failed`,
//! `push sender unavailable`, `push notifications unavailable`; ADR 2026-10-06 "Web Push
//! Notifications for Failed-Password Alerts Through a Separate Sender Unit", W-14), and of the
//! live camera view (`camera view started`, `camera view ended`, `camera view refused`; ADR
//! 2026-10-07 "Live Camera View in `soos-remote` Through the Daemon Preview Channel"), and of
//! the offline history (`offline alerts active`, `offline alerts unavailable`, `offline history
//! not persisted`; ADR 2026-10-13 "Offline History and Back-Online Push Notifications in
//! `soos-remote`").
//!
//! Each line is one `INFO` or `WARN` event with a constant message. The passkey and remote
//! lock/unlock lines (security review 2026-11-10 batch 1, GitHub #478; ADR 2026-11-20
//! "Passkey-Set Notices, Funnel Unlock Notices and Attributed Audit Lines in `soos-remote`")
//! add fixed-vocabulary fields only: `path` (`tailnet` or `funnel`), `credential` (the 8-hex
//! fingerprint of SHA-256(credential id) that `soos-remote passkeys list` prints, never the
//! id), the `added`/`removed` counts of a passkey-set change and the `ended` count of `web
//! sessions revoked` (`soos-remote sessions revoke-all`, GitHub #749); `camera view started` and
//! `camera view ended` carry `path` and `credential` of the passkey that authorized the view
//! (GitHub #591, owner decision Q4 of 2026-12-10); every other line has no field. It is
//! dispatched to the current subscriber after its own `enabled` check instead of through a
//! `tracing` macro: a macro callsite caches its interest process-wide, so a callsite first reached on a thread
//! without a subscriber would stay disabled for a subscriber scoped to another thread (the
//! audit line would be lost). Nothing here ever carries an identity, a login, an address, a
//! session id, a key or request data.

use tracing::callsite::{Callsite, Identifier};
use tracing::field::{FieldSet, Value};
use tracing::metadata::Kind;
use tracing::subscriber::Interest;
use tracing::{Event, Level, Metadata};

use soos_companion_credentials::passkey_watch::PasskeySetChange;
use soos_companion_identity::identity::PathClass;

/// Static callsite of one audit line.
struct AuditCallsite(&'static Metadata<'static>);

impl Callsite for AuditCallsite {
    fn set_interest(&self, _interest: Interest) {}

    fn metadata(&self) -> &Metadata<'_> {
        self.0
    }
}

/// The only field of an audit event without attribution.
const FIELDS: &[&str] = &["message"];
/// Fields of an attributed passkey action (GitHub #478).
const ATTRIBUTED: &[&str] = &["message", "path", "credential"];
/// Fields of a remote lock or of an unlock refusal (GitHub #478).
const PATH_ONLY: &[&str] = &["message", "path"];
/// Fields of a passkey-set change (GitHub #478).
const COUNTS: &[&str] = &["message", "added", "removed"];
/// Fields of `web sessions revoked` (GitHub #749).
const ENDED: &[&str] = &["message", "ended"];
/// Fields of `remote location request` (GitHub #679): the outcome word only, never a
/// position, a path class or a credential.
const OUTCOME: &[&str] = &["message", "outcome"];
/// Fields of the engine's and the phone's threshold changes (GitHub #839).
const THRESHOLD: &[&str] = &["message", "threshold"];
const ATTRIBUTED_THRESHOLD: &[&str] = &["message", "path", "credential", "threshold"];

static LOCATE_CALLSITE: AuditCallsite = AuditCallsite(&LOCATE_META);
static LOCATE_META: Metadata<'static> = Metadata::new(
    "remote location request",
    "soos_remote::audit",
    Level::INFO,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(OUTCOME, Identifier(&LOCATE_CALLSITE)),
    Kind::EVENT,
);

static CAMERA_STARTED_CALLSITE: AuditCallsite = AuditCallsite(&CAMERA_STARTED_META);
static CAMERA_STARTED_META: Metadata<'static> = Metadata::new(
    "camera view started",
    "soos_remote::audit",
    Level::INFO,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(ATTRIBUTED, Identifier(&CAMERA_STARTED_CALLSITE)),
    Kind::EVENT,
);

static CAMERA_ENDED_CALLSITE: AuditCallsite = AuditCallsite(&CAMERA_ENDED_META);
static CAMERA_ENDED_META: Metadata<'static> = Metadata::new(
    "camera view ended",
    "soos_remote::audit",
    Level::INFO,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(ATTRIBUTED, Identifier(&CAMERA_ENDED_CALLSITE)),
    Kind::EVENT,
);

static CAMERA_REFUSED_CALLSITE: AuditCallsite = AuditCallsite(&CAMERA_REFUSED_META);
static CAMERA_REFUSED_META: Metadata<'static> = Metadata::new(
    "camera view refused",
    "soos_remote::audit",
    Level::WARN,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(FIELDS, Identifier(&CAMERA_REFUSED_CALLSITE)),
    Kind::EVENT,
);

static LOGIN_CALLSITE: AuditCallsite = AuditCallsite(&LOGIN_META);
static LOGIN_META: Metadata<'static> = Metadata::new(
    "remote login accepted",
    "soos_remote::audit",
    Level::INFO,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(ATTRIBUTED, Identifier(&LOGIN_CALLSITE)),
    Kind::EVENT,
);

static REGISTERED_CALLSITE: AuditCallsite = AuditCallsite(&REGISTERED_META);
static REGISTERED_META: Metadata<'static> = Metadata::new(
    "passkey registered",
    "soos_remote::audit",
    Level::INFO,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(ATTRIBUTED, Identifier(&REGISTERED_CALLSITE)),
    Kind::EVENT,
);

static UNLOCK_CALLSITE: AuditCallsite = AuditCallsite(&UNLOCK_META);
static UNLOCK_META: Metadata<'static> = Metadata::new(
    "remote unlock requested",
    "soos_remote::audit",
    Level::INFO,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(ATTRIBUTED, Identifier(&UNLOCK_CALLSITE)),
    Kind::EVENT,
);

static ALERTS_ACTIVE_CALLSITE: AuditCallsite = AuditCallsite(&ALERTS_ACTIVE_META);
static ALERTS_ACTIVE_META: Metadata<'static> = Metadata::new(
    "password alerts active",
    "soos_remote::audit",
    Level::INFO,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(FIELDS, Identifier(&ALERTS_ACTIVE_CALLSITE)),
    Kind::EVENT,
);

static ALERTS_UNAVAILABLE_CALLSITE: AuditCallsite = AuditCallsite(&ALERTS_UNAVAILABLE_META);
static ALERTS_UNAVAILABLE_META: Metadata<'static> = Metadata::new(
    "password alerts unavailable",
    "soos_remote::audit",
    Level::WARN,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(FIELDS, Identifier(&ALERTS_UNAVAILABLE_CALLSITE)),
    Kind::EVENT,
);

static ALERTS_ACK_CALLSITE: AuditCallsite = AuditCallsite(&ALERTS_ACK_META);
static ALERTS_ACK_META: Metadata<'static> = Metadata::new(
    "password alert acknowledgement not persisted",
    "soos_remote::audit",
    Level::WARN,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(FIELDS, Identifier(&ALERTS_ACK_CALLSITE)),
    Kind::EVENT,
);

static PUSH_ADDED_CALLSITE: AuditCallsite = AuditCallsite(&PUSH_ADDED_META);
static PUSH_ADDED_META: Metadata<'static> = Metadata::new(
    "push subscription added",
    "soos_remote::audit",
    Level::INFO,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(FIELDS, Identifier(&PUSH_ADDED_CALLSITE)),
    Kind::EVENT,
);

static PUSH_REMOVED_CALLSITE: AuditCallsite = AuditCallsite(&PUSH_REMOVED_META);
static PUSH_REMOVED_META: Metadata<'static> = Metadata::new(
    "push subscription removed",
    "soos_remote::audit",
    Level::INFO,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(FIELDS, Identifier(&PUSH_REMOVED_CALLSITE)),
    Kind::EVENT,
);

static PUSH_FAILED_CALLSITE: AuditCallsite = AuditCallsite(&PUSH_FAILED_META);
static PUSH_FAILED_META: Metadata<'static> = Metadata::new(
    "push delivery failed",
    "soos_remote::audit",
    Level::WARN,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(FIELDS, Identifier(&PUSH_FAILED_CALLSITE)),
    Kind::EVENT,
);

static PUSH_SENDER_CALLSITE: AuditCallsite = AuditCallsite(&PUSH_SENDER_META);
static PUSH_SENDER_META: Metadata<'static> = Metadata::new(
    "push sender unavailable",
    "soos_remote::audit",
    Level::WARN,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(FIELDS, Identifier(&PUSH_SENDER_CALLSITE)),
    Kind::EVENT,
);

static PUSH_UNAVAILABLE_CALLSITE: AuditCallsite = AuditCallsite(&PUSH_UNAVAILABLE_META);
static PUSH_UNAVAILABLE_META: Metadata<'static> = Metadata::new(
    "push notifications unavailable",
    "soos_remote::audit",
    Level::WARN,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(FIELDS, Identifier(&PUSH_UNAVAILABLE_CALLSITE)),
    Kind::EVENT,
);

static OFFLINE_ACTIVE_CALLSITE: AuditCallsite = AuditCallsite(&OFFLINE_ACTIVE_META);
static OFFLINE_ACTIVE_META: Metadata<'static> = Metadata::new(
    "offline alerts active",
    "soos_remote::audit",
    Level::INFO,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(FIELDS, Identifier(&OFFLINE_ACTIVE_CALLSITE)),
    Kind::EVENT,
);

static OFFLINE_UNAVAILABLE_CALLSITE: AuditCallsite = AuditCallsite(&OFFLINE_UNAVAILABLE_META);
static OFFLINE_UNAVAILABLE_META: Metadata<'static> = Metadata::new(
    "offline alerts unavailable",
    "soos_remote::audit",
    Level::WARN,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(FIELDS, Identifier(&OFFLINE_UNAVAILABLE_CALLSITE)),
    Kind::EVENT,
);

static OFFLINE_NOT_PERSISTED_CALLSITE: AuditCallsite = AuditCallsite(&OFFLINE_NOT_PERSISTED_META);
static OFFLINE_NOT_PERSISTED_META: Metadata<'static> = Metadata::new(
    "offline history not persisted",
    "soos_remote::audit",
    Level::WARN,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(FIELDS, Identifier(&OFFLINE_NOT_PERSISTED_CALLSITE)),
    Kind::EVENT,
);

static CAMERA_AUTHORIZED_CALLSITE: AuditCallsite = AuditCallsite(&CAMERA_AUTHORIZED_META);
static CAMERA_AUTHORIZED_META: Metadata<'static> = Metadata::new(
    "camera view authorized",
    "soos_remote::audit",
    Level::INFO,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(ATTRIBUTED, Identifier(&CAMERA_AUTHORIZED_CALLSITE)),
    Kind::EVENT,
);

static UNLOCK_REFUSED_CALLSITE: AuditCallsite = AuditCallsite(&UNLOCK_REFUSED_META);
static UNLOCK_REFUSED_META: Metadata<'static> = Metadata::new(
    "remote unlock refused",
    "soos_remote::audit",
    Level::WARN,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(PATH_ONLY, Identifier(&UNLOCK_REFUSED_CALLSITE)),
    Kind::EVENT,
);

static UNLOCK_LOCKED_OUT_CALLSITE: AuditCallsite = AuditCallsite(&UNLOCK_LOCKED_OUT_META);
static UNLOCK_LOCKED_OUT_META: Metadata<'static> = Metadata::new(
    "remote unlock locked out",
    "soos_remote::audit",
    Level::WARN,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(PATH_ONLY, Identifier(&UNLOCK_LOCKED_OUT_CALLSITE)),
    Kind::EVENT,
);

static LOST_MODE_CALLSITE: AuditCallsite = AuditCallsite(&LOST_MODE_META);
static LOST_MODE_META: Metadata<'static> = Metadata::new(
    "remote lost mode requested",
    "soos_remote::audit",
    Level::WARN,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(ATTRIBUTED, Identifier(&LOST_MODE_CALLSITE)),
    Kind::EVENT,
);

static LOST_MODE_REFUSED_CALLSITE: AuditCallsite = AuditCallsite(&LOST_MODE_REFUSED_META);
static LOST_MODE_REFUSED_META: Metadata<'static> = Metadata::new(
    "remote lost mode refused",
    "soos_remote::audit",
    Level::WARN,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(PATH_ONLY, Identifier(&LOST_MODE_REFUSED_CALLSITE)),
    Kind::EVENT,
);

static LOCK_CALLSITE: AuditCallsite = AuditCallsite(&LOCK_META);
static LOCK_META: Metadata<'static> = Metadata::new(
    "remote lock requested",
    "soos_remote::audit",
    Level::INFO,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(PATH_ONLY, Identifier(&LOCK_CALLSITE)),
    Kind::EVENT,
);

static SESSIONS_REVOKED_CALLSITE: AuditCallsite = AuditCallsite(&SESSIONS_REVOKED_META);
static SESSIONS_REVOKED_META: Metadata<'static> = Metadata::new(
    "web sessions revoked",
    "soos_remote::audit",
    Level::WARN,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(ENDED, Identifier(&SESSIONS_REVOKED_CALLSITE)),
    Kind::EVENT,
);

static PASSKEY_SET_CALLSITE: AuditCallsite = AuditCallsite(&PASSKEY_SET_META);
static PASSKEY_SET_META: Metadata<'static> = Metadata::new(
    "passkey set changed",
    "soos_remote::audit",
    Level::WARN,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(COUNTS, Identifier(&PASSKEY_SET_CALLSITE)),
    Kind::EVENT,
);

static RING_REQUESTED_CALLSITE: AuditCallsite = AuditCallsite(&RING_REQUESTED_META);
static RING_REQUESTED_META: Metadata<'static> = Metadata::new(
    "ring requested",
    "soos_remote::audit",
    Level::INFO,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(ATTRIBUTED, Identifier(&RING_REQUESTED_CALLSITE)),
    Kind::EVENT,
);

static RING_STARTED_CALLSITE: AuditCallsite = AuditCallsite(&RING_STARTED_META);
static RING_STARTED_META: Metadata<'static> = Metadata::new(
    "ring started",
    "soos_remote::audit",
    Level::INFO,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(FIELDS, Identifier(&RING_STARTED_CALLSITE)),
    Kind::EVENT,
);

static RING_ENDED_CALLSITE: AuditCallsite = AuditCallsite(&RING_ENDED_META);
static RING_ENDED_META: Metadata<'static> = Metadata::new(
    "ring ended",
    "soos_remote::audit",
    Level::INFO,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(FIELDS, Identifier(&RING_ENDED_CALLSITE)),
    Kind::EVENT,
);

static RING_REFUSED_CALLSITE: AuditCallsite = AuditCallsite(&RING_REFUSED_META);
static RING_REFUSED_META: Metadata<'static> = Metadata::new(
    "ring refused",
    "soos_remote::audit",
    Level::WARN,
    Some(file!()),
    Some(line!()),
    Some(module_path!()),
    FieldSet::new(FIELDS, Identifier(&RING_REFUSED_CALLSITE)),
    Kind::EVENT,
);

/// Dispatches one audit event whose message is the metadata name.
fn emit(meta: &'static Metadata<'static>) {
    emit_with(meta, &[]);
}

/// Dispatches one audit event whose message is the metadata name, with the fixed-vocabulary
/// `extra` field values (each name must be a field of `meta`; an unknown name is skipped).
fn emit_with(meta: &'static Metadata<'static>, extra: &[(&str, &dyn Value)]) {
    tracing::dispatcher::get_default(|dispatch| {
        if !dispatch.enabled(meta) {
            return;
        }
        let fields = meta.fields();
        let Some(field) = fields.field("message") else {
            return;
        };
        let message: &str = meta.name();
        let mut named = Vec::with_capacity(extra.len());
        for (name, value) in extra {
            if let Some(found) = fields.field(name) {
                named.push((found, *value));
            }
        }
        match named.as_slice() {
            [] => {
                let values = [(&field, Some(&message as &dyn Value))];
                dispatch.event(&Event::new(meta, &fields.value_set(&values)));
            }
            [(a, va)] => {
                let values = [(&field, Some(&message as &dyn Value)), (a, Some(*va))];
                dispatch.event(&Event::new(meta, &fields.value_set(&values)));
            }
            [(a, va), (b, vb)] => {
                let values = [
                    (&field, Some(&message as &dyn Value)),
                    (a, Some(*va)),
                    (b, Some(*vb)),
                ];
                dispatch.event(&Event::new(meta, &fields.value_set(&values)));
            }
            [(a, va), (b, vb), (c, vc), ..] => {
                let values = [
                    (&field, Some(&message as &dyn Value)),
                    (a, Some(*va)),
                    (b, Some(*vb)),
                    (c, Some(*vc)),
                ];
                dispatch.event(&Event::new(meta, &fields.value_set(&values)));
            }
        }
    });
}

/// The fixed `path` value of a request class.
fn path_word(path: PathClass) -> &'static str {
    match path {
        PathClass::Tailnet => "tailnet",
        PathClass::Funnel => "funnel",
    }
}

/// Emits `meta` with `path` and the 8-hex fingerprint of `credential_hash`
/// (SHA-256(credential id)).
fn emit_attributed(meta: &'static Metadata<'static>, path: PathClass, credential_hash: &[u8; 32]) {
    let path = path_word(path);
    let fingerprint = fingerprint_of(credential_hash);
    let fingerprint: &str = fingerprint.as_str();
    emit_with(
        meta,
        &[
            ("path", &path as &dyn Value),
            ("credential", &fingerprint as &dyn Value),
        ],
    );
}

/// The 8-hex fingerprint of a credential hash.
fn fingerprint_of(credential_hash: &[u8; 32]) -> String {
    credential_hash
        .iter()
        .take(4)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Emits `meta` with `path` only.
fn emit_path(meta: &'static Metadata<'static>, path: PathClass) {
    let path = path_word(path);
    emit_with(meta, &[("path", &path as &dyn Value)]);
}

/// `INFO remote login accepted path=… credential=…` (one line per accepted Funnel or tailnet
/// login).
pub fn login_accepted(path: PathClass, credential_hash: &[u8; 32]) {
    emit_attributed(&LOGIN_META, path, credential_hash);
}

/// `INFO passkey registered path=tailnet credential=…` (one line per stored passkey;
/// registration is tailnet only).
pub fn passkey_registered(credential_hash: &[u8; 32]) {
    emit_attributed(&REGISTERED_META, PathClass::Tailnet, credential_hash);
}

/// `INFO remote unlock requested path=… credential=…` (one line per accepted unlock, right
/// before `UnlockSession`).
pub fn unlock_requested(path: PathClass, credential_hash: &[u8; 32]) {
    emit_attributed(&UNLOCK_META, path, credential_hash);
}

/// `WARN remote unlock refused path=…` (a counted unlock refusal or a lockout refusal; rate
/// gated by the caller to one line per `UNLOCK_REFUSED_AUDIT_MIN_INTERVAL_MS`).
pub fn unlock_refused(path: PathClass) {
    emit_path(&UNLOCK_REFUSED_META, path);
}

/// `WARN remote unlock locked out path=…` (the counted unlock failure that started a
/// lockout; once per transition).
pub fn unlock_locked_out(path: PathClass) {
    emit_path(&UNLOCK_LOCKED_OUT_META, path);
}

/// `INFO remote lock requested path=…` (one line per accepted lock, right before
/// `LockSession`; security review 2026-11-10, GitHub #607: a lock loop is visible in the
/// journal).
pub fn lock_requested(path: PathClass) {
    emit_path(&LOCK_META, path);
}

/// `WARN remote lost mode requested path=… credential=…` (one line per accepted lost-mode
/// request, right before the daemon is asked to arm the latch; GitHub #570).
pub fn lost_mode_requested(path: PathClass, credential_hash: &[u8; 32]) {
    emit_attributed(&LOST_MODE_META, path, credential_hash);
}

/// `WARN remote lost mode refused path=…` (a counted lost-mode refusal or a lockout refusal;
/// rate gated by the caller; GitHub #570).
pub fn lost_mode_refused(path: PathClass) {
    emit_path(&LOST_MODE_REFUSED_META, path);
}

/// `INFO camera view authorized path=… credential=…` (an accepted camera-start assertion;
/// `camera view started` stays the field-less line of the first frame).
pub fn camera_view_authorized(path: PathClass, credential_hash: &[u8; 32]) {
    emit_attributed(&CAMERA_AUTHORIZED_META, path, credential_hash);
}

/// `WARN passkey set changed added=N removed=M` (the passkey-set watch saw a change of the
/// stored credential ids, a direct file edit included).
pub fn passkey_set_changed(change: PasskeySetChange) {
    emit_with(
        &PASSKEY_SET_META,
        &[
            ("added", &change.added as &dyn Value),
            ("removed", &change.removed as &dyn Value),
        ],
    );
}

/// `WARN web sessions revoked ended=<n>`: `soos-remote sessions revoke-all` ended `ended`
/// live web sessions (GitHub #749). A count only.
pub fn web_sessions_revoked(ended: u64) {
    emit_with(&SESSIONS_REVOKED_META, &[("ended", &ended as &dyn Value)]);
}

/// `INFO password alerts active` (once per transition to `active`).
pub fn alerts_active() {
    emit(&ALERTS_ACTIVE_META);
}

/// `WARN password alerts unavailable` (once per transition to `unavailable`).
pub fn alerts_unavailable() {
    emit(&ALERTS_UNAVAILABLE_META);
}

/// `WARN password alert acknowledgement not persisted` (an invalid acknowledgement file at
/// start, or a failed write, once per failure transition).
pub fn alerts_ack_not_persisted() {
    emit(&ALERTS_ACK_META);
}

/// `INFO push subscription added` (one line per stored new push subscription).
pub fn push_subscription_added() {
    emit(&PUSH_ADDED_META);
}

/// `INFO push subscription removed` (one line per removed push subscription).
pub fn push_subscription_removed() {
    emit(&PUSH_REMOVED_META);
}

/// `WARN push delivery failed` (once per transition into delivery failure).
pub fn push_delivery_failed() {
    emit(&PUSH_FAILED_META);
}

/// `WARN push sender unavailable` (once per transition to an unreachable sender).
pub fn push_sender_unavailable() {
    emit(&PUSH_SENDER_META);
}

/// `WARN push notifications unavailable` (once, when the push store cannot be used at start).
pub fn push_unavailable() {
    emit(&PUSH_UNAVAILABLE_META);
}

/// `INFO camera view started path=… credential=…` (head and first part of a live camera view
/// written; attributed to the path class and passkey of the camera start, GitHub #591).
pub fn camera_view_started(path: PathClass, credential_hash: &[u8; 32]) {
    emit_attributed(&CAMERA_STARTED_META, path, credential_hash);
}

/// `INFO camera view ended path=… credential=…` (once per view that showed pixels, when it
/// ends; the same attribution as its `camera view started` line, GitHub #591).
pub fn camera_view_ended(path: PathClass, credential_hash: &[u8; 32]) {
    emit_attributed(&CAMERA_ENDED_META, path, credential_hash);
}

/// `WARN camera view refused` (a refused camera start or stream request; rate gated by the
/// caller to one line per `CAMERA_REFUSED_AUDIT_MIN_INTERVAL_MS`).
pub fn camera_view_refused() {
    emit(&CAMERA_REFUSED_META);
}

/// `INFO offline alerts active` (the offline history store was usable at start).
pub fn offline_active() {
    emit(&OFFLINE_ACTIVE_META);
}

/// `WARN offline alerts unavailable` (the offline history store was refused at start).
pub fn offline_unavailable() {
    emit(&OFFLINE_UNAVAILABLE_META);
}

/// `WARN offline history not persisted` (once per streak of failed history writes).
pub fn offline_not_persisted() {
    emit(&OFFLINE_NOT_PERSISTED_META);
}

/// `INFO ring requested path=… credential=…` (an accepted ring-start assertion, right before the
/// ring is started; never a volume, a duration or an output).
pub fn ring_requested(path: PathClass, credential_hash: &[u8; 32]) {
    emit_attributed(&RING_REQUESTED_META, path, credential_hash);
}

/// `INFO remote location request outcome=…` (GitHub #679): one line per locate request that
/// reached the passkey or the location service, with the fixed outcome word only (the journal
/// adds the time). Never a position, an accuracy, a path class or a credential.
pub fn locate_request(outcome: soos_locate_types::LocateOutcome) {
    let word: &str = outcome.as_str();
    emit_with(&LOCATE_META, &[("outcome", &word as &dyn Value)]);
}

/// `INFO ring started` (the PC began to play the alarm).
pub fn ring_started() {
    emit(&RING_STARTED_META);
}

/// `INFO ring ended` (once per ring, when it is over).
pub fn ring_ended() {
    emit(&RING_ENDED_META);
}

/// `WARN ring refused` (a refused ring start; rate gated by the caller to one line per
/// `RING_REFUSED_AUDIT_MIN_INTERVAL_MS`).
pub fn ring_refused() {
    emit(&RING_REFUSED_META);
}

// ---------------------------------------------------------------------------------------
// Intruder alarm (GitHub #743, spec `AI/architect_spec_intruder_alarm.md` §1b.10): fixed
// texts, no field; never an account, a typed text, a path, a volume, a count or a device.
// ---------------------------------------------------------------------------------------

/// Declares the static callsite and metadata of one field-less audit line.
/// The optional last argument names the field set of an attributed phone line (part 1c).
macro_rules! intruder_meta {
    ($callsite:ident, $meta:ident, $text:literal, $level:expr) => {
        intruder_meta!($callsite, $meta, $text, $level, FIELDS);
    };
    ($callsite:ident, $meta:ident, $text:literal, $level:expr, $fields:expr) => {
        static $callsite: AuditCallsite = AuditCallsite(&$meta);
        static $meta: Metadata<'static> = Metadata::new(
            $text,
            "soos_remote::audit",
            $level,
            Some(file!()),
            Some(line!()),
            Some(module_path!()),
            FieldSet::new($fields, Identifier(&$callsite)),
            Kind::EVENT,
        );
    };
}

intruder_meta!(
    IA_ARMED_PC_CS,
    IA_ARMED_PC_META,
    "intruder alarm armed source=pc",
    Level::INFO
);
intruder_meta!(
    IA_ARMED_PHONE_CS,
    IA_ARMED_PHONE_META,
    "intruder alarm armed source=phone",
    Level::INFO
);
intruder_meta!(
    IA_DISARMED_PC_CS,
    IA_DISARMED_PC_META,
    "intruder alarm disarmed source=pc",
    Level::INFO
);
intruder_meta!(
    IA_DISARMED_PHONE_CS,
    IA_DISARMED_PHONE_META,
    "intruder alarm disarmed source=phone",
    Level::INFO
);
intruder_meta!(
    IA_DISARMED_FILE_CS,
    IA_DISARMED_FILE_META,
    "intruder alarm disarmed source=file",
    Level::INFO
);
// Part 1c (spec §1c.5): the phone lines, attributed (`path`, and `credential` for the disarm).
intruder_meta!(
    IA_ARMED_BY_PHONE_CS,
    IA_ARMED_BY_PHONE_META,
    "intruder alarm armed source=phone",
    Level::INFO,
    PATH_ONLY
);
intruder_meta!(
    IA_DISARMED_BY_PHONE_CS,
    IA_DISARMED_BY_PHONE_META,
    "intruder alarm disarmed source=phone",
    Level::INFO,
    ATTRIBUTED
);
intruder_meta!(
    IA_DISARM_REFUSED_CS,
    IA_DISARM_REFUSED_META,
    "intruder alarm disarm refused",
    Level::WARN,
    PATH_ONLY
);
intruder_meta!(
    IA_TRIGGERED_CS,
    IA_TRIGGERED_META,
    "intruder alarm triggered",
    Level::WARN
);
intruder_meta!(
    IA_RING_STARTED_CS,
    IA_RING_STARTED_META,
    "intruder alarm ring started",
    Level::INFO
);
intruder_meta!(
    IA_RING_FAILED_CS,
    IA_RING_FAILED_META,
    "intruder alarm ring failed",
    Level::WARN
);
intruder_meta!(
    IA_RING_ENDED_CS,
    IA_RING_ENDED_META,
    "intruder alarm ring ended",
    Level::INFO
);
intruder_meta!(
    IA_PREEMPTED_CS,
    IA_PREEMPTED_META,
    "intruder alarm preempted find ring",
    Level::INFO
);
intruder_meta!(
    IA_UNREADABLE_CS,
    IA_UNREADABLE_META,
    "intruder alarm state unreadable",
    Level::WARN
);
intruder_meta!(
    IA_NOT_REPORTED_CS,
    IA_NOT_REPORTED_META,
    "intruder alarm lock state not reported",
    Level::WARN
);
intruder_meta!(
    IA_DROPPED_CS,
    IA_DROPPED_META,
    "intruder alarm attempt dropped",
    Level::WARN
);
intruder_meta!(
    IA_RESTARTED_CS,
    IA_RESTARTED_META,
    "intruder alarm engine restarted",
    Level::WARN
);
intruder_meta!(
    IA_FAILED_CS,
    IA_FAILED_META,
    "intruder alarm engine failed",
    Level::WARN
);
// GitHub #839: the threshold lines (`threshold` is a `u8` field, never free text).
intruder_meta!(
    IA_THRESHOLD_SET_CS,
    IA_THRESHOLD_SET_META,
    "intruder alarm threshold set source=phone",
    Level::INFO,
    ATTRIBUTED_THRESHOLD
);
intruder_meta!(
    IA_THRESHOLD_FILE_CS,
    IA_THRESHOLD_FILE_META,
    "intruder alarm threshold changed source=file",
    Level::INFO,
    THRESHOLD
);
intruder_meta!(
    IA_THRESHOLD_TOML_CS,
    IA_THRESHOLD_TOML_META,
    "intruder alarm threshold changed source=remote_toml",
    Level::INFO,
    THRESHOLD
);
intruder_meta!(
    IA_THRESHOLD_UNREADABLE_CS,
    IA_THRESHOLD_UNREADABLE_META,
    "intruder alarm threshold file unreadable",
    Level::WARN
);
intruder_meta!(
    IA_THRESHOLD_REFUSED_CS,
    IA_THRESHOLD_REFUSED_META,
    "intruder alarm threshold refused",
    Level::WARN,
    PATH_ONLY
);
// Part 2 (spec §2.3; auditor constraint C12): no path, no errno, no time.
intruder_meta!(
    IA_LIGHT_FAILED_CS,
    IA_LIGHT_FAILED_META,
    "intruder alarm light failed",
    Level::WARN
);
// Part 2b (spec §2b.4; auditor constraint C7 of part 2b): fixed text, no field at all.
intruder_meta!(
    IA_FLASH_ENDED_CS,
    IA_FLASH_ENDED_META,
    "intruder alarm flash ended",
    Level::INFO
);

/// `INFO intruder alarm armed source=pc|phone` (the armed state turned on).
pub fn intruder_alarm_armed(source: soos_intruder::ArmSource) {
    match source {
        soos_intruder::ArmSource::Pc => emit(&IA_ARMED_PC_META),
        soos_intruder::ArmSource::Phone => emit(&IA_ARMED_PHONE_META),
    }
}

/// `INFO intruder alarm disarmed source=pc|phone` (the armed state turned off).
pub fn intruder_alarm_disarmed(source: soos_intruder::ArmSource) {
    match source {
        soos_intruder::ArmSource::Pc => emit(&IA_DISARMED_PC_META),
        soos_intruder::ArmSource::Phone => emit(&IA_DISARMED_PHONE_META),
    }
}

/// `INFO intruder alarm disarmed source=file` (F-3: the state file went missing or unreadable
/// while armed; once per transition).
pub fn intruder_alarm_disarmed_by_file() {
    emit(&IA_DISARMED_FILE_META);
}

/// `INFO intruder alarm armed source=phone path=…` (an accepted phone arm, after the state
/// changed).
pub fn intruder_alarm_armed_by_phone(path: PathClass) {
    emit_path(&IA_ARMED_BY_PHONE_META, path);
}

/// `INFO intruder alarm disarmed source=phone path=… credential=…` (an accepted phone disarm,
/// after the state changed; the credential is the 8-hex fingerprint).
pub fn intruder_alarm_disarmed_by_phone(path: PathClass, credential_hash: &[u8; 32]) {
    emit_attributed(&IA_DISARMED_BY_PHONE_META, path, credential_hash);
}

/// `WARN intruder alarm disarm refused path=…` (a lockout refusal or a counted disarm failure;
/// rate gated by the caller).
pub fn intruder_alarm_disarm_refused(path: PathClass) {
    emit_path(&IA_DISARM_REFUSED_META, path);
}

/// `INFO intruder alarm threshold set source=phone path=… credential=… threshold=…`.
pub fn intruder_alarm_threshold_set_by_phone(path: PathClass, hash: &[u8; 32], threshold: u8) {
    let (path, fingerprint) = (path_word(path), fingerprint_of(hash));
    let fingerprint: &str = fingerprint.as_str();
    emit_with(
        &IA_THRESHOLD_SET_META,
        &[
            ("path", &path as &dyn Value),
            ("credential", &fingerprint as &dyn Value),
            ("threshold", &threshold as &dyn Value),
        ],
    );
}

/// `INFO intruder alarm threshold changed source=file|remote_toml threshold=…` (not a route's).
pub fn intruder_alarm_threshold_changed(source: soos_intruder::ThresholdSource, threshold: u8) {
    let meta = match source {
        soos_intruder::ThresholdSource::Phone => &IA_THRESHOLD_FILE_META,
        soos_intruder::ThresholdSource::RemoteToml => &IA_THRESHOLD_TOML_META,
    };
    emit_with(meta, &[("threshold", &threshold as &dyn Value)]);
}

/// `WARN intruder alarm threshold file unreadable` (once per transition).
pub fn intruder_alarm_threshold_unreadable() {
    emit(&IA_THRESHOLD_UNREADABLE_META);
}

/// `WARN intruder alarm threshold refused path=…` (rate gated by the caller).
pub fn intruder_alarm_threshold_refused(path: PathClass) {
    emit_path(&IA_THRESHOLD_REFUSED_META, path);
}

/// `WARN intruder alarm triggered` (once per firing).
pub fn intruder_alarm_triggered() {
    emit(&IA_TRIGGERED_META);
}

/// `INFO intruder alarm ring started`.
pub fn intruder_alarm_ring_started() {
    emit(&IA_RING_STARTED_META);
}

/// `WARN intruder alarm ring failed` (the alarm fired but the PC could not ring).
pub fn intruder_alarm_ring_failed() {
    emit(&IA_RING_FAILED_META);
}

/// `INFO intruder alarm ring ended`.
pub fn intruder_alarm_ring_ended() {
    emit(&IA_RING_ENDED_META);
}

/// `INFO intruder alarm preempted find ring` (Q5).
pub fn intruder_alarm_preempted_find_ring() {
    emit(&IA_PREEMPTED_META);
}

/// `WARN intruder alarm state unreadable` (once per transition to unreadable).
pub fn intruder_alarm_state_unreadable() {
    emit(&IA_UNREADABLE_META);
}

/// `WARN intruder alarm lock state not reported` (rate gated by the caller).
pub fn intruder_alarm_lock_state_not_reported() {
    emit(&IA_NOT_REPORTED_META);
}

/// `WARN intruder alarm attempt dropped` (rate gated by the caller).
pub fn intruder_alarm_attempt_dropped() {
    emit(&IA_DROPPED_META);
}

/// `WARN intruder alarm engine restarted` (rate gated by the caller).
pub fn intruder_alarm_engine_restarted() {
    emit(&IA_RESTARTED_META);
}

/// `WARN intruder alarm engine failed` (once; R7).
pub fn intruder_alarm_engine_failed() {
    emit(&IA_FAILED_META);
}

/// `WARN intruder alarm light failed` (the alarm signal file could not be written; rate gated
/// by the caller; never changes the alarm).
pub fn intruder_alarm_light_failed() {
    emit(&IA_LIGHT_FAILED_META);
}

/// `INFO intruder alarm flash ended` (the light was cleared after a `show`: a disarm, an
/// observed unlock, session loss or the kill switch; never on the start-up or final clears).
pub fn intruder_alarm_flash_ended() {
    emit(&IA_FLASH_ENDED_META);
}
