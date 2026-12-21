//! Turns a channel's posts snapshot from sync into the channel view's
//! model: author names, local times and day labels, grouping, reactions,
//! and the wording of system messages (#104).

use std::collections::HashMap;

use gpui_kit::SharedString;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use matty_api::models::{Post as ApiPost, User};
use matty_notify::MentionKeys;

use crate::attachments::PostFile;
use crate::channel::{
    Burn, ChannelModel, DEFAULT_MAX_POST_SIZE, Post, PostKind, PostReaction, PostStatus,
};
use crate::settings::NameFormat;
use crate::sidebar::ChannelRow;

/// A burn-on-read post's type.
const BURN_ON_READ: &str = "burn_on_read";

/// Posts by one person within this many milliseconds share a header.
pub(crate) const GROUP_MS: i64 = 5 * 60 * 1000;

/// Who is looking, and where.
pub struct Viewer<'a> {
    pub user_id: &'a str,
    /// What counts as mentioning the viewer, for the mention highlight.
    pub keys: &'a MentionKeys,
    /// The ids of the posts the viewer saved.
    pub saved: &'a std::collections::HashSet<String>,
    pub zone: &'a TimeZone,
    pub now: Timestamp,
    /// Whether link previews show: the server allows them and the user
    /// has not turned them off (#187). Message attachments always show.
    pub link_previews: bool,
    /// Collapsed reply threads (#123): on, a root with replies gets the
    /// reply footer and replies stay in their thread; off, replies show in
    /// the channel under a "Commented on" line.
    pub collapsed_threads: bool,
    /// How people's names read (#156).
    pub names: NameFormat,
    /// Show joins and leaves (`advanced_settings/join_leave`, #967); the
    /// viewer's own always show, as in the web app.
    pub join_leave: bool,
    /// Guests' names carry a GUEST tag unless the admin turned it off
    /// (`HideGuestTags`).
    pub guest_tags: bool,
}

impl Viewer<'_> {
    fn today(&self) -> jiff::civil::Date {
        self.now.to_zoned(self.zone.clone()).date()
    }

    fn name(&self, user: &User) -> String {
        display_name_as(user, self.names)
    }

    /// The name of the person with `id`, or "Someone" while not loaded.
    fn name_of(&self, id: &str, users: &HashMap<String, User>) -> String {
        users
            .get(id)
            .map_or_else(|| "Someone".into(), |user| self.name(user))
    }
}

/// The name Matty shows when the user has not chosen a format: nickname,
/// then full name, then username.
pub fn display_name(user: &User) -> String {
    display_name_as(user, NameFormat::default())
}

/// `user`'s name in `format`, as the web app's "Teammate name display":
/// a name that is not set falls back to the full name, then the username.
pub fn display_name_as(user: &User, format: NameFormat) -> String {
    let full = format!("{} {}", user.first_name.trim(), user.last_name.trim());
    let nickname = match format {
        NameFormat::NicknameFullName => user.nickname.trim(),
        NameFormat::Username | NameFormat::FullName => "",
    };
    let full = match format {
        NameFormat::Username => "",
        NameFormat::NicknameFullName | NameFormat::FullName => full.trim(),
    };
    [nickname, full]
        .into_iter()
        .find(|name| !name.is_empty())
        .unwrap_or(&user.username)
        .to_string()
}

