# Walkthrough 318 — `soos-remote phone`, the pairing QR code (PR 3 of #735)

- **Date**: 2026-12-11
- **Issue**: GitHub #735 (PR 3 of 4) — **Branch**: `feat/remote-phone-qr`
- **Spec**: `AI/architect_spec_android_twa.md` §3.1 and §3.5
- **ADR**: 2026-12-11 "Android App as a Trusted Web Activity Shell With a One-QR Install"
- **Matrix criteria**: ATW6

## 1. Context

PR 2 taught the web app to pre-fill `#enroll=<code>` and to offer *Open in the soos app* after
enrollment. The PC still needed a way to hand that URL to the phone: typing a 10-symbol code and a
`*.ts.net` address on a phone is the slowest step of the install. This PR adds the subcommand that
prints it as one QR code.

## 2. Change

- **Shared issuance** (`crates/remote/src/enroll.rs`): `issue_code(socket_dir, now_unix_s, random)`
  generates the code with `EnrollCode::generate`, writes its hash and `now + ENROLL_CODE_TTL_S`
  (saturating) through `write_code_file` (`0600`, atomic, never through a symlink) and returns
  the code. `enroll-code` now calls it too, so both commands share one generator, one file and one
  expiry; the attempt limit is the server's, unchanged. `IssueCodeError` has value-free texts.
- **Rendering** (`crates/remote/src/phone.rs`, pure): `pairing_url` builds
  `https://<rp_id>/#enroll=<XXXXX-XXXXX>` (zeroized on drop); `qr_lines` draws it with
  `qrcodegen` (error correction Medium, automatic mask) in UTF-8 half blocks, two module rows per
  line, light modules drawn, a 4-module quiet zone; `phone_lines` appends an empty line, the URL
  and `PHONE_INSTRUCTION`. Text over 512 bytes (or empty) is refused before encoding.
- **Command** (`crates/remote/src/main.rs`): `soos-remote phone` refuses without `rp_id` with one
  `error!` line on stderr and `EXIT_PHONE_NO_RP_ID` (2), before the socket directory is touched;
  otherwise it prepares the socket directory, issues the code, renders the lines (a rendering
  failure removes the code file) and writes them on a locked stdout.
- **Dependency**: `qrcodegen = { version = "=1.8.0", default-features = false }` in the workspace,
  used only by `soos-remote`. Chosen over `qrcode` 0.15 because it has no dependency and no feature
  at all (15 KB crate, single module, Nayuki's reference implementation), so the flag only pins
  that nothing is ever pulled in; licence MIT, already in the `deny.toml` allow-list.
- **Web app fit**: the display form is 11 characters of `[0-9A-Z-]`, inside app.js
  `ENROLL_FRAGMENT_PATTERN` (`^#enroll=[0-9A-Za-z-]{1,16}$`); the server normalizes the `-` away.
- **Docs**: `Docs/REMOTE_COMPANION.md` §2b (the command, its output, a two-row command table),
  §7 (exit 2 row), §8 (the "never shows a QR code" residual now names the pairing code); matrix
  ATW6 to 🟡 Implemented.

Sample output (fake code):

```text
█████████████████████████████████████████
█████████████████████████████████████████
████ ▄▄▄▄▄ █ ▀██ ▀ ▀▀▀▀ ██▄ ▀█ ▄▄▄▄▄ ████
   … 18 more lines of the symbol …
▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀

https://pc.tail1234.ts.net/#enroll=VRRA0-V1KEX
Scan this code with the phone camera while the phone is on the tailnet, create the passkey right away (code valid 5 min, single use), then tap "Open in the soos app".
```

## 3. Tests (TDD)

Red commit `test(remote): specify the soos-remote phone pairing command`: the new test target
failed to compile on exactly the specified API (`soos_remote::phone`, `enroll::issue_code`), and
`test_atw6_phone_command_wiring` failed on its assertion; the crate pin invariant passed already.

- `crates/remote/tests/phone_command_tests.rs` (15 tests): constants; the code fits the fragment
  pattern; URL shape and the hash round-trip; the printed block decodes back to exactly
  `QrCode::encode_text(url, Medium)` with the light quiet zone, equal-width lines and a blank lower
  half on the odd last line (also for a 253-byte host, within 120 columns); oversized and empty
  text refused; the output layout; `issue_code` persists `0600` with the TTL, replaces a previous
  code, writes nothing on a generator or directory failure and saturates the expiry; `main.rs`
  calls `issue_code` exactly twice and no longer calls the generator or the file writer itself;
  the binary without `rp_id` exits 2 with one stderr line, empty stdout and no code file; the
  binary with `rp_id` prints the QR, URL and instruction, stores the matching hash with the TTL in
  a `0700` directory, keeps the code off stderr, and issues a fresh code per run.
- `tests/invariants/src/android_twa_contract.rs`: `test_atw6_qr_crate_is_pinned_without_default_features`
  (one exact pin, no other QR crate, one dependency-free lock entry, no other manifest uses it) and
  `test_atw6_phone_command_wiring` (subcommand, exit constant, `phone.rs` reads no clock, file,
  environment or log and has no `unwrap`/`expect`).
- Contract migration (tester phase, same commit): `remote_battery_contract::test_rbs_s6_no_new_dependency`
  pins the `[dependencies]` keys of `crates/remote`; it gains `qrcodegen`, the dependency spec
  §3.5 requires, as it gained `soos-ring` (#678) and `soos-intruder` (#743).

## 4. Audit (auditor skill, self-review)

1. **Panics**: `phone.rs` and `issue_code` use no `unwrap`, `expect`, indexing or unchecked
   arithmetic (checked `i32` ops, `saturating_add` for the expiry); `qrcodegen::encode_text`
   returns `Result` and `get_module` is total (light outside the symbol).
2. **Bounded output**: the text is at most 512 bytes before encoding; `rp_id` is at most 253 bytes,
   so the symbol is at most version 11 (69 columns with the quiet zone); the output is a fixed
   number of lines.
3. **Secret handling**: the code is printed once, on stdout, inside the URL line and the QR block
   only; it is never logged (the error lines carry value-free texts and the test asserts stderr
   does not contain it), never in argv or the environment; the URL string and the line vector are
   `Zeroizing`. Only its SHA-256 is stored.
4. **Files**: unchanged path and rules of `write_code_file` (`0600`, atomic, `O_NOFOLLOW`, in the
   `0700` socket directory checked by `prepare_socket_dir`); without `rp_id` nothing is created.
5. **Supply chain**: one new crate, exact pin, no transitive dependency, MIT; `cargo deny` passes.
6. **Residual**: anyone who can read the terminal (or its scrollback) during the 5 minutes can
   enroll from the tailnet with an allowed Tailscale identity, exactly as with `enroll-code`.

## 5. Not in this PR

The three-step install guide, the APK distribution and the removal of the `setup.sh` Android
scaffolding are PR 4 (ATW7, ATW8).
