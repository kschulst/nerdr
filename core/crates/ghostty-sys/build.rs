//! Links libghostty-vt from a per-machine cache, building it with Zig once per
//! Ghostty commit, Zig target and Zig version. `scripts/fetch-ghostty.sh` puts the
//! source in the same cache; keep the paths in sync with it.

#[path = "build/zig.rs"]
mod zig;

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;

fn cache_root() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .expect("neither XDG_CACHE_HOME nor HOME is set");
    base.join("nerdr-core/ghostty")
}

fn zig_version(zig: &str) -> String {
    let out = Command::new(zig)
        .arg("version")
        .output()
        .unwrap_or_else(|e| panic!("cannot run `{zig} version`: {e}. Install Zig with 'brew install zig' or from https://ziglang.org/download/"));
    assert!(
        out.status.success(),
        "`{zig} version` failed ({}): {}",
        out.status,
        String::from_utf8_lossy(&out.stderr).trim()
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let commit_file = manifest.join("ghostty.commit");
    let commit = fs::read_to_string(&commit_file).unwrap().trim().to_owned();
    let short = &commit[..7];

    println!("cargo:rerun-if-changed={}", commit_file.display());
    println!("cargo:rerun-if-changed=src/bindings.rs");
    println!("cargo:rerun-if-env-changed=ZIG");
    println!("cargo:rerun-if-env-changed=XDG_CACHE_HOME");

    let bindings = fs::read_to_string(manifest.join("src/bindings.rs")).unwrap();
    let bindings_commit = bindings
        .lines()
        .next()
        .unwrap_or("")
        .trim_start_matches("// ghostty ");
    assert_eq!(
        bindings_commit, commit,
        "bindings are for ghostty {bindings_commit}, not {commit}: run scripts/gen-ghostty-bindings.sh"
    );

    let rust_target = std::env::var("TARGET").unwrap();
    let zig_target = zig::zig_target(&rust_target)
        .unwrap_or_else(|| panic!("ghostty-sys: no Zig target for {rust_target}"));

    let cache = cache_root();
    let src = cache.join("src").join(&commit);
    let zig = std::env::var("ZIG").unwrap_or_else(|_| "zig".into());
    let version = zig_version(&zig);
    let key = format!("{commit}-{zig_target}-zig{version}");
    let lib_dir = cache.join("lib").join(&key);
    let lib = lib_dir.join("libghostty-vt.a");

    if !lib.exists() {
        build(
            &zig, &version, short, zig_target, &cache, &src, &key, &lib_dir, &lib,
        );
    }

    println!("cargo:rerun-if-changed={}", lib.display());
    println!("cargo:rustc-link-search=native={}", lib_dir.display());
    println!("cargo:rustc-link-lib=static=ghostty-vt");
}

#[allow(clippy::too_many_arguments)]
fn build(
    zig: &str,
    version: &str,
    short: &str,
    zig_target: &str,
    cache: &Path,
    src: &Path,
    key: &str,
    lib_dir: &Path,
    lib: &Path,
) {
    let deps = cache.join("deps").join(src.file_name().unwrap()).join("p");
    assert!(
        deps.is_dir(),
        "{} missing: run scripts/fetch-ghostty.sh first",
        deps.display()
    );
    let zon = fs::read_to_string(src.join("build.zig.zon")).unwrap_or_else(|_| {
        panic!(
            "{} missing: run scripts/fetch-ghostty.sh first",
            src.display()
        )
    });
    let minimum = zig::minimum_from_zon(&zon).expect("build.zig.zon has no minimum_zig_version");
    assert!(
        zig::version_at_least(version, minimum),
        "Ghostty {short} needs Zig >= {minimum}, found {version}. Install it with 'brew install zig' or from https://ziglang.org/download/"
    );

    fs::create_dir_all(cache.join("lib")).unwrap();
    let lock = File::create(cache.join("lib").join(format!("{key}.lock"))).unwrap();
    lock.lock().unwrap();
    if lib.exists() {
        return;
    }

    println!("cargo:warning=building libghostty-vt {short} for {zig_target}, once per machine");
    let prefix = cache.join("lib").join(format!("{key}.tmp"));
    let _ = fs::remove_dir_all(&prefix);
    // A fresh global cache per build: Zig 0.17 can crash when the shared one holds an
    // archive of a package that `--system` lacks.
    let global = cache.join("lib").join(format!("{key}.zig-global"));
    let _ = fs::remove_dir_all(&global);
    let status = Command::new(zig)
        .env("ZIG_GLOBAL_CACHE_DIR", &global)
        .current_dir(src)
        .args([
            "build",
            "-Demit-lib-vt",
            "-Demit-xcframework=false",
            "-Doptimize=ReleaseFast",
        ])
        .arg(format!("-Dtarget={zig_target}"))
        .arg("--system")
        .arg(&deps)
        .arg("--prefix")
        .arg(&prefix)
        .arg("--cache-dir")
        .arg(cache.join("zig-cache"))
        .status()
        .unwrap_or_else(|e| panic!("cannot run {zig}: {e}"));
    assert!(
        status.success(),
        "zig build of libghostty-vt failed: {status}"
    );

    fs::create_dir_all(lib_dir).unwrap();
    let built = prefix.join("lib/libghostty-vt.a");
    let staged = lib_dir.join("libghostty-vt.a.part");
    fs::copy(&built, &staged).unwrap_or_else(|e| panic!("{}: {e}", built.display()));
    fs::rename(&staged, lib).unwrap();
    let _ = fs::remove_dir_all(&prefix);
    let _ = fs::remove_dir_all(&global);
}
