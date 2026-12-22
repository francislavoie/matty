//! The loop on the sync thread: apply what arrives to the store in batches,
//! then publish what changed.

use std::collections::BTreeSet;
use std::sync::Arc;
use web_time::Instant;

use matty_api::capabilities::CollapsedThreads;
use matty_api::models::{ChannelStats, Draft, PostChange, Preference, Reaction};
use matty_api::ws::{ConnectionState, WsClient, WsEvent, WsSignal};
use matty_api::{Client, ServerCapabilities};
use matty_store::posts::{self, Window};
use matty_store::sidebar::{self, UnreadMode};
use matty_store::{Store, StoreError};
use rusqlite::Connection as Db;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::change::{
    ChangeSet, CommandError, Connection, DownloadState, ImageSize, POSTS_WINDOW, Picture,
    UploadState,
};
use crate::commands::{self, Write};
use crate::events::{self, Fetch};
use crate::load::{self, Loaded};
use crate::muted;
use crate::outbox;
use crate::presence::StatusBatcher;
use crate::typing::TypingThrottle;
use matty_store::outbox::{self as queue, Outgoing};

/// Followed threads in a team's Threads list snapshot.
const THREAD_LIST: usize = 200;
/// A `since` response bigger than this reloads the channel instead (#37).
const MAX_SINCE_BYTES: usize = 2 * 1024 * 1024;

/// Most messages applied in one transaction, so a flood still publishes.
const BATCH: usize = 512;

/// Where the signed-in user's id is kept, to publish from cache at launch.
const ME_KEY: &str = "me";
/// Whether Collapsed Reply Threads was on at the last load.
const CRT_KEY: &str = "collapsed_threads";

/// A change to a custom user group (#1068).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupChange {
    /// A new group `@name` mentions, with its first people.
    Create {
        /// The `@name`.
        name: String,
        /// What it is called.
        display_name: String,
        /// Its people.
        user_ids: Vec<String>,
    },
    /// A new name or `@name`.
    Rename {
        /// The group.
        group_id: String,
        /// The `@name`.
        name: String,
        /// What it is called.
        display_name: String,
    },
    /// People join the group.
    AddMembers {
        /// The group.
        group_id: String,
        /// Who joins.
        user_ids: Vec<String>,
    },
    /// People leave the group.
    RemoveMembers {
        /// The group.
        group_id: String,
        /// Who leaves.
        user_ids: Vec<String>,
    },
    /// The group is archived: `@name` no longer mentions it.
    Archive {
        /// The group.
        group_id: String,
    },
    /// An archived group comes back (#1279).
    Restore {
        /// The group.
        group_id: String,
    },
}

/// A change to a team's integrations (#1071).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IntegrationChange {
    /// A new incoming webhook that posts to a channel.
    CreateWebhook {
        /// The team.
        team_id: String,
        /// The channel its posts land in.
        channel_id: String,
        /// What it is called.
        display_name: String,
        /// What it is for.
        description: String,
    },
    /// An incoming webhook goes away; its URL stops working.
    DeleteWebhook {
        /// The team.
        team_id: String,
        /// The webhook.
        hook_id: String,
    },
    /// An incoming webhook's new name, description or channel (#1073).
    UpdateWebhook(Box<matty_api::models::IncomingWebhook>),
    /// A new custom slash command; its `team_id` says where.
    CreateCommand(Box<matty_api::models::CustomCommand>),
    /// A custom slash command as changed (#1073).
    UpdateCommand(Box<matty_api::models::CustomCommand>),
    /// A new outgoing webhook (#1073).
    CreateOutgoing(Box<matty_api::models::OutgoingWebhook>),
    /// An outgoing webhook as changed (#1073).
    UpdateOutgoing(Box<matty_api::models::OutgoingWebhook>),
    /// A new bot account (#1075).
    CreateBot {
        /// The team whose lists come back.
        team_id: String,
        /// Its `@name`.
        username: String,
        /// What it is called.
        display_name: String,
        /// What it is for.
        description: String,
    },
    /// A bot's new `@name`, name or description (#1075).
    UpdateBot {
        /// The team whose lists come back.
        team_id: String,
        /// The bot as changed.
        bot: Box<matty_api::models::Bot>,
    },
    /// Turns a bot on or off (#1075).
    SetBotActive {
        /// The team whose lists come back.
        team_id: String,
        /// The bot's user id.
        user_id: String,
        /// On or off.
        active: bool,
    },
    /// A new access token for a bot, shown once (#1075).
    BotToken {
        /// The team whose lists come back.
        team_id: String,
        /// The bot's user id.
        user_id: String,
        /// What the token is for.
        description: String,
    },
    /// An outgoing webhook goes away (#1073).
    DeleteOutgoing {
        /// The team.
        team_id: String,
        /// The webhook.
        hook_id: String,
    },
    /// A custom slash command goes away.
    DeleteCommand {
        /// The team.
        team_id: String,
        /// The command.
        command_id: String,
    },
    /// A new OAuth 2.0 application; its secret shows once.
    CreateApp {
        /// The team whose lists come back.
        team_id: String,
        /// The app as typed.
        app: Box<matty_api::models::OAuthApp>,
    },
    /// An OAuth 2.0 application as changed.
    UpdateApp {
        /// The team whose lists come back.
        team_id: String,
        /// The app as changed.
        app: Box<matty_api::models::OAuthApp>,
    },
    /// An OAuth 2.0 application goes away; apps signed in with it stop
    /// working.
    DeleteApp {
        /// The team whose lists come back.
        team_id: String,
        /// The app.
        app_id: String,
    },
    /// A new secret for an OAuth 2.0 application, shown once.
    RegenerateAppSecret {
        /// The team whose lists come back.
        team_id: String,
        /// The app.
        app_id: String,
    },
    /// A new outgoing OAuth connection.
    CreateConnection {
        /// The team it belongs to.
        team_id: String,
        /// The connection as typed.
        connection: Box<matty_api::models::OutgoingOAuthConnection>,
    },
    /// An outgoing OAuth connection as changed.
    UpdateConnection {
        /// The team it belongs to.
        team_id: String,
        /// The connection as changed.
        connection: Box<matty_api::models::OutgoingOAuthConnection>,
    },
    /// Asks the token service for a token with these credentials, to
    /// check them; nothing is saved.
    ValidateConnection {
        /// The team it belongs to.
        team_id: String,
        /// The connection as typed.
        connection: Box<matty_api::models::OutgoingOAuthConnection>,
    },
    /// An outgoing OAuth connection goes away; webhooks and commands
    /// calling its audiences go without a token.
    DeleteConnection {
        /// The team whose lists come back.
        team_id: String,
        /// The connection.
        connection_id: String,
    },
}

impl IntegrationChange {
    /// The team whose integrations it changes.
    pub fn team_id(&self) -> &str {
        match self {
            Self::CreateWebhook { team_id, .. }
            | Self::DeleteWebhook { team_id, .. }
            | Self::DeleteCommand { team_id, .. }
            | Self::DeleteOutgoing { team_id, .. }
            | Self::CreateBot { team_id, .. }
            | Self::UpdateBot { team_id, .. }
            | Self::SetBotActive { team_id, .. }
            | Self::BotToken { team_id, .. }
            | Self::CreateApp { team_id, .. }
            | Self::UpdateApp { team_id, .. }
            | Self::DeleteApp { team_id, .. }
            | Self::RegenerateAppSecret { team_id, .. }
            | Self::CreateConnection { team_id, .. }
            | Self::UpdateConnection { team_id, .. }
            | Self::ValidateConnection { team_id, .. }
            | Self::DeleteConnection { team_id, .. } => team_id,
            Self::UpdateWebhook(hook) => &hook.team_id,
            Self::CreateCommand(command) | Self::UpdateCommand(command) => &command.team_id,
            Self::CreateOutgoing(hook) | Self::UpdateOutgoing(hook) => &hook.team_id,
        }
    }
}

impl GroupChange {
    /// The existing group it changes; `None` for a new one.
    pub fn group_id(&self) -> Option<&str> {
        match self {
            Self::Create { .. } => None,
            Self::Rename { group_id, .. }
            | Self::AddMembers { group_id, .. }
            | Self::RemoveMembers { group_id, .. }
            | Self::Archive { group_id }
            | Self::Restore { group_id } => Some(group_id),
        }
    }
}

/// What the app asks of the engine.
#[derive(Clone)]
#[non_exhaustive]
pub enum Command {
    /// Signed in: publish what the cache has, then load the account from
    /// the server with this client (it carries the session token).
    Connect {
        /// The signed-in client.
        client: Client,
    },
    /// Publishes what the cache has without touching the network, as
    /// `matty --offline` and the launch before a session is restored do.
    ShowCache,
    /// The channel the app will likely open once the sidebar is in: its
    /// posts are fetched as soon as the account has loaded, side by side
    /// with the teams, instead of a round trip after them. Send it after
    /// [`Command::Connect`]; a later `OpenChannel` for it fetches nothing
    /// more. With no cache (the web), this is what the first screen waits
    /// on.
    Prefetch {
        /// The channel.
        channel_id: String,
    },
    /// People whose statuses and profiles the app needs though they are on
    /// no screen yet, as those it waits to see come online (#1487). They
    /// join the minute's status poll.
    WatchUsers {
        /// Their ids.
        ids: Vec<String>,
    },
    /// The newest posts of a channel the user is about to peek at from the
    /// sidebar, without opening it: [`ChangeSet::Peeked`](crate::ChangeSet::Peeked)
    /// answers from the cache at once, or once the latest page arrives
    /// when the cache has none. Only the latest ask is answered.
    Peek {
        /// The channel.
        channel_id: String,
    },
    /// Adds, edits, deletes or moves a channel bookmark (#226);
    /// [`ChangeSet::Bookmarks`](crate::ChangeSet::Bookmarks) follows, or a
    /// [`ChangeSet::Failed`](crate::ChangeSet::Failed).
    Bookmark(crate::BookmarkCommand),
    /// Asks installed Apps for a channel's bindings, or runs one (#226).
    App(crate::AppCommand),
    /// Signs out: the session ends here at once, then on the server.
    /// [`Connection::SignedOut`](crate::Connection::SignedOut) follows.
    SignOut,
    /// A decoded server event to apply, from the WebSocket.
    Event(Box<WsEvent>),
    /// A channel is on screen: publish its posts now and whenever they
    /// change, and fetch them once per connection.
    OpenChannel {
        /// The channel.
        channel_id: String,
    },
    /// Loads the page of posts before the oldest one the open channel's
    /// snapshot holds; [`ChangeSet::History`](crate::ChangeSet::History)
    /// answers and the next posts snapshot reaches back that far.
    LoadOlder {
        /// The channel.
        channel_id: String,
    },
    /// Loads the page after the newest post in the open channel's
    /// snapshot, while it stops short of the newest post (see
    /// [`Command::LoadAround`]).
    LoadNewer {
        /// The channel.
        channel_id: String,
    },
    /// Shows the posts around `post_id`, such as a search result's,
    /// fetching them when they are not cached: the snapshot becomes the
    /// post with a page on each side, and the older and newer pages extend
    /// it. With collapsed threads a reply is shown by its root.
    LoadAround {
        /// The channel.
        channel_id: String,
        /// The post.
        post_id: String,
    },
    /// Returns the open channel's snapshot to its newest posts.
    LoadLatest {
        /// The channel.
        channel_id: String,
    },
    /// The channel left the screen.
    CloseChannel {
        /// The channel.
        channel_id: String,
    },
    /// A thread is on screen: publish it now and whenever it changes.
    OpenThread {
        /// The root post's id.
        root_id: String,
    },
    /// The thread left the screen.
    CloseThread {
        /// The root post's id.
        root_id: String,
    },
    /// Loads the page of replies before the oldest one the open thread's
    /// snapshot holds (#122); the next [`ChangeSet::Thread`] reaches back
    /// that far, or says the page failed.
    LoadOlderReplies {
        /// The root post's id.
        root_id: String,
    },
    /// Loads the page of followed threads after the last one the team's
    /// Threads list holds (#122); the next [`ChangeSet::ThreadList`]
    /// reaches that far, or says the page failed.
    LoadMoreThreads {
        /// The team.
        team_id: String,
    },
    /// The Threads view of a team is on screen: publish its list now and
    /// whenever it changes.
    OpenThreadList {
        /// The team.
        team_id: String,
    },
    /// The Threads view left the screen.
    CloseThreadList {
        /// The team.
        team_id: String,
    },
    /// The user read a followed thread (#124).
    ReadThread {
        /// The team whose Threads view lists it.
        team_id: String,
        /// The root post's id.
        root_id: String,
    },
    /// "Mark as unread" on a followed thread: its newest reply counts as
    /// unread again, as the web app does it.
    UnreadThread {
        /// The team whose Threads view lists it.
        team_id: String,
        /// The root post's id.
        root_id: String,
    },
    /// "Mark all as read" in a team's Threads view.
    ReadAllThreads {
        /// The team.
        team_id: String,
    },
    /// Follow or unfollow a thread.
    FollowThread {
        /// The team whose Threads view lists it.
        team_id: String,
        /// The root post's id.
        root_id: String,
        /// True to follow, false to stop.
        follow: bool,
    },
    /// Catch up with the server now, as after a reconnect: memberships,
    /// each cached channel since its cursor, and thread lists.
    Resync,
    /// Reconnects the socket at once, skipping the backoff wait: the
    /// offline banner's Retry now (#162).
    Reconnect,
    /// Sends a post: an optimistic row shows at once, the outbox keeps the
    /// send until the server has it, and a failure keeps the text for
    /// [`Command::Retry`] (#38).
    SendPost {
        /// The client's id for the post; empty to have one made
        /// (`{user_id}:{millis}`, as Mattermost clients do).
        pending_post_id: String,
        /// Channel.
        channel_id: String,
        /// Thread root for a reply, or empty.
        root_id: String,
        /// Message text.
        message: String,
        /// Uploaded file ids.
        file_ids: Vec<String>,
        /// Files attached while offline, by local path: kept in the outbox
        /// and uploaded before the post goes (#194).
        local_files: Vec<std::path::PathBuf>,
        /// Post properties, such as `remove_link_preview` when the user
        /// removed the link preview while composing (#188).
        props: std::collections::HashMap<String, serde_json::Value>,
        /// Message priority, for a root post on a server that has it
        /// (#220); `None` for a standard post. Boxed: few posts have one.
        priority: Option<Box<matty_api::models::PostPriority>>,
        /// The post's type, such as `burn_on_read`; empty for a regular
        /// message.
        kind: String,
    },
    /// Keeps the post with this pending id in the outbox for `seconds`
    /// before it goes, so the user can take it back with
    /// [`Command::Discard`] (undo send, #1489). Send it before the
    /// [`Command::SendPost`] it holds. A restart sends it at once.
    HoldPost {
        /// The pending id the post will be sent with.
        pending_post_id: String,
        /// How long it waits.
        seconds: u64,
    },
    /// Sends a failed post again.
    Retry {
        /// Its pending id.
        pending_post_id: String,
    },
    /// Drops an unsent post: a queued or failed one. One on its way to the
    /// server is refused with
    /// [`CommandError::NotSentYet`](crate::CommandError::NotSentYet).
    Discard {
        /// Its pending id.
        pending_post_id: String,
    },
    /// Changes a post's text. A post waiting in the outbox takes the new
    /// text before it goes, keeping its place (#195); one on its way to the
    /// server is refused with
    /// [`CommandError::NotSentYet`](crate::CommandError::NotSentYet).
    EditPost {
        /// The post.
        post_id: String,
        /// The new text.
        message: String,
        /// The files it keeps, when the edit removed some; None leaves
        /// them alone. Ignored for a post still in the outbox.
        file_ids: Option<Vec<String>>,
    },
    /// Takes the link preview off the user's own sent post, as the
    /// webapp's Remove link preview: the post's `remove_link_preview` prop.
    RemoveLinkPreview {
        /// The post.
        post_id: String,
    },
    /// Deletes a sent post. A post waiting in the outbox is discarded, and
    /// one on its way is refused like [`Command::EditPost`].
    DeletePost {
        /// The post.
        post_id: String,
    },
    /// Deletes a sent post after `seconds`, unless [`Command::KeepPost`]
    /// comes first (undo delete, #1542). The hold is kept on disk, so a
    /// quit or crash deletes it on the next start, and sign out deletes it
    /// before the session ends. [`ChangeSet::Deleting`](crate::ChangeSet::Deleting)
    /// lists the held posts. A post still in the outbox goes at once, as
    /// with [`Command::DeletePost`].
    HoldDelete {
        /// The post.
        post_id: String,
        /// How long the delete waits.
        seconds: u64,
    },
    /// Takes back a [`Command::HoldDelete`] that has not gone yet.
    KeepPost {
        /// The post.
        post_id: String,
    },
    /// The user opened a channel, leaving `prev_channel_id` (or empty): both
    /// read at once here, then on the server.
    ViewChannel {
        /// The channel now on screen.
        channel_id: String,
        /// The channel left, or empty.
        prev_channel_id: String,
    },
    /// Marks the channel (or, with collapsed threads, the thread) unread
    /// from this post.
    MarkUnread {
        /// The first post to show as unread.
        post_id: String,
    },
    /// Marks the channel unread from its newest message, as the sidebar's
    /// "Mark as unread" does in Mattermost, or from the first message
    /// after `after_ms`.
    MarkChannelUnread {
        /// The channel.
        channel_id: String,
        /// When the user last viewed it, in Unix milliseconds, to put an
        /// undone "Mark as read" back where it was (#1539); 0 for the
        /// newest message.
        after_ms: i64,
    },
    /// Adds the user's reaction, or removes it when they already reacted
    /// with this emoji. Shown at once; undone if the server refuses.
    ToggleReaction {
        /// The post.
        post_id: String,
        /// Emoji name without colons, such as `+1`.
        emoji_name: String,
    },
    /// Keeps what the user typed but has not sent. Always stored here; also
    /// synced to the server when it allows synced drafts. An empty message
    /// with no files deletes the draft.
    SaveDraft {
        /// Channel.
        channel_id: String,
        /// Thread root for a reply draft, or empty.
        root_id: String,
        /// Draft text.
        message: String,
        /// Uploaded file ids.
        file_ids: Vec<String>,
    },
    /// The user is typing; sent at most once per five seconds per place.
    Typing {
        /// Channel.
        channel_id: String,
        /// Thread root when typing a reply, or empty.
        parent_id: String,
    },
    /// Whether the user is at the computer, for the server's automatic
    /// Away (as the official desktop app reports it).
    Activity {
        /// False once the computer has been idle a while.
        active: bool,
    },
    /// Sets the user's status: `online`, `away`, `dnd` or `offline`.
    SetStatus {
        /// The status.
        status: String,
        /// For `dnd` with a duration: when it ends, in seconds since the epoch.
        dnd_end_time: Option<i64>,
    },
    /// Sets the user's custom status, or with `None` clears it;
    /// [`ChangeSet::Users`](crate::ChangeSet::Users) follows.
    SetCustomStatus {
        /// The emoji, text and expiry.
        status: Option<matty_api::models::CustomStatus>,
    },
    /// Replaces the user's notification preferences, such as
    /// `mention_keys`, with this whole map;
    /// [`ChangeSet::Users`](crate::ChangeSet::Users) follows.
    SetNotifyProps {
        /// Every key, changed or not: the server replaces the map.
        notify_props: std::collections::HashMap<String, String>,
    },
    /// Moves a category one place up or down in its team's sidebar;
    /// [`ChangeSet::Sidebar`](crate::ChangeSet::Sidebar) follows.
    MoveCategory {
        /// The category to move.
        category_id: String,
        /// Up (towards the top) or down.
        up: bool,
    },
    /// Moves a channel one place up or down within its category, which then
    /// sorts by hand; [`ChangeSet::Sidebar`](crate::ChangeSet::Sidebar)
    /// follows.
    MoveChannel {
        /// The category the channel is in.
        category_id: String,
        /// The channel to move.
        channel_id: String,
        /// Up (towards the top) or down.
        up: bool,
    },
    /// Sorts a category's channels `alpha`, `recent` or `manual`, as its
    /// Sort menu does in the web app;
    /// [`ChangeSet::Sidebar`](crate::ChangeSet::Sidebar) follows.
    SortCategory {
        /// The category to sort.
        category_id: String,
        /// `alpha`, `recent` or `manual`.
        sorting: String,
    },
    /// Mutes or unmutes a category as a whole, as its menu does in the web
    /// app; the server mutes its channels, and
    /// [`ChangeSet::Sidebar`](crate::ChangeSet::Sidebar) follows.
    MuteCategory {
        /// The category.
        category_id: String,
        /// Muted or not.
        muted: bool,
    },
    /// Puts a category at `index` in its team's sidebar, as dragging its
    /// header does; [`ChangeSet::Sidebar`](crate::ChangeSet::Sidebar)
    /// follows.
    PlaceCategory {
        /// The category to move.
        category_id: String,
        /// Its place once moved, counted from the top.
        index: usize,
    },
    /// Puts a channel at `index` in a category, its own or another, as
    /// dragging its row does. The category then sorts by hand;
    /// [`ChangeSet::Sidebar`](crate::ChangeSet::Sidebar) follows.
    PlaceChannel {
        /// The channel.
        channel_id: String,
        /// The category it ends up in.
        category_id: String,
        /// Its place there once moved, counted from the top.
        index: usize,
    },
    /// Changes the user's own names, nickname, position or username;
    /// [`ChangeSet::Users`](crate::ChangeSet::Users) follows.
    UpdateProfile {
        /// The fields to change.
        patch: matty_api::ProfilePatch,
    },
    /// Sets one of the user's own `props`, such as `show_last_active`,
    /// keeping the others as the server has them;
    /// [`ChangeSet::Users`](crate::ChangeSet::Users) follows.
    SetUserProp {
        /// The prop.
        key: String,
        /// Its new value.
        value: String,
    },
    /// Sets the user's profile picture from an image file's bytes and
    /// name, or with `None` goes back to the generated one.
    SetPicture {
        /// The image's bytes and file name, or `None` to remove it.
        picture: Option<(Vec<u8>, String)>,
    },
    /// Adds a custom emoji called `name` from an image file's bytes and
    /// name (#209). [`ChangeSet::CustomEmoji`](crate::ChangeSet::CustomEmoji)
    /// follows.
    AddEmoji {
        /// The shortcode, without colons.
        name: String,
        /// The image's bytes and file name.
        image: (Vec<u8>, String),
    },
    /// Removes a custom emoji. [`ChangeSet::CustomEmoji`](crate::ChangeSet::CustomEmoji)
    /// follows.
    DeleteEmoji {
        /// The emoji's id.
        emoji_id: String,
    },
    /// Opens the direct message with one user, or the group message with
    /// several (3 to 8 people counting the user), creating it if needed.
    /// [`ChangeSet::ChannelReady`](crate::ChangeSet::ChannelReady) follows.
    OpenDirect {
        /// The other people.
        user_ids: Vec<String>,
    },
    /// Joins a public channel;
    /// [`ChangeSet::ChannelReady`](crate::ChangeSet::ChannelReady) follows.
    JoinChannel {
        /// The channel.
        channel_id: String,
    },
    /// Finds what a link names, from the cache or else the server;
    /// [`ChangeSet::LinkResolved`](crate::ChangeSet::LinkResolved) answers.
    ResolveLink {
        /// What the link names.
        query: crate::LinkQuery,
    },
    /// Asks the server who matches a typed `@name`, channel members first;
    /// [`ChangeSet::Suggested`](crate::ChangeSet::Suggested) answers.
    SuggestPeople {
        /// What follows the `@`.
        term: String,
        /// The team to look in.
        team_id: Option<String>,
        /// The channel whose members come first.
        channel_id: Option<String>,
    },
    /// Leaves a channel; it drops out of the sidebar once the server agrees.
    LeaveChannel {
        /// The channel.
        channel_id: String,
    },
    /// Archives a channel (#208); it leaves the sidebar as a left channel
    /// does.
    ArchiveChannel {
        /// The channel.
        channel_id: String,
    },
    /// Unarchives a channel (#965); it comes back as the server's
    /// `channel_restored` event says.
    UnarchiveChannel {
        /// The channel.
        channel_id: String,
    },
    /// Makes a public channel private (#208); the channel comes back in
    /// [`ChangeSet::Channel`](crate::ChangeSet::Channel).
    ConvertToPrivate {
        /// The channel.
        channel_id: String,
    },
    /// Makes a private channel public; the channel comes back in
    /// [`ChangeSet::Channel`](crate::ChangeSet::Channel).
    ConvertToPublic {
        /// The channel.
        channel_id: String,
    },
    /// Turns a group message into a private channel in `team_id`; the
    /// channel comes back in [`ChangeSet::Channel`](crate::ChangeSet::Channel)
    /// and the server moves it to the team's sidebar.
    ConvertGroup {
        /// The group message.
        channel_id: String,
        /// The team it joins.
        team_id: String,
        /// The URL handle.
        name: String,
        /// The name people see.
        display_name: String,
    },
    /// Lists the team's public channels with their member counts, for
    /// Browse channels; [`ChangeSet::Directory`](crate::ChangeSet::Directory)
    /// answers.
    Browse {
        /// The team.
        team_id: String,
    },
    /// Lists the server's teams open to join that the user is not in
    /// (#745); [`ChangeSet::JoinableTeams`](crate::ChangeSet::JoinableTeams)
    /// answers.
    BrowseTeams,
    /// Joins an open team; once its channels are in,
    /// [`ChangeSet::TeamJoined`](crate::ChangeSet::TeamJoined) follows.
    JoinTeam {
        /// The team.
        team_id: String,
    },
    /// Joins the team an invite link names (its `?id=`), open or not;
    /// [`ChangeSet::TeamJoined`](crate::ChangeSet::TeamJoined) follows.
    JoinTeamByInvite {
        /// The link's invite id.
        invite_id: String,
    },
    /// Creates an open team and joins it (#971);
    /// [`ChangeSet::TeamJoined`](crate::ChangeSet::TeamJoined) follows.
    CreateTeam {
        /// The name people see.
        display_name: String,
        /// The URL name.
        name: String,
    },
    /// Leaves a team; it drops out of the team list once the server
    /// agrees.
    LeaveTeam {
        /// The team.
        team_id: String,
    },
    /// Lists the team's active people, for starting a direct message;
    /// [`ChangeSet::People`](crate::ChangeSet::People) answers.
    FindPeople {
        /// The team.
        team_id: String,
    },
    /// Turns collapsed reply threads on or off for the user, where the
    /// server lets users choose (#157). Every count and window follows;
    /// [`ChangeSet::CollapsedThreads`](crate::ChangeSet::CollapsedThreads)
    /// answers.
    SetCollapsedThreads {
        /// On.
        on: bool,
    },
    /// Keeps the cache, media and history together, under `bytes`
    /// (Settings > Advanced > Cache size limit). Eviction runs now and
    /// then at most once a minute after writes.
    SetCacheLimit {
        /// The cap in bytes.
        bytes: i64,
    },
    /// Drops every cached image and file, keeping messages (Settings >
    /// Advanced > Clear cached images and files).
    ClearMedia,
    /// Saves account preferences Preferences mirrors, such as
    /// `display_settings/message_display` (#156) or
    /// `advanced_settings/send_on_ctrl_enter` (#157), as the user's.
    /// [`ChangeSet::AccountPreferences`](crate::ChangeSet::AccountPreferences)
    /// answers with every such preference.
    SetPreferences {
        /// Category, name and value of each; the user id is filled in.
        preferences: Vec<Preference>,
    },
    /// Deletes the user's preferences of these categories and names.
    DeletePreferences {
        /// Category and name of each; the user id is filled in.
        preferences: Vec<Preference>,
    },
    /// Moves a channel into or out of the team's Favorites, by the
    /// `favorite_channel` preference the server turns into the move.
    SetFavorite {
        /// The channel.
        channel_id: String,
        /// In Favorites, or out.
        favorite: bool,
    },
    /// Hides a direct or group conversation from the sidebar until it is
    /// opened again; its posts stay on the server.
    CloseDirect {
        /// The conversation.
        channel_id: String,
    },
    /// Uploads a file into a channel for the next post; progress, the
    /// server's file id or the failure come back in
    /// [`ChangeSet::Upload`](crate::ChangeSet::Upload).
    Upload {
        /// The caller's id for the upload, echoed in the change sets.
        upload_id: String,
        /// The channel.
        channel_id: String,
        /// The file name the server stores.
        file_name: String,
        /// The contents.
        bytes: Vec<u8>,
    },
    /// Fetches one of a file's images, from the media cache or the server;
    /// [`ChangeSet::Image`](crate::ChangeSet::Image) answers. A file
    /// without one gets no answer.
    LoadImage {
        /// The file.
        file_id: String,
        /// Which rendition.
        size: ImageSize,
    },
    /// Asks the server for a link's Open Graph data, for the preview while
    /// composing (#188); [`ChangeSet::LinkPreview`] answers, at once when
    /// the link was asked about before.
    ///
    /// [`ChangeSet::LinkPreview`]: crate::ChangeSet::LinkPreview
    LoadLinkPreview {
        /// The link.
        url: String,
    },
    /// Fetches an image from outside the server, such as a link preview's:
    /// through the server's image proxy when it has one, else directly and
    /// without the session (#159). [`ChangeSet::RemoteImage`] answers; a URL
    /// that gives no image gets no answer.
    ///
    /// [`ChangeSet::RemoteImage`]: crate::ChangeSet::RemoteImage
    LoadRemoteImage {
        /// The image's URL.
        url: String,
    },
    /// Asks GIPHY for GIFs for the composer's GIF picker (#958): trending
    /// ones for an empty `query`, else a search, a page from `offset`, in
    /// `lang` (such as `en`). Needs the server's GIF picker on;
    /// [`ChangeSet::Gifs`] always answers, with no page when there is none.
    ///
    /// [`ChangeSet::Gifs`]: crate::ChangeSet::Gifs
    SearchGifs {
        /// The search text.
        query: String,
        /// Where the page starts.
        offset: u32,
        /// The language GIPHY searches in.
        lang: String,
    },
    /// Loads a profile picture, a custom emoji's image or a team's icon
    /// (#153): from the media cache, else from the server, keeping it for
    /// next time under its version. [`ChangeSet::Picture`] always answers,
    /// with no image when there is none to show.
    ///
    /// [`ChangeSet::Picture`]: crate::ChangeSet::Picture
    LoadPicture {
        /// Which kind of picture.
        picture: Picture,
        /// The user, emoji or team.
        id: String,
        /// Its version as the app knows it (`last_picture_update`, the
        /// emoji's `update_at` or `last_team_icon_update`); `None` uses the
        /// stored one.
        version: Option<i64>,
    },
    /// Saves a file into `folder` under `name`, numbered when the name is
    /// taken; [`ChangeSet::Download`](crate::ChangeSet::Download) answers.
    Download {
        /// The file.
        file_id: String,
        /// The folder to save into.
        folder: std::path::PathBuf,
        /// The name it was posted with.
        name: String,
    },
    /// Stops an upload that is still sending.
    CancelUpload {
        /// The caller's id for it.
        upload_id: String,
    },
    /// A new custom sidebar category named `name`, with `channel_id`
    /// moved into it when given (#208). The team's categories come back
    /// in the sidebar change sets.
    CreateCategory {
        /// The team whose sidebar gets it.
        team_id: String,
        /// Its title.
        name: String,
        /// A channel to move into it.
        channel_id: Option<String>,
    },
    /// Renames a category.
    RenameCategory {
        /// The category.
        category_id: String,
        /// Its new title.
        name: String,
    },
    /// Deletes a custom category; the server moves its channels back to
    /// their default categories.
    DeleteCategory {
        /// The category.
        category_id: String,
    },
    /// Moves channels to the top of another category, in this order.
    MoveToCategory {
        /// The channels: one from a row's menu, or all the picked ones.
        channel_ids: Vec<String>,
        /// Where it goes.
        category_id: String,
    },
    /// Renames a channel or changes its header, purpose or banner; a
    /// `None` in `patch` leaves that field alone. The channel comes back
    /// in [`ChangeSet::Channel`](crate::ChangeSet::Channel).
    PatchChannel {
        /// The channel.
        channel_id: String,
        /// What changes.
        patch: matty_api::ChannelPatch,
    },
    /// Changes these of the user's notification properties for a channel
    /// (`desktop`, `push`, `mark_unread`, `ignore_channel_mentions`).
    SetChannelNotifications {
        /// The channel.
        channel_id: String,
        /// The properties to change.
        props: std::collections::HashMap<String, String>,
    },
    /// Finds the server's people who are not on a team, for Invite people
    /// (#962); [`ChangeSet::TeamNonMembers`](crate::ChangeSet::TeamNonMembers)
    /// answers.
    TeamNonMembers {
        /// The team.
        team_id: String,
        /// Its membership follows linked groups: only their people.
        group_constrained: bool,
    },
    /// A team's settings, for a team admin (#987);
    /// [`ChangeSet::TeamSettings`](crate::ChangeSet::TeamSettings) answers.
    TeamSettings {
        /// The team.
        team_id: String,
    },
    /// The ids of a team's admins, for the Team Admin tag on profile
    /// cards; [`ChangeSet::TeamAdmins`](crate::ChangeSet::TeamAdmins)
    /// answers.
    TeamAdmins {
        /// The team.
        team_id: String,
    },
    /// A team's people and admins (#988);
    /// [`ChangeSet::TeamPeople`](crate::ChangeSet::TeamPeople) answers.
    TeamPeople {
        /// The team.
        team_id: String,
    },
    /// Makes someone a team admin or takes it away (#988); the people come
    /// back in [`ChangeSet::TeamPeople`](crate::ChangeSet::TeamPeople).
    TeamAdmin {
        /// The team.
        team_id: String,
        /// The person.
        user_id: String,
        /// Admin or not.
        admin: bool,
    },
    /// Removes someone from a team (#988); the people come back in
    /// [`ChangeSet::TeamPeople`](crate::ChangeSet::TeamPeople).
    RemoveFromTeam {
        /// The team.
        team_id: String,
        /// The person.
        user_id: String,
    },
    /// Changes a team's name, description or openness (#987); the team
    /// comes back in [`ChangeSet::TeamSettings`](crate::ChangeSet::TeamSettings).
    PatchTeam {
        /// The team.
        team_id: String,
        /// What to change.
        patch: matty_api::TeamPatch,
    },
    /// Moves `post_id`'s thread to `channel_id`; the server's post
    /// events move it here.
    MoveThread {
        /// The thread's root, or one of its replies.
        post_id: String,
        /// Where it goes.
        channel_id: String,
    },
    /// Replaces a team's invite link (#987); the team comes back in
    /// [`ChangeSet::TeamSettings`](crate::ChangeSet::TeamSettings).
    RegenerateInvite {
        /// The team.
        team_id: String,
    },
    /// Sets a team's icon from an image file's bytes and name, or with
    /// `None` removes it; the team comes back in
    /// [`ChangeSet::TeamSettings`](crate::ChangeSet::TeamSettings).
    SetTeamIcon {
        /// The team.
        team_id: String,
        /// The image's bytes and file name, or `None` to remove it.
        icon: Option<(Vec<u8>, String)>,
    },
    /// The user's signed-in sessions (#964);
    /// [`ChangeSet::Sessions`](crate::ChangeSet::Sessions) answers.
    Sessions,
    /// Whether the user still has to accept the server's custom terms of
    /// service, which an acceptance older than `re_acceptance_days` (0:
    /// never too old) needs again; [`ChangeSet::Terms`](crate::ChangeSet::Terms)
    /// answers.
    CheckTerms {
        /// Days an acceptance lasts, from the server's config.
        re_acceptance_days: u64,
    },
    /// Accepts or declines the terms `terms_id`;
    /// [`ChangeSet::Terms`](crate::ChangeSet::Terms) answers `None`.
    AnswerTerms {
        /// The terms shown.
        terms_id: String,
        /// I Agree, or I Disagree.
        accepted: bool,
    },
    /// Signs one of the user's sessions out (#964); the sessions come back
    /// in [`ChangeSet::Sessions`](crate::ChangeSet::Sessions).
    RevokeSession {
        /// The session.
        session_id: String,
    },
    /// The OAuth 2.0 apps the user let act for them (#958);
    /// [`ChangeSet::AuthorizedApps`](crate::ChangeSet::AuthorizedApps)
    /// answers.
    AuthorizedApps,
    /// Takes back the user's permission for an OAuth 2.0 app; the apps
    /// come back in [`ChangeSet::AuthorizedApps`](crate::ChangeSet::AuthorizedApps).
    DeauthorizeApp {
        /// The app's client ID.
        client_id: String,
    },
    /// Changes the user's password (#964);
    /// [`ChangeSet::PasswordChanged`](crate::ChangeSet::PasswordChanged)
    /// answers, or a failure.
    ChangePassword {
        /// The password now.
        current: String,
        /// The password to use from now on.
        new: String,
    },
    /// Deactivates the user's own account, where the server allows it
    /// (`EnableUserDeactivation`);
    /// [`ChangeSet::Deactivated`](crate::ChangeSet::Deactivated) answers,
    /// or a failure.
    DeactivateAccount,
    /// A new multi-factor secret to set up an authenticator app with
    /// (#1049); [`ChangeSet::MfaSecret`](crate::ChangeSet::MfaSecret)
    /// answers.
    MfaSecret,
    /// Turns multi-factor authentication on with a `code` from the app, or
    /// off (#1049); [`ChangeSet::Mfa`](crate::ChangeSet::Mfa) answers, or
    /// a failure.
    SetMfa {
        /// On or off.
        activate: bool,
        /// A code from the app; empty to turn it off.
        code: String,
    },
    /// A user group's people (#1057);
    /// [`ChangeSet::GroupMembers`](crate::ChangeSet::GroupMembers) answers.
    GroupMembers {
        /// The group.
        group_id: String,
    },
    /// Makes, renames, archives or changes the people of a custom user
    /// group (#1068). [`ChangeSet::Groups`](crate::ChangeSet::Groups) and,
    /// for an existing group,
    /// [`ChangeSet::GroupMembers`](crate::ChangeSet::GroupMembers) answer.
    ChangeGroup(GroupChange),
    /// A team's incoming webhooks and custom slash commands (#1071);
    /// [`ChangeSet::Integrations`](crate::ChangeSet::Integrations) answers.
    Integrations {
        /// The team.
        team_id: String,
    },
    /// A public link to a file, when the server allows them;
    /// [`ChangeSet::FileLink`](crate::ChangeSet::FileLink) answers.
    FileLink {
        /// The file.
        file_id: String,
    },
    /// Makes or deletes an incoming webhook or a custom slash command
    /// (#1071); the team's lists come back in
    /// [`ChangeSet::Integrations`](crate::ChangeSet::Integrations).
    ChangeIntegration(IntegrationChange),
    /// The user's personal access tokens;
    /// [`ChangeSet::AccessTokens`](crate::ChangeSet::AccessTokens) answers.
    AccessTokens,
    /// Makes a personal access token; its secret comes back once in
    /// [`ChangeSet::AccessTokens`](crate::ChangeSet::AccessTokens).
    CreateAccessToken {
        /// What it is for.
        description: String,
    },
    /// Turns a personal access token on or off.
    SetAccessTokenActive {
        /// The token's id, not its secret.
        token_id: String,
        /// On or off.
        active: bool,
    },
    /// Deletes a personal access token.
    RevokeAccessToken {
        /// The token's id, not its secret.
        token_id: String,
    },
    /// Adds people already on the server to a team (#962).
    AddTeamMembers {
        /// The team.
        team_id: String,
        /// The people.
        user_ids: Vec<String>,
    },
    /// Emails invites to a team (#962).
    InviteByEmail {
        /// The team.
        team_id: String,
        /// The addresses.
        emails: Vec<String>,
        /// Invite them as guests of these channels (#1275); empty invites
        /// them as members.
        guest_channels: Vec<String>,
        /// A guest invite's own words, sent in its email; may be empty.
        message: String,
    },
    /// Adds people to a channel; the counts come back in
    /// [`ChangeSet::Stats`](crate::ChangeSet::Stats).
    AddMembers {
        /// The channel.
        channel_id: String,
        /// The people.
        user_ids: Vec<String>,
    },
    /// Removes someone from a channel (#208); the new counts come back in
    /// [`ChangeSet::Stats`](crate::ChangeSet::Stats).
    RemoveMember {
        /// The channel.
        channel_id: String,
        /// The person.
        user_id: String,
    },
    /// Loads the named roles' permissions (#208);
    /// [`ChangeSet::Roles`](crate::ChangeSet::Roles) answers.
    Roles {
        /// Role names, such as `channel_user`.
        names: Vec<String>,
    },
    /// Loads the user's team memberships for their team roles (#208);
    /// [`ChangeSet::TeamMembers`](crate::ChangeSet::TeamMembers) answers.
    TeamRoles,
    /// Finds the team's people who are not in a channel, for Add members
    /// (#208); [`ChangeSet::NonMembers`](crate::ChangeSet::NonMembers)
    /// answers.
    NonMembers {
        /// The channel's team.
        team_id: String,
        /// The channel.
        channel_id: String,
        /// Its membership follows linked groups: only their members count.
        group_constrained: bool,
    },
    /// Loads a person's custom profile attributes (Enterprise) for their
    /// profile; [`ChangeSet::ProfileAttributes`](crate::ChangeSet::ProfileAttributes)
    /// answers, with none when the server has none or refuses.
    ProfileAttributes {
        /// The person.
        user_id: String,
    },
    /// Loads the user's own custom profile attributes for editing, after
    /// setting `values` (by field id) when given;
    /// [`ChangeSet::OwnProfileAttributes`](crate::ChangeSet::OwnProfileAttributes)
    /// answers, and [`ChangeSet::ProfileAttributes`](crate::ChangeSet::ProfileAttributes)
    /// for their profile.
    OwnProfileAttributes {
        /// The values to set first.
        values: Option<std::collections::HashMap<String, serde_json::Value>>,
    },
    /// Asks whether people may report messages in `team_id`'s channels;
    /// [`ChangeSet::ContentFlagging`](crate::ChangeSet::ContentFlagging)
    /// answers.
    ContentFlagging {
        /// The team.
        team_id: String,
    },
    /// Reveals a burn-on-read post for the reader, which starts its
    /// countdown; the post comes back with its words.
    RevealPost {
        /// The post.
        post_id: String,
    },
    /// Burns a burn-on-read post now: for the reader, or for everyone
    /// when the author asks.
    BurnPost {
        /// The post.
        post_id: String,
    },
    /// Drops a burn-on-read post whose time ran out from the local copy;
    /// the server already leaves it out.
    ForgetPost {
        /// The post.
        post_id: String,
    },
    /// Reports `post_id` to the team's content reviewers.
    FlagPost {
        /// The message.
        post_id: String,
        /// One of the admin's reasons.
        reason: String,
        /// Why, in the reporter's words; may be empty.
        comment: String,
    },
    /// Finds the teams everyone in a group message is in, where it may
    /// become a private channel;
    /// [`ChangeSet::CommonTeams`](crate::ChangeSet::CommonTeams) answers.
    CommonTeams {
        /// The group message.
        channel_id: String,
    },
    /// Finds a channel's first post on the first of `dates` (`YYYY-MM-DD`,
    /// in order) that has any, for Jump to date;
    /// [`ChangeSet::DateJump`](crate::ChangeSet::DateJump) answers.
    JumpToDate {
        /// The channel's team, whose search finds the posts.
        team_id: String,
        /// The channel to search.
        channel_id: String,
        /// The day picked, then the days after it to try: each as
        /// `YYYY-MM-DD` and its start in ms where the user is; none asks
        /// for the channel's first message ever (#1842).
        days: Vec<(String, i64)>,
        /// The user's offset from UTC in seconds, for the days' bounds.
        time_zone_offset: i32,
        /// Whether the channel shows only thread roots.
        collapsed_threads: bool,
    },
    /// Loads a channel's files for Channel files (#208);
    /// [`ChangeSet::ChannelFiles`](crate::ChangeSet::ChannelFiles) answers.
    ChannelFiles {
        /// The channel's team, whose file search finds them.
        team_id: String,
        /// The channel.
        channel_id: String,
    },
    /// Loads a channel's people and its admins (#208);
    /// [`ChangeSet::ChannelMembers`](crate::ChangeSet::ChannelMembers)
    /// answers.
    ChannelMembers {
        /// The channel.
        channel_id: String,
    },
    /// Makes a member a channel admin, or a plain member again (#208); the
    /// channel's people come back in
    /// [`ChangeSet::ChannelMembers`](crate::ChangeSet::ChannelMembers).
    SetChannelAdmin {
        /// The channel.
        channel_id: String,
        /// The member.
        user_id: String,
        /// Whether they become an admin.
        admin: bool,
    },
    /// Searches the team's messages;
    /// [`ChangeSet::Search`](crate::ChangeSet::Search) answers.
    Search {
        /// The team.
        team_id: String,
        /// What the user typed, modifiers included.
        terms: String,
        /// The user's offset from UTC in seconds, for `on:` and the like.
        time_zone_offset: i32,
        /// Which page of results, from 0.
        page: u32,
        /// Every team the user is on, not just `team_id`.
        all_teams: bool,
    },
    /// Presses an interactive message's button, or picks `selected_option`
    /// from its menu (#211);
    /// [`ChangeSet::PostActionDone`](crate::ChangeSet::PostActionDone) or a
    /// failure answers.
    RunPostAction {
        /// The post.
        post_id: String,
        /// The button or menu.
        action_id: String,
        /// The menu option picked; `None` for a button.
        selected_option: Option<String>,
        /// The action's cookie, which an ephemeral post needs.
        cookie: String,
    },
    /// Sends an interactive dialog's values to its integration, or with
    /// `cancelled` set and no values, that the user closed it (#211);
    /// [`ChangeSet::DialogSubmitted`](crate::ChangeSet::DialogSubmitted) or
    /// a failure answers.
    SubmitDialog {
        /// The dialog's integration URL.
        url: String,
        /// The dialog's callback id.
        callback_id: String,
        /// The dialog's state, sent back unchanged.
        state: String,
        /// The channel the user was in.
        channel_id: String,
        /// That channel's team.
        team_id: String,
        /// The values by field name.
        submission: std::collections::HashMap<String, serde_json::Value>,
        /// The user closed it instead.
        cancelled: bool,
        /// (Mattermost 11) A field marked `refresh` changed: this asks
        /// the integration for the form again rather than submitting it.
        refresh: bool,
    },
    /// Asks the server what may come next in a slash command the user is
    /// typing (#210): command names, subcommands or a plugin's argument
    /// values; [`ChangeSet::CommandSuggestions`](crate::ChangeSet::CommandSuggestions)
    /// answers, empty when the server has none or could not be asked.
    SuggestCommands {
        /// The channel's team.
        team_id: String,
        /// The channel the user is typing in.
        channel_id: String,
        /// The thread when typing a reply; empty in the channel.
        root_id: String,
        /// The line so far, from its `/`.
        user_input: String,
    },
    /// Runs a slash command on the server (#210);
    /// [`ChangeSet::CommandRan`](crate::ChangeSet::CommandRan) answers, or
    /// offline a failure with the action `run command`.
    ExecuteCommand {
        /// The channel's team; empty for a direct or group message.
        team_id: String,
        /// The channel the user typed it in.
        channel_id: String,
        /// The thread when typed in a reply; empty in the channel.
        root_id: String,
        /// The whole line, from its `/`.
        command: String,
    },
    /// Asks the server to remind the user of a post at `target_time`
    /// (Unix seconds); only a failure answers.
    SetReminder {
        /// The post.
        post_id: String,
        /// When, in Unix seconds.
        target_time: i64,
    },
    /// Has the server send the user a test notification, as a direct
    /// message from its system bot; only a failure answers.
    SendTestNotification,
    /// Loads a listing; [`ChangeSet::Listing`](crate::ChangeSet::Listing)
    /// answers.
    LoadListing(crate::Listing),
    /// Saves or unsaves a post for the user (a `flagged_post` preference);
    /// [`ChangeSet::Saved`](crate::ChangeSet::Saved) follows at once.
    SetSaved {
        /// The post.
        post_id: String,
        /// Save it, or unsave it.
        saved: bool,
    },
    /// Pins or unpins a post in its channel; the post comes back edited
    /// over the WebSocket.
    SetPinned {
        /// The post.
        post_id: String,
        /// Pin it, or unpin it.
        pinned: bool,
    },
    /// Acknowledges a post that asked for it, or takes the
    /// acknowledgement back (#220). Shown at once; undone if the server
    /// refuses, as it does past its window for taking one back.
    Acknowledge {
        /// The post.
        post_id: String,
        /// Acknowledge it, or take it back.
        acknowledged: bool,
    },
    /// Schedules a message, or changes a scheduled one when it has an id
    /// (#220); [`ChangeSet::Scheduled`](crate::ChangeSet::Scheduled)
    /// follows the server's answer.
    Schedule(Box<matty_api::models::ScheduledPost>),
    /// Sends a scheduled message now: it goes through the outbox like any
    /// post and leaves the scheduled list.
    SendScheduledNow {
        /// The scheduled message.
        id: String,
    },
    /// Deletes a scheduled message.
    DeleteScheduled {
        /// The scheduled message.
        id: String,
    },
    /// Creates a channel the user is then in;
    /// [`ChangeSet::ChannelReady`](crate::ChangeSet::ChannelReady) follows.
    CreateChannel {
        /// The team.
        team_id: String,
        /// The URL handle.
        name: String,
        /// The name people see.
        display_name: String,
        /// What it is for; may be empty.
        purpose: String,
        /// Private instead of public.
        private: bool,
    },
}