/// The channel view's model for `row`, from sync's posts (oldest first).
/// `roots` are cached roots of replies in `posts` that `posts` leaves out,
/// for the line above a reply when collapsed reply threads are off.
pub fn channel_model(
    row: &ChannelRow,
    posts: Option<&[ApiPost]>,
    users: &HashMap<String, User>,
    viewer: &Viewer<'_>,
    max_post_size: Option<usize>,
    roots: &[ApiPost],
) -> ChannelModel {
    let today = viewer.today();
    let mut rows: Vec<Post> = Vec::new();
    let mut run = MessageRun::default();
    // Joins and leaves since the last other row, combined into one row.
    let mut activity: Vec<Activity> = Vec::new();
    let known: HashMap<&str, &ApiPost> = posts
        .unwrap_or_default()
        .iter()
        .chain(roots)
        .map(|post| (post.id.as_str(), post))
        .collect();
    // The thread of the last message row, so a run of one thread's posts
    // names the root only once.
    let mut thread: Option<&str> = None;
    for post in posts.unwrap_or_default() {
        if post.delete_at != 0 {
            continue;
        }
        // Collapsed threads keep replies in their thread; sync leaves
        // them out, and any that slip through stay out too. An ephemeral
        // reply is the answer to what the user just did here, such as an
        // integration's to a button under the root, so it shows here too.
        if viewer.collapsed_threads && post.is_reply() && !crate::interactive::is_ephemeral(post) {
            continue;
        }
        let stamp = when(post.create_at, viewer.zone, today);
        let day = stamp.1.clone();
        if !viewer.join_leave && Verb::of(&post.kind).is_some() && !involves(post, viewer.user_id) {
            continue;
        }
        if let Some(entry) = Activity::of(post, users, viewer) {
            let last = rows.last_mut().filter(|last| {
                matches!(last.kind, PostKind::System { activity: true, .. })
                    && last.day == day
                    && !activity.is_empty()
            });
            match last {
                Some(last) => {
                    activity.push(entry);
                    last.body = activity_text(&activity).into();
                }
                None => {
                    activity = vec![entry];
                    rows.push(system_post(
                        post,
                        activity_text(&activity),
                        true,
                        false,
                        stamp,
                    ));
                }
            }
            run = MessageRun::default();
            thread = None;
            continue;
        }
        activity.clear();
        let ephemeral = crate::interactive::is_ephemeral(post);
        // An ephemeral message with nothing to say shows nothing.
        if ephemeral && post.message.trim().is_empty() && post.attachments().is_empty() {
            continue;
        }
        if is_system(&post.kind) && !ephemeral {
            // A system row breaks the run of one author's posts.
            run = MessageRun::default();
            thread = None;
            if let Some(text) = system_text(post, users, viewer) {
                let change = matches!(
                    post.kind.as_str(),
                    "system_header_change" | "system_purpose_change" | "system_displayname_change"
                ) && post.user_id != viewer.user_id;
                rows.push(system_post(post, text, false, change, stamp));
            }
            continue;
        }
        let root_id = if post.is_reply() {
            post.root_id.as_str()
        } else {
            post.id.as_str()
        };
        let reply_to = known
            .get(root_id)
            .filter(|_| post.is_reply() && thread != Some(root_id))
            .map(|root| reply_context(root, users, viewer));
        thread = Some(root_id);
        let mut shown = display_post(post, users, viewer, stamp);
        run.push(post, &mut shown);
        // A visible reply context always introduces its own author.
        shown.continues &= reply_to.is_none();
        shown.reply_to = reply_to;
        if viewer.collapsed_threads && post.reply_count > 0 {
            shown.replies = Some(reply_summary(post, users, viewer, today));
        }
        shown.follow_message = follow_message(post, viewer, ephemeral);
        rows.push(shown);
    }
    ChannelModel {
        shared: row.shared,
        id: row.id.clone(),
        name: row.name.clone(),
        kind: row.kind.clone(),
        pinned: rows.iter().filter(|post| post.pinned).count(),
        muted: row.muted,
        loading: posts.is_none(),
        posts: rows,
        max_post_size: max_post_size.unwrap_or(DEFAULT_MAX_POST_SIZE),
        rights: crate::channel::ChannelRights {
            roles: false,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// What a reply answers: its root's author and words.
fn reply_context(
    root: &ApiPost,
    users: &HashMap<String, User>,
    viewer: &Viewer<'_>,
) -> crate::channel::ReplyContext {
    let words = crate::channel::plain_text(&root.message);
    let excerpt = words.split_whitespace().collect::<Vec<_>>().join(" ");
    crate::channel::ReplyContext {
        author: viewer.name_of(&root.user_id, users).into(),
        excerpt: excerpt.into(),
    }
}

/// The reply footer under a root while collapsed reply threads are on
/// (#123), from what the server and the cache know of its thread.
fn reply_summary(
    root: &ApiPost,
    users: &HashMap<String, User>,
    viewer: &Viewer<'_>,
    today: jiff::civil::Date,
) -> crate::channel::ReplySummary {
    let (last_time, last_day, _) = when(root.last_reply_at.max(root.create_at), viewer.zone, today);
    // The server lists who replied oldest first; the footer shows the
    // newest few and counts the rest.
    let people: Vec<&User> = root
        .participants
        .iter()
        .rev()
        .filter_map(|user| users.get(&user.id))
        .collect();
    crate::channel::ReplySummary {
        count: usize::try_from(root.reply_count).unwrap_or(0),
        last_time,
        last_day,
        last_at: root.last_reply_at.max(root.create_at),
        participants: people.iter().map(|user| viewer.name(user).into()).collect(),
        participant_ids: people.iter().map(|user| user.id.clone().into()).collect(),
        following: root.is_following.unwrap_or(false),
        unread_replies: 0,
        unread_mentions: 0,
    }
}

pub(crate) fn within_group(previous: i64, current: i64) -> bool {
    current >= previous && current.abs_diff(previous) <= GROUP_MS as u64
}

#[derive(Default)]
struct MessageRun<'a>(Option<(&'a str, i64, SharedString)>);

impl<'a> MessageRun<'a> {
    fn push(&mut self, post: &'a ApiPost, shown: &mut Post) {
        // Preserve headers carrying their own identity or visibility marker.
        let eligible = !post.user_id.is_empty()
            && !is_system(&post.kind)
            && shown.status != PostStatus::Ephemeral
            && shown.webhook.is_none()
            && shown.ai_generated.is_none()
            && shown.burn.is_none();
        shown.continues = eligible
            && self.0.as_ref().is_some_and(|(user, at, day)| {
                *user == post.user_id && *day == shown.day && within_group(*at, post.create_at)
            });
        self.0 = eligible.then(|| (post.user_id.as_str(), post.create_at, shown.day.clone()));
    }
}

/// The root and the first reply each have their own header.
pub(crate) fn thread_replies(
    posts: &[ApiPost],
    users: &HashMap<String, User>,
    viewer: &Viewer<'_>,
) -> Vec<Post> {
    let mut run = MessageRun::default();
    posts
        .iter()
        .filter(|post| post.delete_at == 0)
        .map(|post| {
            let mut shown = listed_post(post, users, viewer);
            run.push(post, &mut shown);
            shown
        })
        .collect()
}

/// The name a webhook or a slash command's integration posts under
/// (`override_username`), as the server keeps it only where it allows
/// integrations to choose one.
fn webhook_name(post: &ApiPost) -> Option<&str> {
    let text = |key: &str| post.props.get(key).and_then(serde_json::Value::as_str);
    (text("from_webhook") == Some("true"))
        .then(|| text("override_username"))
        .flatten()
        .map(str::trim)
        .filter(|name| !name.is_empty())
}

/// The AI-generated mark's tooltip for `post`, when an AI agent wrote it
/// (`ai_generated_by`): plain "AI-generated" when the agent posted it
/// itself, else who posted it for the agent, as Mattermost 11 says.
fn ai_generated(post: &ApiPost) -> Option<SharedString> {
    let text = |key: &str| {
        post.props
            .get(key)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
    };
    let by = text("ai_generated_by")?;
    Some(match text("ai_generated_by_username") {
        Some(username) if by != post.user_id => {
            crate::t!("post-ai-generated-by", username = username.to_string())
        }
        _ => crate::t!("post-ai-generated"),
    })
}

/// The offer under the server's "did not get notified by this mention"
/// message, as the official client adds it (#1018): a link that adds the
/// people to the channel.
fn add_to_channel_offer(post: &ApiPost) -> Option<String> {
    let ids: Vec<&str> = post
        .props
        .get("add_channel_member")?
        .get("not_in_channel_user_ids")?
        .as_array()?
        .iter()
        .filter_map(serde_json::Value::as_str)
        .filter(|id| !id.is_empty())
        .collect();
    if ids.is_empty() || post.channel_id.is_empty() {
        return None;
    }
    let link = format!(
        "matty://add-to-channel/{}/{}",
        post.channel_id,
        ids.join(",")
    );
    Some(crate::t!("chan-add-mentioned", link = link).to_string())
}

/// One post as the views draw it.
fn display_post(
    post: &ApiPost,
    users: &HashMap<String, User>,
    viewer: &Viewer<'_>,
    (time, day, date): (u16, SharedString, SharedString),
) -> Post {
    let mention = viewer.keys;
    let ephemeral = crate::interactive::is_ephemeral(post);
    let known = users.get(&post.user_id);
    // The server's own ephemeral replies, such as a slash command's error,
    // come in the viewer's name; they read as from the system, as in the
    // web app. An integration's come from its bot.
    let from_system = ephemeral && (known.is_none() || post.user_id == viewer.user_id);
    let author = match (known, webhook_name(post)) {
        _ if from_system => "System".into(),
        (_, Some(name)) => name.to_owned(),
        (_, None) => viewer.name_of(&post.user_id, users),
    };
    let burn = (post.kind == BURN_ON_READ).then(|| {
        if post.user_id == viewer.user_id {
            Burn::Mine
        } else if post.metadata.expire_at > 0 {
            Burn::Revealed {
                expire_at: post.metadata.expire_at,
            }
        } else {
            Burn::Concealed
        }
    });
    let kind = if is_regular(&post.kind) || ephemeral || burn.is_some() {
        PostKind::Regular
    } else if is_system(&post.kind) {
        PostKind::System {
            activity: false,
            change: false,
        }
    } else if has_content(post) {
        // A plugin's post (a poll, a Playbooks update, a call) usually
        // carries a readable message or attachments; the web app's
        // fallback for a type without a renderer draws those too.
        PostKind::Regular
    } else {
        PostKind::Unsupported(post.kind.clone().into())
    };
    let body = match kind {
        PostKind::System { .. } => system_text(post, users, viewer)
            .unwrap_or_else(|| post.message.clone())
            .into(),
        _ if ephemeral => match add_to_channel_offer(post) {
            Some(offer) => format!("{}\n\n{offer}", post.message).into(),
            None => post.message.clone().into(),
        },
        _ => post.message.clone().into(),
    };
    Post {
        ai_generated: ai_generated(post),
        call: crate::calls::CallPost::of(post),
        burn,
        remote: !post.remote_id.is_empty(),
        author_status: known
            .filter(|_| !from_system && webhook_name(post).is_none())
            .and_then(crate::custom_status::StatusLine::of),
        webhook: crate::webhooks::Webhook::of(post),
        tag: if post.kind == "system_auto_responder" {
            Some(crate::profile::AuthorTag::AutoReply)
        } else if webhook_name(post).is_some() {
            Some(crate::profile::AuthorTag::Bot)
        } else if from_system {
            None
        } else {
            known.and_then(|user| crate::profile::AuthorTag::shown(user, viewer.guest_tags))
        },
        created_ms: post.create_at,
        id: post.id.clone().into(),
        author: author.into(),
        author_id: if from_system {
            SharedString::default()
        } else {
            post.user_id.clone().into()
        },
        kind,
        time,
        day,
        date,
        body,
        reactions: reactions(post, viewer.user_id, users, viewer.names),
        mentions_me: mention.mentioned(&post.message) || mention.highlighted(&post.message),
        channel_mentions: crate::links::ChannelMentions::of(post),
        own_mentions: crate::links::OwnMentions::of(mention),
        edited: post.edit_at != 0,
        mine: post.user_id == viewer.user_id && !ephemeral,
        saved: viewer.saved.contains(&post.id),
        pinned: post.is_pinned,
        // Sync's optimistic copy of a send keeps the client's id until
        // the server's post replaces it.
        status: if ephemeral {
            PostStatus::Ephemeral
        } else if !post.pending_post_id.is_empty() && post.id == post.pending_post_id {
            PostStatus::Pending
        } else {
            PostStatus::Sent
        },
        root_id: post.root_id.clone().into(),
        files: post
            .metadata
            .files
            .iter()
            .filter(|file| file.delete_at == 0)
            .map(PostFile::from_info)
            .collect(),
        image_sizes: image_sizes(post),
        embeds: crate::embeds::from_post(post)
            .into_iter()
            .filter(|embed| viewer.link_previews || !matches!(embed, crate::embeds::Embed::Link(_)))
            .map(|mut embed| {
                if let crate::embeds::Embed::Permalink(quoted) = &mut embed {
                    if let Some(user) = users.get(&quoted.author_id) {
                        quoted.author = viewer.name(user).into();
                    }
                    let today = viewer.today();
                    (quoted.time, quoted.day, _) = when(quoted.create_at, viewer.zone, today);
                }
                embed
            })
            .collect(),
        priority: crate::priority::Shown::of(&post.metadata, viewer.user_id, |id| {
            viewer.name_of(id, users)
        })
        .map(|mut shown| {
            if shown.requested_ack && post.user_id == viewer.user_id {
                shown.waiting = not_acknowledged(post, &shown, users, viewer);
            }
            shown
        }),
        ..Default::default()
    }
}

/// Who the viewer's own post mentions by name and has not acknowledged it
/// (#1756): people loaded here, not the viewer, bots or deactivated
/// people. Group and channel-wide mentions name no one.
fn not_acknowledged(
    post: &ApiPost,
    shown: &crate::priority::Shown,
    users: &HashMap<String, User>,
    viewer: &Viewer<'_>,
) -> Vec<SharedString> {
    let names = crate::priority::mentioned_usernames(&post.message);
    if names.is_empty() {
        return Vec::new();
    }
    let mut waiting: Vec<(usize, SharedString)> = users
        .values()
        .filter(|user| {
            user.id != viewer.user_id
                && !user.is_bot
                && user.delete_at == 0
                && !shown.acks.iter().any(|ack| ack.user_id == user.id.as_str())
        })
        .filter_map(|user| {
            let at = names
                .iter()
                .position(|name| *name == user.username.to_lowercase())?;
            Some((at, viewer.name(user).into()))
        })
        .collect();
    waiting.sort_by_key(|(at, _)| *at);
    waiting.into_iter().map(|(_, name)| name).collect()
}

/// Post types drawn as ordinary messages: a normal post, a webhook's
/// attachments, and `/me`.
fn is_regular(kind: &str) -> bool {
    matches!(kind, "" | "slack_attachment" | "me")
}

fn has_content(post: &ApiPost) -> bool {
    !post.message.trim().is_empty()
        || !post.metadata.files.is_empty()
        || post
            .props
            .get("attachments")
            .and_then(|value| value.as_array())
            .is_some_and(|attachments| !attachments.is_empty())
}

fn is_system(kind: &str) -> bool {
    kind.starts_with("system_")
}

/// A system row: no author header, no reactions or actions, never the
/// viewer's own (so Up never edits it).
fn system_post(
    post: &ApiPost,
    text: String,
    activity: bool,
    change: bool,
    (time, day, date): (u16, SharedString, SharedString),
) -> Post {
    Post {
        id: post.id.clone().into(),
        kind: PostKind::System { activity, change },
        time,
        day,
        date,
        body: text.into(),
        ..Default::default()
    }
}

/// Whether a join or leave is the viewer's own: they joined or left, or
/// someone added or removed them, or they added or removed someone.
fn involves(post: &ApiPost, user_id: &str) -> bool {
    post.user_id == user_id
        || ["addedUserId", "removedUserId", "userId"]
            .iter()
            .any(|key| prop(post, key) == user_id)
}

/// A string prop, or empty.
fn prop<'a>(post: &'a ApiPost, key: &str) -> &'a str {
    post.props
        .get(key)
        .and_then(|value| value.as_str())
        .unwrap_or_default()
}

