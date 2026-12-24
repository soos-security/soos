//! LE link of tap unlock (GitHub #917; ADR 2026-12-24 "LE-Only Proximity Link Through a BlueZ
//! GATT Profile"): one GATT profile application registered with BlueZ, so BlueZ marks the bonded
//! phone for kernel auto-connect (LE only); the daemon never calls `Device1.Connect`.
//!
//! Thin adapter over `soos_proximity::gatt_profile`: one dedicated connection to the pinned system
//! bus address; a serving task, started before the first registration, answers method calls with
//! the static `dispatch` table (only the sender owning `org.bluez`, never a no-reply call); the
//! loop below follows the `Registrar`. No well-known name, signal match or object server (the
//! workspace `zbus` has no `service` feature): replies are built by hand, each under a deadline.

use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_core::Stream;
use soos_proximity::gatt_profile::{
    dispatch, Call, Outcome, Registrar, Reply, ALREADY_EXISTS_ERROR, APP_ROOT_PATH,
    PROFILE_INTERFACE, PROFILE_PATH, UUIDS_PROPERTY,
};
use tokio::sync::watch;
use tracing::{info, warn};
use zbus::message::{Flags, Type};
use zbus::{Message, OwnedObjectPath, OwnedVariant, Variant};

use super::BLUEZ_CALL_TIMEOUT_MS;
use crate::presence::logind::method_error_name;
use crate::presence::{DBUS_CONNECT_TIMEOUT_MS, SYSTEM_BUS_ADDRESS};

/// BlueZ answers `RegisterApplication` only after it has read the application back.
const REGISTER_TIMEOUT_MS: u64 = 2_000;
/// Largest message body the serving task reads arguments from.
const MAX_CALL_BODY_LEN: usize = 1_024;
/// Bound of the queue of unsolicited messages held by the connection.
const MAX_QUEUED: NonZeroUsize = match NonZeroUsize::new(16) {
    Some(n) => n,
    None => NonZeroUsize::MIN,
};
/// `GattManager1` of the first adapter.
const MANAGER: (&str, &str, &str) = ("org.bluez", "/org/bluez/hci0", "org.bluez.GattManager1");

/// Keeps the GATT profile registered until `shutdown` turns true, then unregisters it once.
pub async fn keep_link(service_uuid: &'static str, mut shutdown: watch::Receiver<bool>) {
    let started = Instant::now();
    let now_ms = || u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let mut registrar = Registrar::new();
    let mut link: Option<Link> = None;
    let mut ticker = tokio::time::interval(Duration::from_secs(1));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = ticker.tick() => {}
            changed = shutdown.changed() => if changed.is_err() { break; },
        }
        if *shutdown.borrow() {
            break;
        }
        if !registrar.due(now_ms()) {
            continue;
        }
        if link.is_none() {
            link = Link::open(service_uuid).await;
        }
        let outcome = match &link {
            Some(l) => l.register().await,
            None => Outcome::Failed,
        };
        if outcome == Outcome::Failed {
            link = None; // a fresh connection for the next attempt
        }
        match registrar.record(outcome, now_ms()) {
            Some(event) if event.is_warning() => {
                warn!("{}", event.message());
            }
            Some(event) => {
                info!("{}", event.message());
            }
            None => {}
        }
    }
    if let (Some(l), true) = (&link, registrar.is_registered()) {
        if let Ok(root) = OwnedObjectPath::try_from(APP_ROOT_PATH) {
            let _ = l
                .call(
                    MANAGER,
                    "UnregisterApplication",
                    &(root,),
                    BLUEZ_CALL_TIMEOUT_MS,
                )
                .await;
        }
    }
}

