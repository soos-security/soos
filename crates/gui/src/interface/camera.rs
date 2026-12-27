//! What the picture tile says when there is no picture: one title, one sentence, and what can be
//! done about it. Pure: a state goes in, words come out.

use std::borrow::Cow;

use soos_camera_v4l::{CameraErrorKind, CameraStatus};

use crate::camera_mode::CameraBlockReason;
use crate::camera_status::{camera_status_banner, error_is_retried, BannerSeverity};
use crate::ipc_camera::IpcPreviewError;

/// Why there is no picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Absence {
    /// The camera source says so.
    Status(CameraStatus),
    /// This app does not open the camera. `trying` = it still tries again by itself.
    Blocked {
        /// Why.
        reason: CameraBlockReason,
        /// The retries are not used up.
        trying: bool,
    },
    /// Nobody can tell whether the service owns the camera, so it stays closed.
    OwnerUnknown,
    /// The thread that follows the camera did not start.
    NotStarted,
}

impl Absence {
    /// Whether the camera has a problem. A picture to come is none, and neither is the camera that
    /// rests while no page shows it.
    #[must_use]
    pub fn is_problem(&self) -> bool {
        *self != Self::Status(CameraStatus::Suspended) && !card(self).calm
    }
}

/// The words of the picture tile when there is no picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    /// Nothing is wrong: a camera on its way, or a view that this account does not have. Anything else
    /// is a warning, which never waits for an animation.
    pub calm: bool,
    /// The title.
    pub title: Cow<'static, str>,
    /// One sentence, two at most.
    pub text: Cow<'static, str>,
    /// The cause in the words of the documentation, behind "Details".
    pub details: Option<String>,
    /// A command that solves it.
    pub command: Option<&'static str>,
    /// Offers "Try again".
    pub retry: bool,
    /// Offers "Camera settings".
    pub settings: bool,
}

impl Card {
    fn new(title: &'static str, text: impl Into<Cow<'static, str>>) -> Self {
        Self {
            calm: false,
            title: title.into(),
            text: text.into(),
            details: None,
            command: None,
            retry: false,
            settings: false,
        }
    }

    fn retry(self) -> Self {
        Self {
            retry: true,
            ..self
        }
    }

    fn settings(self) -> Self {
        Self {
            settings: true,
            ..self
        }
    }
}

/// The camera view is closed to this account while the service works: the usual case.
fn not_allowed() -> Card {
    Card {
        calm: true,
        ..Card::new(
            "Camera view is off for your account",
            "The service does not show the camera to this account, which does not change face \
             unlock. You can allow the view in Settings, Camera.",
        )
    }
    .settings()
}

/// The words for `absence`.
pub fn card(absence: &Absence) -> Card {
    let one_minute = |trying: bool, done: &'static str| {
        if trying {
            "soos tries again for one minute."
        } else {
            done
        }
    };
    match absence {
        Absence::Status(status) => status_card(status),
        Absence::Blocked { reason, trying } => {
            let card = match reason {
                CameraBlockReason::PermissionDenied => Card {
                    command: Some("sudo soos-admin add-user $USER"),
                    ..Card::new(
                        "This account cannot reach soos",
                        "Run this command, then sign out and in again.",
                    )
                },
                CameraBlockReason::PreviewUnavailable(IpcPreviewError::Unauthorized) => {
                    not_allowed()
                }
                CameraBlockReason::PreviewUnavailable(IpcPreviewError::Protocol) => Card::new(
                    "This app and the service do not match",
                    "Install the same version of both, then open soos again.",
                ),
                CameraBlockReason::PreviewUnavailable(_) | CameraBlockReason::DaemonUnreachable => {
                    Card::new(
                        "The service does not answer",
                        one_minute(*trying, "soos stopped trying."),
                    )
                    .retry()
                }
                CameraBlockReason::HandingOver => Card {
                    calm: true,
                    ..Card::new(
                        "The service is starting",
                        "The picture comes back by itself.",
                    )
                },
                CameraBlockReason::DirectOpenFailed => Card::new(
                    "The camera could not be opened",
                    one_minute(*trying, "soos stopped trying."),
                )
                .retry()
                .settings(),
            };
            Card {
                details: Some(reason.user_message()),
                ..card
            }
        }
        Absence::OwnerUnknown => Card::new(
            "The camera stays off",
            "soos cannot tell whether the service is using it. Open soos again.",
        ),
        Absence::NotStarted => Card::new("The camera view could not start", "Open soos again."),
    }
}

fn status_card(status: &CameraStatus) -> Card {
    let banner = camera_status_banner(status);
    let CameraStatus::Error { kind, failures } = *status else {
        return Card {
            calm: banner.severity == BannerSeverity::Info,
            retry: *status == CameraStatus::Stopped,
            ..Card {
                title: banner.title.into(),
                ..Card::new("", banner.detail)
            }
        };
    };
    let card = match kind {
        CameraErrorKind::DeviceBusy => Card::new(
            "Camera is busy",
            "Another application is using it. Close it, or pick another camera.",
        )
        .settings(),
        CameraErrorKind::DeviceNotFound => Card::new(
            "No camera found",
            "Plug in a colour camera, or check that it is allowed in the BIOS of this PC. Infrared \
             cameras are not used.",
        )
        .settings(),
        CameraErrorKind::NotColour => Card::new(
            "Not a colour camera",
            "Infrared cameras are not used for face unlock. Pick a colour camera. Until then, your \
             password works as usual.",
        )
        .settings(),
        CameraErrorKind::PermissionDenied => Card::new(
            "Camera access refused",
            "This session is not allowed to use the camera. Open soos from the desktop session of \
             this PC.",
        ),
        CameraErrorKind::SourceUnauthorized => {
            return Card {
                details: Some(format!("{}: {}", banner.title, banner.detail)),
                ..not_allowed()
            }
        }
        _ => {
            // The words of today: the cause, then what happens next.
            let hint = banner.detail.split(" (failed attempts").next();
            Card {
                title: banner.title.clone().into(),
                ..Card::new("", hint.unwrap_or_default().to_owned())
            }
        }
    }
    .retry();
    let tries = match failures {
        0 | 1 => String::new(),
        n => format!(" {n} tries so far."),
    };
    let next = if error_is_retried(kind) {
        " soos tries again by itself."
    } else {
        ""
    };
    Card {
        text: format!("{}{next}{tries}", card.text).into(),
        details: Some(format!("{}: {}", banner.title, banner.detail)),
        ..card
    }
}
