//! Fedora package built once in CI (GitHub #789 C2, matrix CIF1–CIF5; ADR 2026-12-12 "Fedora Package
//! Built Once in CI").
//!
//! The Fedora `distro-deploy` job used to compile the workspace three times: a host release build
//! in `tests/distro/fedora_rhel_test.sh` that the RPM path never reads, the `rpmbuild` `%build`,
//! and a second `rpmbuild` started by `tests/docker/test_packages.sh`. These contracts pin the
//! single-build shape:
//!
//! - `fedora_rhel_test.sh` resolves its install mode before Step 1 and runs the host
//!   `cargo build --locked --release --workspace` only in the install-sh mode; the ONNX Runtime
//!   prefetch still runs in both modes (it warms the download `%build` uses).
//! - `test_packages.sh` accepts exactly one optional argument, `--skip-build` (anything else exits
//!   2). With it, the host build is skipped and the RPM branch reuses the one main package already
//!   in `target/packages/` instead of calling `scripts/build_rpm.sh`; a missing, ambiguous or
//!   mismatched package (name, workspace version, architecture) is an error, never a rebuild or a
//!   skipped check. The Debian and Arch branches are unchanged.
//! - `ci.yml` passes `--skip-build` only on the `distro-deploy` step that follows the build of the
//!   same job, in the same named target volume; `package-deploy` (ubuntu) keeps the plain call.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "Contract tests utilize direct assertions, panics, indexing and offset arithmetic"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const PACKAGE_HARNESS: &str = "tests/docker/test_packages.sh";
const FEDORA_HARNESS: &str = "tests/distro/fedora_rhel_test.sh";
const CI: &str = ".github/workflows/ci.yml";
const WORKSPACE_BUILD: &str = "cargo build --locked --release --workspace";
const RPM_REBUILD: &str = "bash scripts/build_rpm.sh --skip-build";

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

fn code_lines(script: &str) -> Vec<&str> {
    script
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect()
}

/// A fresh scratch directory under `target/` (never inside the checkout's sources).
fn scratch_dir(tag: &str) -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let dir = workspace_root()
        .join("target")
        .join("ci_fedora_single_build_contract")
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

/// Body of the top-level job `name` in `ci.yml` (up to the next banner comment).
fn ci_job<'a>(ci: &'a str, name: &str) -> &'a str {
    let start = ci
        .find(&format!("\n  {name}:"))
        .unwrap_or_else(|| panic!("ci.yml must define the {name} job"));
    let job = &ci[start + 1..];
    let end = job.find("\n  # ----").unwrap_or(job.len());
    &job[..end]
}

/// The `case` branch of `test_packages.sh` that starts with `label` (up to its `;;`).
fn harness_branch<'a>(script: &'a str, label: &str) -> &'a str {
    let start = script
        .find(&format!("\n    {label})\n"))
        .unwrap_or_else(|| panic!("{PACKAGE_HARNESS} must have the `{label})` branch"));
    let branch = &script[start + 1..];
    let end = branch
        .find("\n        ;;")
        .unwrap_or_else(|| panic!("{PACKAGE_HARNESS} branch `{label})` must end with ;;"));
    &branch[..end]
}

/// The text of the shell function `name` (from `name() {` to the first `}` in column 0).
fn shell_function(script: &str, name: &str) -> String {
    let header = format!("{name}() {{");
    let start = script
        .find(&format!("\n{header}\n"))
        .unwrap_or_else(|| panic!("{PACKAGE_HARNESS} must define {name}()"));
    let body = &script[start + 1..];
    let end = body
        .find("\n}\n")
        .unwrap_or_else(|| panic!("{name}() must end with a `}}` in column 0"));
    body[..end + 2].to_string()
}

// ---------------------------------------------------------------------------
// CIF1 — test_packages.sh accepts only `--skip-build`
// ---------------------------------------------------------------------------

/// Runs the real `test_packages.sh` with `args` in an empty directory. A `cargo` shim on `PATH`
/// fails at once, so a harness that ignored its arguments could never start a build here.
fn run_package_harness(args: &[&str]) -> Output {
    let dir = scratch_dir("args");
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("create shim dir");
    write_executable(
        &bin.join("cargo"),
        "#!/bin/sh\necho 'cargo shim: the harness must reject its arguments first' >&2\nexit 97\n",
    );
    let path = format!("{}:/usr/bin:/bin", bin.display());
    let out = Command::new("bash")
        .arg(workspace_root().join(PACKAGE_HARNESS))
        .args(args)
        .current_dir(&dir)
        .env("PATH", path)
        .output()
        .expect("run test_packages.sh");
    let _ = fs::remove_dir_all(&dir);
    out
}

