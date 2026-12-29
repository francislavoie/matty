## Settings (main_window/settings_pages.rs, settings_view.rs)

prefs-title = Settings
prefs-sections = Settings sections
prefs-synced = Synced with your Mattermost account

prefs-section-general = General
prefs-section-appearance = Appearance
prefs-section-messages = Messages
prefs-section-links = Links
prefs-section-notifications = Notifications
prefs-section-servers = Servers
prefs-section-keyboard = Keyboard
prefs-section-advanced = Advanced

prefs-summary-general = How Matty starts, where files go and how it updates.
prefs-summary-general-web = Which version of Matty this is, and the usage count.
prefs-summary-appearance = How Matty looks on this computer.
prefs-summary-messages = How messages read and how you write them.
prefs-summary-links = Links from other apps, and where every other link goes.
prefs-summary-links-cannot = Links from other apps.
prefs-summary-notifications = What notifies you, and how.
prefs-summary-servers = The servers you're signed in to, and your teams.
prefs-summary-keyboard = Every shortcut.
prefs-summary-advanced = Logs, the cache, and starting over.
prefs-this-computer = This computer only
# After a setting's description, where it is kept elsewhere than the rest of
# its card.
prefs-kept-here = Only on this computer.
prefs-kept-account = Synced with your account.
# Folds a card's rarely changed settings; the count says how many of them
# differ from their defaults.
prefs-more-options = More options
prefs-more-options-for = More options, { $card }
prefs-more-changed = { $count ->
    [one] 1 changed
   *[other] { $count } changed
}
prefs-cancel = Cancel

settings-search = Search settings
settings-search-results = Search results
# Over a search result's card: the page it is on, then the card's name.
settings-search-place = { $section } › { $card }
settings-search-go = Show { $place }
settings-search-none = No settings match “{ $query }”
settings-search-none-detail = Try another word, or press Esc to go back.
settings-signed-in-as = Signed in as { $name } on { $host }
settings-version = Matty { $version }
settings-version-beta = Matty { $version } (Beta)

## General

prefs-window = Startup and window
prefs-close-to-tray = Keep running when closed
prefs-close-to-tray-detail = Closing the window leaves Matty in the tray.
prefs-launch-at-login = Open at login
prefs-launch-at-login-detail = Start Matty when you sign in.
prefs-launch-minimized = Start minimized
prefs-launch-minimized-detail = When Matty opens at login, it waits in the background instead of opening its window.
prefs-files = Files
prefs-download-folder = Download folder
prefs-download-folder-default = Your Downloads folder
prefs-download-folder-change = Change…
prefs-download-folder-change-label = Change download folder
prefs-download-folder-choose = Choose

## Other words the search finds settings by, never shown: what people in
## this language call them, in lower case, apart by spaces.
prefs-words-style = theme themes colors colours color scheme skin look
prefs-words-mode = theme color scheme colors colours appearance night dark mode light mode
prefs-words-font = font fonts typeface
prefs-words-text-size = font size zoom bigger smaller larger
prefs-words-clock = time format am pm 12h 24h
prefs-words-usage = telemetry analytics tracking statistics privacy
prefs-words-format-bar = toolbar markdown
prefs-words-spelling = language spellcheck spell check dictionary
prefs-words-motion = animation animations
prefs-words-notifications = notification preferences
prefs-words-launch = autostart startup boot start

## Appearance

