## The channel view (channel.rs): header, transcript, message menus,
## composer and dialogs.

## Reactions

chan-reaction-you = You
chan-reaction-others = { $count ->
        [one] { $count } other
       *[other] { $count } others
    }
chan-reaction-nobody = Nobody
chan-list-and = { $rest } and { $last }
chan-list-separator = {", "}
chan-reacted-with = { $who } reacted with { $emoji }
chan-react-with = React with { $emoji }
chan-reaction-click-add = (click to add)
chan-reaction-click-remove = (click to remove)

## A post's header

chan-only-you = Only visible to you
chan-pinned = Pinned
chan-tick-tasks = Tick tasks…
chan-copy-unfinished = Copy unfinished items
chan-copy-unfinished-done = Unfinished items copied
chan-new-list-unfinished = Start a new list from unfinished
chan-tick-tasks-title = Tick tasks
chan-tick-tasks-description = Saving edits your message, so everyone sees the new ticks.
chan-tick-tasks-save = Save
chan-tick-tasks-add = Add a task
chan-tick-tasks-add-placeholder = Add a task at the end…
chan-tick-tasks-too-long = The message would be too long to save with that task.
chan-tasks-done = { $done } of { $total } done
chan-saved = Saved
chan-edited = Edited
chan-edited-since-read = Edited since you last read it
chan-pending-offline = Will send when back online
chan-sending = Sending…
chan-not-sent = Not sent
# On the message, with Retry and Delete after it and the reason below.
chan-not-sent-row = Not sent.
# In the list of unsent messages. $reason is a sentence, such as "This channel is archived."
chan-not-sent-why = Not sent. { $reason }
chan-sent-at = { $date } at { $time }
chan-move-mine = Move to another channel…
chan-moved-mine = Message moved
chan-move-into-thread = Move into { $name }’s thread above
chan-moved-into-thread = Message moved into the thread
chan-sent-at-theirs = { $date } at { $time } ({ $theirs } for { $name })
chan-unsupported = This message type isn't supported yet.
chan-open-in-browser = Open in browser

## Editing and deleting

chan-edit = Edit
chan-discard-menu = Discard…
chan-edit-hint = Enter to save · Escape to cancel
chan-edit-mention-note = Edits don't send notifications, so an @mention here won't notify anyone.
chan-cancel = Cancel
chan-save-edit = Save
chan-delete-description = { $replies ->
        [0] It is removed for everyone in { $place }. This cannot be undone.
        [one] It is removed for everyone in { $place }, along with its reply. This cannot be undone.
       *[other] It is removed for everyone in { $place }, along with its { $replies } replies. This cannot be undone.
    }
chan-delete-description-undo = { $replies ->
        [0] It is removed for everyone in { $place } after { $seconds } seconds, unless you undo it.
        [one] It is removed for everyone in { $place }, along with its reply, after { $seconds } seconds, unless you undo it.
       *[other] It is removed for everyone in { $place }, along with its { $replies } replies, after { $seconds } seconds, unless you undo it.
    }
chan-discard-label = Discard message
chan-discard-title = Discard this message?
chan-discard-description = It has not been sent, so nobody else has seen it. This cannot be undone.
chan-discard = Discard
chan-delete-label = Delete message
chan-delete-title = Delete this message?
chan-delete = Delete
# Deleting messages picked together (#1889).
chan-delete-many-label = Delete messages
chan-delete-many-title = Delete { $count } messages?
chan-delete-many = Delete { $count }
chan-delete-many-description = They are removed for everyone in { $place }. This cannot be undone.
chan-delete-many-description-undo = They are removed for everyone in { $place } after { $seconds } seconds, unless you undo each.
chan-delete-shared-title = Shared channel
chan-delete-shared-message = This message came from a shared channel in another workspace. Deleting it here won't remove it from the channel in the other workspace.
chan-delete-shared-reply = This reply came from a shared channel in another workspace. Deleting it here won't remove it from the channel in the other workspace.
chan-this-conversation = this conversation
chan-the-channel = the channel
chan-this-channel = this channel

## Reminders

chan-remind-30-minutes = In 30 minutes
chan-remind-1-hour = In 1 hour
chan-remind-2-hours = In 2 hours
chan-remind-tomorrow = Tomorrow at 9:00
chan-remind-custom = Custom…

## A message's menus and hover toolbar