impl std::fmt::Debug for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Connect { .. } => f.write_str("Connect"),
            Self::ShowCache => f.write_str("ShowCache"),
            Self::Prefetch { channel_id } => f
                .debug_struct("Prefetch")
                .field("channel_id", channel_id)
                .finish(),
            Self::HoldPost {
                pending_post_id,
                seconds,
            } => f
                .debug_struct("HoldPost")
                .field("pending_post_id", pending_post_id)
                .field("seconds", seconds)
                .finish(),
            Self::WatchUsers { ids } => f.debug_struct("WatchUsers").field("ids", ids).finish(),
            Self::Peek { channel_id } => f
                .debug_struct("Peek")
                .field("channel_id", channel_id)
                .finish(),
            Self::Bookmark(command) => f.debug_tuple("Bookmark").field(command).finish(),
            Self::App(command) => f.debug_tuple("App").field(command).finish(),
            Self::SignOut => f.write_str("SignOut"),
            Self::Event(event) => f.debug_tuple("Event").field(event).finish(),
            Self::SetCacheLimit { bytes } => f
                .debug_struct("SetCacheLimit")
                .field("bytes", bytes)
                .finish(),
            Self::ClearMedia => f.write_str("ClearMedia"),
            Self::SetCollapsedThreads { on } => f
                .debug_struct("SetCollapsedThreads")
                .field("on", on)
                .finish(),
            Self::SetPreferences { preferences } => f
                .debug_struct("SetPreferences")
                .field("preferences", preferences)
                .finish(),
            Self::DeletePreferences { preferences } => f
                .debug_struct("DeletePreferences")
                .field("preferences", preferences)
                .finish(),
            Self::SetFavorite {
                channel_id,
                favorite,
            } => f
                .debug_struct("SetFavorite")
                .field("channel_id", channel_id)
                .field("favorite", favorite)
                .finish(),
            Self::CloseDirect { channel_id } => f
                .debug_struct("CloseDirect")
                .field("channel_id", channel_id)
                .finish(),
            Self::OpenChannel { channel_id } => f
                .debug_struct("OpenChannel")
                .field("channel_id", channel_id)
                .finish(),
            Self::LoadOlder { channel_id } => f
                .debug_struct("LoadOlder")
                .field("channel_id", channel_id)
                .finish(),
            Self::LoadNewer { channel_id } => f
                .debug_struct("LoadNewer")
                .field("channel_id", channel_id)
                .finish(),
            Self::LoadAround {
                channel_id,
                post_id,
            } => f
                .debug_struct("LoadAround")
                .field("channel_id", channel_id)
                .field("post_id", post_id)
                .finish(),
            Self::LoadLatest { channel_id } => f
                .debug_struct("LoadLatest")
                .field("channel_id", channel_id)
                .finish(),
            Self::CloseChannel { channel_id } => f
                .debug_struct("CloseChannel")
                .field("channel_id", channel_id)
                .finish(),
            Self::OpenThread { root_id } => f
                .debug_struct("OpenThread")
                .field("root_id", root_id)
                .finish(),
            Self::CloseThread { root_id } => f
                .debug_struct("CloseThread")
                .field("root_id", root_id)
                .finish(),
            Self::LoadOlderReplies { root_id } => f
                .debug_struct("LoadOlderReplies")
                .field("root_id", root_id)
                .finish(),
            Self::LoadMoreThreads { team_id } => f
                .debug_struct("LoadMoreThreads")
                .field("team_id", team_id)
                .finish(),
            Self::OpenThreadList { team_id } => f
                .debug_struct("OpenThreadList")
                .field("team_id", team_id)
                .finish(),
            Self::CloseThreadList { team_id } => f
                .debug_struct("CloseThreadList")
                .field("team_id", team_id)
                .finish(),
            Self::ReadThread { team_id, root_id } => f
                .debug_struct("ReadThread")
                .field("team_id", team_id)
                .field("root_id", root_id)
                .finish(),
            Self::UnreadThread { team_id, root_id } => f
                .debug_struct("UnreadThread")
                .field("team_id", team_id)
                .field("root_id", root_id)
                .finish(),
            Self::ReadAllThreads { team_id } => f
                .debug_struct("ReadAllThreads")
                .field("team_id", team_id)
                .finish(),
            Self::FollowThread {
                team_id,
                root_id,
                follow,
            } => f
                .debug_struct("FollowThread")
                .field("team_id", team_id)
                .field("root_id", root_id)
                .field("follow", follow)
                .finish(),
            Self::Resync => f.write_str("Resync"),
            Self::Reconnect => f.write_str("Reconnect"),
            Self::SendPost {
                pending_post_id,
                channel_id,
                root_id,
                ..
            } => f
                .debug_struct("SendPost")
                .field("pending_post_id", pending_post_id)
                .field("channel_id", channel_id)
                .field("root_id", root_id)
                .finish_non_exhaustive(),
            Self::Retry { pending_post_id } => f
                .debug_struct("Retry")
                .field("pending_post_id", pending_post_id)
                .finish(),
            Self::Discard { pending_post_id } => f
                .debug_struct("Discard")
                .field("pending_post_id", pending_post_id)
                .finish(),
            Self::EditPost { post_id, .. } => f
                .debug_struct("EditPost")
                .field("post_id", post_id)
                .finish_non_exhaustive(),
            Self::RemoveLinkPreview { post_id } => f
                .debug_struct("RemoveLinkPreview")
                .field("post_id", post_id)
                .finish(),
            Self::DeletePost { post_id } => f
                .debug_struct("DeletePost")
                .field("post_id", post_id)
                .finish(),
            Self::HoldDelete { post_id, seconds } => f
                .debug_struct("HoldDelete")
                .field("post_id", post_id)
                .field("seconds", seconds)
                .finish(),
            Self::KeepPost { post_id } => f
                .debug_struct("KeepPost")
                .field("post_id", post_id)
                .finish(),
            Self::ViewChannel {
                channel_id,
                prev_channel_id,
            } => f
                .debug_struct("ViewChannel")
                .field("channel_id", channel_id)
                .field("prev_channel_id", prev_channel_id)
                .finish(),
            Self::MarkUnread { post_id } => f
                .debug_struct("MarkUnread")
                .field("post_id", post_id)
                .finish(),
            Self::MarkChannelUnread {
                channel_id,
                after_ms,
            } => f
                .debug_struct("MarkChannelUnread")
                .field("channel_id", channel_id)
                .field("after_ms", after_ms)
                .finish(),
            Self::ToggleReaction {
                post_id,
                emoji_name,
            } => f
                .debug_struct("ToggleReaction")
                .field("post_id", post_id)
                .field("emoji_name", emoji_name)
                .finish(),
            Self::SaveDraft {
                channel_id,
                root_id,
                ..
            } => f
                .debug_struct("SaveDraft")
                .field("channel_id", channel_id)
                .field("root_id", root_id)
                .finish_non_exhaustive(),
            Self::Typing {
                channel_id,
                parent_id,
            } => f
                .debug_struct("Typing")
                .field("channel_id", channel_id)
                .field("parent_id", parent_id)
                .finish(),
            Self::Activity { active } => write!(f, "Activity({active})"),
            Self::SetStatus { status, .. } => f
                .debug_struct("SetStatus")
                .field("status", status)
                .finish_non_exhaustive(),
            // Keywords are the user's own words: keep them out of logs.
            Self::SetNotifyProps { .. } => f.write_str("SetNotifyProps"),
            Self::SetCustomStatus { .. } => f.write_str("SetCustomStatus"),
            Self::UpdateProfile { .. } => f.write_str("UpdateProfile"),
            Self::SetUserProp { key, .. } => write!(f, "SetUserProp({key})"),
            Self::SetPicture { picture } => f
                .debug_struct("SetPicture")
                .field("bytes", &picture.as_ref().map(|(bytes, _)| bytes.len()))
                .finish(),
            Self::AddEmoji { name, image } => f
                .debug_struct("AddEmoji")
                .field("name", name)
                .field("bytes", &image.0.len())
                .finish(),
            Self::DeleteEmoji { emoji_id } => f
                .debug_struct("DeleteEmoji")
                .field("emoji_id", emoji_id)
                .finish(),
            Self::MoveCategory { .. } => f.write_str("MoveCategory"),
            Self::MoveChannel { .. } => f.write_str("MoveChannel"),
            Self::SortCategory { .. } => f.write_str("SortCategory"),
            Self::MuteCategory { .. } => f.write_str("MuteCategory"),
            Self::PlaceCategory { .. } => f.write_str("PlaceCategory"),
            Self::PlaceChannel { .. } => f.write_str("PlaceChannel"),
            Self::OpenDirect { user_ids } => f
                .debug_struct("OpenDirect")
                .field("user_ids", user_ids)
                .finish(),
            Self::JoinChannel { channel_id } => f
                .debug_struct("JoinChannel")
                .field("channel_id", channel_id)
                .finish(),
            Self::ResolveLink { query } => {
                f.debug_struct("ResolveLink").field("query", query).finish()
            }
            // A half-typed name is the user's own words: keep it out of logs.
            Self::SuggestPeople { .. } => f.write_str("SuggestPeople"),
            Self::LeaveChannel { channel_id } => f
                .debug_struct("LeaveChannel")
                .field("channel_id", channel_id)
                .finish(),
            Self::ArchiveChannel { channel_id } => f
                .debug_struct("ArchiveChannel")
                .field("channel_id", channel_id)
                .finish(),
            Self::UnarchiveChannel { channel_id } => f
                .debug_struct("UnarchiveChannel")
                .field("channel_id", channel_id)
                .finish(),
            Self::ConvertGroup {
                channel_id,
                team_id,
                ..
            } => f
                .debug_struct("ConvertGroup")
                .field("channel_id", channel_id)
                .field("team_id", team_id)
                .finish(),
            Self::ConvertToPublic { channel_id } => f
                .debug_struct("ConvertToPublic")
                .field("channel_id", channel_id)
                .finish(),
            Self::ConvertToPrivate { channel_id } => f
                .debug_struct("ConvertToPrivate")
                .field("channel_id", channel_id)
                .finish(),
            Self::Browse { team_id } => f.debug_struct("Browse").field("team_id", team_id).finish(),
            Self::BrowseTeams => f.write_str("BrowseTeams"),
            Self::JoinTeam { team_id } => f
                .debug_struct("JoinTeam")
                .field("team_id", team_id)
                .finish(),
            // The invite id lets anyone join, so it stays out of logs.
            Self::CreateTeam { display_name, name } => f
                .debug_struct("CreateTeam")
                .field("display_name", display_name)
                .field("name", name)
                .finish(),
            Self::JoinTeamByInvite { .. } => {
                f.debug_struct("JoinTeamByInvite").finish_non_exhaustive()
            }
            Self::LeaveTeam { team_id } => f
                .debug_struct("LeaveTeam")
                .field("team_id", team_id)
                .finish(),
            Self::Upload {
                upload_id,
                channel_id,
                file_name,
                bytes,
            } => f
                .debug_struct("Upload")
                .field("upload_id", upload_id)
                .field("channel_id", channel_id)
                .field("file_name", file_name)
                .field("bytes", &bytes.len())
                .finish(),
            Self::LoadImage { file_id, size } => f
                .debug_struct("LoadImage")
                .field("file_id", file_id)
                .field("size", size)
                .finish(),
            Self::LoadLinkPreview { .. } => {
                f.debug_struct("LoadLinkPreview").finish_non_exhaustive()
            }
            Self::LoadRemoteImage { .. } => {
                f.debug_struct("LoadRemoteImage").finish_non_exhaustive()
            }
            Self::SearchGifs { offset, .. } => f
                .debug_struct("SearchGifs")
                .field("offset", offset)
                .finish_non_exhaustive(),
            Self::LoadPicture {
                picture,
                id,
                version,
            } => f
                .debug_struct("LoadPicture")
                .field("picture", picture)
                .field("id", id)
                .field("version", version)
                .finish(),
            Self::Download { file_id, .. } => f
                .debug_struct("Download")
                .field("file_id", file_id)
                .finish_non_exhaustive(),
            Self::CancelUpload { upload_id } => f
                .debug_struct("CancelUpload")
                .field("upload_id", upload_id)
                .finish(),
            Self::CreateCategory {
                team_id,
                channel_id,
                ..
            } => f
                .debug_struct("CreateCategory")
                .field("team_id", team_id)
                .field("channel_id", channel_id)
                .finish_non_exhaustive(),
            Self::RenameCategory { category_id, .. } => f
                .debug_struct("RenameCategory")
                .field("category_id", category_id)
                .finish_non_exhaustive(),
            Self::DeleteCategory { category_id } => f
                .debug_struct("DeleteCategory")
                .field("category_id", category_id)
                .finish(),
            Self::MoveToCategory {
                channel_ids,
                category_id,
            } => f
                .debug_struct("MoveToCategory")
                .field("channel_ids", channel_ids)
                .field("category_id", category_id)
                .finish(),
            Self::PatchChannel { channel_id, .. } => f
                .debug_struct("PatchChannel")
                .field("channel_id", channel_id)
                .finish_non_exhaustive(),
            Self::SetChannelNotifications { channel_id, props } => f
                .debug_struct("SetChannelNotifications")
                .field("channel_id", channel_id)
                .field("props", props)
                .finish(),
            Self::ProfileAttributes { user_id } => f
                .debug_struct("ProfileAttributes")
                .field("user_id", user_id)
                .finish(),
            // The values are the user's own details.
            Self::OwnProfileAttributes { values } => f
                .debug_struct("OwnProfileAttributes")
                .field("values", &values.as_ref().map(|values| values.len()))
                .finish(),
            Self::RevealPost { post_id } => f
                .debug_struct("RevealPost")
                .field("post_id", post_id)
                .finish(),
            Self::BurnPost { post_id } => f
                .debug_struct("BurnPost")
                .field("post_id", post_id)
                .finish(),
            Self::ForgetPost { post_id } => f
                .debug_struct("ForgetPost")
                .field("post_id", post_id)
                .finish(),
            Self::ContentFlagging { team_id } => f
                .debug_struct("ContentFlagging")
                .field("team_id", team_id)
                .finish(),
            Self::FlagPost {
                post_id, reason, ..
            } => f
                .debug_struct("FlagPost")
                .field("post_id", post_id)
                .field("reason", reason)
                .finish_non_exhaustive(),
            Self::CommonTeams { channel_id } => f
                .debug_struct("CommonTeams")
                .field("channel_id", channel_id)
                .finish(),
            Self::JumpToDate {
                channel_id, days, ..
            } => f
                .debug_struct("JumpToDate")
                .field("channel_id", channel_id)
                .field("days", days)
                .finish_non_exhaustive(),
            Self::TeamNonMembers {
                team_id,
                group_constrained,
            } => f
                .debug_struct("TeamNonMembers")
                .field("team_id", team_id)
                .field("group_constrained", group_constrained)
                .finish(),
            Self::TeamSettings { team_id } => f
                .debug_struct("TeamSettings")
                .field("team_id", team_id)
                .finish(),
            Self::TeamAdmins { team_id } => f
                .debug_struct("TeamAdmins")
                .field("team_id", team_id)
                .finish(),
            Self::TeamPeople { team_id } => f
                .debug_struct("TeamPeople")
                .field("team_id", team_id)
                .finish(),
            Self::TeamAdmin {
                team_id,
                user_id,
                admin,
            } => f
                .debug_struct("TeamAdmin")
                .field("team_id", team_id)
                .field("user_id", user_id)
                .field("admin", admin)
                .finish(),
            Self::RemoveFromTeam { team_id, user_id } => f
                .debug_struct("RemoveFromTeam")
                .field("team_id", team_id)
                .field("user_id", user_id)
                .finish(),
            Self::PatchTeam { team_id, patch } => f
                .debug_struct("PatchTeam")
                .field("team_id", team_id)
                .field("patch", patch)
                .finish(),
            Self::MoveThread {
                post_id,
                channel_id,
            } => f
                .debug_struct("MoveThread")
                .field("post_id", post_id)
                .field("channel_id", channel_id)
                .finish(),
            Self::RegenerateInvite { team_id } => f
                .debug_struct("RegenerateInvite")
                .field("team_id", team_id)
                .finish(),
            Self::SetTeamIcon { team_id, icon } => f
                .debug_struct("SetTeamIcon")
                .field("team_id", team_id)
                .field("icon", &icon.as_ref().map(|(_, name)| name))
                .finish(),
            Self::Sessions => f.write_str("Sessions"),
            Self::CheckTerms { re_acceptance_days } => f
                .debug_struct("CheckTerms")
                .field("re_acceptance_days", re_acceptance_days)
                .finish(),
            Self::AnswerTerms { terms_id, accepted } => f
                .debug_struct("AnswerTerms")
                .field("terms_id", terms_id)
                .field("accepted", accepted)
                .finish(),
            Self::RevokeSession { session_id } => f
                .debug_struct("RevokeSession")
                .field("session_id", session_id)
                .finish(),
            Self::AuthorizedApps => f.write_str("AuthorizedApps"),
            Self::DeauthorizeApp { client_id } => f
                .debug_struct("DeauthorizeApp")
                .field("client_id", client_id)
                .finish(),
            Self::ChangePassword { .. } => f.write_str("ChangePassword"),
            Self::DeactivateAccount => f.write_str("DeactivateAccount"),
            Self::MfaSecret => f.write_str("MfaSecret"),
            Self::SetMfa { activate, .. } => write!(f, "SetMfa({activate})"),
            Self::GroupMembers { group_id } => f
                .debug_struct("GroupMembers")
                .field("group_id", group_id)
                .finish(),
            Self::ChangeGroup(change) => f.debug_tuple("ChangeGroup").field(change).finish(),
            Self::Integrations { team_id } => f
                .debug_struct("Integrations")
                .field("team_id", team_id)
                .finish(),
            Self::FileLink { file_id } => f
                .debug_struct("FileLink")
                .field("file_id", file_id)
                .finish(),
            // A command carries its token, which stays out of logs.
            Self::ChangeIntegration(change) => f
                .debug_struct("ChangeIntegration")
                .field("team_id", &change.team_id())
                .finish_non_exhaustive(),
            Self::AccessTokens => f.write_str("AccessTokens"),
            Self::CreateAccessToken { .. } => f.write_str("CreateAccessToken"),
            Self::SetAccessTokenActive { token_id, active } => f
                .debug_struct("SetAccessTokenActive")
                .field("token_id", token_id)
                .field("active", active)
                .finish(),
            Self::RevokeAccessToken { token_id } => f
                .debug_struct("RevokeAccessToken")
                .field("token_id", token_id)
                .finish(),
            Self::AddTeamMembers { team_id, user_ids } => f
                .debug_struct("AddTeamMembers")
                .field("team_id", team_id)
                .field("user_ids", user_ids)
                .finish(),
            Self::InviteByEmail {
                team_id,
                emails,
                guest_channels,
                ..
            } => f
                .debug_struct("InviteByEmail")
                .field("team_id", team_id)
                .field("emails", &emails.len())
                .field("guest_channels", guest_channels)
                .finish(),
            Self::AddMembers {
                channel_id,
                user_ids,
            } => f
                .debug_struct("AddMembers")
                .field("channel_id", channel_id)
                .field("user_ids", user_ids)
                .finish(),
            Self::RemoveMember {
                channel_id,
                user_id,
            } => f
                .debug_struct("RemoveMember")
                .field("channel_id", channel_id)
                .field("user_id", user_id)
                .finish(),
            Self::Roles { names } => f.debug_struct("Roles").field("names", names).finish(),
            Self::TeamRoles => f.write_str("TeamRoles"),
            Self::NonMembers {
                team_id,
                channel_id,
                group_constrained,
            } => f
                .debug_struct("NonMembers")
                .field("team_id", team_id)
                .field("channel_id", channel_id)
                .field("group_constrained", group_constrained)
                .finish(),
            Self::ChannelFiles {
                team_id,
                channel_id,
            } => f
                .debug_struct("ChannelFiles")
                .field("team_id", team_id)
                .field("channel_id", channel_id)
                .finish(),
            Self::ChannelMembers { channel_id } => f
                .debug_struct("ChannelMembers")
                .field("channel_id", channel_id)
                .finish(),
            Self::SetChannelAdmin {
                channel_id,
                user_id,
                admin,
            } => f
                .debug_struct("SetChannelAdmin")
                .field("channel_id", channel_id)
                .field("user_id", user_id)
                .field("admin", admin)
                .finish(),
            Self::Search { team_id, .. } => f
                .debug_struct("Search")
                .field("team_id", team_id)
                .finish_non_exhaustive(),
            Self::RunPostAction {
                post_id, action_id, ..
            } => f
                .debug_struct("RunPostAction")
                .field("post_id", post_id)
                .field("action_id", action_id)
                .finish_non_exhaustive(),
            // The values may hold a password: only the dialog is named.
            Self::SuggestCommands { user_input, .. } => f
                .debug_struct("SuggestCommands")
                .field("user_input", user_input)
                .finish_non_exhaustive(),
            // The line may hold anything the user typed.
            Self::ExecuteCommand { channel_id, .. } => f
                .debug_struct("ExecuteCommand")
                .field("channel_id", channel_id)
                .finish_non_exhaustive(),
            Self::SubmitDialog {
                callback_id,
                cancelled,
                ..
            } => f
                .debug_struct("SubmitDialog")
                .field("callback_id", callback_id)
                .field("cancelled", cancelled)
                .finish_non_exhaustive(),
            Self::SetReminder {
                post_id,
                target_time,
            } => f
                .debug_struct("SetReminder")
                .field("post_id", post_id)
                .field("target_time", target_time)
                .finish(),
            Self::SendTestNotification => f.write_str("SendTestNotification"),
            Self::LoadListing(listing) => f.debug_tuple("LoadListing").field(listing).finish(),
            Self::SetSaved { post_id, saved } => f
                .debug_struct("SetSaved")
                .field("post_id", post_id)
                .field("saved", saved)
                .finish(),
            Self::SetPinned { post_id, pinned } => f
                .debug_struct("SetPinned")
                .field("post_id", post_id)
                .field("pinned", pinned)
                .finish(),
            Self::FindPeople { team_id } => f
                .debug_struct("FindPeople")
                .field("team_id", team_id)
                .finish(),
            Self::Acknowledge {
                post_id,
                acknowledged,
            } => f
                .debug_struct("Acknowledge")
                .field("post_id", post_id)
                .field("acknowledged", acknowledged)
                .finish(),
            // The message is the user's own words.
            Self::Schedule(post) => f
                .debug_struct("Schedule")
                .field("id", &post.id)
                .field("channel_id", &post.channel_id)
                .finish_non_exhaustive(),
            Self::SendScheduledNow { id } => {
                f.debug_struct("SendScheduledNow").field("id", id).finish()
            }
            Self::DeleteScheduled { id } => {
                f.debug_struct("DeleteScheduled").field("id", id).finish()
            }
            Self::CreateChannel { team_id, name, .. } => f
                .debug_struct("CreateChannel")
                .field("team_id", team_id)
                .field("name", name)
                .finish_non_exhaustive(),
        }
    }
}

