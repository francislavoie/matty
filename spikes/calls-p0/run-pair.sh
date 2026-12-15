#!/usr/bin/env bash
# One end-to-end run: the browser peer starts the DM call, then the spike joins
# it, talks, mutes, unmutes and leaves. Logs and WAVs go to peer/out/.
#
#   ./run-pair.sh [spike binary] [spike call options...]
#
# The browser runs under a 4 GB memory cap and a timeout, in the jobs slice.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
bin="${1:-$here/../../target/debug/spike-calls-p0}"
shift || true
out="$here/peer/out"
mkdir -p "$out"
name="$(basename "$bin")"
[ -f "$out/tone-440.wav" ] || "$bin" tone "$out/tone-440.wav" 440 10

cd "$here/peer"
systemd-run --user --scope --slice=gitvolt-jobs.slice -p MemoryMax=4G --quiet -- \
    timeout 180 node peer.mjs --seconds "${PEER_SECONDS:-45}" --wav "$out/tone-440.wav" >"$out/peer.log" 2>&1 &
peer=$!
# Wait until the browser is in the call and talking.
for _ in $(seq 60); do
    grep -q '"event":"in call"' "$out/peer.log" 2>/dev/null && break
    kill -0 "$peer" 2>/dev/null || { cat "$out/peer.log"; exit 1; }
    sleep 1
done
sleep 2
cd "$here"
timeout 120 "$bin" call --out "$out/received-$name.wav" "$@" 2>&1 | tee "$out/spike-$name.log"
wait "$peer" || true
echo "--- browser:"
grep -E '"event":"(in call|unmuted|left|done|call widget gone)"' "$out/peer.log" || true
grep '"event":"stats"' "$out/peer.log" | tail -1 | cut -c1-600
