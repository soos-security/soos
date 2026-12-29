//! HWS3–HWS6: plain-stick I/O (GitHub #817 PR 4; ADR 2026-12-18 "Physical Security Key
//! Plain-Stick I/O"). A fake `/dev/disk/by-uuid`, `/sys/class/block` and mountinfo under a
//! temporary directory point at a real directory of the test file system, so the device
//! identity check runs against real `st_dev` values.

use std::fs;
use std::os::unix::fs::{symlink, MetadataExt};
use std::path::{Path, PathBuf};

use soos_hwkey::{
    decode_stick_pad, encode_stick_pad, CredentialStore, KeyId, Label, PadError, PadSecret,
    StickPad, UserName, VolumeId, MAX_PAD_FILE_LEN,
};
use soos_hwkey_adapter::stick::{
    enroll_stick, unlock_with_stick, StickEnrollError, StickEnrollRequest, StickIoError,
    StickLocator, StickOutcome, StickRefusal, MAX_MOUNTINFO_BYTES, PAD_FILE_NAME, PAD_TEMP_NAME,
};
use soos_hwkey_adapter::store_file::{stick_lock_name, stick_lock_tag, STICK_LOCK_PREFIX};
use soos_hwkey_adapter::{CredentialStoreFile, StoreFileError};

const UUID: &str = "ABCD-1234";

fn secret(byte: u8) -> PadSecret {
    PadSecret::from_bytes([byte; 32]).unwrap()
}

fn alice() -> UserName {
    UserName::parse("alice").unwrap()
}

fn kid(byte: u8) -> KeyId {
    KeyId::from_bytes([byte; 16]).unwrap()
}

/// Another filesystem UUID than [`UUID`] (the rotation lock of another stick).
fn other_volume(text: &str) -> VolumeId {
    VolumeId::parse(text).unwrap()
}

/// A fake system view: `by-uuid/<UUID>` → `../../fake1`, `block/fake1/dev` and a mountinfo
/// line mounting `mount` (a real directory) with the real device numbers of `mount`.
struct Fixture {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    mount: PathBuf,
    store: CredentialStoreFile,
}

fn dev_of(path: &Path) -> (u64, u64) {
    let dev = fs::metadata(path).unwrap().dev();
    (nix::sys::stat::major(dev), nix::sys::stat::minor(dev))
}

fn escape(path: &Path) -> String {
    path.to_str()
        .unwrap()
        .replace('\\', "\\134")
        .replace(' ', "\\040")
}

impl Fixture {
    fn new() -> Self {
        Self::with_mount_name("stick")
    }

    fn with_mount_name(name: &str) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().to_path_buf();
        let mount = root.join("media").join(name);
        fs::create_dir_all(&mount).unwrap();
        fs::create_dir_all(root.join("by-uuid")).unwrap();
        symlink("../../fake1", root.join("by-uuid").join(UUID)).unwrap();
        let (major, minor) = dev_of(&mount);
        fs::create_dir_all(root.join("block/fake1")).unwrap();
        fs::write(root.join("block/fake1/dev"), format!("{major}:{minor}\n")).unwrap();
        let fixture = Self {
            store: CredentialStoreFile::new(root.join("hwkey")),
            _tmp: tmp,
            root,
            mount,
        };
        fixture.mountinfo(&format!(
            "22 1 0:21 / /proc rw,nosuid shared:5 - proc proc rw\n\
             36 25 {major}:{minor} / {} rw,nosuid,relatime shared:1 - vfat /dev/fake1 rw\n\
             40 36 0:40 / /run/user/1000 rw - tmpfs tmpfs rw\n",
            escape(&fixture.mount)
        ));
        fixture
    }

    fn mountinfo(&self, text: &str) {
        fs::write(self.root.join("mountinfo"), text).unwrap();
    }

    fn locator(&self) -> StickLocator {
        StickLocator::new(
            self.root.join("by-uuid"),
            self.root.join("block"),
            self.root.join("mountinfo"),
        )
    }

    fn pad_path(&self) -> PathBuf {
        self.mount.join(PAD_FILE_NAME)
    }

    fn on_stick(&self) -> StickPad {
        decode_stick_pad(&fs::read(self.pad_path()).unwrap()).unwrap()
    }

    fn enroll(&self) -> KeyId {
        enroll_stick(
            &self.store,
            &self.locator(),
            &StickEnrollRequest {
                user: &alice(),
                label: &Label::parse("usb").unwrap(),
                volume: &VolumeId::parse(UUID).unwrap(),
            },
            kid(7),
            secret(1),
        )
        .unwrap()
    }

    fn unlock(&self, next: u8) -> StickOutcome {
        unlock_with_stick(&self.store, &self.locator(), &alice(), secret(next), |_| {
            Some(())
        })
    }

    fn stored(&self) -> CredentialStore {
        self.store.load().unwrap()
    }
}

fn volume() -> VolumeId {
    VolumeId::parse(UUID).unwrap()
}

