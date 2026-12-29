# NixOS Support (`flake.nix`, `nix/`)

This page is the record of every assumption of the FHS installation path that breaks on
NixOS, the fix that replaces it, and the command that proves the fix works. It is written for
an agent that has to change something under `nix/`, or to debug a NixOS host, without
rediscovering the same dead ends.

**What the repository provides for NixOS**

| File | Output |
|---|---|
| `flake.nix` | `packages.soos`, `packages.soos-models`, `overlays.default`, `nixosModules.soos` (and `default`), `devShells.default` (Rust), `devShells.android` (Android SDK) |
| `nix/package.nix` | the workspace built like the distribution packages, laid out under `$out` like `packaging/arch/PKGBUILD` |
| `nix/models.nix` | the three attested models plus `manifest.toml` as fixed-output derivations |
| `nix/module.nix` | `services.soos.*`: the `soos` group, the hardened `soos-daemon` service, model deployment, master-key provisioning, opt-in PAM activation, opt-in `soos-remote` user service |

**What does not apply on NixOS, ever**

`scripts/install.sh`, `scripts/setup.sh`, `scripts/install_remote.sh`, `packaging/debian/`,
`packaging/rpm/` and `packaging/arch/PKGBUILD`. They write into `/usr` and `/etc/pam.d` and
build their own binaries. Running them on a NixOS host is a defect, not a fallback: §5
explains the one case where their *content* is still needed (the `remote.toml` template).

---

## 1. Why the FHS path cannot work

`scripts/install.sh` installs into `${PREFIX}/bin`, `${PREFIX}/libexec/soos`,
`/usr/lib/security` (or `/usr/lib64/security`, `/lib/security`),
`${SYSCONFDIR}/systemd/system`, `/var/lib/soos`, `/run/soos`,
`${PREFIX}/share/gnome-shell/extensions/...` and `${PREFIX}/share/soos/lockscreen`
(`scripts/install.sh:356`-`363`). On NixOS:

- `/usr` and `/nix/store` are read-only. Nothing can be installed there at runtime.
- `/etc/pam.d/*` is generated from `security.pam.services.*`. A file written there is
  reverted by the next `nixos-rebuild switch`, so a PAM snippet appended by a script is
  silently lost.
- `/etc/systemd/system` is managed the same way: units belong in `systemd.services.*`.
- The host usually carries no `cargo`, no `rustc` and no toolchain manager, so the build
  steps of the scripts fail before they install anything.

The replacement is a package plus a NixOS module. Every behaviour of the shipped units is
ported rather than reinvented; where a line differs, the reason is recorded below.

---

## 2. The package (`nix/package.nix`)

### 2.1 The ONNX Runtime download does not run

`ort-sys` downloads a prebuilt `libonnxruntime` archive. That binary is linked against an FHS
dynamic loader and cannot run on NixOS. The build therefore takes the same path as the
distribution packages (ADR 2026-10-13 "Distribution Builds: System ONNX Runtime",
`Docs/PACKAGING_AND_PROVISIONING.md`):

- `buildNoDefaultFeatures = true` and `buildFeatures = [ "system-onnxruntime" ]`,
- `onnxruntime` from nixpkgs in `buildInputs`, found through `pkg-config`,
- `ORT_SKIP_DOWNLOAD = "1"` in `env`, so the download cache is never consulted even if a
  feature flag regresses. The same guard is used by CI.

`rustPlatform.bindgenHook` is in `nativeBuildInputs` because the `-sys` crates of the
pipeline run `bindgen`, which needs `libclang` resolved the Nix way.

### 2.2 The PAM object has the wrong file name

Cargo names a `cdylib` `libpam_soos.so`; Linux-PAM loads `pam_<name>.so`. `postInstall`
moves it to `$out/lib/security/pam_soos.so`. The module points `security.pam.services` at
that exact path, so the name is never resolved through a search path.

### 2.3 The shipped units expect a `libexec/soos/` layout

`packaging/soos-daemon.service` and `packaging/soos-push-sender@.service` execute
`<prefix>/libexec/soos/<binary>`. `postInstall` recreates that layout with symlinks to
`$out/bin` and installs `scripts/provision_master_key.sh` as
`$out/libexec/soos/provision-master-key`, which is what the module's `ExecStartPre` calls.

### 2.4 `soos-gui` calls its helpers through absolute `/usr/bin` paths

`crates/gui-onboarding/src/privileged.rs` deliberately uses fixed absolute paths (the vector runs as
root, so no `PATH` lookup). None of them exists on NixOS. `postPatch` substitutes them with
`substituteInPlace --replace-fail`, which *fails the build* if upstream renames or drops a
path instead of silently producing a broken binary:

