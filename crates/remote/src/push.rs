//! Web Push runtime of `soos-remote` (ADR 2026-10-06 "Web Push Notifications for
//! Failed-Password Alerts Through a Separate Sender Unit", architect spec
//! `AI/architect_spec_remote_web_push.md` §5): the production Unix-socket client of
//! `soos-push-sender`, the push runtime shared with the server, the dispatcher task, the
//! store-lock retry loop and the route helpers. The `0600` subscription store, the pure
//! coalescing scheduler, the notification payloads, the transport seam and the view types live
//! in `soos-push-core` (GitHub #671) and are re-exported here at their former path.
//!
//! Back-online notices (ADR 2026-10-13 "Offline History and Back-Online Push Notifications in
//! `soos-remote`") share the scheduler's spacing and hourly budget with the alert summaries and
//! are built from an [`OfflineNotice`] (enums and times) only.
//!
//! Privacy (O-2): a notification is built only from enums and counts through a fixed
//! vocabulary; no journal text, no account name and never a typed password reaches it.
//! Nothing here logs through a `tracing` macro: the five push audit lines are fixed-text
//! events of [`crate::audit`]. No endpoint (a capability URL), key, JWT or ciphertext is
//! ever logged, echoed or returned.
//!
//! Lock order: the only nesting is *alerts runtime mutex → scheduler mutex* (the live sink).
//! The dispatcher takes the scheduler mutex alone and briefly; no mutex is held across an
//! `.await`, a store `flock` or a transport call.

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use soos_push_protocol::{
    decode_reply, encode_request, frame_len, DeliveryReply, DeliveryRequest, EndpointError,
    Outcome, PushEndpoint, MAX_PUSH_REPLY_BYTES, PUSH_FRAME_IO_TIMEOUT_MS,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::sync::Notify;
use tokio::time::{sleep, sleep_until, timeout, Instant};
use zeroize::Zeroizing;

use crate::alerts::{Attempt, LiveAttemptSink};
use crate::audit;
use crate::auth::RandomSource;
use crate::credentials::STORE_LOCK_RETRY_MS;
use crate::journal::BoxFuture;
use crate::offline::{OfflineNotice, OfflineNoticeSink};
use crate::server::UnixClock;
use crate::tap_notice::{tap_activity_payload_stamped, TapUnlockNotice};
use crate::webpush::{encrypt, parse_subscription_keys, JwtCache, VapidKey, WebPushError};
use crate::{ACTIVITY_PUSH_MIN_INTERVAL_MS, PUSH_ACTIVITY_TOPIC};
use crate::{
    MAX_PUSH_RECEIPT_BODY_BYTES, PUSH_MAX_RECEIPTS_PER_WINDOW,
    PUSH_MAX_RECEIPT_ATTEMPTS_PER_WINDOW, PUSH_RECEIPT_WINDOW_MS,
};
use crate::{
    MAX_PUSH_SUBSCRIBE_BODY_BYTES, MAX_PUSH_SUBSCRIPTIONS, PUSH_CARRY_FLUSH_MS,
    PUSH_CONNECT_UNIX_TIMEOUT_MS, PUSH_EXCHANGE_TIMEOUT_MS, PUSH_RETRY_DELAYS_MS,
    PUSH_ROUTE_MIN_INTERVAL_MS, PUSH_TEST_MIN_INTERVAL_MS, PUSH_TEST_TOPIC, PUSH_TOPIC, PUSH_TTL_S,
    PUSH_URGENCY, STORE_LOCK_TIMEOUT_MS,
};
use crate::{OFFLINE_RETRY_DELAYS_MS, PUSH_OFFLINE_TOPIC};

// The subscription store, the scheduler, the payloads and notices, the transport seam and the
// view types: defined once in `soos-push-core` (GitHub #671), re-exported at their former path.
pub use soos_push_core::push::{
    activity_payload, activity_payload_stamped, activity_payload_with, alert_payload,
    alert_payload_stamped, back_online_payload, back_online_payload_stamped, next_sequence,
    push_socket_candidates, receipt_matches, receipt_tag, subscription_line, test_payload,
    test_payload_stamped, utc_minute_label, ActivityNotice, AlarmNotice, DueMessage, LastDelivery,
    PushDeviceView, PushReceiptView, PushScheduler, PushService, PushSettings, PushSocketCandidate,
    PushStamp, PushState, PushStore, PushStoreError, PushStoreFile, PushSubscription, PushSummary,
    PushTransport, PushUnavailableReason, PushView, ReceiptKey, RenewResult, SenderState,
    SubscribeBody, SubscribeKeys, TransportError, UnsubscribeBody, UpsertResult,
};

/// Runs `op` until it is not [`PushStoreError::Locked`], sleeping `STORE_LOCK_RETRY_MS`
/// between attempts for at most `STORE_LOCK_TIMEOUT_MS` (never a blocking `flock`).
///
/// Each attempt (open, read, `fsync`, `rename` of one local file of at most
/// `MAX_PUSH_STORE_BYTES`) runs on the blocking pool through `spawn_blocking`, so a slow
/// disk never stalls the other connections of the current-thread runtime (candid review
/// 2026-10-06). A failed join (the attempt panicked or was cancelled) is
/// [`PushStoreError::Io`], fail-closed.
async fn with_store_lock<T: Send + 'static>(
    op: impl Fn() -> Result<T, PushStoreError> + Send + Sync + 'static,
) -> Result<T, PushStoreError> {
    let op = Arc::new(op);
    let started = Instant::now();
    loop {
        let attempt = Arc::clone(&op);
        let result = tokio::task::spawn_blocking(move || attempt())
            .await
            .unwrap_or(Err(PushStoreError::Io));
        match result {
            Err(PushStoreError::Locked)
                if started.elapsed() < Duration::from_millis(STORE_LOCK_TIMEOUT_MS) =>
            {
                sleep(Duration::from_millis(STORE_LOCK_RETRY_MS)).await;
            }
            other => return other,
        }
    }
}

/// Production transport: one connection to the `soos-push-sender` socket per request.
pub struct UnixPushTransport {
    candidates: Vec<PushSocketCandidate>,
    owner_uid: u32,
}

impl std::fmt::Debug for UnixPushTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("UnixPushTransport")
    }
}

fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

impl UnixPushTransport {
    /// The sender socket at `socket_path`, which must be a socket owned by `owner_uid` whose
    /// listener runs as `owner_uid` (one candidate).
    #[must_use]
    pub fn new(socket_path: PathBuf, owner_uid: u32) -> Self {
        Self::with_candidates(
            vec![PushSocketCandidate {
                path: socket_path,
                peer_uid: owner_uid,
            }],
            owner_uid,
        )
    }

