//! What the app asks of the server that needs nothing from the cache first:
//! each [`Request`] goes as it came, and its answer is a change set.

use std::sync::Arc;

use matty_api::models::{ExecuteCommand, SubmitDialogRequest};
use matty_api::{ApiError, Client, NewChannel, PostPatch, PostsQuery, SearchQuery};
use tokio::sync::mpsc::UnboundedSender;

use crate::commands::{BROWSE_PAGES, PAGE, PEOPLE_PAGES, pages};
use crate::load::Loaded;
use crate::{ChangeSet, Command, Integrations};

/// How many of a channel's files Channel files lists, newest first.
const CHANNEL_FILES: u32 = 100;
/// Posts a date jump reads at a time walking back to the day's start, and
/// the pages it reads before it settles for the earliest it has seen.
const DATE_JUMP_PAGE: u32 = 200;
const DATE_JUMP_PAGES: u32 = 10;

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
    fn action(&self) -> &'static str {
        match self {
            Self::CreateWebhook { .. } => "create a webhook",
            Self::DeleteWebhook { .. } => "delete a webhook",
            Self::CreateCommand(_) => "create a slash command",
            Self::DeleteCommand { .. } => "delete a slash command",
            Self::UpdateWebhook(_) => "change a webhook",
            Self::UpdateCommand(_) => "change a slash command",
            Self::CreateOutgoing(_) => "create an outgoing webhook",
            Self::UpdateOutgoing(_) => "change an outgoing webhook",
            Self::DeleteOutgoing { .. } => "delete an outgoing webhook",
            Self::CreateBot { .. } => "create a bot",
            Self::UpdateBot { .. } | Self::SetBotActive { .. } => "change a bot",
            Self::BotToken { .. } => "create a bot token",
            Self::CreateApp { .. } => "create an OAuth app",
            Self::UpdateApp { .. } => "change an OAuth app",
            Self::DeleteApp { .. } => "delete an OAuth app",
            Self::RegenerateAppSecret { .. } => "regenerate an OAuth secret",
            Self::CreateConnection { .. } => "create an OAuth connection",
            Self::UpdateConnection { .. } => "change an OAuth connection",
            Self::DeleteConnection { .. } => "delete an OAuth connection",
            Self::ValidateConnection { .. } => "validate an OAuth connection",
        }
    }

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

