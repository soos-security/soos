//! PLE9–PLE11: the BlueZ GATT profile application of the LE-only proximity link (GitHub #917,
//! ADR 2026-12-24 "LE-Only Proximity Link Through a BlueZ GATT Profile"): the static dispatch
//! table answered for BlueZ only, and the bounded re-registration schedule.

mod dispatch {
    use soos_proximity::gatt_profile::{
        dispatch, Call, CallError, Reply, APP_ROOT_PATH, OBJECT_MANAGER_INTERFACE,
        PROFILE_INTERFACE, PROFILE_PATH, PROPERTIES_INTERFACE, UUIDS_PROPERTY,
    };

    fn call<'a>(
        path: &'a str,
        interface: &'a str,
        member: &'a str,
        arg0: &'a str,
        arg1: &'a str,
    ) -> Call<'a> {
        Call {
            path,
            interface,
            member,
            arg0,
            arg1,
        }
    }

    /// PLE9: the paths and interface are fixed and hold no device identity.
    #[test]
    fn test_ple9_paths_are_fixed() {
        assert_eq!(APP_ROOT_PATH, "/org/soos/gatt");
        assert_eq!(PROFILE_PATH, "/org/soos/gatt/profile0");
        assert!(PROFILE_PATH.starts_with(&format!("{APP_ROOT_PATH}/")));
        assert_eq!(PROFILE_INTERFACE, "org.bluez.GattProfile1");
        assert_eq!(UUIDS_PROPERTY, "UUIDs");
    }

    /// PLE9: every accepted call of BlueZ and its static answer.
    #[test]
    fn test_ple9_bluez_calls() {
        let rows = [
            (
                call(
                    APP_ROOT_PATH,
                    OBJECT_MANAGER_INTERFACE,
                    "GetManagedObjects",
                    "",
                    "",
                ),
                Reply::ManagedObjects,
            ),
            (
                call(
                    PROFILE_PATH,
                    PROPERTIES_INTERFACE,
                    "GetAll",
                    PROFILE_INTERFACE,
                    "",
                ),
                Reply::ProfileProperties,
            ),
            (
                call(
                    PROFILE_PATH,
                    PROPERTIES_INTERFACE,
                    "Get",
                    PROFILE_INTERFACE,
                    UUIDS_PROPERTY,
                ),
                Reply::ProfileUuids,
            ),
            (
                call(PROFILE_PATH, PROFILE_INTERFACE, "Release", "", ""),
                Reply::Released,
            ),
        ];
        for (c, expected) in rows {
            assert_eq!(dispatch(&c, true), expected, "{c:?}");
        }
    }

    /// PLE9: a sender other than the owner of `org.bluez` is refused for every call, the valid ones
    /// included.
    #[test]
    fn test_ple9_other_senders_are_refused() {
        for c in [
            call(
                APP_ROOT_PATH,
                OBJECT_MANAGER_INTERFACE,
                "GetManagedObjects",
                "",
                "",
            ),
            call(
                PROFILE_PATH,
                PROPERTIES_INTERFACE,
                "GetAll",
                PROFILE_INTERFACE,
                "",
            ),
            call(
                PROFILE_PATH,
                PROPERTIES_INTERFACE,
                "Get",
                PROFILE_INTERFACE,
                UUIDS_PROPERTY,
            ),
            call(PROFILE_PATH, PROFILE_INTERFACE, "Release", "", ""),
            call("/", "org.freedesktop.DBus.Peer", "Ping", "", ""),
        ] {
            assert_eq!(
                dispatch(&c, false),
                Reply::Error(CallError::AccessDenied),
                "{c:?}"
            );
        }
    }

    /// PLE9: anything else is a fixed error: unknown objects, interfaces, methods, properties, and
    /// every `Set` (read-only).
    #[test]
    fn test_ple9_everything_else_is_an_error() {
        let rows = [
            (
                call("/", OBJECT_MANAGER_INTERFACE, "GetManagedObjects", "", ""),
                CallError::UnknownObject,
            ),
            (
                call(
                    "/org/soos/gatt/profile1",
                    PROFILE_INTERFACE,
                    "Release",
                    "",
                    "",
                ),
                CallError::UnknownObject,
            ),
            (
                call(
                    "/org/soos/gattx",
                    OBJECT_MANAGER_INTERFACE,
                    "GetManagedObjects",
                    "",
                    "",
                ),
                CallError::UnknownObject,
            ),
            (
                call(APP_ROOT_PATH, OBJECT_MANAGER_INTERFACE, "Other", "", ""),
                CallError::UnknownMethod,
            ),
            (
                call(
                    APP_ROOT_PATH,
                    PROPERTIES_INTERFACE,
                    "GetAll",
                    PROFILE_INTERFACE,
                    "",
                ),
                CallError::UnknownInterface,
            ),
            (
                call(
                    APP_ROOT_PATH,
                    "org.freedesktop.DBus.Introspectable",
                    "Introspect",
                    "",
                    "",
                ),
                CallError::UnknownInterface,
            ),
            (
                call(APP_ROOT_PATH, "", "GetManagedObjects", "", ""),
                CallError::UnknownInterface,
            ),
            (
                call(
                    PROFILE_PATH,
                    OBJECT_MANAGER_INTERFACE,
                    "GetManagedObjects",
                    "",
                    "",
                ),
                CallError::UnknownInterface,
            ),
            (
                call(PROFILE_PATH, PROFILE_INTERFACE, "Connect", "", ""),
                CallError::UnknownMethod,
            ),
            (
                call(
                    PROFILE_PATH,
                    PROPERTIES_INTERFACE,
                    "Get",
                    PROFILE_INTERFACE,
                    "Other",
                ),
                CallError::UnknownProperty,
            ),
            (
                call(
                    PROFILE_PATH,
                    PROPERTIES_INTERFACE,
                    "Set",
                    PROFILE_INTERFACE,
                    UUIDS_PROPERTY,
                ),
                CallError::PropertyReadOnly,
            ),
            (
                call(
                    PROFILE_PATH,
                    PROPERTIES_INTERFACE,
                    "Get",
                    "org.bluez.Device1",
                    "Connected",
                ),
                CallError::UnknownInterface,
            ),
            (
                call(PROFILE_PATH, PROPERTIES_INTERFACE, "GetAll", "", ""),
                CallError::UnknownInterface,
            ),
            (
                call(
                    PROFILE_PATH,
                    PROPERTIES_INTERFACE,
                    "Set",
                    "org.bluez.Device1",
                    "Trusted",
                ),
                CallError::UnknownInterface,
            ),
            (
                call(
                    PROFILE_PATH,
                    PROPERTIES_INTERFACE,
                    "Watch",
                    PROFILE_INTERFACE,
                    "",
                ),
                CallError::UnknownMethod,
            ),
            (
                call(PROFILE_PATH, "org.freedesktop.DBus.Peer", "Ping", "", ""),
                CallError::UnknownInterface,
            ),
            (
                call(PROFILE_PATH, "", "Release", "", ""),
                CallError::UnknownInterface,
            ),
        ];
        for (c, expected) in rows {
            assert_eq!(dispatch(&c, true), Reply::Error(expected), "{c:?}");
        }
    }

    /// PLE9: the error names are the standard D-Bus ones.
    #[test]
    fn test_ple9_error_names() {
        for (error, name) in [
            (
                CallError::AccessDenied,
                "org.freedesktop.DBus.Error.AccessDenied",
            ),
            (
                CallError::UnknownObject,
                "org.freedesktop.DBus.Error.UnknownObject",
            ),
            (
                CallError::UnknownInterface,
                "org.freedesktop.DBus.Error.UnknownInterface",
            ),
            (
                CallError::UnknownMethod,
                "org.freedesktop.DBus.Error.UnknownMethod",
            ),
            (
                CallError::UnknownProperty,
                "org.freedesktop.DBus.Error.UnknownProperty",
            ),
            (
                CallError::PropertyReadOnly,
                "org.freedesktop.DBus.Error.PropertyReadOnly",
            ),
        ] {
            assert_eq!(error.name(), name);
        }
    }
}

