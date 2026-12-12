//! CI wall time (GitHub #789, ADR 2026-12-12 "CI Wall Time", matrix CIW1, CIW-S1, CIW-S2).
//!
//! - CIW1: the `system-onnxruntime` job (and the release dry run it carries) runs on push to
//!   `main` and on manual dispatch only; it stays required on `main` through `ci-success-main`,
//!   the header and the documentation say so, and the ADR records why it left pull requests.
//! - CIW-S1: no workflow writes a cache outside `main`. Every `actions/cache/save` step, every
//!   BuildKit `cache-to:` and every `Swatinem/rust-cache` step is guarded by
//!   `github.ref == 'refs/heads/main'`, and the save-by-default `actions/cache@` action is not
//!   used at all, so a pull request can never poison a cache that `main` later restores.
//! - CIW-S2: no GitHub runtime token, cache service URL, `GITHUB_TOKEN` or secret is named in
//!   `ci.yml` or in the Docker and distribution harnesses, so none can be handed to a container.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contract tests utilize direct assertions, panics, and indexing"
)]

use std::fs;
use std::path::{Path, PathBuf};

const CI: &str = ".github/workflows/ci.yml";
const MAIN_GUARD: &str = "github.ref == 'refs/heads/main'";
const SORT_JOB: &str = "system-onnxruntime";
const SORT_IF: &str = "if: github.event_name == 'push' || github.event_name == 'workflow_dispatch'";
const ADR_TITLE: &str = "CI Wall Time";

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    fs::read_to_string(workspace_root().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

/// Lines of one CI job (from `  <name>:` to the next section comment).
fn ci_job<'a>(ci: &'a str, name: &str) -> &'a str {
    let start = ci
        .find(&format!("\n  {name}:"))
        .unwrap_or_else(|| panic!("ci.yml must define the {name} job"));
    let job = &ci[start + 1..];
    let end = job.find("\n  # ----").unwrap_or(job.len());
    &job[..end]
}

/// Every workflow file as `(relative path, text)`.
fn workflows() -> Vec<(String, String)> {
    let dir = workspace_root().join(".github/workflows");
    let mut out: Vec<(String, String)> = fs::read_dir(&dir)
        .expect("read .github/workflows")
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e == "yml" || e == "yaml")
        })
        .map(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).expect("utf-8 name");
            let rel = format!(".github/workflows/{name}");
            let text = fs::read_to_string(&p).expect("read workflow");
            (rel, text)
        })
        .collect();
    out.sort();
    out
}

/// The step that contains line `idx`: from its `- name:` / `- uses:` line up to the next step.
fn step_of(lines: &[&str], idx: usize) -> String {
    let is_step_start = |l: &str| {
        let t = l.trim_start();
        t.starts_with("- name:") || t.starts_with("- uses:") || t.starts_with("- run:")
    };
    let start = (0..=idx)
        .rev()
        .find(|&i| is_step_start(lines[i]))
        .unwrap_or(idx);
    let end = (idx + 1..lines.len())
        .find(|&i| {
            is_step_start(lines[i]) || {
                let t = lines[i].trim_start();
                // A new job or a top-level key ends the step too.
                let indent = lines[i].len() - t.len();
                !t.is_empty() && indent <= 2
            }
        })
        .unwrap_or(lines.len());
    lines[start..end].join("\n")
}

/// A step `if:` that restricts the step to `main`: a conjunction (`&&` only) that contains the
/// main guard as one of its terms, with no `||` and no `always()` that could widen it, so a pull
/// request can never satisfy it.
fn is_main_only_condition(line: &str) -> bool {
    let Some(cond) = line.trim().strip_prefix("if:") else {
        return false;
    };
    let cond = cond.trim();
    let cond = cond
        .strip_prefix("${{")
        .and_then(|c| c.strip_suffix("}}"))
        .unwrap_or(cond)
        .trim();
    !cond.contains("||")
        && !cond.contains("always()")
        && cond.split("&&").any(|term| term.trim() == MAIN_GUARD)
}

fn is_comment(line: &str) -> bool {
    line.trim_start().starts_with('#')
}

