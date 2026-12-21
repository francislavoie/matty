//! What the engine tells the views.

use std::sync::Arc;

use bytes::Bytes;
use matty_api::ServerCapabilities;
use matty_api::models::{
    Channel, ChannelMember, ChannelStats, Draft, FileInfo, Post, Preference, Status, User,
};
use matty_api::ws::ConnectionState;
use matty_model::integrations::Integrations;
use matty_model::sidebar::{SidebarChannel, SidebarSection, TeamWithUnreads};
use matty_model::threads::ThreadSummary;
use matty_store::outbox::Outgoing;

/// Posts kept in an open channel's snapshot.
pub const POSTS_WINDOW: usize = 200;

/// Something the views should redraw from. Snapshots are built on the sync
/// thread and shared, never copied, on the way to the UI.
#[derive(Clone, Debug, PartialEq)]
pub enum ChangeSet {
    /// A team's sidebar changed.
    Sidebar {
        /// The team; empty for direct and group messages.
        team_id: String,
        /// The sidebar as it now stands.
        sections: Arc<[SidebarSection]>,
    },
    /// The newest cached message of each direct and group channel in a
    /// sidebar just sent, or of one whose posts just came, after
    /// [`Command::ShowPreviews`](crate::Command::ShowPreviews). Channels
    /// with nothing cached are left out.
    Previews(Arc<[Post]>),
    /// The direct and group conversations the user closed, which a sidebar
    /// about to be sent leaves out, for naming where a message is. Sent
    /// after [`Command::ShowPreviews`](crate::Command::ShowPreviews).
    Closed {
        /// The team.
        team_id: String,
        /// Its closed conversations.
        channels: Arc<[SidebarChannel]>,
    },
    /// A post in `channel_id` was pinned (`delta` 1) or unpinned or
    /// deleted while pinned (-1), for the header's pinned count (#1904).
    PinCount {
        /// The channel.
        channel_id: String,
        /// How the count moves.
        delta: i64,
    },
    /// The server's calls changed. Only after
    /// [`CallsCommand::Follow`](crate::CallsCommand::Follow).
    Calls(Arc<crate::ServerCalls>),
    /// An open channel's posts changed.
    Posts {
        /// The channel.
        channel_id: String,
        /// The newest posts, oldest first, at most [`POSTS_WINDOW`].
        posts: Arc<[Post]>,
    },
    /// The roots of the replies in an open channel's posts that the posts
    /// leave out, for the "Commented on" line above a reply while collapsed
    /// reply threads are off (#123). Sent ahead of [`ChangeSet::Posts`].
    ReplyRoots {
        /// The channel.
        channel_id: String,
        /// The roots that are cached.
        roots: Arc<[Post]>,
    },
    /// An open thread changed.
    Thread {
        /// The root post's id.
        root_id: String,
        /// The root, then its replies.
        posts: Arc<[Post]>,
        /// Older replies are on the server and not in `posts` yet;
        /// [`Command::LoadOlderReplies`](crate::Command::LoadOlderReplies)
        /// pages them in (#122).
        older: bool,
        /// The last older page failed, or with no `posts`, the first one.
        failed: bool,
    },
    /// A thread the user is about to open
    /// ([`Command::PrepareThread`](crate::Command::PrepareThread)), as
    /// [`ChangeSet::Thread`] would bring it.
    ThreadReady {
        /// The root post's id.
        root_id: String,
        /// The root, then its newest replies.
        posts: Arc<[Post]>,
        /// Older replies are on the server and not in `posts`.
        older: bool,
    },
    /// A team's followed threads changed: the Threads view's list.
    ThreadList {
        /// The team.
        team_id: String,
        /// Followed threads, latest reply first.
        threads: Arc<[ThreadSummary]>,
        /// The threads' root posts, where cached, for their excerpts.
        roots: Arc<[Post]>,
        /// The newest reply in each, where cached. A newer one may only be
        /// on the server: compare with the thread's `last_reply_at`.
        newest: Arc<[Post]>,
        /// The server follows more threads than `threads` lists;
        /// [`Command::LoadMoreThreads`](crate::Command::LoadMoreThreads)
        /// pages them in (#122).
        more: bool,
        /// The last page failed.
        failed: bool,
        /// The server has answered for this list since the connection came
        /// up; until then it is what this computer had.
        answered: bool,
    },
    /// A draft changed on this or another device; `None` when deleted.
    Draft {
        /// The channel.
        channel_id: String,
        /// The thread root, or empty for the channel's own draft.
        root_id: String,
        /// The draft now.
        draft: Option<Arc<Draft>>,
        /// It answers this app's own
        /// [`Command::SaveDraft`](crate::Command::SaveDraft). By the time it
        /// arrives the user may have typed more, so it must not go into the
        /// composer.
        saved_here: bool,
    },
    /// A channel's unsent messages changed. Their rows are in the posts
    /// snapshot with `id == pending_post_id`; this says which are still
    /// sending and which failed (`last_error`).
    Outbox {
        /// The channel.
        channel_id: String,
        /// Queued sends, oldest first.
        sends: Arc<[Outgoing]>,
    },
    /// The user wrote in a channel, from this app or any other (#1815).
    Wrote {
        /// The channel.
        channel_id: String,
    },
    /// The server has a post the user sent: the pending id it went with
    /// and the id the server gave it, whatever channel it is in.
    Sent {
        /// The id it was sent with.
        pending_post_id: String,
        /// The server's id for it.
        post_id: String,
    },
    /// A command could not be carried out.
    Failed(CommandError),
    /// The user's scheduled messages in every team, soonest first (#220),
    /// whenever they change. Only on servers that allow scheduling.
    Scheduled(Arc<[matty_api::models::ScheduledPost]>),
    /// A post only this user sees, such as a slash command's reply. It is
    /// never stored; the view shows it until the channel is left. The
    /// server changes one with `post_edited` and removes one with
    /// `post_deleted`, which come here too, the removal with `delete_at`
    /// set.
    Ephemeral(Arc<Post>),
    /// The server took an interactive message's button press or menu
    /// choice: the answer to
    /// [`Request::RunPostAction`](crate::Request::RunPostAction). A refusal
    /// comes as [`ChangeSet::Failed`] with the action `run action`.
    PostActionDone {
        /// The post.
        post_id: String,
        /// The button or menu.
        action_id: String,
        /// That of the [`ChangeSet::OpenDialog`] the integration may answer
        /// with, before or after this.
        trigger_id: String,
    },
    /// What the server suggests for a slash command being typed: the answer
    /// to [`Request::SuggestCommands`](crate::Request::SuggestCommands),
    /// for that `user_input` where it was typed.
    CommandSuggestions {
        /// The channel.
        channel_id: String,
        /// The thread; empty for the channel.
        root_id: String,
        /// The line asked about.
        user_input: String,
        /// Its suggestions, in the server's order.
        suggestions: Arc<[matty_api::models::CommandSuggestion]>,
    },
    /// The server ran a slash command, or refused it: the answer to
    /// [`Request::ExecuteCommand`](crate::Request::ExecuteCommand). The
    /// refusal is the server's words, such as an unknown command's. A path
    /// in `goto_location` is made a URL on this server. An ephemeral answer
    /// also comes as [`ChangeSet::Ephemeral`] from the socket.
    CommandRan {
        /// The channel.
        channel_id: String,
        /// The thread; empty for the channel.
        root_id: String,
        /// The line that ran.
        command: String,
        /// The answer, or what the server said instead.
        outcome: Result<matty_api::models::CommandResponse, String>,
    },
    /// An integration opened an interactive dialog (#211), in answer to a
    /// button press or slash command of this user's.
    OpenDialog(Arc<matty_api::models::OpenDialogRequest>),
    /// The server passed on a dialog's submission or cancellation: the
    /// answer to [`Request::SubmitDialog`](crate::Request::SubmitDialog).
    /// The integration's complaints are in `answer`; empty, it took it. A
    /// failure to reach it comes as [`ChangeSet::Failed`] with the action
    /// `submit dialog`.
    DialogSubmitted {
        /// The number the form was sent with.
        number: u64,
        /// The dialog's callback id.
        callback_id: String,
        /// Whether this was the cancellation.
        cancelled: bool,
        /// What the integration said.
        answer: matty_api::models::SubmitDialogResponse,
    },
    /// Unread or mention counts changed somewhere: the team rail with its
    /// badges, in rail order.
    Unreads {
        /// Every team the user is on.
        teams: Arc<[TeamWithUnreads]>,
    },
    /// People whose posts are on screen, each once per subscriber as they
    /// become known: from the cache at once, from the server when missing.
    Users(Arc<[User]>),
    /// Someone reacted to a post, or took a reaction back, in any
    /// channel: a listing or search results showing it follow.
    ReactionChanged {
        /// The reaction.
        reaction: Arc<matty_api::models::Reaction>,
        /// Added, or taken back.
        added: bool,
    },
    /// A post was edited or deleted (`delete_at` set), in any channel: a
    /// listing or search results showing it follow.
    PostChanged(Arc<Post>),
    /// The user marked a channel unread, here or on another device: it is
    /// unread after `last_viewed_at`.
    MarkedUnread {
        /// The channel.
        channel_id: String,
        /// When the user now last viewed it.
        last_viewed_at: i64,
    },
    /// You left a channel from another device or session; it is gone from
    /// the sidebar.
    LeftChannel {
        /// The channel.
        channel_id: String,
    },
    /// Someone else removed you from a channel, now gone from the sidebar.
    RemovedFromChannel {
        /// The channel.
        channel_id: String,
        /// The channel's display name, read before it was forgotten.
        name: String,
        /// Who removed you.
        remover_id: String,
    },
    /// An open channel as stored: name, header and purpose, with the
    /// user's membership (notification properties). Sent when it opens and
    /// when either changes.
    Channel {
        /// The channel.
        channel: Arc<Channel>,
        /// The user's membership, once known.
        member: Option<Arc<ChannelMember>>,
    },
    /// An open channel's member and pinned-post counts, fetched as it
    /// opens.
    Stats(Arc<ChannelStats>),
    /// A team's public channels, joined or not, with member counts by
    /// channel id: the answer to [`Command::Browse`](crate::Command::Browse).
    Directory {
        /// The team.
        team_id: String,
        /// Its public channels.
        channels: Arc<[Channel]>,
        /// Members by channel id.
        members: Arc<std::collections::HashMap<String, i64>>,
    },
    /// The server's teams open to join that the user is not in, by name:
    /// the answer to [`Request::BrowseTeams`](crate::Request::BrowseTeams).
    JoinableTeams(Arc<[matty_api::models::Team]>),
    /// A team the user joined is in the cache, channels and all: the
    /// answer to [`Request::JoinTeam`](crate::Request::JoinTeam) and
    /// [`Request::JoinTeamByInvite`](crate::Request::JoinTeamByInvite).
    TeamJoined {
        /// The team.
        team_id: String,
    },
    /// Older posts came for a channel: the next
    /// [`ChangeSet::Posts`] reaches further back. `at_start` once the
    /// channel's first post is in it, so there is nothing more to load.
    History {
        /// The channel.
        channel_id: String,
        /// The channel's first post is loaded.
        at_start: bool,
        /// The snapshot runs to the newest post. After a
        /// [`Command::LoadAround`](crate::Command::LoadAround) it stops
        /// short of it until [`Command::LoadNewer`](crate::Command::LoadNewer)
        /// pages reach it.
        at_end: bool,
        /// The page failed; asking again retries it.
        failed: bool,
    },
    /// The post a [`Command::LoadAround`](crate::Command::LoadAround) asked
    /// for is a reply, so it is in its thread. Comes ahead of the channel's
    /// posts.
    InThread {
        /// The channel.
        channel_id: String,
        /// The post asked for.
        post_id: String,
        /// The thread's first post.
        root_id: String,
    },
    /// An upload moved on.
    Upload {
        /// The caller's id for it.
        upload_id: String,
        /// Where it is.
        state: UploadState,
    },
    /// A download's progress or end: the answer to
    /// [`Command::Download`](crate::Command::Download).
    Download {
        /// The file.
        file_id: String,
        /// Where it went, or why not.
        state: DownloadState,
    },
    /// A file's image could not be had: the server answered
    /// [`Command::LoadImage`](crate::Command::LoadImage) with an error, or
    /// the request did not reach it.
    ImageMissing {
        /// The file.
        file_id: String,
        /// Which rendition was asked for.
        size: ImageSize,
    },
    /// A file's image: the answer to
    /// [`Command::LoadImage`](crate::Command::LoadImage).
    Image {
        /// The file.
        file_id: String,
        /// Which rendition.
        size: ImageSize,
        /// The encoded image.
        bytes: Bytes,
        /// Its MIME type, such as `image/jpeg`.
        content_type: String,
    },
    /// A link's Open Graph data, or `None` when it has none: the answer to
    /// [`Command::LoadLinkPreview`](crate::Command::LoadLinkPreview).
    LinkPreview {
        /// The URL asked for.
        url: String,
        /// What the server read from it.
        graph: Option<Arc<matty_api::models::OpenGraph>>,
    },
    /// GIFs for the GIF picker: the answer to
    /// [`Command::SearchGifs`](crate::Command::SearchGifs), with no page
    /// when the picker is off or GIPHY did not answer.
    Gifs {
        /// The search text asked for.
        query: String,
        /// Where the page starts.
        offset: u32,
        /// The page.
        page: Option<Arc<matty_api::giphy::GifPage>>,
    },
    /// An outside image: the answer to
    /// [`Command::LoadRemoteImage`](crate::Command::LoadRemoteImage).
    RemoteImage {
        /// The URL asked for.
        url: String,
        /// The encoded image.
        bytes: Bytes,
        /// Its MIME type, such as `image/png`.
        content_type: String,
    },
    /// An outside image that could not be had: the other answer to
    /// [`Command::LoadRemoteImage`](crate::Command::LoadRemoteImage).
    RemoteImageMissing {
        /// The URL asked for.
        url: String,
    },
    /// A profile picture, custom emoji image or team icon: the answer to
    /// [`Command::LoadPicture`](crate::Command::LoadPicture), with no
    /// image when it could not be had.
    Picture {
        /// Which kind of picture.
        picture: Picture,
        /// The user, emoji or team.
        id: String,
        /// The version the picture is for.
        version: i64,
        /// The encoded image and its MIME type.
        image: Option<(Bytes, String)>,
    },
    /// The server's custom emoji, by name, from the cache and again after
    /// each load. Their images come through
    /// [`Command::LoadPicture`](crate::Command::LoadPicture).
    CustomEmoji(Arc<[matty_api::models::Emoji]>),
    /// The user groups `@name` can mention, on licensed servers, after each
    /// load.
    Groups {
        /// Every mentionable group.
        groups: Arc<[matty_api::models::Group]>,
        /// The ids of the groups the user is in, whose mentions are theirs.
        mine: Arc<[String]>,
    },
    /// A public link to a file, the answer to
    /// [`Request::FileLink`](crate::Request::FileLink).
    FileLink {
        /// The file.
        file_id: String,
        /// Its public link.
        link: String,
    },
    /// What files are, the answer to
    /// [`Request::FileInfos`](crate::Request::FileInfos). Those the server no
    /// longer has are missing.
    FileInfos(Arc<[FileInfo]>),
    /// A team's incoming webhooks and custom slash commands (#1071), the
    /// answer to [`Request::Integrations`](crate::Request::Integrations)
    /// and [`Request::ChangeIntegration`](crate::Request::ChangeIntegration).
    Integrations(Arc<Integrations>),
    /// A group's people, the answer to
    /// [`Request::GroupMembers`](crate::Request::GroupMembers).
    GroupMembers {
        /// The group.
        group_id: String,
        /// Its first page of people.
        members: Arc<[matty_api::models::User]>,
        /// How many it has in all.
        total: i64,
    },
    /// Search results, newest first: the answer to
    /// [`Command::Search`](crate::Command::Search). Authors in the cache come
    /// ahead in [`ChangeSet::Users`], and the others follow in another. A
    /// first page this computer has matches for comes twice: see
    /// [`Answered`].
    Search {
        /// The search they answer, as the command gave it.
        id: u64,
        /// Who answered.
        by: Answered,
        /// What was searched for.
        terms: String,
        /// Which page of results, from 0.
        page: u32,
        /// The posts that matched on this page.
        posts: Arc<[Post]>,
        /// A full page came back, so another may follow.
        more: bool,
        /// The files that matched, on the first page only (#207).
        files: Arc<[FileInfo]>,
        /// The archived channels among the results' channels: the sidebar
        /// no longer lists them, so this names them.
        archived: Arc<[matty_api::models::Channel]>,
    },
    /// The server did not answer a search. The matches sent ahead as
    /// [`Answered::CacheFirst`], if any, are all there is.
    SearchFailed {
        /// The search, as the command gave it.
        id: u64,
        /// Why.
        error: CommandError,
    },
    /// A channel's newest posts, oldest first: the answer to
    /// [`Command::Peek`](crate::Command::Peek). Authors in the cache come
    /// ahead in [`ChangeSet::Users`], and the others follow in another.
    Peeked {
        /// The channel.
        channel_id: String,
        /// Up to three posts.
        posts: Arc<[Post]>,
    },
    /// A listing of posts outside their channel: the answer to
    /// [`Command::LoadListing`](crate::Command::LoadListing). Authors in the
    /// cache come ahead in [`ChangeSet::Users`], and the others follow in
    /// another.
    Listing {
        /// Which listing.
        listing: Listing,
        /// Its posts, newest first.
        posts: Arc<[Post]>,
    },
    /// The ids of the posts the user saved, whenever they may have changed.
    Saved(Arc<[String]>),
    /// The posts whose delete is held for Undo (#1542), whenever that may
    /// have changed: every one, so an empty list means none.
    Deleting(Arc<[String]>),
    /// A team's active people: the answer to
    /// [`Command::FindPeople`](crate::Command::FindPeople).
    People {
        /// The team.
        team_id: String,
        /// Its people.
        users: Arc<[User]>,
    },
    /// Roles and the permissions they grant: the answer to
    /// [`Request::Roles`](crate::Request::Roles).
    Roles(Arc<[matty_api::models::Role]>),
    /// The user's team memberships, with their team roles: the answer to
    /// [`Request::TeamRoles`](crate::Request::TeamRoles).
    TeamMembers(Arc<[matty_api::models::TeamMember]>),
    /// The server's people who are not on a team, for Invite people: the
    /// answer to [`Request::TeamNonMembers`](crate::Request::TeamNonMembers).
    TeamNonMembers {
        /// The team.
        team_id: String,
        /// The id in the team's invite link; empty when the user may not
        /// invite.
        invite_id: String,
        /// The people.
        users: Arc<[User]>,
    },
    /// The ids of a team's admins: the answer to
    /// [`Request::TeamAdmins`](crate::Request::TeamAdmins).
    TeamAdmins {
        /// The team.
        team_id: String,
        /// Its admins' ids.
        admins: Arc<[String]>,
    },
    /// A team's people and which are its admins, for Team members: the
    /// answer to [`Request::TeamPeople`](crate::Request::TeamPeople) and to
    /// changing them.
    TeamPeople {
        /// The team.
        team_id: String,
        /// Its active people.
        users: Arc<[User]>,
        /// The ids of its admins.
        admins: Arc<[String]>,
    },
    /// A team's name, description, openness and invite link, for Team
    /// settings: the answer to
    /// [`Request::TeamSettings`](crate::Request::TeamSettings) and to
    /// changing them.
    TeamSettings(Arc<matty_api::models::Team>),
    /// The user's signed-in sessions, most recently active first: the
    /// answer to [`Request::Sessions`](crate::Request::Sessions).
    Sessions(Arc<[matty_api::models::Session]>),
    /// The OAuth 2.0 apps the user let act for them: the answer to
    /// [`Request::AuthorizedApps`](crate::Request::AuthorizedApps).
    AuthorizedApps(Arc<[matty_api::models::OAuthApp]>),
    /// The server's custom terms of service, which the user must accept
    /// before going on, or `None` once they have: the answer to
    /// [`Request::CheckTerms`](crate::Request::CheckTerms) and
    /// [`Request::AnswerTerms`](crate::Request::AnswerTerms).
    Terms(Option<Arc<matty_api::models::TermsOfService>>),
    /// [`Request::ChangePassword`](crate::Request::ChangePassword) worked.
    PasswordChanged,
    /// [`Request::DeactivateAccount`](crate::Request::DeactivateAccount)
    /// worked: the server ended this session.
    Deactivated,
    /// A new multi-factor secret: the answer to
    /// [`Request::MfaSecret`](crate::Request::MfaSecret).
    MfaSecret(Arc<matty_api::MfaSecret>),
    /// [`Request::SetMfa`](crate::Request::SetMfa) worked: whether
    /// multi-factor authentication is now on.
    Mfa(bool),
    /// How invites to a team went, the answer to
    /// [`Request::AddTeamMembers`](crate::Request::AddTeamMembers) and
    /// [`Request::InviteByEmail`](crate::Request::InviteByEmail): each
    /// person or address, with the server's reason when it was not sent.
    Invites {
        /// The team.
        team_id: String,
        /// Each person or address.
        outcomes: Arc<[matty_api::InviteOutcome]>,
    },
    /// The user's personal access tokens, the answer to
    /// [`Request::AccessTokens`](crate::Request::AccessTokens) and the
    /// changes to them. `created` carries the new token's secret, which
    /// the server shows only once.
    AccessTokens {
        /// The token just made, with its secret.
        created: Option<Arc<matty_api::AccessToken>>,
        /// All of the user's tokens, without secrets; only the one just made
        /// when the list did not load after it.
        tokens: Arc<[matty_api::AccessToken]>,
    },
    /// The team's people who are not in a channel, for Add members: the
    /// answer to [`Request::NonMembers`](crate::Request::NonMembers).
    NonMembers {
        /// The channel.
        channel_id: String,
        /// The people.
        users: Arc<[User]>,
    },
    /// A person's custom profile attributes, in order: the answer to
    /// [`Request::ProfileAttributes`](crate::Request::ProfileAttributes).
    ProfileAttributes {
        /// The person.
        user_id: String,
        /// What their profile shows.
        attributes: Arc<[matty_api::models::ProfileAttribute]>,
    },
    /// The user's own custom profile attributes, for editing: the fields
    /// the admin defined and the user's values by field id. The answer to
    /// [`Request::OwnProfileAttributes`](crate::Request::OwnProfileAttributes);
    /// no fields when the server has none.
    OwnProfileAttributes {
        /// Every field, in no particular order.
        fields: Arc<[matty_api::models::ProfileField]>,
        /// The user's values: text, an option id, or a list of them.
        values: Arc<std::collections::HashMap<String, serde_json::Value>>,
    },
    /// Whether people may report messages in a team's channels, and what
    /// reporting asks: the answer to
    /// [`Request::ContentFlagging`](crate::Request::ContentFlagging).
    ContentFlagging {
        /// The team.
        team_id: String,
        /// What a report asks; none when reporting is off there.
        config: Option<Arc<matty_api::models::FlagConfig>>,
    },
    /// The answer to [`Request::JumpToDate`](crate::Request::JumpToDate):
    /// the first post on `date` or a later day asked, if any.
    DateJump {
        /// The channel searched.
        channel_id: String,
        /// The day asked first.
        date: String,
        /// The post to jump to; none when those days have no posts.
        post_id: Option<String>,
    },
    /// The teams everyone in a group message is in: the answer to
    /// [`Request::CommonTeams`](crate::Request::CommonTeams).
    CommonTeams {
        /// The group message.
        channel_id: String,
        /// The teams' ids.
        team_ids: Arc<[String]>,
    },
    /// A channel's files, newest first: the answer to
    /// [`Request::ChannelFiles`](crate::Request::ChannelFiles).
    ChannelFiles {
        /// The channel.
        channel_id: String,
        /// Its files.
        files: Arc<[FileInfo]>,
    },
    /// A channel's people, admins first, and which of them are its admins:
    /// the answer to [`Request::ChannelMembers`](crate::Request::ChannelMembers)
    /// and [`Request::SetChannelAdmin`](crate::Request::SetChannelAdmin).
    ChannelMembers {
        /// The channel.
        channel_id: String,
        /// Its people.
        users: Arc<[User]>,
        /// The ids of its admins.
        admins: Arc<[String]>,
    },
    /// The signed-in user as the server sent them at sign-in, with their
    /// own `notify_props`; later changes come as [`ChangeSet::Users`].
    Me(Arc<User>),
    /// These users' statuses changed.
    Presence(Arc<[Status]>),
    /// Someone else's post just arrived over the socket, with what the
    /// notification policy needs (#141). Posts loaded by a fetch or a
    /// catch-up never come this way, so they never notify.
    Arrived(Arc<Arrived>),
    /// Someone else reacted to one of the user's posts, over the socket
    /// (#1495). Only for posts the cache holds.
    Reacted(Arc<Reacted>),
    /// A channel the user asked to open ([`Request::OpenDirect`] or
    /// [`Request::JoinChannel`](crate::Request::JoinChannel)) is ready: it is
    /// in the sidebar, so the view can switch to it.
    ///
    /// [`Request::OpenDirect`]: crate::Request::OpenDirect
    ChannelReady {
        /// The channel.
        channel_id: String,
        /// The `user_ids` of the [`Request::OpenDirect`](crate::Request::OpenDirect)
        /// this answers, else empty.
        people: Vec<String>,
    },
    /// Someone started typing.
    Typing {
        /// Who.
        user_id: String,
        /// Where.
        channel_id: String,
        /// The thread root when typing a reply, else empty.
        parent_id: String,
    },
    /// The connection to the server, or the load over it, changed.
    Connection(Connection),
    /// The user's `display_settings`, `advanced_settings` and `theme`
    /// preferences, at sign-in and whenever they change, for Preferences to
    /// mirror: message display and name format (#156), send on Ctrl+Enter
    /// (#157), and the Mattermost theme for every team and per team (#214).
    /// A preference the user never set is missing.
    AccountPreferences(Arc<[Preference]>),
    /// Whether collapsed reply threads are on for the user, at sign-in and
    /// whenever the preferences or the server's config change.
    CollapsedThreads(bool),
    /// Whether link previews show for the user: the server allows them
    /// and the user's `display_settings/link_previews` is not off (#187).
    LinkPreviews(bool),
    /// The server's config or license was read.
    Config(Arc<ServerCapabilities>),
    /// Who matches a typed `@name`: the answer to
    /// [`Request::SuggestPeople`](crate::Request::SuggestPeople), channel
    /// members first. Empty when no one does or the server could not say.
    Suggested {
        /// The channel it was asked for.
        channel_id: Option<String>,
        /// What was asked.
        term: String,
        /// The matches.
        users: Arc<[User]>,
        /// How many of them, from the first, are in that channel.
        members: usize,
    },
    /// What a link in a message points at: the answer to
    /// [`Command::ResolveLink`](crate::Command::ResolveLink). `None` when
    /// it is gone or the user may not see it.
    LinkResolved {
        /// What was asked.
        query: LinkQuery,
        /// The channel, the post's place, or the user.
        answer: Option<LinkAnswer>,
    },
    /// A channel's bookmarks changed, or were read from the cache when it
    /// opened (#226): the whole list, in bar order.
    Bookmarks {
        /// The channel.
        channel_id: String,
        /// Its bookmarks.
        bookmarks: Arc<[matty_api::models::ChannelBookmark]>,
    },
    /// What installed Apps add in a channel: the answer to
    /// [`AppCommand::Bindings`](crate::AppCommand::Bindings) (#226).
    AppBindings {
        /// The channel.
        channel_id: String,
        /// The top-level bindings: post menu, channel header, commands.
        bindings: Arc<[matty_api::models::AppBinding]>,
    },
    /// How an App's call ended: the answer to
    /// [`AppCommand::Run`](crate::AppCommand::Run) (#226).
    AppAnswered {
        /// The caller's id for the call.
        call_id: String,
        /// What happened.
        answer: crate::AppAnswer,
    },
    /// A dynamic select's options: the answer to
    /// [`AppCommand::Lookup`](crate::AppCommand::Lookup) (#226). Empty when
    /// the App found none or the lookup failed.
    AppLookup {
        /// The number it was asked with.
        number: u64,
        /// The form's dialog, by its callback id.
        callback_id: String,
        /// The field.
        field: String,
        /// What the user had typed.
        query: String,
        /// The options, in the App's order.
        options: Vec<matty_api::models::AppSelectOption>,
    },
}