mod registrar {
    use soos_proximity::gatt_profile::{
        Outcome, Registrar, RegistrarEvent, MAX_BACKOFF_MS, MIN_BACKOFF_MS, VERIFY_INTERVAL_MS,
    };

    /// PLE10: due at once; a success logs `Registered` once and verifies every 15 s; a later
    /// `AlreadyRegistered` logs nothing; a later fresh success means BlueZ had lost it.
    #[test]
    fn test_ple10_success_verify_and_reregister() {
        assert_eq!(VERIFY_INTERVAL_MS, 15_000);
        let mut r = Registrar::new();
        assert!(r.due(0) && !r.is_registered());
        assert_eq!(
            r.record(Outcome::Registered, 100),
            Some(RegistrarEvent::Registered)
        );
        assert!(r.is_registered());
        assert!(!r.due(100 + VERIFY_INTERVAL_MS - 1));
        assert!(r.due(100 + VERIFY_INTERVAL_MS));
        assert_eq!(r.record(Outcome::AlreadyRegistered, 15_100), None);
        assert_eq!(r.due_at(), 30_100);
        assert_eq!(
            r.record(Outcome::Registered, 30_100),
            Some(RegistrarEvent::Reregistered)
        );
        assert!(r.is_registered());
    }

    /// PLE10: failures log `Failing` once, success after them logs `Recovered`.
    #[test]
    fn test_ple10_failures_and_recovery() {
        let mut r = Registrar::new();
        assert_eq!(r.record(Outcome::Failed, 0), Some(RegistrarEvent::Failing));
        assert!(!r.is_registered());
        assert_eq!(r.record(Outcome::Failed, 1_000), None);
        assert_eq!(
            r.record(Outcome::AlreadyRegistered, 3_000),
            Some(RegistrarEvent::Recovered)
        );
        assert_eq!(r.record(Outcome::AlreadyRegistered, 18_000), None);
        assert_eq!(
            r.record(Outcome::Registered, 20_000),
            Some(RegistrarEvent::Reregistered)
        );
        assert_eq!(
            r.record(Outcome::Failed, 35_000),
            Some(RegistrarEvent::Failing)
        );
    }