#[test]
fn test_cif1_package_harness_rejects_any_argument_but_skip_build() {
    for args in [
        &["--bogus"][..],
        &["--rpm"][..],
        &["--skip-build", "--bogus"][..],
        &["--skip-build", "extra"][..],
        &["-h"][..],
    ] {
        let out = run_package_harness(args);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(
            out.status.code(),
            Some(2),
            "test_packages.sh {args:?} must exit 2 (usage error) before any build or check; \
             stderr:\n{stderr}"
        );
        assert!(
            !stderr.contains("cargo shim"),
            "test_packages.sh {args:?} started a build before rejecting its arguments"
        );
        assert!(
            stderr.contains("--skip-build"),
            "the usage error of test_packages.sh {args:?} must name the only accepted option, \
             --skip-build; stderr:\n{stderr}"
        );
    }
}

#[test]
fn test_cif1_package_harness_documents_and_parses_skip_build_before_any_work() {
    let script = read(PACKAGE_HARNESS);
    assert!(
        script.contains("#   bash tests/docker/test_packages.sh [--skip-build]"),
        "the usage header of {PACKAGE_HARNESS} must document the optional --skip-build"
    );
    let code = code_lines(&script);
    let default = code
        .iter()
        .position(|l| l.trim() == "SKIP_BUILD=false")
        .unwrap_or_else(|| panic!("{PACKAGE_HARNESS} must default SKIP_BUILD to false"));
    let set_true: Vec<usize> = code
        .iter()
        .enumerate()
        .filter(|(_, l)| l.trim() == "SKIP_BUILD=true")
        .map(|(i, _)| i)
        .collect();
    assert_eq!(
        set_true.len(),
        1,
        "only the --skip-build argument may set SKIP_BUILD=true in {PACKAGE_HARNESS}"
    );
    assert!(
        code[set_true[0] - 1].trim() == "--skip-build)",
        "SKIP_BUILD=true must be set by the `--skip-build)` case of the parser"
    );
    let os_release = code
        .iter()
        .position(|l| l.contains("source /etc/os-release"))
        .expect("distribution detection");
    assert!(
        default < set_true[0] && set_true[0] < os_release,
        "{PACKAGE_HARNESS} must parse its arguments before it detects the distribution"
    );
    // The guarded build: QFX1 keeps the exact line; only an explicit --skip-build skips it.
    let build = code
        .iter()
        .position(|l| l.trim() == WORKSPACE_BUILD)
        .unwrap_or_else(|| panic!("{PACKAGE_HARNESS} must keep `{WORKSPACE_BUILD}`"));
    let guard = code[..build]
        .iter()
        .rposition(|l| l.trim_start().starts_with("if "))
        .expect("guard of the workspace build");
    assert_eq!(
        code[guard].trim(),
        "if [[ \"${SKIP_BUILD}\" = false ]]; then",
        "the workspace build of {PACKAGE_HARNESS} may only be skipped by --skip-build"
    );
    assert!(
        code[guard..build]
            .iter()
            .all(|l| !l.trim_start().starts_with("fi")),
        "the workspace build must sit inside the SKIP_BUILD guard"
    );
}

// ---------------------------------------------------------------------------
// CIF2 — the RPM branch reuses the built package with --skip-build, fails closed otherwise
// ---------------------------------------------------------------------------