/// Something a link names that the app cannot find on its own (#85, #103).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkQuery {
    /// A permalink's post, which may be in any channel.
    Post {
        /// The post.
        post_id: String,
    },
    /// A channel by its team and URL name, as `~name` and channel links
    /// write it.
    Channel {
        /// The team.
        team_id: String,
        /// The channel's URL name.
        name: String,
    },
    /// A person by username, as `@name` writes it.
    User {
        /// The username.
        username: String,
    },
}

/// What a [`LinkQuery`] found.
#[derive(Clone, Debug, PartialEq)]
pub enum LinkAnswer {
    /// The channel, whether or not the user is a member.
    Channel(Arc<Channel>),
    /// Where a post is.
    Post {
        /// Its channel, whether or not the user is a member.
        channel: Arc<Channel>,
        /// The first message of the thread it replies in; empty for a post
        /// that is not a reply.
        root_id: String,
    },
    /// The person.
    User(Arc<User>),
}

/// A post that just arrived from someone else, or from a webhook posting
/// as the user.
#[derive(Clone, Debug, PartialEq)]
pub struct Arrived {
    /// The post.
    pub post: Post,
    /// The channel's kind: `O`, `P`, `D` or `G`.
    pub channel_type: String,
    /// The channel's display name, as the server sent it.
    pub channel_display_name: String,
    /// The author's name, as the server formats it.
    pub sender_name: String,
    /// The team's display name; empty for direct and group messages.
    pub team_display_name: String,
    /// The team's id; empty for direct and group messages.
    pub team_id: String,
    /// The server listed the user among those the post mentions.
    pub mentioned: bool,
    /// The server listed the user among the thread's followers.
    pub followed: bool,
    /// The user's channel member `notify_props`, empty when not cached.
    pub channel_props: std::collections::HashMap<String, String>,
    /// Collapsed reply threads are on.
    pub collapsed_threads: bool,
}

