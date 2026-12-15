Title: Join Mattermost Calls (audio only) from Matty

### What are you trying to do?

Take a Mattermost call without leaving Matty. Today a call post shows "Open in browser" (#959), so joining a 1:1 call from a DM, or answering one, means switching to the web app or the official desktop app. Matty also doesn't ring when someone calls.

PLAN §3 lists Calls under "Not planned, with a fallback" ("needs WebRTC and a plugin protocol; revisit after M3 only if users ask"). This issue is me asking, with the research done, so you can decide whether it's worth it now.

### What would help?

A first cut that is **audio only**: start, join and leave a call, mute, see who is in the call and who is talking, and get a ring (with Join and Ignore) for incoming DM and GM calls. No screen share or video at first.

**Where the call UI goes:** a compact call bar docked at the bottom of the sidebar, directly above the account and Settings row. It takes height from the channel list instead of covering it. The bar has:

- who is talking (avatar and name, updated from the server's voice-activity events);
- the call's channel (click to go there) and the elapsed time;
- a big mute toggle, with Cmd/Ctrl+Shift+Space as in Mattermost, in `actions::bindings()`;
- a participants button with the count on it, opening a list with each person's mute and speaking state;
- a Leave button;
- a `⋯` menu for audio settings (microphone and speaker, noise suppression, level meter).

When the sidebar is hidden or in the narrow-window drawer, a small call pill in the first pane's header (mic toggle, count) opens the same bar. Mattermost's web widget floats over the bottom-left corner, and the desktop app puts it in a separate always-on-top window. Docking it avoids covering channels and costs no extra window.

Other places Calls would show up:

- Join and Leave on call posts;
- a "call in progress" chip and a Start call button in the channel header;
- Settings › Calls for devices and ringing.

What I found, in short (full design with sources: _link to gist or attached doc_):

- **Two protocols.** Every Mattermost release up to 12.2 and master still bundles Calls **v1**, which signals over the Mattermost WebSocket to a Pion SFU. Calls **v2** (plugin 2.0.x, Mattermost ≥ 12.0, released last month) moves media to LiveKit. The mobile app supports both and picks one by plugin version. I'd do v1 first behind a transport trait, then v2.
- **Stack:** `str0m` (sans-IO WebRTC), `cpal` (PulseAudio and ALSA on Linux), `opus`, and `sonora` (a pure-Rust port of WebRTC's echo cancellation, noise suppression and gain control). Everything is MIT, Apache or BSD, so it passes `deny.toml` as is. Nothing downloads at build time, and the size cost is a few MB. LiveKit's Rust SDK is the alternative: it makes v2 easy, but downloads a 110 to 260 MB prebuilt libwebrtc at build time and needs clang 21 on Linux.
- **Shape:**
  - A new `matty-calls` crate (no GPUI, desktop only). REST and WebSocket go through `matty-api`'s `Client`. A call-only WebSocket is opened only while in a call, as the official clients do.
  - While idle there are no audio threads, sockets or timers. Calls costs a few event handlers and one REST call per connection.
  - The web build keeps "Open in Mattermost".
- **Packaging:**
  - macOS needs `NSMicrophoneUsageDescription` and the `audio-input` entitlement, because release builds use the hardened runtime.
  - The Flatpak manifest already has `--socket=pulseaudio`.
  - Linux builds gain libasound and libpulse, plus cmake for libopus.

Rough plan:

- a spike binary that joins a DM call on the dev server (2 to 3 weeks);
- in-app join, leave, mute and participants, with echo cancellation (4 to 6 weeks);
- ringing and device settings (2 to 4 weeks);
- then v2/LiveKit (3 to 6 weeks).

### Anything else?

Things worth knowing before saying yes:

- Without a license, Mattermost allows calls **in DMs only** (since Calls 1.0), so many Team Edition users only get 1:1 calls.
- Calls' default config points clients at Mattermost's public STUN server (`stun.global.calls.mattermost.com`). Matty would contact it only while joining or in a call, but it should be documented, or opt-out.
- The Calls plugin, `rtcd` and `calls-common` are AGPL. The mobile app's Calls code is Apache-2.0. The implementation would follow the wire protocol and the mobile code only, with nothing ported from AGPL sources.
- The dev server needs the SFU port (8443 UDP and TCP) published and a few `MM_CALLS_*` overrides to test calls.

Questions:

1. Do you want Calls now, later (after 1.0 final, or once v2 is bundled), or not at all?
2. Is the str0m stack OK, or would you rather take LiveKit's SDK?
3. Is the docked bottom-left call bar the right place?

I'm happy to do the work, starting with the spike so the numbers are measured rather than estimated, and to split this into an epic with tasks if you want it.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
