---
title: Channels and messages
pageTitle: Mattermost channels and messages in Matty
description: Write, edit and schedule messages in Matty. Learn how to mention teammates, share files and use slash commands in Mattermost channels.
order: 2
---
# Channels and messages

## Writing

Type in the box at the bottom of a channel and press Enter to send. [[Shift+Enter]] starts a new line. If you would rather Enter start a new line, change **Settings › Messages › Send messages with** to Ctrl+Enter, or to "Enter, but not in code" so Enter adds lines inside a code block.

What you type and leave unsent is kept as a draft, even when you switch channels or quit. **Drafts** in the sidebar lists every unsent message, and **Sync drafts** in Settings › Messages shares them with Mattermost's other apps.

## Formatting

Messages use Markdown, as in Mattermost: `**bold**`, `*italic*`, `~~strike~~`, `` `code` ``, code blocks between three backticks, `> quotes`, lists, tables, links and headings. The **formatting bar** ([[Ctrl+Alt+T]]) has buttons for the everyday ones; code blocks, checklists, tables, dates, Preview and saved replies are in its **…** menu, by name. Shortcuts work on the selected text:

- [[Ctrl+B]] bold, [[Ctrl+I]] italic, [[Ctrl+Shift+X]] strikethrough, [[Ctrl+Shift+C]] inline code
- [[Ctrl+Alt+K]] link, [[Shift+Alt+9]] quote, [[Shift+Alt+8]] bulleted list, [[Shift+Alt+7]] numbered list
- [[Ctrl+Alt+P]] shows the message as it will post, above the box

**Messaging help** in the account menu's Help has the full formatting reference.

## Emoji, GIFs and reactions

- Type `:` and a few letters for emoji suggestions, or open the picker with [[Ctrl+Shift+E]]. The picker's **GIFs** tab searches GIPHY when your server has GIFs turned on.
- Your server's custom emoji appear alongside the standard set. **Custom emoji** in the account menu adds your own.
- Hover a message to react with a recent emoji, or pick another. [[Ctrl+Shift+\\]] reacts to the last message. Click a reaction to add or remove yours; hover it to see who reacted.
- **Settings › Messages** sets your skin tone, whether `:)` turns into 🙂, and which quick reactions show on hover.

## Mentions

Type `@` and a name to mention someone. They get a notification, depending on their settings. `@channel`, `@here` and `@all` reach everyone in the channel (in a large channel Matty asks first), and `@` followed by a user group's name reaches the group. Type `~` and a channel's name to link to it.

## Files and images

Drag files onto a channel, paste an image, click the paperclip, or press [[Ctrl+U]]. Files upload while you finish writing. Click an image to view it full size; files show a preview where Matty can draw one, and **Download** saves them to your download folder (**Settings › General**). After your first download, a downloads button in the window's top bar lists them (desktop only).

## Editing, deleting and more

Hover a message, or select it, for its actions. The **More** menu has the rest.

- **Edit**: press [[Up]] in an empty box to edit your last message, or choose Edit. Edits don't notify anyone mentioned again. An edited message's **View edit history** shows earlier versions, and you can restore one of your own.
- **Delete** removes the message for everyone.
- **Reply** opens the message's thread. See [Threads](/matty/guide/threads/).
- **Save** keeps a message in your Saved list. **Pin to channel** shows it in the channel's Pinned messages for everyone.
- **Forward** sends it to another channel or person as a quoted card, with your comment above it.
- **Remind me** brings it back as a reminder in 30 minutes, an hour, two hours, tomorrow, or at a time you pick.
- **Mark as unread** marks the channel unread from that message.
- **Copy link**, **Copy text** and **Copy as Markdown**. Links open in the browser; set **Settings › Messages › Copy links as** to App link for `mattermost://` links, which open in Matty or the Mattermost desktop app. A file's menu also has **Copy public link** where your server allows public links, and a message with several files has **Download all**.
- **Move thread** moves a message and its replies to another channel, where the server allows it.
- **Quarantine for Review** sends a message to your server's content reviewers, where your admin has turned that on.

To work from the keyboard, press [[Shift+Tab]] in the message box to select the last message, move with [[Up]] and [[Down]], and press a key: [[R]] reply, [[E]] edit, [[+]] react, [[S]] save, [[P]] pin and more, listed on the [shortcuts page](/matty/guide/keyboard/#a-selected-message).

[[Ctrl+Up]] and [[Ctrl+Down]] in the box bring back messages you sent earlier, and [[Shift+Up]] in an empty box replies to the last message.

## Scheduling messages

Click the clock button beside Send to post later: tomorrow morning, next Monday, or at a time you choose. Scheduled messages post from the server, so Matty can be closed. The **Scheduled** tab of Drafts lists them, to edit, send now or delete.

## Priority and acknowledgements

Where your server allows it, the priority button in the formatting bar marks a message **Important** or **Urgent**, asks people to **acknowledge** it, or keeps notifying the people mentioned until they read it (persistent notifications). An **Acknowledge** button appears on such messages.

## Burn-on-read messages

Where your server has it on, **Burn-on-read** in the formatting bar's **…** menu sends a message that each person sees only after clicking it, and that is deleted for them a set time after they open it. As the sender you can delete it for everyone at once.

## Slash commands

Type `/` at the start of the box for commands: `/away`, `/dnd`, `/online` and `/offline` set your status; `/msg`, `/groupmsg`, `/join`, `/leave`, `/invite` and `/kick` move people and conversations; `/header`, `/purpose` and `/rename` edit the channel; `/mute`, `/search`, `/shortcuts`, `/settings`, `/me`, `/shrug`, `/code`, `/echo`, `/expand`, `/collapse` and `/logout` do what they say. Commands that your server's integrations add appear in the same list, and app buttons and forms in messages work as they do in Mattermost.

## Reading a channel

- A line marks **New messages** since you last read the channel. Press [[Esc]] to mark the channel read, or [[Shift+Esc]] to mark every channel read.
- **Settings › Messages › Open unread channels at** chooses whether a channel opens where you left off or at the newest message.
- Link previews show a card for a web page; `/collapse` and `/expand` hide or show them for you. Images from other sites load always or only when you click, as set in **Settings › Messages › Load remote images**.
- The channel header shows the topic, members, pinned messages and files. **Bookmarks** under the header keep links and files for everyone in the channel.