impl Arrived {
    /// What decides whether it notifies the user with the id `me`.
    pub fn event(&self, me: &str) -> matty_notify::Event {
        use matty_model::notices::{self, has};
        use matty_notify::ChannelKind;
        let post = &self.post;
        matty_notify::Event {
            post_id: post.id.clone(),
            channel_id: post.channel_id.clone(),
            root_id: post.root_id.clone(),
            author_id: post.user_id.clone(),
            author_name: self.sender_name.trim_start_matches('@').to_owned(),
            author_label: self.sender_name.clone(),
            team_name: self.team_display_name.clone(),
            channel_name: self.channel_display_name.clone(),
            channel_kind: match self.channel_type.as_str() {
                "P" => ChannelKind::Private,
                "D" => ChannelKind::Direct,
                "G" => ChannelKind::Group,
                _ => ChannelKind::Public,
            },
            message: post.message.clone(),
            preview: notices::preview(&post.message, post.file_ids.len()),
            system: post.kind.starts_with("system_") && !notices::says_added(post, me),
            from_webhook: matty_model::authors::from_webhook(post),
            from_bot: has(post, "from_bot"),
            silent: post
                .props
                .get("silent_notification")
                .is_some_and(|value| value.as_bool() == Some(true)),
            forced: has(post, "force_notification"),
            server_mentioned: self.mentioned,
            followed_thread: self.followed,
        }
    }
}