// Messages go through the channel one at a time; boxing every command to
// shrink the rare small variants would cost an allocation per command.
#[allow(clippy::large_enum_variant)]
pub(crate) enum Message {
    Command(Command),
    Subscribe(async_channel::Sender<ChangeSet>),
}

/// What a subscriber has of an open channel: its `update_at`, its
/// `delete_at` (archiving and restoring need not move `update_at`, #965)
/// and the user's notification properties for it.
type SentChannel = (i64, i64, Option<std::collections::HashMap<String, String>>);

/// Search results asked for at once.
const SEARCH_PAGE: u32 = 60;
/// GIFs per GIPHY page: enough to fill the picker and start it scrolling.
const GIF_PAGE: u32 = 24;

/// What a batch touched, so each view gets one fresh snapshot.
#[derive(Default)]
pub(crate) struct Dirty {
    /// Channels whose posts changed.
    pub(crate) channels: BTreeSet<String>,
    /// Thread roots whose thread changed.
    pub(crate) threads: BTreeSet<String>,
    /// Teams whose Threads list changed.
    pub(crate) thread_lists: BTreeSet<String>,
    /// Channels whose outbox changed.
    pub(crate) outbox: BTreeSet<String>,
    /// Teams whose sidebar changed.
    pub(crate) teams: BTreeSet<String>,
    /// Every team's sidebar changed (a direct message, a user's name).
    pub(crate) all_teams: bool,
    /// The team rail's badges changed.
    pub(crate) unreads: bool,
    /// The custom emoji list changed, or a new subscriber needs it.
    pub(crate) emoji: bool,
    /// Preferences changed.
    pub(crate) preferences: bool,
    /// The saved posts may have changed.
    pub(crate) saved: bool,
    /// The cache lost track of the server and must catch up (#37).
    pub(crate) resync: bool,
    /// Change sets that carry their own data.
    pub(crate) direct: Vec<ChangeSet>,
    /// Changes to the scheduled messages (#220).
    pub(crate) scheduled: Vec<crate::priority::ScheduledChange>,
}

/// The signed-in session the engine loads with.
struct Session {
    client: Client,
    /// Empty until the account has loaded.
    user_id: String,
    collapsed_threads: bool,
    /// Open channels fetched over this session.
    fetched: BTreeSet<String>,
    /// The channel to fetch once the account has loaded
    /// ([`Command::Prefetch`]).
    prefetch: Option<String>,
    /// Images asked for before the account loaded; they are fetched once
    /// it has. Dropping them left those tiles blank for the whole run (#881).
    waiting_images: Vec<(String, ImageSize)>,
    load: JoinHandle<()>,
    /// How many times in a row the account has failed to load.
    load_failures: u32,
    /// The account did not load and nothing is loading it: it goes again
    /// after a wait, or at once when the socket connects.
    load_waiting: bool,
    /// The load stopped at the server's multi-factor requirement; it runs
    /// again once the user turns MFA on.
    mfa_blocked: bool,
    /// The WebSocket; dropping it closes the connection.
    socket: WsClient,
    /// The socket has been connected before, so the next connect is a
    /// reconnect that needs a catch-up.
    was_connected: bool,
    /// False once a socket that was connected drops; queued sends wait
    /// for it to come back. Before the first connect sends go over REST
    /// as soon as they are written.
    online: bool,
    /// A resync is running; another request waits for it.
    resyncing: bool,
    resync_again: bool,
    /// The cache held posts from an earlier run. Nothing reports what
    /// changed in them while Matty was closed (a delete leaves no trace in
    /// the latest page), so the first load ends with a catch-up.
    catch_up_cache: bool,
}

impl Session {
    /// Loads the account again now, if it failed to load and no load is
    /// running.
    fn load_again(&mut self, loaded: &mpsc::UnboundedSender<Loaded>) {
        if std::mem::take(&mut self.load_waiting) {
            self.load.abort();
            self.load = matty_api::rt::spawn(load::run(self.client.clone(), loaded.clone()));
        }
    }
}

pub(crate) struct Engine {
    store: Store,
    /// The signed-in user, from the cache until the account loads.
    me: Option<String>,
    capabilities: Option<ServerCapabilities>,
    open_channels: BTreeSet<String>,
    /// Channels whose posts last failed to load.
    failed_channels: BTreeSet<String>,
    /// The cache cap Settings asked for, and when eviction last ran.
    cache_cap: Option<i64>,
    evicted_at: Option<Instant>,
    open_threads: BTreeSet<String>,
    open_thread_lists: BTreeSet<String>,
    subscribers: Vec<async_channel::Sender<ChangeSet>>,
    /// Authors already sent in [`ChangeSet::Users`], and those asked of
    /// the server, so neither repeats.
    sent_users: BTreeSet<String>,
    asked_users: BTreeSet<String>,
    /// Open channels sent in [`ChangeSet::Channel`], by their `update_at`,
    /// so a posts change does not repeat them.
    sent_channels: std::collections::BTreeMap<String, SentChannel>,
    /// Counts that arrived for a channel before it opened (fetched with a
    /// [`Command::Prefetch`]), shown the moment it does: the header would
    /// otherwise read 0 members until its own fetch answers.
    early_stats: std::collections::BTreeMap<String, Arc<ChannelStats>>,
    /// A channel peeked at ([`Command::Peek`]) whose posts are still on
    /// their way.
    peeking: Option<String>,
    session: Option<Session>,
    /// The web demo's sample workspace: there is no server, so sends,
    /// reactions, saves and acknowledgements stay on this page and read as
    /// done, instead of "You're offline".
    demo: bool,
    loaded: mpsc::UnboundedSender<Loaded>,
    loaded_inbox: Option<mpsc::UnboundedReceiver<Loaded>>,
    typing: TypingThrottle,
    /// Each open channel's member count, from its stats: big channels get
    /// no typing notices (`MaxNotificationsPerChannel`).
    member_counts: std::collections::HashMap<String, i64>,
    /// Post authors whose statuses are still to be asked for (#135).
    statuses: StatusBatcher,
    /// Which status poll is current: a poll whose number is older ends
    /// (see [`Loaded::StatusesPoll`]).
    status_poll: u64,
    /// Posts held back before they go, until when (#1489).
    holds: std::collections::HashMap<String, Instant>,
    /// Held deletes on their way to the server (#1542), so a second wake
    /// does not send one twice.
    deleting: BTreeSet<String>,
    /// Scheduled rows stay visible until the server confirms cancellation.
    cancelling: BTreeSet<String>,
    /// The newest edit of each post still on its way: it closes when that
    /// edit's request is done. Each write runs as its own task, so two
    /// edits of one post (an edit and its Undo) could otherwise reach the
    /// server in either order; each waits for the one before it instead.
    editing: std::collections::HashMap<String, async_channel::Receiver<()>>,
    /// Uploads still sending, by the caller's id; aborting one cancels it.
    uploads: std::collections::HashMap<String, JoinHandle<()>>,
    /// Where images are kept between runs; without it they are fetched
    /// each time.
    media: Option<matty_store::media::MediaCache>,
    /// Media keys read since the last batched LRU touch flush.
    touched_media: Vec<String>,
    /// How far back each open channel's snapshot reaches beyond the
    /// latest [`POSTS_WINDOW`] posts.
    history: std::collections::HashMap<String, History>,
    /// Per channel, the queued send on its way. A channel sends one at a
    /// time so its posts reach the server in order (#194).
    sending: std::collections::HashMap<String, String>,
    /// How many times in a row the connected server answered a queued send
    /// with a fault of its own, by pending id, and when it first did.
    server_faults: std::collections::HashMap<String, (u32, Instant)>,
    /// Per channel, the creation time at or before which stored posts are
    /// left over from a jump into the past that was given up (Jump to
    /// latest, or leaving the channel) and may not join the latest posts;
    /// the latest snapshot leaves them out until older pages reach them.
    floors: std::collections::HashMap<String, i64>,
    /// Thumbnails on their way from the server.
    fetching: BTreeSet<String>,
    /// Muted channels whose unread posts were fetched to explain their
    /// mentions, by read time and count (see [`muted::to_fetch`]).
    muted_tried: std::collections::HashSet<(String, i64, i64)>,
    /// Those posts, by channel, for counting only: they stay out of the
    /// store (see [`muted`]).
    muted_posts: std::collections::HashMap<String, Vec<matty_api::models::Post>>,
    /// What the server said about each link asked for while composing.
    link_previews: std::collections::HashMap<String, Option<Arc<matty_api::models::OpenGraph>>>,
    /// Where GIPHY's API is: `MATTY_GIPHY_API` for a local stand-in.
    giphy_api: String,
    /// How far back each open thread's replies are loaded (#122).
    thread_pages: std::collections::HashMap<String, ThreadPages>,
    /// How far each team's Threads list is loaded (#122).
    thread_list_pages: std::collections::HashMap<String, ListPages>,
    /// The user's scheduled messages (#220).
    scheduled: crate::priority::Scheduled,
}

impl Engine {
    pub(crate) fn new(store: Store) -> Self {
        let (loaded, loaded_inbox) = mpsc::unbounded_channel();
        let me = posts::cursor(store.conn(), ME_KEY).ok().flatten();
        Self {
            store,
            me,
            capabilities: None,
            open_channels: BTreeSet::new(),
            failed_channels: BTreeSet::new(),
            cache_cap: None,
            evicted_at: None,
            open_threads: BTreeSet::new(),
            open_thread_lists: BTreeSet::new(),
            subscribers: Vec::new(),
            sent_users: BTreeSet::new(),
            asked_users: BTreeSet::new(),
            sent_channels: std::collections::BTreeMap::new(),
            early_stats: std::collections::BTreeMap::new(),
            peeking: None,
            session: None,
            demo: false,
            loaded,
            loaded_inbox: Some(loaded_inbox),
            typing: TypingThrottle::default(),
            member_counts: std::collections::HashMap::new(),
            statuses: StatusBatcher::default(),
            status_poll: 0,
            holds: std::collections::HashMap::new(),
            deleting: BTreeSet::new(),
            cancelling: BTreeSet::new(),
            editing: std::collections::HashMap::new(),
            uploads: std::collections::HashMap::new(),
            media: None,
            touched_media: Vec::new(),
            fetching: BTreeSet::new(),
            muted_tried: std::collections::HashSet::new(),
            muted_posts: std::collections::HashMap::new(),
            link_previews: std::collections::HashMap::new(),
            giphy_api: giphy_api(),
            history: std::collections::HashMap::new(),
            sending: std::collections::HashMap::new(),
            server_faults: std::collections::HashMap::new(),
            floors: std::collections::HashMap::new(),
            thread_pages: std::collections::HashMap::new(),
            thread_list_pages: std::collections::HashMap::new(),
            scheduled: crate::priority::Scheduled::default(),
        }
    }

    pub(crate) fn with_demo(mut self, demo: bool) -> Self {
        self.demo = demo;
        self
    }

    pub(crate) fn with_media(mut self, media: Option<matty_store::media::MediaCache>) -> Self {
        self.media = media;
        self
    }

    /// Runs until every [`SyncHandle`](crate::SyncHandle) is dropped.
    pub(crate) async fn run(mut self, mut inbox: mpsc::UnboundedReceiver<Message>) {
        let Some(mut loaded_inbox) = self.loaded_inbox.take() else {
            return;
        };
        let mut batch = Vec::with_capacity(BATCH);
        let mut results = Vec::new();
        loop {
            let mut dirty = Dirty::default();
            tokio::select! {
                biased;
                count = inbox.recv_many(&mut batch, BATCH) => {
                    if count == 0 {
                        break;
                    }
                    if let Err(error) = self.apply(batch.drain(..), &mut dirty) {
                        tracing::error!(%error, "sync batch failed");
                    }
                }
                // The engine holds a sender, so this never closes.
                _ = loaded_inbox.recv_many(&mut results, BATCH) => {
                    self.write_all(results.drain(..), &mut dirty);
                }
            }
            self.publish(dirty);
        }
        if let Some(session) = self.session.take() {
            session.load.abort();
        }
    }

    /// Keeps the cache under the cap Settings set: now when `now`, else at
    /// most once a minute. The open channels keep their history.
    fn evict(&mut self, now: bool) {
        let (Some(cap), Some(media)) = (self.cache_cap, &self.media) else {
            return;
        };
        let due = self
            .evicted_at
            .is_none_or(|at| at.elapsed() >= std::time::Duration::from_secs(60));
        if !now && !due {
            return;
        }
        self.evicted_at = Some(Instant::now());
        if !self.touched_media.is_empty() {
            let keys = std::mem::take(&mut self.touched_media);
            if let Err(error) = media.touch_batch(self.store.conn(), &keys) {
                tracing::warn!(%error, "could not update media access times");
            }
        }
        let open: Vec<&str> = self.open_channels.iter().map(String::as_str).collect();
        let keep = matty_store::evict::Keep {
            channels: &open,
            ..Default::default()
        };
        match matty_store::evict::evict_to(self.store.conn(), media, cap, &keep) {
            Ok(evicted) if evicted.media + evicted.posts > 0 => tracing::info!(
                media = evicted.media,
                posts = evicted.posts,
                bytes = evicted.bytes_after,
                "kept the cache under its limit"
            ),
            Ok(_) => {}
            Err(error) => tracing::warn!(%error, "could not keep the cache under its limit"),
        }
    }

