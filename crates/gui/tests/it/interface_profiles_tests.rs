//! The Profiles page (matrix DUI90 to DUI99): what was read is said, what was not is unknown, and
//! nothing asks for a password before a click.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "Contractual test suite utilizes direct assertions and exact values"
)]

use std::path::Path;
use std::time::Duration;

use eframe::egui::epaint::text::FontsView;
use eframe::egui::{pos2, vec2, Color32, Key, Pos2, Rect};
use soos_enrollment_cli::service::{
    EnrolledUserSummary, EMBEDDING_MODEL_VERSION, MODEL_ID_EMBEDDING,
};
use soos_gui::interface::grid::Grid;
use soos_gui::interface::profiles::{self, State, View};
use soos_gui::interface::shell::{Page, Veil};
use soos_gui::interface::Ask;
use soos_gui::local_time::Zone;
use soos_gui::motion::MotionPrefs;
use soos_gui::state::ProfilesGuiState;
use soos_inference_ort::EMBEDDING_DIMENSION;

use crate::common::page_bench::{Bench, DESIGN};

/// 24 December 2026, 15:00 in Paris: the day of the approved pictures.
const NOW: u64 = 1_798_120_800;
/// The start of that day.
const MIDNIGHT: u64 = NOW - 15 * 3600;
const DAY: u64 = 86_400;

const PROTECTED: &str = "They are kept in the system store. Your administrator password is needed \
                         to list them.";
const PROMISE: &str = "Enroll your face to unlock this PC without typing. It takes about twenty \
                       seconds, and your password always keeps working.";
const DEVELOPER: &str = "These profiles are for development. They do not unlock this PC.";
const ERASED: &str = "The file is overwritten, then removed. Some disks can keep a copy.";

fn person(uid: u32, name: &str, enrolled: u64) -> EnrolledUserSummary {
    EnrolledUserSummary {
        uid,
        username: name.to_owned(),
        model_id: MODEL_ID_EMBEDDING.to_owned(),
        model_version: EMBEDDING_MODEL_VERSION.to_owned(),
        enrollment_timestamp: enrolled,
        embedding_dim: EMBEDDING_DIMENSION,
    }
}

/// The same person, enrolled with a model that this version does not use.
fn older(person: EnrolledUserSummary) -> EnrolledUserSummary {
    EnrolledUserSummary {
        model_id: "another_model".to_owned(),
        model_version: "1.0.0".to_owned(),
        ..person
    }
}

/// The three people of the approved pictures.
fn three() -> Vec<EnrolledUserSummary> {
    vec![
        person(1000, "alice", 1_798_099_920),
        person(1001, "sam", 1_794_505_200),
        older(person(1002, "noa", 1_772_521_500)),
    ]
}

/// A zone file (TZif, second version): the clock is `first` seconds ahead, then as `changes` say,
/// then as `rule` says.
fn zone_file(first: i32, changes: &[(i64, i32)], rule: &str) -> Vec<u8> {
    let header = |changes: usize| {
        let mut out = b"TZif2".to_vec();
        out.extend([0; 15]);
        for count in [0, 0, 0, changes, changes + 1, 1] {
            out.extend((count as u32).to_be_bytes());
        }
        out
    };
    // The half with times of 32 bits: no change, one kind, one letter.
    let mut out = header(0);
    out.extend([0; 7]);
    out.extend(header(changes.len()));
    out.extend(changes.iter().flat_map(|(at, _)| at.to_be_bytes()));
    out.extend((1..=changes.len()).map(|kind| kind as u8));
    for ahead in [first]
        .into_iter()
        .chain(changes.iter().map(|change| change.1))
    {
        out.extend(ahead.to_be_bytes());
        out.extend([0, 0]);
    }
    out.push(0);
    out.extend(format!("\n{rule}\n").bytes());
    out
}

/// Paris: one hour ahead, two between 29 March and 25 October 2026.
const PARIS: [(i64, i32); 2] = [(1_774_746_000, 7200), (1_792_890_000, 3600)];
/// The rule of Paris for the years after the last change of its file.
const RULE: &str = "CET-1CEST,M3.5.0,M10.5.0/3";

fn paris() -> Zone {
    Zone::parse(&zone_file(3600, &PARIS, "CET-1")).unwrap()
}

/// The page with what `app.rs` gives it.
struct Profiles {
    bench: Bench,
    size: [f32; 2],
    people: Option<Vec<EnrolledUserSummary>>,
    unread: usize,
    shown: Option<u32>,
    readable: bool,
    developer: bool,
    busy: bool,
    now: u64,
    zone: Zone,
    state: State,
}

impl Profiles {
    /// The usual case: the system store, read behind the administrator password.
    fn new(size: [f32; 2], people: Option<Vec<EnrolledUserSummary>>) -> Self {
        let mut page = Self {
            bench: Bench::new(size, MotionPrefs::REDUCED),
            size,
            people,
            unread: 0,
            shown: None,
            readable: false,
            developer: false,
            busy: false,
            now: NOW,
            zone: paris(),
            state: State::default(),
        };
        page.draw();
        page
    }

    /// Draws twice, so that the layout has settled.
    fn draw(&mut self) -> Option<Ask> {
        let (bench, mut add) = self.parts();
        bench.show(&mut add).or(bench.show(&mut add))
    }

    fn click(&mut self, text: &str) -> Option<Ask> {
        self.draw();
        let (bench, add) = self.parts();
        bench.click(text, add)
    }

    fn click_at(&mut self, at: Pos2) -> Option<Ask> {
        self.draw();
        let (bench, add) = self.parts();
        bench.click_at(at, add)
    }

    fn hover(&mut self, at: Pos2) {
        let (bench, add) = self.parts();
        bench.hover(at, add);
    }

    fn key(&mut self, key: Key) -> Option<Ask> {
        let (bench, add) = self.parts();
        bench.key(key, add)
    }

    fn parts(&mut self) -> (&mut Bench, impl FnMut(&mut Page<'_>) -> Option<Ask> + '_) {
        let view = View {
            people: self.people.as_deref(),
            unread: self.unread,
            shown: self.shown,
            readable: self.readable,
            developer: self.developer,
            busy: self.busy,
            now: self.now,
            zone: &self.zone,
        };
        let state = &mut self.state;
        (&mut self.bench, move |page: &mut Page<'_>| {
            profiles::show(page, &view, state)
        })
    }

    fn grid(&self) -> Grid {
        Grid::new(Rect::from_min_size(Pos2::ZERO, self.size.into()), 0.0)
    }