/// A question or change for the server; send it as any [`Command`].
#[derive(Clone)]
#[non_exhaustive]
pub enum Request {
    /// Takes the link preview off the user's own sent post, as the
    /// webapp's Remove link preview: the post's `remove_link_preview` prop.
    RemoveLinkPreview {
        /// The post.
        post_id: String,
    },
    /// Sets the user's status: `online`, `away`, `dnd` or `offline`.
    SetStatus {
        /// The status.
        status: String,
        /// For `dnd` with a duration: when it ends, in seconds since the epoch.
        dnd_end_time: Option<i64>,
    },
    /// Sets the user's custom status, or with `None` clears it;
    /// [`ChangeSet::Users`](ChangeSet::Users) follows.
    SetCustomStatus {
        /// The emoji, text and expiry.
        status: Option<matty_api::models::CustomStatus>,
    },
    /// Replaces the user's notification preferences, such as
    /// `mention_keys`, with this whole map;
    /// [`ChangeSet::Users`](ChangeSet::Users) follows.
    SetNotifyProps {
        /// Every key, changed or not: the server replaces the map.
        notify_props: std::collections::HashMap<String, String>,
    },
    /// Changes the user's own names, nickname, position or username;
    /// [`ChangeSet::Users`](ChangeSet::Users) follows.
    UpdateProfile {
        /// The fields to change.
        patch: matty_api::ProfilePatch,
    },
    /// Sets one of the user's own `props`, such as `show_last_active`,
    /// keeping the others as the server has them;
    /// [`ChangeSet::Users`](ChangeSet::Users) follows.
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
    /// name (#209). [`ChangeSet::CustomEmoji`](ChangeSet::CustomEmoji)
    /// follows.
    AddEmoji {
        /// The shortcode, without colons.
        name: String,
        /// The image's bytes and file name.
        image: (Vec<u8>, String),
    },
    /// Removes a custom emoji. [`ChangeSet::CustomEmoji`](ChangeSet::CustomEmoji)
    /// follows.
    DeleteEmoji {
        /// The emoji's id.
        emoji_id: String,
    },
    /// Opens the direct message with one user, or the group message with
    /// several (3 to 8 people counting the user), creating it if needed.
    /// [`ChangeSet::ChannelReady`](ChangeSet::ChannelReady) follows.
    OpenDirect {
        /// The other people.
        user_ids: Vec<String>,
    },
    /// Joins a public channel;
    /// [`ChangeSet::ChannelReady`](ChangeSet::ChannelReady) follows.
    JoinChannel {
        /// The channel.
        channel_id: String,
    },
    /// Asks the server who matches a typed `@name`, channel members first;
    /// [`ChangeSet::Suggested`](ChangeSet::Suggested) answers.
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
    /// [`ChangeSet::Channel`](ChangeSet::Channel).
    ConvertToPrivate {
        /// The channel.
        channel_id: String,
    },
    /// Makes a private channel public; the channel comes back in
    /// [`ChangeSet::Channel`](ChangeSet::Channel).
    ConvertToPublic {
        /// The channel.
        channel_id: String,
    },
    /// Turns a group message into a private channel in `team_id`; the
    /// channel comes back in [`ChangeSet::Channel`](ChangeSet::Channel)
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
    /// Lists the server's teams open to join that the user is not in
    /// (#745); [`ChangeSet::JoinableTeams`](ChangeSet::JoinableTeams)
    /// answers.
    BrowseTeams,
    /// Joins an open team; once its channels are in,
    /// [`ChangeSet::TeamJoined`](ChangeSet::TeamJoined) follows.
    JoinTeam {
        /// The team.
        team_id: String,
    },
    /// Joins the team an invite link names (its `?id=`), open or not;
    /// [`ChangeSet::TeamJoined`](ChangeSet::TeamJoined) follows.
    JoinTeamByInvite {
        /// The link's invite id.
        invite_id: String,
    },
    /// Creates an open team and joins it (#971);
    /// [`ChangeSet::TeamJoined`](ChangeSet::TeamJoined) follows.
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
    /// Renames a channel or changes its header, purpose or banner; a
    /// `None` in `patch` leaves that field alone. The channel comes back
    /// in [`ChangeSet::Channel`](ChangeSet::Channel).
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
    /// (#962); [`ChangeSet::TeamNonMembers`](ChangeSet::TeamNonMembers)
    /// answers.
    TeamNonMembers {
        /// The team.
        team_id: String,
        /// Its membership follows linked groups: only their people.
        group_constrained: bool,
    },
    /// A team's settings, for a team admin (#987);
    /// [`ChangeSet::TeamSettings`](ChangeSet::TeamSettings) answers.
    TeamSettings {
        /// The team.
        team_id: String,
    },
    /// The ids of a team's admins, for the Team Admin tag on profile
    /// cards; [`ChangeSet::TeamAdmins`](ChangeSet::TeamAdmins)
    /// answers.
    TeamAdmins {
        /// The team.
        team_id: String,
    },
    /// A team's people and admins (#988);
    /// [`ChangeSet::TeamPeople`](ChangeSet::TeamPeople) answers.
    TeamPeople {
        /// The team.
        team_id: String,
    },
    /// Makes someone a team admin or takes it away (#988); the people come
    /// back in [`ChangeSet::TeamPeople`](ChangeSet::TeamPeople).
    TeamAdmin {
        /// The team.
        team_id: String,
        /// The person.
        user_id: String,
        /// Admin or not.
        admin: bool,
    },
    /// Removes someone from a team (#988); the people come back in
    /// [`ChangeSet::TeamPeople`](ChangeSet::TeamPeople).
    RemoveFromTeam {
        /// The team.
        team_id: String,
        /// The person.
        user_id: String,
    },
    /// Changes a team's name, description or openness (#987); the team
    /// comes back in [`ChangeSet::TeamSettings`](ChangeSet::TeamSettings).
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
    /// [`ChangeSet::TeamSettings`](ChangeSet::TeamSettings).
    RegenerateInvite {
        /// The team.
        team_id: String,
    },
    /// Sets a team's icon from an image file's bytes and name, or with
    /// `None` removes it; the team comes back in
    /// [`ChangeSet::TeamSettings`](ChangeSet::TeamSettings).
    SetTeamIcon {
        /// The team.
        team_id: String,
        /// The image's bytes and file name, or `None` to remove it.
        icon: Option<(Vec<u8>, String)>,
    },
    /// The user's signed-in sessions (#964);
    /// [`ChangeSet::Sessions`](ChangeSet::Sessions) answers.
    Sessions,
    /// Whether the user still has to accept the server's custom terms of
    /// service, which an acceptance older than `re_acceptance_days` (0:
    /// never too old) needs again; [`ChangeSet::Terms`](ChangeSet::Terms)
    /// answers.
    CheckTerms {
        /// Days an acceptance lasts, from the server's config.
        re_acceptance_days: u64,
    },
    /// Accepts or declines the terms `terms_id`;
    /// [`ChangeSet::Terms`](ChangeSet::Terms) answers `None`.
    AnswerTerms {
        /// The terms shown.
        terms_id: String,
        /// I Agree, or I Disagree.
        accepted: bool,
    },
    /// Signs one of the user's sessions out (#964); the sessions come back
    /// in [`ChangeSet::Sessions`](ChangeSet::Sessions).
    RevokeSession {
        /// The session.
        session_id: String,
    },
    /// The OAuth 2.0 apps the user let act for them (#958);
    /// [`ChangeSet::AuthorizedApps`](ChangeSet::AuthorizedApps)
    /// answers.
    AuthorizedApps,
    /// Takes back the user's permission for an OAuth 2.0 app; the apps
    /// come back in [`ChangeSet::AuthorizedApps`](ChangeSet::AuthorizedApps).
    DeauthorizeApp {
        /// The app's client ID.
        client_id: String,
    },
    /// Changes the user's password (#964);
    /// [`ChangeSet::PasswordChanged`](ChangeSet::PasswordChanged)
    /// answers, or a failure.
    ChangePassword {
        /// The password now.
        current: String,
        /// The password to use from now on.
        new: String,
    },
    /// Deactivates the user's own account, where the server allows it
    /// (`EnableUserDeactivation`);
    /// [`ChangeSet::Deactivated`](ChangeSet::Deactivated) answers,
    /// or a failure.
    DeactivateAccount,
    /// A new multi-factor secret to set up an authenticator app with
    /// (#1049); [`ChangeSet::MfaSecret`](ChangeSet::MfaSecret)
    /// answers.
    MfaSecret,
    /// Turns multi-factor authentication on with a `code` from the app, or
    /// off (#1049); [`ChangeSet::Mfa`](ChangeSet::Mfa) answers, or
    /// a failure.
    SetMfa {
        /// On or off.
        activate: bool,
        /// A code from the app; empty to turn it off.
        code: String,
    },
    /// A user group's people (#1057);
    /// [`ChangeSet::GroupMembers`](ChangeSet::GroupMembers) answers.
    GroupMembers {
        /// The group.
        group_id: String,
    },
    /// Makes, renames, archives or changes the people of a custom user
    /// group (#1068). [`ChangeSet::Groups`](ChangeSet::Groups) and,
    /// for an existing group,
    /// [`ChangeSet::GroupMembers`](ChangeSet::GroupMembers) answer.
    ChangeGroup(GroupChange),
    /// A team's incoming webhooks and custom slash commands (#1071);
    /// [`ChangeSet::Integrations`](ChangeSet::Integrations) answers.
    Integrations {
        /// The team.
        team_id: String,
    },
    /// A public link to a file, when the server allows them;
    /// [`ChangeSet::FileLink`](ChangeSet::FileLink) answers.
    FileLink {
        /// The file.
        file_id: String,
    },
    /// Makes or deletes an incoming webhook or a custom slash command
    /// (#1071); the team's lists come back in
    /// [`ChangeSet::Integrations`](ChangeSet::Integrations).
    ChangeIntegration(IntegrationChange),
    /// The user's personal access tokens;
    /// [`ChangeSet::AccessTokens`](ChangeSet::AccessTokens) answers.
    AccessTokens,
    /// Makes a personal access token; its secret comes back once in
    /// [`ChangeSet::AccessTokens`](ChangeSet::AccessTokens).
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
    /// [`ChangeSet::Stats`](ChangeSet::Stats).
    AddMembers {
        /// The channel.
        channel_id: String,
        /// The people.
        user_ids: Vec<String>,
    },
    /// Removes someone from a channel (#208); the new counts come back in
    /// [`ChangeSet::Stats`](ChangeSet::Stats).
    RemoveMember {
        /// The channel.
        channel_id: String,
        /// The person.
        user_id: String,
    },
    /// Loads the named roles' permissions (#208);
    /// [`ChangeSet::Roles`](ChangeSet::Roles) answers.
    Roles {
        /// Role names, such as `channel_user`.
        names: Vec<String>,
    },
    /// Loads the user's team memberships for their team roles (#208);
    /// [`ChangeSet::TeamMembers`](ChangeSet::TeamMembers) answers.
    TeamRoles,
    /// Finds the team's people who are not in a channel, for Add members
    /// (#208); [`ChangeSet::NonMembers`](ChangeSet::NonMembers)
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
    /// profile; [`ChangeSet::ProfileAttributes`](ChangeSet::ProfileAttributes)
    /// answers, with none when the server has none or refuses.
    ProfileAttributes {
        /// The person.
        user_id: String,
    },
    /// Loads the user's own custom profile attributes for editing, after
    /// setting `values` (by field id) when given;
    /// [`ChangeSet::OwnProfileAttributes`](ChangeSet::OwnProfileAttributes)
    /// answers, and [`ChangeSet::ProfileAttributes`](ChangeSet::ProfileAttributes)
    /// for their profile.
    OwnProfileAttributes {
        /// The values to set first.
        values: Option<std::collections::HashMap<String, serde_json::Value>>,
    },
    /// Asks whether people may report messages in `team_id`'s channels;
    /// [`ChangeSet::ContentFlagging`](ChangeSet::ContentFlagging)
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
    /// [`ChangeSet::CommonTeams`](ChangeSet::CommonTeams) answers.
    CommonTeams {
        /// The group message.
        channel_id: String,
    },
    /// Finds a channel's first post on the first of `dates` (`YYYY-MM-DD`,
    /// in order) that has any, for Jump to date;
    /// [`ChangeSet::DateJump`](ChangeSet::DateJump) answers.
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
    /// [`ChangeSet::ChannelFiles`](ChangeSet::ChannelFiles) answers.
    ChannelFiles {
        /// The channel's team, whose file search finds them.
        team_id: String,
        /// The channel.
        channel_id: String,
    },
    /// Loads a channel's people and its admins (#208);
    /// [`ChangeSet::ChannelMembers`](ChangeSet::ChannelMembers)
    /// answers.
    ChannelMembers {
        /// The channel.
        channel_id: String,
    },
    /// Makes a member a channel admin, or a plain member again (#208); the
    /// channel's people come back in
    /// [`ChangeSet::ChannelMembers`](ChangeSet::ChannelMembers).
    SetChannelAdmin {
        /// The channel.
        channel_id: String,
        /// The member.
        user_id: String,
        /// Whether they become an admin.
        admin: bool,
    },
    /// Presses an interactive message's button, or picks `selected_option`
    /// from its menu (#211);
    /// [`ChangeSet::PostActionDone`](ChangeSet::PostActionDone) or a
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
    /// [`ChangeSet::DialogSubmitted`](ChangeSet::DialogSubmitted) or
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
    /// values; [`ChangeSet::CommandSuggestions`](ChangeSet::CommandSuggestions)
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
    /// [`ChangeSet::CommandRan`](ChangeSet::CommandRan) answers, or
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
    /// Pins or unpins a post in its channel; the post comes back edited
    /// over the WebSocket.
    SetPinned {
        /// The post.
        post_id: String,
        /// Pin it, or unpin it.
        pinned: bool,
    },
    /// Creates a channel the user is then in;
    /// [`ChangeSet::ChannelReady`](ChangeSet::ChannelReady) follows.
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
    /// Stops a channel's call ringing on all the user's devices.
    IgnoreCall {
        /// Whose call.
        channel_id: String,
    },
}

impl From<Request> for Command {
    fn from(request: Request) -> Self {
        Self::Request(request)
    }
}

/// Only what it does: requests hold passwords, codes and the user's words.
impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Request({})", self.action())
    }
}

