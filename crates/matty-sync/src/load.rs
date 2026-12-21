//! Initial load (PLAN §6.3): what the engine fetches on connect. Fetching
//! runs in tasks on the sync runtime; every result comes back to the engine
//! loop as a [`Loaded`] message, which writes it in one transaction.

use std::collections::BTreeSet;
use std::sync::Arc;

use matty_api::models::{
    Channel, ChannelMember, ChannelStats, Emoji, PostList, Preference, SidebarCategories, Status,
    Team, User, UserThread,
};
use matty_api::ws::WsSignal;
use matty_api::{ApiError, Client, Fetched, PostsQuery, ServerCapabilities, ThreadsQuery};
use tokio::sync::mpsc::UnboundedSender;

use crate::ChangeSet;
use crate::events::Fetch;

/// Posts fetched on each side of the first unread when a channel opens.
pub(crate) const OPEN_LIMIT: u32 = 60;

/// A result of the load, for the engine to write.
#[derive(Debug)]
pub(crate) enum Loaded {
    /// A server answer about a channel's bookmarks (#226).
    Bookmarks(crate::bookmarks::BookmarksLoaded),
    /// The server's calls, or `None` when it did not answer.
    Calls(Option<crate::calls::Fetched>),
    /// Change sets to publish as they are: the server's answer to a view,
    /// which nothing here keeps.
    Changes(Vec<ChangeSet>),
    /// Profiles fetched for authors the cache did not have.
    Users(Vec<User>),
    /// Who the user is and what the server offers.
    Account {
        me: Box<User>,
        capabilities: Box<ServerCapabilities>,
        preferences: Vec<Preference>,
        teams: Vec<Team>,
    },
    /// One team's channels and sidebar, with the people its direct
    /// messages are with.
    Team {
        team_id: String,
        channels: Vec<Channel>,
        members: Vec<ChannelMember>,
        categories: SidebarCategories,
        users: Vec<User>,
        /// The other people in the team's group messages, which the app
        /// names by them.
        group_users: Vec<User>,
    },
    /// A team could not load; the others carry on.
    TeamFailed {
        team_id: String,
        error: String,
        /// How many times it has failed in a row.
        attempt: u32,
    },
    /// A channel the user opened or joined, to store and switch to.
    Ready {
        channel: Box<Channel>,
        member: Box<ChannelMember>,
    },
    /// The user left a channel.
    Left { channel_id: String },
    /// The account itself could not load.
    Failed(String),
    /// Time to load the account again after that many failures in a row.
    LoadDue { failures: u32 },
    /// The server refused the session token.
    Expired,
    /// The server requires multi-factor authentication and the user has
    /// not set it up (#1284): it refuses everything else until they do.
    MfaRequired(matty_api::models::User),
    /// Custom emoji.
    Emoji(Vec<Emoji>),
    /// The user's drafts on the server, for one team and its direct
    /// messages (only when the server syncs drafts).
    Drafts(Vec<matty_api::models::Draft>),
    /// The status batch window closed (#135).
    StatusesDue,
    /// Time to ask for statuses again, for poll number `poll`.
    StatusesPoll { poll: u64 },
    /// Every team has been tried.
    Done,
    /// An opened channel's posts around the first unread.
    Posts { channel_id: String, posts: PostList },
    /// A page of an opened thread from the server: its newest replies
    /// with the root, or with `older` the page before the oldest reply
    /// loaded; `None` when it failed.
    Thread {
        root_id: String,
        posts: Option<PostList>,
        older: bool,
        /// The server has no such root (404): a data retention policy, or
        /// a delete, took it.
        gone: bool,
    },
    /// A further page of a team's followed threads, or `None` when it
    /// failed.
    MoreThreads {
        team_id: String,
        threads: Option<matty_api::models::UserThreads>,
    },
    /// An opened channel's counts.
    Stats(ChannelStats),
    /// The teams open to join, the user's own among them.
    JoinableTeams(Vec<matty_api::models::Team>),
    /// The server agreed that the user left a team.
    LeftTeam { team_id: String },
    /// A page of older posts for a channel, or `None` when it failed.
    Older {
        channel_id: String,
        posts: Option<matty_api::models::PostList>,
    },
    /// A page of newer posts for a channel's history window, or `None`.
    Newer {
        channel_id: String,
        posts: Option<matty_api::models::PostList>,
    },
    /// A post with a page on each side of it, or `None`.
    Around {
        channel_id: String,
        posts: Option<Box<Around>>,
    },
    /// An upload's progress, file id or failure.
    Upload {
        upload_id: String,
        state: crate::change::UploadState,
    },
    /// A file's image from the server; `None` when it has none.
    Image {
        file_id: String,
        size: crate::change::ImageSize,
        image: Option<(Vec<u8>, String)>,
    },
    /// Who matches a typed `@name`, channel members first.
    Suggested { term: String, users: Vec<User> },
    /// A link's Open Graph data, or `None` when it has none.
    LinkPreview {
        url: String,
        graph: Option<matty_api::models::OpenGraph>,
    },
    /// An outside image, or `None` when the URL gave none.
    RemoteImage {
        url: String,
        image: Option<(Vec<u8>, String)>,
    },
    /// A picture at a version, or `None` when the server gave none.
    Picture {
        picture: crate::Picture,
        id: String,
        version: i64,
        image: Option<(Vec<u8>, String)>,
    },
    /// Search results, best first.
    Search {
        terms: String,
        page: u32,
        posts: Vec<matty_api::models::Post>,
        more: bool,
        files: Vec<matty_api::models::FileInfo>,
        /// The results' channels that the cache lacked.
        channels: Vec<matty_api::models::Channel>,
    },
    /// A listing's posts, newest first.
    Listing {
        listing: crate::Listing,
        posts: Vec<matty_api::models::Post>,
    },
    /// A team as its settings show it.
    TeamSettings(Box<matty_api::models::Team>),
    /// The signed-in user after multi-factor authentication changed.
    Mfa(matty_api::models::User),
    /// An opened channel's posts could not load.
    PostsFailed { channel_id: String, error: String },
    /// A channel an event named, with the user's membership when they have one.
    Channel {
        channel: Box<Channel>,
        member: Option<Box<ChannelMember>>,
    },
    /// A team the user joined; its channels follow as [`Loaded::Team`].
    TeamInfo(Box<Team>),
    /// A team's sidebar categories, reloaded.
    Categories {
        team_id: String,
        categories: SidebarCategories,
    },
    /// The server's config or license changed.
    Capabilities(Box<ServerCapabilities>),
    /// Something from the WebSocket.
    Ws(WsSignal),
    /// A muted channel's unread posts, for [`Fetch::UnreadPosts`].
    UnreadPosts { channel_id: String, posts: PostList },
    /// What changed in a channel since its cursor, deletes included.
    Since { channel_id: String, posts: PostList },
    /// A channel's latest page, replacing its cached posts after a long gap.
    Reset { channel_id: String, posts: PostList },
    /// Threads that changed in a team since its cursor.
    Threads {
        team_id: String,
        threads: Vec<UserThread>,
        /// The server's count of the team's followed threads, when the
        /// answer carried it.
        total: Option<i64>,
    },
    /// A resync finished.
    Resynced,
    /// The server has a queued post.
    Sent {
        pending_post_id: String,
        post: Box<matty_api::models::Post>,
    },
    /// One of a queued post's offline files is on the server (#194).
    FileUp {
        pending_post_id: String,
        /// The local path it was read from.
        path: String,
        file_id: String,
    },
    /// A queued post could not be sent.
    SendFailed {
        pending_post_id: String,
        error: String,
        /// The network or the server failed rather than the post: it stays
        /// queued and goes again later.
        transient: bool,
        /// The server answered, with a fault of its own (5xx).
        server_fault: bool,
    },
    /// Time to try a channel's queued sends again after a transient
    /// failure.
    Drain { channel_id: String },
    /// An edit the user made, as the server stored it.
    Edited(Box<matty_api::models::Post>),
    /// A held delete's time may have come (#1542).
    DeleteDue,
    /// A delete the user made went through.
    Deleted { post_id: String },
    /// The read state after marking a post unread.
    Unread(Box<matty_api::models::ChannelUnreadAt>),
    /// A reaction the store already shows did not reach the server.
    /// `error` is `None` when the server could not be reached.
    ReactFailed {
        reaction: Box<matty_api::models::Reaction>,
        added: bool,
        error: Option<String>,
    },
    /// A command's server call failed; `error` is `None` when the server
    /// could not be reached, which the app tells as being offline.
    WriteFailed {
        action: &'static str,
        target: String,
        error: Option<String>,
    },
    /// A listing could not reach the server: the cache answers instead.
    ListingOffline(crate::Listing),
    /// The user's scheduled messages changed (#220).
    Scheduled(crate::priority::ScheduledChange),
    /// The server took an acknowledgement, or taking one back.
    Acknowledged {
        ack: matty_api::models::PostAcknowledgement,
        acknowledged: bool,
    },
    /// An acknowledgement the store already shows did not reach the
    /// server; `error` is `None` when it could not be reached.
    AckFailed {
        ack: matty_api::models::PostAcknowledgement,
        acknowledged: bool,
        error: Option<String>,
    },
    /// People to keep in the cache, and the change set that lists them.
    People {
        users: Arc<[User]>,
        change: ChangeSet,
    },
}

