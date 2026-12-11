# Architect Spec — Uninstall, Purge and Update Lifecycle (Security Review Batch 7)

- **Date**: 2026-11-20
- **Branch**: `fix/install-lifecycle`, created from `origin/main` at `0cce947`. GitHub-only
  review-finding branch: no backlog id, not registered in `scripts/sync_issue.py`.
- **Issue**: GitHub #484 (security review 2026-11-10, batch 7), findings #534 `G205-01`,
  #535 `G205-02`, #536 `G205-03`, #556 `INST-01`, #557 `INST-02`, #576 `PSTK-03`,
  #599 `RCFG-04`, #606 `RPSHC-01`, #643 `XFSR-02`. Attack chains defused: CH-REMOTE-01,
  CH-LOCAL-01 (the uninstaller no longer hides a running companion), CH-LOCAL-10 (a Debian
  purge destroys the keys and the templates).
- **Matrix**: new prefix **`ILC`** (install lifecycle), rows ILC1–ILC12 (§10).
- **ADR**: "[2026-11-20] Uninstall, Purge and Update Lifecycle" (§11).
- **Walkthrough**: `AI/walkthroughs/263_install_lifecycle.md`.
- **Verifier caveats applied** (they take precedence over the raw recommendations):
  - #534: `%preun` must NOT keep `custom/soos` selected (rpm deletes the profile files right
    after `%preun`, GitHub #145); it keeps the fallback but stops hiding it. Only
    `uninstall.sh` keeps `custom/soos` when the record is missing.
  - #535: only `include` / `@include` parents count (a `substack` is skipped as one unit); the
    check follows include chains transitively; the "provably safe" wording is corrected.
  - #536 / #643: callers treat a failed `atomic_replace` as an incomplete rollback and never
    rely on `set -e` aborting halfway.
  - #556: keys are destroyed first; `state/pam-backup` is kept when present; the docs say that
    only full-disk encryption or a disk wipe protects a disposed disk.
  - #557: never run `systemctl --user` as root against another user's manager; never follow a
    link under a user's home; a distinct status instead of "cleanly uninstalled".
  - #599: the Serve/Funnel commands are printed, never run (`install_remote.sh` never runs
    Tailscale, ADR 2026-10-05 item 8 / 2026-10-12 item 2); `try-restart` keeps the "never
    enables the units" promise.

## 1. Scope and blast radius

| File | Change | Findings |
|---|---|---|
| `scripts/uninstall.sh` | `atomic_replace` checks fsync of the file and of the directory; stale-backup refusal; strip temp file in the PAM directory and grep status checked; include-parent jump check; authselect missing record keeps `custom/soos`; keys destroyed first on `--purge-data`; companion detection and distinct exit status | #534, #535, #536, #557, #576, #643, #556 |
| `packaging/rpm/soos.spec` | `%post` record written through temp file + `sync` + rename with a warning; `%preun` recorded select with visible stderr and a loud fallback; `%postun` restarts running sender instances on upgrade and prints the kept data on erase | #534, #606, #556 |
| `packaging/debian/postrm` | `purge`: keys destroyed first, then templates, evidence, models and state (snapshot kept), `/etc/soos` removed when empty | #556 |
| `packaging/debian/postinst` | `configure <old-version>`: restarts running sender instances | #606 |
| `packaging/arch/soos.install` | `post_upgrade`: restarts running sender instances; `post_remove`: prints where the data and keys remain and the wipe command | #606, #556 |
| `scripts/install.sh` | Step 8b: bounded `try-restart` of every enabled `soos-push-sender@<digits>` instance on a live install (owner decision of 2026-12-10, amends PSS11; delivered by `fix/install-restart-push-sender`) | #606 |
| `scripts/install_remote.sh` | `try-restart` of both user units after `daemon-reload`; `--uninstall` prints the Serve/Funnel off commands and the kept stores | #599 |
| `tests/invariants/src/install_lifecycle_contract.rs` (new) | Contract ILC1–ILC12 | all |
| `tests/docker/test_packages.sh` | Debian purge case | #556 |
| Docs | `Docs/PACKAGING_AND_PROVISIONING.md` §5, §7; `Docs/DISTRIBUTION_DEPLOYMENT.md` (§3.5 uninstall, §4.4 authselect rollback, §5.2 Arch backup, §7.1 order); `Docs/REMOTE_COMPANION.md` (uninstall paragraph); `README.md` "Rescue and Uninstall" | all |