/// CIW1: the system ONNX Runtime job leaves pull requests, stays required on `main`, and the
/// header, the documentation and the ADR say so.
#[test]
fn test_ciw1_system_onnxruntime_runs_on_main_and_dispatch_only() {
    let ci = read(CI);
    let job = ci_job(&ci, SORT_JOB);
    assert!(job.contains(SORT_IF), "{SORT_JOB} trigger:\n{job}");
    assert!(
        !job.contains("pull_request"),
        "{SORT_JOB} must not run on pull requests:\n{job}"
    );
    // The release dry run still runs in that job only, so it leaves pull requests with it.
    assert!(job.contains("run: ./tests/docker/release_dry_run_test.sh"));
    // Still required on main.
    let main_gate = ci_job(&ci, "ci-success-main");
    assert!(main_gate.contains("needs: [ci-success, system-onnxruntime]"));
    // The PR-time aggregate is unchanged: the job never was one of its dependencies.
    let needs = ci_job(&ci, "ci-success")
        .lines()
        .find(|l| l.trim_start().starts_with("needs:"))
        .expect("ci-success needs");
    assert!(!needs.contains(SORT_JOB), "{needs}");

    let header = &ci[..ci.find("\njobs:").expect("jobs")];
    assert!(
        header.contains("push to main and manual dispatch only") && header.contains("GitHub #789"),
        "the ci.yml header states the new trigger of {SORT_JOB} (GitHub #789)"
    );

    let doc = read("Docs/CI_CD_AND_SECURITY.md");
    for needle in [
        "GitHub #789",
        "push to `main` and manual dispatch only",
        "gh workflow run ci.yml --ref",
    ] {
        assert!(
            doc.contains(needle),
            "Docs/CI_CD_AND_SECURITY.md must mention `{needle}`"
        );
    }
    let releasing = read("Docs/RELEASING.md");
    for needle in [
        "push to `main` and on manual dispatch only",
        "GitHub #789",
        "gh workflow run ci.yml --ref",
    ] {
        assert!(
            releasing.contains(needle),
            "Docs/RELEASING.md must state the dry run trigger: `{needle}`"
        );
    }
    assert!(
        !releasing.contains("advisory on\npull requests")
            && !releasing.contains("advisory on pull requests"),
        "Docs/RELEASING.md must not call the dry run advisory on pull requests"
    );

    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .lines()
        .find(|l| l.contains(ADR_TITLE) && l.contains("#789"))
        .expect("ADR \"CI Wall Time\" (GitHub #789)");
    for needle in [
        "Distribution Builds: System ONNX Runtime",
        "Release Dry Run Publishes Nothing",
        "ci-success-main",
        "workflow_dispatch",
        "Deferred",
    ] {
        assert!(adr.contains(needle), "the ADR must mention `{needle}`");
    }
}

/// CIW-S1: no workflow writes a cache outside `main`.
#[test]
fn test_ciw_s1_every_cache_write_is_main_only() {
    let mut writers = 0;
    let mut offenders = Vec::new();
    for (rel, text) in workflows() {
        let lines: Vec<&str> = text.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            if is_comment(line) {
                continue;
            }
            let t = line.trim();
            let at = format!("{rel}:{}: {t}", i + 1);
            if t.contains("actions/cache@") {
                offenders.push(format!(
                    "{at} (actions/cache saves by default: use cache/restore + a main-only cache/save)"
                ));
            }
            if t.contains("actions/cache/save@") {
                writers += 1;
                let step = step_of(&lines, i);
                if !step
                    .lines()
                    .any(|l| !is_comment(l) && is_main_only_condition(l))
                {
                    offenders.push(format!(
                        "{at} (save step without a main-only `if:`: a conjunction with \
                         `{MAIN_GUARD}`, no `||`, no `always()`)"
                    ));
                }
            }
            if t.starts_with("cache-to:") {
                writers += 1;
                let value = t.trim_start_matches("cache-to:").trim();
                let guarded = value.starts_with(&format!("${{{{ {MAIN_GUARD} && '"))
                    && value.ends_with("|| '' }}");
                if !guarded {
                    offenders.push(format!(
                        "{at} (cache-to must be `${{{{ {MAIN_GUARD} && '…' || '' }}}}`)"
                    ));
                }
            }
            if t.contains("Swatinem/rust-cache@") {
                writers += 1;
                let step = step_of(&lines, i);
                let expected = format!("save-if: ${{{{ {MAIN_GUARD} }}}}");
                if !step.lines().any(|l| l.trim() == expected) {
                    offenders.push(format!("{at} (rust-cache without `{expected}`)"));
                }
            }
        }
    }
    assert!(
        writers >= 5,
        "the scan must see the existing cache writers of ci.yml (found {writers})"
    );
    assert!(
        offenders.is_empty(),
        "every cache write must be main-only (no cache poisoning from pull requests):\n{}",
        offenders.join("\n")
    );
}

