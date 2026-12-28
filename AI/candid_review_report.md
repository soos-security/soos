# Candid Review Report

- **Date**: 2026-12-29
- **Target Branch**: `chore/second-candid-review`
- **Base (merge-base)**: `42370c78`
- **Reviewed-Diff-Fingerprint**: `9b5949d355d00d7a85b932e30110d160c0f96afe5a129d6b4b549f530b00a22e`
- **Audited Files**: `.agents/skills/candid-reviewer/SKILL.md`, `.agents/skills/dev-workflow/SKILL.md`, `.agents/skills/dev-workflow/references/project-facts.md`, `AGENTS.md`, `AI/DECISIONS.md`, `AI/ROLES_AND_WORKFLOW.md`, `AI/VERIFICATION_MATRIX.md`, `AI/walkthroughs/513_second_candid_review.md`, `Docs/CI_CD_AND_SECURITY.md`, `Docs/DEVELOPMENT_WORKFLOW.md`, `scripts/candid_subagent.sh`, `tests/invariants/src/artifact_freshness_contract.rs`, `tests/invariants/src/lib.rs`

## 1. Executive Summary

The change makes the candid gate require a second approval, bound to the same fingerprint, when a diff
touches a path of `SENSITIVE_PATHS`. It also tightens how both verdicts and both fingerprints are read.

The gate was attacked with the real script in a throwaway repository. No input that follows the documented
report format passes without the required approvals, and no error path asks for less review. No CRITICAL or
MAJOR defect was found. Two MINOR findings and three SUGGESTIONS concern the instructions and wording.

Not checked: no `cargo` command was run by this reader (a full build was running in the worktree), so
compilation, clippy and the new Rust tests were read, not executed. ShellCheck is not installed here.
The scope of the list is an owner decision and was not judged.

## 2. Test Changes (mechanical listing from step 3, with justification per change)

- Test files touched: `tests/invariants/src/artifact_freshness_contract.rs`, `tests/invariants/src/lib.rs`.
- Removed or changed assertions: none. The only removed test-file lines are two comment lines (row range
  QFX1–QFX5 becomes QFX1–QFX7).
- New escape hatches (`ignore`, disabled `cfg`, `should_panic`, tolerances): none.
- Inline `mod tests` changes: none.
- Added: eight tests for QFX6 and QFX7, as the walkthrough says.

## 3. Deep Reasoning Audit

### Logic & Architecture

- Scenarios on the real script, sensitive diff. Refused as expected: first review only; second review only;
  second section glued to the last line without a newline; a rejection with a space before the colon; a
  lowercase approval. Accepted as expected: both reviews, CRLF line ends, no blank line between sections.
- A rejection quoted inside a sentence does not block; one that starts a line after a dash does, in the `C`,
  `C.UTF-8` and `fr_FR.UTF-8` locales.
- Path matching: mode-only change, deletion, a crate directory replaced by a symbolic link, the gate script
  itself and a new file under `models` all ask for the second review; `crates/pam-extra` does not.
- `--rev HEAD` run from a subdirectory passes with both reviews. Eight parallel `--prepare` runs gave one
  fingerprint, one complete patch and no leftover file.
- Crate classification: each of the 53 crates is in exactly one of the two lists; the array length, 35, is right.
- Figures recomputed: 32 of the last 100 merges touch the list; 16 of the 37 medium audit findings are in it;
  278 confirmed findings. The benchmark percentages match the cited page, with one omitted caveat (section 4).
- The documents agree with the list and with the owner's scope. `ci.yml` is stated as outside it.
- FINDING: `--prepare` gives the second reader the first reader's instruction (MINOR).
- FINDING: the first reader's template line is now refused as written, without a warning (MINOR).

### PAM Concurrency & Deadlines

- No file under `crates/` changes. PASS

### Panic Safety & Fail-Closed

- A `git` stub that fails only for the path check: `--prepare` prints REQUIRED, and the gate refuses an
  ordinary diff that passes with a healthy `git`. An error asks for more review. PASS
- Neither verdict present: the reading function prints nothing and the gate refuses, also under `set -e`. PASS

### Test Integrity & Anti-Weakening

- Each refusal case differs from the accepted report by one defect, and the accepted report is asserted at the
  end of the same test, so the refusals are not trivially true. PASS
- Plausible wrong versions that the tests catch by reading: counting a stale fingerprint, taking the first of two
  fingerprints, accepting trailing text, ignoring deletions, treating a `git` error as an ordinary diff. PASS

### Memory, Bounds & Secrets

- The temporary patch file is created by `mktemp` in the ignored `target/` directory and renamed. No secret is
  handled. PASS

### Supply Chain & Automation

- No dependency, workflow or hook changes. CI and pre-push call the same script with the same arguments, so the
  new rule applies in both. `bash -n` and layer 1 (`scripts/candid_review.sh`) pass; `--help` prints the whole
  header. PASS

