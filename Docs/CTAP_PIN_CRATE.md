# `soos-ctap-pin` Crate

`crates/ctap-pin` (package `soos-ctap-pin`) is the pure platform side of the CTAP2 PIN/UV auth
protocols 1 and 2 (CTAP 2.1 §6.5.6 and §6.5.7). It was extracted from `soos-hwkey-adapter` by
GitHub #817 PR 3 so that `pam_soos.so` can run the PIN blind relay without linking the key
crates, hidraw or Tokio (ADR 2026-12-12 "Physical Security Key PIN Blind Relay and Unlock
Modes").

The decision record is ADR 2026-12-12 "Physical Security Key PIN Blind Relay and Unlock Modes".

## Rules

- `#![forbid(unsafe_code)]`, listed in `test_business_crates_forbid_unsafe_code`.
- Dependencies: `p256`, `sha2`, `hmac`, `aes`, `zeroize` only (all already in `Cargo.lock` and
  cleared by `deny.toml`). `p256` is declared with only its `arithmetic` feature (not the
  workspace entry, which enables `ecdsa`), so the `soos-pam` graph (`cargo tree -p soos-pam -e
  normal`) has no ECDSA, RFC 6979 or `signature` crate. No I/O, no clock, no randomness, no logging, no allocation beyond the
  small ciphertext buffers. The callers draw randomness: `soos-hwkey-adapter` with `getrandom`,
  `pam_soos.so` with its own non-blocking `getrandom(2)` call.
- Every secret is zeroized: the PIN (`Pin`, redacted in `Debug`), the SHA-256 of the PIN, the
  ECDH x-coordinate `Z`, the protocol-1 `SHA-256(Z)`, the derived HMAC and AES keys
  (`SharedSecret`), the CBC blocks and the decrypted PIN token.

## API

| Item | Role |
| --- | --- |
| `Pin::from_bytes` | A PIN of 4 to 63 bytes, UTF-8, without NUL; `hash16` is `LEFT(SHA-256(PIN), 16)`. |
| `hkdf_sha256_32`, `aes256_cbc_encrypt`, `aes256_cbc_decrypt` | HKDF-SHA-256 (RFC 5869) and AES-256-CBC without padding. |
| `SharedSecret` | The keys of one key agreement (`derive(protocol, z)`), `encrypt`, `decrypt`, `pin_hash_enc`. |
| `authenticate` | `pinUvAuthParam` (HMAC-SHA-256, 16 bytes for protocol 1, 32 for protocol 2). |
| `PlatformKey` | The platform's ephemeral P-256 key: `from_bytes`, `public_sec1`, `agree`. |
| `relay_pin_hash` | PAM side of the relay, step 1: platform point, shared secret and `pinHashEnc` (protocol 2 only). |
| `relay_pin_uv_auth_param` | PAM side of the relay, step 2: decrypts the PIN token and returns the `pinUvAuthParam` of the daemon's `clientDataHash`. |

## Consumers

- `soos-hwkey-adapter::pin_protocol` (thin wrappers adding `getrandom` and the
  `AuthenticatorError` mapping) for `soos-admin key enroll`, which runs the PIN protocol in the
  root admin process.
- `soos-pam` (`crates/pam/src/ipc.rs`, `run_key_relay`, only on a stack with the `key_pin`
  argument): the PIN typed at the PAM prompt never leaves the PAM process; only `pinHashEnc`
  and `pinUvAuthParam` cross the socket. Threat model: `pinHashEnc` is encrypted for the
  key-agreement point the daemon forwarded, which the PAM module cannot authenticate, so a
  compromised root daemon could substitute its own point and learn `LEFT(SHA-256(PIN), 16)`
  (PIN-equivalent towards the key). This is accepted (root can read the PAM process memory);
  the relay protects against a daemon that logs what it relays and, with the `SO_PEERCRED`
  root check, against a non-root impostor on the socket. This is the only key-related crate in the `soos-pam` graph;
  `soos-hwkey` and `soos-hwkey-adapter` stay refused there (`lexing_contract`).

## Tests

`crates/ctap-pin/tests/it.rs` (matrix HWK23): the relay round trip against a simulated key, a
wrong PIN, a point off the curve and a bad scalar, the protocol-1 refusal of the relay, PIN
bounds and redaction, RFC 5869 test case 1, CBC partial blocks, and property tests (CBC round
trip, `Pin::from_bytes` never panics).