impl Request {
    /// What the user asked, for [`CommandError::Server`](crate::CommandError::Server).
    pub(crate) fn action(&self) -> &'static str {
        match self {
            Self::RemoveLinkPreview { .. } => "remove link preview",
            Self::SetStatus { .. } => "set status",
            Self::SetNotifyProps { .. } => "save notification preferences",
            Self::SetCustomStatus { status: Some(_) } => "set your status",
            Self::SetCustomStatus { status: None } => "clear your status",
            Self::UpdateProfile { .. } => "save your profile",
            Self::SetUserProp { .. } => "save a setting",
            Self::SetPicture { picture: Some(_) } => "change your picture",
            Self::SetPicture { picture: None } => "remove your picture",
            Self::AddEmoji { .. } => "add emoji",
            Self::DeleteEmoji { .. } => "delete emoji",
            Self::OpenDirect { .. } => "open direct message",
            Self::BrowseTeams => "browse teams",
            Self::JoinTeam { .. } | Self::JoinTeamByInvite { .. } => "join team",
            Self::CreateTeam { .. } => "create team",
            Self::LeaveTeam { .. } => "leave team",
            Self::JoinChannel { .. } => "join channel",
            Self::LeaveChannel { .. } => "leave channel",
            Self::ArchiveChannel { .. } => "archive channel",
            Self::UnarchiveChannel { .. } => "unarchive channel",
            Self::RemoveMember { .. } => "remove member",
            Self::ConvertToPrivate { .. } | Self::ConvertToPublic { .. } => {
                "change channel privacy"
            }
            Self::ConvertGroup { .. } => "convert the group message",
            Self::ChannelMembers { .. } => "load channel members",
            Self::ChannelFiles { .. } => "load channel files",
            Self::NonMembers { .. } => "find people to add",
            Self::CommonTeams { .. } => "find teams for the group message",
            Self::JumpToDate { .. } => "jump to a date",
            Self::ProfileAttributes { .. } => "load profile attributes",
            Self::OwnProfileAttributes { values: None } => "load your profile attributes",
            Self::OwnProfileAttributes { values: Some(_) } => "save your profile attributes",
            Self::ContentFlagging { .. } => "check message reporting",
            Self::RevealPost { .. } => "reveal the message",
            Self::BurnPost { .. } => "delete the message",
            Self::ForgetPost { .. } => "remove the burned message",
            Self::FlagPost { .. } => "report the message",
            Self::Roles { .. } => "load roles",
            Self::TeamRoles => "load team roles",
            Self::SetChannelAdmin { admin: true, .. } => "make channel admin",
            Self::SetChannelAdmin { admin: false, .. } => "remove channel admin",
            Self::SetPinned { pinned: true, .. } => "pin message",
            Self::SetPinned { pinned: false, .. } => "unpin message",
            Self::SetReminder { .. } => "set reminder",
            Self::SendTestNotification => "send a test notification",
            Self::RunPostAction { .. } => "run action",
            Self::SubmitDialog { .. } => "submit dialog",
            Self::SuggestCommands { .. } => "suggest commands",
            Self::ExecuteCommand { .. } => "run command",
            Self::CreateChannel { .. } => "create channel",
            Self::PatchChannel { .. } => "change channel",
            Self::SetChannelNotifications { .. } => "change notifications",
            Self::AddMembers { .. } => "add members",
            Self::TeamNonMembers { .. } => "find people to invite",
            Self::TeamSettings { .. } => "load team settings",
            Self::TeamAdmins { .. } => "load team admins",
            Self::TeamPeople { .. } => "load team members",
            Self::TeamAdmin { admin: true, .. } => "make team admin",
            Self::TeamAdmin { admin: false, .. } => "remove team admin",
            Self::RemoveFromTeam { .. } => "remove from team",
            Self::PatchTeam { .. } => "change team settings",
            Self::RegenerateInvite { .. } => "regenerate the invite link",
            Self::MoveThread { .. } => "move the thread",
            Self::SetTeamIcon { icon: Some(_), .. } => "change the team icon",
            Self::SetTeamIcon { icon: None, .. } => "remove the team icon",
            Self::Sessions => "list your sessions",
            Self::CheckTerms { .. } => "load the terms of service",
            Self::AnswerTerms { .. } => "answer the terms of service",
            Self::RevokeSession { .. } => "sign out a session",
            Self::AuthorizedApps => "list your authorized apps",
            Self::DeauthorizeApp { .. } => "deauthorize an app",
            Self::ChangePassword { .. } => "change your password",
            Self::DeactivateAccount => "deactivate your account",
            Self::MfaSecret => "set up multi-factor authentication",
            Self::SetMfa { activate: true, .. } => "turn on multi-factor authentication",
            Self::SetMfa {
                activate: false, ..
            } => "turn off multi-factor authentication",
            Self::AccessTokens => "list your access tokens",
            Self::GroupMembers { .. } => "list a group's members",
            Self::ChangeGroup(GroupChange::Create { .. }) => "create a group",
            Self::ChangeGroup(_) => "change a group",
            Self::Integrations { .. } => "list integrations",
            Self::FileLink { .. } => "get a public link",
            Self::ChangeIntegration(change) => change.action(),
            Self::CreateAccessToken { .. } => "create an access token",
            Self::SetAccessTokenActive { active: true, .. } => "turn on an access token",
            Self::SetAccessTokenActive { active: false, .. } => "turn off an access token",
            Self::RevokeAccessToken { .. } => "delete an access token",
            Self::AddTeamMembers { .. } => "add people to the team",
            Self::InviteByEmail { .. } => "send email invites",
            Self::SuggestPeople { .. } => "suggest people",
            Self::IgnoreCall { .. } => "ignore a call",
        }
    }

    /// The post, channel or user it was about.
    pub(crate) fn target(&self, user_id: &str) -> String {
        match self {
            Self::SetPinned { post_id, .. }
            | Self::MoveThread { post_id, .. }
            | Self::SetReminder { post_id, .. }
            | Self::RunPostAction { post_id, .. }
            | Self::RemoveLinkPreview { post_id }
            | Self::RevealPost { post_id }
            | Self::BurnPost { post_id }
            | Self::ForgetPost { post_id }
            | Self::FlagPost { post_id, .. } => post_id.clone(),
            Self::SetStatus { .. }
            | Self::SetNotifyProps { .. }
            | Self::SetCustomStatus { .. }
            | Self::UpdateProfile { .. }
            | Self::SetUserProp { .. }
            | Self::SetPicture { .. }
            | Self::Sessions
            | Self::AuthorizedApps
            | Self::CheckTerms { .. }
            | Self::AnswerTerms { .. }
            | Self::ChangePassword { .. }
            | Self::DeactivateAccount
            | Self::MfaSecret
            | Self::SetMfa { .. }
            | Self::AccessTokens
            | Self::OwnProfileAttributes { .. }
            | Self::CreateAccessToken { .. }
            | Self::TeamRoles
            | Self::BrowseTeams
            | Self::JoinTeamByInvite { .. }
            | Self::SendTestNotification => user_id.to_owned(),
            Self::JoinTeam { team_id }
            | Self::LeaveTeam { team_id }
            | Self::ContentFlagging { team_id }
            | Self::Integrations { team_id }
            | Self::TeamNonMembers { team_id, .. }
            | Self::TeamSettings { team_id }
            | Self::TeamAdmins { team_id }
            | Self::TeamPeople { team_id }
            | Self::TeamAdmin { team_id, .. }
            | Self::RemoveFromTeam { team_id, .. }
            | Self::PatchTeam { team_id, .. }
            | Self::RegenerateInvite { team_id }
            | Self::SetTeamIcon { team_id, .. }
            | Self::AddTeamMembers { team_id, .. }
            | Self::InviteByEmail { team_id, .. } => team_id.clone(),
            Self::JoinChannel { channel_id }
            | Self::LeaveChannel { channel_id }
            | Self::ArchiveChannel { channel_id }
            | Self::UnarchiveChannel { channel_id }
            | Self::RemoveMember { channel_id, .. }
            | Self::SetChannelAdmin { channel_id, .. }
            | Self::ChannelMembers { channel_id }
            | Self::ChannelFiles { channel_id, .. }
            | Self::NonMembers { channel_id, .. }
            | Self::CommonTeams { channel_id }
            | Self::JumpToDate { channel_id, .. }
            | Self::ConvertToPrivate { channel_id }
            | Self::ConvertToPublic { channel_id }
            | Self::ConvertGroup { channel_id, .. }
            | Self::PatchChannel { channel_id, .. }
            | Self::SetChannelNotifications { channel_id, .. }
            | Self::AddMembers { channel_id, .. }
            | Self::IgnoreCall { channel_id }
            | Self::SuggestCommands { channel_id, .. }
            | Self::ExecuteCommand { channel_id, .. } => channel_id.clone(),
            Self::SetAccessTokenActive { token_id: id, .. }
            | Self::RevokeAccessToken { token_id: id }
            | Self::GroupMembers { group_id: id }
            | Self::ProfileAttributes { user_id: id }
            | Self::FileLink { file_id: id }
            | Self::RevokeSession { session_id: id }
            | Self::DeauthorizeApp { client_id: id }
            | Self::DeleteEmoji { emoji_id: id }
            | Self::SubmitDialog {
                callback_id: id, ..
            } => id.clone(),
            Self::AddEmoji { name, .. }
            | Self::CreateTeam { name, .. }
            | Self::CreateChannel { name, .. } => name.clone(),
            Self::ChangeGroup(change) => change.group_id().unwrap_or_default().to_owned(),
            Self::ChangeIntegration(change) => change.team_id().to_owned(),
            Self::OpenDirect { user_ids } => user_ids.join(","),
            Self::Roles { names } => names.join(","),
            Self::SuggestPeople { term, .. } => term.clone(),
        }
    }

    /// Asks the server; the answer, when there is one, goes to the engine.
    pub(crate) async fn run(
        self,
        client: &Client,
        user_id: &str,
        results: &UnboundedSender<Loaded>,
    ) -> Result<Option<Loaded>, ApiError> {
        Ok(match self {
            Self::SuggestPeople {
                term,
                team_id,
                channel_id,
            } => {
                // Suggestions are a nicety: a failure leaves the local ones
                // rather than an error the user did not cause.
                let users = match client
                    .autocomplete_users(&term, team_id.as_deref(), channel_id.as_deref())
                    .await
                {
                    Ok(found) => found
                        .users
                        .into_iter()
                        .chain(found.out_of_channel)
                        .collect(),
                    Err(error) => {
                        tracing::warn!(%error, "could not suggest people");
                        Vec::new()
                    }
                };
                Some(Loaded::Suggested { term, users })
            }
            Self::IgnoreCall { channel_id } => {
                // It has stopped here; the other devices ring on until they
                // give up, which is not worth an error.
                if let Err(error) = client.calls_dismiss(&channel_id).await {
                    tracing::warn!(%error, "could not ignore a call");
                }
                None
            }
            Self::RemoveLinkPreview { post_id } => {
                // The patch replaces every prop, so it starts from the
                // server's, as the webapp's does.
                let mut props = client.get_post(&post_id).await?.props;
                props.insert(
                    "remove_link_preview".to_owned(),
                    serde_json::Value::String("true".to_owned()),
                );
                let patch = PostPatch {
                    props: Some(props.into_iter().collect()),
                    ..PostPatch::default()
                };
                Some(Loaded::Edited(Box::new(
                    client.patch_post(&post_id, &patch).await?,
                )))
            }
            Self::SetStatus {
                status,
                dnd_end_time,
            } => {
                let status = client.set_status(user_id, &status, dnd_end_time).await?;
                Some(Loaded::statuses(vec![status]))
            }
            Self::SetNotifyProps { notify_props } => {
                let user = client.patch_notify_props(user_id, &notify_props).await?;
                Some(Loaded::Users(vec![user]))
            }
            Self::SetCustomStatus { status } => {
                match status {
                    Some(status) => client.set_custom_status(user_id, &status).await?,
                    None => client.clear_custom_status(user_id).await?,
                }
                // The user's props now hold it, and the recent statuses.
                Some(Loaded::Users(vec![client.me().await?]))
            }
            Self::SetUserProp { key, value } => {
                // The server replaces `props` whole, so start from its copy
                // rather than one that may be stale.
                let mut props = client.me().await?.props;
                props.insert(key, value);
                let patch = matty_api::ProfilePatch {
                    props: Some(Box::new(props)),
                    ..matty_api::ProfilePatch::default()
                };
                Some(Loaded::Users(vec![
                    client.patch_profile(user_id, &patch).await?,
                ]))
            }
            Self::UpdateProfile { patch } => {
                let user = client.patch_profile(user_id, &patch).await?;
                Some(Loaded::Users(vec![user]))
            }
            Self::SetPicture { picture } => {
                match picture {
                    Some((bytes, file_name)) => {
                        client.set_profile_image(user_id, bytes, file_name).await?
                    }
                    None => client.reset_profile_image(user_id).await?,
                }
                // The new `last_picture_update` refetches the picture.
                Some(Loaded::Users(vec![client.me().await?]))
            }
            Self::AddEmoji {
                name,
                image: (bytes, file_name),
            } => {
                let emoji = client
                    .create_emoji(user_id, &name, bytes, file_name)
                    .await?;
                Some(Loaded::Emoji(vec![emoji]))
            }
            Self::DeleteEmoji { emoji_id } => {
                client.delete_emoji(&emoji_id).await?;
                // Stored as deleted, so it leaves the list.
                Some(Loaded::Emoji(vec![matty_api::models::Emoji {
                    id: emoji_id,
                    delete_at: 1,
                    ..Default::default()
                }]))
            }
            Self::OpenDirect { user_ids } => {
                let channel = match user_ids.as_slice() {
                    [other] => client.direct_channel(user_id, other).await?,
                    others => {
                        let mut everyone = vec![user_id.to_owned()];
                        everyone.extend(others.iter().filter(|id| **id != user_id).cloned());
                        client.group_channel(&everyone).await?
                    }
                };
                // A conversation the user closed shows again.
                if let Some((category, name)) = matty_store::sidebar::show_preference(
                    &channel.kind,
                    &channel.id,
                    &channel.name,
                    user_id,
                ) {
                    client
                        .save_preferences(
                            user_id,
                            &[matty_api::models::Preference {
                                user_id: user_id.to_owned(),
                                category: category.to_owned(),
                                name,
                                value: "true".to_owned(),
                            }],
                        )
                        .await?;
                }
                let member = client.my_channel_member(&channel.id).await?;
                Some(Loaded::ready(channel, member))
            }
            Self::BrowseTeams => {
                let teams = pages(BROWSE_PAGES, |page| client.teams(page, PAGE)).await?;
                Some(Loaded::JoinableTeams(teams))
            }
            Self::JoinTeam { team_id } => {
                client.add_team_member(&team_id, user_id).await?;
                joined_team(client, user_id, team_id, results).await?
            }
            Self::JoinTeamByInvite { invite_id } => {
                let member = client.join_team_by_invite(&invite_id).await?;
                joined_team(client, user_id, member.team_id, results).await?
            }
            Self::CreateTeam { display_name, name } => {
                let team = client.create_team(&display_name, &name).await?;
                joined_team(client, user_id, team.id, results).await?
            }
            Self::LeaveTeam { team_id } => {
                client.remove_team_member(&team_id, user_id).await?;
                Some(Loaded::LeftTeam { team_id })
            }
            Self::JoinChannel { channel_id } => {
                let member = client.add_channel_member(&channel_id, user_id).await?;
                let channel = client.channel(&channel_id).await?;
                Some(Loaded::ready(channel, member))
            }
            Self::LeaveChannel { channel_id } => {
                client.remove_channel_member(&channel_id, user_id).await?;
                Some(Loaded::Left { channel_id })
            }
            Self::RemoveMember {
                channel_id,
                user_id,
            } => {
                client.remove_channel_member(&channel_id, &user_id).await?;
                Some(Loaded::Stats(client.channel_stats(&channel_id).await?))
            }
            Self::ArchiveChannel { channel_id } => {
                client.archive_channel(&channel_id).await?;
                Some(Loaded::Left { channel_id })
            }
            Self::UnarchiveChannel { channel_id } => {
                let channel = client.restore_channel(&channel_id).await?;
                let member = client.my_channel_member(&channel_id).await.ok();
                Some(Loaded::channel(channel, member))
            }
            Self::ConvertToPublic { channel_id } => {
                let channel = client.set_channel_privacy(&channel_id, false).await?;
                Some(Loaded::channel(channel, None))
            }
            Self::ConvertToPrivate { channel_id } => {
                let channel = client.set_channel_privacy(&channel_id, true).await?;
                Some(Loaded::channel(channel, None))
            }
            Self::ConvertGroup {
                channel_id,
                team_id,
                name,
                display_name,
            } => {
                let channel = client
                    .convert_group_to_channel(&channel_id, &team_id, &name, &display_name)
                    .await?;
                let member = client.my_channel_member(&channel_id).await?;
                // Ready opens it, in its new team.
                Some(Loaded::ready(channel, member))
            }
            Self::ChannelFiles {
                team_id,
                channel_id,
            } => {
                // The webapp's Channel files asks the same way: a file
                // search for everything in the channel.
                let mut query = SearchQuery::new(format!("channel:{channel_id}"));
                query.per_page = CHANNEL_FILES;
                query.include_deleted_channels = true;
                let mut files: Vec<_> = client
                    .search_files(&team_id, &query)
                    .await?
                    .ordered()
                    .filter(|file| file.delete_at == 0)
                    .cloned()
                    .collect();
                files.sort_by_key(|file| std::cmp::Reverse(file.create_at));
                Some(Loaded::change(ChangeSet::ChannelFiles {
                    channel_id,
                    files: files.into(),
                }))
            }
            Self::Roles { names } => {
                let roles = client.roles(&names).await?;
                Some(Loaded::change(ChangeSet::Roles(roles.into())))
            }
            Self::TeamRoles => {
                let members = client.my_team_members().await?;
                Some(Loaded::change(ChangeSet::TeamMembers(members.into())))
            }
            Self::NonMembers {
                team_id,
                channel_id,
                group_constrained,
            } => {
                let users = pages(PEOPLE_PAGES, |page| {
                    client.users_not_in_channel(
                        &team_id,
                        &channel_id,
                        group_constrained,
                        page,
                        PAGE,
                    )
                })
                .await?;
                Some(Loaded::people(users, |users| ChangeSet::NonMembers {
                    channel_id,
                    users,
                }))
            }
            Self::ProfileAttributes { user_id } => {
                // A server without them (before 10.5, or unlicensed)
                // refuses; the profile then shows none, quietly.
                let attributes = match client.profile_fields().await {
                    Ok(fields) if !fields.is_empty() => client
                        .profile_values(&user_id)
                        .await
                        .map(|values| matty_api::models::profile_attributes(&fields, &values))
                        .unwrap_or_default(),
                    _ => Vec::new(),
                };
                Some(Loaded::change(ChangeSet::ProfileAttributes {
                    user_id,
                    attributes: attributes.into(),
                }))
            }
            Self::OwnProfileAttributes { values } => {
                if let Some(values) = values {
                    client.set_profile_values(user_id, &values).await?;
                }
                // Unlicensed or older servers refuse: nothing to edit.
                let fields = client.profile_fields().await.unwrap_or_default();
                let values = if fields.is_empty() {
                    Default::default()
                } else {
                    client.profile_values(user_id).await?
                };
                let attributes = matty_api::models::profile_attributes(&fields, &values);
                Some(Loaded::Changes(vec![
                    ChangeSet::OwnProfileAttributes {
                        fields: fields.into(),
                        values: Arc::new(values),
                    },
                    ChangeSet::ProfileAttributes {
                        user_id: user_id.to_owned(),
                        attributes: attributes.into(),
                    },
                ]))
            }
            Self::ContentFlagging { team_id } => {
                // Unlicensed, or the admin left the team out: no reporting.
                let config = match client.content_flagging_on(&team_id).await {
                    Ok(true) => client.flag_config().await.ok().map(Arc::new),
                    _ => None,
                };
                Some(Loaded::change(ChangeSet::ContentFlagging {
                    team_id,
                    config,
                }))
            }
            Self::RevealPost { post_id } => Some(Loaded::Edited(Box::new(
                client.reveal_post(&post_id).await?,
            ))),
            Self::BurnPost { post_id } => {
                client.burn_post(&post_id).await?;
                Some(Loaded::Deleted { post_id })
            }
            // Its time ran out: the server leaves it out from now on, so
            // the copy here goes too.
            Self::ForgetPost { post_id } => Some(Loaded::Deleted { post_id }),
            Self::FlagPost {
                post_id,
                reason,
                comment,
            } => {
                client.flag_post(&post_id, &reason, &comment).await?;
                None
            }
            Self::JumpToDate {
                team_id,
                channel_id,
                days,
                time_zone_offset,
                collapsed_threads,
            } => {
                // No days asks for the channel's first message (#1842).
                let post_id = if days.is_empty() {
                    first_post_ever(client, &channel_id, collapsed_threads).await?
                } else {
                    first_post_on(
                        client,
                        &team_id,
                        &channel_id,
                        &days,
                        time_zone_offset,
                        collapsed_threads,
                    )
                    .await?
                };
                Some(Loaded::change(ChangeSet::DateJump {
                    channel_id,
                    date: days
                        .first()
                        .map(|(date, _)| date.clone())
                        .unwrap_or_default(),
                    post_id,
                }))
            }
            Self::CommonTeams { channel_id } => {
                let team_ids = client
                    .common_teams(&channel_id)
                    .await?
                    .into_iter()
                    .map(|team| team.id)
                    .collect();
                Some(Loaded::change(ChangeSet::CommonTeams {
                    channel_id,
                    team_ids,
                }))
            }
            Self::ChannelMembers { channel_id } => Some(channel_members(client, channel_id).await?),
            Self::SetChannelAdmin {
                channel_id,
                user_id,
                admin,
            } => {
                client
                    .set_channel_admin(&channel_id, &user_id, admin)
                    .await?;
                Some(channel_members(client, channel_id).await?)
            }
            Self::PatchChannel { channel_id, patch } => {
                let channel = client.patch_channel(&channel_id, &patch).await?;
                Some(Loaded::channel(channel, None))
            }
            Self::SetChannelNotifications { channel_id, props } => {
                client
                    .update_channel_notify_props(&channel_id, user_id, &props)
                    .await?;
                let member = client.my_channel_member(&channel_id).await?;
                let channel = client.channel(&channel_id).await?;
                Some(Loaded::channel(channel, Some(member)))
            }
            Self::SendTestNotification => {
                client.send_test_notification().await?;
                None
            }
            Self::SetReminder {
                post_id,
                target_time,
            } => {
                client
                    .set_post_reminder(user_id, &post_id, target_time)
                    .await?;
                None
            }
            Self::RunPostAction {
                post_id,
                action_id,
                selected_option,
                cookie,
            } => {
                client
                    .do_post_action(&post_id, &action_id, selected_option.as_deref(), &cookie)
                    .await?;
                Some(Loaded::change(ChangeSet::PostActionDone {
                    post_id,
                    action_id,
                }))
            }
            Self::SuggestCommands {
                team_id,
                channel_id,
                root_id,
                user_input,
            } => {
                let suggestions =
                    suggest_commands(client, &team_id, &channel_id, &root_id, &user_input).await;
                Some(Loaded::change(ChangeSet::CommandSuggestions {
                    channel_id,
                    root_id,
                    user_input,
                    suggestions: suggestions.into(),
                }))
            }
            Self::ExecuteCommand {
                team_id,
                channel_id,
                root_id,
                command,
            } => {
                let command = ExecuteCommand {
                    command,
                    channel_id,
                    team_id,
                    root_id,
                };
                let outcome = match client.execute_command(&command).await {
                    Ok(mut response) => {
                        response.goto_location =
                            on_server(client.base_url().as_str(), &response.goto_location);
                        Ok(response)
                    }
                    // Unknown, refused or broken: the server's words show
                    // where it was typed. Offline is the usual toast.
                    Err(ApiError::Server { message, .. }) => Err(message),
                    Err(error) => return Err(error),
                };
                Some(Loaded::change(ChangeSet::CommandRan {
                    channel_id: command.channel_id,
                    root_id: command.root_id,
                    command: command.command,
                    outcome,
                }))
            }
            Self::SubmitDialog {
                url,
                callback_id,
                state,
                channel_id,
                team_id,
                submission,
                cancelled,
                refresh,
            } => {
                let submit = SubmitDialogRequest {
                    kind: if refresh {
                        "refresh"
                    } else {
                        "dialog_submission"
                    }
                    .into(),
                    url,
                    callback_id,
                    state,
                    user_id: user_id.to_owned(),
                    channel_id,
                    team_id,
                    submission,
                    cancelled,
                };
                // A dialog showing an App's form goes back to the App (#226).
                if crate::apps::is_app_dialog(&submit.url) {
                    crate::apps::submit(client.clone(), submit, results.clone()).await;
                    return Ok(None);
                }
                let answer = client.submit_dialog(&submit).await?;
                Some(Loaded::change(ChangeSet::DialogSubmitted {
                    callback_id: submit.callback_id,
                    cancelled: submit.cancelled,
                    answer,
                }))
            }
            Self::SetPinned { post_id, pinned } => {
                if pinned {
                    client.pin_post(&post_id).await?;
                } else {
                    client.unpin_post(&post_id).await?;
                }
                None
            }
            Self::TeamNonMembers {
                team_id,
                group_constrained,
            } => {
                let users = pages(PEOPLE_PAGES, |page| {
                    client.users_not_in_team(&team_id, group_constrained, page, PAGE)
                })
                .await?;
                // The server leaves the invite id out for people who may
                // not invite.
                let invite_id = client.team(&team_id).await?.invite_id;
                Some(Loaded::people(users, |users| ChangeSet::TeamNonMembers {
                    team_id,
                    invite_id,
                    users,
                }))
            }
            Self::TeamAdmins { team_id } => {
                let admins = pages(PEOPLE_PAGES, |page| {
                    client.team_admin_users(&team_id, page, PAGE)
                })
                .await?;
                Some(Loaded::change(ChangeSet::TeamAdmins {
                    team_id,
                    admins: admins.into_iter().map(|user| user.id).collect(),
                }))
            }
            Self::TeamPeople { team_id } => Some(team_people(client, team_id).await?),
            Self::TeamAdmin {
                team_id,
                user_id,
                admin,
            } => {
                client.set_team_admin(&team_id, &user_id, admin).await?;
                Some(team_people(client, team_id).await?)
            }
            Self::RemoveFromTeam { team_id, user_id } => {
                client.remove_team_member(&team_id, &user_id).await?;
                Some(team_people(client, team_id).await?)
            }
            Self::TeamSettings { team_id } => {
                Some(Loaded::TeamSettings(Box::new(client.team(&team_id).await?)))
            }
            Self::PatchTeam { team_id, patch } => Some(Loaded::TeamSettings(Box::new(
                client.patch_team(&team_id, &patch).await?,
            ))),
            Self::SetTeamIcon { team_id, icon } => {
                match icon {
                    Some((bytes, file_name)) => {
                        client.set_team_icon(&team_id, bytes, file_name).await?
                    }
                    None => client.remove_team_icon(&team_id).await?,
                }
                // The new `last_team_icon_update` refetches the icon.
                Some(Loaded::TeamSettings(Box::new(client.team(&team_id).await?)))
            }
            Self::MoveThread {
                post_id,
                channel_id,
            } => {
                client.move_thread(&post_id, &channel_id).await?;
                None
            }
            Self::RegenerateInvite { team_id } => Some(Loaded::TeamSettings(Box::new(
                client.regenerate_invite_id(&team_id).await?,
            ))),
            Self::Sessions => Some(Loaded::change(ChangeSet::Sessions(
                sessions(client, user_id).await?.into(),
            ))),
            Self::CheckTerms { re_acceptance_days } => {
                let terms = client.terms_of_service().await?;
                let accepted = client.user_terms_of_service(user_id).await?;
                let now = web_time::SystemTime::now()
                    .duration_since(web_time::UNIX_EPOCH)
                    .map_or(0, |since| {
                        i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
                    });
                Some(Loaded::change(ChangeSet::Terms(
                    terms_needed(&terms, accepted.as_ref(), re_acceptance_days, now)
                        .then(|| Arc::new(terms)),
                )))
            }
            Self::AnswerTerms { terms_id, accepted } => {
                client
                    .answer_terms_of_service(user_id, &terms_id, accepted)
                    .await?;
                Some(Loaded::change(ChangeSet::Terms(None)))
            }
            Self::RevokeSession { session_id } => {
                client.revoke_session(user_id, &session_id).await?;
                Some(Loaded::change(ChangeSet::Sessions(
                    sessions(client, user_id).await?.into(),
                )))
            }
            Self::AuthorizedApps => Some(Loaded::change(ChangeSet::AuthorizedApps(
                client.authorized_oauth_apps(user_id).await?.into(),
            ))),
            Self::DeauthorizeApp { client_id } => {
                client.deauthorize_oauth_app(&client_id).await?;
                Some(Loaded::change(ChangeSet::AuthorizedApps(
                    client.authorized_oauth_apps(user_id).await?.into(),
                )))
            }
            Self::ChangePassword { current, new } => {
                client.change_password(user_id, &current, &new).await?;
                Some(Loaded::change(ChangeSet::PasswordChanged))
            }
            Self::DeactivateAccount => {
                client.set_user_active(user_id, false).await?;
                Some(Loaded::change(ChangeSet::Deactivated))
            }
            Self::MfaSecret => {
                let secret = client.generate_mfa_secret(user_id).await?;
                Some(Loaded::change(ChangeSet::MfaSecret(Arc::new(secret))))
            }
            Self::SetMfa { activate, code } => {
                client.set_mfa(user_id, activate, &code).await?;
                Some(Loaded::Mfa(client.me().await?))
            }
            Self::AccessTokens => Some(access_tokens(client, user_id, None).await?),
            Self::ChangeGroup(change) => {
                let archived = matches!(change, GroupChange::Archive { .. });
                let mut group_id = change.group_id().unwrap_or_default().to_owned();
                match change {
                    GroupChange::Create {
                        name,
                        display_name,
                        user_ids,
                    } => {
                        let group = client.create_group(&name, &display_name, &user_ids).await?;
                        group_id = group.id;
                    }
                    GroupChange::Rename {
                        name, display_name, ..
                    } => {
                        client.patch_group(&group_id, &name, &display_name).await?;
                    }
                    GroupChange::AddMembers { user_ids, .. } => {
                        client.add_group_members(&group_id, &user_ids).await?;
                    }
                    GroupChange::RemoveMembers { user_ids, .. } => {
                        client.remove_group_members(&group_id, &user_ids).await?;
                    }
                    GroupChange::Archive { .. } => {
                        client.archive_group(&group_id).await?;
                    }
                    GroupChange::Restore { .. } => {
                        client.restore_group(&group_id).await?;
                    }
                }
                // The server also says so over the WebSocket, but the
                // dialog that asked should not wait for it.
                let _ = results.send(crate::load::groups(client, user_id).await?);
                // An archived group has no people left to show.
                if archived {
                    None
                } else {
                    Some(group_members(client, group_id).await?)
                }
            }
            Self::Integrations { team_id } => {
                Some(integrations(client, team_id, None, None, false).await?)
            }
            Self::FileLink { file_id } => {
                let link = client.file_link(&file_id).await?;
                Some(Loaded::change(ChangeSet::FileLink { file_id, link }))
            }
            Self::ChangeIntegration(change) => {
                let team_id = change.team_id().to_owned();
                // A secret shows once, with the lists.
                let mut secret = None;
                let mut created = None;
                let validated = matches!(change, IntegrationChange::ValidateConnection { .. });
                match change {
                    IntegrationChange::CreateWebhook {
                        channel_id,
                        display_name,
                        description,
                        ..
                    } => {
                        let hook = client
                            .create_incoming_webhook(&channel_id, &display_name, &description)
                            .await?;
                        created = Some(hook.id);
                    }
                    IntegrationChange::DeleteWebhook { hook_id, .. } => {
                        client.delete_incoming_webhook(&hook_id).await?;
                    }
                    IntegrationChange::CreateCommand(command) => {
                        created = Some(client.create_command(&command).await?.id);
                    }
                    IntegrationChange::DeleteCommand { command_id, .. } => {
                        client.delete_command(&command_id).await?;
                    }
                    IntegrationChange::UpdateWebhook(hook) => {
                        client.update_incoming_webhook(&hook).await?;
                    }
                    IntegrationChange::UpdateCommand(command) => {
                        client.update_command(&command).await?;
                    }
                    IntegrationChange::CreateOutgoing(hook) => {
                        created = Some(client.create_outgoing_webhook(&hook).await?.id);
                    }
                    IntegrationChange::UpdateOutgoing(hook) => {
                        client.update_outgoing_webhook(&hook).await?;
                    }
                    IntegrationChange::DeleteOutgoing { hook_id, .. } => {
                        client.delete_outgoing_webhook(&hook_id).await?;
                    }
                    IntegrationChange::CreateBot {
                        username,
                        display_name,
                        description,
                        ..
                    } => {
                        let bot = client
                            .create_bot(&username, &display_name, &description)
                            .await?;
                        created = Some(bot.user_id);
                    }
                    IntegrationChange::UpdateBot { bot, .. } => {
                        client.patch_bot(&bot).await?;
                    }
                    IntegrationChange::SetBotActive {
                        user_id, active, ..
                    } => {
                        client.set_bot_active(&user_id, active).await?;
                    }
                    IntegrationChange::BotToken {
                        user_id,
                        description,
                        ..
                    } => {
                        let token = client.create_access_token(&user_id, &description).await?;
                        secret = Some(token.token);
                    }
                    IntegrationChange::CreateApp { app, .. } => {
                        let made = client.create_oauth_app(&app).await?;
                        secret = Some(made.client_secret);
                        created = Some(made.id);
                    }
                    IntegrationChange::UpdateApp { app, .. } => {
                        client.update_oauth_app(&app).await?;
                    }
                    IntegrationChange::DeleteApp { app_id, .. } => {
                        client.delete_oauth_app(&app_id).await?;
                    }
                    IntegrationChange::RegenerateAppSecret { app_id, .. } => {
                        let app = client.regenerate_oauth_secret(&app_id).await?;
                        secret = Some(app.client_secret);
                    }
                    // Nothing to show once, so the list comes back.
                    IntegrationChange::CreateConnection { connection, .. } => {
                        client
                            .create_outgoing_oauth_connection(&team_id, &connection)
                            .await?;
                    }
                    IntegrationChange::UpdateConnection { connection, .. } => {
                        client
                            .update_outgoing_oauth_connection(&team_id, &connection)
                            .await?;
                    }
                    IntegrationChange::ValidateConnection { connection, .. } => {
                        client
                            .validate_outgoing_oauth_connection(&team_id, &connection)
                            .await?;
                    }
                    IntegrationChange::DeleteConnection { connection_id, .. } => {
                        client
                            .delete_outgoing_oauth_connection(&connection_id)
                            .await?;
                    }
                }
                Some(integrations(client, team_id, created, secret, validated).await?)
            }
            Self::GroupMembers { group_id } => Some(group_members(client, group_id).await?),
            Self::CreateAccessToken { description } => {
                let created = client.create_access_token(user_id, &description).await?;
                Some(access_tokens(client, user_id, Some(created)).await?)
            }
            Self::SetAccessTokenActive { token_id, active } => {
                client.set_access_token_active(&token_id, active).await?;
                Some(access_tokens(client, user_id, None).await?)
            }
            Self::RevokeAccessToken { token_id } => {
                client.revoke_access_token(&token_id).await?;
                Some(access_tokens(client, user_id, None).await?)
            }
            Self::AddTeamMembers { team_id, user_ids } => {
                let outcomes = client.add_team_members(&team_id, &user_ids).await?;
                Some(Loaded::change(ChangeSet::Invites {
                    team_id,
                    outcomes: outcomes.into(),
                }))
            }
            Self::InviteByEmail {
                team_id,
                emails,
                guest_channels,
                message,
            } => {
                let outcomes = if guest_channels.is_empty() {
                    client.invite_by_email(&team_id, &emails).await?
                } else {
                    client
                        .invite_guests_by_email(&team_id, &emails, &guest_channels, &message)
                        .await?
                };
                Some(Loaded::change(ChangeSet::Invites {
                    team_id,
                    outcomes: outcomes.into(),
                }))
            }
            Self::AddMembers {
                channel_id,
                user_ids,
            } => {
                for id in &user_ids {
                    client.add_channel_member(&channel_id, id).await?;
                }
                Some(Loaded::Stats(client.channel_stats(&channel_id).await?))
            }
            Self::CreateChannel {
                team_id,
                name,
                display_name,
                purpose,
                private,
            } => {
                let new = NewChannel {
                    team_id,
                    name,
                    display_name,
                    purpose,
                    kind: if private { "P" } else { "O" }.into(),
                };
                let channel = client.create_channel(&new).await?;
                let member = client.my_channel_member(&channel.id).await?;
                Some(Loaded::ready(channel, member))
            }
        })
    }
}