#[test]
fn test_hws3_locator_finds_the_mounted_volume() {
    let f = Fixture::new();
    let mount = f.locator().locate(&volume()).unwrap();
    assert_eq!(mount.dir(), f.mount.as_path());
    // An escaped mount point (a label with a space) is decoded.
    let f = Fixture::with_mount_name("MY STICK");
    let mount = f.locator().locate(&volume()).unwrap();
    assert_eq!(mount.dir(), f.mount.as_path());
}

#[test]
fn test_hws3_unplugged_or_unmounted_volume_is_not_present() {
    let f = Fixture::new();
    let other = VolumeId::parse("FFFF-0000").unwrap();
    assert_eq!(
        f.locator().locate(&other).unwrap_err(),
        StickIoError::NotPresent
    );
    // Plugged but not mounted.
    f.mountinfo("22 1 0:21 / /proc rw shared:5 - proc proc rw\n");
    assert_eq!(
        f.locator().locate(&volume()).unwrap_err(),
        StickIoError::NotPresent
    );
    // Only a sub-directory bind mount: the pad path would not be the stick's root.
    let (major, minor) = dev_of(&f.mount);
    f.mountinfo(&format!(
        "36 25 {major}:{minor} /sub {} rw - vfat /dev/fake1 rw\n",
        escape(&f.mount)
    ));
    assert_eq!(
        f.locator().locate(&volume()).unwrap_err(),
        StickIoError::NotPresent
    );
}

#[test]
fn test_hws3_locator_inputs_are_bounded_and_strict() {
    let f = Fixture::new();
    f.mountinfo(&"x".repeat(MAX_MOUNTINFO_BYTES + 1));
    assert_eq!(
        f.locator().locate(&volume()).unwrap_err(),
        StickIoError::TooLarge
    );
    // A by-uuid entry that is not a symbolic link, or that points at an odd name, is refused.
    let f = Fixture::new();
    let link = f.root.join("by-uuid").join(UUID);
    fs::remove_file(&link).unwrap();
    fs::write(&link, "fake1").unwrap();
    assert!(f.locator().locate(&volume()).is_err());
    fs::remove_file(&link).unwrap();
    symlink("../../fake 1", &link).unwrap();
    assert!(f.locator().locate(&volume()).is_err());
    // A malformed sysfs `dev` file is refused.
    let f = Fixture::new();
    fs::write(f.root.join("block/fake1/dev"), "eight:seventeen\n").unwrap();
    assert_eq!(
        f.locator().locate(&volume()).unwrap_err(),
        StickIoError::Malformed
    );
}

#[test]
fn test_hws4_pad_file_is_read_without_following_links() {
    let f = Fixture::new();
    let mount = f.locator().locate(&volume()).unwrap();
    assert_eq!(mount.read_pad().unwrap_err(), StickIoError::NoPad);
    let pad = StickPad::new(kid(7), 3, secret(9));
    let outside = f.root.join("outside");
    fs::write(&outside, encode_stick_pad(&pad)).unwrap();
    symlink(&outside, f.pad_path()).unwrap();
    assert_eq!(mount.read_pad().unwrap_err(), StickIoError::Symlink);
    fs::remove_file(f.pad_path()).unwrap();
    fs::create_dir(f.pad_path()).unwrap();
    assert_eq!(mount.read_pad().unwrap_err(), StickIoError::WrongType);
    fs::remove_dir(f.pad_path()).unwrap();
    fs::write(f.pad_path(), vec![b'a'; MAX_PAD_FILE_LEN + 1]).unwrap();
    assert_eq!(mount.read_pad().unwrap_err(), StickIoError::TooLarge);
    fs::write(f.pad_path(), "soos-hwkey-pad v1\nnot a pad\n").unwrap();
    assert_eq!(mount.read_pad().unwrap_err(), StickIoError::Malformed);
    fs::write(f.pad_path(), encode_stick_pad(&pad)).unwrap();
    assert_eq!(mount.read_pad().unwrap(), pad);
}

#[test]
fn test_hws4_pad_from_another_device_is_refused() {
    let f = Fixture::new();
    // sysfs and mountinfo claim another device than the one the directory lives on.
    let (major, minor) = dev_of(&f.mount);
    let fake_minor = minor + 1;
    fs::write(
        f.root.join("block/fake1/dev"),
        format!("{major}:{fake_minor}\n"),
    )
    .unwrap();
    f.mountinfo(&format!(
        "36 25 {major}:{fake_minor} / {} rw - vfat /dev/fake1 rw\n",
        escape(&f.mount)
    ));
    let mount = f.locator().locate(&volume()).unwrap();
    fs::write(
        f.pad_path(),
        encode_stick_pad(&StickPad::new(kid(7), 0, secret(1))),
    )
    .unwrap();
    assert_eq!(mount.read_pad().unwrap_err(), StickIoError::WrongDevice);
    assert_eq!(
        mount
            .write_pad(&StickPad::new(kid(7), 1, secret(2)))
            .unwrap_err(),
        StickIoError::WrongDevice
    );
}

