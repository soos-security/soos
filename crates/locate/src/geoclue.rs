//! GeoClue2 adapter on the pinned system bus (GitHub #679, owner decision of 2026-12-12: GeoClue
//! with the distribution's default provider).
//!
//! One fix is one short session: a new connection to [`SYSTEM_BUS_ADDRESS`] (never an
//! environment-derived bus), `Manager.CreateClient`, the `DesktopId` and
//! `RequestedAccuracyLevel` properties, `Client.Start`, a poll of the `Location` property every
//! [`POLL_INTERVAL_MS`], one `Properties.GetAll` of the location object, a best-effort
//! `Client.Stop`, and the connection is dropped. The connection registers no object server, no
//! well-known name and no signal match; every call is bounded by [`CALL_TIMEOUT_MS`]; the whole
//! fix is bounded by the caller's deadline ([`crate::locate_within`]) and by [`MAX_POLLS`].
//! [`GeoClueSource::new`] performs no I/O: with `locate = "off"` it is never even built.
//!
//! GeoClue decides with its own configuration whether this program may ask: it must be allowed
//! in `/etc/geoclue/geoclue.conf` (or `conf.d`) under the desktop id [`DESKTOP_ID`], or a
//! GeoClue agent of the owner's session must allow it. What the provider learns is stated in
//! `Docs/REMOTE_COMPANION.md` section 2p. Nothing here logs or writes a file.

use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::time::Duration;

use zbus::{OwnedObjectPath, OwnedVariant, Variant};

use crate::{Fix, FixFuture, LocateError, PositionSource, SYSTEM_BUS_ADDRESS};

/// GeoClue bus name.
const GEOCLUE_DESTINATION: &str = "org.freedesktop.GeoClue2";
/// GeoClue manager object.
const MANAGER_PATH: &str = "/org/freedesktop/GeoClue2/Manager";
/// GeoClue manager interface.
const MANAGER_IFACE: &str = "org.freedesktop.GeoClue2.Manager";
/// GeoClue client interface.
const CLIENT_IFACE: &str = "org.freedesktop.GeoClue2.Client";
/// GeoClue location interface.
const LOCATION_IFACE: &str = "org.freedesktop.GeoClue2.Location";
/// Standard properties interface.
const PROPERTIES_IFACE: &str = "org.freedesktop.DBus.Properties";

/// The desktop id GeoClue authorizes (the `[soos-remote]` section of its configuration).
pub const DESKTOP_ID: &str = "soos-remote";
/// `GCLUE_ACCURACY_LEVEL_EXACT`: every source GeoClue has (Wi-Fi, and GPS when present).
pub const ACCURACY_LEVEL_EXACT: u32 = 8;
/// Bound of one D-Bus call.
pub const CALL_TIMEOUT_MS: u64 = 3_000;
/// Interval between two reads of the `Location` property.
pub const POLL_INTERVAL_MS: u64 = 250;
/// Upper bound of the `Location` reads of one fix (60 × 250 ms = 15 s), so the adapter ends on
/// its own even without the caller's deadline.
pub const MAX_POLLS: u32 = 60;
/// Bound of the queue of unsolicited messages held by the connection.
const MAX_QUEUED_MESSAGES: NonZeroUsize = match NonZeroUsize::new(16) {
    Some(n) => n,
    None => NonZeroUsize::MIN,
};
/// D-Bus error names meaning "GeoClue refused this program".
const DENIED_ERRORS: [&str; 2] = [
    "org.freedesktop.DBus.Error.AccessDenied",
    "org.freedesktop.DBus.Error.AuthFailed",
];

/// Production source: GeoClue2 on the pinned system bus.
#[derive(Debug, Default)]
pub struct GeoClueSource;

impl GeoClueSource {
    /// Creates the source; performs no I/O.
    #[must_use]
    pub fn new() -> Self {
        Self
    }

    /// The bus address every fix connects to.
    #[must_use]
    pub fn address(&self) -> &'static str {
        SYSTEM_BUS_ADDRESS
    }
}

impl PositionSource for GeoClueSource {
    fn fix(&self) -> FixFuture<'_> {
        Box::pin(one_fix())
    }
}

/// The D-Bus error name of a failed call when the peer answered with an error reply, `None` for
/// every other failure (zbus 6 reports a standard `org.freedesktop.DBus.Error.*` reply as
/// [`zbus::Error::FDO`] and any other as [`zbus::Error::MethodError`]).
fn method_error_name(error: &zbus::Error) -> Option<String> {
    match error {
        zbus::Error::MethodError(name, _, _) => Some(name.as_str().to_string()),
        zbus::Error::FDO(fdo) if !matches!(**fdo, zbus::fdo::Error::ZBus(_)) => {
            Some(zbus::DBusError::name(&**fdo).as_str().to_string())
        }
        _ => None,
    }
}

/// Maps a call failure: an access refusal is [`LocateError::Denied`], everything else (no
/// service, a transport failure, a timeout) is [`LocateError::Unavailable`].
fn call_error(error: &zbus::Error) -> LocateError {
    match method_error_name(error) {
        Some(name) if DENIED_ERRORS.contains(&name.as_str()) => LocateError::Denied,
        _ => LocateError::Unavailable,
    }
}