No Rust crate changes; no PAM-module, daemon, IPC or auth-path change (no latency budget).

## 2. `scripts/uninstall.sh`

### 2.1 `atomic_replace target source reference` (#536)
Returns non-zero and leaves `target` untouched when: the temporary file cannot be created or
written, or `sync "${tmp}"` fails (the temporary file is removed). After `mv -f`, runs
`sync "$(dirname "${target}")"`; its failure returns non-zero (the file is published, but the
rollback is reported incomplete). `2>/dev/null || true` around `sync` is forbidden.

Every caller uses `if ! atomic_replace …; then warn …; PAM_ROLLBACK_INCOMPLETE=true; fi` (a
failed write keeps `pam_soos.so` and exits 1); none relies on `set -e`.

### 2.2 `strip_soos_rules src dst` (shared by §2.3; #576, #643)
Writes `src` without (a) the `soos-admin gdm enable` managed block (lines equal, after
trimming blanks, to `GDM_BLOCK_BEGIN` … `GDM_BLOCK_END`, inclusive, the exact strings of
`crates/admin-cli/src/gdm.rs`) and (b) every active line matching `PAM_SOOS_LINE_RE`.
Returns non-zero on any read/write error (awk status non-zero, grep status > 1) and on an
unbalanced block (an `END` without `BEGIN`, or an unterminated block). Its temporary files
live in `${TARGET_PAM_D}` under the `.soos-` prefix (skipped by the residual loop).

### 2.3 Backup restore loop (#576)
For each regular, non-link `*.soos-backup`:
- `orig` is a link → unchanged behaviour (warn, incomplete).
- `orig` missing → **not resurrected**: warn, backup kept (no file loads `pam_soos.so`, so the
  rollback flag is not set).
- `strip_soos_rules(orig)` fails, or the active rules of the stripped file (comments from `#`
  and blank lines removed, blanks squashed) are not a subsequence of the backup's active rules
  (`backup_keeps_current_rules`) → **stale**: warn naming the file and the manual merge, keep
  both files, `PAM_ROLLBACK_INCOMPLETE=true`.
- Revision 1 (developer phase): byte equality, as the verifier proposed, broke the existing
  contract `tests::test_uninstall_restores_pam_config` (#26.3: a backup whose comment differs
  from the current file is restored). The subsequence rule keeps that contract and still refuses
  every added, changed or reordered rule, which is the harm #576 describes; a rule the
  administrator removed after the backup is put back (accepted residual: no gate is dropped).
- otherwise restore through `atomic_replace` (§2.1), then remove the backup.

The residual loop skips a file whose `.soos-backup` still exists (refused above) and counts it
as incomplete, so a stale file is never half-edited.

### 2.4 Residual `pam_soos.so` lines (#535, #643)
- The stripped copy is `mktemp "${TARGET_PAM_D}/.soos-strip.XXXXXX"`; the grep status is
  captured: status > 1 (read or write error) → warn, file untouched, incomplete.
- Line-count guard: the stripped copy must hold exactly as many lines as the original's
  non-`pam_soos.so` lines (`grep -c ''` vs `grep -cvE`); otherwise refuse (incomplete).
- Exact-snapshot branch: unchanged (it returns the file to its pre-install bytes; a parent
  re-counted after installation shows up in the snapshot verification).
