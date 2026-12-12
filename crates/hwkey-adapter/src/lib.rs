//! Adapter of the soos physical security key (GitHub #817; ADR 2026-12-12 "Physical Security
//! Key Unlock (FIDO2) and Lock on Removal"; `Docs/HWKEY_ADAPTER_CRATE.md`).
//!
//! - [`authenticator`]: the [`Authenticator`] seam (one bounded CTAP2
//!   `authenticatorGetAssertion`) and its errors; the PIN never enters this crate — only the
//!   opaque `pinUvAuthParam` computed by the PIN holder does.
//! - `mock` (feature `mock`, tests only): [`MockAuthenticator`], a deterministic software key
//!   with a PIN retry counter, a touch script and a signature counter.
//! - [`ctaphid`]: CTAPHID message framing over 64-byte HID reports (pure, bounded).
//! - [`hidraw`]: FIDO device discovery through sysfs (`/sys/class/hidraw`), bounded; the
//!   presence poll of the lock on removal.
//! - [`store_file`]: the root-only `0600` credential store file, atomic writes under a lock.
//! - [`random`]: key ids, nonces and pads from the system CSPRNG.
//!
//! Pure Rust, no libfido2 and no `unsafe` (the ADR rejects FFI). The hidraw transport that
//! speaks CTAP2 to a real key is the next slice; it implements the same [`Authenticator`].

#![forbid(unsafe_code)]

pub mod authenticator;
pub mod ctaphid;
pub mod hidraw;
#[cfg(feature = "mock")]
pub mod mock;
pub mod random;
pub mod store_file;

pub use authenticator::{
    AssertionRequest, Authenticator, AuthenticatorError, PinUvAuthParam, RawAssertion,
};
#[cfg(feature = "mock")]
pub use mock::{MockAuthenticator, Touch};
pub use store_file::{CredentialStoreFile, StoreFileError, HWKEY_DIR, STORE_FILE};
