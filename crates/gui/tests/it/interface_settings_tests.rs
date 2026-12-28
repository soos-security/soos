//! The Settings page (matrix DUI64 to DUI69): every section, its states, its search, its keyboard,
//! and what a click asks for.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions and exact values"
)]

use std::time::{Duration, Instant};

use eframe::egui::{pos2, vec2, Event, Key, Rect, Shape};
use soos_gui::app::AppTab;
use soos_gui::daemon_control::DaemonState;
use soos_gui::draft::Draft;
use soos_gui::interface::controls::Kind;
use soos_gui::interface::dialogs::{self, LinkAnswer, Question};
use soos_gui::interface::grid::Grid;
use soos_gui::interface::settings::{self, State, View, DOCUMENTATION};
use soos_gui::interface::shell::{Face, Page, Service, Veil};
use soos_gui::interface::Ask;
use soos_gui::local_time::Zone;
use soos_gui::motion::MotionPrefs;
use soos_gui::own_settings::{Asked, Waiting};
use soos_gui::phone_link::{Picture, Step};
use soos_gui::phones::{devices, PhoneChange};
use soos_gui::preferences::Preferences;
use soos_gui::proximity_status::{proximity_rows, ProximityView, StatusRow};
use soos_gui::settings_state::Reading;
use soos_settings::{entries, Fact, Value, SECTIONS};

use crate::common::companion::{phones, Says};
use crate::common::page_bench::{Bench, DESIGN};
use crate::common::reading::reading;

const REMOTE: &str = "rp_id = \"x\"\nallow_unlock = true\npassword_alerts = true\n";

struct Settings {
    bench: Bench,
    size: [f32; 2],
    reading: Option<Reading>,
    service: DaemonState,
    busy: bool,
    own: Waiting,
    draft: Draft,
    preferences: Preferences,
    forced: bool,
    reduced: bool,
    warned: Option<&'static str>,
    nearby: Option<StatusRow>,
    zone: Zone,
    state: State,
}

impl Settings {
    fn new(size: [f32; 2], prefs: MotionPrefs) -> Self {
        let mut settings = Self {
            bench: Bench::new(size, prefs),
            size,
            reading: Some(reading("", REMOTE)),
            service: DaemonState::Active,
            busy: false,
            own: Waiting::default(),
            draft: Draft::default(),
            preferences: Preferences::default(),
            forced: false,
            reduced: false,
            warned: None,
            nearby: None,
            zone: Zone::default(),
            state: State::default(),
        };
        settings.draw();
        settings.draw();
        settings
    }

    fn still() -> Self {
        Self::new(DESIGN, MotionPrefs::REDUCED)
    }