    /// The sender sockets of [`push_socket_candidates`]: per exchange the first one that
    /// exists is used, and only it. Every candidate must be a socket owned by `owner_uid`
    /// whose listener has the candidate's `peer_uid`.
    #[must_use]
    pub fn with_candidates(candidates: Vec<PushSocketCandidate>, owner_uid: u32) -> Self {
        Self {
            candidates,
            owner_uid,
        }
    }

    /// The first candidate whose path exists (a refused one is never skipped: no downgrade).
    fn select(&self) -> Result<(&PushSocketCandidate, fs::Metadata), TransportError> {
        for candidate in &self.candidates {
            match fs::symlink_metadata(&candidate.path) {
                Ok(meta) => return Ok((candidate, meta)),
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(_) => return Err(TransportError::Unavailable),
            }
        }
        Err(TransportError::Unavailable)
    }

    async fn exchange(&self, request: DeliveryRequest) -> Result<DeliveryReply, TransportError> {
        let (candidate, meta) = self.select()?;
        if !meta.file_type().is_socket() || meta.uid() != self.owner_uid {
            return Err(TransportError::Unavailable);
        }
        let frame = encode_request(&request).map_err(|_| TransportError::Protocol)?;
        drop(request);
        let mut stream = timeout(
            ms(PUSH_CONNECT_UNIX_TIMEOUT_MS),
            UnixStream::connect(&candidate.path),
        )
        .await
        .map_err(|_| TransportError::Unavailable)?
        .map_err(|_| TransportError::Unavailable)?;
        let peer = stream
            .peer_cred()
            .map_err(|_| TransportError::Unavailable)?;
        if peer.uid() != candidate.peer_uid {
            return Err(TransportError::Unavailable);
        }
        timeout(ms(PUSH_FRAME_IO_TIMEOUT_MS), stream.write_all(&frame))
            .await
            .map_err(|_| TransportError::Timeout)?
            .map_err(|_| TransportError::Unavailable)?;
        drop(frame);
        let mut prefix = [0u8; 4];
        stream
            .read_exact(&mut prefix)
            .await
            .map_err(|_| TransportError::Protocol)?;
        let len = frame_len(prefix, MAX_PUSH_REPLY_BYTES).map_err(|_| TransportError::Protocol)?;
        let mut payload = vec![0u8; len];
        timeout(
            ms(PUSH_FRAME_IO_TIMEOUT_MS),
            stream.read_exact(&mut payload),
        )
        .await
        .map_err(|_| TransportError::Timeout)?
        .map_err(|_| TransportError::Protocol)?;
        decode_reply(&payload).map_err(|_| TransportError::Protocol)
    }
}

impl PushTransport for UnixPushTransport {
    fn deliver(
        &self,
        request: DeliveryRequest,
    ) -> BoxFuture<'_, Result<DeliveryReply, TransportError>> {
        Box::pin(async move {
            timeout(ms(PUSH_EXCHANGE_TIMEOUT_MS), self.exchange(request))
                .await
                .unwrap_or(Err(TransportError::Timeout))
        })
    }
}

// ---------------------------------------------------------------------------------------
// Runtime and view (spec §5.7)
// ---------------------------------------------------------------------------------------

/// Mutable status shown by the view.
struct PushStatus {
    state: PushState,
    reason: Option<PushUnavailableReason>,
    last_delivery: Option<LastDelivery>,
    sender: SenderState,
    delivery_failing: bool,
    /// Accepted and confirmed messages per device since start (GitHub #568), at most
    /// `MAX_PUSH_SUBSCRIPTIONS` entries.
    tracks: Vec<DeliveryTrack>,
}

/// What the push service accepted for one device and what the phone confirmed (GitHub #568).
struct DeliveryTrack {
    endpoint: PushEndpoint,
    /// Sequence number of the newest message the push service accepted (0: none yet).
    accepted_seq: u64,
    /// Sequence number of the newest message the phone confirmed (0: none yet).
    receipted_seq: u64,
    /// When that receipt reached the PC (Unix ms).
    receipted_unix_ms: Option<u64>,
    /// Start of this device's receipt window and the valid receipts counted in it (GitHub
    /// #568): invalid bodies never spend a device's budget.
    receipt_window: Option<(Instant, u32)>,
}

impl PushStatus {
    /// The track of `endpoint`, created when absent. At the bound a track of a device no
    /// longer in `stored` gives way first, the oldest track only when every track is stored.
    fn track(
        &mut self,
        endpoint: &PushEndpoint,
        stored: &[PushEndpoint],
    ) -> Option<&mut DeliveryTrack> {
        if !self.tracks.iter().any(|t| t.endpoint == *endpoint) {
            if self.tracks.len() >= MAX_PUSH_SUBSCRIPTIONS {
                let gone = self
                    .tracks
                    .iter()
                    .position(|t| !stored.contains(&t.endpoint))
                    .unwrap_or(0);
                if gone < self.tracks.len() {
                    self.tracks.remove(gone);
                }
            }
            self.tracks.push(DeliveryTrack {
                endpoint: endpoint.clone(),
                accepted_seq: 0,
                receipted_seq: 0,
                receipted_unix_ms: None,
                receipt_window: None,
            });
        }
        self.tracks.iter_mut().find(|t| t.endpoint == *endpoint)
    }

    /// The receipt view over the devices still stored (GitHub #568).
    fn receipt_view(&self, stored: &[PushEndpoint]) -> Option<PushReceiptView> {
        let live = self.tracks.iter().filter(|t| stored.contains(&t.endpoint));
        let mut newest: Option<u64> = None;
        let mut current = true;
        for track in live {
            if let Some(at) = track.receipted_unix_ms {
                newest = Some(newest.map_or(at, |n| n.max(at)));
            }
            if track.accepted_seq > track.receipted_seq {
                current = false;
            }
        }
        newest.map(|unix_ms| PushReceiptView { unix_ms, current })
    }
}

/// The JSON body of `POST /api/push/receipt` (GitHub #568): the message's sequence number and
/// receipt tag. No `Debug`: the tag is a capability.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ReceiptBody {
    s: u64,
    r: soos_push_core::push::SecretText,
}