/// A reaction someone else added to one of the user's posts.
#[derive(Clone, Debug, PartialEq)]
pub struct Reacted {
    /// The user's post.
    pub post: Post,
    /// Who reacted, and with what.
    pub reaction: matty_api::models::Reaction,
    /// The user's channel member `notify_props`, empty when not cached.
    pub channel_props: std::collections::HashMap<String, String>,
}

/// Where syncing with the server stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Connection {
    /// The WebSocket's state.
    Socket(ConnectionState),
    /// The initial load started; the views show what the cache had.
    Loading,
    /// Every team has loaded, or failed to.
    Loaded,
    /// A catch-up after missed events finished.
    Resynced,
    /// One team could not load; the others did.
    TeamFailed {
        /// The team.
        team_id: String,
        /// What went wrong, for the log.
        error: String,
    },
    /// The account could not load at all; sync tries again by itself.
    Failed {
        /// What went wrong.
        error: String,
    },
    /// The server refused the session token: it expired or was revoked,
    /// so the user has to sign in again.
    Expired,
    /// The server requires multi-factor authentication, which the user
    /// has not set up (#1284). The account loads once they turn it on.
    MfaRequired,
    /// [`Command::SignOut`](crate::Command::SignOut) finished: the session
    /// is gone here and, when the server could be reached, there too.
    SignedOut,
    /// An opened channel's posts could not load; the cached ones stay.
    /// [`Command::OpenChannel`](crate::Command::OpenChannel) tries again.
    ChannelFailed {
        /// The channel.
        channel_id: String,
        /// What went wrong.
        error: String,
    },
    /// An open channel's posts loaded, perhaps after
    /// [`ChannelFailed`](Self::ChannelFailed). It follows them, so a channel
    /// that has none by now is empty.
    ChannelLoaded {
        /// The channel.
        channel_id: String,
    },
}

