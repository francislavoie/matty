//! The loop on the sync thread: apply what arrives to the store in batches,
//! then publish what changed.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use web_time::Instant;

use bytes::Bytes;
use matty_api::capabilities::CollapsedThreads;
use matty_api::models::{
    Channel, ChannelStats, Draft, Post, PostChange, Preference, Reaction, SidebarCategory, User,
};
use matty_api::ws::{ConnectionState, WsClient, WsEvent, WsSignal};
use matty_api::{Client, Fetched, PostsQuery, ServerCapabilities, ThreadQuery, ThreadsQuery};
use matty_model::acknowledgements::acknowledged;
use matty_model::search_terms;
use matty_model::sidebar::UnreadMode;
use matty_store::evict::{KEEP_POSTS_PER_CHANNEL, evict_to};
use matty_store::posts::{self, Window};
use matty_store::sidebar;
use matty_store::{Store, StoreError};
use rusqlite::Connection as Db;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::catch_up::CatchUps;
use crate::change::{
    Answered, ChangeSet, CommandError, Connection, DownloadState, ImageSize, POSTS_WINDOW, Picture,
    UploadState,
};
use crate::commands::{self, Write};
use crate::events::{self, Fetch};
use crate::images::ImageQueue;
use crate::load::{self, Loaded};
use crate::outbox;
use crate::presence::StatusBatcher;
use crate::priority::{Scheduled, ScheduledChange};
use crate::request::Request;
use crate::typing::TypingThrottle;
use crate::{Listing, bookmarks, muted, priority};
use matty_store::outbox::{self as queue, Outgoing};

/// Followed threads in a team's Threads list snapshot.
const THREAD_LIST: usize = 200;

/// Most messages applied in one transaction, so a flood still publishes.
const BATCH: usize = 512;

/// How long nothing must happen before SQLite's memory is given back.
const QUIET: Duration = Duration::from_secs(5);
/// How long a send may take before Matty checks that the server answers at all,
/// and how long that answer may take. Slow networks take seconds.
const SLOW_SEND: Duration = Duration::from_secs(4);
const ANSWERS_WITHIN: Duration = Duration::from_secs(6);
/// The same while a channel loads, which holds up the answer on a slow network.
const ANSWERS_WHILE_LOADING: Duration = Duration::from_secs(10);
/// How long an upload may stand still before the same check. Longer, as the
/// system takes much of a file before the network does.
const STILL_FOR: Duration = Duration::from_secs(10);
/// The same once the whole file was handed to the connection. A slow line is
/// still sending what the system took, and the server may be making previews,
/// so a reconnect in that time must not fail a file that is getting there.
const STILL_FOR_SENT: Duration = Duration::from_secs(60);
/// How long commands wait when the database could not take them.
const STORE_AGAIN: Duration = Duration::from_secs(1);
/// How long after lost events caused a full sync more of them cause another.
const EVENTS_AGAIN: Duration = Duration::from_secs(30);

/// Where the signed-in user's id is kept, to publish from cache at launch.
const ME_KEY: &str = "me";
/// Whether Collapsed Reply Threads was on at the last load.
const CRT_KEY: &str = "collapsed_threads";

