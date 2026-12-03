# Walkthrough 279 — Evidence Retention Enforced Without a New Snapshot

- **Date**: 2026-12-03
- **Issue**: GitHub #528 `EVID-01` (security review 2026-11-10, tracking issue #477) — no
  backlog id (GitHub-only review finding) — **Branch**: `fix/evidence-retention`

## 1. Context & Objectives

`EvidenceStore::rotate_retention` was only called after a snapshot had just been stored.
Nothing ran retention at daemon startup, on a timer, after a refused write (daily cap
reached, disk full) or while capture was disabled, so intrusion snapshots (camera frames of
whoever sat at the PC) could stay on disk indefinitely, contrary to the documented 7-day
retention. A partition dated in the future (clock stepped forward once) was kept until the
wall clock passed its date plus the retention period.

## 2. Changes

- `soos-evidence-store`: `EvidenceStore::rotate_retention_today()` runs retention against the
  current UTC date. `rotate_retention` also deletes a partition dated more than
  `FUTURE_PARTITION_TOLERANCE_DAYS` (1) after the current date. `format_date_from_timestamp`
  and the constant are exported.
- `soos-daemon`: `pipeline::enforce_evidence_retention` (logs counts only, never fails) runs
  once in `initialize_pipeline`, every `EVIDENCE_RETENTION_INTERVAL` (one hour, on the
  blocking pool because the pass takes a `flock`) from `main.rs`, and in the error branch of
  `store_evidence_capture`.
- Docs: `Docs/EVIDENCE_STORE_CRATE.md` §4.5, `Docs/DAEMON.md` `retention_days` row.

## 3. Tests

- `crates/evidence-store/tests/retention_enforcement_tests.rs`: retention against today,
  retention with capture disabled, future partition beyond the tolerance pruned and one
  within it kept.
- `crates/daemon/tests/evidence_retention_tests.rs`: `enforce_evidence_retention` prunes an
  expired partition of a disabled store; the interval is bounded; startup, timer and
  refused-write call sites are present.

## 4. Security Notes

Deletion only: no new read path, no new file, nothing logged but counts. The future-date
tolerance of one day absorbs a time-zone or small clock difference; a clock stepped back by
more than a day can delete partitions written before the step, which errs on the privacy side
for an opt-in evidence feature.