impl Loaded {
    /// One change set to publish as it is.
    pub(crate) fn change(change: ChangeSet) -> Self {
        Self::Changes(vec![change])
    }

    /// `users`, in the change set `list` makes of them.
    pub(crate) fn people(users: Vec<User>, list: impl FnOnce(Arc<[User]>) -> ChangeSet) -> Self {
        let users: Arc<[User]> = users.into();
        Self::People {
            change: list(users.clone()),
            users,
        }
    }

    pub(crate) fn statuses(statuses: Vec<Status>) -> Self {
        Self::change(ChangeSet::Presence(statuses.into()))
    }

    pub(crate) fn channel(channel: Channel, member: Option<ChannelMember>) -> Self {
        Self::Channel {
            channel: Box::new(channel),
            member: member.map(Box::new),
        }
    }

    pub(crate) fn ready(channel: Channel, member: ChannelMember) -> Self {
        Self::Ready {
            channel: Box::new(channel),
            member: Box::new(member),
        }
    }
}

/// The groups `@name` mentions, and which of them the user is in.
pub(crate) async fn groups(client: &Client, user_id: &str) -> Result<Loaded, ApiError> {
    let (groups, mine) =
        tokio::try_join!(client.mentionable_groups(), client.user_groups(user_id))?;
    Ok(Loaded::change(ChangeSet::Groups {
        groups: groups.into(),
        mine: mine.into_iter().map(|group| group.id).collect(),
    }))
}

