//! Whether a new post becomes a desktop notification (PLAN §4.6), as one
//! pure function over the post, the user's and the channel's preferences
//! and what the app is showing. The platform backends only show what
//! [`decide`] returns.

use std::collections::HashMap;

use crate::mention::MentionKeys;
use crate::sound::Sound;

/// How much a user or channel notifies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// Every message.
    All,
    /// Mentions and direct messages.
    Mention,
    /// Nothing.
    None,
}

impl Level {
    /// `all`, `mention` or `none`; `default` and anything else is `None`
    /// here, meaning "no override".
    pub fn parse(value: Option<&String>) -> Option<Self> {
        match value.map(String::as_str) {
            Some("all") => Some(Self::All),
            Some("mention") => Some(Self::Mention),
            Some("none") => Some(Self::None),
            _ => None,
        }
    }
}

/// The user's own notification preferences, from their `notify_props`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserPrefs {
    /// `desktop`: Mattermost's default is mentions.
    pub desktop: Level,
    /// `desktop_threads`: replies in followed threads, with collapsed
    /// reply threads on. The default is all.
    pub desktop_threads: Level,
    /// `desktop_sound`: on unless turned off.
    pub desktop_sound: bool,
    /// `desktop_notification_sound`: which sound plays, Bing by default.
    pub sound: Sound,
    /// What counts as a mention.
    pub keys: MentionKeys,
}

impl UserPrefs {
    /// Reads the user's `notify_props`, with Mattermost's defaults.
    pub fn from_props(username: &str, first_name: &str, props: &HashMap<String, String>) -> Self {
        Self {
            desktop: Level::parse(props.get("desktop")).unwrap_or(Level::Mention),
            desktop_threads: Level::parse(props.get("desktop_threads")).unwrap_or(Level::All),
            desktop_sound: props
                .get("desktop_sound")
                .is_none_or(|value| value != "false"),
            sound: Sound::from_prop(props.get("desktop_notification_sound").map(String::as_str)),
            keys: MentionKeys::from_props(username, first_name, props),
        }
    }

    /// The same for the user's phones, which have levels of their own:
    /// `push` and `push_threads`, with the same defaults.
    pub fn for_phones(username: &str, first_name: &str, props: &HashMap<String, String>) -> Self {
        Self {
            desktop: Level::parse(props.get("push")).unwrap_or(Level::Mention),
            desktop_threads: Level::parse(props.get("push_threads")).unwrap_or(Level::All),
            ..Self::from_props(username, first_name, props)
        }
    }
}

/// One channel's overrides, from the user's channel member `notify_props`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelPrefs {
    /// `desktop`, unless it is `default`.
    pub desktop: Option<Level>,
    /// `desktop_threads`, unless it is `default`.
    pub desktop_threads: Option<Level>,
    /// `mark_unread` is `mention`.
    pub muted: bool,
    /// `ignore_channel_mentions` is `on`.
    pub ignore_channel_mentions: bool,
    /// `desktop_sound`: `on` or `off`, unless it is `default`.
    pub desktop_sound: Option<bool>,
    /// `desktop_notification_sound`, unless it is `default`.
    pub sound: Option<Sound>,
}

impl ChannelPrefs {
    /// Reads the channel member's `notify_props`.
    pub fn from_props(props: &HashMap<String, String>) -> Self {
        let is = |key: &str, value: &str| props.get(key).is_some_and(|v| v == value);
        Self {
            desktop: Level::parse(props.get("desktop")),
            desktop_threads: Level::parse(props.get("desktop_threads")),
            muted: is("mark_unread", "mention"),
            ignore_channel_mentions: is("ignore_channel_mentions", "on"),
            desktop_sound: match props.get("desktop_sound").map(String::as_str) {
                Some("on") => Some(true),
                Some("off") => Some(false),
                _ => None,
            },
            sound: props
                .get("desktop_notification_sound")
                .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("default"))
                .map(|value| Sound::from_prop(Some(value))),
        }
    }

    /// The same for the user's phones: `push` and `push_threads`.
    pub fn for_phones(props: &HashMap<String, String>) -> Self {
        Self {
            desktop: Level::parse(props.get("push")),
            desktop_threads: Level::parse(props.get("push_threads")),
            ..Self::from_props(props)
        }
    }
}

/// The kind of channel a post arrived in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelKind {
    /// An open channel.
    Public,
    /// A private channel.
    Private,
    /// A direct message.
    Direct,
    /// A group message.
    Group,
}

/// A post that just arrived.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    /// The post.
    pub post_id: String,
    /// Its channel.
    pub channel_id: String,
    /// The thread's root, or empty for a post in the channel.
    pub root_id: String,
    /// Who wrote it.
    pub author_id: String,
    /// How the author's name shows, for a direct message's title.
    pub author_name: String,
    /// The author as the server names them in its own notifications,
    /// `@ada` or their full name; empty uses `author_name`.
    pub author_label: String,
    /// The team's display name, for the title; empty for direct and group
    /// messages.
    pub team_name: String,
    /// How the channel's name shows, for the title.
    pub channel_name: String,
    /// The channel's kind.
    pub channel_kind: ChannelKind,
    /// The post's text, as written: Markdown, for finding mentions.
    pub message: String,
    /// The post's text as a notification shows it: plain, without the
    /// Markdown. Empty uses `message`.
    pub preview: String,
    /// A system message such as a join or a header change, except the one
    /// saying someone added the user to the channel, which notifies.
    pub system: bool,
    /// Posted through an incoming webhook: it notifies even when the
    /// webhook posts as the user.
    pub from_webhook: bool,
    /// Posted by a bot account (`props.from_bot`).
    pub from_bot: bool,
    /// `silent_notification`: the author asked for no notification.
    pub silent: bool,
    /// `force_notification`: it notifies through mute, Do not disturb, the
    /// notification levels and the channel on screen.
    pub forced: bool,
    /// The server listed the user in the event's `mentions`.
    pub server_mentioned: bool,
    /// The user follows the post's thread.
    pub followed_thread: bool,
}