    fn apply(
        &mut self,
        messages: impl Iterator<Item = Message>,
        dirty: &mut Dirty,
    ) -> Result<(), StoreError> {
        let mut to_fetch = Vec::new();
        let mut to_prefetch = None;
        let mut to_watch = std::collections::BTreeSet::new();
        let mut uploads = Vec::new();
        let mut images = Vec::new();
        let mut remote_images = Vec::new();
        let mut pictures = Vec::new();
        let mut threads_to_fetch = Vec::new();
        let mut thread_lists_to_fetch = Vec::new();
        let mut thread_pages_to_fetch = Vec::new();
        let mut link_previews = Vec::new();
        let mut gif_search = None;
        let mut pages = Vec::new();
        let mut downloads = Vec::new();
        let mut fetches = Vec::new();
        let mut sends = Vec::new();
        let mut writes = Vec::new();
        let mut held_deletes_changed = false;
        let mut clear_media = false;
        let mut evict_now = false;
        let tx = self.store.write()?;
        for message in messages {
            match message {
                Message::Subscribe(sender) => {
                    self.subscribers.push(sender);
                    // The new subscriber has seen no one yet.
                    self.sent_users.clear();
                    self.sent_channels.clear();
                    if !self.scheduled.is_empty() {
                        dirty
                            .direct
                            .push(ChangeSet::Scheduled(self.scheduled.snapshot()));
                    }
                }
                Message::Command(Command::Connect { client }) => {
                    if let Some(old) = self.session.take() {
                        old.load.abort();
                    }
                    // Any request the server refuses for a dead session
                    // signs out, once, not only the load and the socket.
                    let client = {
                        let loaded = self.loaded.clone();
                        let told = Arc::new(std::sync::atomic::AtomicBool::new(false));
                        client.on_session_expired(move || {
                            if !told.swap(true, std::sync::atomic::Ordering::Relaxed) {
                                loaded.send(Loaded::Expired).ok();
                            }
                        })
                    };
                    self.statuses.clear();
                    // Publish the cache before the first round trip ends.
                    dirty.all_teams = true;
                    dirty.emoji = true;
                    dirty.unreads = true;
                    dirty.channels.extend(self.open_channels.iter().cloned());
                    dirty
                        .direct
                        .push(ChangeSet::Connection(Connection::Loading));
                    let load = matty_api::rt::spawn(load::run(client.clone(), self.loaded.clone()));
                    // Events from now on queue behind the load's results.
                    let (socket, mut signals) = WsClient::connect(client.clone());
                    let forward = self.loaded.clone();
                    matty_api::rt::spawn(async move {
                        while let Some(signal) = signals.recv().await {
                            if forward.send(Loaded::Ws(signal)).is_err() {
                                break;
                            }
                        }
                    });
                    self.early_stats.clear();
                    self.session = Some(Session {
                        client,
                        user_id: String::new(),
                        collapsed_threads: cached_crt(&tx)?,
                        fetched: BTreeSet::new(),
                        prefetch: None,
                        waiting_images: Vec::new(),
                        load,
                        load_failures: 0,
                        load_waiting: false,
                        mfa_blocked: false,
                        socket,
                        was_connected: false,
                        online: true,
                        resyncing: false,
                        resync_again: false,
                        catch_up_cache: tx.query_row(
                            "SELECT EXISTS (SELECT 1 FROM posts)",
                            [],
                            |row| row.get(0),
                        )?,
                    });
                    // Tell the app what is still waiting from an earlier run.
                    dirty.outbox.extend(queue::channels(&tx)?);
                    held_deletes_changed = true;
                    publish_drafts(&tx, dirty)?;
                }
                Message::Command(Command::Prefetch { channel_id }) => {
                    if let Some(session) = &mut self.session {
                        if session.user_id.is_empty() {
                            session.prefetch = Some(channel_id);
                        } else {
                            to_prefetch = Some(channel_id);
                        }
                    }
                }
                Message::Command(Command::WatchUsers { ids }) => to_watch.extend(ids),
                Message::Command(Command::HoldPost {
                    pending_post_id,
                    seconds,
                }) => {
                    self.holds.insert(
                        pending_post_id,
                        Instant::now() + std::time::Duration::from_secs(seconds),
                    );
                }
                Message::Command(Command::Peek { channel_id }) => {
                    let posts = peek_posts(&tx, &channel_id)?;
                    if posts.is_empty() {
                        self.peeking = Some(channel_id.clone());
                        // As a prefetch: before the account loads, it waits.
                        if let Some(session) = &mut self.session {
                            if session.user_id.is_empty() {
                                session.prefetch = Some(channel_id);
                            } else {
                                to_prefetch = Some(channel_id);
                            }
                        }
                    } else {
                        self.peeking = None;
                        dirty.direct.push(ChangeSet::Peeked {
                            channel_id,
                            posts: Arc::from(posts),
                        });
                    }
                }
                Message::Command(Command::ShowCache) => {
                    dirty.all_teams = true;
                    dirty.saved = true;
                    dirty.unreads = true;
                    dirty.channels.extend(self.open_channels.iter().cloned());
                    publish_drafts(&tx, dirty)?;
                }
                Message::Command(Command::SignOut) => {
                    // Nothing queued in this session may go out under the
                    // next, even if the cache outlives the sign out (#194).
                    let dropped = queue::clear(&tx)?;
                    if dropped > 0 {
                        tracing::info!(dropped, "dropped queued sends at sign out");
                    }
                    // A held delete is one the user asked for: it goes
                    // before the session ends, not under the next (#1542).
                    // Each hold ends only when its delete went through, so
                    // one that fails waits for this user's next sign in
                    // (the store is the user's own).
                    let held: Vec<String> = queue::held_deletes(&tx)?
                        .into_iter()
                        .map(|(post_id, _)| post_id)
                        .collect();
                    match self.session.take() {
                        Some(old) => {
                            old.load.abort();
                            // Dropping the session closes the WebSocket.
                            let client = old.client.clone();
                            drop(old);
                            let loaded = self.loaded.clone();
                            matty_api::rt::spawn(async move {
                                for post_id in held {
                                    match client.delete_post(&post_id).await {
                                        Ok(()) => {
                                            let _ = loaded.send(Loaded::Deleted { post_id });
                                        }
                                        Err(error) => {
                                            tracing::warn!(%error, "a held delete failed at sign out");
                                        }
                                    }
                                }
                                if let Err(error) = client.logout().await {
                                    tracing::warn!(%error, "the server did not end the session");
                                }
                                let _ = loaded.send(Loaded::SignedOut);
                            });
                        }
                        None => dirty
                            .direct
                            .push(ChangeSet::Connection(Connection::SignedOut)),
                    }
                }
                Message::Command(Command::Bookmark(command)) => {
                    let client = self
                        .session
                        .as_ref()
                        .filter(|session| !session.user_id.is_empty())
                        .map(|session| session.client.clone());
                    crate::bookmarks::command(&tx, client, &self.loaded, command, dirty)?;
                }
                Message::Command(Command::App(command)) => {
                    if let Some(session) = &self.session {
                        let client = session.client.clone();
                        crate::apps::command(client, command, self.loaded.clone(), dirty);
                    }
                }
                Message::Command(Command::OpenChannel { channel_id }) => {
                    self.open_channels.insert(channel_id.clone());
                    // The app forgets the row on every open, even of the
                    // channel already open, so it is sent again.
                    self.sent_channels.remove(&channel_id);
                    if let Some(stats) = self.early_stats.remove(&channel_id) {
                        dirty.direct.push(ChangeSet::Stats(stats));
                    }
                    let bookmarks = self.capabilities.as_ref().map(|c| c.channel_bookmarks);
                    crate::bookmarks::opened(&tx, &channel_id, bookmarks, dirty)?;
                    to_fetch.push(channel_id.clone());
                    // One the sidebar never had, such as an archived
                    // channel opened from Browse (#965): its header and
                    // the user's rights come from the server.
                    if sidebar::channel(&tx, &channel_id)?.is_none() {
                        fetches.push(Fetch::Channel(channel_id.clone()));
                    }
                    // Which of its rows failed to send, even from an
                    // earlier run.
                    if !queue::for_channel(&tx, &channel_id)?.is_empty() {
                        dirty.outbox.insert(channel_id.clone());
                    }
                    dirty.channels.insert(channel_id);
                }
                Message::Command(Command::LoadOlder { channel_id }) => {
                    pages.push((channel_id, Page::Older));
                }
                Message::Command(Command::LoadNewer { channel_id }) => {
                    pages.push((channel_id, Page::Newer));
                }
                Message::Command(Command::LoadAround {
                    channel_id,
                    post_id,
                }) => {
                    pages.push((channel_id, Page::Around(post_id)));
                }
                Message::Command(Command::LoadLatest { channel_id }) => {
                    if let Some(history) = self.history.remove(&channel_id) {
                        give_up(&mut self.floors, &channel_id, &history);
                        dirty.direct.push(ChangeSet::History {
                            channel_id: channel_id.clone(),
                            at_start: false,
                            at_end: true,
                            failed: false,
                        });
                        dirty.channels.insert(channel_id);
                    }
                }
                Message::Command(Command::CloseChannel { channel_id }) => {
                    if let Some(history) = self.history.remove(&channel_id) {
                        give_up(&mut self.floors, &channel_id, &history);
                    }
                    self.open_channels.remove(&channel_id);
                    self.sent_channels.remove(&channel_id);
                }
                Message::Command(Command::OpenThread { root_id }) => {
                    self.open_threads.insert(root_id.clone());
                    self.thread_pages.remove(&root_id);
                    dirty.threads.insert(root_id.clone());
                    threads_to_fetch.push((root_id, None));
                }
                Message::Command(Command::CloseThread { root_id }) => {
                    self.open_threads.remove(&root_id);
                    self.thread_pages.remove(&root_id);
                }
                Message::Command(Command::LoadOlderReplies { root_id }) => {
                    let floor = self.thread_pages.get_mut(&root_id).and_then(|pages| {
                        let floor = pages.floor.clone().filter(|_| !pages.at_start)?;
                        (!pages.loading).then_some(floor)
                    });
                    if let Some(floor) = floor {
                        threads_to_fetch.push((root_id, Some(floor)));
                    }
                }
                Message::Command(Command::LoadMoreThreads { team_id }) => {
                    let pages = self.thread_list_pages.entry(team_id.clone()).or_default();
                    if !pages.loading && !pages.complete {
                        let shown = THREAD_LIST + pages.extra;
                        let last = posts::threads(&tx, &team_id, false, shown)?
                            .last()
                            .map(|thread| thread.id.clone());
                        thread_pages_to_fetch.push((team_id, last));
                    }
                }
                Message::Command(Command::OpenThreadList { team_id }) => {
                    self.open_thread_lists.insert(team_id.clone());
                    let since = posts::cursor(&tx, &posts::threads_since_key(&team_id))?
                        .and_then(|value| value.parse().ok());
                    thread_lists_to_fetch.push((team_id.clone(), since));
                    dirty.thread_lists.insert(team_id);
                }
                Message::Command(Command::ReadThread { team_id, root_id }) => {
                    // The server counts what came after `at`: with this
                    // computer's clock behind, the reply just read too.
                    let at = posts::now_ms()
                        .max(posts::thread_last_reply_at(&tx, &root_id)?.unwrap_or(0));
                    posts::mark_thread_read(&tx, &root_id, at, 0, 0)?;
                    dirty.thread_lists.insert(team_id.clone());
                    writes.push(Write::ReadThread {
                        team_id,
                        thread_id: root_id,
                        at,
                    });
                }
                Message::Command(Command::UnreadThread { team_id, root_id }) => {
                    // Read up to just before the newest reply: the server
                    // counts that reply unread again.
                    if let Some(at) = posts::thread_last_reply_at(&tx, &root_id)?
                        .filter(|at| *at > 0)
                        .map(|at| at - 1)
                    {
                        posts::mark_thread_read(&tx, &root_id, at, 1, 0)?;
                        dirty.thread_lists.insert(team_id.clone());
                        writes.push(Write::ReadThread {
                            team_id,
                            thread_id: root_id,
                            at,
                        });
                    }
                }
                Message::Command(Command::ReadAllThreads { team_id }) => {
                    posts::mark_team_threads_read(&tx, &team_id, posts::now_ms())?;
                    dirty.thread_lists.insert(team_id.clone());
                    writes.push(Write::ReadAllThreads { team_id });
                }
                Message::Command(Command::FollowThread {
                    team_id,
                    root_id,
                    follow,
                }) => {
                    posts::set_following(&tx, &root_id, follow)?;
                    dirty.thread_lists.insert(team_id.clone());
                    writes.push(Write::Follow {
                        team_id,
                        thread_id: root_id,
                        follow,
                    });
                }
                Message::Command(Command::CloseThreadList { team_id }) => {
                    self.open_thread_lists.remove(&team_id);
                }
                Message::Command(Command::Event(event)) => {
                    events::apply(&tx, *event, self.me.as_deref(), dirty, &mut fetches)?;
                }
                Message::Command(Command::Resync) => dirty.resync = true,
                Message::Command(Command::Reconnect) => {
                    if let Some(session) = &mut self.session {
                        session.socket.reconnect_now();
                        session.load_again(&self.loaded);
                    }
                }
                Message::Command(Command::SendPost {
                    pending_post_id,
                    channel_id,
                    root_id,
                    message,
                    file_ids,
                    local_files,
                    props,
                    priority,
                    kind,
                }) => {
                    let Some(me) = self.me.clone() else {
                        dirty
                            .direct
                            .push(ChangeSet::Failed(CommandError::Offline { action: "send" }));
                        continue;
                    };
                    let now = posts::now_ms();
                    let pending_post_id = if pending_post_id.is_empty() {
                        format!("{me}:{now}")
                    } else {
                        pending_post_id
                    };
                    let outgoing = Outgoing {
                        pending_post_id,
                        channel_id,
                        root_id,
                        message,
                        file_ids,
                        local_files: local_files
                            .iter()
                            .map(|path| path.to_string_lossy().into_owned())
                            .collect(),
                        props,
                        created_at: now,
                        priority: priority.map(|priority| *priority),
                        kind,
                        ..Outgoing::default()
                    };
                    outbox::queue(&tx, &outgoing, &me, dirty)?;
                    sends.push(outgoing.channel_id);
                }
                Message::Command(Command::Retry { pending_post_id }) => {
                    if let Some(outgoing) = queue::get(&tx, &pending_post_id)? {
                        queue::unfail(&tx, &pending_post_id)?;
                        dirty.outbox.insert(outgoing.channel_id.clone());
                        sends.push(outgoing.channel_id);
                    }
                }
                Message::Command(Command::Discard { pending_post_id }) => {
                    self.holds.remove(&pending_post_id);
                    if in_flight(&self.sending, &pending_post_id) {
                        // The server may be creating it right now; the row
                        // comes back and reads "Sending…".
                        if let Some(outgoing) = queue::get(&tx, &pending_post_id)? {
                            dirty.channels.insert(outgoing.channel_id);
                        }
                        dirty
                            .direct
                            .push(ChangeSet::Failed(CommandError::NotSentYet {
                                post_id: pending_post_id,
                            }));
                    } else {
                        // Posts queued behind a held one go now (#1489).
                        let channel_id =
                            queue::get(&tx, &pending_post_id)?.map(|outgoing| outgoing.channel_id);
                        outbox::discard(&tx, &pending_post_id, dirty)?;
                        sends.extend(channel_id);
                    }
                }
                Message::Command(Command::EditPost {
                    post_id,
                    message,
                    file_ids,
                }) => {
                    match queue::get(&tx, &post_id)? {
                        // Still on its way: the server may already have
                        // it, so the view goes back to what is stored.
                        Some(outgoing) if in_flight(&self.sending, &post_id) => {
                            dirty.channels.insert(outgoing.channel_id);
                            dirty
                                .direct
                                .push(ChangeSet::Failed(CommandError::NotSentYet { post_id }));
                        }
                        // Waiting: the queued send takes the new text (#195).
                        Some(outgoing) => {
                            queue::edit(&tx, &post_id, &message)?;
                            outbox::touch(&outgoing, dirty);
                        }
                        None => writes.push(Write::Edit {
                            post_id,
                            message,
                            file_ids,
                        }),
                    }
                }
                Message::Command(Command::RemoveLinkPreview { post_id }) => {
                    writes.push(Write::RemoveLinkPreview { post_id });
                }
                Message::Command(Command::HoldDelete { post_id, seconds }) => {
                    match queue::get(&tx, &post_id)? {
                        // Never sent, or on its way: as a plain delete.
                        Some(outgoing) if in_flight(&self.sending, &post_id) => {
                            dirty.channels.insert(outgoing.channel_id);
                            dirty
                                .direct
                                .push(ChangeSet::Failed(CommandError::NotSentYet { post_id }));
                        }
                        Some(_) => {
                            outbox::discard(&tx, &post_id, dirty)?;
                        }
                        None => {
                            let due = posts::now_ms()
                                + i64::try_from(seconds.saturating_mul(1000)).unwrap_or(i64::MAX);
                            queue::hold_delete(&tx, &post_id, due)?;
                            held_deletes_changed = true;
                            let loaded = self.loaded.clone();
                            matty_api::rt::spawn(async move {
                                matty_api::rt::sleep(std::time::Duration::from_secs(seconds)).await;
                                let _ = loaded.send(Loaded::DeleteDue);
                            });
                        }
                    }
                }
                Message::Command(Command::KeepPost { post_id }) => {
                    // Too late once it is on its way: the server's answer
                    // decides, and the row goes as usual.
                    if !self.deleting.contains(&post_id) && queue::release_delete(&tx, &post_id)? {
                        held_deletes_changed = true;
                    }
                }
                Message::Command(Command::DeletePost { post_id }) => {
                    match queue::get(&tx, &post_id)? {
                        Some(outgoing) if in_flight(&self.sending, &post_id) => {
                            dirty.channels.insert(outgoing.channel_id);
                            dirty
                                .direct
                                .push(ChangeSet::Failed(CommandError::NotSentYet { post_id }));
                        }
                        // Never sent, so nobody else saw it: it just goes.
                        Some(_) => {
                            outbox::discard(&tx, &post_id, dirty)?;
                        }
                        None => writes.push(Write::Delete { post_id }),
                    }
                }
                Message::Command(Command::ViewChannel {
                    channel_id,
                    prev_channel_id,
                }) => {
                    if let Some(me) = &self.me {
                        let now = posts::now_ms();
                        for viewed in [&channel_id, &prev_channel_id] {
                            if !viewed.is_empty() {
                                // The server's own time comes back with
                                // multiple_channels_viewed.
                                sidebar::mark_viewed(&tx, viewed, me, now, None)?;
                                events::touch_channel(&tx, viewed, dirty)?;
                            }
                        }
                    }
                    writes.push(Write::View {
                        channel_id,
                        prev_channel_id,
                    });
                }
                Message::Command(Command::MarkUnread { post_id }) => {
                    let collapsed_threads = cached_crt(&tx)?;
                    // With collapsed threads a reply is unread in its thread,
                    // not in the channel, as in Mattermost: the thread is
                    // read up to just before it.
                    if collapsed_threads
                        && let Some((team_id, root_id, at, unread)) =
                            reply_unread_point(&tx, &post_id)?
                    {
                        posts::mark_thread_read(&tx, &root_id, at, unread, 0)?;
                        dirty.thread_lists.insert(team_id.clone());
                        writes.push(Write::ReadThread {
                            team_id,
                            thread_id: root_id,
                            at,
                        });
                        continue;
                    }
                    writes.push(Write::Unread {
                        post_id,
                        collapsed_threads,
                    });
                }
                Message::Command(Command::MarkChannelUnread {
                    channel_id,
                    after_ms,
                }) => {
                    let collapsed_threads = cached_crt(&tx)?;
                    writes.push(Write::UnreadChannel {
                        channel_id,
                        collapsed_threads,
                        after_ms,
                    });
                }
                Message::Command(Command::ToggleReaction {
                    post_id,
                    emoji_name,
                }) => {
                    let me = self.me.clone().unwrap_or_default();
                    let add = !posts::reactions(&tx, &post_id)?
                        .iter()
                        .any(|r| r.user_id == me && r.emoji_name == emoji_name);
                    // Offline it would show here and never reach the
                    // server, so nothing changes (#163). The demo has no
                    // server to reach: it shows here and stays.
                    let connected = connected(self.session.as_ref());
                    if me.is_empty() || !(connected || self.demo) {
                        dirty.direct.push(ChangeSet::Failed(CommandError::Offline {
                            action: reaction_action(add),
                        }));
                        continue;
                    }
                    let reaction = Reaction {
                        user_id: me,
                        post_id,
                        emoji_name,
                        create_at: posts::now_ms(),
                    };
                    react_locally(&tx, &reaction, add, dirty)?;
                    if connected {
                        writes.push(Write::React { reaction, add });
                    }
                }
                Message::Command(Command::SaveDraft {
                    channel_id,
                    root_id,
                    message,
                    file_ids,
                }) => {
                    // Always newer than the stored copy, which may carry a
                    // server time ahead of this computer's clock: the store
                    // keeps the newer one, and what was typed last wins.
                    let stored = posts::draft(&tx, &channel_id, &root_id)?;
                    let now = posts::now_ms()
                        .max(stored.map_or(0, |stored| stored.update_at.saturating_add(1)));
                    let draft = Draft {
                        create_at: now,
                        update_at: now,
                        user_id: self.me.clone().unwrap_or_default(),
                        channel_id,
                        root_id,
                        message,
                        file_ids,
                        ..Draft::default()
                    };
                    posts::upsert_draft(&tx, &draft)?;
                    let stored = posts::draft(&tx, &draft.channel_id, &draft.root_id)?;
                    dirty.direct.push(ChangeSet::Draft {
                        channel_id: draft.channel_id.clone(),
                        root_id: draft.root_id.clone(),
                        draft: stored.map(Arc::new),
                        saved_here: true,
                    });
                    // The server allows it, and the user did not turn it off.
                    let synced = self
                        .capabilities
                        .as_ref()
                        .is_some_and(|capabilities| capabilities.synced_drafts)
                        && sidebar::preference(&tx, "advanced_settings", "sync_drafts")?
                            .is_none_or(|value| value != "false");
                    writes.extend(commands::draft_write(synced, draft));
                }
                Message::Command(Command::Typing {
                    channel_id,
                    parent_id,
                }) => {
                    let connection = self.session.as_ref().and_then(|s| s.socket.connection());
                    let typing_on = self.capabilities.as_ref().is_none_or(|c| c.typing);
                    // The web app sends none in a channel this big.
                    let too_big = self
                        .capabilities
                        .as_ref()
                        .and_then(|c| c.max_notifications_per_channel)
                        .zip(self.member_counts.get(&channel_id))
                        .is_some_and(|(max, members)| u64::try_from(*members).unwrap_or(0) >= max);
                    let interval = self
                        .capabilities
                        .as_ref()
                        .and_then(|c| c.typing_interval_ms)
                        .map_or(
                            crate::typing::TYPING_INTERVAL,
                            std::time::Duration::from_millis,
                        );
                    if let Some(connection) = connection
                        && typing_on
                        && !too_big
                        && self.typing.allow_every(
                            &channel_id,
                            &parent_id,
                            Instant::now(),
                            interval,
                        )
                    {
                        matty_api::rt::spawn(async move {
                            if let Err(error) =
                                connection.user_typing(&channel_id, &parent_id).await
                            {
                                tracing::debug!(%error, "a typing notice was not sent");
                            }
                        });
                    }
                }
                Message::Command(Command::Activity { active }) => {
                    let connection = self.session.as_ref().and_then(|s| s.socket.connection());
                    if let Some(connection) = connection {
                        matty_api::rt::spawn(async move {
                            if let Err(error) = connection.update_active_status(active).await {
                                tracing::debug!(%error, "an activity update was not sent");
                            }
                        });
                    }
                }
                Message::Command(Command::SetStatus {
                    status,
                    dnd_end_time,
                }) => writes.push(Write::Status {
                    status,
                    dnd_end_time,
                }),
                Message::Command(Command::SetCustomStatus { status }) => {
                    writes.push(Write::CustomStatus(status))
                }
                Message::Command(Command::SetNotifyProps { notify_props }) => {
                    writes.push(Write::NotifyProps(notify_props))
                }
                Message::Command(Command::SetUserProp { key, value }) => {
                    writes.push(Write::UserProp { key, value });
                }
                Message::Command(Command::UpdateProfile { patch }) => {
                    writes.push(Write::Profile(patch))
                }
                Message::Command(Command::SetPicture { picture }) => {
                    writes.push(Write::Picture(picture))
                }
                Message::Command(Command::AddEmoji { name, image }) => {
                    writes.push(Write::AddEmoji { name, image })
                }
                Message::Command(Command::DeleteEmoji { emoji_id }) => {
                    writes.push(Write::DeleteEmoji { emoji_id })
                }
                Message::Command(Command::SetCacheLimit { bytes }) => {
                    self.cache_cap = Some(bytes);
                    evict_now = true;
                }
                Message::Command(Command::ClearMedia) => clear_media = true,
                Message::Command(Command::SetCollapsedThreads { on }) => {
                    if let Some(me) = &self.me {
                        let preference = Preference {
                            user_id: me.clone(),
                            category: "display_settings".into(),
                            name: "collapsed_reply_threads".into(),
                            value: if on { "on" } else { "off" }.into(),
                        };
                        sidebar::upsert_preferences(&tx, std::slice::from_ref(&preference))?;
                        dirty.preferences = true;
                        writes.push(Write::Preferences(vec![preference]));
                    }
                }
                Message::Command(Command::SetPreferences { preferences }) => {
                    if let Some(me) = &self.me {
                        let preferences: Vec<Preference> = preferences
                            .into_iter()
                            .map(|preference| Preference {
                                user_id: me.clone(),
                                ..preference
                            })
                            .collect();
                        sidebar::upsert_preferences(&tx, &preferences)?;
                        dirty.preferences = true;
                        writes.push(Write::Preferences(preferences));
                    }
                }
                Message::Command(Command::DeletePreferences { preferences }) => {
                    if let Some(me) = &self.me {
                        let preferences: Vec<Preference> = preferences
                            .into_iter()
                            .map(|preference| Preference {
                                user_id: me.clone(),
                                ..preference
                            })
                            .collect();
                        sidebar::delete_preferences(&tx, &preferences)?;
                        dirty.preferences = true;
                        writes.push(Write::DeletePreferences(preferences));
                    }
                }
                Message::Command(Command::SetFavorite {
                    channel_id,
                    favorite,
                }) => {
                    if let Some(me) = &self.me {
                        let preference = Preference {
                            user_id: me.clone(),
                            category: "favorite_channel".into(),
                            name: channel_id,
                            value: favorite.to_string(),
                        };
                        sidebar::upsert_preferences(&tx, std::slice::from_ref(&preference))?;
                        writes.push(Write::Preferences(vec![preference]));
                    }
                }
                Message::Command(Command::CloseDirect { channel_id }) => {
                    if let Some(me) = &self.me
                        && let Some(channel) = sidebar::channel(&tx, &channel_id)?
                        && let Some((category, name)) =
                            sidebar::show_preference(&channel.kind, &channel.id, &channel.name, me)
                    {
                        let preference = Preference {
                            user_id: me.clone(),
                            category: category.into(),
                            name,
                            value: "false".into(),
                        };
                        sidebar::upsert_preferences(&tx, std::slice::from_ref(&preference))?;
                        dirty.all_teams = true;
                        writes.push(Write::Preferences(vec![preference]));
                    }
                }
                Message::Command(Command::OpenDirect { user_ids }) => {
                    writes.push(Write::OpenDirect { user_ids });
                }
                Message::Command(Command::JoinChannel { channel_id }) => {
                    writes.push(Write::Join { channel_id });
                }
                Message::Command(Command::LeaveChannel { channel_id }) => {
                    writes.push(Write::Leave { channel_id });
                }
                Message::Command(Command::ArchiveChannel { channel_id }) => {
                    writes.push(Write::Archive { channel_id });
                }
                Message::Command(Command::UnarchiveChannel { channel_id }) => {
                    writes.push(Write::Unarchive { channel_id });
                }
                Message::Command(Command::ConvertGroup {
                    channel_id,
                    team_id,
                    name,
                    display_name,
                }) => {
                    writes.push(Write::ConvertGroup {
                        channel_id,
                        team_id,
                        name,
                        display_name,
                    });
                }
                Message::Command(Command::ConvertToPublic { channel_id }) => {
                    writes.push(Write::Privacy {
                        channel_id,
                        private: false,
                    });
                }
                Message::Command(Command::ConvertToPrivate { channel_id }) => {
                    writes.push(Write::Privacy {
                        channel_id,
                        private: true,
                    });
                }
                Message::Command(Command::ResolveLink { query }) => {
                    match cached_link(&tx, &query)? {
                        Some(answer) => dirty.direct.push(ChangeSet::LinkResolved {
                            query,
                            answer: Some(answer),
                        }),
                        None => writes.push(Write::Resolve(query)),
                    }
                }
                Message::Command(Command::SuggestPeople {
                    term,
                    team_id,
                    channel_id,
                }) => {
                    writes.push(Write::Suggest {
                        term,
                        team_id,
                        channel_id,
                    });
                }
                Message::Command(Command::Browse { team_id }) => {
                    if connected(self.session.as_ref()) {
                        writes.push(Write::Browse { team_id });
                    } else {
                        // Offline, and in the web demo: the team's channels
                        // this computer knows, without member counts.
                        let channels = sidebar::public_channels(&tx, &team_id)?;
                        dirty.direct.push(ChangeSet::Directory {
                            team_id,
                            channels: Arc::from(channels),
                            members: Arc::default(),
                        });
                    }
                }
                Message::Command(Command::BrowseTeams) => writes.push(Write::BrowseTeams),
                Message::Command(Command::JoinTeam { team_id }) => {
                    writes.push(Write::JoinTeam { team_id });
                }
                Message::Command(Command::CreateTeam { display_name, name }) => {
                    writes.push(Write::CreateTeam { display_name, name });
                }
                Message::Command(Command::JoinTeamByInvite { invite_id }) => {
                    writes.push(Write::JoinTeamByInvite { invite_id });
                }
                Message::Command(Command::LeaveTeam { team_id }) => {
                    writes.push(Write::LeaveTeam { team_id });
                }
                Message::Command(Command::Upload {
                    upload_id,
                    channel_id,
                    file_name,
                    bytes,
                }) => uploads.push(matty_api::Upload {
                    channel_id,
                    client_id: upload_id,
                    file_name,
                    bytes,
                }),
                Message::Command(Command::LoadImage { file_id, size }) => {
                    images.push((file_id, size));
                }
                Message::Command(Command::LoadRemoteImage { url }) => {
                    remote_images.push(url);
                }
                Message::Command(Command::LoadPicture {
                    picture,
                    id,
                    version,
                }) => pictures.push((picture, id, version)),
                Message::Command(Command::LoadLinkPreview { url }) => {
                    link_previews.push(url);
                }
                // Typing asks again on each pause; only the newest counts.
                Message::Command(Command::SearchGifs {
                    query,
                    offset,
                    lang,
                }) => gif_search = Some((query, offset, lang)),
                Message::Command(Command::Download {
                    file_id,
                    folder,
                    name,
                }) => downloads.push((file_id, folder, name)),
                Message::Command(Command::CancelUpload { upload_id }) => {
                    if let Some(task) = self.uploads.remove(&upload_id) {
                        task.abort();
                    }
                }
                Message::Command(Command::CreateCategory {
                    team_id,
                    name,
                    channel_id,
                }) => {
                    let category = matty_api::models::SidebarCategory {
                        user_id: self.me.clone().unwrap_or_default(),
                        team_id: team_id.clone(),
                        kind: "custom".into(),
                        display_name: name,
                        channel_ids: channel_id.into_iter().collect(),
                        ..Default::default()
                    };
                    writes.push(Write::CreateCategory {
                        team_id,
                        category: Box::new(category),
                    });
                }
                Message::Command(Command::RenameCategory { category_id, name }) => {
                    if let Some(mut category) = sidebar::category(&tx, &category_id)? {
                        category.display_name = name;
                        writes.push(category_write(self.me.as_deref(), category));
                    }
                }
                Message::Command(Command::MoveToCategory {
                    channel_ids,
                    category_id,
                }) => {
                    // Several move in one write per category: separate
                    // moves would each start from the same cached
                    // categories and undo one another.
                    if let Some(mut category) = sidebar::category(&tx, &category_id)? {
                        let team_id = category.team_id.clone();
                        category.channel_ids.retain(|id| !channel_ids.contains(id));
                        category
                            .channel_ids
                            .splice(0..0, channel_ids.iter().cloned());
                        writes.push(category_write(self.me.as_deref(), category));
                        // The server leaves the channel where it was too
                        // when it moves into a built-in category, so the
                        // one it leaves is written without it, as the web
                        // app does.
                        for id in sidebar::category_order(&tx, &team_id)? {
                            if id == category_id {
                                continue;
                            }
                            if let Some(mut other) = sidebar::category(&tx, &id)?
                                && other.channel_ids.iter().any(|id| channel_ids.contains(id))
                            {
                                other.channel_ids.retain(|id| !channel_ids.contains(id));
                                writes.push(category_write(self.me.as_deref(), other));
                            }
                        }
                    }
                }
                Message::Command(Command::MoveCategory { category_id, up }) => {
                    if let Some(category) = sidebar::category(&tx, &category_id)? {
                        let mut order = sidebar::category_order(&tx, &category.team_id)?;
                        if step(&mut order, &category_id, up) {
                            writes.push(Write::CategoryOrder {
                                team_id: category.team_id,
                                order,
                            });
                        }
                    }
                }
                Message::Command(Command::MoveChannel {
                    category_id,
                    channel_id,
                    up,
                }) => {
                    if let Some(mut category) = sidebar::category(&tx, &category_id)?
                        && step(&mut category.channel_ids, &channel_id, up)
                    {
                        category.sorting = "manual".into();
                        writes.push(category_write(self.me.as_deref(), category));
                    }
                }
                Message::Command(Command::SortCategory {
                    category_id,
                    sorting,
                }) => {
                    if let Some(mut category) = sidebar::category(&tx, &category_id)?
                        && category.sorting != sorting
                    {
                        category.sorting = sorting;
                        writes.push(category_write(self.me.as_deref(), category));
                    }
                }
                Message::Command(Command::MuteCategory { category_id, muted }) => {
                    if let Some(mut category) = sidebar::category(&tx, &category_id)?
                        && category.muted != muted
                    {
                        category.muted = muted;
                        writes.push(category_write(self.me.as_deref(), category));
                    }
                }
                Message::Command(Command::PlaceCategory { category_id, index }) => {
                    if let Some(category) = sidebar::category(&tx, &category_id)? {
                        let mut order = sidebar::category_order(&tx, &category.team_id)?;
                        if place(&mut order, category_id, index) {
                            writes.push(Write::CategoryOrder {
                                team_id: category.team_id,
                                order,
                            });
                        }
                    }
                }
                Message::Command(Command::PlaceChannel {
                    channel_id,
                    category_id,
                    index,
                }) => {
                    if let Some(mut category) = sidebar::category(&tx, &category_id)?
                        && place(&mut category.channel_ids, channel_id, index)
                    {
                        category.sorting = "manual".into();
                        writes.push(category_write(self.me.as_deref(), category));
                    }
                }
                Message::Command(Command::DeleteCategory { category_id }) => {
                    if let Some(category) = sidebar::category(&tx, &category_id)? {
                        writes.push(Write::DeleteCategory {
                            team_id: category.team_id,
                            category_id,
                        });
                    }
                }
                Message::Command(Command::PatchChannel { channel_id, patch }) => {
                    writes.push(Write::Patch { channel_id, patch });
                }
                Message::Command(Command::SetChannelNotifications { channel_id, props }) => {
                    writes.push(Write::Notify { channel_id, props });
                }
                Message::Command(Command::JumpToDate {
                    team_id,
                    channel_id,
                    days,
                    time_zone_offset,
                    collapsed_threads,
                }) => {
                    writes.push(Write::JumpToDate {
                        team_id,
                        channel_id,
                        days,
                        time_zone_offset,
                        collapsed_threads,
                    });
                }
                Message::Command(Command::CommonTeams { channel_id }) => {
                    writes.push(Write::CommonTeams { channel_id });
                }
                Message::Command(Command::RevealPost { post_id }) => {
                    writes.push(Write::RevealPost { post_id });
                }
                Message::Command(Command::BurnPost { post_id }) => {
                    writes.push(Write::BurnPost { post_id });
                }
                Message::Command(Command::ForgetPost { post_id }) => {
                    writes.push(Write::ForgetPost { post_id });
                }
                Message::Command(Command::ContentFlagging { team_id }) => {
                    writes.push(Write::ContentFlagging { team_id });
                }
                Message::Command(Command::FlagPost {
                    post_id,
                    reason,
                    comment,
                }) => writes.push(Write::FlagPost {
                    post_id,
                    reason,
                    comment,
                }),
                Message::Command(Command::ProfileAttributes { user_id }) => {
                    writes.push(Write::ProfileAttributes { user_id });
                }
                Message::Command(Command::OwnProfileAttributes { values }) => {
                    writes.push(Write::OwnProfileAttributes { values });
                }
                Message::Command(Command::TeamNonMembers {
                    team_id,
                    group_constrained,
                }) => {
                    writes.push(Write::TeamNonMembers {
                        team_id,
                        group_constrained,
                    });
                }
                Message::Command(Command::TeamSettings { team_id }) => {
                    writes.push(Write::TeamSettings { team_id });
                }
                Message::Command(Command::TeamAdmins { team_id }) => {
                    writes.push(Write::TeamAdmins { team_id });
                }
                Message::Command(Command::TeamPeople { team_id }) => {
                    writes.push(Write::TeamPeople { team_id });
                }
                Message::Command(Command::TeamAdmin {
                    team_id,
                    user_id,
                    admin,
                }) => writes.push(Write::TeamAdmin {
                    team_id,
                    user_id,
                    admin,
                }),
                Message::Command(Command::RemoveFromTeam { team_id, user_id }) => {
                    writes.push(Write::RemoveFromTeam { team_id, user_id });
                }
                Message::Command(Command::PatchTeam { team_id, patch }) => {
                    writes.push(Write::PatchTeam { team_id, patch });
                }
                Message::Command(Command::MoveThread {
                    post_id,
                    channel_id,
                }) => writes.push(Write::MoveThread {
                    post_id,
                    channel_id,
                }),
                Message::Command(Command::RegenerateInvite { team_id }) => {
                    writes.push(Write::RegenerateInvite { team_id });
                }
                Message::Command(Command::SetTeamIcon { team_id, icon }) => {
                    writes.push(Write::TeamIcon { team_id, icon });
                }
                Message::Command(Command::Sessions) => writes.push(Write::Sessions),
                Message::Command(Command::CheckTerms { re_acceptance_days }) => {
                    writes.push(Write::CheckTerms { re_acceptance_days });
                }
                Message::Command(Command::AnswerTerms { terms_id, accepted }) => {
                    writes.push(Write::AnswerTerms { terms_id, accepted });
                }
                Message::Command(Command::RevokeSession { session_id }) => {
                    writes.push(Write::RevokeSession { session_id });
                }
                Message::Command(Command::AuthorizedApps) => writes.push(Write::AuthorizedApps),
                Message::Command(Command::DeauthorizeApp { client_id }) => {
                    writes.push(Write::DeauthorizeApp { client_id });
                }
                Message::Command(Command::ChangePassword { current, new }) => {
                    writes.push(Write::Password(commands::PasswordChange { current, new }));
                }
                Message::Command(Command::DeactivateAccount) => writes.push(Write::Deactivate),
                Message::Command(Command::MfaSecret) => writes.push(Write::MfaSecret),
                Message::Command(Command::SetMfa { activate, code }) => {
                    writes.push(Write::Mfa { activate, code });
                }
                Message::Command(Command::AccessTokens) => writes.push(Write::AccessTokens),
                Message::Command(Command::ChangeGroup(change)) => {
                    writes.push(Write::ChangeGroup(change));
                }
                Message::Command(Command::Integrations { team_id }) => {
                    writes.push(Write::Integrations { team_id });
                }
                Message::Command(Command::FileLink { file_id }) => {
                    writes.push(Write::FileLink { file_id });
                }
                Message::Command(Command::ChangeIntegration(change)) => {
                    writes.push(Write::ChangeIntegration(change));
                }
                Message::Command(Command::GroupMembers { group_id }) => {
                    writes.push(Write::GroupMembers { group_id });
                }
                Message::Command(Command::CreateAccessToken { description }) => {
                    writes.push(Write::CreateAccessToken { description });
                }
                Message::Command(Command::SetAccessTokenActive { token_id, active }) => {
                    writes.push(Write::SetAccessTokenActive { token_id, active });
                }
                Message::Command(Command::RevokeAccessToken { token_id }) => {
                    writes.push(Write::RevokeAccessToken { token_id });
                }
                Message::Command(Command::AddTeamMembers { team_id, user_ids }) => {
                    writes.push(Write::AddTeamMembers { team_id, user_ids });
                }
                Message::Command(Command::InviteByEmail {
                    team_id,
                    emails,
                    guest_channels,
                    message,
                }) => {
                    writes.push(Write::InviteByEmail {
                        team_id,
                        emails,
                        guest_channels,
                        message,
                    });
                }
                Message::Command(Command::AddMembers {
                    channel_id,
                    user_ids,
                }) => writes.push(Write::AddMembers {
                    channel_id,
                    user_ids,
                }),
                Message::Command(Command::RemoveMember {
                    channel_id,
                    user_id,
                }) => writes.push(Write::RemoveMember {
                    channel_id,
                    user_id,
                }),
                Message::Command(Command::Roles { names }) => {
                    writes.push(Write::Roles { names });
                }
                Message::Command(Command::TeamRoles) => writes.push(Write::TeamRoles),
                Message::Command(Command::NonMembers {
                    team_id,
                    channel_id,
                    group_constrained,
                }) => writes.push(Write::NonMembers {
                    team_id,
                    channel_id,
                    group_constrained,
                }),
                Message::Command(Command::ChannelFiles {
                    team_id,
                    channel_id,
                }) => writes.push(Write::ChannelFiles {
                    team_id,
                    channel_id,
                }),
                Message::Command(Command::ChannelMembers { channel_id }) => {
                    writes.push(Write::ChannelMembers { channel_id });
                }
                Message::Command(Command::SetChannelAdmin {
                    channel_id,
                    user_id,
                    admin,
                }) => writes.push(Write::ChannelAdmin {
                    channel_id,
                    user_id,
                    admin,
                }),
                Message::Command(Command::Search {
                    team_id,
                    terms,
                    time_zone_offset,
                    page,
                    all_teams,
                }) => {
                    // `in:#channel`, `from:@person` and `from:Ada` read
                    // the way they were meant (#2186).
                    let people = sidebar::all_users(&tx)?;
                    let tidied = crate::search_terms::tidy(&terms, |name| {
                        crate::search_terms::username_for(name, &people)
                    });
                    if !connected(self.session.as_ref()) {
                        // `matty --offline` and the web demo: the cache
                        // answers, the way the server would.
                        let team = (!all_teams).then_some(team_id.as_str());
                        let mut found = cached_search(&tx, team, tidied, page)?;
                        if let ChangeSet::Search { terms: asked, .. } = &mut found {
                            *asked = terms;
                        }
                        dirty.direct.push(found);
                        continue;
                    }
                    let mut query = matty_api::SearchQuery::new(tidied);
                    query.time_zone_offset = time_zone_offset;
                    query.page = page;
                    query.per_page = SEARCH_PAGE;
                    // As the web app does: archived channels are searched
                    // too, and their results say so.
                    query.include_deleted_channels = true;
                    writes.push(Write::Search {
                        team_id,
                        asked: terms,
                        query: Box::new(query),
                        all_teams,
                        cached: Arc::new(sidebar::channel_ids(&tx)?),
                    });
                }
                Message::Command(Command::FindPeople { team_id }) => {
                    // The web app lists the whole server unless the server
                    // keeps direct messages within a team.
                    let everyone = self
                        .capabilities
                        .as_ref()
                        .is_none_or(|c| !c.dms_within_team);
                    if connected(self.session.as_ref()) {
                        writes.push(Write::People { team_id, everyone });
                    } else {
                        // Offline, and in the web demo: the people this
                        // computer knows.
                        let users = sidebar::all_users(&tx)?;
                        dirty.direct.push(ChangeSet::People {
                            team_id,
                            users: Arc::from(users),
                        });
                    }
                }
                Message::Command(Command::RunPostAction {
                    post_id,
                    action_id,
                    selected_option,
                    cookie,
                }) => writes.push(Write::PostAction {
                    post_id,
                    action_id,
                    selected_option,
                    cookie,
                }),
                Message::Command(Command::SuggestCommands {
                    team_id,
                    channel_id,
                    root_id,
                    user_input,
                }) => writes.push(Write::SuggestCommands {
                    team_id,
                    channel_id,
                    root_id,
                    user_input,
                }),
                Message::Command(Command::ExecuteCommand {
                    team_id,
                    channel_id,
                    root_id,
                    command,
                }) => writes.push(Write::ExecuteCommand(matty_api::models::ExecuteCommand {
                    command,
                    channel_id,
                    team_id,
                    root_id,
                })),
                Message::Command(Command::SubmitDialog {
                    url,
                    callback_id,
                    state,
                    channel_id,
                    team_id,
                    submission,
                    cancelled,
                    refresh,
                }) => writes.push(Write::SubmitDialog(Box::new(
                    matty_api::models::SubmitDialogRequest {
                        kind: if refresh {
                            "refresh"
                        } else {
                            "dialog_submission"
                        }
                        .into(),
                        url,
                        callback_id,
                        state,
                        user_id: String::new(),
                        channel_id,
                        team_id,
                        submission,
                        cancelled,
                    },
                ))),
                Message::Command(Command::SetReminder {
                    post_id,
                    target_time,
                }) => writes.push(Write::Reminder {
                    post_id,
                    target_time,
                }),
                Message::Command(Command::SendTestNotification) => {
                    writes.push(Write::TestNotification);
                }
                Message::Command(Command::LoadListing(listing)) => {
                    if connected(self.session.as_ref()) {
                        writes.push(Write::Listing(listing));
                    } else {
                        dirty.direct.push(cached_listing(&tx, listing)?);
                    }
                }
                Message::Command(Command::SetSaved { post_id, saved }) => {
                    let connected = connected(self.session.as_ref());
                    if !connected && !self.demo {
                        dirty.direct.push(ChangeSet::Failed(CommandError::Offline {
                            action: if saved {
                                "save message"
                            } else {
                                "unsave message"
                            },
                        }));
                    } else if let Some(me) = &self.me {
                        let preference = Preference {
                            user_id: me.clone(),
                            category: SAVED_CATEGORY.into(),
                            name: post_id,
                            value: "true".into(),
                        };
                        let preferences = vec![preference];
                        if saved {
                            sidebar::upsert_preferences(&tx, &preferences)?;
                            if connected {
                                writes.push(Write::Preferences(preferences));
                            }
                        } else {
                            sidebar::delete_preferences(&tx, &preferences)?;
                            if connected {
                                writes.push(Write::DeletePreferences(preferences));
                            }
                        }
                        dirty.saved = true;
                    }
                }
                Message::Command(Command::SetPinned { post_id, pinned }) => {
                    writes.push(Write::Pin { post_id, pinned });
                }
                Message::Command(Command::Acknowledge {
                    post_id,
                    acknowledged,
                }) => {
                    let me = self.me.clone().unwrap_or_default();
                    // Offline it would show here and never reach the server;
                    // the demo has none, so it stays.
                    let connected = connected(self.session.as_ref());
                    if me.is_empty() || !(connected || self.demo) {
                        dirty.direct.push(ChangeSet::Failed(CommandError::Offline {
                            action: crate::priority::ack_action(acknowledged),
                        }));
                        continue;
                    }
                    let ack = matty_api::models::PostAcknowledgement {
                        user_id: me,
                        post_id: post_id.clone(),
                        acknowledged_at: posts::now_ms(),
                    };
                    crate::priority::acknowledge_locally(&tx, &ack, acknowledged, dirty)?;
                    if connected {
                        writes.push(Write::Acknowledge {
                            post_id,
                            acknowledged,
                        });
                    }
                }
                Message::Command(Command::Schedule(post)) => {
                    if !self.cancelling.contains(&post.id) {
                        writes.push(Write::Schedule(post));
                    }
                }
                Message::Command(Command::DeleteScheduled { id }) => {
                    if self.cancelling.insert(id.clone()) {
                        writes.push(Write::DeleteScheduled { id });
                    }
                }
                Message::Command(Command::SendScheduledNow { id }) => {
                    if self.cancelling.contains(&id) {
                        continue;
                    }
                    // The outbox survives a disconnect, but cancellation of the
                    // server's scheduled copy does not. Never queue a second
                    // copy when we already know the server is unavailable.
                    if !self
                        .session
                        .as_ref()
                        .is_some_and(|s| s.online && !s.user_id.is_empty())
                    {
                        dirty.direct.push(ChangeSet::Failed(CommandError::Offline {
                            action: "send scheduled message now",
                        }));
                        continue;
                    }
                    let (Some(me), Some(post)) =
                        (self.me.clone(), self.scheduled.get(&id).cloned())
                    else {
                        continue;
                    };
                    let now = posts::now_ms();
                    let outgoing = Outgoing {
                        pending_post_id: format!("{me}:{now}"),
                        channel_id: post.channel_id,
                        root_id: post.root_id,
                        message: post.message,
                        file_ids: post.file_ids,
                        props: post.props,
                        created_at: now,
                        priority: post.metadata.priority,
                        ..Outgoing::default()
                    };
                    outbox::queue(&tx, &outgoing, &me, dirty)?;
                    sends.push(outgoing.channel_id);
                    self.cancelling.insert(id.clone());
                    dirty
                        .scheduled
                        .push(crate::priority::ScheduledChange::Remove(id.clone()));
                    writes.push(Write::DeleteScheduled { id });
                }
                Message::Command(Command::CreateChannel {
                    team_id,
                    name,
                    display_name,
                    purpose,
                    private,
                }) => {
                    writes.push(Write::Create(Box::new(matty_api::NewChannel {
                        team_id,
                        name,
                        display_name,
                        purpose,
                        kind: if private { "P" } else { "O" }.into(),
                    })));
                }
            }
        }
        if held_deletes_changed {
            publish_held_deletes(&tx, dirty)?;
        }
        tx.commit()?;
        if clear_media && let Some(media) = &self.media {
            match media.clear(self.store.conn()) {
                Ok(count) => tracing::info!(count, "cleared cached media"),
                Err(error) => tracing::warn!(%error, "could not clear cached media"),
            }
        }
        self.evict(evict_now);
        for channel_id in to_fetch {
            self.fetch_channel(&channel_id);
        }
        if let Some(channel_id) = to_prefetch {
            self.prefetch_channel(&channel_id);
        }
        if !to_watch.is_empty()
            && let Some(users) = self.ask_users(to_watch)
        {
            dirty.direct.push(users);
        }
        fetches.dedup();
        for what in fetches {
            self.fetch(what);
        }
        for (file_id, folder, name) in downloads {
            self.download(file_id, folder, name, dirty);
        }
        for (channel_id, page) in pages {
            self.load_page(channel_id, page, dirty);
        }
        for (file_id, size) in images {
            self.image(file_id, size, dirty);
        }
        for url in remote_images {
            self.remote_image(url, dirty);
        }
        for (picture, id, version) in pictures {
            self.picture(picture, id, version, dirty);
        }
        for (team_id, since) in thread_lists_to_fetch {
            self.fetch_thread_list(team_id, since);
        }
        for (root_id, before) in threads_to_fetch {
            self.fetch_thread(root_id, before, dirty);
        }
        for (team_id, last) in thread_pages_to_fetch {
            self.fetch_more_threads(team_id, last, dirty);
        }
        for url in link_previews {
            self.link_preview(url, dirty);
        }
        if let Some((query, offset, lang)) = gif_search {
            self.gifs(query, offset, lang, dirty);
        }
        for upload in uploads {
            self.upload(upload, dirty);
        }
        for channel_id in sends {
            self.drain(&channel_id, dirty)?;
        }
        for write in writes {
            self.write(write, dirty);
        }
        Ok(())
    }