/// Runs a fetch an event asked for. Failures are logged: the next resync
/// brings the cache back in line.
pub(crate) async fn fetch(
    client: Client,
    user_id: String,
    what: Fetch,
    results: UnboundedSender<Loaded>,
) {
    let outcome: Result<Loaded, ApiError> = async {
        match &what {
            Fetch::Channel(channel_id) => {
                let channel = client.channel(channel_id).await?;
                // Not a member (a public channel someone else made): the
                // sidebar leaves it out, but posts and names still resolve.
                let member = client.my_channel_member(channel_id).await.ok();
                Ok(Loaded::channel(channel, member))
            }
            Fetch::Team(team_id) => {
                let teams = client.my_teams().await?;
                let Some(joined) = teams.into_iter().find(|t| &t.id == team_id) else {
                    return Ok(Loaded::Changes(Vec::new()));
                };
                let _ = results.send(Loaded::TeamInfo(Box::new(joined)));
                team(&client, &user_id, team_id).await
            }
            Fetch::Categories(team_id) => Ok(Loaded::Categories {
                team_id: team_id.clone(),
                categories: client.sidebar_categories(team_id).await?,
            }),
            Fetch::Capabilities => {
                let capabilities = client.capabilities().await?;
                Ok(Loaded::Capabilities(Box::new(capabilities)))
            }
            Fetch::Groups => groups(&client, &user_id).await,
            Fetch::Stats(channel_id) => client.channel_stats(channel_id).await.map(Loaded::Stats),
            Fetch::UnreadPosts {
                channel_id,
                collapsed_threads,
            } => {
                let limit = u32::try_from(crate::muted::UNREAD_POSTS).unwrap_or(u32::MAX);
                let posts = client
                    .posts_around_unread(&user_id, channel_id, 0, limit, *collapsed_threads)
                    .await?;
                Ok(Loaded::UnreadPosts {
                    channel_id: channel_id.clone(),
                    posts,
                })
            }
        }
    }
    .await;
    match outcome {
        Ok(loaded) => {
            let _ = results.send(loaded);
        }
        Err(error) => tracing::warn!(?what, %error, "a fetch for an event failed"),
    }
}