/// A small picture Matty keeps in the media cache under a version (#153).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Picture {
    /// A user's profile picture, versioned by `last_picture_update`.
    Avatar,
    /// A custom emoji's image, versioned by its `update_at`.
    Emoji,
    /// A team's icon, versioned by `last_team_icon_update`.
    TeamIcon,
}

impl Picture {
    /// The media cache key for `id`'s picture at `version`.
    pub(crate) fn key(self, id: &str, version: i64) -> String {
        use matty_store::media::{avatar_key, emoji_key, team_icon_key};
        match self {
            Self::Avatar => avatar_key(id, version),
            Self::Emoji => emoji_key(id, version),
            Self::TeamIcon => team_icon_key(id, version),
        }
    }
}

/// Which of a file's images: the server scales each image it is sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageSize {
    /// About 120 pixels, for small rows such as search results.
    Thumbnail,
    /// Up to about 1920 pixels wide, for the tile on a post and the
    /// lightbox.
    Preview,
    /// The file itself, for animated GIFs: the server's scaled images keep
    /// only the first frame (#618).
    Original,
}

/// Where a download is.
#[derive(Clone, Debug, PartialEq)]
pub enum DownloadState {
    /// Arriving: bytes so far, and the size when the server gave it.
    Progress {
        /// Bytes written so far.
        received: u64,
        /// The file's size, when known.
        total: Option<u64>,
    },
    /// Saved here.
    Done(std::path::PathBuf),
    /// Not saved, and why.
    Failed(String),
}

