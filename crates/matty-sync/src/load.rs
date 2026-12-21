//! Initial load (PLAN §6.3): what the engine fetches on connect. Fetching
//! runs in tasks on the sync runtime; every result comes back to the engine
//! loop as a [`Loaded`] message, which writes it in one transaction.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use bytes::Bytes;
use matty_api::models::{
    Channel, ChannelMember, ChannelStats, Emoji, PostList, Preference, SidebarCategories, Status,
    Team, User, UserThread, UserThreads,
};
use matty_api::ws::WsSignal;
use matty_api::{ApiError, Client, Fetched, PostsQuery, ServerCapabilities, ThreadsQuery};
use matty_store::sidebar;
use tokio::sync::mpsc::UnboundedSender;

use crate::ChangeSet;
use crate::engine::HISTORY_PAGE;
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
    /// Profiles that could not be fetched: they may be asked for again.
    UsersFailed(Vec<String>),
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
        /// Who it was asked for by, for a direct or group message.
        people: Vec<String>,
    },
    /// The user left a channel.
    Left { channel_id: String },
    /// The account itself could not load.
    Failed(String),
    /// Time to load the account again after that many failures in a row.
    LoadDue { failures: u32 },
    /// Time to look whether the pictures on their way have stalled.
    ImagesStalled,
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
    Posts {
        channel_id: String,
        posts: PostList,
        /// [`crate::catch_up::CatchUps::gap`] when it was asked.
        gap: u64,
    },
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
        image: Option<(Bytes, String)>,
    },
    /// Who matches a typed `@name`, channel members first.
    Suggested {
        channel_id: Option<String>,
        term: String,
        users: Vec<User>,
        members: usize,
    },
    /// A link's Open Graph data, or `None` when it has none.
    LinkPreview {
        url: String,
        graph: Option<matty_api::models::OpenGraph>,
    },
    /// An outside image, or `None` when the URL gave none.
    RemoteImage {
        url: String,
        image: Option<(Bytes, String)>,
    },
    /// A picture at a version, or `None` when the server gave none.
    Picture {
        picture: crate::Picture,
        id: String,
        version: i64,
        image: Option<(Bytes, String)>,
    },
    /// Search results, newest first.
    Search {
        id: u64,
        terms: String,
        page: u32,
        posts: Vec<matty_api::models::Post>,
        more: bool,
        files: Vec<matty_api::models::FileInfo>,
        /// The results' channels that the cache lacked.
        channels: Vec<matty_api::models::Channel>,
    },
    /// The server did not answer a search.
    SearchFailed {
        id: u64,
        /// Why, in words for the user; `None` when the server was not
        /// reached.
        error: Option<String>,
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
    Since {
        channel_id: String,
        posts: PostList,
        /// The channel's newest post time when it was asked, if known.
        newest: i64,
        /// [`crate::catch_up::CatchUps::gap`] when it was asked.
        gap: u64,
    },
    /// A channel's latest page, replacing its cached posts after a long gap.
    Reset {
        channel_id: String,
        posts: PostList,
        /// Its cursor when it was asked.
        since: Option<i64>,
        /// As in [`Loaded::Since`].
        newest: i64,
        gap: u64,
    },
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
    /// Time to see whether the server answers at all when this send is still
    /// on its way.
    SendIsSlow { pending_post_id: String },
    /// The same for a file.
    UploadIsSlow { upload_id: String },
    /// Time to store again the sends the database could not take.
    StoreAgain,
    /// Events lost to a failing database ask for a full sync again.
    ResyncDue,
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

    pub(crate) fn ready(channel: Channel, member: ChannelMember, people: Vec<String>) -> Self {
        Self::Ready {
            channel: Box::new(channel),
            member: Box::new(member),
            people,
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
                let member = match client.my_channel_member(channel_id).await {
                    Ok(member) => Some(member),
                    Err(error) if error.is_not_found() || error.is_forbidden() => None,
                    Err(error) => return Err(error),
                };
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
    send_or_log(&results, &format!("{what:?}"), outcome);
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
    // The web page asks for these before the app starts: a change here goes
    // in `askEarly` in matty-web's index.html too.
    let account = tokio::try_join!(
        client.me(),
        client.capabilities(),
        client.preferences(),
        client.my_teams(),
    );
    let (me, capabilities, preferences, teams) = match account {
        Ok(account) => account,
        // A refusal with no id comes from a proxy in front of the server, which
        // cannot end a session.
        Err(ref error @ ApiError::Server { status: 401, .. }) if error.id().is_some() => {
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
        // The user's own status too: without it the account menu says
        // Online after a restart while the server says Away, and sign-in
        // can't offer to leave a status set by hand.
        let mut partners = BTreeSet::from([user_id.clone()]);
        self::teams(&client, &user_id, team_ids, |loaded| {
            if let Loaded::Team { channels, .. } = &loaded {
                partners.extend(dm_partners(channels, &user_id));
            }
            let _ = results.send(loaded);
        })
        .await;
        partners
    };
    let drafts = async {
        if !synced_drafts {
            return;
        }
        let (client, user_id, results) = (&client, &user_id, &results);
        let fetches = draft_teams.iter().map(|team_id| async move {
            let drafts = client.drafts(user_id, team_id).await.map(Loaded::Drafts);
            send_or_log(results, &format!("drafts of {team_id}"), drafts);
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
    // Missed and waiting messages go once `Done` is sent, so nothing they
    // don't need is waited for: a server can have thousands of emoji.
    let loaded = async {
        let (partners, (), ()) = tokio::join!(teams, drafts, scheduled);
        let _ = results.send(Loaded::Done);
        // After the teams, so the sidebar rows are there to take them.
        if user_statuses {
            let ids: Vec<String> = partners.into_iter().collect();
            let statuses = client.statuses(&ids).await.map(Loaded::statuses);
            send_or_log(&results, "statuses", statuses);
        }
    };
    tokio::join!(loaded, emoji, groups);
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
    // The clock's own noise is jitter enough here, once multiplied to spread
    // a browser's clock, which counts whole milliseconds.
    let nanos = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos() as u32);
    let spread = nanos.wrapping_mul(0x9e37_79b9);
    ceiling.mul_f64(0.5 + f64::from(spread) / f64::from(u32::MAX) / 2.0)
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
    let mut failed = false;
    for (team_id, fetched) in team_ids
        .iter()
        .zip(futures_util::future::join_all(fetches).await)
    {
        match fetched {
            Ok(posts) => all.extend(posts),
            Err(error) => {
                tracing::warn!(%error, %team_id, "could not load scheduled messages");
                failed = true;
            }
        }
    }
    if failed {
        // Added to what is listed, which may hold the failed team's.
        for post in all {
            let change = crate::priority::ScheduledChange::Upsert(Box::new(post));
            let _ = results.send(Loaded::Scheduled(change));
        }
        return;
    }
    let _ = results.send(Loaded::Scheduled(
        crate::priority::ScheduledChange::Replace(all),
    ));
}

/// How many teams load at once.
const TEAMS_AT_ONCE: usize = 8;

/// Loads `team_ids` and hands each to `loaded` once it is in.
///
/// A team's own lists repeat every direct and group message with its people,
/// so more than one team is asked for in one go. Where that fails, the teams
/// are asked one by one, and only those that fail are missing.
pub(crate) async fn teams(
    client: &Client,
    user_id: &str,
    team_ids: Vec<String>,
    mut loaded: impl FnMut(Loaded),
) {
    use futures_util::StreamExt as _;

    let together = if team_ids.len() > 1 {
        match every_team(client, user_id).await {
            Ok(together) => together,
            Err(error) => {
                tracing::warn!(%error, "could not load the teams in one go");
                None
            }
        }
    } else {
        None
    };
    let Some(mut together) = together else {
        let mut teams = futures_util::stream::iter(team_ids.into_iter().map(|team_id| async {
            let outcome = team(client, user_id, &team_id).await;
            outcome.unwrap_or_else(|error| team_failed(team_id, &error, 1))
        }))
        .buffer_unordered(TEAMS_AT_ONCE);
        while let Some(team) = teams.next().await {
            loaded(team);
        }
        return;
    };
    let mut categories = futures_util::stream::iter(team_ids.into_iter().map(|team_id| async {
        let categories = client.sidebar_categories(&team_id).await;
        (team_id, categories)
    }))
    .buffer_unordered(TEAMS_AT_ONCE);
    while let Some((team_id, categories)) = categories.next().await {
        loaded(match categories {
            Ok(categories) => together.team(team_id, categories),
            Err(error) => team_failed(team_id, &error, 1),
        });
    }
}

/// What [`every_team`] loaded, given out team by team.
struct Together {
    channels: HashMap<String, Vec<Channel>>,
    /// By the channel's team, like `channels`.
    members: HashMap<String, Vec<ChannelMember>>,
    /// Those of channels that are not listed, such as archived ones. Every
    /// team gets them, so that none forgets one of its own.
    unlisted: Vec<ChannelMember>,
    users: Vec<User>,
    group_users: Vec<User>,
}

impl Together {
    /// A team's part. The first also gets the direct and group messages and
    /// their people, whose team is "".
    fn team(&mut self, team_id: String, categories: SidebarCategories) -> Loaded {
        let mut channels = self.channels.remove(&team_id).unwrap_or_default();
        channels.extend(self.channels.remove("").unwrap_or_default());
        let mut members = self.members.remove(&team_id).unwrap_or_default();
        members.extend(self.members.remove("").unwrap_or_default());
        members.extend(self.unlisted.iter().cloned());
        Loaded::Team {
            team_id,
            channels,
            members,
            categories,
            users: std::mem::take(&mut self.users),
            group_users: std::mem::take(&mut self.group_users),
        }
    }
}

/// The user's channels and memberships in every team, each once. `None` when
/// the two lists don't match: a membership missed because the user left a
/// channel between two pages would take its channel out of the sidebar.
async fn every_team(client: &Client, user_id: &str) -> Result<Option<Together>, ApiError> {
    let mut listed = client.my_channels_everywhere().await?;
    let count = listed.len();
    let (all_members, (users, group_users)) = tokio::try_join!(
        client.my_channel_members_everywhere(user_id, count),
        people(client, user_id, &mut listed),
    )?;
    let team_of: HashMap<&str, &str> = listed
        .iter()
        .map(|channel| (channel.id.as_str(), channel.team_id.as_str()))
        .collect();
    let mut members: HashMap<String, Vec<ChannelMember>> = HashMap::new();
    let mut unlisted = Vec::new();
    let mut found = HashSet::new();
    for member in all_members {
        match team_of.get(member.channel_id.as_str()) {
            Some(team_id) => {
                found.insert(member.channel_id.clone());
                members
                    .entry((*team_id).to_owned())
                    .or_default()
                    .push(member);
            }
            None => unlisted.push(member),
        }
    }
    if found.len() < team_of.len() {
        return Ok(None);
    }
    let mut channels: HashMap<String, Vec<Channel>> = HashMap::new();
    for channel in listed {
        channels
            .entry(channel.team_id.clone())
            .or_default()
            .push(channel);
    }
    Ok(Some(Together {
        channels,
        members,
        unlisted,
        users,
        group_users,
    }))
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
    let (users, group_users) = people(client, user_id, &mut channels).await?;
    Ok(Loaded::Team {
        team_id: team_id.to_owned(),
        channels,
        members,
        categories,
        users,
        group_users,
    })
}

/// The people in the direct and in the group messages of `channels`. Names
/// the group messages after theirs.
async fn people(
    client: &Client,
    user_id: &str,
    channels: &mut [Channel],
) -> Result<(Vec<User>, Vec<User>), ApiError> {
    let partners: Vec<String> = dm_partners(channels, user_id).collect();
    // The server cuts a group's name, its members' usernames, at 64
    // characters, so the members come from the group itself.
    let groups: Vec<String> = channels
        .iter()
        .filter(|channel| channel.kind == "G")
        .map(|channel| channel.id.clone())
        .collect();
    let (users, members) = tokio::try_join!(
        async {
            if partners.is_empty() {
                return Ok(Vec::new());
            }
            client.users_by_ids(&partners).await
        },
        async {
            if groups.is_empty() {
                return Ok(HashMap::new());
            }
            client.group_channel_members(&groups).await
        },
    )?;
    for channel in channels.iter_mut().filter(|channel| channel.kind == "G") {
        if let Some(people) = members.get(&channel.id) {
            channel.display_name = group_display_name(people);
        }
    }
    let mut group_users: Vec<User> = members.into_values().flatten().collect();
    group_users.sort_by(|a, b| a.id.cmp(&b.id));
    group_users.dedup_by(|a, b| a.id == b.id);
    Ok((users, group_users))
}

/// A group's name as the server makes it, every member's username sorted
/// and comma-separated, without its length limit.
fn group_display_name(people: &[User]) -> String {
    let mut usernames: Vec<&str> = people.iter().map(|user| user.username.as_str()).collect();
    usernames.sort_unstable();
    usernames.join(", ")
}

/// The other people in direct channels.
fn dm_partners<'a>(channels: &'a [Channel], me: &'a str) -> impl Iterator<Item = String> + 'a {
    let direct = channels.iter().filter(|channel| channel.kind == "D");
    direct.filter_map(move |channel| sidebar::dm_partner(&channel.name, me))
}

/// Fetches an opened channel's posts around the first unread.
pub(crate) async fn open_channel(
    client: Client,
    user_id: String,
    channel_id: String,
    collapsed_threads: bool,
    gap: u64,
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
        Ok(posts) => Loaded::Posts {
            channel_id,
            posts,
            gap,
        },
        Err(error) => Loaded::PostsFailed {
            channel_id,
            error: error.to_string(),
        },
    });
}

/// A post and a page of its channel on either side, to jump to it. All three
/// are asked for at once. With `roots_only` a reply shows as its thread's
/// root: `known_root` when the caller knows it, else the answer says so and
/// the pages are asked for again around the root.
pub(crate) async fn posts_around(
    client: &Client,
    channel_id: &str,
    post_id: String,
    known_root: Option<String>,
    roots_only: bool,
) -> Result<Box<Around>, ApiError> {
    let around = |id: String| async move {
        let page = |query: PostsQuery| {
            let query = query.collapsed_threads(roots_only);
            async move { client.channel_posts(channel_id, &query).await }
        };
        futures_util::future::join3(
            client.get_post(&id),
            page(PostsQuery::before(id.clone(), HISTORY_PAGE)),
            page(PostsQuery::after(id.clone(), HISTORY_PAGE)),
        )
        .await
    };
    let (target, found) = match known_root {
        // The reply is asked for too: it may be gone.
        Some(root_id) => {
            let (reply, root) =
                futures_util::future::join(client.get_post(&post_id), around(root_id)).await;
            (reply?, root)
        }
        None => {
            let (post, before, after) = around(post_id.clone()).await;
            let post = post?;
            if roots_only && !post.root_id.is_empty() {
                let root = around(post.root_id.clone()).await;
                (post, root)
            } else {
                (post.clone(), (Ok(post), before, after))
            }
        }
    };
    let reply = Some((post_id, target.root_id)).filter(|(_, root_id)| !root_id.is_empty());
    let (post, before, after) = found;
    Ok(Box::new(Around {
        reply,
        post: post?,
        before: before?,
        after: after?,
    }))
}

/// A team's followed threads that changed since `since`, page after page, so
/// that the cursor may move past all of them. Without `since`, the first
/// page: the list loads the rest as it scrolls.
pub(crate) async fn threads_since(
    client: &Client,
    user_id: &str,
    team_id: &str,
    since: Option<i64>,
) -> Result<UserThreads, ApiError> {
    let mut query = ThreadsQuery {
        since,
        deleted: since.is_some(),
        ..ThreadsQuery::default()
    };
    let mut all = client.user_threads(user_id, team_id, &query).await?;
    let mut count = all.threads.len();
    // A page holds 25 threads or, on current servers, 60.
    while since.is_some() && count >= 25 {
        let last = all.threads.last().map(|thread| thread.id.clone());
        if last == query.before {
            break;
        }
        query.before = last;
        let page = client.user_threads(user_id, team_id, &query).await?.threads;
        count = page.len();
        all.threads.extend(page);
    }
    Ok(all)
}

/// A `since` gap longer than this reloads the channel's latest page instead.
pub(crate) const MAX_GAP_MS: i64 = 6 * 60 * 60 * 1000;
/// Posts in the page that replaces a channel's cache after a long gap.
pub(crate) const RESET_PAGE: u32 = 60;

/// A `since` response bigger than this reloads the channel instead (#37).
const MAX_SINCE_BYTES: usize = 2 * 1024 * 1024;
/// The server answers `since` with at most this many changed posts, any of
/// them, and does not say that it left some out.
pub(crate) const SINCE_LIMIT: usize = 1000;
/// How many channels off screen a resync asks for, those with the newest
/// posts. The rest catch up when they open: one request for each would be
/// thousands on a big account, at every launch and every reconnect.
const CATCH_UP_CHANNELS: usize = 50;

/// What a resync should catch up on.
#[derive(Debug)]
pub(crate) struct ResyncPlan {
    pub(crate) user_id: String,
    pub(crate) teams: Vec<String>,
    /// Each channel's newest post time where `teams` is empty because a
    /// load has just stored it.
    pub(crate) newest: HashMap<String, i64>,
    /// The channels on screen, with their `since`.
    pub(crate) open: Vec<(String, Option<i64>)>,
    /// The other cached channels that missed events, with their `since`.
    pub(crate) behind: Vec<(String, i64)>,
    /// [`crate::catch_up::CatchUps::gap`] now.
    pub(crate) gap: u64,
    /// Under Collapsed Reply Threads, each team's thread-list `since`.
    pub(crate) threads: Vec<(String, Option<i64>)>,
}

/// Catches the cache up after missed events (#37): the channels on screen
/// at once, next to memberships and counts per team, then the channels
/// those say have something new, then thread lists.
///
/// A delete or a reaction does not move a channel's newest post time, so one
/// in a channel off screen shows when the channel opens.
pub(crate) async fn resync(client: Client, plan: ResyncPlan, results: UnboundedSender<Loaded>) {
    use futures_util::StreamExt as _;

    let gap = plan.gap;
    let open = futures_util::future::join_all(plan.open.into_iter().map(|(channel_id, since)| {
        // However long the gap: the latest page would take away the unread
        // posts the user is reading.
        let caught_up = catch_up(client.clone(), channel_id, since, 0, gap);
        async { results.send(caught_up.await) }
    }));
    let mut last_post_at = plan.newest;
    let teams = teams(&client, &plan.user_id, plan.teams, |loaded| {
        if let Loaded::Team { channels, .. } = &loaded {
            for channel in channels {
                last_post_at.insert(channel.id.clone(), channel.last_post_at);
            }
        }
        let _ = results.send(loaded);
    });
    tokio::join!(open, teams);

    let mut changed: Vec<(i64, String, i64)> = plan
        .behind
        .into_iter()
        .filter_map(|(channel_id, since)| {
            let newest = *last_post_at.get(&channel_id)?;
            (newest > since).then_some((newest, channel_id, since))
        })
        .collect();
    changed.sort_unstable_by_key(|(newest, ..)| std::cmp::Reverse(*newest));
    changed.truncate(CATCH_UP_CHANNELS);
    let mut channels = futures_util::stream::iter(changed.into_iter().map(|channel| {
        let (newest, channel_id, since) = channel;
        catch_up(client.clone(), channel_id, Some(since), newest, gap)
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
                let changed = threads_since(&client, &user_id, &team_id, since).await;
                (team_id, changed)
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

/// Every post changed in a channel since `since`; without it, when it is long
/// before `newest`, or when that is too much to merge, the latest page. Both
/// ask for reply counts, which replace those of the stored posts.
pub(crate) async fn catch_up(
    client: Client,
    channel_id: String,
    since: Option<i64>,
    newest: i64,
    gap: u64,
) -> Loaded {
    let changes = async {
        let Some(since) = since.filter(|since| newest - since <= MAX_GAP_MS) else {
            return Ok(None);
        };
        let path = format!("channels/{channel_id}/posts?since={since}&skipFetchThreads=true");
        let posts: PostList = match client.get_bytes(&path, None).await? {
            Fetched::Fresh { bytes, .. } if bytes.len() > MAX_SINCE_BYTES => return Ok(None),
            Fetched::Fresh { bytes, .. } => serde_json::from_slice(&bytes)
                .map_err(|error| ApiError::Decode(error.to_string()))?,
            Fetched::NotModified => PostList::default(),
        };
        Ok::<_, ApiError>((posts.posts.len() < SINCE_LIMIT).then_some(posts))
    };
    let latest = PostsQuery::latest(RESET_PAGE).reply_counts();
    let caught_up = match changes.await {
        Ok(Some(posts)) => Ok(Loaded::Since {
            channel_id: channel_id.clone(),
            posts,
            newest,
            gap,
        }),
        Ok(None) => (client.channel_posts(&channel_id, &latest).await).map(|posts| Loaded::Reset {
            channel_id: channel_id.clone(),
            posts,
            since,
            newest,
            gap,
        }),
        Err(error) => Err(error),
    };
    caught_up.unwrap_or_else(|error| Loaded::PostsFailed {
        channel_id,
        error: error.to_string(),
    })
}

/// A post and the pages before and after it.
#[derive(Debug)]
pub(crate) struct Around {
    /// The post asked for and its thread's first, when it is a reply.
    pub reply: Option<(String, String)>,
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
