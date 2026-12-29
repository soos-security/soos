Name: soos
Version: 0.1.0
Release: 1%{?dist}
Summary: Local facial biometric PAM module and daemon for Linux

License:        AGPL-3.0-or-later
URL:            https://github.com/soos-security/soos
Source0:        %{name}-%{version}.tar.gz

BuildRequires:  cargo
BuildRequires:  rust
BuildRequires:  pam-devel
BuildRequires:  clang-devel
BuildRequires:  gcc
BuildRequires:  gcc-c++
BuildRequires:  make
BuildRequires:  openssl-devel
BuildRequires:  pkgconf-pkg-config
BuildRequires:  systemd-rpm-macros

Requires:       pam
Requires:       shadow-utils
Requires:       systemd
# soos-gui loads its windowing and GL libraries with dlopen(): recommended, not required
# (same list as scripts/check_build_deps.sh --distro fedora --print-packages gui).
Recommends:     libxkbcommon libwayland-client libwayland-egl mesa-libEGL mesa-libGL libX11 libXcursor libXi libXrandr
# %posttrans compares the pre-upgrade master key copy with cmp (GitHub #281).
Requires(posttrans): diffutils

%description
soos is a zero-trust local facial biometric PAM subsystem for Linux.
It provides deadline-bounded verification, warm camera streaming via V4L2,
presentation attack detection (PAD), and encrypted vector storage at rest.

%prep
%setup -q

%build
# soos-enroll is packaged in %{_bindir}: build soos-gui for that path (GitHub #318).
export SOOS_BINDIR=%{_bindir}
cargo build --locked --release --workspace

%install
rm -rf %{buildroot}

# Install binaries
install -d -m 0755 %{buildroot}/usr/libexec/soos
install -m 0755 target/release/soos-daemon %{buildroot}/usr/libexec/soos/soos-daemon
install -m 0755 scripts/provision_master_key.sh %{buildroot}/usr/libexec/soos/provision-master-key
# Push sender system service (ADR 2026-10-23): never enabled by the package; one instance per
# desktop user (systemctl enable --now soos-push-sender@<uid>.socket).
install -m 0755 target/release/soos-push-sender %{buildroot}/usr/libexec/soos/soos-push-sender

install -d -m 0755 %{buildroot}%{_bindir}
install -m 0755 target/release/soos-admin %{buildroot}%{_bindir}/soos-admin
install -m 0755 target/release/soos-enroll %{buildroot}%{_bindir}/soos-enroll
# The terminal entry point (GitHub #832 PR 2): forwards to the two programs above, which must
# stay in the same directory.
install -m 0755 target/release/soos-cli %{buildroot}%{_bindir}/soos-cli
# The desktop app is soos; soos-gui stays a deprecated alias, a relative symbolic link
# (ADR 2026-12-18 "Two User-Facing Entry Points: `soos` and `soos-cli`").
install -m 0755 target/release/soos %{buildroot}%{_bindir}/soos
ln -s soos %{buildroot}%{_bindir}/soos-gui
# Lock-screen adapters (GitHub #432, PR 6 of #352): the workspace build above is the shipped
# widget variant (ADR 2026-10-18).
install -m 0755 target/release/soos-lockstatus %{buildroot}%{_bindir}/soos-lockstatus
install -m 0755 target/release/soos-lock-widget %{buildroot}%{_bindir}/soos-lock-widget
install -d -m 0755 %{buildroot}%{_datadir}/gnome-shell/extensions/soos-lockscreen@soos
for f in metadata.json extension.js stylesheet.css; do
    install -m 0644 packaging/gnome-shell/soos-lockscreen@soos/${f} \
        %{buildroot}%{_datadir}/gnome-shell/extensions/soos-lockscreen@soos/${f}