    fn tile(&self, index: usize) -> Rect {
        self.grid().profiles().get(index)
    }

    /// The words that begin in tile `index`, with their places.
    fn words(&self, index: usize) -> Vec<(String, Rect)> {
        let tile = self.tile(index);
        let mut words = self.bench.words();
        words.retain(|(_, place)| tile.contains(place.center()));
        words
    }

    fn says_in(&self, index: usize, text: &str) -> bool {
        self.words(index).iter().any(|(said, _)| said == text)
    }

    /// The place of `text` in tile `index`.
    fn place(&self, index: usize, text: &str) -> Rect {
        let words = self.words(index);
        let found = words.iter().find(|(said, _)| said == text);
        found
            .unwrap_or_else(|| panic!("tile {index} does not say {text:?}: {words:?}"))
            .1
    }

    /// The width of the longest word of `text`, in the letters of a sentence.
    fn longest_word(&self, text: &str) -> f32 {
        let font = self.grid().unit.font(24.0);
        let width = |word: &str| {
            let (word, font) = (word.to_owned(), font.clone());
            let lay = |fonts: &mut FontsView<'_>| fonts.layout_no_wrap(word, font, Color32::BLACK);
            self.bench.ctx.fonts_mut(lay).size().x
        };
        text.split(' ').map(width).fold(0.0, f32::max)
    }

    fn assert_says(&self, texts: &[&str]) {
        for text in texts {
            assert!(
                self.bench.says(text),
                "{text:?} is missing:\n{}",
                self.bench.said()
            );
        }
    }

    fn assert_never_says(&self, texts: &[&str]) {
        for text in texts {
            let said = self.bench.said();
            assert!(!said.contains(text), "{text:?} is on screen:\n{said}");
        }
    }
}

#[test]
fn test_dui90_nothing_is_known_or_asked_before_a_click() {
    let mut page = Profiles::new(DESIGN, None);
    page.bench.picture("profiles-protected");
    page.assert_says(&[
        "Profiles are protected",
        PROTECTED,
        "Show profiles",
        "No profile selected",
        "The details of a profile appear here.",
        "Faces on this PC",
        "A numeric description, never a picture.",
        "Encrypted",
    ]);
    // Not known is neither "nobody" nor a number.
    page.assert_never_says(&[
        "No one is enrolled",
        "No face",
        "0 face",
        "Refresh",
        "Account",
    ]);
    for _ in 0..100 {
        assert_eq!(page.draw(), None, "an open page asks for nothing");
    }
    let lock = page.tile(2).center() + vec2(0.0, 40.0);
    assert_eq!(page.click("Show profiles"), Some(Ask::ListProfiles));
    assert_eq!(page.click_at(lock), Some(Ask::ListProfiles));

    // One question at a time.
    page.busy = true;
    assert_eq!(page.click("Show profiles"), None);
    assert_eq!(page.click_at(lock), None);
}

#[test]
fn test_dui90_a_store_that_cannot_be_read_is_not_an_empty_one() {
    let mut page = Profiles::new(DESIGN, None);
    page.readable = true;
    page.draw();
    page.bench.picture("profiles-unreadable");
    page.assert_says(&["The profiles could not be read", "Faces on this PC"]);
    page.assert_never_says(&["No one is enrolled", "administrator", "No face"]);
    assert_eq!(page.click("Refresh"), Some(Ask::ListProfiles));

    // An error is there on the first frame of a change of page; the rest of the page fades in.
    page.bench.veil = Veil::coming(0.0);
    page.draw();
    page.assert_says(&["The profiles could not be read", "Refresh"]);
    page.assert_never_says(&["Faces on this PC", "No profile selected"]);
    // It leaves with the page: nothing of it stays on the page that arrives.
    page.bench.veil = Veil::going(1.0);
    let (bench, mut add) = page.parts();
    bench.show(|leaving| {
        leaving.ui.disable();
        add(leaving)
    });
    assert_eq!(bench.said(), "");
}

#[test]
fn test_dui91_an_empty_list_offers_to_enroll() {
    let mut page = Profiles::new(DESIGN, Some(Vec::new()));
    page.bench.picture("profiles-empty");
    page.assert_says(&[
        "No one is enrolled yet",
        PROMISE,
        "Enroll a face",
        "No profile selected",
        "The details of a profile appear here.",
        "No face on this PC",
        "A numeric description, never a picture.",
    ]);
    page.assert_never_says(&["protected", "Account", "Pick someone"]);
    let plus = page.tile(2).center() + vec2(0.0, 40.0);
    assert_eq!(page.click("Enroll a face"), Some(Ask::Enroll(None)));
    assert_eq!(page.click_at(plus), Some(Ask::Enroll(None)));

    // Somebody who was enrolled without this window since is found with Refresh, as before.
    assert_eq!(page.click("Refresh"), Some(Ask::ListProfiles));
    page.busy = true;
    assert_eq!(page.click("Refresh"), None);
}

/// With `--dev-store` no sentence promises to unlock this PC, whatever the state and the person.
#[test]
fn test_dui91_a_developer_store_never_promises_to_unlock() {
    for (people, shown) in [
        (Vec::new(), None),
        (three(), None),
        (three(), Some(1000)),
        (three(), Some(1002)),
    ] {
        let mut page = Profiles::new(DESIGN, Some(people));
        (page.readable, page.developer, page.shown) = (true, true, shown);
        page.draw();
        page.assert_says(&[DEVELOPER]);
        let others = page.bench.said().replace(DEVELOPER, "");
        assert!(!others.contains("nlock"), "{others}");
        page.assert_never_says(&["The people this PC recognizes."]);
    }
}

/// DUI87: "Enroll again" is a warning: it is at full strength while the page still arrives.
#[test]
fn test_dui87_a_profile_to_make_again_is_at_full_strength_while_the_page_arrives() {
    for (people, shown, tiles) in [
        (three(), Some(1002), vec![0, 1]),
        (three(), Some(1000), vec![0]),
    ] {
        let mut page = Profiles::new(DESIGN, Some(people));
        page.shown = shown;
        page.bench.veil = Veil::coming(0.0);
        page.draw();
        for tile in 0..2 {
            assert_eq!(
                !page.words(tile).is_empty(),
                tiles.contains(&tile),
                "tile {tile} with {shown:?}"
            );
        }
        assert!((page.bench.strength("Enroll again") - 1.0).abs() < 1e-6);
    }
}