chan-more-menu = More
# A submenu: each choice says what the message is copied as.
chan-copy-as = Copy as
chan-copy-as-plain = Plain text
chan-copy-as-quote = Quote
chan-copy-as-link = Link with text
chan-copy-as-code = { $count ->
    [one] Code
   *[other] Code ({ $count } blocks)
}
chan-copy-as-table = Table
chan-copy-as-unfinished = Unfinished items
chan-copy-as-id = Message ID
chan-copy-text = Copy text
chan-copy-links = Copy links
chan-forward-picked = Forward
chan-copy-markdown = Copy as Markdown
chan-copy-plain = Copy as plain text
chan-copy-table = Copy table
chan-save-table = Save table as a file…
chan-save-table-first = Saved the first table as { $file }.
chan-save-table-failed = Could not save the table. Try another folder.
chan-save-code = Save code as a file…
chan-next-unread = Next unread: { $channel }
chan-next-unread-tip = Go to the next unread
chan-next-unread-mentions = Next unread: { $channel } · { $count ->
    [one] 1 mention
   *[other] { $count } mentions
}
chan-next-unread-elsewhere = Next unread in { $place }
chan-next-unread-elsewhere-mentions = Next unread in { $place } · { $count ->
    [one] 1 mention
   *[other] { $count } mentions
}
chan-copy-code = { $count ->
    [one] Copy code
   *[other] Copy code ({ $count } blocks)
}
chan-save-code-done = Saved { $file }.
chan-save-code-first = Saved the first code block as { $file }.
chan-save-code-failed = Could not save the code. Try another folder.
chan-save-picked-file = Save as a file…
chan-save-picked-done = Saved { $count ->
    [one] one message
   *[other] { $count } messages
} as { $file }.
chan-save-picked-failed = Could not save the messages. Try another folder.
chan-copy-quote = Copy as quote
chan-spotlight = Highlight { $name }’s messages
chan-spotlight-on = Highlighting { $name }’s messages in this channel
chan-spotlight-stop-short = Stop
chan-reach = Notifies { $names }
chan-reach-more = Notifies { $names } and { $count } more
chan-reach-everyone = Notifies everyone in the channel ({ $count })
chan-reach-online = Notifies everyone online in the channel
chan-reach-online-and = Notifies everyone online in the channel, and { $names }
chan-reach-online-and-more = Notifies everyone online in the channel, { $names } and { $count } more
# Between the names in a chan-reach list.
chan-reach-separator = {", "}
chan-reach-group = @{ $name } ({ $count })
chan-dismiss = Dismiss message
chan-forward = Forward…
chan-quote = Quote
chan-mention-reactors = Mention who reacted
chan-mention-reactors-partial = Some people who reacted are left out: bots, or names still loading.
chan-move-thread = Move thread…
chan-flag = Quarantine for Review
chan-follow-thread = Follow thread
chan-unfollow-thread = Unfollow thread
# On an unanswered message, as the webapp names it.
chan-follow-message = Follow message
chan-unfollow-message = Unfollow message
chan-mark-unread = Mark as unread
chan-search-selection = Search for “{ $text }”
chan-mark-read-to-here = Mark as read up to here
chan-remind = Remind me
# Remind me if nobody replies (#1525).
nudge-menu = Remind me if no reply
nudge-1-hour = In 1 hour
nudge-3-hours = In 3 hours
nudge-tomorrow = Tomorrow at 9:00
nudge-monday = Monday at 9:00
nudge-again = Remind me tomorrow
nudge-send-and-remind = Send, remind me if no reply
chan-also-send = Send here and to…
chan-also-send-no-files = The copy went without its files: they stay in this channel.
nudge-next-monday = Next Monday at 9:00
nudge-marker = Waiting for a reply
nudge-marker-tip = Reminds you if no one replies · { $when }
nudge-marker-due = Reminds you now if no one has replied
nudge-cancel = Cancel reply reminder
nudge-cancelled = Reply reminder cancelled
nudge-failed = Couldn't set a reply reminder here. Try from the channel.
nudge-set = Reply reminder set for { $when }.
nudge-title = No reply yet in { $channel }
nudge-title-unsure = Your message in { $channel } may still need a reply
mention-reminder-title = { $count ->
    [one] A mention is still waiting for your answer
   *[other] { $count } mentions are still waiting for your answer
}
reply-reminder-title = { $count ->
    [one] A message is still waiting for your answer
   *[other] { $count } messages are still waiting for your answer
}
chan-save = Save
chan-unsave = Unsave
chan-pin = Pin to channel
chan-unpin = Unpin from channel
chan-copy-link = Copy link
chan-copy-titled-link = Copy link with text
chan-view-source = View source
chan-view-wide = Open tables and code wide
chan-old-draft = Draft from { $ago }
chan-old-draft-discard = Discard
chan-search-day = Search messages from this day
chan-copy-id = Copy message ID
chan-copy-image = Copy image
# When the full-size image to copy couldn't be fetched.
chan-copy-image-failed = Couldn't copy the image
# A linked image's right-click menu in the image viewer.
chan-copy-image-address = Copy image address
chan-copy-public-link = Copy public link
chan-public-link-failed = Couldn't get a public link: { $error }
chan-open-link = Open link
chan-copy-link-address = Copy link address
chan-open-all-links = Open all { $count } links
chan-mute-previews = Don't preview links from { $host }
chan-trust-images = Always load pictures from { $host }
chan-delete-menu = Delete…
chan-reply-in-thread = Reply in thread
chan-thread-window = Open thread in new window
chan-add-reaction-menu = Add reaction…
chan-add-reaction = Add reaction
chan-more-actions = More actions
chan-actions = Channel actions
chan-message-actions = Message actions