/// Sends what a load brought, or logs that `what` did not come.
fn send_or_log(results: &UnboundedSender<Loaded>, what: &str, loaded: Result<Loaded, ApiError>) {
    match loaded {
        Ok(loaded) => {
            let _ = results.send(loaded);
        }
        Err(error) => tracing::warn!(%error, "could not load {what}"),
    }
}

/// A team that failed to load, for the `attempt`th time in a row.
fn team_failed(team_id: String, error: &ApiError, attempt: u32) -> Loaded {
    Loaded::TeamFailed {
        team_id,
        error: error.to_string(),
        attempt,
    }
}

/// The error a server that enforces multi-factor authentication answers
/// every call with until the user sets it up.
const MFA_REQUIRED: &str = "api.context.mfa_required.app_error";

/// Loads the account, then every team, drafts, scheduled messages and
/// custom emoji at once, and statuses once the teams are in.
pub(crate) async fn run(client: Client, results: UnboundedSender<Loaded>) {
    let account = tokio::try_join!(
        client.me(),
        client.capabilities(),
        client.preferences(),
        client.my_teams(),
    );
    let (me, capabilities, preferences, teams) = match account {
        Ok(account) => account,
        Err(matty_api::ApiError::Server { status: 401, .. }) => {
            let _ = results.send(Loaded::Expired);
            return;
        }
        // The server still answers `users/me`, so the setup knows whose.
        Err(error) if error.id() == Some(MFA_REQUIRED) => {
            let _ = results.send(match client.me().await {
                Ok(me) => Loaded::MfaRequired(me),
                Err(error) => Loaded::Failed(error.to_string()),
            });
            return;
        }
        Err(error) => {
            let _ = results.send(Loaded::Failed(error.to_string()));
            return;
        }
    };
    let user_id = me.id.clone();
    let team_ids: Vec<String> = teams
        .iter()
        .filter(|team| team.delete_at == 0)
        .map(|team| team.id.clone())
        .collect();
    let custom_emoji = capabilities.custom_emoji;
    // User groups and their mentions come with a license.
    let groups = capabilities.licensed;
    // With sync off, local deletes leave the server copy intact. Fetching
    // it again on startup would bring back sent or discarded drafts (#1551).
    let synced_drafts = capabilities.synced_drafts
        && !preferences.iter().any(|p| {
            p.category == "advanced_settings" && p.name == "sync_drafts" && p.value == "false"
        });
    let user_statuses = capabilities.user_statuses;
    let scheduled_posts = capabilities.scheduled_posts;
    let draft_teams = team_ids.clone();
    if results
        .send(Loaded::Account {
            me: Box::new(me),
            capabilities: Box::new(capabilities),
            preferences,
            teams,
        })
        .is_err()
    {
        return;
    }

    // The teams, then their people's statuses, side by side with drafts,
    // scheduled messages and custom emoji: none of those needs the teams,
    // and on the web, with nothing cached, every round trip here is one the
    // first screen waits for.
    let teams = async {
        let mut tasks = tokio::task::JoinSet::new();
        for team_id in team_ids {
            let client = client.clone();
            let user_id = user_id.clone();
            let load = async move {
                let loaded = team(&client, &user_id, &team_id).await;
                (team_id, loaded)
            };
            #[cfg(not(target_family = "wasm"))]
            tasks.spawn(load);
            #[cfg(target_family = "wasm")]
            tasks.spawn_local(load);
        }
        // The user's own status too: without it the account menu says
        // Online after a restart while the server says Away, and sign-in
        // can't offer to leave a status set by hand.
        let mut partners = BTreeSet::from([user_id.clone()]);
        while let Some(joined) = tasks.join_next().await {
            let message = match joined {
                Ok((_, Ok(loaded))) => {
                    if let Loaded::Team { channels, .. } = &loaded {
                        partners.extend(dm_partners(channels, &user_id));
                    }
                    loaded
                }
                Ok((team_id, Err(error))) => team_failed(team_id, &error, 1),
                Err(error) => {
                    tracing::error!(%error, "a team load task failed");
                    continue;
                }
            };
            if results.send(message).is_err() {
                return;
            }
        }
        // After the teams, so the sidebar rows are there to take them.
        if user_statuses && !partners.is_empty() {
            let ids: Vec<String> = partners.into_iter().collect();
            let statuses = client.statuses(&ids).await.map(Loaded::statuses);
            send_or_log(&results, "statuses", statuses);
        }
    };
    let drafts = async {
        if !synced_drafts {
            return;
        }
        let (client, user_id, results) = (&client, &user_id, &results);
        let fetches = draft_teams.iter().map(|team_id| async move {
            match client.drafts(user_id, team_id).await {
                Ok(drafts) if !drafts.is_empty() => {
                    let _ = results.send(Loaded::Drafts(drafts));
                }
                Ok(_) => {}
                Err(error) => tracing::warn!(%error, %team_id, "could not load drafts"),
            }
        });
        futures_util::future::join_all(fetches).await;
    };
    let scheduled = async {
        if scheduled_posts {
            load_scheduled(&client, &draft_teams, &results).await;
        }
    };
    let emoji = async {
        if custom_emoji {
            let emoji = client.all_emoji().await.map(Loaded::Emoji);
            send_or_log(&results, "custom emoji", emoji);
        }
    };
    let groups = async {
        if groups {
            let groups = self::groups(&client, &user_id).await;
            send_or_log(&results, "user groups", groups);
        }
    };
    futures_util::future::join5(teams, drafts, scheduled, emoji, groups).await;
    let _ = results.send(Loaded::Done);
}

