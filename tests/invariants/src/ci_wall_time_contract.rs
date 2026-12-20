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
//! - CIW3: `package-deploy` restores the registry-dependency outputs of its Docker release target
//!   from one cache entry per registry dependency set (key from the registry entries of
//!   `Cargo.lock` and the `[profile.*]` sections of `Cargo.toml`, not the workspace members),
//!   seeds the named volume through `tests/docker/docker_target_cache.sh` (a miss or a bad
//!   archive builds cold), and only `main` packs and saves it after the package harness.
//! - CIW5: `package-deploy` builds `soos-distro-val-ubuntu` with the BuildKit layer cache
//!   (`type=gha`, written by `main` only) on the host, and `run_distro_validation.sh` skips its
//!   own image build under `SOOS_DISTRO_IMAGE_PREBUILT=1` (the image must then exist).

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
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const CI: &str = ".github/workflows/ci.yml";
const MAIN_GUARD: &str = "github.ref == 'refs/heads/main'";
const SORT_JOB: &str = "system-onnxruntime";
const SORT_IF: &str = "if: github.event_name == 'push' || github.event_name == 'workflow_dispatch'";
const ADR_TITLE: &str = "CI Wall Time";
const PACKAGE_DEPLOY: &str = "package-deploy";
const TARGET_CACHE_SCRIPT: &str = "tests/docker/docker_target_cache.sh";
const DISTRO_RUNNER: &str = "tests/distro/run_distro_validation.sh";
/// The one full-SHA pin of `actions/cache/restore` across the workflows (`crate::action_pin`).
fn cache_restore_pin() -> String {
    crate::action_pin::action_pin("actions/cache/restore")
}
/// The one full-SHA pin of `actions/cache/save` across the workflows (`crate::action_pin`).
fn cache_save_pin() -> String {
    crate::action_pin::action_pin("actions/cache/save")
}
const TARGET_CACHE_PATH: &str = "path: ~/.cache/soos-docker-target";
const TARGET_CACHE_KEY: &str = "key: docker-target-ubuntu-${{ hashFiles('rust-toolchain.toml', \
     'tests/docker/Dockerfile.ubuntu') }}-${{ steps.docker-target-key.outputs.registry }}";
const TARGET_RESTORE_KEYS: &str = "restore-keys: ${{ github.ref != 'refs/heads/main' && \
     format('docker-target-ubuntu-{0}-', hashFiles('rust-toolchain.toml', \
     'tests/docker/Dockerfile.ubuntu')) || '' }}";
const TARGET_WRITE_IF: &str =
    "if: github.ref == 'refs/heads/main' && steps.docker-target-cache.outputs.cache-hit != 'true'";
const TARGET_ARCHIVE: &str =
    "soos-distro-target-ubuntu \"${HOME}/.cache/soos-docker-target/target.tar.zst\"";
const DEPLOY_RUN: &str = "run: ./tests/distro/run_distro_validation.sh ubuntu";
const PACKAGES_RUN: &str = "bash /workspace/tests/docker/test_packages.sh";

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

// ---------------------------------------------------------------------------
// CIW3 / CIW5 — Docker target cache and distribution image layer cache of package-deploy
// ---------------------------------------------------------------------------

fn scratch_dir(tag: &str) -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let dir = workspace_root()
        .join("target")
        .join("ci_wall_time_contract")
        .join(format!(
            "{tag}_{}_{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create scratch dir");
    dir
}

fn write_executable(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    fs::write(path, body).expect("write shim");
    let mut perms = fs::metadata(path).expect("shim metadata").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).expect("chmod shim");
}

/// Byte offset of `needle` in `job`, with a readable failure.
fn at(job: &str, needle: &str) -> usize {
    job.find(needle)
        .unwrap_or_else(|| panic!("{PACKAGE_DEPLOY} must contain `{needle}`:\n{job}"))
}

/// The step of `job` that contains `needle` (from its `- name:` / `- uses:` line to the next).
fn step_with(job: &str, needle: &str) -> String {
    let lines: Vec<&str> = job.lines().collect();
    let idx = lines
        .iter()
        .position(|l| l.contains(needle))
        .unwrap_or_else(|| panic!("{PACKAGE_DEPLOY} must contain `{needle}`"));
    step_of(&lines, idx)
}

/// Shim directory for `tests/docker/docker_target_cache.sh`: `sudo` runs its command as the
/// caller, `docker volume create|inspect|rm` maps each volume onto `<dir>/volumes/<name>`, and
/// every call is logged.
fn target_cache_shims(dir: &Path) -> PathBuf {
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("shim bin");
    let log = dir.join("calls.log");
    let volumes = dir.join("volumes");
    fs::create_dir_all(&volumes).expect("volumes dir");
    write_executable(
        &bin.join("sudo"),
        &format!(
            "#!/bin/bash\necho \"sudo $*\" >> \"{log}\"\nexec \"$@\"\n",
            log = log.display()
        ),
    );
    write_executable(
        &bin.join("docker"),
        &format!(
            r#"#!/bin/bash
echo "docker $*" >> "{log}"
[[ "$1" == volume ]] || exit 97
name="${{@: -1}}"
case "$2" in
    create) mkdir -p "{volumes}/$name"; echo "$name" ;;
    inspect) [[ -d "{volumes}/$name" ]] || exit 1; echo "{volumes}/$name" ;;
    rm) rm -rf "{volumes:?}/$name" ;;
    *) exit 98 ;;
esac
"#,
            log = log.display(),
            volumes = volumes.display()
        ),
    );
    bin
}

fn run_target_cache(dir: &Path, args: &[&str]) -> (Output, String) {
    let bin = target_cache_shims(dir);
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let out = Command::new("bash")
        .arg(workspace_root().join(TARGET_CACHE_SCRIPT))
        .args(args)
        .env("PATH", path)
        .env("SOOS_DOCKER", bin.join("docker"))
        .output()
        .expect("run docker_target_cache.sh");
    let calls = fs::read_to_string(dir.join("calls.log")).unwrap_or_default();
    (out, calls)
}

