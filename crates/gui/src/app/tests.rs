//! The whole window without a screen: what it does by itself (GitHub #920, matrix DUI37, DUI74,
//! DUI116, DUI123, DUI124).

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::float_cmp,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions and exact values"
)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::epaint::{ClippedShape, Shape};
use eframe::egui::{self, vec2, Pos2, Rect};
use eframe::App;
use soos_test_fixtures::readme::create_placeholder_face_frame;

use super::capture::{capture_app, CaptureScene};
use super::*;
use crate::motion::{MotionControl, MotionPrefs};
use crate::privileged::PrivilegedExecutor;
use crate::remote_view::{RemoteViewSource, REMOTE_VIEW_NOTICE};

/// Every text of a frame with its place and its strength, and the dark panels at full strength.
type Drawn = (Vec<(String, Rect, f32)>, Vec<Rect>);

struct Window {
    ctx: egui::Context,
    app: SoosApp,
    frame: eframe::Frame,
    passes: u32,
    events: Vec<egui::Event>,
}

impl Window {
    /// The window on Live, with everything well, before its first frame.
    fn new() -> Self {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let picture = create_placeholder_face_frame(320, 240);
        let mut app = capture_app(&cc, CaptureScene::LiveInspection, &picture).unwrap();
        app.motion = MotionControl::fixed(MotionPrefs::FULL);
        Self {
            ctx,
            app,
            frame: eframe::Frame::_new_kittest(),
            passes: 0,
            events: Vec::new(),
        }
    }

    /// Draws one frame and returns every text on it.
    fn draw(&mut self) -> Vec<String> {
        self.paint().0.into_iter().map(|(text, ..)| text).collect()
    }

    /// Clicks on the last text that is `words`.
    fn click(&mut self, words: &str) {
        self.paint();
        let (texts, _) = self.paint();
        let found = texts.iter().rev().find(|(text, ..)| text == words);
        let at = found.unwrap_or_else(|| panic!("nothing says {words}")).1;
        let button = |pressed| egui::Event::PointerButton {
            pos: at.center(),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let moved = egui::Event::PointerMoved(at.center());
        for event in [moved, button(true), button(false)] {
            self.events.push(event);
            self.paint();
        }
    }

    /// Draws one frame and returns every text on it, with its place and its strength, and the dark
    /// panels at full strength.
    fn paint(&mut self) -> Drawn {
        self.output().0
    }

    /// The same with all that the frame gives to the graphics card.
    fn output(&mut self) -> (Drawn, egui::FullOutput) {
        fn read(shape: &Shape, out: &mut Drawn) {
            match shape {
                Shape::Text(text) => out.0.push((
                    text.galley.text().to_owned(),
                    text.visual_bounding_rect(),
                    text.opacity_factor * f32::from(text.fallback_color.a()) / 255.0,
                )),
                Shape::Rect(rect) if rect.fill == theme::DARK => out.1.push(rect.rect),
                Shape::Vec(shapes) => shapes.iter().for_each(|shape| read(shape, out)),
                _ => {}
            }
        }
        self.passes += 1;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 725.0))),
            time: Some(f64::from(self.passes) / 60.0),
            predicted_dt: 1.0 / 60.0,
            focused: true,
            events: std::mem::take(&mut self.events),
            ..Default::default()
        };
        let output = self
            .ctx
            .run_ui(input, |ui| self.app.ui(ui, &mut self.frame));
        let mut out = (Vec::new(), Vec::new());
        for ClippedShape { shape, .. } in &output.shapes {
            read(shape, &mut out);
        }
        (out, output)
    }
}

struct Viewed;

impl RemoteViewSource for Viewed {
    fn poll(&mut self) -> (bool, Duration) {
        (true, Duration::from_secs(60))
    }
}

/// The camera is being viewed from elsewhere, as the monitor of the app says it.
fn viewed(app: &mut SoosApp) {
    let monitor = RemoteViewMonitor::spawn(Box::new(Viewed), Arc::new(|| {})).unwrap();
    let limit = Instant::now() + Duration::from_secs(5);
    while !monitor.is_active() && Instant::now() < limit {
        std::thread::sleep(Duration::from_millis(1));
    }
    app.remote_view = Some(monitor);
}

fn alarm(app: &mut SoosApp) {
    app.intruder = Some(IntruderSnapshot {
        feature_on: true,
        threshold: 3,
        armed: Some(true),
        flashing: true,
    });
}

fn no_camera(app: &mut SoosApp) {
    app.camera_failure = Some(Absence::NotStarted);
    app.latest_frame_slot.store(None);
}

/// DUI74: a warning that is known does not wait for the end of the start-up, whether it is known
/// before the first frame or in the middle.
#[test]
fn test_dui74_a_known_warning_ends_the_start_up_at_once() {
    type Set = fn(&mut SoosApp);
    let cases: [(&str, Set); 5] = [
        (REMOTE_VIEW_NOTICE, viewed),
        (SUBTITLE_FLASHING, alarm),
        ("Developer store", |app| {
            app.store_banner = Some("Developer store".to_owned());
        }),
        ("The camera view could not start", no_camera),
        ("The service could not be paused.", |app| {
            let text = "The service could not be paused.".to_owned();
            app.failure = Some(Failure::of(text, Some(Ask::Pause)));
        }),
    ];
    for (words, set) in cases {
        for played in [0, 120] {
            let mut window = Window::new();
            for _ in 0..played {
                let said = window.draw();
                assert!(!said.iter().any(|text| text == words), "harness control");
                assert_eq!(window.app.reveal.phase(), RevealPhase::Running);
            }
            set(&mut window.app);
            let said = window.draw();
            assert!(said.iter().any(|text| text == words), "{words}: {said:?}");
            assert_eq!(window.app.reveal.phase(), RevealPhase::Finished, "{words}");
        }
    }
}

/// DUI73: what ends the opening at once (DUI74) also takes "Play now" away, and "This app" says which
/// of the two it is: Settings shows the notices, but nothing about the camera.
#[test]
fn test_dui73_the_opening_is_not_offered_when_it_would_end_at_once() {
    type Set = fn(&mut SoosApp);
    let notice = Some("A notice is on screen: the opening does not play");
    let camera = Some("The camera has a problem: the opening does not play");
    let cases: [(Set, Option<&str>); 6] = [
        (|_| {}, None),
        (viewed, notice),
        (alarm, notice),
        (
            |app| app.store_banner = Some("Developer store".to_owned()),
            notice,
        ),
        (
            |app| app.failure = Some(Failure::of("It did not work.".to_owned(), None)),
            notice,
        ),
        (no_camera, camera),
    ];
    for (set, why) in cases {
        let mut window = Window::new();
        window.app.reveal.end();
        set(&mut window.app);
        for words in ["Settings", "This app"] {
            window.click(words);
            for _ in 0..60 {
                window.draw();
            }
        }
        let said = window.draw();
        assert_eq!(said.iter().any(|text| text == "Play now"), why.is_none());
        let reason = said.iter().find(|text| text.ends_with("does not play"));
        assert_eq!(reason.map(String::as_str), why, "{said:?}");
        window.app.play_opening(&window.ctx.clone());
        window.draw();
        let plays = window.app.reveal.phase() == RevealPhase::Running;
        assert_eq!(plays, why.is_none(), "what the page says is what happens");
    }
}