#[test]
fn test_cif2_rpm_branch_rebuilds_only_without_skip_build() {
    let script = read(PACKAGE_HARNESS);
    let branch = harness_branch(&script, "fedora|rhel|centos");
    let code = code_lines(branch);
    let find = |needle: &str| -> usize {
        code.iter()
            .position(|l| l.trim() == needle)
            .unwrap_or_else(|| panic!("RPM branch of {PACKAGE_HARNESS} must contain `{needle}`"))
    };
    let guard = find("if [[ \"${SKIP_BUILD}\" = true ]]; then");
    let reuse = code
        .iter()
        .position(|l| l.contains("reuse_built_rpm target/packages"))
        .expect("the RPM branch must call reuse_built_rpm target/packages under --skip-build");
    let otherwise = find("else");
    let rebuild = find(RPM_REBUILD);
    let select = code
        .iter()
        .position(|l| l.contains("ls -t target/packages/soos-[0-9]*.rpm"))
        .expect("the rebuild path must still select the main package");
    let end = guard
        + code[guard..]
            .iter()
            .position(|l| l.trim() == "fi")
            .expect("end of the SKIP_BUILD guard");
    assert!(
        guard < reuse
            && reuse < otherwise
            && otherwise < rebuild
            && rebuild < select
            && select < end,
        "RPM branch shape: `if SKIP_BUILD = true` → reuse_built_rpm → else → build_rpm.sh → \
         select → fi:\n{branch}"
    );
    assert_eq!(
        code.iter().filter(|l| l.contains("build_rpm.sh")).count(),
        1,
        "build_rpm.sh may only be called on the non-skip path of the RPM branch"
    );
    assert!(
        code[reuse].contains("|| {") && code[reuse].contains("exit 1"),
        "a failed reuse must stop the harness with exit 1: {}",
        code[reuse].trim()
    );
    for needle in [
        "verify_package_has_no_key_material \"${RPM_FILE}\"",
        "verify_rpm_upgrade_keeps_ghost_owned_key \"${RPM_FILE}\"",
        "rpm -i \"${RPM_FILE}\"",
    ] {
        let at = code
            .iter()
            .position(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("the RPM branch must still run `{needle}`"));
        assert!(
            at > end,
            "`{needle}` must run on both paths, after the guard"
        );
    }
}

#[test]
fn test_cif2_debian_and_arch_branches_are_unchanged() {
    let script = read(PACKAGE_HARNESS);
    for (label, builder) in [
        (
            "ubuntu|debian",
            "runuser -u \"${BUILD_USER}\" -- bash scripts/build_deb.sh --skip-build -o \"${PKG_OUT}\"",
        ),
        (
            "arch",
            "runuser -u \"${BUILD_USER}\" -- bash scripts/build_arch.sh --skip-build -o \"${PKG_OUT}\"",
        ),
    ] {
        let branch = harness_branch(&script, label);
        assert!(
            code_lines(branch).iter().any(|l| l.trim() == builder),
            "the {label} branch must still package target/release with `{builder}`"
        );
        assert!(
            !branch.contains("SKIP_BUILD") && !branch.contains("reuse_built_rpm"),
            "the {label} branch must not depend on --skip-build"
        );
    }
}

/// Runs the extracted `reuse_built_rpm` with an `rpm` shim that prints `rpm_reply`.
fn run_reuse(files: &[&str], rpm_reply: &str, rpm_status: i32) -> Output {
    let script = read(PACKAGE_HARNESS);
    let function = shell_function(&script, "reuse_built_rpm");
    let dir = scratch_dir("reuse");
    let packages = dir.join("target").join("packages");
    fs::create_dir_all(&packages).expect("create packages dir");
    for file in files {
        fs::write(packages.join(file), b"not a real rpm").expect("write fake package");
    }
    let bin = dir.join("bin");
    fs::create_dir_all(&bin).expect("create shim dir");
    write_executable(
        &bin.join("rpm"),
        &format!(
            "#!/bin/sh\n[ \"$1\" = -qp ] || {{ echo \"rpm shim: unexpected $*\" >&2; exit 98; }}\n\
             printf '%s' '{rpm_reply}'\nexit {rpm_status}\n"
        ),
    );
    let program = format!(
        "set -euo pipefail\nerror() {{ echo \"[FAIL] $*\" >&2; }}\ninfo() {{ echo \"[INFO] $*\"; }}\n{function}\n\
         reuse_built_rpm target/packages 1.2.3 x86_64\n"
    );
    let path = format!("{}:/usr/bin:/bin", bin.display());
    let out = Command::new("bash")
        .arg("-c")
        .arg(program)
        .current_dir(&dir)
        .env("PATH", path)
        .output()
        .expect("run reuse_built_rpm");
    let _ = fs::remove_dir_all(&dir);
    out
}

#[test]
fn test_cif2_rpm_reuse_selects_the_single_matching_main_package() {
    let out = run_reuse(
        &[
            "soos-1.2.3-1.fc40.x86_64.rpm",
            "soos-debuginfo-1.2.3-1.fc40.x86_64.rpm",
            "soos-debugsource-1.2.3-1.fc40.x86_64.rpm",
        ],
        "soos 1.2.3 x86_64",
        0,
    );
    assert!(
        out.status.success(),
        "a single matching main package must be reused; stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "target/packages/soos-1.2.3-1.fc40.x86_64.rpm",
        "reuse_built_rpm must print the main package, never a debuginfo package"
    );
}