## Threads under a post

chan-replies = { $count ->
        [one] { $count } reply
       *[other] { $count } replies
    }
chan-last-reply = Last reply { $when }
chan-open-thread = Open thread, { $replies }, { $last }
# After the reply count under a followed thread's root: replies not read yet.
chan-new-replies = { $count ->
        [one] { $count } new
       *[other] { $count } new
    }
# $new is chan-new-replies.
chan-open-thread-new = { $mentions ->
        [0] Open thread, { $replies }, { $new }, { $last }
        [one] Open thread, { $replies }, { $new }, { $mentions } mention, { $last }
       *[other] Open thread, { $replies }, { $new }, { $mentions } mentions, { $last }
    }
chan-following = Following
chan-follow = Follow
chan-replying-label = Open thread: commented on { $name }'s message: { $excerpt }
chan-replying-before = Commented on
chan-replying-whose = { $name }'s
chan-replying-after = message:

## The transcript

chan-loading-newer = Loading newer messages
chan-loading-newer-text = Loading newer messages…
chan-newer-failed = Couldn't load newer messages.
chan-loading-older = Loading older messages
chan-loading-older-text = Loading older messages…
chan-older-failed = Couldn't load older messages.
chan-retry = Retry
# Above the message box when several messages didn't send (#1882).
chan-not-sent-count = { $count } messages not sent
chan-retry-all = Retry all
chan-start-of = This is the start of { $name }.
chan-start-of-public = This is the start of { $name }. Any team member can join and read this channel.
chan-start-of-private = This is the start of { $name }. Only invited members can see this private channel.
chan-start-of-off-topic = This is the start of { $name }, a channel for non-work-related conversations.
chan-start-of-default = Welcome to { $name }. Post messages here that you want everyone to see. Everyone becomes a member of this channel when they join the team.
author-tag-bot = BOT
author-tag-guest = GUEST
author-tag-auto-reply = AUTOMATIC REPLY
# Beside a person from another server (Shared Channels), in its tooltip.
author-tag-remote = From trusted organizations
# The sparkle after the name on a post an AI agent wrote.
post-ai-generated = AI-generated
post-ai-generated-by = Message posted by @{ $username }
chan-intro-set-header = Set a header
chan-created-public-by = Public channel created by { $name } on { $date }.
chan-created-private-by = Private channel created by { $name } on { $date }.
chan-created-public = Public channel created on { $date }.
chan-created-private = Private channel created on { $date }.
chan-intro-notifications = Notifications
chan-new-messages = New messages
chan-new-messages-since = New messages · { $count } since { $time }
# With who wrote them, most recent first (#1881).
chan-new-messages-from-one = New messages · { $count } since { $time } from { $first }
chan-new-messages-from-two = New messages · { $count } since { $time } from { $first } and { $second }
chan-new-messages-from-more = New messages · { $count } since { $time } from { $first }, { $second } and { $others ->
    [one] 1 other
   *[other] { $others } others
}
chan-download = Download
# In a file's menu on a message with several files: downloads them all.
chan-download-all = Download all { $count } files

## The header

chan-menu = Channel menu
chan-menu-notifications = Notifications…
chan-menu-find = Find in here
chan-menu-view = View and alerts
chan-menu-mute-channel = Mute channel
chan-menu-unmute-channel = Unmute channel
chan-menu-mute-conversation = Mute conversation
chan-menu-unmute-conversation = Unmute conversation
chan-menu-header = Edit header…
chan-menu-purpose = Edit purpose…
chan-menu-rename = Rename channel…
chan-menu-banner = Channel banner…
chan-menu-add-members = Add members…
chan-menu-manage-members = Manage members
chan-menu-create-like = New channel like this…
chan-threads-here = Threads here
chan-saved-here = Saved here
chan-menu-leave = Leave channel…
chan-menu-convert = Convert to private channel…
chan-menu-archive = Archive channel…
chan-menu-convert-group = Convert to private channel…
chan-menu-convert-public = Convert to public channel…
chan-menu-close-direct = Close direct message
chan-menu-close-group = Close group message
chan-add-members = Add members
chan-notifications = Notifications
chan-add-favorite = Add to favorites
chan-remove-favorite = Remove from favorites
chan-apps = Apps
chan-members-count =
    { $count ->
        [one] 1 member
       *[other] { $count } members
    }
