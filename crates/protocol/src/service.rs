//! Pure PAM service-name canonicalisation and privilege classification.
//!
//! Zero I/O, no allocation on the hot path. Shared by `pam_soos.so` (disable flags) and
//! `soos-daemon` (elevation policy) so that one alias table governs both (security review
//! 2026-11-10, PAM-03 / GitHub #560, and DIPC-04 / GitHub #512). The default elevation policy
//! is an allow list, [`FACE_SERVICES`] (GitHub #927): an unknown name means password.

/// Alias -> canonical PAM service name (security review 2026-11-10, PAM-03 / GitHub #560).
///
/// An explicit table, never a suffix-stripping rule: `sudo-i` is `sudo`, but a service that
/// merely ends in `-i` is not. Exact, case-sensitive ASCII match, like `/etc/pam.d` names.
pub const SERVICE_ALIASES: [(&str, &str); 3] =
    [("sudo-i", "sudo"), ("su-l", "su"), ("runuser-l", "runuser")];

/// Canonical names of the known privilege-granting ("elevation") PAM services: never accepted in
/// `[auth] extra_face_services`, and a yes for one of them opens no session.
///
/// Not exhaustive, so never the basis of a refusal: the default policy refuses every service
/// outside [`FACE_SERVICES`] (GitHub #927).
pub const ELEVATION_SERVICES: [&str; 6] = ["sudo", "su", "runuser", "polkit-1", "doas", "please"];

/// The PAM services that may use the face under the default `[auth] elevation = "deny"` (GitHub
/// #927): console and display-manager logins, lock screens, and the `soos-admin test-pam`
/// diagnostic. Each name is the exact string the program gives to `pam_start`; sources in
/// `AI/architect_spec_face_service_allow_list.md` section 4.
///
/// Never add a service that runs a command or changes an account for the user.
pub const FACE_SERVICES: [&str; 23] = [
    "cinnamon-screensaver",
    "cosmic-greeter",
    "gdm-password",
    "greetd",
    "gtklock",
    "hyprlock",
    "i3lock",
    "kde",
    "lightdm",
    "login",
    "lxdm",
    "ly",
    "mate-screensaver",
    "physlock",
    "plasmalogin",
    "sddm",
    "soos-admin",
    "swaylock",
    "swaylock-plugin",
    "vlock",
    "waylock",
    "xfce4-screensaver",
    "xscreensaver",
];

/// Most names `[auth] extra_face_services` may hold.
pub const MAX_EXTRA_FACE_SERVICES: usize = 16;

/// The canonical name of `service`, or `service` itself when it is not a known alias.
///
/// Total over any `&str`; allocates nothing; never indexes. The empty string is not an
/// alias and is returned unchanged.
#[must_use]
pub fn canonical_service(service: &str) -> &str {
    for (alias, canonical) in SERVICE_ALIASES {
        if service == alias {
            return canonical;
        }
    }
    service
}

/// `true` when `service` (or its canonical name) grants privilege.
///
/// Canonicalises first, then compares against [`ELEVATION_SERVICES`]. The empty string is
/// never an elevation service.
#[must_use]
pub fn is_elevation_service(service: &str) -> bool {
    let canonical = canonical_service(service);
    ELEVATION_SERVICES.contains(&canonical)
}

/// `true` when `service` is one of [`FACE_SERVICES`]: an exact, case-sensitive match, without
/// alias, prefix or suffix rule.
#[must_use]
pub fn is_face_service(service: &str) -> bool {
    FACE_SERVICES.contains(&service)
}

/// `true` when an administrator may add `service` to `[auth] extra_face_services`: 1 to
/// [`crate::MAX_SERVICE_LEN`] bytes of `[A-Za-z0-9._-]`, no leading `.`, and never a known
/// privilege-granting service or one of its aliases.
#[must_use]
pub fn is_valid_extra_face_service(service: &str) -> bool {
    !service.is_empty()
        && service.len() <= crate::MAX_SERVICE_LEN
        && !service.starts_with('.')
        && service
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        && !is_elevation_service(service)
}

#[cfg(test)]
#[allow(
    clippy::indexing_slicing,
    reason = "Property test indexes SERVICE_ALIASES with a proptest-generated in-bounds index"
)]
mod tests {
    use super::*;

    #[test]
    fn canonical_service_resolves_known_aliases() {
        assert_eq!(canonical_service("sudo-i"), "sudo");
        assert_eq!(canonical_service("su-l"), "su");
        assert_eq!(canonical_service("runuser-l"), "runuser");
    }

    #[test]
    fn canonical_service_leaves_non_aliases_untouched() {
        assert_eq!(canonical_service("sudo"), "sudo");
        assert_eq!(canonical_service("gdm-password"), "gdm-password");
        assert_eq!(canonical_service(""), "");
        // A service that merely *ends* in "-i" is not rewritten: explicit table, not a
        // suffix rule.
        assert_eq!(canonical_service("foo-i"), "foo-i");
        assert_eq!(canonical_service("login-i"), "login-i");
    }

    #[test]
    fn canonical_service_is_case_sensitive() {
        assert_eq!(canonical_service("SUDO-I"), "SUDO-I");
        assert_eq!(canonical_service("Sudo-I"), "Sudo-I");
    }

    #[test]
    fn is_elevation_service_true_for_canonical_names() {
        assert!(is_elevation_service("sudo"));
        assert!(is_elevation_service("su"));
        assert!(is_elevation_service("runuser"));
        assert!(is_elevation_service("polkit-1"));
    }

