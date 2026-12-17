# Walkthrough 428 — Guide: build your own FIDO2 security key on a Raspberry Pi Pico 2

GitHub #818. Branch `chore/pico-fido-key-guide`, from `main` at `c5b4550d`. Documentation only:
no code, test or configuration change.

## 1. What was added

- `Docs/DIY_SECURITY_KEY.md`: a Raspberry Pi Pico 2 (RP2350) flashed with pico-fido as the
  physical key of GitHub #817. Hardware (Pico 2 only, never the RP2040 Pico; BOOTSEL is the
  presence button), flashing the pinned release **v8.0** with its SHA-256
  (`97116184…c168` for `pico_fido_pico2-8.0.uf2`), hardening (turning the presence button on,
  setting the PIN with `fido2-token -S`, the automatic OTP master key, secure boot and secure
  lock and why they are irreversible), use with soos (hidraw `DeviceAllow` drop-in, `[hwkey]
  mode` and `lock_on_removal`, `connection_timeout_ms` 5000, `soos-admin key enroll | list |
  revoke | purge`, the `key_pin` PAM argument and where never to use it), websites and SSH
  `sk-` keys, honest limits, sources, and a list of what could not be verified.
- Links: `Docs/README.md` index row (required by `test_docs_index_lists_every_docs_page`), the
  root `README.md` documentation table, and `Docs/HWKEY_ADAPTER_CRATE.md`.

## 2. How the facts were checked

- soos commands, flags, messages and settings: `crates/admin-cli/src/args.rs` and `hwkey.rs`,
  `crates/hwkey-adapter/src/enroll.rs` (error texts), `Docs/DAEMON.md` `[hwkey]`,
  `Docs/PAM_MODULE.md` (`key_pin`, prompts), `packaging/soos-daemon.service`
  (`DevicePolicy=closed`), ADR 2026-12-12 "Physical Security Key PIN Blind Relay and Unlock
  Modes" item (8) (no setup slice yet, unlock does not arm the removal lock).
- pico-fido: read with `gh api` at the tag `v8.0` and at its pinned `pico-keys-sdk` commit
  `7c5f4d9b`: `cbor_get_info.c` (CTAP 2.0 to 2.3, PIN protocols 1 and 2, `credProtect`),
  `fido.h` (8 PIN retries), `CMakeLists.txt` (`FORCE_BUTTON_WAIT`), `button.c` (BOOTSEL read,
  presence wait off until commissioned), `otp_rp2350.c` (MKEK in OTP row `0xE90`, page 58 lock
  `0x3C`, fixed upstream boot key hash, secure lock bits), and upstream's `picokeys-docs` at
  `3124cc32` (OTP fuses, threat model, PicoKey App configuration, security, license). The page
  lock encoding was checked against `pico-sdk` `otp_data.h`.
- Release asset digest from the GitHub release API; the downloaded UF2 matched it on
  2026-12-17 (the file was not added to the repository).
- Raspberry Pi's RP2350 hacking challenge results (2025-01-14) and the Pico 2 price, the libfido2
  `fido2-token` manual and the OpenSSH 8.2 and 8.4 release notes were read on the web.

## 3. Findings worth knowing

- pico-fido v8.0 reports the user as present **without a press** until a presence timeout is
  commissioned (PicoKey App, which needs a registered board) or the firmware is built with
  `FORCE_BUTTON_WAIT`. The guide makes turning it on a hardening step and gives a check.
- Secure boot burns **upstream's** boot key hash: afterwards only upstream-signed firmware boots,
  so it excludes a self-built firmware with `FORCE_BUTTON_WAIT`.
- The Raspberry Pi mitigations for errata E20 and E21 (`BOOT_FLAGS0` flags) are not among the
  fuses upstream lists as burned.

## 4. Not done

- The real-hardware acceptance item of #818 (register, unlock, wrong PIN refused) needs a Pico 2
  and the hidraw setup slice of #817 PR 5; it is listed in §10 of the guide.

## 5. Verification

`cargo test --locked -p soos-invariants maintainer_hygiene` (docs index) and
`./scripts/candid_review.sh`.