/// What the app is doing when the post arrives.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppState {
    /// The signed-in user's id.
    pub me: String,
    /// The user's status is Do not disturb or Out of office.
    pub dnd: bool,
    /// People, and channels (#1767), whose messages notify even during
    /// Do not disturb.
    pub dnd_allowed: Vec<String>,
    /// Words that let a person's direct message, or a message of theirs
    /// that names the user, notify even during Do not disturb (#2047).
    pub urgent_words: Vec<String>,
    /// A Matty window has focus.
    pub focused: bool,
    /// The channel the focused window shows.
    pub visible_channel: Option<String>,
    /// The thread open in the focused window's right pane.
    pub visible_thread: Option<String>,
    /// Collapsed reply threads are on: replies stay out of the channel.
    pub collapsed_threads: bool,
    /// The "show message preview" preference.
    pub show_preview: bool,
    /// Bots and webhooks notify only when they name the user or write to
    /// them directly.
    pub quiet_bots: bool,
    /// Channels where the user's keywords don't notify (#1672); naming
    /// them still does.
    pub keywords_ignored: Vec<String>,
    /// Words that count as a mention in one channel only (#1769), by
    /// channel id; "ignore my keywords here" leaves them on.
    pub channel_keywords: Vec<(String, Vec<String>)>,
    /// The sound for a direct message, when not the user's usual one
    /// (#1791). A channel's own sound wins over it.
    pub direct_sound: Option<Sound>,
    /// The sound for the people the user marked (`vips`), when not the
    /// usual one (#1791). It wins over a channel's own sound.
    pub vip_sound: Option<Sound>,
    /// The people the user marked, by user id.
    pub vips: Vec<String>,
}

/// A notification to show, laid out as the official Mattermost apps do:
/// the team and channel on top, then who wrote it and the message.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notification {
    /// The channel, or the author for a direct message.
    pub title: String,
    /// The message, or only who wrote it without previews.
    pub body: String,
    /// The author's profile picture as a file, for the platforms that show
    /// one; the app fills it in once it has the picture.
    pub image: Option<std::path::PathBuf>,
    /// Where clicking it goes.
    pub channel_id: String,
    /// The post to highlight.
    pub post_id: String,
    /// The thread, or empty.
    pub root_id: String,
    /// It mentions the user or is a direct message.
    pub mention: bool,
    /// The sound to play with it, if any.
    pub sound: Option<Sound>,
}

/// Whether Do not disturb still holds at `now` (seconds since the epoch)
/// for a user whose status is Do not disturb, ending at `end` when it has
/// an end. The server restores the earlier status at the end and says so
/// with `status_change`, but its job runs once a minute and the event can
/// be late, so notifications come back on time without waiting for it.
pub fn dnd_active(end: Option<i64>, now: i64) -> bool {
    end.is_none_or(|end| now < end)
}

/// Whether `message` in `channel_id` has one of the words the user set
/// to notify them in that channel only (#1769).
fn channel_keyword(message: &str, channel_id: &str, app: &AppState) -> bool {
    let Some((_, words)) = app
        .channel_keywords
        .iter()
        .find(|(channel, _)| channel == channel_id)
    else {
        return false;
    };
    has_any_word(message, words)
}

/// Whether `message` has one of `words` as a whole word, in any case and
/// outside code.
fn has_any_word(message: &str, words: &[String]) -> bool {
    let message = crate::mention::without_code(message);
    words
        .iter()
        .any(|word| crate::mention::has_word(&message, word))
}

/// Whether `event` gets through Do not disturb for what it says (#2047):
/// a person's direct message, or their message naming the user, with one
/// of the user's urgent words. `@channel` and the user's keywords don't
/// name them here, or a busy channel would get through.
fn urgent(event: &Event, user: &UserPrefs, app: &AppState) -> bool {
    !app.urgent_words.is_empty()
        && !event.from_bot
        && !event.from_webhook
        && (event.channel_kind == ChannelKind::Direct || user.keys.named(&event.message))
        && has_any_word(&event.message, &app.urgent_words)
}

/// Why a post notified or stayed quiet (#1875), in the order [`decide`]
/// weighs it: the first reason that holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The user wrote it.
    Own,
    /// A system message.
    System,
    /// The author sent it without a notification.
    Silent,
    /// The channel is muted.
    Muted,
    /// The user's status is Do not disturb or Out of office.
    DoNotDisturb,
    /// The user had the channel or thread on screen.
    OnScreen,
    /// A bot or webhook that didn't name the user, with bots quieted.
    QuietBot,
    /// The channel, or the user, notifies about nothing.
    LevelNone,
    /// A reply in a thread the user doesn't follow, or with thread
    /// notifications off, and no mention.
    ThreadQuiet,
    /// Notifications are for mentions only, and this named no one the
    /// user answers to.
    NotMentioned,
    /// The author made it notify through mute and Do not disturb.
    Forced,
    /// One of the user's urgent words let it through Do not disturb.
    Urgent,
    /// A direct message.
    Direct,
    /// It named the user, a keyword of theirs, or `@channel`.
    Mentioned,
    /// A reply in a thread the user follows.
    FollowedThread,
    /// The channel notifies about every message.
    AllActivity,
}

