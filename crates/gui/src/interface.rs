//! The interface of the soos app: the window approved by the owner (`Docs/UI_DESIGN.md`).
//!
//! Each file draws and nothing else: it receives readings and states, and returns what the person
//! asked for as an [`Ask`]. [`crate::app`] holds the state and carries the requests out.

pub mod camera;
pub mod controls;
pub mod dialogs;
pub mod enrollment;
pub mod feed;
pub mod glass;
pub mod grid;
pub mod head;
pub mod icons;
pub mod live;
pub mod phone;
pub mod profiles;
pub mod settings;
pub mod shell;
pub mod stage;
pub mod tour;

use crate::app::AppTab;
use crate::phones::{PhoneChange, Print};
use crate::preferences::Preferences;

/// What the person asked for. A page never does it itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Open a page.
    Open(AppTab),
    /// Pause the service, behind the administrator prompt.
    Pause,
    /// Resume the service, behind the administrator prompt.
    Resume,
    /// Close the notice of the action that failed.
    CloseFailure,
    /// Disarm the alarm that went off.
    Disarm,
    /// Show or hide a layer over the picture.
    Layer(live::Layer),
    /// Compare the face with the profile of this user.
    Compare(u32),
    /// The same, on the Live page.
    TestLive(u32),
    /// The account field now says this name.
    Account(String),
    /// Start a new enrolment for the account of the field.
    StartEnrollment,
    /// End the enrolment and erase its samples.
    CancelEnrollment,
    /// Open the enrolment page, for this account when it is given.
    Enroll(Option<String>),
    /// Save the profile that was just made.
    Save,
    /// Read the list of the enrolled people; may ask for the administrator password.
    ListProfiles,
    /// Show the details of this user.
    ShowPerson(u32),
    /// Ask whether the profile of this user must be deleted.
    DeleteQuestion(u32),
    /// Delete the profile of this user: the person has confirmed.
    Delete(u32),
    /// Look for the camera again, now.
    TryCamera,
    /// Open the camera section of the settings.
    CameraSettings,
    /// Show or hide the cause of a camera problem.
    CameraDetails,
    /// Put this command on the clipboard.
    Copy(String),
    /// Put this address on the clipboard.
    CopyAddress(&'static str),
    /// Turn the row of the settings with this name on or off.
    Turn(&'static str, bool),
    /// Pick the choice at this place in the row of the settings with this name.
    Choose(&'static str, usize),
    /// Give this number to the row of the settings with this name.
    Number(&'static str, i64),
    /// Give this text to the row of the settings with this name.
    Text(&'static str, String),
    /// Forget the settings of the PC that are not saved.
    DiscardDraft,
    /// Show the settings of the PC that are not saved, and ask whether to save them.
    SaveDraft,
    /// Show the commands of the row of the settings with this name, or turn on what it waits for.
    Commands(&'static str),
    /// Show the code that links a phone.
    LinkPhone,
    /// The same, on the drawn phone.
    LinkOnPhone,
    /// Open the phone section of the settings.
    PhoneSettings,
    /// Ask whether this phone must be unlinked.
    UnlinkQuestion(Print),
    /// Take an access away from a phone: the person has confirmed.
    Phone(PhoneChange),
    /// Keep these choices for the app.
    Prefer(Preferences),
    /// Play the start-up now.
    PlayOpening,
    /// Open the tour.
    Tour,
}
