//! # soos-settings
//!
//! The catalogue of the Settings page of the desktop app (GitHub #920): every setting a person
//! can act on, with its words, its control, where it is stored, what it needs, what goes off with
//! it and whether a change lowers a protection. Its page is `Docs/SETTINGS_CRATE.md`.
//!
//! - [`SECTIONS`] is the closed list, in the order of the page; [`entry`] finds one by its stable
//!   name.
//! - [`read_daemon`], [`read_remote`] and [`read_lights`] read the text of a file that the caller
//!   read. What cannot be read is unknown, never a default.
//! - [`Known`] holds everything the page knows about this PC and answers from all of it together:
//!   the state of a row, what a change asks first, what is written with it.
//! - [`edit`] gives the text of a file of the person with other values, and nothing else moved.
//! - [`edit_daemon`] does the same for the file of the administrator, and [`encode`] is the list of
//!   changes that the app gives to `soos-admin`.
//! - [`search`] finds the rows of a text.
//!
//! Nothing here opens a file, looks at a clock, starts a process, draws or logs. Numbers are whole
//! numbers in the unit of their row, so a step and a comparison are exact.

#![forbid(unsafe_code)]

mod catalogue;
mod change;
mod edit;
mod known;
mod read;
mod request;
mod search;
mod sections;

pub use catalogue::{
    Blocks, Choice, Command, Condition, Control, Entry, Fact, Form, Group, Kind, Need, Question,
    Range, Reads, Section, Store, Unit, Value, Weaker, When, DAEMON_FILE, LIGHTS_FILE, REMOTE_FILE,
};
pub use change::{ByHand, Change, Offer};
pub use edit::{edit, edit_daemon, EditError};
pub use known::{Known, State, Values};
pub use read::{read_daemon, read_lights, read_remote, Account};
pub use request::{decode, encode, savable, Answer, Asked, MOST_BYTES};
pub use search::{search, Found};
pub use sections::{entries, entry, ARRIVAL_FLAG, SECTIONS};
