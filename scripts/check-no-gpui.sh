#!/usr/bin/env bash
# Fails when a crate that must stay plain Rust (PLAN §6.1) depends on GPUI,
# directly or through another crate.
set -euo pipefail

status=0
for crate in matty-api matty-model matty-store matty-sync matty-markdown matty-update matty-mobile matty-calls; do
    tree="$(cargo tree --locked -p "$crate" -e normal,build --prefix none)"
    if gpui="$(grep -E '^gpui(cn|[-_][^ ]*)? ' <<<"$tree" | sort -u)"; then
        echo "error: $crate depends on GPUI:" >&2
        echo "$gpui" >&2
        status=1
    else
        echo "ok: $crate has no GPUI dependency"
    fi
done
exit "$status"
