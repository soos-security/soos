//! What a row of the page is made of, and how one value is written and shown.

use soos_protocol::types::lost_mode_contact_is_valid;

/// The settings of the PC, written by the administrator.
pub const DAEMON_FILE: &str = "/etc/soos/daemon.toml";
/// The settings of the phone companion, as they are named to the person.
pub const REMOTE_FILE: &str = "~/.config/soos/remote.toml";
/// The settings of the alarm lights, as they are named to the person.
pub const LIGHTS_FILE: &str = "~/.config/soos/lights.toml";

/// One of the eleven sections of the page.
#[derive(Debug)]
pub struct Section {
    /// Name in the list.
    pub title: &'static str,
    /// Sentence under the title.
    pub sentence: &'static str,
    /// Its groups, in order.
    pub groups: &'static [Group],
}

/// Rows drawn together under one title.
#[derive(Debug)]
pub struct Group {
    /// Title above the rows.
    pub title: &'static str,
    /// Its rows, in order.
    pub rows: &'static [Entry],
}

/// One row of the page.
#[derive(Debug)]
pub struct Entry {
    /// Stable name, never shown. A key of `daemon.toml` has the path of the key
    /// (`pipeline.thresholds.match_threshold`). The others begin with their place: `remote.` and
    /// `lights.` for the keys of those files, `lock-eyes.` and `app.` for the settings of the
    /// eyes and of this app, `flag.` for a file of `/etc/soos`, `unit.` for a service of the
    /// person; the rest with a plain word (`arrival`, `latch.lost-mode`, `about.version`).
    pub name: &'static str,
    /// Title of the row, see [`crate::Known::title`]. `{...}` stands for a word of this PC that
    /// the page puts there.
    pub title: &'static str,
    /// Sentence under the title, always visible, see [`crate::Known::sentence`].
    pub sentence: &'static str,
    /// The longer text that "More" opens, one paragraph each.
    pub more: &'static [&'static str],
    /// Mark beside the title.
    pub mark: Option<&'static str>,
    /// Who changes it, and when.
    pub kind: Kind,
    /// Where the value is stored.
    pub store: Store,
    /// How the value is written there.
    pub form: Form,
    /// What the person acts on.
    pub control: Control,
    /// The value of a PC where nobody changed it; `None` when there is none.
    pub default: Option<&'static Value>,
    /// Buttons of the row, beside or in place of its control.
    pub buttons: &'static [&'static str],
    /// The row is on the page only when this is so.
    pub only_with: Option<Fact>,
    /// What must be so for the row to work, the most telling first.
    pub needs: &'static [Need],
    /// The rows and keys written off when this one is turned off.
    pub also_off: &'static [&'static str],
    /// The one word with which `also_off` can stay, when "on" is not enough.
    pub stays_with: Option<&'static str>,
    /// Which value protects less.
    pub weaker: Weaker,
    /// What a change asks first.
    pub questions: &'static [Question],
    /// Lines to copy. The app never runs them.
    pub commands: &'static [Command],
    /// Other sentences of the row: when, then the words.
    pub notes: &'static [(&'static str, &'static str)],
    /// Words that find the row besides its title and its sentence.
    pub words: &'static str,
}

/// Who changes a row, and when. A row with [`Entry::commands`] also has something to copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The administrator; waits for Save.
    Administrator,
    /// The administrator, at once, with its own question.
    AdministratorNow,
    /// The person's own files and services, at once.
    Own,
    /// A command to copy: it needs a terminal, a touch or a PIN.
    Command,
    /// Information only.
    Information,
}

/// Where a value is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Store {
    /// [`DAEMON_FILE`].
    Daemon,
    /// [`REMOTE_FILE`].
    Remote,
    /// [`LIGHTS_FILE`].
    Lights,
    /// `lock-eyes.toml`, read and written by `soos-lock-eyes`.
    LockEyes,
    /// `lock-screen.toml`, read and written by `soos-lock-eyes`.
    LockScreen,
    /// `gui-preferences.json`, the file of this app.
    Preferences,
    /// This file of `/etc/soos`: while it is there, the row is off.
    Flag(&'static str),
    /// This unit of the person's own services.
    Unit(&'static str),
    /// Another place, in words.
    Elsewhere(&'static str),
    /// Nothing is stored.
    Nothing,
}

/// How a value is written in its file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// Not in a file of this catalogue.
    None,
    /// `true` or `false`.
    Bool,
    /// A switch written as a word.
    Words {
        /// The word when it is on.
        on: &'static str,
        /// The word when it is off.
        off: &'static str,
        /// How the owner of the file reads it.
        read: Reads,
    },
    /// A whole number of this unit.
    Number(Unit),
    /// One word of the choices, and how the owner of the file reads it.
    Word(Reads),
    /// A text of the person.
    Text,
    /// `auto`, or the path of a camera.
    Camera,
    /// `device_bound_actions`: a list with `unlock`, `camera`, both or neither.
    Actions,
}

/// How the owner of a file compares a word of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reads {
    /// Letter for letter.
    Exactly,
    /// Small and capital letters alike.
    AnyCase,
    /// The same, without the spaces around.
    Trimmed,
}