    /// Starts sending a channel's oldest queued post, unless one is on its
    /// way or the socket is down; the rest follow one by one as each is
    /// confirmed (#194). Failed sends wait for Retry and do not hold up
    /// the ones after them.
    fn drain(&mut self, channel_id: &str, dirty: &mut Dirty) -> Result<(), StoreError> {
        if self.sending.contains_key(channel_id) {
            return Ok(());
        }
        if self.demo && self.session.is_none() {
            return self.send_in_demo(channel_id, dirty);
        }
        let Some(session) = self.session.as_ref().filter(|session| session.online) else {
            return Ok(());
        };
        let conn = self.store.conn();
        let Some(outgoing) = queue::next(conn, channel_id)? else {
            return Ok(());
        };
        if let Some(&until) = self.holds.get(&outgoing.pending_post_id) {
            let now = Instant::now();
            if now < until {
                let loaded = self.loaded.clone();
                let channel_id = channel_id.to_owned();
                matty_api::rt::spawn(async move {
                    matty_api::rt::sleep(until - now).await;
                    let _ = loaded.send(Loaded::Drain { channel_id });
                });
                return Ok(());
            }
            self.holds.remove(&outgoing.pending_post_id);
        }
        queue::attempt(conn, &outgoing.pending_post_id)?;
        dirty.outbox.insert(outgoing.channel_id.clone());
        self.sending
            .insert(channel_id.to_owned(), outgoing.pending_post_id.clone());
        matty_api::rt::spawn(outbox::send(
            session.client.clone(),
            outgoing,
            self.loaded.clone(),
        ));
        Ok(())
    }

    /// Sends a channel's queued posts in the web demo, which has no server:
    /// each is confirmed as it stands, under a new id, the way the server
    /// would answer. A post with files left on this computer stays queued,
    /// as there is nowhere to upload them.
    fn send_in_demo(&mut self, channel_id: &str, dirty: &mut Dirty) -> Result<(), StoreError> {
        let conn = self.store.conn();
        while let Some(outgoing) = queue::next(conn, channel_id)? {
            if !outgoing.local_files.is_empty() {
                break;
            }
            let Some(row) = posts::post(conn, &outgoing.pending_post_id)? else {
                break;
            };
            let post = matty_api::models::Post {
                id: demo_post_id(&outgoing.pending_post_id),
                update_at: row.create_at,
                ..row
            };
            outbox::confirm(
                conn,
                &outgoing.pending_post_id,
                &post,
                self.me.as_deref(),
                dirty,
            )?;
        }
        Ok(())
    }

    /// A channel's posts came. One that failed before says so, so the app
    /// takes its "couldn't load" line away.
    fn channel_loaded(&mut self, channel_id: &str, dirty: &mut Dirty) {
        if self.failed_channels.remove(channel_id) {
            dirty
                .direct
                .push(ChangeSet::Connection(Connection::ChannelLoaded {
                    channel_id: channel_id.to_owned(),
                }));
        }
    }

    /// A send came back: the channel may send its next one.
    fn sent(&mut self, pending_post_id: &str) -> Option<String> {
        let channel_id = self
            .sending
            .iter()
            .find(|(_, id)| id.as_str() == pending_post_id)
            .map(|(channel_id, _)| channel_id.clone())?;
        self.sending.remove(&channel_id);
        Some(channel_id)
    }

    /// Starts saving a file; it reports back as [`Loaded::Download`].
    fn download(
        &self,
        file_id: String,
        folder: std::path::PathBuf,
        name: String,
        dirty: &mut Dirty,
    ) {
        let Some(session) = self.session.as_ref().filter(|s| !s.user_id.is_empty()) else {
            dirty.direct.push(ChangeSet::Download {
                file_id,
                state: DownloadState::Failed("not connected".into()),
            });
            return;
        };
        matty_api::rt::spawn(crate::download::download(
            session.client.clone(),
            file_id,
            folder,
            name,
            self.loaded.clone(),
        ));
    }

    /// Fetches a page of `channel_id`'s history; it comes back as
    /// [`Loaded::Older`], [`Loaded::Newer`] or [`Loaded::Around`].
    fn load_page(&mut self, channel_id: String, page: Page, dirty: &mut Dirty) {
        if !self.open_channels.contains(&channel_id) {
            return;
        }
        let history = self.history.entry(channel_id.clone()).or_default();
        if history.loading {
            return;
        }
        let done = match page {
            Page::Older => history.at_start,
            Page::Newer => history.anchor.is_none(),
            Page::Around(_) => false,
        };
        if done {
            dirty.direct.push(history.change(&channel_id, false));
            return;
        }
        let Some(session) = self.session.as_ref().filter(|s| !s.user_id.is_empty()) else {
            // Without a server (the web demo) the store is all there is,
            // so older pages come from it, and its oldest post is the start.
            let failed = !matches!(page, Page::Older) || history.anchor.is_some();
            if !failed {
                let roots_only = matches!(cached_crt(self.store.conn()), Ok(true));
                let shown = POSTS_WINDOW + history.extra;
                match posts::count_after(self.store.conn(), &channel_id, i64::MIN, roots_only) {
                    Ok(count) if count > shown => history.extra += OFFLINE_PAGE,
                    Ok(_) => history.at_start = true,
                    Err(error) => tracing::error!(%error, "could not read a posts snapshot"),
                }
                dirty.channels.insert(channel_id.clone());
            }
            dirty.direct.push(history.change(&channel_id, failed));
            return;
        };
        let roots_only = session.collapsed_threads;
        let edge = if matches!(page, Page::Around(_)) {
            None
        } else {
            let floor = self.floors.get(&channel_id).copied();
            match snapshot(
                self.store.conn(),
                &channel_id,
                Some(history),
                floor,
                roots_only,
            ) {
                Ok(window) => {
                    // A page dropped earlier to keep the snapshot bounded
                    // comes back from the store, without the server.
                    let older = matches!(page, Page::Older);
                    match stored_page(
                        self.store.conn(),
                        &channel_id,
                        history,
                        &window,
                        older,
                        roots_only,
                    ) {
                        Ok(Some(latest)) => {
                            if latest {
                                self.reach_latest(&channel_id);
                            }
                            self.bound(&channel_id, older);
                            let history = &self.history[&channel_id];
                            dirty.direct.push(history.change(&channel_id, false));
                            dirty.channels.insert(channel_id);
                            return;
                        }
                        Ok(None) => {}
                        Err(error) => tracing::error!(%error, "could not read stored posts"),
                    }
                    let post = match page {
                        Page::Older => window.first(),
                        _ => window.last(),
                    };
                    let Some(post) = post else {
                        return;
                    };
                    Some(post.id.clone())
                }
                Err(error) => {
                    tracing::error!(%error, "could not read a posts snapshot");
                    return;
                }
            }
        };
        history.loading = true;
        let client = session.client.clone();
        let results = self.loaded.clone();
        matty_api::rt::spawn(async move {
            let page_of = |query: matty_api::PostsQuery| matty_api::PostsQuery {
                collapsed_threads: roots_only,
                ..query
            };
            let message = match (page, edge) {
                (Page::Around(post_id), _) => {
                    let around = async {
                        let mut post = client.get_post(&post_id).await?;
                        if roots_only && !post.root_id.is_empty() {
                            post = client.get_post(&post.root_id).await?;
                        }
                        let before = client
                            .channel_posts(
                                &channel_id,
                                &page_of(matty_api::PostsQuery::before(post.id.clone(), HISTORY_PAGE)),
                            )
                            .await?;
                        let after = client
                            .channel_posts(
                                &channel_id,
                                &page_of(matty_api::PostsQuery::after(post.id.clone(), HISTORY_PAGE)),
                            )
                            .await?;
                        Ok::<_, matty_api::ApiError>(Box::new(crate::load::Around {
                            post,
                            before,
                            after,
                        }))
                    }
                    .await
                    .inspect_err(|error| {
                        tracing::warn!(%error, channel_id, "could not load the posts around a post");
                    })
                    .ok();
                    Loaded::Around {
                        channel_id,
                        posts: around,
                    }
                }
                (page, Some(edge)) => {
                    let older = matches!(page, Page::Older);
                    let query = if older {
                        matty_api::PostsQuery::before(edge, HISTORY_PAGE)
                    } else {
                        matty_api::PostsQuery::after(edge, HISTORY_PAGE)
                    };
                    let posts = client
                        .channel_posts(&channel_id, &page_of(query))
                        .await
                        .inspect_err(|error| {
                            tracing::warn!(%error, channel_id, "could not load a page of posts");
                        })
                        .ok();
                    if older {
                        Loaded::Older { channel_id, posts }
                    } else {
                        Loaded::Newer { channel_id, posts }
                    }
                }
                (_, None) => return,
            };
            let _ = results.send(message);
        });
    }

    /// Answers from the media cache, or fetches the image; it comes back
    /// as [`Loaded::Image`].
    fn image(&mut self, file_id: String, size: ImageSize, dirty: &mut Dirty) {
        let key = image_key(&file_id, size);
        if let Some(media) = &self.media {
            match media.get_untouched(self.store.conn(), &key) {
                Ok(Some(cached)) => {
                    self.touched_media.push(key);
                    dirty.direct.push(ChangeSet::Image {
                        file_id,
                        size,
                        bytes: Arc::from(cached.bytes),
                        content_type: cached.content_type,
                    });
                    return;
                }
                Ok(None) => {}
                Err(error) => tracing::warn!(%error, "could not read the media cache"),
            }
        }
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if session.user_id.is_empty() {
            session.waiting_images.push((file_id, size));
            return;
        }
        if !self.fetching.insert(key) {
            return;
        }
        let client = session.client.clone();
        let results = self.loaded.clone();
        matty_api::rt::spawn(async move {
            let fetched = match size {
                ImageSize::Thumbnail => client.file_thumbnail(&file_id, None).await,
                ImageSize::Preview => match client.file_preview(&file_id, None).await {
                    // The server keeps no preview of an image it could not
                    // read as it came in, and says so in the file's
                    // `has_preview_image`; Mattermost's own clients show the
                    // file itself then, and so does Matty.
                    Err(error) => {
                        tracing::debug!(%error, file_id, "no preview, loading the file");
                        client.file(&file_id, None).await
                    }
                    fetched => fetched,
                },
                ImageSize::Original => client.file(&file_id, None).await,
            };
            let image = match fetched {
                Ok(matty_api::Fetched::Fresh {
                    bytes,
                    content_type,
                    ..
                }) => Some((bytes, content_type.unwrap_or_else(|| "image/jpeg".into()))),
                Ok(matty_api::Fetched::NotModified) => None,
                Err(error) => {
                    tracing::warn!(%error, ?size, "a file's image did not load");
                    None
                }
            };
            let _ = results.send(Loaded::Image {
                file_id,
                size,
                image,
            });
        });
    }

    /// Answers from what the server already said about `url`, or asks it;
    /// the answer comes back as [`Loaded::LinkPreview`]. Each link is asked
    /// about once a run.
    fn link_preview(&mut self, url: String, dirty: &mut Dirty) {
        if let Some(graph) = self.link_previews.get(&url) {
            dirty.direct.push(ChangeSet::LinkPreview {
                url,
                graph: graph.clone(),
            });
            return;
        }
        let Some(session) = self.session.as_ref().filter(|s| !s.user_id.is_empty()) else {
            return;
        };
        if !self.fetching.insert(format!("opengraph/{url}")) {
            return;
        }
        let client = session.client.clone();
        let results = self.loaded.clone();
        matty_api::rt::spawn(async move {
            let graph = match client.opengraph(&url).await {
                Ok(graph) if !graph.title.is_empty() || !graph.description.is_empty() => {
                    Some(graph)
                }
                Ok(_) => None,
                Err(error) => {
                    tracing::debug!(%error, "no link preview");
                    None
                }
            };
            let _ = results.send(Loaded::LinkPreview { url, graph });
        });
    }

    /// Asks GIPHY for a page of GIFs with the server's key; it comes back
    /// as [`Loaded::Gifs`].
    fn gifs(&mut self, query: String, offset: u32, lang: String, dirty: &mut Dirty) {
        let key = self
            .capabilities
            .as_ref()
            .and_then(|capabilities| capabilities.giphy_key.clone());
        let client = self
            .session
            .as_ref()
            .filter(|s| !s.user_id.is_empty())
            .map(|session| session.client.clone());
        let (Some(key), Some(client)) = (key, client) else {
            dirty.direct.push(ChangeSet::Gifs {
                query,
                offset,
                page: None,
            });
            return;
        };
        let results = self.loaded.clone();
        let api = self.giphy_api.clone();
        matty_api::rt::spawn(async move {
            let page = match client
                .gifs_from(&api, &key, &query, offset, GIF_PAGE, &lang)
                .await
            {
                Ok(page) => Some(page),
                Err(error) => {
                    tracing::debug!(%error, "no GIFs");
                    None
                }
            };
            let _ = results.send(Loaded::Gifs {
                query,
                offset,
                page,
            });
        });
    }

    /// Reads a thread's newest page of replies from the server, as the
    /// cache may hold only its root (collapsed threads) or nothing (a
    /// thread opened from a search), or with `before` the page before that
    /// reply (#122); it comes back as [`Loaded::Thread`].
    fn fetch_thread(&mut self, root_id: String, before: Option<(i64, String)>, dirty: &mut Dirty) {
        let Some(session) = self.session.as_ref().filter(|s| !s.user_id.is_empty()) else {
            return;
        };
        if !self.fetching.insert(format!("thread/{root_id}")) {
            return;
        }
        let older = before.is_some();
        if older {
            let pages = self.thread_pages.entry(root_id.clone()).or_default();
            pages.loading = true;
            pages.failed = false;
            dirty.threads.insert(root_id.clone());
        }
        let query = match before {
            Some((at, post_id)) => {
                matty_api::ThreadQuery::from(post_id, at, matty_api::Direction::Up, THREAD_PAGE)
            }
            None => matty_api::ThreadQuery::latest(THREAD_PAGE),
        };
        let client = session.client.clone();
        let results = self.loaded.clone();
        matty_api::rt::spawn(async move {
            let (posts, gone) = match client.post_thread(&root_id, &query).await {
                Ok(posts) => (Some(posts), false),
                Err(error) => {
                    tracing::debug!(%error, "could not read a thread");
                    (None, !older && error.is_not_found())
                }
            };
            let _ = results.send(Loaded::Thread {
                root_id,
                posts,
                older,
                gone,
            });
        });
    }

    /// Reads the page of a team's followed threads after `last`, the
    /// oldest one listed (#122); it comes back as [`Loaded::MoreThreads`].
    fn fetch_more_threads(&mut self, team_id: String, last: Option<String>, dirty: &mut Dirty) {
        let Some(session) = self.session.as_ref().filter(|s| !s.user_id.is_empty()) else {
            return;
        };
        let pages = self.thread_list_pages.entry(team_id.clone()).or_default();
        pages.loading = true;
        pages.failed = false;
        dirty.thread_lists.insert(team_id.clone());
        let client = session.client.clone();
        let user_id = session.user_id.clone();
        let results = self.loaded.clone();
        matty_api::rt::spawn(async move {
            let query = matty_api::ThreadsQuery {
                before: last,
                per_page: THREADS_PAGE,
                ..matty_api::ThreadsQuery::default()
            };
            let threads = client
                .user_threads(&user_id, &team_id, &query)
                .await
                .inspect_err(|error| tracing::debug!(%error, "could not read more threads"))
                .ok();
            let _ = results.send(Loaded::MoreThreads { team_id, threads });
        });
    }

    /// Reads a team's followed threads from the server when its Threads
    /// view opens, since the last time it did; they come back as
    /// [`Loaded::Threads`]. Offline, the view shows what is cached.
    fn fetch_thread_list(&mut self, team_id: String, since: Option<i64>) {
        let Some(session) = self.session.as_ref().filter(|s| !s.user_id.is_empty()) else {
            return;
        };
        if !self.fetching.insert(format!("threads/{team_id}")) {
            return;
        }
        let client = session.client.clone();
        let user_id = session.user_id.clone();
        let results = self.loaded.clone();
        matty_api::rt::spawn(async move {
            let query = matty_api::ThreadsQuery {
                since,
                deleted: since.is_some(),
                ..matty_api::ThreadsQuery::default()
            };
            let (threads, total) = match client.user_threads(&user_id, &team_id, &query).await {
                Ok(threads) => (threads.threads, Some(threads.total)),
                Err(error) => {
                    tracing::debug!(%error, "could not read the thread list");
                    (Vec::new(), None)
                }
            };
            let _ = results.send(Loaded::Threads {
                team_id,
                threads,
                total,
            });
        });
    }

    /// Answers from the media cache, or fetches an outside image; it comes
    /// back as [`Loaded::RemoteImage`].
    fn remote_image(&mut self, url: String, dirty: &mut Dirty) {
        let key = matty_store::media::remote_key(&url);
        if let Some(media) = &self.media {
            match media.get_untouched(self.store.conn(), &key) {
                Ok(Some(cached)) => {
                    self.touched_media.push(key);
                    dirty.direct.push(ChangeSet::RemoteImage {
                        url,
                        bytes: Arc::from(cached.bytes),
                        content_type: cached.content_type,
                    });
                    return;
                }
                Ok(None) => {}
                Err(error) => tracing::warn!(%error, "could not read the media cache"),
            }
        }
        let Some(session) = self.session.as_ref().filter(|s| !s.user_id.is_empty()) else {
            return;
        };
        if !self.fetching.insert(key) {
            return;
        }
        let proxy = self
            .capabilities
            .as_ref()
            .is_some_and(|capabilities| capabilities.image_proxy);
        let client = session.client.clone();
        let results = self.loaded.clone();
        matty_api::rt::spawn(async move {
            // Through the server's image proxy when it has one (#159).
            let fetched = client.remote_image(&url, proxy).await;
            let image = match fetched {
                Ok(matty_api::Fetched::Fresh {
                    bytes,
                    content_type: Some(content_type),
                    ..
                }) if content_type.starts_with("image/") => Some((bytes, content_type)),
                // Some hosts (S3 buckets behind Figma's previews, #756)
                // serve images untyped; the app reads the format from the
                // bytes and drops what isn't one.
                Ok(matty_api::Fetched::Fresh {
                    bytes,
                    content_type: None,
                    ..
                }) => Some((bytes, "application/octet-stream".into())),
                Ok(matty_api::Fetched::Fresh {
                    bytes,
                    content_type: Some(content_type),
                    ..
                }) if content_type.contains("octet-stream") => Some((bytes, content_type)),
                Ok(_) => None,
                Err(error) => {
                    tracing::debug!(%error, proxy, "no outside image");
                    None
                }
            };
            let _ = results.send(Loaded::RemoteImage { url, image });
        });
    }

    /// Answers a picture from the media cache, or fetches it; it comes
    /// back as [`Loaded::Picture`]. Without a session, or for a version that
    /// says there is no picture, the app hears an empty answer.
    fn picture(&mut self, picture: Picture, id: String, version: Option<i64>, dirty: &mut Dirty) {
        let version = version.unwrap_or_else(|| self.stored_version(picture, &id));
        let empty = |id: String| ChangeSet::Picture {
            picture,
            id,
            version,
            image: None,
        };
        // A team that never set an icon has none to fetch.
        if picture == Picture::TeamIcon && version <= 0 {
            dirty.direct.push(empty(id));
            return;
        }
        let key = picture.key(&id, version);
        if let Some(media) = &self.media {
            match media.get_untouched(self.store.conn(), &key) {
                Ok(Some(cached)) => {
                    self.touched_media.push(key);
                    dirty.direct.push(ChangeSet::Picture {
                        picture,
                        id,
                        version,
                        image: Some((Arc::from(cached.bytes), cached.content_type)),
                    });
                    return;
                }
                Ok(None) => {}
                Err(error) => tracing::warn!(%error, "could not read the media cache"),
            }
        }
        let Some(session) = self.session.as_ref().filter(|s| !s.user_id.is_empty()) else {
            dirty.direct.push(empty(id));
            return;
        };
        if !self.fetching.insert(key) {
            return;
        }
        let client = session.client.clone();
        let results = self.loaded.clone();
        matty_api::rt::spawn(async move {
            let fetched = match picture {
                Picture::Avatar => client.avatar(&id, None).await,
                Picture::Emoji => client.emoji_image(&id, None).await,
                Picture::TeamIcon => client.team_icon(&id, None).await,
            };
            let image = match fetched {
                Ok(matty_api::Fetched::Fresh {
                    bytes,
                    content_type,
                    ..
                }) => Some((bytes, content_type.unwrap_or_else(|| "image/png".into()))),
                Ok(matty_api::Fetched::NotModified) => None,
                Err(error) => {
                    tracing::debug!(%error, ?picture, id, "no picture");
                    None
                }
            };
            let _ = results.send(Loaded::Picture {
                picture,
                id,
                version,
                image,
            });
        });
    }

    /// The version of `id`'s picture the store knows, or 0.
    fn stored_version(&self, picture: Picture, id: &str) -> i64 {
        let conn = self.store.conn();
        match picture {
            Picture::Avatar => sidebar::user_picture_update(conn, id).ok().flatten(),
            Picture::Emoji => sidebar::emoji_update_at(conn, id).ok().flatten(),
            Picture::TeamIcon => None,
        }
        .unwrap_or(0)
    }

    /// Starts sending a file; it reports back as [`Loaded::Upload`].
    fn upload(&mut self, upload: matty_api::Upload, dirty: &mut Dirty) {
        let upload_id = upload.client_id.clone();
        let Some(session) = self.session.as_ref().filter(|s| !s.user_id.is_empty()) else {
            dirty.direct.push(ChangeSet::Upload {
                upload_id,
                state: UploadState::Failed("not connected".into()),
            });
            return;
        };
        if let Some(old) = self.uploads.remove(&upload_id) {
            old.abort();
        }
        let task = matty_api::rt::spawn(outbox::upload(
            session.client.clone(),
            upload,
            self.loaded.clone(),
        ));
        self.uploads.insert(upload_id, task);
    }

    /// Calls the server for a command; the result comes back as a
    /// [`Loaded`] and is applied like the matching event.
    /// Sends the held deletes whose time has come (#1542): every one held
    /// before this run started, too. Without a session they wait for the
    /// next connection; a later one gets its own wake.
    fn send_held_deletes(&mut self, dirty: &mut Dirty) -> Result<(), StoreError> {
        let connected = self.session.as_ref().is_some_and(|s| !s.user_id.is_empty());
        if !connected {
            return Ok(());
        }
        let now = posts::now_ms();
        let mut next_due: Option<i64> = None;
        for (post_id, due) in queue::held_deletes(self.store.conn())? {
            if due > now {
                // Held before a restart, or the clock moved: its own wake
                // may be gone, so one wake covers the soonest.
                next_due = Some(next_due.map_or(due, |next| next.min(due)));
            } else if self.deleting.insert(post_id.clone()) {
                self.write(Write::Delete { post_id }, dirty);
            }
        }
        if let Some(due) = next_due {
            self.wake_for_deletes(u64::try_from(due - now).unwrap_or(0));
        }
        Ok(())
    }

    /// Looks at the held deletes again after `millis`.
    fn wake_for_deletes(&self, millis: u64) {
        let loaded = self.loaded.clone();
        matty_api::rt::spawn(async move {
            matty_api::rt::sleep(std::time::Duration::from_millis(millis)).await;
            let _ = loaded.send(Loaded::DeleteDue);
        });
    }

    fn write(&mut self, write: Write, dirty: &mut Dirty) {
        let Some(session) = self.session.as_ref().filter(|s| !s.user_id.is_empty()) else {
            if let Write::DeleteScheduled { id } = &write {
                self.cancelling.remove(id);
            }
            dirty.direct.push(ChangeSet::Failed(CommandError::Offline {
                action: write.action(),
            }));
            return;
        };
        // A post's edits go to the server one after another, in the order
        // they were made.
        let (before, done) = match &write {
            Write::Edit { post_id, .. } => {
                self.editing.retain(|_, done| !done.is_closed());
                let (done, finished) = async_channel::bounded::<()>(1);
                (self.editing.insert(post_id.clone(), finished), Some(done))
            }
            _ => (None, None),
        };
        let run = commands::run(
            session.client.clone(),
            session.user_id.clone(),
            write,
            self.loaded.clone(),
        );
        matty_api::rt::spawn(async move {
            if let Some(before) = before {
                // Closed once the previous edit's request is done.
                let _ = before.recv().await;
            }
            run.await;
            drop(done);
        });
    }

    /// Fetches an open channel's posts once per session, after the account
    /// has loaded, and its counts each time it opens: they are not stored,
    /// and the app forgets them when the user moves to another channel.
    fn fetch_channel(&mut self, channel_id: &str) {
        let Some(session) = &mut self.session else {
            return;
        };
        if session.user_id.is_empty() {
            return;
        }
        matty_api::rt::spawn(load::channel_stats(
            session.client.clone(),
            channel_id.to_owned(),
            self.loaded.clone(),
        ));
        if !session.fetched.insert(channel_id.to_owned()) {
            return;
        }
        matty_api::rt::spawn(load::open_channel(
            session.client.clone(),
            session.user_id.clone(),
            channel_id.to_owned(),
            session.collapsed_threads,
            self.loaded.clone(),
        ));
        if self
            .capabilities
            .as_ref()
            .is_some_and(|c| c.channel_bookmarks)
        {
            matty_api::rt::spawn(crate::bookmarks::fetch(
                session.client.clone(),
                channel_id.to_owned(),
                self.loaded.clone(),
            ));
        }
    }

    /// Fetches the posts of a channel the app is about to open
    /// ([`Command::Prefetch`]), once per session, like [`Self::fetch_channel`]
    /// does for an open one, with its counts; its bookmarks wait for the
    /// open.
    fn prefetch_channel(&mut self, channel_id: &str) {
        let Some(session) = &mut self.session else {
            return;
        };
        if session.user_id.is_empty() || !session.fetched.insert(channel_id.to_owned()) {
            return;
        }
        matty_api::rt::spawn(load::channel_stats(
            session.client.clone(),
            channel_id.to_owned(),
            self.loaded.clone(),
        ));
        matty_api::rt::spawn(load::open_channel(
            session.client.clone(),
            session.user_id.clone(),
            channel_id.to_owned(),
            session.collapsed_threads,
            self.loaded.clone(),
        ));
    }

    /// Writes loaded results in order. Runs of WebSocket events share one
    /// transaction, like a batch of commands.
    /// Writes each result on its own: one that fails, as when another
    /// process holds the database past the busy timeout, is logged and the
    /// rest still land. Stopping at the first error dropped the results
    /// after it, among them images that then never came (#881).
    fn write_all(&mut self, results: impl Iterator<Item = Loaded>, dirty: &mut Dirty) {
        let mut events = Vec::new();
        for result in results {
            match result {
                Loaded::Ws(WsSignal::Event(raw)) => events.push(WsEvent::decode(&raw)),
                other => {
                    self.write_events(std::mem::take(&mut events), dirty);
                    if let Err(error) = self.write_loaded(other, dirty) {
                        tracing::error!(%error, "could not store loaded data");
                    }
                }
            }
        }
        self.write_events(events, dirty);
    }

    fn write_events(&mut self, events: Vec<WsEvent>, dirty: &mut Dirty) {
        if let Err(error) = self.apply_events(events, dirty) {
            tracing::error!(%error, "could not store server events");
        }
    }

    fn apply_events(&mut self, events: Vec<WsEvent>, dirty: &mut Dirty) -> Result<(), StoreError> {
        if events.is_empty() {
            return Ok(());
        }
        let mut fetches = Vec::new();
        // A fetched muted post that changed is the store's to tell now.
        for event in &events {
            if let WsEvent::PostEdited(post) | WsEvent::PostDeleted(post) = event {
                for posts in self.muted_posts.values_mut() {
                    posts.retain(|fetched| fetched.id != post.id);
                }
            }
        }
        let tx = self.store.write()?;
        for event in events {
            events::apply(&tx, event, self.me.as_deref(), dirty, &mut fetches)?;
        }
        tx.commit()?;
        fetches.dedup();
        for what in fetches {
            self.fetch(what);
        }
        Ok(())
    }

    /// Starts a catch-up, or queues one behind the running one. Needs the
    /// account loaded: the plan names the user and their teams.
    fn resync(&mut self) {
        self.start_resync(true);
    }

    /// Catches up the cached channels only: the load that just ended
    /// already refreshed teams and memberships, and stored each channel's
    /// newest post time.
    fn resync_channels(&mut self) {
        self.start_resync(false);
    }

    fn start_resync(&mut self, with_teams: bool) {
        let Some(session) = &mut self.session else {
            return;
        };
        if session.user_id.is_empty() {
            return;
        }
        if session.resyncing {
            session.resync_again = true;
            return;
        }
        let conn = self.store.conn();
        let plan = (|| -> Result<load::ResyncPlan, StoreError> {
            let all_teams = cached_team_ids(conn)?;
            let newest = if with_teams {
                std::collections::HashMap::new()
            } else {
                newest_posts(conn)?
            };
            // Open channels first, then the rest by their newest post.
            let mut channels: Vec<String> = self.open_channels.iter().cloned().collect();
            for channel_id in posts::cached_channels(conn)? {
                if !self.open_channels.contains(&channel_id) {
                    channels.push(channel_id);
                }
            }
            let since = |key: String| -> Result<Option<i64>, StoreError> {
                Ok(posts::cursor(conn, &key)?.and_then(|value| value.parse().ok()))
            };
            let channels = channels
                .into_iter()
                .map(|channel_id| {
                    let cursor = since(posts::channel_since_key(&channel_id))?;
                    Ok((channel_id, cursor))
                })
                .collect::<Result<_, StoreError>>()?;
            let threads = if session.collapsed_threads {
                all_teams
                    .iter()
                    .map(|team_id| Ok((team_id.clone(), since(posts::threads_since_key(team_id))?)))
                    .collect::<Result<_, StoreError>>()?
            } else {
                Vec::new()
            };
            Ok(load::ResyncPlan {
                user_id: session.user_id.clone(),
                teams: if with_teams { all_teams } else { Vec::new() },
                newest,
                channels,
                threads,
                max_response_bytes: MAX_SINCE_BYTES,
            })
        })();
        match plan {
            Ok(plan) => {
                session.resyncing = true;
                matty_api::rt::spawn(load::resync(
                    session.client.clone(),
                    plan,
                    self.loaded.clone(),
                ));
            }
            Err(error) => tracing::error!(%error, "could not plan a resync"),
        }
    }

    /// Runs a fetch an event asked for, when connected. Without a session
    /// the next initial load covers it.
    fn fetch(&self, what: Fetch) {
        // Another channel's counts load again when it opens.
        if let Fetch::Stats(channel_id) = &what
            && !self.open_channels.contains(channel_id)
        {
            return;
        }
        if let Some(session) = &self.session {
            matty_api::rt::spawn(load::fetch(
                session.client.clone(),
                session.user_id.clone(),
                what,
                self.loaded.clone(),
            ));
        }
    }

    /// Stores a page from [`Engine::load_page`] and widens the snapshot
    /// to take it in.
    fn write_page(
        &mut self,
        channel_id: String,
        posts: Option<matty_api::models::PostList>,
        page: Page,
        dirty: &mut Dirty,
    ) -> Result<(), StoreError> {
        let Some(history) = self.history.get_mut(&channel_id) else {
            return Ok(());
        };
        history.loading = false;
        let Some(list) = posts else {
            dirty.direct.push(history.change(&channel_id, true));
            return Ok(());
        };
        let fetched: Vec<_> = list.posts.into_values().collect();
        let mut latest = false;
        match (&page, history.anchor.as_mut()) {
            (Page::Older, anchor) => {
                history.at_start = list.prev_post_id.is_empty();
                match anchor {
                    Some((from, _)) => {
                        *from = fetched.iter().map(|p| p.create_at).fold(*from, i64::min);
                    }
                    None => {
                        history.extra += list.order.len();
                        // The page joins the latest posts, reaching below
                        // a given-up jump's leftovers it overlaps.
                        if let (Some(floor), Some(oldest)) = (
                            self.floors.get_mut(&channel_id),
                            fetched.iter().map(|p| p.create_at).min(),
                        ) {
                            *floor = (*floor).min(oldest - 1);
                        }
                    }
                }
            }
            (_, Some((_, to))) => {
                *to = fetched.iter().map(|p| p.create_at).fold(*to, i64::max);
                latest = list.next_post_id.is_empty();
            }
            (_, None) => {}
        }
        let older = matches!(page, Page::Older);
        let tx = self.store.write()?;
        posts::insert_posts(&tx, &fetched)?;
        if posts::has_thread_root(&tx, &fetched)? {
            dirty.thread_lists.insert(String::new());
        }
        tx.commit()?;
        if latest {
            self.reach_latest(&channel_id);
        }
        self.bound(&channel_id, older);
        let history = &self.history[&channel_id];
        dirty.direct.push(history.change(&channel_id, false));
        dirty.channels.insert(channel_id);
        Ok(())
    }

    /// A history window that reached the newest post becomes the latest
    /// posts again, reaching back as far as it did.
    fn reach_latest(&mut self, channel_id: &str) {
        let roots_only = self
            .session
            .as_ref()
            .is_some_and(|session| session.collapsed_threads);
        let Some(history) = self.history.get_mut(channel_id) else {
            return;
        };
        let Some((from, _)) = history.anchor.take() else {
            return;
        };
        history.stored_newer = None;
        // Everything from `from` on now joins the newest post.
        if let Some(floor) = self.floors.get_mut(channel_id) {
            *floor = (*floor).min(from - 1);
        }
        let shown =
            posts::count_after(self.store.conn(), channel_id, from - 1, roots_only).unwrap_or(0);
        history.extra = shown.saturating_sub(POSTS_WINDOW);
    }

