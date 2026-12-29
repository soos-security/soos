//! Adapter of the soos physical security key (GitHub #817; ADR 2026-12-12 "Physical Security
//! Key Unlock (FIDO2) and Lock on Removal"; `Docs/HWKEY_ADAPTER_CRATE.md`).
//!
//! - [`authenticator`]: the [`Authenticator`] seam (one bounded CTAP2
//!   `authenticatorGetAssertion`) and its errors; the PIN never enters this crate — only the
//!   opaque `pinUvAuthParam` computed by the PIN holder does.
//! - `mock` (feature `mock`, tests only): [`MockAuthenticator`], a deterministic software key
//!   with a PIN retry counter, a touch script and a signature counter.
//! - [`ctaphid`]: CTAPHID message framing over 64-byte HID reports (pure, bounded).
//! - [`transport`]: the CTAPHID transport over `/dev/hidrawN` (`poll(2)` deadlines, INIT,
//!   keepalive, cancel at the deadline).
//! - [`ctap2`]: CTAP2 command encoding and bounded response decoding (`ciborium`).
//! - [`pin_protocol`]: the platform side of the PIN/UV auth protocols 1 and 2.
//! - [`hid_authenticator`]: [`HidAuthenticator`], the real key behind [`Authenticator`] and
//!   [`CredentialMaker`].
//! - [`enroll`]: `soos-admin key enroll` (PIN, touch, `credProtect` 2, nothing stored on
//!   failure).
//! - [`relay`]: the daemon side of the PIN blind relay of an unlock ([`PinRelay`],
//!   [`RelayOpener`]): it forwards ciphertexts between `pam_soos.so` and the key and never sees
//!   the PIN.
//! - [`hidraw`]: FIDO device discovery through sysfs (`/sys/class/hidraw`), bounded, with a
//!   stable device identity; the tri-state presence poll of the lock on removal.
//! - [`removal_monitor`]: [`RemovalMonitor`], the daemon's lock-on-removal steps.
//! - [`stick`]: plain-stick I/O ([`StickLocator`], [`StickMount`], [`unlock_with_stick`],
//!   [`enroll_stick`]): the filesystem found by UUID without mounting anything, the pad file
//!   read and written with `O_NOFOLLOW` and a device identity check, the two-phase rotation.
//! - [`store_file`]: the root-only `0600` credential store file, atomic writes under a lock.
//! - [`random`]: key ids, nonces and pads from the system CSPRNG.
//!
//! Pure Rust, no libfido2, no ioctl and no `unsafe` (the ADR rejects FFI).

#![forbid(unsafe_code)]

pub mod authenticator;
pub mod ctap2;
pub mod ctaphid;
pub mod enroll;
pub mod hid_authenticator;
pub mod hidraw;
#[cfg(feature = "mock")]
pub mod mock;
pub mod pin_protocol;
pub mod random;
pub mod relay;
pub mod removal_monitor;
pub mod stick;
pub mod store_file;
pub mod transport;

pub use authenticator::{
    AssertionRequest, Authenticator, AuthenticatorError, PinUvAuthParam, RawAssertion,
};
pub use ctap2::{AuthenticatorInfo, MadeCredential, MakeCredentialRequest};
pub use enroll::{enroll, CredentialMaker, EnrollError, EnrollRequest, KeyUse};
pub use hid_authenticator::HidAuthenticator;
pub use hidraw::{DeviceIdentity, FidoDevice};
#[cfg(feature = "mock")]
pub use mock::{MockAuthenticator, Touch, MOCK_PIN_RETRIES};
pub use pin_protocol::Pin;
pub use relay::{
    first_holding, holds_credential, supports_relay, HidrawRelayOpener, PinRelay, RelayOpener,
    MAX_UNLOCK_DEVICES,
};
pub use removal_monitor::{
    ArmChange, DeviceOpener, HidrawOpener, RemovalMonitor, RemovalStatus, StepReport,
    REMOVAL_POLL_INTERVAL_MS,
};
pub use stick::{
    enroll_stick, unlock_with_stick, StickEnrollError, StickEnrollRequest, StickIoError,
    StickLocator, StickMount, StickOutcome, StickRefusal,
};
pub use store_file::{CredentialStoreFile, StickLock, StoreFileError, HWKEY_DIR, STORE_FILE};
