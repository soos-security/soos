//! BlueZ GATT profile application of the LE-only proximity link (GitHub #917; ADR 2026-12-24
//! "LE-Only Proximity Link Through a BlueZ GATT Profile"; `Docs/PROXIMITY_CRATE.md` "GATT profile
//! application").
//!
//! While tap unlock runs, the root daemon registers one application with BlueZ
//! (`org.bluez.GattManager1.RegisterApplication`): an `org.freedesktop.DBus.ObjectManager` root at
//! [`APP_ROOT_PATH`] whose only child is one `org.bluez.GattProfile1` object at [`PROFILE_PATH`]
//! listing the soos proximity service UUID ([`crate::PROXIMITY_SERVICE_UUID`]). BlueZ then marks
//! the bonded phone for kernel auto-connect, which is LE only, so the daemon never calls
//! `org.bluez.Device1.Connect` (that call brings up the classic profiles of a dual-mode phone).
//!
//! - [`dispatch`]: the static answer to every method call the two objects may receive. BlueZ
//!   calls `ObjectManager.GetManagedObjects` on the root when the application registers
//!   (`gdbus/client.c`) and may call `Properties.Get` / `GetAll` on the profile; its
//!   `GattProfile1.Release` is refused by the stock bus policy. Every answer is a constant. Only
//!   the sender that owns `org.bluez` is answered; everyone else is refused.
//! - [`Registrar`]: the bounded re-registration schedule. BlueZ forgets the application when
//!   `bluetoothd` restarts or the adapter goes away and tells nobody. A second
//!   `RegisterApplication` from the same sender and path is answered `AlreadyExists` with no other
//!   effect, so the daemon registers again every [`VERIFY_INTERVAL_MS`]: `AlreadyExists` means
//!   still registered, success means BlueZ had lost it and has it again. After a failure the next
//!   attempt waits 1, 2, 4, 8, 16, 32 s, then [`MAX_BACKOFF_MS`] for every later one.
//!
//! No I/O, no clock (the caller passes monotonic milliseconds), no logging: the bus encoding stays
//! in the daemon's thin adapter.

/// Object path of the application root (`org.freedesktop.DBus.ObjectManager`).
pub const APP_ROOT_PATH: &str = "/org/soos/gatt";
/// Object path of the one profile object (`org.bluez.GattProfile1`), a child of the root.
pub const PROFILE_PATH: &str = "/org/soos/gatt/profile0";
/// The one interface of the profile object.
pub const PROFILE_INTERFACE: &str = "org.bluez.GattProfile1";
/// The read-only property of the profile object: the remote service UUIDs BlueZ auto-connects.
pub const UUIDS_PROPERTY: &str = "UUIDs";
/// Standard object manager interface.
pub const OBJECT_MANAGER_INTERFACE: &str = "org.freedesktop.DBus.ObjectManager";
/// Standard properties interface.
pub const PROPERTIES_INTERFACE: &str = "org.freedesktop.DBus.Properties";
/// BlueZ error of a second `RegisterApplication` from the same sender and path: still registered.
pub const ALREADY_EXISTS_ERROR: &str = "org.bluez.Error.AlreadyExists";

/// One incoming method call, as read from the message header and its first string argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Call<'a> {
    /// Object path of the call.
    pub path: &'a str,
    /// Interface of the call (empty when the header has none).
    pub interface: &'a str,
    /// Method name.
    pub member: &'a str,
    /// First string argument (`Properties` interface name), empty when there is none.
    pub arg0: &'a str,
    /// Second string argument (`Properties.Get` property name), empty when there is none.
    pub arg1: &'a str,
}

/// The fixed errors of the dispatch table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallError {
    /// The sender does not own `org.bluez`.
    AccessDenied,
    /// No exported object at this path.
    UnknownObject,
    /// The object does not implement this interface.
    UnknownInterface,
    /// The interface has no such method.
    UnknownMethod,
    /// No such property.
    UnknownProperty,
    /// Every property is read-only.
    PropertyReadOnly,
}

impl CallError {
    /// The D-Bus error name sent back.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::AccessDenied => "org.freedesktop.DBus.Error.AccessDenied",
            Self::UnknownObject => "org.freedesktop.DBus.Error.UnknownObject",
            Self::UnknownInterface => "org.freedesktop.DBus.Error.UnknownInterface",
            Self::UnknownMethod => "org.freedesktop.DBus.Error.UnknownMethod",
            Self::UnknownProperty => "org.freedesktop.DBus.Error.UnknownProperty",
            Self::PropertyReadOnly => "org.freedesktop.DBus.Error.PropertyReadOnly",
        }
    }
}

/// What the adapter sends back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    /// `a{oa{sa{sv}}}`: [`PROFILE_PATH`] → `org.bluez.GattProfile1` → `UUIDs` = the service UUIDs.
    ManagedObjects,
    /// `a{sv}`: `UUIDs` = the service UUIDs.
    ProfileProperties,
    /// `v`: the service UUIDs (`as`).
    ProfileUuids,
    /// Empty return (`GattProfile1.Release`: nothing to free; the stock bus policy refuses that
    /// call anyway, and the periodic re-registration covers a lost application).
    Released,
    /// An error with a fixed name and no text.
    Error(CallError),
}