    /// Keeps the open channel's snapshot within [`LOADED_POSTS`] after it
    /// grew at its top (`grew_older`) or bottom: the posts past the cap at
    /// the other end leave it, and [`History`] notes that the store still
    /// has them.
    fn bound(&mut self, channel_id: &str, grew_older: bool) {
        let roots_only = self
            .session
            .as_ref()
            .is_some_and(|session| session.collapsed_threads);
        let floor = self.floors.get(channel_id).copied();
        let Some(history) = self.history.get_mut(channel_id) else {
            return;
        };
        let (window, limit, floor) = match history.anchor {
            Some((from, to)) => (Window::Between(from, to), usize::MAX, None),
            None => (Window::Latest, POSTS_WINDOW + history.extra, floor),
        };
        match posts::window_index(
            self.store.conn(),
            channel_id,
            window,
            limit,
            floor,
            roots_only,
        ) {
            Ok(timestamps) => trim_timestamps(history, &timestamps, grew_older),
            Err(error) => tracing::error!(%error, "could not read a posts snapshot"),
        }
    }

    fn write_loaded(&mut self, result: Loaded, dirty: &mut Dirty) -> Result<(), StoreError> {
        match result {
            Loaded::Account {
                me,
                capabilities,
                preferences,
                teams,
            } => {
                let crt = collapsed_threads(capabilities.collapsed_threads, &preferences);
                let tx = self.store.write()?;
                sidebar::upsert_users(&tx, std::slice::from_ref(&*me))?;
                sidebar::upsert_preferences(&tx, &preferences)?;
                // Teams the user left since the last load go.
                let current: BTreeSet<&str> = teams
                    .iter()
                    .filter(|team| team.delete_at == 0)
                    .map(|team| team.id.as_str())
                    .collect();
                for cached in cached_team_ids(&tx)? {
                    if !current.contains(cached.as_str()) {
                        sidebar::delete_team(&tx, &cached)?;
                    }
                }
                sidebar::upsert_teams(&tx, &teams)?;
                if let Some(order) = preferences.iter().find(|p| p.category == "teams_order") {
                    let ids: Vec<String> = order
                        .value
                        .split(',')
                        .filter(|id| !id.is_empty())
                        .map(str::to_owned)
                        .collect();
                    sidebar::set_team_order(&tx, &ids)?;
                }
                posts::set_cursor(&tx, ME_KEY, &me.id)?;
                posts::set_cursor(&tx, CRT_KEY, if crt { "1" } else { "0" })?;
                tx.commit()?;
                if let Some(session) = &mut self.session {
                    session.user_id = me.id.clone();
                    session.load_failures = 0;
                    session.load_waiting = false;
                    session.collapsed_threads = crt;
                }
                dirty.direct.push(ChangeSet::CollapsedThreads(crt));
                dirty.direct.push(ChangeSet::LinkPreviews(link_previews(
                    capabilities.link_previews,
                    &preferences,
                )));
                self.me = Some(me.id.clone());
                self.capabilities = Some((*capabilities).clone());
                // The window reads the user's own notification preferences
                // (mention keywords) from here.
                dirty.direct.push(ChangeSet::Me(Arc::from(me)));
                dirty
                    .direct
                    .push(ChangeSet::Config(Arc::from(capabilities)));
                dirty.direct.push(ChangeSet::Preferences);
                dirty.saved = true;
                dirty
                    .direct
                    .push(ChangeSet::AccountPreferences(account_preferences(
                        &preferences,
                    )));
                dirty.unreads = true;
                let open: Vec<String> = self.open_channels.iter().cloned().collect();
                for channel_id in open {
                    self.fetch_channel(&channel_id);
                }
                if let Some(channel_id) = self.session.as_mut().and_then(|s| s.prefetch.take()) {
                    self.prefetch_channel(&channel_id);
                }
                let waiting = self
                    .session
                    .as_mut()
                    .map(|s| std::mem::take(&mut s.waiting_images))
                    .unwrap_or_default();
                for (file_id, size) in waiting {
                    self.image(file_id, size, dirty);
                }
            }
            Loaded::Team {
                team_id,
                channels,
                members,
                categories,
                users,
                group_users,
            } => {
                let tx = self.store.write()?;
                sidebar::upsert_users(&tx, &users)?;
                sidebar::upsert_users(&tx, &group_users)?;
                sidebar::upsert_channels(&tx, &channels)?;
                if let Some(me) = &self.me {
                    sidebar::forget_other_memberships(&tx, &team_id, me, &members)?;
                }
                sidebar::upsert_channel_members(&tx, &members)?;
                sidebar::replace_categories(&tx, &team_id, &categories)?;
                tx.commit()?;
                // Its threads count once its channels are known.
                dirty.thread_lists.insert(team_id.clone());
                dirty.teams.insert(team_id);
                dirty.unreads = true;
                dirty
                    .channels
                    .extend(channels.into_iter().map(|channel| channel.id));
                if !group_users.is_empty() {
                    self.sent_users
                        .extend(group_users.iter().map(|user| user.id.clone()));
                    dirty.direct.push(ChangeSet::Users(Arc::from(group_users)));
                }
            }
            Loaded::TeamFailed {
                team_id,
                error,
                attempt,
            } => {
                tracing::warn!(%team_id, %error, attempt, "a team did not load");
                if attempt < load::TEAM_TRIES
                    && let Some(session) = self.session.as_ref().filter(|s| !s.user_id.is_empty())
                {
                    matty_api::rt::spawn(load::retry_team(
                        session.client.clone(),
                        session.user_id.clone(),
                        team_id.clone(),
                        attempt,
                        self.loaded.clone(),
                    ));
                }
                dirty
                    .direct
                    .push(ChangeSet::Connection(Connection::TeamFailed {
                        team_id,
                        error,
                    }));
            }
            Loaded::Expired => {
                tracing::warn!("the server refused the session token");
                dirty
                    .direct
                    .push(ChangeSet::Connection(Connection::Expired));
            }
            Loaded::Failed(error) => {
                tracing::warn!(%error, "the account did not load");
                if let Some(session) = &mut self.session {
                    session.load_failures = session.load_failures.saturating_add(1);
                    session.load_waiting = true;
                    let failures = session.load_failures;
                    let loaded = self.loaded.clone();
                    matty_api::rt::spawn(async move {
                        matty_api::rt::sleep(load::retry_wait(failures)).await;
                        let _ = loaded.send(Loaded::LoadDue { failures });
                    });
                }
                dirty
                    .direct
                    .push(ChangeSet::Connection(Connection::Failed { error }));
            }
            Loaded::LoadDue { failures } => {
                if let Some(session) = &mut self.session
                    && session.load_failures == failures
                {
                    session.load_again(&self.loaded);
                }
            }
            Loaded::Emoji(emoji) => {
                if !emoji.is_empty() {
                    let tx = self.store.write()?;
                    sidebar::upsert_emoji(&tx, &emoji)?;
                    tx.commit()?;
                }
                dirty.emoji = true;
            }
            Loaded::Groups { groups, mine } => {
                dirty.direct.push(ChangeSet::Groups {
                    groups: Arc::from(groups),
                    mine: Arc::from(mine),
                });
            }
            Loaded::FileLink { file_id, link } => {
                dirty.direct.push(ChangeSet::FileLink { file_id, link });
            }
            Loaded::Integrations {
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
                dirty.direct.push(ChangeSet::Integrations {
                    team_id,
                    hooks: Arc::from(hooks),
                    commands: Arc::from(commands),
                    outgoing: Arc::from(outgoing),
                    bots: Arc::from(bots),
                    apps: Arc::from(apps),
                    connections: Arc::from(connections),
                    created,
                    secret,
                    validated,
                });
            }
            Loaded::GroupMembers {
                group_id,
                members,
                total,
            } => {
                if !members.is_empty() {
                    let tx = self.store.write()?;
                    sidebar::upsert_users(&tx, &members)?;
                    tx.commit()?;
                }
                dirty.direct.push(ChangeSet::GroupMembers {
                    group_id,
                    members: Arc::from(members),
                    total,
                });
            }
            Loaded::Users(users) => {
                if !users.is_empty() {
                    let tx = self.store.write()?;
                    sidebar::upsert_users(&tx, &users)?;
                    tx.commit()?;
                    self.sent_users.extend(users.iter().map(|u| u.id.clone()));
                    dirty.direct.push(ChangeSet::Users(Arc::from(users)));
                }
            }
            Loaded::Statuses(statuses) => {
                dirty.direct.push(ChangeSet::Presence(Arc::from(statuses)));
            }
            Loaded::Drafts(drafts) => {
                // The newer copy wins, so a draft typed here while the load
                // ran stays.
                let tx = self.store.write()?;
                for draft in drafts.into_iter().filter(|draft| draft.delete_at == 0) {
                    posts::upsert_draft(&tx, &draft)?;
                    let stored = posts::draft(&tx, &draft.channel_id, &draft.root_id)?;
                    dirty.direct.push(ChangeSet::Draft {
                        channel_id: draft.channel_id,
                        root_id: draft.root_id,
                        draft: stored.map(Arc::new),
                        saved_here: false,
                    });
                }
                tx.commit()?;
            }
            Loaded::StatusesDue => self.fetch_statuses(),
            Loaded::StatusesPoll { poll } if poll == self.status_poll => {
                if self.session.is_some() {
                    self.refresh_statuses();
                    self.schedule_status_poll();
                }
            }
            Loaded::StatusesPoll { .. } => {}
            Loaded::Done => {
                // The server answered the whole load, so what waits from an
                // earlier run goes now, even before the socket is up (#194).
                for channel_id in queue::channels(self.store.conn())? {
                    self.drain(&channel_id, dirty)?;
                }
                self.send_held_deletes(dirty)?;
                // Holds from an earlier run show as held from the start.
                publish_held_deletes(self.store.conn(), dirty)?;
                dirty.direct.push(ChangeSet::Connection(Connection::Loaded));
                if self
                    .session
                    .as_mut()
                    .is_some_and(|session| std::mem::take(&mut session.catch_up_cache))
                {
                    self.resync_channels();
                }
            }
            Loaded::SignedOut => dirty
                .direct
                .push(ChangeSet::Connection(Connection::SignedOut)),
            Loaded::Older { channel_id, posts } => {
                self.write_page(channel_id, posts, Page::Older, dirty)?;
            }
            Loaded::Newer { channel_id, posts } => {
                self.write_page(channel_id, posts, Page::Newer, dirty)?;
            }
            Loaded::Around { channel_id, posts } => {
                let Some(history) = self.history.get_mut(&channel_id) else {
                    return Ok(());
                };
                history.loading = false;
                let Some(around) = posts else {
                    dirty.direct.push(history.change(&channel_id, true));
                    return Ok(());
                };
                let crate::load::Around {
                    post,
                    before,
                    after,
                } = *around;
                let mut fetched = vec![post];
                fetched.extend(before.posts.into_values());
                fetched.extend(after.posts.into_values());
                let from = fetched.iter().map(|p| p.create_at).min().unwrap_or(0);
                let to = fetched.iter().map(|p| p.create_at).max().unwrap_or(0);
                history.at_start = before.prev_post_id.is_empty();
                history.anchor = Some((from, to));
                // A window somewhere else: what was dropped around the old
                // one is no longer next to it.
                history.stored_older = None;
                history.stored_newer = None;
                let tx = self.store.write()?;
                posts::insert_posts(&tx, &fetched)?;
                if posts::has_thread_root(&tx, &fetched)? {
                    dirty.thread_lists.insert(String::new());
                }
                tx.commit()?;
                if after.next_post_id.is_empty() {
                    self.reach_latest(&channel_id);
                    self.bound(&channel_id, false);
                }
                let history = &self.history[&channel_id];
                dirty.direct.push(history.change(&channel_id, false));
                dirty.channels.insert(channel_id);
            }
            Loaded::Thread {
                root_id,
                posts: list,
                older,
                gone,
            } => {
                self.fetching.remove(&format!("thread/{root_id}"));
                let open = self.open_threads.contains(&root_id);
                if gone && open {
                    self.thread_pages
                        .entry(root_id.clone())
                        .or_default()
                        .root_gone = true;
                    dirty.threads.insert(root_id.clone());
                }
                let Some(list) = list else {
                    // A failed first page leaves the cached thread as it
                    // is; a failed older page offers Retry.
                    if let Some(pages) = self.thread_pages.get_mut(&root_id).filter(|_| older) {
                        pages.loading = false;
                        pages.failed = true;
                        dirty.threads.insert(root_id);
                    }
                    return Ok(());
                };
                if open {
                    let pages = self.thread_pages.entry(root_id.clone()).or_default();
                    pages.loading = false;
                    pages.at_start = !list.has_next;
                    let oldest = list
                        .posts
                        .values()
                        .filter(|post| post.id != root_id)
                        .map(|post| (post.create_at, post.id.clone()))
                        .min();
                    if let Some(oldest) = oldest {
                        pages.floor = Some(match pages.floor.take() {
                            Some(floor) if older => floor.min(oldest),
                            _ => oldest,
                        });
                    }
                    dirty.threads.insert(root_id.clone());
                }
                if !list.posts.is_empty() {
                    let tx = self.store.write()?;
                    let fetched: Vec<_> = list.posts.into_values().collect();
                    posts::insert_posts(&tx, &fetched)?;
                    tx.commit()?;
                    dirty.threads.insert(root_id);
                }
            }
            Loaded::Posts {
                channel_id,
                posts: list,
            } => {
                self.channel_loaded(&channel_id, dirty);
                // Posts stored before this page that do not reach it, such
                // as a thread's root fetched from Threads, would show right
                // above it as if nothing came between (#1015). The latest
                // snapshot leaves them out until an older page reaches them.
                let joins = list.prev_post_id.is_empty()
                    || posts::exists(self.store.conn(), &list.prev_post_id)?;
                let fetched: Vec<_> = list.posts.into_values().collect();
                if !joins && let Some(oldest) = fetched.iter().map(|p| p.create_at).min() {
                    let floor = self.floors.entry(channel_id.clone()).or_insert(oldest - 1);
                    *floor = (*floor).max(oldest - 1);
                }
                let tx = self.store.write()?;
                posts::insert_posts(&tx, &fetched)?;
                if posts::has_thread_root(&tx, &fetched)? {
                    dirty.thread_lists.insert(String::new());
                }
                tx.commit()?;
                // A prefetched channel (Command::Prefetch) is not open yet:
                // its authors are asked for now, so they are in when it is.
                if !self.open_channels.contains(&channel_id) {
                    let ids = fetched
                        .iter()
                        .map(|post| post.user_id.clone())
                        .chain(fetched.iter().flat_map(quoted_authors))
                        .chain(fetched.iter().flat_map(reactors))
                        .collect();
                    if let Some(users) = self.ask_users(ids) {
                        dirty.direct.push(users);
                    }
                }
                dirty.channels.insert(channel_id);
            }
            Loaded::Directory {
                team_id,
                channels,
                members,
            } => dirty.direct.push(ChangeSet::Directory {
                team_id,
                channels: Arc::from(channels),
                members: Arc::new(members),
            }),
            Loaded::Upload { upload_id, state } => {
                if !matches!(state, UploadState::Sending(_)) {
                    self.uploads.remove(&upload_id);
                }
                dirty.direct.push(ChangeSet::Upload { upload_id, state });
            }
            Loaded::Download { file_id, state } => {
                dirty.direct.push(ChangeSet::Download { file_id, state });
            }
            Loaded::Image {
                file_id,
                size,
                image,
            } => {
                let key = image_key(&file_id, size);
                self.fetching.remove(&key);
                if let Some((bytes, content_type)) = image {
                    if let Some(media) = &self.media
                        && let Err(error) =
                            media.put(self.store.conn(), &key, &bytes, &content_type)
                    {
                        tracing::warn!(%error, "could not keep an image");
                    }
                    dirty.direct.push(ChangeSet::Image {
                        file_id,
                        size,
                        bytes: Arc::from(bytes),
                        content_type,
                    });
                } else {
                    dirty.direct.push(ChangeSet::ImageMissing { file_id, size });
                }
            }
            Loaded::LinkPreview { url, graph } => {
                self.fetching.remove(&format!("opengraph/{url}"));
                let graph = graph.map(Arc::new);
                self.link_previews.insert(url.clone(), graph.clone());
                dirty.direct.push(ChangeSet::LinkPreview { url, graph });
            }
            Loaded::Gifs {
                query,
                offset,
                page,
            } => dirty.direct.push(ChangeSet::Gifs {
                query,
                offset,
                page: page.map(Arc::new),
            }),
            Loaded::RemoteImage { url, image } => {
                let key = matty_store::media::remote_key(&url);
                self.fetching.remove(&key);
                if let Some((bytes, content_type)) = image {
                    if let Some(media) = &self.media
                        && let Err(error) =
                            media.put(self.store.conn(), &key, &bytes, &content_type)
                    {
                        tracing::warn!(%error, "could not keep an image");
                    }
                    dirty.direct.push(ChangeSet::RemoteImage {
                        url,
                        bytes: Arc::from(bytes),
                        content_type,
                    });
                }
            }
            Loaded::Picture {
                picture,
                id,
                version,
                image,
            } => {
                let key = picture.key(&id, version);
                self.fetching.remove(&key);
                if let Some((bytes, content_type)) = &image
                    && let Some(media) = &self.media
                    && let Err(error) = media.put(self.store.conn(), &key, bytes, content_type)
                {
                    tracing::warn!(%error, ?picture, "could not keep a picture");
                }
                dirty.direct.push(ChangeSet::Picture {
                    picture,
                    id,
                    version,
                    image: image.map(|(bytes, content_type)| (Arc::from(bytes), content_type)),
                });
            }
            Loaded::Suggested { term, users } => {
                if !users.is_empty() {
                    let tx = self.store.write()?;
                    sidebar::upsert_users(&tx, &users)?;
                    tx.commit()?;
                }
                self.sent_users.extend(users.iter().map(|u| u.id.clone()));
                let users: Arc<[matty_api::models::User]> = Arc::from(users);
                if !users.is_empty() {
                    dirty.direct.push(ChangeSet::Users(users.clone()));
                }
                dirty.direct.push(ChangeSet::Suggested { term, users });
            }
            Loaded::Resolved { query, answer } => {
                dirty.direct.push(ChangeSet::LinkResolved { query, answer })
            }
            Loaded::Bookmarks(loaded) => {
                let tx = self.store.write()?;
                crate::bookmarks::write(&tx, loaded, dirty)?;
                tx.commit()?;
            }
            Loaded::Changes(changes) => dirty.direct.extend(changes),
            Loaded::CommandSuggestions {
                channel_id,
                root_id,
                user_input,
                suggestions,
            } => dirty.direct.push(ChangeSet::CommandSuggestions {
                channel_id,
                root_id,
                user_input,
                suggestions: Arc::from(suggestions),
            }),
            Loaded::CommandRan { command, outcome } => dirty.direct.push(ChangeSet::CommandRan {
                channel_id: command.channel_id,
                root_id: command.root_id,
                command: command.command,
                outcome,
            }),
            Loaded::PostActionDone { post_id, action_id } => dirty
                .direct
                .push(ChangeSet::PostActionDone { post_id, action_id }),
            Loaded::DialogSubmitted {
                callback_id,
                cancelled,
                answer,
            } => dirty.direct.push(ChangeSet::DialogSubmitted {
                callback_id,
                cancelled,
                answer,
            }),
            Loaded::Search {
                terms,
                page,
                mut posts,
                more,
                files,
                channels,
            } => {
                // Search leaves out whether the user follows a root's
                // thread; the cache knows (Follow under the result).
                posts::with_followed_threads(self.store.conn(), &mut posts)?;
                let mut archived: Vec<matty_api::models::Channel> = Vec::new();
                for post in &posts {
                    if archived.iter().any(|channel| channel.id == post.channel_id) {
                        continue;
                    }
                    let channel = match sidebar::channel(self.store.conn(), &post.channel_id)? {
                        Some(channel) => Some(channel),
                        None => channels
                            .iter()
                            .find(|channel| channel.id == post.channel_id)
                            .cloned(),
                    };
                    if let Some(channel) = channel.filter(|channel| channel.delete_at != 0) {
                        archived.push(channel);
                    }
                }
                dirty.direct.push(ChangeSet::Search {
                    terms,
                    page,
                    posts: Arc::from(posts),
                    more,
                    files: Arc::from(files),
                    archived: Arc::from(archived),
                })
            }
            Loaded::Listing { listing, mut posts } => {
                posts::with_followed_threads(self.store.conn(), &mut posts)?;
                dirty.direct.push(ChangeSet::Listing {
                    listing,
                    posts: Arc::from(posts),
                })
            }
            Loaded::People { team_id, users } => {
                if !users.is_empty() {
                    let tx = self.store.write()?;
                    sidebar::upsert_users(&tx, &users)?;
                    tx.commit()?;
                }
                dirty.direct.push(ChangeSet::People {
                    team_id,
                    users: Arc::from(users),
                });
            }
            Loaded::Roles(roles) => dirty.direct.push(ChangeSet::Roles(Arc::from(roles))),
            Loaded::TeamMembers(members) => {
                dirty
                    .direct
                    .push(ChangeSet::TeamMembers(Arc::from(members)));
            }
            Loaded::TeamNonMembers {
                team_id,
                invite_id,
                users,
            } => {
                if !users.is_empty() {
                    let tx = self.store.write()?;
                    sidebar::upsert_users(&tx, &users)?;
                    tx.commit()?;
                }
                dirty.direct.push(ChangeSet::TeamNonMembers {
                    team_id,
                    invite_id,
                    users: Arc::from(users),
                });
            }
            Loaded::TeamAdmins { team_id, admins } => {
                dirty.direct.push(ChangeSet::TeamAdmins {
                    team_id,
                    admins: Arc::from(admins),
                });
            }
            Loaded::TeamPeople {
                team_id,
                users,
                admins,
            } => {
                if !users.is_empty() {
                    let tx = self.store.write()?;
                    sidebar::upsert_users(&tx, &users)?;
                    tx.commit()?;
                }
                dirty.direct.push(ChangeSet::TeamPeople {
                    team_id,
                    users: Arc::from(users),
                    admins: Arc::from(admins),
                });
            }
            Loaded::TeamSettings(team) => {
                sidebar::upsert_teams(self.store.conn(), std::slice::from_ref(&*team))?;
                dirty.unreads = true;
                dirty.direct.push(ChangeSet::TeamSettings(Arc::from(team)));
            }
            Loaded::Sessions(sessions) => {
                dirty.direct.push(ChangeSet::Sessions(Arc::from(sessions)));
            }
            Loaded::AuthorizedApps(apps) => {
                dirty
                    .direct
                    .push(ChangeSet::AuthorizedApps(Arc::from(apps)));
            }
            Loaded::Terms(terms) => dirty.direct.push(ChangeSet::Terms(terms.map(Arc::new))),
            Loaded::PasswordChanged => dirty.direct.push(ChangeSet::PasswordChanged),
            Loaded::Deactivated => dirty.direct.push(ChangeSet::Deactivated),
            Loaded::MfaSecret(secret) => dirty.direct.push(ChangeSet::MfaSecret(Arc::new(secret))),
            Loaded::Mfa(me) => {
                let active = me.mfa_active;
                sidebar::upsert_users(self.store.conn(), std::slice::from_ref(&me))?;
                dirty.direct.push(ChangeSet::Users(Arc::from(vec![me])));
                dirty.direct.push(ChangeSet::Mfa(active));
                // MFA was what kept the account from loading: load it now.
                if let Some(session) = self.session.as_mut()
                    && active
                    && session.mfa_blocked
                {
                    session.mfa_blocked = false;
                    session.load.abort();
                    session.load = matty_api::rt::spawn(load::run(
                        session.client.clone(),
                        self.loaded.clone(),
                    ));
                    dirty
                        .direct
                        .push(ChangeSet::Connection(Connection::Loading));
                }
            }
            Loaded::MfaRequired(me) => {
                tracing::warn!("the server requires multi-factor authentication");
                if let Some(session) = self.session.as_mut() {
                    // Setting MFA up writes as this user.
                    session.user_id = me.id.clone();
                    session.mfa_blocked = true;
                }
                sidebar::upsert_users(self.store.conn(), std::slice::from_ref(&me))?;
                dirty.direct.push(ChangeSet::Users(Arc::from(vec![me])));
                dirty
                    .direct
                    .push(ChangeSet::Connection(Connection::MfaRequired));
            }
            Loaded::Invites { team_id, outcomes } => {
                dirty.direct.push(ChangeSet::Invites {
                    team_id,
                    outcomes: Arc::from(outcomes),
                });
            }
            Loaded::AccessTokens { created, tokens } => {
                dirty.direct.push(ChangeSet::AccessTokens {
                    created: created.map(Arc::new),
                    tokens: Arc::from(tokens),
                });
            }
            Loaded::DateJump {
                channel_id,
                date,
                post_id,
            } => {
                dirty.direct.push(ChangeSet::DateJump {
                    channel_id,
                    date,
                    post_id,
                });
            }
            Loaded::CommonTeams {
                channel_id,
                team_ids,
            } => {
                dirty.direct.push(ChangeSet::CommonTeams {
                    channel_id,
                    team_ids: Arc::from(team_ids),
                });
            }
            Loaded::NonMembers { channel_id, users } => {
                if !users.is_empty() {
                    let tx = self.store.write()?;
                    sidebar::upsert_users(&tx, &users)?;
                    tx.commit()?;
                }
                dirty.direct.push(ChangeSet::NonMembers {
                    channel_id,
                    users: Arc::from(users),
                });
            }
            Loaded::ChannelFiles { channel_id, files } => {
                dirty.direct.push(ChangeSet::ChannelFiles {
                    channel_id,
                    files: Arc::from(files),
                });
            }
            Loaded::ChannelMembers {
                channel_id,
                users,
                admins,
            } => {
                if !users.is_empty() {
                    let tx = self.store.write()?;
                    sidebar::upsert_users(&tx, &users)?;
                    tx.commit()?;
                }
                dirty.direct.push(ChangeSet::ChannelMembers {
                    channel_id,
                    users: Arc::from(users),
                    admins: Arc::from(admins),
                });
            }
            Loaded::Ready { channel, member } => {
                let channel_id = channel.id.clone();
                if let Some(me) = &self.me
                    && let Some((category, name)) =
                        sidebar::show_preference(&channel.kind, &channel.id, &channel.name, me)
                {
                    sidebar::upsert_preferences(
                        self.store.conn(),
                        &[Preference {
                            user_id: me.clone(),
                            category: category.into(),
                            name,
                            value: "true".into(),
                        }],
                    )?;
                    dirty.all_teams = true;
                }
                self.write_loaded(
                    Loaded::Channel {
                        channel,
                        member: Some(member),
                    },
                    dirty,
                )?;
                dirty.direct.push(ChangeSet::ChannelReady { channel_id });
            }
            Loaded::Left { channel_id } => {
                let tx = self.store.write()?;
                events::touch_channel(&tx, &channel_id, dirty)?;
                sidebar::delete_channel(&tx, &channel_id)?;
                tx.commit()?;
                dirty.unreads = true;
                dirty.thread_lists.insert(String::new());
            }
            Loaded::Channel { channel, member } => {
                let tx = self.store.write()?;
                // A group message made a channel leaves every team's
                // messages section.
                let was_direct = sidebar::upsert_channels(&tx, std::slice::from_ref(&*channel))?;
                if let Some(member) = member {
                    sidebar::upsert_channel_members(&tx, std::slice::from_ref(&*member))?;
                }
                tx.commit()?;
                // A new channel lands in a category the server picked: for
                // a direct or group message, the messages category of
                // every team.
                dirty.thread_lists.insert(channel.team_id.clone());
                if channel.team_id.is_empty() || was_direct {
                    for team_id in cached_team_ids(self.store.conn())? {
                        self.fetch(Fetch::Categories(team_id));
                    }
                    dirty.all_teams = true;
                } else {
                    self.fetch(Fetch::Categories(channel.team_id.clone()));
                    dirty.teams.insert(channel.team_id.clone());
                }
                dirty.unreads = true;
                dirty.channels.insert(channel.id);
            }
            Loaded::JoinableTeams(teams) => {
                let mine = cached_team_ids(self.store.conn())?;
                let mut teams: Vec<_> = teams
                    .into_iter()
                    .filter(|team| team.delete_at == 0 && !mine.contains(&team.id))
                    .collect();
                teams.sort_by_key(|team| team.display_name.to_lowercase());
                dirty
                    .direct
                    .push(ChangeSet::JoinableTeams(Arc::from(teams)));
            }
            Loaded::JoinedTeam { team_id } => {
                dirty.direct.push(ChangeSet::TeamJoined { team_id });
            }
            Loaded::LeftTeam { team_id } => {
                sidebar::delete_team(self.store.conn(), &team_id)?;
                dirty.unreads = true;
            }
            Loaded::TeamInfo(team) => {
                sidebar::upsert_teams(self.store.conn(), std::slice::from_ref(&*team))?;
                dirty.unreads = true;
            }
            Loaded::Categories {
                team_id,
                categories,
            } => {
                let tx = self.store.write()?;
                sidebar::replace_categories(&tx, &team_id, &categories)?;
                tx.commit()?;
                dirty.teams.insert(team_id);
            }
            Loaded::Capabilities(capabilities) => {
                let preferences = all_preferences(self.store.conn())?;
                let crt = collapsed_threads(capabilities.collapsed_threads, &preferences);
                posts::set_cursor(self.store.conn(), CRT_KEY, if crt { "1" } else { "0" })?;
                if let Some(session) = &mut self.session {
                    session.collapsed_threads = crt;
                }
                dirty.direct.push(ChangeSet::CollapsedThreads(crt));
                dirty.direct.push(ChangeSet::LinkPreviews(link_previews(
                    capabilities.link_previews,
                    &preferences,
                )));
                self.capabilities = Some((*capabilities).clone());
                dirty
                    .direct
                    .push(ChangeSet::Config(Arc::from(capabilities)));
                dirty.all_teams = true;
                dirty.unreads = true;
                dirty.channels.extend(self.open_channels.iter().cloned());
            }
            Loaded::Ws(signal) => match signal {
                WsSignal::State(state) => {
                    let online = matches!(state, ConnectionState::Connected { .. });
                    // Writes name the connection, so the server doesn't send
                    // their echo back to it (`Client::with_connection_id`).
                    if let ConnectionState::Connected { connection_id } = &state
                        && let Some(session) = &mut self.session
                    {
                        session.client = session.client.with_connection_id(connection_id.as_str());
                    }
                    if let Some(session) = &mut self.session
                        && (online || session.was_connected)
                        && !matches!(state, ConnectionState::Connecting)
                    {
                        session.online = online;
                    }
                    if !online {
                        // Faults on either side of a restart don't add up.
                        self.server_faults.clear();
                    }
                    // A failed outbox write must not leave the UI reconnecting
                    // after the socket has already come back.
                    dirty
                        .direct
                        .push(ChangeSet::Connection(Connection::Socket(state)));
                    if online && let Some(session) = &mut self.session {
                        // Even a resumed stream can miss channel events, so
                        // every reconnect catches up (WsSignal docs).
                        if session.was_connected {
                            dirty.resync = true;
                        }
                        session.was_connected = true;
                        // The server answers now, so an account that did
                        // not load does not wait out its pause, nor a try
                        // still hanging from before.
                        if session.load_failures > 0 && !session.mfa_blocked {
                            session.load_waiting = true;
                        }
                        session.load_again(&self.loaded);
                        self.refresh_statuses();
                        self.poll_statuses();
                        // What was written while offline, or before a
                        // restart, goes now, channel by channel.
                        for channel_id in queue::channels(self.store.conn())? {
                            self.drain(&channel_id, dirty)?;
                        }
                        self.send_held_deletes(dirty)?;
                    }
                }
                WsSignal::Gap { .. } | WsSignal::ResyncRequired => dirty.resync = true,
                WsSignal::Event(raw) => self.apply_events(vec![WsEvent::decode(&raw)], dirty)?,
            },
            Loaded::Since {
                channel_id,
                posts: list,
            } => {
                self.channel_loaded(&channel_id, dirty);
                let tx = self.store.write()?;
                for change in list.changes() {
                    match change {
                        PostChange::Upsert(post) => {
                            events::touch_thread_list(&tx, &post.id, &post.root_id, dirty)?;
                            posts::insert_posts(&tx, std::slice::from_ref(post))?;
                        }
                        PostChange::Deleted { id, root_id, .. } => {
                            events::touch_thread_list(&tx, id, root_id, dirty)?;
                            let delete_at = list.posts.get(id).map_or(1, |p| p.delete_at);
                            posts::mark_deleted(&tx, id, delete_at)?;
                        }
                    }
                }
                tx.commit()?;
                dirty.channels.insert(channel_id);
                dirty.threads.extend(self.open_threads.iter().cloned());
            }
            Loaded::UnreadPosts {
                channel_id,
                posts: list,
            } => {
                events::touch_channel(self.store.conn(), &channel_id, dirty)?;
                self.muted_posts
                    .insert(channel_id, list.posts.into_values().collect());
            }
            Loaded::Reset {
                channel_id,
                posts: list,
            } => {
                self.channel_loaded(&channel_id, dirty);
                let tx = self.store.write()?;
                posts::clear_channel(&tx, &channel_id)?;
                let fresh: Vec<_> = list.posts.into_values().collect();
                posts::insert_posts(&tx, &fresh)?;
                tx.commit()?;
                dirty.channels.insert(channel_id);
                dirty.threads.extend(self.open_threads.iter().cloned());
            }
            Loaded::MoreThreads { team_id, threads } => {
                let pages = self.thread_list_pages.entry(team_id.clone()).or_default();
                pages.loading = false;
                dirty.thread_lists.insert(team_id.clone());
                let Some(page) = threads else {
                    pages.failed = true;
                    return Ok(());
                };
                pages.extra += page.threads.len();
                pages.total = Some(page.total);
                pages.complete = page.threads.len() < THREADS_PAGE as usize;
                let tx = self.store.write()?;
                posts::upsert_threads(&tx, &team_id, &page.threads)?;
                tx.commit()?;
            }
            Loaded::Threads {
                team_id,
                threads,
                total,
            } => {
                self.fetching.remove(&format!("threads/{team_id}"));
                if let Some(total) = total {
                    self.thread_list_pages
                        .entry(team_id.clone())
                        .or_default()
                        .total = Some(total);
                }
                let tx = self.store.write()?;
                posts::upsert_threads(&tx, &team_id, &threads)?;
                let newest = threads
                    .iter()
                    .map(|t| t.last_reply_at.max(t.last_viewed_at))
                    .max()
                    .unwrap_or(0);
                if newest > 0 {
                    posts::advance_since(&tx, &posts::threads_since_key(&team_id), newest)?;
                }
                tx.commit()?;
                dirty.thread_lists.insert(team_id);
            }
            Loaded::Sent {
                pending_post_id,
                post,
            } => {
                // First, so a failed write cannot hold the channel's queue.
                self.sent(&pending_post_id);
                self.server_faults.remove(&pending_post_id);
                let tx = self.store.write()?;
                outbox::confirm(&tx, &pending_post_id, &post, self.me.as_deref(), dirty)?;
                tx.commit()?;
                self.drain(&post.channel_id, dirty)?;
            }
            Loaded::FileUp {
                pending_post_id,
                path,
                file_id,
            } => {
                queue::file_up(self.store.conn(), &pending_post_id, &path, &file_id)?;
            }
            Loaded::SendFailed {
                pending_post_id,
                error,
                transient,
                server_fault,
            } => {
                tracing::warn!(%pending_post_id, %error, transient, "a send failed");
                let channel_id = self.sent(&pending_post_id);
                // A restarting server also answers with faults, but it
                // drops the socket, and then nothing gives up.
                let connected = self
                    .session
                    .as_ref()
                    .is_some_and(|session| session.online && session.was_connected);
                let transient = if server_fault && connected {
                    let (faults, since) = self
                        .server_faults
                        .entry(pending_post_id.clone())
                        .or_insert_with(|| (0, Instant::now()));
                    *faults += 1;
                    *faults < outbox::SERVER_FAULT_TRIES
                        || since.elapsed() < outbox::SERVER_FAULT_FOR
                } else {
                    transient
                };
                if !(transient && server_fault) {
                    self.server_faults.remove(&pending_post_id);
                }
                let queued = queue::get(self.store.conn(), &pending_post_id)?;
                match (queued, channel_id) {
                    // Still queued, first in line: it goes again after a
                    // pause, or when the socket is back.
                    (Some(outgoing), Some(channel_id)) if transient => {
                        let loaded = self.loaded.clone();
                        let wait = outbox::backoff(outgoing.attempts);
                        matty_api::rt::spawn(async move {
                            matty_api::rt::sleep(wait).await;
                            let _ = loaded.send(Loaded::Drain { channel_id });
                        });
                    }
                    (_, channel_id) => {
                        outbox::fail(self.store.conn(), &pending_post_id, &error, dirty)?;
                        if let Some(channel_id) = channel_id {
                            self.drain(&channel_id, dirty)?;
                        }
                    }
                }
            }
            Loaded::Drain { channel_id } => self.drain(&channel_id, dirty)?,
            Loaded::Edited(post) => {
                let mut fetches = Vec::new();
                events::apply(
                    self.store.conn(),
                    WsEvent::PostEdited(post),
                    self.me.as_deref(),
                    dirty,
                    &mut fetches,
                )?;
            }
            Loaded::DeleteDue => self.send_held_deletes(dirty)?,
            Loaded::Deleted { post_id } => {
                let was_sending = self.deleting.remove(&post_id);
                let was_held = queue::release_delete(self.store.conn(), &post_id)?;
                if was_sending || was_held {
                    publish_held_deletes(self.store.conn(), dirty)?;
                }
                if let Some(post) = posts::post(self.store.conn(), &post_id)? {
                    let mut fetches = Vec::new();
                    events::apply(
                        self.store.conn(),
                        WsEvent::PostDeleted(Box::new(post)),
                        self.me.as_deref(),
                        dirty,
                        &mut fetches,
                    )?;
                }
            }
            Loaded::Unread(unread) => {
                let state = sidebar::ReadState {
                    last_viewed_at: unread.last_viewed_at,
                    msg_count: unread.msg_count,
                    msg_count_root: unread.msg_count_root,
                    mention_count: unread.mention_count,
                    mention_count_root: unread.mention_count_root,
                    urgent_mention_count: unread.urgent_mention_count,
                };
                let conn = self.store.conn();
                sidebar::set_read_state(conn, &unread.channel_id, &unread.user_id, &state)?;
                events::touch_channel(conn, &unread.channel_id, dirty)?;
            }
            Loaded::ReactFailed {
                reaction,
                added,
                error,
            } => {
                react_locally(self.store.conn(), &reaction, !added, dirty)?;
                let action = reaction_action(added);
                dirty.direct.push(ChangeSet::Failed(match error {
                    None => CommandError::Offline { action },
                    Some(error) => CommandError::Server {
                        action,
                        target: reaction.post_id.clone(),
                        error,
                    },
                }));
            }
            Loaded::WriteFailed {
                action,
                target,
                error,
            } => {
                if action == "delete scheduled message" {
                    self.cancelling.remove(&target);
                }
                // A held delete the server refused is not tried again; one
                // that did not reach it waits for the next connection
                // (#1542).
                if action == "delete" && self.deleting.remove(&target) {
                    if error.is_some() {
                        queue::release_delete(self.store.conn(), &target)?;
                        publish_held_deletes(self.store.conn(), dirty)?;
                    } else {
                        self.wake_for_deletes(15_000);
                    }
                }
                // Saved shows at once, so a refusal takes it back.
                if matches!(action, "save message" | "unsave message") {
                    let preference = Preference {
                        user_id: self.me.clone().unwrap_or_default(),
                        category: SAVED_CATEGORY.into(),
                        name: target.clone(),
                        value: "true".into(),
                    };
                    if action == "save message" {
                        sidebar::delete_preferences(self.store.conn(), &[preference])?;
                    } else {
                        sidebar::upsert_preferences(self.store.conn(), &[preference])?;
                    }
                    dirty.saved = true;
                }
                // So does following a thread.
                if matches!(action, "follow thread" | "unfollow thread") {
                    posts::set_following(self.store.conn(), &target, action == "unfollow thread")?;
                    dirty
                        .thread_lists
                        .extend(self.open_thread_lists.iter().cloned());
                }
                // An edit or delete the view already showed goes back to
                // what the cache holds.
                if matches!(action, "edit" | "delete")
                    && let Some(post) = posts::post(self.store.conn(), &target)?
                {
                    dirty.channels.insert(post.channel_id);
                    if self.open_threads.contains(&post.root_id) {
                        dirty.threads.insert(post.root_id);
                    } else if self.open_threads.contains(&post.id) {
                        dirty.threads.insert(post.id);
                    }
                }
                dirty.direct.push(ChangeSet::Failed(match error {
                    None => CommandError::Offline { action },
                    Some(error) => CommandError::Server {
                        action,
                        target,
                        error,
                    },
                }));
            }
            Loaded::Scheduled(change) => {
                if let crate::priority::ScheduledChange::Remove(id) = &change {
                    self.cancelling.remove(id);
                }
                dirty.scheduled.push(change);
            }
            Loaded::Acknowledged { ack, acknowledged } => {
                crate::priority::acknowledge_locally(self.store.conn(), &ack, acknowledged, dirty)?;
            }
            Loaded::AckFailed {
                ack,
                acknowledged,
                error,
            } => {
                // Undo what the store showed.
                crate::priority::acknowledge_locally(
                    self.store.conn(),
                    &ack,
                    !acknowledged,
                    dirty,
                )?;
                let action = crate::priority::ack_action(acknowledged);
                dirty.direct.push(ChangeSet::Failed(match error {
                    None => CommandError::Offline { action },
                    Some(error) => CommandError::Server {
                        action,
                        target: ack.post_id,
                        error,
                    },
                }));
            }
            Loaded::ListingOffline(listing) => {
                let change = cached_listing(self.store.conn(), listing)?;
                dirty.direct.push(change);
            }
            Loaded::Resynced => {
                dirty
                    .direct
                    .push(ChangeSet::Connection(Connection::Resynced));
                if let Some(session) = &mut self.session {
                    session.resyncing = false;
                    if std::mem::take(&mut session.resync_again) {
                        dirty.resync = true;
                    }
                }
            }
            Loaded::Stats(stats) => {
                self.member_counts
                    .insert(stats.channel_id.clone(), stats.member_count);
                if self.open_channels.contains(&stats.channel_id) {
                    dirty.direct.push(ChangeSet::Stats(Arc::new(stats)));
                } else {
                    self.early_stats
                        .insert(stats.channel_id.clone(), Arc::new(stats));
                }
            }
            Loaded::PostsFailed { channel_id, error } => {
                if let Some(session) = &mut self.session {
                    session.fetched.remove(&channel_id);
                }
                self.failed_channels.insert(channel_id.clone());
                dirty
                    .direct
                    .push(ChangeSet::Connection(Connection::ChannelFailed {
                        channel_id,
                        error,
                    }));
            }
        }
        Ok(())
    }