| FHS path | NixOS path |
|---|---|
| `/usr/bin/pkexec` | `/run/wrappers/bin/pkexec` (the setuid wrapper lives there) |
| `/usr/bin/systemctl` | `/run/current-system/sw/bin/systemctl` |

`/run/current-system/sw/bin` is used on purpose rather than a store path: the helpers must
follow the activated system generation, not the generation that built the package.

### 2.5 `soos-gui` resolves its own helpers at build time

`crates/gui-onboarding/build.rs` reads `SOOS_BINDIR` to know where `soos-enroll` and `soos-admin` live.
`env.SOOS_BINDIR = "${placeholder "out"}/bin"` points it at the package's own `bin`
directory, so `pkexec` is handed an absolute path inside the store.

### 2.6 `soos-gui` dlopens its windowing and GL libraries

They are opened at runtime, never linked, so the ELF has no `DT_NEEDED` entry for them and
`autoPatchelf` cannot help. `wrapProgram` prefixes `LD_LIBRARY_PATH` with
`libxkbcommon`, `wayland`, `libglvnd`, `xorg.libX11`, `xorg.libXcursor`, `xorg.libXi` and
`xorg.libXrandr` — the same list as `scripts/check_build_deps.sh --print-packages gui`.
The wrapped program is `$out/bin/soos`, the app (package `soos-gui`; GitHub #832, ADR 2026-12-18
"Two User-Facing Entry Points: `soos` and `soos-cli`"), and `meta.mainProgram` is `soos`, so
`nix run` starts it. `$out/bin/soos-gui` is the deprecated alias, a relative symbolic link to
the wrapper, kept for at least one release.

### 2.7 `doCheck = false`

The workspace test suite needs the deployed models, a camera and the pinned toolchain
(`rust-toolchain.toml`), none of which exist in the Nix sandbox. Tests run in a checkout
through `run_tests.sh`, or in `devShells.default`. This is a statement of where the gate
lives, not a waiver: a change under `nix/` still has to pass the repository gate (§10).

### 2.8 The source is an allow-list, and `packaging/` is not optional

`src = lib.cleanSource ../.` makes every file of the repository an input: editing this page, a
file under `AI/` or the Android app rebuilds the whole workspace, and the `result` symlink of a
previous build is itself an input whose target changes on every build. `src` is therefore a
`lib.fileset` allow-list of what the build reads: the workspace manifests, every directory
listed in `[workspace.members]` (cargo loads each member manifest even to build a single
binary, `tests/invariants` and `tests/fixtures` included), `packaging/`, and
`scripts/provision_master_key.sh`.

`packaging/` is in that list for a reason that is easy to miss: `soos-admin-cli` embeds three
of its fragments at compile time with `include_str!` —
`crates/admin-cli/src/pam_stack.rs` takes the Arch PAM snippet, and
`crates/admin-cli/src/network_lock.rs` takes the polkit and the udev rule. Dropping
`packaging/` from the set fails the build with:

```
error: couldn't read `crates/admin-cli/src/../../../packaging/polkit/49-soos-network-lock.rules`
  --> crates/admin-cli/src/network_lock.rs:33:5
```

That is the failure mode to expect from a narrowed `src`: cargo names the path it wanted, so
add it to the list. Nothing fails silently. Before narrowing further, check for new
cross-crate includes:

```bash
grep -rn 'include_str!\|include_bytes!' crates/*/src crates/*/build.rs | grep '\.\./\.\./'
```

### 2.9 No second copy of the version

`version` is read from `[workspace.package]` of the root `Cargo.toml`, and the models
derivation name from `[manifest] version` of `models/manifest.toml`. A hardcoded copy drifts
the moment the workspace is bumped.

---

## 3. The models (`nix/models.nix`)

`scripts/download_models.sh` writes into `/var/lib/soos/models`, which the daemon's sandbox
owns and the store forbids. `nix/models.nix` declares the same three URLs with the same
SHA-256 digests as `models/manifest.toml` as `fetchurl` fixed-output derivations, and ships
`manifest.toml` next to them, so the daemon's own attestation check still has the file it
verifies against.

`packaging/soos-daemon.service` guards its start with `ConditionPathExists` on the deployed
models. The module turns that condition into a guarantee: `ExecStartPre` copies every file
from the models package into `/var/lib/soos/models` (`cmp -s` first, so an unchanged file is
not rewritten) before the daemon starts. A host that never ran a download script therefore
still has attested models, and a digest change in `models/manifest.toml` propagates by
rebuild.

---

## 4. The system service and PAM (`nix/module.nix`)