#[test]
fn test_dui92_the_list_says_the_facts_of_each_person() {
    let mut page = Profiles::new(DESIGN, Some(three()));
    page.bench.picture("profiles-nobody-chosen");
    page.assert_says(&["Profiles", "The people this PC recognizes."]);
    let rows = [
        ["alice", "1000", "SFace 2.0", "24 Dec 2026, 09:12", "Ready"],
        ["sam", "1001", "SFace 2.0", "12 Nov 2026, 18:40", "Ready"],
        [
            "noa",
            "1002",
            "Older model",
            "3 Mar 2026, 08:05",
            "Enroll again",
        ],
    ];
    let heads =
        ["Account", "User ID", "Model", "Enrolled", "Status"].map(|head| page.place(0, head));
    for (index, row) in rows.iter().enumerate() {
        // The rows are 112 high under a header of 58.
        let middle = heads[0].center().y
            + page
                .grid()
                .unit
                .px(29.0 + 56.0 + 112.0 * index as f32 + 0.75);
        for (cell, head) in row.iter().zip(heads) {
            let on_row = |place: &Rect| (place.center().y - middle).abs() < 2.0;
            let words = page.words(0);
            let found = words
                .iter()
                .find(|(said, place)| said == cell && on_row(place));
            let place = found
                .unwrap_or_else(|| panic!("{cell:?} is not on row {index}"))
                .1;
            assert!(
                place.min.x >= head.min.x - 1.0,
                "{cell:?} stands under its title"
            );
        }
        assert_eq!(
            page.click_at(pos2(heads[2].min.x, middle)),
            Some(Ask::ShowPerson(1000 + index as u32)),
            "the whole row answers"
        );
    }
    // Dates, not seconds; and nothing that no profile holds.
    page.assert_never_says(&["1798099920", "Samples", "angles"]);

    assert_eq!(page.click("Refresh"), Some(Ask::ListProfiles));
    assert_eq!(page.click("Enroll a face"), Some(Ask::Enroll(None)));
    page.busy = true;
    assert_eq!(
        page.click("Refresh"),
        None,
        "one password question at a time"
    );
}

/// The rule is the one of Live and of `soos-enroll`: another model or another length cannot be
/// compared. The version is said as it was read.
#[test]
fn test_dui92_another_model_is_an_older_one() {
    let newer = EnrolledUserSummary {
        model_version: "2.1.7".to_owned(),
        ..person(1, "ann", NOW)
    };
    let longer = EnrolledUserSummary {
        embedding_dim: 512,
        ..person(1, "ann", NOW)
    };
    for (person, model, state) in [
        (person(1, "ann", NOW), "SFace 2.0", "Ready"),
        (newer, "SFace 2.1", "Ready"),
        (longer, "Older model", "Enroll again"),
        (older(person(1, "ann", NOW)), "Older model", "Enroll again"),
    ] {
        let mut page = Profiles::new(DESIGN, Some(vec![person]));
        page.shown = Some(1);
        page.draw();
        for tile in [0, 1] {
            assert!(page.says_in(tile, model) && page.says_in(tile, state));
        }
        assert_eq!(page.says_in(2, "Enroll again"), state == "Enroll again");
    }
    // The name belongs to this model: a new model brings its own.
    assert!(MODEL_ID_EMBEDDING.starts_with("sface"));
}

#[test]
fn test_dui93_the_details_offer_only_what_can_be_done() {
    let mut page = Profiles::new(DESIGN, Some(three()));
    assert!(page.says_in(1, "No profile selected"));
    assert!(page.says_in(1, "Pick someone in the list to see the details."));

    // Behind the administrator password the template cannot be read: no comparison is offered.
    page.shown = Some(1000);
    page.draw();
    page.bench.picture("profiles-details-protected");
    for said in [
        "alice",
        "User 1000",
        "Status",
        "Ready",
        "Recognition model",
        "SFace 2.0",
        "Enrolled",
        "24 Dec 2026",
        "Enroll again",
        "Delete",
        ERASED,
    ] {
        assert!(page.says_in(1, said), "{said:?} is missing");
    }
    page.assert_never_says(&["Test live", "Samples"]);
    let enroll = page.place(1, "Enroll again").center();
    assert_eq!(
        page.click_at(enroll),
        Some(Ask::Enroll(Some("alice".to_owned())))
    );
    assert_eq!(page.click("Delete"), Some(Ask::DeleteQuestion(1000)));
    let (delete, erased) = (page.place(1, "Delete"), page.place(1, ERASED));
    assert!(delete.max.y < erased.min.y, "the sentence is under Delete");

    page.readable = true;
    page.draw();
    page.bench.picture("profiles");
    assert_eq!(page.click("Test live"), Some(Ask::TestLive(1000)));

    // An older profile has nothing to compare with.
    page.shown = Some(1002);
    page.draw();
    page.bench.picture("profiles-older");
    assert_eq!(page.click("Test live"), None);
    // The words of the button, not the state above it.
    let mut words = page.words(1);
    words.retain(|(said, _)| said == "Enroll again");
    let lowest = |a: &(String, Rect), b: &(String, Rect)| a.1.min.y.total_cmp(&b.1.min.y);
    let button = words.into_iter().max_by(lowest).unwrap().1;
    assert_eq!(
        page.click_at(button.center()),
        Some(Ask::Enroll(Some("noa".to_owned())))
    );

    // The question before deleting waits for the password window that is open.
    page.busy = true;
    assert_eq!(page.click("Delete"), None);

    // Somebody who left the list has no details.
    page.shown = Some(4242);
    page.draw();
    assert!(page.says_in(1, "No profile selected"));
}