#[test]
fn test_cif2_rpm_reuse_fails_closed_without_a_matching_package() {
    let cases: [(&str, &[&str], &str, i32); 6] = [
        ("no package at all", &[], "soos 1.2.3 x86_64", 0),
        (
            "only debuginfo packages",
            &["soos-debuginfo-1.2.3-1.fc40.x86_64.rpm"],
            "soos 1.2.3 x86_64",
            0,
        ),
        (
            "two main packages",
            &[
                "soos-1.2.2-1.fc40.x86_64.rpm",
                "soos-1.2.3-1.fc40.x86_64.rpm",
            ],
            "soos 1.2.3 x86_64",
            0,
        ),
        (
            "another workspace version",
            &["soos-1.2.2-1.fc40.x86_64.rpm"],
            "soos 1.2.2 x86_64",
            0,
        ),
        (
            "another architecture",
            &["soos-1.2.3-1.fc40.aarch64.rpm"],
            "soos 1.2.3 aarch64",
            0,
        ),
        (
            "an unreadable package",
            &["soos-1.2.3-1.fc40.x86_64.rpm"],
            "",
            1,
        ),
    ];
    for (what, files, reply, status) in cases {
        let out = run_reuse(files, reply, status);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            !out.status.success(),
            "reuse_built_rpm must fail closed with {what}; stdout: {}",
            String::from_utf8_lossy(&out.stdout)
        );
        assert!(
            String::from_utf8_lossy(&out.stdout).trim().is_empty(),
            "reuse_built_rpm must print no package path with {what}"
        );
        assert!(
            stderr.contains("[FAIL]"),
            "reuse_built_rpm must explain the failure with {what}; stderr:\n{stderr}"
        );
    }
}

#[test]
fn test_cif2_rpm_reuse_checks_the_workspace_version_and_host_architecture() {
    let script = read(PACKAGE_HARNESS);
    let branch = harness_branch(&script, "fedora|rhel|centos");
    assert!(
        branch.contains("source scripts/lib/pkg_meta.sh"),
        "the RPM branch must read the expected version from Cargo.toml (scripts/lib/pkg_meta.sh)"
    );
    assert!(
        branch.contains("reuse_built_rpm target/packages \"$(soos_pkg_version)\" \"$(uname -m)\""),
        "the RPM branch must match the reused package against the workspace version and the \
         container architecture"
    );
    let function = shell_function(&script, "reuse_built_rpm");
    assert!(
        function.contains("--queryformat '%{NAME} %{VERSION} %{ARCH}'"),
        "reuse_built_rpm must read the name, version and architecture from the package header"
    );
    assert!(
        !function.contains("build_rpm.sh") && !function.contains("cargo"),
        "reuse_built_rpm must never build"
    );
}

// ---------------------------------------------------------------------------
// CIF3 — fedora_rhel_test.sh builds on the host only for install-sh
// ---------------------------------------------------------------------------

#[test]
fn test_cif3_fedora_harness_builds_on_the_host_only_for_install_sh() {
    let script = read(FEDORA_HARNESS);
    let code = code_lines(&script);
    let position = |needle: &str| -> usize {
        code.iter()
            .position(|l| l.trim() == needle)
            .unwrap_or_else(|| panic!("{FEDORA_HARNESS} must contain `{needle}`"))
    };
    let probe = code
        .iter()
        .position(|l| l.contains("command -v rpmbuild") && l.contains("command -v rpm "))
        .expect("the install mode probe");
    let resolved_rpm = probe
        + code[probe..]
            .iter()
            .position(|l| l.trim() == "INSTALL_MODE=\"rpm\"")
            .expect("the probe must resolve the rpm mode");
    let prefetch = position("bash scripts/prefetch_onnxruntime.sh");
    let build = position(WORKSPACE_BUILD);
    assert!(
        probe < resolved_rpm && resolved_rpm < build,
        "{FEDORA_HARNESS} must resolve the install mode before the host build"
    );
    assert!(
        prefetch < build,
        "{FEDORA_HARNESS} must prefetch ONNX Runtime before the host build"
    );
    let enclosing_if = |at: usize| -> &str {
        code[..at]
            .iter()
            .rev()
            .find(|l| l.trim_start().starts_with("if "))
            .map(|l| l.trim())
            .expect("enclosing if")
    };
    assert_eq!(
        enclosing_if(build),
        "if [[ \"${SKIP_BUILD}\" = false && \"${INSTALL_MODE}\" = \"install-sh\" ]]; then",
        "the host release build of {FEDORA_HARNESS} must run only in the install-sh mode \
         (rpmbuild's %build compiles the RPM payload from the source tarball)"
    );
    assert_eq!(
        enclosing_if(prefetch),
        "if [[ \"${SKIP_BUILD}\" = false ]]; then",
        "the ONNX Runtime prefetch must run in both modes: it warms the download %build uses"
    );
    assert_eq!(
        code.iter().filter(|l| l.trim() == WORKSPACE_BUILD).count(),
        1,
        "{FEDORA_HARNESS} must have exactly one host workspace build"
    );
    let rpm_install = position("if [[ \"${INSTALL_MODE}\" = \"rpm\" ]]; then");
    let rebuild = position(RPM_REBUILD);
    assert!(
        build < rpm_install && rpm_install < rebuild,
        "the RPM path builds its package with rpmbuild after the mode was resolved"
    );
    assert!(
        !code.iter().any(|l| l.contains("target/release")),
        "the RPM path of {FEDORA_HARNESS} must never read target/release/"
    );
}