/// One connection and its serving task; dropping it closes the connection, which also makes
/// BlueZ drop the application.
struct Link {
    connection: zbus::Connection,
    owner: Arc<Mutex<Option<String>>>,
    server: tokio::task::JoinHandle<()>,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl Link {
    async fn open(service_uuid: &'static str) -> Option<Self> {
        let builder = zbus::connection::Builder::address(SYSTEM_BUS_ADDRESS)
            .method_timeout(Duration::from_millis(REGISTER_TIMEOUT_MS))
            .max_queued(MAX_QUEUED);
        let connection = tokio::time::timeout(
            Duration::from_millis(DBUS_CONNECT_TIMEOUT_MS),
            builder.build(),
        )
        .await
        .ok()?
        .ok()?;
        let owner = Arc::new(Mutex::new(None));
        // The stream exists before any registration, so BlueZ's read-back is never missed.
        let stream = Box::pin(zbus::MessageStream::from(&connection));
        let server = tokio::spawn(serve(
            stream,
            connection.clone(),
            owner.clone(),
            service_uuid,
        ));
        Some(Self {
            connection,
            owner,
            server,
        })
    }

    /// One bounded call to `(destination, path, interface)`; `Err` carries the error name.
    async fn call<B>(
        &self,
        (destination, path, interface): (&str, &str, &str),
        method: &str,
        body: &B,
        timeout_ms: u64,
    ) -> Result<Message, Option<String>>
    where
        B: serde::Serialize + zbus::DynamicType + Sync,
    {
        let call =
            self.connection
                .call_method(Some(destination), path, Some(interface), method, body);
        match tokio::time::timeout(Duration::from_millis(timeout_ms), call).await {
            Ok(Ok(message)) => Ok(message),
            Ok(Err(error)) => Err(method_error_name(&error)),
            Err(_) => Err(None),
        }
    }

    /// Asks who owns `org.bluez` (the only sender answered), then one `RegisterApplication`.
    async fn register(&self) -> Outcome {
        let bus = (
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
        );
        let owner = match self
            .call(bus, "GetNameOwner", &("org.bluez",), BLUEZ_CALL_TIMEOUT_MS)
            .await
        {
            Ok(reply) => reply.body().deserialize::<String>().ok(),
            Err(_) => None,
        };
        if let Ok(mut slot) = self.owner.lock() {
            slot.clone_from(&owner);
        }
        let (Some(_), Ok(root)) = (owner, OwnedObjectPath::try_from(APP_ROOT_PATH)) else {
            return Outcome::Failed;
        };
        let options: HashMap<&str, Variant<'_>> = HashMap::new();
        match self
            .call(
                MANAGER,
                "RegisterApplication",
                &(root, options),
                REGISTER_TIMEOUT_MS,
            )
            .await
        {
            Ok(_) => Outcome::Registered,
            Err(Some(name)) if name == ALREADY_EXISTS_ERROR => Outcome::AlreadyRegistered,
            Err(_) => Outcome::Failed,
        }
    }
}

/// Answers every method call to this connection with the static dispatch table. Ends on the
/// first stream error; the next failed registration then opens a fresh connection.
async fn serve(
    mut stream: Pin<Box<zbus::MessageStream>>,
    connection: zbus::Connection,
    owner: Arc<Mutex<Option<String>>>,
    uuid: &'static str,
) {
    while let Some(Ok(message)) = next(&mut stream).await {
        let header = message.header();
        if message.message_type() != Type::MethodCall
            || header.primary().flags().contains(Flags::NO_REPLY_EXPECTED)
        {
            continue;
        }
        let sender = header.sender().map(|s| s.as_str().to_string());
        let is_bluez = sender.is_some() && owner.lock().ok().and_then(|o| o.clone()) == sender;
        let body = message.body();
        let args = match body.signature().to_string().as_str() {
            _ if !is_bluez || body.len() > MAX_CALL_BODY_LEN => None,
            "s" => body
                .deserialize::<(String,)>()
                .ok()
                .map(|(a,)| (a, String::new())),
            "ss" => body.deserialize::<(String, String)>().ok(),
            "ssv" => body
                .deserialize::<(String, String, OwnedVariant)>()
                .ok()
                .map(|(a, b, _)| (a, b)),
            _ => None,
        }
        .unwrap_or_default();
        let call = Call {
            path: header.path().map_or("", |p| p.as_str()),
            interface: header.interface().map_or("", |i| i.as_str()),
            member: header.member().map_or("", |m| m.as_str()),
            arg0: &args.0,
            arg1: &args.1,
        };
        let uuids = || Variant::from(vec![uuid]);
        let props = || HashMap::from([(UUIDS_PROPERTY, uuids())]);
        let reply = Message::method_return(&header);
        let built = match dispatch(&call, is_bluez) {
            Reply::ManagedObjects => OwnedObjectPath::try_from(PROFILE_PATH).ok().and_then(|p| {
                let objects = HashMap::from([(p, HashMap::from([(PROFILE_INTERFACE, props())]))]);
                reply.build(&(objects,)).ok()
            }),
            Reply::ProfileProperties => reply.build(&(props(),)).ok(),
            Reply::ProfileUuids => reply.build(&(uuids(),)).ok(),
            Reply::Released => reply.build(&()).ok(),
            Reply::Error(error) => Message::error(&header, error.name()).build(&()).ok(),
        };
        if let Some(built) = built {
            let send = connection.send(&built);
            let _ = tokio::time::timeout(Duration::from_millis(BLUEZ_CALL_TIMEOUT_MS), send).await;
        }
    }
}

/// The next message of the stream (the `Stream` trait without an extension crate).
async fn next(stream: &mut Pin<Box<zbus::MessageStream>>) -> Option<zbus::Result<Message>> {
    std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await
}