/// The age of a profile is that of the calendar of this PC, and only a time that can be true has one.
#[test]
fn test_dui94_today_is_true_and_an_impossible_time_has_no_age() {
    let ages = [
        // Half past midnight here is still yesterday in UTC.
        (MIDNIGHT + 1800, MIDNIGHT + DAY - 1, "Today"),
        (NOW, NOW, "Today"),
        // Two minutes can be a day.
        (MIDNIGHT - 60, MIDNIGHT + 60, "1 day ago"),
        (MIDNIGHT - 1, MIDNIGHT + DAY - 1, "1 day ago"),
        (NOW - 2 * DAY, NOW, "2 days ago"),
        (NOW - 13 * DAY, NOW, "13 days ago"),
        (NOW - 14 * DAY, NOW, "2 weeks ago"),
        (NOW - 42 * DAY, NOW, "6 weeks ago"),
        (NOW - 69 * DAY, NOW, "10 weeks ago"),
        (NOW - 70 * DAY, NOW, "2 months ago"),
        (NOW - 296 * DAY, NOW, "9 months ago"),
    ];
    let age_in = |zone: &Zone, enrolled, now| {
        let mut page = Profiles::new(DESIGN, Some(vec![person(1000, "alice", enrolled)]));
        page.now = now;
        page.zone = zone.clone();
        page.draw();
        // The age is the lowest text of the tile.
        let words = page.words(2);
        let foot = |word: &&(String, Rect)| word.1.max.y as i32;
        words.iter().max_by_key(foot).unwrap().0.clone()
    };
    let here = paris();
    let age_of = |enrolled, now| age_in(&here, enrolled, now);
    for (enrolled, now, age) in ages {
        assert_eq!(age_of(enrolled, now), age);
    }
    // Where the calendar of this PC is not known, "Today" could be false: the date is said.
    let unknown = Zone::parse(&zone_file(3600, &PARIS, RULE)).unwrap();
    for enrolled in [NOW, MIDNIGHT + 1800] {
        assert!(age_in(&unknown, enrolled, NOW).ends_with("Dec 2026 UTC"));
    }
    // Not come yet, before soos existed, or a PC whose own clock is wrong: the date that was
    // read, and no age.
    for (enrolled, now, date) in [
        (NOW + 1, NOW, "24 Dec 2026"),
        (NOW + 400 * DAY, NOW, "28 Jan 2028"),
        (0, NOW, "1 Jan 1970"),
        (1_577_836_799 - 3600, NOW, "31 Dec 2019"),
        (NOW, 0, "24 Dec 2026"),
        (0, 0, "1 Jan 1970"),
    ] {
        assert_eq!(age_of(enrolled, now), date);
    }
}

/// Seven people: the five newest have a pipe, the newest first and tallest.
#[test]
fn test_dui95_the_newest_faces_stand_and_the_newest_is_the_tallest() {
    let days = [150, 1, 400, 0, 30, 90, 10];
    let people: Vec<_> = days
        .iter()
        .zip(["ada", "ben", "cy", "dov", "eli", "fay", "gus"])
        .enumerate()
        .map(|(index, (days, name))| person(1000 + index as u32, name, NOW - days * DAY))
        .collect();
    let mut page = Profiles::new(DESIGN, Some(people));
    page.bench.picture("profiles-seven");
    assert!(page.says_in(2, "7 faces on this PC"));
    assert!(page.says_in(2, "The newest stands tallest."));

    let unit = page.grid().unit;
    let foot = page.tile(2).max.y - unit.px(15.4);
    // The initial stands 26 + 32 under the top of its pipe.
    let height = |name: &str| foot - page.place(2, name).center().y + unit.px(58.0);
    let whole = height("D");
    let mut left = f32::MIN;
    for (initial, days) in [("D", 0), ("B", 1), ("G", 10), ("E", 30), ("F", 90)] {
        let place = page.place(2, initial);
        assert!(place.min.x > left, "{initial} stands after a newer one");
        left = place.max.x;
        let wanted = whole * (0.58 + 0.42 * (-(days as f32) / 150.0).exp());
        assert!(
            (height(initial) - wanted).abs() < 1.0,
            "{initial}: {} instead of {wanted}",
            height(initial)
        );
    }
    for left_out in ["ada", "cy"] {
        assert!(
            !page.says_in(2, left_out),
            "{left_out} is not among the five"
        );
    }
    let gus = page.place(2, "gus").center();
    assert_eq!(page.click_at(gus), Some(Ask::ShowPerson(1006)));
    let plus = pos2(page.tile(2).max.x - unit.px(60.0), foot - unit.px(150.0));
    assert_eq!(page.click_at(plus), Some(Ask::Enroll(None)));

    // One pipe is not the tallest of anything.
    let page = Profiles::new(DESIGN, Some(vec![person(1000, "alice", NOW)]));
    assert!(page.says_in(2, "1 face on this PC"));
    assert!(page.says_in(2, "A numeric description, never a picture."));

    // One that could not be read has no pipe and no row, but it is on this PC.
    let mut page = Profiles::new(DESIGN, Some(vec![person(1000, "alice", NOW)]));
    page.unread = 1;
    page.draw();
    assert!(page.says_in(2, "2 faces on this PC"));
    assert!(page.says_in(2, "A numeric description, never a picture."));

    // A time that cannot be true is not the newest one.
    let page = Profiles::new(
        DESIGN,
        Some(vec![
            person(1000, "zed", NOW + 9 * DAY),
            person(1001, "ann", NOW - 300 * DAY),
        ]),
    );
    let (zed, ann) = (page.place(2, "Z"), page.place(2, "A"));
    assert!(ann.max.x < zed.min.x && ann.min.y < zed.min.y);
}

#[test]
fn test_dui96_dates_follow_the_clock_of_this_pc_or_say_that_they_do_not() {
    let zone = paris();
    for (at, minute) in [
        (1_798_099_920, "24 Dec 2026, 09:12"),
        // Summer: two hours ahead, from the second of the change on.
        (1_774_745_999, "29 Mar 2026, 01:59"),
        (1_774_746_000, "29 Mar 2026, 03:00"),
        (1_792_889_999, "25 Oct 2026, 02:59"),
        (1_792_890_000, "25 Oct 2026, 02:00"),
        (0, "1 Jan 1970, 01:00"),
        (946_681_200, "1 Jan 2000, 00:00"),
        (951_868_800, "1 Mar 2000, 01:00"),
        (1_709_208_000, "29 Feb 2024, 13:00"),
    ] {
        assert_eq!(zone.date(at).minute(), minute);
    }
    // West of UTC and half an hour off.
    let new_york = Zone::parse(&zone_file(-18_000, &[], "EST5")).unwrap();
    assert_eq!(new_york.date(0).minute(), "31 Dec 1969, 19:00");
    let india = Zone::parse(&zone_file(19_800, &[], "IST-5:30")).unwrap();
    assert_eq!(india.date(0).minute(), "1 Jan 1970, 05:30");

    // After the last change of a file that ends with a rule the hour is that of UTC, and says so.
    let ruled = Zone::parse(&zone_file(3600, &PARIS, RULE)).unwrap();
    assert_eq!(ruled.date(1_792_889_999).minute(), "25 Oct 2026, 02:59");
    assert_eq!(ruled.date(1_798_099_920).minute(), "24 Dec 2026, 08:12 UTC");
    assert_eq!(ruled.date(1_798_099_920).day(), "24 Dec 2026 UTC");
    let _ = zone.date(u64::MAX).minute();
}

