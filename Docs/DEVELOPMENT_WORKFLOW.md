# Development Workflow, Branching Strategy, and Pull Requests

> Project: `soos`  
> Audience: Human Contributors & AI Agents  

---

## 1. Cardinal Rule: Never Commit Directly to `main`

The `main` branch is protected. All development (new features, bug fixes, tests, tooling, documentation) must strictly occur on a dedicated topic branch before being merged via a Pull Request. Direct commits to `main` are physically prevented by git hooks.

---

## 2. Topic Branch Naming Conventions

| Prefix | Usage | Examples |
|---|---|---|
| `feat/<name>` | New system feature, crate, or major enhancement | `feat/policy-crate`, `feat/daemon-skeleton` |
| `fix/<name>` | Bug fix, security patch, or behavioral correction | `fix/pam-timeout-fallback`, `fix/zeroize-leak` |
| `test/<name>` | Test suite additions, fuzzing harness, or fixtures | `test/fuzz-codec-v1`, `test/docker-pamtester` |
| `chore/<name>` | Maintenance, tooling, CI/CD, documentation, deps | `chore/cargo-deny-rules`, `chore/commit-convention` |

No other prefix is allowed: Conventional Commit types such as `refactor` or `docs` are commit types, not
branch prefixes. `python3 scripts/sync_issue.py --check` rejects a `BRANCH_TO_ISSUE` entry with any
other prefix; the five merged historical `refactor/*` and `docs/*` branches are kept as the frozen
`LEGACY_BRANCHES` set (ADR 2026-09-30 "Branch Prefixes and Root-Level Scratch Files").

---

## 3. Mandatory Context Ingestion (AI/ and Docs/ Mandate)

Before designing or implementing any code, contributors and AI agents **MUST** ingest the complete architectural and security context:
- `AI/ARCHITECTURE.md` — Master system architecture, threat model, security invariants
- `AI/DECISIONS.md` — ADR register preventing architectural hallucinations
- `AI/BACKLOG.md` — Complete development backlog, sub-issues, and acceptance criteria
- `AI/VERIFICATION_MATRIX.md` — Formal component verification matrix
- `Docs/SECURITY_AND_QUALITY_GUIDELINES.md` — Compiler profiles, workspace lints, PAM constraints
- `Docs/COMMIT_CONVENTION.md` — Conventional Commits 1.0.0 specification
- `Docs/IPC_PROTOCOL.md` — IPC framing and codec constraints

---

## 4. Strict Test Integrity Invariant (Zero Test Weakening)

> [!CAUTION]
> **TESTS ARE CONTRACTUAL SPECIFICATIONS**:
> Under **NO circumstances** is an AI agent or contributor permitted to modify, weaken, delete, or bypass an existing test to make it pass with broken or incomplete production code.
> 
> - If a test fails: **The engineer or AI must persevere, debug, and fix the production implementation** until it satisfies the test contract.
> - Weakening tests to make them artificially green is considered an architectural invariant violation.

### 4.1 Timing-Sensitive Tests: No Fixed Sleep Before an Assertion