- Jump-free branch: additionally refused (incomplete) when `pam_included_by_jumping_parent
  <name>` is true:
  - Search directories: `${TARGET_PAM_D}`, `${DESTDIR}/usr/lib/pam.d`, `${DESTDIR}/usr/etc/pam.d`.
  - A parent is a regular, non-link file there with a line `[-]<type> include <target>` or
    `@include <target>`; `<target>`'s basename is compared. `substack` is not an include.
  - Transitive: a parent without a jump becomes a new target (its own parents count over it).
    Bounded by `MAX_PAM_INCLUDE_ROUNDS=8` rounds; reaching the bound counts as "jumping parent"
    (fail closed).
  - A parent "jumps" when one of its lines matches `PAM_JUMP_RE` (any type: conservative).
  - Parsing is pure bash (`[[ =~ ]]`), so it does not depend on `grep`.
- Wording: "provably safe" is replaced by the exact rule in the script header, the
  comment and both documents.

### 2.5 authselect (#534)
A missing, empty or `custom/soos*` record no longer falls back to `local`/`minimal`/`sssd`:
`AUTHSELECT_RESTORED=false`, `error` names the missing record, `custom/soos` is kept (the
existing keep path prints the manual command). The recorded-select failure path is unchanged
(already keeps `custom/soos`).

### 2.6 `--purge-data` (#556, consistency)
Before any `rm -rf` of the state: `master.key`, `evidence.key` and `.master.key.upgrade` that
are regular non-link files are destroyed with `shred -u` (fallback `rm -f` when `shred` is
missing or fails); a link is removed, never followed. The snapshot-keeping branch is unchanged.

### 2.7 Remote companion (#557)
- Candidate homes: the home field of every entry of `${DESTDIR}/etc/passwd` (absolute,
  not `/`), prefixed by `${DESTDIR}`; on a live run (`DESTDIR` empty) also the home of a
  valid `SUDO_USER` (`^[a-z_][a-z0-9_-]{0,31}$`) from `getent passwd`. Deduplicated.
- Markers (existence test only, `-e || -L`; nothing is read, written or followed):
  `.config/systemd/user/soos-remote.service`, `.local/bin/soos-remote`,
  `.config/systemd/user/soos-push-sender.service`, `.local/bin/soos-push-sender`.
- For each home with a marker: `warn` the user, the found paths, that the companion keeps
  unlocking without the daemon, the commands `scripts/install_remote.sh --uninstall` (as that
  user), `tailscale serve reset` and `tailscale funnel --https=443 off`, and that
  `~/.config/soos` (`remote.toml`, passkey and push stores, `remote.toml.bak-*`) is kept,
  also by `--purge-data`.
- No `systemctl --user`, no `runuser`, no `tailscale` command is ever run.
- Final status: PAM incomplete → exit 1 (unchanged message, plus the companion warnings
  above it). Else companion found → banner "soos system components removed, but the remote
  companion is STILL INSTALLED" and **exit 2** (`EXIT_COMPANION_REMAINS`). Else the
  unchanged "cleanly uninstalled" banner, exit 0.
- Sentinels: no `etc/passwd` in the destination root → no candidate (staging trees); a home
  that does not exist → skipped.

## 3. RPM spec (#534, #556, #606)
- `%post`: `if current="$(authselect current --raw 2>/dev/null)"`; an empty selection or
  `custom/soos*` → nothing recorded, no warning (batch 10, PSK10b); else
  `mktemp %{_sysconfdir}/soos/.authselect.previous.XXXXXX`, `echo`, `chmod 0644`, `sync`,
  `mv -f`; any failure removes the temporary file and prints a
  `soos: WARNING:` with the selection and the manual re-select command. When `authselect
  current` fails, a warning says nothing was recorded. No `|| :` after the record write.
- `%preun` (erase, `custom/soos*` selected): the recorded line is tried first with stderr
  visible (`>/dev/null` only); on a missing record or a failure: `soos: WARNING:` lines name
  the recorded selection (or "none recorded") and that the fallback has no features, then
  `local`, `minimal`, `sssd` are tried in order and the one selected is printed with
  the command to re-add features; if none works, the existing manual-command message.
