//! Offline history and back-online push notifications (GitHub #376, tier 1 of #359 Part B;
//! ADR 2026-10-13 "Offline History and Back-Online Push Notifications in `soos-remote`";
//! architect spec `AI/architect_spec_remote_offline_alerts.md`, §15 and §16 authoritative).
//!
//! When `offline_alerts = true` (which requires `push_notifications = true`), the service
//! records the intervals during which the PC was offline, at most `MAX_OFFLINE_INTERVALS`, each
//! with wall start and end times, a duration measured on `CLOCK_BOOTTIME` and a reason from a
//! fixed enum ([`OfflineReason`]). After a `network_lost`, `wifi_disabled` or
//! `shutdown_or_crash` interval, and once the PC is online again, it hands one
//! [`OfflineNotice`] (enums and times only) to the Web Push scheduler.
//!
//! The bus is only read, never subscribed. Every `OFFLINE_TICK_MS` the watcher asks the bus
//! driver whether NetworkManager owns its name (`NameHasOwner`, which never starts a stopped
//! service). When it does, the watcher reads three scalar properties of the manager object with
//! `Properties.Get`: `State`, `Connectivity` and `WirelessEnabled`. No match rule is installed,
//! no proxy or signal subscription is built, and no connection, access-point or device object is
//! ever read. A suspend shows as the gap between `CLOCK_BOOTTIME` and `CLOCK_MONOTONIC`
//! between two ticks. A clean stop reads logind's `PreparingForShutdown` once and writes the stop
//! marker of `remote-network.json`. A run that ended without a marker (crash or power loss)
//! gives one `shutdown_or_crash` interval at the next start.
//!
//! The module never logs through a `tracing` macro: its three audit lines are fixed-text events
//! of [`crate::audit`]. No `std::sync::Mutex` guard is held across an `.await`.
//!
//! The reading classifier, the run marker, the pure tracker, the store and the view types are
//! defined in `soos-push-core` (GitHub #671) and re-exported here; this module keeps the bus
//! seam and its zbus client, the kernel clocks and the runtime.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::time::{sleep, timeout, Instant, MissedTickBehavior};
use zbus::OwnedVariant;

use crate::audit;
use crate::auth::RandomSource;
use crate::credentials::STORE_LOCK_RETRY_MS;
use crate::journal::BoxFuture;
use crate::logind::{connect_system_bus, method_error_name, SourceError};
use crate::server::UnixClock;
use crate::{
    DBUS_CALL_TIMEOUT_MS, NETWORK_READ_DEADLINE_MS, OFFLINE_HEARTBEAT_MS, OFFLINE_SHUTDOWN_READ_MS,
    OFFLINE_TICK_MS, STORE_LOCK_TIMEOUT_MS,
};

/// The bus driver (never activates anything).
const BUS_DRIVER: &str = "org.freedesktop.DBus";
/// The bus driver object.
const BUS_DRIVER_PATH: &str = "/org/freedesktop/DBus";
/// NetworkManager's bus name and manager interface.
const NM_NAME: &str = "org.freedesktop.NetworkManager";
/// NetworkManager's manager object.
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
/// logind's bus name.
const LOGIND_NAME: &str = "org.freedesktop.login1";
/// logind's manager object.
const LOGIND_PATH: &str = "/org/freedesktop/login1";
/// logind's manager interface.
const LOGIND_MANAGER: &str = "org.freedesktop.login1.Manager";
/// The standard properties interface.
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

// ---------------------------------------------------------------------------------------
// Types, tracker, store and view (spec §5.1–§5.3, §5.5)
// ---------------------------------------------------------------------------------------

