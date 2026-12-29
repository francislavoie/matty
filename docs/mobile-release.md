# Releasing the phone app

The app is not in a store yet. This page says how its builds are made and what a
person has to do. The texts and answers for both stores are in
[store-listing.md](store-listing.md).

**Nothing in this repository uploads or submits the app.** CI makes the files, and
a person hands them to the stores.

## Make a release

1. Raise `version` in `apps/mobile/pubspec.yaml` and in `lib/about.dart`, and merge
   that. `scripts/mobile check` fails when the two differ.
2. In Actions, open [Mobile](https://github.com/karyalabs/matty/actions/workflows/mobile.yml),
   press Run workflow on master and tick the box for the stores.
3. Download the two artifacts from the run. GitHub deletes them after 90 days.

| Artifact | What to do with it |
| --- | --- |
| `matty-android-<build>` | Upload the `.aab` in the Play Console, in a testing track first. |
| `matty-iphone-<build>` | Drop the `.ipa` on Apple's [Transporter](https://apps.apple.com/app/transporter/id1450874784) on a Mac. It shows in TestFlight a few minutes later. |

Each has a `symbols` folder too. Keep it with the build: without it nobody can read a
crash (`flutter symbolize`).

The build number is that of the workflow's run, so it always rises, as both stores
want. A run off master, or before the keys below exist, still makes both apps, but
Google Play refuses that bundle and the iPhone one is an unsigned archive. That is how
to try a change to all this.

`scripts/mobile release android` and `scripts/mobile release iphone` do the same on your
own computer, with `MATTY_BUILD` set to a number.

## Once: Apple

It takes the paid developer account that signs the Mac app, and its Account Holder or an
Admin.

1. Under [Identifiers](https://developer.apple.com/account/resources/identifiers/list),
   register an App Group, `group.dev.karyalabs.matty`.
2. Register three App IDs there: `dev.karyalabs.matty` with App Groups and Push
   Notifications, and `dev.karyalabs.matty.share` and `dev.karyalabs.matty.notify` with
   App Groups. Press Configure next to App Groups in all three and choose the group.
   `.share` puts Matty in the share sheet, and `.notify` opens the notifications that
   come sealed while Matty is closed.
3. In [App Store Connect](https://appstoreconnect.apple.com/access/integrations/api), make
   a team key with the **Admin** role. The one that notarizes the Mac app will not do
   unless it is an Admin's: only that role may use the certificate that Apple keeps for
   signing.
4. Give it to this repository. `gh` asks for each value, except the file:

   ```sh
   gh secret set APPLE_STORE_KEY_P8 --repo karyalabs/matty < ~/Downloads/AuthKey_XXXXXXXXXX.p8
   gh secret set APPLE_STORE_KEY_ID --repo karyalabs/matty
   gh secret set APPLE_STORE_KEY_ISSUER --repo karyalabs/matty
   gh variable set APPLE_TEAM_ID --repo karyalabs/matty
   ```

5. In App Store Connect, add a new app: iOS, the name in
   [store-listing.md](store-listing.md), English, bundle ID `dev.karyalabs.matty`, and
   `matty-ios` as the SKU.

## Once: Google

1. Open a [Play Console](https://play.google.com/console/signup) account. An account for an
   **organization** asks for a D-U-N-S number. A **personal** one made after 13 November
   2023 can only publish after 12 people have tested the app for
   [14 days in a row](https://support.google.com/googleplay/android-developer/answer/14151465).
2. Make the upload key, and keep the file and its password somewhere safe:

   ```sh
   keytool -genkeypair -keystore ~/matty-upload.p12 -storetype PKCS12 -alias upload \
     -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=Karya Labs"
   base64 < ~/matty-upload.p12 | gh secret set ANDROID_UPLOAD_KEYSTORE --repo karyalabs/matty
   gh secret set ANDROID_UPLOAD_PASSWORD --repo karyalabs/matty
   ```

3. Create the app in the Play Console and leave Play App Signing on. Google then holds the
   key that phones check, and a lost upload key can be replaced.

## Once: notifications while the app is closed

The stores' app gets them through a relay that Karya Labs runs, with a key from Apple and
a Firebase project at Google. [push-relay/README.md](../push-relay/README.md) has the steps.
Until then both apps notify only while they run, and nothing else about a release changes.
The Android app has to be built after the Firebase values are in
`apps/mobile/android/app/push.properties`.

## What the stores check in the app

- **Apple's privacy file** is `ios/Runner/PrivacyInfo.xcprivacy`: no data collected, no
  tracking, and why the Rust side asks for file dates, elapsed time and the kind of disk.
  Apple wants it beside each library it is about, so `scripts/mobile release iphone` copies it
  into the bundle that Flutter makes for the Rust library. An archive made in Xcode lacks that
  copy.
- **The iPhone only.** The app is not offered for the iPad yet; [store-listing.md](store-listing.md#pictures)
  says why.
- **Android versions.** Google Play takes updates that target Android 16 (API level 36), which
  Flutter sets. Raise Flutter when Google raises that, each August.
- **16 KB pages.** Every 64-bit library has to be aligned to them. NDK 28 does that.
- **The icon** on Android is `mipmap-anydpi-v26/ic_launcher.xml`, drawn from the mark in
  `packaging/icons`. The PNGs are for Android 7.
