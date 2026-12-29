//! The open workspace: what the sync engine reported last, and the rows made
//! from it.
//!
//! What Mattermost data means, such as who may post, what is unread and which
//! messages go under one header, is decided in `matty-model`, for every app.
//! This module only turns the answers into rows.

mod groups;
mod hooks;
pub mod sections;
mod teams;

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::mem::{Discriminant, discriminant};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use matty_api::capabilities::{Announcement, Gates, SyncedProfile, service_name};
use matty_api::giphy::Gif;
use matty_api::models::{
    BookmarkKind, Channel, ChannelBanner, ChannelBookmark, ChannelMember, CommandResponse,
    CustomStatus, Draft, EmbedKind, Emoji, FileInfo, FlagConfig, MessageAttachment, NameFormat,
    OpenDialogRequest, Post, PostEmbed, PostImage, PostPriority, ScheduledPost, Session as SignIn,
    User, display_name_as,
};
use matty_api::ws::ConnectionState;
use matty_api::{Client, ProfilePatch};
use matty_markdown::{ImageDimensions, escape_inline};
use matty_model::acknowledgements::{UNDO_WINDOW_MS, acknowledged, not_acknowledged};
use matty_model::authors::{
    AUTO_REPLY, AiGenerated, ai_generated, from_webhook, webhook_icon, webhook_name,
};
use matty_model::colors;
use matty_model::custom_status;
use matty_model::ephemeral::{is_ephemeral, take_ephemeral, with_ephemeral, with_thread_ephemeral};
use matty_model::file_kinds;
use matty_model::invites;
use matty_model::links::{self, LinkTarget, Opening};
use matty_model::meetings;
use matty_model::messages::{self, channel_path, patched, permalink, within_group};
use matty_model::presence::{self, OFFLINE_AFTER, TYPING_FOR};
use matty_model::previews::{
    LinkPreview, LinkedPicture, attachment_fields, attachment_text, is_web_page, link_preview,
};
use matty_model::rights::{ChannelPermissions, DEFAULT_CHANNEL, Roles, Unknown};
use matty_model::scheduled::NotPosted;
use matty_model::sections::NameOrder;
use matty_model::sidebar::{SidebarChannel, SidebarSection};
use matty_model::slash::{self, Builtin, Line, Local, Slash};
use matty_model::system::{Activity, People, activity_text, system_text};
use matty_model::threads::ThreadSummary;
use matty_notify::mention::{add_keywords, keywords, remove_keyword};
use matty_notify::{KeywordList, Level, MentionKeys};
use matty_sync::{
    ChangeSet, Command, CommandError, Connection, DownloadState, LinkAnswer, LinkQuery, Listing,
    Picture, Request, SyncHandle, UploadState,
};

use crate::account::{self, Account};
use crate::api::choices::{Aside, Noted};
use crate::api::commands::{CommandRow, SendStep};
use crate::api::details;
use crate::api::integrations::{Choice, ChoiceSource, Filled, FormProblem};
use crate::api::rows::{
    AccessToken, Acknowledgements, ActivityKind, ActivityRow, AdminNote, AuthorizedApp, AutoReply,
    BannerSettings, Bookmark, Bookmarks, Burn, Card, CardField, ChannelAbout, ChannelKind,
    ChannelNotify, ChannelRow, ChannelSection, ClearAfter, CoreEvent, Device, Display,
    DisplayChange, DraftFile, DraftRow, EmojiChoice, FileKind, FileRow, FlagForm, ForwardHome,
    ForwardPlace, FoundFile, GifChoice, ImageTile, LinkPlace, LinkStep, Me, Meeting, Mfa, Moves,
    MyNotify, MyNotifyChange, NotifyChange, NotifyLevel, NotifyWhen, OpenChannel, OwnEmoji,
    PasswordProblem, PasswordRules, PersonRow, PostChanges, PostRow, Presence, Preview, Priority,
    Profile, ProfileLocks, ProfileProblems, ReactionChip, Replier, ReplyTo, RichBlock,
    ScheduledRow, SendPriority, ServerPages, StatusLine, StatusOffer, TeamTab, Transfer, Version,
    Webhook, ZoneChoice,
};
use crate::display::{self, Settings};
use crate::interactive::{self, Answer, Interactive};
use crate::notices::Notices;
use crate::text;
use crate::told::Told;
use crate::watch;

mod attach;
mod channel_words;
mod choices;
pub use choices::color_tags;
mod mentions;
mod search;
mod suggest;
#[cfg(test)]
mod testing;

use mentions::Mentioned;
use search::Found;

/// What the demo workspace has for an account's key.
pub const DEMO_KEY: &str = "demo";

/// "Everything is read": no message is newer.
const ALL_READ: i64 = i64::MAX;

/// Stands in for a thread's first message that the server no longer has.
const ROOT_GONE: &str = "Part of this thread has been deleted due to a data retention policy.";

static SESSION: Mutex<Option<Arc<Session>>> = Mutex::new(None);

/// The last number [`next_opening`] gave.
static OPENINGS: AtomicU32 = AtomicU32::new(0);

/// A number for the workspace the app opens next. Workspaces are opened on
/// several threads, and the one the app asked for last has to win.
pub fn next_opening() -> u32 {
    OPENINGS.fetch_add(1, Ordering::Relaxed) + 1
}

