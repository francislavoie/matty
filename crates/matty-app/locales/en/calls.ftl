## Calls (calls.rs, main_window/calls.rs): the call bar, the header's button,
## a call's post, ringing and how a call ended

# The channel header's button.
calls-start = Start a call
calls-join = Join
calls-join-count = { $count ->
    [0] Join the call
    [one] Join the call, { $count } person in it
   *[other] Join the call, { $count } people in it
}

# The call bar. $name is a channel or person.
calls-bar = Call: { $name }
calls-show = Go to { $name }
calls-connecting = Connecting…
calls-reconnecting = Reconnecting…
calls-alone = Only you
# Who talks, before another name and a count: "Ana, Ben +2".
calls-talking-and-more = { $name },
calls-more = +{ $count }
calls-mute = Mute
# On the button while the microphone is off, for calls-unmute.
calls-muted = Muted
calls-unmute = Unmute
calls-leave = Leave
# Someone shows their screen, which only the web app can display. The first
# two are what a screen reader says; the bar has a name over a line of detail.
calls-sharing = { $name } is sharing their screen
calls-sharing-you = You're sharing your screen from another device
calls-sharing-detail = Sharing their screen
calls-sharing-own-name = You
calls-sharing-own-detail = Sharing your screen
# The button beside it, and what it does.
calls-view = View
calls-view-screen = View { $name }'s screen in your browser
calls-view-screen-someone = View the shared screen in your browser
calls-open-in-browser-to-share = Open in browser to share your screen
# The web app joined, so Matty left.
calls-continued = Continued in your browser
calls-leave-command = Leave the call
calls-people = { $count ->
    [one] { $count } person in the call
   *[other] { $count } people in the call
}

# A screen reader's name for the faces of those in a call: $people is
# calls-people and $names a list, which may end in calls-more-people.
calls-people-named = { $people }: { $names }
calls-more-people = { $count } more

# The people in the call, after a name.
calls-you = you
calls-host = host
calls-you-host = you, host
calls-someone = Someone
# What a screen reader says of each.
calls-state-talking = talking
calls-state-muted = muted
calls-state-unmuted = not muted
calls-state-hand = hand raised

# A call's post.
calls-post-going-on = Call in progress
calls-post-ended = Call ended
# $length is like 4:07 or 1:04:07.
calls-post-lasted = Lasted { $length }
calls-call = Call

# Ringing.
calls-ringing = { $name } is calling
calls-ringing-hidden = Incoming call
calls-ignore = Ignore

# The microphone.
calls-talking-muted = You're muted
calls-talking-muted-detail = Nobody in the call can hear you.
calls-no-microphone = No microphone
calls-no-microphone-detail = You can listen, but nobody can hear you. Connect a microphone, or pick one in Settings under Calls.
calls-no-sound = No sound from your microphone
calls-no-sound-detail = Nobody can hear you. Check that the system lets Matty use the microphone and that it isn't turned off.

# How a call ended.
calls-end-over = Call ended: { $name }
calls-end-removed = The host removed you from the call: { $name }
calls-end-refused = Couldn't join the call: { $reason }
calls-end-unreachable = Couldn't connect to the call
calls-end-lost = Lost the connection to the call: { $name }
calls-end-unsupported = This server's calls need a newer Matty
calls-end-audio = Couldn't use this computer's sound for the call
calls-try-again = Try again
calls-dismiss = Dismiss

# Settings, Calls.
prefs-section-calls = Calls
prefs-summary-calls = Your microphone and speakers, and how calls start.
prefs-calls-devices = Devices
prefs-calls-microphone = Microphone
prefs-calls-speaker = Speakers
prefs-calls-system = System default
prefs-calls-missing = { $name } (not connected)
prefs-calls-unavailable = This computer's sound devices could not be read.
prefs-calls-joining = Joining and ringing
prefs-calls-start-muted = Join calls muted
prefs-calls-muted-notice = Tell me when I talk while muted
prefs-calls-muted-notice-detail = Matty measures how loud your microphone is on this computer. Nothing is sent while you're muted.
prefs-calls-ring = Ring for direct calls
prefs-calls-ring-detail = When someone calls you in a direct or group message. Do not disturb and quiet hours keep it silent.
