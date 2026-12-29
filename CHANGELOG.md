# Changelog

Every release of Matty, newest first. A release PR adds the entry and bumps
`version` in `Cargo.toml` in the same commit; merging it publishes the
release ([docs/releasing.md](docs/releasing.md)). The entry becomes the top
of the GitHub release notes. Headings follow
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/): Added, Changed,
Fixed, Removed.

## [Unreleased]

### Fixed

- In a browser, a start that fails, as when the download is cut short, is tried once more by itself. If that fails too, the page says so with a **Reload** button, where it showed the browser's error and nothing to press. It also leaves the kept files of other pages on the same host alone.
- In a browser, a file larger than the server takes is refused at once by its name and size. Matty read all of it into memory first, 300 MB for a 300 MB file, and a file of a few gigabytes was dropped without a word.

## [1.6.0] - 2026-12-30

A link in a message can no longer add people to a channel, and a link to a reply opens its thread. Matty notices a network that stopped answering much sooner, so messages and files no longer hang on one, and you can copy links as `mattermost://` app links.

### Added

- **Settings › Messages › Copy links as** can make the links you copy `mattermost://` links, which open in Matty or the Mattermost desktop app instead of the browser. It covers links to messages, threads and channels, and the copies that hold one, such as **Copy as quote**. Web link stays the default. A `mattermost://` address typed in a message is now a link too, as in the Mattermost web app.

### Fixed

- In a browser, Matty no longer asks for permission to send notifications at your first click, which met visitors to the demo and people at the sign-in card. The welcome card and **Settings › Notifications** ask, when you choose **Allow notifications**.
- In a browser, a connection that died without a word, as after the laptop slept or moved to another network, is found out within about 7 seconds of the tab being shown again or the browser saying the network changed. New messages could wait for most of a minute.
- In a browser, what opens a window of its own is no longer offered, since a tab has none and it did nothing: the thread's **Open in new window** button, the same in the message, Threads and sidebar menus, and its shortcuts. A middle click on a channel and Ctrl+Enter in the quick switcher open the channel in split view there.
- In a browser, the quick switcher's hint for Enter shows the word, where it drew an empty box.
- In a browser, two tabs of Matty no longer undo each other's settings. A theme, zoom or any other setting changed in one tab shows in the other at once, where the other tab's next save put the old value back. Signing out or in in one tab does the same in the others, where an open tab could bring a signed-out account back.
- In a browser, signing in to a server that accepts the page but doesn't let it read the session says what the server's admin has to change. It said the server sent something Matty couldn't read. An `http://` address typed on an https page says to use the `https://` one.
- In a browser, saving a file that takes more than half a minute to arrive no longer fails.
- In a browser, **Ctrl+V** (**Cmd+V** on a Mac) pastes a screenshot or copied picture into the message as an attachment, where it did nothing. Pasting text no longer makes the browser ask for permission to read the clipboard, or show a Paste button first in Firefox, and a web address pasted over selected words links them as in the desktop app. **Paste as plain text** (Ctrl+Shift+V) and Shift+Insert work there too.
- A link in a message can no longer add people to a channel when you click it. Only the server's own offer, under its notice that somebody you mentioned isn't in the channel, does that. Thanks to @jdpanderson.
- A link to a reply opens its thread, at the reply, as the Mattermost web app does. It used to open only the channel, which doesn't show replies. **Jump** on a quoted reply does the same.
- In Compact display, long messages wrap instead of being cut off at the right edge. The name stays on the first line of the message, also when the message has a code block. In a narrow thread the text goes under the name.
- File cards on a message that don't fit beside each other go on the next line, where the last one was cut off in a narrow window.
- Undoing something right after you did it, such as saving a message, pinning it, reacting to it or setting a status, now always sticks. The two could reach the server in the wrong order.
- On a network that takes everything and answers nothing, such as in a lift or behind a stuck VPN, Matty says it is offline about 15 seconds after you send a message. It took a minute.
- A file that is being uploaded or downloaded when the network stops answering no longer hangs for up to 30 minutes. An upload says that it failed as soon as Matty is connected again, or after a minute and a half, and a download after 30 seconds. Either can be tried again.
- A closed direct message that you open before Matty has connected stays in the sidebar. It used to close again.
- A message you send after your session has ended goes once you have signed in again. It used to say **Not sent**.
- When your computer leaves a network while another one is up already, such as when you unplug a cable, new messages come again within seconds. It could take a minute.
- Before Matty has reached the server, a channel no longer says that it starts at the oldest message kept on this device.
- After you move to another network, a message that was on its way goes again within about 10 seconds, where it could wait for 30.
- On Windows, the buttons at the top of the image viewer (zoom, Close and the others) take clicks. Only Escape closed the viewer. Thanks to @crea7or.

## [1.5.0] - 2026-12-27

Matty starts and catches up much faster where it used to wait: on a slow connection, behind an office firewall, with a locked keyring, or on an old disk. Big threads open with their replies in place, GIFs no longer freeze the web app, and Matty can sign in to servers that ask for an authentication secret.

### Added