done
install -d -m 0755 %{buildroot}%{_datadir}/soos/lockscreen
install -m 0644 packaging/lockscreen/hyprlock-soos.conf %{buildroot}%{_datadir}/soos/lockscreen/hyprlock-soos.conf
install -m 0644 packaging/lockscreen/soos-banner.png %{buildroot}%{_datadir}/soos/lockscreen/soos-banner.png
# KDE Plasma 6 lock screen wallpaper (GitHub #352 item 5, Docs/LOCKSCREEN_WIDGET.md section 15).
install -d -m 0755 %{buildroot}%{_datadir}/plasma/wallpapers/org.soos.lockscreen/contents/ui
for f in metadata.json contents/ui/main.qml contents/ui/SoosCard.qml contents/ui/SoosFeed.qml contents/ui/once.js; do
    install -m 0644 packaging/kde/org.soos.lockscreen/${f} \
        %{buildroot}%{_datadir}/plasma/wallpapers/org.soos.lockscreen/${f}
done
# The opt-in quickshell lock-screen eyes (GitHub #840, Docs/LOCKSCREEN_WIDGET.md section 14).
install -d -m 0755 %{buildroot}%{_datadir}/soos/quickshell/SoosLockEyes/core
for f in LockEyesFeed.qml LockEyesEyes.qml; do
    install -m 0644 packaging/quickshell/SoosLockEyes/${f} \
        %{buildroot}%{_datadir}/soos/quickshell/SoosLockEyes/${f}
