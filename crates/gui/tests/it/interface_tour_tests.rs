//! The guided tour (matrix DUI100 to DUI106): its four pages, its switches, its keyboard.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions and exact values"
)]

use eframe::egui::{pos2, Event, Key, Modifiers, Rect};
use soos_gui::interface::grid::Unit;
use soos_gui::interface::tour::{show_tour, TourEvent, TourView};
use soos_gui::motion::MotionPrefs;
use soos_gui::onboarding::{Tour, TOUR_PAGE_COUNT};
use soos_gui::settings_state::Reading;
use soos_settings::Value;

use crate::common::page_bench::{Bench, DESIGN};
use crate::common::reading::reading;

const REMOTE: &str = "rp_id = \"x\"\nallow_unlock = true\npassword_alerts = true\n\
                      push_notifications = true\ncamera_view = true\noffline_alerts = true\n";
const DAEMON: &str = "[preview]\nenabled = true\nremote_view = true\nallowed_uids = [1000]\n";

struct Shown {
    bench: Bench,
    tour: Tour,
    reading: Option<Reading>,
    busy: bool,
    failure: Option<&'static str>,
}

impl Shown {
    fn new(size: [f32; 2], page: usize) -> Self {
        let mut tour = Tour::first_run();
        for _ in 0..page {
            tour.next();
        }
        let mut shown = Self {
            bench: Bench::new(size, MotionPrefs::REDUCED),
            tour,
            reading: Some(reading(DAEMON, REMOTE)),
            busy: false,
            failure: None,
        };
        shown.draw();
        shown.draw();
        shown
    }

    fn draw(&mut self) -> Option<TourEvent> {
        let view = TourView {
            reading: self.reading.as_ref(),
            busy: self.busy,
            failure: self.failure,
        };
        let tour = &self.tour;
        let mut asked = None;
        self.bench.run(|ui| {
            soos_gui::interface::controls::note_input(ui.ctx());
            let unit = Unit::new(ui.ctx().content_rect().size());
            asked = show_tour(ui.ctx(), unit, tour, &view).or(asked);
        });
        asked
    }

    fn click_at(&mut self, at: eframe::egui::Pos2) -> Option<TourEvent> {
        let mut asked = None;
        for event in Bench::press(at) {
            self.bench.events.push(event);
            asked = self.draw().or(asked);
        }
        asked
    }

    fn click(&mut self, text: &str) -> Option<TourEvent> {
        self.click_at(self.bench.place(text).center())
    }

    /// The switch at the end of the row with this title.
    fn switch(&mut self, title: &str) -> Option<TourEvent> {
        let u = Unit::new(DESIGN.into());
        let row = self.bench.place(title);
        let middle = DESIGN[0] / 2.0;
        let end = if row.min.x < middle { -22.0 } else { 572.0 };
        self.click_at(pos2(middle + u.px(end - 42.0), row.max.y))
    }