/// How often a team that fails to load is asked for before it is left to
/// the next reconnect's catch-up.
pub(crate) const TEAM_TRIES: u32 = 6;

/// How long to wait before loading again after `failures` in a row: about
/// 2, 4, 8 seconds and so on up to a minute, spread out so the clients a
/// server's restart cut off don't all come back at once.
pub(crate) fn retry_wait(failures: u32) -> std::time::Duration {
    let ceiling = matty_api::ws::Backoff {
        base: std::time::Duration::from_secs(2),
        factor: 2.0,
        cap: std::time::Duration::from_secs(60),
    }
    .ceiling(failures);
    // The clock's own noise is jitter enough here.
    let nanos = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.subsec_nanos());
    ceiling.mul_f64(0.5 + f64::from(nanos % 1_000_000) / 2_000_000.0)
}

/// Loads a team that failed again, once its wait is over.
pub(crate) async fn retry_team(
    client: Client,
    user_id: String,
    team_id: String,
    failures: u32,
    results: UnboundedSender<Loaded>,
) {
    matty_api::rt::sleep(retry_wait(failures)).await;
    let loaded = team(&client, &user_id, &team_id).await;
    let _ = results.send(loaded.unwrap_or_else(|error| team_failed(team_id, &error, failures + 1)));
}

/// Lists the user's scheduled messages in every team, direct and group
/// messages once with the first (#220).
async fn load_scheduled(client: &Client, team_ids: &[String], results: &UnboundedSender<Loaded>) {
    let fetches = team_ids
        .iter()
        .enumerate()
        .map(|(index, team_id)| client.scheduled_posts(team_id, index == 0));
    let mut all = Vec::new();
    for (team_id, fetched) in team_ids
        .iter()
        .zip(futures_util::future::join_all(fetches).await)
    {
        match fetched {
            Ok(posts) => all.extend(posts),
            Err(error) => {
                tracing::warn!(%error, %team_id, "could not load scheduled messages");
                return;
            }
        }
    }
    let _ = results.send(Loaded::Scheduled(
        crate::priority::ScheduledChange::Replace(all),
    ));
}