chan-pinned-tip = Pinned messages
chan-files-tip = Channel files
chan-pinned-count =
    { $count ->
        [one] 1 pinned message
       *[other] { $count } pinned messages
    }
chan-info = Channel info
chan-header = Channel header
chan-guest-count =
    { $count ->
        [one] 1 guest
       *[other] { $count } guests
    }
chan-swap-panes = Swap panes
chan-close-pane = Close pane
chan-local-time = { $time } local time

## Archive, convert and leave

chan-archive-title = Archive { $name }?
chan-archive-description = Nobody can post in it any more and it leaves everyone's sidebar. Its messages and files stay on the server.
chan-archive = Archive
chan-archived-note = You are viewing an archived channel. New messages can't be posted.
listed-direct-with = Direct Message (with { $name })
listed-thread-in = Thread in { $name }
listed-archived = { $name } (Archived)
listed-another-channel = Another channel
chan-deactivated-note = This person's account is deactivated. New messages can't be sent.
chan-read-only-note = This channel is read-only. Only members with permission can post here.
chan-remote-conversation-note = Your server doesn't allow direct or group messages with people from other servers.
chan-no-shared-team-note = You no longer have any teams in common with this person. New messages can't be posted.
# A shared channel's mark in its header (Shared Channels).
chan-shared = Shared with trusted organizations
chan-unarchive = Unarchive
chan-unarchive-failed = Couldn't unarchive the channel: { $error }
chan-change-failed = Couldn't change the channel: { $error }
chan-privacy-failed = Couldn't change who can see the channel: { $error }
chan-convert-group-failed = Couldn't convert the group message: { $error }
chan-convert-title = Make { $name } private?
chan-convert-description = Only its members will see it, and people join by invitation. Its history and members stay.
chan-convert-public-title = Make { $name } public?
chan-convert-public-description = Anyone on the team can find it in Browse channels and join without an invitation. Its history and members stay.
chan-convert-public = Make public
chan-convert = Make private
chan-leave-label = Leave channel
chan-leave-title = Leave { $name }?
chan-leave-description = You stop receiving its messages and it leaves your sidebar. You can join again later.
chan-leave-description-private = You stop receiving its messages and it leaves your sidebar. This channel is private: to come back, someone in it has to add you again.
chan-leave-mute-instead = Mute instead
chan-leave = Leave

## The composer

# The composer's placeholder: the channel's name, or the person's in a
# direct message, as Mattermost's "Write to Town Square".
chan-placeholder = Write to { $name }
chan-placeholder-none = Write a message…
chan-emoji = Emoji
chan-attach = Attach files
chan-bold = Bold
chan-italic = Italic
chan-code = Code
chan-show-formatting = Show formatting
chan-hide-formatting = Hide formatting
chan-preview = Preview
chan-send = Send
# Under the composer, at its right end: opens the messaging help.
chan-drop = Files go into the message you are writing.
chan-typing-one = { $name } is typing…
chan-typing-two = { $first } and { $second } are typing…
chan-typing-many = Several people are typing…
# Above a direct message's composer (#1286).
chan-dm-dnd = { $name } is set to Do Not Disturb
# The person has an automatic out of office reply on.
chan-dm-ooo = { $name } is out of office
chan-dm-late = The time for { $name } is { $time }
chan-dm-late-schedule = Schedule for { $time } { $user }’s time
chan-time-hint = { $mine } your time is { $theirs } for { $name }
chan-zoned-time = { $written } is { $mine } your time
chan-time-add = Add
chan-time-added = { $time } for { $name }
chan-time-next-day = { $time } the next day
chan-time-day-before = { $time } the day before
chan-mention-here = Everyone online here
chan-mention-channel = Everyone in the channel
# Headings in the @ suggestions, as Mattermost groups them.
chan-suggest-members = Channel members
chan-suggest-thread = In this thread
chan-suggest-others = Other members
chan-suggest-groups = Group mentions
chan-suggest-special = Special mentions
chan-suggest-lists = Your lists
chan-suggest-list-people = { $count ->
    [one] 1 person
   *[other] { $count } people
}
chan-suggest-my-channels = My channels
chan-suggest-other-channels = Other channels

## Empty and offline channels