    /// Runs `act` with the page as `app.rs` draws it.
    fn with<R>(
        &mut self,
        act: impl FnOnce(&mut Bench, &mut dyn FnMut(&mut Page<'_>) -> Option<Ask>) -> R,
    ) -> R {
        let planned = self.reading.as_ref().map(|r| r.planned(&self.draft));
        let view = View {
            reading: self.reading.as_ref(),
            planned: planned.as_deref(),
            draft: &self.draft,
            service: Service {
                state: self.service,
                busy: false,
                paused_here: true,
                face: Some(Face::Alone),
                lost: None,
                absence_lock: None,
            },
            busy: self.busy,
            own: &self.own,
            preferences: self.preferences,
            motion_forced: self.forced,
            motion_reduced: self.reduced,
            warned: self.warned,
            models_verified: true,
            nearby: self.nearby,
            zone: &self.zone,
        };
        let state = &mut self.state;
        act(&mut self.bench, &mut |page| {
            settings::show(page, &view, state)
        })
    }

    fn draw(&mut self) -> Option<Ask> {
        self.with(|bench, page| bench.show(page))
    }

    fn click(&mut self, text: &str) -> Option<Ask> {
        self.with(|bench, page| bench.click(text, page))
    }

    /// Clicks on `text` of the page, not of the list.
    fn click_on_page(&mut self, text: &str) -> Option<Ask> {
        let page = self.page();
        let words = self.bench.words().into_iter();
        let mut words = words.filter(|(said, place)| said == text && page.contains(place.center()));
        let at = words.next().unwrap().1.center();
        self.with(|bench, page| bench.click_at(at, page))
    }

    fn key(&mut self, key: Key) -> Option<Ask> {
        self.with(|bench, page| bench.key(key, page))
    }

    fn write(&mut self, text: &str) {
        self.click("Find a setting");
        self.bench.events.push(Event::Text(text.to_owned()));
        self.draw();
        self.draw();
    }

    fn open(&mut self, title: &str) {
        self.state.open_section(title);
        self.draw();
        self.draw();
    }

    fn page(&self) -> Rect {
        let window = Rect::from_min_size(pos2(0.0, 0.0), self.size.into());
        Grid::new(window, 0.0).settings().get(1)
    }

    /// The control at the right end of the row with this title.
    fn at_the_end_of(&mut self, title: &str) -> Option<Ask> {
        let row = self.place(title);
        let at = pos2(self.page().max.x - 36.0, row.center().y + 6.0);
        self.with(|bench, page| bench.click_at(at, page))
    }

    fn place(&self, text: &str) -> Rect {
        self.bench.place(text)
    }

    /// What the row with this title says at its right end, before its button.
    fn near_the_row(&self, title: &str) -> String {
        let row = self.place(title);
        let words = self.bench.words().into_iter();
        let mut right: Vec<(String, Rect)> = words
            .filter(|(_, place)| {
                place.min.x > self.page().center().x
                    && (place.center().y - row.center().y).abs() < 24.0
            })
            .collect();
        right.sort_by(|a, b| a.1.min.x.total_cmp(&b.1.min.x));
        right.first().unwrap().0.clone()
    }
}

/// DUI64: each section shows its title, its sentence and every row of the catalogue that is on the
/// page of this version, in its order.
#[test]
fn test_dui64_every_section_and_every_row() {
    let mut settings = Settings::still();
    // Tall enough for the longest section.
    settings.bench = Bench::new([DESIGN[0], 3000.0], MotionPrefs::REDUCED);
    settings.size = [DESIGN[0], 3000.0];
    settings.bench.scale = 1.0;
    for section in &SECTIONS {
        settings.open(section.title);
        let said = settings.bench.said();
        assert!(said.contains(section.sentence), "{}: {said}", section.title);
        let page = settings.page();
        let mut above = 0.0;
        for row in section.groups.iter().flat_map(|group| group.rows) {
            let reading = settings.reading.as_ref().unwrap();
            if !soos_gui::settings_state::on_page(&reading.known, row) {
                continue;
            }
            let wanted = match row.name {
                // Its title is the one of each phone; the list was not read.
                "phones.linked" => "Linked phones".into(),
                _ => reading.known.title(row),
            };
            let title = settings
                .bench
                .words()
                .into_iter()
                .find(|(text, place)| {
                    *text == wanted && place.min.y > above && page.contains(place.center())
                })
                .unwrap_or_else(|| panic!("{wanted} is missing in {}", section.title));
            above = title.1.min.y;
        }
        settings.bench.picture(&format!(
            "dui64-{}",
            section.title.to_lowercase().replace(' ', "-")
        ));
    }
}

/// DUI64: what this version cannot do yet is not offered.
#[test]
fn test_dui64_nothing_is_offered_that_the_app_does_not_do() {
    let mut settings = Settings::still();
    settings.bench = Bench::new([DESIGN[0], 3000.0], MotionPrefs::REDUCED);
    for section in &SECTIONS {
        settings.open(section.title);
        for absent in [
            "{key}",
            "Phone {n}",
            "Unlink",
            "Diagnostic report",
            "Restore",
            "Save",
        ] {
            assert!(!settings.bench.says(absent), "{absent}: {}", section.title);
        }
    }
}

/// DUI127: a phone can be linked from the page, and only when the companion can answer it.
#[test]
fn test_dui127_the_page_offers_the_code_when_a_phone_can_be_linked() {
    let mut settings = Settings::still();
    settings.open("Phone");
    assert_eq!(settings.click("Show the code"), Some(Ask::LinkPhone));
    settings.busy = true;
    settings.draw();
    assert_eq!(settings.click("Show the code"), None);
    settings.busy = false;

    let known = &mut settings.reading.as_mut().unwrap().known;
    known
        .values
        .insert("unit.soos-remote", Value::Switch(false));
    settings.draw();
    assert!(settings.bench.says("Link another phone"));
    assert!(!settings.bench.says("Show the code"));

    settings.reading = Some(reading("", ""));
    settings.draw();
    assert!(!settings.bench.says("Show the code"));

    let mut as_root = reading("", REMOTE);
    as_root.features.running_as_root = true;
    settings.reading = Some(as_root);
    settings.draw();
    assert!(!settings.bench.says("Show the code"));
}

/// DUI128: the nearby phone has its row and its commands. The row says what the service says, and
/// Unknown while the service does not follow a phone.
#[test]
fn test_dui128_the_nearby_phone() {
    let mut settings = Settings::still();
    settings.bench = Bench::new([DESIGN[0], 3000.0], MotionPrefs::REDUCED);
    settings.size = [DESIGN[0], 3000.0];
    settings.open("Phone");
    let entry = soos_settings::entry("phones.nearby").unwrap();
    let row = settings.reading.as_ref().unwrap().row(entry);
    assert!(row.commands);
    let sheet = settings.reading.as_ref().unwrap().sheet(entry, None);
    assert!(sheet
        .steps
        .iter()
        .any(|(_, run)| run.contains("sudo soos-admin proximity pair")));
    assert_eq!(settings.near_the_row("Bluetooth pairing"), "Unknown");

    let [phone, _] = proximity_rows(ProximityView::Unreadable);
    settings.nearby = Some(phone);
    settings.draw();
    assert_eq!(settings.near_the_row("Bluetooth pairing"), "Not known");
    settings.nearby = Some(StatusRow {
        value: "Near",
        ..phone
    });
    settings.draw();
    assert_eq!(settings.near_the_row("Bluetooth pairing"), "Near");
}

/// DUI64: before the first reading nothing is on or off, and nothing can be changed.
#[test]
fn test_dui64_before_the_first_reading() {
    let mut settings = Settings::still();
    settings.reading = None;
    settings.draw();
    assert!(settings.bench.says("Checking..."));
    assert!(!settings.bench.says("On") && !settings.bench.says("Off"));
    assert_eq!(settings.at_the_end_of("Face unlock"), None);
    settings.bench.picture("dui64-checking");
}

/// DUI65: a click asks for the change of the state that was read, and for nothing while a change
/// is running.
#[test]
fn test_dui65_clicks() {
    let mut settings = Settings::still();
    assert_eq!(
        settings.at_the_end_of("Face unlock"),
        Some(Ask::Turn("flag.disabled", false))
    );
    assert_eq!(
        settings.click("Turn off"),
        Some(Ask::Turn("arrival", false))
    );
    settings.busy = true;
    settings.draw();
    assert_eq!(settings.at_the_end_of("Face unlock"), None);
    settings.busy = false;

    settings.open("Phone");
    assert_eq!(
        settings.at_the_end_of("Unlock from my phone"),
        Some(Ask::Turn("remote.allow_unlock", false))
    );
    assert_eq!(
        settings.click("Set up"),
        Some(Ask::Turn("remote.allow_funnel", true))
    );
    assert_eq!(
        settings.at_the_end_of("Phone companion"),
        Some(Ask::Turn("unit.soos-remote", false))
    );

    settings.open("About");
    assert_eq!(settings.click("Start"), Some(Ask::Tour));
    assert_eq!(settings.click("Open"), Some(Ask::Open(AppTab::Profiles)));
    assert_eq!(
        settings.click("Copy address"),
        Some(Ask::CopyAddress(DOCUMENTATION))
    );
    assert!(settings.bench.says("Verified"));
    assert_eq!(settings.click("Pause"), Some(Ask::Pause));
    settings.service = DaemonState::Inactive;
    settings.draw();
    assert_eq!(settings.click("Resume"), Some(Ask::Resume));
    settings.service = DaemonState::Unknown;
    settings.draw();
    assert!(settings.bench.says("Service not known yet"));
    assert!(!settings.bench.says("Resume") && !settings.bench.says("Pause"));
}

/// LKD13: one click on a design asks for it; the one in use and a page that is busy ask nothing.
#[test]
fn test_lkd13_a_click_picks_the_design_of_the_lock_screen() {
    let mut settings = Settings::still();
    settings.open("Lock screen");
    settings.bench.picture("lkd13-lock-screen");
    for (index, words) in ["Curtain", "Banner", "Eyes", "None"]
        .into_iter()
        .enumerate()
    {
        let asked = (words != "Banner").then_some(Ask::Choose("lock-screen.design", index));
        assert_eq!(settings.click_on_page(words), asked, "{words}");
    }
    settings.busy = true;
    settings.draw();
    assert_eq!(settings.click_on_page("Curtain"), None);
}

/// DUI87: a service that does not run is a warning: it is at full strength while the page still
/// arrives. One that runs is not.
#[test]
fn test_dui87_a_stopped_service_is_at_full_strength_while_the_page_arrives() {
    for (service, said, whole) in [
        (DaemonState::Inactive, "Service paused", true),
        (DaemonState::Active, "Service active", false),
        (DaemonState::Unknown, "Service not known yet", false),
    ] {
        let mut settings = Settings::still();
        settings.service = service;
        settings.draw();
        assert!(settings.bench.says(said), "{said} at rest");
        settings.bench.veil = Veil::coming(0.0);
        settings.draw();
        assert_eq!(settings.bench.says(said), whole, "{said}");
        if whole {
            assert!((settings.bench.strength(said) - 1.0).abs() < 1e-6);
        }
    }
}

/// DUI65: the rows of this app change its own preferences.
#[test]
fn test_dui65_the_rows_of_this_app() {
    let mut settings = Settings::still();
    settings.open("This app");
    settings.bench.picture("dui65-this-app");
    let kept = settings.preferences;
    assert_eq!(
        settings.at_the_end_of("Opening animation"),
        Some(Ask::Prefer(Preferences {
            opening_animation: false,
            ..kept
        }))
    );
    assert_eq!(
        settings.click_on_page("On"),
        Some(Ask::Prefer(Preferences {
            reduce_motion: Some(true),
            ..kept
        }))
    );
    assert_eq!(settings.click("Play now"), Some(Ask::PlayOpening));
    assert_eq!(
        settings.click("Open Live"),
        Some(Ask::Open(AppTab::LiveInspection))
    );
    assert!(settings.bench.says("Face box, Landmarks"));
    settings.forced = true;
    settings.draw();
    assert!(settings.bench.says("Set by the command line"));

    // A warning ends the opening at once: the page does not offer what would not play.
    settings.warned = Some("A notice is on screen");
    settings.draw();
    assert!(!settings.bench.says("Play now"));
    assert!(settings
        .bench
        .says("A notice is on screen: the opening does not play"));

    // Where nothing moves there is nothing to play, and the row says so.
    settings.warned = None;
    settings.reduced = true;
    settings.draw();
    assert!(!settings.bench.says("Play now"));
    assert!(settings
        .bench
        .says("Reduce motion is on: the opening does not play"));
}

/// DUI66: the search finds rows of every section, says when there is none, and Escape empties it.
#[test]
fn test_dui66_search() {
    let mut settings = Settings::still();
    settings.write("internet");
    assert!(settings.bench.says("Results"));
    assert!(settings.bench.says("For “internet”"));
    for found in [
        "Reach this PC from anywhere",
        "Lock over the Internet",
        "See it over the Internet",
        "Find it over the Internet",
    ] {
        assert!(settings.bench.says(found), "{found}");
    }
    assert!(!settings.bench.says("Face unlock"));
    settings.bench.picture("dui66-search");

    settings.click("See it over the Internet");
    settings.draw();
    settings.draw();
    assert!(settings.bench.says("Alerts and view"));
    assert!(!settings.bench.says("Results"), "the section is open");
    let row = settings.place("See it over the Internet");
    assert!(settings.page().contains_rect(row), "in view: {row:?}");

    settings.write("zebra");
    assert!(settings
        .bench
        .says("No setting has this name. Try a shorter word."));
    settings.key(Key::Escape);
    settings.draw();
    assert!(settings.bench.says("Find a setting"));
    assert!(!settings.bench.says("Results"));

    // Two rows with the same title say their group.
    settings.write("wait before locking");
    assert!(settings.bench.says("Wait before locking · Camera"));
    assert!(settings.bench.says("Wait before locking · What I carry"));
}

/// DUI67: "More" opens the longer text of a row and closes it, one row at a time.
#[test]
fn test_dui67_more() {
    let mut settings = Settings::still();
    let long = "When it is off, these stop too: unlocking on arrival, locking when you leave the \
                camera, the security key, unlocking and the camera view from the phone, the ring, \
                the intruder alarm and the pictures of intruders.";
    assert!(!settings.bench.says(long));
    settings.click("More");
    settings.draw();
    assert!(settings.bench.says(long), "{}", settings.bench.said());
    settings.bench.picture("dui67-more");
    settings.click("Less");
    settings.draw();
    assert!(!settings.bench.says(long));
}

/// DUI67: every longer text of the features that the first tour explained is on the page.
#[test]
fn test_dui67_no_text_of_the_tour_is_lost() {
    let said: Vec<&str> = entries().flat_map(|entry| entry.more).copied().collect();
    for feature in soos_gui::onboarding::FEATURES {
        for text in [feature.explanation(), feature.when_off()] {
            let text = text.strip_prefix("Off: ").unwrap_or(text);
            assert!(
                said.iter().any(|more| more.contains(text)),
                "{feature:?}: {text}"
            );
        }
    }
}

/// DUI68: the arrows go through the sections, Tab goes through the rows, and the row that has the
/// keyboard is in view.
#[test]
fn test_dui68_keyboard() {
    let mut settings = Settings::still();
    settings.click("Unlocking");
    settings.key(Key::ArrowDown);
    settings.draw();
    assert!(settings.bench.says("Locks this PC when you walk away."));
    settings.key(Key::ArrowDown);
    settings.draw();
    assert!(settings
        .bench
        .says("Lock and unlock this PC from your phone. A change here signs the phone page out."));
    settings.key(Key::ArrowUp);
    settings.key(Key::ArrowUp);
    settings.key(Key::ArrowUp);
    settings.draw();
    assert!(settings.bench.says("Unlocking"), "the first one stays");

    settings.open("Phone");
    let last = "Unlock with a tap on my phone";
    let mut seen = false;
    for _ in 0..40 {
        settings.key(Key::Tab);
        settings.draw();
        let focused = settings.bench.ctx.memory(|m| m.focused());
        let Some(control) = focused.and_then(|id| settings.bench.ctx.read_response(id)) else {
            continue;
        };
        let page = settings.page();
        if page.contains(pos2(control.rect.center().x, page.center().y)) {
            assert!(
                page.expand(1.0).contains_rect(control.rect),
                "the keyboard is in view: {:?}",
                control.rect
            );
        }
        seen |= settings
            .bench
            .seen()
            .iter()
            .any(|(text, place)| text == last && place.height() > 5.0);
    }
    assert!(seen, "Tab reaches the end of a long section");
}

/// Every setting of the phone is on, so that each has its control.
fn everything_on() -> Reading {
    let daemon = "[preview]\nenabled = true\nremote_view = true\nallowed_uids = [1000]\n";
    let mut text = REMOTE.replace("allow_unlock = true\n", "locate = \"on_request\"\n");
    for key in [
        "allow_unlock",
        "allow_lock",
        "allow_funnel",
        "allow_lock_funnel",
        "push_notifications",
        "offline_alerts",
        "camera_view",
        "camera_view_funnel",
        "camera_view_unlocked",
        "ring",
        "locate_funnel",
        "intruder_alarm",
    ] {
        text.push_str(&format!("{key} = true\n"));
    }
    let mut reading = reading(daemon, &text);
    let lights = Value::Switch(true);
    reading.known.values.insert("unit.soos-lights", lights);
    reading
}

/// DUI148: a number has its steps, which stop at its ends; a list and a line have their values; the
/// right end of a switch asks for the change even while another one is on its way.
#[test]
fn test_dui148_the_controls_of_a_value() {
    let mut settings = Settings::still();
    settings.bench = Bench::new([DESIGN[0], 3400.0], MotionPrefs::REDUCED);
    settings.size = [DESIGN[0], 3400.0];
    settings.bench.scale = 1.0;
    settings.reading = Some(everything_on());
    settings.open("Alerts and view");
    settings.bench.picture("dui148-alerts-and-view");
    let fps = "remote.camera_fps";
    let title = "Pictures per second";
    assert_eq!(settings.at_the_end_of(title), Some(Ask::Number(fps, 6)));
    settings.busy = true;
    assert_eq!(settings.at_the_end_of(title), Some(Ask::Number(fps, 6)));
    settings.busy = false;

    // At the highest number there is no more, and the row still says it.
    let known = &mut settings.reading.as_mut().unwrap().known;
    known.values.insert(fps, Value::Number(10));
    assert_eq!(settings.at_the_end_of(title), None);
    assert_eq!(settings.near_the_row(title), "−");
    // From a number that the page does not offer, to the next one that it does.
    let longest = "remote.camera_max_view_s";
    let known = &mut settings.reading.as_mut().unwrap().known;
    known.values.insert(longest, Value::Number(125));
    let up = settings.at_the_end_of("Longest view");
    assert_eq!(up, Some(Ask::Number(longest, 130)));

    let width = settings.click("320");
    assert_eq!(width, Some(Ask::Choose("remote.camera_width", 0)));

    // The line: a click goes to the number that is there.
    let quality = "remote.camera_quality";
    let row = settings.place("Picture quality");
    let end = settings.page().max.x;
    let at = |x: f32| pos2(x, row.center().y + 6.0);
    let mut asked = Vec::new();
    for x in [end - 300.0, end - 200.0, end - 120.0] {
        let ask = settings.with(|bench, page| bench.click_at(at(x), page));
        if let Some(Ask::Number(name, number)) = ask {
            assert_eq!(name, quality);
            assert!((50..=85).contains(&number), "{number}");
            asked.push(number);
        }
    }
    assert!(asked.len() >= 2, "{asked:?}");
    assert!(asked.is_sorted(), "{asked:?}");

    // A number written by hand outside of the line stays: nothing is asked by itself.
    for (number, busy) in [(90, false), (40, false), (90, true)] {
        settings.busy = busy;
        let known = &mut settings.reading.as_mut().unwrap().known;
        known.values.insert(quality, Value::Number(number));
        for _ in 0..3 {
            assert_eq!(settings.draw(), None, "{number}");
        }
    }
    settings.busy = false;

    settings.open("Lock screen");
    settings.bench.picture("dui148-lock-screen");
    settings.open("Phone");
    settings.bench.picture("dui148-phone");
}

/// DUI148: what is on its way says so at once, in quiet ink, and cannot be asked twice.
#[test]
fn test_dui148_on_its_way() {
    let mut settings = Settings::still();
    settings.bench = Bench::new([DESIGN[0], 3400.0], MotionPrefs::REDUCED);
    settings.size = [DESIGN[0], 3400.0];
    settings.bench.scale = 1.0;
    settings.reading = Some(everything_on());
    settings.open("Alerts and view");
    let change = |name, to| Asked {
        name,
        from: None,
        to,
    };
    let fps = change("remote.camera_fps", Value::Number(8));
    let ring = change("remote.ring", Value::Switch(false));
    settings.own.ask([fps, ring], Instant::now());
    settings.draw();
    assert_eq!(settings.near_the_row("Make it ring"), "Turning off...");
    assert_eq!(settings.at_the_end_of("Make it ring"), None);
    let more = settings.at_the_end_of("Pictures per second");
    assert_eq!(more, Some(Ask::Number("remote.camera_fps", 9)));
    settings.bench.picture("dui148-on-its-way");
}

/// DUI69: from the smallest window to full screen every word of a row stays on its tile, and two
/// texts never lie on each other.
#[test]
fn test_dui69_every_size() {
    for size in [
        [900.0, 600.0],
        [1120.0, 780.0],
        DESIGN,
        [1920.0, 1080.0],
        [2560.0, 1536.0],
        [3440.0, 1400.0],
        [3840.0, 2160.0],
    ] {
        let mut settings = Settings::new(size, MotionPrefs::REDUCED);
        let off = reading("[presence]\nenabled = false\n", REMOTE);
        let on = everything_on();
        for (section, from) in SECTIONS
            .iter()
            .flat_map(|section| [(section, &off), (section, &on)])
        {
            settings.reading = Some(from.clone());
            settings.open(section.title);
            let page = settings.page();
            let words: Vec<(String, Rect)> = settings
                .bench
                .seen()
                .into_iter()
                .filter(|(text, place)| !text.trim().is_empty() && place.is_positive())
                // It stands after the last word of its paragraph, inside the frame of the text.
                .filter(|(text, _)| text != "More")
                .collect();
            for (index, (text, place)) in words.iter().enumerate() {
                assert!(
                    place.min.x >= 0.0 && place.max.x <= size[0],
                    "{size:?} {}: {text}",
                    section.title
                );
                for (other, over) in &words[index + 1..] {
                    let both = place.shrink(1.5).intersect(over.shrink(1.5));
                    assert!(
                        !both.is_positive() || !page.contains(both.center()),
                        "{size:?} {}: {text:?} and {other:?}",
                        section.title
                    );
                }
            }
        }
        settings.open("Unlocking");
        settings
            .bench
            .picture(&format!("dui69-{}x{}", size[0], size[1]));
    }
}

/// DUI69: a word that was given exactly its own room is whole at every scale, whatever the rounding.
#[test]
fn test_dui69_more_is_never_cut() {
    let mut widths: Vec<f32> = (0..=52).map(|step| 900.0 + 32.0 * step as f32).collect();
    widths.push(2048.0);
    for width in widths {
        for height in [1040.0, 1152.0, 1240.0] {
            let settings = Settings::new([width, height], MotionPrefs::REDUCED);
            assert!(settings.bench.says("More"), "harness control");
            let cut = settings.bench.cut();
            assert!(!cut.iter().any(|text| text == "More"), "{width}x{height}");
        }
    }
}

/// DUI69: a change of section moves, then the page is at rest; without movements it is at once
/// there.
#[test]
fn test_dui69_motion() {
    let mut settings = Settings::new(DESIGN, MotionPrefs::FULL);
    for _ in 0..60 {
        settings.draw();
    }
    let title = |settings: &Settings| {
        settings
            .bench
            .words()
            .into_iter()
            .filter(|(text, _)| text == "Phone")
            .count()
    };
    settings.click("Phone");
    let mut frames = 0;
    while settings.bench.repaint < Duration::from_millis(20) {
        settings.draw();
        frames += 1;
        assert!(frames < 90, "it ends");
    }
    assert!((20..60).contains(&frames), "{frames}");
    assert_eq!(title(&settings), 2, "in the list and on the page");

    let mut settings = Settings::still();
    settings.click("Phone");
    settings.draw();
    assert!((settings.bench.strength("Linked phones") - 1.0).abs() < 0.01);
}

/// DUI110: each block of commands is copied by itself. Steps can be a check to read first, or the two
/// directions of one thing: nothing copies two of them at once.
#[test]
fn test_dui110_one_step_is_copied_at_a_time() {
    let reading = reading("", REMOTE);
    let answers = [(Kind::Quiet, "Cancel"), (Kind::Primary, "Check again")];
    let sheet = |name: &str, on| reading.sheet(soos_settings::entry(name).unwrap(), on);
    for sheet in [
        sheet("keys.seal", None),
        sheet("remote.allow_funnel", Some(true)),
    ] {
        assert!(sheet.steps.len() > 1);
        let question = Question {
            title: sheet.title.to_owned(),
            text: sheet.text.clone(),
            commands: &sheet.steps,
            answers: &answers,
            ..Question::default()
        };
        let mut bench = Bench::new(DESIGN, MotionPrefs::REDUCED);
        let mut ask = |page: &mut Page<'_>| dialogs::ask(page.ui.ctx(), page.grid.unit, &question);
        for _ in 0..3 {
            bench.show(&mut ask);
        }
        bench.picture(&format!("commands-{}", sheet.steps.len()));
        let copies: Vec<Rect> = bench
            .words()
            .into_iter()
            .filter_map(|(text, place)| (text == "Copy").then_some(place))
            .collect();
        let with_lines = sheet.steps.iter().filter(|(_, lines)| !lines.is_empty());
        assert_eq!(copies.len(), with_lines.count(), "{}", bench.said());
        assert!(!bench.said().contains("Copy command"));
        for (step, place) in copies.into_iter().enumerate() {
            let asked = bench.click_at(place.center(), &mut ask);
            assert_eq!(asked, Some(answers.len() + step));
        }
        assert_eq!(bench.click("Check again", &mut ask), Some(1));
    }
}

/// A question gives the keyboard to its first answer when it opens, also in the place of another
/// dialog, and takes it from nobody afterwards.
#[test]
fn test_dui110_a_question_after_another_dialog_has_the_keyboard() {
    let answers = [(Kind::Quiet, "Cancel"), (Kind::Primary, "Try again")];
    let question = Question {
        title: "Nothing was changed".to_owned(),
        answers: &answers,
        ..Question::default()
    };
    for waited in [false, true] {
        let mut bench = Bench::new(DESIGN, MotionPrefs::REDUCED);
        while waited && !bench.says("Waiting for your password") {
            bench.show(|page| dialogs::waiting(page.ui.ctx(), page.grid.unit, true));
        }
        let mut ask = |page: &mut Page<'_>| dialogs::ask(page.ui.ctx(), page.grid.unit, &question);
        for _ in 0..3 {
            bench.show(&mut ask);
        }
        assert_eq!(
            bench.key(Key::Enter, &mut ask),
            Some(0),
            "in its place: {waited}"
        );
        bench.key(Key::Tab, &mut ask);
        bench.show(&mut ask);
        assert_eq!(bench.key(Key::Enter, &mut ask), Some(1), "the choice stays");
    }
}

/// A PC where soos is turned off, the alarm still armed, and the Settings page on it.
fn turned_off(prefs: MotionPrefs) -> Settings {
    let mut settings = Settings::new(DESIGN, prefs);
    let mut read = reading(
        "",
        "rp_id = \"x\"\npassword_alerts = true\nring = true\nintruder_alarm = true\n",
    );
    for (name, on) in [("flag.disabled", false), ("alarm.armed", true)] {
        read.known.values.insert(name, Value::Switch(on));
    }
    settings.reading = Some(read);
    settings
}

/// What a row says about something that is on and does not work, for each section that has one.
const WARNINGS: [(&str, &str); 2] = [
    ("Unlocking", "Paused: Face unlock is off"),
    ("Protection", "Armed, but soos is turned off on this PC"),
];

/// DUI87: something that is on and does not work is a warning: it is at full strength while the page
/// still arrives, also when a search shows it. A row that waits for something else fades with its page.
#[test]
fn test_dui87_a_setting_that_does_not_work_is_whole_while_the_page_arrives() {
    let mut settings = turned_off(MotionPrefs::REDUCED);
    for (section, said) in WARNINGS {
        settings.open(section);
        assert!(settings.bench.says(said), "{}", settings.bench.said());
        for at in [0.0, 0.3, 0.5, 0.8] {
            settings.bench.veil = Veil::coming(at);
            settings.draw();
            assert!((settings.bench.strength(said) - 1.0).abs() < 1e-6, "{said}");
        }
        settings.bench.veil = Veil::FULL;
    }
    settings.write("Arm the alarm");
    settings.bench.veil = Veil::coming(0.0);
    settings.draw();
    assert!((settings.bench.strength(WARNINGS[1].1) - 1.0).abs() < 1e-6);

    // What only says that something else comes first is no warning.
    for section in ["Protection", "About"] {
        let mut quiet = Settings::still();
        quiet.open(section);
        quiet.bench.veil = Veil::coming(0.0);
        quiet.draw();
        let (page, words) = (quiet.page(), quiet.bench.words());
        assert!(!words.iter().any(|(_, place)| page.contains(place.center())));
    }
}

/// DUI87: the same when another section opens: what warns is there at once and at its place, and the
/// section that leaves does not cover it.
#[test]
fn test_dui87_a_setting_that_does_not_work_is_whole_when_its_section_opens() {
    for (section, said) in WARNINGS {
        let mut settings = turned_off(MotionPrefs::FULL);
        settings.open("About");
        assert!(settings.bench.says("Verified"));
        settings.click(section);
        let place = settings.place(said);
        assert!((settings.bench.strength(said) - 1.0).abs() < 1e-6, "{said}");
        assert!(
            !settings.bench.says("Verified"),
            "the old section is over it"
        );
        for _ in 0..60 {
            settings.draw();
            assert!((settings.bench.strength(said) - 1.0).abs() < 1e-6, "{said}");
            assert_eq!(settings.place(said), place, "{said} moves");
        }
    }
}

/// DUI127: each state of the code says what it is, offers what helps, and lets the person leave. The
/// symbol lies on white, its modules are whole pixels, and it is whole in the smallest window too.
#[test]
fn test_dui127_the_dialog_of_the_code() {
    let picture = || Picture::read(include_bytes!("../phone_code.txt")).unwrap();
    let four_minutes = Duration::from_millis(246_500);
    for (step, says, other) in [
        (Step::Preparing, "Making the code...", None),
        (
            Step::Code(picture()),
            "Valid for 4:07 at most. It works once.",
            None,
        ),
        (
            Step::Linked,
            "Done: a new passkey was registered. The page of this PC opens with it.",
            None,
        ),
        (
            Step::Expired,
            "This code has expired.",
            Some(("New code", LinkAnswer::Again)),
        ),
        (
            Step::Full,
            "~/.local/bin/soos-remote passkeys list",
            Some(("Copy", LinkAnswer::Copy(0))),
        ),
        (
            Step::Failed,
            "The code could not be made.",
            Some(("Try again", LinkAnswer::Again)),
        ),
    ] {
        for size in [DESIGN, [760.0, 560.0]] {
            let mut bench = Bench::new(size, MotionPrefs::REDUCED);
            let mut link = |page: &mut Page<'_>| {
                dialogs::link(page.ui.ctx(), page.grid.unit, &step, four_minutes)
            };
            for _ in 0..3 {
                assert_eq!(bench.show(&mut link), None);
            }
            bench.picture(
                &format!("link-{step:?}-{}", size[0]).replace("(Picture(<redacted>))", ""),
            );
            assert!(bench.says("Link a phone") && bench.says(says), "{says}");
            assert!(bench.cut().is_empty(), "{:?}", bench.cut());
            if let Some((text, answer)) = other {
                assert_eq!(bench.click(text, &mut link), Some(answer));
            }
            assert_eq!(bench.click("Close", &mut link), Some(LinkAnswer::Close));
            assert_eq!(bench.key(Key::Escape, &mut link), Some(LinkAnswer::Close));

            let window = Rect::from_min_size(pos2(0.0, 0.0), size.into());
            for place in bench.words().iter().map(|(_, place)| place) {
                assert!(window.contains_rect(*place), "{says}: {place:?}");
            }
            if matches!(step, Step::Code(_)) {
                scanned(&bench, &picture(), window);
            }
        }
    }
}

/// Reads the symbol back from the pixels of the frame, as a phone does.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "The points lie in the picture"
)]
fn scanned(bench: &Bench, picture: &Picture, window: Rect) {
    let meshes = bench.shapes().iter().filter_map(|clipped| {
        let Shape::Mesh(mesh) = &clipped.shape else {
            return None;
        };
        let dark = mesh
            .vertices
            .iter()
            .all(|v| v.color == soos_gui::theme::INK);
        (dark && !mesh.vertices.is_empty()).then(|| (mesh.calc_bounds(), clipped.clip_rect))
    });
    let (dark, clip) = meshes.reduce(|_, last| last).unwrap();
    assert!(clip.contains_rect(dark) && window.contains_rect(dark));
    // The symbol without its light edge of four modules.
    let side = picture.side();
    let module = dark.width() / (side - 8) as f32;
    assert!(module * bench.scale >= 2.0, "{module}");
    let from = dark.min - vec2(4.0, 4.0) * module;
    let image = bench.image();
    for (y, row) in picture.rows().enumerate() {
        for (x, dark) in row.iter().enumerate() {
            let at = (from + vec2(x as f32 + 0.5, y as f32 + 0.5) * module) * bench.scale;
            let place = (at.y as usize * image.width as usize + at.x as usize) * 4;
            let light = image.pixels[place..place + 3].iter().all(|c| *c > 240);
            let black = image.pixels[place..place + 3].iter().all(|c| *c < 60);
            assert!(if *dark { black } else { light }, "{x} {y}");
        }
    }
}

