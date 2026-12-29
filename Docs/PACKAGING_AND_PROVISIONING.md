# System Provisioning, Packaging & Distribution Guidelines — soos

## 1. Architectural Scope & Purpose

This document details the system provisioning, installation, uninstallation, distribution-specific PAM integrations, and user group management for the `soos` local facial biometric authentication subsystem.

All installation and provisioning workflows adhere strictly to the threat model and operational invariants defined in `AI/ARCHITECTURE.md` §5 (Distribution Adaptation) and §10 (Daemon Hardening).

---

## 2. Directory Hierarchy and Security Invariants

The `soos` installation script (`scripts/install.sh`) guarantees the following filesystem hierarchy and permissions:

| Path | Mode | Owner:Group | Purpose | Invariant Reference |
|---|---|---|---|---|
| `/usr/libexec/soos/soos-daemon` | `0755` | `root:root` | Privileged background daemon binary | §10 Daemon Hardening |
| `/usr/bin/soos-enroll` | `0755` | `root:root` | Biometric enrollment CLI | §8 Monorepo Structure |
| `/usr/bin/soos-admin` | `0755` | `root:root` | Non-biometric diagnostic & admin CLI | §8 Monorepo Structure |
| `/usr/bin/soos-cli` | `0755` | `root:root` | Terminal entry point: a menu, and `soos-cli admin\|enroll ARGS`, which runs the sibling `soos-admin\|soos-enroll ARGS` of the same directory unchanged (never setuid, no polkit action; optional artifact of `install.sh`, GitHub #832 PR 2, `Docs/SOOS_CLI_CRATE.md`) | §8 Monorepo Structure |
| `/lib/security/pam_soos.so` (or arch/distro equiv) | `0644` | `root:root` | PAM shared object module | §5 PAM Crate & ABI |
| `/etc/systemd/system/soos-daemon.service` (live `install.sh`; native packages: `/usr/lib/systemd/system/soos-daemon.service`) | `0644` | `root:root` | Hardened systemd service unit (`Group=soos`, `StateDirectory=soos`) | §10 Systemd Sandboxing |
| `/var/lib/soos/` | `0755` | `root:root` | Persistent base state directory | §9 Privacy & Persistence |
| `/var/lib/soos/biometrics/` | `0700` | `root:root` | Encrypted biometric vector templates | §9 Biometric Templates |
| `/var/lib/soos/evidence/` | `0700` | `root:root` | Opt-in encrypted intrusion snapshots | §9 Evidence Snapshots |
| `/var/lib/soos/models/` | `0755` | `root:root` | Attested ONNX machine learning models | §7 Models & Pipeline |
| `/usr/libexec/soos/provision-master-key` | `0755` | `root:root` | First-install master key provisioning helper (shared by `install.sh` and all package scriptlets) | §9 Biometric Templates |
| `/var/lib/soos/master.key` | `0600` | `root:root` | 32-byte cryptographic AES master key, generated **on the target host only** (never inside a package or staging tree) | §9 Biometric Templates |
| `/run/soos/` | `0750` | `root:soos` | Runtime Unix Domain Socket directory | §4 IPC Protocol & Sockets |

---

## 3. Installation Script (`scripts/install.sh`)

### 3.0 One-Command Setup (`scripts/setup.sh`, GitHub #372)

**The command for a person is `./setup.sh`** (GitHub #901; ADR 2026-12-23 "One Command, One Screen: `./setup.sh`"; matrix
SSC1–SSC40): one screen, written in bash so that it opens on a PC where nothing is installed, with no installation logic
of its own. It runs `scripts/setup.sh` (the engine, the rest of this section) with its output in
`${XDG_STATE_HOME:-~/.local/state}/soos/setup.log` (0600, a new file at each run), and says "soos is ready" (exit 0) once
the daemon runs and the lock screen is prepared. It never asks for a face: a PC may have no camera, and the last page
opens the soos app, where the face is added. It takes only `--help` and the five directory options; it exits 2,
changing nothing, as root, over SSH or without a terminal. The `sudo` prompt, the Tailscale sign-in link and the pairing
code go straight to the terminal, never to the log. The `sudo` ticket is kept alive while the screen is open and dropped
when it closes, except after a PAM edit that could not be restored: the repair needs it.

The phone questions ("Add your phone?", then only your own devices or the whole Internet) are skipped only for a
`remote.toml` that setup wrote: a regular, readable file whose first line is the marker of setup and that holds
`allow_funnel = true` or `false`. For any other file (the template of `scripts/install_remote.sh`, your own file) both
are asked, and the answer goes to every run of the engine as `--funnel on|off` (GitHub #934). When there is no file, the
run that installs Tailscale does not carry the answer; no account is known then, and Funnel stays off. A file that the
engine does not write (it, its folder or `~/.config` is a symbolic link or belongs to another account, it cannot be read,
or others can write to its folder) is not asked about: the screen gives the reason and leaves the phone out. "Later"
leaves the file and the companion as they are.

The screen has the look of the desktop app. It needs 20 rows and 60 columns, and 36 rows for the pairing code. With
`NO_COLOR=1`, without UTF-8 or on a Linux console it is plain text in the terminal's own colours.

The engine serves it in five ways. `--progress` (internal) passes `CARGO_TERM_PROGRESS_WHEN=always` and
`CARGO_TERM_PROGRESS_WIDTH=80` to the workspace build, so its log carries the done/total counter, and asks for root
with `sudo -n` or `doas -n`, so that a lost ticket fails instead of asking under the progress bar. With it the `pam`
phase needs no face template: until a face is added, the daemon refuses at once without waking the camera and the
password prompt follows. Without `--progress` the phase still wants the face first. A companion that waits for its
Tailscale identity installs the packages that read it (`jq`), and with `--progress` a companion option given before Tailscale is
signed in waits for the next run instead of stopping this one. `--progress` also keeps Funnel off as long as neither
`--funnel` nor the file says otherwise (GitHub #934). A failed package install on the debian and fedora families refreshes the package index once and tries again, and apt waits up to 10
minutes for its lock; Arch is never refreshed, because a refresh without a full upgrade is unsupported there.

**A PC without a usable camera.** `scripts/wait_daemon_ready.sh --optional-camera /dev`, used by the installer and the
engine, accepts a daemon that lacks only its camera: at once when `/dev` holds no `video*` node, else at the end of the
wait, with a warning. `soos-admin status` still reports it as not healthy. Without a face, the PAM prompts still show
"Looking for face..." and "Face not recognized." before the password.

`scripts/setup.sh` is the engine of every source install and its scriptable entry point (PR 1 of #362; ADR 2026-10-13 "One-Command Setup `scripts/setup.sh` and Default-On Installer Profile"; matrix SET1–SET19). Since PR 2 (GitHub #400; ADR 2026-10-15 "Setup User Phase: Phone Companion Profile With Default-On Features"; matrix SET20–SET39) it also sets up the phone companion (see "Phone companion" below). Since PR 6 of #352 (GitHub #432; ADR 2026-10-18 "Installer Opt-In of the Lock-Screen Adapters and the Shipped Widget Build"; matrix LKI1–LKI12) it also opts you in to the lock-screen widget (see "Lock screen" below). Distribution packages will later ship it as `/usr/bin/soos-setup`. It orchestrates the hardened scripts of this section and never replaces them.

```bash
./scripts/setup.sh --dry-run          # detect and print the plan; no write, no sudo, no build
./scripts/setup.sh                    # interactive: confirm the plan with y
./scripts/setup.sh --yes --no-enroll  # non-interactive (required without a terminal)
./scripts/setup.sh --tailscale-login you@example.com --rp-id mypc.tail1234.ts.net
                                      # face install plus the phone companion (remote unlock and
                                      # the camera view over Funnel stay off unless asked)
./scripts/setup.sh --no-remote        # face install only
./scripts/setup.sh --no-tailscale     # never change Tailscale: serve or funnel stays printed
```

**Tailscale exposure (PR B of #362; ADR 2026-12-18 "Setup Exposes the Phone Companion Through Tailscale"; matrix STX1–STX24).** Every Tailscale change goes through `scripts/setup_exposure.sh`; `setup.sh` itself runs only `tailscale version`. Detection (also in a dry run, as the user) reads `tailscale status --json --peers=false` and `tailscale serve status --json`: without `--tailscale-login`/`--rp-id` and without a configured identity, the node name and the account of this PC are used (confirmed Y/n interactively; never printed; a configured value that differs is used with a warning). The root half then, as its last step after `setup.json`: installs Tailscale when missing (Arch package; Debian, Ubuntu and Fedora through Tailscale's repository, the key downloaded as the user and checked against the pinned fingerprint by both halves), enables `tailscaled.service` when stopped, signs in with `tailscale up` only when there is a terminal (Tailscale prints the link itself; bounded to 10 minutes), and publishes `unix:/run/user/<uid>/soos-remote/remote.sock` with `tailscale funnel --bg --yes` (when `allow_funnel` is on and the first-time y/N question is answered y, or with `--yes`) or `tailscale serve --bg --yes`. It never replaces a foreign handler on HTTPS port 443, never exposes with `--only-phase`, a user-managed `remote.toml` or a socket outside `/run/user/<uid>`. After a Funnel exposure the user checks the public ingress through Tailscale's own name servers and `curl --resolve`; a Funnel that closes every connection is reconnected once (`tailscale down`, `tailscale up`) only with consent (asked Y/n, refused by `--no-tailscale-recover`, never over an SSH session from the tailnet). After the companion phase the user half re-reads the live state: a Funnel that does not answer HTTP 200 from the Internet, a down node or a missing handler ends with **exit code 8** (earlier failures keep their code). At the end of an interactive run at the PC (no `--yes`, local seat, companion set up), setup first installs the Android app on a phone connected over USB, then, with its own handler published, prints the phone steps (Tailscale VPN on, scan, **Open in the soos app**) and runs `soos-remote phone` directly on the terminal: the pairing QR code of a fresh one-time code, never through a pipe, a variable, a log or a file. Scanning it creates the passkey on any phone, iPhone or Android; on Android, **Open in the soos app** then opens the app or downloads it (owner decision of 2026-12-13, GitHub #707/#735; matrix STX24, SPP1–SPP4). **USB install of the Android app** (`scripts/setup_android_app.sh install`, the only file of the setup chain that fetches the APK; `setup.sh` itself still downloads nothing). Only when `adb` is already installed (setup never installs it or the Android SDK) and `adb devices -l` (bounded to 10 s) lists exactly one authorized USB phone; as you, never as root. Setup reads the pinned signing certificate `BUILT_IN_ANDROID_CERT_FINGERPRINT` from `crates/remote/src/lib.rs`, downloads `soos-android.apk` and `soos-android.apk.sha256` from the latest GitHub release of soos-security/soos (HTTPS only, redirects included, no `~/.curlrc`, at most 32 MiB and 120 s each) into a private temporary directory, checks the SHA-256, and requires `apksigner verify --print-certs` to report one signer whose certificate SHA-256 is the pinned one; only then it runs `adb install -r`. Setup never parses the APK signature block itself: without `apksigner` the USB install is skipped. Every other case (no phone, USB debugging not allowed, several phones, an all-zero placeholder fingerprint (the checkout pins the owner's release key since 2026-12-22, GitHub #735), no release yet, a checksum or signer mismatch, a failed install) is one `[SKIP] android app: <reason>` line and never changes the exit code; the QR code still follows.

Run it as yourself from the checkout. It escalates with `sudo` (or `doas`) at most twice: once for the package manager and once to run its own root half (`--system-phase`); `sudo` resets the environment, so the root half receives everything (user, artifact directory, local-seat verdict) as arguments. Started as root (`sudo ./scripts/setup.sh`), it needs the invoking user (`SUDO_USER`, `DOAS_USER`, `PKEXEC_UID`) or `--user`, and builds through `runuser` as the invoking user or the checkout owner. **The build never runs as root.**

| Phase | Runs as | What it does | "Already done" when |
|---|---|---|---|
| detect | user | distribution (os-release parsed, never sourced), package manager, systemd, display manager, Tailscale version (`tailscale version` only), session (local seat or not), `/dev/video*` count, target and build user | — (read-only) |
| packages | root | installs the packages of `check_build_deps.sh --print-packages build|models|gui` (and `companion` when the companion runs) that the package manager reports missing (`apt-get install -y --no-install-recommends`, `dnf install -y`, `pacman -S --needed --noconfirm`); never adds a repository, never removed by a rollback; then every `REQUIRED_TOOLS` command of the requested groups must resolve (see "Preflight dependency matrix" below) | nothing missing |
| toolchain | build user | `scripts/install_rustup.sh` (verified `rustup-init`) | `cargo` found |
| build | build user | `cargo build --release --locked --workspace` with `SOOS_BINDIR=<prefix>/bin`, explicit `PATH=~/.cargo/bin:$PATH` (no login shell: `install_rustup.sh` never edits profiles); started as root, under `env -i` with an allow-list (`HOME`, `USER`, `LOGNAME`, `PATH`, `LANG`, `LC_ALL`, `TERM`, proxies), so root's `CARGO_HOME`/`RUSTUP_HOME`/`RUSTFLAGS` never leak; started as the user, every inherited `CARGO_*` and `RUST*` variable is removed (`CARGO_BUILD_TARGET`, `RUSTFLAGS`, `CARGO_HOME`, `RUSTUP_HOME`, `RUSTUP_TOOLCHAIN` …); both flows set `RUSTC_WRAPPER=` and `RUSTC_WORKSPACE_WRAPPER=` empty, which overrides any configured wrapper; the preflight refuses a `.cargo/config` or `.cargo/config.toml` in the checkout or any parent directory, and accepts the build user's own `~/.cargo/config*` (checked on every run) only while it is owned by the build user or root, not group- or other-writable and not a symbolic link (GitHub #621) | incremental (cargo rebuilds nothing) |
| system | root | `scripts/install.sh --start --artifact-dir <target>/release --distro <family> --pam-dir <dir>` (its own preflight, journal and rollback) | every installed file equals its source (binaries, PAM module, unit, provision helper, PAM template of the family), `master.key` and the `soos` group exist, `download_models.sh --check-only` passes, the unit is enabled and active; `--reinstall` forces it |
| access | root | `soos-admin add-user <user>` (log out and back in afterwards) | the user is in `soos` |
| presence | root | `--presence off` creates `<sysconfdir>/soos/presence.disable`, `--presence on` removes it; without the option the current state is kept and reported (the daemon default is on). soos-daemon (and `soos`) read only `/etc/soos/presence.disable`, so the step is reported done only when `<sysconfdir>` is `/etc`; with another `--sysconfdir` the file is still written as setup's record (state file and rollback unchanged), but every plan, phase and summary line says `not applied` and prints the exact command for `/etc/soos/presence.disable` (`sudo touch` or `sudo rm -f`; GitHub #453) | flag already as requested (with another `--sysconfdir`: still `not applied`) |
| absence lock | root | Only with `--absence-lock on\|off` (`--absence-lock-delay <s>` only with `on`; GitHub #811, ADR 2026-12-12 "Presence Absence Lock (Maximum Security Mode)", amendment of 2026-12-18): runs `soos-admin absence-lock` on `<sysconfdir>/soos/daemon.toml` (its managed block; setup never writes the keys itself), checks the file with `soos-daemon --check-config`, restarts soos-daemon and waits until it is ready; a backup copy (the file's own mode and owner) restores the file byte for byte and atomically (never through a link), or removes the file the step created, on any failure, a later rollback or a signal, and is removed when the root half exits. Runs after the camera view (daemon) step of a full run and after the presence step of `--only-phase presence`. With `on` it prints the costs (camera and LED on while unlocked, CPU and battery, false locks in poor light) and `soos-enroll presence on --username <user>` (the mode watches only accounts with presence on). A non-`/etc` `--sysconfdir` or a symbolic link is `not applied` with the exact command | file already as requested (`already done`, no restart) |
| sonar | root | Only with `--sonar on\|off`, or with `--absence-lock off` when `daemon.toml` holds the sonar block of soos-admin (GitHub #819 PR 4, ADR 2026-12-19 "Experimental Ultrasonic Sonar Presence Sensing", amendment "PR 4"): runs `soos-admin sonar` on `<sysconfdir>/soos/daemon.toml` (its managed block; `on` needs the absence lock on; setup never writes the keys itself), checks the file with `soos-daemon --check-config`, restarts soos-daemon, and restores the file byte for byte on any failure, like the absence lock step. `off` runs before the absence lock step and `on` after it. Experimental and off by default; with `on` it prints the consent warning (some young people and most pets hear the 18-21 kHz tones) and the owner's steps: `soos-sonar-helper --calibrate` away from the desk, then `systemctl --user enable --now soos-sonar-helper.service`; setup never plays a tone and never starts the user helper. A non-`/etc` `--sysconfdir` or a symbolic link is `not applied` with the exact command | file already as requested (`already done`, no restart) |
| key unlock | root | Only with `--key-unlock <mode>` (`--key-plain-stick on\|off` only with it; GitHub #817 PR 5, ADR 2026-12-18 "Physical Security Key Sandbox Drop-ins and Review Follow-ups", amendment of the second part): runs `soos-admin key-unlock` on `<sysconfdir>/soos/daemon.toml` (its managed `[hwkey]` block; the mode list and the plain-stick rule are soos-daemon's, setup only checks the name's form), checks the file with `soos-daemon --check-config`, installs `packaging/hwkey/hwkey-fido2.conf` and `hwkey-stick.conf` as `<sysconfdir>/systemd/system/soos-daemon.service.d/50-soos-hwkey-fido2.conf` and `50-soos-hwkey-stick.conf` only while their option is on (soos-admin reports which, `lock_on_removal` included) and removes them otherwise, runs `systemctl daemon-reload` when a drop-in changed, restarts soos-daemon and waits until it is ready; backups of the three files restore them byte for byte and atomically on any failure, a later rollback or a signal. Runs after the absence lock step of a full run and of `--only-phase presence`. Never asks for a PIN and never writes a pad: it prints `soos-admin key enroll` (and `enroll-stick ... --accept-copy-risk`), the timeout note and, with the plain stick, its copy warning (no stronger than the face alone against the owner's own processes). A non-`/etc` `--sysconfdir`, a symbolic link, or an existing drop-in of either name without the packaged marker line `# soos-daemon drop-in: ` (an administrator's own file, never overwritten or removed) is `not applied` with the reason and the exact commands. With `key_only` and `key_and_face` it warns that the face alone no longer unlocks and that presence auto-unlock is off in the mode (soos-daemon never lets presence unlock then; the absence lock still locks), so until a key is enrolled only the password unlocks. When a restore itself fails the FAIL line says `NOT restored` and the journal entry is kept, so the rollback retries it (the absence lock step does the same) | file and drop-ins already as requested (`already done`, no restart) |
| eye model | root | Only with `--eye-model on\|off` (GitHub #881, ADR 2026-12-19 "Eye-State Model for the Double-Blink Intent Signal", amendment "Setup download"), or to keep a model setup attested when a reinstall replaced the deployed manifest. `on`: `scripts/download_models.sh --optional-only mediapipe_face_landmarker_v2` downloads Google's MediaPipe Face Landmarker v2 bundle (about 3.8 MB) over HTTPS from `https://storage.googleapis.com/mediapipe-models/` only (setup refuses any other source in `models/optional_models.toml`), bounded by its pinned size, into a temporary file, checks its pinned SHA-256 (any other file is discarded) and installs it root-owned `0644` in the models directory; setup then appends the opt-in table in a managed block to the deployed `manifest.toml`, atomically and only after `download_models.sh --check-only` verified every model of the candidate manifest, and restarts soos-daemon. `off` removes the block and the file. Journaled: any failure restores the manifest and the models directory, nothing is attested and the double blink stays refused. A table appended by hand (no managed block) is never changed. The keep case after a reinstall never downloads: it verifies the file already there, or reports it and attests nothing. Setup never edits `daemon.toml` here (`presence_intent` stays the owner's setting) | block present and the file verified (`already done`, no download, no restart) |
| lock widget | root | `--lock-widget off` creates `<sysconfdir>/soos/lockwidget.disable` (mode 0644; the GNOME extension's kill switch), `--lock-widget on` removes it; without the option the current state is kept and reported (default on: no file). The extension reads only `/etc/soos/lockwidget.disable`, so the step is reported done only when `<sysconfdir>` is `/etc`; with another `--sysconfdir` the file is still written as setup's record, but every plan, phase and summary line says `not applied` and prints the exact command for `/etc/soos/lockwidget.disable` (`sudo touch` or `sudo rm -f`; GitHub #451) | flag already as requested (with another `--sysconfdir`: still `not applied`) |
| verify | root | `scripts/wait_daemon_ready.sh --timeout 30`, then `soos-admin camera list` (metadata only) | — (always checked) |
| enrollment | root | only from a **local seat**, with a camera and no template, and only for the user of this session unless `--enroll-other-user` is given (GitHub #620): stops `soos-daemon` (it owns the camera), runs `soos-enroll --biometrics-dir … --key-file … --models-dir … enroll --username <user>`, starts the daemon again and waits for it | the template `<uid>.cbor.enc` exists |
| camera view (daemon) | root | only with the companion's camera view on, and only when `<sysconfdir>` is `/etc` (soos-daemon reads only `/etc/soos/daemon.toml`; otherwise the change is printed and reported `manual (not applied)`): creates `/etc/soos/daemon.toml` holding only `[preview] enabled = true`, `allowed_uids = [<uid>]`, `remote_view = true` (mode 0644, never replacing a file), validates it with the installed `soos-daemon --check-config --config /etc/soos/daemon.toml` (bounded by 10 s; a refusal removes the file again without restarting the daemon, exit 1; GitHub #441), restarts the daemon and waits for it; an existing `daemon.toml` is never edited (the change is printed) | the file is setup's own, or its `[preview]` table already allows the view |
| pam | root | after the enrollment, on by default with no question (owner decision of 2026-12-13; ADR 2026-12-18 "Setup Activates the Distribution PAM Profile by Default"; matrix SPA1–SPA12): see "PAM activation" below; `--pam off` skips it | `scripts/pam_stack_probe.sh` reports `active` |
| state | root | writes `<localstatedir>/lib/soos/state/setup.json` | content unchanged |
| lock screen | user (never root) | after the root half (0 or 3): from a local seat with a GNOME desktop, when the target is the user of this session, `gnome-extensions enable soos-lockscreen@soos` (for another `--user` account the command is printed for that account's own session, GitHub #624) (bounded; a refusal prints the command and never fails setup); the swaylock-plugin `--command` line and the hyprlock append line are printed, never written | the extension is already in `gnome-extensions list --enabled` |
| companion | user (never root) | phone companion after the root half: `remote.toml`, `scripts/install_remote.sh`, validation, user units (see below) | configuration unchanged, installed files unchanged, units enabled and running |

**Retrying the enrollment alone (GitHub #707, third slice; matrix SET44).** `./scripts/setup.sh --only-phase enrollment` retries a failed face enrollment on an installed soos without the other phases. `--only-phase` takes an allow-list of phase names, `enrollment`, `companion`, `lockscreen`, `access`, `presence` or `lock-widget` (any other value exits 2; the others are described below). It runs the `verify` phase (daemon ready, camera report) and the `enrollment` phase exactly as a full run does (local seat, camera, the other-user rule, the daemon stopped and started again on every path, `already done` when a template exists), then writes the state file as a full run does: the sticky keys (`group_added_by_setup`, `presence_flag_created_by_setup`, `lock_widget_flag_created_by_setup`) are kept, `enrolled` follows the template, and `presence`, `lock_widget` and `pam_stack` are recomputed from the live system (flag files, PAM stack probe); this run changes none of those itself. The package, toolchain, build, system, access, presence, lock-widget, push-sender, camera-view, lock-screen and companion steps do not run, and it escalates once. It resolves no build user, no cargo target directory and no package group, and its root half takes no `--artifact-dir`. It needs `<prefix>/bin/soos-enroll` (otherwise exit 2: run setup without `--only-phase` first). Only `--yes`, `--dry-run`, `--user`, `--enroll-other-user`, `--distro` and the directory options go with it; any option of another phase (`--no-enroll`, `--reinstall`, `--skip-packages`, `--presence`, `--lock-widget`, `--no-remote`, a companion option) exits 2 before anything runs. Exit codes are those of a full run (0, 2, 3, 70, 129–143). The setup wizard (`soos-setup`, `Docs/SETUP_TUI_CRATE.md`) uses it for "Retry enrollment only".

**Retrying the phone companion or the lock-screen step alone (GitHub #707.8; matrix SET45–SET47; ADR 2026-12-12 "Setup Phase Model: Explicit Phase Inputs and an Enumerated `--only-phase` Allow-List").** Both are user phases: they run as the session owner, never as root (exit 2 when setup is started as root or with `--system-phase`), and never escalate. Neither installs a package, builds the workspace, or runs `install.sh`, `soos-admin`, `soos-enroll` or a system unit change, and neither reads or writes the state file. `./scripts/setup.sh --only-phase companion --tailscale-login <you@example.com> --rp-id <pc>.<tailnet>.ts.net` retries a failed phone companion (exit 5) on an installed soos. It takes the companion options besides `--yes`, `--dry-run`, `--user`, `--distro` and the directory options. It computes the companion plan again from those options and `remote.toml`, as a full run does, prints that plan, then runs the companion phase unchanged (its own backup, rollback and traps). It keeps the build-side preflight (build user, cargo target directory owner, cargo configuration ancestors) because `scripts/install_remote.sh` builds `soos-remote` with cargo. Before any change it refuses (exit 2) in these cases: soos is not installed ("run setup without --only-phase first"); the companion would be skipped (nothing to retry); and, each with "run the whole setup instead (./scripts/setup.sh without --only-phase), which also sets up the phone companion": the user is not in the `soos` group; there is no cargo for the build user; push is on and `soos-push-sender@<uid>.socket` is not enabled and listening (its units installed); or the camera view is on and the daemon `[preview]` side is absent. Those two root steps belong to a full run: the companion retry never escalates (owner decision of 2026-12-12). When the camera view is on and `daemon.toml` exists but the user cannot read it, the refusal says so and sends the user to the whole setup, whose system phase reads the file as root; it never points back to `--only-phase companion`, which would refuse again for as long as the file stays unreadable. Its exit codes are 0, 2, 5 and 129–143. `./scripts/setup.sh --only-phase lockscreen` runs the lock-screen step alone, for example after logging out and back in so that GNOME Shell loads the system extension. It takes only `--yes`, `--dry-run`, `--user`, `--distro` and the directory options, and it needs an installed soos. It reads the lock-widget state from the root-owned `<sysconfdir>/soos/lockwidget.disable` that the system phase wrote (`--lock-widget` is refused with it), and exits 0. Packages, toolchain, build, system, push sender and the camera view daemon side stay refused alone; the ADR gives the reasons. The setup wizard uses `--only-phase companion` for "Retry the phone companion only".

**Retrying a root flag phase alone (GitHub #707.8 second PR; matrix SET48–SET51; ADR 2026-12-12 "Setup Root Flag Phases Retried Alone With a Phase-Scoped Journal").** `./scripts/setup.sh --only-phase access`, `--only-phase presence [--presence on|off]` and `--only-phase lock-widget [--lock-widget on|off]` run one root step of an installed and verified soos: socket access (`soos-admin add-user`), the presence flag or the lock-widget flag. Each escalates once (or runs its root half directly when setup is started as root with `--user`), runs that phase's function unchanged, and nothing else: no package, toolchain, build, `install.sh`, push sender, camera view, daemon check, enrollment, lock-screen or companion step, and no `--artifact-dir`. The phase has a rollback journal of its own: a failure or a signal undoes only what that phase did in this run (for example the flag and the `<sysconfdir>/soos` directory it created) and exits 1; what earlier runs did, such as the group a full run added or the other flag, is never undone. On success the state file is written as by a full run (sticky keys kept, the rest recomputed from the live system) and the run exits 0; a second run is `already done` and changes nothing. Before any change the user half, and the root half again as root, refuse when the system is not installed and verified: `soos-enroll`, `soos-admin` or `soos-daemon` missing, no `soos` group, models that fail their checksum (`download_models.sh --check-only`), or `soos-daemon.service` not enabled (exit 2 from the user half, 4 from the root half; "run setup without --only-phase first"). The build comparison of the system phase is not part of the check: it needs the build of the same run, and the system phase never runs alone. Each takes only `--yes`, `--dry-run`, `--user`, `--distro`, the directory options and its own `--presence` (with `--absence-lock` and `--absence-lock-delay`, which run the absence lock step after it, GitHub #811, and `--key-unlock` and `--key-plain-stick`, which run the key unlock step after that, GitHub #817) or `--lock-widget`; any other option exits 2. These phases are not tails of a run (the push sender, camera view, daemon check, enrollment, lock screen and companion come after them), so the setup wizard runs the full command right after a successful retry, without a second confirmation (`Docs/SETUP_TUI_CRATE.md` section 2.2).

**Read paths (GitHub #455).** The path options (`--prefix`, `--sysconfdir`, `--localstatedir`, `--runstatedir`, `--pam-dir`) are validated once (absolute, no newline) and normalised by text, never through a symbolic link: repeated and trailing slashes collapse and `.` components are dropped, so `/etc/`, `/etc//` or `//etc/./` given to `--sysconfdir` is `/etc` for every read-path comparison (`daemon.toml`, `lockwidget.disable` and `presence.disable`, the read-path rule of GitHub #453, all derived from the same normalised value); a `..` component is refused with exit 2 before any change, because resolving it by text can disagree with the kernel behind a link. A `--sysconfdir` that is a symbolic link to `/etc` is therefore not `/etc` and its steps stay `not applied`. The internal `--artifact-dir` of the root half follows the same rule and still refuses `..` when the root half is started directly. `CARGO_TARGET_DIR` may hold a `..` (a relative value such as `../shared-target` is resolved against the checkout): after the build the user half resolves such a target directory physically, as the kernel resolved it for cargo (`cd -P` and `pwd -P`, links followed; this is not a read-path comparison), and passes the root half that `..`-free `--artifact-dir`; a target directory without `..` is passed unchanged, and the ownership preflight of the target directory is unchanged. The summary's `Rescue:` command always names `/etc/soos/disabled`, the only global kill switch `pam_soos.so` (`DEFAULT_FLAG_DIR`) and soos-daemon (`DEFAULT_KILL_SWITCH_DIR`) read, whatever `--sysconfdir` says; setup never writes that file.

**Time bounds (GitHub #437).** `setup.sh` bounds its service and account calls with `run_bounded` (coreutils `timeout --kill-after=2` when available; the build, `install.sh` and `soos-enroll` are not wrapped). Read-only queries (`systemctl is-enabled`/`is-active`, `getent`, `tailscale version`) and every `systemctl --user` call of the companion use `QUERY_TIMEOUT_S` = 10 s, `loginctl` 5 s, the camera report 15 s and the readiness wait `wait_daemon_ready.sh --timeout 30`. Every `systemctl start`, `restart`, `stop` and `try-restart` of `soos-daemon.service` (rollback, EXIT trap, camera-view restart, enrollment hand-off) uses `UNIT_START_TIMEOUT_S` = 90 s: the unit's `TimeoutStartSec=60` plus a 30 s margin for a graceful stop and the job hand-off. A slow but legitimate start (model verification and inference warm-up before `READY=1`) is therefore never cut by the 10 s query bound, which used to make the camera-view step remove the `daemon.toml` it had just created. Invariant SET40 ties the constant to `TimeoutStartSec` (margin 10 to 60 s); change both together. Before anything changes, preflight also refuses a cargo target directory that holds an entry the build user does not own, with the exact `sudo chown -R <user>: <target>` fix (SET42).

**Local seat.** The user half decides: an SSH variable means remote; otherwise `loginctl show-session <XDG_SESSION_ID or self>` must report `Remote=no` and a seat; only when logind does not know the terminal's session at all (a terminal started by the user service manager) and the run is attended (a terminal on stdin, so `soos-enroll` asks `[y/N]` before it saves a face), the operator's own graphical session (`loginctl show-user $(id -un) --property=Display`, never the `--user` target's, also with `--enroll-other-user`) is checked the same way. An unattended run (`--yes` without a terminal) never borrows a desk session: the detection line says so and the enrollment command is printed (GitHub #624). A positive `Remote=yes` or seatless answer is final: an operator over SSH who runs `su - alice` while Alice is logged in at the desk never enrolls her. Started as root, only the shell's own session counts. Any doubt means "not local": enrollment is skipped and the exact command to run at the PC is printed (`sudo systemctl stop soos-daemon && sudo soos-enroll enroll --username <user>; sudo systemctl start soos-daemon`). Residual: a remotely attached tmux pane that inherited a desk session, or a mirrored desk session (VNC), can look local; the enrollment line says that a face is captured now, at this PC.

**Enrolling another account (GitHub #620, SETA-02).** The face captured at this PC is stored for `--user`. When that account is not the user of this session (user half: `id -un`; a root start and the system phase: the invoking user behind sudo, doas or pkexec), setup skips the enrollment (`[SKIP] enrollment: <user> is not the user of this session (pass --enroll-other-user when <user> is in front of the camera)`, and the same in the plan) and prints the command. `--enroll-other-user` is the explicit opt-in: the run then says that `<user>` must be in front of the camera now. Without it, an administrator who sets up another person's account never stores their own face for that account by mistake.

**State file `setup.json`** (root, `0600`, directory `0700`): format 1, fixed keys only, never a secret and no timestamp (a second identical run writes nothing):

```json
{
  "format": 1,
  "tool": "soos-setup",
  "profile": "face",
  "user": "alice",
  "group_added_by_setup": true,
  "presence_flag_created_by_setup": false,
  "presence": "on",
  "enrolled": true
}
```

Two lock-widget keys are written only away from the default, so a default file keeps exactly the content above: `"lock_widget_flag_created_by_setup": true` (sticky, once setup created `lockwidget.disable`) and `"lock_widget": "off"` (while the flag exists), both before `"enrolled"`; a missing `lock_widget` means on.

`"pam_stack": "active"` (a face rule of `pam_soos.so` in the shared stack) or `"pam_stack": "gdm"` (the only face rule is in the GDM service file) is written, before `"enrolled"`, only while the read-only PAM stack probe finds that rule (next paragraph); it is a record of what the run saw, not a setting, and any other value is refused (GitHub #623). A `setup.sh` older than this key refuses a `setup.json` that holds it ("unexpected key"): when going back to such a version, remove `<localstatedir>/lib/soos/setup.json` first (it holds opt-ins and results only, never a secret; the next run writes it again).

**PAM activation (GitHub #707; owner decision of 2026-12-13; ADR 2026-12-18 "Setup Activates the Distribution PAM Profile by Default"; matrix SPA1–SPA12; walkthrough 431).** The `pam` phase runs in the root half after the enrollment, and alone with `--only-phase pam` (which also takes `--pam`). It asks nothing. It is a skip with its reason, never a failure, unless the daemon is healthy, the user has a face template, `<pam-dir>/pam_soos.so` and the family's PAM template are installed, and the probe below answers `inactive`, `gdm-active` or `notify-only` (`active` is `already done`; `unreadable` or no answer is a skip). `setup.sh` then runs `scripts/pam_activate.sh --family <family> --sysconfdir <dir> --localstatedir <dir>`, the only script that edits the shared stack: (1) read-only checks (any unmet one is a skip, nothing changed); (2) `scripts/pam_snapshot.sh snapshot`, the pre-install store `scripts/uninstall.sh` verifies (an existing snapshot is kept; a failed one is a skip); (3) a private copy of what the step can change, in a `0700` directory under `<localstatedir>/lib/soos/state`; (4) the edit: **Arch** the four-line edit of `packaging/pam/arch/system-auth.snippet` (Docs/DISTRIBUTION_DEPLOYMENT.md §5.2), only on the stock pambase auth stack or that stack with the notification rule already in place, after a `system-auth.soos-backup` copy that `uninstall.sh` restores, written through a temporary file in the same directory with the same mode and owner and renamed; **Debian/Ubuntu** `pam-auth-update --package --enable soos soos-notify`; **Fedora/RHEL** `authselect select custom/soos <current features> --force`, only from the `local` profile the custom profile derives from, after recording `authselect current --raw` in `/etc/soos/authselect.previous` (Debian and Fedora tools manage `/etc` only: another `--sysconfdir` is a skip); (5) the post-check: the probe reports `active`, the stack file is non-empty and still holds an `auth` rule of `pam_unix.so` with the same arguments (Debian/Ubuntu: also with `try_first_pass`, which `pam-auth-update` adds once the face rule comes first; it still asks for the password). Any failure after the first change restores the private copy (or the recorded authselect selection), checks the result, and setup exits `6` with a fixed error: nothing else is rolled back, the state file is written, the lock-screen and companion steps still run. On Debian the rollback first runs `pam-auth-update --package --remove soos soos-notify`, then restores the bytes and deletes any `common-*` file the tool created; a `pam-auth-update` that leaves a locally modified stack unchanged is a skip. On Fedora the rollback also puts `/etc/soos/authselect.previous` back as it was. A failed enrollment of the same run keeps exit `3`. A restore that cannot be completed says so with the exact command. The password prompt stays and the `PAM_IGNORE` fallback is unchanged; `pam.d/gdm-password` (`soos-admin gdm`) and every other service file are never touched; NixOS is out of scope. `--pam off` skips the phase and is recorded as `"pam": "off"` in `setup.json` (written only when off); a later run without `--pam` keeps it off until `--pam on`. The dry run prints `[PLAN] pam: will run - …` or `skipped (--pam off)`.

**PAM stack probe (GitHub #623, review finding SETAB-03).** Setup no longer assumes PAM is inactive. Both halves run `scripts/pam_stack_probe.sh --sysconfdir <sysconfdir> --family <family>` (bounded by `PAM_PROBE_TIMEOUT_S` = 5 s), which parses, never runs, the family's shared auth stack: `pam.d/system-auth` (Arch), `pam.d/common-auth` (Debian, written by `pam-auth-update`), `pam.d/system-auth`, `pam.d/password-auth` and the authselect-managed `authselect/system-auth` and `authselect/password-auth` (Fedora), then for every family `pam.d/gdm-password`, the GDM service file that `soos-admin gdm enable` edits. Other per-service files are not read (`soos-admin pam check` is the per-service report). Each file must be a regular file and is read through `head -c 65536`; comments, other management groups and a `pam_soos.so` argument of another module never count, and only a rule with exactly `event=password-failed` is the password-failure notification (an unknown `event=` value runs as the face rule, as in `pam_soos.so`). Lines are assembled so that the probe can only over-report: the comment is removed from each physical line first (a backslash inside a comment never continues it), blank and comment-only lines are skipped even inside a continuation, and a backslash followed only by blanks, or by blanks and a trailing comment, still continues the line. Checked against the Linux-PAM sources (1.5 `_pam_assemble_line` in `libpam/pam_handlers.c`, 1.6 to 1.7 `_pam_line_assemble` in `libpam_internal/pam_line.c`): Linux-PAM ends a logical line at any physical line holding a `#` after its content, even after a backslash, and 1.6 and later also end it at a blank or comment-only line (1.5 skips those). In these cases Linux-PAM parses a broken rule that never runs `pam_soos.so`, while the probe may report `active`; it never reports `inactive` for a stack that runs `pam_soos.so`, the safe direction for a report. With a face rule, the detection block prints `[DETECT] PAM: active in <file>`, the enrollment plan line says the template takes effect immediately for every service that includes that stack, `[PLAN] PAM: already active - pam_soos.so in <file> ...` replaces the `[PLAN] pam: will run` line, a new enrollment warns that the template is accepted now, and the summary prints `PAM: active in <file>` (or `PAM: activated by setup in <file>` after the `pam` phase) instead of `PAM is not activated: … (<reason>)`. With the face rule only in `pam.d/gdm-password` (`soos-admin gdm enable` on a host whose shared stack has none), every one of these lines says `active for the GDM login only in <file>` and that the template is accepted at the GDM password prompt, and the summary adds that `soos-admin gdm disable` rolls it back. Without one (no rule, a commented-out rule, only the notification rule) the summary says `PAM is not activated` with the reason the `pam` phase gave, and the detection and summary lines say that neither the shared stack nor the GDM stack has a `pam_soos.so` rule; a stack file setup cannot read gives `PAM: unknown`, and a probe that gives no answer (no family, probe missing, timed out or malformed answer) gives `PAM: not checked` in the detection block and the summary, with the same caution as `unknown`. Setup itself still names no PAM stack path (invariant SET3).

`group_added_by_setup`, `presence_flag_created_by_setup` and `lock_widget_flag_created_by_setup` are sticky: they keep the record of what setup created across later runs (setup has no uninstall option; `scripts/uninstall.sh` removes the install and keeps both flags, which are configuration). The file is read with a 4096-byte bound and refused when it is a symbolic link, not a regular file, not owned by root, group- or world-writable, not in this grammar, or written for another user (format 1 holds one user: remove it to set up a second user, which loses the record of the first run). `uninstall.sh --keep-data` keeps it with the rest of `/var/lib/soos`; `--purge-data` removes it.

**Rollback.** Setup reverses only its own actions of the current run (group membership, presence flag, lock-widget flag, `/etc/soos` directory, the `daemon.toml` it created, the absence lock change of `daemon.toml`) when access, presence, lock widget, camera view (daemon) or absence lock fails, or on an interrupt (HUP, INT, QUIT, TERM). A camera-view failure is a `daemon.toml` refused by `soos-daemon --check-config` (the file is removed again before any restart, the daemon keeps running) or a daemon that does not become ready with it (the file is removed and the daemon restarted without it; if it is still not ready, setup exits 70 and rolls nothing else back); either way exit 1 with the rest of the run's own changes reversed. `install.sh` stays the authority for its files and rolls back its own failures; a committed install is kept and the summary prints `sudo ./scripts/uninstall.sh --keep-data`. A daemon stopped for the enrollment is started again on every exit path. Packages and the Rust toolchain are never removed.

| Exit | Meaning |
|---|---|
| 0 | done: every phase done, already done or skipped |
| 1 | runtime failure: setup's own changes of this run rolled back (package, toolchain or `install.sh` failures change nothing else; a group tool still missing after the package step, or `cargo` still missing after `install_rustup.sh`, stops the run before the build with `[FAIL] preflight: ...`) |
| 2 | usage or preflight error: nothing changed |
| 3 | installed, enrollment failed: nothing rolled back, retry command printed |
| 4 | the root half refused before any system change (for example an invalid `setup.json`); packages, toolchain and build of this run are kept |
| 5 | installed, but the phone companion failed: its changes of this run rolled back (configuration restored, units it enabled disabled); the face install, the binaries `install_remote.sh` installed (`scripts/install_remote.sh --uninstall`) and a `daemon.toml` the root half created (administrator file, removed by hand) are kept |
| 40 | build failed: nothing installed |
| 70 | installed, daemon not ready (after `install.sh`, the verify gate or the enrollment restart); after a skipped system phase it suggests `--reinstall` |
| 129, 130, 131, 143 | HUP, INT, QUIT, TERM: setup's own changes rolled back, daemon restarted |

**Defaults.** Setup installs the face profile (daemon, PAM module file and template, models, unit started, socket access, presence auto-unlock on, enrollment) and, when it knows your Tailscale login and node name, the phone companion with every feature on (owner decisions of 2026-10-12 and 2026-10-15; each can be switched off and on later in Settings of `soos`, or by running setup again, for example with `--password-alerts off`), except remote unlock (`allow_unlock`) and the camera view over Funnel (`camera_view_funnel`): those two stay off unless their `--remote-unlock on` / `--camera-view-funnel on` option is given, the existing `remote.toml` sets them `true`, or the owner answers yes to their own question in an interactive run (default no); a key absent from the file is never turned on for them (security review 2026-11-10, GitHub #480; ADR 2026-11-20 "Setup Leaves Remote Unlock and the Camera View Over Funnel Off"). When setup rewrites `remote.toml` it carries over `allowed_hosts` (always written as `["<rp_id>"]`), `push_previews`, `battery_status`, `lock_screen_programs`, `credentials_path`, `vapid_subject`, `poll_interval_ms`, `unlock_history` (GitHub #921, never added nor turned on) and the ten other keys that the desktop app writes (`allow_lock`, `allow_lock_funnel`, `camera_view_unlocked`, `camera_max_view_s`, `camera_fps`, `camera_width`, `camera_quality`, `locate`, `locate_funnel`, `device_bound_actions`; GitHub #920.6) after a strict validation (GitHub #597; a value outside that grammar is dropped and named); a `credentials_path`, `device_bound_actions`, `allow_lock`, `allow_lock_funnel` or `camera_max_view_s` in a spelling it cannot write back is never dropped, except five exact values that `soos-remote` refuses too (`allow_lock = "true"`, `camera_max_view_s = 9` or `301`, `device_bound_actions = ["lock"]` or `["unlock", "unlock"]`, dropped and named): it refuses the run (names the key, never its value; GitHub #935; exit 2). `soos-remote` itself treats an absent `allowed_hosts` as `["<rp_id>"]` once `rp_id` is set, so a file without the key accepts the node name only. A `remote.toml` it did not write is read by a line scanner that tracks strings, comments, arrays and inline tables across lines; any construct it cannot model keeps every feature off. It activates PAM only through the `pam` phase above (`--pam off` leaves §4 and `Docs/DISTRIBUTION_DEPLOYMENT.md` as the manual step), never changes the Tailscale configuration and never installs the Wi-Fi network lock. Limitation: started as root, `cargo` is looked up in `<build home>/.cargo/bin` and root's `PATH` only (a custom `CARGO_HOME` is not seen; run setup as the user instead). A `cargo` without `rustup` gets a warning, since it ignores `rust-toolchain.toml`.

**Preflight dependency matrix** (GitHub #362, owner decisions of 2026-10-23; ADR 2026-10-23 "One Command Without Manual Steps", part 1; matrix SDP1–SDP30). Nothing may be discovered missing in the middle of a run. `scripts/check_build_deps.sh` stays the only source of package names; it gains the group `companion` (`jq`, `dig`, `curl` for the Tailscale exposure), see §3.1. The `android` group of the planned `--android` opt-in was removed with that opt-in: the Android app is a prebuilt release APK (ADR 2026-12-11 "Android App as a Trusted Web Activity Shell With a One-QR Install", GitHub #735). `setup.sh` declares every external command it runs in the scoped table `REQUIRED_TOOLS` (`[tool]=scope`): `base` (checked with `command -v` before any change, exit 2), `family:<f>` (the package manager of the detected family, same), `escalate` (`sudo`/`doas`) and `root-start` (`runuser`) checked as before, `toolchain` (`cargo`, checked after `scripts/install_rustup.sh`, exit 1 before the build), `companion` (the tools of the requested package group, checked after the package step and before the build: a missing `companion` tool only keeps the Tailscale steps printed, any other group stops the run with exit 1 before anything is built), `optional` (never checked: the call site is guarded by `command -v`). The bounded read-only `tailscale version` is the one command without an entry (SCN3 forbids the word in any variable of `setup.sh`). Invariant SDP3 lexes `setup.sh` with the SCN lexer and fails CI on any external command word without an entry. The required CI job `setup-packages` (`tests/docker/setup_packages_test.sh`) proves every package name of every group in the repositories of the digest-pinned `ubuntu:24.04`, `fedora:40`, `fedora:44` and `archlinux` images (Arch is rolling: the pinned image is upgraded with `pacman -Syu` before any install, never refreshed with `pacman -Sy` alone, matrix SDP30) and, after installing the `companion` group, every `REQUIRED_TOOLS` command of that group.

**Lock screen** (GitHub #432, `Docs/LOCKSCREEN_WIDGET.md` §3). `scripts/install.sh` installs `soos-lockstatus` and `soos-lock-widget` (0755 in `<prefix>/bin`; optional artifacts: a build without them installs and names them), the GNOME Shell system extension `soos-lockscreen@soos` under `<prefix>/share/gnome-shell/extensions/` and `<prefix>/share/soos/lockscreen/hyprlock-soos.conf`, all journaled and rolled back; `scripts/uninstall.sh` removes them. Setup detects `swaylock-plugin`, `hyprlock` and `gnome-shell` with `command -v` only (`[DETECT] lock screen:` and one `[PLAN] lock screen` line per locker), never runs a locker and never edits a locker configuration. The GNOME enable runs only as the session owner from a local GNOME seat; started as root, over SSH or from another desktop the command is printed. With the lock widget off nothing is enabled or printed: the swaylock-plugin widget and the hyprlock label do not read the flag, so remove their `--command` argument or label to turn them off.

**Phone companion** (GitHub #400). After the root half returned 0 (or 3, enrollment failed), setup sets up `soos-remote` (`Docs/REMOTE_COMPANION.md`) **as you**, never as root: it is skipped (with the reason and the command) when setup was started as root, for another `--user`, without `XDG_RUNTIME_DIR` (no user manager), with a relative `XDG_CONFIG_HOME`, a symbolic link, a foreign or group-/world-writable `~/.config/soos`, a configuration path the unit cannot carry verbatim (a character other than letters, digits and `. _ / @ + -`), without the Tailscale login and node name, or when the systemd user manager resolves another configuration directory than setup (`systemctl --user show-environment`, bounded: another `HOME`, an `XDG_CONFIG_HOME` exported in only one of the shell and the manager, or an environment that cannot be read; GitHub #533); any companion option in such a case is refused with exit 2 before any change, except for the user manager check, which only skips the companion phase with a `[WARN]` line (even with companion options; owner decision #533 Q2 a) while the rest of setup runs with its usual exit status. A run that asks for no companion work never queries the user manager. After `scripts/install_remote.sh`, setup starts or restarts `soos-remote.service` only when its drop-in `soos-remote.service.d/soos-config-path.conf` pins the binary and the exact `remote.toml` setup validated (byte-equal render); otherwise the companion fails (exit 5, rolled back).

- **Identity**: `--tailscale-login <login>` (the one `allowed_logins` entry) and `--rp-id <pc>.<tailnet>.ts.net` (the node name, `rp_id`), else the values of a setup-managed `remote.toml`, else those of a `remote.toml` you wrote (exactly one valid `allowed_logins` entry and a valid `rp_id`, read line by line), else an interactive prompt (never with `--yes`, which then skips the companion and prints the command). Setup never reads `tailscale status`; the login is never printed.
- **Features**, all on by default: `--funnel` (`allow_funnel`), `--remote-unlock` (`allow_unlock`, a passkey per unlock), `--password-alerts`, `--push` (`push_notifications` and the `soos-push-sender@<uid>.socket` system service), `--offline-alerts` (only together with push), `--camera-view` (`camera_view` and the daemon side above), `--camera-view-funnel` (`camera_view_funnel`), `--ring` (`ring`, the find-my-PC alarm: a passkey check is asked for every ring; written next to `rp_id`, never alone), each `on|off`. `ring` is not asked and has no prerequisite among the feature keys (it needs `rp_id`, which setup always writes beside it). Re-running setup on a setup-managed `remote.toml` written before the key existed turns `ring` on and says so (`new in this version, on after this run`); a hand-written file is never edited. A key whose prerequisite is off is written off (push needs password alerts, offline alerts need push, `camera_view_funnel` needs the camera view and Funnel); an `on` whose prerequisite is off is refused with exit 2. An explicit `false` already in a setup-managed `remote.toml` (for example written by the `soos` feature tour) is kept unless its option says `on`; a key forced off by a prerequisite is kept the same way until its own `on`. `--no-remote` skips the companion.
- **`remote.toml`**: written when absent, when it is the untouched `install_remote.sh` template, or when it carries setup's marker line and strict grammar; mode 0600, temporary file and rename, the previous file kept as `remote.toml.soos-setup.bak`. The strict grammar has top-level keys only: setup never writes a table, and a file with one (an `[android]` override of the built-in Android app included) is handled as a `remote.toml` you wrote (next item), so the table is kept only in the backup (GitHub #735).
- **A `remote.toml` you wrote** (owner decision of 2026-10-23, GitHub #362): when the login and node name are known (options, else your file), setup saves it as `remote.toml.bak-<UTC>` (for example `remote.toml.bak-20261023T120000Z`; `-1` to `-9` when the name exists, then exit 5 with nothing replaced) in the same 0700 directory, then continues and says so (`[DONE] companion config: your previous remote.toml was saved as ...; setup now manages remote.toml`). The backup is created exclusively (`set -C`, `O_EXCL`) under `umask 077`, mode 0600, never through a symbolic link (a name that exists or is a link, dangling included, is skipped), compared byte for byte with your file before setup's own replaces it, and never removed by setup; a companion failure (exit 5) restores your file from it. Your explicit `false` values are kept: the seven feature keys are read at top level (before the first table header) as `key = true|false` with a bare, `"double"` or `'single'` quoted key, optional blanks and a trailing comment; a value that rule does not recognize counts as `false`, and so does a feature key named by any other top-level line setup does not parse, such as a line inside a multi-line string or array (whose `[` lines are not table headers; an escaped `\"""` does not end a basic string); a key spelled with a TOML escape (a backslash before the first `=`) turns all seven feature keys off; each such key is named once in the plan, never its value; a key below a real table header is ignored. No table is carried over, an `[android]` override included (the plan names it, see the backup; GitHub #735): it never needs Funnel any more, and setup never writes it. The plan and the result name, never print the values of, the keys setup's default profile turns on because your file did not set them and the keys and tables it does not carry over (`socket_path`, `poll_interval_ms`, `vapid_subject`, ... re-apply them in `soos` or by hand). Without a login and node name your file is left as it is (`[PLAN] companion config: kept`); a companion option is then refused (exit 2), except a `--funnel` that says what the file already says (GitHub #934). A file larger than 16384 bytes is refused in preflight (exit 2) when it would have to be saved. Symbolic links, a foreign owner or a group-/world-writable `~/.config/soos` are still refused (exit 2).
- **Install and start**: `scripts/install_remote.sh` (its own `-p soos-remote -p soos-push-sender` build, whose feature set differs from the workspace build: a second compile and memory peak on the first run; unchanged installed files are reported as up to date), then `soos-remote --config <file> passkeys list` validates the whole configuration, then `systemctl --user enable --now soos-remote.service`, which must still be active 2 s later. Units are enabled only for a configuration setup writes for the first time (and the sender when push is switched on): a unit that is not enabled on a re-run, for example disabled in `soos` or after `scripts/install_remote.sh --uninstall`, stays disabled (the command is printed).
- **Push sender** (ADR 2026-10-23 "Push Sender as a Sandboxed System Service"): with push on, the root half (`--system-phase`, internal `--push-sender on`) runs `systemctl enable --now soos-push-sender@<uid>.socket` for the session owner after `scripts/install.sh` (idempotent, journaled: the rollback of the root half disables a socket it enabled) and reports `[DONE] push sender` only once systemd reports the socket listening on `/run/soos-push/<uid>/push.sock`, the path `soos-remote` reads. The companion phase then checks that socket as the user and migrates an earlier install: an enabled or running user unit `soos-push-sender.service` is disabled and stopped (`systemctl --user disable --now`, re-enabled by the companion rollback). Setup never enables the user unit any more: on Ubuntu 23.10 and later it exits `226/NAMESPACE` (`kernel.apparmor_restrict_unprivileged_userns=1`). Kept off like the other units when push was already on and neither the socket nor the user unit is enabled. A failed companion phase keeps the socket (idle without `soos-remote`) and prints `sudo systemctl disable --now soos-push-sender@<uid>.socket`. The "system: already done" check also compares `<prefix>/libexec/soos/soos-push-sender` with the build and both template units with `<sysconfdir>/systemd/system/` when the build and the checkout have them, so a sender-only change re-runs `scripts/install.sh`.
- **Printed, never run**: `tailscale funnel --bg unix:<socket>` (or `tailscale serve --bg unix:<socket>` without Funnel; the Funnel node attribute of the tailnet policy is your step), the Tailscale version check (1.102.4 or later), opening `https://<rp-id>` on the phone, `soos-remote enroll-code` for the passkey (the code is shown only at the PC), *Enable notifications*, the resolver drop-in on hosts whose `/etc/resolv.conf` points into `/run`, `sudo usermod -aG systemd-journal <user>` when the account cannot read the system journal, and the optional `loginctl enable-linger <user>`.
- **Kept on purpose**: a setup-created `daemon.toml` stays after `--camera-view off` and after `scripts/uninstall.sh` (an administrator file; remove it by hand).

Evidence: `tests/invariants/src/setup_contract.rs` and `tests/invariants/src/setup_user_phase_contract.rs` (fake root and HOME, stub commands, restricted `PATH`, `sudo` stub with `env -i`; no root needed), `crates/remote/tests/it/setup_render_tests.rs` (the written `remote.toml` parsed by `soos-remote` itself). The camera-view daemon side writes only `/etc/soos/daemon.toml`, which the fake-root contracts cannot reach: `tests/docker/setup_root_preview_test.sh` (required CI job `setup-root-preview`, matrix SET34) runs the unmodified `setup.sh` in the pinned `ubuntu:24.04` systemd image, escalating with the real `sudo` into its root half, against the shipped `soos-daemon.service` (stand-in daemon, real `scripts/wait_daemon_ready.sh`): creation when absent (0644 root:root, restart, step done), a second run that changes nothing, an existing file or a symbolic link never followed or edited, removal with exit 1 when the daemon is not ready with the file and recovers without it, exit 70 when it stays down, and no companion after either; removal with exit 1 and no restart when `soos-daemon --check-config --config` refuses the file, and one check of the created file before the restart (cases F1, F2, GitHub #441). `tests/invariants/src/daemon_check_config_contract.rs` runs the real `phase_preview` without root against a temporary directory (stub daemon and `systemctl`), and `crates/daemon/tests/it/check_config_tests.rs` checks the real `soos-daemon --check-config` against `tests/fixtures/setup/daemon.toml`, byte-equal to the setup render. The owner's real run stays SET39.

### 3.1 Build & Runtime Dependencies (GitHub #165)

`scripts/check_build_deps.sh` is the single source of truth for these lists (`--print-packages <build|gui|models|companion> [--distro <id>]`) and, without arguments, runs a read-only build host preflight (`cargo`, `rustc`, `cc`, `pkg-config`, OpenSSL headers via `pkg-config openssl`, `security/pam_appl.h`, `libclang`). The lists were verified by `cargo build --release --locked --workspace` in bare `ubuntu:24.04`, `fedora:40` and `archlinux` containers with only these packages plus rustup.

| Group | Debian 12 / Ubuntu 24.04 | Fedora 40 / RHEL 9 | Arch Linux |
|---|---|---|---|
| **build** | `build-essential pkg-config libpam0g-dev libclang-dev clang libssl-dev` | `gcc gcc-c++ make pkgconf-pkg-config pam-devel clang-devel openssl-devel` | `base-devel clang openssl pkgconf pam` |
| **gui** (runtime, `soos` only) | `libxkbcommon0 libwayland-client0 libwayland-egl1 libegl1 libgl1 libx11-6 libxcursor1 libxi6 libxrandr2` | `libxkbcommon libwayland-client libwayland-egl mesa-libEGL mesa-libGL libX11 libXcursor libXi libXrandr` | `libxkbcommon wayland libglvnd libx11 libxcursor libxi libxrandr` |
| **models** (`scripts/download_models.sh`) | `curl ca-certificates coreutils` | `curl ca-certificates coreutils` | `curl ca-certificates coreutils` |
| **companion** (`scripts/setup.sh` Tailscale exposure: JSON, DNS, HTTPS probe) | `jq bind9-dnsutils curl ca-certificates` | `jq bind-utils curl ca-certificates` | `jq bind curl ca-certificates` |

Why each build package is needed (from the locked dependency graph):

- **C/C++ toolchain**: linking; the ONNX Runtime static library pulled by `ort-sys` needs `libstdc++`.
- **PAM headers**: `pam-bindings` (`crates/pam`).
- **libclang + clang**: `bindgen`, a build-dependency of `v4l2-sys-mit` (`crates/camera-v4l`).
- **OpenSSL headers + pkg-config**: `openssl-sys` ← `native-tls` ← `ureq`, used by the `ort-sys` build script. `openssl-src` is not vendored, so the system headers are required at build time only; no shipped binary links OpenSSL.
- **Rust toolchain**: `./scripts/install_rustup.sh` downloads `rustup-init`, verifies its pinned SHA-256 before executing it and installs the exact release of `rust-toolchain.toml` (1.98.1); see `Docs/CI_CD_AND_SECURITY.md` "Verified rustup Bootstrap". Never pipe `sh.rustup.rs` into a shell.

**ONNX Runtime download**: the `ort-sys` build script downloads prebuilt ONNX Runtime binaries during `cargo build` (network required). For offline or air-gapped builds, point `ORT_LIB_LOCATION` at a local ONNX Runtime build before running cargo.

**GUI runtime libraries** are loaded with `dlopen()` by `winit`/`glutin`, so `dpkg-shlibdeps` and friends cannot detect them. The `.deb` (which ships `soos`) declares them as `Recommends:`; `scripts/build_deb.sh` declares the linked runtime libraries (`libc6`, `libgcc-s1`, `libstdc++6`, `libpam0g`) explicitly because it does not run `dpkg-shlibdeps`.

**Model tools**: `scripts/download_models.sh` needs only `bash` (>= 4), `sha256sum` (coreutils) and, for `https://` sources, `curl` with `ca-certificates`. **Python is not required**: the manifest is parsed in bash against its fixed schema (GitHub #167). Packages do not download models; fetch them from a source checkout with `sudo ./scripts/download_models.sh`.

**Download hardening (GitHub #208)**: `models/manifest.toml` is the only source of download URLs (the former per-model fallback table is gone; the dry run prints exactly the manifest `source_url`). `curl` runs with `--proto '=https' --proto-redir '=https' --tlsv1.2 --connect-timeout 15 --max-time 900 --max-filesize`. Each model is staged in an unpredictable `mktemp` file created under `umask 077` in the target directory, its size is checked against `MAX_MODEL_BYTES` (256 MiB; the largest attested model is 136,619,444 bytes) **before** it is hashed, and a failed or interrupted run removes it. `SOOS_MODEL_MAX_BYTES` may only tighten the cap (1..`MAX_MODEL_BYTES`); any other value fails before a write.

**Expected model sizes (GitHub #269)**: every `models/manifest.toml` entry declares an optional `size_bytes` (bare decimal integer, 1..size cap; quoted, negative, zero, over-cap or duplicate values fail the manifest validation before a write). The script prints it in the dry-run plan and before each download, passes it to `curl --max-filesize` for that model (the global cap applies when it is absent), and discards a staged file whose size differs **before** hashing it (`Size mismatch ...`, exit 1). The SHA-256 remains the attestation. The Rust `ModelManifest` ignores the key.

### 3.2 Features & Capabilities
- **Fail-closed preflight (GitHub #164)**: before any change, `install.sh` checks that a live install (no `--destdir`) runs as root, that every artifact (`soos-daemon`, `soos-admin`, `soos-enroll`, `soos`, `libpam_soos.so`) exists in the artifact directory, that the directory is not a cargo `debug` profile directory, and that the model manifest and tools pass `download_models.sh --preflight`. Any failure exits non-zero (exit `2`) with nothing modified. `target/debug` is never searched implicitly.
- **Explicit release build**: `install.sh --build` runs `scripts/check_build_deps.sh` and then `cargo build --release --locked --workspace`; a failed build exits `40`. Run as root, it builds as the invoking user (`SUDO_USER`, then `DOAS_USER`, then the name of `PKEXEC_UID`) through `runuser`; when none is known (plain `su`) and the checkout is not owned by root it refuses ("Refusing to build as root ...", exit `40`, nothing built or installed): build as the checkout owner first, then install without `--build` (GitHub #308). Before the build, a read-only preflight check (GitHub #329) walks the cargo target directory (`$CARGO_TARGET_DIR`, a relative value being resolved once against the checkout, or `<checkout>/target`; the same resolved path is passed to cargo as `CARGO_TARGET_DIR`, through `SOOS_CARGO_TARGET_DIR` for the `runuser` build, GitHub #331; symlinks below it are not followed) and refuses the build, first hit in this order, when any entry is not owned by the build user (typically files left by an earlier root build, which make cargo fail with `.cargo-build-lock: Permission denied`), when a directory lacks `u+rx` or another entry lacks `u+r` (`chmod -R u+rwX <target>`), or when a directory or file lacks `u+w` (`chmod -R u+w <target>`), printing the exact fix, `sudo chown -R <user>: <target>`, `chmod -R u+rwX <target>` or `chmod -R u+w <target>` (paths quoted with `printf %q`); the run stops with `Preflight failed ...; nothing was modified.` and exit `2` before `runuser`, `cargo` or any change, also under `--dry-run`. An absent target directory, a root build in a root-owned checkout and a build user that does not resolve are not checked; a target path that exists but is not a directory, or a subtree `find` cannot fully inspect, is refused. Without `--build`, artifacts are taken from `<target>/release` (same resolution) or `--artifact-dir`.
- **Transactional install with rollback**: every created file and directory, every overwritten file (saved to a private `mktemp -d` backup directory) and the previous mode of every existing soos-owned directory it re-modes is journaled. Files are written atomically (temporary file + rename in the target directory). If any later step fails, or the script is interrupted, the journal is replayed backwards: overwritten files are restored, created files and directories are removed, changed directory modes are restored, a group created by the run is deleted, the unit is disabled if the run enabled it, and the script reports `Installation FAILED ... all changes were rolled back` with a non-zero exit.
- **System Group Provisioning**: Creates the `soos` system group if absent (`groupadd -r soos` or `addgroup --system soos`). The unit runs with `Group=soos`, so a live install without the group and without either tool fails the preflight (GitHub #211) instead of warning.
- **Cryptographic Master Key Generation (live install only)**: On a live install (no `--destdir`), delegates to `scripts/provision_master_key.sh`, which generates a 32-byte key from `openssl rand 32` or `/dev/urandom` with mode `0600` from inception if `/var/lib/soos/master.key` is absent. In staging mode (`--destdir`) **no key material is ever generated**: the tree is package content, and the key is created on the target host at first install by the shipped helper (see §7.4). A key created by a run that later fails is removed by the rollback (nothing was encrypted with it yet), and only such a key: an existing key, sealed or not, is never touched, and `install.sh` announces a plain key only when there is one (GitHub #933).
- **Binary & PAM Shared Library Deployment**: Deploys the release artifacts to their target locations. Auto-detects target architecture and PAM module paths (`/lib/x86_64-linux-gnu/security`, `/usr/lib64/security`, etc.). Pre-existing system directories (`/usr/bin`, the PAM module directory, `/etc/systemd/system`, ...) keep their mode; only directories created by the run, and soos-owned directories (§2), get their mode set.
- **Model Download & Attestation before enabling the unit**: Invokes `scripts/download_models.sh` to download and verify (SHA-256) all ONNX models cataloged in `models/manifest.toml` (or `--manifest`). A verification failure exits `60` and rolls back; the unit is never enabled without verified models.
- **Systemd Integration**: Deploys `packaging/soos-daemon.service`, and as the last step invokes `systemctl daemon-reload` and enables the unit. The unit bounds restarts (`StartLimitIntervalSec=320`, `StartLimitBurst=5`) so a daemon that cannot start does not crash-loop forever; the interval covers five starts that each time out (5 × (`TimeoutStartSec=60` + `RestartSec=2`) = 310 s ≤ 320 s), otherwise the limit would never be reached (GitHub #287, enforced by the invariant `installer_templates_contract::test_daemon_unit_start_limit_interval_covers_burst_of_timed_out_starts`), and carries `ConditionPathExists=/var/lib/soos/models/manifest.toml` (GitHub #211): until `download_models.sh` has deployed the manifest, a start is skipped (`condition failed`) instead of failing and restarting.
- **Distribution PAM template (GitHub #209)**: exactly one template family is installed, chosen by `--distro` (`auto` by default, `debian`, `fedora`, `arch`, `none`). `auto` parses (never sources) `ID` then `ID_LIKE` from the target `os-release` (`debian`/`ubuntu` → Debian `pam-auth-update` profiles, `fedora`/`rhel`/`centos` → authselect profile, `arch` → Arch snippet); under `--destdir` only the stage's `etc/os-release` / `usr/lib/os-release` is read, and with none (or an unsupported distribution) no template is installed and a warning asks for `--distro`. An unknown `--distro` value fails the preflight. `build_deb.sh` / `debian/rules` pass `--distro debian`, `build_arch.sh` passes `--distro arch`; the RPM spec installs only the authselect profile. No file is ever installed in `/etc/pam.d` (every file there is a PAM service): the Arch snippet lives in `/usr/share/soos/pam/system-auth.snippet`.
- **Start and readiness (GitHub #211)**: `--start` (live install, systemd running) starts the unit after enabling it and runs `scripts/wait_daemon_ready.sh`, which fails immediately when the models manifest is missing, waits for the daemon socket, then polls `soos-admin --format json --socket-path <sock> status` every 0.5 s until it exits 0 (`"is_healthy": true`), or lacks only its camera (`--optional-camera`, §3.0); right after a (re)start the camera is still `starting` and the first answer is unhealthy, which is not a failure (GitHub #329). One bound, `--timeout` seconds (default 30, 1..300, measured with bash `SECONDS`, plus a 1 s granularity margin), covers the socket wait and the start of the last status attempt; the worst case is about `--timeout` + 7.5 s (0.5 s poll, one 5 s attempt plus 1 s kill grace), i.e. about 37.5 s with the default (GitHub #331); each attempt runs under `timeout --kill-after=1 5` when coreutils `timeout` supports it (otherwise unbounded, with a warning), and a killed attempt prints nothing. Only the final report is printed on stdout (one JSON document): the healthy one, or on timeout the last completed one followed by `soos-daemon did not report healthy within <T> s` on stderr and, when one exists, the last non-empty `soos-admin status` stderr (at most 1024 characters, control characters printed as `?`; `status attempt killed after 5 s (no answer)` for a killed attempt). An admin binary that cannot run (exit 126 or 127) fails at once with exit 1 and `Cannot run '<admin>'`. `soos-admin status` itself bounds its `systemctl show` call to `SYSTEMCTL_SHOW_TIMEOUT_MS` = 1000 ms (`crates/admin-cli/src/status.rs`): a slow or hung `systemctl` is killed and reaped and the systemd fields read `unknown` (GitHub #331). A daemon that does not become ready exits `70` without rolling back the (committed) install. Operators can run the helper on its own after `systemctl start soos-daemon`. On a re-run over an existing install, a unit that was active is restarted on the new binaries (`systemctl restart`) and awaited the same way, with or without `--start`, and a failed re-run never disables a unit that was enabled before it (GitHub #327, §9).
- **Camera selection report (GitHub #287)**: as the last step of a live install (after the install is committed, so it can never trigger the rollback), `scripts/camera_report.sh` runs the installed `soos-admin camera list --config <sysconfdir>/soos/daemon.toml` and prints which V4L2 node `soos-daemon` would open and why. It is metadata only (no frame is captured), bounded by `--timeout` (default 15 s, 1..300, through coreutils `timeout` when present) and purely informational: no camera, a missing binary, a failure or a timeout is a `[WARN]` line and the helper still exits 0. DESTDIR staging builds never probe the build host's camera.
- **Push sender system service (ADR 2026-10-23)**: `soos-push-sender` is an optional artifact: when the artifact directory has it (the workspace build always does) it is installed 0755 as `<prefix>/libexec/soos/soos-push-sender` together with the template units `soos-push-sender@.socket` and `soos-push-sender@.service` (0644, byte-equal to `packaging/`, in the unit directory), all journaled; otherwise an `[INFO]` line names it. A running instance is try-restarted on a live install (Upgrade Lifecycle item 7 below, GitHub #606). Nothing is enabled: one instance per desktop user, `systemctl enable --now soos-push-sender@<uid>.socket` (as root; `scripts/setup.sh` does it). The units run `/usr/libexec/soos/soos-push-sender`; with another `--prefix` install.sh also writes the drop-in `<sysconfdir>/systemd/system/soos-push-sender@.service.d/prefix.conf` (0644, journaled, never through a link) that resets `ExecStart=` to `<prefix>/libexec/soos/soos-push-sender`, and removes a stale one with `/usr`; a prefix that a unit file cannot name verbatim (space, `%`, quotes, backslash, newline, an empty, `.` or `..` component) or that the sender's sandbox hides (`/home`, `/root`, `/run`, `/tmp`, `/var/tmp`, `/var/log`) is refused in the preflight. `scripts/uninstall.sh` and the package removal scriptlets delete the drop-in (the packages only when it carries the install.sh marker line). The service runs as a dynamic uid (`DynamicUser=yes`), socket-activated (`StandardInput=socket`), with the mount sandbox of the former user unit (`ProtectHome=yes` instead of `tmpfs`) plus `ProtectControlGroups=`, `ProtectProc=invisible`, `ProcSubset=pid` and no capability; it serves only the peer whose `SO_PEERCRED` uid is the instance uid.
- **Lock-screen adapters (GitHub #432, PR 6 of #352)**: `soos-lockstatus` and `soos-lock-widget` are optional artifacts: installed 0755 in `<prefix>/bin` when the artifact directory has them (the workspace build always does), otherwise skipped with an `[INFO]` line naming them (never a preflight failure, never the `INCOMPLETE` banner). The GNOME Shell system extension `soos-lockscreen@soos` (exactly `metadata.json`, `extension.js`, `stylesheet.css`, 0644, in a 0755 directory under `<prefix>/share/gnome-shell/extensions/`) and the hyprlock snippet `<prefix>/share/soos/lockscreen/hyprlock-soos.conf` (0644) are copied from the checkout. All are journaled (a late failure restores them) and a symbolic link in place of either target directory fails the run. Nothing is enabled: `scripts/setup.sh` opts the user in (§3.0). A `--prefix` other than `/usr` or `/usr/local` is warned about, since the GNOME extension trusts only `/usr/bin` and `/usr/local/bin`. The KDE Plasma 6 lock screen wallpaper `org.soos.lockscreen` (GitHub #352 item 5; exactly `metadata.json`, `contents/ui/main.qml`, `SoosCard.qml`, `SoosFeed.qml`, `once.js`, 0644, in 0755 directories under `<prefix>/share/plasma/wallpapers/`) is installed the same way and stays inert until a user picks it as the lock screen wallpaper; `scripts/setup.sh` only prints that choice (`Docs/LOCKSCREEN_WIDGET.md` §15).
- **Dedicated polkit actions (GitHub #758, GUI-08 part B)**: with the default `/usr` prefix, `install.sh` installs `packaging/polkit/org.soos.policy` as `/usr/share/polkit-1/actions/org.soos.policy` (0644, journaled, a symbolic link in place of `share/polkit-1` or its `actions` directory fails the run); `uninstall.sh` removes exactly that file (in a staging tree also the directories it emptied). The Arch and RPM recipes install the same file at the same path (RPM `%files`: `%{_datadir}/polkit-1/actions/org.soos.policy`). Its two actions, `org.soos.admin` and `org.soos.enroll`, are bound by `org.freedesktop.policykit.exec.path` to `/usr/bin/soos-admin` and `/usr/bin/soos-enroll` and ask for the administrator password on every use (`auth_admin`, never `auth_admin_keep`); with another prefix the binaries are not at those paths, so the file is not installed and an `[INFO]` line says so (`Docs/GUI_APPLICATION.md`).
- `--allow-missing` (developer use only) installs a partial artifact set and ends with an `INCOMPLETE` banner instead of the success message.

### 3.3 Supported CLI Flags
```bash
./scripts/install.sh [OPTIONS]

Options:
  -d, --destdir <DIR>      Staging destination directory (default: /)
  --prefix <DIR>           Installation prefix (default: /usr)
  --sysconfdir <DIR>       Configuration directory (default: /etc)
  --localstatedir <DIR>    State directory (default: /var)
  --runstatedir <DIR>      Runtime directory (default: /run)
  --pam-dir <DIR>          Explicit PAM module directory (auto-detected if omitted;
                           with --destdir only the stage is probed, then
                           /usr/lib/security is used with a warning)
  --artifact-dir <DIR>     Built artifacts directory (default: target/release)
  --build                  Check build dependencies, then run
                           'cargo build --release --locked --workspace'
  --allow-missing          Install a partial artifact set (developer use only)
  --allow-debug-artifacts  Accept artifacts from a cargo 'debug' profile directory
  --manifest <PATH>        Model manifest (default: models/manifest.toml)
  --skip-models            Skip model download and verification
  --skip-systemd           Skip systemctl reload and enable invocations
  --distro <FAMILY>        PAM template to install: auto (default), debian,
                           fedora, arch or none (auto reads the target os-release)
  --start                  Start the unit after enabling it and wait until the
                           daemon answers (live install only); an already active
                           unit is restarted on the new binaries even without it
  --dry-run                Run the read-only preflight and print the plan
  -h, --help               Display help message and exit
```

Install prefix and `soos` (GitHub #318): the GUI runs `soos-enroll` by absolute path through `pkexec`. That path is fixed at build time from `SOOS_BINDIR` (default `/usr/bin`, so `/usr/bin/soos-enroll`); `crates/gui-onboarding/build.rs` accepts only a normalized absolute directory made of `[A-Za-z0-9._+-]` components and fails the build otherwise. `--build` exports `SOOS_BINDIR=<prefix>/bin` (also when it drops to the invoking user through `runuser`), so `install.sh --build --prefix /opt/soos` produces a GUI that runs `/opt/soos/bin/soos-enroll`. Installing prebuilt artifacts under another prefix prints a warning: build them with `SOOS_BINDIR=<prefix>/bin` or use `--build`. Every package builder (`scripts/build_{deb,arch,rpm,packages}.sh`, `packaging/debian/rules`, `packaging/arch/PKGBUILD`, `packaging/rpm/soos.spec`) exports `SOOS_BINDIR=/usr/bin`. `pkexec` and `systemctl` are system tools and stay `/usr/bin/pkexec` / `/usr/bin/systemctl`.

PAM module directory under `--destdir`: only directories that already exist inside the stage are probed; the build host is never consulted (its `/usr/lib64` says nothing about the target). With no match, `/usr/lib/security` is used and a warning asks for `--pam-dir`. Packaging always passes it explicitly: `/usr/lib/<DEB_HOST_MULTIARCH>/security` (Debian/Ubuntu), `/usr/lib/security` (Arch), `%{_libdir}/security` (RPM).

Exit codes: `0` success, `1` usage error, `2` preflight failure (nothing modified), `40` release build failed (nothing installed), `60` model deployment or verification failed (rolled back), `70` installed but the started or restarted daemon did not reach readiness (not rolled back); any other non-zero code is the failing step's own status (rolled back).

---

## 4. Universal PAM Stack Ordering

Every shipped configuration follows the ordering of `AI/ARCHITECTURE.md` §5: only the two
`pam_soos.so` lines are added, and every other rule keeps its stock control. This is the
ordering, not a template; the verbatim per-distribution stacks are in
`Docs/DISTRIBUTION_DEPLOYMENT.md` §2–§5.

```pam
# 1. Primary biometric check: after the pre-credential gates, before the password module
auth  [success=done default=ignore]  pam_soos.so

# 2. The distribution's password module, unchanged (its success jump widened by one)

# 3. Reached strictly if the password module fails: intrusion detection event notification
auth  optional                       pam_soos.so event=password-failed timeout_ms=20

# 4. The distribution's failure accounting, unchanged (e.g. pam_faillock.so authfail, pam_deny.so)
```

The control of line 1 is per distribution, not universal: Fedora/RHEL and the GDM managed block
use `[success=done default=ignore]` as shown; Debian/Ubuntu declares
`[success=end default=ignore]`, which `pam-auth-update` rewrites into a numeric jump onto the
generated success block (GitHub #574); Arch uses `[success=4 default=ignore]`. See
`Docs/DISTRIBUTION_DEPLOYMENT.md` §2–§5 for the verbatim per-distribution stacks.

### Distribution Adaptation Matrix

#### Debian / Ubuntu (`pam-auth-update`)
- **Primary Profile**: `packaging/pam/debian/soos` installed to `/usr/share/pam-configs/soos` (Priority `260`, placed before `unix` Priority `256`).
- **Notification Profile**: `packaging/pam/debian/soos-notify` installed to `/usr/share/pam-configs/soos-notify` (`Auth-Type: Primary`, Priority `12`, control `[default=ignore]`): emitted after `pam_unix` and every other standard primary method but **before** `auth requisite pam_deny.so`, so it is reached on a wrong password only (an `Additional` profile would sit after `pam_deny` and never fire). The line is ignored whatever it returns.
- Both profiles declare `Default: no` (GitHub #316 ONB-NEW-4): they are opt-in, so a later plain `pam-auth-update --package` run by any other PAM package never enables facial authentication implicitly after `install.sh --distro debian`. The `.deb` `postinst` enables them explicitly.
- Enable command: `pam-auth-update --package --enable soos soos-notify`
- The `postinst` never passes `--force`: a locally modified stack is left untouched, and the skip (or a `pam-auth-update` failure) is reported with a `soos: WARNING:` on stderr instead of being silenced (GitHub #281, `Docs/DISTRIBUTION_DEPLOYMENT.md` §3.2).

#### Fedora / RHEL (`authselect`)
- Complete custom `authselect` profile in `packaging/pam/fedora/soos/` (derived from the Fedora 40
  `local` profile: `README` with the declared features, `REQUIREMENTS`, `system-auth`,
  `password-auth`, `nsswitch.conf`, `fingerprint-auth`, `smartcard-auth`, `postlogin`, `dconf-db`,
  `dconf-locks`). Conditionals use the `{include if "with-faillock"}` syntax of `authselect-profiles(5)`.
- Deployed to `/etc/authselect/custom/soos/`; the previously selected profile is recorded in
  `/etc/soos/authselect.previous` for rollback. The profile is never activated automatically.
- Enable command: `authselect select custom/soos with-faillock --force` then `authselect check`
  (add every other feature listed by `authselect current --raw`, such as `without-nullok`,
  `with-pamaccess` or `with-pam-u2f-2fa`: a feature left out is turned off; `--force` only when
  authselect does not manage the host yet). The profile serves local accounts only:
  `scripts/install.sh` prints the command only on a `local` or `minimal` host and warns otherwise,
  the RPM `%post` warns on `sssd`, `winbind` and `nis` hosts (GitHub #575,
  `Docs/DISTRIBUTION_DEPLOYMENT.md` §4.1).
- Validation: `./run_tests.sh authselect` (fedora:40 container, see `Docs/DISTRIBUTION_DEPLOYMENT.md` §4).

#### Arch Linux
- Universal snippet in `packaging/pam/arch/system-auth.snippet`, installed as reference material to `/usr/share/soos/pam/system-auth.snippet` (never `/etc/pam.d/soos.snippet`, which Linux-PAM would treat as a service named `soos.snippet`; `uninstall.sh` still removes that legacy file).
- `packaging/pam/arch/system-auth` is the stock pambase (`20260616-1`) `/etc/pam.d/system-auth` with exactly that edit (primary rule `[success=4 default=ignore]` after `pam_faillock.so preauth`, landing on the stock `pam_permit.so` / `pam_env.so` / `pam_faillock.so authsucc` success path so a face login resets the faillock tally — GitHub #318, Arch only —, event rule right after `pam_unix.so`, the `pam_systemd_home.so` / `pam_unix.so` jumps widened to `success=3` / `success=2`, faillock `authfail` / `authsucc` untouched); it is the reference shown in `Docs/DISTRIBUTION_DEPLOYMENT.md` §5.2 and is not installed by any package (GitHub #309).

---

## 5. Safe Uninstallation & Rollback (`scripts/uninstall.sh`)

The uninstallation script guarantees that removing `soos` will **never lock an administrator out of their system**.

### Capabilities
- **Systemd Teardown**: Stops and disables `soos-daemon.service`, removes the unit file, and issues `daemon-reload`.
- **Pre-install Snapshot**: `scripts/install.sh` records `/etc/pam.d/*`, `/etc/nsswitch.conf` and `authselect current --raw` in `/var/lib/soos/state/pam-backup` (mode `0700`, `SHA256SUMS` manifest) through `scripts/pam_snapshot.sh` before any PAM template is installed; an existing snapshot is never overwritten. A snapshot that fails part-way leaves no `state/.pam-backup.*` temporary directory, and a failed install discards a snapshot it created (it is journaled before the helper runs), so the rollback can remove `/var/lib/soos`.
- **PAM Configuration Rollback**: Restores original PAM configurations from backup (`*.soos-backup`, e.g. the `gdm-password` copy written by `soos-admin gdm enable`, which edits the file atomically), deregisters profiles from `pam-auth-update`, or — when `custom/soos` is the selected `authselect` profile — re-selects the profile recorded in `/etc/soos/authselect.previous` before removing the custom profile; the profile is kept when the record is missing or unusable (never replaced by a stock profile without the recorded features, GitHub #534) or when the selection fails. A backup is restored only when that discards no rule of the current file: the current file without its soos rules (the managed block of `soos-admin gdm enable` and every `pam_soos.so` line) must keep its active rules, in order, in the backup (comments and blank lines ignored). A stale backup, older than a rule added, changed or moved later, is kept with the file and the script exits `1` (GitHub #576); a backup whose file no longer exists is not recreated. Residual `pam_soos.so` lines are removed only under these rules (GitHub #535, #643): the stripped file equals its snapshot copy, or neither the file nor any file that includes it (`include`/`@include`, followed upwards through `/etc/pam.d`, `/usr/lib/pam.d` and `/usr/etc/pam.d`; a `substack` does not count) has a `success=N` jump, and the stripped copy (written in the PAM directory, never in `/tmp`) is complete (grep status checked, line count compared). All writes are temporary file in the same directory, checked `fsync`, rename and checked `fsync` of the directory; a failed write keeps the file (GitHub #536). The final state is verified against the snapshot, which is discarded only when identical. If a residual line cannot be removed under these rules, the file and `pam_soos.so` are kept (the module degrades to `PAM_IGNORE`, password login keeps working) and the script exits `1`.
- **Remote companion** (GitHub #557; ADR 2026-12-11 "Uninstaller Removes the Remote Companion on Request"): `scripts/install_remote.sh` installs `soos-remote` per user, and it unlocks through logind without `soos-daemon`, so removing the system install does not stop it. For every account of `/etc/passwd` (and a valid `SUDO_USER`) whose home holds the companion unit or binary (an existence test only, nothing is read or followed), the uninstaller prints the commands to run as that user, `scripts/install_remote.sh --uninstall`, then `tailscale serve reset` (or `tailscale funnel --https=443 off`), names the kept `~/.config/soos` stores (`remote.toml`, `remote-passkeys.json`, `remote-push.json`) and ends with exit status `2` instead of "cleanly uninstalled".
  - `--remove-companion` (opt-in, live system only) removes it instead: for each such account, after validating the name, a non-zero uid and an absolute home, it runs `scripts/install_remote.sh --uninstall` **as that user** through `runuser -u <user> -- env -i` (cleared environment: `HOME`, `USER`, `LOGNAME`, a fixed `PATH`, `XDG_RUNTIME_DIR=/run/user/<uid>` and the user bus). The user's own `systemctl --user` stops and disables the units; root never drives a user manager itself. When every companion file is gone the account no longer blocks the clean result (exit `0`); a failed removal, a missing `runuser` or `install_remote.sh`, or a staged root (`--destdir`: nothing is run, the plan says it acts only on the live system) keep the report and exit `2`.
  - The stores are deleted only by `--purge-data --remove-companion` together, which runs `install_remote.sh --uninstall --purge` as the user: `remote.toml`, `remote.toml.bak-*` and every `remote-*.json*` file directly in `~/.config/soos` (regular files and links only; a link is removed, its target never followed; a store moved elsewhere with `credentials_path` is not removed). `--purge-data` alone still only lists them.
  - Tailscale Serve/Funnel is never changed by root: the teardown command is printed, since the node may publish other services.
  - Residual (accepted, owner decision 2026-12-10 Q5): a companion installed under a non-standard `XDG_CONFIG_HOME` (a configuration directory other than `~/.config`) is not detected; its binary in `~/.local/bin` still is.
- **Network Lock Removal** (GitHub #365): right after the systemd teardown, before the PAM rollback, removes the opt-in polkit Wi-Fi lock `/etc/polkit-1/rules.d/49-soos-network-lock.rules` and its rfkill udev rule `/etc/udev/rules.d/72-soos-network-lock-rfkill.rules` (kept, with a warning, when the directory is a symbolic link). Neither the installer nor the distribution packages install them: an administrator does, with `sudo soos-admin network-lock install [--rfkill]`. See [`NETWORK_LOCK.md`](NETWORK_LOCK.md).
- **Binary Cleanup**: Removes `soos-daemon`, `soos-enroll`, `soos-admin`, `soos-cli`, and `pam_soos.so`.
- **Push sender, packages** (ADR 2026-10-23): the RPM `%preun` (on erase only), the Arch `soos.install` `pre_remove()` and the Debian `prerm` (`remove`) disable and stop every enabled `soos-push-sender@<digits>.socket` before the template units are removed.
- **Push sender** (ADR 2026-10-23): on a live install disables and stops every enabled `soos-push-sender@<uid>.socket` (names read from `sockets.target.wants`, only `soos-push-sender@<digits>.socket` is passed to `systemctl`) and any running instance, then removes both template units and `<prefix>/libexec/soos/soos-push-sender`.
- **Lock-screen adapters** (GitHub #432): removes `soos-lockstatus`, `soos-lock-widget`, exactly the three files of the GNOME extension directory and then the directory (kept, with a warning, when it holds other files, and never followed when it is a symbolic link), and the hyprlock snippet with its emptied `share/soos/lockscreen` and `share/soos` directories. `/etc/soos/lockwidget.disable` is configuration and is kept.
- **Data Protection**:
  - By default (or with `--keep-data`): strictly retains `/var/lib/soos/biometrics`, `/var/lib/soos/evidence`, and `/var/lib/soos/master.key`.
  - With `--purge-data`: permanently wipes all biometric data and keys, the keys first (`master.key`, `evidence.key`, overwritten and unlinked with `shred -u`, GitHub #556). If the PAM rollback is incomplete or unverified, `/var/lib/soos/state/pam-backup` (the only pre-install PAM copy) is kept and the script says so; delete it manually once the PAM stack is restored. Overwriting is best effort on journaling filesystems and SSDs: only full-disk encryption or a full disk wipe protects a disposed disk.
- **Exit status**: `0` clean uninstall, `1` incomplete PAM rollback (see the warnings), `2` the system install is removed but a per-user remote companion is still installed.

```bash
./scripts/uninstall.sh [OPTIONS]

Options:
  --keep-data              Preserve biometric templates, evidence, and master key (DEFAULT)
  --purge-data             Permanently remove /var/lib/soos and cryptographic keys
  --destdir <DIR>          Staging destination directory (default: /)
  --skip-systemd           Skip systemctl operations
  --dry-run                Display plan without disk changes
```

---

## 6. User Group Provisioning (`soos-admin add-user`)

To grant a local user facial authentication access, the user must belong to the `soos` system group:

```bash
sudo soos-admin add-user <username>
```

- Validates username against strict POSIX syntax (`^[a-z_][a-z0-9_-]*\$?$`, maximum 32 characters).
- Verifies user existence via `nix::unistd::User::from_name`.
- Dispatches `/usr/sbin/usermod -aG soos <username>`. `soos-admin` runs as root and never resolves a helper through the inherited `PATH`: `usermod`, `journalctl` (`logs`, also with a cleared environment) and `systemctl` (`status`) are spawned by the absolute paths of `crates/admin-cli/src/programs.rs`, rewritten to the system profile by `nix/package.nix` (GitHub #646).
- Fails closed on invalid usernames, unknown users, or permission failures.

---

## 7. Native Distribution Packages (deb, rpm, PKGBUILD)

`soos` provides native distribution packaging specifications and automated builder scripts supporting the three primary Linux distribution ecosystems.

### 7.1 Package Architectures & Specifications

| Ecosystem | Specification Files | Target Package Format | Installation Tool | PAM Integration Method |
|---|---|---|---|---|
| **Debian / Ubuntu** | `packaging/debian/control`<br>`packaging/debian/rules`<br>`packaging/debian/postinst`<br>`packaging/debian/prerm`<br>`packaging/debian/postrm` | `soos_<version>_<arch>.deb` | `dpkg -i` / `apt` | `pam-auth-update` profiles in `/usr/share/pam-configs/` |
| **Fedora / RHEL** | `packaging/rpm/soos.spec` | `soos-<version>-<release>.<arch>.rpm` | `rpm -i` / `dnf` | `authselect` custom profile in `/etc/authselect/custom/soos/` |
| **Arch Linux** | `scripts/build_arch.sh` (CI and release path)<br>`packaging/arch/PKGBUILD` (makepkg path, same layout)<br>`packaging/arch/soos.install` | `soos-<version>-<release>-<arch>.pkg.tar.zst` | `pacman -U` / `makepkg -si` | Snippet in `/usr/share/soos/pam/system-auth.snippet` (integrated by hand into `/etc/pam.d/system-auth`) |

### 7.2 Building Distribution Packages

Distribution packages can be built individually or collectively via the master unified package builder:

```bash
# Build all supported distribution packages
./scripts/build_packages.sh all

# Build specific package format
./scripts/build_packages.sh deb
./scripts/build_packages.sh rpm
./scripts/build_packages.sh arch

# Fast packaging using pre-compiled release artifacts
./scripts/build_packages.sh deb --skip-build
```

Generated packages are placed in `target/packages/`.

### 7.2.1 Package Metadata Source of Truth (GitHub #210)

| Field | Source | Consumers |
|---|---|---|
| Version | `version` in `[workspace.package]` of the root `Cargo.toml` | `scripts/build_deb.sh`, `scripts/build_rpm.sh`, `scripts/build_arch.sh` read it through `scripts/lib/pkg_meta.sh` (`soos_pkg_version`); `packaging/rpm/soos.spec` `Version:` and `packaging/arch/PKGBUILD` `pkgver=` are literals that must equal it |
| License | `license` in `[workspace.package]` (SPDX `AGPL-3.0-or-later`) | `.PKGINFO` of `build_arch.sh` (`soos_pkg_license`); `soos.spec` `License:` and PKGBUILD `license=()` must equal it |

- `scripts/lib/pkg_meta.sh` parses the manifest statically (no cargo, no network, no Python) and fails
  closed when the table or the key is missing. It can also be run directly:
  `bash scripts/lib/pkg_meta.sh [--manifest <Cargo.toml>] <version|license>`.
- `scripts/build_rpm.sh` refuses to package (exit `1`) when the spec `Version:` / `License:` differ
  from `Cargo.toml`; `tests/invariants/src/onboarding_packaging_contract.rs` enforces the same equality
  for the spec and the PKGBUILD on every `cargo test`.
- Every packaging cargo invocation (`packaging/debian/rules`, `soos.spec` `%build`, PKGBUILD `build()`,
  `scripts/build_*.sh`) uses `--locked`, so a package is always built from the committed `Cargo.lock`.
- The desktop app `soos` (package `soos-gui`) ships in all three formats (`.deb` through `install.sh`,
  `%{_bindir}/soos` in the RPM, `/usr/bin/soos` in the PKGBUILD), each with the deprecated alias
  `/usr/bin/soos-gui -> soos`, a relative symbolic link (GitHub #832, ADR 2026-12-18 "Two User-Facing
  Entry Points: `soos` and `soos-cli`"; the Nix package links `$out/bin/soos-gui` the same way). It is kept
  for at least one release; `scripts/uninstall.sh` removes both, and an older `soos-gui` program is replaced
  by the link (journaled, restored by the rollback). Its `dlopen()`ed runtime libraries are `Recommends:` in the
  `.deb` and the RPM and `optdepends` in the PKGBUILD (lists from `check_build_deps.sh --print-packages gui`).
- The PKGBUILD has no release tarball yet (`source=()`): run `makepkg` from `packaging/arch/` in a
  checkout, or point `SOOS_SRC_DIR` at one; `build()` and `package()` `cd` into that tree.
- Two Arch build paths, one layout (ADR 2026-10-02 "Arch Packaging Paths Proven Equivalent"):
  `scripts/build_arch.sh` stages through `install.sh` like the `.deb` and is the path CI and releases use;
  `packaging/arch/PKGBUILD` serves `makepkg` users. The Arch branch of `tests/docker/test_packages.sh`
  builds both as an unprivileged user and requires identical paths, modes and owners.

### 7.2.2 Package Ownership and Layout (GitHub #301, #316)

- **Owner 0 whoever builds**: package managers extract the owners recorded in the archive, so a package
  built by a normal user must still contain only `root:root` entries; otherwise that user could replace
  `/usr/libexec/soos/soos-daemon` or `pam_soos.so` after installation. `build_deb.sh` uses
  `dpkg-deb --build --root-owner-group`; `build_arch.sh` archives with `--uid 0 --gid 0 --uname root
  --gname root` (bsdtar) or `--owner=root:0 --group=root:0` (GNU tar) on both the zstd and the gzip path
  (`--tar bsdtar|tar` and `--compress auto|zstd|gzip` select the tools); `makepkg` runs `package()` under
  fakeroot; `rpmbuild` takes owners from `%files`. Before GitHub #301 the Arch archive recorded the
  builder's uid for every entry.
- **Unit and runtime directory**: the packages pass `--unitdir /usr/lib/systemd/system` to `install.sh`
  (`/etc/systemd/system` belongs to the administrator; a live `install.sh` keeps it as default) and a
  staging tree never contains `/run`: it is a tmpfs, recreated by the post-install scriptlets and the
  unit's `RuntimeDirectory=soos`. The RPM keeps its `%ghost` `/run/soos`.
- Evidence: `packaging_ownership_contract` (rows POA1, POA2, POA7, POA10) and the Docker package harness.

### 7.3 Security and Filesystem Invariants Enforced by Packages

Every distribution package enforces the following invariant properties during post-installation:
1. **Dedicated System Group**: Creates `soos` system group if absent (`groupadd -r soos` / `addgroup --system soos`).
2. **Persistence Hardening**:
   - `/var/lib/soos/` mode `0755` (`root:root`)
   - `/var/lib/soos/biometrics/` mode `0700` (`root:root`)
   - `/var/lib/soos/evidence/` mode `0700` (`root:root`)
   - `/var/lib/soos/models/` mode `0755` (`root:root`)
   - `/run/soos/` mode `0750` (`root:soos`)
3. **Master Key Generation on the Target Host**: The post-install scriptlet (`postinst configure`, `%post`, `post_install`) runs `/usr/libexec/soos/provision-master-key`, which generates a 32-byte AES key at `/var/lib/soos/master.key` (mode `0600 root:root`) on a host without a key and without templates. It never overwrites an existing key, and creates none, with exit status 0, when the key exists in another form (`master.key.cred` of the TPM2 sealing, or `master.key.cred.next` / `master.key.next` of a rotation) or when `/var/lib/soos/biometrics` holds a template or cannot be examined (GitHub #933). So an upgrade changes nothing in a sealed store, and enrolled templates stay decryptable. With templates and no key at all the helper prints a warning, and the daemon then refuses to start with `MissingKeyWithData`: restore the key from a backup, or purge the store and enroll again. The key is host state, not package content: it is never listed in the archive nor owned by any package (not even as `%ghost` in RPM, which RPM would delete on erase; an upgrade from an older `%ghost` build is protected by a `%pre` copy restored in `%posttrans`, proven by the `rpm -U` case of `tests/docker/test_packages.sh`; `%posttrans` compares the copy with `cmp`, hence `Requires(posttrans): diffutils`, and a comparison that cannot run (exit status 2 or 127) keeps both files with a "could not compare" warning instead of claiming the keys differ; a leftover copy is never restored beside a sealed key) and survives package removal.
4. **Service Management**: Installs `/usr/lib/systemd/system/soos-daemon.service` (every native package; a live `install.sh` uses `/etc/systemd/system/` unless `--unitdir` is given), triggers `systemctl daemon-reload`, and enables the service unit.
5. **Fail-Closed Teardown**: Pre-removal scriptlets (`prerm`, `%preun`, `pre_remove`) stop and disable `soos-daemon.service` before removing binaries, and remove runtime sockets while preserving biometric data at rest.
6. **Purge and Removal of Biometric Data** (GitHub #556): `dpkg --purge soos` (`apt purge soos`) removes the state: the keys first (`master.key`, `evidence.key`, overwritten and unlinked with `shred -u`), then the templates, the evidence, the models and the rest of `/var/lib/soos`; a pre-install PAM snapshot `state/pam-backup` is kept with a notice, a symbolic link at `/var/lib/soos` is never followed, and `/etc/soos` is removed when empty. A plain removal (`dpkg -r`, `pacman -R`, `dnf remove`) keeps the key and the templates for a reinstall or an upgrade; pacman and rpm have no purge, so `post_remove` and the RPM `%postun` (on erase) print where the data and the keys remain and the wipe command (`shred -u /var/lib/soos/master.key /var/lib/soos/evidence.key; rm -rf /var/lib/soos`). Deleted files may stay recoverable on journaling filesystems and SSDs: only full-disk encryption or a full disk wipe protects a disposed disk.
7. **Push Sender Restart on Upgrade** (GitHub #606): a socket-activated `soos-push-sender@<uid>.service` never exits on its own. The Debian `postinst configure <old-version>`, the RPM `%postun` on upgrade and the Arch `post_upgrade()` run `systemctl try-restart soos-push-sender@<uid>.service` for every enabled `soos-push-sender@<digits>.socket`, so the new binary and sandbox take effect at once; a stopped instance stays stopped (socket activation starts the new binary on demand). `scripts/setup.sh` does the same right after its `scripts/install.sh` run replaced the files (bounded `systemctl try-restart` per enabled `soos-push-sender@<digits>` instance; a failure is reported with the manual command, not fatal; nothing on a skipped system phase). `scripts/install.sh` does it too on every live install (owner decision of 2026-12-10 on #606, which amends contract PSS11): with the sender built, an empty `DESTDIR`, no `--skip-systemd` and systemd running, its step 8b runs, right after the `daemon-reload` of step 8 and before the daemon readiness wait, a `systemctl try-restart` bounded to 30 s by `timeout` for every enabled `soos-push-sender@<digits>` instance; a stopped instance stays stopped, nothing is enabled or started, and a failure prints the manual `sudo systemctl restart soos-push-sender@<uid>.service` without failing the install. A staged install (`--destdir`) or `--skip-systemd` run restarts nothing; there, run `sudo systemctl try-restart 'soos-push-sender@*.service'` after deploying the files. An idle exit of the sender was declined (owner decision Q3).
8. **authselect Record** (GitHub #534): the RPM `%post` writes `/etc/soos/authselect.previous` through a temporary file, `sync` and rename, and prints a warning with the manual re-select command when it cannot; `%preun` tries the recorded selection with its errors visible and, when it fails or is missing, says that the stock profile it falls back to (`local`, `minimal`, `sssd`) has none of the recorded features before selecting it (keeping `custom/soos` is impossible there: rpm deletes its files right after `%preun`, GitHub #145).

### 7.3.1 What encryption at rest does not protect (GitHub #501)

`master.key` and `evidence.key` are plain files in `/var/lib/soos`, next to the templates and
snapshots they decrypt. Without full-disk encryption, the disk, a disk image or any snapshot or
backup of `/var/lib/soos` exposes them together. Keep `/var/lib/soos` on full-disk encryption,
exclude it from backups (or protect the key files separately), and use encrypted swap or no
hibernation (`Docs/MEMORY_PROTECTION_AND_SWAP.md`). `soos-enroll rekey` rotates both keys
(`Docs/ENROLLMENT_CLI.md`); an interrupted rotation leaves `master.key.next` /
`evidence.key.next`, which `uninstall.sh --purge-data` and `dpkg --purge` destroy with the keys.

**Opt-in TPM2 sealing** (GitHub #501, ADR 2026-12-02 "Opt-in TPM2 Sealing of the Store Keys"):
`sudo systemctl stop soos-daemon; sudo soos-enroll keys seal --tpm2; sudo systemctl start
soos-daemon` replaces the plain keys by `master.key.cred` / `evidence.key.cred` (`systemd-creds`,
host key plus TPM2, no PCR binding); `keys unseal` reverses it. Requirements: systemd >= 250,
`systemd-analyze has-tpm2` (or, as a fallback, `systemd-creds has-tpm2`) reporting full support, no signed PCR policy key
(`tpm2-pcr-public-key.pem`). The daemon decrypts the credential at start by running
`/usr/bin/systemd-creds decrypt` as a bounded child; `soos-daemon.service` therefore allows
exactly `DeviceAllow=/dev/tpmrm0 rw` in addition to the camera group (§8). `LoadCredentialEncrypted=`
is deliberately not used: the plain default must start unchanged and the opt-in must not need a
generated drop-in plus `daemon-reload`. `uninstall.sh --purge-data` and `dpkg --purge` also
destroy `*.key.cred`, `*.key.cred.next` and the seal/unseal leftovers (`*.key.cred.tmp`,
`*.key.unseal.tmp`); the RPM and Arch removal hints name them; `scripts/secret_scan.sh` flags
them. **A TPM2 clear, a mainboard swap or a reinstall that loses
`/var/lib/systemd/credential.secret` makes a sealed host's templates and evidence unreadable for
good** (the daemon fails closed, face login falls back to the password, users re-enroll).

**Upgrade of a sealed store** (GitHub #933): a package upgrade, `scripts/install.sh` and
`scripts/setup.sh` leave a sealed store as it is, and `setup.sh` counts `master.key.cred` as the
key. Versions before this fix created a new, unrelated `master.key` beside `master.key.cred` at
every upgrade. The daemon then does not start (`KeySealIncomplete`), and `keys seal` and
`keys unseal` stop with `SealedKeyMismatch`. On such a host `master.key.cred` holds the real key:
**never delete it**. As root, stop `soos-daemon`, move `master.key` to a root-only directory,
start `soos-daemon` and check that face unlock works. If it does not, move the file back. Delete
the moved file only once face unlock works.

### 7.4 Key Material Is Never Packaged (GitHub #144)

A package is a distributable artifact: any key inside it would be shared by every machine installed from it and would be overwritten on upgrade and deleted on removal by the package manager. The following layers enforce that `/var/lib/soos/master.key` (or any `*.key` file) never enters a package:

| Layer | Location | Behavior |
|---|---|---|
| Installer | `scripts/install.sh` | Skips key generation whenever `--destdir` is set; installs `scripts/provision_master_key.sh` as `/usr/libexec/soos/provision-master-key` (mode `0755`). |
| Build guard | `scripts/check_no_key_material.sh` | Run by `scripts/build_deb.sh`, `scripts/build_arch.sh` and `packaging/debian/rules` on the staged tree; aborts the build if any `*.key` file exists at any depth (the `find` result is captured in a variable, never piped to `grep -q`, to avoid a `pipefail` false negative). |
| Target-host generation | `/usr/libexec/soos/provision-master-key [--state-dir <DIR>]` | Called by `packaging/debian/postinst` (`configure`), `packaging/arch/soos.install` (`post_install`), `packaging/rpm/soos.spec` (`%post`) and by `install.sh` on a live install. Refuses symlinks and non-regular files at the key path, creates no key beside a sealed or staged one nor over templates (§7.3), creates the key in a private temporary file under `umask 077` (mode `0600` from inception), verifies it is exactly 32 bytes, publishes it with an atomic hard link (a concurrently created key is never clobbered), tightens an existing key to `0600 root:root`, and prints paths only, never key bytes. |
| Recipes | `packaging/arch/PKGBUILD`, `packaging/rpm/soos.spec` | Install the helper; the RPM never lists `master.key` in `%files` (the helper enforces mode 0600). `scripts/uninstall.sh` removes the helper and keeps the key unless `--purge-data` is given. |
| Tests | `tests/invariants/src/lib.rs`, `tests/docker/test_packages.sh` | Invariants PMK1–PMK5 (`AI/VERIFICATION_MATRIX.md`); the Docker package test asserts the archive listing has no `.key` entry, the installed key is `0600` and 32 bytes, it survives removal, and two fresh installs produce distinct keys. |

---

### 7.5 Distribution Builds Against the System ONNX Runtime (GitHub #375)

Official repositories and offline build farms (Arch `devtools`, Fedora `mock`, Launchpad, OBS,
the Nix sandbox) build without network and forbid bundled prebuilt binaries. The opt-in Cargo
feature `system-onnxruntime` links the distribution `libonnxruntime` (found through pkg-config,
ONNX Runtime ≥ 1.17, C API level 17) instead of the prebuilt archive that `ort-sys` downloads
by default (ADR 2026-10-13 "Distribution Builds: System ONNX Runtime"):

```bash
cargo fetch --locked                       # with network, before the build
ORT_SKIP_DOWNLOAD=1 cargo build --locked --offline --release --workspace --no-default-features --features system-onnxruntime
```

- Build dependencies: the distribution ONNX Runtime with its pkg-config file (Arch
  `onnxruntime-cpu`, which ships `/usr/lib/pkgconfig/libonnxruntime.pc`), `pkgconf`, and Rust ≥
  `rust-version` (1.92, declared in `[workspace.package]`).
- Use the CPU build of ONNX Runtime only (`onnxruntime-cpu` on Arch); soos never registers another
  execution provider.
- The result links `libonnxruntime.so.1` dynamically; `pam_soos.so` never links it. The package
  must depend on the distribution ONNX Runtime package (a later #361 PR sets this in the recipes).
- At start the daemon, `soos-enroll` and `soos` check that the library lists the CPU execution
  provider and refuse to start otherwise; a missing library stops them at the dynamic loader. A
  stopped daemon means password authentication (`PAM_IGNORE`).
- Trust: a system build relies on the distribution-signed library instead of the SHA-256-pinned
  prebuilt archive (pyke-built ONNX Runtime 1.28.0 from `cdn.pyke.io`); the model SHA-256 and shape attestation are unchanged.
- The packaging recipes and `scripts/build_*.sh` in this repository still use the default
  `download-binaries` build; switching them and signed releases are later PRs of #361. CI proves
  the build offline in a clean Arch container (job `system-onnxruntime`,
  `Docs/CI_CD_AND_SECURITY.md`).
- Source and vendor tarballs: `scripts/release_dry_run.sh` builds `soos-<version>.tar.gz` and
  `soos-<version>-vendor.tar.zst` (with `SHA256SUMS`) reproducibly from `HEAD`; unpacked together
  they build with the command above and no network. It publishes nothing; the release steps that
  publish are owner-only ([RELEASING.md](RELEASING.md), GitHub #444).

### 7.6 Desktop Entry and AppStream Metadata for the `soos` App (GitHub #361, #832)

App launchers list the app as **soos**, and GNOME Software, the Ubuntu App Center and KDE Discover show
it, from three files in `packaging/desktop/`, all named after the application id
`io.github.soos_security.soos` (ADR 2026-12-12 "Desktop Entry and AppStream Metadata for
soos-gui"):

| Source | Installed as (packages: prefix `/usr`) |
|---|---|
| `io.github.soos_security.soos.desktop` | `/usr/share/applications/io.github.soos_security.soos.desktop` |
| `io.github.soos_security.soos.metainfo.xml` | `/usr/share/metainfo/io.github.soos_security.soos.metainfo.xml` |
| `io.github.soos_security.soos.svg` | `/usr/share/icons/hicolor/scalable/apps/io.github.soos_security.soos.svg` |

- The id is `soos_gui::brand::APP_ID`: the GUI sets it as its Wayland app id and X11 window
  class, and the entry repeats it as `Icon=` and `StartupWMClass=`, so the window gets the soos
  icon. The hyphen of `soos-security` is written as an underscore (AppStream refuses hyphens in
  strict mode).
- The entry runs `soos` (`Exec=soos`; AppStream `<binary>soos</binary>`) without elevation; privileged steps stay inside the GUI (`pkexec`
  with the `org.soos.*` polkit actions).
- The Arch and RPM recipes and the Nix package install the files (0644); the Debian package and
  a source install get them from `scripts/install.sh` under `<prefix>/share` (journaled, never
  through a symbolic link), and `scripts/uninstall.sh` removes exactly these three files. The
  icon cache is refreshed by the distribution triggers.
- Screenshots are the README images (`Docs/assets/screenshots/gui-*.png`) served from `main`.
  The metainfo has no `<releases>` until `CHANGELOG.md` dates a release; the release pull
  request then adds it ([RELEASING.md](RELEASING.md)).
- Validation: `scripts/validate_desktop_metadata.sh` runs `desktop-file-validate` and
  `appstreamcli validate --strict --no-net` (packages `desktop-file-utils` and `appstream`); the
  CI job `desktop-metadata` runs it on every pull request.
- Not packaged yet (later #361 work): `soos-remote` and its user unit (still installed per user
  by `scripts/install_remote.sh`), and Flatpak or Snap, which cannot carry the PAM module and
  the root daemon.

## 8. Daemon Service Sandbox and Configuration Validation (GitHub #199, #202, #203)

### 8.1 Least-privilege systemd unit (`packaging/soos-daemon.service`)

The daemon runs as `root:soos` but inside a bounded sandbox:

| Directive | Why |
|---|---|
| `CapabilityBoundingSet=CAP_IPC_LOCK CAP_CHOWN CAP_FOWNER CAP_DAC_OVERRIDE`, `AmbientCapabilities=` | `mlockall` (`CAP_IPC_LOCK`), socket `fchownat` / `fchmodat` (`CAP_CHOWN`, `CAP_FOWNER`); `CAP_DAC_OVERRIDE` is required by the presence account guard (GitHub #323): it reads the `pam_faillock` tally `/run/faillock/<user>` (`0660 user:root`) and, on distributions that ship `/etc/shadow` as `0000 root:root` (Fedora, RHEL), the shadow file; without it the guard refuses every presence unlock (fail closed). It also keeps state files whose owner or mode an administrator changed readable |
| `SystemCallFilter=@system-service`, `SystemCallErrorNumber=EPERM` | `@system-service` includes `@memlock`, `@chown`, `ioctl` (V4L2) and `sched_setaffinity` (ONNX Runtime threads) |
| `ProtectKernelTunables/Modules/Logs=yes`, `ProtectControlGroups=yes`, `ProtectClock=yes`, `ProtectHostname=yes`, `RestrictNamespaces=yes`, `RestrictRealtime=yes` | No kernel, cgroup, clock, namespace or realtime access is needed |
| `PrivateNetwork=yes`, `IPAddressDeny=any`, `RestrictAddressFamilies=AF_UNIX` | No network at all; the filesystem socket `/run/soos/daemon.sock` works inside a private network namespace, and so does the system bus `/run/dbus/system_bus_socket` used by the presence auto-unlock (GitHub #323) |
| `DevicePolicy=closed`, `DeviceAllow=char-video4linux rw` | systemd does not expand globs in `DeviceAllow=` node paths, so `/dev/video*` alone matches nothing; the device group allows every V4L2 node |
| `DeviceAllow=/dev/tpmrm0 rw` | Opt-in TPM2 sealing (GitHub #501, §7.3.1): the daemon runs `systemd-creds decrypt` for a sealed store key; only the TPM2 resource manager node, never the raw `/dev/tpm0`. A host without the node is unaffected (systemd skips it) |
| `InaccessiblePaths=-/run/systemd/private -/run/systemd/io.systemd.Manager …` (18 entries, each with `-`) | Hides the root manager and varlink control sockets the daemon never uses (manager, login, credentials, sysext, import, sysupdate, sysinstall, repart, factory reset, cryptenroll, boot control, hostname, managed OOM, mute console, ask-password, machine, storage provider), which trust a UID-0 peer without polkit (GitHub #519). `-` skips a socket the running systemd does not have. `/run/systemd/notify`, the journal sockets, `/run/systemd/userdb` (NSS), `/run/systemd/sessions` (session policy) and the system bus stay reachable |
| `ReadOnlyPaths=/var/lib/soos/models` | The attested models are read-only inside the daemon's namespace (GitHub #555, INFR-03): the daemon never writes a model, `scripts/download_models.sh` deploys them from outside the unit, and the deeper path wins over `ReadWritePaths=/var/lib/soos` and `StateDirectory=`. `ConditionPathExists=` on the manifest guarantees the directory exists at start. `ReadWritePaths=` itself is unchanged. Running as root, the daemon also refuses a models directory, manifest or model file that is not root-owned, is a symbolic link, or is group- or world-writable (`Docs/INFERENCE_ORT_CRATE.md` invariant 3d) |
| `LimitCORE=0` | No core dump of keys, templates or frames (GitHub #520); the daemon also lowers `RLIMIT_CORE` itself (`Docs/MEMORY_PROTECTION_AND_SWAP.md`) |
| `Before=display-manager.service`, `Type=notify`, `NotifyAccess=main`, `TimeoutStartSec=60` | The daemon sends `READY=1` (`soos_daemon::sd_notify`) only after `/run/soos/daemon.sock` is bound, so the greeter waits until PAM requests can be served; a start that never reports readiness fails after 60 s (GitHub #203) |

Deliberately **not** set: `ProtectProc=invisible` / `ProcSubset=pid` (they would hide
`/proc/<pid>/cgroup` of other users' peers, which the session policy reads), `PrivateDevices=yes`
(removes `/dev/video*`). The contract is `crates/daemon/tests/it/systemd_hardening_tests.rs`.

Presence auto-unlock (GitHub #323) needs **no unit change**: the system bus is an `AF_UNIX`
filesystem socket reachable under `PrivateNetwork=yes` and `ProtectSystem=strict`
(`SystemCallFilter=@system-service` covers `socket`/`connect`/`sendmsg`/`recvmsg`); logind >= 255
grants `UnlockSession` to a root sender without `CAP_SYS_ADMIN` (older releases fall back to
polkit, which authorizes UID 0); `ProtectKernelTunables=yes` keeps `/sys/class/drm` readable for
the screen gate. The account guard only reads `/etc/security/faillock.conf`, the PAM
directories, `/run/faillock` and `/etc/shadow` (no tally reset, `ReadWritePaths` unchanged),
which is why `CAP_DAC_OVERRIDE` stays in `CapabilityBoundingSet` and no `InaccessiblePaths=`
may cover those sources (invariant `presence_unlock_contract::test_pau_unit_keeps_the_account_guard_sandbox`).
**Residual (GitHub #519, ADR 2026-11-20 "Unit Sandboxing and Core-Dump Protection").** The
sandbox limits accidents and narrows a pivot, but it does not contain a compromised daemon: the
daemon runs as UID 0 and must reach the system bus for presence, and PID 1 accepts
`org.freedesktop.systemd1.Manager.StartTransientUnit` from a UID-0 sender without polkit, so
code running inside the daemon can still start an unsandboxed root unit through the bus (and
reach other root-trusting bus services). The `InaccessiblePaths=` entries only close the
private manager socket and the varlink sockets; a socket created after the daemon started is
not hidden. Closing the bus path needs a non-root daemon UID with a minimal `UnlockSession`
helper, or an unprivileged camera and inference worker, which is a separate architecture
change. `systemd-analyze security --offline=yes` reports an exposure of 1.7 (7.5 before). Check the
installed unit with `systemd-analyze security soos-daemon` on the target host.

**Security key drop-ins (GitHub #817 PR 5, ADR 2026-12-18 "Physical Security Key Sandbox
Drop-ins and Review Follow-ups").** The unit itself never grants key access. `packaging/hwkey/`
ships two drop-ins that the setup Advanced mode installs (`--key-unlock`, below) only while the
matching `[hwkey]` option is on, and removes when it is off: `hwkey-fido2.conf`
(`DeviceAllow=char-hidraw rw`, for `mode` other than `off` or `lock_on_removal = true`) as
`/etc/systemd/system/soos-daemon.service.d/50-soos-hwkey-fido2.conf`, and `hwkey-stick.conf`
(`ReadWritePaths=-/run/media -/media`, for `plain_stick = true`) as `50-soos-hwkey-stick.conf`.
`DevicePolicy=closed` and `ProtectSystem=strict` stay. Native packages do not install them;
`scripts/uninstall.sh` removes them when they carry the packaged first line (`# soos-daemon
drop-in: `). `ReadWritePaths` is not narrowed to the enrolled users' media directories: setup
knows only its target user while sticks are enrolled later for any account (ADR amendment of the
second part of #817 PR 5, item (e)).

### 8.1.1 Acceptance under a real systemd (GitHub #211)

`tests/docker/systemd_unit_acceptance_test.sh` proves the unit's behaviour under systemd as
PID 1 (privileged `ubuntu:24.04` container, `tests/docker/Dockerfile.systemd`). Because
`--privileged` makes `/proc/sys`, `/sys` and the host device nodes writable, the image masks every
boot unit that would write host state (`systemd-sysctl`, `systemd-modules-load`,
`systemd-binfmt` and binfmt_misc, rfkill, backlight, random seed, TPM/PCR units), removes the
V4L2, media, TPM and rfkill nodes before systemd starts, and the script fails if the host
`kernel.*`, `vm.*` or `fs.*` sysctls differ after the run (`--privileged` keeps `CAP_MKNOD`, so
these are mitigations: the image never runs untrusted code). It rebuilds
`soos-daemon`, `soos-admin` and `pam_soos.so` (`cargo build --locked --release`), installs them with
`scripts/install.sh --allow-missing --skip-models --distro none`, and asserts:

| Part | Behaviour observed with `systemctl` |
|---|---|
| 4 | `systemd-analyze verify` exits 0 with no unknown or ignored directive; every hardening option and the shipped timing values are what systemd loaded |
| 1 | Without `/var/lib/soos/models/manifest.toml`: `systemctl start` exits 0, the unit stays `inactive` with `ConditionResult=no`, the daemon never runs, no restart; the same at boot after a container reboot |
| 3 | Manifest present, corrupt models: 5 runs, then "Start request repeated too quickly" (about 11 s, inside `StartLimitIntervalSec=320`); a later start is refused. systemd 255 reports `Result=exit-code`, the first failure of the run |
| 2 | Models deployed by `scripts/download_models.sh`, `[pipeline] use_mock_camera = true`: `systemctl start` returns after `READY=1` with the socket already bound (`0660 root:soos`); start-to-ready about 0.7–0.8 s on a 16-thread laptop CPU; `scripts/wait_daemon_ready.sh` reports healthy |
| 5 | `systemctl stop`: graceful drain, exit 0, socket removed, no SIGKILL |
| 6 | Upgrade over a live install (section 9.5) |
| 7 | The packaged `doas`, whose PAM file includes `common-auth`, reaches the real `pam_soos.so` and the real daemon: refused the face under the default `[auth]` policy; with `elevation = "allow"` the same request reaches the enrolment lookup (GitHub #927) |
| 8 | With the test account in the "password required" state, a real key-based `ssh` login on the loopback and a real `cron` job leave it as it is; the real `sudo` with the password ends it, once, for the invoking user (GitHub #925, #926) |

`--models auto` (default) copies the host's `/var/lib/soos/models` read-only when present,
otherwise parts 2, 5, 7 and 8 are reported as SKIPPED; `--models download` (CI job `systemd-unit`)
downloads and verifies them inside the container.

### 8.2 `daemon.toml` is validated fail-closed

`DaemonConfig::validate()` runs whenever `/etc/soos/daemon.toml` (or `--config`) is loaded; any
invalid value stops the daemon with an error naming the setting:

| Setting | Accepted values |
|---|---|
| `[socket] socket_mode` | `432` (0o660) or `384` (0o600) only |
| `[dispatcher] connection_timeout_ms` | 100 to 10000 |
| `[dispatcher] max_concurrent_connections` | at least 1 |
| `[pipeline.thresholds]` | finite, within (0, 1], at or above the policy security floor |
| `[pipeline.rate_limit] max_attempts`, `max_tracked_uids`, `window_duration_secs` | at least 1 |
| `[pipeline.evidence] retention_days` | at least 1 |
| `log_level` | non-blank `tracing` filter directive of at most 256 bytes |

### 8.3 The daemon never creates the `soos` group

The group is provisioned by the packages and `scripts/install.sh` only. If it is missing, the
daemon fails to bind with `Group 'soos' not found` instead of running `groupadd`. On C libraries
without `fchmodat(AT_SYMLINK_NOFOLLOW)` support, the socket mode is set through an
`O_PATH | O_NOFOLLOW` descriptor, never through a path that could follow a symlink.

## 9. Upgrading an Existing Installation (GitHub #327)

Users update soos by pulling `main`, rebuilding and reinstalling with the method of the first
install. The short command list is in the README (`## Upgrade`); this section states what each
method does to an existing installation.

### 9.1 Procedure per Method

```bash
git pull --ff-only

# Debian / Ubuntu: dpkg -i upgrades a newer version and reinstalls a rebuilt package of the same version
./scripts/build_deb.sh
sudo dpkg -i target/packages/soos_<version>_<arch>.deb
sudo systemctl restart soos-daemon

# Arch Linux: pacman -U upgrades or reinstalls
./scripts/build_arch.sh
sudo pacman -U target/packages/soos-<version>-<release>-<arch>.pkg.tar.zst
sudo systemctl restart soos-daemon

# Fedora / RHEL: %postun (%systemd_postun_with_restart) restarts a running daemon
./scripts/build_rpm.sh
sudo dnf upgrade ./target/packages/soos-<version>-<release>.<arch>.rpm
sudo dnf reinstall ./target/packages/soos-<version>-<release>.<arch>.rpm   # same version rebuilt from main

# scripts/install.sh: a re-run restarts an active unit on the new binaries (also without --start)
sudo ./scripts/install.sh --build --start

# Verify (every method)
soos-admin status
sudo soos-enroll list
```

The package version comes from `[workspace.package]` in `Cargo.toml` (§7.2.1) and changes only with a
release, so a package rebuilt from a newer `main` usually has the same version: use `dpkg -i`,
`pacman -U` or `dnf reinstall`, which reinstall it (`apt install ./…` and `dnf upgrade` skip a package
whose version is already installed). Re-enroll a user (`sudo soos-enroll enroll --username <user>`) only
when `soos-enroll list` prints a `[WARN] UID N: ... re-enroll` line for that UID: the template was made
with another embedding model (Docs/ENROLLMENT_CLI.md). Templates of the current model stay valid across
upgrades because the master key is never regenerated.

### 9.2 What an Upgrade Preserves

| State | `install.sh` re-run | `.deb` (`dpkg -i`) | Arch (`pacman -U`) | RPM (`dnf upgrade` / `reinstall`) |
|---|---|---|---|---|
| `/var/lib/soos/master.key` | kept (the helper never overwrites a key; mode re-set to `0600 root:root`; a sealed `master.key.cred` stays the only key) | kept (`postinst`) | kept (`post_upgrade`) | kept (`%post`; a legacy `%ghost`-owned key is restored by `%posttrans`) |
| `/var/lib/soos/biometrics` (templates), `/var/lib/soos/evidence` | kept: never read or written; only the directory mode is re-set | kept (not package files) | kept | kept |
| `/etc/soos/daemon.toml`, `/etc/soos/*disable*` flag files | kept: never written | kept (not package files) | kept | kept |
| PAM activation (`/etc/pam.d`) | kept: `install.sh` never runs `pam-auth-update` or `authselect select` and never writes `/etc/pam.d` | kept: the `postinst` enables `soos` / `soos-notify` only when the administrator has not disabled them (a profile disabled with `pam-auth-update --disable soos soos-notify` stays disabled) | kept: pacman never edits `/etc/pam.d` | kept: the profile is never selected automatically |
| Unit enablement | kept (re-enabled; a failed re-run never disables a unit that was enabled before) | kept (`systemctl enable`) | kept | kept |
| Running daemon | an active unit is restarted on the new binaries and awaited (`scripts/wait_daemon_ready.sh`, exit 70 if not ready) | **not restarted**: run `sudo systemctl restart soos-daemon` | **not restarted**: run `sudo systemctl restart soos-daemon` | try-restarted by `%systemd_postun_with_restart` |
| Models (`/var/lib/soos/models`) | files with the attested SHA-256 are kept (no download), `manifest.toml` is refreshed | kept | kept | kept |
| PAM snapshot (`/var/lib/soos/state/pam-backup`) | kept: the pre-install snapshot is never overwritten | n/a | n/a | n/a |

Group ownership under `/var/lib/soos` is not upgrade state: the installers set `root:root`, and systemd
re-owns the `StateDirectory=soos` tree to the unit's `Group=soos` when the daemon starts (contents and
modes unchanged: `master.key` stays `0600`, `biometrics/` stays `0700`, so that group gains no access).

### 9.3 Not Preserved (Replaced on Purpose)

- Binaries (`soos-admin`, `soos-enroll`, `soos-cli`, `soos` and its alias link `soos-gui`, `/usr/libexec/soos/soos-daemon`), `pam_soos.so` and the
  key helper: replaced atomically (`rename(2)`), so a process that has the old file open keeps it.
- The unit file: an edit of the installed `soos-daemon.service` is overwritten; customize it with a
  drop-in (`sudo systemctl edit soos-daemon`).
- PAM templates: `/usr/share/pam-configs/soos*`, `/etc/authselect/custom/soos/*` and the Arch snippet.
  On Fedora, when `custom/soos` is the selected profile, regenerate the stacks from the new template with
  `sudo authselect apply-changes`; on Debian the `postinst` refreshes the enabled profiles (a locally
  modified `common-*` stack is left untouched with a warning, GitHub #281); on Arch, compare
  `/usr/share/soos/pam/system-auth.snippet` with the lines integrated by hand.
- During the restart PAM returns `PAM_IGNORE` and the password prompt is used (fail-safe).

### 9.4 Switching from an `install.sh` Install to a Native Package

`install.sh` puts the unit in `/etc/systemd/system/soos-daemon.service`, which would shadow the package
unit in `/usr/lib/systemd/system`, and it records a PAM snapshot that only `scripts/uninstall.sh`
restores. Remove the script install first, keeping the data:

```bash
sudo ./scripts/uninstall.sh --keep-data            # restores the PAM stack; keeps master.key, templates, evidence, models, /etc/soos
test ! -e /etc/systemd/system/soos-daemon.service  # removed by uninstall.sh
sudo dpkg -i target/packages/soos_<version>_<arch>.deb    # or: sudo pacman -U ... / sudo dnf install ./...rpm
# Re-activate PAM: done by the .deb postinst; Fedora: sudo authselect select custom/soos with-faillock <features> --force,
# <features> being the other features listed by 'authselect current --raw' (or /etc/soos/authselect.previous);
# Arch: integrate /usr/share/soos/pam/system-auth.snippet again (Docs/DISTRIBUTION_DEPLOYMENT.md)
sudo systemctl enable --now soos-daemon
soos-admin status
sudo soos-enroll list                              # the kept master.key still decrypts the templates
```

The reverse switch removes the package first (`sudo dpkg -r soos`, `sudo pacman -R soos` or
`sudo dnf remove soos`, all of which keep the key and the templates), then runs `sudo ./scripts/install.sh --build --start`.

### 9.5 Evidence

- `tests/docker/systemd_unit_acceptance_test.sh` part 6 (CI job `systemd-unit`): re-runs `install.sh`
  twice over a live install with activated Debian profiles, an enrolled template and a running daemon;
  `master.key`, the template, `daemon.toml`, `/etc/pam.d`, `/var/lib/pam` and the PAM snapshot stay
  byte-identical, the unit stays enabled, and the daemon is restarted on the new binary (new `MainPID`,
  `/proc/<pid>/exe` not `(deleted)`) and reports `is_healthy`.
- `tests/docker/test_packages.sh`: a version-bumped `.deb` installed over the package (soos enabled, then
  soos disabled by the administrator), `pacman -U` and `rpm -U --replacepkgs` reinstalls keep the same
  state byte-identical (`.deb` on every pull request, RPM and Arch on push to `main`).
- `tests/invariants/src/upgrade_procedure_contract.rs` (rows UPG1–UPG9).
