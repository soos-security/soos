# Walkthrough 458: Automated Crate-Size Guard and Closure of GitHub #671

## 1. Goal
GitHub #671 set the crate-granularity rule: split a crate when its `src/` passes about 20,000 lines of
Rust. The rule was documented in `AGENTS.md` and checked only as text (BL3), so the issue stayed
open to track the crate sizes by hand. This change makes the threshold a build check and closes the
issue.

## 2. What changed
- `tests/invariants/src/build_loop_contract.rs`: new row BL7.
  - `rust_lines_under` counts the newline bytes of every `*.rs` file under a directory, recursively,
    like `wc -l`; symbolic links are not followed, so a link can neither hide code nor count it twice.
  - `test_bl7_every_crate_src_stays_under_the_split_threshold` scans every `crates/*/src` and fails
    with the list of crates over `CRATE_SRC_LINE_LIMIT` (20,000). It first asserts that it saw at
    least 30 crates and counted `crates/remote/src` above 10,000 lines, so a wrong root cannot pass
    vacuously.
  - `test_bl7_line_counter_counts_rust_files_recursively_and_skips_links` checks the counter on a
    planted tree (two `.rs` files, one `.md`, one symbolic link).
  - `test_bl7_threshold_matches_agents_md` ties the constant to the `AGENTS.md` wording.
- `AGENTS.md`, `AI/DECISIONS.md` (amendment of the 2026-12-02 ADR), `AI/VERIFICATION_MATRIX.md`
  (BL7) record that the threshold is enforced.

## 3. Evidence
- `cargo test -p soos-invariants --lib -- bl`: all pass. Largest crates today: `remote` 17,415,
  `daemon` 17,388, `gui` 17,037, `admin-cli` 14,077 lines.
- Mutation check: with the limit lowered to 17,000, the scan fails and names `daemon`, `remote`
  and `gui`, then passes again at 20,000.

## 4. Scope
Test-only members under `tests/` stay exempt, as the rule states. No production code changes.