    fn publish(&mut self, mut dirty: Dirty) {
        if (dirty.saved || dirty.preferences)
            && let Ok(saved) = saved_post_ids(self.store.conn())
        {
            dirty.direct.push(ChangeSet::Saved(Arc::from(saved)));
        }
        if dirty.preferences {
            self.preferences_changed(&mut dirty);
        }
        if dirty.resync {
            self.resync();
        }
        if self.scheduled.apply(std::mem::take(&mut dirty.scheduled)) {
            dirty
                .direct
                .push(ChangeSet::Scheduled(self.scheduled.snapshot()));
        }
        let mut changes = dirty.direct;
        if let Some(channel_id) = self.peeking.take() {
            match peek_posts(self.store.conn(), &channel_id) {
                Ok(posts) if !posts.is_empty() => changes.push(ChangeSet::Peeked {
                    channel_id,
                    posts: Arc::from(posts),
                }),
                Ok(_) => self.peeking = Some(channel_id),
                Err(error) => tracing::error!(%error, "could not read a peeked channel"),
            }
        }
        // "Loaded" goes after the sidebars and unreads it may share a batch
        // with, so whoever waits for it has them.
        let loaded = changes
            .iter()
            .position(|change| matches!(change, ChangeSet::Connection(Connection::Loaded)))
            .map(|at| changes.remove(at));
        let conn = self.store.conn();
        let mut unexplained = Vec::new();
        let user_id = posts::cursor(conn, ME_KEY).ok().flatten();
        let mode = match cached_crt(conn) {
            Ok(true) => UnreadMode::CollapsedThreads,
            _ => UnreadMode::AllPosts,
        };
        if let Some(user_id) = &user_id {
            let teams = if dirty.all_teams {
                cached_team_ids(conn).unwrap_or_default()
            } else {
                dirty.teams.into_iter().collect()
            };
            let unreads = dirty.unreads || !dirty.thread_lists.is_empty();
            let split = if teams.is_empty() && !unreads {
                muted::Split::default()
            } else {
                let split = split_muted(conn, user_id, mode, &self.muted_posts);
                // A channel read since needs its fetched posts no longer.
                self.muted_posts
                    .retain(|channel_id, _| split.channels.contains(channel_id));
                split
            };
            // Offline, the fetch waits for a session to ask in.
            if self.session.is_some() {
                unexplained = muted::to_fetch(&split, &mut self.muted_tried);
            }
            for team_id in teams {
                match sidebar::sidebar_snapshot(conn, &team_id, user_id, mode) {
                    Ok(mut sections) => {
                        for channel in sections.iter_mut().flat_map(|s| s.channels.iter_mut()) {
                            channel.unreads.wide_mentions = split.wide_in(&channel.id);
                        }
                        changes.push(ChangeSet::Sidebar {
                            team_id,
                            sections: Arc::from(sections),
                        });
                    }
                    Err(error) => tracing::error!(%error, "could not read a sidebar snapshot"),
                }
            }
            if dirty.emoji {
                match sidebar::custom_emoji(conn) {
                    Ok(emoji) => changes.push(ChangeSet::CustomEmoji(Arc::from(emoji))),
                    Err(error) => tracing::error!(%error, "could not read custom emoji"),
                }
            }
            // A thread's unread state moves its team's badge too.
            if unreads {
                match sidebar::teams_with_unreads(conn, user_id, mode) {
                    Ok(mut teams) => {
                        for team in &mut teams {
                            team.wide_mentions = split.wide_in_team(&team.id);
                        }
                        changes.push(ChangeSet::Unreads {
                            teams: Arc::from(teams),
                        });
                    }
                    Err(error) => tracing::error!(%error, "could not read team unreads"),
                }
            }
        }
        changes.extend(loaded);
        for root_id in dirty.threads {
            if !self.open_threads.contains(&root_id) {
                continue;
            }
            let pages = self.thread_pages.get(&root_id);
            match posts::thread(conn, &root_id) {
                Ok(mut thread) => {
                    if thread.first().is_none_or(|first| first.id != root_id) {
                        let deleted = posts::post(conn, &root_id)
                            .ok()
                            .flatten()
                            .filter(|root| root.delete_at != 0);
                        if let Some(root) = deleted {
                            // Deleted while open: a stand-in says so and
                            // the thread takes no more replies.
                            thread = vec![matty_api::models::Post {
                                delete_at: root.delete_at,
                                ..gone_root(&root_id, Some(&root))
                            }];
                        } else if pages.is_some_and(|pages| pages.root_gone) {
                            thread.insert(0, gone_root(&root_id, thread.first()));
                        } else {
                            // Replies without their root wait for it.
                            thread.clear();
                        }
                    }
                    let older =
                        pages.and_then(|pages| pages.floor.as_ref().filter(|_| !pages.at_start));
                    // Cached replies older than the pages loaded would show
                    // above a gap; they wait until a page reaches them.
                    if let Some((at, id)) = older {
                        thread.retain(|post| {
                            post.id == root_id || (post.create_at, &post.id) >= (*at, id)
                        });
                    }
                    changes.push(ChangeSet::Thread {
                        root_id,
                        posts: Arc::from(thread),
                        older: older.is_some(),
                        failed: pages.is_some_and(|pages| pages.failed),
                    });
                }
                Err(error) => tracing::error!(%error, "could not read a thread snapshot"),
            }
        }
        // A thread in a direct or group message is in every team's list.
        if dirty.thread_lists.remove("") {
            dirty
                .thread_lists
                .extend(self.open_thread_lists.iter().cloned());
        }
        for team_id in dirty.thread_lists {
            if !self.open_thread_lists.contains(&team_id) {
                continue;
            }
            let pages = self.thread_list_pages.get(&team_id);
            let limit = THREAD_LIST + pages.map_or(0, |pages| pages.extra);
            let list = posts::threads(conn, &team_id, false, limit).and_then(|threads| {
                let ids: Vec<&str> = threads.iter().map(|thread| thread.id.as_str()).collect();
                let mut by_id: std::collections::HashMap<String, matty_api::models::Post> =
                    posts::posts_by_ids(conn, &ids)?
                        .into_iter()
                        .map(|post| (post.id.clone(), post))
                        .collect();
                let roots: Vec<_> = threads
                    .iter()
                    .filter_map(|thread| by_id.remove(&thread.id))
                    .collect();
                Ok((threads, roots))
            });
            match list {
                Ok((threads, roots)) => {
                    let more = pages.is_some_and(|pages| {
                        !pages.complete
                            && pages
                                .total
                                .is_some_and(|total| total > threads.len() as i64)
                    });
                    changes.push(ChangeSet::ThreadList {
                        team_id,
                        threads: Arc::from(threads),
                        roots: Arc::from(roots),
                        more,
                        failed: pages.is_some_and(|pages| pages.failed),
                    });
                }
                Err(error) => tracing::error!(%error, "could not read a thread list"),
            }
        }
        for channel_id in dirty.outbox {
            match queue::for_channel(conn, &channel_id) {
                Ok(sends) => changes.push(ChangeSet::Outbox {
                    channel_id,
                    sends: Arc::from(sends),
                }),
                Err(error) => tracing::error!(%error, "could not read the outbox"),
            }
        }
        let roots_only = mode == UnreadMode::CollapsedThreads;
        for channel_id in dirty.channels {
            if !self.open_channels.contains(&channel_id) {
                continue;
            }
            let member = self.me.as_deref().and_then(|me| {
                sidebar::channel_member(conn, &channel_id, me)
                    .inspect_err(|error| tracing::error!(%error, "could not read a membership"))
                    .ok()
                    .flatten()
            });
            match sidebar::channel(conn, &channel_id) {
                Ok(Some(channel)) => {
                    let sent = (
                        channel.update_at,
                        channel.delete_at,
                        member.as_ref().map(|m| m.notify_props.clone()),
                    );
                    if self.sent_channels.get(&channel_id) != Some(&sent) {
                        self.sent_channels.insert(channel_id.clone(), sent);
                        changes.push(ChangeSet::Channel {
                            channel: Arc::new(channel),
                            member: member.map(Arc::new),
                        });
                    }
                }
                Ok(None) => {}
                Err(error) => tracing::error!(%error, "could not read a channel"),
            }
            let floor = self.floors.get(&channel_id).copied();
            match snapshot(
                conn,
                &channel_id,
                self.history.get(&channel_id),
                floor,
                roots_only,
            ) {
                Ok(window) => {
                    if !roots_only {
                        match reply_roots(conn, &window) {
                            Ok(roots) if !roots.is_empty() => {
                                changes.push(ChangeSet::ReplyRoots {
                                    channel_id: channel_id.clone(),
                                    roots: Arc::from(roots),
                                });
                            }
                            Ok(_) => {}
                            Err(error) => tracing::error!(%error, "could not read reply roots"),
                        }
                    }
                    changes.push(ChangeSet::Posts {
                        channel_id,
                        posts: Arc::from(window),
                    });
                }
                Err(error) => tracing::error!(%error, "could not read a posts snapshot"),
            }
        }
        if let Some(users) = self.authors(&changes) {
            // Ahead of the posts, so names are there when they draw.
            changes.insert(0, users);
        }
        for change in changes {
            self.subscribers
                .retain(|subscriber| subscriber.try_send(change.clone()).is_ok());
        }
        for channel_id in unexplained {
            self.fetch(Fetch::UnreadPosts {
                channel_id,
                collapsed_threads: mode == UnreadMode::CollapsedThreads,
            });
        }
    }

    /// The not yet sent authors of the posts in `changes`: those the cache
    /// has as a change set, and the rest asked of the server once.
    fn authors(&mut self, changes: &[ChangeSet]) -> Option<ChangeSet> {
        let mut ids = BTreeSet::new();
        for change in changes {
            match change {
                ChangeSet::Posts { posts, .. }
                | ChangeSet::Peeked { posts, .. }
                | ChangeSet::ReplyRoots { roots: posts, .. }
                | ChangeSet::Thread { posts, .. }
                | ChangeSet::Listing { posts, .. } => {
                    ids.extend(posts.iter().map(|post| post.user_id.clone()));
                    // Forwards quote another post, named by its author.
                    ids.extend(posts.iter().flat_map(quoted_authors));
                    // A reaction's tooltip names everyone who reacted.
                    ids.extend(posts.iter().flat_map(reactors));
                }
                // A channel's intro names who made it.
                ChangeSet::Channel { channel, .. } if !channel.creator_id.is_empty() => {
                    ids.insert(channel.creator_id.clone());
                }
                // Found files name who posted them.
                ChangeSet::Search { posts, files, .. } => {
                    ids.extend(posts.iter().map(|post| post.user_id.clone()));
                    ids.extend(posts.iter().flat_map(quoted_authors));
                    ids.extend(files.iter().map(|file| file.user_id.clone()));
                }
                ChangeSet::ChannelFiles { files, .. } => {
                    ids.extend(files.iter().map(|file| file.user_id.clone()));
                }
                // The Threads view names each root's author and who replied.
                ChangeSet::ThreadList { threads, roots, .. } => {
                    ids.extend(roots.iter().map(|post| post.user_id.clone()));
                    ids.extend(threads.iter().flat_map(|t| t.participants.iter().cloned()));
                }
                _ => {}
            }
        }
        self.ask_users(ids)
    }

    /// Statuses and profiles for `ids`: the profiles the cache has, as a
    /// change to send, and the rest fetched from the server.
    fn ask_users(&mut self, mut ids: BTreeSet<String>) -> Option<ChangeSet> {
        self.watch_statuses(&ids);
        ids.retain(|id| !id.is_empty() && !self.sent_users.contains(id));
        if ids.is_empty() {
            return None;
        }
        let ids: Vec<String> = ids.into_iter().collect();
        let found = sidebar::users(self.store.conn(), &ids).unwrap_or_else(|error| {
            tracing::error!(%error, "could not read users");
            Vec::new()
        });
        self.sent_users.extend(found.iter().map(|u| u.id.clone()));
        let missing: Vec<String> = ids
            .into_iter()
            .filter(|id| !self.sent_users.contains(id) && !self.asked_users.contains(id))
            .collect();
        if let Some(session) = self.session.as_ref()
            && !missing.is_empty()
        {
            self.asked_users.extend(missing.iter().cloned());
            let client = session.client.clone();
            let loaded = self.loaded.clone();
            matty_api::rt::spawn(async move {
                match client.users_by_ids(&missing).await {
                    Ok(users) => {
                        let _ = loaded.send(Loaded::Users(users));
                    }
                    Err(error) => tracing::warn!(%error, "could not fetch post authors"),
                }
            });
        }
        (!found.is_empty()).then(|| ChangeSet::Users(Arc::from(found)))
    }
}

impl Engine {
    /// Queues the statuses of `ids` (but the user's own, which the account
    /// load and `status_change` keep) and wakes the engine when the batch
    /// window closes.
    fn watch_statuses(&mut self, ids: &BTreeSet<String>) {
        if self.session.is_none() {
            return;
        }
        let me = self.me.as_deref();
        let ids = ids.iter().map(String::as_str).filter(|id| Some(*id) != me);
        let Some(due) = self.statuses.add(ids, Instant::now()) else {
            return;
        };
        let loaded = self.loaded.clone();
        matty_api::rt::spawn(async move {
            matty_api::rt::sleep(due.saturating_duration_since(Instant::now())).await;
            let _ = loaded.send(Loaded::StatusesDue);
        });
    }

    /// Whether the server tracks statuses; until its config comes, yes.
    fn statuses_on(&self) -> bool {
        self.capabilities.as_ref().is_none_or(|c| c.user_statuses)
    }

    /// The batch window closed: asks for its statuses in one request.
    fn fetch_statuses(&mut self) {
        let Some(session) = self.session.as_ref() else {
            return;
        };
        let Some(ids) = self.statuses.take(Instant::now()) else {
            return;
        };
        if !self.statuses_on() {
            return;
        }
        let client = session.client.clone();
        let loaded = self.loaded.clone();
        matty_api::rt::spawn(async move {
            match client.statuses(&ids).await {
                Ok(statuses) => {
                    let _ = loaded.send(Loaded::Statuses(statuses));
                }
                Err(error) => tracing::warn!(%error, "could not fetch statuses"),
            }
        });
    }

    /// Asks for everyone's statuses again each [`STATUS_POLL`], from now
    /// on. The server tells a connection only about its own user's status
    /// changes, so the official web app asks again each minute too
    /// (`STATUS_INTERVAL`); without it, a presence dot keeps the status it
    /// had when it was first shown.
    fn poll_statuses(&mut self) {
        self.status_poll += 1;
        self.schedule_status_poll();
    }

    fn schedule_status_poll(&self) {
        let loaded = self.loaded.clone();
        let poll = self.status_poll;
        matty_api::rt::spawn(async move {
            matty_api::rt::sleep(STATUS_POLL).await;
            let _ = loaded.send(Loaded::StatusesPoll { poll });
        });
    }

    /// After a reconnect: statuses changed while the socket was down went
    /// unannounced, so asks again for everyone shown, over the socket.
    fn refresh_statuses(&self) {
        if !self.statuses_on() {
            return;
        }
        let Some(connection) = self.session.as_ref().and_then(|s| s.socket.connection()) else {
            return;
        };
        let ids: Vec<String> = self.statuses.known().map(str::to_owned).collect();
        if ids.is_empty() {
            return;
        }
        let loaded = self.loaded.clone();
        matty_api::rt::spawn(async move {
            let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
            match connection.get_statuses_by_ids(&ids).await {
                Ok(reply) if reply.is_ok() => {
                    let statuses = crate::presence::statuses_reply(reply.data);
                    if !statuses.is_empty() {
                        let _ = loaded.send(Loaded::Statuses(statuses));
                    }
                }
                Ok(reply) => tracing::debug!(?reply.error, "statuses were refused"),
                Err(error) => tracing::debug!(%error, "could not refresh statuses"),
            }
        });
    }

    /// Preferences changed: the collapsed-threads choice may have too, which
    /// changes every count and the channel windows.
    fn preferences_changed(&mut self, dirty: &mut Dirty) {
        dirty.direct.push(ChangeSet::Preferences);
        let conn = self.store.conn();
        let Ok(preferences) = all_preferences(conn) else {
            return;
        };
        dirty
            .direct
            .push(ChangeSet::AccountPreferences(account_preferences(
                &preferences,
            )));
        let Some(capabilities) = &self.capabilities else {
            return;
        };
        let crt = collapsed_threads(capabilities.collapsed_threads, &preferences);
        dirty.direct.push(ChangeSet::CollapsedThreads(crt));
        dirty.direct.push(ChangeSet::LinkPreviews(link_previews(
            capabilities.link_previews,
            &preferences,
        )));
        if cached_crt(conn).ok() == Some(crt) {
            return;
        }
        if let Err(error) = posts::set_cursor(conn, CRT_KEY, if crt { "1" } else { "0" }) {
            tracing::error!(%error, "could not store the collapsed-threads mode");
        }
        if let Some(session) = &mut self.session {
            session.collapsed_threads = crt;
        }
        dirty.all_teams = true;
        dirty.unreads = true;
        dirty.channels.extend(self.open_channels.iter().cloned());
        if !crt {
            self.fetch_replies();
        }
    }

    /// Collapsed reply threads went off: the open channels were fetched
    /// without their replies, so their newest page comes again with them
    /// (#123).
    fn fetch_replies(&self) {
        let Some(session) = self.session.as_ref().filter(|s| !s.user_id.is_empty()) else {
            return;
        };
        for channel_id in self.open_channels.iter().cloned() {
            let client = session.client.clone();
            let results = self.loaded.clone();
            matty_api::rt::spawn(async move {
                match client
                    .channel_posts(&channel_id, &matty_api::PostsQuery::latest(HISTORY_PAGE))
                    .await
                {
                    Ok(posts) => {
                        let _ = results.send(Loaded::Posts { channel_id, posts });
                    }
                    Err(error) => tracing::debug!(%error, "could not read the replies"),
                }
            });
        }
    }
}

/// The authors of the posts a post quotes through permalinks.
fn quoted_authors(post: &matty_api::models::Post) -> impl Iterator<Item = String> + '_ {
    post.metadata
        .embeds
        .iter()
        .filter(|embed| embed.kind == matty_api::models::EmbedKind::Permalink)
        .filter_map(|embed| {
            let id = embed.data.as_ref()?.get("post")?.get("user_id")?.as_str()?;
            (!id.is_empty()).then(|| id.to_owned())
        })
}

/// Who reacted to `post`, for the reaction tooltips' names (#621).
fn reactors(post: &matty_api::models::Post) -> impl Iterator<Item = String> + '_ {
    post.metadata
        .reactions
        .iter()
        .map(|reaction| reaction.user_id.clone())
}

/// A 26-character id, as the server gives, for a post sent in the web
/// demo, made from its pending id so a send never gets two.
fn demo_post_id(pending_post_id: &str) -> String {
    use std::hash::{Hash as _, Hasher as _};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    pending_post_id.hash(&mut hasher);
    format!("demo{:022x}", u128::from(hasher.finish()))
}

/// Whether there is a signed-in session to call the server with.
/// `matty --offline` has none; a dropped network still has one, and its
/// calls fail as [`CommandError::Offline`].
fn connected(session: Option<&Session>) -> bool {
    session.is_some_and(|s| !s.user_id.is_empty())
}

/// What toggling a reaction asked, for [`CommandError`].
fn reaction_action(add: bool) -> &'static str {
    if add {
        "add reaction"
    } else {
        "remove reaction"
    }
}

/// A listing answered from the cache, for when the server cannot be
/// reached (#163): the saved posts and a channel's pins this computer
/// holds, newest first, the posts that mention the user, and the unread
/// digest.
fn cached_listing(conn: &Db, listing: crate::Listing) -> Result<ChangeSet, StoreError> {
    let mut found = match &listing {
        crate::Listing::Saved => {
            let ids = saved_post_ids(conn)?;
            let id_refs: Vec<&str> = ids.iter().map(String::as_str).collect();
            posts::posts_by_ids(conn, &id_refs)?
                .into_iter()
                .filter(|post| post.delete_at == 0)
                .collect()
        }
        crate::Listing::Pinned { channel_id } => posts::pinned(conn, channel_id)?,
        crate::Listing::Mentions { team_id, terms } => {
            let terms: Vec<&str> = terms.split_whitespace().collect();
            posts::mentioning(conn, team_id, &terms, CACHED_MENTIONS)?
        }
        crate::Listing::Unreads {
            channel_ids,
            collapsed_threads,
        } => {
            let posts = cached_unreads(conn, channel_ids, *collapsed_threads)?;
            return Ok(ChangeSet::Listing {
                listing,
                posts: Arc::from(posts),
            });
        }
        crate::Listing::EditHistory { .. } => {
            return Ok(ChangeSet::Failed(CommandError::Offline {
                action: "load edit history",
            }));
        }
    };
    found.sort_by(|a, b| (b.create_at, &b.id).cmp(&(a.create_at, &a.id)));
    posts::with_followed_threads(conn, &mut found)?;
    Ok(ChangeSet::Listing {
        listing,
        posts: Arc::from(found),
    })
}

/// A message search answered from the cache: every word (as the start of
/// a word) and "quoted phrase" must be in the post, `-word`
/// must not be, `from:` and `in:` narrow it to a person or a channel, and
/// `-from:` and `-in:` leave one out. Dates are left to the server.
fn cached_search(
    conn: &Db,
    team_id: Option<&str>,
    terms: String,
    page: u32,
) -> Result<ChangeSet, StoreError> {
    let mut words = Vec::new();
    let mut without = Vec::new();
    let mut from = None;
    let mut channel = None;
    let mut not_from = Vec::new();
    let mut not_in = Vec::new();
    let mut rest = terms.as_str();
    while let Some(start) = rest.find(|c: char| !c.is_whitespace()) {
        rest = &rest[start..];
        let (token, quoted) = if let Some(open) = rest.strip_prefix('"') {
            let end = open.find('"').unwrap_or(open.len());
            let token = &open[..end];
            rest = open.get(end + 1..).unwrap_or("");
            (token, true)
        } else {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let token = &rest[..end];
            rest = &rest[end..];
            (token, false)
        };
        let token = token.to_lowercase();
        if quoted {
            words.push(token);
        } else if let Some(name) = token.strip_prefix("-from:") {
            if let Some(user) = sidebar::user_by_username(conn, name.trim_start_matches('@'))? {
                not_from.push(user.id);
            }
        } else if let Some(name) = token.strip_prefix("-in:") {
            if let Some(team_id) = team_id
                && let Some(found) =
                    sidebar::channel_by_name(conn, team_id, name.trim_start_matches('~'))?
            {
                not_in.push(found.id);
            }
        } else if let Some(name) = token.strip_prefix("from:") {
            from = Some(
                sidebar::user_by_username(conn, name.trim_start_matches('@'))?
                    .map(|user| user.id)
                    .unwrap_or_default(),
            );
        } else if let Some(name) = token.strip_prefix("in:") {
            let name = name.trim_start_matches('~');
            let found = match team_id {
                Some(team_id) => sidebar::channel_by_name(conn, team_id, name)?,
                None => None,
            };
            channel = Some(found.map(|channel| channel.id).unwrap_or_default());
        } else if ["on:", "before:", "after:"]
            .iter()
            .any(|key| token.starts_with(key))
        {
            continue;
        } else if let Some(word) = token.strip_prefix('-').filter(|word| !word.is_empty()) {
            without.push(word.to_owned());
        } else if !token.is_empty() {
            words.push(token);
        }
    }
    // A word matches the start of a word, so "screenshot" finds
    // "screenshots" as the server's stemming does; a phrase matches as is.
    let holds = |text: &str, word: &str| {
        if word.contains(' ') {
            return text.contains(word);
        }
        let prefix = word.trim_end_matches('*');
        !prefix.is_empty()
            && text.match_indices(prefix).any(|(at, _)| {
                !text[..at]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_')
            })
    };
    let searched = !words.is_empty() || from.is_some() || channel.is_some();
    let per_page = SEARCH_PAGE as usize;
    let mut found = if searched {
        let matches = |channel_id: &str, user_id: &str, message: &str| {
            if from.as_deref().is_some_and(|id| user_id != id)
                || channel.as_deref().is_some_and(|id| channel_id != id)
                || not_from.iter().any(|id| id == user_id)
                || not_in.iter().any(|id| id == channel_id)
            {
                return false;
            }
            let text = message.to_lowercase();
            words.iter().all(|word| holds(&text, word))
                && !without.iter().any(|word| holds(&text, word))
        };
        posts::find(conn, team_id, page as usize * per_page, per_page, matches)?
    } else {
        Vec::new()
    };
    posts::with_followed_threads(conn, &mut found)?;
    Ok(ChangeSet::Search {
        terms,
        page,
        more: found.len() == per_page,
        posts: Arc::from(found),
        files: Arc::default(),
        archived: Arc::default(),
    })
}

/// How many recent mentions the cache lists, as a page of the server's
/// search would.
const CACHED_MENTIONS: usize = 60;

/// The unread digest from the cache: channel by channel, in the digest's
/// order, the first few posts after the user last viewed each one, oldest
/// first, as [`crate::commands`] asks the server for them.
fn cached_unreads(
    conn: &Db,
    channel_ids: &[String],
    collapsed_threads: bool,
) -> Result<Vec<matty_api::models::Post>, StoreError> {
    let Some(user_id) = posts::cursor(conn, ME_KEY)? else {
        return Ok(Vec::new());
    };
    let mut found = Vec::new();
    for channel_id in channel_ids.iter().take(crate::commands::DIGEST_CHANNELS) {
        let Some(member) = sidebar::channel_member(conn, channel_id, &user_id)? else {
            continue;
        };
        let unread = posts::posts_window(
            conn,
            channel_id,
            posts::Window::After(member.last_viewed_at),
            crate::commands::DIGEST_POSTS as usize,
            collapsed_threads,
        )?;
        found.extend(unread.into_iter().filter(|post| post.delete_at == 0));
    }
    Ok(found)
}

/// The preference category Mattermost keeps saved ("flagged") posts in.
pub(crate) const SAVED_CATEGORY: &str = "flagged_post";

