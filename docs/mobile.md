# Matty on phones

Matty's iPhone and Android apps are one **Flutter** app over the same Rust core
as the desktop app (Arya's decision, 23 December 2026). Flutter only draws.
Everything that knows Mattermost stays in Rust.

It signs in to a Mattermost server, or opens a demo workspace: Home, direct
messages, channels, threads and the menu a held message opens.

## Design

Plain and standard on purpose (Arya's decision, 24 December 2026): it should
look like the chat apps people already know, and need no learning.

- Four tabs: Home, Messages, Activity and You. A channel or a thread covers
  them.
- The phone's own font, white or dark grey, and one blue for what can be
  tapped. Red is only for mentions and the "New messages" line.
- Colors and text sizes are in `lib/theme.dart`. Screens take them from
  `ColorScheme.of(context)` and `TextTheme.of(context)`.
- Everything that can be tapped is 44 points or more, and every screen has to
  fit text at twice the size.
- Text is 28 for a tab's title, 20 for the team, 17 for a channel's title, 16
  for messages and rows, 14 for headers and counts, and 13 for times. Boxes to
  type in are 44 high, bars 52, the tab bar 54, and a pill or a row of filters
  is seen 32 high with 44 to tap.
- Everything has one scale, written out above `mattyTheme` in
  `lib/theme.dart`: space, the heights of rows, icons, pictures and corners.
  `scripts/mobile-sizes.py` rejects any other size, unless a comment there
  starts with `Off the scale:` and gives the reason.
- A list or a page ends with `rowsPadding` or `pagePadding`, which keep it
  clear of the home indicator. A line of small text with an icon is a
  `LineIcon`, a heading over rows a `ListHeading` and a switch a `SwitchRow` or
  a `Setting`, so that each is spaced once, in `lib/parts.dart`.
- Icons come from Lucide (`LucideIcons`), not Material's `Icons`.
- On a tablet the lists stay on the left, as wide as a phone, and conversations
  open on the right (`lib/split.dart`). Each side has its own `Navigator`, so a
  screen opens on the side it was opened from and needs nothing special. Only
  what should cover both, such as a picture or signing in, uses the root one.

## Run it

You need [Flutter](https://docs.flutter.dev/get-started) 3.50.4 or newer,
[rustup](https://rustup.rs), and Xcode for the iPhone or Android Studio (with
its NDK) for Android.

```sh
scripts/mobile setup    # once; about 5 minutes
scripts/mobile run      # on an open simulator, emulator or plugged-in phone
```

The first run compiles the Rust side and takes a few minutes. After that:

| You changed | Do |
| --- | --- |
| Dart | Save, then press `r` in the terminal: about a second, and the app stays where it was |
| Rust, but nothing in `crates/matty-mobile/src/api` | Stop and run again |
| Rust in `crates/matty-mobile/src/api` | `scripts/mobile bridge`, then run again |

Hot reload never picks up Rust. Pressing `R` (hot restart) starts the Dart side
over and opens the account that was open.

To try signing in without a server, run `dart tool/server.dart` in
`apps/mobile`. It is a small stand-in with one team.

## How the pieces fit

```
apps/mobile/lib            Flutter screens: sign in, home, activity, you, conversation, message, lists
apps/mobile/lib/transitions.dart  how one screen slides over another
apps/mobile/lib/core.dart  the latest of everything Rust sent
apps/mobile/lib/src/rust   generated Dart: never edit it
        |
crates/matty-mobile/src/frb_generated.rs   generated Rust: never edit it
crates/matty-mobile/src/api                what Dart can see: rows and actions
crates/matty-mobile/src                    turns the engine's changes into rows
        |
matty-model    the rules, such as what a link opens; also under the desktop app
matty-sync, matty-store, matty-api, matty-markdown    the core, also under the desktop app
```

## How the bridge works

Dart can call functions in a C library. Writing that by hand is tedious and
easy to get wrong, so
[flutter_rust_bridge](https://cjycode.com/flutter_rust_bridge/) does it.
`scripts/mobile bridge` reads the public types and functions in
`crates/matty-mobile/src/api` and writes matching ones in Dart, plus the code
that carries values across.

**Dart asks Rust for something** by calling an ordinary function. This one is
in `api/actions.rs`:

```rust
pub fn open_channel(channel_id: String) { ... }
```

and Dart calls it as:

```dart
import 'src/rust/api/actions.dart' as rust;

rust.openChannel(channelId: channel.id);
```

It runs on a Rust thread, so it never holds up a frame. It returns no messages:
they come back the other way.

**Rust tells Dart what changed** through one stream, which `open_account` and
`open_demo` return.
Most events are a whole list of rows, ready to draw, that replaces the last one:

1. The sync engine reports a change.
2. `session.rs` turns it into a `CoreEvent`, such as `Channel { id, posts }`.
3. `lib/core.dart` stores it and tells its listeners.
4. Every widget that called `Core.of(context)` is built again.

The messages of a channel or a thread come as `PostChanges` instead: those that
are new or different, and where each of the others was in the last list. One that
did not change stays the same object in Dart, and `Conversation` hands the list
the same row for it, so a new message or reaction draws one row and not all of
them. What such a row reads from `Core` it must read with `Core.watch`, which
draws a widget again only when what it watches is another. `Core.of` in a row
draws every one of them after every event.

`Home`, with the channels, comes whenever a message arrives in any of them. Rust
leaves it out when nothing in it would look different, the rows that are as they
were stay the same objects, and an open conversation watches `core.changes`,
which does not count it.

So a screen asks for what it needs when it opens, reads the rows from `Core`,
and asks Rust to stop when it closes. `Conversation` in
`lib/conversation.dart` is a complete example.

**Nothing may move after a screen opens.** `openConversation` waits for the
messages and pictures before it slides the screen in, at most half a second.
While a screen slides, `Core` holds back what Rust sends (`Transitions`) and
shows it when the slide ends.

**A Rust `struct` becomes a Dart class, and an `enum` with data becomes a
sealed class,** so Dart's `switch` tells you when you missed a case. `Vec<u8>`
arrives as `Uint8List`, `Option<T>` as `T?`, and an `Err` or a panic as an
exception.

**You never build Rust yourself.** Flutter runs `apps/mobile/hook/build.dart`
before each build. It compiles `crates/matty-mobile` for the phone and puts the
library in the app. There is no CocoaPods or Gradle setup for it. What it
compiled is in `apps/mobile/.dart_tool/rust`, which `flutter clean` deletes.

**Android checks certificates in Java,** which Rust calls through
`rustls-platform-verifier`. Its Kotlin half comes from the maintainers' own
Maven repository, in the version that `Cargo.lock` names
(`android/app/build.gradle.kts`). `MainActivity.kt` hands Rust the app's
context (`src/android.rs`) before anything connects; without that, the first
HTTPS connection fails. R8 must keep the Kotlin half (`proguard-rules.pro`). An
authority that the user added in Android's settings counts as well.

## Signing in

`api/account.rs` finds the server, signs in, and answers with an account: a
string that holds the session. Dart keeps every account in the phone's
keychain and nowhere else (`Accounts` in `lib/accounts.dart`), and gives the
one to show to `open_account`. One account is open at a time; opening another
closes it. The others stay connected as well (`watch.rs`), which is how the
list of servers and the team menu say what is unread on them.

- What the account has loaded is in `accounts/` in the app's own folder, and
  pictures are in its cache. Signing out leaves a file in `left/` with the
  account's key, drops the session and then deletes both. While that file is
  there the account does not open, and the next start deletes what is left.
  Nobody can switch servers until the open one has signed out. When the server
  ends a session they stay, so signing in again is quick and drafts are kept.
- A file the user opens is in that cache too, in `opened/`, until the next start.
- A server may sit behind a proxy that wants an
  [authentication secret](https://docs.mattermost.com/deployment-guide/server/pre-authentication-secrets).
  The field for it shows once a server asks. The secret is kept with the
  session in the keychain and goes to that server only. When it changes, Home
  and the open conversation offer to enter the new one.
- GitLab, Google, SAML and the like sign in on the server's own page, in the
  phone's browser sheet. It uses the desktop app's way: the page opens
  `mattermost://…/login/desktop` with a token for this sign-in only. The sheet
  catches that address itself, so no other app can take the token. On Android
  only a browser with Auth Tab (Chrome 137 or newer) does that. For the others
  the manifest registers the address for the sign-in plugin's own activity
  (`CallbackActivity`), or signing in this way would not end there at all.
  Another app on the phone can register the same address, and Android then
  asks which one opens it, so keep that entry to this one path and register
  nothing else under it.
- A `matty://` or `mattermost://` link that another app opens leads to its
  message, channel or person, on whichever of the user's servers it is
  (`followFromOutside` in `lib/links.dart`, `arrive` in `src/account.rs`).
  Flutter hands it over as a route, so there is no plugin for it. Anyone can
  make such a link, so it only ever shows a place: `/login/desktop`, every
  other page and servers the user does not have are left alone. Android
  registers `mattermost://` only for the paths of those three places. An iPhone
  cannot be told paths, but its browser sheet gets the sign-in address before
  any app does.
- After three failed tries to connect, a line above the tabs says so. What the
  phone has stays readable.

## What the server asks of phones

An admin can ask more of phones than of computers, in the system console under
Mobile Security. The server sends it with its settings and only when its license
has it (`PhoneRules` in `crates/matty-api/src/capabilities.rs`). `lib/guard.dart`
does it on the phone, as Mattermost's own app does.

| Setting | What Matty does |
| --- | --- |
| Biometric authentication | Asks for Face ID, a fingerprint or the phone's passcode: before signing in, when the app starts, after five minutes away, and when another server opens that was not used for five minutes. A phone without a passcode does not get in |
| Jailbreak and root detection | Refuses such a phone |
| Prevent screen capture | Leaves the app out of screenshots, recordings and the app switcher |
| File downloads | Off: nothing opens but pictures, and nothing is shared |
| File uploads | Off: nothing can be attached |
| Secure file preview | PDFs, text and pictures open inside Matty, and nothing leaves it: no sharing, no public links |
| Watermark | Writes who is signed in, where and when across every screen |

- What the server said last is kept with the account in the keychain, so it
  also holds at the start and while the server is out of reach.
- `Guarded` in `main.dart` is above every screen, sheet and dialog. While it is
  shut nothing under it can be read, tapped or typed into.
- The phone's side is in `Guard.swift` and `Guard.kt`, over the channel
  `matty/guard`. An iPhone only leaves passwords out of screenshots, so the
  whole app is drawn inside a password's box. A simulator ignores that: try it
  on an iPhone.
- Matty does not know Microsoft Intune, what a company's phone management sets
  for apps, session attributes, or deleting what a phone has after it was
  offline for long, which Mattermost has not switched on yet.

## Sharing from other apps

Matty is in the phone's share sheet for text, links, photos and files. It asks
for a channel or a person, and opens the conversation with everything in its
box. Nothing is sent until the user does it. `lib/sharing.dart` asks for what
was shared over the channel `matty/share`, once someone is signed in.

- **Android** starts `ShareActivity` (`ShareIn.kt`), which hands over to the
  one `MainActivity` there is. Without it, each share would open a second
  Matty. Files are copied into the cache, up to the server's limits. Only
  `content://` addresses of other apps are read: anyone can make the intent,
  and a `file://` one or one of Matty's own providers could name its own data.
  A share waits in memory, so it is gone when Android closes Matty.
- **The iPhone** runs the extension in `ios/Share`, a program of its own. It
  copies everything into the app group both have (`Handover.swift`) and opens
  `matty://share`, which only tells Matty to look there. What nobody takes in a
  day goes. The sheet offers Matty for at most ten of a kind.
- The copies stay in `shared/` in the cache until the next start.
- What is shared is for the server the place was picked on. When another opens
  meanwhile, it stops and says so.
- `admit` in `crates/matty-model/src/attachments.rs` decides which files fit,
  for the desktop app as well.

The app group is `group.` and the app's identifier, and the extension's
identifier is the app's with `.share`. A simulator needs no signing for them.
To run on an iPhone, choose your team for all three targets in Xcode (Runner, Share and
Notify, which opens sealed notifications: [notifications.md](notifications.md)).

## Add something to the bridge

To show who is online, for example:

1. In `api/rows.rs`, add `online: bool` to `ChannelRow`.
2. In `session.rs`, handle the engine's change for it in `State::apply`, and
   fill the field in where the row is made. `matty_sync::ChangeSet` lists
   everything the engine reports.
3. Run `scripts/mobile bridge`. `channel.online` now exists in Dart.

For something the user does, add a function to `api/actions.rs` that sends one
of `matty_sync::Command`'s variants, then run `scripts/mobile bridge`.

Rules:

- **Decisions stay in Rust.** If Dart needs an `if` about Mattermost data (is
  this unread, what is this person called, may they delete this), it wants a
  field on a row instead.
- **What the user writes names its account.** Another can open while a screen
  closes, so a function that sends text or files takes the account's key and
  goes through `session::act_on`, which refuses when another is open. The
  screen says so with `MattyCore.moved`.
- **What takes long is `async`.** The others run one after another on one
  thread, so that two quick taps count in the order they were made. Reading a
  file there would hold up everything the user does next.
- **Only public types and functions go in `api/`.** The generator tries to
  bridge anything it finds there.
- **Commit the generated files**, and never edit them. CI fails when they don't
  match `api/`.
- The GPUI components of the desktop app are not used here; the phone app has
  its own widgets.

## What the bridge has

| Works | Not there yet |
| --- | --- |
| Signing in with a password (the server's own or AD/LDAP), a code, the server's own page or a token; staying signed in; more than one server, under the user's own names for them, with what is unread on each; what the server announces to everyone, and its terms of service; signing out; [what the admin asks of phones](#what-the-server-asks-of-phones): unlocking the app, no screenshots, no downloads and more | Microsoft Intune and phone management |
| The user's status, with their recent ones and any time to clear it at; availability, picture, name, username, email, job title and what an admin added to profiles, which also shows for others; light or dark; changing the password; the devices they are signed in on, and signing them out; deactivating the account; multi-factor authentication and personal access tokens; the apps they let act for them; what notifies them, and their keywords; how names, times, messages and unread channels show, on all their devices; the app's and the server's version, the server's own pages for help and terms, licenses and reporting a problem | |
| Teams, sections, channels, direct messages, with unread and mention counts; opening a channel at its first unread message; opening on the team used last; favorites, muting for a while or for good, and what a channel notifies the phone about; words marked in one channel's messages; sections made, renamed, sorted, muted, closed, moved and deleted on every device, and channels moved between them; joining a team that is open or with an invite link, making one, its name, icon, what it is for, who can join and its invite link, leaving one, who is in it, its admins, adding and inviting people, or guests to a few channels, and marking all of it read; user groups, who is in them, making and changing them | Notifying for the words of one channel: only the server sends notifications to phones |
| Browsing, joining, creating, renaming, archiving and leaving channels, reading archived ones and bringing them back, making one private or public, turning a group message into a private channel, their purpose, header, pinned messages, banner, bookmarks and the user's own links; who is in one, adding and removing people, choosing its admins; only what the user's roles allow | |
| Direct messages' last message and who is online, starting a new one, closing one; hiding someone's messages and those with a muted word | Keeping hidden people's messages from notifying the phone while the app is closed |
| Messages as formatted blocks, code in the colors of its language, the "New messages" line, older messages; who is typing; bots, integrations under the names and pictures they post with, and what an AI agent wrote; what is important or urgent, acknowledging what asks for it, and who did; messages that burn once read, with the time left | |
| Searching channels, people, messages and files, with the phone's own messages shown first or when the server does not answer, in one channel or every team, narrowed by day, person, channel and kind, and opening a message where it is; recent and pinned searches, and help with terms such as `from:`; saved messages; jumping to a day in a channel; a channel's files, by kind and sender, and public links to them | |
| Threads and following them, all or only the unread ones, marking one or all of them read; sending, bold, code, quotes and lists on selected text, slash commands with what the server suggests for them; people, groups, channels and emoji suggested while typing, a question before a message notifies many people or looks like a slip, and adding those a mention missed; drafts with their files, any emoji as a reaction, in the user's skin tone, and who reacted; the server's own emoji, adding and deleting them, saving, pinning, marking unread, reminders, editing, what a message said before and bringing it back, deleting, trying again what was not sent, forwarding to a channel or a person, moving one of the user's own messages or, where the server allows it, a whole thread to another channel, reporting to the reviewers; sending later, once or every week for a while, with a list of what waits; marking a new message as important or urgent and asking for acknowledgement, or notifying again and again until it comes; only what the user's roles and the server's limits on length and reactions allow | Sending when someone is back online |
| Activity: mentions of the user, by name, group or their own keywords, and followed threads with their newest reply; putting either away until later, marking a mention as done, pinning a thread to the top or marking it unread | |
| Private notes about people, channels and saved messages; saved messages marked as done or given a day to be done by; saved replies, made, changed, pinned to a channel and added to a message; own names and color tags for channels; hiding a channel from Home | Hiding notes while the screen is shared |
| Profile pictures, custom emoji; attaching photos and files within the server's limits, also from other apps' share sheets and to any of the user's servers, opening, sharing and saving them; cards from integrations with their buttons, menus and forms, and what they answer only the user; managing a team's webhooks, slash commands, bot accounts, OAuth apps and outgoing OAuth connections | |
| GIFs, where the server has its picker on; previews of links and quoted messages; joining a meeting from its link; links to people, channels, hashtags, messages, teams, their threads and invites open in the app, also on another server the user has, and from other apps, which offer to add a server that is not there yet; pictures written into a message; taking a preview off the user's own message | |
| Notifications while the app runs, with a reply and marking as read from them, and while it is closed once the server has [Matty's plugin](notifications.md): for an iPhone app someone built themselves now, and for the stores' apps on both once Karya Labs' push relay runs | Translations |

## The demo

"Try the demo" opens the workspace of the web demo. It is not in the app:
`src/demo.rs` gets `demo.sqlite.gz` (1 MB) from demo.karyalabs.dev, where
`scripts/web` publishes it, and keeps it in the app's cache. The next start
opens that one. Without a connection the sign-in screen says so. A newer Matty
opens an older demo; when the demo is too new for the app, it asks for an
update.

## Size

`scripts/mobile size` makes the release build for 64-bit Android phones and
says what is in it. Look before and after adding a package or a file.

- Give people an app bundle (`flutter build appbundle`), which Google Play cuts
  down to one kind of processor. `flutter build apk` puts three in one file; to
  hand one out, add `--split-per-abi`.
- A debug build is several times larger and says nothing about size.
- Release builds link the Rust side as a whole (`hook/build.dart`), and Android's
  packs the addresses in it (`crates/matty-mobile/build.rs`).
- Speed comes before size (Arya's decision, 29 December 2026). Do not build the Rust
  side with `opt-level = "z"`: it saves 1 MB, and syncing got about a tenth slower
  in the `bridge` bench of `matty-sync`.
- An empty Flutter app is 14.6 MB, of which Flutter's engine is 11.3.
- `--split-debug-info` keeps the names in Dart's stack traces out of the app.
  Keep the folder it writes: `flutter symbolize` needs it to read a crash.
- `LucideIcons.forceCompileTimeTreeShaking()` in `main.dart` leaves out the icons
  the app does not use. Without it six more fonts go in whole.

## Checks

`Check` runs the Rust side's lints with every other crate's. On a pull request
that touches the app or its bridge, the `Mobile` workflow runs `scripts/mobile
check`: the generated code is up to date, formatting, sizes and `flutter
analyze`. Beside it, `scripts/mobile test` runs the app's tests.

The tests in `apps/mobile/test` drive the real screens over the real Rust
library, against `apps/mobile/tool/server.dart`, a small stand-in for a
Mattermost server. Each one goes through a feature as a person would. Add to the
one that covers the feature you change, and write a new one for a bug that a
person would notice, not for how a widget is built. `flutter test
test/reading_test.dart` runs one file. The Rust side's tests are in
`crates/matty-mobile/src/tests`; the one named `a_real_server` signs in to the
server in `MATTY_TEST_SERVER`. Rules shared with the desktop are in
`matty-model` and tested there.

After a merge the same workflow builds both apps, each on a machine of its own:
`scripts/mobile build android` on Linux and `scripts/mobile build iphone` on a
Mac. Run the same commands to see on your computer what CI sees. They make
debug builds, the iPhone's for the simulator: that compiles all the code and
every plugin quickly and needs no signing. They do not open the app, and do
not cover what only a release does, such as shrinking the Android app or
signing. The builds for the app stores do
([mobile-release.md](mobile-release.md)).

### On Android phones, without having one

`scripts/android-walk` goes through the app on an emulator as a user would and
keeps a picture and a list of what is on screen at every step. The `Mobile`
workflow runs it on GitHub's machines, against a test server with made-up data,
on four phones: `new` (Android 16), `older` (11), `oldest` (7, small screen)
and `tablet` (15). For any branch:

```sh
gh workflow run mobile.yml --ref my-branch -f phones=all
gh workflow run mobile.yml --ref my-branch -f phones=new -f walks="channel files"
```

It takes about half an hour, and the pictures are in the run's `walk-*`
artifacts. `-f app_from=<run>` takes the app an earlier run built, for when only
the walks changed. A walk is a function in that script. It is no test: nothing
runs it on its own, and somebody has to look at the pictures.

## Licenses

The license page under About Matty lists every Rust crate in the app beside
Flutter's packages. It reads `apps/mobile/assets/rust_licenses.json`, which
`python3 scripts/mobile-licenses.py` writes from `Cargo.lock` and the crates'
sources. Run it after adding or removing a crate. `Check` fails when a crate is
missing from the list or is no longer in the app; a new version alone does not
fail it.

## Later

- **Notifications.** Mattermost's hosted push service only serves the official
  apps, so for those while Matty is closed a server needs [Matty's
  plugin](notifications.md). For the apps from the stores the plugin sends
  through Karya Labs' [push relay](../push-relay/README.md), which is written
  and tried but not running: that takes a key from Apple and a project at
  Google.
- **The GPUI phone layout** (`scripts/ios-sim`, `packaging/ios`) goes away once
  this app replaces it.