- `%postun`: after `%systemd_postun_with_restart soos-daemon.service`, when `$1 -ge 1`
  (upgrade) and systemd runs: `systemctl daemon-reload`, then `try-restart` of
  `soos-push-sender@<digits>.service` for every enabled `soos-push-sender@<digits>.socket`
  (same digit filter as the removal loops). When `$1 -eq 0`: print where data and keys remain
  and the wipe command.

## 4. Debian and Arch (#556, #606)
- `postrm purge`: `/var/lib/soos` (a link is never followed: warn, keep) → keys destroyed
  first (§2.6 rule), then everything except `state/pam-backup` when that directory exists
  (warn that it is kept), else the whole directory; `rmdir /etc/soos` when empty; a closing
  note that deleted files may stay recoverable without full-disk encryption.
- `postinst configure` with a non-empty `$2` (upgrade): sender `try-restart` loop after the
  existing `daemon-reload`.
- Arch `post_upgrade`: `post_install`, then the sender loop. `post_remove`: data/key note.

## 5. `scripts/install.sh` step 8b (#606) — DEFERRED (Revision 1), DELIVERED 2026-12-11

**Update 2026-12-11**: the owner accepted amending PSS11 (decision of 2026-12-10, #606 Q1 a,
Q2 a, Q3 a): every live install try-restarts the enabled instances, bounded by `timeout`,
after the step 8 `daemon-reload` and before the step 9 readiness wait; no idle exit. See
walkthrough 326 and `test_ilc10_install_restarts_running_sender_instances_on_live_install`.
The text below is the Revision 1 record.

Not implemented: the existing contract PSS11
(`push_sender_system_contract::test_pss11_scripts_and_packages_statically`) asserts that
`install.sh` never runs `systemctl` on the push sender and never names an instance. Changing it
is an owner decision (owner question in the PR). The docs tell source-install owners to run
`sudo systemctl try-restart 'soos-push-sender@*.service'` after an update. Original design kept
below for the follow-up.

`PUSH_SENDER_INSTALLED=true` is set at step 5b. After `COMMITTED=true`, when the sender was
installed, `SKIP_SYSTEMD=false`, `LIVE_INSTALL=true`, `/run/systemd/system` exists and
`systemctl` is available: `systemctl daemon-reload`, then for every
`${TARGET_SYSTEMD_DIR}/sockets.target.wants/soos-push-sender@*.socket` whose name matches
`^soos-push-sender@[0-9]+\.socket$`: `systemctl try-restart soos-push-sender@<uid>.service`.
A failure warns (the install is committed) and never exits. A stopped instance is not
started (socket activation starts it on the next delivery).

## 6. `scripts/install_remote.sh` (#599)
- After `systemctl --user daemon-reload`: `systemctl --user try-restart soos-remote.service
  soos-push-sender.service` (no-op for inactive units; never enables); a failure prints the
  manual `systemctl --user restart soos-remote` and does not fail the install.
- `uninstall()`: after the existing lines, prints (never runs) `tailscale serve reset` and
  `tailscale funnel --https=443 off`, and names the kept stores (`remote.toml`,
  `remote-passkeys.json`, `remote-push.json`, `remote.toml.bak-*`).

## 7. Error taxonomy (shell)
| Situation | Result |
|---|---|
| fsync/dir-sync/write failure on a PAM file | file untouched (or published + flagged), incomplete, `pam_soos.so` kept, exit 1 |
| grep status > 1 or line-count mismatch | file untouched, incomplete, exit 1 |
| stale backup | both files kept, incomplete, exit 1 |
| jump-free residual file included by a jumping parent | file untouched, incomplete, exit 1 |
| missing authselect record (`uninstall.sh`) | `custom/soos` kept, error + manual command, exit 0 path unchanged (as today when the select fails) |
| companion found | warnings, exit 2 (exit 1 dominates) |
| sender restart failure | warning, install still succeeds |

## 8. Invariants touched
GitHub #166 (rollback never leaves a broken stack; module kept when a reference remains),
#145 (authselect never points at a deleted profile), #312 (stale-backup refusal, now shared by
`uninstall.sh`), #327 (an update restarts what it replaced, now also the sender), ADR
2026-10-23 (sender instances only addressed by digit-only names), ADR 2026-10-05/10-12
(`install_remote.sh` never runs Tailscale, never enables units).