/// How a system message names someone: "You" for the viewer, then their
/// display name, then the username the post carries, then "Someone".
fn person(id: &str, username: &str, users: &HashMap<String, User>, viewer: &Viewer<'_>) -> String {
    if !id.is_empty() && id == viewer.user_id {
        return "You".into();
    }
    if username.is_empty() || users.contains_key(id) {
        viewer.name_of(id, users)
    } else {
        format!("@{username}")
    }
}

/// What a join, leave, add or remove did, worded as the web app does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verb {
    JoinChannel,
    JoinChannelAsGuest,
    LeaveChannel,
    AddToChannel,
    AddGuestToChannel,
    RemoveFromChannel,
    JoinTeam,
    LeaveTeam,
    AddToTeam,
    RemoveFromTeam,
}

impl Verb {
    fn of(kind: &str) -> Option<Self> {
        Some(match kind {
            "system_join_channel" => Self::JoinChannel,
            "system_guest_join_channel" => Self::JoinChannelAsGuest,
            "system_leave_channel" => Self::LeaveChannel,
            "system_add_to_channel" => Self::AddToChannel,
            "system_add_guest_to_chan" => Self::AddGuestToChannel,
            "system_remove_from_channel" => Self::RemoveFromChannel,
            "system_join_team" => Self::JoinTeam,
            "system_leave_team" => Self::LeaveTeam,
            "system_add_to_team" => Self::AddToTeam,
            "system_remove_from_team" => Self::RemoveFromTeam,
            _ => return None,
        })
    }

    /// The predicate after `names`, without the actor of an add. As in
    /// the web app, an add takes "were" for you or three or more people
    /// ("You were added", "Ada and Sam added"), a removal "was" for one
    /// other person.
    fn words(self, names: &[String]) -> &'static str {
        let you = matches!(names, [only] if only == "You");
        let were = you || names.len() > 1;
        let were_added = you || names.len() > 2;
        match self {
            Self::JoinChannel => "joined the channel",
            Self::JoinChannelAsGuest => "joined the channel as a guest",
            Self::LeaveChannel => "left the channel",
            Self::AddToChannel if were_added => "were added to the channel by",
            Self::AddToChannel => "added to the channel by",
            Self::AddGuestToChannel if were_added => "were added to the channel as a guest by",
            Self::AddGuestToChannel => "added to the channel as a guest by",
            Self::RemoveFromChannel if were => "were removed from the channel",
            Self::RemoveFromChannel => "was removed from the channel",
            Self::JoinTeam => "joined the team",
            Self::LeaveTeam => "left the team",
            Self::AddToTeam if were_added => "were added to the team by",
            Self::AddToTeam => "added to the team by",
            Self::RemoveFromTeam if were => "were removed from the team",
            Self::RemoveFromTeam => "was removed from the team",
        }
    }
}

/// One join, leave, add or remove: who it happened to and, for an add,
/// who did it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Activity {
    verb: Verb,
    who: String,
    by: Option<String>,
}