chan-offline-title = You're offline
chan-offline-place-direct = your conversation with { $name }
chan-offline-description = Matty hasn't saved { $place } on this computer yet. Its messages load when you're back online.
chan-load-failed-title = Couldn't load the messages
chan-load-failed-description = The server didn't answer as expected. Your messages are safe there.
chan-load-again = Try again
chan-start-direct = This is the start of your conversation with { $name }
chan-intro-direct = This is the start of your direct message history with { $name }. Messages and files shared here are not shown to anyone else.
chan-intro-group = This is the start of your group message history with { $name }. Messages and files shared here are not shown to anyone else.
chan-intro-group-all = You're notified of everything in this group message.
chan-intro-group-mentions = You chose to be notified here only when mentioned.
chan-intro-group-none = You chose never to be notified in this group message.
chan-intro-group-muted = This group message is muted, so you aren't notified.
chan-welcome = Welcome to #{ $name }
chan-empty-direct = Messages here stay between the two of you.
chan-empty-group = Messages here stay within this group.
chan-empty-channel = Nothing has been posted yet. Say hello, or set a purpose so people know what belongs here.
chan-no-channel = No channel open
chan-no-channel-detail = Pick a channel in the sidebar, or press { $keys } to jump to any channel or person.
chan-not-connected = Not connected yet
chan-not-connected-detail = Your channels appear here once Matty is connected to a Mattermost server.

## Asking before a channel-wide mention (#960)

chan-wide-label = Notify everyone
chan-wide-title = Notify everyone in this channel?
chan-wide-description = { $count ->
        [one] @all, @channel and @here notify its { $count } member.
       *[other] @all, @channel and @here notify all { $count } members.
    }
chan-wide-description-zones = { $zones ->
        [one] @all, @channel and @here notify all { $count } members, in 1 time zone.
       *[other] @all, @channel and @here notify all { $count } members, in { $zones } time zones.
    }
chan-wide-send = Send
chan-wide-ooo = { $count ->
        [one] 1 of them is out of office.
       *[other] { $count } of them are out of office.
    }
chan-wide-ooo-at-least = { $count ->
        [one] At least 1 of them is out of office.
       *[other] At least { $count } of them are out of office.
    }
# Before a mention of user groups with more than five people between them.
chan-groups-title = { $count ->
        [one] Notify everyone in { $mention }?
       *[other] Notify everyone in these groups?
    }
chan-groups-description = { $count ->
        [one] { $count } person is in { $mentions }. They get a notification if they're in this channel.
       *[other] { $count } people are in { $mentions }. Each of them in this channel gets a notification.
    }
chan-edit-history = View edit history
# After the Edited marker of a message the user just edited, for a few
# seconds: puts the old text back.
chan-edit-undo = Undo
chan-edit-undo-label = Undo your edit
# Read out by screen readers when an edit is saved; { $keys } is the key,
# such as Ctrl+Z.
chan-edit-undo-status = Message edited. { $keys } in the empty message box undoes it.

## File preview (#1002)

# The image viewer's caption: where the image was shared.
lightbox-shared-in = Shared in #{ $channel }
file-preview-label = File preview
file-preview-detail = A preview of the downloaded file.
file-preview-cut = The first { $lines } lines. The downloaded file has the rest.
file-preview-reveal = Show in folder
file-preview-close = Close
file-preview-copy = Copy text
file-preview-copy-first = Copy the first { $lines } lines
file-preview-copied = Copied
# A Markdown file's preview switches between its text and how it looks.
file-preview-view = Markdown view
file-preview-code = Code
file-preview-rendered = Preview
file-preview-json-view = JSON view
file-preview-json-as-sent = As sent
file-preview-json-formatted = Formatted
chan-add-mentioned = Would you like to [add them to the channel]({ $link })? They will have access to all message history.

## Burn-on-read messages (burn.rs)
burn-concealed-title = Burn-on-read message
burn-concealed-subtitle = Message will be deleted { $time } after you view it
burn-concealed-aria = Burn-on-read message from { $author }. Click to reveal content.
burn-view-message = View message
burn-less-than-a-minute = less than 1 min
burn-minutes = { $count ->
    [one] { $count } min
   *[other] { $count } mins
}
burn-deletes-in = Deletes in { $time }
burn-delete-now-hint = Click here to delete immediately
burn-sender-delete = Click to delete message for everyone
burn-confirm-title = Delete Message Now?
burn-confirm-receiver = This message will be permanently deleted for you right away and can't be undone.
burn-confirm-sender = This message will be permanently deleted for all recipients right away. This action can't be undone. Are you sure you want to delete this message?
burn-confirm = Delete Now
burn-reveal-offline = Couldn't reveal the message. Try again once you're connected.
burn-button-title = Burn-on-read
burn-button-hint = { $minutes ->
        [one] Deleted { $minutes } minute after it is opened
       *[other] Deleted { $minutes } minutes after it is opened
    }
