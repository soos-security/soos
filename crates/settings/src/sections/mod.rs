//! The eleven sections of the page, one file each, and the keys that have no row.

mod about;
mod advanced;
mod alerts;
mod auto_lock;
mod camera;
mod key;
mod lock_screen;
mod needs;
mod phone;
mod protection;
mod this_app;
mod unlocking;

use crate::catalogue::{
    Choice, Control, Entry, Form, Kind, Range, Section, Store, Unit, Value, Weaker,
};

pub use unlocking::ARRIVAL_FLAG;

/// Every row of the page, in its order.
pub static SECTIONS: [Section; 11] = [
    unlocking::SECTION,
    auto_lock::SECTION,
    phone::SECTION,
    alerts::SECTION,
    key::SECTION,
    protection::SECTION,
    camera::SECTION,
    lock_screen::SECTION,
    this_app::SECTION,
    advanced::SECTION,
    about::SECTION,
];

/// Keys without a row, which rows depend on. Their title is said when they go off with a row.
pub(crate) static KEYS: [Entry; 10] = [
    Entry {
        name: ARRIVAL_FLAG,
        title: "Unlock when I arrive, on this PC",
        store: Store::Flag(unlocking::ARRIVAL_FLAG_FILE),
        control: Control::Switch,
        default: ON,
        ..ROW
    },
    Entry {
        name: "presence.enabled",
        title: "Unlock when I arrive, in the settings of the service",
        store: Store::Daemon,
        form: Form::Bool,
        control: Control::Switch,
        default: ON,
        ..ROW
    },
    Entry {
        name: "account.arrival",
        title: "Unlock when I arrive, for this account",
        store: Store::Elsewhere("the choice of this account, soos-enroll presence"),
        control: Control::Switch,
        ..ROW
    },
    Entry {
        name: "preview.remote_view",
        title: "Camera view from the phone, in the settings of the service",
        store: Store::Daemon,
        form: Form::Bool,
        control: Control::Switch,
        weaker: Weaker::On,
        default: OFF,
        ..ROW
    },
    Entry {
        name: "pipeline.rate_limit.window_duration_secs",
        store: Store::Daemon,
        form: Form::Number(Unit::Seconds),
        default: Some(&Value::Number(60)),
        ..ROW
    },
    Entry {
        name: "pipeline.face_backoff.max_cooldown_secs",
        store: Store::Daemon,
        form: Form::Number(Unit::Seconds),
        default: Some(&Value::Number(900)),
        ..ROW
    },
    Entry {
        name: "peer_limits.reserved_root_connections",
        store: Store::Daemon,
        form: Form::Number(Unit::Count),
        default: Some(&Value::Number(2)),
        ..ROW
    },
    Entry {
        name: "remote.intruder_alarm",
        title: "Intruder alarm",
        kind: Kind::Own,
        store: Store::Remote,
        form: Form::Bool,
        control: Control::Switch,
        default: OFF,
        weaker: Weaker::Off,
        ..ROW
    },
    Entry {
        name: "remote.intruder_alarm_threshold",
        kind: Kind::Own,
        store: Store::Remote,
        form: Form::Number(Unit::Count),
        default: Some(&Value::Number(3)),
        ..ROW
    },
    Entry {
        // `on` when the key is there; `read_remote` never gives its text away.
        name: "remote.rp_id",
        control: Control::Switch,
        ..ROW
    },
];

/// Every row of the page, in its order.
pub fn entries() -> impl Iterator<Item = &'static Entry> {
    SECTIONS
        .iter()
        .flat_map(|section| section.groups)
        .flat_map(|group| group.rows)
}

/// The row of this stable name, or the key without a row that a row depends on.
#[must_use]
pub fn entry(name: &str) -> Option<&'static Entry> {
    entries().chain(&KEYS).find(|entry| entry.name == name)
}

/// What a row says when it says nothing of it.
const ROW: Entry = Entry {
    name: "",
    title: "",
    sentence: "",
    more: &[],
    mark: None,
    kind: Kind::Administrator,
    store: Store::Nothing,
    form: Form::None,
    control: Control::None,
    default: None,
    buttons: &[],
    only_with: None,
    needs: &[],
    also_off: &[],
    stays_with: None,
    weaker: Weaker::Neither,
    questions: &[],
    commands: &[],
    notes: &[],
    words: "",
};

/// Said before anything that flashes is turned on.
const FLASHING: &str = "When the alarm goes off, the lights and some lock screens flash red \
     quickly. This can be dangerous for people sensitive to flashing light.";

const ON: Option<&Value> = Some(&Value::Switch(true));
const OFF: Option<&Value> = Some(&Value::Switch(false));

const fn word(word: &'static str, title: &'static str) -> Choice {
    Choice {
        value: Value::Word(word),
        title,
        sentence: "",
        also: &[],
    }
}

const fn number(number: i64, title: &'static str) -> Choice {
    Choice {
        value: Value::Number(number),
        title,
        sentence: "",
        also: &[],
    }
}

const fn range(least: i64, most: i64, step: i64) -> Range {
    Range { least, most, step }
}