## 9. Test hooks for the tester
- `uninstall.sh --destdir <stage> --skip-systemd`: every PAM path, the companion detection
  (`<stage>/etc/passwd`, `<stage>/home/<u>/…`) and the purge run in a staging tree.
- `PATH` stubs: a `grep` that fails only for `-Ev` (strip), a `sync` that always fails.
- RPM scriptlet fragments extracted between fixed comment anchors and run with `sh` against a
  stub `authselect`, `%{_sysconfdir}` substituted by a temporary directory.
- `packaging/debian/postrm` run with `purge` after substituting `/var/lib/soos`, `/run/soos`,
  `/etc/soos` by temporary directories (the script uses each literal path only as such).
- `install_remote.sh` with stub `cargo` and `systemctl` (the SET35 harness pattern).

## 10. Matrix rows (ILC)
| Row | Criterion | Finding |
|---|---|---|
| ILC1 | A failing grep (status 2) never publishes an empty/truncated PAM file | #643 |
| ILC2 | A failing fsync leaves the PAM file untouched, no temporary file, incomplete | #536 |
| ILC3 | A jump-free file included (directly or transitively) by a jumping parent is not edited; a `substack` parent or a jump-free parent does not block | #535 |
| ILC4 | A stale `*.soos-backup` is refused (current kept, backup kept, exit 1); a matching one is restored; an orphan is not resurrected | #576 |
| ILC5 | The uninstaller reports a remaining companion with the removal commands and exit 2, never "cleanly uninstalled" | #557 |
| ILC6 | `uninstall.sh` keeps `custom/soos` when the record is missing (no feature-less fallback) | #534 |
| ILC7 | RPM `%post` records via temp+sync+rename and warns on failure; `%preun` tries the record with visible errors and warns loudly before a feature-less fallback | #534 |
| ILC8 | Debian purge destroys keys, templates and evidence, keeps `state/pam-backup`; Arch and RPM print the kept data on removal | #556 |
| ILC9 | `--purge-data` destroys the keys before the state | #556 |
| ILC10 | The deb/rpm/arch upgrade paths restart running sender instances, digit-only names; `install.sh` too on a live install (2026-12-11) | #606 |
| ILC11 | `install_remote.sh` try-restarts the running user units; `--uninstall` prints the Serve/Funnel off commands and the kept stores | #599 |
| ILC12 | Docs, ADR and walkthrough 263 | all |

## 11. ADR (draft)
"[2026-11-20] Uninstall, Purge and Update Lifecycle": (1) uninstall writes are durable and
fail closed (fsync file + directory, grep status, line-count guard); (2) a `*.soos-backup` is
restored only when it equals the current file without soos rules (GitHub #312 semantics
shared with `uninstall.sh`); (3) a jump-free residual file is edited only when no
include/@include parent (transitively) has a numeric jump; (4) `uninstall.sh` never falls back
to a feature-less authselect profile, the RPM `%preun` (which cannot keep the profile) warns
loudly before it does; (5) a Debian purge removes the keys first, then the state, keeping only
the PAM snapshot; Arch and RPM print the kept data (no purge concept); full-disk encryption
is the only protection of a disposed disk; (6) the uninstaller reports a remaining remote
companion (exit 2) and prints the commands, never runs `systemctl --user` or Tailscale as
root; (7) every update path restarts running sender instances and `install_remote.sh`
try-restarts the user units. Not done: an idle exit of the sender (deeper hardening of #606),
automatic removal of the companion by the system uninstaller.

## 12. Documentation drift
- `Docs/PACKAGING_AND_PROVISIONING.md:256` and `Docs/DISTRIBUTION_DEPLOYMENT.md:841`
  ("provably safe"), `Docs/DISTRIBUTION_DEPLOYMENT.md:516` (fallback without features),
  §7.1 order statement (the backup loop runs first) — corrected.
