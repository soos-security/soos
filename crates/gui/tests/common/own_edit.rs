//! The changes that the five first phone rows make, for the suites written before the app wrote
//! every setting of the person.

use soos_gui::feature_control::{FeatureAction, ProgramOutput};
use soos_gui::own_settings::{edited, Asked};
use soos_settings::{read_remote, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteSwitch {
    Unlock,
    Funnel,
    Push,
    CameraView,
    OfflineAlerts,
}

impl RemoteSwitch {
    /// The row, then what cannot stay on without it.
    pub fn rows(self) -> &'static [&'static str] {
        match self {
            Self::Unlock => &["remote.allow_unlock"],
            Self::Funnel => &["remote.allow_funnel", "remote.camera_view_funnel"],
            Self::Push => &["remote.push_notifications", "remote.offline_alerts"],
            Self::CameraView => &["remote.camera_view", "remote.camera_view_funnel"],
            Self::OfflineAlerts => &["remote.offline_alerts"],
        }
    }

    fn asked(self) -> Vec<Asked> {
        let off = |name: &&'static str| Asked {
            name,
            from: None,
            to: Value::Switch(false),
        };
        self.rows().iter().map(off).collect()
    }

    pub fn off(self) -> FeatureAction {
        FeatureAction::SaveOwn(self.asked())
    }

    /// The new text of the file, or `None` when nothing is to be written.
    pub fn off_in(self, text: &str) -> Result<Option<String>, &'static str> {
        let new = edited(text, &self.asked(), &read_remote(text))?;
        Ok((new != text).then_some(new))
    }
}

/// The companion accepts every file: these suites are about what comes after.
pub fn accepts(args: &[String]) -> Option<ProgramOutput> {
    (args.last()? == "check-config").then(|| ProgramOutput {
        success: true,
        code: Some(0),
        stdout: b"soos-remote-config: accepted\n".to_vec(),
    })
}