/// Without a zone file the clock of a PC is in UTC. With a file that cannot be used it is not
/// known, and the dates say so.
#[test]
fn test_dui96_a_missing_zone_file_is_utc_and_a_useless_one_is_unknown() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("localtime");
    let minute = |path: &Path| Zone::read(path).date(1_798_099_920).minute();
    assert_eq!(minute(&file), "24 Dec 2026, 08:12");
    std::fs::write(&file, zone_file(3600, &PARIS, "CET-1")).unwrap();
    assert_eq!(minute(&file), "24 Dec 2026, 09:12");
    for damaged in [Vec::new(), b"Europe/Paris\n".to_vec(), vec![0; 1 << 20]] {
        std::fs::write(&file, damaged).unwrap();
        assert_eq!(minute(&file), "24 Dec 2026, 08:12 UTC");
    }
    assert_eq!(minute(folder.path()), "24 Dec 2026, 08:12 UTC");
}

#[test]
fn test_dui96_a_damaged_zone_file_is_refused_and_never_breaks_the_page() {
    let whole = zone_file(3600, &PARIS, RULE);
    assert!(Zone::parse(&whole).is_some());
    for length in 0..whole.len() {
        assert_eq!(Zone::parse(&whole[..length]), None, "cut at {length}");
    }
    for index in 0..whole.len() {
        for value in [0, 1, 0x7f, 0xff] {
            let mut damaged = whole.clone();
            damaged[index] = value;
            if let Some(zone) = Zone::parse(&damaged) {
                for at in [0, NOW, u64::MAX] {
                    let _ = (zone.date(at).day(), zone.date(at).minute());
                }
            }
        }
    }
    assert_eq!(Zone::parse(b"TZif1"), None);
    // The times of the first version have 32 bits: such a file is not read.
    let mut old = whole;
    old[4] = 0;
    assert_eq!(Zone::parse(&old), None);
}

/// Forty people: the list scrolls in its tile, and the keyboard goes through all of it.
#[test]
fn test_dui97_the_keyboard_reaches_and_chooses_every_row() {
    let people: Vec<_> = (0..40)
        .map(|index| {
            person(
                2000 + index,
                &format!("user{index:02}"),
                NOW - DAY * u64::from(index),
            )
        })
        .collect();
    let mut page = Profiles::new(DESIGN, Some(people));
    page.shown = Some(2002);
    page.draw();
    page.bench.picture("profiles-forty");
    let list = page.tile(0);
    let names = |page: &Profiles| {
        let mut names: Vec<(String, Rect)> = page.words(0);
        names.retain(|(said, _)| said.starts_with("user"));
        names
    };
    let first = names(&page);
    assert!(
        first.len() < 12 && first[0].0 == "user00",
        "only the rows in the tile are drawn: {first:?}"
    );
    assert!(page.says_in(0, "Account"), "the titles stay");

    // From left to right and down: Refresh, Enroll a face, then the rows.
    for asked in [
        Ask::ListProfiles,
        Ask::Enroll(None),
        Ask::ShowPerson(2000),
        Ask::ShowPerson(2001),
    ] {
        assert_eq!(page.key(Key::Tab), None);
        assert_eq!(page.key(Key::Enter), Some(asked));
    }
    for _ in 0..38 {
        assert_eq!(page.key(Key::Tab), None);
    }
    page.draw();
    page.bench.picture("profiles-forty-keyboard");
    let last = page.place(0, "user39");
    assert!(
        list.contains_rect(last.expand(page.grid().unit.px(20.0))),
        "the row that has the keyboard is in sight"
    );
    assert!(page.says_in(0, "Account"), "the titles stay");
    assert_eq!(page.key(Key::Enter), Some(Ask::ShowPerson(2039)));
    assert_eq!(page.key(Key::Space), Some(Ask::ShowPerson(2039)));

    // The arrows go from row to row, and the list follows them back to the top.
    for _ in 0..39 {
        assert_eq!(page.key(Key::ArrowUp), None);
    }
    page.draw();
    assert!(list.contains_rect(page.place(0, "user00")));
    assert_eq!(page.key(Key::Enter), Some(Ask::ShowPerson(2000)));
}

/// Names and numbers that are longer than their places.
fn long() -> Vec<EnrolledUserSummary> {
    [
        "maximilian-alexander",
        "bartholomew.christopherson",
        "wm",
        "x",
        "guest-account-of-the-library-01",
    ]
    .iter()
    .enumerate()
    .map(|(index, name)| {
        let person = person(
            4_294_967_290 + index as u32,
            name,
            NOW - DAY * index as u64 * 30,
        );
        if index == 1 {
            older(person)
        } else {
            person
        }
    })
    .collect()
}

/// What the smallest window cuts can be read under the pointer, and so can what has no room of its
/// own: the exact model.
#[test]
fn test_dui98_a_text_that_is_cut_can_be_read() {
    let mut page = Profiles::new([900.0, 600.0], Some(long()));
    page.shown = Some(4_294_967_294);
    page.draw();
    let whole = "guest-account-of-the-library-01";
    let row = page.place(0, whole).center();
    let title = page.place(1, whole).center();
    let model = page.place(1, "Recognition model").center();
    let pipe = page.place(2, "G").center();
    let exact = format!(
        "Model {MODEL_ID_EMBEDDING}, version {EMBEDDING_MODEL_VERSION}, dimension \
         {EMBEDDING_DIMENSION}"
    );
    for (at, text) in [
        (
            row,
            "guest-account-of-the-library-01, user 4294967294, SFace 2.0, enrolled 26 Aug 2026, \
             16:00, Ready",
        ),
        (title, whole),
        (model, &exact),
        (
            pipe,
            "guest-account-of-the-library-01, enrolled: 3 months ago. Ready",
        ),
    ] {
        let count = |page: &Profiles| {
            let words = page.bench.words();
            words.iter().filter(|(said, _)| said == text).count()
        };
        let before = count(&page);
        page.hover(at);
        assert_eq!(count(&page), before + 1, "{text:?}:\n{}", page.bench.said());
        page.hover(Pos2::ZERO);
    }
}

