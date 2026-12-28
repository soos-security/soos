//! `soos-admin settings apply` on a PC made of a folder and of programs that answer what the test
//! says (GitHub #920.6, DUI154 to DUI157).

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "Contractual test suite utilizes direct assertions, unwrap, and indexing"
)]

use std::cell::RefCell;
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use soos_admin_cli::hwkey::KeyRow;
use soos_admin_cli::settings_apply::{apply, caller, opens, Caller, Place, Ran, System};
use soos_settings::{Answer, Asked, Value};

const ON: Value = Value::Switch(true);
const OFF: Value = Value::Switch(false);
const OLD: &str = "# mine\n[pipeline.rate_limit]\nmax_attempts = 40\n";
const CHECK: &str = "/usr/libexec/soos/soos-daemon --check-config --config";
const SHOW: &str = "/usr/bin/systemctl show --property=ActiveState --value soos-daemon.service";
const RESET: &str = "/usr/bin/systemctl reset-failed soos-daemon.service";
const RESTART: &str = "/usr/bin/systemctl restart soos-daemon.service";
const RELOAD: &str = "/usr/bin/systemctl daemon-reload";
const ENROLL: &str = "/usr/bin/soos-enroll presence";

struct Pc {
    dir: tempfile::TempDir,
    place: Place,
    /// The service runs.
    active: RefCell<bool>,
    /// The service comes up while the new file is checked.
    comes_up: RefCell<bool>,
    /// Another word of systemd for its state, once; an empty one is no answer.
    state: RefCell<Option<&'static str>>,
    /// The words of a `daemon.toml` with which the service does not start.
    dies_with: RefCell<Option<&'static str>>,
    /// What `--check-config` says against the file.
    refuses: RefCell<Option<&'static str>>,
    /// The start of a command that fails.
    fails: RefCell<Option<&'static str>>,
    /// What another program writes in `daemon.toml` while the service starts.
    meanwhile: RefCell<Option<&'static str>>,
    arrival: RefCell<bool>,
    calls: RefCell<Vec<String>>,
    journal: RefCell<Vec<String>>,
}

impl System for Pc {
    fn run(&self, program: &str, args: &[&str], env: &[(&str, &str)], _: Duration) -> Option<Ran> {
        let line = format!("{program} {}", args.join(" "));
        let told = if line.starts_with(CHECK) {
            // The candidate is a file of its own, for nobody else.
            let path = Path::new(args[2]);
            let mode = fs::metadata(path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
            assert_ne!(path, self.toml());
            assert_eq!(path.parent(), self.toml().parent());
            CHECK.to_owned()
        } else {
            line.clone()
        };
        self.calls.borrow_mut().push(told);
        let good = |out: &str| {
            Some(Ran {
                ok: true,
                out: out.to_owned(),
                err: String::new(),
            })
        };
        let bad = |err: &str| {
            Some(Ran {
                ok: false,
                out: String::new(),
                err: format!("{err}\n"),
            })
        };
        if self
            .fails
            .borrow()
            .is_some_and(|start| line.starts_with(start))
        {
            return bad("Error: it failed");
        }
        if line.starts_with(CHECK) {
            if self.comes_up.take() {
                *self.active.borrow_mut() = true;
            }
            return match *self.refuses.borrow() {
                Some(why) => bad(&format!("soos-daemon: configuration refused: {why}")),
                None => good("valid"),
            };
        }
        if line == SHOW {
            if let Some(word) = self.state.borrow_mut().take() {
                return (!word.is_empty()).then(|| good(word)).flatten();
            }
            return good(if *self.active.borrow() {
                "active\n"
            } else {
                "inactive\n"
            });
        }
        if line == RESTART {
            let text = fs::read_to_string(self.toml()).unwrap_or_default();
            let dies = self
                .dies_with
                .borrow()
                .is_some_and(|words| text.contains(words));
            *self.active.borrow_mut() = !dies;
            if let Some(theirs) = self.meanwhile.borrow_mut().take() {
                fs::write(self.toml(), theirs).unwrap();
            }
            return if dies { bad("Job failed.") } else { good("") };
        }
        if line.starts_with(ENROLL) {
            assert_eq!(env, [("PKEXEC_UID", "1000")]);
            match args[1] {
                "status" => {}
                word => *self.arrival.borrow_mut() = word == "on",
            }
            let word = if *self.arrival.borrow() { "on" } else { "off" };
            return good(&format!("Presence auto-unlock for UID 1000: {word}\n"));
        }
        good("")
    }

    fn journal(&self, line: &str) {
        self.journal.borrow_mut().push(line.to_owned());
    }
}

impl Pc {
    fn toml(&self) -> PathBuf {
        self.dir.path().join("etc/soos/daemon.toml")
    }