impl Activity {
    fn of(post: &ApiPost, users: &HashMap<String, User>, viewer: &Viewer<'_>) -> Option<Self> {
        let verb = Verb::of(&post.kind)?;
        let name = |id_key: &str, name_key: &str, fallback_id: &str| {
            let id = Some(prop(post, id_key))
                .filter(|id| !id.is_empty())
                .unwrap_or(fallback_id);
            person(id, prop(post, name_key), users, viewer)
        };
        let actor = || person(&post.user_id, prop(post, "username"), users, viewer);
        Some(match verb {
            Verb::AddToChannel | Verb::AddGuestToChannel | Verb::AddToTeam => Self {
                verb,
                who: name("addedUserId", "addedUsername", ""),
                by: Some(actor()),
            },
            Verb::RemoveFromChannel | Verb::RemoveFromTeam => Self {
                verb,
                who: name("removedUserId", "removedUsername", &post.user_id),
                by: None,
            },
            _ => Self {
                verb,
                who: actor(),
                by: None,
            },
        })
    }
}

/// "Ada", "Ada and Sam", "Ada, Sam and Lena", "Ada, Sam and 3 others".
fn name_list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first, second] => format!("{first} and {second}"),
        [first, second, third] => format!("{first}, {second} and {third}"),
        [first, second, rest @ ..] => format!("{first}, {second} and {} others", rest.len()),
    }
}

