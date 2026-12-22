//! The app's side of sync: owns the [`SyncHandle`] and turns change sets
//! into the view models the window hands its views. Nothing here draws,
//! blocks, or touches the disk; the database lives on the sync thread.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use web_time::Instant;

use gpui_kit::SharedString;
use matty_api::models::{Channel, ChannelMember, ChannelStats, User};
use matty_api::{ApiError, Client, ProbeError, ServerCapabilities};
use matty_sync::{
    ChangeSet, Command, Connection, ImageSize, SidebarChannel, SidebarSection, SyncHandle,
    TeamWithUnreads, UploadState,
};

use crate::attachments::{AttachmentStatus, Upload, UploadSource};
use crate::channel::{ChannelModel, Post};
use crate::login::{PasswordSignIn, SignInFailure, SignInMethods, SsoProvider};
use crate::main_window::ConnectionState;
use crate::profile::UserProfile;
use crate::settings::SavedAccount;
use crate::sidebar::{Category, ChannelKind, ChannelRow, DEFAULT_CHANNEL, Presence};

mod extras;
mod popout;
mod teams;
#[cfg(test)]
mod thread_unread_tests;

use teams::TeamRows;

/// The admin's custom profile fields, and the user's values by field id.
pub type OwnAttributes = (
    Arc<[matty_api::models::ProfileField]>,
    Arc<HashMap<String, serde_json::Value>>,
);

/// A running sync engine and what the window last heard from it.
type TeamChannelIndex = (Arc<[SidebarSection]>, HashMap<String, (usize, usize)>);

pub struct Live {
    sync: SyncHandle,
    /// The team the sidebar shows: the first in the user's order until
    /// they pick another.
    team: Option<String>,
    teams: Vec<TeamWithUnreads>,
    /// The server's address, for message links.
    server: String,
    sections: HashMap<String, Arc<[SidebarSection]>>,
    /// Per-team O(1) index rebuilt lazily when `sections`'s `Arc` changes.
    channel_index: std::cell::RefCell<HashMap<String, TeamChannelIndex>>,
    /// Each team's channel rows for the quick switcher, with the sections
    /// they came from: rebuilt only when that team's sidebar changes
    /// (#793).
    switcher_rows: std::cell::RefCell<HashMap<String, TeamRows>>,
    presence: HashMap<String, Presence>,
    /// When each person was last active, from the statuses sync fetched
    /// (a live status change leaves it out), in milliseconds since the
    /// epoch.
    last_active: HashMap<String, i64>,
    /// People's custom profile attributes, once loaded for their profile.
    attributes: HashMap<String, Arc<[matty_api::models::ProfileAttribute]>>,
    /// The people whose attributes were asked for, so each is asked once.
    asked_attributes: std::cell::RefCell<std::collections::HashSet<String>>,
    /// The license shows custom profile attributes.
    profile_attributes: bool,
    /// The user's own status is Out of office, which holds notifications
    /// back like Do not disturb; the presence dot shows it as offline.
    out_of_office: bool,
    /// The signed-in user's id and username.
    me: (String, String),
    /// The user's own status at sign-in, when they set Away, Do not
    /// disturb or Offline themselves; `None` until the server says.
    manual_status: Option<Option<Presence>>,
    /// The account's "auto_reset_manual_status" choice: always go back to
    /// online, never ask, or not chosen; `None` until preferences arrive.
    auto_reset: Option<Option<bool>>,
    /// The sign-in check on a manual status ran.
    reset_checked: bool,
    /// The user's notification preferences and what counts as mentioning
    /// them, from their `notify_props`.
    prefs: matty_notify::UserPrefs,
    /// The user's own `notify_props`, the whole map, for Preferences to
    /// edit and send back.
    notify_props: HashMap<String, String>,
    /// Everyone whose posts have been on screen.
    users: HashMap<String, User>,
    /// The channel on screen and its latest posts snapshot.
    open: Option<ChannelRow>,
    posts: Option<Arc<[matty_api::models::Post]>>,
    /// What the last few channels left showed, newest last, so one opened
    /// again draws its messages in its first frame rather than loading
    /// rows until sync sends them, a frame or more later.
    recent: Vec<(String, Recent)>,
    /// Every command sent, for tests to see where an action went.
    #[cfg(test)]
    pub(crate) sent: std::cell::RefCell<Vec<Command>>,
    /// The channel asked for at launch, before the sidebar has its row
    /// ([`Self::open_early`]), and what sync has sent of it so far.
    early: Option<Early>,
    max_post_size: Option<usize>,
    /// Move Thread's settings, when the server has it on.
    move_threads: Option<matty_api::capabilities::MoveThreads>,
    /// The server has content flagging (licensed); each team turns it on.
    content_flagging: bool,
    /// Conversations may include people from other servers
    /// (`EnableSharedChannelsDMs`).
    shared_channel_dms: bool,
    /// The server keeps direct and group messages within teams
    /// (`RestrictDirectMessage` "team").
    dms_within_team: bool,
    /// Conversations whose people share no team with the user, by id,
    /// as the server last said (`channels/{id}/common_teams`).
    unshared: HashMap<String, bool>,
    /// See [`matty_api::capabilities::ServerCapabilities::primary_team`].
    primary_team: Option<String>,
    /// See [`Live::open_on_team`].
    first_team: Option<String>,
    /// See [`matty_api::capabilities::ServerCapabilities::synced_profile`].
    synced_profile: matty_api::capabilities::SyncedProfile,
    /// What the server's config allows, before [`Self::user_features`]
    /// applies the user's roles.
    server_features: Option<crate::priority::Features>,
    /// The user's own roles make them a guest (`system_guest`).
    me_guest: bool,
    /// What reporting asks, by team; none where it is off.
    flagging: HashMap<String, Option<Arc<matty_api::models::FlagConfig>>>,
    /// Teams already asked about.
    asked_flagging: std::cell::RefCell<std::collections::HashSet<String>>,
    /// The thread in the right pane: its root, and its posts once sync
    /// has published them (root first).
    thread: Option<(String, Option<Arc<[matty_api::models::Post]>>)>,
    /// The posts of the last few threads closed, root first, and whether
    /// older replies were left to page in, newest last, so a thread opened
    /// again shows its replies in its first frame rather than its root
    /// alone until sync sends them.
    recent_threads: Vec<(String, Arc<[matty_api::models::Post]>, bool)>,
    /// Whether the open thread has older replies to page in, and whether
    /// the last page failed (#122).
    thread_pages: (bool, bool),
    /// When the user had last read the open thread, if it had unread
    /// replies when it opened or got some while nobody saw it: the pane's
    /// "New messages" line goes above the first reply after it, as in
    /// Mattermost.
    thread_read_at: Option<i64>,
    /// Whether the open thread was looked up in the followed threads, which
    /// can come after it opened.
    thread_looked_up: bool,
    /// The thread the user sees while a change applies
    /// ([`Self::apply_seeing`]).
    seen_thread: Option<String>,
    /// The roots of the open channel's replies that its posts leave out,
    /// for the "Commented on" line (#123).
    reply_roots: Arc<[matty_api::models::Post]>,
    /// The shown team's followed threads and their root posts, for the
    /// Threads view and the sidebar's count (#124).
    thread_list: Option<ThreadList>,
    /// Whether the server lets users choose collapsed reply threads, and
    /// whether they are on for the user, once each is known (#157).
    threads_choice: Option<bool>,
    threads_on: Option<bool>,
    /// Whether link previews show (#187); until sync says, they do.
    link_previews: bool,
    /// How many direct and group messages the sidebar shows (#619), from
    /// the user's `sidebar_settings/limit_visible_dms_gms`.
    dm_limit: usize,
    /// The account's own number, if it chose one.
    dm_limit_chosen: Option<usize>,
    /// The number while it has not, from settings.
    dm_limit_unset: usize,
    /// The archived channels Browse listed, to open by (#965).
    archived: HashMap<String, ChannelRow>,
    /// Whether unread channels gather in an Unreads section (#966), from
    /// the user's `sidebar_settings/show_unread_section`.
    unread_section: bool,
    /// The account's own Unreads choice, if it made one.
    unread_section_chosen: Option<bool>,
    /// The server's default for accounts that never chose
    /// (`ExperimentalGroupUnreadChannels`).
    unread_section_default: bool,
    /// The channel opened while unread: it stays in Unreads, read, until
    /// another opens, as in the web app.
    kept_unread: Option<SharedString>,
    /// Whether joins and leaves show (#967), from the user's
    /// `advanced_settings/join_leave`.
    join_leave: bool,
    /// The account's own join/leave choice, if it made one.
    join_leave_chosen: Option<bool>,
    /// The server's default for accounts that never chose
    /// (`EnableJoinLeaveMessageByDefault`).
    join_leave_default: bool,
    /// The server shows guest tags (not `HideGuestTags`).
    guest_tags: bool,
    /// Each team's admins, once asked for, for the Team Admin tag on
    /// profile cards; an empty set while the answer is on its way.
    team_admins: HashMap<String, std::collections::HashSet<String>>,
    /// How people's names read (#156), from settings.
    names: crate::settings::NameFormat,
    /// How dates read (#2042), as the transcript last wrote them.
    date_style: crate::clock::DateStyle,
    /// The rail counts `@channel`, `@all` and `@here` in muted channels,
    /// from settings.
    count_muted_wide: bool,
    /// Words that notify in one channel only (#1769), highlighted in that
    /// channel's messages and threads (#1770); from settings.
    channel_words: Vec<(String, Vec<String>)>,
    /// Not connected: an open channel with no posts may just not be saved
    /// here yet (#163).
    offline: bool,
    /// The WebSocket's last state.
    socket: Option<matty_api::ws::ConnectionState>,
    /// The account did not load, and sync is trying again.
    load_failed: bool,
    zone: jiff::tz::TimeZone,
    /// The posts the channel view shows now, to send it only what changed.
    shown: Option<Vec<Post>>,
    /// The names of the user groups the user is in, whose `@name` mentions
    /// them (#1057).
    my_groups: Vec<String>,
    /// When the user last viewed the open channel before opening it, if it
    /// was unread then: the "New messages" line goes above the first
    /// message after it, and stays until another channel opens.
    unread_since: Option<i64>,
    /// When the user last viewed the open channel before opening it,
    /// read or not (#2038).
    viewed_before: Option<i64>,
    /// The open channel's posts couldn't load.
    posts_failed: bool,
    /// The post the "New messages" line sat above in what was last shown.
    shown_unread: Option<SharedString>,
    /// Ephemeral messages and interactive messages' waiting actions (#211).
    interactive: crate::interactive::Session,
    /// The open channel's sends that failed and wait for Retry or Delete;
    /// their rows read "Not sent" and why.
    failed: HashMap<String, Option<SharedString>>,
    /// Per channel, sends still waiting to go.
    queued: HashMap<String, usize>,
    /// Per channel, every unsent message, failed ones included, oldest
    /// first, for the outbox list (#2158).
    outbox: HashMap<String, Arc<[matty_sync::Outgoing]>>,
    /// The open channel as stored, the user's membership, and its counts
    /// once fetched.
    channel: Option<Arc<Channel>>,
    member: Option<Arc<ChannelMember>>,
    stats: Option<Arc<ChannelStats>>,
    /// The last counts heard for each channel, so a channel opened again
    /// shows its member and pinned counts in its first frame, before the
    /// fresh ones come.
    known_stats: HashMap<String, Arc<ChannelStats>>,
    /// The open channel's full member list once Channel info asked for it
    /// (#208): its people's ids, admins first, and which are admins.
    members: Option<Members>,
    /// Who is typing in the open channel, and since when.
    typing: Vec<(String, Instant)>,
    /// Who is typing a reply in the open thread, and since when (#137).
    thread_typing: Vec<(String, Instant)>,
    /// Who is typing a message in each channel, open or not, and since
    /// when: the sidebar's rows show it.
    channel_typing: HashMap<String, Vec<(String, Instant)>>,
    /// A channel sync made ready (joined, created, a new direct message)
    /// that the sidebar has yet to show.
    ready: Option<String>,
    /// The search on screen and its results once they come.
    search: Option<(String, Option<Arc<[matty_api::models::Post]>>)>,
    /// The search's last page asked for, whether another may follow, and
    /// whether it is on its way.
    search_page: (u32, bool, bool),
    /// The files the search on screen found (#207).
    search_files: Arc<[matty_api::models::FileInfo]>,
    /// Searches cover every team the user is on, not just the shown one.
    search_all_teams: bool,
    /// The channel Channel files lists, and its files once they came
    /// (#208).
    channel_files: Option<(String, Option<Arc<[matty_api::models::FileInfo]>>)>,
    /// The saved, pinned or mentions listing on screen and its posts once
    /// they come (#130–#132).
    listing: Option<(matty_sync::Listing, Option<Arc<[matty_api::models::Post]>>)>,
    /// The ids of the posts the user saved.
    saved: std::collections::HashSet<String>,
    /// The composer's files, by the tray's id: where each goes and its
    /// server id once up.
    uploads: HashMap<String, UploadJob>,
    /// Image files' thumbnails by file id, and those asked for.
    thumbnails: HashMap<String, Arc<gpui_kit::Image>>,
    asked_thumbnails: std::collections::HashSet<String>,
    /// Image files whose preview and file both failed to load.
    missing_images: std::collections::HashSet<String>,
    /// Image files' originals, kept for Copy image, and the files Copy
    /// image waits for (its original is on its way).
    originals: HashMap<String, Arc<gpui_kit::Image>>,
    copying: std::collections::HashSet<String>,
    /// Roles' permissions as the server sent them, by role name, and the
    /// names already asked for (#208).
    roles: HashMap<String, Vec<String>>,
    asked_roles: std::collections::HashSet<String>,
    /// The user's team roles by team id, once loaded, and whether they
    /// were asked for (#208).
    team_roles: Option<HashMap<String, matty_api::models::TeamMember>>,
    asked_team_roles: bool,
    /// The server's name, for the terms of service.
    site_name: SharedString,
    /// The license shows channel banners.
    channel_banners: bool,
    /// Images from outside the server, in cards and inline, shared with
    /// the views (#159).
    remote_images: crate::remote_images::RemoteImages,
    /// Full-size images for the lightbox, by file id, once fetched.
    full_images: HashMap<String, Arc<gpui_kit::Image>>,
    /// Profile pictures, custom emoji images and team icons, shared with
    /// the views (#153).
    avatars: crate::avatars::Avatars,
    emoji_images: crate::avatars::EmojiImages,
    team_icons: crate::avatars::TeamIcons,
    /// The server's custom emoji by name, shared with the views.
    custom_emoji: crate::emoji::CustomEmoji,
    channel_names: crate::links::ChannelNames,
    /// Which windows hold each channel and thread open (#222).
    views: popout::OpenViews,
    /// The open channel's bookmarks and App bindings, and this view's App
    /// calls (#226).
    extras: extras::Extras,
}

/// One tray file on its way to the server.
#[derive(Clone, Debug)]
pub struct UploadJob {
    pub channel_id: String,
    pub name: String,
    pub source: crate::attachments::UploadSource,
    file_id: Option<String>,
    /// Waiting on this computer for the connection (#194): it goes with
    /// its post through the outbox, or uploads once back online.
    queued: Option<PathBuf>,
}

impl UploadJob {
    pub fn new(
        channel_id: impl Into<String>,
        name: impl Into<String>,
        source: crate::attachments::UploadSource,
    ) -> Self {
        Self {
            channel_id: channel_id.into(),
            name: name.into(),
            source,
            file_id: None,
            queued: None,
        }
    }
}

/// Who is typing in each channel, by name.
pub type TypingByChannel = HashMap<SharedString, Vec<SharedString>>;

/// How long a typing notice lasts without another.
pub const TYPING_FOR: Duration = Duration::from_secs(5);

/// A channel's full member list (#208).
#[derive(Debug)]
struct Members {
    /// Its people, in the server's order: admins first.
    user_ids: Vec<String>,
    /// The ids of its admins.
    admins: std::collections::HashSet<String>,
}

/// The channel header's text and counts.
#[derive(Debug, PartialEq)]
pub struct Details {
    pub header: Option<SharedString>,
    pub purpose: Option<SharedString>,
    /// See [`crate::channel::ChannelModel::created`].
    pub created: Option<SharedString>,
    pub members: usize,
    pub pinned: usize,
    pub files: usize,
    pub guests: usize,
    /// See [`crate::channel::ChannelModel::timezones`].
    pub timezones: usize,
    /// See [`crate::channel::ChannelModel::rights`].
    pub rights: crate::channel::ChannelRights,
    /// See [`crate::channel::ChannelModel::delete_others`].
    pub delete_others: bool,
    /// The bookmarks bar, where the server has bookmarks (#226).
    pub bookmarks: Option<crate::bookmarks::BookmarksModel>,
    /// What installed Apps add to the channel (#226).
    pub apps: crate::apps::ChannelApps,
}

/// `posts` with `changed` in place of the post it edits, or without it
/// once deleted; `None` when `posts` doesn't hold it. The listing's Follow
/// state, which edits don't carry, stays.
fn patched_posts(
    posts: &[matty_api::models::Post],
    changed: &matty_api::models::Post,
) -> Option<Arc<[matty_api::models::Post]>> {
    if !posts.iter().any(|post| post.id == changed.id) {
        return None;
    }
    Some(
        posts
            .iter()
            .filter_map(|post| {
                if post.id != changed.id {
                    Some(post.clone())
                } else if changed.delete_at != 0 {
                    None
                } else {
                    Some(matty_api::models::Post {
                        is_following: post.is_following,
                        ..changed.clone()
                    })
                }
            })
            .collect(),
    )
}

/// How a batch of invites went, for the notice after Invite people.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InviteReport {
    /// How many went out.
    pub sent: usize,
    /// Who or which address was not invited, and the server's reason.
    pub failed: Vec<(SharedString, SharedString)>,
}

/// The user's personal access tokens, for Security.
#[derive(Clone, Debug, PartialEq)]
pub struct AccessTokens {
    /// The token just made, with the secret the server shows only once.
    pub created: Option<std::sync::Arc<matty_api::AccessToken>>,
    pub tokens: std::sync::Arc<[matty_api::AccessToken]>,
}

/// The groups `@name` mentions and the ids of those the user is in.
pub type GroupsUpdate = (
    std::sync::Arc<[matty_api::models::Group]>,
    std::sync::Arc<[String]>,
);

/// A reaction to one of the user's posts, for the window to notify about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReactionNotice {
    /// Who reacted.
    pub user_id: String,
    /// Their name as the user shows names, if known.
    pub name: Option<SharedString>,
    /// The emoji, without colons.
    pub emoji: String,
    /// The post and where it is.
    pub post_id: String,
    pub channel_id: String,
    pub root_id: String,
    /// The post's text.
    pub message: String,
    /// The channel's name in the sidebar, if it is there.
    pub channel_name: Option<SharedString>,
    /// The channel is muted, desktop notifications are off for it or for
    /// the account, or the user is out of office.
    pub quiet: bool,
    /// Collapsed reply threads are on: replies stay out of the channel.
    pub collapsed_threads: bool,
}

/// What a change set means for the window.
#[derive(Debug, Default, PartialEq)]
pub struct Update {
    /// The open channel's new name, after someone renamed it.
    pub renamed: Option<SharedString>,
    /// The shown team's categories, to replace the sidebar's.
    pub categories: Option<Vec<Category>>,
    /// The shown team's display name, for the sidebar header.
    pub team_name: Option<SharedString>,
    /// The user's teams with their badges, for the rail, and the one on
    /// screen (#89).
    pub teams: Option<(Vec<crate::teams::Team>, Option<SharedString>)>,
    pub connection: Option<ConnectionState>,
    /// The account started loading, or has loaded.
    pub account_loading: Option<bool>,
    /// What changed in the open channel's view.
    pub channel: Option<ChannelUpdate>,
    /// The open channel's header and counts.
    pub details: Option<Details>,
    /// The open teams the user may join, for the Join a team dialog
    /// (#745).
    pub joinable: Option<crate::directory::JoinableTeams>,
    /// A team the user just joined, now in the team list: the window
    /// switches to it.
    pub team_joined: Option<SharedString>,
    /// Invite people's answer (#962): the team, its invite link when the
    /// user may invite, and the server's people not on it.
    pub team_invitees: Option<(SharedString, Option<SharedString>, Vec<UserProfile>)>,
    /// A team's settings, for Team settings (#987).
    pub team_settings: Option<crate::team_settings::TeamSettings>,
    /// A team's people, for Team members (#988).
    pub team_people: Option<(String, Vec<crate::team_members::TeamPerson>)>,
    /// GIPHY's answer for the GIF picker (#958): the search, where the
    /// page starts, and the page.
    pub gifs: Option<(String, u32, Option<Arc<matty_api::giphy::GifPage>>)>,
    /// An outside image that just landed, which the GIF picker may show.
    pub remote_image: Option<String>,
    /// The user's signed-in sessions, for Security (#964).
    pub sessions: Option<std::sync::Arc<[matty_api::models::Session]>>,
    /// The OAuth 2.0 apps the user authorized, for Security (#958).
    pub authorized_apps: Option<std::sync::Arc<[matty_api::models::OAuthApp]>>,
    /// The server's custom terms of service the user must accept before
    /// going on, with the server's name; `Some(None)` once they have.
    pub terms: Option<
        Option<(
            std::sync::Arc<matty_api::models::TermsOfService>,
            SharedString,
        )>,
    >,
    /// Someone else removed you from a channel: its id, its name and theirs.
    pub removed_from: Option<(SharedString, SharedString, SharedString)>,
    /// A channel the user left from another device or session.
    pub left_channel: Option<SharedString>,
    /// How a password change went: `Ok`, or the server's reason.
    pub password_changed: Option<Result<(), SharedString>>,
    /// How deactivating the account went: `Ok` (sign out now), or the
    /// server's reason.
    pub deactivated: Option<Result<(), SharedString>>,
    /// A new multi-factor secret, for Security (#1049).
    pub mfa_secret: Option<std::sync::Arc<matty_api::MfaSecret>>,
    /// How a multi-factor step went: whether it is on now, or the
    /// server's reason.
    pub mfa: Option<Result<bool, SharedString>>,
    /// The user's personal access tokens with the one just created, or
    /// why the server refused a change to them.
    pub access_tokens: Option<Result<AccessTokens, SharedString>>,
    /// How invites just sent went, one report for each batch.
    pub invites: Vec<InviteReport>,
    /// The user groups `@name` can mention, for the composer (#1057).
    pub groups: Option<GroupsUpdate>,
    /// A team's incoming webhooks and slash commands, or why the server
    /// refused to list or change them (#1071).
    pub integrations: Option<Result<crate::integrations::Integrations, SharedString>>,
    /// A group's people and how many it has, for the members dialog.
    pub group_members: Option<(String, Vec<UserProfile>, i64)>,
    /// Something the server or an App refused, for a toast (#226).
    pub refused: Option<SharedString>,
    /// The text of an edit the server refused, to copy from that toast.
    pub unsaved_edit: Option<SharedString>,
    /// A file's public link arrived, by the file's id, for the window
    /// that asked to copy it.
    pub public_link: Option<(String, String)>,
    /// A link an App answered with, for Matty's link routing (#226).
    pub navigate: Option<SharedString>,
    /// Who is typing in the open channel now; the window checks again
    /// after [`TYPING_FOR`].
    pub typing: Option<Vec<SharedString>>,
    /// Who is typing a reply in the open thread now (#137).
    pub thread_typing: Option<Vec<SharedString>>,
    /// Who is typing in each channel now, for the sidebar.
    pub channel_typing: Option<TypingByChannel>,
    /// Messages waiting to send across every channel, failed ones left
    /// out, for the connection banner (#195).
    pub queued: Option<usize>,
    /// Every unsent message across channels, failed ones included, oldest
    /// first, when that changed: the outbox list behind the banner's count
    /// (#2158).
    pub outbox: Option<Vec<matty_sync::Outgoing>>,
    /// The user's own presence from the server, with when Do not disturb
    /// ends if the server said (#190).
    pub own_presence: Option<(Presence, Option<i64>)>,
    /// People seen online in this change, for "Notify me when they're
    /// online" (#1487). The minute's status poll repeats them, so an ask
    /// held back by Do not disturb goes once it ends.
    pub online: Vec<String>,
    /// A status the user set themselves is still on at sign-in.
    pub reset_status: Option<ResetStatus>,
    /// The user's own custom status and their recent ones, newest first,
    /// when the server sent the user (#221).
    pub own_status: Option<(
        Option<crate::custom_status::StatusLine>,
        Vec<crate::custom_status::StatusLine>,
    )>,
    /// The open thread, for the right pane.
    pub thread: Option<crate::right_pane::ThreadModel>,
    /// The shown team's followed threads, for the Threads view (#124).
    pub threads: Option<crate::threads::ThreadsModel>,
    /// A link's preview for the composer, or `None` when it has none
    /// (#188).
    pub link_preview: Option<(String, Option<crate::embeds::LinkCard>)>,
    /// The user's own `notify_props` from the server, for Preferences.
    pub notify_props: Option<HashMap<String, String>>,
    /// The user's own name and username when the server sends them, so the
    /// account menu follows a profile edit (#212).
    pub me: Option<(String, String)>,
    /// The user's display and advanced settings from the server, for
    /// Preferences to mirror (#156, #157).
    pub account_preferences: Option<Arc<[matty_api::models::Preference]>>,
    /// Whether the user may choose collapsed reply threads, and whether
    /// they are on, for Preferences (#157).
    pub collapsed_threads: Option<(bool, bool)>,
    /// Whether the server takes highlight-only keywords, for Preferences
    /// (#192).
    pub highlight_keys: Option<bool>,
    /// Someone else's post that just arrived, for the window to notify
    /// about if the policy says so (#141).
    pub arrived: Option<Arrival>,
    /// Someone reacted to one of the user's posts (#1495).
    pub reacted: Option<ReactionNotice>,
    /// The people in the open channel's posts, or its members once they
    /// loaded.
    pub profiles: Option<Vec<UserProfile>>,
    /// A person's profile once their custom attributes loaded, for the
    /// right pane's profile.
    pub profile_attributes: Option<UserProfile>,
    /// The user's own custom profile attributes for Edit profile: the
    /// admin's fields and the user's values by field id.
    pub own_profile_attributes: Option<OwnAttributes>,
    /// The ids of the open channel's admins, when its members loaded.
    pub admins: Option<Vec<SharedString>>,
    /// The people Add members offers for the open channel (#208).
    pub addable: Option<Vec<UserProfile>>,
    /// The teams the open group message may become a channel in, as
    /// (id, name).
    pub convert_teams: Option<Vec<(SharedString, SharedString)>>,
    /// Jump to date's answer for the open channel: the post to go to, or
    /// none when the days asked have no posts.
    pub date_jump: Option<Option<SharedString>>,
    /// The files Channel files lists, when they came or changed (#208).
    pub channel_files: Option<Vec<crate::right_pane::FoundFile>>,
    /// The shown team's public channels, for Browse channels.
    pub directory: Option<Vec<crate::directory::DirectoryChannel>>,
    /// The shown team's people, for a new direct message.
    pub people: Option<Vec<UserProfile>>,
    /// Who the server says matches a typed `@name`, channel members first.
    pub suggested: Option<(String, Vec<UserProfile>)>,
    /// A channel to switch to: the one the user joined, created or
    /// started, now in the sidebar.
    pub ready: Option<SharedString>,
    /// A join the server refused, for Browse to show as not joined again.
    pub join_failed: Option<SharedString>,
    /// An action that could not reach the server, as sync names it, for
    /// the window to say the user is offline (#163).
    pub offline_refused: Option<&'static str>,
    /// The server refused an interactive message's action, in its words
    /// (#211).
    pub action_refused: Option<SharedString>,
    /// The open channel's mute and notification preferences.
    pub notifications: Option<(bool, crate::channel::ChannelNotifications)>,
    /// The search's results, or its failure.
    pub search: Option<crate::right_pane::SearchModel>,
    /// The saved, pinned or mentions listing on screen, once loaded or
    /// changed.
    pub listing: Option<crate::right_pane::RightPaneContent>,
    /// Every saved post's id, once that changed.
    pub saved: Option<std::collections::HashSet<String>>,
    /// The posts whose delete is held for Undo, once that changed (#1542).
    pub deleting: Option<Arc<[String]>>,
    /// A file's full-size image, for the lightbox.
    pub full_image: Option<(SharedString, Arc<gpui_kit::Image>)>,
    /// The original of a file Copy image asked for, now here to copy; or
    /// that it couldn't be had.
    pub copy_image: Option<Arc<gpui_kit::Image>>,
    pub copy_failed: bool,
    /// A download's progress, where it was saved, or the failure, by file id.
    pub download: Option<(SharedString, matty_sync::DownloadState)>,
    /// A tray file's progress, by the tray's id.
    pub upload: Option<(SharedString, crate::attachments::AttachmentStatus)>,
    /// Tray files queued while offline, to upload now that the connection
    /// is back (#194).
    pub resume_uploads: Vec<SharedString>,
    /// The server's `MaxFileSize`, for the trays to check files against.
    pub max_file_size: Option<u64>,
    /// What the server allows of message priority, acknowledgements and
    /// scheduling (#220).
    pub features: Option<crate::priority::Features>,
    /// The help pages the server links to, when the config arrived.
    pub help_links: Option<matty_api::HelpLinks>,
    /// The server's version and build, for About.
    pub about: Option<crate::about::ServerAbout>,
    /// The system console's announcement banner, when the config arrived:
    /// `Some(None)` once an admin turned it off.
    pub announcement: Option<Option<matty_api::capabilities::Announcement>>,
    /// The user's scheduled messages, when they changed (#220).
    pub scheduled: Option<Arc<[matty_api::models::ScheduledPost]>>,
    /// The open channel's history: whether its first post is loaded,
    /// whether it reaches the newest post, and whether the last page failed.
    pub history: Option<(bool, bool, bool)>,
    /// Whether the open channel's own posts couldn't load, when that changed.
    pub posts_failed: Option<bool>,
    /// A profile picture, custom emoji, team icon or outside image
    /// arrived, or the custom emoji changed; the windows redraw to show it.
    pub avatars: bool,
    /// What a link in a message turned out to name (#85, #103).
    pub link: Option<(matty_sync::LinkQuery, Option<matty_sync::LinkAnswer>)>,
    /// A channel's newest posts for the sidebar's peek card (spec
    /// sidebar-and-full-height-window §2.5), as its rows show them.
    pub peeked: Option<(SharedString, Vec<Post>)>,
    /// The session ended; the window returns to sign-in.
    pub signed_out: bool,
    /// The server refused the saved session; the window asks the user to
    /// sign in again.
    pub expired: bool,
    /// The server requires multi-factor authentication before anything
    /// loads (#1284): the window asks the user to set it up.
    pub mfa_required: bool,
    /// A draft as sync stores it now, or `None` once deleted (#114).
    pub draft: Option<(
        crate::composer_draft::DraftKey,
        Option<Arc<matty_api::models::Draft>>,
    )>,
}

/// A post that just arrived, with the preferences that decide whether it
/// notifies. Only the window knows what is on screen, so it decides.
#[derive(Clone, Debug, PartialEq)]
pub struct Arrival {
    pub me: String,
    pub event: matty_notify::Event,
    pub user: matty_notify::UserPrefs,
    pub channel: matty_notify::ChannelPrefs,
    pub collapsed_threads: bool,
    /// An urgent post that asks for persistent notifications (#220).
    pub persistent: bool,
    /// The user is out of office: no notifications, as in Do not disturb.
    pub out_of_office: bool,
    /// The channel's team; empty for direct and group messages.
    pub team_id: String,
    /// Someone changed the channel's header (#2032).
    pub header_change: bool,
    /// Someone else joined the channel or was added to it (#2036).
    pub joined: bool,
    /// An automatic answer, Matty's (#2041) or the server's out of office
    /// one: never answered automatically.
    pub auto_reply: bool,
}

impl Arrival {
    pub(crate) fn new(
        arrived: &matty_sync::Arrived,
        me: &str,
        user: &matty_notify::UserPrefs,
    ) -> Self {
        use matty_notify::ChannelKind;
        let post = &arrived.post;
        let channel_kind = match arrived.channel_type.as_str() {
            "P" => ChannelKind::Private,
            "D" => ChannelKind::Direct,
            "G" => ChannelKind::Group,
            _ => ChannelKind::Public,
        };
        Self {
            me: me.to_owned(),
            event: matty_notify::Event {
                post_id: post.id.clone(),
                channel_id: post.channel_id.clone(),
                root_id: post.root_id.clone(),
                author_id: post.user_id.clone(),
                author_name: arrived.sender_name.trim_start_matches('@').to_owned(),
                author_label: arrived.sender_name.clone(),
                team_name: arrived.team_display_name.clone(),
                channel_name: arrived.channel_display_name.clone(),
                channel_kind,
                message: post.message.clone(),
                preview: notification_preview(&post.message, post.file_ids.len()),
                system: post.kind.starts_with("system_") && !added(post, me),
                from_webhook: post
                    .props
                    .get("from_webhook")
                    .is_some_and(|value| value.as_str() == Some("true")),
                from_bot: post.props.get("from_bot").is_some_and(truthy),
                silent: post
                    .props
                    .get("silent_notification")
                    .is_some_and(|value| value.as_bool() == Some(true)),
                forced: post.props.get("force_notification").is_some_and(truthy),
                server_mentioned: arrived.mentioned,
                followed_thread: arrived.followed,
            },
            user: user.clone(),
            channel: matty_notify::ChannelPrefs::from_props(&arrived.channel_props),
            collapsed_threads: arrived.collapsed_threads,
            persistent: post
                .metadata
                .priority
                .as_ref()
                .is_some_and(|priority| priority.is_urgent() && priority.persistent_notifications),
            out_of_office: false,
            team_id: arrived.team_id.clone(),
            header_change: post.kind == "system_header_change",
            joined: matches!(
                post.kind.as_str(),
                "system_join_channel" | "system_add_to_channel"
            ) && !added(post, me),
            auto_reply: post.kind == "system_auto_responder"
                || post.props.contains_key(crate::dnd::AUTO_REPLY_PROP)
                || post.props.get("from_auto_responder").is_some_and(truthy),
        }
    }

    /// The arrival as if its channel notified for everything: for a VIP
    /// (#1496), and, past a muted channel, for a waited-on message
    /// (#1768) or a watched header change (#2032), which is a system
    /// note that otherwise never notifies.
    pub(crate) fn raised(&self, unmute: bool, header: bool) -> Self {
        let mut raised = self.clone();
        raised.user.desktop = matty_notify::Level::All;
        raised.user.desktop_threads = matty_notify::Level::All;
        raised.channel.desktop = Some(matty_notify::Level::All);
        raised.channel.desktop_threads = Some(matty_notify::Level::All);
        raised.event.followed_thread = true;
        if unmute {
            raised.channel.muted = false;
        }
        if header {
            raised.event.system = false;
        }
        raised
    }

    /// The notification to show, if any, given what the window shows.
    pub fn decide(&self, app: matty_notify::AppState) -> Option<matty_notify::Notification> {
        let app = matty_notify::AppState {
            me: self.me.clone(),
            collapsed_threads: self.collapsed_threads,
            dnd: app.dnd || self.out_of_office,
            ..app
        };
        matty_notify::decide(&self.event, &self.user, &self.channel, &app)
    }

    /// Why it notifies or not, given what the window shows (#1875).
    pub fn why(&self, app: matty_notify::AppState) -> matty_notify::Why {
        let app = matty_notify::AppState {
            me: self.me.clone(),
            collapsed_threads: self.collapsed_threads,
            dnd: app.dnd || self.out_of_office,
            ..app
        };
        matty_notify::why(&self.event, &self.user, &self.channel, &app).0
    }
}

/// A system message saying someone added the user to the channel: the
/// one system message that notifies.
fn added(post: &matty_api::models::Post, me: &str) -> bool {
    post.kind == "system_add_to_channel"
        && post
            .props
            .get("addedUserId")
            .and_then(serde_json::Value::as_str)
            == Some(me)
}

/// Whether a post prop is set the way JavaScript reads it as true.
fn truthy(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Null => false,
        serde_json::Value::Bool(set) => *set,
        serde_json::Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0),
        serde_json::Value::String(text) => !text.is_empty(),
        serde_json::Value::Array(_) | serde_json::Value::Object(_) => true,
    }
}

/// A post's text as its notification shows it: plain, without the
/// Markdown, its emoji drawn, blank lines closed up; or what it attached
/// when it has no text.
fn notification_preview(message: &str, files: usize) -> String {
    let plain = crate::emoji::with_glyphs(&crate::channel::plain_text(message));
    let lines: Vec<&str> = plain
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.trim().is_empty())
        .collect();
    if !lines.is_empty() {
        return lines.join("\n");
    }
    match files {
        0 => String::new(),
        1 => "Sent a file".to_owned(),
        count => format!("Sent {count} files"),
    }
}

/// A change to the open channel's view.
#[derive(Debug, PartialEq)]
pub enum ChannelUpdate {
    /// Show this model, as on opening a channel; resets the scroll.
    Replace(Box<ChannelModel>),
    /// Patch the posts on screen and keep the scroll.
    Patch {
        /// Posts that left the snapshot: sent away by its bound (#786), or
        /// unsent rows that come back in [`Self::Patch::appended`].
        removed: Vec<SharedString>,
        /// Posts someone else deleted while they were on screen (#1683),
        /// which leave a line saying so.
        deleted: Vec<SharedString>,
        /// Older posts, to go above the first one shown.
        prepended: Vec<Post>,
        updated: Vec<Post>,
        appended: Vec<Post>,
    },
}

/// A membership's mute and notification preferences, from Mattermost's
/// `notify_props`. Muting is `mark_unread: mention`, as in the web app.
pub fn notifications(member: &ChannelMember) -> (bool, crate::channel::ChannelNotifications) {
    use crate::channel::{ChannelNotifications, NotifyLevel};
    let prop = |key: &str| member.notify_props.get(key).map_or("", String::as_str);
    let level = |key: &str| match prop(key) {
        "all" => NotifyLevel::All,
        "mention" => NotifyLevel::Mentions,
        "none" => NotifyLevel::None,
        _ => NotifyLevel::Default,
    };
    let threads = |key: &str| match prop(key) {
        "all" => Some(true),
        "mention" => Some(false),
        _ => None,
    };
    let muted = prop("mark_unread") == "mention";
    (
        muted,
        ChannelNotifications {
            desktop: level("desktop"),
            mobile: level("push"),
            ignore_channel_mentions: prop("ignore_channel_mentions") == "on",
            mark_unread_mentions_only: muted,
            auto_follow_threads: prop("channel_auto_follow_threads") == "on",
            desktop_threads: threads("desktop_threads"),
            mobile_threads: threads("push_threads"),
            sound: match prop("desktop_sound") {
                "on" => Some(true),
                "off" => Some(false),
                _ => None,
            },
            sound_name: match prop("desktop_notification_sound") {
                "" | "default" | "Default" => None,
                name => Some(matty_notify::Sound::from_prop(Some(name))),
            },
        },
    )
}

/// The `notify_props` to send for a mute switch and preferences.
pub fn notify_props(
    muted: bool,
    notifications: &crate::channel::ChannelNotifications,
) -> HashMap<String, String> {
    use crate::channel::NotifyLevel;
    let level = |level: NotifyLevel| match level {
        NotifyLevel::Default => "default",
        NotifyLevel::All => "all",
        NotifyLevel::Mentions => "mention",
        NotifyLevel::None => "none",
    };
    let threads = |threads: Option<bool>| match threads {
        Some(true) => "all",
        Some(false) => "mention",
        None => "default",
    };
    let mark_unread = if muted || notifications.mark_unread_mentions_only {
        "mention"
    } else {
        "all"
    };
    HashMap::from([
        (
            "desktop".to_string(),
            level(notifications.desktop).to_string(),
        ),
        ("push".to_string(), level(notifications.mobile).to_string()),
        ("mark_unread".to_string(), mark_unread.to_string()),
        (
            "desktop_threads".to_string(),
            threads(notifications.desktop_threads).to_string(),
        ),
        (
            "push_threads".to_string(),
            threads(notifications.mobile_threads).to_string(),
        ),
        (
            "desktop_sound".to_string(),
            match notifications.sound {
                Some(true) => "on",
                Some(false) => "off",
                None => "default",
            }
            .to_string(),
        ),
        (
            "desktop_notification_sound".to_string(),
            notifications
                .sound_name
                .map_or("default", matty_notify::Sound::prop)
                .to_string(),
        ),
        (
            "ignore_channel_mentions".to_string(),
            if notifications.ignore_channel_mentions {
                "on"
            } else {
                "off"
            }
            .to_string(),
        ),
        (
            "channel_auto_follow_threads".to_string(),
            if notifications.auto_follow_threads {
                "on"
            } else {
                "off"
            }
            .to_string(),
        ),
    ])
}

/// Whether only the file itself shows the image: a GIF, whose server
/// preview keeps only its first frame (#618), or an SVG, which the server
/// makes no preview or thumbnail of (#755).
fn needs_original(name: &str) -> bool {
    std::path::Path::new(name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("gif") || ext.eq_ignore_ascii_case("svg"))
}

/// The image a post's tile shows: the preview, or the file itself when
/// only it will do.
fn tile_size(name: &str) -> ImageSize {
    if needs_original(name) {
        ImageSize::Original
    } else {
        ImageSize::Preview
    }
}

/// The image a listing's small tile shows: the thumbnail, or the file
/// itself for an SVG, which has none.
fn thumbnail_size(name: &str) -> ImageSize {
    let svg = std::path::Path::new(name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"));
    if svg {
        ImageSize::Original
    } else {
        ImageSize::Thumbnail
    }
}

/// What an image's bytes are. The server's type is a fallback only: it
/// labels every thumbnail `image/jpeg`, even one it kept as PNG.
pub(crate) fn image_format(bytes: &[u8], content_type: &str) -> Option<gpui_kit::ImageFormat> {
    use gpui_kit::ImageFormat;
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some(ImageFormat::Png),
        [0xFF, 0xD8, 0xFF, ..] => Some(ImageFormat::Jpeg),
        [b'G', b'I', b'F', b'8', ..] => Some(ImageFormat::Gif),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some(ImageFormat::Webp),
        [b'B', b'M', ..] => Some(ImageFormat::Bmp),
        _ if is_svg(bytes) => Some(ImageFormat::Svg),
        _ => ImageFormat::from_mime_type(content_type),
    }
}

/// Whether `bytes` read as an SVG document: `<svg`, perhaps after an XML
/// declaration, comments or a doctype (#755).
fn is_svg(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(1024)];
    let text = String::from_utf8_lossy(head);
    let text = text.trim_start_matches('\u{feff}').trim_start();
    (text.starts_with("<?xml")
        || text.starts_with("<!--")
        || text.starts_with("<!DOCTYPE")
        || text.starts_with("<svg"))
        && text.contains("<svg")
}

/// How to go from the posts on screen to `new` without a reset, or `None`
/// when only a reset will do: a post appeared between two shown ones, or
/// the order changed. Posts before the first shown one are older history
/// and go on top. Unsent rows at the bottom may be passed by posts that
/// arrive under them, as after a reconnect's backfill (#164): they are
/// taken out and appended again in their new place.
fn patch(old: &[Post], new: &[Post]) -> Option<ChannelUpdate> {
    let kept: HashMap<&str, &Post> = old.iter().map(|post| (post.id.as_ref(), post)).collect();
    let present: std::collections::HashSet<&str> =
        new.iter().map(|post| post.id.as_ref()).collect();
    let remaining: Vec<&str> = old
        .iter()
        .map(|post| post.id.as_ref())
        .filter(|id| present.contains(id))
        .collect();
    let start = remaining
        .first()
        .and_then(|first| new.iter().position(|post| post.id.as_ref() == *first))
        .unwrap_or(0);
    let (prepended, new) = new.split_at(start);
    let matched = new
        .iter()
        .zip(&remaining)
        .take_while(|(post, id)| post.id.as_ref() == **id)
        .count();
    // The shown posts after the matching run must all be unsent ones.
    let unsent = |id: &&str| {
        kept.get(id)
            .is_some_and(|post| post.status != crate::channel::PostStatus::Sent)
    };
    if !remaining[matched..].iter().all(unsent) {
        return None;
    }
    let (deleted, mut removed) = deleted_among(old, &present, !prepended.is_empty());
    removed.extend(
        remaining[matched..]
            .iter()
            .map(|id| SharedString::from(id.to_string())),
    );
    let (head, tail) = new.split_at(matched);
    let updated = head
        .iter()
        .filter(|post| kept.get(post.id.as_ref()) != Some(post))
        .cloned()
        .collect();
    Some(ChannelUpdate::Patch {
        removed,
        deleted,
        prepended: prepended.to_vec(),
        updated,
        appended: tail.to_vec(),
    })
}

/// Splits the posts of `old` the snapshot no longer has (not in `present`)
/// into the ones someone else deleted (#1683) and the ones its bound
/// dropped.
///
/// The bound (#786) drops a run from one end only: the oldest posts when
/// newer ones came in at the bottom, and the newest when an older page came
/// in on top (`grew_older`). So a post with a kept one above it is a
/// delete, unless it is in the run under the last kept post while the
/// snapshot grew older. Ephemeral messages, merged in after the bound, do
/// not count as kept posts. Only others' sent posts count: the user's own
/// deletes say nothing, and unsent rows come and go.
fn deleted_among(
    old: &[Post],
    present: &std::collections::HashSet<&str>,
    grew_older: bool,
) -> (Vec<SharedString>, Vec<SharedString>) {
    let is_gone = |post: &Post| !present.contains(post.id.as_ref());
    // Ephemeral messages are kept in memory and merged in by time after the
    // snapshot is bounded, so they stay at an end the bound cut: only
    // posts from the snapshot mark where it was cut.
    let paged = |post: &Post| post.status != crate::channel::PostStatus::Ephemeral;
    let first_kept = old.iter().position(|post| paged(post) && !is_gone(post));
    let last_kept = old.iter().rposition(|post| paged(post) && !is_gone(post));
    let mut deleted = Vec::new();
    let mut removed = Vec::new();
    for (at, post) in old.iter().enumerate() {
        if !is_gone(post) {
            continue;
        }
        let under_kept = first_kept.is_some_and(|first| first < at);
        let dropped_below = grew_older && last_kept.is_some_and(|last| last < at);
        if under_kept
            && !dropped_below
            && !post.mine
            && post.status == crate::channel::PostStatus::Sent
            && post.kind == crate::channel::PostKind::Regular
        {
            deleted.push(post.id.clone());
        } else {
            removed.push(post.id.clone());
        }
    }
    (deleted, removed)
}

/// How many closed threads [`Live::recent_threads`] keeps.
const RECENT_THREADS: usize = 16;

/// A channel's posts, row and membership as it was left ([`Live::recent`]).
struct Recent {
    posts: Arc<[matty_api::models::Post]>,
    channel: Option<Arc<Channel>>,
    member: Option<Arc<ChannelMember>>,
}

/// How many channels [`Live::recent`] keeps.
const RECENT_CHANNELS: usize = 16;

/// The channel the window will open at launch, opened in sync before its
/// sidebar row is known (#791): its cached posts, row and counts wait
/// here, so the frame that draws the first sidebar draws the messages too.
#[derive(Default)]
struct Early {
    channel_id: String,
    posts: Option<Arc<[matty_api::models::Post]>>,
    channel: Option<(Arc<Channel>, Option<Arc<ChannelMember>>)>,
    stats: Option<Arc<ChannelStats>>,
}

impl Live {
    /// Starts sync over the database at `path` and returns it with the
    /// change sets to apply.
    pub fn start(
        path: PathBuf,
        account: &SavedAccount,
    ) -> std::io::Result<(Self, async_channel::Receiver<ChangeSet>)> {
        let media = media_dir(account);
        let sync = matty_sync::spawn_at(path, media)?;
        Ok(Self::start_with(sync, account))
    }

    /// Follows `sync`, already started for `account`.
    pub fn start_with(
        sync: matty_sync::SyncHandle,
        account: &SavedAccount,
    ) -> (Self, async_channel::Receiver<ChangeSet>) {
        let changes = sync.subscribe();
        let ask = |picture: matty_sync::Picture| -> crate::avatars::Ask {
            let asker = sync.clone();
            std::rc::Rc::new(move |id: &str, version| {
                asker.send(Command::LoadPicture {
                    picture,
                    id: id.to_owned(),
                    version,
                });
            })
        };
        let avatars = crate::avatars::Avatars::new(ask(matty_sync::Picture::Avatar));
        let emoji_images = crate::avatars::EmojiImages::new(ask(matty_sync::Picture::Emoji));
        let team_icons = crate::avatars::TeamIcons::new(ask(matty_sync::Picture::TeamIcon));
        let fetcher = sync.clone();
        let remote_images = crate::remote_images::RemoteImages::new(
            std::rc::Rc::new(move |url: &str| {
                fetcher.send(Command::LoadRemoteImage {
                    url: url.to_owned(),
                });
            }),
            false,
        );
        (
            Self {
                sync,
                team: None,
                teams: Vec::new(),
                server: account.server.clone(),
                sections: HashMap::new(),
                channel_index: Default::default(),
                switcher_rows: Default::default(),
                presence: HashMap::new(),
                last_active: HashMap::new(),
                attributes: HashMap::new(),
                asked_attributes: Default::default(),
                profile_attributes: false,
                out_of_office: false,
                me: (account.user_id.clone(), account.username.clone()),
                manual_status: None,
                auto_reset: None,
                reset_checked: false,
                prefs: matty_notify::UserPrefs::from_props(&account.username, "", &HashMap::new()),
                notify_props: HashMap::new(),
                users: HashMap::new(),
                open: None,
                posts: None,
                early: None,
                recent: Vec::new(),
                #[cfg(test)]
                sent: Default::default(),
                max_post_size: None,
                move_threads: None,
                content_flagging: false,
                shared_channel_dms: false,
                dms_within_team: false,
                unshared: HashMap::new(),
                primary_team: None,
                first_team: None,
                synced_profile: Default::default(),
                server_features: None,
                me_guest: false,
                flagging: HashMap::new(),
                asked_flagging: Default::default(),
                thread: None,
                recent_threads: Vec::new(),
                thread_pages: (false, false),
                thread_read_at: None,
                thread_looked_up: false,
                seen_thread: None,
                reply_roots: Arc::from([]),
                thread_list: None,
                threads_choice: None,
                threads_on: None,
                link_previews: true,
                dm_limit: DM_LIMIT,
                dm_limit_chosen: None,
                dm_limit_unset: DM_LIMIT,
                unread_section: false,
                unread_section_chosen: None,
                unread_section_default: false,
                kept_unread: None,
                archived: HashMap::new(),
                join_leave: true,
                join_leave_chosen: None,
                join_leave_default: true,
                guest_tags: true,
                team_admins: HashMap::new(),
                names: crate::settings::NameFormat::default(),
                date_style: crate::clock::date_style(),
                count_muted_wide: false,
                channel_words: Vec::new(),
                offline: crate::offline(),
                socket: None,
                load_failed: false,
                zone: crate::clock::zone(),
                shown: None,
                unread_since: None,
                viewed_before: None,
                posts_failed: false,
                shown_unread: None,
                interactive: Default::default(),
                failed: Default::default(),
                queued: HashMap::new(),
                outbox: HashMap::new(),
                channel: None,
                member: None,
                stats: None,
                known_stats: HashMap::new(),
                members: None,
                typing: Vec::new(),
                thread_typing: Vec::new(),
                channel_typing: HashMap::new(),
                ready: None,
                search: None,
                search_page: (0, false, false),
                search_files: Arc::from(Vec::new()),
                search_all_teams: false,
                channel_files: None,
                listing: None,
                saved: Default::default(),
                uploads: HashMap::new(),
                thumbnails: HashMap::new(),
                asked_thumbnails: std::collections::HashSet::new(),
                missing_images: std::collections::HashSet::new(),
                originals: HashMap::new(),
                copying: std::collections::HashSet::new(),
                roles: HashMap::new(),
                asked_roles: std::collections::HashSet::new(),
                team_roles: None,
                asked_team_roles: false,
                site_name: SharedString::default(),
                channel_banners: false,
                remote_images,
                full_images: HashMap::new(),
                avatars,
                emoji_images,
                team_icons,
                custom_emoji: crate::emoji::CustomEmoji::default(),
                channel_names: crate::links::ChannelNames::default(),
                my_groups: Vec::new(),
                views: popout::OpenViews::default(),
                extras: extras::Extras::default(),
            },
            changes,
        )
    }

    pub fn send(&self, command: Command) {
        #[cfg(test)]
        self.sent.borrow_mut().push(command.clone());
        self.views.acted(&command);
        if self.views.allows(&command) {
            self.sync.send(command);
        }
    }

    /// Saves what composers held when the app quits, and waits until sync
    /// has it on disk: typing saves only after a pause, so the last words
    /// would go.
    #[cfg(not(target_family = "wasm"))]
    pub fn save_on_quit(
        &self,
        saves: Vec<crate::composer_draft::DraftSave>,
    ) -> impl Future<Output = ()> + use<> {
        let mut waiting = saves.len();
        let changes = (waiting > 0).then(|| self.sync.subscribe());
        for save in saves {
            self.save_draft(&save);
        }
        async move {
            let Some(changes) = changes else { return };
            while waiting > 0
                && let Ok(change) = changes.recv().await
            {
                if matches!(
                    change,
                    ChangeSet::Draft {
                        saved_here: true,
                        ..
                    }
                ) {
                    waiting -= 1;
                }
            }
        }
    }

    /// Gives sync a composer's draft to store.
    pub fn save_draft(&self, save: &crate::composer_draft::DraftSave) {
        self.send(Command::SaveDraft {
            channel_id: save.key.channel_id.to_string(),
            root_id: save.key.root_id.to_string(),
            message: save.text.to_string(),
            file_ids: self.file_ids(&save.files),
        });
    }

    /// Remembers a tray file so its progress reaches the tray.
    pub fn track_upload(&mut self, id: &str, job: UploadJob) {
        self.uploads.insert(id.to_owned(), job);
    }

    /// When the user last viewed `channel`, while it is unread: where an
    /// undone "Mark as read" puts the unread line back (#1539).
    pub fn unread_since(&self, channel: &str) -> Option<i64> {
        self.sections
            .values()
            .flat_map(|sections| sections.iter())
            .flat_map(|section| &section.channels)
            .find(|candidate| candidate.id == channel)
            .filter(|candidate| candidate.unreads.is_unread() && candidate.last_viewed_at > 0)
            .map(|candidate| candidate.last_viewed_at)
    }

    /// The server's longest post, or Mattermost's default until its
    /// config arrives.
    pub fn max_post_size(&self) -> usize {
        self.max_post_size
            .unwrap_or(crate::channel::DEFAULT_MAX_POST_SIZE)
    }

    /// Whether sync is offline, so a new tray file waits on this computer
    /// instead of failing to upload (#194).
    pub fn is_offline(&self) -> bool {
        self.offline || crate::offline()
    }

    /// What the window shows of the connection: the socket's state, unless
    /// the socket is up and the account still has not loaded over it.
    fn connection(&self) -> ConnectionState {
        use matty_api::ws::ConnectionState as Ws;
        match &self.socket {
            Some(Ws::Connected { .. }) if self.load_failed => ConnectionState::LoadFailed,
            None | Some(Ws::Connecting) if self.load_failed => ConnectionState::Offline,
            Some(state) => connection_state(state),
            None => ConnectionState::Online,
        }
    }

    /// Keeps a tray file on this computer until the post goes or the
    /// connection is back; `path` is where its bytes are.
    pub fn queue_upload(&mut self, id: &str, path: PathBuf) {
        if let Some(job) = self.uploads.get_mut(id) {
            job.queued = Some(path);
        }
    }

    /// The tray file `id`, to send again after a failure.
    pub fn upload_job(&self, id: &str) -> Option<UploadJob> {
        self.uploads.get(id).cloned()
    }

    /// Forgets a tray file and stops it if it is still sending.
    pub fn cancel_upload(&mut self, id: &str) {
        if self.uploads.remove(id).is_some() {
            self.sync.send(Command::CancelUpload {
                upload_id: id.to_owned(),
            });
        }
    }

    /// The server ids of tray files that are up, for a draft (#114).
    pub fn file_ids(&self, ids: &[SharedString]) -> Vec<String> {
        ids.iter()
            .filter_map(|id| self.uploads.get(id.as_ref())?.file_id.clone())
            .collect()
    }

    /// A file a stored draft carries, as a finished tray upload whose id is
    /// its file id, so a send or a later save finds it again.
    pub fn draft_upload(&mut self, channel_id: &str, file_id: &str) -> Upload {
        let name = self
            .uploads
            .values()
            .find(|job| job.file_id.as_deref() == Some(file_id))
            .map(|job| job.name.clone())
            .or_else(|| self.file_name(file_id))
            .unwrap_or_else(|| "Attachment".to_owned());
        let source = match self.thumbnails.get(file_id) {
            Some(image) => UploadSource::Image(image.clone()),
            None => UploadSource::Path(std::path::PathBuf::new()),
        };
        self.uploads.entry(file_id.to_owned()).or_insert(UploadJob {
            channel_id: channel_id.to_owned(),
            name: name.clone(),
            source: source.clone(),
            file_id: Some(file_id.to_owned()),
            queued: None,
        });
        Upload {
            id: file_id.to_owned().into(),
            name: name.into(),
            size: 0,
            source,
            status: AttachmentStatus::Ready,
            queued: false,
        }
    }

    /// The files an edit leaves on a post: the `kept` ones, then the server
    /// ids of the `uploads` it added, which leave the edit box with it.
    pub fn edit_files(
        &mut self,
        kept: Option<Vec<String>>,
        uploads: &[SharedString],
    ) -> Option<Vec<String>> {
        if uploads.is_empty() {
            return kept;
        }
        let mut files = kept.unwrap_or_default();
        files.extend(self.take_files(uploads).0);
        Some(files)
    }

    /// Scheduling needs server file IDs. A regular post can also queue local files.
    pub(crate) fn can_take_files(&self, ids: &[SharedString], scheduling: bool) -> bool {
        ids.iter().all(|id| {
            self.uploads
                .get(id.as_ref())
                .is_some_and(|job| job.file_id.is_some() || (!scheduling && job.queued.is_some()))
        })
    }

    /// The tray files a post carries, as server ids and, for files queued
    /// while offline, local paths for the outbox to upload (#194); they
    /// leave the tray with it.
    pub fn take_files(&mut self, ids: &[SharedString]) -> (Vec<String>, Vec<PathBuf>) {
        let mut file_ids = Vec::new();
        let mut local = Vec::new();
        for job in ids.iter().filter_map(|id| self.uploads.remove(id.as_ref())) {
            match (job.file_id, job.queued) {
                (Some(file_id), _) => file_ids.push(file_id),
                (None, Some(path)) => local.push(path),
                (None, None) => {}
            }
        }
        (file_ids, local)
    }

    /// Shows `row`'s channel: sync publishes its posts now and as they
    /// change. Returns the model to show until they come.
    pub fn open(&mut self, row: ChannelRow) -> ChannelModel {
        let old = self.open.take();
        if let Some(old) = &old
            && old.id != row.id
        {
            self.send(Command::CloseChannel {
                channel_id: old.id.to_string(),
            });
        }
        if let (Some(old), Some(posts)) = (&old, self.posts.take()) {
            self.recent.retain(|(id, _)| *id != old.id.as_ref());
            if self.recent.len() >= RECENT_CHANNELS {
                self.recent.remove(0);
            }
            let (channel, member) = (self.channel.take(), self.member.take());
            self.recent.push((
                old.id.to_string(),
                Recent {
                    posts,
                    channel,
                    member,
                },
            ));
        }
        let early = self.early.take();
        let early = match early {
            Some(early) if early.channel_id == row.id.as_ref() => Some(early),
            Some(early) => {
                self.send(Command::CloseChannel {
                    channel_id: early.channel_id,
                });
                None
            }
            None => None,
        };
        self.send(Command::OpenChannel {
            channel_id: row.id.to_string(),
        });
        // Offline, the next opening asks; a refusal now would say so.
        if self.dms_within_team
            && !self.is_offline()
            && matches!(
                row.kind,
                ChannelKind::Direct { .. } | ChannelKind::Group { .. }
            )
        {
            self.send(Command::CommonTeams {
                channel_id: row.id.to_string(),
            });
        }
        self.posts = None;
        self.posts_failed = false;
        self.reply_roots = Arc::from([]);
        self.shown = None;
        self.failed.clear();
        self.channel = None;
        self.member = None;
        self.stats = self.known_stats.get(row.id.as_ref()).cloned();
        self.members = None;
        self.typing.clear();
        self.ask_bindings(&row.id);
        self.kept_unread = (row.unread || row.mentions > 0).then(|| row.id.clone());
        let opened = self
            .sections
            .values()
            .flat_map(|sections| sections.iter())
            .flat_map(|section| &section.channels)
            .find(|channel| channel.id == row.id.as_ref())
            .filter(|channel| channel.last_viewed_at > 0);
        self.viewed_before = opened.map(|channel| channel.last_viewed_at);
        self.unread_since = opened
            .filter(|channel| channel.unreads.is_unread())
            .map(|channel| channel.last_viewed_at);
        self.shown_unread = None;
        // A channel left as it was shows what it showed until sync's posts
        // replace it, which change nothing unless something did meanwhile.
        // An unread one waits for them: it opens at its "New messages" line,
        // which those posts place.
        let recent = (!row.unread && row.mentions == 0)
            .then(|| self.recent.iter().find(|(id, _)| *id == row.id.as_ref()))
            .flatten()
            .map(|(_, recent)| recent);
        let remembered = recent.is_some();
        if let Some(recent) = recent {
            self.posts = Some(recent.posts.clone());
            self.channel = recent.channel.clone();
            self.member = recent.member.clone();
        }
        if let Some(early) = early {
            self.posts = early.posts;
            if let Some((channel, member)) = early.channel {
                self.channel = Some(channel);
                self.member = member;
            }
            if early.stats.is_some() {
                self.stats = early.stats;
            }
        }
        self.open = Some(row);
        let model = self.channel_model().expect("a channel is open");
        if remembered && !model.loading {
            // What is on screen, for sync's posts to patch.
            self.shown_unread = model
                .first_unread
                .and_then(|index| model.posts.get(index))
                .map(|post| post.id.clone());
            self.shown = Some(model.posts.clone());
        }
        model
    }

    /// Whether the open channel's posts couldn't load.
    pub fn posts_failed(&self) -> bool {
        self.posts_failed
    }

    /// Asks again for the open channel's posts, which couldn't load.
    pub fn load_again(&self) {
        if let Some(row) = &self.open {
            self.send(Command::OpenChannel {
                channel_id: row.id.to_string(),
            });
        }
    }

    /// The open channel's model as it stands, for a window that held back
    /// the one [`Self::open`] returned.
    pub fn open_model(&self) -> Option<ChannelModel> {
        self.channel_model()
    }

    /// Opens `channel_id` in sync before the sidebar that lists it has
    /// come, as at launch, where the window knows the channel it opened on
    /// last time (#791). Sync sends its cached posts in the same batch as
    /// the cached sidebar, or before it; [`Self::open`] for that channel
    /// shows them at once, with no round trip to sync between the frame
    /// that draws the sidebar and the one that draws the messages. Opening
    /// another channel instead closes this one.
    pub fn open_early(&mut self, channel_id: String) {
        if self.open.is_some() || self.early.is_some() {
            return;
        }
        self.send(Command::OpenChannel {
            channel_id: channel_id.clone(),
        });
        self.early = Some(Early {
            channel_id,
            ..Early::default()
        });
    }

    /// Keeps what sync sent of the channel [`Self::open_early`] asked
    /// for, until the window opens it. `true` when `change` was that.
    fn keep_early(&mut self, change: &ChangeSet) -> bool {
        let Some(early) = &mut self.early else {
            return false;
        };
        match change {
            ChangeSet::Posts { channel_id, posts } if *channel_id == early.channel_id => {
                early.posts = Some(posts.clone());
            }
            ChangeSet::Channel { channel, member } if channel.id == early.channel_id => {
                early.channel = Some((channel.clone(), member.clone()));
            }
            ChangeSet::Stats(stats) if stats.channel_id == early.channel_id => {
                early.stats = Some(stats.clone());
            }
            _ => return false,
        }
        true
    }

    /// The open channel's view change for the latest posts: the first
    /// snapshot replaces the model, later ones patch it.
    /// Collapsed reply threads for Preferences, once the server's mode
    /// and the user's setting are both known.
    fn threads(&self) -> Option<(bool, bool)> {
        Some((self.threads_choice?, self.threads_on?))
    }

    /// Where the "New messages" line goes in `rows`: above the first
    /// message someone else sent after the user last viewed the channel,
    /// once a message they had seen is loaded above it.
    fn first_unread(&self, rows: &[crate::channel::Post]) -> Option<usize> {
        let since = self.unread_since?;
        let posts = self.posts.as_deref()?;
        if !posts.iter().any(|post| post.create_at <= since) {
            return None;
        }
        let me = self.me.0.as_str();
        posts
            .iter()
            .filter(|post| post.create_at > since && post.user_id != me)
            .find_map(|post| rows.iter().position(|row| row.id.as_ref() == post.id))
    }

    /// Marks the messages someone else edited after the user last viewed
    /// the channel, which they had seen before that (#2038).
    fn mark_edited_since_read(&self, rows: &mut [crate::channel::Post]) {
        let (Some(since), Some(posts)) = (self.viewed_before, self.posts.as_deref()) else {
            return;
        };
        let me = self.me.0.as_str();
        for post in posts
            .iter()
            .filter(|post| post.edit_at > since && post.create_at <= since && post.user_id != me)
        {
            if let Some(row) = rows.iter_mut().find(|row| row.id.as_ref() == post.id) {
                row.edited_since_read = true;
            }
        }
    }

    fn channel_update(&mut self) -> Option<ChannelUpdate> {
        let model = self.channel_model()?;
        if model.loading {
            return None;
        }
        // The line's place comes with a whole model: a patch keeps the one
        // on screen, so a line that moves to another message replaces it.
        let unread = model
            .first_unread
            .and_then(|index| model.posts.get(index))
            .map(|post| post.id.clone());
        if unread != self.shown_unread {
            self.shown_unread = unread;
            self.shown = None;
        }
        self.ask_thumbnails(&model.posts);
        self.ask_remote_images(&model.posts);
        let update = self
            .shown
            .as_deref()
            .and_then(|old| patch(old, &model.posts));
        self.shown = Some(model.posts.clone());
        Some(update.unwrap_or_else(|| ChannelUpdate::Replace(Box::new(model))))
    }

    /// Sends the open channel's row for `post_id` again as sync holds it,
    /// over the change its view showed (`gone`: took away) before the
    /// server refused it. The store never had the change, so comparing with
    /// what was sent before finds nothing to do.
    fn show_again(&mut self, post_id: &str, gone: bool, update: &mut Update) {
        let Some(text) = self.views.take_changed(post_id) else {
            return;
        };
        update.unsaved_edit = text.map(Into::into);
        let Some(shown) = &mut self.shown else {
            return;
        };
        let Some(at) = shown.iter().position(|post| post.id == post_id) else {
            return;
        };
        if gone {
            shown.remove(at);
        } else {
            shown[at].edited = !shown[at].edited;
        }
        update.channel = self.channel_update();
        update.details = self.shown_details();
    }

    /// Takes the user's own `notify_props` from `user`. Other fetches of
    /// the user leave the map out, so an empty one changes nothing.
    fn take_me(&mut self, user: &User, update: &mut Update) {
        if user.id == self.me.0 {
            self.me.1 = user.username.clone();
            self.me_guest = user
                .roles
                .split_whitespace()
                .any(|role| role == "system_guest");
            update.me = Some((crate::transcript::display_name(user), user.username.clone()));
            let now = jiff::Timestamp::now();
            let recent = user
                .recent_custom_statuses()
                .iter()
                // Recents offer the status again, so an old end does not
                // hide them.
                .filter_map(|status| {
                    crate::custom_status::StatusLine::from_server(
                        &matty_api::models::CustomStatus {
                            expires_at: String::new(),
                            ..status.clone()
                        },
                        now,
                    )
                })
                .collect();
            update.own_status = Some((crate::custom_status::StatusLine::of(user), recent));
        }
        self.take_notify_props(user, update);
    }

    fn take_notify_props(&mut self, user: &User, update: &mut Update) {
        if user.id == self.me.0 && !user.notify_props.is_empty() {
            self.prefs = matty_notify::UserPrefs::from_props(
                &user.username,
                &user.first_name,
                &user.notify_props,
            );
            self.prefs.keys.groups = self.my_groups.clone();
            self.notify_props = user.notify_props.clone();
            update.notify_props = Some(self.notify_props.clone());
        }
    }

    /// `posts` of `channel_id` as the channel's rows show them, for the
    /// sidebar's peek card; `None` when the channel is not in the sidebar.
    fn peek_posts(&self, channel_id: &str, posts: &[matty_api::models::Post]) -> Option<Vec<Post>> {
        let row = self.row(channel_id)?;
        let viewer = crate::transcript::Viewer {
            user_id: &self.me.0,
            keys: &self.prefs.keys,
            saved: &self.saved,
            zone: &self.zone,
            now: jiff::Timestamp::now(),
            link_previews: false,
            collapsed_threads: self.threads_on.unwrap_or(false),
            names: self.names,
            join_leave: self.join_leave,
            guest_tags: self.guest_tags,
        };
        let model =
            crate::transcript::channel_model(&row, Some(posts), &self.users, &viewer, None, &[]);
        Some(model.posts)
    }

    fn channel_model(&self) -> Option<ChannelModel> {
        let row = self.open.as_ref()?;
        let keys = self.keys_in(&row.id);
        let viewer = crate::transcript::Viewer {
            user_id: &self.me.0,
            keys: &keys,
            saved: &self.saved,
            zone: &self.zone,
            now: jiff::Timestamp::now(),
            link_previews: self.link_previews,
            collapsed_threads: self.threads_on.unwrap_or(false),
            names: self.names,
            join_leave: self.join_leave,
            guest_tags: self.guest_tags,
        };
        let with_ephemeral = crate::interactive::with_ephemeral(
            self.posts.as_deref(),
            self.interactive.ephemeral(),
            &row.id,
        );
        let mut model = crate::transcript::channel_model(
            row,
            with_ephemeral.as_deref().or(self.posts.as_deref()),
            &self.users,
            &viewer,
            self.max_post_size,
            &self.reply_roots,
        );
        let details = self.details(model.pinned);
        model.person = row
            .person
            .as_ref()
            .and_then(|id| self.users.get(id.as_ref()))
            .map(|user| Box::new(self.profile(user)));
        model.deactivated = row
            .person
            .as_ref()
            .and_then(|id| self.users.get(id.as_ref()))
            .is_some_and(|user| user.delete_at != 0);
        model.banner = self.channel_banner();
        model.header = details.header;
        model.purpose = details.purpose;
        model.created = details.created;
        model.link = self.channel_link(&row.id).map(Into::into);
        model.members = details.members;
        model.pinned = details.pinned;
        model.files = details.files;
        model.guests = details.guests;
        model.typing = self.typing_names();
        if let Some(member) = &self.member {
            (model.muted, model.notifications) = notifications(member);
        }
        model.profiles = self.profiles();
        model.admins = self.admins();
        model.members_loaded = self.members.is_some();
        model.offline = self.offline;
        model.archived = self.channel.as_ref().map_or_else(
            || self.archived.contains_key(row.id.as_ref()),
            |channel| channel.delete_at != 0,
        );
        // A post says how many replies it has, not how many are new.
        for post in &mut model.posts {
            if let Some(replies) = &mut post.replies {
                (replies.unread_replies, replies.unread_mentions) = self.unread_in(&post.id);
            }
        }
        model.first_unread = self.first_unread(&model.posts);
        self.mark_edited_since_read(&mut model.posts);
        // Below the line a message starts with its author again.
        if let Some(post) = model
            .first_unread
            .and_then(|index| model.posts.get_mut(index))
        {
            post.continues = false;
        }
        for post in &mut model.posts {
            if let Some(reason) = self.failed.get(post.id.as_ref()) {
                post.status = crate::channel::PostStatus::Failed;
                post.not_sent = reason.clone();
            }
        }
        for file in model.posts.iter_mut().flat_map(|post| {
            let crate::channel::Post { files, embeds, .. } = post;
            files
                .iter_mut()
                .chain(embeds.iter_mut().flat_map(crate::embeds::Embed::files_mut))
        }) {
            self.fill_file(file);
        }
        for image in model
            .posts
            .iter_mut()
            .flat_map(|post| &mut post.embeds)
            .flat_map(crate::embeds::Embed::images_mut)
        {
            image.loaded = self.remote_images.image(&image.url);
        }
        self.interactive.fill(
            &mut model.posts,
            &self.users,
            self.names,
            self.sections.values().flat_map(|sections| sections.iter()),
        );
        Some(model)
    }

    /// The name a file was posted with, when its post is in the open
    /// channel, the open thread or the search results.
    pub fn file_name(&self, file_id: &str) -> Option<String> {
        let searched = self.search.as_ref().and_then(|(_, posts)| posts.as_deref());
        // A reply's files are in the open thread, not the channel (#1823).
        let thread = self.thread.as_ref().and_then(|(_, posts)| posts.as_deref());
        self.posts
            .as_deref()
            .into_iter()
            .chain(searched)
            .chain(thread)
            .flatten()
            .flat_map(|post| &post.metadata.files)
            .chain(self.search_files.iter())
            .find(|file| file.id == file_id)
            .map(|file| file.name.clone())
    }

    /// Redraws the views that show `file_id`'s tile, after its image came
    /// or could not be had.
    fn file_image_changed(&mut self, file_id: &str, update: &mut Update) {
        let shown = self.shown.as_ref().is_some_and(|posts| {
            posts
                .iter()
                .flat_map(|post| {
                    post.files
                        .iter()
                        .chain(post.embeds.iter().flat_map(crate::embeds::Embed::files))
                })
                .any(|file| file.id.as_ref() == file_id)
        });
        if shown {
            update.channel = self.channel_update();
        }
        // The thread pane shows the same tiles (#617).
        update.thread = self.thread_model().filter(|thread| {
            std::iter::once(&thread.root)
                .chain(&thread.replies)
                .flat_map(|post| {
                    post.files
                        .iter()
                        .chain(post.embeds.iter().flat_map(crate::embeds::Embed::files))
                })
                .any(|file| file.id.as_ref() == file_id)
        });
        if self.search_files.iter().any(|file| file.id == file_id) {
            update.search = self.search_model();
        }
        // Saved, mentions and search results show the same tiles.
        let shows = |post: &Post| {
            post.files
                .iter()
                .chain(post.embeds.iter().flat_map(crate::embeds::Embed::files))
                .any(|file| file.id.as_ref() == file_id)
        };
        self.refresh_listed(shows, update);
        if self.listed_file(file_id) {
            update.channel_files = self.channel_files_model();
        }
    }

    /// A posted file's tile image, when here, or that it could not be had.
    fn fill_file(&self, file: &mut crate::attachments::PostFile) {
        if let Some(image) = self.thumbnails.get(file.id.as_ref()) {
            file.preview = Some(crate::attachments::UploadSource::Image(image.clone()));
        }
        file.missing = self.missing_images.contains(file.id.as_ref());
    }

    /// Asks sync for the thumbnails of the found image files (#207).
    fn ask_file_thumbnails(&mut self) {
        let files = self.search_files.clone();
        for file in files.iter() {
            if crate::attachments::is_image(&file.name)
                && self.asked_thumbnails.insert(file.id.clone())
            {
                self.sync.send(Command::LoadImage {
                    file_id: file.id.clone(),
                    size: thumbnail_size(&file.name),
                });
            }
        }
    }

    /// The full-size images already here for `file_ids`; sync is asked
    /// for the rest, which come as [`Update::full_image`].
    pub fn full_images(
        &self,
        file_ids: &[SharedString],
    ) -> Vec<(SharedString, Arc<gpui_kit::Image>)> {
        let mut here = Vec::new();
        for id in file_ids {
            match self.full_images.get(id.as_ref()) {
                Some(image) => here.push((id.clone(), image.clone())),
                None => {
                    let original = self.file_name(id).is_some_and(|name| needs_original(&name));
                    self.sync.send(Command::LoadImage {
                        file_id: id.to_string(),
                        size: if original {
                            ImageSize::Original
                        } else {
                            ImageSize::Preview
                        },
                    });
                }
            }
        }
        here
    }

    /// The originals already here for `file_ids`, for a lightbox that draws
    /// them larger than their previews; sync is asked for the rest, which
    /// come as [`Update::full_image`].
    pub fn original_images(
        &self,
        file_ids: &[SharedString],
    ) -> Vec<(SharedString, Arc<gpui_kit::Image>)> {
        let mut here = Vec::new();
        for id in file_ids {
            match self.originals.get(id.as_ref()) {
                Some(image) => here.push((id.clone(), image.clone())),
                None => {
                    self.sync.send(Command::LoadImage {
                        file_id: id.to_string(),
                        size: ImageSize::Original,
                    });
                }
            }
        }
        here
    }

    /// Copy image for file `file_id`: its original, the full-resolution
    /// file, when Matty has it; else sync fetches it, and it comes as
    /// [`Update::copy_image`] (or [`Update::copy_failed`]).
    pub fn copy_original(&mut self, file_id: &str) -> Option<Arc<gpui_kit::Image>> {
        // The kept original is a handle; its bytes wait in the decoded
        // images' cache, which lets them go when it is full. Then it is
        // fetched again.
        if let Some(original) = self.originals.get(file_id)
            && crate::decoded_images::bytes(original).is_some()
        {
            return Some(original.clone());
        }
        if self.copying.insert(file_id.to_owned()) {
            self.sync.send(Command::LoadImage {
                file_id: file_id.to_owned(),
                size: ImageSize::Original,
            });
        }
        None
    }

    /// Copy image can't have `file_id`'s original.
    fn copy_failed(&mut self, file_id: &str, size: ImageSize, update: &mut Update) {
        if size == ImageSize::Original && self.copying.remove(file_id) {
            update.copy_failed = true;
        }
    }

    /// Asks sync for the cards' outside images not yet asked for.
    fn ask_remote_images(&mut self, posts: &[Post]) {
        for image in posts
            .iter()
            .flat_map(|post| &post.embeds)
            .flat_map(crate::embeds::Embed::images)
        {
            self.remote_images.want(&image.url);
        }
    }

    /// Asks sync for the images of image files not yet asked for. Posts
    /// show them as tiles a few hundred points wide, so they get the
    /// preview: the server's thumbnail is about 120 pixels and blurs when
    /// drawn that big.
    ///
    /// The newest posts ask first: they are the ones on screen, and a long
    /// page's older images would otherwise hold theirs up (#622).
    fn ask_thumbnails(&mut self, posts: &[Post]) {
        for file in posts.iter().rev().flat_map(|post| {
            post.files
                .iter()
                .chain(post.embeds.iter().flat_map(crate::embeds::Embed::files))
        }) {
            if crate::attachments::is_image(&file.name)
                && self.asked_thumbnails.insert(file.id.to_string())
            {
                self.sync.send(Command::LoadImage {
                    file_id: file.id.to_string(),
                    size: tile_size(&file.name),
                });
            }
        }
    }

    /// "Public channel created by ada on November 22, 2026.", as the top
    /// of a channel's history says in Mattermost; without the name until
    /// the creator's profile is known.
    fn created_line(&self, channel: &matty_api::models::Channel) -> Option<SharedString> {
        let private = match channel.kind.as_str() {
            "O" => false,
            "P" => true,
            _ => return None,
        };
        let date = jiff::Timestamp::from_millisecond(channel.create_at)
            .ok()
            .filter(|_| channel.create_at > 0)?
            .to_zoned(self.zone.clone())
            .date();
        let date = crate::clock::long_date(date, false, true);
        let creator = self
            .users
            .get(&channel.creator_id)
            .map(|user| crate::transcript::display_name_as(user, self.names));
        Some(match (private, creator) {
            (false, Some(name)) => crate::t!("chan-created-public-by", name = name, date = date),
            (true, Some(name)) => crate::t!("chan-created-private-by", name = name, date = date),
            (false, None) => crate::t!("chan-created-public", date = date),
            (true, None) => crate::t!("chan-created-private", date = date),
        })
    }

    /// The header, purpose and counts as far as they are known; until the
    /// counts come, pins are those among the loaded posts.
    fn details(&self, pinned_loaded: usize) -> Details {
        let text =
            |text: &str| (!text.trim().is_empty()).then(|| SharedString::from(text.to_string()));
        let count = |count: i64| usize::try_from(count).unwrap_or(0);
        Details {
            header: self.channel.as_ref().and_then(|c| text(&c.header)),
            purpose: self.channel.as_ref().and_then(|c| text(&c.purpose)),
            created: self.channel.as_ref().and_then(|c| self.created_line(c)),
            // With no server (`matty --offline` and the web demo) no counts
            // come: the people the pane lists are the best count there is.
            members: match &self.stats {
                Some(stats) => count(stats.member_count),
                None if crate::offline() => self.profiles().len(),
                None => 0,
            },
            pinned: self
                .stats
                .as_ref()
                .map_or(pinned_loaded, |s| count(s.pinnedpost_count)),
            files: self.stats.as_ref().map_or(0, |s| count(s.files_count)),
            guests: self.stats.as_ref().map_or(0, |s| count(s.guest_count)),
            timezones: self.stats.as_ref().map_or(0, |s| s.timezone_count),
            rights: self.rights(),
            delete_others: self.is_system_admin(),
            bookmarks: self.bookmarks_model(),
            apps: self.channel_apps(),
        }
    }

    /// The roles that decide what the user may do in the open channel:
    /// their channel roles, their team roles with `team_user` (and
    /// `team_admin`) from the scheme, and their system roles.
    ///
    /// A channel membership's roles already name its scheme's roles, and
    /// a moderated channel's scheme has its own member role, so adding
    /// `channel_user` too would grant what moderation took away (posting
    /// in a read-only channel). Only a membership that names none falls
    /// back to the default roles.
    fn role_names(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        let mut add = |name: &str| {
            if !name.is_empty() && !names.iter().any(|known| known == name) {
                names.push(name.to_owned());
            }
        };
        if let Some(member) = &self.member {
            if member.roles.trim().is_empty() {
                add("channel_user");
                if member.scheme_admin {
                    add("channel_admin");
                }
            }
            member.roles.split_whitespace().for_each(&mut add);
        }
        if let Some(team) = self.team_member() {
            add("team_user");
            if team.scheme_admin {
                add("team_admin");
            }
            team.roles.split_whitespace().for_each(&mut add);
        }
        if let Some(me) = self.users.get(&self.me.0) {
            me.roles.split_whitespace().for_each(&mut add);
        }
        names
    }

    /// The open channel's team, once its channel loaded; empty for a
    /// direct message.
    fn open_team(&self) -> Option<&str> {
        self.channel
            .as_ref()
            .map(|channel| channel.team_id.as_str())
            .filter(|team| !team.is_empty())
    }

    /// The user's membership in the open channel's team, once known.
    fn team_member(&self) -> Option<&matty_api::models::TeamMember> {
        let team_id = &self.channel.as_ref()?.team_id;
        self.team_roles.as_ref()?.get(team_id)
    }

    /// Asks for the permissions of roles not yet known, and once for the
    /// user's team roles.
    fn ask_roles(&mut self) {
        if !self.asked_team_roles {
            self.asked_team_roles = true;
            self.send(Command::TeamRoles);
        }
        let mut names = self.role_names();
        // Every team's, for whether Team settings shows (#987).
        for member in self.team_roles.iter().flat_map(|roles| roles.values()) {
            for name in Self::team_role_names(member) {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        let names: Vec<String> = names
            .into_iter()
            .filter(|name| !self.roles.contains_key(name) && self.asked_roles.insert(name.clone()))
            .collect();
        if !names.is_empty() {
            self.send(Command::Roles { names });
        }
    }

    /// What the user may do to the open channel, as their roles say. A
    /// system admin may do anything, conversations allow none of it, and
    /// until the roles are known the server decides.
    fn rights(&self) -> crate::channel::ChannelRights {
        let public = match self.open.as_ref().map(|row| &row.kind) {
            Some(ChannelKind::Public) => true,
            Some(ChannelKind::Private) => false,
            _ => {
                // The web app keeps the composer shut in a conversation with
                // someone from another server unless the admin allows it.
                let remote_conversation =
                    !self.shared_channel_dms && self.open.as_ref().is_some_and(|row| row.shared);
                // And in one with nobody left in a team the user is in,
                // where the server keeps messages within teams.
                let no_shared_team = self.dms_within_team
                    && self.open.as_ref().is_some_and(|row| {
                        self.unshared.get(row.id.as_ref()).copied().unwrap_or(false)
                    });
                return crate::channel::ChannelRights {
                    move_thread: self.may_move_threads(),
                    remote_conversation,
                    no_shared_team,
                    ..crate::channel::ChannelRights::NONE
                };
            }
        };
        let names = self.role_names();
        let known = !self.is_system_admin()
            && self.team_roles.is_some()
            && !names.is_empty()
            && names.iter().all(|name| self.roles.contains_key(name));
        let may = |permission: &str| {
            !known
                || names
                    .iter()
                    .filter_map(|name| self.roles.get(name))
                    .any(|permissions| permissions.iter().any(|p| p == permission))
        };
        let either = |public_permission: &str, private_permission: &str| {
            may(if public {
                public_permission
            } else {
                private_permission
            })
        };
        // Town Square is every member's, so it stays as it is.
        let default = self
            .open
            .as_ref()
            .is_some_and(|row| row.handle.as_deref() == Some(DEFAULT_CHANNEL));
        crate::channel::ChannelRights {
            roles: may("manage_channel_roles"),
            members: either(
                "manage_public_channel_members",
                "manage_private_channel_members",
            ),
            edit: either(
                "manage_public_channel_properties",
                "manage_private_channel_properties",
            ),
            archive: !default && either("delete_public_channel", "delete_private_channel"),
            banner: self.channel_banners
                && either(
                    "manage_public_channel_banner",
                    "manage_private_channel_banner",
                ),
            convert: !default
                && if public {
                    may("convert_public_channel_to_private")
                } else {
                    may("convert_private_channel_to_public")
                },
            unarchive: may("manage_team"),
            leave: !default,
            read_only: !may("create_post"),
            move_thread: self.may_move_threads(),
            no_reactions: !may("add_reaction"),
            no_channel_mentions: !may("use_channel_mentions"),
            no_group_mentions: !may("use_group_mentions"),
            flag: self.may_flag(),
            group_synced: self
                .open
                .as_ref()
                .is_some_and(|row| self.group_synced(&row.id)),
            guests_only_removable: default,
            remote_conversation: false,
            no_shared_team: false,
        }
    }

    /// The open channel's membership follows linked LDAP or SAML groups.
    fn group_synced(&self, channel_id: &str) -> bool {
        // The open channel's record, or one just left that a held switch
        // still shows.
        self.channel
            .iter()
            .chain(
                self.recent
                    .iter()
                    .filter_map(|(_, recent)| recent.channel.as_ref()),
            )
            .find(|channel| channel.id == channel_id)
            .is_some_and(|channel| channel.group_constrained)
    }

    /// The open channel's banner as saved (an empty one if it never had
    /// one), when the license offers banners.
    fn channel_banner(&self) -> Option<matty_api::models::ChannelBanner> {
        if !self.channel_banners {
            return None;
        }
        let row = self.open.as_ref()?;
        let channel = self
            .channel
            .as_ref()
            .filter(|channel| channel.id == row.id.as_ref())?;
        Some(channel.banner_info.clone().unwrap_or_default())
    }

    /// Whether people may report messages in the open channel: content
    /// flagging is on for its team. Asks the server once per team.
    fn may_flag(&self) -> bool {
        self.flag_config().is_some()
    }

    /// What reporting a message in the open channel asks, when the
    /// server has reporting on for its team.
    pub fn flag_config(&self) -> Option<Arc<matty_api::models::FlagConfig>> {
        if !self.content_flagging {
            return None;
        }
        let team = self.open_team()?;
        match self.flagging.get(team) {
            Some(config) => config.clone(),
            None => {
                if self.asked_flagging.borrow_mut().insert(team.to_owned()) {
                    self.send(Command::ContentFlagging {
                        team_id: team.to_owned(),
                    });
                }
                None
            }
        }
    }

    /// Whether Move Thread is on and lets the user move threads out of
    /// the open channel, as the server would: their roles and email, and
    /// the settings for private channels and conversations.
    fn may_move_threads(&self) -> bool {
        let (Some(settings), Some(row)) = (&self.move_threads, &self.open) else {
            return false;
        };
        let from = match row.kind {
            ChannelKind::Public => true,
            ChannelKind::Private => settings.from_private,
            ChannelKind::Direct { .. } => settings.from_direct,
            ChannelKind::Group { .. } => settings.from_group,
        };
        from && self
            .users
            .get(&self.me.0)
            .is_some_and(|me| settings.permits(&me.roles, &me.email))
    }

    /// A team's invite link from its invite id; none when the server left
    /// the id out, for someone who may not invite.
    fn invite_link(&self, invite_id: &str) -> Option<SharedString> {
        (!invite_id.is_empty()).then(|| {
            format!(
                "{}/signup_user_complete/?id={invite_id}",
                self.server.trim_end_matches('/')
            )
            .into()
        })
    }

    /// A team member's role names: `team_user` (or `team_guest` for a
    /// guest), `team_admin` from the scheme, and the roles named on the
    /// membership.
    fn team_role_names(member: &matty_api::models::TeamMember) -> Vec<String> {
        let mut names = vec![if member.scheme_guest {
            "team_guest".to_owned()
        } else {
            "team_user".to_owned()
        }];
        if member.scheme_admin {
            names.push("team_admin".to_owned());
        }
        names.extend(member.roles.split_whitespace().map(str::to_owned));
        names
    }

    /// Whether the user may change `team_id`'s settings (`manage_team`).
    /// Until their roles are known, they may not: Team settings stays out
    /// of the menu rather than offering what the server would refuse.
    pub(super) fn may_manage_team(&self, team_id: &str) -> bool {
        self.may_in_team(team_id, &["manage_team"])
    }

    /// Whether the user may manage incoming webhooks or slash commands in
    /// the team (#1071), as the webapp's Integrations entry asks.
    /// The System Console's address, when the user is a system admin.
    pub(super) fn system_console(&self) -> Option<SharedString> {
        self.is_system_admin()
            .then(|| format!("{}/admin_console", self.server.trim_end_matches('/')).into())
    }

    pub(super) fn may_manage_integrations(&self, team_id: &str) -> bool {
        self.may_in_team(
            team_id,
            &[
                "manage_incoming_webhooks",
                "manage_own_incoming_webhooks",
                "manage_slash_commands",
                "manage_own_slash_commands",
                "manage_outgoing_webhooks",
                "manage_own_outgoing_webhooks",
                "create_bot",
                "manage_bots",
                "manage_others_bots",
                "manage_oauth",
                "manage_outgoing_oauth_connections",
            ],
        )
    }

    /// What the user may do in `team_id` that a guest usually may not
    /// (#1282): until their roles are known, everything, as before.
    pub(super) fn team_rights(&self, team_id: &str) -> crate::teams::TeamRights {
        let everything = crate::teams::TeamRights::default();
        if self.is_system_admin() {
            return everything;
        }
        let Some(member) = self
            .team_roles
            .as_ref()
            .and_then(|roles| roles.get(team_id))
        else {
            return everything;
        };
        let Some(me) = self.users.get(&self.me.0) else {
            return everything;
        };
        let mut names = Self::team_role_names(member);
        names.extend(me.roles.split_whitespace().map(str::to_owned));
        if !names.iter().all(|name| self.roles.contains_key(name)) {
            return everything;
        }
        let may = |permission: &str| {
            names
                .iter()
                .filter_map(|name| self.roles.get(name))
                .any(|permissions| permissions.iter().any(|p| p == permission))
        };
        crate::teams::TeamRights {
            invite: may("add_user_to_team") || may("invite_guest"),
            create_public: may("create_public_channel"),
            create_private: may("create_private_channel"),
            browse: may("join_public_channels"),
        }
    }

    /// Whether a team or system role of the user's has any of `wanted`.
    fn may_in_team(&self, team_id: &str, wanted: &[&str]) -> bool {
        if self.is_system_admin() {
            return true;
        }
        let Some(member) = self
            .team_roles
            .as_ref()
            .and_then(|roles| roles.get(team_id))
        else {
            return false;
        };
        let mut names = Self::team_role_names(member);
        if let Some(me) = self.users.get(&self.me.0) {
            names.extend(me.roles.split_whitespace().map(str::to_owned));
        }
        names
            .iter()
            .filter_map(|name| self.roles.get(name))
            .any(|permissions| {
                permissions
                    .iter()
                    .any(|permission| wanted.contains(&permission.as_str()))
            })
    }

    /// Whether the user is a system admin.
    pub(crate) fn is_system_admin(&self) -> bool {
        self.users.get(&self.me.0).is_some_and(|me| {
            me.roles
                .split_whitespace()
                .any(|role| role == "system_admin")
        })
    }

    fn typing_names(&self) -> Vec<SharedString> {
        self.names_of(&self.typing)
    }

    /// Every unsent message, oldest first, whatever its channel.
    fn outbox_rows(&self) -> Vec<matty_sync::Outgoing> {
        let mut rows: Vec<matty_sync::Outgoing> = self
            .outbox
            .values()
            .flat_map(|sends| sends.iter().cloned())
            .collect();
        rows.sort_by_key(|send| send.created_at);
        rows
    }

    fn thread_typing_names(&self) -> Vec<SharedString> {
        self.names_of(&self.thread_typing)
    }

    /// Who is typing in each channel, by name.
    fn channel_typing_names(&self) -> TypingByChannel {
        self.channel_typing
            .iter()
            .map(|(channel, typing)| (channel.clone().into(), self.names_of(typing)))
            .collect()
    }

    /// `user_id` started or kept typing in `channel_id`.
    fn note_typing(&mut self, channel_id: &str, user_id: &str, update: &mut Update) {
        let typing = self
            .channel_typing
            .entry(channel_id.to_string())
            .or_default();
        typing.retain(|(id, _)| id != user_id);
        typing.push((user_id.to_string(), Instant::now()));
        update.channel_typing = Some(self.channel_typing_names());
    }

    fn names_of(&self, typing: &[(String, Instant)]) -> Vec<SharedString> {
        typing
            .iter()
            .map(|(user_id, _)| {
                self.users
                    .get(user_id)
                    .map(|user| crate::transcript::display_name_as(user, self.names))
                    .unwrap_or_else(|| "Someone".into())
                    .into()
            })
            .collect()
    }

    /// Whether Channel files lists the file `file_id`.
    fn listed_file(&self, file_id: &str) -> bool {
        self.channel_files
            .as_ref()
            .and_then(|(_, files)| files.as_ref())
            .is_some_and(|files| files.iter().any(|file| file.id == file_id))
    }

    /// The open channel's members once their full list loaded, admins
    /// first; until then everyone with a post in its snapshot, first
    /// poster first.
    fn profiles(&self) -> Vec<UserProfile> {
        if let Some(members) = &self.members {
            return members
                .user_ids
                .iter()
                .filter_map(|id| self.users.get(id))
                .map(|user| self.profile(user))
                .collect();
        }
        let mut seen = std::collections::HashSet::new();
        self.posts
            .iter()
            .flat_map(|posts| posts.iter())
            .filter(|post| seen.insert(post.user_id.as_str()))
            .filter_map(|post| self.users.get(&post.user_id))
            .map(|user| self.profile(user))
            .collect()
    }

    /// The ids of the open channel's admins, once its members loaded.
    fn admins(&self) -> Vec<SharedString> {
        self.members.as_ref().map_or_else(Vec::new, |members| {
            members
                .user_ids
                .iter()
                .filter(|id| members.admins.contains(id.as_str()))
                .map(|id| SharedString::from(id.clone()))
                .collect()
        })
    }

    /// Loads a person's custom profile attributes for their profile, once,
    /// when the license has them; they come as [`Update::profiles`] and
    /// [`Update::profile_attributes`].
    pub fn want_profile_attributes(&self, user_id: &str) {
        if self.profile_attributes
            && !self.attributes.contains_key(user_id)
            && self
                .asked_attributes
                .borrow_mut()
                .insert(user_id.to_owned())
        {
            self.send(Command::ProfileAttributes {
                user_id: user_id.to_owned(),
            });
        }
    }

    /// Loads the user's own custom profile attributes for Edit profile,
    /// after setting `values` (by field id) when given, when the license
    /// has them; they come as [`Update::own_profile_attributes`].
    pub fn own_profile_attributes(&self, values: Option<HashMap<String, serde_json::Value>>) {
        if self.profile_attributes {
            self.send(Command::OwnProfileAttributes { values });
        }
    }

    /// Whether the open channel's member list came from the server; until
    /// then its people are guessed from who posted, which can include
    /// someone who has since left or only added others (#958).
    pub fn members_loaded(&self) -> bool {
        self.members.is_some()
    }

    /// Loads `channel_id`'s full member list for Channel info (#208); it
    /// comes as [`Update::profiles`] and [`Update::admins`]. The list is
    /// the open channel's, so it loads only while `channel_id` is open: a
    /// pane still showing the channel left asks nothing.
    pub fn load_members(&self, channel_id: &str) {
        if self.is_open(channel_id) {
            self.send(Command::ChannelMembers {
                channel_id: channel_id.to_owned(),
            });
        }
    }

    /// Makes a member of `channel_id` its admin, or a plain member again;
    /// the server's list follows.
    pub fn set_channel_admin(&self, channel_id: &str, user_id: &str, admin: bool) {
        self.send(Command::SetChannelAdmin {
            channel_id: channel_id.to_owned(),
            user_id: user_id.to_owned(),
            admin,
        });
    }

    /// Removes someone from `channel_id`. While it is open, they leave its
    /// loaded member list at once and the members and admins left come
    /// back; the new counts follow.
    pub fn remove_member(
        &mut self,
        channel_id: &str,
        user_id: &str,
    ) -> Option<(Vec<UserProfile>, Vec<SharedString>)> {
        self.send(Command::RemoveMember {
            channel_id: channel_id.to_owned(),
            user_id: user_id.to_owned(),
        });
        if !self.is_open(channel_id) {
            return None;
        }
        let members = self.members.as_mut()?;
        members.user_ids.retain(|id| id != user_id);
        members.admins.remove(user_id);
        Some((self.profiles(), self.admins()))
    }

    /// Drops typing notices older than [`TYPING_FOR`]; the names left in
    /// the channel and in the open thread, for each where any went.
    pub fn expire_typing(
        &mut self,
        now: Instant,
    ) -> (
        Option<Vec<SharedString>>,
        Option<Vec<SharedString>>,
        Option<TypingByChannel>,
    ) {
        let fresh =
            |(_, since): &(String, Instant)| now.saturating_duration_since(*since) < TYPING_FOR;
        let (channel, thread) = (self.typing.len(), self.thread_typing.len());
        self.typing.retain(fresh);
        self.thread_typing.retain(fresh);
        let elsewhere: usize = self.channel_typing.values().map(Vec::len).sum();
        for typing in self.channel_typing.values_mut() {
            typing.retain(fresh);
        }
        self.channel_typing.retain(|_, typing| !typing.is_empty());
        let left: usize = self.channel_typing.values().map(Vec::len).sum();
        (
            (self.typing.len() != channel).then(|| self.typing_names()),
            (self.thread_typing.len() != thread).then(|| self.thread_typing_names()),
            (left != elsewhere).then(|| self.channel_typing_names()),
        )
    }

    /// Searches the shown team; the results come as [`Update::search`].
    pub fn search(&mut self, terms: &str) {
        let Some(team_id) = self.team.clone() else {
            return;
        };
        let offset = self.zone.to_offset(jiff::Timestamp::now()).seconds();
        self.search = Some((terms.to_owned(), None));
        self.search_page = (0, false, false);
        self.search_files = Arc::from(Vec::new());
        self.send(Command::Search {
            team_id,
            terms: terms.to_owned(),
            time_zone_offset: offset,
            page: 0,
            all_teams: self.search_all_teams,
        });
    }

    /// This team or All teams, for someone on more than one team; `None`
    /// for someone on one.
    pub fn search_scope(&self) -> Option<bool> {
        (self.teams.len() > 1).then_some(self.search_all_teams)
    }

    /// Searches every team from now on, or only the shown one.
    pub fn set_search_all_teams(&mut self, all: bool) {
        self.search_all_teams = all;
    }

    /// Asks for the search's next page; it comes as [`Update::search`]
    /// with the results so far.
    pub fn search_more(&mut self) -> Option<crate::right_pane::SearchModel> {
        let (page, more, loading) = self.search_page;
        let (terms, Some(_)) = self.search.as_ref()? else {
            return None;
        };
        if !more || loading {
            return None;
        }
        let team_id = self.team.clone()?;
        let offset = self.zone.to_offset(jiff::Timestamp::now()).seconds();
        self.send(Command::Search {
            team_id,
            terms: terms.clone(),
            time_zone_offset: offset,
            page: page + 1,
            all_teams: self.search_all_teams,
        });
        self.search_page = (page + 1, more, true);
        self.search_model()
    }

    /// What search's `in:` and `from:` can suggest: the shown team's
    /// public and private channels, and the people Matty has seen.
    pub fn search_hints(&self) -> crate::right_pane::SearchHints {
        let channels = self
            .team
            .as_ref()
            .and_then(|team| self.sections.get(team))
            .into_iter()
            .flat_map(|sections| sections.iter())
            .flat_map(|section| section.channels.iter())
            .filter(|channel| matches!(channel.kind.as_str(), "O" | "P"))
            .map(|channel| {
                (
                    channel.name.clone().into(),
                    channel.display_name.clone().into(),
                )
            })
            .collect();
        let mut people: Vec<_> = self
            .users
            .values()
            .filter(|user| user.delete_at == 0 && !user.username.is_empty())
            .map(|user| {
                (
                    user.username.clone().into(),
                    crate::transcript::display_name(user).into(),
                    user.id.clone().into(),
                )
            })
            .collect();
        people.sort();
        crate::right_pane::SearchHints {
            channels,
            people,
            today: Some(jiff::Timestamp::now().to_zoned(self.zone.clone()).date()),
        }
    }

    /// Loads the user's saved posts; they come as [`Update::listing`].
    pub fn show_saved(&mut self) {
        self.show_listing(matty_sync::Listing::Saved);
    }

    /// Loads a post's edit history (#963); it comes as [`Update::listing`].
    pub fn show_edit_history(&mut self, post_id: &str) {
        self.show_listing(matty_sync::Listing::EditHistory {
            post_id: post_id.to_owned(),
        });
    }

    /// The post whose open edit history no longer matches its message,
    /// such as right after Restore (#963).
    fn edit_history_stale(&self, posts: &[matty_api::models::Post]) -> Option<String> {
        let Some((matty_sync::Listing::EditHistory { post_id }, Some(shown))) = &self.listing
        else {
            return None;
        };
        let current = shown.first()?;
        posts
            .iter()
            .any(|post| &post.id == post_id && post.edit_at != current.edit_at)
            .then(|| post_id.clone())
    }

    /// Loads a channel's pinned posts; they come as [`Update::listing`].
    pub fn show_pinned(&mut self, channel_id: &str) {
        self.show_listing(matty_sync::Listing::Pinned {
            channel_id: channel_id.to_owned(),
        });
    }

    /// Loads the shown team's recent mentions of the user: an "or" search
    /// for their mention keys, as the webapp does. They come as
    /// [`Update::listing`].
    pub fn show_mentions(&mut self) {
        let Some(team_id) = self.team.clone() else {
            return;
        };
        self.show_listing(matty_sync::Listing::Mentions {
            team_id,
            terms: mention_terms(&self.prefs.keys),
        });
    }

    /// Loads the unread digest (#223): the first unread posts of each of
    /// `channel_ids`, in that order. They come as [`Update::listing`].
    pub fn show_unreads(&mut self, channel_ids: Vec<String>) {
        self.show_listing(matty_sync::Listing::Unreads {
            channel_ids,
            collapsed_threads: self.threads_on.unwrap_or(false),
        });
    }

    fn show_listing(&mut self, listing: matty_sync::Listing) {
        self.listing = Some((listing.clone(), None));
        self.send(Command::LoadListing(listing));
    }

    /// The right pane moved on from the listing.
    pub fn close_listing(&mut self) {
        self.listing = None;
    }

    /// Whether the user saved the post.
    pub fn is_saved(&self, post_id: &str) -> bool {
        self.saved.contains(post_id)
    }

    /// Saves or unsaves a post: shown at once, sent to the server.
    pub fn set_saved(&mut self, post_id: &str, saved: bool) {
        self.send(Command::SetSaved {
            post_id: post_id.to_owned(),
            saved,
        });
    }

    /// Asks the server to remind the user of a post; the system bot posts
    /// the reminder in a DM when it is due.
    pub fn remind(&self, post_id: &str, at: crate::channel::RemindAt) {
        self.send(Command::SetReminder {
            post_id: post_id.to_owned(),
            target_time: at.target(jiff::Timestamp::now(), &self.zone),
        });
    }

    /// The people and channels an interactive dialog's menus offer (#211).
    pub fn menu_sources(&self) -> crate::interactive_dialog::MenuSources {
        crate::interactive_dialog::MenuSources {
            people: crate::interactive::people(&self.users, self.names),
            channels: crate::interactive::channels(
                self.sections.values().flat_map(|sections| sections.iter()),
            ),
        }
    }

    /// Presses an interactive message's button or picks from its menu
    /// (#211): the control waits until the server answers.
    pub fn run_post_action(&mut self, choice: &crate::interactive::ActionChoice) -> Update {
        self.interactive.sent(choice);
        self.send(Command::RunPostAction {
            post_id: choice.post_id.to_string(),
            action_id: choice.action_id.to_string(),
            selected_option: choice.selected.as_ref().map(ToString::to_string),
            cookie: choice.cookie.to_string(),
        });
        Update {
            channel: self.channel_update(),
            thread: self.thread_model(),
            ..Update::default()
        }
    }

    /// Forgets an ephemeral message the user dismissed. The view it was
    /// dismissed in has already removed it; the other one, channel or
    /// thread, drops it with the update.
    pub fn dismiss_ephemeral(&mut self, post_id: &str) -> Update {
        if !self.interactive.dismiss(post_id) {
            return Update::default();
        }
        Update {
            channel: self.channel_update(),
            thread: self.thread_model(),
            ..Update::default()
        }
    }

    /// Pins or unpins a post; the edited post comes back over the socket.
    pub fn set_pinned(&mut self, post_id: &str, pinned: bool) {
        self.send(Command::SetPinned {
            post_id: post_id.to_owned(),
            pinned,
        });
    }

    /// Whether a channel's new posts pin or unpin one against the open
    /// Pinned listing, which then loads again.
    fn pins_changed(&self, channel_id: &str, posts: &[matty_api::models::Post]) -> bool {
        let Some((matty_sync::Listing::Pinned { channel_id: shown }, Some(listed))) = &self.listing
        else {
            return false;
        };
        shown == channel_id
            && posts.iter().any(|post| {
                let listed = listed.iter().any(|pinned| pinned.id == post.id);
                post.is_pinned != listed && post.delete_at == 0 || listed && post.delete_at != 0
            })
    }

    /// The listing as the pane shows it, once its posts have come.
    fn listing_content(&mut self) -> Option<crate::right_pane::RightPaneContent> {
        use crate::right_pane::RightPaneContent;
        let (listing, Some(posts)) = self.listing.as_ref()? else {
            return None;
        };
        let viewer = crate::transcript::Viewer {
            user_id: &self.me.0,
            keys: &self.prefs.keys,
            saved: &self.saved,
            zone: &self.zone,
            now: jiff::Timestamp::now(),
            link_previews: self.link_previews,
            collapsed_threads: self.threads_on.unwrap_or(false),
            names: self.names,
            join_leave: self.join_leave,
            guest_tags: self.guest_tags,
        };
        let mut listed: Vec<_> = posts
            .iter()
            // Mattermost keeps a post's earlier versions as deleted copies.
            .filter(|post| {
                post.delete_at == 0 || matches!(listing, matty_sync::Listing::EditHistory { .. })
            })
            // An unsaved post leaves the Saved listing at once.
            .filter(|post| {
                !matches!(listing, matty_sync::Listing::Saved) || self.saved.contains(&post.id)
            })
            .map(|post| crate::right_pane::ListedPost {
                channel_id: post.channel_id.clone().into(),
                channel_name: self.listed_place(post, None),
                plain_name: self.channel_name(&post.channel_id).unwrap_or_default(),
                post: crate::transcript::listed_with_replies(post, &self.users, &viewer),
            })
            .collect();
        let listing = listing.clone();
        self.fill_listed(&mut listed);
        Some(match &listing {
            matty_sync::Listing::Saved => RightPaneContent::Saved(listed),
            matty_sync::Listing::EditHistory { .. } => RightPaneContent::EditHistory(listed),
            matty_sync::Listing::Mentions { .. } => RightPaneContent::Mentions(listed),
            matty_sync::Listing::Unreads { .. } => RightPaneContent::Unreads(listed),
            // One channel's pins, named in the pane's header only.
            matty_sync::Listing::Pinned { channel_id } => RightPaneContent::Pinned {
                channel_name: self.channel_name(channel_id).unwrap_or_default(),
                direct: self.is_direct(channel_id),
                posts: listed
                    .into_iter()
                    .map(|listed| crate::right_pane::ListedPost {
                        channel_name: SharedString::default(),
                        plain_name: SharedString::default(),
                        ..listed
                    })
                    .collect(),
            },
        })
    }

    /// Redraws the listing and search results when one of their posts
    /// `shows` what just changed.
    fn refresh_listed(&mut self, shows: impl Fn(&Post) -> bool, update: &mut Update) {
        let listed = |posts: &[crate::right_pane::ListedPost]| {
            posts.iter().any(|listed| shows(&listed.post))
        };
        if let Some(listing) = self
            .listing_content()
            .filter(|content| listed(crate::right_pane::ListedPost::of(content)))
        {
            update.listing = Some(listing);
        }
        if let Some(search) = self.search_model().filter(|model| listed(&model.results)) {
            update.search = Some(search);
        }
    }

    /// Puts the image tiles and card images that have landed on listed
    /// posts, as in the channel, and asks for the rest.
    fn fill_listed(&mut self, listed: &mut [crate::right_pane::ListedPost]) {
        for post in listed.iter_mut().map(|listed| &mut listed.post) {
            let crate::channel::Post { files, embeds, .. } = post;
            for file in files
                .iter_mut()
                .chain(embeds.iter_mut().flat_map(crate::embeds::Embed::files_mut))
            {
                self.fill_file(file);
            }
            for image in embeds.iter_mut().flat_map(crate::embeds::Embed::images_mut) {
                image.loaded = self.remote_images.image(&image.url);
            }
        }
        let posts: Vec<_> = listed.iter().map(|listed| listed.post.clone()).collect();
        self.ask_thumbnails(&posts);
        self.ask_remote_images(&posts);
    }

    /// Shows the thread under `root_id` in the right pane; its posts come
    /// as [`Update::thread`] now and whenever they change.
    /// The root of the thread sync keeps up to date, if any.
    pub fn open_thread_root(&self) -> Option<&str> {
        self.thread.as_ref().map(|(root, _)| root.as_str())
    }

    /// Drops what [`Self::recent_threads`] kept of a thread once it may no
    /// longer be what the thread shows: a reply arrived, a post in it was
    /// edited, deleted or reacted to, or the user left its channel.
    fn forget_recent_threads(&mut self, change: &ChangeSet) {
        if self.recent_threads.is_empty() {
            return;
        }
        let holds =
            |posts: &[matty_api::models::Post], id: &str| posts.iter().any(|post| post.id == id);
        match change {
            ChangeSet::Arrived(arrived) => {
                let post = &arrived.post;
                self.recent_threads.retain(|(root, posts, _)| {
                    *root != post.root_id && *root != post.id && !holds(posts, &post.id)
                });
            }
            ChangeSet::PostChanged(post) => self
                .recent_threads
                .retain(|(root, posts, _)| *root != post.root_id && !holds(posts, &post.id)),
            ChangeSet::ReactionChanged { reaction, .. } => self
                .recent_threads
                .retain(|(_, posts, _)| !holds(posts, &reaction.post_id)),
            ChangeSet::LeftChannel { channel_id }
            | ChangeSet::RemovedFromChannel { channel_id, .. } => {
                self.recent_threads.retain(|(_, posts, _)| {
                    posts
                        .first()
                        .is_none_or(|root| root.channel_id != *channel_id)
                });
            }
            _ => {}
        }
    }

    /// Opens the thread under `root_id` in sync, which publishes its posts
    /// now and as they change. A thread kept from before (see
    /// [`Self::recent_threads`]) comes back at once, as its model, for its
    /// first frame.
    pub fn open_thread(&mut self, root_id: &str) -> Option<crate::right_pane::ThreadModel> {
        if self
            .thread
            .as_ref()
            .is_some_and(|(open, _)| open == root_id)
        {
            return None;
        }
        self.close_thread();
        let kept = self
            .recent_threads
            .iter()
            .find(|(root, ..)| root == root_id)
            .map(|(_, posts, older)| (posts.clone(), *older));
        self.thread_pages = (kept.as_ref().is_some_and(|(_, older)| *older), false);
        self.thread = Some((root_id.to_owned(), kept.map(|(posts, _)| posts)));
        self.thread_looked_up = self.thread_list.is_some();
        self.thread_read_at = self.unread_after(root_id);
        self.send(Command::OpenThread {
            root_id: root_id.to_owned(),
        });
        self.thread_model()
    }

    /// The open thread comes back on screen, after something else took its
    /// place: its "New messages" line goes where it does when it opens.
    pub fn reopen_thread(&mut self) -> Option<crate::right_pane::ThreadModel> {
        let root_id = self.open_thread_root()?.to_owned();
        self.thread_read_at = self.unread_after(&root_id);
        self.thread_model()
    }

    /// When the user last read the thread under `root_id`, if it has
    /// unread replies.
    fn unread_after(&self, root_id: &str) -> Option<i64> {
        let (threads, ..) = self.thread_list.as_ref()?;
        threads
            .iter()
            .find(|thread| thread.id == root_id && thread.unread_replies > 0)
            .map(|thread| thread.last_viewed_at)
    }

    /// Puts the open thread's "New messages" line above replies that came
    /// while nobody saw it (`seen` is the thread the user sees), or that
    /// were waiting when it opened before the list came. It stays there
    /// once they are read. Whether it moved.
    fn line_new_replies(&mut self, seen: Option<&str>) -> bool {
        let Some(root_id) = self.open_thread_root() else {
            return false;
        };
        let seen = seen == Some(root_id);
        let unread_after = self.unread_after(root_id);
        let waited = !std::mem::replace(&mut self.thread_looked_up, true);
        if unread_after.is_none() || unread_after == self.thread_read_at || (seen && !waited) {
            return false;
        }
        self.thread_read_at = unread_after;
        true
    }

    /// Whether the user reads with collapsed reply threads.
    pub fn threads_collapsed(&self) -> bool {
        self.threads_on.unwrap_or(false)
    }

    /// The right pane moved on from the thread.
    /// The channel of a post on screen: in the open thread, the channel or
    /// the listing.
    /// With collapsed reply threads on, the root of a reply in a listing
    /// (search, saved, pinned, mentions): jumping to it opens that thread,
    /// as the channel itself shows only roots.
    pub fn collapsed_root(&self, post_id: &str) -> Option<String> {
        if !self.threads_on.unwrap_or(false) {
            return None;
        }
        let search = self.search.as_ref().and_then(|(_, posts)| posts.as_deref());
        let listing = self
            .listing
            .as_ref()
            .and_then(|(_, posts)| posts.as_deref());
        search
            .into_iter()
            .chain(listing)
            .flat_map(|posts| posts.iter())
            .find(|post| post.id == post_id)
            .map(|post| post.root_id.clone())
            .filter(|root| !root.is_empty())
    }

    /// With collapsed reply threads on, whether a post on screen is a
    /// reply: marking it unread marks its thread, not its channel.
    pub fn unread_in_thread(&self, post_id: &str) -> bool {
        if !self.threads_on.unwrap_or(false) {
            return false;
        }
        let thread = self.thread.as_ref().and_then(|(_, posts)| posts.as_deref());
        let listing = self
            .listing
            .as_ref()
            .and_then(|(_, posts)| posts.as_deref());
        thread
            .into_iter()
            .chain(self.posts.as_deref())
            .chain(listing)
            .flat_map(|posts| posts.iter())
            .any(|post| post.id == post_id && !post.root_id.is_empty())
    }

    pub fn post_channel(&self, post_id: &str) -> Option<String> {
        let thread = self.thread.as_ref().and_then(|(_, posts)| posts.as_deref());
        let listing = self
            .listing
            .as_ref()
            .and_then(|(_, posts)| posts.as_deref());
        thread
            .into_iter()
            .chain(self.posts.as_deref())
            .chain(listing)
            // The channel left last may still be on screen while the next
            // one's posts come (the window's held switch).
            .chain(self.recent.iter().map(|(_, recent)| &*recent.posts))
            .flat_map(|posts| posts.iter())
            // A reply is in its thread's channel, the root loaded or not.
            .find(|post| post.id == post_id || post.root_id == post_id)
            .map(|post| post.channel_id.clone())
    }

    /// A loaded post's text and files as the server last sent them, for
    /// Undo after an edit.
    pub fn post_content(&self, post_id: &str) -> Option<(String, Vec<String>)> {
        let thread = self.thread.as_ref().and_then(|(_, posts)| posts.as_deref());
        let listing = self
            .listing
            .as_ref()
            .and_then(|(_, posts)| posts.as_deref());
        thread
            .into_iter()
            .chain(self.posts.as_deref())
            .chain(listing)
            // The channel left last may still be on screen while the next
            // one's posts come (the window's held switch).
            .chain(self.recent.iter().map(|(_, recent)| &*recent.posts))
            .flat_map(|posts| posts.iter())
            .find(|post| post.id == post_id)
            .map(|post| (post.message.clone(), post.file_ids.clone()))
    }

    /// Whether a loaded post is the user's own.
    pub fn post_is_mine(&self, post_id: &str) -> bool {
        let thread = self.thread.as_ref().and_then(|(_, posts)| posts.as_deref());
        let listing = self
            .listing
            .as_ref()
            .and_then(|(_, posts)| posts.as_deref());
        thread
            .into_iter()
            .chain(self.posts.as_deref())
            .chain(listing)
            .flat_map(|posts| posts.iter())
            .any(|post| post.id == post_id && post.user_id == self.me.0)
    }

    pub fn close_thread(&mut self) {
        self.thread_typing.clear();
        if let Some((root_id, posts)) = self.thread.take() {
            if let Some(posts) = posts {
                self.recent_threads.retain(|(root, ..)| *root != root_id);
                if self.recent_threads.len() >= RECENT_THREADS {
                    self.recent_threads.remove(0);
                }
                self.recent_threads
                    .push((root_id.clone(), posts, self.thread_pages.0));
            }
            self.send(Command::CloseThread { root_id });
        }
    }

    /// Stops following what the window showed, as it moves to another
    /// server: the engine runs on for this one's badges (#206).
    pub fn release(mut self) {
        if let Some(row) = self.open.take() {
            self.send(Command::CloseChannel {
                channel_id: row.id.to_string(),
            });
        }
        self.close_thread();
        if let Some(team_id) = self.team.take() {
            self.send(Command::CloseThreadList { team_id });
        }
    }

    /// Names people in `names` from now on (#156): the views on screen
    /// come back renamed.
    /// Takes the words that notify in one channel only, so that channel's
    /// messages highlight them (#1770).
    pub fn set_channel_words(&mut self, words: &[(String, Vec<String>)]) -> Update {
        let mut update = Update::default();
        if words == self.channel_words.as_slice() {
            return update;
        }
        self.channel_words = words.to_vec();
        if self.posts.is_some() {
            update.channel = self.channel_update();
        }
        update.thread = self.thread_model();
        update
    }

    /// The user's mention keys in `channel_id`: their own, with that
    /// channel's words highlighted (#1770).
    fn keys_in(&self, channel_id: &str) -> std::borrow::Cow<'_, matty_notify::MentionKeys> {
        match self
            .channel_words
            .iter()
            .find(|(channel, _)| channel == channel_id)
        {
            Some((_, words)) => {
                let mut keys = self.prefs.keys.clone();
                keys.highlight.extend(words.iter().cloned());
                std::borrow::Cow::Owned(keys)
            }
            None => std::borrow::Cow::Borrowed(&self.prefs.keys),
        }
    }

    /// Whether the team rail counts `@channel`, `@all` and `@here` in
    /// muted channels, as the app icon does.
    pub fn set_count_muted_wide(&mut self, count: bool) -> Update {
        let mut update = Update::default();
        if count != self.count_muted_wide {
            self.count_muted_wide = count;
            update.teams = Some(self.rail_teams());
        }
        update
    }

    /// How many direct messages show while the account never chose.
    pub fn set_dm_limit_unset(&mut self, limit: usize) -> Update {
        self.dm_limit_unset = limit;
        let limit = self.dm_limit_chosen.unwrap_or(limit);
        let mut update = Update::default();
        if limit != self.dm_limit {
            self.dm_limit = limit;
            update.categories = self.shown_categories();
        }
        update
    }

    pub fn set_names(&mut self, names: crate::settings::NameFormat) -> Update {
        if names == self.names {
            return Update::default();
        }
        self.names = names;
        self.rebuild_shown()
    }

    /// Writes every shown date again after the user picked another way
    /// of writing them (#2042): posts keep their day lines as text.
    pub fn set_date_style(&mut self, style: crate::clock::DateStyle) -> Update {
        if style == self.date_style {
            return Update::default();
        }
        self.date_style = style;
        self.rebuild_shown()
    }

    /// Everything on screen built again, for a change in how names or
    /// dates are written.
    fn rebuild_shown(&mut self) -> Update {
        // A direct message's header takes the new format with its row.
        let mut update = Update {
            categories: self.shown_categories(),
            ..Update::default()
        };
        self.follow_open_name(&mut update);
        if self.posts.is_some() {
            update.channel = self.channel_update();
            update.profiles = Some(self.profiles());
        }
        update.thread = self.thread_model();
        if self.thread_list.is_some() {
            update.threads = Some(self.threads_model());
        }
        update.search = self.search_model();
        update
    }

    /// Whether a draft's link is worth asking the server about (#187).
    pub fn link_previews(&self) -> bool {
        self.link_previews
    }

    /// The open thread's channel, for a reply: the root's own.
    pub fn thread_channel(&self) -> Option<String> {
        let (_, posts) = self.thread.as_ref()?;
        Some(posts.as_ref()?.first()?.channel_id.clone())
    }

    /// The unread replies of the thread under `root_id` and the mentions
    /// of the user in them, as the shown team's list has them: none for a
    /// thread the user does not follow.
    fn unread_in(&self, root_id: &str) -> (usize, usize) {
        self.thread_list
            .as_ref()
            .and_then(|(threads, ..)| threads.iter().find(|thread| thread.id == root_id))
            .map_or((0, 0), |thread| {
                (
                    usize::try_from(thread.unread_replies).unwrap_or(0),
                    usize::try_from(thread.unread_mentions).unwrap_or(0),
                )
            })
    }

    /// Redraws the open channel's footers whose thread has other unread
    /// replies than the one on screen says; most lists change none.
    fn refresh_reply_footers(&mut self, update: &mut Update) {
        let stale = self.shown.iter().flatten().any(|post| {
            post.replies.as_ref().is_some_and(|replies| {
                self.unread_in(&post.id) != (replies.unread_replies, replies.unread_mentions)
            })
        });
        if stale && update.channel.is_none() {
            update.channel = self.channel_update();
        }
    }

    /// [`Self::apply`], in a window where the user sees the thread under
    /// `seen`: its new replies are read as they come, and never show as
    /// unread.
    pub fn apply_seeing(&mut self, change: &ChangeSet, seen: Option<&str>) -> Update {
        self.seen_thread = seen.map(str::to_owned);
        let update = self.apply(change);
        self.seen_thread = None;
        update
    }

    /// The user sees the thread under `root_id`: its new replies are read,
    /// here at once and on the server.
    pub fn see_thread(&mut self, root_id: &str) -> Update {
        let mut update = Update::default();
        if self.read_listed(root_id) {
            update.threads = Some(self.threads_model());
            self.refresh_reply_footers(&mut update);
        }
        update
    }

    /// Reads the thread under `root_id` when the list has it unread, in
    /// the list too, ahead of sync's answer.
    fn read_listed(&mut self, root_id: &str) -> bool {
        let Some((threads, ..)) = &mut self.thread_list else {
            return false;
        };
        let Some(at) = threads.iter().position(|thread| {
            thread.id == root_id && (thread.unread_replies > 0 || thread.unread_mentions > 0)
        }) else {
            return false;
        };
        let mut read = threads.to_vec();
        read[at].unread_replies = 0;
        read[at].unread_mentions = 0;
        *threads = Arc::from(read);
        self.read_thread(root_id);
        true
    }

    /// The user read the thread under `root_id`.
    pub fn read_thread(&self, root_id: &str) {
        if let Some(team_id) = self.team.clone() {
            self.send(Command::ReadThread {
                team_id,
                root_id: root_id.to_owned(),
            });
        }
    }

    /// The thread pane reached its oldest loaded reply (#122).
    pub fn load_older_replies(&self, root_id: &str) {
        if self
            .thread
            .as_ref()
            .is_some_and(|(open, _)| open == root_id)
        {
            self.send(Command::LoadOlderReplies {
                root_id: root_id.to_owned(),
            });
        }
    }

    /// The Threads list reached its last row (#122).
    pub fn load_more_threads(&self) {
        if let Some(team_id) = self.team.clone() {
            self.send(Command::LoadMoreThreads { team_id });
        }
    }

    /// Mark the thread under `root_id` unread from its newest reply.
    pub fn unread_thread(&self, root_id: &str) {
        if let Some(team_id) = self.team.clone() {
            self.send(Command::UnreadThread {
                team_id,
                root_id: root_id.to_owned(),
            });
        }
    }

    /// "Mark all as read" in the Threads view.
    pub fn read_all_threads(&self) {
        if let Some(team_id) = self.team.clone() {
            self.send(Command::ReadAllThreads { team_id });
        }
    }

    /// Follow or unfollow the thread under `root_id`.
    pub fn follow_thread(&self, root_id: &str, follow: bool) {
        if let Some(team_id) = self.team.clone() {
            self.send(Command::FollowThread {
                team_id,
                root_id: root_id.to_owned(),
                follow,
            });
        }
    }

    /// The shown team's followed threads as the Threads view lists them;
    /// a thread whose root is not cached yet waits for it.
    fn threads_model(&self) -> crate::threads::ThreadsModel {
        let Some((threads, roots, more, failed)) = &self.thread_list else {
            return crate::threads::ThreadsModel::default();
        };
        let viewer = crate::transcript::Viewer {
            user_id: &self.me.0,
            keys: &self.prefs.keys,
            saved: &self.saved,
            zone: &self.zone,
            now: jiff::Timestamp::now(),
            link_previews: self.link_previews,
            collapsed_threads: self.threads_on.unwrap_or(false),
            names: self.names,
            join_leave: self.join_leave,
            guest_tags: self.guest_tags,
        };
        let roots_by_id: HashMap<&str, &matty_api::models::Post> =
            roots.iter().map(|root| (root.id.as_str(), root)).collect();
        let rows = threads
            .iter()
            .filter_map(|thread| {
                let root = *roots_by_id.get(thread.id.as_str())?;
                let channel = self.channel_name(&root.channel_id).unwrap_or_default();
                let mut row =
                    crate::transcript::thread_row(thread, root, channel, &self.users, &viewer);
                row.thread.direct = self.is_direct(&root.channel_id);
                Some(row)
            })
            .collect();
        crate::threads::ThreadsModel {
            threads: rows,
            loading: false,
            more: *more,
            failed: *failed,
        }
    }

    /// The people `root` @mentions by username who have not replied in
    /// `replies`: not the author, not `@channel`-style or group mentions
    /// (no such user), not bots or deactivated people.
    fn waiting_on(
        &self,
        root: &matty_api::models::Post,
        replies: &[matty_api::models::Post],
    ) -> Vec<SharedString> {
        // Code notifies nobody.
        let text = matty_notify::mention::without_code(&root.message);
        let mut waiting: Vec<SharedString> = Vec::new();
        for name in mention_names(&text) {
            let Some(user) = self.users.values().find(|user| user.username == name) else {
                continue;
            };
            let answered = replies
                .iter()
                .any(|reply| reply.user_id == user.id && reply.delete_at == 0);
            if user.id == root.user_id
                || user.is_bot
                || user.delete_at != 0
                || answered
                || waiting.iter().any(|known| known.as_ref() == user.username)
            {
                continue;
            }
            waiting.push(user.username.clone().into());
        }
        waiting
    }

    /// The open thread as the pane shows it.
    fn thread_model(&mut self) -> Option<crate::right_pane::ThreadModel> {
        let (_, Some(posts)) = self.thread.as_ref()? else {
            return None;
        };
        let posts = crate::interactive::with_thread_ephemeral(posts, self.interactive.ephemeral());
        let (root, replies) = posts.split_first()?;
        let keys = self.keys_in(&root.channel_id);
        let viewer = crate::transcript::Viewer {
            user_id: &self.me.0,
            keys: &keys,
            saved: &self.saved,
            zone: &self.zone,
            now: jiff::Timestamp::now(),
            link_previews: self.link_previews,
            collapsed_threads: self.threads_on.unwrap_or(false),
            names: self.names,
            join_leave: self.join_leave,
            guest_tags: self.guest_tags,
        };
        let shown = |post| crate::transcript::listed_post(post, &self.users, &viewer);
        // The server no longer has the root, as after a data retention
        // policy: a note stands in for it and the thread takes no replies,
        // as in the web app.
        let gone = root.kind == matty_api::models::Post::ROOT_GONE;
        let mut root_shown = shown(root);
        // Without any reply cached the stand-in knows no channel; it was
        // opened from the one on screen.
        let channel_id = match (&self.open, root.channel_id.is_empty()) {
            (Some(open), true) => open.id.to_string(),
            _ => root.channel_id.clone(),
        };
        if gone {
            root_shown.author = "System".into();
            // Deleted while the thread was open, rather than by a policy.
            root_shown.body = if root.delete_at != 0 {
                crate::t!("pane-root-deleted")
            } else {
                crate::t!("pane-root-gone")
            };
        }
        let mut model = crate::right_pane::ThreadModel {
            channel_name: self.channel_name(&channel_id).unwrap_or_default(),
            direct: self.is_direct(&channel_id),
            closed: if gone {
                Some(crate::t!("pane-root-gone-closed"))
            } else {
                self.closed_note(&channel_id)
            },
            channel_id: channel_id.into(),
            root: root_shown,
            replies: crate::transcript::thread_replies(replies, &self.users, &viewer),
            // The server marks a root the user follows; the Follow button
            // starts from it.
            following: root.is_following.unwrap_or(false),
            new_from: self.thread_read_at.and_then(|read_at| {
                replies
                    .iter()
                    .find(|post| {
                        post.delete_at == 0 && post.create_at > read_at && post.user_id != self.me.0
                    })
                    .map(|post| post.id.clone().into())
            }),
            reply_count: usize::try_from(root.reply_count).unwrap_or(0),
            older: self.thread_pages.0,
            failed_older: self.thread_pages.1,
            waiting_on: if self.thread_pages.0 || root.user_id != self.me.0 {
                Vec::new()
            } else {
                self.waiting_on(root, replies)
            },
            no_reactions: self
                .open
                .as_ref()
                .is_some_and(|row| row.id == root.channel_id)
                && self.rights().no_reactions,
            rights: if self
                .open
                .as_ref()
                .is_some_and(|row| row.id == root.channel_id)
            {
                crate::right_pane::ThreadRights {
                    delete_others: self.is_system_admin(),
                    move_thread: self.may_move_threads(),
                    flag: self.may_flag(),
                }
            } else {
                Default::default()
            },
            people: {
                let mut seen = std::collections::HashSet::new();
                replies
                    .iter()
                    .rev()
                    .chain(std::iter::once(root))
                    .filter(|post| seen.insert(post.user_id.as_str()))
                    .filter_map(|post| self.users.get(&post.user_id))
                    .map(|user| self.profile(user))
                    .collect()
            },
        };
        // Under the "New messages" line the first unread reply shows its
        // author again.
        if let Some(first) = model
            .replies
            .iter_mut()
            .find(|post| model.new_from.as_ref() == Some(&post.id))
        {
            first.continues = false;
        }
        for post in std::iter::once(&mut model.root).chain(model.replies.iter_mut()) {
            if let Some(reason) = self.failed.get(post.id.as_ref()) {
                post.status = crate::channel::PostStatus::Failed;
                post.not_sent = reason.clone();
            }
        }
        // Attached images' tiles, as in the channel (#617).
        for file in std::iter::once(&mut model.root)
            .chain(model.replies.iter_mut())
            .flat_map(|post| {
                let crate::channel::Post { files, embeds, .. } = post;
                files
                    .iter_mut()
                    .chain(embeds.iter_mut().flat_map(crate::embeds::Embed::files_mut))
            })
        {
            self.fill_file(file);
        }
        // The cards' images and controls, as in the channel (#211).
        for image in std::iter::once(&mut model.root)
            .chain(model.replies.iter_mut())
            .flat_map(|post| &mut post.embeds)
            .flat_map(crate::embeds::Embed::images_mut)
        {
            image.loaded = self.remote_images.image(&image.url);
        }
        for posts in [std::slice::from_mut(&mut model.root), &mut model.replies] {
            self.interactive.fill(
                posts,
                &self.users,
                self.names,
                self.sections.values().flat_map(|sections| sections.iter()),
            );
        }
        let all: Vec<_> = std::iter::once(model.root.clone())
            .chain(model.replies.iter().cloned())
            .collect();
        self.ask_thumbnails(&all);
        self.ask_remote_images(&all);
        Some(model)
    }

    /// A found file as the pane lists it: its thumbnail when here, its
    /// channel, who posted it and on which day.
    fn found_file(
        &self,
        info: &matty_api::models::FileInfo,
        viewer: &crate::transcript::Viewer<'_>,
    ) -> crate::right_pane::FoundFile {
        let mut file = crate::attachments::PostFile::from_info(info);
        self.fill_file(&mut file);
        let today = viewer.now.to_zoned(viewer.zone.clone()).date();
        let (_, day, _) = crate::transcript::when(info.create_at, viewer.zone, today);
        crate::right_pane::FoundFile {
            file,
            channel_id: info.channel_id.clone().into(),
            channel_name: self
                .channel_name(&info.channel_id)
                .or_else(|| {
                    self.archived
                        .get(&info.channel_id)
                        .map(|row| crate::t!("listed-archived", name = row.name.to_string()))
                })
                .unwrap_or_else(|| crate::t!("listed-another-channel")),
            direct: self.is_direct(&info.channel_id),
            post_id: info.post_id.clone().into(),
            author: self
                .users
                .get(&info.user_id)
                .map(|user| crate::transcript::display_name_as(user, self.names))
                .unwrap_or_else(|| "Someone".into())
                .into(),
            day,
        }
    }

    /// The open channel's files for Channel files, once they came.
    fn channel_files_model(&self) -> Option<Vec<crate::right_pane::FoundFile>> {
        let (_, files) = self.channel_files.as_ref()?;
        let files = files.as_ref()?;
        let viewer = crate::transcript::Viewer {
            user_id: &self.me.0,
            keys: &self.prefs.keys,
            saved: &self.saved,
            zone: &self.zone,
            now: jiff::Timestamp::now(),
            link_previews: self.link_previews,
            collapsed_threads: self.threads_on.unwrap_or(false),
            names: self.names,
            join_leave: self.join_leave,
            guest_tags: self.guest_tags,
        };
        Some(
            files
                .iter()
                .map(|info| self.found_file(info, &viewer))
                .collect(),
        )
    }

    /// Lists `channel_id`'s files (#208), for Channel files or its
    /// pop-out; they come as [`Update::channel_files`].
    pub fn show_files_of(&mut self, channel_id: &str) {
        let Some(team_id) = self.team.clone() else {
            return;
        };
        let channel_id = channel_id.to_owned();
        self.send(Command::ChannelFiles {
            team_id,
            channel_id: channel_id.clone(),
        });
        self.channel_files = Some((channel_id, None));
    }

    /// Asks who on the team is not in `channel_id` yet, for its Add
    /// members; they come as [`Update::addable`].
    pub fn find_non_members(&self, channel_id: &str) {
        if let Some(team_id) = self.team.clone() {
            self.send(Command::NonMembers {
                team_id,
                channel_id: channel_id.to_owned(),
                group_constrained: self.group_synced(channel_id),
            });
        }
    }

    /// Channel files closed.
    pub fn close_channel_files(&mut self) {
        self.channel_files = None;
    }

    /// The search model for what has come back so far.
    fn search_model(&mut self) -> Option<crate::right_pane::SearchModel> {
        let (terms, posts) = self.search.as_ref()?;
        let viewer = crate::transcript::Viewer {
            user_id: &self.me.0,
            keys: &self.prefs.keys,
            saved: &self.saved,
            zone: &self.zone,
            now: jiff::Timestamp::now(),
            link_previews: self.link_previews,
            collapsed_threads: self.threads_on.unwrap_or(false),
            names: self.names,
            join_leave: self.join_leave,
            guest_tags: self.guest_tags,
        };
        let files = self
            .search_files
            .iter()
            .map(|info| self.found_file(info, &viewer))
            .collect();
        let marks = search_marks(terms);
        // Searching This team, its results need not name it (#2169).
        let shown_team = self
            .team
            .as_deref()
            .filter(|_| self.search_scope() == Some(false));
        let mut model = crate::right_pane::SearchModel {
            files,
            query: terms.clone().into(),
            searching: posts.is_none(),
            more: self.search_page.1,
            loading_more: self.search_page.2,
            all_teams: self.search_scope(),
            results: posts
                .iter()
                .flat_map(|posts| posts.iter())
                .map(|post| {
                    let mut listed =
                        crate::transcript::listed_with_replies(post, &self.users, &viewer);
                    listed.own_mentions = listed.own_mentions.with_marks(marks.iter().cloned());
                    crate::right_pane::ListedPost {
                        channel_id: post.channel_id.clone().into(),
                        channel_name: self.listed_place(post, shown_team),
                        plain_name: self.channel_name(&post.channel_id).unwrap_or_default(),
                        post: listed,
                    }
                })
                .collect(),
            muted: Default::default(),
            channel_names: Default::default(),
            channel_handles: Default::default(),
        };
        self.fill_listed(&mut model.results);
        let mut seen = std::collections::HashSet::new();
        for item in &model.results {
            if !seen.insert(item.channel_id.as_ref()) {
                continue;
            }
            if let Some((_, _, channel)) = self.channel_loc_anywhere(&item.channel_id) {
                if channel.muted {
                    model.muted.insert(item.channel_id.clone());
                }
                model
                    .channel_names
                    .insert(item.channel_id.clone(), self.sidebar_name(channel).into());
                if matches!(channel.kind.as_str(), "O" | "P") {
                    model
                        .channel_handles
                        .insert(item.channel_id.clone(), channel.name.clone().into());
                }
            }
        }
        Some(model)
    }

    /// A channel's name in any team's sidebar.
    fn channel_name(&self, channel_id: &str) -> Option<SharedString> {
        self.sidebar_channel_anywhere(channel_id)
            .map(|channel| self.sidebar_name(channel).into())
    }

    fn channel_coords_in_team(
        &self,
        team_id: &str,
        sections: &Arc<[SidebarSection]>,
        channel_id: &str,
    ) -> Option<(usize, usize)> {
        let mut cache = self.channel_index.borrow_mut();
        let entry = match cache.get_mut(team_id) {
            Some(entry) if Arc::ptr_eq(&entry.0, sections) => entry,
            _ => {
                let mut index = HashMap::new();
                for (sec_ix, section) in sections.iter().enumerate() {
                    for (ch_ix, channel) in section.channels.iter().enumerate() {
                        index.entry(channel.id.clone()).or_insert((sec_ix, ch_ix));
                    }
                }
                cache.insert(team_id.to_owned(), (Arc::clone(sections), index));
                cache.get_mut(team_id)?
            }
        };
        entry.1.get(channel_id).copied()
    }

    fn channel_loc_in_team(
        &self,
        team_id: &str,
        channel_id: &str,
    ) -> Option<(&SidebarSection, &SidebarChannel)> {
        let sections = self.sections.get(team_id)?;
        let (sec_ix, ch_ix) = self.channel_coords_in_team(team_id, sections, channel_id)?;
        let section = sections.get(sec_ix)?;
        let channel = section.channels.get(ch_ix)?;
        Some((section, channel))
    }

    fn channel_loc_anywhere(
        &self,
        channel_id: &str,
    ) -> Option<(&String, &SidebarSection, &SidebarChannel)> {
        if let Some(team_id) = &self.team
            && let Some((section, channel)) = self.channel_loc_in_team(team_id, channel_id)
        {
            return Some((team_id, section, channel));
        }
        for (team_id, sections) in &self.sections {
            if let Some((sec_ix, ch_ix)) =
                self.channel_coords_in_team(team_id, sections, channel_id)
                && let Some(section) = sections.get(sec_ix)
                && let Some(channel) = section.channels.get(ch_ix)
            {
                return Some((team_id, section, channel));
            }
        }
        None
    }

    /// A channel as any team's sidebar holds it.
    fn sidebar_channel_anywhere(&self, channel_id: &str) -> Option<&SidebarChannel> {
        self.channel_loc_anywhere(channel_id)
            .map(|(_, _, channel)| channel)
    }

    /// Why `channel_id` takes no new posts, as the note that stands in for
    /// a composer says: it is archived, or it is a direct message with a
    /// deactivated person.
    fn closed_note(&self, channel_id: &str) -> Option<SharedString> {
        let archived = match self.channel.as_ref().filter(|open| open.id == channel_id) {
            Some(open) => open.delete_at != 0,
            None => self.archived.contains_key(channel_id),
        };
        if archived {
            return Some(crate::t!("chan-archived-note"));
        }
        let deactivated = self
            .sections
            .values()
            .flat_map(|sections| sections.iter())
            .flat_map(|section| section.channels.iter())
            .find(|channel| channel.id == channel_id)
            .and_then(|channel| channel.dm_user.as_ref())
            .is_some_and(|person| {
                self.users
                    .get(&person.id)
                    .map_or(person.delete_at, |user| user.delete_at)
                    != 0
            });
        if deactivated {
            return Some(crate::t!("chan-deactivated-note"));
        }
        let open = self
            .open
            .as_ref()
            .is_some_and(|row| row.id.as_ref() == channel_id);
        (open && self.rights().read_only).then(|| crate::t!("chan-read-only-note"))
    }

    /// A listed post's place as Mattermost heads it: "Thread in" before
    /// a channel when the post is part of a thread, the team after it when
    /// the user is in more than one, and "Direct Message (with ana)" for a
    /// direct message.
    /// The team is left out when it is `shown_team`, the one a search
    /// was kept to (#2169).
    fn listed_place(
        &self,
        post: &matty_api::models::Post,
        shown_team: Option<&str>,
    ) -> SharedString {
        let channel = self
            .sections
            .iter()
            .flat_map(|(team_id, sections)| {
                sections
                    .iter()
                    .flat_map(|section| section.channels.iter())
                    .map(move |channel| (team_id, channel))
            })
            .find(|(_, channel)| channel.id == post.channel_id);
        let Some((team_id, channel)) = channel else {
            return match self.archived.get(&post.channel_id) {
                Some(row) => crate::t!("listed-archived", name = row.name.to_string()),
                None => crate::t!("listed-another-channel"),
            };
        };
        let name = self.sidebar_name(channel);
        let name = if channel.kind == "D" {
            crate::t!("listed-direct-with", name = name)
        } else if !post.root_id.is_empty() || post.reply_count > 0 {
            crate::t!("listed-thread-in", name = name)
        } else {
            name.into()
        };
        let team = self
            .teams
            .iter()
            .find(|team| &team.id == team_id)
            .filter(|_| self.teams.len() > 1 && !matches!(channel.kind.as_str(), "D" | "G"))
            .filter(|team| shown_team != Some(team.id.as_str()));
        match team {
            Some(team) => format!("{name} · {}", team.display_name).into(),
            None => name,
        }
    }

    /// Whether `channel_id` is a direct or group message in the sidebar.
    fn is_direct(&self, channel_id: &str) -> bool {
        self.sections
            .values()
            .flat_map(|sections| sections.iter())
            .flat_map(|section| section.channels.iter())
            .find(|channel| channel.id == channel_id)
            .is_some_and(|channel| matches!(channel.kind.as_str(), "D" | "G"))
    }

    /// A sidebar channel's name: a direct message's in the user's name
    /// format (#156), any other channel's as the server names it.
    fn sidebar_name(&self, channel: &SidebarChannel) -> String {
        match &channel.dm_user {
            // The user's own direct message, as the web app names it.
            Some(person) if person.id == self.me.0 => crate::t!(
                "sidebar-direct-you",
                name = crate::transcript::display_name_as(person, self.names)
            )
            .to_string(),
            Some(person) => crate::transcript::display_name_as(person, self.names),
            None if channel.kind == "G" => self.group_name(&channel.display_name),
            None => channel.display_name.clone(),
        }
    }

    /// Whether one of `users` is in a group message in the sidebar, which
    /// is named by its people.
    fn names_a_group(&self, users: &[User]) -> bool {
        self.sections
            .values()
            .flat_map(|sections| sections.iter())
            .flat_map(|section| section.channels.iter())
            .filter(|channel| channel.kind == "G")
            .any(|channel| {
                channel
                    .display_name
                    .split(',')
                    .any(|username| users.iter().any(|user| user.username == username.trim()))
            })
    }

    /// A group message's name as the web app shows it: the other people,
    /// in the user's name format, comma-separated. The server names a
    /// group by every member's username; one Matty hasn't loaded yet stays
    /// a username.
    fn group_name(&self, usernames: &str) -> String {
        let mut names: Vec<String> = usernames
            .split(',')
            .map(str::trim)
            .filter(|username| !username.is_empty() && *username != self.me.1)
            .map(|username| {
                self.users
                    .values()
                    .find(|user| user.username == username)
                    .map(|user| crate::transcript::display_name_as(user, self.names))
                    .unwrap_or_else(|| username.to_owned())
            })
            .collect();
        if names.is_empty() {
            return usernames.to_owned();
        }
        names.sort_by_key(|name| name.to_lowercase());
        names.join(", ")
    }

    /// A category's channels in the order its sorting asks for, as the web
    /// app puts them: by recent activity, newest first; alphabetically by
    /// the name the sidebar shows; or as the user placed them (`manual`).
    fn sorted<'a>(&self, section: &'a SidebarSection) -> Vec<&'a SidebarChannel> {
        let mut channels: Vec<&SidebarChannel> = section.channels.iter().collect();
        match effective_sorting(section) {
            "recent" => channels.sort_by_key(|channel| std::cmp::Reverse(channel.active_at)),
            "alpha" => {
                channels.sort_by_cached_key(|channel| self.sidebar_name(channel).to_lowercase())
            }
            _ => {}
        }
        channels
    }

    #[cfg(test)]
    pub(crate) fn server_features_for_tests(&mut self, features: crate::priority::Features) {
        self.server_features = Some(features);
    }

    /// Whether this server is known not to schedule messages. The composers
    /// go by the shown server's features, and a pop-out's may be another.
    pub(crate) fn cannot_schedule(&self) -> bool {
        self.server_features
            .is_some_and(|features| !features.scheduled)
    }

    /// The team on screen.
    /// The signed-in user, once sync has loaded them.
    /// What the server allows this user, once its config came.
    fn user_features(&self) -> Option<crate::priority::Features> {
        self.server_features
            .map(|features| features.for_user(self.me_guest))
    }

    /// Which of the user's profile fields their sign-in service owns.
    pub fn profile_locks(&self) -> matty_api::capabilities::ProfileLocks {
        self.synced_profile
            .locks(self.me_user().map_or("", |me| me.auth_service.as_str()))
    }

    /// The ids of the people `text` @mentions by username, outside code:
    /// not the user, bots or deactivated people.
    pub fn mentioned_people(&self, text: &str) -> Vec<String> {
        let text = matty_notify::mention::without_code(text);
        mention_names(&text)
            .iter()
            .filter_map(|name| self.users.values().find(|user| &user.username == name))
            .filter(|user| user.id != self.me.0 && !user.is_bot && user.delete_at == 0)
            .map(|user| user.id.clone())
            .collect()
    }

    /// A person sync knows, by id.
    pub fn user(&self, id: &str) -> Option<&User> {
        self.users.get(id)
    }

    pub fn me_user(&self) -> Option<&User> {
        self.users.get(&self.me.0)
    }

    /// The signed-in user's name as the transcript writes it on their posts,
    /// in the user's name format, for the composers' own rows.
    pub fn my_display_name(&self) -> Option<String> {
        self.me_user()
            .map(|user| crate::transcript::display_name_as(user, self.names))
    }

    pub fn team(&self) -> Option<&str> {
        self.team.as_deref()
    }

    /// The server's address, for telling its links from others.
    /// The signed-in user's id.
    pub fn my_id(&self) -> &str {
        &self.me.0
    }

    pub fn server(&self) -> &str {
        &self.server
    }

    /// The user's teams as (id, URL name).
    pub fn team_names(&self) -> Vec<(String, String)> {
        self.teams
            .iter()
            .map(|team| (team.id.clone(), team.name.clone()))
            .collect()
    }

    /// The profile of someone whose posts have been on screen, by username.
    pub fn known_user(&self, username: &str) -> Option<UserProfile> {
        self.users
            .values()
            .find(|user| user.username.eq_ignore_ascii_case(username))
            .map(|user| self.profile(user))
    }

    /// Someone's presence, once sync has it.
    pub fn presence_of(&self, user_id: &str) -> Option<Presence> {
        self.presence.get(user_id).copied()
    }

    /// The profile of someone sync has, by id.
    pub fn profile_by_id(&self, user_id: &str) -> Option<UserProfile> {
        self.users.get(user_id).map(|user| self.profile(user))
    }

    /// The profile for a user sync found.
    pub fn user_profile(&self, user: &User) -> UserProfile {
        self.profile(user)
    }

    fn profile(&self, user: &User) -> UserProfile {
        let presence = self
            .presence
            .get(&user.id)
            .copied()
            .unwrap_or(Presence::Offline);
        // As the web app: not for someone online, a bot, or someone who
        // turned sharing it off.
        let last_active = self
            .last_active
            .get(&user.id)
            .copied()
            .and_then(std::num::NonZeroI64::new)
            .filter(|_| {
                presence != Presence::Online
                    && !user.is_bot
                    && user.props.get("show_last_active").map(String::as_str) != Some("false")
            });
        UserProfile {
            attributes: self.attributes.get(&user.id).cloned(),
            own: user.id == self.me.0,
            user_id: user.id.clone().into(),
            username: user.username.clone().into(),
            display_name: crate::transcript::display_name_as(user, self.names).into(),
            position: (!user.position.is_empty()).then(|| user.position.clone().into()),
            presence,
            status: crate::custom_status::StatusLine::of(user),
            time_zone: crate::profile::time_zone(&user.timezone),
            tag: crate::profile::AuthorTag::shown(user, self.guest_tags),
            email: (!user.email.is_empty()).then(|| user.email.clone().into()),
            last_active,
            full_name: Some(
                format!("{} {}", user.first_name, user.last_name)
                    .trim()
                    .to_string(),
            )
            .filter(|name| !name.is_empty())
            .map(Into::into),
            role: if user
                .roles
                .split_whitespace()
                .any(|role| role == "system_admin")
            {
                Some(crate::profile::AdminRole::System)
            } else if self
                .open_team()
                .and_then(|team| self.team_admins.get(team))
                .is_some_and(|admins| admins.contains(&user.id))
            {
                Some(crate::profile::AdminRole::Team)
            } else if self
                .members
                .as_ref()
                .is_some_and(|members| members.admins.contains(&user.id))
            {
                Some(crate::profile::AdminRole::Channel)
            } else {
                None
            },
        }
    }

    /// Whether the user shares when they were last online (#1052).
    pub fn shares_last_active(&self) -> bool {
        self.me_user().is_none_or(|user| {
            user.props.get("show_last_active").map(String::as_str) != Some("false")
        })
    }

    /// Sets one of the user's own `props` here at once and on the server.
    pub fn set_my_prop(&mut self, key: &str, value: &str) {
        if let Some(user) = self.users.get_mut(&self.me.0) {
            user.props.insert(key.to_owned(), value.to_owned());
        }
        self.send(Command::SetUserProp {
            key: key.to_owned(),
            value: value.to_owned(),
        });
    }

    /// The ready channel's id once its row is in a team's sidebar.
    fn take_ready(&mut self) -> Option<SharedString> {
        let id = self.ready.as_deref()?;
        self.team_of(id)?;
        self.ready.take().map(Into::into)
    }

    /// The profile pictures, for the window to share with its views.
    pub fn avatars(&self) -> crate::avatars::Avatars {
        self.avatars.clone()
    }

    /// The outside images, for the views to read through the app global.
    pub fn remote_images(&self) -> crate::remote_images::RemoteImages {
        self.remote_images.clone()
    }

    /// Follows "Load remote images" (#159). Switching to Always fetches
    /// the cards on screen; inline images fetch as they redraw.
    pub fn set_ask_remote_images(&mut self, ask_first: bool, sites: &[String]) -> Update {
        let mut update = Update::default();
        let trusted = self.remote_images.set_trusted(sites);
        if (self.remote_images.set_ask_first(ask_first) | trusted) && self.posts.is_some() {
            update.channel = self.channel_update();
        }
        update
    }

    /// Makes the pictures and the custom emoji list the app's globals, for
    /// the views to read while rendering.
    pub fn share_pictures(&self, cx: &mut gpui_kit::App) {
        cx.set_global(self.avatars.clone());
        cx.set_global(self.emoji_images.clone());
        cx.set_global(self.team_icons.clone());
        cx.set_global(self.custom_emoji.clone());
        cx.set_global(self.channel_names.clone());
    }

    /// Learns the display names of the channels in every loaded sidebar,
    /// the team on screen's winning where two teams share a URL name.
    pub(super) fn learn_channel_names(&self) {
        let mut names = std::collections::HashMap::new();
        let shown = self.team.as_ref().and_then(|team| self.sections.get(team));
        let others = self
            .sections
            .iter()
            .filter(|(team, _)| Some(*team) != self.team.as_ref())
            .map(|(_, sections)| sections);
        for sections in others.chain(shown) {
            for channel in sections.iter().flat_map(|section| &section.channels) {
                if matches!(channel.kind.as_str(), "O" | "P") {
                    names.insert(channel.name.clone(), channel.display_name.clone());
                }
            }
        }
        self.channel_names.set(names);
    }

    pub fn is_typing(&self) -> bool {
        !self.typing.is_empty() || !self.thread_typing.is_empty() || !self.channel_typing.is_empty()
    }

    fn is_open(&self, channel_id: &str) -> bool {
        self.open
            .as_ref()
            .is_some_and(|row| row.id.as_ref() == channel_id)
    }

    /// The sidebar row for `channel_id` in the shown team.
    /// A direct message hidden by the sidebar's limit on conversations
    /// counts: opening it shows it (matty#955).
    pub fn row(&self, channel_id: &str) -> Option<ChannelRow> {
        let team_id = self.team.as_ref()?;
        let (section, channel) = self.channel_loc_in_team(team_id, channel_id)?;
        Some(self.channel_row_in(section, channel))
    }

    /// Whether each channel in the teams' sidebars has unread messages or
    /// mentions, for withdrawing notifications once it is read.
    pub fn channel_unreads(&self) -> HashMap<String, bool> {
        self.sections
            .values()
            .flat_map(|sections| sections.iter())
            .flat_map(|section| section.channels.iter())
            .map(|channel| (channel.id.clone(), channel.unreads.is_unread()))
            .collect()
    }

    /// The sidebar row for `channel_id` on any team, the shown one first;
    /// with whether the teams' sidebars have arrived, so a missing row
    /// can be told from one not loaded yet.
    pub fn row_on_any_team(&self, channel_id: &str) -> (Option<ChannelRow>, bool) {
        let row = self
            .channel_loc_anywhere(channel_id)
            .map(|(_, section, channel)| self.channel_row_in(section, channel));
        (row, !self.sections.is_empty())
    }

    /// The row to open `channel_id` by: its sidebar row, or an archived
    /// channel's from Browse (#965).
    pub fn row_to_open(&self, channel_id: &str) -> Option<ChannelRow> {
        self.row(channel_id)
            .or_else(|| self.archived.get(channel_id).cloned())
    }

    /// Folds in one change set.
    /// Shows join and leave messages as the account chose, or as the
    /// server's default where it never chose, redrawing on a change.
    fn settle_join_leave(&mut self, update: &mut Update) {
        let join_leave = self.join_leave_chosen.unwrap_or(self.join_leave_default);
        if join_leave != self.join_leave {
            self.join_leave = join_leave;
            if self.posts.is_some() {
                update.channel = self.channel_update();
            }
        }
    }

    /// Once both the user's own status and their preferences are in,
    /// decides whether sign-in asks about a status they set themselves.
    fn check_reset(&mut self, update: &mut Update) {
        if self.reset_checked {
            return;
        }
        let (Some(manual), Some(auto_reset)) = (self.manual_status, self.auto_reset) else {
            return;
        };
        self.reset_checked = true;
        update.reset_status = reset_choice(manual, auto_reset);
    }

    pub fn apply(&mut self, change: &ChangeSet) -> Update {
        let speaks = self.views.speaks();
        let mut update = self.apply_change(change);
        // Every window hears a failure; the one the user acted in says it.
        // A message's own buttons know which view pressed them.
        if let ChangeSet::Failed(failure) = change
            && !matches!(
                failure,
                matty_sync::CommandError::Server {
                    action: "run action",
                    ..
                } | matty_sync::CommandError::Offline {
                    action: "run action"
                }
            )
            && !speaks
        {
            update.refused = None;
            update.offline_refused = None;
            update.unsaved_edit = None;
        }
        // While the socket was down, edits and deletes in kept channels and
        // threads went unseen: the next opening waits for sync's posts.
        if let ChangeSet::Connection(Connection::Socket(_) | Connection::Resynced) = change {
            self.recent.clear();
            self.recent_threads.clear();
        }
        self.forget_recent_threads(change);
        self.forget_recent(change);
        self.follow_open_name(&mut update);
        update
    }

    /// Drops what [`Self::recent`] kept of a channel once it may no longer
    /// be what the channel shows: one of its posts arrived, changed, was
    /// deleted, reacted to or pinned, or the user is no longer in it.
    /// (Signing out or switching servers drops the whole `Live`.)
    fn forget_recent(&mut self, change: &ChangeSet) {
        if self.recent.is_empty() {
            return;
        }
        let holds =
            |recent: &Recent, post_id: &str| recent.posts.iter().any(|post| post.id == post_id);
        match change {
            ChangeSet::Arrived(arrived) => {
                let channel = &arrived.post.channel_id;
                self.recent.retain(|(id, _)| id != channel);
            }
            ChangeSet::PostChanged(post) => self
                .recent
                .retain(|(id, recent)| *id != post.channel_id && !holds(recent, &post.id)),
            ChangeSet::ReactionChanged { reaction, .. } => self
                .recent
                .retain(|(_, recent)| !holds(recent, &reaction.post_id)),
            ChangeSet::PinCount { channel_id, .. }
            | ChangeSet::LeftChannel { channel_id }
            | ChangeSet::RemovedFromChannel { channel_id, .. } => {
                self.recent.retain(|(id, _)| id != channel_id);
            }
            // Left, removed or archived: gone from every sidebar.
            ChangeSet::Sidebar { .. } => {
                let listed: std::collections::HashSet<&str> = self
                    .sections
                    .values()
                    .flat_map(|sections| sections.iter())
                    .flat_map(|section| &section.channels)
                    .map(|channel| channel.id.as_str())
                    .collect();
                self.recent.retain(|(id, _)| listed.contains(id.as_str()));
            }
            _ => {}
        }
    }

    /// The open channel's sidebar row took a new name (a direct message's
    /// person renamed themselves, say): its header follows.
    fn follow_open_name(&mut self, update: &mut Update) {
        let (Some(categories), Some(open)) = (&update.categories, self.open.as_mut()) else {
            return;
        };
        if let Some(row) = categories
            .iter()
            .flat_map(|category| category.rows.iter())
            .find(|row| row.id == open.id)
            && row.name != open.name
        {
            open.name = row.name.clone();
            update.renamed = Some(row.name.clone());
        }
    }

    fn apply_change(&mut self, change: &ChangeSet) -> Update {
        let mut update = Update::default();
        if self.keep_early(change) {
            return update;
        }
        if self.apply_extra(change, &mut update) || self.apply_membership(change, &mut update) {
            return update;
        }
        match change {
            ChangeSet::Sidebar { team_id, sections } => {
                // Unreads, which comes in the same batch, picks the team.
                self.sections.insert(team_id.clone(), sections.clone());
                self.learn_channel_names();
                if self.team.as_ref() == Some(team_id) {
                    update.categories = Some(self.categories(sections));
                }
                update.ready = self.take_ready();
            }
            ChangeSet::Unreads { teams } => {
                self.teams = teams.to_vec();
                let shown = self
                    .team
                    .as_ref()
                    .filter(|id| self.teams.iter().any(|team| &team.id == *id))
                    .cloned();
                // The first teams open on the one last on screen.
                let last = self
                    .first_team
                    .take()
                    .filter(|id| self.team.is_none() && self.teams.iter().any(|t| &t.id == id));
                let team = shown
                    .or(last)
                    .or_else(|| self.teams.first().map(|team| team.id.clone()));
                if team != self.team {
                    self.show_team(team, &mut update);
                    // A team whose sidebar has not loaded yet shows an
                    // empty one rather than the gone team's.
                    update.categories.get_or_insert_with(Vec::new);
                }
                update.team_name = self.team_name();
                update.teams = Some(self.rail_teams());
            }
            ChangeSet::Presence(statuses) => {
                // Only people whose dot changed: a busy server repeats
                // statuses, and most belong to nobody on screen (#787).
                let mut changed = std::collections::HashSet::new();
                for status in statuses.iter() {
                    if status.last_activity_at > 0 {
                        self.last_active
                            .insert(status.user_id.clone(), status.last_activity_at);
                    }
                    let now = presence(&status.status);
                    let before = self.presence.insert(status.user_id.clone(), now);
                    if before.unwrap_or(Presence::Offline) != now {
                        changed.insert(status.user_id.as_str());
                    }
                    if now == Presence::Online {
                        update.online.push(status.user_id.clone());
                    }
                    if status.user_id == self.me.0 {
                        self.out_of_office = status.status == "ooo";
                        let end = (status.dnd_end_time > 0).then_some(status.dnd_end_time);
                        update.own_presence = Some((presence(&status.status), end));
                        if self.manual_status.is_none() {
                            let now = presence(&status.status);
                            self.manual_status = Some(
                                (status.manual
                                    && matches!(
                                        now,
                                        Presence::Away | Presence::Dnd | Presence::Offline
                                    ))
                                .then_some(now),
                            );
                            self.check_reset(&mut update);
                        }
                    }
                }
                if self.shows_conversation_with(&changed) {
                    update.categories = self.shown_categories();
                }
                if self.shown.is_some() && self.profiles_include(&changed) {
                    update.profiles = Some(self.profiles());
                }
                // The open thread's people come with it: from the Threads
                // view no channel is open to bring them (#2225).
                if self.thread_includes(&changed) {
                    update.thread = self.thread_model();
                }
            }
            ChangeSet::ChannelReady { channel_id } => {
                self.ready = Some(channel_id.clone());
                update.ready = self.take_ready();
            }
            ChangeSet::Directory {
                team_id,
                channels,
                members,
            } if self.team.as_ref() == Some(team_id) => {
                // Archived ones open to read from Browse (#965): their rows
                // are kept for that, as the sidebar has none.
                self.archived = channels
                    .iter()
                    .filter(|channel| channel.delete_at != 0)
                    .map(|channel| (channel.id.clone(), archived_row(channel)))
                    .collect();
                // When the user last opened each channel they are in, for
                // "Not opened lately" (#1514).
                let viewed: std::collections::HashMap<&str, (i64, bool)> = self
                    .sections
                    .get(team_id)
                    .into_iter()
                    .flat_map(|sections| sections.iter())
                    .flat_map(|section| &section.channels)
                    .map(|channel| (channel.id.as_str(), (channel.last_viewed_at, channel.muted)))
                    .collect();
                let mut rows: Vec<_> = channels
                    .iter()
                    .map(|channel| crate::directory::DirectoryChannel {
                        // Never opened counts only for a channel that has
                        // been around as long as "lately" lasts.
                        last_viewed_at: viewed.get(channel.id.as_str()).map(|seen| seen.0).filter(
                            |&seen| {
                                seen > 0
                                    || crate::channel::now_ms() - channel.create_at
                                        >= crate::directory::STALE_AFTER_MS
                            },
                        ),
                        muted: viewed.get(channel.id.as_str()).is_some_and(|seen| seen.1),
                        id: channel.id.clone().into(),
                        name: channel.display_name.clone().into(),
                        purpose: (!channel.purpose.trim().is_empty())
                            .then(|| channel.purpose.clone().into()),
                        members: members
                            .get(&channel.id)
                            .and_then(|count| usize::try_from(*count).ok())
                            .unwrap_or(0),
                        joined: channel.delete_at == 0 && viewed.contains_key(channel.id.as_str()),
                        handle: channel.name.clone().into(),
                        archived: channel.delete_at != 0,
                        private: channel.kind == "P",
                        created_at: channel.create_at,
                        last_post_at: channel.last_post_at,
                    })
                    .collect();
                rows.sort_by_key(|row| row.name.to_lowercase());
                update.directory = Some(rows);
            }
            ChangeSet::ChannelFiles { channel_id, files } => {
                if let Some((asked, shown)) = self.channel_files.as_mut()
                    && asked == channel_id
                {
                    *shown = Some(files.clone());
                    for file in files.iter() {
                        if crate::attachments::is_image(&file.name)
                            && self.asked_thumbnails.insert(file.id.clone())
                        {
                            self.sync.send(Command::LoadImage {
                                file_id: file.id.clone(),
                                size: thumbnail_size(&file.name),
                            });
                        }
                    }
                    update.channel_files = self.channel_files_model();
                }
            }
            ChangeSet::ChannelMembers {
                channel_id,
                users,
                admins,
            } if self.is_open(channel_id) => {
                for user in users.iter() {
                    self.avatars.learn(&user.id, user.last_picture_update);
                    self.users.insert(user.id.clone(), user.clone());
                }
                self.members = Some(Members {
                    user_ids: users
                        .iter()
                        .filter(|user| user.delete_at == 0)
                        .map(|user| user.id.clone())
                        .collect(),
                    admins: admins.iter().cloned().collect(),
                });
                update.profiles = Some(self.profiles());
                update.admins = Some(self.admins());
                if self.stats.is_none() && crate::offline() {
                    update.channel = self.channel_update();
                }
            }
            ChangeSet::People { team_id, users } if self.team.as_ref() == Some(team_id) => {
                for user in users.iter() {
                    self.avatars.learn(&user.id, user.last_picture_update);
                }
                // The user can message themselves, as in the web app, where
                // they are listed as "(you)".
                let mut people: Vec<_> = users
                    .iter()
                    .filter(|user| user.delete_at == 0 && !user.is_bot)
                    .map(|user| {
                        let mut person = self.profile(user);
                        if user.id == self.me.0 {
                            person.display_name = crate::t!(
                                "sidebar-direct-you",
                                name = person.display_name.to_string()
                            );
                        }
                        person
                    })
                    .collect();
                people.sort_by_key(|person| person.display_name.to_lowercase());
                update.people = Some(people);
            }
            ChangeSet::Failed(matty_sync::CommandError::Server {
                action: "join channel",
                target,
                error,
            }) => {
                update.join_failed = Some(target.clone().into());
                update.refused = crate::offline::refused("join channel", error);
            }
            ChangeSet::Download { file_id, state } => {
                update.download = Some((file_id.as_str().into(), state.clone()));
            }
            ChangeSet::Image {
                file_id,
                size,
                bytes,
                content_type,
            } => {
                let Some(format) = image_format(bytes, content_type) else {
                    // Not a picture Matty can read: the tile says so rather
                    // than waiting for ever.
                    tracing::warn!(
                        ?size,
                        content_type,
                        len = bytes.len(),
                        "a file's image is in no known format"
                    );
                    self.copy_failed(file_id, *size, &mut update);
                    if self.missing_images.insert(file_id.clone()) {
                        self.file_image_changed(file_id, &mut update);
                    }
                    return update;
                };
                let image = Arc::new(gpui_kit::Image::from_bytes(format, bytes.to_vec()));
                // The bytes stay in the decoded images' cache, not here or
                // in the posts (#789); sync reads them from its media cache
                // on disk if they are needed again.
                let sync = self.sync.clone();
                let (asked, asked_size) = (file_id.clone(), *size);
                let image = crate::decoded_images::hold(
                    image,
                    std::rc::Rc::new(move || {
                        sync.send(Command::LoadImage {
                            file_id: asked.clone(),
                            size: asked_size,
                        });
                    }),
                );
                if *size == ImageSize::Preview {
                    // A preview Matty cannot decode gives way to the file
                    // itself, as a browser would still show that.
                    let sync = self.sync.clone();
                    let asked = file_id.clone();
                    crate::decoded_images::fallback(
                        &image,
                        std::rc::Rc::new(move || {
                            sync.send(Command::LoadImage {
                                file_id: asked.clone(),
                                size: ImageSize::Original,
                            });
                        }),
                    );
                }
                if *size == ImageSize::Original {
                    self.originals.insert(file_id.clone(), image.clone());
                    if self.copying.remove(file_id) {
                        update.copy_image = Some(image.clone());
                    }
                }
                if *size == ImageSize::Preview && self.originals.contains_key(file_id) {
                    // Only bytes asked for again: the original stays.
                    return update;
                }
                if let Some(old) = self
                    .full_images
                    .get(file_id)
                    .or_else(|| self.thumbnails.get(file_id))
                {
                    crate::decoded_images::replaces(&image, old);
                }
                if matches!(size, ImageSize::Preview | ImageSize::Original) {
                    self.full_images.insert(file_id.clone(), image.clone());
                    update.full_image = Some((file_id.as_str().into(), image.clone()));
                } else if self.full_images.contains_key(file_id) {
                    // The sharper preview is already on the tile.
                    return update;
                }
                self.thumbnails.insert(file_id.clone(), image);
                self.missing_images.remove(file_id);
                self.file_image_changed(file_id, &mut update);
            }
            ChangeSet::ImageMissing { file_id, size } => {
                self.copy_failed(file_id, *size, &mut update);
                // A tile that has an image keeps showing it unless that
                // image would not decode either (see `PostFile::shown_as`).
                if self.missing_images.insert(file_id.clone()) {
                    self.file_image_changed(file_id, &mut update);
                }
            }
            ChangeSet::Picture {
                picture,
                id,
                version,
                image,
            } => {
                let image = image
                    .as_ref()
                    .and_then(|(bytes, content_type)| crate::avatars::picture(bytes, content_type));
                let store: &crate::avatars::Pictures = match picture {
                    matty_sync::Picture::Avatar => &self.avatars,
                    matty_sync::Picture::Emoji => &self.emoji_images,
                    matty_sync::Picture::TeamIcon => &self.team_icons,
                };
                update.avatars = store.landed(id, *version, image);
            }
            ChangeSet::Groups { groups, mine } => {
                self.my_groups = groups
                    .iter()
                    .filter(|group| {
                        mine.contains(&group.id) && !group.name.is_empty() && group.delete_at == 0
                    })
                    .map(|group| group.name.clone())
                    .collect();
                self.prefs.keys.groups = self.my_groups.clone();
                update.groups = Some((groups.clone(), mine.clone()));
            }
            ChangeSet::Failed(matty_sync::CommandError::Server {
                action: action @ ("create a group" | "change a group"),
                error,
                ..
            }) => {
                update.refused = Some(if *action == "create a group" {
                    crate::t!("group-create-failed", error = error.as_str())
                } else {
                    crate::t!("group-change-failed", error = error.as_str())
                });
            }
            ChangeSet::Integrations {
                team_id,
                hooks,
                commands,
                outgoing,
                bots,
                apps,
                connections,
                created,
                secret,
                validated,
            } => {
                update.integrations = Some(Ok(crate::integrations::Integrations {
                    team_id: team_id.clone(),
                    hooks: hooks.clone(),
                    commands: commands.clone(),
                    outgoing: outgoing.clone(),
                    bots: bots.clone(),
                    apps: apps.clone(),
                    connections: connections.clone(),
                    secret: secret.clone(),
                    created: created.clone(),
                    validated: *validated,
                }));
            }
            ChangeSet::Failed(matty_sync::CommandError::Server {
                action:
                    "list integrations"
                    | "create a webhook"
                    | "delete a webhook"
                    | "create a slash command"
                    | "delete a slash command"
                    | "change a webhook"
                    | "change a slash command"
                    | "create an outgoing webhook"
                    | "change an outgoing webhook"
                    | "delete an outgoing webhook"
                    | "create a bot"
                    | "change a bot"
                    | "create a bot token"
                    | "create an OAuth app"
                    | "change an OAuth app"
                    | "delete an OAuth app"
                    | "regenerate an OAuth secret"
                    | "create an OAuth connection"
                    | "change an OAuth connection"
                    | "delete an OAuth connection"
                    | "validate an OAuth connection",
                error,
                ..
            }) => {
                update.integrations = Some(Err(error.clone().into()));
            }
            ChangeSet::GroupMembers {
                group_id,
                members,
                total,
            } => {
                for user in members.iter() {
                    self.avatars.learn(&user.id, user.last_picture_update);
                }
                let people = members
                    .iter()
                    .filter(|user| user.delete_at == 0)
                    .map(|user| self.profile(user))
                    .collect();
                update.group_members = Some((group_id.clone(), people, *total));
            }
            ChangeSet::CustomEmoji(emoji) => {
                self.custom_emoji.set(emoji);
                for one in emoji.iter() {
                    self.emoji_images.learn(&one.id, one.update_at);
                }
                update.avatars = true;
            }
            ChangeSet::RemoteImage {
                url,
                bytes,
                content_type,
            } => {
                let Some(format) = image_format(bytes, content_type) else {
                    return update;
                };
                let image = Arc::new(gpui_kit::Image::from_bytes(format, bytes.to_vec()));
                // The bytes stay in the decoded images' cache, not here
                // (#789); sync reads them from disk if they are needed again.
                let sync = self.sync.clone();
                let asked = url.clone();
                let image = crate::decoded_images::hold(
                    image,
                    std::rc::Rc::new(move || {
                        sync.send(Command::LoadRemoteImage { url: asked.clone() });
                    }),
                );
                self.remote_images.landed(url, image);
                update.remote_image = Some(url.clone());
                let shown = self.shown.as_ref().is_some_and(|posts| {
                    posts
                        .iter()
                        .flat_map(|post| &post.embeds)
                        .flat_map(crate::embeds::Embed::images)
                        .any(|image| image.url.as_ref() == url)
                });
                if shown {
                    update.channel = self.channel_update();
                }
                update.thread = self.thread_model().filter(|thread| {
                    std::iter::once(&thread.root)
                        .chain(&thread.replies)
                        .flat_map(|post| &post.embeds)
                        .flat_map(crate::embeds::Embed::images)
                        .any(|image| image.url.as_ref() == url)
                });
                let shows = |post: &Post| {
                    post.embeds
                        .iter()
                        .flat_map(crate::embeds::Embed::images)
                        .any(|image| image.url.as_ref() == url)
                };
                self.refresh_listed(shows, &mut update);
                // Inline Markdown images read the store as they render.
                update.avatars = true;
            }
            ChangeSet::Upload { upload_id, state } => {
                if let Some(job) = self.uploads.get_mut(upload_id) {
                    let status = match state {
                        UploadState::Sending(fraction) => AttachmentStatus::Uploading(*fraction),
                        UploadState::Done { file_id } => {
                            job.file_id = Some(file_id.clone());
                            AttachmentStatus::Ready
                        }
                        UploadState::Failed(error) => {
                            tracing::warn!(%error, "upload failed");
                            AttachmentStatus::Failed
                        }
                    };
                    update.upload = Some((upload_id.as_str().into(), status));
                }
            }
            ChangeSet::Suggested { term, users } => {
                for user in users.iter() {
                    self.avatars.learn(&user.id, user.last_picture_update);
                }
                let people = users
                    .iter()
                    .filter(|user| user.delete_at == 0)
                    .map(|user| self.profile(user))
                    .collect();
                update.suggested = Some((term.clone(), people));
            }
            ChangeSet::Draft {
                channel_id,
                root_id,
                draft,
                saved_here,
            } => {
                // Its composer wrote it to the book before sync had it.
                if *saved_here {
                    return update;
                }
                let key =
                    crate::composer_draft::DraftKey::thread(channel_id.clone(), root_id.clone());
                update.draft = Some((key, draft.clone()));
            }
            ChangeSet::LinkResolved { query, answer } => {
                update.link = Some((query.clone(), answer.clone()));
            }
            ChangeSet::Search {
                terms,
                page,
                posts,
                more,
                files,
                archived,
            } => {
                // Results from an archived channel open it to read, as
                // Browse's do (#965).
                for channel in archived.iter() {
                    self.archived
                        .insert(channel.id.clone(), archived_row(channel));
                }
                if let Some((asked, results)) = self.search.as_mut()
                    && asked == terms
                    && *page == self.search_page.0
                {
                    *results = Some(match (results.take(), page) {
                        // A later page adds what earlier ones lacked.
                        (Some(shown), 1..) => shown
                            .iter()
                            .chain(
                                posts
                                    .iter()
                                    .filter(|post| shown.iter().all(|seen| seen.id != post.id)),
                            )
                            .cloned()
                            .collect(),
                        _ => posts.clone(),
                    });
                    self.search_page = (*page, *more, false);
                    if *page == 0 {
                        self.search_files = files.clone();
                        self.ask_file_thumbnails();
                    }
                    update.search = self.search_model();
                }
            }
            ChangeSet::Peeked { channel_id, posts } => {
                update.peeked = self
                    .peek_posts(channel_id, posts)
                    .map(|shown| (SharedString::from(channel_id.clone()), shown));
            }
            ChangeSet::Listing { listing, posts } => {
                if let Some((asked, shown)) = self.listing.as_mut()
                    && asked == listing
                {
                    *shown = Some(posts.clone());
                    update.listing = self.listing_content();
                }
                // The open channel's pins, fresh from the server, also
                // correct the header's count.
                if let matty_sync::Listing::Pinned { channel_id } = listing
                    && self.is_open(channel_id)
                    && let Some(stats) = self.stats.as_mut()
                {
                    let pinned = i64::try_from(posts.len()).unwrap_or(i64::MAX);
                    if stats.pinnedpost_count != pinned {
                        Arc::make_mut(stats).pinnedpost_count = pinned;
                        update.details = self.shown_details();
                    }
                }
            }
            ChangeSet::Deleting(ids) => update.deleting = Some(ids.clone()),
            ChangeSet::PinCount { channel_id, delta } => {
                if self.is_open(channel_id)
                    && let Some(stats) = self.stats.as_mut()
                {
                    let stats = Arc::make_mut(stats);
                    stats.pinnedpost_count = (stats.pinnedpost_count + delta).max(0);
                    update.details = self.shown_details();
                }
            }
            ChangeSet::Saved(ids) => {
                let saved: std::collections::HashSet<String> = ids.iter().cloned().collect();
                if saved != self.saved {
                    self.saved = saved;
                    update.saved = Some(self.saved.clone());
                    if self.posts.is_some() {
                        update.channel = self.channel_update();
                    }
                    if self
                        .thread
                        .as_ref()
                        .is_some_and(|(_, posts)| posts.is_some())
                    {
                        update.thread = self.thread_model();
                    }
                    update.listing = self.listing_content();
                }
            }
            ChangeSet::Failed(
                matty_sync::CommandError::Server {
                    action:
                        "load saved messages"
                        | "load pinned messages"
                        | "load recent mentions"
                        | "load unread messages",
                    ..
                }
                | matty_sync::CommandError::Offline {
                    action:
                        "load saved messages"
                        | "load pinned messages"
                        | "load recent mentions"
                        | "load unread messages",
                },
            ) => {
                // Shown as an empty listing rather than loading forever.
                if let Some((_, shown)) = self.listing.as_mut() {
                    *shown = Some(Arc::from(Vec::new()));
                    update.listing = self.listing_content();
                }
            }
            ChangeSet::Failed(
                matty_sync::CommandError::Server {
                    action: "search", ..
                }
                | matty_sync::CommandError::Offline { action: "search" },
            ) => {
                // Shown as no results rather than searching forever; a
                // later page that failed keeps what came before.
                if let Some((_, results)) = self.search.as_mut() {
                    if results.is_none() {
                        *results = Some(Arc::from(Vec::new()));
                    }
                    self.search_page = (self.search_page.0, false, false);
                    update.search = self.search_model();
                }
            }
            ChangeSet::Ephemeral(_)
            | ChangeSet::PostActionDone { .. }
            | ChangeSet::Failed(
                matty_sync::CommandError::Server {
                    action: "run action",
                    ..
                }
                | matty_sync::CommandError::Offline {
                    action: "run action",
                },
            ) => {
                let open = self.open.as_ref().map(|row| row.id.to_string());
                let applied = self.interactive.apply(change, open.as_deref());
                if applied.redraw {
                    update.channel = self.channel_update();
                }
                // The open thread's replies and buttons may have changed.
                update.thread = self.thread_model();
                update.action_refused = applied.refused;
                if applied.offline {
                    update.offline_refused = Some("run action");
                }
            }
            ChangeSet::Failed(matty_sync::CommandError::Offline { action }) => {
                update.offline_refused = Some(action);
            }
            ChangeSet::Sessions(sessions) => update.sessions = Some(sessions.clone()),
            ChangeSet::AuthorizedApps(apps) => update.authorized_apps = Some(apps.clone()),
            ChangeSet::Terms(terms) => {
                update.terms = Some(terms.clone().map(|terms| (terms, self.site_name.clone())));
            }
            ChangeSet::Gifs {
                query,
                offset,
                page,
            } => update.gifs = Some((query.clone(), *offset, page.clone())),
            ChangeSet::ReactionChanged { reaction, added } => {
                let react = |post: &matty_api::models::Post| {
                    let mut post = post.clone();
                    let reactions = &mut post.metadata.reactions;
                    let same = |other: &matty_api::models::Reaction| {
                        other.user_id == reaction.user_id && other.emoji_name == reaction.emoji_name
                    };
                    reactions.retain(|other| !same(other));
                    if *added {
                        reactions.push((**reaction).clone());
                    }
                    post
                };
                let listed = self
                    .listing
                    .as_ref()
                    .and_then(|(_, posts)| posts.as_deref())
                    .and_then(|posts| posts.iter().find(|post| post.id == reaction.post_id))
                    .or_else(|| {
                        self.search
                            .as_ref()
                            .and_then(|(_, posts)| posts.as_deref())
                            .and_then(|posts| posts.iter().find(|post| post.id == reaction.post_id))
                    })
                    .map(react);
                if let Some(post) = listed {
                    return self.apply_change(&ChangeSet::PostChanged(Arc::new(post)));
                }
            }
            // Edited or deleted in any channel: a listing or search results
            // showing it follow, not only the open channel's pins.
            ChangeSet::PostChanged(post) => {
                if let Some((listing, Some(listed))) = self.listing.as_mut()
                    && !matches!(listing, matty_sync::Listing::EditHistory { .. })
                    && let Some(patched) = patched_posts(listed, post)
                {
                    *listed = patched;
                    update.listing = self.listing_content();
                }
                if let Some((_, Some(found))) = self.search.as_mut()
                    && let Some(patched) = patched_posts(found, post)
                {
                    *found = patched;
                    update.search = self.search_model();
                }
            }
            // Marked unread, here or on another device: the open channel's
            // "New messages" line moves to where it now starts.
            ChangeSet::MarkedUnread {
                channel_id,
                last_viewed_at,
            } if self.is_open(channel_id) && *last_viewed_at > 0 => {
                self.unread_since = Some(*last_viewed_at);
                if self.posts.is_some() {
                    update.channel = self.channel_update();
                }
            }
            ChangeSet::LeftChannel { channel_id } => {
                update.left_channel = Some(channel_id.clone().into());
            }
            ChangeSet::RemovedFromChannel {
                channel_id,
                name,
                remover_id,
            } => {
                let remover = self
                    .users
                    .get(remover_id)
                    .map(|user| crate::transcript::display_name_as(user, self.names))
                    .unwrap_or_else(|| crate::t!("removed-someone").to_string());
                update.removed_from = Some((
                    channel_id.clone().into(),
                    name.clone().into(),
                    remover.into(),
                ));
            }
            ChangeSet::PasswordChanged => update.password_changed = Some(Ok(())),
            ChangeSet::Deactivated => update.deactivated = Some(Ok(())),
            ChangeSet::MfaSecret(secret) => update.mfa_secret = Some(secret.clone()),
            ChangeSet::Mfa(on) => {
                // Pictures the server refused while it required MFA (#1284).
                if *on {
                    self.avatars.retry_failed();
                    self.emoji_images.retry_failed();
                    self.team_icons.retry_failed();
                }
                update.mfa = Some(Ok(*on));
            }
            ChangeSet::Invites { outcomes, .. } => {
                let mut report = InviteReport::default();
                for outcome in outcomes.iter() {
                    let Some(error) = &outcome.error else {
                        report.sent += 1;
                        continue;
                    };
                    let who: SharedString = if !outcome.email.is_empty() {
                        outcome.email.clone().into()
                    } else if let Some(user) = self.users.get(&outcome.user_id) {
                        crate::transcript::display_name(user).into()
                    } else {
                        crate::t!("invite-someone")
                    };
                    let why: SharedString = if error.message.is_empty() {
                        error.id.clone().into()
                    } else {
                        error.message.clone().into()
                    };
                    report.failed.push((who, why));
                }
                update.invites.push(report);
            }
            ChangeSet::AccessTokens { created, tokens } => {
                update.access_tokens = Some(Ok(AccessTokens {
                    created: created.clone(),
                    tokens: tokens.clone(),
                }));
            }
            ChangeSet::Failed(matty_sync::CommandError::Server {
                action:
                    "list your access tokens"
                    | "create an access token"
                    | "turn on an access token"
                    | "turn off an access token"
                    | "delete an access token",
                error,
                ..
            }) => {
                update.access_tokens = Some(Err(error.clone().into()));
            }
            ChangeSet::Failed(matty_sync::CommandError::Server {
                action:
                    "set up multi-factor authentication"
                    | "turn on multi-factor authentication"
                    | "turn off multi-factor authentication",
                error,
                ..
            }) => {
                update.mfa = Some(Err(error.clone().into()));
            }
            ChangeSet::Failed(matty_sync::CommandError::Server {
                action: "deactivate your account",
                error,
                ..
            }) => {
                update.deactivated = Some(Err(error.clone().into()));
            }
            ChangeSet::Failed(matty_sync::CommandError::Server {
                action: "change your password",
                error,
                ..
            }) => {
                update.password_changed = Some(Err(error.clone().into()));
            }
            ChangeSet::Failed(matty_sync::CommandError::Server {
                action: "make team admin" | "remove team admin" | "remove from team",
                error,
                ..
            }) => {
                update.refused = Some(crate::t!("team-members-failed", error = error.as_str()));
            }
            ChangeSet::Failed(matty_sync::CommandError::Server {
                action: action @ ("change team settings" | "regenerate the invite link"),
                error,
                ..
            }) => {
                update.refused = Some(if *action == "change team settings" {
                    crate::t!("team-settings-failed", error = error.as_str())
                } else {
                    crate::t!("team-settings-regenerate-failed", error = error.as_str())
                });
            }
            ChangeSet::FileLink { file_id, link } => {
                update.public_link = Some((file_id.clone(), link.clone()));
            }
            ChangeSet::Failed(matty_sync::CommandError::Server {
                action: "get a public link",
                error,
                ..
            }) => {
                update.refused = Some(crate::t!("chan-public-link-failed", error = error.as_str()));
            }
            ChangeSet::Failed(matty_sync::CommandError::Server {
                action: "send a test notification",
                error,
                ..
            }) => {
                update.refused = Some(crate::t!(
                    "prefs-test-notification-failed",
                    error = error.as_str()
                ));
            }
            ChangeSet::Failed(matty_sync::CommandError::Server {
                action: "change channel",
                error,
                ..
            }) => {
                // Such as an address another channel has: the sidebar,
                // header and Rename dialog go back to what the server holds.
                update.refused = Some(crate::t!("chan-change-failed", error = error.as_str()));
                update.categories = self.shown_categories();
                self.shown = None;
                update.channel = self.channel_update();
            }
            ChangeSet::Failed(matty_sync::CommandError::Server {
                action: "change channel privacy",
                error,
                ..
            }) => {
                update.refused = Some(crate::t!("chan-privacy-failed", error = error.as_str()));
            }
            ChangeSet::Failed(matty_sync::CommandError::Server {
                action: "convert the group message",
                error,
                ..
            }) => {
                update.refused = Some(crate::t!(
                    "chan-convert-group-failed",
                    error = error.as_str()
                ));
            }
            ChangeSet::Failed(matty_sync::CommandError::Server {
                action: "unarchive channel",
                error,
                ..
            }) => {
                update.refused = Some(crate::t!("chan-unarchive-failed", error = error.as_str()));
            }
            ChangeSet::Failed(matty_sync::CommandError::Server {
                action: "save your profile",
                error,
                ..
            }) => {
                // Such as a wrong password for a new email (#212).
                update.refused = Some(crate::t!("profile-save-failed", error = error.as_str()));
            }
            // Anything else the user asked for: what did not happen and why.
            // Background writes have no sentence, so they stay in the log.
            ChangeSet::Failed(matty_sync::CommandError::Server {
                action,
                target,
                error,
            }) => {
                update.refused = crate::offline::refused(action, error);
                match *action {
                    // These show the change before the server answers.
                    "remove member" => self.load_members(target),
                    "edit" | "delete" | "pin message" | "unpin message" | "remove link preview" => {
                        self.show_again(target, *action == "delete", &mut update);
                    }
                    "save notification preferences" if !self.notify_props.is_empty() => {
                        update.notify_props = Some(self.notify_props.clone());
                    }
                    _ => {}
                }
            }
            ChangeSet::Channel { channel, member } if self.is_open(&channel.id) => {
                if !channel.team_id.is_empty() && !self.team_admins.contains_key(&channel.team_id) {
                    self.team_admins
                        .insert(channel.team_id.clone(), Default::default());
                    self.send(Command::TeamAdmins {
                        team_id: channel.team_id.clone(),
                    });
                }
                let was_archived = self.channel.as_ref().map(|old| old.delete_at != 0);
                self.channel = Some(channel.clone());
                // Archived or restored while open (#965): the composer
                // and its note swap.
                let archive_changed =
                    was_archived.is_some_and(|was| was != (channel.delete_at != 0));
                if archive_changed {
                    self.archived.remove(channel.id.as_str());
                }
                // Made public or private while open: the header's icon and
                // the intro follow.
                let kind = match channel.kind.as_str() {
                    "O" => Some(ChannelKind::Public),
                    "P" => Some(ChannelKind::Private),
                    _ => None,
                };
                let kind_changed = match (kind, self.open.as_mut()) {
                    (Some(kind), Some(open)) if open.kind != kind => {
                        open.kind = kind;
                        open.name = channel.display_name.clone().into();
                        true
                    }
                    _ => false,
                };
                // Renamed while open: the header, the window title and the
                // composer's placeholder follow, as the sidebar does.
                if matches!(channel.kind.as_str(), "O" | "P")
                    && let Some(open) = self.open.as_mut()
                    && open.name.as_ref() != channel.display_name
                {
                    open.name = channel.display_name.clone().into();
                    update.renamed = Some(open.name.clone());
                }
                if archive_changed || kind_changed {
                    // A posts patch would leave the composer and header as
                    // they were.
                    self.shown = None;
                    update.channel = self.channel_update();
                }
                if let Some(member) = member {
                    self.member = Some(member.clone());
                    if self.shown.is_some() {
                        update.notifications = Some(notifications(member));
                    }
                }
                // After the member: whether the user may manage it follows.
                self.ask_roles();
                update.details = self.shown_details();
            }
            ChangeSet::History {
                channel_id,
                at_start,
                at_end,
                failed,
            } if self.is_open(channel_id) => {
                update.history = Some((*at_start, *at_end, *failed));
            }
            ChangeSet::Stats(stats) if self.is_open(&stats.channel_id) => {
                self.known_stats
                    .insert(stats.channel_id.clone(), stats.clone());
                self.stats = Some(stats.clone());
                update.details = self.shown_details();
                // Someone joined or left: a loaded member list follows.
                if self.members.as_ref().is_some_and(|members| {
                    i64::try_from(members.user_ids.len()).ok() != Some(stats.member_count)
                }) {
                    self.load_members(&stats.channel_id);
                }
            }
            ChangeSet::Roles(roles) => {
                for role in roles.iter() {
                    self.roles
                        .insert(role.name.clone(), role.permissions.clone());
                }
                update.details = self.shown_details();
                update.teams = Some(self.rail_teams());
            }
            ChangeSet::TeamMembers(members) => {
                self.team_roles = Some(
                    members
                        .iter()
                        .filter(|member| member.delete_at == 0)
                        .map(|member| (member.team_id.clone(), member.clone()))
                        .collect(),
                );
                // The team roles' permissions may not be known yet.
                self.ask_roles();
                update.details = self.shown_details();
                update.teams = Some(self.rail_teams());
            }
            ChangeSet::TeamNonMembers {
                team_id,
                invite_id,
                users,
            } => {
                for user in users.iter() {
                    self.avatars.learn(&user.id, user.last_picture_update);
                    self.users.insert(user.id.clone(), user.clone());
                }
                let mut people: Vec<_> = users
                    .iter()
                    .filter(|user| user.id != self.me.0 && user.delete_at == 0 && !user.is_bot)
                    .map(|user| self.profile(user))
                    .collect();
                people.sort_by_key(|person| person.display_name.to_lowercase());
                let link = self.invite_link(invite_id);
                update.team_invitees = Some((team_id.clone().into(), link, people));
            }
            ChangeSet::TeamAdmins { team_id, admins } => {
                self.team_admins
                    .insert(team_id.clone(), admins.iter().cloned().collect());
                if self.open_team() == Some(team_id.as_str()) {
                    update.profiles = Some(self.profiles());
                }
            }
            ChangeSet::TeamPeople {
                team_id,
                users,
                admins,
            } => {
                self.team_admins
                    .insert(team_id.clone(), admins.iter().cloned().collect());
                for user in users.iter() {
                    self.avatars.learn(&user.id, user.last_picture_update);
                    self.users.insert(user.id.clone(), user.clone());
                }
                let people = users
                    .iter()
                    .filter(|user| user.delete_at == 0 && !user.is_bot)
                    .map(|user| crate::team_members::TeamPerson {
                        profile: self.profile(user),
                        admin: admins.iter().any(|id| id == &user.id),
                        me: user.id == self.me.0,
                    })
                    .collect();
                update.team_people = Some((team_id.clone(), people));
            }
            ChangeSet::TeamSettings(team) => {
                update.team_settings = Some(crate::team_settings::TeamSettings {
                    id: team.id.clone().into(),
                    name: team.display_name.clone().into(),
                    description: team.description.clone().into(),
                    open: team.allow_open_invite,
                    domains: team.allowed_domains.clone().into(),
                    icon: team.last_team_icon_update,
                    link: self.invite_link(&team.invite_id),
                    group_synced: team.group_constrained,
                });
            }
            ChangeSet::DateJump {
                channel_id,
                post_id,
                ..
            } if self.is_open(channel_id) => {
                update.date_jump = Some(post_id.as_deref().map(SharedString::from));
            }
            ChangeSet::CommonTeams {
                channel_id,
                team_ids,
            } if self.is_open(channel_id) => {
                let unshared = team_ids.is_empty();
                if self.unshared.insert(channel_id.clone(), unshared) != Some(unshared)
                    && self.posts.is_some()
                {
                    update.channel = self.channel_update();
                }
                update.convert_teams = Some(
                    team_ids
                        .iter()
                        .filter_map(|id| self.teams.iter().find(|team| &team.id == id))
                        .map(|team| (team.id.clone().into(), team.display_name.clone().into()))
                        .collect(),
                );
            }
            ChangeSet::NonMembers { channel_id, users } if self.is_open(channel_id) => {
                for user in users.iter() {
                    self.avatars.learn(&user.id, user.last_picture_update);
                    self.users.insert(user.id.clone(), user.clone());
                }
                let mut people: Vec<_> = users
                    .iter()
                    .filter(|user| user.id != self.me.0 && user.delete_at == 0 && !user.is_bot)
                    .map(|user| self.profile(user))
                    .collect();
                people.sort_by_key(|person| person.display_name.to_lowercase());
                update.addable = Some(people);
            }
            ChangeSet::Typing {
                user_id,
                channel_id,
                parent_id,
            } if self.is_open(channel_id) && parent_id.is_empty() && *user_id != self.me.0 => {
                self.typing.retain(|(id, _)| id != user_id);
                self.typing.push((user_id.clone(), Instant::now()));
                update.typing = Some(self.typing_names());
                self.note_typing(channel_id, user_id, &mut update);
            }
            ChangeSet::Typing {
                user_id, parent_id, ..
            } if !parent_id.is_empty()
                && *user_id != self.me.0
                && self
                    .thread
                    .as_ref()
                    .is_some_and(|(root_id, _)| root_id == parent_id) =>
            {
                self.thread_typing.retain(|(id, _)| id != user_id);
                self.thread_typing.push((user_id.clone(), Instant::now()));
                update.thread_typing = Some(self.thread_typing_names());
            }
            ChangeSet::Typing {
                user_id,
                channel_id,
                parent_id,
            } if parent_id.is_empty() && *user_id != self.me.0 => {
                self.note_typing(channel_id, user_id, &mut update);
            }
            ChangeSet::Outbox { channel_id, sends } => {
                let waiting = sends
                    .iter()
                    .filter(|send| send.last_error.is_none())
                    .count();
                let before: usize = self.queued.values().sum();
                if waiting == 0 {
                    self.queued.remove(channel_id);
                } else {
                    self.queued.insert(channel_id.clone(), waiting);
                }
                let now: usize = self.queued.values().sum();
                if now != before {
                    update.queued = Some(now);
                }
                if self.outbox.get(channel_id).map_or(&[][..], |old| &**old) != &**sends {
                    if sends.is_empty() {
                        self.outbox.remove(channel_id);
                    } else {
                        self.outbox.insert(channel_id.clone(), sends.clone());
                    }
                    update.outbox = Some(self.outbox_rows());
                }
                if !self.is_open(channel_id) {
                    return update;
                }
                let failed = sends
                    .iter()
                    .filter_map(|send| {
                        let error = send.last_error.as_deref()?;
                        let reason = crate::offline::not_sent_reason(error);
                        Some((send.pending_post_id.clone(), reason))
                    })
                    .collect();
                if failed != self.failed {
                    self.failed = failed;
                    update.channel = self.channel_update();
                }
            }
            ChangeSet::Posts { channel_id, posts } => {
                if let Some(post_id) = self.edit_history_stale(posts) {
                    self.send(Command::LoadListing(matty_sync::Listing::EditHistory {
                        post_id,
                    }));
                }
                if self.pins_changed(channel_id, posts) {
                    self.send(Command::LoadListing(matty_sync::Listing::Pinned {
                        channel_id: channel_id.clone(),
                    }));
                }
                // Someone who just posted has stopped typing.
                if let (Some(newest), Some(typing)) = (
                    posts.last(),
                    self.channel_typing.get_mut(channel_id.as_str()),
                ) {
                    let before = typing.len();
                    typing.retain(|(id, _)| *id != newest.user_id);
                    if typing.len() != before {
                        self.channel_typing.retain(|_, typing| !typing.is_empty());
                        update.channel_typing = Some(self.channel_typing_names());
                    }
                }
                if self
                    .open
                    .as_ref()
                    .is_some_and(|row| row.id.as_ref() == channel_id)
                {
                    // Someone who just posted has stopped typing.
                    let newest = posts.last().map(|post| post.user_id.as_str());
                    let typing = self.typing.len();
                    self.typing.retain(|(id, _)| Some(id.as_str()) != newest);
                    if self.typing.len() != typing {
                        update.typing = Some(self.typing_names());
                    }
                    self.posts = Some(posts.clone());
                    let had_shown = self.shown.is_some();
                    let channel_update = self.channel_update();
                    update.profiles = match &channel_update {
                        Some(ChannelUpdate::Replace(model)) => Some(model.profiles.clone()),
                        _ if had_shown && self.members.is_none() => Some(self.profiles()),
                        _ => None,
                    };
                    update.channel = channel_update;
                }
            }
            ChangeSet::Arrived(arrived) => {
                // Someone who just posted where the user isn't looking has
                // stopped typing there too: only the open channel's posts
                // come as a snapshot.
                if let Some(typing) = self.channel_typing.get_mut(&arrived.post.channel_id) {
                    let before = typing.len();
                    typing.retain(|(id, _)| *id != arrived.post.user_id);
                    if typing.len() != before {
                        self.channel_typing.retain(|_, typing| !typing.is_empty());
                        update.channel_typing = Some(self.channel_typing_names());
                    }
                }
                // A new mention refreshes an open Recent mentions pane.
                if let Some((listing @ matty_sync::Listing::Mentions { .. }, Some(_))) =
                    &self.listing
                    && arrived.post.user_id != self.me.0
                    && (arrived.mentioned || self.prefs.keys.mentioned(&arrived.post.message))
                {
                    self.send(Command::LoadListing(listing.clone()));
                }
                let mut arrival = Arrival::new(arrived, &self.me.0, &self.prefs);
                arrival.out_of_office = self.out_of_office;
                update.arrived = Some(arrival);
            }
            ChangeSet::Reacted(reacted) => {
                let prefs = matty_notify::ChannelPrefs::from_props(&reacted.channel_props);
                let post = &reacted.post;
                update.reacted = Some(ReactionNotice {
                    user_id: reacted.reaction.user_id.clone(),
                    name: self
                        .profile_by_id(&reacted.reaction.user_id)
                        .map(|profile| profile.display_name),
                    emoji: reacted.reaction.emoji_name.clone(),
                    post_id: post.id.clone(),
                    channel_id: post.channel_id.clone(),
                    root_id: post.root_id.clone(),
                    message: post.message.clone(),
                    channel_name: self.channel_name(&post.channel_id),
                    quiet: prefs.muted
                        || prefs.desktop == Some(matty_notify::Level::None)
                        || (prefs.desktop.is_none()
                            && self.prefs.desktop == matty_notify::Level::None)
                        || self.out_of_office,
                    collapsed_threads: self.threads_on.unwrap_or(false),
                });
            }
            ChangeSet::Me(user) => {
                update.account_loading = Some(false);
                if std::mem::take(&mut self.load_failed) {
                    update.connection = Some(self.connection());
                }
                self.avatars.learn(&user.id, user.last_picture_update);
                self.take_me(user, &mut update);
                // Whether the user is a guest changes what they may send.
                update.features = self.user_features();
                if self.posts.is_some() {
                    update.channel = self.channel_update();
                }
            }
            ChangeSet::Thread {
                root_id,
                posts,
                older,
                failed,
            } => {
                if let Some((open, shown)) = &mut self.thread
                    && open == root_id
                {
                    *shown = Some(posts.clone());
                    self.thread_pages = (*older, *failed);
                    // Someone whose reply just landed has stopped typing,
                    // as in the channel.
                    let newest = posts
                        .iter()
                        .max_by_key(|post| post.create_at)
                        .map(|post| post.user_id.as_str());
                    let typing = self.thread_typing.len();
                    self.thread_typing
                        .retain(|(id, _)| Some(id.as_str()) != newest);
                    if self.thread_typing.len() != typing {
                        update.thread_typing = Some(self.thread_typing_names());
                    }
                    update.thread = self.thread_model();
                }
            }
            ChangeSet::ReplyRoots { channel_id, roots } => {
                if self
                    .open
                    .as_ref()
                    .is_some_and(|row| row.id.as_ref() == channel_id)
                {
                    self.reply_roots = roots.clone();
                }
            }
            ChangeSet::ThreadList {
                team_id,
                threads,
                roots,
                more,
                failed,
            } if self.team.as_ref() == Some(team_id) => {
                self.thread_list = Some((threads.clone(), roots.clone(), *more, *failed));
                let seen = self.seen_thread.take();
                if self.line_new_replies(seen.as_deref()) {
                    update.thread = self.thread_model();
                }
                if let Some(seen) = seen {
                    self.read_listed(&seen);
                }
                update.threads = Some(self.threads_model());
                self.refresh_reply_footers(&mut update);
            }
            ChangeSet::Users(users) => {
                for user in users.iter() {
                    self.avatars.learn(&user.id, user.last_picture_update);
                    self.users.insert(user.id.clone(), user.clone());
                    self.take_me(user, &mut update);
                }
                if self.names_a_group(users) {
                    update.categories = self.shown_categories();
                }
                if self.thread_list.is_some() {
                    update.threads = Some(self.threads_model());
                }
                if self
                    .thread
                    .as_ref()
                    .is_some_and(|(_, posts)| posts.is_some())
                {
                    update.thread = self.thread_model();
                }
                if self
                    .search
                    .as_ref()
                    .is_some_and(|(_, posts)| posts.is_some())
                {
                    update.search = self.search_model();
                }
                update.channel_files = self.channel_files_model();
                if self
                    .listing
                    .as_ref()
                    .is_some_and(|(_, posts)| posts.is_some())
                {
                    update.listing = self.listing_content();
                }
                if self.posts.is_some() {
                    update.channel = self.channel_update();
                    update.profiles = Some(self.profiles());
                    if !self.typing.is_empty() {
                        update.typing = Some(self.typing_names());
                    }
                }
            }
            ChangeSet::OwnProfileAttributes { fields, values } => {
                update.own_profile_attributes = Some((fields.clone(), values.clone()));
            }
            ChangeSet::ProfileAttributes {
                user_id,
                attributes,
            } => {
                self.attributes.insert(user_id.clone(), attributes.clone());
                if self.posts.is_some() {
                    update.profiles = Some(self.profiles());
                }
                if self
                    .thread
                    .as_ref()
                    .is_some_and(|(_, posts)| posts.is_some())
                {
                    update.thread = self.thread_model();
                }
                update.profile_attributes = self.users.get(user_id).map(|user| self.profile(user));
            }
            ChangeSet::LinkPreview { url, graph } => {
                update.link_preview = Some((
                    url.clone(),
                    graph
                        .as_deref()
                        .map(|graph| crate::embeds::link_card(url, graph)),
                ));
            }
            ChangeSet::Scheduled(posts) => update.scheduled = Some(posts.clone()),
            ChangeSet::ContentFlagging { team_id, config } => {
                self.flagging.insert(team_id.clone(), config.clone());
                if self.open_team() == Some(team_id.as_str()) && self.posts.is_some() {
                    update.channel = self.channel_update();
                }
            }
            ChangeSet::Config(capabilities) => {
                self.max_post_size = Some(capabilities.max_post_size);
                self.join_leave_default = capabilities.join_leave_default;
                self.settle_join_leave(&mut update);
                self.unread_section_default = capabilities.unread_section_default;
                let unread_section = self
                    .unread_section_chosen
                    .unwrap_or(self.unread_section_default);
                if unread_section != self.unread_section {
                    self.unread_section = unread_section;
                    update.categories = self.shown_categories();
                }
                self.profile_attributes = capabilities.profile_attributes;
                self.synced_profile = capabilities.synced_profile;
                if self.primary_team != capabilities.primary_team {
                    self.primary_team = capabilities.primary_team.clone();
                    update.teams = Some(self.rail_teams());
                }
                if self.shared_channel_dms != capabilities.shared_channel_dms {
                    self.shared_channel_dms = capabilities.shared_channel_dms;
                    if self.posts.is_some() {
                        update.channel = self.channel_update();
                    }
                }
                if self.dms_within_team != capabilities.dms_within_team {
                    self.dms_within_team = capabilities.dms_within_team;
                    if let Some(row) = self.open.as_ref().filter(|row| {
                        matches!(
                            row.kind,
                            ChannelKind::Direct { .. } | ChannelKind::Group { .. }
                        )
                    }) && self.dms_within_team
                        && !self.is_offline()
                    {
                        self.send(Command::CommonTeams {
                            channel_id: row.id.to_string(),
                        });
                    }
                    if self.posts.is_some() {
                        update.channel = self.channel_update();
                    }
                }
                if self.content_flagging != capabilities.content_flagging {
                    self.content_flagging = capabilities.content_flagging;
                    if self.posts.is_some() {
                        update.channel = self.channel_update();
                    }
                }
                if self.guest_tags == capabilities.hide_guest_tags {
                    self.guest_tags = !capabilities.hide_guest_tags;
                    if self.posts.is_some() {
                        update.channel = self.channel_update();
                    }
                    update.thread = self.thread_model();
                    update.categories = self.shown_categories();
                }
                if self.channel_banners != capabilities.channel_banners {
                    self.channel_banners = capabilities.channel_banners;
                    if self.posts.is_some() {
                        update.channel = self.channel_update();
                    }
                }
                self.site_name = capabilities
                    .site_name
                    .clone()
                    .unwrap_or_else(|| "Mattermost".to_owned())
                    .into();
                // The official client checks on every start; so does this,
                // and again whenever the config comes back.
                if let Some(re_acceptance_days) = capabilities.custom_terms {
                    self.send(Command::CheckTerms { re_acceptance_days });
                }
                if self.move_threads != capabilities.move_threads {
                    self.move_threads = capabilities.move_threads.clone();
                    if self.posts.is_some() {
                        update.channel = self.channel_update();
                    }
                }
                update.max_file_size = Some(capabilities.max_file_size);
                self.server_features = Some(crate::priority::Features::of(capabilities));
                update.features = self.user_features();
                update.help_links = Some(capabilities.help_links.clone());
                update.about = Some(crate::about::ServerAbout::of(&self.server, capabilities));
                update.announcement = Some(capabilities.announcement.clone());
                self.threads_choice = Some(matches!(
                    capabilities.collapsed_threads,
                    matty_api::capabilities::CollapsedThreads::DefaultOn
                        | matty_api::capabilities::CollapsedThreads::DefaultOff
                ));
                update.collapsed_threads = self.threads();
                // `highlight_keys` came in 9.3 (below Matty's floor) for
                // licensed servers; an unlicensed one drops the prop.
                update.highlight_keys = Some(capabilities.licensed);
            }
            ChangeSet::CollapsedThreads(on) => {
                let changed = self.threads_on != Some(*on);
                self.threads_on = Some(*on);
                update.collapsed_threads = self.threads();
                // The footer gives way to inline replies, or back (#123).
                if changed && self.posts.is_some() {
                    update.channel = self.channel_update();
                }
            }
            ChangeSet::AccountPreferences(preferences) => {
                update.account_preferences = Some(preferences.clone());
                self.auto_reset = Some(
                    preferences
                        .iter()
                        .find(|p| p.category == "auto_reset_manual_status" && p.name == self.me.0)
                        .map(|p| p.value == "true"),
                );
                self.check_reset(&mut update);
                self.dm_limit_chosen = dm_limit(preferences);
                let limit = self.dm_limit_chosen.unwrap_or(self.dm_limit_unset);
                self.unread_section_chosen = preferences
                    .iter()
                    .find(|p| p.category == "sidebar_settings" && p.name == "show_unread_section")
                    .map(|p| p.value == "true");
                let unread_section = self
                    .unread_section_chosen
                    .unwrap_or(self.unread_section_default);
                if limit != self.dm_limit || unread_section != self.unread_section {
                    self.dm_limit = limit;
                    self.unread_section = unread_section;
                    update.categories = self.shown_categories();
                }
                self.join_leave_chosen = preferences
                    .iter()
                    .find(|p| p.category == "advanced_settings" && p.name == "join_leave")
                    .map(|p| p.value != "false");
                self.settle_join_leave(&mut update);
            }
            ChangeSet::LinkPreviews(on) if *on != self.link_previews => {
                self.link_previews = *on;
                if self.posts.is_some() {
                    update.channel = self.channel_update();
                }
                update.thread = self.thread_model();
            }
            ChangeSet::Connection(connection) => match connection {
                Connection::Socket(matty_api::ws::ConnectionState::Unauthorized)
                | Connection::Expired => {
                    update.expired = true;
                    update.connection = Some(ConnectionState::Offline);
                }
                Connection::Socket(state) => {
                    // Pictures that could not load while offline get
                    // another try.
                    if matches!(state, matty_api::ws::ConnectionState::Connected { .. }) {
                        self.avatars.retry_failed();
                        self.emoji_images.retry_failed();
                        self.team_icons.retry_failed();
                    }
                    self.socket = Some(state.clone());
                    update.connection = Some(self.connection());
                }
                Connection::Loading => update.account_loading = Some(true),
                Connection::Failed { .. } => {
                    self.load_failed = true;
                    update.connection = Some(self.connection());
                }
                Connection::MfaRequired => {
                    // The server answered; the setup says what it wants.
                    if std::mem::take(&mut self.load_failed) {
                        update.connection = Some(self.connection());
                    }
                    update.mfa_required = true;
                }
                Connection::SignedOut => update.signed_out = true,
                Connection::ChannelFailed { channel_id, .. } if self.is_open(channel_id) => {
                    self.posts_failed = true;
                    update.posts_failed = Some(true);
                }
                Connection::ChannelLoaded { channel_id } if self.is_open(channel_id) => {
                    self.posts_failed = false;
                    update.posts_failed = Some(false);
                }
                _ => {}
            },
            _ => {}
        }
        if let Some(state) = &update.connection {
            let offline = *state != ConnectionState::Online;
            if offline != self.offline {
                self.offline = offline;
                if !offline {
                    // Back online: files queued in a tray upload now.
                    update.resume_uploads = self
                        .uploads
                        .iter_mut()
                        .filter_map(|(id, job)| job.queued.take().map(|_| id.as_str().into()))
                        .collect();
                }
                // Only an empty channel reads it, and a patch would not
                // carry it.
                if self.posts.as_ref().is_some_and(|posts| posts.is_empty()) {
                    self.shown = None;
                    update.channel = self.channel_update();
                }
            }
        }
        update
    }

    /// The details for a channel view that has its model; before that the
    /// first snapshot carries them.
    fn shown_details(&self) -> Option<Details> {
        let shown = self.shown.as_ref()?;
        Some(self.details(shown.iter().filter(|post| post.pinned).count()))
    }

    /// Whether the shown team's sidebar has a direct message with any of
    /// `users`, whose rows carry their presence.
    fn shows_conversation_with(&self, users: &std::collections::HashSet<&str>) -> bool {
        if users.is_empty() {
            return false;
        }
        let Some(sections) = self.team.as_ref().and_then(|team| self.sections.get(team)) else {
            return false;
        };
        sections
            .iter()
            .flat_map(|section| section.channels.iter())
            .filter_map(|channel| channel.dm_user_id.as_deref())
            .any(|id| users.contains(id))
    }

    /// Whether any of `users` is among the open channel's profiles (see
    /// [`Self::profiles`]).
    fn profiles_include(&self, users: &std::collections::HashSet<&str>) -> bool {
        if users.is_empty() {
            return false;
        }
        if let Some(members) = &self.members {
            return members
                .user_ids
                .iter()
                .any(|id| users.contains(id.as_str()));
        }
        self.posts
            .iter()
            .flat_map(|posts| posts.iter())
            .any(|post| users.contains(post.user_id.as_str()))
    }

    /// Whether any of `users` wrote in the open thread.
    fn thread_includes(&self, users: &std::collections::HashSet<&str>) -> bool {
        !users.is_empty()
            && self
                .thread
                .iter()
                .filter_map(|(_, posts)| posts.as_ref())
                .flat_map(|posts| posts.iter())
                .any(|post| users.contains(post.user_id.as_str()))
    }

    /// The shown team's sidebar as it is now, for a view that just opened
    /// a conversation the sidebar had hidden.
    pub fn sidebar(&self) -> Update {
        Update {
            categories: self.shown_categories(),
            ..Update::default()
        }
    }

    /// Whether a team's membership follows linked groups (#958).
    pub fn team_group_synced(&self, team_id: &str) -> bool {
        self.teams
            .iter()
            .any(|team| team.id == team_id && team.group_constrained)
    }

    /// The public and private channels the user is in on `team_id`, by
    /// name: what a guest invite can let someone into (#1275).
    pub fn team_channels(&self, team_id: &str) -> Vec<crate::directory::GuestChannel> {
        let mut channels: Vec<crate::directory::GuestChannel> = self
            .sections
            .get(team_id)
            .into_iter()
            .flat_map(|sections| sections.iter())
            .flat_map(|section| section.channels.iter())
            .filter(|channel| matches!(channel.kind.as_str(), "O" | "P"))
            .map(|channel| crate::directory::GuestChannel {
                id: channel.id.clone().into(),
                name: channel.display_name.clone().into(),
                private: channel.kind == "P",
            })
            .collect();
        channels.sort_by_key(|channel| (channel.name.to_lowercase(), channel.id.clone()));
        channels.dedup_by(|a, b| a.id == b.id);
        channels
    }

    fn shown_categories(&self) -> Option<Vec<Category>> {
        let sections = self.sections.get(self.team.as_ref()?)?;
        Some(self.categories(sections))
    }

    /// The display name of a private channel, direct or group message in
    /// the sidebar (#2035); `None` for a public channel or one not there.
    pub fn private_channel_name(&self, channel_id: &str) -> Option<String> {
        self.sections
            .values()
            .flat_map(|sections| sections.iter())
            .flat_map(|section| section.channels.iter())
            .find(|channel| channel.id == channel_id)
            .filter(|channel| matches!(channel.kind.as_str(), "P" | "D" | "G"))
            .map(|channel| channel.display_name.clone())
    }

    /// The link to a post, `{server}/{team}/pl/{post_id}` (#133). The team
    /// is the one whose sidebar holds the channel; direct and group
    /// messages, which belong to no team, use the team on screen, as the
    /// webapp does.
    pub fn permalink(&self, channel_id: &str, post_id: &str) -> Option<String> {
        let team_id = self
            .sections
            .iter()
            .find(|(_, sections)| {
                sections.iter().any(|section| {
                    section.channels.iter().any(|channel| {
                        channel.id == channel_id && !matches!(channel.kind.as_str(), "D" | "G")
                    })
                })
            })
            .map(|(team_id, _)| team_id)
            .or(self.team.as_ref())?;
        let team = self.teams.iter().find(|team| &team.id == team_id)?;
        Some(format!(
            "{}/{}/pl/{post_id}",
            self.server.trim_end_matches('/'),
            team.name
        ))
    }

    /// The link to a channel, as the webapp's "Copy Link" gives it (#754):
    /// `{server}/{team}/channels/{name}`, `{server}/{team}/messages/@{user}`
    /// for a direct message and `{server}/{team}/messages/{name}` for a
    /// group. Direct and group messages use the team on screen.
    /// The address of the team on screen's channels, up to the handle:
    /// `{server}/{team}/channels/`.
    pub fn channels_prefix(&self) -> Option<String> {
        let team_id = self.team.as_ref()?;
        let team = self.teams.iter().find(|team| &team.id == team_id)?;
        Some(format!(
            "{}/{}/channels/",
            self.server.trim_end_matches('/'),
            team.name
        ))
    }

    pub fn channel_link(&self, channel_id: &str) -> Option<String> {
        let (team_id, _, channel) = self.channel_loc_anywhere(channel_id)?;
        let team_id = if matches!(channel.kind.as_str(), "D" | "G") {
            self.team.as_ref().unwrap_or(team_id)
        } else {
            team_id
        };
        let team = self.teams.iter().find(|team| &team.id == team_id)?;
        let path = match channel.kind.as_str() {
            "D" => format!("messages/@{}", channel.display_name),
            "G" => format!("messages/{}", channel.name),
            _ => format!("channels/{}", channel.name),
        };
        Some(format!(
            "{}/{}/{path}",
            self.server.trim_end_matches('/'),
            team.name
        ))
    }

    fn team_name(&self) -> Option<SharedString> {
        let team = self.team.as_ref()?;
        let team = self.teams.iter().find(|candidate| &candidate.id == team)?;
        Some(team.display_name.clone().into())
    }

    fn categories(&self, sections: &[SidebarSection]) -> Vec<Category> {
        let open = self.open.as_ref().map(|row| row.id.as_ref());
        self.categories_showing(sections, open)
    }

    /// The categories, with `open` shown even past the limit on direct
    /// messages.
    fn categories_showing(&self, sections: &[SidebarSection], open: Option<&str>) -> Vec<Category> {
        let mut categories = self.server_categories(sections, open);
        if self.unread_section {
            let kept = self.kept_unread.as_deref().filter(|id| open == Some(*id));
            if let Some(unreads) = unreads_section(&mut categories, kept) {
                categories.insert(0, unreads);
            }
        }
        categories
    }

    fn channel_row(&self, channel: &SidebarChannel) -> ChannelRow {
        let kind = match channel.kind.as_str() {
            "P" => ChannelKind::Private,
            "D" => ChannelKind::Direct {
                presence: channel
                    .dm_user_id
                    .as_ref()
                    .and_then(|id| self.presence.get(id).copied())
                    .unwrap_or(Presence::Offline),
            },
            // Mattermost names a group by its people, comma-separated.
            "G" => ChannelKind::Group {
                members: channel.display_name.split(", ").count(),
            },
            _ => ChannelKind::Public,
        };
        let mut row = ChannelRow::new(channel.id.clone(), self.sidebar_name(channel), kind);
        if channel.kind == "D"
            && let Some(user_id) = &channel.dm_user_id
        {
            row = row.person(user_id.clone());
            // The freshest copy of the person: a status
            // change arrives as a user update.
            let person = self.users.get(user_id).or(channel.dm_user.as_ref());
            if let Some(status) = person.and_then(crate::custom_status::StatusLine::of) {
                row = row.status(status);
            }
            row.tag =
                person.and_then(|person| crate::profile::AuthorTag::shown(person, self.guest_tags));
            row.deactivated = person.is_some_and(|person| person.delete_at != 0);
            row.position = person
                .map(|person| person.position.trim())
                .filter(|position| !position.is_empty())
                .map(|position| position.to_owned().into());
        }
        if let Some(person) = &channel.dm_user {
            row = row.handle(person.username.clone());
        } else if matches!(row.kind, ChannelKind::Public | ChannelKind::Private) {
            // `~` mentions and links use the URL name.
            row = row.handle(channel.name.clone());
        }
        row.shared = channel.shared;
        row.active_at = channel.active_at;
        row.purpose = Some(channel.purpose.trim())
            .filter(|purpose| !purpose.is_empty())
            .map(|purpose| purpose.to_owned().into());
        if channel.unreads.messages > 0 {
            row = row.unread();
        }
        row.unread_count = usize::try_from(channel.unreads.messages).unwrap_or(0);
        let mentions = usize::try_from(channel.unreads.mentions).unwrap_or(0);
        row = row.mentions(mentions);
        row.wide_mentions = usize::try_from(channel.unreads.wide_mentions).unwrap_or(0);
        row.urgent = mentions > 0 && channel.unreads.urgent_mentions > 0;
        if channel.muted {
            row = row.muted();
        }
        row
    }

    fn channel_row_in(&self, section: &SidebarSection, channel: &SidebarChannel) -> ChannelRow {
        let mut row = self.channel_row(channel);
        if self.unread_section
            && crate::sidebar::CategoryKind::from_server(&section.kind)
                == crate::sidebar::CategoryKind::Favorites
            && (row.unread
                || row.mentions > 0
                || self.kept_unread.as_deref() == Some(row.id.as_ref()))
        {
            row.favorite = true;
        }
        row
    }

    fn server_categories(&self, sections: &[SidebarSection], open: Option<&str>) -> Vec<Category> {
        sections
            .iter()
            .map(|section| {
                let channels = self.sorted(section);
                let shown = if section.kind == "direct_messages" {
                    shown_conversations(&channels, self.dm_limit, open, |channel| {
                        channel
                            .dm_user_id
                            .as_ref()
                            .and_then(|id| self.users.get(id))
                            .is_some_and(|user| user.delete_at != 0)
                    })
                } else {
                    vec![true; channels.len()]
                };
                let rows = channels
                    .into_iter()
                    .zip(shown)
                    .filter_map(|(channel, shown)| shown.then_some(channel))
                    .map(|channel| self.channel_row(channel))
                    .collect();
                let mut category =
                    Category::new(section.id.clone(), section.display_name.clone(), rows);
                category.collapsed = section.collapsed;
                category.kind = crate::sidebar::CategoryKind::from_server(&section.kind);
                category.sorting = crate::sidebar::Sorting::from_server(effective_sorting(section));
                category.muted = section.muted;
                category
            })
            .collect()
    }
}

/// Takes the unread rows, and `kept`, out of `categories` into an Unreads
/// category, most recently active first (#966); `None` when there are none.
/// A favorite keeps its star there. A channel filed under two categories
/// leaves both and shows once.
pub(crate) fn unreads_section(categories: &mut [Category], kept: Option<&str>) -> Option<Category> {
    let mut rows = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for category in categories.iter_mut() {
        let favorites = category.kind == crate::sidebar::CategoryKind::Favorites;
        let (unread, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut category.rows)
            .into_iter()
            .partition(|row| row.unread || row.mentions > 0 || kept == Some(row.id.as_ref()));
        category.rows = rest;
        rows.extend(
            unread
                .into_iter()
                .map(|mut row| {
                    row.favorite = favorites;
                    row
                })
                .filter(|row| seen.insert(row.id.clone())),
        );
    }
    if rows.is_empty() {
        return None;
    }
    rows.sort_by_key(|row| std::cmp::Reverse(row.active_at));
    let mut unreads = Category::new(UNREADS_ID, crate::t!("sidebar-unreads"), rows);
    unreads.kind = crate::sidebar::CategoryKind::Unreads;
    Some(unreads)
}

/// The Unreads section's id; no server category has it.
const UNREADS_ID: &str = "matty-unreads";

/// How many direct and group messages the sidebar shows when the user has
/// not chosen, as in the web app.
const DM_LIMIT: usize = 40;

/// The user's "Number of direct messages to show": a number, with the web
/// app's "All" stored as a large one; `None` while they never chose.
fn dm_limit(preferences: &[matty_api::models::Preference]) -> Option<usize> {
    preferences
        .iter()
        .find(|p| p.category == "sidebar_settings" && p.name == "limit_visible_dms_gms")
        .and_then(|p| p.value.trim().parse().ok())
        .filter(|limit| *limit > 0)
}

/// Which of a Direct messages category's conversations show (#619), in
/// its order: the `limit` most recent, and any older one that is unread or
/// open, as the web app does.
fn shown_conversations(
    channels: &[&SidebarChannel],
    limit: usize,
    open: Option<&str>,
    deactivated: impl Fn(&SidebarChannel) -> bool,
) -> Vec<bool> {
    // A deactivated person's conversation shows only while unread or
    // open, as in Mattermost (#1000).
    let mut recent: Vec<usize> = (0..channels.len())
        .filter(|&index| !deactivated(channels[index]))
        .collect();
    recent.sort_by_key(|&index| std::cmp::Reverse(channels[index].active_at));
    let mut shown = vec![false; channels.len()];
    for index in recent.into_iter().take(limit) {
        shown[index] = true;
    }
    for (index, channel) in channels.iter().enumerate() {
        if channel.unreads.messages > 0
            || channel.unreads.mentions > 0
            || open == Some(channel.id.as_str())
        {
            shown[index] = true;
        }
    }
    shown
}

pub fn presence(status: &str) -> Presence {
    match status {
        "online" => Presence::Online,
        "away" => Presence::Away,
        "dnd" => Presence::Dnd,
        "ooo" => Presence::OutOfOffice,
        _ => Presence::Offline,
    }
}

/// What sign-in does about a status the user set themselves, as the
/// official client's "Your status is set to Away" prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResetStatus {
    /// The user said always: go back to online without asking.
    Online,
    /// Ask whether to go back to online.
    Ask(Presence),
}

/// The sign-in choice for `manual`, the status the user set themselves
/// if any, given their `auto_reset` answer.
fn reset_choice(manual: Option<Presence>, auto_reset: Option<bool>) -> Option<ResetStatus> {
    let manual = manual?;
    match auto_reset {
        Some(true) => Some(ResetStatus::Online),
        Some(false) => None,
        None => Some(ResetStatus::Ask(manual)),
    }
}

/// The status string sync sends for `presence`.
pub fn status(presence: Presence) -> &'static str {
    match presence {
        Presence::Online => "online",
        Presence::Away => "away",
        Presence::Dnd => "dnd",
        Presence::Offline => "offline",
        Presence::OutOfOffice => "ooo",
    }
}

/// Reconnect attempts that read as a blip; after them the banner says the
/// app is offline and offers Retry now (#162). The backoff waits about
/// 1, 2 and 4 seconds before these, so a dropped Wi-Fi shows as offline
/// within ten seconds.
const OFFLINE_AFTER: u32 = 3;

fn connection_state(state: &matty_api::ws::ConnectionState) -> ConnectionState {
    use matty_api::ws::ConnectionState as Ws;
    match state {
        Ws::Connecting | Ws::Connected { .. } => ConnectionState::Online,
        Ws::Reconnecting { attempt, .. } if *attempt > OFFLINE_AFTER => ConnectionState::Offline,
        Ws::Reconnecting { attempt, .. } => ConnectionState::Reconnecting { attempt: *attempt },
        Ws::Unauthorized | Ws::Stopped => ConnectionState::Offline,
    }
}

/// Checks `url` and reads how its server lets people sign in: `system/ping`
/// first, then the client config. A server older than Matty supports is
/// refused here, before anyone signs in.
pub async fn check_server(
    url: String,
) -> Result<(ServerCapabilities, Option<Arc<gpui_kit::Image>>), String> {
    let address = url.clone();
    let answer = matty_sync::io::run(async move {
        let client = Client::new(&url).map_err(ProbeError::Ping)?;
        let capabilities = client.probe().await?;
        // The sign-in page shows the brand image; without one the server
        // answers 404 and the page keeps its welcome.
        let brand = match capabilities.custom_brand {
            Some(_) => match client
                .get_bytes_query("brand/image", &[("t", "0".to_owned())], None)
                .await
            {
                Ok(matty_api::Fetched::Fresh {
                    bytes,
                    content_type,
                    ..
                }) => image_format(&bytes, content_type.as_deref().unwrap_or_default())
                    .map(|format| Arc::new(gpui_kit::Image::from_bytes(format, bytes))),
                _ => None,
            },
            None => None,
        };
        Ok((capabilities, brand))
    });
    match answer.recv().await {
        Ok(Ok((capabilities, brand))) => supported(capabilities).map(|caps| (caps, brand)),
        Ok(Err(error)) => Err(probe_error(&address, &error)),
        Err(_) => Err(STOPPED.into()),
    }
}

/// `capabilities` if the server is at or above Matty's version floor
/// (PLAN §6.3), otherwise the sentence naming both versions.
fn supported(capabilities: ServerCapabilities) -> Result<ServerCapabilities, String> {
    match capabilities.minimum_supported() {
        Ok(()) => Ok(capabilities),
        Err(old) => Err(old.to_string()),
    }
}

/// A signed-in session, ready to hand to sync.
pub struct Session {
    pub client: Client,
    pub user: User,
}

/// Signs in to `url` with a login id and password, an MFA code once the
/// server asked for one, and `ldap_only` for AD/LDAP. `device_id` stays
/// empty: the server only takes a push-notification device there
/// (PLAN §6.3).
pub async fn sign_in(url: String, sign_in: PasswordSignIn) -> Result<Session, SignInFailure> {
    let address = url.clone();
    let with = if sign_in.ldap_only {
        SignInWith::Ldap
    } else {
        SignInWith::Password
    };
    let answer = matty_sync::io::run(async move {
        let credentials = matty_api::Credentials {
            login_id: sign_in.login_id,
            password: sign_in.password,
            mfa_token: sign_in.mfa_token,
            ldap_only: sign_in.ldap_only,
            ..Default::default()
        };
        Client::new(&url)?.login(&credentials).await
    });
    match answer.recv().await {
        Ok(Ok(signed_in)) => Ok(Session {
            client: signed_in.client,
            user: signed_in.user,
        }),
        Ok(Err(error)) => Err(sign_in_error(&address, with, &error)),
        Err(_) => Err(SignInFailure::Message(STOPPED.into())),
    }
}

/// Signs in with a personal access token.
pub async fn sign_in_with_token(url: String, token: String) -> Result<Session, SignInFailure> {
    let address = url.clone();
    let answer =
        matty_sync::io::run(
            async move { Client::new(&url)?.login_personal_access_token(&token).await },
        );
    match answer.recv().await {
        Ok(Ok(signed_in)) => Ok(Session {
            client: signed_in.client,
            user: signed_in.user,
        }),
        Ok(Err(error)) => Err(sign_in_error(&address, SignInWith::Token, &error)),
        Err(_) => Err(SignInFailure::Message(STOPPED.into())),
    }
}

/// Finishes browser SSO with the `server_token` from the `mattermost://`
/// hand-off (PLAN §6.6, #75).
pub async fn sign_in_with_desktop_token(
    url: String,
    server_token: String,
) -> Result<Session, SignInFailure> {
    let address = url.clone();
    let answer = matty_sync::io::run(async move {
        Client::new(&url)?
            .login_desktop_token(&server_token, "")
            .await
    });
    match answer.recv().await {
        Ok(Ok(signed_in)) => Ok(Session {
            client: signed_in.client,
            user: signed_in.user,
        }),
        Ok(Err(error)) => Err(sign_in_error(&address, SignInWith::Browser, &error)),
        Err(_) => Err(SignInFailure::Message(STOPPED.into())),
    }
}

/// A team's followed threads and their cached root posts, as sync sent
/// them, then whether more are on the server and whether the last page of
/// them failed (#122).
type ThreadList = (
    Arc<[matty_sync::ThreadSummary]>,
    Arc<[matty_api::models::Post]>,
    bool,
    bool,
);

const STOPPED: &str = "Matty could not start its network thread. Quit and open it again.";

/// What the sign-in card offers for the server at `server`.
pub fn methods(
    capabilities: &ServerCapabilities,
    server: &str,
    brand_image: Option<Arc<gpui_kit::Image>>,
) -> SignInMethods {
    let sso = &capabilities.sso;
    let providers = [
        (sso.gitlab, SsoProvider::GitLab),
        (sso.google, SsoProvider::Google),
        (sso.office365, SsoProvider::Office365),
        (sso.openid, SsoProvider::OpenId),
        (sso.saml, SsoProvider::Saml),
    ];
    let password = capabilities.email_login || capabilities.username_login;
    let forgot_password = capabilities
        .forgot_password
        .as_ref()
        .filter(|_| password)
        .map(|link| {
            if link.is_empty() {
                format!("{}/reset_password", server.trim_end_matches('/')).into()
            } else {
                link.clone().into()
            }
        });
    let sign_up = capabilities
        .open_sign_up
        .then(|| format!("{}/signup_user_complete", server.trim_end_matches('/')).into());
    SignInMethods {
        password,
        forgot_password,
        sign_up,
        ldap: capabilities.ldap,
        sso: providers
            .into_iter()
            .filter_map(|(on, provider)| on.then_some(provider))
            .collect(),
        brand: capabilities
            .custom_brand
            .as_ref()
            .map(|brand| crate::login::Brand {
                image: brand_image.map(crate::login::BrandImage),
                text: brand.text.clone().map(Into::into),
            }),
        title: capabilities.sign_in_title.clone().map(Into::into),
        sso_names: [
            (SsoProvider::GitLab, &sso.gitlab_name),
            (SsoProvider::OpenId, &sso.openid_name),
            (SsoProvider::Saml, &sso.saml_name),
        ]
        .into_iter()
        .filter_map(|(provider, name)| Some((provider, name.clone()?.into())))
        .collect(),
    }
}

/// The account to remember after `user` signs in to `server`.
/// The search terms for the user's recent mentions: `@username`, the first
/// name and keywords, leaving out `@channel`, `@all` and `@here` as the
/// webapp does.
/// The words of a search that its results highlight, as Mattermost
/// highlights them: plain words and `prefix*` words, and quoted phrases;
/// not `from:`, `in:` and the dates, excluded `-words`, or the `@names`
/// and `#hashtags` that show as links anyway.
fn search_marks(terms: &str) -> Vec<String> {
    let mut marks = Vec::new();
    let mut rest = terms.trim_start();
    while !rest.is_empty() {
        let (token, quoted) = match rest.strip_prefix('"') {
            Some(after) => {
                let end = after.find('"').unwrap_or(after.len());
                rest = after.get(end + 1..).unwrap_or("");
                (&after[..end], true)
            }
            None => {
                let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                let token = &rest[..end];
                rest = &rest[end..];
                (token, false)
            }
        };
        rest = rest.trim_start();
        let token = token.trim();
        let filter = ["from:", "in:", "on:", "before:", "after:", "-"];
        let skip = token.is_empty()
            || (!quoted
                && (filter.iter().any(|prefix| token.starts_with(prefix))
                    || token.starts_with(['@', '#', '~'])));
        if !skip {
            marks.push(token.to_owned());
        }
    }
    marks
}

fn mention_terms(keys: &matty_notify::MentionKeys) -> String {
    std::iter::once(format!("@{}", keys.username))
        .chain(keys.first_name.clone())
        .chain(keys.keywords.iter().cloned())
        .chain(keys.groups.iter().map(|group| format!("@{group}")))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn saved_account(server: &str, user: &User) -> SavedAccount {
    let display_name = crate::transcript::display_name(user);
    SavedAccount {
        server: server.to_string(),
        user_id: user.id.clone(),
        username: user.username.clone(),
        display_name,
        ..SavedAccount::default()
    }
}

/// Where `account`'s database lives: one file per server and user.
/// Where `account`'s media cache lives, if the system has a cache folder.
pub fn media_dir(account: &SavedAccount) -> Option<PathBuf> {
    matty_sync::media_dir_for_key(&account.data_key())
}

pub fn database_path(account: &SavedAccount) -> PathBuf {
    matty_sync::database_path_for_key(&account.data_key()).unwrap_or_else(|| {
        // The browser has no temporary folder; this path only names
        // the database, which is kept in memory there.
        #[cfg(target_family = "wasm")]
        let dir = PathBuf::new();
        #[cfg(not(target_family = "wasm"))]
        let dir = std::env::temp_dir();
        dir.join(format!("matty-{}.sqlite", account.user_id))
    })
}

/// The sentence for a server check that stopped at `error`, naming
/// `url`'s host where that helps.
fn probe_error(url: &str, error: &ProbeError) -> String {
    match error {
        ProbeError::Ping(error) | ProbeError::Config(error) if having_trouble(error) => {
            crate::t!("login-server-trouble", server = url_host(url)).to_string()
        }
        ProbeError::Ping(ApiError::Server { .. } | ApiError::Decode(_)) => format!(
            "{} answered, but it is not a Mattermost server. Check the address.",
            url_host(url)
        ),
        ProbeError::Ping(error) => server_error(url, error),
        ProbeError::Unhealthy(_) => format!(
            "The Mattermost server at {} says it is not working right now. Try again later or ask its administrator.",
            url_host(url)
        ),
        ProbeError::Config(ApiError::Server { .. } | ApiError::Decode(_)) => format!(
            "The Mattermost server at {} did not share its sign-in settings. Try again or ask its administrator.",
            url_host(url)
        ),
        ProbeError::Config(error) => server_error(url, error),
    }
}

/// Whether the server answered but failed on its side. 501 is a feature
/// that is off, which has words of its own.
fn having_trouble(error: &ApiError) -> bool {
    matches!(error, ApiError::Server { status, .. } if *status >= 500 && *status != 501)
}

/// `chat.example.com` from `https://chat.example.com/sub`.
pub(crate) fn url_host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

/// The server address a redirect points at: its `Location` without the
/// API path Matty asked for.
fn redirect_target(location: &str) -> &str {
    let base = location
        .find("/api/v4")
        .map_or(location, |at| &location[..at]);
    base.trim_end_matches('/')
}

/// The sentence for a request that never got a Mattermost answer.
fn server_error(url: &str, error: &ApiError) -> String {
    match error {
        // Already one sentence for a person, naming what is wrong with the
        // certificate (`matty_api::error::describe_tls`).
        ApiError::Tls(text) => text.clone(),
        ApiError::Timeout => format!(
            "{} did not answer in time. Check the address and try again.",
            url_host(url)
        ),
        ApiError::Redirected { location } if location.contains("://") => format!(
            "That address sends Matty to {}. Enter that address instead.",
            redirect_target(location)
        ),
        ApiError::InvalidUrl(_) => "That does not look like a server address.".into(),
        _ => format!(
            "Can't reach {}. Check the address and your connection.",
            url_host(url)
        ),
    }
}

/// What was sent to sign in, which is what a 401 is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SignInWith {
    Password,
    Ldap,
    Token,
    Browser,
}

/// Whether a 401's error id is about the name or password, not one such as
/// guest accounts being off.
fn wrong_credentials(id: &str) -> bool {
    id.contains("invalid_credentials")
        || id.contains("check_user_password")
        || id.contains("invalid_password")
        || id.contains("do_login")
}

/// Why signing in to `url` failed, and which field to fix, if any.
fn sign_in_error(url: &str, with: SignInWith, error: &ApiError) -> SignInFailure {
    let message: String = match (error, error.id()) {
        (ApiError::MfaRequired, _) => return SignInFailure::MfaRequired,
        (
            _,
            Some(
                "api.user.check_user_login_attempts.too_many.app_error"
                | "api.user.check_user_login_attempts.too_many_ldap.app_error",
            ),
        ) => "This account is locked after too many failed attempts. Reset your password or ask your server's administrator to unlock it.".into(),
        (_, Some("api.user.login.inactive.app_error")) => {
            "This account is deactivated. Ask your server's administrator to reactivate it.".into()
        }
        (_, Some("api.user.login.not_verified.app_error")) => {
            "Verify your email address first, with the link the server sent you.".into()
        }
        (ApiError::Server { status: 401, .. }, id)
            if !matches!(with, SignInWith::Password | SignInWith::Ldap)
                || id.is_none_or(wrong_credentials) =>
        {
            return match with {
                SignInWith::Password => {
                    SignInFailure::WrongPassword(crate::t!("login-wrong-password"))
                }
                SignInWith::Ldap => {
                    SignInFailure::WrongPassword(crate::t!("login-wrong-password-ldap"))
                }
                SignInWith::Token => SignInFailure::BadToken(crate::t!("login-token-refused")),
                SignInWith::Browser => SignInFailure::Message(crate::t!("login-browser-refused")),
            };
        }
        (error, _) if having_trouble(error) => {
            crate::t!("login-server-trouble", server = url_host(url)).to_string()
        }
        // A Mattermost error says it in its own words, also with a 403.
        (ApiError::Server { message, .. }, Some(_)) if !message.is_empty() => message.clone(),
        (ApiError::RateLimited, _) => {
            "Too many tries in a row. Wait a moment and try again.".into()
        }
        (ApiError::Network(_) | ApiError::Timeout, _) => {
            crate::t!("login-unreachable", server = url_host(url)).to_string()
        }
        (ApiError::Server { .. }, None) => {
            crate::t!("login-refused", server = url_host(url)).to_string()
        }
        (error, _) => error.user_reason(),
    };
    SignInFailure::Message(message.into())
}

/// The sorting a category's channels follow. The server's default (an
/// empty `sorting`) reads as the web app reads it: newest first for direct
/// messages, A to Z for every other category.
fn effective_sorting(section: &SidebarSection) -> &str {
    match section.sorting.as_str() {
        "" if section.kind == "direct_messages" => "recent",
        "" => "alpha",
        sorting => sorting,
    }
}

/// An archived channel's row, to open it and read from Browse or search.
fn archived_row(channel: &Channel) -> ChannelRow {
    let kind = if channel.kind == "P" {
        ChannelKind::Private
    } else {
        ChannelKind::Public
    };
    ChannelRow::new(channel.id.clone(), channel.display_name.clone(), kind)
        .handle(channel.name.clone())
}

/// The usernames `text` @mentions, lowercase, in order: a username's
/// letters, digits, `.`, `_` and `-`, so "@ada's" and "@ada/@grace" find
/// their names, without a sentence's closing full stop.
fn mention_names(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find('@') {
        let after = &rest[at + 1..];
        let end = after
            .find(|c: char| !(c.is_alphanumeric() || matches!(c, '.' | '_' | '-')))
            .unwrap_or(after.len());
        let name = after[..end]
            .trim_end_matches(['.', '_', '-'])
            .to_lowercase();
        // An email address's @ follows a letter: not a mention.
        let starts_word = rest[..at]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        if starts_word && !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
        rest = &after[end..];
    }
    names
}

#[cfg(test)]
pub(crate) mod tests {
    #[test]
    fn mention_names_finds_usernames_in_text() {
        assert_eq!(
            super::mention_names("@ada's draft, cc @grace.hopper/@ken-t. Mail a@b.c"),
            ["ada", "grace.hopper", "ken-t"]
        );
    }

    use super::*;

    #[test]
    fn a_status_set_by_hand_asks_once_unless_the_user_chose() {
        assert_eq!(
            reset_choice(Some(Presence::Away), None),
            Some(ResetStatus::Ask(Presence::Away))
        );
        assert_eq!(
            reset_choice(Some(Presence::Dnd), Some(true)),
            Some(ResetStatus::Online)
        );
        assert_eq!(reset_choice(Some(Presence::Offline), Some(false)), None);
        assert_eq!(reset_choice(None, None), None);
    }
    use matty_api::models::Status;
    use matty_sync::{SidebarChannel, Unreads};

    #[test]
    fn a_notification_previews_plain_text() {
        assert_eq!(
            notification_preview(
                "**Done** and live :tada:\n\nsee [the PR](https://x.test/1)",
                0
            ),
            "Done and live 🎉\nsee the PR"
        );
        assert_eq!(notification_preview("", 1), "Sent a file");
        assert_eq!(notification_preview("", 3), "Sent 3 files");
        assert_eq!(notification_preview("", 0), "");
    }

    /// #755: an SVG reads as one from its bytes, whatever the server says,
    /// and only the file itself shows it.
    #[test]
    fn svg_files_are_images_from_the_file_itself() {
        use gpui_kit::ImageFormat;
        let svg = br#"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg"/>"#;
        assert_eq!(
            image_format(svg, "application/octet-stream"),
            Some(ImageFormat::Svg)
        );
        assert_eq!(
            image_format(b"<svg width='1'/>", ""),
            Some(ImageFormat::Svg)
        );
        assert_eq!(image_format(b"<html><body/></html>", "text/html"), None);
        assert_eq!(tile_size("logo.svg"), ImageSize::Original);
        assert_eq!(thumbnail_size("logo.SVG"), ImageSize::Original);
        assert_eq!(thumbnail_size("shot.png"), ImageSize::Thumbnail);
    }

    pub(crate) fn channel(id: &str, kind: &str, messages: i64, mentions: i64) -> SidebarChannel {
        SidebarChannel {
            id: id.into(),
            kind: kind.into(),
            name: id.into(),
            display_name: id.into(),
            dm_user_id: (kind == "D").then(|| format!("{id}-user")),
            dm_user: None,
            unreads: Unreads {
                messages,
                mentions,
                ..Unreads::default()
            },
            muted: false,
            last_post_at: 0,
            active_at: 0,
            last_viewed_at: 0,
            shared: false,
            purpose: String::new(),
        }
    }

    pub(crate) fn section(id: &str, channels: Vec<SidebarChannel>) -> SidebarSection {
        SidebarSection {
            id: id.into(),
            kind: "custom".into(),
            display_name: id.to_uppercase(),
            // Kept in the order given; the server default sorts A to Z.
            sorting: "manual".into(),
            collapsed: false,
            muted: false,
            channels,
        }
    }

    #[test]
    fn deactivated_people_drop_out_unless_unread_or_open() {
        let gone = SidebarChannel {
            active_at: 9,
            ..channel("gone", "D", 0, 0)
        };
        let here = SidebarChannel {
            active_at: 1,
            ..channel("here", "D", 0, 0)
        };
        let both = [&gone, &here];
        let is_gone = |channel: &SidebarChannel| channel.id == "gone";
        assert_eq!(
            shown_conversations(&both, 20, None, is_gone),
            vec![false, true]
        );
        assert_eq!(
            shown_conversations(&both, 20, Some("gone"), is_gone),
            vec![true, true]
        );
        let unread = SidebarChannel {
            unreads: Unreads {
                messages: 1,
                ..Default::default()
            },
            ..gone.clone()
        };
        assert_eq!(
            shown_conversations(&[&unread, &here], 20, None, is_gone),
            vec![true, true]
        );
    }

    #[test]
    fn direct_messages_show_the_most_recent_plus_unread_and_open() {
        let dms: Vec<SidebarChannel> = (0..30)
            .map(|at| SidebarChannel {
                active_at: at,
                ..channel(&format!("d{at}"), "D", 0, 0)
            })
            .collect();
        let shown = |dms: &[SidebarChannel], limit, open| {
            dms.iter()
                .zip(shown_conversations(
                    &dms.iter().collect::<Vec<_>>(),
                    limit,
                    open,
                    |_| false,
                ))
                .filter(|(_, shown)| *shown)
                .map(|(dm, _)| dm.id.clone())
                .collect::<Vec<_>>()
        };
        // The 20 newest, in the category's own order.
        let newest: Vec<String> = (10..30).map(|at| format!("d{at}")).collect();
        assert_eq!(shown(&dms, 20, None), newest);
        // An old unread one and the open one show as well.
        let mut with_unread = dms.clone();
        with_unread[2].unreads.messages = 1;
        let mut expected = vec!["d2".to_owned(), "d5".to_owned()];
        expected.extend(newest.iter().cloned());
        assert_eq!(shown(&with_unread, 20, Some("d5")), expected);
        assert_eq!(shown(&dms, 10_000, None).len(), 30);
    }

    #[test]
    fn invites_report_what_went_out_and_why_the_rest_did_not() {
        let mut live = live();
        let outcome = |email: &str, error: Option<&str>| matty_api::InviteOutcome {
            email: email.into(),
            error: error.map(|message| matty_api::InviteError {
                id: "api.team.invite_members.already.app_error".into(),
                message: message.into(),
            }),
            ..Default::default()
        };
        let update = live.apply(&ChangeSet::Invites {
            team_id: "t1".into(),
            outcomes: std::sync::Arc::from(vec![
                outcome("ada@example.com", None),
                outcome(
                    "sam@example.com",
                    Some("This person is already a team member."),
                ),
                matty_api::InviteOutcome {
                    user_id: "nobody-known".into(),
                    error: Some(matty_api::InviteError {
                        id: "app.team.join_user_to_team.max_accounts.app_error".into(),
                        message: String::new(),
                    }),
                    ..Default::default()
                },
            ]),
        });
        assert_eq!(
            update.invites,
            vec![InviteReport {
                sent: 1,
                failed: vec![
                    (
                        "sam@example.com".into(),
                        "This person is already a team member.".into()
                    ),
                    (
                        crate::t!("invite-someone"),
                        "app.team.join_user_to_team.max_accounts.app_error".into()
                    ),
                ],
            }]
        );
    }

    #[test]
    fn a_required_mfa_setup_is_not_offline() {
        let mut live = live();
        let update = live.apply(&ChangeSet::Connection(Connection::MfaRequired));
        assert!(update.mfa_required);
        assert_eq!(update.connection, None, "no offline banner");
        assert!(!update.expired);
    }

    #[test]
    fn a_guest_gets_no_create_browse_or_invite_once_its_roles_are_known() {
        use crate::teams::TeamRights;
        let mut live = live();
        let everything = TeamRights::default();
        // Nothing known yet: everything shows, as before.
        assert_eq!(live.team_rights("t"), everything);
        live.apply(&ChangeSet::Users(Arc::from(vec![User {
            id: "me".into(),
            roles: "system_guest".into(),
            ..User::default()
        }])));
        live.apply(&ChangeSet::TeamMembers(Arc::from(vec![
            matty_api::models::TeamMember {
                team_id: "t".into(),
                user_id: "me".into(),
                scheme_guest: true,
                ..Default::default()
            },
        ])));
        assert_eq!(live.team_rights("t"), everything, "roles not loaded yet");
        let role = |name: &str, permissions: &[&str]| matty_api::models::Role {
            name: name.into(),
            permissions: permissions.iter().map(|p| p.to_string()).collect(),
        };
        live.apply(&ChangeSet::Roles(Arc::from(vec![
            role("team_guest", &["view_team"]),
            role("system_guest", &["create_direct_channel"]),
            role(
                "team_user",
                &[
                    "create_public_channel",
                    "join_public_channels",
                    "add_user_to_team",
                ],
            ),
        ])));
        assert_eq!(
            live.team_rights("t"),
            TeamRights {
                invite: false,
                create_public: false,
                create_private: false,
                browse: false,
            }
        );
        // A member with team_user gets what that role grants.
        live.apply(&ChangeSet::Users(Arc::from(vec![User {
            id: "me".into(),
            roles: "system_user".into(),
            ..User::default()
        }])));
        live.apply(&ChangeSet::Roles(Arc::from(vec![role("system_user", &[])])));
        live.apply(&ChangeSet::TeamMembers(Arc::from(vec![
            matty_api::models::TeamMember {
                team_id: "t".into(),
                user_id: "me".into(),
                ..Default::default()
            },
        ])));
        assert_eq!(
            live.team_rights("t"),
            TeamRights {
                invite: true,
                create_public: true,
                create_private: false,
                browse: true,
            }
        );
    }

    #[test]
    fn guests_can_be_invited_to_the_teams_channels_once_each() {
        let mut live = live();
        let _ = live.apply(&ChangeSet::Sidebar {
            team_id: "t".into(),
            sections: Arc::from([
                section("favorites", vec![channel("b", "P", 0, 0)]),
                section(
                    "channels",
                    vec![
                        channel("b", "P", 0, 0),
                        channel("a", "O", 0, 0),
                        channel("d", "D", 0, 0),
                        channel("g", "G", 0, 0),
                    ],
                ),
            ]),
        });
        let channels = live.team_channels("t");
        let names: Vec<_> = channels
            .iter()
            .map(|c| (c.id.as_ref(), c.private))
            .collect();
        assert_eq!(names, [("a", false), ("b", true)]);
        assert!(live.team_channels("other").is_empty());
    }

    #[test]
    fn join_and_leave_messages_follow_the_server_until_the_account_chooses() {
        let mut live = live();
        live.join_leave_default = false;
        live.settle_join_leave(&mut Update::default());
        assert!(!live.join_leave);
        live.join_leave_chosen = Some(true);
        live.settle_join_leave(&mut Update::default());
        assert!(live.join_leave);
        live.join_leave_default = true;
        live.join_leave_chosen = Some(false);
        live.settle_join_leave(&mut Update::default());
        assert!(!live.join_leave);
    }

    #[test]
    fn the_dm_limit_comes_from_sidebar_settings() {
        let pref = |value: &str| matty_api::models::Preference {
            category: "sidebar_settings".into(),
            name: "limit_visible_dms_gms".into(),
            value: value.into(),
            ..Default::default()
        };
        assert_eq!(dm_limit(&[]), None);
        assert_eq!(dm_limit(&[pref("40")]), Some(40));
        assert_eq!(dm_limit(&[pref("10000")]), Some(10_000));
        assert_eq!(dm_limit(&[pref("lots")]), None);
        assert_eq!(dm_limit(&[pref("0")]), None);
    }

    pub(crate) fn team(id: &str) -> TeamWithUnreads {
        TeamWithUnreads {
            id: id.into(),
            name: id.into(),
            display_name: format!("Team {id}"),
            has_unreads: false,
            mentions: 0,
            icon: 0,
            wide_mentions: 0,
            group_constrained: false,
        }
    }

    pub(super) fn live() -> Live {
        let dir = tempfile::tempdir().unwrap();
        let account = SavedAccount {
            server: "http://localhost".into(),
            user_id: "me".into(),
            username: "me".into(),
            display_name: "Me".into(),
            ..SavedAccount::default()
        };
        let live = Live::start(dir.path().join("account.sqlite"), &account)
            .unwrap()
            .0;
        // The engine may still be opening the file; let the folder outlive it.
        std::mem::forget(dir);
        live
    }

    fn capabilities(version: &str) -> ServerCapabilities {
        let config = HashMap::from([("Version".to_string(), serde_json::json!(version))]);
        ServerCapabilities::from_old_format(&config, &HashMap::new()).unwrap()
    }

    #[test]
    fn a_conversation_with_nobody_in_a_shared_team_is_closed_to_posting() {
        let mut live = live();
        let config = HashMap::from([
            ("Version".to_string(), serde_json::json!("10.5.0")),
            (
                "RestrictDirectMessage".to_string(),
                serde_json::json!("team"),
            ),
        ]);
        let capabilities = ServerCapabilities::from_old_format(&config, &HashMap::new()).unwrap();
        live.apply(&ChangeSet::Config(Arc::new(capabilities)));
        live.open(ChannelRow::new(
            "dm",
            "Ada Lovelace",
            ChannelKind::Direct {
                presence: Presence::Offline,
            },
        ));
        assert!(
            !live.details(0).rights.no_shared_team,
            "unknown until asked"
        );
        let common = |team_ids: Vec<String>| ChangeSet::CommonTeams {
            channel_id: "dm".into(),
            team_ids: Arc::from(team_ids),
        };
        live.apply(&common(Vec::new()));
        assert!(live.details(0).rights.no_shared_team);
        live.apply(&common(vec!["t1".into()]));
        assert!(!live.details(0).rights.no_shared_team);
    }

    #[test]
    fn a_server_below_the_floor_is_refused_naming_both_versions() {
        let error = supported(capabilities("9.3.2")).unwrap_err();
        let minimum = matty_api::capabilities::MINIMUM_VERSION.to_string();
        assert!(error.contains("9.3.2"), "{error}");
        assert!(error.contains(&minimum), "{error}");
        assert!(supported(capabilities(&minimum)).is_ok());
        assert!(supported(capabilities("11.0.1")).is_ok());
    }

    #[test]
    fn certificate_errors_keep_their_own_words() {
        let text =
            "The server's certificate has expired. Ask the server's administrator to renew it.";
        assert_eq!(
            probe_error(
                "https://chat.example.com",
                &ProbeError::Ping(ApiError::Tls(text.into()))
            ),
            text
        );
        assert_eq!(
            sign_in_error(
                "https://chat.example.com",
                SignInWith::Password,
                &ApiError::Tls(text.into())
            ),
            SignInFailure::Message(text.into())
        );
    }

    #[test]
    fn server_check_errors_say_what_went_wrong() {
        let url = "https://chat.example.com";
        let say = |error: ProbeError| probe_error(url, &error);
        assert_eq!(
            say(ProbeError::Ping(ApiError::Network("dns error".into()))),
            "Can't reach chat.example.com. Check the address and your connection."
        );
        assert!(
            say(ProbeError::Ping(ApiError::Timeout)).starts_with("chat.example.com did not answer")
        );
        // A redirect names the server it points at, not the API path.
        assert_eq!(
            say(ProbeError::Ping(ApiError::Redirected {
                location: "https://mm.example.org/api/v4/system/ping".into()
            })),
            "That address sends Matty to https://mm.example.org. Enter that address instead."
        );
        for not_mattermost in [ApiError::Decode("expected value".into()), refused(404, "")] {
            assert_eq!(
                say(ProbeError::Ping(not_mattermost)),
                "chat.example.com answered, but it is not a Mattermost server. Check the address."
            );
        }
        for trouble in [
            ProbeError::Ping(refused(502, "")),
            ProbeError::Config(refused(503, "")),
        ] {
            assert_eq!(
                say(trouble),
                "chat.example.com is having trouble right now. Try again in a minute."
            );
        }
        assert!(say(ProbeError::Unhealthy("UNHEALTHY".into())).contains("not working right now"));
        assert!(
            say(ProbeError::Config(ApiError::Decode("x".into())))
                .contains("did not share its sign-in settings")
        );
        // A config request that could not connect reads like any other.
        assert!(say(ProbeError::Config(ApiError::Timeout)).contains("did not answer in time"));
        assert_eq!(url_host("http://localhost:8065/sub"), "localhost:8065");
    }

    fn refused(status: u16, id: &str) -> ApiError {
        ApiError::Server {
            status,
            id: id.into(),
            message: "Server words.".into(),
            request_id: None,
        }
    }

    #[test]
    fn sign_in_errors_are_specific() {
        let url = "https://chat.example.com";
        assert_eq!(
            sign_in_error(url, SignInWith::Password, &ApiError::MfaRequired),
            SignInFailure::MfaRequired
        );
        // Only a refusal of what was typed is about that field.
        let wrong = refused(401, "api.user.login.invalid_credentials_email_username");
        for (with, failure) in [
            (
                SignInWith::Password,
                SignInFailure::WrongPassword("Wrong email, username or password.".into()),
            ),
            (
                SignInWith::Ldap,
                SignInFailure::WrongPassword("Wrong AD/LDAP username or password.".into()),
            ),
            (
                SignInWith::Token,
                SignInFailure::BadToken(
                    "The server didn't accept that token. Check that you copied all of it and that it is still active."
                        .into(),
                ),
            ),
            (
                SignInWith::Browser,
                SignInFailure::Message(
                    "The server didn't accept the browser sign-in. Try again.".into(),
                ),
            ),
        ] {
            assert_eq!(sign_in_error(url, with, &wrong), failure);
        }
        // A 401 about the account is not a wrong password.
        assert_eq!(
            sign_in_error(
                url,
                SignInWith::Password,
                &refused(401, "api.user.login.guest_accounts.disabled.error")
            ),
            SignInFailure::Message("Server words.".into())
        );
        // Whatever was sent, these are about neither.
        let says = |error: ApiError| {
            let failure = sign_in_error(url, SignInWith::Password, &error);
            assert_eq!(failure, sign_in_error(url, SignInWith::Token, &error));
            match failure {
                SignInFailure::Message(text) => text.to_string(),
                other => panic!("{error:?} is not about a field: {other:?}"),
            }
        };
        let unreachable = "Can't reach chat.example.com. Check your connection and try again.";
        assert_eq!(says(ApiError::Network("dns error".into())), unreachable);
        assert_eq!(says(ApiError::Timeout), unreachable);
        assert_eq!(
            says(refused(502, "")),
            "chat.example.com is having trouble right now. Try again in a minute."
        );
        assert!(says(ApiError::RateLimited).starts_with("Too many tries"));
        assert!(
            says(refused(
                401,
                "api.user.check_user_login_attempts.too_many.app_error"
            ))
            .contains("locked")
        );
        assert!(
            says(refused(
                401,
                "api.user.check_user_login_attempts.too_many_ldap.app_error"
            ))
            .contains("locked")
        );
        assert!(says(refused(401, "api.user.login.inactive.app_error")).contains("deactivated"));
        assert_eq!(says(refused(400, "some.other.error")), "Server words.");
    }

    #[test]
    fn a_profile_edit_renames_the_account() {
        let mut live = live();
        let me = User {
            id: "me".into(),
            username: "ada".into(),
            first_name: "Ada".into(),
            last_name: "Lovelace".into(),
            ..Default::default()
        };
        let other = User {
            id: "bo".into(),
            username: "bo".into(),
            ..Default::default()
        };
        let update = live.apply(&ChangeSet::Users(Arc::from(vec![other.clone()])));
        assert_eq!(update.me, None);
        let update = live.apply(&ChangeSet::Users(Arc::from(vec![me, other])));
        let (name, username) = update.me.unwrap();
        assert_eq!(username, "ada");
        assert!(name.contains("Ada"), "{name}");
        assert_eq!(live.me_user().map(|u| u.username.as_str()), Some("ada"));
    }

    #[test]
    fn channel_mentions_learn_display_names_from_the_sidebar() {
        let mut live = live();
        let named = |name: &str, shown: &str, kind: &str| SidebarChannel {
            name: name.into(),
            display_name: shown.into(),
            ..channel(name, kind, 0, 0)
        };
        live.apply(&ChangeSet::Sidebar {
            team_id: "t1".into(),
            sections: Arc::from(vec![section(
                "c",
                vec![
                    named("town-square", "Town Square", "O"),
                    named("ada", "ada", "D"),
                ],
            )]),
        });
        // A direct message is no channel to mention.
        assert_eq!(
            crate::links::resolve_channels(
                "[~town-square](matty://channel/town-square) [~ada](matty://channel/ada)",
                Some(&live.channel_names),
                &Default::default(),
            ),
            "[~Town Square](matty://channel/town-square) \\~ada"
        );
        let seen = live.channel_names.identity();
        live.apply(&ChangeSet::Sidebar {
            team_id: "t1".into(),
            sections: Arc::from(vec![section(
                "c",
                vec![named("town-square", "Town Square", "O")],
            )]),
        });
        assert_eq!(live.channel_names.identity(), seen, "nothing new to learn");
    }

    #[test]
    fn the_first_team_in_the_users_order_is_shown() {
        let mut live = live();
        let t2 = ChangeSet::Sidebar {
            team_id: "t2".into(),
            sections: Arc::from(vec![section("c", vec![channel("town", "O", 0, 0)])]),
        };
        let t1 = ChangeSet::Sidebar {
            team_id: "t1".into(),
            sections: Arc::from(vec![section("c", vec![channel("general", "O", 3, 1)])]),
        };
        live.apply(&t2);
        live.apply(&t1);
        let update = live.apply(&ChangeSet::Unreads {
            teams: Arc::from(vec![team("t1"), team("t2")]),
        });
        assert_eq!(update.team_name.as_deref(), Some("Team t1"));
        let categories = update.categories.unwrap();
        let row = &categories[0].rows[0];
        assert_eq!(
            (row.id.as_ref(), row.unread, row.mentions),
            ("general", true, 1)
        );
        // Another team's sidebar changing leaves the shown one alone.
        assert_eq!(live.apply(&t2).categories, None);
    }

    #[test]
    fn a_channel_row_keeps_its_url_name_for_tilde_mentions() {
        let mut live = live();
        live.apply(&ChangeSet::Unreads {
            teams: Arc::from(vec![team("t1")]),
        });
        let mut town = channel("c1", "O", 0, 0);
        town.name = "town-square".into();
        town.display_name = "Town Square".into();
        let update = live.apply(&ChangeSet::Sidebar {
            team_id: "t1".into(),
            sections: Arc::from(vec![section("c", vec![town])]),
        });
        let row = &update.categories.unwrap()[0].rows[0];
        assert_eq!(row.name.as_ref(), "Town Square");
        assert_eq!(row.handle.as_deref(), Some("town-square"));
    }

    #[test]
    fn a_dm_row_follows_the_name_format_and_keeps_the_username_to_find_it() {
        use crate::settings::NameFormat;
        let mut live = live();
        live.apply(&ChangeSet::Unreads {
            teams: Arc::from(vec![team("t1")]),
        });
        let mut dm = channel("dm", "D", 0, 0);
        dm.display_name = "ada".into();
        dm.dm_user = Some(User {
            id: "dm-user".into(),
            username: "ada".into(),
            first_name: "Ada".into(),
            last_name: "Lovelace".into(),
            nickname: "Countess".into(),
            ..User::default()
        });
        let update = live.apply(&ChangeSet::Sidebar {
            team_id: "t1".into(),
            sections: Arc::from(vec![section("c", vec![dm])]),
        });
        let row = &update.categories.unwrap()[0].rows[0];
        assert_eq!(row.name.as_ref(), "Countess");
        assert_eq!(row.handle.as_deref(), Some("ada"));
        // A new format renames the sidebar (and so the switcher) at once.
        let update = live.set_names(NameFormat::FullName);
        assert_eq!(
            update.categories.unwrap()[0].rows[0].name.as_ref(),
            "Ada Lovelace"
        );
        let update = live.set_names(NameFormat::Username);
        assert_eq!(update.categories.unwrap()[0].rows[0].name.as_ref(), "ada");
        assert_eq!(live.channel_name("dm").as_deref(), Some("ada"));
    }

    #[test]
    fn an_open_dm_takes_its_persons_new_name() {
        let mut live = live();
        live.apply(&ChangeSet::Unreads {
            teams: Arc::from(vec![team("t1")]),
        });
        let dm = |nickname: &str| {
            let mut dm = channel("dm", "D", 0, 0);
            dm.dm_user = Some(User {
                id: "dm-user".into(),
                username: "ada".into(),
                nickname: nickname.into(),
                ..User::default()
            });
            ChangeSet::Sidebar {
                team_id: "t1".into(),
                sections: Arc::from(vec![section("c", vec![dm])]),
            }
        };
        let update = live.apply(&dm("Countess"));
        let row = update.categories.unwrap()[0].rows[0].clone();
        live.open(row);
        assert_eq!(live.apply(&dm("Countess")).renamed, None);
        assert_eq!(
            live.apply(&dm("Enchantress")).renamed,
            Some("Enchantress".into())
        );
        let update = live.set_names(crate::settings::NameFormat::Username);
        assert_eq!(update.renamed, Some("ada".into()));
    }

    /// #1052: a profile carries when someone was last active only while
    /// they are not online, are not a bot and share it.
    #[test]
    fn last_active_shows_only_when_away_and_shared() {
        let mut live = live();
        let status = |id: &str, status: &str| Status {
            user_id: id.into(),
            status: status.into(),
            last_activity_at: 1_000,
            ..Status::default()
        };
        live.apply(&ChangeSet::Presence(Arc::from(vec![
            status("away", "away"),
            status("online", "online"),
            status("private", "offline"),
            status("bot", "offline"),
        ])));
        let user = |id: &str| User {
            id: id.into(),
            username: id.into(),
            ..User::default()
        };
        let private = User {
            props: [("show_last_active".to_owned(), "false".to_owned())].into(),
            ..user("private")
        };
        let bot = User {
            is_bot: true,
            ..user("bot")
        };
        assert_eq!(
            live.user_profile(&user("away")).last_active,
            std::num::NonZeroI64::new(1_000)
        );
        assert_eq!(live.user_profile(&user("online")).last_active, None);
        assert_eq!(live.user_profile(&private).last_active, None);
        assert_eq!(live.user_profile(&bot).last_active, None);
        assert_eq!(live.user_profile(&user("unknown")).last_active, None);
    }

    #[test]
    fn a_group_is_named_by_the_other_people_in_the_name_format() {
        use crate::settings::NameFormat;
        let mut live = live();
        live.apply(&ChangeSet::Unreads {
            teams: Arc::from(vec![team("t1")]),
        });
        let mut group = channel("gm", "G", 0, 0);
        group.display_name = "me, zed, ada".into();
        let update = live.apply(&ChangeSet::Sidebar {
            team_id: "t1".into(),
            sections: Arc::from(vec![section("c", vec![group])]),
        });
        // People Matty hasn't loaded keep their usernames.
        assert_eq!(
            update.categories.unwrap()[0].rows[0].name.as_ref(),
            "ada, zed"
        );
        let person = |id: &str, username: &str, first: &str| User {
            id: id.into(),
            username: username.into(),
            first_name: first.into(),
            last_name: "Example".into(),
            ..User::default()
        };
        let update = live.apply(&ChangeSet::Users(Arc::from(vec![
            person("u1", "zed", "Ada"),
            person("u2", "ada", "Zoe"),
        ])));
        assert_eq!(
            update.categories.unwrap()[0].rows[0].name.as_ref(),
            "Ada Example, Zoe Example"
        );
        let update = live.set_names(NameFormat::Username);
        assert_eq!(
            update.categories.unwrap()[0].rows[0].name.as_ref(),
            "ada, zed"
        );
    }

    #[test]
    fn rows_take_their_kind_and_states_from_the_snapshot() {
        let mut live = live();
        live.apply(&ChangeSet::Unreads {
            teams: Arc::from(vec![team("t1")]),
        });
        let mut muted = channel("quiet", "P", 2, 0);
        muted.muted = true;
        let mut group = channel("gm", "G", 0, 0);
        group.display_name = "ada, alan, grace".into();
        let update = live.apply(&ChangeSet::Sidebar {
            team_id: "t1".into(),
            sections: Arc::from(vec![section(
                "c",
                vec![muted, group, channel("dm", "D", 0, 0)],
            )]),
        });
        let rows = &update.categories.unwrap()[0].rows;
        assert_eq!(rows[0].kind, ChannelKind::Private);
        assert!(rows[0].muted && rows[0].unread);
        assert_eq!(rows[1].kind, ChannelKind::Group { members: 3 });
        assert_eq!(
            rows[2].kind,
            ChannelKind::Direct {
                presence: Presence::Offline
            }
        );

        // A status change redraws the direct message's dot.
        let update = live.apply(&ChangeSet::Presence(Arc::from(vec![Status {
            user_id: "dm-user".into(),
            status: "dnd".into(),
            ..Status::default()
        }])));
        assert_eq!(
            update.categories.unwrap()[0].rows[2].kind,
            ChannelKind::Direct {
                presence: Presence::Dnd
            }
        );

        // The same status again, or someone with no row here, leaves the
        // sidebar alone (#787).
        let update = live.apply(&ChangeSet::Presence(Arc::from(vec![
            Status {
                user_id: "dm-user".into(),
                status: "dnd".into(),
                ..Status::default()
            },
            Status {
                user_id: "stranger".into(),
                status: "online".into(),
                ..Status::default()
            },
        ])));
        assert!(update.categories.is_none());
        assert!(update.profiles.is_none());
    }

    #[test]
    fn categories_sort_as_their_sorting_says_and_name_the_users_own_dm() {
        let live = live();
        let dm = |id: &str, user: &str, username: &str, active_at: i64| SidebarChannel {
            dm_user_id: Some(user.into()),
            dm_user: Some(User {
                id: user.into(),
                username: username.into(),
                ..User::default()
            }),
            display_name: username.into(),
            active_at,
            ..channel(id, "D", 0, 0)
        };
        let dms = vec![
            dm("a", "u-zoe", "zoe", 10),
            dm("b", "me", "me", 30),
            dm("c", "u-ada", "ada", 20),
        ];
        let names = |sorting: &str| {
            let section = SidebarSection {
                kind: "direct_messages".into(),
                sorting: sorting.into(),
                ..section("dms", dms.clone())
            };
            let categories = live.categories(&[section]);
            assert_eq!(
                categories[0].sorting,
                crate::sidebar::Sorting::from_server(if sorting.is_empty() {
                    "recent"
                } else {
                    sorting
                })
            );
            categories[0]
                .rows
                .iter()
                .map(|row| row.name.to_string())
                .collect::<Vec<_>>()
        };
        // Newest activity first, as the web app sorts Direct messages.
        assert_eq!(names("recent"), ["me (you)", "ada", "zoe"]);
        assert_eq!(names("alpha"), ["ada", "me (you)", "zoe"]);
        // Manual keeps the category's own order; the server default is
        // newest first for direct messages, A to Z elsewhere.
        assert_eq!(names("manual"), ["zoe", "me (you)", "ada"]);
        assert_eq!(names(""), ["me (you)", "ada", "zoe"]);
        let channels = SidebarSection {
            kind: "custom".into(),
            sorting: String::new(),
            ..section(
                "social",
                vec![channel("random", "O", 0, 0), channel("music", "O", 0, 0)],
            )
        };
        let rows: Vec<_> = live.categories(&[channels])[0]
            .rows
            .iter()
            .map(|row| row.name.to_string())
            .collect();
        assert_eq!(rows, ["music", "random"]);
    }

    /// Unreads gathers unread channels newest first, keeps the one opened
    /// while unread until another opens, and remembers favorites (#966).
    #[test]
    fn unread_channels_gather_in_unreads() {
        let mut live = live();
        live.unread_section = true;
        let active = |channel: SidebarChannel, active_at: i64| SidebarChannel {
            active_at,
            ..channel
        };
        let favorites = SidebarSection {
            kind: "favorites".into(),
            ..section("fav", vec![active(channel("starred", "O", 1, 0), 10)])
        };
        let channels = section(
            "chan",
            vec![
                active(channel("quiet", "O", 0, 0), 30),
                active(channel("busy", "O", 3, 1), 20),
            ],
        );
        live.sections
            .insert("t1".into(), Arc::from(vec![favorites, channels]));
        live.team = Some("t1".into());
        let ids = |live: &Live| {
            live.sidebar()
                .categories
                .unwrap()
                .iter()
                .map(|category| {
                    category
                        .rows
                        .iter()
                        .map(|row| row.id.to_string())
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&live), [vec!["busy", "starred"], vec![], vec!["quiet"]]);
        let categories = live.sidebar().categories.unwrap();
        assert!(categories[0].rows[1].favorite);

        let row = live.row("busy").expect("busy has a row");
        live.open(row);
        if let Some(sections) = live.sections.get_mut("t1") {
            let mut read: Vec<SidebarSection> = sections.to_vec();
            read[1].channels[1].unreads.messages = 0;
            read[1].channels[1].unreads.mentions = 0;
            *sections = Arc::from(read);
        }
        assert_eq!(
            ids(&live)[0],
            ["busy", "starred"],
            "read but open, it stays"
        );
        let row = live.row("quiet").expect("quiet has a row");
        live.open(row);
        assert_eq!(ids(&live), [vec!["starred"], vec![], vec!["quiet", "busy"]]);
    }

    /// A channel the user filed under two custom categories, which the web
    /// app allows, showed twice in Unreads.
    #[test]
    fn a_channel_in_two_categories_shows_once_in_unreads() {
        let mut live = live();
        live.unread_section = true;
        let filed = || SidebarChannel {
            active_at: 20,
            ..channel("filed", "P", 3, 1)
        };
        live.sections.insert(
            "t1".into(),
            Arc::from(vec![
                section("qa", vec![filed()]),
                section("mine", vec![filed()]),
            ]),
        );
        live.team = Some("t1".into());
        let ids = |live: &Live| {
            live.sidebar()
                .categories
                .unwrap()
                .iter()
                .map(|category| {
                    category
                        .rows
                        .iter()
                        .map(|row| row.id.to_string())
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&live), [vec!["filed"], vec![], vec![]]);
        live.unread_section = false;
        // Without the section, each category keeps its row, as in the web app.
        assert_eq!(ids(&live), [vec!["filed"], vec!["filed"]]);
    }

    /// New message on a direct message past the sidebar's limit opened
    /// nothing: the sidebar hid its row, so there was no row to open
    /// (matty#955).
    #[test]
    fn a_direct_message_past_the_limit_opens_and_shows() {
        let mut live = live();
        live.dm_limit = 1;
        let dm = |id: &str, active_at: i64| SidebarChannel {
            active_at,
            ..channel(id, "D", 0, 0)
        };
        let dms = SidebarSection {
            kind: "direct_messages".into(),
            ..section("dms", vec![dm("new", 20), dm("old", 10)])
        };
        live.sections.insert("t1".into(), Arc::from(vec![dms]));
        live.team = Some("t1".into());
        let shown = |live: &Live| {
            live.sidebar().categories.unwrap()[0]
                .rows
                .iter()
                .map(|row| row.id.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(shown(&live), ["new"]);

        let row = live.row("old").expect("the hidden conversation has a row");
        live.open(row);
        assert_eq!(shown(&live), ["new", "old"]);
    }

    #[test]
    fn a_permalink_uses_the_channels_team() {
        let mut live = live();
        let team = |id: &str, name: &str| TeamWithUnreads {
            id: id.into(),
            name: name.into(),
            display_name: name.into(),
            has_unreads: false,
            mentions: 0,
            icon: 0,
            wide_mentions: 0,
            group_constrained: false,
        };
        live.teams = vec![team("t1", "core"), team("t2", "design")];
        live.sections.insert(
            "t2".into(),
            Arc::from(vec![section(
                "s",
                vec![channel("c2", "O", 0, 0), channel("dm", "D", 0, 0)],
            )]),
        );
        live.team = Some("t1".into());
        assert_eq!(
            live.permalink("c2", "p1").as_deref(),
            Some("http://localhost/design/pl/p1")
        );
        // A direct message belongs to no team: the team on screen.
        assert_eq!(
            live.permalink("dm", "p2").as_deref(),
            Some("http://localhost/core/pl/p2")
        );
    }

    #[test]
    fn custom_statuses_reach_the_account_and_profiles() {
        let mut live = live();
        let status = |emoji: &str, text: &str, expires_at: &str| {
            serde_json::to_string(&matty_api::models::CustomStatus {
                emoji: emoji.into(),
                text: text.into(),
                duration: "one_hour".into(),
                expires_at: expires_at.into(),
            })
            .unwrap()
        };
        let me = User {
            id: live.me.0.clone(),
            username: "me".into(),
            props: [
                (
                    "customStatus".to_string(),
                    status("calendar", "In a meeting", ""),
                ),
                (
                    "recentCustomStatuses".to_string(),
                    format!(
                        "[{}]",
                        status("palm_tree", "On a vacation", "2020-01-01T00:00:00Z")
                    ),
                ),
            ]
            .into_iter()
            .collect(),
            ..User::default()
        };
        let update = live.apply(&ChangeSet::Me(Arc::new(me)));
        let (own, recent) = update.own_status.unwrap();
        assert_eq!(own.unwrap().text, "In a meeting");
        // A recent status is offered again even though its end has passed.
        assert_eq!(recent[0].text, "On a vacation");

        // Someone else's expired status shows nowhere.
        let other = |expires_at: &str| User {
            id: "u2".into(),
            username: "ana".into(),
            props: [(
                "customStatus".to_string(),
                status("coffee", "Break", expires_at),
            )]
            .into_iter()
            .collect(),
            ..User::default()
        };
        live.apply(&ChangeSet::Users(Arc::from(vec![other(
            "2020-01-01T00:00:00Z",
        )])));
        assert_eq!(live.known_user("ana").unwrap().status, None);
        live.apply(&ChangeSet::Users(Arc::from(vec![other(
            "2999-01-01T00:00:00Z",
        )])));
        let profile = live.known_user("ana").unwrap();
        assert_eq!(profile.status.unwrap().emoji, "coffee");
    }

    #[test]
    fn search_results_mark_the_searched_words() {
        assert_eq!(
            super::search_marks(
                r#"deploy "staging server" from:ada in:town-square -flaky test* @ada #release on:2026-11-02"#
            ),
            ["deploy", "staging server", "test*"]
        );
        assert!(super::search_marks("  ").is_empty());
        assert_eq!(
            super::search_marks(r#""unclosed phrase"#),
            ["unclosed phrase"]
        );
    }

    #[test]
    fn the_users_notify_props_set_the_mention_keys() {
        let mut live = live();
        let me = User {
            id: live.me.0.clone(),
            username: "me".into(),
            notify_props: [("mention_keys".to_string(), "me,@me,deploy".to_string())]
                .into_iter()
                .collect(),
            ..User::default()
        };
        let update = live.apply(&ChangeSet::Me(Arc::new(me.clone())));
        assert_eq!(update.notify_props.as_ref().map(|p| p.len()), Some(1));
        assert!(live.prefs.keys.mentioned("the deploy is out"));
        // A later fetch without the map keeps the keywords.
        let bare = User {
            notify_props: Default::default(),
            ..me
        };
        let update = live.apply(&ChangeSet::Users(Arc::from(vec![bare])));
        assert_eq!(update.notify_props, None);
        assert!(live.prefs.keys.mentioned("the deploy is out"));
    }

    #[test]
    fn an_arriving_post_notifies_with_the_users_keywords() {
        let mut live = live();
        let me = User {
            id: live.me.0.clone(),
            username: "me".into(),
            notify_props: [("mention_keys".to_string(), "deploy".to_string())]
                .into_iter()
                .collect(),
            ..User::default()
        };
        live.apply(&ChangeSet::Me(Arc::new(me)));
        let arrived = |message: &str, channel_props: &[(&str, &str)]| matty_sync::Arrived {
            post: matty_api::models::Post {
                id: "p9".into(),
                channel_id: "c2".into(),
                user_id: "u2".into(),
                message: message.into(),
                ..Default::default()
            },
            channel_type: "O".into(),
            channel_display_name: "Town Square".into(),
            sender_name: "@sam".into(),
            team_display_name: String::new(),
            team_id: String::new(),
            mentioned: false,
            followed: false,
            channel_props: channel_props
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            collapsed_threads: false,
        };
        let away = matty_notify::AppState::default();
        let update = live.apply(&ChangeSet::Arrived(Arc::new(arrived(
            "the deploy is out",
            &[],
        ))));
        let arrival = update.arrived.unwrap();
        assert_eq!(arrival.event.author_name, "sam");
        let shown = arrival.decide(away.clone()).unwrap();
        assert_eq!(
            (shown.channel_id.as_str(), shown.post_id.as_str()),
            ("c2", "p9")
        );
        // No keyword, and the user's default is mentions only.
        let update = live.apply(&ChangeSet::Arrived(Arc::new(arrived("lunch?", &[]))));
        assert_eq!(update.arrived.unwrap().decide(away.clone()), None);
        // A muted channel stays quiet even on a keyword.
        let muted = arrived("the deploy is out", &[("mark_unread", "mention")]);
        let update = live.apply(&ChangeSet::Arrived(Arc::new(muted)));
        assert_eq!(update.arrived.unwrap().decide(away.clone()), None);
        // The channel on screen in a focused window does not notify.
        let update = live.apply(&ChangeSet::Arrived(Arc::new(arrived(
            "the deploy is out",
            &[],
        ))));
        let watching = matty_notify::AppState {
            focused: true,
            visible_channel: Some("c2".into()),
            ..away
        };
        assert_eq!(update.arrived.unwrap().decide(watching), None);
    }

    #[test]
    fn the_users_own_status_reaches_the_account_menu() {
        let mut live = live();
        let me = live.me.0.clone();
        let update = live.apply(&ChangeSet::Presence(Arc::from(vec![Status {
            user_id: me.clone(),
            status: "dnd".into(),
            dnd_end_time: 1_800_000_000,
            ..Status::default()
        }])));
        assert_eq!(
            update.own_presence,
            Some((Presence::Dnd, Some(1_800_000_000)))
        );
        // A status_change event carries no end time.
        let update = live.apply(&ChangeSet::Presence(Arc::from(vec![Status {
            user_id: me,
            status: "online".into(),
            ..Status::default()
        }])));
        assert_eq!(update.own_presence, Some((Presence::Online, None)));
        // Someone else's status leaves the menu alone.
        let update = live.apply(&ChangeSet::Presence(Arc::from(vec![Status {
            user_id: "someone".into(),
            status: "away".into(),
            ..Status::default()
        }])));
        assert_eq!(update.own_presence, None);
    }

    #[test]
    fn being_online_is_reported_each_time() {
        let mut live = live();
        let status = |status: &str| {
            ChangeSet::Presence(Arc::from(vec![Status {
                user_id: "grace".into(),
                status: status.into(),
                ..Status::default()
            }]))
        };
        assert!(live.apply(&status("away")).online.is_empty());
        assert_eq!(live.apply(&status("online")).online, vec!["grace"]);
        // The minute's poll repeats it.
        assert_eq!(live.apply(&status("online")).online, vec!["grace"]);
    }

    #[test]
    fn network_failures_show_the_banner_and_never_a_dialog() {
        let mut live = live();
        // The account could not load because the network is down.
        let update = live.apply(&ChangeSet::Connection(Connection::Failed {
            error: matty_api::ApiError::Network("dns error".into()).to_string(),
        }));
        assert_eq!(update.connection, Some(ConnectionState::Offline));
        assert!(!update.expired, "a network error is not a sign-in prompt");
        assert!(!update.signed_out);
        // Commands that need a connection while there is none, or that the
        // network dropped, leave the banner to speak.
        for failure in [
            matty_sync::CommandError::Offline { action: "view" },
            matty_sync::CommandError::Server {
                action: "edit",
                target: "p1".into(),
                error: matty_api::ApiError::Network("connection reset".into()).to_string(),
            },
        ] {
            let update = live.apply(&ChangeSet::Failed(failure));
            assert!(update.join_failed.is_none());
            assert!(!update.expired);
            assert!(!update.signed_out);
        }
    }

    /// #212: a profile the server refused, such as a new email with the
    /// wrong password, says why in a toast.
    #[test]
    fn a_refused_profile_save_says_why() {
        let mut live = live();
        let update = live.apply(&ChangeSet::Failed(matty_sync::CommandError::Server {
            action: "save your profile",
            target: "me".into(),
            error: "Login failed because of invalid password.".into(),
        }));
        let said = update.refused.expect("a toast");
        assert_eq!(
            said,
            "Couldn't save your profile: Login failed because of invalid password."
        );
    }

    /// Whatever the user asked for and the server refused says what did not
    /// happen and why; what Matty writes by itself stays in the log.
    #[test]
    fn a_refusal_says_what_did_not_happen_and_why() {
        let mut live = live();
        let mut refused = |action| {
            live.apply(&ChangeSet::Failed(matty_sync::CommandError::Server {
                action,
                target: "p1".into(),
                error: "You don't have permission to do that.".into(),
            }))
            .refused
        };
        for (action, said) in [
            ("edit", "Couldn't save your edit."),
            ("delete", "Couldn't delete the message."),
            ("pin message", "Couldn't pin the message."),
            ("save message", "Couldn't save the message."),
            ("add reaction", "Couldn't add the reaction."),
            ("mark unread", "Couldn't mark the message unread."),
            ("set reminder", "Couldn't set the reminder."),
            ("set your status", "Couldn't change your status."),
            ("leave channel", "Couldn't leave the channel."),
            ("archive channel", "Couldn't archive the channel."),
            ("create channel", "Couldn't create the channel."),
            ("add members", "Couldn't add the members."),
            ("remove member", "Couldn't remove the member."),
            (
                "change notifications",
                "Couldn't change the channel's notifications.",
            ),
            ("open direct message", "Couldn't open the conversation."),
            ("move the thread", "Couldn't move the thread."),
            ("report the message", "Couldn't report the message."),
        ] {
            assert_eq!(
                refused(action).as_deref(),
                Some(format!("{said} You don't have permission to do that.").as_str()),
                "{action}"
            );
        }
        for quiet in [
            "view",
            "save draft",
            "delete draft",
            "save preferences",
            "delete preferences",
            "save a setting",
            "mark thread read",
            "remove the burned message",
            "load roles",
            "suggest people",
        ] {
            assert_eq!(refused(quiet), None, "{quiet}");
        }
    }

    /// The view shows an edit, a pin or a delete at once; a refusal puts
    /// back the row sync holds.
    #[test]
    fn a_refused_change_puts_the_message_back() {
        let mut live = live();
        live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
        let post = |id: &str, at: i64| matty_api::models::Post {
            id: id.into(),
            user_id: "ada".into(),
            message: "as it was".into(),
            create_at: at,
            ..Default::default()
        };
        live.apply(&ChangeSet::Posts {
            channel_id: "c1".into(),
            posts: Arc::from(vec![post("p0", 0), post("p1", 1), post("p2", 2)]),
        });
        let edit = Command::EditPost {
            post_id: "p1".into(),
            message: "as I wrote it".into(),
            file_ids: None,
        };
        let pin = Command::SetPinned {
            post_id: "p1".into(),
            pinned: true,
        };
        let delete = Command::DeletePost {
            post_id: "p1".into(),
        };
        let mut refused = |action, command: Option<Command>| {
            if let Some(command) = command {
                live.send(command);
                // What the app sends by itself doesn't move the notice.
                live.fork().0.send(Command::WatchUsers { ids: Vec::new() });
            }
            let update = live.apply(&ChangeSet::Failed(matty_sync::CommandError::Server {
                action,
                target: "p1".into(),
                error: "You don't have permission to do that.".into(),
            }));
            assert!(update.refused.is_some(), "{action}");
            assert_eq!(
                update.unsaved_edit.as_deref(),
                (action == "edit").then_some("as I wrote it")
            );
            update.channel
        };
        for (action, command) in [("edit", edit), ("pin message", pin)] {
            let Some(ChannelUpdate::Patch { updated, .. }) = refused(action, Some(command)) else {
                panic!("{action}: the row comes again");
            };
            assert_eq!(updated.len(), 1, "{action}");
            assert_eq!(updated[0].body, "as it was", "{action}");
        }
        let Some(ChannelUpdate::Replace(model)) = refused("delete", Some(delete)) else {
            panic!("the deleted row comes back in its place");
        };
        assert_eq!(model.posts.len(), 3);
        assert_eq!(refused("add members", None), None);
    }

    #[test]
    fn a_public_link_reaches_the_window_or_says_why_not() {
        let mut live = live();
        let update = live.apply(&ChangeSet::FileLink {
            file_id: "f1".into(),
            link: "https://chat.example.com/files/f1/public?h=x".into(),
        });
        assert_eq!(
            update.public_link,
            Some((
                "f1".into(),
                "https://chat.example.com/files/f1/public?h=x".into()
            ))
        );
        let update = live.apply(&ChangeSet::Failed(matty_sync::CommandError::Server {
            action: "get a public link",
            target: "f1".into(),
            error: "Public links have been disabled.".into(),
        }));
        let said = update.refused.expect("a toast");
        assert_eq!(
            said,
            "Couldn't get a public link: Public links have been disabled."
        );
    }

    /// #163: an action that could not reach the server reaches the window
    /// by name, and a search or a mentions listing that could not run stops
    /// loading rather than spin.
    #[test]
    fn offline_failures_name_the_action_and_stop_loading() {
        let mut live = live();
        let refused = |action| ChangeSet::Failed(matty_sync::CommandError::Offline { action });
        let update = live.apply(&refused("add reaction"));
        assert_eq!(update.offline_refused, Some("add reaction"));

        live.apply(&ChangeSet::Unreads {
            teams: Arc::from(vec![team("t1")]),
        });
        live.search("lunch");
        let update = live.apply(&refused("search"));
        let search = update.search.expect("the search stops");
        assert!(!search.searching && search.results.is_empty());
        assert_eq!(update.offline_refused, None, "the pane says it");

        live.show_mentions();
        let update = live.apply(&refused("load recent mentions"));
        assert!(matches!(
            update.listing,
            Some(crate::right_pane::RightPaneContent::Mentions(ref posts)) if posts.is_empty()
        ));
    }

    #[test]
    fn the_connection_and_sign_out_reach_the_window() {
        let mut live = live();
        let update = live.apply(&ChangeSet::Connection(Connection::Socket(
            matty_api::ws::ConnectionState::Reconnecting {
                attempt: 2,
                reason: "closed".into(),
            },
        )));
        assert_eq!(
            update.connection,
            Some(ConnectionState::Reconnecting { attempt: 2 })
        );
        let update = live.apply(&ChangeSet::Connection(Connection::Socket(
            matty_api::ws::ConnectionState::Reconnecting {
                attempt: OFFLINE_AFTER + 1,
                reason: "dns error".into(),
            },
        )));
        assert_eq!(update.connection, Some(ConnectionState::Offline));
        let update = live.apply(&ChangeSet::Connection(Connection::Socket(
            matty_api::ws::ConnectionState::Connected {
                connection_id: "c".into(),
            },
        )));
        assert_eq!(update.connection, Some(ConnectionState::Online));
        assert!(
            live.apply(&ChangeSet::Connection(Connection::SignedOut))
                .signed_out
        );
    }

    #[test]
    fn a_connected_socket_is_not_online_until_the_account_loads() {
        let mut live = live();
        let connected = ChangeSet::Connection(Connection::Socket(
            matty_api::ws::ConnectionState::Connected {
                connection_id: "c".into(),
            },
        ));
        let failed = ChangeSet::Connection(Connection::Failed {
            error: "down (x, HTTP 503)".into(),
        });
        let update = live.apply(&ChangeSet::Connection(Connection::Loading));
        assert_eq!(update.account_loading, Some(true));
        live.apply(&connected);
        let update = live.apply(&failed);
        assert_eq!(update.connection, Some(ConnectionState::LoadFailed));
        // A reconnect does not hide it either.
        let update = live.apply(&connected);
        assert_eq!(update.connection, Some(ConnectionState::LoadFailed));
        let me = User {
            id: live.me.0.clone(),
            ..User::default()
        };
        let update = live.apply(&ChangeSet::Me(Arc::new(me)));
        assert_eq!(update.connection, Some(ConnectionState::Online));
        assert_eq!(update.account_loading, Some(false));
    }

    /// #194: a file added offline waits by its path, goes with its post
    /// as a local file, and uploads once the connection is back.
    #[test]
    fn files_added_offline_wait_and_resume_when_back() {
        let mut live = live();
        live.apply(&ChangeSet::Connection(Connection::Socket(
            matty_api::ws::ConnectionState::Stopped,
        )));
        assert!(live.is_offline());
        for id in ["upload-1", "upload-2"] {
            let path = PathBuf::from(format!("/home/me/{id}.pdf"));
            live.track_upload(
                id,
                UploadJob::new("c", "x.pdf", UploadSource::Path(path.clone())),
            );
            live.queue_upload(id, path);
        }
        let (file_ids, local) = live.take_files(&["upload-1".into()]);
        assert!(file_ids.is_empty());
        assert_eq!(local, [PathBuf::from("/home/me/upload-1.pdf")]);

        let update = live.apply(&ChangeSet::Connection(Connection::Socket(
            matty_api::ws::ConnectionState::Connected {
                connection_id: "c".into(),
            },
        )));
        assert!(!live.is_offline());
        assert_eq!(update.resume_uploads, [SharedString::from("upload-2")]);
        // Resumed, it no longer goes as a local file.
        assert_eq!(live.take_files(&["upload-2".into()]), (vec![], vec![]));
    }

    /// The composers' own rows name the user as the transcript names their
    /// posts, in their name format, not by the saved account's name.
    #[test]
    fn my_name_follows_the_name_format_as_my_posts_do() {
        let mut live = live();
        assert_eq!(live.my_display_name(), None);
        live.users.insert(
            "me".into(),
            User {
                id: "me".into(),
                username: "ada".into(),
                first_name: "Ada".into(),
                last_name: "Lovelace".into(),
                ..User::default()
            },
        );
        assert_eq!(live.my_display_name().as_deref(), Some("Ada Lovelace"));
        live.names = crate::settings::NameFormat::Username;
        assert_eq!(live.my_display_name().as_deref(), Some("ada"));
    }

    #[test]
    fn the_remembered_name_prefers_the_nickname_then_the_full_name() {
        let mut user = User {
            id: "u1".into(),
            username: "ada".into(),
            first_name: "Ada".into(),
            last_name: "Lovelace".into(),
            ..User::default()
        };
        assert_eq!(
            saved_account("https://x", &user).display_name,
            "Ada Lovelace"
        );
        user.nickname = "Countess".into();
        assert_eq!(saved_account("https://x", &user).display_name, "Countess");
        user.nickname.clear();
        user.first_name.clear();
        user.last_name.clear();
        assert_eq!(saved_account("https://x", &user).display_name, "ada");
    }

    fn shown(id: &str, body: &str) -> Post {
        Post {
            ai_generated: None,
            burn: None,
            remote: false,
            webhook: None,
            tag: None,
            author_status: None,
            created_ms: 0,
            id: id.into(),
            author: "a".into(),
            author_id: SharedString::default(),
            kind: crate::channel::PostKind::Regular,
            time: 600,
            day: "Today".into(),
            date: SharedString::default(),
            body: body.into(),
            reactions: vec![],
            mentions_me: false,
            channel_mentions: Default::default(),
            own_mentions: Default::default(),
            edited: false,
            edited_since_read: false,
            continues: false,
            mine: false,
            saved: false,
            pinned: false,
            status: crate::channel::PostStatus::Sent,
            not_sent: None,
            replies: None,
            follow_message: None,
            root_id: "".into(),
            reply_to: None,
            files: vec![],
            embeds: vec![],
            image_sizes: vec![],
            priority: None,
        }
    }

    #[test]
    fn new_posts_append_and_changes_patch_in_place() {
        let old = [shown("a", "one"), shown("b", "two"), shown("c", "three")];
        let new = [shown("a", "one"), shown("c", "3"), shown("d", "four")];
        assert_eq!(
            patch(&old, &new),
            Some(ChannelUpdate::Patch {
                removed: vec![],
                deleted: vec!["b".into()],
                prepended: vec![],
                updated: vec![shown("c", "3")],
                appended: vec![shown("d", "four")],
            })
        );
    }

    /// Sync's bounded window (#786): an older page on top drops the newest
    /// posts at the bottom, and a newer page drops the oldest; both patch,
    /// so the transcript keeps the reader's place.
    #[test]
    fn a_page_dropped_from_either_end_patches() {
        let old = [shown("b", "two"), shown("c", "three"), shown("d", "four")];
        let new = [shown("a", "one"), shown("b", "two"), shown("c", "three")];
        assert_eq!(
            patch(&old, &new),
            Some(ChannelUpdate::Patch {
                removed: vec!["d".into()],
                deleted: vec![],
                prepended: vec![shown("a", "one")],
                updated: vec![],
                appended: vec![],
            })
        );
        let new = [shown("c", "three"), shown("d", "four"), shown("e", "five")];
        assert_eq!(
            patch(&old, &new),
            Some(ChannelUpdate::Patch {
                removed: vec!["b".into()],
                deleted: vec![],
                prepended: vec![],
                updated: vec![],
                appended: vec![shown("e", "five")],
            })
        );
    }

    #[test]
    fn older_history_goes_on_top() {
        let old = [shown("c", "three"), shown("d", "four")];
        let new = [
            shown("a", "one"),
            shown("b", "two"),
            shown("c", "three"),
            shown("d", "four"),
        ];
        assert_eq!(
            patch(&old, &new),
            Some(ChannelUpdate::Patch {
                removed: vec![],
                deleted: vec![],
                prepended: vec![shown("a", "one"), shown("b", "two")],
                updated: vec![],
                appended: vec![],
            })
        );
    }

    #[test]
    fn posts_arriving_under_an_unsent_row_keep_the_scroll() {
        let mut failed = shown("me:1", "not sent");
        failed.status = crate::channel::PostStatus::Failed;
        let old = [shown("a", "one"), failed.clone()];
        // A backfill brings posts written before the failed send.
        let new = [
            shown("a", "one"),
            shown("b", "two"),
            shown("c", "three"),
            failed.clone(),
        ];
        assert_eq!(
            patch(&old, &new),
            Some(ChannelUpdate::Patch {
                removed: vec!["me:1".into()],
                deleted: vec![],
                prepended: vec![],
                updated: vec![],
                appended: vec![shown("b", "two"), shown("c", "three"), failed],
            })
        );
    }

    #[test]
    fn only_others_posts_under_a_kept_one_count_as_deleted() {
        let mut own = shown("own", "mine");
        own.mine = true;
        let old = [
            shown("old", "one"),
            shown("kept", "two"),
            shown("gone", "three"),
            own,
            shown("last", "five"),
        ];
        let new = [shown("kept", "two")];
        let Some(ChannelUpdate::Patch {
            removed, deleted, ..
        }) = patch(&old, &new)
        else {
            panic!("patched");
        };
        assert_eq!(deleted, ["gone", "last"]);
        assert_eq!(removed, ["old", "own"]);
    }

    /// Reading back months, down again and back up a month: the bound
    /// (#786) drops the newest posts each time an older page comes in on
    /// top, and the oldest each time a newer one comes in at the bottom.
    /// Neither leaves a "message was deleted" line; a post someone deletes
    /// still does, in the middle or as the newest.
    #[test]
    fn posts_the_bound_drops_are_not_deleted() {
        let mut live = live();
        live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
        let post = |index: usize| matty_api::models::Post {
            id: format!("p{index:04}"),
            channel_id: "c1".into(),
            user_id: "ada".into(),
            message: format!("Message {index}"),
            create_at: 1_700_000_000_000 + index as i64 * 3_600_000,
            ..Default::default()
        };
        let mut show = |range: std::ops::Range<usize>, skip: &[usize]| {
            let posts: Vec<_> = range.filter(|i| !skip.contains(i)).map(post).collect();
            live.apply(&ChangeSet::Posts {
                channel_id: "c1".into(),
                posts: Arc::from(posts),
            })
            .channel
        };
        const TOTAL: usize = 3000;
        const PAGE: usize = 200;
        const CAP: usize = 2000;
        assert!(matches!(
            show(TOTAL - PAGE..TOTAL, &[]),
            Some(ChannelUpdate::Replace(_))
        ));
        // Up to the channel's first post, the newest posts leaving past
        // the cap; down to the newest again; then back up a month.
        let mut windows = Vec::new();
        let mut top = TOTAL - PAGE;
        while top > 0 {
            top -= PAGE;
            windows.push(top..(top + CAP).min(TOTAL));
        }
        while top + CAP < TOTAL {
            top += PAGE;
            windows.push(top..top + CAP);
        }
        for _ in 0..4 {
            top -= PAGE;
            windows.push(top..top + CAP);
        }
        for window in windows {
            let label = format!("{window:?}");
            let Some(ChannelUpdate::Patch { deleted, .. }) = show(window, &[]) else {
                panic!("{label} patches");
            };
            assert!(deleted.is_empty(), "{label} marked {deleted:?} deleted");
        }
        // Someone deletes a post in the middle of what is shown.
        let window = top..top + CAP;
        let Some(ChannelUpdate::Patch { deleted, .. }) = show(window.clone(), &[top + 50]) else {
            panic!("patches");
        };
        assert_eq!(deleted, [format!("p{:04}", top + 50)]);
        // And, back at the newest posts, the newest one.
        assert!(show(TOTAL - CAP..TOTAL, &[]).is_some());
        let Some(ChannelUpdate::Patch { deleted, .. }) = show(TOTAL - CAP..TOTAL - 1, &[]) else {
            panic!("patches");
        };
        assert_eq!(deleted, [format!("p{:04}", TOTAL - 1)]);
    }

    #[test]
    fn a_post_between_shown_ones_resets() {
        let old = [shown("a", "one"), shown("c", "three")];
        let new = [shown("a", "one"), shown("b", "two"), shown("c", "three")];
        assert_eq!(patch(&old, &new), None);
    }

    #[test]
    fn the_open_thread_reaches_the_pane_and_others_do_not() {
        let mut live = live();
        let post = |id: &str, message: &str| matty_api::models::Post {
            id: id.into(),
            channel_id: "c1".into(),
            user_id: "ada".into(),
            message: message.into(),
            root_id: if id == "root" {
                String::new()
            } else {
                "root".into()
            },
            ..Default::default()
        };
        let thread = |root: &str| ChangeSet::Thread {
            root_id: root.into(),
            posts: Arc::from(vec![post("root", "Plan?"), post("r1", "Yes")]),
            older: true,
            failed: false,
        };
        assert_eq!(live.apply(&thread("root")).thread, None, "not open");
        live.open_thread("root");
        assert_eq!(live.thread_channel(), None, "no posts yet");
        let model = live.apply(&thread("root")).thread.unwrap();
        assert_eq!(model.root.body.as_ref(), "Plan?");
        let replies: Vec<_> = model.replies.iter().map(|r| r.body.as_ref()).collect();
        assert_eq!(replies, ["Yes"]);
        assert!(model.older, "older replies wait on the server");
        assert_eq!(live.thread_channel().as_deref(), Some("c1"));
        assert_eq!(live.apply(&thread("other")).thread, None);
        live.close_thread();
        assert_eq!(live.apply(&thread("root")).thread, None, "closed");
    }

    /// #2225: a thread opened from the Threads view, with no channel open,
    /// brings its authors' presence itself, the user's own too, and a
    /// change of it while the thread is open.
    #[test]
    fn a_thread_brings_its_authors_presence() {
        let mut live = live();
        let user = |id: &str| matty_api::models::User {
            id: id.into(),
            username: id.into(),
            ..Default::default()
        };
        live.apply(&ChangeSet::Users(Arc::from(vec![user("ada"), user("me")])));
        let status = |id: &str, status: &str| {
            ChangeSet::Presence(Arc::from(vec![Status {
                user_id: id.into(),
                status: status.into(),
                ..Status::default()
            }]))
        };
        live.apply(&status("ada", "online"));
        live.open_thread("root");
        let post = |id: &str, author: &str, root: &str| matty_api::models::Post {
            id: id.into(),
            channel_id: "c1".into(),
            user_id: author.into(),
            message: id.into(),
            root_id: root.into(),
            ..Default::default()
        };
        let presence = |model: crate::right_pane::ThreadModel| -> Vec<(String, Presence)> {
            model
                .people
                .iter()
                .map(|person| (person.username.to_string(), person.presence))
                .collect()
        };
        let model = live
            .apply(&ChangeSet::Thread {
                root_id: "root".into(),
                posts: Arc::from(vec![post("root", "ada", ""), post("r1", "me", "root")]),
                older: false,
                failed: false,
            })
            .thread
            .unwrap();
        assert_eq!(
            presence(model),
            [
                ("me".into(), Presence::Offline),
                ("ada".into(), Presence::Online)
            ]
        );
        let update = live.apply(&status("ada", "away"));
        assert_eq!(
            presence(update.thread.unwrap())[1],
            ("ada".into(), Presence::Away)
        );
        // Someone who never wrote in it changes nothing there.
        assert!(live.apply(&status("sam", "online")).thread.is_none());
    }

    /// A thread opened again comes back with its replies from what it
    /// showed, for its first frame, until sync's posts replace them; a
    /// thread never opened, or one a reply came to since, waits for sync.
    #[test]
    fn a_thread_opened_again_has_its_replies_at_once() {
        let mut live = live();
        let post = |id: &str, root: &str| matty_api::models::Post {
            id: id.into(),
            channel_id: "c1".into(),
            user_id: "ada".into(),
            message: format!("post {id}"),
            root_id: root.into(),
            ..Default::default()
        };
        let thread = |root: &str| ChangeSet::Thread {
            root_id: root.into(),
            posts: Arc::from(vec![post(root, ""), post(&format!("{root}-r1"), root)]),
            older: false,
            failed: false,
        };
        assert!(live.open_thread("a").is_none(), "never opened");
        live.apply(&thread("a"));
        assert!(live.open_thread("b").is_none(), "never opened");
        live.apply(&thread("b"));
        let again = live.open_thread("a").expect("kept from before");
        assert_eq!(again.replies.len(), 1);
        assert_eq!(live.thread_channel().as_deref(), Some("c1"));

        // A reply to b while it is closed: b waits for sync's posts.
        live.open_thread("c");
        let reply = post("b-r2", "b");
        live.apply(&ChangeSet::Arrived(Arc::new(matty_sync::Arrived {
            post: reply,
            channel_type: "O".into(),
            channel_display_name: "town".into(),
            sender_name: "@ada".into(),
            team_display_name: String::new(),
            team_id: "t1".into(),
            mentioned: false,
            followed: true,
            channel_props: HashMap::new(),
            collapsed_threads: true,
        })));
        assert!(live.open_thread("b").is_none(), "a reply came since");
    }

    #[test]
    fn a_thread_whose_root_is_gone_says_so_and_takes_no_replies() {
        let mut live = live();
        live.open_thread("root");
        let model = live
            .apply(&ChangeSet::Thread {
                root_id: "root".into(),
                posts: Arc::from(vec![
                    matty_api::models::Post {
                        id: "root".into(),
                        channel_id: "c1".into(),
                        kind: matty_api::models::Post::ROOT_GONE.into(),
                        ..Default::default()
                    },
                    matty_api::models::Post {
                        id: "r1".into(),
                        channel_id: "c1".into(),
                        root_id: "root".into(),
                        user_id: "ada".into(),
                        message: "Yes".into(),
                        ..Default::default()
                    },
                ]),
                older: false,
                failed: false,
            })
            .thread
            .unwrap();
        assert!(model.root.body.contains("data retention policy"));
        assert_eq!(
            model.closed.as_deref(),
            Some("You can no longer reply to this thread.")
        );
        let replies: Vec<_> = model.replies.iter().map(|r| r.body.as_ref()).collect();
        assert_eq!(replies, ["Yes"]);
    }

    #[test]
    fn turning_link_previews_off_drops_the_cards_in_place() {
        let mut live = live();
        live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
        let post = matty_api::models::Post {
            id: "p1".into(),
            user_id: "ada".into(),
            message: "https://github.com/a".into(),
            metadata: matty_api::models::PostMetadata {
                embeds: vec![matty_api::models::PostEmbed {
                    kind: matty_api::models::EmbedKind::OpenGraph,
                    url: "https://github.com/a".into(),
                    data: Some(serde_json::json!({"title": "Repo", "site_name": "GitHub"})),
                }],
                ..Default::default()
            },
            ..Default::default()
        };
        let update = live.apply(&ChangeSet::Posts {
            channel_id: "c1".into(),
            posts: Arc::from(vec![post]),
        });
        let Some(ChannelUpdate::Replace(model)) = update.channel else {
            panic!("the channel shows");
        };
        assert_eq!(model.posts[0].embeds.len(), 1);
        let update = live.apply(&ChangeSet::LinkPreviews(false));
        let Some(ChannelUpdate::Patch { updated, .. }) = update.channel else {
            panic!("patched in place");
        };
        assert!(updated[0].embeds.is_empty());
        assert!(!live.link_previews());
        assert!(
            live.apply(&ChangeSet::LinkPreviews(false))
                .channel
                .is_none(),
            "no change"
        );
    }

    #[test]
    fn the_shown_teams_thread_list_reaches_the_threads_view() {
        let mut live = live();
        live.apply(&ChangeSet::Unreads {
            teams: Arc::from(vec![team("t1")]),
        });
        let root = matty_api::models::Post {
            id: "root".into(),
            channel_id: "c1".into(),
            user_id: "ada".into(),
            message: "Plan?".into(),
            ..Default::default()
        };
        let summary = |id: &str, unread| matty_sync::ThreadSummary {
            id: id.into(),
            channel_id: "c1".into(),
            reply_count: 2,
            last_reply_at: 0,
            last_viewed_at: 0,
            unread_replies: unread,
            unread_mentions: unread / 2,
            participants: vec!["ada".into()],
        };
        let list = |team: &str| ChangeSet::ThreadList {
            team_id: team.into(),
            // "gone" has no cached root yet, so it waits.
            threads: Arc::from(vec![summary("root", 2), summary("gone", 1)]),
            roots: Arc::from(vec![root.clone()]),
            more: true,
            failed: false,
        };
        assert_eq!(live.apply(&list("t2")).threads, None, "another team");
        let model = live.apply(&list("t1")).threads.unwrap();
        assert_eq!(model.threads.len(), 1);
        assert!(model.more && !model.failed);
        let row = &model.threads[0];
        assert_eq!(row.thread.root.body.as_ref(), "Plan?");
        // The row carries the server's unread counts (#124).
        assert_eq!(
            (
                row.summary.count,
                row.summary.unread_replies,
                row.summary.unread_mentions
            ),
            (2, 2, 1)
        );
        assert_eq!(model.unread(), 1);
        assert_eq!(model.mentions(), 1);
    }

    #[test]
    fn an_empty_channel_says_so_only_while_online() {
        let mut live = live();
        live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
        let empty = ChangeSet::Posts {
            channel_id: "c1".into(),
            posts: Arc::from(Vec::new()),
        };
        let Some(ChannelUpdate::Replace(model)) = live.apply(&empty).channel else {
            panic!("the channel shows");
        };
        assert!(!model.offline);
        let socket = |state| ChangeSet::Connection(Connection::Socket(state));
        let update = live.apply(&socket(matty_api::ws::ConnectionState::Stopped));
        let Some(ChannelUpdate::Replace(model)) = update.channel else {
            panic!("redrawn offline");
        };
        assert!(model.offline && model.posts.is_empty());
        let update = live.apply(&socket(matty_api::ws::ConnectionState::Connected {
            connection_id: "x".into(),
        }));
        let Some(ChannelUpdate::Replace(model)) = update.channel else {
            panic!("redrawn online");
        };
        assert!(!model.offline);
    }

    fn opened(live: &mut Live) {
        live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
        live.apply(&ChangeSet::Posts {
            channel_id: "c1".into(),
            posts: Arc::from(vec![matty_api::models::Post {
                id: "p1".into(),
                user_id: "ada".into(),
                is_pinned: true,
                ..Default::default()
            }]),
        });
    }

    #[test]
    fn add_members_offers_people_not_in_the_open_channel() {
        let mut live = live();
        opened(&mut live);
        let person = |id: &str, is_bot: bool| User {
            id: id.into(),
            username: id.into(),
            is_bot,
            ..User::default()
        };
        let update = live.apply(&ChangeSet::NonMembers {
            channel_id: "c2".into(),
            users: Arc::from(vec![person("zed", false)]),
        });
        assert!(update.addable.is_none());
        let update = live.apply(&ChangeSet::NonMembers {
            channel_id: "c1".into(),
            users: Arc::from(vec![
                person("zed", false),
                person("me", false),
                person("bot", true),
                person("bo", false),
            ]),
        });
        let names: Vec<_> = update
            .addable
            .unwrap()
            .iter()
            .map(|p| p.username.to_string())
            .collect();
        assert_eq!(names, ["bo", "zed"]);
    }

    #[test]
    fn channel_files_list_the_open_channel_until_closed() {
        let mut live = live();
        opened(&mut live);
        live.apply(&ChangeSet::Users(Arc::from(vec![User {
            id: "ada".into(),
            username: "ada".into(),
            first_name: "Ada".into(),
            ..User::default()
        }])));
        live.team = Some("t1".into());
        live.show_files_of("c1");
        let file = |id: &str, channel_id: &str| matty_api::models::FileInfo {
            id: id.into(),
            channel_id: channel_id.into(),
            post_id: "p1".into(),
            user_id: "ada".into(),
            name: format!("{id}.pdf"),
            ..Default::default()
        };
        // Another channel's answer is not this list.
        let update = live.apply(&ChangeSet::ChannelFiles {
            channel_id: "c2".into(),
            files: Arc::from(vec![file("f9", "c2")]),
        });
        assert!(update.channel_files.is_none());

        let update = live.apply(&ChangeSet::ChannelFiles {
            channel_id: "c1".into(),
            files: Arc::from(vec![file("f1", "c1")]),
        });
        let files = update.channel_files.unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].file.name, "f1.pdf");
        assert_eq!(files[0].post_id, "p1");
        assert!(files[0].author.contains("Ada"), "{}", files[0].author);

        live.close_channel_files();
        let update = live.apply(&ChangeSet::ChannelFiles {
            channel_id: "c1".into(),
            files: Arc::from(vec![file("f1", "c1")]),
        });
        assert!(update.channel_files.is_none());
    }

    /// Member commands go to the channel they name. The loaded member
    /// list is the open channel's: removing someone from another channel
    /// leaves it alone, and a member list is loaded only for the open one.
    #[test]
    fn member_commands_name_their_channel() {
        let mut live = live();
        opened(&mut live);
        let person = |id: &str| User {
            id: id.into(),
            username: id.into(),
            ..User::default()
        };
        live.apply(&ChangeSet::ChannelMembers {
            channel_id: "c1".into(),
            users: Arc::from(vec![person("bob"), person("ada")]),
            admins: Arc::from(vec![]),
        });
        live.sent.borrow_mut().clear();
        assert!(
            live.remove_member("c9", "bob").is_none(),
            "not the open list"
        );
        assert_eq!(live.profiles().len(), 2, "c1's list is untouched");
        live.set_channel_admin("c9", "ada", true);
        live.load_members("c9");
        live.load_members("c1");
        let sent: Vec<String> = live
            .sent
            .borrow()
            .iter()
            .map(|command| match command {
                Command::RemoveMember { channel_id, .. } => format!("remove {channel_id}"),
                Command::SetChannelAdmin { channel_id, .. } => format!("admin {channel_id}"),
                Command::ChannelMembers { channel_id } => format!("members {channel_id}"),
                _ => "other".into(),
            })
            .collect();
        assert_eq!(sent, ["remove c9", "admin c9", "members c1"]);
    }

    #[test]
    fn the_full_member_list_replaces_the_posters_with_admins_marked() {
        let mut live = live();
        opened(&mut live);
        let person = |id: &str| User {
            id: id.into(),
            username: id.into(),
            ..User::default()
        };
        let update = live.apply(&ChangeSet::ChannelMembers {
            channel_id: "c1".into(),
            users: Arc::from(vec![person("bob"), person("ada"), person("cy")]),
            admins: Arc::from(vec!["bob".to_owned()]),
        });
        let names = |profiles: &[UserProfile]| -> Vec<String> {
            profiles.iter().map(|p| p.username.to_string()).collect()
        };
        assert_eq!(names(&update.profiles.unwrap()), ["bob", "ada", "cy"]);
        assert_eq!(update.admins.unwrap(), [SharedString::from("bob")]);

        let (profiles, admins) = live.remove_member("c1", "bob").unwrap();
        assert_eq!(names(&profiles), ["ada", "cy"]);
        assert!(admins.is_empty());

        // Another channel's list is not this one's.
        let update = live.apply(&ChangeSet::ChannelMembers {
            channel_id: "c2".into(),
            users: Arc::from(vec![person("dee")]),
            admins: Arc::from(vec![]),
        });
        assert!(update.profiles.is_none());

        // Opening another channel shows its posters again until asked.
        live.open(ChannelRow::new("c2", "design", ChannelKind::Public));
        assert!(live.channel_model().unwrap().admins.is_empty());
    }

    #[test]
    fn channel_rights_follow_the_channel_team_and_system_roles() {
        use crate::channel::ChannelRights;
        let mut live = live();
        live.open(ChannelRow::new("c1", "secret", ChannelKind::Private));
        let member = |roles: &str, scheme_admin: bool| ChangeSet::Channel {
            channel: Arc::new(Channel {
                id: "c1".into(),
                team_id: "t1".into(),
                ..Channel::default()
            }),
            member: Some(Arc::new(ChannelMember {
                channel_id: "c1".into(),
                user_id: "me".into(),
                roles: roles.into(),
                scheme_admin,
                ..ChannelMember::default()
            })),
        };
        let team = |roles: &str, scheme_admin: bool| {
            ChangeSet::TeamMembers(Arc::from(vec![matty_api::models::TeamMember {
                team_id: "t1".into(),
                user_id: "me".into(),
                roles: roles.into(),
                scheme_admin,
                ..Default::default()
            }]))
        };
        let role = |name: &str, permissions: &[&str]| matty_api::models::Role {
            name: name.into(),
            permissions: permissions.iter().map(|p| p.to_string()).collect(),
        };
        let roles = |roles: Vec<matty_api::models::Role>| ChangeSet::Roles(Arc::from(roles));
        live.apply(&member("channel_user", false));
        // Until the server says what the roles grant, it decides.
        let unknown = ChannelRights::default();
        assert_eq!(live.details(0).rights, unknown);
        live.apply(&roles(vec![
            role(
                "channel_user",
                &[
                    "create_post",
                    "add_reaction",
                    "use_channel_mentions",
                    "use_group_mentions",
                    "manage_private_channel_members",
                    "manage_private_channel_properties",
                    "delete_public_channel",
                ],
            ),
            role("channel_admin", &["manage_channel_roles"]),
            role("team_user", &[]),
            role(
                "team_admin",
                &[
                    "manage_channel_roles",
                    "convert_public_channel_to_private",
                    "manage_team",
                ],
            ),
        ]));
        // The team roles are not in yet.
        assert_eq!(live.details(0).rights, unknown);
        live.apply(&team("team_user", false));
        let member_rights = ChannelRights {
            roles: false,
            members: true,
            edit: true,
            archive: false,
            banner: false,
            convert: false,
            unarchive: false,
            leave: true,
            read_only: false,
            move_thread: false,
            no_reactions: false,
            no_channel_mentions: false,
            no_group_mentions: false,
            flag: false,
            group_synced: false,
            guests_only_removable: false,
            remote_conversation: false,
            no_shared_team: false,
        };
        assert_eq!(live.details(0).rights, member_rights);
        // The server names the scheme's admin role on the membership.
        live.apply(&member("channel_user channel_admin", true));
        assert_eq!(
            live.details(0).rights,
            ChannelRights {
                roles: true,
                ..member_rights
            }
        );
        // A public channel: a team admin may make it private.
        live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
        live.apply(&member("channel_user", false));
        live.apply(&team("team_user", true));
        assert_eq!(
            live.details(0).rights,
            ChannelRights {
                roles: true,
                members: false,
                edit: false,
                archive: true,
                banner: false,
                convert: true,
                unarchive: true,
                leave: true,
                read_only: false,
                move_thread: false,
                no_reactions: false,
                no_channel_mentions: false,
                no_group_mentions: false,
                flag: false,
                group_synced: false,
                guests_only_removable: false,
                remote_conversation: false,
                no_shared_team: false,
            }
        );
        // A moderated channel: its scheme's member role has no
        // create_post, and channel_user's grant does not leak in.
        live.apply(&member("moderated_channel_user", false));
        live.apply(&roles(vec![role(
            "moderated_channel_user",
            &["manage_public_channel_members"],
        )]));
        assert!(live.details(0).rights.read_only);
        assert!(live.details(0).rights.no_reactions);
        assert!(live.details(0).rights.no_channel_mentions);
        assert_eq!(
            live.closed_note("c1").as_deref(),
            Some("This channel is read-only. Only members with permission can post here.")
        );
        live.apply(&member("channel_user", false));
        assert!(!live.details(0).rights.read_only);
        assert!(!live.details(0).rights.no_reactions);
        assert_eq!(live.closed_note("c1"), None);
        live.apply(&ChangeSet::Users(Arc::from(vec![User {
            id: "me".into(),
            roles: "system_user system_admin".into(),
            ..User::default()
        }])));
        assert_eq!(live.details(0).rights, ChannelRights::default());
        assert!(live.details(0).delete_others);
        // Town Square: not even a system admin leaves, archives or converts it.
        live.open(ChannelRow::new("c1", "Town Square", ChannelKind::Public).handle("town-square"));
        live.apply(&member("channel_user", false));
        let town = live.details(0).rights;
        assert!(!town.leave && !town.archive && !town.convert);
        assert!(town.edit && town.members);
    }

    #[test]
    fn move_thread_follows_the_server_settings_and_the_channel_kind() {
        let mut live = live();
        live.apply(&ChangeSet::Users(Arc::from(vec![User {
            id: "me".into(),
            roles: "system_user".into(),
            email: "ada@example.com".into(),
            ..User::default()
        }])));
        live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
        // Off unless the server has it on.
        assert!(!live.details(0).rights.move_thread);
        live.move_threads = Some(matty_api::capabilities::MoveThreads {
            allowed_email_domains: vec!["example.com".into()],
            ..Default::default()
        });
        assert!(live.details(0).rights.move_thread);
        live.open(ChannelRow::new("c2", "secret", ChannelKind::Private));
        assert!(!live.details(0).rights.move_thread);
        live.open(ChannelRow::new(
            "d1",
            "Ada",
            ChannelKind::Group { members: 3 },
        ));
        assert!(!live.details(0).rights.move_thread);
        if let Some(settings) = &mut live.move_threads {
            settings.from_group = true;
            settings.allowed_email_domains = vec!["elsewhere.test".into()];
        }
        // The user's address is outside the allowed domains.
        assert!(!live.details(0).rights.move_thread);
    }

    #[test]
    fn the_profile_card_names_system_and_channel_admins() {
        use crate::profile::AdminRole;
        let mut live = live();
        let person = |id: &str, roles: &str| User {
            id: id.into(),
            roles: roles.into(),
            ..User::default()
        };
        assert_eq!(
            live.profile(&person("a", "system_user system_admin")).role,
            Some(AdminRole::System)
        );
        assert_eq!(live.profile(&person("c", "system_user")).role, None);
        live.members = Some(Members {
            user_ids: vec!["c".into(), "m".into()],
            admins: ["c".to_owned()].into(),
        });
        assert_eq!(
            live.profile(&person("c", "system_user")).role,
            Some(AdminRole::Channel)
        );
        assert_eq!(live.profile(&person("m", "system_user")).role, None);
    }

    #[test]
    fn conversations_have_no_channel_rights() {
        let mut live = live();
        live.open(ChannelRow::new(
            "d1",
            "Ada",
            ChannelKind::Group { members: 3 },
        ));
        assert_eq!(live.details(0).rights, crate::channel::ChannelRights::NONE);
    }

    #[test]
    fn the_banner_counts_waiting_sends_across_channels() {
        let mut live = live();
        let outbox = |channel: &str, errors: &[Option<&str>]| ChangeSet::Outbox {
            channel_id: channel.into(),
            sends: errors
                .iter()
                .enumerate()
                .map(|(at, error)| matty_sync::Outgoing {
                    pending_post_id: format!("{channel}:{at}"),
                    channel_id: channel.into(),
                    last_error: error.map(str::to_owned),
                    ..Default::default()
                })
                .collect(),
        };
        assert_eq!(live.apply(&outbox("c1", &[None, None])).queued, Some(2));
        // A failed send waits for the user, not the connection.
        assert_eq!(
            live.apply(&outbox("c2", &[None, Some("no")])).queued,
            Some(3)
        );
        assert_eq!(live.apply(&outbox("c1", &[None, None])).queued, None);
        assert_eq!(live.apply(&outbox("c1", &[])).queued, Some(1));
    }

    #[test]
    fn the_launch_channel_opens_with_the_posts_sync_sent_before_its_row() {
        let mut live = live();
        live.open_early("c1".into());
        let posts = ChangeSet::Posts {
            channel_id: "c1".into(),
            posts: Arc::from(vec![matty_api::models::Post {
                id: "p1".into(),
                user_id: "ada".into(),
                message: "hello".into(),
                ..Default::default()
            }]),
        };
        assert_eq!(live.apply(&posts).channel, None);
        let model = live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
        assert!(!model.loading);
        assert_eq!(model.posts.len(), 1);
    }

    #[test]
    fn opening_another_channel_than_the_launch_one_drops_it() {
        let mut live = live();
        live.open_early("c1".into());
        live.apply(&ChangeSet::Posts {
            channel_id: "c1".into(),
            posts: Arc::from(vec![matty_api::models::Post {
                id: "p1".into(),
                ..Default::default()
            }]),
        });
        let model = live.open(ChannelRow::new("c2", "other", ChannelKind::Public));
        assert!(model.loading);
        assert!(live.early.is_none());
    }

    #[test]
    fn a_failed_send_reads_not_sent_until_it_goes_again() {
        let mut live = live();
        live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
        live.apply(&ChangeSet::Posts {
            channel_id: "c1".into(),
            posts: Arc::from(vec![matty_api::models::Post {
                id: "me:1".into(),
                pending_post_id: "me:1".into(),
                user_id: "ada".into(),
                ..Default::default()
            }]),
        });
        let outbox = |error: Option<&str>| ChangeSet::Outbox {
            channel_id: "c1".into(),
            sends: Arc::from(vec![matty_sync::Outgoing {
                pending_post_id: "me:1".into(),
                channel_id: "c1".into(),
                last_error: error.map(str::to_owned),
                ..Default::default()
            }]),
        };
        let shown = |update: Update| match update.channel {
            Some(ChannelUpdate::Patch { updated, .. }) => updated.first().cloned(),
            _ => None,
        };
        let failed = shown(live.apply(&outbox(Some("This channel is archived.")))).unwrap();
        assert_eq!(failed.status, crate::channel::PostStatus::Failed);
        assert_eq!(
            failed.not_sent.as_deref(),
            Some("This channel is archived.")
        );
        // Retry: queued again, so it reads "Sending…".
        assert_eq!(
            shown(live.apply(&outbox(None))).map(|post| post.status),
            Some(crate::channel::PostStatus::Pending)
        );
    }

    #[test]
    fn a_rename_reaches_the_open_channel() {
        let mut live = live();
        opened(&mut live);
        let renamed = |name: &str| ChangeSet::Channel {
            channel: Arc::new(Channel {
                id: "c1".into(),
                kind: "O".into(),
                display_name: name.into(),
                ..Channel::default()
            }),
            member: None,
        };
        assert_eq!(live.apply(&renamed("town")).renamed, None);
        assert_eq!(
            live.apply(&renamed("Town Hall")).renamed,
            Some("Town Hall".into())
        );
        assert_eq!(live.apply(&renamed("Town Hall")).renamed, None);
    }

    #[test]
    fn the_header_and_counts_follow_the_first_snapshot() {
        let mut live = live();
        opened(&mut live);
        let update = live.apply(&ChangeSet::Channel {
            channel: Arc::new(Channel {
                id: "c1".into(),
                header: "Ship it".into(),
                ..Channel::default()
            }),
            member: None,
        });
        assert_eq!(
            update.details,
            Some(Details {
                header: Some("Ship it".into()),
                purpose: None,
                created: None,
                members: 0,
                pinned: 1,
                files: 0,
                guests: 0,
                timezones: 0,
                rights: crate::channel::ChannelRights::default(),
                delete_others: false,
                bookmarks: None,
                apps: crate::apps::ChannelApps {
                    channel_id: "c1".into(),
                    ..Default::default()
                },
            })
        );
        let update = live.apply(&ChangeSet::Stats(Arc::new(ChannelStats {
            channel_id: "c1".into(),
            member_count: 12,
            pinnedpost_count: 4,
            ..ChannelStats::default()
        })));
        let details = update.details.unwrap();
        assert_eq!((details.members, details.pinned), (12, 4));
        // Another channel's counts are not this one's.
        let update = live.apply(&ChangeSet::Stats(Arc::new(ChannelStats {
            channel_id: "c2".into(),
            ..ChannelStats::default()
        })));
        assert_eq!(update.details, None);
    }

    /// While the socket was down, edits and deletes went unseen: once it
    /// drops or a catch-up finishes, kept channels and threads are
    /// forgotten, and opening one waits for sync's posts rather than
    /// showing an outdated or deleted post.
    #[test]
    fn a_reconnect_forgets_kept_channels_and_threads() {
        let post = |id: &str, root: &str| matty_api::models::Post {
            id: id.into(),
            channel_id: "c1".into(),
            user_id: "ada".into(),
            message: format!("post {id}"),
            root_id: root.into(),
            ..Default::default()
        };
        for change in [
            ChangeSet::Connection(Connection::Socket(
                matty_api::ws::ConnectionState::Connecting,
            )),
            ChangeSet::Connection(Connection::Resynced),
        ] {
            let mut live = live();
            live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
            live.apply(&ChangeSet::Posts {
                channel_id: "c1".into(),
                posts: Arc::from(vec![post("p1", "")]),
            });
            live.open_thread("p1");
            live.apply(&ChangeSet::Thread {
                root_id: "p1".into(),
                posts: Arc::from(vec![post("p1", ""), post("r1", "p1")]),
                older: false,
                failed: false,
            });
            live.close_thread();
            live.open(ChannelRow::new("c2", "random", ChannelKind::Public));
            live.apply(&change);
            let channel = live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
            assert!(
                channel.loading && channel.posts.is_empty(),
                "after {change:?} the channel showed kept posts"
            );
            assert!(
                live.open_thread("p1").is_none(),
                "after {change:?} the thread showed kept replies"
            );
        }
    }

    /// A channel opened again shows the messages it showed when it was
    /// left in the model the open returns, so its first frame has them
    /// rather than loading rows until sync sends its posts. Those posts,
    /// unchanged, then change nothing on screen. A channel never opened,
    /// or an unread one, which opens at its "New messages" line once sync
    /// places it, still waits for them.
    #[test]
    fn a_channel_opened_again_has_its_messages_at_once() {
        let posts = |channel: &str, ids: &[&str]| ChangeSet::Posts {
            channel_id: channel.into(),
            posts: Arc::from(
                ids.iter()
                    .map(|id| matty_api::models::Post {
                        id: (*id).into(),
                        channel_id: channel.into(),
                        user_id: "ada".into(),
                        message: format!("post {id}"),
                        ..Default::default()
                    })
                    .collect::<Vec<_>>(),
            ),
        };
        let ids = |model: &crate::channel::ChannelModel| -> Vec<String> {
            model.posts.iter().map(|post| post.id.to_string()).collect()
        };
        let mut live = live();
        let first = live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
        assert!(first.loading && first.posts.is_empty(), "never opened");
        live.apply(&posts("c1", &["p1", "p2"]));
        let other = live.open(ChannelRow::new("c2", "random", ChannelKind::Public));
        assert!(other.loading && other.posts.is_empty(), "never opened");
        live.apply(&posts("c2", &["q1"]));

        let again = live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
        assert!(!again.loading);
        assert_eq!(ids(&again), ["p1", "p2"]);
        // Sync's posts, the same: nothing to change on screen.
        let update = live.apply(&posts("c1", &["p1", "p2"]));
        assert!(
            !matches!(update.channel, Some(ChannelUpdate::Replace(_))),
            "the same posts replaced the transcript"
        );
        // One more since: it comes as an addition.
        let update = live.apply(&posts("c1", &["p1", "p2", "p3"]));
        assert!(matches!(update.channel, Some(ChannelUpdate::Patch { .. })));

        // Back to c2, unread now: it waits for sync, which places the line.
        let mut unread = ChannelRow::new("c2", "random", ChannelKind::Public);
        unread.unread = true;
        let waits = live.open(unread);
        assert!(
            waits.loading && waits.posts.is_empty(),
            "an unread channel waits"
        );
    }

    /// What [`Live::recent`] kept of a channel goes as soon as it may no
    /// longer be what the channel shows: a post in it edited, deleted,
    /// arrived, reacted to or pinned, or the user out of the channel. The
    /// channel then opens as one never opened, waiting for sync, rather
    /// than with a stale post.
    #[test]
    fn a_kept_channel_is_forgotten_when_it_changes() {
        let post = |id: &str| matty_api::models::Post {
            id: id.into(),
            channel_id: "c1".into(),
            user_id: "ada".into(),
            message: format!("post {id}"),
            ..Default::default()
        };
        let reopened = |change: ChangeSet| {
            let mut live = live();
            live.apply(&ChangeSet::Sidebar {
                team_id: "t1".into(),
                sections: Arc::from(vec![section(
                    "s1",
                    vec![channel("c1", "O", 0, 0), channel("c2", "O", 0, 0)],
                )]),
            });
            live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
            live.apply(&ChangeSet::Posts {
                channel_id: "c1".into(),
                posts: Arc::from(vec![post("p1"), post("p2")]),
            });
            live.open(ChannelRow::new("c2", "random", ChannelKind::Public));
            live.apply(&change);
            live.open(ChannelRow::new("c1", "town", ChannelKind::Public))
        };
        // Something elsewhere leaves it kept.
        let kept = reopened(ChangeSet::LeftChannel {
            channel_id: "c3".into(),
        });
        assert_eq!(kept.posts.len(), 2, "an unrelated change kept it");
        let edited = matty_api::models::Post {
            message: "edited".into(),
            edit_at: 1,
            ..post("p1")
        };
        let deleted = matty_api::models::Post {
            delete_at: 1,
            ..post("p2")
        };
        let arrived = Arc::new(matty_sync::Arrived {
            post: post("p3"),
            channel_type: "O".into(),
            channel_display_name: "town".into(),
            sender_name: "@ada".into(),
            team_display_name: String::new(),
            team_id: "t1".into(),
            mentioned: false,
            followed: false,
            channel_props: HashMap::new(),
            collapsed_threads: false,
        });
        let cases = [
            ("an edit", ChangeSet::PostChanged(Arc::new(edited))),
            ("a delete", ChangeSet::PostChanged(Arc::new(deleted))),
            ("a new post", ChangeSet::Arrived(arrived)),
            (
                "a reaction",
                ChangeSet::ReactionChanged {
                    reaction: Arc::new(matty_api::models::Reaction {
                        post_id: "p2".into(),
                        user_id: "ada".into(),
                        emoji_name: "tada".into(),
                        ..Default::default()
                    }),
                    added: true,
                },
            ),
            (
                "a pin",
                ChangeSet::PinCount {
                    channel_id: "c1".into(),
                    delta: 1,
                },
            ),
            (
                "leaving",
                ChangeSet::LeftChannel {
                    channel_id: "c1".into(),
                },
            ),
            (
                "a removal",
                ChangeSet::RemovedFromChannel {
                    channel_id: "c1".into(),
                    name: "town".into(),
                    remover_id: "ada".into(),
                },
            ),
            (
                "a sidebar without it (archived)",
                ChangeSet::Sidebar {
                    team_id: "t1".into(),
                    sections: Arc::from(vec![section("s1", vec![channel("c2", "O", 0, 0)])]),
                },
            ),
        ];
        for (what, change) in cases {
            let model = reopened(change);
            assert!(
                model.loading && model.posts.is_empty(),
                "after {what} the channel showed kept posts"
            );
        }
    }

    /// A channel opened again shows the member and pinned counts last heard
    /// for it in its first frame, rather than none until they are fetched
    /// again; a channel never opened has none.
    #[test]
    fn a_channel_opened_again_has_its_counts_at_once() {
        let mut live = live();
        let model = live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
        assert_eq!((model.members, model.pinned), (0, 0));
        let _ = live.apply(&ChangeSet::Stats(Arc::new(ChannelStats {
            channel_id: "c1".into(),
            member_count: 12,
            pinnedpost_count: 4,
            ..ChannelStats::default()
        })));
        let model = live.open(ChannelRow::new("c2", "random", ChannelKind::Public));
        assert_eq!(
            (model.members, model.pinned),
            (0, 0),
            "c2 was never counted"
        );
        let model = live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
        assert_eq!((model.members, model.pinned), (12, 4));
        // Fresh counts replace the remembered ones.
        let _ = live.apply(&ChangeSet::Stats(Arc::new(ChannelStats {
            channel_id: "c1".into(),
            member_count: 13,
            pinnedpost_count: 4,
            ..ChannelStats::default()
        })));
        assert_eq!(live.channel_model().map(|model| model.members), Some(13));
        let _ = live.open(ChannelRow::new("c2", "random", ChannelKind::Public));
        let model = live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
        assert_eq!(model.members, 13);
    }

    #[test]
    fn a_watched_header_change_notifies_even_in_a_muted_channel() {
        let arrived = matty_sync::Arrived {
            post: matty_api::models::Post {
                id: "p1".into(),
                channel_id: "c1".into(),
                user_id: "bob".into(),
                kind: "system_header_change".into(),
                message: "@bob updated the channel header to: On call: Ada".into(),
                ..Default::default()
            },
            channel_type: "O".into(),
            channel_display_name: "Ops".into(),
            sender_name: "@bob".into(),
            team_display_name: String::new(),
            team_id: String::new(),
            mentioned: false,
            followed: false,
            channel_props: Default::default(),
            collapsed_threads: false,
        };
        let user = matty_notify::UserPrefs::from_props("me", "", &HashMap::new());
        let mut arrival = Arrival::new(&arrived, "me", &user);
        arrival.channel.muted = true;
        assert!(arrival.header_change);
        let app = matty_notify::AppState {
            show_preview: true,
            ..Default::default()
        };
        assert!(arrival.decide(app.clone()).is_none());
        assert!(arrival.raised(true, false).decide(app.clone()).is_none());
        let shown = arrival.raised(true, true).decide(app);
        assert!(shown.is_some_and(|shown| shown.body.contains("On call: Ada")));
    }

    #[test]
    fn dnd_answers_each_person_once_and_never_an_automatic_answer() {
        let arrived = |user: &str, kind: &str, props: &str| matty_sync::Arrived {
            post: matty_api::models::Post {
                id: "p1".into(),
                channel_id: "dm".into(),
                user_id: user.into(),
                kind: kind.into(),
                props: serde_json::from_str(props).unwrap_or_default(),
                ..Default::default()
            },
            channel_type: "D".into(),
            channel_display_name: String::new(),
            sender_name: format!("@{user}"),
            team_display_name: String::new(),
            team_id: String::new(),
            mentioned: false,
            followed: false,
            channel_props: Default::default(),
            collapsed_threads: false,
        };
        let user = matty_notify::UserPrefs::from_props("me", "", &HashMap::new());
        let mut answered = std::collections::HashSet::new();
        let mut answers = |user_id: &str, kind: &str, props: &str, period: Option<i64>| {
            let arrival = Arrival::new(&arrived(user_id, kind, props), "me", &user);
            crate::dnd::answers(&arrival, period, &mut answered)
        };
        assert!(answers("bob", "", "{}", Some(1)));
        assert!(!answers("bob", "", "{}", Some(1)), "once a period");
        assert!(answers("bob", "", "{}", Some(2)), "again in the next");
        assert!(!answers("me", "", "{}", None));
        assert!(!answers("carol", "", r#"{"matty_auto_reply":true}"#, None));
        assert!(!answers("carol", "", r#"{"from_bot":"true"}"#, None));
        assert!(!answers("carol", "system_auto_responder", "{}", None));
        assert!(answers("carol", "", "{}", None));
    }

    #[test]
    fn a_join_counts_unless_it_adds_the_user() {
        let arrived = |kind: &str, added: &str| matty_sync::Arrived {
            post: matty_api::models::Post {
                id: "p1".into(),
                channel_id: "c1".into(),
                user_id: "bob".into(),
                kind: kind.into(),
                props: serde_json::from_str(&format!(r#"{{"addedUserId":"{added}"}}"#))
                    .unwrap_or_default(),
                ..Default::default()
            },
            channel_type: "O".into(),
            channel_display_name: "Ops".into(),
            sender_name: "@bob".into(),
            team_display_name: String::new(),
            team_id: String::new(),
            mentioned: false,
            followed: false,
            channel_props: Default::default(),
            collapsed_threads: false,
        };
        let user = matty_notify::UserPrefs::from_props("me", "", &HashMap::new());
        let joined =
            |kind: &str, added: &str| Arrival::new(&arrived(kind, added), "me", &user).joined;
        assert!(joined("system_join_channel", ""));
        assert!(joined("system_add_to_channel", "carol"));
        assert!(!joined("system_add_to_channel", "me"));
        assert!(!joined("system_leave_channel", ""));
        assert!(!joined("", ""));
    }

    #[test]
    fn typing_shows_names_and_runs_out() {
        let mut live = live();
        opened(&mut live);
        live.apply(&ChangeSet::Users(Arc::from(vec![User {
            id: "ada".into(),
            username: "ada".into(),
            ..User::default()
        }])));
        let typing = |user: &str, channel: &str| ChangeSet::Typing {
            user_id: user.into(),
            channel_id: channel.into(),
            parent_id: String::new(),
        };
        assert_eq!(
            live.apply(&typing("ada", "c1")).typing,
            Some(vec!["ada".into()])
        );
        assert_eq!(live.apply(&typing("me", "c1")).typing, None);
        let elsewhere = live.apply(&typing("bob", "c2"));
        assert_eq!(elsewhere.typing, None);
        // The sidebar hears of every channel, the open one too.
        assert_eq!(
            elsewhere.channel_typing,
            Some(HashMap::from([
                ("c1".into(), vec!["ada".into()]),
                ("c2".into(), vec!["Someone".into()]),
            ]))
        );
        // Bob's message landing where the user isn't looking ends it there.
        let landed = live.apply(&ChangeSet::Arrived(Arc::new(matty_sync::Arrived {
            post: matty_api::models::Post {
                id: "p9".into(),
                channel_id: "c2".into(),
                user_id: "bob".into(),
                ..Default::default()
            },
            channel_type: "O".into(),
            channel_display_name: String::new(),
            sender_name: "@bob".into(),
            team_display_name: String::new(),
            team_id: String::new(),
            mentioned: false,
            followed: false,
            channel_props: Default::default(),
            collapsed_threads: false,
        })));
        assert_eq!(
            landed.channel_typing,
            Some(HashMap::from([("c1".into(), vec!["ada".into()])]))
        );
        live.apply(&typing("bob", "c2"));
        assert_eq!(live.expire_typing(Instant::now()), (None, None, None));
        assert_eq!(
            live.expire_typing(Instant::now() + TYPING_FOR),
            (Some(Vec::new()), None, Some(HashMap::new()))
        );
        assert!(!live.is_typing());
    }

    #[test]
    fn typing_a_reply_shows_in_the_open_thread_only() {
        let mut live = live();
        opened(&mut live);
        let reply = |user: &str, root: &str| ChangeSet::Typing {
            user_id: user.into(),
            channel_id: "c1".into(),
            parent_id: root.into(),
        };
        // No thread open: nothing shows, not even in the channel.
        let update = live.apply(&reply("ada", "r1"));
        assert_eq!((update.typing, update.thread_typing), (None, None));
        live.open_thread("r1");
        let update = live.apply(&reply("ada", "r1"));
        assert_eq!(update.typing, None);
        assert_eq!(update.thread_typing, Some(vec!["Someone".into()]));
        assert_eq!(live.apply(&reply("bob", "r2")).thread_typing, None);
        assert_eq!(live.apply(&reply("me", "r1")).thread_typing, None);
        assert!(live.is_typing());
        assert_eq!(
            live.expire_typing(Instant::now() + TYPING_FOR).1,
            Some(Vec::new())
        );
        // Their reply landing ends it at once.
        live.apply(&reply("ada", "r1"));
        let landed = live.apply(&ChangeSet::Thread {
            root_id: "r1".into(),
            posts: Arc::from(vec![
                matty_api::models::Post {
                    id: "r1".into(),
                    user_id: "bob".into(),
                    create_at: 1,
                    ..Default::default()
                },
                matty_api::models::Post {
                    id: "r2".into(),
                    root_id: "r1".into(),
                    user_id: "ada".into(),
                    create_at: 2,
                    ..Default::default()
                },
            ]),
            older: false,
            failed: false,
        });
        assert_eq!(landed.thread_typing, Some(Vec::new()));
        live.apply(&reply("ada", "r1"));
        live.close_thread();
        assert!(!live.is_typing());
    }

    #[test]
    fn browse_marks_joined_channels_and_a_join_opens_once_in_the_sidebar() {
        let mut live = live();
        let sidebar = |channels| ChangeSet::Sidebar {
            team_id: "t1".into(),
            sections: Arc::from(vec![section("c", channels)]),
        };
        live.apply(&sidebar(vec![channel("town", "O", 0, 0)]));
        live.apply(&ChangeSet::Unreads {
            teams: Arc::from(vec![team("t1")]),
        });
        let public = |id: &str, name: &str| Channel {
            id: id.into(),
            display_name: name.into(),
            ..Channel::default()
        };
        let update = live.apply(&ChangeSet::Directory {
            team_id: "t1".into(),
            channels: Arc::from(vec![
                public("town", "Town Square"),
                public("design", "Design"),
            ]),
            members: Arc::new(HashMap::from([("design".to_string(), 9)])),
        });
        let rows = update.directory.unwrap();
        assert_eq!(
            rows.iter()
                .map(|row| (row.name.as_ref(), row.members, row.joined))
                .collect::<Vec<_>>(),
            [("Design", 9, false), ("Town Square", 0, true)]
        );

        // Ready comes ahead of the sidebar that shows the channel.
        let update = live.apply(&ChangeSet::ChannelReady {
            channel_id: "design".into(),
        });
        assert_eq!(update.ready, None);
        let update = live.apply(&sidebar(vec![
            channel("town", "O", 0, 0),
            channel("design", "O", 0, 0),
        ]));
        assert_eq!(update.ready.as_deref(), Some("design"));
        assert_eq!(
            live.apply(&sidebar(vec![channel("design", "O", 0, 0)]))
                .ready,
            None
        );
    }

    #[test]
    fn people_list_the_user_as_you_and_leave_out_bots() {
        let mut live = live();
        live.apply(&ChangeSet::Unreads {
            teams: Arc::from(vec![team("t1")]),
        });
        let person = |id: &str, bot: bool| User {
            id: id.into(),
            username: id.into(),
            is_bot: bot,
            ..User::default()
        };
        let update = live.apply(&ChangeSet::People {
            team_id: "t1".into(),
            users: Arc::from(vec![
                person("me", false),
                person("zed", false),
                person("bot", true),
                person("ada", false),
            ]),
        });
        let people = update.people.unwrap();
        let names: Vec<_> = people.iter().map(|p| p.username.to_string()).collect();
        assert_eq!(names, ["ada", "me", "zed"]);
        // The user can message themselves, named as the web app names them.
        assert_eq!(people[1].display_name.as_ref(), "me (you)");
    }

    #[test]
    fn a_message_edited_after_the_last_visit_says_so() {
        let mut live = live();
        live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
        live.viewed_before = Some(25);
        let post = |id: &str, user: &str, at: i64, edited: i64| matty_api::models::Post {
            id: id.into(),
            channel_id: "c1".into(),
            user_id: user.into(),
            message: id.into(),
            create_at: at,
            edit_at: edited,
            ..Default::default()
        };
        let Some(ChannelUpdate::Replace(model)) = live
            .apply(&ChangeSet::Posts {
                channel_id: "c1".into(),
                posts: Arc::from(vec![
                    post("seen-then-edited", "bob", 10, 30),
                    post("edited-before", "bob", 11, 20),
                    post("new", "bob", 30, 40),
                    post("mine", live.me.0.as_str(), 12, 30),
                ]),
            })
            .channel
        else {
            panic!("the channel shows");
        };
        let marked: Vec<&str> = model
            .posts
            .iter()
            .filter(|post| post.edited_since_read)
            .map(|post| post.id.as_ref())
            .collect();
        assert_eq!(marked, ["seen-then-edited"]);
    }

    /// Marked unread while open, here or on another device: the line moves
    /// to the first message after the new mark.
    #[test]
    fn marking_the_open_channel_unread_draws_the_line() {
        let mut live = live();
        live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
        let post = |id: &str, at: i64| matty_api::models::Post {
            id: id.into(),
            channel_id: "c1".into(),
            user_id: "bob".into(),
            message: id.into(),
            create_at: at,
            ..Default::default()
        };
        let Some(ChannelUpdate::Replace(model)) = live
            .apply(&ChangeSet::Posts {
                channel_id: "c1".into(),
                posts: Arc::from(vec![post("p1", 10), post("p2", 20), post("p3", 30)]),
            })
            .channel
        else {
            panic!("the channel shows");
        };
        assert_eq!(model.first_unread, None, "read when it opened");
        let marked = |channel: &str| ChangeSet::MarkedUnread {
            channel_id: channel.into(),
            last_viewed_at: 19,
        };
        assert_eq!(live.apply(&marked("c2")).channel, None, "another channel");
        let Some(ChannelUpdate::Replace(model)) = live.apply(&marked("c1")).channel else {
            panic!("the line comes with a whole model");
        };
        assert_eq!(model.first_unread, Some(1));
    }

    /// The "New messages" line goes above the first message someone else
    /// sent after the user last viewed the channel, and stays there while
    /// it is open.
    #[test]
    fn an_unread_channel_opens_with_the_new_messages_line() {
        let mut live = live();
        let mut unread = channel("c1", "O", 2, 0);
        unread.last_viewed_at = 20;
        live.apply(&ChangeSet::Sidebar {
            team_id: "t1".into(),
            sections: Arc::from(vec![section("c", vec![unread])]),
        });
        live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
        let post = |id: &str, user: &str, at: i64| matty_api::models::Post {
            id: id.into(),
            channel_id: "c1".into(),
            user_id: user.into(),
            message: id.into(),
            create_at: at,
            ..Default::default()
        };
        let posts = |list: Vec<matty_api::models::Post>| ChangeSet::Posts {
            channel_id: "c1".into(),
            posts: Arc::from(list),
        };
        // Only unread messages so far: no line without one seen above it.
        let Some(ChannelUpdate::Replace(model)) =
            live.apply(&posts(vec![post("p3", "ada", 30)])).channel
        else {
            panic!("the channel shows");
        };
        assert_eq!(model.first_unread, None);
        let seen = vec![
            post("p1", "ada", 10),
            post("p2", "ada", 30),
            post("p3", "ada", 40),
        ];
        let Some(ChannelUpdate::Replace(model)) = live.apply(&posts(seen.clone())).channel else {
            panic!("the line comes with a whole model");
        };
        assert_eq!(model.first_unread, Some(1));
        assert!(
            !model.posts[1].continues,
            "below the line the author shows again"
        );
        // Viewing the channel moves the server's mark, not the line.
        let mut more = seen;
        more.push(post("p4", "ada", 50));
        let update = live.apply(&posts(more)).channel;
        assert!(
            matches!(update, Some(ChannelUpdate::Patch { .. })),
            "{update:?}"
        );
    }

    #[test]
    fn the_unread_digest_keeps_the_channel_order_it_asked_for() {
        let mut live = live();
        let post = |id: &str, channel: &str, at: i64| matty_api::models::Post {
            id: id.into(),
            channel_id: channel.into(),
            user_id: "ada".into(),
            message: "news".into(),
            create_at: at,
            ..Default::default()
        };
        live.show_unreads(vec!["b".into(), "a".into()]);
        let asked = matty_sync::Listing::Unreads {
            channel_ids: vec!["b".into(), "a".into()],
            collapsed_threads: false,
        };
        // Channel by channel, oldest first within each, as sync sends them;
        // never re-sorted newest first like the other listings.
        let shown = live
            .apply(&ChangeSet::Listing {
                listing: asked,
                posts: Arc::from(vec![
                    post("b1", "b", 1),
                    post("b2", "b", 5),
                    post("a1", "a", 3),
                ]),
            })
            .listing;
        let Some(crate::right_pane::RightPaneContent::Unreads(posts)) = shown else {
            panic!("expected the unread digest, got {shown:?}");
        };
        let ids: Vec<&str> = posts.iter().map(|item| item.post.id.as_ref()).collect();
        assert_eq!(ids, ["b1", "b2", "a1"]);
    }

    #[test]
    fn a_listed_post_follows_its_edit_and_delete_from_any_channel() {
        let mut live = live();
        live.apply(&ChangeSet::Unreads {
            teams: Arc::from(vec![team("t1")]),
        });
        let post = |id: &str, message: &str| matty_api::models::Post {
            id: id.into(),
            channel_id: "elsewhere".into(),
            user_id: "bob".into(),
            message: message.into(),
            ..Default::default()
        };
        live.show_mentions();
        let Some((listing, _)) = live.listing.clone() else {
            panic!("the mentions listing is asked for");
        };
        live.apply(&ChangeSet::Listing {
            listing,
            posts: Arc::from(vec![post("p1", "@ada budget"), post("p2", "@ada lunch")]),
        });
        let bodies = |update: Update| match update.listing {
            Some(crate::right_pane::RightPaneContent::Mentions(posts)) => posts
                .iter()
                .map(|listed| listed.post.body.to_string())
                .collect::<Vec<_>>(),
            other => panic!("expected the mentions listing, got {other:?}"),
        };
        let edited = live.apply(&ChangeSet::PostChanged(Arc::new(post(
            "p1",
            "@ada budget for Q3",
        ))));
        assert_eq!(bodies(edited), ["@ada budget for Q3", "@ada lunch"]);
        let thumbs = |added: bool| ChangeSet::ReactionChanged {
            reaction: Arc::new(matty_api::models::Reaction {
                user_id: "bob".into(),
                post_id: "p1".into(),
                emoji_name: "+1".into(),
                create_at: 5,
            }),
            added,
        };
        let reactions = |update: Update| match update.listing {
            Some(crate::right_pane::RightPaneContent::Mentions(posts)) => {
                posts[0].post.reactions.len()
            }
            other => panic!("expected the mentions listing, got {other:?}"),
        };
        assert_eq!(reactions(live.apply(&thumbs(true))), 1);
        assert_eq!(reactions(live.apply(&thumbs(false))), 0);
        let deleted = live.apply(&ChangeSet::PostChanged(Arc::new(matty_api::models::Post {
            delete_at: 9,
            ..post("p2", "")
        })));
        assert_eq!(bodies(deleted), ["@ada budget for Q3"]);
        let unlisted = live.apply(&ChangeSet::PostChanged(Arc::new(post("p9", "other"))));
        assert_eq!(unlisted.listing, None);
    }

    #[test]
    fn listings_show_once_loaded_and_unsaving_drops_a_saved_post() {
        let mut live = live();
        live.apply(&ChangeSet::Unreads {
            teams: Arc::from(vec![team("t1")]),
        });
        let post = |id: &str| matty_api::models::Post {
            id: id.into(),
            channel_id: "elsewhere".into(),
            user_id: "ada".into(),
            message: "keep this".into(),
            ..Default::default()
        };
        live.apply(&ChangeSet::Saved(Arc::from(vec![
            "p1".to_string(),
            "p2".to_string(),
        ])));
        assert!(live.is_saved("p1"));
        live.show_saved();
        // A listing the pane no longer asks for is ignored.
        let other = live.apply(&ChangeSet::Listing {
            listing: matty_sync::Listing::Pinned {
                channel_id: "town".into(),
            },
            posts: Arc::from(vec![post("p9")]),
        });
        assert_eq!(other.listing, None);
        let shown = live
            .apply(&ChangeSet::Listing {
                listing: matty_sync::Listing::Saved,
                posts: Arc::from(vec![post("p1"), post("p2")]),
            })
            .listing;
        let Some(crate::right_pane::RightPaneContent::Saved(posts)) = shown else {
            panic!("expected the saved listing, got {shown:?}");
        };
        assert_eq!(posts.len(), 2);
        assert!(posts[0].post.saved);
        let shown = live
            .apply(&ChangeSet::Saved(Arc::from(vec!["p2".to_string()])))
            .listing;
        let Some(crate::right_pane::RightPaneContent::Saved(posts)) = shown else {
            panic!("expected the saved listing, got {shown:?}");
        };
        assert_eq!(
            posts.iter().map(|p| p.post.id.as_ref()).collect::<Vec<_>>(),
            ["p2"]
        );
    }

    #[test]
    fn unpinning_a_listed_post_reloads_the_pinned_listing() {
        let mut live = live();
        let post = |id: &str, pinned: bool| matty_api::models::Post {
            id: id.into(),
            channel_id: "c1".into(),
            is_pinned: pinned,
            ..Default::default()
        };
        live.show_pinned("c1");
        let pinned = matty_sync::Listing::Pinned {
            channel_id: "c1".into(),
        };
        live.apply(&ChangeSet::Listing {
            listing: pinned,
            posts: Arc::from(vec![post("p1", true)]),
        });
        assert!(!live.pins_changed("c1", &[post("p1", true), post("p2", false)]));
        assert!(live.pins_changed("c1", &[post("p1", false)]));
        assert!(live.pins_changed("c1", &[post("p2", true)]));
        assert!(!live.pins_changed("c2", &[post("p2", true)]));
    }

    #[test]
    fn more_search_results_add_to_the_first_page() {
        let mut live = live();
        live.apply(&ChangeSet::Unreads {
            teams: Arc::from(vec![team("t1")]),
        });
        let hit = |id: &str| matty_api::models::Post {
            id: id.into(),
            channel_id: "c1".into(),
            ..Default::default()
        };
        live.search("lunch");
        assert!(
            live.search_more().is_none(),
            "nothing to page before results"
        );
        let first = live
            .apply(&ChangeSet::Search {
                terms: "lunch".into(),
                page: 0,
                posts: Arc::from(vec![hit("p1"), hit("p2")]),
                more: true,
                files: Arc::from(vec![matty_api::models::FileInfo {
                    id: "f1".into(),
                    user_id: "ada".into(),
                    post_id: "p9".into(),
                    channel_id: "c1".into(),
                    name: "plan.pdf".into(),
                    size: 2048,
                    ..Default::default()
                }]),
                archived: Arc::default(),
            })
            .search
            .unwrap();
        assert!(first.more && !first.loading_more);
        // Found files come with the first page, under where they were posted.
        let [found] = first.files.as_slice() else {
            panic!("expected one found file, got {:?}", first.files);
        };
        assert_eq!(
            (found.file.name.as_ref(), found.post_id.as_ref()),
            ("plan.pdf", "p9")
        );
        assert_eq!(live.file_name("f1").as_deref(), Some("plan.pdf"));
        let asked = live.search_more().unwrap();
        assert!(asked.loading_more);
        assert!(live.search_more().is_none(), "one page at a time");
        let model = live
            .apply(&ChangeSet::Search {
                terms: "lunch".into(),
                page: 1,
                posts: Arc::from(vec![hit("p2"), hit("p3")]),
                more: false,
                files: Arc::from(Vec::new()),
                archived: Arc::default(),
            })
            .search
            .unwrap();
        assert_eq!(
            model
                .results
                .iter()
                .map(|r| r.post.id.as_ref())
                .collect::<Vec<_>>(),
            ["p1", "p2", "p3"]
        );
        assert!(!model.more && !model.loading_more);
    }

    #[test]
    fn mention_terms_take_groups_but_leave_out_channel_wide_mentions() {
        let keys = matty_notify::MentionKeys {
            username: "ada".into(),
            first_name: Some("Ada".into()),
            channel_wide: true,
            keywords: vec!["deploy".into()],
            groups: vec!["developers".into()],
            ..Default::default()
        };
        assert_eq!(mention_terms(&keys), "@ada Ada deploy @developers");
    }

    #[test]
    fn search_results_name_their_channel_and_ignore_older_searches() {
        let mut live = live();
        live.apply(&ChangeSet::Sidebar {
            team_id: "t1".into(),
            sections: Arc::from(vec![section("c", vec![channel("town", "O", 0, 0)])]),
        });
        live.apply(&ChangeSet::Unreads {
            teams: Arc::from(vec![team("t1")]),
        });
        live.search("lunch");
        let hit = |id: &str, channel: &str| matty_api::models::Post {
            id: id.into(),
            channel_id: channel.into(),
            user_id: "ada".into(),
            message: "lunch?".into(),
            ..Default::default()
        };
        let stale = live.apply(&ChangeSet::Search {
            page: 0,
            more: false,
            terms: "lunc".into(),
            posts: Arc::from(vec![hit("p0", "town")]),
            files: Arc::from(Vec::new()),
            archived: Arc::default(),
        });
        assert_eq!(stale.search, None);
        let model = live
            .apply(&ChangeSet::Search {
                page: 0,
                more: false,
                terms: "lunch".into(),
                posts: Arc::from(vec![hit("p1", "town"), hit("p2", "elsewhere")]),
                files: Arc::from(Vec::new()),
                archived: Arc::default(),
            })
            .search
            .unwrap();
        assert!(!model.searching);
        assert_eq!(
            model
                .results
                .iter()
                .map(|r| (r.post.id.as_ref(), r.channel_name.as_ref()))
                .collect::<Vec<_>>(),
            [("p1", "town"), ("p2", "Another channel")]
        );
        // Names arriving later redraw the results.
        let update = live.apply(&ChangeSet::Users(Arc::from(vec![User {
            id: "ada".into(),
            username: "ada".into(),
            ..User::default()
        }])));
        assert_eq!(
            update.search.unwrap().results[0].post.author.as_ref(),
            "ada"
        );
        // With a second team, each result of a search of all teams names
        // its team; a reply or a root with replies reads "Thread in", as
        // in Mattermost.
        live.apply(&ChangeSet::Unreads {
            teams: Arc::from(vec![team("t1"), team("t2")]),
        });
        live.set_search_all_teams(true);
        let reply = matty_api::models::Post {
            root_id: "p1".into(),
            ..hit("p3", "town")
        };
        let model = live
            .apply(&ChangeSet::Search {
                page: 0,
                more: false,
                terms: "lunch".into(),
                posts: Arc::from(vec![hit("p1", "town"), reply]),
                files: Arc::from(Vec::new()),
                archived: Arc::default(),
            })
            .search
            .unwrap();
        assert_eq!(
            model
                .results
                .iter()
                .map(|r| r.channel_name.as_ref())
                .collect::<Vec<_>>(),
            ["town · Team t1", "Thread in town · Team t1"]
        );
        // Kept to This team, the results need not name it (#2169).
        live.set_search_all_teams(false);
        let names = live.search_model().map(|model| {
            model
                .results
                .iter()
                .map(|r| r.channel_name.to_string())
                .collect::<Vec<_>>()
        });
        assert_eq!(live.team(), Some("t1"));
        assert_eq!(
            names.as_deref(),
            Some(&["town".to_owned(), "Thread in town".to_owned()][..])
        );
    }

    #[test]
    fn notification_preferences_round_trip_through_notify_props() {
        use crate::channel::{ChannelNotifications, NotifyLevel};
        let member = ChannelMember {
            notify_props: HashMap::from([
                ("desktop".to_string(), "mention".to_string()),
                ("push".to_string(), "none".to_string()),
                ("mark_unread".to_string(), "mention".to_string()),
                ("ignore_channel_mentions".to_string(), "on".to_string()),
                ("channel_auto_follow_threads".to_string(), "on".to_string()),
                ("desktop_threads".to_string(), "mention".to_string()),
                ("push_threads".to_string(), "all".to_string()),
                ("desktop_sound".to_string(), "off".to_string()),
                (
                    "desktop_notification_sound".to_string(),
                    "Crackle".to_string(),
                ),
            ]),
            ..ChannelMember::default()
        };
        let (muted, prefs) = notifications(&member);
        assert!(muted);
        assert_eq!(
            prefs,
            ChannelNotifications {
                desktop: NotifyLevel::Mentions,
                mobile: NotifyLevel::None,
                ignore_channel_mentions: true,
                mark_unread_mentions_only: true,
                auto_follow_threads: true,
                desktop_threads: Some(false),
                mobile_threads: Some(true),
                sound: Some(false),
                sound_name: Some(matty_notify::Sound::from_prop(Some("Crackle"))),
            }
        );
        let props = notify_props(muted, &prefs);
        assert_eq!(
            notifications(&ChannelMember {
                notify_props: props,
                ..ChannelMember::default()
            }),
            (muted, prefs)
        );
        let (muted, prefs) = notifications(&ChannelMember::default());
        assert!(!muted);
        assert_eq!(prefs, ChannelNotifications::default());
    }

    #[test]
    fn upload_progress_reaches_the_tray_and_the_file_id_the_post() {
        use crate::attachments::{AttachmentStatus, UploadSource};
        let mut live = live();
        let job = UploadJob::new("c1", "notes.txt", UploadSource::Path("notes.txt".into()));
        live.track_upload("upload-1", job);
        let files = ["upload-1".into()];
        assert!(!live.can_take_files(&files, false));
        live.queue_upload("upload-1", "notes.txt".into());
        assert!(live.can_take_files(&files, false));
        assert!(!live.can_take_files(&files, true));
        let update = live.apply(&ChangeSet::Upload {
            upload_id: "upload-1".into(),
            state: UploadState::Sending(0.5),
        });
        assert_eq!(
            update.upload,
            Some(("upload-1".into(), AttachmentStatus::Uploading(0.5)))
        );
        let update = live.apply(&ChangeSet::Upload {
            upload_id: "upload-1".into(),
            state: UploadState::Done {
                file_id: "f1".into(),
            },
        });
        assert_eq!(
            update.upload,
            Some(("upload-1".into(), AttachmentStatus::Ready))
        );
        assert!(live.can_take_files(&files, true));
        assert_eq!(live.take_files(&files).0, vec!["f1"]);
        // It left with the post; a late report changes nothing.
        let update = live.apply(&ChangeSet::Upload {
            upload_id: "upload-1".into(),
            state: UploadState::Failed("gone".into()),
        });
        assert_eq!(update.upload, None);
    }

    #[test]
    fn a_stored_draft_reaches_the_window_with_its_files() {
        let mut live = live();
        let draft = matty_api::models::Draft {
            channel_id: "c1".into(),
            root_id: "r1".into(),
            message: "later".into(),
            file_ids: vec!["f1".into()],
            ..Default::default()
        };
        let update = live.apply(&ChangeSet::Draft {
            channel_id: "c1".into(),
            root_id: "r1".into(),
            draft: Some(Arc::new(draft)),
            saved_here: false,
        });
        let (key, stored) = update.draft.unwrap();
        assert_eq!(key, crate::composer_draft::DraftKey::thread("c1", "r1"));
        assert_eq!(stored.unwrap().message, "later");
        // Its file comes back as a finished upload a send can carry.
        let upload = live.draft_upload("c1", "f1");
        assert!(upload.is_ready());
        assert_eq!(live.file_ids(std::slice::from_ref(&upload.id)), ["f1"]);
        assert_eq!(live.take_files(&[upload.id]).0, ["f1"]);
    }

    /// Sync answers a composer's save a moment later, when the user may have
    /// typed more: only drafts from elsewhere reach the window.
    #[test]
    fn a_saves_own_answer_never_reaches_the_composer() {
        let mut live = live();
        let mut draft = |saved_here| {
            live.apply(&ChangeSet::Draft {
                channel_id: "c1".into(),
                root_id: String::new(),
                draft: Some(Arc::new(matty_api::models::Draft {
                    message: "half".into(),
                    ..Default::default()
                })),
                saved_here,
            })
            .draft
        };
        assert!(draft(true).is_none());
        assert!(draft(false).is_some());
    }

    #[test]
    fn a_failed_load_is_the_open_channels_until_it_loads() {
        let mut live = live();
        let failed = |id: &str| {
            ChangeSet::Connection(Connection::ChannelFailed {
                channel_id: id.into(),
                error: "500".into(),
            })
        };
        live.open(ChannelRow::new("c1", "c1", ChannelKind::Public));
        assert_eq!(live.apply(&failed("c2")).posts_failed, None);
        assert_eq!(live.apply(&failed("c1")).posts_failed, Some(true));
        assert!(live.posts_failed());
        let loaded = ChangeSet::Connection(Connection::ChannelLoaded {
            channel_id: "c1".into(),
        });
        assert_eq!(live.apply(&loaded).posts_failed, Some(false));
        live.apply(&failed("c1"));
        live.open(ChannelRow::new("c2", "c2", ChannelKind::Public));
        assert!(!live.posts_failed(), "another channel starts afresh");
    }

    #[test]
    fn a_removed_upload_is_forgotten() {
        use crate::attachments::UploadSource;
        let mut live = live();
        let job = UploadJob::new("c1", "notes.txt", UploadSource::Path("notes.txt".into()));
        live.track_upload("upload-1", job);
        live.cancel_upload("upload-1");
        assert!(live.upload_job("upload-1").is_none());
        assert!(live.take_files(&["upload-1".into()]).0.is_empty());
    }

    #[test]
    fn a_preview_fills_its_file_on_screen() {
        let mut live = live();
        live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
        let mut post = matty_api::models::Post {
            id: "p1".into(),
            user_id: "ada".into(),
            ..Default::default()
        };
        post.metadata.files.push(matty_api::models::FileInfo {
            id: "f1".into(),
            name: "menu.png".into(),
            ..Default::default()
        });
        live.apply(&ChangeSet::Posts {
            channel_id: "c1".into(),
            posts: Arc::from(vec![post]),
        });
        assert!(live.asked_thumbnails.contains("f1"));
        let update = live.apply(&ChangeSet::Image {
            file_id: "f1".into(),
            size: ImageSize::Preview,
            bytes: Arc::from(&b"png"[..]),
            content_type: "image/png".into(),
        });
        let Some(ChannelUpdate::Patch { updated, .. }) = update.channel else {
            panic!("expected a patch, got {:?}", update.channel);
        };
        assert!(updated[0].files[0].preview.is_some());
        // A small thumbnail that comes later, as for a search result, does
        // not replace the sharper preview on the tile.
        let update = live.apply(&ChangeSet::Image {
            file_id: "f1".into(),
            size: ImageSize::Thumbnail,
            bytes: Arc::from(&b"png"[..]),
            content_type: "image/png".into(),
        });
        assert!(update.channel.is_none());
    }

    #[test]
    fn an_image_the_server_will_not_give_shows_as_missing() {
        let mut live = live();
        live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
        let mut post = matty_api::models::Post {
            id: "p1".into(),
            user_id: "ada".into(),
            ..Default::default()
        };
        post.metadata.files.push(matty_api::models::FileInfo {
            id: "f1".into(),
            name: "menu.png".into(),
            ..Default::default()
        });
        live.apply(&ChangeSet::Posts {
            channel_id: "c1".into(),
            posts: Arc::from(vec![post]),
        });
        let update = live.apply(&ChangeSet::ImageMissing {
            file_id: "f1".into(),
            size: ImageSize::Preview,
        });
        let Some(ChannelUpdate::Patch { updated, .. }) = update.channel else {
            panic!("expected a patch, got {:?}", update.channel);
        };
        assert!(updated[0].files[0].missing);
        assert!(matches!(
            updated[0].files[0].shown_as(),
            crate::attachments::Shown::Missing
        ));
        // The image coming after all puts the tile back.
        let update = live.apply(&ChangeSet::Image {
            file_id: "f1".into(),
            size: ImageSize::Preview,
            bytes: Arc::from(&b"png"[..]),
            content_type: "image/png".into(),
        });
        let Some(ChannelUpdate::Patch { updated, .. }) = update.channel else {
            panic!("expected a patch, got {:?}", update.channel);
        };
        assert!(!updated[0].files[0].missing);
    }

    #[test]
    fn a_preview_fills_its_file_in_the_open_thread() {
        let mut live = live();
        let mut root = matty_api::models::Post {
            id: "root".into(),
            channel_id: "c1".into(),
            user_id: "ada".into(),
            ..Default::default()
        };
        root.metadata.files.push(matty_api::models::FileInfo {
            id: "f1".into(),
            name: "menu.png".into(),
            ..Default::default()
        });
        live.open_thread("root");
        let model = live
            .apply(&ChangeSet::Thread {
                root_id: "root".into(),
                posts: Arc::from(vec![root]),
                older: false,
                failed: false,
            })
            .thread
            .unwrap();
        assert!(model.root.files[0].preview.is_none());
        assert!(live.asked_thumbnails.contains("f1"), "the pane asks for it");
        let image = |id: &str| ChangeSet::Image {
            file_id: id.into(),
            size: ImageSize::Preview,
            bytes: Arc::from(&b"png"[..]),
            content_type: "image/png".into(),
        };
        let model = live
            .apply(&image("f1"))
            .thread
            .expect("the thread shows it");
        assert!(model.root.files[0].preview.is_some());
        // An image the thread does not show leaves it alone.
        assert!(live.apply(&image("f2")).thread.is_none());
    }

    #[test]
    fn a_link_previews_image_is_fetched_and_shown() {
        let mut live = live();
        live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
        let mut post = matty_api::models::Post {
            id: "p1".into(),
            user_id: "ada".into(),
            message: "https://example.com/post".into(),
            ..Default::default()
        };
        post.metadata.embeds.push(matty_api::models::PostEmbed {
            kind: matty_api::models::EmbedKind::OpenGraph,
            url: "https://example.com/post".into(),
            data: Some(serde_json::json!({
                "title": "A post",
                "images": [{ "secure_url": "https://example.com/og.png" }],
            })),
        });
        post.metadata.images.insert(
            "https://example.com/og.png".into(),
            matty_api::models::PostImage {
                width: 1200,
                height: 630,
                ..Default::default()
            },
        );
        live.apply(&ChangeSet::Posts {
            channel_id: "c1".into(),
            posts: Arc::from(vec![post]),
        });
        assert!(live.remote_images.asked("https://example.com/og.png"));
        let update = live.apply(&ChangeSet::RemoteImage {
            url: "https://example.com/og.png".into(),
            bytes: Arc::from(&b"\x89PNG\r\n\x1a\n"[..]),
            content_type: "image/png".into(),
        });
        let Some(ChannelUpdate::Patch { updated, .. }) = update.channel else {
            panic!("expected a patch, got {:?}", update.channel);
        };
        let image = updated[0].embeds[0].image().unwrap();
        assert_eq!((image.width, image.height), (1200, 630));
        assert!(image.loaded.is_some());
    }

    #[test]
    fn with_ask_on_a_link_previews_image_waits_for_a_click() {
        let mut live = live();
        let _ = live.set_ask_remote_images(true, &[]);
        live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
        let mut post = matty_api::models::Post {
            id: "p1".into(),
            user_id: "ada".into(),
            message: "https://example.com/post".into(),
            ..Default::default()
        };
        post.metadata.embeds.push(matty_api::models::PostEmbed {
            kind: matty_api::models::EmbedKind::Image,
            url: "https://example.com/og.png".into(),
            data: None,
        });
        post.metadata.images.insert(
            "https://example.com/og.png".into(),
            matty_api::models::PostImage {
                width: 1200,
                height: 630,
                ..Default::default()
            },
        );
        live.apply(&ChangeSet::Posts {
            channel_id: "c1".into(),
            posts: Arc::from(vec![post]),
        });
        let url = "https://example.com/og.png";
        assert!(!live.remote_images.asked(url), "nothing fetched yet");
        assert!(live.remote_images.waiting(url));
        live.remote_images.load(url);
        assert!(live.remote_images.asked(url));
        // Back to Always: the next image on screen loads on its own.
        let _ = live.set_ask_remote_images(false, &[]);
        live.remote_images.want("https://example.com/other.png");
        assert!(live.remote_images.asked("https://example.com/other.png"));
    }

    #[test]
    fn a_profile_picture_lands_for_the_views_and_a_failure_keeps_initials() {
        let mut live = live();
        let avatars = live.avatars();
        live.apply(&ChangeSet::Users(Arc::from(vec![User {
            id: "ada".into(),
            last_picture_update: 5,
            ..User::default()
        }])));
        assert!(avatars.image("ada").is_none(), "initials until it lands");
        let answer = |user_id: &str, image: Option<&[u8]>| ChangeSet::Picture {
            picture: matty_sync::Picture::Avatar,
            id: user_id.into(),
            version: 5,
            image: image.map(|bytes| (Arc::from(bytes), "image/png".to_owned())),
        };
        let update = live.apply(&answer("ada", Some(b"\x89PNG\r\n\x1a\nface")));
        assert!(update.avatars, "the windows redraw");
        assert!(avatars.image("ada").is_some());
        // No picture, or bytes that are not an image: the initials stay.
        assert!(!live.apply(&answer("bob", None)).avatars);
        let page = ChangeSet::Picture {
            picture: matty_sync::Picture::Avatar,
            id: "eve".into(),
            version: 5,
            image: Some((Arc::from(&b"<html>"[..]), "text/html".to_owned())),
        };
        assert!(!live.apply(&page).avatars);
        assert!(avatars.image("bob").is_none());
        assert!(avatars.image("eve").is_none());
    }

    #[test]
    fn custom_emoji_and_team_icons_land_in_their_own_stores() {
        let mut live = live();
        let update = live.apply(&ChangeSet::CustomEmoji(Arc::from(vec![
            matty_api::models::Emoji {
                id: "e1".into(),
                name: "shipit".into(),
                update_at: 3,
                ..Default::default()
            },
        ])));
        assert!(update.avatars, "views redraw with the new names");
        assert_eq!(live.custom_emoji.id("shipit").as_deref(), Some("e1"));
        assert!(!live.custom_emoji.contains("tada"));
        let png = Some((
            Arc::from(&b"\x89PNG\r\n\x1a\nimg"[..]),
            "image/png".to_owned(),
        ));
        let landed = |picture, id: &str| ChangeSet::Picture {
            picture,
            id: id.into(),
            version: 3,
            image: png.clone(),
        };
        assert!(
            live.apply(&landed(matty_sync::Picture::Emoji, "e1"))
                .avatars
        );
        assert!(live.emoji_images.image("e1").is_some());
        assert!(
            live.apply(&landed(matty_sync::Picture::TeamIcon, "t1"))
                .avatars
        );
        assert!(live.team_icons.image("t1").is_some());
        // Each kind keeps to its own store.
        assert!(live.avatars.image("e1").is_none());
        assert!(live.emoji_images.image("t1").is_none());
    }

    #[test]
    fn an_image_format_comes_from_its_bytes() {
        use gpui_kit::ImageFormat;
        let png = b"\x89PNG\r\n\x1a\n";
        assert_eq!(image_format(png, "image/jpeg"), Some(ImageFormat::Png));
        assert_eq!(
            image_format(&[0xFF, 0xD8, 0xFF, 0xE0], "image/png"),
            Some(ImageFormat::Jpeg)
        );
        assert_eq!(image_format(b"??", "image/gif"), Some(ImageFormat::Gif));
        assert_eq!(image_format(b"??", "text/plain"), None);
    }

    #[test]
    fn a_file_on_screen_has_its_posted_name() {
        let mut live = live();
        live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
        let mut post = matty_api::models::Post {
            id: "p1".into(),
            ..Default::default()
        };
        post.metadata.files.push(matty_api::models::FileInfo {
            id: "f1".into(),
            name: "notes.pdf".into(),
            ..Default::default()
        });
        live.apply(&ChangeSet::Posts {
            channel_id: "c1".into(),
            posts: Arc::from(vec![post]),
        });
        assert_eq!(live.file_name("f1").as_deref(), Some("notes.pdf"));
        assert_eq!(live.file_name("f2"), None);
    }

    /// A PNG `width` × `height`, as a file's image arrives from sync.
    fn png_of(width: u32, height: u32) -> Arc<[u8]> {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(width, height)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        Arc::from(png.into_inner())
    }

    fn decoded_size(image: &Arc<gpui_kit::Image>) -> (u32, u32) {
        let bytes = crate::decoded_images::bytes(image).unwrap();
        let picture = image::load_from_memory(&bytes.bytes).unwrap();
        (picture.width(), picture.height())
    }

    /// Copy image copies the original, which differs from the preview the
    /// tile and the viewer show: it waits for it, then keeps it.
    #[test]
    fn copy_image_fetches_and_copies_the_original_not_the_preview() {
        let mut live = live();
        let image = |size, bytes| ChangeSet::Image {
            file_id: "f1".into(),
            size,
            bytes,
            content_type: "image/png".into(),
        };
        // The preview is here; the original isn't.
        live.apply(&image(ImageSize::Preview, png_of(8, 5)));
        assert!(live.copy_original("f1").is_none(), "it's fetched first");
        // A preview arriving meanwhile isn't copied.
        let update = live.apply(&image(ImageSize::Preview, png_of(8, 5)));
        assert!(update.copy_image.is_none());
        let update = live.apply(&image(ImageSize::Original, png_of(32, 20)));
        let copied = update.copy_image.expect("the original came to copy");
        assert_eq!(decoded_size(&copied), (32, 20));
        // Kept: the next Copy image needs no fetch.
        let again = live.copy_original("f1").expect("kept");
        assert_eq!(decoded_size(&again), (32, 20));
        // Once the cache of encoded pictures lets its bytes go, the kept
        // handle has nothing to copy: it is fetched again, not copied empty.
        for n in 0..3 {
            crate::decoded_images::hold(
                Arc::new(gpui_kit::Image::from_bytes(
                    gpui_kit::ImageFormat::Png,
                    vec![n; crate::decoded_images::ENCODED_BUDGET / 3 + 1],
                )),
                std::rc::Rc::new(|| {}),
            );
        }
        let kept = live.originals.get("f1").cloned().unwrap();
        assert!(crate::decoded_images::bytes(&kept).is_none(), "evicted");
        assert!(live.copy_original("f1").is_none(), "fetched again");
        let update = live.apply(&image(ImageSize::Original, png_of(32, 20)));
        let copied = update.copy_image.expect("the original came again to copy");
        assert_eq!(decoded_size(&copied), (32, 20));
        // An original that can't be had says so.
        assert!(live.copy_original("f2").is_none());
        let update = live.apply(&ChangeSet::ImageMissing {
            file_id: "f2".into(),
            size: ImageSize::Original,
        });
        assert!(update.copy_failed);
    }

    #[test]
    fn a_full_image_goes_to_the_lightbox_and_is_kept() {
        let mut live = live();
        let update = live.apply(&ChangeSet::Image {
            file_id: "f1".into(),
            size: ImageSize::Preview,
            bytes: Arc::from(&b"\x89PNG...."[..]),
            content_type: "image/jpeg".into(),
        });
        let (id, image) = update.full_image.unwrap();
        assert_eq!(id.as_ref(), "f1");
        assert_eq!(image.format, gpui_kit::ImageFormat::Png);
        assert_eq!(live.full_images(&["f1".into()]).len(), 1);
    }

    /// The lightbox zoomed in shows the file itself, and the preview's
    /// bytes coming again later don't take it back to the preview.
    #[test]
    fn an_original_in_the_lightbox_outlasts_its_preview() {
        let mut live = live();
        let image = |size, bytes: &[u8]| ChangeSet::Image {
            file_id: "f1".into(),
            size,
            bytes: Arc::from(bytes),
            content_type: "image/png".into(),
        };
        live.apply(&image(ImageSize::Preview, b"\x89PNG small"));
        assert!(live.original_images(&["f1".into()]).is_empty());
        let update = live.apply(&image(ImageSize::Original, b"\x89PNG whole"));
        let (_, original) = update.full_image.unwrap();
        let update = live.apply(&image(ImageSize::Preview, b"\x89PNG small"));
        assert!(update.full_image.is_none());
        assert_eq!(live.full_images(&["f1".into()])[0].1.id, original.id);
        assert_eq!(live.original_images(&["f1".into()])[0].1.id, original.id);
    }
}
