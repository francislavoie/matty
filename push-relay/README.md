# Matty's push relay

Apple and Google deliver a notification only for whoever signed the app. So for
Matty from the App Store and Google Play, a Mattermost server's
[plugin](../server-plugin) hands each notification to this relay, which holds
Karya Labs' keys and hands it on. [docs/notifications.md](../docs/notifications.md)
says what it sees (not the notification, which is sealed for the phone) and what
the plugin asks of it.

It is one Cloudflare Worker, `worker.js`, without a database, without logs and
without anything to install.

**It is not running yet.** Putting it live takes the accounts and keys below,
which only the owner of Karya Labs has. Nothing in this repository deploys it.

## Trying it

```sh
node --test push-relay/*.test.mjs   # against stand-ins for Apple and Google
scripts/server-plugin live          # a real Mattermost server, the plugin, this relay, a stand-in for Apple
```

`node push-relay/serve.mjs 8098` runs it on your computer, with its settings in
the environment. `APNS_URL` and `FCM_URL` point it at stand-ins.

Not tried yet: a request from Cloudflare to Apple itself. Apple takes HTTP/2
only, which a Worker's `fetch` speaks to a host that offers it. The first thing
to do after step 3 is the check in step 4.

## Putting it live

Once, by the owner of the accounts. It costs nothing beyond the Apple
membership: Cloudflare's free plan takes 100,000 requests a day, and Firebase
Cloud Messaging is free.

### 1. A key from Apple

1. In the Apple developer account, open
   [Keys](https://developer.apple.com/account/resources/authkeys/list) and press
   the add button (+).
2. Name it "Matty push", select Apple Push Notifications service, press
   Configure, choose **Sandbox & Production**, and restrict it to the one topic
   `dev.karyalabs.matty` (Topic Specific). The App ID has to exist first:
   [mobile-release.md](../docs/mobile-release.md#once-apple).
3. Download the `.p8` file. Apple lets you do that once. Write down the key ID,
   and the team ID from Membership details.

Whoever has this file can send notifications to everybody's Matty. It goes into
Cloudflare in step 3 and nowhere else.

### 2. A project at Google

1. In the [Firebase console](https://console.firebase.google.com/), add a
   project, "Matty". Turn Google Analytics **off** when it asks.
2. Add an Android app to it with the package name `dev.karyalabs.matty`, and
   download its `google-services.json`.
3. Copy four values from that file into
   [`apps/mobile/android/app/push.properties`](../apps/mobile/android/app/push.properties),
   as the comment there says, and merge that. They are not secret. From then on
   builds of the Android app can be reached.
4. In Project settings > Service accounts, press Generate new private key. That
   JSON file is secret, and goes into Cloudflare in step 3 and nowhere else.

### 3. The Worker

In this folder, signed in to the Cloudflare account that has `karyalabs.dev`:

```sh
npx wrangler@4 deploy
npx wrangler@4 secret put APNS_KEY < ~/Downloads/AuthKey_XXXXXXXXXX.p8
npx wrangler@4 secret put APNS_KEY_ID          # asks for the ten characters
npx wrangler@4 secret put APNS_TEAM_ID
npx wrangler@4 secret put FCM_SERVICE_ACCOUNT < ~/Downloads/matty-firebase-adminsdk.json
```

The first command makes `push.karyalabs.dev` and its certificate. Either half
can wait: without Apple's three secrets it serves Android only, and the other
way round.

### 4. Check it

```sh
curl https://push.karyalabs.dev/v1/status
# {"apple":true,"android":true}

# A phone that does not exist. 410 means that Apple took the key and the
# request; 502 with a reason means that it did not.
curl -i https://push.karyalabs.dev/v1/send -d '{"platform":"apple","token":"'$(printf '0%.0s' {1..64})'","kind":"quiet","data":"AAAA"}'
```

Then install the plugin on a server, sign in with a TestFlight or Play testing
build, and have someone mention you while Matty is closed. After that, change
the two places that say it is not running: the top of `docs/notifications.md`
and the line about notifications in `docs/store-listing.md`.

### Later

- **A new key.** Make it, `secret put` it, check the status, and only then
  revoke the old one.
- **Someone floods it.** One address may send 1,200 a minute (`wrangler.jsonc`).
  Cloudflare's dashboard can block an address altogether.
- **Changing the code.** Merge it, then `npx wrangler@4 deploy` again. The
  secrets stay.
