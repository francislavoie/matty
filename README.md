<p align="center">
  <img src="packaging/icons/matty-icon.svg" width="96" alt="Matty icon">
</p>

<h1 align="center">Matty</h1>

<p align="center">
  A fast, native <a href="https://mattermost.com">Mattermost</a> client for macOS, Linux, Windows and the web.
</p>

<p align="center">
  <a href="https://github.com/karyalabs/matty/releases/latest"><b>Download</b></a> ·
  <a href="https://karyalabs.dev/matty/app/"><b>Open in your browser</b></a> ·
  <a href="https://demo.karyalabs.dev/matty/"><b>Try the demo</b></a> ·
  <a href="https://karyalabs.dev/matty/guide/">Guide</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

<!-- Product Hunt launch, 22 December 2026. Keep this badge when editing the README. -->
<p align="center">
  <a href="https://www.producthunt.com/products/matty-2"><picture><source media="(prefers-color-scheme: dark)" srcset="https://api.producthunt.com/widgets/embed-image/v1/featured.svg?post_id=1375017&amp;theme=dark"><img src="https://api.producthunt.com/widgets/embed-image/v1/featured.svg?post_id=1375017&amp;theme=light" alt="Matty, featured on Product Hunt" width="250" height="54"></picture></a>
</p>

<a href="https://raw.githubusercontent.com/karyalabs/assets/main/matty/readme/channel-light.png"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/karyalabs/assets/main/matty/readme/channel-dark.png"><img src="https://raw.githubusercontent.com/karyalabs/assets/main/matty/readme/channel-light.png" alt="Matty showing the #general channel" width="100%"></picture></a>