impl Why {
    /// Whether this reason shows a notification.
    pub fn notifies(self) -> bool {
        matches!(
            self,
            Why::Forced
                | Why::Urgent
                | Why::Direct
                | Why::Mentioned
                | Why::FollowedThread
                | Why::AllActivity
        )
    }
}

/// Why `event` notifies or not, and whether it counts as a mention:
/// the official web app's rules (`shouldSkipNotification` in its
/// `notification_actions`), over the server's `mentions` and `followers`
/// and the user's own mention keys.
pub fn why(event: &Event, user: &UserPrefs, channel: &ChannelPrefs, app: &AppState) -> (Why, bool) {
    if event.author_id == app.me && !event.from_webhook {
        return (Why::Own, false);
    }
    if event.system {
        return (Why::System, false);
    }
    if event.silent && !event.forced {
        return (Why::Silent, false);
    }
    // A person, or a channel (#1767), the user lets through.
    let held_by_dnd = app.dnd
        && !app.dnd_allowed.contains(&event.author_id)
        && !app.dnd_allowed.contains(&event.channel_id);
    let urgent = held_by_dnd && urgent(event, user, app);
    if !event.forced && channel.muted {
        return (Why::Muted, false);
    }
    if !event.forced && held_by_dnd && !urgent {
        return (Why::DoNotDisturb, false);
    }
    let reply = !event.root_id.is_empty();
    if app.focused && !event.forced {
        let in_channel = app.visible_channel.as_deref() == Some(event.channel_id.as_str())
            && (!reply || !app.collapsed_threads);
        let in_thread = reply && app.visible_thread.as_deref() == Some(event.root_id.as_str());
        if in_channel || in_thread {
            return (Why::OnScreen, false);
        }
    }
    let direct = event.channel_kind == ChannelKind::Direct;
    // The server counts keywords in its mentions, so where they are
    // ignored only Matty's own reading of the message says who is named.
    let keywords_ignored = app.keywords_ignored.contains(&event.channel_id);
    let personal = if keywords_ignored {
        user.keys.named(&event.message)
    } else {
        user.keys.mentioned(&event.message)
    } || channel_keyword(&event.message, &event.channel_id, app);
    let mentioned = personal
        || (!keywords_ignored && event.server_mentioned)
        || (!channel.ignore_channel_mentions && user.keys.channel_mentioned(&event.message));
    let mention = direct || mentioned;
    // A bot's @channel or "all" level is noise; naming the user, or using
    // a word they listen for here, is not.
    if app.quiet_bots
        && (event.from_bot || event.from_webhook)
        && !event.forced
        && !direct
        && !personal
    {
        return (Why::QuietBot, mention);
    }
    // A group message follows the user's "mention" level as every message,
    // as a direct message would; set on the channel itself, "mention"
    // means a real mention.
    let group = event.channel_kind == ChannelKind::Group;
    let level = match channel.desktop {
        Some(level) => level,
        None if group && user.desktop == Level::Mention => Level::All,
        None => user.desktop,
    };
    let why = if event.forced {
        Why::Forced
    } else if level == Level::None {
        Why::LevelNone
    } else if urgent {
        Why::Urgent
    } else if direct {
        Why::Direct
    } else if mentioned {
        Why::Mentioned
    } else if reply && app.collapsed_threads {
        // Replies stay in their thread: they notify on a mention, or in a
        // followed thread when thread notifications are all.
        let threads = channel.desktop_threads.unwrap_or(user.desktop_threads);
        if event.followed_thread && threads == Level::All {
            Why::FollowedThread
        } else {
            Why::ThreadQuiet
        }
    } else if level == Level::All {
        Why::AllActivity
    } else {
        Why::NotMentioned
    };
    (why, mention)
}

/// Whether `event` notifies, and how: see [`why`].
pub fn decide(
    event: &Event,
    user: &UserPrefs,
    channel: &ChannelPrefs,
    app: &AppState,
) -> Option<Notification> {
    let (why, mention) = why(event, user, channel, app);
    if !why.notifies() {
        return None;
    }
    let reply = !event.root_id.is_empty();
    let direct = event.channel_kind == ChannelKind::Direct;
    let group = event.channel_kind == ChannelKind::Group;
    // As the official apps lay it out: "Team: channel" over
    // "@author: message", and a direct message under the author's name.
    let place = if direct {
        event.author_name.clone()
    } else if event.team_name.is_empty() {
        event.channel_name.clone()
    } else {
        format!("{}: {}", event.team_name, event.channel_name)
    };
    let title = if reply && app.collapsed_threads {
        format!("Reply in {place}")
    } else {
        place
    };
    let author = if event.author_label.is_empty() {
        &event.author_name
    } else {
        &event.author_label
    };
    let body = if !app.show_preview {
        format!("New message from {author}")
    } else {
        let preview = if event.preview.is_empty() {
            &event.message
        } else {
            &event.preview
        };
        if direct {
            preview.clone()
        } else {
            format!("{author}: {preview}")
        }
    };
    Some(Notification {
        title,
        body,
        image: None,
        channel_id: event.channel_id.clone(),
        post_id: event.post_id.clone(),
        root_id: event.root_id.clone(),
        // Persistent notifications reach direct and group messages too.
        mention: mention || group,
        // The web app plays the sound with every notification it shows.
        sound: channel
            .desktop_sound
            .unwrap_or(user.desktop_sound)
            .then(|| sound_for(event, user, channel, app)),
    })
}

