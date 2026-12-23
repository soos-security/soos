# NixOS module for soos. Replaces scripts/install.sh on NixOS: the 'soos' system
# group, the hardened soos-daemon system service (a faithful port of
# packaging/soos-daemon.service), model deployment into /var/lib/soos/models from
# the nix store (so the ConditionPathExists of the shipped unit becomes an
# ExecStartPre guarantee), first-start master-key provisioning, opt-in PAM
# activation, the opt-in soos-remote user service
# (services.soos.remote.enable, the replacement for
# scripts/install_remote.sh) and the opt-in soos-lights user service
# (services.soos.lights.enable, the intruder alarm lights through OpenRGB). PAM activation is opt-in exactly like everywhere
# else in soos (scripts/setup.sh never activates PAM either): list the PAM
# services in services.soos.pam.services. pam_soos.so answers PAM_IGNORE on any
# error, so the password prompt always continues to work.
{ config, lib, pkgs, ... }:

let
  cfg = config.services.soos;

  # The OpenRGB facts the lights warnings read (spec AI/architect_spec_intruder_alarm.md
  # section 3.8). Read through lib.attrByPath with safe defaults, so evaluation never fails
  # when the openrgb module or its unit is absent; the soos module never defines that unit.
  openrgbEnabled = lib.attrByPath [ "services" "hardware" "openrgb" "enable" ] false config;
  openrgbExecStart = lib.concatStringsSep " " (lib.toList
    (lib.attrByPath [ "systemd" "services" "openrgb" "serviceConfig" "ExecStart" ] "" config));

  tomlFormat = pkgs.formats.toml { };
  daemonToml = tomlFormat.generate "soos-daemon.toml" cfg.settings;

  # Runs inside the soos-daemon sandbox as root:soos (umask 0077): StateDirectory
  # already created /var/lib/soos, ProtectSystem=strict still allows it through
  # StateDirectory/ReadWritePaths, DevicePolicy=closed still exposes /dev/urandom
  # for the master key.
  prepareState = pkgs.writeShellScript "soos-daemon-prepare" ''
    set -eu
    install -d -m 0755 /var/lib/soos /var/lib/soos/models
    install -d -m 0700 /var/lib/soos/biometrics /var/lib/soos/evidence
    for f in ${cfg.modelsPackage}/*; do
      dest="/var/lib/soos/models/$(basename "$f")"
      cmp -s "$f" "$dest" || install -m 0644 "$f" "$dest"
    done
    ${cfg.package}/libexec/soos/provision-master-key
  '';

  pamModulePath = "${cfg.package}/lib/security/pam_soos.so";
in
{
  options.services.soos = {
    enable = lib.mkEnableOption "soos, local face unlock (PAM module and daemon)";

    package = lib.mkOption {
      type = lib.types.package;
      default = pkgs.soos;
      defaultText = lib.literalExpression "pkgs.soos";
      description = "The soos workspace build to run and to expose in PATH.";
    };

    modelsPackage = lib.mkOption {
      type = lib.types.package;
      default = pkgs.soos-models;
      defaultText = lib.literalExpression "pkgs.soos-models";
      description = ''
        Directory with the attested ONNX models and their manifest.toml, deployed
        to /var/lib/soos/models before each daemon start.
      '';
    };

    settings = lib.mkOption {
      type = tomlFormat.type;
      default = { };
      example = lib.literalExpression ''
        {
          preview = {
            enabled = true;
            allowed_uids = [ 1000 ];
          };
        }
      '';
      description = ''
        Contents of /etc/soos/daemon.toml, the only configuration file
        soos-daemon reads (crates/daemon/src/config.rs; Docs/DAEMON.md §1.5).
        The daemon follows the /etc symlink and checks the store target is a
        regular file. An empty attrset writes no file and the daemon runs on
        its built-in defaults.
      '';
    };

    pam = {
      services = lib.mkOption {
        type = lib.types.listOf lib.types.str;
        default = [ ];
        example = [ "sudo" ];
        description = ''
          PAM services that try face verification before the password module.
          For each listed service an `auth sufficient pam_soos.so` rule is
          inserted just before pam_unix: a face match authenticates, anything
          else (no daemon, no camera, no enrollment, kill switch, timeout) is
          PAM_IGNORE and the stack falls through to the password.
        '';
      };

      passwordFailedEvents = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = ''
          Also insert, after pam_unix, the optional
          `pam_soos.so event=password-failed timeout_ms=20` rule that reports
          failed password attempts to the daemon (intrusion snapshots and the
          phone companion's alerts; packaging/pam/*/system-auth.snippet line 2).
          Only reached when pam_unix fails; never changes the PAM result.
        '';
      };
    };

    remote = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = false;
        description = ''
          Install the soos-remote user service, a faithful port of
          packaging/soos-remote.service (Docs/REMOTE_COMPANION.md §4). It is the
          NixOS replacement for scripts/install_remote.sh, which builds its own
          binaries into ~/.local/bin and never applies here.

          The service reads `$XDG_CONFIG_HOME/soos/remote.toml` (mode 0600),
          which stays a per-user file because it carries the owner's Tailscale
          login: this module never writes it. Until the owner writes one with a
          non-empty `allowed_logins`, the unit exits 78 (EX_CONFIG) and is not
          restarted. Reaching the page from a phone also needs Tailscale on this
          host (`services.tailscale.enable`) and
          `tailscale serve --bg unix:$XDG_RUNTIME_DIR/soos-remote/remote.sock`,
          which is the owner's step, never this module's.

          Two consequences worth knowing on a shared host. The unit is
          installed for every user (`wantedBy = [ "default.target" ]`), so a
          user who never writes a `remote.toml` gets a unit that exits 78 at
          login and stays `failed`; that is deliberate, because the obvious
          alternative (`ConditionPathExists` on the file) would silently skip
          the service for a user whose `XDG_CONFIG_HOME` is not the default,
          turning a visible refusal into a silent one. And this option does
          nothing on its own: like every other option here it is gated on
          `services.soos.enable`.
        '';
      };

      # Stable root-owned lock-screen paths (GitHub #743, spec
      # AI/architect_spec_intruder_alarm.md section 1a.4).
      lockScreenPrograms = lib.mkOption {
        type = lib.types.attrsOf lib.types.path;
        default = { };
        example = lib.literalExpression ''{ quickshell = "''${myQuickshell}/bin/.quickshell-wrapped"; }'';
        description = ''
          Lock-screen executables exposed at the stable root-owned path
          /etc/soos/lock-screen/<name> (a symbolic link into the store, updated
          by every rebuild). List that path in `lock_screen_programs` of
          remote.toml; soos-remote re-resolves it every 10 s, so an upgrade
          needs no restart. Names: [a-z0-9][a-z0-9-]{0,31}.

          The target should be a store path (for example
          `"''${pkg}/bin/.quickshell-wrapped"`). A plain string outside the
          store is linked as is, not copied, and its ownership is not checked
          by this module. The kill switch /etc/soos/disabled is never managed
          by this option. Like every option here it is gated on
          `services.soos.enable`, not on `remote.enable`.
        '';
      };
    };

    # Intruder alarm lights (GitHub #743 part 3, Docs/LIGHTS_CRATE.md, Docs/NIXOS.md).
    lights = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = false;
        description = ''
          Install the soos-lights user service (a port of
          packaging/soos-lights.service): while the intruder alarm flashes, every
          device of the local OpenRGB SDK server strobes red, and each device gets
          its previous lighting back afterwards.

          Photosensitivity warning: the strobe flashes the room lighting with a
          300 ms cycle inside a burst (3 flashes of 150 ms, 150 ms apart, the third
          ending at 750 ms, then 750 ms dark, a 1.5 s period), at most three flashes in any one second (the
          WCAG 2.3.1 general limit), a large saturated-red flash for everyone in
          the room.
          `reduceMotion` gives a 1 Hz pulse; lights.toml can set `pulse` or
          `steady` per device.

          Needs `services.hardware.openrgb.enable = true` (or another OpenRGB SDK
          server on `port`). OpenRGB listens on every interface by default: bind it
          to loopback by adding `--server-host 127.0.0.1` to the ExecStart of the
          openrgb system unit with lib.mkForce (Docs/NIXOS.md, section
          soos-lights), and keep the firewall closed on the port. Like every option
          here it is gated on `services.soos.enable`.
        '';
      };

      port = lib.mkOption {
        type = lib.types.port;
        default = 6742;
        description = "TCP port of the OpenRGB SDK server on loopback (soos-lights --port).";
      };

      reduceMotion = lib.mkOption {
        type = lib.types.bool;
        default = false;
        description = ''
          Photosensitivity: pulse at 1 Hz instead of the strobe (SOOS_REDUCE_MOTION=1).
          The strobe flashes the room lighting three times in 750 ms every 1.5 s
          (at most three flashes per second, the WCAG 2.3.1 general limit).
        '';
      };

      # GitHub #743 Part 5: the UPower keyboard backlight fallback (Docs/LIGHTS_CRATE.md).
      keyboardBacklight = lib.mkOption {
        type = lib.types.enum [ "auto" "on" "off" ];
        default = "auto";
        description = ''
          The white keyboard backlight exposed by UPower
          (org.freedesktop.UPower.KbdBacklight) during the intruder alarm
          (soos-lights --keyboard-backlight; also `[keyboard_backlight] mode` in
          lights.toml, which this option overrides when it is not "auto").
          "auto" blinks it with the lights rhythm unless OpenRGB drives a
          laptop-type device (which may write the same LED); OpenRGB keyboards
          blink beside it. "on" always blinks it, "off" never does (the bus is
          then used only to put back a level left by a crash). The level is
          saved before the first change and restored afterwards. The service is
          useful without OpenRGB: only the keyboard backlight blinks then.
        '';
      };
    };

    # Experimental ultrasonic sonar helper (GitHub #819 PR 2, Docs/SONAR_HELPER_CRATE.md).
    sonar = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = false;
        description = ''
          Experimental, off by default: install the soos-sonar-helper user service
          (a port of packaging/soos-sonar-helper.service). It plays a
          near-ultrasonic chirp (18.75-20.75 kHz, at most -20 dBFS, the sink volume
          never changed) on the built-in speaker only, never on headphones,
          Bluetooth, USB or HDMI, and analyses its echo in memory; no audio is
          stored, logged or sent. Some young people and most pets hear 18-20 kHz
          tones: enable it only with the consent of everyone in the room. The
          sonar never unlocks and never locks; until the presence integration
          (GitHub #819 PR 3) it only prints verdicts to the journal. Like every
          option here it is gated on `services.soos.enable`.
        '';
      };
    };
  };

  config = lib.mkIf cfg.enable {
    users.groups.soos = { };

    environment.systemPackages = [ cfg.package ];

    # One environment.etc definition: the daemon configuration and the stable
    # lock-screen symbolic links (source only, so each entry stays a root-owned
    # symlink into the store whose canonical path is what journald reports).
    environment.etc = lib.mkMerge [
      {
        "soos/daemon.toml" = lib.mkIf (cfg.settings != { }) {
          source = daemonToml;
        };
      }
      (lib.mapAttrs' (
        name: path: lib.nameValuePair "soos/lock-screen/${name}" { source = path; }
      ) cfg.remote.lockScreenPrograms)
    ];

    assertions = lib.mapAttrsToList (name: _: {
      assertion = builtins.match "[a-z0-9][a-z0-9-]{0,31}" name != null;
      message = "services.soos.remote.lockScreenPrograms: the name `${name}` must match [a-z0-9][a-z0-9-]{0,31}.";
    }) cfg.remote.lockScreenPrograms;

    # Per-user companion (GitHub #339): same sandbox as
    # packaging/soos-remote.service, binary from this package instead of
    # ~/.local/bin. Never enabled by services.soos.enable alone.
    systemd.user.services.soos-remote = lib.mkIf cfg.remote.enable {
      description = "soos remote companion (lock status and remote lock over Tailscale Serve)";
      documentation = [ "https://github.com/soos-security/soos/blob/main/Docs/REMOTE_COMPANION.md" ];
      wantedBy = [ "default.target" ];

      serviceConfig = {
        Type = "exec";
        ExecStart = "${cfg.package}/bin/soos-remote";
        Restart = "on-failure";
        RestartSec = 5;
        # EXIT_CONFIG (78, EX_CONFIG): configuration and root refusals are not retried.
        RestartPreventExitStatus = 78;
        NoNewPrivileges = true;
        # AF_NETLINK only for getifaddrs of the tailnet self-origin check (GitHub #898).
        RestrictAddressFamilies = "AF_UNIX AF_NETLINK";
        LockPersonality = true;
        MemoryDenyWriteExecute = true;
        RestrictRealtime = true;
        RestrictSUIDSGID = true;
        SystemCallArchitectures = "native";
        UMask = "0077";
      };
    };

    # Intruder alarm lights (GitHub #743 part 3): same sandbox as
    # packaging/soos-lights.service; never enabled by services.soos.enable alone.
    systemd.user.services.soos-lights = lib.mkIf cfg.lights.enable {
      description = "soos intruder alarm lights (OpenRGB)";
      documentation = [ "https://github.com/soos-security/soos/blob/main/Docs/LIGHTS_CRATE.md" ];
      after = [ "graphical-session.target" ];
      wantedBy = [ "default.target" ];
      environment = lib.optionalAttrs cfg.lights.reduceMotion { SOOS_REDUCE_MOTION = "1"; };

      serviceConfig = {
        Type = "exec";
        ExecStart =
          "${cfg.package}/bin/soos-lights --port ${toString cfg.lights.port}"
          + lib.optionalString (cfg.lights.keyboardBacklight != "auto")
            " --keyboard-backlight ${cfg.lights.keyboardBacklight}";
        Restart = "on-failure";
        RestartSec = 2;
        # EXIT_CONFIG (78): bad argument, runtime directory, lights.toml or a second instance.
        RestartPreventExitStatus = 78;
        NoNewPrivileges = true;
        RestrictAddressFamilies = "AF_UNIX AF_INET AF_INET6";
        IPAddressDeny = "any";
        IPAddressAllow = "localhost";
        LockPersonality = true;
        MemoryDenyWriteExecute = true;
        RestrictRealtime = true;
        RestrictSUIDSGID = true;
        SystemCallArchitectures = "native";
        UMask = "0077";
        UnsetEnvironment = "RUST_LOG";
        LimitCORE = 0;
        SystemCallFilter = "@system-service";
        SystemCallErrorNumber = "EPERM";
        RestrictNamespaces = true;
      };
    };

    # Experimental ultrasonic sonar helper (GitHub #819 PR 2): same sandbox as
    # packaging/soos-sonar-helper.service; off by default, never enabled by
    # services.soos.enable alone.
    systemd.user.services.soos-sonar-helper = lib.mkIf cfg.sonar.enable {
      description = "soos experimental ultrasonic sonar helper (opt-in, off by default)";
      documentation = [ "https://github.com/soos-security/soos/blob/main/Docs/SONAR_HELPER_CRATE.md" ];
      after = [ "pipewire.service" "pipewire-pulse.service" "pulseaudio.service" ];
      wantedBy = [ "default.target" ];

      serviceConfig = {
        Type = "exec";
        ExecStart = "${cfg.package}/bin/soos-sonar-helper --monitor";
        Restart = "on-failure";
        RestartSec = 30;
        # 2: a refusal (route or calibration), 78 (EX_CONFIG): bad argument or environment.
        RestartPreventExitStatus = "2 78";
        NoNewPrivileges = true;
        RestrictAddressFamilies = "AF_UNIX";
        IPAddressDeny = "any";
        LockPersonality = true;
        MemoryDenyWriteExecute = true;
        RestrictRealtime = true;
        RestrictSUIDSGID = true;
        SystemCallArchitectures = "native";
        UMask = "0077";
        LimitCORE = 0;
        MemorySwapMax = 0;
        SystemCallFilter = "@system-service";
        SystemCallErrorNumber = "EPERM";
        RestrictNamespaces = true;
      };
    };

    # Reminders, not assertions: a user may run OpenRGB some other way (section 3.8).
    warnings = lib.optionals cfg.lights.enable (
      lib.optional (!openrgbEnabled)
        "services.soos.lights.enable is set but services.hardware.openrgb.enable is false: soos-lights needs an OpenRGB SDK server on port ${toString cfg.lights.port} for the RGB lights; without it only a UPower keyboard backlight blinks."
      ++ lib.optional (openrgbEnabled && !(lib.hasInfix "--server-host" openrgbExecStart))
        "services.soos.lights: the OpenRGB server runs without --server-host, so it listens on every interface (0.0.0.0). Bind it to loopback with --server-host 127.0.0.1 (Docs/NIXOS.md, section soos-lights) and keep the firewall closed on the port."
    );

    systemd.services.soos-daemon = {
      description = "soos Local Facial Biometric Authentication Daemon";
      documentation = [ "https://github.com/soos-security/soos" ];
      after = [ "local-fs.target" "systemd-udevd.service" ];
      wants = [ "systemd-udevd.service" ];
      # With Type=notify the greeter waits for READY=1 (socket bound), GitHub #203.
      before = [ "display-manager.service" ];
      wantedBy = [ "multi-user.target" ];
      # Bounded restarts (GitHub #167/#287): 5 x (TimeoutStartSec 60 + RestartSec 2)
      # = 310 s <= 320 s.
      startLimitIntervalSec = 320;
      startLimitBurst = 5;
      # /etc/soos/daemon.toml is read once at start: restart on a settings change.
      restartTriggers = lib.optional (cfg.settings != { }) daemonToml;

      serviceConfig = {
        Type = "notify";
        NotifyAccess = "main";
        TimeoutStartSec = 60;
        User = "root";
        Group = "soos";
        ExecStartPre = prepareState;
        ExecStart = "${cfg.package}/libexec/soos/soos-daemon";
        Restart = "on-failure";
        RestartSec = 2;
        UMask = "0077";

        RuntimeDirectory = "soos";
        RuntimeDirectoryMode = "0750";
        # Keep /run/soos across a daemon stop or restart: it holds the dead-man
        # stamp and any lost-mode latch armed there before an upgrade (PPHY-02,
        # GitHub #570). The persistent latch lives in /var/lib/soos/latch
        # (StateDirectory and ReadWritePaths below; GitHub #908).
        RuntimeDirectoryPreserve = "yes";
        StateDirectory = "soos";
        StateDirectoryMode = "0755";
        ReadWritePaths = [ "/var/lib/soos" "/run/soos" ];

        # Security sandbox, identical to packaging/soos-daemon.service
        # (ARCHITECTURE.md §10; see that file for the rationale of every line).
        NoNewPrivileges = true;
        PrivateTmp = true;
        ProtectHome = true;
        ProtectSystem = "strict";
        DevicePolicy = "closed";
        DeviceAllow = "char-video4linux rw";
        RestrictAddressFamilies = "AF_UNIX";
        LockPersonality = true;
        MemoryDenyWriteExecute = true;
        RestrictSUIDSGID = true;
        SystemCallArchitectures = "native";
        CapabilityBoundingSet = "CAP_IPC_LOCK CAP_CHOWN CAP_FOWNER CAP_DAC_OVERRIDE";
        AmbientCapabilities = "";
        SystemCallFilter = "@system-service";
        SystemCallErrorNumber = "EPERM";
        ProtectKernelTunables = true;
        ProtectKernelModules = true;
        ProtectKernelLogs = true;
        ProtectControlGroups = true;
        ProtectClock = true;
        ProtectHostname = true;
        RestrictNamespaces = true;
        RestrictRealtime = true;
        PrivateNetwork = true;
        IPAddressDeny = "any";
        # ProtectProc/ProcSubset and PrivateDevices stay unset on purpose
        # (session_policy.rs reads peer cgroups; the camera lives in /dev).
      };
    };

    security.pam.services = lib.listToAttrs (map
      (svc: lib.nameValuePair svc {
        rules.auth = {
          soos = {
            control = "sufficient";
            modulePath = pamModulePath;
            # Just before pam_unix (autoOrderRules spaces rules by 100).
            order = config.security.pam.services.${svc}.rules.auth.unix.order - 10;
          };
        } // lib.optionalAttrs cfg.pam.passwordFailedEvents {
          soos-event = {
            control = "optional";
            modulePath = pamModulePath;
            settings = {
              event = "password-failed";
              timeout_ms = 20;
            };
            # Just after pam_unix: reached only when the password failed
            # (pam_unix is sufficient, success never gets here).
            order = config.security.pam.services.${svc}.rules.auth.unix.order + 10;
          };
        };
      })
      cfg.pam.services);
  };
}