#[test]
fn test_hws4_pad_write_is_atomic_and_never_follows_a_planted_link() {
    let f = Fixture::new();
    let mount = f.locator().locate(&volume()).unwrap();
    let outside = f.root.join("victim");
    fs::write(&outside, "keep me").unwrap();
    symlink(&outside, f.mount.join(PAD_TEMP_NAME)).unwrap();
    let pad = StickPad::new(kid(7), 5, secret(4));
    mount.write_pad(&pad).unwrap();
    assert_eq!(fs::read_to_string(&outside).unwrap(), "keep me");
    assert_eq!(f.on_stick(), pad);
    assert!(!f.mount.join(PAD_TEMP_NAME).exists());
    let mode = fs::metadata(f.pad_path()).unwrap().mode() & 0o777;
    assert_eq!(mode, 0o600);
}

#[test]
fn test_hws5_every_use_rotates_and_commits() {
    let f = Fixture::new();
    assert_eq!(f.enroll(), kid(7));
    assert_eq!(f.on_stick().generation(), 0);
    for (round, next) in [(1, 2u8), (2, 3), (3, 4)] {
        let StickOutcome::Unlocked(committed) = f.unlock(next) else {
            panic!("the genuine stick unlocks");
        };
        assert_eq!(committed.key_id(), kid(7));
        assert_eq!(committed.user(), &alice());
        assert_eq!(f.on_stick().generation(), round);
        // Confirmed: nothing pending in the store file.
        assert_eq!(
            f.stored().confirm_stick_written(&kid(7)),
            Err(PadError::NoPendingRotation)
        );
    }
}

#[test]
fn test_hws5_clone_is_detected_after_rotation_and_persisted() {
    let f = Fixture::new();
    f.enroll();
    assert!(matches!(f.unlock(2), StickOutcome::Unlocked(_)));
    // `dd` of the stick while it holds generation 1.
    let copy = fs::read(f.pad_path()).unwrap();
    assert!(matches!(f.unlock(3), StickOutcome::Unlocked(_)));
    // The copy comes back.
    fs::write(f.pad_path(), &copy).unwrap();
    assert_eq!(
        f.unlock(4),
        StickOutcome::Refused(StickRefusal::Pad(PadError::CloneDetected))
    );
    assert!(
        f.stored().listing()[0].compromised,
        "persisted in the store"
    );
    // Compromised: no longer offered at all.
    assert_eq!(f.unlock(5), StickOutcome::NotPlugged);
}

#[test]
fn test_hws5_no_bound_stick_or_no_volume_is_not_plugged() {
    let f = Fixture::new();
    assert_eq!(f.unlock(2), StickOutcome::NotPlugged, "nothing enrolled");
    f.enroll();
    let bob = UserName::parse("bob").unwrap();
    assert_eq!(
        unlock_with_stick(&f.store, &f.locator(), &bob, secret(2), |_| Some(())),
        StickOutcome::NotPlugged
    );
    f.mountinfo("22 1 0:21 / /proc rw shared:5 - proc proc rw\n");
    assert_eq!(f.unlock(2), StickOutcome::NotPlugged, "not mounted");
    f.store.update(|s| s.revoke(&kid(7))).unwrap();
    assert_eq!(f.unlock(2), StickOutcome::NotPlugged, "revoked");
}

#[test]
fn test_hws5_a_failed_write_refuses_and_is_recovered() {
    let f = Fixture::new();
    f.enroll();
    // The temporary file cannot be created: the write fails after the PC recorded the
    // pending pad.
    fs::create_dir(f.mount.join(PAD_TEMP_NAME)).unwrap();
    assert!(matches!(
        f.unlock(2),
        StickOutcome::Refused(StickRefusal::Io(_))
    ));
    assert_eq!(f.on_stick().generation(), 0, "the stick is unchanged");
    fs::remove_dir(f.mount.join(PAD_TEMP_NAME)).unwrap();
    // The old pad still works; the abandoned pending pad is retired.
    assert!(matches!(f.unlock(3), StickOutcome::Unlocked(_)));
    assert_eq!(f.on_stick().generation(), 1);
}

#[test]
fn test_hws5_a_foreign_or_broken_pad_refuses_without_compromising() {
    let f = Fixture::new();
    f.enroll();
    fs::write(
        f.pad_path(),
        encode_stick_pad(&StickPad::new(kid(7), 0, secret(0x66))),
    )
    .unwrap();
    assert_eq!(
        f.unlock(2),
        StickOutcome::Refused(StickRefusal::Pad(PadError::Mismatch))
    );
    fs::write(
        f.pad_path(),
        encode_stick_pad(&StickPad::new(kid(8), 0, secret(1))),
    )
    .unwrap();
    assert_eq!(
        f.unlock(2),
        StickOutcome::Refused(StickRefusal::Pad(PadError::Mismatch))
    );
    fs::write(f.pad_path(), "garbage").unwrap();
    assert_eq!(
        f.unlock(2),
        StickOutcome::Refused(StickRefusal::Io(StickIoError::Malformed))
    );
    fs::remove_file(f.pad_path()).unwrap();
    assert_eq!(
        f.unlock(2),
        StickOutcome::Refused(StickRefusal::Io(StickIoError::NoPad))
    );
    assert!(!f.stored().listing()[0].compromised);
}