/// The first message in `channel_id` on the first of `days` (`YYYY-MM-DD`
/// and its start in ms) that has any; with collapsed threads, the first
/// thread root. The server's date search lists only a day's newest
/// posts, so one of them is an anchor and the channel's history is read
/// back from it to the day's start.
async fn first_post_on(
    client: &Client,
    team_id: &str,
    channel_id: &str,
    days: &[(String, i64)],
    time_zone_offset: i32,
    collapsed_threads: bool,
) -> Result<Option<String>, ApiError> {
    // A message, not a join or a header change, which the channel may hide.
    let message = |post: &matty_api::models::Post| !post.kind.starts_with("system_");
    let shown = |post: &matty_api::models::Post| {
        message(post) && (!collapsed_threads || post.root_id.is_empty())
    };
    for (date, start) in days {
        let mut query = SearchQuery::new(format!("in:{channel_id} on:{date}"));
        query.time_zone_offset = time_zone_offset;
        query.per_page = DATE_JUMP_PAGE;
        query.include_deleted_channels = true;
        let found = client.search_posts(team_id, &query).await?;
        let Some(anchor) = found.list.ordered().min_by_key(|post| post.create_at) else {
            continue;
        };
        let mut first = shown(anchor).then(|| (anchor.create_at, anchor.id.clone()));
        let mut before = anchor.id.clone();
        for _ in 0..DATE_JUMP_PAGES {
            let page = client
                .channel_posts(
                    channel_id,
                    &PostsQuery::before(before.clone(), DATE_JUMP_PAGE)
                        .collapsed_threads(collapsed_threads),
                )
                .await?;
            let mut reached_start = page.order.is_empty();
            for post in page.ordered() {
                if post.create_at < *start {
                    reached_start = true;
                } else if shown(post) && first.as_ref().is_none_or(|(at, _)| post.create_at < *at) {
                    first = Some((post.create_at, post.id.clone()));
                }
            }
            match page.ordered().min_by_key(|post| post.create_at) {
                Some(oldest) if !reached_start => before = oldest.id.clone(),
                _ => break,
            }
        }
        if let Some((_, id)) = first {
            return Ok(Some(id));
        }
        // Only replies that day, with threads collapsed: the first one's
        // thread.
        if message(anchor) && !anchor.root_id.is_empty() {
            return Ok(Some(anchor.root_id.clone()));
        }
    }
    Ok(None)
}