burn-label-minutes = BURN ON READ ({ $minutes }m)
burn-label-hours = BURN ON READ ({ $hours }h)
burn-label-hours-minutes = BURN ON READ ({ $hours }h { $minutes }m)

## Timed mute: the choices under Mute channel, and when one ends.
mute-for-hour = For 1 hour
mute-for-eight-hours = For 8 hours
mute-for-tomorrow = Until tomorrow
mute-for-ever = Until I unmute it
mute-until-today = until { $time }
mute-until-tomorrow = until tomorrow, { $time }

## Find in channel (Cmd/Ctrl+Alt+F)
chan-find-placeholder = Find in this channel
chan-find-label = Find in this channel
chan-find-none = No matches
chan-find-count = { $current } of { $count }
chan-find-older = Older match
chan-find-newer = Newer match
chan-find-close = Close find
chan-find-match-case = Match case
chan-find-whole-word = Match whole word
chan-find-regex = Use regular expression
chan-find-list = List all matches
chan-find-invalid = Not a valid pattern
chan-find-too-long = Pattern too large
chan-day-jump = { $day }: jump to a date
chan-jump-date = Jump to date…
chan-links-channel = Links in this channel
chan-links-conversation = Links in this conversation
chan-links-placeholder = Find a link in the loaded messages
chan-links-from = { $author } · { $when }
chan-links-jump = Jump
chan-links-copy-all = { $count ->
    [one] Copy this link
   *[other] Copy these { $count } links
}
chan-links-copied = { $count ->
    [one] Link copied
   *[other] { $count } links copied
}
chan-links-none = No links in the loaded messages
chan-copy-new = Copy new messages
chan-copy-new-none = No new messages to copy
chan-copied-new = { $count ->
    [one] Copied 1 new message
   *[other] Copied { $count } new messages
}
chan-copied-new-partial = { $count ->
    [one] Copied 1 new message. Newer ones aren't loaded yet.
   *[other] Copied { $count } new messages. Newer ones aren't loaded yet.
}
chan-search-here-channel = Search in this channel
chan-search-here-conversation = Search in this conversation
chan-search-mine-here = My messages here
chan-search-mentions-here = Mentions of me here
chan-jump-date-title = Jump to date
chan-jump-date-description = Pick a day to read the channel from its first message.
chan-jump-date-looking = Looking for messages…
chan-jump-date-none = No messages from { $from } to { $to }.
chan-jump-date-cancel = Cancel
chan-jump-date-first = Go to the first message
chan-jump-date-empty = This channel has no messages yet.

undo-send-sending = Sending…
undo-send-undo = Undo
undo-read-done = Marked { $name } as read
read-except-done = { $count ->
        [one] Marked 1 channel as read. Mentions and direct messages stay unread.
       *[other] Marked { $count } channels as read. Mentions and direct messages stay unread.
    }
palette-read-except = { $count ->
        [one] Mark read except mentions (1 channel)
       *[other] Mark read except mentions ({ $count } channels)
    }
undo-read-undo = Undo
undo-delete = Undo
my-links-removed = Removed “{ $name }” from your links
chan-deleting = Deleting…
chan-deleting-undo = Undo
chan-deleting-now = Delete now
chan-deleting-undo-label = Undo deleting “{ $text }”
chan-deleting-now-label = Delete “{ $text }” now
undo-send-copied = Message taken back and copied
undo-send-late = Too late, it was already sent
hidden-post = Message from someone you hid
hidden-post-show = Show
hidden-post-message = Message you hid
chan-hide-message = Hide message
chan-send-as-file = Send as a file
chan-draft-count = { $words ->
    [one] 1 word
   *[other] { $words } words
} · { $characters } characters
chan-no-file-title = Send without a file?
chan-no-file-description = Your message mentions an attachment, but nothing is attached.
chan-no-file-back = Go back
chan-no-file-send = Send anyway
chan-duplicate-title = Send this again?
chan-duplicate-description = You sent the same message here moments ago. Everyone it notifies would get it twice.
chan-duplicate-send = Send again
chan-mistyped-title = Did you mean @{ $name }?
chan-mistyped-description = Nobody in this channel is called @{ $typed }, so they wouldn't be notified.
chan-mistyped-as-written = Send as written
chan-mistyped-fix = Use @{ $name }
hidden-post-word = Message with a muted word
# A desktop notification for a reaction to the user's message (#1495).
reacted-title = { $name } reacted { $emoji }
reacted-title-in = { $name } reacted { $emoji } in { $channel }
reacted-someone = Someone
reacted-your-message = Your message
# Renaming a file in the composer before sending (#1497).
file-rename-title = Rename file
file-rename-description = The file uploads again under its new name.
file-rename-label = File name
file-rename-cancel = Cancel
file-rename-save = Rename
file-rename-place = File { $at } of { $count }
file-rename-earlier = Move earlier
file-rename-later = Move later
# "Select messages" (#1499): pick several messages to copy together.
chan-select-messages = Select messages
chan-select-to-newest = Select from here to newest
chan-picked = { $count ->
        [one] { $count } message selected
       *[other] { $count } messages selected
    }