/// From the smallest window on, every text is inside its tile, none covers another, and no word is
/// broken at the end of a line.
#[test]
fn test_dui98_nothing_overlaps_or_leaves_its_tile() {
    let long = long();
    let states = [
        ("protected", None, None),
        ("empty", Some(Vec::new()), None),
        ("list", Some(three()), Some(1000)),
        ("older", Some(three()), Some(1002)),
        ("long", Some(long.clone()), Some(long[4].uid)),
    ];
    for size in [
        [900.0, 600.0],
        [1120.0, 780.0],
        [1800.0, 700.0],
        [900.0, 1400.0],
        DESIGN,
        [2560.0, 1440.0],
        [3440.0, 1400.0],
        [3840.0, 2160.0],
    ] {
        for (name, people, shown) in &states {
            for (readable, developer) in [(false, false), (true, true)] {
                let mut page = Profiles::new(size, people.clone());
                (page.readable, page.developer, page.shown) = (readable, developer, *shown);
                page.draw();
                // What a glyph keeps free on its two sides grows with the letters.
                let sides = page.grid().unit.line(4.0);
                if size[0] < DESIGN[0] && size[1] < DESIGN[1] * 1.1 && readable == developer {
                    let store = if developer { "-dev" } else { "" };
                    page.bench
                        .picture(&format!("profiles-{}-{name}{store}", size[0]));
                }
                let mut count = 0;
                for (index, tile) in page.grid().profiles().iter().enumerate() {
                    let words = page.words(index);
                    count += words.len();
                    for (at, (said, place)) in words.iter().enumerate() {
                        assert!(
                            tile.expand(0.5).contains_rect(*place),
                            "{size:?} {name}: {said:?} leaves tile {index}: {place:?} {tile:?}"
                        );
                        assert!(
                            !said.contains(' ') || place.width() + sides >= page.longest_word(said),
                            "{size:?} {name}: a word of {said:?} is broken"
                        );
                        for (other, there) in &words[at + 1..] {
                            let both = place.intersect(*there);
                            assert!(
                                both.width() <= 0.5 || both.height() <= 1.0,
                                "{size:?} {name}: {said:?} {place:?} covers {other:?} {there:?}"
                            );
                        }
                    }
                }
                assert_eq!(count, page.bench.words().len(), "{size:?}: words outside");
            }
        }
    }
}

#[test]
fn test_dui99_a_page_at_rest_asks_for_no_repaint() {
    // Reduced motion: the first frame is the last one, also after a choice.
    let mut page = Profiles::new(DESIGN, Some(three()));
    assert_eq!(page.bench.repaint, Duration::MAX);
    page.shown = Some(1002);
    {
        let (bench, mut add) = page.parts();
        bench.show(&mut add);
        let at_once = bench.words();
        bench.show(&mut add);
        assert_eq!(bench.repaint, Duration::MAX);
        assert_eq!(bench.words(), at_once);
    }

    // Full motion: the pipes change their look, then only the light of the cascade goes on.
    page.bench = Bench::new(DESIGN, MotionPrefs::FULL);
    page.shown = None;
    page.draw();
    page.shown = Some(1000);
    page.draw();
    assert_eq!(page.bench.repaint, Duration::ZERO, "the pipe turns blue");
    for _ in 0..60 {
        page.draw();
    }
    assert!(
        page.bench.repaint >= Duration::from_millis(20),
        "{:?}",
        page.bench.repaint
    );
}

/// The page draws. It reads nothing, starts nothing, writes nothing down.
#[test]
fn test_dui99_the_page_only_draws() {
    let source = include_str!("../../src/interface/profiles.rs");
    for forbidden in [
        "std::fs",
        "std::process",
        "std::thread",
        "SystemTime",
        "Instant",
        "Command",
        "tracing",
        "GuiStore",
        "biometric_store",
        "submit",
        ".enroll(",
        ".delete(",
    ] {
        assert!(!source.contains(forbidden), "found {forbidden:?}");
    }
    // What the page is given: the list only once it was read, and the clock of this PC.
    let app = include_str!("../../src/app.rs");
    let arm = &app[app.find("AppTab::Profiles => {").unwrap()..];
    let arm = &arm[..arm.find("profiles::show(").unwrap()];
    assert!(arm.contains(".is_listed()") && arm.contains(".then_some("));
    assert!(arm.contains("readable: self.store.local().is_some()"));
    assert!(arm.contains("matches!(self.store, GuiStore::Developer { .. })"));
}

/// After a save the list on screen follows: the new profile takes the place of the older one.
#[test]
fn test_dui99_a_saved_profile_takes_its_place_in_the_list() {
    let mut profiles = ProfilesGuiState {
        profiles: three(),
        ..ProfilesGuiState::default()
    };
    profiles.note_saved(person(1002, "noa", NOW));
    profiles.note_saved(person(999, "robin", NOW));
    let mut page = Profiles::new(DESIGN, Some(profiles.profiles));
    page.draw();
    assert!(page.says_in(2, "4 faces on this PC"));
    page.assert_never_says(&["Older model", "Enroll again"]);
    let line = |name: &str| page.place(0, name).center().y;
    assert!(line("robin") < line("alice") && line("sam") < line("noa"));
}

/// The window as `app.rs` wires it, over a store of the test.
#[cfg(feature = "readme-capture")]
mod window {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Instant;

    use eframe::App as _;
    use soos_biometric_store::{BiometricStore, BiometricTemplate, MasterKey, TEMPLATE_EXTENSION};
    use soos_gui::app::capture::{
        capture_app, worker_channels, CaptureScene, CAPTURE_ENROLLED_AT_UNIX_S,
    };
    use soos_gui::app::SoosApp;
    use soos_gui::feature_control::{FeatureAction, FeatureExecutor, FeatureOutcome, FeaturePaths};
    use soos_gui::onboarding::FeatureSnapshot;
    use soos_gui::store_mode::GuiStore;
    use soos_settings::Value;
    use soos_test_fixtures::readme::create_placeholder_face_frame;
    use tempfile::TempDir;
    use zeroize::Zeroizing;

    use super::*;

    /// Accounts that no PC has, so their names are their numbers.
    const UIDS: [u32; 2] = [3_999_999_001, 3_999_999_002];

    /// A store with a profile of each of [`UIDS`].
    struct Store {
        folder: TempDir,
        store: Arc<BiometricStore>,
    }

    impl Store {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let key = MasterKey::generate().unwrap();
            let store = Arc::new(BiometricStore::new(folder.path().join("store"), key).unwrap());
            for uid in UIDS {
                let template = BiometricTemplate::new(
                    uid,
                    MODEL_ID_EMBEDDING.to_owned(),
                    EMBEDDING_MODEL_VERSION.to_owned(),
                    CAPTURE_ENROLLED_AT_UNIX_S,
                    Zeroizing::new(vec![0.1; EMBEDDING_DIMENSION]),
                );
                store.enroll(&template.unwrap()).unwrap();
            }
            Self { folder, store }
        }