/// The app has asked for another workspace since.
fn is_passed(opening: u32) -> bool {
    opening < OPENINGS.load(Ordering::Relaxed)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The open workspace. Panics when there is none, which Dart sees as an
/// exception.
pub fn session() -> Arc<Session> {
    current().expect("open a workspace first")
}

/// Opens the demo workspace `demo::fetch` left in `cache` and calls `emit` with
/// every change, until it returns `false`. `opening` is from [`next_opening`].
pub fn open_demo(
    opening: u32,
    cache: &str,
    emit: impl FnMut(CoreEvent) -> bool + Send + 'static,
) -> Result<(), String> {
    let snapshot = std::fs::read(crate::demo::file(cache)).map_err(|error| error.to_string())?;
    let (sync, account) = matty_sync::spawn_demo(&snapshot)
        .map_err(|error| error.to_string())?
        .ok_or("the demo workspace is not a demo snapshot")?;
    let me = Me {
        id: account.user_id,
        username: account.username,
        name: account.display_name,
        ..Me::default()
    };
    let key = DEMO_KEY.to_owned();
    open(
        opening,
        key,
        sync,
        me,
        account.server,
        String::new(),
        None,
        emit,
    )?;
    Ok(())
}

/// An account's sync engine, over what the phone has of it, not connected yet.
pub struct Workspace {
    pub key: String,
    pub account: Account,
    pub client: Client,
    pub files: Files,
    pub sync: SyncHandle,
}

/// Starts the engine of an account, in place of the one that watches it.
pub fn start(account: &str, files: &str, cache: &str) -> Result<Workspace, String> {
    let account: Account = serde_json::from_str(account).map_err(|error| error.to_string())?;
    let client = account.client().map_err(|error| error.to_string())?;
    let key = matty_sync::account_key(client.base_url(), &account.user_id);
    let files = Files::new(&key, files, cache);
    watch::stop(&key);
    let sync = matty_sync::spawn_at(files.database.clone(), Some(files.media.clone()))
        .map_err(|error| error.to_string())?;
    Ok(Workspace {
        key,
        client,
        account,
        files,
        sync,
    })
}

/// Opens an account over what the phone has of it and connects to its server.
/// `opening` is from [`next_opening`].
pub fn open_account(
    opening: u32,
    account: &str,
    team_id: String,
    files: &str,
    cache: &str,
    emit: impl FnMut(CoreEvent) -> bool + Send + 'static,
) -> Result<(), String> {
    // Its engine would stop the one that watches the account from now on.
    if is_passed(opening) {
        return Ok(());
    }
    let Workspace {
        key,
        account,
        client,
        files,
        sync,
    } = start(account, files, cache)?;
    let me = Me {
        id: account.user_id,
        username: account.username,
        name: account.name,
        ..Me::default()
    };
    let server = account.server;
    let watched = key.clone();
    let session = open(opening, key, sync, me, server, team_id, Some(files), emit)?;
    // Again, for one that started meanwhile, unless another account is open by
    // now: then this one is watched.
    if is_open(&watched) {
        watch::stop(&watched);
    }
    // Not to the open workspace: that can be another one by now.
    session.send(Command::Connect { client });
    Ok(())
}

/// Hands the engine something to do, unless nothing is open: a screen may still
/// be closing after signing out.
pub fn send(command: impl Into<Command>) {
    if let Some(session) = current() {
        session.send(command);
    }
}

/// How a new message is marked, as the server takes it: only what it allows,
/// and not in a thread.
pub fn priority(chosen: Option<SendPriority>, root_id: &str) -> Option<PostPriority> {
    let chosen = chosen.filter(|_| root_id.is_empty())?;
    let session = current()?;
    let state = lock(&session.state);
    let Me {
        can_prioritize,
        can_ask_ack,
        ..
    } = state.me;
    allowed_priority(chosen, can_prioritize, can_ask_ack, state.persists())
}

/// `None` for a message that is not marked at all.
pub fn allowed_priority(
    chosen: SendPriority,
    labels: bool,
    acks: bool,
    persistent: bool,
) -> Option<PostPriority> {
    let priority = PostPriority {
        priority: match chosen.level {
            None => "",
            Some(Priority::Important) => PostPriority::IMPORTANT,
            Some(Priority::Urgent) => PostPriority::URGENT,
        }
        .to_owned(),
        requested_ack: chosen.ack && acks,
        persistent_notifications: chosen.persistent
            && persistent
            && chosen.level == Some(Priority::Urgent),
    };
    (labels && priority.is_set()).then_some(priority)
}

/// The open workspace, if there is one.
pub fn current() -> Option<Arc<Session>> {
    lock(&SESSION).clone()
}

/// The open workspace, if it is that of the account called `key`. What the
/// user meant for one server must not go to the one they opened since.
pub fn session_of(key: &str) -> Option<Arc<Session>> {
    current().filter(|session| session.key == key)
}

/// Runs `act` on the open workspace if it is that of the account called `key`.
/// Whether it was.
pub fn act_on(key: &str, act: impl FnOnce(&Session)) -> bool {
    session_of(key).map(|session| act(&session)).is_some()
}

/// Runs `act` on the open workspace, unless nothing is open.
pub fn with_session(act: impl FnOnce(&Session)) {
    if let Some(session) = current() {
        act(&session);
    }
}

/// Whether the account with this `key` is the open one.
pub fn is_open(key: &str) -> bool {
    current().is_some_and(|open| open.key == key)
}

/// Where an account is kept on the phone.
pub struct Files {
    database: PathBuf,
    media: PathBuf,
}

impl Files {
    /// Those of the account called `key`, in the app's folders for its data
    /// and for what it can load again.
    pub fn new(key: &str, files: &str, cache: &str) -> Self {
        Self {
            database: Path::new(files)
                .join("accounts")
                .join(format!("{key}.sqlite")),
            media: Path::new(cache).join("media").join(key),
        }
    }

    /// Deletes them. Whether all are gone: a database can take a moment to
    /// close.
    pub fn forget(&self) -> bool {
        for _ in 0..20 {
            if matty_sync::forget_account(&self.database, Some(&self.media)).is_ok() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }
}

#[expect(clippy::too_many_arguments)]
fn open(
    opening: u32,
    key: String,
    sync: SyncHandle,
    me: Me,
    server: String,
    last_team: String,
    files: Option<Files>,
    mut emit: impl FnMut(CoreEvent) -> bool + Send + 'static,
) -> Result<Arc<Session>, String> {
    let changes = sync.subscribe();
    let opened = files
        .as_ref()
        .map(|files| files.media.join("opened"))
        .unwrap_or_default();
    // Those from last time, and any that was only half there.
    if files.is_some() {
        let _ = std::fs::remove_dir_all(&opened);
    }
    let display = Settings {
        kept: files.as_ref().map(|files| files.media.join("display")),
        ..Settings::default()
    };
    let told = Told::kept_at(files.as_ref().map(|files| files.media.join("announcement")));
    let session = Arc::new(Session {
        key,
        changes: changes.clone(),
        state: Mutex::new(State {
            drawn: RefCell::default(),
            linked: RefCell::default(),
            drawn_room: 0,
            sync: sync.clone(),
            keys: MentionKeys {
                channel_wide: true,
                ..MentionKeys::username(&me.username)
            },
            keys_known: files.is_none(),
            groups: groups::Groups::default(),
            hooks: hooks::Hooks::default(),
            me: Me {
                has_statuses: true,
                takes_files: true,
                has_gifs: false,
                has_own_emoji: false,
                announcement: told.shown(),
                can_prioritize: files.is_none(),
                can_ask_ack: files.is_none(),
                server: account::host(&server).to_owned(),
                site: String::new(),
                display: display.last(),
                ..me
            },
            display,
            told,
            server,
            demo: files.is_none(),
            online: true,
            loaded: files.is_none(),
            team: String::new(),
            last_team,
            teams: Vec::new(),
            team_names: HashMap::new(),
            sidebars: HashMap::new(),
            closed: HashMap::new(),
            team_rules: teams::TeamRules::default(),
            users: HashMap::new(),
            names: Names::kept_at(files.as_ref().map(|files| files.media.join("names"))),
            posts: HashMap::new(),
            opened: HashSet::new(),
            threads: HashMap::new(),
            older_replies: HashMap::new(),
            read_until: HashMap::new(),
            read_to: HashMap::new(),
            seen: None,
            mentions: Mentioned::default(),
            followed: Followed::default(),
            left: HashMap::new(),
            custom_emoji: HashMap::new(),
            own_emoji: Arc::default(),
            saved: HashSet::new(),
            demo_members: None,
            everyone: Vec::new(),
            looked_for: String::new(),
            dms_within_team: false,
            ready: Vec::new(),
            demo_picture: None,
            joining: None,
            open: HashMap::new(),
            roles: Roles::default(),
            notify_props: HashMap::new(),
            notices: Notices::default(),
            pinned: HashMap::new(),
            bookmarks: HashMap::new(),
            pinned_posts: None,
            interactive: Interactive::default(),
            commands: HashMap::new(),
            typed: HashMap::new(),
            other_channels: HashMap::new(),
            gates: Gates::default(),
            followed_link: None,
            reply_roots: HashMap::new(),
            begun: HashSet::new(),
            filled: HashMap::new(),
            channel_files: None,
            typing: Vec::new(),
            found: Found::default(),
            archived: HashMap::new(),
            burned: HashSet::new(),
            next_burn: None,
            saved_posts: None,
            saved_asked: false,
            away: HashSet::new(),
            answered: HashSet::new(),
            replies_told: HashSet::new(),
            shown_threads: HashSet::new(),
            uploads: HashMap::new(),
            uploaded: HashMap::new(),
            files_asked: HashSet::new(),
            previews_asked: HashSet::new(),
            failed: HashMap::new(),
            unsent_files: HashMap::new(),
            edit_limit: None,
            most_reactions: u64::MAX,
            max_file_size: matty_model::attachments::DEFAULT_MAX_FILE_SIZE,
            avatars_asked: HashMap::new(),
            team_icons: HashMap::new(),
            sent: HashMap::new(),
            sent_posts: HashMap::new(),
            lists_sent: 0,
            times_told: HashMap::new(),
            emoji_asked: HashMap::new(),
            lost_pictures: HashMap::new(),
            synced_profile: SyncedProfile::default(),
            tags_guests: true,
            needs_mfa: false,
            needs_secret: false,
            site: String::new(),
            moves: None,
            email: String::new(),
            moving: HashMap::new(),
            offers_mfa: (false, false),
            offers_tokens: false,
            notifies_phones: false,
            sends_email: false,
            replies_by_itself: false,
            zone_props: None,
            takes_flags: false,
            channel_banners: false,
            flagging: HashMap::new(),
            password_rules: matty_api::PasswordRules::default(),
            presence: HashMap::new(),
            previews: HashMap::new(),
            drafts: HashMap::new(),
            scheduled: Arc::default(),
            members: HashMap::new(),
            member_names: HashMap::new(),
            channel_words: HashMap::new(),
            new_words: false,
            choices: choices::Choices::default(),
            redraw: HashSet::new(),
        }),
        leaving: AtomicBool::new(false),
        opened,
        sync,
    });
    // Dart opens the next workspace once this one has said something, which must
    // not take this one's place before it has it.
    let mut open = lock(&SESSION);
    std::thread::Builder::new()
        .name("matty-mobile".into())
        .spawn({
            let session = session.clone();
            move || {
                let ended = draw(&session, &changes, &mut emit);
                let leaving = session.leaving.load(Ordering::Relaxed);
                let expired = ended == Some(true) && !leaving;
                if expired {
                    // It still takes the drafts being written, until another
                    // opens.
                    changes.close();
                } else if ended.is_some() {
                    end(&session);
                }
                // What an expired session leaves is there again after signing
                // in, with the messages that were not sent. The app deletes
                // what this could not the next time it starts.
                if let Some(files) = files.filter(|_| leaving || ended == Some(false)) {
                    // Not before the engine has closed: Windows keeps a file
                    // that is open, and a picture that still comes in would
                    // bring its folder back.
                    drop(session);
                    closed(&changes);
                    files.forget();
                }
                if ended.is_some() {
                    emit(CoreEvent::SignedOut { expired });
                }
            }
        })
        .map_err(|error| error.to_string())?;
    session.send(Command::ShowPreviews);
    session.send(Command::ShowCache);
    let old = if is_passed(opening) {
        Some(session.clone())
    } else {
        open.replace(session.clone())
    };
    drop(open);
    // Ends the thread of the workspace that was open, and with it its engine.
    if let Some(old) = old {
        old.changes.close();
    }
    Ok(session)
}

/// Sends the app what changes until the session ends. Whether the server ended
/// it, or nothing when another workspace took its place.
fn draw(
    session: &Session,
    changes: &async_channel::Receiver<ChangeSet>,
    emit: &mut impl FnMut(CoreEvent) -> bool,
) -> Option<bool> {
    while let Ok(change) = changes.recv_blocking() {
        // Changes come in bursts; draw once for each burst.
        let mut burst = vec![change];
        while let Ok(more) = changes.try_recv() {
            burst.push(more);
        }
        let ended = burst.iter().find_map(|change| match change {
            ChangeSet::Connection(Connection::SignedOut) => Some(false),
            ChangeSet::Connection(Connection::Expired) => Some(true),
            _ => None,
        });
        if ended.is_some() {
            return ended;
        }
        let events = lock(&session.state).apply(burst);
        for event in events {
            if !emit(event) {
                return None;
            }
        }
    }
    None
}

/// Waits until the engine behind `changes` is gone, but not for long: a request
/// may still hold it.
fn closed(changes: &async_channel::Receiver<ChangeSet>) {
    let limit = Instant::now() + Duration::from_secs(3);
    while Instant::now() < limit {
        match changes.try_recv() {
            Ok(_) => {}
            Err(async_channel::TryRecvError::Closed) => return,
            Err(async_channel::TryRecvError::Empty) => {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

/// Closes `session` if it is still the open one.
fn end(session: &Arc<Session>) {
    let mut open = lock(&SESSION);
    if open.as_ref().is_some_and(|open| Arc::ptr_eq(open, session)) {
        *open = None;
    }
}

/// An open workspace.
pub struct Session {
    /// The account's, as `matty_sync::account_key` makes it.
    key: String,
    sync: SyncHandle,
    changes: async_channel::Receiver<ChangeSet>,
    state: Mutex<State>,
    /// The user asked to sign out, so nothing is kept however it ends.
    leaving: AtomicBool,
    /// Where files the user opens are kept.
    opened: PathBuf,
}

impl Session {
    pub fn sign_out(&self) {
        self.leaving.store(true, Ordering::Relaxed);
        self.send(Command::SignOut);
    }

    /// Hands the sync engine something to do.
    pub fn send(&self, command: impl Into<Command>) {
        self.sync.send(command);
    }

    pub fn show_team(&self, team_id: String) {
        lock(&self.state).show_team(team_id);
        self.send(Command::ShowCache);
    }

    pub fn close_announcement(&self) {
        {
            let mut state = lock(&self.state);
            state.told.close();
            state.me.announcement = state.told.shown();
        }
        self.send(Command::ShowCache);
    }

    pub fn open_channel(&self, channel_id: String) {
        let mine = {
            // The "New messages" line stays where it was when the channel
            // opened, although opening it marks it read.
            let mut state = lock(&self.state);
            let channel = state.channel(&channel_id);
            let mine = channel.is_some();
            let newest = channel.map_or(0, |channel| channel.active_at);
            let read_until = channel
                .filter(|channel| channel.unreads.messages > 0)
                .map_or(ALL_READ, |channel| channel.last_viewed_at);
            state.read_until.insert(channel_id.clone(), read_until);
            state.read_to.insert(channel_id.clone(), newest);
            state.opened.insert(channel_id.clone());
            mine
        };
        self.send(Command::OpenChannel {
            channel_id: channel_id.clone(),
        });
        // Nothing counts as unread where the user is not a member.
        if mine {
            self.send(Command::ViewChannel {
                channel_id,
                prev_channel_id: String::new(),
            });
        }
    }

    /// Has the engine say what there is to know about a channel that no
    /// conversation shows, as it does for an open one. Nothing is marked read.
    /// `close_channel` ends it.
    pub fn watch_channel(&self, channel_id: String) {
        self.send(Command::OpenChannel { channel_id });
    }

    pub fn close_channel(&self, channel_id: String) {
        let mut state = lock(&self.state);
        state.opened.remove(&channel_id);
        // What was typed there asks for no more suggestions.
        state.typed.remove(&(channel_id.clone(), String::new()));
        state.read_until.remove(&channel_id);
        state.posts.remove(&channel_id);
        state.forget_sent(&channel_id);
        state.reply_roots.remove(&channel_id);
        state.begun.remove(&channel_id);
        state.filled.remove(&channel_id);
        state.away.remove(&channel_id);
        state.commands.remove(&(channel_id.clone(), String::new()));
        drop(state);
        self.send(Command::CloseChannel { channel_id });
    }

    pub fn load_older(&self, channel_id: String) {
        if let Some(filled) = lock(&self.state).filled.get_mut(&channel_id) {
            filled.pages = 0;
        }
        self.send(Command::LoadOlder { channel_id });
    }

    pub fn open_thread(&self, root_id: String) {
        let mut state = lock(&self.state);
        state.read_to.remove(&root_id);
        state.opened.insert(root_id.clone());
        drop(state);
        self.send(Command::OpenThread { root_id });
    }

    /// The conversation the user looks at from now on, if any: a channel, or
    /// the thread that a message starts there.
    pub fn look_at(&self, place: Option<(String, String)>) {
        let mut state = lock(&self.state);
        state.seen = place;
        state.read_seen();
    }

    pub fn close_thread(&self, root_id: String) {
        let mut state = lock(&self.state);
        state.opened.remove(&root_id);
        state.typed.retain(|(_, root), _| *root != root_id);
        state.older_replies.remove(&root_id);
        state.threads.remove(&root_id);
        state.forget_sent(&root_id);
        state.shown_threads.remove(&root_id);
        state.commands.retain(|(_, root), _| *root != root_id);
        drop(state);
        self.send(Command::CloseThread { root_id });
    }

    pub fn upload(
        &self,
        id: String,
        channel_id: String,
        name: String,
        path: PathBuf,
        size: u64,
        (width, height): (i32, i32),
    ) {
        let kind = name.rsplit('.').next().unwrap_or_default().to_lowercase();
        let info = FileInfo {
            name: name.clone(),
            size: size as i64,
            mime_type: if width > 0 {
                format!("image/{kind}")
            } else {
                String::new()
            },
            width: width.into(),
            height: height.into(),
            ..FileInfo::default()
        };
        lock(&self.state).uploads.insert(id.clone(), info);
        self.send(Command::Upload {
            upload_id: id,
            channel_id,
            file_name: name,
            contents: matty_api::Contents::Path(path),
        });
    }

    pub fn download(&self, file_id: String, name: String) {
        // A folder for each, so that two with the same name keep it.
        let folder = self
            .opened
            .join(file_id.replace(|c: char| !c.is_alphanumeric(), "_"));
        self.send(Command::Download {
            file_id,
            folder,
            name,
        });
    }

    /// Changes a message's text and takes the files `removed` off it.
    pub fn edit_message(&self, post_id: String, message: String, removed: &[String]) {
        // The server wants those that stay. Without the message at hand it
        // keeps them all.
        let file_ids = {
            let state = lock(&self.state);
            let shown = state.posts.values().chain(state.threads.values());
            shown
                .flat_map(|posts| posts.iter())
                .find(|post| !removed.is_empty() && post.id == post_id)
                .map(|post| {
                    let files = state.files(post).into_iter().map(|file| file.id);
                    files.filter(|id| !removed.contains(id)).collect()
                })
        };
        self.send(Command::EditPost {
            post_id,
            message,
            file_ids,
        });
    }

    /// The folders of what the phone can load again: pictures, and files the
    /// user opened. Beside them are a few settings, which stay.
    fn stored(&self) -> impl Iterator<Item = PathBuf> {
        let media = self
            .opened
            .parent()
            .and_then(|at| std::fs::read_dir(at).ok());
        let entries = media.into_iter().flatten().flatten();
        entries.map(|entry| entry.path()).filter(|at| at.is_dir())
    }

    pub fn storage_used(&self) -> i64 {
        fn size(folder: &Path) -> u64 {
            let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
            entries
                .filter_map(|entry| Some((entry.path(), entry.metadata().ok()?)))
                .map(|(at, about)| {
                    if about.is_dir() {
                        size(&at)
                    } else {
                        about.len()
                    }
                })
                .sum()
        }
        i64::try_from(self.stored().map(|at| size(&at)).sum::<u64>()).unwrap_or(i64::MAX)
    }

    /// Deletes those. The store notices when it looks for one.
    pub fn free_storage(&self) {
        for folder in self.stored() {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    pub fn follow_thread(&self, root_id: String, follow: bool) {
        self.send(Command::FollowThread {
            team_id: lock(&self.state).team.clone(),
            root_id,
            follow,
        });
    }

    pub fn read_thread(&self, root_id: String) {
        self.send(Command::ReadThread {
            team_id: lock(&self.state).team.clone(),
            root_id,
        });
    }

    pub fn read_all_threads(&self) {
        self.send(Command::ReadAllThreads {
            team_id: lock(&self.state).team.clone(),
        });
    }

    /// Loads a list of messages. The saved ones are loaded again whenever they
    /// change.
    pub fn load_listing(&self, listing: Listing) {
        let mut state = lock(&self.state);
        state.saved_asked |= listing == Listing::Saved;
        state.sync.send(Command::LoadListing(listing));
    }

    pub fn mark_unread(&self, post_id: String) {
        {
            let mut state = lock(&self.state);
            // It stays unread while the user is still there.
            let open = state.posts.values().chain(state.threads.values());
            let place = open
                .flat_map(|posts| posts.iter())
                .find(|post| post.id == post_id)
                .map(|post| match post.root_id.as_str() {
                    "" => post.channel_id.clone(),
                    root_id => root_id.to_owned(),
                });
            state.read_to.extend(place.map(|id| (id, ALL_READ)));
            // The "New messages" line moves above it.
            let post = state.posts.values().flat_map(|posts| posts.iter());
            let found = post.clone().find(|post| post.id == post_id).cloned();
            if let Some(post) = found {
                state
                    .read_until
                    .insert(post.channel_id.clone(), post.create_at - 1);
                state.redraw.insert(post.channel_id);
            }
        }
        self.send(Command::MarkUnread { post_id });
    }

    pub fn set_presence(&self, presence: Presence, busy_until: Option<i64>) {
        let request = Request::SetStatus {
            status: match presence {
                Presence::Online => presence::Presence::Online,
                Presence::Away => presence::Presence::Away,
                Presence::Busy => presence::Presence::Dnd,
                Presence::Offline | Presence::Out => presence::Presence::Offline,
            }
            .server_name()
            .into(),
            dnd_end_time: busy_until.map(|end| end / 1000),
        };
        self.change_me(request, |state| {
            state.presence.insert(state.me.id.clone(), presence);
        });
    }

    pub fn set_status(&self, status: Option<(String, String, ClearAfter, Option<i64>)>) {
        let status = status.map(|(emoji, text, clear, until)| CustomStatus {
            emoji,
            text: text.trim().to_owned(),
            duration: clear.server_name().into(),
            expires_at: until
                .and_then(|end| jiff::Timestamp::from_millisecond(end).ok())
                .map(|end| end.to_string())
                .unwrap_or_default(),
        });
        let line = status.as_ref().and_then(status_line);
        self.change_me(Request::SetCustomStatus { status }, |state| {
            state.me.status = line;
        });
    }

    /// Changes the user's profile. `password` is theirs, which the server wants
    /// with a new email address.
    pub fn set_profile(&self, profile: Profile, password: String) {
        let (before, locks) = {
            let state = lock(&self.state);
            (state.me.profile.clone(), state.me.locks)
        };
        let field = |text: &str, before: &str, locked: bool| {
            let text = text.trim();
            (!locked && text != before).then(|| text.to_owned())
        };
        let email = field(&profile.email, &before.email, locks.email).map(|it| it.to_lowercase());
        let patch = ProfilePatch {
            first_name: field(&profile.first_name, &before.first_name, locks.name),
            last_name: field(&profile.last_name, &before.last_name, locks.name),
            nickname: field(&profile.nickname, &before.nickname, locks.nickname),
            position: field(&profile.position, &before.position, locks.position),
            username: field(&profile.username, &before.username, locks.username),
            email: email.clone(),
            password: email.map(|_| password),
            ..ProfilePatch::default()
        };
        self.change_me(Request::UpdateProfile { patch }, |state| {
            state.me.name = own_name(&User {
                username: profile.username.clone(),
                first_name: profile.first_name.clone(),
                last_name: profile.last_name.clone(),
                nickname: profile.nickname.clone(),
                ..User::default()
            });
            state.me.username.clone_from(&profile.username);
            state.me.profile = profile;
        });
    }

    /// What is wrong with a profile the user typed. What they left as it was
    /// is not.
    pub fn profile_problems(&self, typed: &Profile) -> ProfileProblems {
        let before = lock(&self.state).me.profile.clone();
        let email = typed.email.trim();
        let is_email = !email.contains(char::is_whitespace)
            && email.split_once('@').is_some_and(|(name, domain)| {
                !name.is_empty() && !domain.is_empty() && !domain.contains('@')
            });
        ProfileProblems {
            username: (typed.username.trim() != before.username)
                .then(|| hooks::username_problem(typed.username.trim()))
                .flatten(),
            email: (email != before.email && !is_email)
                .then(|| "Enter an email address, such as ada@example.com".into()),
        }
    }

    /// Sets the user's picture from an image's bytes and file name, or goes
    /// back to the one the server makes.
    pub fn set_picture(&self, picture: Option<(Vec<u8>, String)>) {
        let chosen = picture.as_ref().map(|(bytes, _)| bytes.clone());
        self.change_me(Request::SetPicture { picture }, |state| {
            state.me.has_picture = chosen.is_some();
            state.demo_picture = Some(chosen.unwrap_or_default());
        });
    }

    pub fn password_rules(&self) -> PasswordRules {
        let rules = lock(&self.state).password_rules;
        PasswordRules {
            min_length: u32::try_from(rules.min_length).unwrap_or(u32::MAX),
            lowercase: rules.lowercase,
            uppercase: rules.uppercase,
            number: rules.number,
            symbol: rules.symbol,
        }
    }

    pub fn password_problem(
        &self,
        current: &str,
        chosen: &str,
        again: &str,
    ) -> Option<PasswordProblem> {
        if current.is_empty() || chosen.is_empty() {
            None
        } else if !lock(&self.state).password_rules.accepts(chosen) {
            Some(PasswordProblem::Weak)
        } else if chosen != again {
            Some(PasswordProblem::Mismatch)
        } else if chosen == current {
            Some(PasswordProblem::Same)
        } else {
            None
        }
    }

    pub fn change_password(&self, current: String, chosen: String) {
        self.send(Request::ChangePassword {
            current,
            new: chosen,
        });
    }

    /// Fetches the last message of a conversation the phone has none of.
    /// Offline it waits for the connection.
    pub fn load_preview(&self, channel_id: String) {
        let first = lock(&self.state).previews_asked.insert(channel_id.clone());
        if first {
            self.send(Command::LoadPreview { channel_id });
        }
    }

    pub fn load_devices(&self) {
        self.send(Request::Sessions);
    }

    pub fn sign_out_device(&self, id: String) {
        self.send(Request::RevokeSession { session_id: id });
    }

    /// Changes the text and time of a scheduled message. One that could not be
    /// sent is tried again then.
    pub fn change_scheduled(&self, id: &str, message: String, at: i64) {
        let post = {
            let state = lock(&self.state);
            state.scheduled.iter().find(|post| post.id == id).cloned()
        };
        if let Some(post) = post {
            self.send(Command::Schedule(Box::new(ScheduledPost {
                message,
                scheduled_at: at,
                processed_at: 0,
                error_code: String::new(),
                ..post
            })));
        }
    }

    /// Asks the server to change something about the user, which it answers
    /// with what they are now. The demo has no server, so it runs `demo`.
    fn change_me(&self, request: Request, demo: impl FnOnce(&mut State)) {
        let mut state = lock(&self.state);
        if state.demo {
            demo(&mut state);
            self.send(Command::ShowCache);
        } else {
            self.send(request);
        }
    }

    pub fn load_files(&self, channel_id: String) {
        self.send(Request::ChannelFiles {
            team_id: lock(&self.state).team.clone(),
            channel_id,
        });
    }

    pub fn browse_channels(&self) {
        self.send(Command::Browse {
            team_id: lock(&self.state).team.clone(),
        });
    }

    pub fn create_channel(&self, name: &str, purpose: &str, private: bool) {
        self.send(Request::CreateChannel {
            team_id: lock(&self.state).team.clone(),
            name: channel_address(name),
            display_name: name.trim().to_owned(),
            purpose: purpose.trim().to_owned(),
            private,
        });
    }

    pub fn convert_group(&self, channel_id: String, team_id: String, name: &str) {
        self.send(Request::ConvertGroup {
            channel_id,
            team_id,
            name: channel_address(name),
            display_name: name.trim().to_owned(),
        });
    }

    pub fn move_message(&self, post_id: String, channel_id: String, what: Moves) {
        if what == Moves::Thread {
            return self.send(Request::MoveThread {
                post_id,
                channel_id,
            });
        }
        let mut state = lock(&self.state);
        let Some(message) = state.shown_post(&post_id).map(|post| post.message.clone()) else {
            return;
        };
        // The original goes once the server has the copy, so nothing is lost
        // when that fails.
        let now = jiff::Timestamp::now().as_microsecond();
        let pending_post_id = format!("{}:{now}", state.me.id);
        state.moving.insert(pending_post_id.clone(), post_id);
        self.send(Command::SendPost {
            pending_post_id,
            channel_id,
            root_id: String::new(),
            message,
            file_ids: Vec::new(),
            local_files: Vec::new(),
            props: HashMap::new(),
            priority: None,
            kind: String::new(),
        });
    }

    /// How long a burn-on-read message to a channel lasts once it is read.
    /// The server takes none for oneself or for a bot.
    pub fn burns_after(&self, channel_id: &str) -> Option<i32> {
        let state = lock(&self.state);
        let seconds = state.gates.burn_on_read?;
        let reader = state
            .channel(channel_id)
            .and_then(|channel| channel.dm_user_id.as_deref());
        let refused = reader.is_some_and(|id| {
            id == state.me.id || state.users.get(id).is_some_and(|user| user.is_bot)
        });
        (!refused).then(|| i32::try_from(seconds).unwrap_or(i32::MAX))
    }

    pub fn change_channel_notify(&self, channel_id: String, change: NotifyChange) {
        let switch = |on| if on { "on" } else { "off" };
        let (name, value) = match change {
            NotifyChange::Level(level) => (
                "push",
                match level {
                    None => "default",
                    Some(level) => level_name(level),
                },
            ),
            NotifyChange::Replies(all) => ("push_threads", if all { "all" } else { "mention" }),
            NotifyChange::IgnoreEveryone(on) => ("ignore_channel_mentions", switch(on)),
            NotifyChange::FollowThreads(on) => ("channel_auto_follow_threads", switch(on)),
        };
        self.set_channel_prop(channel_id, name, value);
    }

    /// The server keeps the channel's other settings.
    fn set_channel_prop(&self, channel_id: String, name: &str, value: &str) {
        self.send(Request::SetChannelNotifications {
            channel_id,
            props: HashMap::from([(name.to_owned(), value.to_owned())]),
        });
    }

    pub fn change_my_notify(&self, change: MyNotifyChange) {
        let mut state = lock(&self.state);
        if state.notify_props.is_empty() {
            return;
        }
        let set = |name: &str, value: &str| {
            let mut props = state.notify_props.clone();
            props.insert(name.to_owned(), value.to_owned());
            props
        };
        let on = |name: &str, on: bool| set(name, if on { "true" } else { "false" });
        let props = match change {
            MyNotifyChange::Level(level) => set("push", level_name(level)),
            MyNotifyChange::When(when) => set(
                "push_status",
                match when {
                    NotifyWhen::Always => "online",
                    NotifyWhen::Away => "away",
                    NotifyWhen::Offline => "offline",
                },
            ),
            MyNotifyChange::Replies(all) => {
                set("push_threads", if all { "all" } else { "mention" })
            }
            MyNotifyChange::FirstName(name) => on("first_name", name),
            MyNotifyChange::Everyone(everyone) => on("channel", everyone),
            MyNotifyChange::AddKeywords(typed) => add_keywords(
                &state.me.username,
                &state.notify_props,
                KeywordList::Mention,
                &typed,
            ),
            MyNotifyChange::RemoveKeyword(word) => {
                remove_keyword(&state.notify_props, KeywordList::Mention, &word)
            }
            MyNotifyChange::Email(email) => on("email", email),
            MyNotifyChange::EmailReplies(all) => {
                set("email_threads", if all { "all" } else { "mention" })
            }
            MyNotifyChange::AutoReply(reply) => {
                let mut props = on("auto_responder_active", reply.on);
                props.insert("auto_responder_message".to_owned(), reply.message);
                props
            }
        };
        // The server takes all of them at once, so the next change has to
        // build on this one.
        state.notify_props.clone_from(&props);
        self.send(Request::SetNotifyProps {
            notify_props: props,
        });
    }

    /// Shows others the user's time in `zone`, or in their phone's with `None`.
    pub fn change_zone(&self, zone: Option<String>) {
        let mut state = lock(&self.state);
        let Some(props) = &state.zone_props else {
            return;
        };
        let next = presence::chosen_zone(props, zone, presence::device_zone());
        self.send(zone_request(next.clone()));
        state.zone_props = Some(next);
    }

    pub fn load_older_mentions(&self) {
        lock(&self.state).ask_older_mentions();
    }

    /// Counts a thread's newest reply as unread again.
    pub fn unread_thread(&self, root_id: String) {
        self.send(Command::UnreadThread {
            team_id: lock(&self.state).team.clone(),
            root_id,
        });
    }

    pub fn jump_to_date(&self, channel_id: String, days: Vec<(String, i64)>, offset: i32) {
        let state = lock(&self.state);
        self.send(Request::JumpToDate {
            team_id: state.team_of(&channel_id),
            channel_id,
            days,
            time_zone_offset: offset,
            collapsed_threads: state.display.threads.unwrap_or_default(),
        });
    }

    pub fn load_older_threads(&self) {
        self.send(Command::LoadMoreThreads {
            team_id: lock(&self.state).team.clone(),
        });
    }

    pub fn load_members(&self, channel_id: String) {
        let mut state = lock(&self.state);
        if state.demo {
            // Everyone in the made-up workspace is in its channels, so there
            // is nobody to add either.
            state.demo_members = Some(channel_id);
            self.send(Command::FindPeople {
                team_id: state.team.clone(),
            });
        } else {
            self.send(Request::ChannelMembers { channel_id });
        }
    }

    pub fn find_addable(&self, channel_id: String) {
        let state = lock(&self.state);
        if state.demo {
            drop(state);
            return self.load_members(channel_id);
        }
        let open = state.open.get(&channel_id);
        self.send(Request::NonMembers {
            team_id: state.team.clone(),
            group_constrained: open.is_some_and(|(channel, _)| channel.group_constrained),
            channel_id,
        });
    }

    pub fn add_members(&self, channel_id: String, user_ids: Vec<String>) {
        lock(&self.state).joining = Some(Joining {
            channel_id: channel_id.clone(),
            user_ids: user_ids.clone(),
            present: true,
        });
        self.send(Request::AddMembers {
            channel_id,
            user_ids,
        });
    }

    /// Adds the people the server says a mention did not reach.
    pub fn add_mentioned(&self, post_id: &str) {
        let state = lock(&self.state);
        let private = &state.interactive.private;
        let Some(post) = private.iter().find(|post| post.id == post_id) else {
            return;
        };
        let channel_id = post.channel_id.clone();
        let user_ids = matty_model::mentions::not_in_channel(post);
        drop(state);
        self.add_members(channel_id, user_ids);
    }

    pub fn remove_member(&self, channel_id: String, user_id: String) {
        lock(&self.state).joining = Some(Joining {
            channel_id: channel_id.clone(),
            user_ids: vec![user_id.clone()],
            present: false,
        });
        self.send(Request::RemoveMember {
            channel_id,
            user_id,
        });
    }

    pub fn load_people(&self) {
        self.send(Command::FindPeople {
            team_id: lock(&self.state).team.clone(),
        });
    }

    /// Asks for those that `term` names, when the list of everyone stops short.
    pub fn find_people(&self, term: String) {
        let mut state = lock(&self.state);
        state.looked_for = term;
        state.look_for_people();
    }

    pub fn message_person(&self, user_id: String) -> Option<ChannelRow> {
        let mut state = lock(&self.state);
        let open = state.channels().find(|channel| {
            channel.kind == "D" && channel.dm_user_id.as_deref() == Some(user_id.as_str())
        });
        if let Some(channel) = open.cloned() {
            return Some(state.channel_row(&channel));
        }
        self.send(Request::OpenDirect {
            user_ids: vec![user_id],
        });
        None
    }

    pub fn need_avatar(&self, user_id: &str) {
        lock(&self.state).ask_avatar(user_id);
    }

    pub fn people(&self, user_ids: &[String]) -> Vec<PersonRow> {
        let mut state = lock(&self.state);
        let known = user_ids.iter().filter_map(|id| state.users.get(id));
        let rows: Vec<PersonRow> = known.map(|user| state.person(user)).collect();
        for row in &rows {
            state.ask_avatar(&row.id);
        }
        rows
    }

    pub fn link_to(&self, post_id: &str) -> String {
        lock(&self.state).link_to(post_id)
    }

    pub fn link_to_channel(&self, channel_id: &str) -> String {
        lock(&self.state).link_to_channel(channel_id)
    }

    pub fn flag_form(&self) -> Option<FlagForm> {
        let state = lock(&self.state);
        let config = state.flagging.get(&state.team)?;
        Some(FlagForm {
            reasons: config.reasons.clone(),
            comment_required: config.reporter_comment_required,
        })
    }

    /// Only a message in a public channel can go elsewhere, as in the official
    /// client.
    pub fn forward_place(&self, post_id: &str) -> ForwardPlace {
        let mut state = lock(&self.state);
        let here = state
            .known_post(post_id)
            .map(|post| post.channel_id.clone());
        let Some(channel) = here.and_then(|id| state.readable(&id)) else {
            return ForwardPlace::Unknown;
        };
        let reason = match channel.kind {
            ChannelKind::Public => return ForwardPlace::Anywhere,
            ChannelKind::Private => format!(
                "This message is from a private channel, so it can only be shared in {}.",
                channel.name
            ),
            _ => "This message is from a private conversation, so it can only be shared with the \
                  people in it."
                .to_owned(),
        };
        ForwardPlace::Home(ForwardHome { channel, reason })
    }

    pub fn follow_link(&self, url: String) -> LinkStep {
        let mut state = lock(&self.state);
        let teams: Vec<&str> = state.team_names.values().map(String::as_str).collect();
        if invites::is_invite(&url, &state.server, state.team_rules.site_url.as_deref()) {
            return LinkStep::Invite;
        }
        let team_id = |name: &str| {
            let named = |(_, team): &(&String, &String)| team.eq_ignore_ascii_case(name);
            state.team_names.iter().find(named)
        };
        let team_page = |name: &str, threads| LinkStep::Team {
            team_id: team_id(name).map_or_else(|| state.team.clone(), |(id, _)| id.clone()),
            threads,
        };
        let mut at = String::new();
        let query = match links::route(&url, Some(&state.server), &teams) {
            LinkTarget::Home { team } => return team_page(&team, false),
            LinkTarget::Threads { team } => return team_page(&team, true),
            // The server's own pages, and a group message by its people's
            // names, which the server does not know it by.
            LinkTarget::External(_) | LinkTarget::ServerHome | LinkTarget::GroupMessage { .. } => {
                return LinkStep::Outside {
                    ask: !links::opens_directly(&url),
                };
            }
            LinkTarget::Nothing | LinkTarget::AddToChannel { .. } => return LinkStep::Nothing,
            LinkTarget::Hashtag(tag) => {
                return LinkStep::Search {
                    terms: format!("#{tag}"),
                };
            }
            LinkTarget::User(username) => {
                if let Some(group) = state.groups.named(&username) {
                    return LinkStep::Group { group };
                }
                LinkQuery::User { username }
            }
            LinkTarget::Channel { team, name } => LinkQuery::Channel {
                team_id: team
                    .and_then(|team| team_id(&team))
                    .map_or_else(|| state.team.clone(), |(id, _)| id.clone()),
                name,
            },
            LinkTarget::Permalink { post_id, .. } => {
                at.clone_from(&post_id);
                LinkQuery::Post { post_id }
            }
        };
        state.followed_link = Some(FollowedLink {
            url,
            query: query.clone(),
            post_id: at,
        });
        self.send(Command::ResolveLink { query });
        LinkStep::Wait
    }

    pub fn run_action(&self, post_id: String, action_id: String, value: Option<String>) {
        let mut state = lock(&self.state);
        let lists = state.posts.values().chain(state.threads.values());
        let shown = lists.flat_map(|posts| posts.iter());
        let mut posts = shown.chain(&state.interactive.private);
        let Some(post) = posts.find(|post| post.id == post_id) else {
            return;
        };
        let channel_id = post.channel_id.clone();
        let cookie = post
            .attachments()
            .iter()
            .flat_map(|card| &card.actions)
            .find(|action| action.id == action_id)
            .map_or_else(String::new, |action| action.cookie.clone());
        let team = state.team_of(&channel_id);
        state
            .interactive
            .press(&post_id, &action_id, &channel_id, &team);
        self.send(Request::RunPostAction {
            post_id,
            action_id,
            selected_option: value,
            cookie,
        });
    }

    pub fn choices_of(&self, source: ChoiceSource) -> Vec<Choice> {
        let state = lock(&self.state);
        let mut choices: Vec<Choice> = match source {
            ChoiceSource::People => state
                .users
                .values()
                .filter(|user| user.delete_at == 0)
                .map(|user| Choice {
                    value: user.id.clone(),
                    label: state.names.of(user),
                })
                .collect(),
            ChoiceSource::Channels => {
                let mut seen = HashSet::new();
                state
                    .channels()
                    .filter(|channel| matches!(channel.kind.as_str(), "O" | "P"))
                    .filter(|channel| seen.insert(&channel.id))
                    .map(|channel| Choice {
                        value: channel.id.clone(),
                        label: channel.display_name.clone(),
                    })
                    .collect()
            }
            ChoiceSource::Listed | ChoiceSource::Integration => Vec::new(),
        };
        choices.sort_by_key(|choice| choice.label.to_lowercase());
        choices
    }

    pub fn dismiss(&self, post_id: &str) {
        let mut state = lock(&self.state);
        let private = &mut state.interactive.private;
        let Some(at) = private.iter().position(|post| post.id == post_id) else {
            return;
        };
        let post = private.remove(at);
        state.redraw.extend([post.channel_id, post.root_id]);
        drop(state);
        self.send(Command::ShowCache);
    }

    pub fn send_form(&self, number: u32, filled: &[Filled]) -> Vec<FormProblem> {
        match lock(&self.state).interactive.send(number, filled) {
            Ok(command) => {
                self.send(command);
                Vec::new()
            }
            Err(problems) => problems,
        }
    }

    pub fn form_changed(&self, number: u32, name: String, filled: &[Filled]) -> bool {
        let command = lock(&self.state).interactive.changed(number, name, filled);
        let waits = command.is_some();
        self.send_some(command);
        waits
    }

    pub fn look_up(&self, number: u32, name: String, typed: String, filled: &[Filled]) {
        let mut state = lock(&self.state);
        self.send_some(state.interactive.look_up(number, name, typed, filled));
    }

    pub fn close_form(&self, number: u32) {
        self.send_some(lock(&self.state).interactive.close(number));
    }

    fn send_some(&self, command: Option<Command>) {
        if let Some(command) = command {
            self.send(command);
        }
    }

    pub fn commands_for(&self, channel_id: String, root_id: String, text: &str) -> Vec<CommandRow> {
        let mut state = lock(&self.state);
        let online = state.online && !state.demo;
        let place = (channel_id, root_id);
        let commands = state.commands.entry(place.clone()).or_default();
        for line in commands.typed(text, online) {
            state.ask_commands(&place, line);
        }
        state.command_rows(&place)
    }

    pub fn send_line(&self, channel_id: String, root_id: String, text: String) -> SendStep {
        let mut state = lock(&self.state);
        let place = if root_id.is_empty() {
            slash::Place::Channel
        } else {
            slash::Place::Thread
        };
        let may = state.may_run(&channel_id);
        let local = match slash::parse(&text, place) {
            Line::Message => return SendStep::Message { text },
            Line::Server(_) => None,
            Line::Local(local) => Some(local),
        };
        match local {
            Some(Local::Code(text)) => SendStep::Message { text },
            Some(Local::Search(terms)) => SendStep::Search { terms },
            Some(Local::Settings) => SendStep::Settings,
            Some(Local::SignOut) => SendStep::SignOut,
            Some(Local::Leave) if may("leave") => SendStep::Leave,
            Some(Local::Header | Local::Purpose) if may("header") => SendStep::EditChannel,
            Some(Local::Mute) => {
                let mute = !state.channel(&channel_id).is_some_and(|row| row.muted);
                drop(state);
                self.mute_channel(&channel_id, mute, None);
                let said = if mute {
                    "Channel muted."
                } else {
                    "Channel unmuted."
                };
                SendStep::Done { said: said.into() }
            }
            Some(Local::CollapsePreviews(on)) if may("collapse") => {
                drop(state);
                self.send(display::command(DisplayChange::CollapsePreviews(on)));
                let said = if on {
                    "Link previews start closed."
                } else {
                    "Link previews start open."
                };
                SendStep::Done { said: said.into() }
            }
            Some(Local::Status(status)) => {
                let (presence, said) = match status {
                    "online" => (Presence::Online, "You are now online."),
                    "away" => (Presence::Away, "You are now away."),
                    "dnd" => (Presence::Busy, "Do not disturb is on."),
                    _ => (Presence::Offline, "You now appear offline."),
                };
                drop(state);
                self.set_presence(presence, None);
                SendStep::Done { said: said.into() }
            }
            // The server says what it makes of the rest.
            _ => {
                let command = text.trim().to_owned();
                let request = Request::ExecuteCommand {
                    team_id: state.team_of(&channel_id),
                    channel_id: channel_id.clone(),
                    root_id: root_id.clone(),
                    command: command.clone(),
                };
                let commands = state.commands.entry((channel_id, root_id)).or_default();
                commands.started(&command);
                self.send(request);
                SendStep::Wait
            }
        }
    }

    /// The server's own emoji, A to Z.
    pub fn own_emoji(&self) -> Vec<OwnEmoji> {
        let state = lock(&self.state);
        let row = |one: &Emoji| OwnEmoji {
            id: one.id.clone(),
            name: one.name.clone(),
            can_delete: state.roles.is_admin() || one.creator_id == state.me.id,
        };
        let mut rows: Vec<OwnEmoji> = state.own_emoji.iter().map(row).collect();
        rows.sort_by(|a, b| a.name.cmp(&b.name));
        rows
    }

    /// Whether the server has its own emoji called `name`.
    pub fn has_own_emoji(&self, name: &str) -> bool {
        lock(&self.state).is_custom_emoji(name)
    }

    pub fn emoji_choices(&self) -> Vec<EmojiChoice> {
        let state = lock(&self.state);
        let mut custom: Vec<&String> = state.custom_emoji.values().collect();
        custom.sort();
        let custom = custom.into_iter().map(|name| EmojiChoice {
            name: name.clone(),
            emoji: String::new(),
            words: name.clone(),
            group: String::new(),
            tones: Vec::new(),
        });
        custom.chain(text::emoji_choices()).collect()
    }
}

/// What a server is called until its admin says otherwise.
const MATTERMOST: &str = "Mattermost";

/// The open team's followed threads, latest reply first.
#[derive(Default)]
struct Followed {
    threads: Arc<[ThreadSummary]>,
    /// Their first messages and newest replies, where the phone has them.
    roots: Arc<[Post]>,
    newest: Arc<[Post]>,
    /// There are older ones, and whether they could not be loaded.
    more: bool,
    failed: bool,
}

/// The messages kept of a team that is not the open one.
fn kept_posts((mentions, followed): &(Mentioned, Followed)) -> impl Iterator<Item = &Post> {
    [
        &mentions.posts[..],
        &followed.roots[..],
        &followed.newest[..],
    ]
    .into_iter()
    .flatten()
}

/// The link the user tapped last, until it is known where it goes.
struct FollowedLink {
    url: String,
    query: LinkQuery,
    /// The message it names, or empty.
    post_id: String,
}

/// People being added to a channel or removed from it.
struct Joining {
    channel_id: String,
    user_ids: Vec<String>,
    /// They will be in it, rather than gone.
    present: bool,
}

/// A text as the app draws it, with what else in its message decided that.
struct Drawn {
    text: String,
    images: HashMap<String, PostImage>,
    channels: Option<serde_json::Value>,
    /// Marked in its channel only.
    words: Option<Vec<String>>,
    blocks: Vec<RichBlock>,
}

/// What a message was when it was read for links (when it was changed, and how
/// long it is), and whether it had any.
type Linked = ((i64, usize), bool);

/// More messages than this are not remembered to link somewhere or not.
const MOST_LINKED: usize = 4096;

/// More texts than this under one id are from edits.
const MOST_TEXTS: usize = 100;

/// A list of messages as the app has it.
struct SentPosts {
    number: u32,
    rows: Vec<PostRow>,
    /// What else was said with it.
    about: (bool, bool),
}

struct State {
    /// Texts by the message they are in, or the channel. Emptied when what
    /// their words mean changes; see [`text::Known`].
    drawn: RefCell<HashMap<String, Vec<Drawn>>>,
    linked: RefCell<HashMap<String, Linked>>,
    /// How many there can be before those no longer held are dropped.
    drawn_room: usize,
    /// The channel of the demo whose members were asked for.
    demo_members: Option<String>,
    /// Who can be written to, as far as the phone knows.
    everyone: Vec<User>,
    /// Whom the user typed the name of last.
    looked_for: String,
    /// People can only be written to within a team.
    dms_within_team: bool,
    /// Channels to open once the sidebar has them, and who they were asked for
    /// by.
    ready: Vec<(String, Vec<String>)>,
    /// The picture just chosen in the demo, until the app has it. Empty for
    /// none.
    demo_picture: Option<Vec<u8>>,
    /// A count from before this was done can still arrive, so the channel's
    /// members are loaded again with each count until they show it.
    joining: Option<Joining>,
    /// Open channels as the server has them, and the user's place in them.
    open: HashMap<String, (Arc<Channel>, Option<Arc<ChannelMember>>)>,
    roles: Roles,
    /// The user's own notification settings, by Mattermost's names.
    notify_props: HashMap<String, String>,
    /// What the phone notifies about by itself.
    notices: Notices,
    /// How many messages are pinned in each channel that was opened.
    pinned: HashMap<String, i64>,
    /// The bookmarks of each channel that was opened, where the server has them.
    bookmarks: HashMap<String, Arc<[ChannelBookmark]>>,
    /// The channel whose pinned messages were asked for last, with them.
    pinned_posts: Option<(String, Arc<[Post]>)>,
    interactive: Interactive,
    /// The slash commands being typed, by channel and thread.
    commands: HashMap<(String, String), Slash>,
    /// The boxes typed in, by channel and thread.
    typed: HashMap<(String, String), suggest::Typed>,
    /// Each team's public channels, by name and by name in web addresses, once
    /// the server has said.
    other_channels: HashMap<String, Option<Vec<(String, String)>>>,
    /// What else the server offers.
    gates: Gates,
    /// The link the user tapped, while the engine looks for what it names.
    followed_link: Option<FollowedLink>,
    /// The messages that replies in open channels answer and that are not
    /// among the channels' own, by channel id.
    reply_roots: HashMap<String, Arc<[Post]>>,
    /// Open channels whose first message is loaded.
    begun: HashSet<String>,
    /// How far back open channels go that hide some of their messages.
    filled: HashMap<String, Reach>,
    /// The files of the channel they were last asked for.
    channel_files: Option<(String, Arc<[FileInfo]>)>,
    /// Notices that someone types, by channel, thread and person, while their
    /// name is not known.
    typing: Vec<(String, String, String, Instant)>,
    found: Found,
    /// Archived channels that Browse or a search listed, to open and read.
    archived: HashMap<String, Channel>,
    /// The messages the user saved, once asked for.
    saved_posts: Option<Arc<[Post]>>,
    /// Burn-on-read messages whose time ran out, by id, and when the next
    /// one's does.
    burned: HashSet<String>,
    next_burn: Option<i64>,
    saved_asked: bool,
    /// Open channels whose messages stop short of the newest.
    away: HashSet<String>,
    /// Channels whose messages came from the server, if there were any.
    answered: HashSet<String>,
    /// Replies shown in their channel, whose thread the app knows.
    replies_told: HashSet<String>,
    /// Open threads that had messages.
    shown_threads: HashSet<String>,
    /// Files on their way to the server by the app's id, and those there by
    /// the server's.
    uploads: HashMap<String, FileInfo>,
    uploaded: HashMap<String, FileInfo>,
    /// Files in drafts the server was asked about.
    files_asked: HashSet<String>,
    /// Conversations shown without their last message.
    previews_asked: HashSet<String>,
    sync: SyncHandle,
    me: Me,
    /// What mentions the user, and whether their settings said so.
    keys: MentionKeys,
    keys_known: bool,
    groups: groups::Groups,
    hooks: hooks::Hooks,
    /// The server's address, for links to its messages.
    server: String,
    /// The made-up workspace, with no server behind it.
    demo: bool,
    /// The server can be reached, as far as the user needs to know.
    online: bool,
    /// Everything has come from the server once.
    loaded: bool,
    needs_mfa: bool,
    /// The secret of the server's proxy changed.
    needs_secret: bool,
    /// What the server calls itself.
    site: String,
    /// Who may move threads, where the server has that.
    moves: Option<matty_api::capabilities::MoveThreads>,
    /// The user's own address.
    email: String,
    /// Messages on their way to another channel, by the id their copy is sent
    /// with.
    moving: HashMap<String, String>,
    team: String,
    /// The one that was open when the app was last used.
    last_team: String,
    teams: Vec<TeamTab>,
    /// Each team's name in web addresses, by team id.
    team_names: HashMap<String, String>,
    /// Each team's sections by team id.
    sidebars: HashMap<String, Arc<[SidebarSection]>>,
    /// The conversations the user closed, which those leave out.
    closed: HashMap<String, Arc<[SidebarChannel]>>,
    team_rules: teams::TeamRules,
    users: HashMap<String, User>,
    names: Names,
    /// Where `me.display` comes from.
    display: Settings,
    told: Told,
    /// Open channels' messages by channel id.
    posts: HashMap<String, Arc<[Post]>>,
    /// The channels and threads that a conversation shows, by the id it was
    /// opened with. The engine can still send what it had on its way for one
    /// that closed meanwhile, which nobody would ever take away again.
    opened: HashSet<String>,
    /// Open threads' messages by their first message's id.
    threads: HashMap<String, Arc<[Post]>>,
    /// Open threads with older replies to load, and whether that failed.
    older_replies: HashMap<String, bool>,
    /// Where each open channel's "New messages" line goes.
    read_until: HashMap<String, i64>,
    /// Up to when each open channel or thread was read on this visit, or
    /// `ALL_READ` once the user marked it unread.
    read_to: HashMap<String, i64>,
    /// The channel on screen, or the thread that a message starts there.
    seen: Option<(String, String)>,
    /// The open team's messages that mention the user, newest first.
    mentions: Mentioned,
    followed: Followed,
    /// Both for the teams shown before, by team id.
    left: HashMap<String, (Mentioned, Followed)>,
    /// Custom emoji names by id.
    custom_emoji: HashMap<String, String>,
    /// The same with who added each.
    own_emoji: Arc<[Emoji]>,
    /// Ids of the messages the user saved.
    saved: HashSet<String>,
    /// The version of each picture that was asked for, when known.
    avatars_asked: HashMap<String, Option<i64>>,
    /// The version of each team's icon, by team id, for those that have one.
    team_icons: HashMap<String, i64>,
    /// The last of each list the app was sent, by its kind and what it is of.
    /// Those of channels and threads leave when they close.
    sent: HashMap<(Discriminant<CoreEvent>, String), CoreEvent>,
    /// The messages the app has of each open channel and thread, and how many
    /// lists of them it got.
    sent_posts: HashMap<String, SentPosts>,
    lists_sent: u32,
    /// The time of the last message in each channel, as the app has it.
    times_told: HashMap<String, i64>,
    emoji_asked: HashMap<String, i64>,
    /// The version of each picture that did not come, to ask again.
    lost_pictures: HashMap<(Picture, String), i64>,
    synced_profile: SyncedProfile,
    /// Guests are marked as such.
    tags_guests: bool,
    /// The server offers multi-factor authentication, and it asks for it.
    offers_mfa: (bool, bool),
    offers_tokens: bool,
    notifies_phones: bool,
    sends_email: bool,
    replies_by_itself: bool,
    /// The user's time zone as the server has it, once it is known.
    zone_props: Option<HashMap<String, String>>,
    /// The server may take reports of messages.
    takes_flags: bool,
    /// The server's license has banners in channels.
    channel_banners: bool,
    /// What a report asks in each team that takes them.
    flagging: HashMap<String, Arc<FlagConfig>>,
    password_rules: matty_api::PasswordRules,
    /// Statuses by user id.
    presence: HashMap<String, Presence>,
    /// The last message of each direct and group message, by channel id.
    previews: HashMap<String, Post>,
    /// By channel and the thread they reply to.
    drafts: HashMap<(String, String), Arc<Draft>>,
    /// What the server sends for the user later, soonest first.
    scheduled: Arc<[ScheduledPost]>,
    /// How many people are in each channel that was opened.
    members: HashMap<String, i64>,
    /// The names of everyone in a channel. None while they are asked for.
    member_names: HashMap<String, Option<Vec<String>>>,
    /// Why messages were not sent, by channel and the message's id.
    failed: HashMap<String, HashMap<String, String>>,
    /// The files of messages that are not sent, by the same.
    unsent_files: HashMap<String, HashMap<String, Vec<String>>>,
    /// How long after sending a message its text can change, in milliseconds.
    edit_limit: Option<i64>,
    /// How many different emoji a message can have, none where the server
    /// offers no emoji.
    most_reactions: u64,
    /// The most bytes in a file.
    max_file_size: u64,
    /// Words marked in one channel's messages, by channel id, and whether they
    /// just changed.
    channel_words: HashMap<String, Vec<String>>,
    new_words: bool,
    choices: choices::Choices,
    /// Open channels and threads to draw again though their messages did not
    /// change.
    redraw: HashSet<String>,
}

impl State {
    fn channels(&self) -> impl Iterator<Item = &SidebarChannel> {
        self.sidebars
            .values()
            .flat_map(|sections| sections.iter())
            .flat_map(|section| &section.channels)
    }

    /// One of the user's channels, in the sidebar or closed.
    fn channel(&self, id: &str) -> Option<&SidebarChannel> {
        let closed = self.closed.values().flat_map(|channels| channels.iter());
        self.channels()
            .chain(closed)
            .find(|channel| channel.id == id)
    }

    /// Reads what is new in the conversation on screen. Only when something came
    /// since the last time: one marked unread on another device stays so.
    fn read_seen(&mut self) {
        let Some((channel_id, root_id)) = self.seen.clone() else {
            return;
        };
        let (id, newest, command) = if root_id.is_empty() {
            let channel = self.channel(&channel_id);
            let unread = channel.filter(|channel| channel.unreads.is_unread());
            let Some(channel) = unread.filter(|_| !self.away.contains(&channel_id)) else {
                return;
            };
            let view = Command::ViewChannel {
                channel_id: channel_id.clone(),
                prev_channel_id: String::new(),
            };
            (channel_id, channel.active_at, view)
        } else {
            let listed = self.followed.threads.iter().find(|t| t.id == root_id);
            let newest = match listed {
                Some(thread) => (thread.unread_replies > 0).then_some(thread.last_reply_at),
                // The list has not come, or does not go back that far. Only
                // the server knows if one the user follows was read.
                None => self
                    .threads
                    .get(&root_id)
                    .filter(|posts| posts.iter().any(|post| post.is_following == Some(true)))
                    .and_then(|posts| posts.iter().map(|post| post.create_at).max()),
            };
            let Some(newest) = newest else {
                return;
            };
            let read = Command::ReadThread {
                team_id: self.team_of(&channel_id),
                root_id: root_id.clone(),
            };
            (root_id, newest, read)
        };
        if self.read_to.get(&id).is_none_or(|read| newest > *read) {
            self.read_to.insert(id, newest);
            self.sync.send(command);
        }
    }

    /// A channel's team. Direct messages have none, so the open one stands for
    /// them.
    fn team_of(&self, channel_id: &str) -> String {
        self.open
            .get(channel_id)
            .map(|(channel, _)| channel.team_id.clone())
            .filter(|team| !team.is_empty())
            .unwrap_or_else(|| self.team.clone())
    }

    /// Asks the server what may come next in a command.
    fn ask_commands(&self, (channel_id, root_id): &(String, String), line: String) {
        self.sync.send(Request::SuggestCommands {
            team_id: self.team_of(channel_id),
            channel_id: channel_id.clone(),
            root_id: root_id.clone(),
            user_input: line,
        });
    }

    /// Which of Mattermost's own commands are for this phone, and allowed in a
    /// channel.
    fn may_run(&self, channel_id: &str) -> impl Fn(&str) -> bool + use<> {
        let about = self.about(channel_id);
        let leave = self.open.get(channel_id).is_none_or(|(channel, _)| {
            matches!(channel.kind.as_str(), "O" | "P") && channel.name != DEFAULT_CHANNEL
        });
        // The demo has no account to keep that.
        let previews = !self.demo && self.me.display.link_previews == Some(true);
        move |trigger| match trigger {
            "shortcuts" => false,
            "collapse" | "expand" => previews,
            "leave" => leave,
            "header" | "purpose" | "rename" => about.as_ref().is_none_or(|about| about.can_edit),
            "kick" | "remove" => about.as_ref().is_none_or(|about| about.can_remove),
            _ => true,
        }
    }

    fn command_rows(&self, place: &(String, String)) -> Vec<CommandRow> {
        let Some(commands) = self.commands.get(place) else {
            return Vec::new();
        };
        let may = self.may_run(&place.0);
        let describe =
            |command: &Builtin| may(command.trigger).then(|| command.description.to_owned());
        commands
            .rows(describe)
            .into_iter()
            .map(|row| CommandRow {
                line: row.line,
                hint: row.hint,
                description: row.description,
            })
            .collect()
    }

    /// The server ran a command of this phone, or refused it.
    fn command_ran(
        &mut self,
        place: (String, String),
        command: &str,
        outcome: Result<CommandResponse, String>,
    ) -> Vec<CoreEvent> {
        let mut events = Vec::new();
        if let Ok(answer) = &outcome {
            let team = self.team_of(&place.0);
            self.interactive.at(&place.0, &team);
            if let Some(form) = self.interactive.passed_on(&answer.trigger_id) {
                events.extend(self.open_form(&form));
            }
            // The user may have left since, and what they wrote was kept.
            if let Some(draft) = self.drafts.get(&place)
                && draft.message.trim() == command
            {
                self.sync.send(Command::SaveDraft {
                    channel_id: place.0.clone(),
                    root_id: place.1.clone(),
                    message: String::new(),
                    file_ids: draft.file_ids.clone(),
                });
            }
        }
        let open = self.commands.get_mut(&place);
        let is_open = open.is_some();
        if let Some(commands) = open {
            commands.ran(command, &outcome);
        }
        let (problem, goto) = match outcome {
            Ok(answer) => (None, answer.goto_location),
            Err(problem) => (Some(problem), String::new()),
        };
        if is_open {
            events.push(CoreEvent::CommandRan {
                channel_id: place.0,
                root_id: place.1,
                problem,
                goto,
            });
        } else if let Some(message) = problem {
            events.push(CoreEvent::Failed { message });
        }
        events
    }

    /// Makes `team_id` the open team and asks for its Activity.
    fn show_team(&mut self, team_id: String) {
        if !self.team.is_empty() {
            self.sync.send(Command::CloseThreadList {
                team_id: self.team.clone(),
            });
        }
        // Shown again as they were until the server has answered.
        let left = (
            std::mem::take(&mut self.mentions),
            std::mem::take(&mut self.followed),
        );
        self.left
            .insert(std::mem::replace(&mut self.team, team_id), left);
        (self.mentions, self.followed) = self.left.remove(&self.team).unwrap_or_default();
        self.mentions.asked = false;
        // The names of its channels.
        self.drawn.take();
        self.sync.send(Command::OpenThreadList {
            team_id: self.team.clone(),
        });
        self.ask_mentions();
        self.ask_roles();
        self.ask_flagging();
    }

    fn ask_flagging(&self) {
        if self.takes_flags && !self.team.is_empty() {
            self.sync.send(Request::ContentFlagging {
                team_id: self.team.clone(),
            });
        }
    }

    /// Takes in what mentions the user, and looks for mentions again when that
    /// finds others.
    fn know_keys(&mut self, keys: MentionKeys) {
        let before = std::mem::replace(&mut self.keys, keys);
        if before != self.keys {
            self.drawn.take();
        }
        let first = !std::mem::replace(&mut self.keys_known, true);
        if first || before.search_terms() != self.keys.search_terms() {
            // The older ones are for what mentioned the user before.
            self.mentions
                .posts
                .truncate(matty_sync::LISTING_PAGE as usize);
            self.mentions.asked = false;
            self.left.clear();
            self.ask_mentions();
        }
    }

    /// Takes in what the engine reported and returns what to draw again.
    /// To show something new, handle its `ChangeSet` here.
    fn apply(&mut self, burst: Vec<ChangeSet>) -> Vec<CoreEvent> {
        let mut events = Vec::new();
        let mut home = false;
        let mut connection = false;
        let mut activity = false;
        let mut names = false;
        let mut display = false;
        let mut saved = false;
        let mut rows = false;
        let mut drafts = false;
        let mut scheduled = false;
        let mut found = false;
        let mut saved_list = false;
        let mut pinned_list = false;
        let mut files_list = false;
        let mut about = HashSet::new();
        let mut channels = std::mem::take(&mut self.redraw);
        let mut threads = channels.clone();
        if std::mem::take(&mut self.new_words) {
            rows = true;
            about.extend(self.open.keys().cloned());
        }
        for change in burst {
            self.notices.learn(&change);
            match change {
                ChangeSet::Sidebar { team_id, sections } => {
                    let names = |sections: &[SidebarSection]| -> HashSet<(String, String)> {
                        channels_by_name(sections)
                            .map(|channel| (channel.name.clone(), channel.display_name.clone()))
                            .collect()
                    };
                    let here = team_id == self.team;
                    let now = here.then(|| names(&sections));
                    let before = self.sidebars.insert(team_id, sections);
                    if here && now != before.map(|before| names(&before)) {
                        self.drawn.take();
                    }
                    home = true;
                }
                ChangeSet::Unreads { teams } => {
                    // A link to a channel of a team the user left must not
                    // find it here.
                    for left in self.team_names.keys() {
                        if teams.iter().all(|team| team.id != *left) {
                            self.sidebars.remove(left);
                        }
                    }
                    if teams.iter().all(|team| team.id != self.team) {
                        let last = teams.iter().find(|team| team.id == self.last_team);
                        if let Some(team) = last.or(teams.first()) {
                            let moved = !self.team.is_empty();
                            self.show_team(team.id.clone());
                            // A list of people may be open.
                            if moved {
                                self.sync.send(Command::FindPeople {
                                    team_id: self.team.clone(),
                                });
                            }
                        }
                    }
                    self.team_rules.know_teams(&teams);
                    events.extend(self.know_icons(&teams));
                    self.team_names = teams
                        .iter()
                        .map(|team| (team.id.clone(), team.name.clone()))
                        .collect();
                    self.teams = teams
                        .iter()
                        .map(|team| TeamTab {
                            id: team.id.clone(),
                            name: team.display_name.clone(),
                            unread: team.has_unreads,
                            // Without `@channel` and the like in muted
                            // channels, as in `watch`.
                            mentions: (team.mentions - team.wide_mentions) as i32,
                        })
                        .collect();
                    home = true;
                }
                ChangeSet::Users(users) => {
                    let mut news = false;
                    for user in users.iter() {
                        if user.id == self.me.id {
                            self.know_me(user);
                        }
                        let before = self.users.insert(user.id.clone(), user.clone());
                        news |= before.as_ref() != Some(user);
                        // They may have a new picture.
                        if self.avatars_asked.contains_key(&user.id) {
                            self.ask_avatar(&user.id);
                        }
                    }
                    // The same people as they were known, as when a channel is
                    // opened again, change no row.
                    if news {
                        // Nobody can write to someone who left.
                        about.extend(self.open.keys().cloned());
                        names = true;
                    }
                }
                ChangeSet::Groups { groups, mine } => {
                    events.push(self.know_groups(&groups, &mine));
                    let live = self.groups.live.iter();
                    self.know_keys(MentionKeys {
                        groups: live
                            .filter(|group| mine.contains(&group.id))
                            .map(|group| group.name.clone())
                            .collect(),
                        ..self.keys.clone()
                    });
                    names = true;
                }
                ChangeSet::GroupMembers {
                    group_id, members, ..
                } => events.push(self.group_people(group_id, &members)),
                ChangeSet::Integrations(all) => events.push(self.know_integrations(all)),
                ChangeSet::Me(user) => {
                    self.know_me(&user);
                    about.extend(self.open.keys().cloned());
                    if !self.keys_known {
                        self.know_keys(self.keys.clone());
                    }
                    self.users.insert(user.id.clone(), (*user).clone());
                    names = true;
                }
                ChangeSet::Connection(change) => {
                    match change {
                        Connection::Socket(ConnectionState::PreauthRequired) => {
                            self.online = false;
                            self.needs_secret = true;
                        }
                        Connection::Failed { error }
                            if error == matty_api::ApiError::PreauthRequired.to_string() =>
                        {
                            self.online = false;
                            self.needs_secret = true;
                        }
                        Connection::Socket(ConnectionState::Connected { .. }) => {
                            self.online = true;
                            self.needs_secret = false;
                            // Before the first load the engine does not know
                            // whose questions these are.
                            if self.loaded {
                                self.ask_again();
                                // Others may have mentioned the user
                                // meanwhile.
                                self.ask_mentions();
                                drafts = true;
                            }
                        }
                        Connection::Socket(ConnectionState::Reconnecting { attempt, .. })
                            if attempt > OFFLINE_AFTER =>
                        {
                            self.online = false;
                        }
                        Connection::Socket(ConnectionState::Silent) => self.online = false,
                        Connection::Loaded => {
                            self.online = true;
                            self.loaded = true;
                            self.ask_again();
                            drafts = true;
                        }
                        Connection::Failed { .. } => self.online = false,
                        Connection::ChannelLoaded { channel_id } => {
                            self.answered.insert(channel_id.clone());
                            channels.insert(channel_id);
                            continue;
                        }
                        Connection::ChannelFailed { channel_id, .. } => {
                            if self.posts.get(&channel_id).is_none_or(|p| p.is_empty()) {
                                self.forget_sent(&channel_id);
                                events.push(CoreEvent::NotLoaded { channel_id });
                            }
                            continue;
                        }
                        Connection::MfaRequired => {
                            self.online = true;
                            self.needs_mfa = true;
                        }
                        Connection::Loading => self.needs_mfa = false,
                        _ => {}
                    }
                    connection = true;
                }
                ChangeSet::CustomEmoji(emoji) => {
                    // It is all of them, so one that is not in it was deleted.
                    let there: HashSet<&str> = emoji.iter().map(|one| one.id.as_str()).collect();
                    self.emoji_asked.retain(|id, _| there.contains(id.as_str()));
                    let before = self.custom_emoji.len();
                    self.custom_emoji
                        .retain(|id, _| there.contains(id.as_str()));
                    if self.custom_emoji.len() != before {
                        self.drawn.take();
                    }
                    events.push(CoreEvent::OwnEmoji {
                        names: emoji.iter().map(|one| one.name.clone()).collect(),
                    });
                    self.own_emoji = emoji.clone();
                    for emoji in emoji.iter() {
                        let before = self
                            .custom_emoji
                            .insert(emoji.id.clone(), emoji.name.clone());
                        if before.as_ref() != Some(&emoji.name) {
                            self.drawn.take();
                        }
                        let version = Some(emoji.update_at);
                        let asked = self.emoji_asked.insert(emoji.id.clone(), emoji.update_at);
                        if asked != version {
                            self.sync.send(Command::LoadPicture {
                                picture: Picture::Emoji,
                                id: emoji.id.clone(),
                                version,
                            });
                        }
                    }
                    names = true;
                }
                ChangeSet::AccountPreferences(preferences) => {
                    let mut formats = preferences
                        .iter()
                        .filter(|p| p.category == "display_settings" && p.name == "name_format");
                    self.names.account = Some(
                        formats
                            .next()
                            .and_then(|p| NameFormat::from_server(&p.value)),
                    );
                    if self.choices.know(&preferences) {
                        (home, rows, saved_list) = (true, true, true);
                        events.push(CoreEvent::Chosen);
                    }
                    let recent: Vec<_> = CustomStatus::recent(&preferences)
                        .into_iter()
                        .map(|status| StatusOffer {
                            emoji: text::emoji(&status.emoji).unwrap_or_default().to_owned(),
                            name: status.emoji,
                            text: status.text,
                            clear: ClearAfter::again(&status.duration),
                        })
                        .collect();
                    home |= recent != self.me.recent_statuses;
                    self.me.recent_statuses = recent;
                    self.display.account = Some(preferences);
                    display = true;
                    names |= self.names.settle();
                }
                ChangeSet::Config(server) => {
                    let format = server.teammate_name_display.as_deref();
                    self.names.server = format.and_then(NameFormat::from_server);
                    self.names.locked = server.teammate_name_display_locked;
                    names |= self.names.settle();
                    self.display.server = Some(server.clone());
                    display = true;
                    let edition = if server.enterprise_ready {
                        "Enterprise Edition"
                    } else {
                        "Team Edition"
                    };
                    self.me.server_version = format!("Mattermost {}, {edition}", server.version);
                    // Only web pages: the phone would open any app's link.
                    let page = |link: &Option<String>| {
                        link.clone().filter(|link| {
                            link.starts_with("https://") || link.starts_with("http://")
                        })
                    };
                    self.me.server_pages = ServerPages {
                        help: page(&server.help_links.help),
                        terms: page(&server.help_links.terms),
                        privacy: page(&server.help_links.privacy),
                    };
                    self.me.has_statuses = server.custom_statuses;
                    self.me.has_apps = server.oauth_apps;
                    self.me.has_public_links = server.public_links;
                    self.me.has_details = server.profile_attributes;
                    self.me.verifies_email = server.email_verification;
                    self.me.can_deactivate = server.gates.deactivation;
                    self.dms_within_team = server.gates.dms_within_team;
                    self.moves = server.move_threads.clone();
                    self.site = server
                        .site_name
                        .clone()
                        .unwrap_or_else(|| MATTERMOST.to_owned());
                    // Every server has that name until an admin changes it.
                    self.me.site = match self.site.trim() {
                        "" | MATTERMOST => self.me.server.clone(),
                        site => site.to_owned(),
                    };
                    // Asked on every start, as the terms can change.
                    if let Some(re_acceptance_days) = server.custom_terms {
                        self.sync.send(Request::CheckTerms { re_acceptance_days });
                    }
                    self.me.can_schedule = server.scheduled_posts;
                    self.me.can_prioritize = server.gates.labels;
                    self.me.can_ask_ack = server.gates.acks;
                    self.gates = server.gates;
                    self.me.longest_message =
                        i32::try_from(server.max_post_size).unwrap_or(i32::MAX);
                    self.me.takes_files = server.file_attachments && server.phone_rules.uploads;
                    self.me.rules = Some(server.phone_rules.into());
                    self.me.has_gifs = server.giphy_key.is_some();
                    self.me.has_own_emoji = server.custom_emoji;
                    self.told.know(server.announcement.clone());
                    self.me.announcement = self.told.shown();
                    if self.channel_banners != server.channel_banners {
                        self.channel_banners = server.channel_banners;
                        about.extend(self.open.keys().cloned());
                    }
                    self.max_file_size = server.max_file_size;
                    self.synced_profile = server.synced_profile;
                    self.tags_guests = !server.hide_guest_tags;
                    self.team_rules.know_server(&server);
                    self.groups.can_create = server.custom_groups;
                    self.hooks.know_server(&server);
                    self.password_rules = server.password_rules;
                    self.offers_mfa = (server.mfa, server.mfa_required);
                    self.offers_tokens = server.access_tokens;
                    self.notifies_phones = server.push_notifications;
                    self.sends_email = server.email_notifications;
                    self.replies_by_itself = server.automatic_replies;
                    self.takes_flags = server.content_flagging;
                    self.ask_flagging();
                    let me = self.users.get(&self.me.id);
                    self.me.locks = self.locks(me);
                    (self.me.mfa, self.me.has_tokens) = self.sign_in_choices(me);
                    self.me.notify = self.my_notify(&self.me.username);
                    self.edit_limit = server
                        .post_edit_time_limit
                        .and_then(|seconds| i64::try_from(seconds.saturating_mul(1000)).ok());
                    self.most_reactions = match server.emoji_picker {
                        true => server.reaction_limit.unwrap_or(u64::MAX),
                        false => 0,
                    };
                    home = true;
                    rows = true;
                }
                ChangeSet::Presence(statuses) => {
                    for status in statuses.iter() {
                        let presence = match presence::Presence::from_server(&status.status) {
                            presence::Presence::Online => Presence::Online,
                            presence::Presence::Away => Presence::Away,
                            presence::Presence::Dnd => Presence::Busy,
                            presence::Presence::Offline => Presence::Offline,
                            presence::Presence::OutOfOffice => Presence::Out,
                        };
                        self.presence.insert(status.user_id.clone(), presence);
                    }
                    home = true;
                }
                ChangeSet::Closed { team_id, channels } => {
                    self.closed.insert(team_id, channels);
                }
                ChangeSet::Previews(posts) => {
                    for post in posts.iter() {
                        self.previews.insert(post.channel_id.clone(), post.clone());
                    }
                    home = true;
                }
                ChangeSet::PostChanged(post) => {
                    // A team that has it is asked for anew, or what was
                    // changed or deleted would come back with it.
                    self.left
                        .retain(|_, left| kept_posts(left).all(|kept| kept.id != post.id));
                    if let Some(posts) = patched(&self.mentions.posts, &post) {
                        self.mentions.posts = posts;
                        activity = true;
                    }
                    if let Some(posts) = patched(&self.found.posts, &post) {
                        self.found.posts = posts;
                        found = true;
                    }
                    if let Some(listed) = &mut self.saved_posts
                        && let Some(posts) = patched(listed, &post)
                    {
                        *listed = posts.into();
                        saved_list = true;
                    }
                    if let Some((_, listed)) = &mut self.pinned_posts
                        && let Some(mut posts) = patched(listed, &post)
                    {
                        posts.retain(|post| post.is_pinned);
                        *listed = posts.into();
                        pinned_list = true;
                    }
                    if let Some(preview) = self.previews.get_mut(&post.channel_id)
                        && preview.id == post.id
                    {
                        if post.delete_at == 0 {
                            *preview = (*post).clone();
                        } else {
                            self.previews.remove(&post.channel_id);
                            // Brings the one before it.
                            self.sync.send(Command::ShowCache);
                        }
                        home = true;
                    }
                }
                ChangeSet::Draft {
                    channel_id,
                    root_id,
                    draft,
                    ..
                } => {
                    match draft {
                        Some(draft) => self.drafts.insert((channel_id, root_id), draft),
                        None => self.drafts.remove(&(channel_id, root_id)),
                    };
                    drafts = true;
                }
                ChangeSet::Scheduled(posts) => {
                    self.scheduled = posts;
                    scheduled = true;
                }
                ChangeSet::Failed(error) if error.action() == Some("schedule message") => {
                    let message = failure(&error, self.demo);
                    events.push(CoreEvent::NotScheduled { message });
                }
                ChangeSet::Stats(stats) => {
                    let before = self
                        .members
                        .insert(stats.channel_id.clone(), stats.member_count);
                    if before != Some(stats.member_count) {
                        // Someone came or left.
                        self.member_names.remove(&stats.channel_id);
                    }
                    home = true;
                    self.pinned
                        .insert(stats.channel_id.clone(), stats.pinnedpost_count);
                    about.insert(stats.channel_id.clone());
                    if self
                        .joining
                        .as_ref()
                        .is_some_and(|joining| joining.channel_id == stats.channel_id)
                    {
                        let channel_id = stats.channel_id.clone();
                        self.sync.send(Request::ChannelMembers { channel_id });
                    }
                }
                ChangeSet::PinCount { channel_id, delta } => {
                    if let Some(pinned) = self.pinned.get_mut(&channel_id) {
                        *pinned = (*pinned + delta).max(0);
                    }
                    about.insert(channel_id);
                }
                ChangeSet::People { team_id, users } => {
                    if let Some(channel_id) = self.demo_members.take() {
                        let rows = self.people(&users, true);
                        events.push(CoreEvent::Addable {
                            channel_id: channel_id.clone(),
                            rows: Vec::new(),
                        });
                        events.push(CoreEvent::Members { channel_id, rows });
                    } else if team_id == self.team {
                        // Some servers only let people of one team write to
                        // each other.
                        for user in users.iter() {
                            self.users
                                .entry(user.id.clone())
                                .or_insert_with(|| user.clone());
                        }
                        let rows = self.people(&users, false);
                        self.everyone = users.to_vec();
                        // Typed before the list was there.
                        self.look_for_people();
                        events.push(CoreEvent::People { rows });
                    }
                }
                ChangeSet::Suggested {
                    channel_id: None,
                    users,
                    ..
                } => {
                    let known: HashSet<_> = self.everyone.iter().map(|user| &user.id).collect();
                    let new: Vec<_> = users
                        .iter()
                        .filter(|user| !known.contains(&user.id))
                        .cloned()
                        .collect();
                    if !new.is_empty() {
                        for user in &new {
                            self.users
                                .entry(user.id.clone())
                                .or_insert_with(|| user.clone());
                        }
                        self.everyone.extend(new);
                        let everyone = std::mem::take(&mut self.everyone);
                        let rows = self.people(&everyone, false);
                        self.everyone = everyone;
                        events.push(CoreEvent::People { rows });
                    }
                }
                ChangeSet::ChannelMembers {
                    channel_id,
                    users,
                    admins,
                } => {
                    self.joining.take_if(|joining| {
                        let here = |id: &String| users.iter().any(|user| user.id == *id);
                        joining.channel_id == channel_id
                            && joining
                                .user_ids
                                .iter()
                                .all(|id| here(id) == joining.present)
                    });
                    let here = users.iter().filter(|user| user.delete_at == 0);
                    let names = here.map(|user| user.username.clone()).collect();
                    self.member_names.insert(channel_id.clone(), Some(names));
                    let rows = self.with_admins(&users, &admins);
                    events.push(CoreEvent::Members { channel_id, rows });
                }
                ChangeSet::TeamPeople {
                    team_id: channel_id,
                    users,
                    admins,
                } => {
                    let rows = self.with_admins(&users, &admins);
                    events.push(CoreEvent::Members { channel_id, rows });
                }
                ChangeSet::JoinableTeams(teams) => events.push(CoreEvent::JoinableTeams {
                    rows: teams::joinable(&teams),
                }),
                ChangeSet::TeamSettings(team) => events.push(CoreEvent::TeamAbout {
                    about: self.team_about(&team),
                }),
                ChangeSet::TeamJoined { team_id } => {
                    // The user has a role in it now.
                    self.sync.send(Request::TeamRoles);
                    events.push(CoreEvent::TeamJoined { team_id });
                }
                ChangeSet::TeamNonMembers {
                    team_id,
                    invite_id,
                    users,
                } => events.push(self.invitable(team_id, &invite_id, &users)),
                ChangeSet::Invites { team_id, outcomes } => {
                    self.sync.send(Request::TeamPeople { team_id });
                    events.push(self.invited(&outcomes));
                }
                ChangeSet::NonMembers { channel_id, users } => {
                    let rows = self.people(&users, false);
                    events.push(CoreEvent::Addable { channel_id, rows });
                }
                ChangeSet::Directory {
                    team_id,
                    channels,
                    members,
                } if team_id == self.team => {
                    self.know_archived(&channels);
                    let rows = self.directory(&channels, &members);
                    events.push(CoreEvent::Directory { rows });
                    let open = channels
                        .iter()
                        .filter(|channel| channel.kind == "O" && channel.delete_at == 0)
                        .map(|channel| (channel.display_name.clone(), channel.name.clone()));
                    self.other_channels.insert(team_id, Some(open.collect()));
                    events.extend(self.found_channels());
                }
                ChangeSet::ChannelReady { channel_id, people } => {
                    self.ready.push((channel_id, people));
                }
                ChangeSet::SearchFailed { id, error } => {
                    found |= self.found.fail(id, failure(&error, self.demo))
                }
                ChangeSet::Search {
                    id,
                    posts,
                    more,
                    files,
                    archived,
                    by,
                    ..
                } if self.found.awaits(id) => {
                    self.know_archived(&archived);
                    self.found.take(by, &posts, files, more);
                    found = true;
                }
                ChangeSet::Channel { channel, member } => {
                    let id = channel.id.clone();
                    if channel.delete_at == 0 && self.archived.remove(&id).is_some() {
                        // Browse has it among the archived ones.
                        self.sync.send(Command::Browse {
                            team_id: self.team.clone(),
                        });
                    }
                    self.open.insert(id.clone(), (channel, member));
                    self.ask_roles();
                    about.insert(id);
                }
                ChangeSet::TeamMembers(members) => {
                    self.roles.know_teams(&members);
                    self.ask_roles();
                    home = true;
                    about.extend(self.open.keys().cloned());
                    rows = true;
                }
                ChangeSet::Roles(roles) => {
                    self.roles.know(&roles);
                    home = true;
                    about.extend(self.open.keys().cloned());
                    rows = true;
                }
                ChangeSet::Bookmarks {
                    channel_id,
                    bookmarks,
                } => {
                    // The app shows a move at once. One that the server refused is
                    // undone by the same list again.
                    self.sent.retain(|(_, of), _| *of != channel_id);
                    self.bookmarks.insert(channel_id.clone(), bookmarks);
                    about.insert(channel_id);
                }
                ChangeSet::ContentFlagging { team_id, config } => {
                    let before = self.flagging.remove(&team_id);
                    rows |= before != config;
                    if let Some(config) = config {
                        self.flagging.insert(team_id, config);
                    }
                }
                ChangeSet::ChannelFiles { channel_id, files } => {
                    self.channel_files = Some((channel_id, files));
                    files_list = true;
                }
                ChangeSet::Listing {
                    listing: Listing::Pinned { channel_id },
                    posts,
                } => {
                    self.pinned.insert(channel_id.clone(), posts.len() as i64);
                    about.insert(channel_id.clone());
                    self.pinned_posts = Some((channel_id, posts));
                    pinned_list = true;
                }
                ChangeSet::Listing {
                    listing: Listing::EditHistory { post_id },
                    posts,
                } => events.push(CoreEvent::Versions {
                    post_id,
                    // One that says the same, as when only the preview of a
                    // link was taken off, is no other version to read.
                    rows: posts
                        .chunk_by(|newer, older| newer.message == older.message)
                        .map(|same| &same[0])
                        .map(|post| Version {
                            at: post.edit_at.max(post.create_at),
                            blocks: self.blocks_in(post, &post.message),
                            source: post.message.clone(),
                        })
                        .collect(),
                }),
                ChangeSet::Listing {
                    listing: Listing::Saved,
                    posts,
                } => {
                    self.saved_posts = Some(posts);
                    saved_list = true;
                }
                ChangeSet::LinkResolved { query, answer } => {
                    if let Some(link) = self.followed_link.take_if(|link| link.query == query) {
                        let place = self.link_place(&link, answer);
                        let url = link.url;
                        events.push(CoreEvent::Linked { url, place });
                    }
                }
                ChangeSet::Failed(error) if error.action() == Some("open link") => {
                    if let Some(FollowedLink { url, .. }) = self.followed_link.take() {
                        let reason = failure(&error, self.demo);
                        let place = LinkPlace::Nowhere { reason };
                        events.push(CoreEvent::Linked { url, place });
                    }
                }
                ChangeSet::DateJump {
                    channel_id,
                    post_id,
                    ..
                } => events.push(CoreEvent::DateFound {
                    channel_id,
                    post_id,
                }),
                ChangeSet::Sent {
                    pending_post_id, ..
                } => {
                    if let Some(post_id) = self.moving.remove(&pending_post_id) {
                        self.sync.send(Command::DeletePost { post_id });
                        events.push(CoreEvent::Moved);
                    }
                }
                ChangeSet::CommonTeams {
                    channel_id,
                    team_ids,
                } => events.push(CoreEvent::CommonTeams {
                    channel_id,
                    teams: self
                        .teams
                        .iter()
                        .filter(|team| team_ids.contains(&team.id))
                        .map(|team| (team.id.clone(), team.name.clone()))
                        .collect(),
                }),
                ChangeSet::ProfileAttributes {
                    user_id,
                    attributes,
                } => events.push(CoreEvent::Details {
                    user_id,
                    rows: attributes.iter().map(details::detail).collect(),
                }),
                ChangeSet::OwnProfileAttributes { fields, values } => {
                    let rows = details::own_details(&fields, &values);
                    events.push(CoreEvent::OwnDetails { rows });
                }
                ChangeSet::FileLink { file_id, link } => {
                    events.push(CoreEvent::PublicLink { file_id, link });
                }
                ChangeSet::Terms(terms) => events.push(CoreEvent::Terms {
                    id: terms
                        .as_ref()
                        .map(|terms| terms.id.clone())
                        .unwrap_or_default(),
                    blocks: terms.map_or_else(Vec::new, |terms| self.blocks("", &terms.text)),
                    site: self.site.clone(),
                }),
                ChangeSet::CollapsedThreads(on) => {
                    self.display.threads = Some(on);
                    display = true;
                }
                ChangeSet::ReplyRoots { channel_id, .. } | ChangeSet::Posts { channel_id, .. }
                    if !self.opened.contains(&channel_id) => {}
                ChangeSet::History { channel_id, .. } if !self.opened.contains(&channel_id) => {}
                ChangeSet::Thread { root_id, .. } if !self.opened.contains(&root_id) => {}
                ChangeSet::ReplyRoots { channel_id, roots } => {
                    self.reply_roots.insert(channel_id, roots);
                }
                ChangeSet::Gifs {
                    query,
                    offset,
                    page,
                } => events.push(CoreEvent::Gifs {
                    query,
                    offset,
                    failed: page.is_none(),
                    next: page.as_ref().and_then(|page| page.next),
                    rows: page.map_or_else(Vec::new, |page| page.gifs.iter().map(gif).collect()),
                }),
                ChangeSet::RemoteImage { url, bytes, .. } => events.push(CoreEvent::Image {
                    file_id: url,
                    bytes: Some(bytes.to_vec()),
                }),
                ChangeSet::RemoteImageMissing { url: file_id }
                | ChangeSet::ImageMissing { file_id, .. } => events.push(CoreEvent::Image {
                    file_id,
                    bytes: None,
                }),
                ChangeSet::InThread {
                    post_id, root_id, ..
                } => events.push(CoreEvent::InThread { post_id, root_id }),
                ChangeSet::Sessions(sessions) => events.push(CoreEvent::Devices {
                    rows: sessions.iter().map(device).collect(),
                }),
                ChangeSet::PasswordChanged => events.push(CoreEvent::PasswordChanged),
                ChangeSet::Deactivated => events.push(CoreEvent::Deactivated),
                ChangeSet::MfaSecret(made) => events.push(CoreEvent::MfaKey {
                    link: authenticator_link(&self.me, &made.secret),
                    key: made.secret.clone(),
                }),
                ChangeSet::Mfa(on) => events.push(CoreEvent::MfaChanged { on }),
                ChangeSet::AuthorizedApps(apps) => events.push(CoreEvent::Apps {
                    rows: apps
                        .iter()
                        .map(|app| AuthorizedApp {
                            id: app.id.clone(),
                            name: app.name.clone(),
                            description: app.description.clone(),
                            homepage: is_web_page(&app.homepage).then(|| app.homepage.clone()),
                        })
                        .collect(),
                }),
                ChangeSet::AccessTokens { created, tokens } => events.push(CoreEvent::Tokens {
                    rows: tokens
                        .iter()
                        .map(|token| AccessToken {
                            id: token.id.clone(),
                            description: token.description.clone(),
                            active: token.is_active,
                        })
                        .collect(),
                    created: created.map(|made| made.token.clone()),
                }),
                ChangeSet::History {
                    channel_id,
                    at_start,
                    at_end,
                    failed,
                } => {
                    let begun = if at_start {
                        self.begun.insert(channel_id.clone())
                    } else {
                        self.begun.remove(&channel_id)
                    };
                    let moved = if at_end {
                        self.away.remove(&channel_id)
                    } else {
                        self.away.insert(channel_id.clone())
                    };
                    if failed {
                        events.push(CoreEvent::NotShown {
                            channel_id: channel_id.clone(),
                        });
                    }
                    if moved || begun {
                        channels.insert(channel_id);
                    }
                }
                ChangeSet::Failed(error) if error.action() == Some("load saved messages") => {
                    // What was listed before stays.
                    self.saved_posts.get_or_insert_default();
                    saved_list = true;
                    events.push(CoreEvent::Failed {
                        message: failure(&error, self.demo),
                    });
                }
                ChangeSet::Failed(error) if error.action() == Some("load draft files") => {
                    // The rows of the next connection ask again.
                    self.files_asked.clear();
                }
                ChangeSet::Ephemeral(post) => {
                    if take_ephemeral(&mut self.interactive.private, &post) {
                        channels.insert(post.channel_id.clone());
                        threads.insert(post.root_id.clone());
                    }
                }
                ChangeSet::CommandSuggestions {
                    channel_id,
                    root_id,
                    user_input,
                    suggestions,
                } => {
                    let place = (channel_id, root_id);
                    let Some(commands) = self.commands.get_mut(&place) else {
                        continue;
                    };
                    let (shown, next) = commands.suggested(&user_input, &suggestions);
                    let text = commands.text();
                    if let Some(line) = next {
                        self.ask_commands(&place, line);
                    }
                    if shown {
                        events.push(CoreEvent::Commands {
                            rows: self.command_rows(&place),
                            channel_id: place.0,
                            root_id: place.1,
                            text,
                        });
                    }
                }
                ChangeSet::Suggested {
                    channel_id: Some(channel_id),
                    term,
                    users,
                    members,
                } => events.extend(self.found_people(&channel_id, &term, &users, members)),
                ref ran @ ChangeSet::CommandRan {
                    ref channel_id,
                    ref root_id,
                    ref command,
                    ref outcome,
                } => {
                    if let Some(post) = matty_sync::slash::ephemeral(ran)
                        && take_ephemeral(&mut self.interactive.private, &post)
                    {
                        channels.insert(channel_id.clone());
                        threads.insert(root_id.clone());
                    }
                    let place = (channel_id.clone(), root_id.clone());
                    events.extend(self.command_ran(place, command, outcome.clone()));
                }
                // It did not get to the server. Without a connection nobody
                // says from which channel.
                ChangeSet::Failed(error) if error.action() == Some("run command") => {
                    let message = failure(&error, self.demo);
                    let lost = self.commands.iter_mut().filter_map(|(place, commands)| {
                        commands.lost().then(|| CoreEvent::CommandRan {
                            channel_id: place.0.clone(),
                            root_id: place.1.clone(),
                            problem: Some(message.clone()),
                            goto: String::new(),
                        })
                    });
                    events.extend(lost);
                }
                ChangeSet::Failed(error) if error.action() == Some("suggest commands") => {
                    for commands in self.commands.values_mut() {
                        commands.ask_again();
                    }
                }
                ChangeSet::PostActionDone {
                    post_id,
                    action_id,
                    trigger_id,
                } => {
                    let done = self.interactive.settle(Some(&post_id), Some(&action_id));
                    events.extend(done.into_iter().map(action_done));
                    if let Some(form) = self.interactive.passed_on(&trigger_id) {
                        events.extend(self.open_form(&form));
                    }
                }
                ChangeSet::OpenDialog(form) => {
                    if self.interactive.is_for_here(&form) {
                        events.extend(self.open_form(&form));
                    }
                }
                ChangeSet::DialogSubmitted {
                    number,
                    cancelled: false,
                    answer,
                    ..
                } => {
                    let answer = self.interactive.answered(number, answer);
                    events.extend(answer.and_then(|answer| self.form_answered(answer)));
                }
                ChangeSet::AppLookup {
                    number,
                    field,
                    query,
                    options,
                    ..
                } => {
                    if let Some(number) = self.interactive.number_of(number) {
                        events.push(CoreEvent::FormChoices {
                            number,
                            name: field,
                            typed: query,
                            choices: options
                                .into_iter()
                                .map(|option| Choice {
                                    value: option.value,
                                    label: option.label,
                                })
                                .collect(),
                        });
                    }
                }
                ChangeSet::Failed(error) if error.action() == Some("submit dialog") => {
                    let asked = match &error {
                        CommandError::Server { target, .. } => target.parse().ok(),
                        _ => None,
                    };
                    let answer = self.interactive.not_sent(asked, failure(&error, self.demo));
                    events.extend(answer.and_then(|answer| self.form_answered(answer)));
                }
                ChangeSet::Failed(error) if error.action() == Some("run action") => {
                    // Without a connection it does not say which.
                    let post_id = match &error {
                        CommandError::Server { target, .. } => Some(target.as_str()),
                        _ => None,
                    };
                    let done = self.interactive.settle(post_id, None);
                    if !done.is_empty() {
                        let message = failure(&error, self.demo);
                        events.push(CoreEvent::Failed { message });
                    }
                    events.extend(done.into_iter().map(action_done));
                }
                // What the phone has shows before it is connected, and nobody
                // answers then.
                ChangeSet::Failed(error)
                    if matches!(error.action(), Some("load roles" | "load team roles")) =>
                {
                    self.roles.lost();
                }
                ChangeSet::Failed(error) if !self.is_quiet(&error) => {
                    if error.action() == Some("save notification preferences")
                        && let Some(me) = self.users.get(&self.me.id)
                    {
                        self.notify_props.clone_from(&me.notify_props);
                    }
                    // The next "~" asks again.
                    if error.action() == Some("browse channels") {
                        self.other_channels.retain(|_, names| names.is_some());
                    }
                    // Those before the one who was refused are in.
                    if error.action() == Some("add members")
                        && let Some(Joining { channel_id, .. }) = self.joining.take()
                    {
                        self.sync.send(Request::ChannelMembers { channel_id });
                    }
                    events.extend(self.not_changed(&error));
                    if error.action() == Some("deactivate your account") {
                        events.push(CoreEvent::NotDeactivated);
                    }
                    events.push(CoreEvent::Failed {
                        message: failure(&error, self.demo),
                    });
                }
                ChangeSet::Saved(ids) => {
                    self.saved = ids.iter().cloned().collect();
                    saved = true;
                    // Also while the list is still on its way: it may be from
                    // before a message was saved.
                    if self.saved_asked {
                        self.sync.send(Command::LoadListing(Listing::Saved));
                    }
                }
                ChangeSet::Listing {
                    listing:
                        Listing::Mentions {
                            team_id,
                            terms,
                            page,
                        },
                    posts,
                } if team_id == self.team && terms == self.keys.search_terms() => {
                    if page == 0 {
                        self.mentions.refresh(&posts);
                    } else {
                        self.mentions.extend(&posts);
                    }
                    activity = true;
                }
                ChangeSet::Failed(error)
                    if error.action() == Some("load recent mentions") && self.mentions.asked =>
                {
                    self.mentions.asked = false;
                    self.mentions.failed = true;
                    activity = true;
                }
                ChangeSet::ThreadList {
                    team_id,
                    threads,
                    roots,
                    newest,
                    more,
                    failed,
                    ..
                } if team_id == self.team => {
                    self.followed = Followed {
                        threads,
                        roots,
                        newest,
                        more,
                        failed,
                    };
                    activity = true;
                    // What is new in a thread shows under its first message.
                    channels.extend(self.posts.keys().cloned());
                }
                ChangeSet::Posts { channel_id, posts } => {
                    self.posts.insert(channel_id.clone(), posts);
                    channels.insert(channel_id);
                }
                ChangeSet::Outbox { channel_id, sends } => {
                    let failed = sends.iter().filter_map(|send| {
                        Some((send.pending_post_id.clone(), send.last_error.clone()?))
                    });
                    self.failed.insert(channel_id.clone(), failed.collect());
                    let with_files = sends.iter().filter(|send| !send.file_ids.is_empty());
                    let files: HashMap<_, _> = with_files
                        .map(|send| (send.pending_post_id.clone(), send.file_ids.clone()))
                        .collect();
                    self.know_files(files.values().flatten());
                    self.unsent_files.insert(channel_id.clone(), files);
                    let here = |posts: &Arc<[Post]>| {
                        posts.first().is_some_and(|p| p.channel_id == channel_id)
                    };
                    let in_it = self.threads.iter().filter(|(_, posts)| here(posts));
                    threads.extend(in_it.map(|(root_id, _)| root_id.clone()));
                    channels.insert(channel_id);
                }
                ChangeSet::Thread {
                    root_id,
                    posts,
                    older,
                    failed,
                } => {
                    if failed && posts.is_empty() && !self.shown_threads.contains(&root_id) {
                        self.forget_sent(&root_id);
                        // A thread goes by its first message's id here.
                        events.push(CoreEvent::NotLoaded {
                            channel_id: root_id.clone(),
                        });
                    }
                    self.threads.insert(root_id.clone(), posts);
                    if older {
                        self.older_replies.insert(root_id.clone(), failed);
                    } else {
                        self.older_replies.remove(&root_id);
                    }
                    threads.insert(root_id);
                }
                ChangeSet::Picture {
                    picture,
                    id,
                    image: Some((bytes, _)),
                    version,
                } => {
                    let bytes = bytes.to_vec();
                    match picture {
                        Picture::Avatar => {
                            let asked = self.avatars_asked.entry(id.clone()).or_default();
                            // One for an older picture can arrive last.
                            if *asked.get_or_insert(version) == version {
                                events.push(CoreEvent::Avatar { user_id: id, bytes });
                            }
                        }
                        Picture::Emoji => {
                            if let Some(name) = self.custom_emoji.get(&id).cloned() {
                                events.push(CoreEvent::CustomEmoji { name, bytes });
                            }
                        }
                        Picture::TeamIcon => {
                            // One for an older icon can arrive last.
                            if self.team_icons.get(&id) == Some(&version) {
                                events.push(CoreEvent::TeamIcon { team_id: id, bytes });
                            }
                        }
                    }
                }
                // It failed, or nobody could answer yet.
                ChangeSet::Picture {
                    picture,
                    id,
                    image: None,
                    version,
                } => {
                    self.lost_pictures.insert((picture, id), version);
                }
                ChangeSet::Upload { upload_id, state } => events.push(CoreEvent::Upload {
                    state: match state {
                        UploadState::Sending(progress) => Transfer::Moving { progress },
                        UploadState::Done { file_id } => {
                            if let Some(mut info) = self.uploads.remove(&upload_id) {
                                info.id = file_id.clone();
                                self.uploaded.insert(file_id.clone(), info);
                            }
                            Transfer::Done { result: file_id }
                        }
                        UploadState::Failed(error) => self.not_moved(error),
                    },
                    id: upload_id,
                }),
                ChangeSet::FileInfos(files) => {
                    self.uploaded
                        .extend(files.iter().map(|file| (file.id.clone(), file.clone())));
                    drafts = true;
                    channels.extend(self.posts.keys().cloned());
                    threads.extend(self.threads.keys().cloned());
                }
                ChangeSet::Download { file_id, state } => events.push(CoreEvent::Download {
                    file_id,
                    state: match state {
                        DownloadState::Progress { received, total } => Transfer::Moving {
                            progress: total
                                .filter(|total| *total > 0)
                                .map_or(0., |total| received as f32 / total as f32),
                        },
                        DownloadState::Done(path) => Transfer::Done {
                            result: path.to_string_lossy().into_owned(),
                        },
                        DownloadState::Failed(error) => self.not_moved(error),
                    },
                }),
                ChangeSet::Typing {
                    user_id,
                    channel_id,
                    parent_id,
                } if user_id != self.me.id => {
                    self.typing
                        .push((channel_id, parent_id, user_id, Instant::now()));
                }
                ChangeSet::Reacted(reacted) => {
                    let user = self.users.get(&reacted.reaction.user_id);
                    let name =
                        user.map_or_else(|| "Someone".to_owned(), |user| self.names.of(user));
                    let threads = self.me.display.threads;
                    let notice = self.notices.reacted(&reacted, &name, threads);
                    events.extend(notice.map(|notice| CoreEvent::Notice { notice }));
                }
                ChangeSet::Arrived(arrived) => {
                    let notice = self.notices.arrived(&arrived);
                    events.extend(notice.map(|notice| CoreEvent::Notice { notice }));
                    if arrived.mentioned && !self.wrote(&arrived.post) {
                        self.ask_mentions();
                    }
                    let Post {
                        channel_id,
                        root_id,
                        user_id,
                        ..
                    } = arrived.post.clone();
                    self.typing.retain(|(channel, root, user, _)| {
                        (channel, root, user) != (&channel_id, &root_id, &user_id)
                    });
                    events.push(CoreEvent::Typing {
                        channel_id,
                        root_id,
                        user_id,
                        name: String::new(),
                        typing: false,
                    });
                }
                ChangeSet::Image { file_id, bytes, .. } => events.push(CoreEvent::Image {
                    file_id,
                    bytes: Some(bytes.to_vec()),
                }),
                _ => {}
            }
        }
        self.read_seen();
        activity |= self.keep_time();
        self.keep_burns();
        events.extend(self.typing());
        if connection {
            events.push(CoreEvent::Connection {
                online: self.online,
                loaded: self.loaded,
                needs_mfa: self.needs_mfa,
                needs_secret: self.needs_secret,
            });
        }
        if display
            && let Some(now) = self.display.now(self.names.format)
            && now != self.me.display
        {
            self.display.keep(&now);
            if now.emoticons != self.me.display.emoticons {
                self.drawn.take();
            }
            self.me.display = now;
            names = true;
        }
        if names {
            // A name or an emoji can be anywhere.
            home = true;
        }
        if names || saved || rows {
            channels = self.posts.keys().cloned().collect();
            threads = self.threads.keys().cloned().collect();
        }
        if home {
            events.push(self.me());
            events.push(self.home());
        }
        if home || drafts {
            events.push(self.drafts());
        }
        // Names of channels and files change these rows too.
        if scheduled || ((home || drafts) && !self.scheduled.is_empty()) {
            events.push(self.scheduled());
        }
        // Reading a channel or learning a name changes these rows too.
        if home || activity {
            events.push(self.activity());
        }
        if let Some(bytes) = self.demo_picture.take() {
            let user_id = self.me.id.clone();
            events.push(CoreEvent::Avatar { user_id, bytes });
        }
        // The sidebar that has the channel can come after it is ready.
        for (channel_id, people) in std::mem::take(&mut self.ready) {
            if let Some(channel) = self.channel(&channel_id).cloned() {
                let channel = self.channel_row(&channel);
                events.push(CoreEvent::Opened { channel, people });
            } else {
                self.ready.push((channel_id, people));
            }
        }
        let any_found = !self.found.posts.is_empty() || !self.found.files.is_empty();
        if found || (names && any_found) {
            events.push(CoreEvent::Found {
                terms: self.found.terms.clone(),
                rows: self.listed(&self.found.posts.clone()),
                files: self.found_files(&self.found.files.clone()),
                pages: self.found.pages,
                more: self.found.more,
                more_failed: self.found.more_failed,
                problem: self.found.problem.clone(),
                reach: self.found.reach,
            });
        }
        if (saved_list || saved || names)
            && let Some(posts) = self.saved_posts.clone()
        {
            let mut rows = self.listed(&posts);
            // One no longer saved goes before the server says so.
            rows.retain(|row| self.saved.contains(&row.post_id));
            // Those with a day first, the soonest on top.
            rows.sort_by(|a, b| (a.due.is_none(), &a.due).cmp(&(b.due.is_none(), &b.due)));
            events.push(CoreEvent::Saved { rows });
        }
        if (pinned_list || names)
            && let Some((channel_id, posts)) = self.pinned_posts.clone()
        {
            let rows = self.listed(&posts);
            events.push(CoreEvent::Pinned { channel_id, rows });
        }
        if (files_list || names)
            && let Some((channel_id, files)) = self.channel_files.clone()
        {
            events.push(CoreEvent::Files {
                channel_id,
                rows: self.found_files(&files),
            });
        }
        for channel_id in about {
            if let Some(about) = self.about(&channel_id) {
                events.push(CoreEvent::About { channel_id, about });
            }
        }
        for id in channels {
            // Until the server has answered, none can mean not loaded yet.
            let known =
                |posts: &Arc<[Post]>| self.demo || !posts.is_empty() || self.answered.contains(&id);
            if let Some(posts) = self.posts.get(&id).filter(|posts| known(posts)).cloned() {
                let read_until = self.read_until.get(&id).copied().unwrap_or(ALL_READ);
                // Replies are only here without collapsed reply threads. The
                // app opens their thread, so it learns first which that is.
                for reply in posts.iter().filter(|post| !post.root_id.is_empty()) {
                    if self.replies_told.insert(reply.id.clone()) {
                        events.push(CoreEvent::InThread {
                            post_id: reply.id.clone(),
                            root_id: reply.root_id.clone(),
                        });
                    }
                }
                let at_end = !self.away.contains(&id);
                // What is answered in a thread shows here too, or a press here
                // would seem to do nothing.
                let private: &[Post] = if at_end {
                    &self.interactive.private
                } else {
                    &[]
                };
                let with_private = with_ephemeral(Some(&posts), private, &id);
                let posts = with_private.as_deref().unwrap_or(&posts);
                let Display { joins, threads, .. } = self.me.display;
                let shown: Vec<&Post> = posts
                    .iter()
                    .filter(|post| !threads || post.root_id.is_empty() || is_ephemeral(post))
                    .filter(|post| joins || !matty_model::joins::is_others(post, &self.me.id))
                    .collect();
                self.fill(&id, posts, &shown);
                let mut rows = self.rows(shown.iter().copied(), read_until);
                if !threads {
                    self.name_threads(&id, &shown, &mut rows);
                }
                let at_start = self.begun.contains(&id);
                let changes = self.changes(&id, rows, (at_end, at_start));
                events.extend(changes.map(|posts| CoreEvent::Channel {
                    id,
                    posts,
                    at_end,
                    at_start,
                }));
            }
        }
        for root_id in threads {
            if let Some(posts) = self.threads.get(&root_id).cloned() {
                // One that was never loaded has none either.
                if !posts.is_empty() {
                    self.shown_threads.insert(root_id.clone());
                } else if !self.shown_threads.contains(&root_id) {
                    continue;
                }
                let posts = with_thread_ephemeral(&posts, &self.interactive.private);
                let rows = self.rows(posts.iter(), ALL_READ);
                let older = self.older_replies.contains_key(&root_id);
                let older_failed = self.older_replies.get(&root_id) == Some(&true);
                let changes = self.changes(&root_id, rows, (older, older_failed));
                events.extend(changes.map(|posts| CoreEvent::Thread {
                    root_id,
                    posts,
                    older,
                    older_failed,
                }));
            }
        }
        self.forget_drawn();
        events.retain(|event| self.is_news(event));
        events
    }

    /// Whether the app does not have exactly this already. Drawing a list again
    /// costs a phone a frame, whatever changed in it.
    fn is_news(&mut self, event: &CoreEvent) -> bool {
        let of = match event {
            CoreEvent::Me { .. }
            | CoreEvent::Home { .. }
            | CoreEvent::Connection { .. }
            | CoreEvent::Drafts { .. }
            | CoreEvent::Activity { .. } => "",
            CoreEvent::About { channel_id, .. } => channel_id,
            _ => return true,
        };
        let key = (discriminant(event), of.to_owned());
        if self.sent.get(&key) == Some(event) {
            return false;
        }
        self.sent.insert(key, event.clone());
        true
    }

    /// The app dropped the list it had of this channel or thread, or is told that
    /// it did not load, which the next list takes back also when it is as before.
    fn forget_sent(&mut self, id: &str) {
        self.sent.retain(|(_, of), _| of != id);
        self.sent_posts.remove(id);
    }

    /// What is new in the messages of the channel or thread `id`, now that they
    /// are `rows`, or `None` when the app has exactly these. `about` is what
    /// else is said with them.
    fn changes(
        &mut self,
        id: &str,
        rows: Vec<PostRow>,
        about: (bool, bool),
    ) -> Option<PostChanges> {
        let (base, before) = match self.sent_posts.get(id) {
            Some(sent) if sent.rows == rows && sent.about == about => return None,
            Some(sent) => (sent.number, &sent.rows[..]),
            None => (0, &[][..]),
        };
        let places: HashMap<&str, usize> = before
            .iter()
            .enumerate()
            .map(|(at, row)| (row.id.as_str(), at))
            .collect();
        let mut fresh = Vec::new();
        let from = rows
            .iter()
            .map(|row| match places.get(row.id.as_str()) {
                Some(&at) if before[at] == *row => at as i32,
                _ => {
                    fresh.push(row.clone());
                    -1
                }
            })
            .collect();
        self.lists_sent += 1;
        let number = self.lists_sent;
        let sent = SentPosts {
            number,
            rows,
            about,
        };
        self.sent_posts.insert(id.to_owned(), sent);
        Some(PostChanges {
            number,
            base,
            from,
            rows: fresh,
        })
    }

    /// Asks for older messages when hiding who joined leaves too few to fill
    /// the screen, or when all that the last page brought is hidden: the
    /// app asks again only for what is above another message.
    fn fill(&mut self, id: &str, posts: &[Post], shown: &[&Post]) {
        const ENOUGH: usize = 20;
        // Not all of a channel that is only people joining.
        const MOST_PAGES: u8 = 5;
        let Some(first) = posts.first().map(|post| post.id.clone()) else {
            return;
        };
        let all = self.me.display.joins || shown.len() == posts.len();
        if all || self.begun.contains(id) {
            return;
        }
        let top = shown.first().map(|post| post.id.clone());
        let before = self.filled.get(id);
        if before.is_some_and(|before| before.first == first) {
            return;
        }
        let more = shown.len() < ENOUGH || before.is_some_and(|before| before.top == top);
        let pages = before.map_or(0, |before| before.pages);
        let pages = if !more {
            0
        } else if pages < MOST_PAGES {
            self.sync.send(Command::LoadOlder {
                channel_id: id.to_owned(),
            });
            pages + 1
        } else {
            pages
        };
        let filled = Reach { first, top, pages };
        self.filled.insert(id.to_owned(), filled);
    }

    /// Says what each reply among a channel's messages answers, unless the one
    /// above it is in the same thread, as the desktop app does.
    fn name_threads(&self, channel_id: &str, posts: &[&Post], rows: &mut [PostRow]) {
        let roots = self.reply_roots.get(channel_id);
        let roots = roots.into_iter().flat_map(|roots| roots.iter());
        let known: HashMap<&str, &Post> = posts
            .iter()
            .copied()
            .chain(roots)
            .map(|post| (post.id.as_str(), post))
            .collect();
        let mut above = String::new();
        for row in rows {
            let thread = match row.root_id.as_str() {
                "" => row.id.clone(),
                root => root.to_owned(),
            };
            let root = known.get(thread.as_str());
            if let Some(root) = root.filter(|_| !row.root_id.is_empty() && thread != above) {
                row.reply_to = Some(ReplyTo {
                    author: self.author(root),
                    bot: self.is_bot(root),
                    text: text::one_line(self.blocks(&root.id, self.words(root)))
                        .iter()
                        .map(|span| span.text.as_str())
                        .collect(),
                });
                row.continues = false;
            }
            above = thread;
        }
    }

    /// Shows a form in place of the one on screen.
    fn open_form(&mut self, form: &OpenDialogRequest) -> Option<CoreEvent> {
        if let Some(command) = self.interactive.open(form.clone()) {
            self.sync.send(command);
        }
        self.form()
    }

    fn form(&self) -> Option<CoreEvent> {
        let form = self.interactive.form(|text| self.blocks("form", text))?;
        Some(CoreEvent::Form { form })
    }

    fn form_answered(&self, answer: Answer) -> Option<CoreEvent> {
        let (number, done, problems) = match answer {
            Answer::Done { number } => (number, true, Vec::new()),
            Answer::Problems { number, problems } => (number, false, problems),
            Answer::Next => return self.form(),
        };
        Some(CoreEvent::FormAnswered {
            number,
            done,
            problems,
        })
    }

    /// Drops the texts of messages that are gone, once there are many.
    fn forget_drawn(&mut self) {
        if self.drawn.get_mut().len() <= self.drawn_room {
            return;
        }
        let mut drawn = self.drawn.take();
        let held: HashSet<&str> = self.held().map(|post| post.id.as_str()).collect();
        drawn.retain(|id, _| held.contains(id.as_str()));
        self.drawn_room = 2 * drawn.len() + 256;
        self.drawn.replace(drawn);
    }

    /// Every message that something here can show.
    fn held(&self) -> impl Iterator<Item = &Post> {
        let found = [&self.found.posts[..], &self.mentions.posts];
        let followed = [&self.followed.roots[..], &self.followed.newest];
        let listed = self
            .saved_posts
            .iter()
            .chain(self.pinned_posts.iter().map(|(_, posts)| posts));
        (self.posts.values().chain(self.threads.values()))
            .chain(listed)
            .map(|posts| &posts[..])
            .chain(found)
            .chain(followed)
            .flatten()
            .chain(self.left.values().flat_map(kept_posts))
            .chain(self.previews.values())
    }

    /// Drops the burn-on-read messages whose time ran out from the phone, and
    /// waits for the next one, also when no screen shows it.
    fn keep_burns(&mut self) {
        let now = jiff::Timestamp::now().as_millisecond();
        let mut over = HashSet::new();
        let mut next = None;
        for post in self.held() {
            let Some(Burn::Revealed { expire_at }) = self.burn(post) else {
                continue;
            };
            if expire_at > now {
                next = Some(next.map_or(expire_at, |next: i64| next.min(expire_at)));
            } else if !self.burned.contains(&post.id) {
                over.insert(post.id.clone());
            }
        }
        for post_id in over {
            self.burned.insert(post_id.clone());
            self.sync.send(Request::ForgetPost { post_id });
        }
        let before = std::mem::replace(&mut self.next_burn, next);
        if let Some(next) = next.filter(|_| next != before) {
            let wait = Duration::from_millis((next - now) as u64);
            // As in `keep_time`, the phone can stop this for a while.
            std::thread::spawn(move || {
                std::thread::sleep(wait);
                with_session(|session| session.send(Command::ShowCache));
            });
        }
    }

    fn not_moved(&self, error: String) -> Transfer {
        let reason = match error.as_str() {
            _ if self.demo => "The demo has no server to keep files on.".to_owned(),
            "not connected" => "You need to be connected to do that.".to_owned(),
            _ => error,
        };
        Transfer::Failed { reason }
    }

    fn ask_avatar(&mut self, user_id: &str) {
        let version = self.users.get(user_id).map(|user| user.last_picture_update);
        let asked = self.avatars_asked.get(user_id);
        if asked.is_none_or(|asked| version.is_some() && *asked != version) {
            self.avatars_asked.insert(user_id.to_owned(), version);
            self.sync.send(Command::LoadPicture {
                picture: Picture::Avatar,
                id: user_id.to_owned(),
                version,
            });
        }
    }

    /// What of the user's profile their sign-in service keeps to itself.
    /// Whether signing in asks for a code, and whether the user may make
    /// personal access tokens.
    fn sign_in_choices(&self, me: Option<&User>) -> (Mfa, bool) {
        let Some(me) = me else {
            return Default::default();
        };
        let (offered, required) = self.offers_mfa;
        // Other sign-in services have their own.
        let mfa = if !offered || !(me.signs_in_with_password() || me.auth_service == "ldap") {
            Mfa::Unavailable
        } else if !me.mfa_active {
            Mfa::Off
        } else if required {
            Mfa::Required
        } else {
            Mfa::On
        };
        // Mattermost grants making tokens with a role an admin gives.
        let mut roles = me.roles.split_whitespace();
        let may = roles.any(|role| matches!(role, "system_admin" | "system_user_access_token"));
        (mfa, self.offers_tokens && may)
    }

    fn locks(&self, me: Option<&User>) -> ProfileLocks {
        let service = me.map_or("", |me| me.auth_service.as_str());
        let locks = self.synced_profile.locks(service);
        ProfileLocks {
            name: locks.name,
            nickname: locks.nickname,
            position: locks.position,
            username: locks.username,
            // As the desktop has it: whoever keeps the password keeps this too.
            email: !service.is_empty() && service != "email",
            picture: locks.picture,
        }
    }

    fn me(&mut self) -> CoreEvent {
        let me = self.me.id.clone();
        self.ask_avatar(&me);
        CoreEvent::Me {
            me: Box::new(Me {
                presence: self.presence(&me),
                ..self.me.clone()
            }),
            rights: self.team_rights(),
        }
    }

    fn home(&mut self) -> CoreEvent {
        let listed = self.listed_sections();
        let mut direct: Vec<&SidebarChannel> = listed
            .iter()
            .flat_map(|section| &section.channels)
            .filter(|channel| matches!(channel.kind.as_str(), "D" | "G"))
            .collect();
        direct.sort_by_key(|channel| std::cmp::Reverse(channel.active_at));
        let messages = direct.iter().map(|c| self.channel_row(c)).collect();
        let mut sections = self.drawn_sections(&listed);
        if self.me.display.group_unreads {
            display::group_unreads(&mut sections);
        }
        self.keep_times(&mut sections);
        CoreEvent::Home {
            teams: self.teams.clone(),
            team_id: self.team.clone(),
            sections,
            messages,
        }
    }

    fn activity(&mut self) -> CoreEvent {
        let mut rows = Vec::new();
        let mut mentions = 0;
        let mut mentioned = HashSet::new();
        // Without threads, replies are read in their channels.
        let threads = self.me.display.threads;
        let followed = if threads {
            self.followed.threads.clone()
        } else {
            Arc::default()
        };
        // Lent out for the loop, which reads the rest of the workspace.
        let posts = std::mem::take(&mut self.mentions.posts);
        for post in &posts {
            if self.wrote(post) || post.delete_at != 0 {
                continue;
            }
            let thread = followed.iter().find(|thread| thread.id == post.root_id);
            let Some(channel) = self.channel(&post.channel_id).cloned() else {
                continue;
            };
            let read_until = thread.map_or(channel.last_viewed_at, |t| t.last_viewed_at);
            let unread = post.create_at > read_until;
            let done = self.choices.mention_done(&post.id);
            let away = self.choices.away_until(Aside::Mention, &post.id);
            let away = away.filter(|_| !done);
            mentions += i32::from(unread && !done && away.is_none());
            // The thread of one that is done is still listed.
            if !done {
                mentioned.insert(post.id.clone());
            }
            let channel = self.channel_row(&channel);
            let mut row = self.activity_row(ActivityKind::Mention, post, channel, unread);
            row.snoozed_until = away;
            row.done = done;
            if let Some(thread) = thread {
                row.replies = thread.reply_count as i32;
                row.new_replies = thread.unread_replies as i32;
            }
            rows.push(row);
        }
        self.mentions.posts = posts;
        let find = |posts: &Arc<[Post]>, is: &dyn Fn(&Post) -> bool| {
            posts.iter().find(|post| is(post)).cloned()
        };
        for thread in followed.iter() {
            let Some(channel) = self.channel(&thread.channel_id).cloned() else {
                continue;
            };
            let root = find(&self.followed.roots, &|post| post.id == thread.id);
            let newest = find(&self.followed.newest, &|post| {
                post.root_id == thread.id && post.create_at >= thread.last_reply_at
            });
            let started = root.as_ref().is_some_and(|r| r.user_id == self.me.id);
            let (kind, post) = match (newest, root) {
                (Some(reply), _) if started => (ActivityKind::ReplyToMe, reply),
                (Some(reply), _) => (ActivityKind::Reply, reply),
                (None, Some(root)) => (ActivityKind::Thread, root),
                (None, None) => continue,
            };
            // A reply that mentions the user is listed once, as a mention.
            if mentioned.contains(&post.id) {
                continue;
            }
            let channel = self.channel_row(&channel);
            let mut row = self.activity_row(kind, &post, channel, thread.unread_replies > 0);
            row.root_id = thread.id.clone();
            row.in_thread = true;
            row.replies = thread.reply_count as i32;
            row.new_replies = thread.unread_replies as i32;
            row.done = false;
            row.at = thread.last_reply_at;
            row.snoozed_until = self.choices.away_until(Aside::Thread, &thread.id);
            row.pinned_at = self.choices.pinned_at(&thread.id);
            rows.push(row);
        }
        rows.sort_by_key(|row| std::cmp::Reverse(row.at));
        // Without channels there are no rows yet, and the end of an empty list
        // would ask for older ones at once.
        let listed = self.channels().next().is_some();
        let mentions_from = self.mentions.from().filter(|_| listed);
        let older = listed && threads && self.followed.more;
        let threads_from = followed
            .last()
            .filter(|_| older)
            .map(|thread| thread.last_reply_at);
        CoreEvent::Activity {
            rows,
            mentions,
            mentions_from,
            mentions_failed: self.mentions.failed,
            all_from: mentions_from.max(threads_from),
            threads: followed.iter().filter(|t| t.unread_replies > 0).count() as i32,
            older,
            older_failed: self.followed.failed,
        }
    }

    fn drafts(&mut self) -> CoreEvent {
        let mut rows = Vec::new();
        for ((channel_id, root_id), draft) in self.drafts.clone() {
            let Some(channel) = self.channel(&channel_id).cloned() else {
                continue;
            };
            if draft.message.trim().is_empty() && draft.file_ids.is_empty() {
                continue;
            }
            rows.push(DraftRow {
                channel: self.channel_row(&channel),
                root_id,
                text: draft.message.clone(),
                files: self.draft_files(&draft.file_ids),
                at: draft.update_at,
            });
        }
        rows.sort_by_key(|row| std::cmp::Reverse(row.at));
        CoreEvent::Drafts { rows }
    }

    fn scheduled(&mut self) -> CoreEvent {
        let mut rows = Vec::new();
        for post in self.scheduled.clone().iter() {
            let channel = self.readable(&post.channel_id);
            // Its channel can still be on its way.
            if channel.is_none() && !self.loaded {
                continue;
            }
            rows.push(ScheduledRow {
                id: post.id.clone(),
                channel_id: post.channel_id.clone(),
                channel,
                root_id: post.root_id.clone(),
                text: post.message.clone(),
                files: self.draft_files(&post.file_ids),
                priority: self.shown_marks(post.metadata.priority.as_ref()),
                at: post.scheduled_at,
                problem: not_posted(&post.error_code).map(str::to_owned),
            });
        }
        CoreEvent::Scheduled { rows }
    }

    /// Asks the server for the files that the phone does not know.
    fn know_files<'a>(&mut self, ids: impl IntoIterator<Item = &'a String>) {
        let unknown: Vec<String> = ids
            .into_iter()
            .filter(|id| !self.uploaded.contains_key(*id))
            .filter(|id| self.files_asked.insert((*id).clone()))
            .cloned()
            .collect();
        if !unknown.is_empty() {
            self.sync.send(Request::FileInfos { file_ids: unknown });
        }
    }

    /// The files of a draft or of what is sent later.
    fn draft_files(&mut self, ids: &[String]) -> Vec<DraftFile> {
        self.know_files(ids);
        let files = ids.iter().map(|id| self.uploaded_file(id));
        files
            .map(|file| DraftFile {
                image: is_picture(&file).then(|| image_tile(&file)),
                id: file.id,
                name: file.name,
            })
            .collect()
    }

    fn know_archived(&mut self, channels: &[Channel]) {
        let archived = channels.iter().filter(|channel| channel.delete_at != 0);
        self.archived
            .extend(archived.map(|channel| (channel.id.clone(), channel.clone())));
    }

    fn directory(
        &mut self,
        channels: &[Channel],
        members: &HashMap<String, i64>,
    ) -> Vec<OpenChannel> {
        let mut rows: Vec<OpenChannel> = channels
            .iter()
            .map(|channel| match self.channel(&channel.id).cloned() {
                Some(joined) => OpenChannel {
                    channel: self.channel_row(&joined),
                    joined: true,
                },
                None => OpenChannel {
                    channel: unjoined(channel),
                    joined: false,
                },
            })
            .collect();
        for row in &mut rows {
            if let Some(count) = members.get(&row.channel.id) {
                row.channel.members = *count as i32;
            }
        }
        rows.sort_by_cached_key(|row| NameOrder::of(&row.channel.name));
        rows
    }

    /// Where a link goes that names `answer`, by the desktop app's rules.
    fn link_place(&mut self, link: &FollowedLink, answer: Option<LinkAnswer>) -> LinkPlace {
        let nowhere = |reason: &str| LinkPlace::Nowhere {
            reason: reason.to_owned(),
        };
        let post_id = link.post_id.clone();
        match answer {
            None => nowhere(match link.query {
                LinkQuery::Post { .. } => {
                    "That message was deleted, or it’s in a channel you can’t see."
                }
                LinkQuery::Channel { .. } => "That channel doesn’t exist, or you can’t see it.",
                LinkQuery::User { .. } => "No one on this server has that username.",
            }),
            Some(LinkAnswer::User(user)) => match self.people(&[(*user).clone()], true).pop() {
                Some(person) => LinkPlace::Person { person },
                None => nowhere("That account is no longer active."),
            },
            // A reply opens in its thread by itself: the channel's posts
            // say it is one (`CoreEvent::InThread`).
            Some(LinkAnswer::Channel(channel) | LinkAnswer::Post { channel, .. }) => {
                let member = self.channel(&channel.id).cloned();
                let on_team =
                    channel.team_id.is_empty() || self.team_names.contains_key(&channel.team_id);
                match links::opening(&channel, member.is_some(), on_team) {
                    Opening::OtherTeam => nowhere("That channel is in a team you’re not on."),
                    Opening::Closed => {
                        nowhere("You can’t open that channel. Ask a member to add you.")
                    }
                    Opening::Open | Opening::Join => match member {
                        Some(member) => LinkPlace::Channel {
                            channel: self.channel_row(&member),
                            post_id,
                        },
                        None => LinkPlace::Join {
                            channel: unjoined(&channel),
                            post_id,
                        },
                    },
                }
            }
        }
    }

    /// Asks the server for who is not in the list, when that stops short.
    fn look_for_people(&self) {
        if self.looked_for.is_empty() || self.everyone.len() < matty_sync::MOST_PEOPLE {
            return;
        }
        self.sync.send(Request::SuggestPeople {
            term: self.looked_for.clone(),
            team_id: self.dms_within_team.then(|| self.team.clone()),
            channel_id: None,
        });
    }

    fn person(&self, user: &User) -> PersonRow {
        PersonRow {
            id: user.id.clone(),
            username: user.username.clone(),
            name: self.names.of(user),
            presence: self.presence(&user.id),
            admin: false,
            full_name: Some(suggest::full_name(user))
                .filter(|full| *full != self.names.of(user))
                .unwrap_or_default(),
            position: user.position.trim().to_owned(),
            status: user.custom_status().as_ref().and_then(status_line),
            clock: clock(user),
            bot: user.is_bot,
            guest: self.tags_guests && has_role(user, "system_guest"),
            server_admin: has_role(user, "system_admin"),
        }
    }

    fn people(&mut self, users: &[User], with_me: bool) -> Vec<PersonRow> {
        let mut rows: Vec<PersonRow> = users
            .iter()
            .filter(|user| user.delete_at == 0 && (with_me || user.id != self.me.id))
            .map(|user| self.person(user))
            .collect();
        // Their pictures are asked for as their rows are drawn (`need_avatar`):
        // a server can have thousands of people, and a screen shows a dozen.
        rows.sort_by_cached_key(|row| NameOrder::of(&row.name));
        rows
    }

    /// The people of a channel or a team. Admins come first, each part by name.
    fn with_admins(&mut self, users: &[User], admins: &[String]) -> Vec<PersonRow> {
        let mut rows = self.people(users, true);
        for row in &mut rows {
            row.admin = admins.contains(&row.id);
        }
        rows.sort_by_key(|row| !row.admin);
        rows
    }

    fn presence(&self, user_id: &str) -> Option<Presence> {
        let made_up = || {
            // The demo has no server to say, so about half of them are.
            let online =
                user_id == self.me.id || user_id.bytes().map(u32::from).sum::<u32>() % 2 == 0;
            self.demo.then_some(if online {
                Presence::Online
            } else {
                Presence::Offline
            })
        };
        self.presence.get(user_id).copied().or_else(made_up)
    }

    /// Tells the server the phone's time zone when it has another one, as
    /// Mattermost's own app does, once each time the account opens.
    fn know_zone(&mut self, user: &User) {
        let first = self.zone_props.is_none();
        self.zone_props = Some(user.timezone.clone());
        if first
            && !self.demo
            && let Some(device) = presence::device_zone()
            && let Some(next) = presence::automatic_zone_update(&user.timezone, &device)
        {
            self.sync.send(zone_request(next.clone()));
            self.zone_props = Some(next);
        }
    }

    fn zone_choice(&self) -> ZoneChoice {
        let props = self.zone_props.as_ref();
        let prop = |name: &str| props.and_then(|props| props.get(name));
        let by_hand = prop("useAutomaticTimezone").is_some_and(|value| value == "false");
        ZoneChoice {
            picked: prop("manualTimezone")
                .filter(|zone| by_hand && !zone.is_empty())
                .cloned(),
            phone: presence::device_zone(),
        }
    }

    /// Takes what the server says about the user.
    fn know_me(&mut self, user: &User) {
        self.email.clone_from(&user.email);
        if self.roles.know_own(&user.roles) {
            self.ask_roles();
        }
        let (mfa, has_tokens) = self.sign_in_choices(Some(user));
        // Only the user's whole profile says what notifies them.
        if !user.notify_props.is_empty() {
            self.notify_props = user.notify_props.clone();
            self.know_zone(user);
        }
        self.me = Me {
            id: user.id.clone(),
            username: user.username.clone(),
            name: own_name(user),
            profile: Profile {
                first_name: user.first_name.clone(),
                last_name: user.last_name.clone(),
                nickname: user.nickname.clone(),
                position: user.position.clone(),
                username: user.username.clone(),
                email: user.email.clone(),
            },
            locks: self.locks(Some(user)),
            sign_in: service_name(&user.auth_service),
            mfa,
            has_tokens,
            notify: self.my_notify(&user.username),
            zone: self.zone_choice(),
            display: self.me.display.clone(),
            server_version: self.me.server_version.clone(),
            server_pages: self.me.server_pages.clone(),
            has_picture: user.last_picture_update > 0,
            presence: None,
            status: user.custom_status().as_ref().and_then(status_line),
            recent_statuses: self.me.recent_statuses.clone(),
            verifies_email: self.me.verifies_email,
            has_statuses: self.me.has_statuses,
            has_public_links: self.me.has_public_links,
            has_details: self.me.has_details,
            can_deactivate: self.me.can_deactivate,
            has_apps: self.me.has_apps,
            can_schedule: self.me.can_schedule,
            can_prioritize: self.me.can_prioritize,
            can_ask_ack: self.me.can_ask_ack,
            longest_message: self.me.longest_message,
            takes_files: self.me.takes_files,
            has_gifs: self.me.has_gifs,
            has_own_emoji: self.me.has_own_emoji,
            announcement: self.me.announcement.clone(),
            rules: self.me.rules,
            server: self.me.server.clone(),
            site: self.me.site.clone(),
        };
        if !user.notify_props.is_empty() {
            self.know_keys(MentionKeys {
                groups: self.keys.groups.clone(),
                ..MentionKeys::from_props(&user.username, &user.first_name, &user.notify_props)
            });
        }
    }

    /// `message` as the app draws it, with only the names of its pictures. `id`
    /// is of what it is in.
    fn blocks(&self, id: &str, message: &str) -> Vec<RichBlock> {
        self.read(id, message, None)
    }

    /// The same for `message` in `post`, with its pictures.
    fn blocks_in(&self, post: &Post, message: &str) -> Vec<RichBlock> {
        self.read(&post.id, message, Some(post))
    }

    fn read(&self, id: &str, message: &str, post: Option<&Post>) -> Vec<RichBlock> {
        // All that reading a message takes from it besides its text.
        let images = post.map(|post| &post.metadata.images);
        let channels = post.and_then(|post| post.props.get("channel_mentions"));
        let words = post.and_then(|post| self.channel_words.get(&post.channel_id));
        let same = |drawn: &&Drawn| {
            drawn.text == message
                && drawn.words.as_ref() == words
                && drawn.channels.as_ref() == channels
                && images.map_or(drawn.images.is_empty(), |images| drawn.images == *images)
        };
        let drawn = self.drawn.borrow();
        if let Some(drawn) = drawn.get(id).and_then(|texts| texts.iter().find(same)) {
            return drawn.blocks.clone();
        }
        drop(drawn);
        let is_custom = |name: &str| self.is_custom_emoji(name);
        let keys = match post {
            Some(post) => self.keys_in(&post.channel_id),
            None => Cow::Borrowed(&self.keys),
        };
        let known = text::Known {
            keys: &keys,
            is_custom: &is_custom,
            channel: &|name| self.channel_called(name, channels),
            emoticons: self.me.display.emoticons,
        };
        let blocks = text::blocks(message, &known, &|url, asked| {
            written_image(url, asked, images?)
        });
        let mut drawn = self.drawn.borrow_mut();
        let texts = drawn.entry(id.to_owned()).or_default();
        if texts.len() >= MOST_TEXTS {
            texts.clear();
        }
        texts.push(Drawn {
            text: message.to_owned(),
            images: images.cloned().unwrap_or_default(),
            channels: channels.cloned(),
            words: words.cloned(),
            blocks: blocks.clone(),
        });
        blocks
    }

    /// What the channel that a message links to with `name` is called: one the
    /// user is in, or one of those the server `found` when it was sent.
    fn channel_called(&self, name: &str, found: Option<&serde_json::Value>) -> Option<String> {
        let here = self.sidebars.get(&self.team)?;
        if let Some(channel) = channels_by_name(here).find(|channel| channel.name == name) {
            return Some(channel.display_name.clone());
        }
        let found = found?.get(name)?;
        let called = found
            .as_str()
            .or_else(|| found.get("display_name")?.as_str());
        Some(called.unwrap_or(name).to_owned())
    }

    /// The first names of the others in a group message, which Mattermost
    /// names after everyone's username.
    fn group_name(&self, usernames: &str) -> String {
        matty_model::sidebar::group_name(usernames, &self.me.username, |username| {
            let mut users = self.users.values();
            users
                .find(|user| user.username == username)
                .map(|user| self.names.short(user))
        })
    }

    /// The last message of a direct or group message on one line.
    /// Also says whether a bot or an integration wrote it, unless the whole
    /// conversation is with that bot.
    fn preview(&self, channel: &SidebarChannel) -> (String, bool) {
        let Some(post) = self.previews.get(&channel.id) else {
            return Default::default();
        };
        if !self.wrote(post) && self.choices.hides(post).is_some() {
            return ("Hidden message".to_owned(), false);
        }
        let blocks = self.blocks(&post.id, self.words(post));
        let mut line: String = text::one_line(blocks)
            .iter()
            .map(|span| span.text.as_str())
            .collect();
        if line.is_empty() {
            line = "Attachment".to_owned();
        }
        let own_notes = channel.dm_user_id.as_deref() == Some(self.me.id.as_str());
        if self.wrote(post) && !own_notes {
            return (format!("You: {line}"), false);
        }
        let named = channel.kind == "G" || from_webhook(post);
        match self.first_name(post) {
            author if named && !author.is_empty() => {
                (format!("{author}: {line}"), self.is_bot(post))
            }
            _ => (line, from_webhook(post)),
        }
    }

    /// Whether the user wrote it, and not an integration they made.
    fn wrote(&self, post: &Post) -> bool {
        post.user_id == self.me.id && !from_webhook(post)
    }

    /// Whether a bot or an integration wrote it. Those choose their names, so
    /// everything that shows one has to say so.
    fn is_bot(&self, post: &Post) -> bool {
        let user = self.users.get(&post.user_id);
        from_webhook(post) || user.is_some_and(|user| user.is_bot)
    }

    /// The name a message is from. Empty until the phone knows it.
    fn author(&self, post: &Post) -> String {
        let name = webhook_name(post).map(str::to_owned);
        let user = || self.users.get(&post.user_id);
        name.or_else(|| user().map(|user| self.names.of(user)))
            .unwrap_or_default()
    }

    /// The same, but only a person's first name.
    fn first_name(&self, post: &Post) -> String {
        let name = webhook_name(post).map(str::to_owned);
        let user = || self.users.get(&post.user_id);
        name.or_else(|| user().map(|user| self.names.short(user)))
            .unwrap_or_default()
    }

    fn webhook(&self, post: &Post) -> Option<Webhook> {
        from_webhook(post).then(|| Webhook {
            icon: webhook_icon(post).map(str::to_owned),
            made_by: (self.users.get(&post.user_id))
                .map_or_else(String::new, |user| user.username.clone()),
        })
    }

    /// The user did not ask for it, or in the demo it was done here and there
    /// is no server to tell.
    fn is_quiet(&self, error: &CommandError) -> bool {
        match error.action() {
            Some("view" | "mark thread read" | "save draft" | "delete draft") => true,
            Some("follow thread" | "unfollow thread") => self.demo,
            // A screen waits for these.
            Some(
                "load channel members"
                | "load team members"
                | "load channel files"
                | "load pinned messages"
                | "load edit history",
            ) => false,
            Some(action) => action.starts_with("load "),
            None => false,
        }
    }

    /// Who began typing, once their name is known.
    fn typing(&mut self) -> Vec<CoreEvent> {
        self.typing
            .retain(|(.., since)| since.elapsed() < TYPING_FOR);
        let known =
            |typing: &mut (String, String, String, Instant)| self.users.contains_key(&typing.2);
        self.typing
            .extract_if(.., known)
            .map(|(channel_id, root_id, user_id, _)| CoreEvent::Typing {
                name: self.names.of(&self.users[&user_id]),
                channel_id,
                root_id,
                user_id,
                typing: true,
            })
            .collect()
    }

    /// What a message says on one line, without what only opening it shows or
    /// what burned.
    fn words<'a>(&self, post: &'a Post) -> &'a str {
        match self.burn(post) {
            Some(Burn::Concealed) => "Burn-on-read message",
            Some(Burn::Revealed { .. }) if self.is_burned(post) => "Burn-on-read message",
            _ => &post.message,
        }
    }

    /// Whether the time of a burn-on-read message that the user opened ran out.
    fn is_burned(&self, post: &Post) -> bool {
        matches!(self.burn(post), Some(Burn::Revealed { expire_at })
            if expire_at <= jiff::Timestamp::now().as_millisecond())
    }

    fn burn(&self, post: &Post) -> Option<Burn> {
        Some(match messages::Burn::of(post, &self.me.id)? {
            messages::Burn::Mine => Burn::Mine,
            messages::Burn::Concealed => Burn::Concealed,
            messages::Burn::Revealed { expire_at } => Burn::Revealed { expire_at },
        })
    }

    /// A message of an open channel or thread.
    fn shown_post(&self, post_id: &str) -> Option<&Post> {
        let lists = self.posts.values().chain(self.threads.values());
        lists
            .flat_map(|posts| posts.iter())
            .find(|post| post.id == post_id)
    }

    /// The same, or one that a search or a list of messages found.
    fn known_post(&self, post_id: &str) -> Option<&Post> {
        let pinned = self.pinned_posts.iter().flat_map(|(_, posts)| posts.iter());
        self.shown_post(post_id)
            .or_else(|| (self.found.posts.iter().chain(pinned)).find(|post| post.id == post_id))
    }

    fn link_to(&self, post_id: &str) -> String {
        let post = self.known_post(post_id);
        let team = post.map_or_else(|| self.team.clone(), |post| self.team_of(&post.channel_id));
        let team = self.team_names.get(&team);
        permalink(
            &self.server,
            team.map_or("_redirect", String::as_str),
            post_id,
        )
    }

    fn link_to_channel(&self, channel_id: &str) -> String {
        let Some(channel) = self.channel(channel_id) else {
            return String::new();
        };
        // Direct messages are in every team, so the one on screen will do.
        let team = match channel.kind.as_str() {
            "D" | "G" => self.team.clone(),
            _ => self.team_of(channel_id),
        };
        let team = self.team_names.get(&team).map_or("", String::as_str);
        format!(
            "{}/{team}/{}",
            self.server.trim_end_matches('/'),
            channel_path(channel)
        )
    }

    /// The row of a channel the user can open to read: their own, or an
    /// archived one.
    fn readable(&mut self, id: &str) -> Option<ChannelRow> {
        match self.channel(id).cloned() {
            Some(channel) => Some(self.channel_row(&channel)),
            None => self.archived.get(id).map(unjoined),
        }
    }

    /// Messages out of their channels, in the order given. Those in channels
    /// the user is no longer in are left out, as they cannot be opened.
    fn listed(&mut self, posts: &[Post]) -> Vec<ActivityRow> {
        let mut rows = Vec::new();
        for post in posts.iter().filter(|post| post.delete_at == 0) {
            if self.is_burned(post) {
                continue;
            }
            if let Some(channel) = self.readable(&post.channel_id) {
                rows.push(self.activity_row(ActivityKind::Message, post, channel, false));
            }
        }
        rows
    }

    /// Files out of their messages, in the order given. Those that cannot be
    /// opened where they are, are left out as in [`Self::listed`].
    fn found_files(&mut self, files: &[FileInfo]) -> Vec<FoundFile> {
        let mut rows = Vec::new();
        for file in files.iter().filter(|file| file.delete_at == 0) {
            let Some(channel) = self.readable(&file.channel_id) else {
                continue;
            };
            let user = self.users.get(&file.user_id);
            // Only its message says that an integration sent a file.
            let post = self.shown_post(&file.post_id);
            let (author, bot) = match post.filter(|post| from_webhook(post)) {
                Some(post) => (self.author(post), true),
                None => (
                    user.map_or_else(String::new, |user| self.names.of(user)),
                    user.is_some_and(|user| user.is_bot),
                ),
            };
            rows.push(FoundFile {
                id: file.id.clone(),
                name: file.name.clone(),
                size: file.size,
                kind: file_kind(&file.name),
                image: is_picture(file).then(|| image_tile(file)),
                post_id: file.post_id.clone(),
                channel,
                author,
                bot,
                at: file.create_at,
            });
        }
        rows
    }

    /// Whether a message links to the web. A list of rows asks this of every
    /// message each time it is made, so the answer is kept until the text
    /// changes.
    fn has_links(&self, post: &Post) -> bool {
        let said = (post.edit_at, post.message.len());
        let mut linked = self.linked.borrow_mut();
        if let Some((_, links)) = linked.get(&post.id).filter(|(as_said, _)| *as_said == said) {
            return *links;
        }
        let links = !matty_markdown::web_links(&matty_markdown::parse(&post.message)).is_empty();
        if linked.len() >= MOST_LINKED {
            linked.clear();
        }
        linked.insert(post.id.clone(), (said, links));
        links
    }

    fn activity_row(
        &mut self,
        kind: ActivityKind,
        post: &Post,
        channel: ChannelRow,
        unread: bool,
    ) -> ActivityRow {
        self.ask_avatar(&post.user_id);
        let blocks = self.blocks(&post.id, self.words(post));
        ActivityRow {
            kind,
            post_id: post.id.clone(),
            root_id: post.root_id.clone(),
            channel,
            user_id: post.user_id.clone(),
            webhook: self.webhook(post),
            author: self.author(post),
            first_name: self.first_name(post),
            bot: self.is_bot(post),
            auto_reply: post.kind == AUTO_REPLY,
            mine: self.wrote(post),
            at: post.create_at,
            unread,
            snoozed_until: None,
            pinned_at: None,
            done: self.choices.saved_done(&post.id),
            note: self.choices.note(Noted::Saved, &post.id),
            due: self.choices.due(&post.id),
            has_files: !post.file_ids.is_empty(),
            has_links: self.has_links(post),
            priority: self.shown_marks(post.metadata.priority.as_ref()),
            in_thread: !post.root_id.is_empty(),
            replies: 0,
            new_replies: 0,
            spans: text::one_line(blocks),
        }
    }

    /// Asks again for what is asked for only once, now that the server answers.
    /// What the phone has shows before that, and nobody answers then. A
    /// question that is asked once belongs here too.
    fn ask_again(&mut self) {
        self.ask_roles();
        if self.saved_asked {
            self.sync.send(Command::LoadListing(Listing::Saved));
        }
        self.previews_asked
            .retain(|channel_id| !self.previews.contains_key(channel_id));
        for channel_id in self.previews_asked.iter().cloned() {
            self.sync.send(Command::LoadPreview { channel_id });
        }
        // Until now these were only the channels the phone knows.
        self.other_channels.clear();
        for ((picture, id), version) in std::mem::take(&mut self.lost_pictures) {
            self.sync.send(Command::LoadPicture {
                picture,
                id,
                version: Some(version),
            });
        }
    }

    /// Asks for what is not known about the user's roles in the open team and
    /// open channels.
    fn ask_roles(&mut self) {
        let mut names = self.roles.names(&self.team, None);
        for (channel, member) in self.open.values() {
            names.extend(self.roles.names(&channel.team_id, member.as_deref()));
        }
        let Unknown { teams, roles } = self.roles.ask(names);
        if teams {
            self.sync.send(Request::TeamRoles);
        }
        if !roles.is_empty() {
            self.sync.send(Request::Roles { names: roles });
        }
    }

    /// Whether the user has `permission` in an open channel.
    fn allowed(&self, channel: &Channel, member: Option<&ChannelMember>, permission: &str) -> bool {
        // Someone can read an archived channel without being in it.
        let known = member.is_some() || channel.delete_at != 0;
        !known || (self.roles).allow(&self.roles.names(&channel.team_id, member), permission)
    }

    /// Whether a direct message is with someone whose account is deactivated.
    fn has_left(&self, channel_id: &str) -> bool {
        let with = self
            .channel(channel_id)
            .and_then(|channel| channel.dm_user.as_ref());
        with.is_some_and(|user| self.users.get(&user.id).unwrap_or(user).delete_at != 0)
    }

    fn about(&self, channel_id: &str) -> Option<ChannelAbout> {
        let (channel, member) = self.open.get(channel_id)?;
        let shared = matches!(channel.kind.as_str(), "O" | "P");
        let kind = if channel.kind == "O" {
            "public"
        } else {
            "private"
        };
        let default = channel.name == DEFAULT_CHANNEL;
        let archived = channel.delete_at != 0;
        let allow = |permission: &str| self.allowed(channel, member.as_deref(), permission);
        // The server changes nothing about an archived channel.
        let may = |permission: &str| !archived && allow(permission);
        let rights = ChannelPermissions::of(channel.kind == "O", &channel.name, may);
        let people = shared && rights.members;
        let banner = channel
            .banner_info
            .as_ref()
            .filter(|_| self.channel_banners);
        Some(ChannelAbout {
            banner: banner
                .and_then(ChannelBanner::shown)
                .and_then(channel_banner),
            banner_settings: (self.channel_banners && shared && rights.banner).then(|| {
                let saved = channel.banner_info.clone().unwrap_or_default();
                BannerSettings {
                    enabled: saved.enabled,
                    text: saved.text,
                    // Gray at first, as in Mattermost.
                    color: colors::parse(&saved.background_color).map_or(0xdddddd, rgb),
                }
            }),
            header: channel.header.clone(),
            header_blocks: self.blocks(channel_id, &channel.header),
            pinned: self.pinned.get(channel_id).copied().unwrap_or(0) as i32,
            made_by: (self.users.get(&channel.creator_id))
                .map(|user| self.names.of(user))
                .unwrap_or_default(),
            made_at: channel.create_at,
            shared: channel.shared,
            can_post: !shared || rights.post,
            deactivated: self.has_left(channel_id),
            can_edit: shared && rights.edit,
            can_add: people,
            // Everyone in the team stays in its first channel, and groups on
            // the server decide who is in a channel that follows them.
            can_remove: people && !default && !channel.group_constrained,
            can_set_admins: shared && rights.roles,
            can_archive: shared && rights.archive,
            archived,
            can_unarchive: archived && allow("manage_team"),
            can_convert: shared && rights.convert,
            notify: self.notify(member.as_deref()),
            words: self
                .channel_words
                .get(channel_id)
                .cloned()
                .unwrap_or_default(),
            bookmarks: self.bookmarks_of(channel_id, |what| {
                if shared {
                    may(&format!("{what}_bookmark_{kind}_channel"))
                } else {
                    !archived && !self.roles.is_guest()
                }
            }),
        })
    }

    /// A channel's bookmarks. `may` says what the user's roles allow.
    fn bookmarks_of(&self, channel_id: &str, may: impl Fn(&str) -> bool) -> Bookmarks {
        let Some(list) = self.bookmarks.get(channel_id) else {
            return Bookmarks::default();
        };
        Bookmarks {
            can_add: list.len() < matty_model::bookmarks::MAX_BOOKMARKS && may("add"),
            can_edit: may("edit"),
            can_delete: may("delete"),
            can_move: may("order"),
            rows: list.iter().map(bookmark).collect(),
        }
    }

    /// What notifies the user, with Mattermost's defaults.
    fn my_notify(&self, username: &str) -> MyNotify {
        let props = &self.notify_props;
        let prop = |name: &str| props.get(name).map(String::as_str);
        MyNotify {
            to_phones: self.notifies_phones,
            level: Level::parse(props.get("push")).map_or(NotifyLevel::Mentions, notify_level),
            when: match prop("push_status") {
                Some("online") => NotifyWhen::Always,
                Some("offline") => NotifyWhen::Offline,
                _ => NotifyWhen::Away,
            },
            replies: prop("push_threads").is_none_or(|value| value == "all"),
            first_name: prop("first_name") == Some("true"),
            everyone: prop("channel").is_none_or(|value| value == "true"),
            keywords: keywords(username, props, KeywordList::Mention),
            email: self
                .sends_email
                .then(|| prop("email").is_none_or(|value| value == "true")),
            email_replies: prop("email_threads").is_none_or(|value| value == "all"),
            auto_reply: self.replies_by_itself.then(|| AutoReply {
                on: prop("auto_responder_active") == Some("true"),
                message: prop("auto_responder_message")
                    .unwrap_or_default()
                    .to_owned(),
            }),
        }
    }

    /// What a channel notifies the user's phones about, with Mattermost's
    /// defaults.
    fn notify(&self, member: Option<&ChannelMember>) -> ChannelNotify {
        let prop = |name: &str| member.and_then(|member| member.notify_props.get(name));
        let usual = |name: &str| Level::parse(self.notify_props.get(name));
        let on = |name: &str| prop(name).is_some_and(|value| value == "on");
        ChannelNotify {
            level: Level::parse(prop("push")).map(notify_level),
            usual: usual("push").map_or(NotifyLevel::Mentions, notify_level),
            replies: Level::parse(prop("push_threads"))
                .or_else(|| usual("push_threads"))
                .is_none_or(|level| level == Level::All),
            ignore_everyone: on("ignore_channel_mentions"),
            follow_threads: on("channel_auto_follow_threads"),
        }
    }

    /// Leaves the time of the last message in a channel as the app has it, for up
    /// to a minute. It only sorts the places to forward to, and would otherwise
    /// send and draw every list again for each message on the server.
    fn keep_times(&mut self, sections: &mut [ChannelSection]) {
        for row in sections
            .iter_mut()
            .flat_map(|section| &mut section.channels)
        {
            if matches!(row.kind, ChannelKind::Direct | ChannelKind::Group) {
                continue;
            }
            let told = self.times_told.entry(row.id.clone()).or_default();
            if !(0..60_000).contains(&(row.last_post_at - *told)) {
                *told = row.last_post_at;
            }
            row.last_post_at = *told;
        }
    }

    fn channel_row(&mut self, channel: &SidebarChannel) -> ChannelRow {
        if let Some(user_id) = &channel.dm_user_id {
            self.ask_avatar(user_id);
        }
        let (preview, preview_bot) = self.preview(channel);
        let real_name = match &channel.dm_user {
            Some(user) => self.names.of(user),
            None if channel.kind == "G" => self.group_name(&channel.display_name),
            None => channel.display_name.clone(),
        };
        let unread = channel.unreads.messages > 0 && !channel.muted;
        let mentions = channel.unreads.mentions as i32;
        ChannelRow {
            id: channel.id.clone(),
            kind: match channel.kind.as_str() {
                "D" => ChannelKind::Direct,
                "G" => ChannelKind::Group,
                "P" => ChannelKind::Private,
                _ => ChannelKind::Public,
            },
            name: self
                .choices
                .own_name(&channel.id)
                .unwrap_or(&real_name)
                .to_owned(),
            real_name,
            tag: self.choices.tag(&channel.id),
            hidden: self.choices.hidden(&channel.id),
            away: self.choices.away(&channel.id, unread, mentions),
            unread,
            mentions,
            muted: channel.muted,
            muted_until: channel
                .muted
                .then(|| self.choices.mute_end(&channel.id))
                .flatten(),
            // The time of the message under it, not of a reply in a thread.
            last_post_at: channel.last_post_at.min(channel.active_at),
            user_id: channel.dm_user_id.clone(),
            presence: channel
                .dm_user
                .as_ref()
                .and_then(|user| self.presence(&user.id)),
            status: channel
                .dm_user_id
                .as_ref()
                .and_then(|id| self.users.get(id)?.custom_status())
                .as_ref()
                .and_then(status_line),
            is_me: channel.dm_user_id.as_deref() == Some(self.me.id.as_str()),
            preview,
            preview_bot,
            members: match self.members.get(&channel.id) {
                Some(members) => *members as i32,
                // Everyone in the made-up workspace is in its channels.
                None if self.demo && channel.kind == "O" => self.users.len() as i32,
                None => 0,
            },
            purpose: channel.purpose.clone(),
            can_leave: matches!(channel.kind.as_str(), "O" | "P")
                && channel.name != DEFAULT_CHANNEL,
            favorite: self
                .sidebars
                .values()
                .flat_map(|sections| sections.iter())
                .filter(|section| section.kind == "favorites")
                .any(|section| section.channels.iter().any(|c| c.id == channel.id)),
            archived: false,
        }
    }

    fn is_archived(&self, channel_id: &str) -> bool {
        self.archived.contains_key(channel_id)
            || self
                .open
                .get(channel_id)
                .is_some_and(|(channel, _)| channel.delete_at != 0)
    }

    /// Whether the user has `permission` for a channel's messages, of which
    /// nothing changes once it is archived.
    fn may(&self, channel_id: &str, permission: &str) -> bool {
        !self.is_archived(channel_id)
            && self.open.get(channel_id).is_none_or(|(channel, member)| {
                self.allowed(channel, member.as_deref(), permission)
            })
    }

    /// Messages of one channel as rows.
    fn rows<'a>(&mut self, posts: impl Iterator<Item = &'a Post>, read_until: i64) -> Vec<PostRow> {
        let mut posts = posts.filter(|post| post.delete_at == 0).peekable();
        let channel_id = posts.peek().map_or("", |post| post.channel_id.as_str());
        let [may_edit, may_delete, can_react] = ["edit_post", "delete_post", "add_reaction"]
            .map(|permission| self.may(channel_id, permission));
        let can_pin = !self.is_archived(channel_id);
        let names = match self.open.get(channel_id) {
            Some((channel, member)) => self.roles.names(&channel.team_id, member.as_deref()),
            // A thread can be open without its channel. It is one of this
            // team, or of a conversation, where no team's roles count.
            None => {
                let channel = self.channel(channel_id);
                let shared = channel.is_some_and(|one| matches!(one.kind.as_str(), "O" | "P"));
                self.roles.names(if shared { &self.team } else { "" }, None)
            }
        };
        let may_delete_others = self.roles.grants(&names, "delete_others_posts");
        let may_move = can_pin && self.may_move_threads(channel_id);
        let mut rows: Vec<PostRow> = Vec::new();
        let may_add = self.about(channel_id).is_some_and(|about| about.can_add);
        let mut line_placed = false;
        let now = jiff::Timestamp::now().as_millisecond();
        let zone = jiff::tz::TimeZone::system();
        let day = |at: i64| {
            let at = jiff::Timestamp::from_millisecond(at).ok()?;
            Some(at.to_zoned(zone.clone()).date())
        };
        // Who joined and left since the last other message, in one row.
        let mut activity: Vec<Activity> = Vec::new();
        for post in posts {
            if self.is_burned(post) {
                continue;
            }
            let gone = post.kind == Post::ROOT_GONE;
            if !gone {
                self.ask_avatar(&post.user_id);
            }
            let (new_replies, reply_mentions) = self
                .followed
                .threads
                .iter()
                .find(|thread| thread.id == post.id)
                .map_or((0, 0), |thread| {
                    (thread.unread_replies, thread.unread_mentions)
                });
            let mine = post.user_id == self.me.id;
            let private = is_ephemeral(post);
            let first_unread = !line_placed && !mine && !private && post.create_at > read_until;
            line_placed |= first_unread;
            let auto_reply = post.kind == AUTO_REPLY;
            let system = !private && !auto_reply && post.kind.starts_with("system_");
            let name = |user: &User| self.names.of(user);
            let plain = People {
                me: &self.me.id,
                users: &self.users,
                name: &name,
            };
            let entry = Activity::of(post, &plain).filter(|_| system);
            let said = match system {
                true if gone => Some(ROOT_GONE.to_owned()),
                true => system_text(post, &plain),
                false => None,
            };
            // A name can have Markdown in it, which is no link or format here.
            let drawn = match (&entry, &said) {
                (Some(_), Some(said)) => Some(escape_inline(said)),
                (None, Some(said)) if gone => Some(said.clone()),
                (None, Some(_)) => system_text(
                    post,
                    &People {
                        name: &|user| escape_inline(&name(user)),
                        ..plain
                    },
                ),
                _ => None,
            };
            if entry.is_none() || first_unread {
                activity.clear();
            }
            if let Some(entry) = entry {
                let above = rows.last_mut().filter(|above| {
                    !activity.is_empty() && day(above.created_at) == day(post.create_at)
                });
                if above.is_none() {
                    activity.clear();
                }
                activity.push(entry);
                if let Some(above) = above {
                    above.source = activity_text(&activity);
                    above.blocks = self.blocks(&above.id, &escape_inline(&above.source));
                    continue;
                }
            }
            let unsent = post.id == post.pending_post_id;
            // The server lets nobody change what it sent for someone.
            let own_words = mine && may_edit && !unsent && !system && !private && !auto_reply;
            let failed = self
                .failed
                .get(&post.channel_id)
                .and_then(|failed| failed.get(&post.id))
                .cloned();
            let priority = self.marks(post.metadata.priority.as_ref()).level;
            let burn = self.burn(post);
            let concealed = burn == Some(Burn::Concealed);
            // The marks of saved and pinned messages are next to the name.
            let continues = !first_unread
                && !system
                && !private
                && !auto_reply
                && !post.is_pinned
                && priority.is_none()
                && burn.is_none()
                && !self.saved.contains(&post.id)
                && !from_webhook(post)
                && ai_generated(post).is_none()
                && rows.last().is_some_and(|above| {
                    !above.system
                        && !above.private
                        && !above.auto_reply
                        && above.webhook.is_none()
                        && above.ai_generated.is_none()
                        && above.burn.is_none()
                        && above.user_id == post.user_id
                        && within_group(above.created_at, post.create_at)
                });
            let files = self.files(post);
            let preview = self.preview_under(post);
            let reactions = self.reactions(post);
            // What a copy of it would lose.
            let movable = post.root_id.is_empty()
                && post.reply_count == 0
                && reactions.is_empty()
                && files.is_empty()
                && post.kind.is_empty()
                && post.metadata.priority.is_none();
            rows.push(PostRow {
                id: post.id.clone(),
                channel_id: post.channel_id.clone(),
                root_id: post.root_id.clone(),
                reply_to: None,
                user_id: post.user_id.clone(),
                webhook: self.webhook(post),
                author: self.author(post),
                ai_generated: ai_generated(post).map(|by| match by {
                    AiGenerated::ByAgent => String::new(),
                    AiGenerated::PostedBy(username) => username.to_owned(),
                }),
                bot: !system && self.is_bot(post),
                auto_reply,
                priority,
                burn,
                acks: self.acks(post, can_pin && !unsent && !private),
                mine,
                created_at: post.create_at,
                continues,
                first_unread,
                edited: post.edit_at != 0,
                // As the server allows: only one's own.
                has_versions: mine && post.edit_at != 0 && !self.demo,
                sending: unsent && failed.is_none(),
                moves: if system || private || auto_reply || unsent {
                    None
                } else if may_move {
                    Some(Moves::Thread)
                } else if movable && own_words && may_delete {
                    Some(Moves::Message)
                } else {
                    None
                },
                can_edit: own_words
                    && self
                        .edit_limit
                        .is_none_or(|limit| now - post.create_at < limit),
                // One that was not sent is only on this phone. An automatic
                // reply is deleted like someone else's message.
                can_delete: !system
                    && !private
                    && (mine && !auto_reply && (may_delete || unsent)
                        || may_delete_others && can_pin),
                can_react: can_react && !private && !gone,
                can_react_anew: can_react
                    && !private
                    && !gone
                    && (reactions.len() as u64) < self.most_reactions,
                can_pin: can_pin && !private && !gone,
                can_remove_preview: own_words && matches!(preview, Some(Preview::Page { .. })),
                can_flag: !system
                    && !private
                    && !unsent
                    && self.takes_flags
                    && self.flagging.contains_key(&self.team),
                failed,
                system,
                private,
                hidden: (!mine && !system && !private)
                    .then(|| self.choices.hides(post))
                    .flatten(),
                to_add: if private && may_add {
                    matty_model::mentions::not_in_channel(post)
                } else {
                    Vec::new()
                },
                saved: self.saved.contains(&post.id),
                pinned: post.is_pinned,
                following: post.is_following.unwrap_or_default(),
                blocks: match &drawn {
                    _ if concealed => Vec::new(),
                    Some(drawn) => self.blocks(&post.id, drawn),
                    None => self.blocks_in(post, &post.message),
                },
                source: match said {
                    _ if concealed => String::new(),
                    Some(said) => said,
                    None => post.message.clone(),
                },
                reactions,
                images: files
                    .iter()
                    .filter(|file| is_picture(file))
                    .map(image_tile)
                    .collect(),
                files: files
                    .iter()
                    .filter(|file| !is_picture(file))
                    .map(|file| FileRow {
                        id: file.id.clone(),
                        name: file.name.clone(),
                        size: file.size,
                    })
                    .collect(),
                cards: post
                    .attachments()
                    .iter()
                    .map(|card| self.card(card, post))
                    .collect(),
                meeting: (!system && !unsent)
                    .then(|| meetings::in_message(&post.message))
                    .flatten()
                    .map(|(provider, url)| Meeting {
                        service: provider.name().to_owned(),
                        url,
                    }),
                preview,
                // The server counts its thread's for a reply too.
                replies: if post.root_id.is_empty() {
                    post.reply_count as i32
                } else {
                    0
                },
                last_reply_at: post.last_reply_at,
                repliers: self.repliers(post),
                replied: post.participants.len() as i32,
                new_replies: new_replies as i32,
                reply_mentions: reply_mentions as i32,
            });
        }
        rows
    }

    /// Who replied last under a message, for as many faces as fit.
    fn repliers(&mut self, post: &Post) -> Vec<Replier> {
        // As in the desktop app and Mattermost's own: with more people, the
        // last face makes room for how many.
        const FACES: usize = 4;
        let faces = match post.participants.len() {
            all if all > FACES => FACES - 1,
            all => all,
        };
        // The server lists who replied first.
        let last = post.participants.iter().rev().take(faces);
        let repliers: Vec<Replier> = last
            .map(|person| Replier {
                user_id: person.id.clone(),
                name: self
                    .users
                    .get(&person.id)
                    .map_or_else(String::new, |user| self.names.of(user)),
            })
            .collect();
        for replier in &repliers {
            self.ask_avatar(&replier.user_id);
        }
        repliers
    }

    /// Whether the server lets the user move threads out of a channel: their
    /// roles and email, and the settings for private channels and
    /// conversations.
    fn may_move_threads(&self, channel_id: &str) -> bool {
        let (Some(settings), Some(channel)) = (&self.moves, self.channel(channel_id)) else {
            return false;
        };
        self.roles
            .may_move_threads(settings, &channel.kind, &self.email)
    }

    /// Whether the user may have a message notify again and again. Guests need
    /// the server's leave of their own.
    fn persists(&self) -> bool {
        if self.roles.is_guest() {
            self.gates.persistent_guests
        } else {
            self.gates.persistent
        }
    }

    /// How a message is marked, as far as the server has that.
    fn marks(&self, priority: Option<&PostPriority>) -> SendPriority {
        let Some(priority) = priority.filter(|_| self.me.can_prioritize) else {
            return SendPriority::default();
        };
        SendPriority {
            level: match priority.priority.as_str() {
                PostPriority::IMPORTANT => Some(Priority::Important),
                PostPriority::URGENT => Some(Priority::Urgent),
                _ => None,
            },
            ack: priority.requested_ack && self.me.can_ask_ack,
            persistent: priority.persistent_notifications
                && priority.is_urgent()
                && self.persists(),
        }
    }

    /// The same, for a list. Nothing without any mark.
    fn shown_marks(&self, priority: Option<&PostPriority>) -> Option<SendPriority> {
        Some(self.marks(priority)).filter(|marks| *marks != SendPriority::default())
    }

    /// Who acknowledged a message that asks for it. `open` is whether that can
    /// change.
    fn acks(&self, post: &Post, open: bool) -> Option<Acknowledgements> {
        if !self.marks(post.metadata.priority.as_ref()).ack {
            return None;
        }
        let own = post.user_id == self.me.id;
        let mine = acknowledged(post).find(|ack| ack.user_id == self.me.id);
        let waiting = match own {
            true => not_acknowledged(post, self.users.values()),
            false => Vec::new(),
        };
        Some(Acknowledgements {
            by: acknowledged(post).map(|ack| ack.user_id.clone()).collect(),
            mine: mine.is_some(),
            can_acknowledge: open && !own && mine.is_none(),
            undo_until: mine
                .filter(|_| open)
                .map_or(0, |ack| ack.acknowledged_at + UNDO_WINDOW_MS),
            waiting: waiting.iter().map(|user| self.names.of(user)).collect(),
        })
    }

    /// A message's files. Until the server has the message it has only their
    /// ids, so those come from what was uploaded.
    fn files(&self, post: &Post) -> Vec<FileInfo> {
        if !post.metadata.files.is_empty() {
            return post.metadata.files.clone();
        }
        let unsent = || self.unsent_files.get(&post.channel_id)?.get(&post.id);
        let ids = match post.file_ids.as_slice() {
            [] => unsent().map_or(&[][..], Vec::as_slice),
            ids => ids,
        };
        ids.iter().map(|id| self.uploaded_file(id)).collect()
    }

    /// A file of which only the id is known otherwise.
    fn uploaded_file(&self, id: &str) -> FileInfo {
        self.uploaded.get(id).cloned().unwrap_or_else(|| FileInfo {
            id: id.to_owned(),
            name: "Attached file".to_owned(),
            ..FileInfo::default()
        })
    }

    /// What goes under a message for its first link. As in the desktop app,
    /// an integration's own box takes its place, and whoever wrote the message
    /// or the user can have turned it off.
    fn preview_under(&self, post: &Post) -> Option<Preview> {
        if !post.attachments().is_empty() {
            return None;
        }
        let embeds = &post.metadata.embeds;
        if let Some(quote) = embeds.iter().find_map(|embed| self.quote(embed)) {
            return Some(quote);
        }
        if self.me.display.link_previews != Some(true) {
            return None;
        }
        match link_preview(post)? {
            LinkPreview::Picture(picture) => {
                web_tile(picture).map(|image| Preview::Picture { image })
            }
            LinkPreview::Page { url, page, picture } => is_web_page(url).then(|| Preview::Page {
                disguise: text::disguise(&page.title, url)
                    .or_else(|| text::disguise(&page.site_name, url)),
                url: url.to_owned(),
                site: page.site_name,
                title: match page.title.trim() {
                    "" => url.to_owned(),
                    title => title.to_owned(),
                },
                text: page.description,
                image: picture.and_then(web_tile),
            }),
        }
    }

    /// The message a link to one names, when the server sent it along.
    fn quote(&self, embed: &PostEmbed) -> Option<Preview> {
        if embed.kind != EmbedKind::Permalink {
            return None;
        }
        let data = embed.data.as_ref()?;
        let text = |key: &str| data.get(key).and_then(|value| value.as_str()).unwrap_or("");
        let post: Post = serde_json::from_value(data.get("post")?.clone()).ok()?;
        let blocks = self.blocks(&post.id, self.words(&post));
        Some(Preview::Quote {
            url: match embed.url.as_str() {
                "" => self.link_to(text("post_id")),
                url => url.to_owned(),
            },
            author: self.author(&post),
            bot: self.is_bot(&post),
            channel: match text("channel_type") {
                "D" | "G" => String::new(),
                _ => text("channel_display_name").to_owned(),
            },
            at: post.create_at,
            spans: text::one_line(blocks),
            files: post.metadata.files.len() as i32,
        })
    }

    fn card(&self, card: &MessageAttachment, post: &Post) -> Card {
        let blocks = |text: &str| self.blocks_in(post, text);
        Card {
            color: match card.color.as_str() {
                "good" => Some(0x2e_a4_4f),
                "warning" => Some(0xd9_9a_00),
                "danger" => Some(0xd2_4b_4e),
                hex => hex
                    .strip_prefix('#')
                    .filter(|hex| hex.len() == 6)
                    .and_then(|hex| u32::from_str_radix(hex, 16).ok()),
            },
            above: blocks(&card.pretext),
            author: card.author_name.clone(),
            title: card.title.clone(),
            link: Some(&card.title_link)
                .filter(|link| is_web_page(link))
                .cloned(),
            disguise: text::disguise(&card.title, &card.title_link),
            text: blocks(attachment_text(card)),
            fields: attachment_fields(card)
                .map(|(title, value, _)| CardField {
                    title: title.to_owned(),
                    text: blocks(&value),
                })
                .collect(),
            actions: interactive::actions(&card.actions),
            footer: card.footer.clone(),
            image: LinkedPicture::new(&card.image_url, &post.metadata.images, (0, 0))
                .and_then(web_tile),
        }
    }

    fn reactions(&self, post: &Post) -> Vec<ReactionChip> {
        let mut chips: Vec<ReactionChip> = Vec::new();
        for reaction in &post.metadata.reactions {
            let mine = reaction.user_id == self.me.id;
            match chips
                .iter_mut()
                .find(|chip| chip.name == reaction.emoji_name)
            {
                Some(chip) => {
                    chip.count += 1;
                    chip.mine |= mine;
                    chip.by.push(reaction.user_id.clone());
                }
                None => chips.push(ReactionChip {
                    name: reaction.emoji_name.clone(),
                    emoji: text::emoji(&reaction.emoji_name)
                        .unwrap_or_default()
                        .to_owned(),
                    custom: self.is_custom_emoji(&reaction.emoji_name),
                    count: 1,
                    mine,
                    by: vec![reaction.user_id.clone()],
                }),
            }
        }
        chips
    }

    fn is_custom_emoji(&self, name: &str) -> bool {
        self.custom_emoji.values().any(|custom| custom == name)
    }
}

/// The channels that `~name` can mean.
fn channels_by_name(sections: &[SidebarSection]) -> impl Iterator<Item = &SidebarChannel> {
    (sections.iter())
        .flat_map(|section| &section.channels)
        .filter(|channel| !matches!(channel.kind.as_str(), "D" | "G"))
}

/// Adds `key` to an authenticator app, under the server and the user's name.
fn authenticator_link(me: &Me, key: &str) -> String {
    let encode =
        |text: &str| -> String { url::form_urlencoded::byte_serialize(text.as_bytes()).collect() };
    let server = encode(&me.server);
    format!(
        "otpauth://totp/{server}:{}?secret={}&issuer={server}",
        encode(&me.username),
        encode(key),
    )
}

fn device(session: &SignIn) -> Device {
    Device {
        id: session.id.clone(),
        name: session.device().unwrap_or_else(|| {
            let unnamed = if session.is_mobile() {
                "Mobile app"
            } else {
                "Unknown device"
            };
            unnamed.to_owned()
        }),
        active_at: session.last_activity_at,
    }
}

fn bookmark(bookmark: &ChannelBookmark) -> Bookmark {
    let is_file = bookmark.kind == BookmarkKind::File;
    let link = bookmark.link_url.as_str();
    Bookmark {
        id: bookmark.id.clone(),
        name: [bookmark.display_name.as_str(), link, "Untitled"]
            .into_iter()
            .find(|name| !name.trim().is_empty())
            .unwrap_or_default()
            .to_owned(),
        emoji: text::emoji(&bookmark.emoji).unwrap_or_default().to_owned(),
        emoji_name: bookmark.emoji.clone(),
        link: text::openable(link).filter(|_| !is_file),
        disguise: text::disguise(&bookmark.display_name, link).filter(|_| !is_file),
        file: is_file.then(|| FileRow {
            id: bookmark.file_id.clone(),
            name: match &bookmark.file {
                Some(file) if !file.name.is_empty() => file.name.clone(),
                _ => bookmark.display_name.clone(),
            },
            size: bookmark.file.as_ref().map_or(0, |file| file.size),
        }),
    }
}

/// What to tell the user when something they asked for did not happen.
fn action_done((post_id, action_id): (String, String)) -> CoreEvent {
    CoreEvent::ActionDone { post_id, action_id }
}

/// Why the server could not send a scheduled message, from its name for it,
/// in the words of Mattermost's own apps.
pub fn not_posted(code: &str) -> Option<&'static str> {
    Some(match NotPosted::of(code)? {
        NotPosted::ChannelArchived => "The channel is archived.",
        NotPosted::ChannelRemoved => "The channel was deleted.",
        NotPosted::UserDeleted => "That account was deleted.",
        NotPosted::NoPermission => "You don't have permission to post there.",
        NotPosted::NotMember => "You're no longer in the channel.",
        NotPosted::ThreadDeleted => "The thread was deleted.",
        NotPosted::UnableToSend | NotPosted::Invalid => "The server couldn't post it.",
        NotPosted::Unknown => "Couldn't send",
    })
}

fn failure(error: &CommandError, demo: bool) -> String {
    match error {
        CommandError::Offline { .. } if demo => "The demo has no server to do that.".to_owned(),
        CommandError::NotSentYet { .. } => "That message is still being sent.".to_owned(),
        CommandError::Offline { .. } => "You need to be connected to do that.".to_owned(),
        CommandError::Server { action, .. } if *action == "turn on multi-factor authentication" => {
            "The server didn't accept that code. Enter the one your app shows now.".to_owned()
        }
        CommandError::Server { error, .. } => error.clone(),
    }
}

/// Whether the server can show it as a picture. It has no sizes for others,
/// such as drawings and photos in some phones' own format.
fn is_picture(file: &FileInfo) -> bool {
    file.mime_type.starts_with("image/") && file.width > 0 && file.height > 0
}

fn image_tile(file: &FileInfo) -> ImageTile {
    ImageTile {
        file_id: file.id.clone(),
        name: file.name.clone(),
        width: file.width as i32,
        height: file.height as i32,
        animated: file.mime_type == "image/gif",
    }
}

/// The end of a new channel's address, made of its name.
fn channel_address(name: &str) -> String {
    let handle = matty_api::channel_handle(name);
    if handle.len() < 2 {
        // Nothing of a name such as "日本" can be in an address.
        return format!("channel-{}", jiff::Timestamp::now().as_millisecond());
    }
    handle
}

/// `picture` as the app draws it, when it is on the web.
fn web_tile(picture: LinkedPicture) -> Option<ImageTile> {
    is_web_page(&picture.url).then(|| ImageTile {
        name: file_name(&picture.url),
        width: i32::try_from(picture.width).unwrap_or(i32::MAX),
        height: i32::try_from(picture.height).unwrap_or(i32::MAX),
        animated: false,
        file_id: picture.url,
    })
}

fn gif(gif: &Gif) -> GifChoice {
    GifChoice {
        image: ImageTile {
            file_id: gif.preview.clone(),
            name: gif.title.clone(),
            width: i32::try_from(gif.width).unwrap_or(i32::MAX),
            height: i32::try_from(gif.height).unwrap_or(i32::MAX),
            animated: true,
        },
        text: gif.markdown(),
    }
}

/// The picture at `url` in a text, in the size the text asks for.
/// Only a width or a height keeps its shape. Only one the server has measured:
/// the size alone must not make phones fetch an address the server could not.
pub fn written_image(
    url: &str,
    asked: Option<&ImageDimensions>,
    images: &HashMap<String, PostImage>,
) -> Option<ImageTile> {
    let mut image = web_tile(LinkedPicture::new(url, images, (0, 0))?)?;
    let asked = |side: fn(&ImageDimensions) -> Option<u32>| asked.and_then(side).map(i64::from);
    let (w, h) = (i64::from(image.width), i64::from(image.height));
    let (width, height) = match (asked(|size| size.width), asked(|size| size.height)) {
        (Some(width), Some(height)) => (width, height),
        (Some(width), None) => (width, width * h / w),
        (None, Some(height)) => (height * w / h, height),
        (None, None) => (w, h),
    };
    let pixels = |size: i64| i32::try_from(size.max(1)).unwrap_or(i32::MAX);
    (image.width, image.height) = (pixels(width), pixels(height));
    Some(image)
}

/// The last part of an address, which for a picture is what it is called.
fn file_name(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    match path.rsplit('/').next() {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ => "Picture".to_owned(),
    }
}

/// A public channel the user is not in.
fn unjoined(channel: &Channel) -> ChannelRow {
    ChannelRow {
        id: channel.id.clone(),
        kind: match channel.kind.as_str() {
            "P" => ChannelKind::Private,
            _ => ChannelKind::Public,
        },
        name: channel.display_name.clone(),
        real_name: channel.display_name.clone(),
        purpose: channel.purpose.clone(),
        archived: channel.delete_at != 0,
        ..ChannelRow::default()
    }
}

/// A custom status to show, unless it has ended.
fn status_line(status: &CustomStatus) -> Option<StatusLine> {
    let shown = custom_status::shown(status, jiff::Timestamp::now())?;
    Some(StatusLine {
        name: shown.emoji.to_owned(),
        emoji: text::emoji(shown.emoji).unwrap_or_default().to_owned(),
        text: shown.text.to_owned(),
        // 0 is for never.
        until: shown.until.unwrap_or(0) * 1000,
    })
}

fn has_role(user: &User, role: &str) -> bool {
    user.roles.split_whitespace().any(|has| has == role)
}

/// How far someone's clock is ahead of UTC now, in seconds.
fn clock(user: &User) -> Option<i32> {
    let zone = jiff::tz::TimeZone::get(presence::time_zone(&user.timezone)?).ok()?;
    Some(zone.to_offset(jiff::Timestamp::now()).seconds())
}

/// What a file is by its extension.
fn file_kind(name: &str) -> FileKind {
    use file_kinds::FileKind as Kind;
    match Kind::of(name) {
        Some(Kind::Document) => FileKind::Document,
        Some(Kind::Spreadsheet) => FileKind::Spreadsheet,
        Some(Kind::Presentation) => FileKind::Presentation,
        Some(Kind::Image) => FileKind::Image,
        Some(Kind::Audio) => FileKind::Audio,
        Some(Kind::Video) => FileKind::Video,
        Some(Kind::Code) => FileKind::Code,
        None => FileKind::Other,
    }
}

/// What the server's admin tells everyone, in the colors they chose.
pub fn announcement(told: &Announcement) -> AdminNote {
    AdminNote {
        spans: text::linked_line(text::document(&told.text)),
        color: colors::parse(&told.color).map_or(0xf2a93b, rgb),
        text_color: colors::parse(&told.text_color).map_or(0x333333, rgb),
        can_close: told.dismissible,
    }
}

/// What a channel's admins put at its top, in a color that is one.
pub fn channel_banner((words, color): (&str, &str)) -> Option<AdminNote> {
    let color = colors::parse(color)?;
    Some(AdminNote {
        spans: text::linked_line(text::document(words)),
        color: rgb(color),
        text_color: if colors::takes_black(color) {
            0x000000
        } else {
            0xffffff
        },
        can_close: false,
    })
}

/// A color as `0xRRGGBB`.
fn rgb([r, g, b, _]: [f32; 4]) -> u32 {
    let part = |part: f32| (part * 255.).round() as u32;
    part(r) << 16 | part(g) << 8 | part(b)
}

/// What Mattermost calls it.
fn level_name(level: NotifyLevel) -> &'static str {
    match level {
        NotifyLevel::All => "all",
        NotifyLevel::Mentions => "mention",
        NotifyLevel::Nothing => "none",
    }
}

fn notify_level(level: Level) -> NotifyLevel {
    match level {
        Level::All => NotifyLevel::All,
        Level::Mention => NotifyLevel::Mentions,
        Level::None => NotifyLevel::Nothing,
    }
}

/// How far back a channel goes that hides some of its messages.
struct Reach {
    /// The oldest message, and the oldest of those shown.
    first: String,
    top: Option<String>,
    /// Pages asked for since the app last asked for one.
    pages: u8,
}

/// How people's names read, by the account's settings or else the server's.
#[derive(Default)]
struct Names {
    format: NameFormat,
    /// What the account chose, once its settings are known.
    account: Option<Option<NameFormat>>,
    server: Option<NameFormat>,
    /// The server does not let people choose.
    locked: bool,
    /// Where the phone keeps the format, so that names do not change a moment
    /// after the app opens.
    kept: Option<PathBuf>,
}

/// How the user's own name reads next to their username, whatever they chose
/// for everyone's.
fn own_name(user: &User) -> String {
    display_name_as(user, NameFormat::default())
}

impl Names {
    fn kept_at(kept: Option<PathBuf>) -> Self {
        let format = kept.as_ref().and_then(|path| std::fs::read(path).ok());
        let format = format.and_then(|text| serde_json::from_slice(&text).ok());
        Self {
            format: format.unwrap_or_default(),
            kept,
            ..Self::default()
        }
    }

    /// Follows the settings. Whether names now read differently.
    fn settle(&mut self) -> bool {
        let Some(account) = self.account else {
            return false;
        };
        let format = if self.locked {
            self.server.or(account)
        } else {
            account.or(self.server)
        };
        let before = std::mem::replace(&mut self.format, format.unwrap_or_default());
        if before == self.format {
            return false;
        }
        if let Some(path) = &self.kept
            && let Ok(text) = serde_json::to_vec(&self.format)
        {
            let _ = path.parent().map(std::fs::create_dir_all);
            let _ = std::fs::write(path, text);
        }
        true
    }

    fn of(&self, user: &User) -> String {
        display_name_as(user, self.format)
    }

    /// What to call someone in a sentence.
    fn short(&self, user: &User) -> String {
        let nickname = match self.format {
            NameFormat::NicknameFullName => user.nickname.trim(),
            _ => "",
        };
        match (nickname, user.first_name.trim()) {
            ("", first) if first.is_empty() || self.format == NameFormat::Username => self.of(user),
            ("", first) => first.to_owned(),
            (nickname, _) => nickname.to_owned(),
        }
    }
}

fn zone_request(timezone: HashMap<String, String>) -> Request {
    Request::UpdateProfile {
        patch: ProfilePatch {
            timezone: Some(Box::new(timezone)),
            ..ProfilePatch::default()
        },
    }
}
