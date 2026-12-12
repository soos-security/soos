# Plan Evaluation Report
- **Date**: 2026-12-12
- **Issue**: Intruder alarm Part 3 — lights through OpenRGB (`soos-lights`) (GitHub #743 part 3; no backlog id)
- **Branch**: `feat/intruder-lights` (HEAD `dfab112`, the spec uncommitted)
- **Base commit**: `dfab112`
- **Scope evaluated**: the four changes of "Revision 10 (Part 3)", as asked (third pass). The rest of Part 3 was settled in the first two passes, against the OpenRGB 1.0rc3 sources.

## 1. Resolution of the previous findings
| Previous finding | Revision 10 | Status |
|---|---|---|
| 1 (MAJOR) `toml` missing from the exact dependency set | Added to the §3.1 set (`toml`, the workspace dependency at `Cargo.toml:76`, already used by `soos-gui`, so no new `Cargo.lock` entry), to the exact-set invariant (each dependency `{ workspace = true }`) and to the ADR line | Resolved |
| 2 override key | Keys are the location-free `id_stable`; an entry applies only when that hash is unique among the connected devices; an ambiguous pair is ignored with one WARN; test 8 covers a re-plug (`HID: /dev/hidraw…` changes) and the ambiguous pair | Resolved: an override now survives a re-plug or a reboot |
| 3 read rule | `O_NOFOLLOW \| O_NONBLOCK \| O_CLOEXEC` plus fstat; a regular file owned by the user; `mode & 0o022 == 0` (0644 accepted); at most 16 KiB through `take(16 KiB + 1)`; exit 78 for file-safety failures, malformed TOML, unknown keys, bad keys or values, too many entries; a valid hash with no device is ignored | Resolved; the §3.4 vs test 8 contradiction is gone |
| 4 NixOS warning | Only when the effective `systemd.services.openrgb.serviceConfig.ExecStart` (flattened with `lib.toList`, read with `lib.attrByPath`, default `""`) lacks `--server-host`; a P1 `nix eval` check of both cases | Resolved; the owner's override (`/etc/nixos/flake.nix:119-120`) silences it |

## 2. Findings
1. **[MINOR] Stale wording left by the revision.**
   - §3.4 still opens the override bullet with "`lights.toml` (mode 0600, …)", which contradicts the new `mode & 0o022 == 0` rule.
   - §3.9 says "an override for its identity hash", and the ADR line says "by identity hash in `lights.toml`"; both should say `id_stable` (location-free).
   - Fix these in Phase 2 docs or with the walkthrough; none changes behaviour or tests.

## 3. Verdict
No CRITICAL or MAJOR finding remains in Part 3. It is ready for Phase 2.

VALIDATION_VERDICT: APPROVED