    fn at(&self, path: &str) -> PathBuf {
        self.dir.path().join(path)
    }

    fn text(&self) -> String {
        fs::read_to_string(self.toml()).unwrap()
    }

    fn save(&self, asked: &[Asked], lower: bool) -> Answer {
        self.calls.borrow_mut().clear();
        self.journal.borrow_mut().clear();
        let me = Caller {
            uid: 1000,
            name: "alice".to_owned(),
        };
        let answer = apply(&self.place, self, &me, asked, lower);
        // Whatever happened, nothing of its own stays in the folder.
        let left = fs::read_dir(self.at("etc/soos")).map(|all| {
            all.map(|one| one.unwrap().file_name().into_string().unwrap())
                .filter(|name| name.contains("tmp"))
                .collect::<Vec<_>>()
        });
        assert!(left.is_ok_and(|left| left.is_empty()));
        answer
    }

    /// What was run, without the questions about the state of the service.
    fn did(&self) -> Vec<String> {
        let calls = self.calls.borrow();
        calls.iter().filter(|line| *line != SHOW).cloned().collect()
    }

    /// Every file below the folder, with what it holds.
    fn files(&self) -> Vec<(PathBuf, String)> {
        fn walk(folder: &Path, all: &mut Vec<(PathBuf, String)>) {
            for one in fs::read_dir(folder).unwrap() {
                let path = one.unwrap().path();
                if path.is_dir() {
                    walk(&path, all);
                } else {
                    all.push((path.clone(), fs::read_to_string(&path).unwrap()));
                }
            }
        }
        let mut all = Vec::new();
        walk(self.dir.path(), &mut all);
        all.retain(|(path, _)| !path.ends_with("soos-settings.lock"));
        all.sort();
        all
    }
}

fn pc() -> Pc {
    let dir = tempfile::tempdir().unwrap();
    for folder in [
        "etc",
        "etc/soos",
        "etc/polkit-1",
        "etc/polkit-1/rules.d",
        "run",
    ] {
        fs::create_dir(dir.path().join(folder)).unwrap();
        let mode = fs::Permissions::from_mode(0o755);
        fs::set_permissions(dir.path().join(folder), mode).unwrap();
    }
    let toml = dir.path().join("etc/soos/daemon.toml");
    fs::write(&toml, OLD).unwrap();
    fs::set_permissions(&toml, fs::Permissions::from_mode(0o640)).unwrap();
    Pc {
        place: Place {
            root: dir.path().to_owned(),
            owner: nix::unistd::geteuid().as_raw(),
        },
        dir,
        active: RefCell::new(true),
        comes_up: RefCell::default(),
        state: RefCell::default(),
        dies_with: RefCell::default(),
        refuses: RefCell::default(),
        fails: RefCell::default(),
        meanwhile: RefCell::default(),
        arrival: RefCell::new(false),
        calls: RefCell::default(),
        journal: RefCell::default(),
    }
}

fn ask(name: &'static str, from: Value, to: Value) -> Asked {
    Asked {
        name,
        from: Some(from),
        to,
    }
}

fn checks(from: i64, to: i64) -> Asked {
    let name = "pipeline.rate_limit.max_attempts";
    ask(name, Value::Number(from), Value::Number(to))
}

/// DUI154: one check, one write, one restart, one line of the journal for each change.
#[test]
fn test_dui154_a_list_is_one_write_and_one_restart() {
    let pc = pc();
    let contact = ask(
        "lost_mode.lock_screen_contact",
        Value::Text(String::new()),
        Value::Text("alice@example.com".to_owned()),
    );
    assert_eq!(pc.save(&[checks(40, 30), contact], false), Answer::Saved);
    let text = pc.text();
    assert!(text.starts_with("# mine\n") && text.contains("max_attempts = 30\n"));
    assert!(text.contains("lock_screen_contact = \"alice@example.com\"\n"));
    assert_eq!(pc.did(), [CHECK, RESET, RESTART]);
    let mode = fs::metadata(pc.toml()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o640);
    assert_eq!(
        *pc.journal.borrow(),
        [
            "Setting pipeline.rate_limit.max_attempts changed from 40 to 30, by UID 1000",
            "Setting lost_mode.lock_screen_contact changed, by UID 1000",
        ]
    );
    // The same list again: the page showed something else than what is there now.
    assert_eq!(pc.save(&[checks(40, 30)], true), Answer::Changed);
    // Already so: nothing to do.
    assert_eq!(pc.save(&[checks(30, 30)], false), Answer::Saved);
    assert!(pc.did().is_empty() && pc.journal.borrow().is_empty());
}

/// DUI154: a PC without the file or its folder gets both, open to be read by every login program.
#[test]
fn test_dui154_without_a_file_yet() {
    let pc = pc();
    fs::remove_dir_all(pc.at("etc/soos")).unwrap();
    assert_eq!(pc.save(&[checks(40, 30)], false), Answer::Saved);
    let mode = |path: &str| fs::metadata(pc.at(path)).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode("etc/soos"), 0o755);
    assert_eq!(mode("etc/soos/daemon.toml"), 0o644);
}

