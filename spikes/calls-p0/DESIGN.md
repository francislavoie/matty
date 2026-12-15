# Mattermost Calls in Matty: technical design (audio only, first cut)

Status: proposal, research only. Nothing in the repo was changed or built.
Date: 2026-12-15. Repo state read: `karyalabs/matty` master at `76754a87` (1.0.0-rc.1).

Scope of the first cut: **join and leave, mute, speaking indicators, participant list, and
ringing for incoming DM and GM calls.** Screen share, video, recording, host controls,
reactions and captions come later or not at all.

PLAN §3 "Not planned, with a fallback" says Calls "needs WebRTC and a plugin protocol;
revisit after M3 only if users ask". This document costs out that revisit so the maintainer
can decide. It does not assume the answer is yes.

---

## 0. Summary

- **There are two Calls protocols now, not one.**
  - **Calls v1** (`mattermost-plugin-calls` 1.x): its own signalling over the Mattermost
    WebSocket, with a Pion SFU built into the plugin or run as `rtcd`.
  - **Calls v2** (2.0.x, first released 2026-11, needs Mattermost ≥ 12.0): hands media to a
    **LiveKit** server. The plugin only mints a LiveKit token.
  - Every Mattermost server release still ships v1: 10.5 ships 1.9.2, 10.11 ships 1.11.6,
    11.0 ships 1.11.0, 12.0 to 12.2 and master ship 1.12.x. v2 is only on GitHub releases.
  - The official mobile app already has both transports and picks one from the plugin version.
  - **Matty should build v1 first, behind a transport trait, and add v2 second.**
- **Recommended stack (v1):**
  - `str0m` for WebRTC (sans-IO, MIT/Apache).
  - `cpal` for audio I/O, with the PulseAudio host on Linux.
  - `opus` (libopus, built with cmake) for the codec.
  - `sonora` for echo cancellation, noise suppression and gain control (a pure-Rust port of
    WebRTC's audio processing, BSD-3).
  - `rmp-serde` and `flate2` for the signalling envelope.
  - All of these pass `deny.toml`, and none downloads anything at build time.
  - For v2, decide after a spike: write LiveKit's signalling over str0m (`livekit-protocol`
    crate for the protobufs), or take LiveKit's own `livekit` crate. That crate wraps a
    prebuilt libwebrtc of 110 to 260 MB, downloaded from GitHub at build time, and needs
    clang 21 on Linux.
- **New crate `matty-calls`** (no GPUI). Signalling goes through `matty-api`'s `Client`
  (auth, TLS, proxy, token redaction). The call gets its own WebSocket, as the official
  clients do, opened only while the user is in a call. Media UDP and TCP sockets run on the
  existing network runtime.
- **When no call is running, Calls costs almost nothing:** a few WebSocket event handlers,
  plus one REST call per connection to learn which channels have a call.
- **Effort:** P0 spike 2 to 3 weeks. P1 in-app calls 4 to 6 weeks. P2 ringing, devices and
  settings 2 to 4 weeks. P3 v2/LiveKit 3 to 6 weeks. Screen-share viewing later.

---

## 1. The Calls protocol

### 1.1 Sources, and a licensing caution

