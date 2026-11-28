#!/bin/sh
# Fetches the pinned Ghostty commit and the Zig packages its libghostty-vt build needs
# into the per-machine cache that crates/ghostty-sys/build.rs reads from.
# Keep the cache paths in sync with it.
set -eu

zig="${ZIG:-zig}"
if ! "$zig" version >/dev/null 2>&1; then
    echo "fetch-ghostty: cannot run '$zig version'. Install Zig with 'brew install zig' or from https://ziglang.org/download/ (set ZIG to use another binary)" >&2
    exit 1
fi

root=$(dirname "$0")/..
commit=$(cat "$root/crates/ghostty-sys/ghostty.commit")
cache="${XDG_CACHE_HOME:-$HOME/.cache}/nerdr-core/ghostty"
src="$cache/src/$commit"
deps="$cache/deps/$commit"

mkdir -p "$cache/src" "$cache/deps"
tmp=$(mktemp -d "$cache/.fetch.XXXXXX")
trap 'rm -rf "$tmp"' EXIT

# Moves $1 to $2 unless $2 exists. A directory that appears between the check and the
# move makes mv put $1 inside it, so that copy is removed. Another worktree winning the
# race is fine because its copy is identical.
move_unless_present() {
    [ -d "$2" ] && return 0
    name=$(basename "$1")
    mv "$1" "$2" || [ -d "$2" ] || { echo "fetch-ghostty: cannot move $1 to $2" >&2; return 1; }
    rm -rf "${2:?}/$name"
}

if [ ! -d "$src" ]; then
    git -C "$tmp" init -q
    git -C "$tmp" fetch -q --depth 1 https://github.com/ghostty-org/ghostty "$commit"
    git -C "$tmp" checkout -q FETCH_HEAD
    move_unless_present "$tmp" "$src"
    tmp=$(mktemp -d "$cache/.fetch.XXXXXX")
fi

# Zig 0.17 cannot fetch the dependencies of dependencies itself, so the build runs
# offline against this directory (`zig build --system <deps>/p`).
if [ ! -d "$deps/p" ]; then
    ZIG_GLOBAL_CACHE_DIR="$tmp/zig" \
        sh "$src/nix/build-support/fetch-zig-cache.sh" "$src/deps/libghostty-vt.txt"
    mkdir -p "$deps"
    move_unless_present "$tmp/zig/p" "$deps/p"
fi

echo "ghostty $commit in $src, packages in $deps/p"