/// DUI154: a paused service gets the file and is not started.
#[test]
fn test_dui154_paused_stays_paused() {
    let pc = pc();
    *pc.active.borrow_mut() = false;
    assert_eq!(pc.save(&[checks(40, 30)], false), Answer::SavedPaused);
    assert_eq!(pc.did(), [CHECK]);
    assert!(pc.text().contains("30"));
    // Somebody starts it, with the old file, while the new one is checked.
    *pc.comes_up.borrow_mut() = true;
    assert_eq!(pc.save(&[checks(30, 20)], false), Answer::Saved);
}

/// DUI154: a service on its way up may have read the old file already, so it starts again; when its
/// state cannot be read, nothing is saved.
#[test]
fn test_dui154_a_state_that_is_not_plain() {
    let pc = pc();
    *pc.state.borrow_mut() = Some("activating\n");
    assert_eq!(pc.save(&[checks(40, 30)], false), Answer::Saved);
    assert_eq!(pc.did(), [CHECK, RESET, RESTART]);
    for word in ["failed\n", "deactivating\n"] {
        *pc.state.borrow_mut() = Some(word);
        let (from, to) = if word == "failed\n" {
            (30, 20)
        } else {
            (20, 10)
        };
        let answer = pc.save(&[checks(from, to)], false);
        assert_eq!(answer, Answer::SavedPaused, "{word}");
    }
    let before = pc.files();
    *pc.state.borrow_mut() = Some("");
    let answer = pc.save(&[checks(10, 8)], false);
    assert!(matches!(answer, Answer::Failed(_)), "{answer:?}");
    assert_eq!(pc.files(), before);
}