prefs-theme = Theme
prefs-mode = Mode
prefs-theme-system = System
prefs-theme-light = Light
prefs-theme-dark = Dark
prefs-theme-from-mattermost = Your Mattermost theme decides this itself.
prefs-theme-from-pasted = This Mattermost theme decides this itself.
prefs-theme-detail = System follows your computer's setting.
prefs-light-dark = Light or dark
prefs-colors-graphite = Graphite
prefs-colors-porcelain = Porcelain
prefs-colors-harbor = Harbor
prefs-colors-linen = Linen
prefs-colors-tide = Tide
prefs-colors-dusk = Dusk
prefs-colors-ember = Ember
prefs-theme-about-graphite = Quiet ink on grey
prefs-theme-about-porcelain = Cool white, lapis accent
prefs-theme-about-harbor = Navy sidebar, blue accent
prefs-theme-about-linen = Warm paper, clay accent
prefs-theme-about-tide = Sea-tinted, teal accent
prefs-theme-about-dusk = Violet-tinted
prefs-theme-about-ember = Dark sidebar, orange accent
prefs-colors-custom = Custom theme
prefs-accent = Accent
prefs-accent-detail = Buttons, links, badges and the focus ring.
prefs-accent-hex = Accent as a hex color
prefs-accent-hex-detail = Type or paste a hex color, such as your team's brand color.
prefs-accent-adjusted = Matty moved this color a little where a button label or a link would be hard to read.
prefs-accent-ink = Ink
prefs-accent-lapis = Lapis
prefs-accent-blue = Blue
prefs-accent-teal = Teal
prefs-accent-green = Green
prefs-accent-amber = Amber
prefs-accent-orange = Orange
prefs-accent-clay = Clay
prefs-accent-rose = Rose
prefs-accent-violet = Violet
prefs-greys = Background
prefs-greys-detail = The tint of the window, panels and lines.
prefs-greys-neutral = Neutral
prefs-greys-cool = Cool
prefs-greys-warm = Warm
prefs-greys-tinted = Tinted
prefs-corners = Corners
prefs-corners-square = Square
prefs-corners-soft = Soft
prefs-corners-round = Round
prefs-sidebar-fill = Sidebar
prefs-sidebar = Sidebar
prefs-sidebar-times = Show when each channel was last active
prefs-sidebar-times-detail = A short time at the end of each row, such as 5m, 3h or Mon. It hides while the row shows a mention count.
# How many messages are unread, on each unread row (#1879).
prefs-sidebar-unread-counts = Show unread message counts
prefs-sidebar-unread-counts-detail = An unread row ends with how many messages are new, in place of the dot. Mentions still show their badge.
prefs-sidebar-fill-detail = Dark and Accent keep a dark sidebar beside a light window.
prefs-sidebar-fill-soft = Soft
prefs-sidebar-fill-tinted = Tinted
prefs-sidebar-fill-dark = Dark
prefs-sidebar-fill-accent = Accent
prefs-contrast = Contrast
prefs-contrast-detail = High makes text and outlines stronger.
prefs-contrast-standard = Standard
prefs-contrast-high = High
prefs-preview = Preview
prefs-preview-detail = This theme in light and in dark, with the states you meet most.
prefs-preview-threads = Threads
prefs-preview-channels = Channels
prefs-preview-general = general
prefs-preview-town-square = town-square
prefs-preview-design = design
prefs-preview-random = random
prefs-preview-archive = archive
prefs-preview-ada = Ada Lovelace
prefs-preview-sam = Sam Okafor
prefs-preview-message = The notes are in
prefs-preview-link = the plan
prefs-preview-mention = @you
prefs-preview-reply = can you take a look?
prefs-preview-save = Save
prefs-preview-cancel = Cancel
prefs-preview-saved = Saved
prefs-preview-failed = Not sent
prefs-preview-composer = Write to general
prefs-preview-topic = Selected, unread, hovered and muted rows
prefs-readability = Readability
prefs-readability-good = Readable
prefs-readability-passes = All { $count } color pairs pass WCAG AA in light and dark. The closest is { $pair }, at { $ratio }:1.
prefs-readability-high = All { $count } color pairs pass in light and dark, and text reaches at least { $ratio }:1 ({ $pair }).
prefs-readability-failing = { $count ->
        [one] One color pair is
       *[other] { $count } color pairs are
    } below WCAG AA, starting with { $pair }.
prefs-text-motion = Text and motion
prefs-styles-name = Theme name
prefs-styles-default-name = My theme
prefs-styles-saved = Saved as “{ $name }”.
prefs-styles-full = You can keep up to { $count } themes. Delete one to save another.
prefs-styles-deleted = Deleted “{ $name }”.
prefs-styles-paste = Paste theme
prefs-styles-open = Open file…
prefs-styles-copy = Copy theme
prefs-styles-export = Save to file…
prefs-styles-copied = Copied. Anyone can paste it into Matty's themes.
prefs-styles-file-saved = Saved { $file }.
prefs-styles-file-failed = Matty couldn't save that file.
prefs-styles-not-a-style = That isn't a Matty theme or a Mattermost theme.
prefs-styles-too-new = That theme is from a newer Matty. Update Matty to use it.
prefs-styles-copy-name = { $name } copy
prefs-styles-imported-name = Imported theme
prefs-styles-renamed = Renamed to “{ $name }”.
prefs-style = Theme
prefs-style-from-mattermost = { $name } comes from your Mattermost account
prefs-style-mattermost = Your Mattermost theme
prefs-style-saved = Saved by you
prefs-style-saved-mattermost = Mattermost theme
prefs-style-unsaved = Not saved yet
prefs-style-card-selected = { $name }, selected
prefs-style-options = { $name } options
prefs-style-new = New theme from { $name }
prefs-style-share = Share
prefs-style-rename = Rename…
prefs-style-delete = Delete…
prefs-style-rename-title = Rename theme
prefs-style-rename-confirm = Rename
prefs-style-delete-title = Delete “{ $name }”?
prefs-style-delete-detail = The theme goes from this computer. Anyone you shared it with keeps their copy.
prefs-style-delete-confirm = Delete
prefs-customise = Edit { $name }
prefs-customise-forks = Changes go to a copy
prefs-contrast-tag = Hard to read
prefs-contrast-warning = { $count ->
        [one] One color pair in this theme falls
       *[other] { $count } color pairs in this theme fall
    } below WCAG AA contrast (4.5:1 for text, 3:1 for other UI), such as { $examples }.
prefs-contrast-pair = { $name } ({ $ratio }:1)
prefs-list-and = { $rest } and { $last }
prefs-list-separator = {", "}
prefs-text-size = Text size
prefs-display = Message display
prefs-display-standard = Standard
prefs-display-compact = Compact
prefs-display-standard-hint = Avatars and a name line above each message.
prefs-display-compact-hint = One line per message, with the time in the margin.
prefs-clock = Clock
prefs-clock-12 = 12-hour
prefs-clock-24 = 24-hour
prefs-date-style = Dates
prefs-date-style-detail = How days and dates are written.
prefs-date-style-month = Dec 16, 2026
prefs-date-style-day = 16 Dec 2026
prefs-date-style-iso = 2026-12-16
prefs-week-start = Week starts on
prefs-week-start-detail = For calendars and "This week" in search.
prefs-week-start-system = As my region
prefs-week-start-monday = Monday
prefs-week-start-sunday = Sunday
prefs-zone = Time zone
prefs-zone-detail = Others see your local time on your profile.
prefs-zone-automatic = Automatic
prefs-zone-automatic-named = Automatic ({ $zone })
prefs-names-label = Show names as
prefs-names-nickname = Nickname
prefs-names-full = Full name
prefs-names-username = Username
prefs-names-nickname-hint = The nickname, else the full name, else the username.
prefs-names-full-hint = The full name, else the username.
prefs-names-username-hint = Usernames only.
prefs-names-locked = Your server sets how names show.
prefs-motion = Motion
prefs-reduce-motion = Reduce motion
prefs-reduce-motion-detail = Panes and banners change without sliding, and animated emoji hold still.

