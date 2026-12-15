# Calls P0 spike

Can Matty join a Mattermost Calls call natively? This spike answers it for
**Calls v1** (what every bundled server runs, the user's 11.7 included): a
standalone binary that signs in to the local dev server, joins a DM call,
completes WebRTC, sends and receives Opus audio, shows as speaking, mutes,
unmutes and leaves, against the official webapp in headless Chromium.

It runs on **LiveKit's `libwebrtc` crate** (Google's libwebrtc, prebuilt, with
LiveKit's safe bindings), as the maintainer chose: a raw `PeerConnection`
with Matty's own Calls v1 signalling, so Calls v2 can later use the `livekit`
crate on the same libwebrtc. A pure-Rust variant (str0m + opus) was built
first and also works end to end; it lives on the branch
`spike/calls-p0-str0m` for comparison.

Throwaway code, not wired into the app. Only ever run it against the local
dev server: it refuses any other host.

## Result (2026-12-15, Mattermost 10.5, Calls 1.9.2, Linux x86-64)

**Works end to end, with one open defect on the libwebrtc side.**

| | LiveKit `libwebrtc` (this branch) | str0m + opus (`spike/calls-p0-str0m`) |
| --- | --- | --- |
| Sign in, open the DM, join over a call-only WebSocket | yes | yes |
| Offer (zlib JSON in a msgpack binary frame), answer, trickled ICE | yes | yes |
| `calls-dc` DataChannel, Ping/Pong | yes | yes |
| Server-driven renegotiation (the other participant's track) | yes | yes |
| Receive the browser's audio, decoded to WAV | yes: 440 Hz, RMS -18.1 dBFS | yes: 440 Hz, RMS -17.2 dBFS, ~1-10% frames undecodable |
| Send Opus with the RFC 6464 level; server marks us speaking | yes: `user_voice_on` 0.3 s after unmute | yes: `user_voice_on` 1.0 s after unmute |
| Mute / unmute / leave | yes | yes |
| Media keeps flowing for the whole call | **no: ICE goes unwritable ~5 s after connecting** (see below) | yes |
| Real devices | `--devices` (libwebrtc's audio device module with AEC/NS/AGC), not run here | `--devices` (cpal), not run here |

### LiveKit run (`MATTY_CALLS_HOST` = the container's bridge address, see below)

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
[   5.183] inbound audio mid 0: 248 packets, 0 lost, level 0.243
[   5.183] outbound audio mid 0: 247 packets, 12415 bytes, target 32000 bit/s
[   5.326] ICE state Disconnected
[   8.268] ICE state Connected
[  12.3  ] <- user_voice_off spike        (muted)
[  15.6  ] <- user_voice_on spike         (unmuted)
[  20.2  ] -> leave {}  /  <- user_left spike
```

| Measure (LiveKit) | Value |
| --- | --- |
| join sent to join accepted | 41 to 43 ms |
| join to ICE connected / peer connected (DTLS) | 51 to 65 ms / 53 to 76 ms |
| join to first remote audio frame | 72 to 105 ms |
| Peer connection factory start | 35 to 59 ms |
| Sent | 1023 RTP packets in 20 s (Opus, 32 kbit/s target), browser received 721 of them (0 lost on its side; the gap is the 3 s ICE outage) and its analyser's strongest bin was 662 Hz (we send 660 Hz) |
| Received | 2152 frames of 10 ms (21.5 s), RMS -18.1 dBFS, peak 0.26, active 57%, dominant 440 Hz (the browser's fake mic) |
| Speaking indicator | `user_voice_on` 0.3 s after unmute, `user_voice_off` at mute |
| First build (cold, includes the 85 MB `libwebrtc.a` download, 726 MB unpacked) | 2 min 39 s, peak RSS 378 MB (one process), CARGO_BUILD_JOBS=3 |
| Release build (workspace profile: opt-level s, thin LTO) | 2 min 51 s, peak RSS 553 MB; binary 29.9 MB, 22.6 MB stripped (the debug binary is 84 MB). For scale, the whole spike minus libwebrtc is reqwest, tokio and serde; the str0m variant's release size was not measured |

### The open defect: ICE goes unwritable after ~5 s

After connecting, libwebrtc gets a STUN binding response from the Calls SFU
(pion ice v4.0.3) **for its first connectivity check only**: 1 response to 228
requests in one run, 2 to 61 in another. Its selected pair turns "unwritable
after 5 ping failures" at ~5.3 s, ICE goes Disconnected, and libwebrtc stops
sending. Receiving continues (the SFU keeps sending). With the SFU on the
container's own bridge address libwebrtc picks another pair ~3 s later and
recovers; through Docker's hairpin NAT (`MATTY_CALLS_HOST` = the LAN address)
it sometimes never recovers and goes Failed at ~18 s.

- It only happens once the other participant is in the call (the server's
  renegotiation). Alone in the call, the spike stays connected.
- Chromium (same libwebrtc lineage) and str0m stay connected against the same
  SFU, on the same machine.
- Not the network: it also happens with the spike in the server container's
  own network namespace (one interface, no NAT).
- Not the candidates: stripping the server's re-sent candidates, sending only
  one local candidate (`SPIKE_TRICKLE=<addr>`), and gathering once all made no
  difference.

Next step (P1, first task): capture the STUN traffic on the bridge (Chromium
against libwebrtc-native), turn on rtcd's debug logging, and try Calls 1.11/1.12
(newer pion) and the user's 11.7 server's plugin version.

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
  transport type: no network filter, no port range, no candidate-pair
  controls. On a machine with many interfaces (here 34: Docker bridges, Wi-Fi,
  Ethernet, a VPN) every one becomes a candidate. P1 may need those knobs from
  webrtc-sys.
- libwebrtc logs come through the `log` crate (target `libwebrtc`); the spike
  prints them with `SPIKE_WEBRTC_LOG=debug`.
- The SFU sends RTCP-component (component 2) candidates in its offers;
  libwebrtc warns "unknown component" and ignores them.
- **Licensing:** every crate passes `deny.toml`'s list (libwebrtc, webrtc-sys
  and webrtc-sys-build are Apache-2.0; 191 crates in the spike's tree, none
  outside the allowed licenses). But the prebuilt `libwebrtc.a` that
  webrtc-sys downloads is not covered by cargo-deny, and it bundles **FFmpeg's
  libavcodec** (H.264 decoding; its `LICENSE.md` carries the GPL-2.0 and
  LGPL-2.1 texts), which is statically linked into the binary (564 `avcodec_`/
  `ff_h264` symbols in the spike). Statically linking LGPL code into Matty
  needs a decision (relinking obligations) or a custom libwebrtc build without
  FFmpeg/H.264 through `LK_CUSTOM_WEBRTC`.
- The build downloads the libwebrtc archive from GitHub (webrtc-sys-build,
  with its own reqwest 0.12 and zip), into `target/<profile>/build/scratch`.
  Offline builds (Flathub, Nix) need `LK_CUSTOM_WEBRTC`.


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
  published port through Docker's hairpin NAT, which str0m and Chromium
  handle; for the libwebrtc runs, set `MATTY_CALLS_HOST` to the Mattermost
  container's own address on its bridge (`docker inspect -f
  '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}'
  matty-dev-mattermost-1`, then `up` again), which the host reaches without
  NAT.
- `MM_CALLS_ICE_SERVERS_CONFIGS=[]`: no third-party STUN (the default is
  Mattermost's public one). `MM_CALLS_DEFAULT_ENABLED=true` (not "test
  mode"), `MM_CALLS_ENABLE_RINGING=true`, `MM_CALLS_GROUP_CALLS_ALLOWED=true`.
- Plugin settings come from the environment as `MM_CALLS_` plus the setting
  name in upper snake case; `MM_CALLS_GROUP_CALLS_ALLOWED` is read by the
  license check directly.

`docker/compose.yml` is unchanged.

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
- Keep the str0m variant as the fallback if the ICE defect or the FFmpeg
  licensing can't be settled: it needs Matty to own jitter buffering, PLC,
  mixing and echo cancellation (sonora), but has neither problem.