/// DUI155: a key opens the session only when it still counts, and a plain stick only where the new file
/// accepts it.
#[test]
fn test_dui155_a_key_that_counts() {
    let key = |kind, status, compromised| KeyRow {
        key_id: "07".to_owned(),
        user: "alice".to_owned(),
        label: "mine".to_owned(),
        kind,
        status,
        compromised,
    };
    let good = key("fido2", "active", false);
    let one = [good];
    assert!(opens(&one, "alice", false) && !opens(&one, "bob", false));
    let stick = [key("stick", "active", false)];
    assert!(opens(&stick, "alice", true) && !opens(&stick, "alice", false));
    let gone = [key("fido2", "revoked", false), key("fido2", "active", true)];
    assert!(!opens(&gone, "alice", true));

    // Not accepting the stick any more, while a key is required.
    let pc = pc();
    let file = "[hwkey]\nmode = \"key_and_face\"\nplain_stick = true\n";
    fs::write(pc.toml(), file).unwrap();
    let off = ask("hwkey.plain_stick", ON, OFF);
    assert_eq!(pc.save(&[off], true), Answer::NoKey);
    assert_eq!(pc.text(), file);
}

/// DUI155: whatever the mask of the program that asked, no folder or file made here is open to others;
/// a folder of the service that already is keeps everything from being saved.
#[test]
fn test_dui155_nothing_is_made_open_to_others() {
    if std::env::var_os("SOOS_OPEN_MASK").is_none() {
        let me = std::env::current_exe().unwrap();
        let name = "settings_apply_tests::test_dui155_nothing_is_made_open_to_others";
        let ran = std::process::Command::new("/bin/sh")
            .args(["-c", "umask 0; exec \"$0\" \"$@\""])
            .arg(me)
            .args(["--exact", name])
            .env("SOOS_OPEN_MASK", "1")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&ran.stdout).into_owned();
        assert!(ran.status.success() && said.contains("1 passed"), "{said}");
        return;
    }
    let pc = pc();
    let removal = ask("hwkey.lock_on_removal", OFF, ON);
    let asked = [removal, ask("flag.gdm.disable", ON, OFF)];
    assert_eq!(pc.save(&asked, true), Answer::Saved);
    let folder = "etc/systemd/system/soos-daemon.service.d";
    let mode = |path: &str| fs::metadata(pc.at(path)).unwrap().permissions().mode();
    for path in [
        "etc/systemd",
        folder,
        "etc/soos/gdm.disable",
        "etc/soos/daemon.toml",
    ] {
        assert_eq!(mode(path) & 0o022, 0, "{path}");
    }

    let open = fs::Permissions::from_mode(0o777);
    fs::remove_file(pc.at(folder).join("50-soos-hwkey-fido2.conf")).unwrap();
    fs::write(pc.toml(), OLD).unwrap();
    fs::set_permissions(pc.toml(), fs::Permissions::from_mode(0o644)).unwrap();
    fs::set_permissions(pc.at(folder), open).unwrap();
    let answer = pc.save(&[ask("hwkey.lock_on_removal", OFF, ON)], true);
    assert!(matches!(answer, Answer::PutBack(_)), "{answer:?}");
    assert_eq!(pc.text(), OLD);
}

/// DUI155: what is refused leaves every file as it was and runs nothing that changes the PC.
#[test]
fn test_dui155_what_is_refused() {
    let pc = pc();
    let before = pc.files();
    let refused = |asked: &[Asked], lower: bool| {
        let answer = pc.save(asked, lower);
        assert_eq!(pc.files(), before, "{answer:?}");
        assert!(pc.did().iter().all(|line| line == CHECK), "{answer:?}");
        assert!(pc.journal.borrow().is_empty(), "{answer:?}");
        answer
    };
    // Another value was shown.
    assert_eq!(refused(&[checks(50, 30)], true), Answer::Changed);
    // It protects less, and nobody said so. The command knows it by itself.
    assert_eq!(refused(&[checks(40, 60)], false), Answer::Lowers);
    let unknown = Asked {
        from: None,
        ..checks(40, 60)
    };
    assert_eq!(refused(&[unknown], false), Answer::Lowers);
    // A mode of the key without a key.
    let mode = |word| ask("hwkey.mode", Value::Word("off"), Value::Word(word));
    assert_eq!(refused(&[mode("key_only")], true), Answer::NoKey);
    // The service says no.
    *pc.refuses.borrow_mut() = Some("[pipeline] nope");
    let answer = refused(&[checks(40, 30)], false);
    assert_eq!(answer, Answer::Refused("[pipeline] nope".to_owned()));
    *pc.refuses.borrow_mut() = None;
    // The service cannot be asked.
    *pc.fails.borrow_mut() = Some(CHECK);
    assert!(matches!(
        refused(&[checks(40, 30)], false),
        Answer::Refused(_)
    ));
    *pc.fails.borrow_mut() = None;
    // A key written by hand in a table that is no table.
    fs::write(pc.toml(), "[").unwrap();
    let before = pc.files();
    assert_eq!(pc.save(&[checks(40, 30)], true), Answer::Changed);
    assert_eq!(pc.files(), before);
}