// The reason, the interval, the back-online notice and the duration label (ADR 2026-12-12
// "Extraction of `soos-push-core` From `soos-remote`"), the reading classifier, the run marker,
// the pure tracker, the `remote-network.json` store and the `GET /api/offline` view types (ADR
// 2026-12-12 "Offline History and Lock-Screen Resolution Join the Tokio-Free Crates"): defined
// once in `soos-push-core` (GitHub #671), re-exported at their former path.
pub use soos_push_core::offline::{
    classify, duration_label, nm_reads_allowed, previous_run_interval, ClockSample, NetworkMonitor,
    NetworkObservation, NetworkStore, NetworkStoreError, NetworkStoreFile, NmReading,
    OfflineInterval, OfflineNotice, OfflineReason, OfflineState, OfflineTracker,
    OfflineUnavailableReason, OfflineView, RunMarker, TickOutcome,
};

// ---------------------------------------------------------------------------------------
// Seams (spec §5.4, §15 F-1, F-3, F-5)
// ---------------------------------------------------------------------------------------

/// The bus seam.
pub trait NetworkSource: Send + Sync + 'static {
    /// One reading of NetworkManager (only while it owns its name).
    fn observe(&self) -> BoxFuture<'_, Result<NmReading, SourceError>>;
    /// logind `Manager.PreparingForShutdown`.
    fn preparing_for_shutdown(&self) -> BoxFuture<'_, Result<bool, SourceError>>;
}

/// The clock seam; `None` when a clock could not be read (the step is skipped).
pub trait OfflineClock: Send + Sync + 'static {
    /// One sample.
    fn sample(&self) -> Option<ClockSample>;
}

/// Production clock: the injected Unix clock plus `CLOCK_BOOTTIME` and `CLOCK_MONOTONIC`.
pub struct SystemOfflineClock {
    unix: UnixClock,
}

impl std::fmt::Debug for SystemOfflineClock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("system offline clock")
    }
}

impl SystemOfflineClock {
    /// The clock over the injected Unix-ms source.
    #[must_use]
    pub fn new(unix: UnixClock) -> Self {
        Self { unix }
    }
}

/// One kernel clock in ms (`None` on failure or a negative value).
fn kernel_ms(id: nix::time::ClockId) -> Option<u64> {
    let spec = nix::time::clock_gettime(id).ok()?;
    let seconds = u64::try_from(spec.tv_sec()).ok()?;
    let nanos = u64::try_from(spec.tv_nsec()).ok()?;
    Some(
        seconds
            .saturating_mul(1000)
            .saturating_add(nanos / 1_000_000),
    )
}

impl OfflineClock for SystemOfflineClock {
    fn sample(&self) -> Option<ClockSample> {
        let boot_ms = kernel_ms(nix::time::ClockId::CLOCK_BOOTTIME)?;
        let mono_ms = kernel_ms(nix::time::ClockId::CLOCK_MONOTONIC)?;
        Some(ClockSample {
            unix_ms: (self.unix)(),
            boot_ms,
            mono_ms,
        })
    }
}

/// Production bus access: bounded reads over the pinned system bus, the connection opened
/// lazily through [`connect_system_bus`] and dropped after a transport failure, a timeout or a
/// malformed reply.
#[derive(Debug, Default)]
pub struct ZbusNetworkSource {
    slot: tokio::sync::Mutex<Option<zbus::Connection>>,
}