# "Reply privately" (#1502): quote a channel message into a direct message with its author.
chan-reply-privately = Reply privately
chan-original-message = Original message
# Asked before a message that looks like it holds a key or token goes (#1504).
chan-secret-title = Send what looks like a secret?
chan-secret-description = Your message looks like it holds a private key or access token. Anyone in this conversation will be able to read it.
chan-guard-title = Send to { $channel }?
chan-guard-description = You asked to check each message before it goes to { $channel }.
chan-guard-send = Send
chan-guard-guests = { $count ->
        [one] { $channel } has a guest, who will read this too.
       *[other] { $channel } has { $count } guests, who will read this too.
    }
chan-guard-shared = { $channel } is shared with another organization, whose members will read this too.
chan-menu-guard-on = Ask before I send here
chan-menu-guard-off = Stop asking before I send here
chan-menu-keep-unread-on = Keep unread until I mark it read
chan-menu-keep-unread-off = Stop keeping it unread
chan-keep-unread-on = This channel stays unread when you open it. Mark it read to clear it.
chan-keep-unread-off = Opening this channel reads it again.
chan-menu-integrations-hide = Hide bot and integration posts
chan-menu-activity-hide = Hide join and leave messages
chan-menu-activity-show = Show join and leave messages
chan-menu-changes-hide = Hide header and purpose changes
chan-menu-changes-show = Show header and purpose changes
chan-menu-previews-collapse = Collapse link previews here
chan-menu-previews-expand = Expand link previews here
chan-menu-integrations-show = Show bot and integration posts ({ $count } hidden)
chan-guard-on = Matty will ask before each message here
chan-guard-off = Messages here go out without asking
# Over the list after following a link or quoted reply within the channel (#1506).
chan-jump-back = Back to where you were
# A CSV or TSV file previewed as a table (#1508).
file-preview-table-view = Table view
file-preview-table-cut = The first { $rows } rows and { $columns } columns. The downloaded file has the rest.
file-preview-rows-cut = The first { $rows } rows. The downloaded file has the rest.
file-preview-columns-cut = The first { $columns } columns. The downloaded file has the rest.
# The pill that steps through unread mentions (#1513).
chan-mentions-pill = { $count ->
    [one] 1 mention
   *[other] { $count } mentions
}
chan-mentions-pill-label = { $count ->
    [one] Go to the unread message that mentions you
   *[other] Go to the next of { $count } unread messages that mention you
}
chan-suggest-dnd = Do not disturb
chan-suggest-ooo = Out of office
chan-suggest-night = { $time } their time
focus-mode-on = Focus mode. { $keys } brings everything back.
focus-mode-on-plain = Focus mode. Press it again to bring everything back.
source-title = Message source
wide-title = Tables and code
chan-send-when-online = Send when { $name } is online
chan-set-draft-aside = Set draft aside
chan-draft-files-pending = Attachments aren’t ready. Open the draft to check the uploads.
chan-restore-aside-files = This channel has a draft with attachments. Send it or remove the files before opening the other draft.
chan-held-for-online = { $count ->
    [one] Your message will send when { $name } is online.
   *[other] { $count } messages will send when { $name } is online.
}
chan-held-send-now = Send now
# Others posted while the user was writing (#1894).
chan-written-meanwhile = { $count ->
    [one] 1 new message since you started writing.
   *[other] { $count } new messages since you started writing.
}
chan-written-meanwhile-show = Show
# Held on this computer until a time, where the server can't schedule (#1890).
chan-send-later-local = Waits on this computer and sends while Matty runs
chan-held-until = { $count ->
    [one] Your message waits on this computer to send: { $time }.
   *[other] { $count } messages wait on this computer to send, the first: { $time }.
}
chan-held-time-sent = { $count ->
    [one] Sent the message you set to go later
   *[other] Sent { $count } messages you set to go later
}
chan-held-cancel = Cancel
chan-held-sent = { $count ->
    [one] Sent your message to { $name }, who just came online
   *[other] Sent { $count } messages to { $name }, who just came online
}
chan-post-deleted = A message from { $name } was deleted.
chan-my-links = My links
chan-my-links-add = Add to my links for this channel
chan-my-links-remove = Remove a link
sharing-banner = Screen sharing mode: notification text, private notes and the names you gave are hidden.
sharing-banner-direct = Screen sharing mode: notification text, private notes, the names you gave and direct messages are hidden.
sharing-banner-held-direct = Screen sharing mode: notifications wait until you stop; private notes, the names you gave and direct messages are hidden.
sharing-banner-held = Screen sharing mode: notifications wait until you stop, and private notes and the names you gave are hidden.
sharing-stop = Stop
sharing-start-command = Start screen sharing mode
sharing-stop-command = Stop screen sharing mode
# A meeting link's button, and the palette command for the latest one.
meeting-join = Join { $provider } meeting
meeting-status-offer = Set your status to In a meeting for an hour?
meeting-status-set = Set status
meeting-status-never = Don't ask again
meeting-join-here = Join the { $provider } meeting posted here
chan-fold = { $others ->
    [0] { $count } bot posts from { $name }
    [one] { $count } bot posts from { $name } and 1 other
   *[other] { $count } bot posts from { $name } and { $others } others
}
chan-fold-show = Show
chan-fold-show-label = Show { $what }
chan-paste-list = Paste { $count } lines as a list
chan-menu-next-message = Tell me about the next message here
chan-menu-next-message-off = Stop waiting for the next message
chan-private-link-title = Share a link to a private message?
chan-private-link-description = It links to a message in { $place }, which isn't open to everyone here. People who can't see { $place } won't see the message, but they'll know it's there.
chan-private-link-send = Send anyway
chan-menu-join-watch = Tell me when someone joins
chan-menu-join-watch-off = Stop telling me when someone joins
chan-join-watch-on = Someone joining here will notify you, whatever this channel's settings.
chan-join-watch-off = People joining here no longer notify you.
chan-menu-header-watch = Tell me when the header changes
chan-menu-header-watch-off = Stop telling me when the header changes
chan-header-watch-on = A header change here will notify you, whatever this channel's settings.
chan-header-watch-off = Header changes here no longer notify you.
chan-menu-notify-only = Only notify me from here for an hour
chan-menu-notify-only-off = Notify me from everywhere again
chan-notify-only-on = Only { $channel } notifies you { $until }
chan-notify-only-stop = Stop
chan-notify-only-off = Notifications from everywhere are back
chan-menu-remind = Remind me about this channel…
chan-next-message-on = The next message here will notify you, whatever this channel's settings.
chan-next-message-off = No longer waiting for the next message here.
chan-time-now = now
chan-time-minutes = { $minutes } min
chan-menu-display = Messages here
chan-display-default = As in Settings
chan-display-standard = Standard
chan-display-compact = Compact
chan-menu-opens-at = Open this channel at
chan-opens-at-default = As in Settings
chan-opens-at-left-off = Where I left off
chan-opens-at-newest = The newest message

