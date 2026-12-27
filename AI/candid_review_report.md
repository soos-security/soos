# Candid Review Report

- **Date**: 2026-12-27
- **Target Branch**: `fix/zbus-unknown-header-field`
- **Base (merge-base)**: `869a526f`
- **Reviewed-Diff-Fingerprint**: `45a2de2a9685e0a083d347136a1aee0cd89f3196431bb7669bf4f9504116c574`
- **Audited Files**: `AI/ARCHITECTURE.md`, `Cargo.lock`, `Docs/SECURITY_AND_QUALITY_GUIDELINES.md`, `deny.toml`
- **Reviewed Commit**: `9fd0a217` (second pass; the first pass covered `2e53a95a`)

## 1. Executive Summary

The change upgrades `zbus` from 6.0.0 to 6.9.0 for RUSTSEC-2026-0724 without touching a manifest or any source file. The RustSec entry gives `patched = [">= 6.9.0"]`. The fix is present in the 6.9.0 source, the lock entries match the crates.io index, and no unrelated package moved. No behaviour change found between the two versions breaks a soos call site.

No CRITICAL or MAJOR finding. The first pass raised two MINOR findings and three SUGGESTIONS. Four are fixed in `9fd0a217` and one is declined with a reason. The second pass read the difference between the two commits (one line of the guidelines, one comment line of `deny.toml`, the commit message) and found nothing new. `Cargo.lock` is identical in both commits.

Reported by the author on this lock file, not re-run by the reviewer: `cargo fmt` and workspace clippy clean; `cargo test --workspace --all-targets --all-features` plus doctests, 8475 passed, 0 failed, 7 ignored.

Not verified:

- The `soos-invariants` suite was being run again by the author after the text changes. Its result was not known when this report was written.
- `cargo deny` is not installed on this machine, so CI has to run it.
- Nothing was exercised against a live bus, BlueZ, logind, GeoClue or a desktop portal.
- The advisory was not reproduced.

## 2. Test Changes

None. The patch touches four files, none of them a test or a fixture. A search of the patch for changed assertions, test attributes, `#[ignore]`, `should_panic` and `mod tests` returns 0 lines.

The advisory gets no regression test in soos. The behaviour belongs to the dependency, whose own tests `unknown_fields` and `invalid_unknown_fields` cover it.

## 3. Deep Reasoning Audit

### Logic & Architecture

**The fix is present: PASS.** In 6.0.0, `FieldCode` has only codes 1 to 9, so decoding a header with another code fails and the socket reader ends the connection. In 6.9.0, `message/parser/fields.rs` sends every code outside 0 to 9 to `unknown_field`, which skips the variant and returns `Field::Unknown`; `QuickFields` then ignores it. The skip is bounded: nesting stops at `MAX_DEPTH`, and lengths are checked against the input. Code 0 and an unknown field whose value cannot be skipped are still errors.

**Call sites, scenarios attempted:**

| Scenario | Result |
|---|---|
| Match rules | PASS. No soos call site adds one. `gatt_link.rs` and `zbus_client.rs` use the unfiltered `MessageStream::from`, so the 6.8 changes to rule removal do not apply. |
| `max_queued` | PASS. Still a builder option with the same meaning for the unfiltered stream. The new queue-size check is in `build_message_stream`, which soos does not call. |
| Stream end | PASS. The reader still broadcasts the error, then ends the streams. 6.9.0 marks the connection closed first. `serve` stops on the first error; the bonding loop treats the end as a transport failure. |
| Call on a dead connection | PASS. It now fails before it is sent, still as an I/O error. The logind clients read, `method_error_name` returns `None` for it and they drop the cached connection. |
| Address parsing | PASS. The pinned `unix:path=/run/dbus/system_bus_socket` has no `%`. The GUI session address is now percent-decoded, as the specification asks. |
| Variant decoding | PASS. The variants matched in soos (`Str`, `Bool`, `U32`, `I16`, `Structure`, `Array`, `Variant`) are unchanged. An `ay` is stored as bytes internally, and `read_answer` decodes `Vec<u8>` from the body directly. |
| Body signature | PASS. 6.6 separates `(su)` from `su`. The soos bodies are plain argument lists, which parse as before. |
| Handshake | PASS. The client side is unchanged except for a new credentials field set to `None`. A line starting with a line feed is now an error instead of a panic. |
| Received file descriptors | PASS. soos asks for none. They are now received close-on-exec, and dropped ones are detected. |
| `SO_PEERCRED` | PASS. No soos D-Bus call site asks zbus for peer credentials. |
| systemd sandbox | PASS by reading. zocket uses `send`, `sendmsg`, `recvmsg`, `getsockopt`, `socket`, `connect` and `fcntl`, ordinary calls for the `@system-service` filter of the units. |

**Stricter parsing.** 6.9.0 also refuses a repeated known field, a missing required field, non-zero padding and a protocol version other than 1. Each ends the connection. Whether a given bus daemon forwards such a message was not checked.

### PAM Concurrency & Deadlines