/// One sentence per kind of change, in the order they first happened, a
/// line each: "Ada, Sam and 3 others joined the channel.\nLena left the
/// channel."
fn activity_text(entries: &[Activity]) -> String {
    let mut groups: Vec<(Verb, Option<&str>, Vec<String>)> = Vec::new();
    for entry in entries {
        let by = entry.by.as_deref();
        let group = match groups
            .iter_mut()
            .position(|(verb, actor, _)| *verb == entry.verb && *actor == by)
        {
            Some(index) => &mut groups[index],
            None => {
                groups.push((entry.verb, by, Vec::new()));
                groups.last_mut().expect("just pushed")
            }
        };
        if !group.2.contains(&entry.who) {
            group.2.push(entry.who.clone());
        }
    }
    groups
        .iter()
        .map(|(verb, by, names)| {
            let words = verb.words(names);
            match by {
                Some(by) => format!("{} {words} {by}.", name_list(names)),
                None => format!("{} {words}.", name_list(names)),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The sentence for a system post other than a join or leave, in the web
/// app's wording; the server's own text for types Matty does not word
/// itself. `None` when there is nothing to say.
fn system_text(
    post: &ApiPost,
    users: &HashMap<String, User>,
    viewer: &Viewer<'_>,
) -> Option<String> {
    if let Some(activity) = Activity::of(post, users, viewer) {
        return Some(activity_text(&[activity]));
    }
    let actor = || person(&post.user_id, prop(post, "username"), users, viewer);
    let server_text = || Some(post.message.trim().to_string()).filter(|text| !text.is_empty());
    let change = |what: &str, old: &str, new: &str| {
        let (old, new) = (prop(post, old).trim(), prop(post, new).trim());
        match (old.is_empty(), new.is_empty()) {
            (true, true) => server_text(),
            (false, true) => Some(format!(
                "{} removed the channel {what} (was: {old})",
                actor()
            )),
            (true, false) => Some(format!("{} updated the channel {what} to: {new}", actor())),
            (false, false) => Some(format!(
                "{} updated the channel {what} from: {old} to: {new}",
                actor()
            )),
        }
    };
    match post.kind.as_str() {
        "system_header_change" => change("header", "old_header", "new_header"),
        "system_purpose_change" => change("purpose", "old_purpose", "new_purpose"),
        "system_displayname_change" => change("display name", "old_displayname", "new_displayname"),
        "system_channel_deleted" => Some(format!("{} archived the channel", actor())),
        "system_channel_restored" => Some(format!("{} unarchived the channel", actor())),
        _ => server_text(),
    }
}

/// A post shown on its own, as in search results: never a continuation.
pub fn listed_post(post: &ApiPost, users: &HashMap<String, User>, viewer: &Viewer<'_>) -> Post {
    let today = viewer.today();
    let stamp = when(post.create_at, viewer.zone, today);
    display_post(post, users, viewer, stamp)
}

/// [`listed_post`] for Saved, mentions and search, with a root's reply
/// count and Follow under it while collapsed reply threads are on, as
/// Mattermost's lists show them.
pub fn listed_with_replies(
    post: &ApiPost,
    users: &HashMap<String, User>,
    viewer: &Viewer<'_>,
) -> Post {
    let mut listed = listed_post(post, users, viewer);
    if viewer.collapsed_threads && post.root_id.is_empty() && post.reply_count > 0 {
        let today = viewer.today();
        listed.replies = Some(reply_summary(post, users, viewer, today));
    }
    listed.follow_message = follow_message(post, viewer, false);
    listed
}

/// Whether the user follows an unanswered root post, for its menu's Follow
/// message under collapsed reply threads; `None` where the menu offers no
/// follow: replies, answered roots (their footer's thread has it), system
/// and ephemeral posts.
fn follow_message(post: &ApiPost, viewer: &Viewer<'_>, ephemeral: bool) -> Option<bool> {
    (viewer.collapsed_threads
        && post.root_id.is_empty()
        && post.reply_count == 0
        && post.kind.is_empty()
        && !ephemeral)
        .then(|| post.is_following.unwrap_or(false))
}

/// A followed thread as the Threads view lists it (#124): its root post,
/// and a summary of its replies from the server's thread record.
pub fn thread_row(
    thread: &matty_sync::ThreadSummary,
    root: &ApiPost,
    channel_name: SharedString,
    users: &HashMap<String, User>,
    viewer: &Viewer<'_>,
) -> crate::threads::ThreadRow {
    let today = viewer.today();
    let (last_time, last_day, _) = when(thread.last_reply_at, viewer.zone, today);
    // Mattermost's Threads list leads with the root's author, who need not
    // have replied, then whoever replied last.
    let people: Vec<&User> = std::iter::once(&root.user_id)
        .chain(
            thread
                .participants
                .iter()
                .rev()
                .filter(|id| **id != root.user_id),
        )
        .filter_map(|id| users.get(id))
        .take(3)
        .collect();
    let participants = people.iter().map(|user| viewer.name(user).into()).collect();
    let participant_ids = people.iter().map(|user| user.id.clone().into()).collect();
    crate::threads::ThreadRow {
        channel_id: root.channel_id.clone().into(),
        thread: crate::right_pane::ThreadModel {
            channel_id: root.channel_id.clone().into(),
            channel_name,
            root: listed_post(root, users, viewer),
            following: true,
            reply_count: usize::try_from(thread.reply_count).unwrap_or(0),
            ..Default::default()
        },
        summary: crate::channel::ReplySummary {
            count: usize::try_from(thread.reply_count).unwrap_or(0),
            last_time,
            last_day,
            last_at: thread.last_reply_at,
            participants,
            participant_ids,
            following: true,
            unread_replies: usize::try_from(thread.unread_replies).unwrap_or(0),
            unread_mentions: usize::try_from(thread.unread_mentions).unwrap_or(0),
        },
    }
}

/// Minutes since local midnight, the day label the post falls under, and
/// the full date for the time's tooltip.
pub(crate) fn when(
    millis: i64,
    zone: &TimeZone,
    today: jiff::civil::Date,
) -> (u16, SharedString, SharedString) {
    let Ok(at) = Timestamp::from_millisecond(millis) else {
        return (0, "Today".into(), SharedString::default());
    };
    let local = at.to_zoned(zone.clone());
    let minutes =
        u16::try_from(i32::from(local.hour()) * 60 + i32::from(local.minute())).unwrap_or(0);
    let date = local.date();
    let day = if date == today {
        "Today".to_string()
    } else if today.yesterday().ok() == Some(date) {
        "Yesterday".to_string()
    } else if date.year() == today.year() {
        crate::clock::long_date(date, true, false)
    } else {
        crate::clock::long_date(date, false, true)
    };
    let full = crate::clock::long_date(date, true, true);
    (minutes, day.into(), full.into())
}

/// Reaction chips in the order each emoji was first used.
fn reactions(
    post: &ApiPost,
    me: &str,
    users: &HashMap<String, User>,
    names: NameFormat,
) -> Vec<PostReaction> {
    let mut chips: Vec<(String, PostReaction)> = Vec::new();
    for reaction in &post.metadata.reactions {
        // Others by name for the tooltip; people not loaded yet are left
        // out, as the field allows.
        let other = users
            .get(&reaction.user_id)
            .filter(|_| reaction.user_id != me);
        let name = other.map(|user| SharedString::from(display_name_as(user, names)));
        let username = other
            .filter(|user| !user.is_bot && user.delete_at == 0)
            .map(|user| SharedString::from(user.username.clone()));
        match chips
            .iter_mut()
            .find(|(name, _)| *name == reaction.emoji_name)
        {
            Some((_, chip)) => {
                chip.count += 1;
                chip.mine |= reaction.user_id == me;
                chip.users.extend(name);
                chip.usernames.extend(username);
            }
            None => chips.push((
                reaction.emoji_name.clone(),
                PostReaction {
                    emoji: emoji(&reaction.emoji_name).into(),
                    count: 1,
                    mine: reaction.user_id == me,
                    users: name.into_iter().collect(),
                    usernames: username.into_iter().collect(),
                },
            )),
        }
    }
    chips.into_iter().map(|(_, chip)| chip).collect()
}

/// The Mattermost name for what a reaction chip or the picker gives: a
/// glyph becomes its shortcode, `:name:` loses its colons.
pub fn emoji_name(emoji: &str) -> String {
    crate::emoji::name_of(emoji)
        .map(str::to_owned)
        .unwrap_or_else(|| emoji.trim_matches(':').to_string())
}

/// The glyph for a Mattermost emoji name, or `:name:` for custom emoji.
fn emoji(name: &str) -> String {
    crate::emoji::lookup(name)
        .map(str::to_owned)
        .unwrap_or_else(|| format!(":{name}:"))
}

/// The sizes the server measured for a post's images (`metadata.images`),
/// by URL, sorted so the list compares the same each time.
fn image_sizes(post: &ApiPost) -> Vec<(SharedString, u32, u32)> {
    let mut sizes: Vec<_> = post
        .metadata
        .images
        .iter()
        .filter_map(|(url, image)| {
            let width = u32::try_from(image.width).ok().filter(|w| *w > 0)?;
            let height = u32::try_from(image.height).ok().filter(|h| *h > 0)?;
            Some((SharedString::from(url.clone()), width, height))
        })
        .collect();
    sizes.sort();
    sizes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_and_removals_read_as_the_web_app_words_them() {
        let entry = |verb, who: &str, by: Option<&str>| Activity {
            verb,
            who: who.to_owned(),
            by: by.map(str::to_owned),
        };
        let add = |who: &[&str]| {
            activity_text(
                &who.iter()
                    .map(|who| entry(Verb::AddToChannel, who, Some("Ada")))
                    .collect::<Vec<_>>(),
            )
        };
        assert_eq!(add(&["You"]), "You were added to the channel by Ada.");
        assert_eq!(add(&["Sam"]), "Sam added to the channel by Ada.");
        assert_eq!(
            add(&["Sam", "Lena"]),
            "Sam and Lena added to the channel by Ada."
        );
        assert_eq!(
            add(&["Sam", "Lena", "Zed"]),
            "Sam, Lena and Zed were added to the channel by Ada."
        );
        let removed = |who: &str| activity_text(&[entry(Verb::RemoveFromTeam, who, None)]);
        assert_eq!(removed("You"), "You were removed from the team.");
        assert_eq!(removed("Sam"), "Sam was removed from the team.");
    }
    use crate::sidebar::ChannelKind;
    use matty_api::models::Reaction;

    fn post(id: &str, user: &str, at: i64, message: &str) -> ApiPost {
        ApiPost {
            id: id.into(),
            user_id: user.into(),
            create_at: at,
            message: message.into(),
            ..ApiPost::default()
        }
    }

    static KEYS: std::sync::LazyLock<MentionKeys> =
        std::sync::LazyLock::new(|| MentionKeys::username("arya"));

    static SAVED: std::sync::LazyLock<std::collections::HashSet<String>> =
        std::sync::LazyLock::new(Default::default);

    fn viewer(zone: &TimeZone) -> Viewer<'_> {
        Viewer {
            user_id: "me",
            keys: &KEYS,
            saved: &SAVED,
            zone,
            // 2026-11-04 12:00 UTC.
            now: Timestamp::from_second(1_793_793_600).unwrap(),
            link_previews: true,
            collapsed_threads: false,
            names: NameFormat::default(),
            join_leave: true,
            guest_tags: true,
        }
    }

    /// `posts` in the public channel "town", as [`viewer`] sees it in UTC.
    fn town(posts: &[ApiPost], users: &HashMap<String, User>) -> ChannelModel {
        let row = ChannelRow::new("c1", "town", ChannelKind::Public);
        channel_model(&row, Some(posts), users, &viewer(&TimeZone::UTC), None, &[])
    }

    const NOON: i64 = 1_793_793_600_000;

    #[test]
    fn thread_groups_follow_visible_neighbors_and_restart_after_a_gap() {
        let posts = [
            post("a", "sam", NOON, "One"),
            post("b", "sam", NOON + GROUP_MS, "Two"),
            post("c", "sam", NOON + 2 * GROUP_MS + 1, "Three"),
            post("d", "ada", NOON + 2 * GROUP_MS + 2, "Four"),
        ];
        let replies = thread_replies(&posts, &people(), &viewer(&TimeZone::UTC));
        assert_eq!(
            replies.iter().map(|p| p.continues).collect::<Vec<_>>(),
            [false, true, false, false]
        );
    }

    #[test]
    fn posts_get_names_times_days_and_groups() {
        let zone = TimeZone::UTC;
        let users = HashMap::from([(
            "ada".to_string(),
            User {
                id: "ada".into(),
                username: "ada".into(),
                first_name: "Ada".into(),
                last_name: "Lovelace".into(),
                ..User::default()
            },
        )]);
        let posts = [
            post("p1", "ada", NOON - 86_400_000, "yesterday"),
            post("p2", "ada", NOON - 60_000, "one"),
            post("p3", "ada", NOON, "two, hi @arya"),
            post("p4", "me", NOON + 60_000, "mine"),
            post("p5", "ghost", NOON + 120_000, "who"),
        ];
        let row = ChannelRow::new("c1", "town", ChannelKind::Public);
        let model = channel_model(&row, Some(&posts), &users, &viewer(&zone), Some(4000), &[]);
        let shown: Vec<_> = model
            .posts
            .iter()
            .map(|p| (p.author.as_ref(), p.day.as_ref(), p.continues))
            .collect();
        assert_eq!(
            shown,
            [
                ("Ada Lovelace", "Yesterday", false),
                ("Ada Lovelace", "Today", false),
                ("Ada Lovelace", "Today", true),
                ("Someone", "Today", false),
                ("Someone", "Today", false),
            ]
        );
        assert_eq!(model.posts[2].time, 12 * 60);
        // The time's tooltip names the full date, even under "Today".
        assert_eq!(model.posts[2].date, "Wednesday, November 4, 2026");
        assert_eq!(model.posts[0].date, "Tuesday, November 3, 2026");
        assert!(model.posts[2].mentions_me && !model.posts[1].mentions_me);
        assert!(model.posts[3].mine);
        assert_eq!(model.posts[3].status, PostStatus::Sent);
        assert_eq!(model.max_post_size, 4000);
        assert!(!model.loading);
    }

    #[test]
    fn listed_posts_carry_their_authors_tag() {
        let zone = TimeZone::UTC;
        let users = HashMap::from([(
            "bot".to_string(),
            User {
                id: "bot".into(),
                username: "system-bot".into(),
                is_bot: true,
                ..User::default()
            },
        )]);
        let from_bot = post("p1", "bot", NOON, "a reminder");
        let mut away = post("p2", "ghost", NOON, "away until Monday");
        away.kind = "system_auto_responder".into();
        let tags: Vec<_> = [from_bot, away, post("p3", "ghost", NOON, "hi")]
            .iter()
            .map(|post| listed_post(post, &users, &viewer(&zone)).tag)
            .collect();
        assert_eq!(
            tags,
            [
                Some(crate::profile::AuthorTag::Bot),
                Some(crate::profile::AuthorTag::AutoReply),
                None
            ]
        );
    }

    #[test]
    fn an_unsent_post_is_pending() {
        let mut sending = post("me:1", "me", NOON, "on its way");
        sending.pending_post_id = "me:1".into();
        let mut sent = post("p9", "me", NOON, "arrived");
        sent.pending_post_id = "me:0".into();
        let posts = [sent, sending];
        let model = town(&posts, &HashMap::new());
        assert_eq!(model.posts[0].status, PostStatus::Sent);
        assert_eq!(model.posts[1].status, PostStatus::Pending);
    }

    #[test]
    fn a_post_lists_its_files() {
        let mut p = post("p1", "ada", NOON, "the notes");
        for (id, deleted) in [("f1", 0), ("f2", 5)] {
            p.metadata.files.push(matty_api::models::FileInfo {
                id: id.into(),
                name: "notes.pdf".into(),
                size: 2048,
                width: 640,
                height: 400,
                delete_at: deleted,
                ..Default::default()
            });
        }
        let model = town(&[p], &HashMap::new());
        assert_eq!(
            model.posts[0].files,
            vec![PostFile {
                id: "f1".into(),
                name: "notes.pdf".into(),
                size: 2048,
                width: 640,
                height: 400,
                ..Default::default()
            }]
        );
    }

    #[test]
    fn no_snapshot_yet_is_loading() {
        let zone = TimeZone::UTC;
        let row = ChannelRow::new("c1", "town", ChannelKind::Public);
        let model = channel_model(&row, None, &HashMap::new(), &viewer(&zone), None, &[]);
        assert!(model.loading && model.posts.is_empty());
    }

    #[test]
    fn reactions_group_by_emoji_and_know_mine() {
        let mut p = post("p1", "ada", NOON, "x");
        for (user, emoji) in [("ada", "+1"), ("me", "+1"), ("ada", "partyparrot")] {
            p.metadata.reactions.push(Reaction {
                user_id: user.into(),
                post_id: "p1".into(),
                emoji_name: emoji.into(),
                ..Reaction::default()
            });
        }
        let users = HashMap::from([person("ada", "")]);
        let chips = reactions(&p, "me", &users, NameFormat::default());
        assert_eq!(chips.len(), 2);
        assert_eq!(
            (chips[0].emoji.as_ref(), chips[0].count, chips[0].mine),
            ("👍", 2, true)
        );
        assert_eq!(chips[0].users, ["ada"]);
        assert_eq!(chips[1].emoji.as_ref(), ":partyparrot:");
    }

    fn system(id: &str, kind: &str, user: &str, at: i64, props: &[(&str, &str)]) -> ApiPost {
        ApiPost {
            kind: kind.into(),
            props: props
                .iter()
                .map(|(key, value)| (key.to_string(), serde_json::Value::from(*value)))
                .collect(),
            ..post(id, user, at, "")
        }
    }

    fn person(id: &str, first: &str) -> (String, User) {
        (
            id.to_string(),
            User {
                id: id.into(),
                username: id.into(),
                first_name: first.into(),
                ..User::default()
            },
        )
    }

    fn shown(model: &ChannelModel) -> Vec<(PostKind, &str, bool)> {
        model
            .posts
            .iter()
            .map(|p| (p.kind.clone(), p.body.as_ref(), p.continues))
            .collect()
    }

    const ACTIVITY: PostKind = PostKind::System {
        activity: true,
        change: false,
    };
    const CHANGE: PostKind = PostKind::System {
        activity: false,
        change: false,
    };
    /// Someone else's header, purpose or name change (#1758).
    const THEIR_CHANGE: PostKind = PostKind::System {
        activity: false,
        change: true,
    };

    #[test]
    fn a_channel_of_only_system_posts_is_not_empty() {
        let users = HashMap::from([person("ada", "Ada")]);
        let posts = [system("s1", "system_join_channel", "ada", NOON, &[])];
        let model = town(&posts, &users);
        assert_eq!(
            shown(&model),
            [(ACTIVITY, "Ada joined the channel.", false)]
        );
        let post = &model.posts[0];
        assert!(!post.mine && post.reactions.is_empty() && post.author.is_empty());
    }

    #[test]
    fn hidden_joins_and_leaves_keep_the_viewers_own() {
        let zone = TimeZone::UTC;
        let users = HashMap::from([person("ada", "Ada"), person("me", "Me")]);
        let posts = [
            system("s1", "system_join_channel", "ada", NOON, &[]),
            system("s2", "system_join_channel", "me", NOON + 1, &[]),
            system(
                "s3",
                "system_add_to_channel",
                "ada",
                NOON + 2,
                &[("addedUserId", "me")],
            ),
        ];
        let row = ChannelRow::new("c1", "town", ChannelKind::Public);
        let hidden = Viewer {
            join_leave: false,
            guest_tags: true,
            ..viewer(&zone)
        };
        let model = channel_model(&row, Some(&posts), &users, &hidden, None, &[]);
        let ids: Vec<_> = model.posts.iter().map(|post| post.id.to_string()).collect();
        assert_eq!(ids, ["s2"]);
        assert_eq!(model.posts.len(), 1, "{:?}", model.posts[0].body);
    }

    #[test]
    fn joins_and_leaves_in_a_row_combine() {
        let users = HashMap::from([
            person("ada", "Ada"),
            person("sam", "Sam"),
            person("lena", "Lena"),
            person("jonas", "Jonas"),
            person("priya", "Priya"),
        ]);
        let mut posts: Vec<ApiPost> = ["ada", "sam", "lena", "jonas", "priya"]
            .iter()
            .enumerate()
            .map(|(index, user)| {
                let at = NOON + index as i64 * 60_000;
                system(&format!("j{index}"), "system_join_channel", user, at, &[])
            })
            .collect();
        // Someone the client has not loaded yet is named from the post.
        posts.push(system(
            "l1",
            "system_leave_channel",
            "zed",
            NOON + 400_000,
            &[("username", "zed")],
        ));
        posts.push(system(
            "a1",
            "system_add_to_channel",
            "ada",
            NOON + 500_000,
            &[("addedUserId", "me"), ("addedUsername", "arya")],
        ));
        // The same person joining twice is named once.
        posts.push(system(
            "j9",
            "system_join_channel",
            "sam",
            NOON + 600_000,
            &[],
        ));
        let model = town(&posts, &users);
        assert_eq!(
            shown(&model),
            [(
                ACTIVITY,
                "Ada, Sam and 3 others joined the channel.\n@zed left the channel.\n\
                 You were added to the channel by Ada.",
                false
            )]
        );
        // The row sits where the first change happened.
        assert_eq!(model.posts[0].id, "j0");
        assert_eq!(model.posts[0].time, 12 * 60);
    }

    #[test]
    fn name_lists_shorten_past_three() {
        let names = |n: usize| -> Vec<String> {
            ["A", "B", "C", "D", "E"][..n]
                .iter()
                .map(|name| name.to_string())
                .collect()
        };
        assert_eq!(name_list(&names(1)), "A");
        assert_eq!(name_list(&names(2)), "A and B");
        assert_eq!(name_list(&names(3)), "A, B and C");
        assert_eq!(name_list(&names(5)), "A, B and 3 others");
    }

    #[test]
    fn removals_agree_with_their_count() {
        let users = HashMap::from([person("ada", "Ada"), person("sam", "Sam")]);
        let remove = |id: &str, who: &str, at: i64| {
            system(
                id,
                "system_remove_from_channel",
                "me",
                at,
                &[("removedUserId", who)],
            )
        };
        let one = [remove("r1", "ada", NOON)];
        let model = town(&one, &users);
        assert_eq!(model.posts[0].body, "Ada was removed from the channel.");
        let two = [remove("r1", "ada", NOON), remove("r2", "sam", NOON + 1)];
        let model = town(&two, &users);
        assert_eq!(
            model.posts[0].body,
            "Ada and Sam were removed from the channel."
        );
    }

    #[test]
    fn other_system_posts_are_worded_and_break_runs() {
        let users = HashMap::from([person("ada", "Ada"), person("sam", "Sam")]);
        let posts = [
            post("p1", "ada", NOON, "one"),
            system("s1", "system_join_channel", "sam", NOON + 1_000, &[]),
            // A message ends the run of joins; the next join starts a row.
            post("p2", "ada", NOON + 2_000, "two"),
            system(
                "s2",
                "system_header_change",
                "sam",
                NOON + 3_000,
                &[("old_header", "Old"), ("new_header", "New")],
            ),
            post("p3", "ada", NOON + 4_000, "three"),
            system(
                "s3",
                "system_purpose_change",
                "sam",
                NOON + 5_000,
                &[("old_purpose", "Ship it")],
            ),
            system(
                "s4",
                "system_displayname_change",
                "ada",
                NOON + 6_000,
                &[("old_displayname", ""), ("new_displayname", "Town")],
            ),
            system("s5", "system_join_channel", "ada", NOON + 7_000, &[]),
            post("p4", "ada", NOON + 8_000, "four"),
            post("p5", "ada", NOON + 9_000, "five"),
        ];
        let model = town(&posts, &users);
        assert_eq!(
            shown(&model),
            [
                (PostKind::Regular, "one", false),
                (ACTIVITY, "Sam joined the channel.", false),
                (PostKind::Regular, "two", false),
                (
                    THEIR_CHANGE,
                    "Sam updated the channel header from: Old to: New",
                    false
                ),
                (PostKind::Regular, "three", false),
                (
                    THEIR_CHANGE,
                    "Sam removed the channel purpose (was: Ship it)",
                    false
                ),
                (
                    THEIR_CHANGE,
                    "Ada updated the channel display name to: Town",
                    false
                ),
                (ACTIVITY, "Ada joined the channel.", false),
                (PostKind::Regular, "four", false),
                (PostKind::Regular, "five", true),
            ]
        );
    }

    #[test]
    fn a_day_change_splits_combined_activity() {
        let users = HashMap::from([person("ada", "Ada"), person("sam", "Sam")]);
        let posts = [
            system("s1", "system_join_channel", "ada", NOON - 86_400_000, &[]),
            system("s2", "system_join_channel", "sam", NOON, &[]),
        ];
        let model = town(&posts, &users);
        let days: Vec<_> = model.posts.iter().map(|p| p.day.as_ref()).collect();
        assert_eq!(days, ["Yesterday", "Today"]);
    }

    #[test]
    fn unknown_system_types_use_the_servers_text() {
        let mut known = system("s1", "system_change_chan_privacy", "ada", NOON, &[]);
        known.message = "This channel has been converted to a Private Channel.".into();
        let silent = system("s2", "system_ephemeral", "ada", NOON + 1, &[]);
        let posts = [known, silent];
        let model = town(&posts, &HashMap::new());
        assert_eq!(
            shown(&model),
            [(
                CHANGE,
                "This channel has been converted to a Private Channel.",
                false
            )]
        );
    }

    #[test]
    fn plugin_posts_with_text_read_as_messages() {
        let mut empty = post("p0", "ada", NOON - 1, "");
        empty.kind = "custom_calls".into();
        let mut poll = post("p1", "ada", NOON, "Poll: lunch?");
        poll.kind = "custom_matterpoll".into();
        let mut hook = post("p2", "ada", NOON + 1, "");
        hook.kind = "slack_attachment".into();
        let mut me = post("p3", "ada", NOON + 2, "waves");
        me.kind = "me".into();
        let posts = [empty, poll, hook, me];
        let model = town(&posts, &HashMap::new());
        let kinds: Vec<_> = model.posts.iter().map(|p| p.kind.clone()).collect();
        assert_eq!(
            kinds,
            [
                PostKind::Unsupported("custom_calls".into()),
                PostKind::Regular,
                PostKind::Regular,
                PostKind::Regular,
            ]
        );
        assert_eq!(model.posts[1].body, "Poll: lunch?");
        // An unsupported post still has its author and groups like any other.
        assert_eq!(model.posts[0].author, "Someone");
        assert!(model.posts[1].continues);
    }

    fn people() -> HashMap<String, User> {
        ["ada", "sam", "lena", "jonas"]
            .into_iter()
            .map(|id| {
                let mut name = id.to_string();
                name[..1].make_ascii_uppercase();
                person(id, &name)
            })
            .collect()
    }

    fn reply_to(id: &str, user: &str, at: i64, root: &str) -> ApiPost {
        ApiPost {
            root_id: root.into(),
            ..post(id, user, at, &format!("reply {id}"))
        }
    }

    /// #123, collapsed reply threads off: a reply names its root above it
    /// ("Commented on Ada's message: …") unless the row above is already in
    /// that thread, starts its own run, and opens its root's thread. A root
    /// the posts leave out comes from `roots`.
    #[test]
    fn replies_show_inline_with_what_they_answer() {
        let zone = TimeZone::UTC;
        let row = ChannelRow::new("c1", "town", ChannelKind::Public);
        let old = post(
            "old",
            "ada",
            NOON - 86_400_000,
            "The **old** plan\nwith two lines",
        );
        let posts = [
            post("root", "sam", NOON, "Lunch at 12?"),
            reply_to("r1", "lena", NOON + 1, "root"),
            reply_to("r2", "lena", NOON + 2, "root"),
            post("other", "lena", NOON + 3, "Unrelated"),
            reply_to("r3", "lena", NOON + 4, "root"),
            reply_to("r4", "lena", NOON + 5, "old"),
            reply_to("r5", "jonas", NOON + 6, "gone"),
        ];
        let model = channel_model(
            &row,
            Some(&posts),
            &people(),
            &viewer(&zone),
            None,
            std::slice::from_ref(&old),
        );
        let context: Vec<_> = model
            .posts
            .iter()
            .map(|p| {
                p.reply_to
                    .as_ref()
                    .map(|c| format!("{}: {}", c.author, c.excerpt))
            })
            .collect();
        assert_eq!(
            context,
            [
                None,
                // Right under its root: no need to name it.
                None,
                None,
                None,
                Some("Sam: Lunch at 12?".into()),
                Some("Ada: The old plan with two lines".into()),
                // The root is not cached: nothing to name.
                None,
            ]
        );
        let continues: Vec<_> = model.posts.iter().map(|p| p.continues).collect();
        assert_eq!(continues, [false, false, true, true, false, false, false]);
        assert_eq!(model.posts[5].thread_root(), "old");
        assert_eq!(model.posts[0].thread_root(), "root");
        assert!(model.posts.iter().all(|p| p.replies.is_none()));
    }

    /// Like Mattermost's Threads list, a row's faces start with the root's
    /// author even when they never replied.
    #[test]
    fn a_thread_row_leads_with_the_roots_author() {
        let zone = TimeZone::UTC;
        let thread = matty_sync::ThreadSummary {
            id: "root".into(),
            channel_id: "c1".into(),
            reply_count: 3,
            last_reply_at: NOON,
            last_viewed_at: 0,
            unread_replies: 0,
            unread_mentions: 0,
            participants: vec!["lena".into(), "sam".into(), "jonas".into()],
        };
        let root = post("root", "sam", NOON, "Lunch at 12?");
        let row = thread_row(&thread, &root, "town".into(), &people(), &viewer(&zone));
        assert_eq!(row.summary.participant_ids, ["sam", "jonas", "lena"]);
    }

    /// #123, collapsed reply threads on: replies stay in their thread and a
    /// root with replies gets the footer from what sync knows of them.
    #[test]
    fn collapsed_threads_give_roots_a_reply_footer() {
        let zone = TimeZone::UTC;
        let row = ChannelRow::new("c1", "town", ChannelKind::Public);
        let user = |id: &str| User {
            id: id.into(),
            ..User::default()
        };
        let root = ApiPost {
            reply_count: 3,
            last_reply_at: NOON + 60_000 * 13,
            participants: vec![user("ada"), user("lena"), user("jonas"), user("sam")],
            is_following: Some(true),
            ..post("root", "sam", NOON, "Lunch at 12?")
        };
        // The server threads an integration's ephemeral answer to a button
        // under the post with the button.
        let answer = ApiPost {
            kind: "system_ephemeral".into(),
            ..reply_to("e1", "ada", NOON + 3, "root")
        };
        let posts = [
            root,
            reply_to("r1", "lena", NOON + 1, "root"),
            post("plain", "ada", NOON + 2, "No replies here"),
            answer,
        ];
        let viewer = Viewer {
            collapsed_threads: true,
            ..viewer(&zone)
        };
        let model = channel_model(&row, Some(&posts), &people(), &viewer, None, &[]);
        let ids: Vec<_> = model.posts.iter().map(|p| p.id.as_ref()).collect();
        assert_eq!(ids, ["root", "plain", "e1"]);
        let footer = model.posts[0].replies.as_ref().expect("a footer");
        assert_eq!(footer.count, 3);
        // Everyone, newest first: the footer shows a few and counts the rest.
        assert_eq!(footer.participants, ["Sam", "Jonas", "Lena", "Ada"]);
        assert_eq!(footer.participant_ids, ["sam", "jonas", "lena", "ada"]);
        assert_eq!(
            (footer.last_time, footer.last_day.as_ref()),
            (12 * 60 + 13, "Today")
        );
        assert!(footer.following);
        assert!(model.posts[1].replies.is_none());
    }

    /// A post an AI agent wrote carries the sparkle's tooltip: the agent's
    /// own post says so, one posted for it names who posted it.
    #[test]
    fn ai_generated_posts_say_who_posted_them() {
        let mut own = post("own", "agent", NOON, "Summary");
        own.props.insert("ai_generated_by".into(), "agent".into());
        let mut relayed = post("relayed", "ada", NOON, "Summary");
        relayed
            .props
            .insert("ai_generated_by".into(), "agent".into());
        relayed
            .props
            .insert("ai_generated_by_username".into(), "copilot".into());
        assert_eq!(ai_generated(&own).as_deref(), Some("AI-generated"));
        assert_eq!(
            ai_generated(&relayed).as_deref(),
            Some("Message posted by @copilot")
        );
        assert_eq!(ai_generated(&post("plain", "ada", NOON, "Hi")), None);
        // Each starts a run of its own, so its mark shows.
        let posts = [post("first", "ada", NOON - 1, "Hi"), relayed];
        let model = town(&posts, &people());
        assert!(!model.posts[1].continues);
    }

    /// A webhook's post carries the name the integration chose, and does
    /// not run on from its creator's own posts.
    #[test]
    fn webhook_posts_show_the_name_the_integration_chose() {
        let hooked = |id: &str, at: i64, name: &str| {
            let mut post = post(id, "ada", at, "Deploy finished");
            post.props.insert("from_webhook".into(), "true".into());
            post.props.insert("override_username".into(), name.into());
            post
        };
        let mut forged = post("forged", "ada", NOON + 3, "Not a webhook");
        forged
            .props
            .insert("override_username".into(), "ci-bot".into());
        let posts = [
            post("own", "ada", NOON, "Morning"),
            hooked("hook", NOON + 1, "ci-bot"),
            {
                let mut post = hooked("hook2", NOON + 2, "ci-bot");
                post.props.insert(
                    "override_icon_url".into(),
                    "https://ci.example.com/bot.png".into(),
                );
                post
            },
            forged,
        ];
        let model = town(&posts, &people());
        let shown: Vec<_> = model
            .posts
            .iter()
            .map(|p| (p.author.as_ref(), p.continues))
            .collect();
        assert_eq!(
            shown,
            [
                ("Ada", false),
                ("ci-bot", false),
                ("ci-bot", false),
                ("Ada", false)
            ]
        );
        // Its avatar is the webhook's, not its creator's picture.
        assert_eq!(model.posts[0].webhook, None);
        assert_eq!(
            model.posts[1].webhook,
            Some(crate::webhooks::Webhook::default())
        );
        assert_eq!(
            model.posts[2]
                .webhook
                .as_ref()
                .and_then(|w| w.icon_url.as_deref()),
            Some("https://ci.example.com/bot.png")
        );
        assert_eq!(model.posts[3].webhook, None);
    }

    #[test]
    fn reactions_go_back_to_the_server_by_name() {
        assert_eq!(emoji_name("👍"), "+1");
        assert_eq!(emoji_name(":partyparrot:"), "partyparrot");
        assert_eq!(emoji_name("tada"), "tada");
    }

    #[test]
    fn names_follow_the_chosen_format() {
        let user = User {
            username: "ada".into(),
            first_name: "Ada".into(),
            last_name: "Lovelace".into(),
            nickname: "Countess".into(),
            ..User::default()
        };
        assert_eq!(display_name_as(&user, NameFormat::Username), "ada");
        assert_eq!(display_name_as(&user, NameFormat::FullName), "Ada Lovelace");
        assert_eq!(
            display_name_as(&user, NameFormat::NicknameFullName),
            "Countess"
        );
        let bare = User {
            username: "sam".into(),
            ..User::default()
        };
        for format in [
            NameFormat::Username,
            NameFormat::FullName,
            NameFormat::NicknameFullName,
        ] {
            assert_eq!(display_name_as(&bare, format), "sam");
        }
    }
}