#[test]
fn test_hws6_enrolment_writes_the_pad_then_the_record() {
    let f = Fixture::new();
    f.enroll();
    let stored = f.stored();
    let record = stored.get(&kid(7)).unwrap();
    assert_eq!(record.volume(), Some(&volume()));
    assert_eq!(f.on_stick(), StickPad::new(kid(7), 0, secret(1)));
    // A second stick on the same volume, or the same label, is refused and leaves the first
    // pad in place.
    for label in ["usb", "usb2"] {
        let again = enroll_stick(
            &f.store,
            &f.locator(),
            &StickEnrollRequest {
                user: &alice(),
                label: &Label::parse(label).unwrap(),
                volume: &volume(),
            },
            kid(8),
            secret(2),
        );
        assert!(matches!(again, Err(StickEnrollError::Store(_))), "{label}");
        assert_eq!(f.on_stick(), StickPad::new(kid(7), 0, secret(1)));
    }
    assert_eq!(f.stored().len(), 1);
}

#[test]
fn test_hws6_nothing_is_stored_on_any_failure() {
    let f = Fixture::new();
    f.mountinfo("22 1 0:21 / /proc rw shared:5 - proc proc rw\n");
    let refused = enroll_stick(
        &f.store,
        &f.locator(),
        &StickEnrollRequest {
            user: &alice(),
            label: &Label::parse("usb").unwrap(),
            volume: &volume(),
        },
        kid(7),
        secret(1),
    );
    assert_eq!(refused, Err(StickEnrollError::Io(StickIoError::NotPresent)));
    assert!(f.stored().is_empty());
    // The store refuses (here: a symlinked store directory): the pad written first is removed.
    let f = Fixture::new();
    let elsewhere = f.root.join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    symlink(&elsewhere, f.root.join("hwkey")).unwrap();
    let refused = enroll_stick(
        &f.store,
        &f.locator(),
        &StickEnrollRequest {
            user: &alice(),
            label: &Label::parse("usb").unwrap(),
            volume: &volume(),
        },
        kid(7),
        secret(1),
    );
    assert_eq!(
        refused,
        Err(StickEnrollError::Store(StoreFileError::Symlink))
    );
    assert!(!f.pad_path().exists(), "the pad file is removed");
}

/// Review MAJOR-1 of #817 PR 4: attempt A has persisted its pending pad and is still writing
/// (phase 2, its request timed out); a retry B must not start a second rotation. B is refused
/// while A holds the rotation lock, A then finishes, and the genuine stick keeps working (no
/// false clone detection).
#[test]
fn test_hws5_a_second_rotation_never_interleaves_with_a_stuck_one() {
    let f = Fixture::new();
    f.enroll();
    // Attempt A: lock, phase 1 (pending pad persisted), phase 2 not finished yet.
    let lock_a = f.store.stick_lock(&volume()).unwrap();
    let presented = f.on_stick();
    let (proof_a, pad_a) = f
        .store
        .update(|s| Ok(s.verify_stick(&alice(), &presented, secret(2))))
        .unwrap()
        .unwrap();
    let before = f.store.load().unwrap().encode();
    // Attempt B (the retry) is refused without touching the store or the stick.
    assert_eq!(
        f.unlock(3),
        StickOutcome::Refused(StickRefusal::Store(StoreFileError::Busy))
    );
    assert_eq!(f.store.load().unwrap().encode(), before);
    assert_eq!(f.on_stick(), presented);
    // A's late write lands and A commits its own rotation.
    let mount = f.locator().locate(&volume()).unwrap();
    mount.write_pad(&pad_a).unwrap();
    f.store
        .update(|s| Ok(s.commit_stick(&proof_a)))
        .unwrap()
        .unwrap();
    drop(lock_a);
    // The genuine stick (now holding A's pad) keeps working.
    assert!(matches!(f.unlock(4), StickOutcome::Unlocked(_)));
    assert!(!f.stored().listing()[0].compromised);
}

/// Review MAJOR-1: enrolment takes the same rotation lock.
#[test]
fn test_hws6_enrolment_waits_for_a_running_rotation() {
    let f = Fixture::new();
    let _held = f.store.stick_lock(&volume()).unwrap();
    let refused = enroll_stick(
        &f.store,
        &f.locator(),
        &StickEnrollRequest {
            user: &alice(),
            label: &Label::parse("usb").unwrap(),
            volume: &volume(),
        },
        kid(7),
        secret(1),
    );
    assert_eq!(refused, Err(StickEnrollError::Store(StoreFileError::Busy)));
    assert!(!f.pad_path().exists());
}

/// Review SUGGESTION-2: a FIFO planted as the pad is refused from `fstatat`, never opened (an
/// open would block).
#[test]
fn test_hws4_a_fifo_pad_is_never_opened() {
    let f = Fixture::new();
    nix::unistd::mkfifo(
        &f.pad_path(),
        nix::sys::stat::Mode::from_bits_truncate(0o600),
    )
    .unwrap();
    let mount = f.locator().locate(&volume()).unwrap();
    assert_eq!(mount.read_pad().unwrap_err(), StickIoError::WrongType);
}

// ---------------------------------------------------------------------------------------
// HWP1–HWP3: review follow-ups of #817 PR 4, fixed in PR 5 (one guard and one rotation lock per
// stick, located first; the mount point must be the root of its mount; prune of lock files).
// ---------------------------------------------------------------------------------------