Matty brings the channels, direct messages and threads from all your
Mattermost servers into one native window. It is written in Rust on
[GPUI](https://www.gpui.rs), the GPU-accelerated UI framework behind the Zed
editor, with the [gpuicn](https://github.com/karyalabs/gpuicn) component
library. It runs as one process with no browser engine inside, opens in a
fraction of a second, switches channels without a spinner and keeps working
offline.

Matty 1.0 is out. It is free and open source under the MIT license.
Matty is an unofficial client: Mattermost, Inc. does not make or endorse it.

## Install

| Platform | Get it |
| --- | --- |
| **macOS** 13 or later, Apple silicon and Intel | `brew install --cask karyalabs/tap/matty`, or the `.dmg` from [Releases](https://github.com/karyalabs/matty/releases/latest). |
| **Linux** x86_64 | `.deb`, `.rpm`, AppImage or `.tar.gz` from [Releases](https://github.com/karyalabs/matty/releases/latest). |
| **Arch Linux** | [`matty-bin`](https://aur.archlinux.org/packages/matty-bin) from the AUR. |
| **Nix, NixOS** | `nix run github:karyalabs/matty` ([docs/nix.md](docs/nix.md)). |
| **Windows** x86_64 (preview) | `.msi` or portable `.zip` from [Releases](https://github.com/karyalabs/matty/releases/latest). Not code signed yet. |
| **Web** | <https://karyalabs.dev/matty/app/>, after a one-time [server setting](docs/web.md#what-the-server-needs). Or [host it yourself](docs/self-hosting.md) next to your Mattermost server. |
| **Just looking** | <https://demo.karyalabs.dev/matty/> opens a sample workspace. No account, no server. |

Then follow the [getting started guide](https://karyalabs.dev/matty/guide/)
to sign in, and learn the
[keyboard shortcuts](https://karyalabs.dev/matty/guide/keyboard/).

<details>
<summary><b>Notes for each platform</b></summary>

**macOS.** Open the `.dmg` and drag Matty to Applications. Releases are
signed and notarized, and Matty updates itself from signed releases, also
when Homebrew installed it. Your sign-in tokens stay in the keychain until
you sign out.

**Linux.** Install the package for your distribution:

```sh
sudo apt install ./matty_<version>_amd64.deb     # Debian, Ubuntu
sudo dnf install ./matty-<version>-1.x86_64.rpm  # Fedora, RHEL
chmod +x Matty-<version>-x86_64.AppImage && ./Matty-<version>-x86_64.AppImage
```

The packages need glibc 2.39 or later (Ubuntu 24.04, Debian 13 and newer).
To update, install the newer package. Tokens are kept by the Secret Service
(GNOME Keyring, KWallet).

**Arch Linux.** `paru -S matty-bin` or `yay -S matty-bin`. The package
repackages the release tarball, checks it against `SHA256SUMS` and is
maintained by the community at
[adriadam10/matty-bin](https://github.com/adriadam10/matty-bin).

**Nix and NixOS.** `nix run github:karyalabs/matty` runs the latest stable
release. [docs/nix.md](docs/nix.md) covers `nix profile`, NixOS and Home
Manager flakes, and how updates work there.

**Windows (preview).** Run the `.msi`. It installs for you alone, with no
administrator prompt, and Matty then updates itself. The builds are not code
signed yet, so SmartScreen may warn: choose **More info**, then **Run
anyway**. Windows gets less testing than macOS and Linux, so please
[report anything that breaks](https://github.com/karyalabs/matty/issues/new/choose).
If you installed 0.1.0-beta.35 or earlier, run the newer installer once.

**Web.** <https://karyalabs.dev/matty/app/> is the same app compiled to
WebAssembly. A server admin allows that address once, as
[docs/web.md](docs/web.md) explains. An admin can also host Matty at the
Mattermost server's own address, with Docker or as plain files:
[docs/self-hosting.md](docs/self-hosting.md).

**Checksums.** Every release lists the SHA-256 of its files in
`SHA256SUMS`:

```sh
shasum -a 256 -c SHA256SUMS --ignore-missing
```

</details>

## A tour

**Peek before you switch.** Rest on an unread channel to read what is new,
then mark it read or open it.

<p align="center">
<a href="https://raw.githubusercontent.com/karyalabs/assets/main/matty/readme/peek-light.png"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/karyalabs/assets/main/matty/readme/peek-dark.png"><img src="https://raw.githubusercontent.com/karyalabs/assets/main/matty/readme/peek-light.png" alt="A peek card over the sidebar showing unread messages in town-square" width="100%"></picture></a>
</p>

**Threads beside the channel.** Reply and follow without losing your place.

<p align="center">
<a href="https://raw.githubusercontent.com/karyalabs/assets/main/matty/readme/thread-light.png"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/karyalabs/assets/main/matty/readme/thread-dark.png"><img src="https://raw.githubusercontent.com/karyalabs/assets/main/matty/readme/thread-light.png" alt="A thread open beside its channel" width="100%"></picture></a>
</p>

**Jump anywhere.** Ctrl K (⌘K on a Mac) finds any channel or person, across
teams and servers, unreads first.

<p align="center">
<a href="https://raw.githubusercontent.com/karyalabs/assets/main/matty/readme/switcher-light.png"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/karyalabs/assets/main/matty/readme/switcher-dark.png"><img src="https://raw.githubusercontent.com/karyalabs/assets/main/matty/readme/switcher-light.png" alt="The quick switcher listing unread channels across teams" width="100%"></picture></a>
</p>

**All your threads in one view,** with an Unread filter and the thread open
next to the list.

<p align="center">
<a href="https://raw.githubusercontent.com/karyalabs/assets/main/matty/readme/threads-light.png"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/karyalabs/assets/main/matty/readme/threads-dark.png"><img src="https://raw.githubusercontent.com/karyalabs/assets/main/matty/readme/threads-light.png" alt="The Threads view with a thread open" width="100%"></picture></a>
</p>

**Make it yours.** Pick one of seven built-in themes, each with a light and
a dark mode (Graphite is the default), follow your Mattermost theme, or
build your own from an accent color, a background tint, the sidebar's fill,
contrast and corner shape. Matty works every color out from contrast rules,
so text stays readable in whatever you pick.

<p align="center">
<a href="https://raw.githubusercontent.com/karyalabs/assets/main/matty/readme/themes-light.png"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/karyalabs/assets/main/matty/readme/themes-dark.png"><img src="https://raw.githubusercontent.com/karyalabs/assets/main/matty/readme/themes-light.png" alt="Eight Matty windows, one in each built-in theme and one in a theme made in the editor" width="100%"></picture></a>
</p>

Top row: Graphite, Porcelain, Harbor and Linen. Bottom row: Tide, Dusk,
Ember and a theme made in the editor.

The editor shows your theme in light and in dark as you change it. Bring
your own fonts, then share the theme as a file or a snippet a teammate can
paste.

<p align="center">
<a href="https://raw.githubusercontent.com/karyalabs/assets/main/matty/readme/editor-light.png"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/karyalabs/assets/main/matty/readme/editor-dark.png"><img src="https://raw.githubusercontent.com/karyalabs/assets/main/matty/readme/editor-light.png" alt="The theme editor with a live light and dark preview above the accent color controls" width="100%"></picture></a>
</p>

The screenshots follow your GitHub theme, light or dark, and open at full
size when clicked. They show the sample workspace from the preview fixtures
(`MATTY_PREVIEW=1`, see [Building from source](#building-from-source)).

## Features

- **Sign in** with a password, MFA or single sign-on (GitLab, Google,
  Office 365, OpenID, SAML). Use several servers and teams at once: the
  sidebar header switches servers, and each team is a tab with its own
  mention count.
- **Sidebar:** Threads and Drafts up top, your own categories with
  favorites, sorting and unread and mention badges, a "Show unread only"
  filter, and a peek card on unread rows.
- **Messages:** Markdown with highlighted code and tables, reactions, the
  full emoji set and GIFs, files and images with a lightbox, edit, delete,
  pin and save, message priority, scheduled messages, saved replies and
  "Mark as unread".
- **Conversations:** direct and group messages, @user and @group mentions,
  collapsed reply threads with following, snoozing and reminders, split
  view, and pop-out windows for threads, search and files.
- **Finding things:** search with `in:` and `from:` filters, the quick
  switcher (Ctrl K, ⌘K on a Mac), a command palette (Ctrl Shift P), recent
  mentions, saved and pinned messages, channel files and drafts.
- **Offline first:** channels you have opened read from a local cache, and
  messages you send offline wait in an outbox and go out in order when you
  reconnect.
- **Notifications** that follow your Mattermost settings, Do not disturb,
  custom status, and a tray icon on Linux and Windows.
- **Teams and channels:** browse, join, leave, create and archive channels,
  user groups, and incoming and outgoing webhooks and slash commands.
- **Make it yours:** seven themes plus a theme editor, your own fonts, text
  size, compact messages, a 12 or 24-hour clock and Enter or Ctrl+Enter to
  send. Settings are searchable.
- **Keyboard and screen readers:** Mattermost's shortcuts, one tab stop per
  list and an accessible name on every control.

The [guide](https://karyalabs.dev/matty/guide/) explains each of these, and
the [changelog](CHANGELOG.md) lists what every release added.

### Not in Matty yet

For these, Matty hands you over to Mattermost's own web interface on your
server:

- **Calls.** A call post opens the call in your browser. Audio calls are in
  the source behind a build option ([docs/calls.md](docs/calls.md)).
- **Plugin screens** such as Boards and Playbooks. Their posts show a card
  with "Open in browser".
- **The System Console.** Matty has no admin screens.

## Why it is fast

Measured with the tools in [bench/](bench/README.md): the same scripted
journey against the same local server holding 480,000 posts, on the same Mac
mini (M4, 24 GB) on 27 December 2026. Matty was built from
[da341d2c](https://github.com/karyalabs/matty/commit/da341d2c), after 1.4.0.
Mattermost Desktop was 6.4.3.

| | Matty | Mattermost Desktop |
| --- | ---: | ---: |
| First window paint | 117 ms | 450 ms |
| Memory after start | 92 MB | 540 MB |
| Processes | 1 | 10 |
| CPU while idle | 0.0 % | 3.7 % |
| CPU while others type and change status | 1.5 % | 1.3 % |
| Switch channel (Alt+Up/Down, median) | 50 ms | 150 ms |
| Open a thread with 3,000 replies (median) | 67 ms | 1,400 ms |
| CPU while scrolling 100,000 posts, both near 60 fps | 42 % | 115 % |
| Memory after that scroll | 274 MB | 1,385 MB |
| CPU while about 30 posts a second arrive | 12 % | 28 % |
| Keypress to glyph (median) | 17 ms | 17 ms |
| CPU at rest after the whole run | 0.5 % | 1.6 % |

The thread was measured later that day with build
[0dc65309](https://github.com/karyalabs/matty/commit/0dc65309), three times in
each app, from Shift+Up until its replies showed. Matty fetches the newest
message's replies once a channel has been open for half a second, so they were
already there. Pressed before that, it also took 67 ms.

The other rows show the first of two runs, and the second agreed. The benchmark
is in the repository so you can run both apps on yours.

What happens to a message you send with no connection?
[Building a native Mattermost client in Rust with GPUI](https://aryak.dev/blog/matty-native-mattermost-rust-gpui/)
follows one from the local queue to the server and back.

## Privacy

Your messages, channels and the people in them stay between Matty and your
Mattermost servers. Besides those servers, Matty connects to:

- **GitHub,** to check for updates. Turn automatic checks off in
  **Settings › Advanced**.
- **GIPHY,** only when you open the GIFs tab, and only if your server turns
  GIFs on.
- **An anonymous usage count,** once a day. It sends Matty's version and
  platform, with no ID, cookie or body, so we can see how many copies are in
  use, and the totals are public on the
  [stats page](https://karyalabs.dev/matty/stats#usage). Turn it off in
  **Settings › General › Privacy**, or for a whole team with
  `MATTY_NO_USAGE_COUNT=1` (or `DO_NOT_TRACK=1`) in Matty's environment.
  On the web, a browser that sends Global Privacy Control or Do Not Track
  turns it off too.
  Development builds, the preview fixtures and the web demo never send it.
  The hosted web app and demo also add one to a daily total each time they
  open, with nothing about who opened them.
  [docs/usage-count.md](docs/usage-count.md) shows the exact request and the
  code.

Sign-in tokens stay in your system's keychain where it has one, and logs stay on your
computer without tokens or message text. The
[privacy page](https://karyalabs.dev/matty/privacy) has the details.

## Supported servers

The current Mattermost release and the extended support releases that
still get patches. CI tests against Mattermost 12.0, 11.7, 10.11 and 10.5.

## Getting help

- The [guide](https://karyalabs.dev/matty/guide/) covers signing in, teams
  and servers, notifications and
  [troubleshooting](https://karyalabs.dev/matty/guide/troubleshooting/).
- To report a bug, choose **Help › Report a problem** in Matty. It opens an
  [issue form](https://github.com/karyalabs/matty/issues/new/choose) with
  your Matty version, platform and recent log lines filled in, with
  server names, people and paths removed. Read it before you send it.
- Ideas and feature requests are welcome as
  [issues](https://github.com/karyalabs/matty/issues/new/choose) too.

## Building from source

Matty builds with the Rust toolchain pinned in `rust-toolchain.toml`
(rustup installs it on the first build).

```sh
cargo run -p matty
```

Linux needs the X11, Wayland and fontconfig headers. On Debian or Ubuntu:
`libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libfontconfig-dev`.

To try the interface without a server, use the preview fixtures:

```sh
MATTY_PREVIEW=1 cargo run -p matty
```

`scripts/dev` in place of `cargo run` patches the open app as you edit its
code; see [docs/dev-loop.md](docs/dev-loop.md).

`MATTY_PREVIEW=activity` adds an unread divider, typing and new arrivals,
`MATTY_PREVIEW=failures` shows unsent messages to retry, and
`MATTY_PREVIEW=loading` shows loading states.

On macOS, notifications only show from an app bundle. `scripts/dev-bundle`
builds an ad-hoc signed `target/Matty Dev.app` with its own bundle ID, so it
can sit next to a release install:

```sh
scripts/dev-bundle && open "target/Matty Dev.app"
```

The web build is `scripts/web serve`; see [docs/web.md](docs/web.md).

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md) first: it covers how pull requests
work here, including screenshots for visible changes. Then:

- [docs/PLAN.md](docs/PLAN.md): goals, milestones and architecture.
- [docs/DESIGN.md](docs/DESIGN.md): the visual design and its rules.
- [docs/dev-server.md](docs/dev-server.md): a local Mattermost server in
  Docker for development and integration tests.
- [docs/CI.md](docs/CI.md) and [docs/releasing.md](docs/releasing.md): how
  CI and releases work.

The workspace is split into crates under `crates/`:

| Crate | What it does |
| --- | --- |
| `matty` | The binary. |
| `matty-app` | The GPUI interface: windows, views, actions, keymap and settings. |
| `matty-api` | Mattermost REST and WebSocket client. |
| `matty-sync` | Sync engine that merges REST and WebSocket data into the store. |
| `matty-store` | SQLite cache. |
| `matty-markdown` | Mattermost's Markdown flavor, parsed for the view. |
| `matty-notify` | Notifications, badges and sounds per platform. |
| `matty-calls` | Joins audio calls; in builds with the `calls` feature. |
| `matty-spell` | Spell checking for the composer. |
| `matty-update` | The in-app updater and the usage count. |
| `matty-web` | Matty in the browser. |
| `matty-demo` | Builds the web demo's sample workspace. |
| `matty-mobile` | The bridge between the core and the phone app. |

`matty-api`, `matty-sync`, `matty-store` and `matty-markdown` don't depend
on GPUI. The phone app is in Flutter, in `apps/mobile`
([docs/mobile.md](docs/mobile.md)), and `server-plugin` lets a Mattermost
server notify it ([docs/notifications.md](docs/notifications.md)).

## Star History

<a href="https://www.star-history.com/?repos=karyalabs%2Fmatty&type=date&legend=top-left">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=karyalabs/matty&type=date&theme=dark&legend=top-left" />
   <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/chart?repos=karyalabs/matty&type=date&legend=top-left" />
   <img alt="Star History Chart" src="https://api.star-history.com/chart?repos=karyalabs/matty&type=date&legend=top-left" />
 </picture>
</a>

## License

[MIT](LICENSE). Matty is a [Karya Labs](https://github.com/karyalabs)
project and is not affiliated with or endorsed by Mattermost, Inc.
Mattermost is a trademark of Mattermost, Inc.