    /// PLE11: the backoff after failures is 1, 2, 4, 8, 16, 32 s, then 60 s for every later attempt,
    /// and never shorter than 1 s: at most one call per due time.
    #[test]
    fn test_ple11_backoff_is_bounded() {
        assert_eq!(MIN_BACKOFF_MS, 1_000);
        assert_eq!(MAX_BACKOFF_MS, 60_000);
        let mut r = Registrar::new();
        let mut now = 0_u64;
        let mut delays = Vec::new();
        for _ in 0..12 {
            assert!(r.due(now));
            r.record(Outcome::Failed, now);
            let delay = r.due_at() - now;
            assert!(!r.due(now + delay - 1));
            delays.push(delay);
            now += delay;
        }
        assert_eq!(
            delays,
            [
                1_000, 2_000, 4_000, 8_000, 16_000, 32_000, 60_000, 60_000, 60_000, 60_000, 60_000,
                60_000
            ]
        );
    }

    /// PLE11: the clock never overflows the schedule.
    #[test]
    fn test_ple11_saturating_clock() {
        let mut r = Registrar::new();
        r.record(Outcome::Failed, u64::MAX - 10);
        assert_eq!(r.due_at(), u64::MAX);
        r.record(Outcome::Registered, u64::MAX);
        assert_eq!(r.due_at(), u64::MAX);
        for _ in 0..80 {
            r.record(Outcome::Failed, 0);
        }
        assert_eq!(r.due_at(), MAX_BACKOFF_MS);
    }

    /// PLE10: each event has one fixed log line naming no address, path or identity; only `Failing`
    /// is a warning.
    #[test]
    fn test_ple10_event_messages_are_fixed() {
        for event in [
            RegistrarEvent::Registered,
            RegistrarEvent::Reregistered,
            RegistrarEvent::Failing,
            RegistrarEvent::Recovered,
        ] {
            let text = event.message().to_lowercase();
            assert!(text.starts_with("proximity link: "));
            for banned in ["address", "path", "key", "device", "uuid", "{"] {
                assert!(!text.contains(banned), "{text}");
            }
            assert_eq!(event.is_warning(), event == RegistrarEvent::Failing);
        }
    }
}
