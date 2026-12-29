//! Unlock with a physical security key (GitHub #817 PR 3; ADR 2026-12-12 "Physical Security
//! Key PIN Blind Relay and Unlock Modes"; `[hwkey] mode`, `off` by default).
//!
//! With `mode = off` (the default) nothing here is built and every `Auth` request is answered
//! exactly as before. Otherwise the dispatcher runs the existing request path first (every gate:
//! wire validation, `SO_PEERCRED`, local session, lost mode, proximity, elevation, deadline),
//! then the key path's own gates in step 7a for every key mode (shadow password lock, one
//! attempt in the per-UID limit, presentation-attack back-off; review MAJOR-1), and then,
//! depending on the mode:
//! - `key_only`: the face pipeline is not run; once the gates pass, the key decides alone.
//! - `key_and_face`: the face runs as today; only a matched face goes on to the key, and both
//!   are required.
//! - `fallback`: the face runs as today; only "camera unavailable" goes on to the key, never a
//!   face that did not match.
//!
//! The key step is the PIN blind relay ([`KeyUnlock::run`], one ceremony per account at a time,
//! the key I/O serialized but never held while the PAM module is asked anything): the daemon
//! finds the plugged key that proves it holds one of the user's credentials (a silent assertion
//! verified against the store, GitHub #928), refuses a key with fewer than
//! [`KEY_MIN_PIN_RETRIES`] PIN retries left (review MAJOR-2), sends its key-agreement point to `pam_soos.so`,
//! forwards the encrypted PIN hash to the key and the encrypted PIN token back, and runs the
//! assertion with the `pinUvAuthParam` the PAM module computed over the daemon's single-use
//! `clientDataHash`. An honest daemon never sees the PIN, its hash or the token (a compromised
//! root daemon could substitute the key-agreement point; see the ADR's threat model). The answer is
//! verified (`verify_unlock`), its counter committed to the store (`commit_unlock`), and only
//! the committed proof reaches [`soos_hwkey::decide`]. Every refusal and every error is a
//! non-`Allow` verdict, so the PAM module answers `PAM_IGNORE` and the password prompt follows.
//!
//! **Plain stick** (GitHub #817 PR 4; ADR 2026-12-18 "Physical Security Key Plain-Stick I/O"):
//! with `[hwkey] plain_stick` (only valid in `key_and_face`), a matched face first looks for a
//! mounted plain stick of the account ([`soos_hwkey_adapter::unlock_with_stick`], blocking, bounded
//! by the step timeout). A stick found decides on its own terms: its pad is verified, rotated,
//! read back and committed before [`soos_hwkey::decide`] sees it, and any refusal (a copy
//! detected after a rotation included) is final for this request. No stick mounted: the FIDO2
//! relay runs as before. The stick needs no PAM conversation.
//!
//! Logs carry enums only: no PIN, credential id, public key, `pinUvAuthParam`, nonce, pad,
//! filesystem UUID or user name.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use soos_hwkey::{
    decide, verify_unlock, ChallengeBook, CredentialStore, FaceOutcome, KeyFactor, KeyId, KeyMode,
    KeyPolicy, PadError, Purpose, RefuseReason, UserName, Verdict as KeyVerdict,
};
use soos_hwkey_adapter::{
    supports_relay, unlock_with_stick, AssertionRequest, AuthenticatorError, CredentialStoreFile,
    HidrawRelayOpener, PinRelay, PinUvAuthParam, RelayOpener, StickLocator, StickOutcome,
    StickRefusal, StoreFileError,
};
use soos_protocol::codec::decode_payload;
use soos_protocol::key_relay::{
    decode_key_pin_hash, decode_key_pin_param, sec1_point, split_sec1_point, KeyPinChallenge,
    KeyPinToken, KEY_RELAY_PIN_PROTOCOL,
};
use soos_protocol::types::{
    ReasonClass, RequestId, Response, UnlockMethod, Verdict, CURRENT_VERSION,
};
use tokio::io::AsyncWriteExt;
use tokio::net::UnixStream;
use tokio::time::timeout;
use tracing::{info, warn};

use crate::account_binding::{lookup_account_name, AccountNameFn};
use crate::error::DaemonError;