PASS. `cargo tree -p soos-pam -e normal` shows neither `zbus` nor `zocket`. It does show `libc` 0.2.192, so the `libc` bump reaches `pam_soos.so` (see section 4). No PAM source changes. The D-Bus calls read in the daemon and the companion keep their explicit `tokio::time::timeout`.

### Panic Safety & Fail-Closed

PASS. No soos code changes. A failed or refused bus call still maps to an error, never to an approval.

### Test Integrity & Anti-Weakening

PASS. No test is touched. By reading, the skip-entry tests of `dependency_tooling_contract.rs` hold: both new entries are locked versions of crates locked more than once, both reasons name a real direct dependent, and all four `windows-sys` versions are named in `deny.toml`. `test_pau_lockfile_pins_zbus_5_without_libdbus` accepts any `6.` version.

### Memory, Bounds & Secrets

PASS. A message is still limited to 128 MiB, and header fields are now limited to 64 MiB. The reader adds a 4 KiB read-ahead buffer per connection.

### Supply Chain & Automation

**Lock diff: PASS.** Compared package by package between `origin/main` and `HEAD`:

- Upgraded: `zbus` and `zbus_macros` 6.9.0, `zbus_utils` 6.2.0, `zcheapstr` 1.4.0, `zruntime` 0.2.5, `libc` 0.2.192.
- Added: `zocket` 0.2.2, `windows-sys` 0.101.0, `windows-link` 0.101.0.
- `gethostname`, `jni`, `libloading`, `parking_lot_core` and `windows-sys` 0.61.2 only spell `windows-link` as `windows-link 0.2.1`, the version they already used.
- All nine new checksums match `index.crates.io`, none is yanked, and every external source is crates.io.
- The `libc` bump is required: `zocket` asks for `libc` 0.2.191 or later.

**zocket 0.2.2: PASS.** It passes file descriptors and credentials over sockets and connects sockets without blocking.

- MIT, no build script, only `libc` as a dependency on Linux. No process is started. It opens a socket only when its caller asks for one.
- It contains `unsafe` code around the socket calls, each block with a `SAFETY` comment. The receive, control-message, send and Linux peer-credential code was read: descriptor ownership and buffer bounds look right.
- It is young: first published on 2026-12-09, and 0.2.2 on 2026-12-26, one day before this review. It has the same owner on crates.io as `zbus`.
- The sources of `zocket` 0.2.2, `zbus` 6.9.0, `zbus_macros` 6.9.0 and `zbus_utils` 6.2.0 are identical to the GitHub commits named in the packages.

**`deny.toml` reasons: PASS.** `cargo tree --locked --offline --target all` gives `zbus` 6.9.0 as the only dependent of `windows-sys` 0.101.0, which is the only dependent of `windows-link` 0.101.0. The new licences are MIT or MIT/Apache-2.0, all allowed.

### English-Only Policy

PASS.

## 4. Detailed Findings & Action Items

- **[MINOR] FIXED** `Docs/SECURITY_AND_QUALITY_GUIDELINES.md:135` — The text said zbus adds 12 crates, no duplicate version and no `deny.toml` skip. It now says 13 crates and two duplicates for Windows targets only. Checked by removing `zbus` from the lock graph: 12 packages disappear on `origin/main` and 15 on this branch, which is 13 plus `windows-sys` and `windows-link` 0.101. The 13 crates are MIT or MIT/Apache-2.0.
- **[MINOR] FIXED** `deny.toml:71` — The comment now says "three or more versions (each version is documented here or in `skip`)". Checked for the four crates concerned (`getrandom`, `rand_core`, `redox_syscall`, `windows-sys`): every locked version is named in the file.
- **[SUGGESTION] FIXED** Commit message — It now names the `libc` move to 0.2.192 and its cause, `zocket` needing 0.2.191 or later.
- **[SUGGESTION] FIXED** Commit message — The scope now matches the advisory: dbus-broker, and dbus-daemon before 1.13.
- **[SUGGESTION] DECLINED** `tests/invariants/src/portable_crates_contract.rs:58` — `zocket` stays off the forbidden-portable list. The author's reason is accepted: `zbus` and `zruntime` are on the list, so the zbus stack is already blocked, and `zocket` itself is portable.

Outside this diff, for information:

- `crates/daemon/src/proximity/gatt_link.rs:214-221` compares `body.signature().to_string()` with `"ss"` and `"ssv"`. In both zbus versions a body of several arguments prints with parentheses, `"(ss)"`, so by reading those two arms never match, and a `Properties.Get` or `Set` from BlueZ gets `UnknownInterface`. `GetManagedObjects` and `GetAll` are not affected. It deserves its own issue and a test.
- zbus 6.9.0 still ends the connection on an unknown message type, as 6.0.0 did. Whether a bus forwards such a message was not checked.

`AI/architect_spec_intruder_alarm.md:4931` and walkthrough 221 also name 6.0.0. They are dated records and should stay as they are.

## 5. Final Verdict

Approved on the whole diff. The repeated `soos-invariants` run and the `cargo deny` job in CI are still needed before the merge.

**VERDICT: APPROVED**