/// What the app asks of the engine. [`Request`]s turn into one.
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
    /// Sends [`ChangeSet::Previews`](crate::ChangeSet::Previews) with every
    /// sidebar from now on, for an app that shows the last message under
    /// each direct message.
    ShowPreviews,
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
    /// A conversation in a list that shows its last message, of which the
    /// cache has none: its posts are fetched as when it opens, and
    /// [`ChangeSet::Previews`](crate::ChangeSet::Previews) brings the last.
    /// Nothing happens before the account has loaded.
    LoadPreview {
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
    /// Watches the server's calls, or joins one.
    Calls(crate::CallsCommand),
    /// Signs out: the session ends here at once, then on the server.
    /// [`Connection::SignedOut`](crate::Connection::SignedOut) follows.
    SignOut,
    /// A decoded server event to apply. The WebSocket's own events reach
    /// the engine without it; tests send this.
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
    /// The user is about to open this thread, as when the pointer rests on
    /// its replies: its newest page is fetched, and
    /// [`ChangeSet::ThreadReady`](crate::ChangeSet::ThreadReady) brings it.
    /// Offline, or when the server doesn't answer, nothing comes.
    PrepareThread {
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
    /// Catch up with the server now, as after a reconnect: memberships, the
    /// channels on screen or with new posts, and thread lists.
    Resync,
    /// Reconnects the socket at once, skipping the backoff wait, and sends
    /// requests on new connections: the offline banner's Retry now (#162),
    /// a network change and a wake.
    Reconnect,
    /// Finds out soon whether the connection still works, and keeps it if it
    /// does: the network may have changed, but often has not. Without a
    /// connection it is the same as [`Command::Reconnect`].
    CheckConnection,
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
        local_files: Vec<PathBuf>,
        /// Post properties, such as `remove_link_preview` when the user
        /// removed the link preview while composing (#188).
        props: HashMap<String, serde_json::Value>,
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
    /// Closes or opens a category, as clicking its header does in the web app;
    /// [`ChangeSet::Sidebar`](crate::ChangeSet::Sidebar) follows.
    CollapseCategory {
        /// The category.
        category_id: String,
        /// Closed or open.
        collapsed: bool,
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
        /// The category the row was dragged from.
        source_id: String,
        /// The channel.
        channel_id: String,
        /// The category it ends up in.
        category_id: String,
        /// Its place there once moved, counted from the top.
        index: usize,
    },
    /// Finds what a link names, from the cache or else the server;
    /// [`ChangeSet::LinkResolved`](crate::ChangeSet::LinkResolved) answers.
    ResolveLink {
        /// What the link names.
        query: crate::LinkQuery,
    },
    /// Lists the team's public channels, archived ones too, and the private
    /// ones the user is in, with their member counts, for Browse channels;
    /// [`ChangeSet::Directory`](crate::ChangeSet::Directory) answers.
    Browse {
        /// The team.
        team_id: String,
    },
    /// Lists the active people a direct message may go to: everyone on the
    /// server, or the team's where the server keeps those within a team.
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
    /// Moves a channel into or out of the team's Favorites, as the web
    /// app does: by writing the categories. A `favorite_channel`
    /// preference only makes the server add the channel to Favorites
    /// beside the folder it is in (#2463).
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
        contents: matty_api::Contents,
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
    /// The same for the pictures of a page of posts, each file with its
    /// rendition, the one to show first at the front. They come a few at a
    /// time, before those of a page asked for earlier.
    LoadImages {
        /// The files.
        files: Vec<(String, ImageSize)>,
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
    /// without the session (#159). [`ChangeSet::RemoteImage`] answers, or
    /// [`ChangeSet::RemoteImageMissing`] for a URL that gives no image.
    ///
    /// [`ChangeSet::RemoteImage`]: crate::ChangeSet::RemoteImage
    /// [`ChangeSet::RemoteImageMissing`]: crate::ChangeSet::RemoteImageMissing
    LoadRemoteImage {
        /// The image's URL.
        url: String,
    },
    /// The same for an image that shows without being asked for, from an
    /// address whoever posts chooses, such as a webhook's icon: without the
    /// proxy, never from this device or its own network.
    LoadPublicImage {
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
        folder: PathBuf,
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
    /// Searches the team's messages;
    /// [`ChangeSet::Search`](crate::ChangeSet::Search) answers, or
    /// [`ChangeSet::SearchFailed`](crate::ChangeSet::SearchFailed).
    Search {
        /// Which search it is, for the answers to name. Views share an
        /// engine, so each search takes a number no other has; its further
        /// pages keep it.
        id: u64,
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
        /// Also send this computer's matches for the first page, ahead of
        /// the server's answer.
        cached_first: bool,
    },
    /// Loads a listing; [`ChangeSet::Listing`](crate::ChangeSet::Listing)
    /// answers.
    LoadListing(Listing),
    /// Saves or unsaves a post for the user (a `flagged_post` preference);
    /// [`ChangeSet::Saved`](crate::ChangeSet::Saved) follows at once.
    SetSaved {
        /// The post.
        post_id: String,
        /// Save it, or unsave it.
        saved: bool,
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
    /// Something to ask of the server, which needs nothing from the cache.
    Request(Request),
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
type SentChannel = (i64, i64, Option<HashMap<String, String>>);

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
    /// Thread roots whose page came before the thread opened
    /// ([`Command::PrepareThread`]).
    pub(crate) prepared: BTreeSet<String>,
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
    pub(crate) preferences: bool,
    /// The saved posts may have changed.
    pub(crate) saved: bool,
    /// The cache lost track of the server and must catch up (#37).
    pub(crate) resync: bool,
    /// Channels to catch up now, if they missed events: about to be read,
    /// or busy.
    pub(crate) catch_up: BTreeSet<String>,
    /// Change sets that carry their own data.
    pub(crate) direct: Vec<ChangeSet>,
    /// Changes to the scheduled messages (#220).
    pub(crate) scheduled: Vec<ScheduledChange>,
}

/// Whether a channel is a direct or group message.
fn is_direct(conn: &Db, channel_id: &str) -> bool {
    let channel = sidebar::channel(conn, channel_id).ok().flatten();
    channel.is_some_and(|channel| matches!(channel.kind.as_str(), "D" | "G"))
}

impl Dirty {
    /// Tells the app where the connection stands.
    fn connection(&mut self, connection: Connection) {
        self.direct.push(ChangeSet::Connection(connection));
    }

    /// Tells the app whether threads collapse and link previews show.
    fn modes(&mut self, crt: bool, capabilities: &ServerCapabilities, preferences: &[Preference]) {
        let previews = link_previews(capabilities.link_previews, preferences);
        self.direct.push(ChangeSet::CollapsedThreads(crt));
        self.direct.push(ChangeSet::LinkPreviews(previews));
    }

    /// Tells the app that a command came to nothing.
    pub(crate) fn failed(&mut self, error: CommandError) {
        self.direct.push(ChangeSet::Failed(error));
    }

    /// `action` was not done: the server refused it with `error`, or was
    /// not reached.
    pub(crate) fn refused(&mut self, action: &'static str, target: String, error: Option<String>) {
        self.failed(not_done(action, target, error));
    }

    /// A send on its way was to change. The server may already have it, so
    /// the view goes back to what is stored.
    fn not_sent_yet(&mut self, channel_id: String, post_id: String) {
        self.channels.insert(channel_id);
        self.failed(CommandError::NotSentYet { post_id });
    }
}

/// An image asked for before the account loaded.
enum WaitingImage {
    /// An attached one.
    File(String, ImageSize),
    /// One from elsewhere on the web.
    Outside {
        /// Its address.
        url: String,
        /// Only from a public address.
        public_only: bool,
    },
}

/// The signed-in session the engine loads with.
struct Session {
    client: Client,
    /// Empty until the account has loaded.
    user_id: String,
    collapsed_threads: bool,
    /// Open channels fetched over this session.
    fetched: BTreeSet<String>,
    /// Those of them fetched before they opened, whose bookmarks are still
    /// to be asked for.
    prefetched: BTreeSet<String>,
    /// The channel to fetch once the account has loaded
    /// ([`Command::Prefetch`]).
    prefetch: Option<String>,
    /// Images asked for before the account loaded; they are fetched once
    /// it has. Dropping them left those tiles blank for the whole run (#881).
    waiting_images: Vec<WaitingImage>,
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
    /// The next drop of the socket is one a [`Command::Reconnect`] asked for,
    /// and the requests have moved to new connections already.
    moved: bool,
    /// A resync is running; another request waits for it.
    resyncing: bool,
    resync_again: bool,
    /// The channels that have what the last gap in the events held.
    catch_ups: CatchUps,
    /// The channels an event counted a post in, or read, since the teams were
    /// last asked for: their answer may be from before it.
    counted: BTreeSet<String>,
    /// The cache held posts from an earlier run. Nothing reports what
    /// changed in them while Matty was closed (a delete leaves no trace in
    /// the latest page), so the first load ends with a catch-up.
    catch_up_cache: bool,
}

impl Session {
    /// Gives up the connection unless the server answers on it `within` a
    /// while. False without one.
    fn check(&self, within: Duration) -> bool {
        let socket = self.socket.connection();
        socket.inspect(|it| it.check(within)).is_some()
    }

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
    /// Messages to send that the database could not take yet.
    unstored: Vec<Command>,
    /// How often `unstored` was tried since it was last empty.
    store_tries: u32,
    /// When events that could not be stored last asked for a full sync.
    events_lost_at: Option<Instant>,
    /// Whether another is on its way.
    resync_waits: bool,
    /// The preferences changed here since launch, each a category and a name
    /// on a line of its own. The server may not have them yet.
    changed_preferences: BTreeSet<String>,
    /// The preferences of closed conversations opened before the account has
    /// loaded, which show them again. The server does not have them yet.
    shown_early: Vec<Preference>,
    /// Authors already sent in [`ChangeSet::Users`], and those asked of
    /// the server, so neither repeats.
    sent_users: BTreeSet<String>,
    asked_users: BTreeSet<String>,
    /// Open channels sent in [`ChangeSet::Channel`], by their `update_at`,
    /// so a posts change does not repeat them.
    sent_channels: BTreeMap<String, SentChannel>,
    /// Counts that arrived for a channel while neither it nor a thread in
    /// it was open (fetched with a [`Command::Prefetch`], say), sent the
    /// moment one opens: the header would otherwise read 0 members until
    /// its own fetch answers, and the reply box miss the guests.
    early_stats: BTreeMap<String, Arc<ChannelStats>>,
    /// A channel peeked at ([`Command::Peek`]) whose posts are still on
    /// their way.
    peeking: Option<String>,
    /// The last channel a peek answered from the cache; it shows again once
    /// it has what it missed.
    peeked: Option<String>,
    session: Option<Session>,
    /// The web demo's sample workspace: there is no server, so sends,
    /// reactions, saves and acknowledgements stay on this page and read as
    /// done, instead of "You're offline".
    demo: bool,
    /// Sidebars go out with their direct messages' newest posts.
    previews: bool,
    loaded: mpsc::UnboundedSender<Loaded>,
    loaded_inbox: Option<mpsc::UnboundedReceiver<Loaded>>,
    typing: TypingThrottle,
    /// Each open channel's member count, from its stats: big channels get
    /// no typing notices (`MaxNotificationsPerChannel`).
    member_counts: HashMap<String, i64>,
    /// Post authors whose statuses are still to be asked for (#135).
    statuses: StatusBatcher,
    /// Which status poll is current: a poll whose number is older ends
    /// (see [`Loaded::StatusesPoll`]).
    status_poll: u64,
    /// Posts held back before they go, until when (#1489).
    holds: HashMap<String, Instant>,
    /// Held deletes on their way to the server (#1542), so a second wake
    /// does not send one twice.
    deleting: BTreeSet<String>,
    /// Scheduled rows stay visible until the server confirms cancellation.
    cancelling: BTreeSet<String>,
    /// The newest write to each thing ([`Write::changes`]) still on its way: it
    /// closes when that write's request is done. Each write runs as its own
    /// task, so two of them (an edit and its Undo, a reaction and its removal)
    /// could otherwise reach the server in either order; each waits for the one
    /// before it instead.
    writing: HashMap<String, async_channel::Receiver<()>>,
    /// Uploads still sending, by the caller's id; aborting one cancels it.
    uploads: HashMap<String, Uploading>,
    /// Where images are kept between runs; without it they are fetched
    /// each time.
    media: Option<matty_store::media::MediaCache>,
    /// Media keys read since the last batched LRU touch flush.
    touched_media: Vec<String>,
    /// How far back each open channel's snapshot reaches beyond the
    /// latest [`POSTS_WINDOW`] posts.
    history: HashMap<String, History>,
    /// Per channel, the queued send on its way. A channel sends one at a
    /// time so its posts reach the server in order (#194).
    sending: HashMap<String, String>,
    /// The request of each, by channel, and when it started, unless it uploads
    /// files first.
    send_tasks: HashMap<String, (Instant, JoinHandle<()>)>,
    /// How many times in a row the connected server answered a queued send
    /// with a fault of its own, by pending id, and when it first did.
    server_faults: HashMap<String, (u32, Instant)>,
    /// Per channel, the creation time at or before which stored posts are
    /// left over from a jump into the past that was given up (Jump to
    /// latest, or leaving the channel), or older than the page the channel
    /// started over from, and may not join the latest posts; the latest
    /// snapshot leaves them out until older pages reach them.
    floors: HashMap<String, i64>,
    /// Thumbnails on their way from the server.
    fetching: BTreeSet<String>,
    /// The pictures of pages of posts, which take turns.
    images: ImageQueue,
    /// Muted channels whose unread posts were fetched to explain their
    /// mentions, by read time and count (see [`muted::to_fetch`]).
    muted_tried: HashSet<(String, i64, i64)>,
    /// Those posts, by channel, for counting only: they stay out of the
    /// store (see [`muted`]).
    muted_posts: HashMap<String, Vec<Post>>,
    /// What the server said about each link asked for while composing.
    link_previews: HashMap<String, Option<Arc<matty_api::models::OpenGraph>>>,
    /// Where GIPHY's API is: `MATTY_GIPHY_API` for a local stand-in.
    giphy_api: String,
    /// How far back each open thread's replies are loaded (#122).
    thread_pages: HashMap<String, ThreadPages>,
    /// The threads of [`Command::PrepareThread`], until they open.
    prepared_threads: HashMap<String, PreparedThread>,
    /// How far each team's Threads list is loaded (#122).
    thread_list_pages: HashMap<String, ListPages>,
    /// The user's scheduled messages (#220).
    scheduled: Scheduled,
    /// The calls going on.
    calls: crate::calls::Watch,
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
            unstored: Vec::new(),
            store_tries: 0,
            events_lost_at: None,
            resync_waits: false,
            changed_preferences: BTreeSet::new(),
            shown_early: Vec::new(),
            sent_users: BTreeSet::new(),
            asked_users: BTreeSet::new(),
            sent_channels: BTreeMap::new(),
            early_stats: BTreeMap::new(),
            peeking: None,
            peeked: None,
            session: None,
            demo: false,
            previews: false,
            loaded,
            loaded_inbox: Some(loaded_inbox),
            typing: TypingThrottle::default(),
            member_counts: HashMap::new(),
            statuses: StatusBatcher::default(),
            status_poll: 0,
            holds: HashMap::new(),
            deleting: BTreeSet::new(),
            cancelling: BTreeSet::new(),
            writing: HashMap::new(),
            uploads: HashMap::new(),
            media: None,
            touched_media: Vec::new(),
            fetching: BTreeSet::new(),
            images: ImageQueue::default(),
            muted_tried: HashSet::new(),
            muted_posts: HashMap::new(),
            link_previews: HashMap::new(),
            giphy_api: giphy_api(),
            history: HashMap::new(),
            sending: HashMap::new(),
            send_tasks: HashMap::new(),
            server_faults: HashMap::new(),
            floors: HashMap::new(),
            thread_pages: HashMap::new(),
            prepared_threads: HashMap::new(),
            thread_list_pages: HashMap::new(),
            scheduled: Scheduled::default(),
            calls: crate::calls::Watch::default(),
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
        // Whether SQLite may hold pages it has read since the last quiet spell.
        let mut holds_pages = true;
        loop {
            let mut dirty = Dirty::default();
            tokio::select! {
                biased;
                count = inbox.recv_many(&mut batch, BATCH) => {
                    if count == 0 {
                        break;
                    }
                    self.apply_batch(&mut batch, &mut dirty);
                    // Another process holds the database: nothing else can
                    // be written either.
                    while !batch.is_empty() && !inbox.is_closed() {
                        matty_api::rt::sleep(STORE_AGAIN).await;
                        self.apply_batch(&mut batch, &mut dirty);
                    }
                }
                // The engine holds a sender, so this never closes.
                _ = loaded_inbox.recv_many(&mut results, BATCH) => {
                    self.write_all(results.drain(..), &mut dirty);
                }
                () = matty_api::rt::sleep(QUIET), if holds_pages => {
                    if let Err(error) = self.store.conn().release_memory() {
                        tracing::warn!(%error, "could not release the cache's memory");
                    }
                    holds_pages = false;
                    continue;
                }
            }
            holds_pages = true;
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
            .is_none_or(|at| at.elapsed() >= Duration::from_secs(60));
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
        let evicted = evict_to(self.store.conn(), media, cap, &open, KEEP_POSTS_PER_CHANNEL);
        match evicted {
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

    /// Applies `batch`. It stays whole when another process holds the
    /// database. When a write fails later on, the messages to send in it are
    /// tried again on their own: the composers they came from are empty.
    fn apply_batch(&mut self, batch: &mut Vec<Message>, dirty: &mut Dirty) {
        let mut sends = Vec::new();
        for message in batch.iter() {
            if let Message::Command(send @ Command::SendPost { .. }) = message {
                sends.push(send.clone());
            }
        }
        let Err(error) = self.apply(batch, &mut sends, dirty) else {
            return;
        };
        tracing::error!(%error, "sync batch failed");
        if !error.is_locked() {
            batch.clear();
        }
        if batch.is_empty() {
            self.store_again(sends);
        }
    }

    fn store_again(&mut self, sends: Vec<Command>) {
        if self.unstored.is_empty() && !sends.is_empty() {
            let wait = STORE_AGAIN * 2u32.pow(self.store_tries.min(5));
            self.store_tries += 1;
            send_after(&self.loaded, wait, Loaded::StoreAgain);
        }
        self.unstored.extend(sends);
    }

    /// Takes `messages` once the database starts the write, and empties
    /// `unstored` once it is stored.
    fn apply(
        &mut self,
        messages: &mut Vec<Message>,
        unstored: &mut Vec<Command>,
        dirty: &mut Dirty,
    ) -> Result<(), StoreError> {
        let mut to_fetch = Vec::new();
        let mut to_prefetch = None;
        let mut to_preview = Vec::new();
        let mut to_watch = BTreeSet::new();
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
        let mut image_pages = Vec::new();
        let mut downloads = Vec::new();
        let mut fetches = Vec::new();
        let mut sends = Vec::new();
        let mut writes = Vec::new();
        let mut searches = Vec::new();
        let mut ask_for_calls = false;
        let mut held_deletes_changed = false;
        let mut clear_media = false;
        let mut evict_now = false;
        let tx = self.store.write()?;
        for message in messages.drain(..) {
            let command = match message {
                Message::Command(command) => command,
                Message::Subscribe(sender) => {
                    self.subscribers.push(sender);
                    // The new subscriber has seen no one yet.
                    self.sent_users.clear();
                    self.sent_channels.clear();
                    self.calls.show_again();
                    if !self.scheduled.is_empty() {
                        dirty
                            .direct
                            .push(ChangeSet::Scheduled(self.scheduled.snapshot()));
                    }
                    continue;
                }
            };
            match command {
                Command::Connect { client } => {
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
                    self.calls.clear();
                    // Publish the cache before the first round trip ends.
                    dirty.all_teams = true;
                    dirty.emoji = true;
                    dirty.unreads = true;
                    dirty.channels.extend(self.open_channels.iter().cloned());
                    dirty.connection(Connection::Loading);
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
                    self.images.free_places();
                    self.session = Some(Session {
                        client,
                        user_id: String::new(),
                        collapsed_threads: cached_crt(&tx)?,
                        fetched: BTreeSet::new(),
                        prefetched: BTreeSet::new(),
                        prefetch: None,
                        waiting_images: Vec::new(),
                        load,
                        load_failures: 0,
                        load_waiting: false,
                        mfa_blocked: false,
                        socket,
                        was_connected: false,
                        online: true,
                        moved: false,
                        resyncing: false,
                        resync_again: false,
                        catch_ups: CatchUps::default(),
                        counted: BTreeSet::new(),
                        catch_up_cache: tx.query_row(
                            "SELECT EXISTS (SELECT 1 FROM posts)",
                            [],
                            |row| row.get(0),
                        )?,
                    });
                    for pages in self.thread_list_pages.values_mut() {
                        pages.answered = false;
                    }
                    // Tell the app what is still waiting from an earlier run.
                    dirty.outbox.extend(queue::channels(&tx)?);
                    held_deletes_changed = true;
                    publish_drafts(&tx, dirty)?;
                }
                Command::Prefetch { channel_id } => {
                    dirty.catch_up.insert(channel_id.clone());
                    to_prefetch = Some(channel_id);
                }
                Command::LoadPreview { channel_id } => to_preview.push(channel_id),
                Command::WatchUsers { ids } => to_watch.extend(ids),
                Command::HoldPost {
                    pending_post_id,
                    seconds,
                } => {
                    self.holds.insert(
                        pending_post_id,
                        Instant::now() + Duration::from_secs(seconds),
                    );
                }
                Command::Peek { channel_id } => {
                    let posts = peek_posts(&tx, &channel_id)?;
                    if posts.is_empty() {
                        self.peeking = Some(channel_id.clone());
                        to_prefetch = Some(channel_id);
                    } else {
                        self.peeking = None;
                        self.peeked = Some(channel_id.clone());
                        dirty.catch_up.insert(channel_id.clone());
                        dirty.direct.push(ChangeSet::Peeked {
                            channel_id,
                            posts: Arc::from(posts),
                        });
                    }
                }
                Command::ShowCache => {
                    dirty.all_teams = true;
                    dirty.emoji = true;
                    dirty.saved = true;
                    dirty.unreads = true;
                    dirty.channels.extend(self.open_channels.iter().cloned());
                    dirty.outbox.extend(queue::channels(&tx)?);
                    publish_drafts(&tx, dirty)?;
                }
                Command::ShowPreviews => self.previews = true,
                Command::SignOut => {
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
                    self.calls.clear();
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
                                let _ = loaded.send(Loaded::change(ChangeSet::Connection(
                                    Connection::SignedOut,
                                )));
                            });
                        }
                        None => dirty.connection(Connection::SignedOut),
                    }
                }
                Command::Bookmark(command) => {
                    let session = self.session.as_ref().filter(|s| !s.user_id.is_empty());
                    let client = session.map(|session| session.client.clone());
                    bookmarks::command(&tx, client, &self.loaded, command, dirty)?;
                }
                Command::App(command) => {
                    if let Some(session) = &self.session {
                        let client = session.client.clone();
                        crate::apps::command(client, command, self.loaded.clone(), dirty);
                    }
                }
                Command::Calls(command) => {
                    let session = self.session.as_ref().filter(|s| !s.user_id.is_empty());
                    let client = session.map(|session| session.client.clone());
                    match command {
                        // Before the account loads, its end asks.
                        crate::CallsCommand::Follow => {
                            self.calls.follow();
                            ask_for_calls = true;
                        }
                        crate::CallsCommand::Client(answer) => {
                            if let Some(client) = client {
                                answer.try_send(client).ok();
                            }
                        }
                    }
                }
                Command::OpenChannel { channel_id } => {
                    self.open_channels.insert(channel_id.clone());
                    posts::touch_channel(&tx, &channel_id)?;
                    // The app forgets the row on every open, even of the
                    // channel already open, so it is sent again.
                    self.sent_channels.remove(&channel_id);
                    if let Some(stats) = self.early_stats.remove(&channel_id) {
                        dirty.direct.push(ChangeSet::Stats(stats));
                    }
                    let bookmarks = self.capabilities.as_ref().map(|c| c.channel_bookmarks);
                    bookmarks::opened(&tx, &channel_id, bookmarks, dirty)?;
                    to_fetch.push(channel_id.clone());
                    dirty.catch_up.insert(channel_id.clone());
                    // One the sidebar never had, such as an archived
                    // channel opened from Browse (#965): its header and
                    // the user's rights come from the server.
                    match (sidebar::channel(&tx, &channel_id)?, &self.me) {
                        (None, _) => fetches.push(Fetch::Channel(channel_id.clone())),
                        // As in the web app, opening a conversation the user
                        // closed shows it again: a new message had brought
                        // it back only until it is read.
                        (Some(channel), Some(me)) if is_closed(&tx, &channel, me)? => {
                            let shown = show_conversation(&tx, &channel, me, true)?;
                            dirty.all_teams = true;
                            // Before the account has loaded, the server hears
                            // of it once it has. The web demo has none.
                            if connected(self.session.as_ref()) {
                                writes.extend(shown.map(|shown| Write::Preferences(vec![shown])));
                            } else if !self.demo {
                                self.shown_early.extend(shown);
                            }
                        }
                        _ => {}
                    }
                    // Which of its rows failed to send, even from an
                    // earlier run.
                    if !queue::for_channel(&tx, &channel_id)?.is_empty() {
                        dirty.outbox.insert(channel_id.clone());
                    }
                    dirty.channels.insert(channel_id);
                }
                Command::LoadOlder { channel_id } => {
                    pages.push((channel_id, Page::Older));
                }
                Command::LoadNewer { channel_id } => {
                    pages.push((channel_id, Page::Newer));
                }
                Command::LoadAround {
                    channel_id,
                    post_id,
                } => {
                    pages.push((channel_id, Page::Around(post_id)));
                }
                Command::LoadLatest { channel_id } => {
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
                Command::CloseChannel { channel_id } => {
                    if let Some(history) = self.history.remove(&channel_id) {
                        give_up(&mut self.floors, &channel_id, &history);
                    }
                    self.open_channels.remove(&channel_id);
                    self.sent_channels.remove(&channel_id);
                }
                Command::OpenThread { root_id } => {
                    self.open_threads.insert(root_id.clone());
                    self.thread_pages.remove(&root_id);
                    let prepared = self.prepared_threads.remove(&root_id);
                    let current = prepared.as_ref().is_some_and(|thread| {
                        thread.asked_at.elapsed() < PREPARED_FOR
                            && self.session.as_ref().is_some_and(|session| {
                                session.online && session.catch_ups.gap == thread.gap
                            })
                    });
                    // Its page is here already: the thread starts from it.
                    let pages = prepared.and_then(|thread| thread.pages);
                    let fetched = current && pages.is_some();
                    if let Some(pages) = pages {
                        self.thread_pages.insert(root_id.clone(), pages);
                    }
                    dirty.threads.insert(root_id.clone());
                    if let Some(root) = posts::post(&tx, &root_id)? {
                        if let Some(stats) = self.early_stats.remove(&root.channel_id) {
                            dirty.direct.push(ChangeSet::Stats(stats));
                        }
                        dirty.catch_up.insert(root.channel_id);
                    }
                    if !fetched {
                        threads_to_fetch.push((root_id, None));
                    }
                }
                Command::PrepareThread { root_id } => {
                    if !self.open_threads.contains(&root_id)
                        && let Some(session) = &self.session
                        && !session.user_id.is_empty()
                    {
                        if self.prepared_threads.len() >= PREPARED_THREADS {
                            self.prepared_threads.clear();
                        }
                        let thread = PreparedThread {
                            gap: session.catch_ups.gap,
                            asked_at: Instant::now(),
                            pages: None,
                        };
                        self.prepared_threads.insert(root_id.clone(), thread);
                        threads_to_fetch.push((root_id, None));
                    }
                }
                Command::CloseThread { root_id } => {
                    self.open_threads.remove(&root_id);
                    self.thread_pages.remove(&root_id);
                }
                Command::LoadOlderReplies { root_id } => {
                    let floor = self.thread_pages.get_mut(&root_id).and_then(|pages| {
                        let floor = pages.floor.clone().filter(|_| !pages.at_start)?;
                        (!pages.loading).then_some(floor)
                    });
                    if let Some(floor) = floor {
                        threads_to_fetch.push((root_id, Some(floor)));
                    }
                }
                Command::LoadMoreThreads { team_id } => {
                    let pages = self.thread_list_pages.entry(team_id.clone()).or_default();
                    if !pages.loading && !pages.complete {
                        let shown = THREAD_LIST + pages.extra;
                        let last = posts::threads(&tx, &team_id, false, shown)?
                            .last()
                            .map(|thread| thread.id.clone());
                        thread_pages_to_fetch.push((team_id, last));
                    }
                }
                Command::OpenThreadList { team_id } => {
                    self.open_thread_lists.insert(team_id.clone());
                    let since = posts::cursor(&tx, &posts::threads_since_key(&team_id))?
                        .and_then(|value| value.parse().ok());
                    thread_lists_to_fetch.push((team_id.clone(), since));
                    dirty.thread_lists.insert(team_id);
                }
                Command::ReadThread { team_id, root_id } => {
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
                Command::UnreadThread { team_id, root_id } => {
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
                Command::ReadAllThreads { team_id } => {
                    posts::mark_team_threads_read(&tx, &team_id, posts::now_ms())?;
                    dirty.thread_lists.insert(team_id.clone());
                    writes.push(Write::ReadAllThreads { team_id });
                }
                Command::FollowThread {
                    team_id,
                    root_id,
                    follow,
                } => {
                    if !(connected(self.session.as_ref()) || self.demo) {
                        dirty.failed(CommandError::Offline {
                            action: if follow {
                                "follow thread"
                            } else {
                                "unfollow thread"
                            },
                        });
                        continue;
                    }
                    posts::set_following(&tx, &root_id, follow)?;
                    if let Some(root) = posts::post(&tx, &root_id)? {
                        dirty.channels.insert(root.channel_id);
                    }
                    dirty.threads.insert(root_id.clone());
                    dirty.thread_lists.insert(team_id.clone());
                    writes.push(Write::Follow {
                        team_id,
                        thread_id: root_id,
                        follow,
                    });
                }
                Command::CloseThreadList { team_id } => {
                    self.open_thread_lists.remove(&team_id);
                }
                Command::Event(event) => {
                    if let WsEvent::Calls(event) = *event {
                        ask_for_calls |= self.calls.apply(event, |id| is_direct(&tx, id));
                    } else {
                        events::apply(&tx, *event, self.me.as_deref(), dirty, &mut fetches)?;
                    }
                }
                Command::Resync => {
                    if let Some(session) = &mut self.session {
                        session.catch_ups.missed();
                    }
                    dirty.resync = true;
                }
                Command::CheckConnection
                    if self
                        .session
                        .as_ref()
                        .is_some_and(|s| s.check(ANSWERS_WITHIN)) => {}
                Command::Reconnect | Command::CheckConnection => {
                    if let Some(session) = &mut self.session {
                        // Now, not once the open socket reports its drop: a
                        // message sent in between would wait on a dead
                        // connection.
                        session.client.fresh_connections();
                        session.moved |= session.socket.connection().is_some();
                        session.socket.reconnect_now();
                        session.load_again(&self.loaded);
                    }
                }
                Command::SendPost {
                    pending_post_id,
                    channel_id,
                    root_id,
                    message,
                    file_ids,
                    local_files,
                    props,
                    priority,
                    kind,
                } => {
                    let Some(me) = self.me.clone() else {
                        dirty.failed(CommandError::Offline { action: "send" });
                        continue;
                    };
                    let now = posts::now_ms();
                    let pending_post_id = if pending_post_id.is_empty() {
                        outbox::pending_id(&tx, &me, now)?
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
                Command::Retry { pending_post_id } => {
                    if let Some(outgoing) = queue::get(&tx, &pending_post_id)? {
                        queue::unfail(&tx, &pending_post_id)?;
                        dirty.outbox.insert(outgoing.channel_id.clone());
                        sends.push(outgoing.channel_id);
                    }
                }
                Command::Discard { pending_post_id } => {
                    self.holds.remove(&pending_post_id);
                    let channel_id =
                        queue::get(&tx, &pending_post_id)?.map(|outgoing| outgoing.channel_id);
                    if in_flight(&self.sending, &pending_post_id) {
                        // The server may be creating it right now; the row
                        // comes back and reads "Sending…".
                        dirty.channels.extend(channel_id);
                        dirty.failed(CommandError::NotSentYet {
                            post_id: pending_post_id,
                        });
                    } else {
                        outbox::discard(&tx, &pending_post_id, dirty)?;
                        // Posts queued behind a held one go now (#1489).
                        sends.extend(channel_id);
                    }
                }
                // No server takes these in the demo.
                Command::EditPost {
                    post_id, message, ..
                } if self.demo && !connected(self.session.as_ref()) => {
                    if let Some(post) = posts::post(&tx, &post_id)? {
                        let now = posts::now_ms();
                        let post = Box::new(Post {
                            message,
                            edit_at: now,
                            update_at: now,
                            ..post
                        });
                        let me = self.me.as_deref();
                        events::apply(&tx, WsEvent::PostEdited(post), me, dirty, &mut fetches)?;
                    }
                }
                Command::DeletePost { post_id }
                    if self.demo && !connected(self.session.as_ref()) =>
                {
                    if let Some(post) = posts::post(&tx, &post_id)? {
                        let post = Box::new(Post {
                            delete_at: posts::now_ms(),
                            ..post
                        });
                        let me = self.me.as_deref();
                        events::apply(&tx, WsEvent::PostDeleted(post), me, dirty, &mut fetches)?;
                    }
                }
                Command::EditPost {
                    post_id,
                    message,
                    file_ids,
                } => {
                    match queue::get(&tx, &post_id)? {
                        Some(outgoing) if in_flight(&self.sending, &post_id) => {
                            dirty.not_sent_yet(outgoing.channel_id, post_id);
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
                Command::HoldDelete { post_id, seconds } => {
                    match queue::get(&tx, &post_id)? {
                        // Never sent, or on its way: as a plain delete.
                        Some(outgoing) if in_flight(&self.sending, &post_id) => {
                            dirty.not_sent_yet(outgoing.channel_id, post_id);
                        }
                        Some(_) => {
                            outbox::discard(&tx, &post_id, dirty)?;
                        }
                        None => {
                            let due = posts::now_ms()
                                + i64::try_from(seconds.saturating_mul(1000)).unwrap_or(i64::MAX);
                            queue::hold_delete(&tx, &post_id, due)?;
                            held_deletes_changed = true;
                            send_after(
                                &self.loaded,
                                Duration::from_secs(seconds),
                                Loaded::DeleteDue,
                            );
                        }
                    }
                }
                Command::KeepPost { post_id } => {
                    // Too late once it is on its way: the server's answer
                    // decides, and the row goes as usual.
                    if !self.deleting.contains(&post_id) && queue::release_delete(&tx, &post_id)? {
                        held_deletes_changed = true;
                    }
                }
                Command::DeletePost { post_id } => {
                    match queue::get(&tx, &post_id)? {
                        Some(outgoing) if in_flight(&self.sending, &post_id) => {
                            dirty.not_sent_yet(outgoing.channel_id, post_id);
                        }
                        // Never sent, so nobody else saw it: it just goes.
                        Some(_) => {
                            outbox::discard(&tx, &post_id, dirty)?;
                        }
                        None => writes.push(Write::Delete { post_id }),
                    }
                }
                Command::ViewChannel {
                    channel_id,
                    prev_channel_id,
                } => {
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
                Command::MarkUnread { post_id } => {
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
                    if self.demo && !connected(self.session.as_ref()) {
                        let me = self.me.as_deref().unwrap_or_default();
                        if let Some(unread) = demo_unread(&tx, &post_id, me)? {
                            let _ = self.loaded.send(Loaded::Unread(Box::new(unread)));
                        }
                        continue;
                    }
                    writes.push(Write::Unread {
                        post_id,
                        collapsed_threads,
                    });
                }
                Command::MarkChannelUnread {
                    channel_id,
                    after_ms,
                } => {
                    let collapsed_threads = cached_crt(&tx)?;
                    writes.push(Write::UnreadChannel {
                        channel_id,
                        collapsed_threads,
                        after_ms,
                    });
                }
                Command::ToggleReaction {
                    post_id,
                    emoji_name,
                } => {
                    let me = self.me.clone().unwrap_or_default();
                    let add = !posts::reactions(&tx, &post_id)?
                        .iter()
                        .any(|r| r.user_id == me && r.emoji_name == emoji_name);
                    // Offline it would show here and never reach the
                    // server, so nothing changes (#163). The demo has no
                    // server to reach: it shows here and stays.
                    let connected = connected(self.session.as_ref());
                    if me.is_empty() || !(connected || self.demo) {
                        dirty.failed(CommandError::Offline {
                            action: reaction_action(add),
                        });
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
                Command::SaveDraft {
                    channel_id,
                    root_id,
                    message,
                    file_ids,
                } => {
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
                Command::Typing {
                    channel_id,
                    parent_id,
                } => {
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
                        .map_or(crate::typing::TYPING_INTERVAL, Duration::from_millis);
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
                Command::Activity { active } => {
                    let connection = self.session.as_ref().and_then(|s| s.socket.connection());
                    if let Some(connection) = connection {
                        matty_api::rt::spawn(async move {
                            if let Err(error) = connection.update_active_status(active).await {
                                tracing::debug!(%error, "an activity update was not sent");
                            }
                        });
                    }
                }
                Command::SetCacheLimit { bytes } => {
                    self.cache_cap = Some(bytes);
                    evict_now = true;
                }
                Command::ClearMedia => clear_media = true,
                Command::SetCollapsedThreads { on } => {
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
                Command::SetPreferences { preferences } => {
                    if let Some(me) = &self.me {
                        let preferences = owned_by(me, preferences);
                        sidebar::upsert_preferences(&tx, &preferences)?;
                        dirty.preferences = true;
                        writes.push(Write::Preferences(preferences));
                    }
                }
                Command::DeletePreferences { preferences } => {
                    if let Some(me) = &self.me {
                        let preferences = owned_by(me, preferences);
                        sidebar::delete_preferences(&tx, &preferences)?;
                        dirty.preferences = true;
                        writes.push(Write::DeletePreferences(preferences));
                    }
                }
                Command::SetFavorite {
                    channel_id,
                    favorite,
                } => {
                    if let Some(channel) = sidebar::channel(&tx, &channel_id)? {
                        writes.extend(favorite_writes(
                            &tx,
                            self.me.as_deref(),
                            &channel,
                            favorite,
                        )?);
                    }
                }
                Command::CloseDirect { channel_id } => {
                    if let Some(me) = &self.me
                        && let Some(channel) = sidebar::channel(&tx, &channel_id)?
                        && let Some(preference) = show_conversation(&tx, &channel, me, false)?
                    {
                        // An unread conversation shows although closed, so
                        // closing one reads it.
                        if let Some(member) = sidebar::channel_member(&tx, &channel_id, me)?
                            && matty_model::sidebar::unreads(&channel, &member, unread_mode(&tx))
                                .is_unread()
                        {
                            sidebar::mark_viewed(&tx, &channel_id, me, posts::now_ms(), None)?;
                            dirty.unreads = true;
                            writes.push(Write::View {
                                channel_id,
                                prev_channel_id: String::new(),
                            });
                        }
                        dirty.all_teams = true;
                        // One opened before the account loaded and closed
                        // again stays closed: the later choice wins.
                        self.shown_early.retain(|early| {
                            early.category != preference.category || early.name != preference.name
                        });
                        writes.push(Write::Preferences(vec![preference]));
                    }
                }
                Command::ResolveLink { query } => match cached_link(&tx, &query)? {
                    Some(answer) => dirty.direct.push(ChangeSet::LinkResolved {
                        query,
                        answer: Some(answer),
                    }),
                    None => writes.push(Write::Resolve(query)),
                },
                Command::Browse { team_id } => {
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
                Command::Upload {
                    upload_id,
                    channel_id,
                    file_name,
                    contents,
                } => uploads.push(matty_api::Upload {
                    channel_id,
                    client_id: upload_id,
                    file_name,
                    contents,
                }),
                Command::LoadImage { file_id, size } => {
                    images.push((file_id, size));
                }
                Command::LoadImages { files } => image_pages.push(files),
                Command::LoadRemoteImage { url } => {
                    remote_images.push((url, false));
                }
                Command::LoadPublicImage { url } => {
                    remote_images.push((url, true));
                }
                Command::LoadPicture {
                    picture,
                    id,
                    version,
                } => pictures.push((picture, id, version)),
                Command::LoadLinkPreview { url } => {
                    link_previews.push(url);
                }
                // Typing asks again on each pause; only the newest counts.
                Command::SearchGifs {
                    query,
                    offset,
                    lang,
                } => gif_search = Some((query, offset, lang)),
                Command::Download {
                    file_id,
                    folder,
                    name,
                } => downloads.push((file_id, folder, name)),
                Command::CancelUpload { upload_id } => {
                    if let Some(Uploading { task, .. }) = self.uploads.remove(&upload_id) {
                        task.abort();
                    }
                }
                Command::CreateCategory {
                    team_id,
                    name,
                    channel_id,
                } => {
                    let category = SidebarCategory {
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
                Command::RenameCategory { category_id, name } => {
                    if let Some(mut category) = sidebar::category(&tx, &category_id)? {
                        category.display_name = name;
                        writes.push(category_write(self.me.as_deref(), category));
                    }
                }
                Command::MoveToCategory {
                    channel_ids,
                    category_id,
                } => {
                    // Several move in one write per category: separate
                    // moves would each start from the same cached
                    // categories and undo one another.
                    if let Some(category) = sidebar::category(&tx, &category_id)? {
                        writes.extend(move_writes(
                            &tx,
                            self.me.as_deref(),
                            category,
                            &channel_ids,
                        )?);
                    }
                }
                Command::MoveCategory { category_id, up } => {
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
                Command::MoveChannel {
                    category_id,
                    channel_id,
                    up,
                } => {
                    if let Some(mut category) = sidebar::category(&tx, &category_id)?
                        && step(&mut category.channel_ids, &channel_id, up)
                    {
                        category.sorting = "manual".into();
                        writes.push(category_write(self.me.as_deref(), category));
                    }
                }
                Command::SortCategory {
                    category_id,
                    sorting,
                } => {
                    if let Some(mut category) = sidebar::category(&tx, &category_id)?
                        && category.sorting != sorting
                    {
                        category.sorting = sorting;
                        writes.push(category_write(self.me.as_deref(), category));
                    }
                }
                Command::MuteCategory { category_id, muted } => {
                    if let Some(mut category) = sidebar::category(&tx, &category_id)?
                        && category.muted != muted
                    {
                        category.muted = muted;
                        writes.push(category_write(self.me.as_deref(), category));
                    }
                }
                Command::CollapseCategory {
                    category_id,
                    collapsed,
                } => {
                    if let Some(mut category) = sidebar::category(&tx, &category_id)?
                        && let Some(order) = sidebar::category_sort_order(&tx, &category_id)?
                    {
                        // Kept here at once, so that closing one and opening it
                        // again does not wait for the server.
                        category.collapsed = collapsed;
                        sidebar::upsert_category(&tx, &category.team_id, &category, order)?;
                        dirty.teams.insert(category.team_id.clone());
                        if connected(self.session.as_ref()) {
                            writes.push(category_write(self.me.as_deref(), category));
                        }
                    }
                }
                Command::PlaceCategory { category_id, index } => {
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
                Command::PlaceChannel {
                    source_id,
                    channel_id,
                    category_id,
                    index,
                } => {
                    if let Some(mut target) = sidebar::category(&tx, &category_id)? {
                        let team_id = target.team_id.clone();
                        if place(&mut target.channel_ids, channel_id.clone(), index) {
                            target.sorting = "manual".into();
                            writes.push(category_write(self.me.as_deref(), target));
                        }
                        // The server can leave a row dropped into Favorites in
                        // its folder too, even if it already sits at `index`.
                        if source_id != category_id
                            && let Some(mut source) = sidebar::category(&tx, &source_id)?
                            && source.team_id == team_id
                            && source.channel_ids.contains(&channel_id)
                        {
                            source.channel_ids.retain(|id| id != &channel_id);
                            writes.push(category_write(self.me.as_deref(), source));
                        }
                    }
                }
                Command::DeleteCategory { category_id } => {
                    if let Some(category) = sidebar::category(&tx, &category_id)? {
                        writes.push(Write::DeleteCategory {
                            team_id: category.team_id,
                            category_id,
                        });
                    }
                }
                Command::Search {
                    id,
                    team_id,
                    terms,
                    time_zone_offset,
                    page,
                    all_teams,
                    cached_first,
                } => {
                    // `in:#channel`, `from:@person` and `from:Ada` read
                    // the way they were meant (#2186).
                    // Only `from:` needs the people, all of the server's.
                    let people = if terms.contains("from:") {
                        sidebar::all_users(&tx)?
                    } else {
                        Vec::new()
                    };
                    let tidied = search_terms::tidy(&terms, |name| {
                        search_terms::username_for(name, &people)
                    });
                    let asks_server = connected(self.session.as_ref());
                    if !asks_server || (cached_first && page == 0) {
                        searches.push(CachedSearch {
                            id,
                            by: if asks_server {
                                Answered::CacheFirst
                            } else if self.demo {
                                Answered::Server
                            } else {
                                Answered::Cache
                            },
                            // While the account still loads, a next page
                            // would come from the server, and not follow on.
                            pages: self.session.is_none(),
                            team_id: (!all_teams).then(|| team_id.clone()),
                            asked: terms.clone(),
                            terms: tidied.clone(),
                            time_zone_offset,
                            page,
                        });
                    }
                    if !asks_server {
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
                        id,
                        team_id,
                        asked: terms,
                        query: Box::new(query),
                        all_teams,
                        cached: Arc::new(sidebar::channel_ids(&tx)?),
                    });
                }
                Command::FindPeople { team_id } => {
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
                Command::LoadListing(listing) => {
                    if connected(self.session.as_ref()) {
                        writes.push(Write::Listing(listing));
                    } else if listing.is_later_page() && !self.demo {
                        dirty.failed(CommandError::Offline {
                            action: "load recent mentions",
                        });
                    } else {
                        dirty.direct.push(cached_listing(&tx, listing)?);
                    }
                }
                Command::SetSaved { post_id, saved } => {
                    let connected = connected(self.session.as_ref());
                    if !connected && !self.demo {
                        dirty.failed(CommandError::Offline {
                            action: if saved {
                                "save message"
                            } else {
                                "unsave message"
                            },
                        });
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
                Command::Acknowledge {
                    post_id,
                    acknowledged,
                } => {
                    let me = self.me.clone().unwrap_or_default();
                    // Offline it would show here and never reach the server;
                    // the demo has none, so it stays.
                    let connected = connected(self.session.as_ref());
                    if me.is_empty() || !(connected || self.demo) {
                        dirty.failed(CommandError::Offline {
                            action: priority::ack_action(acknowledged),
                        });
                        continue;
                    }
                    let ack = matty_api::models::PostAcknowledgement {
                        user_id: me,
                        post_id: post_id.clone(),
                        acknowledged_at: posts::now_ms(),
                    };
                    priority::acknowledge_locally(&tx, &ack, acknowledged, dirty)?;
                    if connected {
                        writes.push(Write::Acknowledge {
                            post_id,
                            acknowledged,
                        });
                    }
                }
                Command::Schedule(post) => {
                    if !self.cancelling.contains(&post.id) {
                        writes.push(Write::Schedule(post));
                    }
                }
                Command::DeleteScheduled { id } => {
                    if self.cancelling.insert(id.clone()) {
                        writes.push(Write::DeleteScheduled { id });
                    }
                }
                Command::SendScheduledNow { id } => {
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
                        dirty.failed(CommandError::Offline {
                            action: "send scheduled message now",
                        });
                        continue;
                    }
                    let (Some(me), Some(post)) =
                        (self.me.clone(), self.scheduled.get(&id).cloned())
                    else {
                        continue;
                    };
                    let now = posts::now_ms();
                    let outgoing = Outgoing {
                        pending_post_id: outbox::pending_id(&tx, &me, now)?,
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
                    dirty.scheduled.push(ScheduledChange::Remove(id.clone()));
                    writes.push(Write::DeleteScheduled { id });
                }
                Command::Request(Request::ChannelFiles { channel_id, .. })
                    if self.demo && !connected(self.session.as_ref()) =>
                {
                    let files = posts::channel_files(&tx, &channel_id)?.into();
                    dirty
                        .direct
                        .push(ChangeSet::ChannelFiles { channel_id, files });
                }
                Command::Request(Request::SetPinned { post_id, pinned })
                    if self.demo && !connected(self.session.as_ref()) =>
                {
                    if let Some(post) = posts::post(&tx, &post_id)? {
                        let post = Box::new(Post {
                            is_pinned: pinned,
                            update_at: posts::now_ms(),
                            ..post
                        });
                        let me = self.me.as_deref();
                        events::apply(&tx, WsEvent::PostEdited(post), me, dirty, &mut fetches)?;
                    }
                }
                Command::Request(request) => writes.push(Write::Asked(request)),
            }
        }
        if held_deletes_changed {
            publish_held_deletes(&tx, dirty)?;
        }
        tx.commit()?;
        unstored.clear();
        if clear_media && let Some(media) = &self.media {
            match media.clear(self.store.conn()) {
                Ok(count) => tracing::info!(count, "cleared cached media"),
                Err(error) => tracing::warn!(%error, "could not clear cached media"),
            }
        }
        self.evict(evict_now);
        // The user waits for the server now: a message stays queued until the
        // socket is back, and an open channel gets no news.
        if (!sends.is_empty() || !to_fetch.is_empty())
            && let Some(session) = &self.session
        {
            session.socket.wanted();
            // What opens needs one that works, and its request would hang on a
            // network that was left.
            if !to_fetch.is_empty() {
                session.check(ANSWERS_WHILE_LOADING);
            }
        }
        for channel_id in to_fetch {
            self.fetch_channel(&channel_id, true);
        }
        if let Some(channel_id) = to_prefetch {
            self.fetch_channel(&channel_id, false);
        }
        for channel_id in to_preview {
            self.fetch_first_page(&channel_id);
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
        if ask_for_calls {
            self.fetch_calls();
        }
        for (file_id, folder, name) in downloads {
            self.download(file_id, folder, name, dirty);
        }
        for (channel_id, page) in pages {
            self.load_page(channel_id, page, dirty);
        }
        for files in image_pages {
            self.queue_images(files, dirty);
        }
        for (file_id, size) in images {
            self.image(file_id, size, dirty);
        }
        for (url, public_only) in remote_images {
            self.remote_image(url, public_only, dirty);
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
        // Last, so reading the cache does not hold up asking the server.
        for search in searches {
            dirty.direct.extend(search.run(self.store.conn())?);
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
                let channel_id = channel_id.to_owned();
                send_after(&self.loaded, until - now, Loaded::Drain { channel_id });
                return Ok(());
            }
            self.holds.remove(&outgoing.pending_post_id);
        }
        // Tried before, and its answer never came: the server may have it.
        let earlier = if outgoing.attempts > 0 && outgoing.local_files.is_empty() {
            if let Some(post) = posts::sent_as(conn, &outgoing.pending_post_id)? {
                let _ = self.loaded.send(Loaded::Sent {
                    pending_post_id: outgoing.pending_post_id.clone(),
                    post: Box::new(post),
                });
                self.sending
                    .insert(channel_id.to_owned(), outgoing.pending_post_id);
                return Ok(());
            }
            let since = outgoing.created_at - posts::CLOCK_AHEAD_MS;
            Some(outbox::Earlier {
                user_id: session.user_id.clone(),
                since,
                not: posts::other_sends(conn, channel_id, since)?,
            })
        } else {
            None
        };
        queue::attempt(conn, &outgoing.pending_post_id)?;
        // A network that takes everything and answers nothing would only
        // show at the socket's next ping, up to a minute later.
        let pending_post_id = outgoing.pending_post_id.clone();
        send_after(
            &self.loaded,
            SLOW_SEND,
            Loaded::SendIsSlow { pending_post_id },
        );
        dirty.outbox.insert(outgoing.channel_id.clone());
        self.sending
            .insert(channel_id.to_owned(), outgoing.pending_post_id.clone());
        let uploads = !outgoing.local_files.is_empty();
        let task = matty_api::rt::spawn(outbox::send(
            session.client.clone(),
            outgoing,
            earlier,
            self.loaded.clone(),
        ));
        if !uploads {
            let started = (Instant::now(), task);
            self.send_tasks.insert(channel_id.to_owned(), started);
        }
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
            let post = Post {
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

    /// A channel's posts came. An open one says so, so the app takes its
    /// "couldn't load" line away and knows an empty channel from a new one.
    fn channel_loaded(&mut self, channel_id: &str, dirty: &mut Dirty) {
        if self.failed_channels.remove(channel_id) || self.open_channels.contains(channel_id) {
            dirty.connection(Connection::ChannelLoaded {
                channel_id: channel_id.to_owned(),
            });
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
        self.send_tasks.remove(&channel_id);
        Some(channel_id)
    }

    /// Starts saving a file; it reports back as [`ChangeSet::Download`].
    fn download(&self, file_id: String, folder: PathBuf, name: String, dirty: &mut Dirty) {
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
            // Without a server older pages come from the store. In the web
            // demo that is all there is, and its oldest post is the start.
            let mut failed = !matches!(page, Page::Older) || history.anchor.is_some();
            if !failed {
                let roots_only = matches!(cached_crt(self.store.conn()), Ok(true));
                let shown = POSTS_WINDOW + history.extra;
                match posts::count_after(self.store.conn(), &channel_id, i64::MIN, roots_only) {
                    Ok(count) if count > shown => history.extra += HISTORY_PAGE as usize,
                    Ok(_) if self.demo => history.at_start = true,
                    Ok(_) => failed = true,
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
                Ok(mut window) => {
                    // The server knows no post that was not sent yet.
                    window.retain(|post| post.id != post.pending_post_id);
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
        // The thread a reply to jump to belongs to, where the store knows it.
        let known_root = match &page {
            Page::Around(post_id) if roots_only => posts::post(self.store.conn(), post_id)
                .unwrap_or_else(|error| {
                    tracing::warn!(%error, "could not read a stored post");
                    None
                })
                .map(|post| post.root_id)
                .filter(|root_id| !root_id.is_empty()),
            _ => None,
        };
        history.loading = true;
        let client = session.client.clone();
        let results = self.loaded.clone();
        matty_api::rt::spawn(async move {
            let page_of = |query: PostsQuery| query.collapsed_threads(roots_only);
            let message = match (page, edge) {
                (Page::Around(post_id), _) => {
                    let around = crate::load::posts_around(
                        &client,
                        &channel_id,
                        post_id,
                        known_root,
                        roots_only,
                    )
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
                        PostsQuery::before(edge, HISTORY_PAGE)
                    } else {
                        PostsQuery::after(edge, HISTORY_PAGE)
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

    /// What the media cache holds under `key`.
    fn cached_media(&mut self, key: &str) -> Option<matty_store::media::Media> {
        let media = self.media.as_ref()?;
        let cached = media
            .get_untouched(self.store.conn(), key)
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "could not read the media cache");
                None
            })?;
        self.touched_media.push(key.to_owned());
        Some(cached)
    }

    fn keep_media(&self, key: &str, bytes: &[u8], content_type: &str) {
        if let Some(media) = &self.media
            && let Err(error) = media.put(self.store.conn(), key, bytes, content_type)
        {
            tracing::warn!(%error, key, "could not keep an image");
        }
    }

    /// Keeps posts the server sent. An open Threads list is read again when
    /// one starts a thread.
    fn store_posts(&mut self, posts: &[Post], dirty: &mut Dirty) -> Result<(), StoreError> {
        let tx = self.store.write()?;
        posts::insert_posts(&tx, posts)?;
        if posts::has_thread_root(&tx, posts)? {
            dirty.thread_lists.insert(String::new());
        }
        Ok(tx.commit()?)
    }

    fn store_users(&mut self, users: &[User]) -> Result<(), StoreError> {
        if users.is_empty() {
            return Ok(());
        }
        let tx = self.store.write()?;
        sidebar::upsert_users(&tx, users)?;
        Ok(tx.commit()?)
    }

    /// The client and user to ask with, once the account has loaded.
    fn signed_in(&self) -> Option<(Client, String)> {
        let session = self.session.as_ref()?;
        (!session.user_id.is_empty()).then(|| (session.client.clone(), session.user_id.clone()))
    }

    /// As [`Self::signed_in`], for what `key` names: none while it is
    /// already on its way.
    fn ask_once(&mut self, key: String) -> Option<(Client, String)> {
        let asking = self.signed_in()?;
        self.fetching.insert(key).then_some(asking)
    }

    /// Answers from the media cache, or fetches the image; it comes back
    /// as [`Loaded::Image`].
    fn image(&mut self, file_id: String, size: ImageSize, dirty: &mut Dirty) {
        if self.cached_image(&file_id, size, dirty) {
            return;
        }
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if session.user_id.is_empty() {
            session
                .waiting_images
                .push(WaitingImage::File(file_id, size));
            return;
        }
        let client = session.client.clone();
        // One that waits its turn goes now.
        if self.fetching.insert(image_key(&file_id, size)) || self.images.take(&file_id, size) {
            self.fetch_image(client, file_id, size);
        }
    }

    /// Answers a page's pictures from the media cache and queues the rest,
    /// which come as [`Self::image`]'s do. Before the account has loaded
    /// they wait for it.
    fn queue_images(&mut self, files: Vec<(String, ImageSize)>, dirty: &mut Dirty) {
        let mut missing = Vec::new();
        for (file_id, size) in files {
            if !self.cached_image(&file_id, size, dirty)
                && self.session.is_some()
                && self.fetching.insert(image_key(&file_id, size))
            {
                missing.push((file_id, size));
            }
        }
        self.images.push(missing);
        self.start_images();
    }

    /// Fetches the pictures whose turn it is.
    fn start_images(&mut self) {
        let Some((client, _)) = self.signed_in() else {
            return;
        };
        while let Some((file_id, size)) = self.images.next() {
            self.fetch_image(client.clone(), file_id, size);
        }
        if let Some(wait) = self.images.watch() {
            send_after(&self.loaded, wait, Loaded::ImagesStalled);
        }
    }

    /// Sends the app a file's image from the media cache, if it is there.
    fn cached_image(&mut self, file_id: &str, size: ImageSize, dirty: &mut Dirty) -> bool {
        let Some(cached) = self.cached_media(&image_key(file_id, size)) else {
            return false;
        };
        dirty.direct.push(ChangeSet::Image {
            file_id: file_id.to_owned(),
            size,
            bytes: cached.bytes.into(),
            content_type: cached.content_type,
        });
        true
    }

    fn fetch_image(&self, client: Client, file_id: String, size: ImageSize) {
        let results = self.loaded.clone();
        matty_api::rt::spawn(async move {
            let fetched = match size {
                ImageSize::Thumbnail => client.file_thumbnail(&file_id, None).await,
                ImageSize::Preview => match client.file_preview(&file_id, None).await {
                    // The server keeps no preview of an image it could not
                    // read as it came in, and says so in the file's
                    // `has_preview_image`; Mattermost's own clients show the
                    // file itself then, and so does Matty.
                    Err(error @ matty_api::ApiError::Server { .. }) => {
                        tracing::debug!(%error, file_id, "no preview, loading the file");
                        client.file(&file_id, None).await
                    }
                    // Lost on the way, such as to a time-out: the file, which
                    // is larger, would fare no better.
                    Err(error) => {
                        tracing::debug!(%error, file_id, "asking for the preview again");
                        client.file_preview(&file_id, None).await
                    }
                    fetched => fetched,
                },
                ImageSize::Original => client.file(&file_id, None).await,
            };
            let image = fetched
                .inspect_err(|error| tracing::warn!(%error, ?size, "a file's image did not load"))
                .ok()
                .and_then(|fetched| fresh(fetched, "image/jpeg"));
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
        let Some((client, _)) = self.ask_once(format!("opengraph/{url}")) else {
            return;
        };
        let results = self.loaded.clone();
        matty_api::rt::spawn(async move {
            let graph = (crate::request::settled(|| client.opengraph(&url)).await)
                .inspect_err(|error| tracing::debug!(%error, "no link preview"))
                .ok()
                .filter(|graph| !graph.title.is_empty() || !graph.description.is_empty());
            let _ = results.send(Loaded::LinkPreview { url, graph });
        });
    }

    /// Asks GIPHY for a page of GIFs with the server's key; it comes back
    /// as [`ChangeSet::Gifs`].
    fn gifs(&mut self, query: String, offset: u32, lang: String, dirty: &mut Dirty) {
        let key = self
            .capabilities
            .as_ref()
            .and_then(|capabilities| capabilities.giphy_key.clone());
        let (Some(key), Some((client, _))) = (key, self.signed_in()) else {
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
            let page = client
                .gifs_from(&api, &key, &query, offset, GIF_PAGE, &lang)
                .await
                .inspect_err(|error| tracing::debug!(%error, "no GIFs"))
                .ok();
            let _ = results.send(Loaded::change(ChangeSet::Gifs {
                query,
                offset,
                page: page.map(Arc::new),
            }));
        });
    }

    /// Reads a thread's newest page of replies from the server, as the
    /// cache may hold only its root (collapsed threads) or nothing (a
    /// thread opened from a search), or with `before` the page before that
    /// reply (#122); it comes back as [`Loaded::Thread`].
    fn fetch_thread(&mut self, root_id: String, before: Option<(i64, String)>, dirty: &mut Dirty) {
        let Some((client, _)) = self.ask_once(format!("thread/{root_id}")) else {
            return;
        };
        let older = before.is_some();
        if older {
            let pages = self.thread_pages.entry(root_id.clone()).or_default();
            pages.loading = true;
            pages.failed = false;
            dirty.threads.insert(root_id.clone());
        }
        let query = match before {
            Some((at, post_id)) => {
                ThreadQuery::from(post_id, at, matty_api::Direction::Up, THREAD_PAGE)
            }
            None => ThreadQuery::latest(THREAD_PAGE),
        };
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
        let Some((client, user_id)) = self.signed_in() else {
            return;
        };
        let pages = self.thread_list_pages.entry(team_id.clone()).or_default();
        pages.loading = true;
        pages.failed = false;
        dirty.thread_lists.insert(team_id.clone());
        let results = self.loaded.clone();
        matty_api::rt::spawn(async move {
            let query = ThreadsQuery {
                before: last,
                per_page: THREADS_PAGE,
                ..ThreadsQuery::default()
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
        let Some((client, user_id)) = self.ask_once(format!("threads/{team_id}")) else {
            return;
        };
        let results = self.loaded.clone();
        matty_api::rt::spawn(async move {
            let changed = load::threads_since(&client, &user_id, &team_id, since).await;
            let (threads, total) = match changed {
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

    /// Reads the open Threads lists the server has not answered for, as one
    /// opened before the account loaded.
    fn fetch_open_thread_lists(&mut self) -> Result<(), StoreError> {
        for team_id in self.open_thread_lists.clone() {
            let pages = self.thread_list_pages.get(&team_id);
            if !pages.is_some_and(|pages| pages.answered) {
                let key = posts::threads_since_key(&team_id);
                let since = posts::cursor(self.store.conn(), &key)?;
                self.fetch_thread_list(team_id, since.and_then(|value| value.parse().ok()));
            }
        }
        Ok(())
    }

    /// Answers from the media cache, or fetches an outside image; it comes
    /// back as [`Loaded::RemoteImage`].
    fn remote_image(&mut self, url: String, public_only: bool, dirty: &mut Dirty) {
        let key = matty_store::media::remote_key(&url);
        if let Some(cached) = self.cached_media(&key) {
            dirty.direct.push(ChangeSet::RemoteImage {
                url,
                bytes: cached.bytes.into(),
                content_type: cached.content_type,
            });
            return;
        }
        if let Some(session) = self.session.as_mut()
            && session.user_id.is_empty()
        {
            session
                .waiting_images
                .push(WaitingImage::Outside { url, public_only });
            return;
        }
        let Some((client, _)) = self.ask_once(key) else {
            return;
        };
        let proxy = self
            .capabilities
            .as_ref()
            .is_some_and(|capabilities| capabilities.image_proxy);
        let results = self.loaded.clone();
        matty_api::rt::spawn(async move {
            // Through the server's image proxy when it has one (#159). Some
            // hosts (S3 buckets behind Figma's previews, #756) serve images
            // untyped; the app reads the format from the bytes and drops
            // what isn't one.
            let fetched = if public_only {
                client.remote_public_image(&url, proxy).await
            } else {
                client.remote_image(&url, proxy).await
            };
            let image = fetched
                .inspect_err(|error| tracing::debug!(%error, proxy, "no outside image"))
                .ok()
                .and_then(|fetched| fresh(fetched, "application/octet-stream"))
                .filter(|(_, kind)| kind.starts_with("image/") || kind.contains("octet-stream"));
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
        if let Some(cached) = self.cached_media(&key) {
            dirty.direct.push(ChangeSet::Picture {
                picture,
                id,
                version,
                image: Some((cached.bytes.into(), cached.content_type)),
            });
            return;
        }
        let Some((client, _)) = self.signed_in() else {
            dirty.direct.push(empty(id));
            return;
        };
        if !self.fetching.insert(key) {
            return;
        }
        let results = self.loaded.clone();
        matty_api::rt::spawn(async move {
            let fetched = match picture {
                Picture::Avatar => client.avatar(&id, None).await,
                Picture::Emoji => client.emoji_image(&id, None).await,
                Picture::TeamIcon => client.team_icon(&id, None).await,
            };
            let image = fetched
                .inspect_err(|error| tracing::debug!(%error, ?picture, id, "no picture"))
                .ok()
                .and_then(|fetched| fresh(fetched, "image/png"));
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
            old.task.abort();
        }
        let moved = outbox::Moved::new((Instant::now(), false).into());
        let task = matty_api::rt::spawn(outbox::upload(
            session.client.clone(),
            upload,
            moved.clone(),
            self.loaded.clone(),
        ));
        self.uploads
            .insert(upload_id.clone(), Uploading { task, moved });
        send_after(&self.loaded, STILL_FOR, Loaded::UploadIsSlow { upload_id });
    }

    /// Sends the held deletes whose time has come (#1542): every one held
    /// before this run started, too. Without a session they wait for the
    /// next connection; a later one gets its own wake.
    fn send_held_deletes(&mut self, dirty: &mut Dirty) -> Result<(), StoreError> {
        if self.signed_in().is_none() {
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
        send_after(
            &self.loaded,
            Duration::from_millis(millis),
            Loaded::DeleteDue,
        );
    }

    /// Calls the server for a command; the result comes back as a
    /// [`Loaded`] and is applied like the matching event.
    fn write(&mut self, write: Write, dirty: &mut Dirty) {
        if let Write::Preferences(changed) = &write {
            let keys = changed
                .iter()
                .map(|one| format!("{}\n{}", one.category, one.name));
            self.changed_preferences.extend(keys);
        }
        let Some(session) = self.session.as_ref().filter(|s| !s.user_id.is_empty()) else {
            if let Write::DeleteScheduled { id } = &write {
                self.cancelling.remove(id);
            }
            dirty.failed(CommandError::Offline {
                action: write.action(),
            });
            return;
        };
        // What changes the same thing goes to the server one after another, in
        // the order it was asked for.
        let (before, done) = match write.changes() {
            Some(what) => {
                self.writing.retain(|_, done| !done.is_closed());
                let (done, finished) = async_channel::bounded::<()>(1);
                (self.writing.insert(what, finished), Some(done))
            }
            None => (None, None),
        };
        let run = commands::run(
            session.client.clone(),
            session.user_id.clone(),
            write,
            self.loaded.clone(),
        );
        matty_api::rt::spawn(async move {
            if let Some(before) = before {
                // Closed once the previous write's request is done.
                let _ = before.recv().await;
            }
            run.await;
            drop(done);
        });
    }

    /// Fetches a channel's posts once per session, after the account has
    /// loaded. An `open` one also gets its bookmarks, and its counts each
    /// time it opens: they are not stored, and the app forgets them when the
    /// user moves to another channel. One the app is about to open
    /// ([`Command::Prefetch`]) waits for the account when it must.
    fn fetch_channel(&mut self, channel_id: &str, open: bool) {
        let Some(session) = &mut self.session else {
            return;
        };
        if session.user_id.is_empty() {
            if !open {
                session.prefetch = Some(channel_id.to_owned());
            }
            return;
        }
        if open || !session.fetched.contains(channel_id) {
            matty_api::rt::spawn(load::fetch(
                session.client.clone(),
                session.user_id.clone(),
                Fetch::Stats(channel_id.to_owned()),
                self.loaded.clone(),
            ));
        }
        self.fetch_first_page(channel_id);
        if !open {
            return;
        }
        let Some(session) = &mut self.session else {
            return;
        };
        if session.prefetched.remove(channel_id)
            && self
                .capabilities
                .as_ref()
                .is_some_and(|c| c.channel_bookmarks)
        {
            matty_api::rt::spawn(bookmarks::fetch(
                session.client.clone(),
                channel_id.to_owned(),
                self.loaded.clone(),
            ));
        }
    }

    /// Fetches a channel's posts, unless this session has.
    fn fetch_first_page(&mut self, channel_id: &str) {
        let Some(session) = &mut self.session else {
            return;
        };
        if session.user_id.is_empty() || !session.fetched.insert(channel_id.to_owned()) {
            return;
        }
        session.prefetched.insert(channel_id.to_owned());
        first_page(self.store.conn(), &mut session.catch_ups, channel_id);
        matty_api::rt::spawn(load::open_channel(
            session.client.clone(),
            session.user_id.clone(),
            channel_id.to_owned(),
            session.collapsed_threads,
            session.catch_ups.gap,
            self.loaded.clone(),
        ));
    }

    /// Writes loaded results in order. Runs of WebSocket events share one
    /// transaction, like a batch of commands. A result that fails, as when
    /// another process holds the database past the busy timeout, is logged
    /// and the rest still land (#881).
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
            if let Some(session) = &mut self.session {
                session.catch_ups.missed();
            }
            // They do not come again; what they changed does. While the
            // database keeps failing, not at every event.
            match self.events_lost_at.map(|at| at.elapsed()) {
                Some(since) if since < EVENTS_AGAIN => {
                    if !std::mem::replace(&mut self.resync_waits, true) {
                        send_after(&self.loaded, EVENTS_AGAIN - since, Loaded::ResyncDue);
                    }
                }
                _ => {
                    self.events_lost_at = Some(Instant::now());
                    dirty.resync = true;
                }
            }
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
        let mut ask_for_calls = false;
        for event in events {
            if let WsEvent::Calls(event) = event {
                ask_for_calls |= self.calls.apply(event, |id| is_direct(&tx, id));
                continue;
            }
            let post = match &event {
                WsEvent::PostEdited(post) | WsEvent::PostDeleted(post) => Some(&**post),
                WsEvent::Posted(posted) => Some(&posted.post),
                _ => None,
            };
            if let Some(post) = post {
                note_event(&tx, post, self.session.as_mut(), dirty)?;
            }
            if let Some(session) = &mut self.session {
                match &event {
                    WsEvent::Posted(posted) => {
                        session.counted.insert(posted.post.channel_id.clone());
                    }
                    WsEvent::PostUnread { channel_id, .. }
                    | WsEvent::ChannelViewed { channel_id } => {
                        session.counted.insert(channel_id.clone());
                    }
                    WsEvent::MultipleChannelsViewed { channel_times } => {
                        session.counted.extend(channel_times.keys().cloned());
                    }
                    _ => {}
                }
            }
            events::apply(&tx, event, self.me.as_deref(), dirty, &mut fetches)?;
        }
        tx.commit()?;
        fetches.dedup();
        for what in fetches {
            self.fetch(what);
        }
        if ask_for_calls {
            self.fetch_calls();
        }
        Ok(())
    }

    /// Whether an open thread is in the channel.
    fn replying_in(&self, channel_id: &str) -> Result<bool, StoreError> {
        for root_id in &self.open_threads {
            let root = posts::post(self.store.conn(), root_id)?;
            if root.is_some_and(|root| root.channel_id == channel_id) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Asks the server for its calls, if the app follows them.
    fn fetch_calls(&mut self) {
        let session = self.session.as_ref();
        if let Some(session) = session.filter(|session| !session.user_id.is_empty()) {
            self.calls.fetch(&session.client, &self.loaded);
        }
    }

    /// Catches up a channel that missed events, unless a resync is about to:
    /// the one after the first load, or after the socket comes back.
    fn catch_up_channel(&mut self, channel_id: &str) -> Result<(), StoreError> {
        let Some(session) = &mut self.session else {
            return Ok(());
        };
        if session.user_id.is_empty() || session.catch_up_cache || !session.online {
            return Ok(());
        }
        let since = since(self.store.conn(), &posts::channel_since_key(channel_id))?;
        if since.is_some() && session.catch_ups.ask(channel_id) {
            let (client, results) = (session.client.clone(), self.loaded.clone());
            let (channel_id, gap) = (channel_id.to_owned(), session.catch_ups.gap);
            matty_api::rt::spawn(async move {
                let _ = results.send(load::catch_up(client, channel_id, since, 0, gap).await);
            });
        }
        Ok(())
    }

    /// Starts a catch-up, or queues one behind the running one. Needs the
    /// account loaded: the plan names the user and their teams. Without
    /// `with_teams` it covers the cached channels only, for a load that just
    /// refreshed teams and memberships and stored each channel's newest post
    /// time.
    fn resync(&mut self, with_teams: bool) {
        if let Err(error) = self.plan_resync(with_teams) {
            tracing::error!(%error, "could not plan a resync");
        }
    }

    fn plan_resync(&mut self, with_teams: bool) -> Result<(), StoreError> {
        let on_screen = self.on_screen()?;
        let Some(session) = &mut self.session else {
            return Ok(());
        };
        if session.user_id.is_empty() {
            return Ok(());
        }
        if session.resyncing {
            session.resync_again = true;
            // The running one may be waiting on a connection that is gone.
            for channel_id in on_screen {
                self.catch_up_channel(&channel_id)?;
            }
            return Ok(());
        }
        let conn = self.store.conn();
        let teams = cached_team_ids(conn)?;
        let threads = if session.collapsed_threads {
            teams
                .iter()
                .map(|team_id| {
                    let since = since(conn, &posts::threads_since_key(team_id))?;
                    Ok((team_id.clone(), since))
                })
                .collect::<Result<_, StoreError>>()?
        } else {
            Vec::new()
        };
        let mut behind = posts::channel_cursors(conn)?;
        behind.retain(|(channel_id, _)| {
            !on_screen.contains(channel_id) && !session.catch_ups.caught_up(channel_id)
        });
        let mut open = Vec::new();
        for channel_id in on_screen {
            let since = since(conn, &posts::channel_since_key(&channel_id))?;
            open.push((channel_id, since));
        }
        let newest = if with_teams {
            HashMap::new()
        } else {
            newest_posts(conn)?
        };
        // Nothing fails from here on, so what is marked as asked is asked.
        open.retain(|(channel_id, since)| {
            // An open channel whose first page never came gets one.
            (since.is_some() || self.open_channels.contains(channel_id))
                && session.catch_ups.ask(channel_id)
        });
        let plan = load::ResyncPlan {
            user_id: session.user_id.clone(),
            newest,
            teams: if with_teams { teams } else { Vec::new() },
            open,
            behind,
            gap: session.catch_ups.gap,
            threads,
        };
        session.resyncing = true;
        if with_teams {
            session.counted.clear();
        }
        matty_api::rt::spawn(load::resync(
            session.client.clone(),
            plan,
            self.loaded.clone(),
        ));
        Ok(())
    }

    /// The last peek shows again now that its channel has caught up, unless
    /// another waits for its posts.
    fn peek_again(&mut self, channel_id: &str) {
        if self.peeking.is_none() && self.peeked.as_deref() == Some(channel_id) {
            self.peeking = self.peeked.take();
        }
    }

    /// The channels whose posts show: the open ones, and those of open
    /// threads, whose channel may not be.
    fn on_screen(&self) -> Result<BTreeSet<String>, StoreError> {
        let mut channels = self.open_channels.clone();
        for root_id in &self.open_threads {
            let root = posts::post(self.store.conn(), root_id)?;
            channels.extend(root.map(|root| root.channel_id));
        }
        Ok(channels)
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
        // Not the roots of the page's replies, which come along however old.
        let oldest = list.ordered().map(|post| post.create_at).min();
        let fetched: Vec<_> = list.posts.into_values().collect();
        let mut latest = false;
        match (&page, history.anchor.as_mut()) {
            (Page::Older, anchor) => {
                history.at_start = list.prev_post_id.is_empty();
                match anchor {
                    Some((from, _)) => {
                        *from = oldest.map_or(*from, |oldest| oldest.min(*from));
                    }
                    None => {
                        history.extra += list.order.len();
                        // The page joins the latest posts, reaching below
                        // a given-up jump's leftovers it overlaps.
                        if let (Some(floor), Some(oldest)) =
                            (self.floors.get_mut(&channel_id), oldest)
                        {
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
        self.store_posts(&fetched, dirty)?;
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
                // Whole, so one removed on another device goes here too. One
                // changed here may still be on its way there.
                let kept = serde_json::json!(self.changed_preferences).to_string();
                tx.execute(
                    "DELETE FROM preferences WHERE category || char(10) || name
                     NOT IN (SELECT value FROM json_each(?1))",
                    [kept],
                )?;
                sidebar::upsert_preferences(&tx, &preferences)?;
                sidebar::upsert_preferences(&tx, &self.shown_early)?;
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
                events::order_teams(&tx, &preferences, dirty)?;
                posts::set_cursor(&tx, ME_KEY, &me.id)?;
                posts::set_cursor(&tx, CRT_KEY, if crt { "1" } else { "0" })?;
                tx.commit()?;
                if let Some(session) = &mut self.session {
                    session.user_id = me.id.clone();
                    session.load_failures = 0;
                    session.load_waiting = false;
                    session.collapsed_threads = crt;
                }
                dirty.modes(crt, &capabilities, &preferences);
                self.me = Some(me.id.clone());
                if !self.shown_early.is_empty() {
                    let shown = std::mem::take(&mut self.shown_early);
                    self.write(Write::Preferences(shown), dirty);
                }
                self.capabilities = Some((*capabilities).clone());
                // The window reads the user's own notification preferences
                // (mention keywords) from here.
                dirty.direct.push(ChangeSet::Me(Arc::from(me)));
                dirty
                    .direct
                    .push(ChangeSet::Config(Arc::from(capabilities)));
                dirty.saved = true;
                dirty
                    .direct
                    .push(ChangeSet::AccountPreferences(account_preferences(
                        &preferences,
                    )));
                dirty.unreads = true;
                let open: Vec<String> = self.open_channels.iter().cloned().collect();
                for channel_id in open {
                    self.fetch_channel(&channel_id, true);
                }
                if let Some(channel_id) = self.session.as_mut().and_then(|s| s.prefetch.take()) {
                    self.fetch_channel(&channel_id, false);
                }
                let waiting = self
                    .session
                    .as_mut()
                    .map(|s| std::mem::take(&mut s.waiting_images))
                    .unwrap_or_default();
                for image in waiting {
                    match image {
                        WaitingImage::File(file_id, size) => self.image(file_id, size, dirty),
                        WaitingImage::Outside { url, public_only } => {
                            self.remote_image(url, public_only, dirty);
                        }
                    }
                }
                self.start_images();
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
                if let Some(session) = &mut self.session {
                    let counted: Vec<String> = members
                        .into_iter()
                        .map(|member| member.channel_id)
                        .filter(|channel_id| session.counted.remove(channel_id))
                        .collect();
                    for channel_id in counted {
                        self.fetch(Fetch::Channel(channel_id));
                    }
                }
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
                dirty.connection(Connection::TeamFailed { team_id, error });
            }
            Loaded::Expired => {
                tracing::warn!("the server refused the session token");
                dirty.connection(Connection::Expired);
            }
            Loaded::Failed(error) => {
                tracing::warn!(%error, "the account did not load");
                if let Some(session) = &mut self.session {
                    session.load_failures = session.load_failures.saturating_add(1);
                    session.load_waiting = true;
                    let failures = session.load_failures;
                    send_after(
                        &self.loaded,
                        load::retry_wait(failures),
                        Loaded::LoadDue { failures },
                    );
                }
                dirty.connection(Connection::Failed { error });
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
            Loaded::Users(users) => {
                if !users.is_empty() {
                    self.store_users(&users)?;
                    self.sent_users.extend(users.iter().map(|u| u.id.clone()));
                    dirty.direct.push(ChangeSet::Users(Arc::from(users)));
                }
            }
            Loaded::UsersFailed(ids) => self.asked_users.retain(|id| !ids.contains(id)),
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
                self.fetch_calls();
                // Holds from an earlier run show as held from the start.
                publish_held_deletes(self.store.conn(), dirty)?;
                dirty.connection(Connection::Loaded);
                if self
                    .session
                    .as_mut()
                    .is_some_and(|session| std::mem::take(&mut session.catch_up_cache))
                {
                    self.resync(false);
                } else {
                    self.fetch_open_thread_lists()?;
                }
            }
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
                    reply,
                    post,
                    before,
                    after,
                } = *around;
                if let Some((post_id, root_id)) = reply {
                    dirty.direct.push(ChangeSet::InThread {
                        channel_id: channel_id.clone(),
                        post_id,
                        root_id,
                    });
                }
                let page = before.ordered().chain(after.ordered());
                let from = page.map(|p| p.create_at).fold(post.create_at, i64::min);
                let mut fetched = vec![post];
                fetched.extend(before.posts.into_values());
                fetched.extend(after.posts.into_values());
                let to = fetched.iter().map(|p| p.create_at).max().unwrap_or(0);
                history.at_start = before.prev_post_id.is_empty();
                history.anchor = Some((from, to));
                // A window somewhere else: what was dropped around the old
                // one is no longer next to it.
                history.stored_older = None;
                history.stored_newer = None;
                self.store_posts(&fetched, dirty)?;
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
                let prepared = !open && self.prepared_threads.contains_key(&root_id);
                if gone && open {
                    self.thread_pages
                        .entry(root_id.clone())
                        .or_default()
                        .root_gone = true;
                    dirty.threads.insert(root_id.clone());
                }
                let Some(list) = list else {
                    // A failed first page leaves the cached thread as it
                    // is; with none cached, or for an older page, Retry shows.
                    self.prepared_threads.remove(&root_id);
                    let nothing = open
                        && !older
                        && !gone
                        && posts::post(self.store.conn(), &root_id)?.is_none();
                    if nothing {
                        self.thread_pages.entry(root_id.clone()).or_default();
                    }
                    let pages = self.thread_pages.get_mut(&root_id);
                    if let Some(pages) = pages.filter(|_| older || nothing) {
                        pages.loading = false;
                        pages.failed = true;
                        dirty.threads.insert(root_id);
                    }
                    return Ok(());
                };
                let pages = if open {
                    Some(self.thread_pages.entry(root_id.clone()).or_default())
                } else {
                    let thread = self.prepared_threads.get_mut(&root_id);
                    thread.map(|thread| thread.pages.get_or_insert_default())
                };
                if let Some(pages) = pages {
                    pages.loading = false;
                    pages.failed = false;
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
                if prepared {
                    dirty.prepared.insert(root_id.clone());
                }
                if !list.posts.is_empty() {
                    let tx = self.store.write()?;
                    let fetched: Vec<_> = list.posts.into_values().collect();
                    posts::insert_posts(&tx, &fetched)?;
                    tx.commit()?;
                    dirty.threads.insert(root_id);
                    // Its reply box says when guests read the channel,
                    // whose counts come only when it opens (#1812).
                    let channel_id = &fetched[0].channel_id;
                    let shown = open || prepared;
                    if shown && let Some(stats) = self.early_stats.remove(channel_id) {
                        dirty.direct.push(ChangeSet::Stats(stats));
                    } else if shown
                        && !self.member_counts.contains_key(channel_id)
                        && let Some(session) = &self.session
                    {
                        matty_api::rt::spawn(load::fetch(
                            session.client.clone(),
                            session.user_id.clone(),
                            Fetch::Stats(channel_id.clone()),
                            self.loaded.clone(),
                        ));
                    }
                }
            }
            Loaded::Posts {
                channel_id,
                posts: list,
                gap,
            } => {
                self.channel_loaded(&channel_id, dirty);
                // Posts stored before this page that do not reach it, such
                // as a thread's root fetched from Threads, would show right
                // above it as if nothing came between (#1015). The latest
                // snapshot leaves them out until an older page reaches them.
                let joins = list.prev_post_id.is_empty()
                    || posts::exists(self.store.conn(), &list.prev_post_id)?;
                let at = |id| list.posts.get(id).map(|post: &Post| post.create_at);
                let page = list.order.iter().filter_map(at);
                if let (Some(oldest), Some(newest)) = (page.clone().min(), page.max()) {
                    match self.floors.get_mut(&channel_id) {
                        // It joins the posts above the floor.
                        Some(floor) if newest > *floor => *floor = oldest - 1,
                        Some(_) => {}
                        None if joins => {}
                        None => {
                            self.floors.insert(channel_id.clone(), oldest - 1);
                        }
                    }
                }
                let fetched: Vec<_> = list.posts.into_values().collect();
                self.store_posts(&fetched, dirty)?;
                // The first page of a channel the cache never held is where
                // its catch-ups start.
                let conn = self.store.conn();
                if since(conn, &posts::channel_since_key(&channel_id))?.is_none() {
                    for post in &fetched {
                        posts::note_seen(conn, post)?;
                    }
                    if let Some(session) = &mut self.session {
                        session.catch_ups.answered(&channel_id, gap);
                    }
                }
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
                let conn = self.store.conn();
                if self.previews
                    && sidebar::channel(conn, &channel_id)?
                        .is_some_and(|channel| matches!(channel.kind.as_str(), "D" | "G"))
                {
                    let roots_only = unread_mode(conn) == UnreadMode::CollapsedThreads;
                    let newest = posts::newest_in_channels(conn, &[&channel_id], roots_only)?;
                    dirty.direct.push(ChangeSet::Previews(newest.into()));
                }
                dirty.channels.insert(channel_id);
            }
            Loaded::Upload { upload_id, state } => {
                if !matches!(state, UploadState::Sending(_)) {
                    self.uploads.remove(&upload_id);
                }
                dirty.direct.push(ChangeSet::Upload { upload_id, state });
            }
            Loaded::Image {
                file_id,
                size,
                image,
            } => {
                let key = image_key(&file_id, size);
                self.fetching.remove(&key);
                self.images.landed(&file_id, size);
                self.start_images();
                if let Some((bytes, content_type)) = image {
                    self.keep_media(&key, &bytes, &content_type);
                    dirty.direct.push(ChangeSet::Image {
                        file_id,
                        size,
                        bytes,
                        content_type,
                    });
                } else {
                    dirty.direct.push(ChangeSet::ImageMissing { file_id, size });
                }
            }
            Loaded::ImagesStalled => {
                self.images.unstall();
                self.start_images();
            }
            Loaded::LinkPreview { url, graph } => {
                self.fetching.remove(&format!("opengraph/{url}"));
                let graph = graph.map(Arc::new);
                self.link_previews.insert(url.clone(), graph.clone());
                dirty.direct.push(ChangeSet::LinkPreview { url, graph });
            }
            Loaded::RemoteImage { url, image } => {
                let key = matty_store::media::remote_key(&url);
                self.fetching.remove(&key);
                if let Some((bytes, content_type)) = image {
                    self.keep_media(&key, &bytes, &content_type);
                    dirty.direct.push(ChangeSet::RemoteImage {
                        url,
                        bytes,
                        content_type,
                    });
                } else {
                    dirty.direct.push(ChangeSet::RemoteImageMissing { url });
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
                if let Some((bytes, content_type)) = &image {
                    self.keep_media(&key, bytes, content_type);
                }
                dirty.direct.push(ChangeSet::Picture {
                    picture,
                    id,
                    version,
                    image,
                });
            }
            Loaded::Suggested {
                channel_id,
                term,
                users,
                members,
            } => {
                self.store_users(&users)?;
                self.sent_users.extend(users.iter().map(|u| u.id.clone()));
                let users: Arc<[User]> = Arc::from(users);
                if !users.is_empty() {
                    dirty.direct.push(ChangeSet::Users(users.clone()));
                }
                dirty.direct.push(ChangeSet::Suggested {
                    channel_id,
                    term,
                    users,
                    members,
                });
            }
            Loaded::Bookmarks(loaded) => {
                let tx = self.store.write()?;
                bookmarks::write(&tx, loaded, dirty)?;
                tx.commit()?;
            }
            Loaded::Changes(changes) => dirty.direct.extend(changes),
            Loaded::SearchFailed { id, error } => {
                let error = not_done("search", String::new(), error);
                dirty.direct.push(ChangeSet::SearchFailed { id, error });
            }
            Loaded::Calls(fetched) => {
                // An answer that crossed a sign out is nobody's.
                let session = self.session.as_ref().filter(|s| !s.user_id.is_empty());
                if let Some(user_id) = session.map(|session| session.user_id.clone()) {
                    let conn = self.store.conn();
                    let again = self
                        .calls
                        .fetched(fetched, &user_id, |id| is_direct(conn, id));
                    if again {
                        self.fetch_calls();
                    }
                }
            }
            Loaded::Search {
                id,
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
                let archived = archived_among(self.store.conn(), &posts, &channels)?;
                dirty.direct.push(ChangeSet::Search {
                    id,
                    by: Answered::Server,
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
            Loaded::TeamSettings(team) => {
                sidebar::upsert_teams(self.store.conn(), std::slice::from_ref(&*team))?;
                dirty.unreads = true;
                dirty.direct.push(ChangeSet::TeamSettings(Arc::from(team)));
            }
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
                    dirty.connection(Connection::Loading);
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
                // First, so the app saves nothing for the user until then.
                dirty.connection(Connection::MfaRequired);
                dirty.direct.push(ChangeSet::Users(Arc::from(vec![me])));
            }
            Loaded::Ready {
                channel,
                member,
                people,
            } => {
                let channel_id = channel.id.clone();
                if let Some(me) = &self.me
                    && show_conversation(self.store.conn(), &channel, me, true)?.is_some()
                {
                    dirty.all_teams = true;
                }
                self.write_loaded(
                    Loaded::Channel {
                        channel,
                        member: Some(member),
                    },
                    dirty,
                )?;
                dirty
                    .direct
                    .push(ChangeSet::ChannelReady { channel_id, people });
            }
            Loaded::Left { channel_id } => {
                let tx = self.store.write()?;
                events::touch_channel(&tx, &channel_id, dirty)?;
                sidebar::delete_channel(&tx, &channel_id)?;
                tx.commit()?;
                dirty.thread_lists.insert(String::new());
            }
            Loaded::Channel {
                mut channel,
                member,
            } => {
                let tx = self.store.write()?;
                events::keep_counts(&tx, &mut channel)?;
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
                let went_off = !crt && cached_crt(self.store.conn())?;
                posts::set_cursor(self.store.conn(), CRT_KEY, if crt { "1" } else { "0" })?;
                if let Some(session) = &mut self.session {
                    session.collapsed_threads = crt;
                }
                dirty.modes(crt, &capabilities, &preferences);
                self.capabilities = Some((*capabilities).clone());
                dirty
                    .direct
                    .push(ChangeSet::Config(Arc::from(capabilities)));
                dirty.all_teams = true;
                dirty.unreads = true;
                dirty.channels.extend(self.open_channels.iter().cloned());
                if went_off {
                    self.fetch_replies();
                }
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
                    // When the server cannot resume, a socket that is up
                    // says `Connected` again, with a new id, next to
                    // `ResyncRequired`, which catches up. A browser signs in
                    // only after its socket opened.
                    let mut missed = false;
                    if let Some(session) = &mut self.session
                        && (online || session.was_connected)
                        && !matches!(state, ConnectionState::Connecting)
                    {
                        let up = session.online && session.was_connected;
                        missed = online && (!up || cfg!(target_family = "wasm"));
                        // What cost the socket its connection likely cost
                        // the requests theirs. A dial that fails says
                        // nothing about them.
                        let dropped = std::mem::replace(&mut session.online, online) && !online;
                        if dropped && !std::mem::take(&mut session.moved) {
                            session.client.fresh_connections();
                        }
                    }
                    if missed && let Some(session) = &mut self.session {
                        session.catch_ups.missed();
                        if session.was_connected {
                            // Even a resumed stream can miss channel events,
                            // so every reconnect catches up (WsSignal docs).
                            dirty.resync = true;
                        } else {
                            // What was read before the first connection.
                            dirty.catch_up.extend(self.on_screen()?);
                        }
                    }
                    if !online {
                        // Faults on either side of a restart don't add up.
                        self.server_faults.clear();
                        // The catch-up after a lost connection answers again.
                        if self.session.as_ref().is_some_and(|s| s.was_connected) {
                            for pages in self.thread_list_pages.values_mut() {
                                pages.answered = false;
                            }
                        }
                    }
                    // A failed outbox write must not leave the UI reconnecting
                    // after the socket has already come back.
                    dirty.connection(Connection::Socket(state));
                    if online && let Some(session) = &mut self.session {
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
                        // A request that waits since before the connection
                        // was lost may be on a network the phone or laptop
                        // left, and would wait out its whole timeout.
                        self.send_tasks.retain(|channel_id, (started, task)| {
                            let stuck = started.elapsed() > SLOW_SEND && !task.is_finished();
                            if stuck {
                                task.abort();
                                self.sending.remove(channel_id);
                            }
                            !stuck
                        });
                        // Nor would a file from before get any further.
                        self.uploads.retain(|upload_id, upload| {
                            let stuck = upload.is_still();
                            if stuck {
                                upload.task.abort();
                                let reason = matty_api::ApiError::Timeout.user_reason();
                                dirty.direct.push(ChangeSet::Upload {
                                    upload_id: upload_id.clone(),
                                    state: UploadState::Failed(reason),
                                });
                            }
                            !stuck
                        });
                        // What was written while offline, or before a
                        // restart, goes now, channel by channel.
                        for channel_id in queue::channels(self.store.conn())? {
                            self.drain(&channel_id, dirty)?;
                        }
                        self.send_held_deletes(dirty)?;
                    }
                }
                // After the server could not resume, `Connected` may have
                // caught up already, before the server sent the new
                // connection's events: what came between is in neither.
                WsSignal::Gap { .. } | WsSignal::ResyncRequired => {
                    if let Some(session) = &mut self.session {
                        session.catch_ups.missed();
                    }
                    dirty.resync = true;
                }
                WsSignal::Event(raw) => self.apply_events(vec![WsEvent::decode(&raw)], dirty)?,
            },
            Loaded::Since {
                channel_id,
                posts: list,
                newest,
                gap,
            } => {
                self.channel_loaded(&channel_id, dirty);
                let tx = self.store.write()?;
                for change in list.changes() {
                    match change {
                        PostChange::Upsert(post) => {
                            events::touch_thread_list(&tx, &post.id, &post.root_id, dirty)?;
                            posts::insert_posts(&tx, std::slice::from_ref(post))?;
                            posts::note_seen(&tx, post)?;
                        }
                        PostChange::Deleted { id, root_id, .. } => {
                            if let Some(post) = list.posts.get(id) {
                                // Kept as deleted even when the cache never
                                // had it: an older answer still on its way
                                // may bring it.
                                posts::insert_posts(&tx, std::slice::from_ref(post))?;
                                posts::note_seen(&tx, post)?;
                            }
                            events::touch_thread_list(&tx, id, root_id, dirty)?;
                            let delete_at = list.posts.get(id).map_or(1, |p| p.delete_at);
                            posts::mark_deleted(&tx, id, delete_at)?;
                        }
                    }
                }
                if newest > 0 {
                    // The channel's time can be past its newest post's, and
                    // every resync would ask again.
                    posts::advance_since(&tx, &posts::channel_since_key(&channel_id), newest)?;
                }
                tx.commit()?;
                if let Some(session) = &mut self.session {
                    session.catch_ups.answered(&channel_id, gap);
                }
                self.peek_again(&channel_id);
                // A thread an unsent reply answers may be among the deleted.
                dirty.outbox.insert(channel_id.clone());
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
                since: asked,
                newest,
                gap,
            } => {
                self.channel_loaded(&channel_id, dirty);
                let caught_up = |s: &Session| s.catch_ups.caught_up(&channel_id);
                if self.session.as_ref().is_some_and(caught_up) {
                    // It did meanwhile, as it opened.
                    return Ok(());
                }
                let key = posts::channel_since_key(&channel_id);
                if since(self.store.conn(), &key)? != asked {
                    // The cache has moved on. In place of its posts, this
                    // page would undo what the cursor says is there, and
                    // nothing would ask for it again.
                    if let Some(session) = &mut self.session
                        && gap == session.catch_ups.gap
                    {
                        session.catch_ups.failed(&channel_id);
                        dirty.catch_up.insert(channel_id);
                    }
                    return Ok(());
                }
                // Roots older than the page are cached too: those of its
                // replies, which `order` leaves out, and those of followed
                // threads. They wait for older pages, as nothing between
                // them and the page is cached.
                let page = list.order.iter().filter_map(|id| list.posts.get(id));
                let mut oldest = page.clone().map(|post| post.create_at).min();
                // With collapsed threads a page of replies alone shows
                // nothing, and nothing to ask older pages from. It then
                // starts at the newest first message it answers.
                let no_root = || page.clone().all(|post| !post.root_id.is_empty());
                if cached_crt(self.store.conn())? && no_root() {
                    let roots = list.posts.values().filter(|post| post.root_id.is_empty());
                    oldest = roots.map(|root| root.create_at).max().or(oldest);
                }
                let floor = oldest.filter(|_| !list.prev_post_id.is_empty());
                let tx = self.store.write()?;
                posts::clear_channel(&tx, &channel_id)?;
                let fresh: Vec<_> = list.posts.into_values().collect();
                posts::insert_posts(&tx, &fresh)?;
                for post in &fresh {
                    posts::note_seen(&tx, post)?;
                }
                if newest > 0 {
                    posts::advance_since(&tx, &key, newest)?;
                }
                tx.commit()?;
                if let Some(session) = &mut self.session
                    && session.catch_ups.replaced(&channel_id, gap)
                {
                    dirty.catch_up.insert(channel_id.clone());
                }
                self.peek_again(&channel_id);
                self.floors.remove(&channel_id);
                if let Some(oldest) = floor {
                    self.floors.insert(channel_id.clone(), oldest - 1);
                }
                // The history on screen was made of posts that are gone.
                if self.history.remove(&channel_id).is_some() {
                    dirty.direct.push(ChangeSet::History {
                        channel_id: channel_id.clone(),
                        at_start: false,
                        at_end: true,
                        failed: false,
                    });
                }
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
                // Retry on a list that never loaded asks from the top.
                pages.answered |= posts::threads(self.store.conn(), &team_id, false, 1)?.is_empty();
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
                let pages = self.thread_list_pages.entry(team_id.clone()).or_default();
                // A failed refresh leaves the cached list as it is; with
                // nothing cached the list offers Retry.
                pages.failed = total.is_none()
                    && posts::threads(self.store.conn(), &team_id, false, 1)?.is_empty();
                pages.total = total.or(pages.total);
                pages.answered |= total.is_some();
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
                        let wait = outbox::backoff(outgoing.attempts);
                        send_after(&self.loaded, wait, Loaded::Drain { channel_id });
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
            Loaded::SendIsSlow { pending_post_id } => {
                if in_flight(&self.sending, &pending_post_id)
                    && let Some(session) = &self.session
                {
                    session.check(ANSWERS_WITHIN);
                }
            }
            Loaded::UploadIsSlow { upload_id } => {
                if let Some(upload) = self.uploads.get(&upload_id) {
                    // Not before it can have stood still that long.
                    let mut again = upload.limit().saturating_sub(upload.still_for());
                    if again.is_zero() {
                        again = STILL_FOR;
                    }
                    if upload.is_still()
                        && let Some(session) = &self.session
                    {
                        session.check(ANSWERS_WITHIN);
                    }
                    send_after(&self.loaded, again, Loaded::UploadIsSlow { upload_id });
                }
            }
            Loaded::ResyncDue => {
                self.resync_waits = false;
                self.events_lost_at = Some(Instant::now());
                dirty.resync = true;
            }
            Loaded::StoreAgain => {
                let mut sends = std::mem::take(&mut self.unstored).into_iter();
                while let Some(send) = sends.next() {
                    let mut alone = vec![Message::Command(send.clone())];
                    self.apply_batch(&mut alone, dirty);
                    if !alone.is_empty() {
                        // Locked: each more would wait for it too.
                        self.store_again(std::iter::once(send).chain(sends).collect());
                        break;
                    }
                }
                if self.unstored.is_empty() {
                    self.store_tries = 0;
                }
            }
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
                let conn = self.store.conn();
                sidebar::set_read_state(conn, &unread.channel_id, &unread.user_id, &unread)?;
                events::touch_channel(conn, &unread.channel_id, dirty)?;
            }
            Loaded::ReactFailed {
                reaction,
                added,
                error,
            } => {
                react_locally(self.store.conn(), &reaction, !added, dirty)?;
                let action = reaction_action(added);
                dirty.refused(action, reaction.post_id, error);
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
                dirty.refused(action, target, error);
            }
            Loaded::Scheduled(change) => {
                if let ScheduledChange::Remove(id) = &change {
                    self.cancelling.remove(id);
                }
                dirty.scheduled.push(change);
            }
            Loaded::Acknowledged { ack, acknowledged } => {
                priority::acknowledge_locally(self.store.conn(), &ack, acknowledged, dirty)?;
            }
            Loaded::AckFailed {
                ack,
                acknowledged,
                error,
            } => {
                // Undo what the store showed.
                priority::acknowledge_locally(self.store.conn(), &ack, !acknowledged, dirty)?;
                let action = priority::ack_action(acknowledged);
                dirty.refused(action, ack.post_id, error);
            }
            Loaded::ListingOffline(listing) => {
                let change = cached_listing(self.store.conn(), listing)?;
                dirty.direct.push(change);
            }
            Loaded::Resynced => {
                dirty.connection(Connection::Resynced);
                self.fetch_calls();
                if let Some(session) = &mut self.session {
                    session.resyncing = false;
                    if std::mem::take(&mut session.resync_again) {
                        dirty.resync = true;
                    }
                }
                self.fetch_open_thread_lists()?;
            }
            Loaded::Stats(stats) => {
                self.member_counts
                    .insert(stats.channel_id.clone(), stats.member_count);
                if self.open_channels.contains(&stats.channel_id)
                    || self.replying_in(&stats.channel_id)?
                {
                    dirty.direct.push(ChangeSet::Stats(Arc::new(stats)));
                } else {
                    self.early_stats
                        .insert(stats.channel_id.clone(), Arc::new(stats));
                }
            }
            Loaded::PostsFailed { channel_id, error } => {
                if let Some(session) = &mut self.session {
                    session.fetched.remove(&channel_id);
                    session.catch_ups.failed(&channel_id);
                }
                self.failed_channels.insert(channel_id.clone());
                dirty.connection(Connection::ChannelFailed { channel_id, error });
            }
            Loaded::People { users, change } => {
                self.store_users(&users)?;
                dirty.direct.push(change);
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
        for channel_id in std::mem::take(&mut dirty.catch_up) {
            if let Err(error) = self.catch_up_channel(&channel_id) {
                tracing::error!(%error, "could not catch a channel up");
            }
        }
        if dirty.resync {
            self.resync(true);
        }
        if self.scheduled.apply(std::mem::take(&mut dirty.scheduled)) {
            dirty
                .direct
                .push(ChangeSet::Scheduled(self.scheduled.snapshot()));
        }
        if let Some(calls) = self.calls.take_change() {
            dirty.direct.push(ChangeSet::Calls(calls));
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
        // And a channel's goes after its posts.
        let (channels_loaded, mut changes): (Vec<_>, Vec<_>) =
            changes.into_iter().partition(|change| {
                matches!(
                    change,
                    ChangeSet::Connection(Connection::ChannelLoaded { .. })
                )
            });
        let conn = self.store.conn();
        let mut unexplained = Vec::new();
        let user_id = self.me.clone();
        let mode = unread_mode(conn);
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
                let split = split_muted(&self.store, user_id, mode, &self.muted_posts);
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
                match self.store.sidebar_and_closed(&team_id, user_id, mode) {
                    Ok((mut sections, closed)) => {
                        for channel in sections.iter_mut().flat_map(|s| s.channels.iter_mut()) {
                            channel.unreads.wide_mentions = split.wide_in(&channel.id);
                        }
                        if self.previews {
                            changes.push(ChangeSet::Closed {
                                team_id: team_id.clone(),
                                channels: Arc::from(closed),
                            });
                            let ids: Vec<&str> = sections
                                .iter()
                                .flat_map(|section| &section.channels)
                                .filter(|channel| matches!(channel.kind.as_str(), "D" | "G"))
                                .map(|channel| channel.id.as_str())
                                .collect();
                            let roots_only = mode == UnreadMode::CollapsedThreads;
                            match posts::newest_in_channels(conn, &ids, roots_only) {
                                Ok(newest) => changes.push(ChangeSet::Previews(newest.into())),
                                Err(error) => tracing::error!(%error, "could not read previews"),
                            }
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
                match self.store.teams_with_unreads(user_id, mode) {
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
            let open = self.open_threads.contains(&root_id);
            let pages = if open {
                self.thread_pages.get(&root_id)
            } else if dirty.prepared.contains(&root_id) {
                let thread = self.prepared_threads.get(&root_id);
                thread.and_then(|thread| thread.pages.as_ref())
            } else {
                continue;
            };
            match posts::thread(conn, &root_id) {
                Ok(mut thread) => {
                    if thread.first().is_none_or(|first| first.id != root_id) {
                        let deleted = posts::post(conn, &root_id)
                            .ok()
                            .flatten()
                            .filter(|root| root.delete_at != 0);
                        if let Some(root) = deleted {
                            // Deleted while open: a stand-in says so and
                            // the thread takes no more replies. The user's
                            // own unsent ones stay under it.
                            thread.retain(|post| post.id == post.pending_post_id);
                            let stand_in = Post {
                                delete_at: root.delete_at,
                                ..gone_root(&root_id, Some(&root))
                            };
                            thread.insert(0, stand_in);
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
                    if !open {
                        if !thread.is_empty() {
                            changes.push(ChangeSet::ThreadReady {
                                root_id,
                                posts: Arc::from(thread),
                                older: older.is_some(),
                            });
                        }
                        continue;
                    }
                    let tells = older.is_some() || thread.is_empty();
                    changes.push(ChangeSet::Thread {
                        root_id,
                        posts: Arc::from(thread),
                        older: older.is_some(),
                        failed: tells && pages.is_some_and(|pages| pages.failed),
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
                let mut by_id: HashMap<String, Post> = posts::posts_by_ids(conn, &ids)?
                    .into_iter()
                    .map(|post| (post.id.clone(), post))
                    .collect();
                let roots: Vec<_> = threads
                    .iter()
                    .filter_map(|thread| by_id.remove(&thread.id))
                    .collect();
                let newest = posts::newest_replies(conn, &ids)?;
                Ok((threads, roots, newest))
            });
            match list {
                Ok((threads, roots, newest)) => {
                    let more = pages.is_some_and(|pages| {
                        !pages.complete
                            && pages
                                .total
                                .map_or(pages.failed, |total| total > threads.len() as i64)
                    });
                    changes.push(ChangeSet::ThreadList {
                        team_id,
                        threads: Arc::from(threads),
                        roots: Arc::from(roots),
                        newest: Arc::from(newest),
                        more,
                        failed: pages.is_some_and(|pages| pages.failed),
                        answered: pages.is_some_and(|pages| pages.answered),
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
        changes.extend(channels_loaded);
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
                | ChangeSet::ThreadReady { posts, .. }
                | ChangeSet::Previews(posts)
                | ChangeSet::Listing { posts, .. } => {
                    ids.extend(posts.iter().map(|post| post.user_id.clone()));
                    // Forwards quote another post, named by its author.
                    ids.extend(posts.iter().flat_map(quoted_authors));
                    // A reaction's tooltip names everyone who reacted.
                    ids.extend(posts.iter().flat_map(reactors));
                    // So does who acknowledged one.
                    let acks = posts.iter().flat_map(acknowledged);
                    ids.extend(acks.map(|ack| ack.user_id.clone()));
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
                ChangeSet::ThreadList {
                    threads,
                    roots,
                    newest,
                    ..
                } => {
                    let posts = roots.iter().chain(newest.iter());
                    ids.extend(posts.map(|post| post.user_id.clone()));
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
                    Err(error) => {
                        tracing::warn!(%error, "could not fetch post authors");
                        let _ = loaded.send(Loaded::UsersFailed(missing));
                    }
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
        send_after(
            &self.loaded,
            due.saturating_duration_since(Instant::now()),
            Loaded::StatusesDue,
        );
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
                    let _ = loaded.send(Loaded::statuses(statuses));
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
        let poll = self.status_poll;
        send_after(&self.loaded, STATUS_POLL, Loaded::StatusesPoll { poll });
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
                        let _ = loaded.send(Loaded::statuses(statuses));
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
        dirty.modes(crt, capabilities, &preferences);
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

    /// Collapsed reply threads went off: the channels were fetched without
    /// their replies, so the newest page of the open ones comes again with
    /// them (#123), and that of the others when they open again.
    fn fetch_replies(&mut self) {
        if let Some(session) = &mut self.session {
            session.fetched.retain(|id| self.open_channels.contains(id));
        }
        let Some((client, _)) = self.signed_in() else {
            return;
        };
        let gap = self.session.as_ref().map_or(0, |s| s.catch_ups.gap);
        for channel_id in self.open_channels.iter().cloned() {
            let client = client.clone();
            let results = self.loaded.clone();
            matty_api::rt::spawn(async move {
                match client
                    .channel_posts(&channel_id, &PostsQuery::latest(HISTORY_PAGE))
                    .await
                {
                    Ok(posts) => {
                        let _ = results.send(Loaded::Posts {
                            channel_id,
                            posts,
                            gap,
                        });
                    }
                    Err(error) => tracing::debug!(%error, "could not read the replies"),
                }
            });
        }
    }
}

/// The authors of the posts a post quotes through permalinks.
fn quoted_authors(post: &Post) -> impl Iterator<Item = String> + '_ {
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
fn reactors(post: &Post) -> impl Iterator<Item = String> + '_ {
    post.metadata
        .reactions
        .iter()
        .map(|reaction| reaction.user_id.clone())
}

/// What the server would say of a channel marked unread from `post_id` on,
/// for the web demo, which has no server.
fn demo_unread(
    conn: &Db,
    post_id: &str,
    me: &str,
) -> Result<Option<matty_api::models::ChannelUnreadAt>, StoreError> {
    let Some(post) = posts::post(conn, post_id)? else {
        return Ok(None);
    };
    let Some(channel) = sidebar::channel(conn, &post.channel_id)? else {
        return Ok(None);
    };
    let last_viewed_at = post.create_at - 1;
    let after = |roots_only| {
        posts::count_after(conn, &post.channel_id, last_viewed_at, roots_only)
            .map(|count| i64::try_from(count).unwrap_or(i64::MAX))
    };
    Ok(Some(matty_api::models::ChannelUnreadAt {
        team_id: channel.team_id,
        msg_count: channel.total_msg_count - after(false)?,
        msg_count_root: channel.total_msg_count_root - after(true)?,
        channel_id: post.channel_id,
        user_id: me.to_owned(),
        last_viewed_at,
        ..Default::default()
    }))
}

/// A 26-character id, as the server gives, for a post sent in the web
/// demo, made from its pending id so a send never gets two.
fn demo_post_id(pending_post_id: &str) -> String {
    use std::hash::{Hash as _, Hasher as _};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    pending_post_id.hash(&mut hasher);
    format!("demo{:022x}", u128::from(hasher.finish()))
}

/// `action` came to nothing: the server refused it with `error`, or was not
/// reached.
fn not_done(action: &'static str, target: String, error: Option<String>) -> CommandError {
    match error {
        None => CommandError::Offline { action },
        Some(error) => CommandError::Server {
            action,
            target,
            error,
        },
    }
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
fn cached_listing(conn: &Db, listing: Listing) -> Result<ChangeSet, StoreError> {
    let mut found = match &listing {
        Listing::Saved => {
            let ids = saved_post_ids(conn)?;
            let id_refs: Vec<&str> = ids.iter().map(String::as_str).collect();
            posts::posts_by_ids(conn, &id_refs)?
                .into_iter()
                .filter(|post| post.delete_at == 0)
                .collect()
        }
        Listing::Pinned { channel_id } => posts::pinned(conn, channel_id)?,
        Listing::Mentions {
            team_id,
            terms,
            page,
        } => {
            let mut words = Vec::new();
            for (at, part) in terms.split('"').enumerate() {
                match at % 2 {
                    0 => words.extend(part.split_whitespace()),
                    _ => words.push(part),
                }
            }
            mentioning(
                conn,
                team_id,
                &words,
                *page as usize * CACHED_MENTIONS,
                CACHED_MENTIONS,
            )?
        }
        Listing::Unreads {
            channel_ids,
            collapsed_threads,
        } => {
            let posts = cached_unreads(conn, channel_ids, *collapsed_threads)?;
            return Ok(ChangeSet::Listing {
                listing,
                posts: Arc::from(posts),
            });
        }
        Listing::EditHistory { .. } => {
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

/// The archived channels among those `posts` are in, from the cache or, for
/// one it lacks, `fetched`.
fn archived_among(
    conn: &Db,
    posts: &[Post],
    fetched: &[matty_api::models::Channel],
) -> Result<Vec<matty_api::models::Channel>, StoreError> {
    let mut archived: Vec<matty_api::models::Channel> = Vec::new();
    for post in posts {
        if archived.iter().any(|channel| channel.id == post.channel_id) {
            continue;
        }
        let channel = match sidebar::channel(conn, &post.channel_id)? {
            Some(channel) => Some(channel),
            None => fetched
                .iter()
                .find(|channel| channel.id == post.channel_id)
                .cloned(),
        };
        if let Some(channel) = channel.filter(|channel| channel.delete_at != 0) {
            archived.push(channel);
        }
    }
    Ok(archived)
}

/// A message search answered from the cache: every word (as the start of
/// a word) and "quoted phrase" must be in the post, `-word` must not be,
/// `from:`, `in:`, `on:`, `before:` and `after:` narrow it to people,
/// channels and dates, and a `-` in front of one leaves those out.
struct CachedSearch {
    id: u64,
    by: Answered,
    /// Whether the next page would come from here too.
    pages: bool,
    /// The team to search; `None` for every one.
    team_id: Option<String>,
    /// The search as typed.
    asked: String,
    /// It tidied, as the server gets it.
    terms: String,
    time_zone_offset: i32,
    page: u32,
}

impl CachedSearch {
    /// The page it finds, or `None` when nothing matches and the server is
    /// still to answer.
    fn run(self, conn: &Db) -> Result<Option<ChangeSet>, StoreError> {
        let posts = self.posts(conn)?;
        if posts.is_empty() && self.by == Answered::CacheFirst {
            return Ok(None);
        }
        let archived = archived_among(conn, &posts, &[])?;
        Ok(Some(ChangeSet::Search {
            id: self.id,
            by: self.by,
            terms: self.asked,
            page: self.page,
            more: self.pages && posts.len() == SEARCH_PAGE as usize,
            posts: Arc::from(posts),
            files: Arc::default(),
            archived: Arc::from(archived),
        }))
    }

    fn posts(&self, conn: &Db) -> Result<Vec<Post>, StoreError> {
        let mut words = Vec::new();
        let mut without = Vec::new();
        // The people, channels and days to keep to, and those to leave out.
        // One the cache does not know is empty, and matches nothing.
        let mut from = Vec::new();
        let mut within = Vec::new();
        let mut on = Vec::new();
        let mut not_from = Vec::new();
        let mut not_in = Vec::new();
        let mut not_on = Vec::new();
        let mut rest = self.terms.as_str();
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
                continue;
            }
            let (left_out, bare) = match token.strip_prefix('-') {
                Some(bare) => (true, bare),
                None => (false, token.as_str()),
            };
            if let Some(name) = bare.strip_prefix("from:") {
                let user = sidebar::user_by_username(conn, name.trim_start_matches('@'))?;
                let list = if left_out { &mut not_from } else { &mut from };
                list.push(user.map(|user| user.id).unwrap_or_default());
            } else if let Some(name) = bare.strip_prefix("in:") {
                let list = if left_out { &mut not_in } else { &mut within };
                let name = name.trim_start_matches('~');
                let team = self.team_id.as_deref();
                list.extend(sidebar::channels_named(conn, team, name)?);
                // An unknown one still narrows the search, to nothing.
                list.push(String::new());
            } else if let Some(days) = days(bare, self.time_zone_offset) {
                if left_out { &mut not_on } else { &mut on }.push(days);
            } else if left_out {
                if !bare.is_empty() {
                    without.push(bare.to_owned());
                }
            } else if !token.is_empty() {
                words.push(token);
            }
        }
        if words.is_empty() && from.is_empty() && within.is_empty() && on.is_empty() {
            return Ok(Vec::new());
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
        let keeps = |list: &[String], id: &str| list.is_empty() || list.iter().any(|one| one == id);
        let leaves_out = |list: &[String], id: &str| list.iter().any(|one| one == id);
        let matches = |post: &posts::Scanned<'_>| {
            // The server does not search "Ada joined the channel" either.
            if post.kind.starts_with("system_")
                || !keeps(&from, post.user_id)
                || !keeps(&within, post.channel_id)
                || leaves_out(&not_from, post.user_id)
                || leaves_out(&not_in, post.channel_id)
                || !on.iter().all(|days| days.contains(&post.create_at))
                || not_on.iter().any(|days| days.contains(&post.create_at))
            {
                return false;
            }
            if words.is_empty() && without.is_empty() {
                return true;
            }
            let text = post.message.to_lowercase();
            words.iter().all(|word| holds(&text, word))
                && !without.iter().any(|word| holds(&text, word))
        };
        let per_page = SEARCH_PAGE as usize;
        let skip = self.page as usize * per_page;
        let mut found = posts::find(conn, self.team_id.as_deref(), skip, per_page, matches)?;
        posts::with_followed_threads(conn, &mut found)?;
        Ok(found)
    }
}

/// The times, in milliseconds, that `on:`, `before:` or `after:` a day
/// means `offset` seconds from UTC; none for something that is no day.
/// `None` for any other word.
fn days(word: &str, offset: i32) -> Option<std::ops::Range<i64>> {
    let (which, day) = word.split_once(':')?;
    if !matches!(which, "on" | "before" | "after") {
        return None;
    }
    let start = |day: jiff::civil::Date| -> Option<i64> {
        let midnight = day.to_datetime(jiff::civil::Time::midnight());
        let offset = jiff::tz::Offset::from_seconds(offset).ok()?;
        Some(offset.to_timestamp(midnight).ok()?.as_millisecond())
    };
    let bounds = || {
        let mut parts = day.splitn(3, '-');
        let year = parts.next()?.parse().ok()?;
        let month = parts.next()?.parse().ok()?;
        let day = parts.next()?.parse().ok()?;
        let day = jiff::civil::Date::new(year, month, day).ok()?;
        Some((start(day)?, start(day.tomorrow().ok()?)?))
    };
    Some(match (which, bounds()) {
        (_, None) => 0..0,
        ("on", Some((start, end))) => start..end,
        ("before", Some((start, _))) => i64::MIN..start,
        (_, Some((_, end))) => end..i64::MAX,
    })
}

/// How many recent mentions the cache lists, as a page of the server's
/// search would.
const CACHED_MENTIONS: usize = crate::LISTING_PAGE as usize;

/// The unread digest from the cache: channel by channel, in the digest's
/// order, the first few posts after the user last viewed each one, oldest
/// first, as [`crate::commands`] asks the server for them.
fn cached_unreads(
    conn: &Db,
    channel_ids: &[String],
    collapsed_threads: bool,
) -> Result<Vec<Post>, StoreError> {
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
    store: &Store,
    user_id: &str,
    mode: UnreadMode,
    fetched: &HashMap<String, Vec<Post>>,
) -> muted::Split {
    let conn = store.conn();
    let me = match sidebar::users(conn, &[user_id.to_owned()]) {
        Ok(mut users) if !users.is_empty() => users.swap_remove(0),
        Ok(_) => return muted::Split::default(),
        Err(error) => {
            tracing::error!(%error, "could not read the user");
            return muted::Split::default();
        }
    };
    store
        .muted_mentions(user_id, mode)
        .and_then(|channels| muted::split(conn, &me, mode, channels, fetched))
        .unwrap_or_else(|error| {
            tracing::error!(%error, "could not read muted channels' mentions");
            muted::Split::default()
        })
}

pub(crate) fn cached_crt(conn: &Db) -> Result<bool, StoreError> {
    Ok(posts::cursor(conn, CRT_KEY)?.as_deref() == Some("1"))
}

fn unread_mode(conn: &Db) -> UnreadMode {
    match cached_crt(conn) {
        Ok(true) => UnreadMode::CollapsedThreads,
        _ => UnreadMode::AllPosts,
    }
}

/// Whether the user closed `channel`, a direct or group conversation.
fn is_closed(conn: &Db, channel: &Channel, me: &str) -> Result<bool, StoreError> {
    match sidebar::show_preference(&channel.kind, &channel.id, &channel.name, me) {
        Some((category, name)) => {
            Ok(sidebar::preference(conn, category, &name)?.as_deref() == Some("false"))
        }
        None => Ok(false),
    }
}

/// Stores that a direct or group conversation is shown or closed, and
/// returns the preference to save; `None` for another channel.
fn show_conversation(
    conn: &Db,
    channel: &Channel,
    me: &str,
    show: bool,
) -> Result<Option<Preference>, StoreError> {
    let Some((category, name)) =
        sidebar::show_preference(&channel.kind, &channel.id, &channel.name, me)
    else {
        return Ok(None);
    };
    let preference = Preference {
        user_id: me.to_owned(),
        category: category.into(),
        name,
        value: show.to_string(),
    };
    sidebar::upsert_preferences(conn, std::slice::from_ref(&preference))?;
    Ok(Some(preference))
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

pub(crate) fn cached_team_ids(conn: &Db) -> Result<Vec<String>, StoreError> {
    let mut statement = conn.prepare_cached("SELECT id FROM teams WHERE delete_at = 0")?;
    let ids = statement
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

/// A `since` cursor's time.
fn since(conn: &Db, key: &str) -> Result<Option<i64>, StoreError> {
    Ok(posts::cursor(conn, key)?.and_then(|value| value.parse().ok()))
}

/// A channel the cache never held starts with its first page, which is about
/// to be fetched: nothing older is missing.
fn first_page(conn: &Db, catch_ups: &mut CatchUps, channel_id: &str) {
    if matches!(since(conn, &posts::channel_since_key(channel_id)), Ok(None)) {
        catch_ups.ask(channel_id);
    }
}

/// Moves a channel's cursor to a live event about `post`, if the channel has
/// all that came before it. Until then the cursor waits: past the event, the
/// catch-up would not find what was missed.
fn note_event(
    conn: &Db,
    post: &Post,
    session: Option<&mut Session>,
    dirty: &mut Dirty,
) -> Result<(), StoreError> {
    if let Some(session) = session
        && !session.catch_ups.caught_up(&post.channel_id)
    {
        // Without a cursor, a page on its way may not hold this event, and
        // the cursor is that page's to set.
        if session.catch_ups.asked(&post.channel_id)
            || since(conn, &posts::channel_since_key(&post.channel_id))?.is_some()
        {
            let spread = session.user_id.bytes().map(usize::from).sum();
            if session.catch_ups.event(&post.channel_id, spread) {
                dirty.catch_up.insert(post.channel_id.clone());
            }
            return Ok(());
        }
        // The first the cache has of it.
        let gap = session.catch_ups.gap;
        session.catch_ups.answered(&post.channel_id, gap);
    }
    posts::note_seen(conn, post)
}

fn newest_posts(conn: &Db) -> Result<HashMap<String, i64>, StoreError> {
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
            Some(post) => sidebar::channel(db, &post.channel_id)?.map(|channel| LinkAnswer::Post {
                channel: Arc::new(channel),
                root_id: post.root_id,
            }),
            None => None,
        },
        LinkQuery::Channel { team_id, name } => sidebar::channel_by_name(db, team_id, name)?
            .map(|channel| LinkAnswer::Channel(Arc::new(channel))),
        LinkQuery::User { username } => {
            sidebar::user_by_username(db, username)?.map(|user| LinkAnswer::User(Arc::new(user)))
        }
    })
}

/// How often statuses are asked for again: the official web app's
/// `STATUS_INTERVAL`.
const STATUS_POLL: Duration = Duration::from_secs(60);

/// The categories of account preferences Preferences mirrors (#156, #157),
/// the user's Mattermost themes (#214), and the sidebar's settings, such
/// as how many direct messages to show (#619), recent custom statuses,
/// whether to go back to Online at sign-in, when timed mutes end, who gets
/// through Do not disturb, and saved replies.
const ACCOUNT_CATEGORIES: [&str; 27] = [
    "display_settings",
    "notifications",
    "advanced_settings",
    "theme",
    "sidebar_settings",
    "custom_status",
    "auto_reset_manual_status",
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

/// Whether link previews show: the server's `EnableLinkPreviews`, then the
/// user's `display_settings/link_previews`, on unless set to "false".
pub(crate) fn link_previews(enabled: bool, preferences: &[Preference]) -> bool {
    enabled
        && !preferences.iter().any(|p| {
            p.category == "display_settings" && p.name == "link_previews" && p.value == "false"
        })
}

/// What came back, with its type or `untyped`; nothing when the cached copy
/// is still current.
fn fresh(fetched: Fetched, untyped: &str) -> Option<(Bytes, String)> {
    match fetched {
        Fetched::Fresh {
            bytes,
            content_type,
            ..
        } => Some((bytes, content_type.unwrap_or_else(|| untyped.into()))),
        Fetched::NotModified => None,
    }
}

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
pub(crate) const HISTORY_PAGE: u32 = 60;

/// The most posts an open channel's snapshot holds, about ten pages around
/// the reader (#786): enough to scroll through, few enough that a long
/// read back through history does not pile up in memory.
const LOADED_POSTS: usize = 10 * HISTORY_PAGE as usize;

/// Replies per page of a long thread (#122).
const THREAD_PAGE: u32 = 50;

/// Followed threads per page of the Threads list (#122).
const THREADS_PAGE: u32 = 25;

/// How many threads [`Command::PrepareThread`] keeps before it forgets them
/// all: a thread that then opens asks for its page again.
const PREPARED_THREADS: usize = 64;

/// How long an open thread does without asking again for the page that
/// [`Command::PrepareThread`] fetched. The socket's events keep the page
/// current meanwhile.
const PREPARED_FOR: Duration = Duration::from_secs(60);

/// A thread of [`Command::PrepareThread`].
struct PreparedThread {
    /// [`CatchUps::gap`] when its page was asked for: events missed since
    /// are not in it.
    gap: u64,
    asked_at: Instant,
    /// Once the page came.
    pages: Option<ThreadPages>,
}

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
    /// The last older page failed, or the first with nothing cached.
    failed: bool,
    /// The server has no root (404), as after a data retention policy
    /// removed it: the thread shows a stand-in root and takes no replies.
    root_gone: bool,
}

/// Stands in for a thread root the server no longer has, in `reply`'s
/// channel, as the web app's fake deleted parent does.
fn gone_root(root_id: &str, reply: Option<&Post>) -> Post {
    Post {
        id: root_id.to_owned(),
        channel_id: reply
            .map(|reply| reply.channel_id.clone())
            .unwrap_or_default(),
        create_at: reply.map_or_else(posts::now_ms, |reply| reply.create_at),
        kind: Post::ROOT_GONE.to_owned(),
        ..Post::default()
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
    /// The server has answered since the connection came up.
    answered: bool,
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

/// A file on its way to the server.
#[derive(Debug)]
struct Uploading {
    task: JoinHandle<()>,
    moved: outbox::Moved,
}

impl Uploading {
    /// Whether it has got no further for a while. Browsers don't say how far
    /// it is.
    fn is_still(&self) -> bool {
        !cfg!(target_family = "wasm") && self.still_for() >= self.limit()
    }

    fn still_for(&self) -> Duration {
        let moved = self.moved.lock().unwrap_or_else(|error| error.into_inner());
        moved.0.elapsed()
    }

    /// How long it may stand still: longer once all of it was handed over.
    fn limit(&self) -> Duration {
        let moved = self.moved.lock().unwrap_or_else(|error| error.into_inner());
        if moved.1 { STILL_FOR_SENT } else { STILL_FOR }
    }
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

/// The page asked for from the posts [`trim_timestamps`] dropped, when the store
/// still has them: `Some(true)` when it reached the newest post,
/// `Some(false)` for any other page served, `None` when the server must
/// answer.
fn stored_page(
    conn: &rusqlite::Connection,
    channel_id: &str,
    history: &mut History,
    window: &[Post],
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
fn give_up(floors: &mut HashMap<String, i64>, channel_id: &str, history: &History) {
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
/// `floor` (see `Engine::floors`), and those not sent yet.
fn snapshot(
    conn: &rusqlite::Connection,
    channel_id: &str,
    history: Option<&History>,
    floor: Option<i64>,
    roots_only: bool,
) -> Result<Vec<Post>, StoreError> {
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
                // One not sent yet is no part of the server's history.
                posts.retain(|post| post.create_at > floor || post.id == post.pending_post_id);
            }
            Ok(posts)
        }
    }
}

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

/// The writes that move `channel_ids` to the top of `target`: the category
/// with them first, and every other category of its team that holds one
/// of them without it, as the web app moves a channel
/// (`addChannelToCategory`).
fn move_writes(
    tx: &Db,
    me: Option<&str>,
    mut target: SidebarCategory,
    channel_ids: &[String],
) -> Result<Vec<Write>, StoreError> {
    let target_id = target.id.clone();
    let team_id = target.team_id.clone();
    let mut writes = Vec::new();
    target.channel_ids.retain(|id| !channel_ids.contains(id));
    target.channel_ids.splice(0..0, channel_ids.iter().cloned());
    writes.push(category_write(me, target));
    // The server leaves the channel where it was too when it moves into a
    // built-in category, so the one it leaves is written without it, as
    // the web app does.
    for id in sidebar::category_order(tx, &team_id)? {
        if id == target_id {
            continue;
        }
        if let Some(mut other) = sidebar::category(tx, &id)?
            && other.channel_ids.iter().any(|id| channel_ids.contains(id))
        {
            other.channel_ids.retain(|id| !channel_ids.contains(id));
            writes.push(category_write(me, other));
        }
    }
    Ok(writes)
}

/// The writes that put `channel` in Favorites, or take it out, in each
/// team that lists it: one for a channel, every one for a direct or group
/// message, which shows under them all.
fn favorite_writes(
    tx: &Db,
    me: Option<&str>,
    channel: &Channel,
    favorite: bool,
) -> Result<Vec<Write>, StoreError> {
    let mut writes = Vec::new();
    for team_id in teams_of(tx, channel)? {
        writes.extend(team_favorite_writes(tx, me, &team_id, channel, favorite)?);
    }
    Ok(writes)
}

/// [`favorite_writes`] for one team.
/// In: first in Favorites and out of the folder it sat in. Out: Favorites
/// is written without it, and it goes to the end of the category its kind
/// lives in only when no other category holds it, so one a folder holds
/// as well, as favoriting used to leave it, stays there (#2463).
fn team_favorite_writes(
    tx: &Db,
    me: Option<&str>,
    team_id: &str,
    channel: &Channel,
    favorite: bool,
) -> Result<Vec<Write>, StoreError> {
    let home_kind = if matches!(channel.kind.as_str(), "D" | "G") {
        "direct_messages"
    } else {
        "channels"
    };
    let mut favorites = None;
    let mut home = None;
    let mut others = Vec::new();
    for id in sidebar::category_order(tx, team_id)? {
        let Some(category) = sidebar::category(tx, &id)? else {
            continue;
        };
        if category.kind != "favorites" && category.channel_ids.contains(&channel.id) {
            others.push(category.id.clone());
        }
        match category.kind.as_str() {
            "favorites" => favorites = Some(category),
            kind if kind == home_kind => home = Some(category),
            _ => {}
        }
    }
    if favorite {
        let Some(favorites) = favorites else {
            return Ok(Vec::new());
        };
        // Already first in Favorites and nowhere else: nothing to write.
        if favorites.channel_ids.first() == Some(&channel.id) && others.is_empty() {
            return Ok(Vec::new());
        }
        return move_writes(tx, me, favorites, std::slice::from_ref(&channel.id));
    }
    let mut writes = Vec::new();
    if let Some(mut favorites) = favorites
        && favorites.channel_ids.contains(&channel.id)
    {
        favorites.channel_ids.retain(|id| id != &channel.id);
        writes.push(category_write(me, favorites));
    }
    if others.is_empty()
        && let Some(mut home) = home
    {
        home.channel_ids.retain(|id| id != &channel.id);
        home.channel_ids.push(channel.id.clone());
        writes.push(category_write(me, home));
    }
    Ok(writes)
}

/// The teams whose categories hold `channel`: its own, or for a direct or
/// group message, which has none, each team with a category that lists it.
fn teams_of(tx: &Db, channel: &Channel) -> Result<Vec<String>, StoreError> {
    if !channel.team_id.is_empty() {
        return Ok(vec![channel.team_id.clone()]);
    }
    let mut teams = Vec::new();
    for category in sidebar::categories_with_channel(tx, &channel.id)? {
        if !teams.contains(&category.team_id) {
            teams.push(category.team_id);
        }
    }
    Ok(teams)
}

/// Saves `category` back to the server as the user's (`me`).
fn category_write(me: Option<&str>, mut category: SidebarCategory) -> Write {
    category.user_id = me.unwrap_or_default().to_owned();
    Write::UpdateCategory {
        team_id: category.team_id.clone(),
        category: Box::new(category),
    }
}

/// The cached roots of the replies in `window` that it does not hold.
fn reply_roots(conn: &rusqlite::Connection, window: &[Post]) -> Result<Vec<Post>, StoreError> {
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

fn owned_by(user_id: &str, preferences: Vec<Preference>) -> Vec<Preference> {
    let own = |preference| Preference {
        user_id: user_id.to_owned(),
        ..preference
    };
    preferences.into_iter().map(own).collect()
}

fn send_after(loaded: &mpsc::UnboundedSender<Loaded>, wait: Duration, message: Loaded) {
    let loaded = loaded.clone();
    matty_api::rt::spawn(async move {
        matty_api::rt::sleep(wait).await;
        // The engine is gone once the receiver is: nothing waits for it.
        loaded.send(message).ok();
    });
}

/// Whether the send is on its way to the server now, given each channel's
/// send in flight.
fn in_flight(sending: &HashMap<String, String>, pending_post_id: &str) -> bool {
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
fn peek_posts(conn: &Db, channel_id: &str) -> Result<Vec<Post>, StoreError> {
    let roots_only = cached_crt(conn)?;
    posts::posts_window(conn, channel_id, Window::Latest, PEEK_POSTS, roots_only)
}

/// Cached posts in `team_id`'s channels and in direct and group messages
/// that hold any of `terms`, read as the notifications read them, newest
/// first: Recent mentions offline.
fn mentioning(
    conn: &Db,
    team_id: &str,
    terms: &[&str],
    skip: usize,
    limit: usize,
) -> Result<Vec<Post>, StoreError> {
    posts::find(conn, Some(team_id), skip, limit, |post| {
        let message = matty_notify::mention::without_code(post.message);
        terms
            .iter()
            .any(|term| matty_notify::mention::has_word(&message, term))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn send(engine: &mut Engine, commands: impl IntoIterator<Item = Command>) {
        let mut commands = commands.into_iter().map(Message::Command).collect();
        let mut dirty = Dirty::default();
        engine
            .apply(&mut commands, &mut Vec::new(), &mut dirty)
            .unwrap();
    }

    fn write(engine: &mut Engine, loaded: Loaded) {
        engine.write_loaded(loaded, &mut Dirty::default()).unwrap();
    }

    /// An engine with an empty cache, its session just started.
    fn connecting() -> Engine {
        let mut engine = Engine::new(Store::open_in_memory().unwrap());
        let client = Client::new("http://localhost:8065").unwrap();
        send(&mut engine, [Command::Connect { client }]);
        engine
    }

    fn socket(state: ConnectionState) -> Loaded {
        Loaded::Ws(WsSignal::State(state))
    }

    fn connected(id: &str) -> Loaded {
        socket(ConnectionState::Connected {
            connection_id: id.into(),
        })
    }

    /// A message written after an outage does not wait out the backoff, nor
    /// does a channel opened then; what goes on by itself changes nothing.
    #[tokio::test(start_paused = true)]
    async fn sending_and_opening_a_channel_redial_a_lost_socket() {
        use matty_api::ws::{Backoff, Dialed, Dialer, Jitter, Resume, WsClient};
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct Down(Arc<AtomicUsize>);
        impl Dialer for Down {
            fn dial(&self, _: Option<Resume>) -> matty_api::rt::BoxFuture<'static, Dialed> {
                self.0.fetch_add(1, Ordering::Relaxed);
                Box::pin(async { Err(matty_api::ApiError::Network("down".into())) })
            }
        }
        struct Longest;
        impl Jitter for Longest {
            fn unit(&self) -> f64 {
                1.0
            }
        }

        let mut engine = connecting();
        engine.me = Some("me".into());
        let dials = Arc::new(AtomicUsize::new(0));
        let backoff = Backoff {
            base: Duration::from_secs(3600),
            cap: Duration::from_secs(3600),
            ..Backoff::default()
        };
        let (socket, _signals) = WsClient::start(Down(dials.clone()), backoff, Longest);
        engine.session.as_mut().unwrap().socket = socket;
        let dialed = async || {
            tokio::time::sleep(Duration::from_secs(10)).await;
            dials.swap(0, Ordering::Relaxed)
        };
        assert_eq!(dialed().await, 1);
        let open = || Command::OpenChannel {
            channel_id: "c1".into(),
        };
        let post = |id: &str| Command::SendPost {
            pending_post_id: id.into(),
            channel_id: "c1".into(),
            root_id: String::new(),
            message: "hello".into(),
            file_ids: Vec::new(),
            local_files: Vec::new(),
            props: Default::default(),
            priority: None,
            kind: String::new(),
        };
        send(&mut engine, [open()]);
        assert_eq!(dialed().await, 1);
        send(&mut engine, [post("me:1")]);
        assert_eq!(dialed().await, 1);
        send(&mut engine, [post("me:2"), open(), post("me:3"), open()]);
        assert_eq!(dialed().await, 1, "all of them share a dial");

        let left = Command::CloseChannel {
            channel_id: "c1".into(),
        };
        send(&mut engine, [Command::ShowCache, left]);
        assert_eq!(dialed().await, 0);
        send(&mut engine, [Command::CheckConnection]);
        assert_eq!(dialed().await, 1, "there is none to check");
    }

    /// What the server answers for the user `me` with these preferences.
    fn account(preferences: Vec<Preference>) -> Loaded {
        let config = std::collections::HashMap::from([("Version".to_owned(), "11.0.0".into())]);
        let capabilities = ServerCapabilities::from_old_format(&config, &Default::default());
        Loaded::Account {
            me: Box::new(User {
                id: "me".into(),
                ..User::default()
            }),
            capabilities: Box::new(capabilities.unwrap()),
            preferences,
            teams: Vec::new(),
        }
    }

    /// A closed conversation shows again when it is opened, also when the
    /// server does not know yet.
    #[tokio::test]
    async fn a_closed_conversation_opened_before_the_load_stays() {
        let mut engine = connecting();
        engine.me = Some("me".into());
        let conn = engine.store.conn();
        let direct = Channel {
            id: "d1".into(),
            kind: "D".into(),
            name: "me__ada".into(),
            ..Channel::default()
        };
        sidebar::upsert_channels(conn, std::slice::from_ref(&direct)).unwrap();
        let closed = show_conversation(conn, &direct, "me", false).unwrap();
        let open = Command::OpenChannel {
            channel_id: "d1".into(),
        };
        send(&mut engine, [open]);
        write(&mut engine, account(closed.into_iter().collect()));
        assert!(!is_closed(engine.store.conn(), &direct, "me").unwrap());
        let told = "direct_channel_show\nada";
        assert!(engine.changed_preferences.contains(told));
    }

    /// The account's load can answer from before a preference changed here
    /// was saved; what went on another device still goes.
    #[tokio::test]
    async fn a_preference_changed_here_outlasts_an_older_answer() {
        let mut engine = connecting();
        let preference = |name: &str| Preference {
            user_id: "me".into(),
            category: "display_settings".into(),
            name: name.into(),
            value: "true".into(),
        };
        write(&mut engine, account(vec![preference("elsewhere")]));
        let preferences = vec![preference("here")];
        send(&mut engine, [Command::SetPreferences { preferences }]);
        write(&mut engine, account(Vec::new()));
        let kept = all_preferences(engine.store.conn()).unwrap();
        let names: Vec<&str> = kept.iter().map(|one| one.name.as_str()).collect();
        assert_eq!(names, ["here"]);
    }

    /// A channel's counts that came while none of its threads was open wait
    /// for the next one: its reply box says when guests read it.
    #[tokio::test]
    async fn a_thread_opens_with_counts_that_came_before_it() {
        let guests = |dirty: &Dirty| {
            dirty.direct.iter().find_map(|change| match change {
                ChangeSet::Stats(stats) => Some(stats.guest_count),
                _ => None,
            })
        };
        let counted = || {
            Loaded::Stats(ChannelStats {
                channel_id: "c1".into(),
                guest_count: 2,
                ..Default::default()
            })
        };
        let root = Post {
            id: "root".into(),
            channel_id: "c1".into(),
            create_at: 1,
            ..Post::default()
        };
        let open = || {
            let root_id = "root".into();
            Message::Command(Command::OpenThread { root_id })
        };

        // The root is in the cache: at once.
        let mut engine = connecting();
        posts::insert_posts(engine.store.conn(), std::slice::from_ref(&root)).unwrap();
        write(&mut engine, counted());
        let mut dirty = Dirty::default();
        engine
            .apply(&mut vec![open()], &mut Vec::new(), &mut dirty)
            .unwrap();
        assert_eq!(guests(&dirty), Some(2));

        // Only the server knows the root's channel: once it answers.
        let mut engine = connecting();
        write(&mut engine, counted());
        let mut dirty = Dirty::default();
        engine
            .apply(&mut vec![open()], &mut Vec::new(), &mut dirty)
            .unwrap();
        assert_eq!(guests(&dirty), None);
        let thread = Loaded::Thread {
            root_id: "root".into(),
            posts: Some(matty_api::models::PostList {
                posts: [(root.id.clone(), root)].into(),
                ..Default::default()
            }),
            older: false,
            gone: false,
        };
        engine.write_loaded(thread, &mut dirty).unwrap();
        assert_eq!(guests(&dirty), Some(2));
    }

    /// A thread fetched before it opens is not asked for again when it
    /// does, unless events were missed in between, and pages on from there.
    #[tokio::test]
    async fn a_prepared_thread_opens_on_the_page_it_has() {
        let post = |id: &str, root: &str, at| Post {
            id: id.into(),
            channel_id: "c1".into(),
            root_id: root.into(),
            create_at: at,
            ..Post::default()
        };
        let root_id = || "root".to_owned();
        for missed in [false, true] {
            let mut engine = connecting();
            let session = engine.session.as_mut().unwrap();
            session.user_id = "me".into();
            session.online = true;
            // Cached from before, with a gap after it.
            posts::insert_posts(engine.store.conn(), &[post("old", "root", 2)]).unwrap();

            send(&mut engine, [Command::PrepareThread { root_id: root_id() }]);
            assert!(engine.fetching.contains("thread/root"));
            let mut dirty = Dirty::default();
            let page = [post("root", "", 1), post("new", "root", 9)];
            let answer = Loaded::Thread {
                root_id: root_id(),
                posts: Some(matty_api::models::PostList {
                    posts: page.map(|post| (post.id.clone(), post)).into(),
                    has_next: true,
                    ..Default::default()
                }),
                older: false,
                gone: false,
            };
            engine.write_loaded(answer, &mut dirty).unwrap();
            assert!(dirty.prepared.contains("root"));

            if missed {
                engine.session.as_mut().unwrap().catch_ups.missed();
            }
            send(&mut engine, [Command::OpenThread { root_id: root_id() }]);
            assert_eq!(engine.fetching.contains("thread/root"), missed);
            let floor = engine.thread_pages["root"].floor.clone();
            assert_eq!(floor, Some((9, "new".into())));
        }
    }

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
        send(
            &mut engine,
            events.map(|event| Command::Event(Box::new(event))),
        );
        let cursor = posts::cursor(engine.store.conn(), &posts::channel_since_key("c1")).unwrap();

        // Then the fetch answers, from before both.
        let stale = [
            post("edited", "@here old text"),
            post("deleted", "@here gone soon"),
        ];
        let fetched = Loaded::UnreadPosts {
            channel_id: "c1".into(),
            posts: PostList {
                order: stale.iter().map(|p| p.id.clone()).collect(),
                posts: stale.into_iter().map(|p| (p.id.clone(), p)).collect(),
                ..PostList::default()
            },
        };
        write(&mut engine, fetched);
        let conn = engine.store.conn();
        let stored = |id: &str| posts::post(conn, id).unwrap().unwrap();
        assert_eq!(stored("edited").message, "fixed, no mention");
        assert_ne!(stored("deleted").delete_at, 0, "still deleted");
        assert_eq!(
            posts::cursor(conn, &posts::channel_since_key("c1")).unwrap(),
            cursor
        );
        // Counting goes by the store's copies: neither still says @here.
        let split = split_muted(
            &engine.store,
            "me",
            UnreadMode::AllPosts,
            &engine.muted_posts,
        );
        assert_eq!(split.wide_in("c1"), 0);
    }

    /// Another connection holds the database: the messages to send wait,
    /// first in their batch and then on their own, and none is lost.
    #[tokio::test]
    async fn a_send_waits_for_a_locked_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("account.sqlite");
        let mut other = Store::open(&path).unwrap();
        let mut engine = Engine::new(Store::open(&path).unwrap());
        engine.store.conn().busy_timeout(Duration::ZERO).unwrap();
        engine.me = Some("me".into());
        let send = Command::SendPost {
            pending_post_id: String::new(),
            channel_id: "c1".into(),
            root_id: String::new(),
            message: "hello".into(),
            file_ids: Vec::new(),
            local_files: Vec::new(),
            props: Default::default(),
            priority: None,
            kind: String::new(),
        };
        let mut dirty = Dirty::default();
        let lock = other.write().unwrap();
        let mut batch = vec![Message::Command(send.clone())];
        engine.apply_batch(&mut batch, &mut dirty);
        assert_eq!(batch.len(), 1, "still to be applied");
        engine.unstored.push(send);
        engine.write_loaded(Loaded::StoreAgain, &mut dirty).unwrap();
        assert_eq!(engine.unstored.len(), 1, "still to be applied");
        drop(lock);
        engine.write_loaded(Loaded::StoreAgain, &mut dirty).unwrap();
        assert!(engine.unstored.is_empty());
        let queued = queue::for_channel(engine.store.conn(), "c1").unwrap();
        assert_eq!(queued.len(), 1);
    }

    /// The store refuses a run of live events: they are fetched again.
    #[tokio::test]
    async fn events_that_could_not_be_stored_are_caught_up() {
        let mut engine = Engine::new(Store::open_in_memory().unwrap());
        let full = "CREATE TRIGGER full BEFORE INSERT ON posts
                    BEGIN SELECT RAISE(ABORT, 'disk full'); END";
        engine.store.conn().execute_batch(full).unwrap();
        let posted = matty_api::ws::Posted {
            post: Post {
                id: "p1".into(),
                channel_id: "c1".into(),
                create_at: 1,
                ..Post::default()
            },
            ..Default::default()
        };
        let mut dirty = Dirty::default();
        engine.write_events(vec![WsEvent::Posted(Box::new(posted))], &mut dirty);
        assert!(dirty.resync);
    }

    /// c1 on screen, starting over after a long gap from the page p8 and p9,
    /// which brings the old root of the reply p9.
    fn starts_over(engine: &mut Engine, dirty: &mut Dirty) {
        engine.open_channels.insert("c1".into());
        let post = |id: &str, root: &str, at: i64| Post {
            id: id.into(),
            channel_id: "c1".into(),
            root_id: root.into(),
            create_at: at,
            update_at: at,
            ..Post::default()
        };
        let page = [
            post("root", "", 10),
            post("p8", "", 800),
            post("p9", "root", 900),
        ];
        let reset = Loaded::Reset {
            channel_id: "c1".into(),
            posts: matty_api::models::PostList {
                order: vec!["p9".into(), "p8".into()],
                posts: page.into_iter().map(|p| (p.id.clone(), p)).collect(),
                prev_post_id: "p7".into(),
                ..Default::default()
            },
            since: None,
            newest: 0,
            gap: 0,
        };
        engine.write_loaded(reset, dirty).unwrap();
    }

    /// The stretch of history on screen goes with the posts it was made of.
    #[tokio::test]
    async fn a_channel_that_starts_over_leaves_its_history_window() {
        let mut engine = Engine::new(Store::open_in_memory().unwrap());
        let away = History {
            anchor: Some((10, 20)),
            at_start: true,
            ..History::default()
        };
        engine.history.insert("c1".into(), away);
        let mut dirty = Dirty::default();
        starts_over(&mut engine, &mut dirty);
        assert!(engine.history.is_empty());
        assert!(dirty.direct.iter().any(|change| matches!(
            change,
            ChangeSet::History {
                at_start: false,
                at_end: true,
                ..
            }
        )));
    }

    /// The old root is stored, but not shown right above today's messages as
    /// if nothing came between.
    #[tokio::test]
    async fn a_channel_that_starts_over_leaves_out_an_old_root() {
        let mut engine = Engine::new(Store::open_in_memory().unwrap());
        starts_over(&mut engine, &mut Dirty::default());
        let floor = engine.floors.get("c1").copied();
        let shown = snapshot(engine.store.conn(), "c1", None, floor, false).unwrap();
        let ids: Vec<&str> = shown.iter().map(|post| post.id.as_str()).collect();
        assert_eq!(ids, ["p8", "p9"]);
    }

    /// The Threads list shows a thread by its first message, so that stays,
    /// out of the channel until older pages reach it. A message that could
    /// not be sent stays in sight.
    #[tokio::test]
    async fn a_channel_that_starts_over_keeps_followed_threads() {
        let mut engine = Engine::new(Store::open_in_memory().unwrap());
        let post = |id: &str, at: i64| Post {
            id: id.into(),
            channel_id: "c1".into(),
            create_at: at,
            update_at: at,
            ..Post::default()
        };
        let conn = engine.store.conn();
        let thread = matty_api::models::UserThread {
            id: "followed".into(),
            reply_count: 1,
            post: post("followed", 5),
            ..Default::default()
        };
        posts::upsert_threads(conn, "t1", &[thread]).unwrap();
        let unsent = Post {
            pending_post_id: "me:1".into(),
            message: "not sent".into(),
            ..post("me:1", 20)
        };
        posts::insert_posts(conn, &[post("old", 6), unsent]).unwrap();
        let queued = matty_store::outbox::Outgoing {
            pending_post_id: "me:1".into(),
            channel_id: "c1".into(),
            ..Default::default()
        };
        matty_store::outbox::push(conn, &queued).unwrap();

        let reset = Loaded::Reset {
            channel_id: "c1".into(),
            posts: matty_api::models::PostList {
                order: vec!["p9".into()],
                posts: [("p9".to_owned(), post("p9", 900))].into(),
                prev_post_id: "p8".into(),
                ..Default::default()
            },
            since: None,
            newest: 0,
            gap: 0,
        };
        engine.write_loaded(reset, &mut Dirty::default()).unwrap();
        let conn = engine.store.conn();
        assert!(posts::exists(conn, "followed").unwrap());
        assert!(!posts::exists(conn, "old").unwrap());
        let floor = engine.floors.get("c1").copied();
        let shown = snapshot(conn, "c1", None, floor, false).unwrap();
        let ids: Vec<&str> = shown.iter().map(|post| post.id.as_str()).collect();
        assert_eq!(ids, ["me:1", "p9"]);
    }

    /// What c1 shows among the latest posts, with collapsed threads.
    fn latest_roots(engine: &Engine) -> Vec<String> {
        let floor = engine.floors.get("c1").copied();
        let shown = snapshot(engine.store.conn(), "c1", None, floor, true).unwrap();
        shown.into_iter().map(|post| post.id).collect()
    }

    /// A page of c1, newest first, with `roots` its replies answer.
    fn page(
        order: &[(&str, &str, i64)],
        roots: &[(&str, i64)],
        prev: &str,
    ) -> matty_api::models::PostList {
        let post = |id: &str, root: &str, at: i64| Post {
            id: id.into(),
            channel_id: "c1".into(),
            root_id: root.into(),
            create_at: at,
            update_at: at,
            ..Post::default()
        };
        let listed = order.iter().map(|(id, root, at)| post(id, root, *at));
        let roots = roots.iter().map(|(id, at)| post(id, "", *at));
        matty_api::models::PostList {
            order: order.iter().map(|(id, ..)| (*id).to_owned()).collect(),
            posts: listed.chain(roots).map(|p| (p.id.clone(), p)).collect(),
            prev_post_id: prev.into(),
            ..Default::default()
        }
    }

    /// With collapsed threads, a page of replies to older threads alone
    /// would leave the channel empty, with nothing to scroll back from.
    #[tokio::test]
    async fn a_channel_that_starts_over_from_replies_shows_a_message() {
        let mut engine = Engine::new(Store::open_in_memory().unwrap());
        let conn = engine.store.conn();
        posts::set_cursor(conn, CRT_KEY, "1").unwrap();
        let replies = [("r2", "newer", 900), ("r1", "older", 800)];
        let reset = Loaded::Reset {
            channel_id: "c1".into(),
            posts: page(&replies, &[("older", 10), ("newer", 20)], "r0"),
            since: None,
            newest: 0,
            gap: 0,
        };
        engine.write_loaded(reset, &mut Dirty::default()).unwrap();
        assert_eq!(latest_roots(&engine), ["newer"]);
    }

    /// Over a flapping connection, a latest page can arrive after a catch-up
    /// that was asked later. In its place, the messages in between would be
    /// gone for good: the cursor is past them.
    #[tokio::test]
    async fn a_late_page_does_not_undo_a_later_catch_up() {
        let mut engine = connecting();
        let reset = |gap| Loaded::Reset {
            channel_id: "c1".into(),
            posts: page(&[("before", "", 900)], &[], ""),
            since: Some(1),
            newest: 0,
            gap,
        };
        write(
            &mut engine,
            Loaded::Since {
                channel_id: "c1".into(),
                posts: page(&[("between", "", 950), ("before", "", 900)], &[], ""),
                newest: 0,
                gap: 0,
            },
        );
        let session = engine.session.as_mut().unwrap();
        session.catch_ups.missed();
        let gap = session.catch_ups.gap;
        for (asked, asks_again) in [(gap - 1, false), (gap, true)] {
            let mut dirty = Dirty::default();
            engine.write_loaded(reset(asked), &mut dirty).unwrap();
            assert!(posts::exists(engine.store.conn(), "between").unwrap());
            assert_eq!(dirty.catch_up.contains("c1"), asks_again);
        }
    }

    /// A message deleted before the cache had it stays deleted when an answer
    /// from before that arrives late: the cursor is past the delete, so
    /// nothing would take the message away again.
    #[tokio::test]
    async fn a_late_answer_does_not_bring_a_deleted_message_back() {
        let mut engine = connecting();
        let since = |posts| Loaded::Since {
            channel_id: "c1".into(),
            posts,
            newest: 0,
            gap: 0,
        };
        let held = || page(&[("p1", "", 900)], &[], "");
        let mut deleted = held();
        let post = deleted.posts.get_mut("p1").unwrap();
        (post.update_at, post.delete_at) = (950, 950);
        write(&mut engine, since(deleted));
        write(&mut engine, since(held()));
        assert!(latest_roots(&engine).is_empty());
    }

    /// The page a channel opens on, around its first unread post, reaches
    /// further back than the one it started over from. All of it shows.
    #[tokio::test]
    async fn an_opened_page_shows_the_unread_posts_below_the_floor() {
        let mut engine = Engine::new(Store::open_in_memory().unwrap());
        let reset = Loaded::Reset {
            channel_id: "c1".into(),
            posts: page(&[("p9", "", 900)], &[], "p8"),
            since: None,
            newest: 0,
            gap: 0,
        };
        engine.write_loaded(reset, &mut Dirty::default()).unwrap();
        let opened = [("p9", "", 900), ("p8", "", 800), ("p7", "", 700)];
        let opened = Loaded::Posts {
            channel_id: "c1".into(),
            posts: page(&opened, &[], "p6"),
            gap: 0,
        };
        engine.write_loaded(opened, &mut Dirty::default()).unwrap();
        assert_eq!(latest_roots(&engine), ["p7", "p8", "p9"]);
    }

    /// A phrase among the mention keys is looked for whole.
    #[test]
    fn a_two_word_keyword_finds_the_phrase_only() {
        let store = Store::open_in_memory().unwrap();
        let channel = matty_api::models::Channel {
            id: "c1".into(),
            team_id: "t1".into(),
            ..Default::default()
        };
        sidebar::upsert_channels(store.conn(), &[channel]).unwrap();
        let post = |id: &str, message: &str, at: i64| Post {
            id: id.into(),
            channel_id: "c1".into(),
            message: message.into(),
            create_at: at,
            ..Post::default()
        };
        let said = [
            post("a", "the release is out", 1),
            post("b", "missed the train", 2),
            post("c", "the release train leaves", 3),
            post("d", "ask @ada", 4),
        ];
        posts::insert_posts(store.conn(), &said).unwrap();
        let keys = matty_notify::mention::MentionKeys {
            username: "ada".into(),
            keywords: vec!["release train".into()],
            ..Default::default()
        };
        let mentions = Listing::Mentions {
            team_id: "t1".into(),
            terms: keys.search_terms(),
            page: 0,
        };
        let ChangeSet::Listing { posts, .. } = cached_listing(store.conn(), mentions).unwrap()
        else {
            panic!("expected a listing");
        };
        let ids: Vec<&str> = posts.iter().map(|post| post.id.as_str()).collect();
        assert_eq!(ids, ["d", "c"]);
    }

    /// The other client reads a channel while a team load or channel fetch
    /// sent earlier (every reconnect's resync, a channel the cache lacked)
    /// is in flight: its membership, from before the read, lands after
    /// `multiple_channels_viewed` and must not bring the mention back.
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
        send(&mut engine, [Command::Event(Box::new(viewed))]);
        let read = sidebar::channel_member(engine.store.conn(), "c1", "me")
            .unwrap()
            .unwrap();
        assert_eq!(read.mention_count_root, 0);

        let older = Channel {
            total_msg_count: 2,
            total_msg_count_root: 2,
            ..channel
        };
        let fetched = Loaded::Channel {
            channel: Box::new(older),
            member: Some(Box::new(unread)),
        };
        write(&mut engine, fetched);
        let member = sidebar::channel_member(engine.store.conn(), "c1", "me")
            .unwrap()
            .unwrap();
        assert_eq!(
            (member.mention_count_root, member.msg_count_root),
            (0, 3),
            "the read at 100 stands"
        );
        let channel = sidebar::channel(engine.store.conn(), "c1")
            .unwrap()
            .unwrap();
        assert_eq!(channel.total_msg_count_root, 3, "and so does the message");
    }

    #[tokio::test]
    async fn a_failed_outbox_write_cannot_hide_a_reconnected_socket() {
        use ConnectionState::{Connected, Reconnecting};

        let mut engine = connecting();

        // Drive the socket signals directly, without yielding to the network.
        let lost = Reconnecting {
            attempt: 1,
            reason: "network changed".into(),
        };
        let mut dirty = Dirty::default();
        engine.write_all([connected("session"), socket(lost)].into_iter(), &mut dirty);

        // An offline send cannot record its next attempt in a read-only cache.
        let db = engine.store.conn();
        let send = Outgoing {
            channel_id: "town".into(),
            pending_post_id: "me:1".into(),
            ..Outgoing::default()
        };
        queue::push(db, &send).unwrap();
        db.pragma_update(None, "query_only", true).unwrap();
        assert!(
            engine
                .write_loaded(connected("session"), &mut dirty)
                .is_err()
        );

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

    /// A server that opens the WebSocket and never answers for the post
    /// `p1`, but says so each time it is asked for it.
    async fn silent_server() -> (Client, mpsc::UnboundedReceiver<()>) {
        use futures_util::{SinkExt as _, StreamExt as _};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let client = Client::new(url).unwrap().with_token("t");
        let (asked, asks) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let asked = asked.clone();
                tokio::spawn(async move {
                    let mut head = [0; 64];
                    let read = stream.peek(&mut head).await.unwrap_or(0);
                    if head[..read].starts_with(b"GET /api/v4/websocket") {
                        let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
                        for text in [
                            r#"{"status": "OK", "seq_reply": 1}"#,
                            r#"{"event": "hello", "data": {"connection_id": "c1"}, "seq": 0}"#,
                        ] {
                            socket.send(text.into()).await.unwrap();
                        }
                        while socket.next().await.is_some() {}
                    } else if head[..read].starts_with(b"GET /api/v4/posts/p1 ") {
                        asked.send(()).unwrap();
                        std::future::pending::<()>().await;
                    } else {
                        stream.try_read(&mut [0; 4096]).unwrap();
                        let refusal = b"HTTP/1.1 404 Not Found\r\nconnection: close\r\n\r\n";
                        stream.try_write(refusal).unwrap();
                    }
                });
            }
        });
        (client, asks)
    }

    /// Requests leave the connections from before a network change: at once
    /// on a reconnect, and when the socket drops by itself.
    #[tokio::test]
    async fn a_reconnect_and_a_lost_socket_move_requests_to_new_connections() {
        async fn soon<T>(what: impl Future<Output = Option<T>>) -> T {
            let answer = tokio::time::timeout(Duration::from_secs(5), what).await;
            answer.expect("within 5 seconds").unwrap()
        }
        let (client, mut asks) = silent_server().await;
        let mut engine = Engine::new(Store::open_in_memory().unwrap());
        let mut inbox = engine.loaded_inbox.take().unwrap();
        let connect = Command::Connect {
            client: client.clone(),
        };
        send(&mut engine, [connect]);
        // Hands the engine what its socket reports, up to it being open.
        let mut open = async |engine: &mut Engine| {
            loop {
                let loaded = soon(inbox.recv()).await;
                let connected = matches!(
                    loaded,
                    Loaded::Ws(WsSignal::State(ConnectionState::Connected { .. }))
                );
                write(engine, loaded);
                if connected {
                    break;
                }
            }
        };
        let lost = |attempt| {
            socket(ConnectionState::Reconnecting {
                attempt,
                reason: "lost".into(),
            })
        };
        tokio::spawn(async move { client.get_post("p1").await.is_ok() });
        soon(asks.recv()).await;
        // A socket that cannot connect says nothing about the requests.
        write(&mut engine, lost(1));
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(asks.try_recv().is_err(), "asked again, but nothing changed");
        open(&mut engine).await;

        // The engine has not heard yet that the socket dropped.
        send(&mut engine, [Command::Reconnect]);
        soon(asks.recv()).await;
        // When it does, the requests have moved already.
        open(&mut engine).await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(asks.try_recv().is_err(), "asked again for the same change");

        write(&mut engine, lost(1));
        soon(asks.recv()).await;
        // A server that stays away is not a new change each time.
        write(&mut engine, lost(2));
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(asks.try_recv().is_err(), "asked again while still offline");
    }

    #[tokio::test]
    async fn writes_name_the_socket_they_go_with() {
        let mut engine = connecting();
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
        let mut engine = connecting();
        for (at, id) in [(1, "me:1"), (2, "me:2")] {
            let send = Outgoing {
                channel_id: "town".into(),
                pending_post_id: id.into(),
                created_at: at,
                ..Outgoing::default()
            };
            queue::push(engine.store.conn(), &send).unwrap();
        }
        write(&mut engine, connected("session"));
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
        write(engine, failed);
    }

    /// The pause after a failed try is over.
    fn try_again(engine: &mut Engine) {
        let drain = Loaded::Drain {
            channel_id: "town".into(),
        };
        write(engine, drain);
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
        write(&mut engine, socket(lost));
        for _ in 0..10 {
            engine.sending.insert("town".into(), "me:1".into());
            fail_send(&mut engine, true);
        }
        assert_eq!(last_error(&engine, "me:1"), None);
    }

    #[tokio::test]
    async fn a_send_stuck_on_a_lost_network_goes_again_on_the_next_one() {
        let mut engine = sending();
        let tries = |engine: &Engine| {
            let send = queue::get(engine.store.conn(), "me:1").unwrap();
            send.unwrap().attempts
        };
        let hang = |engine: &mut Engine, since: Duration| {
            let hangs = tokio::spawn(std::future::pending());
            let started = Instant::now().checked_sub(since).unwrap();
            engine.send_tasks.insert("town".into(), (started, hangs));
        };
        let back = |engine: &mut Engine| {
            let lost = ConnectionState::Reconnecting {
                attempt: 1,
                reason: "moved".into(),
            };
            write(engine, socket(lost));
            write(engine, connected("session"));
        };
        // One that only just started may well get there.
        hang(&mut engine, Duration::ZERO);
        back(&mut engine);
        assert_eq!(tries(&engine), 1);
        hang(&mut engine, SLOW_SEND * 2);
        back(&mut engine);
        assert_eq!(tries(&engine), 2);
        assert_eq!(engine.sending["town"], "me:1");
    }

    #[tokio::test]
    async fn a_file_stuck_on_a_lost_network_fails_once_there_is_another() {
        let mut engine = sending();
        // One that was handed over whole may be on a slow line, or with a
        // server that is making its preview.
        for (id, since, sent) in [
            ("stuck", STILL_FOR * 2, false),
            ("moving", Duration::ZERO, false),
            ("sent", STILL_FOR * 2, true),
            ("stuck sent", STILL_FOR_SENT * 2, true),
        ] {
            let task = tokio::spawn(std::future::pending());
            let moved = Instant::now().checked_sub(since).unwrap();
            let moved = outbox::Moved::new((moved, sent).into());
            engine.uploads.insert(id.into(), Uploading { task, moved });
        }
        let lost = ConnectionState::Reconnecting {
            attempt: 1,
            reason: "moved".into(),
        };
        write(&mut engine, socket(lost));
        assert_eq!(engine.uploads.len(), 4, "any may still get there");
        let mut dirty = Dirty::default();
        engine
            .write_loaded(connected("session"), &mut dirty)
            .unwrap();
        let mut left: Vec<&str> = engine.uploads.keys().map(String::as_str).collect();
        left.sort_unstable();
        assert_eq!(left, ["moving", "sent"]);
        let failed = dirty.direct.iter().any(|change| {
            matches!(change, ChangeSet::Upload { upload_id, state: UploadState::Failed(_) }
                if upload_id == "stuck")
        });
        assert!(failed);
    }

    #[tokio::test]
    async fn a_confirmation_that_cannot_be_stored_frees_the_queue() {
        let mut engine = sending();
        let db = engine.store.conn();
        db.pragma_update(None, "query_only", true).unwrap();
        let sent = || Loaded::Sent {
            pending_post_id: "me:1".into(),
            post: Box::new(Post {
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

    /// A Threads list from before a lost connection may have missed replies:
    /// it is the server's again only once the server answers.
    #[tokio::test]
    async fn a_lost_connection_leaves_the_thread_lists_unanswered() {
        let mut engine = connecting();
        let answer = || Loaded::Threads {
            team_id: "t1".into(),
            threads: Vec::new(),
            total: Some(0),
        };
        let answered = |engine: &Engine| engine.thread_list_pages["t1"].answered;
        write(&mut engine, answer());
        write(&mut engine, socket(ConnectionState::Connecting));
        write(&mut engine, connected("one"));
        assert!(answered(&engine));
        write(
            &mut engine,
            socket(ConnectionState::Reconnecting {
                attempt: 1,
                reason: "restart".into(),
            }),
        );
        write(&mut engine, connected("two"));
        assert!(!answered(&engine));
        write(&mut engine, answer());
        assert!(answered(&engine));
    }

    /// The account loads again when its wait ends, when the socket
    /// connects, or on Retry now, and only ever once at a time.
    #[tokio::test]
    async fn a_failed_load_goes_again_once() {
        let waiting = |engine: &Engine| engine.session.as_ref().unwrap().load_waiting;
        let task = |engine: &Engine| engine.session.as_ref().unwrap().load.id();
        let mut engine = connecting();
        let mut dirty = Dirty::default();
        let connected = || connected("session");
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
        send(&mut engine, [Command::Reconnect]);
        let fourth = task(&engine);
        assert_ne!(fourth, third);
        assert!(!waiting(&engine));
        // A retry that hangs on a dead network does not outlive it.
        engine.write_loaded(connected(), &mut dirty).unwrap();
        assert_ne!(task(&engine), fourth);
    }

    /// A store with the team's categories in `order` and one public
    /// channel, `c1`.
    fn store_with(categories: &[(&str, &str, &[&str])]) -> Store {
        let store = Store::open_in_memory().unwrap();
        let tx = store.conn();
        sidebar::upsert_channels(
            tx,
            &[Channel {
                id: "c1".into(),
                team_id: "t1".into(),
                kind: "O".into(),
                ..Channel::default()
            }],
        )
        .unwrap();
        for (index, (id, kind, channel_ids)) in categories.iter().enumerate() {
            sidebar::upsert_category(
                tx,
                "t1",
                &SidebarCategory {
                    id: (*id).to_owned(),
                    team_id: "t1".into(),
                    kind: (*kind).to_owned(),
                    display_name: (*id).to_owned(),
                    channel_ids: channel_ids.iter().map(|id| (*id).to_owned()).collect(),
                    ..SidebarCategory::default()
                },
                index as i64,
            )
            .unwrap();
        }
        store
    }

    /// The categories the writes carry, as (id, channel ids), in order;
    /// every write must be one.
    fn carried(writes: &[Write]) -> Vec<(String, Vec<String>)> {
        let carried: Vec<_> = writes
            .iter()
            .filter_map(|write| match write {
                Write::UpdateCategory { category, .. } => {
                    Some((category.id.clone(), category.channel_ids.clone()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            carried.len(),
            writes.len(),
            "a write that is not a category"
        );
        carried
    }

    #[test]
    fn favoriting_a_channel_in_a_folder_takes_it_out_of_the_folder() {
        let store = store_with(&[
            ("fav", "favorites", &["c2"]),
            ("mine", "custom", &["c1"]),
            ("cat", "channels", &[]),
        ]);
        let tx = store.conn();
        let channel = sidebar::channel(tx, "c1").unwrap().unwrap();
        let writes = favorite_writes(tx, Some("me"), &channel, true).unwrap();
        assert_eq!(
            carried(&writes),
            [
                ("fav".to_owned(), vec!["c1".to_owned(), "c2".to_owned()]),
                ("mine".to_owned(), vec![]),
            ]
        );
        // A preference is not what moves it.
        assert_eq!(
            sidebar::preference(tx, "favorite_channel", "c1").unwrap(),
            None
        );
    }

    #[test]
    fn favoriting_a_favorite_writes_nothing() {
        let store = store_with(&[("fav", "favorites", &["c1"])]);
        let tx = store.conn();
        let channel = sidebar::channel(tx, "c1").unwrap().unwrap();
        assert!(
            favorite_writes(tx, Some("me"), &channel, true)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn unfavoriting_a_channel_puts_it_back_at_the_end_of_its_category() {
        let store = store_with(&[("fav", "favorites", &["c1"]), ("cat", "channels", &["c2"])]);
        let tx = store.conn();
        let channel = sidebar::channel(tx, "c1").unwrap().unwrap();
        let writes = favorite_writes(tx, Some("me"), &channel, false).unwrap();
        assert_eq!(
            carried(&writes),
            [
                ("fav".to_owned(), vec![]),
                ("cat".to_owned(), vec!["c2".to_owned(), "c1".to_owned()]),
            ]
        );
    }

    #[test]
    fn unfavoriting_a_channel_a_folder_holds_too_leaves_it_in_the_folder() {
        // The folder comes first, so the first category holding the
        // channel is not the one it leaves.
        let store = store_with(&[
            ("mine", "custom", &["c1"]),
            ("fav", "favorites", &["c1"]),
            ("cat", "channels", &["c2"]),
        ]);
        let tx = store.conn();
        let channel = sidebar::channel(tx, "c1").unwrap().unwrap();
        let writes = favorite_writes(tx, Some("me"), &channel, false).unwrap();
        assert_eq!(carried(&writes), [("fav".to_owned(), vec![])]);
    }

    #[test]
    fn a_direct_message_without_a_team_is_favorited_in_the_team_of_its_category() {
        let store = Store::open_in_memory().unwrap();
        let tx = store.conn();
        sidebar::upsert_channels(
            tx,
            &[Channel {
                id: "d1".into(),
                kind: "D".into(),
                ..Channel::default()
            }],
        )
        .unwrap();
        let dms = SidebarCategory {
            id: "dms".into(),
            team_id: "t1".into(),
            kind: "direct_messages".into(),
            display_name: "Direct messages".into(),
            channel_ids: vec!["d1".into()],
            ..SidebarCategory::default()
        };
        sidebar::upsert_category(tx, "t1", &dms, 1).unwrap();
        let favorites = SidebarCategory {
            id: "fav".into(),
            team_id: "t1".into(),
            kind: "favorites".into(),
            display_name: "Favorites".into(),
            ..SidebarCategory::default()
        };
        sidebar::upsert_category(tx, "t1", &favorites, 0).unwrap();
        let channel = sidebar::channel(tx, "d1").unwrap().unwrap();
        assert!(channel.team_id.is_empty());
        let writes = favorite_writes(tx, Some("me"), &channel, true).unwrap();
        assert_eq!(
            carried(&writes),
            [
                ("fav".to_owned(), vec!["d1".to_owned()]),
                ("dms".to_owned(), vec![]),
            ]
        );
    }

    #[test]
    fn a_direct_message_is_favorited_in_every_team() {
        let store = Store::open_in_memory().unwrap();
        let tx = store.conn();
        let channel = Channel {
            id: "d1".into(),
            kind: "D".into(),
            ..Channel::default()
        };
        sidebar::upsert_channels(tx, std::slice::from_ref(&channel)).unwrap();
        for team in ["t1", "t2"] {
            for (order, kind) in ["favorites", "direct_messages"].into_iter().enumerate() {
                let category = SidebarCategory {
                    id: format!("{kind}-{team}"),
                    team_id: team.into(),
                    kind: kind.into(),
                    channel_ids: (kind == "direct_messages")
                        .then(|| "d1".to_owned())
                        .into_iter()
                        .collect(),
                    ..SidebarCategory::default()
                };
                sidebar::upsert_category(tx, team, &category, order as i64).unwrap();
            }
        }
        let writes = favorite_writes(tx, Some("me"), &channel, true).unwrap();
        let mut carried = carried(&writes);
        carried.sort();
        let with = |id: &str| (id.to_owned(), vec!["d1".to_owned()]);
        let without = |id: &str| (id.to_owned(), vec![]);
        assert_eq!(
            carried,
            [
                without("direct_messages-t1"),
                without("direct_messages-t2"),
                with("favorites-t1"),
                with("favorites-t2"),
            ]
        );
    }

    #[test]
    fn a_channel_no_category_knows_writes_nothing() {
        let store = store_with(&[]);
        let tx = store.conn();
        let channel = sidebar::channel(tx, "c1").unwrap().unwrap();
        assert!(
            favorite_writes(tx, Some("me"), &channel, true)
                .unwrap()
                .is_empty()
        );
        assert!(
            favorite_writes(tx, Some("me"), &channel, false)
                .unwrap()
                .is_empty()
        );
    }
}