/// Longest wait for the PIN (typed by a person at the PAM prompt) once the key's point is sent.
pub const KEY_PIN_ENTRY_TIMEOUT_MS: u64 = 60_000;
/// Bound of finding and opening the key (scan, `CTAPHID_INIT`, silent probe, key agreement).
pub const KEY_OPEN_TIMEOUT_MS: u64 = 3_000;
/// Lifetime of the unlock challenge (issued once the PIN hash arrives).
pub const KEY_UNLOCK_CHALLENGE_TTL_MS: u64 = 30_000;
/// Most key ceremonies in flight at once (one per account; each also holds a connection).
pub const MAX_KEY_CEREMONIES: usize = 16;

pub use soos_hwkey::KEY_MIN_PIN_RETRIES;

/// One opened key of the relay.
pub type RelayKey = Box<dyn PinRelay + Send>;

/// Finds the plugged key that holds one of the user's credentials.
pub trait KeyOpener: Send + Sync + 'static {
    /// The key that proved, with a silent assertion verified against `store`, that it holds an
    /// active credential of `user`.
    ///
    /// # Errors
    /// [`AuthenticatorError::NoCredentials`] when no plugged key holds one, or the error met.
    fn open_holding(
        &self,
        store: &CredentialStore,
        user: &UserName,
        deadline: Instant,
    ) -> Result<RelayKey, AuthenticatorError>;
}

/// The production opener: the FIDO hidraw devices under the sysfs class directory.
#[derive(Debug, Clone)]
pub struct SystemKeyOpener {
    class_dir: PathBuf,
}

impl SystemKeyOpener {
    /// An opener scanning `class_dir` (normally `/sys/class/hidraw`).
    #[must_use]
    pub fn new(class_dir: PathBuf) -> Self {
        Self { class_dir }
    }
}

impl KeyOpener for SystemKeyOpener {
    fn open_holding(
        &self,
        store: &CredentialStore,
        user: &UserName,
        deadline: Instant,
    ) -> Result<RelayKey, AuthenticatorError> {
        let key =
            HidrawRelayOpener::new(self.class_dir.clone()).open_holding(store, user, deadline)?;
        Ok(Box::new(key))
    }
}

/// What the face path answered, as the key modes read it; `None` for an answer that is not a
/// plain `Response` (never the case for `Auth`).
#[must_use]
pub fn face_outcome(encoded: &[u8]) -> Option<FaceOutcome> {
    let payload = encoded.get(4..)?;
    let response: Response = decode_payload(payload).ok()?;
    Some(match (response.verdict, response.reason_class) {
        (Verdict::Allow, _) => FaceOutcome::Matched,
        (Verdict::Unavailable, ReasonClass::CameraUnavailable) => FaceOutcome::CameraUnavailable,
        _ => FaceOutcome::NotMatched,
    })
}

/// Where the relay starts from.
#[derive(Debug, Clone, Copy)]
pub struct KeyRelayStart {
    /// The `request_id` of the `Auth` request.
    pub request_id: RequestId,
    /// The target UID (`uid_hint`, already checked against `SO_PEERCRED` and the session).
    pub uid: u32,
    /// The face outcome the key combines with.
    pub face: FaceOutcome,
}

/// The relay ended without a verdict: the connection failed (the client left, a write timed
/// out); nothing more is sent.
#[derive(Debug)]
pub struct RelayAborted;

/// The key unlock of the daemon.
pub struct KeyUnlock {
    policy: KeyPolicy,
    store: CredentialStoreFile,
    opener: Arc<dyn KeyOpener>,
    book: Mutex<ChallengeBook>,
    epoch: Instant,
    /// Accounts with a ceremony in flight: one at a time per account, never held across
    /// accounts, so a PIN prompt left open blocks nobody else (review MINOR-3).
    in_flight: Mutex<HashSet<u32>>,
    /// Serializes the key I/O phases (open, token, assertion), each bounded; never held while
    /// the PAM module is asked for anything.
    device: tokio::sync::Mutex<()>,
    pin_entry_timeout: Duration,
    /// Where the plain sticks are looked for (`plain_stick` only).
    sticks: StickLocator,
    /// The sticks (key ids) whose rotation runs in a blocking thread: a [`StickClaim`] is
    /// taken inside that thread once its stick is located and released only when the thread
    /// ends, so a request that timed out never lets a retry start a second rotation of the
    /// same stick while the old thread still writes (review MAJOR-1 of #817 PR 4), while a hung
    /// stick never refuses another stick or the FIDO2 path (#817 PR 5). The adapter's
    /// per-stick rotation lock covers the same window across processes. At most one entry per
    /// enrolled stick.
    stick_busy: Arc<Mutex<HashSet<KeyId>>>,
}

