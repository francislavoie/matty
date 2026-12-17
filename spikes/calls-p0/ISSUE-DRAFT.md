# Draft issue (posted to karyalabs/matty)

### What are you trying to do?

Take a Mattermost call without leaving Matty. Today a call post shows "Open in browser" (#959), so joining a 1:1 call from a DM, or answering one, means switching to the web app or the official desktop app. Matty also doesn't ring when someone calls.

PLAN §3 lists Calls under "Not planned, with a fallback" ("needs WebRTC and a plugin protocol; revisit after M3 only if users ask"). This issue is me asking, with the research and a working spike done, so you can decide whether it's worth it now.

### What would help?

A first cut that is **audio only**: start, join and leave a call, mute, see who is in the call and who is talking, and get a ring (with Join and Ignore) for incoming DM and GM calls. No screen share or video at first.

**Where the call UI goes:** a compact call bar docked at the bottom of the sidebar, directly above the account and Settings row. It takes height from the channel list instead of covering it. The bar has:

- who is talking (avatar and name, from the server's voice-activity events);
- the call's channel (click to go there) and the elapsed time;
- a big mute toggle, with Cmd/Ctrl+Shift+Space as in Mattermost, in `actions::bindings()`;
- a participants button with the count on it, opening a list with each person's mute and speaking state;
- a Leave button;
- a `⋯` menu for audio settings (microphone and speaker, noise suppression, level meter).

When the sidebar is hidden or in the narrow-window drawer, a small call pill in the first pane's header (mic toggle, count) opens the same bar. Mattermost's web widget floats over the bottom-left corner and the desktop app uses a separate always-on-top window; docking it avoids covering channels and costs no extra window.

Other places Calls would show up: Join and Leave on call posts; a "call in progress" chip and a Start call button in the channel header; Settings › Calls for devices and ringing.

### The spike: it works

I built a spike that joins a Calls v1 DM call from Rust, against the dev server (Mattermost 10.5 with the bundled Calls 1.9.2, and 1.11.7 for comparison), with the official web app in headless Chromium as the other side. It joined, sent and received audio both ways, lit the speaking indicator, muted, unmuted and left. Full design and measurements: [DESIGN.md](https://github.com/francislavoie/matty/blob/spike/calls-p0/spikes/calls-p0/DESIGN.md) (the spike's code is [beside it](https://github.com/francislavoie/matty/tree/spike/calls-p0/spikes/calls-p0), on a branch of my fork).

I tried two stacks and recommend **LiveKit's Rust `libwebrtc` crate** (Google's libwebrtc, `m150`):

| | LiveKit `libwebrtc` (recommended) | str0m + opus (fallback) |
| --- | --- | --- |
| Join to connected (localhost) | 53–76 ms | 107–140 ms |
| Speaking indicator after unmute | 0.3 s | 1.0 s |
| Receive | libwebrtc's jitter buffer, loss concealment and mixing; clean audio | raw Opus; Matty would write the jitter buffer, concealment and mixing; 1–10% of frames undecodable |
| Echo cancellation, noise suppression, gain, devices | built in | cpal plus sonora, to integrate and tune |
| Path to Calls v2 (LiveKit) | the `livekit` crate on the same engine | write LiveKit's signalling ourselves |
| Build | clang 21; downloads an 85 MB prebuilt `libwebrtc.a`; cold release build ~3 min | pure Rust plus cmake; no downloads |
| Binary size | +15–25 MB (spike release binary 22.6 MB stripped) | a few MB |
| Licensing | crates permissive, **but the prebuilt links FFmpeg (LGPL-2.1)**, see below | all permissive |

**One libwebrtc bug to work around:** when the SFU renegotiates (another participant's track arrives), libwebrtc m150 flips its ICE role, and the pion version in Calls before 1.11.6 silently ignores the resulting checks, so about half the calls dropped after ~5 s. Chromium on the same server drops the same way. Calls 1.11.6+ fixes it server-side, and upstream WebRTC has fixed it too. The spike's workaround (treat the server's offers as ICE-lite, which keeps libwebrtc controlling) changes nothing on the wire and kept every run connected on 1.9.2 and 1.11.7. It stays until LiveKit's pin carries the fix.

### Please decide: FFmpeg in the prebuilt libwebrtc (LGPL-2.1)

LiveKit's prebuilt libwebrtc is built with H.264/H.265 enabled, so it statically links Chromium's FFmpeg (`libavcodec`/`libavutil`, LGPL-2.1-or-later) into every binary, even an audio-only one. cargo-deny can't see this; every crate passes `deny.toml`. Two options:

1. **Accept it** with the LGPL-2.1 §6 obligations for static linking: users must be able to relink with a modified FFmpeg (Matty's MIT source plus `LK_CUSTOM_WEBRTC` gives that), ship or offer the exact FFmpeg source, and include its notice and license text (a licenses page). The "Chrome" codec branding may also raise H.264 patent questions, separate from copyright. My preference is this option, since Matty is open source, but it's your call.
2. **Build libwebrtc ourselves without H.264/H.265** (`rtc_use_h264=false`, `rtc_use_h265=false`) via `LK_CUSTOM_WEBRTC`. Calls doesn't need H.264 (voice is Opus, screen share VP8). Cost: a WebRTC checkout of tens of GB and about an hour of build per OS and architecture in CI, redone at each LiveKit bump. Flathub and Nix need a self-built artifact anyway, since they can't download at build time.

### Shape

- A new `matty-calls` crate (no GPUI, desktop only) behind a transport trait: v1 (signalling over the Mattermost WebSocket to the Calls SFU) first, v2 (LiveKit, plugin 2.x on Mattermost 12+) later on the same engine.
- REST and WebSocket go through `matty-api`, which needs binary msgpack frames and a dedicated call-only WebSocket opened only while in a call, as the official clients do.
- Idle cost: no audio threads, sockets or timers; a few event handlers and one REST call per connection.
- The web build keeps "Open in Mattermost".
- Packaging: macOS needs `NSMicrophoneUsageDescription` and the `audio-input` entitlement; the Flatpak already has `--socket=pulseaudio`.
- The dev server's compose file needs the Calls SFU port published (I used 18443, since 8443 is often taken) and a non-loopback ICE host override; `127.0.0.1` doesn't work for browsers.

Rough plan: in-app join, leave, mute and participants with echo cancellation (3 to 5 weeks, since libwebrtc brings the audio pipeline), then ringing and device settings (2 to 3 weeks), then v2/LiveKit (2 to 4 weeks). Live tests on the dev server would cover renegotiation on Calls 1.9.x and 1.11+.

### Anything else?

- Without a license, Mattermost allows calls **in DMs only**, so many Team Edition users only get 1:1 calls.
- Calls' default config points clients at Mattermost's public STUN server (`stun.global.calls.mattermost.com`). Matty would contact it only while joining or in a call; it should be documented, or opt-out.
- The Calls plugin, `rtcd` and `calls-common` are AGPL; the mobile app's Calls code is Apache-2.0. The implementation follows the wire protocol and the mobile code only, with nothing ported from AGPL sources.

Questions:

1. Do you want Calls now, later (after 1.0 final, or once v2 is bundled), or not at all?
2. FFmpeg: accept LGPL-2.1 with the obligations (option 1), or a custom libwebrtc without H.264 (option 2)?
3. Is the docked bottom-left call bar the right place?

I'm happy to do the work and split it into an epic with tasks if you want it.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