/// The first message in `channel_id` ever, for "Go to the first message"
/// (#1842). The channel's posts come newest first by page, so the last page
/// with any holds the oldest: found by doubling the page, then halving the
/// gap. Joins and other notices before the first message are stepped over.
async fn first_post_ever(
    client: &Client,
    channel_id: &str,
    collapsed_threads: bool,
) -> Result<Option<String>, ApiError> {
    let shown = |post: &matty_api::models::Post| {
        !post.kind.starts_with("system_") && (!collapsed_threads || post.root_id.is_empty())
    };
    let page = |page: u32| {
        PostsQuery {
            page,
            ..PostsQuery::latest(DATE_JUMP_PAGE)
        }
        .collapsed_threads(collapsed_threads)
    };
    let mut last = client.channel_posts(channel_id, &page(0)).await?;
    // `full` has posts; `empty`, when known, has none.
    let (mut full, mut empty) = (0u32, None::<u32>);
    while (last.order.len() as u32) == DATE_JUMP_PAGE {
        let probe = match empty {
            None => (full * 2).max(1),
            Some(empty) if empty - full > 1 => full + (empty - full) / 2,
            Some(_) => break,
        };
        let list = client.channel_posts(channel_id, &page(probe)).await?;
        if list.order.is_empty() {
            empty = Some(probe);
        } else {
            full = probe;
            last = list;
        }
    }
    let Some(mut oldest) = last.ordered().min_by_key(|post| post.create_at).cloned() else {
        return Ok(None);
    };
    for _ in 0..DATE_JUMP_PAGES {
        if shown(&oldest) {
            return Ok(Some(oldest.id));
        }
        let newer = client
            .channel_posts(
                channel_id,
                &PostsQuery::after(oldest.id.clone(), DATE_JUMP_PAGE)
                    .collapsed_threads(collapsed_threads),
            )
            .await?;
        let mut posts: Vec<_> = newer.ordered().cloned().collect();
        posts.sort_by_key(|post| post.create_at);
        match posts.iter().find(|post| shown(post)) {
            Some(post) => return Ok(Some(post.id.clone())),
            None => match posts.pop() {
                Some(post) => oldest = post,
                None => return Ok(None),
            },
        }
    }
    Ok(None)
}