/// One stick claimed in [`KeyUnlock::stick_busy`]; released on drop (when the blocking thread
/// that holds it ends, whatever the request became).
struct StickClaim {
    set: Arc<Mutex<HashSet<KeyId>>>,
    key: KeyId,
}

impl StickClaim {
    /// Claims `key`; `None` when a rotation of it is still running (or the set is poisoned:
    /// refused, fail closed).
    fn take(set: &Arc<Mutex<HashSet<KeyId>>>, key: &KeyId) -> Option<Self> {
        let mut claimed = set.lock().ok()?;
        if !claimed.insert(*key) {
            return None;
        }
        Some(Self {
            set: Arc::clone(set),
            key: *key,
        })
    }
}

impl Drop for StickClaim {
    fn drop(&mut self) {
        let mut set = self
            .set
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        set.remove(&self.key);
    }
}

/// Removes its account from the in-flight set when the ceremony ends, whatever the path.
struct InFlight<'a> {
    set: &'a Mutex<HashSet<u32>>,
    uid: u32,
}

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        let mut set = self
            .set
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        set.remove(&self.uid);
    }
}

/// Why the key search ended without a key to relay to.
enum OpenError {
    Key(AuthenticatorError),
    /// Fewer than [`KEY_MIN_PIN_RETRIES`] left: never relayed (review MAJOR-2).
    LowRetries,
}

impl From<AuthenticatorError> for OpenError {
    fn from(error: AuthenticatorError) -> Self {
        Self::Key(error)
    }
}

impl std::fmt::Debug for KeyUnlock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyUnlock")
            .field("mode", &self.policy.mode())
            .finish_non_exhaustive()
    }
}

/// The verdict of a refusal reason.
fn refusal(reason: RefuseReason) -> (Verdict, ReasonClass) {
    match reason {
        RefuseReason::CameraUnavailable => (Verdict::Unavailable, ReasonClass::CameraUnavailable),
        RefuseReason::FaceNotMatched => (Verdict::Deny, ReasonClass::ScoreBelowThreshold),
        RefuseReason::KeyMissing | RefuseReason::PlainStickAlone => {
            (Verdict::Deny, ReasonClass::PolicyRefused)
        }
    }
}

/// The verdict of a key error.
fn key_error(error: AuthenticatorError) -> (Verdict, ReasonClass) {
    match error {
        AuthenticatorError::Timeout | AuthenticatorError::UserActionTimeout => {
            (Verdict::Unavailable, ReasonClass::Timeout)
        }
        AuthenticatorError::PinInvalid
        | AuthenticatorError::PinBlocked
        | AuthenticatorError::PinAuthInvalid
        | AuthenticatorError::NoCredentials
        | AuthenticatorError::Unproven => (Verdict::Deny, ReasonClass::PolicyRefused),
        _ => (Verdict::Unavailable, ReasonClass::InternalError),
    }
}

fn log_key_error(error: AuthenticatorError) {
    match error {
        AuthenticatorError::PinInvalid => {
            warn!("Security key unlock refused: wrong PIN (fallback to the next PAM module)");
        }
        AuthenticatorError::PinBlocked => {
            warn!("Security key unlock refused: the key's PIN is blocked (fallback to the next PAM module)");
        }
        other => {
            warn!(error = %other, "Security key unlock failed (fallback to the next PAM module)")
        }
    }
}