## Why a message notified or didn't (#1875)

why-notified = Why did this notify me?
why-not-notified = Why didn’t this notify me?
why-own = You wrote it, so it didn’t notify you.
why-system = System messages don’t notify.
why-silent = Its author sent it without a notification.
why-muted = The channel is muted.
why-dnd = Notifications were held: Do not disturb, Out of office, quiet hours or a paused server.
why-on-screen = You had this channel or thread open, so it didn’t notify.
why-quiet-bot = Bots and webhooks notify only when they name you, and this one didn’t.
why-level-none = Desktop notifications are off, for this channel or for you.
why-thread-quiet = Replies notify only when they mention you or are in a thread you follow with thread notifications on.
why-not-mentioned = Notifications here are for mentions only, and this didn’t mention you.
why-forced = Its author made it notify everyone, even through mute and Do not disturb.
why-direct = It was a direct message.
why-mentioned = It mentioned you, @channel or one of your keywords.
why-followed-thread = It was a reply in a thread you follow.
why-all-activity = This channel notifies for every message.
why-hidden = You hid its author, or it holds a word you muted.
why-vip = Its author is one of your VIPs, so every message from them notifies.
why-next-message = You asked to be told about the next message in this channel.
why-header-change = You asked to be told when this channel's header changes.
why-joined = You asked to be told when someone joins this channel.
why-muted-team = You muted this team for yourself; only mentions notify.
why-notify-only = For a while you asked to be notified only from another channel.
why-muted-thread = You muted this thread; only mentions notify.
why-quiet-person = You quieted this person in channels; only mentions from them notify.
why-spaced = This channel notified a moment before, and you spaced out its notifications.
why-sharing = You were sharing your screen, so nothing popped up.
chan-open-issue = Open an issue