impl Reads {
    /// Whether `word` of the file means `other`.
    pub(crate) fn same(self, word: &str, other: &str) -> bool {
        match self {
            Self::Exactly => word == other,
            Self::AnyCase => word.eq_ignore_ascii_case(other),
            Self::Trimmed => word.trim().eq_ignore_ascii_case(other),
        }
    }
}

/// The fixed unit of a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    /// Milliseconds, shown in seconds: 300 is "0.3 s".
    MillisecondsInSeconds,
    /// Milliseconds: "2500 ms".
    Milliseconds,
    /// Seconds: "8 s".
    Seconds,
    /// Hours: "After 48 hours".
    Hours,
    /// Days: "7 days".
    Days,
    /// Degrees: "20 °".
    Degrees,
    /// Hundredths, written and shown with two decimals: 50 is "0.50".
    Hundredths,
    /// A bare number.
    Count,
}

/// What the person acts on.
#[derive(Debug, Clone, Copy)]
pub enum Control {
    /// On or off.
    Switch,
    /// Less, the value, more.
    Stepper(Range),
    /// A slider and its value.
    Slider(Range),
    /// Every choice side by side.
    Segments(&'static [Choice]),
    /// A list that opens.
    Menu(&'static [Choice]),
    /// One card for each choice, with its sentence.
    Cards(&'static [Choice]),
    /// A field that checks the text while it is typed.
    Field {
        /// Most characters.
        most: usize,
        /// Shown while the field is empty.
        hint: &'static str,
    },
    /// A number that is only shown.
    Shown(Range),
    /// Nothing but the text and the buttons.
    None,
}

/// The numbers that a row offers, both ends included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    /// Lowest number.
    pub least: i64,
    /// Highest number.
    pub most: i64,
    /// Distance between two numbers.
    pub step: i64,
}

impl Range {
    /// Whether `number` is one of the numbers offered.
    #[must_use]
    pub fn offers(self, number: i64) -> bool {
        (self.least..=self.most).contains(&number)
            && number
                .checked_sub(self.least)
                .and_then(|above| above.checked_rem(self.step))
                == Some(0)
    }

    /// The first number offered that is not below `number`, if there is one.
    #[must_use]
    pub fn at_least(self, number: i64) -> Option<i64> {
        let missing = number
            .checked_sub(self.least)?
            .max(0)
            .checked_rem_euclid(self.step)?;
        let up = if missing == 0 {
            0
        } else {
            self.step.checked_sub(missing)?
        };
        Some(number.max(self.least).checked_add(up)?).filter(|found| *found <= self.most)
    }
}

/// One choice of a row.
#[derive(Debug)]
pub struct Choice {
    /// The value it sets.
    pub value: Value,
    /// Its name.
    pub title: &'static str,
    /// Its sentence, on a card; empty elsewhere.
    pub sentence: &'static str,
    /// Other words of the file that mean the same.
    pub also: &'static [&'static str],
}

/// The value of a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// On or off.
    Switch(bool),
    /// A whole number in the unit of the row.
    Number(i64),
    /// One of the choices of the row.
    Word(&'static str),
    /// A text of the person, or a camera.
    Text(String),
    /// What the file holds and the page does not offer, as it is.
    Other(String),
}

/// What must be so for a row to work.
#[derive(Debug, Clone, Copy)]
pub struct Need {
    /// What must be so.
    pub on: Condition,
    /// Said on a row that is off, or in the list of what is missing.
    pub missing: &'static str,
    /// Said on a row that is on and cannot work.
    pub paused: &'static str,
    /// What cannot be chosen until then.
    pub blocks: Blocks,
    /// How to get it, when it takes a command.
    pub command: Option<&'static Command>,
}

/// What a need that is not met keeps the person from choosing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blocks {
    /// The whole row: it stays off.
    Row,
    /// These choices only, also while it is not known whether the need is met.
    Choices(&'static [&'static str]),
    /// Nothing: the row can be turned on before.
    Nothing,
}