impl KeyUnlock {
    /// A key unlock under `policy` (its mode is not `off`), reading `store` and opening keys
    /// through `opener`.
    #[must_use]
    pub fn new(policy: KeyPolicy, store: CredentialStoreFile, opener: Arc<dyn KeyOpener>) -> Self {
        Self {
            policy,
            store,
            opener,
            book: Mutex::new(ChallengeBook::new()),
            epoch: Instant::now(),
            in_flight: Mutex::new(HashSet::new()),
            device: tokio::sync::Mutex::new(()),
            pin_entry_timeout: Duration::from_millis(KEY_PIN_ENTRY_TIMEOUT_MS),
            sticks: StickLocator::system(),
            stick_busy: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    /// Overrides where the plain sticks are looked for (tests).
    #[must_use]
    pub fn with_stick_locator(mut self, locator: StickLocator) -> Self {
        self.sticks = locator;
        self
    }

    /// Overrides the PIN entry bound (tests).
    #[must_use]
    pub fn with_pin_entry_timeout(mut self, bound: Duration) -> Self {
        self.pin_entry_timeout = bound;
        self
    }

    /// The mode.
    #[must_use]
    pub fn mode(&self) -> KeyMode {
        self.policy.mode()
    }

    /// Whether the face pipeline is skipped (`key_only`).
    #[must_use]
    pub fn skips_face(&self) -> bool {
        self.mode() == KeyMode::KeyOnly
    }

    /// Whether the key step runs after the face answered `face` (`None`: the face did not run,
    /// `key_only`). Any other answer is forwarded unchanged.
    #[must_use]
    pub fn wants_key(&self, face: Option<FaceOutcome>) -> Option<FaceOutcome> {
        match (self.mode(), face) {
            // The face outcome is ignored by `decide` in `key_only`.
            (KeyMode::KeyOnly, None) => Some(FaceOutcome::NotMatched),
            (KeyMode::KeyAndFace, Some(FaceOutcome::Matched)) => Some(FaceOutcome::Matched),
            (KeyMode::Fallback, Some(FaceOutcome::CameraUnavailable)) => {
                Some(FaceOutcome::CameraUnavailable)
            }
            _ => None,
        }
    }

    /// Marks `uid` in flight; `None` when it already is, or too many ceremonies run.
    fn enter(&self, uid: u32) -> Option<InFlight<'_>> {
        let mut set = self
            .in_flight
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if set.len() >= MAX_KEY_CEREMONIES || !set.insert(uid) {
            return None;
        }
        Some(InFlight {
            set: &self.in_flight,
            uid,
        })
    }

    /// The key I/O lock, waited for at most `bound`.
    async fn device_lock(&self, bound: Duration) -> Option<tokio::sync::MutexGuard<'_, ()>> {
        timeout(bound, self.device.lock()).await.ok()
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.epoch.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn without_key(&self, user: Option<&UserName>, face: FaceOutcome) -> (Verdict, ReasonClass) {
        let verdict = match user {
            Some(user) => decide(&self.policy, user, KeyFactor::absent(), face),
            None => match self.mode() {
                KeyMode::Fallback | KeyMode::Off => soos_hwkey::face_only_verdict(face),
                KeyMode::KeyOnly | KeyMode::KeyAndFace => {
                    KeyVerdict::Refuse(RefuseReason::KeyMissing)
                }
            },
        };
        match verdict {
            // Without a key proof no mode allows anything but a matched face, which never
            // reaches the relay alone; refuse whatever happens.
            KeyVerdict::Allow => (Verdict::Deny, ReasonClass::PolicyRefused),
            KeyVerdict::Refuse(reason) => refusal(reason),
        }
    }

    /// Runs the relay on `stream` for `start` and returns the final verdict. `step_timeout`
    /// bounds every step but the PIN entry (each write, the `pinUvAuthParam` read, the touch).
    /// `opened_by` receives the factor that decided, on `Allow` only (GitHub #921).
    ///
    /// # Errors
    /// [`RelayAborted`] when the connection failed; nothing more is sent.
    pub async fn run(
        &self,
        stream: &mut UnixStream,
        start: KeyRelayStart,
        account_name: AccountNameFn,
        step_timeout: Duration,
        opened_by: &mut Option<UnlockMethod>,
    ) -> Result<(Verdict, ReasonClass), RelayAborted> {
        let Some(_in_flight) = self.enter(start.uid) else {
            warn!("Security key unlock already in progress for this account; refusing (fallback to the next PAM module)");
            return Ok((Verdict::Unavailable, ReasonClass::RateLimited));
        };
        let user = lookup_account_name(start.uid, account_name)
            .await
            .and_then(|name| UserName::parse(&name).ok());
        let Some(user) = user else {
            return Ok(self.without_key(None, start.face));
        };

        // 0. A plain stick (with the face only): a mounted stick of the account decides.
        if self.policy.plain_stick() && start.face == FaceOutcome::Matched {
            if let Some(verdict) = self.stick_step(&user, start.face, step_timeout).await {
                *opened_by = (verdict.0 == Verdict::Allow).then_some(UnlockMethod::UsbStick);
                return Ok(verdict);
            }
        }

        // 1. The plugged key that proved one of the user's credentials, then its PIN retries
        // (never relayed below the floor) and its point.
        let Some(device) = self.device_lock(step_timeout).await else {
            return Ok((Verdict::Unavailable, ReasonClass::RateLimited));
        };
        let store = self.store.clone();
        let opener = Arc::clone(&self.opener);
        let open_user = user.clone();
        let opened = tokio::task::spawn_blocking(move || -> Result<_, OpenError> {
            let deadline = Instant::now()
                .checked_add(Duration::from_millis(KEY_OPEN_TIMEOUT_MS))
                .ok_or(AuthenticatorError::Protocol)?;
            let loaded = store.load().map_err(|_| AuthenticatorError::Protocol)?;
            if loaded.allow_list(&open_user).is_empty() {
                return Err(OpenError::Key(AuthenticatorError::NoCredentials));
            }
            let mut key = opener.open_holding(&loaded, &open_user, deadline)?;
            let info = key.relay_info(deadline)?;
            if !supports_relay(&info) {
                return Err(OpenError::Key(AuthenticatorError::NoPinRelay));
            }
            if key.read_pin_retries(deadline)? < KEY_MIN_PIN_RETRIES {
                return Err(OpenError::LowRetries);
            }
            let point = key.key_agreement(deadline)?;
            Ok((key, info, point))
        })
        .await;
        drop(device);
        let (key, info, point) = match opened {
            Ok(Ok(opened)) => opened,
            Ok(Err(OpenError::Key(AuthenticatorError::NoCredentials))) => {
                info!("No plugged security key is enrolled for this account");
                return Ok(self.without_key(Some(&user), start.face));
            }
            Ok(Err(OpenError::LowRetries)) => {
                warn!(
                    min_retries = KEY_MIN_PIN_RETRIES,
                    "Security key has too few PIN retries left; not relaying a PIN (fallback to \
                     the next PAM module; reset the PIN with the key's own tool)"
                );
                return Ok((Verdict::Deny, ReasonClass::PolicyRefused));
            }
            Ok(Err(OpenError::Key(error))) => {
                log_key_error(error);
                return Ok(key_error(error));
            }
            Err(_) => return Ok((Verdict::Unavailable, ReasonClass::InternalError)),
        };
        let Some((x, y)) = split_sec1_point(&point) else {
            return Ok((Verdict::Unavailable, ReasonClass::InternalError));
        };

        // 2. The key's point to the PAM module; its PIN hash back.
        let challenge = KeyPinChallenge {
            version: CURRENT_VERSION,
            request_id: start.request_id,
            pin_protocol: KEY_RELAY_PIN_PROTOCOL,
            key_agreement_x: x,
            key_agreement_y: y,
        };
        send(stream, challenge.encode(), step_timeout).await?;
        let frame = read_frame(stream, self.pin_entry_timeout).await?;
        let Ok(hash) = decode_key_pin_hash(&frame) else {
            warn!("Malformed or out-of-sequence PIN relay message; refusing");
            return Ok((Verdict::ProtocolError, ReasonClass::MalformedRequest));
        };
        if !hash.continues(&start.request_id) {
            warn!("PIN relay message for another request; refusing");
            return Ok((Verdict::ProtocolError, ReasonClass::MalformedRequest));
        }

        // 3. The PIN hash to the key; the encrypted token back. The unlock challenge is issued.
        let Ok(nonce) = soos_hwkey_adapter::random::nonce() else {
            return Ok((Verdict::Unavailable, ReasonClass::InternalError));
        };
        let issued = match self.book.lock() {
            Ok(mut book) => book.issue(
                nonce,
                &user,
                Purpose::Unlock,
                self.now_ms(),
                KEY_UNLOCK_CHALLENGE_TTL_MS,
            ),
            Err(_) => return Ok((Verdict::Unavailable, ReasonClass::InternalError)),
        };
        let Ok(issued) = issued else {
            return Ok((Verdict::Unavailable, ReasonClass::InternalError));
        };
        let platform = sec1_point(&hash.platform_x, &hash.platform_y);
        let pin_hash_enc = hash.pin_hash_enc;
        drop(hash);
        let Some(device) = self.device_lock(step_timeout).await else {
            self.forget(&issued.nonce);
            return Ok((Verdict::Unavailable, ReasonClass::RateLimited));
        };
        let relayed = tokio::task::spawn_blocking(move || {
            let mut key = key;
            let deadline = Instant::now()
                .checked_add(step_timeout)
                .ok_or(AuthenticatorError::Protocol)?;
            // Read again under this lock, right before the PIN hash reaches the key: the first
            // read was up to a PIN entry (60 s) earlier, and another use of the key meanwhile
            // may have taken it below the floor (review MINOR-1 of #817 PR 3).
            if key.read_pin_retries(deadline)? < KEY_MIN_PIN_RETRIES {
                return Err(OpenError::LowRetries);
            }
            let token = key.relay_pin_token(&info, &platform, &pin_hash_enc, deadline)?;
            Ok::<_, OpenError>((key, token))
        })
        .await;
        drop(device);
        let (key, token) = match relayed {
            Ok(Ok(relayed)) => relayed,
            Ok(Err(OpenError::LowRetries)) => {
                self.forget(&issued.nonce);
                warn!(
                    min_retries = KEY_MIN_PIN_RETRIES,
                    "Security key dropped below the PIN retry floor during the PIN entry; not \
                     relaying the PIN (fallback to the next PAM module)"
                );
                return Ok((Verdict::Deny, ReasonClass::PolicyRefused));
            }
            Ok(Err(OpenError::Key(error))) => {
                self.forget(&issued.nonce);
                log_key_error(error);
                return Ok(key_error(error));
            }
            Err(_) => {
                self.forget(&issued.nonce);
                return Ok((Verdict::Unavailable, ReasonClass::InternalError));
            }
        };
        let (token_iv, token_ciphertext) = token.split_at(16);
        let (Ok(token_iv), Ok(token_ciphertext)) =
            (token_iv.try_into(), token_ciphertext.try_into())
        else {
            self.forget(&issued.nonce);
            return Ok((Verdict::Unavailable, ReasonClass::InternalError));
        };
        let message = KeyPinToken {
            version: CURRENT_VERSION,
            request_id: start.request_id,
            client_data_hash: issued.client_data_hash,
            token_iv,
            token_ciphertext,
        };

        // 4. The token and the clientDataHash to the PAM module; its pinUvAuthParam back.
        let sent = send(stream, message.encode(), step_timeout).await;
        let frame = match sent {
            Ok(()) => read_frame(stream, step_timeout).await,
            Err(aborted) => Err(aborted),
        };
        let frame = match frame {
            Ok(frame) => frame,
            Err(aborted) => {
                self.forget(&issued.nonce);
                return Err(aborted);
            }
        };
        let param = match decode_key_pin_param(&frame) {
            Ok(param) if param.continues(&start.request_id) => param,
            _ => {
                self.forget(&issued.nonce);
                warn!("Malformed or out-of-sequence PIN relay message; refusing");
                return Ok((Verdict::ProtocolError, ReasonClass::MalformedRequest));
            }
        };
        let Some(param) = PinUvAuthParam::new(KEY_RELAY_PIN_PROTOCOL, &param.pin_uv_auth_param)
        else {
            self.forget(&issued.nonce);
            return Ok((Verdict::Unavailable, ReasonClass::InternalError));
        };

        // 5. The assertion (the key checks the token and waits for the touch), verified and
        // committed before the decision.
        let Some(device) = self.device_lock(step_timeout).await else {
            self.forget(&issued.nonce);
            return Ok((Verdict::Unavailable, ReasonClass::RateLimited));
        };
        let store = self.store.clone();
        let assertion_user = user.clone();
        let client_data_hash = issued.client_data_hash;
        let answered = tokio::task::spawn_blocking(move || {
            let mut key = key;
            let deadline = Instant::now()
                .checked_add(step_timeout)
                .ok_or(AuthenticatorError::Protocol)?;
            let loaded = store.load().map_err(|_| AuthenticatorError::Protocol)?;
            let allow = loaded.allow_list(&assertion_user);
            key.get_assertion(
                &AssertionRequest {
                    rp_id: soos_hwkey::RP_ID,
                    client_data_hash,
                    allow_list: &allow,
                    user_presence: true,
                    pin_uv_auth: Some(&param),
                },
                deadline,
            )
        })
        .await;
        drop(device);
        // One challenge, one answer: consumed whatever the key said.
        let challenge = match self.book.lock() {
            Ok(mut book) => book.consume(&issued.nonce, self.now_ms()),
            Err(_) => return Ok((Verdict::Unavailable, ReasonClass::InternalError)),
        };
        let raw = match answered {
            Ok(Ok(raw)) => raw,
            Ok(Err(error)) => {
                log_key_error(error);
                return Ok(key_error(error));
            }
            Err(_) => return Ok((Verdict::Unavailable, ReasonClass::InternalError)),
        };
        let Ok(challenge) = challenge else {
            warn!(
                "Security key unlock challenge expired; refusing (fallback to the next PAM module)"
            );
            return Ok((Verdict::Unavailable, ReasonClass::Timeout));
        };
        let store = self.store.clone();
        let committed = tokio::task::spawn_blocking(move || {
            let loaded = store.load().map_err(|_| ())?;
            let proof = verify_unlock(&loaded, &challenge, &raw.response()).map_err(|_| ())?;
            store.update(|s| s.commit_unlock(&proof)).map_err(|_| ())
        })
        .await;
        let Ok(Ok(committed)) = committed else {
            warn!("Security key answer did not verify; refusing (fallback to the next PAM module)");
            return Ok((Verdict::Deny, ReasonClass::PolicyRefused));
        };
        match decide(&self.policy, &user, committed.factor(), start.face) {
            KeyVerdict::Allow => {
                info!(mode = self.mode().as_str(), "Security key unlock verified");
                *opened_by = Some(UnlockMethod::SecurityKey);
                Ok((Verdict::Allow, ReasonClass::FaceMatch))
            }
            KeyVerdict::Refuse(reason) => Ok(refusal(reason)),
        }
    }

    /// The plain-stick step: `None` when no stick of `user` is mounted (the FIDO2 relay runs),
    /// otherwise the final verdict. The blocking I/O is bounded by `bound`; past it the request
    /// is refused, but the thread keeps running until its rotation ends. The thread locates
    /// the stick first, then claims it in `stick_busy` (and takes the adapter's rotation lock
    /// of that stick) until it ends: a retry on the same stick meanwhile is refused
    /// (`Unavailable` / `RateLimited`) without touching it, so two rotations never interleave
    /// (review MAJOR-1 of #817 PR 4), while an account whose stick is not mounted, another
    /// stick, and the FIDO2 path never wait for a hung one (#817 PR 5).
    async fn stick_step(
        &self,
        user: &UserName,
        face: FaceOutcome,
        bound: Duration,
    ) -> Option<(Verdict, ReasonClass)> {
        let Ok(next) = soos_hwkey_adapter::random::pad_secret() else {
            return Some((Verdict::Unavailable, ReasonClass::InternalError));
        };
        let busy = Arc::clone(&self.stick_busy);
        let store = self.store.clone();
        let locator = self.sticks.clone();
        let stick_user = user.clone();
        let task = tokio::task::spawn_blocking(move || {
            // The claim lives inside `unlock_with_stick` until this thread is done.
            unlock_with_stick(&store, &locator, &stick_user, next, |key| {
                StickClaim::take(&busy, key)
            })
        });
        let outcome = match timeout(bound, task).await {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(_)) => return Some((Verdict::Unavailable, ReasonClass::InternalError)),
            Err(_) => {
                warn!("Plain stick did not answer in time; refusing (fallback to the next PAM module)");
                return Some((Verdict::Unavailable, ReasonClass::Timeout));
            }
        };
        match outcome {
            StickOutcome::NotPlugged => None,
            StickOutcome::Unlocked(committed) => {
                Some(match decide(&self.policy, user, committed.factor(), face) {
                    KeyVerdict::Allow => {
                        info!(
                            mode = self.mode().as_str(),
                            "Plain stick verified together with the face"
                        );
                        (Verdict::Allow, ReasonClass::FaceMatch)
                    }
                    KeyVerdict::Refuse(reason) => refusal(reason),
                })
            }
            StickOutcome::Refused(StickRefusal::Pad(PadError::CloneDetected)) => {
                tracing::error!(
                    "Plain stick copy detected: the stick is now marked compromised and refused \
                     until it is enrolled again (soos-admin key list); fallback to the next PAM \
                     module"
                );
                Some((Verdict::Deny, ReasonClass::PolicyRefused))
            }
            StickOutcome::Refused(StickRefusal::Pad(error)) => {
                warn!(error = %error, "Plain stick refused (fallback to the next PAM module)");
                Some((Verdict::Deny, ReasonClass::PolicyRefused))
            }
            StickOutcome::Refused(StickRefusal::Io(error)) => {
                warn!(error = %error, "Plain stick could not be used (fallback to the next PAM module)");
                Some((Verdict::Unavailable, ReasonClass::InternalError))
            }
            StickOutcome::Refused(StickRefusal::Busy) => {
                warn!(
                    "An earlier rotation of this plain stick is still running; refusing \
                     (fallback to the next PAM module)"
                );
                Some((Verdict::Unavailable, ReasonClass::RateLimited))
            }
            StickOutcome::Refused(StickRefusal::Store(StoreFileError::Busy)) => {
                warn!("Another plain stick rotation holds the lock; refusing (fallback to the next PAM module)");
                Some((Verdict::Unavailable, ReasonClass::RateLimited))
            }
            StickOutcome::Refused(StickRefusal::Store(error)) => {
                warn!(error = %error, "Security key store refused (fallback to the next PAM module)");
                Some((Verdict::Unavailable, ReasonClass::InternalError))
            }
        }
    }

