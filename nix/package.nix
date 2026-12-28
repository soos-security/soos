# The soos workspace built the way the distribution packages build it
# (Docs/PACKAGING_AND_PROVISIONING.md §"system-onnxruntime", Docs/NIXOS.md §2):
# every default feature off, `system-onnxruntime` on, so libonnxruntime comes
# from nixpkgs through pkg-config instead of the ort-sys binary download. The
# output mirrors the FHS layout of packaging/arch/PKGBUILD under $out (bin/,
# lib/security/, libexec/soos/, share/).
{ lib
, rustPlatform
, pkg-config
, makeWrapper
, linux-pam
, openssl
, onnxruntime
  # soos-gui dlopens its windowing and GL libraries at runtime (same list as
  # scripts/check_build_deps.sh --print-packages gui); they are wrapped into
  # LD_LIBRARY_PATH, never linked.
, libxkbcommon
, wayland
, libglvnd
, xorg
}:

rustPlatform.buildRustPackage {
  pname = "soos";
  # Single source of truth: [workspace.package] version, inherited by every
  # member. Never a second copy to keep in step.
  version = (builtins.fromTOML (builtins.readFile ../Cargo.toml)).workspace.package.version;

  # Only what the build reads. With `lib.cleanSource ../.` every file of the
  # repository is an input, so editing Docs/, AI/ or android/ rebuilds the whole
  # workspace, and the `result` symlink of a previous build is an input that
  # changes on every build. The list is exhaustive on purpose: a missing entry
  # fails the build with the path it wanted, never silently.
  #   - the workspace manifests, and every member listed in [workspace.members]
  #     (cargo loads each member manifest even to build a single binary);
  #   - all of packaging/, because soos-admin-cli embeds three fragments of it
  #     with include_str! (crates/admin-cli/src/pam_stack.rs the Arch PAM
  #     snippet, crates/admin-cli/src/network_lock.rs the polkit and udev rules)
  #     and postInstall installs the lock-screen adapters from it;
  #   - the one script postInstall installs.
  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../rust-toolchain.toml
      ../crates
      ../tests/invariants
      ../tests/fixtures
      # soos-inference-ort embeds the pinned model manifest with include_str!
      # (crates/inference-ort/src/pinned.rs, GitHub #668).
      ../models/manifest.toml
      ../packaging
      ../scripts/provision_master_key.sh
    ];
  };
  cargoLock.lockFile = ../Cargo.lock;

  # soos-gui invokes its privileged helpers through fixed absolute paths
  # (crates/gui-onboarding/src/privileged.rs; the vector runs as root, so no PATH lookup).
  # On NixOS the setuid pkexec lives in /run/wrappers/bin and the system tools
  # in the current system profile, never /usr/bin.
  postPatch = ''
    substituteInPlace crates/gui-onboarding/src/privileged.rs \
      --replace-fail '"/usr/bin/pkexec"' '"/run/wrappers/bin/pkexec"' \
      --replace-fail '"/usr/bin/systemctl"' '"/run/current-system/sw/bin/systemctl"'
    substituteInPlace crates/admin-cli/src/programs.rs \
      --replace-fail '"/usr/sbin/usermod"' '"/run/current-system/sw/bin/usermod"' \
      --replace-fail '"/usr/bin/journalctl"' '"/run/current-system/sw/bin/journalctl"' \
      --replace-fail '"/usr/bin/systemctl"' '"/run/current-system/sw/bin/systemctl"' \
      --replace-fail '"/usr/bin/tailscale"' '"/run/current-system/sw/bin/tailscale"' \
      --replace-fail '"/usr/libexec/soos/soos-daemon"' "\"$out/libexec/soos/soos-daemon\"" \
      --replace-fail '"/usr/bin/soos-enroll"' "\"$out/bin/soos-enroll\""
  '';

  nativeBuildInputs = [
    pkg-config
    rustPlatform.bindgenHook
    makeWrapper
  ];

  buildInputs = [
    linux-pam
    openssl
    onnxruntime
  ];

  buildNoDefaultFeatures = true;
  buildFeatures = [ "system-onnxruntime" ];
  cargoBuildFlags = [ "--workspace" ];

  env = {
    # Never consult the ort-sys download cache (same guard as CI).
    ORT_SKIP_DOWNLOAD = "1";
    # soos-gui runs `pkexec <SOOS_BINDIR>/soos-enroll` and `<SOOS_BINDIR>/soos-admin`
    # (crates/gui-onboarding/build.rs); point it at this package's bin directory.
    SOOS_BINDIR = "${placeholder "out"}/bin";
  };

  # The test suite needs the deployed models, a camera and the pinned toolchain;
  # it runs through run_tests.sh in a checkout, not inside the sandbox.
  doCheck = false;

  postInstall = ''
    # Linux-PAM loads pam_<name>.so; cargo names the cdylib libpam_soos.so.
    install -d "$out/lib/security"
    mv "$out/lib/libpam_soos.so" "$out/lib/security/pam_soos.so"

    # Same libexec layout as the packages (packaging/soos-daemon.service,
    # packaging/soos-push-sender@.service point into libexec/soos/).
    install -d "$out/libexec/soos"
    ln -s "$out/bin/soos-daemon" "$out/libexec/soos/soos-daemon"
    ln -s "$out/bin/soos-push-sender" "$out/libexec/soos/soos-push-sender"
    install -Dm755 scripts/provision_master_key.sh "$out/libexec/soos/provision-master-key"

    # soos-cli (GitHub #832 PR 2) is built and installed in $out/bin with soos-admin and
    # soos-enroll, the siblings it forwards to (found next to it through /proc/self/exe).

    # soos-setup (the setup wizard, GitHub #707) drives scripts/setup.sh of a source checkout
    # and refuses NixOS; no package ships it. It is removed so that `soos-cli setup` from this
    # package exits 127 with its source-checkout hint instead of running a scripts/setup.sh
    # of the current directory (ADR 2026-12-18, PR 3 amendment; contract SCF7).
    rm -f "$out/bin/soos-setup"

    # soos-lights (GitHub #743 part 3) is built and installed in $out/bin with the other
    # workspace binaries; its user unit comes from nix/module.nix (services.soos.lights).
    # soos-sonar-helper (GitHub #819 PR 2) likewise; its user unit comes from nix/module.nix
    # (services.soos.sonar, off by default).

    # Lock-screen adapters (Docs/LOCKSCREEN_WIDGET.md).
    for f in metadata.json extension.js stylesheet.css; do
      install -Dm644 "packaging/gnome-shell/soos-lockscreen@soos/$f" \
        "$out/share/gnome-shell/extensions/soos-lockscreen@soos/$f"
    done
    install -Dm644 packaging/lockscreen/hyprlock-soos.conf \
      "$out/share/soos/lockscreen/hyprlock-soos.conf"
    install -Dm644 packaging/lockscreen/soos-banner.png \
      "$out/share/soos/lockscreen/soos-banner.png"
    # The opt-in quickshell lock-screen eyes (GitHub #840, Docs/LOCKSCREEN_WIDGET.md section
    # 14); no NixOS option: the locker loads these files through constant file: URLs.
    for f in LockEyesFeed.qml LockEyesEyes.qml; do
      install -Dm644 "packaging/quickshell/SoosLockEyes/$f" \
        "$out/share/soos/quickshell/SoosLockEyes/$f"
    done
    for f in packaging/quickshell/SoosLockEyes/core/*.mjs; do
      install -Dm644 "$f" "$out/share/soos/quickshell/SoosLockEyes/core/$(basename "$f")"
    done
    # The lock-screen designs of quickshell (GitHub #1008, same page, section 17).
    for f in SoosDesigns.qml Curtain.qml Banner.qml Eyes.qml DesignsFeed.qml designs.js; do
      install -Dm644 "packaging/quickshell/SoosLockDesigns/$f" \
        "$out/share/soos/quickshell/SoosLockDesigns/$f"
    done

    # Desktop entry, AppStream metainfo and icon of soos-gui (GitHub #361).
    install -Dm644 packaging/desktop/io.github.soos_security.soos.desktop "$out/share/applications/io.github.soos_security.soos.desktop"
    install -Dm644 packaging/desktop/io.github.soos_security.soos.metainfo.xml "$out/share/metainfo/io.github.soos_security.soos.metainfo.xml"
    install -Dm644 packaging/desktop/io.github.soos_security.soos.svg "$out/share/icons/hicolor/scalable/apps/io.github.soos_security.soos.svg"

    # The desktop app is soos; soos-gui stays a deprecated alias (ADR 2026-12-18 "Two
    # User-Facing Entry Points: `soos` and `soos-cli`"), linked to the wrapped program below.
    wrapProgram "$out/bin/soos" \
      --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath [
        libxkbcommon
        wayland
        libglvnd
        xorg.libX11
        xorg.libXcursor
        xorg.libXi
        xorg.libXrandr
      ]}
    ln -s soos "$out/bin/soos-gui"
  '';

  meta = {
    description = "Local facial biometric authentication PAM module and daemon for Linux";
    homepage = "https://github.com/soos-security/soos";
    license = lib.licenses.agpl3Plus;
    platforms = lib.platforms.linux;
    mainProgram = "soos";
  };
}