/// DUI74, as GMO22 for the cards of the camera: every notice is at full strength, its words and its
/// panel, on the first frame that knows it: at rest, in the middle of a change of page, and on the
/// frame that ends the start-up.
#[test]
fn test_dui74_every_notice_is_at_full_strength_on_its_first_frame() {
    type Set = fn(&mut SoosApp);
    let cases: [(&str, Set); 4] = [
        (REMOTE_VIEW_NOTICE, viewed),
        (SUBTITLE_FLASHING, alarm),
        ("Developer store", |app| {
            app.store_banner = Some("Developer store".to_owned());
        }),
        ("The service could not be paused.", |app| {
            let text = "The service could not be paused.".to_owned();
            app.failure = Some(Failure::of(text, Some(Ask::Pause)));
        }),
    ];
    let at_full_strength = |window: &mut Window, words: &str, when: &str| {
        let (texts, panels) = window.paint();
        let (_, place, strength) = texts
            .iter()
            .find(|(text, ..)| text == words)
            .unwrap_or_else(|| panic!("{when}: {words} is on the page"));
        assert_eq!(*strength, 1.0, "{when}: {words}");
        assert!(
            panels.iter().any(|panel| panel.contains_rect(*place)),
            "{when}: {words} is on a panel at full strength"
        );
    };
    for (words, set) in cases {
        let mut window = Window::new();
        for _ in 0..120 {
            window.draw();
        }
        set(&mut window.app);
        at_full_strength(&mut window, words, "the end of the start-up");
        for _ in 0..60 {
            at_full_strength(&mut window, words, "at rest");
        }

        let mut window = Window::new();
        window.app.reveal.end();
        for _ in 0..60 {
            window.draw();
        }
        window.app.current_tab = AppTab::Settings;
        for _ in 0..5 {
            window.draw();
        }
        set(&mut window.app);
        for frame in 0..30 {
            at_full_strength(&mut window, words, &format!("frame {frame} of the change"));
        }
    }
}

/// ITA34: the notice of the alarm is there exactly while the alarm is armed and flashes. Its signal
/// may outlive the disarming by a second: the notice does not.
#[test]
fn test_ita34_the_alarm_notice_is_there_only_while_armed_and_flashing() {
    for (armed, flashing, shown) in [
        (Some(true), true, true),
        (Some(false), true, false),
        (None, true, false),
        (Some(true), false, false),
    ] {
        let mut window = Window::new();
        window.app.intruder = Some(IntruderSnapshot {
            feature_on: true,
            threshold: 3,
            armed,
            flashing,
        });
        let said = window.draw();
        assert_eq!(
            said.iter().any(|text| text == SUBTITLE_FLASHING),
            shown,
            "armed {armed:?}, flashing {flashing}"
        );
    }
}

/// DUI116: a change that waits for the features to be read is never replaced: "Disarm" is refused in
/// words, and what was asked first is still what runs next.
#[test]
fn test_dui116_disarm_does_not_replace_a_change_that_waits() {
    let ctx = egui::Context::default();
    let mut app = Window::new().app;
    let first = FeatureAction::SetIntruderAlarm(true);
    let asked = Ask::Turn("companion.intruder", true);
    app.waiting_action = Some((first.clone(), asked.clone()));

    app.carry_out(&ctx, Ask::Disarm);
    assert_eq!(app.waiting_action, Some((first, asked)));
    let refused = app.failure.take().unwrap();
    assert_eq!(
        refused.text,
        "Another operation is in progress; try again in a moment."
    );
    assert_eq!(refused.ask, Some(Ask::Disarm), "the refusal is about it");

    // Alone, it is what waits or runs.
    app.waiting_action = None;
    app.carry_out(&ctx, Ask::Disarm);
    let waits = app.waiting_action.take().map(|(_, ask)| ask);
    let next = waits.or(app.changing.take());
    assert_eq!(next, Some(Ask::Disarm));
    assert!(app.failure.is_none());
}