/// DUI131: each phone and each device has its row; the first one says how to link a phone.
#[test]
fn test_dui131_the_page_lists_the_phones_and_the_devices() {
    let mut settings = Settings::still();
    settings.open("Phone");
    assert!(settings.bench.says("Linked phones"));
    let two = phones(&[
        ("3f9a61c2", 1_700_000_000, "device-bound"),
        ("0badcafe", 1_700_086_400, "synced"),
    ]);
    let read = settings.reading.as_mut().unwrap();
    read.phones = Some(two.clone());
    read.known.facts.insert(Fact::PhoneLinked, true);
    read.devices = devices(&Says("1  push.example  created 1700000000\n"));
    settings.draw();
    settings.bench.picture("dui131-two");
    for said in [
        "Phone 1",
        "Phone 2",
        "Notification devices",
        "Sign out every phone",
        "Link another phone",
        "push.example, 14 Nov 2023",
    ] {
        assert!(
            settings.bench.says(said),
            "{said}:\n{}",
            settings.bench.said()
        );
    }
    for said in [
        "Linked on 14 Nov 2023, 3f9a61c2, on this phone only",
        "Linked on 15 Nov 2023, 0badcafe, synced with a cloud account",
    ] {
        assert!(
            settings.bench.said().contains(said),
            "{}",
            settings.bench.said()
        );
    }
    assert_eq!(
        settings.click("Unlink"),
        Some(Ask::UnlinkQuestion(two[0].print))
    );
    let forget = Ask::Phone(PhoneChange::Forget(1_700_000_000));
    assert_eq!(settings.click("Remove"), Some(forget));
    let out = Ask::Phone(PhoneChange::SignOut);
    assert_eq!(settings.click("Sign out"), Some(out));
    settings.busy = true;
    settings.draw();
    assert_eq!(settings.click("Unlink"), None);
    settings.busy = false;

    let read = settings.reading.as_mut().unwrap();
    read.phones = Some(Vec::new());
    read.devices = Some(Vec::new());
    read.known.facts.insert(Fact::PhoneLinked, false);
    settings.draw();
    settings.bench.picture("dui131-none");
    assert!(settings.bench.says("No phone linked"));
    for absent in ["Unlink", "Sign out", "Link another phone"] {
        assert!(!settings.bench.says(absent), "{absent}");
    }
    assert_eq!(settings.click("Show the code"), Some(Ask::LinkPhone));
}

