//! The main window frame from PLAN §4.1 and DESIGN.md §4: a title bar that
//! holds navigation and the quick switcher, then the sidebar, channel view
//! and right pane.

use gpui_icons::LucideIcon;
use gpui_kit::base::{ElementExt as _, v_flex};
use gpui_kit::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, Entity, FocusHandle,
    InteractiveElement as _, IntoElement, MouseButton, NavigationDirection, ParentElement as _,
    Pixels, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task,
    WeakEntity, Window, div, prelude::FluentBuilder as _, px,
};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use crate::about::{AboutView, ServerAbout, ShowAbout};
use crate::account::{Account, AccountEvent, AccountView};
use crate::actions::{
    self, AllUnreads, BrowseChannels, ChannelInfo, CommandPalette, CreateChannel,
    DirectMessagesMenu, ExpandRightPane, FocusComposer, FocusSearch, HistoryBack, HistoryForward,
    MarkAllRead, MarkChannelRead, NextChannel, NextUnreadChannel, OpenInNewWindow, OpenSettings,
    PreviousChannel, PreviousUnreadChannel, QuickSwitcher, ReactToLastMessage, RecentMentions,
    ResetZoom, SavedMessages, Search, ShowShortcuts, ToggleRightPane, ToggleSidebar, UnreadsFilter,
    UploadFiles, ZoomIn, ZoomOut,
};
use crate::categories::CategoryDialogs;
use crate::channel::{
    ChannelCommand, ChannelModel, ChannelView, NextMessage, PrivateReply, QuoteCopy,
};
use crate::channel_settings::NotifyDefaults;
use crate::composer_draft::DraftKey;
use crate::confirm::Confirm;
use crate::crash::CrashPrompt;
use crate::dialog_layer::DialogLayer;
use crate::directory::{
    AddMembersView, BrowseView, CreateChannelView, DirectoryEvent, JoinTeamView, Like,
    NewMessageView,
};
use crate::drafts::{DraftsEvent, DraftsModel, DraftsView};
use crate::emoji_manager::EmojiManager;
use crate::fields::TextEntity as _;
use crate::file_preview::FilePreviewView;
use crate::flag::{FlagEvent, FlagView};
use crate::forward::ForwardView;
use crate::hidden_users::HiddenUsers;
use crate::integrations::IntegrationsView;
use crate::interactive_dialog::InteractiveDialogView;
use crate::later::Later as _;
use crate::links::{JoinOffer, LinkedPost};
use crate::live::{
    AccessTokens, Arrival, ChannelUpdate, CheckFailure, Live, RefusedIn, ResetStatus, Update,
};
use crate::login::{
    Answered, ErrorAt, LoginEvent, LoginModel, LoginStep, LoginView, SignInFailure, SignInMethods,
    SsoProvider,
};
use crate::memos::{Memo, MemoDialog};
use crate::messaging_help::MessagingHelpView;
use crate::nudges::{Nudge, Nudges};
use crate::palette::{CommandGroup, Palette, PaletteEvent};
use crate::paused_summary::Tally;
use crate::people_lists::{DndAllowed, OnlineWatch, Vips};
use crate::priority::Features;
use crate::profile::{FindMessages, UserProfile};
use crate::profile_editor::ProfileEditor;
use crate::right_pane::{ListedPost, RightPaneContent, RightPaneEvent, RightPaneView, SearchModel};
use crate::saved_done::SavedDone;
use crate::saved_replies::SavedReplies;
use crate::scheduled::Scheduled;
use crate::secrets::{Saved, Session};
use crate::security::SecurityView;
use crate::self_note::{SelfNote, SelfNoteEvent};
use crate::server_links::PendingPage;
use crate::settings::{
    ClockFormat, LogLevel, MENTION_LIST_PEOPLE_MAX, RIGHT_PANE_MAX, RIGHT_PANE_MIN, RemoteImages,
    SIDEBAR_MAX, SIDEBAR_MIN, SavedAccount, SettingsChanged, SettingsStore, WindowGeometry,
    ZOOM_STEP,
};
use crate::sidebar::{Category, ChannelRow, SidebarEvent, SidebarModel, SidebarView, Step};
use crate::style::{
    self, TypeStyleExt as _, ghost_icon, glyph, metrics, muted_icon, one_line, row, scaled,
};
use crate::surface::{PostEvent, PostHost as _};
use crate::switcher::{Pick, RecentThread, Switcher, SwitcherEvent};
use crate::team_members::{TeamMembersView, TeamPerson};
use crate::team_settings::TeamSettingsView;
use crate::teams::TeamsModel;
use crate::test_support::TestWindow;
use crate::threads::{ThreadsEvent, ThreadsModel, ThreadsView};
use crate::timed_mute::{MuteExpiries, MuteFor};
use crate::ui::checkbox::Checkbox;
use crate::ui::field::Field;
use crate::ui::menu::MenuState;
use crate::ui::toast::NoticeDismissal;
use crate::ui::{
    button::{Button, ButtonSize, ButtonVariant},
    dialog::{DialogHandle, dialog, dialog_popup},
    drawer::{Drawer, DrawerContent, DrawerHandle, DrawerSide},
    input::{InputEvent, InputState},
    markdown::selection_root,
    resizable::{PaneLimits, Resizable},
    select::SelectState,
    theme::{UiTheme, transition_value},
    title_bar::{TitleBar, traffic_light_inset},
    toast::{Notice, ToastPlacement, ToastState},
};
use crate::updater::UpdatePrompt;
use crate::user_groups::{GroupEditorView, UserGroups, UserGroupsEvent, UserGroupsView};
use crate::user_notes::{NoteEditor, UserNotes};
use crate::welcome::WelcomeView;
use crate::why_notified::Reason;
use crate::window_host::{WindowHost as _, show_files, show_search, update_posts};
use crate::{
    about, account, avatars, channel, chrome, clock, custom_status, dnd, edit_undo, embeds, gifs,
    held_deletes, hidden_users, idle, links, live, memos, nudges, paused_summary, popout, preview,
    profile, right_pane, saved_done, saved_replies, scheduled, secrets, selection_scope,
    send_online, settings, sidebar, t, thread_snooze, timed_mute, touch, user_notes, why_notified,
};
use jiff::{Span, Timestamp};
use layout::Layout;
use matty_api::models::{Group, Preference, User};
use matty_notify::{AppState, Badge, KeywordList, Notification, Persistent, Why};
use matty_sync::{
    ChangeSet, Command, CommandError, DownloadState, GroupChange, LinkAnswer, LinkQuery, Request,
};
use web_time::Instant;

/// Channel info loads the member list as it opens up to this many members.
pub(crate) const MEMBERS_AT_OPEN: usize = 200;

/// The longest a switch keeps the previous channel on screen while sync
/// sends the new one's posts ([`PendingOpen`]), before it shows the new
/// channel's loading rows.
const OPEN_HOLD: Duration = Duration::from_millis(150);

/// How long a landed picture waits for others before the windows redraw.
const PICTURE_REFRESH: Duration = Duration::from_millis(50);

/// A switch to a channel whose posts sync hasn't sent yet. The previous
/// channel stays on screen, header, messages and composer, rather than an
/// empty transcript for the frame or two sync takes, and the new one
/// replaces it whole in the frame its posts come in. After [`OPEN_HOLD`]
/// without them, the new channel shows its loading rows. The sidebar
/// selects the new channel at once.
struct PendingOpen {
    id: SharedString,
    /// Where the new channel's history stands, as sync said meanwhile:
    /// the view takes it with the model.
    history: Option<(bool, bool, bool)>,
    _timeout: Task<()>,
}

/// How long a spaced channel stays quiet after it notifies (#1711).
pub const NOTIFY_SPACING_MINUTES: i64 = 30;

/// The log detail choices: the setting, the picker's value and its label.
const LOG_LEVELS: [(LogLevel, &str, &str); 5] = [
    (LogLevel::Error, "error", "Errors only"),
    (LogLevel::Warn, "warn", "Warnings"),
    (LogLevel::Info, "info", "Normal"),
    (LogLevel::Debug, "debug", "Detailed"),
    (LogLevel::Trace, "trace", "Everything"),
];

/// Whether Matty can reach the server (PLAN §4.5: network errors become a
/// banner, never a dialog). Sync sets it; the window only draws it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ConnectionState {
    #[default]
    Online,
    /// A proxy in front of the server wants its authentication secret, or a
    /// newer one than Matty has.
    NeedsSecret,
    /// Trying again on its own; `attempt` counts from 1.
    Reconnecting { attempt: u32 },
    /// Gave up until asked; cached content stays usable.
    Offline,
    /// The server answers, but the account has not loaded from it; sync
    /// tries again on its own.
    LoadFailed,
    /// The credential store has not handed out the session yet, perhaps
    /// because it asks for its password first.
    Locked,
    /// The web demo's sample workspace: no server, nothing leaves the page.
    Demo,
}

impl ConnectionState {
    /// Whether what needs the server is refused, not tried.
    pub(crate) fn is_offline(&self) -> bool {
        matches!(self, Self::Offline | Self::Locked | Self::NeedsSecret)
    }
}

/// The main window's toasts, for an Undo offered from code that has no
/// window of its own, such as a menu row (#2145).
struct UndoToasts(WeakEntity<ToastState>);

impl gpui_kit::Global for UndoToasts {}

/// How long an Undo toast for a local delete stays (#2145).
pub(crate) const UNDO_DELETE: Duration = Duration::from_secs(8);

/// Says `text` in the main window with an Undo button that runs `undo`:
/// a delete that only the user's own data loses happens at once and can
/// be taken back, rather than asking first (#2145). A new one with the
/// same `id` replaces the last.
pub(crate) fn offer_undo(
    id: &'static str,
    text: SharedString,
    undo: impl Fn(&mut App) + 'static,
    cx: &mut App,
) {
    let Some(toasts) = cx
        .try_global::<UndoToasts>()
        .and_then(|toasts| toasts.0.upgrade())
    else {
        return;
    };
    toasts.update(cx, |toasts, cx| {
        toasts.push(
            id,
            Notice::new(text)
                .action(t!("undo-delete"), move |_, cx| undo(cx))
                .timeout(UNDO_DELETE),
            cx,
        );
    });
}

/// Says `text` in the main window: something failed that was asked for by
/// code with no window of its own.
#[cfg(not(any(target_family = "wasm", target_os = "ios")))]
pub(crate) fn say_error(text: SharedString, cx: &mut App) {
    let toasts = cx.try_global::<UndoToasts>();
    if let Some(toasts) = toasts.and_then(|toasts| toasts.0.upgrade()) {
        toasts.update(cx, |toasts, cx| {
            let notice = Notice::new(text.clone()).timeout(Duration::from_secs(8));
            toasts.push(format!("error.{text}"), notice, cx);
        });
    }
}

/// An announcement's words for the banner, with where its links are: the
/// banner is one line in the server's colors, so it keeps Markdown's links
/// and drops the rest of the markup.
pub(crate) fn announcement_text(text: &str) -> (String, Vec<(std::ops::Range<usize>, String)>) {
    static LINK: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"\[([^\]]+)\]\(([^)\s]+)\)|<?(https?://[^\s>]+[^\s>.,;:!?)])>?")
            .expect("a valid pattern")
    });
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut plain = String::new();
    let mut links = Vec::new();
    let mut rest = 0;
    let strip = |words: &str| words.replace("**", "").replace("__", "").replace('`', "");
    for found in LINK.captures_iter(&text) {
        let Some(whole) = found.get(0) else { continue };
        plain.push_str(&strip(&text[rest..whole.start()]));
        let (label, url) = match (found.get(1), found.get(2), found.get(3)) {
            (Some(label), Some(url), _) => (strip(label.as_str()), url.as_str()),
            (_, _, Some(url)) => (url.as_str().to_string(), url.as_str()),
            _ => continue,
        };
        let begin = plain.len();
        plain.push_str(&label);
        links.push((begin..plain.len(), url.to_string()));
        rest = whole.end();
    }
    plain.push_str(&strip(&text[rest..]));
    (plain, links)
}

/// How long the connection stays lost before the banner says so. A
/// network change (sleep, Wi-Fi, VPN) drops the socket several times a day,
/// and sync is usually back within a second or two; a banner for that only
/// slides down and straight back up. Five seconds covers those and the
/// first quick retries, while a real outage still shows soon. Mattermost's
/// web app waits longer still: its "Please check connection" bar shows only
/// after seven failed reconnects in a row.
const RECONNECTING_GRACE: Duration = Duration::from_secs(5);
/// Offline is the system saying there is no network, not a retry in
/// progress, so it shows sooner; the grace only rides out a change of
/// network that briefly reports none.
const OFFLINE_GRACE: Duration = Duration::from_millis(1500);
/// Once open, the banner stays at least this long, so it never flashes.
const BANNER_SHOWN_AT_LEAST: Duration = Duration::from_secs(1);

/// How long `state` lasts before the banner shows it.
fn banner_grace(state: &ConnectionState) -> Duration {
    match state {
        ConnectionState::Online | ConnectionState::Demo => Duration::ZERO,
        ConnectionState::Offline | ConnectionState::Locked | ConnectionState::NeedsSecret => {
            OFFLINE_GRACE
        }
        ConnectionState::Reconnecting { .. } | ConnectionState::LoadFailed => RECONNECTING_GRACE,
    }
}

/// What the connection banner says for `state`, and whether it is the
/// offline one (with Retry now); `None` when online (#162). The messages
/// waiting to send follow it as a link to their list (#195, #2158).
fn banner_text(state: &ConnectionState) -> Option<(SharedString, bool)> {
    let (text, offline): (SharedString, bool) = match state {
        ConnectionState::Online => return None,
        ConnectionState::Reconnecting { attempt } if *attempt <= 1 => {
            ("Connection lost. Reconnecting…".into(), false)
        }
        ConnectionState::Reconnecting { attempt } => (
            format!("Connection lost. Reconnecting (attempt {attempt})…").into(),
            false,
        ),
        ConnectionState::Offline => (
            "You're offline. Matty shows what it has and sends when you're back.".into(),
            true,
        ),
        ConnectionState::LoadFailed => (t!("offline-load-failed"), true),
        ConnectionState::Locked => (t!("offline-locked"), false),
        ConnectionState::NeedsSecret => (t!("offline-needs-secret"), true),
        ConnectionState::Demo if cfg!(target_family = "wasm") => (
            "This is a demo workspace with sample data. Nothing you do here leaves your browser."
                .into(),
            false,
        ),
        ConnectionState::Demo => (
            "This is a demo workspace with sample data. Nothing you do here leaves this device."
                .into(),
            false,
        ),
    };
    Some((text, offline))
}

/// `chat.example.com` from `https://chat.example.com`.
fn host(url: &str) -> String {
    url.split_once("://")
        .map_or(url, |(_, rest)| rest)
        .to_string()
}

/// How long the open channel waits after a post before it checks whether
/// the user saw it (#145).
const VIEW_DEBOUNCE: Duration = Duration::from_secs(1);
/// How long "Only notify me from here" lasts (#1898).
const NOTIFY_ONLY: Duration = Duration::from_secs(60 * 60);

/// What decides whether the open channel counts as viewed (#145).
#[derive(Clone, Copy, Debug)]
struct Seen {
    /// A Matty window has focus.
    focused: bool,
    /// The channel is on screen, not Threads or Drafts.
    channel_shown: bool,
    /// A drawer or a blocking dialog covers the channel.
    covered: bool,
    /// The list is at its newest post.
    at_newest: bool,
    /// The sidebar marks the channel unread.
    unread: bool,
    /// The user marked it unread and has not left it since.
    kept_unread: bool,
}

impl Seen {
    fn views(self) -> bool {
        self.unread && !self.kept_unread && self.shows_channel() && self.at_newest
    }

    /// The user can see the channel: focused, on screen and uncovered.
    fn shows_channel(self) -> bool {
        self.focused && self.channel_shown && !self.covered
    }
}

/// The width gpuicn's Resizable handle takes in the layout (its 1px line;
/// its hit area lies over the panes), counted when turning the persisted
/// right-pane width into the channel width the split wants.
const SPLIT_HANDLE: f32 = 1.;
/// The text size presets the Preferences sheet offers, within the
/// 0.8–1.5 range settings accept.
const TEXT_SIZES: &[(&str, f32)] = &[
    ("small", 0.9),
    ("default", 1.),
    ("large", 1.15),
    ("larger", 1.3),
];

/// The server the preview's links point at, as its Copy link writes them.
pub(crate) const PREVIEW_SERVER: &str = "https://chat.example.com";

/// What a toast's Retry button runs.
type Retry = Box<dyn Fn(&mut Window, &mut App)>;

/// How long a dialog waits for the menu or switcher it was picked in to
/// close and hand focus back.
const MENU_CLOSED: Duration = Duration::from_millis(200);

/// Takes what was typed in a Settings text field.
type SaveField = fn(&mut MainWindow, &mut Window, &mut Context<MainWindow>);

mod app_badge;
mod background;
#[cfg(not(target_family = "wasm"))]
mod calls;
pub(crate) use background::start_early;
#[cfg(test)]
mod dialog_focus_tests;
mod drafts;
mod font_menus;
mod host;
mod layout;
#[cfg(test)]
mod link_tests;
mod open_items;
mod other_servers;
mod outbox;
#[cfg(test)]
mod popout_tests;
mod popouts;
mod priority;
mod quick_switch;
mod recent_notifications;
#[cfg(test)]
mod redraw_tests;
mod servers;
pub(crate) mod settings_pages;
mod settings_view;
#[cfg(test)]
mod sharing_tests;
mod slash;
pub(crate) mod sounds;
mod split;
mod sso;
#[cfg(test)]
mod state_tests;
mod style_editor;
mod style_library;
mod style_preview;
#[cfg(test)]
mod switch_tests;
#[cfg(target_os = "windows")]
mod taskbar;
mod teams;
mod terms;
#[cfg(test)]
mod thread_unread_tests;
mod triage;
#[cfg(test)]
mod upload_tests;
#[cfg(test)]
mod urgent_words_tests;
#[cfg(target_os = "windows")]
pub(crate) mod window_geometry;

/// The user's message on its way to another channel or thread (#1794,
/// #1895), deleted once its copy is sent.
struct MovingMine {
    pending: String,
    original: SharedString,
    channel: SharedString,
    root: Option<SharedString>,
}

/// A thread the user is about to move, once the switcher picked where.
#[derive(Clone, Debug)]
struct MoveThread {
    post: SharedString,
    to: SharedString,
    /// The destination's sidebar name.
    name: SharedString,
    /// Either side is private or a conversation, so who can read it
    /// changes.
    access_changes: bool,
}

pub struct MainWindow {
    settings: Entity<SettingsStore>,
    /// Shown until a session exists; sync replaces it with the workspace.
    login: Option<Entity<LoginView>>,
    /// The shown server's session expired behind Add server's card, which
    /// asks to sign in to it again once cancelled.
    expired_behind_card: bool,
    sidebar: Entity<SidebarView>,
    channel: Entity<ChannelView>,
    switcher: Entity<Switcher>,
    /// The command palette (Cmd/Ctrl+Shift+P).
    palette: Entity<Palette>,
    /// Unmutes the channel whose timed mute ends first, when it does.
    mute_timer: Option<Task<()>>,
    /// Looks for messages still waiting for a reply (#1525).
    nudge_timer: Option<Task<()>>,
    /// When the connection last dropped: replies in a gap reach the
    /// store by catch-up, not as arrivals, so they cannot cancel nudges.
    connection_lost_ms: i64,
    right_pane: Entity<RightPaneView>,
    /// The title bar avatar and its menu: presence, status, sign out.
    account: Entity<AccountView>,
    focus: FocusHandle,
    /// The channel the sidebar selected; the channel view follows it.
    selected_channel: Option<SharedString>,
    /// The title the window last got, for the taskbar, the Window menu and
    /// window switchers.
    window_title: SharedString,
    /// Cmd+Shift+D hides the sidebar for this session.
    sidebar_visible: bool,
    /// The pinned sidebar stepped aside this frame so the right pane docks
    /// beside the channel (#2161).
    sidebar_aside: bool,
    /// The user brought the sidebar back while it stepped aside; it stays
    /// until the right pane closes.
    keep_sidebar: bool,
    /// Focus mode (#1602): whether the sidebar and the right pane were
    /// open before it hid them, to bring them back.
    focus_saved: Option<(bool, bool)>,
    dialogs: Option<Entity<DialogLayer<Self>>>,
    /// Settings, while open (#732).
    settings_host: settings_view::SettingsHost,
    /// Something covered the transcripts last frame (#2164).
    was_covered: bool,
    /// This window, for what Settings' pages do in it.
    window_handle: gpui_kit::AnyWindowHandle,
    /// The cache limit last sent to sync.
    cache_limit_sent: Option<u32>,
    /// Preferences' field for a new mention keyword, added on Enter or
    /// when the field loses focus (#192).
    keywords: Entity<InputState>,
    /// Preferences' field for a new highlight-only keyword (#192).
    highlight_keywords: Entity<InputState>,
    /// Preferences' field for a new muted word (#1493).
    muted_words: Entity<InputState>,
    /// Preferences' field for a new urgent word (#2047).
    urgent_words: Entity<InputState>,
    /// The field that adds an issue-key link rule (#1507).
    link_rules: Entity<InputState>,
    category_rules: Entity<InputState>,
    /// Settings > Messages > Mention lists' field (#1693).
    mention_lists: Entity<InputState>,
    /// The automatic reply's message (#969).
    auto_reply: Entity<InputState>,
    /// Settings' "My meeting link" field (#1739).
    meeting_link: Entity<InputState>,
    issue_link: Entity<InputState>,
    /// The two links above as last saved.
    saved_links: [String; 2],
    /// The server takes `highlight_keys`: it is licensed (#192).
    highlight_keys: bool,
    /// Preferences' interface and code font menus (#706).
    ui_font: Entity<SelectState>,
    code_font: Entity<SelectState>,
    /// Why the last font file could not be added.
    font_error: Option<SharedString>,
    /// The user's `notify_props` as the server last sent them.
    notify_props: Option<HashMap<String, String>>,
    /// The server was told this device's time zone this session (#1016).
    zone_checked: bool,
    /// The shown server's account came from the server, not only the cache.
    account_loaded: bool,
    /// A test notification was asked for this session.
    test_notification_sent: bool,
    /// Whether the user may choose collapsed reply threads, and whether
    /// they are on (#157).
    collapsed_threads: Option<(bool, bool)>,
    /// The account has its own `name_format`, so the server's default
    /// (`TeammateNameDisplay`) does not apply unless the server locks it.
    account_chose_names: bool,
    /// Where notifications go on this platform (#141).
    notifier: Box<dyn matty_notify::Notifier>,
    #[cfg(target_os = "windows")]
    taskbar_badge: Option<taskbar::TaskbarBadge>,
    /// What the dock badge shows now (#141); `None` until the first one
    /// goes out.
    badge: Option<Badge>,
    /// The tray tooltip's lines on what makes up the badge's count.
    badge_detail: String,
    /// The notifications on screen, to withdraw once read.
    shown_notifications: app_badge::ShownNotifications,
    /// The Browse channels dialog, opened from the sidebar's plus menu.
    browse: Entity<BrowseView>,
    /// The Join a team dialog (#745), and the team joined that the window
    /// shows once it is in the team list.
    join_team_view: Entity<JoinTeamView>,
    /// Invite people to a team (#962), and the team it is open for.
    team_invite_view: Entity<AddMembersView>,
    inviting_team: Option<SharedString>,
    team_settings: Entity<TeamSettingsView>,
    integrations: Entity<IntegrationsView>,
    file_preview: Entity<FilePreviewView>,
    about: Entity<AboutView>,
    crash_prompt: Entity<CrashPrompt>,
    messaging_help: Entity<MessagingHelpView>,
    welcome: Entity<WelcomeView>,
    team_members: Entity<TeamMembersView>,
    user_groups: Entity<UserGroupsView>,
    group_editor: Entity<GroupEditorView>,
    joining: Option<SharedString>,
    /// "Leave {team}?" from a team tab's menu, for the team in `leaving`.
    leave_team_dialog: DialogHandle,
    /// The shown server's authentication secret, from the banner.
    secret_dialog: DialogHandle,
    secret_field: settings_view::NameField,
    leaving: Option<(SharedString, SharedString)>,
    new_message: Entity<NewMessageView>,
    create_channel: Entity<CreateChannelView>,
    /// Name, rename and delete dialogs for sidebar categories (#208).
    categories: Entity<CategoryDialogs>,
    /// "Edit profile…" from the account menu (#212).
    profile_editor: Entity<ProfileEditor>,
    /// "Security…" (#964).
    security: Entity<SecurityView>,
    emoji_manager: Entity<EmojiManager>,
    /// Channels joined from Browse while in preview, so they open with an
    /// empty transcript until sync owns joining.
    joined: Vec<ChannelModel>,
    /// Inactive demo conversations. The channel view owns the active one.
    preview_history: HashMap<SharedString, Rc<ChannelModel>>,
    /// The teams and saved servers, behind the sidebar header's switcher.
    teams_model: Entity<TeamsModel>,
    /// Where the user last was in each team they left, by its sidebar id,
    /// to go back there when they switch back (#89).
    team_places: HashMap<SharedString, SharedString>,
    /// Holds threads, search results and the other right-pane views.
    right_pane_open: bool,
    /// Threads opened in the right pane, newest first, as (channel, root),
    /// for Reopen closed thread (#1632).
    recent_threads: Vec<RecentThread>,
    /// Direct messages closed this session, oldest first, by the other
    /// person's id and name (#1736).
    recently_closed: Vec<(SharedString, SharedString)>,
    /// A channel made with "New channel like this" (#1688), by its URL
    /// handle, waiting for its sidebar row to get the header and category.
    pending_like: Option<(SharedString, Like)>,
    /// The channel view whose "Send here and to…" the switcher picks for.
    also_from: Option<WeakEntity<ChannelView>>,
    /// The view whose channel's info the right pane shows: a second pane's
    /// or a pop-out's, or the main one.
    info_from: Option<WeakEntity<ChannelView>>,
    /// Notifications shown this session, newest first (#1635).
    recent_notified: std::collections::VecDeque<recent_notifications::Recent>,
    /// When each spaced channel last notified (Unix ms), in memory only
    /// (#1711).
    last_notified: HashMap<String, i64>,
    /// Mentions notified this session, for the reminder about those still
    /// unanswered (#1691).
    unanswered: Vec<recent_notifications::Unanswered>,
    mention_timer: Option<Task<()>>,
    recent_dialog: Option<(Entity<recent_notifications::RecentDialog>, Subscription)>,
    /// The open right pane takes the channel's place instead of sitting
    /// beside it (Expand, Cmd/Ctrl+Shift+.), until it closes.
    right_pane_expanded: bool,
    /// In a narrow window the right pane is this drawer over the channel;
    /// `right_drawer_shown` says whether the handle was opened for the
    /// current `right_pane_open`, so a dismissal from the drawer (Escape,
    /// the backdrop) closes the pane too.
    right_drawer: DrawerHandle,
    right_drawer_shown: bool,
    /// In a narrow window the sidebar is this drawer from the left edge,
    /// opened from the title bar or Cmd/Ctrl+Shift+D and closed by picking a
    /// channel.
    sidebar_drawer: DrawerHandle,
    sidebar_drawer_open: bool,
    /// The hidden sidebar slid in over the content from the left edge
    /// (spec §3), what the pointer rests on that keeps it there, and the
    /// pending slide out after the pointer left them all.
    sidebar_peek: bool,
    peek_hover: PeekHover,
    peek_hide: Option<Task<()>>,
    sidebar_drawer_shown: bool,
    /// The Threads view stands in for the channel while the sidebar's
    /// Threads row is chosen.
    threads: Entity<ThreadsView>,
    /// The notification queue, mounted once above the page (PLAN §4.5:
    /// results and failures of background work are toasts, never dialogs).
    toasts: Entity<ToastState>,
    /// Where those at the top of the window start.
    toasts_top: Rc<Cell<Pixels>>,
    /// An integration's interactive dialog (#211).
    interactive_dialog: Entity<InteractiveDialogView>,
    /// Update checks and the "Restart to update" toast (#180).
    updater: Entity<UpdatePrompt>,
    threads_open: bool,
    drafts: Entity<DraftsView>,
    drafts_open: bool,
    connection: ConnectionState,
    /// What the connection banner shows: `connection`, once it has been lost
    /// for a grace period (`banner_grace`), and `Online` while the banner is
    /// closed. Only the banner waits; everything else follows `connection`.
    banner: ConnectionState,
    /// What the banner last said, kept while it slides away after reconnecting.
    banner_last: ConnectionState,
    /// Since when the connection has been lost, for the banner's grace.
    lost_at: Option<Instant>,
    /// When the banner opened, so it stays at least `BANNER_SHOWN_AT_LEAST`.
    banner_at: Option<Instant>,
    /// Opens or closes the banner when its grace or its minimum time is up.
    banner_timer: Option<Task<()>>,
    /// Messages waiting to send, for the banner (#195).
    queued: usize,
    /// Every unsent message, oldest first, for the banner's list (#2158).
    outbox: Vec<matty_sync::Outgoing>,
    outbox_menu: Entity<MenuState>,
    /// The system console's announcement banner, when an admin set one.
    announcement: Option<matty_api::capabilities::Announcement>,
    /// The banner text the user closed, so it stays closed until an admin
    /// changes it.
    announcement_closed: Option<String>,
    /// The file whose public link this window asked for, to copy when it
    /// comes; another window's ask leaves the clipboard alone.
    asked_public_link: Option<SharedString>,
    /// The panes waiting on a PDF this window fetches for its viewer.
    pdf_waiters: Vec<crate::window_host::PdfWaiter>,
    /// Channels opened in order, for Back and Forward; `history_at` is the
    /// one shown now.
    history: Vec<SharedString>,
    history_at: usize,
    /// The sync engine, once there is an account to show.
    live: Option<Live>,
    _live_task: Option<Task<()>>,
    /// A switch waiting for the new channel's posts.
    pending_open: Option<PendingOpen>,
    /// Reads the computer's idle time and tells the servers, for their
    /// automatic Away.
    _idle_task: Option<Task<()>>,
    /// What the servers heard of the user being at the computer, from the
    /// idle time and from input in Matty.
    presence: Rc<RefCell<crate::idle::Presence>>,
    /// Notes key presses in any of Matty's windows for `presence`.
    _keys_seen: Subscription,
    /// What Do not disturb or quiet hours held back, summed up when they
    /// end (#1509), and the timer that looks for the end.
    paused: Tally,
    /// Quiet hours showing Do not disturb (#1816): whether they are, and
    /// the presence they replaced, which comes back when they end.
    quiet_dnd: (bool, Option<crate::sidebar::Presence>),
    /// Who got the automatic answer while on Do not disturb, by the
    /// period's end (#2041).
    dnd_answered: HashSet<(Option<i64>, String)>,
    /// What notified while the computer sat idle (#1795), summed up when
    /// the user is back.
    away: Tally,
    /// The computer has been idle at least [`crate::idle::SUMMARY_AFTER`].
    long_idle: bool,
    _paused_task: Task<()>,
    /// Every saved server's sync, the shown one's included (#206).
    watches: background::Watches,
    /// Settings' menus of this computer's sound devices.
    #[cfg(not(target_family = "wasm"))]
    call_devices: calls::DeviceMenus,
    /// The signed-out account's database and media folder, deleted once
    /// sync has ended the session (#160).
    forget: Option<(PathBuf, Option<PathBuf>)>,
    /// Clears typing notices as they run out.
    _typing_task: Option<Task<()>>,
    /// Views the open channel a moment after a post arrives in it, if the
    /// user can see it then (#145).
    _view_task: Option<Task<()>>,
    /// The thread the user saw when the window last looked
    /// ([`Self::seen_thread`]).
    thread_seen: Option<SharedString>,
    /// The right pane's thread, once marked unread from inside: it stays
    /// unread until the user opens it again (#1869).
    thread_left_unread: Option<SharedString>,
    /// Ends "Only notify me from here" when its hour is up (#1898).
    _notify_only_task: Option<Task<()>>,
    /// Urgent posts whose notification repeats until read or
    /// acknowledged (#220).
    persistent: Persistent,
    _persistent_task: Option<Task<()>>,
    /// The open channel the user marked unread: it is not viewed again
    /// until they switch away and back (#146).
    kept_unread: Option<SharedString>,
    /// The open channel waiting for the user to reach its newest message
    /// before it is read (#1897).
    reading_down: Option<SharedString>,
    /// The channel Alt+Shift+Up/Down last reached: while it is open,
    /// Escape reads it and moves on to the next unread (#223).
    triaging: Option<SharedString>,
    /// Where the unread steps have been, by team, while it stays unread:
    /// each is visited once before the walk moves on to other teams.
    triage_walk: Vec<(Option<SharedString>, SharedString)>,
    /// Triage moved to another server: its first (or last) unread channel
    /// opens once its sidebar is here (#223).
    triage_on_load: Option<Step>,
    /// The server the sign-in card checked, for its next step.
    login_server: Option<String>,
    /// The authentication secret that server let Matty through with.
    login_secret: Option<String>,
    /// The browser sign-in the card waits on (#75).
    sso: Option<sso::PendingSso>,
    /// The sign-in the server is answering; dropping it cancels.
    signing_in: Option<Task<()>>,
    /// Split view's second pane and which pane has focus (#222).
    split: split::Split,
    /// Guards the sidebar observer so hover/scroll notifies skip TalkedAt and next_unread.
    last_sidebar_version: u64,
    /// The redraw that shows the pictures landed since the last one.
    picture_refresh: Option<Task<()>>,
    /// The link sync is finding, with the permalink's post (#85, #103).
    link_asked: Option<(LinkQuery, Option<SharedString>)>,
    /// The people a group-message link named while sync looks for the
    /// conversation by name; a new one opens with them when the server has
    /// none (#2458).
    group_link: Option<Vec<String>>,
    /// The team whose public channels `~` asked for (Browse's list).
    others_asked: Option<SharedString>,
    /// A link to a server being added, opened once signed in (#206).
    pending_page: Option<PendingPage>,
    /// A link that came before the server's teams were known, as one
    /// does at a cold launch, with `go_to_link`'s `external`: it opens
    /// once they are, as it would have (#2458).
    pending_link: Option<(String, bool)>,
    /// The web build's address named a channel at load or on Back: it
    /// opens once the server's teams are known.
    web_path: Option<String>,
    /// The join prompt for a link to a public channel the user is not in.
    link_join: DialogHandle,
    /// "Forward to …" with an optional comment, once the switcher picked
    /// where (#213).
    forward: Entity<ForwardView>,
    /// The other picked messages a forward started from Select messages
    /// carries (#1783), until the switcher picks where.
    forward_more: Vec<SharedString>,
    /// The private note editor a profile card opens (#1494).
    note_editor: Entity<NoteEditor>,
    /// "Note to self" (#1534).
    self_note: Entity<SelfNote>,
    /// "Remind me in a while" (#1700).
    memo: Entity<MemoDialog>,
    memo_timer: Option<Task<()>>,
    /// Looks each few minutes for saved messages due today (#1744).
    due_timer: Option<Task<()>>,
    /// "Quarantine for Review": a reason and a comment for the content
    /// reviewers.
    flag: Entity<FlagView>,
    /// "Delete Message Now?" for a burn-on-read post, and which post and
    /// whether it is the user's own.
    burn_dialog: DialogHandle,
    /// "Mark all messages as read?" before Shift+Esc clears the team,
    /// and its "Don't ask me again" box.
    mark_all_dialog: DialogHandle,
    /// "Close read conversations" asks first (#1560): these rows.
    close_read_dialog: DialogHandle,
    closing_read: Vec<SharedString>,
    /// Set by Undo on "Removed from saved" (#1572).
    resaving: Option<Resaving>,
    /// Drafts the Drafts view deleted, for its Undo (#1570), until the
    /// toast goes.
    deleted_drafts: Vec<(DraftKey, crate::composer_draft::Kept)>,
    /// The drafts a composer on screen holds: the sidebar marks them only
    /// once the user moves away (see `shown_drafts`).
    shown_drafts: HashSet<DraftKey>,
    _deleted_drafts_task: Option<Task<()>>,
    mark_all_quiet: bool,
    /// Asks at sign-in whether to leave a status set by hand.
    reset_dialog: DialogHandle,
    reset_from: crate::sidebar::Presence,
    reset_quiet: bool,
    burning: Option<(SharedString, bool)>,
    /// "Move thread to …?", for the post and the channel the switcher
    /// picked, with that channel's name and whether access changes.
    move_thread_dialog: DialogHandle,
    /// The server's custom terms of service, until the user accepts them.
    terms: Option<terms::PendingTerms>,
    /// The server requires multi-factor authentication, which the user
    /// has not turned on yet (#1284).
    mfa_setup: bool,
    moving: Option<MoveThread>,
    /// Moves waiting for their copy to send: the copy's pending id, the
    /// original, its new channel, and the thread it went into (#1895).
    moving_mine: Vec<MovingMine>,
    link_join_offer: Option<JoinOffer>,
    /// A permalink's post to show once its channel, just joined, opens.
    link_jump: Option<(SharedString, LinkedPost)>,
    sidebar_shown: bool,
}

/// Whether notifications quote what was written: never while the screen is
/// shared.
fn shows_text(cx: &App) -> bool {
    settings::get(cx).notification_text && !user_notes::sharing(cx)
}

/// How long until what is due at `next` (ms) is looked at: at most 20
/// seconds, since a sleeping computer stops timers but not the clock, and
/// at least one, since something held back stays due.
fn look_again(next: i64) -> Duration {
    Duration::from_millis((next - channel::now_ms()).clamp(1_000, 20_000) as u64)
}

impl MainWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        channel::install_copy_sources(cx);
        let settings = SettingsStore::global(cx);
        cx.observe_window_appearance(window, |_, window, cx| crate::apply_theme(window, cx))
            .detach();
        cx.subscribe_in(
            &settings,
            window,
            |this, store, _: &SettingsChanged, window, cx| {
                crate::apply_theme(window, cx);
                this.send_cache_limit(cx);
                this.refresh_servers(cx);
                // A server signed out of leaves an open About Matty.
                this.refresh_about(cx);
                this.update_badge(cx);
                this.notifier
                    .set_sound_style(store.read(cx).get().sound_style());
                let settings = store.read(cx).get();
                if let Some(live) = this.live.as_mut() {
                    for update in live.follow_settings(settings) {
                        this.apply_update(update, window, cx);
                    }
                } else if preview::enabled() {
                    let images = cx.global::<crate::remote_images::RemoteImages>();
                    images.set_ask_first(settings.load_remote_images == RemoteImages::Ask);
                    images.set_trusted(&settings.image_sites);
                }
                this.refill_links(window, cx);
                cx.notify();
            },
        )
        .detach();
        cx.observe_window_bounds(window, |this, window, cx| this.remember_bounds(window, cx))
            .detach();
        // The GIF picker's searches go to this window's sync (#958).
        let gif_search = crate::gifs::GifSearch::global(cx);
        cx.subscribe(&gif_search, |this, _, ask: &crate::gifs::Ask, _| {
            this.send(Command::SearchGifs {
                query: ask.query.clone(),
                offset: ask.offset,
                // Matty speaks English only so far.
                lang: "en".into(),
            });
        })
        .detach();
        // Coming back to the window views the open channel if its newest
        // posts are on screen (#145).
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.view_if_seen(window, cx);
                // Back from System Settings or the Finder, the Links page
                // reads the default browser and the installed ones again
                // (#2458).
                if crate::browser::matty_takes_web_links() {
                    crate::browser::refresh();
                    cx.notify();
                }
            }
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // Closing a menu, popover or the channel that held focus leaves
        // nothing focused, and then no MainWindow shortcut (Cmd+, and the
        // rest) reaches the window until a click on a field. The window
        // takes focus back instead, as Zed's workspace does.
        // In a dialog, whatever is left around it takes it, so Escape and Tab
        // still reach the dialog: a button may go with its row, removed or
        // scrolled out of sight.
        cx.on_focus_lost(window, |this: &mut Self, window, cx| {
            let around = window.focus_lost_restore_target(cx);
            let around = around.filter(|_| this.dialog_open(cx));
            let target = around.unwrap_or_else(|| this.focus.clone());
            crate::dialog_layer::focus_lost(&target, window, cx);
        })
        .detach();
        #[cfg(target_family = "wasm")]
        {
            // Files dropped or pasted in the browser go to the reply box
            // when it has the caret, else to the channel's.
            let incoming = crate::web_files::incoming();
            cx.spawn_in(window, async move |this, cx| {
                while let Ok(files) = incoming.recv().await {
                    let added = this.update_in(cx, |this, window, cx| {
                        if this.right_pane.read(cx).reply_focused(window, cx) {
                            this.right_pane
                                .update(cx, |pane, cx| pane.add_sources(files, cx));
                        } else {
                            this.channel.update(cx, |channel, cx| {
                                channel.add_sources(files, cx);
                            });
                        }
                    });
                    if added.is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        #[cfg(target_family = "wasm")]
        {
            // Back, Forward or an edited address open the channel it names.
            let changes = crate::web_route::changes();
            cx.spawn_in(window, async move |this, cx| {
                while let Ok(path) = changes.recv().await {
                    let opened = this.update_in(cx, |this, window, cx| {
                        this.web_path = Some(path);
                        this.open_pending_page(window, cx);
                    });
                    if opened.is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        // The system close button and `CloseWindow` below use the same policy.
        window.on_window_should_close(cx, |window, cx| !crate::keep_running_on_close(window, cx));
        if preview::enabled() {
            // Nothing to fetch in preview: its cards bring their images,
            // and "Ask" shows the placeholders (#159).
            let ask = settings.read(cx).get().load_remote_images == RemoteImages::Ask;
            cx.set_global(crate::remote_images::RemoteImages::new(
                Rc::new(|_: &str| {}),
                ask,
            ));
            cx.set_global(SavedReplies::new(Rc::new(|_, _, _: &mut App| {})));
            saved_replies::load(&preview::saved_replies(), cx);
            // Marks last as long as the window does.
            cx.set_global(SavedDone::new(Rc::new(|_, _, _: &mut App| {})));
        }
        let model = if preview::enabled() {
            preview::sidebar()
        } else {
            SidebarModel::loading()
        };
        let selected_channel = model.selected.clone();
        let switcher = cx.new(|cx| Switcher::new(&model, window, cx));
        cx.subscribe_in(
            &switcher,
            window,
            |this, _, event: &SwitcherEvent, window, cx| this.on_switcher_event(event, window, cx),
        )
        .detach();
        let palette = cx.new(|cx| Palette::new(window, cx));
        cx.subscribe_in(
            &palette,
            window,
            |this, palette, event: &PaletteEvent, window, cx| {
                let PaletteEvent::Run(label) = event;
                this.run_from_palette(label, palette.read(cx).origin(), window, cx);
            },
        )
        .detach();
        let directory: Arc<[_]> = model.rows().cloned().collect();
        let sidebar = cx.new(|cx| {
            let mut sidebar = SidebarView::new("Matty", model, cx);
            if preview::enabled() {
                sidebar.set_typing(preview::sidebar_typing(), cx);
            }
            sidebar
        });
        let initial = selected_channel
            .as_deref()
            .filter(|_| preview::enabled())
            .and_then(preview::channel);
        // The display name comes from the session once sync owns it.
        let me = if preview::enabled() { "Arya" } else { "You" };
        if preview::enabled() {
            preview::seed_drafts(cx);
            if preview::seed_theme(cx) {
                crate::apply_theme(window, cx);
            }
        }
        let channel = cx.new(|cx| ChannelView::new(initial, me, window, cx));
        channel.update(cx, |channel, _| channel.set_directory(directory.clone()));
        let right_pane = cx.new(|cx| {
            let mut pane = RightPaneView::new(me, window, cx);
            pane.set_directory(directory.clone());
            pane
        });
        if preview::enabled() {
            crate::attachments::allow_svgs(true);
            cx.set_global(Features::all());
            cx.set_global(Scheduled(preview::scheduled()));
            cx.set_global(preview::avatars());
            preview::share_pictures(cx);
            #[cfg(not(target_family = "wasm"))]
            preview::seed_calls(cx);
            cx.set_global(preview::downloads());
        }
        let account = cx.new(|cx| AccountView::new(preview::account(), window, cx));
        let browse = cx.new(|cx| BrowseView::new("Matty", window, cx));
        if preview::enabled() {
            browse.update(cx, |browse, cx| {
                browse.set_channels(preview::directory(), cx)
            });
        }
        let join_team_view = cx.new(|cx| JoinTeamView::new(window, cx));
        cx.subscribe_in(&join_team_view, window, Self::on_join_team_event)
            .detach();
        let team_invite_view = cx.new(|cx| AddMembersView::new(window, cx));
        cx.subscribe_in(&team_invite_view, window, Self::on_team_invite_event)
            .detach();
        let team_settings = cx.new(|cx| TeamSettingsView::new(window, cx));
        let file_preview = cx.new(|_| FilePreviewView::new());
        let about = cx.new(|_| AboutView::new());
        let crash_prompt = cx.new(|cx| CrashPrompt::new(window, cx));
        let messaging_help = cx.new(|_| MessagingHelpView::new());
        let welcome = cx.new(|_| WelcomeView::new());
        Self::relay(&team_settings, cx);
        let team_members = cx.new(|cx| TeamMembersView::new(window, cx));
        cx.subscribe_in(&team_members, window, Self::on_team_members_event)
            .detach();
        Self::relay(&team_members, cx);
        let user_groups = cx.new(|cx| UserGroupsView::new(window, cx));
        cx.subscribe_in(
            &user_groups,
            window,
            |this, _, event: &UserGroupsEvent, window, cx| match event {
                UserGroupsEvent::Open(group) => this.open_group(group.clone(), window, cx),
                UserGroupsEvent::Create => this.edit_group(None, Vec::new(), window, cx),
                UserGroupsEvent::Restore(group_id) => {
                    this.send(Request::ChangeGroup(GroupChange::Restore {
                        group_id: group_id.clone(),
                    }));
                }
                UserGroupsEvent::Membership { group_id, join } => {
                    if let Some(live) = &this.live {
                        let group_id = group_id.clone();
                        let user_ids = vec![live.my_id().to_owned()];
                        live.send(Request::ChangeGroup(if *join {
                            GroupChange::AddMembers { group_id, user_ids }
                        } else {
                            GroupChange::RemoveMembers { group_id, user_ids }
                        }));
                    }
                }
            },
        )
        .detach();
        let group_editor = cx.new(|cx| GroupEditorView::new(window, cx));
        cx.subscribe_in(
            &group_editor,
            window,
            |this, editor, request: &Request, window, cx| {
                // Offline, the editor opens again with what was changed.
                let action = match request {
                    Request::ChangeGroup(GroupChange::Create { .. }) => "create a group", // i18n-ignore
                    _ => "change a group", // i18n-ignore
                };
                if this.refused_offline(action, cx) {
                    let handle = editor.read(cx).handle.clone();
                    return handle.open(window, cx);
                }
                this.send(request.clone());
            },
        )
        .detach();
        let integrations = cx.new(|cx| IntegrationsView::new(window, cx));
        Self::relay(&integrations, cx);
        let new_message = cx.new(|cx| NewMessageView::new(window, cx));
        if preview::enabled() {
            new_message.update(cx, |view, cx| view.set_profiles(preview::profiles(), cx));
        }
        let create_channel = cx.new(|cx| CreateChannelView::new(window, cx));
        let categories = cx.new(|cx| CategoryDialogs::new(window, cx));
        cx.subscribe(
            &categories,
            |this, _, event: &crate::categories::CategoryEvent, _| {
                this.category_changed(event);
            },
        )
        .detach();
        let emoji_manager = cx.new(|cx| EmojiManager::new(window, cx));
        Self::relay(&emoji_manager, cx);
        let profile_editor = cx.new(|cx| ProfileEditor::new(window, cx));
        let security = cx.new(|cx| SecurityView::new(window, cx));
        Self::relay(&security, cx);
        Self::relay(&profile_editor, cx);
        cx.subscribe(
            &profile_editor,
            |this, _, saved: &crate::profile_editor::AttributesSaved, _| {
                if let Some(live) = &this.live {
                    live.own_profile_attributes(Some(saved.0.clone()));
                }
            },
        )
        .detach();
        let teams_model = cx.new(|cx| {
            // Sync fills the teams once it has them (#89).
            let teams = if preview::enabled() {
                preview::teams()
            } else {
                Vec::new()
            };
            let current = teams.first().map(|team| team.id.clone());
            TeamsModel::new(teams, current, cx)
        });
        cx.subscribe_in(&teams_model, window, Self::on_teams_event)
            .detach();
        sidebar.update(cx, |sidebar, cx| {
            sidebar.set_switcher(teams_model.clone(), cx);
            sidebar.set_account(account.clone(), cx);
        });
        cx.subscribe_in(&browse, window, Self::on_directory_event)
            .detach();
        cx.subscribe_in(&new_message, window, Self::on_directory_event)
            .detach();
        cx.subscribe_in(&create_channel, window, Self::on_directory_event)
            .detach();
        cx.subscribe_in(
            &account,
            window,
            |this, _, event: &AccountEvent, window, cx| match event {
                // The menu already shows the change.
                AccountEvent::SetPresence(presence, dnd_end) => {
                    this.change_status(
                        || Request::SetStatus {
                            status: presence.server_name().into(),
                            dnd_end_time: *dnd_end,
                        },
                        cx,
                    );
                }
                AccountEvent::SetStatus(status) => {
                    this.change_status(
                        || Request::SetCustomStatus {
                            status: status.clone(),
                        },
                        cx,
                    );
                }
                AccountEvent::EditProfile => this.edit_profile(window, cx),
                AccountEvent::Security => this.open_security(window, cx),
                AccountEvent::CustomEmoji => this.manage_emoji(window, cx),
                AccountEvent::UserGroups => this
                    .user_groups
                    .update(cx, |view, cx| view.open(window, cx)),
                AccountEvent::TurnOffAutoReply => this.set_auto_reply(false, cx),
                AccountEvent::SignOut => this.sign_out(window, cx),
            },
        )
        .detach();
        let threads_model = if preview::enabled() {
            preview::threads()
        } else {
            ThreadsModel::default()
        };
        let threads = cx.new(|cx| ThreadsView::new(threads_model, me, window, cx));
        let this = cx.entity().downgrade();
        threads.update(cx, |view, _| {
            view.set_saved_lookup(Rc::new(move |post_id, cx| {
                this.upgrade().is_some_and(|this| {
                    this.read(cx)
                        .live
                        .as_ref()
                        .is_some_and(|live| live.is_saved(post_id))
                })
            }))
        });
        let toasts = cx.new(|cx| {
            let mut toasts = ToastState::new(cx);
            // On a phone the bottom is the composer and the keyboard, so
            // toasts drop from the top, under the status bar.
            if gpui_kit::is_mobile() {
                let space = UiTheme::read(cx).space(2.);
                toasts.set_placement(ToastPlacement::TopCenter, cx);
                toasts.set_inset(space * 2., window.insets().effective().top + space, cx);
            }
            toasts
        });
        cx.set_global(UndoToasts(toasts.downgrade()));
        let updater = UpdatePrompt::start(toasts.clone(), window, cx);
        let updates_itself = !matches!(
            updater.read(cx).status(),
            crate::updater::UpdateStatus::Unsupported
        );
        account.update(cx, |view, cx| view.set_updates_itself(updates_itself, cx));
        let drafts_model = if preview::enabled() {
            preview::drafts()
        } else {
            DraftsModel::default()
        };
        let drafts = cx.new(|_| DraftsView::new(drafts_model));
        Self::add_scheduled_tab(&drafts, window, cx);
        cx.subscribe_in(
            &drafts,
            window,
            |this, drafts, event: &DraftsEvent, window, cx| {
                // Sync sends or discards the draft; the sidebar count follows.
                let count = drafts.read(cx).model().drafts.len();
                this.sidebar.update(cx, |sidebar, cx| {
                    let mut model = sidebar.model().clone();
                    model.drafts = count;
                    sidebar.set_model(model, cx);
                });
                match event {
                    DraftsEvent::Open(draft) if draft.aside.is_some() => {
                        this.restore_aside(draft, window, cx)
                    }
                    DraftsEvent::Delete(draft) | DraftsEvent::Send(draft)
                        if draft.aside.is_some() =>
                    {
                        let send = matches!(event, DraftsEvent::Send(_));
                        this.drop_aside(draft, send, cx)
                    }
                    DraftsEvent::Open(draft) => {
                        this.open_channel(draft.channel_id.clone(), window, cx);
                        if let Some(root) = draft.thread_root.clone() {
                            this.open_thread(root, cx);
                        }
                    }
                    DraftsEvent::Delete(draft) => this.drop_draft(draft, window, cx),
                    DraftsEvent::Send(draft) => this.send_draft(draft, window, cx),
                    DraftsEvent::Move(draft) => {
                        let (switcher, from) = (this.switcher.clone(), draft.channel_id.clone());
                        window.on_next_frame(move |window, cx| {
                            switcher.update(cx, |switcher, cx| {
                                switcher.open_to(Pick::MoveDraft(from), window, cx)
                            });
                        });
                    }
                    DraftsEvent::Schedule { draft, at } => {
                        this.schedule_draft(draft, *at, window, cx)
                    }
                    DraftsEvent::Copied => this.toast("copy-draft", t!("drafts-copied"), 4, cx),
                }
            },
        )
        .detach();
        cx.subscribe_in(
            &threads,
            window,
            |this, threads, event: &ThreadsEvent, window, cx| {
                // Sync owns the server side; the sidebar count follows at once.
                let unread = threads.read(cx).model().unread();
                let mentions = threads.read(cx).model().mentions();
                this.sidebar.update(cx, |sidebar, cx| {
                    let mut model = sidebar.model().clone();
                    model.unread_threads = unread;
                    model.thread_mentions = mentions;
                    sidebar.set_model(model, cx);
                });
                match event {
                    ThreadsEvent::Search(query) => return this.search(query.clone(), window, cx),
                    ThreadsEvent::OpenInChannel { channel, root } => {
                        return this.open_permalink(channel.clone(), root.clone(), window, cx);
                    }
                    ThreadsEvent::OpenInWindow { channel, root } => {
                        return this.pop_out_thread(root.clone(), Some(channel.clone()), cx);
                    }
                    ThreadsEvent::CopyLink { channel, root } => {
                        let link = this
                            .live
                            .as_ref()
                            .and_then(|live| live.permalink(channel, root))
                            .map(|link| settings::get(cx).copied_links.form(link));
                        return this.copy_found_link(link, cx);
                    }
                    _ => {}
                }
                let Some(live) = &mut this.live else {
                    return;
                };
                match event {
                    ThreadsEvent::Search(_)
                    | ThreadsEvent::OpenInChannel { .. }
                    | ThreadsEvent::OpenInWindow { .. }
                    | ThreadsEvent::CopyLink { .. } => {}
                    ThreadsEvent::Read(root) => live.read_thread(root),
                    ThreadsEvent::Unread(root) => live.unread_thread(root),
                    ThreadsEvent::Save { root, saved } => live.set_saved(root, *saved),
                    ThreadsEvent::MarkAllRead => live.read_all_threads(),
                    ThreadsEvent::Unfollow(root) => {
                        live.follow_thread(root, false);
                        this.offer_undo_unfollow(vec![root.clone()], cx);
                    }
                    ThreadsEvent::UnfollowMany(roots) => {
                        for root in roots {
                            live.follow_thread(root, false);
                        }
                        this.offer_undo_unfollow(roots.clone(), cx);
                    }
                    ThreadsEvent::LoadMore => live.load_more_threads(),
                    ThreadsEvent::Open { root, unread } => {
                        // Only while on screen: the view keeps its selection
                        // when the user goes back to a channel.
                        if this.threads_open {
                            // A thread kept from before shows its replies
                            // in the frame that opens it.
                            let kept = live.open_thread(root);
                            if *unread {
                                live.read_thread(root);
                            }
                            this.set_thread_typing(&[], cx);
                            if let Some(thread) = kept {
                                threads.update(cx, |view, cx| view.set_thread(thread, cx));
                            }
                        }
                    }
                }
            },
        )
        .detach();
        let detail = threads.read(cx).detail().clone();
        cx.subscribe_in(&detail, window, Self::pane_event).detach();
        // No session store yet: the sign-in card shows unless the preview
        // fixtures stand in for a signed-in workspace.
        let login_model = match preview::login() {
            Some(model) => Some(model),
            None if preview::enabled() => None,
            None => Some(LoginModel::default()),
        };
        let login = login_model.map(|model| {
            let view = cx.new(|cx| LoginView::new(model, window, cx));
            cx.subscribe_in(&view, window, Self::on_login_event)
                .detach();
            view
        });
        cx.subscribe_in(&channel, window, Self::channel_event)
            .detach();
        cx.subscribe_in(&right_pane, window, Self::pane_event)
            .detach();
        cx.subscribe(&right_pane, |this, pane, event: &RightPaneEvent, cx| {
            if matches!(event, RightPaneEvent::Post(PostEvent::MarkUnread(_)))
                && let Some(RightPaneContent::Thread(thread)) = pane.read(cx).content()
            {
                this.thread_left_unread = Some(thread.root.id.clone());
            }
        })
        .detach();
        let requests = popout::requests(cx);
        cx.subscribe_in(&requests, window, Self::popout_request)
            .detach();
        cx.subscribe_in(&sidebar, window, Self::on_sidebar_event)
            .detach();
        let forward = cx.new(|cx| ForwardView::new(window, cx));
        cx.subscribe(
            &forward,
            |this, _, event: &crate::forward::ForwardEvent, cx| {
                // The comment goes above the first; each message is its
                // own post, since the server cards one permalink a post.
                let posts = std::iter::once(&event.post).chain(&event.more);
                for (index, post) in posts.enumerate() {
                    let comment = if index == 0 {
                        event.comment.as_str()
                    } else {
                        ""
                    };
                    match &event.server {
                        Some(server) => {
                            this.forward_to_server(post, server, &event.to, comment, cx)
                        }
                        None => this.forward(post, &event.to, comment, cx),
                    }
                }
            },
        )
        .detach();
        let note_editor = cx.new(|cx| NoteEditor::new(window, cx));
        let self_note = cx.new(|cx| SelfNote::new(window, cx));
        cx.subscribe_in(
            &self_note,
            window,
            |this, _, event: &SelfNoteEvent, window, cx| match event {
                SelfNoteEvent::Send(text) => this.send_self_note(text.clone(), window, cx),
            },
        )
        .detach();
        let memo = cx.new(|cx| MemoDialog::new(window, cx));
        cx.subscribe(&memo, |this, _, _: &crate::memos::MemosChanged, cx| {
            this.time_memos(cx)
        })
        .detach();
        let flag = cx.new(|cx| FlagView::new(window, cx));
        cx.subscribe(&flag, |this, _, event: &FlagEvent, cx| {
            this.flag_post(event, cx)
        })
        .detach();
        let preview_props = preview::enabled().then(preview::notify_props);
        let mut field = |placeholder: SharedString, save: SaveField, on_blur: bool| {
            Self::settings_field(placeholder, save, on_blur, window, cx)
        };
        let keyword_hint = t!("prefs-keyword-placeholder");
        let keywords = field(
            keyword_hint.clone(),
            |this, window, cx| this.add_keywords(KeywordList::Mention, window, cx),
            true,
        );
        let highlight_keywords = field(
            keyword_hint,
            |this, window, cx| this.add_keywords(KeywordList::Highlight, window, cx),
            true,
        );
        let muted_words = field(
            t!("prefs-muted-words-placeholder"),
            Self::add_muted_words,
            true,
        );
        let urgent_words = field(
            t!("prefs-urgent-words-placeholder"),
            Self::add_urgent_words,
            true,
        );
        let link_rules = field(
            t!("prefs-link-rules-placeholder"),
            Self::add_link_rule,
            false,
        );
        let category_rules = field(
            t!("prefs-category-rules-placeholder"),
            Self::add_category_rule,
            false,
        );
        let mention_lists = field(
            t!("prefs-mention-lists-placeholder"),
            Self::add_mention_list,
            false,
        );
        let auto_reply = field(
            t!("prefs-auto-reply-default"),
            |this, _, cx| this.save_auto_reply(cx),
            true,
        );
        let meeting_link = field(
            "https://".into(), // i18n-ignore
            |this, _, cx| this.save_meeting_link(cx),
            true,
        );
        let issue_link = field(
            "https://github.com/org/repo/issues/new?title={title}&body={text}".into(), // i18n-ignore
            |this, _, cx| this.save_issue_link(cx),
            true,
        );
        let (meeting, issue) = {
            let settings = settings::get(cx);
            (settings.meeting_link.clone(), settings.issue_link.clone())
        };
        meeting_link.set_text(meeting.clone(), window, cx);
        issue_link.set_text(issue.clone(), window, cx);
        // `MATTY_PREVIEW=expires`: the shown session expires a while after
        // launch, to see what each screen does then.
        if let Some(after) = preview::expires_after() {
            cx.after_in(after, window, move |this, window, cx| {
                let expired = Update {
                    expired: true,
                    ..Default::default()
                };
                this.apply_update(expired, window, cx)
            })
            .detach();
        }
        let (ui_font, code_font) = font_menus::menus(window, cx);
        let history: Vec<SharedString> = selected_channel.iter().cloned().collect();
        // A click on a notification opens its channel at its post (#139).
        let (clicked_tx, clicked) = async_channel::bounded(8);
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(clicked) = clicked.recv().await {
                let opened = this.update_in(cx, |this, window, cx| {
                    this.open_notification(clicked, window, cx)
                });
                if opened.is_err() {
                    break;
                }
            }
        })
        .detach();
        let presence = Rc::new(RefCell::new(crate::idle::Presence::default()));
        let weak_self = cx.entity().downgrade();
        let mut this = Self {
            settings,
            login,
            sidebar,
            channel,
            switcher,
            palette,
            mute_timer: None,
            nudge_timer: None,
            memo,
            memo_timer: None,
            due_timer: None,
            connection_lost_ms: 0,
            right_pane,
            account,
            focus,
            selected_channel,
            window_title: SharedString::default(),
            sidebar_visible: true,
            sidebar_aside: false,
            keep_sidebar: false,
            focus_saved: None,
            dialogs: None,
            settings_host: Default::default(),
            was_covered: false,
            window_handle: window.window_handle(),
            cache_limit_sent: None,
            keywords,
            highlight_keywords,
            muted_words,
            urgent_words,
            link_rules,
            category_rules,
            mention_lists,
            auto_reply,
            meeting_link,
            issue_link,
            saved_links: [meeting, issue],
            highlight_keys: preview::enabled(),
            ui_font,
            code_font,
            font_error: None,
            // Signed-out tests also open windows without preview data. A real
            // notification worker would wake GPUI's test scheduler off-thread.
            notifier: if preview::enabled() || cx.has_global::<TestWindow>() {
                Box::new(matty_notify::backend::Logged)
            } else {
                matty_notify::backend::platform(clicked_tx)
            },
            #[cfg(target_os = "windows")]
            taskbar_badge: taskbar::TaskbarBadge::new(window),
            badge: None,
            badge_detail: String::new(),
            shown_notifications: app_badge::ShownNotifications::default(),
            notify_props: preview_props,
            zone_checked: false,
            account_loaded: false,
            test_notification_sent: false,
            expired_behind_card: false,
            collapsed_threads: preview::enabled().then_some((true, true)),
            account_chose_names: false,
            browse,
            join_team_view,
            team_invite_view,
            inviting_team: None,
            team_settings,
            integrations,
            file_preview,
            about,
            crash_prompt,
            messaging_help,
            welcome,
            team_members,
            user_groups,
            group_editor,
            joining: None,
            leave_team_dialog: DialogHandle::new(false),
            secret_dialog: DialogHandle::new(false),
            secret_field: settings_view::NameField::masked(),
            leaving: Default::default(),
            new_message,
            create_channel,
            categories,
            profile_editor,
            security,
            emoji_manager,
            joined: Vec::new(),
            preview_history: Default::default(),
            teams_model,
            team_places: Default::default(),
            right_pane_open: false,
            recent_threads: Vec::new(),
            recently_closed: Vec::new(),
            pending_like: None,
            also_from: None,
            info_from: None,
            recent_notified: Default::default(),
            last_notified: Default::default(),
            unanswered: Vec::new(),
            mention_timer: None,
            recent_dialog: None,
            right_pane_expanded: false,
            right_drawer: DrawerHandle::new(false),
            right_drawer_shown: false,
            sidebar_drawer: DrawerHandle::new(false),
            // A phone opens on the sidebar, its home screen.
            sidebar_drawer_open: preview::sidebar_open()
                || (gpui_kit::is_mobile() && !preview::enabled()),
            sidebar_peek: false,
            peek_hover: PeekHover::default(),
            peek_hide: None,
            sidebar_drawer_shown: false,
            threads,
            toasts,
            toasts_top: Default::default(),
            updater,
            threads_open: false,
            drafts,
            drafts_open: false,
            connection: preview::connection(),
            banner: preview::connection(),
            banner_last: preview::connection(),
            lost_at: None,
            banner_at: None,
            banner_timer: None,
            announcement: None,
            announcement_closed: None,
            asked_public_link: None,
            pdf_waiters: Vec::new(),
            queued: preview::queued(),
            outbox: Vec::new(),
            outbox_menu: cx.new(|cx| MenuState::new([], cx).compact().consume_dismissing_press()),
            history,
            history_at: 0,
            live: None,
            _live_task: None,
            pending_open: None,
            // Advancing the test clock must not start a real D-Bus query.
            _idle_task: (!cx.has_global::<TestWindow>())
                .then(|| Self::watch_idle(presence.clone(), cx)),
            presence: presence.clone(),
            _keys_seen: cx.intercept_keystrokes(move |event, window, cx| {
                Self::input_seen(&weak_self, &presence, cx);
                let _ =
                    weak_self.update(cx, |this, cx| this.end_go_to(&event.keystroke, window, cx));
            }),
            paused: Tally::default(),
            quiet_dnd: (false, None),
            dnd_answered: Default::default(),
            away: Tally::default(),
            long_idle: false,
            _paused_task: Self::watch_paused(cx),
            watches: Default::default(),
            #[cfg(not(target_family = "wasm"))]
            call_devices: Default::default(),
            forget: None,
            _typing_task: None,
            _view_task: None,
            thread_seen: None,
            thread_left_unread: None,
            _notify_only_task: None,
            persistent: Persistent::default(),
            _persistent_task: None,
            kept_unread: None,
            reading_down: None,
            triaging: None,
            triage_walk: Vec::new(),
            triage_on_load: None,
            link_asked: None,
            group_link: None,
            others_asked: None,
            pending_page: None,
            pending_link: None,
            #[cfg(target_family = "wasm")]
            web_path: crate::web_route::initial(),
            #[cfg(not(target_family = "wasm"))]
            web_path: None,
            link_join: DialogHandle::new(false),
            forward,
            forward_more: Vec::new(),
            note_editor,
            self_note,
            flag,
            burn_dialog: DialogHandle::new(false),
            mark_all_dialog: DialogHandle::new(false),
            close_read_dialog: DialogHandle::new(false),
            closing_read: Vec::new(),
            resaving: None,
            deleted_drafts: Vec::new(),
            shown_drafts: Default::default(),
            _deleted_drafts_task: None,
            mark_all_quiet: false,
            reset_dialog: DialogHandle::new(false),
            reset_from: crate::sidebar::Presence::Away,
            reset_quiet: false,
            burning: Default::default(),
            move_thread_dialog: DialogHandle::new(false),
            terms: None,
            mfa_setup: false,
            moving: Default::default(),
            moving_mine: Vec::new(),
            link_join_offer: None,
            link_jump: None,
            login_server: None,
            login_secret: None,
            sso: None,
            signing_in: None,
            sidebar_shown: false,
            split: split::Split::new(window, cx),
            last_sidebar_version: u64::MAX,
            picture_refresh: None,
            interactive_dialog: cx.new(|_| InteractiveDialogView::new()),
        };
        this.notifier
            .set_sound_style(settings::get(cx).sound_style());
        cx.subscribe_in(
            &this.interactive_dialog,
            window,
            |this, dialog, event, window, cx| {
                if let Some(live) = &this.live {
                    let channel = this.selected_channel.clone().unwrap_or_default();
                    let team = live.team().unwrap_or_default().to_owned();
                    live.send(event.command(channel.to_string(), team));
                } else if let Some(change) = preview::dialog_answer(event) {
                    dialog.update(cx, |dialog, cx| {
                        dialog.apply(change, true, preview::menu_sources, window, cx)
                    });
                }
            },
        )
        .detach();
        cx.observe(&this.sidebar, |this, _, cx| this.sidebar_changed(cx))
            .detach();
        cx.observe(&this.teams_model, |this, _, cx| {
            this.update_badge(cx);
            this.offer_next_unread(cx);
        })
        .detach();
        this.update_badge(cx);
        #[cfg(not(target_family = "wasm"))]
        cx.on_app_quit(|this: &mut Self, _| this.clear_badge_on_quit())
            .detach();
        #[cfg(not(target_family = "wasm"))]
        cx.on_app_quit(|this: &mut Self, cx| this.save_drafts_on_quit(cx))
            .detach();
        Self::follow_calls(window, cx);
        this.restore_split(window, cx);
        // `matty --offline` opens the last account's cache without a session;
        // otherwise a saved session opens it and connects (PLAN §6.6).
        let saved = this
            .settings
            .update(cx, |settings, cx| settings.launch_server(cx));
        if !preview::enabled()
            // A native --demo run explicitly requests the sample workspace.
            && (saved.is_none() || !cfg!(target_family = "wasm"))
            && let Some(snapshot) = crate::demo_snapshot()
        {
            this.start_demo(snapshot, window, cx);
        } else if !preview::enabled()
            && let Some(account) = saved
        {
            this.open_server(&account, window, cx);
        } else {
            this.start_at_site_server(window, cx);
        }
        this.refresh_servers(cx);
        if let Some(root) = preview::start_thread() {
            this.open_thread(root, cx);
        }
        if let Some(request) = preview::dialog() {
            let sources = preview::menu_sources();
            this.interactive_dialog
                .update(cx, |dialog, cx| dialog.open(request, &sources, window, cx));
        }
        this
    }

    fn on_sidebar_event(
        &mut self,
        _: &Entity<SidebarView>,
        event: &SidebarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Picking a place to go closes the narrow-window drawer.
        if matches!(
            event,
            SidebarEvent::Select(_) | SidebarEvent::OpenThreads | SidebarEvent::OpenDrafts
        ) {
            self.sidebar_drawer_open = false;
        }
        match event {
            SidebarEvent::ModelChanged => self.sidebar_changed(cx),
            SidebarEvent::Select(id) => self.open_in_focused_pane(id.clone(), window, cx),
            SidebarEvent::OpenThreads => {
                // From the sidebar, every channel's threads.
                self.threads
                    .update(cx, |threads, cx| threads.set_channel(None, cx));
                self.show_threads(cx);
            }
            SidebarEvent::OpenDrafts => self.show_drafts(cx),
            SidebarEvent::BrowseChannels => self.browse_channels(window, cx),
            SidebarEvent::NewMessage => self.new_message(window, cx),
            SidebarEvent::CreateChannel => self.open_create_channel(window, cx),
            SidebarEvent::InvitePeople => self.invite_to_current_team(window, cx),
            // The demo's messages are here already.
            SidebarEvent::Sync(Command::Peek { channel_id }) if preview::enabled() => {
                let id = SharedString::from(channel_id.clone());
                let posts = self.preview_posts(&id, cx).into_owned();
                self.sidebar
                    .update(cx, |sidebar, cx| sidebar.set_peek(id, posts, cx));
            }
            SidebarEvent::Sync(command) => self.send(command.clone()),
            SidebarEvent::MarkRead(id) => {
                let undo = self.undo_read_point(id, cx);
                self.send(Command::ViewChannel {
                    channel_id: id.to_string(),
                    prev_channel_id: String::new(),
                });
                let id = id.clone();
                self.sidebar
                    .update(cx, |sidebar, cx| sidebar.mark_read(&id, cx));
                self.offer_undo_read(id, undo, cx);
            }
            SidebarEvent::MarkUnread(id) => self.mark_channel_unread(id.clone(), 0, cx),
            SidebarEvent::SetFavorite { id, favorite } => {
                self.set_favorite(id.clone(), *favorite, cx)
            }
            SidebarEvent::Unmute(id) => self.set_muted(id.clone(), false, cx),
            SidebarEvent::MuteFor { id, choice } => self.mute_for(id.clone(), *choice, cx),
            SidebarEvent::Leave(id) => self.leave_channel(id.clone(), window, cx),
            SidebarEvent::PopOut(id) => self.pop_out_channel(id.clone(), window, cx),
            SidebarEvent::CopyLink(id) => self.copy_channel_link(id, cx),
            SidebarEvent::CopyChannelList(rows) => self.copy_channel_list(rows, cx),
            SidebarEvent::SearchCategory(ids) => self.search_category(ids, window, cx),
            SidebarEvent::CopyId(id) => {
                cx.write_to_clipboard(ClipboardItem::new_string(id.to_string()));
                self.toast("copy-id", t!("notice-id-copied"), 4, cx);
            }
            SidebarEvent::AddMembers(id) => {
                if self.selected_channel.as_ref() != Some(id) {
                    self.open_channel(id.clone(), window, cx);
                }
                let id = id.clone();
                self.channel
                    .update(cx, |view, cx| view.add_members_to(id, window, cx));
            }
            SidebarEvent::OpenInSplit(id) => self.open_in_split(id.clone(), window, cx),
            SidebarEvent::Close(id) => self.close_direct(id.clone(), window, cx),
            SidebarEvent::CloseRead(ids) => {
                self.closing_read = ids.clone();
                self.close_read_dialog.open(window, cx);
                cx.notify();
            }
            SidebarEvent::NewCategory { channel_id } => {
                let channel_id = channel_id.clone();
                self.categories
                    .update(cx, |dialogs, cx| dialogs.create(channel_id, window, cx));
            }
            SidebarEvent::RenameCategory { id, name } => {
                let (id, name) = (id.clone(), name.clone());
                self.categories
                    .update(cx, |dialogs, cx| dialogs.rename(id, &name, window, cx));
            }
            SidebarEvent::DeleteCategory { id, name } => {
                let (id, name) = (id.clone(), name.clone());
                self.categories
                    .update(cx, |dialogs, cx| dialogs.delete(id, name, window, cx));
            }
            SidebarEvent::UnmuteCategory(id) => self.mute_category(id, false, None, cx),
            SidebarEvent::MuteCategoryFor { id, choice } => {
                let until = choice.until(&clock::now());
                self.mute_category(id, true, until, cx);
            }
            SidebarEvent::MarkCategoryRead(ids) => self.view_channels(ids),
        }
    }

    /// Sends sync what a dialog asks it for.
    fn relay<V: gpui_kit::EventEmitter<Request> + 'static>(
        view: &Entity<V>,
        cx: &mut Context<Self>,
    ) {
        cx.subscribe(view, |this, _, request: &Request, _| {
            this.send(request.clone());
        })
        .detach();
    }

    /// A text field in Settings, which `save` takes on Enter, and with
    /// `on_blur` also when it is left.
    fn settings_field(
        placeholder: SharedString,
        save: SaveField,
        on_blur: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        cx.subscribe_in(
            &input,
            window,
            move |this, _, event: &InputEvent, window, cx| {
                let left = on_blur && matches!(event, InputEvent::Blur);
                if left || matches!(event, InputEvent::PressEnter { .. }) {
                    save(this, window, cx);
                }
            },
        )
        .detach();
        input
    }

    /// Starts sync over `account`'s database and applies what it publishes.
    /// `true` when the server's sync was already running and the window
    /// now shows what it has, with nothing to connect.
    fn start_live(
        &mut self,
        account: &SavedAccount,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Switching servers: the shown one stops first (#206).
        if self.live.is_some() {
            self.leave_server(window, cx);
        }
        let path = live::database_path(account);
        // Signed in again before the last sign out finished: keep the cache
        // if it is this account's, else delete it now.
        if self.forget.as_ref().is_some_and(|(old, _)| *old == path) {
            self.forget = None;
        }
        self.forget_signed_out(cx);
        self.watched_live(account, window, cx)
    }

    /// Opens the web demo's sample workspace from `snapshot`, with no
    /// server: the sign-in card stays away until the banner's "Connect
    /// your server" asks for it.
    fn start_demo(&mut self, snapshot: &[u8], window: &mut Window, cx: &mut Context<Self>) {
        let (sync, demo) = match matty_sync::spawn_demo(snapshot) {
            Ok(Some(started)) => started,
            Ok(None) => {
                tracing::error!("the demo snapshot has no demo account");
                return;
            }
            Err(error) => {
                tracing::error!(%error, "could not open the demo");
                return;
            }
        };
        crate::set_demo(true);
        let account = SavedAccount {
            server: demo.server,
            user_id: demo.user_id,
            username: demo.username,
            display_name: demo.display_name,
            ..SavedAccount::default()
        };
        self.login = None;
        self.show_demo_banner(cx);
        self.run_live(&account, Live::start_with(sync, &account), window, cx);
        self.send(Command::ShowCache);
    }

    /// Every half minute, looks whether a pause of notifications ended
    /// and, if it did, sums up what it held back (#1509).
    fn watch_paused(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(30))
                    .await;
                if this.update(cx, |this, cx| this.look_paused(cx)).is_err() {
                    break;
                }
            }
        })
    }

    fn look_paused(&mut self, cx: &mut Context<Self>) {
        self.show_quiet_dnd(cx);
        self.expire_muted_words(cx);
        // Quiet hours pause every server; the shown one's Do not disturb
        // covers its own.
        let paused = self.live.is_some() && self.holding_notifications(cx)
            || settings::get(cx).quiet_hours.holds_now()
            || self.sharing_holds(cx);
        let server = self.shown_server(cx);
        let mut tally = std::mem::take(&mut self.paused);
        let summary = tally.look(paused, &server, |held| self.still_unread(held, &server, cx));
        self.paused = tally;
        let Some(summary) = summary else {
            return;
        };
        if !settings::get(cx).paused_summary {
            return;
        }
        self.show_summary(summary, t!("paused-summary-title"), &server);
    }

    /// The shown server's data key, or empty.
    fn shown_server(&self, cx: &App) -> String {
        self.account_key(cx).unwrap_or_default()
    }

    /// Whether a held message may still be unread: another server's, or a
    /// channel with no row here, can't be told and stays in.
    fn still_unread(&self, held: &crate::paused_summary::Held, server: &str, cx: &App) -> bool {
        let sidebar = self.sidebar.read(cx);
        if held.server != server {
            true
        } else if held.in_thread {
            sidebar.model().unread_threads > 0
        } else {
            sidebar.model().row(&held.channel_id).is_none() || sidebar.is_unread(&held.channel_id)
        }
    }

    /// Notes whether the computer has sat idle long, and when the user is
    /// back from it, sums up what notified meanwhile and is still unread
    /// (#1795).
    fn look_away(&mut self, long_idle: bool, cx: &mut Context<Self>) {
        self.long_idle = long_idle;
        let server = self.shown_server(cx);
        let mut tally = std::mem::take(&mut self.away);
        let summary = tally.look(long_idle, &server, |held| {
            self.still_unread(held, &server, cx)
        });
        self.away = tally;
        if let Some(summary) = summary
            && settings::get(cx).away_summary
        {
            self.show_summary(summary, t!("away-summary-title"), &server);
        }
    }

    fn show_summary(
        &self,
        summary: crate::paused_summary::Summary,
        title: SharedString,
        server: &str,
    ) {
        // Clicking opens the first held message on the shown server; one
        // from another server only gets the words.
        let body = summary.body().to_string();
        let first = summary.first;
        let (channel_id, post_id, root_id) = if first.server == server {
            (first.channel_id, first.post_id, first.root_id)
        } else {
            Default::default()
        };
        self.notifier.show(&Notification {
            title: title.to_string(),
            body,
            channel_id,
            post_id,
            root_id,
            mention: true,
            ..Notification::default()
        });
    }

    /// Every [`crate::idle::CHECK_EVERY`], reads how long the computer has
    /// been idle and tells the servers when the user goes away or comes
    /// back.
    fn watch_idle(
        presence: Rc<RefCell<crate::idle::Presence>>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(crate::idle::CHECK_EVERY)
                    .await;
                let idle = cx.background_spawn(idle::system_idle()).await;
                if let Some(idle) = idle {
                    let long_idle = idle >= crate::idle::SUMMARY_AFTER;
                    if this
                        .update(cx, |this, cx| this.look_away(long_idle, cx))
                        .is_err()
                    {
                        break;
                    }
                }
                let next = presence.borrow_mut().check(idle, Instant::now());
                let Some(active) = next else {
                    continue;
                };
                if this
                    .update(cx, |this, cx| this.report_activity(active, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
    }

    /// Input in one of Matty's windows: the servers hear the user is
    /// active at once, as clicking into Matty should end an automatic Away
    /// before the next idle check, and then at most once a minute.
    fn input_seen(
        this: &WeakEntity<Self>,
        presence: &RefCell<crate::idle::Presence>,
        cx: &mut App,
    ) {
        if !presence.borrow_mut().input(Instant::now()) {
            return;
        }
        // Input can arrive while the window is being updated, as from a
        // keystroke it simulates; tell the servers once that is done.
        let this = this.clone();
        cx.defer(move |cx| {
            this.update(cx, |this, cx| this.report_activity(true, cx))
                .ok();
        });
    }

    /// Applies what `started` sync publishes, for `account`.
    fn run_live(
        &mut self,
        account: &SavedAccount,
        started: (Live, async_channel::Receiver<ChangeSet>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (mut live, changes) = started;
        live.share_pictures(cx);
        // Nothing is on screen yet, so the update has nothing to show.
        self.recall_places(&account.data_key(), &mut live, cx);
        let _ = live.follow_settings(settings::get(cx));
        // Another account's timed mutes are not this one's.
        cx.set_global(MuteExpiries::default());
        self.mute_timer = None;
        self.start_nudges(cx);
        // Deferred: these change from inside this window's own update too.
        let window_view = cx.weak_entity();
        let send: crate::held_deletes::Send = Rc::new(move |command, cx| {
            let window_view = window_view.clone();
            cx.defer(move |cx| {
                window_view.update(cx, |this, _| this.send(command)).ok();
            });
        });
        let save: crate::people_lists::Save = Rc::new({
            let send = send.clone();
            move |preferences, keep, cx| {
                let command = if keep {
                    Command::SetPreferences { preferences }
                } else {
                    Command::DeletePreferences { preferences }
                };
                send(command, cx)
            }
        });
        DndAllowed::install(save.clone(), cx);
        Vips::install(save.clone(), cx);
        OnlineWatch::install(
            Rc::new({
                let (send, save) = (send.clone(), save.clone());
                move |preferences, watch, cx| {
                    let ids = preferences.iter().map(|p| p.name.clone()).collect();
                    save(preferences, watch, cx);
                    if watch {
                        send(Command::WatchUsers { ids }, cx);
                    }
                }
            }),
            cx,
        );
        cx.set_global(SavedReplies::new(save.clone()));
        cx.set_global(HiddenUsers::new(save.clone()));
        cx.set_global(SavedDone::new(save.clone()));
        cx.set_global(crate::thread_snooze::ThreadSnooze::new(save.clone()));
        held_deletes::install(send, cx);
        // A link in a profile field goes the way of a link in a message,
        // from a card in a pop-out too (#2458).
        let link_view = cx.weak_entity();
        let main_handle = window.window_handle();
        cx.set_global(crate::profile::OpenLink(Some(Rc::new(
            move |link: SharedString, cx: &mut App| {
                let link_view = link_view.clone();
                cx.defer(move |cx| {
                    main_handle
                        .update(cx, |_, window, cx| {
                            window.activate_window();
                            link_view
                                .update(cx, |this, cx| this.open_link(link, window, cx))
                                .ok();
                        })
                        .ok();
                });
            },
        ))));
        let editor_view = cx.weak_entity();
        let main_handle = window.window_handle();
        cx.set_global(UserNotes::new(
            save,
            // The editor is this window's dialog, also for a card in a
            // pop-out, so it opens here and comes forward.
            Rc::new(move |user_id, name, _, cx: &mut App| {
                let editor_view = editor_view.clone();
                cx.defer(move |cx| {
                    main_handle
                        .update(cx, |_, window, cx| {
                            window.activate_window();
                            editor_view
                                .update(cx, |this, cx| {
                                    this.note_editor.update(cx, |editor, cx| {
                                        editor.open(user_id, name, window, cx)
                                    })
                                })
                                .ok();
                        })
                        .ok();
                });
            }),
        ));
        // "Find their messages" (#1528) searches here, also from a card in
        // a pop-out, and brings this window forward.
        let find_view = cx.weak_entity();
        cx.set_global(FindMessages(Some(Rc::new(
            move |username, channel, cx: &mut App| {
                let find_view = find_view.clone();
                cx.defer(move |cx| {
                    main_handle
                        .update(cx, |_, window, cx| {
                            window.activate_window();
                            find_view
                                .update(cx, |this, cx| {
                                    this.find_messages_of(&username, channel, window, cx)
                                })
                                .ok();
                        })
                        .ok();
                });
            },
        ))));
        self.live = Some(live);
        // Another server's terms, if any, are its own to ask.
        self.terms = None;
        self.mfa_setup = false;
        gifs::reset(cx);
        self.zone_checked = false;
        self.account_loaded = false;
        self.cache_limit_sent = None;
        self.send_cache_limit(cx);
        self.account.update(cx, |view, cx| {
            // Sync says when it starts to load.
            view.set_loading(false, cx);
            view.set_account(
                Account {
                    user_id: account.user_id.clone().into(),
                    display_name: account.display_name.clone().into(),
                    username: account.username.clone().into(),
                    presence: if crate::offline() {
                        crate::sidebar::Presence::Offline
                    } else {
                        crate::sidebar::Presence::Online
                    },
                    status: None,
                    dnd_end: None,
                },
                cx,
            )
        });
        self._live_task = Some(cx.spawn_in(window, async move |this, cx| {
            while let Ok(first) = changes.recv().await {
                let mut batch = vec![first];
                while batch.len() < 64
                    && let Ok(next) = changes.try_recv()
                {
                    batch.push(next);
                }
                let applied = this.update_in(cx, |this, window, cx| {
                    for change in &batch {
                        this.apply(change, window, cx);
                    }
                });
                if applied.is_err() {
                    break;
                }
            }
        }));
    }

    /// Opens a downloaded file: text and code in Matty's preview (#1002),
    /// anything else with the system.
    fn open_saved(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let text = crate::file_preview::language(&path).and_then(|language| {
            let small = std::fs::metadata(&path)
                .is_ok_and(|meta| meta.len() <= crate::file_preview::MAX_BYTES);
            small
                .then(|| std::fs::read(&path).ok())
                .flatten()
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .map(|text| (language, text))
        });
        match text {
            Some((language, text)) => self.file_preview.update(cx, |preview, cx| {
                preview.show(path, &text, language, cx);
            }),
            None => open_download(&path, cx),
        }
        cx.notify();
    }

    /// Takes sync's report on a download: progress on the card, then the
    /// saved file opened with a toast, or a failure with Retry.
    fn on_download(&mut self, file_id: SharedString, state: DownloadState, cx: &mut Context<Self>) {
        use crate::attachments::FileDownload;
        match state {
            DownloadState::Progress { received, total } => {
                self.set_download(file_id, FileDownload::Downloading { received, total }, cx);
            }
            DownloadState::Done(path) => {
                let quiet = crate::attachments::QuietDownloads::take(cx, &file_id);
                self.set_download(file_id, FileDownload::Saved(path.clone()), cx);
                self.push_download_toast(&path, cx);
                if !quiet {
                    self.open_saved(path, cx);
                }
            }
            DownloadState::Failed(error) => {
                tracing::warn!(%error, %file_id, "download failed");
                self.set_download(file_id.clone(), FileDownload::Failed, cx);
                let view = cx.entity().downgrade();
                let name = crate::attachments::RecentDownloads::list(cx)
                    .into_iter()
                    .find(|(id, ..)| *id == file_id)
                    .map_or_else(
                        || t!("attachments-the-file").to_string(),
                        |(_, name, _)| name.to_string(),
                    );
                self.push_error_with(
                    t!("attachments-download-refused", name = name, reason = error),
                    Some(Box::new(move |_, cx| {
                        view.update(cx, |this, cx| this.download_file(&file_id, cx))
                            .ok();
                    })),
                    cx,
                );
            }
        }
    }

    /// A notice's button that runs `act` on this window.
    fn pressed<F>(cx: &Context<Self>, act: F) -> impl Fn(&mut Window, &mut App) + use<F>
    where
        F: Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    {
        let view = cx.weak_entity();
        move |window, cx| {
            view.update(cx, |this, cx| act(this, window, cx)).ok();
        }
    }

    /// Says `text` for `secs` seconds with the button `label`, which runs
    /// `act` on this window.
    fn offer(
        &self,
        id: &'static str,
        text: SharedString,
        label: SharedString,
        secs: u64,
        cx: &mut Context<Self>,
        act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let notice = Notice::new(text)
            .action(label, Self::pressed(cx, act))
            .timeout(Duration::from_secs(secs));
        self.show_notice(id, notice, cx);
    }

    /// A palette row that runs `act` on this window.
    fn command(
        cx: &Context<Self>,
        id: &'static str,
        label: SharedString,
        act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> ChannelCommand {
        ChannelCommand {
            id: id.into(),
            label,
            run: Rc::new(Self::pressed(cx, act)),
        }
    }

    /// Says `text` for `secs` seconds. A toast already up under `id` is
    /// replaced.
    pub(crate) fn toast(
        &self,
        id: impl Into<SharedString>,
        text: impl Into<SharedString>,
        secs: u64,
        cx: &mut Context<Self>,
    ) {
        let notice = Notice::new(text).timeout(Duration::from_secs(secs));
        self.show_notice(id, notice, cx);
    }

    /// Tells the user a file was saved: the file name as the title, the
    /// folder below it, and "Show in folder" to reveal it.
    pub fn push_download_toast(&mut self, path: &Path, cx: &mut Context<Self>) {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "File".to_string());
        let folder = path
            .parent()
            .map(|folder| {
                let shown = dirs::home_dir()
                    .and_then(|home| folder.strip_prefix(home).ok())
                    .map(|rest| format!("~/{}", rest.display()))
                    .unwrap_or_else(|| folder.display().to_string());
                format!("Saved to {shown}")
            })
            .unwrap_or_else(|| "Saved".to_string());
        self.show_notice(
            format!("download.{}", path.display()),
            Notice::new(name)
                .description(folder)
                .action("Show in folder", {
                    let path = path.to_path_buf();
                    move |_, cx| cx.reveal_path(&path)
                })
                .timeout(Duration::from_secs(6)),
            cx,
        );
    }

    /// Forwards a post from the open channel as a new post holding its
    /// permalink, which the server and the webapp show as the quoted post.
    fn forward(&mut self, post_id: &str, to: &SharedString, comment: &str, cx: &mut Context<Self>) {
        let link = self
            .permalink(post_id)
            .map(|link| crate::forward::message(comment, &link));
        let (Some(live), Some(link)) = (&self.live, link) else {
            self.push_error(
                "Couldn't forward the message. Try again once you're connected.",
                cx,
            );
            return;
        };
        live.send(send_online::send_command(to, link));
        let name = self.channel_name(to, cx);
        self.toast("forward", format!("Forwarded to {name}"), 4, cx);
    }

    /// Files the sidebar's new channels into categories by the user's
    /// rules (#1682), remembering each one filed.
    pub(super) fn file_by_rules(&mut self, categories: &[Category], cx: &mut Context<Self>) {
        let Some(live) = &self.live else {
            return;
        };
        let settings = settings::get(cx);
        let moves = sidebar::ruled_moves(
            categories,
            &settings.category_rules,
            &settings.category_ruled,
        );
        if moves.is_empty() {
            return;
        }
        let mut filed = Vec::new();
        for (category_id, channel_ids) in moves {
            filed.extend(channel_ids.iter().map(ToString::to_string));
            live.send(Command::MoveToCategory {
                channel_ids: channel_ids.iter().map(ToString::to_string).collect(),
                category_id: category_id.to_string(),
            });
        }
        settings::change(cx, |s| {
            s.category_ruled.extend(filed);
            settings::keep_newest(&mut s.category_ruled, settings::CATEGORY_RULED_MAX);
        });
    }

    /// Forwards a post to a channel on another saved server (#1679): a
    /// permalink opens nothing there, so it goes as a quote naming who
    /// wrote it and when, with the link back. Files stay behind.
    fn forward_to_server(
        &mut self,
        post_id: &str,
        server: &SharedString,
        to: &SharedString,
        comment: &str,
        cx: &mut Context<Self>,
    ) {
        let quote = self.post_on_screen(post_id, cx).map(|post| {
            let link = self.permalink(post_id);
            QuoteCopy::new(post, cx).text(link.as_deref())
        });
        let watch = self.watches.get(server);
        let (Some(quote), Some(watch)) = (quote, watch) else {
            self.push_error(
                "Couldn't forward the message. Try again once you're connected.",
                cx,
            );
            return;
        };
        let comment = comment.trim();
        let message = if comment.is_empty() {
            quote
        } else {
            format!("{comment}\n\n{quote}")
        };
        watch.send(send_online::send_command(to, message));
        let name = self
            .other_server_channels(cx)
            .into_iter()
            .find(|channels| channels.key == *server)
            .and_then(|channels| {
                let row = channels.channels.iter().find(|(_, row)| row.id == *to)?;
                Some(format!("{} on {}", row.1.name, channels.name))
            })
            .unwrap_or_else(|| "the other server".to_string());
        self.toast("forward", format!("Forwarded to {name}"), 4, cx);
    }

    /// The post `id` as the window shows it: in either channel pane, the
    /// right pane's thread or listing, or the Threads view's thread.
    fn post_on_screen<'a>(&'a self, id: &str, cx: &'a App) -> Option<&'a channel::Post> {
        let second = self.split.pane.as_ref();
        let channels = std::iter::once(&self.channel)
            .chain(second.and_then(|pane| pane.read(cx).channel_view()))
            .filter_map(|view| view.read(cx).shown_post(id));
        let panes = self.thread_panes(cx).map(|pane| pane.read(cx));
        let mut listed = panes
            .iter()
            .filter_map(|pane| pane.content())
            .flat_map(|content| match content {
                RightPaneContent::Search(model) => model.results.as_slice(),
                content => ListedPost::of(content),
            })
            .map(|listed| &listed.post);
        let threads = panes.iter().filter_map(|pane| pane.shown_post(id));
        channels
            .chain(threads)
            .next()
            .or_else(|| listed.find(|post| post.id == id))
    }

    /// The panes a thread shows in: the right pane's and the Threads view's.
    fn thread_panes<'a>(&'a self, cx: &'a App) -> [&'a Entity<RightPaneView>; 2] {
        [&self.right_pane, self.threads.read(cx).detail()]
    }

    /// The channel's real name, as others know it, for the dialogs that
    /// confirm an action they see; or "the channel".
    fn channel_name(&self, channel: &SharedString, cx: &App) -> SharedString {
        self.sidebar
            .read(cx)
            .model()
            .row(channel)
            .map_or_else(|| "the channel".into(), |row| row.own_name().clone())
    }

    /// Runs the keymap row labelled `label` that the palette picked, where
    /// focus was when it opened, so a command for the composer or the
    /// message list acts there.
    fn run_from_palette(
        &mut self,
        label: &'static str,
        origin: Option<FocusHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(binding) = actions::bindings()
            .into_iter()
            .find(|binding| binding.label == label)
        else {
            return;
        };
        let action = (binding.action)();
        // Back where focus was, if that is still drawn; a popover that
        // closed as the palette opened is not, and an action dispatched
        // from a handle that is gone reaches none of the window's handlers.
        let target = origin
            .filter(|origin| window.is_action_available_in(action.as_ref(), origin, cx))
            .unwrap_or_else(|| self.focus.clone());
        window.focus(&target, cx);
        window.dispatch_action(action, cx);
    }

    /// Forwards `post`: the switcher picks where, except for a message
    /// from a private channel or conversation, which the official client
    /// only lets go back into the same one, since nobody else could open
    /// the quoted card.
    fn start_forward(&mut self, post: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let channel = self
            .live
            .as_ref()
            .and_then(|live| live.post_channel(&post))
            .map(SharedString::from);
        self.start_forward_from(channel, &[post], window, cx);
    }

    /// Forwards `posts` of `channel`, oldest first, to one place with one
    /// comment: one message, or those picked in Select messages (#1783).
    fn start_forward_from(
        &mut self,
        channel: Option<SharedString>,
        posts: &[SharedString],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((post, more)) = posts.split_first() else {
            return;
        };
        let post = post.clone();
        self.forward_more = more.to_vec();
        // A search finds other teams' messages too.
        let row = channel
            .as_ref()
            .and_then(|channel| self.live.as_ref()?.row_on_any_team(channel).0);
        if let (Some(channel), Some(row)) = (channel, row) {
            let note = match row.kind {
                crate::sidebar::ChannelKind::Public => None,
                crate::sidebar::ChannelKind::Private => {
                    Some(t!("forward-private-channel", name = row.name.to_string()))
                }
                crate::sidebar::ChannelKind::Direct { .. }
                | crate::sidebar::ChannelKind::Group { .. } => {
                    Some(t!("forward-private-conversation"))
                }
            };
            if note.is_some() {
                self.ask_forward(post, channel, note, window, cx);
                return;
            }
        }
        // After the menu has closed and handed focus back, so the
        // switcher's field keeps it.
        // It lists the other saved servers' channels too (#1679).
        let elsewhere = self.elsewhere(cx);
        let switcher = self.switcher.clone();
        window.on_next_frame(move |window, cx| {
            switcher.update(cx, |switcher, cx| {
                switcher.set_elsewhere(elsewhere, cx);
                switcher.open_to(Pick::Forward(post), window, cx)
            });
        });
    }

    /// Asks for an optional comment before forwarding `post` to `to`.
    fn ask_forward(
        &mut self,
        post: SharedString,
        to: SharedString,
        note: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self.channel_name(&to, cx);
        let forward = self.forward.clone();
        let more = std::mem::take(&mut self.forward_more);
        // After the switcher has closed and handed focus back.
        cx.after_in(MENU_CLOSED, window, move |_, window, cx| {
            forward.update(cx, |view, cx| {
                view.open(post, to, name, note, window, cx);
                view.set_more(more, cx);
            })
        })
        .detach();
    }

    /// Asks for a comment before forwarding `post` to `to` on the saved
    /// server `server` (#1679).
    pub(super) fn ask_forward_to_server(
        &mut self,
        post: SharedString,
        server: SharedString,
        to: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (server_name, name) = self
            .other_server_channels(cx)
            .into_iter()
            .find(|channels| channels.key == server)
            .map(|channels| {
                let name = channels
                    .channels
                    .iter()
                    .find(|(_, row)| row.id == to)
                    .map(|(_, row)| row.name.clone())
                    .unwrap_or_else(|| "the channel".into());
                (channels.name, name)
            })
            .unwrap_or_else(|| ("the other server".into(), "the channel".into()));
        let forward = self.forward.clone();
        let more = std::mem::take(&mut self.forward_more);
        cx.after_in(MENU_CLOSED, window, move |_, window, cx| {
            forward.update(cx, |view, cx| {
                view.open_on_server(post, to, name, server, server_name, window, cx);
                view.set_more(more, cx);
            })
        })
        .detach();
    }

    /// Posts a note to the user's own direct message and stays put
    /// (#1534). Offline it stays in the dialog; with no such message in
    /// the sidebar yet, that message opens with the note in its composer,
    /// as Reply privately does, so nothing typed is lost.
    fn send_self_note(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(live) = &self.live else {
            return;
        };
        if self.connection.is_offline() || live.is_offline() {
            self.self_note.update(cx, |note, cx| {
                note.hold(crate::self_note::Held::Offline, cx)
            });
            return;
        }
        let me: SharedString = live.my_id().to_string().into();
        let Some(channel) = self.direct_channel(&me, cx) else {
            self.self_note.update(cx, |note, cx| note.sent(window, cx));
            cx.set_global(PrivateReply(Some((me.clone(), text))));
            self.open_direct(me, window, cx);
            return;
        };
        live.send(send_online::send_command(&channel, text));
        self.self_note.update(cx, |note, cx| note.sent(window, cx));
        self.offer(
            "self-note",
            t!("self-note-saved"),
            t!("self-note-open"),
            8,
            cx,
            move |this, window, cx| this.open_in_focused_pane(channel.clone(), window, cx),
        );
    }

    /// Asks for a reason and a comment before reporting `target`.
    fn start_flag(
        &mut self,
        target: crate::flag::FlagTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(config) = self.live.as_ref().and_then(|live| live.flag_config()) else {
            self.push_error(t!("flag-unavailable").to_string(), cx);
            return;
        };
        // After the menu has closed and handed focus back.
        let flag = self.flag.clone();
        window.on_next_frame(move |window, cx| {
            flag.update(cx, |flag, cx| flag.open(target, config, window, cx));
        });
    }

    fn flag_post(&mut self, event: &FlagEvent, cx: &mut Context<Self>) {
        let Some(live) = &self.live else {
            self.push_error(t!("flag-offline").to_string(), cx);
            return;
        };
        live.send(Request::FlagPost {
            post_id: event.post.to_string(),
            reason: event.reason.clone(),
            comment: event.comment.clone(),
        });
        self.toast("flag", t!("flag-sent"), 4, cx);
    }

    /// Opens the switcher to pick where the user's own message goes
    /// (#1794).
    pub(super) fn start_move_mine(
        &mut self,
        post: SharedString,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        let Some(from) = self.channel_of_post(&post) else {
            return;
        };
        let switcher = self.switcher.clone();
        window.on_next_frame(move |window, cx| {
            switcher.update(cx, |switcher, cx| {
                switcher.open_to(Pick::MoveMine { post, from }, window, cx)
            });
        });
    }

    /// The channel `post` is in, if sync has it.
    fn channel_of_post(&self, post: &str) -> Option<SharedString> {
        Some(self.live.as_ref()?.post_channel(post)?.into())
    }

    /// Reposts the user's message `post` as a reply in the thread `root`
    /// of its own channel, then deletes the original (#1895).
    fn move_into_thread(&mut self, post: SharedString, root: SharedString, cx: &mut Context<Self>) {
        let Some(channel) = self.channel_of_post(&post) else {
            return;
        };
        self.repost_mine(post, channel, Some(root), cx);
    }

    /// Posts the user's message `post` in `channel`, or in its thread
    /// `root`; the original goes once the server has the copy, so a failed
    /// send loses nothing (#1794).
    fn repost_mine(
        &mut self,
        post: SharedString,
        channel: SharedString,
        root: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = &self.live else {
            return;
        };
        if self.connection.is_offline() || live.is_offline() {
            self.push_error(t!("switcher-send-offline").to_string(), cx);
            return;
        }
        let Some((message, _)) = live.post_content(&post) else {
            return;
        };
        let pending = nudges::pending_id(live.my_id());
        live.send(Command::SendPost {
            pending_post_id: pending.clone(),
            channel_id: channel.to_string(),
            root_id: root.as_ref().map(ToString::to_string).unwrap_or_default(),
            message,
            file_ids: Vec::new(),
            local_files: Vec::new(),
            props: embeds::send_props(true),
            kind: String::new(),
            priority: None,
        });
        self.moving_mine.push(MovingMine {
            pending,
            original: post,
            channel,
            root,
        });
    }

    /// Deletes a moved message's original once its copy is sent (#1794),
    /// and says where it went.
    fn moved_mine(&mut self, pending: &str, cx: &mut Context<Self>) {
        let Some(at) = self
            .moving_mine
            .iter()
            .position(|moving| moving.pending == pending)
        else {
            return;
        };
        let MovingMine {
            original,
            channel,
            root,
            ..
        } = self.moving_mine.remove(at);
        self.send(Command::DeletePost {
            post_id: original.to_string(),
        });
        let moved = match root {
            Some(_) => t!("chan-moved-into-thread"),
            None => t!("chan-moved-mine"),
        };
        self.offer(
            "moved-mine",
            moved,
            t!("switcher-sent-open"),
            8,
            cx,
            move |this, window, cx| match root.clone() {
                Some(root) => this.open_recent_thread(channel.clone(), root, window, cx),
                None => this.open_in_focused_pane(channel.clone(), window, cx),
            },
        );
    }

    /// Moves `post`'s thread: the switcher picks where, among the shown
    /// team's channels and conversations other than its own.
    fn start_move_thread(
        &mut self,
        post: SharedString,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        let Some(from) = self.channel_of_post(&post) else {
            return;
        };
        // After the menu has closed and handed focus back, so the
        // switcher's field keeps it.
        let switcher = self.switcher.clone();
        window.on_next_frame(move |window, cx| {
            switcher.update(cx, |switcher, cx| {
                switcher.open_to(Pick::MoveThread { post, from }, window, cx)
            });
        });
    }

    /// Asks "Move thread to …?" once the switcher picked `to`.
    fn ask_move_thread(
        &mut self,
        post: SharedString,
        to: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let kind = |id: &str| {
            self.sidebar
                .read(cx)
                .model()
                .row(id)
                .map(|row| row.kind.clone())
        };
        let from = self.live.as_ref().and_then(|live| live.post_channel(&post));
        let private = |kind: Option<crate::sidebar::ChannelKind>| {
            !matches!(kind, Some(crate::sidebar::ChannelKind::Public))
        };
        let access_changes = private(kind(&to)) || from.is_none_or(|from| private(kind(&from)));
        self.moving = Some(MoveThread {
            name: self.channel_name(&to, cx),
            post,
            to,
            access_changes,
        });
        // After the switcher has closed and handed focus back.
        let handle = self.move_thread_dialog.clone();
        cx.after_in(MENU_CLOSED, window, move |_, window, cx| {
            handle.open(window, cx)
        })
        .detach();
    }

    fn move_thread(&mut self, moving: MoveThread, cx: &mut Context<Self>) {
        let Some(live) = &self.live else {
            self.push_error(t!("move-thread-offline").to_string(), cx);
            return;
        };
        live.send(Request::MoveThread {
            post_id: moving.post.to_string(),
            channel_id: moving.to.to_string(),
        });
        self.toast(
            "move-thread",
            t!("move-thread-moved", name = moving.name.to_string()),
            4,
            cx,
        );
    }

    /// Reveals a burn-on-read post, asks before burning one now, or drops
    /// one whose time ran out.
    fn burn_request(
        &mut self,
        request: &crate::burn::BurnRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::burn::BurnRequest;
        match request {
            BurnRequest::Reveal(post) => match &self.live {
                Some(live) => live.send(Request::RevealPost {
                    post_id: post.to_string(),
                }),
                None => self.push_error(t!("burn-reveal-offline").to_string(), cx),
            },
            BurnRequest::Now { post, mine } => {
                self.burning = Some((post.clone(), *mine));
                let handle = self.burn_dialog.clone();
                window.on_next_frame(move |window, cx| handle.open(window, cx));
                cx.notify();
            }
            BurnRequest::Expired(post) => {
                self.send(Request::ForgetPost {
                    post_id: post.to_string(),
                });
            }
        }
    }

    fn burn_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mine = self.burning.as_ref().is_some_and(|(_, mine)| *mine);
        Confirm {
            id: "burn".into(),
            host: Some("burn.dialog".into()),
            title: t!("burn-confirm-title"),
            detail: if mine {
                t!("burn-confirm-sender")
            } else {
                t!("burn-confirm-receiver")
            },
            cancel: t!("prefs-cancel"),
            action: t!("burn-confirm"),
            destructive: true,
            ..Default::default()
        }
        .ask(&self.burn_dialog, window, cx, move |this, _, cx| {
            if let Some((post, _)) = this.burning.take() {
                match &this.live {
                    Some(live) => live.send(Request::BurnPost {
                        post_id: post.to_string(),
                    }),
                    None => this.say_offline("delete the message", cx),
                }
            }
        })
    }

    fn move_thread_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (name, access_changes) = self
            .moving
            .as_ref()
            .map(|moving| (moving.name.to_string(), moving.access_changes))
            .unwrap_or_default();
        let mut detail = t!("move-thread-detail").to_string();
        if access_changes {
            detail = format!("{detail} {}", t!("move-thread-access"));
        }
        Confirm {
            id: "move-thread".into(),
            host: Some("move-thread.dialog".into()),
            title: t!("move-thread-title", name = name),
            detail: detail.into(),
            cancel: t!("prefs-cancel"),
            action: t!("move-thread-confirm"),
            destructive: true,
            ..Default::default()
        }
        .ask(&self.move_thread_dialog, window, cx, move |this, _, cx| {
            if let Some(moving) = this.moving.take() {
                this.move_thread(moving, cx);
            }
        })
    }

    /// Marks a channel unread, here and on the server: from its first
    /// message after `since`, to undo "Mark as read" (#1539), or at 0 from
    /// its newest.
    fn mark_channel_unread(&mut self, id: SharedString, since: i64, cx: &mut Context<Self>) {
        if self.refused_offline("mark unread", cx) {
            return;
        }
        self.send(Command::MarkChannelUnread {
            channel_id: id.to_string(),
            after_ms: since,
        });
        self.show_unread(id, cx);
    }

    fn show_unread(&mut self, id: SharedString, cx: &mut Context<Self>) {
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.mark_unread(&id, cx));
        // The open channel stays unread until the user leaves and comes
        // back.
        if self.shown_channel(cx).as_ref() == Some(&id) {
            self.kept_unread = Some(id);
        }
    }

    /// Keeps a shown notification for Recent notifications (#1635).
    fn remember_notification(&mut self, notification: &Notification) {
        recent_notifications::remember(
            &mut self.recent_notified,
            notification,
            Timestamp::now().as_millisecond(),
        );
    }

    /// What each signed-in server says about its build, in rail order,
    /// for About Matty.
    fn about_servers(&self, cx: &App) -> Vec<ServerAbout> {
        if preview::enabled() {
            return preview::about();
        }
        let settings = settings::get(cx);
        let saved = settings.servers.iter().filter_map(|account| {
            let config = self.watches.get(&account.data_key())?.config()?;
            Some(ServerAbout::of(&account.server, config))
        });
        about::servers_shown(
            saved,
            cx.try_global::<ServerAbout>(),
            settings
                .account
                .as_ref()
                .map(|account| account.server.as_str()),
        )
    }

    /// Forgets what the shown server said about itself, its session over
    /// or another server shown, and takes it out of an open About Matty. The
    /// messages waiting to go to it are out of the banner too.
    fn forget_server_about(&mut self, cx: &mut Context<Self>) {
        self.queued = 0;
        self.outbox.clear();
        about::forget_server(cx);
        self.refresh_about(cx);
        if UserGroups::available(cx) {
            cx.remove_global::<UserGroups>();
            self.account.update(cx, |view, cx| view.refresh_items(cx));
        }
    }

    /// An open About Matty lists the servers signed in now.
    fn refresh_about(&mut self, cx: &mut Context<Self>) {
        let servers = self.about_servers(cx);
        self.about
            .update(cx, |about, cx| about.set_servers(servers, cx));
    }

    /// The palette's Matty commands: the signed-in account's, then About
    /// Matty, which the server menu and Help offer too, signed in or not.
    fn app_commands(&self, cx: &mut Context<Self>) -> Option<(SharedString, Vec<ChannelCommand>)> {
        let (group, mut commands) = self
            .account_commands(cx)
            .unwrap_or_else(|| (t!("palette-group-matty"), Vec::new()));
        commands.extend(self.menu_commands(cx));
        let run: crate::channel::CommandRun =
            Rc::new(|window, cx| window.dispatch_action(Box::new(ShowAbout), cx));
        commands.push(ChannelCommand {
            id: "app.about".into(),
            label: t!("about-label"),
            run,
        });
        #[cfg(not(target_family = "wasm"))]
        commands.extend(calls::commands(cx));
        Some((group, commands))
    }

    /// The palette's rows for where focus is: the selected message's, then
    /// its channel's and composer's, which lead the list with a message
    /// selected and follow the keymap without. In split view they are the
    /// focused pane's.
    fn palette_groups(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> (Vec<CommandGroup>, Vec<CommandGroup>) {
        // In the thread pane, its selected message's commands (#1589).
        let pane = self.right_pane.clone();
        let in_pane = self.right_pane_open
            && gpui_kit::Focusable::focus_handle(pane.read(cx), cx).contains_focused(window, cx);
        let second = self.second_focused();
        let view = if second {
            self.shown_split()
                .and_then(|split| split.read(cx).channel_view().cloned())
        } else {
            (self.selected_channel.is_some() && !self.threads_open && !self.drafts_open)
                .then(|| self.channel.clone())
        };
        let selected = if in_pane {
            pane.update(cx, |pane, cx| pane.selected_commands(cx))
        } else {
            view.as_ref()
                .and_then(|view| view.update(cx, |view, cx| view.selected_commands(cx)))
        };
        let mut composer = None;
        if in_pane {
            composer = pane.update(cx, |pane, cx| pane.composer_commands(window, cx));
        }
        let mut groups = Vec::new();
        if let Some(view) = view {
            let (group, mut commands) = view.update(cx, |view, cx| view.commands(cx));
            if let Some(id) = view.read(cx).model().map(|model| model.id.clone()) {
                let (main, channel) = (cx.weak_entity(), id.clone());
                commands.push(ChannelCommand {
                    id: "channel.mark-read".into(),
                    label: t!("palette-mark-read"),
                    run: Rc::new(move |_, cx| {
                        main.update(cx, |this, cx| {
                            if second {
                                this.mark_pane_read(&channel, cx);
                            } else {
                                this.mark_open_channel_read(cx);
                            }
                        })
                        .ok();
                    }),
                });
                commands.extend(
                    self.sidebar
                        .update(cx, |sidebar, cx| sidebar.row_commands(&id, cx)),
                );
            }
            groups.push((group, commands));
            if composer.is_none() {
                composer = view.update(cx, |view, cx| view.composer_commands(window, cx));
            }
        }
        groups.extend(composer);
        match selected {
            Some(selected) => {
                groups.insert(0, selected);
                (groups, Vec::new())
            }
            None => (Vec::new(), groups),
        }
    }

    /// What the account menu and the server menu offer, and each page of
    /// Settings.
    fn menu_commands(&self, cx: &mut Context<Self>) -> Vec<ChannelCommand> {
        if self.login.is_some() {
            return Vec::new();
        }
        let mut commands = self.account.read(cx).commands().to_vec();
        commands.extend_from_slice(self.teams_model.read(cx).commands());
        commands.extend(settings_pages::Section::shown().map(|section| {
            let label = t!("palette-settings-page", page = section.label().to_string());
            Self::command(cx, section.id(), label, move |this, window, cx| {
                this.open_settings(section, window, cx)
            })
        }));
        commands
    }

    /// Palette commands for Matty itself (#1626): "Messages waiting for a
    /// reply" while any of this account's are.
    fn account_commands(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<(SharedString, Vec<ChannelCommand>)> {
        let settings = settings::get(cx);
        let account = settings.account.as_ref()?.data_key();
        let waiting = settings
            .nudges
            .iter()
            .filter(|nudge| nudge.account == account)
            .count();
        let mut commands = Vec::new();
        if !self.recent_notified.is_empty() {
            commands.push(Self::command(
                cx,
                "app.recent-notifications",
                t!("palette-recent-notifications"),
                |this, window, cx| this.open_recent_notifications(window, cx),
            ));
        }
        if waiting > 0 {
            commands.push(Self::command(
                cx,
                "app.waiting-for-reply",
                t!("palette-waiting", count = waiting),
                |this, window, cx| {
                    this.open_settings_at(
                        settings_pages::Section::Notifications,
                        "preferences.reply-reminders",
                        window,
                        cx,
                    )
                },
            ));
        }
        // "Remind me in a while" (#1700), and how many wait.
        let memo = match settings.memos.len() {
            0 => t!("palette-memo"),
            memos => t!("palette-memo-waiting", count = memos),
        };
        commands.push(Self::command(cx, "app.memo", memo, |this, window, cx| {
            this.open_memo(window, cx)
        }));
        // Mark read except mentions (#1704), when it would read any.
        let quiet_unread = self.sidebar.read(cx).unread_without_mentions().len();
        if quiet_unread > 0 {
            commands.push(Self::command(
                cx,
                "app.read-except-mentions",
                t!("palette-read-except", count = quiet_unread),
                |this, _, cx| this.mark_read_except_mentions(cx),
            ));
        }
        // What I wrote today or yesterday (#1703), for a stand-up.
        for (id, days_back, label) in [
            ("app.wrote-today", 0, t!("palette-wrote-today")),
            ("app.wrote-yesterday", 1, t!("palette-wrote-yesterday")),
        ] {
            commands.push(Self::command(cx, id, label, move |this, window, cx| {
                this.search_wrote(days_back, window, cx)
            }));
        }
        // This week and last, for a weekly report (#1777).
        for (id, weeks_back, label) in [
            ("app.wrote-this-week", 0, t!("palette-wrote-this-week")),
            ("app.wrote-last-week", 1, t!("palette-wrote-last-week")),
        ] {
            commands.push(Self::command(cx, id, label, move |this, window, cx| {
                this.search_wrote_week(weeks_back, window, cx)
            }));
        }
        // A hand-over note of what is waiting on the user (#1747).
        commands.push(Self::command(
            cx,
            "app.copy-open-items",
            t!("palette-copy-open-items"),
            |this, _, cx| this.copy_open_items(cx),
        ));
        // Screen sharing mode (#1686).
        let sharing = if user_notes::sharing(cx) {
            t!("sharing-stop-command")
        } else {
            t!("sharing-start-command")
        };
        commands.push(Self::command(
            cx,
            "app.screen-sharing",
            sharing,
            |this, _, cx| this.toggle_screen_sharing(cx),
        ));
        // The other lists of things waiting on the user (#1662).
        type Open = fn(&mut MainWindow, &mut Context<MainWindow>);
        let plate: [(usize, &'static str, SharedString, Open); 3] = [
            (
                self.sidebar.read(cx).model().drafts,
                "app.plate-drafts",
                t!(
                    "palette-plate-drafts",
                    count = self.sidebar.read(cx).model().drafts
                ),
                Self::show_drafts,
            ),
            (
                Scheduled::read(cx).len(),
                "app.plate-scheduled",
                t!("palette-plate-scheduled", count = Scheduled::read(cx).len()),
                Self::show_scheduled,
            ),
            (
                thread_snooze::snoozed(Timestamp::now().as_millisecond(), cx),
                "app.plate-snoozed",
                t!(
                    "palette-plate-snoozed",
                    count = thread_snooze::snoozed(Timestamp::now().as_millisecond(), cx)
                ),
                Self::show_threads,
            ),
        ];
        for (count, id, label, open) in plate {
            if count == 0 {
                continue;
            }
            commands.push(Self::command(cx, id, label, move |this, _, cx| {
                open(this, cx)
            }));
        }
        (!commands.is_empty()).then(|| (t!("palette-group-matty"), commands))
    }

    /// Asks where to save the search results shown as Markdown (#1868)
    /// and says how it went. The web build shows no Save button.
    #[cfg_attr(target_family = "wasm", allow(unused_variables))]
    fn save_search_results(
        &mut self,
        saved: &crate::right_pane::SavedResults,
        cx: &mut Context<Self>,
    ) {
        #[cfg(not(target_family = "wasm"))]
        {
            let now = clock::now();
            let clock = ClockFormat::current(cx);
            let text = right_pane::results_text(saved, &now, clock, |post| self.permalink(post));
            let count = saved.results.len();
            let toasts = self.toasts.clone();
            let writing = channel::save_as(
                "search-results.md", // i18n-ignore
                text,
                cx,
            );
            cx.spawn(async move |_, cx| {
                let notice = match writing.await {
                    None => return,
                    Some(Ok(file)) => t!("notice-search-saved", count = count, file = file),
                    Some(Err(())) => t!("notice-search-save-failed"),
                };
                toasts.update(cx, |toasts, cx| {
                    toasts.push(
                        "search-saved",
                        Notice::new(notice).timeout(Duration::from_secs(4)),
                        cx,
                    );
                });
            })
            .detach();
        }
    }

    /// Starts a new message in `channel` quoting a thread reply, so a
    /// side topic moves out of the thread (#1731). Nothing is sent.
    fn continue_in_channel(
        &mut self,
        channel: SharedString,
        quote: &QuoteCopy,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let link = self.permalink(&quote.post);
        let text = format!("{}\n\n", quote.text(link.as_deref()).trim_end());
        cx.set_global(crate::channel::ChannelQuote(Some((channel.clone(), text))));
        self.open_channel(channel, window, cx);
        // A channel already on screen gets no new model to take the quote.
        self.channel
            .update(cx, |view, cx| view.take_private_reply(window, cx));
    }

    /// A category's public channels as a Markdown list of links (#1743),
    /// to post for a new colleague. Offline, the names alone.
    fn copy_channel_list(&mut self, rows: &[(SharedString, SharedString)], cx: &mut Context<Self>) {
        let form = settings::get(cx).copied_links;
        let lines: Vec<String> = rows
            .iter()
            .map(
                |(id, name)| match self.live.as_ref().and_then(|live| live.channel_link(id)) {
                    Some(link) => format!("- {}", channel::titled_link(name, &form.form(link))),
                    None => format!("- {name}"),
                },
            )
            .collect();
        cx.write_to_clipboard(ClipboardItem::new_string(lines.join("\n")));
        self.toast(
            "copy-channel-list",
            t!("notice-channel-list-copied", count = lines.len()),
            4,
            cx,
        );
    }

    /// Tells the user something failed, in one sentence, for eight seconds,
    /// with a Dismiss button.
    pub fn push_error(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.push_error_with(text, None, cx);
    }

    /// Puts an earlier version of an own post back (#963), with Undo on a
    /// notice, as the web app does.
    fn restore_version(
        &mut self,
        post: SharedString,
        text: &SharedString,
        current: SharedString,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        live.send(Command::EditPost {
            post_id: post.to_string(),
            message: text.to_string(),
            file_ids: None,
        });
        live.show_edit_history(&post);
        self.offer(
            "edit-history.restored",
            t!("notice-version-restored"),
            t!("notice-undo"),
            6,
            cx,
            move |this, _, _| {
                if let Some(live) = this.live.as_mut() {
                    live.send(Command::EditPost {
                        post_id: post.to_string(),
                        message: current.to_string(),
                        file_ids: None,
                    });
                    live.show_edit_history(&post);
                }
            },
        );
    }

    /// `push_error` with a Retry button when there is something to retry.
    fn push_error_with(
        &mut self,
        text: impl Into<SharedString>,
        retry: Option<Retry>,
        cx: &mut Context<Self>,
    ) {
        let text = text.into();
        let notice = Notice::new(text.clone()).timeout(Duration::from_secs(8));
        let notice = match retry {
            Some(retry) => notice.action("Retry", retry),
            None => notice.cancel("Dismiss"),
        };
        self.show_notice(format!("error.{text}"), notice, cx);
    }

    fn apply(&mut self, change: &ChangeSet, window: &mut Window, cx: &mut Context<Self>) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        if let Some(change) = crate::interactive_dialog::DialogChange::from_change(change) {
            // A dialog opens where the user is; a pop-out shows its own.
            let here = !popout::active(cx);
            let sources = || live.menu_sources();
            self.interactive_dialog.update(cx, |dialog, cx| {
                dialog.apply(change, here, sources, window, cx)
            });
        }
        if let ChangeSet::Wrote { channel_id } = change {
            self.answer_direct(channel_id);
        }
        if let ChangeSet::Sent {
            pending_post_id, ..
        } = change
        {
            self.moved_mine(pending_post_id, cx);
        }
        if let ChangeSet::Sent {
            pending_post_id,
            post_id,
        } = change
            && !settings::get(cx).nudges.is_empty()
        {
            let mut nudges = settings::get(cx).nudges.clone();
            if nudges::rekey(&mut nudges, pending_post_id, post_id) {
                settings::change(cx, |s| s.nudges = nudges);
            }
        }
        let seen = matches!(change, ChangeSet::ThreadList { .. })
            .then(|| self.seen_thread(window, cx))
            .flatten();
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let update = live.apply_seeing(change, seen.as_deref());
        crate::offline::take_back(change, &self.toasts, cx);
        self.channel
            .update(cx, |view, cx| view.date_refused(change, cx));
        self.apply_update(update, window, cx);
        self.answered(change, window, cx);
        self.slash_change(change, window, cx);
    }

    /// Hands a dialog the answer it asked for: what [`Live`] has no use for.
    fn answered(&mut self, change: &ChangeSet, window: &mut Window, cx: &mut Context<Self>) {
        // Refused, whether offline or by the server: it can be asked again.
        if let ChangeSet::Failed(failure) = change {
            match failure.action() {
                Some("send a test notification") => self.test_notification_sent = false,
                Some("answer the terms of service") => {
                    if let Some(terms) = &mut self.terms {
                        terms.busy = false;
                    }
                }
                _ => {}
            }
            cx.notify();
        }
        match change {
            ChangeSet::Gifs {
                query,
                offset,
                page,
            } => crate::gifs::answered(query, *offset, page.as_deref(), cx),
            ChangeSet::Sessions(sessions) => self
                .security
                .update(cx, |view, cx| view.set_sessions(sessions.clone(), cx)),
            ChangeSet::AuthorizedApps(apps) => self
                .security
                .update(cx, |view, cx| view.set_apps(apps.clone(), cx)),
            ChangeSet::MfaSecret(secret) => self.security.update(cx, |view, cx| {
                view.set_mfa_secret(secret.clone(), window, cx)
            }),
            ChangeSet::Mfa(on) => {
                // Turned on: the account loads now, so the setup page goes.
                if *on && std::mem::take(&mut self.mfa_setup) {
                    cx.notify();
                }
                self.security
                    .update(cx, |view, cx| view.mfa_changed(Ok(*on), window, cx));
            }
            ChangeSet::AccessTokens { created, tokens } => {
                let tokens = AccessTokens {
                    created: created.clone(),
                    tokens: tokens.clone(),
                };
                self.security
                    .update(cx, |view, cx| view.set_tokens(Ok(tokens), window, cx));
            }
            ChangeSet::PasswordChanged => self
                .security
                .update(cx, |view, cx| view.password_changed(Ok(()), window, cx)),
            ChangeSet::Deactivated => {
                self.security
                    .update(cx, |view, cx| view.deactivated(Ok(()), window, cx));
                // The server ended every session; this one goes the way of a
                // sign out, forgetting the server and its cache.
                self.sign_out(window, cx);
            }
            ChangeSet::Integrations(all) => self
                .integrations
                .update(cx, |view, cx| view.set(Ok(all.clone()), cx)),
            ChangeSet::OwnProfileAttributes { fields, values } => {
                self.profile_editor.update(cx, |editor, cx| {
                    editor.set_attributes(fields, values, window, cx)
                })
            }
            // Left on another device: as in the web app, the channel you were
            // in closes, with no notice, since you did it yourself.
            ChangeSet::LeftChannel { channel_id } => {
                self.channel_gone(channel_id.clone().into(), window, cx);
            }
            ChangeSet::Scheduled(posts) => self.scheduled_changed(posts.clone(), cx),
            ChangeSet::LinkResolved { query, answer } => {
                self.link_resolved(query.clone(), answer.clone(), window, cx)
            }
            ChangeSet::Deleting(held) => {
                if crate::held_deletes::set(held, cx) {
                    cx.refresh_windows();
                }
            }
            ChangeSet::Failed(
                CommandError::Server {
                    action: "create channel",
                    ..
                }
                | CommandError::Offline {
                    action: "create channel",
                },
            ) => self.pending_like = None,
            ChangeSet::Failed(
                failed @ (CommandError::Server { action, .. } | CommandError::Offline { action }),
            ) => {
                let Some(asked) = RefusedIn::of(action) else {
                    return;
                };
                let error = match failed {
                    CommandError::Server { error, .. } => SharedString::from(error.clone()),
                    _ => t!("offline-dialog"),
                };
                if asked == RefusedIn::Integrations {
                    return self
                        .integrations
                        .update(cx, |view, cx| view.set(Err(error), cx));
                }
                self.security.update(cx, |view, cx| match asked {
                    RefusedIn::Integrations => {}
                    RefusedIn::AccessTokens => view.set_tokens(Err(error), window, cx),
                    RefusedIn::Mfa => view.mfa_changed(Err(error), window, cx),
                    RefusedIn::Deactivate => view.deactivated(Err(error), window, cx),
                    RefusedIn::Password => view.password_changed(Err(error), window, cx),
                })
            }
            _ => {}
        }
    }

    /// What follows the sidebar's rows, each time they change.
    fn sidebar_changed(&mut self, cx: &mut Context<Self>) {
        let version = self.sidebar.read(cx).model_version();
        if version == self.last_sidebar_version {
            return;
        }
        self.last_sidebar_version = version;
        self.update_badge(cx);
        // The profile card says when a direct message last moved
        // (#1860).
        let talked = self
            .sidebar
            .read(cx)
            .model()
            .rows()
            .filter_map(|row| {
                let person = row.person.clone()?;
                (matches!(row.kind, crate::sidebar::ChannelKind::Direct { .. })
                    && row.active_at > 0)
                    .then_some((person, row.active_at))
            })
            .collect();
        crate::profile::TalkedAt::set(talked, cx);
        // The end of the open channel offers the next unread (#1857).
        self.offer_next_unread(cx);
    }

    /// Shows what sync's latest change means for the window.
    fn apply_update(&mut self, mut update: Update, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((teams, current)) = update.teams.take() {
            self.show_rail_teams(teams, current, window, cx);
        }
        if let Some(name) = update.team_name.take() {
            self.browse
                .update(cx, |browse, cx| browse.set_team_name(name.clone(), cx));
            self.sidebar
                .update(cx, |sidebar, cx| sidebar.set_team_name(name, cx));
        }
        if let Some(teams) = update.joinable.take() {
            self.join_team_view
                .update(cx, |view, cx| view.set_teams(teams, cx));
        }
        if let Some((team_id, invite_link, people)) = update.team_invitees.take()
            && self.inviting_team.as_ref() == Some(&team_id)
        {
            self.team_invite_view.update(cx, |view, cx| {
                view.set_profiles(people, cx);
                view.set_invite_link(invite_link, cx);
            });
        }
        if let Some((team_id, people)) = update.team_people.take() {
            self.team_members
                .update(cx, |view, cx| view.set_people(&team_id, people, cx));
        }
        if let Some((groups, mine)) = update.groups.take() {
            UserGroups::set(&groups, mine, cx);
            self.account.update(cx, |view, cx| view.refresh_items(cx));
        }
        if let Some((group_id, people, total)) = update.group_members.take() {
            let me = self.live.as_ref().map_or("", |live| live.my_id());
            let people: Vec<TeamPerson> = people
                .into_iter()
                .map(|profile| TeamPerson {
                    me: profile.user_id.as_ref() == me,
                    profile,
                    admin: false,
                })
                .collect();
            let user_ids: Vec<SharedString> = people
                .iter()
                .map(|person| person.profile.user_id.clone())
                .collect();
            self.channel.update(cx, |view, cx| {
                view.set_group_members(&group_id, &user_ids, window, cx)
            });
            self.team_members.update(cx, |view, cx| {
                view.set_group_total(&group_id, total, cx);
                view.set_people(&group_id, people, cx);
            });
        }
        if let Some(team) = update.team_settings.take() {
            self.team_settings
                .update(cx, |view, cx| view.set_team(team, window, cx));
        }
        if let Some(url) = update.remote_image.take() {
            gifs::image_landed(&url, cx);
        }
        if let Some(terms) = update.terms.take() {
            self.set_terms(terms, cx);
        }
        if let Some((id, channel, remover)) = update.removed_from.take() {
            // As in the web app, the channel you were in closes.
            self.channel_gone(id, window, cx);
            self.show_notice(
                "removed-from-channel",
                Notice::new(t!("removed-title", channel = channel.to_string()))
                    .description(t!(
                        "removed-detail",
                        remover = remover.to_string(),
                        channel = channel.to_string()
                    ))
                    .timeout(Duration::from_secs(8)),
                cx,
            );
        }
        if update.mfa_required {
            self.mfa_setup = true;
            cx.notify();
        }
        for report in std::mem::take(&mut update.invites) {
            self.invite_notice(report, cx);
        }
        if let Some(team) = update.team_joined.take() {
            self.joining = Some(team);
            self.arrive_in_joined_team(window, cx);
        }
        if let Some(channels) = update.directory.take() {
            // `~` offers the public channels the user isn't in after their
            // own.
            let others: Arc<[_]> = channels
                .iter()
                .filter(|channel| !channel.joined && !channel.archived && !channel.private)
                .map(|channel| {
                    ChannelRow::new(
                        channel.id.clone(),
                        channel.name.clone(),
                        crate::sidebar::ChannelKind::Public,
                    )
                    .handle(channel.handle.clone())
                })
                .collect();
            cx.set_global(crate::channel::OtherChannels(others));
            self.browse
                .update(cx, |browse, cx| browse.set_channels(channels, cx));
        }
        if let Some((term, people)) = update.suggested.take() {
            self.channel.update(cx, |channel, cx| {
                channel.set_suggested(term.clone(), people.clone(), cx)
            });
            for pane in self.thread_panes(cx).map(Entity::clone) {
                pane.update(cx, |pane, cx| {
                    pane.set_suggested(term.clone(), people.clone(), cx)
                });
            }
            self.new_message
                .update(cx, |view, cx| view.add_found(people, cx));
        }
        if let Some((date, post)) = update.date_jump.take() {
            self.channel
                .update(cx, |view, cx| view.date_found(&date, post, window, cx));
        }
        if let Some(teams) = update.convert_teams.take() {
            let current = self
                .live
                .as_ref()
                .and_then(|live| live.team().map(str::to_owned));
            self.channel.update(cx, |view, cx| {
                view.set_convert_teams(teams, current.as_deref(), cx)
            });
        }
        if let Some(people) = update.addable.take() {
            self.channel
                .update(cx, |view, cx| view.set_addable(people, cx));
        }
        if let Some(people) = update.people.take() {
            self.group_editor
                .update(cx, |view, cx| view.set_people(people.clone(), cx));
            self.new_message
                .update(cx, |view, cx| view.set_profiles(people, cx));
        }
        // Only while the pane still shows that kind of listing.
        if let Some(files) = update.channel_files.take()
            && self.right_pane_open
        {
            show_files(&self.right_pane, files, cx);
        }
        if let Some((id, posts)) = update.peeked.take() {
            self.sidebar
                .update(cx, |sidebar, cx| sidebar.set_peek(id, posts, cx));
        }
        // Unsaving, here or elsewhere, leaves a done mark behind.
        if let Some(saved) = update.saved.take() {
            let stale = saved_done::stale(&saved, cx);
            if !stale.is_empty() {
                saved_done::set(&stale, false, cx);
            }
            // So does a note on it (#1535), once the notes have loaded with
            // the saved list.
            if saved_done::loaded(cx) {
                for key in user_notes::stale_saved(&saved, cx) {
                    user_notes::set(&key, "", cx);
                }
            }
            // Saved again by Undo: its note, date and done mark come back.
            if self
                .resaving
                .as_ref()
                .is_some_and(|again| saved.contains(&again.post))
                && let Some(Resaving { post, notes, done }) = self.resaving.take()
            {
                for (key, note) in notes {
                    user_notes::set(&key, &note, cx);
                }
                if done {
                    saved_done::set(&[post], true, cx);
                }
            }
        }
        if let Some(listing) = update.listing.take()
            && self.right_pane_open
            && self.right_pane.read(cx).content().is_some_and(|shown| {
                std::mem::discriminant(shown) == std::mem::discriminant(&listing)
            })
        {
            self.right_pane
                .update(cx, |pane, cx| pane.set_content(Some(listing), cx));
        }
        if let Some(model) = update.search.take() {
            show_search(&self.right_pane, model, window, cx);
        }
        if let Some(id) = update.join_failed.take() {
            self.browse
                .update(cx, |browse, cx| browse.set_joined(&id, false, cx));
        }
        if let Some(categories) = update.categories.take() {
            if !self.sidebar_shown {
                // Launch-to-sidebar time, read against "matty starting" (#54).
                tracing::info!("first sidebar from sync shown");
                self.sidebar_shown = true;
            }
            // Pop-outs left open last time come back over this sidebar (#222).
            if let Some(live) = &self.live {
                popout::restore(live, cx);
            }
            self.restore_split(window, cx);
            self.greet_once(window, cx);
            let selected = self.place();
            let (changed, model) = self.sidebar.update(cx, |sidebar, cx| {
                let mut model = sidebar.model().clone();
                model.loading = false;
                model.categories = categories;
                model.selected = selected;
                let changed = sidebar.set_model(model, cx);
                (changed, sidebar.model().clone())
            });
            // An unchanged sidebar leaves the switcher and the `~` lists as
            // they are: presence and unread events repeat a lot (#787).
            if changed {
                self.file_by_rules(&model.categories, cx);
                self.time_next_unmute(cx);
                let targets = crate::channel::move_targets(&model.categories);
                let favorite = self
                    .shown_channel(cx)
                    .is_some_and(|id| model.is_favorite(&id));
                self.channel.update(cx, |channel, cx| {
                    channel.set_categories(targets, cx);
                    channel.set_favorite(favorite, cx);
                });
                self.switcher
                    .update(cx, |switcher, cx| switcher.set_model(&model, cx));
                // Drafts names their channels from the sidebar, and counts
                // only the team's.
                self.refresh_drafts(cx);
                // `~` completes from the sidebar's channels in both composers.
                let directory: Arc<[_]> = model.rows().cloned().collect();
                for pane in self.thread_panes(cx).map(Entity::clone) {
                    pane.update(cx, |pane, _| pane.set_directory(directory.clone()));
                }
                self.channel
                    .update(cx, |channel, _| channel.set_directory(directory));
            }
            // The demo opens on its first favorite, so it starts mid-story.
            if crate::demo()
                && self.selected_channel.is_none()
                && let Some(first) = model.categories.iter().find_map(|c| c.rows.first())
            {
                self.open_channel(first.id.clone(), window, cx);
            }
            self.channel
                .update(cx, |view, cx| view.set_connected(true, cx));
            self.continue_triage(window, cx);
            self.open_first_channel(window, cx);
            self.open_pending_page(window, cx);
            self.open_pending_link(window, cx);
        }
        match update.channel.take() {
            Some(ChannelUpdate::Replace(model)) => {
                // An open Channel info follows the channel, as the official
                // one does: another channel, or this one archived or back.
                let stale_info = match self.right_pane.read(cx).content() {
                    Some(RightPaneContent::ChannelInfo(info)) => {
                        info.id != model.id || info.archived != model.archived
                    }
                    _ => false,
                };
                let opened = self.pending_open.take_if(|pending| pending.id == model.id);
                let failed = self.live.as_ref().is_some_and(Live::posts_failed);
                self.channel.update(cx, |view, cx| {
                    view.set_model(Some(*model), window, cx);
                    view.set_load_failed(failed, cx);
                });
                if let Some((at_start, at_end, failed)) = opened.and_then(|pending| pending.history)
                {
                    self.channel.update(cx, |view, cx| {
                        view.set_history(at_start, at_end, failed, cx)
                    });
                }
                if stale_info {
                    self.refresh_channel_info(cx);
                }
            }
            Some(patch) => self
                .channel
                .update(cx, |view, cx| update_posts(view, patch, window, cx)),
            None => {}
        }
        // While a switch waits for the new channel's posts, the previous
        // channel stays on screen: what sync says of the new one waits for
        // its model, which carries the rest of it.
        let pending = self.pending_open.is_some();
        if let Some(history) = update.history.take() {
            match &mut self.pending_open {
                Some(pending) => pending.history = Some(history),
                None => self.channel.update(cx, |view, cx| {
                    let (at_start, at_end, failed) = history;
                    view.set_history(at_start, at_end, failed, cx)
                }),
            }
        }
        if let Some(failed) = update.posts_failed.take().filter(|_| !pending) {
            self.channel
                .update(cx, |view, cx| view.set_load_failed(failed, cx));
        }
        if let Some(name) = update.renamed.take().filter(|_| !pending) {
            self.channel
                .update(cx, |view, cx| view.rename(name, window, cx));
        }
        if let Some(details) = update.details.take().filter(|_| !pending) {
            self.channel.update(cx, |view, cx| {
                view.set_details(details, cx);
            });
            // Counts, purpose and header land after the switch.
            self.refresh_channel_info(cx);
        }
        if let Some((muted, notifications)) = update.notifications.take().filter(|_| !pending) {
            self.channel.update(cx, |view, cx| {
                view.set_notifications(muted, notifications, cx);
            });
        }
        if let Some(profile) = update.profile_attributes.take() {
            self.right_pane
                .update(cx, |pane, cx| pane.refresh_profile(profile, cx));
        }
        if let Some(profiles) = update.profiles.take() {
            self.right_pane
                .update(cx, |pane, cx| pane.set_profiles(profiles.clone(), cx));
            if !pending {
                self.channel
                    .update(cx, |view, cx| view.set_profiles(profiles, cx));
            }
        }
        if let Some(admins) = update.admins.take() {
            self.right_pane
                .update(cx, |pane, cx| pane.set_admins(admins.clone(), cx));
            if !pending {
                self.channel
                    .update(cx, |view, cx| view.set_admins(admins, cx));
            }
        }
        if let Some((id, image)) = update.full_image.take() {
            for pane in self.thread_panes(cx).map(Entity::clone) {
                pane.update(cx, |pane, cx| pane.set_full_image(&id, image.clone(), cx));
            }
            self.channel
                .update(cx, |view, cx| view.set_full_image(&id, image, cx));
        }
        if let Some((file_id, state)) = update.download.take() {
            self.on_download(file_id, state, cx);
        }
        if let Some(bytes) = update.max_file_size.take() {
            self.channel
                .update(cx, |view, _| view.set_max_file_size(bytes));
            for pane in self.thread_panes(cx).map(Entity::clone) {
                pane.update(cx, |pane, _| pane.set_max_file_size(bytes));
            }
        }
        let mut someone_typing = false;
        if let Some(names) = update.typing.take().filter(|_| !pending) {
            someone_typing |= !names.is_empty();
            self.channel
                .update(cx, |view, cx| view.set_typing(names, cx));
        }
        if let Some(typing) = update.channel_typing.take() {
            someone_typing |= !typing.is_empty();
            self.sidebar
                .update(cx, |sidebar, cx| sidebar.set_typing(typing, cx));
        }
        if let Some(names) = update.thread_typing.take() {
            someone_typing |= !names.is_empty();
            self.set_thread_typing(&names, cx);
        }
        if someone_typing {
            self.expire_typing_later(cx);
        }
        if let Some(queued) = update.queued.take() {
            self.queued = queued;
            cx.notify();
        }
        if let Some(outbox) = update.outbox.take() {
            self.set_outbox(outbox, cx);
        }
        if let Some((display_name, username)) = update.me.take() {
            self.renamed(display_name, username, cx);
        }
        if let Some(props) = update.notify_props.take() {
            self.show_auto_reply(&props, window, cx);
            self.notify_props = Some(props);
            cx.notify();
        }
        if let Some(on) = update.highlight_keys.take() {
            self.highlight_keys = on;
            cx.notify();
        }
        if let Some(threads) = update.collapsed_threads.take() {
            self.collapsed_threads = Some(threads);
            cx.notify();
        }
        if let Some(props) = &self.notify_props {
            let defaults =
                NotifyDefaults::of(props, self.collapsed_threads.is_none_or(|(_, on)| on));
            if cx.try_global::<NotifyDefaults>() != Some(&defaults) {
                cx.set_global(defaults);
            }
        }
        if let Some(preferences) = &update.account_preferences {
            self.mirror_account_preferences(preferences, cx);
            self.load_timed_mutes(preferences, cx);
            DndAllowed::load(preferences, cx);
            Vips::load(preferences, cx);
            saved_replies::load(preferences, cx);
            hidden_users::load(preferences, cx);
            user_notes::load(preferences, cx);
            saved_done::load(preferences, cx);
            thread_snooze::load(preferences, cx);
            // Snoozes that ended while Matty was closed have done their job.
            let now = Timestamp::now().as_millisecond();
            for root in thread_snooze::ended(now, cx) {
                thread_snooze::set(&root, None, cx);
            }
            for post in thread_snooze::ended_mentions(now, cx) {
                thread_snooze::set_mention(&post, None, cx);
            }
            self.watch_awaited(cx);
            let changed = OnlineWatch::load(preferences, cx);
            let ids = OnlineWatch::people(cx);
            if changed && !ids.is_empty() {
                // Someone already online when the asks load has no
                // change of status to come.
                let online: Vec<String> = self.live.as_ref().map_or_else(Vec::new, |live| {
                    ids.iter()
                        .filter(|id| live.presence_of(id) == Some(crate::sidebar::Presence::Online))
                        .cloned()
                        .collect()
                });
                self.send(Command::WatchUsers { ids });
                for user_id in &online {
                    self.say_online(user_id, cx);
                }
            }
        }
        if let Some(thread) = update.thread.take() {
            if self.threads_open {
                self.threads
                    .update(cx, |view, cx| view.set_thread(thread, cx));
            } else {
                self.right_pane
                    .update(cx, |pane, cx| pane.set_thread(thread, cx));
            }
        }
        if let Some(root) = update.thread_failed.take()
            && !self.threads_open
        {
            self.right_pane
                .update(cx, |pane, cx| pane.thread_failed(root, cx));
        }
        if let Some(model) = update.threads.take() {
            let (unread, mentions) = (model.unread(), model.mentions());
            let my_id: SharedString = self
                .live
                .as_ref()
                .map(|live| live.my_id().to_string().into())
                .unwrap_or_default();
            let team = self.live.as_ref().and_then(|live| live.team());
            let team = team.unwrap_or_default().to_owned();
            self.threads.update(cx, |view, cx| {
                view.set_my_id(my_id);
                view.set_team(team);
                view.set_model(model, cx)
            });
            self.sidebar.update(cx, |sidebar, cx| {
                let mut model = sidebar.model().clone();
                model.unread_threads = unread;
                model.thread_mentions = mentions;
                sidebar.set_model(model, cx);
            });
        }
        if let Some((url, card)) = update.link_preview.take() {
            for pane in self.thread_panes(cx).map(Entity::clone) {
                pane.update(cx, |pane, cx| pane.set_link_preview(&url, card.clone(), cx));
            }
            self.channel
                .update(cx, |view, cx| view.set_link_preview(&url, card, cx));
        }
        if let Some(announcement) = update.announcement.take() {
            self.announcement = announcement;
            cx.notify();
        }
        if let Some(about) = update.about.take() {
            cx.set_global(about);
            self.account.update(cx, |view, cx| view.refresh_items(cx));
        }
        if let Some(links) = update.help_links.take() {
            cx.set_global(crate::account::ServerHelp(links));
            self.account.update(cx, |view, cx| view.refresh_items(cx));
        }
        if let Some(features) = update.features.take() {
            Features::set(features, cx);
            // The team menu offers Integrations only where the server has them.
            self.teams_model
                .update(cx, |teams, cx| teams.refresh_menu(cx));
            // ... and the account menu Set a status… only where it has those.
            self.account.update(cx, |view, cx| view.refresh_items(cx));
            self.adopt_server_names(cx);
        }
        if let Some(reacted) = update.reacted.take() {
            self.say_reacted(&reacted, window, cx);
        }
        if let Some(arrival) = update.arrived.take() {
            self.notify(&arrival, window, cx);
            if self.selected_channel.as_deref() == Some(arrival.event.channel_id.as_str()) {
                self.view_later(window, cx);
            }
        }
        if let Some((status, recent)) = update.own_status.take() {
            self.account
                .update(cx, |view, cx| view.set_server_status(status, recent, cx));
        }
        if !update.online.is_empty()
            && let Some(account) = self.account_key(cx)
        {
            let online = update.online.clone();
            self.send_held(
                |held| held.account == account && online.contains(&held.user_id),
                cx,
            );
        }
        for user_id in &update.online {
            self.say_online(user_id, cx);
        }
        if let Some((presence, dnd_end)) = update.own_presence.take() {
            self.account.update(cx, |view, cx| {
                view.set_server_presence(presence, dnd_end, cx)
            });
        }
        match update.reset_status.take() {
            Some(ResetStatus::Online) => self.go_online(cx),
            Some(ResetStatus::Ask(presence)) => {
                self.reset_from = presence;
                self.reset_quiet = false;
                self.reset_dialog.open(window, cx);
                cx.notify();
            }
            None => {}
        }
        if let Some(loading) = update.account_loading.take() {
            self.account_loaded |= !loading;
            self.account
                .update(cx, |account, cx| account.set_loading(loading, cx));
        }
        if let Some(state) = update.connection.take() {
            self.set_connection(state, cx);
        }
        self.apply_answers(&mut update, window, cx);
        if let Some(error) = update.action_refused {
            self.push_error(
                t!("notice-integration-refused", error = error.to_string()),
                cx,
            );
        }
        if let Some(id) = update.ready {
            self.finish_like(&id);
            self.open_channel(id, window, cx);
            self.finish_link_jump(window, cx);
        }
        if update.avatars {
            // Pictures show in views MainWindow doesn't own (the Threads
            // detail pane, open dialogs, pop-outs), so every window redraws:
            // once for those that land together, as when a channel opens.
            self.picture_refresh.get_or_insert_with(|| {
                cx.after(PICTURE_REFRESH, move |this, cx| {
                    this.picture_refresh = None;
                    cx.refresh_windows();
                })
            });
        }
        if update.signed_out {
            self.forget_server_about(cx);
            cx.set_global(crate::avatars::Avatars::default());
            cx.set_global(crate::remote_images::RemoteImages::default());
            cx.set_global(crate::composer_draft::DraftBook::default());
            gifs::reset(cx);
            self.live = None;
            self._live_task = None;
            self.pending_open = None;
            cx.set_global(MuteExpiries::default());
            cx.set_global(DndAllowed::default());
            self.paused = Tally::default();
            self.away = Tally::default();
            cx.set_global(Vips::default());
            cx.set_global(SavedReplies::default());
            cx.set_global(OnlineWatch::default());
            cx.set_global(HiddenUsers::default());
            cx.set_global(UserNotes::default());
            cx.set_global(SavedDone::default());
            thread_snooze::clear(cx);
            cx.set_global(FindMessages::default());
            cx.set_global(crate::profile::OpenLink::default());
            self.mute_timer = None;
            cx.set_global(Nudges::default());
            self.nudge_timer = None;
            self.forget_signed_out(cx);
        }
        // The account's Mattermost theme, for the team on screen (#214).
        self.sync_server_theme(update.account_preferences.as_deref(), window, cx);
        if update.expired {
            // Also under a sign-in card, as Add server's, which leaves the
            // expired server shown behind it until it is cancelled.
            self.forget_server_about(cx);
            if self.login.is_none() {
                self.session_expired(window, cx);
            } else {
                // Add server's card is up over the expired server: its
                // session goes now, and cancelling the card asks to sign in
                // to it again, as the expiry would have without the card.
                if let Some(account) = settings::get(cx).account.clone() {
                    secrets::delete(&account);
                }
                self.expired_behind_card = true;
            }
        }
        if let Some((key, draft)) = update.draft {
            self.draft_arrived(key, draft, window, cx);
        }
        // The composers' own rows carry the name sync's copies will, so the
        // header doesn't change when they take their place.
        if let Some(name) = self.live.as_ref().and_then(|live| live.my_display_name()) {
            let name = SharedString::from(name);
            self.channel
                .update(cx, |view, _| view.set_my_name(name.clone()));
            for pane in self.thread_panes(cx).map(Entity::clone) {
                pane.update(cx, |pane, _| pane.set_my_name(name.clone()));
            }
        }
        self.send_device_zone();
    }

    /// Tells the server this device's time zone once the account has loaded
    /// and the user is known, unless they picked one by hand, as the
    /// official clients do (#1016): others see the user's local time from it.
    fn send_device_zone(&mut self) {
        // The demo has no server to tell, and one that waits for the user to
        // set up multi-factor authentication refuses. With only the cache,
        // sync refuses for it. Each would toast.
        if self.zone_checked || !self.account_loaded || self.mfa_setup || crate::demo() {
            return;
        }
        let Some(live) = &self.live else {
            return;
        };
        let Some(me) = live.me_user() else {
            return;
        };
        self.zone_checked = true;
        let Some(timezone) = profile::device_zone()
            .and_then(|zone| profile::automatic_zone_update(&me.timezone, &zone))
        else {
            return;
        };
        live.send(Request::UpdateProfile {
            patch: matty_api::ProfilePatch {
                timezone: Some(Box::new(timezone)),
                ..Default::default()
            },
        });
    }

    /// The sign-in card's requests. The preview answers locally; otherwise
    /// the server is checked and signed in to on sync's I/O thread, and a
    /// session starts sync over that account's cache.
    fn on_login_event(
        this: &mut Self,
        view: &Entity<LoginView>,
        event: &LoginEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let LoginEvent::Cancel = event {
            return this.cancel_add_server(window, cx);
        }
        if preview::enabled() {
            return Self::on_preview_login_event(view, event, window, cx);
        }
        let mut model = view.read(cx).model().clone();
        model.error = None;
        let server = this.login_server.clone().unwrap_or_default();
        match event {
            LoginEvent::CheckServer(url) => {
                model.busy = true;
                // A pasted channel or message link opens once signed in,
                // as one clicked elsewhere does (#2172).
                let typed = view.read(cx).server_url(cx);
                if let Some(page) = PendingPage::pasted(&typed, url) {
                    this.pending_page = Some(page);
                }
                this.login_server = Some(url.clone());
                let url = url.clone();
                // Signing in again needs the secret saved for the server.
                let saved = match view.read(cx).secret(cx) {
                    Some(typed) => Saved::Now(Some(typed)),
                    None => (settings::get(cx).servers.iter())
                        .find(|account| account.server == url)
                        .map_or(Saved::Now(None), secrets::load_preauth),
                };
                let view = view.downgrade();
                cx.spawn_in(window, async move |this, cx| {
                    let secret = saved.wait().await;
                    let checked = live::check_server(url.clone(), secret.clone()).await;
                    let _ = this.update(cx, |this, _| {
                        if this.login_server.as_ref() == Some(&url) {
                            this.login_secret = secret.filter(|_| checked.is_ok());
                        }
                    });
                    let _ = view.update_in(cx, |view, window, cx| {
                        let mut model = view.model().clone();
                        model.busy = false;
                        match checked {
                            Ok((capabilities, brand_image)) => {
                                model.step = LoginStep::Methods(Answered {
                                    name: capabilities
                                        .site_name
                                        .clone()
                                        .unwrap_or_else(|| host(&url))
                                        .into(),
                                    methods: live::methods(&capabilities, &url, brand_image),
                                });
                                model.error = None;
                            }
                            Err(CheckFailure::Secret(error)) => {
                                model.error = Some(error);
                                model.error_at = if cfg!(target_family = "wasm") {
                                    ErrorAt::Form
                                } else {
                                    ErrorAt::Secret
                                };
                            }
                            Err(CheckFailure::Message(error)) => model.error = Some(error.into()),
                        }
                        view.set_model(model, window, cx);
                    });
                })
                .detach();
            }
            LoginEvent::ChangeServer => {
                this.signing_in = None;
                model.busy = false;
                model.step = LoginStep::Server;
                model.notice = None;
                this.login_server = None;
            }
            LoginEvent::SignIn(_) | LoginEvent::Token(_) | LoginEvent::Sso(_)
                if this.login_server.is_none() =>
            {
                model.step = LoginStep::Server;
            }
            LoginEvent::SignIn(sign_in) => {
                model.busy = true;
                let signing_in =
                    live::sign_in(server.clone(), this.login_secret.clone(), sign_in.clone());
                this.finish_sign_in(server, signing_in, view, window, cx);
            }
            LoginEvent::Token(token) => {
                model.busy = true;
                let signing_in = live::sign_in_with_token(
                    server.clone(),
                    this.login_secret.clone(),
                    token.clone(),
                );
                this.finish_sign_in(server, signing_in, view, window, cx);
            }
            LoginEvent::Sso(provider) => {
                model.step = model.step.to_browser(*provider);
                this.start_sso(server, *provider, view, window, cx);
            }
            LoginEvent::CancelSso => {
                this.cancel_sso();
                model.step = model.step.back_to_methods();
            }
            LoginEvent::UseToken => {
                this.cancel_sso();
                model.step = model.step.back_to_methods();
                return view.update(cx, |view, cx| {
                    view.set_model(model, window, cx);
                    view.show_token(window, cx);
                });
            }
            LoginEvent::ClaimLinks => {
                this.claim_links(view, window, cx);
                return;
            }
            LoginEvent::Cancel => {}
        }
        view.update(cx, |view, cx| view.set_model(model, window, cx));
    }

    /// Waits for `signing_in`, then either starts sync and leaves the card
    /// or shows the card's error.
    fn finish_sign_in(
        &mut self,
        server: String,
        signing_in: impl std::future::Future<Output = Result<matty_api::SignedIn, SignInFailure>>
        + 'static,
        view: &Entity<LoginView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = view.downgrade();
        self.signing_in = Some(cx.spawn_in(window, async move |this, cx| {
            let signed_in = signing_in.await;
            let _ = this.update_in(cx, |this, window, cx| match signed_in {
                Ok(session) => {
                    let account = live::saved_account(&server, &session.user);
                    this.watches.unlocked(&account.data_key());
                    if let Some(token) = session.client.token_value() {
                        secrets::save(
                            &account,
                            Session {
                                token: token.to_owned(),
                                preauth: this.login_secret.take(),
                            },
                        );
                    }
                    settings::change(cx, |s| s.sign_in_server(account.clone()));
                    this.start_live(&account, window, cx);
                    this.send(Command::Connect {
                        client: session.client,
                    });
                    this.login = None;
                    this.login_server = None;
                    // The sign-in field that had focus is gone; without
                    // this, shortcuts like Alt-Down do nothing until a click.
                    window.focus(&this.focus, cx);
                    cx.notify();
                }
                Err(failure) => {
                    let _ = view.update(cx, |view, cx| {
                        let mut model = view.model().clone();
                        model.sign_in_failed(failure);
                        view.set_model(model, window, cx);
                    });
                }
            });
        }));
    }

    /// The preview's card validates locally: a good URL moves to the
    /// methods step with fixed methods, and signing in says it is a preview.
    fn on_preview_login_event(
        view: &Entity<LoginView>,
        event: &LoginEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut model = view.read(cx).model().clone();
        model.error = None;
        match event {
            LoginEvent::CheckServer(url) => {
                model.step = LoginStep::Methods(Answered {
                    name: host(url).into(),
                    methods: SignInMethods {
                        password: true,
                        sso: vec![SsoProvider::GitLab],
                        forgot_password: Some("https://chat.example.com/reset_password".into()),
                        ..SignInMethods::default()
                    },
                });
            }
            LoginEvent::ChangeServer => {
                model.step = LoginStep::Server;
            }
            // The preview asks for a code once, to show the MFA step.
            LoginEvent::SignIn(sign_in) if sign_in.mfa_token.is_none() => {
                model.sign_in_failed(SignInFailure::MfaRequired);
            }
            // The preview shows the official app holding mattermost://
            // links and the token offer at once (#489).
            LoginEvent::Sso(provider) => {
                model.step = model.step.to_browser(*provider);
                return view.update(cx, |view, cx| {
                    view.set_model(model, window, cx);
                    view.set_scheme_owner(Some("Mattermost".into()), cx); // i18n-ignore: product name
                    view.offer_token(cx);
                });
            }
            LoginEvent::ClaimLinks => {
                return view.update(cx, |view, cx| view.set_scheme_owner(None, cx));
            }
            LoginEvent::CancelSso => {
                model.step = model.step.back_to_methods();
            }
            LoginEvent::UseToken => {
                model.step = model.step.back_to_methods();
                return view.update(cx, |view, cx| {
                    view.set_model(model, window, cx);
                    view.show_token(window, cx);
                });
            }
            LoginEvent::SignIn(_) | LoginEvent::Token(_) => {
                model.error = Some("The preview does not sign in to a server.".into());
            }
            LoginEvent::Cancel => {}
        }
        view.update(cx, |view, cx| view.set_model(model, window, cx));
    }

    /// Brings Matty forward on the channel a notification was about, at
    /// its post, or with a thread reply's thread open at the reply; on the
    /// server it came from, switching first if need be (#206).
    pub(super) fn open_notification(
        &mut self,
        clicked: matty_notify::Clicked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The window already showing it, if a pop-out does (#222).
        if popout::show_notified(&clicked, cx) {
            return;
        }
        cx.activate(true);
        window.activate_window_with_token(clicked.activation_token.clone());
        // Not about a message: "Session expired" only brings Matty forward.
        if clicked.channel_id.is_empty() {
            return;
        }
        if !self.show_notified_server(&clicked, window, cx) {
            return;
        }
        if self.show_notified_in_split(&clicked, window, cx) {
            return;
        }
        self.open_channel(clicked.channel_id.into(), window, cx);
        if !clicked.root_id.is_empty() {
            // A thread reply opens its thread at the reply (#141): with
            // collapsed threads on, the channel does not show it. The
            // channel goes to the root, which it always shows.
            let root: SharedString = clicked.root_id.into();
            let post: SharedString = if clicked.post_id.is_empty() {
                root.clone()
            } else {
                clicked.post_id.into()
            };
            let root = Some(root);
            self.jump_to_linked(LinkedPost { id: post, root }, window, cx);
        } else if !clicked.post_id.is_empty() {
            self.jump_in_channel(clicked.post_id.into(), window, cx);
        }
    }

    /// Shows `id` in the channel view and marks it in the sidebar.
    fn open_channel(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_channel.as_ref() != Some(&id) {
            self.history.truncate(self.history_at + 1);
            if self.history.last() != Some(&id) {
                self.history.push(id.clone());
            }
            self.history_at = self.history.len() - 1;
        }
        self.show_channel(id, window, cx);
    }

    /// Shows the unsent messages in place of the channel.
    fn show_drafts(&mut self, cx: &mut Context<Self>) {
        self.drafts_open = true;
        // The list names each draft's channel, which the sidebar may not
        // have known when the draft was last listed (at launch, say).
        self.refresh_drafts(cx);
        self.refresh_scheduled(cx);
        if std::mem::take(&mut self.threads_open) {
            self.leave_thread();
        }
        self.right_pane_open = false;
        self.sidebar.update(cx, |sidebar, cx| {
            sidebar.select(Some(crate::sidebar::DRAFTS_ID.into()), cx)
        });
        self.remember_place(cx);
        cx.notify();
    }

    /// "Threads here" (#1696): Threads, showing only `channel`'s, named
    /// by its real name rather than one the user gave it.
    pub(super) fn threads_in(&mut self, channel: &SharedString, cx: &mut Context<Self>) {
        let name = self
            .live
            .as_ref()
            .and_then(|live| live.row_on_any_team(channel).0)
            .map(|row| row.real_name.unwrap_or(row.name))
            .unwrap_or_else(|| channel.clone());
        let channel = channel.clone();
        self.threads.update(cx, |threads, cx| {
            threads.set_channel(Some((channel, name)), cx)
        });
        self.show_threads(cx);
    }

    /// Shows the followed threads in place of the channel.
    fn show_threads(&mut self, cx: &mut Context<Self>) {
        self.threads_open = true;
        // Threads opens with no thread picked, so arriving reads nothing
        // (docs/specs/sidebar-places-and-switching.md §1).
        self.threads
            .update(cx, |threads, cx| threads.clear_selection(cx));
        if let Some(live) = &mut self.live {
            live.close_thread();
        }
        self.drafts_open = false;
        self.right_pane_open = false;
        self.sidebar.update(cx, |sidebar, cx| {
            sidebar.select(Some(crate::sidebar::THREADS_ID.into()), cx)
        });
        self.remember_place(cx);
        cx.notify();
    }

    /// Sidebar peeks and permalink lookup see the same posts as the channel.
    fn preview_posts<'a>(
        &'a self,
        id: &SharedString,
        cx: &'a App,
    ) -> Cow<'a, [crate::channel::Post]> {
        if let Some(model) = self
            .channel
            .read(cx)
            .model()
            .filter(|model| &model.id == id)
            .or_else(|| self.preview_history.get(id).map(|model| model.as_ref()))
        {
            return Cow::Borrowed(&model.posts);
        }
        Cow::Owned(
            preview::channel(id)
                .map(|model| model.posts)
                .unwrap_or_default(),
        )
    }

    /// Shows `id` without touching the history: Back and Forward use it.
    fn show_channel(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        // A notification, link, draft or Back may name another team's channel.
        self.show_team_of(&id, window, cx);
        edit_undo::dismiss(cx);
        if std::mem::take(&mut self.threads_open) {
            self.leave_thread();
        }
        self.drafts_open = false;
        let previous = self.selected_channel.replace(id.clone());
        self.remember_place(cx);
        // A channel marked unread stays unread when the user leaves it, as
        // in Mattermost: the server reads the previous channel otherwise.
        let mut kept = None;
        let mut read_down = None;
        if previous.as_ref() != Some(&id) {
            kept = self.kept_unread.take();
            read_down = self.reading_down.take();
        }
        // A channel kept unread (#1852) is opened without being viewed, and
        // stays unread when left, like one marked unread.
        let keep = settings::get(cx).keeps_unread(&id);
        // With "Mark read only at the newest message" (#1897) an unread
        // channel waits for the user to scroll down to its end.
        let wait = !keep
            && previous.as_ref() != Some(&id)
            && self.sidebar.read(cx).is_unread(&id)
            && settings::get(cx).read_at_bottom;
        if wait {
            self.reading_down = Some(id.clone());
        }
        self.notifier.withdraw(&id);
        self.paused.read(&id);
        self.away.read(&id);
        if let Some(live) = &self.live
            && previous.as_ref() != Some(&id)
        {
            let previous: String = previous
                .as_ref()
                .filter(|previous| {
                    kept.as_ref() != Some(*previous) && read_down.as_ref() != Some(*previous)
                })
                .map(ToString::to_string)
                .unwrap_or_default();
            if !keep && !wait {
                live.send(Command::ViewChannel {
                    channel_id: id.to_string(),
                    prev_channel_id: previous,
                });
            } else if !previous.is_empty() {
                live.send(Command::ViewChannel {
                    channel_id: previous,
                    prev_channel_id: String::new(),
                });
            }
        }
        if keep && previous.as_ref() != Some(&id) {
            self.kept_unread = Some(id.clone());
        }
        self.sidebar.update(cx, |sidebar, cx| {
            if wait {
                sidebar.highlight(Some(id.clone()), cx)
            } else {
                sidebar.select(Some(id.clone()), cx)
            }
        });
        if previous.as_ref() != Some(&id) {
            self.channel
                .update(cx, |view, cx| view.wait_for_newest(wait, cx));
        }
        // The open channel's row clicked again keeps the transcript as it
        // is, as in Mattermost, and a switch held for its posts goes on.
        let reopen = (previous.as_ref() != Some(&id) || !self.channel.read(cx).shows_latest(&id))
            && self
                .pending_open
                .as_ref()
                .is_none_or(|pending| pending.id != id);
        if reopen && preview::enabled() {
            if let Some(current) = self.channel.read(cx).preview_snapshot() {
                self.preview_history.insert(current.id.clone(), current);
            }
            let model = self
                .preview_history
                .remove(&id)
                .map(Rc::unwrap_or_clone)
                .or_else(|| preview::channel(&id))
                .or_else(|| self.joined.iter().find(|c| c.id == id).cloned());
            self.channel
                .update(cx, |view, cx| view.set_model(model, window, cx));
        } else if reopen
            && let Some(row) = self.live.as_ref().and_then(|live| live.row_to_open(&id))
        {
            self.load_live_channel(row, window, cx);
        }
        // Pinned messages, files and Channel info follow the channel, as in
        // the official client. While the switch waits for posts, so does
        // the info: `end_pending_open` or the posts bring it.
        if previous.as_ref() != Some(&id) && self.right_pane_open {
            match self.right_pane.read(cx).content() {
                Some(RightPaneContent::Pinned { .. }) => self.show_pinned(cx),
                Some(RightPaneContent::ChannelFiles { .. }) => self.show_channel_files(cx),
                Some(RightPaneContent::ChannelInfo(_)) if self.pending_open.is_none() => {
                    self.refresh_channel_info(cx)
                }
                _ => {}
            }
        }
        cx.notify();
    }

    /// Load the transcript without sending a read receipt or changing the
    /// sidebar selection. A restored place can cover the channel at launch.
    fn load_live_channel(&mut self, row: ChannelRow, window: &mut Window, cx: &mut Context<Self>) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let hidden = self.sidebar.read(cx).model().row(&row.id).is_none();
        let model = live.open(row);
        let sidebar = hidden.then(|| live.sidebar());
        let shown = self.channel.read(cx).model();
        let hold = model.loading
            && model.posts.is_empty()
            && shown.is_some_and(|shown| shown.id != model.id && !shown.posts.is_empty());
        if hold {
            self.pending_open = Some(PendingOpen {
                id: model.id.clone(),
                history: None,
                _timeout: cx.after_in(OPEN_HOLD, window, move |this, window, cx| {
                    this.end_pending_open(window, cx)
                }),
            });
        } else {
            self.pending_open = None;
            self.channel.update(cx, |view, cx| {
                view.set_model(Some(model), window, cx);
                // Loading starts afresh, also in the channel already shown.
                view.set_load_failed(false, cx);
            });
        }
        if let Some(sidebar) = sidebar {
            self.apply_update(sidebar, window, cx);
        }
    }

    /// The pending switch's time is up: the new channel shows, with its
    /// loading rows if sync still hasn't sent its posts.
    fn end_pending_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pending) = self.pending_open.take() else {
            return;
        };
        let Some(model) = self
            .live
            .as_ref()
            .and_then(Live::channel_model)
            .filter(|model| model.id == pending.id)
        else {
            return;
        };
        let failed = self.live.as_ref().is_some_and(Live::posts_failed);
        self.channel.update(cx, |view, cx| {
            view.set_model(Some(model), window, cx);
            view.set_load_failed(failed, cx);
        });
        self.refresh_channel_info(cx);
        if let Some((at_start, at_end, failed)) = pending.history {
            self.channel.update(cx, |view, cx| {
                view.set_history(at_start, at_end, failed, cx)
            });
        }
    }

    fn on_directory_event<V>(
        &mut self,
        _: &Entity<V>,
        event: &DirectoryEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            DirectoryEvent::Join(id) => self.join_channel(id.clone(), window, cx),
            DirectoryEvent::Open(id) => self.open_channel(id.clone(), window, cx),
            DirectoryEvent::Leave(ids) => {
                for id in ids {
                    self.leave_channel(id.clone(), window, cx);
                }
            }
            DirectoryEvent::Mute(ids) => {
                for id in ids {
                    self.set_muted(id.clone(), true, cx);
                }
            }
            DirectoryEvent::OpenCreate => self.open_create_channel(window, cx),
            DirectoryEvent::Message(profile) => self.message(profile, window, cx),
            DirectoryEvent::MessageGroup(people) => self.message_group(people, window, cx),
            DirectoryEvent::Create {
                url,
                name,
                purpose,
                private,
                like,
            } => {
                self.pending_like = like.clone().map(|like| (url.clone(), like));
                self.create_channel(
                    name.clone(),
                    url.clone(),
                    purpose.clone(),
                    *private,
                    window,
                    cx,
                )
            }
            DirectoryEvent::FindPeople(term) => {
                if let Some(live) = &self.live {
                    let within_team = Features::read(cx).dms_within_team;
                    live.send(Request::SuggestPeople {
                        term: term.to_string(),
                        team_id: live.team().filter(|_| within_team).map(str::to_string),
                        channel_id: None,
                    });
                }
            }
        }
    }

    /// Opens the direct message with `profile`, starting one when there is
    /// none yet. Sync owns creating the channel (PLAN §4.3); in preview the
    /// row appears under Direct messages with an empty transcript.
    fn message(&mut self, profile: &UserProfile, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.direct_channel(&profile.user_id, cx) {
            return self.open_channel(id, window, cx);
        }
        // Sync finds or creates it, and it opens once in the sidebar.
        if let Some(live) = &self.live {
            return live.send(Request::OpenDirect {
                user_ids: vec![profile.user_id.to_string()],
            });
        }
        if preview::enabled() {
            let kind = crate::sidebar::ChannelKind::Direct {
                presence: profile.presence,
            };
            let row = ChannelRow::new(
                profile.user_id.clone(),
                profile.display_name.clone(),
                kind.clone(),
            )
            .person(profile.user_id.clone());
            self.add_row("direct", row, cx);
            self.joined.push(preview::empty_channel(
                profile.user_id.clone(),
                profile.display_name.clone(),
                kind,
                None,
            ));
            self.open_channel(profile.user_id.clone(), window, cx);
        }
    }

    /// Opens the group message with `people`, the user left out, which
    /// the server finds or creates (`POST channels/group` answers the
    /// existing one); it opens once it is in the sidebar. In preview the
    /// row appears under Direct messages with an empty transcript.
    fn message_group(
        &mut self,
        people: &[UserProfile],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let me = self.live.as_ref().map(|live| live.my_id());
        let others: Vec<&UserProfile> = people
            .iter()
            .filter(|person| me != Some(person.user_id.as_ref()))
            .collect();
        match others.as_slice() {
            [] => return,
            [only] => return self.message(only, window, cx),
            _ => {}
        }
        if let Some(live) = &self.live {
            return live.send(Request::OpenDirect {
                user_ids: others
                    .iter()
                    .map(|person| person.user_id.to_string())
                    .collect(),
            });
        }
        if preview::enabled() {
            let mut ids: Vec<&str> = others
                .iter()
                .map(|person| person.user_id.as_ref())
                .collect();
            ids.sort_unstable();
            let id: SharedString = format!("gm-{}", ids.join("-")).into();
            if !self.joined.iter().any(|channel| channel.id == id) {
                let name: SharedString = others
                    .iter()
                    .map(|person| person.display_name.as_ref())
                    .collect::<Vec<_>>()
                    .join(", ")
                    .into();
                let kind = crate::sidebar::ChannelKind::Group {
                    members: others.len() + 1,
                };
                let row = ChannelRow::new(id.clone(), name.clone(), kind.clone());
                self.add_row("direct", row, cx);
                let mut channel = preview::empty_channel(id.clone(), name, kind, None);
                channel.profiles = others.iter().map(|person| (*person).clone()).collect();
                self.joined.push(channel);
            }
            self.open_channel(id, window, cx);
        }
    }

    /// Creates a channel from the dialog. Sync owns the server side; in
    /// preview the row appears under Channels and opens empty.
    fn create_channel(
        &mut self,
        name: SharedString,
        url: SharedString,
        purpose: Option<SharedString>,
        private: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(live) = &self.live {
            if let Some(team_id) = live.team() {
                live.send(Request::CreateChannel {
                    team_id: team_id.to_string(),
                    name: url.to_string(),
                    display_name: name.to_string(),
                    purpose: purpose.map(|p| p.to_string()).unwrap_or_default(),
                    private,
                });
            }
            return;
        }
        if !preview::enabled() {
            return;
        }
        let id = url;
        let kind = if private {
            crate::sidebar::ChannelKind::Private
        } else {
            crate::sidebar::ChannelKind::Public
        };
        let row = ChannelRow::new(id.clone(), id.clone(), kind.clone());
        self.add_row("channels", row, cx);
        self.joined.push(preview::empty_channel(
            id.clone(),
            id.clone(),
            kind,
            purpose,
        ));
        self.open_channel(id, window, cx);
    }

    /// Renames the sidebar row for `id` after a rename from the header.
    fn rename_row(&mut self, id: &str, name: SharedString, cx: &mut Context<Self>) {
        let mut model = self.sidebar.read(cx).model().clone();
        for row in model.categories.iter_mut().flat_map(|c| c.rows.iter_mut()) {
            // A row the user renamed for themselves keeps that name.
            if row.id.as_ref() == id {
                match &mut row.real_name {
                    Some(real) => *real = name.clone(),
                    None => row.name = name.clone(),
                }
            }
        }
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.set_model(model, cx));
    }

    /// Moves `id` into or out of Favorites, here and on the server, with
    /// the open channel's header star.
    fn set_favorite(&mut self, id: SharedString, favorite: bool, cx: &mut Context<Self>) {
        self.send(Command::SetFavorite {
            channel_id: id.to_string(),
            favorite,
        });
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.set_favorite(&id, favorite, cx));
        if self.shown_channel(cx).as_ref() == Some(&id) {
            self.channel
                .update(cx, |channel, cx| channel.set_favorite(favorite, cx));
            self.refresh_channel_info(cx);
        }
    }

    /// Mutes or unmutes `id`: the sidebar row, the open channel and the
    /// server's `mark_unread` notify prop, as the info pane's switch does.
    fn set_muted(&mut self, id: SharedString, muted: bool, cx: &mut Context<Self>) {
        // A mute or unmute by hand replaces a timed one.
        self.set_mute_end(&id, None, cx);
        self.send(Request::SetChannelNotifications {
            channel_id: id.to_string(),
            props: HashMap::from([(
                "mark_unread".to_string(),
                if muted { "mention" } else { "all" }.to_string(),
            )]),
        });
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.set_muted(&id, muted, cx));
        if self.shown_channel(cx).as_ref() == Some(&id) {
            self.channel
                .update(cx, |channel, cx| channel.set_muted(muted, cx));
            self.refresh_channel_info(cx);
        }
    }

    fn mute_for(&mut self, id: SharedString, choice: MuteFor, cx: &mut Context<Self>) {
        self.set_muted(id.clone(), true, cx);
        if let Some(until) = choice.until(&clock::now()) {
            self.set_mute_end(&id, Some(until), cx);
            self.refresh_mute_menus(&id, cx);
        }
    }

    /// Mutes the category `id` or unmutes it; a mute with an end
    /// (#1763) is kept on this computer, which unmutes it then.
    fn mute_category(
        &mut self,
        id: &SharedString,
        muted: bool,
        until: Option<i64>,
        cx: &mut Context<Self>,
    ) {
        self.send(Command::MuteCategory {
            category_id: id.to_string(),
            muted,
        });
        let id = id.to_string();
        let known = settings::get(cx).category_mute_end(&id);
        if known.is_some() || until.is_some() {
            settings::change(cx, |settings| {
                settings::choose(&mut settings.category_mutes, &id, until.filter(|_| muted));
            });
            self.time_next_unmute(cx);
        }
    }

    /// Records when `id`'s mute ends, here and in the user's preferences,
    /// and times the next unmute.
    fn set_mute_end(&mut self, id: &SharedString, until: Option<i64>, cx: &mut Context<Self>) {
        let mut expiries = cx
            .try_global::<MuteExpiries>()
            .map(|expiries| expiries.0.clone())
            .unwrap_or_default();
        match until {
            Some(until) => {
                expiries.insert(id.clone(), until);
            }
            // Nothing to clear: most mutes are not timed.
            None if expiries.remove(id).is_none() => return,
            None => {}
        }
        self.send(Command::SetPreferences {
            preferences: vec![timed_mute::preference(id, until)],
        });
        cx.set_global(MuteExpiries(expiries));
        self.time_next_unmute(cx);
    }

    /// The user's timed mutes, from their preferences: some may have been
    /// set on another device, or ended while Matty was closed.
    fn load_timed_mutes(&mut self, preferences: &[Preference], cx: &mut Context<Self>) {
        let expiries = timed_mute::expiries(preferences);
        if cx.try_global::<MuteExpiries>().map(|known| &known.0) != Some(&expiries) {
            cx.set_global(MuteExpiries(expiries));
            if let Some(id) = self.shown_channel(cx) {
                self.refresh_mute_menus(&id, cx);
            }
        }
        // Also when nothing changed: a resync after the computer slept is
        // a moment to look at the clock again.
        self.time_next_unmute(cx);
    }

    /// The menus that name when the mute ends.
    fn refresh_mute_menus(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        if self.shown_channel(cx).as_ref() == Some(id) {
            self.channel.update(cx, |channel, cx| {
                let muted = channel.model().is_some_and(|model| model.muted);
                channel.set_muted(muted, cx)
            });
        }
    }

    /// The categories muted for a while on the shown server, and when that
    /// ends. Another server's wait until it is shown: only it can unmute
    /// them.
    fn category_mutes_here(&self, cx: &App) -> Vec<(String, i64)> {
        let mutes = settings::get(cx).category_mutes.iter();
        mutes
            .filter(|(id, _)| self.live.as_ref().is_some_and(|live| live.has_category(id)))
            .cloned()
            .collect()
    }

    /// Waits for the first timed mute to end, then unmutes every channel
    /// whose mute has ended.
    fn time_next_unmute(&mut self, cx: &mut Context<Self>) {
        let categories = self.category_mutes_here(cx);
        let categories = categories.iter().map(|(_, until)| *until);
        let Some(first) = cx
            .try_global::<MuteExpiries>()
            .into_iter()
            .flat_map(|expiries| expiries.0.values().copied())
            .chain(categories)
            .min()
        else {
            self.mute_timer = None;
            return;
        };
        // The executor's clock stops while the computer sleeps, so the
        // wall clock is read again at least once a minute.
        let wait = (first - channel::now_ms()).clamp(0, 60_000) as u64;
        self.mute_timer = Some(cx.after(Duration::from_millis(wait), move |this, cx| {
            let now = channel::now_ms();
            let ended: Vec<SharedString> = cx
                .try_global::<MuteExpiries>()
                .map(|expiries| {
                    expiries
                        .0
                        .iter()
                        .filter(|(_, until)| **until <= now)
                        .map(|(id, _)| id.clone())
                        .collect()
                })
                .unwrap_or_default();
            for id in ended {
                this.set_muted(id, false, cx);
            }
            for (id, until) in this.category_mutes_here(cx) {
                if until <= now {
                    this.mute_category(&id.into(), false, None, cx);
                }
            }
            this.time_next_unmute(cx);
        }));
    }

    /// Closes a direct or group conversation: the row goes and the next
    /// channel opens. Mattermost keeps the channel and hides it by
    /// preference until it is opened again; the posts stay on the server.
    fn close_direct(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        // A held switch first shows the channel it switches to.
        self.end_pending_open(window, cx);
        self.send(Command::CloseDirect {
            channel_id: id.to_string(),
        });
        self.forget_visits(&id);
        let mut model = self.sidebar.read(cx).model().clone();
        let closed = model.remove(&id);
        self.remember_closed(&closed);
        if let Some(user) = closed.and_then(|row| row.person) {
            self.offer(
                "close-direct",
                t!("notice-conversation-closed"),
                t!("notice-undo"),
                6,
                cx,
                move |this, window, cx| this.open_direct(user.clone(), window, cx),
            );
        }
        let next = model
            .rows()
            .find(|row| matches!(row.kind, crate::sidebar::ChannelKind::Public))
            .map(|row| row.id.clone());
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.set_model(model, cx));
        if self.selected_channel.as_ref() == Some(&id)
            && let Some(next) = next
        {
            self.right_pane_open = false;
            self.open_channel(next, window, cx);
        }
        cx.notify();
    }

    fn leave_channel(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        // A note on a channel left behind would only linger (#1526).
        let note_key = user_notes::channel_key(&id);
        let note = user_notes::stored(&note_key, cx);
        user_notes::set(&note_key, "", cx);
        self.send(Request::LeaveChannel {
            channel_id: id.to_string(),
        });
        self.offer_rejoin(&id, note, cx);
        self.drop_channel(id, window, cx);
    }

    /// "Left #name" with Undo, for a public channel (#1798): rejoining
    /// puts it back in the category it was in, with its note. A private
    /// channel needs an invitation, so it gets nothing.
    fn offer_rejoin(&mut self, id: &SharedString, note: Option<String>, cx: &mut Context<Self>) {
        let model = self.sidebar.read(cx).model();
        let Some((category, row)) = model.categories.iter().find_map(|category| {
            category
                .rows
                .iter()
                .find(|row| row.id == *id)
                .map(|row| (category, row))
        }) else {
            return;
        };
        if !matches!(row.kind, crate::sidebar::ChannelKind::Public) {
            return;
        }
        // The default Channels category is where a join lands anyway.
        let category_id = (category.kind != crate::sidebar::CategoryKind::Channels)
            .then(|| category.id.to_string());
        let name = row.own_name().clone();
        let id = id.clone();
        self.offer(
            "left-channel",
            t!("notice-channel-left", name = name.to_string()),
            t!("notice-undo"),
            8,
            cx,
            move |this, window, cx| {
                if let Some(note) = &note {
                    user_notes::set(&user_notes::channel_key(&id), note, cx);
                }
                this.join_channel(id.clone(), window, cx);
                if let Some(category_id) = category_id.clone() {
                    this.send(Command::MoveToCategory {
                        channel_ids: vec![id.to_string()],
                        category_id,
                    });
                }
            },
        );
    }

    /// Archives the channel (#208); like leaving, it goes from the sidebar
    /// at once.
    fn archive_channel(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.send(Request::ArchiveChannel {
            channel_id: id.to_string(),
        });
        self.drop_channel(id, window, cx);
    }

    /// The user is out of `id`, but not by a click here: whichever pane
    /// shows it closes or moves on.
    fn channel_gone(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_channel.as_ref() == Some(&id) {
            self.drop_channel(id, window, cx);
        } else {
            self.forget_visits(&id);
            self.close_split_showing(&id, window, cx);
        }
    }

    /// Takes `id` out of Back and Forward, as the user left or closed it.
    fn forget_visits(&mut self, id: &SharedString) {
        let mut at = 0;
        let mut kept: Vec<SharedString> = Vec::new();
        for (index, visited) in std::mem::take(&mut self.history).into_iter().enumerate() {
            if visited != *id && kept.last() != Some(&visited) {
                kept.push(visited);
            }
            if index == self.history_at {
                at = kept.len().saturating_sub(1);
            }
        }
        self.history = kept;
        self.history_at = at;
    }

    /// Takes a channel the user left or archived off the sidebar and opens
    /// the first public channel instead.
    fn drop_channel(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        // A held switch first shows the channel it switches to.
        self.end_pending_open(window, cx);
        self.forget_visits(&id);
        let mut model = self.sidebar.read(cx).model().clone();
        for category in model.categories.iter_mut() {
            category.rows.retain(|row| row.id != id);
        }
        let next = model
            .rows()
            .find(|row| matches!(row.kind, crate::sidebar::ChannelKind::Public))
            .map(|row| row.id.clone());
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.set_model(model, cx));
        self.joined.retain(|c| c.id != id);
        self.browse
            .update(cx, |browse, cx| browse.set_joined(&id, false, cx));
        self.right_pane_open = false;
        // A split pane showing it closes; the main pane moves on only if
        // it showed it.
        self.close_split_showing(&id, window, cx);
        if self.selected_channel.as_ref() != Some(&id) {
            self.preview_history.remove(&id);
            return cx.notify();
        }
        match next {
            Some(next) => self.open_channel(next, window, cx),
            None => {
                self.selected_channel = None;
                self.channel
                    .update(cx, |view, cx| view.set_model(None, window, cx));
                cx.notify();
            }
        }
        self.preview_history.remove(&id);
    }

    fn add_row(&mut self, category_id: &str, row: ChannelRow, cx: &mut Context<Self>) {
        let mut model = self.sidebar.read(cx).model().clone();
        if let Some(category) = model.categories.iter_mut().find(|c| c.id == category_id) {
            category.rows.push(row);
        }
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.set_model(model, cx));
    }

    /// Opens the New message people picker, asking sync for the team's
    /// people first when connected.
    fn new_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(live) = &self.live
            && let Some(team_id) = live.team()
        {
            live.send(Command::FindPeople {
                team_id: team_id.to_string(),
            });
        }
        self.new_message
            .update(cx, |view, cx| view.open(window, cx));
    }

    /// What the shown team's roles let the user do (#1282).
    pub(crate) fn team_rights(&self, cx: &App) -> crate::teams::TeamRights {
        let rail = self.teams_model.read(cx);
        rail.current_team()
            .map(|team| team.rights)
            .unwrap_or_default()
    }

    /// "New channel like this" (#1688): the create dialog filled in from
    /// `view`'s channel. Members are never copied: adding them would post
    /// join messages everyone sees.
    fn create_like(
        &mut self,
        view: &Entity<ChannelView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rights = self.team_rights(cx);
        if !rights.create() {
            return;
        }
        let Some(model) = view.read(cx).model().cloned() else {
            return;
        };
        let category = sidebar::filed_in(&self.sidebar.read(cx).model().categories, &model.id);
        let like = Like {
            name: model.name.clone(),
            header: model.header.clone(),
            purpose: model.purpose.clone(),
            private: model.kind == crate::sidebar::ChannelKind::Private,
            category,
        };
        let prefix = self
            .live
            .as_ref()
            .and_then(|live| live.channels_prefix())
            .map(SharedString::from);
        self.create_channel.update(cx, |view, cx| {
            view.open_like(prefix, rights, like, window, cx)
        });
    }

    /// Once `id`, the channel made like another, has its sidebar row, it
    /// gets that channel's header and category (#1688).
    fn finish_like(&mut self, id: &str) {
        let Some(live) = &self.live else {
            return;
        };
        // A person's username can read the same as a channel's address.
        let row = live
            .row_on_any_team(id)
            .0
            .filter(|row| !row.kind.is_direct());
        let handle = row.and_then(|row| row.handle);
        let Some((_, like)) = self
            .pending_like
            .take_if(|(made, _)| handle.as_ref() == Some(made))
        else {
            return;
        };
        let id = id.to_owned();
        if let Some(header) = like.header {
            live.send(Request::PatchChannel {
                channel_id: id.clone(),
                patch: matty_api::ChannelPatch {
                    header: Some(header.to_string()),
                    ..Default::default()
                },
            });
        }
        if let Some(category_id) = like.category {
            live.send(Command::MoveToCategory {
                channel_ids: vec![id],
                category_id: category_id.to_string(),
            });
        }
    }

    fn open_create_channel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_create_channel_named("", window, cx);
    }

    /// The create dialog with `name` typed, as the switcher's "Create
    /// channel" row opens it (#1658).
    pub(super) fn open_create_channel_named(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rights = self.team_rights(cx);
        // A shortcut or /create still lands here for a guest.
        if !rights.create() {
            return;
        }
        let prefix = self
            .live
            .as_ref()
            .and_then(|live| live.channels_prefix())
            .map(SharedString::from);
        self.create_channel
            .update(cx, |view, cx| view.open(prefix, rights, name, window, cx));
    }

    fn browse_channels(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rights = self.team_rights(cx);
        if !rights.browse {
            return;
        }
        self.browse
            .update(cx, |browse, cx| browse.set_can_create(rights.create(), cx));
        if let Some(live) = &self.live
            && let Some(team_id) = live.team()
        {
            live.send(Command::Browse {
                team_id: team_id.to_string(),
            });
        }
        self.browse.update(cx, |browse, cx| browse.open(window, cx));
    }

    /// Joins `id` from Browse: the sidebar gains the row and the channel
    /// opens. Sync owns the server side (PLAN §4.3); in preview the channel
    /// starts empty.
    fn join_channel(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        // Sync joins, and the channel opens once it is in the sidebar.
        if let Some(live) = &self.live {
            return live.send(Request::JoinChannel {
                channel_id: id.to_string(),
            });
        }
        if preview::enabled() {
            let directory = preview::directory();
            if let Some(channel) = directory.iter().find(|c| c.id == id) {
                let row = ChannelRow::new(
                    channel.id.clone(),
                    channel.name.clone(),
                    crate::sidebar::ChannelKind::Public,
                );
                self.add_row("channels", row, cx);
                self.joined.push(preview::joined_channel(channel));
            }
        }
        self.open_channel(id, window, cx);
    }

    fn go_history(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let mut at = self.history_at;
        loop {
            let Some(next) = at.checked_add_signed(delta) else {
                return;
            };
            let Some(id) = self.history.get(next).cloned() else {
                return;
            };
            at = next;
            // One gone since, as when it was closed on another device, has
            // nothing to show.
            let opens = self.live.as_ref().is_none_or(|live| {
                live.row_on_any_team(&id).0.is_some() || live.row_to_open(&id).is_some()
            });
            if opens {
                self.history_at = at;
                return self.show_channel(id, window, cx);
            }
        }
    }

    /// Alt+Up/Down and Alt+Shift+Up/Down from PLAN §4.4.
    fn step_channel(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        let next = self.sidebar.read(cx).shown().neighbor(step);
        if let Some(id) = next {
            self.open_channel(id, window, cx);
        }
    }

    /// Ctrl/Cmd+Shift+T (#1632): opens the newest thread from
    /// [`Self::recent_threads`] that is not already on screen, in its
    /// channel.
    fn reopen_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let showing = self
            .right_pane_open
            .then(|| match self.right_pane.read(cx).content() {
                Some(RightPaneContent::Thread(thread)) => Some(thread.root.id.clone()),
                _ => None,
            })
            .flatten();
        let Some((channel, root)) = self
            .recent_threads
            .iter()
            .find(|thread| Some(&thread.root) != showing.as_ref())
            .map(|thread| (thread.channel.clone(), thread.root.clone()))
        else {
            return;
        };
        let channel_known = self
            .live
            .as_ref()
            .is_none_or(|live| live.row_on_any_team(&channel).0.is_some());
        if !channel_known {
            // A channel left since: drop it and try the next.
            self.recent_threads
                .retain(|thread| thread.channel != channel);
            self.reopen_thread(window, cx);
            return;
        }
        self.open_recent_thread(channel, root, window, cx);
    }

    /// Opens a thread from [`Self::recent_threads`] in its channel; a
    /// channel left since drops out of the list quietly.
    fn open_recent_thread(
        &mut self,
        channel: SharedString,
        root: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .live
            .as_ref()
            .is_some_and(|live| live.row_on_any_team(&channel).0.is_none())
        {
            self.recent_threads
                .retain(|thread| thread.channel != channel);
            return;
        }
        if self.selected_channel.as_ref() != Some(&channel) {
            self.open_channel(channel, window, cx);
        }
        // The thread opens in the channel on screen, so a held switch ends.
        self.end_pending_open(window, cx);
        self.open_thread(root, cx);
    }

    /// Jumps to `post` in the channel the window is switching to or shows.
    /// An explicit jump doesn't wait behind a held switch ([`PendingOpen`]):
    /// the new channel shows now and takes the jump, so the post is looked
    /// for in it, never in the channel still on screen.
    fn jump_in_channel(&mut self, post: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.end_pending_open(window, cx);
        self.channel.update(cx, |view, cx| view.jump_to(post, cx));
    }

    /// [`Self::jump_in_channel`], with a reply's thread opened at it.
    fn jump_to_linked(&mut self, post: LinkedPost, window: &mut Window, cx: &mut Context<Self>) {
        let LinkedPost { id, root } = post;
        let Some(root) = root else {
            return self.jump_in_channel(id, window, cx);
        };
        self.jump_in_channel(root.clone(), window, cx);
        self.open_thread(root.clone(), cx);
        self.right_pane
            .update(cx, |pane, cx| pane.jump_to(root, id, cx));
    }

    /// The channel the channel view shows, whose messages and composer are
    /// on screen. The selected channel moves on first while a switch holds
    /// the previous channel on screen ([`PendingOpen`]).
    fn shown_channel(&self, cx: &App) -> Option<SharedString> {
        self.channel
            .read(cx)
            .model()
            .map(|model| model.id.clone())
            .or_else(|| self.selected_channel.clone())
    }

    /// Opens the thread under `post_id` in the right pane.
    fn open_thread(&mut self, post_id: SharedString, cx: &mut Context<Self>) {
        self.thread_left_unread = None;
        let Some(channel_id) = self.shown_channel(cx) else {
            return;
        };
        let excerpt = self
            .channel
            .read(cx)
            .model()
            .and_then(|model| model.posts.iter().find(|post| post.id == post_id))
            .map(|post| thread_excerpt(&post.body))
            .unwrap_or_default();
        remember_thread(
            &mut self.recent_threads,
            RecentThread {
                channel: channel_id.clone(),
                root: post_id.clone(),
                excerpt,
                channel_name: SharedString::default(),
            },
        );
        // The thread is in the open channel: its people have the presence
        // the pane's avatars show.
        let profiles = self
            .channel
            .read(cx)
            .model()
            .map(|model| model.profiles.clone())
            .unwrap_or_default();
        self.right_pane.update(cx, |pane, cx| {
            pane.set_profiles(profiles, cx);
            pane.set_typing(Vec::new(), cx);
        });
        // The thread is already on screen (its root clicked again, #750):
        // keep it. Sync would not publish it again, so clearing the pane
        // would leave it empty.
        let showing = matches!(
            self.right_pane.read(cx).content(),
            Some(RightPaneContent::Thread(thread)) if thread.root.id == post_id
        ) && self
            .live
            .as_ref()
            .is_none_or(|live| live.open_thread_root() == Some(post_id.as_ref()));
        if showing {
            if !self.right_pane_open
                && let Some(thread) = self.live.as_mut().and_then(|live| live.reopen_thread())
            {
                self.right_pane.update(cx, |pane, cx| {
                    pane.set_thread(thread, cx);
                    pane.scroll_to_new_replies(cx);
                });
            }
            self.right_pane_open = true;
            cx.notify();
            return;
        }
        if let Some(live) = &mut self.live {
            // Sync publishes the thread from the cache at once and again as
            // replies arrive; until then the pane is empty, unless the thread
            // was open before and shows as it was.
            let kept = live.open_thread(&post_id);
            self.right_pane.update(cx, |pane, cx| {
                pane.set_content(
                    kept.map(|thread| RightPaneContent::Thread(Rc::new(thread))),
                    cx,
                )
            });
            self.right_pane_open = true;
            cx.notify();
            return;
        }
        let thread = preview::enabled()
            .then(|| self.channel.read(cx).model())
            .flatten()
            .filter(|model| model.id == channel_id)
            .and_then(|model| preview::thread_in(model, &post_id));
        self.right_pane.update(cx, |pane, cx| {
            pane.set_content(
                thread.map(|thread| RightPaneContent::Thread(Rc::new(thread))),
                cx,
            );
            if preview::enabled() {
                pane.set_typing(preview::thread_typing(), cx);
            }
        });
        self.right_pane_open = true;
        cx.notify();
    }

    /// Opens the direct message with `user_id` (the user's own included)
    /// in the focused pane. One not in the sidebar yet is asked of sync,
    /// which finds or creates it and opens it once it is there.
    fn open_direct(&mut self, user_id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.direct_channel(&user_id, cx) {
            self.open_in_focused_pane(id, window, cx);
        } else {
            self.send(Request::OpenDirect {
                user_ids: vec![user_id.to_string()],
            });
        }
    }

    /// "Reply privately" (#1502): opens the direct message with the
    /// post's author; its composer takes the quote and a link back once it
    /// shows.
    pub(super) fn reply_privately(
        &mut self,
        user_id: SharedString,
        post: &str,
        quote: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut text = channel::quoted("", quote).trim_end().to_string();
        if let Some(link) = self.permalink(post) {
            text.push_str(&format!("\n> [{}]({link})", t!("chan-original-message")));
        }
        text.push_str("\n\n");
        if self.live.is_none() && self.direct_channel(&user_id, cx).is_none() {
            return;
        }
        cx.set_global(PrivateReply(Some((user_id.clone(), text))));
        self.open_direct(user_id, window, cx);
        // A direct message already on screen gets no new model to take
        // the quote with.
        let split = self.split.pane.as_ref();
        let split = split.and_then(|pane| pane.read(cx).channel_view().cloned());
        for view in [Some(self.channel.clone()), split].into_iter().flatten() {
            view.update(cx, |view, cx| view.take_private_reply(window, cx));
        }
    }

    /// The sidebar's direct message with the person `user_id`.
    fn direct_channel(&self, user_id: &str, cx: &App) -> Option<SharedString> {
        self.sidebar
            .read(cx)
            .model()
            .rows()
            .find(|row| {
                matches!(row.kind, crate::sidebar::ChannelKind::Direct { .. })
                    && row.person.as_deref() == Some(user_id)
            })
            .map(|row| row.id.clone())
    }

    /// The right pane moves on: sync stops keeping its thread or listing.
    fn leave_thread(&mut self) {
        if let Some(live) = &mut self.live {
            live.close_thread();
            live.close_listing();
            live.close_channel_files();
        }
    }

    /// Search and listings open beside the last channel. Restore its row
    /// without marking it read (docs/specs/sidebar-places-and-switching.md §1).
    fn prepare_channel_panel(&mut self, cx: &mut Context<Self>) {
        self.leave_thread();
        if self.threads_open || self.drafts_open {
            self.threads_open = false;
            self.drafts_open = false;
            let channel = self.selected_channel.clone();
            self.sidebar
                .update(cx, |sidebar, cx| sidebar.highlight(channel, cx));
            self.remember_place(cx);
        }
    }

    pub(super) fn show_listing(&mut self, content: RightPaneContent, cx: &mut Context<Self>) {
        self.prepare_channel_panel(cx);
        self.right_pane
            .update(cx, |pane, cx| pane.set_content(Some(content), cx));
        self.right_pane_open = true;
        cx.notify();
    }

    /// Runs a message search in the right pane.
    fn search(&mut self, query: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.prepare_channel_panel(cx);
        if !query.trim().is_empty() {
            settings::change(cx, |settings| settings.remember_search(&query));
        }
        // With the network gone it runs too: the messages on this computer
        // answer it.
        if let Some(live) = self.live.as_mut()
            && !query.is_empty()
        {
            live.search(&query);
        }
        let preview = preview::enabled();
        let model = SearchModel {
            results: if preview && !query.is_empty() {
                preview::search(&query)
            } else {
                vec![]
            },
            searching: !preview && !query.is_empty(),
            this_computer: preview && self.connection == ConnectionState::Offline,
            all_teams: self.live.as_ref().and_then(|live| live.search_scope()),
            query,
            ..Default::default()
        };
        let hints = self
            .live
            .as_ref()
            .map(|live| live.search_hints())
            .or_else(|| preview.then(preview::search_hints))
            .unwrap_or_default();
        self.right_pane.update(cx, |pane, cx| {
            pane.set_search_hints(hints);
            pane.set_search(model, window, cx)
        });
        self.right_pane_open = true;
        cx.notify();
    }

    /// Searches for what `username` wrote (#1528), in `channel` when it is
    /// a channel with a name to search in; a direct or group message has
    /// none, so that searches everywhere.
    fn find_messages_of(
        &mut self,
        username: &str,
        channel: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let handle = channel.and_then(|channel| {
            let row = self.live.as_ref()?.row(&channel)?;
            (!row.kind.is_direct()).then_some(row.handle?)
        });
        let query = profile::find_query(username, handle.as_deref());
        self.search(query.into(), window, cx);
    }

    /// "Search in this channel": the search field with `in:` and the
    /// channel's URL name (or `@username` for a direct message) typed,
    /// waiting for the words. Nothing runs until the user presses Enter.
    fn search_in(&mut self, channel: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let Some(scope) = self
            .live
            .as_ref()
            .and_then(|live| live.row(channel))
            .and_then(|row| search_scope(row.kind, row.handle?))
        else {
            return;
        };
        self.search("".into(), window, cx);
        self.right_pane
            .update(cx, |pane, cx| pane.type_search(scope.into(), window, cx));
    }

    /// "Search in this category" (#1759): the search field with an `in:`
    /// for each of the category's channels, waiting for the words. Group
    /// messages have no name for `in:` and stay out; past
    /// [`CATEGORY_SEARCH_MAX`] channels the rest stay out too, and a notice
    /// says so.
    fn search_category(
        &mut self,
        ids: &[SharedString],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = self.live.as_ref() else {
            return;
        };
        let scopes: Vec<String> = ids
            .iter()
            .filter_map(|id| live.row(id))
            .filter_map(|row| search_scope(row.kind, row.handle?))
            .collect();
        if scopes.is_empty() {
            return;
        }
        let left_out = scopes.len().saturating_sub(CATEGORY_SEARCH_MAX);
        let scope: String = scopes.into_iter().take(CATEGORY_SEARCH_MAX).collect();
        self.search("".into(), window, cx);
        self.right_pane
            .update(cx, |pane, cx| pane.type_search(scope.into(), window, cx));
        if left_out > 0 {
            self.toast(
                "search-category",
                t!("notice-search-category-cut", count = left_out),
                5,
                cx,
            );
        }
    }

    /// Everything said in `channel` on `day` (#1657), run at once. A
    /// group message has no name for `in:`, so it searches that day
    /// everywhere.
    pub(super) fn search_day(
        &mut self,
        channel: &SharedString,
        day: &SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = self.live.as_ref() else {
            return;
        };
        let scope = live
            .row_on_any_team(channel)
            .0
            .and_then(|row| search_scope(row.kind, row.handle?))
            .unwrap_or_default();
        self.search(format!("{scope}on:{day}").into(), window, cx); // i18n-ignore
    }

    /// What the user wrote on one day (#1703): today, or `days_back`
    /// days before, where the user is.
    fn search_wrote(&mut self, days_back: i64, window: &mut Window, cx: &mut Context<Self>) {
        let day = clock::now()
            .date()
            .checked_sub(Span::new().days(days_back))
            .unwrap_or_else(|_| clock::now().date());
        self.search_wrote_in(&format!("on:{day}"), window, cx); // i18n-ignore
    }

    /// What the user wrote this week, or `weeks_back` weeks ago, with weeks
    /// starting as Preferences say (#1777).
    fn search_wrote_week(&mut self, weeks_back: i64, window: &mut Window, cx: &mut Context<Self>) {
        let first_day = crate::settings::WeekStart::current(cx).first_day();
        if let Some(range) = week_range(clock::now().date(), first_day, weeks_back) {
            self.search_wrote_in(&range, window, cx);
        }
    }

    fn search_wrote_in(&mut self, when: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(query) = self.live.as_ref().and_then(|live| mine_query(live, None)) {
            self.search(format!("{query} {when}").into(), window, cx);
        }
    }

    /// What the user wrote, newest first: in `channel` when given, else
    /// everywhere search reaches.
    pub(super) fn search_mine(
        &mut self,
        channel: Option<&SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if preview::enabled() && channel.is_none() {
            self.find_messages_of(&preview::account().username, None, window, cx);
            return;
        }
        let live = self.live.as_ref();
        if let Some(query) = live.and_then(|live| mine_query(live, channel)) {
            self.search(query.into(), window, cx);
        }
    }

    /// Messages in `channel` that @-mention the user (#1725).
    pub(super) fn search_mentions(
        &mut self,
        channel: &SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let live = self.live.as_ref();
        if let Some(query) = live.and_then(|live| mentions_query(live, channel)) {
            self.search(query.into(), window, cx);
        }
    }

    /// Cmd+F: back to the search field, keeping a search that is open.
    fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.right_pane_open
            && matches!(
                self.right_pane.read(cx).content(),
                Some(RightPaneContent::Search(_))
            );
        if open {
            self.right_pane
                .update(cx, |pane, cx| pane.focus_search_field(window, cx));
        } else {
            self.search("".into(), window, cx);
        }
    }

    /// Asks the server for the listing the right pane shows.
    fn ask_listing(&mut self, ask: impl FnOnce(&mut Live), cx: &mut Context<Self>) {
        if let Some(live) = self.live.as_mut() {
            ask(live);
            self.right_pane
                .update(cx, |pane, cx| pane.set_loading(true, cx));
        }
    }

    /// Opens the edit history of one of the user's posts (#963).
    fn show_edit_history(&mut self, post: &SharedString, cx: &mut Context<Self>) {
        self.show_listing(RightPaneContent::EditHistory(Vec::new()), cx);
        self.ask_listing(|live| live.show_edit_history(post), cx);
    }

    fn show_pinned(&mut self, cx: &mut Context<Self>) {
        let Some(channel) = self.channel.read(cx).model().cloned() else {
            return;
        };
        let posts = in_preview(|| preview::pinned(&channel));
        self.show_listing(
            RightPaneContent::Pinned {
                channel_name: channel.name.clone(),
                direct: channel.kind.is_direct(),
                posts,
            },
            cx,
        );
        self.ask_listing(|live| live.show_pinned(&channel.id), cx);
    }

    /// Opens the switcher to pick a channel to add `profile` to (#212),
    /// once the card that asked has closed and handed focus back.
    fn pick_channel_for(&self, profile: &UserProfile, window: &mut Window) {
        let (profile, switcher) = (profile.clone(), self.switcher.clone());
        window.on_next_frame(move |window, cx| {
            let pick = Pick::AddTo(Box::new(profile));
            switcher.update(cx, |switcher, cx| switcher.open_to(pick, window, cx));
        });
    }

    /// Lists the open channel's files in the right pane (#208).
    fn show_channel_files(&mut self, cx: &mut Context<Self>) {
        self.show_files_of(&self.channel.clone(), cx);
    }

    /// Lists the files of the channel `view` shows.
    fn show_files_of(&mut self, view: &Entity<ChannelView>, cx: &mut Context<Self>) {
        let Some(channel) = view.read(cx).model().cloned() else {
            return;
        };
        let files = preview::enabled().then(|| preview::channel_files(&channel));
        self.show_listing(
            RightPaneContent::ChannelFiles {
                channel_name: channel.name.clone(),
                direct: channel.kind.is_direct(),
                files,
            },
            cx,
        );
        if let Some(live) = self.live.as_mut() {
            live.show_files_of(&channel.id);
        }
    }

    /// Saved messages with only `channel`'s shown (#1730).
    pub(super) fn show_saved_in(&mut self, channel: &SharedString, cx: &mut Context<Self>) {
        let name = self
            .live
            .as_ref()
            .and_then(|live| live.row_on_any_team(channel).0)
            .map(|row| right_pane::place_label(&row.name, row.kind.is_direct()))
            .unwrap_or_default();
        self.show_saved(cx);
        let channel = channel.clone();
        self.right_pane
            .update(cx, |pane, cx| pane.set_saved_in(Some((channel, name)), cx));
    }

    fn show_saved(&mut self, cx: &mut Context<Self>) {
        self.right_pane
            .update(cx, |pane, cx| pane.set_saved_in(None, cx));
        let posts = in_preview(preview::saved);
        self.show_listing(RightPaneContent::Saved(posts), cx);
        self.ask_listing(|live| live.show_saved(), cx);
    }

    fn show_mentions(&mut self, cx: &mut Context<Self>) {
        let posts = in_preview(preview::mentions);
        self.show_listing(RightPaneContent::Mentions(posts), cx);
        self.ask_listing(|live| live.show_mentions(), cx);
    }

    /// Shows a channel's members and admins after a change to them.
    fn set_members(
        &mut self,
        profiles: Vec<UserProfile>,
        admins: Vec<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.right_pane.update(cx, |pane, cx| {
            pane.set_profiles(profiles.clone(), cx);
            pane.set_admins(admins.clone(), cx);
        });
        self.channel.update(cx, |view, cx| {
            view.set_profiles(profiles, cx);
            view.set_admins(admins, cx);
        });
    }

    /// Says how Invite people went (#1347): how many went out, and for
    /// each that did not, who and the server's reason, as the official
    /// dialog's Invitations Not Sent lists them.
    fn invite_notice(&mut self, report: crate::live::InviteReport, cx: &mut Context<Self>) {
        if report.sent == 0 && report.failed.is_empty() {
            return;
        }
        let notice = if report.failed.is_empty() {
            Notice::new(t!("invite-sent", count = report.sent)).timeout(Duration::from_secs(4))
        } else {
            let reasons: Vec<String> = report
                .failed
                .iter()
                .map(|(who, why)| format!("{who}: {why}"))
                .collect();
            let title = if report.sent == 0 {
                t!("invite-not-sent", count = report.failed.len())
            } else {
                t!(
                    "invite-partly-sent",
                    sent = report.sent,
                    count = report.failed.len()
                )
            };
            Notice::new(title)
                .description(reasons.join("\n"))
                .timeout(Duration::from_secs(12))
        };
        self.show_notice(format!("invites.{}", report.failed.len()), notice, cx);
    }

    /// Keeps an open info pane in step with the channel header's star.
    fn refresh_channel_info(&mut self, cx: &mut Context<Self>) {
        let showing = matches!(
            self.right_pane.read(cx).content(),
            Some(RightPaneContent::ChannelInfo(_))
        );
        if showing && self.right_pane_open {
            let view = self.info_from.as_ref().and_then(|view| view.upgrade());
            self.show_info_of(&view.unwrap_or_else(|| self.channel.clone()), cx);
        }
    }

    /// The view the right pane's info of channel `id` came from, while it
    /// still shows that channel.
    fn info_view(&self, id: &SharedString, cx: &App) -> Option<Entity<ChannelView>> {
        self.info_from
            .as_ref()
            .and_then(|view| view.upgrade())
            .into_iter()
            .chain([self.channel.clone()])
            .find(|view| view.read(cx).model().is_some_and(|model| model.id == *id))
    }

    /// Shows the current channel's info in the right pane.
    fn show_channel_info(&mut self, cx: &mut Context<Self>) {
        self.show_info_of(&self.channel.clone(), cx);
    }

    /// Shows the info of `view`'s channel in the right pane.
    fn show_info_of(&mut self, view: &Entity<ChannelView>, cx: &mut Context<Self>) {
        self.leave_thread();
        self.info_from = Some(view.downgrade());
        let info = view.read(cx).model().cloned();
        // Mattermost lists the members, admins first, as the pane opens;
        // a big channel's wait for "Show all".
        if let Some(live) = &self.live
            && let Some(channel) = info.as_ref().filter(|channel| {
                (channel.profiles.len() < channel.members || !live.members_loaded())
                    && channel.members <= MEMBERS_AT_OPEN
            })
        {
            live.load_members(&channel.id);
        }
        self.right_pane.update(cx, |pane, cx| {
            pane.set_content(info.map(RightPaneContent::ChannelInfo), cx)
        });
        self.right_pane_open = true;
        cx.notify();
    }

    /// The channel view, with the right pane beside it when open. gpuicn's
    /// Resizable sizes its first pane, so the persisted right-pane width is
    /// turned into a channel width from the space the split has.
    fn content(&self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        if self.threads_open {
            return cached_pane(&self.threads);
        }
        if self.drafts_open {
            return cached_pane(&self.drafts);
        }
        if self.right_pane_expanded() {
            return cached_pane(&self.right_pane);
        }
        if !layout.docked {
            return self.channel_area(layout, cx);
        }
        let extent = layout.body - SPLIT_HANDLE;
        Resizable::new("main.right-split", "Resize right pane", px(layout.channels))
            .first(self.channel_area(layout, cx))
            .second(cached_pane(&self.right_pane))
            .first_limits(PaneLimits::new(px(layout.channel_min), px(100_000.)))
            .second_limits(PaneLimits::new(px(RIGHT_PANE_MIN), px(RIGHT_PANE_MAX)))
            .on_resize(move |width: &Pixels, _, cx| {
                let right = (extent - f32::from(*width)).clamp(RIGHT_PANE_MIN, RIGHT_PANE_MAX);
                settings::change(cx, |s| s.right_pane_width = right);
            })
            .into_any_element()
    }

    /// Whether the right pane shows in the channel's place.
    pub(super) fn right_pane_expanded(&self) -> bool {
        self.right_pane_open && self.right_pane_expanded && !self.threads_open && !self.drafts_open
    }

    /// Focus mode (#1602): hides the sidebar and the right pane, and on
    /// the second press brings back whichever were open.
    fn toggle_focus_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((sidebar, pane)) = self.focus_saved.take() {
            self.sidebar_visible = sidebar;
            self.right_pane_open = pane;
        } else {
            self.focus_saved = Some((self.sidebar_visible, self.right_pane_open));
            self.sidebar_visible = false;
            self.sidebar_drawer_open = false;
            self.right_pane_open = false;
            self.end_peek();
            let keys = actions::shortcut_for("Focus mode");
            self.toast(
                "focus-mode",
                match keys {
                    Some(keys) => t!("focus-mode-on", keys = keys.to_string()),
                    None => t!("focus-mode-on-plain"),
                },
                4,
                cx,
            );
        }
        // The composer keeps the caret, whatever was focused in the parts
        // that hid.
        window.dispatch_action(Box::new(actions::FocusComposer), cx);
        cx.notify();
    }

    fn close_thread_detail(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.threads
            .update(cx, |threads, cx| threads.close_detail(window, cx));
        self.leave_thread();
        cx.notify();
    }

    fn right_pane_focused(&self, window: &Window, cx: &App) -> bool {
        gpui_kit::Focusable::focus_handle(self.right_pane.read(cx), cx).contains_focused(window, cx)
    }

    /// The right pane closes with focus in it: the keys go back to the
    /// channel beside it, not nowhere.
    fn focus_beside_right_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.second_focused() {
            return self.focus_composer_in_pane(window, cx);
        }
        self.channel
            .update(cx, |channel, cx| channel.take_focus_back(window, cx));
    }

    /// Expand in the right pane's header, or Cmd/Ctrl+Shift+.: the open
    /// right pane takes the channel's place, or goes back beside it.
    fn toggle_right_pane_expanded(&mut self, cx: &mut Context<Self>) {
        if self.threads_open {
            self.threads
                .update(cx, |threads, cx| threads.toggle_expanded(cx));
        } else if self.right_pane_open && !self.drafts_open {
            self.right_pane_expanded = !self.right_pane_expanded;
            cx.notify();
        }
    }

    /// A character typed while nothing that takes keys has focus, as after
    /// a click on a header button, a pane or a closed menu, goes to the
    /// composer and puts the caret there, as in Mattermost and Slack: the
    /// thread's reply box from its pane, the channel's from anywhere else.
    /// Keys with Cmd or Ctrl, Space and Enter stay with whatever has focus.
    fn type_to_composer(
        &mut self,
        event: &gpui_kit::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = event.keystroke.modifiers;
        let Some(text) = event
            .keystroke
            .key_char
            .clone()
            .filter(|text| text.chars().all(|c| !c.is_control() && !c.is_whitespace()))
            .filter(|text| !text.is_empty())
        else {
            return;
        };
        if modifiers.control || modifiers.platform || modifiers.function {
            return;
        }
        if self.type_text(text, window, cx) {
            cx.stop_propagation();
        }
    }

    /// Types `text` as [`Self::type_to_composer`] does and puts the caret
    /// after it, or returns false where focus rests on something else or
    /// there is nowhere to type.
    fn type_text(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // Only where focus rests on the window, a pane or a button of
        // theirs: a text field, a menu, a dialog, a selected message and
        // the sidebar's list have keys of their own.
        const RESTING: [&str; 6] = [
            actions::MAIN_WINDOW,
            actions::SPLIT_PANE,
            "SelectionRoot", // i18n-ignore: a key context
            actions::CHANNEL_VIEW,
            actions::RIGHT_PANE,
            "Composer", // i18n-ignore: a key context
        ];
        let stack = window.context_stack();
        let resting = stack.iter().all(|context| {
            RESTING.iter().any(|name| context.contains(name)) && !context.contains("Input")
        });
        if !resting {
            return false;
        }
        // In a thread's pane the reply box is the one in reach.
        let in_thread = stack
            .iter()
            .any(|context| context.contains(actions::RIGHT_PANE))
            && matches!(
                self.right_pane.read(cx).content(),
                Some(RightPaneContent::Thread(_))
            );
        if in_thread {
            self.right_pane
                .update(cx, |pane, cx| pane.type_reply(text, window, cx));
            return true;
        }
        // With split view's second pane focused, its own composer (#906).
        if self.second_focused() {
            let channel = self
                .shown_split()
                .and_then(|pane| pane.read(cx).channel_view().cloned());
            let Some(channel) = channel.filter(|channel| channel.read(cx).can_type()) else {
                return false;
            };
            channel.update(cx, |channel, cx| channel.insert_text(text, window, cx));
            return true;
        }
        let composer_shown = self.login.is_none()
            && !self.threads_open
            && !self.drafts_open
            && !self.right_pane_expanded()
            && self.split.main_focused();
        if !composer_shown || !self.channel.read(cx).can_type() {
            return false;
        }
        self.channel
            .update(cx, |channel, cx| channel.insert_text(text, window, cx));
        true
    }

    /// The window's own key context, which says while the go-to keys are
    /// off (#2136): then G is held back nowhere.
    fn key_context(&self, cx: &App) -> gpui_kit::KeyContext {
        let mut context = gpui_kit::KeyContext::default();
        context.add(actions::MAIN_WINDOW);
        if !settings::get(cx).go_to_keys || self.login.is_some() {
            context.add(actions::GO_TO_OFF);
        }
        context
    }

    /// With the go-to keys on, a G waits for the letter that says where. A
    /// key that says nowhere means it was typing: both go where
    /// [`Self::type_to_composer`] puts them, together, since GPUI would let
    /// go of the G first and lose this key as focus moves. Backspace and
    /// Escape take the G back. A shortcut runs as ever, after the G.
    fn end_go_to(
        &mut self,
        keystroke: &gpui_kit::Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = keystroke.modifiers;
        if modifiers.control || modifiers.platform || modifiers.function {
            return;
        }
        let Some(mut text) =
            window
                .pending_input()
                .and_then(|pending| match pending.keystrokes() {
                    [waiting] if waiting.key == "g" => waiting.key_char.clone(),
                    _ => None,
                })
        else {
            return;
        };
        if actions::ends_go_to(keystroke) {
            return;
        }
        match keystroke.key_char.as_deref() {
            _ if matches!(keystroke.key.as_str(), "backspace" | "escape") => text.clear(),
            Some(typed) if !typed.chars().any(char::is_control) => text.push_str(typed),
            _ => {}
        }
        if self.type_text(text, window, cx) {
            cx.stop_propagation();
        }
    }

    /// The sidebar is pinned and hasn't stepped aside for the right pane.
    pub(super) fn sidebar_shown(&self) -> bool {
        self.sidebar_visible && !self.sidebar_aside
    }

    /// Keeps the narrow-window drawers in step with their open flags, and
    /// lets a dismissal from a drawer (Escape, the backdrop) clear the flag.
    fn sync_drawers(&mut self, layout: Layout, window: &mut Window, cx: &mut Context<Self>) {
        let signed_in = self.login.is_none();
        if !self.right_pane_open {
            self.right_pane_expanded = false;
        }
        let expanded = self.right_pane_expanded();
        self.right_pane
            .update(cx, |pane, cx| pane.set_expanded(expanded, cx));
        let right = self.right_pane_open
            && !layout.docked
            && signed_in
            && !expanded
            && !self.threads_open
            && !self.drafts_open;
        if sync_drawer(
            &self.right_drawer,
            &mut self.right_drawer_shown,
            right,
            window,
            cx,
        ) {
            self.right_pane_open = false;
        }
        self.sidebar_drawer_open &= layout.sidebar_drawer;
        let sidebar = self.sidebar_drawer_open && signed_in;
        if sync_drawer(
            &self.sidebar_drawer,
            &mut self.sidebar_drawer_shown,
            sidebar,
            window,
            cx,
        ) {
            self.sidebar_drawer_open = false;
        }
    }

    /// The sidebar as a drawer from the left edge, mounted always and shown
    /// only in a narrow window (PLAN §4.1).
    fn sidebar_drawer(&self, width: f32, cx: &App) -> impl IntoElement + use<> {
        Drawer::new("main.sidebar-drawer", &self.sidebar_drawer)
            .direction(DrawerSide::Left)
            .content(
                DrawerContent::new("main.sidebar-drawer.panel", "Sidebar")
                    .w(px(width))
                    .child(self.sidebar.clone())
                    .children(crate::calls::bar(cx)),
            )
    }

    /// The right pane as a drawer from the right edge, mounted always and
    /// shown only in a narrow window (PLAN §4.1).
    fn right_drawer(&self, width: f32) -> impl IntoElement + use<> {
        Drawer::new("main.right-drawer", &self.right_drawer)
            .direction(DrawerSide::Right)
            .content(
                DrawerContent::new("main.right-drawer.panel", "Right pane")
                    .w(px(width))
                    .child(selection_scope::pane(
                        &self.right_pane,
                        self.right_pane.clone().into_any_element(),
                    )),
            )
    }

    fn remember_bounds(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.is_fullscreen() {
            // Keep the windowed size to come back to.
            self.settings.update(cx, |store, cx| {
                if store.get().window.is_some_and(|saved| !saved.fullscreen) {
                    store.update(cx, |s| {
                        if let Some(saved) = &mut s.window {
                            saved.fullscreen = true;
                        }
                    })
                }
            });
            return;
        }
        let maximized = window.is_maximized();
        #[cfg(target_os = "windows")]
        let Some(bounds) = window_geometry::bounds_to_save(window, maximized) else {
            return;
        };
        #[cfg(not(target_os = "windows"))]
        let bounds = window.window_bounds().get_bounds();
        let geometry = WindowGeometry {
            x: f32::from(bounds.origin.x),
            y: f32::from(bounds.origin.y),
            width: f32::from(bounds.size.width),
            height: f32::from(bounds.size.height),
            maximized,
            fullscreen: false,
        };
        // Only the next launch reads it. A window being dragged or resized sends
        // one for each step, and `change` would set the theme and redraw every
        // window each time.
        settings::note(cx, |s| s.window = Some(geometry));
    }

    /// Names the window after what it shows, as the desktop app's title
    /// follows the channel: "#town-square - Matty", with "(2) " in front
    /// for two mentions or "* " for other unreads.
    /// A browser's tab is named by `set_page_title`.
    fn sync_title(&mut self, window: &mut Window, cx: &App) {
        if cfg!(target_family = "wasm") {
            return;
        }
        let place: Option<SharedString> = if self.login.is_some() {
            None
        } else if self.threads_open {
            Some(t!("threads-title"))
        } else if self.drafts_open {
            Some(t!("drafts-title"))
        } else {
            self.channel.read(cx).model().map(|model| match model.kind {
                crate::sidebar::ChannelKind::Direct { .. }
                | crate::sidebar::ChannelKind::Group { .. } => model.name.clone(),
                _ => format!("#{}", model.name).into(),
            })
        };
        let title: SharedString = match place {
            Some(place) => t!("window-title", place = place.to_string()),
            None => "Matty".into(), // i18n-ignore: product name
        };
        // As the web app's tab title: mentions counted, other unreads starred.
        let title = match self.badge.unwrap_or_default() {
            Badge::Mentions(count) => {
                t!(
                    "window-title-mentions",
                    count = count,
                    title = title.to_string()
                )
            }
            Badge::Unread => {
                t!("window-title-unread", title = title.to_string())
            }
            Badge::Clear => title,
        };
        if title != self.window_title {
            window.set_window_title(&title);
            self.window_title = title;
        }
    }

    fn zoom(&mut self, step: Option<f32>, cx: &mut Context<Self>) {
        settings::change(cx, |s| {
            s.zoom = match step {
                Some(step) => ((s.zoom + step) * 10.).round() / 10.,
                None => 1.,
            }
        });
    }

    /// The pointer came to rest on, or left, one of the things that keep the
    /// hidden sidebar peeking: it slides in at once, and out 200ms after the
    /// pointer has left them all (spec §3).
    fn peek_hover(&mut self, part: PeekPart, hovered: bool, cx: &mut Context<Self>) {
        match part {
            PeekPart::Toggle => self.peek_hover.toggle = hovered,
            PeekPart::Edge => self.peek_hover.edge = hovered,
            PeekPart::Panel => self.peek_hover.panel = hovered,
        }
        if self.peek_hover.any() {
            self.peek_hide = None;
            if !self.sidebar_shown() && !self.sidebar_peek {
                self.sidebar_peek = true;
                cx.notify();
            }
        } else {
            self.hide_peek_soon(cx);
        }
    }

    /// Slides the peeked sidebar out in 200ms unless the pointer comes back
    /// first. While one of its menus is open or a row is dragged it stays,
    /// and the wait starts over.
    fn hide_peek_soon(&mut self, cx: &mut Context<Self>) {
        if !self.sidebar_peek || self.peek_hide.is_some() {
            return;
        }
        self.peek_hide = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                let busy = this.update(cx, |this, cx| this.sidebar.read(cx).busy(cx));
                if !matches!(busy, Ok(true)) {
                    break;
                }
            }
            this.update(cx, |this, cx| {
                this.peek_hide = None;
                if !this.peek_hover.any() {
                    this.sidebar_peek = false;
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// Ends the peek at once: the sidebar was shown, or hidden again.
    fn end_peek(&mut self) {
        self.sidebar_peek = false;
        self.peek_hover = PeekHover::default();
        self.peek_hide = None;
    }

    /// While the docked sidebar is hidden: a 14px zone at the window's left
    /// edge that peeks it, and the sidebar itself sliding in over the
    /// content, which it does not resize. Both start under the pane
    /// headers, so Toggle sidebar stays in reach: clicking it while the
    /// sidebar peeks pins it (spec §3).
    fn sidebar_peek_overlay(
        &mut self,
        narrow: bool,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.sidebar_shown() || narrow || self.login.is_some() {
            self.end_peek();
            self.sidebar
                .update(cx, |sidebar, cx| sidebar.set_floating(false, cx));
            return None;
        }
        let theme = UiTheme::read(cx).clone();
        let shown = crate::ui::theme::transition_value(
            "main.sidebar.peek",
            if self.sidebar_peek { 1. } else { 0. },
            Duration::from_millis(140),
            window,
            cx,
        );
        let showing = shown > 0.001;
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.set_floating(showing, cx));
        let top = scaled(&theme, metrics::HEADER_HEIGHT);
        let edge = div()
            .id("main.sidebar.edge")
            .absolute()
            .left_0()
            .top(top)
            .bottom_0()
            .w(px(14.))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.peek_hover(PeekPart::Edge, *hovered, cx)
            }));
        let panel = showing.then(|| {
            div()
                .id("main.sidebar.peek")
                .absolute()
                .top(top)
                .bottom_0()
                .left(-width * (1. - shown))
                .w(width)
                .occlude()
                .shadow_lg()
                .border_r(style::hairline())
                .border_color(theme.colors.sidebar_border)
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    this.peek_hover(PeekPart::Panel, *hovered, cx)
                }))
                .child(cached_pane(&self.sidebar))
                .children(crate::calls::bar(cx))
        });
        Some(
            div()
                .absolute()
                .inset_0()
                .child(edge)
                .children(panel)
                .into_any_element(),
        )
    }

    /// Signed out there is nothing to navigate: a bar for the window
    /// controls only.
    fn title_bar(&self) -> impl IntoElement + use<> {
        TitleBar::new().page(true).h(px(metrics::TITLE_BAR_HEIGHT))
    }

    /// Names the browser tab after the open channel and what is unread,
    /// as the web app does; a browser has no dock badge.
    #[cfg(target_family = "wasm")]
    fn set_page_title(&mut self, cx: &mut Context<Self>) {
        let sidebar = self.sidebar.read(cx).model();
        let channel = sidebar
            .selected
            .as_ref()
            .and_then(|selected| sidebar.row(selected).map(|row| row.name.clone()));
        let rail = self.teams_model.read(cx);
        let team = rail.current_team().map(|team| team.name.clone());
        let badge = self.badge.unwrap_or_default();
        let title = crate::badge::page_title(badge, channel.as_deref(), team.as_deref());
        let Some(document) = web_sys::window().and_then(|window| window.document()) else {
            return;
        };
        if document.title() != title {
            document.set_title(&title);
        }
        // The tab's icon gets the web app's dot too; the page's own icon
        // comes back when nothing waits.
        let icon = crate::badge::favicon(badge).unwrap_or_else(|| "favicon.svg".to_owned());
        // The address follows the open channel, once a channel the address
        // named at load has opened.
        if self.web_path.is_none()
            && let Some(live) = &self.live
            && let Some(hash) = sidebar
                .selected
                .as_ref()
                .and_then(|selected| live.channel_link(selected))
                .and_then(|link| crate::web_route::hash_for(&link, live.server()))
        {
            crate::web_route::show(&hash);
        }
        if let Ok(Some(link)) = document.query_selector("link[rel='icon']")
            && link.get_attribute("href").as_deref() != Some(icon.as_str())
            && let Err(error) = link.set_attribute("href", &icon)
        {
            tracing::warn!(?error, "could not set the tab's icon");
        }
    }

    /// Tells sync the cache limit Settings holds, when it changed.
    fn send_cache_limit(&mut self, cx: &mut Context<Self>) {
        let mb = settings::get(cx).cache_size_mb;
        if self.cache_limit_sent == Some(mb) {
            return;
        }
        if let Some(live) = &self.live {
            live.send(Command::SetCacheLimit {
                bytes: i64::from(mb) * 1024 * 1024,
            });
            self.cache_limit_sent = Some(mb);
        }
    }

    /// Runs `f` with this window, for what Settings' pages do from their
    /// own window: switching server, focusing the composer.
    pub(super) fn in_main_window(
        &self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let handle = self.window_handle;
        let view = cx.entity();
        cx.defer(move |cx| {
            handle
                .update(cx, |_, window, cx| {
                    view.update(cx, |this, cx| f(this, window, cx))
                })
                .ok();
        });
    }

    /// Sign out returns to the sign-in card at once; sync ends the session
    /// on the server and then stops, and the account's cache is deleted
    /// (#160). Offline, the server is told nothing but the cache still goes.
    fn sign_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.login.is_some() {
            return;
        }
        self.recent_notified.clear();
        self.unanswered.clear();
        self.mention_timer = None;
        self.forget_server_about(cx);
        let account = settings::get(cx).account.clone();
        if let Some(account) = &account
            && !preview::enabled()
            && !crate::offline()
        {
            self.forget = Some((live::database_path(account), live::media_dir(account)));
        }
        if crate::demo() {
            crate::set_demo(false);
            self.leave_demo(cx);
        }
        if let Some(account) = &account {
            self.leave_calls_of(&account.data_key(), cx);
        }
        match &self.live {
            Some(live) => live.send(Command::SignOut),
            None => {
                self._live_task = None;
                self.forget_signed_out(cx);
            }
        }
        if let Some(account) = &account {
            secrets::forget(account);
        }
        // Signing out forgets the server along with its cache (#206).
        settings::change(cx, |s| {
            if let Some(account) = &account {
                s.remove_server(&account.data_key());
            }
            s.account = None;
            // The account's Mattermost theme goes with it (#214).
            s.mattermost_theme = None;
        });
        // Other servers stay signed in: the next one opens.
        if self.open_next_server(window, cx) {
            window.focus(&self.focus, cx);
            return cx.notify();
        }
        // Signed out of the last server: nothing is left to set.
        self.close_settings(window, cx);
        self.show_sign_in(LoginModel::default(), window, cx);
        self.start_at_site_server(window, cx);
    }

    /// Empties the window and shows the sign-in card in its place.
    fn show_sign_in(
        &mut self,
        model: LoginModel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<LoginView> {
        self.selected_channel = None;
        self.sidebar.update(cx, |sidebar, cx| {
            sidebar.set_model(SidebarModel::loading(), cx)
        });
        let view = cx.new(|cx| LoginView::new(model, window, cx));
        cx.subscribe_in(&view, window, Self::on_login_event)
            .detach();
        self.login = Some(view.clone());
        self.right_pane_open = false;
        cx.notify();
        view
    }

    /// Takes the sign-in card straight to the server this web copy is for,
    /// when its host named one (`site`), so nobody types its address.
    fn start_at_site_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !preview::enabled()
            && let (Some(view), Some(server)) = (&self.login, crate::site::server())
        {
            view.update(cx, |view, cx| view.check_server(server, window, cx));
        }
    }

    /// Deletes the signed-out account's cache. Sync may still be closing
    /// the database, so a failed delete is tried again for a few seconds.
    fn forget_signed_out(&mut self, cx: &mut Context<Self>) {
        if let Some((database, media)) = self.forget.take() {
            servers::forget_files(database, media, cx);
        }
    }

    /// The server refused the saved session: forget it and ask the user to
    /// sign in to that server again, saying why.
    fn session_expired(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let account = settings::get(cx).account.clone();
        if let Some(account) = &account {
            secrets::delete(account);
        }
        self.sign_in_again(window, cx);
    }

    /// Asks to sign in to the shown server again, in the window's place.
    fn sign_in_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let account = settings::get(cx).account.clone();
        self.live = None;
        self.forget_server_about(cx);
        cx.set_global(MuteExpiries::default());
        cx.set_global(DndAllowed::default());
        self.paused = Tally::default();
        cx.set_global(Vips::default());
        cx.set_global(SavedReplies::default());
        cx.set_global(OnlineWatch::default());
        cx.set_global(HiddenUsers::default());
        cx.set_global(UserNotes::default());
        cx.set_global(SavedDone::default());
        thread_snooze::clear(cx);
        cx.set_global(FindMessages::default());
        cx.set_global(crate::profile::OpenLink::default());
        self.mute_timer = None;
        // Another account's messages are not this one's to wait on.
        cx.set_global(Nudges::default());
        self.nudge_timer = None;
        self.terms = None;
        self.mfa_setup = false;
        self._live_task = None;
        // Out of sight, the user would miss the sign-in screen and every
        // notification after it, so the official client tells them.
        if !window.is_window_active() {
            self.notifier.show(&Notification {
                title: t!("session-expired-title").to_string(),
                body: t!("session-expired-body").to_string(),
                ..Notification::default()
            });
        }
        let model = LoginModel {
            error: account
                .is_none()
                .then(|| "Your session expired. Sign in again.".into()),
            notice: account
                .as_ref()
                .map(|account| t!("login-signed-out", server = account.label().to_owned())),
            ..LoginModel::default()
        };
        let view = self.show_sign_in(model, window, cx);
        // The server is known, so the card goes on to its sign-in.
        if let Some(account) = &account {
            view.update(cx, |view, cx| {
                view.check_server(&account.server, window, cx)
            });
        }
    }

    /// Who is typing in the open thread, wherever it shows.
    fn set_thread_typing(&mut self, names: &[SharedString], cx: &mut Context<Self>) {
        for pane in self.thread_panes(cx).map(Entity::clone) {
            pane.update(cx, |pane, cx| pane.set_typing(names.to_vec(), cx));
        }
    }

    /// Replaces the connection state; sync calls this as it goes.
    pub fn set_connection(&mut self, state: ConnectionState, cx: &mut Context<Self>) {
        if self.connection != state {
            if state != ConnectionState::Online {
                self.connection_lost_ms = channel::now_ms();
            }
            self.connection = state;
            let away = self.connection != ConnectionState::Online;
            let offline = self.connection.is_offline();
            self.channel.update(cx, |view, cx| {
                view.set_away(away, cx);
                view.set_offline(offline);
            });
            for pane in self.thread_panes(cx).map(Entity::clone) {
                pane.update(cx, |pane, cx| {
                    pane.set_away(away, cx);
                    pane.set_offline(offline, cx);
                });
            }
            self.update_banner(cx);
            cx.notify();
        }
    }

    /// Opens, updates or closes the connection banner for `connection`. A
    /// connection lost for less than its grace never opens it, so the
    /// routine reconnects after a network change (back within a second or
    /// so) don't slide it down and straight back up. Once open, it follows
    /// the state at once and stays at least `BANNER_SHOWN_AT_LEAST`.
    fn update_banner(&mut self, cx: &mut Context<Self>) {
        self.update_banner_state(cx);
        self.mark_presence_stale(cx);
    }

    /// While the banner says the connection is gone, presence on screen
    /// is as old as the connection: others' fades and the user's own
    /// reads Offline (#2158).
    fn mark_presence_stale(&mut self, cx: &mut Context<Self>) {
        let stale = !matches!(self.banner, ConnectionState::Online | ConnectionState::Demo);
        if style::PresenceStale::read(cx) != stale {
            cx.set_global(style::PresenceStale(stale));
            self.account.update(cx, |_, cx| cx.notify());
            cx.refresh_windows();
        }
    }

    fn update_banner_state(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        match (&self.connection, &self.banner) {
            (ConnectionState::Online, ConnectionState::Online) => {
                self.lost_at = None;
                self.banner_timer = None;
            }
            (ConnectionState::Online, _) => {
                self.lost_at = None;
                let open_for = self.banner_at.map(|at| now.saturating_duration_since(at));
                match open_for {
                    Some(open_for) if open_for < BANNER_SHOWN_AT_LEAST => {
                        self.banner_later(BANNER_SHOWN_AT_LEAST - open_for, cx);
                    }
                    _ => {
                        self.banner = ConnectionState::Online;
                        self.banner_at = None;
                        self.banner_timer = None;
                        cx.notify();
                    }
                }
            }
            (state, ConnectionState::Online) => {
                let lost = *self.lost_at.get_or_insert(now);
                let waited = now.saturating_duration_since(lost);
                let grace = banner_grace(state);
                if waited >= grace {
                    self.open_banner(now, cx);
                } else {
                    self.banner_later(grace - waited, cx);
                }
            }
            (state, shown) => {
                if state != shown {
                    self.banner = state.clone();
                    self.banner_last = state.clone();
                    cx.notify();
                }
                self.banner_timer = None;
            }
        }
    }

    /// The demo's state, and its strip with Connect your server (the way out
    /// of the demo), which has no grace and opens at once.
    fn show_demo_banner(&mut self, cx: &mut Context<Self>) {
        self.connection = ConnectionState::Demo;
        self.update_banner(cx);
    }

    /// Back from the demo's state, closing its strip.
    fn leave_demo(&mut self, cx: &mut Context<Self>) {
        self.connection = ConnectionState::Online;
        self.update_banner(cx);
    }

    fn open_banner(&mut self, now: Instant, cx: &mut Context<Self>) {
        self.banner = self.connection.clone();
        self.banner_last = self.connection.clone();
        self.banner_at = Some(now);
        self.banner_timer = None;
        self.mark_presence_stale(cx);
        cx.notify();
    }

    /// Looks at the banner again after `after`, on the app's clock.
    fn banner_later(&mut self, after: Duration, cx: &mut Context<Self>) {
        self.banner_timer = Some(cx.after(after, move |this, cx| this.update_banner(cx)));
    }

    /// The offline banner's Retry now: the socket redials at once and the
    /// banner shows the attempt (#162).
    fn retry_connection(&mut self, cx: &mut Context<Self>) {
        self.send(Command::Reconnect);
        self.set_connection(ConnectionState::Reconnecting { attempt: 1 }, cx);
        // Asked for, so the attempt shows at once, grace or not.
        if self.banner == ConnectionState::Online && self.connection != ConnectionState::Online {
            let now = cx.background_executor().now();
            self.open_banner(now, cx);
        }
    }

    /// Starts or stops screen sharing mode (#1686): notification text,
    /// private notes and the names the user gave rows stay hidden until
    /// it stops, without touching their settings.
    pub(super) fn toggle_screen_sharing(&mut self, cx: &mut Context<Self>) {
        let on = !user_notes::sharing(cx);
        user_notes::set_sharing(on, cx);
        // Starts holding notifications, or sums up what it held (#1813).
        self.look_paused(cx);
        cx.notify();
    }

    /// Whether screen sharing mode is holding notifications (#1813).
    pub(super) fn sharing_holds(&self, cx: &App) -> bool {
        user_notes::sharing(cx) && settings::get(cx).sharing_quiet
    }

    /// The strip that says screen sharing mode is on, with Stop (#1686).
    fn sharing_banner(
        &self,
        inset: &mut Pixels,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        if !user_notes::sharing(cx) {
            return None;
        }
        let theme = UiTheme::read(cx).clone();
        Some(
            div()
                .id("sharing-banner")
                .flex_shrink_0()
                .h(theme.space(8.))
                .pr(scaled(&theme, metrics::GUTTER))
                .pl(std::mem::take(inset).max(scaled(&theme, metrics::GUTTER)))
                .centered()
                .gap(theme.space(2.))
                .bg(theme.colors.muted)
                .border_b(style::hairline())
                .border_color(theme.colors.border)
                .text(style::UI, theme.colors.foreground, &theme)
                .child(muted_icon(
                    LucideIcon::ScreenShare,
                    metrics::ICON_SMALL,
                    &theme,
                ))
                .child(one_line({
                    let direct = settings::get(cx).sharing_hides_direct;
                    match (self.sharing_holds(cx), direct) {
                        (true, true) => t!("sharing-banner-held-direct"),
                        (true, false) => t!("sharing-banner-held"),
                        (false, true) => t!("sharing-banner-direct"),
                        (false, false) => t!("sharing-banner"),
                    }
                }))
                .child(
                    Button::new("sharing-banner.stop")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .aria_label(t!("sharing-stop"))
                        .child(t!("sharing-stop"))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_screen_sharing(cx))),
                ),
        )
    }

    /// The admin's announcement across the top of the window, in the
    /// server's colors, as the web app shows it. Closing it, where the
    /// server allows that, lasts until the text changes.
    fn announcement_banner(
        &self,
        inset: &mut Pixels,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let announcement = self.announcement.as_ref()?;
        if announcement.dismissible
            && self.announcement_closed.as_deref() == Some(announcement.text.as_str())
        {
            return None;
        }
        let theme = UiTheme::read(cx).clone();
        let color =
            |css: &str, fallback| crate::mattermost_theme::parse_color(css).unwrap_or(fallback);
        let background = color(&announcement.color, theme.colors.muted);
        let foreground = color(&announcement.text_color, theme.colors.foreground);
        let (plain, links) = announcement_text(&announcement.text);
        let underline = gpui_kit::HighlightStyle {
            underline: Some(gpui_kit::UnderlineStyle {
                thickness: px(1.),
                color: Some(foreground.into()),
                wavy: false,
            }),
            ..Default::default()
        };
        let ranges: Vec<_> = links.iter().map(|(range, _)| range.clone()).collect();
        let urls: Vec<SharedString> = links.into_iter().map(|(_, url)| url.into()).collect();
        let view = cx.weak_entity();
        let body = gpui_kit::InteractiveText::new(
            "announcement.body",
            gpui_kit::StyledText::new(plain)
                .with_highlights(ranges.iter().map(|range| (range.clone(), underline))),
        )
        .on_click(ranges, move |index, window, cx| {
            let Some(url) = urls.get(index).cloned() else {
                return;
            };
            view.update(cx, |this, cx| this.open_link(url, window, cx))
                .ok();
        });
        let text = announcement.text.clone();
        Some(
            row(&theme, 2.)
                .id("announcement")
                .flex_shrink_0()
                .min_h(theme.space(8.))
                .pr(scaled(&theme, metrics::GUTTER))
                .pl(std::mem::take(inset).max(scaled(&theme, metrics::GUTTER)))
                .bg(background)
                .text_color(foreground)
                .type_style(style::UI, &theme)
                .child(glyph(
                    LucideIcon::Megaphone,
                    metrics::ICON_SMALL,
                    foreground,
                    &theme,
                ))
                .child(
                    div()
                        .fill_w()
                        .flex()
                        .justify_center()
                        .max_h(theme.space(16.))
                        .overflow_hidden()
                        .child(body),
                )
                .when(announcement.dismissible, |bar| {
                    bar.child(
                        ghost_icon("announcement.close", "Close announcement")
                            .child(glyph(
                                LucideIcon::X,
                                metrics::ICON_SMALL,
                                foreground,
                                &theme,
                            ))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.announcement_closed = Some(text.clone());
                                cx.notify();
                            })),
                    )
                }),
        )
    }

    /// A 32px strip under the title bar: `muted` while reconnecting with a
    /// spinner, `destructive`-tinted once offline with a Retry button.
    fn connection_banner(
        &self,
        inset: &mut Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let theme = UiTheme::read(cx).clone();
        // The strip slides open and closed (DESIGN.md §1 motion); its row keeps
        // its full height inside and is clipped, so the text never squashes.
        let full = f32::from(theme.space(8.));
        // A message the server refused keeps it open while online.
        let shown = self.banner != ConnectionState::Online || self.failed_sends() > 0;
        let height = transition_value(
            "banner.height",
            if shown { full } else { 0. },
            theme.motion.normal,
            window,
            cx,
        );
        if height <= 0. {
            return None;
        }
        let state = if shown {
            &self.banner
        } else {
            &self.banner_last
        };
        let (text, offline) = banner_text(state).unzip();
        let offline = offline.unwrap_or(false);
        let small =
            |icon, color| glyph(icon, metrics::ICON_SMALL, color, &theme).into_any_element();
        let icon: AnyElement = if offline {
            small(LucideIcon::WifiOff, theme.colors.destructive)
        } else if matches!(state, ConnectionState::Online) {
            small(LucideIcon::CircleAlert, theme.colors.destructive)
        } else if matches!(state, ConnectionState::Demo) {
            small(LucideIcon::Sparkles, theme.colors.link())
        } else {
            crate::ui::spinner::Spinner::new("banner.spinner")
                .color(theme.colors.muted_foreground)
                .into_any_element()
        };
        let foreground = if offline {
            theme.colors.destructive
        } else {
            theme.colors.foreground
        };
        let row = div()
            .flex_shrink_0()
            .h(theme.space(8.))
            .pr(scaled(&theme, metrics::GUTTER))
            .pl((*inset).max(scaled(&theme, metrics::GUTTER)))
            .centered()
            .gap(theme.space(2.))
            .bg(if offline {
                theme.colors.destructive.opacity(0.08)
            } else {
                theme.colors.muted
            })
            .border_b(style::hairline())
            .border_color(theme.colors.border)
            .text(style::UI, foreground, &theme)
            .child(div().flex_shrink_0().flex().child(icon))
            // In a narrow window the words give way, so the button after
            // them stays on screen.
            .children(text.map(one_line))
            // What is waiting goes when the connection is back (#195); the
            // count opens the list and never gives way to the words.
            .children(self.outbox_link(cx))
            .when(matches!(state, ConnectionState::Demo), |row| {
                row.child(
                    Button::new("banner.connect")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Xs)
                        .flex_shrink_0()
                        .aria_label("Connect your server")
                        .on_click(cx.listener(|this, _, window, cx| {
                            if !crate::open_app_from_demo() {
                                this.sign_out(window, cx);
                            }
                        }))
                        .child("Connect your server"),
                )
            })
            .when(matches!(state, ConnectionState::NeedsSecret), |row| {
                row.child(
                    Button::new("banner.secret")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Xs)
                        .flex_shrink_0()
                        .text_color(theme.colors.destructive)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.secret_dialog.open(window, cx);
                        }))
                        .label(t!("offline-enter-secret")),
                )
            })
            .when(
                offline && !matches!(state, ConnectionState::NeedsSecret),
                |row| {
                    row.child(
                        Button::new("banner.retry")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Xs)
                            .flex_shrink_0()
                            .aria_label("Retry now")
                            .text_color(theme.colors.destructive)
                            .on_click(cx.listener(|this, _, _, cx| this.retry_connection(cx)))
                            .child("Retry now"),
                    )
                },
            );
        // While the strip animates, keep the toggle clear until the
        // bottom of the traffic lights is above the navigation row.
        if height >= (metrics::TITLE_BAR_HEIGHT + 16.) / 2. {
            *inset = px(0.);
        }
        Some(
            v_flex()
                .flex_shrink_0()
                .w_full()
                .h(px(height))
                .debug_selector(|| "connection-banner".into())
                .overflow_hidden()
                .justify_end()
                .child(row),
        )
    }

    /// Escape in the channel (#147): closes the right pane when one is
    /// open, else views the open channel on the server and clears its
    /// unread mark.
    /// Returns whether it read the channel.
    fn mark_channel_read(&mut self, cx: &mut Context<Self>) -> bool {
        if self.right_pane_open {
            self.right_pane_open = false;
            cx.notify();
            return false;
        }
        if self.threads_open || self.drafts_open {
            return false;
        }
        self.mark_open_channel_read(cx)
    }

    fn mark_open_channel_read(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.shown_channel(cx) else {
            return false;
        };
        let undo = self.undo_read_point(&id, cx);
        // A channel kept unread (#1852) is read now, and what comes next
        // stays unread again.
        let keep = settings::get(cx).keeps_unread(&id);
        self.kept_unread = keep.then(|| id.clone());
        if self.reading_down.take().is_some() {
            self.channel
                .update(cx, |view, cx| view.wait_for_newest(false, cx));
        }
        self.mark_pane_read(&id, cx);
        self.offer_undo_read(id, undo, cx);
        true
    }

    /// When the user last viewed the channel, while it is unread, for an
    /// Undo of marking it read (#1539).
    fn undo_read_point(&self, id: &SharedString, _cx: &App) -> Option<i64> {
        self.live.as_ref()?.unread_since(id)
    }

    /// Undo for an edit in the preview, which has no server copy: the
    /// fixture is the text before.
    fn offer_preview_edit_undo(&mut self, post: &SharedString, cx: &mut Context<Self>) {
        let Some(before) = self
            .shown_channel(cx)
            .as_deref()
            .and_then(preview::channel)
            .and_then(|model| model.posts.into_iter().find(|shown| shown.id == *post))
        else {
            return;
        };
        let channel = self.channel.downgrade();
        edit_undo::offer(
            post.clone(),
            move |cx| {
                channel
                    .update(cx, |view, cx| view.update_post(before, cx))
                    .ok();
            },
            cx,
        );
    }

    /// "Marked Town Square as read" with Undo, which marks it unread from
    /// the first message after the user last viewed it; the server counts
    /// unreads and mentions again from there.
    fn offer_undo_read(&mut self, id: SharedString, since: Option<i64>, cx: &mut Context<Self>) {
        let Some(since) = since else {
            return;
        };
        if self.connection.is_offline() {
            return;
        }
        let name = self.channel_name(&id, cx);
        self.offer(
            "undo-read",
            t!("undo-read-done", name = name.to_string()),
            t!("undo-read-undo"),
            6,
            cx,
            move |this, _, cx| this.mark_channel_unread(id.clone(), since, cx),
        );
    }

    /// "Removed from saved · Undo" and "Unpinned · Undo" (#1572), when the
    /// row leaves the list it was taken out of. A saved message's note, date
    /// and done mark go with it, so Undo keeps them to put back.
    fn offer_undo_listing(&mut self, post: SharedString, listing: Listing, cx: &mut Context<Self>) {
        let kept = (listing == Listing::Saved).then(|| {
            let keys = [user_notes::saved_key(&post), user_notes::due_key(&post)];
            let notes: Vec<_> = keys
                .into_iter()
                .filter_map(|key| {
                    let note = user_notes::stored(&key, cx)?;
                    Some((key, note))
                })
                .collect();
            (notes, saved_done::done(&post, cx))
        });
        let removed = match listing {
            Listing::Saved => t!("pane-unsaved"),
            Listing::Pinned => t!("pane-unpinned"),
        };
        self.offer(
            "undo-listing",
            removed,
            t!("pane-undo"),
            6,
            cx,
            move |this, _, cx| {
                let Some(live) = this.live.as_mut() else {
                    return;
                };
                match listing {
                    Listing::Saved => {
                        live.set_saved(&post, true);
                        if let Some((notes, done)) = kept.clone() {
                            this.resaving = Some(Resaving {
                                post: post.to_string(),
                                notes,
                                done,
                            });
                            // A save the server refused leaves nothing to
                            // wait for.
                            let post = post.clone();
                            cx.after(Duration::from_secs(30), move |this, _| {
                                this.resaving.take_if(|again| again.post == *post);
                            })
                            .detach();
                        }
                    }
                    Listing::Pinned => live.set_pinned(&post, true),
                }
            },
        );
    }

    /// "Unfollowed thread · Undo" (#1571): the row leaves the Threads view,
    /// the only place that listed it, so Undo follows it again.
    fn offer_undo_unfollow(&mut self, roots: Vec<SharedString>, cx: &mut Context<Self>) {
        let count = roots.len();
        self.offer(
            "undo-unfollow",
            t!("threads-unfollowed", count = count),
            t!("threads-unfollowed-undo"),
            6,
            cx,
            move |this, _, cx| {
                if let Some(live) = &this.live {
                    for root in &roots {
                        live.follow_thread(root, true);
                    }
                }
                // Brought back by hand: never let go by itself again (#1899).
                settings::change(cx, |settings| settings.keep_followed(&roots));
                this.threads.update(cx, |threads, cx| {
                    for root in &roots {
                        threads.restore(root, cx);
                    }
                });
            },
        );
    }

    /// Shift+Esc (#147): asks first, as the official client does, unless the
    /// user said not to.
    fn ask_mark_all_read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !settings::get(cx).ask_mark_all_read {
            self.mark_all_read(cx);
            return;
        }
        self.mark_all_quiet = false;
        self.mark_all_dialog.open(window, cx);
        cx.notify();
    }

    /// "Mark read except mentions" (#1704): reads the team's unread
    /// channels where no one mentioned the user, keeping mentions and
    /// direct messages, with one Undo for them all.
    fn mark_read_except_mentions(&mut self, cx: &mut Context<Self>) {
        if self.refused_offline("mark read", cx) {
            return;
        }
        let ids = self.sidebar.read(cx).unread_without_mentions();
        if ids.is_empty() {
            return;
        }
        let points: Vec<(SharedString, i64)> = ids
            .iter()
            .filter_map(|id| Some((id.clone(), self.undo_read_point(id, cx)?)))
            .collect();
        self.view_channels(&ids);
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.mark_many_read(&ids, cx));
        let points = RefCell::new(points);
        self.offer(
            "undo-read-except",
            t!("read-except-done", count = ids.len()),
            t!("undo-read-undo"),
            10,
            cx,
            move |this, _, cx| {
                for (id, since) in points.take() {
                    this.mark_channel_unread(id, since, cx);
                }
            },
        );
    }

    /// Reads every channel, direct message and followed thread of the team.
    fn mark_all_read(&mut self, cx: &mut Context<Self>) {
        let unread = self.sidebar.read(cx).model().unread_ids();
        self.view_channels(&unread);
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.mark_all_read(cx));
        if let Some(live) = &self.live {
            live.read_all_threads();
        }
    }

    /// Shows Welcome to Matty the first time a server's channels are on
    /// screen on this computer: not over sign-in, terms or MFA setup, which
    /// would spend it on a page that shows none of what it describes. A
    /// crash prompt waiting on the same launch goes first, and the welcome
    /// waits for the next one.
    fn greet_once(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let seen = settings::get(cx).welcome_seen;
        let gated = self.login.is_some() || self.mfa_setup || self.terms.is_some();
        if !crate::welcome::due(seen) || gated || self.crash_prompt.read(cx).is_pending() {
            return;
        }
        settings::change(cx, |settings| settings.welcome_seen = true);
        let welcome = self.welcome.downgrade();
        window.on_next_frame(move |window, cx| {
            welcome
                .update(cx, |welcome, cx| welcome.open(window, cx))
                .ok();
        });
    }

    fn mark_all_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shortcut = actions::shortcut_for("Mark all read").unwrap_or_default();
        Confirm {
            id: "mark-all-read".into(),
            host: Some("mark-all-read.dialog".into()),
            title: t!("mark-all-read-title"),
            detail: t!("mark-all-read-detail", shortcut = shortcut.to_string()),
            cancel: t!("prefs-cancel"),
            action: t!("mark-all-read-confirm"),
            body: Some(
                Field::from_control(
                    "mark-all-read.quiet",
                    Checkbox::new("mark-all-read.quiet.box")
                        .checked(self.mark_all_quiet)
                        .on_change(cx.listener(|this, &next, _, cx| {
                            this.mark_all_quiet = next;
                            cx.notify();
                        })),
                )
                .label(t!("mark-all-read-quiet"))
                .into_any_element(),
            ),
            ..Default::default()
        }
        .ask(&self.mark_all_dialog, window, cx, move |this, _, cx| {
            if this.mark_all_quiet {
                settings::change(cx, |settings| settings.ask_mark_all_read = false);
            }
            this.mark_all_read(cx);
        })
    }

    fn close_read_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        Confirm {
            id: "close-read".into(),
            host: Some("close-read.dialog".into()),
            title: t!("close-read-title", count = self.closing_read.len()),
            detail: t!("close-read-detail"),
            cancel: t!("prefs-cancel"),
            action: t!("close-read-confirm"),
            ..Default::default()
        }
        .ask(&self.close_read_dialog, window, cx, move |this, _, cx| {
            this.close_read(cx);
        })
    }

    /// Closes the read conversations the dialog named, in one change to
    /// the sidebar.
    fn close_read(&mut self, cx: &mut Context<Self>) {
        let mut ids = std::mem::take(&mut self.closing_read);
        // What changed while the dialog was up wins: a row that turned
        // unread or got a draft stays, and so does one on screen.
        let split = self
            .split
            .pane
            .as_ref()
            .map(|pane| pane.read(cx).channel_id().clone());
        {
            let model = self.sidebar.read(cx).model();
            ids.retain(|id| {
                let quiet = model
                    .row(id)
                    .is_some_and(|row| !row.unread && row.mentions == 0);
                quiet
                    && !model.drafted.contains(id)
                    && self.selected_channel.as_ref() != Some(id)
                    && split.as_ref() != Some(id)
            });
        }
        if ids.is_empty() {
            return;
        }
        if let Some(live) = &self.live {
            for id in &ids {
                live.send(Command::CloseDirect {
                    channel_id: id.to_string(),
                });
            }
        }
        let mut model = self.sidebar.read(cx).model().clone();
        let closed: Vec<ChannelRow> = model
            .rows()
            .filter(|row| ids.contains(&row.id))
            .cloned()
            .collect();
        self.remember_closed(&closed);
        for id in &ids {
            model.remove(id);
            self.forget_visits(id);
        }
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.set_model(model, cx));
        cx.notify();
    }

    fn go_online(&mut self, cx: &mut Context<Self>) {
        self.account.update(cx, |view, cx| {
            view.set_presence(crate::sidebar::Presence::Online, None, cx)
        });
    }

    /// Saves "Don't ask me again" as the official client does: always
    /// go back to online, or always keep the status.
    fn save_auto_reset(&self, always: bool) {
        let Some(live) = &self.live else {
            return;
        };
        live.send(Command::SetPreferences {
            preferences: vec![Preference {
                category: "auto_reset_manual_status".into(),
                name: live.my_id().into(),
                value: if always { "true" } else { "false" }.into(),
                ..Default::default()
            }],
        });
    }

    /// The official client's "Your status is set to Away" prompt at
    /// sign-in, for a status the user set themselves.
    fn reset_status_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let main = cx.entity().downgrade();
        let from = account::presence_label(self.reset_from);
        let online = account::presence_label(crate::sidebar::Presence::Online);
        let keep = main.clone();
        Confirm {
            id: "reset-status".into(),
            host: Some("reset-status.dialog".into()),
            title: t!("reset-status-title", status = from.to_string()),
            detail: t!("reset-status-detail", status = online.to_string()),
            cancel: t!("reset-status-keep", status = from.to_string()),
            action: t!("reset-status-confirm", status = online.to_string()),
            body: Some(
                Field::from_control(
                    "reset-status.quiet",
                    Checkbox::new("reset-status.quiet.box")
                        .checked(self.reset_quiet)
                        .on_change(cx.listener(|this, &next, _, cx| {
                            this.reset_quiet = next;
                            cx.notify();
                        })),
                )
                .label(t!("reset-status-quiet"))
                .into_any_element(),
            ),
            ..Default::default()
        }
        .ask(&self.reset_dialog, window, cx, move |this, _, cx| {
            if this.reset_quiet {
                this.save_auto_reset(true);
            }
            this.go_online(cx);
        })
        .on_cancel(move |_, _, cx| {
            keep.update(cx, |this, _| {
                if this.reset_quiet {
                    this.save_auto_reset(false);
                }
            })
            .ok();
            true
        })
    }

    /// What decides whether the user sees the open channel `id`.
    fn seen(&self, id: &SharedString, window: &Window, cx: &App) -> Seen {
        Seen {
            // In split view, only while the main pane has focus (#222).
            focused: window.is_window_active() && self.split.main_focused(),
            channel_shown: !self.threads_open && !self.drafts_open && !self.right_pane_expanded(),
            covered: self.transcript_covered(cx),
            at_newest: self.channel.read(cx).at_newest(cx),
            unread: self.sidebar.read(cx).is_unread(id),
            kept_unread: self.kept_unread.as_ref() == Some(id),
        }
    }

    /// A drawer or a dialog that blocks the window sits over the
    /// transcripts, so a post arriving now isn't read yet (#2164).
    fn transcript_covered(&self, cx: &App) -> bool {
        self.right_drawer_shown || self.sidebar_drawer_shown || self.dialog_open(cx)
    }

    /// A dialog blocks the window.
    fn dialog_open(&self, cx: &App) -> bool {
        self.settings_host.dialog.is_open()
            || self.interactive_dialog.read(cx).is_open()
            || self.recent_dialog.is_some()
            || self.any_dialog_open(cx)
            || self.channel.read(cx).any_dialog_open(cx)
            || self.right_pane.read(cx).any_dialog_open(cx)
    }

    /// The thread the user sees now, in Threads or in the right pane: the
    /// window has focus and nothing covers the thread. Its new replies are
    /// read as they come; any other thread's wait, as a channel's messages
    /// do. One marked unread from inside stays unread while it is open
    /// (#1869).
    fn seen_thread(&self, window: &Window, cx: &App) -> Option<SharedString> {
        if !window.is_window_active() || self.sidebar_drawer_shown || self.dialog_open(cx) {
            return None;
        }
        if self.threads_open {
            let threads = self.threads.read(cx);
            return threads
                .reading()
                .filter(|_| !threads.detail().read(cx).any_dialog_open(cx))
                .cloned();
        }
        if !self.right_pane_open || self.drafts_open {
            return None;
        }
        match self.right_pane.read(cx).content() {
            Some(RightPaneContent::Thread(thread)) => Some(thread.root.id.clone()),
            _ => None,
        }
        .filter(|root| self.thread_left_unread.as_ref() != Some(root))
    }

    /// Reads the new replies of the thread the user sees, when it came
    /// into view with some.
    fn see_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let seen = self.seen_thread(window, cx);
        self.thread_seen.clone_from(&seen);
        if let (Some(root), Some(live)) = (seen, &mut self.live) {
            let update = live.see_thread(&root);
            self.apply_update(update, window, cx);
        }
    }

    /// Views the open channel when it shows unread posts the user can see:
    /// the window has focus, nothing covers the channel, and the list is at
    /// its newest post. Otherwise the unread mark and the pill stay.
    fn view_if_seen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.see_thread(window, cx);
        let Some(id) = self.selected_channel.clone() else {
            return;
        };
        let seen = self.seen(&id, window, cx);
        if seen.views() {
            if self.reading_down.as_ref() == Some(&id) {
                self.reading_down = None;
                self.channel
                    .update(cx, |view, cx| view.wait_for_newest(false, cx));
            }
            self.mark_pane_read(&id, cx);
        }
        self.view_split_if_seen(window, cx);
    }

    /// Tells the server the user viewed `ids`, one request each.
    fn view_channels(&mut self, ids: &[SharedString]) {
        for id in ids {
            self.paused.read(id);
            self.away.read(id);
        }
        let Some(live) = &self.live else {
            return;
        };
        for id in ids {
            live.send(Command::ViewChannel {
                channel_id: id.to_string(),
                prev_channel_id: String::new(),
            });
        }
    }

    /// What the windows show, for the notification rules: the focused
    /// window's channel and thread, a split's, and a focused pop-out's
    /// own (#222).
    fn on_screen(&self, window: &Window, cx: &mut Context<Self>) -> AppState {
        let visible_thread = self
            .right_pane_open
            .then(|| match self.right_pane.read(cx).content() {
                Some(RightPaneContent::Thread(thread)) => Some(thread.root.id.to_string()),
                _ => None,
            })
            .flatten();
        let app = AppState {
            dnd: self.holding_notifications(cx),
            dnd_allowed: DndAllowed::people(cx),
            urgent_words: settings::get(cx).urgent_words.clone(),
            focused: window.is_window_active(),
            visible_channel: (!self.threads_open && !self.drafts_open)
                .then(|| self.shown_channel(cx).map(|id| id.to_string()))
                .flatten(),
            visible_thread,
            show_preview: shows_text(cx),
            quiet_bots: settings::get(cx).quiet_bots,
            keywords_ignored: settings::get(cx).keywords_ignored.clone(),
            channel_keywords: settings::get(cx).channel_keywords.clone(),
            ..AppState::default()
        };
        let app = sounds::with_local_sounds(app, cx);
        let app = self.split_seen(app, cx);
        popout::seen_by_focused(app, cx)
    }

    /// Shows a notification for a post that just arrived, unless the
    /// policy says the user already sees it or does not want it.
    fn notify(&mut self, arrival: &Arrival, window: &mut Window, cx: &mut Context<Self>) {
        // Someone answered: stop waiting for a reply (#1525), before any
        // reason not to notify, since a muted reply is still a reply.
        self.answer_nudges(arrival, cx);
        // A hidden person doesn't notify (#1490).
        if hidden_users::hidden(&arrival.event.author_id, cx)
            || hidden_users::muted(&arrival.event.message, cx)
        {
            why_notified::record(&arrival.event.post_id, Reason::Hidden, cx);
            return;
        }
        self.answer_while_dnd(arrival, cx);
        let app = self.on_screen(window, cx);
        // The next message in a channel the user waits on (#1768)
        // notifies whatever the channel's settings, then the wait ends;
        // their own messages and system notes don't count.
        let next = !arrival.event.system
            && arrival.event.author_id != arrival.me
            && channel::watching_next(&arrival.event.channel_id, cx);
        if next {
            let mut watched = cx
                .try_global::<NextMessage>()
                .map(|next| next.0.clone())
                .unwrap_or_default();
            watched.retain(|id| id.as_ref() != arrival.event.channel_id);
            cx.set_global(NextMessage(watched));
            if self
                .selected_channel
                .as_ref()
                .is_some_and(|id| id.as_ref() == arrival.event.channel_id)
            {
                self.channel
                    .update(cx, |channel, cx| channel.rebuild_header_menu(cx));
            }
        }
        // A header change in a channel the user watches (#2032) notifies
        // like a waited-on message, though it's a system note.
        let header = arrival.header_change
            && arrival.event.author_id != arrival.me
            && crate::settings::get(cx).watches_header(&arrival.event.channel_id);
        // Someone joining a channel the user watches for that (#2036).
        let joined = arrival.joined
            && arrival.event.author_id != arrival.me
            && crate::settings::get(cx).watches_joins(&arrival.event.channel_id);
        let next = next || header || joined;
        // Every message from a VIP notifies, unless the channel is muted
        // (#1496).
        let vip_arrival;
        let vip = Vips::has(&arrival.event.author_id, cx);
        let arrival = if vip || next {
            vip_arrival = arrival.raised(next, header || joined);
            &vip_arrival
        } else {
            arrival
        };
        let server = self.shown_server(cx);
        if let Some(held) = paused_summary::held(arrival, &app, &server) {
            self.paused.hold(held);
        }
        // What decided, for the post's "Why did this notify me?" (#1875):
        // with the levels raised for a VIP or a waited-on channel, the
        // raise is the reason.
        let post_id = arrival.event.post_id.clone();
        let reason = match arrival.why(app.clone()) {
            Why::AllActivity | Why::FollowedThread if joined => Reason::Joined,
            Why::AllActivity | Why::FollowedThread if header => Reason::HeaderChange,
            Why::AllActivity | Why::FollowedThread if next => Reason::NextMessage,
            Why::AllActivity | Why::FollowedThread if vip => Reason::Vip,
            why => Reason::Rules(why),
        };
        let quieted = |reason, cx: &mut Context<Self>| {
            why_notified::record(&post_id, reason, cx);
        };
        quieted(reason, cx);
        if let Some(mut notification) = arrival.decide(app) {
            let held = self.quieted_here(arrival, &notification, vip, next, cx);
            if self.long_idle && !matches!(held, Some(Reason::MutedTeam | Reason::NotifyOnly)) {
                self.away
                    .hold(paused_summary::shown(arrival, &notification, &server));
            }
            if let Some(reason) = held {
                quieted(reason, cx);
                if reason != Reason::MutedTeam {
                    self.remember_notification(&notification);
                }
                return;
            }
            // Nothing pops up over a shared screen (#1813); the summary
            // counts it when sharing ends.
            if self.sharing_holds(cx) {
                self.paused
                    .hold(paused_summary::shown(arrival, &notification, &server));
                quieted(Reason::Sharing, cx);
                self.remember_notification(&notification);
                return;
            }
            notification.image = avatars::notification_file(&arrival.event.author_id, cx);
            self.notifier.show(&notification);
            self.remember_notification(&notification);
            if let Some(account) = settings::get(cx).account.as_ref() {
                let threads = self.collapsed_threads.is_some_and(|(_, on)| on);
                self.shown_notifications
                    .shown(&account.data_key(), &notification, threads);
            }
            self.track_mention(&notification, cx);
            // Only the Dock's bounce and the taskbar's flash, which the
            // setting names: on Linux, asking for attention marks the window
            // urgent, which GNOME shows as a second notification ("Matty is
            // ready") under the one just shown.
            if cfg!(any(target_os = "macos", target_os = "windows"))
                && !window.is_window_active()
                && settings::get(cx).get_attention
            {
                window.request_attention();
            }
            self.repeat_if_persistent(arrival, notification, window, cx);
        }
    }

    /// Why what the user set on this computer keeps `notification` quiet,
    /// on whichever server: a `vip`'s message, or the `next` one they
    /// waited on, passes some of it. A channel spaced out notifies from
    /// now on only after a while.
    fn quieted_here(
        &mut self,
        arrival: &Arrival,
        notification: &Notification,
        vip: bool,
        next: bool,
        cx: &App,
    ) -> Option<Reason> {
        let settings = settings::get(cx);
        let mention = notification.mention;
        // A team the user muted for themself (#1855): only mentions.
        if !mention
            && !next
            && !arrival.team_id.is_empty()
            && settings.muted_teams.contains(&arrival.team_id)
        {
            return Some(Reason::MutedTeam);
        }
        // For a while only one channel notifies (#1898).
        if settings
            .notify_only_from(channel::now_ms())
            .is_some_and(|only| only != notification.channel_id)
        {
            return Some(Reason::NotifyOnly);
        }
        // A muted thread's replies stay quiet; a mention still comes
        // through (#1720).
        if !mention
            && !notification.root_id.is_empty()
            && settings.muted_threads.contains(&notification.root_id)
        {
            return Some(Reason::MutedThread);
        }
        // A person quieted in channels (#1740): their channel posts
        // stay quiet; a mention of the user still comes through.
        if !mention
            && !next
            && matches!(
                arrival.event.channel_kind,
                matty_notify::ChannelKind::Public | matty_notify::ChannelKind::Private
            )
            && profile::quiet(&arrival.event.author_id, cx)
        {
            return Some(Reason::QuietPerson);
        }
        // A busy channel the user spaced out stays quiet for a while
        // after it notifies; a mention or a VIP still comes through,
        // and Recent notifications still lists what arrived (#1711).
        if !mention && !vip && !next && settings.notify_spaced.contains(&notification.channel_id) {
            let now = Timestamp::now().as_millisecond();
            let last = self.last_notified.get(&notification.channel_id).copied();
            if recent_notifications::too_soon(last, now) {
                return Some(Reason::Spaced);
            }
            self.last_notified
                .insert(notification.channel_id.clone(), now);
        }
        None
    }

    /// Lets the post menus arm nudges (#1525), and looks for ones that
    /// come due.
    fn start_nudges(&mut self, cx: &mut Context<Self>) {
        nudges::started();
        let window_view = cx.weak_entity();
        cx.set_global(Nudges::new(Rc::new(move |request, cx: &mut App| {
            // A menu's click can come from inside this window's update.
            let window_view = window_view.clone();
            cx.defer(move |cx| {
                window_view
                    .update(cx, |this, cx| this.arm_nudge(request, cx))
                    .ok();
            });
        })));
        self.time_nudges(cx);
        self.time_memos(cx);
        self.time_due(cx);
    }

    /// Checks for saved messages due today now and every five minutes
    /// while signed in (#1744).
    fn time_due(&mut self, cx: &mut Context<Self>) {
        self.tell_due(cx);
        self.due_timer = Some(cx.spawn(async move |this, cx| {
            // Soon after sign-in, once the dates have come; then a few
            // minutes apart.
            let mut wait = 15;
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(wait))
                    .await;
                // Not in the first minutes: sign-in may still reset a
                // status the user left on (#1893).
                let settled = wait == 300;
                wait = 300;
                if this
                    .update(cx, |this, cx| {
                        this.tell_due(cx);
                        // Its hour ran out while Matty was closed (#1898).
                        let now = channel::now_ms();
                        let settings = settings::get(cx);
                        if settings.notify_only.is_some()
                            && settings.notify_only_from(now).is_none()
                        {
                            this.end_notify_only(cx);
                        }
                        if settled {
                            this.remind_dnd(cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    /// Do not disturb with no end, on since before today (#1893): one
    /// notice a day from 08:00, with Turn off. In the app, since desktop
    /// notifications are what it holds.
    fn remind_dnd(&mut self, cx: &mut Context<Self>) {
        let Some(data_key) = self.account_key(cx) else {
            return;
        };
        let account = self.account.read(cx).account().clone();
        let endless =
            account.presence == crate::sidebar::Presence::Dnd && account.dnd_end.is_none();
        let since = settings::get(cx)
            .dnd_since
            .clone()
            .filter(|(owner, _)| *owner == data_key)
            .map(|(_, since)| since);
        let now = clock::now();
        let (since, stored) = match (endless, since) {
            (false, None) => return,
            (false, Some(_)) => {
                settings::change(cx, |settings| settings.dnd_since = None);
                return;
            }
            (true, None) => (now.timestamp().as_millisecond(), false),
            (true, Some(since)) => (since, true),
        };
        if !stored {
            settings::change(cx, |settings| settings.dnd_since = Some((data_key, since)));
            return;
        }
        let today = now.date();
        let told = today.to_string();
        let Ok(since_day) = Timestamp::from_millisecond(since)
            .map(|at| at.to_zoned(now.time_zone().clone()).date())
        else {
            return;
        };
        let settings = settings::get(cx);
        if since_day >= today
            || now.hour() < 8
            || settings.dnd_told_on == told
            || settings.quiet_hours.holds_now()
        {
            return;
        }
        let days = (today - since_day).get_days().max(1);
        settings::change(cx, |settings| settings.dnd_told_on = told);
        self.offer(
            "dnd-still-on",
            t!("notice-dnd-still-on", days = days),
            t!("notice-dnd-turn-off"),
            60,
            cx,
            |this, _, cx| this.go_online(cx),
        );
    }

    /// Only `channel` notifies for the next hour, or, when it already
    /// does, every channel again (#1898).
    fn toggle_notify_only(
        &mut self,
        channel: SharedString,
        name: SharedString,
        cx: &mut Context<Self>,
    ) {
        if channel::notifies_alone(&channel, cx) {
            self.end_notify_only(cx);
            return;
        }
        let until = channel::now_ms() + NOTIFY_ONLY.as_millis() as i64;
        settings::change(cx, |settings| {
            settings.notify_only = Some((channel.to_string(), name.to_string(), until))
        });
        self._notify_only_task =
            Some(cx.after(NOTIFY_ONLY, move |this, cx| this.end_notify_only(cx)));
        self.channel
            .update(cx, |channel, cx| channel.rebuild_header_menu(cx));
        let until_label = timed_mute::until_label(until, &clock::now(), ClockFormat::current(cx))
            .unwrap_or_default()
            .to_string();
        self.offer(
            "notify-only",
            t!(
                "chan-notify-only-on",
                channel = name.to_string(),
                until = until_label
            ),
            t!("chan-notify-only-stop"),
            10,
            cx,
            |this, _, cx| this.end_notify_only(cx),
        );
    }

    /// Every channel notifies again (#1898), said once.
    fn end_notify_only(&mut self, cx: &mut Context<Self>) {
        if settings::get(cx).notify_only.is_none() {
            return;
        }
        self._notify_only_task = None;
        settings::change(cx, |settings| settings.notify_only = None);
        self.channel
            .update(cx, |channel, cx| channel.rebuild_header_menu(cx));
        self.toast("notify-only-off", t!("chan-notify-only-off"), 8, cx);
    }

    /// Once a day on this computer, one notification for the saved
    /// messages still to do whose do-by date is today (#1744). Held,
    /// not dropped, while notifications are held.
    fn tell_due(&mut self, cx: &mut Context<Self>) {
        if self.live.is_none() || !saved_done::loaded(cx) {
            return;
        }
        let today = clock::now().date();
        let told = today.to_string();
        if settings::get(cx).due_told_on == told || self.holds_back(cx) {
            return;
        }
        let due: Vec<String> = user_notes::due_on(today, cx)
            .into_iter()
            .filter(|post| !saved_done::done(post, cx))
            .collect();
        if due.is_empty() {
            return;
        }
        settings::change(cx, |settings| settings.due_told_on = told);
        let title = t!("notice-saved-due", count = due.len());
        self.notifier.show(&Notification {
            title: title.to_string(),
            ..Notification::default()
        });
        self.offer(
            "saved-due",
            title,
            t!("notice-saved-due-show"),
            30,
            cx,
            |this, _, cx| this.show_saved(cx),
        );
    }

    /// Looks for reminders that come due (#1700), at least every 20
    /// seconds by the wall clock, as nudges do.
    fn time_memos(&mut self, cx: &mut Context<Self>) {
        let next = settings::get(cx).memos.iter().map(|memo| memo.due_ms).min();
        let Some(next) = next else {
            self.memo_timer = None;
            return;
        };
        self.memo_timer = Some(cx.after(look_again(next), move |this, cx| {
            this.fire_memos(cx);
            this.time_memos(cx);
        }));
    }

    /// Puts `ids` into Settings' mention list field under `name`
    /// (#1751), for the user to rename and add: Settings checks the name
    /// as for a list typed there.
    pub(super) fn offer_mention_list(
        &mut self,
        name: &str,
        ids: &[SharedString],
        partial: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = self.live.as_ref() else {
            return;
        };
        let (people, cut) = list_people(live, ids);
        let notice = if people.is_empty() {
            Some(t!("notice-mention-nobody"))
        } else {
            let typed = format!(
                "{name} {}",
                people
                    .iter()
                    .map(|person| format!("@{person}")) // i18n-ignore
                    .collect::<Vec<_>>()
                    .join(" ")
            );
            self.mention_lists.set_text(typed, window, cx);
            self.open_settings_at(
                settings_pages::Section::Messages,
                "preferences.mention-lists",
                window,
                cx,
            );
            if cut {
                Some(t!("notice-mention-list-cut"))
            } else {
                partial.then(|| t!("notice-mention-list-loaded"))
            }
        };
        if let Some(text) = notice {
            self.toast("channel-notice", text, 4, cx);
        }
    }

    /// Shows the reminders whose time came (#1700). While notifications
    /// wait or the screen is shared, so do these, rather than being lost:
    /// screen sharing mode would hide their text, which is all they hold.
    fn fire_memos(&mut self, cx: &mut Context<Self>) {
        let now = channel::now_ms();
        let due: Vec<Memo> = settings::get(cx)
            .memos
            .iter()
            .filter(|memo| memo.due_ms <= now)
            .cloned()
            .collect();
        if due.is_empty() || self.holding_notifications(cx) || user_notes::sharing(cx) {
            return;
        }
        // A repeating one comes back at its next time (#1741).
        let zone = clock::zone();
        let again: Vec<Memo> = due
            .iter()
            .filter_map(|memo| {
                let repeat = memo.repeat?;
                Some(Memo {
                    due_ms: memos::next_due(memo.due_ms, repeat, now, &zone)?,
                    ..memo.clone()
                })
            })
            .collect();
        settings::change(cx, |s| {
            s.memos.retain(|memo| memo.due_ms > now);
            for memo in again {
                memos::add(&mut s.memos, memo);
            }
        });
        let show_text = shows_text(cx);
        for (index, memo) in due.into_iter().enumerate() {
            let title = t!("memo-due-title");
            let notification = Notification {
                title: title.to_string(),
                body: if show_text {
                    memo.text.clone()
                } else {
                    String::new()
                },
                // One about a channel opens it when clicked (#1835).
                channel_id: memo.channel_id.clone().unwrap_or_default(),
                ..Notification::default()
            };
            self.notifier.show(&notification);
            let text = memo.text.clone();
            let channel = memo.channel_id.clone();
            // One about a channel opens it from here too (#1835).
            let open = channel.clone();
            let snooze = Self::pressed(cx, move |this, _, cx| {
                this.snooze_memo(text.clone(), channel.clone(), cx)
            });
            let opener = cx.weak_entity();
            self.show_notice(
                format!("memo-due.{now}.{index}"),
                Notice::new(title)
                    .description(memo.text)
                    .action(t!("memo-snooze"), snooze)
                    .cancel(if open.is_some() {
                        t!("memo-open-channel")
                    } else {
                        t!("memo-dismiss")
                    })
                    .on_dismiss(move |why, cx| {
                        if why != NoticeDismissal::Cancel {
                            return;
                        }
                        let Some(channel) = open.clone() else {
                            return;
                        };
                        opener
                            .update(cx, |this, cx| {
                                this.in_main_window(cx, move |this, window, cx| {
                                    this.open_channel(channel.into(), window, cx)
                                })
                            })
                            .ok();
                    })
                    .timeout(Duration::from_secs(60)),
                cx,
            );
        }
    }

    /// Brings a reminder that came due back in ten minutes (#1748),
    /// counted from when the button is pressed, since a hovered toast
    /// waits. A repeating one keeps its own schedule: only this time
    /// comes back.
    fn snooze_memo(&mut self, text: String, channel_id: Option<String>, cx: &mut Context<Self>) {
        let memo = Memo {
            text,
            due_ms: channel::now_ms() + 10 * 60_000,
            repeat: None,
            channel_id,
        };
        settings::change(cx, |s| memos::add(&mut s.memos, memo));
        self.time_memos(cx);
        self.toast("memo-snoozed", t!("memo-snoozed"), 4, cx);
    }

    /// Opens "Remind me in a while" (#1700).
    fn open_memo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.memo.update(cx, |memo, cx| memo.open(window, cx));
    }

    /// Looks for due nudges while any wait for this account, and stops
    /// when none do. The executor's clock stops while the computer
    /// sleeps, so it looks at least every 20 seconds by the wall clock.
    fn time_nudges(&mut self, cx: &mut Context<Self>) {
        let account = self.account_key(cx);
        let next = settings::get(cx)
            .nudges
            .iter()
            .filter(|nudge| Some(&nudge.account) == account.as_ref())
            .map(|nudge| nudge.due_ms)
            .min();
        // Messages held for a time (#1890) share the timer.
        let held = settings::get(cx)
            .held_for_online
            .iter()
            .filter(|held| Some(&held.account) == account.as_ref())
            .filter_map(|held| held.due_ms)
            .min();
        let next = match (next, held) {
            (Some(next), Some(held)) => Some(next.min(held)),
            (next, held) => next.or(held),
        };
        let Some(next) = next else {
            self.nudge_timer = None;
            return;
        };
        self.nudge_timer = Some(cx.after(look_again(next), move |this, cx| {
            this.fire_nudges(cx);
            this.send_due_held(cx);
            this.time_nudges(cx);
        }));
    }

    /// Adds a reply reminder and times it, or says there is no room for
    /// more. Returns whether it waits.
    fn keep_nudge(&mut self, nudge: Nudge, cx: &mut Context<Self>) -> bool {
        let mut kept = false;
        settings::change(cx, |s| kept = nudges::add(&mut s.nudges, nudge));
        if !kept {
            self.push_error(t!("nudge-full", max = nudges::MAX).to_string(), cx);
        }
        self.time_nudges(cx);
        kept
    }

    /// Waits for a reply to the post `request` names (#1525).
    fn arm_nudge(&mut self, request: crate::nudges::Request, cx: &mut Context<Self>) {
        let Some(account) = self.account_key(cx) else {
            return;
        };
        let Some(live) = &self.live else {
            return;
        };
        let channel_id = if request.channel.is_empty() {
            live.post_channel(&request.post)
        } else {
            Some(request.channel.to_string())
        };
        let Some(channel_id) = channel_id else {
            self.push_error(t!("nudge-failed").to_string(), cx);
            return;
        };
        let direct = live
            .row(&channel_id)
            .is_some_and(|row| row.kind.is_direct());
        let excerpt = excerpt(&request.body);
        let post = request.post.to_string();
        let nudge = Nudge {
            thread: if request.root.is_empty() {
                post.clone()
            } else {
                request.root.to_string()
            },
            post_id: post.clone(),
            channel_id,
            account,
            direct,
            excerpt,
            armed_ms: channel::now_ms(),
            due_ms: request.due_ms,
            awaited: live.mentioned_people(&request.body),
        };
        if !self.keep_nudge(nudge, cx) {
            return;
        }
        let clock = settings::get(cx).clock;
        let when = scheduled::when_label(request.due_ms, &clock::now(), clock);
        self.toast(
            format!("nudge.{post}"),
            t!("nudge-set", when = when.to_string()),
            4,
            cx,
        );
    }

    /// Stops waiting on the messages `arrival`, from someone else,
    /// answers (#1525).
    fn answer_nudges(&mut self, arrival: &Arrival, cx: &mut Context<Self>) {
        let event = &arrival.event;
        // The user's own posts (a webhook's under their name) and system
        // lines such as joins answer nothing.
        if event.author_id == arrival.me || event.system {
            return;
        }
        let account = self.account_key(cx);
        let answers = |nudge: &Nudge| {
            Some(&nudge.account) == account.as_ref()
                && nudges::answers(nudge, &event.channel_id, &event.root_id, &event.author_id)
        };
        if settings::get(cx).nudges.iter().any(answers) {
            settings::change(cx, |s| s.nudges.retain(|nudge| !answers(nudge)));
            self.time_nudges(cx);
        }
    }

    /// Sends the messages held for a time that has come (#1890).
    fn send_due_held(&mut self, cx: &mut Context<Self>) {
        let now = channel::now_ms();
        let Some(account) = self.account_key(cx) else {
            return;
        };
        self.send_held(
            |held| held.account == account && held.due_ms.is_some_and(|due| due <= now),
            cx,
        );
    }

    /// Says which of the user's messages still have no reply, once they
    /// come due (#1525). While notifications wait, so do these.
    fn fire_nudges(&mut self, cx: &mut Context<Self>) {
        let now = channel::now_ms();
        let Some(account) = self.account_key(cx) else {
            return;
        };
        let is_due = |nudge: &Nudge| nudge.account == account && nudge.due_ms <= now;
        let due: Vec<Nudge> = settings::get(cx)
            .nudges
            .iter()
            .filter(|nudge| is_due(nudge))
            .cloned()
            .collect();
        if due.is_empty() || self.live.is_none() || self.holds_back(cx) {
            return;
        }
        settings::change(cx, |s| s.nudges.retain(|nudge| !is_due(nudge)));
        // One still on a pending id never reached the server.
        for nudge in due.into_iter().filter(|nudge| !nudges::unsent(nudge)) {
            let channel = self
                .live
                .as_ref()
                .and_then(|live| live.row_on_any_team(&nudge.channel_id).0)
                .map(|row| row.real_name.unwrap_or(row.name).to_string())
                .unwrap_or_default();
            // A reply while Matty was closed or offline came by catch-up,
            // which cancels nothing, so it may have been answered.
            let sure = nudges::watched_throughout(&nudge)
                && self.connection_lost_ms < nudge.armed_ms
                && self.connection == ConnectionState::Online;
            let title = if sure {
                t!("nudge-title", channel = channel)
            } else {
                t!("nudge-title-unsure", channel = channel)
            };
            let root_id = if nudge.thread == nudge.post_id {
                String::new()
            } else {
                nudge.thread.clone()
            };
            let body = if shows_text(cx) {
                nudge.excerpt.clone()
            } else {
                String::new()
            };
            let notification = Notification {
                title: title.to_string(),
                body: body.clone(),
                channel_id: nudge.channel_id.clone(),
                post_id: nudge.post_id.clone(),
                root_id,
                ..Notification::default()
            };
            self.notifier.show(&notification);
            self.remember_notification(&notification);
            // In the window too, with a way to keep waiting (#1604).
            let id = format!("nudge-due.{}", nudge.post_id);
            let again = Self::pressed(cx, move |this, _, cx| this.wait_again(nudge.clone(), cx));
            self.show_notice(
                id,
                Notice::new(title)
                    .description(body)
                    .action(t!("nudge-again"), again)
                    .timeout(Duration::from_secs(30)),
                cx,
            );
        }
    }

    /// Keeps waiting on a message whose reminder came due: tomorrow at
    /// 9:00, counted from when the button is pressed.
    fn wait_again(&mut self, mut nudge: Nudge, cx: &mut Context<Self>) {
        let now = clock::now();
        nudge.due_ms = crate::nudges::After::TomorrowMorning.due_ms(&now);
        nudge.armed_ms = now.timestamp().as_millisecond();
        let when = scheduled::when_label(nudge.due_ms, &now, ClockFormat::current(cx));
        if !self.keep_nudge(nudge, cx) {
            return;
        }
        self.toast(
            "nudge-again",
            t!("nudge-set", when = when.to_string()),
            4,
            cx,
        );
    }

    /// Undo send (#1489): when the user wants a moment to take a message
    /// back, holds it in the outbox and offers Undo. Returns the pending
    /// id to send it with, or an empty one (sync makes its own) when it
    /// goes at once.
    fn hold_for_undo(
        &mut self,
        channel: SharedString,
        root: SharedString,
        text: &SharedString,
        cx: &mut Context<Self>,
    ) -> String {
        let seconds = settings::get(cx).undo_send;
        let Some(live) = &self.live else {
            return String::new();
        };
        let Some(me) = live.me_user().map(|user| user.id.clone()) else {
            return String::new();
        };
        if seconds == 0 {
            return String::new();
        }
        let pending = format!("{me}:{}", Timestamp::now().as_millisecond());
        live.send(Command::HoldPost {
            pending_post_id: pending.clone(),
            seconds: u64::from(seconds),
        });
        let (held, text) = (pending.clone(), text.clone());
        // The toast can outlast the hold (its timer pauses while hovered),
        // so Undo checks the hold's own end, a little early to allow for
        // the trip to sync.
        let deadline =
            Instant::now() + Duration::from_secs(u64::from(seconds)) - Duration::from_millis(300);
        let undo = Self::pressed(cx, move |this, window, cx| {
            if Instant::now() < deadline {
                this.undo_send(&held, &channel, &root, &text, window, cx);
            } else {
                this.toast("undo-send-late", t!("undo-send-late"), 4, cx);
            }
        });
        self.show_notice(
            format!("undo-send.{pending}"),
            Notice::new(t!("undo-send-sending"))
                .action(t!("undo-send-undo"), undo)
                .timeout(Duration::from_secs(u64::from(seconds))),
            cx,
        );
        pending
    }

    /// Takes a held message back (#1489) and puts it where it was written,
    /// or on the clipboard when that is no longer on screen.
    fn undo_send(
        &mut self,
        pending: &str,
        channel: &SharedString,
        root: &SharedString,
        text: &SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = &self.live else {
            return;
        };
        live.send(Command::Discard {
            pending_post_id: pending.to_string(),
        });
        // A reminder on it would wait on a message that never went.
        nudges::cancel(pending, cx);
        let put_back = if root.is_empty() {
            let shown = self.shown_channel(cx).as_ref() == Some(channel)
                && !self.threads_open
                && !self.drafts_open;
            if shown {
                self.channel
                    .update(cx, |view, cx| view.put_back(text, window, cx));
            }
            shown
        } else {
            self.right_pane_open
                && self
                    .right_pane
                    .update(cx, |pane, cx| pane.put_back_reply(root, text, window, cx))
        };
        if !put_back {
            cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
            self.toast("undo-send-copied", t!("undo-send-copied"), 4, cx);
        }
    }

    /// Sets Do not disturb, until they end, when quiet hours start with
    /// "Show Do not disturb" on, and puts back what it replaced when they
    /// end (#1816). Only a status it set is undone, and only an online or
    /// away one is replaced: an out of office or a status the user chose
    /// meanwhile is theirs.
    fn show_quiet_dnd(&mut self, cx: &mut Context<Self>) {
        use crate::sidebar::Presence;
        if self.live.is_none() {
            return;
        }
        let quiet = settings::get(cx).quiet_hours;
        let showing = quiet.show_dnd && quiet.holds_now();
        if showing == self.quiet_dnd.0 {
            return;
        }
        self.quiet_dnd.0 = showing;
        let presence = self.account.read(cx).account().presence;
        if showing {
            if matches!(presence, Presence::Online | Presence::Away) {
                self.quiet_dnd.1 = Some(presence);
                let end = quiet.end_now();
                self.account.update(cx, |account, cx| {
                    account.set_presence(Presence::Dnd, end, cx)
                });
            }
        } else if let Some(before) = self.quiet_dnd.1.take()
            && presence == Presence::Dnd
        {
            self.account
                .update(cx, |account, cx| account.set_presence(before, None, cx));
        }
    }

    /// The automatic answer to a direct message while on Do not disturb,
    /// if the user turned it on (#2041).
    fn answer_while_dnd(&mut self, arrival: &Arrival, cx: &mut Context<Self>) {
        if !settings::get(cx).dnd_reply {
            return;
        }
        let account = self.account.read(cx).account();
        let now = clock::now();
        if !dnd::is_on(
            account.presence == crate::sidebar::Presence::Dnd,
            account.dnd_end,
            &now,
        ) {
            return;
        }
        let end = account.dnd_end;
        if !dnd::answers(arrival, end, &mut self.dnd_answered) {
            return;
        }
        let Some(live) = &self.live else {
            return;
        };
        let text = dnd::auto_reply_text(end, &now, ClockFormat::current(cx));
        let mut props = embeds::send_props(true);
        props.insert(
            crate::dnd::AUTO_REPLY_PROP.to_owned(),
            serde_json::Value::Bool(true),
        );
        live.send(Command::SendPost {
            pending_post_id: String::new(),
            channel_id: arrival.event.channel_id.clone(),
            root_id: String::new(),
            message: text,
            file_ids: Vec::new(),
            local_files: Vec::new(),
            props,
            kind: String::new(),
            priority: None,
        });
        // The server takes the user's answer as reading the channel; the
        // message stays unread for when they're back, unless it's on
        // screen.
        if self
            .selected_channel
            .as_ref()
            .is_none_or(|id| id.as_ref() != arrival.event.channel_id)
        {
            live.send(Command::MarkUnread {
                post_id: arrival.event.post_id.clone(),
            });
        }
    }

    /// Whether notifications wait: the user's Do not disturb, or quiet
    /// hours (#1486).
    pub(crate) fn holding_notifications(&self, cx: &App) -> bool {
        let account = self.account.read(cx).account();
        let now = Timestamp::now();
        let settings = settings::get(cx);
        account.presence == crate::sidebar::Presence::Dnd
            && matty_notify::dnd_active(account.dnd_end, now.as_second())
            || settings.quiet_hours.holds_now()
            // This server paused on this computer (#1661).
            || settings.account.as_ref().is_some_and(|account| {
                settings.server_paused(&account.data_key(), now.as_millisecond())
            })
    }

    /// Whether what Matty reminds of by itself waits: notifications are
    /// held, or the screen is shared (#1813).
    pub(super) fn holds_back(&self, cx: &App) -> bool {
        self.holding_notifications(cx) || self.sharing_holds(cx)
    }

    /// "Ada reacted 🎉 to your message" (#1495), unless the user turned
    /// it off, the channel is muted, notifications are held, the person is
    /// hidden, or the post is in view.
    fn say_reacted(
        &mut self,
        reacted: &crate::live::ReactionNotice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !settings::get(cx).reaction_notifications
            || reacted.quiet
            || self.holding_notifications(cx)
            || hidden_users::hidden(&reacted.user_id, cx)
        {
            return;
        }
        let app = self.on_screen(window, cx);
        let reply = !reacted.root_id.is_empty();
        let thread = if reply {
            &reacted.root_id
        } else {
            &reacted.post_id
        };
        let in_channel = app.visible_channel.as_deref() == Some(reacted.channel_id.as_str())
            && (!reply || !reacted.collapsed_threads);
        let in_thread = app.visible_thread.as_deref() == Some(thread.as_str());
        if app.focused && (in_channel || in_thread) {
            return;
        }
        let name = reacted
            .name
            .as_ref()
            .map(|name| name.to_string())
            .unwrap_or_else(|| t!("reacted-someone").to_string());
        let emoji = crate::emoji::glyph_or_code(&reacted.emoji).to_string();
        let excerpt = excerpt(&reacted.message);
        let excerpt = if excerpt.is_empty() || !shows_text(cx) {
            t!("reacted-your-message").to_string()
        } else {
            excerpt
        };
        // A direct message's channel is the person, already named.
        let title = match reacted
            .channel_name
            .as_ref()
            .filter(|channel| **channel != name)
        {
            Some(channel) => t!(
                "reacted-title-in",
                name = name,
                emoji = emoji,
                channel = channel.to_string()
            ),
            None => t!("reacted-title", name = name, emoji = emoji),
        };
        let notification = Notification {
            title: title.to_string(),
            body: excerpt,
            image: avatars::notification_file(&reacted.user_id, cx),
            channel_id: reacted.channel_id.clone(),
            post_id: reacted.post_id.clone(),
            root_id: reacted.root_id.clone(),
            ..Notification::default()
        };
        // Said once and never again, so it is not held while sharing: it
        // waits in Recent notifications.
        if !self.sharing_holds(cx) {
            self.notifier.show(&notification);
        }
        self.remember_notification(&notification);
    }

    /// Held messages (#1641) need their readers' comings online, whichever
    /// window held them.
    fn watch_awaited(&self, cx: &App) {
        if let (Some(live), Some(account)) = (&self.live, self.account_key(cx)) {
            let ids = send_online::awaited(&account, cx);
            if !ids.is_empty() {
                live.send(Command::WatchUsers { ids });
            }
        }
    }

    /// Sends the held messages `go` picks (#1641), and says so when they
    /// went because their reader came online.
    fn send_held(
        &mut self,
        go: impl Fn(&crate::send_online::HeldMessage) -> bool,
        cx: &mut Context<Self>,
    ) {
        if self.live.is_none() {
            return;
        }
        let taken = send_online::take_held(go, cx);
        for held in &taken {
            let priority = held.priority.clone();
            self.send(send_online::send_with(
                &held.channel_id,
                &held.message,
                priority,
            ));
        }
        // Send now in the open channel needs no notice: the messages show.
        let Some(first) = taken.first() else {
            return;
        };
        if self.shown_channel(cx).as_deref() == Some(first.channel_id.as_str()) {
            return;
        }
        let name = self
            .live
            .as_ref()
            .and_then(|live| live.profile_by_id(&first.user_id))
            .map(|profile| profile.display_name.to_string())
            .unwrap_or_default();
        let text = if first.due_ms.is_some() {
            t!("chan-held-time-sent", count = taken.len())
        } else {
            t!("chan-held-sent", count = taken.len(), name = name)
        };
        self.toast("held-sent", text, 6, cx);
    }

    /// `user_id` is online: if the user asked to hear about it, says so
    /// and forgets the ask (#1487). Clicking it opens the direct message,
    /// when there is one. While notifications wait, so does this: the
    /// minute's status poll brings it back.
    fn say_online(&mut self, user_id: &str, cx: &mut Context<Self>) {
        if !OnlineWatch::has(user_id, cx) || self.holds_back(cx) {
            return;
        }
        let Some(profile) = self
            .live
            .as_ref()
            .and_then(|live| live.profile_by_id(user_id))
        else {
            return;
        };
        OnlineWatch::set(user_id, false, cx);
        let notification = Notification {
            title: t!(
                "online-watch-title",
                name = profile.display_name.to_string()
            )
            .to_string(),
            body: t!("online-watch-body").to_string(),
            image: avatars::notification_file(user_id, cx),
            channel_id: self
                .direct_channel(user_id, cx)
                .map(|id| id.to_string())
                .unwrap_or_default(),
            ..Notification::default()
        };
        self.notifier.show(&notification);
    }

    fn username(&self, cx: &App) -> String {
        self.account.read(cx).account().username.to_string()
    }

    /// The account menu and the saved account follow the user's name.
    fn renamed(&mut self, display_name: String, username: String, cx: &mut Context<Self>) {
        self.right_pane.update(cx, |pane, cx| {
            pane.set_me_username(username.clone().into(), cx)
        });
        self.account.update(cx, |view, cx| {
            let mut account = view.account().clone();
            account.display_name = display_name.clone().into();
            account.username = username.clone().into();
            view.set_account(account, cx);
        });
        settings::change(cx, |s| {
            if let Some(saved) = &mut s.account
                && (saved.display_name != display_name || saved.username != username)
            {
                saved.display_name = display_name;
                saved.username = username;
            }
        });
    }

    /// Opens "Edit profile" with the user's fields from the server, or the
    /// account menu's names in the preview.
    fn edit_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::profile_editor::ProfileFields;
        let fields = match self.live.as_ref().and_then(|live| live.me_user()) {
            Some(user) => ProfileFields {
                locks: self
                    .live
                    .as_ref()
                    .map(|live| live.profile_locks())
                    .unwrap_or_default(),
                ..ProfileFields::of(user)
            },
            None => {
                let account = self.account.read(cx).account();
                let mut names = account.display_name.splitn(2, ' ');
                ProfileFields {
                    first_name: names.next().unwrap_or_default().to_string(),
                    last_name: names.next().unwrap_or_default().to_string(),
                    username: account.username.to_string(),
                    user_id: account.user_id.to_string(),
                    email: format!("{}@example.com", account.username),
                    email_editable: true,
                    ..Default::default()
                }
            }
        };
        self.profile_editor
            .update(cx, |editor, cx| editor.open(fields, window, cx));
        if let Some(live) = &self.live {
            live.own_profile_attributes(None);
        }
    }

    /// Opens "Security" (#964) and asks for the signed-in devices. The
    /// password part shows only for accounts that sign in with one.
    fn open_security(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let me = self.live.as_ref().and_then(|live| live.me_user());
        let password = me.is_none_or(matty_api::models::User::signs_in_with_password);
        let (sign_in, password_updated) = me.map_or_else(Default::default, |user| {
            let service = if user.signs_in_with_password() {
                String::new()
            } else {
                user.auth_service.clone()
            };
            (service, user.last_password_update)
        });
        let features = Features::read(cx);
        let oauth = features.oauth_apps;
        let mfa = features.mfa.then(|| {
            (
                me.is_some_and(|user| user.mfa_active),
                features.mfa_required,
            )
        });
        // Mattermost grants making tokens with a role an admin gives.
        let tokens = features.access_tokens
            && me.is_some_and(|user| {
                user.roles
                    .split_whitespace()
                    .any(|role| matches!(role, "system_admin" | "system_user_access_token"))
            });
        self.security.update(cx, |view, cx| {
            view.open(password, mfa, tokens, window, cx);
            view.set_account(&sign_in, password_updated, cx);
            view.set_oauth(oauth, cx);
        });
        if let Some(live) = &self.live {
            live.send(Request::Sessions);
            if oauth {
                live.send(Request::AuthorizedApps);
            }
            if tokens {
                live.send(Request::AccessTokens);
            }
        }
    }

    /// Opens "Custom emoji" (#209) for the signed-in user.
    fn manage_emoji(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (me, admin) = match self.live.as_ref() {
            Some(live) => (live.my_id().to_string(), live.is_system_admin()),
            None => (self.account.read(cx).account().user_id.to_string(), false),
        };
        self.emoji_manager
            .update(cx, |manager, cx| manager.open(me, admin, window, cx));
    }

    /// The user confirmed a category dialog: sync saves it, and the
    /// sidebar follows the server's answer.
    fn category_changed(&mut self, event: &crate::categories::CategoryEvent) {
        use crate::categories::CategoryEvent;
        let Some(live) = &self.live else {
            return;
        };
        let command = match event {
            CategoryEvent::Create { name, channel_id } => {
                let Some(team_id) = live.team() else {
                    return;
                };
                Command::CreateCategory {
                    team_id: team_id.to_owned(),
                    name: name.clone(),
                    channel_id: channel_id.as_ref().map(ToString::to_string),
                }
            }
            CategoryEvent::Rename { category_id, name } => Command::RenameCategory {
                category_id: category_id.to_string(),
                name: name.clone(),
            },
            CategoryEvent::Delete { category_id } => Command::DeleteCategory {
                category_id: category_id.to_string(),
            },
        };
        live.send(command);
    }

    // Links in messages and the switcher (#85, #103). `links::route`
    // decides where a link goes; these act on it.

    /// Joining a meeting from a message offers "In a meeting" for an hour
    /// (#1861), unless a custom status is already set or the user said not
    /// to ask again.
    fn offer_meeting_status(&mut self, cx: &mut Context<Self>) {
        if !settings::get(cx).meeting_status_offer {
            return;
        }
        let has_status = self.live.as_ref().is_some_and(|live| {
            live.me_user()
                .and_then(crate::custom_status::StatusLine::of)
                .is_some()
        });
        if has_status {
            return;
        }
        let set = Self::pressed(cx, |this, _, cx| {
            let (emoji, text, duration) = custom_status::suggestions()[0].clone();
            let now = clock::now();
            let status = custom_status::to_server(emoji, &text, duration, None, &now);
            this.change_status(
                || Request::SetCustomStatus {
                    status: Some(status.clone()),
                },
                cx,
            );
        });
        self.show_notice(
            "meeting-status",
            Notice::new(t!("meeting-status-offer"))
                .action(t!("meeting-status-set"), set)
                .cancel(t!("meeting-status-never"))
                .on_dismiss(move |why, cx| {
                    if why != NoticeDismissal::Cancel {
                        return;
                    }
                    settings::change(cx, |settings| settings.meeting_status_offer = false);
                })
                .timeout(Duration::from_secs(20)),
            cx,
        );
    }

    /// Opens where `url` goes; anywhere outside Matty only when `external`,
    /// since a link from the OS that Matty cannot show should not bounce
    /// to the browser (#84).
    fn go_to_link(
        &mut self,
        url: &str,
        external: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> LinkOutcome {
        use crate::deeplink::DeepLink;
        use crate::links::LinkTarget;
        // Before the server's teams are known nothing can be placed, and
        // the engine refuses a write while the session is still opening:
        // the link waits, as one does at a cold launch (#2458).
        if self
            .live
            .as_ref()
            .is_some_and(|live| live.team_names().is_empty())
        {
            tracing::info!(link = %crate::deeplink::redacted(url), "a link waits for the server's teams");
            self.pending_link = Some((url.to_owned(), external));
            return LinkOutcome::Waiting;
        }
        let (server, teams, team) = if let Some(live) = &self.live {
            (
                Some(live.server().to_owned()),
                live.team_names(),
                live.team().map(str::to_owned),
            )
        } else if preview::enabled() {
            let teams: Vec<(String, String)> = preview::teams()
                .into_iter()
                .map(|team| (team.id.to_string(), team.id.to_string()))
                .collect();
            let team = teams.first().map(|(id, _)| id.clone());
            (Some(PREVIEW_SERVER.to_owned()), teams, team)
        } else {
            (None, Vec::new(), None)
        };
        let names: Vec<&str> = teams.iter().map(|(_, name)| name.as_str()).collect();
        match links::route(url, server.as_deref(), &names) {
            LinkTarget::External(url) if external => {
                if self.open_on_other_server(&url, window, cx) {
                    return LinkOutcome::Here;
                }
                // A `mattermost://` page is Matty's own to open.
                if let Some(DeepLink::Page { host, path }) = DeepLink::parse(&url) {
                    // The link may have been clicked in a pop-out.
                    window.activate_window();
                    self.open_page(&host, &path, window, cx);
                    return LinkOutcome::Here;
                }
                // A web address goes to the browser chosen under Settings >
                // Links when Matty is the default one; anything else asks
                // first, and goes on through the same door.
                match links::opens_directly(&url) {
                    true => crate::browser::open(&url, cx),
                    false => self.ask_to_open(url, window, cx),
                }
                LinkOutcome::Elsewhere
            }
            // A page Matty cannot show, handed over by the system: on to the
            // browser in router mode, where Matty is the default one and
            // nothing else would open it; a plain build never gets one.
            LinkTarget::External(url) => {
                if crate::browser::matty_takes_web_links() {
                    crate::browser::open(&url, cx);
                    LinkOutcome::Elsewhere
                } else {
                    LinkOutcome::Dropped("a page Matty cannot show")
                }
            }
            LinkTarget::Nothing => LinkOutcome::Nothing,
            // Only the server's own offer, never a link somebody typed into a
            // message or one the OS hands over.
            LinkTarget::AddToChannel {
                channel_id,
                user_ids,
            } if external
                && self
                    .live
                    .as_ref()
                    .is_some_and(|live| live.offered_to_add(url)) =>
            {
                self.send(Request::AddMembers {
                    channel_id,
                    user_ids,
                });
                LinkOutcome::Here
            }
            LinkTarget::AddToChannel { .. } => LinkOutcome::Nothing,
            LinkTarget::Hashtag(tag) => {
                self.search(format!("#{tag}").into(), window, cx);
                LinkOutcome::Here
            }
            LinkTarget::User(username) => {
                self.open_user(username, window, cx);
                LinkOutcome::Here
            }
            LinkTarget::Channel { team: named, name } => {
                let team_id = match named {
                    Some(named) => teams
                        .iter()
                        .find(|(_, team)| team.eq_ignore_ascii_case(&named))
                        .map(|(id, _)| id.clone()),
                    None => team.clone(),
                };
                match team_id {
                    Some(team_id) => {
                        let query = LinkQuery::Channel { team_id, name };
                        self.resolve_link(query, None, window, cx);
                        LinkOutcome::Here
                    }
                    None => LinkOutcome::Dropped("a team you are not on"),
                }
            }
            LinkTarget::Permalink { post_id, .. } => {
                let post = Some(post_id.as_str().into());
                self.resolve_link(LinkQuery::Post { post_id }, post, window, cx);
                LinkOutcome::Here
            }
            LinkTarget::GroupMessage { team: named, users } => {
                self.open_group_message(&named, &users, &teams, team.as_deref(), window, cx)
            }
            // The server's own page: the team on screen, at home.
            LinkTarget::ServerHome => match team
                .clone()
                .or_else(|| teams.first().map(|(id, _)| id.clone()))
            {
                Some(team_id) => {
                    self.switch_team(team_id.into(), window, cx);
                    LinkOutcome::Here
                }
                None => LinkOutcome::Dropped("no team on screen"),
            },
            LinkTarget::Home { team: named } => {
                self.open_team_page(&named, &teams, team.as_deref(), false, window, cx)
            }
            LinkTarget::Threads { team: named } => {
                self.open_team_page(&named, &teams, team.as_deref(), true, window, cx)
            }
        }
    }

    /// Asks before the system opens `url`, which is neither a web page nor
    /// an address to write to or call: a file or another app's link can
    /// run something.
    fn ask_to_open(&self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        // The link may have been clicked in a pop-out.
        window.activate_window();
        let shown = url.clone();
        let open = Self::pressed(cx, move |_, _, cx| crate::browser::open(&url, cx));
        self.show_notice(
            "open-in-app",
            Notice::new(t!("link-app-title"))
                .description(t!("link-app-detail", url = shown))
                .action(t!("link-check-open"), open)
                .cancel(t!("link-check-back"))
                .timeout(Duration::from_secs(30)),
            cx,
        );
    }

    /// A link to a group message (`{team}/messages/ana__ben`), in the
    /// web app's order (#2458): the group message loaded for that team,
    /// else the server's channel of that name, else a new group message
    /// with those people. A name Matty cannot find earns a notice, never
    /// the browser.
    fn open_group_message(
        &mut self,
        named: &str,
        users: &[String],
        teams: &[(String, String)],
        current: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> LinkOutcome {
        let team_id = teams
            .iter()
            .find(|(_, name)| name.eq_ignore_ascii_case(named))
            .map(|(id, _)| id.clone())
            .or_else(|| current.map(str::to_owned));
        let Some(team_id) = team_id else {
            self.push_error("That group message is on a team you're not on.", cx);
            return LinkOutcome::Dropped("a team you are not on");
        };
        let Some(live) = &self.live else {
            return self.open_group_message_offline(users, window, cx);
        };
        let name = users.join("__");
        if let Some(id) = live.group_message_named(&name) {
            self.open_channel(id.into(), window, cx);
            return LinkOutcome::Here;
        }
        // The server's channel of that name; a new group message with
        // those people follows when there is none.
        let query = matty_sync::LinkQuery::Channel { team_id, name };
        self.resolve_link(query, None, window, cx);
        self.group_link = Some(users.to_vec());
        LinkOutcome::Here
    }

    /// The third step for a group-message link: a new group message with
    /// the people it named, among those loaded.
    fn new_group_message(&mut self, users: &[String], cx: &mut Context<Self>) {
        let Some(live) = &self.live else {
            return;
        };
        match live.people_named(users) {
            Ok(user_ids) => live.send(Request::OpenDirect { user_ids }),
            Err(username) => {
                tracing::warn!(username = %username, "a link opened nothing: no such person");
                self.push_error(
                    format!("Matty can't find @{username} on this server, so it can't open that group message."),
                    cx,
                );
            }
        }
    }

    /// Signed out or in the preview, a group-message link opens the
    /// preview's group message when it knows everyone the link named, and
    /// says who it does not know otherwise.
    fn open_group_message_offline(
        &mut self,
        users: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> LinkOutcome {
        let profiles = crate::preview::profiles();
        let unknown = users.iter().find(|user| {
            !profiles
                .iter()
                .any(|profile| profile.username.eq_ignore_ascii_case(user))
        });
        match unknown {
            None if crate::preview::enabled() => {
                self.open_channel(crate::preview::GROUP_MESSAGE.into(), window, cx);
                LinkOutcome::Here
            }
            None => {
                self.push_error("Sign in to open that group message.", cx);
                LinkOutcome::Dropped("signed out")
            }
            Some(username) => {
                self.push_error(
                    format!("Matty can't find @{username} on this server, so it can't open that group message."),
                    cx,
                );
                LinkOutcome::Dropped("a person Matty cannot find")
            }
        }
    }

    /// A team's page from a link: the team on screen, then its threads
    /// when the link asked for them. A team the user is not in opens the
    /// one on screen.
    fn open_team_page(
        &mut self,
        named: &str,
        teams: &[(String, String)],
        current: Option<&str>,
        threads: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> LinkOutcome {
        let team_id = teams
            .iter()
            .find(|(_, name)| name.eq_ignore_ascii_case(named))
            .map(|(id, _)| id.clone())
            .or_else(|| current.map(str::to_owned));
        let Some(team_id) = team_id else {
            return LinkOutcome::Dropped("a team you are not on");
        };
        // As choosing the team in its rail: where the user last was in
        // it, or its default channel.
        self.switch_team(team_id.into(), window, cx);
        if threads {
            self.show_threads(cx);
        }
        LinkOutcome::Here
    }

    /// A user group's people, in the members dialog (#1057).
    fn open_group(&mut self, group: Group, window: &mut Window, cx: &mut Context<Self>) {
        self.team_members
            .update(cx, |view, cx| view.open_group(&group, window, cx));
        self.send(Request::GroupMembers { group_id: group.id });
    }

    /// The group editor (#1068): a new group, or `group` with its `people`.
    /// The team's people fill the picker.
    pub(super) fn edit_group(
        &mut self,
        group: Option<Group>,
        people: Vec<UserProfile>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(live) = &self.live
            && let Some(team_id) = live.team()
        {
            live.send(Command::FindPeople {
                team_id: team_id.to_string(),
            });
        }
        self.group_editor
            .update(cx, |view, cx| view.open(group, people, window, cx));
    }

    /// `@name`: the direct message with them, found or started, or a
    /// group's people.
    fn open_user(&mut self, username: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(group) = UserGroups::named(cx, &username).cloned() {
            self.open_group(group, window, cx);
            return;
        }
        let known = match &self.live {
            Some(live) => live.known_user(&username),
            None => preview::profiles()
                .into_iter()
                .find(|profile| profile.username.eq_ignore_ascii_case(&username)),
        };
        match known {
            Some(profile) => self.message(&profile, window, cx),
            None => {
                let query = LinkQuery::User { username };
                self.resolve_link(query, None, window, cx);
            }
        }
    }

    /// Jump on a permalink embed. A channel the person isn't in goes the
    /// way of the link itself, which offers to join it (#645).
    fn open_permalink(
        &mut self,
        channel: SharedString,
        post: impl Into<LinkedPost>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let post = post.into();
        let member = self
            .live
            .as_ref()
            .is_none_or(|live| live.team_of(&channel).is_some());
        if member {
            self.open_at(channel, Some(post), window, cx);
        } else {
            let query = LinkQuery::Post {
                post_id: post.id.to_string(),
            };
            self.resolve_link(query, Some(post.id), window, cx);
        }
    }

    /// Asks sync what `query` names; the preview answers from its fixtures.
    fn resolve_link(
        &mut self,
        query: LinkQuery,
        post: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // An earlier group-message link's people are not this link's.
        self.group_link = None;
        if let Some(live) = &self.live {
            self.link_asked = Some((query.clone(), post));
            live.send(Command::ResolveLink { query });
        } else if preview::enabled() {
            self.resolve_preview_link(query, post, window, cx);
        }
    }

    fn resolve_preview_link(
        &mut self,
        query: LinkQuery,
        post: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let post = post.map(LinkedPost::from);
        let rows: Vec<ChannelRow> = self.sidebar.read(cx).model().rows().cloned().collect();
        let found = match &query {
            LinkQuery::Post { post_id } => rows
                .iter()
                .find(|row| {
                    self.preview_posts(&row.id, cx)
                        .iter()
                        .any(|p| p.id.as_ref() == post_id)
                })
                .map(|row| row.id.clone()),
            LinkQuery::Channel { name, .. } => {
                let joined = rows
                    .iter()
                    .find(|row| row.id.as_ref() == name)
                    .map(|row| row.id.clone());
                if joined.is_none()
                    && let Some(channel) = preview::directory()
                        .into_iter()
                        .find(|channel| channel.id.as_ref() == name)
                {
                    return self.offer_join(channel.id, channel.name, post, window, cx);
                }
                joined
            }
            LinkQuery::User { .. } => None,
        };
        match found {
            Some(id) => self.open_at(id, post, window, cx),
            None => self.link_not_found(&query, cx),
        }
    }

    /// Sync found (or did not find) what a link names.
    fn link_resolved(
        &mut self,
        query: LinkQuery,
        answer: Option<LinkAnswer>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((_, post)) = self.link_asked.take_if(|(asked, _)| *asked == query) else {
            return;
        };
        let group = self.group_link.take();
        let Some(live) = &self.live else {
            return;
        };
        // With collapsed reply threads the channel shows no replies.
        let root = match &answer {
            Some(LinkAnswer::Post { root_id, .. })
                if !root_id.is_empty() && live.threads_collapsed() =>
            {
                Some(root_id.clone().into())
            }
            _ => None,
        };
        let post = post.map(|id| LinkedPost { id, root });
        match answer {
            // No channel of that name on the server: a group-message link
            // opens a new group message with its people instead.
            None => match group {
                Some(users) => self.new_group_message(&users, cx),
                None => self.link_not_found(&query, cx),
            },
            Some(LinkAnswer::User(user)) => {
                let profile = live.profile(&user);
                self.message(&profile, window, cx);
            }
            Some(LinkAnswer::Channel(channel) | LinkAnswer::Post { channel, .. }) => {
                use crate::links::Opening;
                // Opening it shows its team first (#89).
                // An archived channel a search found opens to read (#965).
                let member =
                    live.team_of(&channel.id).is_some() || live.row_to_open(&channel.id).is_some();
                let on_team = channel.team_id.is_empty() || live.on_team(&channel.team_id);
                match links::opening(&channel, member, on_team) {
                    Opening::Open => self.open_at(channel.id.clone().into(), post, window, cx),
                    Opening::Join => {
                        if !channel.team_id.is_empty() {
                            self.show_team(channel.team_id.clone().into(), window, cx);
                        }
                        self.offer_join(
                            channel.id.clone().into(),
                            channel.name.clone().into(),
                            post,
                            window,
                            cx,
                        )
                    }
                    Opening::OtherTeam => {
                        self.push_error("That channel is in a team you're not on.", cx)
                    }
                    Opening::Closed => {
                        self.push_error("You can't open that channel. Ask a member to add you.", cx)
                    }
                }
            }
        }
    }

    fn link_not_found(&mut self, query: &LinkQuery, cx: &mut Context<Self>) {
        tracing::warn!(query = ?query, "a link opened nothing: not found");
        self.push_error(
            match query {
                LinkQuery::Post { .. } => {
                    "That message was deleted, or it's in a channel you can't see."
                }
                LinkQuery::Channel { .. } => "That channel doesn't exist, or you can't see it.",
                LinkQuery::User { .. } => "No one on this server has that username.",
            },
            cx,
        );
    }

    /// Opens a channel, at `post` when a permalink named one.
    fn open_at(
        &mut self,
        id: SharedString,
        post: Option<LinkedPost>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Opening the channel it is already in reloads it: keep the place
        // first, for Back (#1506).
        if post.is_some() && self.shown_channel(cx).as_ref() == Some(&id) {
            self.channel.update(cx, |view, cx| view.mark_jump_start(cx));
        }
        self.open_channel(id, window, cx);
        if let Some(post) = post {
            self.jump_to_linked(post, window, cx);
        }
    }

    fn offer_join(
        &mut self,
        channel_id: SharedString,
        name: SharedString,
        post: Option<LinkedPost>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.link_join_offer = Some(JoinOffer {
            channel_id,
            name,
            post,
        });
        self.link_join.open(window, cx);
        cx.notify();
    }

    /// Join on the link's join prompt: the channel opens once joined, at
    /// the permalink's post.
    fn join_from_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(offer) = self.link_join_offer.take() else {
            return;
        };
        self.link_jump = offer.post.map(|post| (offer.channel_id.clone(), post));
        self.join_channel(offer.channel_id, window, cx);
        self.finish_link_jump(window, cx);
    }

    /// Jumps to the post a joined channel's link named, once it is open.
    fn finish_link_jump(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.selected_channel.clone();
        if let Some((_, post)) = self
            .link_jump
            .take_if(|(channel, _)| selected.as_ref() == Some(channel))
        {
            self.jump_to_linked(post, window, cx);
        }
    }

    fn link_join_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        links::join_dialog(self.link_join_offer.as_ref()).ask(
            &self.link_join,
            window,
            cx,
            Self::join_from_link,
        )
    }

    /// "Leave {team}?" from a team tab's menu (#745).
    fn leave_team_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self
            .leaving
            .as_ref()
            .map(|(_, name)| name.to_string())
            .unwrap_or_default();
        Confirm {
            id: "leave-team".into(),
            host: Some("leave-team.dialog".into()),
            title: t!("teams-leave-title", team = name),
            detail: t!("teams-leave-detail"),
            cancel: t!("prefs-cancel"),
            action: t!("teams-leave-confirm"),
            destructive: true,
            ..Default::default()
        }
        .ask(
            &self.leave_team_dialog,
            window,
            cx,
            move |this, window, cx| {
                if let Some((team, _)) = this.leaving.take() {
                    this.leave_team(team, window, cx);
                }
            },
        )
    }

    /// The dialogs whose whole body is a view that holds their handle: the
    /// dialog's id, its label, the view, and its widest in spacing units (a
    /// dialog's usual is 96).
    fn view_dialogs(&self, cx: &App) -> [ViewDialog; 18] {
        macro_rules! dialogs {
            ($($id:literal, $label:expr, $view:ident, $width:literal;)+) => {
                [$(ViewDialog {
                    id: $id,
                    label: || $label.into(),
                    handle: self.$view.read(cx).handle.clone(),
                    view: self.$view.clone().into(),
                    width: $width,
                }),+]
            };
        }
        dialogs! {
            // Wide enough for the type filter and "Hide joined" on one line.
            "browse", "Browse channels", browse, 140.;
            "join-team", t!("teams-join-title"), join_team_view, 96.;
            "user-groups", t!("user-groups-title"), user_groups, 96.;
            "group-editor", t!("group-editor-create-title"), group_editor, 96.;
            "integrations", t!("integrations-title"), integrations, 200.;
            "team-members", t!("teams-view-members"), team_members, 96.;
            "about", t!("about-label"), about, 96.;
            "welcome", t!("welcome-label"), welcome, 130.;
            "file-preview", t!("file-preview-label"), file_preview, 200.;
            "team-settings", t!("team-settings-title"), team_settings, 120.;
            "team-invite", t!("teams-invite"), team_invite_view, 96.;
            "new-message", "New message", new_message, 120.;
            "create-channel", "Create channel", create_channel, 120.;
            "forward", "Forward message", forward, 96.;
            "note", t!("note-label"), note_editor, 96.;
            "self-note", t!("self-note-title"), self_note, 96.;
            "memo", t!("memo-title"), memo, 96.;
            "flag", t!("flag-title"), flag, 96.;
        }
    }
}

/// What the preview shows; nothing with a server.
fn in_preview<T: Default>(fixture: impl FnOnce() -> T) -> T {
    if preview::enabled() {
        fixture()
    } else {
        T::default()
    }
}

/// The first 120 characters of a message, on one line.
fn excerpt(message: &str) -> String {
    let text = channel::plain_text(message);
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(120) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line,
    }
}

/// A dialog that shows `view`, which holds `handle`.
struct ViewDialog {
    id: &'static str,
    label: fn() -> SharedString,
    handle: DialogHandle,
    view: gpui_kit::AnyView,
    width: f32,
}

impl ViewDialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
        let popup = dialog_popup(
            SharedString::from(format!("{}.popup", self.id)),
            (self.label)(),
            cx,
        )
        .max_w(UiTheme::read(cx).space(self.width));
        dialog(self.id, &self.handle, popup.child(self.view), window, cx)
    }
}

/// What the pointer rests on that keeps the hidden sidebar peeking.
#[derive(Clone, Copy, Debug, Default)]
struct PeekHover {
    toggle: bool,
    edge: bool,
    panel: bool,
}

impl PeekHover {
    fn any(self) -> bool {
        self.toggle || self.edge || self.panel
    }
}

/// A part of the window that peeks the hidden sidebar while hovered.
#[derive(Clone, Copy, Debug)]
enum PeekPart {
    /// Toggle sidebar, in the leading pane header.
    Toggle,
    /// The 14px zone at the window's left edge.
    Edge,
    /// The peeked sidebar itself.
    Panel,
}

impl MainWindow {
    fn any_dialog_open(&self, cx: &App) -> bool {
        let confirms = [
            &self.leave_team_dialog,
            &self.secret_dialog,
            &self.link_join,
            &self.burn_dialog,
            &self.mark_all_dialog,
            &self.close_read_dialog,
            &self.reset_dialog,
            &self.move_thread_dialog,
        ];
        self.view_dialogs(cx)
            .iter()
            .any(|dialog| dialog.handle.is_open())
            || self.messaging_help.read(cx).handle.is_open()
            || self.categories.read(cx).is_open()
            || self.profile_editor.read(cx).is_open()
            || self.security.read(cx).is_open()
            || self.emoji_manager.read(cx).is_open()
            || self.crash_prompt.read(cx).is_open()
            || confirms.into_iter().any(DialogHandle::is_open)
    }

    fn render_dialogs(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let views = self.view_dialogs(cx);
        div()
            .children(views.map(|dialog| dialog.render(window, cx)))
            .child(crate::messaging_help::help_dialog(
                &self.messaging_help,
                window,
                cx,
            ))
            .child(self.leave_team_dialog(window, cx))
            .child(self.banner_secret_dialog(window, cx))
            .child(self.categories.clone())
            .child(self.profile_editor.clone())
            .child(self.security.clone())
            .child(self.emoji_manager.clone())
            .child(self.link_join_dialog(window, cx))
            .child(self.burn_dialog(window, cx))
            .child(self.mark_all_dialog(window, cx))
            .child(self.close_read_dialog(window, cx))
            .child(self.reset_status_dialog(window, cx))
            .child(self.crash_prompt.clone())
            .child(self.move_thread_dialog(window, cx))
            .into_any_element()
    }
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::drew(crate::perf::Drawn::Window);
        crate::decoded_images::frame_drawn(window, cx);
        let reduce_motion = settings::get(cx).reduce_motion;
        style::set_reduced_motion(reduce_motion, cx);
        let theme = UiTheme::read(cx).clone();
        let prefs = settings::get(cx);
        let right = (self.right_pane_open
            && !self.right_pane_expanded()
            && !self.threads_open
            && !self.drafts_open)
            .then_some(prefs.right_pane_width);
        let split = self.shown_split().is_some() && !self.right_pane_expanded();
        let width = f32::from(chrome::content_width(window));
        let fit = |pinned| {
            Layout::fit(
                width,
                theme.text_scale,
                prefs.sidebar_width,
                pinned,
                right,
                split,
            )
        };
        let mut layout = fit(self.sidebar_visible);
        // A right pane that can't dock beside the pinned sidebar but can
        // without it: the sidebar steps aside into its peek instead of the
        // pane covering all but a sliver of the channel (#2161).
        if right.is_none() {
            self.keep_sidebar = false;
        }
        self.sidebar_aside = self.sidebar_visible
            && !self.keep_sidebar
            && !layout.docked
            && !layout.sidebar_drawer
            && fit(false).docked;
        if self.sidebar_aside {
            layout = fit(false);
        }
        // A channel or thread opened, left, or folded out of sight: its
        // draft mark follows what this frame draws.
        let shown = self.shown_drafts(layout.split, cx);
        if shown != self.shown_drafts {
            self.shown_drafts = shown;
            self.refresh_drafts(cx);
        }
        // A thread that came into view is read, however it did: picked,
        // uncovered, or with the window's focus.
        if self.seen_thread(window, cx) != self.thread_seen {
            cx.defer_in(window, |this, window, cx| this.see_thread(window, cx));
        }
        let sidebar_width = px(layout.sidebar);
        self.sync_drawers(layout, window, cx);
        // What the channel counts as seen while the user writes follows what
        // marks it read (#2006).
        let in_view = self
            .shown_channel(cx)
            .is_some_and(|id| self.seen(&id, window, cx).shows_channel());
        if self.channel.read(cx).in_view() != in_view {
            self.channel.update(cx, |view, _| view.set_in_view(in_view));
        }
        // A drawer or dialog closed over unread posts: they are seen now.
        let covered = self.transcript_covered(cx);
        if std::mem::replace(&mut self.was_covered, covered) && !covered {
            self.view_later(window, cx);
        }
        self.file_preview
            .update(cx, |preview, cx| preview.open_pending(window, cx));
        // Only the topmost visible row shares the macOS window controls.
        let mut inset = traffic_light_inset(window);
        let (announcement, sharing, banner) = if self.login.is_none() {
            (
                self.announcement_banner(&mut inset, cx),
                self.sharing_banner(&mut inset, cx),
                self.connection_banner(&mut inset, window, cx),
            )
        } else {
            (None, None, None)
        };
        let narrow_sidebar = layout.sidebar_drawer;
        self.sync_chrome(layout, inset, cx);
        self.expect_channel_width(layout, cx);
        self.sync_title(window, cx);
        let content = self.content(layout, cx);
        let frame = if self.sidebar_shown() && !narrow_sidebar {
            Resizable::new("main.sidebar-split", "Resize sidebar", sidebar_width)
                .first(
                    div()
                        .size_full()
                        .child(cached_pane(&self.sidebar))
                        .children(crate::calls::bar(cx)),
                )
                .second(content)
                .first_limits(PaneLimits::new(px(SIDEBAR_MIN), px(SIDEBAR_MAX)))
                .second_limits(PaneLimits::new(px(layout.body_min), px(100_000.)))
                .on_resize(move |width: &Pixels, _, cx| {
                    let width = f32::from(*width);
                    settings::change(cx, |s| s.sidebar_width = width);
                })
                .into_any_element()
        } else {
            content
        };
        // The header of the first pane has the call while no sidebar does.
        let hidden = !self.sidebar_shown() || narrow_sidebar;
        let room = self.call_room(layout, cx).filter(|_| hidden);
        let pill = room.and_then(|room| crate::calls::pill(!room, cx));
        let peek = self.sidebar_peek_overlay(narrow_sidebar, sidebar_width, window, cx);
        let switcher_element = self.switcher.update(cx, |switcher, cx| {
            switcher.element(window, cx).into_any_element()
        });
        let palette_element = self.palette.update(cx, |palette, cx| {
            palette.element(window, cx).into_any_element()
        });
        let root = div()
            .key_context(self.key_context(cx))
            .track_focus(&self.focus)
            .map(|root| Self::on_server_actions(root, cx))
            .map(|root| Self::on_team_actions(root, cx))
            .map(|root| Self::on_split_actions(root, cx))
            .on_action(cx.listener(Self::start_or_join_call))
            .on_action(cx.listener(|this, _: &actions::ReopenThread, window, cx| {
                this.reopen_thread(window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &actions::ToggleFocusMode, window, cx| {
                    this.toggle_focus_mode(window, cx)
                }),
            )
            .on_action(cx.listener(move |this, _: &ToggleSidebar, _, cx| {
                // Bringing a part back by hand ends focus mode.
                this.focus_saved = None;
                if narrow_sidebar {
                    this.sidebar_drawer_open = !this.sidebar_drawer_open;
                } else if this.sidebar_aside {
                    // Asked back while it stepped aside: it stays, and the
                    // right pane goes back to a drawer.
                    this.keep_sidebar = true;
                } else {
                    this.sidebar_visible = !this.sidebar_visible;
                }
                // Clicking the toggle while peeking pins the sidebar.
                this.end_peek();
                cx.notify();
            }))
            .on_action(
                cx.listener(|this, _: &crate::profile::EditProfile, window, cx| {
                    this.edit_profile(window, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &crate::profile::SetStatus, window, cx| {
                    this.account
                        .update(cx, |account, cx| account.open_status(window, cx))
                }),
            )
            .on_action(cx.listener(|this, _: &crate::chrome::PeekSidebar, _, cx| {
                this.peek_hover(PeekPart::Toggle, true, cx)
            }))
            .on_action(
                cx.listener(|this, _: &crate::chrome::UnpeekSidebar, _, cx| {
                    this.peek_hover(PeekPart::Toggle, false, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| this.zoom(Some(ZOOM_STEP), cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| this.zoom(Some(-ZOOM_STEP), cx)))
            .on_action(cx.listener(|this, _: &ResetZoom, _, cx| this.zoom(None, cx)))
            .on_action(|_: &crate::actions::ToggleFullScreen, window, _| window.toggle_fullscreen())
            .on_action(|_: &crate::actions::ToggleDarkMode, _, cx| crate::toggle_dark_mode(cx))
            .on_action(cx.listener(|this, _: &ShowAbout, window, cx| {
                let app = crate::about::AppAbout::current(cx);
                let servers = this.about_servers(cx);
                this.about
                    .update(cx, |about, cx| about.open(app, servers, window, cx));
            }))
            .on_action(
                cx.listener(|this, _: &crate::welcome::ShowWelcome, window, cx| {
                    this.welcome
                        .update(cx, |welcome, cx| welcome.open(window, cx));
                }),
            )
            .on_action(cx.listener(
                |this, _: &crate::messaging_help::ShowMessagingHelp, window, cx| {
                    this.messaging_help.update(cx, |help, cx| {
                        help.open(crate::messaging_help::Page::default(), window, cx)
                    });
                },
            ))
            .on_action(cx.listener(|this, _: &ShowShortcuts, window, cx| {
                this.open_settings(settings_pages::Section::Keyboard, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &HistoryBack, window, cx| this.go_history(-1, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &HistoryForward, window, cx| this.go_history(1, window, cx)),
            )
            // The mouse's back and forward buttons step through the same
            // history, as in a browser.
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, window, cx| this.go_history(-1, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|this, _, window, cx| this.go_history(1, window, cx)),
            )
            .on_action(cx.listener(|this, _: &PreviousChannel, window, cx| {
                this.step_channel(Step::Previous, window, cx)
            }))
            .on_action(cx.listener(|this, _: &NextChannel, window, cx| {
                this.step_channel(Step::Next, window, cx)
            }))
            .on_action(cx.listener(|this, _: &PreviousUnreadChannel, window, cx| {
                this.step_unread(Step::Previous, window, cx)
            }))
            .on_action(cx.listener(|this, _: &NextUnreadChannel, window, cx| {
                this.step_unread(Step::Next, window, cx)
            }))
            // File > Upload files with focus outside both composers goes
            // to the channel's; each composer answers it first itself.
            .on_action(cx.listener(|this, _: &UploadFiles, window, cx| {
                this.channel
                    .update(cx, |view, cx| view.choose_files(window, cx))
            }))
            .on_action(cx.listener(|this, _: &UnreadsFilter, _, cx| {
                this.sidebar
                    .update(cx, |sidebar, cx| sidebar.toggle_unreads(cx))
            }))
            .on_action(cx.listener(|this, _: &MarkChannelRead, window, cx| {
                let triaging = this.triaging.is_some() && this.triaging == this.selected_channel;
                if this.mark_channel_read(cx) && triaging {
                    this.step_unread(Step::Next, window, cx);
                }
            }))
            .on_action(
                cx.listener(|this, _: &MarkAllRead, window, cx| this.ask_mark_all_read(window, cx)),
            )
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                this.open_settings(settings_pages::Section::General, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &crate::menu::SignOut, window, cx| this.sign_out(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &crate::menu::CheckForUpdates, window, cx| {
                    this.updater
                        .update(cx, |updater, cx| updater.check_now(window, cx))
                }),
            )
            .on_action(
                cx.listener(|this, _: &QuickSwitcher, window, cx| this.open_switcher(window, cx)),
            )
            .on_action(cx.listener(|this, _: &CommandPalette, window, cx| {
                let (first, mut groups) = this.palette_groups(window, cx);
                groups.extend(this.app_commands(cx));
                this.palette
                    .update(cx, |palette, cx| palette.open(first, groups, window, cx))
            }))
            .on_action(cx.listener(|this, _: &ToggleRightPane, window, cx| {
                this.focus_saved = None;
                if this.threads_open {
                    this.close_thread_detail(window, cx);
                } else {
                    if this.right_pane_open && this.right_pane_focused(window, cx) {
                        this.focus_beside_right_pane(window, cx);
                    }
                    this.right_pane_open = !this.right_pane_open;
                    cx.notify();
                }
            }))
            .on_action(
                cx.listener(|this, _: &ExpandRightPane, _, cx| this.toggle_right_pane_expanded(cx)),
            )
            // With focus outside the channel, as after a click on a header
            // button; the channel's own handler is the same.
            .on_action(cx.listener(|this, _: &ReactToLastMessage, _, cx| {
                this.channel
                    .update(cx, |channel, cx| channel.react_to_last_message(cx))
            }))
            .on_action(cx.listener(|this, _: &actions::GoToMyLastMessage, _, cx| {
                this.channel
                    .update(cx, |channel, cx| channel.go_to_my_last_message(cx))
            }))
            .on_action(cx.listener(|this, _: &actions::JumpToNewMessages, _, cx| {
                this.channel
                    .update(cx, |channel, cx| channel.jump_to_new_messages(cx))
            }))
            .on_key_down(cx.listener(Self::type_to_composer))
            .on_action(cx.listener(|this, _: &ChannelInfo, _, cx| this.show_channel_info(cx)))
            .on_action(cx.listener(|_, _: &actions::CloseWindow, window, cx| {
                // Elsewhere the app-wide handler closes the window.
                if !crate::keep_running_on_close(window, cx) {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &OpenInNewWindow, window, cx| {
                this.open_in_new_window(window, cx)
            }))
            .on_action(cx.listener(|this, _: &RecentMentions, _, cx| this.show_mentions(cx)))
            .on_action(cx.listener(|this, _: &AllUnreads, _, cx| this.show_unreads(cx)))
            .on_action(cx.listener(|this, _: &SavedMessages, _, cx| this.show_saved(cx)))
            .on_action(cx.listener(|this, _: &actions::GoToThreads, _, cx| this.show_threads(cx)))
            .on_action(cx.listener(|this, _: &actions::GoToDrafts, _, cx| this.show_drafts(cx)))
            .on_action(cx.listener(|this, _: &actions::GoToMentions, _, cx| this.show_mentions(cx)))
            .on_action(cx.listener(|this, _: &actions::GoToSaved, _, cx| this.show_saved(cx)))
            .on_action(cx.listener(|this, _: &actions::GoToUnreads, _, cx| this.show_unreads(cx)))
            .on_action(
                cx.listener(|this, _: &crate::actions::NoteToSelf, window, cx| {
                    if let Some(live) = &this.live {
                        let max = live.max_post_size();
                        this.self_note
                            .update(cx, |note, cx| note.open(max, window, cx));
                    }
                }),
            )
            .on_action(
                cx.listener(|this, _: &DirectMessagesMenu, window, cx| {
                    this.new_message(window, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &BrowseChannels, window, cx| {
                    this.browse_channels(window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &CreateChannel, window, cx| {
                this.open_create_channel(window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &Search, window, cx| this.search("".into(), window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &FocusSearch, window, cx| this.focus_search(window, cx)),
            )
            // From anywhere outside the channel view, such as the sidebar
            // or right after sign-in.
            // From the channel view this never arrives: it opens its own.
            .on_action(cx.listener(|this, _: &actions::FindInChannel, window, cx| {
                this.find_in_pane(window, cx)
            }))
            .on_action(cx.listener(|this, _: &FocusComposer, window, cx| {
                this.focus_composer_in_pane(window, cx)
            }))
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(theme.colors.background)
            .text_color(theme.colors.foreground)
            .font_family(theme.fonts.body.clone())
            .type_style(style::UI, &theme)
            .color_emoji()
            // On a phone the content stays clear of the status bar, the
            // notch, the home indicator and the keyboard.
            .when(gpui_kit::is_mobile(), |root| {
                let insets = window.insets().effective();
                root.pt(insets.top)
                    .pr(insets.right)
                    .pb(insets.bottom)
                    .pl(insets.left)
                    .child(touch::long_press_as_right_click())
                    // The back swipe from the screen's edge closes the page
                    // on top: the right pane, then the channel back to the
                    // sidebar.
                    .child(touch::back_swipe(cx.entity().downgrade(), |this, cx| {
                        if this.login.is_some() {
                            return;
                        }
                        if this.right_pane_open {
                            this.right_pane_open = false;
                        } else {
                            this.sidebar_drawer_open = true;
                        }
                        cx.notify();
                    }))
            })
            .child(idle::pointer_input({
                let this = cx.entity().downgrade();
                let presence = self.presence.clone();
                move |cx| Self::input_seen(&this, &presence, cx)
            }))
            // Signed in, the sidebar and the pane headers are the window's
            // top edge (spec §1); the sign-in card keeps a bar for the
            // window controls, which a phone has none of.
            .children((self.login.is_some() && !gpui_kit::is_mobile()).then(|| self.title_bar()))
            .children(announcement)
            .children(sharing)
            .children(banner)
            .child(match &self.login {
                None if self.mfa_setup => self.mfa_setup_page(cx),
                None if self.terms.is_some() => self
                    .terms_page(cx)
                    .unwrap_or_else(|| div().into_any_element()),
                Some(login) => div()
                    .fill_h()
                    .w_full()
                    .child(login.clone())
                    .into_any_element(),
                // One selection root over the sidebar, channel and
                // right pane, so a drag can select text across messages and
                // Cmd/Ctrl+C copies it in reading order (PLAN §4.2).
                None => div()
                    .fill_h()
                    .w_full()
                    .relative()
                    // A phone's toasts all have their place already.
                    .when(
                        (crate::calls::AVAILABLE || crate::preview::call())
                            && !gpui_kit::is_mobile(),
                        |content| {
                            let top = self.toasts_top.clone();
                            content.on_prepaint(toasts_below_header(&self.toasts, top, &theme))
                        },
                    )
                    .child(
                        selection_root("window.selection")
                            .flex()
                            .child(div().fill_w().h_full().child(frame)),
                    )
                    .children(pill)
                    .children(peek)
                    .into_any_element(),
            })
            .child(self.right_drawer(layout.panel))
            .child(self.sidebar_drawer(layout.sidebar, cx))
            .child(self.settings_dialog(window, cx))
            .child({
                let was_open = self.any_dialog_open(cx);
                DialogLayer::cached(
                    &mut self.dialogs,
                    cx,
                    was_open,
                    Self::any_dialog_open,
                    Self::render_dialogs,
                )
            })
            .child(self.interactive_dialog.clone())
            .child(switcher_element)
            .child(palette_element)
            .children(
                self.recent_dialog
                    .as_ref()
                    .map(|(dialog, _)| dialog.clone()),
            )
            .child(self.toasts.clone())
            .child(selection_scope::outside_panes());
        chrome::window_frame(root)
    }
}

/// `view` filling its pane, drawn again only when it changes: scrolling or
/// hovering the channel then leaves the sidebar's and the right pane's
/// layout and paint as they were. On the web every frame costs several times
/// what it does natively, and these panes were about a fifth of a scroll
/// frame. Theme and zoom changes refresh the window (`apply_theme`). The
/// split's second pane, Threads and Drafts are drawn this way too, so a
/// keystroke or scroll in one pane does not rebuild the others (#672).
/// Drawing the channel every frame instead (#819) made about twice as many
/// keys take over 100 ms to show on the web on a Mac (#818). Each pane
/// keeps a text selection to itself ([`crate::selection_scope`]).
pub(crate) fn cached_pane<V: Render>(view: &Entity<V>) -> AnyElement {
    selection_scope::pane(
        view,
        view.clone()
            .cached(gpui_kit::StyleRefinement::default().size_full())
            .into_any_element(),
    )
}

/// Keeps notices at the top of the window under the headers, which start
/// below the banners, so that they never cover the window's buttons and what
/// drags it.
fn toasts_below_header(
    toasts: &Entity<ToastState>,
    known: Rc<Cell<Pixels>>,
    theme: &UiTheme,
) -> impl FnOnce(gpui_kit::Bounds<Pixels>, &mut Window, &mut App) + use<> {
    let toasts = toasts.downgrade();
    let (header, gap) = (scaled(theme, metrics::HEADER_HEIGHT), theme.space(2.));
    move |content, window, cx| {
        let (side, top) = (gap * 2., content.top() + header + gap);
        if known.replace(top) == top {
            return;
        }
        window.defer(cx, move |_, cx| {
            toasts
                .update(cx, |toasts, cx| {
                    toasts.set_placement_inset(ToastPlacement::TopCenter, side, top, cx);
                })
                .ok();
        });
    }
}

/// Opens or closes `handle` to match `wanted`, remembering in `shown`
/// whether this code opened it. Returns true when the drawer was dismissed
/// on its own (Escape, the backdrop) while still wanted, so the caller can
/// clear the state that wanted it.
fn sync_drawer(
    handle: &DrawerHandle,
    shown: &mut bool,
    wanted: bool,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    if wanted && !*shown {
        handle.open(window, cx);
        *shown = true;
    } else if wanted && !handle.is_open() {
        *shown = false;
        return true;
    } else if !wanted && *shown {
        handle.close(window, cx);
        *shown = false;
    }
    false
}

/// Whether "Save file" on `file_id` has to download it, without opening it
/// then. One saved already shows in its folder instead.
pub(crate) fn starts_save(file_id: &SharedString, cx: &mut App) -> bool {
    use crate::attachments::{Downloads, FileDownload, QuietDownloads};
    match Downloads::get(cx, file_id) {
        Some(FileDownload::Downloading { .. }) => false,
        Some(FileDownload::Saved(path)) if path.exists() => {
            cx.reveal_path(&path.clone());
            false
        }
        _ => {
            QuietDownloads::mark(cx, file_id.clone());
            true
        }
    }
}

/// Where downloads go: the chosen folder, else the system's Downloads
/// folder, else home, else the temporary folder.
pub(crate) fn download_folder(chosen: Option<PathBuf>) -> PathBuf {
    chosen
        .or_else(dirs::download_dir)
        .or_else(dirs::home_dir)
        .unwrap_or_else(fallback_folder)
}

/// Opens a saved file in its app when it is a kind that only shows
/// content; anything else, such as a program or a script, is shown in its
/// folder for the user to decide (PLAN §4.6 Files).
pub(crate) fn open_download(path: &Path, cx: &mut App) {
    if opens_safely(path) {
        cx.open_with_system(path);
    } else {
        cx.reveal_path(path);
    }
}

/// Whether a file of this kind is safe to open without asking.
fn opens_safely(path: &Path) -> bool {
    const SAFE: &[&str] = &[
        "png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "heic", "pdf", "txt", "md", "csv",
        "json", "log", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "odt", "ods", "odp", "rtf",
        "mp3", "m4a", "wav", "ogg", "mp4", "mov", "webm", "zip",
    ];
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| SAFE.contains(&extension.to_ascii_lowercase().as_str()))
}

/// Where a download goes when the OS names no folder: the temporary folder
/// on the desktop. In the browser, which picks the folder itself, only the
/// file name is used.
fn fallback_folder() -> PathBuf {
    #[cfg(target_family = "wasm")]
    return PathBuf::new();
    #[cfg(not(target_family = "wasm"))]
    std::env::temp_dir()
}

/// What to put back once the message `post` is saved again: its note and
/// do-by date, under their [`user_notes`] keys, and its done mark.
struct Resaving {
    post: String,
    notes: Vec<(String, String)>,
    done: bool,
}

/// The list an Undo toast puts a message back on (#1572).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Listing {
    Saved,
    Pinned,
}

/// The people in `ids` who can be mentioned: not the user, a bot or
/// someone deactivated.
fn others<'a>(live: &'a Live, ids: &'a [SharedString]) -> impl Iterator<Item = &'a User> {
    ids.iter()
        .filter(|id| id.as_ref() != live.my_id())
        .filter_map(|id| live.user(id))
        .filter(|user| !user.is_bot && user.delete_at == 0)
}

/// "@ada @grace" for the people in `ids` who can be mentioned; at most 20,
/// below the size that asks before notifying many people. `None` when
/// nobody is left.
pub(crate) fn thread_mentions(live: &Live, ids: &[SharedString]) -> Option<(String, bool)> {
    const MAX: usize = 20;
    let names: Vec<String> = others(live, ids)
        .map(|user| format!("@{}", user.username))
        .collect();
    let cut = names.len() > MAX;
    (!names.is_empty()).then(|| (names[..names.len().min(MAX)].join(" "), cut))
}

/// The usernames of `ids` for a mention list (#1751), without the user,
/// bots and deactivated people, at most a list's worth, and whether
/// some were left out for room.
pub(crate) fn list_people(live: &Live, ids: &[SharedString]) -> (Vec<String>, bool) {
    let mut names: Vec<String> = Vec::new();
    for user in others(live, ids) {
        let name = user.username.to_lowercase();
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let cut = names.len() > MENTION_LIST_PEOPLE_MAX;
    names.truncate(MENTION_LIST_PEOPLE_MAX);
    (names, cut)
}

/// The e-mail addresses of `ids` for a thread's "Copy e-mail addresses"
/// (#1719), without the user, bots and deactivated people, and how many
/// people's addresses the server kept back.
pub(crate) fn thread_emails(live: &Live, ids: &[SharedString]) -> (Vec<String>, usize) {
    let mut addresses = Vec::new();
    let mut hidden = 0;
    for user in others(live, ids) {
        if user.email.trim().is_empty() {
            hidden += 1;
        } else if !addresses.contains(&user.email) {
            addresses.push(user.email.clone());
        }
    }
    (addresses, hidden)
}

/// What "Copy e-mail addresses" says once it has copied, or could not.
pub(crate) fn thread_emails_notice(
    (addresses, hidden): &(Vec<String>, usize),
    partial: bool,
) -> SharedString {
    if addresses.is_empty() {
        t!("notice-thread-emails-none")
    } else if *hidden > 0 {
        t!(
            "notice-thread-emails-some",
            count = addresses.len(),
            hidden = *hidden
        )
    } else if partial {
        t!("notice-thread-emails-loaded", count = addresses.len())
    } else {
        t!("notice-thread-emails", count = addresses.len())
    }
}

/// `from:` the user's username, and `in:` the channel when given.
pub(crate) fn mine_query(live: &Live, channel: Option<&SharedString>) -> Option<String> {
    let me = live.me_user()?;
    let scope = match channel {
        Some(channel) => {
            // A pop-out's channel may be on another team.
            let row = live.row_on_any_team(channel).0?;
            search_scope(row.kind, row.handle?)?
        }
        None => String::new(),
    };
    Some(format!("from:{} {scope}", me.username).trim().to_string()) // i18n-ignore
}

/// `"@username"` and `in:` the channel (#1725): the user's direct
/// mentions there.
pub(crate) fn mentions_query(live: &Live, channel: &SharedString) -> Option<String> {
    let me = live.me_user()?;
    // A pop-out's channel may be on another team.
    let row = live.row_on_any_team(channel).0?;
    let scope = search_scope(row.kind, row.handle?)?;
    Some(format!("\"@{}\" {scope}", me.username).trim().to_string()) // i18n-ignore
}

/// The most channels "Search in this category" names (#1759).
const CATEGORY_SEARCH_MAX: usize = 20;

/// What "Search in this channel" types for a channel of `kind` with the
/// URL name (or, for a direct message, the username) `handle`.
fn search_scope(kind: crate::sidebar::ChannelKind, handle: SharedString) -> Option<String> {
    use crate::sidebar::ChannelKind;
    match kind {
        ChannelKind::Public | ChannelKind::Private => Some(format!("in:{handle} ")),
        ChannelKind::Direct { .. } => Some(format!("in:@{handle} ")),
        _ => None,
    }
}

/// Puts `thread` first in `recent`, once, keeping ten (#1632). A thread
/// opened again keeps the words it was found by when this time has none.
fn remember_thread(recent: &mut Vec<RecentThread>, mut thread: RecentThread) {
    if let Some(at) = recent.iter().position(|seen| seen.root == thread.root) {
        let seen = recent.remove(at);
        if thread.excerpt.is_empty() {
            thread.excerpt = seen.excerpt;
        }
    }
    recent.insert(0, thread);
    recent.truncate(10);
}

/// A thread root's first line, plain and short, for finding it again
/// (#1636).
fn thread_excerpt(body: &str) -> SharedString {
    let plain = channel::plain_text(body);
    let line = plain
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    let mut excerpt: String = line.chars().take(80).collect();
    if line.chars().count() > 80 {
        excerpt = format!("{}…", excerpt.trim_end()); // i18n-ignore
    }
    excerpt.into()
}

/// The search terms for the week `weeks_back` weeks before the one
/// holding `today`, weeks starting `first_day` days after Sunday (#1777).
/// Search's `after:` and `before:` leave their own day out.
fn week_range(today: jiff::civil::Date, first_day: u8, weeks_back: i64) -> Option<String> {
    let since_start =
        (today.weekday().to_sunday_zero_offset() as i64 - first_day as i64).rem_euclid(7);
    let start = today
        .checked_sub(Span::new().days(since_start + 7 * weeks_back))
        .ok()?;
    let after = start.checked_sub(Span::new().days(1)).ok()?;
    if weeks_back == 0 {
        return Some(format!("after:{after}")); // i18n-ignore
    }
    let before = start.checked_add(Span::new().days(7)).ok()?;
    Some(format!("after:{after} before:{before}")) // i18n-ignore
}

/// The connection banner's grace: a connection lost for a moment
/// shows nothing, a real outage shows after a few seconds, and once open the
/// banner never flashes.
#[cfg(test)]
mod banner_tests {
    use super::{ConnectionState, MainWindow};
    use gpui_kit::{Entity, VisualTestContext, px};
    use std::time::Duration;

    fn window(cx: &mut gpui_kit::TestAppContext) -> (Entity<MainWindow>, &mut VisualTestContext) {
        cx.update(crate::test_support::init);
        let (main, cx) = cx.add_window_view(MainWindow::new);
        cx.run_until_parked();
        cx.update(|_, cx| {
            main.update(cx, |main, cx| {
                main.login = None;
                cx.notify();
            })
        });
        assert!(!shown(cx), "no banner while online");
        (main, cx)
    }

    /// Whether this frame paints any of the banner.
    fn shown(cx: &mut VisualTestContext) -> bool {
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.debug_bounds("connection-banner")
            .is_some_and(|bounds| bounds.size.height > px(0.))
    }

    fn set(main: &Entity<MainWindow>, state: ConnectionState, cx: &mut VisualTestContext) {
        cx.update(|_, cx| main.update(cx, |main, cx| main.set_connection(state, cx)));
        cx.run_until_parked();
    }

    /// Whether the banner is open (sliding in or shown). The slide itself
    /// runs on the frame clock, which tests don't advance, so an open banner
    /// is checked here and a closed one in the frames too.
    fn open(main: &Entity<MainWindow>, cx: &mut VisualTestContext) -> bool {
        cx.update(|_, cx| main.read(cx).banner != ConnectionState::Online)
    }

    /// Lets `ms` pass in 100ms steps, drawing a frame at each and asserting
    /// whether the banner is open; a closed one paints nothing at all.
    fn frames(
        main: &Entity<MainWindow>,
        cx: &mut VisualTestContext,
        ms: u64,
        expect: bool,
        what: &str,
    ) {
        for step in 0..ms / 100 {
            cx.executor().advance_clock(Duration::from_millis(100));
            cx.run_until_parked();
            let at = (step + 1) * 100;
            assert_eq!(open(main, cx), expect, "{what}, at {at}ms");
            if !expect {
                assert!(!shown(cx), "{what}: painted at {at}ms");
            }
        }
    }

    const RECONNECTING: ConnectionState = ConnectionState::Reconnecting { attempt: 1 };

    #[gpui_kit::test]
    fn a_reconnect_within_the_grace_shows_nothing(cx: &mut gpui_kit::TestAppContext) {
        let (main, cx) = window(cx);
        set(&main, RECONNECTING, cx);
        frames(&main, cx, 1200, false, "reconnecting");
        // A second attempt keeps counting from the first loss.
        set(&main, ConnectionState::Reconnecting { attempt: 2 }, cx);
        frames(&main, cx, 2500, false, "still reconnecting");
        set(&main, ConnectionState::Online, cx);
        frames(&main, cx, 6000, false, "back online");
    }

    #[gpui_kit::test]
    fn a_longer_outage_shows_after_the_grace(cx: &mut gpui_kit::TestAppContext) {
        let (main, cx) = window(cx);
        set(&main, RECONNECTING, cx);
        frames(&main, cx, 4900, false, "within the grace");
        frames(&main, cx, 200, true, "past the grace");
        set(&main, ConnectionState::Reconnecting { attempt: 3 }, cx);
        assert_eq!(
            cx.update(|_, cx| main.read(cx).banner.clone()),
            ConnectionState::Reconnecting { attempt: 3 },
            "the open banner follows the attempts at once"
        );
        set(&main, ConnectionState::Online, cx);
        frames(&main, cx, 800, true, "back, but open less than a second");
        cx.executor().advance_clock(Duration::from_millis(500));
        cx.run_until_parked();
        frames(&main, cx, 300, false, "it slid away");
    }

    #[gpui_kit::test]
    fn offline_after_a_while_reconnecting_shows_at_once(cx: &mut gpui_kit::TestAppContext) {
        let (main, cx) = window(cx);
        set(&main, RECONNECTING, cx);
        frames(&main, cx, 2000, false, "reconnecting");
        set(&main, ConnectionState::Offline, cx);
        assert!(
            open(&main, cx),
            "lost for longer than offline's grace already"
        );
    }

    #[gpui_kit::test]
    fn retry_now_shows_the_attempt_at_once(cx: &mut gpui_kit::TestAppContext) {
        let (main, cx) = window(cx);
        set(&main, ConnectionState::Offline, cx);
        frames(&main, cx, 1400, false, "offline, within its grace");
        frames(&main, cx, 200, true, "offline");
        // Retry now's handler: the button is in the strip, which the test
        // clock never slides open far enough to paint.
        cx.update(|_, cx| main.update(cx, |main, cx| main.retry_connection(cx)));
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| main.read(cx).banner.clone()),
            RECONNECTING
        );
    }

    /// The web demo's strip, with Connect your server (the way out of the
    /// demo). The demo sets its state itself rather than through
    /// `set_connection` (`start_demo` and `sign_out` call these), and its strip
    /// still opens at once; leaving the demo closes it.
    #[gpui_kit::test]
    fn the_demo_shows_its_banner_at_once(cx: &mut gpui_kit::TestAppContext) {
        let (main, cx) = window(cx);
        cx.update(|_, cx| main.update(cx, |main, cx| main.show_demo_banner(cx)));
        cx.run_until_parked();
        assert_eq!(
            cx.update(|_, cx| main.read(cx).banner.clone()),
            ConnectionState::Demo,
            "no grace for the demo"
        );
        let (text, _) = super::banner_text(&ConnectionState::Demo).unwrap();
        assert!(text.starts_with("This is a demo workspace"));

        cx.update(|_, cx| main.update(cx, |main, cx| main.leave_demo(cx)));
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(1100));
        cx.run_until_parked();
        assert!(!open(&main, cx), "left the demo");
    }

    #[gpui_kit::test]
    fn flapping_never_flashes_the_banner(cx: &mut gpui_kit::TestAppContext) {
        let (main, cx) = window(cx);
        // Lost and back every 800ms: the connection works in between, and
        // no loss lasts the grace.
        for _ in 0..8 {
            set(&main, RECONNECTING, cx);
            frames(&main, cx, 800, false, "a short loss");
            set(&main, ConnectionState::Online, cx);
            frames(&main, cx, 200, false, "back");
        }
        // Once open, a quick reconnect and loss keep it open; it closes no
        // sooner than a second after it opened.
        set(&main, RECONNECTING, cx);
        frames(&main, cx, 4900, false, "within the grace");
        frames(&main, cx, 100, true, "open");
        set(&main, ConnectionState::Online, cx);
        frames(&main, cx, 300, true, "back, but only just open");
        set(&main, RECONNECTING, cx);
        frames(&main, cx, 300, true, "lost again");
        set(&main, ConnectionState::Online, cx);
        frames(&main, cx, 300, true, "back, within its second");
        cx.executor().advance_clock(Duration::from_millis(1000));
        cx.run_until_parked();
        frames(&main, cx, 500, false, "closed");
    }
}

/// What became of a link the window opened (#2458).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LinkOutcome {
    /// Something opened here, or sync is finding it.
    Here,
    /// It waits for the server's teams.
    Waiting,
    /// Another app opens it, and said so.
    Elsewhere,
    /// Nothing to open, as expected: a mention, an emoji.
    Nothing,
    /// Matty could not open what the link named, and why.
    Dropped(&'static str),
}

/// The one line for a link the system or the server handed over, written
/// once the window knows what became of it; `on` names a saved server.
fn link_line(url: &str, outcome: LinkOutcome, on: &str) {
    match outcome {
        LinkOutcome::Here => tracing::info!(
            link = %crate::deeplink::redacted(url),
            "opening a link in Matty{}",
            on
        ),
        LinkOutcome::Dropped(why) => tracing::warn!(
            link = %crate::deeplink::redacted(url),
            why,
            "a link opened nothing"
        ),
        LinkOutcome::Waiting | LinkOutcome::Elsewhere | LinkOutcome::Nothing => {}
    }
}

/// The toast for a Copy image that had nothing to copy. Pop-outs show it
/// in their own stack.
pub(crate) fn copy_image_failed(
    toasts: &mut crate::ui::toast::ToastState,
    cx: &mut Context<crate::ui::toast::ToastState>,
) {
    toasts.push(
        "copy-image",
        Notice::new(crate::t!("chan-copy-image-failed")).timeout(std::time::Duration::from_secs(4)),
        cx,
    );
}
#[cfg(test)]
mod tests {
    /// matty#2005: the shown server's session expires while Add server's
    /// sign-in card is up, which holds the sign-in prompt back until the
    /// card is cancelled. Its details still leave About Matty, and an open
    /// dialog drops them at once, so Copy details cannot copy them.
    #[gpui_kit::test]
    fn an_expired_server_leaves_about_while_add_server_is_up(cx: &mut gpui_kit::TestAppContext) {
        use crate::about::{AppAbout, ServerAbout};
        cx.update(crate::test_support::init);
        let alpha = ServerAbout {
            site: "Alpha".into(),
            server: "https://alpha.example.com".into(),
            version: "10.11.4".into(),
            licensed_to: Some("Alpha Inc.".into()),
            ..ServerAbout::default()
        };
        let window = cx.add_window(super::MainWindow::new);
        window
            .update(cx, |main, window, cx| {
                // Add server's card, over the server shown.
                main.login = None;
                main.add_server(None, window, cx);
                assert!(main.login.as_ref().unwrap().read(cx).model().adding);
                cx.set_global(alpha.clone());
                main.about.update(cx, |about, cx| {
                    about.open(AppAbout::default(), vec![alpha.clone()], window, cx)
                });

                main.apply_update(
                    crate::live::Update {
                        expired: true,
                        ..Default::default()
                    },
                    window,
                    cx,
                );
                assert!(!cx.has_global::<ServerAbout>(), "the expired details stay");
                assert!(
                    main.about.read(cx).servers().is_empty(),
                    "the open dialog keeps the expired server"
                );

                // Cancelling the card asks to sign in to the expired server
                // again (#2048); About still lists no server.
                main.cancel_add_server(window, cx);
                assert!(!main.login.as_ref().unwrap().read(cx).model().adding);
                assert!(main.about_servers(cx).is_empty());
            })
            .unwrap();
    }

    #[test]
    fn weeks_start_where_preferences_say() {
        // A Wednesday.
        let today = jiff::civil::date(2026, 12, 9);
        assert_eq!(
            super::week_range(today, 1, 0).as_deref(),
            Some("after:2026-12-06")
        );
        assert_eq!(
            super::week_range(today, 0, 0).as_deref(),
            Some("after:2026-12-05")
        );
        assert_eq!(
            super::week_range(today, 1, 1).as_deref(),
            Some("after:2026-11-29 before:2026-12-07")
        );
        // On the first day itself, the week is just today.
        let monday = jiff::civil::date(2026, 12, 7);
        assert_eq!(
            super::week_range(monday, 1, 0).as_deref(),
            Some("after:2026-12-06")
        );
    }

    use std::path::Path;

    use super::{ConnectionState, Seen, banner_text, opens_safely, remember_thread};

    #[test]
    fn recent_threads_keep_the_newest_ten_once() {
        let thread = |channel: &str, root: String, excerpt: &str| crate::switcher::RecentThread {
            channel: channel.into(),
            root: root.into(),
            excerpt: excerpt.into(),
            channel_name: Default::default(),
        };
        let mut recent = Vec::new();
        for root in 0..12 {
            remember_thread(&mut recent, thread("c", root.to_string(), "words"));
        }
        remember_thread(&mut recent, thread("d", "5".into(), ""));
        assert_eq!(recent.len(), 10);
        assert_eq!(recent[0].root, "5");
        assert_eq!(recent[0].channel, "d");
        assert_eq!(recent[0].excerpt, "words", "keeps the words it had");
        assert_eq!(recent[1].root, "11");
        assert_eq!(recent.iter().filter(|seen| seen.root == "5").count(), 1);
        assert_eq!(super::thread_excerpt("**Plant** sale\nmore"), "Plant sale");
    }

    #[test]
    fn search_in_this_channel_types_its_scope() {
        use crate::sidebar::{ChannelKind, Presence};
        assert_eq!(
            super::search_scope(ChannelKind::Public, "town-square".into()).as_deref(),
            Some("in:town-square ")
        );
        assert_eq!(
            super::search_scope(
                ChannelKind::Direct {
                    presence: Presence::Offline
                },
                "ada".into()
            )
            .as_deref(),
            Some("in:@ada ")
        );
    }

    #[test]
    fn announcements_keep_their_links_and_drop_other_markup() {
        let (plain, links) = super::announcement_text(
            "**Maintenance** tonight.\nSee the [status page](https://status.example.com) or https://example.com/notes.",
        );
        assert_eq!(
            plain,
            "Maintenance tonight. See the status page or https://example.com/notes."
        );
        let shown: Vec<_> = links
            .iter()
            .map(|(range, url)| (&plain[range.clone()], url.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("status page", "https://status.example.com"),
                ("https://example.com/notes", "https://example.com/notes"),
            ]
        );
    }

    #[test]
    fn the_banner_says_what_the_connection_is_doing() {
        let say = |state| banner_text(&state).map(|(text, offline)| (text.to_string(), offline));
        assert_eq!(
            say(ConnectionState::Online),
            None,
            "nothing shows while online"
        );
        assert_eq!(
            say(ConnectionState::Reconnecting { attempt: 1 }),
            Some(("Connection lost. Reconnecting…".into(), false))
        );
        assert_eq!(
            say(ConnectionState::Reconnecting { attempt: 4 }),
            Some(("Connection lost. Reconnecting (attempt 4)…".into(), false))
        );
        let offline = "You're offline. Matty shows what it has and sends when you're back.";
        assert_eq!(
            say(ConnectionState::Offline),
            Some((offline.into(), true)),
            "only the offline banner offers Retry now"
        );
    }

    #[test]
    fn the_open_channel_counts_as_viewed_only_when_seen() {
        let seen = Seen {
            focused: true,
            channel_shown: true,
            covered: false,
            at_newest: true,
            unread: true,
            kept_unread: false,
        };
        let hidden = |change: fn(&mut Seen)| {
            let mut now = seen;
            change(&mut now);
            !now.views()
        };
        assert!(seen.views(), "focused and at the newest post");
        assert!(hidden(|seen| seen.focused = false), "unfocused");
        assert!(hidden(|seen| seen.at_newest = false), "scrolled up");
        assert!(hidden(|seen| seen.covered = true), "a drawer covers it");
        assert!(hidden(|seen| seen.channel_shown = false), "Threads is open");
        assert!(hidden(|seen| seen.unread = false), "nothing to view");
        assert!(
            hidden(|seen| seen.kept_unread = true),
            "marked unread and not left since"
        );
    }

    #[test]
    fn only_content_opens_without_asking() {
        assert!(opens_safely(Path::new("/d/menu.PNG")));
        assert!(opens_safely(Path::new("/d/notes (1).pdf")));
        assert!(!opens_safely(Path::new("/d/setup.exe")));
        assert!(!opens_safely(Path::new("/d/run.sh")));
        assert!(!opens_safely(Path::new("/d/Makefile")));
    }
}