pub(crate) async fn team(
    client: &Client,
    user_id: &str,
    team_id: &str,
) -> Result<Loaded, ApiError> {
    let (mut channels, members, categories) = tokio::try_join!(
        client.my_channels(team_id),
        client.my_channel_members(user_id, team_id),
        client.sidebar_categories(team_id),
    )?;
    let partners: Vec<String> = dm_partners(&channels, user_id).collect();
    let users = if partners.is_empty() {
        Vec::new()
    } else {
        client.users_by_ids(&partners).await?
    };
    // The server cuts a group's name, its members' usernames, at 64
    // characters, so the members come from the group itself.
    let groups: Vec<String> = channels
        .iter()
        .filter(|channel| channel.kind == "G")
        .map(|channel| channel.id.clone())
        .collect();
    let mut group_users = Vec::new();
    if !groups.is_empty() {
        let members = client.group_channel_members(&groups).await?;
        for channel in channels.iter_mut().filter(|channel| channel.kind == "G") {
            if let Some(people) = members.get(&channel.id) {
                channel.display_name = group_display_name(people);
            }
        }
        group_users = members.into_values().flatten().collect();
        group_users.sort_by(|a, b| a.id.cmp(&b.id));
        group_users.dedup_by(|a, b| a.id == b.id);
    }
    Ok(Loaded::Team {
        team_id: team_id.to_owned(),
        channels,
        members,
        categories,
        users,
        group_users,
    })
}

/// A group's name as the server makes it, every member's username sorted
/// and comma-separated, without its length limit.
fn group_display_name(people: &[User]) -> String {
    let mut usernames: Vec<&str> = people.iter().map(|user| user.username.as_str()).collect();
    usernames.sort_unstable();
    usernames.join(", ")
}

/// The other people in direct channels (named `a__b`).
fn dm_partners<'a>(channels: &'a [Channel], me: &'a str) -> impl Iterator<Item = String> + 'a {
    channels
        .iter()
        .filter(|channel| channel.kind == "D")
        .filter_map(move |channel| {
            let (first, second) = channel.name.split_once("__")?;
            Some(if first == me { second } else { first }.to_owned())
        })
}

/// Fetches an opened channel's posts around the first unread.
pub(crate) async fn open_channel(
    client: Client,
    user_id: String,
    channel_id: String,
    collapsed_threads: bool,
    results: UnboundedSender<Loaded>,
) {
    let mut posts = client
        .posts_around_unread(
            &user_id,
            &channel_id,
            OPEN_LIMIT,
            OPEN_LIMIT,
            collapsed_threads,
        )
        .await;
    // The unread window needs a membership; a channel the user only
    // reads, such as an archived one from Browse (#965), has none, so
    // its latest page comes instead.
    if let Err(error) = &posts
        && (error.is_not_found() || error.is_forbidden())
    {
        let query = PostsQuery::latest(OPEN_LIMIT * 2).collapsed_threads(collapsed_threads);
        posts = client.channel_posts(&channel_id, &query).await;
    }
    let _ = results.send(match posts {
        Ok(posts) => Loaded::Posts { channel_id, posts },
        Err(error) => Loaded::PostsFailed {
            channel_id,
            error: error.to_string(),
        },
    });
}

/// Fetches an opened channel's member and pinned-post counts. A failure
/// only leaves the counts unknown, so it is logged and dropped.
pub(crate) async fn channel_stats(
    client: Client,
    channel_id: String,
    results: UnboundedSender<Loaded>,
) {
    let stats = client.channel_stats(&channel_id).await.map(Loaded::Stats);
    send_or_log(&results, "a channel's counts", stats);
}

/// A `since` gap longer than this reloads the channel's latest page instead.
pub(crate) const MAX_GAP_MS: i64 = 6 * 60 * 60 * 1000;
/// Posts in the page that replaces a channel's cache after a long gap.
pub(crate) const RESET_PAGE: u32 = 60;

/// What a resync should catch up on.
#[derive(Debug)]
pub(crate) struct ResyncPlan {
    pub(crate) user_id: String,
    pub(crate) teams: Vec<String>,
    /// Each channel's newest post time where `teams` is empty because a
    /// load has just stored it.
    pub(crate) newest: std::collections::HashMap<String, i64>,
    /// Channels with cached posts, most important first, with their `since`.
    pub(crate) channels: Vec<(String, Option<i64>)>,
    /// Under Collapsed Reply Threads, each team's thread-list `since`.
    pub(crate) threads: Vec<(String, Option<i64>)>,
    /// A `since` response bigger than this reloads the channel instead.
    pub(crate) max_response_bytes: usize,
}