/// What may come next in a slash command: the server's suggestions, or on
/// a server without them, the team's commands that start with what was
/// typed. Suggestions are a nicety, so a failure is none.
async fn suggest_commands(
    client: &Client,
    team_id: &str,
    channel_id: &str,
    root_id: &str,
    user_input: &str,
) -> Vec<matty_api::models::CommandSuggestion> {
    match client
        .command_suggestions(team_id, user_input, channel_id, root_id)
        .await
    {
        Ok(found) => return found,
        Err(error) => tracing::debug!(%error, "no command suggestions; listing commands"),
    }
    // Only a command name has suggestions this way.
    let Some(typed) = user_input
        .strip_prefix('/')
        .filter(|typed| !typed.contains(char::is_whitespace))
    else {
        return Vec::new();
    };
    match client.autocomplete_commands(team_id).await {
        Ok(commands) => command_names(&commands, typed),
        Err(error) => {
            tracing::warn!(%error, "could not list commands");
            Vec::new()
        }
    }
}

/// The commands whose trigger starts with `typed`, as suggestions.
pub(crate) fn command_names(
    commands: &[matty_api::models::SlashCommand],
    typed: &str,
) -> Vec<matty_api::models::CommandSuggestion> {
    let typed = typed.to_lowercase();
    let mut found: Vec<_> = commands
        .iter()
        .filter(|command| command.auto_complete && command.delete_at == 0)
        .filter(|command| command.trigger.to_lowercase().starts_with(&typed))
        .map(|command| matty_api::models::CommandSuggestion {
            complete: command.trigger.clone(),
            suggestion: command.trigger.clone(),
            hint: command.auto_complete_hint.clone(),
            description: if command.auto_complete_desc.is_empty() {
                command.description.clone()
            } else {
                command.auto_complete_desc.clone()
            },
            icon_data: String::new(),
        })
        .collect();
    found.sort_by(|a, b| a.complete.cmp(&b.complete));
    found.dedup_by(|a, b| a.complete == b.complete);
    found
}