    fn key(&mut self, key: Key) -> Option<TourEvent> {
        let mut asked = None;
        for pressed in [true, false] {
            self.bench.events.push(Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
            asked = self.draw().or(asked);
        }
        asked
    }
}

/// DUI100: the four pages say the approved words, and each one its place among the four.
#[test]
fn test_dui100_four_pages() {
    let pages: [&[&str]; TOUR_PAGE_COUNT] = [
        &[
            "Welcome to soos",
            "soos recognizes your face and unlocks this PC. Recognition runs on this PC, and your \
             password always keeps working.",
        ],
        &[
            "What is on",
            "Turn off what you do not need, now or later in Settings.",
            "Face unlock",
            "On the lock screen",
            "Unlock when I arrive",
            "Phone companion",
            "See the lock state, lock from afar",
            "Unlock from my phone",
            "With your passkey",
            "Wrong password alerts",
            "On your phone",
            "Live camera view",
            "From your phone, never recorded",
            "Protect the Wi-Fi",
            "So this PC stays reachable",
            "Back online alerts",
            "After being offline",
        ],
        &[
            "Enroll your face",
            "Four angles, about twenty seconds. soos keeps a numeric description of your face, \
             encrypted, and never a picture.",
        ],
        &[
            "Add your phone",
            "Your phone can show whether this PC is locked, lock it from afar and warn you about \
             wrong passwords. Tailscale must be installed on both. You can do this later in \
             Settings.",
        ],
    ];
    for (index, words) in pages.into_iter().enumerate() {
        let shown = Shown::new(DESIGN, index);
        for text in words {
            assert!(shown.bench.says(text), "{text}: {}", shown.bench.said());
        }
        let step = format!("Step {} of 4", index + 1);
        assert!(shown.bench.names.contains(&step), "{step}");
        assert!(
            !shown.bench.said().contains("log in"),
            "face unlock is not promised at the first sign-in"
        );
        shown.bench.picture(&format!("dui100-{}", index + 1));
    }
}

/// DUI101: the buttons of each page and what they ask for.
#[test]
fn test_dui101_buttons() {
    use TourEvent::{Back, Close, Enroll, Next};
    let pages: [&[(&str, TourEvent)]; TOUR_PAGE_COUNT] = [
        &[("Skip the tour", Close), ("Next", Next)],
        &[("Skip the tour", Close), ("Back", Back), ("Next", Next)],
        &[
            ("Skip the tour", Close),
            ("Back", Back),
            ("Later", Next),
            ("Enroll now", Enroll),
        ],
        &[("Back", Back), ("Finish", Close)],
    ];
    for (index, buttons) in pages.into_iter().enumerate() {
        for (text, event) in buttons {
            let mut shown = Shown::new(DESIGN, index);
            assert_eq!(shown.click(text), Some(*event), "{text}");
        }
        let shown = Shown::new(DESIGN, index);
        for absent in ["Skip the tour", "Back", "Later", "Enroll now", "Finish"] {
            let there = buttons.iter().any(|(text, _)| *text == absent);
            assert_eq!(shown.bench.says(absent), there, "page {index}: {absent}");
        }
    }
}

/// DUI102: a switch shows the state that was read and asks for the other one, by the name of its
/// row in Settings.
#[test]
fn test_dui102_switches() {
    for (title, name, to) in [
        ("Face unlock", "flag.disabled", false),
        ("Phone companion", "unit.soos-remote", false),
        ("Unlock from my phone", "remote.allow_unlock", false),
        ("Wrong password alerts", "remote.push_notifications", false),
        ("Live camera view", "remote.camera_view", false),
        ("Protect the Wi-Fi", "rule.network-lock", true),
        ("Back online alerts", "remote.offline_alerts", false),
    ] {
        let mut shown = Shown::new(DESIGN, 1);
        assert_eq!(
            shown.switch(title),
            Some(TourEvent::Turn(name, to)),
            "{title}"
        );
    }
    // Only an administrator can read what this account chose: a button for what is sure.
    let mut shown = Shown::new(DESIGN, 1);
    assert!(shown.bench.says("Not known for your account"));
    assert_eq!(
        shown.click("Turn off"),
        Some(TourEvent::Turn("arrival", false))
    );
}

/// DUI103: nothing is on or off before it was read, and nothing can be changed then, nor while
/// another change runs.
#[test]
fn test_dui103_unknown_and_busy() {
    let mut shown = Shown::new(DESIGN, 1);
    shown.reading = None;
    shown.draw();
    let waits = shown.bench.words();
    let waits = waits.iter().filter(|(text, _)| text == "Checking...");
    assert_eq!(waits.count(), 8);
    assert_eq!(shown.switch("Face unlock"), None);

    let mut shown = Shown::new(DESIGN, 1);
    shown.busy = true;
    shown.draw();
    assert_eq!(shown.switch("Face unlock"), None);
    assert_eq!(shown.click("Skip the tour"), None, "the tour waits");
    assert_eq!(shown.key(Key::Escape), None);
    assert_eq!(shown.click("Next"), Some(TourEvent::Next));
}

/// DUI104: the cause of a change that failed is said in the tour, whole.
#[test]
fn test_dui104_failure() {
    let mut shown = Shown::new(DESIGN, 1);
    let cause = "The phone companion did not start again.";
    shown.failure = Some(cause);
    shown.draw();
    assert!(shown.bench.says(cause));
    assert!((shown.bench.strength(cause) - 1.0).abs() < 0.01);
    shown.bench.picture("dui104-failure");
}

/// DUI105: the keyboard is on the main button of each page: Enter goes through the tour.
#[test]
fn test_dui105_keyboard() {
    let mut shown = Shown::new(DESIGN, 0);
    assert_eq!(shown.key(Key::Enter), Some(TourEvent::Next));
    shown.tour.next();
    shown.draw();
    shown.draw();
    assert_eq!(shown.key(Key::Enter), Some(TourEvent::Next));
    shown.tour.next();
    shown.draw();
    shown.draw();
    assert_eq!(shown.key(Key::Enter), Some(TourEvent::Enroll));
    assert_eq!(shown.key(Key::Escape), Some(TourEvent::Close));
}

/// DUI106: in every window each word stays in the tour, and two texts never lie on each other.
#[test]
fn test_dui106_every_size() {
    for size in [
        [900.0, 600.0],
        [1120.0, 780.0],
        DESIGN,
        [1920.0, 1080.0],
        [2560.0, 1536.0],
        [3440.0, 1400.0],
        [3840.0, 2160.0],
    ] {
        for page in 0..TOUR_PAGE_COUNT {
            let mut shown = Shown::new(size, page);
            shown.failure = Some("The phone companion did not start again.");
            shown.draw();
            let u = Unit::new(size.into());
            let sheet = Rect::from_center_size(
                pos2(size[0] / 2.0, size[1] / 2.0),
                [u.px(1240.0), u.px(900.0)].into(),
            );
            let words = shown.bench.words();
            for (index, (text, place)) in words.iter().enumerate() {
                assert!(
                    sheet.expand(1.0).contains_rect(*place),
                    "{size:?} page {page}: {text}, {place:?} in {sheet:?}"
                );
                for (other, over) in &words[index + 1..] {
                    let both = place.shrink(1.5).intersect(over.shrink(1.5));
                    assert!(!both.is_positive(), "{size:?}: {text:?} and {other:?}");
                }
            }
            if page == 1 {
                shown.bench.picture(&format!("dui106-{}", size[0]));
            }
        }
    }
}

/// DUI87: a switch that is on and does not work is a warning in the tour too: at full strength on the
/// first frame of its page.
#[test]
fn test_dui87_what_does_not_work_is_whole_when_its_page_opens() {
    let mut shown = Shown::new(DESIGN, 0);
    shown.bench = Bench::new(DESIGN, MotionPrefs::FULL);
    let reading = shown.reading.as_mut().unwrap();
    let off = Value::Switch(false);
    reading.known.values.insert("flag.disabled", off);
    for _ in 0..60 {
        shown.draw();
    }
    shown.tour.next();
    shown.draw();
    let said = "Paused: Face unlock is off";
    assert!((shown.bench.strength(said) - 1.0).abs() < 1e-6);
}