fn text(out: &Output) -> String {
    format!(
        "status {:?}\nstdout:\n{}\nstderr:\n{}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// A release target with registry and workspace outputs, as the ubuntu container leaves it.
fn fake_release_target(root: &Path) {
    for (rel, body) in [
        ("release/deps/libserde-0123.rlib", "registry"),
        ("release/deps/serde-0123.d", "registry"),
        ("release/deps/libsoos_protocol-4567.rlib", "workspace"),
        ("release/deps/libpam_soos-89ab.so", "workspace"),
        ("release/.fingerprint/serde-0123/lib-serde", "fp"),
        (
            "release/.fingerprint/soos-daemon-cdef/bin-soos-daemon",
            "fp",
        ),
        ("release/build/ort-sys-1111/out/marker", "build"),
        ("release/build/soos-gui-2222/out/marker", "build"),
        ("release/soos-daemon", "final binary"),
        ("release/libpam_soos.so", "final library"),
        ("packages/soos_1.0.0_amd64.deb", "package"),
    ] {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, body).expect("write fake output");
    }
}

fn archive_members(archive: &Path) -> Vec<String> {
    let out = Command::new("tar")
        .arg("--zstd")
        .arg("-tf")
        .arg(archive)
        .output()
        .expect("list archive");
    assert!(
        out.status.success(),
        "list {}: {}",
        archive.display(),
        text(&out)
    );
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

/// CIW3: the job computes the registry key, restores the cache, seeds the volume before the
/// deployment, and only `main` packs and saves it after the package harness.
#[test]
fn test_ciw3_package_deploy_restores_and_main_saves_the_docker_target() {
    let ci = read(CI);
    let job = ci_job(&ci, PACKAGE_DEPLOY);

    let key_step = at(
        job,
        "run: |\n          registry=\"$(./tests/docker/docker_target_cache.sh key .)\"\n          echo \"registry=${registry}\" >> \"$GITHUB_OUTPUT\"",
    );
    assert!(job.contains("id: docker-target-key"));
    let restore_step = step_with(job, "id: docker-target-cache");
    let restore_pin = cache_restore_pin();
    for needle in [
        restore_pin.as_str(),
        TARGET_CACHE_PATH,
        TARGET_CACHE_KEY,
        TARGET_RESTORE_KEYS,
    ] {
        assert!(
            restore_step.contains(needle),
            "restore step must contain `{needle}`:\n{restore_step}"
        );
    }
    let restore = at(job, "id: docker-target-cache");
    let seed = at(
        job,
        &format!("run: ./tests/docker/docker_target_cache.sh seed {TARGET_ARCHIVE}"),
    );
    let deploy = at(job, DEPLOY_RUN);
    let packages = at(job, PACKAGES_RUN);
    let pack_line = format!("run: ./tests/docker/docker_target_cache.sh pack {TARGET_ARCHIVE}");
    let pack = at(job, &pack_line);
    let save_step = step_with(job, "- name: Save the Docker release target cache");
    let save = at(job, "- name: Save the Docker release target cache");
    assert!(
        key_step < restore && restore < seed && seed < deploy && deploy < packages,
        "key → restore → seed → deploy → package harness"
    );
    assert!(
        packages < pack && pack < save,
        "the pack and save steps come after the package harness"
    );

    // Main only, strictly: the exact `&&` condition on both write steps.
    let pack_step = step_with(job, &pack_line);
    for step in [&pack_step, &save_step] {
        assert!(
            step.lines().any(|l| l.trim() == TARGET_WRITE_IF),
            "only main writes the Docker target cache:\n{step}"
        );
    }
    let save_pin = cache_save_pin();
    for needle in [save_pin.as_str(), TARGET_CACHE_PATH, TARGET_CACHE_KEY] {
        assert!(
            save_step.contains(needle),
            "save step must contain `{needle}`:\n{save_step}"
        );
    }
    assert!(
        !save_step.contains("restore-keys"),
        "only the restore has a prefix fallback"
    );
    assert_eq!(
        job.matches(TARGET_CACHE_PATH).count(),
        2,
        "restore + save path"
    );
    assert_eq!(
        job.matches(TARGET_CACHE_KEY).count(),
        2,
        "restore + save key"
    );

    // Fail closed and no new workspace mount: the cache steps never bind-mount the checkout.
    for step in [
        step_with(job, "docker_target_cache.sh seed"),
        pack_step.clone(),
    ] {
        assert!(!step.contains(":/workspace"), "{step}");
        assert!(!step.contains("|| true") && !step.contains("continue-on-error"));
    }
    assert!(!job.contains("continue-on-error"));
    assert!(!job.contains("${{ github.event"));
}

/// CIW3: the key digests the registry entries of `Cargo.lock` and the `[profile.*]` sections of
/// `Cargo.toml`; a new or bumped workspace member, or another `Cargo.toml` section, keeps it.
#[test]
fn test_ciw3_registry_key_tracks_registry_dependencies_and_profiles_only() {
    const LOCK: &str = "# This file is automatically @generated by Cargo.\nversion = 4\n\n\
[[package]]\nname = \"serde\"\nversion = \"1.0.200\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\nchecksum = \"aaaa\"\ndependencies = [\n \"serde_derive\",\n]\n\n\
[[package]]\nname = \"soos-protocol\"\nversion = \"0.1.0\"\ndependencies = [\n \"serde\",\n]\n";
    const TOML: &str = "[workspace]\nmembers = [\"crates/protocol\"]\n\n\
[profile.release]\nopt-level = 3\nlto = \"thin\"\n\n[profile.dev]\noverflow-checks = true\n\n\
[workspace.dependencies]\nserde = \"1\"\n";
    let key = |tag: &str, lock: &str, toml: &str| -> String {
        let dir = scratch_dir(tag);
        fs::write(dir.join("Cargo.lock"), lock).unwrap();
        fs::write(dir.join("Cargo.toml"), toml).unwrap();
        let (out, _) = run_target_cache(&dir, &["key", dir.to_str().unwrap()]);
        assert!(out.status.success(), "{tag}: {}", text(&out));
        let digest = String::from_utf8_lossy(&out.stdout).trim().to_string();
        assert!(
            digest.len() == 64 && digest.chars().all(|c| c.is_ascii_hexdigit()),
            "{tag}: a SHA-256 hex digest, got {digest:?}"
        );
        let _ = fs::remove_dir_all(&dir);
        digest
    };
    let base = key("base", LOCK, TOML);
    assert_eq!(base, key("again", LOCK, TOML), "deterministic");

    let new_member = format!(
        "{LOCK}\n[[package]]\nname = \"soos-new-crate\"\nversion = \"0.1.0\"\ndependencies = [\n \"serde\",\n]\n"
    );
    assert_eq!(
        base,
        key("member", &new_member, TOML),
        "a new workspace member"
    );
    let bumped_member = LOCK.replace(
        "name = \"soos-protocol\"\nversion = \"0.1.0\"",
        "name = \"soos-protocol\"\nversion = \"0.2.0\"",
    );
    assert_eq!(
        base,
        key("bump", &bumped_member, TOML),
        "a workspace version bump"
    );
    let members = TOML.replace(
        "members = [\"crates/protocol\"]",
        "members = [\"crates/*\"]",
    );
    assert_eq!(base, key("members", LOCK, &members), "the members list");
    let commented = TOML.replace("opt-level = 3\n", "# a note\nopt-level = 3\n");
    assert_eq!(base, key("comment", LOCK, &commented), "a profile comment");

    let registry_bump = LOCK.replace("1.0.200", "1.0.201");
    assert_ne!(
        base,
        key("registry", &registry_bump, TOML),
        "a registry bump"
    );
    let checksum = LOCK.replace("checksum = \"aaaa\"", "checksum = \"bbbb\"");
    assert_ne!(
        base,
        key("checksum", &checksum, TOML),
        "a registry checksum"
    );
    let profile = TOML.replace("lto = \"thin\"", "lto = \"fat\"");
    assert_ne!(
        base,
        key("profile", LOCK, &profile),
        "a release profile change"
    );
    let added = format!(
        "{LOCK}\n[[package]]\nname = \"zstd\"\nversion = \"0.13.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\nchecksum = \"cccc\"\n"
    );
    assert_ne!(
        base,
        key("added", &added, TOML),
        "a new registry dependency"
    );

    let empty = scratch_dir("nolock");
    let (out, _) = run_target_cache(&empty, &["key", empty.to_str().unwrap()]);
    assert!(!out.status.success(), "a missing Cargo.lock is an error");
    let _ = fs::remove_dir_all(&empty);
}

/// CIW3: `pack` archives only the registry-dependency outputs (`release/deps`, `.fingerprint`,
/// `build`, without any workspace `*soos*` output, final binary or package), compressed, and
/// hands the archive to the runner user; a volume without a release build is an error.
#[test]
fn test_ciw3_pack_keeps_only_registry_dependency_outputs() {
    let dir = scratch_dir("pack");
    let (out, _) = run_target_cache(&dir, &["volume-placeholder"]);
    assert!(!out.status.success(), "an unknown subcommand is an error");
    let volume = dir.join("volumes/soos-distro-target-ubuntu");
    fake_release_target(&volume);
    let archive = dir.join("cache/target.tar.zst");
    let (out, calls) = run_target_cache(
        &dir,
        &[
            "pack",
            "soos-distro-target-ubuntu",
            archive.to_str().unwrap(),
        ],
    );
    assert!(out.status.success(), "{}", text(&out));
    assert!(
        calls.contains("sudo tar"),
        "the root-owned volume is read with sudo:\n{calls}"
    );
    assert!(
        calls.contains("sudo chown"),
        "the archive goes back to the runner:\n{calls}"
    );
    let members = archive_members(&archive);
    for kept in [
        "release/deps/libserde-0123.rlib",
        "release/.fingerprint/serde-0123/lib-serde",
        "release/build/ort-sys-1111/out/marker",
    ] {
        assert!(
            members.iter().any(|m| m == kept),
            "keeps {kept}: {members:?}"
        );
    }
    for member in &members {
        assert!(
            !member.contains("soos") && !member.starts_with("packages"),
            "no workspace output or package: {member}"
        );
        assert!(
            member.starts_with("release/deps")
                || member.starts_with("release/.fingerprint")
                || member.starts_with("release/build"),
            "only deps, .fingerprint and build: {member}"
        );
    }

    let bare = scratch_dir("pack_empty");
    fs::create_dir_all(bare.join("volumes/soos-distro-target-ubuntu")).unwrap();
    let archive = bare.join("cache/target.tar.zst");
    let (out, _) = run_target_cache(
        &bare,
        &[
            "pack",
            "soos-distro-target-ubuntu",
            archive.to_str().unwrap(),
        ],
    );
    assert!(
        !out.status.success(),
        "no release build to pack is an error"
    );
    for bad in [
        ["pack", "bad/volume", "/tmp/x.tar.zst"],
        ["pack", "soos-distro-target-ubuntu", "relative.tar.zst"],
    ] {
        let (out, calls) = run_target_cache(&bare, &bad);
        assert!(!out.status.success(), "{bad:?} must be refused");
        assert!(!calls.contains("sudo tar"), "{bad:?} ran tar:\n{calls}");
    }
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&bare);
}

/// CIW3: `seed` creates the volume, restores a valid archive into it, and falls back to a cold
/// build (an empty volume, exit 0, a warning) on a miss, a corrupt archive, an archive with a
/// member outside `release/deps|.fingerprint|build`, or a symlink or hardlink member.
#[test]
fn test_ciw3_seed_restores_a_valid_archive_and_builds_cold_otherwise() {
    // A valid archive, made by `pack`.
    let src = scratch_dir("seed_src");
    fake_release_target(&src.join("volumes/soos-distro-target-ubuntu"));
    let good = src.join("good.tar.zst");
    let (out, _) = run_target_cache(
        &src,
        &["pack", "soos-distro-target-ubuntu", good.to_str().unwrap()],
    );
    assert!(out.status.success(), "{}", text(&out));

    // Restored.
    let dir = scratch_dir("seed_hit");
    let archive = dir.join("target.tar.zst");
    fs::copy(&good, &archive).unwrap();
    let (out, calls) = run_target_cache(
        &dir,
        &[
            "seed",
            "soos-distro-target-ubuntu",
            archive.to_str().unwrap(),
        ],
    );
    assert!(out.status.success(), "{}", text(&out));
    let volume = dir.join("volumes/soos-distro-target-ubuntu");
    assert!(
        volume.join("release/deps/libserde-0123.rlib").is_file(),
        "{calls}"
    );
    assert!(calls.contains("docker volume create soos-distro-target-ubuntu"));
    assert!(calls.contains("sudo tar"), "{calls}");
    assert!(
        !archive.exists(),
        "the archive is removed once extracted (runner disk)"
    );

    // Miss: the volume exists and is empty, nothing is extracted.
    let dir = scratch_dir("seed_miss");
    let archive = dir.join("target.tar.zst");
    let (out, calls) = run_target_cache(
        &dir,
        &[
            "seed",
            "soos-distro-target-ubuntu",
            archive.to_str().unwrap(),
        ],
    );
    assert!(out.status.success(), "{}", text(&out));
    assert!(dir.join("volumes/soos-distro-target-ubuntu").is_dir());
    assert!(!calls.contains("sudo tar"), "{calls}");
    let _ = fs::remove_dir_all(&dir);

    // Corrupt archive, or a member outside the cached directories: cold build.
    let outside = src.join("outside.tar.zst");
    fs::create_dir_all(src.join("tree/release/deps")).unwrap();
    fs::write(src.join("tree/release/deps/libserde-0123.rlib"), "x").unwrap();
    fs::create_dir_all(src.join("tree/etc")).unwrap();
    fs::write(src.join("tree/etc/evil"), "x").unwrap();
    let made = Command::new("tar")
        .arg("--zstd")
        .arg("-cf")
        .arg(&outside)
        .arg("-C")
        .arg(src.join("tree"))
        .args(["release", "etc"])
        .output()
        .expect("tar");
    assert!(made.status.success(), "{}", text(&made));
    // Names inside the allow-list, but a symlink or a hardlink member: refused by type.
    let linked = |tag: &str, hard: bool| -> Vec<u8> {
        let tree = src.join(format!("links_{tag}"));
        fs::create_dir_all(tree.join("release/deps")).unwrap();
        fs::write(tree.join("release/deps/libserde-0123.rlib"), "x").unwrap();
        let link = tree.join("release/deps/libalias.rlib");
        if hard {
            fs::hard_link(tree.join("release/deps/libserde-0123.rlib"), &link).unwrap();
        } else {
            std::os::unix::fs::symlink("/etc/passwd", &link).unwrap();
        }
        let archive = src.join(format!("{tag}.tar.zst"));
        let made = Command::new("tar")
            .arg("--zstd")
            .arg("-cf")
            .arg(&archive)
            .arg("-C")
            .arg(&tree)
            .arg("release/deps")
            .output()
            .expect("tar");
        assert!(made.status.success(), "{}", text(&made));
        let verbose = Command::new("tar")
            .arg("--zstd")
            .arg("-tvf")
            .arg(&archive)
            .output()
            .expect("tar -tv");
        let listing = String::from_utf8_lossy(&verbose.stdout).to_string();
        let kind = if hard { 'h' } else { 'l' };
        assert!(
            listing.lines().any(|l| l.starts_with(kind)),
            "{tag}: the fixture holds a `{kind}` member:\n{listing}"
        );
        fs::read(&archive).unwrap()
    };
    let symlink = linked("symlink", false);
    let hardlink = linked("hardlink", true);
    for (tag, bytes) in [
        ("corrupt", b"not a zstd tar archive".to_vec()),
        ("truncated", fs::read(&good).unwrap()[..64].to_vec()),
        ("outside", fs::read(&outside).unwrap()),
        ("symlink", symlink),
        ("hardlink", hardlink),
    ] {
        let dir = scratch_dir(&format!("seed_{tag}"));
        let archive = dir.join("target.tar.zst");
        fs::write(&archive, bytes).unwrap();
        // A stale file in the volume must not survive the fallback either.
        let volume = dir.join("volumes/soos-distro-target-ubuntu");
        fs::create_dir_all(volume.join("release/deps")).unwrap();
        fs::write(volume.join("release/deps/partial"), "x").unwrap();
        let (out, calls) = run_target_cache(
            &dir,
            &[
                "seed",
                "soos-distro-target-ubuntu",
                archive.to_str().unwrap(),
            ],
        );
        assert!(
            out.status.success(),
            "{tag}: a bad archive builds cold: {}",
            text(&out)
        );
        assert!(
            String::from_utf8_lossy(&out.stdout).contains("::warning::"),
            "{tag}: the fallback is visible in the job summary: {}",
            text(&out)
        );
        assert!(
            calls.contains("docker volume rm"),
            "{tag}: the volume is recreated empty:\n{calls}"
        );
        assert!(
            volume.is_dir(),
            "{tag}: the volume exists for the cold build"
        );
        assert!(
            fs::read_dir(&volume).unwrap().next().is_none(),
            "{tag}: the volume is empty"
        );
        let _ = fs::remove_dir_all(&dir);
    }
    let _ = fs::remove_dir_all(&src);
}

/// Runs `run_distro_validation.sh ubuntu` with a `docker` shim whose `image inspect` exits
/// `inspect_rc`, and `SOOS_DISTRO_IMAGE_PREBUILT` set to `prebuilt` (unset when `None`).
fn run_distro_runner(tag: &str, prebuilt: Option<&str>, inspect_rc: i32) -> (Output, String) {
    let dir = scratch_dir(tag);
    let log = dir.join("calls.log");
    let docker = dir.join("docker");
    write_executable(
        &docker,
        &format!(
            "#!/bin/bash\necho \"docker $*\" >> \"{log}\"\nif [[ \"$1 $2\" == \"image inspect\" ]]; then exit {inspect_rc}; fi\nexit 0\n",
            log = log.display()
        ),
    );
    let mut cmd = Command::new("bash");
    cmd.arg(workspace_root().join(DISTRO_RUNNER))
        .arg("ubuntu")
        .env("SOOS_DOCKER", &docker)
        .env_remove("SOOS_ORT_CACHE_DIR")
        .env_remove("CARGO_BUILD_JOBS");
    match prebuilt {
        Some(v) => cmd.env("SOOS_DISTRO_IMAGE_PREBUILT", v),
        None => cmd.env_remove("SOOS_DISTRO_IMAGE_PREBUILT"),
    };
    let out = cmd.output().expect("run run_distro_validation.sh");
    let calls = fs::read_to_string(&log).unwrap_or_default();
    let _ = fs::remove_dir_all(&dir);
    (out, calls)
}

/// CIW5: `SOOS_DISTRO_IMAGE_PREBUILT=1` skips the image build and requires the image; unset
/// keeps the build; any other value is an error before Docker is touched.
#[test]
fn test_ciw5_prebuilt_image_skips_the_build_and_requires_the_image() {
    let (out, calls) = run_distro_runner("prebuilt_ok", Some("1"), 0);
    assert!(out.status.success(), "{}", text(&out));
    assert!(
        calls.contains("docker image inspect soos-distro-val-ubuntu"),
        "{calls}"
    );
    assert!(!calls.contains("docker build"), "no image build:\n{calls}");
    assert!(calls.contains("docker run --rm"), "{calls}");

    let (out, calls) = run_distro_runner("prebuilt_missing", Some("1"), 1);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert!(
        !calls.contains("docker build") && !calls.contains("docker run"),
        "a missing prebuilt image is an error, never a build or a run:\n{calls}"
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains("SOOS_DISTRO_IMAGE_PREBUILT"));

    let (out, calls) = run_distro_runner("prebuilt_unset", None, 1);
    assert!(out.status.success(), "{}", text(&out));
    assert!(
        calls.contains("docker build -f") && calls.contains("-t soos-distro-val-ubuntu"),
        "unset keeps today's image build:\n{calls}"
    );
    assert!(!calls.contains("image inspect"), "{calls}");

    for bad in ["0", "true", "yes", "1 ", "2"] {
        let (out, calls) = run_distro_runner("prebuilt_bad", Some(bad), 0);
        assert!(
            !out.status.success(),
            "{bad:?} must be refused: {}",
            text(&out)
        );
        assert!(calls.is_empty(), "{bad:?}: nothing runs:\n{calls}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("SOOS_DISTRO_IMAGE_PREBUILT"));
    }
    let runner = read(DISTRO_RUNNER);
    assert!(
        runner.contains("SOOS_DISTRO_IMAGE_PREBUILT=1"),
        "the usage documents the variable"
    );
}

/// CIW5: `package-deploy` builds the ubuntu image on the host with the pinned Buildx actions and
/// the `type=gha` layer cache (written by `main` only), before the deploy step, which sets
/// `SOOS_DISTRO_IMAGE_PREBUILT: "1"`; the documentation and the ADR record CIW3 and CIW5.
#[test]
fn test_ciw5_package_deploy_builds_the_image_with_the_layer_cache() {
    let ci = read(CI);
    let job = ci_job(&ci, PACKAGE_DEPLOY);
    let buildx = at(
        job,
        &format!(
            "- {}",
            crate::action_pin::action_pin("docker/setup-buildx-action")
        ),
    );
    let build_step = step_with(job, "uses: docker/build-push-action@");
    let build_push_pin = crate::action_pin::action_pin("docker/build-push-action");
    for needle in [
        build_push_pin.as_str(),
        "context: .",
        "file: tests/docker/Dockerfile.ubuntu",
        "tags: soos-distro-val-ubuntu",
        "load: true",
        "push: false",
        "cache-from: type=gha,scope=distro-ubuntu",
        "cache-to: ${{ github.ref == 'refs/heads/main' && 'type=gha,mode=max,scope=distro-ubuntu' || '' }}",
    ] {
        assert!(
            build_step.contains(needle),
            "image build step must contain `{needle}`:\n{build_step}"
        );
    }
    let build = at(job, "uses: docker/build-push-action@");
    let deploy_step = step_with(job, DEPLOY_RUN);
    assert!(
        deploy_step.contains("env:\n          SOOS_DISTRO_IMAGE_PREBUILT: \"1\""),
        "{deploy_step}"
    );
    assert!(buildx < build && build < at(job, DEPLOY_RUN));
    // The runtime token stays inside build-push-action: no step hands anything to the harness.
    assert!(!deploy_step.contains("${{"), "{deploy_step}");

    let doc = read("Docs/CI_CD_AND_SECURITY.md");
    for needle in [
        "docker-target-ubuntu-",
        "tests/docker/docker_target_cache.sh",
        "SOOS_DISTRO_IMAGE_PREBUILT=1",
        "scope=distro-ubuntu",
    ] {
        assert!(
            doc.contains(needle),
            "Docs/CI_CD_AND_SECURITY.md must mention `{needle}`"
        );
    }
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .lines()
        .find(|l| l.contains(ADR_TITLE) && l.contains("#789") && l.contains("CIW1"))
        .expect("ADR \"CI Wall Time\"");
    for needle in [
        "CIW3",
        "CIW5",
        "docker-target-ubuntu-",
        "scope=distro-ubuntu",
        "cache budget",
    ] {
        assert!(adr.contains(needle), "the ADR must mention `{needle}`");
    }
}

/// The pinned installer of cargo-nextest: the SHA pin of `taiki-e/install-action` that the
/// `security` job already uses for cargo-deny. Its manifest carries the SHA-256 of every release
/// archive and the action verifies it before installing (no `curl | sh`). Full 40-hex SHA with
/// an exact version comment, one pin across every workflow (`crate::action_pin`), so a correct
/// Dependabot bump passes and a tag, short SHA or second pin fails.
fn nextest_installer() -> String {
    crate::action_pin::action_pin("taiki-e/install-action")
}
/// The CI test phase (CIW4): the same selection as the reference `cargo test` command, split
/// into `NEXTEST_PARTITIONS` hash partitions, one per matrix runner (CIW7). The selection flags
/// are unchanged; `--partition` is the only addition and CIW7 proves the union is the full set.
const NEXTEST_RUN: &str =
    "run: cargo nextest run --locked --workspace --all-targets --all-features \
     --partition \"hash:${PARTITION}/3\"";
/// Number of partitions of the CI test phase (matrix `partition: [1, 2, 3]`).
const NEXTEST_PARTITIONS: usize = 3;
/// The step that proves the partitions are disjoint and cover the full selection (CIW7).
const PARTITION_CHECK_RUN: &str = "run: ./scripts/nextest_partition_check.sh 3";
/// The once-only steps of the test job run on partition 1 only.
const FIRST_PARTITION_IF: &str = "if: matrix.partition == 1";
/// The build step nextest reuses (same arguments, so the run step builds nothing).
const TEST_BUILD: &str =
    "run: cargo test --locked --workspace --all-targets --all-features --no-run";
/// The reference run command that the nextest step replaces in CI.
const CARGO_TEST_RUN: &str = "run: cargo test --locked --workspace --all-targets --all-features";
/// Doctests: nextest does not run them, so CI runs them with `cargo test --doc`.
const DOCTEST_RUN: &str = "run: cargo test --locked --workspace --all-features --doc";
/// The single-threaded wall-clock suites, unchanged (BP4 derives the serial group from them).
const LATENCY_LINES: [&str; 2] = [
    "cargo test --locked --all-features -p soos-vision --test bench_tests -- --test-threads=1",
    "cargo test --locked --all-features -p soos-camera-v4l --test shutdown_tests -- --test-threads=1",
];

/// `tool: cargo-nextest@X.Y.Z` with an exact three-part numeric version.
fn is_exact_nextest_tool(line: &str) -> bool {
    let Some(version) = line.trim().strip_prefix("tool: cargo-nextest@") else {
        return false;
    };
    let parts: Vec<&str> = version.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

/// Byte offset of `needle` in `job`, or a panic naming it.
fn test_job_at(job: &str, needle: &str) -> usize {
    job.find(needle)
        .unwrap_or_else(|| panic!("the test job must contain `{needle}`:\n{job}"))
}

/// CIW4: the `test` job runs its test phase with a pinned, checksum-verified cargo-nextest,
/// keeps the build step, the doctests and the single-threaded latency suites, and stays a
/// `CI Success` dependency; nextest masks no failure (no retries, no default filter).
#[test]
fn test_ciw4_ci_test_phase_runs_pinned_nextest_without_losing_a_test() {
    let ci = read(CI);
    let job = ci_job(&ci, "test");

    // Pinned installer, exact tool version, no unverified download.
    let installer = nextest_installer();
    let install = test_job_at(job, &installer);
    assert!(
        ci.matches(installer.as_str()).count() >= 2,
        "the nextest installer reuses the pin of the cargo-deny step"
    );
    let job_lines: Vec<&str> = job.lines().collect();
    let install_idx = job_lines
        .iter()
        .position(|l| l.contains(installer.as_str()) && !is_comment(l))
        .expect("installer step");
    let install_step = step_of(&job_lines, install_idx);
    assert!(
        install_step.lines().any(is_exact_nextest_tool),
        "cargo-nextest is pinned to an exact X.Y.Z version:\n{install_step}"
    );
    // Every install-action step of ci.yml (cargo-nextest and cargo-deny) refuses the
    // cargo-binstall fallback, so a version missing from the pinned manifest fails instead of
    // being fetched unverified with the workflow token.
    let ci_lines: Vec<&str> = ci.lines().collect();
    let installers: Vec<String> = ci_lines
        .iter()
        .enumerate()
        .filter(|(_, l)| !is_comment(l) && l.contains("taiki-e/install-action@"))
        .map(|(i, _)| step_of(&ci_lines, i))
        .collect();
    assert!(
        installers.len() >= 2,
        "the nextest and cargo-deny install steps"
    );
    for step in &installers {
        assert!(
            step.lines().any(|l| l.trim() == "fallback: none"),
            "install-action step without `fallback: none`:\n{step}"
        );
    }
    for forbidden in [
        "curl ",
        "wget ",
        "| sh",
        "|sh",
        "cargo install",
        "cargo binstall",
    ] {
        assert!(
            !job.contains(forbidden),
            "the test job installs nothing unverified (`{forbidden}`)"
        );
    }

    // Order: ORT restore (AFC4), build step, install, nextest run, doctests, latency suites.
    let build = test_job_at(job, TEST_BUILD);
    let run = test_job_at(job, NEXTEST_RUN);
    let doc = test_job_at(job, DOCTEST_RUN);
    let latency = test_job_at(job, LATENCY_LINES[0]);
    assert!(
        test_job_at(job, "actions/cache/restore@") < build,
        "AFC4 order"
    );
    assert!(
        build < run && install < run,
        "build and install before the run"
    );
    assert!(
        run < doc && doc < latency,
        "run, doctests, then latency suites"
    );
    // CIW7: the partitioned run, its coverage proof, and the once-only steps.
    let check = test_job_at(job, PARTITION_CHECK_RUN);
    assert!(
        run < check && check < doc,
        "run, partition coverage check, then doctests"
    );
    assert!(
        job.lines().any(|l| l.trim() == "partition: [1, 2, 3]")
            && job.lines().any(|l| l.trim() == "fail-fast: false")
            && job
                .lines()
                .any(|l| l.trim() == "PARTITION: ${{ matrix.partition }}"),
        "matrix partition: [1, 2, 3], fail-fast: false, PARTITION from the matrix:\n{job}"
    );
    assert_eq!(
        job.matches("${{ matrix.partition }}").count(),
        2,
        "the matrix value reaches only the job name and the PARTITION variable"
    );
    let partitions = format!("/{NEXTEST_PARTITIONS}\"");
    assert!(NEXTEST_RUN.ends_with(&partitions) && PARTITION_CHECK_RUN.ends_with(" 3"));
    for step_needle in [PARTITION_CHECK_RUN, DOCTEST_RUN, LATENCY_LINES[0]] {
        let idx = job_lines
            .iter()
            .position(|l| l.contains(step_needle) && !is_comment(l))
            .expect("once-only step");
        let step = step_of(&job_lines, idx);
        assert!(
            step.lines().any(|l| l.trim() == FIRST_PARTITION_IF),
            "runs exactly once, on partition 1:\n{step}"
        );
    }
    let run_idx = job_lines
        .iter()
        .position(|l| l.contains("cargo nextest run") && !is_comment(l))
        .expect("run step");
    let run_step = step_of(&job_lines, run_idx);
    assert!(
        !run_step.contains("if:"),
        "every partition runs its tests:\n{run_step}"
    );
    assert!(
        !job.contains("continue-on-error"),
        "no step of the test job may fail softly"
    );
    assert_eq!(
        job.matches("cargo nextest run").count(),
        1,
        "one nextest run step"
    );
    let run_line = job
        .lines()
        .find(|l| l.contains("cargo nextest run"))
        .expect("nextest run line");
    assert_eq!(
        run_line.trim(),
        NEXTEST_RUN,
        "the run step selects exactly what the reference `cargo test` selects, with no \
         --profile, filter, --retries or --no-tests override"
    );
    assert!(
        !job.lines().any(|l| l.trim() == CARGO_TEST_RUN),
        "the serial `cargo test` run phase is replaced, not duplicated"
    );
    for line in LATENCY_LINES {
        assert_eq!(
            job.matches(line).count(),
            1,
            "latency suite unchanged: {line}"
        );
    }
    assert!(job.contains("SOOS_LATENCY_BENCH: \"1\""));

    // Still a CI Success dependency.
    let needs = ci_job(&ci, "ci-success")
        .lines()
        .find(|l| l.trim_start().starts_with("needs:"))
        .expect("ci-success needs");
    assert!(needs.contains(" test,"), "{needs}");

    // nextest masks no failure and skips no test.
    let nextest = read(".config/nextest.toml");
    for forbidden in ["retries", "default-filter", "Developer loop only"] {
        assert!(
            !nextest.contains(forbidden),
            ".config/nextest.toml must not contain `{forbidden}` (CIW4)"
        );
    }

    let header = &ci[..ci.find("\njobs:").expect("jobs")];
    assert!(
        header.contains("cargo nextest run") && header.contains("doctests"),
        "the ci.yml header states the test phase runner"
    );
    let doc_ci = read("Docs/CI_CD_AND_SECURITY.md");
    for needle in [
        "cargo nextest run --locked --workspace --all-targets --all-features",
        "cargo test --locked --workspace --all-features --doc",
        "cargo-nextest@",
    ] {
        assert!(
            doc_ci.contains(needle),
            "Docs/CI_CD_AND_SECURITY.md must mention `{needle}`"
        );
    }
    let guide = read("Docs/DEVELOPMENT_WORKFLOW.md");
    assert!(
        !guide.contains("keeps `cargo test` as the reference command")
            && guide.contains("CI runs the test phase with `cargo nextest run`"),
        "Docs/DEVELOPMENT_WORKFLOW.md states the CI runner"
    );
    let agents = read("AGENTS.md");
    assert!(
        agents.contains("CI runs the test phase with `cargo nextest run`"),
        "AGENTS.md states the CI runner"
    );

    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .lines()
        .find(|l| {
            l.contains(ADR_TITLE)
                && l.contains("#789")
                && l.starts_with("* **[2026-12-12] CI Wall Time")
        })
        .expect("ADR \"CI Wall Time\"");
    for needle in [
        "(4) **`cargo nextest run` for the CI test phase**",
        "Accepted (owner decision of 2026-12-12",
        "Release Profile: Thin LTO and Parallel Codegen",
        "CIW4",
    ] {
        assert!(
            adr.contains(needle),
            "the ADR item (4) must mention `{needle}`"
        );
    }
    let amended = decisions
        .lines()
        .find(|l| l.contains("Release Profile: Thin LTO and Parallel Codegen (GitHub #669"))
        .expect("ADR 2026-12-02");
    assert!(
        amended.contains("amended by item (4) of ADR 2026-12-12 \"CI Wall Time\""),
        "ADR 2026-12-02 item (4) points at its amendment"
    );
}

/// The exact-version check of CIW4 refuses ranges, `latest` and partial versions.
#[test]
fn test_ciw4_nextest_version_pin_is_exact() {
    assert!(is_exact_nextest_tool(
        "          tool: cargo-nextest@0.9.151"
    ));
    for rejected in [
        "tool: cargo-nextest",
        "tool: cargo-nextest@latest",
        "tool: cargo-nextest@0.9",
        "tool: cargo-nextest@0.9.x",
        "tool: cargo-nextest@^0.9.151",
        "tool: cargo-nextest@0.9.151,cargo-deny",
        "tool: nextest@0.9.151",
    ] {
        assert!(!is_exact_nextest_tool(rejected), "rejected: {rejected}");
    }
}

// ---------------------------------------------------------------------------
// CIW7 — partitioned test phase: nothing silently dropped
// ---------------------------------------------------------------------------

const PARTITION_SCRIPT: &str = "scripts/nextest_partition_check.sh";

/// Runs `nextest_partition_check.sh --compare` on lists written to a scratch directory.
fn partition_compare(tag: &str, full: &str, parts: &[&str]) -> Output {
    let dir = scratch_dir(tag);
    fs::write(dir.join("full"), full).expect("full list");
    let mut args = vec![
        "--compare".to_string(),
        dir.join("full").display().to_string(),
    ];
    for (k, part) in parts.iter().enumerate() {
        let path = dir.join(format!("part{k}"));
        fs::write(&path, part).expect("part list");
        args.push(path.display().to_string());
    }
    Command::new("bash")
        .arg(workspace_root().join(PARTITION_SCRIPT))
        .args(&args)
        .output()
        .expect("run nextest_partition_check.sh")
}

/// CIW7: the coverage check lists the exact selection of the run step (same flags, matched tests
/// only, every partition `hash:K/N` for K = 1..N) and fails on a test in no partition, in two
/// partitions, outside the full list, or on an empty full list; a disjoint exact cover passes.
#[test]
fn test_ciw7_partition_check_refuses_any_dropped_or_doubled_test() {
    let script = read(PARTITION_SCRIPT);
    assert!(script.starts_with("#!/usr/bin/env bash\n"));
    assert!(script.contains("set -euo pipefail"));
    let code: String = script
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        code.contains("cargo nextest list --locked --workspace --all-targets --all-features"),
        "lists the selection of the run step"
    );
    assert!(code.contains("--partition \"hash:${k}/${N}\""));
    assert!(code.contains("for ((k = 1; k <= N; k++))"));
    assert!(code.contains("select(.value.\"filter-match\".status == \"matches\")"));
    for forbidden in ["nextest run", "|| true", "--no-tests"] {
        assert!(
            !code.contains(forbidden),
            "`{forbidden}` in {PARTITION_SCRIPT}"
        );
    }

    let full = "a::it t1\na::it t2\nb::lib t3\nc::it t4\n";
    let ok = partition_compare(
        "part_ok",
        full,
        &["a::it t1\nc::it t4\n", "b::lib t3\n", "a::it t2\n"],
    );
    assert!(ok.status.success(), "exact cover passes: {}", text(&ok));
    for (tag, parts) in [
        (
            "part_missing",
            vec!["a::it t1\nc::it t4\n", "b::lib t3\n", ""],
        ),
        (
            "part_double",
            vec![
                "a::it t1\na::it t2\nc::it t4\n",
                "b::lib t3\n",
                "a::it t2\n",
            ],
        ),
        (
            "part_extra",
            vec![
                "a::it t1\nc::it t4\n",
                "b::lib t3\nz::it t9\n",
                "a::it t2\n",
            ],
        ),
    ] {
        let out = partition_compare(tag, full, &parts);
        assert_eq!(
            out.status.code(),
            Some(1),
            "{tag} must fail: {}",
            text(&out)
        );
    }
    let empty = partition_compare("part_empty", "", &["", ""]);
    assert_eq!(
        empty.status.code(),
        Some(1),
        "empty full list: {}",
        text(&empty)
    );
    let usage = Command::new("bash")
        .arg(workspace_root().join(PARTITION_SCRIPT))
        .arg("1")
        .output()
        .expect("run");
    assert_eq!(
        usage.status.code(),
        Some(2),
        "one partition is a usage error"
    );
}

/// CIW7: the lock-screen eyes Node suite runs in its own job, outside `lint` (so the Docker jobs
/// that need `lint` are not held back by it), and that job stays a `CI Success` dependency.
#[test]
fn test_ciw7_lock_eyes_job_is_separate_and_required() {
    let ci = read(CI);
    let lint = ci_job(&ci, "lint");
    assert!(!lint.contains("lock_eyes_tests.sh"), "out of lint");
    let job = ci_job(&ci, "lock-eyes");
    for needle in [
        "if: github.event_name != 'schedule'",
        "timeout-minutes: 10",
        "persist-credentials: false",
        "run: ./scripts/lock_eyes_tests.sh",
    ] {
        assert!(job.contains(needle), "lock-eyes job: `{needle}`:\n{job}");
    }
    assert!(!job.contains("needs:"), "starts at once");
    let needs = ci_job(&ci, "ci-success")
        .lines()
        .find(|l| l.trim_start().starts_with("needs:"))
        .expect("ci-success needs");
    let list = needs
        .trim()
        .strip_prefix("needs: [")
        .and_then(|l| l.strip_suffix(']'))
        .expect("needs list");
    assert!(list.split(',').any(|j| j.trim() == "lock-eyes"), "{needs}");
}