/// DUI161: what waits for Save is said by its row and by the bar, which stays under every section and
/// covers no row; nothing else on the page pretends that it is so.
#[test]
fn test_dui161_the_bar_of_what_is_not_saved() {
    let wants = |settings: &mut Settings, name: &str, to| {
        let known = &settings.reading.as_ref().unwrap().known;
        settings
            .draft
            .want(known, soos_settings::entry(name).unwrap(), to);
    };
    let mut settings = Settings::still();
    settings.bench = Bench::new([DESIGN[0], 3400.0], MotionPrefs::REDUCED);
    settings.size = [DESIGN[0], 3400.0];
    settings.bench.scale = 1.0;
    settings.open("Protection");
    assert!(!settings.bench.says("Discard"));
    let title = "Face checks per minute";
    let tries = "pipeline.rate_limit.max_attempts";
    settings.bench.picture("dui161-before");
    assert_eq!(settings.at_the_end_of(title), Some(Ask::Number(tries, 42)));
    wants(&mut settings, tries, Value::Number(42));
    settings.draw();
    settings.draw();
    assert!(settings.bench.says("42"), "{}", settings.bench.said());
    assert!(settings.bench.says("Not saved yet"));
    assert!(settings.bench.says("1 change is not saved"));
    assert_eq!(settings.click("Save"), Some(Ask::SaveDraft));
    assert_eq!(settings.click("Discard"), Some(Ask::DiscardDraft));
    settings.bench.picture("dui161-protection");
    settings.busy = true;
    settings.draw();
    assert_eq!(settings.click("Save"), None);
    settings.busy = false;

    for size in [[900.0, 600.0], DESIGN, [3840.0, 2160.0]] {
        let mut settings = Settings::new(size, MotionPrefs::REDUCED);
        wants(&mut settings, tries, Value::Number(42));
        wants(&mut settings, "arrival", Value::Switch(false));
        for section in &SECTIONS {
            settings.open(section.title);
            let bar = settings.place("2 changes are not saved");
            let page = settings.page();
            assert!(page.contains_rect(bar), "{size:?}");
            for (text, place) in settings.bench.seen() {
                let there = page.contains(place.center()) && place.is_positive();
                let of_bar = ["Save", "Discard", "2 changes are not saved"];
                assert!(
                    !there || of_bar.contains(&text.as_str()) || place.max.y <= bar.min.y,
                    "{size:?} {}: {text} is under the bar",
                    section.title
                );
            }
        }
        settings.open("Unlocking");
        settings
            .bench
            .picture(&format!("dui161-{}x{}", size[0], size[1]));
    }
}