/// Something that is so or not, or not known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Condition {
    /// This row or key is on.
    On(&'static str),
    /// This row or key is off.
    Off(&'static str),
    /// This row has one of these words.
    OneOf(&'static str, &'static [&'static str]),
    /// This row is off, or this is so.
    OffOr(&'static str, Fact),
    /// This is so.
    Fact(Fact),
}

/// What the page finds about this PC besides the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Fact {
    /// `soos-daemon` runs.
    ServiceRuns,
    /// GDM shows the login screen of this PC.
    GdmUsed,
    /// The PAM file of GDM calls soos.
    GdmCallsSoos,
    /// `manifest.toml` of the installed models lists the eye model.
    EyeModel,
    /// The ultrasonic sensing is calibrated and its own service is on.
    SonarReady,
    /// A phone is paired over Bluetooth.
    PhonePaired,
    /// The Bluetooth of this PC works.
    BluetoothWorks,
    /// The service holds a registered key that it can follow.
    KeyArmed,
    /// `soos-remote.service` is installed for this person.
    CompanionInstalled,
    /// `soos-remote.service` is not masked.
    CompanionAllowed,
    /// At least one phone is linked.
    PhoneLinked,
    /// A linked passkey never leaves its phone.
    PasskeyStaysOnPhone,
    /// This account reads the system journal.
    JournalReadable,
    /// The lock screen of this person is one that soos watches.
    LockScreenWatched,
    /// `soos-push-sender` runs.
    PushSender,
    /// The location service of the system allows soos.
    LocationAllowed,
    /// A key is registered for this account.
    KeyRegistered,
    /// The service may read FIDO2 keys (`50-soos-hwkey-fido2.conf`).
    KeyAccess,
    /// The service may read plain sticks (`50-soos-hwkey-stick.conf`).
    StickAccess,
    /// A login file asks for the PIN of the key.
    KeyLoginLine,
    /// The lock screen of this person can ring and flash for the alarm.
    AlarmOnLockScreen,
    /// The lock screen of this person can say that this PC is lost.
    SignOnLockScreen,
    /// NetworkManager runs.
    NetworkManager,
    /// The lock screen of this person is the one of GNOME or KDE.
    CardOnLockScreen,
    /// quickshell is installed.
    Quickshell,
}

/// Which of two values of a row protects less.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weaker {
    /// Neither: the row protects nothing by itself.
    Neither,
    /// On.
    On,
    /// Off.
    Off,
    /// The lower number.
    Lower,
    /// The higher number.
    Higher,
    /// The higher number, and 0, which means never.
    Later,
    /// These words protect from the most to the least; the words of one line protect against
    /// different things, so going from one to the other lowers a protection too.
    Order(&'static [&'static [&'static str]]),
}

/// What a change asks before it is carried out. "No" is the first answer.
#[derive(Debug, Clone, Copy)]
pub struct Question {
    /// The change that asks.
    pub when: When,
    /// Title of the question.
    pub title: &'static str,
    /// Who can then do what, and from where.
    pub text: &'static str,
}

/// The change that asks a question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// It turns the row on.
    TurnedOn,
    /// It turns the row off.
    TurnedOff,
    /// It turns the row off while this other row is on.
    TurnedOffWhile(&'static str),
    /// It sets a value that is on although this is not so.
    OnWithout(Fact),
}

/// Lines to copy.
#[derive(Debug, PartialEq, Eq)]
pub struct Command {
    /// `Some(true)` to turn the row on, `Some(false)` to turn it off, `None` at any time.
    pub turns: Option<bool>,
    /// What they do, or what to do with them.
    pub say: &'static str,
    /// The exact lines. `<...>` stands for what the person fills in.
    pub lines: &'static [&'static str],
}

impl Unit {
    /// `number` with its unit, as the page shows it.
    pub(crate) fn shown(self, number: i64) -> String {
        match self {
            Self::MillisecondsInSeconds => {
                let whole = number.unsigned_abs();
                let text = format!("{}{}.{:03}", sign(number), whole / 1000, whole % 1000);
                format!("{} s", text.trim_end_matches('0').trim_end_matches('.'))
            }
            Self::Milliseconds => format!("{number} ms"),
            Self::Seconds => format!("{number} s"),
            Self::Hours if number == 1 => "After 1 hour".to_owned(),
            Self::Hours => format!("After {number} hours"),
            Self::Days if number == 1 => "1 day".to_owned(),
            Self::Days => format!("{number} days"),
            Self::Degrees => format!("{number} °"),
            Self::Hundredths => hundredths(number),
            Self::Count => number.to_string(),
        }
    }
}

fn sign(number: i64) -> &'static str {
    if number < 0 {
        "-"
    } else {
        ""
    }
}

fn hundredths(number: i64) -> String {
    let whole = number.unsigned_abs();
    format!("{}{}.{:02}", sign(number), whole / 100, whole % 100)
}

/// `text` as a TOML string.
fn quoted(text: &str) -> String {
    toml::Value::String(text.to_owned()).to_string()
}

impl Entry {
    /// The path of the key in its file: the name without the name of the file.
    #[must_use]
    pub fn key(&self) -> &'static str {
        let place = match self.store {
            Store::Remote => "remote.",
            Store::Lights => "lights.",
            Store::LockEyes => "lock-eyes.",
            Store::LockScreen => "lock-screen.",
            Store::Preferences => "app.",
            _ => "",
        };
        self.name.strip_prefix(place).unwrap_or(self.name)
    }

    /// The choices of the row; none for a switch or a number.
    #[must_use]
    pub fn choices(&self) -> &'static [Choice] {
        match self.control {
            Control::Segments(list) | Control::Menu(list) | Control::Cards(list) => list,
            _ => &[],
        }
    }

    /// The numbers that the row offers. [`crate::Known::range`] narrows them with the other
    /// settings of this PC.
    #[must_use]
    pub fn range(&self) -> Option<Range> {
        match self.control {
            Control::Stepper(range) | Control::Slider(range) | Control::Shown(range) => Some(range),
            _ => None,
        }
    }

    /// Whether `value` turns the row on; `None` when the row is neither on nor off with it. A row
    /// whose first choice is "Never" is off with that choice and on with the others.
    #[must_use]
    pub fn is_on(&self, value: &Value) -> Option<bool> {
        match value {
            Value::Switch(on) => Some(*on),
            Value::Other(_) => None,
            _ => self
                .choices()
                .first()
                .filter(|first| first.title == "Never")
                .map(|never| *value != never.value),
        }
    }

    /// The value that turns the row off, when it has one.
    #[must_use]
    pub fn off(&self) -> Option<Value> {
        match self.control {
            Control::Switch => Some(Value::Switch(false)),
            _ => self
                .choices()
                .first()
                .filter(|first| first.title == "Never")
                .map(|never| never.value.clone()),
        }
    }

    /// Whether the page offers `value`.
    #[must_use]
    pub fn accepts(&self, value: &Value) -> bool {
        if self.choices().iter().any(|choice| choice.value == *value) {
            return true;
        }
        match (self.control, value) {
            (Control::Switch, Value::Switch(_)) => true,
            (Control::Stepper(range) | Control::Slider(range), Value::Number(number)) => {
                range.offers(*number)
            }
            // "Automatic" of the processor threads.
            (Control::Stepper(_), Value::Word(_)) => self.default == Some(value),
            (Control::Field { .. }, Value::Text(text)) => lost_mode_contact_is_valid(text),
            // The cameras of this PC follow "Automatic" in the list, by their stable link.
            (Control::Menu(_), Value::Text(path)) => {
                self.form == Form::Camera && path.starts_with("/dev/v4l/by-id/")
            }
            _ => false,
        }
    }

    /// `value` as it is written in the file, or `None` when the page never writes it: a value
    /// that it does not offer, or "Automatic" of the processor threads, which is a missing key.
    #[must_use]
    pub fn written(&self, value: &Value) -> Option<String> {
        if !self.accepts(value) {
            return None;
        }
        Some(match (self.form, value) {
            (Form::Bool, Value::Switch(on)) => on.to_string(),
            (Form::Words { on, off, .. }, Value::Switch(is_on)) => {
                quoted(if *is_on { on } else { off })
            }
            (Form::Number(Unit::Hundredths), Value::Number(number)) => hundredths(*number),
            (Form::Number(_), Value::Number(number)) => number.to_string(),
            (Form::Word(_) | Form::Camera, Value::Word(word)) => quoted(word),
            (Form::Camera | Form::Text, Value::Text(text)) => quoted(text),
            (Form::Actions, Value::Word("both")) => r#"["unlock", "camera"]"#.to_owned(),
            (Form::Actions, Value::Word("none")) => "[]".to_owned(),
            (Form::Actions, Value::Word(word)) => format!("[{}]", quoted(word)),
            _ => return None,
        })
    }

    /// `value` in words. [`crate::Known::shown`] adds what depends on the other settings.
    pub(crate) fn plainly(&self, value: &Value) -> String {
        if let Some(choice) = self.choices().iter().find(|c| c.value == *value) {
            return choice.title.to_owned();
        }
        match value {
            Value::Switch(true) => "On".to_owned(),
            Value::Switch(false) => "Off".to_owned(),
            Value::Number(number) => match self.form {
                Form::Number(unit) => unit.shown(*number),
                _ => number.to_string(),
            },
            // The only word without a choice: "Automatic" of the processor threads.
            Value::Word(_) => "Automatic".to_owned(),
            Value::Text(text) | Value::Other(text) => text.clone(),
        }
    }

    /// The words of the row for this case, when it has some.
    #[must_use]
    pub fn note(&self, when: &str) -> Option<&'static str> {
        self.notes
            .iter()
            .find(|(case, _)| *case == when)
            .map(|(_, words)| *words)
    }
}