impl ZbusNetworkSource {
    /// Creates the client; performs no I/O.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    async fn connection(&self) -> Result<zbus::Connection, SourceError> {
        let mut slot = self.slot.lock().await;
        if let Some(connection) = slot.as_ref() {
            return Ok(connection.clone());
        }
        let connection = connect_system_bus().await?;
        *slot = Some(connection.clone());
        Ok(connection)
    }

    async fn reset(&self) {
        *self.slot.lock().await = None;
    }

    /// Maps one reply: a method error keeps the connection, anything else drops it.
    async fn reply(
        &self,
        result: Result<zbus::Result<zbus::Message>, tokio::time::error::Elapsed>,
    ) -> Result<zbus::Message, SourceError> {
        match result {
            Ok(Ok(message)) => Ok(message),
            Ok(Err(error)) if method_error_name(&error).is_some() => Err(SourceError::Call),
            Ok(Err(_)) => {
                self.reset().await;
                Err(SourceError::BusUnavailable)
            }
            Err(_) => {
                self.reset().await;
                Err(SourceError::Timeout)
            }
        }
    }

    /// `NameHasOwner(NetworkManager)` on the bus driver (never activates a service).
    async fn networkmanager_running(&self) -> Result<bool, SourceError> {
        let connection = self.connection().await?;
        let result = timeout(
            Duration::from_millis(DBUS_CALL_TIMEOUT_MS),
            connection.call_method(
                Some(BUS_DRIVER),
                BUS_DRIVER_PATH,
                Some(BUS_DRIVER),
                "NameHasOwner",
                &(NM_NAME,),
            ),
        )
        .await;
        let message = self.reply(result).await?;
        match message.body().deserialize::<bool>() {
            Ok(owned) => Ok(owned),
            Err(_) => {
                self.reset().await;
                Err(SourceError::Malformed)
            }
        }
    }

    /// One `Properties.Get(interface, property)` of `destination` at `object`.
    async fn property(
        &self,
        destination: &'static str,
        object: &'static str,
        interface: &'static str,
        property: &'static str,
    ) -> Result<OwnedVariant, SourceError> {
        let connection = self.connection().await?;
        let result = timeout(
            Duration::from_millis(DBUS_CALL_TIMEOUT_MS),
            connection.call_method(
                Some(destination),
                object,
                Some(PROPERTIES),
                "Get",
                &(interface, property),
            ),
        )
        .await;
        let message = self.reply(result).await?;
        match message.body().deserialize::<OwnedVariant>() {
            Ok(value) => Ok(value),
            Err(_) => {
                self.reset().await;
                Err(SourceError::Malformed)
            }
        }
    }

    async fn read_networkmanager(&self) -> Result<NmReading, SourceError> {
        let running = self.networkmanager_running().await?;
        if !nm_reads_allowed(running) {
            return Err(SourceError::Call);
        }
        let state = u32::try_from(self.property(NM_NAME, NM_PATH, NM_NAME, "State").await?)
            .map_err(|_| SourceError::Malformed)?;
        let connectivity = u32::try_from(
            self.property(NM_NAME, NM_PATH, NM_NAME, "Connectivity")
                .await?,
        )
        .map_err(|_| SourceError::Malformed)?;
        let wireless_enabled = match self
            .property(NM_NAME, NM_PATH, NM_NAME, "WirelessEnabled")
            .await
        {
            Ok(value) => bool::try_from(value).ok(),
            Err(_) => None,
        };
        Ok(NmReading {
            state,
            connectivity,
            wireless_enabled,
        })
    }

    async fn read_shutdown(&self) -> Result<bool, SourceError> {
        let value = self
            .property(
                LOGIND_NAME,
                LOGIND_PATH,
                LOGIND_MANAGER,
                "PreparingForShutdown",
            )
            .await?;
        bool::try_from(value).map_err(|_| SourceError::Malformed)
    }
}

impl NetworkSource for ZbusNetworkSource {
    fn observe(&self) -> BoxFuture<'_, Result<NmReading, SourceError>> {
        Box::pin(self.read_networkmanager())
    }

    fn preparing_for_shutdown(&self) -> BoxFuture<'_, Result<bool, SourceError>> {
        Box::pin(self.read_shutdown())
    }
}

// ---------------------------------------------------------------------------------------
// Runtime and view (spec §5.5)
// ---------------------------------------------------------------------------------------

/// What `main` resolves for the runtime.
#[derive(Debug, Clone)]
pub struct OfflineSettings {
    /// `remote-network.json` next to the credential store.
    pub store_path: PathBuf,
}

/// The notice sink handed over by the push runtime.
pub(crate) type OfflineNoticeSink = Arc<dyn Fn(OfflineNotice) + Send + Sync>;

const MONITOR_UNKNOWN: u8 = 0;
const MONITOR_ACTIVE: u8 = 1;
const MONITOR_UNAVAILABLE: u8 = 2;