done
for f in packaging/quickshell/SoosLockEyes/core/*.mjs; do
    install -m 0644 ${f} %{buildroot}%{_datadir}/soos/quickshell/SoosLockEyes/core/$(basename ${f})
done
# The lock-screen designs of KDE Plasma and quickshell (GitHub #1008, same page, section 17).
install -d -m 0755 %{buildroot}%{_datadir}/soos/quickshell/SoosLockDesigns
for f in SoosDesigns.qml Curtain.qml Banner.qml Eyes.qml DesignsFeed.qml designs.js; do
    install -m 0644 packaging/quickshell/SoosLockDesigns/${f} \
        %{buildroot}%{_datadir}/soos/quickshell/SoosLockDesigns/${f}
done
# Dedicated polkit actions for the pkexec dialogs of the soos binaries (GitHub #758).
install -d -m 0755 %{buildroot}%{_datadir}/polkit-1/actions
install -m 0644 packaging/polkit/org.soos.policy %{buildroot}%{_datadir}/polkit-1/actions/org.soos.policy
# Desktop entry, AppStream metainfo and icon of soos-gui, named after its app id (GitHub #361).
install -Dpm 0644 packaging/desktop/io.github.soos_security.soos.desktop %{buildroot}%{_datadir}/applications/io.github.soos_security.soos.desktop
install -Dpm 0644 packaging/desktop/io.github.soos_security.soos.metainfo.xml %{buildroot}%{_datadir}/metainfo/io.github.soos_security.soos.metainfo.xml
install -Dpm 0644 packaging/desktop/io.github.soos_security.soos.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/io.github.soos_security.soos.svg

# Install PAM module
install -d -m 0755 %{buildroot}%{_libdir}/security
install -m 0644 target/release/libpam_soos.so %{buildroot}%{_libdir}/security/pam_soos.so

# Install systemd service unit
install -d -m 0755 %{buildroot}%{_unitdir}
install -m 0644 packaging/soos-daemon.service %{buildroot}%{_unitdir}/soos-daemon.service
install -m 0644 packaging/soos-push-sender@.socket %{buildroot}%{_unitdir}/soos-push-sender@.socket
install -m 0644 packaging/soos-push-sender@.service %{buildroot}%{_unitdir}/soos-push-sender@.service
# Intruder alarm lights (GitHub #743 part 3): a user unit that the package never turns on (QL2;
# no user preset, no user scriptlet); each user opts in with systemctl --user.
install -m 0755 target/release/soos-lights %{buildroot}%{_bindir}/soos-lights
install -d -m 0755 %{buildroot}%{_userunitdir}
install -m 0644 packaging/soos-lights.service %{buildroot}%{_userunitdir}/soos-lights.service
# Experimental ultrasonic sonar helper (GitHub #819 PR 2): a user unit that the package never turns
# on (off by default; no user preset, no user scriptlet); the owner opts in.
install -m 0755 target/release/soos-sonar-helper %{buildroot}%{_bindir}/soos-sonar-helper
install -m 0644 packaging/soos-sonar-helper.service %{buildroot}%{_userunitdir}/soos-sonar-helper.service

# Install Fedora custom authselect profile
install -d -m 0755 %{buildroot}%{_sysconfdir}/authselect/custom/soos
cp -r packaging/pam/fedora/soos/* %{buildroot}%{_sysconfdir}/authselect/custom/soos/
# Configuration directory (disable flags, recorded authselect profile)
install -d -m 0755 %{buildroot}%{_sysconfdir}/soos

# Provision state and runtime directories
install -d -m 0755 %{buildroot}%{_sharedstatedir}/soos
install -d -m 0700 %{buildroot}%{_sharedstatedir}/soos/biometrics
install -d -m 0700 %{buildroot}%{_sharedstatedir}/soos/evidence
install -d -m 0755 %{buildroot}%{_sharedstatedir}/soos/models
install -d -m 0750 %{buildroot}%{_rundir}/soos

%pre
# Create system group 'soos' if absent
if ! getent group soos >/dev/null 2>&1; then
    groupadd -r soos || :
fi

# Upgrade from a build that still owned master.key as %ghost (walkthrough 106): RPM would
# erase that file after this package's %post. Keep a private copy; %posttrans restores it.
if [ "$1" -gt 1 ] && [ -f %{_sharedstatedir}/soos/master.key ] && [ ! -L %{_sharedstatedir}/soos/master.key ]; then
    (umask 077 && cp -p %{_sharedstatedir}/soos/master.key %{_sharedstatedir}/soos/.master.key.upgrade) || :
fi

%post
%systemd_post soos-daemon.service

# Provision directory hierarchy and permissions
chmod 0755 %{_sharedstatedir}/soos || :
chmod 0700 %{_sharedstatedir}/soos/biometrics || :
chmod 0700 %{_sharedstatedir}/soos/evidence || :
chmod 0755 %{_sharedstatedir}/soos/models || :

# Generate the cryptographic master key on this host if absent (32 bytes,
# mode 0600 root:root). Never packaged nor owned by the package (GitHub #144,
# walkthrough 106: an owned %ghost would be deleted on erase): the shipped helper
# creates it with mode 0600 from inception and never overwrites an existing key.
/usr/libexec/soos/provision-master-key --state-dir "%{_sharedstatedir}/soos"

# Ensure runtime socket directory exists with proper permissions
mkdir -p %{_rundir}/soos
chmod 0750 %{_rundir}/soos || :
chown root:soos %{_rundir}/soos 2>/dev/null || :

# Record the selected authselect profile (id + features) so that %preun can
# restore it once custom/soos has been activated. The profile is never
# activated automatically. custom/soos serves local accounts only (derived from
# the "local" profile): on a local or minimal host run
# 'authselect select custom/soos with-faillock <the other features of
# authselect current --raw>' (a feature left out is turned off); never on an
# sssd, winbind or nis host (GitHub #575, Docs/DISTRIBUTION_DEPLOYMENT.md 4.3).
# The record is written through a temporary file, synced and renamed; any failure is
# reported with the selection to restore by hand (GitHub #534), never masked.
if command -v authselect >/dev/null 2>&1; then
    if current="$(authselect current --raw 2>/dev/null)"; then
        case "${current}" in
            ""|custom/soos*) : ;;
            *)
                record_tmp=""
                if mkdir -p %{_sysconfdir}/soos \
                        && record_tmp="$(mktemp %{_sysconfdir}/soos/.authselect.previous.XXXXXX)" \
                        && echo "${current}" > "${record_tmp}" \
                        && chmod 0644 "${record_tmp}" \
                        && sync "${record_tmp}" \
                        && mv -f "${record_tmp}" %{_sysconfdir}/soos/authselect.previous; then
                    sync %{_sysconfdir}/soos 2>/dev/null || :
                else
                    [ -z "${record_tmp}" ] || rm -f "${record_tmp}"
                    echo "soos: WARNING: could not record the authselect selection '${current}' in %{_sysconfdir}/soos/authselect.previous." >&2
                    echo "soos: WARNING: after removing soos, restore it by hand: authselect select ${current} --force" >&2
                fi
                ;;
        esac
        # Match the whole recorded profile, never a prefix-strip parameter expansion:
        # RPM halves a doubled percent sign in scriptlets, so the expansion would strip
        # only the last feature word and the warning would stay silent (GitHub #575).
        case "${current}" in
            sssd|winbind|nis|"sssd "*|"winbind "*|"nis "*)
                echo "soos: WARNING: custom/soos serves local accounts only; selecting it on this host (authselect profile: ${current}) would remove the directory identity source. See Docs/DISTRIBUTION_DEPLOYMENT.md section 4.3." >&2
                ;;
            *) : ;;
        esac
    else
        echo "soos: WARNING: 'authselect current' failed; nothing was recorded for the rollback." >&2
        echo "soos: WARNING: note the selection to restore after removing soos (authselect current --raw)." >&2
    fi
fi

%preun
%systemd_preun soos-daemon.service

# On package removal only (never on upgrade):
if [ "$1" -eq 0 ]; then
    # Push sender system service (ADR 2026-10-23): disable and stop every enabled
    # per-user instance before its template units go; only soos-push-sender@<digits>.socket
    # names reach systemctl.
    if [ -d /run/systemd/system ] && command -v systemctl >/dev/null 2>&1; then
        for link in /etc/systemd/system/sockets.target.wants/soos-push-sender@*.socket; do
            [ -e "$link" ] || [ -L "$link" ] || continue
            unit="${link##*/}"
            instance="${unit#soos-push-sender@}"
            instance="${instance%%.socket}"
            case "$unit" in
                soos-push-sender@[0-9]*.socket) ;;
                *) continue ;;
            esac
            case "$instance" in
                ""|*[!0-9]*) continue ;;
            esac
            systemctl disable --now "$unit" || true
            systemctl stop "soos-push-sender@${instance}.service" || true
        done
    fi
    # A prefix drop-in written by scripts/install.sh (recognised by its marker line) would
    # override the packaged unit later: remove it with the package.
    drop_in=/etc/systemd/system/soos-push-sender@.service.d/prefix.conf
    if [ -f "$drop_in" ] && [ ! -L "$drop_in" ] \
            && grep -q '^# Written by scripts/install.sh for --prefix ' "$drop_in"; then
        rm -f "$drop_in"
        rmdir /etc/systemd/system/soos-push-sender@.service.d 2>/dev/null || true
    fi
