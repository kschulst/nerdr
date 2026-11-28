#!/bin/sh
# Regenerates crates/ghostty-sys/src/bindings.rs from the pinned Ghostty headers.
# Needs the bindgen CLI (`cargo install bindgen-cli`) and libclang; normal builds need neither.
set -eu

root=$(dirname "$0")/..
commit=$(cat "$root/crates/ghostty-sys/ghostty.commit")
cache="${XDG_CACHE_HOME:-$HOME/.cache}/nerdr-core/ghostty"
include="$cache/src/$commit/include"
out="$root/crates/ghostty-sys/src/bindings.rs"

[ -d "$include" ] || { echo "run scripts/fetch-ghostty.sh first" >&2; exit 1; }

sdk=""
if [ "$(uname)" = Darwin ]; then
    sdk="-isysroot $(xcrun --show-sdk-path)"
fi

{
    echo "// ghostty $commit"
    # shellcheck disable=SC2086
    bindgen "$include/ghostty/vt.h" \
        --allowlist-function 'ghostty_.*' \
        --allowlist-type 'Ghostty.*' \
        --allowlist-var 'GHOSTTY_.*' \
        --no-prepend-enum-name \
        --with-derive-default \
        --no-layout-tests \
        --no-doc-comments \
        --clang-macro-fallback \
        -- -I"$include" -DGHOSTTY_STATIC $sdk
} > "$out.tmp"
mv "$out.tmp" "$out"