/// Catches the cache up after missed events (#37): memberships and counts
/// per team, then `since` for each cached channel, then thread lists.
pub(crate) async fn resync(client: Client, plan: ResyncPlan, results: UnboundedSender<Loaded>) {
    use futures_util::StreamExt as _;

    let mut last_post_at = plan.newest;
    let mut teams = futures_util::stream::iter(plan.teams.into_iter().map(|team_id| {
        let client = client.clone();
        let user_id = plan.user_id.clone();
        async move { (team_id.clone(), team(&client, &user_id, &team_id).await) }
    }))
    .buffer_unordered(4);
    while let Some((team_id, outcome)) = teams.next().await {
        if let Ok(Loaded::Team { channels, .. }) = &outcome {
            for channel in channels {
                last_post_at.insert(channel.id.clone(), channel.last_post_at);
            }
        }
        let _ = results.send(outcome.unwrap_or_else(|error| team_failed(team_id, &error, 1)));
    }

    let max_bytes = plan.max_response_bytes;
    let mut channels =
        futures_util::stream::iter(plan.channels.into_iter().map(|(channel_id, since)| {
            let client = client.clone();
            let newest = last_post_at.get(&channel_id).copied().unwrap_or(0);
            async move {
                // No cursor, or too far behind: start the channel over.
                let since = since.filter(|since| newest - since <= MAX_GAP_MS);
                let caught_up = catch_up(&client, &channel_id, since, max_bytes).await;
                caught_up.unwrap_or_else(|error| Loaded::PostsFailed {
                    channel_id,
                    error: error.to_string(),
                })
            }
        }))
        .buffered(4);
    while let Some(message) = channels.next().await {
        let _ = results.send(message);
    }

    let mut threads =
        futures_util::stream::iter(plan.threads.into_iter().map(|(team_id, since)| {
            let client = client.clone();
            let user_id = plan.user_id.clone();
            async move {
                let query = ThreadsQuery {
                    since,
                    deleted: true,
                    ..ThreadsQuery::default()
                };
                (
                    team_id.clone(),
                    client.user_threads(&user_id, &team_id, &query).await,
                )
            }
        }))
        .buffer_unordered(4);
    while let Some((team_id, outcome)) = threads.next().await {
        match outcome {
            Ok(threads) => {
                let _ = results.send(Loaded::Threads {
                    team_id,
                    threads: threads.threads,
                    total: Some(threads.total),
                });
            }
            Err(error) => tracing::warn!(%team_id, %error, "could not catch up threads"),
        }
    }
    let _ = results.send(Loaded::Resynced);
}

/// Every post changed in a channel since `since`; without it, or when the
/// response is over `max_bytes` (too much to merge), the latest page.
async fn catch_up(
    client: &Client,
    channel_id: &str,
    since: Option<i64>,
    max_bytes: usize,
) -> Result<Loaded, ApiError> {
    if let Some(since) = since {
        let path = format!("channels/{channel_id}/posts?since={since}");
        let posts = match client.get_bytes(&path, None).await? {
            Fetched::Fresh { bytes, .. } if bytes.len() > max_bytes => None,
            Fetched::Fresh { bytes, .. } => Some(
                serde_json::from_slice(&bytes)
                    .map_err(|error| ApiError::Decode(error.to_string()))?,
            ),
            Fetched::NotModified => Some(PostList::default()),
        };
        if let Some(posts) = posts {
            return Ok(Loaded::Since {
                channel_id: channel_id.to_owned(),
                posts,
            });
        }
    }
    let posts = client
        .channel_posts(channel_id, &PostsQuery::latest(RESET_PAGE))
        .await?;
    Ok(Loaded::Reset {
        channel_id: channel_id.to_owned(),
        posts,
    })
}

/// A post and the pages before and after it.
#[derive(Debug)]
pub(crate) struct Around {
    pub post: matty_api::models::Post,
    pub before: matty_api::models::PostList,
    pub after: matty_api::models::PostList,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_is_named_by_all_its_usernames_without_the_length_limit() {
        let person = |username: &str| User {
            id: username.into(),
            username: username.into(),
            ..User::default()
        };
        let people = [
            person("tester"),
            person("brian.franklin"),
            person("edsger.wirth"),
            person("dennis.rossum"),
            person("claude.liskov"),
        ];
        assert_eq!(
            group_display_name(&people),
            "brian.franklin, claude.liskov, dennis.rossum, edsger.wirth, tester"
        );
    }
}