### English-Only Policy

- All added text is English. PASS

## 4. Detailed Findings & Action Items

- **[MINOR]** `scripts/candid_subagent.sh:215` — `--prepare` always ends with "Record this fingerprint in
  AI/candid_review_report.md as Reviewed-Diff-Fingerprint", also for the second reader, whom the skill forbids to
  open that file and who needs the other label. A second reader that follows the script overwrites the first
  review and loses its independence. Correction: when the second review is required, also print that the second
  reader writes `Second-Review-Fingerprint` in `target/candid_second_review.md` only.
- **[MINOR]** `.agents/skills/candid-reviewer/SKILL.md:135` — the first reader's template still shows the approval
  followed by "(or ...)" on one line. The gate now refuses that form, and its message says that the report has no
  approval line although one is visible. Only the second reader's template says to keep the verdict alone on its
  line. Correction: add the same sentence to section 5 of the first template.
- **[SUGGESTION]** `AI/DECISIONS.md:351` — the 52.2 % for two GPT-6.2 Sol reads is quoted without the caveat of its
  source: a frozen rule scored a run as zero when it fetched from github.com (36 of 180 Sol plain-read runs), so
  that contrast mixes the second read with the rule. Correction: add half a sentence.
- **[SUGGESTION]** `scripts/candid_subagent.sh:284` — next to an approval, a rejection in other words (`REJECTED`,
  or `CHANGES REQUESTED` with a space) under the same label is ignored and the gate passes. The format does not
  allow these words, and the old script did the same. Correction, if wanted: refuse any line that starts with the
  label and is not the exact approval.
- **[SUGGESTION]** `.agents/skills/dev-workflow/SKILL.md:77` — it advises finishing Phase 6 before the last review
  round, while `.agents/skills/traceability-agent/SKILL.md:5` says to start Phase 6 after the approval. Correction:
  align the second file when it is next edited.

## 5. Final Verdict

**VERDICT: APPROVED**

## 6. Second Independent Review

- **Second-Review-Fingerprint**: `9b5949d355d00d7a85b932e30110d160c0f96afe5a129d6b4b549f530b00a22e`

The reader did not open the first report or any earlier round. The whole patch (814 lines) was read with its
surrounding code, and the real script was run in throwaway repositories.

### Scenarios attempted

- **Logic, path matching**: mode-only change, untracked symbolic link, a directory replaced by a file and a
  move out of `crates/pam` all ask for the second review; a sibling with the same prefix (`crates/pamx`) does
  not. Running from a subdirectory gives the same answer. PASS.
- **Logic, report reading**: one review only, a table rejection, an indented rejection, an approval in
  backticks and a report glued without a newline all fail closed; CRLF and invalid UTF-8 around two valid
  sections pass. A rejection in a ticked task-list item is not seen (first suggestion below).
- **Compatibility**: the last 60 reports on `main` all use the one form that the stricter patterns accept.
- **Fail-closed**: a git error in the path check asks for more review; an error in the fingerprint diff aborts.
- **PAM deadlines, panic safety, secrets**: no production Rust code changes, no new log of sensitive data.
- **Test integrity**: the mechanical listing shows no removed or changed assertion and no new escape hatch.
  The 16 tests of `artifact_freshness_contract`, 8 of them new, pass from the already built test binary. No
  cargo command was run by this reader, so clippy and the full workspace gate are not covered here.
- **Automation**: `--prepare` twice at the same time leaves one complete patch; pre-push and CI call the
  script with unchanged arguments; layer 1 passes. ShellCheck is not installed here and was not run.
- **Facts in the documents**: recomputed 32 of 100 merges, 16 of the 37 medium audit findings, 278 confirmed
  findings, 22 of 22 paths pinned, 35 ordinary crates; the benchmark figures match the published page. "About
  twice the cost" of the wider list was not verified, because its exact paths are not recorded.
- **Documents against the list**: no statement found that contradicts `SENSITIVE_PATHS`.
- **English-only policy**: PASS.

### Findings

- **[SUGGESTION]** `scripts/candid_subagent.sh:284` — a rejection written as a ticked task-list item
  (`- [x]` before the verdict) next to an approval passes the gate, because the `x` is alphanumeric, while the
  comment says that a rejection in a list item counts. No documented report form produces it. Correction:
  accept an optional `[x]` in the prefix, or narrow the comment.
- **[SUGGESTION]** `scripts/candid_subagent.sh:215` — `--prepare` tells every reader to record the fingerprint
  in `AI/candid_review_report.md`, the file that the second reader must not open. Correction: when the second
  review is required, also print the `Second-Review-Fingerprint` line and `target/candid_second_review.md`.

No CRITICAL, MAJOR or MINOR finding.

**SECOND_VERDICT: APPROVED**