/// `location` as a URL: a path such as `/team/channels/name` is on the
/// server at `base`; anything else stays as it is.
pub(crate) fn on_server(base: &str, location: &str) -> String {
    if !location.starts_with('/') || location.starts_with("//") {
        return location.to_owned();
    }
    let root = base.trim_end_matches('/');
    format!("{root}{location}")
}

/// A channel's people and which of them are its admins (#208), up to
/// [`PEOPLE_PAGES`] pages of each.
async fn channel_members(client: &Client, channel_id: String) -> Result<Loaded, ApiError> {
    let users = pages(PEOPLE_PAGES, |page| {
        client.channel_users(&channel_id, page, PAGE)
    })
    .await?;
    let members = pages(PEOPLE_PAGES, |page| {
        client.channel_members(&channel_id, page, PAGE)
    })
    .await?;
    let admins = members
        .into_iter()
        .filter(is_channel_admin)
        .map(|member| member.user_id)
        .collect();
    Ok(Loaded::people(users, |users| ChangeSet::ChannelMembers {
        channel_id,
        users,
        admins,
    }))
}

/// Whether a membership makes its member a channel admin.
fn is_channel_admin(member: &matty_api::models::ChannelMember) -> bool {
    member.scheme_admin
        || member
            .roles
            .split_whitespace()
            .any(|role| role == "channel_admin")
}