/// The main-only condition of CIW-S1 is strict: a widening `||` or `always()` is refused.
#[test]
fn test_ciw_s1_main_only_condition_is_strict() {
    for accepted in [
        "if: github.ref == 'refs/heads/main'",
        "if: github.ref == 'refs/heads/main' && steps.ort-cache.outputs.cache-hit != 'true'",
        "        if: ${{ github.ref == 'refs/heads/main' && success() }}",
    ] {
        assert!(is_main_only_condition(accepted), "accepted: {accepted}");
    }
    for rejected in [
        "if: always() || github.ref == 'refs/heads/main'",
        "if: github.ref == 'refs/heads/main' || github.event_name == 'pull_request'",
        "if: always() && github.ref == 'refs/heads/main'",
        "if: github.ref != 'refs/heads/main'",
        "if: github.ref == 'refs/heads/main-old' && true",
        "if: success()",
        "run: echo github.ref == 'refs/heads/main'",
    ] {
        assert!(!is_main_only_condition(rejected), "rejected: {rejected}");
    }
}

/// The step scanner of CIW-S1 sees a guard only inside its own step.
#[test]
fn test_ciw_s1_step_scanner_is_bounded_to_one_step() {
    let text = "jobs:\n  a:\n    steps:\n      - name: Restore\n        if: github.ref == 'refs/heads/main'\n        uses: actions/cache/restore@x\n      - name: Save\n        uses: actions/cache/save@x\n  b:\n    steps:\n      - name: Other\n        if: github.ref == 'refs/heads/main'\n        run: true\n";
    let lines: Vec<&str> = text.lines().collect();
    let save = lines
        .iter()
        .position(|l| l.contains("actions/cache/save@"))
        .unwrap();
    let step = step_of(&lines, save);
    assert!(step.contains("- name: Save"), "{step}");
    assert!(
        !step.contains(MAIN_GUARD),
        "the guard of the previous or next step must not count:\n{step}"
    );
}

/// CIW-S2: no runtime token, cache service URL, `GITHUB_TOKEN` or secret in `ci.yml` or the
/// Docker and distribution harnesses.
#[test]
fn test_ciw_s2_no_runtime_token_or_secret_reaches_a_container() {
    const FORBIDDEN: &[&str] = &[
        "ACTIONS_RUNTIME_TOKEN",
        "ACTIONS_RUNTIME_URL",
        "ACTIONS_CACHE_URL",
        "ACTIONS_RESULTS_URL",
        "ACTIONS_ID_TOKEN_REQUEST",
        "GITHUB_TOKEN",
        "GH_TOKEN",
        "github.token",
        "secrets.",
        "SCCACHE_GHA",
        "ghaction-github-runtime",
    ];
    let mut files = vec![(CI.to_string(), read(CI))];
    for dir in ["tests/docker", "tests/distro"] {
        let mut entries: Vec<PathBuf> = fs::read_dir(workspace_root().join(dir))
            .unwrap_or_else(|e| panic!("read_dir {dir}: {e}"))
            .flatten()
            .map(|e| e.path())
            .collect();
        entries.sort();
        for path in entries {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name.ends_with(".sh") || name.starts_with("Dockerfile") {
                let rel = format!("{dir}/{name}");
                files.push((rel.clone(), read(&rel)));
            }
        }
    }
    assert!(files.len() > 10, "scanned {} files", files.len());
    let mut hits = Vec::new();
    for (rel, text) in &files {
        for (n, line) in text.lines().enumerate() {
            for needle in FORBIDDEN {
                if line.contains(needle) {
                    hits.push(format!("{rel}:{}: {}", n + 1, line.trim()));
                }
            }
        }
    }
    assert!(
        hits.is_empty(),
        "no runtime token, cache service URL or secret may be named where it could reach a \
         container:\n{}",
        hits.join("\n")
    );
}
