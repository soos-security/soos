//! When soos-gui lists the enrolled profiles (GitHub #553, GUI-08, part A).
//!
//! In Polkit mode listing the profiles runs `pkexec soos-enroll list`, which shows an
//! administrator password dialog. The GUI never does it at start-up: the list is requested the
//! first time the Profiles tab is opened (or by an explicit Refresh), so opening soos-gui does
//! not train users to type the administrator password into a generic root prompt.
//!
//! Pure state, no I/O: the app calls [`ProfilesLoadGate::take_first_open`] once per frame.

use crate::enrollment_target::replacement_needs_confirmation;

/// Tracks whether the profile list was requested or received.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProfilesLoadGate {
    /// A load was already submitted (first open, Refresh button, after an enrollment).
    requested: bool,
    /// A list was received at least once (Polkit answer or local store).
    listed: bool,
}

impl ProfilesLoadGate {
    /// Nothing requested and nothing listed: the state at start-up.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            requested: false,
            listed: false,
        }
    }

    /// Returns `true` exactly once: on the first frame the Profiles tab is shown while no
    /// load was requested and no list is known. Later frames never re-submit, so a dismissed
    /// Polkit dialog is not shown again on its own (the Refresh button stays available).
    pub fn take_first_open(&mut self, profiles_tab_shown: bool) -> bool {
        if !profiles_tab_shown || self.requested || self.listed {
            return false;
        }
        self.requested = true;
        true
    }

    /// Records that a load was submitted by any path.
    pub fn note_requested(&mut self) {
        self.requested = true;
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
/// explicit click. With no list yet (`None`, Polkit mode before the Profiles tab was opened)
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