/// DUI155: a link, a file or a folder that somebody else can write, and a second command.
#[test]
fn test_dui155_files_that_are_not_safe() {
    let pc = pc();
    let asked = [checks(40, 30)];
    let failed = |words: &str| match pc.save(&asked, false) {
        Answer::Failed(why) => assert!(why.contains(words), "{why}"),
        other => panic!("{other:?}"),
    };
    let set = |path: &str, mode| {
        fs::set_permissions(pc.at(path), fs::Permissions::from_mode(mode)).unwrap();
    };
    set("etc/soos/daemon.toml", 0o664);
    failed("others can write it");
    set("etc/soos/daemon.toml", 0o644);
    set("etc/soos", 0o777);
    failed("others can write it");
    set("etc/soos", 0o755);
    let real = pc.at("etc/soos/real.toml");
    fs::rename(pc.toml(), &real).unwrap();
    symlink(&real, pc.toml()).unwrap();
    failed("symbolic link");
    assert_eq!(fs::read_to_string(&real).unwrap(), OLD);
    fs::rename(&real, pc.toml()).unwrap();

    let held = fs::File::open(pc.at("run/soos-settings.lock")).unwrap();
    let lock = nix::fcntl::Flock::lock(held, nix::fcntl::FlockArg::LockExclusiveNonblock);
    assert_eq!(pc.save(&asked, false), Answer::Busy);
    drop(lock);
    assert_eq!(pc.save(&asked, false), Answer::Saved);
}

/// DUI156: what closes comes before the restart, what opens after it, all of it in one request.
#[test]
fn test_dui156_flags_the_arrival_and_the_wifi_rule() {
    let pc = pc();
    let arrive = |from, to| Asked {
        name: "arrival",
        from,
        to,
    };
    let rule = pc.at("etc/polkit-1/rules.d/49-soos-network-lock.rules");
    let disabled = pc.at("etc/soos/disabled");
    fs::write(pc.toml(), "[presence]\nenabled = false\n").unwrap();

    let all = [
        arrive(Some(OFF), ON),
        ask("rule.network-lock", OFF, ON),
        ask("flag.gdm.disable", ON, OFF),
    ];
    assert_eq!(pc.save(&all, false), Answer::Lowers);
    assert_eq!(pc.save(&all, true), Answer::Saved);
    assert_eq!(pc.text(), "[presence]\nenabled = true\n");
    assert!(rule.exists() && pc.at("etc/soos/gdm.disable").exists());
    assert!(*pc.arrival.borrow());
    let status = format!("{ENROLL} status");
    let on = format!("{ENROLL} on");
    // The account is let in only once the service runs with the new file.
    assert_eq!(pc.did(), [&status, CHECK, RESET, RESTART, &on]);

    // Off is its flag file only, and nothing needs a restart.
    let off = [
        arrive(Some(ON), OFF),
        ask("rule.network-lock", ON, OFF),
        ask("flag.disabled", ON, OFF),
    ];
    assert_eq!(pc.save(&off, true), Answer::Saved);
    assert!(pc.at("etc/soos/presence.disable").exists() && disabled.exists());
    assert!(!rule.exists() && *pc.arrival.borrow());
    assert_eq!(pc.did(), [status]);
    // An account that the page could not see.
    assert_eq!(pc.save(&[arrive(None, ON)], true), Answer::Saved);
    assert!(!pc.at("etc/soos/presence.disable").exists());
}