// ---------------------------------------------------------------------------
// CIF4 — CI passes --skip-build only after the build of the same job and volume
// ---------------------------------------------------------------------------

#[test]
fn test_cif4_distro_deploy_reuses_the_package_built_in_the_same_job() {
    let ci = read(CI);
    let job = ci_job(&ci, "distro-deploy");
    let deploy = job
        .find("run: ./tests/distro/run_distro_validation.sh \"$DISTRO\"\n")
        .expect("distro-deploy must build and deploy through run_distro_validation.sh");
    let reuse = job
        .find("bash /workspace/tests/docker/test_packages.sh --skip-build\n")
        .expect("distro-deploy must run test_packages.sh --skip-build");
    assert!(
        deploy < reuse,
        "test_packages.sh --skip-build must follow the build step of the same job"
    );
    let step = &job[job[..reuse].rfind("- name:").expect("package step")..];
    assert!(
        step.contains("-v \"soos-distro-target-${DISTRO}\":/workspace/target")
            && step.contains("\"soos-distro-val-${DISTRO}\""),
        "test_packages.sh --skip-build must use the named target volume and image of the \
         build step:\n{step}"
    );
    assert!(
        read("tests/distro/run_distro_validation.sh")
            .contains("-v \"soos-distro-target-${distro}\":/workspace/target"),
        "run_distro_validation.sh must build into the soos-distro-target-<distro> volume"
    );
    assert_eq!(
        ci.matches("test_packages.sh --skip-build").count(),
        1,
        "only distro-deploy may pass --skip-build to the package harness"
    );
    assert!(
        !ci.lines()
            .any(|l| l.contains("run_distro_validation.sh") && l.contains("--skip-build")),
        "the build step itself must never skip its build"
    );
    let package_deploy = ci_job(&ci, "package-deploy");
    assert!(
        package_deploy
            .lines()
            .any(|l| l.trim() == "bash /workspace/tests/docker/test_packages.sh"),
        "package-deploy (ubuntu) keeps the plain call (its build is a no-op on the same volume)"
    );
}

#[test]
fn test_cif5_adr_and_docs_describe_the_single_build() {
    let decisions = read("AI/DECISIONS.md");
    let adr = decisions
        .lines()
        .find(|l| l.contains("Fedora Package Built Once in CI"))
        .expect("AI/DECISIONS.md must record ADR \"Fedora Package Built Once in CI\"");
    for needle in [
        "#789",
        "--skip-build",
        "CIF1",
        "item (2) of ADR \"CI Wall Time\"",
        "Release Harnesses Always Rebuild",
    ] {
        assert!(
            adr.contains(needle),
            "ADR \"Fedora Package Built Once in CI\" must mention `{needle}`"
        );
    }
    let ci_doc = read("Docs/CI_CD_AND_SECURITY.md");
    assert!(
        ci_doc.contains("test_packages.sh --skip-build"),
        "Docs/CI_CD_AND_SECURITY.md must describe the distro-deploy reuse of the built RPM"
    );
    let ci = read(CI);
    let banner_start = ci.find("# Job 9:").expect("distro-deploy banner");
    let banner =
        &ci[banner_start..ci[banner_start..].find("distro-deploy:").unwrap() + banner_start];
    assert!(
        banner.contains("--skip-build"),
        "the distro-deploy banner must explain the --skip-build reuse"
    );
}