        fn file(&self, uid: u32) -> PathBuf {
            let name = format!("{uid}{TEMPLATE_EXTENSION}");
            self.folder.path().join("store").join(name)
        }

        fn window(&self, scene: CaptureScene) -> Window {
            Window::new(scene, GuiStore::System(Arc::clone(&self.store)))
        }
    }

    struct Window {
        bench: Bench,
        app: SoosApp,
    }

    impl Window {
        fn new(scene: CaptureScene, store: GuiStore) -> Self {
            let bench = Bench::new(DESIGN, MotionPrefs::REDUCED);
            let cc = eframe::CreationContext::_new_kittest(bench.ctx.clone());
            let frame = create_placeholder_face_frame(640, 480);
            let app = capture_app(&cc, scene, &frame).unwrap().with_store(store);
            let mut window = Self { bench, app };
            window.draw();
            window
        }

        fn draw(&mut self) {
            let (bench, mut add) = self.parts();
            bench.show(&mut add);
            bench.show(&mut add);
        }

        fn click(&mut self, text: &str) {
            let at = self.bench.place(text).center();
            self.click_at(at);
        }

        fn click_at(&mut self, at: Pos2) {
            let (bench, add) = self.parts();
            bench.click_at(at, add);
            self.draw();
        }

        fn parts(&mut self) -> (&mut Bench, impl FnMut(&mut Page<'_>) -> Option<()> + '_) {
            let app = &mut self.app;
            let mut frame = eframe::Frame::_new_kittest();
            (&mut self.bench, move |page: &mut Page<'_>| {
                let ctx = page.ui.ctx().clone();
                app.logic(&ctx, &mut frame);
                app.ui(page.ui, &mut frame);
                None
            })
        }

        fn assert_says(&self, texts: &[&str], never: &[&str]) {
            let said = self.bench.said();
            for text in texts {
                assert!(self.bench.says(text), "{text:?} is missing:\n{said}");
            }
            for text in never {
                assert!(!said.contains(text), "{text:?} is on screen:\n{said}");
            }
        }
    }

    /// A profile that cannot be read is named and counted. Refresh says "up to date" only once it
    /// can be read again, and then nothing is left of the failure.
    #[test]
    fn test_dui90_a_damaged_profile_is_said_until_it_can_be_read() {
        let store = Store::new();
        let [first, second] = UIDS.map(|uid| uid.to_string());
        let lost = format!("The profile of {second} could not be read.");
        let whole = std::fs::read(store.file(UIDS[1])).unwrap();
        std::fs::write(store.file(UIDS[1]), b"damaged").unwrap();

        let mut window = store.window(CaptureScene::Profiles);
        window.assert_says(&[&lost, &first, "2 faces on this PC"], &[]);
        window.click("Refresh");
        window.assert_says(&[&lost, &first, "2 faces on this PC"], &["List up to date"]);

        std::fs::write(store.file(UIDS[1]), whole).unwrap();
        window.click("Refresh");
        window.assert_says(
            &["List up to date", &first, &second, "2 faces on this PC"],
            &["could not be read"],
        );
    }

    /// When not one profile can be read nobody knows who is enrolled: no page says "no one".
    #[test]
    fn test_dui90_a_damaged_store_is_never_shown_as_an_empty_one() {
        let store = Store::new();
        let mut window = store.window(CaptureScene::Profiles);
        window.assert_says(&["2 faces on this PC"], &["could not be read"]);
        for uid in UIDS {
            std::fs::write(store.file(uid), b"damaged").unwrap();
        }
        let lost = "The profiles of 3999999001, 3999999002 could not be read.";
        let never = ["No one is enrolled", "No face", "administrator"];
        window.click("Refresh");
        window.assert_says(&[lost, "The profiles could not be read"], &never);

        let mut live = store.window(CaptureScene::LiveInspection);
        live.click("Compare with");
        live.assert_says(&[lost, "Open Profiles to choose someone"], &never);
    }

    /// The person chosen in the list is shown, and "Test live" compares the face with them.
    #[test]
    fn test_dui93_test_live_opens_live_with_that_person() {
        let store = Store::new();
        let mut window = store.window(CaptureScene::Profiles);
        window.click("3999999002");
        window.assert_says(&["User 3999999002"], &["No profile selected"]);
        window.click("Test live");
        window.assert_says(&["Compare with 3999999002", "Analysis"], &["Test live"]);
    }

    /// DUI112: the face is compared with the profile that is in the store, never with the one that it
    /// replaced.
    #[test]
    fn test_dui112_the_comparison_follows_the_profile() {
        let store = Store::new();
        let enroll = |value: f32| {
            let template = BiometricTemplate::new(
                UIDS[1],
                MODEL_ID_EMBEDDING.to_owned(),
                EMBEDDING_MODEL_VERSION.to_owned(),
                CAPTURE_ENROLLED_AT_UNIX_S,
                Zeroizing::new(vec![value; EMBEDDING_DIMENSION]),
            );
            store.store.enroll(&template.unwrap()).unwrap();
        };
        let mut window = store.window(CaptureScene::Profiles);
        let (input, _) = worker_channels(&window.app);
        let compared = || input.match_reference.lock().unwrap().as_ref().map(|r| r[0]);
        window.click("3999999002");
        window.click("Test live");
        assert_eq!(compared(), Some(0.1));

        enroll(0.2);
        window.click("Profiles");
        window.click("Refresh");
        assert_eq!(compared(), Some(0.2));
        window.click("Live");
        window.assert_says(&["Compare with 3999999002"], &[]);

        store.store.delete(UIDS[1]).unwrap();
        window.click("Profiles");
        window.click("Refresh");
        assert_eq!(compared(), None);
        window.assert_says(&["List up to date"], &["could not be read"]);
    }

    /// Turns "Face unlock" off and on and arms the alarm; `open` lets a reading of the features through.
    struct Switches {
        off: AtomicBool,
        open: AtomicBool,
        changes: AtomicUsize,
    }

    impl FeatureExecutor for Switches {
        fn execute(&self, action: FeatureAction) -> FeatureOutcome {
            if action == FeatureAction::SetIntruderAlarm(true) {
                self.changes.fetch_add(100, Ordering::SeqCst);
                return FeatureOutcome::Applied {
                    action,
                    result: Ok(()),
                };
            }
            let FeatureAction::SaveSystem(changes) = &action else {
                while !self.open.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(1));
                }
                return FeatureOutcome::Refreshed(FeatureSnapshot {
                    global_disabled: Some(self.off.load(Ordering::SeqCst)),
                    ..FeatureSnapshot::unknown()
                });
            };
            assert_eq!(changes.len(), 1);
            let off = changes[0].to == Value::Switch(false);
            self.off.store(off, Ordering::SeqCst);
            self.changes.fetch_add(1, Ordering::SeqCst);
            FeatureOutcome::Applied {
                action,
                result: Ok(()),
            }
        }
    }

    /// DUI116 (migrated, GitHub #920.6: the switch waits for Save): after a change, the page waits for
    /// the state that was read again. Until then the change is still in the bar, and a click on Save
    /// would ask for it a second time.
    #[test]
    fn test_dui116_a_switch_waits_for_the_new_state() {
        let folder = tempfile::tempdir().unwrap();
        let etc = folder.path().to_path_buf();
        let paths = FeaturePaths {
            network_lock_rule: etc.join("rule"),
            network_lock_rfkill: etc.join("rfkill"),
            daemon_config: etc.join("daemon.toml"),
            etc_dir: etc,
            remote_config: None,
            running_as_root: false,
            uid: UIDS[0],
        };
        let switches = Arc::new(Switches {
            off: AtomicBool::new(false),
            open: AtomicBool::new(true),
            changes: AtomicUsize::new(0),
        });
        let mut window = Window::new(CaptureScene::Profiles, GuiStore::Polkit);
        window.app = window.app.with_features(switches.clone(), paths);
        window.click("Settings");
        let row = window.bench.place("Face unlock");
        let grid = Grid::new(Rect::from_min_size(Pos2::ZERO, DESIGN.into()), 0.0);
        let switch = pos2(grid.settings().get(1).max.x - 36.0, row.center().y + 6.0);
        let changes = || switches.changes.load(Ordering::SeqCst);
        let wait = |window: &mut Window, done: &dyn Fn(&Window) -> bool| {
            let started = Instant::now();
            while !done(window) {
                assert!(started.elapsed() < Duration::from_secs(10), "no answer");
                std::thread::sleep(Duration::from_millis(2));
                window.draw();
            }
        };
        let draw_for_a_while = |window: &mut Window| {
            for _ in 0..50 {
                std::thread::sleep(Duration::from_millis(2));
                window.draw();
            }
        };
        // The button of the bar, then the one of the question.
        let save = |window: &mut Window| {
            window.click("Save");
            window.assert_says(&["Save this change?"], &[]);
            window.bench.picture("dui162-question");
            let words = window.bench.words();
            let at = words.iter().rfind(|(text, _)| text == "Save").unwrap().1;
            window.click_at(at.center());
        };
        draw_for_a_while(&mut window);
        window.click_at(switch);
        window.assert_says(&["1 change is not saved", "Not saved yet"], &[]);
        draw_for_a_while(&mut window);
        assert_eq!(changes(), 0, "nothing is written before Save");
        switches.open.store(false, Ordering::SeqCst);
        save(&mut window);
        wait(&mut window, &|w| w.bench.says("Face unlock is off"));
        assert_eq!(changes(), 1);

        // The new state is not read yet: the button does nothing, now and later.
        window.click("Save");
        window.click("Save");
        window.assert_says(&[], &["Save this change?"]);
        switches.open.store(true, Ordering::SeqCst);
        draw_for_a_while(&mut window);
        assert_eq!(changes(), 1);

        // Then it works again, the other way.
        window.assert_says(&[], &["not saved"]);
        window.click_at(switch);
        save(&mut window);
        wait(&mut window, &|w| w.bench.says("Face unlock is on"));
        assert_eq!(changes(), 2);
        assert!(!switches.off.load(Ordering::SeqCst));

        // The window gets the focus back, so the features are read: a click made meanwhile waits for
        // that reading, and no other click takes its place.
        draw_for_a_while(&mut window);
        switches.open.store(false, Ordering::SeqCst);
        for focused in [false, true] {
            window.bench.focused = focused;
            window.draw();
        }
        window.click_at(switch);
        save(&mut window);
        window.click("Protection");
        for _ in 0..2 {
            // The button, then the one of its question, when there is one.
            let words = window.bench.words();
            let at = words.iter().rfind(|(text, _)| text == "Turn on").unwrap().1;
            window.click_at(at.center());
        }
        switches.open.store(true, Ordering::SeqCst);
        wait(&mut window, &|w| w.bench.says("Face unlock is off"));
        draw_for_a_while(&mut window);
        assert_eq!(changes(), 3, "the first click, and nothing else");
    }

    /// The question before a deletion says what that store does: a developer store unlocks nothing.
    #[test]
    fn test_dui91_a_deletion_says_what_it_changes() {
        let system = Store::new();
        let mut window = system.window(CaptureScene::Profiles);
        window.click("3999999002");
        window.click("Delete");
        window.assert_says(
            &["This PC will no longer recognize 3999999002. The password keeps working. This cannot be undone."],
            &[],
        );

        let developer = Store::new();
        let store = GuiStore::Developer {
            store: Arc::clone(&developer.store),
            dir: developer.folder.path().to_path_buf(),
        };
        let mut window = Window::new(CaptureScene::Profiles, store);
        window.click("3999999002");
        window.click("Delete");
        window.assert_says(
            &["The profile leaves this developer store. This cannot be undone."],
            &["This PC will no longer recognize"],
        );
    }

    /// Behind the administrator password: nothing is asked in a hundred frames, a click asks once,
    /// and a question that failed does not come back by itself.
    #[test]
    fn test_dui90_the_window_asks_once_for_each_click() {
        const FAILED: &str = "Privileged actions are disabled in README captures.";
        let mut window = Window::new(CaptureScene::Profiles, GuiStore::Polkit);
        for _ in 0..50 {
            window.draw();
            window.assert_says(&["Profiles are protected"], &[FAILED, "Waiting"]);
        }
        window.click("Show profiles");
        let started = Instant::now();
        while !window.bench.says(FAILED) {
            assert!(started.elapsed() < Duration::from_secs(10), "no answer");
            window.draw();
        }
        window.assert_says(&["Profiles are protected"], &["No one is enrolled"]);

        let unit = Grid::new(Rect::from_min_size(Pos2::ZERO, DESIGN.into()), 0.0);
        let cross = pos2(
            unit.body.max.x - unit.unit.px(35.0),
            window.bench.place(FAILED).center().y,
        );
        window.click_at(cross);
        for _ in 0..50 {
            window.draw();
            window.assert_says(&["Profiles are protected"], &[FAILED, "Waiting"]);
        }
    }
}