## Messages

prefs-send = Send messages with
prefs-undo-send = Undo send
prefs-undo-send-detail = Sent messages wait this long, with Undo, before they go. Messages with files aren't held.
prefs-undo-send-off = Off
prefs-undo-delete = Undo delete
prefs-undo-delete-detail = Deleted messages stay this long, dimmed, with Undo and Delete now. Others can still read them until they go.
prefs-attachment-check = Check for forgotten files
prefs-attachment-check-detail = Asks before a message that says "attached" goes without a file.
prefs-duplicate-check = Check for repeated messages
prefs-quiet-thread-check = Check before waking a quiet thread
prefs-quiet-thread-check-detail = Asks before a reply goes to a thread nobody has replied to for a month, since it notifies everyone following it.
prefs-duplicate-check-detail = Asks before the same message goes to the same place twice within half a minute.
prefs-mention-check = Check mentions for typos
prefs-mention-check-detail = Asks "Did you mean…?" when an @mention names nobody in the channel but is a letter or two from someone who is.
prefs-clean-links = Clean pasted links
prefs-clean-links-detail = Removes tracking parameters such as utm_source and fbclid from a web address you paste.
prefs-paste-code = Paste code as a code block
prefs-paste-code-detail = Puts pasted code in a code block, so Markdown leaves it as it is. Undo right after to paste it as plain text.
prefs-secret-check = Check for secrets
prefs-guard-outside = Check where others can read
prefs-guard-outside-detail = Asks before each message in a channel with guests or shared with another organization. A channel's own "Stop asking before I send here" still wins.
prefs-secret-check-detail = Asks before a message that looks like it holds a private key or access token goes.
prefs-undo-send-seconds = { $seconds } seconds
prefs-send-enter = Enter
prefs-send-cmd-enter = Cmd+Enter
prefs-send-ctrl-enter = Ctrl+Enter
prefs-send-code-blocks = Enter, but not in code
prefs-send-enter-hint = Shift+Enter starts a new line.
prefs-send-mod-enter-hint = Enter starts a new line.
prefs-send-code-blocks-hint = In a code block opened with ```, Enter starts a new line and { $key } sends.
prefs-link-previews = Website link previews
prefs-link-previews-detail = A card with the title and picture of a linked page, under messages with links.
prefs-collapse-previews = Collapse link previews
prefs-collapse-previews-detail = Previews start closed. Each message's toggle still opens them.
prefs-preview-muted = Sites without previews
prefs-preview-muted-detail = Links to these sites show no card or picture. Right-click a link to add its site.
prefs-preview-muted-none = None
prefs-join-leave = Join and leave messages
prefs-join-leave-detail = When people join, leave or are added to a channel. Yours always show.
prefs-show-typing = Show when someone is typing
prefs-show-typing-detail = The line under the message box names who is typing. Off, it stays empty.
prefs-collapse-unreads = Collapse categories with unread channels
prefs-collapse-unreads-detail = A collapsed sidebar category hides its unread channels and mentions too. The open channel stays.
prefs-open-at = Open unread channels at
prefs-open-at-detail = Where the messages start when a channel has new ones.
prefs-open-at-left-off = Where I left off
prefs-open-at-newest = The newest message
prefs-colorize-names = Colorize names
prefs-colorize-names-detail = Each person's name gets a color of its own, to tell people apart at a glance.
prefs-quick-reactions = Quick reactions
prefs-quick-reactions-detail = Your recent emoji in a message's hover bar, one click to react.
prefs-hover-buttons = Message toolbar
prefs-hover-reply = Reply in thread
prefs-hover-save = Save
prefs-hover-forward = Forward
prefs-hover-copy-link = Copy link
prefs-hover-mark-unread = Mark as unread
prefs-hover-pin = Pin to channel
prefs-formatting = Message formatting
prefs-formatting-detail = Bold, lists, code and other Markdown. Off, messages show exactly as typed.
prefs-last-active = Share when I was last online
prefs-last-active-detail = Others see "Last online" on your profile while you're away or offline.
prefs-emoticons = Emoticons as emoji
prefs-emoticons-detail = Show :) as 🙂, <3 as ❤️ and other emoticons as emoji.
prefs-sync-drafts = Sync drafts
prefs-sync-drafts-detail = Unsent messages follow you to your other devices. Off, they stay on this computer.
prefs-click-to-reply = Click to open threads
prefs-click-to-reply-detail = A click anywhere on a message opens its thread.
prefs-width = Message width
prefs-width-detail = Centered keeps messages and the composer to a readable column on wide windows.
prefs-width-full = Full width
prefs-width-centered = Centered
prefs-avatar-status = Availability on avatars
prefs-avatar-status-detail = A dot on each message's avatar for whether its author is online, away or busy.
prefs-visible-dms = Direct messages in the sidebar
prefs-visible-dms-detail = The most recent conversations; unread ones always show.
prefs-visible-dms-all = All
prefs-unread-section = Group unread channels separately
prefs-unread-section-detail = Unread channels and messages gather at the top of the sidebar.
prefs-remote-images = Load remote images
prefs-remote-images-always = Always
prefs-remote-images-ask = Ask first
prefs-remote-images-always-hint = Images from other sites show in messages and previews, through your server's image proxy when it has one.
prefs-remote-images-ask-hint = Images from other sites wait until you click them.
prefs-reading = Reading
prefs-dates = Dates and times
prefs-unread-threads = Unread messages and threads
prefs-checks = Checks before sending
prefs-links = Your links and lists
prefs-own-choices-card = Channels and people with your own choices
prefs-read-at-bottom = Mark read only at the newest message
prefs-read-at-bottom-detail = A channel with more new messages than fit on screen stays unread until you scroll down to the newest one.
prefs-next-unread = Show Next unread at the end of a channel
prefs-next-unread-detail = Under the newest message, a link to the next channel with something new. Off, the Next unread channel shortcut still goes there.
prefs-fold-bot-posts = Group runs of bot posts
prefs-fold-bot-posts-detail = Four or more bot and integration posts in a row show as one line with Show, the newest still on its own. Off, every post shows.
prefs-writing = Writing
prefs-privacy = Privacy
prefs-format-bar = Formatting bar
prefs-format-bar-detail = Bold, italic, link, list and other buttons under the message box. Aa beside Send shows or hides it too.
prefs-check-spelling = Check spelling
prefs-check-spelling-detail = Underlines misspelled words as you write. Right-click one for suggestions.
prefs-dictionary = Words I added
prefs-dictionary-detail = Words you added to the dictionary are never underlined. Remove one to have it checked again.
prefs-spelling-language = Spelling language
prefs-spelling-language-detail = The dictionary that checks what you write. Automatic uses your system language.
prefs-spelling-automatic = Automatic
prefs-skin-tone = Emoji skin tone
prefs-skin-tone-detail = For hands and people in the emoji picker.
prefs-skin-tone-option = Skin tone { $tone }
prefs-collapsed-threads = Collapsed reply threads
prefs-collapsed-threads-detail = Replies stay in their thread instead of the channel.
prefs-auto-unfollow-quiet = Unfollow quiet threads by themselves
prefs-auto-unfollow-quiet-detail = Once a day, read threads with no reply in { $days } days are unfollowed, with Undo. A thread you bring back stays followed.

## Notifications

prefs-troubleshoot = Troubleshooting
prefs-test-notification = Send a test notification
prefs-test-notification-detail = Not getting notifications? Your server's system bot sends you one on every device you're signed in on.
prefs-test-notification-sent = Sent. It arrives as a direct message from the system bot; if no notification shows, check this computer's notification settings for Matty.
prefs-test-notification-send = Send
prefs-test-notification-failed = Couldn't send a test notification: { $error }
prefs-notifications-offline = Notification settings show once Matty is connected to your server.
prefs-what-notifies = What notifies you
prefs-words-people = Words and people
prefs-how-notified = Sound and look
prefs-quiet-time = Quiet time
prefs-phone-email = Phone and email
prefs-reminders-card = Reminders and summaries
prefs-status = Status
prefs-dnd = Do not disturb
prefs-dnd-reply-group = While on Do not disturb
prefs-urgent-words = Let urgent messages through
prefs-urgent-words-detail = During Do not disturb and quiet hours, a direct message or a message that names you still notifies when it has one of these words. Bots and muted channels stay quiet.
prefs-urgent-words-placeholder = Add a word or phrase
prefs-dnd-reply = Answer direct messages for me
prefs-dnd-reply-detail = The first direct message from each person gets one reply saying you'll answer later. Only while Matty is running.
prefs-desktop = Desktop notifications
# In the browser, when it has not allowed Matty's notifications.
prefs-browser-off = Browser notifications are off
prefs-browser-off-detail = Allow them so mentions and messages notify you while Matty is in another tab.
prefs-browser-allow = Allow notifications
prefs-browser-blocked = Browser notifications are blocked
prefs-browser-blocked-detail = Your browser blocks notifications from this site. Allow them in the site's settings (the icon left of the address), then reload the page.
prefs-desktop-label = Notify me about
prefs-desktop-all = All messages
prefs-desktop-mention = Mentions
prefs-desktop-none = Nothing
prefs-desktop-threads = Replies in threads I follow
prefs-desktop-threads-detail = Notify for every reply, not only mentions.
prefs-replies = Reply notifications
prefs-replies-detail = Which replies notify you without a mention, here, on your phone and by email.
prefs-replies-any = Threads I start or reply to
prefs-replies-root = Threads I start
prefs-replies-never = Only mentions
prefs-own-choices = Channels with your own choices
prefs-own-choices-none = None yet. Choices you make for one channel alone, such as hiding its bots or giving it a name of your own, show here.
prefs-own-choices-gone = A channel you left
prefs-own-choices-open = Open
prefs-own-choices-reset = Reset
# People the user made choices about (#1887).
prefs-people-choices = People with your own choices
prefs-people-choices-none = None yet. Choices you make about one person on their profile card, such as VIP or a note, show here.
prefs-people-vip = VIP
prefs-people-dnd = Can reach you in Do not disturb
prefs-people-online = Tell you when online
prefs-people-quiet = Quiet in channels
prefs-people-hidden = Hidden
prefs-people-note = Note
prefs-muted-words = Muted words
prefs-muted-words-detail = Messages with these words or phrases fold to a line with Show, and don't notify. Your own messages always show.
prefs-muted-words-placeholder = Add a word or phrase
prefs-muted-words-for = New words stay muted
prefs-muted-words-for-detail = A word muted for a while comes off the list by itself.
prefs-muted-words-for-good = For good
prefs-muted-words-for-day = For a day
prefs-muted-words-for-week = For a week
prefs-muted-words-until = { $word } until { $day }, { $time }
prefs-muted-words-full = That's too many muted words to keep. Remove some first.
prefs-hidden-people = Hidden people
prefs-hidden-people-detail = Their messages fold to a line with Show, and don't notify. Remove someone to see their messages again.
prefs-hidden-people-none = No one is hidden. Hide someone from their profile card.
prefs-hidden-someone = Someone not loaded yet
prefs-hidden-messages = Hidden messages
prefs-hidden-messages-detail = { $count ->
    [one] 1 message you hid from its menu.
   *[other] { $count } messages you hid from their menus.
}
prefs-hidden-messages-show = Show all
prefs-link-rules = Issue links
prefs-copied-links = Copy links as
prefs-copied-links-web = Web link
prefs-copied-links-app = App link
prefs-copied-links-web-hint = Links you copy to messages and channels start with https:// and open in the browser.
prefs-copied-links-app-hint = Links you copy to messages and channels start with mattermost:// and open in Matty or the Mattermost desktop app. They do nothing for someone who has neither.
prefs-meeting-link = My meeting link
prefs-meeting-link-detail = Your own Zoom, Meet or Teams room. "Insert my meeting link" in the saved replies menu puts it in a message.
prefs-meeting-link-invalid = Not saved: type a link that starts with https://.
prefs-link-rules-detail = Turn issue keys such as PROJ-123 in messages into links. Type the key's start and the address with {"{"}id{"}"} for its number, then press Enter.
prefs-link-rules-placeholder = PROJ- https://tracker.example.com/browse/PROJ-{"{"}id{"}"}
prefs-link-rules-invalid = Type the key's start (such as PROJ-), a space, and a web address with {"{"}id{"}"} in it.
prefs-link-rules-full = That's too many issue links to keep. Remove some first.
prefs-link-rules-copy = Copy rules
prefs-link-rules-share = Share rules
prefs-link-rules-share-detail = Copy your rules as text to post for others, or paste rules someone shared to add them all.
prefs-link-rules-paste = Paste rules
prefs-link-rules-pasted = Issue links added.
prefs-link-rules-copied = Copied. Anyone can add them with Paste rules under Issue links.
prefs-quiet-hours = Quiet hours
prefs-quiet-hours-label = Pause notifications on a schedule
prefs-quiet-hours-detail = Notifications wait as they do with Do not disturb. People you let through still notify.
prefs-quiet-hours-now = Notifications are paused now. People you let through still notify.
prefs-quiet-hours-span = Pause from
prefs-quiet-hours-from = Pause from
prefs-quiet-hours-to = to
prefs-quiet-hours-until = Pause until
prefs-quiet-hours-days-off = Days off
prefs-quiet-hours-days-off-detail = The days you pick stay quiet from start to end, weekends or any other.
prefs-day-short-monday = Mon
prefs-day-short-tuesday = Tue
prefs-day-short-wednesday = Wed
prefs-day-short-thursday = Thu
prefs-day-short-friday = Fri
prefs-day-short-saturday = Sat
prefs-day-short-sunday = Sun
prefs-quiet-hours-show-dnd = Show Do not disturb
prefs-quiet-hours-show-dnd-detail = Others see Do not disturb while quiet hours hold; your status goes back when they end
prefs-notification-privacy = Privacy
prefs-notification-text = Show message text
prefs-notification-text-detail = Off, a notification says only who wrote and where, for when you share your screen.
prefs-quiet-bots-group = Bots and integrations
prefs-quiet-bots = Bots notify only when they mention me
prefs-quiet-bots-detail = Messages from bots and webhooks notify only when they mention you by name or keyword, or come in a direct message. Their @channel and @here stay quiet.
prefs-send-typing = Show others when I'm typing
prefs-send-typing-detail = Off, no one sees "typing…" while you write. You still see when others type.
prefs-paused-summary = Sum up when notifications resume
prefs-paused-summary-detail = When Do not disturb or quiet hours end, one notification says what you missed that is still unread.
prefs-sharing-quiet = Hold notifications while screen sharing
prefs-sharing-hides-direct = Hide direct messages while screen sharing
prefs-sharing-hides-direct-detail = The sidebar leaves out direct and group messages, except the one open, until you stop.
prefs-sharing-quiet-detail = In screen sharing mode nothing pops up over your screen; one notification sums up what came in when you stop.
prefs-away-summary = Sum up when you're back
prefs-away-summary-detail = After half an hour or more away from the computer, one notification says what came in that is still unread.
prefs-attention = While Matty is in the background
prefs-attention-dock = Bounce the Dock icon
prefs-attention-dock-detail = With each notification, so you notice it from another app.
prefs-attention-taskbar = Flash the taskbar button
prefs-attention-taskbar-detail = With each notification, so you notice it from another app.
prefs-badge = App icon
# The tray icon's menu, as the desktop app's.
tray-open = Open Matty
tray-settings = Settings…
tray-quit = Quit Matty
tray-tooltip = Matty
tray-tooltip-unread = Matty: unread messages
tray-tooltip-mentions = { $count ->
    [one] Matty: 1 mention
   *[other] Matty: { $count } mentions
}
prefs-unread-badge = Show a dot for unread messages
prefs-unread-badge-dock = Show a dot on the Dock icon for unread messages
prefs-unread-badge-detail = Off, the icon only shows how many times you were mentioned.
prefs-badge-muted-wide = Count @channel, @all and @here in muted channels
prefs-badge-muted-wide-detail = Mentions of you by name count even in muted channels; these only when this is on.
# The tray icon's tooltip, under its title: what the mention count is made of.
badge-source-channel-team = { $count ->
    [one] 1 mention in { $channel } ({ $team })
   *[other] { $count } mentions in { $channel } ({ $team })
}
badge-source-channel = { $count ->
    [one] 1 mention in { $channel }
   *[other] { $count } mentions in { $channel }
}
badge-source-threads = { $count ->
    [one] 1 mention in threads
   *[other] { $count } mentions in threads
}
badge-source-place = { $count ->
    [one] { $place }: 1 mention
   *[other] { $place }: { $count } mentions
}
badge-source-more = and { $count } more
prefs-sound = Sound
prefs-sound-detail = Play a sound with each notification.
prefs-sound-usual = Usual sound
prefs-sounds-by-sender = Sounds by sender
prefs-direct-sound = Sound for direct messages
prefs-direct-sound-detail = Tell a direct message apart by ear. A channel's own sound still wins.
prefs-vip-sound = Sound for people you get every message from
prefs-vip-sound-detail = For the people whose profile says "Notify me about all their messages".
prefs-notification-sound = Notification sound
prefs-mattermost-sounds = Mattermost's own sounds
prefs-mattermost-sounds-detail = Bing and the others sound just as in the Mattermost apps, where your notifications can play them; elsewhere, or off, they play your computer's own sounds.
prefs-first-name = My first name
prefs-first-name-detail = Your first name counts as a mention.
prefs-first-name-named = My first name, “{ $name }”
prefs-push = Mobile push notifications
prefs-push-label = Notify my phone about
prefs-push-status = When to notify my phone
prefs-push-threads = Phone notifications for replies in threads I follow
prefs-email-threads = Emails for replies in threads I follow
prefs-push-status-detail = Phone notifications go out only while your status matches.
prefs-push-online = Always
prefs-push-away = When away or offline
prefs-push-offline = Only when offline
prefs-email = Email notifications
prefs-email-label = Email me
prefs-email-detail = About mentions and direct messages while you're away or offline.
prefs-email-interval = How often to email me
prefs-email-interval-detail = Mentions and direct messages you miss come together in one email.
prefs-email-immediately = Immediately
prefs-email-fifteen = Every 15 minutes
prefs-email-hourly = Once an hour
prefs-auto-reply = Automatic replies
prefs-auto-reply-label = Out of office reply
prefs-auto-reply-detail = Answers direct messages for you and sets your status to Out of office.
prefs-auto-reply-message = Reply message
prefs-auto-reply-default = Hello, I am out of office and unable to respond to messages.
prefs-channel-wide = Channel-wide mentions
prefs-channel-wide-detail = @channel, @all and @here
prefs-channel-wide-follow = Follow threads that mention the channel
prefs-channel-wide-follow-detail = A thread whose root or a reply says @channel, @all or @here shows in Threads. Older servers always follow them.
prefs-keywords = Keywords
prefs-keyword-placeholder = Add a keyword
prefs-keywords-detail = Words that count as mentioning you and notify. Press Enter to add; commas add several. @username always counts.
prefs-highlights = Highlights
prefs-highlight-keywords = Highlight keywords
prefs-highlight-keywords-detail = Words that highlight a message without notifying you.

## Advanced

prefs-updates = Updates
prefs-update-channel = Update channel
prefs-update-stable = Stable
prefs-update-beta = Beta
prefs-update-stable-hint = Releases only.
prefs-update-beta-hint = Betas and alphas too, before they're released.
prefs-check-updates = Check for updates
prefs-version = Matty { $version }
prefs-update-status-unsupported = This copy of Matty is updated by your package manager.
prefs-update-web = Matty on the web runs the latest release. Reload the page to pick up a new one.
prefs-update-status-not-checked = Matty checks for updates every few hours.
prefs-update-status-checking = Checking for updates…
prefs-update-status-up-to-date = { $minutes ->
        [0] Up to date. Checked just now.
        [one] Up to date. Checked a minute ago.
       *[other] Up to date. Checked { $minutes } minutes ago.
    }
prefs-update-status-failed = The last check didn't get through. Try again.
prefs-update-status-ready = Update ready: { $version }. Restart Matty to use it.
prefs-check-updates-button = Check now
prefs-update-status-manual = Matty checks only when you press Check now.
prefs-auto-updates = Check for updates automatically
prefs-auto-updates-detail = Every few hours, Matty looks for a new version and downloads it, then asks before restarting.
prefs-usage-count = Anonymous usage count
prefs-usage-count-detail = Once a day, Matty sends its version and platform so we know how many copies are in use. Nothing about you or your servers.
prefs-usage-count-env = Turned off on this computer by { $variable }.
prefs-usage-count-browser = Turned off by your browser's { $signal } setting.
prefs-usage-count-site = Turned off by whoever hosts this copy of Matty.
prefs-usage-what = What's sent
prefs-usage-what-detail = The exact request is on the privacy page.
prefs-usage-what-button = Open
prefs-usage-what-label = Open Matty's privacy page
prefs-logs = Logs
prefs-log-detail = Log detail
prefs-log-detail-hint = How much goes into the logs.
prefs-logs-detail = Attach them when you report a problem.
prefs-open-logs = Open folder
prefs-open-logs-label = Open logs folder
prefs-storage = Storage
prefs-cache-size = Cache size limit
prefs-cache-size-detail = Images, files and older messages go first, least used first.
prefs-cache-mb = { $size } MB
prefs-cache-gb = { $size } GB
prefs-clear-cache = Clear cached images and files
prefs-clear-cache-detail = Your messages stay; images download again as you scroll.
prefs-clear-cache-button = Clear…
prefs-clear-cache-confirm-title = Clear cached images and files?
prefs-clear-cache-confirm-detail = Matty downloads them again when you see them. Your messages and drafts stay.
prefs-clear-cache-confirm = Clear
# Moving this computer's settings to another one (#1587).
prefs-transfer = Move to another computer
prefs-transfer-row = Settings file
prefs-transfer-detail = Your preferences from every page here, without this computer's servers, windows or folders.
prefs-transfer-save = Save to file…
prefs-transfer-open = Open file…
prefs-transfer-done = Settings opened. Your servers, windows and folders stayed as they were.
prefs-transfer-not-settings = That file isn't a Matty settings file.
# Messages waiting for a reply (#1594).
prefs-reminders = Waiting for a reply
prefs-reminders-default = Remind me with W
prefs-reminders-default-detail = When the W key on your own message reminds you if no one replies
prefs-remind-questions = Questions remind me
prefs-remind-questions-detail = A message you send that ends in a question mark gets a reply reminder, at the time Remind me with W uses
prefs-mention-reminder = Unanswered mentions
prefs-mention-reminder-detail = One more notification for channel mentions you haven't marked handled or replied to in their thread
prefs-direct-reminder = Remind me of direct messages too
prefs-direct-reminder-detail = The same reminder for direct and group messages you haven't answered: writing back there, from any device, counts
prefs-mention-reminder-off = Don't remind me
prefs-mention-reminder-after = { $hours ->
    [one] After 1 hour
   *[other] After { $hours } hours
}
prefs-reminders-where = { $channel } · { $when }
prefs-reminders-overdue = Due now
prefs-reminders-when = { $when }
prefs-reminders-awaited = { $line } · waiting on { $people }
prefs-reminders-no-text = A message with only files
prefs-reminders-cancel = Stop waiting
prefs-reminders-open = Open
prefs-reminders-open-label = Open: { $excerpt }
prefs-reminders-cancel-label = Stop waiting: { $excerpt }
# Names the user gave sidebar rows for themselves (#1593).
prefs-aliases = Names you gave
prefs-aliases-none = Right-click a channel or conversation in the sidebar and choose Rename for me… to give it a name only you see.
prefs-aliases-detail = Only you see these names, in the sidebar and the quick switcher. Remove one to see the real name again.
prefs-aliases-tag = { $alias } ({ $name })
prefs-aliases-gone = { $alias } (a channel you're no longer in)
prefs-color-tags = Color tags
prefs-color-tags-none = Right-click a channel or conversation in the sidebar and choose Color tag to give it a colored dot.
prefs-color-tags-detail = Tags follow your account to every computer. Type a color's name in the quick switcher to find its rows.
prefs-color-tags-tag = { $name } ({ $color })
prefs-color-tags-gone = A channel you're no longer in ({ $color })
prefs-reset = Reset
prefs-reset-appearance = Reset appearance to defaults
prefs-reset-appearance-detail = The theme, fonts and text size. Your saved themes stay.
prefs-reset-appearance-done = Appearance reset to defaults
prefs-reset-button = Reset
prefs-reset-all = Reset all local settings
prefs-reset-all-detail = Everything on this computer except your servers, saved themes and window places. Drafts, reminders and lists you made stay too.
prefs-reset-all-button = Reset…
prefs-reset-all-confirm-title = Reset all local settings?
prefs-reset-all-confirm-detail = Settings kept by your Mattermost account stay as they are.
prefs-reset-all-confirm = Reset

## Keyboard

prefs-keys-navigation = Navigation
prefs-keys-go-to = Go to
prefs-go-to-keys = Go places with G
prefs-go-to-keys-detail = Press G, then T for Threads, D for Drafts, M for mentions, S for saved messages or U for unreads. In a text field, G is just a letter.
prefs-keys-messages = Messages
prefs-keys-selected = With a message selected
prefs-keys-teams = Teams and servers
prefs-keys-window = Window
prefs-keys-teams-by-number = Team 1 to 9

## Servers

prefs-servers = Saved servers
prefs-server-detail = { $host } · Signed in as @{ $username }
prefs-server-detail-paused = { $detail } · Notifications paused
prefs-server-pause-morning = Pause notifications until tomorrow
prefs-server-pause = Pause notifications
prefs-server-resume = Resume notifications
prefs-server-switch = Switch to
prefs-add-server = Add server…
prefs-server-options = { $server } options
prefs-server-move-up = Move up
prefs-server-move-down = Move down
prefs-server-rename = Rename…
prefs-server-style = Theme on this server
prefs-server-style-same = Same as everywhere
prefs-style-server-own = This server shows in { $name }, chosen in Servers
prefs-server-rename-title = Rename { $server }
prefs-server-rename-detail = The name Matty shows for this server on this computer. Leave it empty to use the server's own name.
prefs-server-rename-label = Server name
prefs-server-rename-confirm = Rename
prefs-server-secret = Authentication secret…
prefs-server-secret-title = Authentication secret for { $server }
prefs-server-secret-detail = Some servers need this before you can connect. Your server's administrator gives it out. Leave it empty if yours doesn't need one.
prefs-server-secret-save = Save
prefs-server-sign-out = Sign out…
prefs-server-remove = Remove…
prefs-remove-title = Remove { $server }?
prefs-remove-detail = This signs you out of the server and removes Matty's copy of its messages, files and drafts from this computer.
prefs-remove = Remove
prefs-sign-out-title = Sign out of { $server }?
prefs-sign-out-detail = This removes Matty's copy of your messages, files and drafts from this computer. You'll sign in again next time.
prefs-sign-out = Sign out
prefs-teams = Teams on { $server }
prefs-team-current = Current team
prefs-team-switch = Switch to
prefs-join-team = Join another team…

## Fonts (#706)
prefs-font-interface = Interface and messages
prefs-font-code = Code
prefs-font-default = { $family } (default)
prefs-font-missing = “{ $family }” isn’t on this computer, so Matty uses IBM Plex instead.
prefs-font-add = Add font file…
prefs-font-add-choose = Add font
prefs-font-add-hint = A .ttf or .otf file. Matty keeps a copy and loads it every time it starts.
prefs-font-add-not-a-font = That file isn’t a font Matty can read. Choose a .ttf or .otf file.
prefs-font-add-failed = Matty couldn’t add that font. Try again, or choose another file.
prefs-reactions = Reactions
prefs-reactions-label = Notify me when someone reacts to my messages
prefs-reactions-detail = Not in muted channels, during Do not disturb or quiet hours, or while the message is in view.
prefs-show-positions = Show job titles
prefs-show-positions-detail = Each person's position from their profile, beside their name in a channel.
prefs-tint-own = Tint my messages
prefs-tint-own-detail = Your own messages get a faint background, so your side of a conversation stands out.
prefs-category-rules = File channels by name
prefs-category-rules-detail = New channels whose name starts with the words you type go to your category of that name. Type the start, a space and the category, then press Enter.
prefs-category-rules-placeholder = proj- Projects
prefs-category-rules-invalid = Type the start of the channel names, a space, and the name of one of your categories.
prefs-category-rules-full = That's too many rules to keep. Remove some first.
prefs-relative-times = Recent times as minutes ago
prefs-relative-times-detail = A message from the last hour shows "now" or "12 min" instead of its clock time. Point at it for the full date and time.
prefs-mention-lists = Mention lists
prefs-mention-lists-detail = Your own lists of people. Typing @ and the list's name offers it, and choosing it writes each person's @username. Type a name, then the usernames, then press Enter.
prefs-mention-lists-placeholder = oncall @ada @ken.thompson
prefs-mention-lists-invalid = Type a name for the list, then the usernames of the people in it.
prefs-mention-lists-full = That's too many lists to keep. Remove some first.
prefs-mention-lists-share = Share lists
prefs-mention-lists-share-detail = Copy your lists as text to post for others, or paste lists someone shared to add them all.
prefs-mention-lists-copy = Copy lists
prefs-mention-lists-paste = Paste lists
prefs-mention-lists-copied = Copied. Anyone can add them with Paste lists under Mention lists.
prefs-mention-lists-pasted = { $count ->
    [0] You already have every list that was shared.
    [one] Added 1 mention list.
   *[other] Added { $count } mention lists.
}
prefs-image-sites = Always load pictures from
prefs-image-sites-detail = Pictures from these sites load without a click. Right-click a link to add its site.
# Where "Open an issue" on a message goes (#1876).
prefs-issue-link = New issue link
prefs-issue-link-detail = Your tracker's new-issue address. {"{"}title{"}"}, {"{"}text{"}"} and {"{"}link{"}"} are filled in with the message's first line, its text and its link. With it set, a message's menu has "Open an issue".
prefs-issue-link-invalid = Not saved: type a link that starts with https:// and has {"{"}title{"}"}, {"{"}text{"}"} or {"{"}link{"}"}.
# Links (#2458): links from other apps, and where other links go.
prefs-links-outside = Links from other apps
prefs-links-default-row = Default web browser
prefs-links-outside-default = Matty is the default browser. A link to this server, clicked in Mail or any other app, opens here.
prefs-links-outside-other = { $browser } is the default browser. To make Matty the default, choose Matty in System Settings, under Desktop & Dock, at Default web browser.
prefs-links-outside-nodefault = No app is set as the default browser. Choose Matty in System Settings, under Desktop & Dock, at Default web browser.
prefs-links-outside-cannot = This build does not take links from other apps. Links to this server in messages and notifications still open in Matty.
prefs-other-links = Other links
prefs-other-links-row = Browser for other links
prefs-other-links-detail = While Matty is the default browser, other sites open in the browser chosen here.
prefs-other-links-none = This computer has no other browser, so other links cannot open.
prefs-make-default = Open Default web browser settings…
