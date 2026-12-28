//! What the person chose for the app itself: its opening, its movements, the layers of Live.
//!
//! One small file beside `gui-tour.json`, with the same rules: read bounded and never through a
//! symbolic link, written in one move and only in a folder of the person.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use crate::onboarding::{read_user_file_bounded, soos_config_file, write_own_file, TourStoreError};

/// Name of the file.
pub const PREFERENCES_FILE_NAME: &str = "gui-preferences.json";
/// Longest file that is read.
const MAX_PREFERENCES_BYTES: u64 = 4096;
/// The layers of the Live page as they are written, in the order of its buttons.
const LAYERS: [&str; 4] = ["face_box", "landmarks", "liveness_area", "aligned_face"];

/// The choices of the person. A choice that is missing in the file has its default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preferences {
    /// The animation of the start plays.
    pub opening_animation: bool,
    /// Movements are replaced by a plain change, or not; `None` follows the desktop.
    pub reduce_motion: Option<bool>,
    /// The layers of the Live page that are shown when the app starts.
    pub shown_at_start: [bool; 4],
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            opening_animation: true,
            reduce_motion: None,
            shown_at_start: [true, true, false, false],
        }
    }
}

impl Preferences {
    /// The choices of a file. What is not understood has its default.
    #[must_use]
    pub fn parse(bytes: &[u8]) -> Self {
        let default = Self::default();
        let Ok(file) = serde_json::from_slice::<serde_json::Value>(bytes) else {
            return default;
        };
        let on = |key: &str| file.get(key).and_then(serde_json::Value::as_bool);
        let shown = file
            .get("shown_at_start")
            .and_then(serde_json::Value::as_array);
        Self {
            opening_animation: on("opening_animation").unwrap_or(default.opening_animation),
            reduce_motion: on("reduce_motion"),
            shown_at_start: shown.map_or(default.shown_at_start, |shown| {
                LAYERS.map(|layer| shown.iter().any(|name| name == layer))
            }),
        }
    }

    /// The text of the file.
    #[must_use]
    pub fn text(&self) -> String {
        let shown: Vec<&str> = LAYERS
            .into_iter()
            .zip(self.shown_at_start)
            .filter_map(|(layer, on)| on.then_some(layer))
            .collect();
        let file = serde_json::json!({
            "opening_animation": self.opening_animation,
            "reduce_motion": self.reduce_motion,
            "shown_at_start": shown,
        });
        format!("{file}\n")
    }
}

/// Path of the file, `None` when neither directory is an absolute path.
#[must_use]
pub fn preferences_path(xdg_config_home: Option<&OsStr>, home: Option<&OsStr>) -> Option<PathBuf> {
    soos_config_file(xdg_config_home, home, PREFERENCES_FILE_NAME)
}

/// The file of the preferences.
#[derive(Clone, Debug)]
pub struct PreferencesStore {
    path: PathBuf,
    /// The last choices, which every writer takes, so that two of them never swap.
    last: Arc<Mutex<Preferences>>,
    writing: Arc<Mutex<()>>,
}

impl PreferencesStore {
    /// The store at `path`, and what it holds.
    #[must_use]
    pub fn open(path: &Path) -> (Self, Preferences) {
        let read = read_user_file_bounded(path, MAX_PREFERENCES_BYTES);
        let found = match read {
            Ok(Some(bytes)) => Preferences::parse(&bytes),
            Ok(None) | Err(_) => Preferences::default(),
        };
        let store = Self {
            path: path.to_owned(),
            last: Arc::new(Mutex::new(found)),
            writing: Arc::default(),
        };
        (store, found)
    }

    /// Notes the choices to write. Does not block.
    pub fn keep(&self, preferences: Preferences) {
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = preferences;
    }

    /// Writes the last choices that were noted. Blocks: never on the interface thread.
    ///
    /// # Errors
    ///
    /// [`TourStoreError`] when the file is a symbolic link, belongs to someone else or cannot be
    /// written.
    pub fn write(&self) -> Result<(), TourStoreError> {
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let last = *self.last.lock().unwrap_or_else(PoisonError::into_inner);
        write_own_file(&self.path, last.text().as_bytes())
    }
}