/// The user's sessions, most recently active first.
async fn sessions(
    client: &matty_api::Client,
    user_id: &str,
) -> Result<Vec<matty_api::models::Session>, matty_api::ApiError> {
    let mut sessions = client.sessions(user_id).await?;
    sessions.sort_by_key(|session| std::cmp::Reverse(session.last_activity_at));
    Ok(sessions)
}

/// A team's integrations. A kind the server has off, or the user may not
/// manage, comes back empty; only when every kind fails is it an error.
async fn integrations(
    client: &Client,
    team_id: String,
    created: Option<String>,
    secret: Option<String>,
    validated: bool,
) -> Result<Loaded, ApiError> {
    let (hooks, commands, outgoing, bots, apps, connections) = tokio::join!(
        client.incoming_webhooks(&team_id),
        client.custom_commands(&team_id),
        client.outgoing_webhooks(&team_id),
        client.bots(),
        client.oauth_apps(),
        client.outgoing_oauth_connections(&team_id)
    );
    let hooks = match (hooks, &commands, &outgoing, &bots, &apps, &connections) {
        (Err(error), Err(_), Err(_), Err(_), Err(_), Err(_)) => return Err(error),
        (hooks, ..) => hooks.unwrap_or_default(),
    };
    Ok(Loaded::change(ChangeSet::Integrations(Arc::new(
        Integrations {
            team_id,
            hooks: hooks.into(),
            commands: commands.unwrap_or_default().into(),
            outgoing: outgoing.unwrap_or_default().into(),
            bots: bots.unwrap_or_default().into(),
            apps: apps.unwrap_or_default().into(),
            connections: connections.unwrap_or_default().into(),
            created,
            secret,
            validated,
        },
    ))))
}

/// A team's people and which of them are its admins, for Team members
/// (#988).
async fn team_people(client: &Client, team_id: String) -> Result<Loaded, ApiError> {
    let users = pages(PEOPLE_PAGES, |page| client.team_users(&team_id, page, PAGE)).await?;
    let members = pages(PEOPLE_PAGES, |page| {
        client.team_members(&team_id, page, PAGE)
    })
    .await?;
    let admins = members
        .into_iter()
        .filter(|member| {
            member.delete_at == 0
                && (member.scheme_admin
                    || member.roles.split_whitespace().any(|r| r == "team_admin"))
        })
        .map(|member| member.user_id)
        .collect();
    Ok(Loaded::people(users, |users| ChangeSet::TeamPeople {
        team_id,
        users,
        admins,
    }))
}

/// Loads a team the user just joined as the initial load would, then says
/// it is joined. The `added_to_team` event may load it too; the store takes
/// the same rows twice.
async fn joined_team(
    client: &Client,
    user_id: &str,
    team_id: String,
    results: &UnboundedSender<Loaded>,
) -> Result<Option<Loaded>, ApiError> {
    let teams = client.my_teams().await?;
    let Some(team) = teams.into_iter().find(|team| team.id == team_id) else {
        return Ok(None);
    };
    // The engine is gone once the receiver is: nothing waits for these.
    results.send(Loaded::TeamInfo(Box::new(team))).ok();
    results
        .send(crate::load::team(client, user_id, &team_id).await?)
        .ok();
    Ok(Some(Loaded::change(ChangeSet::TeamJoined { team_id })))
}

/// Whether the user must accept `terms` first, as the official client
/// decides: they never accepted these terms (an admin's edit makes new
/// ones), or their acceptance is older than `re_acceptance_days`.
pub(crate) fn terms_needed(
    terms: &matty_api::models::TermsOfService,
    accepted: Option<&matty_api::models::UserTermsOfService>,
    re_acceptance_days: u64,
    now: i64,
) -> bool {
    if terms.id.is_empty() {
        return false;
    }
    let Some(accepted) = accepted.filter(|accepted| accepted.terms_of_service_id == terms.id)
    else {
        return true;
    };
    let period = i64::try_from(re_acceptance_days)
        .unwrap_or(i64::MAX / 86_400_000)
        .saturating_mul(86_400_000);
    period > 0 && now - accepted.create_at > period
}

/// The user's personal access tokens, after the one just `created`.
async fn access_tokens(
    client: &Client,
    user_id: &str,
    created: Option<matty_api::AccessToken>,
) -> Result<Loaded, ApiError> {
    Ok(Loaded::change(ChangeSet::AccessTokens {
        created: created.map(Arc::new),
        tokens: client.access_tokens(user_id).await?.into(),
    }))
}

/// The first page of a group's people.
async fn group_members(client: &Client, group_id: String) -> Result<Loaded, ApiError> {
    let page = client.group_members(&group_id).await?;
    Ok(Loaded::people(page.members, |members| {
        ChangeSet::GroupMembers {
            group_id,
            members,
            total: page.total_member_count,
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A log line may print a request, so it never says what is in it.
    #[test]
    fn debug_shows_the_action_only() {
        let password = Request::ChangePassword {
            current: "old secret".into(),
            new: "new secret".into(),
        };
        assert_eq!(format!("{password:?}"), "Request(change your password)");
    }

    #[test]
    fn terms_are_needed_until_accepted_and_again_once_too_old() {
        use matty_api::models::{TermsOfService, UserTermsOfService};
        let day = 86_400_000;
        let terms = TermsOfService {
            id: "t2".into(),
            text: "Be kind.".into(),
        };
        let accepted = |id: &str, at: i64| UserTermsOfService {
            terms_of_service_id: id.into(),
            create_at: at,
        };
        assert!(terms_needed(&terms, None, 0, 10 * day));
        // An admin edited the terms since.
        assert!(terms_needed(
            &terms,
            Some(&accepted("t1", 9 * day)),
            0,
            10 * day
        ));
        assert!(!terms_needed(
            &terms,
            Some(&accepted("t2", day)),
            0,
            400 * day
        ));
        assert!(!terms_needed(
            &terms,
            Some(&accepted("t2", day)),
            30,
            20 * day
        ));
        assert!(terms_needed(
            &terms,
            Some(&accepted("t2", day)),
            30,
            40 * day
        ));
        // No terms written yet.
        assert!(!terms_needed(&TermsOfService::default(), None, 0, day));
    }

    #[test]
    fn command_paths_are_on_the_server() {
        let base = "https://chat.example.com/mm/";
        assert_eq!(
            on_server(base, "/team/channels/town-square"),
            "https://chat.example.com/mm/team/channels/town-square"
        );
        assert_eq!(
            on_server(base, "https://example.org/x"),
            "https://example.org/x"
        );
        assert_eq!(on_server(base, ""), "");
    }

    #[test]
    fn listed_commands_suggest_names() {
        let command = |trigger: &str, auto_complete: bool| matty_api::models::SlashCommand {
            trigger: trigger.into(),
            auto_complete,
            auto_complete_desc: format!("{trigger} it"),
            ..Default::default()
        };
        let commands = [
            command("shrug", true),
            command("shortcuts", true),
            command("secret", false),
            command("me", true),
        ];
        let names: Vec<String> = command_names(&commands, "Sh")
            .into_iter()
            .map(|found| found.complete)
            .collect();
        assert_eq!(names, ["shortcuts", "shrug"]);
    }
}