/// The posts the user saved, as the cache knows them.
fn saved_post_ids(conn: &Db) -> Result<Vec<String>, StoreError> {
    let mut statement =
        conn.prepare_cached("SELECT name FROM preferences WHERE category = ?1 AND value = 'true'")?;
    let ids = statement
        .query_map([SAVED_CATEGORY], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

fn all_preferences(conn: &Db) -> Result<Vec<Preference>, StoreError> {
    let mut statement = conn.prepare_cached("SELECT category, name, value FROM preferences")?;
    let preferences = statement
        .query_map([], |row| {
            Ok(Preference {
                category: row.get(0)?,
                name: row.get(1)?,
                value: row.get(2)?,
                ..Preference::default()
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(preferences)
}

/// Shows or hides the user's reaction in the store.
fn react_locally(
    conn: &Db,
    reaction: &Reaction,
    add: bool,
    dirty: &mut Dirty,
) -> Result<(), StoreError> {
    let Some(post) = posts::post(conn, &reaction.post_id)? else {
        return Ok(());
    };
    if add {
        posts::add_reaction(conn, reaction)?;
    } else {
        posts::remove_reaction(conn, reaction)?;
    }
    events::touch_posts(&post, dirty);
    Ok(())
}

/// The channel-wide mentions in the user's muted channels; none when the
/// user or the store cannot say.
fn split_muted(
    conn: &Db,
    user_id: &str,
    mode: UnreadMode,
    fetched: &std::collections::HashMap<String, Vec<matty_api::models::Post>>,
) -> muted::Split {
    let me = match sidebar::users(conn, &[user_id.to_owned()]) {
        Ok(mut users) if !users.is_empty() => users.swap_remove(0),
        Ok(_) => return muted::Split::default(),
        Err(error) => {
            tracing::error!(%error, "could not read the user");
            return muted::Split::default();
        }
    };
    muted::split(conn, &me, mode, fetched).unwrap_or_else(|error| {
        tracing::error!(%error, "could not read muted channels' mentions");
        muted::Split::default()
    })
}

pub(crate) fn cached_crt(conn: &Db) -> Result<bool, StoreError> {
    Ok(posts::cursor(conn, CRT_KEY)?.as_deref() == Some("1"))
}

/// Where marking a cached reply unread leaves its thread: the team to send
/// it under, the root, the time it is read up to, and how many replies that
/// leaves unread. `None` for a root post or one not cached.
fn reply_unread_point(
    conn: &Db,
    post_id: &str,
) -> Result<Option<(String, String, i64, i64)>, StoreError> {
    let Some(post) = posts::post(conn, post_id)? else {
        return Ok(None);
    };
    if post.root_id.is_empty() {
        return Ok(None);
    }
    let team_id = sidebar::channel(conn, &post.channel_id)?
        .map(|channel| channel.team_id)
        .filter(|team_id| !team_id.is_empty());
    // Direct and group messages belong to no team; the server takes any of
    // the user's for their threads.
    let Some(team_id) = team_id.or(cached_team_ids(conn)?.into_iter().next()) else {
        return Ok(None);
    };
    let unread = posts::thread(conn, &post.root_id)?
        .iter()
        .filter(|reply| !reply.root_id.is_empty() && reply.create_at >= post.create_at)
        .count() as i64;
    Ok(Some((team_id, post.root_id, post.create_at - 1, unread)))
}

fn cached_team_ids(conn: &Db) -> Result<Vec<String>, StoreError> {
    let mut statement = conn.prepare_cached("SELECT id FROM teams WHERE delete_at = 0")?;
    let ids = statement
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

fn newest_posts(conn: &Db) -> Result<std::collections::HashMap<String, i64>, StoreError> {
    let mut statement = conn.prepare_cached("SELECT id, last_post_at FROM channels")?;
    let newest = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(newest)
}

/// Whether threads are collapsed for this user: the server's mode, then the
/// user's `display_settings/collapsed_reply_threads` where the server lets
/// them choose.
pub(crate) fn collapsed_threads(mode: CollapsedThreads, preferences: &[Preference]) -> bool {
    let chosen = preferences
        .iter()
        .find(|p| p.category == "display_settings" && p.name == "collapsed_reply_threads")
        .map(|p| p.value == "on");
    match mode {
        CollapsedThreads::Disabled => false,
        CollapsedThreads::AlwaysOn => true,
        CollapsedThreads::DefaultOn => chosen.unwrap_or(true),
        CollapsedThreads::DefaultOff => chosen.unwrap_or(false),
    }
}

/// What the cache already knows about a link's target; `None` sends the
/// question to the server.
fn cached_link(db: &Db, query: &crate::LinkQuery) -> Result<Option<crate::LinkAnswer>, StoreError> {
    use crate::{LinkAnswer, LinkQuery};
    Ok(match query {
        LinkQuery::Post { post_id } => match posts::post(db, post_id)? {
            Some(post) => sidebar::channel(db, &post.channel_id)?
                .map(|channel| LinkAnswer::Channel(Arc::new(channel))),
            None => None,
        },
        LinkQuery::Channel { team_id, name } => sidebar::channel_by_name(db, team_id, name)?
            .map(|channel| LinkAnswer::Channel(Arc::new(channel))),
        LinkQuery::User { username } => {
            sidebar::user_by_username(db, username)?.map(|user| LinkAnswer::User(Arc::new(user)))
        }
    })
}

/// Whether link previews show: the server's `EnableLinkPreviews`, then the
/// user's `display_settings/link_previews`, on unless set to "false".
/// The categories of account preferences Preferences mirrors (#156, #157),
/// the user's Mattermost themes (#214), and the sidebar's settings, such
/// as how many direct messages to show (#619), when timed mutes end, who
/// gets through Do not disturb, and saved replies.
/// How often statuses are asked for again: the official web app's
/// `STATUS_INTERVAL`.
const STATUS_POLL: std::time::Duration = std::time::Duration::from_secs(60);

const ACCOUNT_CATEGORIES: [&str; 25] = [
    "display_settings",
    "notifications",
    "advanced_settings",
    "theme",
    "sidebar_settings",
    "matty_mute_until",
    "matty_dnd_allow",
    "matty_saved_replies",
    "matty_notify_online",
    "matty_hidden_users",
    "matty_muted_words",
    "matty_user_notes",
    "matty_channel_notes",
    "matty_vip",
    "matty_saved_done",
    "matty_saved_notes",
    "matty_channel_aliases",
    "matty_channel_tags",
    "matty_mention_done",
    "matty_thread_snooze",
    "matty_thread_pin",
    "matty_hidden_channels",
    "matty_channel_links",
    "matty_saved_due",
    "matty_mention_snooze",
];

/// The user's display and advanced settings and themes, for
/// [`ChangeSet::AccountPreferences`].
pub(crate) fn account_preferences(preferences: &[Preference]) -> Arc<[Preference]> {
    preferences
        .iter()
        .filter(|p| ACCOUNT_CATEGORIES.contains(&p.category.as_str()))
        .cloned()
        .collect()
}

/// GIPHY's API, or the stand-in `MATTY_GIPHY_API` names (for screenshots
/// and tests without GIPHY).
fn giphy_api() -> String {
    #[cfg(not(target_family = "wasm"))]
    if let Ok(api) = std::env::var("MATTY_GIPHY_API")
        && !api.is_empty()
    {
        return api;
    }
    matty_api::giphy::GIPHY_API.to_string()
}

pub(crate) fn link_previews(enabled: bool, preferences: &[Preference]) -> bool {
    enabled
        && !preferences.iter().any(|p| {
            p.category == "display_settings" && p.name == "link_previews" && p.value == "false"
        })
}

/// The media cache key for one of a file's images.
fn image_key(file_id: &str, size: ImageSize) -> String {
    use matty_store::media::{FileVariant, file_key};
    file_key(
        file_id,
        match size {
            ImageSize::Thumbnail => FileVariant::Thumb,
            ImageSize::Preview => FileVariant::Preview,
            ImageSize::Original => FileVariant::Full,
        },
    )
}

/// Posts per page of history (PLAN §4.2).
const HISTORY_PAGE: u32 = 60;

/// The most posts an open channel's snapshot holds, about ten pages around
/// the reader (#786): enough to scroll through, few enough that a long
/// read back through history does not pile up in memory.
const LOADED_POSTS: usize = 10 * HISTORY_PAGE as usize;

/// Posts an older page adds from the store when there is no server (the
/// web demo).
const OFFLINE_PAGE: usize = HISTORY_PAGE as usize;

/// Replies per page of a long thread (#122).
const THREAD_PAGE: u32 = 50;

/// Followed threads per page of the Threads list (#122).
const THREADS_PAGE: u32 = 25;

/// How far back an open thread's replies are loaded.
#[derive(Debug, Default)]
struct ThreadPages {
    /// The oldest reply fetched, by creation time then id; while older
    /// replies remain, the snapshot leaves out cached ones before it.
    floor: Option<(i64, String)>,
    /// Every reply back to the root is loaded.
    at_start: bool,
    /// An older page is on its way.
    loading: bool,
    /// The last older page failed.
    failed: bool,
    /// The server has no root (404), as after a data retention policy
    /// removed it: the thread shows a stand-in root and takes no replies.
    root_gone: bool,
}

/// Stands in for a thread root the server no longer has, in `reply`'s
/// channel, as the web app's fake deleted parent does.
fn gone_root(root_id: &str, reply: Option<&matty_api::models::Post>) -> matty_api::models::Post {
    matty_api::models::Post {
        id: root_id.to_owned(),
        channel_id: reply
            .map(|reply| reply.channel_id.clone())
            .unwrap_or_default(),
        create_at: reply.map_or_else(posts::now_ms, |reply| reply.create_at),
        kind: matty_api::models::Post::ROOT_GONE.to_owned(),
        ..matty_api::models::Post::default()
    }
}

/// How far a team's Threads list is loaded.
#[derive(Debug, Default)]
struct ListPages {
    /// Threads listed beyond [`THREAD_LIST`], one page at a time.
    extra: usize,
    /// The server's count of the team's followed threads, once asked.
    total: Option<i64>,
    /// A page came back short: there are no more.
    complete: bool,
    /// A page is on its way.
    loading: bool,
    /// The last page failed.
    failed: bool,
}

/// How far back an open channel's snapshot reaches.
///
/// The snapshot never holds more than [`LOADED_POSTS`] posts (#786): a page
/// that takes it past that drops as many from the far end, which stay
/// stored, and paging back that way reads them from the store again before
/// asking the server.
#[derive(Debug, Default)]
struct History {
    /// Posts beyond [`POSTS_WINDOW`].
    extra: usize,
    /// A stretch away from the newest posts, from and to these creation
    /// times, which replaces the latest posts until it reaches them.
    anchor: Option<(i64, i64)>,
    /// A page is on its way.
    loading: bool,
    /// The channel's first post is loaded.
    at_start: bool,
    /// Posts dropped from the top: the store holds every post from this
    /// creation time up to the snapshot's first, and whether the channel's
    /// first post is among them.
    stored_older: Option<(i64, bool)>,
    /// Posts dropped from the bottom: the store holds every post after the
    /// snapshot's last up to this creation time, or to the newest post
    /// (`Some(None)`).
    stored_newer: Option<Option<i64>>,
}

impl History {
    fn change(&self, channel_id: &str, failed: bool) -> ChangeSet {
        ChangeSet::History {
            channel_id: channel_id.to_owned(),
            at_start: self.at_start,
            at_end: self.anchor.is_none(),
            failed,
        }
    }
}

/// Drops the posts past [`LOADED_POSTS`] from `timestamps`, the sorted
/// creation times of the snapshot `history` describes, at the end away from
/// where it grew.
fn trim_timestamps(history: &mut History, timestamps: &[i64], grew_older: bool) {
    if timestamps.len() <= LOADED_POSTS {
        return;
    }
    if grew_older {
        let from = timestamps[0];
        let to = timestamps[LOADED_POSTS - 1];
        // The store keeps what the old window reached: the newest post, or
        // the end of a stretch away from it.
        let reached = history.anchor.map(|(_, to)| to);
        history.stored_newer = Some(history.stored_newer.unwrap_or(reached));
        history.anchor = Some((from, to));
    } else {
        let cut = timestamps.len() - LOADED_POSTS;
        history.stored_older = Some(
            history
                .stored_older
                .unwrap_or((timestamps[0], history.at_start)),
        );
        history.at_start = false;
        match history.anchor.as_mut() {
            Some((from, _)) => *from = timestamps[cut],
            None => history.extra = LOADED_POSTS - POSTS_WINDOW,
        }
    }
}

/// The page asked for from the posts [`trim`] dropped, when the store
/// still has them: `Some(true)` when it reached the newest post,
/// `Some(false)` for any other page served, `None` when the server must
/// answer.
fn stored_page(
    conn: &rusqlite::Connection,
    channel_id: &str,
    history: &mut History,
    window: &[matty_api::models::Post],
    older: bool,
    roots_only: bool,
) -> Result<Option<bool>, StoreError> {
    let page = HISTORY_PAGE as usize;
    if older {
        let (Some((limit, start)), Some(first)) = (history.stored_older, window.first()) else {
            return Ok(None);
        };
        let mut posts = posts::posts_window(
            conn,
            channel_id,
            Window::Before(first.create_at),
            page,
            roots_only,
        )?;
        posts.retain(|post| post.create_at >= limit);
        if posts.len() < page {
            history.stored_older = None;
            history.at_start = start;
        }
        if posts.is_empty() {
            return Ok(start.then_some(false));
        }
        match history.anchor.as_mut() {
            Some((from, _)) => *from = posts.iter().map(|p| p.create_at).fold(*from, i64::min),
            None => history.extra += posts.len(),
        }
        Ok(Some(false))
    } else {
        let (Some(limit), Some(last), Some((_, to))) =
            (history.stored_newer, window.last(), history.anchor.as_mut())
        else {
            history.stored_newer = None;
            return Ok(None);
        };
        let mut posts = posts::posts_window(
            conn,
            channel_id,
            Window::After(last.create_at),
            page,
            roots_only,
        )?;
        if let Some(limit) = limit {
            posts.retain(|post| post.create_at <= limit);
        }
        *to = posts.iter().map(|p| p.create_at).fold(*to, i64::max);
        let end = posts.len() < page;
        if end {
            history.stored_newer = None;
        }
        Ok(match (end, limit) {
            // The rest of the stored stretch is on the server.
            (true, Some(_)) if posts.is_empty() => None,
            (true, Some(_)) => Some(false),
            (true, None) => Some(true),
            (false, _) => Some(false),
        })
    }
}

/// Leaving a history window before it reached the newest post: what it
/// loaded stays stored but out of the latest snapshot, which would
/// otherwise show it above a gap.
fn give_up(
    floors: &mut std::collections::HashMap<String, i64>,
    channel_id: &str,
    history: &History,
) {
    if let Some((_, to)) = history.anchor {
        let floor = floors.entry(channel_id.to_owned()).or_insert(to);
        *floor = (*floor).max(to);
    }
}

/// Which page of history to fetch.
#[derive(Debug)]
enum Page {
    Older,
    Newer,
    Around(String),
}

/// An open channel's posts snapshot: its history window, or else the
/// latest posts reaching back as far as history has loaded, newer than
/// `floor` (see `Engine::floors`).
fn snapshot(
    conn: &rusqlite::Connection,
    channel_id: &str,
    history: Option<&History>,
    floor: Option<i64>,
    roots_only: bool,
) -> Result<Vec<matty_api::models::Post>, StoreError> {
    match history.and_then(|h| h.anchor) {
        Some((from, to)) => posts::posts_window(
            conn,
            channel_id,
            Window::Between(from, to),
            usize::MAX,
            roots_only,
        ),
        None => {
            let mut posts = posts::posts_window(
                conn,
                channel_id,
                Window::Latest,
                POSTS_WINDOW + history.map_or(0, |h| h.extra),
                roots_only,
            )?;
            if let Some(floor) = floor {
                posts.retain(|post| post.create_at > floor);
            }
            Ok(posts)
        }
    }
}

/// Saves `category` back to the server as the user's (`me`).
/// Swaps `id` with its neighbor above (`up`) or below; false when it is
/// missing or already at that end.
fn step(ids: &mut [String], id: &str, up: bool) -> bool {
    let Some(at) = ids.iter().position(|other| other == id) else {
        return false;
    };
    let to = if up { at.checked_sub(1) } else { Some(at + 1) };
    match to {
        Some(to) if to < ids.len() => {
            ids.swap(at, to);
            true
        }
        _ => false,
    }
}

/// Puts `id` at `index` in `ids` (clamped to the end), taking it out of
/// wherever it was; false when it is already there.
fn place(ids: &mut Vec<String>, id: String, index: usize) -> bool {
    let before = ids.clone();
    ids.retain(|other| *other != id);
    let index = index.min(ids.len());
    ids.insert(index, id);
    *ids != before
}

fn category_write(me: Option<&str>, mut category: matty_api::models::SidebarCategory) -> Write {
    category.user_id = me.unwrap_or_default().to_owned();
    Write::UpdateCategory {
        team_id: category.team_id.clone(),
        category: Box::new(category),
    }
}

/// The cached roots of the replies in `window` that it does not hold.
fn reply_roots(
    conn: &rusqlite::Connection,
    window: &[matty_api::models::Post],
) -> Result<Vec<matty_api::models::Post>, StoreError> {
    let shown: BTreeSet<&str> = window.iter().map(|post| post.id.as_str()).collect();
    let missing: Vec<&str> = window
        .iter()
        .map(|post| post.root_id.as_str())
        .filter(|root| !root.is_empty() && !shown.contains(root))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    posts::posts_by_ids(conn, &missing)
}

/// Whether the send is on its way to the server now, given each channel's
/// send in flight.
fn in_flight(sending: &std::collections::HashMap<String, String>, pending_post_id: &str) -> bool {
    sending.values().any(|id| id == pending_post_id)
}

/// Tells the app which posts wait on a held delete (#1542).
pub(crate) fn publish_held_deletes(conn: &Db, dirty: &mut Dirty) -> Result<(), StoreError> {
    let held: Vec<String> = queue::held_deletes(conn)?
        .into_iter()
        .map(|(post_id, _)| post_id)
        .collect();
    dirty.direct.push(ChangeSet::Deleting(Arc::from(held)));
    Ok(())
}

/// Every stored draft as a [`ChangeSet::Draft`], so a subscriber restores
/// the composers and marks the sidebar before the server answers.
fn publish_drafts(conn: &Db, dirty: &mut Dirty) -> Result<(), StoreError> {
    for draft in posts::drafts(conn)? {
        dirty.direct.push(ChangeSet::Draft {
            channel_id: draft.channel_id.clone(),
            root_id: draft.root_id.clone(),
            draft: Some(Arc::new(draft)),
            saved_here: false,
        });
    }
    Ok(())
}

/// How many posts a sidebar peek shows ([`Command::Peek`]).
const PEEK_POSTS: usize = 3;

/// A channel's newest posts for a peek, oldest first; under Collapsed
/// Reply Threads only roots, as the channel shows them.
fn peek_posts(conn: &Db, channel_id: &str) -> Result<Vec<matty_api::models::Post>, StoreError> {
    let roots_only = cached_crt(conn)?;
    posts::posts_window(conn, channel_id, Window::Latest, PEEK_POSTS, roots_only)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The other client reads a channel while a team load or channel fetch
    /// sent earlier (every reconnect's resync, a channel the cache lacked)
    /// is in flight: its membership, from before the read, lands after
    /// `multiple_channels_viewed` and brings the mention back. Failing: the
    /// older membership wins, and the dock shows (1) until the channel
    /// next changes.
    /// A muted channel's unread posts, fetched to count its mentions, can
    /// come back after the WebSocket edited or deleted one of them. They
    /// are only counted from: the store keeps the edit and the delete, and
    /// the channel's sync cursor stays where the transcript left it.
    #[tokio::test]
    async fn a_late_muted_fetch_cannot_restore_an_edited_or_deleted_post() {
        use matty_api::models::{Channel, ChannelMember, Post, PostList, User};

        let mut engine = Engine::new(Store::open_in_memory().unwrap());
        engine.me = Some("me".into());
        let conn = engine.store.conn();
        posts::set_cursor(conn, ME_KEY, "me").unwrap();
        let me = User {
            id: "me".into(),
            username: "arya".into(),
            notify_props: std::collections::HashMap::from([(
                "channel".to_owned(),
                "true".to_owned(),
            )]),
            ..User::default()
        };
        sidebar::upsert_users(conn, &[me]).unwrap();
        let channel = Channel {
            id: "c1".into(),
            team_id: "t1".into(),
            kind: "O".into(),
            total_msg_count: 4,
            total_msg_count_root: 4,
            ..Channel::default()
        };
        sidebar::upsert_channels(conn, std::slice::from_ref(&channel)).unwrap();
        let muted = ChannelMember {
            channel_id: "c1".into(),
            user_id: "me".into(),
            last_viewed_at: 50,
            msg_count: 2,
            msg_count_root: 2,
            mention_count: 2,
            mention_count_root: 2,
            notify_props: std::collections::HashMap::from([
                ("mark_unread".to_owned(), "mention".to_owned()),
                ("ignore_channel_mentions".to_owned(), "off".to_owned()),
            ]),
            ..ChannelMember::default()
        };
        sidebar::upsert_channel_members(conn, std::slice::from_ref(&muted)).unwrap();
        let post = |id: &str, message: &str| Post {
            id: id.into(),
            channel_id: "c1".into(),
            user_id: "u2".into(),
            create_at: 100,
            update_at: 100,
            message: message.into(),
            ..Post::default()
        };
        posts::insert_posts(conn, &[post("deleted", "@here gone soon")]).unwrap();

        // While the fetch is out, one post is edited and another deleted.
        let mut edited = post("edited", "fixed, no mention");
        edited.edit_at = 120;
        edited.update_at = 120;
        let mut deleted = post("deleted", "");
        deleted.delete_at = 130;
        let events = [
            WsEvent::PostEdited(Box::new(edited)),
            WsEvent::PostDeleted(Box::new(deleted)),
        ];
        engine
            .apply(
                events
                    .into_iter()
                    .map(|event| Message::Command(Command::Event(Box::new(event)))),
                &mut Dirty::default(),
            )
            .unwrap();
        let cursor = posts::cursor(engine.store.conn(), &posts::channel_since_key("c1")).unwrap();

        // Then the fetch answers, from before both.
        let stale = [
            post("edited", "@here old text"),
            post("deleted", "@here gone soon"),
        ];
        engine
            .write_loaded(
                Loaded::UnreadPosts {
                    channel_id: "c1".into(),
                    posts: PostList {
                        order: stale.iter().map(|p| p.id.clone()).collect(),
                        posts: stale.into_iter().map(|p| (p.id.clone(), p)).collect(),
                        ..PostList::default()
                    },
                },
                &mut Dirty::default(),
            )
            .unwrap();
        let conn = engine.store.conn();
        let stored = |id: &str| posts::post(conn, id).unwrap().unwrap();
        assert_eq!(stored("edited").message, "fixed, no mention");
        assert_ne!(stored("deleted").delete_at, 0, "still deleted");
        assert_eq!(
            posts::cursor(conn, &posts::channel_since_key("c1")).unwrap(),
            cursor
        );
        // Counting goes by the store's copies: neither still says @here.
        let split = split_muted(conn, "me", UnreadMode::AllPosts, &engine.muted_posts);
        assert_eq!(split.wide_in("c1"), 0);
    }

    #[tokio::test]
    async fn an_older_membership_cannot_undo_a_read_made_elsewhere() {
        use matty_api::models::{Channel, ChannelMember};

        let mut engine = Engine::new(Store::open_in_memory().unwrap());
        engine.me = Some("me".into());
        let channel = Channel {
            id: "c1".into(),
            team_id: "t1".into(),
            kind: "O".into(),
            total_msg_count: 3,
            total_msg_count_root: 3,
            ..Channel::default()
        };
        let unread = ChannelMember {
            channel_id: "c1".into(),
            user_id: "me".into(),
            last_viewed_at: 50,
            last_update_at: 50,
            msg_count: 2,
            msg_count_root: 2,
            mention_count: 1,
            mention_count_root: 1,
            ..ChannelMember::default()
        };
        let conn = engine.store.conn();
        sidebar::upsert_channels(conn, std::slice::from_ref(&channel)).unwrap();
        sidebar::upsert_channel_members(conn, std::slice::from_ref(&unread)).unwrap();

        let viewed = WsEvent::MultipleChannelsViewed {
            channel_times: std::collections::HashMap::from([("c1".to_owned(), 100)]),
        };
        engine
            .apply(
                std::iter::once(Message::Command(Command::Event(Box::new(viewed)))),
                &mut Dirty::default(),
            )
            .unwrap();
        let read = sidebar::channel_member(engine.store.conn(), "c1", "me")
            .unwrap()
            .unwrap();
        assert_eq!(read.mention_count_root, 0);

        engine
            .write_loaded(
                Loaded::Channel {
                    channel: Box::new(channel),
                    member: Some(Box::new(unread)),
                },
                &mut Dirty::default(),
            )
            .unwrap();
        let member = sidebar::channel_member(engine.store.conn(), "c1", "me")
            .unwrap()
            .unwrap();
        assert_eq!(
            (member.mention_count_root, member.msg_count_root),
            (0, 3),
            "the read at 100 stands"
        );
    }

    #[tokio::test]
    async fn a_failed_outbox_write_cannot_hide_a_reconnected_socket() {
        use ConnectionState::{Connected, Reconnecting};

        let mut engine = Engine::new(Store::open_in_memory().unwrap());
        let client = Client::new("http://localhost:8065").unwrap();
        let connect = Message::Command(Command::Connect { client });
        engine
            .apply(std::iter::once(connect), &mut Dirty::default())
            .unwrap();

        // Drive the socket signals directly, without yielding to the network.
        let socket = |state| Loaded::Ws(WsSignal::State(state));
        let connected = Connected {
            connection_id: "session".into(),
        };
        let lost = Reconnecting {
            attempt: 1,
            reason: "network changed".into(),
        };
        let mut dirty = Dirty::default();
        engine.write_all(
            [socket(connected.clone()), socket(lost)].into_iter(),
            &mut dirty,
        );

        // An offline send cannot record its next attempt in a read-only cache.
        let db = engine.store.conn();
        let send = Outgoing {
            channel_id: "town".into(),
            pending_post_id: "me:1".into(),
            ..Outgoing::default()
        };
        queue::push(db, &send).unwrap();
        db.pragma_update(None, "query_only", true).unwrap();
        assert!(engine.write_loaded(socket(connected), &mut dirty).is_err());

        let states: Vec<_> = dirty
            .direct
            .iter()
            .filter_map(|change| match change {
                ChangeSet::Connection(Connection::Socket(state)) => Some(state),
                _ => None,
            })
            .collect();
        assert!(
            matches!(
                states.as_slice(),
                [Connected { .. }, Reconnecting { .. }, Connected { .. }]
            ),
            "{states:?}"
        );
    }

    #[tokio::test]
    async fn writes_name_the_socket_they_go_with() {
        let mut engine = Engine::new(Store::open_in_memory().unwrap());
        let client = Client::new("http://localhost:8065").unwrap();
        let connect = Message::Command(Command::Connect { client });
        engine
            .apply(std::iter::once(connect), &mut Dirty::default())
            .unwrap();
        let connected = |id: &str| {
            Loaded::Ws(WsSignal::State(ConnectionState::Connected {
                connection_id: id.into(),
            }))
        };
        let named = |engine: &Engine| {
            engine
                .session
                .as_ref()
                .and_then(|session| session.client.connection_id().map(str::to_owned))
        };
        assert_eq!(named(&engine), None);
        let mut dirty = Dirty::default();
        engine.write_all(std::iter::once(connected("first")), &mut dirty);
        assert_eq!(named(&engine).as_deref(), Some("first"));
        // A reconnect the server couldn't resume comes with a new id.
        engine.write_all(std::iter::once(connected("second")), &mut dirty);
        assert_eq!(named(&engine).as_deref(), Some("second"));
    }

    /// An engine whose socket is up, with sends "me:1" and "me:2" queued in
    /// one channel and the first on its way.
    fn sending() -> Engine {
        let mut engine = Engine::new(Store::open_in_memory().unwrap());
        let client = Client::new("http://localhost:8065").unwrap();
        let connect = Message::Command(Command::Connect { client });
        engine
            .apply(std::iter::once(connect), &mut Dirty::default())
            .unwrap();
        for (at, id) in [(1, "me:1"), (2, "me:2")] {
            let send = Outgoing {
                channel_id: "town".into(),
                pending_post_id: id.into(),
                created_at: at,
                ..Outgoing::default()
            };
            queue::push(engine.store.conn(), &send).unwrap();
        }
        let connected = ConnectionState::Connected {
            connection_id: "session".into(),
        };
        let connected = Loaded::Ws(WsSignal::State(connected));
        engine
            .write_loaded(connected, &mut Dirty::default())
            .unwrap();
        assert_eq!(engine.sending["town"], "me:1");
        engine
    }

    /// The send on its way fails: `fault` as a 5xx, else as a network error.
    fn fail_send(engine: &mut Engine, fault: bool) {
        let failed = Loaded::SendFailed {
            pending_post_id: engine.sending["town"].clone(),
            error: "failed".into(),
            transient: true,
            server_fault: fault,
        };
        engine.write_loaded(failed, &mut Dirty::default()).unwrap();
    }

    /// The pause after a failed try is over.
    fn try_again(engine: &mut Engine) {
        let drain = Loaded::Drain {
            channel_id: "town".into(),
        };
        engine.write_loaded(drain, &mut Dirty::default()).unwrap();
    }

    fn last_error(engine: &Engine, id: &str) -> Option<String> {
        let send = queue::get(engine.store.conn(), id).unwrap();
        send.and_then(|send| send.last_error)
    }

    #[tokio::test]
    async fn a_post_the_server_keeps_failing_lets_the_next_one_go() {
        let mut engine = sending();
        // A network error between them starts the count over.
        fail_send(&mut engine, true);
        try_again(&mut engine);
        fail_send(&mut engine, false);
        // Tries that each new message brings on don't use up the time.
        for _ in 0..outbox::SERVER_FAULT_TRIES {
            try_again(&mut engine);
            fail_send(&mut engine, true);
            assert_eq!(last_error(&engine, "me:1"), None);
        }
        engine.server_faults.get_mut("me:1").unwrap().1 -= outbox::SERVER_FAULT_FOR;
        try_again(&mut engine);
        fail_send(&mut engine, true);
        assert_eq!(last_error(&engine, "me:1").as_deref(), Some("failed"));
        assert_eq!(engine.sending["town"], "me:2");
    }

    #[tokio::test]
    async fn network_errors_and_faults_without_a_socket_never_give_up() {
        let mut engine = sending();
        for _ in 0..10 {
            fail_send(&mut engine, false);
            try_again(&mut engine);
        }
        let lost = ConnectionState::Reconnecting {
            attempt: 1,
            reason: "restart".into(),
        };
        engine
            .write_loaded(Loaded::Ws(WsSignal::State(lost)), &mut Dirty::default())
            .unwrap();
        for _ in 0..10 {
            engine.sending.insert("town".into(), "me:1".into());
            fail_send(&mut engine, true);
        }
        assert_eq!(last_error(&engine, "me:1"), None);
    }

    #[tokio::test]
    async fn a_confirmation_that_cannot_be_stored_frees_the_queue() {
        let mut engine = sending();
        let db = engine.store.conn();
        db.pragma_update(None, "query_only", true).unwrap();
        let sent = || Loaded::Sent {
            pending_post_id: "me:1".into(),
            post: Box::new(matty_api::models::Post {
                id: "p1".into(),
                channel_id: "town".into(),
                pending_post_id: "me:1".into(),
                ..Default::default()
            }),
        };
        let mut dirty = Dirty::default();
        assert!(engine.write_loaded(sent(), &mut dirty).is_err());
        assert!(engine.sending.is_empty());
        // The store works again: the channel goes on.
        let db = engine.store.conn();
        db.pragma_update(None, "query_only", false).unwrap();
        try_again(&mut engine);
        assert_eq!(engine.sending["town"], "me:1");
    }

    /// The account loads again when its wait ends, when the socket
    /// connects, or on Retry now, and only ever once at a time.
    #[tokio::test]
    async fn a_failed_load_goes_again_once() {
        let waiting = |engine: &Engine| engine.session.as_ref().unwrap().load_waiting;
        let task = |engine: &Engine| engine.session.as_ref().unwrap().load.id();
        let mut engine = Engine::new(Store::open_in_memory().unwrap());
        let client = Client::new("http://localhost:8065").unwrap();
        let connect = Message::Command(Command::Connect { client });
        let mut dirty = Dirty::default();
        engine.apply(std::iter::once(connect), &mut dirty).unwrap();
        let connected = || {
            Loaded::Ws(WsSignal::State(ConnectionState::Connected {
                connection_id: "session".into(),
            }))
        };
        // The first load is still running: connecting starts no other.
        let first = task(&engine);
        engine.write_loaded(connected(), &mut dirty).unwrap();
        assert_eq!(task(&engine), first);

        let failed = || Loaded::Failed("down".into());
        engine.write_loaded(failed(), &mut dirty).unwrap();
        assert!(waiting(&engine));
        engine.write_loaded(connected(), &mut dirty).unwrap();
        let second = task(&engine);
        assert!(!waiting(&engine) && second != first);
        // The wait that the reconnect cut short ends: nothing more starts.
        let due = |failures| Loaded::LoadDue { failures };
        engine.write_loaded(due(1), &mut dirty).unwrap();
        assert_eq!(task(&engine), second);

        engine.write_loaded(failed(), &mut dirty).unwrap();
        engine.write_loaded(due(1), &mut dirty).unwrap();
        assert_eq!(task(&engine), second, "an old wait is not this one's");
        engine.write_loaded(due(2), &mut dirty).unwrap();
        let third = task(&engine);
        assert_ne!(third, second);

        engine.write_loaded(failed(), &mut dirty).unwrap();
        let retry = Message::Command(Command::Reconnect);
        engine.apply(std::iter::once(retry), &mut dirty).unwrap();
        let fourth = task(&engine);
        assert_ne!(fourth, third);
        assert!(!waiting(&engine));
        // A retry that hangs on a dead network does not outlive it.
        engine.write_loaded(connected(), &mut dirty).unwrap();
        assert_ne!(task(&engine), fourth);
    }
}