    /// Drops an issued challenge that will never be answered.
    fn forget(&self, nonce: &soos_hwkey::Nonce) {
        if let Ok(mut book) = self.book.lock() {
            let _ = book.consume(nonce, self.now_ms());
        }
    }
}

/// Writes one encoded relay message under `bound`.
async fn send(
    stream: &mut UnixStream,
    encoded: Result<Vec<u8>, soos_protocol::codec::CodecError>,
    bound: Duration,
) -> Result<(), RelayAborted> {
    let encoded = zeroize::Zeroizing::new(encoded.map_err(|_| RelayAborted)?);
    match timeout(bound, async {
        stream.write_all(&encoded).await?;
        stream.flush().await
    })
    .await
    {
        Ok(Ok(())) => Ok(()),
        Ok(Err(_)) | Err(_) => {
            warn!("Security key relay message could not be delivered; closing");
            Err(RelayAborted)
        }
    }
}

/// Reads one client frame under `bound`.
async fn read_frame(
    stream: &mut UnixStream,
    bound: Duration,
) -> Result<zeroize::Zeroizing<Vec<u8>>, RelayAborted> {
    match timeout(bound, crate::dispatcher::read_client_frame(stream)).await {
        Ok(Ok(frame)) => Ok(zeroize::Zeroizing::new(frame)),
        Ok(Err(DaemonError::Io(_))) => Err(RelayAborted),
        Ok(Err(_)) => Err(RelayAborted),
        Err(_) => {
            warn!("Security key relay: the PAM module did not answer in time; closing");
            Err(RelayAborted)
        }
    }
}