/// Where an upload is.
#[derive(Clone, Debug, PartialEq)]
pub enum UploadState {
    /// Sending, from 0.0 to 1.0.
    Sending(f32),
    /// On the server; the id goes in the post's `file_ids`.
    Done {
        /// The server's file id.
        file_id: String,
    },
    /// The server refused it or the connection failed.
    Failed(String),
}

/// Why a command was not carried out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandError {
    /// The post is on its way to the server: it can be neither edited nor
    /// discarded until the send comes back. A post still waiting in the
    /// outbox can be edited or discarded (#195).
    NotSentYet {
        /// The post's pending id.
        post_id: String,
    },
    /// The command needs the server and Matty could not reach it: it is
    /// offline (`matty --offline`, or the network dropped). Nothing changed
    /// here or on the server, so the user can try again once back (#163).
    Offline {
        /// What was asked, as in [`CommandError::Server`].
        action: &'static str,
    },
    /// The server refused or failed.
    Server {
        /// What was asked, such as `edit`.
        action: &'static str,
        /// The post, channel or user it was about; for `add members`, the
        /// people who were not added, comma-separated.
        target: String,
        /// Why, in words for the user (`ApiError::user_reason`).
        error: String,
    },
}

impl CommandError {
    /// What was asked, where the server had to do it.
    pub fn action(&self) -> Option<&'static str> {
        match self {
            Self::NotSentYet { .. } => None,
            Self::Offline { action } | Self::Server { action, .. } => Some(action),
        }
    }
}

