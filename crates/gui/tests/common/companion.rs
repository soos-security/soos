//! A phone companion that keeps its lists in memory (GitHub #920): it answers `soos-remote passkeys`
//! and `soos-remote push` in the words of the real one.

#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    reason = "Shared test helper: each suite uses the parts it needs"
)]

use std::sync::Mutex;

use soos_gui::phone_link::Companion;
use soos_gui::phones::{linked, Phone};
use zeroize::Zeroizing;

/// What it holds.
#[derive(Default)]
pub struct Lists {
    /// Fingerprint, when, where, as `passkeys list` says them.
    pub passkeys: Vec<(&'static str, u64, &'static str)>,
    /// Host and when.
    pub devices: Vec<(&'static str, u64)>,
    /// What was asked for, `list` left out.
    pub changes: Vec<String>,
    /// Does not answer to anything.
    pub mute: bool,
    /// Says yes and removes nothing.
    pub stubborn: bool,
    /// Does not answer any more after its next removal.
    pub tired: bool,
}

/// See the module.
#[derive(Default)]
pub struct InMemory(pub Mutex<Lists>);

impl Companion for InMemory {
    fn run(&self, args: &[&str]) -> Option<Zeroizing<Vec<u8>>> {
        let mut lists = self.0.lock().unwrap();
        if lists.mute {
            return None;
        }
        if args.last() != Some(&"list") {
            lists.changes.push(args.join(" "));
            lists.mute = lists.tired;
        }
        let said = match args {
            ["passkeys", "list"] => {
                let mut said = "Configuration: /c\nPasskey store: /p\n".to_owned();
                if lists.passkeys.is_empty() {
                    said.push_str("No passkey registered.\n");
                }
                for (number, (print, since, place)) in (1..).zip(&lists.passkeys) {
                    said.push_str(&format!(
                        "{number}  kind=x  created_unix_s={since}  {place}  fingerprint={print}\n"
                    ));
                }
                said
            }
            ["push", "list"] if lists.devices.is_empty() => "No push subscription.\n".to_owned(),
            ["push", "list"] => (1..)
                .zip(&lists.devices)
                .map(|(number, (host, since))| format!("{number}  {host}  created {since}\n"))
                .collect(),
            [_, "remove", _] if lists.stubborn => "removed\n".to_owned(),
            ["passkeys", "remove", number] => {
                lists.passkeys.remove(number.parse::<usize>().unwrap() - 1);
                "Passkey removed.\n".to_owned()
            }
            ["push", "remove", number] => {
                lists.devices.remove(number.parse::<usize>().unwrap() - 1);
                "Push subscription removed.\n".to_owned()
            }
            ["sessions", "revoke-all"] => "asked\n".to_owned(),
            other => panic!("{other:?} is not for the app to run"),
        };
        Some(Zeroizing::new(said.into_bytes()))
    }
}

/// The phones of `passkeys`, read as the app reads them.
pub fn phones(passkeys: &[(&'static str, u64, &'static str)]) -> Vec<Phone> {
    let companion = InMemory::default();
    companion.0.lock().unwrap().passkeys = passkeys.to_vec();
    linked(&companion).unwrap()
}

/// A companion that says one thing.
pub struct Says(pub &'static str);

impl Companion for Says {
    fn run(&self, _: &[&str]) -> Option<Zeroizing<Vec<u8>>> {
        Some(Zeroizing::new(self.0.as_bytes().to_vec()))
    }
}