    #[test]
    fn is_elevation_service_true_for_aliases() {
        assert!(is_elevation_service("sudo-i"));
        assert!(is_elevation_service("su-l"));
        assert!(is_elevation_service("runuser-l"));
    }

    #[test]
    fn is_elevation_service_false_for_everything_else() {
        assert!(!is_elevation_service(""));
        assert!(!is_elevation_service("gdm-password"));
        assert!(!is_elevation_service("login"));
        assert!(!is_elevation_service("sshd"));
        assert!(!is_elevation_service("pam_soos"));
        // Not a suffix rule.
        assert!(!is_elevation_service("foo-i"));
    }

    #[test]
    fn alias_table_targets_are_all_elevation_services() {
        for (_, canonical) in SERVICE_ALIASES {
            assert!(
                ELEVATION_SERVICES.contains(&canonical),
                "alias target {canonical} must itself be an elevation service"
            );
        }
    }

    /// GitHub #927: the tools the default must never let through are on no list by accident.
    #[test]
    fn face_services_and_elevation_services_are_disjoint() {
        for service in FACE_SERVICES {
            assert!(is_face_service(service), "{service}");
            assert!(!is_elevation_service(service), "{service}");
        }
        for service in ELEVATION_SERVICES {
            assert!(!is_face_service(service), "{service}");
        }
        for (alias, _) in SERVICE_ALIASES {
            assert!(!is_face_service(alias), "{alias}");
        }
    }

    #[test]
    fn face_services_are_valid_unique_and_sorted() {
        for service in FACE_SERVICES {
            assert!(is_valid_extra_face_service(service), "{service}");
        }
        assert!(FACE_SERVICES.is_sorted_by(|a, b| a < b));
    }

    #[test]
    fn is_face_service_true_for_supported_logins_and_lock_screens() {
        for service in [
            "login",
            "gdm-password",
            "sddm",
            "lightdm",
            "hyprlock",
            "swaylock",
            "swaylock-plugin",
            "kde",
            "soos-admin",
        ] {
            assert!(is_face_service(service), "{service}");
        }
    }

    /// GitHub #927: an unknown name is refused, whatever it looks like.
    #[test]
    fn is_face_service_false_for_everything_else() {
        for service in [
            "",
            "doas",
            "please",
            "chsh",
            "chfn",
            "sshd",
            "remote",
            "other",
            "pam_soos",
            "site-setuid-helper",
            // Exact, case-sensitive match: no trimming, no prefix or suffix rule.
            "Swaylock",
            "SWAYLOCK",
            " swaylock",
            "swaylock ",
            "swaylock\n",
            "swaylock\0",
            "swaylock-evil",
            "my-swaylock",
            "login-i",
            "gdm",
        ] {
            assert!(!is_face_service(service), "{service:?}");
        }
    }

    #[test]
    fn doas_and_please_are_elevation_services() {
        assert!(is_elevation_service("doas"));
        assert!(is_elevation_service("please"));
    }

    #[test]
    fn extra_face_service_accepts_a_plain_service_name_up_to_the_bound() {
        for service in ["mylock", "my.lock_2", "a", "-lock"] {
            assert!(is_valid_extra_face_service(service), "{service}");
        }
        assert!(is_valid_extra_face_service(
            &"a".repeat(crate::MAX_SERVICE_LEN)
        ));
        assert!(!is_valid_extra_face_service(
            &"a".repeat(crate::MAX_SERVICE_LEN + 1)
        ));
    }

    #[test]
    fn extra_face_service_refuses_privilege_tools_and_malformed_names() {
        for service in ELEVATION_SERVICES {
            assert!(!is_valid_extra_face_service(service), "{service}");
        }
        for (alias, _) in SERVICE_ALIASES {
            assert!(!is_valid_extra_face_service(alias), "{alias}");
        }
        for service in [
            "",
            ".",
            "..",
            ".hidden",
            "a/b",
            "../sudo",
            "a b",
            " a",
            "a\n",
            "a\0",
            "\u{e9}cran",
            "*",
        ] {
            assert!(!is_valid_extra_face_service(service), "{service:?}");
        }
    }

    // Property: no non-alias input is ever rewritten, and classification is invariant
    // under aliasing (an alias classifies identically to its canonical name).
    proptest::proptest! {
        #[test]
        fn prop_non_alias_strings_are_identity(s in "[a-zA-Z0-9._-]{0,64}") {
            let is_alias = SERVICE_ALIASES.iter().any(|(alias, _)| *alias == s);
            if !is_alias {
                proptest::prop_assert_eq!(canonical_service(&s), s.as_str());
            }
        }

        /// GitHub #927: only the listed names pass, for any string.
        #[test]
        fn prop_only_listed_names_are_face_services(s in ".{0,80}") {
            proptest::prop_assert_eq!(is_face_service(&s), FACE_SERVICES.contains(&s.as_str()));
        }

        /// GitHub #927: a name the extra list accepts is never a privilege tool.
        #[test]
        fn prop_accepted_extra_name_is_bounded_and_grants_no_privilege(s in "[ -~]{0,70}") {
            if is_valid_extra_face_service(&s) {
                proptest::prop_assert!(!s.is_empty() && s.len() <= crate::MAX_SERVICE_LEN);
                proptest::prop_assert!(!is_elevation_service(&s));
                proptest::prop_assert!(!s.contains(['/', ' ', '\n']));
            }
        }

        #[test]
        fn prop_alias_and_canonical_classify_identically(idx in 0..SERVICE_ALIASES.len()) {
            let (alias, canonical) = SERVICE_ALIASES[idx];
            proptest::prop_assert_eq!(is_elevation_service(alias), is_elevation_service(canonical));
        }
    }
}
