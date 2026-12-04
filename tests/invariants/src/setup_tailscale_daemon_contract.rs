//! GitHub #630 (SETBC-01): setup compares the Tailscale floor with the running `tailscaled`
//! (`tailscale version --daemon`, `Daemon:` line), not with the CLI client, which can be newer
//! than a daemon that was not restarted. The function is run on its own with a stub
//! `tailscale` on `PATH`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "Contract tests utilize direct assertions"
)]

use std::path::{Path, PathBuf};
use std::process::Command;

/// Removes the stub directory when the test ends.
struct DirGuard(PathBuf);

impl DirGuard {
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for DirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn repo_root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

/// Runs setup.sh's `tailscale_version` with a stub printing `stub_output` for
/// `tailscale version --daemon` and failing for anything else.
fn detected(tag: &str, stub_output: &str) -> String {
    let dir_path =
        std::env::temp_dir().join(format!("soos_ts_daemon_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir_path);
    std::fs::create_dir_all(&dir_path).unwrap();
    let dir = DirGuard(dir_path);
    let stub = dir.path().join("tailscale");
    std::fs::write(
        &stub,
        format!(
            "#!/bin/bash\n[[ \"$1 $2\" == \"version --daemon\" ]] || exit 9\nprintf '%s' '{stub_output}'\n"
        ),
    )
    .unwrap();
    std::fs::set_permissions(&stub, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let setup = repo_root().join("scripts/setup.sh");
    let script = format!(
        "set -euo pipefail\nQUERY_TIMEOUT_S=5\n\
         source <(sed -n '/^run_bounded() {{/,/^}}/p;/^clean_value() {{/,/^}}/p;/^tailscale_version() {{/,/^}}/p' '{}')\n\
         tailscale_version",
        setup.display()
    );
    let out = Command::new("bash")
        .arg("-c")
        .arg(script)
        .env("PATH", format!("{}:/usr/bin:/bin", dir.path().display()))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn test_setbc01_daemon_version_is_compared_not_the_client() {
    let out = "Client: 1.104.7\n  tailscale commit: x\n  long version: 1.104.7\nDaemon: 1.98.0\n";
    assert_eq!(detected("daemon", out), "1.98.0");
}

#[test]
fn test_setbc01_unanswered_daemon_is_unknown() {
    assert_eq!(
        detected("unanswered", "Client: 1.104.7\n  long version: 1.104.7\n"),
        "unknown"
    );
}

#[test]
fn test_setbc01_bare_version_line_is_kept() {
    assert_eq!(
        detected("bare", "1.102.4\n  tailscale commit: stub\n"),
        "1.102.4"
    );
}

#[test]
fn test_setbc01_setup_runs_only_tailscale_version() {
    let setup = std::fs::read_to_string(repo_root().join("scripts/setup.sh")).unwrap();
    assert!(setup.contains("tailscale version --daemon"));
}
