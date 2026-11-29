#[path = "../build/zig.rs"]
mod zig;

#[test]
fn newer_patch_release_satisfies_minimum() {
    assert!(zig::version_at_least("0.17.1", "0.17.0"));
    assert!(zig::version_at_least("0.17.0", "0.17.0"));
    assert!(zig::version_at_least("0.18.0", "0.17.9"));
}

#[test]
fn older_release_does_not() {
    assert!(!zig::version_at_least("0.16.9", "0.17.0"));
}

#[test]
fn dev_build_of_the_minimum_is_older_than_the_release() {
    assert!(!zig::version_at_least("0.17.0-dev.5+abc", "0.17.0"));
    assert!(zig::version_at_least("0.17.1-dev.5+abc", "0.17.0"));
}

#[test]
fn unparsable_version_is_rejected() {
    assert!(!zig::version_at_least("nonsense", "0.17.0"));
}

#[test]
fn reads_minimum_from_build_zig_zon() {
    let zon = ".{\n    .version = \"1.4.1-dev\",\n    .minimum_zig_version = \"0.17.0\",\n    .dependencies = .{},\n}";
    assert_eq!(zig::minimum_from_zon(zon), Some("0.17.0"));
    assert_eq!(zig::minimum_from_zon(".{}"), None);
}

#[test]
fn maps_supported_targets_only() {
    assert_eq!(
        zig::zig_target("aarch64-apple-darwin"),
        Some("aarch64-macos")
    );
    assert_eq!(zig::zig_target("x86_64-apple-darwin"), Some("x86_64-macos"));
    assert_eq!(
        zig::zig_target("aarch64-unknown-linux-gnu"),
        Some("aarch64-linux-gnu")
    );
    assert_eq!(
        zig::zig_target("x86_64-unknown-linux-gnu"),
        Some("x86_64-linux-gnu")
    );
    assert_eq!(zig::zig_target("x86_64-pc-windows-msvc"), None);
}
