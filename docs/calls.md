# Calls

Matty can start, join and leave Mattermost's audio calls: mute, see who is in
the call and who talks, and be rung in direct and group messages. No video,
recording or host controls. Seeing or sharing a screen happens in the
browser: the call bar says who shares and opens the call there.

**Off by default.** A build has calls only with the `calls` feature, because
the media engine's library carries an open licensing question (below):

```sh
CC=clang CXX=clang++ cargo run -p matty --features calls
```

Without the feature nothing here runs or shows, and a call's post reads as
any plugin's does. The web build never has calls: `calls_web.rs` stands in.

## Parts

| Where | What |
| --- | --- |
| `matty-api` | The plugin's REST calls and events, and binary (MessagePack) WebSocket requests. |
| `matty-calls` | One call: signalling, media, reconnecting. No GPUI. Behind `transport::Transport`, so Calls 2 (LiveKit) can be a second transport. |
| `matty-sync` | Which channels have a call, kept from the WebSocket's events. Only after the app asks (`CallsCommand::Follow`). |
| `matty-app` | `calls.rs`: the call bar, people, header button, a call's post. `main_window/calls.rs`: ringing, how a call ended, Settings. |

The call bar changes all the time: the clock every second, and whoever starts
or stops talking. A view that draws again takes with it every view it is in,
so the sidebar (or the header, while the sidebar is hidden) only keeps a
`calls::Room` free and the window draws the bar over it.
`main_window/redraw_tests.rs` checks that nothing else draws.

A call has a thread of its own ("matty-call") with its own runtime,
WebSocket and media engine, all gone when it ends. With no call there is no
audio thread, socket or timer; following the calls costs three requests per
connection and otherwise reads events the app's WebSocket gets anyway.

## Building the engine

`matty-calls`' `webrtc` feature uses LiveKit's `libwebrtc` crate (Apache-2.0)
around Google's WebRTC (BSD-3-Clause).

- The build script downloads a prebuilt library of 85 to 260 MB from
  LiveKit's GitHub releases.
- On Linux it needs clang 21 or newer (`CC=clang CXX=clang++`).
- On Windows it needs the Windows 11 SDK 10.0.26100, a Visual Studio 2022
  toolset newer than 14.43, and the static C runtime
  (`RUSTFLAGS=-Ctarget-feature=+crt-static`), as LiveKit builds it. Not yet
  tried: with older ones Matty's code compiles and the last link fails.
- **FFmpeg.** WebRTC's prebuilt library contains parts of FFmpeg, which is
  LGPL-2.1. Linking it statically into an MIT binary obliges whoever
  distributes that binary to let people relink it with their own FFmpeg.
  Whether to ship that way, or to build a WebRTC without FFmpeg (audio does
  not use it), is undecided.
- A macOS release with calls also needs the
  `com.apple.security.device.audio-input` entitlement in
  `scripts/macos-bundle`, since releases use the hardened runtime.

## Trying it

`MATTY_CALLS=1 scripts/dev-server up` sets up a server with calls
(`docs/dev-server.md`). Then, without touching a sound device:

- `cargo run -p matty-calls --features webrtc --example join -- --channel <id>`
  joins a call with a test tone, and prints what happens. `--cut 10` takes
  the server away for a few seconds.
- `MATTY_CALLS_AUDIO=synthetic` makes Matty itself send the tone and play
  nothing.
- `MATTY_PREVIEW=call`, `call-share`, `call-offer` and `call-ring` show the
  interface with sample people, without a server. More words can follow, in
  any order: `quiet`, `two` or `three` people talking, `many` (eight people),
  `long` (names), `unmuted`, `notice` (told of talking while muted), and `own`
  with `share` (the user shares, from another device). So
  `call-offer-many` is a call of eight in the channel.

The other side can be Mattermost's web app in a browser. The SFU decides who
is talking from how the level varies, so a steady tone never counts as talk;
the test tone comes and goes for that reason.

## Talking while muted

Muting disables the track: libwebrtc goes on capturing and sends silence, or
nothing. So while the user is muted, `speech.rs` can look five times a second
at how loud the microphone is, from the connection's own statistics, and say
when they seem to talk. It reads loudness only. No audio is kept, none leaves
libwebrtc, and none is sent, which
`a_muted_voice_is_measured_here_and_never_sent` checks between two real
connections.

- About half a second of sound counts, 10 dB over the room and louder than
  -40 dBFS. A click or a cough is too short.
- Nothing counts while someone else is heard, whose voice may come back from
  the speakers, or just after a key is pressed in Matty.
- It is said at most every 30 seconds, and Settings can turn it off.
- Loudness cannot tell a voice from steady typing in another app.

The microphone stays open while muted, so the system's own microphone light
stays on, and unmuting is instant.

## The protocol (Calls 1.x)

From Mattermost's Apache-2.0 mobile app and from watching the web app talk to
a development server. The plugin, `rtcd` and `calls-common` are AGPL-3.0: do
not copy or translate their code into Matty.

**REST**, under `/plugins/com.mattermost.calls`: `version` (2.0 and up is
LiveKit, which Matty says it cannot join yet), `config`,
`channels?mobilev2=true`, `{channel}?mobilev2=true`, `turn-credentials` when
the config asks for them, and `calls/{channel}/dismiss-notification`.

**The call's WebSocket** is a second connection to `/api/v4/websocket`. The
`connection_id` of its first `hello` is the session id for the whole call.
Requests are `custom_com.mattermost.calls_` and a type:

1. `join {channelID, threadID}`. This *starts* a call when none is going on,
   so joining again after a loss first asks whether the call still exists.
2. The server answers with a `join` event (or `error`).
3. `sdp`: the client offers, once. The description is JSON, zlib-compressed,
   sent as bytes in a MessagePack binary frame, because the server drops a
   client that sends more than 8 KB.
4. `signal` events bring the answer, candidates, and later the server's own
   offers as people come and go; each is answered with `sdp`. `ice` sends
   candidates, as a JSON string.
5. `mute`, `unmute`, `leave`.

**Reconnecting.** The server keeps a session for 10 seconds. The new socket
names the old `connection_id` and `sequence_number`, then sends `reconnect
{channelID, originalConnID, prevConnID}`. A resumed socket opens without a
word, so Matty waits for the answer to a `ping` before it counts as back.
When that fails, Matty joins the call again as a new session, and gives up
after a minute.

**ICE.** libwebrtc (m150) changes its ICE role when it answers the server's
first offer, and Calls before 1.11.6 then ignores its checks, which drops the
call five seconds later. `signal::keep_ice_role` marks those offers
`ice-lite`, which keeps the role. Upstream WebRTC has fixed it.

**Screen sharing.** `user_screen_on` and `user_screen_off` name the
connection that shares, and the call's state has it as
`screen_sharing_session_id`. The web app joins by itself when a channel's
address ends in `?join_call=true`. After "View" or "Open in browser", Matty stays in
the call until another connection of the user's joins, then leaves, so
nobody hears everything twice; it stops waiting after two minutes.

**Who hears what.** Everyone in a channel gets `call_start`, `user_joined`
and `user_left`; only people in the call get mute, voice and screen events. When the
last person leaves there is no `call_end`: a call with nobody in it is over.