/// DUI161: a warning of a row is not replaced by "Not saved yet".
#[test]
fn test_dui161_a_warning_stays() {
    let mut settings = Settings::still();
    settings.bench = Bench::new([DESIGN[0], 3400.0], MotionPrefs::REDUCED);
    settings.size = [DESIGN[0], 3400.0];
    settings.bench.scale = 1.0;
    let known = &settings.reading.as_ref().unwrap().known;
    for (name, to) in [
        ("presence.absence_lock", Value::Switch(true)),
        ("flag.disabled", Value::Switch(false)),
    ] {
        settings
            .draft
            .want(known, soos_settings::entry(name).unwrap(), to);
    }
    assert_eq!(settings.draft.changes(known).len(), 2);
    settings.open("Auto-lock");
    settings.bench.picture("dui161-automatic-lock");
    let said = settings.near_the_row("Lock when I leave the camera");
    assert_eq!(said, "Paused: Face unlock is off");
}

/// DUI161: a text is given when the person leaves the field, not at each letter, whatever they click;
/// Escape gives it up, and more than the row holds is never given.
#[test]
fn test_dui161_a_text() {
    let mut settings = Settings::still();
    settings.reading = Some(reading("[lost_mode]\nlock_screen_sign = true\n", REMOTE));
    settings.bench = Bench::new([DESIGN[0], 3400.0], MotionPrefs::REDUCED);
    settings.size = [DESIGN[0], 3400.0];
    settings.bench.scale = 1.0;
    settings.open("Protection");
    let name = "lost_mode.lock_screen_contact";
    let types = |settings: &mut Settings, text: &str| {
        assert_eq!(settings.at_the_end_of("Your contact"), None);
        settings.bench.events.push(Event::Text(text.to_owned()));
        for _ in 0..2 {
            assert_eq!(settings.draw(), None);
        }
        let ctx = settings.bench.ctx.clone();
        assert_eq!(
            settings::take_text(&ctx, false),
            None,
            "nothing at a letter"
        );
    };
    let left = |settings: &Settings| settings::take_text(&settings.bench.ctx, false);
    types(&mut settings, "Call");
    settings.bench.picture("dui161-text");
    assert!(settings.bench.says("Call"));
    settings.key(Key::Enter);
    assert_eq!(left(&settings), Some((name, "Call".to_owned())));
    assert_eq!(left(&settings), None, "once");

    types(&mut settings, "Nobody");
    settings.key(Key::Escape);
    assert_eq!(left(&settings), None);
    settings.draw();
    assert!(!settings.bench.says("Nobody"));

    types(&mut settings, &"x".repeat(500));
    settings.key(Key::Enter);
    let text = left(&settings).unwrap().1;
    assert!(text.len() < 200, "{}", text.len());

    // A click on another row is not lost, nor is the text.
    types(&mut settings, "Desk 4");
    let wifi = settings.at_the_end_of("Protect the Wi-Fi connection");
    assert_eq!(wifi, Some(Ask::Turn("rule.network-lock", true)));
    assert_eq!(left(&settings), Some((name, "Desk 4".to_owned())));
    types(&mut settings, "Desk 5");
    let sign = settings.at_the_end_of("Say it on the lock screen");
    assert_eq!(sign, Some(Ask::Turn("lost_mode.lock_screen_sign", false)));
    assert_eq!(left(&settings), Some((name, "Desk 5".to_owned())));
    // Another section: the field is not there any more.
    types(&mut settings, "Desk 6");
    settings.click("Camera");
    settings.draw();
    assert_eq!(left(&settings), Some((name, "Desk 6".to_owned())));
}