A fixed `thread::sleep` (or a tight poll bound) that guesses how long a background thread needs
before an assertion fails on a loaded host or a busy CI runner (GitHub #280).

- **Positive state** (camera ready, frame published, worker output present): poll the observable
  condition with a bounded helper such as `wait_until(SETTLE_TIMEOUT, || condition)` from the
  crate's `tests/common/mod.rs` (`SETTLE_TIMEOUT` = 5 s), then keep the original assertion
  unchanged. The poll returns as soon as the condition holds; a condition that never becomes true
  still fails the assertion after the bound.
- **Negative state** (camera NOT ready after an injected error): keep a short minimum dwell so that
  an implementation ignoring the fault would have time to misbehave, then poll for the expected
  state with the same bounded helper, then assert. A faulty implementation keeps the wrong state
  and fails after the bound; a correct one is never failed by scheduling delay.
- A sleep that only establishes a **lower bound** of elapsed time (for example "let the idle
  timeout expire") is allowed.
- Wall-clock latency assertions (benchmarks, "drop completes within N ms", idle windows of tens of
  milliseconds) cannot be fixed by polling. Their threshold, tolerance or gating is an assertion
  change and requires explicit user approval; propose it, never apply it silently.
- Migrating an existing test from a sleep to a bounded poll is a setup-only change: every
  assertion, threshold and tolerance stays identical, and each migrated test is listed in the PR
  and in the walkthrough.

### 4.2 32-bit Type Check (i686 / armv7)

Code selected by `#[cfg(target_arch = "x86")]` / `"arm"` (for example the `SYS_setresuid32`
branch of `crates/daemon/tests/pcx_wire_routing_tests.rs`) and every `libc::timespec` conversion
(`time_t` and `c_long` are 32-bit there) are only type-checked by a 32-bit target. No native
linker is needed for a `cargo check`, but the 32-bit libc headers are: `v4l2-sys-mit` (a build
dependency of `v4l`) runs bindgen (libclang) on `<linux/videodev2.h>` for the target. Install
`gcc-multilib` on Debian/Ubuntu or `lib32-glibc` on Arch. `ORT_SKIP_DOWNLOAD=1` stops the `ort-sys` build script
from looking for prebuilt ONNX Runtime binaries, which do not exist for these targets (nothing is
linked by `cargo check`):

```bash
rustup target add i686-unknown-linux-gnu armv7-unknown-linux-gnueabihf
ORT_SKIP_DOWNLOAD=1 cargo check --locked --workspace --all-targets --all-features --target i686-unknown-linux-gnu
ORT_SKIP_DOWNLOAD=1 cargo check --locked --tests --target armv7-unknown-linux-gnueabihf -p soos-daemon --test pcx_wire_routing_tests
```

CI runs the i686 workspace check on every PR in the Clippy job (step "32-bit type check
(i686)", pinned by `config_open_diagnostics_contract::test_cdf_ci_type_checks_a_32_bit_target`);
the armv7 PCX check stays manual. `timespec` and `stat` time fields are converted with
`u64::try_from` from `libc::time_t`, never `cast_unsigned` or an `i64` parameter (invariant
`config_open_diagnostics_contract::test_cdf_timespec_fields_are_not_cast_unsigned`).

These checks cover type-checking only. The crates that link ONNX Runtime (`soos-daemon`,
`soos-enrollment-cli`, and everything that depends on `soos-inference-ort`) type-check for i686
and armv7 only with `ORT_SKIP_DOWNLOAD=1`; they cannot be linked or run there because no prebuilt
ONNX Runtime binaries exist for those targets. 32-bit hosts are not a supported runtime target
(GitHub #318).

---

## 5. Multi-Agent TDD Development Cycle (Phases 0 through 5)

### Agent Role Skills

The role definitions for each phase (`architect-agent`, `tester-agent`, `auditor-agent`, `developer-agent`, `candid-reviewer`, `plan-evaluator`, `traceability-agent`, and the `dev-workflow` orchestrator) live in `.agents/skills/<name>/SKILL.md`. The symbolic link `.claude/skills -> ../.agents/skills` exposes the same files to Claude Code as project skills, so both agent toolchains share a single source of truth. Edit skills only under `.agents/skills/`.


```
┌─────────────────────────────────────────────────────────────┐
│ Phase 0: Branch Creation                                    │
│ git checkout -b feat/<name>                                 │
└──────────────────────────────┬──────────────────────────────┘
                               │
                               ▼
┌─────────────────────────────────────────────────────────────┐
│ Phase 1: Architect (Specification & Invariant Audit)        │
│ - Design structs, enums, traits, bounded types              │
│ - Verify alignment with AI/ARCHITECTURE.md invariants       │
└──────────────────────────────┬──────────────────────────────┘
                               │
                               ▼
┌─────────────────────────────────────────────────────────────┐
│ Phase 2: Tester (TDD Red Phase)                             │
│ - Author unit and property tests BEFORE production code     │
│ - Tests MUST fail initially (red phase)                     │
│ - PAM_IGNORE fallback test mandatory for all PAM paths      │
└──────────────────────────────┬──────────────────────────────┘
                               │
                               ▼
┌─────────────────────────────────────────────────────────────┐
│ Phase 3: Auditor (Static Security Audit)                    │
│ - Verify zero unwrap() or expect() in PAM pathways          │
│ - Enforce #![forbid(unsafe_code)] in business crates        │
│ - Check zero sensitive data leaked in logs or IPC structs   │
│ - Verify no stdout/stderr prints (println!/dbg!) in PAM     │
└──────────────────────────────┬──────────────────────────────┘
                               │
                               ▼
┌─────────────────────────────────────────────────────────────┐
│ Phase 4: Developer (TDD Green Phase)                        │
│ - Write minimal production code satisfying test suite       │
│ - ZERO test modifications allowed (persevere on prod code)  │
│ - Format and lint: cargo fmt, cargo clippy -D warnings      │
│ - Update AI/VERIFICATION_MATRIX.md criteria                 │
└──────────────────────────────┬──────────────────────────────┘
                               │
                               ▼
┌─────────────────────────────────────────────────────────────┐
│ Phase 5: Post-Implementation, Docs & Autonomous PR Loop     │
│ 1. Update technical documentation in Docs/                  │
│ 2. Author sequential walkthrough in AI/walkthroughs/NN_*.md │
│ 3. Execute autonomous pipeline: ./save.sh --auto-merge      │
│    - Quality gates (fmt, clippy, test, deny)                │
│    - Candid pre-push review (scripts/candid_review.sh)      │
│    - Push to origin and open Pull Request                   │
│    - Monitor CI checks (Quality, Security, PAM Docker)      │
│    - Streamlined auto-merge to main upon green CI           │
└─────────────────────────────────────────────────────────────┘
```

---

## 6. Conventional Commits Standard

All commit messages must strictly conform to the [Conventional Commits 1.0.0](COMMIT_CONVENTION.md) specification:
- Format: `<type>(<scope>): <subject>`
- Subject must be imperative, lowercase, under 72 characters, without trailing period.
- Always written in English.
- Validated automatically by `.githooks/commit-msg`.

---

## 7. Autonomous PR Loop & Streamlined Auto-Merge

For maintainers and their agents only (it needs write access; external contributors and their agents follow
[`CONTRIBUTING.md`](../CONTRIBUTING.md)):

```bash
# Autonomous loop: validation, candid review, push, PR, CI monitoring, and auto-merge:
./save.sh --auto-merge

# Or invoke the orchestration script directly:
./scripts/pr_loop.sh "feat(policy): implement authorization engine"
```

### Execution Steps in the Autonomous Loop:
1. **Local Quality Gates**: Executes `cargo fmt`, `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`, `cargo test --locked --workspace --all-targets --all-features` (including architectural invariants), and `cargo deny --locked check` — the CI commands (CI runs the same test selection with `cargo nextest run`, plus `cargo test --doc`, GitHub #789).
2. **Dual-Layer Candid Review**: `./scripts/candid_subagent.sh` runs the deterministic invariant audit (`scripts/candid_review.sh`: panic safety, `#![forbid(unsafe_code)]`, forbidden dependencies, shell syntax, output isolation, English policy) and verifies that `AI/candid_review_report.md` is `VERDICT: APPROVED` **and** bound to the current diff fingerprint (`--prepare` prints it for the reviewer). A stale or template report is rejected. A diff that touches a security-sensitive path also needs a second independent review of the same fingerprint (`Docs/CI_CD_AND_SECURITY.md` §5).
3. **Git Guardrails**: pre-commit refuses `main` and scans staged changes for secrets; commit-msg validates Conventional Commits; pre-push refuses pushes to (and deletion of) `main`, scans every unpushed commit and re-verifies the review fingerprint.
4. **Push & Pull Request**: Pushes the branch to GitHub and opens a Pull Request if not already created.
5. **CI Monitoring**: Waits until the PR head is the pushed commit and CI has started on it, then watches all GitHub Actions jobs (`lint`, `clippy`, `test`, `security`, `pam-integration`, `authselect-profile`, `pam-rollback`, `PR Title`) with fail-fast and a 45-minute ceiling, and finally polls the `CI Success` aggregate of that commit (created only once its dependencies finish) until it completes.
6. **Streamlined Auto-Merge**: Only if `CI Success` concluded `success` **on that exact commit**, the PR is squash-merged with `gh pr merge --squash --match-head-commit <validated sha>` (GitHub refuses the merge if the head moved; `--admin` is never used), and local `main` is fast-forwarded. The loop never stashes: if the working tree is dirty it stays on the topic branch.

---

## 8. Backlog and Issue Traceability (`scripts/sync_issue.py`)

`scripts/sync_issue.py` keeps `AI/BACKLOG.md` checkboxes and the GitHub issue bodies in step.
Its two tables are `BACKLOG_TO_GITHUB` (backlog id → GitHub issue, one distinct GitHub **issue**
per backlog id, never a pull request) and `BRANCH_TO_ISSUE` (topic branch → backlog id; several
branches may deliver the same backlog id).

| Command | Writes `AI/BACKLOG.md` | Calls GitHub | When |
|---|---|---|---|
| `--check` | no | no | offline self-check; run by `save.sh` before staging and by the invariant suite |
| `--subissue N.M [--local-only]` | yes (heading `#N` only) | yes unless `--local-only` | Phase 6, once per delivered sub-issue, **before** the commit |
| `--issue N --complete-all [--local-only]` | yes (heading `#N` only) | yes unless `--local-only` | only when every sub-issue of `#N` is genuinely delivered |
| `--auto --local-only` | no | no | `save.sh` before staging: reports the branch's still-open sub-issues |
| `--auto` | no | yes | after the push (`save.sh --push-pr`, `scripts/pr_loop.sh`): mirrors the committed checkboxes |
| `--print-github-issue` | no | no | prints the branch's GitHub issue number, if any |
| `--print-issue-reference` | no | no | `save.sh --push-pr` and `scripts/pr_loop.sh`: prints `Closes #N` when every sub-issue of the branch's backlog section is checked, otherwise `Refs #N`; nothing without a GitHub issue |

- **Self-check** (`--check`): fails on a duplicated `### Issue #N` heading, a duplicated sub-issue
  id, two backlog ids sharing one GitHub target, or a table entry naming an unknown backlog id.
  Every syncing mode runs it first and refuses to act on inconsistent tables. It is enforced by
  `tests/invariants/src/sync_issue_contract.rs`.
- **Explicit completion**: `--auto` never ticks anything, so a push can no longer report partial
  work as complete. Backlog edits come only from `--subissue` / `--complete-all`, run before
  `save.sh`, so they are part of the committed and pushed diff and the tree is clean after a push.
- **Failures are visible and non-destructive**: every `gh` call has a 30 s timeout; the issue body
  is only PATCHed after a successful read, only checkbox markers change, and the progress comment
  is only posted after a successful PATCH. A failed sync exits with status 2 and prints
  `GitHub sync failed`; `save.sh` and `scripts/pr_loop.sh` print a warning with the re-run command
  and continue (the branch is already pushed). Neither script silences the script with `|| true`.
- **GitHub-only branches**: branches that fix a review finding tracked only as a GitHub issue (no
  backlog id, e.g. the `AI/reviews/FULL_PROJECT_REVIEW_2026-09-29.md` remediation) are
  intentionally **not** registered in `BRANCH_TO_ISSUE`. `--auto` is a visible no-op for them, and
  the commit message names the issue explicitly: `Closes #N` when the change resolves all of it,
  otherwise `Refs #N`. Register a branch only when it
  implements a `### Issue #N` heading of `AI/BACKLOG.md`.

## 9. README Assets (GitHub #381)

README images are generated, never hand-edited (ADR 2026-10-13). After a change to a captured
`soos-gui` screen, run `scripts/capture_readme_assets.sh` and commit the regenerated
`Docs/assets/screenshots/gui-*.png` and `Docs/assets/MANIFEST.toml`; the snapshot test
`crates/gui/tests/readme_snapshots.rs` otherwise fails in CI with that instruction. Regenerating the
images through the script is not test weakening (they are generated data, not assertions). The
optional phone web app captures use `scripts/capture_readme_web.sh` with an installed browser. Details,
budget and formats: [README_ASSETS.md](README_ASSETS.md).

## 10. README Structure (GitHub #408)

The root `README.md` is a product landing page (ADR 2026-10-17 "README Restructure as a Product
Landing Page"). Its level-2 sections keep this order: Why soos, Features, Screenshots, Quick Start,
Upgrade, How it works (with a Mermaid diagram), Security model, Comparison, FAQ, Roadmap,
Documentation, Contributing and security, License. `soos-invariants::readme_contract` (rows
RDM1–RDM8, RDM10–RDM13) checks the order, that every relative link resolves, at most 6 badges and no release
badge while no tag exists, the banned wording (`enterprise-grade`, `military-grade`, `unbreakable`,
`certified`), the security section and the cited comparison; `readme_assets_contract` checks the
images. Rules when editing it:

- Keep the Quick Start, Upgrade and License text that existing contracts pin (installer,
  onboarding, setup, upgrade and licence invariants); verbose parts may move into `<details>`.
- List a feature only once it is merged, with a link to its doc; cite a source for every
  comparison cell and never add accuracy numbers.
- Describe the phone companion defaults as `scripts/setup.sh` writes them: while setup turns
  Funnel, remote unlock and the camera view on, never call them opt-in or off by default; say
  that each is passkey-protected, which ones `soos-gui` can turn off, that a key set to `false` in
  `remote.toml` takes the keys that depend on it along (else `soos-remote` exits 78), and that
  they stay off in a manual install (RDM10 and RDM12 read `tests/fixtures/setup/remote.toml`).
- Never add an image by hand: regenerate the screenshots with
  [`scripts/capture_readme_assets.sh`](../scripts/capture_readme_assets.sh) (section 9) and update the
  source commit the README states for them.

---

## 11. Fast Build and Test Loop

The workspace has 22 members (20 crates under `crates/` with about 278,000 lines of Rust, plus
`tests/invariants` and `tests/fixtures`, about 360,000 lines in all, tests included, 2026-12-10); a
clean full `--release` build takes about 2 minutes since the thin-LTO release profile (GitHub #669)
and a full test build up to 9 minutes on a 16-thread laptop (owner measurements of 2026-12-02). The loop below rebuilds only what an edit touches. The mandatory version for agents is
**Fast Build and Test Loop (MANDATORY)** in [`AGENTS.md`](../AGENTS.md) (ADR 2026-12-02 "Fast
Build and Test Loop and Crate Granularity", GitHub #670).

| Step | Command | When |
|---|---|---|
| Type-check one crate | `cargo check --locked -p <package>` | after each edit |
| Test one crate | `cargo nextest run --locked -p <package> --all-features` (or `cargo test --locked -p <package> --all-features`) | while iterating |
| Narrow to one test target | `cargo test --locked -p <package> --all-features --test <name>` | a failing suite |
| Narrow to one suite of a consolidated target | `cargo test --locked -p soos-remote --all-features --test it -- server_tests::` (each former test file is a module of `tests/it`, GitHub #671; the same for `soos-daemon`, `soos-gui` and `soos-admin-cli`, e.g. `cargo test --locked -p soos-admin-cli --all-features --test it -- gdm_tests::`) | a failing suite of a consolidated crate |
| Full gate (the CI quality jobs) | `cargo fmt --all -- --check`, `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings`, `cargo test --locked --workspace --all-targets --all-features`, `cargo deny --locked check` | once, before the commit (`./save.sh` runs it) |
| Local optimized build | `cargo build --locked --profile release-fast` | performance checks while iterating (never installed or packaged) |
| Release build | `cargo build --release --locked --workspace` | install, packaging, Docker PAM matrix, release-path changes only |

Rules that keep the machine responsive:

- Run **one heavy build at a time**. A `--release` build next to a workspace test build (or two
  worktrees building at once) competes for RAM and swap and makes both slower.
- Never put a short `timeout` around a build: a killed build loses all its work. Run it in the
  background and wait for it.
- A worktree that builds with the same toolchain and flags can reuse the main checkout's cache:
  `CARGO_TARGET_DIR=<checkout>/target`, for check and test builds only: a `--release` build there
  overwrites `<checkout>/target/release`, which `scripts/install.sh` installs from by default.
- To see the critical path of a build, run it with `--timings` and open
  `target/cargo-timings/cargo-timing.html`. A PR that creates or splits a crate states this
  critical path before and after (see Crate Granularity in `AGENTS.md`, GitHub #671).
- Developer-only accelerators are shell environment variables, never in the repository and
  never in `~/.cargo/config.toml`. One-time setup (Arch: `sudo pacman -S mold clang sccache
  cargo-nextest`; other distributions: use the distribution packages where available, otherwise
  `cargo install --locked cargo-nextest`), then in your shell profile:

  ```bash
  export RUSTC_WRAPPER=sccache                                   # compiler cache, shared by worktrees
  export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=clang      # fast linker:
  export RUSTFLAGS="-C link-arg=-fuse-ld=mold"                   #   mold through clang
  ```

  The exact boundary with the build that root installs (what `scripts/setup.sh` strips, what
  `scripts/install.sh --build` keeps, and why these must never go in `~/.cargo/config.toml`) is
  stated once, in **Fast Build and Test Loop (MANDATORY)** of [`AGENTS.md`](../AGENTS.md): read
  it before any release build that will be installed.
- `cargo nextest run` runs every test in its own process across all cores; `.config/nextest.toml`
  keeps the suites CI runs single-threaded in a serial group. It does not run doctests.
  CI runs the test phase with `cargo nextest run` (`cargo nextest run --locked --workspace
  --all-targets --all-features`, GitHub #789) and the doctests with `cargo test --doc`; the
  local full gate (`save.sh`) keeps `cargo test`.
- Measured on the owner's laptop (16 threads, 2026-12-02): a clean `cargo build --release --locked
  --workspace` took 2 min 55 s with `lto = true`, `codegen-units = 1` and 2 min 05 s with
  `lto = "thin"`, `codegen-units = 16` (ADR 2026-12-02 "Release Profile: Thin LTO and Parallel
  Codegen", which also records the rebuild times and binary sizes).