/// The answer to `call`; `sender_is_bluez` is true only when the sender's unique name is the
/// current owner of `org.bluez`.
#[must_use]
pub fn dispatch(call: &Call<'_>, sender_is_bluez: bool) -> Reply {
    if !sender_is_bluez {
        return Reply::Error(CallError::AccessDenied);
    }
    match call.path {
        APP_ROOT_PATH => match (call.interface, call.member) {
            (OBJECT_MANAGER_INTERFACE, "GetManagedObjects") => Reply::ManagedObjects,
            (OBJECT_MANAGER_INTERFACE, _) => Reply::Error(CallError::UnknownMethod),
            _ => Reply::Error(CallError::UnknownInterface),
        },
        PROFILE_PATH => match (call.interface, call.member) {
            (PROFILE_INTERFACE, "Release") => Reply::Released,
            (PROFILE_INTERFACE, _) => Reply::Error(CallError::UnknownMethod),
            (PROPERTIES_INTERFACE, "GetAll") if call.arg0 == PROFILE_INTERFACE => {
                Reply::ProfileProperties
            }
            (PROPERTIES_INTERFACE, "Get") if call.arg0 == PROFILE_INTERFACE => {
                if call.arg1 == UUIDS_PROPERTY {
                    Reply::ProfileUuids
                } else {
                    Reply::Error(CallError::UnknownProperty)
                }
            }
            (PROPERTIES_INTERFACE, "Set") if call.arg0 == PROFILE_INTERFACE => {
                Reply::Error(CallError::PropertyReadOnly)
            }
            (PROPERTIES_INTERFACE, "Get" | "GetAll" | "Set") => {
                Reply::Error(CallError::UnknownInterface)
            }
            (PROPERTIES_INTERFACE, _) => Reply::Error(CallError::UnknownMethod),
            _ => Reply::Error(CallError::UnknownInterface),
        },
        _ => Reply::Error(CallError::UnknownObject),
    }
}

/// Delay between two checks while registered.
pub const VERIFY_INTERVAL_MS: u64 = 15_000;
/// First delay after a failure.
pub const MIN_BACKOFF_MS: u64 = 1_000;
/// Longest delay after failures (one attempt per minute at most).
pub const MAX_BACKOFF_MS: u64 = 60_000;
/// Doublings before the cap (1 s << 5 = 32 s; the next step is the cap).
const MAX_DOUBLINGS: u32 = 5;

/// The result of one `RegisterApplication` call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// BlueZ accepted a new registration.
    Registered,
    /// BlueZ answered `org.bluez.Error.AlreadyExists`: the application is still registered.
    AlreadyRegistered,
    /// Any other error, a timeout, or no BlueZ on the bus.
    Failed,
}

/// A change worth one log line (fixed text in the adapter).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegistrarEvent {
    /// First successful registration.
    Registered,
    /// BlueZ had lost the registration (restart, adapter replugged) and has it again.
    Reregistered,
    /// The first failure after a success, or since the start.
    Failing,
    /// A success after failures.
    Recovered,
}

impl RegistrarEvent {
    /// The fixed log line of the event (no address, path or identity).
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::Registered => {
                "Proximity link: GATT profile registered with BlueZ (LE auto-connect)"
            }
            Self::Reregistered => {
                "Proximity link: BlueZ had dropped the GATT profile; registered again"
            }
            Self::Failing => {
                "Proximity link: GATT profile registration failed; retrying with backoff"
            }
            Self::Recovered => "Proximity link: GATT profile registration recovered",
        }
    }

    /// `true` for the event logged as a warning.
    #[must_use]
    pub const fn is_warning(self) -> bool {
        matches!(self, Self::Failing)
    }
}

/// The re-registration state machine; times are monotonic milliseconds from the caller.
#[derive(Debug, Clone, Default)]
pub struct Registrar {
    registered: bool,
    ever_registered: bool,
    failures: u32,
    due_at: u64,
}

impl Registrar {
    /// A registrar due at once.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            registered: false,
            ever_registered: false,
            failures: 0,
            due_at: 0,
        }
    }

    /// `true` when one `RegisterApplication` should be sent at `now`.
    #[must_use]
    pub const fn due(&self, now: u64) -> bool {
        now >= self.due_at
    }

    /// `true` while the last call left the application registered.
    #[must_use]
    pub const fn is_registered(&self) -> bool {
        self.registered
    }

    /// The next due time.
    #[must_use]
    pub const fn due_at(&self) -> u64 {
        self.due_at
    }

    /// Records the outcome of the call sent at `now`; returns the event to log, if any.
    pub fn record(&mut self, outcome: Outcome, now: u64) -> Option<RegistrarEvent> {
        match outcome {
            Outcome::Registered | Outcome::AlreadyRegistered => {
                let event = if self.failures > 0 {
                    Some(RegistrarEvent::Recovered)
                } else if !self.ever_registered {
                    Some(RegistrarEvent::Registered)
                } else if outcome == Outcome::Registered {
                    Some(RegistrarEvent::Reregistered)
                } else {
                    None
                };
                self.registered = true;
                self.ever_registered = true;
                self.failures = 0;
                self.due_at = now.saturating_add(VERIFY_INTERVAL_MS);
                event
            }
            Outcome::Failed => {
                let first = self.failures == 0;
                let delay = if self.failures > MAX_DOUBLINGS {
                    MAX_BACKOFF_MS
                } else {
                    MIN_BACKOFF_MS
                        .checked_shl(self.failures)
                        .map_or(MAX_BACKOFF_MS, |delay| delay.min(MAX_BACKOFF_MS))
                };
                self.failures = self.failures.saturating_add(1);
                self.registered = false;
                self.due_at = now.saturating_add(delay);
                first.then_some(RegistrarEvent::Failing)
            }
        }
    }
}
