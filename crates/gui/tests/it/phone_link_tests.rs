//! The code that links a phone (matrix DUI125, DUI126; `AI/architect_spec_desktop_interface.md`
//! section 9): what is read from `soos-remote`, how long it stays, and what is never done with it.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contractual test suite utilizes direct assertions and exact values"
)]

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use soos_gui::feature_control::FeaturePaths;
use soos_gui::phone_link::{Companion, Pace, PhoneLink, Picture, Step, SystemCompanion};
use zeroize::Zeroizing;

/// What `soos-remote phone` prints for the address `pc.tail1234.ts.net` and the false code
/// `01234-56789` (`test_atw6_the_desktop_app_reads_this_very_output` keeps it true).
const OUTPUT: &str = include_str!("../phone_code.txt");

const QUICK: Pace = Pace {
    life: Duration::from_secs(300),
    every: Duration::from_millis(5),
    late: Duration::from_millis(40),
};

/// A companion that answers from memory.
#[derive(Default)]
struct Fake {
    passkeys: AtomicUsize,
    mute: AtomicBool,
    no_code: AtomicBool,
    /// The last phone was replaced by another one.
    other: AtomicBool,
    asked: Mutex<Vec<String>>,
    /// The answers wait until the test lets them go.
    held: AtomicBool,
    /// The same for the codes only.
    codes_held: AtomicBool,
    /// How many codes are being made, now and at most.
    making: AtomicUsize,
    most_making: AtomicUsize,
}

impl Fake {
    fn with(passkeys: usize) -> Arc<Self> {
        let fake = Self::default();
        fake.passkeys.store(passkeys, Ordering::SeqCst);
        Arc::new(fake)
    }

    fn codes(&self) -> usize {
        let asked = self.asked.lock().unwrap();
        asked.iter().filter(|args| *args == "phone").count()
    }

