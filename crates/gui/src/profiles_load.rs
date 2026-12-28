//! When soos-gui lists the enrolled profiles (GitHub #553, GUI-08, part A).
//!
//! In Polkit mode listing the profiles runs `pkexec soos-enroll list`, which shows an
//! administrator password dialog. The GUI never does it by itself, neither at start-up nor when
//! the Profiles page opens: only a click on "Show profiles" or "Refresh" asks, so soos-gui does
//! not train users to type the administrator password into a generic root prompt.
//!
//! Pure state, no I/O.

use crate::enrollment_target::replacement_needs_confirmation;

/// Tracks the password question of the last click, and whether a list was received.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProfilesLoadGate {
    /// The question of the last click is still open.
    asking: bool,
    /// A list was received at least once (Polkit answer or local store).
    listed: bool,
}

impl ProfilesLoadGate {
    /// Nothing asked and nothing listed: the state at start-up.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            asking: false,
            listed: false,
        }
    }

    /// Whether the list must be asked for now: once for each click, never without one, and never
    /// while the question of an earlier click is open. An open page is not a click.
    pub fn take_first_open(&mut self, clicked: bool) -> bool {
        let asks = clicked && !self.asking;
        self.asking |= asks;
        asks
    }

    /// Records that no question is open: it was answered, or its window was closed. It does not
    /// come back by itself; the next click asks again.
    pub fn note_answered(&mut self) {
        self.asking = false;
    }

    /// Records that a profile list was received.
    pub fn note_listed(&mut self) {
        self.listed = true;
    }

    /// Whether a profile list was received at least once.
    #[must_use]
    pub const fn is_listed(&self) -> bool {
        self.listed
    }
}

/// Whether a guided-enrollment Save for `target_uid` must first ask for confirmation.
///
/// With a known list (`Some`) this is the GitHub #547 rule: only a listed UID needs the second,
/// explicit click. With no list yet (`None`, Polkit mode before "Show profiles" was clicked)
/// the target may already have a template, so the first Save always warns and the second click
/// for the same UID proceeds; no extra Polkit prompt is needed to decide.
#[must_use]
pub fn save_needs_confirmation(
    target_uid: u32,
    enrolled: Option<&[u32]>,
    confirmed: Option<u32>,
) -> bool {
    match enrolled {
        Some(enrolled) => replacement_needs_confirmation(target_uid, enrolled, confirmed),
        None => confirmed != Some(target_uid),
    }
}