/// DUI156: the drop-ins follow the settings of the key; one of the administrator is not touched.
#[test]
fn test_dui156_the_drop_ins_of_the_key() {
    let pc = pc();
    let folder = pc.at("etc/systemd/system/soos-daemon.service.d");
    let fido2 = folder.join("50-soos-hwkey-fido2.conf");
    let removal = |from, to| [ask("hwkey.lock_on_removal", from, to)];
    assert_eq!(pc.save(&removal(OFF, ON), false), Answer::Saved);
    let packaged = include_str!("../../../../packaging/hwkey/hwkey-fido2.conf");
    assert_eq!(fs::read_to_string(&fido2).unwrap(), packaged);
    assert_eq!(pc.did(), [CHECK, RELOAD, RESET, RESTART]);
    assert_eq!(pc.save(&removal(ON, OFF), true), Answer::Saved);
    assert!(!fido2.exists());

    fs::write(&fido2, "[Service]\n").unwrap();
    assert_eq!(pc.save(&removal(OFF, ON), false), Answer::Saved);
    assert_eq!(pc.save(&removal(ON, OFF), true), Answer::Saved);
    assert_eq!(fs::read_to_string(&fido2).unwrap(), "[Service]\n");
}

/// DUI157: a service that does not come back: every file, flag and choice is as before, and the
/// service runs again.
#[test]
fn test_dui157_everything_goes_back() {
    let pc = pc();
    *pc.dies_with.borrow_mut() = Some("max_attempts = 30");
    let before = pc.files();
    let all = [
        checks(40, 30),
        ask("flag.disabled", ON, OFF),
        ask("rule.network-lock", OFF, ON),
        ask("hwkey.lock_on_removal", OFF, ON),
        ask("arrival", OFF, ON),
    ];
    let answer = pc.save(&all, true);
    assert!(matches!(answer, Answer::PutBack(_)), "{answer:?}");
    assert_eq!(pc.files(), before);
    assert!(*pc.active.borrow() && !*pc.arrival.borrow());
    let did = pc.did();
    let end = did.get(did.len() - 6..).unwrap();
    assert_eq!(end, [RELOAD, RESET, RESTART, RELOAD, RESET, RESTART]);
    assert_eq!(pc.journal.borrow().len(), 1);

    // The last step fails, after the restart: the file goes back too.
    *pc.dies_with.borrow_mut() = None;
    *pc.fails.borrow_mut() = Some("/usr/bin/soos-enroll presence on");
    fs::write(pc.toml(), "[presence]\nenabled = false\n").unwrap();
    let before = pc.files();
    let answer = pc.save(&[ask("arrival", OFF, ON)], true);
    assert_eq!(answer, Answer::PutBack("Error: it failed".to_owned()));
    assert_eq!(pc.files(), before);
    assert_eq!(pc.did().last().map(String::as_str), Some(RESTART));

    // The first step fails: the service never stopped.
    *pc.fails.borrow_mut() = None;
    fs::write(pc.toml(), OLD).unwrap();
    fs::remove_dir(pc.at("etc/polkit-1/rules.d")).unwrap();
    let before = pc.files();
    let two = [ask("rule.network-lock", OFF, ON), checks(40, 30)];
    assert!(matches!(pc.save(&two, false), Answer::PutBack(_)));
    assert_eq!(pc.files(), before);
    assert_eq!(pc.did(), [CHECK]);
}