/// Which sound a notification plays: a marked person's, then the
/// channel's own, then a direct message's, then the user's usual one
/// (#1791).
fn sound_for(event: &Event, user: &UserPrefs, channel: &ChannelPrefs, app: &AppState) -> Sound {
    app.vip_sound
        .filter(|_| app.vips.contains(&event.author_id))
        .or(channel.sound)
        .or(app
            .direct_sound
            .filter(|_| event.channel_kind == ChannelKind::Direct))
        .unwrap_or(user.sound)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dnd_holds_until_its_end() {
        assert!(dnd_active(None, 1_700_000_000));
        assert!(dnd_active(Some(1_700_000_060), 1_700_000_000));
        assert!(dnd_active(Some(1_700_000_060), 1_700_000_059));
        assert!(!dnd_active(Some(1_700_000_060), 1_700_000_060));
        assert!(!dnd_active(Some(1_700_000_060), 1_700_003_600));
    }

    fn event(message: &str) -> Event {
        Event {
            post_id: "p".into(),
            channel_id: "town".into(),
            root_id: String::new(),
            author_id: "sam".into(),
            author_name: "Sam Okafor".into(),
            author_label: "@sam".into(),
            team_name: "Acme".into(),
            channel_name: "Town Square".into(),
            channel_kind: ChannelKind::Public,
            message: message.into(),
            preview: String::new(),
            system: false,
            from_webhook: false,
            from_bot: false,
            silent: false,
            forced: false,
            server_mentioned: false,
            followed_thread: false,
        }
    }

    fn user(desktop: Level) -> UserPrefs {
        UserPrefs {
            desktop,
            desktop_threads: Level::All,
            desktop_sound: true,
            sound: Sound::Bing,
            keys: MentionKeys {
                username: "arya".into(),
                channel_wide: true,
                keywords: vec!["deploy".into()],
                ..MentionKeys::default()
            },
        }
    }

    fn app() -> AppState {
        AppState {
            me: "arya-id".into(),
            focused: false,
            show_preview: true,
            ..AppState::default()
        }
    }

    /// The app on Do not disturb, with urgent words.
    fn urgent_dnd() -> AppState {
        AppState {
            dnd: true,
            urgent_words: vec!["Urgent".into(), "prod is down".into()],
            ..app()
        }
    }

    /// The app with collapsed reply threads on.
    fn threads() -> AppState {
        AppState {
            collapsed_threads: true,
            ..app()
        }
    }

    fn in_kind(channel_kind: ChannelKind, message: &str) -> Event {
        Event {
            channel_kind,
            ..event(message)
        }
    }

    #[test]
    fn why_names_the_first_reason_that_holds() {
        let quiet = ChannelPrefs::default();
        let reason = |event: Event, user: UserPrefs, channel: &ChannelPrefs, app: AppState| {
            why(&event, &user, channel, &app).0
        };
        assert_eq!(
            reason(event("hi @arya"), user(Level::Mention), &quiet, app()),
            Why::Mentioned
        );
        assert_eq!(
            reason(event("lunch?"), user(Level::Mention), &quiet, app()),
            Why::NotMentioned
        );
        assert_eq!(
            reason(event("lunch?"), user(Level::All), &quiet, app()),
            Why::AllActivity
        );
        let muted = ChannelPrefs {
            muted: true,
            ..ChannelPrefs::default()
        };
        assert_eq!(
            reason(event("hi @arya"), user(Level::Mention), &muted, app()),
            Why::Muted
        );
        let busy = AppState { dnd: true, ..app() };
        assert_eq!(
            reason(event("hi @arya"), user(Level::Mention), &quiet, busy),
            Why::DoNotDisturb
        );
        // The word is the reason only while it is what let it through.
        let urgent = || in_kind(ChannelKind::Direct, "urgent!");
        assert_eq!(
            reason(urgent(), user(Level::Mention), &quiet, urgent_dnd()),
            Why::Urgent
        );
        let around = AppState {
            dnd: false,
            ..urgent_dnd()
        };
        assert_eq!(
            reason(urgent(), user(Level::Mention), &quiet, around),
            Why::Direct
        );
        let looking = AppState {
            focused: true,
            visible_channel: Some("town".into()),
            ..app()
        };
        assert_eq!(
            reason(event("hi @arya"), user(Level::Mention), &quiet, looking),
            Why::OnScreen
        );
        let direct = in_kind(ChannelKind::Direct, "lunch?");
        assert_eq!(
            reason(direct, user(Level::Mention), &quiet, app()),
            Why::Direct
        );
        let reply = Event {
            root_id: "root".into(),
            ..event("agreed")
        };
        assert_eq!(
            reason(reply.clone(), user(Level::All), &quiet, threads()),
            Why::ThreadQuiet
        );
        let followed = Event {
            followed_thread: true,
            ..reply
        };
        assert_eq!(
            reason(followed, user(Level::All), &quiet, threads()),
            Why::FollowedThread
        );
        assert_eq!(
            reason(event("hi @arya"), user(Level::None), &quiet, app()),
            Why::LevelNone
        );
    }

    /// One row of the table: a description, the setup, and whether it
    /// notifies.
    struct Case {
        name: &'static str,
        event: Event,
        user: UserPrefs,
        channel: ChannelPrefs,
        app: AppState,
        notifies: bool,
    }

    fn case(name: &'static str, notifies: bool) -> Case {
        Case {
            name,
            event: event("hello"),
            user: user(Level::Mention),
            channel: ChannelPrefs::default(),
            app: app(),
            notifies,
        }
    }

    #[test]
    fn the_rules() {
        let cases = [
            // Levels.
            case("plain post, level mention", false),
            Case {
                user: user(Level::All),
                ..case("plain post, level all", true)
            },
            Case {
                event: event("hi @arya"),
                ..case("@mention, level mention", true)
            },
            Case {
                event: event("hi @arya"),
                user: user(Level::None),
                ..case("@mention, level none", false)
            },
            // Per-channel overrides.
            Case {
                channel: ChannelPrefs {
                    desktop: Some(Level::All),
                    ..Default::default()
                },
                ..case("channel override all beats user mention", true)
            },
            Case {
                event: event("hi @arya"),
                user: user(Level::All),
                channel: ChannelPrefs {
                    desktop: Some(Level::None),
                    ..Default::default()
                },
                ..case("channel override none beats a mention", false)
            },
            // Mention keys.
            Case {
                event: event("the Deploy broke"),
                ..case("keyword", true)
            },
            Case {
                event: Event {
                    server_mentioned: true,
                    ..event("hi")
                },
                ..case("the server says mentioned", true)
            },
            Case {
                event: event("@here standup"),
                ..case("@here", true)
            },
            Case {
                event: event("@channel standup"),
                channel: ChannelPrefs {
                    ignore_channel_mentions: true,
                    ..Default::default()
                },
                ..case("@channel in a channel that ignores it", false)
            },
            // Direct and group messages.
            Case {
                event: in_kind(ChannelKind::Direct, "hi"),
                ..case("direct message, level mention", true)
            },
            Case {
                event: in_kind(ChannelKind::Group, "hi"),
                ..case("group message, level mention", true)
            },
            Case {
                event: in_kind(ChannelKind::Direct, "hi"),
                user: user(Level::None),
                ..case("direct message, level none", false)
            },
            // Who and where.
            Case {
                event: Event {
                    author_id: "arya-id".into(),
                    ..event("@arya")
                },
                ..case("own post", false)
            },
            Case {
                event: Event {
                    system: true,
                    ..event("@arya joined")
                },
                ..case("system message", false)
            },
            Case {
                event: event("hi @arya"),
                channel: ChannelPrefs {
                    muted: true,
                    ..Default::default()
                },
                ..case("muted channel, even a mention", false)
            },
            Case {
                event: event("hi @arya"),
                app: AppState { dnd: true, ..app() },
                ..case("do not disturb", false)
            },
            Case {
                event: event("hi @arya"),
                app: AppState {
                    dnd: true,
                    dnd_allowed: vec![event("").author_id],
                    ..app()
                },
                ..case("do not disturb, from someone let through", true)
            },
            Case {
                event: event("hi @arya"),
                app: AppState {
                    dnd: true,
                    dnd_allowed: vec!["someone-else".into()],
                    ..app()
                },
                ..case("do not disturb, someone else let through", false)
            },
            Case {
                event: event("hi @arya"),
                app: AppState {
                    dnd: true,
                    dnd_allowed: vec![event("").channel_id],
                    ..app()
                },
                ..case("do not disturb, in a channel let through", true)
            },
            // Urgent words during Do not disturb.
            Case {
                event: in_kind(ChannelKind::Direct, "URGENT: call me"),
                app: urgent_dnd(),
                ..case("urgent word in a direct message", true)
            },
            Case {
                event: event("@arya prod is down!"),
                app: urgent_dnd(),
                ..case("urgent phrase in a mention", true)
            },
            Case {
                event: in_kind(ChannelKind::Group, "@arya it's urgent"),
                app: urgent_dnd(),
                ..case("urgent word in a group mention", true)
            },
            Case {
                event: in_kind(ChannelKind::Group, "it's urgent"),
                app: urgent_dnd(),
                ..case("urgent word in a group message", false)
            },
            Case {
                event: in_kind(ChannelKind::Direct, "lunch?"),
                app: urgent_dnd(),
                ..case("direct message without an urgent word", false)
            },
            Case {
                event: in_kind(ChannelKind::Direct, "I come insurgently"),
                app: urgent_dnd(),
                ..case("urgent word inside a longer one", false)
            },
            Case {
                event: in_kind(ChannelKind::Direct, "set `urgent` to false"),
                app: urgent_dnd(),
                ..case("urgent word in code", false)
            },
            Case {
                event: event("this is urgent"),
                user: user(Level::All),
                app: urgent_dnd(),
                ..case("urgent word in a channel, naming no one", false)
            },
            Case {
                event: Event {
                    server_mentioned: true,
                    ..event("@channel urgent deploy")
                },
                app: urgent_dnd(),
                ..case("urgent @channel with a keyword", false)
            },
            Case {
                event: Event {
                    from_bot: true,
                    ..in_kind(ChannelKind::Direct, "urgent")
                },
                app: urgent_dnd(),
                ..case("urgent word from a bot", false)
            },
            Case {
                event: Event {
                    from_webhook: true,
                    ..event("@arya urgent")
                },
                app: urgent_dnd(),
                ..case("urgent word from a webhook", false)
            },
            Case {
                event: event("@arya urgent"),
                channel: ChannelPrefs {
                    muted: true,
                    ..Default::default()
                },
                app: urgent_dnd(),
                ..case("urgent word in a muted channel", false)
            },
            Case {
                event: in_kind(ChannelKind::Direct, "urgent"),
                user: user(Level::None),
                app: urgent_dnd(),
                ..case("urgent word, level none", false)
            },
            Case {
                event: in_kind(ChannelKind::Direct, "urgent"),
                app: AppState { dnd: true, ..app() },
                ..case("no urgent words set", false)
            },
            Case {
                event: event("the build failed again"),
                app: AppState {
                    channel_keywords: vec![(event("").channel_id, vec!["failed".into()])],
                    ..app()
                },
                ..case("a word that notifies in this channel only", true)
            },
            Case {
                event: event("the build failed again"),
                app: AppState {
                    channel_keywords: vec![("elsewhere".into(), vec!["failed".into()])],
                    ..app()
                },
                ..case("a word set for another channel", false)
            },
            Case {
                event: event("hi @arya"),
                channel: ChannelPrefs {
                    muted: true,
                    ..Default::default()
                },
                app: AppState {
                    dnd: true,
                    dnd_allowed: vec![event("").author_id],
                    ..app()
                },
                ..case("let through do not disturb, not a muted channel", false)
            },
            Case {
                event: event("hi @arya"),
                app: AppState {
                    focused: true,
                    visible_channel: Some("town".into()),
                    ..app()
                },
                ..case("visible channel in a focused window", false)
            },
            Case {
                event: event("hi @arya"),
                app: AppState {
                    visible_channel: Some("town".into()),
                    ..app()
                },
                ..case("visible channel, window not focused", true)
            },
            Case {
                event: event("hi @arya"),
                app: AppState {
                    focused: true,
                    visible_channel: Some("other".into()),
                    ..app()
                },
                ..case("another channel visible", true)
            },
            // Threads with collapsed reply threads on.
            Case {
                event: Event {
                    root_id: "root".into(),
                    followed_thread: true,
                    ..event("hi")
                },
                app: threads(),
                ..case("reply in a followed thread", true)
            },
            Case {
                event: Event {
                    root_id: "root".into(),
                    followed_thread: true,
                    ..event("hi")
                },
                user: UserPrefs {
                    desktop_threads: Level::Mention,
                    ..user(Level::Mention)
                },
                app: threads(),
                ..case("followed thread, thread level mention", false)
            },
            Case {
                event: Event {
                    root_id: "root".into(),
                    ..event("hi")
                },
                user: user(Level::All),
                app: threads(),
                ..case("reply in a thread not followed, level all", false)
            },
            Case {
                event: Event {
                    root_id: "root".into(),
                    ..event("hi @arya")
                },
                app: threads(),
                ..case("mention in a thread not followed", true)
            },
            Case {
                event: Event {
                    root_id: "root".into(),
                    followed_thread: true,
                    ..event("hi")
                },
                app: AppState {
                    collapsed_threads: true,
                    focused: true,
                    visible_channel: Some("town".into()),
                    ..app()
                },
                ..case("reply while its channel is visible", true)
            },
            Case {
                event: Event {
                    root_id: "root".into(),
                    followed_thread: true,
                    ..event("hi")
                },
                app: AppState {
                    collapsed_threads: true,
                    focused: true,
                    visible_thread: Some("root".into()),
                    ..app()
                },
                ..case("reply while its thread is open", false)
            },
            Case {
                event: Event {
                    root_id: "root".into(),
                    ..event("hi")
                },
                app: AppState {
                    focused: true,
                    visible_channel: Some("town".into()),
                    ..app()
                },
                user: user(Level::All),
                ..case(
                    "reply in the visible channel without collapsed threads",
                    false,
                )
            },
            // Group messages: every message at the user's "mention" level,
            // only real mentions when the channel itself says "mention".
            Case {
                event: in_kind(ChannelKind::Group, "hi"),
                channel: ChannelPrefs {
                    desktop: Some(Level::Mention),
                    ..Default::default()
                },
                ..case("group message, channel level mention", false)
            },
            Case {
                event: in_kind(ChannelKind::Group, "hi @arya"),
                channel: ChannelPrefs {
                    desktop: Some(Level::Mention),
                    ..Default::default()
                },
                ..case("group mention, channel level mention", true)
            },
            Case {
                event: in_kind(ChannelKind::Group, "hi"),
                user: user(Level::None),
                ..case("group message, level none", false)
            },
            Case {
                event: in_kind(ChannelKind::Direct, "hi"),
                channel: ChannelPrefs {
                    desktop: Some(Level::Mention),
                    ..Default::default()
                },
                ..case("direct message, channel level mention", true)
            },
            // Quiet bots: a bot or webhook notifies only when it names the
            // user or writes to them directly.
            Case {
                event: Event {
                    from_bot: true,
                    ..event("build finished @channel")
                },
                app: AppState {
                    quiet_bots: true,
                    ..app()
                },
                ..case("quiet bot channel mention", false)
            },
            Case {
                event: Event {
                    from_webhook: true,
                    ..event("build failed @arya")
                },
                app: AppState {
                    quiet_bots: true,
                    ..app()
                },
                ..case("quiet webhook naming the user", true)
            },
            Case {
                event: Event {
                    from_bot: true,
                    ..event("the build failed again")
                },
                app: AppState {
                    quiet_bots: true,
                    channel_keywords: vec![(event("").channel_id, vec!["failed".into()])],
                    ..app()
                },
                ..case("quiet bot using a word that notifies in this channel", true)
            },
            Case {
                event: Event {
                    from_bot: true,
                    ..event("the deploy finished")
                },
                user: user(Level::All),
                app: AppState {
                    quiet_bots: true,
                    keywords_ignored: vec![event("").channel_id],
                    ..app()
                },
                ..case("quiet bot using a keyword ignored in this channel", false)
            },
            Case {
                event: Event {
                    from_bot: true,
                    channel_kind: ChannelKind::Direct,
                    ..event("your report is ready")
                },
                app: AppState {
                    quiet_bots: true,
                    ..app()
                },
                ..case("quiet bot in a direct message", true)
            },
            Case {
                event: Event {
                    from_bot: true,
                    ..event("build finished @channel")
                },
                ..case("bot channel mention, quiet off", true)
            },
            // Keywords ignored in one channel: naming the user still
            // notifies, and so does the keyword elsewhere.
            Case {
                event: Event {
                    server_mentioned: true,
                    ..event("deploy is done")
                },
                app: AppState {
                    keywords_ignored: vec!["town".into()],
                    ..app()
                },
                ..case("keyword in a channel that ignores keywords", false)
            },
            Case {
                event: event("deploy is done, @arya"),
                app: AppState {
                    keywords_ignored: vec!["town".into()],
                    ..app()
                },
                ..case("named in a channel that ignores keywords", true)
            },
            Case {
                event: event("deploy is done"),
                app: AppState {
                    keywords_ignored: vec!["other".into()],
                    ..app()
                },
                ..case("keyword where another channel ignores them", true)
            },
            // Webhooks, silent and forced posts.
            Case {
                event: Event {
                    author_id: "arya-id".into(),
                    from_webhook: true,
                    ..event("build failed @arya")
                },
                ..case("own webhook post", true)
            },
            Case {
                event: Event {
                    silent: true,
                    ..event("hi @arya")
                },
                ..case("silent post", false)
            },
            Case {
                event: Event {
                    forced: true,
                    ..event("server restarting")
                },
                channel: ChannelPrefs {
                    muted: true,
                    desktop: Some(Level::None),
                    ..Default::default()
                },
                app: AppState { dnd: true, ..app() },
                ..case("forced post through mute, none and dnd", true)
            },
            Case {
                event: Event {
                    forced: true,
                    silent: true,
                    ..event("server restarting")
                },
                ..case("forced beats silent", true)
            },
            Case {
                event: Event {
                    forced: true,
                    ..event("server restarting")
                },
                app: AppState {
                    focused: true,
                    visible_channel: Some("town".into()),
                    ..app()
                },
                ..case("forced post in the visible channel", true)
            },
        ];
        for case in cases {
            let got = decide(&case.event, &case.user, &case.channel, &case.app);
            assert_eq!(got.is_some(), case.notifies, "{}", case.name);
        }
    }

    #[test]
    fn text_follows_the_preview_preference() {
        let shown = decide(
            &event("hi @arya"),
            &user(Level::Mention),
            &ChannelPrefs::default(),
            &app(),
        )
        .unwrap();
        assert_eq!(shown.title, "Acme: Town Square");
        assert_eq!(shown.body, "@sam: hi @arya");
        let hidden = decide(
            &event("hi @arya"),
            &user(Level::Mention),
            &ChannelPrefs::default(),
            &AppState {
                show_preview: false,
                ..app()
            },
        )
        .unwrap();
        assert_eq!(hidden.body, "New message from @sam");
        let direct = decide(
            &Event {
                channel_kind: ChannelKind::Direct,
                team_name: String::new(),
                ..event("lunch?")
            },
            &user(Level::Mention),
            &ChannelPrefs::default(),
            &app(),
        )
        .unwrap();
        assert_eq!(
            (direct.title.as_str(), direct.body.as_str()),
            ("Sam Okafor", "lunch?")
        );
        let group = decide(
            &Event {
                channel_kind: ChannelKind::Group,
                channel_name: "ada, sam".into(),
                team_name: String::new(),
                ..event("lunch?")
            },
            &user(Level::Mention),
            &ChannelPrefs::default(),
            &app(),
        )
        .unwrap();
        assert_eq!(
            (group.title.as_str(), group.body.as_str()),
            ("ada, sam", "@sam: lunch?")
        );
    }

    #[test]
    fn the_preview_is_plain_text_and_thread_replies_say_so() {
        let reply = decide(
            &Event {
                root_id: "root".into(),
                preview: "ship it".into(),
                ..event("**ship** it @arya")
            },
            &user(Level::Mention),
            &ChannelPrefs::default(),
            &threads(),
        )
        .unwrap();
        assert_eq!(reply.title, "Reply in Acme: Town Square");
        assert_eq!(reply.body, "@sam: ship it");
        let author_only = decide(
            &Event {
                author_label: String::new(),
                ..event("hi @arya")
            },
            &user(Level::Mention),
            &ChannelPrefs::default(),
            &app(),
        )
        .unwrap();
        assert_eq!(author_only.body, "Sam Okafor: hi @arya");
    }

    #[test]
    fn marked_people_then_the_channel_then_direct_messages_pick_the_sound() {
        let all = user(Level::All);
        let sounds = AppState {
            direct_sound: Some(Sound::Hello),
            vip_sound: Some(Sound::Ripple),
            ..app()
        };
        let direct = in_kind(ChannelKind::Direct, "hi");
        let plain = ChannelPrefs::default();
        let sound = |event: &Event, channel: &ChannelPrefs, app: &AppState| {
            decide(event, &all, channel, app).unwrap().sound
        };
        assert_eq!(sound(&event("hi"), &plain, &sounds), Some(Sound::Bing));
        assert_eq!(sound(&direct, &plain, &sounds), Some(Sound::Hello));
        let own = ChannelPrefs {
            sound: Some(Sound::Down),
            ..Default::default()
        };
        assert_eq!(sound(&direct, &own, &sounds), Some(Sound::Down));
        let marked = AppState {
            vips: vec!["sam".into()],
            ..sounds.clone()
        };
        assert_eq!(sound(&event("hi"), &own, &marked), Some(Sound::Ripple));
        assert_eq!(sound(&direct, &plain, &marked), Some(Sound::Ripple));
    }

    #[test]
    fn the_sound_plays_with_every_notification_unless_turned_off() {
        let all = user(Level::All);
        let plain = decide(&event("hi"), &all, &ChannelPrefs::default(), &app()).unwrap();
        assert_eq!((plain.sound, plain.mention), (Some(Sound::Bing), false));
        let mention = decide(&event("@arya"), &all, &ChannelPrefs::default(), &app()).unwrap();
        assert!(mention.sound.is_some() && mention.mention);
        let ripple = UserPrefs {
            sound: Sound::Ripple,
            ..all.clone()
        };
        let chosen = decide(&event("hi"), &ripple, &ChannelPrefs::default(), &app()).unwrap();
        assert_eq!(chosen.sound, Some(Sound::Ripple));
        let quiet = UserPrefs {
            desktop_sound: false,
            ..all.clone()
        };
        assert_eq!(
            decide(&event("@arya"), &quiet, &ChannelPrefs::default(), &app())
                .unwrap()
                .sound,
            None
        );
        // The channel's own sound settings win over the user's.
        let loud_here = ChannelPrefs {
            desktop_sound: Some(true),
            sound: Some(Sound::Crackle),
            ..Default::default()
        };
        assert_eq!(
            decide(&event("@arya"), &quiet, &loud_here, &app())
                .unwrap()
                .sound,
            Some(Sound::Crackle)
        );
        let quiet_here = ChannelPrefs {
            desktop_sound: Some(false),
            ..Default::default()
        };
        assert_eq!(
            decide(&event("@arya"), &all, &quiet_here, &app())
                .unwrap()
                .sound,
            None
        );
    }

    #[test]
    fn preferences_read_from_notify_props() {
        let props: HashMap<String, String> = [
            ("desktop", "all"),
            ("desktop_threads", "mention"),
            ("desktop_sound", "false"),
            ("desktop_notification_sound", "Upstairs"),
            ("mention_keys", "arya,@arya,deploy"),
        ]
        .into_iter()
        .map(|(k, v)| (k.into(), v.into()))
        .collect();
        let prefs = UserPrefs::from_props("arya", "Arya", &props);
        assert_eq!(prefs.desktop, Level::All);
        assert_eq!(prefs.desktop_threads, Level::Mention);
        assert!(!prefs.desktop_sound);
        assert_eq!(prefs.sound, Sound::Upstairs);
        assert_eq!(prefs.keys.keywords, vec!["deploy"]);
        let defaults = UserPrefs::from_props("arya", "", &HashMap::new());
        assert_eq!(defaults.desktop, Level::Mention);
        assert!(defaults.desktop_sound);
        assert_eq!(defaults.sound, Sound::Bing);

        let member: HashMap<String, String> = [
            ("desktop", "default"),
            ("mark_unread", "mention"),
            ("ignore_channel_mentions", "on"),
        ]
        .into_iter()
        .map(|(k, v)| (k.into(), v.into()))
        .collect();
        let channel = ChannelPrefs::from_props(&member);
        assert_eq!(channel.desktop, None);
        assert!(channel.muted && channel.ignore_channel_mentions);
        assert_eq!((channel.desktop_sound, channel.sound), (None, None));
        let sounds = |sound: &str, name: &str| {
            let props: HashMap<String, String> = [
                ("desktop_sound".to_owned(), sound.to_owned()),
                ("desktop_notification_sound".to_owned(), name.to_owned()),
            ]
            .into_iter()
            .collect();
            let channel = ChannelPrefs::from_props(&props);
            (channel.desktop_sound, channel.sound)
        };
        assert_eq!(sounds("on", "Hello"), (Some(true), Some(Sound::Hello)));
        assert_eq!(sounds("off", "Default"), (Some(false), None));
        assert_eq!(sounds("default", ""), (None, None));
    }
}
