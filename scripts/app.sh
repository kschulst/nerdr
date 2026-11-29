#!/bin/sh
# Bygger og starter nerdr-app mot en egen kjerne (sesjonen «gui» hvis ikke annet er satt).
# NERDR_CORE_SOCKET fjernes, ellers går den foran sesjonsnavnet når du kjører inne i nerdr.
set -e
rot="$(dirname "$0")/.."
cargo build --manifest-path "$rot/Cargo.toml" -p nerdr-core -p nerdr-app
exec env -u NERDR_CORE_SOCKET NERDR_CORE_SESSION="${NERDR_CORE_SESSION:-gui}" "$rot/target/debug/nerdr-app" "$@"