| Source | What it is | License |
| --- | --- | --- |
| [mattermost/mattermost-plugin-calls](https://github.com/mattermost/mattermost-plugin-calls) `main` (v1) and [`v2`](https://github.com/mattermost/mattermost-plugin-calls/tree/v2) branches | Server plugin and webapp | **AGPL-3.0, or commercial**. Compiled builds are MIT ([LICENSE.txt](https://github.com/mattermost/mattermost-plugin-calls/blob/main/LICENSE.txt)) |
| [mattermost/rtcd](https://github.com/mattermost/rtcd), including its Go client [`client/`](https://github.com/mattermost/rtcd/tree/master/client) | SFU service, plus a headless reference client used by the recorder and the load tester | **AGPL-3.0, or commercial** |
| [mattermost/calls-common](https://github.com/mattermost/calls-common) (`@mattermost/calls`) | `RTCPeer` and the DataChannel message codec the webapp and mobile share | **AGPL-3.0, or commercial** |
| [mattermost/mattermost-mobile](https://github.com/mattermost/mattermost-mobile) `app/products/calls/` | Calls client for both transports | **Apache-2.0** |
| [mattermost/desktop](https://github.com/mattermost/desktop) `src/app/callsWidgetWindow.ts` | Desktop app's call widget window | Apache-2.0 |

Matty is MIT. A client that speaks the same protocol is fine, but **AGPL code must not be
translated or copied into Matty.** The protocol notes below describe behaviour: what is sent
on the wire and when. When reading code for a detail, read the Apache-2.0 mobile client.
Settle anything left open by capturing what the official webapp sends against the dev server.

### 1.2 Picking a transport

- `GET /plugins/com.mattermost.calls/version` returns `{version, build, rtcd_version, rtcd_build}`.
  A 404 or a disabled plugin means no Calls.
- The mobile app picks LiveKit when the version is at least
  `Calls.LiveKitCallsVersion` (2.0.0), and rtcd otherwise
  ([`utils.ts` `getCallsTransport`](https://github.com/mattermost/mattermost-mobile/blob/main/app/products/calls/utils.ts),
  [`connection/index.ts`](https://github.com/mattermost/mattermost-mobile/blob/main/app/products/calls/connection/index.ts)).
- Matty does the same once per connection and caches the answer with the server's capabilities.
- Server versions as of today:
  - The plugin's `min_server_version` is 12.0.0 on v2 and 11.0.0 on 1.12.x.
  - The 1.11.x line is still maintained for 10.x (1.11.7 shipped 2026-12-07).
  - Matty's floor is 9.5.
  - **Bundled plugin by server release:** 10.5 bundles 1.9.2, 10.11 bundles 1.11.6, 11.0
    bundles 1.11.0, 12.0 bundles 1.12.5, and 12.2 and master bundle 1.12.7
    (`PLUGIN_PACKAGES` in [`server/Makefile`](https://github.com/mattermost/mattermost/blob/master/server/Makefile)
    on each release branch).

### 1.3 REST, common to both versions

All paths are under `{server}/plugins/com.mattermost.calls`. Authentication is the usual
session token. The mobile client's list is in
[`client/rest.ts`](https://github.com/mattermost/mattermost-mobile/blob/main/app/products/calls/client/rest.ts).

| Call | Use |
| --- | --- |
| `GET /config` | Client config ([`ClientConfig`](https://github.com/mattermost/mattermost-plugin-calls/blob/main/server/configuration.go)), described below |
| `GET /version` | Picks the transport |
| `GET /channels?mobilev2=true` | Every channel of the user's that has a call, with its state (sessions, owner, host, `dismissed`, start time). Fetched at connect and after a full resync |
| `GET /{channel_id}?mobilev2=true` | One channel's state, and whether Calls is enabled there |
| `GET /calls/{channel_id}/active` | `{active: bool}` |
| `POST /calls/{channel_id}/dismiss-notification` | "Ignore" on an incoming call. The server broadcasts `user_dismissed_notification` to the user's other sessions |
| `POST /calls/{channel_id}/decline` | Mobile only (v1.12 and later) |
| `GET /turn-credentials` | Short-lived TURN `ICEServer` entries, only when `NeedsTURNCredentials` |
| `POST /calls/{call_id}/end`, `/host/*` | Host controls (later) |
| **v2 only:** `POST /livekit-token` `{channel_id, title?, thread_id?}` | Creates the session, and the call if the user is first. Returns `{session_id, token, url, bot_user_id, call_state}` ([v2 `api.go` `handleCreateLiveKitSession`](https://github.com/mattermost/mattermost-plugin-calls/blob/v2/server/api.go)) |

**`ClientConfig` fields that matter for audio:**
- `ICEServersConfigs`: a list of `{urls, username?, credential?}`. The older field is `ICEServers`.
- `NeedsTURNCredentials`, `EnableRinging`, `DefaultEnabled` (false means "test mode", with
  calls for admins only), `MaxCallParticipants`.
- `GroupCallsAllowed`, `EnableDCSignaling`, `EnableAV1`, `AllowScreenSharing`, `HostControlsAllowed`.

**Two facts that shape what users will see:**

- **Without a license, Calls works in DMs only.** This has been true since plugin v1.0
  ([release notes](https://github.com/mattermost/mattermost-plugin-calls/releases/tag/v1.0.0),
  `addUserSession` returns `errGroupCallsNotAllowed` unless the license is Professional or
  `MM_CALLS_GROUP_CALLS_ALLOWED=true`). Many self-hosted Team Edition users only have 1:1 calls.
- **The default ICE config points at Mattermost's public STUN server:**
  `[{"urls":["stun:stun.global.calls.mattermost.com:3478"]}]` ([`plugin.json`](https://github.com/mattermost/mattermost-plugin-calls/blob/main/plugin.json)).
  The official clients query it, so it sees the user's public IP. See §3.6.

### 1.4 Calls v1 signalling, over the Mattermost WebSocket

**WebSocket.**
- The official clients open a **second, call-only connection** to `/api/v4/websocket`.
  - The webapp constructs `new WebSocketClient(...)` in [`client.ts`](https://github.com/mattermost/mattermost-plugin-calls/blob/main/webapp/src/client.ts).
  - Mobile adds `?calls=true` ([`websocket_client.ts`](https://github.com/mattermost/mattermost-mobile/blob/main/app/products/calls/connection/websocket_client.ts)).
- The call session is keyed by that connection's id. The first `hello` gives the
  **`originalConnID`**, which stays the session id for the whole call.
- **Client to server:**
  - A normal WebSocket request `{seq, action, data}`, with
    `action = "custom_com.mattermost.calls_" + type`.
  - The server only accepts the types in [`client_message.go`](https://github.com/mattermost/mattermost-plugin-calls/blob/main/server/client_message.go):
    `join, leave, reconnect, sdp, ice, mute, unmute, raise_hand, unraise_hand, react,
    screen_on/off, video_on/off, call_state, ...`.
  - It rate-limits them per session.
- **The 8 KB limit.** The Mattermost server reads at most 8 KB per client message ([#1990](https://github.com/karyalabs/matty/issues/1990)
  found this the hard way). So **SDP is JSON, zlib-compressed, and sent as raw bytes inside a
  msgpack-encoded *binary* WebSocket frame**. On the server, `data.data` arrives as `[]byte`
  and is zlib-inflated with a size cap (`unpackSDPData`). Mobile's comment says the same
  ([`rtcd/connection.ts`](https://github.com/mattermost/mattermost-mobile/blob/main/app/products/calls/connection/rtcd/connection.ts)).
  ICE candidates go as a JSON **string** in `data.data`, in an ordinary text frame.
  `matty-api`'s `WsConnection::send` is text and JSON only today, so it needs a binary
  (msgpack) send.
- **Server to client:** events named `custom_com.mattermost.calls_<event>`
  ([`websocket.go`](https://github.com/mattermost/mattermost-plugin-calls/blob/main/server/websocket.go)).
  They arrive on every connection the user has, so the main sync socket sees them too:

| Event | Data (main fields) | Who receives it |
| --- | --- | --- |
| `join` | `connID` | The joining connection: "the join was accepted, start RTC" |
| `signal` | `data` (JSON string `{type: offer\|answer\|candidate, sdp\|candidate}`), `connID` | Only the call connection |
| `error` | `data` (message), `connID` | The joining connection |
| `call_start` | `id, channelID, start_at, thread_id, post_id, owner_id, host_id` | The channel |
| `call_end` | `channelID` | The channel |
| `user_joined` / `user_left` | `user_id, session_id` | The channel |
| `user_muted` / `user_unmuted` | `userID, session_id` | Call participants |
| `user_voice_on` / `user_voice_off` | `userID, session_id` | Call participants. **Speaking indicator** |
| `user_raise_hand` / `user_unraise_hand` | `userID, session_id, raised_hand` | Call participants |
| `call_host_changed`, `call_job_state`, `call_state`, `user_reacted`, `host_mute`, `host_removed`, `host_lower_hand` | | |
| `user_dismissed_notification` | `userID, callID` | The user's own sessions |
| `channel_enable_voice` / `channel_disable_voice` | | The channel |

**Joining and the RTC session.** This order is checked against the Apache mobile client and
the server's handlers:

1. `GET /config`, and `GET /turn-credentials` if `NeedsTURNCredentials`.
2. Open the call WebSocket and wait for `hello`. Remember `originalConnID`.
3. Send `custom_…_join {channelID, title?, threadID?, av1Support: false, dcSignaling: EnableDCSignaling}`.
   The server checks `create_post` permission on the channel, the license, the participant
   limit and whether the channel is archived. The first participant creates the call, the
   `custom_calls` post and `call_start`. In a DM it also starts a **30 s no-answer timer**
   ([`dm_timer.go`](https://github.com/mattermost/mattermost-plugin-calls/blob/main/server/dm_timer.go)).
4. On `join`, create the peer connection. ICE servers are `ICEServersConfigs` plus the TURN
   credentials. Open a DataChannel labelled **`calls-dc`**. **The client makes the first offer.**
5. Send the offer as described above (zlib, msgpack). Trickle local candidates as `ice`.
6. The SFU answers through `signal`.
7. **Renegotiation comes from the server.** When another participant's track has to reach
   this client, the SFU sends an offer through `signal`, or through the DataChannel when
   `dcSignaling` is on, and the client answers with `sdp`.
   - **The server is the impolite peer.** It ignores a client offer while it is making an
     offer itself, or while its signalling state is not stable (`hasSignalingConflict` in
     rtcd `service/rtc/session.go`).
   - A client that needs to renegotiate after the first exchange takes a lock first: it
     sends the DataChannel message `Lock` and waits for `Lock(true)`.
   - In audio-only mode Matty can avoid client-side renegotiation altogether by putting a
     send/receive audio m-line in the first offer.
8. **Remote tracks.**
   - The track id is `voice_<sessionID>_<random>` (and `screen_…`, `video_…`).
   - The SFU also sends a `MediaMap` (mid to `{type, sender_id}`) over the DataChannel.
   - Map session to user through the call state, for names, avatars and per-participant volume.
9. **Mute and unmute.**
   - Send `custom_…_mute` or `_unmute`. While muted the SFU **drops** the session's voice RTP
     (`outVoiceTrackEnabled`).
   - Clients also stop sending audio while muted. The official clients replace the track
     with null, and mobile sets `track.enabled = false`. Matty simply stops sending packets.
   - Start muted.
10. **Speaking indicators are computed by the SFU,** not the client. It reads the
    **`urn:ietf:params:rtp-hdrext:ssrc-audio-level` (RFC 6464)** header extension on the
    client's voice RTP, runs its voice activity detection on it, and broadcasts
    `user_voice_on/off` ([rtcd `sfu.go`](https://github.com/mattermost/rtcd/blob/master/service/rtc/sfu.go)).
    **Matty must negotiate that extension and fill it** with the frame level in −dBov,
    otherwise other people never see it speak. str0m supports the extension (`src/rtp/ext.rs`).
11. **DataChannel messages.** A one-byte type, then a msgpack payload (rtcd
    `service/rtc/dc/msg.go`, and calls-common `dc_msg.ts`):
    `Ping, Pong, SDP (zlib), LossRate, RoundTripTime, Jitter, Lock, Unlock, MediaMap`.
    The client sends pings, and loss, RTT and jitter reports. They are optional for audio
    but help call-quality telemetry on the server.
12. **Leave.** Send `custom_…_leave`, close the peer connection, close the call WebSocket.
    A DM call ends when either side leaves (DM auto-end in v1.12 and later).
13. **Reconnect.**
    - If the call WebSocket drops, reconnect with
      `?connection_id=<last>&sequence_number=<n>`, then send
      `custom_…_reconnect {channelID, originalConnID, prevConnID}`.
    - The server waits **10 s** (`wsReconnectionTimeout`) before it treats the session as gone.
    - An ICE failure ends the session. The official clients then rejoin.
14. **Session expiry.** The server rechecks the auth session about every 10 s and drops the
    RTC session when it has expired or been revoked.

**Media (v1 SFU).**
- Opus at 48 kHz, signalled as 2 channels with `minptime=10;useinbandfec=1`
  ([rtcd `sfu.go` `rtpAudioCodec`](https://github.com/mattermost/rtcd/blob/master/service/rtc/sfu.go)).
  Matty sends mono, 20 ms frames, about 32 to 40 kbit/s, with in-band FEC. DTX is optional.
- DTLS-SRTP through Pion. Both AES-CM and AES-GCM SRTP profiles are fine.
- **The SFU offers host candidates only** on UDP and TCP **8443** by default, plus
  `ICEHostOverride`, with no mDNS. Clients behind strict firewalls need **ICE-TCP to 8443**
  or a TURN server from the config.
- The SFU's ICE is full, not lite.

### 1.5 Calls v2 (LiveKit)

- **Join:** `POST /livekit-token` returns `{session_id, token, url, call_state}`. Then
  connect to `url` with LiveKit's client protocol: protobuf signalling over WebSocket, a
  publisher and a subscriber peer connection, and audio tracks with
  `TrackSource.MICROPHONE`. The plugin's own WebSocket protocol shrinks to `join`, `leave`,
  `caption` and `metric` ([v2 `client_message.go`](https://github.com/mattermost/mattermost-plugin-calls/blob/v2/server/client_message.go)).
  A client can join without the call WebSocket at all.
- **Identities** are `userID___sessionID`
  ([mobile `livekit/identity.ts`](https://github.com/mattermost/mattermost-mobile/blob/main/app/products/calls/connection/livekit/identity.ts)).
- **Mute** is LiveKit track mute. **Raised hand** is a participant attribute.
  **Speaking** comes from LiveKit's active speakers. **Host, recording and captions** state
  lives in room metadata
  ([mobile `livekit/connection.ts`](https://github.com/mattermost/mattermost-mobile/blob/main/app/products/calls/connection/livekit/connection.ts)).
  Mobile asks LiveKit for echo cancellation, noise suppression and gain control, plus `dtx`
  and `red`.
- **On the Mattermost WebSocket,** `call_start`, `call_end`, `user_joined`, `user_left`,
  `call_state`, host and dismissed events stay
  ([v2 `websocket.go`](https://github.com/mattermost/mattermost-plugin-calls/blob/v2/server/websocket.go)).
  Muted and voice events move into LiveKit, so **Matty's sync-side "who is in the call"
  logic is shared by both versions.** Only the media session differs.
- The v2 SFU and TURN are LiveKit's, deployed by the admin. The `url` can point at a
  different host from the Mattermost server. See §3.6.

### 1.6 Ringing in DMs and GMs

What the mobile client does (`processIncomingCalls` in
[`state/actions.ts`](https://github.com/mattermost/mattermost-mobile/blob/main/app/products/calls/state/actions.ts)):

- **When to ring.** Ring only when all of these hold:
  - the config has `EnableRinging`;
  - the channel is a DM or GM;
  - the user is not the call's owner and is not already in the call;
  - the user has not dismissed it (`call.dismissed[myUserId]`);
  - it is not already showing.
- **Sources of new calls.** Both the `call_start` event and the `channels` fetch at connect,
  so a call that started while Matty was offline still rings when it reconnects.
- **When to stop.**
  - `call_end`, or `user_dismissed_notification` for the user's own id;
  - the user joins, here or on another device (`user_joined` with their own `user_id`);
  - or about 30 s pass (the server's DM no-answer timeout).
- **Sound preferences.** The user's ringing choice is in `notify_props`:
  - `calls_desktop_sound`: on or off;
  - `calls_notification_sound`: the ringtone name (Dynamic, Calm, Urgent, Cheerful).
  Mattermost's own settings UI writes them
  ([webapp `desktop_notification_sounds_setting`](https://github.com/mattermost/mattermost/tree/master/webapp/channels/src/components/user_settings/notifications/desktop_notification_sounds_setting)).
- **Do not disturb.** Matty should not ring when DND is on, in line with its notification
  rules (PLAN §4.6). Check the webapp's behaviour on the dev server in P2.

### 1.7 The `custom_calls` post

- Today Matty draws `custom_calls` as `PostKind::Unsupported` with "Open in browser"
  (`crates/matty-app/src/transcript.rs`, the test `plugin_posts_with_text_read_as_messages`, #959).
- Its `props` carry `start_at`, `end_at`, `participants`, `title` and recordings.
- With Calls on, it becomes a **call card**:
  - **Live call:** "Call started", the elapsed time, participant faces, and a **Join** button
    (or "Leave" when the user is in it).
  - **Ended call:** "Call ended", the duration, the participants.
- "Open in browser" stays when Calls is off or the server can't do calls.

---

## 2. Rust stack options

### 2.1 WebRTC

| Option | Maturity and maintenance | License | Build | Size | Fit with Matty |
| --- | --- | --- | --- | --- | --- |
| **[str0m](https://github.com/algesten/str0m) 0.26** | Active (0.26.0 on 2026-11-22, about 1.9M downloads in 90 days). Used in production SFUs. Sans-IO, synchronous, no internal threads | MIT OR Apache-2.0 | Pure Rust. Default crypto is `aws-lc-rs`, which Matty already builds for rustls. Also `rust-crypto`, `apple-crypto`, `wincrypto` | Small (about 1 to 2 MB, estimated) | **Best fit.** Drive it from one tokio task on the existing network runtime, with deterministic tests under simulated time. **No TURN client and no audio** (README table): pair it with `turn-client-proto` (sans-IO, MIT/Apache) when needed. ICE over UDP and TCP, SDP, DataChannels, NACK and TWCC are all supported |
| [webrtc-rs](https://github.com/webrtc-rs/webrtc) (`webrtc` / `rtc` 0.21) | Revived: `rtc` is a new sans-IO core and `webrtc` an async wrapper, released 2026-12-14. Still converging on 1.0 | MIT/Apache-2.0 | Pure Rust | Medium | Workable, and has a W3C-like API and a TURN client. The API is churning before 1.0, and it is heavier than str0m for an audio-only client |
| [LiveKit `libwebrtc` / `webrtc-sys`](https://github.com/livekit/rust-sdks) 0.5 / 0.4 | Google's libwebrtc, maintained by LiveKit. Production grade, with the jitter buffer, PLC, built-in audio processing and platform audio devices (`PlatformAudio` ADM, [design doc](https://github.com/livekit/rust-sdks/blob/main/docs/ADM_PROXY_DESIGN.md)) | Apache-2.0 crates, BSD libwebrtc | **Hard:** downloads a prebuilt libwebrtc zip at build time (`webrtc-a6e4448`: 109 MB on Windows, 148 MB on Linux x64, 259 MB on macOS arm64). Needs clang 21 or later on Linux with its hermetic libc++, plus glib and libjpeg-turbo headers ([README › Building](https://github.com/livekit/rust-sdks#building)). Offline builds (Flathub, the Nix sandbox) need `LK_CUSTOM_WEBRTC` | Large (+15 to 25 MB, estimated) | Gives v2 almost for free through the `livekit` crate. v1 is possible through its `PeerConnection` API. Expensive for an app whose pitch is low memory and fast start |
| GStreamer `webrtcbin` | Mature | LGPL libraries | System GStreamer on all three OSes | Large | Not a good fit: a heavy runtime dependency on macOS and Windows |

### 2.2 Audio I/O

- **[cpal](https://github.com/RustAudio/cpal) 0.18** (Apache-2.0, very widely used).
  - Hosts: CoreAudio, WASAPI, ALSA, and since 0.17 also **PipeWire** and **PulseAudio**
    behind features. The default priority is PipeWire, then PulseAudio, then ALSA.
  - ALSA is always linked.
  - Reports device loss (`DeviceNotAvailable`) and xruns. WASAPI reports default-device changes.
  - **Linux:** enable `pulseaudio`. It works on PipeWire systems through `pipewire-pulse`,
    and inside Flatpak through the PulseAudio socket Matty's manifest already grants.
    Keep ALSA as the fallback. Direct PipeWire in Flatpak needs extra filesystem access, so
    skip it. Build dependencies: `libasound2-dev` and `libpulse-dev`.
  - **macOS:** CoreAudio. The voice-processing I/O unit (Apple's built-in echo
    cancellation) is not exposed by cpal, so use sonora instead.
  - **Windows:** WASAPI, shared mode.
- Matty has no audio-output dependency today (`matty-notify::sound` uses NSSound and the
  system's sound themes). cpal would be the first.

### 2.3 Opus

- **`opus` 0.4** (MIT/Apache) over `opusic-sys`: builds the bundled libopus (BSD-3) with
  **cmake and a C compiler**. Mature. **Recommended.** It gives encode, decode, in-band FEC,
  PLC (decode with no input) and DTX.
- `audiopus` (ISC) is unmaintained since 2021.
- Pure Rust: `opus-rs` (restsend, BSD-3) does encode and decode but is young. `opus-decoder`
  (MIT/Apache) only decodes. They are worth revisiting to drop cmake later, but not for the
  first cut.

### 2.4 Echo cancellation, noise suppression, gain control

- **[sonora](https://github.com/dignifiedquire/sonora) 0.3** (BSD-3): a pure-Rust port of
  WebRTC's audio processing module (M145, plus fixes up to M156): AEC3, NS, AGC2 with an RNN
  VAD, and a high-pass filter. About 1.8M downloads in 90 days, and it has cpal examples.
  **Recommended:** no C++ and no build-time downloads.
- [`webrtc-audio-processing`](https://github.com/tonarino/webrtc-audio-processing) 2.1
  (tonarino): bindings to the C++ module. The license shows as non-standard on crates.io,
  so it needs a cargo-deny clarification. It builds through meson or a system library.
  Keep it as a fallback.
- `aec3` 0.5 (MIT OR BSD-3): another AEC3 port, less used.
- **`nnnoiseless`** 0.5 (BSD-3): RNNoise in Rust, for "strong noise suppression" as an
  option. Sonora's NS is enough to start.
- **AEC needs the playback signal as a reference, and the delay between playback and
  capture.** Feed the mixed output into sonora's render path, and use cpal's stream
  timestamps to estimate the delay. This part takes the most tuning in P1.

### 2.5 Glue

- `rtrb` (MIT/Apache): lock-free SPSC ring buffers between cpal's real-time callbacks and
  the audio worker.
- `rubato` (MIT): resampling when a device won't do 48 kHz.
- `rmp-serde` (MIT): the msgpack envelope.
- `flate2` (MIT/Apache, probably already in the dependency tree): zlib for SDP.

### 2.6 Recommendation

**For v1 (P0 to P2): str0m + cpal (PulseAudio and ALSA on Linux) + opus + sonora.**

- All of it is permissive and passes `deny.toml` without changes. The one exception is
  `webrtc-audio-processing`'s license string, which only matters if we fall back to it.
- No downloads at build time, so Flathub and Nix keep working.
- The binary stays small, and the sans-IO core fits PLAN §6.2: one tokio runtime, and the
  UI receiving small events.
- **The price is that Matty owns four things libwebrtc would otherwise give it:**
  - a small adaptive jitter buffer;
  - PLC and FEC handling, which Opus does when asked;
  - mixing;
  - tuning the echo-cancellation delay.
  For audio only that is bounded work, and well understood.

**For v2, decide after a two-week spike in P3:**

- **Option (a):** LiveKit's signalling over str0m. `livekit-protocol` (Apache-2.0) supplies
  the protobufs. For audio only, the work is: join, publish one microphone track, subscribe
  to audio tracks, follow `SpeakersChanged`, `ParticipantUpdate` and track mute, and handle
  leave and resume.
- **Option (b):** the `livekit` crate behind a `calls-livekit` cargo feature, accepting its
  build and size cost.

Keep (a) if the spike shows audio-only LiveKit is under about 3 weeks of work.

---

## 3. Matty-specific design

### 3.1 Where the pieces live

```
matty-api    + plugin REST: calls_version, calls_config, calls_channels, turn_credentials,
               dismiss_notification, livekit_token (typed models, no logic)
             + WsConnection::send_binary (msgpack) and a "dedicated" connect for the call socket
             + decode custom_com.mattermost.calls_* into typed WsEvent::Calls(..)
matty-sync   + CallsState per account: active calls per channel (from /channels and events),
               incoming-ring decisions, emits change sets (CallsChanged{channel}, Ringing{..})
             + handles call_start/end, user_joined/left, dismissed (cheap, always on)
matty-calls  NEW, no GPUI, desktop only (cfg(not(target_family = "wasm")))
             session/   transport trait { join, leave, set_muted, events } with
                        v1::RtcdTransport (str0m) and later v2::LiveKitTransport
             signal/    v1 envelope (msgpack + zlib), DC codec, offer/answer state machine
             media/     RTP <-> Opus, jitter buffer, mixer, audio-level extension
             audio/     AudioBackend trait; CpalBackend; FakeBackend for tests; sonora APM
             devices/   enumerate, pick, hot-plug policy
matty-notify + incoming-call notification with actions (Join / Ignore), looping ringtone
matty-app    call bar, call card on custom_calls posts, header call indicator,
             incoming-call card, Settings › Calls, actions, i18n strings
```

**Threads.**
- **Main thread:** GPUI only. It sees snapshots such as `CallView {channel, started_at,
  participants: [{user, muted, speaking, hand}], self_muted, state}`. Speaking updates are
  merged before they reach the UI, so it gets at most one update per 100 to 150 ms.
- **Network runtime** (the existing tokio thread, PLAN §6.2): one task per call. It owns the
  call WebSocket, the str0m `Rtc`, the UDP and TCP sockets, and the timers. str0m is fed
  from `select!` over socket reads, signalling messages, encoded frames from the audio
  worker, and str0m's own timeout.
- **Audio worker:** one OS thread, started only during a call (or while a Settings meter or
  ringtone is running). Every 10 ms it takes capture frames, runs sonora, encodes Opus every
  20 ms, decodes and mixes the remote streams, feeds the render reference back to sonora,
  and fills the output ring.
- **cpal's callback threads:** copy to and from the ring buffers only. No allocation and no locks.

**Connections and auth.**
- All HTTP and WebSocket traffic goes through `matty-api::Client`: the same token from the
  keychain, the same rustls and platform verifier, the same proxy settings, and the same log
  redaction.
- **A dedicated call WebSocket, as the official clients use,** rather than the main sync
  socket:
  - The call session is tied to a connection id. Matty's main socket reconnects and resumes
    on its own schedule.
  - The call socket is the only one that needs binary frames.
  - It exists only during a call.
  - The call socket ignores everything except Calls events for its own `connID`.
  - Channel-wide events still reach `matty-sync` through the main socket.
- Media goes from the client straight to the SFU (or TURN) through UDP and TCP sockets in
  `matty-calls`. That is the only new kind of network traffic. PLAN has no
  "network only through `matty-api`" rule in so many words, but keeping auth and HTTP there
  keeps the spirit. **Question for the maintainer:** should the media sockets live in
  `matty-api` instead?

**State and the store.**
- Call state is in memory only: it is ephemeral and server-owned. Following "server truth
  wins", Matty never guesses who is in a call.
- After a full resync (connection id changed), refetch `/channels?mobilev2=true`.

**One call at a time, app-wide, across servers,** as in the official app. Joining a second
call asks first: "Leave the call in #x and join this one?", with the action named on the
button (PLAN §4.5).

### 3.2 UI

**User direction (from the requester):** the active-call UI goes in the **bottom-left
corner, docked in the sidebar directly above the account and Settings row** (the footer in
`docs/specs/sidebar-places-and-switching.md` §5). It takes height from the channel list,
which shrinks; it does not cover it. It needs an easy mute toggle, a participants button
with the count on it, a line showing who is talking, and audio settings.

#### 3.2.1 The call bar (docked in the sidebar)

```
│ ▾ Direct msgs     │   ← channel list scrolls in the remaining height
│   ● Ana           │
├───────────────────┤   hairline
│ (Ana) Ana talking │   row 1: speaker line, or "# design · 12:04" when nobody talks
│ # design · 12:04  │   row 2: call channel (link) · elapsed time
│ [🎙] [👥 4] [⋯] [⎋]│   row 3: Mute toggle · Participants (count) · More · Leave
├───────────────────┤
│ (me) ● 🔔 ? ⚙     │   footer: account + Settings (unchanged)
```

- **Height is fixed** (three 24 to 28 px rows plus padding, about 96 px at default text
  size) while the user is connecting, connected or reconnecting. It shows up once and stays
  the same height, so nothing jumps (DESIGN.md: no layout shift). Connecting and
  reconnecting show "Connecting…" or "Reconnecting…" in row 1.
- **Speaker line (row 1).**
  - The current speaker's 20 px avatar with a speaking ring, and "{name}". With several
    speakers: "{name} and 2 others".
  - It updates from `user_voice_on/off` (v1) or active speakers (v2), batched to at most one
    render every 150 ms.
  - Nobody speaking: row 1 shows the call title or the DM partner's name, and nothing
    animates.
  - The ring is a static outline (`primary`), not a pulse. A pulse would mean animation for
    the whole call, and DESIGN.md's reduced-motion rules apply either way.
- **Row 2:** the call's channel, as a link that opens the channel in the focused pane, then
  `·` and the elapsed time in tabular figures. The time updates once a second only while the
  bar is visible, through the existing timer utilities (`rt.rs`). When the window is hidden
  or occluded, nothing ticks.
- **Row 3:**
  - **Mute toggle:** the main button and the first in tab order. Icon `Mic` or `MicOff`,
    with `destructive` tint when muted, as in Mattermost's widget.
    - Tooltip: "Mute (⌘⇧Space)" or "Unmute (⌘⇧Space)".
    - Accessible name "Microphone", announced as pressed when muted, and a polite live
      announcement "Microphone muted" or "Microphone on" (see §3.3).
    - Disabled with "No microphone" when there is no input device or no permission. The
      button then opens the help described in §3.7.
  - **Participants:** a `Users` icon plus the count (for example "4").
    - Opens a gpuicn Popover anchored to the bar, opening upward.
    - Each row: avatar, name (you are marked "(you)"), a speaking ring, a mic-off icon when
      muted, a raised-hand icon. Host first, then by join time.
    - The rows are a list with arrow-key navigation, and Escape closes the popover.
    - Its opening button closes it on a second click, the convention for dropdowns.
  - **More (`⋯`):** a gpuicn Menu.
    - Input device ▸ (System default, then devices, with a check on the current one).
    - Output device ▸.
    - Noise suppression (checkbox).
    - An **input level meter** row that runs only while the menu is open.
    - "Audio settings…", which opens Settings › Calls.
    - Later: Raise hand, Copy call link.
  - **Leave:** a `PhoneOff` icon button in `destructive`.
    - Leaves in one click, as Mattermost does. Leaving loses nothing: the user can rejoin
      from the post or the header.
    - "End call for everyone" (host only, later) goes in the More menu behind an
      AlertDialog that names the action (PLAN §4.5).
    - In a DM the official label is "Cancel call" while the call is still ringing. Matty
      should match.
- **Width:** the bar fills the sidebar width.
  - At the 200 px minimum, row 3's buttons stay 28 px wide and the participants count stays
    visible.
  - Row 1 and row 2 truncate with an ellipsis. Their full text is in a tooltip and the
    accessible name.

#### 3.2.2 Collapsed sidebar, narrow window, peek, split view, other windows

- **Sidebar hidden (⌘⇧D)** or **narrow-window drawer** (`sidebar_drawer_open`):
  - The bar can't sit in the sidebar, so a **call pill** goes in the first pane's header,
    after Back and Forward. The pill has a mic toggle, the speaking avatar (or a phone
    icon), and the participant count.
  - Pane headers have a fixed height, so the pill causes no layout shift.
  - Clicking the pill body opens a Popover holding the full bar.
  - In compact mode (DESIGN.md "Compact conversation": one header line), the pill shrinks
    to the mic toggle plus a count, and the rest moves into the header's **More** menu.
- **Edge peek:** the peeked sidebar shows the docked bar as usual. The header pill hides
  while the peek is showing, so the controls never appear twice.
- **Drawer open:** the bar is at the bottom of the drawer, above the footer, as in the
  docked sidebar.
- **Split view (M3):** the call belongs to the app, not to a pane.
  - The bar stays in the sidebar whatever the split.
  - The channel link opens in the focused pane.
  - The header pill, when needed, goes only in the first pane's header.
- **Pop-out channel and thread windows** have no sidebar, so they get no bar. The mute
  shortcut still works in them (bound app-wide, see §3.4).
- **Several servers:** the sidebar shows one server at a time, but the bar belongs to the
  app and stays on every server. When the call is on a different server, row 2 starts with
  that server's 16 px tile, and the channel link switches server first.

#### 3.2.3 Compared with stock Mattermost

- **Web app:** the call widget is a `position: fixed` card **floating over the bottom-left
  corner** (12 px from the left and bottom), on top of the channel sidebar. Its participants
  list opens upward, 280 px wide
  ([`call_widget/component.tsx`](https://github.com/mattermost/mattermost-plugin-calls/blob/main/webapp/src/components/call_widget/component.tsx)
  `genStyle`).
  - It shows the speaker's avatar and name, the channel name (hidden in DMs), and the
    elapsed time.
  - Buttons: participants (hidden in DMs), mute (with the shortcut in its tooltip),
    screen share, a more menu, and leave.
  - In a DM, "Leave call" reads "Cancel call" while the call is still ringing.
- **Desktop app:** the same widget, but in its own **frameless, transparent, always-on-top
  window**, first placed at the main window's bottom left plus 12 px
  ([`callsWidgetWindow.ts`](https://github.com/mattermost/desktop/blob/master/src/app/callsWidgetWindow.ts)).
- **Matty's choice differs on purpose:** it docks inside the sidebar, never covers channels,
  and costs no extra window. It also adds a header pill for when the sidebar is hidden.
- **Keep from Mattermost:** the order of the controls, the speaker line, the participants
  popover opening upward, the mute shortcut, and the "Cancel call" wording.
- An always-on-top mini window (Mattermost desktop's model) could come later, for calls
  while Matty is in the background.

#### 3.2.4 Other surfaces

- **Call card on `custom_calls` posts** (§1.7):
  - A Join button. When the user is already in the call: "In call" plus Leave.
  - If another call is active, Join first asks to leave it (§3.1).
- **Channel header:**
  - When the channel has an active call: a "Call · 3" chip with faces, which joins when clicked.
  - When it doesn't: a **Start call** phone button in DMs and GMs, and in channels when
    `GroupCallsAllowed` and calls are enabled there.
  - Hidden when the plugin is missing, or Calls is disabled for the channel.
  - The header's More menu has the same items in compact mode.
- **Sidebar rows:** a small phone glyph after the name of a channel or DM that has an active
  call (the official webapp shows one too). It is an icon, not a coloured dot, because Matty
  doesn't use dots for state.
- **Incoming call (DM or GM):**
  - An **incoming-call card** at the top of the main window's content (a gpuicn toast-like
    surface, not a modal): caller avatar, "{name} is calling you" (GM: "{name} is calling
    {group}"), then **Join** (primary) and **Ignore**.
  - At the same time: an OS notification with Join and Ignore actions where the platform
    supports them (matty-notify already does actions on freedesktop; macOS and Windows need
    actions added), plus the **ringtone**.
  - Focus is not moved, but the card is announced (§3.3).
  - Join behaves as Join. Ignore calls `dismiss-notification`. Both stop the ring.
  - It also stops on `call_end`, on a dismissal from another device, when the user joins
    elsewhere, or after 30 s.
- **Ringtone:**
  - Matty must **ship its own, permissively licensed ringtone(s)**. Mattermost's ringtone
    files are under the plugin's or webapp's licenses, so don't copy them. Map Mattermost's
    names (Dynamic, Calm, Urgent, Cheerful) to Matty's sounds, as `matty-notify::sound`
    already does for message sounds.
  - Play through the cpal output, looping, only while ringing. Honour
    `calls_desktop_sound` and DND.
- **Settings › Calls:**
  - Microphone and Speaker pickers ("System default" first).
  - An input level meter and a "Play test sound" button. Both run only while the page is visible.
  - Noise suppression, and echo cancellation on by default (for experts).
  - "Ring for incoming calls" and the ringtone with a preview, both written back to
    `notify_props` so they match the official clients.
  - "Start calls muted", on by default.
  - The pickers enumerate devices when the page opens and when the user opens a picker.
    There is no polling.
- **Command palette:** Start call, Join call in this channel, Mute or unmute, Leave call,
  Show participants, Audio settings.

#### 3.2.5 Web build

- The web build (`crates/matty-web`, `docs/web.md`) gets no calls in this plan:
  `matty-calls` is not compiled for wasm.
- It shows the call card and the header state, with "Open in Mattermost" (a permalink) in
  place of Join.
- A browser build could use the browser's own WebRTC through `web-sys` later. The CORS and
  CSP effect of v1 would be small, because media isn't fetched.

### 3.3 Accessibility

- Every control has a name and a state. `scripts/check-accessible-names.py` covers the new views.
- **Live announcements** (polite):
  - "Microphone muted" and "Microphone on";
  - "{name} joined the call" and "{name} left the call", merged in large calls;
  - "Reconnecting to the call" and "Call ended";
  - and an assertive "{name} is calling you" for the incoming card.
  - Speaking changes are **not** announced, which would be noisy. The participants list
    exposes "speaking" as part of each row's description.
- **Speaking is not shown by colour alone:** a ring plus a "speaking" label in the
  accessible description. Under reduced motion nothing changes, because the ring is
  already static.
- Everything works from the keyboard (§3.4). The incoming card's buttons are in the tab
  order, and Escape on the card means Ignore.
- Text scale: the bar's row heights follow the text size, and DESIGN.md's layout code
  reserves the bar's height.

### 3.4 Keyboard

Rows go in `actions::bindings()` (AGENTS.md: "A shortcut is a row in `actions::bindings()`
and nowhere else"), and so show up in the shortcut sheet.

| Action | macOS | Windows / Linux | Note |
| --- | --- | --- | --- |
| Join or start call in this channel | ⌘⌥S | Ctrl+Alt+S | Mattermost's `JOIN_CALL` ([`shortcuts.ts`](https://github.com/mattermost/mattermost-plugin-calls/blob/main/webapp/src/shortcuts.ts)) |
| Mute or unmute | ⌘⇧Space | Ctrl+Shift+Space | Mattermost's widget binding. **Bound app-wide while in a call**, including the composer and pop-outs |
| Leave call | (palette, or the button) | | Mattermost uses ⌘⇧L, but in Matty ⌘⇧L is Focus composer (PLAN §4.4). Don't take it |
| Show participants | (button or palette) | | Mattermost uses ⌘⇧P and Alt+P, but in Matty ⌘⇧P is the Command palette |
| Answer or ignore the incoming call | Enter / Escape on the card | | When the card has focus |

- As AGENTS.md asks, test them the way they are used: real key presses with focus where the
  user has it. Extend `tests/keymap_reach.rs`.
- Run the five-minute walk in `docs/journeys/first-minutes.md` with a call active.

### 3.5 Cost while idle (PLAN §9, DESIGN.md)

- **No call:** no audio thread, no cpal streams, no UDP sockets, no call WebSocket, no
  timers. What runs:
  - typed decoding of a handful of `custom_com.mattermost.calls_*` events in sync;
  - one `GET /version` and `GET /config` per connection (cached with the capabilities);
  - one `GET /channels?mobilev2=true` per connection and per full resync.
  - Nothing at all when the plugin is missing.
- **In a call:**
  - The audio worker wakes every 10 ms. That is inherent to real-time audio.
  - The UI receives batched snapshots (speaking at most about 7 per second, the elapsed
    time once a second while visible).
  - Budget target: under 3 % of one core on a recent laptop for a 5-person call, measured
    with `scripts/perf-run`.
- **The ringtone, meters and test sound** run only while they are visible or audible.

### 3.6 Privacy and security

Matty has no PRIVACY.md. These points go in PLAN §6.6 and the README:

- **New network peers.**
  - The SFU: the Mattermost host on port 8443, or an rtcd host, or the LiveKit URL in v2
    (possibly a different host, set by the admin).
  - Whatever STUN and TURN servers the server's Calls config lists. **By default that is
    Mattermost Inc.'s public STUN server** (`stun.global.calls.mattermost.com`), which sees
    the user's public IP.
  - Matty only contacts these while the user is joining or in a call, never when idle.
  - Document this.
  - **Question for the maintainer:** should Matty offer a "don't use third-party STUN"
    setting? The SFU publishes host candidates and `ICEHostOverride`, so STUN is often
    unnecessary.
- **Microphone:**
  - Opened only from join (or the Settings meter) until leave.
  - Closed immediately when the user leaves, or the call ends or fails.
  - Start muted by default, but the device is open while muted, so the speaking-detection
    UI and macOS's microphone indicator are honest about it.
  - An OS indicator (macOS orange dot, the Windows tray) is expected.
- **Logs:**
  - No SDP bodies at info level: they carry IPs and ICE credentials.
  - Never log the TURN credentials, the LiveKit JWT or the session token. Extend the
    existing redaction.
  - Use str0m's `pii` feature in release builds.
- **Hostile input:**
  - Cap inflated SDP size (as the server does).
  - Ignore Calls events whose `connID` isn't the call socket's.
  - Treat everything in the call state (names, titles) as untrusted text.
- **TLS:** HTTP and WebSocket through the existing rustls stack. Media through DTLS-SRTP
  (str0m checks the fingerprint from the SDP).
- **Session expiry** mid-call: the server drops the session. Matty shows "Your session
  expired, sign in again" through the existing path.

### 3.7 Platform permissions and packaging

- **macOS:**
  - Add **`NSMicrophoneUsageDescription`** to `packaging/macos/Info.plist.in`. Without it,
    the process is killed on first microphone access.
  - Release builds are signed with `--options runtime` (`scripts/macos-bundle`), so they
    also need an entitlements file with **`com.apple.security.device.audio-input`**, passed
    to `codesign --entitlements`.
  - Ad-hoc dev builds get a TCC prompt per bundle id. The dev and release ids are already
    separate.
  - When access is denied: the mute button shows "No microphone access" and links to
    `x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone`.
- **Windows:**
  - No manifest change is needed for Win32 microphone access, but **Settings › Privacy ›
    Microphone › "Let desktop apps access your microphone"** can block it, and capture then
    fails or is silent.
  - Detect that and link to `ms-settings:privacy-microphone`.
  - Check whether the client's UDP sockets trigger a Windows Firewall prompt. Binding
    ephemeral ports and sending first normally doesn't. Check it on the self-hosted runner.
  - The WiX installer (`packaging/windows/matty.wxs`) doesn't change.
- **Linux:**
  - **Flatpak:** `packaging/linux/flatpak/dev.arya.matty.yml` already has
    `--socket=pulseaudio`, which covers capture and playback. **No new permission.**
    (Screen sharing later goes through the ScreenCast portal.)
  - **deb, rpm and tarball:** runtime dependencies on `libasound2` and `libpulse0`.
  - **Nix:** add `alsa-lib` and `libpulseaudio` to `nix/package.nix` `buildInputs`.
  - **CI and dev setup:** `libasound2-dev`, `libpulse-dev` and `cmake` (for libopus).
- **Size:** about +2 to 4 MB with the recommended stack (estimate, measure in P0), against
  +15 to 25 MB with libwebrtc.

### 3.8 Testing

Follow PLAN §11 and the repo's habits:
- recorded fixtures (`scripts/record-fixtures.py`);
- live tests against `scripts/dev-server`;
- unit tests without a window.

1. **Protocol unit tests** (`matty-calls`, `matty-api`):
   - envelope round trips (msgpack and zlib, the 8 KB limit);
   - DataChannel codec;
   - decoding every Calls event from **recorded fixtures** captured from the dev server
     while the official webapp is in a call;
   - the offer/answer state machine, including a server offer arriving while one is in
     flight (the server is impolite, Matty must be polite).
2. **Engine tests with no network and simulated time:**
   - a **fake SFU built from str0m** in the same test, exchanging datagrams in memory;
   - checks: ICE, DTLS, SRTP, the audio-level extension present, server-driven
     renegotiation adding a remote track, mute stopping RTP, reconnect.
   - Sans-IO makes these deterministic.
3. **Audio pipeline tests** with `FakeBackend`:
   - a WAV in gives the expected Opus packets out;
   - decode, jitter, loss and PLC with scripted loss and reordering;
   - AEC with a synthetic echo path: check the echo return loss enhancement (ERLE) against
     a threshold.
   - No real devices, so CI can run them on every platform.
4. **Sync tests:** call state from `/channels` plus events, the ringing rules (DM, GM,
   owner, dismissed, already in the call, DND, 30 s timeout), and resync.
5. **Live tests** (opt-in, as today) against `scripts/dev-server` with Calls set up:
   - Matty joins a DM call that a headless Chromium running the official webapp is already in.
   - Chromium uses `--use-fake-device-for-media-stream --use-file-for-fake-audio-capture=tone.wav`.
   - Assert: both see each other in the participant state, `user_voice_on` fires for both,
     Matty receives non-silent audio, and mute and leave propagate.
   - Running the AGPL `lt` client as a separate test tool would also be fine, since nothing
     is linked, but Chromium needs no extra code.
6. **UI tests:**
   - call bar layout at 200 px and 400 px sidebar widths, collapsed (pill), drawer, peek;
   - keymap reach for the new rows;
   - accessible names;
   - before and after screenshots per AGENTS.md.

**The dev server** (`docker/compose.yml`):
- The `mattermost-enterprise-edition:10.5` image bundles Calls **1.9.2**.
- Calls needs the SFU port published and a host override, and an unlicensed server allows
  DM calls only. Proposed additions:

```yaml
    ports:
      - "${MATTY_MM_PORT:-8065}:8065"
      - "${MATTY_CALLS_PORT:-8443}:8443/udp"
      - "${MATTY_CALLS_PORT:-8443}:8443/tcp"
    environment:
      # Calls (plugin config overrides use the MM_CALLS_ prefix, server/environment.go)
      MM_CALLS_ICE_HOST_OVERRIDE: 127.0.0.1
      MM_CALLS_ICE_SERVERS_CONFIGS: "[]"        # no third-party STUN in tests
      MM_CALLS_DEFAULT_ENABLED: "true"          # calls for everyone, not test mode
      MM_CALLS_ENABLE_RINGING: "true"
      MM_CALLS_GROUP_CALLS_ALLOWED: "true"      # group calls without a license (dev only)
```

  - `scripts/dev-server` can also run `mmctl --local plugin enable com.mattermost.calls`.
  - Run the matrix on `MATTY_MM_VERSION=10.11`, `12.2`, and a v2 setup (12.x plus the v2
    plugin plus LiveKit) once P3 starts.
  - Check the exact environment variable names against
    [`environment.go`](https://github.com/mattermost/mattermost-plugin-calls/blob/main/server/environment.go)
    in P0.

---

## 4. Phased plan

Estimates are for one experienced Rust developer, in person-weeks, including tests and
review rounds.

| Phase | Scope | Exit criteria | Effort |
| --- | --- | --- | --- |
| **P0 spike** | A `spikes/calls` test binary (outside the app): sign in with a PAT, then join, speak, hear and leave a **v1 DM call** on the dev server. Uses str0m, cpal, opus, the msgpack/zlib signalling and the audio-level extension. No echo cancellation (headphones). Capture SDP and events from the official webapp as fixtures. Measure binary size and CPU | A two-way call with the official webapp on Linux plus macOS or Windows; the speaking indicator lights up in the webapp; written notes in `docs/spikes/` | **2 to 3 wk** |
| **P1 in-app calls** | The `matty-calls` crate; matty-api additions; matty-sync call state; call bar (docked, pill, popover); call card on posts; header chip and Start call; participants and speaking; mute and leave; reconnect; sonora echo cancellation and noise suppression; macOS plist and entitlement; Linux dependencies; dev-server Calls setup; live test | Daily-usable DM and group calls on all three OSes with speakers (no headphones), and no regressions in the idle performance budget | **4 to 6 wk** |
| **P2 ringing and settings** | Incoming-call card, OS notification with actions, ringtone(s) and preferences (`calls_*` notify props), DND; Settings › Calls (devices, meter, test sound, noise suppression); device hot-plug and default-device following; permission-denied help; raise hand (small) | Ringing matches the official clients' rules; switching devices mid-call works; recovers when a device is unplugged | **2 to 4 wk** |
| **P3 v2 (LiveKit)** | Spike: audio-only LiveKit over str0m (`livekit-protocol`), against the `livekit` crate; then implement the chosen transport behind the trait; pick the transport from the plugin version | Same features on a 12.x server with the v2 plugin | **3 to 6 wk** |
| P4 screen-share viewing | Receive VP8/AV1 (v1) or LiveKit video; decoders (libvpx BSD / dav1d BSD-2 via Rust bindings), render in a GPUI view or pop-out | Watch a share | 3 to 5 wk |
| P5 screen sharing | Per-OS capture (ScreenCaptureKit, PipeWire ScreenCast portal, Windows Graphics Capture) plus encoders, simulcast | Share a screen | 6+ wk |

### Risks

1. **The protocol is moving.**
   - v2 (LiveKit) shipped weeks ago and isn't bundled yet, but it probably will be.
     Supporting both doubles the transport work.
   - v1 internals (DataChannel signalling and locks) still change between minor versions.
   - Mitigation: the transport trait, fixtures per plugin version, and a live-test matrix.
2. **Audio quality** is where native clients fail: echo, clock drift between devices,
   Bluetooth headsets dropping to the HFP profile when the microphone opens, macOS
   aggregate devices. Mitigation: sonora, a real jitter buffer, and testing early with
   speakers instead of headphones (P1 exit criterion).
3. **Networks:** str0m has no TURN client. If UDP 8443 is blocked, users need ICE-TCP to
   8443 or TURN (`turn-client-proto`). Test both in P1.
4. **AGPL contamination:** plugin, rtcd and calls-common are AGPL. Use the Apache-2.0
   mobile code and wire captures as references only, and note the rule in the crate docs.
5. **Limited reach on unlicensed servers:** DM-only calls without a license can disappoint
   Team Edition users. Gate the UI on `GroupCallsAllowed` so nothing offers group calls
   that fail.
6. **Maintenance:** about 10 to 15k lines of real-time code in a chat client whose plan
   says "not planned". It needs an owner.
7. **Packaging:** cmake for libopus; ALSA and PulseAudio development headers on Linux CI;
   the macOS entitlement; possibly a Windows firewall prompt. The Flathub build-from-source
   manifest needs the libopus sources vendored, which `opusic-sys` bundles.
8. **The web build** can't do calls in this plan.

### Open questions for the maintainer

1. Is Calls wanted now, given PLAN §3? If so, before or after 1.0 final? Should PLAN §3 be updated?
2. Is v1 first (what every bundled server runs today), then v2, the right order? Or should
   it wait for v2 to be bundled and target LiveKit only?
3. Which stack: the pure-Rust str0m stack, or libwebrtc through LiveKit's crates, which is
   simpler for v2 but means a large prebuilt download at build time?
4. Can a new `matty-calls` crate own the UDP and TCP media sockets, or should they live in `matty-api`?
5. Third-party STUN: follow the server's config silently, document it, or add a setting?
6. Does the requested bottom-left docked call bar, with the header pill when the sidebar is
   hidden, need new gpuicn components? Possible ones: a level meter, and a compact
   icon-plus-count toggle (AGENTS.md: reusable UI comes from gpuicn).
7. Shortcuts: is it fine to take ⌘⇧Space app-wide during calls, and to drop Mattermost's
   ⌘⇧L and ⌘⇧P call bindings because Matty already uses those keys?
8. Ringtones: commission or choose CC0 sounds?

---

## P0 findings (2026-12-15, spike `spikes/calls-p0`, branch `spike/calls-p0`)

Measured against the dev server (Mattermost 10.5 with Calls **1.9.2**, the bundled version,
and **1.11.7** installed for comparison; Linux x86-64), with the official webapp in headless
Chromium (Playwright 1.63, Chromium 153) as the other participant. Two implementations, both
working end to end:

- **LiveKit's `libwebrtc` crate** on branch `spike/calls-p0`: the main spike, the chosen stack.
- **str0m + opus** on branch `spike/calls-p0-str0m`: frozen for comparison.

### Verdict

- **Calls v1 from a native Rust client works on both stacks.** Both joined the DM call,
  exchanged audio both ways, lit the speaking indicator, muted, unmuted and left.
- **libwebrtc needed one workaround**, for a role-flip bug in libwebrtc m150 that pion in
  Calls < 1.11.6 doesn't tolerate (details below). With it, every run stayed connected.
- **Licensing needs a decision:** the prebuilt libwebrtc statically links FFmpeg (LGPL-2.1).
- **Recommendation:** go ahead with libwebrtc for P1. Settle the FFmpeg question first, and
  keep the role workaround until LiveKit's pin carries the upstream fix. str0m stays the
  fallback.

### str0m vs libwebrtc, measured

| | LiveKit `libwebrtc` 0.5 / webrtc-sys 0.4 (m150) | str0m 0.26 + opus 0.4 |
| --- | --- | --- |
| Join to peer connected (ICE + DTLS), localhost | 53 to 76 ms | 107 to 140 ms |
| Peer connection factory start | 35 to 59 ms | n/a |
| Receive | 10 ms frames from a `NativeAudioStream`; libwebrtc's jitter buffer, PLC and mixing; clean (440 Hz, RMS -18.1 dBFS, 2154 frames in 21.5 s) | raw Opus frames; Matty must add the jitter buffer, PLC and mixing; ~1 to 10% of frames undecodable (padding-only packets forwarded by the SFU) |
| Send | `NativeAudioSource`, 10 ms frames; libwebrtc fills the RFC 6464 level | encode Opus and compute the RFC 6464 level in the client |
| Speaking indicator (`user_voice_on` after unmute) | 0.3 s | 1.0 s |
| Browser received our audio | 860 of 860 unmuted packets, 662 Hz | 799 of 800 packets, 662 Hz |
| Renegotiation | needs the ICE role workaround on Calls < 1.11.6 | fine (str0m sets its role only before DTLS starts) |
| Real devices and audio processing | built in: platform audio device module, AEC/NS/AGC (not run in P0) | cpal plus sonora, to integrate and tune |
| Build | clang 21 plus glib/libjpeg-turbo headers; downloads an 85 MB `libwebrtc.a` (726 MB unpacked); cold debug build 2 min 39 s; release 2 min 51 s, peak RSS 553 MB | pure Rust plus cmake for libopus; no downloads |
| Release binary | 29.9 MB (22.6 MB stripped); §2.1's "+15 to 25 MB" holds | not measured |
| Licensing | all crates permissive, but the prebuilt carries FFmpeg (LGPL-2.1) | all permissive |
| Offline/Flathub/Nix | needs `LK_CUSTOM_WEBRTC` (a self-built libwebrtc) | builds offline |
| Path to v2 (LiveKit) | the `livekit` crate on the same libwebrtc | write LiveKit's signalling over str0m |

### The libwebrtc ICE role bug (root cause and fix)

Symptom: ~5 s into a call, libwebrtc's ICE pair turned "Unwritable after 5 ping failures";
ICE went Disconnected and libwebrtc stopped sending. Some runs recovered ~3 s later, some
never did. Found with STUN captures in the Mattermost container's network namespace
(tcpdump in a sidecar container), decoded per session by USERNAME, comparing the spike with
Chromium.

1. The client offers first, so it is ICE controlling and pion is controlled.
2. The SFU's renegotiation offer (adding the other participant's track) is answered by the
   client. **libwebrtc m150 turns controlled when it applies that answer**:
   `JsepTransportController::SetLocalDescription_n` re-derives the role from the
   description type whenever the current role is still controlling. RFC 8445 §6.1.1 keeps
   the role fixed. Upstream WebRTC main has since fixed it (`ice_role_initialized_`; only an
   ICE restart re-determines it). LiveKit's `m150_release` and Chromium 153 still flip:
   Chromium flips the same way when the SFU renegotiates its session.
3. **pion ice v4.0.3** (Calls 1.9.2) silently drops binding requests from a peer in the same
   role, instead of answering 487 or switching. So all of libwebrtc's checks go unanswered:
   1 response to 228 requests in one run.
4. Recovery depends on the random tie-breakers. pion's own checks (CONTROLLED, every 2 s)
   make libwebrtc switch back if its tie-breaker is larger; otherwise it answers 487, which
   pion ignores, forever.
5. **Calls 1.11.6+ ships a pion fork with a role-conflict fix** (`go.mod`:
   `github.com/bgardner8008/ice/v4 v4.2.0-role-conflict-fix-v4`). On 1.11.7 the SFU takes
   the controlling role when the client flips, and calls heal at once: 4 runs without the
   workaround, no disconnect. Mattermost met the same flip with Chrome. Chromium on a 1.9.2
   server also loses its connection in about half the runs.
6. **Workaround in the spike:** mark the server's offers `a=ice-lite` before applying them.
   libwebrtc's own rule (a full-ICE answerer facing an ICE-lite offerer is controlling)
   restores the role as the answer is applied, so nothing changes on the wire. Before it:
   4 of 6 runs on 1.9.2 lost ICE. After it: 3 of 3 runs on 1.9.2 (LAN address and bridge
   address both) and the run on 1.11.7 stayed connected the whole call, with every check
   answered.
7. **For P1:** keep the workaround, since Matty's floor (9.5) and the 10.5 ESR bundle
   affected Calls versions. Or use a libwebrtc with the upstream fix (a newer LiveKit pin,
   or the one-line change in a custom build), and keep a live test that renegotiates.

### FFmpeg in the prebuilt libwebrtc (needs the maintainer's decision)

- **What is linked:** LiveKit's prebuilt `webrtc-a6e4448` (`m150_release`) is built with
  `ffmpeg_branding="Chrome"`, `rtc_use_h264=true` and `rtc_use_h265=true`.
  - `libwebrtc.a` contains Chromium's FFmpeg: `libavcodec`/`libavutil` objects for H.264
    decoding.
  - libwebrtc's H.264 decoder references them, so they link into every binary, even
    audio-only ones: 1052 `av*`/`ff_*` symbols in the spike's release binary.
  - Chromium builds FFmpeg as LGPL-2.1-or-later. The artifact's `LICENSE.md` lists 27
    components, all permissive except FFmpeg.
  - The "Chrome" branding (proprietary codecs) may also raise H.264 patent questions,
    separate from copyright.
  - cargo-deny cannot see any of this: every crate in the tree passes `deny.toml`.
- **LGPL-2.1 §6 obligations when statically linked**, per shipped binary:
  - Let users relink with a modified FFmpeg. Matty's public MIT source plus
    `LK_CUSTOM_WEBRTC` is the route; say so in the release.
  - Provide the exact FFmpeg source used, alongside the binary or by a 3-year written offer.
  - Prominent notice plus the license text and copyright notices: ship `LICENSE.md`, and
    show it on a licenses page.
  - No terms forbidding modification or reverse engineering for that purpose (MIT doesn't).
  - Dynamic linking isn't possible with the single static prebuilt.
- **Alternative: a custom libwebrtc without H.264/H.265** (`rtc_use_h264=false`,
  `rtc_use_h265=false`), via `LK_CUSTOM_WEBRTC`.
  - Calls doesn't need H.264: voice is Opus and screen share is VP8 (AV1 optional).
  - Effort: LiveKit's `build_*.sh` scripts with changed gn args; a full WebRTC checkout
    (tens of GB); roughly an hour of build per platform.
  - CI builds or caches one artifact per OS and architecture, again at every LiveKit pin
    bump.
  - Flathub and Nix need such a self-built artifact anyway, because they can't download at
    build time.
- The user leans towards accepting the LGPL code with these obligations. This is the
  maintainer's decision.

### Protocol: confirmed

- The envelope is as §1.4 says: a call-only `/api/v4/websocket` with `Authorization: Bearer`,
  `hello` gives the connection id (the session id), `custom_com.mattermost.calls_join
  {channelID, av1Support, dcSignaling}`, then `custom_com.mattermost.calls_join` back with our
  `connID`. SDP as zlib JSON in `data.data` of a **msgpack binary frame** (named fields
  `seq`/`action`/`data`, `data.data` as msgpack `bin`) is accepted; ICE as a JSON string in a
  text frame. The client offers first, the server answers through `signal`, then sends its
  own offer through `signal` when another participant's track has to reach us.
- Every request gets a `{"status":"OK","seq_reply":n}` reply.
- **Speaking indicators are the SFU's**, from the RFC 6464 extension: `user_voice_on` for the
  spike arrived 0.3 s (libwebrtc) to 1.0 s (str0m) after unmuting, `user_voice_off` the moment
  it muted.
- SDP sizes: a 1.6 kB offer becomes ~800 bytes; libwebrtc's 4.9 kB answer (33 candidates)
  ~1.5 kB. Far under the 8 KB limit.
- Mute/unmute: `custom_…_mute`/`_unmute` (no data) → `user_muted`/`user_unmuted` for all.
- Leave: `custom_…_leave` → `user_left` within 10 ms. In 1.9.2 the DM call does **not** end
  when one side leaves; the browser stayed in it alone.
- Env var names are right: `MM_CALLS_` + the setting in upper snake case
  (`MM_CALLS_ICE_HOST_OVERRIDE`, `MM_CALLS_UDP_SERVER_PORT`, `MM_CALLS_TCP_SERVER_PORT`,
  `MM_CALLS_ICE_SERVERS_CONFIGS`, `MM_CALLS_DEFAULT_ENABLED`, `MM_CALLS_ENABLE_RINGING`);
  `MM_CALLS_GROUP_CALLS_ALLOWED` is read straight from the environment by the license check.
  `ICE_SERVERS_CONFIGS="[]"` shows as `"ICEServersConfigs":null` in `/config`.

### Protocol: corrections and surprises

1. **The SFU's voice detection fires on the level's variation, not its value.** rtcd's VAD
   keeps the last 50 levels (1 s of 20 ms packets) and turns voice on when their standard
   deviation exceeds 10 dB, off when it drops under 4 dB and at least 2 s after it turned on.
   A steady tone (or steady noise) never shows as speaking. Real speech varies plenty; test
   signals must be bursty (the spike's tone is 400 ms on, 300 ms off). Mute resets it at once.
2. **DataChannel message types are a msgpack `uint 8` (`0xcc NN`)**, not a bare byte: Ping is
   `cc 01`, Pong `cc 02` (the server answers every Ping). 1.9.2's rtcd knows 8 types (Ping, Pong, SDP, LossRate,
   RoundTripTime, Jitter, Lock, Unlock); **no MediaMap** in this version, so track ownership
   comes from the track id (`voice_<sessionID>_<random>`, in `a=msid`), as §1.4.8 says.
3. **The server reuses the client's m-line.** Its answer to a send/receive audio offer is
   `recvonly`; its renegotiation offer then turns that same m-line `sendrecv` with the other
   participant's `voice_…` track. One m-line does both directions in a DM; the remote track
   arrives on our own mid. A third participant would get a new m-line.
4. **The SFU advertises a loopback candidate too** (127.0.0.1, UDP and TCP, besides the host
   override), because rtcd includes loopback candidates.
5. **`ICEHostOverride=127.0.0.1` does not work for Chromium**: the browser never connects.
   The override must be a non-loopback address of the machine; `dev-server-calls` uses the
   default route's source address (all three clients work through Docker's hairpin NAT; the
   container's own bridge address avoids the NAT). The design's
   `MM_CALLS_ICE_HOST_OVERRIDE: 127.0.0.1` for `docker/compose.yml` needs changing (and for CI).
6. **Port 8443 is often taken** on a developer machine. `MM_CALLS_UDP_SERVER_PORT` /
   `MM_CALLS_TCP_SERVER_PORT` move the SFU, and the published port must equal it (the SFU
   advertises its own port; `MM_CALLS_ICE_HOST_PORT_OVERRIDE` exists as an alternative).
7. On join the server also sends a **`call_state` event** to the joining connection, with the
   whole call (sessions, mute state, host) as a JSON *string* in `data.call`.
8. The webapp's caller (1.9.2) started **unmuted** in a DM; the design's "start muted" is
   Matty's choice, not parity with the webapp.
9. `voice_on`/`voice_off` still exist as *client* message types in 1.9.2 (a legacy path); the
   SFU's events are what clients show.

### What Matty's crates need (unchanged from §3.1, confirmed)

- `matty-api`: `WsConnection` must send **binary msgpack frames** (it is text/JSON only), and
  open a **dedicated** connection with the bearer token for the call. Typed decoding of
  `custom_com.mattermost.calls_*`, including `call_state`'s JSON-in-a-string.
- Plugin REST: `/version`, `/config`, `/{channel_id}?mobilev2=true` and
  `/channels?mobilev2=true` returned what §1.3 says.
- Track-to-user mapping from `a=msid` (`voice_<sessionID>_…`) plus the call state's sessions.

### LiveKit `libwebrtc` crate: other things P1 must know

- **`OfferOptions::default()` is a publisher's offer**: `offer_to_receive_audio: Some(false)`
  turns every audio transceiver send-only for good, so the answer to the server's
  renegotiation refuses the other participant's audio (packets arrive, nothing decodes). Use
  `offer_to_receive_audio: None`.
- `RtpTransceiver::current_direction()` aborts the process (`bad_optional_access` under
  `-fno-exceptions`) when there is no current direction yet: avoid it, fix it upstream.
- The async API (offer, answer, stats) works from any executor (it uses tokio sync
  primitives). Callbacks arrive on libwebrtc's signalling thread and must forward into a
  channel. A current-thread tokio runtime was enough.
- Audio without devices: a `NativeAudioSource` in (10 ms frames on a timer, queue 0) and a
  `NativeAudioStream` per remote track out. The synthetic audio device keeps decoding going
  with no speakers.
- Devices: `acquire_platform_adm`, `set_adm_recording_enabled(true)`,
  `set_adm_playout_enabled(true)`, then `create_device_audio_track` (AEC/NS/AGC on). These
  are trait methods (`peer_connection_factory::native::PeerConnectionFactoryExt`). Written,
  never run in P0.
- `RtcConfiguration` exposes only ICE servers, the gathering policy and the transport type:
  no network filter or port range. 34 local interfaces here meant 33 candidates (a 4.9 kB
  answer, 1.5 kB compressed, still under the 8 KB limit).
- libwebrtc's logs come through the `log` crate (target `libwebrtc`), down to verbose, which
  is how the role flip showed up.
- The SFU's offers include RTCP-component (component 2) candidates; libwebrtc warns and
  ignores them.

### Recommendation for P1

1. Ask the maintainer about FFmpeg (accept LGPL-2.1 with the obligations above, or a custom
   libwebrtc without H.264). The custom build is needed for Flathub/Nix either way.
2. Build `matty-calls` on libwebrtc. The spike's signalling (`signal.rs`, the offer/answer
   flow, the ICE-role workaround) carries over. libwebrtc brings audio I/O, processing,
   jitter buffer, PLC and mixing, which removes most of the audio work §2.6 listed for str0m.
3. Live tests on the dev server must cover renegotiation (a second participant joining) on
   both Calls 1.9.x and 1.11+/1.12, for the role bug.
4. Adopt `spikes/calls-p0/compose.calls.yml` into `docker/compose.yml`: port 18443, a
   non-loopback host override, and the plugin-upload switch for testing other Calls versions.
5. Keep str0m (branch `spike/calls-p0-str0m`) as the fallback if the FFmpeg question can't
   be settled.