/// One bounded method call to GeoClue.
async fn call<B>(
    connection: &zbus::Connection,
    path: &str,
    interface: &str,
    method: &'static str,
    body: &B,
) -> Result<zbus::Message, LocateError>
where
    B: serde::Serialize + zbus::DynamicType + Sync,
{
    match tokio::time::timeout(
        Duration::from_millis(CALL_TIMEOUT_MS),
        connection.call_method(
            Some(GEOCLUE_DESTINATION),
            path,
            Some(interface),
            method,
            body,
        ),
    )
    .await
    {
        Ok(Ok(message)) => Ok(message),
        Ok(Err(error)) => Err(call_error(&error)),
        Err(_) => Err(LocateError::Unavailable),
    }
}

/// A new connection to the pinned system bus, calls bounded by [`CALL_TIMEOUT_MS`].
async fn connect() -> Result<zbus::Connection, LocateError> {
    let builder = zbus::connection::Builder::address(SYSTEM_BUS_ADDRESS)
        .method_timeout(Duration::from_millis(CALL_TIMEOUT_MS))
        .max_queued(MAX_QUEUED_MESSAGES);
    match tokio::time::timeout(Duration::from_millis(CALL_TIMEOUT_MS), builder.build()).await {
        Ok(Ok(connection)) => Ok(connection),
        _ => Err(LocateError::Unavailable),
    }
}

/// One fix: see the module documentation for the sequence.
async fn one_fix() -> Result<Fix, LocateError> {
    let connection = connect().await?;
    let created = call(
        &connection,
        MANAGER_PATH,
        MANAGER_IFACE,
        "CreateClient",
        &(),
    )
    .await?;
    let client: OwnedObjectPath = created
        .body()
        .deserialize()
        .map_err(|_| LocateError::Unavailable)?;
    let client = client.as_str().to_string();
    set_property(&connection, &client, "DesktopId", Variant::from(DESKTOP_ID)).await?;
    set_property(
        &connection,
        &client,
        "RequestedAccuracyLevel",
        Variant::from(ACCURACY_LEVEL_EXACT),
    )
    .await?;
    call(&connection, &client, CLIENT_IFACE, "Start", &()).await?;
    let result = poll_location(&connection, &client).await;
    // Best effort: GeoClue also drops the client when this connection closes.
    let _ = call(&connection, &client, CLIENT_IFACE, "Stop", &()).await;
    drop(connection);
    result
}

/// `Properties.Set(Client, name, value)` on the client object.
async fn set_property(
    connection: &zbus::Connection,
    client: &str,
    name: &str,
    value: Variant<'_>,
) -> Result<(), LocateError> {
    call(
        connection,
        client,
        PROPERTIES_IFACE,
        "Set",
        &(CLIENT_IFACE, name, value),
    )
    .await
    .map(|_| ())
}

/// Reads the client's `Location` property until it names a location object (not `/`), then
/// reads that object. More than [`MAX_POLLS`] empty reads is [`LocateError::Timeout`].
async fn poll_location(connection: &zbus::Connection, client: &str) -> Result<Fix, LocateError> {
    for _ in 0..MAX_POLLS {
        let reply = call(
            connection,
            client,
            PROPERTIES_IFACE,
            "Get",
            &(CLIENT_IFACE, "Location"),
        )
        .await?;
        let value: OwnedVariant = reply.body().deserialize().map_err(|_| LocateError::NoFix)?;
        let path = OwnedObjectPath::try_from(value).map_err(|_| LocateError::NoFix)?;
        if path.as_str() != "/" {
            return read_location(connection, path.as_str()).await;
        }
        tokio::time::sleep(Duration::from_millis(POLL_INTERVAL_MS)).await;
    }
    Err(LocateError::Timeout)
}

/// `Properties.GetAll(Location)` of one location object, checked into a [`Fix`].
async fn read_location(connection: &zbus::Connection, path: &str) -> Result<Fix, LocateError> {
    let reply = call(
        connection,
        path,
        PROPERTIES_IFACE,
        "GetAll",
        &(LOCATION_IFACE,),
    )
    .await?;
    let properties: HashMap<String, OwnedVariant> =
        reply.body().deserialize().map_err(|_| LocateError::NoFix)?;
    fix_from_properties(properties)
}

/// The fix of a location object's properties: `Latitude`, `Longitude` and `Accuracy` (doubles)
/// and `Timestamp` (`(tt)`, seconds and microseconds). A missing or mistyped property, or a
/// value out of range, is [`LocateError::NoFix`].
///
/// # Errors
///
/// [`LocateError::NoFix`].
pub fn fix_from_properties(
    mut properties: HashMap<String, OwnedVariant>,
) -> Result<Fix, LocateError> {
    let mut double = |name: &str| -> Result<f64, LocateError> {
        properties
            .remove(name)
            .and_then(|value| f64::try_from(value).ok())
            .ok_or(LocateError::NoFix)
    };
    let latitude = double("Latitude")?;
    let longitude = double("Longitude")?;
    let accuracy = double("Accuracy")?;
    let (seconds, _micros): (u64, u64) = properties
        .remove("Timestamp")
        .and_then(|value| <(u64, u64)>::try_from(value).ok())
        .ok_or(LocateError::NoFix)?;
    Fix::new(latitude, longitude, accuracy, seconds)
}