fi

# On package removal, leave authselect on a valid profile before the custom
# profile files disappear: restore the recorded profile, else a stock one. rpm deletes
# the custom/soos files right after this scriptlet, so keeping custom/soos selected is not
# an option (GitHub #145); a stock profile chosen instead never comes silently: the
# recorded selection is tried with its errors visible, and the fallback is announced as
# a profile without its features (GitHub #534).
if [ "$1" -eq 0 ] && command -v authselect >/dev/null 2>&1; then
    current="$(authselect current --raw 2>/dev/null || :)"
    case "${current}" in
        custom/soos*)
            previous=""
            if [ -f %{_sysconfdir}/soos/authselect.previous ]; then
                previous="$(head -n 1 %{_sysconfdir}/soos/authselect.previous | tr -cd 'A-Za-z0-9/_. -')"
            fi
            case "${previous}" in
                custom/soos*) previous="" ;;
            esac
            restored=""
            # Word splitting intended: profile id followed by feature names.
            if [ -n "${previous}" ] && authselect select ${previous} --force >/dev/null; then
                restored="${previous}"
            fi
            if [ -z "${restored}" ]; then
                echo "soos: WARNING: could not restore the recorded authselect selection '${previous:-none recorded}'." >&2
                echo "soos: WARNING: falling back to a stock profile without its features (for example with-faillock," >&2
                echo "soos: WARNING: with-pamaccess or directory accounts are NOT restored)." >&2
                for fallback in local minimal sssd; do
                    if authselect select "${fallback}" --force >/dev/null 2>&1; then
                        restored="${fallback}"
                        break
                    fi
                done
                if [ -n "${restored}" ]; then
                    echo "soos: WARNING: selected '${restored}'. Re-add your features now: authselect select <profile> <features> --force" >&2
                else
                    echo "soos: unable to restore an authselect profile, run 'authselect select <profile> --force' manually" >&2
                fi
            fi
            ;;
    esac
    rm -f %{_sysconfdir}/soos/authselect.previous || true