/// Who answered a search.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answered {
    /// The server, or the demo's sample workspace: this is everything.
    Server,
    /// This computer, with no server to ask. More may match there.
    Cache,
    /// This computer, ahead of the server: its answer follows as another
    /// [`ChangeSet::Search`] to put in this one's place, or as a
    /// [`ChangeSet::SearchFailed`]. Only sent when
    /// asked for, and when something here matches.
    CacheFirst,
}

/// A list of posts the right pane shows outside their channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Listing {
    /// The user's saved posts across teams.
    Saved,
    /// A channel's pinned posts.
    Pinned {
        /// The channel.
        channel_id: String,
    },
    /// Recent posts mentioning the user in a team: an "or" search for the
    /// user's mention keys.
    Mentions {
        /// The team.
        team_id: String,
        /// The mention keys, space separated, such as `@ada ada deploy`; one
        /// of several words is in double quotes.
        terms: String,
        /// Which [`LISTING_PAGE`](crate::LISTING_PAGE) of them, from 0 for
        /// the newest. A later page that cannot be had fails rather than
        /// come short from the cache.
        page: u32,
    },
    /// The earlier versions of one of the user's posts (#963), newest
    /// first, after the post as it is now.
    EditHistory {
        /// The post.
        post_id: String,
    },
    /// The unread digest (#223): the first unread posts of each channel,
    /// channel by channel in the order given, oldest first within each.
    Unreads {
        /// The unread channels, in the order the digest lists them.
        channel_ids: Vec<String>,
        /// Whether collapsed reply threads are on, so replies stay out.
        collapsed_threads: bool,
    },
}

impl Listing {
    /// Whether it goes on from what an earlier page has.
    pub(crate) fn is_later_page(&self) -> bool {
        matches!(self, Self::Mentions { page: 1.., .. })
    }
}