/// A route answer: status and fixed result code.
pub(crate) type RouteAnswer = (u16, &'static str);

/// The push state shared by the routes, the live sink and the dispatcher.
pub(crate) struct PushRuntime {
    settings: PushSettings,
    store: PushStore,
    transport: Arc<dyn PushTransport>,
    random: RandomSource,
    clock: UnixClock,
    base: Instant,
    /// Set once by [`PushRuntime::start`] when the store is usable.
    active: AtomicBool,
    status: Mutex<PushStatus>,
    scheduler: Mutex<PushScheduler>,
    wake: Notify,
    test_queued: AtomicBool,
    /// The pending activity notice (merged until it is sent; GitHub #478).
    /// The pending activity notice and intruder alarm counts (GitHub #743), sent together.
    /// The tap unlock part (GitHub #684) travels with them.
    activity: Mutex<Option<PendingActivity>>,
    /// Shared gate of subscribe and unsubscribe.
    pub(crate) route_gate: tokio::sync::Mutex<Option<Instant>>,
    /// Gate of the test notification.
    pub(crate) test_gate: tokio::sync::Mutex<Option<Instant>>,
    /// Rate limit of the delivery receipts (GitHub #568): window start and count.
    pub(crate) receipt_gate: tokio::sync::Mutex<(Option<Instant>, u32)>,
}

/// The parts of one pending activity notice: the counts of GitHub #478, the intruder alarm
/// counts (GitHub #743) and the proximity tap unlocks (GitHub #684).
type PendingActivity = (ActivityNotice, AlarmNotice, TapUnlockNotice);

/// What one dispatch sends.
#[derive(Clone, Copy)]
enum Message {
    Alert(PushSummary),
    BackOnline(OfflineNotice),
    Activity(ActivityNotice, AlarmNotice, TapUnlockNotice),
    Test,
}

/// A scheduled retry of one alert summary for one subscription.
struct Retry {
    endpoint: PushEndpoint,
    summary: PushSummary,
    /// Index into `PUSH_RETRY_DELAYS_MS` of the next retry after this one fails.
    next: usize,
    due_ms: u64,
}

/// A scheduled retry of one back-online notice for one subscription (ADR 2026-10-13).
struct NoticeRetry {
    endpoint: PushEndpoint,
    notice: OfflineNotice,
    /// Index into `OFFLINE_RETRY_DELAYS_MS` of the next retry after this one fails.
    next: usize,
    due_ms: u64,
}

/// Dispatcher-local state (never shared, never behind a mutex).
#[derive(Default)]
struct DispatchState {
    retries: Vec<Retry>,
    notice_retries: Vec<NoticeRetry>,
    carry: Vec<(PushEndpoint, PushSummary)>,
    known: Vec<PushEndpoint>,
    jwt: JwtCache,
    public_key: Option<String>,
    /// When the last activity notice went out (dispatcher clock, ms).
    last_activity_ms: Option<u64>,
    /// When the carried summaries are re-sent (GitHub #603); armed while a carry exists.
    carry_flush_ms: Option<u64>,
}

impl DispatchState {
    fn fold_carry(&mut self, endpoint: &PushEndpoint, summary: PushSummary) {
        if let Some((_, existing)) = self.carry.iter_mut().find(|(e, _)| e == endpoint) {
            *existing = PushSummary::merge(existing, &summary);
        } else if self.carry.len() < MAX_PUSH_SUBSCRIPTIONS {
            self.carry.push((endpoint.clone(), summary));
        }
    }

    fn take_carry(&mut self, endpoint: &PushEndpoint) -> Option<PushSummary> {
        let position = self.carry.iter().position(|(e, _)| e == endpoint)?;
        Some(self.carry.remove(position).1)
    }

    fn after_load(&mut self, file: &PushStoreFile) {
        let public_key = file.key.public_key_b64();
        if self.public_key.as_deref() != Some(public_key.as_str()) {
            self.jwt.clear();
            self.public_key = Some(public_key);
        }
        self.known = file
            .subscriptions
            .iter()
            .map(|s| s.endpoint.clone())
            .collect();
        let known = &self.known;
        self.carry.retain(|(e, _)| known.contains(e));
        self.retries.retain(|r| known.contains(&r.endpoint));
        self.notice_retries.retain(|r| known.contains(&r.endpoint));
    }
}

impl PushRuntime {
    /// The runtime before its store is opened (no file access, no random draw): `serve`
    /// creates it before the alerts runtime so that the live sink can be handed over, then
    /// calls [`PushRuntime::start`] after the alerts set-up.
    pub(crate) fn new(
        settings: PushSettings,
        transport: Arc<dyn PushTransport>,
        random: RandomSource,
        clock: UnixClock,
        file_owner_uid: u32,
    ) -> Arc<Self> {
        let store = PushStore::new(settings.store_path.clone(), file_owner_uid);
        Arc::new(Self {
            settings,
            store,
            transport,
            random,
            clock,
            base: Instant::now(),
            active: AtomicBool::new(false),
            status: Mutex::new(PushStatus {
                state: PushState::Unavailable,
                reason: Some(PushUnavailableReason::StoreFailed),
                last_delivery: None,
                sender: SenderState::Unknown,
                delivery_failing: false,
                tracks: Vec::new(),
            }),
            scheduler: Mutex::new(PushScheduler::new()),
            wake: Notify::new(),
            test_queued: AtomicBool::new(false),
            activity: Mutex::new(None),
            route_gate: tokio::sync::Mutex::new(None),
            test_gate: tokio::sync::Mutex::new(None),
            receipt_gate: tokio::sync::Mutex::new((None, 0)),
        })
    }

    /// Start: the store is loaded or created (`Active`), else the runtime is `Unavailable`
    /// (`store_failed` / `rng_failed`, the file untouched) with one audit line.
    pub(crate) fn start(&self) {
        let (state, reason) = match self.store.load_or_create(&self.random) {
            Ok(_) => (PushState::Active, None),
            Err(PushStoreError::Random) => (
                PushState::Unavailable,
                Some(PushUnavailableReason::RngFailed),
            ),
            Err(_) => (
                PushState::Unavailable,
                Some(PushUnavailableReason::StoreFailed),
            ),
        };
        self.with_status(|status| {
            status.state = state;
            status.reason = reason;
        });
        if state == PushState::Active {
            self.active.store(true, Ordering::SeqCst);
        } else {
            audit::push_unavailable();
        }
    }

    /// `true` when the store was usable at start.
    pub(crate) fn is_active(&self) -> bool {
        self.active.load(Ordering::SeqCst)
    }

    /// The live-attempt sink handed to the alerts runtime: notes the attempt in the
    /// scheduler and wakes the dispatcher (no I/O, no await).
    pub(crate) fn live_sink(self: &Arc<Self>) -> LiveAttemptSink {
        let push = Arc::clone(self);
        Arc::new(move |attempt: Attempt| {
            if !push.is_active() {
                return;
            }
            let now = push.now_ms();
            if let Ok(mut scheduler) = push.scheduler.lock() {
                scheduler.note(attempt, now);
                drop(scheduler);
                push.wake.notify_one();
            }
        })
    }

    /// The back-online notice sink handed to the offline runtime: notes the notice in the
    /// shared scheduler and wakes the dispatcher (no I/O, no await).
    /// Queues an activity notice (merged into a pending one); dropped while push is not
    /// active. Never blocks: one `std` mutex and a wake-up of the dispatcher.
    pub(crate) fn note_activity(&self, notice: ActivityNotice) {
        if !self.is_active() || notice.is_empty() {
            return;
        }
        if let Ok(mut pending) = self.activity.lock() {
            *pending = Some(match pending.as_ref() {
                Some((held, alarm, tap)) => (ActivityNotice::merge(held, &notice), *alarm, *tap),
                None => (notice, AlarmNotice::default(), TapUnlockNotice::default()),
            });
            drop(pending);
            self.wake.notify_one();
        }
    }

    /// Queues intruder alarm counts (GitHub #743, spec §1b.8), sent with the next activity
    /// notice; dropped while push is not active. Never blocks: one `std` mutex and a wake-up.
    pub(crate) fn note_alarm(&self, alarm: AlarmNotice) {
        if !self.is_active() || alarm.is_empty() {
            return;
        }
        if let Ok(mut pending) = self.activity.lock() {
            *pending = Some(match pending.as_ref() {
                Some((notice, held, tap)) => (*notice, AlarmNotice::merge(held, &alarm), *tap),
                None => (ActivityNotice::default(), alarm, TapUnlockNotice::default()),
            });
            drop(pending);
            self.wake.notify_one();
        }
    }

    /// Queues accepted proximity tap unlocks (GitHub #684), sent with the next activity notice;
    /// dropped while push is not active. Never blocks: one `std` mutex and a wake-up.
    pub(crate) fn note_tap_unlock(&self, tap: TapUnlockNotice) {
        if !self.is_active() || tap.is_empty() {
            return;
        }
        if let Ok(mut pending) = self.activity.lock() {
            *pending = Some(match pending.as_ref() {
                Some((notice, alarm, held)) => {
                    (*notice, *alarm, TapUnlockNotice::merge(held, &tap))
                }
                None => (ActivityNotice::default(), AlarmNotice::default(), tap),
            });
            drop(pending);
            self.wake.notify_one();
        }
    }

    pub(crate) fn offline_sink(self: &Arc<Self>) -> OfflineNoticeSink {
        let push = Arc::clone(self);
        Arc::new(move |notice: OfflineNotice| {
            if !push.is_active() {
                return;
            }
            let now = push.now_ms();
            if let Ok(mut scheduler) = push.scheduler.lock() {
                scheduler.note_offline(notice, now);
                drop(scheduler);
                push.wake.notify_one();
            }
        })
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(
            Instant::now()
                .saturating_duration_since(self.base)
                .as_millis(),
        )
        .unwrap_or(u64::MAX)
    }

    fn now_unix_s(&self) -> u64 {
        (self.clock)() / 1000
    }

    /// Reads the subscription store on the blocking pool (never on a Tokio worker thread),
    /// like the write paths of [`with_store_lock`].
    async fn load_store(&self) -> Result<Option<PushStoreFile>, PushStoreError> {
        let store = self.store.clone();
        tokio::task::spawn_blocking(move || store.load())
            .await
            .unwrap_or(Err(PushStoreError::Io))
    }

    /// The status fields of the view (a poisoned status mutex reads as a store failure).
    fn status_snapshot(
        &self,
    ) -> (
        PushState,
        Option<PushUnavailableReason>,
        Option<LastDelivery>,
        SenderState,
    ) {
        match self.status.lock() {
            Ok(status) => (
                status.state,
                status.reason,
                status.last_delivery,
                status.sender,
            ),
            Err(_) => (
                PushState::Unavailable,
                Some(PushUnavailableReason::StoreFailed),
                None,
                SenderState::Unknown,
            ),
        }
    }

    /// `GET /api/push`. The store is read first (on the blocking pool) and the delivery
    /// status afterwards, so a device removal seen in the store is never paired with a
    /// status snapshot taken before that removal was recorded.
    pub(crate) async fn view(&self) -> PushView {
        let (state, reason, last_delivery, sender) = self.status_snapshot();
        if state != PushState::Active {
            return PushView::unavailable(
                reason.unwrap_or(PushUnavailableReason::StoreFailed),
                last_delivery,
                sender,
            );
        }
        let loaded = self.load_store().await;
        let (_, _, last_delivery, sender) = self.status_snapshot();
        match loaded {
            Ok(Some(file)) => PushView {
                receipt: {
                    let stored: Vec<PushEndpoint> = file
                        .subscriptions
                        .iter()
                        .map(|s| s.endpoint.clone())
                        .collect();
                    self.status
                        .lock()
                        .ok()
                        .and_then(|status| status.receipt_view(&stored))
                },
                state: PushState::Active,
                reason: None,
                public_key: Some(file.key.public_key_b64()),
                subscriptions: u32::try_from(file.subscriptions.len()).unwrap_or(u32::MAX),
                devices: file
                    .subscriptions
                    .iter()
                    .map(|s| PushDeviceView {
                        service: PushService::of(&s.endpoint),
                        created_unix_s: s.created_unix_s,
                    })
                    .collect(),
                last_delivery,
                sender,
            },
            Ok(None) => {
                PushView::unavailable(PushUnavailableReason::StoreMissing, last_delivery, sender)
            }
            Err(_) => {
                PushView::unavailable(PushUnavailableReason::StoreFailed, last_delivery, sender)
            }
        }
    }

    /// `503 unavailable` when the store was unusable at start.
    pub(crate) fn availability(&self) -> Result<(), RouteAnswer> {
        if self.is_active() {
            Ok(())
        } else {
            Err((503, "unavailable"))
        }
    }

    /// The shared subscribe/unsubscribe gate (`429` within `PUSH_ROUTE_MIN_INTERVAL_MS`).
    pub(crate) async fn pass_route_gate(&self) -> bool {
        pass_gate(&self.route_gate, PUSH_ROUTE_MIN_INTERVAL_MS).await
    }

    /// The test gate (`429` within `PUSH_TEST_MIN_INTERVAL_MS`).
    pub(crate) async fn pass_test_gate(&self) -> bool {
        pass_gate(&self.test_gate, PUSH_TEST_MIN_INTERVAL_MS).await
    }

    /// `POST /api/push/subscribe` after the gates and the bounded body read (§6.2 steps
    /// 4–8).
    pub(crate) async fn subscribe(&self, body: &[u8]) -> RouteAnswer {
        if body.len() > MAX_PUSH_SUBSCRIBE_BODY_BYTES {
            return (413, "body_too_large");
        }
        let Ok(parsed) = serde_json::from_slice::<SubscribeBody>(body) else {
            return (400, "bad_request");
        };
        let endpoint = match PushEndpoint::parse(&parsed.endpoint) {
            Ok(endpoint) => endpoint,
            Err(EndpointError::HostNotAllowed) => return (400, "unsupported_push_service"),
            Err(_) => return (400, "bad_request"),
        };
        let Ok(keys) = parse_subscription_keys(&parsed.keys.p256dh, &parsed.keys.auth.0) else {
            return (400, "bad_request");
        };
        let sub = PushSubscription {
            endpoint,
            keys,
            created_unix_s: self.now_unix_s(),
        };
        let (store, random) = (self.store.clone(), Arc::clone(&self.random));
        let Some(replaces) = parsed.replaces_endpoint.as_deref() else {
            return match with_store_lock(move || store.upsert_ref(&sub, &random)).await {
                Ok(UpsertResult::Added) => {
                    audit::push_subscription_added();
                    (200, "subscribed")
                }
                Ok(UpsertResult::Replaced) => (200, "subscribed"),
                Err(PushStoreError::TooMany) => (409, "too_many_subscriptions"),
                Err(_) => (503, "store_unavailable"),
            };
        };
        // An old endpoint that no longer parses is treated as absent (no oracle, PE-SR4).
        let old = PushEndpoint::parse(replaces).ok();
        match with_store_lock(move || store.replace_or_upsert(&sub, old.as_ref(), &random)).await {
            Ok(RenewResult::Added) => {
                audit::push_subscription_added();
                (200, "subscribed")
            }
            Ok(RenewResult::Renewed) => {
                audit::push_subscription_removed();
                audit::push_subscription_added();
                (200, "subscribed")
            }
            Ok(RenewResult::RenewedExisting) => {
                audit::push_subscription_removed();
                (200, "subscribed")
            }
            Ok(RenewResult::Replaced) => (200, "subscribed"),
            Err(PushStoreError::TooMany) => (409, "too_many_subscriptions"),
            Err(_) => (503, "store_unavailable"),
        }
    }

    /// `POST /api/push/unsubscribe` after the gates and the bounded body read (§6.3): present
    /// and absent endpoints alike answer `200 unsubscribed` (no oracle).
    pub(crate) async fn unsubscribe(&self, body: &[u8]) -> RouteAnswer {
        if body.len() > MAX_PUSH_SUBSCRIBE_BODY_BYTES {
            return (413, "body_too_large");
        }
        let Ok(parsed) = serde_json::from_slice::<UnsubscribeBody>(body) else {
            return (400, "bad_request");
        };
        let Ok(endpoint) = PushEndpoint::parse(&parsed.endpoint) else {
            return (400, "bad_request");
        };
        let (store, random) = (self.store.clone(), Arc::clone(&self.random));
        match with_store_lock(move || store.remove_endpoint(&endpoint, &random)).await {
            Ok(true) => {
                audit::push_subscription_removed();
                (200, "unsubscribed")
            }
            Ok(false) => (200, "unsubscribed"),
            Err(_) => (503, "store_unavailable"),
        }
    }

    /// The delivery receipt attempt limit (GitHub #568), checked before the body is read: at
    /// most `PUSH_MAX_RECEIPT_ATTEMPTS_PER_WINDOW` requests, valid or not, per
    /// `PUSH_RECEIPT_WINDOW_MS` window (`429` beyond). It bounds the work an unauthenticated
    /// caller can cause; the receipt budget of each device is counted apart, on valid receipts
    /// only ([`PushRuntime::receipt`]).
    pub(crate) async fn pass_receipt_gate(&self) -> bool {
        let mut gate = self.receipt_gate.lock().await;
        let now = Instant::now();
        let (start, count) = *gate;
        let open =
            start.is_some_and(|t| now.saturating_duration_since(t) < ms(PUSH_RECEIPT_WINDOW_MS));
        if !open {
            *gate = (Some(now), 1);
            return true;
        }
        if count >= PUSH_MAX_RECEIPT_ATTEMPTS_PER_WINDOW {
            return false;
        }
        *gate = (start, count.saturating_add(1));
        true
    }

    /// `POST /api/push/receipt` after the gates and the bounded body read (GitHub #568): the
    /// receipt tag must be the one of a message this store issued; it marks that message
    /// delivered and does nothing else. A wrong tag is `403 forbidden`; a valid receipt
    /// (repeated or older ones included) is `200 receipt_recorded`. Never logs the body.
    pub(crate) async fn receipt(&self, body: &[u8]) -> RouteAnswer {
        if body.len() > MAX_PUSH_RECEIPT_BODY_BYTES {
            return (413, "body_too_large");
        }
        let Ok(parsed) = serde_json::from_slice::<ReceiptBody>(body) else {
            return (400, "bad_request");
        };
        let file = match self.load_store().await {
            Ok(Some(file)) => file,
            Ok(None) | Err(_) => return (503, "store_unavailable"),
        };
        let Some(endpoint) = file.verify_receipt(parsed.s, &parsed.r.0) else {
            return (403, "forbidden");
        };
        let stored: Vec<PushEndpoint> = file
            .subscriptions
            .iter()
            .map(|s| s.endpoint.clone())
            .collect();
        let (now, instant) = ((self.clock)(), Instant::now());
        let mut answer = (503, "unavailable");
        self.with_status(|status| {
            let Some(track) = status.track(&endpoint, &stored) else {
                return;
            };
            // The device's own budget: valid receipts only (GitHub #568 review m3).
            let counted = match track.receipt_window {
                Some((start, count))
                    if instant.saturating_duration_since(start) < ms(PUSH_RECEIPT_WINDOW_MS) =>
                {
                    if count >= PUSH_MAX_RECEIPTS_PER_WINDOW {
                        answer = (429, "rate_limited");
                        return;
                    }
                    (start, count.saturating_add(1))
                }
                _ => (instant, 1),
            };
            track.receipt_window = Some(counted);
            if parsed.s > track.receipted_seq {
                track.receipted_seq = parsed.s;
                track.receipted_unix_ms = Some(now);
            }
            answer = (200, "receipt_recorded");
        });
        answer
    }

    /// `POST /api/push/test` after the gates (§6.4 steps 4–5).
    pub(crate) async fn queue_test(&self) -> RouteAnswer {
        match self.load_store().await {
            Ok(Some(file)) if file.subscriptions.is_empty() => (409, "no_subscriptions"),
            Ok(Some(_)) => {
                self.test_queued.store(true, Ordering::SeqCst);
                self.wake.notify_one();
                (202, "test_queued")
            }
            Ok(None) | Err(_) => (503, "store_unavailable"),
        }
    }

    // --- status transitions ------------------------------------------------------------

    fn with_status(&self, f: impl FnOnce(&mut PushStatus)) {
        if let Ok(mut status) = self.status.lock() {
            f(&mut status);
        }
    }

    /// The push service accepted message `seq` for `endpoint`.
    fn record_delivered(&self, endpoint: &PushEndpoint, seq: u64, stored: &[PushEndpoint]) {
        self.with_status(|s| {
            s.last_delivery = Some(LastDelivery::Delivered);
            s.delivery_failing = false;
            if let Some(track) = s.track(endpoint, stored) {
                track.accepted_seq = track.accepted_seq.max(seq);
            }
        });
    }

    fn record_gone(&self) {
        self.with_status(|s| s.last_delivery = Some(LastDelivery::Gone));
    }

    fn record_failure(&self, outcome: LastDelivery) {
        let mut transition = false;
        self.with_status(|s| {
            s.last_delivery = Some(outcome);
            transition = !s.delivery_failing;
            s.delivery_failing = true;
        });
        if transition {
            audit::push_delivery_failed();
        }
    }

    fn sender_reachable(&self) {
        self.with_status(|s| s.sender = SenderState::Reachable);
    }

    fn sender_unavailable(&self) {
        let mut transition = false;
        self.with_status(|s| {
            transition = s.sender != SenderState::Unavailable;
            s.sender = SenderState::Unavailable;
        });
        if transition {
            audit::push_sender_unavailable();
        }
    }

    // --- dispatch ----------------------------------------------------------------------

    /// The next sequence number and receipt tag of `endpoint`, written to the store before
    /// the message is built (GitHub #568); `None` on any store failure or when the endpoint
    /// is gone (the message is then not sent: never an unstamped or reused number).
    ///
    /// The first attempt runs inline on the dispatcher, like its store read (one locked
    /// `fsync` + `rename` of a file of at most `MAX_PUSH_STORE_BYTES`, once per message and
    /// subscription, so a delivery round stays one deterministic step); only a store held by
    /// another writer falls back to the bounded retry loop of [`with_store_lock`].
    async fn next_stamp(&self, endpoint: &PushEndpoint) -> Option<PushStamp> {
        let now = (self.clock)();
        match self.store.next_stamp(endpoint, now, &self.random) {
            Err(PushStoreError::Locked) => {}
            other => return other.ok().flatten(),
        }
        let (store, random) = (self.store.clone(), Arc::clone(&self.random));
        let endpoint = endpoint.clone();
        with_store_lock(move || store.next_stamp(&endpoint, now, &random))
            .await
            .ok()
            .flatten()
    }

    /// The stamped, encrypted request of `message` for `sub` and its sequence number.
    async fn build_request(
        &self,
        state: &mut DispatchState,
        key: &VapidKey,
        sub: &PushSubscription,
        message: Message,
    ) -> Result<(DeliveryRequest, u64), WebPushError> {
        let stamp = self
            .next_stamp(&sub.endpoint)
            .await
            .ok_or(WebPushError::Encode)?;
        let (previews, rp_id) = (self.settings.previews, self.settings.rp_id.as_str());
        let (payload, topic) = match message {
            Message::Alert(summary) => (
                alert_payload_stamped(&summary, previews, rp_id, &stamp)?,
                PUSH_TOPIC,
            ),
            Message::BackOnline(notice) => (
                back_online_payload_stamped(&notice, previews, rp_id, &stamp)?,
                PUSH_OFFLINE_TOPIC,
            ),
            // With an empty tap part these are the bytes of `activity_payload_stamped`.
            Message::Activity(notice, alarm, tap) => (
                tap_activity_payload_stamped(&notice, &alarm, &tap, previews, rp_id, &stamp)?,
                PUSH_ACTIVITY_TOPIC,
            ),
            Message::Test => (test_payload_stamped(rp_id, &stamp)?, PUSH_TEST_TOPIC),
        };
        let seq = stamp.seq;
        drop(stamp);
        let payload = Zeroizing::new(payload);
        let body = encrypt(&payload, &sub.keys, &self.random)?;
        let authorization = state.jwt.authorization(
            key,
            &sub.endpoint.origin(),
            &self.settings.subject,
            self.now_unix_s(),
        )?;
        Ok((
            DeliveryRequest {
                endpoint: sub.endpoint.clone(),
                authorization,
                ttl_s: PUSH_TTL_S,
                urgency: PUSH_URGENCY,
                topic: Some(key.message_topic(topic)?),
                body,
            },
            seq,
        ))
    }

    /// One bounded exchange (the outer bound also covers a transport without its own).
    async fn exchange(&self, request: DeliveryRequest) -> Result<DeliveryReply, TransportError> {
        let bound = ms(PUSH_EXCHANGE_TIMEOUT_MS.saturating_add(PUSH_CONNECT_UNIX_TIMEOUT_MS));
        timeout(bound, self.transport.deliver(request))
            .await
            .unwrap_or(Err(TransportError::Timeout))
    }

    async fn remove_gone(&self, endpoint: &PushEndpoint) {
        let (store, random) = (self.store.clone(), Arc::clone(&self.random));
        let endpoint = endpoint.clone();
        if let Ok(true) = with_store_lock(move || store.remove_endpoint(&endpoint, &random)).await {
            audit::push_subscription_removed();
        }
        self.record_gone();
    }

    /// Schedules the next retry of `summary` for `endpoint`, or gives up (carry kept).
    fn retry_or_fail(
        &self,
        state: &mut DispatchState,
        endpoint: &PushEndpoint,
        summary: PushSummary,
        next: usize,
        retry_after_s: Option<u32>,
    ) {
        match PUSH_RETRY_DELAYS_MS.get(next) {
            Some(delay) => {
                let wait = retry_after_s.map_or(*delay, |s| u64::from(s).saturating_mul(1000));
                state.retries.retain(|r| r.endpoint != *endpoint);
                state.retries.push(Retry {
                    endpoint: endpoint.clone(),
                    summary,
                    next: next.saturating_add(1),
                    due_ms: self.now_ms().saturating_add(wait),
                });
            }
            None => {
                state.fold_carry(endpoint, summary);
                self.record_failure(LastDelivery::Failed);
            }
        }
    }

    /// Sends `effective` to `sub` and applies the outcome table of spec §5.6.
    async fn deliver_alert(
        &self,
        state: &mut DispatchState,
        key: &VapidKey,
        sub: &PushSubscription,
        effective: PushSummary,
        next: usize,
    ) {
        let (request, seq) = match self
            .build_request(state, key, sub, Message::Alert(effective))
            .await
        {
            Ok(built) => built,
            Err(_) => {
                state.fold_carry(&sub.endpoint, effective);
                self.record_failure(LastDelivery::Failed);
                return;
            }
        };
        match self.exchange(request).await {
            Ok(reply) => {
                self.sender_reachable();
                match reply.outcome {
                    Outcome::Delivered => {
                        self.record_delivered(&sub.endpoint, seq, &state.known);
                    }
                    Outcome::Gone => self.remove_gone(&sub.endpoint).await,
                    Outcome::Rejected | Outcome::Refused => {
                        state.fold_carry(&sub.endpoint, effective);
                        self.record_failure(LastDelivery::Rejected);
                    }
                    Outcome::Retry => self.retry_or_fail(
                        state,
                        &sub.endpoint,
                        effective,
                        next,
                        reply.retry_after_s,
                    ),
                }
            }
            Err(error) => {
                if error == TransportError::Unavailable {
                    self.sender_unavailable();
                }
                self.retry_or_fail(state, &sub.endpoint, effective, next, None);
            }
        }
    }

    /// A due alert summary: cancels pending retries (folded in), merges carries, sends to
    /// every subscription sequentially.
    ///
    /// The dispatcher (`send_summary`, `send_retry`, `send_test`) reads the store inline: the
    /// read is one `O_NOFOLLOW` open of a file capped at `MAX_PUSH_STORE_BYTES` (16 KiB), done
    /// at most once per due delivery, and keeping it on the dispatcher task keeps each
    /// delivery round a single deterministic step (the HTTP routes, which run per request,
    /// read through [`PushRuntime::load_store`] on the blocking pool instead).
    async fn send_summary(&self, state: &mut DispatchState, summary: PushSummary) {
        let file = match self.store.load() {
            Ok(Some(file)) => file,
            Ok(None) | Err(_) => {
                for endpoint in state.known.clone() {
                    state.fold_carry(&endpoint, summary);
                }
                self.record_failure(LastDelivery::Failed);
                return;
            }
        };
        state.after_load(&file);
        for sub in &file.subscriptions {
            if let Some(position) = state
                .retries
                .iter()
                .position(|r| r.endpoint == sub.endpoint)
            {
                let cancelled = state.retries.remove(position);
                state.fold_carry(&sub.endpoint, cancelled.summary);
            }
            let effective = match state.take_carry(&sub.endpoint) {
                Some(carried) => PushSummary::merge(&carried, &summary),
                None => summary,
            };
            self.deliver_alert(state, &file.key, sub, effective, 0)
                .await;
        }
    }

    /// A due retry.
    async fn send_retry(&self, state: &mut DispatchState, retry: Retry) {
        let file = match self.store.load() {
            Ok(Some(file)) => file,
            Ok(None) | Err(_) => {
                state.fold_carry(&retry.endpoint, retry.summary);
                self.record_failure(LastDelivery::Failed);
                return;
            }
        };
        state.after_load(&file);
        let Some(sub) = file
            .subscriptions
            .iter()
            .find(|s| s.endpoint == retry.endpoint)
        else {
            return;
        };
        let effective = match state.take_carry(&sub.endpoint) {
            Some(carried) => PushSummary::merge(&carried, &retry.summary),
            None => retry.summary,
        };
        self.deliver_alert(state, &file.key, sub, effective, retry.next)
            .await;
    }

    /// The queued test notification: one attempt per subscription, never touching alert
    /// retries or carries.
    async fn send_test(&self, state: &mut DispatchState) {
        let file = match self.store.load() {
            Ok(Some(file)) => file,
            Ok(None) | Err(_) => {
                self.record_failure(LastDelivery::Failed);
                return;
            }
        };
        state.after_load(&file);
        for sub in &file.subscriptions {
            let Ok((request, seq)) = self
                .build_request(state, &file.key, sub, Message::Test)
                .await
            else {
                self.record_failure(LastDelivery::Failed);
                continue;
            };
            match self.exchange(request).await {
                Ok(reply) => {
                    self.sender_reachable();
                    match reply.outcome {
                        Outcome::Delivered => {
                            self.record_delivered(&sub.endpoint, seq, &state.known);
                        }
                        Outcome::Gone => self.remove_gone(&sub.endpoint).await,
                        Outcome::Rejected | Outcome::Refused => {
                            self.record_failure(LastDelivery::Rejected);
                        }
                        Outcome::Retry => self.record_failure(LastDelivery::Failed),
                    }
                }
                Err(error) => {
                    if error == TransportError::Unavailable {
                        self.sender_unavailable();
                    }
                    self.record_failure(LastDelivery::Failed);
                }
            }
        }
    }

    /// When the pending activity notice may go out; `None` without one.
    fn activity_due_at(&self, state: &DispatchState) -> Option<u64> {
        let pending = self.activity.lock().ok()?.is_some();
        if !pending {
            return None;
        }
        Some(
            state
                .last_activity_ms
                .map_or(0, |last| last.saturating_add(ACTIVITY_PUSH_MIN_INTERVAL_MS)),
        )
    }

    /// The pending activity notice: one attempt per subscription (the test-notification
    /// outcome table: `Gone` removes the subscription, anything else records the failure;
    /// no retry, no carry, outside the alert budget).
    async fn send_activity(
        &self,
        state: &mut DispatchState,
        (notice, alarm, tap): PendingActivity,
    ) {
        state.last_activity_ms = Some(self.now_ms());
        let file = match self.store.load() {
            Ok(Some(file)) => file,
            Ok(None) | Err(_) => {
                self.record_failure(LastDelivery::Failed);
                return;
            }
        };
        state.after_load(&file);
        for sub in &file.subscriptions {
            let Ok((request, seq)) = self
                .build_request(state, &file.key, sub, Message::Activity(notice, alarm, tap))
                .await
            else {
                self.record_failure(LastDelivery::Failed);
                continue;
            };
            match self.exchange(request).await {
                Ok(reply) => {
                    self.sender_reachable();
                    match reply.outcome {
                        Outcome::Delivered => {
                            self.record_delivered(&sub.endpoint, seq, &state.known);
                        }
                        Outcome::Gone => self.remove_gone(&sub.endpoint).await,
                        Outcome::Rejected | Outcome::Refused => {
                            self.record_failure(LastDelivery::Rejected);
                        }
                        Outcome::Retry => self.record_failure(LastDelivery::Failed),
                    }
                }
                Err(error) => {
                    if error == TransportError::Unavailable {
                        self.sender_unavailable();
                    }
                    self.record_failure(LastDelivery::Failed);
                }
            }
        }
    }

    /// Schedules the next retry of a back-online notice, or gives up (dropped, `failed`).
    fn retry_notice(
        &self,
        state: &mut DispatchState,
        endpoint: &PushEndpoint,
        notice: OfflineNotice,
        next: usize,
        retry_after_s: Option<u32>,
    ) {
        match OFFLINE_RETRY_DELAYS_MS.get(next) {
            Some(delay) => {
                let wait = retry_after_s.map_or(*delay, |s| u64::from(s).saturating_mul(1000));
                state.notice_retries.retain(|r| r.endpoint != *endpoint);
                state.notice_retries.push(NoticeRetry {
                    endpoint: endpoint.clone(),
                    notice,
                    next: next.saturating_add(1),
                    due_ms: self.now_ms().saturating_add(wait),
                });
            }
            None => self.record_failure(LastDelivery::Failed),
        }
    }

    /// Sends a back-online notice to `sub` (alert outcome table without carries).
    async fn deliver_notice(
        &self,
        state: &mut DispatchState,
        key: &VapidKey,
        sub: &PushSubscription,
        notice: OfflineNotice,
        next: usize,
    ) {
        let Ok((request, seq)) = self
            .build_request(state, key, sub, Message::BackOnline(notice))
            .await
        else {
            self.record_failure(LastDelivery::Failed);
            return;
        };
        match self.exchange(request).await {
            Ok(reply) => {
                self.sender_reachable();
                match reply.outcome {
                    Outcome::Delivered => {
                        self.record_delivered(&sub.endpoint, seq, &state.known);
                    }
                    Outcome::Gone => self.remove_gone(&sub.endpoint).await,
                    Outcome::Rejected | Outcome::Refused => {
                        self.record_failure(LastDelivery::Rejected);
                    }
                    Outcome::Retry => {
                        self.retry_notice(state, &sub.endpoint, notice, next, reply.retry_after_s);
                    }
                }
            }
            Err(error) => {
                if error == TransportError::Unavailable {
                    self.sender_unavailable();
                }
                self.retry_notice(state, &sub.endpoint, notice, next, None);
            }
        }
    }

    /// A due back-online notice: a pending notice retry of a subscription is cancelled and
    /// merged in; deliveries are sequential.
    async fn send_back_online(&self, state: &mut DispatchState, notice: OfflineNotice) {
        let file = match self.store.load() {
            Ok(Some(file)) => file,
            Ok(None) | Err(_) => {
                self.record_failure(LastDelivery::Failed);
                return;
            }
        };
        state.after_load(&file);
        for sub in &file.subscriptions {
            let effective = match state
                .notice_retries
                .iter()
                .position(|r| r.endpoint == sub.endpoint)
            {
                Some(position) => {
                    let cancelled = state.notice_retries.remove(position);
                    OfflineNotice::merge(&cancelled.notice, &notice)
                }
                None => notice,
            };
            self.deliver_notice(state, &file.key, sub, effective, 0)
                .await;
        }
    }

    /// A due back-online notice retry.
    async fn send_notice_retry(&self, state: &mut DispatchState, retry: NoticeRetry) {
        let file = match self.store.load() {
            Ok(Some(file)) => file,
            Ok(None) | Err(_) => {
                self.record_failure(LastDelivery::Failed);
                return;
            }
        };
        state.after_load(&file);
        let Some(sub) = file
            .subscriptions
            .iter()
            .find(|s| s.endpoint == retry.endpoint)
        else {
            return;
        };
        self.deliver_notice(state, &file.key, sub, retry.notice, retry.next)
            .await;
    }

    /// Re-sends every carried summary once (GitHub #603, RPSH-02). A failure folds the
    /// summary straight back into the carry (no 5 s / 30 s retries), so the next flush tries
    /// again `PUSH_CARRY_FLUSH_MS` later.
    async fn send_carry(&self, state: &mut DispatchState) {
        let file = match self.store.load() {
            Ok(Some(file)) => file,
            Ok(None) | Err(_) => {
                self.record_failure(LastDelivery::Failed);
                return;
            }
        };
        state.after_load(&file);
        for sub in &file.subscriptions {
            if state.retries.iter().any(|r| r.endpoint == sub.endpoint) {
                continue;
            }
            if let Some(carried) = state.take_carry(&sub.endpoint) {
                self.deliver_alert(state, &file.key, sub, carried, PUSH_RETRY_DELAYS_MS.len())
                    .await;
            }
        }
    }

    fn next_wake(&self, state: &DispatchState) -> Option<u64> {
        let scheduled =
            self.scheduler
                .lock()
                .ok()
                .and_then(|s| match (s.due_at(), s.offline_due_at()) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                });
        [
            scheduled,
            state.retries.iter().map(|r| r.due_ms).min(),
            state.notice_retries.iter().map(|r| r.due_ms).min(),
            self.activity_due_at(state),
            state.carry_flush_ms,
        ]
        .into_iter()
        .flatten()
        .min()
    }
}

