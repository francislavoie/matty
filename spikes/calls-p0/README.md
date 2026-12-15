# Calls P0 spike

Can Matty join a Mattermost Calls call natively? This spike answers it for
**Calls v1** (what every bundled server runs, the user's 11.7 included): a
standalone binary that signs in to the local dev server, joins a DM call,
completes WebRTC, sends and receives Opus audio, shows as speaking, mutes,
unmutes and leaves, against the official webapp in headless Chromium.

It runs on **LiveKit's `libwebrtc` crate** (Google's libwebrtc, prebuilt, with
LiveKit's safe bindings), the chosen stack: a raw `PeerConnection`
with Matty's own Calls v1 signalling, so Calls v2 can later use the `livekit`
crate on the same libwebrtc. A pure-Rust variant (str0m + opus) was built
first and also works end to end; it lives on the branch
`spike/calls-p0-str0m` for comparison.

Throwaway code, not wired into the app. Only ever run it against the local
dev server: it refuses any other host.

## Result (2026-12-15, Mattermost 10.5 with Calls 1.9.2 and 1.11.7, Linux x86-64)

**Works end to end on both stacks.** The libwebrtc spike had one serious bug,
an ICE role flip after the server renegotiates; it is understood and worked
around in the spike (below).

| | LiveKit `libwebrtc` (this branch) | str0m + opus (`spike/calls-p0-str0m`) |
| --- | --- | --- |
| Sign in, open the DM, join over a call-only WebSocket | yes | yes |
| Offer (zlib JSON in a msgpack binary frame), answer, trickled ICE | yes | yes |
| `calls-dc` DataChannel, Ping/Pong | yes | yes |
| Server-driven renegotiation (the other participant's track) | yes, with the ICE role workaround | yes |
| Join to peer connected (ICE + DTLS) | 53 to 76 ms | 107 to 140 ms |
| Receive the browser's audio | 2154 frames of 10 ms in 21.5 s; 440 Hz, RMS -18.1 dBFS; jitter buffer, PLC, mixing by libwebrtc | 1157 frames of 20 ms; 440 Hz, RMS -17.2 dBFS; ~1 to 10% of frames don't decode (padding packets); no jitter buffer or PLC |
| Send Opus with the RFC 6464 level; server marks us speaking | yes, libwebrtc fills the level: `user_voice_on` 0.3 s after unmute | yes, the client computes it: `user_voice_on` 1.0 s after unmute |
| Browser hears us | 860 of 860 unmuted packets, strongest bin 662 Hz (we send 660 Hz) | 799 of 800 packets, 662 Hz |
| Mute / unmute / leave | yes | yes |
| Real devices (`--devices`, not run here) | libwebrtc's audio device module, with its echo cancellation, noise suppression and gain control | cpal, no audio processing |
| Release binary | 29.9 MB (22.6 MB stripped) | not measured |
| Build | clang 21, downloads an 85 MB prebuilt; 2 min 39 s cold | pure Rust plus cmake for libopus |
| Licensing | prebuilt bundles FFmpeg (LGPL-2.1), see below | all permissive |

### A libwebrtc run (Calls 1.9.2, LAN address, workaround on)

```
[   0.175] peer connection factory up in 46 ms
[   0.177] -> join {"av1Support":false,"channelID":"…","dcSignaling":false}
[   0.219] <- join accepted
[   0.223] -> sdp (offer): 1614 bytes of JSON, 801 bytes as zlib in a msgpack binary frame: audio mid=0 +audio-level sendrecv … 111 opus/48000/2; application mid=1 (0 candidates)
[   0.227] <- signal answer (873 bytes): audio mid=0 111 opus/48000/2 +audio-level recvonly; application mid=1 sendrecv
[   0.233] ICE connected 56 ms after join
[   0.240] peer connected (ICE + DTLS) 64 ms after join
[   0.243] DataChannel calls-dc Open
[   0.246] DataChannel <- Pong (2)
[   0.247] <- signal offer (renegotiation, 1831 bytes): audio mid=0 … msid=… voice_<session>_<random> sendrecv; application mid=1 (8 candidates)
[   0.255] -> sdp (answer): 4898 bytes of JSON, 1499 bytes as zlib in a msgpack binary frame: … (33 candidates)
[   0.259] first audio from <track>: 48000 Hz, 1 channel(s), 480 samples per frame
[   1.278] -> unmute {}
[   1.579] <- user_voice_on spike
[   3.6  ] ICE state Completed
[  12.3  ] <- user_voice_off spike        (muted)
[  15.6  ] <- user_voice_on spike         (unmuted)
[  20.2  ] -> leave {}  /  <- user_left spike
```

| Measure (libwebrtc) | Value |
| --- | --- |
| join sent to join accepted | 41 to 43 ms |
| join to ICE connected / peer connected (DTLS) | 51 to 65 ms / 53 to 76 ms |
| join to first remote audio frame | 72 to 105 ms |
| Peer connection factory start | 35 to 59 ms |
| Sent | ~1010 RTP packets in 20 s (Opus, 32 kbit/s target); the browser received all 860 sent while unmuted |
| Received | 2154 frames of 10 ms (21.5 s), RMS -18.1 dBFS, peak 0.27, active 56%, dominant 440 Hz (the browser's fake mic) |
| Speaking indicator | `user_voice_on` 0.3 s after unmute, `user_voice_off` at mute |
| First build (cold, includes the 85 MB `libwebrtc.a` download, 726 MB unpacked) | 2 min 39 s, peak RSS 378 MB (one process), CARGO_BUILD_JOBS=3 |
| Release build (workspace profile: opt-level s, thin LTO) | 2 min 51 s, peak RSS 553 MB; binary 29.9 MB, 22.6 MB stripped (the debug binary is 84 MB) |

### Root cause of "ICE goes unwritable ~5 s in": an ICE role flip

Found with STUN captures on the server side (tcpdump in the Mattermost
container's network namespace, decoded per session by USERNAME), comparing the
spike with Chromium.

1. The client offers first, so it is ICE **controlling** and the SFU (pion) is
   **controlled**. Both start that way.
2. When the other participant's track has to reach the client, the SFU sends
   an offer and the client answers. **libwebrtc m150 then turns itself
   controlled**: `JsepTransportController::SetLocalDescription_n` sets the role
   from the type of every local description it applies while it is still
   controlling (`if (ice_role_ == ICEROLE_CONTROLLING) role = type == kOffer ?
   CONTROLLING : CONTROLLED`). RFC 8445 §6.1.1 keeps the role fixed for the ICE
   session; upstream WebRTC has since fixed this (`ice_role_initialized_`,
   role only re-determined on an ICE restart), but LiveKit's `m150_release`
   and the Chromium 153 Playwright ships still have it. The capture shows the
   spike sending one check as CONTROLLING, then all later ones as CONTROLLED
   50 ms later, right after its answer; Chromium does the same when the SFU
   renegotiates its session.
3. Two controlled agents is an RFC 8445 §7.3.1.1 role conflict. **pion ice
   v4.0.3** (Calls 1.9.2) neither answers 487 nor switches: it silently drops
   the request (`agent.go`: "isControlled && a.isControlling == false",
   `return`). libwebrtc's checks go unanswered and the pair turns "Unwritable
   after 5 ping failures" at ~5.3 s (1 response to 228 requests in one run).
4. Recovery is a coin toss on the 64-bit tie-breakers. pion's own checks
   (every 2 s, CONTROLLED) reach libwebrtc, now controlled too: if
   libwebrtc's tie-breaker is larger it switches back to controlling ("Got
   role conflict; switching to controlling role", ~8 s, recovered); if smaller
   it answers 487, which pion ignores, forever. That is why some runs
   recovered and some never did, and why the network setup seemed to matter.
5. **Calls 1.11.6 and later carry a pion fork with a role-conflict fix**
   (`replace github.com/pion/ice/v4 => github.com/bgardner8008/ice/v4
   v4.2.0-role-conflict-fix-v4` in the plugin's `go.mod`). On Calls 1.11.7
   (installed on the dev server for the test), the SFU switches to
   controlling when the client flips, and the call heals within a check
   (4 runs without the workaround, no disconnect). Mattermost evidently hit
   the same flip with Chrome.
6. Chromium itself loses its connection the same way on Calls 1.9.2 about
   half the time (`"pair": null` in its stats, then the webapp closes the
   peer connection) once the spike joins. The webapp on a 1.9.2 server is
   affected too, not only Matty.

**The workaround in the spike** (`keep_ice_role` in `src/main.rs`, on by
default, off with `SPIKE_NO_ICE_ROLE_FIX=1`): mark every server offer
`a=ice-lite` before applying it. libwebrtc's ICE-lite rule
(`DetermineIceRole`: a full-ICE answerer facing an ICE-lite offerer takes the
controlling role) then restores controlling as the answer is applied, so the
role never changes on the wire. pion is untouched and stays controlled. With
it: 3 of 3 runs on Calls 1.9.2 and 1 run on 1.11.7 stayed connected the
whole call (ICE Completed at ~3.6 s, no Disconnected), the browser received
every packet sent while unmuted, and the spike's checks were all answered.
Before it: 4 of 6 runs on 1.9.2 disconnected at ~5.3 s. A cleaner fix for
P1 is a libwebrtc with the upstream fix (a newer LiveKit pin, or the one-line
change in a custom build).

### Other findings about the LiveKit crates

- **`OfferOptions::default()` is a publisher's offer**: it sets the legacy
  `offerToReceiveAudio` to false, which turns every audio transceiver
  send-only for good, so the answer to the server's renegotiation refused the
  other participant's audio (packets arrived, nothing was decoded). Set
  `offer_to_receive_audio: None`.
- `RtpTransceiver::current_direction()` aborts the process (`bad_optional_access
  was thrown in -fno-exceptions mode`) when the transceiver has no current
  direction yet. Avoid it, or fix it upstream.
- `RtcConfiguration` exposes only ICE servers, the gathering policy and the
  transport type: no network filter, no port range. On a machine with many
  interfaces (here 34: Docker bridges, Wi-Fi, Ethernet, a VPN) every one
  becomes a candidate (33 in our answer, 4.9 kB of SDP, 1.5 kB compressed).
- libwebrtc logs come through the `log` crate (target `libwebrtc`); the spike
  prints them with `SPIKE_WEBRTC_LOG=debug` (including ICE checks and role
  changes).
- The SFU sends RTCP-component (component 2) candidates in its offers;
  libwebrtc warns "unknown component" and ignores them.
- The build downloads the libwebrtc archive from GitHub (webrtc-sys-build,
  with its own reqwest 0.12 and zip), into `target/<profile>/build/scratch`.
  Offline builds (Flathub, Nix) need `LK_CUSTOM_WEBRTC`.

### Licensing: FFmpeg inside the prebuilt libwebrtc

Every crate passes `deny.toml` (libwebrtc, webrtc-sys and webrtc-sys-build
are Apache-2.0; 191 crates in the spike's tree, all under allowed licenses).
cargo-deny cannot see inside the prebuilt `libwebrtc.a` that webrtc-sys
downloads (`webrtc-a6e4448`, LiveKit's build of `webrtc-sdk/webrtc`
`m150_release`). Its `args.gn` has `ffmpeg_branding = "Chrome"`,
`rtc_use_h264 = true`, `rtc_use_h265 = true`, and its `LICENSE.md` lists 27
components: everything permissive (BSD, MIT, Apache, ISC, zlib, libc++'s
Apache-2.0 WITH LLVM-exception) **except FFmpeg**.

- **What is linked:** FFmpeg's libavcodec and libavutil (H.264 decoding, plus
  the DSP and parser objects Chromium's FFmpeg build includes) are objects
  inside `libwebrtc.a` (`autorename_libavcodec_*.o`, `autorename_libavutil_*.o`,
  `h264*.o`). libwebrtc's H.264 decoder references them, so they end up in
  every binary that links libwebrtc even if it only does audio: 1052
  `av*`/`ff_*` symbols in the spike's release binary. Chromium configures its
  FFmpeg as **LGPL-2.1-or-later** (no GPL components); the `LICENSE.md` carries
  both the GPL-2.0 and LGPL-2.1 texts because FFmpeg's license file does.
  `ffmpeg_branding = "Chrome"` also means the proprietary-codec build (H.264
  decoding), which can carry patent-licensing questions separate from
  copyright.
- **LGPL-2.1 obligations for static linking (§6)**, for every Matty binary
  that ships with it:
  1. Let users relink with a modified FFmpeg: ship the application as object
     files/a static archive, or the complete source of the work, so it can be
     rebuilt against a changed library (§6a). Matty is MIT and public, and
     `cargo build` with `LK_CUSTOM_WEBRTC` is the relinking path, which
     arguably satisfies this if the release notes say so and the exact
     libwebrtc/FFmpeg sources are reachable.
  2. Provide the FFmpeg source used (the `webrtc-sdk/webrtc` `m150_release`
     tree's `third_party/ffmpeg` at the pinned revision): alongside the
     download, or by a written offer valid for 3 years (§6c), not just a link
     to upstream FFmpeg.
  3. Prominent notice that FFmpeg is used and is under the LGPL, with the
     license text and copyright notices: ship the artifact's `LICENSE.md`
     (or the relevant sections) with every package and show it in the app's
     licenses page.
  4. Nothing in Matty's terms may forbid modification or reverse engineering
     for debugging such changes (MIT doesn't).
  Dynamic linking (FFmpeg as a separate shared library) is the other way to
  satisfy §6 but isn't possible with the prebuilt, which is one static
  archive.
- **The alternative: a custom libwebrtc without H.264** (`rtc_use_h264=false`,
  `rtc_use_h265=false`, `ffmpeg_branding="Chromium"` or FFmpeg off), pointed
  at with `LK_CUSTOM_WEBRTC`. Calls doesn't need H.264: voice is Opus and
  screen sharing is VP8 (AV1 optional). Cost: LiveKit's
  `webrtc-sys/libwebrtc/build_linux.sh` (and the macOS/Windows scripts) with
  changed `gn` args; a full WebRTC checkout (`gclient sync`, tens of GB) and
  roughly an hour of build per platform on a fast machine; CI would build or
  cache one artifact per OS and architecture (Linux x64/arm64, macOS arm64,
  Windows x64) and redo it at every LiveKit pin bump. That same artifact is
  what Flathub and Nix need anyway, since they can't download at build time.
  This is the maintainer's call; the user leans towards accepting the LGPL
  code with the obligations above.

## Running it

### 1. The dev server, with Calls

The image (`mattermost-enterprise-edition:10.5`) bundles Calls 1.9.2, enabled.
`compose.calls.yml` layers what Calls needs over `docker/compose.yml`, and
`dev-server-calls` wraps compose with both files (same commands as
`scripts/dev-server`):

```sh
spikes/calls-p0/dev-server-calls up
```

- Publishes the SFU's UDP and TCP port, **18443** (`MATTY_CALLS_PORT`): 8443
  is often taken, and the SFU advertises the port it listens on, so the
  published port must be the same.
- `MM_CALLS_ICE_HOST_OVERRIDE` is the machine's primary address (the source
  of its default route; `MATTY_CALLS_HOST` to change it). Chromium never
  pairs with a `127.0.0.1` candidate. Traffic to the LAN address reaches the
  published port through Docker's hairpin NAT, which all three clients
  handle. The Mattermost container's own bridge address also works and
  avoids the NAT (`docker inspect -f
  '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}'
  matty-dev-mattermost-1`, then `MATTY_CALLS_HOST=<it> … up` again).
- `MM_CALLS_ICE_SERVERS_CONFIGS=[]`: no third-party STUN (the default is
  Mattermost's public one). `MM_CALLS_DEFAULT_ENABLED=true` (not "test
  mode"), `MM_CALLS_ENABLE_RINGING=true`, `MM_CALLS_GROUP_CALLS_ALLOWED=true`.
- Plugin settings come from the environment as `MM_CALLS_` plus the setting
  name in upper snake case; `MM_CALLS_GROUP_CALLS_ALLOWED` is read by the
  license check directly.

`docker/compose.yml` is unchanged.

Another Calls version, for example 1.11.7 (what 11.x servers bundle):

```sh
MATTY_CALLS_PLUGIN_UPLOADS=true spikes/calls-p0/dev-server-calls up
# mattermost-plugin-calls-v1.11.7-linux-amd64.tar.gz from the plugin's GitHub releases
docker cp mattermost-plugin-calls-v1.11.7-linux-amd64.tar.gz matty-dev-mattermost-1:/tmp/calls.tar.gz
spikes/calls-p0/dev-server-calls mmctl plugin add /tmp/calls.tar.gz --force
spikes/calls-p0/dev-server-calls mmctl plugin enable com.mattermost.calls
```

Back to 1.9.2: `plugin add
/mattermost/prepackaged_plugins/mattermost-plugin-calls-v1.9.2-linux-amd64.tar.gz
--force` the same way.

### 2. Users

```sh
M="spikes/calls-p0/dev-server-calls mmctl"
$M user create --email spike@example.com --username spike --password 'Password1!'
$M user create --email browser@example.com --username browser --password 'Password1!'
$M team create --name dev --display-name Dev
$M team users add dev spike browser
```

The spike opens (or finds) the DM itself (`POST /api/v4/channels/direct`).

### 3. The browser peer

```sh
cd spikes/calls-p0/peer
PLAYWRIGHT_SKIP_BROWSER_DOWNLOAD=1 npm install   # playwright 1.63, uses the cached Chromium
```

`peer.mjs` signs in as `browser`, opens the DM, clicks **Start call**,
unmutes if needed, and every 2 s prints `getStats` (packets in and out) and
the strongest frequency of the remote audio (an `AnalyserNode` on the remote
track). Chromium runs with `--use-fake-device-for-media-stream
--use-fake-ui-for-media-stream --use-file-for-fake-audio-capture=tone-440.wav`.

### 4. The spike

Building needs clang 21 or later (Ubuntu's `clang` package) plus the glib and
libjpeg-turbo headers; webrtc-sys downloads the prebuilt libwebrtc into the
target directory on the first build.

```sh
CC=clang CXX=clang++ cargo build -p spike-calls-p0
spikes/calls-p0/run-pair.sh        # browser starts the call, the spike joins
```

To see the ICE role bug, run with `SPIKE_NO_ICE_ROLE_FIX=1` against Calls 1.9.2
(about half the runs lose ICE ~5 s in). To capture STUN on the server side,
run tcpdump in a throwaway container sharing the server's network namespace
(`docker run --network container:matty-dev-mattermost-1 …`, `tcpdump -i any
port 18443`).

`run-pair.sh` starts the browser peer (under `systemd-run … MemoryMax=4G` and
a timeout), waits until it is in the call, runs `spike-calls-p0 call`, and
leaves the logs and WAV files in `peer/out/`. The spike on its own:

```
spike-calls-p0 call [--peer browser] [--input tone|FILE.wav] [--hz 660]
                    [--out received.wav] [--seconds 20] [--mute-at 12]
                    [--unmute-at 15] [--devices]
spike-calls-p0 tone OUT.wav [HZ] [SECONDS]    # a bursty tone, for Chromium's fake mic
spike-calls-p0 analyze FILE.wav               # RMS, peak, dominant frequency
```

By default it sends a 660 Hz tone in 400 ms bursts and writes each remote
track to a WAV file; no audio device is opened. **`--devices`** uses
libwebrtc's platform audio device module (microphone and speakers, with its
echo cancellation, noise suppression and gain control) instead. It was never
run here: run it yourself, with headphones.

Stop everything afterwards: `spikes/calls-p0/dev-server-calls down`.

## Lessons for P1

Protocol (Calls 1.9.2; details and the corrections to the design doc are in
its "P0 findings" section):

- **Join:** a dedicated `/api/v4/websocket` connection with the bearer token;
  `hello` gives the session id; `custom_com.mattermost.calls_join
  {channelID, av1Support, dcSignaling}`; the server answers with a `…_join`
  event carrying our `connID`, plus `user_joined` and a `call_state` event
  whose `data.call` is the whole call as a JSON *string*.
- **SDP** goes as `{seq, action, data: {data: <bin>}}` in a msgpack binary
  frame (named fields; the bytes are zlib of `{"type","sdp"}`); 1.6 kB of offer
  JSON becomes ~800 bytes, libwebrtc's 4.9 kB answer (33 candidates) ~1.5 kB,
  well under the 8 KB limit. ICE goes as a JSON string in a text frame.
- **The server re-offers on the client's own m-line**: its first answer is
  `recvonly`, then its offer makes the same m-line `sendrecv` with the other
  participant's `voice_<sessionID>_<random>` track. The client must accept
  server offers at any time and answer them; it never needs to re-offer for
  audio.
- **Speaking needs a varying level**: the SFU's detector fires on the
  standard deviation of the last 50 RFC 6464 levels (> 10 dB on, < 4 dB off,
  2 s minimum). A steady tone never shows as speaking; speech does. libwebrtc
  fills the extension by itself; with str0m the client computes and writes it.
- **DataChannel types are msgpack `uint 8`** (`cc 01` Ping, `cc 02` Pong);
  1.9.2 has no MediaMap.
- **Every request is acknowledged** with `{"status":"OK","seq_reply":n}`.

Matty's crates:

- `matty-api`'s `WsConnection` is text/JSON only: the call needs binary
  msgpack frames and a dedicated connection (no resync logic, its own
  sequence numbers). The rest (REST under `/plugins/com.mattermost.calls`,
  typed `custom_com.mattermost.calls_*` events) fits the existing client.
- A libwebrtc call runs on libwebrtc's own threads: the async API (offer,
  answer, stats) works from any executor, and callbacks arrive on its
  signalling thread, so they forward into a channel. A current-thread tokio
  runtime was enough for signalling, the 10 ms audio push and stats.
- Audio without devices is two small pieces: a `NativeAudioSource` (10 ms
  frames pushed on a timer) and a `NativeAudioStream` per remote track. The
  synthetic audio device keeps decoding going with no speakers.
- With devices, the factory's platform audio device module does capture,
  playout and the audio processing (echo cancellation, noise suppression,
  gain control): `acquire_platform_adm`, recording and playout enabled,
  `create_device_audio_track`. Untested here by design.
- Mute is `track.set_enabled(false)` plus the `mute` message; the SFU drops
  the session's voice while muted anyway.
- Keep the ICE role workaround (or a libwebrtc with the upstream fix): every
  Calls server before 1.11.6, which includes the 10.5 ESR's bundled 1.9.2,
  drops checks after the flip.
- Keep the str0m variant as the fallback if the FFmpeg licensing can't be
  settled: it needs Matty to own jitter buffering, PLC, mixing and echo
  cancellation (sonora), but has neither problem.