/// HWP1: the rotation lock is per stick: a rotation of another stick (held here) never
/// refuses this one.
#[test]
fn test_hwp1_another_sticks_rotation_lock_does_not_refuse_this_one() {
    let f = Fixture::new();
    f.enroll();
    let _other = f.store.stick_lock(&other_volume("OTHER-9")).unwrap();
    assert!(matches!(f.unlock(2), StickOutcome::Unlocked(_)));
    assert_eq!(f.on_stick().generation(), 1);
}

/// HWP1: the stick is located before it is claimed: nothing mounted never asks for the claim
/// (so a busy stick never refuses an account without a mounted stick), and a refused claim
/// is `Busy` without reading or writing anything.
#[test]
fn test_hwp1_claim_after_locate_and_refused_claim_is_busy() {
    let f = Fixture::new();
    f.enroll();
    let before = f.store.load().unwrap().encode();
    let mut claimed = Vec::new();
    let outcome = unlock_with_stick(&f.store, &f.locator(), &alice(), secret(2), |key| {
        claimed.push(*key);
        None::<()>
    });
    assert_eq!(outcome, StickOutcome::Refused(StickRefusal::Busy));
    assert_eq!(claimed, [kid(7)], "the located stick is claimed");
    assert_eq!(f.store.load().unwrap().encode(), before, "store untouched");
    assert_eq!(f.on_stick().generation(), 0, "stick untouched");
    f.mountinfo("22 1 0:21 / /proc rw shared:5 - proc proc rw\n");
    let mut asked = false;
    let outcome = unlock_with_stick(&f.store, &f.locator(), &alice(), secret(2), |_| {
        asked = true;
        None::<()>
    });
    assert_eq!(outcome, StickOutcome::NotPlugged);
    assert!(!asked, "no claim without a mounted stick");
}

/// HWP1: the stick lock timeout is configurable (tests hold a rotation as if its stick hung);
/// the default is `LOCK_TIMEOUT`.
#[test]
fn test_hwp1_stick_lock_timeout_is_bounded_and_configurable() {
    let f = Fixture::new();
    let held = f.store.stick_lock(&volume()).unwrap();
    let quick = f
        .store
        .clone()
        .with_stick_lock_timeout(std::time::Duration::from_millis(50));
    let started = std::time::Instant::now();
    assert_eq!(
        quick.stick_lock(&volume()).unwrap_err(),
        StoreFileError::Busy
    );
    assert!(started.elapsed() < soos_hwkey_adapter::store_file::LOCK_TIMEOUT);
    drop(held);
    assert!(quick.stick_lock(&volume()).is_ok());
}

