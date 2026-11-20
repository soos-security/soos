# Plan Evaluation Report
- **Date**: 2026-11-20
- **Issue**: GitHub #484 — security review 2026-11-10 batch 7, uninstall, purge and update
  lifecycle (findings #534, #535, #536, #556, #557, #576, #599, #606, #643; no backlog id)
- **Branch**: `fix/install-lifecycle`
- **Base commit**: `0cce947`
- **Spec**: `AI/architect_spec_install_lifecycle.md`

## 1. Coverage Matrix
| Finding / acceptance line | Spec element | Status |
|---|---|---|
| #643 grep write error masked, empty file published | §2.4 grep status, temp file in the PAM directory, line-count guard; ILC1 | Covered |
| #536 fsync failure ignored, no directory fsync | §2.1; callers flag incomplete; ILC2 | Covered |
| #535 parent jumps over an include | §2.4 transitive include scan, substack excluded, wording; ILC3 | Covered |
| #576 stale backup restored blindly; orphan resurrected; doc order | §2.3, residual loop skip, Docs §7.1; ILC4 | Covered |
| #557 "cleanly uninstalled" with the companion running | §2.7, exit 2, README/Docs; ILC5 | Covered |
| #534 masked record write (RPM), feature-less fallback (both) | §2.5 (uninstall keeps custom/soos), §3 (`%post`, `%preun`); ILC6, ILC7 | Covered (caveat applied: `%preun` keeps a loud fallback) |
| #556 purge leaves keys and templates | §4 Debian purge, §3/§4 removal notes, §2.6; ILC8, ILC9 | Covered |
| #606 sender never restarted on update | §5 install.sh, §3 `%postun`, §4 postinst/post_upgrade; ILC10 | Covered (idle exit not done, recorded) |
| #599 update leaves the old companion running; uninstall silent on Funnel | §6; ILC11 | Covered |
| Definition of done (docs, ADR, walkthrough) | §11, §12; ILC12 | Covered |

## 2. Facts Verified Against Code
| Fact cited by plan | Code location | Actual value | Match |
|---|---|---|---|
| `atomic_replace` swallows `sync` | `scripts/uninstall.sh:325` | `sync "${tmp}" 2>/dev/null \|\| true` | Yes |
| strip grep masked | `scripts/uninstall.sh:459-460` | `stripped="$(mktemp)"`, `… > "${stripped}" \|\| true` | Yes |
| jump check only on the edited file | `scripts/uninstall.sh:465` | `elif ! grep -Eq "${PAM_JUMP_RE}" "${pam_file}"` | Yes |
| backup loop has no content check | `scripts/uninstall.sh:339-352` | only `-f`/`-L` tests | Yes |
| feature-less fallback in uninstall.sh | `scripts/uninstall.sh:380-388` | `for fallback in local minimal sssd` | Yes |
| RPM masked record write | `packaging/rpm/soos.spec:134` | `echo "${current}" > … \|\| :` | Yes |
| RPM silent fallback chain | `packaging/rpm/soos.spec:189-193` | every select `>/dev/null 2>&1` | Yes |
| Debian purge keeps state | `packaging/debian/postrm:8-12` | only `rm -rf /run/soos` | Yes |
| no sender restart anywhere on update | `scripts/install.sh` (grep `restart`), deb postinst, rpm `%postun`, arch `post_upgrade` | daemon only | Yes |
| `install_remote.sh` no restart; uninstall silent on Tailscale | `scripts/install_remote.sh:53-63,154-155` | `daemon-reload` only | Yes |
| uninstall.sh never mentions the companion | `scripts/uninstall.sh` (grep `remote`) | 0 hits | Yes |
| managed block markers | `crates/admin-cli/src/gdm.rs:33,36` | `# BEGIN soos-admin gdm enable (managed block, do not edit)` / `# END soos-admin gdm enable` | Yes (copied into the shell; ILC4 pins equality) |
| `tailscale`/`systemctl --user enable` only inside `echo` in install_remote.sh | `remote_companion_contract::test_rmc_s6_…`, `remote_push_contract::test_rmc_s40_…` | enforced | Plan prints only |

## 3. Pillar Analysis
### Pillar 1 — Architecture & threat model
- Failure scenario considered: the companion detection runs as root over user homes; a user
  plants a symbolic link at `~/.local/bin/soos-remote` pointing at a root file. Result: only
  `[[ -e || -L ]]` is evaluated, nothing is read, written or executed — PASS.
- Failure scenario: running `systemctl --user` for the user from root would cross the
  privilege boundary — excluded by §2.7 — PASS.
### Pillar 2 — PAM deadline & concurrency
- Not touched (no PAM module, daemon or IPC change) — PASS.
### Pillar 3 — Panic safety & fail-closed
- Failure scenario: the jump scan cannot parse a parent (unreadable file, loop) → bounded
  rounds; the bound counts as "jumping parent" (refuse). An unreadable parent is skipped:
  **MINOR** — an unreadable root-owned PAM file is not a realistic state for a root
  uninstaller; recorded.
- Failure scenario: a stale-backup check on a file without a final newline makes awk add one
  and refuse a legitimate restore → conservative (incomplete, exit 1, manual restore), never
  a broken stack — accepted, **MINOR**.
- Failure scenario: the RPM `%preun` keeps `custom/soos` → GitHub #145 lockout. The plan keeps
  the fallback in `%preun` — PASS.
### Pillar 4 — Dependencies
- No crate added. `shred` is coreutils; a missing `shred` falls back to `rm -f` — PASS.
### Pillar 5 — Data confidentiality
- The companion warning prints user names and home paths of the local machine to the
  operator's terminal only (no log, nothing committed) — PASS. The purge destroys keys before
  data — PASS; residual block recovery is documented, not claimed fixed.
### Pillar 6 — Test integrity
- Every new test fails today (§9 hooks run the real scripts). No existing assertion changes:
  `test_uninstall_purge_*` still hold (keys and state removed; snapshot kept); the RMC-S6/S40
  "printed only" rules are respected by printing the Tailscale lines; SET tests stub
  `install_remote.sh`. A test that cannot fail: the static RPM checks alone could pass with a
  dead branch — mitigated by running the extracted scriptlet fragments against a stub
  `authselect` (ILC7).

## 4. Findings
- **[MINOR]** Exit status 2 for a remaining companion is new behaviour; scripts that call
  `uninstall.sh` (none in the repository) would see a non-zero status. Required plan change:
  document it in the usage text, the header and the docs.
- **[MINOR]** `XDG_CONFIG_HOME` other than `~/.config` is not detected; record it as a known
  limitation in the walkthrough and docs.
- **[MINOR]** The deeper sender hardening (idle exit) is out of scope; recorded as follow-up.

## 4b. Revision 1 (developer phase, re-evaluated)
- **[MAJOR → resolved by scope]** The install.sh half of #606 contradicts the existing contract
  PSS11 (install.sh never runs `systemctl` on the sender). Under the zero-test-weakening rule it
  is deferred to the owner; the package paths are delivered and the docs give the manual command.
- **[MAJOR → resolved by design]** Byte equality for the stale-backup rule breaks the existing
  contract `tests::test_uninstall_restores_pam_config`. The rule becomes "the current rules, in
  order, are a subsequence of the backup's rules"; it still refuses an added, changed or moved
  rule (ILC4 cases) and keeps the existing contract.

## 5. Verdict
VALIDATION_VERDICT: APPROVED