**The daemon unit** is a line-for-line port of `packaging/soos-daemon.service`: `Type=notify`
with `NotifyAccess=main` (the greeter waits for `READY=1`, GitHub #203), `before =
[ "display-manager.service" ]`, bounded restarts (`startLimitIntervalSec = 320`,
`startLimitBurst = 5`), and the full sandbox (`ProtectSystem=strict`, `DevicePolicy=closed`
with `DeviceAllow=char-video4linux rw`, `RestrictAddressFamilies=AF_UNIX`, `PrivateNetwork`,
`IPAddressDeny=any`, `MemoryDenyWriteExecute`, the capability bounding set, …). `ProtectProc`,
`ProcSubset` and `PrivateDevices` stay unset on purpose: `session_policy.rs` reads peer
cgroups and the camera lives in `/dev`.

**State directories** come from `StateDirectory`/`RuntimeDirectory` with their modes, instead
of the `mkdir -p` sequence of `scripts/install.sh`. `ExecStartPre` (`prepareState`) still
creates the `0700` `biometrics/` and `evidence/` subdirectories and then runs
`provision-master-key`, so first boot provisions the key with no manual step. With templates and
no key it creates none, and the daemon reports the missing key (GitHub #933). It runs inside
the sandbox: `StateDirectory` already created `/var/lib/soos`, and `DevicePolicy=closed`
still exposes `/dev/urandom`.

**Configuration**: `services.soos.settings` is written to `/etc/soos/daemon.toml` through
`pkgs.formats.toml`, and `restartTriggers` restarts the daemon when it changes. An empty
attrset writes no file at all and the daemon runs on its built-in defaults. The daemon
follows the `/etc` symlink into the store and checks the target is a regular file, so the
indirection is safe.

**Face for `sudo` is a second opt-in.** Listing `sudo` in `services.soos.pam.services` is not
enough since ADR 2026-12-03: the daemon refuses face for `sudo` and every other service that is
not a known login or lock screen by default (`[auth] elevation = "deny"`). To get face `sudo` back, also set
`services.soos.settings = { auth.elevation = "allow"; };` (the daemon restarts on the change).
For a lock screen that the daemon does not know, use
`services.soos.settings = { auth.extra_face_services = [ "my-lock-screen" ]; };` instead
(`Docs/DAEMON.md`, `[auth]`).

**PAM activation stays opt-in**, exactly as everywhere else in soos (`scripts/setup.sh` never
activates PAM either). For each name in `services.soos.pam.services` the module inserts:

- `auth sufficient pam_soos.so` at `unix.order - 10`, i.e. just before `pam_unix`
  (NixOS `autoOrderRules` spaces rules by 100, so ±10 is inside the gap and cannot collide),
- when `pam.passwordFailedEvents` is true (the default), `auth optional pam_soos.so
  event=password-failed timeout_ms=20` at `unix.order + 10`: reached only when `pam_unix`
  failed, never changing the PAM result. This is line 2 of
  `packaging/pam/*/system-auth.snippet`.

`pam_soos.so` answers `PAM_IGNORE` on any error, so a broken daemon, a missing camera, an
empty enrollment or the `/etc/soos/disabled` kill switch all fall through to the password.
That property is what makes an opt-in list safe to hand to a generated PAM stack.

---

## 5. The phone companion (`services.soos.remote.enable`)

### 5.1 Why `scripts/install_remote.sh` is not the deployment path here

The script builds `soos-remote` and `soos-push-sender` with `cargo build --release --locked`,
installs them into `~/.local/bin`, installs `packaging/soos-remote.service` (whose
`ExecStart` is `%h/.local/bin/soos-remote`) into the user unit directory, and writes a
configuration template. On a NixOS host where `services.soos.enable` is already on, that
produces a second set of binaries that no longer follows `nixos-rebuild`, and a user unit
that shadows the module's (§5.3). `services.soos.remote.enable = true` installs the same unit
with the same sandbox, with `ExecStart = "${cfg.package}/bin/soos-remote"`.

### 5.2 `remote.toml` is not generated, and the first run exits 78

This is the first failure a NixOS user hits, and it looks like a packaging bug:

```
$ soos-remote
ERROR soos_remote: configuration refused err=configuration file not found
```

Exit status is `EXIT_CONFIG` (78), and `packaging/soos-remote.service` carries
`RestartPreventExitStatus=78`, so the unit stops instead of restart-looping — correct
behaviour, zero diagnostics beyond that line.

The cause is structural, not a bug: the configuration holds the owner's Tailscale login, so it
is a per-user file. `crates/remote/src/config.rs` resolves it as
`$XDG_CONFIG_HOME/soos/remote.toml`, else `$HOME/.config/soos/remote.toml`
(`default_config_path`), and nothing in the repository deploys one. On other distributions the
template is written by `scripts/install_remote.sh`; on NixOS nothing writes it, and the module
deliberately does not (a module-managed file in the store cannot hold a per-user secret, and
`soos-remote` refuses a configuration it cannot own).

**Bootstrap procedure.** The template is the authoritative starting point; it lives in the
heredoc of `scripts/install_remote.sh`, ends with `allowed_logins = []` and documents every
optional key. Extract it verbatim, then apply step 1 of
`Docs/REMOTE_COMPANION.md` §4 (the login), with mode `0600`:

```bash
umask 077 && mkdir -p ~/.config/soos
awk "/<<'TEMPLATE'/{f=1;next} /^TEMPLATE\$/{f=0} f" scripts/install_remote.sh \
  > ~/.config/soos/remote.toml
# allowed_logins must list the value `tailscale up` prints for this account,
# otherwise every request is answered 403.
sed -i 's|^allowed_logins = \[\]$|allowed_logins = ["you@example.com"]|' \
  ~/.config/soos/remote.toml
chmod 0600 ~/.config/soos/remote.toml
soos-remote passkeys list          # validates the file without starting the service
systemctl --user restart soos-remote.service
```

`soos-remote passkeys list` is the cheapest validation: it loads and parses the configuration
and exits non-zero on any configuration-class error, so a typo is caught before a restart.

### 5.3 Trap: a user unit in `~/.config/systemd/user` shadows the module's

systemd resolves user units with `~/.config/systemd/user` taking precedence over
`/etc/systemd/user`. A file left there by `scripts/install_remote.sh` (or written by hand)
keeps winning after the module is enabled, so edits to `nix/module.nix` appear to have no
effect and `ExecStart` still points at `~/.local/bin`. Check which file is live before
debugging anything else:

```bash
systemctl --user show soos-remote.service -p FragmentPath -p UnitFileState --value
# expected: /etc/systemd/user/soos-remote.service
#           enabled
```

### 5.4 Trap: `systemctl --user enable` is the wrong verb on NixOS

The module declares `wantedBy = [ "default.target" ]`, so NixOS generates
`/etc/systemd/user/default.target.wants/soos-remote.service` and the unit is enabled for every
user of the host. Running `systemctl --user enable soos-remote` on top of that creates
symlinks in `~/.config/systemd/user` that point at **one** store path; they keep pointing at
that generation's unit after the next rebuild, which reintroduces §5.3. Start the unit, never
enable it:

```bash
systemctl --user start soos-remote.service
ls -l /etc/systemd/user/default.target.wants/soos-remote.service   # proof it is enabled
```

### 5.5 Trap: a stale socket survives a hand-run instance

Running `soos-remote` by hand while the service is up makes the second instance unlink the
existing socket before binding its own, and remove it when it exits. The service then stays
`active` with a listening socket that has no directory entry: every client gets a connection
refusal, and `/api/status` is unreachable even locally. The signature is a listening socket in
`ss` with nothing in the directory:

```bash
ss -lxn | grep soos-remote                 # shows a LISTEN entry
ls -l "$XDG_RUNTIME_DIR/soos-remote/"      # empty
systemctl --user restart soos-remote.service   # the fix
```

### 5.6 What the option does to the other users of the host

The unit carries `wantedBy = [ "default.target" ]`, so NixOS enables it for **every** user of
the machine, not only the owner who configured the companion. A user who never writes a
`remote.toml` gets a unit that exits 78 at login and stays `failed` in their
`systemctl --user --failed` list. Nothing leaks (the service never started, so no socket was
bound) and nothing loops (`RestartPreventExitStatus=78`), but the failed unit is visible.

That is deliberate. The obvious alternative, `ConditionPathExists=%h/.config/soos/remote.toml`,
would skip the service silently for a user whose `XDG_CONFIG_HOME` is not `~/.config`, which is
exactly the location `crates/remote/src/config.rs` honours first. A visible refusal with a
documented cause beats a silent skip. On a multi-user host where that matters, keep
`services.soos.remote.enable = false` and declare the unit for the single owner through
home-manager instead.

`services.soos.remote.enable` also does nothing on its own: every option of this module is
gated on `services.soos.enable`.

### 5.7 Verification

```bash
curl -s --unix-socket "$XDG_RUNTIME_DIR/soos-remote/remote.sock" \
  -H 'Tailscale-User-Login: you@example.com' \
  -H 'X-Forwarded-Host: <pc>.<tailnet>.ts.net' -H 'X-Forwarded-Proto: https' \
  http://local/api/status
# {"state":"locked|unlocked|no_session|unavailable","active":…,"idle":…,…}
```

A `403` means the login is not in `allowed_logins`; a `421` means the effective host or the
transport was refused (`Docs/REMOTE_COMPANION.md` §7).

### 5.8 Failed-password alerts: `journalctl` and a stable lock-screen path

`password_alerts = true` works on NixOS without any extra step for the journal reader:
`soos-remote` spawns the first root-owned candidate of the fixed list `/usr/bin/journalctl`,
`/run/current-system/sw/bin/journalctl` (never a `PATH` lookup), so the NixOS profile path is
found (#743).

The lock screen needs one module option. journald records a locker's `_EXE` as its resolved
store path, which changes at every upgrade, so `lock_screen_programs` in `remote.toml` cannot
name it directly. `services.soos.remote.lockScreenPrograms` (an attribute set of paths, default
`{ }`, names `[a-z0-9][a-z0-9-]{0,31}`, checked by an assertion) creates one root-owned symbolic
link per entry, `/etc/soos/lock-screen/<name>`, into the store, updated by every rebuild:

```nix
services.soos.remote.lockScreenPrograms.quickshell =
  "${<the quickshell package your locker runs>}/bin/.quickshell-wrapped";
```

```toml
# ~/.config/soos/remote.toml
password_alerts = true
lock_screen_programs = ["/etc/soos/lock-screen/quickshell"]
```

`soos-remote` re-resolves the list every 10 s, so after a `nixos-rebuild` that upgrades the
locker the new store path is trusted within about 10 s with no restart, and the old one stays
trusted until it is garbage-collected or 3 newer targets have been seen. The target should be a
store path; a plain string outside the store is linked as is and its ownership is not checked.
The option only sets `source` (each entry stays a symbolic link) and never manages the kill
switch `/etc/soos/disabled`. Like every option here it is gated on `services.soos.enable`.
Details: `Docs/REMOTE_COMPANION.md` §2c.

---

## 5b. The intruder alarm lights (`services.soos.lights`), section soos-lights

> **Photosensitivity warning.** `soos-lights` strobes the room lighting red while the intruder
> alarm flashes: a 300 ms cycle inside a burst (3 flashes of 150 ms, 150 ms apart, the third
> ending at 750 ms, then 750 ms dark, a 1.5 s period), at most three flashes in any one second, at the WCAG 2.3.1 general limit for
> the commanded signal; it remains a large saturated-red flash for everyone in the room. Set
> `services.soos.lights.reduceMotion = true;` for a 1 Hz pulse (`SOOS_REDUCE_MOTION=1`), or
> choose `pulse` or `steady` per device in `~/.config/soos/lights.toml`. A device whose flash
> mode auto-saves to its firmware is always held steady (`Docs/LIGHTS_CRATE.md`).

```nix
services.hardware.openrgb.enable = true;   # the OpenRGB SDK server, as root, port 6742
services.soos.lights.enable = true;        # the soos-lights user unit (default false)
# services.soos.lights.port = 6742;        # types.port
# services.soos.lights.reduceMotion = true;
# services.soos.lights.keyboardBacklight = "auto";   # "auto" | "on" | "off"
```

- The options are gated on `services.soos.enable`, like every other. The user unit is a port of
  `packaging/soos-lights.service` with `ExecStart=<package>/bin/soos-lights --port <port>`;
  `reduceMotion` adds `SOOS_REDUCE_MOTION=1` to its environment only when true. It is installed
  for every user (`wantedBy = [ "default.target" ]`) and idles until the alarm signal is live.
- **It needs an OpenRGB SDK server on the port** for the RGB lights, normally
  `services.hardware.openrgb.enable`. The module adds a NixOS **warning** (not an assertion:
  OpenRGB may run another way) when that option is false: without it only a UPower keyboard
  backlight blinks.
- **Keyboard backlight** (GitHub #743 Part 5, `Docs/LIGHTS_CRATE.md` section 11).
  `services.soos.lights.keyboardBacklight` (`lib.types.enum [ "auto" "on" "off" ]`, default
  `"auto"`) sets how a white keyboard backlight exposed by UPower
  (`org.freedesktop.UPower.KbdBacklight`) behaves during the alarm: `"auto"` blinks it unless
  OpenRGB drives a laptop-type device (which may write the same LED; OpenRGB keyboards blink
  beside it), `"on"` always blinks it, `"off"` never does. A value other than `"auto"` appends
  `--keyboard-backlight <value>` to `ExecStart` (it wins over `lights.toml`); the default adds
  nothing, so the unit stays a port of `packaging/soos-lights.service`. The service is useful
  without OpenRGB: on a laptop with a white backlight and no OpenRGB server, only the keyboard
  blinks. It talks to UPower on the system bus (`AF_UNIX`, already allowed by the unit) and
  never starts `upowerd`.
- **OpenRGB listens on every interface by default** (`0.0.0.0`, OpenRGB's `NetworkProtocol.h`),
  and the upstream NixOS module has no host option. Bind it to loopback with this override in
  the host configuration (the soos module never overrides the upstream unit):

  ```nix
  systemd.services.openrgb.serviceConfig.ExecStart = lib.mkForce
    "${config.services.hardware.openrgb.package}/bin/openrgb --server --server-port ${toString config.services.hardware.openrgb.server.port} --server-host 127.0.0.1";
  ```

  Without `--server-host` in the effective `ExecStart` of the openrgb unit, the module adds a
  second warning: the server then listens on every interface. The NixOS firewall is on by
  default and neither module opens the port; keep it closed. `soos-lights` itself connects to
  loopback only and accepts the server only when every listener on the port belongs to root.
- `IPAddressAllow=localhost` and `IPAddressDeny=any` need cgroup BPF, which a user manager may
  not be allowed to attach; the loopback address in code is the control that always applies. The
  P1 run on the owner's host records what `systemd-analyze --user security soos-lights` reports
  (pending at the time of writing).
- Evaluated from a copy of the tree (without `target/` and `.git/`, walkthrough 315): with
  OpenRGB enabled and its stock `ExecStart`, `config.warnings` holds the listener warning; with
  the override above it is empty; with OpenRGB disabled it holds the server warning.

## 5c. The experimental ultrasonic sonar helper (`services.soos.sonar`), section soos-sonar-helper

> **Audibility warning.** The sonar plays a near-ultrasonic chirp (18.75–20.75 kHz, at most
> -20 dBFS) 25 times a second. Some young people and most pets hear 18–20 kHz tones. Enable it
> only with the consent of everyone in the room.

```nix
services.soos.sonar.enable = true;   # the soos-sonar-helper user unit (default false)
```

- **Experimental and off by default** (GitHub #819, ADR 2026-12-19 "Experimental Ultrasonic Sonar
  Presence Sensing"). The option adds `systemd.user.services.soos-sonar-helper`, a port of
  `packaging/soos-sonar-helper.service` with `ExecStart=<package>/bin/soos-sonar-helper --monitor`
  and the same namespace-free sandbox (`RestrictAddressFamilies=AF_UNIX`, `IPAddressDeny=any`,
  `MemoryDenyWriteExecute=yes`, `NoNewPrivileges=yes`, `LimitCORE=0`, `MemorySwapMax=0`).
- It plays only on the built-in speaker and records only the built-in microphone, read with
  `pactl` (so `services.pipewire.pulse.enable = true` or PulseAudio is needed); any other
  output means no emission. It never changes a volume, a mute or a port.
- Until the presence integration (GitHub #819 PR 3) it only prints verdict classes to the
  journal; the sonar never unlocks and never locks. `soos-sonar-helper --check-route` and
  `--self-test` check a machine by hand (`Docs/SONAR_HELPER_CRATE.md`).
- Streams use `pw-cat` only (pinned with `node.dont-reconnect` and `node.dont-fallback`), so
  `services.pipewire.enable = true` is needed; PulseAudio alone plays nothing.
- `--monitor` calibrates the empty room when it starts: `wantedBy` starts it at login, while
  you sit in front of the screen. Until PR 3/4 settle the baseline, restart it by hand after
  leaving the desk (`systemctl --user restart soos-sonar-helper.service`).

---

## 6. Tailscale and the NixOS firewall

`soos-remote` listens on a Unix socket only, so `tailscale serve` (or `funnel`) is what
publishes it. Three NixOS specifics:

**The firewall drops the request before it reaches `tailscaled`.** `tailscale serve` answers
on port 443 of the tailnet address; the decrypted packets are injected into `tailscale0` and
traverse the `INPUT` chain, where the NixOS firewall rejects them —
`networking.firewall.trustedInterfaces` defaults to `[ "lo" ]`. The symptom is the phone app
reporting the PC unreachable while `curl` from the PC itself succeeds (locally originated
traffic to the node's own address is routed over `lo`, which is trusted). The narrow fix is
preferred over trusting the whole interface, so that other locally bound ports stay closed to
the tailnet:

```nix
networking.firewall.interfaces."tailscale0".allowedTCPPorts = [ 443 ];
```

Verify the rule reached the live ruleset, not only the configuration:

```bash
grep tailscale0 "$(systemctl show firewall -p ExecStart --value \
  | sed -n 's/.*path=\([^ ]*\).*/\1/p' | head -1)"
# ip46tables -A nixos-fw -p tcp --dport 443 -j nixos-fw-accept -i tailscale0
```

**`services.tailscale.openFirewall` is `false` by default**, so UDP 41641 is closed and peers
fall back to a DERP relay. Everything works relayed; `openFirewall = true` lets the phone and
the PC connect directly. `tailscale ping <peer>` names the path it used (`via DERP(...)`
versus `via <address>:<port>`).

**`networking.firewall.checkReversePath` can stay at its default.** NixOS builds its rpfilter
chain with `-m rpfilter --validmark`, which is what `tailscaled` needs; `"loose"` is only
required for exit nodes and subnet routers (`services.tailscale.useRoutingFeatures`).

`tailscale serve` requires root unless the account is the declared operator
(`tailscale set --operator=<user>`).

---

## 7. The Android app (`devShells.android`)

A NixOS host has no Android SDK, and `scripts/android_build.sh` needs `ANDROID_HOME` with the
platform and build-tools that `android/app/build.gradle.kts` pins (`compileSdk = 36`,
`buildToolsVersion = "35.0.0"`, `minSdk = 29`, Java 17 source/target). `devShells.android`
provides exactly that:

- `androidenv.composeAndroidPackages` with `platformVersions = [ "36" ]` and
  `buildToolsVersions = [ "35.0.0" ]`, no emulator, no system images, no NDK (the app has no
  native code);
- its own nixpkgs instance with `allowUnfree` and `android_sdk.accept_license`, because the
  SDK components are unfree and carry a licence that must be accepted explicitly. Confining it
  to this shell keeps the rest of the flake free of both settings;
- `jdk17`, because the Gradle build targets `JVM_17` while a NixOS host commonly carries a
  newer default JDK;
- `GRADLE_OPTS` with `-Dorg.gradle.project.android.aapt2FromMavenOverride=<sdk>/build-tools/35.0.0/aapt2`.
  The Android Gradle plugin otherwise resolves a prebuilt `aapt2` from Maven, and that binary
  cannot run on NixOS. The override points the build at the SDK's own `aapt2`, which is the
  same binary `scripts/android_build.sh ci` uses for its permission check.

The build script still downloads the pinned Gradle distribution itself and refuses it unless
the SHA-256 matches `android/gradle/wrapper/gradle-wrapper.properties`, and
`android/gradle/verification-metadata.xml` already lists its components, so the default
`verify` mode runs strict with no bootstrap round:

```bash
nix develop .#android -c scripts/android_build.sh
```

The owner's release step (`Docs/RELEASING.md` section 2.7) runs the same shell in `release`
mode with the SHA-256 printed by the `Android (release build)` CI run:
`nix develop .#android -c scripts/android_build.sh release <sha256>`. CI uses the Temurin JDK and
the `aapt2` Gradle resolves from Maven, while this shell uses nixpkgs' `jdk17` and the SDK's own
`aapt2`, so the bytes may differ; the script then fails and nothing is signed. Build on a host
with the CI toolchain in that case.

The shell is declared for every system of the flake but is only meaningful on
`x86_64-linux`: the SDK build-tools that `androidenv` fetches are x86_64 binaries. It
evaluates on `aarch64-linux` (so `nix flake show` stays green there) and would produce a
toolchain that cannot run.

**Not yet exercised.** The shell evaluates and provides the toolchain; the APK build has not
been run through it in this change, so the aapt2 override and the strict dependency
verification are reasoned from the pinned versions, not from a green run. Treat the first run
as the validation step, and record its result here.

---

## 8. Desktop integration that is not the module's business

`soos-remote` reports exactly what logind's `LockedHint` says
(`Docs/REMOTE_COMPANION.md` §3). On a Hyprland-plus-shell host, the lock path may set the
hint while the unlock path never clears it; logind then reports `LockedHint=true` with
`Active=true`, and the page and the Android app show *Locked* forever — including right after
a successful remote unlock, which makes a working feature look broken. The lock and unlock
wrappers are host configuration, not repository code, so the fix belongs in the host's
home-manager (or compositor) configuration: have the unlock path call

```
busctl --system call org.freedesktop.login1 /org/freedesktop/login1/session/auto \
  org.freedesktop.login1.Session SetLockedHint b false
```

only after the locker actually closed, so a failed unlock never reports an open session.
`hyprlock` and the sway-family lockers never set the hint at all; §3 of the companion page
gives the wrapper pattern.

---

## 9. Flake-input semantics worth knowing before debugging

A host that consumes this repository as a `git+file:` input evaluates the **working tree**
when it is dirty: `nix` prints `warning: Git tree '<path>' is dirty` and uses uncommitted
changes to tracked files. Untracked files are invisible, which is the usual reason a freshly
added `nix/*.nix` file is "not found". `nix flake update <input>` moves the lock to a new
commit; a dirty tree needs no lock update at all.

For Rust work in a checkout, `devShells.default` carries the build inputs of the package plus
`cargo`, `rustc`, `clippy` and `rustfmt`, with `ORT_SKIP_DOWNLOAD=1` already set. The
distribution build command is the one in `Docs/PACKAGING_AND_PROVISIONING.md`:

```bash
nix develop -c cargo build --locked --release --workspace \
  --no-default-features --features system-onnxruntime
```

---

## 10. Verification checklist

```bash
# 1. The flake outputs evaluate and the package builds.
nix flake show
nix build .#soos .#soos-models

# 2. The package layout matches what the units expect.
ls result/lib/security/pam_soos.so result/libexec/soos/soos-daemon \
   result/libexec/soos/provision-master-key
ls result/lib/*.so            # must not exist: the cdylib was renamed, not copied

# 3. The repository gate. A change under nix/ or Docs/ can still break an
#    invariant (Docs/README.md must index every page under Docs/).
nix develop -c cargo test --locked -p soos-invariants --lib

# 4. On the host, after nixos-rebuild switch.
systemctl status soos-daemon
systemctl --user show soos-remote.service -p FragmentPath -p ActiveState --value
```

### Part of the invariant suite cannot pass on a NixOS host

Step 3 does not reach zero failures on NixOS, and that is not a regression. Three harnesses
are FHS-dependent by construction:

- `tests/invariants/src/daemon_check_config_contract.rs:58` resolves `bash` as `/usr/bin/bash`
  or `/bin/bash` and panics `bash available` otherwise. NixOS has neither; `/bin/sh` is a
  symlink into the store and `/usr/bin/env` is the only entry of `/usr/bin`.
- the same file (`:192`, `:224`), `installer_contract.rs:622` and
  `install_presence_warmup_contract.rs:337` run the installer scripts with
  `.env_clear().env("PATH", ".../usr/bin:/bin")`, a `PATH` that resolves to nothing here.
- the `cargo`-graph assertions of `system_onnxruntime_contract` run against the nixpkgs
  toolchain (`cargo 1.95.0` in `devShells.default` at the time of writing) rather than the
  `rust-toolchain.toml` pin (`1.98.1`).

The method that does work is a differential run: check out the merge base in a separate
worktree and compare the failing sets, which must be identical.

```bash
git worktree add --detach /tmp/soos-base <merge-base>
cd /tmp/soos-base && nix develop <checkout> -c cargo test --locked -p soos-invariants --lib \
  2>&1 | grep -oE '^    [a-z_]+::test_[a-z0-9_]+$' | sort -u > /tmp/base.txt
# same command in the working tree -> /tmp/work.txt, then:
diff /tmp/base.txt /tmp/work.txt    # empty means the change added no failure
```

At the time of writing that set is 71 tests of `setup_user_phase_contract`,
`setup_deps_contract`, `setup_contract`, `install_presence_warmup_contract`,
`install_gdm_followups_contract`, `daemon_check_config_contract`,
`system_onnxruntime_contract`, `arch_faillock_ci_contract`, `packaging_ownership_contract`
and three `remote_*` contracts, out of 924. The CI of this repository runs the suite on an FHS
runner, where it is green; a NixOS host is not a substitute for that run.

---

## 11. Deliberate gaps

The module is not a full port of `scripts/install.sh`. What it does not provide:

- **The push sender system units.** `packaging/soos-push-sender@.service` and `.socket` are
  not ported, so `push_notifications = true` in `remote.toml` has no sender on NixOS. The
  root-free user unit of `scripts/install_remote.sh` is not installed either.
- **The udev and polkit fragments.** `packaging/udev/72-soos-network-lock-rfkill.rules` and
  `packaging/polkit/49-soos-network-lock.rules` are not declared, so the opt-in Wi-Fi lock
  (`Docs/NETWORK_LOCK.md`) needs manual wiring.
- **Lock-screen activation.** The package ships the GNOME Shell extension and the hyprlock
  fragment under `share/`, but nothing enables them, and `soos-lockstatus` /
  `soos-lock-widget` have no unit (`Docs/LOCKSCREEN_WIDGET.md`).
- **Display-manager hardening and the distribution harnesses.** The GDM hardening of
  `soos-admin`, the Fedora `authselect` flow and `tests/distro/` all assume FHS hosts.
- **No NixOS VM test.** `flake.nix` exposes no `checks`, so nothing automatically proves the
  module boots: the checklist of §10 is manual, and the CI of this repository never evaluates
  the flake.
