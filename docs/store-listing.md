# The phone app in the stores

What to paste into App Store Connect and the Play Console, and what to answer. How the
builds are made is in [mobile-release.md](mobile-release.md). Change this page together with
the app: both stores can remove an app whose answers are wrong.

## Names

| Field | Text | Limit |
| --- | --- | --- |
| Name, both stores | Matty: Team Chat | 30 |
| Subtitle, Apple | Fast chat on your own server | 30 |
| Short description, Google | A fast, open source chat app for the Mattermost server your team runs. | 80 |
| Category | Business | |
| Price | Free, without purchases or ads | |

- Two other apps in the App Store are called just Matty, and Apple wants every name to be
  its own. The name under the icon stays Matty.
- "Mattermost" is in neither the name nor the subtitle. Apple's
  [guidelines](https://developer.apple.com/app-store/review/guidelines/) (2.3.7 and 4.1) and
  [Mattermost's trademark rules](https://mattermost.com/trademark-standards-of-use/) both
  forbid it without permission. The description says what the app works with.

## Links

| Field | Address |
| --- | --- |
| Privacy policy | `https://karyalabs.dev/matty/privacy#phone` |
| Deleting an account, Google | `https://karyalabs.dev/matty/privacy#delete` |
| Support, Apple | `https://github.com/karyalabs/matty/issues` |
| Marketing, website | `https://karyalabs.dev/matty/` |

Google shows a support email address to everyone, and Apple wants an easy way to reach the
makers. The owner of the accounts chooses that address.

## Description, both stores

```text
Matty is a fast, open source chat app for teams that run their own Mattermost server. Sign in with the account you already have, and your teams, channels, threads and direct messages are there.

FAST AND CALM
• Opens to your messages right away, also without a connection
• Standard, familiar screens: Home, Messages, Activity and You
• Light and dark, at the text size your phone is set to

EVERYTHING YOUR TEAM USES
• Channels, direct and group messages, and threads you can follow
• Reactions with your server's own emoji, GIFs where your server offers them, mentions, and drafts that wait for you
• Photos and files, also from other apps' share sheets
• Search across messages, files, people and channels
• Scheduled messages, reminders, saved messages and message priority
• Slash commands and cards from your integrations

SEVERAL SERVERS
• Stay signed in to more than one, and see what is unread on each
• Sign in with a password, a code, or your company's own sign-in page

YOURS
• No ads, no tracking and no analytics. Matty talks to your servers, and we get nothing
• Your sign-in is kept in the phone's secure storage
• Follows your administrator's rules for phones, such as unlocking with a fingerprint or face
• Open source: read the code or report a problem on GitHub

GOOD TO KNOW
• You need an account on a Mattermost server. No server yet? Try the demo from the first screen.
• Matty notifies you while it is running. It can't yet while your phone has it closed.

Matty is made by Karya Labs. It is an independent app, not made or endorsed by Mattermost, Inc. Mattermost is a trademark of Mattermost, Inc.
```

Change the line about notifications once Karya Labs' push relay runs
([push-relay/README.md](../push-relay/README.md)): until then no server's plugin can reach
the stores' apps. Then it reads:

```text
• Matty notifies you while it is closed too, once your server's administrator has added Matty's small plugin. Your server seals each notification so that only your phone can read it.
```

and under Permissions in the notes for the reviewers: "Notifications: messages and mentions."

**Promotional text, Apple** (170):

```text
A fast, open source chat app for the server your team already runs. No ads, no tracking, and a demo to try before you sign in.
```

**Keywords, Apple** (100):

```text
messenger,work,self-hosted,open source,channels,threads,messages,collaboration,business,secure,group
```

**What's new, version 1.0:**

```text
The first version of Matty for phones.
```

## Notes for the reviewers

Apple rejects an app with a sign-in it cannot get past, and takes a demo instead of an account
only [with approval](https://developer.apple.com/app-store/review/guidelines/#app-completeness).
So both stores get an account on a server with made-up data (`scripts/dev-server` and
`scripts/seed.py` make one; it needs a public HTTPS address and a password of its own), with the
demo as the second way in. Fill in the three blanks. The review contact's name, phone number and
email address go in their own fields.

```text
Matty is a client for Mattermost, the open source chat server that companies host themselves. Like a mail app, it has no accounts or server of its own: people sign in to their company's server with the account they already have there.

TO SIGN IN
1. Server address: ________
2. Continue, then enter username ________ and password ________
Everyone and everything on that server is made up.

WITHOUT AN ACCOUNT
Tap "Try the demo" on the first screen. It opens a made-up workspace with every main screen. Nothing you do in it leaves the phone.

CONTENT AND SAFETY
The content is what colleagues write to each other on their own private server. Its administrator decides who gets in, and can delete messages and remove people. In the app:
• Hold a person's direct message, or open their profile, to hide their messages.
• Hold a message to report it, where the server has content review turned on.
• You > About Matty > Report a problem reaches us.

ACCOUNTS
An account is made by the server's administrator, or on the server's own web page. You > Security > Deactivate account closes it, where the server allows it.

PERMISSIONS
Camera and photos: to attach pictures and videos. Microphone, on the iPhone: the sound of those videos. Local network: many servers are on an office network. Face ID: only when the server's administrator asks for it. Notifications: messages and mentions, while the app runs.

Matty is open source: https://github.com/karyalabs/matty
Mattermost is a trademark of Mattermost, Inc. Matty is independent of it.
```

Google asks for the same sign-in under App access. Add a second entry there for the demo.

## Apple's questions

**App privacy: Data Not Collected.** Apple means data that
[the makers or their partners can get at](https://developer.apple.com/app-store/app-privacy-details/).
Karya Labs gets none, and the servers are the user's. The app's privacy file says the same.
The push relay does not change that: what passes through it is the name Apple gave the app on a
phone and a notification it cannot read, it hands both on at once, and it keeps neither. Apple
counts only what is kept longer than it takes to answer the request.

**Age rating.** Yes to messaging and chat, and to user-generated content. No to unrestricted web
access (links open in the phone's browser), advertising, gambling, contests and loot boxes. None for
every kind of violent, sexual, medical, drug or frightening content.

**Content rights.** The app shows content from others, and has the right to: it is the user's own.

**Encryption.** Yes, it uses standard algorithms that are not Apple's: the Rust side brings its own
TLS. Opening sealed notifications uses Apple's own (CryptoKit), which changes nothing here. For that Apple asks for
[no papers, except a French declaration](https://developer.apple.com/help/app-store-connect/reference/app-information/export-compliance-documentation-for-encryption)
when the app is sold in France. So leave France out of the countries at first, or file that
declaration. Until the answer is settled, `ITSAppUsesNonExemptEncryption` stays out of `Info.plist`,
and App Store Connect asks for each build. The United States may also want a
[yearly report](https://developer.apple.com/documentation/security/complying-with-encryption-export-regulations)
by email. That is for the owner of the account to judge.

**Trader status.** The European Union makes Apple and Google ask whether the seller is a trader. A
trader's address, phone number and email are shown in the store there.

## Google's questions

**Data safety.** Google counts everything that leaves the phone,
[wherever it goes](https://support.google.com/googleplay/android-developer/answer/10787469), so here the
servers do count:

| Question | Answer |
| --- | --- |
| Does the app collect or share user data? | It collects |
| Is all of it encrypted in transit? | No. It is, unless someone types an `http://` address, as for a server at home |
| Can people ask for their data to be deleted? | Yes, at the address above |
| Name, email address, user IDs | Collected, required, for app functionality and account management |
| Other in-app messages | Collected, required, for app functionality |
| Photos, videos, files and docs | Collected, optional, for app functionality |
| Search history in the app | Collected, optional, for app functionality |
| Is any of it shared? | No. The user sends it, and expects it to go there |
| Device or other IDs | Not collected, until a build has Firebase turned on (`android/app/push.properties`). From that build on: collected, required, for app functionality. It is the installation ID and token that Firebase gives the app on a phone ([what Firebase collects](https://firebase.google.com/docs/android/play-data-disclosure): Cloud Messaging and Installations) |
| Location, contacts, finances, health, browsing, crash logs, advertising | Not collected |

**Content rating.** Category: social and communication. People can talk to each other and exchange
content: yes. Sharing one's location, buying things, violence, sexual content, gambling: no.

Google keeps that ID, and the user's server and the push relay use it to address the phone. The
relay keeps nothing, and the notifications that pass through it and Google are sealed for the
phone, so "Other in-app messages" stays as it is: collected by the user's server, shared with
nobody.

**Everything else.** Ads: no. News, health, finance or government app: no. Audience: 18 and over, since
it is for work; that also keeps it out of Google's rules for families. Advertising ID: not used.

## Pictures

| Store | What | Size |
| --- | --- | --- |
| Apple | iPhone, 1 to 10 | 1320 × 2868 |
| Google | Phone, 2 to 8 | 1080 × 1920 or larger, 9:16 |
| Google | Icon | 512 × 512 |
| Google | Feature graphic | 1024 × 500 |

The App Store gets it for the iPhone only at first (`TARGETED_DEVICE_FAMILY` in the Xcode project). It
opens on an iPad too, at the size of a phone. The app has a layout for tablets, which Android tablets
get, but nobody has tried it on a real iPad. Offering it there also takes pictures of 2064 × 2752, and
an app that was once offered for the iPad
[has to keep running there](https://developer.apple.com/library/archive/qa/qa1623/_index.html).

They show the demo's made-up workspace, never a real one, and are not kept in this repository. To
make them again, run the Mobile workflow with the box for pictures ticked, unpack its two artifacts
into `shots/iphone` and `shots/android`, and run `scripts/store-pictures frame shots pictures`. What
each picture says is at the top of that script.
