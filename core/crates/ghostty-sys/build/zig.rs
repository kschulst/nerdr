pub fn zig_target(rust_target: &str) -> Option<&'static str> {
    match rust_target {
        "aarch64-apple-darwin" => Some("aarch64-macos"),
        "x86_64-apple-darwin" => Some("x86_64-macos"),
        "aarch64-unknown-linux-gnu" => Some("aarch64-linux-gnu"),
        "x86_64-unknown-linux-gnu" => Some("x86_64-linux-gnu"),
        _ => None,
    }
}

fn numeric_version(v: &str) -> Option<Vec<u64>> {
    let core = v.trim().split(['-', '+']).next()?;
    core.split('.').map(|p| p.parse().ok()).collect()
}

/// A dev build of the minimum version (`0.17.0-dev.5`) counts as older than the release,
/// as Zig itself orders versions.
pub fn version_at_least(found: &str, minimum: &str) -> bool {
    let (Some(f), Some(m)) = (numeric_version(found), numeric_version(minimum)) else {
        return false;
    };
    if f != m {
        return f > m;
    }
    !found.trim().contains('-')
}

pub fn minimum_from_zon(zon: &str) -> Option<&str> {
    let rest = zon.split(".minimum_zig_version").nth(1)?;
    let start = rest.find('"')? + 1;
    let len = rest[start..].find('"')?;
    Some(&rest[start..start + len])
}