    fn runs(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
}

struct Of(Arc<Fake>);

impl Companion for Of {
    fn run(&self, args: &[&str]) -> Option<Zeroizing<Vec<u8>>> {
        self.0.asked.lock().unwrap().push(args.join(" "));
        let phone = usize::from(args == ["phone"]);
        let making = self.0.making.fetch_add(phone, Ordering::SeqCst) + phone;
        self.0.most_making.fetch_max(making, Ordering::SeqCst);
        while self.0.held.load(Ordering::SeqCst)
            || (phone == 1 && self.0.codes_held.load(Ordering::SeqCst))
        {
            std::thread::sleep(Duration::from_millis(1));
        }
        self.0.making.fetch_sub(phone, Ordering::SeqCst);
        if self.0.mute.load(Ordering::SeqCst) {
            return None;
        }
        let said = match args {
            ["phone"] if self.0.no_code.load(Ordering::SeqCst) => "no code\n".to_owned(),
            ["phone"] => OUTPUT.to_owned(),
            ["passkeys", "list"] => {
                let mut said = "Configuration: /x\nPasskey store: /y\n".to_owned();
                for n in 1..=self.0.passkeys.load(Ordering::SeqCst) {
                    let n = n + 7 * usize::from(self.0.other.load(Ordering::SeqCst));
                    said.push_str(&format!(
                        "{n}  kind=passkey-synced  created_unix_s=1  synced  fingerprint=0000000{n}\n"
                    ));
                }
                said
            }
            other => panic!("{other:?} is not for the app to run"),
        };
        Some(Zeroizing::new(said.into_bytes()))
    }
}

fn start(fake: &Arc<Fake>, pace: Pace) -> PhoneLink {
    let of = Of(Arc::clone(fake));
    PhoneLink::start(move || Some(Box::new(of)), pace, Arc::new(|| {}))
}

fn until(link: &mut PhoneLink, wanted: fn(&Step) -> bool) {
    let limit = Instant::now() + Duration::from_secs(10);
    while !wanted(link.step()) {
        assert!(Instant::now() < limit, "it stays at {:?}", link.step());
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Nothing is asked of the companion any more.
fn comes_to_rest(fake: &Fake) {
    let limit = Instant::now() + Duration::from_secs(10);
    let mut runs = usize::MAX;
    while std::mem::replace(&mut runs, fake.runs()) != fake.runs() {
        assert!(Instant::now() < limit, "it still runs");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// DUI125: the symbol that is drawn is the one that `soos-remote` printed, module by module.
#[test]
fn test_dui125_the_symbol_is_read_whole() {
    let picture = Picture::read(OUTPUT.as_bytes()).unwrap();
    let lines: Vec<&str> = OUTPUT.lines().take_while(|line| !line.is_empty()).collect();
    let side = lines[0].chars().count();
    assert_eq!(picture.side(), side);
    let rows: Vec<&[bool]> = picture.rows().collect();
    assert_eq!(rows.len(), side);
    for (y, row) in rows.iter().enumerate() {
        assert_eq!(row.len(), side);
        for (x, dark) in row.iter().enumerate() {
            let block = lines[y / 2].chars().nth(x).unwrap();
            let light = match block {
                '\u{2588}' => true,
                '\u{2580}' => y % 2 == 0,
                '\u{2584}' => y % 2 == 1,
                _ => false,
            };
            assert_eq!(*dark, !light, "{x} {y}");
        }
    }
    // The three corners that a phone looks for.
    for (x, y) in [(4, 4), (side - 5, 4), (4, side - 5)] {
        assert!(rows[y][x]);
    }
}

/// DUI125: anything but a whole symbol followed by its address gives no picture.
#[test]
fn test_dui125_nothing_else_is_drawn() {
    let lines: Vec<&str> = OUTPUT.lines().collect();
    let last = lines.iter().position(|line| line.is_empty()).unwrap();
    let without = |n: usize| {
        let mut left = lines.clone();
        left.remove(n);
        left.join("\n")
    };
    let dark_edge = OUTPUT.replacen('\u{2588}', " ", 1);
    let other_sign = OUTPUT.replacen('\u{2580}', "#", 1);
    let short_line = OUTPUT.replacen('\u{2588}', "", 1);
    let other_address = OUTPUT.replace("https://", "http://");
    let no_code = OUTPUT.replace("#enroll=", "#");
    for (case, text) in [
        ("empty", String::new()),
        ("a line less", without(0)),
        ("no empty line", without(last)),
        ("no address", without(last + 1)),
        ("a dark edge", dark_edge),
        ("another sign", other_sign),
        ("a short line", short_line),
        ("another address", other_address),
        ("an address without a code", no_code),
        (
            "too large",
            format!("{}\n", "\u{2588}".repeat(187)).repeat(94),
        ),
        ("a refusal", "Passkey store not found at /x.\n".to_owned()),
    ] {
        assert!(Picture::read(text.as_bytes()).is_none(), "{case}");
    }
    assert!(Picture::read(&[0xff; 64]).is_none());
}

/// DUI125: nothing of the code is said by the types that hold it.
#[test]
fn test_dui125_debug_says_nothing() {
    let fake = Fake::with(0);
    let mut link = start(&fake, QUICK);
    until(&mut link, |step| matches!(step, Step::Code(_)));
    let said = format!("{:?} {:?}", link.step(), Picture::read(OUTPUT.as_bytes()));
    for part in ["01234", "56789", "true", "false", "enroll", "pc.tail"] {
        assert!(!said.contains(part), "{said}");
    }
}

/// DUI126: one click asks for one code. It leaves when a phone is linked, and so when a phone takes
/// the place of another one.
#[test]
fn test_dui126_a_phone_is_linked() {
    let fake = Fake::with(1);
    let mut link = start(&fake, QUICK);
    until(&mut link, |step| matches!(step, Step::Code(_)));
    assert!(link.left() > Duration::from_secs(200) && link.left() <= QUICK.life);
    while fake.runs() < 6 {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(
        matches!(link.step(), Step::Code(_)),
        "the same phone as before"
    );
    fake.passkeys.store(2, Ordering::SeqCst);
    until(&mut link, |step| matches!(step, Step::Linked));
    assert_eq!(fake.codes(), 1);

    let fake = Fake::with(1);
    let mut link = start(&fake, QUICK);
    until(&mut link, |step| matches!(step, Step::Code(_)));
    fake.other.store(true, Ordering::SeqCst);
    until(&mut link, |step| matches!(step, Step::Linked));
}

/// DUI126: the picture leaves at the end of its life, a phone that was linked at the last moment is
/// still seen, and then nothing runs any more.
#[test]
fn test_dui126_a_code_expires() {
    let short = Pace {
        life: Duration::from_millis(60),
        late: Duration::from_secs(20),
        ..QUICK
    };
    let fake = Fake::with(0);
    let mut link = start(&fake, short);
    until(&mut link, |step| matches!(step, Step::Expired));
    assert_eq!(link.left(), Duration::ZERO);
    fake.passkeys.store(1, Ordering::SeqCst);
    until(&mut link, |step| matches!(step, Step::Linked));

    let fake = Fake::with(0);
    let mut link = start(
        &fake,
        Pace {
            life: short.life,
            ..QUICK
        },
    );
    until(&mut link, |step| matches!(step, Step::Expired));
    comes_to_rest(&fake);
    assert_eq!(fake.codes(), 1);
}

/// DUI126: no code is asked when a fifth phone would be refused, nor when the companion does not
/// answer, and a code that cannot be drawn is not shown.
#[test]
fn test_dui126_no_code_that_would_be_of_no_use() {
    let full = Fake::with(4);
    until(&mut start(&full, QUICK), |step| matches!(step, Step::Full));
    let mute = Fake::with(0);
    mute.mute.store(true, Ordering::SeqCst);
    until(&mut start(&mute, QUICK), |step| {
        matches!(step, Step::Failed)
    });
    assert_eq!(full.codes() + mute.codes(), 0);
    let broken = Fake::with(0);
    broken.no_code.store(true, Ordering::SeqCst);
    until(&mut start(&broken, QUICK), |step| {
        matches!(step, Step::Failed)
    });
    // As root, or without a home folder, there is no companion.
    let mut none = PhoneLink::start(|| None, QUICK, Arc::new(|| {}));
    until(&mut none, |step| matches!(step, Step::Failed));
}

/// DUI126: nothing runs once the dialog has gone.
#[test]
fn test_dui126_the_thread_ends_with_the_dialog() {
    let fake = Fake::with(0);
    let mut link = start(&fake, QUICK);
    until(&mut link, |step| matches!(step, Step::Code(_)));
    drop(link);
    comes_to_rest(&fake);
}

/// DUI126: a dialog that is closed before the code is made has none made, and two dialogs in a row
/// have theirs one after the other: the companion keeps the last one, which is the one on screen.
#[test]
fn test_dui126_no_code_for_a_dialog_that_has_gone() {
    let fake = Fake::with(0);
    fake.held.store(true, Ordering::SeqCst);
    let link = start(&fake, QUICK);
    while fake.runs() < 1 {
        std::thread::sleep(Duration::from_millis(1));
    }
    drop(link);
    fake.held.store(false, Ordering::SeqCst);
    comes_to_rest(&fake);
    assert_eq!((fake.runs(), fake.codes()), (1, 0));

    fake.codes_held.store(true, Ordering::SeqCst);
    let first = start(&fake, QUICK);
    while fake.codes() < 1 {
        std::thread::sleep(Duration::from_millis(1));
    }
    drop(first);
    let mut second = start(&fake, QUICK);
    // The second one reads the passkeys, and would then ask for its code beside the first.
    while fake.runs() < 4 {
        std::thread::sleep(Duration::from_millis(1));
    }
    std::thread::sleep(Duration::from_millis(50));
    fake.codes_held.store(false, Ordering::SeqCst);
    until(&mut second, |step| matches!(step, Step::Code(_)));
    assert_eq!(fake.codes(), 2);
    assert_eq!(fake.most_making.load(Ordering::SeqCst), 1);
}

/// DUI126: the program is the one of the unit, in the home of the account, with the file that the app
/// reads. Root has none.
#[test]
fn test_dui126_the_program_of_the_account() {
    let paths = |running_as_root| FeaturePaths {
        running_as_root,
        uid: 0,
        ..FeaturePaths::system()
    };
    let own = SystemCompanion::of(paths(false)).unwrap();
    let root = nix::unistd::User::from_uid(nix::unistd::Uid::from_raw(0));
    let home = root.unwrap().unwrap().dir;
    assert_eq!(own.program(), home.join(".local/bin/soos-remote"));
    let unit = include_str!("../../../../packaging/soos-remote.service");
    assert!(unit.contains("ExecStart=%h/.local/bin/soos-remote\n"));
    assert!(SystemCompanion::of(paths(true)).is_none());
}

/// DUI126: the companion is run without a shell, is given its file, and is killed when it does not
/// answer; what it says is bounded, and a failure gives nothing.
#[test]
fn test_dui126_the_runs_are_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let script = |name: &str, body: &str| -> PathBuf {
        let path = dir.path().join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    };
    let config = Some(PathBuf::from("/x/remote $(id).toml"));
    let limit = Duration::from_secs(10);
    let run = |program: PathBuf, limit: Duration| {
        SystemCompanion::at(program, config.clone(), limit).run(&["passkeys", "list"])
    };
    let echo = run(script("echo", "printf '%s|' \"$@\""), limit).unwrap();
    assert_eq!(&echo[..], b"--config|/x/remote $(id).toml|passkeys|list|");
    assert!(run(script("fails", "echo said; exit 3"), limit).is_none());
    assert!(run(script("long", "head -c 40000 /dev/zero"), limit).is_none());
    assert!(run(dir.path().join("absent"), limit).is_none());
    let began = Instant::now();
    assert!(run(script("hangs", "exec sleep 30"), Duration::from_millis(200)).is_none());
    assert!(began.elapsed() < Duration::from_secs(10));
}