fi

%postun
%systemd_postun_with_restart soos-daemon.service

# Upgrade: a running push sender instance keeps the replaced binary and its old sandbox
# until it is restarted (GitHub #606). Only soos-push-sender@<digits> names reach systemctl;
# a stopped instance stays stopped (socket activation starts the new binary on demand).
if [ "$1" -ge 1 ] && [ -d /run/systemd/system ] && command -v systemctl >/dev/null 2>&1; then
    systemctl daemon-reload || true
    for link in /etc/systemd/system/sockets.target.wants/soos-push-sender@*.socket; do
        [ -e "$link" ] || [ -L "$link" ] || continue
        unit="${link##*/}"
        instance="${unit#soos-push-sender@}"
        instance="${instance%%.socket}"
        case "$instance" in
            ""|*[!0-9]*) continue ;;
        esac
        systemctl try-restart "soos-push-sender@${instance}.service" || true
    done
fi

# Erase: rpm has no purge. The biometric templates, the intruder evidence and both keys
# that decrypt them stay in /var/lib/soos (a reinstall reuses them); say so (GitHub #556).
if [ "$1" -eq 0 ]; then
    echo "soos: biometric templates, intruder evidence and their keys (master.key, evidence.key) were kept in /var/lib/soos;" >&2
    echo "soos: a reinstall reuses them. To delete them for good (keys first):" >&2
    echo "soos:   shred -u /var/lib/soos/master.key /var/lib/soos/evidence.key; rm -rf /var/lib/soos" >&2
    echo "soos:   (an interrupted soos-enroll rekey also leaves /var/lib/soos/*.key.next: shred them too)" >&2
    echo "soos:   (keys sealed with soos-enroll keys seal --tpm2 are /var/lib/soos/*.key.cred and *.key.cred.next: shred them too)" >&2
    echo "soos: deleted files may stay recoverable on the disk; only full-disk encryption protects a disposed disk." >&2
fi