- Matty on macOS, Windows and Linux can connect to a server behind a proxy that asks for an [authentication secret](https://docs.mattermost.com/deployment-guide/server/pre-authentication-secrets). It asks for the secret when you add the server, keeps it in the system's password store, and asks again when it changes. **Settings › Servers** has it too. A browser can't send the secret, so the web app can't connect to such a server, and for browser sign-in the proxy has to let the sign-in pages through.
- Drag the line between the Threads list and the open thread to make either one wider. Matty keeps the width. Thanks to @crea7or.

### Changed

- A thread shows its replies, faces and custom emoji the moment it opens. They used to arrive in steps after the click, slowest on a slow connection. Matty now fetches them while the pointer rests on the thread's replies, or, for the newest message, once you have been in the channel for half a second.
- On a slow connection, **Go to the first message**, jumps to an old message and long lists of people load about three to five times faster.
- If you are in many teams, Matty loads your channels with far less data, and several times faster on a slow connection.
- Messages you missed arrive sooner after launch on servers with many custom emoji. They used to wait for the whole emoji list.
- Avatars, custom emoji and thumbnails show without waiting for the disk, which is much faster on a hard disk.
- A screenshot you paste on Windows is sent as a PNG with the same pixels. It used to be a bitmap of 33 MB for a 4K screen.
- On Linux, Matty no longer opens every font file at each launch. With an old hard disk or many fonts, the window comes much sooner.
- On Linux, typing in Japanese, Korean, Arabic and other scripts no longer gets slow in a long message when their Noto fonts aren't installed.
- Matty uses less power when nothing happens: on Linux with X11, and on Windows while it is minimized or in the tray.
- On Windows without a graphics card, such as over remote desktop, Matty repaints only the part of the window that changed.

### Fixed

- In the web app, a GIF no longer freezes the page while it loads.
- Matty shows its window and your saved messages when the system's password store is still locked. It showed no window until you typed the keyring's password.
- On Windows, saved messages show at once when a firewall blocks the check of the server's certificate. Channels stayed empty for the first 5 seconds after each launch.
- On Linux, right-clicking a misspelled word no longer freezes Matty for a moment, most of all in German and French.
- After you pick a channel with Ctrl+K or Cmd+K, the caret stays in the message box while the channel loads, so typing, Up and Shift+Up work at once. The box could give way to "This channel is read-only" for a moment, and lose the caret.
- Dragging a channel into Favorites no longer leaves a copy in its original folder after the sidebar syncs. Thanks to @ruttybob.
- The title of an open thread lines up with the channel name beside it.
- A library Matty draws its window with is updated to fix known memory-safety flaws.
- On Linux, another program could cut Matty off from D-Bus with one unusual message, so that notifications, the tray icon and the keyring stopped working until a restart (RUSTSEC-2026-0724).

## [1.4.0] - 2026-12-26

PDF attachments open inside Matty on macOS, Windows and Linux. GIFs and pictures show much sooner, a damaged GIF no longer keeps a processor core busy, and screen readers get the whole window again. Matty also comes back faster and more reliably after a dropped connection.

### Added

- PDF attachments open inside Matty on macOS, Windows and Linux. Click a PDF to scroll through its pages, zoom, search with Ctrl+F or Cmd+F, follow its links, copy its text, print it (on macOS and Linux) and fill in its form fields, then save a copy. A list beside the pages shows small pictures of them and the outline. **Download** is still one click away on the file and in the viewer. On the web, PDFs open as before. Thanks to Francis Lavoie, whose own viewer this builds on.
- More links to your server open in Matty: a group message, a team's home or Threads page, the server's own page, and the link in a notification email. Links in a preview card or on a profile open here too, as they do in a message.
- Matty can be built to take web links from other apps on macOS, so that a link to your server clicked in Mail opens in Matty and every other link goes on to the browser you pick. The downloads don't have this turned on; `docs/DESIGN.md` says how to build it (#2458).

### Changed

- A GIF shows its first frame at once instead of a grey box until all of it is read. For a long screen recording that took about 7 seconds.
- The pictures on screen load first when you open a channel. They used to share the line with every other picture in it.
- GIFs and animated emoji play with far less work, because the messages around them are no longer drawn again for each frame. A GIF that asks for 10 milliseconds or less a frame now plays at the speed browsers give it.
- Moving the window no longer draws everything in it again.
- On a Linux computer without a usable graphics card, such as a virtual machine or a remote desktop, Matty repaints only the part of the window that changed.
- After an outage, sending a message or opening a channel reconnects at once. It could wait up to 30 seconds.
- An update you put off with **Later** is downloaded once, not again at every launch.
- Chrome and Edge start the web app faster after a small update.

### Fixed

- A GIF that is damaged or cut short no longer keeps a processor core busy.
- On Linux with Wayland, Matty starts on computers without a working Vulkan driver, and uses the graphics card there. It failed with "Failed to create surface", or drew everything on the processor.
- Screen readers get the whole window again. The sidebar and the messages were often missing.
- New messages arrive when the first of a server's addresses doesn't answer, for example where IPv6 is broken. Matty said "Connection lost. Reconnecting…" for good.
- After a dropped connection, messages are no longer missing from the middle of a channel, a deleted message no longer comes back, and unread counts are corrected.
- Adding a channel to Favorites takes it out of the folder it was in, as in the web app. It stayed in both, and the sidebar showed it twice.

## [1.3.2] - 2026-12-25

Matty no longer freezes on code made to be slow to color, small pictures are sharp again, and the web app comes back when the browser's graphics crash. It is also much faster when you are in many channels or a message holds a big table.

### Changed

- The sidebar is much faster when you are in many channels: it draws the channels in view instead of all of them. With 300 channels, moving over it, scrolling it and Alt+Up and Alt+Down no longer lag.
- After a dropped connection, Matty catches up in a few requests however many channels you're in, instead of one for each channel.
- A new message takes far less work when you're in many channels, also while the window is hidden.
- Messages with big tables scroll and open much faster. A long table made every step of scrolling slow, also the rows hidden behind **Show more**.
- Menus and long suggestion lists open and scroll more smoothly.

### Fixed

- On Linux with Wayland, Matty's window no longer freezes when the graphics driver resets.
- A message's action bar no longer stays shown after you scroll with the pointer resting on it.
- The web app comes back by itself when the browser's graphics crash. The page stayed blank until you reloaded it.
- Copy in a text field takes that field's selection.
- A message with code made to be slow to color can no longer freeze Matty for seconds. The part that takes too long stays plain.
- Clicking a slider or radio button with the mouse no longer draws the keyboard focus ring.
- Attaching a long or wide picture, such as a screenshot of a whole page, shows a sharp thumbnail again.
- Custom emoji are sharp again with a larger text size and when you point at them.
- Attaching a file from a network folder that doesn't say how long its files are no longer sends an empty file.
- A misspelled @mention in a thread reply now asks **Did you mean @…?** before it goes, as in the channel. Threads and channels in their own window ask too.
- Starting to edit another message, or going to another channel, no longer loses what you typed in the edit you left. Editing that message again goes on from there, until you quit Matty.
- A saved settings file no longer includes choices about one server's channels, teams and threads, such as muted threads, which mean nothing on another server.

## [1.3.1] - 2026-12-25

Matty is faster where it was slowest: long member lists, dialogs, code blocks and files with very long lines. Messages no longer go out twice or get lost on a bad connection, search works offline, and several hundred smaller bugs are fixed.

### Added

- Go places with two keys: press G, then T for Threads, D for Drafts, M for mentions, S for saved messages or U for unreads. It's off until you turn on **Settings › Keyboard › Go places with G**, and in a text field G is still just a letter.
- Let urgent messages through Do not disturb and quiet hours. In **Settings › Notifications**, under Quiet time's **More options**, add words to **Let urgent messages through**: a direct message, or a message that names you, notifies anyway when it has one of them. Bots never get through and muted channels stay muted. **Why did this notify me?** says when a word was the reason.
- Search works while you're offline or the server doesn't answer. It finds the messages on this computer, and says that the server may have more.

### Changed

- Search shows the matches on this computer at once, and the server's results take their place when they arrive.
- The quick switcher, Settings and other dialogs open and close faster, most of all with many channels in the sidebar.
- Team members, User groups and Integrations scroll and filter smoothly however long they are. In a team of 1,000 people, drawing the member list takes about a hundredth of the time it did.
- The first code block in a language no longer makes the window stutter, and coloring code takes far less memory.
- Matty uses less memory. Sending large files no longer loads them into memory first, attached photos are read at thumbnail size, and on Linux the memory of pictures you scrolled past goes back to the system.
- The web app starts sooner, and an update usually downloads about 1 MB instead of the whole app. Copies you host yourself are about a third smaller to download.
- The web app now needs Chrome or Edge 91, Firefox 89, or Safari 16.4, or later. An older browser says so.
- Pictures in messages load only from public addresses and from your Mattermost server. A picture on another private address, such as an intranet site, no longer shows unless your server loads it through its image proxy.
- Links that aren't web, mail or phone links, or links to a page in Matty, ask before another app opens them.

### Fixed

Sending and staying in step

- A message whose answer from the server was lost is no longer posted twice.
- After you change Wi-Fi or a VPN, channels open and messages send at once. Matty waited up to 30 seconds on the old connections.
- A message you send while the local database is busy or full is kept instead of disappearing.
- When 20 messages already wait to be sent, a new one stays in the message box with a notice. It pushed out the oldest one waiting.
- After a long time offline, a channel shows its latest messages instead of going blank, and an old message no longer sits right above today's.
- An edited message, a deleted message and a renamed channel no longer go back to how they were when an older answer arrives late.
- A message deleted while Matty was closed goes away, and settings you changed on another device are changed here at the next start.
- A new favorite moves to Favorites at once.

Freezes and crashes

- A comment that ends a line of JavaScript in a code block could freeze Matty for good.
- Scrolling a file with one very long line, such as minified JavaScript, no longer freezes the window.
- Pressing Up in the message box while you edit a message goes back to that edit. It could crash.
- Adding a large file while offline no longer freezes the window while it is copied.

Threads, drafts and channels

- A thread's reply count no longer goes missing after a restart.
- A draft you send or delete in Drafts also leaves split view and pop-out windows, so it can't be sent twice. In split view's second pane, a draft goes out with its files.
- A thread reply that is too long stays in the box and shows the count. It could be scheduled and then lost.
- A thread or a list that can't be loaded says so and offers Retry, instead of looking empty.
- Forwarding from search, saved, pinned, mentions or Threads to another server works.
- A held message goes out with its priority, and a weekly message goes out every week on every server. Taking one back takes back every week.
- Deleting or dismissing a message leaves you where you were reading.
- Alt+Up and Alt+Down skip channels the sidebar doesn't show, and the next unread passes a team whose only unread channel you hid.
- Others see that you are typing when you write a thread reply.

Notifications, status and privacy

- Unmuting a channel with /mute or in its Notifications dialog unmutes it on the server too.
- Messages from a server you aren't looking at stay quiet when they come from teams, threads or people you muted there.
- Clearing a status that paused notifications turns Do not disturb off again.
- A status set to "Don't clear" is accepted by the server.
- Screen sharing mode also covers reminders, mention nudges, reactions and messages from your other servers.
- With the question before sending where guests can read turned on, thread replies ask too.
- Removing a server also removes the drafts, held messages and reminders kept for it.

Keyboard focus

- Without a mouse, focus no longer gets lost. Closing the right pane goes back to the message box, or to the message you opened the thread from. Closing a dialog goes back to where you were, and closing the emoji picker goes back to the message you picked.
- Shift+Tab in the message box scrolls to the newest message, which it picks. If you had scrolled up, it picked a message you couldn't see.
- With a reply picked in a thread, Escape goes back to the reply box. It closed the whole thread.
- Pressing Enter on Jump in search results, mentions or saved messages takes you to the message, ready for the arrow keys and its shortcuts. Focus stayed in the list.
- In Threads, Tab goes to each thread, Enter opens it and Escape goes back to it. Tab skipped the whole list, so opening a thread needed the mouse.
- In Team members, Add members and other long lists, Tab scrolls the next row into sight, and Escape still closes the dialog when the focused row is gone.
- In a narrow window, closing the sidebar with Escape shows at once that its button has the focus again.

Everything else

- Editing a webhook, slash command or OAuth app keeps the settings Matty doesn't show.
- Offline, creating a team, saving a user group and similar actions say why they can't be done and keep what you typed.
- A slow search no longer replaces the results of a newer one for the same words, such as after you switch from **This team** to **All teams**.
- Pasted pictures survive being offline, and Matty says so when the system can't open its file dialog.
- You can sign in to a server with a one-word address when you type http:// or https://.
- Clicking a link named after the file it opens on a code site, such as `main.rs`, no longer warns about another site.
- On Windows, Matty reconnects within a few seconds of the computer waking, a pop-out window reopens where it was, and an update that didn't install says so.

## [1.3.0] - 2026-12-24

You can drag text into the message box, and move or copy it out of messages. The picture viewer zooms smoothly, and 100% is now a picture's actual size.

### Added

- You can drag text or a link from another app into the message box, a reply or a message you're editing. It goes in where you drop it, or at the caret if you drop it elsewhere on the conversation.
- You can drag selected text: from a message into the message box, and within the box to move it. Hold Ctrl, or Option on macOS, as you start, to copy it instead. On Wayland you can also drag it into other apps.
- In the picture viewer, click the percentage to switch between actual size and fitting the window. Drag the viewer's top bar to move the window, and double-click it to zoom the window.

### Changed

- The picture viewer's percentage is now measured against the picture itself, so 100% is its actual size. A large photo still opens fitted to the window and shows its real percentage, such as 23%. Press 0 for 100%.
- Bot and integration posts show one by one again. To fold four or more in a row into one line, as before, turn on Settings › Messages › Group runs of bot posts.

### Fixed

- Zooming a large picture no longer stutters. Matty shrank it again at each size before it drew the next frame.
- Lists and menus opened from a dialog show above it. Some opened underneath, where you couldn't see them.
- Clicking an open list's button closes the list. It opened again at once.
- On Linux, in a floating window, the picture viewer and notices stay inside the window's frame. The frame cut off the viewer's title.
- The System, Light and Dark buttons in Settings › Appearance show their icons, with the words centered. The arrow on "Replying to" lines, the tick on the chosen search date and the moon by a member's late local time show again too.

## [1.2.0] - 2026-12-23

You can now host Matty's web app yourself, next to your Mattermost server. Threads and notifications keep better track of what is unread, and Matty does less work in the background.

### Added

- Host Matty's web app yourself, next to your Mattermost server, with a Docker image or the new web download. The [guide](https://github.com/karyalabs/matty/blob/master/docs/self-hosting.md) has the steps. People open it at the server's own address, and the sign-in card is already on the right server.

### Changed

- Matty redraws only what changed. A message in another unread channel takes about a ninth of the processor time it did.
- The web app's download is about 29% smaller: 6.5 MB instead of 9.2 MB.
- **Unread above** and **Unread below** float over the channel list instead of cutting it short, and the list fades at the top and bottom where there is more to scroll to.
- On the web, the anonymous usage count respects your browser's Global Privacy Control or Do Not Track setting, as `DO_NOT_TRACK` does on the desktop. **Settings › General › Privacy** says when one of them turned it off.
- The hosted web app and demo add one to a public daily total each time they open, with no ID. [What exactly is sent](https://karyalabs.dev/matty/privacy#web-opens).
- The hosted web app and demo download about 30% less on a first visit: the app is 6.5 MB instead of 9.2.

### Fixed

- A reply you wrote while offline is no longer lost when its thread was deleted meanwhile. It stays under the messages not sent, where you can take it back to edit or discard it.
- The browser tab's name no longer changes to **Threads** or **Drafts** for a moment when you open those. It is always the channel and team.
- On the web, **Settings › General** has the switch for the anonymous usage count, which it was missing.
- Autocomplete in a thread's reply box shows emoji and people's avatars, as in a channel.
- People's online status shows on their avatars in a thread opened from **Threads**, and follows changes while the thread is open.
- The button for unread mentions sits beside **Next unread** at the end of a channel. It covered it.
- A click on the button for unread mentions no longer also opens the picture or file under it.
- A message no longer keeps its hover buttons and highlight after the pointer leaves the window, and a sidebar row's text no longer stays highlighted after its background has gone.
- On the web, a sign-in that can't reach the server says which address the server's admin has to allow.
- On the web, pasting a multi-factor code fills it in. Nothing happened before.
- On a server that requires multi-factor authentication, setting it up at the first sign-in no longer shows "Couldn't save your profile".
- On Linux with Wayland, dragging text from one app to another across Matty's window no longer cancels the drag on Sway and other wlroots desktops.
- A new install's first anonymous usage count goes out an hour after the welcome card, as documented. A Matty left open sent it after about two.
- On Linux, clicking a notification opens its message every time. With some notification services, Noctalia among them, most clicks did nothing.
- On Wayland, clicking a notification brings Matty's window forward, where the notification service allows it. It opened the message but stayed behind the other windows.
- A new reply in a thread you opened in **Threads** before shows on the **Threads** count and the app icon again. It showed nothing until you opened another thread there.
- A thread counts as read only while you can see it: a reply that comes while Matty is in the background stays unread until you're back.
- Opening a thread beside a channel marks it read, as in Mattermost. It stayed unread until you opened it in **Threads**.
- The replies line under a message says how many are new in a thread you follow, such as **16 replies · 11 new**, and how many mention you with an @. It never showed what was unread.
- A thread shows the **New messages** line above replies that came while it was open and you were away, not only above those that were unread when you opened it.
- A thread with unread replies opens at its **New messages** line, as a channel does. It opened at the newest reply, with the line out of view.
- In the Porcelain style's dark theme, the number of new replies in **Threads** is easier to read.

## [1.1.0] - 2026-12-22

Matty is simpler to use. Menus, Settings and the message box show what most people need first, and everything else is a few letters away in the command palette (Cmd/Ctrl+Shift+P).

### Added

- The command palette (Cmd/Ctrl+Shift+P) finds every command in the message, channel, sidebar, account and server menus, with each choice of a submenu, such as **Remind me: Tomorrow at 9:00**. It also opens each page of Settings, marks the channel read, and works on what you're writing: bold and the other formats, a table, a checklist, a heading, a date, the priority and burn-on-read.
- With a message selected, the command palette lists that message's commands first, with the key each one has.
- **Shift+F10** or the Menu key opens the menu of the selected message, in a channel or a thread, and of the focused sidebar row.

### Changed

- On a new install, **Direct messages** shows 40 conversations and the clock is 12-hour, as in Mattermost for an account that never chose, dates are written as in your region, and Matty doesn't ask before you reply to a thread that has been quiet for a month. If you already use Matty, all four stay as they were; **Reset all local settings** gives you the new ones.
- On Linux and Windows the server menu is about servers, and **Quit Matty**. **Settings**, with its key, **About Matty**, the logs folder and **Check for updates** are in your account menu, the last three under **Help**.
- **Recent mentions** opens on the recent ones, without a count of what is left to answer. The tabs **Recent** and **Handled (N)** appear once you mark one with **Mark handled**. **Mark all handled** is in the **…** menu beside the filter. Mentions you marked before stay marked.
- The channel menu is shorter. Renaming a channel, its header, purpose and banner, managing members, converting, archiving and **New channel like this** are in **Channel info**, whose pencils are always in view now, and in the command palette. From a pop-out window, renaming and archiving open in the main window. **Alerts and reminders** and **View options** are one submenu, **View and alerts**, and **Copy new messages** is under **Find in here**.
- **Channel info** doesn't offer to leave a channel nobody can leave, such as Town Square.
- The sidebar has one field, **Search or jump…**, for channels, people and messages. It opens the quick switcher, which has **Search messages** under its list, or **Search messages for “…”** once you type. **Ctrl+K** and **Ctrl+Shift+F** work as before, and **Ctrl+Shift+F** in the switcher searches for what you typed there.
- The unread filter's button has a dot while a mention or a direct message is waiting, and is a calm grey instead of black while it's on.
- **Next unread** (Alt+Shift+Down, and the line at the end of a channel) finishes this team before it moves to another team or server: the channels below, then the ones above, then Threads. What you keep unread is visited once, so it doesn't hold you there. The line is quieter, and its key is in its tooltip.
- The message box shows fewer buttons: bold, italic, strikethrough, text style, link, code, quote, the two lists and priority. Code block, checklist, table, date, burn-on-read, saved replies, preview and help are in the **…** menu at the end of the bar, by name and with their keys. In a narrow window the buttons that no longer fit are at the top of the same menu. The **@** button is gone; type @ to mention someone. With the bar hidden, the command palette also saves, edits, pins and deletes saved replies.
- A message's menu is shorter and the same everywhere: in a channel, in a thread, in split view, in a pop-out window, on right-click and from **More actions** on the hover toolbar. **Pin to channel** and **Reply with a saved reply** are now under **More**, and so is what was in **Copy and view options**: **Copy as**, **View source** and saving code or a table to a file. **P** still pins a selected message.
- In a thread, what concerns the whole thread, such as **Copy thread** and **Links in this thread**, is under **More › This thread**.
- **Settings** is shorter. Each page shows what most people change, and the rest of a card is behind **More options**, which says how many of its settings you changed. **Notifications** has six cards instead of nineteen. Nothing was removed, and search finds every setting; select a result's heading to go to it on its page.
- In **Settings**, a setting that is kept elsewhere than the rest of its card says so: "Only on this computer." or "Synced with your account."
- The sidebar's settings, **Group unread channels separately**, **Collapse categories with unread channels** and **Direct messages in the sidebar**, are in **Settings › Appearance**, with the names, color tags and category rules you made.
- A channel's **Notifications** (before: **Notification preferences**) shows what you usually want: what to notify you about, mute, replies in threads you follow and the sound. **Use my default** says what your default is. The rest is under **More options**, which opens by itself when you changed something there.
- **Welcome to Matty** is one card instead of five steps, with the choice of light or dark. It still says that Matty counts itself anonymously and where to turn that off.
- The sign-in page links to the demo, for a look at Matty without a server.
- Searching Settings also finds a setting by its choices, by a shortcut's keys and by other words for it: "font", "theme", "24", "telemetry", "toolbar", "language" or "ctrl+k". Each result says which page and card it is on.
- **Settings › Keyboard** lists the keys for a selected message in a group of their own.
- A message that wasn't sent says why, such as "This channel is archived.", under the message and in the list of messages waiting to send.
- Errors from the server are in plain words, without error ids and status codes. The full error is in the log.

### Fixed

- Quitting Matty, or restarting it for an update, right after typing keeps the last words you wrote.
- What you are typing no longer jumps back to an older copy of the draft when sync is slow or your computer's clock is behind the server's.
- A channel whose messages can't be loaded says so, with **Try again**. Before, it looked like a new, empty channel, or ended early without a hint.
- In an empty message box, Up moves through an open menu of the box, such as **Text style**, instead of editing your last message.
- The calendar for a date has the keyboard as soon as it opens from a menu: arrows move, Enter picks.
- **Messaging help** opens in a pop-out window too.
- While its channel is open, a message in a thread can do what it can in the channel. You can edit and delete the thread's first message there, and its menu now also has following, replying with a saved reply, ticking tasks, selecting from here to newest, saving code or a table to a file, searching the day, moving, reporting, opening an issue and the actions of your server's Apps. **Shift+U** marks a thread read up to the selected reply.
- The menu of a message that wasn't sent has **Retry** in a channel too.
- Every row of the channel and message menus works in split view's second pane and in pop-out windows. Muting, copying the channel's link, managing members, edit history, reporting and saving a file, among others, did nothing there.
- A message you hold until someone is online, schedule on this computer or set aside from a second pane or pop-out is kept for that channel and server. It was lost. If a message can't be kept, it goes back in the message box and Matty says so.
- A pop-out window keeps focus when what you choose in it, such as **Mute channel**, doesn't open anything in the main window. When the main window shows another server and that is what's in the way, the pop-out says so.
- When the server refuses something you did, such as an edit, a delete, a pin, a reaction or adding someone to a channel, Matty says what didn't happen and why, once, in the window you did it in. It said nothing, and a refused edit or pin stayed on screen as if it had worked. **Copy my text** on the notice keeps what you wrote in a refused edit.
- Only a wrong password marks the password when you sign in. A server that can't be reached or is having trouble says so, and a token it doesn't accept is marked under the token.
- **Reply with a saved reply** brings the reply along from split view's second pane and from a pop-out window. The thread opened empty.
- **Channel info** follows the channel you switch to. It could stay on the one before, with that channel's Mute and Leave.
- In split view, the command palette lists and runs the commands of the pane you're in. In the second pane it had none.
- After **Next unread** at the end of a channel, what you type goes to the message box. A space opened the next unread channel instead.
- **Jump to date** starts on the calendar, so the arrow keys and Enter pick a day.

## [1.0.3] - 2026-12-22

Matty now recovers by itself when channels don't load, a server restarts or a message keeps failing, and pictures stay sharp when you zoom in.

### Fixed

- When your channels don't load at launch or sign-in, Matty tries again by itself instead of staying empty until a restart. Until they load it no longer says you're online, and after a few seconds it says what is wrong, with **Retry now**.
- A server restart no longer signs you out. When a session does end, Matty opens that server's sign-in instead of asking for its address.
- A message the server keeps failing on is marked as not sent, with **Retry**, and the messages after it go through. A slow send also shows as sending in time.
- Going back to an earlier version keeps your settings and servers: only a setting that version doesn't know is left out. A settings file that can't be read is no longer replaced.
- **Reset all local settings** keeps your held messages, set-aside drafts, reminders, mention lists, status presets, dictionary and hidden messages, and leaves the usage count off if you turned it off.
- The password box no longer turns solid black, or grey in dark mode, while you type in it. Other boxes with a button inside them had the same problem.
- Pictures stay sharp when you zoom in on them in the image viewer, and when you zoom the whole app.
- In the web demo, messages you send, reactions and saved messages work on the page.

## [1.0.2] - 2026-12-21

### Added

- An anonymous usage count: once a day Matty sends its version and platform, with no ID, so we can see how many copies are in use. Totals are public on [the stats page](https://karyalabs.dev/matty/stats#usage). Turn it off in **Settings › General › Privacy** or with `MATTY_NO_USAGE_COUNT=1`. [What exactly is sent](https://karyalabs.dev/matty/privacy#usage-count).

### Changed

- The Homebrew tap moved to `karyalabs/tap`: install with `brew install --cask karyalabs/tap/matty`. The old `karyalabs/matty/matty` name keeps working, and installed copies need nothing.

## [1.0.1] - 2026-12-21

Fixes the Linux packages of 1.0.0, which needed glibc 2.43 and would not start on Ubuntu 24.04, Debian 13 or similar distributions ("GLIBC_2.43 not found").

### Fixed

- The Linux tarball, .deb, .rpm and AppImage start again on distributions with glibc 2.39 or later, such as Ubuntu 24.04 and Debian 13. The .deb now says it needs libc6 2.39 or later.

## [1.0.0] - 2026-12-21

Matty's first stable release brings channels, direct messages and threads from all your Mattermost servers into one fast native window on macOS, Linux and Windows, and in your browser. Open the quick switcher with Cmd+K on Mac or Ctrl+K on Windows and Linux. It has everything from the eight release candidates, plus the changes below.

### Added

- A stable update channel. New installs of 1.0 follow stable releases; the beta channel in Settings > Advanced gets betas of the next version as well as every stable release.
- A Homebrew cask for macOS: `brew install --cask karyalabs/matty/matty`. The Nix flake also follows stable releases.
- A hovered link's address shows under the composer, as browsers show it, instead of in a tooltip by the pointer.
- A thread's avatars and author names open the author's profile card, as in the channel.

### Changed

- Selecting text works like a browser: names and times are part of a selection, a press past a line's end selects from the nearest text, a triple click selects one line, and a selection stays in the pane it started in. Copying whole messages gives their Markdown.
- The account footer shows your custom status's emoji.

### Fixed

- Code blocks no longer move sideways when you scroll past them.
- A channel filed under two categories shows and counts once in Unreads.

### Upgrading from a release candidate or beta

- Install 1.0 over your current build; your servers, settings and cache stay. Builds from before 1.0 stay on the beta channel until you switch it in Settings > Advanced.
- On Windows, if you have 0.1.0-beta.35 or earlier, run the 1.0 installer once. Windows remains an unsigned preview.
- The [guide](https://karyalabs.dev/matty/guide/) covers signing in, servers and shortcuts. Calls, plugins and server administration are not in Matty yet.

Thanks to Francis Lavoie and Sereja for their contributions to this release.

## [1.0.0-rc.8] - 2026-12-21

This is the eighth release candidate for Matty 1.0. It fixes the bugs and rough edges found in a review of rc.7, with no new features.

### Added

- The menu bar has Focus mode, Note to self, Reopen closed thread, Previous and Next server, and Find in channel.
- The quick switcher shows its keys at the bottom, and palette commands have their own icons.
- Deleting a saved reply, a link, a style or your appearance settings shows Undo for a few seconds. Deleting your own message has no confirm step when held deletes are on.
- Threads offers "Open first unread" in its empty pane.

### Changed

- Search understands `in:#channel`, `from:@person` and a plain first name such as `from:Margaret`, suggests channels after `in:#`, and lists its filters when empty.
- New secret on an integration asks before the old secret stops working.
- In split view the pane without focus dims, and Cmd/Ctrl+Shift+O opens whatever has focus.
- In narrow windows the sidebar steps aside so the right pane can dock, and Mentions and Saved stay at the top right.
- The sidebar header is shorter, and the other-servers badge says what it counts.
- The composer folds its strips: priority sits inside the box, notices share one header, and Help is in the formatting bar.
- Next unread at the end of a channel is a button, and it and its shortcut go to the same place.
- Mentions in dark mode are a soft amber, search hits have their own color, text fields have one crisp focus ring, and code blocks are highlighted on the web.
- Avatars without a picture show up to two initials on a soft color, and presence badges no longer cover them.
- The floating day sits on a band, and the jump pills match.
- When the day starts with New messages, one line carries both.
- The Edited marker is easier to read.
- The web app downloads its fonts beside the app, so the app file is about 1 MB smaller.

### Fixed

- Channel names with a space keep their #, and direct messages never get one.
- The Threads list shows both lines of a reply preview.
- @ suggestions no longer offer yourself, and the list no longer covers the message you are answering.
- The hover bar no longer covers the New messages label or the edge of a code block.
- Links no longer break right after `https://`.
- While offline the footer says Offline, and the waiting messages open from the banner.
- Posts are no longer marked read behind a dialog.
- Cmd/Ctrl+F puts the caret back in a finished search.
- A pop-out that fails to open loses nothing, pop-out titles name their server, and windows restored off screen come back on screen.
- "Mark all handled" in Mentions follows the filters, and panes keep their state when you go Back.
- A channel or message link pasted at sign-in opens after you sign in, and a wrong password is shown on the password field.
- Interactive dialogs focus their first control and show the first error.
- The sidebar Settings tooltip reads correctly.

## [1.0.0-rc.7] - 2026-12-20

This is the seventh release candidate for Matty 1.0.

### Added

- Right-click an image for a menu, and copy images on Linux.
- Press Up in a thread's reply box to edit your latest reply there.

### Changed

- Matty is faster and lighter throughout: channels, threads and long lists scroll with less work per frame, text and images are laid out and drawn more efficiently, and the local store and sync do less work.
- "Show more" looks as it does in Mattermost, keeps a message expanded, and folds a long message from the first frame instead of after it appears.
- The message edit box is laid out like the composer.
- The connection banner waits a few seconds before it opens, so a brief drop no longer flashes it.
- A channel's messages show in the same frame that opens it.
- Avatars and emoji drawn smaller than their pictures look smooth.

### Fixed

- A file name cut off on its card shows in full on hover.
- The first click after closing the right-pane drawer lands.
- A code fence of four or more backticks reads as CommonMark does.
- A ~name links only when it names a channel you know.
- Tab reaches a message's author and avatar again.

Thanks to @francislavoie for many of these improvements.

## [1.0.0-rc.6] - 2026-12-17

This is the sixth release candidate for Matty 1.0.

### Changed

- Threads scrolls smoothly however many threads you follow. Opening a thread shows it with its replies at once, instead of its first message alone.
- A long message you expanded with Show more stays expanded when you scroll away and come back.

### Fixed

- Clicking outside the emoji picker to close it no longer also opens a thread or a date dialog underneath.
- On Linux desktops where Matty draws the window controls, they stay at the window's right edge in Threads when no thread is open.

Thanks to @francislavoie for these improvements.

## [1.0.0-rc.5] - 2026-12-17

This is the fifth release candidate for Matty 1.0.

### Changed

- Scroll through long conversations with less work on each frame. Matty starts loading older messages sooner so you can keep scrolling while the next page arrives.
- Consecutive replies from the same person share a name and avatar when sent up to five minutes apart. A new day or unread divider starts a fresh group.

If you're upgrading from RC1, the local message cache changes format. RC1 cannot open the updated cache.

## [1.0.0-rc.4] - 2026-12-16

This is the fourth release candidate for Matty 1.0.

### Changed

- Open Settings over the current conversation. After editing a message, use Undo next to the message to restore the original text.
- The composer gives its buttons a separate row when the text needs more room. Channel messages and thread replies now use the same larger text size.
- On Windows and Linux, find About Matty, Settings, Help and Quit in the server menu. Ctrl+Q quits the app.
- Click a menu trigger again to close it. Hover over emoji to see their names.

### Fixed

- Clicking the open channel keeps your reading position. Short conversations sit just above the composer, and opening a thread accounts for the new channel width immediately.
- Dark themes make the highlighted search result easier to see. Thread timestamps and composer placeholders have stronger contrast.
- Numbered lists can start above 1 after a line of text. Links at the end of a line no longer pick up an extra backslash.

Thanks to @francislavoie and @karniv00l for these improvements.

If you're upgrading from RC1, the local message cache changes format. RC1 cannot open the newer cache.

## [1.0.0-rc.3] - 2026-12-16

This is the third release candidate for Matty 1.0.

### Fixed

- On KDE Plasma, Sway and other Wayland desktops that support idle notifications, Matty now keeps you online while you work in other apps. The desktop reports when input stops and resumes. Matty does not read what you type.
- When a conversation opens above its latest message, the Jump to latest button appears immediately.
- Screen readers now announce the name of a profile dialog when it takes focus.

If you're upgrading from RC1, the local message cache changes format. RC1 cannot open the newer cache.

## [1.0.0-rc.2] - 2026-12-16

This is the second release candidate for Matty 1.0. Please report any
problems with upgrades, scrolling or notifications on GitHub.

**Cache compatibility** — RC2 upgrades the local message cache. RC1 cannot open
the newer cache format.

### Added

- Send a thread reply to the channel too. Find saved replies by typing,
  remove a row or column while writing a table, and renumber a list.
- Choose a date format, keep search filters between searches, and set
  an automatic reply for direct messages while on Do Not Disturb.
- Matty asks before sharing a private link and can notify you when a channel
  header changes. Choose a notification sound or turn off Next unread.

### Changed

- Threads open with the conversation in view. The reply menu still lets
  you filter by author.
- Incoming messages and send confirmations use an index instead of
  scanning message history. Offline searches and mentions decode only
  the requested results.
- Matty now uses official GPUI 0.3.0, GPUI Kit 1.0 and gpuicn 0.15.1.
  Long menus scroll, and double-clicking image viewer controls keeps
  the zoom level unchanged.

### Fixed

- Sending shows the outgoing message immediately. Messages already in
  view no longer count toward the new-message hint while you type.
- Paging through history no longer labels posts that leave the loaded
  window as deleted. Live updates keep Threads and typing indicators in sync.
- Draft sync avoids echoing your own changes. A remote deletion no longer
  interrupts you with a toast.
- App icon badges respect muted conversations, and unread counts and
  mentions stay steady while you open a channel.
- Activity in Matty clears automatic Away. A status you set by hand stays
  put. The Flatpak can now detect desktop activity on GNOME Wayland.
- Pasted Mattermost themes retain their colors. The team icon hint fits
  in Team settings.
- Cancelling Add server returns you to sign-in when your session expired.

Thanks to @francislavoie for contributions across Matty and gpuicn.

## [1.0.0-rc.1] - 2026-12-14

This is the first release candidate for Matty 1.0. Please report any
problems with reconnecting, keyboard navigation or upgrades on GitHub.

### Added

- Reopen the last team and conversation, Threads or Drafts when Matty
  starts. Search keeps the previous channel available without clearing
  its unread mark (#1972, #1992).
- Click an attachment before sending it to preview it or browse the tray.
  Matty only checks dimensions for the current picture (#1973, #1993).

### Changed

- Distinguish online, away and do-not-disturb statuses by shape as well
  as color. Bots no longer show a presence badge (#1974).

### Fixed

- Prevent reconnect loops in large workspaces by splitting presence
  requests to stay below Mattermost's WebSocket limit (#1990, #1991).
- Clear the reconnecting banner when the connection returns, even if Matty
  can't save the next attempt to send a queued message (#1985).
- Give the quick switcher and command palette names that screen readers
  can announce, and report focus on the text editor (#1981, #1988).
- Find stable updates even when the newest page of releases contains
  only prereleases (#1977, #1980).
- Let Debian users upgrade from this release candidate to the final
  1.0.0 release without a downgrade warning (#1983).
- Label alpha builds and release candidates correctly on the download
  page (#1984).

Thanks to @karniv00l for the launch, preview and presence improvements,
and @ruttybob for diagnosing and fixing the reconnect loop.

## [0.1.1-alpha.2] - 2026-12-14

### Added

- Paste a Mattermost channel or message link at sign-in to fill in the
  server address (#1958).
- Start a search with a person or channel, or expand a thread search
  to all messages (#1953, #1951).

### Changed

- Drafts and Scheduled now use compact lists. Select a draft to keep
  writing, or a scheduled message to edit its text or delivery time.
  Each row has one menu for other actions (#1954).
- Matty does less work when switching channels in large workspaces,
  finding the unread divider and keeping visible images cached
  (#1965, #1969).

### Fixed

- On macOS, closing the main window with Cmd+W or the red button now
  leaves full screen before hiding Matty. Sync and notifications stay
  active (#1970).
- Sending a scheduled message while offline no longer risks a duplicate.
  Matty keeps your draft if scheduling would lose an attachment and
  waits for the server to confirm a deletion (#1962).
- Clearing drafts or completed bookmarks leaves hidden items alone
  (#1952, #1956).
- Switching servers clears the previous sign-in details. On servers
  that require single sign-on, the first sign-in option gets keyboard
  focus (#1950, #1955).
- Names and actions stay readable in people and channel dialogs.
  Leaving Drafts or Threads through search highlights the channel
  you opened (#1949, #1964).
- Today and Jump now work in the Recent mentions demo. The idle
  demo no longer shows a spinning deployment indicator (#1968, #1963).

## [0.1.1-alpha.1] - 2026-12-13

### Fixed

- On macOS, the sidebar toggle now aligns with the left edge of the
  toolbar when the connection banner sits above it. When the banner
  closes, the toggle moves back beside the window controls (#1946).
- Hovering over your own message no longer moves the text or timestamp.
  Update your status is now in the floating message toolbar (#1946).

## [0.1.0-beta.36] - 2026-12-12

Matty now makes room for the conversation when you narrow the window.
You can switch between split panes without losing either draft, search
from the sidebar, and open the command palette with Cmd/Ctrl+Shift+P.

### Added

- A first-run welcome, a user guide and a searchable command palette
  (#1520, #1468).
- Pin and name a search, filter results by date or thread, and save
  results to a file (#1796, #1870, #1873, #1885).
- Snooze a thread, set a reminder to reply, or mark a thread read up to
  a particular reply (#1628, #1642, #1867).
- Set a draft aside, retry all unsent messages at once, and schedule a
  message even when the server lacks scheduling support (#1888, #1883,
  #1891).
- See why a message triggered a notification and mute a team or a word
  (#1877, #1858, #1821).

### Changed

- Channel actions and writing tools take less space on desktop. Narrow
  windows show one conversation at a time. Press F6 to switch panes or
  widen the window to see both again (#1936, #1940).
- Drafts keep Open and Send together. Search and Threads show the number
  of active filters. Settings groups matches by section and sign-in fits
  smaller windows (#1940).
- The quick switcher reuses the server’s channel list as you type (#1935).
- The demo keeps messages when you change channels and lets you reply
  to incoming messages (#1932, #1937).

### Fixed

- Edits, reactions and deletions now reach open threads, search results
  and message lists. Reply counts and unread indicators stay in sync
  (#1911, #1916, #1922).
- Discarded drafts stay deleted after restarting with draft sync off.
  You can undo a draft deletion from another device (#1920, #1914).
- Escape cancels Add Server. A one-line address error keeps the buttons
  in place (#1929).
- Windows single sign-on and window behavior improved. If you installed
  beta.35 or earlier with the MSI, run the new installer once to enable
  automatic updates (#1464, #1519).

## [0.1.0-beta.35] - 2026-12-07

More parity with Mattermost's desktop and web apps: pop-out windows for
threads, search, saved messages and files; desktop app settings such as
starting minimized, the spell checker language and update checks; a tray
icon that shows what is waiting on Linux and Windows; and many smaller
gaps in channels, threads and the composer.

### Added

- Pop-out windows: open a thread from Threads, Saved messages, Recent
  mentions, search results, pinned messages and channel files in a new
  window (#1382, #1407, #1409, #1413).
- Channel info: edit a channel's name, purpose and header, and see when a
  channel is archived (#1383, #1385).
- Desktop app settings: start minimized when Matty opens at login, choose
  the spell checker language, choose whether the app icon shows a dot for
  unread messages, and turn off automatic update checks (#1387, #1389,
  #1393, #1447).
- Servers: rename a saved server, and switch servers with Ctrl+Tab and
  Ctrl+Shift+Tab (#1391, #1395).
- Tray icon (Linux and Windows): a dot for mentions and unread messages,
  and Settings in its menu (#1399, #1433).
- Composer: paste a link over selected text to link it, quote and list
  shortcuts, and pick a heading level from the formatting row (#1397,
  #1424, #1374).
- Settings: hide who is typing, collapse categories with unread channels,
  and follow threads that mention the channel (#1401, #1403, #1444).
- Messages: quote only the selected part of a message, undo after
  restoring an earlier version, a mark on posts an AI agent wrote, and
  where a link goes on hover (#1441, #1438, #1439, #1452).
- Threads: mark a reply unread in its thread (also with Alt+click in the
  thread pane), a New messages line in a thread opened with unread
  replies, and go to a thread's channel from its header (#1454, #1455,
  #1457).
- Files: download all of a message's files at once, download a file
  bookmark without opening it, and see Markdown files rendered in the
  preview (#1376, #1381, #1377).
- Edit your own custom profile attributes on servers that have them
  (#1451).
- Shift+click selects a range of channels in the sidebar (#1453).
- Recent mentions filter by date and mention type (#1380).
- A help dialog explains messaging, formatting and commands (#1378).
- Toggle full screen and dark mode from the keyboard and the View menu,
  and reopen in full screen when Matty was quit in full screen (#1421,
  #1445, #1449).

### Changed

- A channel's mention count turns red for an urgent mention (#1367).
- Shift+Esc asks before marking the whole team read (#1371).
- Add members says who is already in the channel (#1379).
- Signing in after setting a status by hand asks whether to go back online
  (#1405).
- Mattermost's keys for channel info, the emoji picker and code blocks
  work too (#1428).
- The main window is named after the open channel (#1450).
- Images show at the size a message gives them, such as `=100x50` (#1456).
- Threads shows a thread's file or attachment when its root has no text
  (#1458).
- gpuicn 0.13.25.

### Fixed

- Matty signs out as soon as the server ends the session, and says so in a
  notification when it's in the background (#1375).
- Pinned messages and channel files stay on the open channel (#1418).
- A followed thread's root no longer loses its files and reactions once
  Threads has loaded (#1458).

## [0.1.0-beta.34] - 2026-12-03

A long stretch toward parity with Mattermost: editing like the web app,
Drafts and Scheduled cards, channel info and moderation, shared channels,
licensed-server features, richer integration dialogs, and Matty following
many more of the server's settings. Plus a fix for the top bar on macOS.

### Added

- Editing: complete @, ~ and : while editing, attach and remove files, an
  emoji button and formatting row in the edit box, and a note that an
  @mention in an edit notifies nobody (#1173, #1174, #1184, #1189, #1190,
  #1213).
- Message menu: each item shows its key and runs from the open menu;
  Move to, Follow message, Quote, Copy image, remove your own link preview,
  report a message to content reviewers, and move a thread on servers with
  Move Thread (#1167, #1204, #1232, #1233, #1236, #1257, #1268, #1355).
- Burn-on-read messages: send them, reveal to read, a countdown and delete
  now (#1269, #1270).
- Channel info: the header, files count, channel ID, Notifications, Copy
  link, Add a purpose and Add a header; a Channel files button and a
  Downloads list in the header; set a channel's banner, which shows under
  the header on Enterprise Advanced servers (#1171, #1180, #1197, #1203,
  #1245, #1259, #1345).
- Members: Manage mode, Manage members, add members from a sidebar row,
  and Invite them to the team when nobody is found (#1170, #1177, #1218,
  #1239).
- Drafts and Scheduled: cards headed In: and To:, Drafts lists and counts
  its drafts, schedule a draft, copy a scheduled message, and ask before
  Send and Delete (#1172, #1243, #1244, #1246, #1247, #1293).
- Threads: offer to catch up on unread threads, the list ends with where to
  find older conversations, Back names where it goes, and Jump opens a
  reply's thread (#1182, #1214, #1240, #1295).
- Integrations: OAuth 2.0 applications and outgoing OAuth connections;
  dialogs gain date and date-time fields, multi-select, multi-step forms,
  dynamic lookups, refresh on change and clearing an optional choice
  (#1220, #1324, #1332, #1335, #1338, #1339, #1341, #1360).
- Shared channels: marked in the sidebar and header, people from other
  servers tagged, and notes where the server doesn't allow it (#1261,
  #1262, #1292, #1309, #1352).
- Licensed servers: custom terms of service, custom profile attributes,
  group-synced channels and teams, the license in About, and multi-factor
  setup when required (#1258, #1264, #1288, #1296, #1307).
- Profile cards: custom status emoji beside names, Edit profile, Set a
  status, admin tags, and how far ahead a person's clock is (#1175, #1200,
  #1211, #1226, #1235, #1238).
- Custom statuses clear at a date and time you pick (#1237); custom user
  groups can be joined, left, archived and restored (#1281, #1283).
- Invite people as guests with a custom message, and see which invites
  went out (#1280, #1348, #1350).
- Settings: Check spelling with Add to Dictionary, Reset to default in a
  channel's notifications, mobile notifications that follow desktop ones,
  and a test notification (#1170, #1208, #1248, #1249, #1254).
- Security shows the sign-in method, when the password changed, and
  authorized OAuth apps with Deauthorize (#1298, #1300).
- Search: archived channels, and people and channels after -from: and -in:
  (#1222, #1255).
- Pick several sidebar channels with Ctrl or Cmd and a click (#1224).
- Ctrl+Shift+E for the emoji picker and Ctrl+Alt+T for the formatting bar
  (#1230).
- Bounce the Dock icon or flash the taskbar on a background notification
  (#1205).
- System Console in the team menu for system admins, and About in the Help
  menu (#1206, #1210).

### Changed

- Matty follows more of the server's settings and the user's roles: channel
  moderation, guest tags, custom groups, SVGs, join and leave messages,
  grouped unreads, the primary team, typing notices, statuses, persistent
  notifications, profile fields managed by the sign-in service, and create,
  browse and invite rights (#1260, #1263, #1267, #1272, #1273, #1274, #1276,
  #1285, #1315, #1316, #1318, #1319, #1320, #1322).
- Many messages and labels read like the web app: thread dates, relative
  reply footers, Edited after a message's words, "You were added", channel
  intros, who can see a channel, DND and late-hour warnings, mentions of
  large groups and time zones, and empty attachments (#1169, #1173, #1191,
  #1193, #1216, #1217, #1219, #1252, #1290, #1312, #1326, #1327).
- The quick switcher shows usernames, bot and deactivated tags and a draft
  pencil; @ suggestions match word starts and group under Mattermost's
  headings; ~ suggests the team's other channels (#1172, #1187, #1188,
  #1199, #1223, #1227, #1343).
- Emoji such as ✅ show in color in messages (#1229).
- The sign-in page shows the server's brand and its admin's names for
  sign-in buttons (#1265, #1266).
- gpuicn 0.13.23.

### Fixed

- macOS: the docked sidebar's Toggle sidebar sits on one line with Back and
  Forward instead of 8 px above them, and Channel has guests no longer draws
  over the header buttons (#1329).
- The launch channel's messages show in the same frame as the first
  sidebar (#1168).
- Thread previews decode entities and show HTML as text (#1178, #1196).
- Pasted images arrive whole and are named like the web client's (#1328).
- Town Square hides Leave, Archive and Convert; removing guests leaves your
  own membership alone (#1207, #1304).

## [0.1.0-beta.33] - 2026-12-01

User groups, Integrations, threads that behave like Mattermost's, a much
more capable web app, and Matty following the server's own settings.

### Added

- Create and edit custom user groups, browse them, and add a group to a
  channel (#1066, #1070).
- Integrations in the team menu: incoming and outgoing webhooks, slash
  commands and bot accounts (#1072, #1074, #1076).
- Team settings: team icon and allowed email domains (#1087).
- The system announcement banner shows (#1078).
- Search all teams at once (#1108).
- Search results, Saved and Recent mentions show a root's reply count and
  Follow; the count opens the thread with a Back arrow to the list (#1145).
- Highlight your mention keywords in messages, and search terms in results
  (#1133).
- Threads list: mark a thread unread, or save it, from its menu (#1113).
  Threads in direct messages show in every team's Threads view (#1137), and
  thread mentions count in team badges (#1135).
- Thread pane: Follow state, closed chats and automatic replies (#1139).
- Right-click a file for Download and Copy public link, also from the image
  viewer (#1080, #1091).
- Go Away automatically when the computer is idle (#1083).
- Deactivate your own account from Security (#1094).
- The Help menu links to the server's own help pages (#1112).
- Web: attach files with Attach, drop and paste (#1116); the browser tab is
  named after the channel and what is unread, its icon gets an unread dot,
  and the address bar follows the open channel (#1120, #1129, #1131).
- Demo and offline: Unreads, Mentions, member counts, Browse, New message and
  message search work from the cache (#1124, #1126).
- Arch Linux: the community `matty-bin` package in the AUR is listed in the
  README (#1155).

### Changed

- Matty follows the server's settings: name display, the emoji picker
  switch, file attachments and custom statuses, invite by email, the edit
  time limit, the emoji reaction limit and password rules (#1085, #1090,
  #1097, #1100, #1102, #1107, #1123).
- New message lists everyone the server lets you message (#1104).
- Listed posts (search, Saved, Mentions) show names, threads, teams and
  cards the way Mattermost does (#1141); Channel info lists members like
  Mattermost (#1143).
- Toggle sidebar stays in the docked sidebar's own header, so pinning a
  peeked sidebar leaves the button under the pointer (#1163).
- gpuicn 0.13.8 (#1088).

### Fixed

- Linux and Windows: closing to the tray keeps sync and notifications
  running (#1127).
- Posts deleted while Matty was closed disappear once it catches up (#1110).
- Browse lists channels again when the team has an archived one (#1115).
- The default picture shows once someone removes theirs (#1118).
- Web on a Mac: Cmd+Option shortcuts work in the browser (#1121).

## [0.1.0-beta.32] - 2026-11-25

Group messages, @group mentions, GIFs in the composer, every emoji the
official client knows, and a long run of settings and menus from
Mattermost's own app.

### Added

- Group messages: tick several people in New message and press Go. A group
  message is named by the other people, in your name format, and Add
  members reopens New message with them ticked (#977, #1041, #1043).
- Mention a user group with @group (#1058).
- A GIFs tab in the composer's emoji picker (#1060).
- React to the latest message by sending `+:emoji:` (#1050).
- Emoticons such as :) and <3 show as emoji, and a message of only emoji
  shows large (#1037, #1047).
- Plugin posts show, @channel asks before it notifies everyone, and a
  message's edit history can be viewed (#976).
- Browse, read and unarchive archived channels; Browse channels filters
  private channels and can hide the ones you joined (#982, #1011).
- Invite people to a team, create a team, view and manage team members,
  and Team settings for team admins (#978, #980, #989, #990).
- Security: multi-factor authentication on and off, and personal access
  tokens can be made, turned off and deleted (#980, #1051, #1055).
- Out of office replies, turned off again from the status menu (#980,
  #1039).
- Settings for push and email notifications, thread replies (mobile push,
  email, and with collapsed reply threads off), link previews, email
  frequency, message formatting, draft syncing, click to open threads,
  centered message width, join/leave messages, the DM count and time zone
  (#978, #980, #985, #986, #991, #1001, #1009, #1019, #1027).
- Name Matty's sessions and mute sidebar categories (#985).
- A channel intro at the start of a channel's history, and a New messages
  line when an unread channel opens (#997, #1033).
- BOT and GUEST tags, and threads you start or reply to are followed
  automatically (#996).
- Text and code attachments preview in the app, and search and channel
  files filter by type (#1003, #1007).
- Mark a message unread with Alt+click, or a read channel from its
  sidebar menu (#1005, #1029).
- Ctrl+Up and Ctrl+Down bring back sent messages in the composer (#1024).
- An options menu on each row of the Threads list (#1017).
- Add-to-channel links, a fuller channel name menu and custom reminders
  (#1022).
- A direct message's header shows the person's picture and presence;
  profile cards show the email address and when the person was last
  online, which you can stop sharing (#1013, #1045, #1053).
- Forgot your password and Create an account links on the sign-in card
  (#1031, #1035).

### Changed

- Matty knows every emoji the official client knows (#975).
- Unread channels can be grouped in their own sidebar section (#981).
- Deactivated people's direct messages are hidden (#996, #1001).
- Matty sends this device's time zone to the server (#1019).
- Built on gpuicn 0.13.6 (#1060, #1062).

### Fixed

- New message can open a direct message the sidebar hides past its DM
  limit (#956).
- Open in channel from Threads lands on the thread's root (#1025).
- A menu with no entries stays closed instead of showing an empty panel
  (#1062).

## [0.1.0-beta.31] - 2026-11-17

Bold text and channel headers read the way Mattermost shows them, and
team dialogs and menus answer the keyboard again.

### Changed

- Bold and channel headers are parsed the way Mattermost's own app shows
  them (#937).
- An empty Favorites section is hidden until a channel is starred, as in
  Mattermost (#951).
- Built on gpuicn 0.13.4 (#947).

### Fixed

- Join a team now closes with Escape or a click outside when no list
  shows (#942).
- A team tab's menu takes the keyboard, and Escape closes the Leave team
  confirm while keeping the team (#944, #952).
- Starring a channel puts it in the server's Favorites instead of a second
  Favorites section (#946).
- Leaving the team on screen opens the next team's channel instead of
  leaving the old team's channel showing (#949).

## [0.1.0-beta.30] - 2026-11-16

Matty keeps syncing and notifying with its window closed, GPUI Kit 0.10,
and a new address for the website and web app.

### Changed

- On macOS, closing the main window (its close button or Cmd+W) hides
  Matty instead of closing the window, as the official desktop app does.
  New messages and notifications keep arriving, and the dock or a
  notification brings the same window back (#931).
- Built on GPUI Kit 0.10 (gpuicn 0.13.0). Typing moves and deletes whole
  emoji and accented letters in one step, a long pasted line shows the
  caret, GIF previews animate, and text fields tell screen readers what
  they hold (#928).
- Matty's website moved to <https://karyalabs.dev/matty/> and the web app
  to <https://karyalabs.dev/matty/app/>, the same origin as before, so
  servers need no new CORS setting and the browser keeps your session.
  matty.karyalabs.dev and the app's old links redirect (#930).

### Fixed

- New messages were not stored, and so never showed or notified, after
  the main window had been closed and opened again: two connections fought
  over the local cache and one lost every batch with "database is locked".
  Writes now wait their turn (#931).

## [0.1.0-beta.29] - 2026-11-15

Notifications that follow Mattermost's rules, notifications on the web,
and a round of polish.

### Added

- The web build shows notifications and plays their sound. The first click
  or key press asks the browser for permission, and clicking a
  notification opens the post or thread (#914).
- A thread's reply box has a preview, from its button or
  Cmd/Ctrl+Option+P, like the channel's composer (#921).

### Changed

- Notifications follow Mattermost's rules. The sound plays with every
  notification, and a channel's own sound setting wins over yours. Linux
  and Windows now play a sound too. You are notified when someone adds you
  to a channel and when a webhook posts as you. Out of office holds
  notifications back like Do not disturb (#911).
- Tooltips sit centered above their target, and flip below only when there
  is no room. The server switcher's rows have more room (#913, gpuicn
  0.11.10).
- The web build no longer offers shortcuts the browser keeps for itself
  (Close window, Create channel, Switch to server 1–9) in Settings ›
  Keyboard or in tooltips, unless it runs as an installed app (#923).

### Fixed

- Typing with focus resting on split view's second pane goes to that
  pane's composer (#921).
- The "no open teams" note in Join a team, and the empty notes in Browse
  channels, New message and Add members, wrap instead of being clipped
  (#913).
- Truncated labels in controls keep the bottoms of g, p and y (gpuicn
  0.11.11, #922).

## [0.1.0-beta.28] - 2026-11-13

Shortcuts that work wherever focus is, a sidebar button that brings the
sidebar back, and a window that redraws less.

### Added

- Cmd/Ctrl+B shows or hides the sidebar from anywhere outside a text field.
  While typing it stays Bold, and Cmd/Ctrl+Shift+D toggles the sidebar from
  everywhere, as before (#904).

### Changed

- Matty redraws only what changed. A click, a tooltip, a focus change or a
  switch between keyboard and mouse used to redraw the whole window; typing,
  moving through the sidebar with the keyboard and sitting idle now cost
  less CPU. Scrolling is unchanged. Matty builds GPUI from Karya Labs' fork
  for this (#895, part of #784).
- While the sidebar is hidden, the peek that slides in from the left edge
  hangs under the header, so Toggle sidebar, Back and Forward stay in reach
  (#904).

### Fixed

- A hidden sidebar comes back with the button that hid it. Resting on
  Toggle sidebar peeked the sidebar over the button, so the click that
  should pin it landed on the sidebar and nothing in the window could bring
  it back (#904).
- Shortcuts work wherever focus is. With the caret in the composer, Back
  and Forward (Cmd+[ and Cmd+] on macOS, Alt+Left and Alt+Right on the web)
  indented or moved the caret, and Previous and Next team added a cursor;
  from a sidebar row, Channel info (Ctrl+Shift+I) did nothing (#904).
- Shortcuts that hold Shift with a symbol key now work on a real keyboard:
  Expand right pane (Cmd/Ctrl+Shift+.), React to last message
  (Cmd/Ctrl+Shift+\) and Zoom in with Cmd/Ctrl+Shift+= (#904).
- The right pane's Expand button expands it over the channel, and Collapse
  is where Expand was. The button and its shortcut did nothing (#904).
- Typing after a click on a header button or on the right pane goes to the
  message box in reach instead of nowhere (#904).
- Opening a thread to reply, with Shift+Up, its reply count or Reply, puts
  the caret in the reply box (#904).

## [0.1.0-beta.27] - 2026-11-13

Join and leave teams, reorder servers, and Nix.

### Added

- Join and leave teams from inside Matty. "Join another team…" opens a
  dialog of the server's open teams, with search and a field for an invite
  link, and Matty shows the team once it has joined. "Leave team…" is in each
  team's ⋯ menu in Settings › Servers and in a team tab's right-click menu,
  and asks first (#745).
- Drag saved servers into a new order in Settings › Servers; the sidebar's
  server switcher follows it (#744).
- Run Matty with Nix: `nix run github:karyalabs/matty` (#894).

### Fixed

- Keyboard users can reach a sidebar section's + and ⋯ buttons: they show
  while focus is on the section header or on them, not only on mouse hover
  (#901, gpuicn 0.11.9).

## [0.1.0-beta.26] - 2026-11-12

Link previews laid out like Mattermost's.

### Fixed

- A link preview no longer starts with an empty row holding only the
  collapse arrow. The arrow sits on the image's top-left corner, as in
  Mattermost, and a hidden image leaves "Show image preview" in its place.
  The image keeps its own size, up to 392 × 240, instead of stretching
  across the card (#891, gpuicn 0.11.8).

## [0.1.0-beta.25] - 2026-11-12

A sidebar header that switches servers, and teams as tabs.

### Changed

- The sidebar header is a server switcher. It shows the current server
  and how many mentions wait on your other servers, and its menu lists
  only servers, with Add a server and Manage servers (#887).
- Teams are named tabs under the header, each with its own mention count
  or unread dot. Teams that don't fit go under "More", the team you're on
  always keeps a tab, and with one team there is no tab row. The tile
  strip and the team popover are gone (#887).

### Fixed

- The whole account row at the bottom of the sidebar opens the account
  menu, not just the name and avatar (#887).

## [0.1.0-beta.24] - 2026-11-12

Images that stayed blank after launch, notifications that look like
Mattermost's, and a tidier Direct messages list.

### Fixed

- Images on screen when Matty starts load again. Matty asked for them
  before your account had loaded, dropped the requests and never asked
  again, so any image not yet cached stayed an empty box until a restart
  (#882).
- Notifications are laid out exactly as the official app lays them out
  (#880).

### Changed

- The sidebar is a list of places with exactly one row selected. The
  Unreads, Mentions and Saved rows are gone: Recent mentions and Saved
  messages are buttons in the sidebar header, Threads opens with no
  thread picked, and the unread filter is a visible toggle (#883).

### Added

- Direct messages sort by recent activity, and you can message yourself
  (#876).

## [0.1.0-beta.23] - 2026-11-12

Images that never loaded, and post headers that didn't line up.

### Fixed

- An image attachment no longer stays an empty box when the server has no
  usable preview of it. Matty now loads the file itself, as Mattermost's
  own clients do, and when even that fails the tile becomes a card that
  says "Image didn't load" and opens the file (#872).
- A post's name, time and its Saved or Pinned marker sit on one line.
  The time and the marker sat a few pixels high (#872, gpuicn 0.11.6).
- Settings pages keep a readable width in wide windows (#867). On the web,
  Settings fills the page and clicks no longer reach the workspace behind
  it (#865), and a reload shows the latest deploy (#863).

## [0.1.0-beta.22] - 2026-11-11

A fix for the theme editor's preview.

### Fixed

- The theme editor's preview fits the Settings window at its default
  size. The "Not sent" label and the longest channel name were cut off
  there (#855).

## [0.1.0-beta.21] - 2026-11-11

Themes, worked out again from the contrast rules (#855).

### Added

- Five more built-in themes beside Graphite and Porcelain: Harbor (a navy
  sidebar beside a white page), Linen (warm paper), Tide (sea-tinted),
  Dusk (violet-tinted) and Ember (a dark sidebar with an orange accent).
  Each has a light and a dark mode.
- The theme editor shows the theme you are editing in light and in dark,
  side by side, as you change it. New choices: the sidebar's fill (Soft,
  Tinted, Dark or Accent), contrast (Standard or High), and a hex field
  for the accent, for a brand color. A Readability line says how many
  color pairs were checked and which is the closest to its minimum.

### Changed

- Every theme's colors now come from one set of rules: surfaces step in
  lightness so panels can be told apart, text is moved until it reaches
  its contrast on every surface it sits on, and a selected row is a step
  of grey while the accent is kept for buttons, links and counts
  (docs/DESIGN.md §2). In dark mode the page is a dark grey and no longer
  near-black, and text no longer glares.
- A mention of you is amber in every theme, links are their own color and
  no longer the button color, and the outlines of fields and switches are
  stronger.
- A muted channel's name stays readable: it was dimmed to 60% opacity.
- Settings → Appearance says "Theme" where it said "Style", and "Mode" for
  light or dark. Choices such as Light or Dark are drawn as one segmented
  control, so the choice shows at a glance.
- The gallery's cards are small drawings of the window in each theme's
  colors.

### Fixed

- On a theme with a dark sidebar beside a light page, the sidebar's
  buttons, the account button, presence dots and the title bar are drawn
  in the sidebar's own colors. They used the page's, and vanished.
- A Mattermost theme's quiet text and status text are moved to 4.5:1 when
  the theme's own colors fall short.

## [0.1.0-beta.20] - 2026-11-11

Notifications and messages that look like the official Mattermost client's.

### Changed

- Desktop notifications follow Mattermost's layout: the channel or the
  direct message partner is the title, the sender is the subtitle ("Ada
  replied in a thread" for replies), and the body is the message as plain
  text with emoji drawn. A post with only files says "Sent a file". On
  Linux and Windows the sender stays in the body, and the notification now
  shows the sender's profile picture. The macOS app bundle ships the
  full-size app icon (#850).
- A post that mentions you no longer gets a tinted row with a left bar.
  Only your own mention (and `@here`, `@channel` or `@all` when they notify
  you) is filled; other people's mentions read as plain links (#853).
- Reactions sit above the "N replies · Following" line (#853).
- A post's "Add reaction" button opens the emoji picker right beside it,
  and clicking it again closes it (#853).
- Matty is built on gpuicn 0.11.4 (#853).

### Fixed

- Clicking blank space in a message no longer starts a text selection
  (#853).
- A link preview for a page without a site name no longer leaves a blank
  row at the top of the card, and its title is in the link color (#853).

## [0.1.0-beta.19] - 2026-11-10

Peek at an unread channel from the sidebar without opening it.

### Added

- Hovering an unread channel row in the sidebar for a moment, or pressing
  Space on a focused row, opens a peek card with the channel's three newest
  posts and **Mark read** and **Open** buttons. Escape closes it and returns
  focus to the row; muted, read and selected rows never peek (#843).

### Changed

- Matty is built on gpuicn 0.11.3 (#841, #843).
- The README has current screenshots, the supported platforms and the
  benchmark numbers (#846, #847).
- Releases publish faster: release PRs skip CI, the Windows build reuses
  CI's nightly cache and the web bundle builds alongside the apps (#845).

## [0.1.0-beta.18] - 2026-11-10

A new sidebar and a full-height window with no title bar.

### Changed

- The sidebar follows the classic layout: the team header with a tile for
  each other team and server, a "Jump to…" row (Ctrl K / ⌘K), fixed rows
  for Unreads, Threads, Mentions, Drafts and Saved, sentence-case section
  headers with an unread count when collapsed, "Show unread only" in each
  section's menu, "N unread above/below" pills, and a footer with the
  account, Do not disturb, Help and Settings (#839).
- The main window has no title bar on any platform. The pane headers hold
  Toggle sidebar, Back and Forward, drag the window, and carry the window
  controls where the platform does not draw its own. While the sidebar is
  hidden, its toggle shows unreads and the window's left edge slides it in
  (#839).
- Matty is built on gpuicn 0.11.1 (#839).

## [0.1.0-beta.17] - 2026-11-10

Matty on the web starts faster and keeps up while typing, and the app
moves to the latest GPUI.

### Changed

- Matty is built on GPUI Kit 0.9.1, gpui-pre 0.3.12 and gpuicn 0.11.0
  (#830).
- Matty web caches the app in the browser and serves the page from that
  copy, with fewer round trips before the first channel (#817, #822).
- Matty web shows the first channel's counts and purpose at once (#826)
  and runs its startup constructors once (#827).
- Matty web uses the Mac keymap in Apple browsers (#815).
- The local time zone is looked up once a minute, not on every call
  (#820).

### Fixed

- Matty web decodes pictures in a worker and keeps messages laid out
  while typing (#819, #825).
- Matty web keeps the first sign-in when the browser quits soon after
  (#824).

## [0.1.0-beta.16] - 2026-11-09

The performance round from the beta.15 audit (#784): idle CPU, memory and
latency, with no change to what is on screen.

### Added

- The sign-in screen is laid out like the official clients (#779).

### Changed

- Memory stays bounded while reading back through history: posts beyond
  the window around the view are let go and loaded again when scrolled
  to (#786).
- Images drop their encoded bytes once decoded, and the lightbox decodes
  at the window's size; a memory-pressure warning flushes decoded images
  (#789, #794).
- Starting up: the launch server's sync begins before the window opens,
  and the system font list is gathered off the UI thread (#791).

### Fixed

- Presence and unread changes that alter nothing on screen no longer
  rebuild the sidebar, the switcher or the directory (#787).
- Each message body's Markdown source is made once, not every frame
  (#788).
- Transcript rows extend on append instead of being rebuilt, and
  profiles are looked up by name (#790).
- Idle repaints are gone: image passes wait for a frame, the caret stops
  blinking when idle, and the macOS sleep check runs less often (#795).
- Spinners and skeletons redraw 12 times a second instead of every frame
  (#792).
- The quick switcher gathers and lowercases its rows once per sidebar
  change, and does no row work in the switch frame or on an unchanged
  reopen (#793).
- The caret returns to the composer after a quick-switcher pick, so
  typing and Shift+Up work right away (#782).
- The add-reaction button on a message's reactions row shows only on
  hover, so a row of reactions costs nothing while idle (#796).

## [0.1.0-beta.15] - 2026-11-09

Fixes from the first benchmark against the official desktop app (#764).

### Added

- Code blocks are syntax highlighted (#777).

### Changed

- Messages show the way Mattermost shows them: line breaks stay as typed,
  tables are as wide as their content with a bold header, and headings,
  quotes and code blocks are spaced like the webapp (#773).

### Fixed

- Images take far less memory: they are decoded at the size they are
  shown, and ones off screen are let go, so a channel of photos no longer
  holds gigabytes (#774).
- Typing right after Cmd+K always reaches the quick switcher, and it no
  longer opens with the last pick's matches (#771).
- A code fence closed on a line with text after it no longer swallows
  the rest of the message (#773).

### Fixed

- Messages read the way Mattermost shows them (#773): each typed line
  break stays a line break, code blocks are syntax-highlighted, tables are
  as wide as their content with a bold header and cell rules, headings sit
  closer to their text, quotes are no longer faded, and a code fence with
  text after it (```` ``` #783 ````) ends the block.

## [0.1.0-beta.14] - 2026-11-09

### Changed

- Graphite is the default theme again, and the sign-in screen is no
  longer navy when the Mattermost theme is chosen (#768).

### Fixed

- Shortcuts such as Cmd+, keep working after a menu, popover or dialog
  closes, without a click in the composer first (#766).

## [0.1.0-beta.13] - 2026-11-08

### Fixed

- Link previews show their image when it redirects to another site or
  comes without an image type, as Figma's does (#756).

## [0.1.0-beta.12] - 2026-11-08

Fixes for the paper-cuts found in beta.11 (#748).

### Added

- Right-click a link to open it or copy its address; right-clicking no
  longer opens the link (#757).
- The sidebar channel menu has "Copy link" (#754).

### Fixed

- Clicking a control in a message (code block copy, Show more, a reaction,
  an image, a mention) no longer opens the thread (#749).
- Clicking the root of the open thread no longer empties the thread pane
  (#750).
- Pressing a reaction and moving the mouse no longer starts a text
  selection (#758).
- In Settings, the selected row keeps its look on hover (#751).
- Tooltips follow the theme instead of always being light (#752).
- The status tooltip in the sidebar is the same card as a reaction's (#753).
- SVG files preview (#755).
- Link previews show images that the site gives without a size, such as
  Figma's (#756).

## [0.1.0-beta.11] - 2026-11-08

A new Settings window, and a team switcher in place of the team rail.

### Added

- Settings opens in its own window (Cmd/Ctrl+,) with a search field and
  seven sections: General, Appearance, Messages, Notifications, Servers,
  Keyboard and Advanced. Keyboard lists every shortcut; Advanced can cap and
  clear the image and file cache (#740).
- Settings › Servers lists your servers and teams: switch to one, reorder
  servers, sign out or remove one, or join another team (#741).
- Appearance shows your styles as a gallery of cards. Changing a preset or
  your Mattermost theme saves your own copy; rename, delete and share saved
  styles from the gallery (#742).

### Changed

- The team rail is gone. Click the team name at the top of the sidebar to
  switch teams and servers; a badge there counts what waits in the others,
  and Cmd/Ctrl+Alt+1–9 and Cmd/Ctrl+1–9 still jump to a team or server (#741).
- Preferences is now Settings, and the keyboard shortcuts dialog is its
  Keyboard page (#740).

## [0.1.0-beta.10] - 2026-11-08

Matty now looks like your other Mattermost apps.

### Changed

- Matty uses your account's Mattermost theme by default, and Mattermost's
  Denim until your account's theme has loaded. Your saved choice in
  Preferences › Appearance stays as it was.

### Fixed

- Text on macOS no longer looks bold or semi-bold next to the official
  Mattermost client. Matty draws text without macOS font smoothing, as
  Mattermost does (#726).

## [0.1.0-beta.9] - 2026-11-07

Styles you can save and share, and any font you like.

### Added

- Choose any interface and code font installed on your computer, or add
  your own font files.
- Save several named styles and switch between them in Preferences ›
  Appearance › Styles. Share a style by copying it as text or saving it to a
  file, and paste or open one someone shared. Pasting a Mattermost theme's
  colors turns it into your own style, and "Make it my own" does the same
  for your account's Mattermost theme (#707). Saved and shared styles carry
  their interface and code fonts.

### Changed

- Windows uses the Matty icon for the app, its windows and the installer.
- gpuicn 0.9.13: "Show more" works everywhere, dragging and scrolling
  redraw less, and the shortcut sheet and delete dialog are built only
  while open.

## [0.1.0-beta.8] - 2026-11-07

A new look, and styles you can make your own (#698).

### Added

- Appearance's Colors is a gallery: Graphite, Porcelain, Your own and My
  Mattermost theme, each drawn as a small window in its colors. Your own
  opens an editor for the accent (swatches or a color picker), the greys
  and the corners, with a guard that keeps text readable.
- Matty > Check for updates… and a Check now row under Preferences >
  Advanced > Updates.

### Changed

- Matty is set in IBM Plex Sans and Mono, with Graphite and Porcelain
  color presets.
- "Overlap" is Matty's new app icon.
- The channel and the thread pane share one message row, so they look
  and behave the same.
- gpuicn 0.9.12.
- Matty on the web moved to <https://karyalabs.dev/matty/>, which opens the
  sign-in card for your own server, and the demo workspace to
  <https://demo.karyalabs.dev/matty/>. matty.jha.sh redirects to the demo.
  Mattermost servers that allowed `https://matty.jha.sh` for CORS need
  `https://karyalabs.dev` instead.

## [0.1.0-beta.7] - 2026-11-07

The jank and paper-cut review (#670): smoother scrolling, and the rough
edges found when comparing Matty with the official Mattermost clients.

### Added

- Clicking a message opens its thread. Links, buttons, reactions,
  attachments and selecting text work as before.
- Long messages collapse behind "Show more", and code blocks have a copy
  button.
- The thread pane's React button opens the full emoji picker, as in the
  channel.

### Changed

- Quick reactions are a row of your three most-used emoji in the hover
  toolbar, starting from 👍 😀 👋, instead of a named menu of six.
- Hovering a reaction shows the emoji large, who reacted, and whether a
  click adds or removes yours.
- The typing line sits under the composer, so no empty strip is kept above
  it.
- Scrolling is smoother: panes that didn't change are reused instead of
  rebuilt every frame, message menus and the hover toolbar are built only
  when used, and release builds optimize the drawing crates for speed.
- Matty on the web is faster, no longer freezes, and has a much bigger
  demo.
- gpuicn 0.9.11.

### Fixed

- The image viewer closes with Escape or a click outside the image.
- Emoji shortcodes such as `:clown_face:` show as emoji.
- A DM's custom status sits after the name, and hovering it shows the
  status text, so the "more" button no longer covers it.
- Sending while scrolled up jumps to your message.
- In the thread pane, linked images open in the image viewer, preview
  images shrink with the column, and the reply composer has the
  formatting row.

## [0.1.0-beta.6] - 2026-11-07

The first release cut through a release PR, and the first from the
karyalabs organization.

### Added

- Jumping to a permalink for a channel you're not in offers to join it.
- Groundwork for translations: the sidebar, channel view, right pane,
  threads, Preferences, slash commands, embeds and pop-out windows read
  their text from Fluent files (English only for now; #225).

### Changed

- The Threads header's "Mark all as read" is an icon with a tooltip.
- gpuicn 0.9.7, with its built-in strings following the app's locale.
- Repository, release and update links point at `karyalabs/matty`.
- Releases are cut by merging a release PR instead of pushing a tag; the
  version in `Cargo.toml` now carries the pre-release suffix.

## [0.1.0-beta.5] - 2026-11-05

The beta 3 review fixes (#612). Earlier betas: see the
[GitHub releases](https://github.com/karyalabs/matty/releases).

[Unreleased]: https://github.com/karyalabs/matty/compare/v1.6.0...HEAD
[1.6.0]: https://github.com/karyalabs/matty/releases/tag/v1.6.0
[1.5.0]: https://github.com/karyalabs/matty/releases/tag/v1.5.0
[1.4.0]: https://github.com/karyalabs/matty/releases/tag/v1.4.0
[1.3.2]: https://github.com/karyalabs/matty/releases/tag/v1.3.2
[1.3.1]: https://github.com/karyalabs/matty/releases/tag/v1.3.1
[1.3.0]: https://github.com/karyalabs/matty/releases/tag/v1.3.0
[1.2.0]: https://github.com/karyalabs/matty/releases/tag/v1.2.0
[1.1.0]: https://github.com/karyalabs/matty/releases/tag/v1.1.0
[1.0.3]: https://github.com/karyalabs/matty/releases/tag/v1.0.3
[1.0.2]: https://github.com/karyalabs/matty/releases/tag/v1.0.2
[1.0.1]: https://github.com/karyalabs/matty/releases/tag/v1.0.1
[1.0.0]: https://github.com/karyalabs/matty/releases/tag/v1.0.0
[1.0.0-rc.8]: https://github.com/karyalabs/matty/releases/tag/v1.0.0-rc.8
[1.0.0-rc.7]: https://github.com/karyalabs/matty/releases/tag/v1.0.0-rc.7
[1.0.0-rc.6]: https://github.com/karyalabs/matty/releases/tag/v1.0.0-rc.6
[1.0.0-rc.5]: https://github.com/karyalabs/matty/releases/tag/v1.0.0-rc.5
[1.0.0-rc.4]: https://github.com/karyalabs/matty/releases/tag/v1.0.0-rc.4
[1.0.0-rc.3]: https://github.com/karyalabs/matty/releases/tag/v1.0.0-rc.3
[1.0.0-rc.2]: https://github.com/karyalabs/matty/releases/tag/v1.0.0-rc.2
[1.0.0-rc.1]: https://github.com/karyalabs/matty/releases/tag/v1.0.0-rc.1
[0.1.1-alpha.2]: https://github.com/karyalabs/matty/releases/tag/v0.1.1-alpha.2
[0.1.1-alpha.1]: https://github.com/karyalabs/matty/releases/tag/v0.1.1-alpha.1
[0.1.0-beta.36]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.36
[0.1.0-beta.35]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.35
[0.1.0-beta.34]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.34
[0.1.0-beta.33]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.33
[0.1.0-beta.32]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.32
[0.1.0-beta.31]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.31
[0.1.0-beta.30]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.30
[0.1.0-beta.29]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.29
[0.1.0-beta.28]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.28
[0.1.0-beta.27]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.27
[0.1.0-beta.26]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.26
[0.1.0-beta.25]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.25
[0.1.0-beta.24]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.24
[0.1.0-beta.23]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.23
[0.1.0-beta.22]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.22
[0.1.0-beta.21]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.21
[0.1.0-beta.20]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.20
[0.1.0-beta.19]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.19
[0.1.0-beta.18]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.18
[0.1.0-beta.17]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.17
[0.1.0-beta.16]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.16
[0.1.0-beta.15]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.15
[0.1.0-beta.14]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.14
[0.1.0-beta.13]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.13
[0.1.0-beta.12]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.12
[0.1.0-beta.11]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.11
[0.1.0-beta.10]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.10
[0.1.0-beta.9]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.9
[0.1.0-beta.8]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.8
[0.1.0-beta.7]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.7
[0.1.0-beta.6]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.6
[0.1.0-beta.5]: https://github.com/karyalabs/matty/releases/tag/v0.1.0-beta.5