/// One gate: refused when the last pass is younger than `interval_ms`.
async fn pass_gate(gate: &tokio::sync::Mutex<Option<Instant>>, interval_ms: u64) -> bool {
    let mut last = gate.lock().await;
    let now = Instant::now();
    if last.is_some_and(|t| now.saturating_duration_since(t) < ms(interval_ms)) {
        return false;
    }
    *last = Some(now);
    true
}

/// The dispatcher task (spawned by `serve` when push is active): a queued test first, then
/// due retries, then a due summary; deliveries are sequential. No push error ends it.
pub(crate) async fn run_dispatcher(push: Arc<PushRuntime>) {
    let mut state = DispatchState::default();
    loop {
        let now = push.now_ms();
        // GitHub #603: a carry is re-sent on a timer, not only with the next new summary.
        if state.carry.is_empty() {
            state.carry_flush_ms = None;
        } else if state.carry_flush_ms.is_none() {
            state.carry_flush_ms = Some(now.saturating_add(PUSH_CARRY_FLUSH_MS));
        }
        if push.test_queued.swap(false, Ordering::SeqCst) {
            push.send_test(&mut state).await;
            continue;
        }
        if push.activity_due_at(&state).is_some_and(|due| due <= now) {
            let taken = push
                .activity
                .lock()
                .ok()
                .and_then(|mut pending| pending.take());
            if let Some(notice) = taken {
                push.send_activity(&mut state, notice).await;
                continue;
            }
        }
        if let Some(position) = state.retries.iter().position(|r| r.due_ms <= now) {
            let retry = state.retries.remove(position);
            push.send_retry(&mut state, retry).await;
            continue;
        }
        if let Some(position) = state.notice_retries.iter().position(|r| r.due_ms <= now) {
            let retry = state.notice_retries.remove(position);
            push.send_notice_retry(&mut state, retry).await;
            continue;
        }
        let taken = push.scheduler.lock().ok().and_then(|mut s| s.take_due(now));
        match taken {
            Some(DueMessage::Alert(summary)) => {
                push.send_summary(&mut state, summary).await;
                continue;
            }
            Some(DueMessage::BackOnline(notice)) => {
                push.send_back_online(&mut state, notice).await;
                continue;
            }
            None => {}
        }
        // After a due summary, which merges the carry itself (GitHub #603).
        if state.carry_flush_ms.is_some_and(|due| due <= now) {
            state.carry_flush_ms = None;
            push.send_carry(&mut state).await;
            continue;
        }
        match push.next_wake(&state) {
            Some(at) => {
                let deadline = push.base.checked_add(ms(at)).unwrap_or(push.base);
                tokio::select! {
                    () = sleep_until(deadline) => {}
                    () = push.wake.notified() => {}
                }
            }
            None => push.wake.notified().await,
        }
    }
}
