{
  # NixOS support for soos. The FHS packages (.deb, .rpm, Arch) and
  # scripts/setup.sh cannot work on NixOS (/usr is immutable, PAM stacks are
  # generated), so this flake provides the same artifacts the distribution
  # packages ship, plus a NixOS module that replaces scripts/install.sh:
  # soos-daemon as a hardened systemd service, the attested models deployed from
  # fixed-output derivations (same SHA-256 as models/manifest.toml), first-boot
  # master-key provisioning, opt-in PAM activation through
  # security.pam.services.<name>.rules and the opt-in soos-remote user service
  # that replaces scripts/install_remote.sh.
  #
  # Docs/NIXOS.md records every FHS assumption that breaks here, the fix applied
  # and the command that verifies it; read it before changing anything in nix/.
  description = "soos — local face unlock for Linux: PAM module, daemon and tools";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forAllSystems = nixpkgs.lib.genAttrs systems;
      pkgsFor = system: import nixpkgs {
        inherit system;
        overlays = [ self.overlays.default ];
      };
    in
    {
      overlays.default = final: _prev: {
        soos = final.callPackage ./nix/package.nix { };
        soos-models = final.callPackage ./nix/models.nix { };
      };

      packages = forAllSystems (system:
        let pkgs = pkgsFor system;
        in {
          inherit (pkgs) soos soos-models;
          default = pkgs.soos;
        });

      nixosModules = {
        soos = { ... }: {
          imports = [ ./nix/module.nix ];
          nixpkgs.overlays = [ self.overlays.default ];
        };
        default = self.nixosModules.soos;
      };

      devShells = forAllSystems (system:
        let
          pkgs = pkgsFor system;

          # The Android SDK components are unfree and their licence must be
          # accepted explicitly. That stays confined to this shell's own nixpkgs
          # instance: nothing else in the flake needs allowUnfree.
          androidPkgs = import nixpkgs {
            inherit system;
            config = {
              allowUnfree = true;
              android_sdk.accept_license = true;
            };
          };
          # Exactly what android/app/build.gradle.kts pins (compileSdk 36,
          # buildToolsVersion 35.0.0, no NDK and no native code in the app) and
          # what scripts/android_build.sh looks for under ANDROID_HOME.
          androidSdk = (androidPkgs.androidenv.composeAndroidPackages {
            platformVersions = [ "36" ];
            buildToolsVersions = [ "35.0.0" ];
            includeEmulator = false;
            includeSystemImages = false;
            includeNDK = false;
          }).androidsdk;
          androidHome = "${androidSdk}/libexec/android-sdk";
        in {
          # Build inside this shell with the distribution command
          # (Docs/PACKAGING_AND_PROVISIONING.md; the ort-sys downloaded archive
          # does not run on NixOS, the system ONNX Runtime does):
          #   cargo build --locked --release --workspace \
          #       --no-default-features --features system-onnxruntime
          default = pkgs.mkShell {
            inputsFrom = [ pkgs.soos ];
            packages = with pkgs; [ cargo rustc clippy rustfmt ];
            env.ORT_SKIP_DOWNLOAD = "1";
          };

          # Android app of soos-remote (Docs/REMOTE_COMPANION.md §2j). The
          # toolchain scripts/android_build.sh requires, which NixOS has nowhere
          # else; the script still downloads and SHA-256-checks Gradle itself:
          #   nix develop .#android -c scripts/android_build.sh
          android = androidPkgs.mkShell {
            packages = [
              androidSdk
              androidPkgs.jdk17
              # adb, for `adb install` of the signed APK.
              androidPkgs.android-tools
              # The downloader and unpacker of the pinned Gradle distribution.
              androidPkgs.curl
              androidPkgs.unzip
            ];

            env = {
              ANDROID_HOME = androidHome;
              ANDROID_SDK_ROOT = androidHome;
              JAVA_HOME = "${androidPkgs.jdk17}";
              # The Android Gradle plugin pulls a prebuilt aapt2 from Maven; that
              # binary is not patched for NixOS and cannot run. Point the build at
              # the SDK's own aapt2 instead (the one the permission check uses).
              GRADLE_OPTS =
                "-Dorg.gradle.project.android.aapt2FromMavenOverride="
                + "${androidHome}/build-tools/35.0.0/aapt2";
            };
          };
        });
    };
}