/// The mount id of the mount holding `path` (`/proc/self/fdinfo` of an open descriptor).
fn mount_id_of(path: &Path) -> u64 {
    use std::os::fd::AsRawFd;
    let dir = fs::File::open(path).unwrap();
    let info = fs::read_to_string(format!("/proc/self/fdinfo/{}", dir.as_raw_fd())).unwrap();
    info.lines()
        .find_map(|l| l.strip_prefix("mnt_id:"))
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

/// HWP2: with the mount root check (the production locator), a mount point that is only a
/// directory inside a filesystem is refused, for reads, unlocks and enrolments.
#[test]
fn test_hwp2_a_directory_that_is_not_a_mount_root_is_refused() {
    let f = Fixture::new();
    f.enroll();
    let strict = f.locator().with_mount_root_check();
    let mount = strict.locate(&volume()).unwrap();
    assert_eq!(mount.read_pad().unwrap_err(), StickIoError::NotMountRoot);
    assert_eq!(
        unlock_with_stick(&f.store, &strict, &alice(), secret(2), |_| Some(())),
        StickOutcome::Refused(StickRefusal::Io(StickIoError::NotMountRoot))
    );
    assert_eq!(f.on_stick().generation(), 0, "nothing written");
    let g = Fixture::new();
    let refused = enroll_stick(
        &g.store,
        &g.locator().with_mount_root_check(),
        &StickEnrollRequest {
            user: &alice(),
            label: &Label::parse("usb").unwrap(),
            volume: &volume(),
        },
        kid(7),
        secret(1),
    );
    assert_eq!(
        refused,
        Err(StickEnrollError::Io(StickIoError::NotMountRoot))
    );
    assert!(!g.pad_path().exists());
}

/// HWP2: a real mount root whose mount id is the table's passes the check (here the root of
/// the test's mount namespace, which holds no pad); the same root under another mount id is
/// refused (a mount swapped in after the lookup).
#[test]
fn test_hwp2_the_root_of_the_named_mount_passes_and_another_mount_id_does_not() {
    let f = Fixture::new();
    let root = Path::new("/");
    let (major, minor) = dev_of(root);
    fs::write(f.root.join("block/fake1/dev"), format!("{major}:{minor}\n")).unwrap();
    let id = mount_id_of(root);
    f.mountinfo(&format!(
        "{id} 1 {major}:{minor} / / rw - ext4 /dev/fake1 rw\n"
    ));
    let strict = f.locator().with_mount_root_check();
    let mount = strict.locate(&volume()).unwrap();
    assert_eq!(mount.dir(), root);
    assert_eq!(mount.read_pad().unwrap_err(), StickIoError::NoPad);
    f.mountinfo(&format!(
        "{} 1 {major}:{minor} / / rw - ext4 /dev/fake1 rw\n",
        id + 100_000
    ));
    let mount = strict.locate(&volume()).unwrap();
    assert_eq!(mount.read_pad().unwrap_err(), StickIoError::NotMountRoot);
    // The test locator (no check) keeps reading ordinary directories.
    assert_eq!(
        f.locator()
            .locate(&volume())
            .unwrap()
            .read_pad()
            .unwrap_err(),
        StickIoError::NoPad
    );
}

/// HWP3: `prune_stick_locks` removes the lock files of sticks no longer in the store and the
/// single lock file of PR 4, keeps the lock of an enrolled stick and any held lock.
#[test]
fn test_hwp3_prune_removes_only_stale_unheld_lock_files() {
    let f = Fixture::new();
    f.enroll();
    let dir = f.root.join("hwkey");
    drop(f.store.stick_lock(&volume()).unwrap());
    drop(f.store.stick_lock(&other_volume("OTHER-8")).unwrap());
    let held = f.store.stick_lock(&other_volume("OTHER-9")).unwrap();
    let legacy = dir.join(".stick-lock");
    // A per-key-id lock file of the first part of PR 5.
    let by_key_id = dir.join(format!(".stick-lock-{}", kid(7).to_hex()));
    {
        use std::os::unix::fs::OpenOptionsExt;
        for planted in [&legacy, &by_key_id] {
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(planted)
                .unwrap();
        }
    }
    let lock_of = |v: VolumeId| dir.join(stick_lock_name(&v));
    assert_eq!(f.store.prune_stick_locks().unwrap(), 3);
    assert!(
        lock_of(volume()).exists(),
        "enrolled stick keeps its lock file"
    );
    assert!(
        !lock_of(other_volume("OTHER-8")).exists(),
        "stale lock file removed"
    );
    assert!(
        lock_of(other_volume("OTHER-9")).exists(),
        "a held lock file is kept"
    );
    assert!(!legacy.exists(), "the PR 4 lock file is removed");
    assert!(!by_key_id.exists(), "a per-key-id lock file is removed");
    assert!(f.store.store_path().exists());
    drop(held);
    assert_eq!(f.store.prune_stick_locks().unwrap(), 1);
    assert!(!lock_of(other_volume("OTHER-9")).exists());
    // A missing directory prunes nothing.
    let empty = CredentialStoreFile::new(f.root.join("nowhere"));
    assert_eq!(empty.prune_stick_locks().unwrap(), 0);
}

// ---------------------------------------------------------------------------------------
// HWU1–HWU2: review MINORs of #817 PR 5 part 1 (the rotation lock keyed on the stick volume;
// the lock file re-checked after `flock`).
// ---------------------------------------------------------------------------------------

/// HWU1: the rotation lock is keyed on the stick's volume, so the enrolment of a new key id on
/// a volume serialises with a running rotation of that volume (an older record's unlock), and
/// an unlock waits for an enrolment of its volume; the file name carries a fixed-form digest,
/// never the UUID.
#[test]
fn test_hwu1_rotation_lock_is_keyed_on_the_volume() {
    let f = Fixture::new();
    let held = f.store.stick_lock(&volume()).unwrap();
    let refused = enroll_stick(
        &f.store,
        &f.locator(),
        &StickEnrollRequest {
            user: &alice(),
            label: &Label::parse("usb").unwrap(),
            volume: &volume(),
        },
        kid(8),
        secret(1),
    );
    assert_eq!(refused, Err(StickEnrollError::Store(StoreFileError::Busy)));
    assert!(!f.pad_path().exists(), "nothing written to the stick");
    drop(held);
    f.enroll();
    let held = f.store.stick_lock(&volume()).unwrap();
    assert_eq!(
        f.unlock(2),
        StickOutcome::Refused(StickRefusal::Store(StoreFileError::Busy))
    );
    assert_eq!(f.on_stick().generation(), 0, "stick untouched");
    drop(held);
    assert!(matches!(f.unlock(3), StickOutcome::Unlocked(_)));

    let name = stick_lock_name(&volume());
    let tag = name.strip_prefix(STICK_LOCK_PREFIX).unwrap();
    assert_eq!(tag, stick_lock_tag(&volume()));
    assert_eq!(tag.len(), 64);
    assert!(tag
        .bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
    assert!(!name.contains(UUID));
    assert_ne!(tag, stick_lock_tag(&other_volume("ABCD-1235")));
    assert!(f.root.join("hwkey").join(&name).is_file());
}

/// HWU2: a waiter that opened a lock file before the prune unlinked it never ends up holding
/// the unlinked inode: after its `flock` it re-checks the path, opens it again and locks the
/// file that the path names, so a third rotation is refused instead of locking a fresh file.
#[test]
fn test_hwu2_a_lock_file_unlinked_while_waiting_is_opened_again() {
    let f = Fixture::new();
    let dir = f.root.join("hwkey");
    let path = dir.join(stick_lock_name(&volume()));
    let first = f.store.stick_lock(&volume()).unwrap();
    let store = f.store.clone();
    let waiter = std::thread::spawn(move || store.stick_lock(&volume()));
    // Let the waiter open the file and start polling for the lock.
    std::thread::sleep(std::time::Duration::from_millis(300));
    // The prune: it removes a lock file only while holding it (here `first`).
    fs::remove_file(&path).unwrap();
    drop(first);
    let second = waiter.join().unwrap().expect("the waiter gets the lock");
    assert!(path.is_file(), "the waiter locks the file the path names");
    let quick = f
        .store
        .clone()
        .with_stick_lock_timeout(std::time::Duration::from_millis(50));
    assert_eq!(
        quick.stick_lock(&volume()).unwrap_err(),
        StoreFileError::Busy,
        "one holder per lock file name"
    );
    drop(second);
    assert!(quick.stick_lock(&volume()).is_ok());
}

// ---------------------------------------------------------------------------------------
// HWP9 (GitHub #930): the stick listed more than once in the mount table, as the self-bind of
// `ReadWritePaths=` in the shipped drop-in makes it.
// ---------------------------------------------------------------------------------------

/// The fake stick is the device of `/`, a real mount root without a pad: reading it past the
/// mount root check ends in `NoPad`. Returns `major:minor` and the mount id of `/`.
fn stick_on_the_root(f: &Fixture) -> (String, u64) {
    let (major, minor) = dev_of(Path::new("/"));
    let device = format!("{major}:{minor}");
    fs::write(f.root.join("block/fake1/dev"), format!("{device}\n")).unwrap();
    (device, mount_id_of(Path::new("/")))
}

/// One mount table line.
fn table_line(id: u64, device: &str, root: &str, point: &Path) -> String {
    format!(
        "{id} 1 {device} {root} {} rw - ext4 /dev/fake1 rw\n",
        escape(point)
    )
}

fn strict_read(f: &Fixture) -> StickIoError {
    f.locator()
        .with_mount_root_check()
        .locate(&volume())
        .unwrap()
        .read_pad()
        .unwrap_err()
}

/// HWP9: two lines for the same device, root and mount point, the hidden mount first: the check
/// is made against the mount that is really opened.
#[test]
fn test_hwp9_a_stick_listed_twice_at_one_path_passes_the_root_check() {
    let f = Fixture::new();
    f.enroll();
    let root = Path::new("/");
    let (device, id) = stick_on_the_root(&f);
    f.mountinfo(&format!(
        "{}{}",
        table_line(id + 100_000, &device, "/", root),
        table_line(id, &device, "/", root)
    ));
    assert_eq!(strict_read(&f), StickIoError::NoPad);
    assert_eq!(
        unlock_with_stick(
            &f.store,
            &f.locator().with_mount_root_check(),
            &alice(),
            secret(2),
            |_| Some(())
        ),
        StickOutcome::Refused(StickRefusal::Io(StickIoError::NoPad))
    );
}

/// HWP9: a stick mounted at two places is used where it can be reached: a first mount point
/// that is missing, or hidden by something else, does not refuse the second.
#[test]
fn test_hwp9_an_unreachable_first_mount_point_is_passed_over() {
    let f = Fixture::new();
    let (device, id) = stick_on_the_root(&f);
    for hidden in [f.root.join("gone"), f.mount.clone()] {
        f.mountinfo(&format!(
            "{}{}",
            table_line(id + 100_000, &device, "/", &hidden),
            table_line(id, &device, "/", Path::new("/"))
        ));
        assert_eq!(strict_read(&f), StickIoError::NoPad, "{hidden:?}");
    }
}

/// HWP9: the opened mount must be listed with the stick's device and the root of its
/// filesystem: a bind mount of a directory of the stick, or a line of another device, that
/// carries the id of the opened mount is refused, whatever the other lines say.
#[test]
fn test_hwp9_the_id_of_the_opened_mount_counts_only_with_its_device_and_root() {
    let f = Fixture::new();
    let root = Path::new("/");
    let (device, id) = stick_on_the_root(&f);
    let other = table_line(id + 100_000, &device, "/", root);
    for same_id in [
        table_line(id, &device, "/sub", root),
        table_line(id, "0:4095", "/", root),
    ] {
        for table in [format!("{other}{same_id}"), format!("{same_id}{other}")] {
            f.mountinfo(&table);
            assert_eq!(strict_read(&f), StickIoError::NotMountRoot, "{table}");
        }
    }
}

/// HWP9: the table is read again once the mount point is open. A mount id is free for another
/// mount as soon as its mount is gone, so a line read before the open proves nothing alone.
#[test]
fn test_hwp9_a_table_that_changed_before_the_open_is_refused() {
    let f = Fixture::new();
    let root = Path::new("/");
    let (device, id) = stick_on_the_root(&f);
    let listed = table_line(id, &device, "/", root);
    for changed in [
        table_line(id, &device, "/sub", root),
        "22 1 0:21 / /proc rw shared:5 - proc proc rw\n".to_owned(),
    ] {
        f.mountinfo(&listed);
        let mount = f
            .locator()
            .with_mount_root_check()
            .locate(&volume())
            .unwrap();
        assert_eq!(mount.read_pad().unwrap_err(), StickIoError::NoPad);
        f.mountinfo(&changed);
        assert_eq!(mount.read_pad().unwrap_err(), StickIoError::NotMountRoot);
    }
}

/// HWP9: at most `MAX_STICK_MOUNTS` mounts of the stick are tried, and at most
/// `MAX_MOUNTINFO_LINES` lines are read.
#[test]
fn test_hwp9_the_mounts_and_lines_examined_are_bounded() {
    use soos_hwkey_adapter::stick::{MAX_MOUNTINFO_LINES, MAX_STICK_MOUNTS};
    let f = Fixture::new();
    let root = Path::new("/");
    let (device, id) = stick_on_the_root(&f);
    let hidden = table_line(id + 100_000, &device, "/", root);
    let genuine = table_line(id, &device, "/", root);
    f.mountinfo(&format!("{}{genuine}", hidden.repeat(MAX_STICK_MOUNTS - 1)));
    assert_eq!(strict_read(&f), StickIoError::NoPad);
    f.mountinfo(&format!("{}{genuine}", hidden.repeat(MAX_STICK_MOUNTS)));
    assert_eq!(strict_read(&f), StickIoError::NotMountRoot);

    let noise = "22 1 0:21 / /p rw - proc proc rw\n";
    f.mountinfo(&format!("{}{genuine}", noise.repeat(MAX_MOUNTINFO_LINES)));
    assert_eq!(
        f.locator().locate(&volume()).unwrap_err(),
        StickIoError::TooLarge
    );
    // A stick found before the bound is used, as before.
    f.mountinfo(&format!("{genuine}{}", noise.repeat(MAX_MOUNTINFO_LINES)));
    assert_eq!(strict_read(&f), StickIoError::NoPad);
}

fn run_mount(program: &str, args: &[&std::ffi::OsStr]) {
    let status = std::process::Command::new(program)
        .args(args)
        .status()
        .unwrap();
    assert!(status.success(), "{program} {args:?}");
}

/// HWP10 (GitHub #930): the real kernel, in a private unprivileged user and mount namespace: a
/// filesystem mounted under a directory that is then bound onto itself, as systemd does for
/// `ReadWritePaths=`, is listed twice, and its stick enrols, unlocks and rotates. Skipped with a
/// message where the system forbids unprivileged namespaces.
#[test]
#[allow(clippy::print_stderr, reason = "says that the test was skipped")]
fn test_hwp10_a_self_bound_mount_unlocks_in_a_real_namespace() {
    const INSIDE: &str = "SOOS_TEST_HWP10_INSIDE";
    const NAME: &str = "stick_tests::test_hwp10_a_self_bound_mount_unlocks_in_a_real_namespace";
    if std::env::var_os(INSIDE).is_none() {
        let probe = std::process::Command::new("unshare")
            .args(["-Urm", "mount", "-t", "tmpfs", "probe", "/mnt"])
            .output();
        if !probe.is_ok_and(|out| out.status.success()) {
            eprintln!("SKIPPED: no unprivileged user and mount namespace on this system");
            return;
        }
        // The parent owns the directory: the mounts end with the namespace of the child.
        let scratch = tempfile::tempdir().unwrap();
        let out = std::process::Command::new("unshare")
            .arg("-Urm")
            .arg(std::env::current_exe().unwrap())
            .args(["--exact", NAME, "--nocapture"])
            .env(INSIDE, "1")
            .env("TMPDIR", scratch.path())
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success() && text.contains("1 passed"),
            "{text}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        return;
    }
    let f = Fixture::new();
    let media = f.root.join("media");
    run_mount(
        "mount",
        &[
            "-t".as_ref(),
            "tmpfs".as_ref(),
            "stick".as_ref(),
            f.mount.as_ref(),
        ],
    );
    run_mount(
        "mount",
        &["--rbind".as_ref(), media.as_ref(), media.as_ref()],
    );
    let (major, minor) = dev_of(&f.mount);
    fs::write(f.root.join("block/fake1/dev"), format!("{major}:{minor}\n")).unwrap();
    let table = fs::read_to_string("/proc/self/mountinfo").unwrap();
    let ids: Vec<u64> = table
        .lines()
        .filter(|l| l.split(' ').nth(2) == Some(format!("{major}:{minor}").as_str()))
        .map(|l| l.split(' ').next().unwrap().parse().unwrap())
        .collect();
    assert_eq!(ids.len(), 2, "{table}");
    assert_ne!(ids[0], mount_id_of(&f.mount), "the hidden mount is first");
    let real = StickLocator::new(
        f.root.join("by-uuid"),
        f.root.join("block"),
        "/proc/self/mountinfo",
    )
    .with_mount_root_check();
    enroll_stick(
        &f.store,
        &real,
        &StickEnrollRequest {
            user: &alice(),
            label: &Label::parse("usb").unwrap(),
            volume: &volume(),
        },
        kid(7),
        secret(1),
    )
    .unwrap();
    let outcome = unlock_with_stick(&f.store, &real, &alice(), secret(2), |_| Some(()));
    assert!(matches!(outcome, StickOutcome::Unlocked(_)), "{outcome:?}");
    assert_eq!(f.on_stick().generation(), 1);
}
