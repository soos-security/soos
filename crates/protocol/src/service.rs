//! Pure PAM service-name canonicalisation and privilege classification.
//!
//! Zero I/O, no allocation on the hot path. Shared by `pam_soos.so` (disable flags) and
//! `soos-daemon` (elevation policy) so that one alias table governs both (security review
//! 2026-11-10, PAM-03 / GitHub #560, and DIPC-04 / GitHub #512).

/// Alias -> canonical PAM service name (security review 2026-11-10, PAM-03 / GitHub #560).
///
/// An explicit table, never a suffix-stripping rule: `sudo-i` is `sudo`, but a service that
/// merely ends in `-i` is not. Exact, case-sensitive ASCII match, like `/etc/pam.d` names.
pub const SERVICE_ALIASES: [(&str, &str); 3] =
    [("sudo-i", "sudo"), ("su-l", "su"), ("runuser-l", "runuser")];

/// Canonical names of the privilege-granting ("elevation") PAM services.
pub const ELEVATION_SERVICES: [&str; 4] = ["sudo", "su", "runuser", "polkit-1"];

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

        #[test]
        fn prop_alias_and_canonical_classify_identically(idx in 0..SERVICE_ALIASES.len()) {
            let (alias, canonical) = SERVICE_ALIASES[idx];
            proptest::prop_assert_eq!(is_elevation_service(alias), is_elevation_service(canonical));
        }
    }
}
