//! STW10: NixOS detection and the effective uid read from `/proc/self/status`.

use soos_setup_tui::platform::{
    effective_uid_from_status, platform_from_os_release, Platform, NIXOS_HINT,
};

#[test]
fn test_stw10_nixos_is_detected_from_os_release() {
    for text in [
        "NAME=NixOS\nID=nixos\nVERSION_ID=\"25.11\"\n",
        "ID=\"nixos\"\n",
        "ID='nixos'\n",
        "ID=custom\nID_LIKE=\"nixos\"\n",
        "ID=custom\nID_LIKE=\"foo nixos\"\n",
    ] {
        assert_eq!(platform_from_os_release(text), Platform::NixOs, "{text:?}");
    }
    for text in [
        "",
        "ID=arch\n",
        "ID=ubuntu\nID_LIKE=debian\n",
        "ID=fedora\n",
        "NAME=nixos\nID=debian\n",
        "# ID=nixos\nID=arch\n",
        "ID=nixosfork\n",
    ] {
        assert_eq!(platform_from_os_release(text), Platform::Other, "{text:?}");
    }
    assert!(NIXOS_HINT.contains("nix/module.nix") && NIXOS_HINT.contains("Docs/NIXOS.md"));
    assert!(NIXOS_HINT.is_ascii());
}

#[test]
fn test_stw10_effective_uid_is_the_second_uid_field() {
    assert_eq!(
        effective_uid_from_status("Name:\tx\nUid:\t1000\t0\t0\t0\nGid:\t1\t1\t1\t1\n"),
        Some(0)
    );
    assert_eq!(
        effective_uid_from_status("Uid:\t0\t1000\t1000\t1000\n"),
        Some(1000)
    );
    for bad in [
        "",
        "Uid:\t1000\n",
        "Uid:\tx\ty\n",
        "Gid:\t0\t0\n",
        "Uid:\t1\t-1\n",
    ] {
        assert_eq!(effective_uid_from_status(bad), None, "{bad:?}");
    }
}