/// The offline state shared by the watcher, the view and the stop step.
pub(crate) struct OfflineRuntime {
    store: NetworkStore,
    random: RandomSource,
    clock: Arc<dyn OfflineClock>,
    source: Arc<dyn NetworkSource>,
    sink: Option<OfflineNoticeSink>,
    tracker: Mutex<OfflineTracker>,
    active: AtomicBool,
    failed: AtomicBool,
    monitor: AtomicU8,
    persist_failing: AtomicBool,
    /// Serializes every save; the owned guard travels into the blocking task (R2-1).
    save_gate: Arc<tokio::sync::Mutex<()>>,
    last_save: Mutex<Option<Instant>>,
}

impl OfflineRuntime {
    /// The runtime before its store is read (no I/O).
    pub(crate) fn new(
        settings: &OfflineSettings,
        file_owner_uid: u32,
        random: RandomSource,
        clock: Arc<dyn OfflineClock>,
        source: Arc<dyn NetworkSource>,
        sink: Option<OfflineNoticeSink>,
    ) -> Arc<Self> {
        Arc::new(Self {
            store: NetworkStore::new(settings.store_path.clone(), file_owner_uid),
            random,
            clock,
            source,
            sink,
            tracker: Mutex::new(OfflineTracker::default()),
            active: AtomicBool::new(false),
            failed: AtomicBool::new(false),
            monitor: AtomicU8::new(MONITOR_UNKNOWN),
            persist_failing: AtomicBool::new(false),
            save_gate: Arc::new(tokio::sync::Mutex::new(())),
            last_save: Mutex::new(None),
        })
    }

    /// `true` once the store was usable at start.
    pub(crate) fn is_active(&self) -> bool {
        self.active.load(Ordering::SeqCst)
    }

    /// Start: the store is read on the blocking pool; a refused or malformed store leaves the
    /// feature `unavailable` (no bus read, the file untouched). Otherwise the previous run is
    /// classified and the `running` marker written (the only place the file is created).
    pub(crate) async fn start(&self) {
        let store = self.store.clone();
        let loaded = tokio::task::spawn_blocking(move || store.load())
            .await
            .unwrap_or(Err(NetworkStoreError::Io));
        let Ok(previous) = loaded else {
            self.failed.store(true, Ordering::SeqCst);
            audit::offline_unavailable();
            return;
        };
        let now = self.clock.sample();
        let (history, classified) = match previous {
            Some(file) => {
                let classified = now.and_then(|now| {
                    previous_run_interval(file.run, file.last_alive_unix_ms, now.unix_ms)
                });
                (file.intervals, classified)
            }
            None => (Vec::new(), None),
        };
        if let Ok(mut tracker) = self.tracker.lock() {
            *tracker = OfflineTracker::new(history);
            if let Some(now) = now {
                tracker.start(classified, now);
            }
        }
        self.active.store(true, Ordering::SeqCst);
        audit::offline_active();
        if let Some(now) = now {
            self.persist(RunMarker::Running, now.unix_ms).await;
        }
    }