/// What the system answers to every administrator action, and the actions that it was given.
struct Answers(&'static str, Arc<std::sync::Mutex<Vec<String>>>);

impl PrivilegedExecutor for Answers {
    fn execute(&self, action: PrivilegedAction) -> PrivilegedOutcome {
        self.1.lock().unwrap().push(format!("{action:?}"));
        let cause = Err(self.0.to_owned());
        match action {
            PrivilegedAction::ListProfiles => {
                PrivilegedOutcome::ProfilesListed(Err(self.0.to_owned()))
            }
            PrivilegedAction::PauseDaemon => PrivilegedOutcome::DaemonPaused(cause),
            other => panic!("not asked here: {other:?}"),
        }
    }
}

/// Asks for `ask` while the change of another setting runs, then waits for the answer `says` of the
/// system. That change is asked by `Ask::Disarm`, and needs no password.
fn asked_during_a_change(
    ask: &Ask,
    says: &'static str,
) -> (Window, Arc<std::sync::Mutex<Vec<String>>>) {
    let mut window = Window::new();
    let given = Arc::default();
    let answers = Answers(says, Arc::clone(&given));
    let app = &mut window.app;
    app.reveal.end();
    app.store = GuiStore::Polkit;
    app.tasks = TaskRunner::new(Arc::new(answers), Arc::new(|| {}));
    app.changing = Some(Ask::Disarm);
    app.carry_out(&egui::Context::default(), ask.clone());
    let limit = Instant::now() + Duration::from_secs(5);
    while app.failure.is_none() && app.dialog.is_none() && Instant::now() < limit {
        app.handle_task_outcomes();
        std::thread::sleep(Duration::from_millis(1));
    }
    (window, given)
}

/// DUI37: an administrator action and the change of a setting can run together. The failure of the
/// first names the first: the success of the change does not remove it.
#[test]
fn test_dui37_a_failure_is_not_given_to_the_change_that_runs_beside_it() {
    for ask in [Ask::ListProfiles, Ask::Pause] {
        let mut app = asked_during_a_change(&ask, "the store is locked").0.app;
        let failure = app.failure.as_ref().unwrap();
        assert_eq!(failure.ask.as_ref(), Some(&ask));
        let changed = app.changing.take();
        app.note_result(changed, Ok(()), "Alarm disarmed");
        assert!(app.failure.is_some(), "{ask:?} still failed");
        app.note_result(Some(ask), Ok(()), "Done");
        assert!(app.failure.is_none());
    }
}

/// DUI37: "Try again" asks again for what was refused, not for the change that runs beside it.
#[test]
fn test_dui37_try_again_repeats_what_was_refused() {
    for ask in [Ask::ListProfiles, Ask::Pause] {
        for cause in [PASSWORD_NOT_GIVEN, NOT_ALLOWED] {
            let (mut window, given) = asked_during_a_change(&ask, cause);
            window.click("Try again");
            let limit = Instant::now() + Duration::from_secs(5);
            while given.lock().unwrap().len() < 2 && Instant::now() < limit {
                std::thread::sleep(Duration::from_millis(1));
            }
            let given = given.lock().unwrap();
            assert_eq!(given.len(), 2, "{ask:?}: {given:?}");
            assert_eq!(given.first(), given.last());
            assert_eq!(window.app.prompted, Some(ask.clone()));
        }
    }
}

/// DUI37: a request that is refused because another one runs does not take the place of that one, and
/// the notice of the refusal does not go away when that one succeeds.
#[test]
fn test_dui37_a_refused_request_is_not_the_one_that_runs() {
    let mut app = Window::new().app;
    app.store = GuiStore::Polkit;
    let (go, wait) = std::sync::mpsc::channel::<()>();
    struct Held(std::sync::Mutex<std::sync::mpsc::Receiver<()>>);
    impl PrivilegedExecutor for Held {
        fn execute(&self, _: PrivilegedAction) -> PrivilegedOutcome {
            let _ = self.0.lock().unwrap().recv();
            PrivilegedOutcome::ProfilesListed(Ok(Vec::new()))
        }
    }
    app.tasks = TaskRunner::new(Arc::new(Held(wait.into())), Arc::new(|| {}));
    let ctx = egui::Context::default();
    app.carry_out(&ctx, Ask::ListProfiles);
    app.carry_out(&ctx, Ask::Pause);
    assert_eq!(app.prompted, Some(Ask::ListProfiles));
    assert!(app.failure.is_some());
    go.send(()).unwrap();
    let limit = Instant::now() + Duration::from_secs(5);
    while app.tasks.is_busy() && Instant::now() < limit {
        app.handle_task_outcomes();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(!app.tasks.is_busy());
    assert!(app.failure.is_some(), "the pause was not carried out");
}

/// DUI37: the failure of an action names that action, whatever was asked since.
#[test]
fn test_dui37_a_failure_belongs_to_the_action_that_failed() {
    let mut app = Window::new().app;
    app.prompted = Some(Ask::Pause);
    app.finish_delete(1001, Err("the store is locked".to_owned()));
    app.note_result(Some(Ask::Pause), Ok(()), "Service paused");
    assert!(app.failure.is_some(), "another success does not hide it");
    app.finish_delete(1001, Ok(()));
    assert!(app.failure.is_none());
}

/// DUI37: the notice of a failure stays until it is closed or the same action succeeds: the success
/// of another one does not hide it.
#[test]
fn test_dui37_only_its_own_action_removes_the_notice_of_a_failure() {
    let mut app = Window::new().app;
    let shown = |app: &SoosApp| app.failure.as_ref().map(|failure| failure.text.clone());

    let delete = Some(Ask::Delete(1001));
    let pause = Some(Ask::Pause);
    app.note_result(
        delete.clone(),
        Err("the profile could not be deleted".to_owned()),
        "",
    );
    let deleted = shown(&app);
    assert!(deleted.is_some());
    app.note_result(pause.clone(), Ok(()), "Service paused");
    assert_eq!(shown(&app), deleted);
    app.note_result(delete, Ok(()), "Profile of alice deleted");
    assert_eq!(shown(&app), None);

    // One that speaks of no action is only closed.
    app.failure = Some(Failure::of("Not available here.".to_owned(), None));
    app.note_result(pause, Ok(()), "Service paused");
    assert!(shown(&app).is_some());
    app.note_result(None, Ok(()), "Done");
    assert!(shown(&app).is_some());
}

/// DUI116: "Enroll now" of the tour opens the form, never what an earlier session left there.
#[test]
fn test_dui116_the_tour_opens_a_new_enrollment() {
    let mut window = Window::new();
    window.app.motion = MotionControl::fixed(MotionPrefs::REDUCED);
    window.app.enrollment.phase = EnrollmentPhase::Saved(EnrollmentTarget {
        uid: 1000,
        username: "alice".to_owned(),
    });
    window.app.tour.restart();
    window.app.tour.next();
    window.app.tour.next();
    window.click("Enroll now");
    assert!(!window.app.tour.is_open());
    assert_eq!(window.app.current_tab, AppTab::GuidedEnrollment);
    assert_eq!(window.app.enrollment.phase, EnrollmentPhase::Ready);
}

/// Corners of the cascade in a frame.
fn cascade(output: &egui::FullOutput) -> usize {
    let first = output.shapes.iter().find_map(|s| match &s.shape {
        Shape::Mesh(mesh) => Some(mesh.vertices.len()),
        _ => None,
    });
    first.unwrap()
}

/// DUI123: once no page shows the camera, the picture that the worker prepared is gone.
#[test]
fn test_dui123_no_drawing_is_kept_without_a_page_that_shows_it() {
    let mut window = Window::new();
    window.app.reveal.end();
    window.draw();
    let frame = window.app.latest_frame_slot.load_full().unwrap();
    let size = [frame.width as usize, frame.height as usize];
    let mark = egui::ColorImage::filled(size, egui::Color32::RED);
    let input = Arc::clone(&window.app.worker_input);
    let put = || input.put_drawing(Some((frame.sequence, mark.clone())));
    put();
    window.draw();
    assert!(input.take_drawing(&frame) == mark, "harness control");
    put();
    window.click("Profiles");
    for _ in 0..60 {
        window.draw();
    }
    assert!(input.take_drawing(&frame) != mark);
}

/// DUI124: while a page takes the place of another one, only glass at full strength hides the cascade:
/// never more of it is left out than under one of the two pages.
#[test]
fn test_dui124_a_tile_that_fades_hides_nothing() {
    let mut window = Window::new();
    window.app.reveal.end();
    let rest = |window: &mut Window, page: &str| {
        window.click(page);
        for _ in 0..60 {
            window.draw();
        }
        cascade(&window.output().1)
    };
    let pages = ["Live", "Settings"].map(|page| rest(&mut window, page));
    window.click("Live");
    let least = pages.into_iter().min();
    let seen: Vec<_> = (0..30).map(|_| cascade(&window.output().1)).collect();
    assert_eq!(seen.last(), pages.first(), "the change is over");
    assert!(seen.iter().min().copied() >= least, "{pages:?}: {seen:?}");
}

/// DUI124: at rest a page paints only the part of the cascade that is seen, and gives the glass a new
/// picture at every second step of the light at most.
#[test]
fn test_dui124_a_page_at_rest_paints_what_is_seen() {
    let whole = soos_scene::Bands::new().mesh().vertices.len();
    for page in ["Live", "Profiles", "Settings"] {
        let mut window = Window::new();
        window.app.reveal.end();
        window.click(page);
        for _ in 0..120 {
            window.draw();
        }
        let mut glass = 0;
        // Two seconds: forty steps of the light.
        for _ in 0..120 {
            let (_, output) = window.output();
            let cascade = cascade(&output);
            assert!(cascade > 0 && cascade * 2 < whole, "{page}: {cascade}");
            let given = output.textures_delta.set.iter();
            glass += given
                .filter(|(_, delta)| delta.image.size() == soos_scene::GLASS_SIZE)
                .count();
        }
        assert!((15..=21).contains(&glass), "{page}: {glass} pictures");
    }
}

/// The output of `soos-remote phone` for a false code.
const FALSE_CODE: &str = include_str!("../../tests/phone_code.txt");

/// A companion without a phone.
struct NoPhone;

impl crate::phone_link::Companion for NoPhone {
    fn run(&self, args: &[&str]) -> Option<zeroize::Zeroizing<Vec<u8>>> {
        let said = if args == ["phone"] {
            FALSE_CODE
        } else {
            "Configuration: /x\nPasskey store: /y\nNo passkey registered.\n"
        };
        Some(zeroize::Zeroizing::new(said.as_bytes().to_vec()))
    }
}

/// The window on Settings with the code on screen, and its texts.
fn with_the_code() -> (Window, Vec<String>) {
    let mut window = Window::new();
    window.app.companion = || Some(Box::new(NoPhone));
    window.app.current_tab = AppTab::Settings;
    // The first click would only end the start-up.
    window.app.reveal.end();
    window.draw();
    assert!(window.app.link.is_none());
    let ctx = window.ctx.clone();
    window.app.carry_out(&ctx, crate::interface::Ask::LinkPhone);
    let limit = Instant::now() + Duration::from_secs(10);
    loop {
        let said = window.draw();
        if said.iter().any(|text| text.starts_with("Valid for ")) {
            // The dialog takes its size and its place.
            for _ in 0..30 {
                window.draw();
            }
            return (window, said);
        }
        assert!(Instant::now() < limit, "{said:?}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// DUI127: the code is on screen after the click only, as a symbol that is the one of the companion
/// to the pixel. No text and no name of a control says it, and nothing is put on the clipboard.
#[test]
fn test_dui127_the_code_is_shown_after_a_click() {
    use crate::phone_link::Picture;

    let (mut window, said) = with_the_code();
    assert!(said.iter().any(|text| text == "Link a phone"));

    let (_, output) = window.output();
    let picture = Picture::read(FALSE_CODE.as_bytes()).unwrap();
    let dark: usize = picture
        .rows()
        .map(|row| row.iter().filter(|dark| **dark).count())
        .sum();
    let symbol = output.shapes.iter().find_map(|clipped| {
        let Shape::Mesh(mesh) = &clipped.shape else {
            return None;
        };
        mesh.vertices
            .iter()
            .all(|v| v.color == theme::INK)
            .then(|| Arc::clone(mesh))
    });
    let symbol = symbol.unwrap();
    // The surface of the dark modules, each of them a whole number of pixels.
    let quads = symbol.vertices.as_chunks::<4>().0;
    let first = quads.first().unwrap();
    let height = first[3].pos.y - first[0].pos.y;
    assert!(height >= 2.0 && height.fract() == 0.0, "{height}");
    let surface: f32 = quads
        .iter()
        .map(|quad| (quad[3].pos.x - quad[0].pos.x) * (quad[3].pos.y - quad[0].pos.y))
        .sum();
    assert_eq!(surface, dark as f32 * height * height);

    let everything = format!("{said:?} {:?}", output.platform_output.events);
    for part in ["01234", "56789", "#enroll", "pc.tail1234"] {
        assert!(!everything.contains(part), "{part}");
    }
    assert!(output.platform_output.commands.is_empty());
}

/// DUI127: the code leaves with the dialog and on a change of page.
#[test]
fn test_dui127_the_code_leaves_with_the_dialog() {
    use crate::interface::Ask;

    let (mut window, _) = with_the_code();
    window.click("Close");
    assert!(window.app.link.is_none());

    let (mut window, _) = with_the_code();
    let ctx = window.ctx.clone();
    window
        .app
        .carry_out(&ctx, Ask::Open(AppTab::LiveInspection));
    assert!(window.app.link.is_none());
}

/// DUI127: the code goes at its end, or when a phone is linked, also while the window is not drawn.
#[test]
fn test_dui127_the_code_leaves_a_window_that_is_not_drawn() {
    use crate::phone_link::{Pace, PhoneLink, Step};

    let mut window = Window::new();
    let pace = Pace {
        life: Duration::from_millis(1),
        every: Duration::from_millis(5),
        late: Duration::ZERO,
    };
    let link = PhoneLink::start(|| Some(Box::new(NoPhone)), pace, Arc::new(|| {}));
    window.app.link = Some(link);
    let ctx = window.ctx.clone();
    let limit = Instant::now() + Duration::from_secs(10);
    loop {
        window.app.logic(&ctx, &mut window.frame);
        let link = window.app.link.as_ref().unwrap();
        if matches!(link.last(), Step::Expired) {
            break;
        }
        assert!(Instant::now() < limit, "{:?}", link.last());
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// A companion that holds these phones: fingerprint, when, where.
struct Listed(Vec<(&'static str, u64, &'static str)>);

impl crate::phone_link::Companion for Listed {
    fn run(&self, _: &[&str]) -> Option<zeroize::Zeroizing<Vec<u8>>> {
        let mut said = "Configuration: /x\n".to_owned();
        for (number, (print, since, place)) in (1..).zip(&self.0) {
            said.push_str(&format!(
                "{number}  kind=x  created_unix_s={since}  {place}  fingerprint={print}\n"
            ));
        }
        Some(zeroize::Zeroizing::new(said.into_bytes()))
    }
}

/// Puts the window on Settings with these phones, after the start-up, and gives what its worker
/// receives.
fn with_phones(
    passkeys: &[(&'static str, u64, &'static str)],
) -> (Window, Arc<std::sync::Mutex<Vec<FeatureAction>>>) {
    use soos_settings::{read_remote, Fact, Known, Value};

    let mut window = Window::new();
    window.app.reveal.end();
    window.app.current_tab = AppTab::Settings;
    let mut values = read_remote("rp_id = \"x\"\nallow_unlock = true\n");
    values.insert("unit.soos-remote", Value::Switch(true));
    let facts = [
        (Fact::CompanionInstalled, true),
        (Fact::CompanionAllowed, true),
        (Fact::PhoneLinked, !passkeys.is_empty()),
    ];
    window.app.reading = Some(Reading {
        features: FeatureSnapshot {
            running_as_root: false,
            remote_unit: crate::onboarding::UnitState::Active,
            ..FeatureSnapshot::unknown()
        },
        known: Known {
            values,
            facts: facts.into(),
        },
        alarm: None,
        threshold: None,
        eyes: soos_lock_eyes::LockEyes::Off(soos_lock_eyes::OffReason::NotConfigured),
        design_refused: false,
        phones: crate::phones::linked(&Listed(passkeys.to_vec())),
        devices: Some(Vec::new()),
        protected: false,
        thresholds: None,
    });
    let given = Arc::<std::sync::Mutex<Vec<FeatureAction>>>::default();
    let worker = Given(None, Arc::clone(&given));
    window.app.feature_runner = FeatureRunner::new(Arc::new(worker), Arc::new(|| {}));
    (window, given)
}

/// DUI130: a phone is unlinked after the question only, and it is that phone.
#[test]
fn test_dui130_a_phone_is_unlinked_after_the_question() {
    use crate::phones::PhoneChange;

    let two = [("3f9a61c2", 7, "synced"), ("0badcafe", 9, "synced")];
    let (mut window, given) = with_phones(&two);
    let changes = |given: &std::sync::Mutex<Vec<FeatureAction>>| {
        let given = given.lock().unwrap();
        let changes = given
            .iter()
            .filter(|a| matches!(a, FeatureAction::Phone(_)));
        changes.cloned().collect::<Vec<_>>()
    };
    let phones = window.app.reading.as_ref().unwrap().phones.clone().unwrap();
    let second = phones.last().unwrap().print;
    let ctx = window.ctx.clone();
    let asked = crate::interface::Ask::UnlinkQuestion(second);
    window.app.carry_out(&ctx, asked.clone());
    window.draw();
    let said = window.draw();
    assert!(said.iter().any(|text| text == "Unlink this phone?"));
    assert!(said
        .iter()
        .any(|text| text.starts_with("The phone 0badcafe. This phone can no")));
    for _ in 0..10 {
        window.draw();
    }
    window.click("Cancel");
    assert!(changes(&given).is_empty());

    window.app.carry_out(&ctx, asked);
    for _ in 0..10 {
        window.draw();
    }
    window.click("Unlink");
    let limit = Instant::now() + Duration::from_secs(10);
    while changes(&given).is_empty() {
        assert!(Instant::now() < limit);
        window.draw();
        std::thread::sleep(Duration::from_millis(1));
    }
    let unlink = FeatureAction::Phone(PhoneChange::Unlink(second));
    assert_eq!(changes(&given), [unlink]);
}

/// DUI131: once a phone is linked the list is read again, also while the window is not drawn.
#[test]
fn test_dui131_the_list_follows_a_phone_that_was_linked() {
    use crate::phone_link::{Pace, PhoneLink, Step};
    use std::sync::atomic::AtomicUsize;

    /// Its second list has one phone more.
    struct Links(AtomicUsize);

    impl crate::phone_link::Companion for Links {
        fn run(&self, args: &[&str]) -> Option<zeroize::Zeroizing<Vec<u8>>> {
            if args == ["phone"] {
                return NoPhone.run(args);
            }
            let phones = self.0.fetch_add(1, Ordering::SeqCst).min(1);
            let phone = ("3f9a61c2", 7, "synced");
            Listed([phone].into_iter().take(phones).collect()).run(args)
        }
    }

    // Whoever sees it first.
    for drawn in [false, true] {
        let (mut window, given) = with_phones(&[]);
        let pace = Pace {
            life: Duration::from_secs(300),
            every: Duration::from_millis(5),
            late: Duration::ZERO,
        };
        let companion = || -> Option<Box<dyn crate::phone_link::Companion>> {
            Some(Box::new(Links(AtomicUsize::new(0))))
        };
        window.app.link = Some(PhoneLink::start(companion, pace, Arc::new(|| {})));
        let ctx = window.ctx.clone();
        let limit = Instant::now() + Duration::from_secs(10);
        let linked =
            |app: &SoosApp| matches!(app.link.as_ref().map(PhoneLink::last), Some(Step::Linked));
        while !linked(&window.app) {
            assert!(Instant::now() < limit);
            assert!(given.lock().unwrap().is_empty(), "nothing is read before");
            std::thread::sleep(Duration::from_millis(1));
            if drawn {
                window.draw();
            } else {
                window.app.logic(&ctx, &mut window.frame);
            }
        }
        while given.lock().unwrap().is_empty() {
            assert!(Instant::now() < limit);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(*given.lock().unwrap(), [FeatureAction::Refresh]);
    }
}

/// DUI133: the code asked from the drawn phone never opens the dialog when it is large enough there, and
/// goes when the phone is put away or when the page changes; too small, it goes on in the dialog.
#[test]
fn test_dui133_the_code_goes_with_the_phone() {
    use crate::interface::Ask;

    let shown = |scale: f32| {
        let (mut window, _) = with_phones(&[]);
        window.app.companion = || Some(Box::new(NoPhone));
        window.ctx.set_pixels_per_point(scale);
        window.draw();
        window.draw();
        let limit = Instant::now() + Duration::from_secs(10);
        // The pointer waits on the edge of the phone, then presses the button.
        let edge = egui::pos2(1150.0, 710.0);
        while !window.app.look.phone.raised() {
            assert!(Instant::now() < limit);
            window.events.push(egui::Event::PointerMoved(edge));
            window.draw();
        }
        for _ in 0..50 {
            window.draw();
        }
        window.click("Show the code");
        let ctx = window.ctx.clone();
        loop {
            window.app.logic(&ctx, &mut window.frame);
            let said = window.draw();
            if said.iter().any(|text| text.starts_with("Valid for ")) {
                window.draw();
                return (window, said);
            }
            assert!(Instant::now() < limit, "{said:?}");
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    let (mut window, _) = shown(2.0);
    let said = window.draw();
    assert!(!said.iter().any(|text| text == "Link a phone"), "{said:?}");
    assert!(window.app.link.is_some());
    window.events.push(egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    window.draw();
    assert!(
        window.app.link.is_none(),
        "put away, it takes the code with it"
    );

    let (mut window, _) = shown(2.0);
    let ctx = window.ctx.clone();
    window
        .app
        .carry_out(&ctx, Ask::Open(AppTab::LiveInspection));
    assert!(window.app.link.is_none() && !window.app.look.phone.raised());

    let (mut window, _) = shown(1.0);
    for _ in 0..3 {
        window.draw();
    }
    let said = window.draw();
    assert!(
        said.iter()
            .any(|text| text.ends_with("at most. It works once.")),
        "{said:?}"
    );
}

/// DUI128: the row of the nearby phone says what the service writes.
#[test]
fn test_dui128_the_state_comes_from_the_service() {
    let run = tempfile::tempdir().unwrap();
    // The words of the service (`soos_proximity::encode_status`).
    let status = "soos-proximity-status v1\ngate=off\nwalk_away=on\npairing=paired\nstate=away\n\
                  adapter=working\n";
    std::fs::write(run.path().join("proximity-status"), status).unwrap();
    for (dir, says) in [(Some(run.path()), true), (None, false)] {
        let mut window = Window::new();
        window.app.reveal.end();
        window.app.current_tab = AppTab::Settings;
        window.app.look.settings.open_section("Phone");
        window.app.reading = Some(Reading {
            features: FeatureSnapshot::unknown(),
            known: soos_settings::Known::default(),
            alarm: None,
            threshold: None,
            eyes: soos_lock_eyes::LockEyes::Off(soos_lock_eyes::OffReason::NotConfigured),
            design_refused: false,
            phones: None,
            devices: None,
            protected: false,
            thresholds: None,
        });
        if let Some(dir) = dir {
            window.app.proximity = ProximityPoll::new(dir.to_path_buf());
        }
        let mut said = Vec::new();
        for _ in 0..60 {
            said = window.draw();
        }
        assert!(said.iter().any(|text| text == "Bluetooth pairing"));
        assert_eq!(said.iter().any(|text| text == "Away"), says, "{said:?}");
    }
}

/// What the worker of the settings was given; every change fails with this cause, or succeeds.
struct Given(
    Option<&'static str>,
    Arc<std::sync::Mutex<Vec<FeatureAction>>>,
);

impl crate::feature_control::FeatureExecutor for Given {
    fn execute(&self, action: FeatureAction) -> crate::feature_control::FeatureOutcome {
        self.1.lock().unwrap().push(action.clone());
        if action == FeatureAction::Refresh {
            return crate::feature_control::FeatureOutcome::Refreshed(FeatureSnapshot::unknown());
        }
        crate::feature_control::FeatureOutcome::Applied {
            action,
            result: self.0.map_or(Ok(()), |cause| Err(cause.to_owned())),
        }
    }
}

/// No unit is known: only files are read.
struct NoUnits;

impl crate::feature_control::ProgramRunner for NoUnits {
    fn run(
        &self,
        _: &str,
        _: &[String],
        _: Option<Duration>,
        _: usize,
    ) -> Result<crate::feature_control::ProgramOutput, String> {
        Err("not here".to_owned())
    }
}

/// The page of a PC whose files are all in `root`.
fn reading_of(root: &std::path::Path) -> crate::settings_state::Reading {
    let paths = crate::feature_control::FeaturePaths {
        etc_dir: root.join("etc"),
        network_lock_rule: root.join("rule"),
        network_lock_rfkill: root.join("rfkill"),
        daemon_config: root.join("daemon.toml"),
        remote_config: Some(root.join("soos/remote.toml")),
        running_as_root: false,
        uid: nix::unistd::getuid().as_raw(),
    };
    let features = crate::feature_control::probe_snapshot(&paths, &NoUnits);
    crate::settings_state::read(&paths, root, features, &NoUnits)
}

/// LKD13: a click on a design reaches the worker, and a design that is kept removes the notice of
/// another one that was not.
#[test]
fn test_lkd13_a_choice_reaches_the_worker() {
    use soos_lock_eyes::design::Design;
    let row = "lock-screen.design";
    let mut app = Window::new().app;
    let empty = tempfile::tempdir().unwrap();
    app.reading = Some(reading_of(empty.path()));
    let given = Arc::default();
    let answers = Given(None, Arc::clone(&given));
    app.feature_runner = FeatureRunner::new(Arc::new(answers), Arc::new(|| {}));
    app.carry_out(&egui::Context::default(), Ask::Choose(row, 0));
    assert_eq!(app.changing, Some(Ask::Choose(row, 0)));
    let limit = Instant::now() + Duration::from_secs(5);
    while given.lock().unwrap().is_empty() && Instant::now() < limit {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        *given.lock().unwrap(),
        [FeatureAction::SetLockDesign(Design::Curtain)]
    );

    app.note_result(Some(Ask::Choose(row, 0)), Err("not kept".to_owned()), "");
    assert!(app.failure.is_some());
    app.note_result(Some(Ask::Choose("another.row", 0)), Ok(()), "Done");
    assert!(app.failure.is_some(), "it is about another row");
    app.note_result(Some(Ask::Choose(row, 2)), Ok(()), "Done");
    assert!(app.failure.is_none());
}

/// The settings of the person that the worker was given.
fn saved(given: &std::sync::Mutex<Vec<FeatureAction>>) -> Vec<Vec<(&'static str, Value)>> {
    let given = given.lock().unwrap();
    let saves = given.iter().filter_map(|action| match action {
        FeatureAction::SaveOwn(asked) => Some(asked),
        _ => None,
    });
    saves
        .map(|asked| asked.iter().map(|c| (c.name, c.to.clone())).collect())
        .collect()
}

/// Lets the window work until `done`, at most five seconds.
fn until(window: &mut Window, done: impl Fn(&Window) -> bool) {
    let limit = Instant::now() + Duration::from_secs(5);
    let ctx = window.ctx.clone();
    while !done(window) {
        assert!(Instant::now() < limit, "it never ends");
        window.app.logic(&ctx, &mut window.frame);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// DUI147: a change that opens something is made after its question only; what is asked close
/// together is one write, and nothing asks for the features to be read in between.
#[test]
fn test_dui147_a_change_is_written_after_its_question() {
    let (mut window, given) = with_phones(&[("3f9a61c2", 7, "synced")]);
    let ctx = window.ctx.clone();
    let on = |name| Ask::Turn(name, true);
    window.app.carry_out(&ctx, on("remote.allow_lock_funnel"));
    let asks = window.app.dialog.is_some();
    window.app.dialog = None;
    assert!(window.app.own.is_empty(), "it was not answered: {asks}");

    window.app.turn("remote.allow_unlock", false, false);
    assert!(window.app.dialog.is_none(), "what closes does not ask");
    window.app.turn("remote.password_alerts", true, true);
    assert!(saved(&given).is_empty(), "it waits for the next change");
    until(&mut window, |_| !saved(&given).is_empty());
    let unlock = ("remote.allow_unlock", Value::Switch(false));
    let alerts = ("remote.password_alerts", Value::Switch(true));
    assert_eq!(saved(&given), [[unlock, alerts]]);
    until(&mut window, |window| window.app.own.is_empty());
    assert_eq!(saved(&given).len(), 1);
}

/// DUI147: "No" is the answer that is ready, and it changes nothing.
#[test]
fn test_dui147_no_changes_nothing() {
    let (mut window, given) = with_phones(&[("3f9a61c2", 7, "synced")]);
    let reading = window.app.reading.as_mut().unwrap();
    let off = Value::Switch(false);
    reading.known.values.insert("remote.allow_unlock", off);
    window.app.turn("remote.allow_unlock", true, false);
    assert!(window.app.dialog.is_some(), "it opens this PC to the phone");
    for _ in 0..30 {
        window.draw();
    }
    let said = window.draw();
    assert!(said.iter().any(|text| text == "Turn on"), "{said:?}");
    window.events.push(egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    window.draw();
    window.draw();
    assert!(window.app.dialog.is_none());
    assert!(window.app.own.is_empty() && saved(&given).is_empty());
}

/// DUI147: a number that lowers the protection asks once, not at each step.
#[test]
fn test_dui147_a_number_asks_once() {
    let (mut window, _) = with_phones(&[("3f9a61c2", 7, "synced")]);
    let known = &mut window.app.reading.as_mut().unwrap().known;
    known
        .values
        .insert("remote.camera_view", Value::Switch(true));
    let name = "remote.camera_max_view_s";
    let to = |number| Value::Number(number);
    window.app.set(name, to(110), false);
    assert!(window.app.dialog.is_none(), "shorter does not ask");
    window.app.set(name, to(130), false);
    let Some(Dialog::Turn { title, .. }) = window.app.dialog.take() else {
        panic!("longer asks");
    };
    assert_eq!(title, "This lowers the protection of this PC");
    window.app.set(name, to(130), true);
    window.app.set(name, to(140), false);
    assert!(window.app.dialog.is_none(), "it was answered");
    assert_eq!(window.app.own.on_its_way(name), Some(&to(140)));
}

/// DUI147: a question looks at the value on its way, not at the one that was read before it.
#[test]
fn test_dui147_a_question_starts_from_what_is_being_written() {
    let (mut window, _) = with_phones(&[("3f9a61c2", 7, "synced")]);
    let name = "remote.device_bound_actions";
    let entry = soos_settings::entry(name).unwrap();
    let choice = |at: usize| entry.choices().get(at).unwrap().value.clone();
    let known = &mut window.app.reading.as_mut().unwrap().known;
    known.values.insert(name, choice(0));
    let both = crate::own_settings::Asked {
        name,
        from: Some(choice(0)),
        to: choice(3),
    };
    let since = Instant::now();
    window.app.own.ask([both], since);
    window.app.own.take(since + Duration::from_secs(9)).unwrap();
    window.app.set(name, choice(0), false);
    assert!(window.app.dialog.is_some(), "it protects less again");
}

/// DUI147: a refusal is said, and the row shows what the file holds again.
#[test]
fn test_dui147_a_refusal_is_said() {
    let (mut window, _) = with_phones(&[("3f9a61c2", 7, "synced")]);
    let given = Arc::default();
    let worker = Given(Some("Nothing was changed."), Arc::clone(&given));
    window.app.feature_runner = FeatureRunner::new(Arc::new(worker), Arc::new(|| {}));
    window.app.turn("remote.allow_unlock", false, false);
    until(&mut window, |window| window.app.failure.is_some());
    assert_eq!(saved(&given).len(), 1);
    let failure = window.app.failure.as_ref().unwrap();
    assert!(failure.text.contains("Nothing was changed."));
    until(&mut window, |window| window.app.own.is_empty());
}

/// One turn of the window: whether it held the close, and whether it closes.
fn turn(window: &mut Window, close: bool) -> [bool; 2] {
    window.passes += 1;
    let mut input = egui::RawInput {
        time: Some(f64::from(window.passes) / 60.0),
        ..Default::default()
    };
    if close {
        let info = input.viewports.entry(egui::ViewportId::ROOT).or_default();
        info.events.push(egui::ViewportEvent::Close);
    }
    let output = window.ctx.run_ui(input, |ui| {
        let ctx = ui.ctx().clone();
        window.app.logic(&ctx, &mut window.frame);
    });
    let asked = |command| {
        let root = output.viewport_output.get(&egui::ViewportId::ROOT);
        root.is_some_and(|root| root.commands.contains(&command))
    };
    [
        asked(egui::ViewportCommand::CancelClose),
        asked(egui::ViewportCommand::Close),
    ]
}

/// DUI147: closing the window waits for a change on its way, and stays open when it failed.
#[test]
fn test_dui147_closing_waits_for_the_change() {
    let (mut window, given) = with_phones(&[("3f9a61c2", 7, "synced")]);
    window.app.turn("remote.allow_unlock", false, false);
    let held = turn(&mut window, true);
    assert_eq!(held, [true, false], "it is not written yet");
    let limit = Instant::now() + Duration::from_secs(5);
    while !turn(&mut window, false)[1] {
        assert!(Instant::now() < limit, "it closes in the end");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(saved(&given).len(), 1, "after the write");
    assert_eq!(turn(&mut window, true), [false, false], "nothing waits");

    // A press in the frame where the wait ends goes on to the next question.
    window.app.closing = Some(Instant::now());
    let ctx = window.ctx.clone();
    let mut goes_on = false;
    let mut input = egui::RawInput::default();
    let info = input.viewports.entry(egui::ViewportId::ROOT).or_default();
    info.events.push(egui::ViewportEvent::Close);
    let _ = ctx.run_ui(input, |ui| goes_on = !window.app.finishes_first(ui.ctx()));
    assert!(goes_on);

    let (mut window, _) = with_phones(&[("3f9a61c2", 7, "synced")]);
    let worker = Given(Some("Nothing was changed."), Arc::default());
    window.app.feature_runner = FeatureRunner::new(Arc::new(worker), Arc::new(|| {}));
    window.app.turn("remote.allow_unlock", false, false);
    assert_eq!(turn(&mut window, true), [true, false]);
    until(&mut window, |window| window.app.failure.is_some());
    for _ in 0..5 {
        let closes = turn(&mut window, false)[1];
        assert!(!closes, "the failure is to be read");
    }
}

/// The lists for the administrator command that the worker was given.
fn lists(given: &std::sync::Mutex<Vec<FeatureAction>>) -> Vec<Vec<crate::own_settings::Asked>> {
    let given = given.lock().unwrap();
    let lists = given.iter().filter_map(|action| match action {
        FeatureAction::SaveSystem(asked) => Some(asked.clone()),
        _ => None,
    });
    lists.collect()
}

/// The same window on a PC whose service was read too.
fn with_service() -> (Window, Arc<std::sync::Mutex<Vec<FeatureAction>>>) {
    let (mut window, given) = with_phones(&[("3f9a61c2", 7, "synced")]);
    let known = &mut window.app.reading.as_mut().unwrap().known;
    let account = soos_settings::Account {
        uid: 1000,
        name: "alice",
    };
    known
        .values
        .extend(soos_settings::read_daemon("", &account));
    for (name, on) in [("flag.disabled", true), ("rule.network-lock", false)] {
        known.values.insert(name, Value::Switch(on));
    }
    (window, given)
}

/// Draws until the dialog is whole.
fn settled(window: &mut Window) -> String {
    for _ in 0..30 {
        window.draw();
    }
    window.draw().join("\n")
}

/// DUI162: changes of the PC wait for Save, whose question says them all; a failure keeps them, a
/// success removes them, and "Cancel" does nothing.
#[test]
fn test_dui162_one_save_for_all() {
    let (mut window, given) = with_service();
    let ctx = window.ctx.clone();
    let tries = "pipeline.rate_limit.max_attempts";
    for ask in [
        Ask::Turn("rule.network-lock", true),
        Ask::Number(tries, 60),
        Ask::Choose("hwkey.mode", 99),
    ] {
        window.app.carry_out(&ctx, ask);
    }
    assert!(window.app.dialog.is_none() && window.app.failure.is_none());
    window.app.carry_out(&ctx, Ask::SaveDraft);
    let said = settled(&mut window);
    for part in [
        "Save these 2 changes?",
        "Protects less. Face checks per minute: from 40 to 60.",
        "Protect the Wi-Fi connection: from Off to On.",
        "administrator password once",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    window.click("Cancel");
    assert!(window.app.dialog.is_none());
    assert!(lists(&given).is_empty() && !window.app.draft.is_empty());

    // It fails: the draft is still there.
    let fails = Given(Some("Nothing was saved."), Arc::clone(&given));
    window.app.feature_runner = FeatureRunner::new(Arc::new(fails), Arc::new(|| {}));
    window.app.carry_out(&ctx, Ask::SaveDraft);
    settled(&mut window);
    window.click("Save");
    until(&mut window, |window| window.app.failure.is_some());
    assert_eq!(lists(&given).len(), 1);
    assert!(lists(&given).iter().all(|list| list.len() == 2));
    until(&mut window, |window| !window.app.changes_wait());
    assert!(!window.app.draft.is_empty());

    let works = Given(None, Arc::clone(&given));
    window.app.feature_runner = FeatureRunner::new(Arc::new(works), Arc::new(|| {}));
    window.app.carry_out(&ctx, Ask::SaveDraft);
    settled(&mut window);
    window.click("Save");
    until(&mut window, |window| window.app.draft.is_empty());
    assert_eq!(lists(&given).len(), 2);

    window.app.carry_out(&ctx, Ask::Number(tries, 60));
    window.app.carry_out(&ctx, Ask::DiscardDraft);
    assert!(window.app.draft.is_empty());
}

/// DUI162: a window with changes that are not saved asks before it closes.
#[test]
fn test_dui162_closing_asks_about_what_is_not_saved() {
    let (mut window, given) = with_service();
    let ctx = window.ctx.clone();
    let change = Ask::Turn("rule.network-lock", true);
    window.app.carry_out(&ctx, change.clone());
    assert_eq!(turn(&mut window, true), [true, false]);
    let said = settled(&mut window);
    assert!(said.contains("Close without saving?"), "{said}");
    window.click("Cancel");
    assert!(window.app.dialog.is_none() && !window.app.draft.is_empty());

    assert_eq!(turn(&mut window, true), [true, false]);
    settled(&mut window);
    window.click("Save");
    assert!(matches!(window.app.dialog, Some(Dialog::SaveDraft(_))));
    window.app.dialog = None;

    assert_eq!(turn(&mut window, true), [true, false]);
    settled(&mut window);
    window.click("Close without saving");
    assert!(window.app.draft.is_empty());
    assert_eq!(turn(&mut window, true), [false, false], "nothing waits");
    assert!(lists(&given).is_empty());
}

/// DUI162: the camera view of the phone has a half in the service: turning it on from its row makes
/// both, the one of the person at once and the other in the bar.
#[test]
fn test_dui162_a_row_with_a_half_in_the_service() {
    let (mut window, _) = with_service();
    let known = &mut window.app.reading.as_mut().unwrap().known;
    known
        .values
        .insert("remote.camera_view", Value::Switch(false));
    window.app.turn("remote.camera_view", true, false);
    assert!(window.app.dialog.is_some(), "it opens the camera");
    assert!(window.app.draft.is_empty() && window.app.own.is_empty());
    window.app.dialog = None;
    window.app.current_tab = AppTab::LiveInspection;
    window.app.turn("remote.camera_view", true, true);
    assert!(!window.app.own.is_empty());
    assert!(window.app.draft.holds("preview.remote_view"));
    // Where it was asked, what waits would not be seen.
    assert_eq!(window.app.current_tab, AppTab::Settings);
}

/// DUI162: the phone at the corner never rises over the buttons of the bar.
#[test]
fn test_dui162_the_phone_stays_down_beside_the_bar() {
    let raised = |draft: bool| {
        let (mut window, _) = with_service();
        if draft {
            let ctx = window.ctx.clone();
            let change = Ask::Turn("rule.network-lock", true);
            window.app.carry_out(&ctx, change);
        }
        settled(&mut window);
        let edge = egui::pos2(1180.0, 720.0);
        window.events.push(egui::Event::PointerMoved(edge));
        settled(&mut window);
        window.app.look.phone.raised()
    };
    assert!(raised(false), "harness control");
    assert!(!raised(true));
}

/// DUI162: a text that is still being typed is in what Save shows, and closing asks about it.
#[test]
fn test_dui162_a_text_being_typed_is_not_lost() {
    let name = "lost_mode.lock_screen_contact";
    let typing = |text: &str| {
        let (mut window, _) = with_service();
        let ctx = window.ctx.clone();
        window.app.carry_out(&ctx, Ask::Open(AppTab::Settings));
        window.app.look.settings.open_section("Protection");
        let sign = Ask::Turn("lost_mode.lock_screen_sign", true);
        window.app.carry_out(&ctx, sign);
        settled(&mut window);
        window.click("Phone number or e-mail");
        window.events.push(egui::Event::Text(text.to_owned()));
        window.draw();
        window.draw();
        assert!(!window.app.draft.holds(name), "it is still being typed");
        window
    };
    let mut window = typing("Desk 4");
    window.click("Save");
    let said = settled(&mut window);
    assert!(
        said.contains("Your contact: from nothing to Desk 4."),
        "{said}"
    );

    let mut window = typing("Desk 4");
    assert_eq!(turn(&mut window, true), [true, false]);
    assert!(window.app.draft.holds(name));

    // One that the lock screen cannot show: the reason is read before a save or the end.
    let mut window = typing("a<b");
    window.click("Save");
    assert!(window.app.failure.is_some() && window.app.dialog.is_none());
    let mut window = typing("a<b");
    window.app.draft = Draft::default();
    assert_eq!(turn(&mut window, true), [true, false]);
    assert!(window.app.failure.is_some() && window.app.dialog.is_none());
}

/// DUI162: closing during a save waits for its end before it says that something is not saved.
#[test]
fn test_dui162_closing_during_a_save() {
    let (mut window, _) = with_service();
    let ctx = window.ctx.clone();
    let change = Ask::Turn("rule.network-lock", true);
    window.app.carry_out(&ctx, change);
    window.app.dialog = Some(Dialog::Unsaved);
    let runner = &mut window.app.feature_runner;
    runner.submit(FeatureAction::SaveSystem(vec![])).unwrap();
    let said = settled(&mut window);
    assert!(!said.contains("not saved yet."), "{said}");
    // It has ended; what this PC has now is being read.
    let limit = Instant::now() + Duration::from_secs(20);
    while window.app.feature_runner.poll().is_empty() {
        assert!(Instant::now() < limit);
        std::thread::sleep(Duration::from_millis(1));
    }
    window.app.settling = true;
    let said = settled(&mut window);
    assert!(!said.contains("not saved yet."), "{said}");
    window.app.settling = false;
    let said = settled(&mut window);
    assert!(said.contains("not saved yet."), "{said}");
}

/// DUI164: a session without a password window opens the dialog of a refusal, with what to do.
#[test]
fn test_dui164_the_dialog_says_what_to_do_without_a_password_window() {
    let mut app = Window::new().app;
    app.note_result(Some(Ask::Pause), Err(NO_PASSWORD_WINDOW.to_owned()), "Done");
    assert!(app.failure.is_none());
    assert!(
        matches!(&app.dialog, Some(Dialog::Refused { cause, .. }) if cause == NO_PASSWORD_WINDOW)
    );
    assert!(refused_text(NO_PASSWORD_WINDOW).contains("start the polkit agent"));
    assert!(!refused_text(NOT_ALLOWED).contains("polkit"));
}