/// DUI157: what was so before the command stays so after its way back.
#[test]
fn test_dui157_what_was_there_before_stays() {
    let pc = pc();
    // The account had already chosen; only the settings of the service kept it out.
    *pc.arrival.borrow_mut() = true;
    fs::write(pc.toml(), "[presence]\nenabled = false\n").unwrap();
    *pc.dies_with.borrow_mut() = Some("enabled = true");
    let before = pc.files();
    let answer = pc.save(&[ask("arrival", OFF, ON)], true);
    assert!(matches!(answer, Answer::PutBack(_)), "{answer:?}");
    assert!(*pc.arrival.borrow());
    assert_eq!(pc.files(), before);

    // The part of the Wi-Fi rule for airplane mode was there alone.
    let udev = pc.at("etc/udev/rules.d");
    fs::create_dir_all(&udev).unwrap();
    for folder in ["etc/udev", "etc/udev/rules.d"] {
        let mode = fs::Permissions::from_mode(0o755);
        fs::set_permissions(pc.at(folder), mode).unwrap();
    }
    let on = [ask("rule.network-lock", OFF, ON)];
    assert_eq!(pc.save(&on, true), Answer::Saved);
    let both = pc.files().len();
    let rfkill = udev.join("72-soos-network-lock-rfkill.rules");
    fs::write(
        &rfkill,
        soos_admin_cli::network_lock::NETWORK_LOCK_RFKILL_RULE,
    )
    .unwrap();
    fs::remove_file(pc.at("etc/polkit-1/rules.d/49-soos-network-lock.rules")).unwrap();
    let before = pc.files();
    assert_eq!(before.len(), both);
    let two = [ask("rule.network-lock", OFF, ON), ask("arrival", OFF, ON)];
    assert!(matches!(pc.save(&two, true), Answer::PutBack(_)));
    assert_eq!(pc.files(), before);
}

/// DUI157: a service that does not start with the old file either, and a file that another program
/// changed meanwhile: the answer says that not everything is back.
#[test]
fn test_dui157_not_everything_is_back() {
    let pc = pc();
    *pc.dies_with.borrow_mut() = Some("max_attempts");
    let answer = pc.save(&[checks(40, 30)], false);
    assert!(matches!(answer, Answer::NotPutBack(_)), "{answer:?}");
    assert_eq!(pc.text(), OLD, "the file is back even so");
    let journal = pc.journal.borrow().join("\n");
    for part in [
        "asked by UID 1000",
        "Perhaps so now: Setting",
        "from 40 to 30",
    ] {
        assert!(journal.contains(part), "{part}: {journal}");
    }
    assert!(!*pc.active.borrow());

    *pc.active.borrow_mut() = true;
    *pc.dies_with.borrow_mut() = Some("max_attempts = 30");
    *pc.meanwhile.borrow_mut() = Some("# theirs\n");
    let answer = pc.save(&[checks(40, 30)], false);
    assert!(matches!(answer, Answer::NotPutBack(_)), "{answer:?}");
    assert_eq!(pc.text(), "# theirs\n");
}

/// DUI154: the program itself says one line for the app; without root it does nothing.
#[test]
fn test_dui154_the_program_needs_root() {
    if nix::unistd::geteuid().is_root() {
        return;
    }
    let ran = std::process::Command::new(env!("CARGO_BIN_EXE_soos-admin"))
        .args(["settings", "apply"])
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert_eq!(ran.status.code(), Some(1));
    let line = String::from_utf8(ran.stdout).unwrap();
    let answer = Answer::parse(&line).unwrap();
    assert_eq!(answer, Answer::Failed("this needs root".to_owned()));
}

/// DUI154: the account is the one behind the password, never root, never a word of the list.
#[test]
fn test_dui154_the_account_that_asked() {
    let me = nix::unistd::getuid().as_raw().to_string();
    let with = |pkexec: Option<&str>, sudo: Option<&str>| {
        let (pkexec, sudo) = (pkexec.map(str::to_owned), sudo.map(str::to_owned));
        caller(move |name| match name {
            "PKEXEC_UID" => pkexec.clone(),
            "SUDO_UID" => sudo.clone(),
            _ => None,
        })
    };
    if me != "0" {
        assert_eq!(with(Some(&me), None).unwrap().uid.to_string(), me);
        assert_eq!(with(None, Some(&me)).unwrap().uid.to_string(), me);
        assert!(with(Some("x"), Some(&me)).is_none());
    }
    for bad in ["0", "", "+1000", " 1000", "00000001000", "4294967296"] {
        assert!(with(Some(bad), None).is_none(), "{bad}");
    }
    assert!(with(None, None).is_none());
}
