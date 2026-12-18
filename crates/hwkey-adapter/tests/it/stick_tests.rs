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
        unlock_with_stick(&self.store, &self.locator(), &alice(), secret(next))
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
        unlock_with_stick(&f.store, &f.locator(), &bob, secret(2)),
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
    let lock_a = f.store.stick_lock().unwrap();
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
    let _held = f.store.stick_lock().unwrap();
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
