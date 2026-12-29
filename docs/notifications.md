# Notifications on phones

While Matty runs, it notifies about new messages by itself, on any server. A
phone stops an app soon after it leaves the screen, and from then on the app
hears of new messages only through Apple or Google. For its own apps Mattermost
runs a push service, which delivers to those apps and no other. Matty needs a
small plugin on your Mattermost server instead. The plugin reaches the phones in
one of two ways:

| The app on your phones | How the plugin reaches it |
| --- | --- |
| Matty from the App Store or Google Play | Through Karya Labs' push service, sealed so that only the phone can read it. [Three steps](#the-app-from-the-stores). |
| An iPhone app you built and signed with your own Apple account | Straight to Apple, with a key of your own. [The longer guide](#an-app-you-built-yourself). |

This page is for whoever runs the server. [How it works](#how-it-works) is for
those who work on Matty.

**Where it stands.** What the app notifies by itself works without any of the
steps below. The plugin, the push service and the way between them are tried
with Mattermost 9.0 and 12.0 and stand-ins for Apple and Google. Nothing has
gone through Apple or Google themselves yet, nor to a real phone: Matty is not
in the stores yet, and **Karya Labs' push service is not running yet**. Until it
is, only an app you built yourself gets notifications while it is closed.

## The app from the stores

You need a Mattermost server you host yourself, 9.0 or newer, on Linux (x86-64
or ARM), a system admin on it, and a way out from the server to
`push.karyalabs.dev`, port 443. Mattermost Cloud does not take plugins of your
own.

1. [Get the plugin](#3-get-the-plugin) and [install it](#4-install-it). It
   needs no settings.
2. [Check the server's push setting](#6-check-the-servers-push-setting).
3. [Try it](#7-try-it).

### What the push service sees

Apple and Google deliver a notification only for whoever signed the app, so
one for the stores' app has to pass through a service that Karya Labs runs. It
is made to know as little as possible:

- **It cannot read notifications.** Each phone makes a key for each account
  and gives it to that account's server, over the connection the app has with
  it anyway. The plugin seals every notification with it: who wrote, the
  channel, the text, and how many are unread. The service, Apple and Google
  pass on something only that phone can open. What Apple gets beside it says
  "New message", which the phone replaces before anyone sees it.
- **What it does see:** the address your server sends from, which phone a
  notification is for (the name Apple or Google gave the app on it), when, how
  long it is to the nearest 256 bytes, and whether it is one to show or a quiet
  one. Apple and Google see the same.
- **It keeps nothing.** There are no accounts, no database and no logs. Your
  users are not known to it, and nothing has to be registered with it.
- Its code is in [`push-relay`](../push-relay) in this repository. You can run
  your own, for an app you sign yourself.

To send nothing through it, tick "Turn off Karya Labs' push service" in the
plugin's settings. The apps from the stores then notify only while they run.

## An app you built yourself

Apple ties a key to one developer team, and it can only send to that team's
apps. Karya Labs cannot hand its key out: whoever has it could send
notifications to everybody's Matty. So for an iPhone app that you signed, the
plugin uses a key of your own, and sends straight to Apple. Nothing passes
through Karya Labs.

An Android app that you built reaches Google only with a Firebase project of
your own: fill in `apps/mobile/android/app/push.properties`, run your own
[relay](../push-relay) with that project's service account, and enter its
address as the plugin's push service.

For the iPhone you need:

- a Mattermost server you host yourself, 9.0 or newer, on Linux (x86-64 or
  ARM). Mattermost Cloud does not take plugins of your own;
- a system admin on it, and someone who can change its configuration file or
  environment;
- a paid [Apple Developer Program](https://developer.apple.com/programs/)
  membership, in which you are the Account Holder or an Admin;
- a Mac with Xcode, to build the app;
- a way out from the server to `api.push.apple.com`, port 443, and for an app
  run from Xcode also to `api.sandbox.push.apple.com`. If it goes through a
  proxy, set `HTTPS_PROXY` in the server's environment.

### 1. Build the app

If the app on your phones is already signed by your Apple team, go on to
step 2.

1. Get the code and this Mac ready, as [mobile.md](mobile.md#run-it) says:

   ```sh
   git clone https://github.com/karyalabs/matty
   cd matty
   scripts/mobile setup
   ```

2. Open `apps/mobile/ios/Runner.xcworkspace` in Xcode. Select the Runner
   project, then the Runner target, then Signing & Capabilities.
3. Choose your team, and change the bundle identifier to one of your own, such
   as `com.example.matty`. This is your **app ID**. Push Notifications has to
   stay in the list of capabilities. Xcode registers the app ID with Apple.
   Then select the Share target, choose the same team, and give it the same
   identifier with `.share` at the end, such as `com.example.matty.share`. It
   puts Matty in the iPhone's share sheet. Do the same for the Notify target,
   with `.notify` at the end. All three share an app group, which is named
   after your app ID.
4. Plug in an iPhone and run `scripts/mobile run --release`. For other people's
   phones, run `flutter build ipa` in `apps/mobile`, and distribute the archive
   from Xcode's Organizer, through TestFlight or as you do your other apps.

### 2. Get a key from Apple

1. In your Apple developer account, open
   [Keys](https://developer.apple.com/account/resources/authkeys/list) and
   press the add button (+).
2. Name it, select Apple Push Notifications service, press Continue, and then
   Configure next to that service.
3. Choose the environment. Apps from the App Store and TestFlight use
   Production, and apps run from Xcode use Sandbox. Choose Sandbox & Production
   to have both.
4. Choose what the key is restricted to. Topic Specific with only your app ID
   is safest. Team Scoped also works, for all of your team's apps. If Apple
   gives a Topic Specific key only one environment, take the one your build
   needs.
5. Confirm, and download the `.p8` file. **Apple lets you download it only
   once.**
6. Write down the **key ID**, which Keys shows under the key's name, and the
   **team ID**, which is under Membership details in the account. Both have ten
   characters.

Treat the file as a password. Whoever has it can send notifications to your
app. Don't put it in a chat, an issue or a repository.

### 3. Get the plugin

Matty's releases do not have the plugin yet, so build it. On a Mac or on Linux
with Git, Python 3 and [Go](https://go.dev/dl/) 1.27 or newer:

```sh
git clone https://github.com/karyalabs/matty
cd matty
scripts/server-plugin build
```

This makes `target/server-plugin/matty-server-plugin-<version>.tar.gz`, one
file for both kinds of Linux server.

With a GitHub account you can also download it. Open the newest successful run
on master of the [Server plugin
workflow](https://github.com/karyalabs/matty/actions/workflows/server-plugin.yml),
download `matty-server-plugin` under Artifacts, and unzip it once. GitHub
deletes these after a while.

### 4. Install it

1. Let the server take plugins. This is off by default and cannot be changed in
   the System Console. In `config.json`, under `PluginSettings`, set
   `EnableUploads` to `true`, or set `MM_PLUGINSETTINGS_ENABLEUPLOADS=true` in
   the server's environment. `RequirePluginSignature` has to be `false`, as it
   is by default. Restart the server.
2. In the System Console, open Plugins > Plugin Management. Upload the
   `.tar.gz` file, and enable Matty notifications in the list below. On a
   command line this is:

   ```sh
   mmctl plugin add matty-server-plugin-<version>.tar.gz
   mmctl plugin enable dev.karyalabs.matty
   ```

3. You can turn `EnableUploads` off again. The plugin stays.

### 5. Enter the key

Only for an app you built yourself. In the System Console, open Plugins >
Matty notifications, and save:

| Setting | What goes in |
| --- | --- |
| Apple key | Everything in the `.p8` file, with its first and last line |
| Apple key ID | The key ID from step 2 |
| Apple team ID | The team ID from step 2 |
| App ID | The app ID (bundle identifier) of the app on your phones |

### 6. Check the server's push setting

In the System Console, open Environment > Push Notification Server. The plugin
hears of a notification only when the server would send one itself:

| Choice | Does Matty get notifications? |
| --- | --- |
| Do not send push notifications | No |
| HPNS, Mattermost's service with an uptime SLA | Only with a Mattermost license that includes it. Without one the server sends nothing at all. |
| TPNS, Mattermost's test service | Yes |
| A server you enter yourself | Yes |

If it already works for the official app, leave it. That app keeps getting its
own notifications as before.

### 7. Try it

1. As a system admin, open
   `https://chat.example.com/plugins/dev.karyalabs.matty/api/v1/status` in the
   browser you use Mattermost in, with your server's address.
   `{"ready":true}` means that the push service answers, or that Apple
   accepts your own key. Otherwise `relay_problem` and `problem` say what is
   wrong with each. The server's log says the same.
2. Close Matty on the phone, open it again, and allow notifications when it
   asks. It asks once the server is ready, so nobody is asked before.
3. Leave the app, and have someone else mention you in a channel.

## When it does not work

| What you see | What to do |
| --- | --- |
| Uploading is greyed out or refused | `EnableUploads` is off, or `RequirePluginSignature` is on. Restart after a change. |
| "cannot reach the relay at …" | Open the way out to `push.karyalabs.dev`, port 443. The plugin keeps trying, at most ten minutes apart. |
| "the relay at … has no keys for Apple or Google yet" | The push service is not ready. Nothing is wrong on your side. |
| The status is ready, but Matty on Android says it only notifies while it runs | That build of the app has no Google service in it, or the push service has no key for Google yet. |
| "the Apple key, its ID, the team ID or the app ID is missing in the plugin's settings" | For an app of your own, fill in all four and save. For the stores' app, empty the three about the key. |
| "the Apple key is not what is in a .p8 file from Apple" | Paste the whole file. |
| "Apple does not accept the key with this key ID and team ID" | One of the IDs belongs to another key or team, or the key was revoked. |
| "Apple does not accept the app ID … with this key" | The key is restricted to other apps, or belongs to another team than the app. |
| "cannot reach Apple's service" | Open the way out to `api.push.apple.com`, port 443. The plugin keeps trying, at most ten minutes apart. |
| The status is ready, but the app never asks | Quit the app and open it again. Someone who refused once has to allow it in the phone's Settings. |
| A notification says only "New message" | The iPhone could not open it: the account was signed out on that phone, or the phone was not unlocked since it was turned on. |
| The app asked, but nothing arrives | See the table in step 6. In the log, "Matty could not send a notification" says what Apple answered. `DeviceTokenNotForTopic` means that the app ID in step 5 is not that of the app on the phone. With an app run from Xcode the key needs Sandbox. |
| Some messages arrive and others don't | The server decides by each user's own settings. By default these are mentions and direct messages, and none while they look at that channel elsewhere. |

## Afterwards

- **What Apple sees.** With a key of your own, notifications pass through
  Apple with their text, as those of the official apps do. Site Configuration >
  Notifications > Push Notification Contents can leave the messages out. Those
  for the stores' app are sealed, as [above](#what-the-push-service-sees).
- **Updating.** Build the new version and upload it as in step 4. The settings
  and everybody's phones stay.
- **Changing the key.** Create a new one, save it in step 5, check the status,
  and only then revoke the old one in the Apple account.
- **Removing it.** Disable or remove the plugin in Plugin Management. Matty
  goes on without notifications while it is closed. Revoke the key if nothing
  else uses it.

## How it works

1. The server decides that a message is worth a notification, by the user's
   settings, as for the official app.
2. It tells its plugins (the `NotificationWillBePushed` hook, which says whom
   it is for from Mattermost 9.0 on) before it looks for the user's official
   apps.
3. For each phone the user has Matty on, the plugin picks the way. An iPhone
   app whose ID is the one in the settings gets it straight from Apple, with
   the server's own key. Any other app gets it sealed, through the relay. The
   official app's own goes out as before.

The plugin is in `server-plugin`, in Go, as Mattermost's plugins are. The relay
is in `push-relay`, a Cloudflare Worker.

### What the app tells the plugin

Both are under `/plugins/dev.karyalabs.matty/api/v1/` with the session's token,
like any request to the server.

| Request | Answer |
| --- | --- |
| `GET status?platform=…&app=…` | `{"ready": true}` when that app would get notifications now. For an admin also what the `problem` with the server's own key and the `relay_problem` are. Without the query, whether any app would |
| `PUT device` with `{"platform", "app", "key", "token", "sandbox", "account"}` | Any JSON object |

- `platform` is `apple` or `android`, and `app` what Apple and Google know the
  app as, such as `dev.karyalabs.matty`.
- `token` is what Apple or Google calls the app on this phone, and `sandbox`
  whether that is Apple's test service, as in development builds.
- `key` is 32 random bytes in base64 that the phone made for this account. It
  never leaves the phone except to this server. An Android phone has to send
  one, as nothing reaches it unsealed.
- `account` is the app's own name for the account. It comes back with each
  notification, because one phone can have accounts on several servers.
- The plugin keeps the device with the session that sent it, one for each
  session, and sends nothing once that session has ended, on the phone or
  anywhere else. It asks the server about the session each time.
- It forgets a device when Apple, Google or the relay says that the app is
  gone from it. When Apple says that the device has another app, the app ID in
  the settings may be wrong, so it forgets the device only if others got
  notifications with that app ID.

The app sends its device each time it starts, after signing in, and when
Google gives it a new token.

### What a notification holds, with the server's own key

```json
{
  "aps": {
    "alert": { "title": "Hiring", "body": "@cyd: Shall we call them?" },
    "sound": "default",
    "badge": 3,
    "thread-id": "<root or channel id>"
  },
  "matty": { "account": "…", "channel": "<id>", "root": "<id>", "post": "<id>" }
}
```

- The title and the text are the server's, so its setting for how much a
  notification says (Site Configuration > Notifications in the System
  Console) counts here.
- `root` is empty unless the message is a reply and the user has threads
  collapsed. It and `channel` name the conversation the message shows in.
- When the user reads a conversation on another device, the notification has
  `"content-available": 1` and no alert, and `matty` has `"read": true`. The
  app takes that conversation's notifications off the phone. iOS delivers
  these when it sees fit.
- `badge` is what the server counts. The app counts again when it opens, with
  every server on the phone.
- Texts are cut at 500 characters, and `:tada:` becomes 🎉.

### What a sealed one holds

The words are JSON, with spaces after them up to the next 256 bytes:

```json
{
  "v": 1, "type": "message", "account": "…",
  "channel": "<id>", "root": "<id>", "post": "<id>", "reply": "<id>",
  "title": "Hiring", "body": "@cyd: Shall we call them?", "sound": true, "badge": 3
}
```

- `type` is `message`, `clear` (the conversation was read elsewhere; it has
  `account`, `channel`, `root` and `badge`) or `badge` (only `account` and
  `badge`). A phone ignores what it does not know.
- `reply` is the message an answer goes under, for Reply in the notification.
- They are sealed with the account's key, AES-256-GCM, a random nonce of 12
  bytes in front and the tag of 16 at the end, all in base64. A text that would
  not fit into Apple's and Google's 4 KB is cut further.
- The phone takes the account from the key that opens it, not from the words,
  so no server can speak for an account on another.

### What the plugin tells the relay

| Request | Answer |
| --- | --- |
| `GET /v1/status` | `{"apple": true, "android": true}`: which phones it has keys for |
| `POST /v1/send` with `{"platform", "token", "sandbox", "kind", "id", "data"}` | 200 when Apple or Google took it, 410 when the app is gone from that phone, 503 or 429 to try again, anything else when it is refused |

`kind` is `alert` for a message and `quiet` for the rest, `id` lets a later one
replace an earlier one, and `data` is the sealed text. The relay sends Apple

```json
{ "aps": { "alert": { "body": "New message" }, "sound": "default", "mutable-content": 1 }, "m": "<data>" }
```

or, for a quiet one, `{"aps": {"content-available": 1}, "m": "<data>"}`, and
Google a message with nothing but `{"data": {"m": "<data>"}}`. It needs no
sign-in: it only sends to the stores' app, only something that app's phone has
to open with a key the sender needs to have, and at most 1,200 a minute from
one address. [push-relay/README.md](../push-relay/README.md) says how it is
set up.

### Testing it

`scripts/server-plugin check` runs the plugin's tests and the relay's, and
`scripts/server-plugin live` tries the built file in a new Mattermost server in
Docker, sending with its own key to a stand-in for Apple, and through the relay
(run with Node) to the same stand-in. CI does both, with the oldest server
version the plugin is for and the newest. `MATTY_APNS_URL` in the server's
environment is where the plugin finds that stand-in. `ios/RunnerTests`, the
plugin's tests and `scripts/android-walk` (`closed`, with a debug build) all
open the same sealed message.

### On the iPhone

`apps/mobile/lib/notifications.dart` follows the accounts, and
`ios/Runner/AppDelegate.swift` talks to iOS for it. `ios/Notify` is the
extension that iOS runs for each sealed notification, also while Matty is
closed: it opens it with the account's key and puts the words in. The keys are
in a file that the app and the extension share, which stays out of backups.

- For a server without the plugin, the app makes the notifications itself while
  it runs. `src/notices.rs` in `crates/matty-mobile` decides about each message
  and reaction with the desktop app's rules (`crates/matty-notify`) and the
  user's settings for phones.
- The user is asked for permission the first time a server with the plugin is
  open or there is something to notify about, not before. Notifications under
  You says so when the phone does not let Matty notify, and opens its settings.
- The conversation on screen makes no sound and shows no banner; the others do.
- Tapping one opens the message in its channel or thread, on its server.
- Signing out ends the session, and with it the notifications, and takes those
  already here off the phone, with the account's key. When the server cannot be
  reached, the app takes none for any account until it has told it, so nobody
  reads on in the account of someone who left. It keeps trying, but after a
  week the other accounts get theirs again. A server that is out of the phone's
  reach for longer than that and can still reach Apple could then show some for
  the account that left; a sealed one says only "New message" by then.
- One the app made itself, and a sealed one, has Reply, which answers in the
  message's thread, and Mark as read. The phone's side keeps what was asked
  until the app has taken it, so it is not lost when the app was closed
  meanwhile. One sent with the server's own key has neither.

### On Android

`Notifications.kt` does for Android what `AppDelegate.swift` does for the
iPhone, and `Push.kt` takes what servers send through Google (Firebase Cloud
Messaging), also while Matty is closed. Google gets only sealed messages
without anything to show, and the app opens and shows them itself.

- A build without the four values in `android/app/push.properties` has
  Firebase turned off, and notifies only while it runs. Notifications under You
  says so. The values name Karya Labs' Firebase project, which only the relay
  can send through.
- Google hears of the phone only once an account's server can send to it, and
  forgets it when the last account leaves.
- Android 13 and newer ask the user once whether Matty may notify them.
- A conversation has one notification, with its newest messages in it.
- A reply written after Android closed Matty is sent when it is next opened, and
  the notification says so.