    /// The watcher: one step every `OFFLINE_TICK_MS` (the first at once); no error ends it.
    pub(crate) async fn run_watcher(self: Arc<Self>) {
        let mut ticker = tokio::time::interval(Duration::from_millis(OFFLINE_TICK_MS));
        ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            ticker.tick().await;
            self.step().await;
        }
    }

    async fn step(&self) {
        let Some(now) = self.clock.sample() else {
            return;
        };
        let observation = match timeout(
            Duration::from_millis(NETWORK_READ_DEADLINE_MS),
            self.source.observe(),
        )
        .await
        {
            Ok(Ok(reading)) => {
                self.monitor.store(MONITOR_ACTIVE, Ordering::SeqCst);
                classify(&reading)
            }
            Ok(Err(_)) | Err(_) => {
                self.monitor.store(MONITOR_UNAVAILABLE, Ordering::SeqCst);
                NetworkObservation::Unknown
            }
        };
        let outcome = match self.tracker.lock() {
            Ok(mut tracker) => tracker.tick(now, observation),
            Err(_) => return,
        };
        if let (Some(notice), Some(sink)) = (outcome.notice, self.sink.as_ref()) {
            sink(notice);
        }
        let heartbeat_due = self.last_save.lock().map_or(true, |last| {
            last.is_none_or(|at| {
                Instant::now().saturating_duration_since(at)
                    >= Duration::from_millis(OFFLINE_HEARTBEAT_MS)
            })
        });
        if !outcome.recorded.is_empty() || heartbeat_due {
            self.persist(RunMarker::Running, now.unix_ms).await;
        }
    }

    /// Clean stop (after the watcher was aborted): reads `PreparingForShutdown` under
    /// `OFFLINE_SHUTDOWN_READ_MS`, closes an open outage and writes the marker. The caller
    /// bounds the whole step by `OFFLINE_STOP_DEADLINE_MS`.
    pub(crate) async fn stop(&self) {
        if !self.is_active() {
            return;
        }
        let Some(now) = self.clock.sample() else {
            return;
        };
        let marker = match timeout(
            Duration::from_millis(OFFLINE_SHUTDOWN_READ_MS),
            self.source.preparing_for_shutdown(),
        )
        .await
        {
            Ok(Ok(false)) => RunMarker::Stopped,
            Ok(Ok(true) | Err(_)) | Err(_) => RunMarker::Shutdown,
        };
        if let Ok(mut tracker) = self.tracker.lock() {
            tracker.stop(now);
        }
        self.persist(marker, now.unix_ms).await;
    }

    /// Writes the current history with `run` and `last_alive_unix_ms`; `Locked` is retried
    /// every `STORE_LOCK_RETRY_MS` for at most `STORE_LOCK_TIMEOUT_MS`.
    async fn persist(&self, run: RunMarker, last_alive_unix_ms: u64) {
        let intervals = match self.tracker.lock() {
            Ok(tracker) => tracker.history(),
            Err(_) => return,
        };
        let file = Arc::new(NetworkStoreFile {
            run,
            last_alive_unix_ms,
            intervals,
        });
        let started = Instant::now();
        let result = loop {
            let guard = Arc::clone(&self.save_gate).lock_owned().await;
            let (store, random, file) = (
                self.store.clone(),
                Arc::clone(&self.random),
                Arc::clone(&file),
            );
            let attempt = tokio::task::spawn_blocking(move || {
                let _guard = guard;
                store.save(&file, &random)
            })
            .await
            .unwrap_or(Err(NetworkStoreError::Io));
            match attempt {
                Err(NetworkStoreError::Locked)
                    if started.elapsed() < Duration::from_millis(STORE_LOCK_TIMEOUT_MS) =>
                {
                    sleep(Duration::from_millis(STORE_LOCK_RETRY_MS)).await;
                }
                other => break other,
            }
        };
        if let Ok(mut last) = self.last_save.lock() {
            *last = Some(Instant::now());
        }
        match result {
            Ok(()) => self.persist_failing.store(false, Ordering::SeqCst),
            Err(_) => {
                if !self.persist_failing.swap(true, Ordering::SeqCst) {
                    audit::offline_not_persisted();
                }
            }
        }
    }

    /// `GET /api/offline`.
    pub(crate) fn view(&self) -> OfflineView {
        if self.failed.load(Ordering::SeqCst) {
            return OfflineView::store_failed();
        }
        if !self.is_active() {
            return OfflineView::disabled();
        }
        let intervals = self
            .tracker
            .lock()
            .map(|t| t.history_newest_first())
            .unwrap_or_default();
        let network_monitor = match self.monitor.load(Ordering::SeqCst) {
            MONITOR_ACTIVE => NetworkMonitor::Active,
            MONITOR_UNAVAILABLE => NetworkMonitor::Unavailable,
            _ => NetworkMonitor::Unknown,
        };
        OfflineView {
            state: OfflineState::Active,
            reason: None,
            network_monitor,
            intervals,
        }
    }
}