%posttrans
# Restore the key if the upgrade transaction erased a %ghost-owned copy (walkthrough 106).
# The copy is only discarded when it equals the current key; if the daemon recreated a
# different key in between, the original is kept for the administrator (never lost).
UPGRADE_COPY=%{_sharedstatedir}/soos/.master.key.upgrade
KEY=%{_sharedstatedir}/soos/master.key
if [ -f "$UPGRADE_COPY" ] && [ ! -L "$UPGRADE_COPY" ]; then
    if [ "$(wc -c < "$UPGRADE_COPY")" -ne 32 ]; then
        echo "soos: WARNING: $UPGRADE_COPY is not a 32-byte key; left in place for inspection." >&2
    elif [ ! -e "$KEY" ] && { [ -e "$KEY.cred" ] || [ -L "$KEY.cred" ] || [ -e "$KEY.cred.next" ] || [ -L "$KEY.cred.next" ]; }; then
        # A plain key beside the sealed one would stop the daemon (GitHub #933).
        echo "soos: WARNING: the store key is sealed ($KEY.cred); the older plain copy was left in $UPGRADE_COPY." >&2
    elif [ ! -e "$KEY" ]; then
        mv -f "$UPGRADE_COPY" "$KEY" || :
        chmod 0600 "$KEY" || :
        chown root:root "$KEY" || :
    else
        # cmp exits 0 (equal), 1 (different) or >1 (could not compare, e.g. 2 on a read
        # error, 127 when missing): only a proven-equal copy is discarded (GitHub #281).
        cmp_status=0
        cmp -s "$UPGRADE_COPY" "$KEY" || cmp_status=$?
        if [ "$cmp_status" -eq 0 ]; then
            rm -f "$UPGRADE_COPY" || :
        elif [ "$cmp_status" -eq 1 ]; then
            echo "soos: WARNING: $KEY differs from the pre-upgrade key kept in $UPGRADE_COPY;" >&2
            echo "soos: WARNING: templates enrolled before the upgrade need the kept key." >&2
        else
            echo "soos: WARNING: could not compare $KEY with the pre-upgrade key kept in $UPGRADE_COPY (cmp exit status $cmp_status);" >&2
            echo "soos: WARNING: both files were left in place; compare them before deleting $UPGRADE_COPY." >&2
        fi
    fi
fi

%files
/usr/libexec/soos/soos-daemon
/usr/libexec/soos/provision-master-key
/usr/libexec/soos/soos-push-sender
%{_bindir}/soos-admin
%{_bindir}/soos-enroll
%{_bindir}/soos-cli
%{_bindir}/soos
%{_bindir}/soos-gui
%{_bindir}/soos-lockstatus
%{_bindir}/soos-lock-widget
%{_bindir}/soos-lights
%{_userunitdir}/soos-lights.service
%{_bindir}/soos-sonar-helper
%{_userunitdir}/soos-sonar-helper.service
%{_datadir}/gnome-shell/extensions/soos-lockscreen@soos
%dir %{_datadir}/soos
%dir %{_datadir}/soos/lockscreen
%{_datadir}/soos/lockscreen/hyprlock-soos.conf
%{_datadir}/soos/lockscreen/soos-banner.png
%{_datadir}/plasma/wallpapers/org.soos.lockscreen
%dir %{_datadir}/soos/quickshell
%{_datadir}/soos/quickshell/SoosLockDesigns
%{_datadir}/soos/quickshell/SoosLockEyes
%{_datadir}/polkit-1/actions/org.soos.policy
%{_datadir}/applications/io.github.soos_security.soos.desktop
%{_datadir}/metainfo/io.github.soos_security.soos.metainfo.xml
%{_datadir}/icons/hicolor/scalable/apps/io.github.soos_security.soos.svg
%{_libdir}/security/pam_soos.so
%{_unitdir}/soos-daemon.service
%{_unitdir}/soos-push-sender@.socket
%{_unitdir}/soos-push-sender@.service
%{_sysconfdir}/authselect/custom/soos
%dir %attr(0755, root, root) %{_sysconfdir}/soos
%ghost %{_sysconfdir}/soos/authselect.previous
%dir %attr(0755, root, root) %{_sharedstatedir}/soos
%dir %attr(0700, root, root) %{_sharedstatedir}/soos/biometrics
%dir %attr(0700, root, root) %{_sharedstatedir}/soos/evidence
%dir %attr(0755, root, root) %{_sharedstatedir}/soos/models
# master.key is host state generated by %post and deliberately NOT listed here (not even
# as %ghost): RPM deletes %ghost files on erase, which destroyed the key on `rpm -e`
# (walkthrough 106) and made enrolled templates undecryptable after a reinstall.
%ghost %dir %attr(0750, root, soos) %{_rundir}/soos

%changelog
* Sat Sep 19 2026 soos developers <dev@soos.local> - 0.1.0-1
- Initial packaging release of soos for Fedora and RHEL.
