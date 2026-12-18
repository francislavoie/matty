//! Channels and threads in windows of their own (#222, PLAN §3 M3).
//!
//! "Open in new window" on a sidebar row, a post or the thread pane, or
//! Cmd/Ctrl+Shift+O, opens a [`PopOutView`]: the same channel view or
//! thread pane the main window uses, with its own composer, in a second
//! window. Each one follows sync through a [`Live::fork`], so it shares
//! the main window's engine, cache and connection and sees new posts,
//! edits, reactions and typing as they land.
//!
//! A pop-out's channel counts as read only while that window has focus
//! and shows its newest post, as the main window's does. A notification
//! about what a pop-out shows brings that window forward. Open pop-outs
//! are saved with their place and size and open again at launch, once
//! their server's sidebar is in.
//!
//! What only the main window can do (open a link, show a profile, the
//! pinned list or channel info, forward, leave) goes there as a
//! [`Request`].
//!
//! The same view is the second pane of split view, inside the main window
//! ([`Host::Split`]): no title bar or window of its own, and what it would
//! ask of the main window, or decide about the window, goes to that window
//! as a [`PaneEvent`] instead.

mod slash;

use std::collections::HashSet;

use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, EventEmitter, FocusHandle,
    Global, InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    Styled as _, Task, Window, WindowBounds, WindowHandle, WindowOptions, div, point, px, size,
};

use crate::actions::{self, CloseWindow};
use crate::channel::{ChannelEvent, ChannelView};
use crate::live::{ChannelUpdate, Live};
use crate::profile::UserProfile;
use crate::right_pane::{PoppedListing, RightPaneContent, RightPaneEvent, RightPaneView};
use crate::settings::{PopOutPlace, SettingsChanged, SettingsStore, WindowGeometry};
use crate::sidebar::ChannelKind;
use crate::style::{self, TypeStyleExt as _};
use crate::t;
use crate::ui::{
    markdown::selection_root,
    theme::UiTheme,
    title_bar::TitleBar,
    toast::{Notice, ToastState},
};

/// A new pop-out's size.
const DEFAULT_SIZE: (f32, f32) = (720., 760.);
/// The smallest a pop-out gets: one column of messages and a composer.
const MIN_SIZE: (f32, f32) = (400., 360.);
/// How long a pop-out waits after a post before it checks whether the
/// user saw it, as the main window does (#145).
const VIEW_DEBOUNCE: std::time::Duration = std::time::Duration::from_secs(1);

/// What a pop-out shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Channel(SharedString),
    /// The thread under `root`, in `channel`.
    Thread {
        root: SharedString,
        channel: SharedString,
    },
    /// Saved messages or Recent mentions, as the official client's
    /// right-hand side pop-out. Not reopened at launch, nor are the two
    /// below.
    Listing(PoppedListing),
    /// This channel's pinned messages.
    Pinned(SharedString),
    /// This channel's files.
    Files(SharedString),
    /// The results for this search.
    Search(SharedString),
}

/// A listing's pop-out names no channel.
static NO_CHANNEL: SharedString = SharedString::new_static("");

impl Target {
    fn channel(&self) -> &SharedString {
        match self {
            Self::Channel(channel)
            | Self::Thread { channel, .. }
            | Self::Pinned(channel)
            | Self::Files(channel) => channel,
            Self::Listing(_) | Self::Search(_) => &NO_CHANNEL,
        }
    }

    fn root(&self) -> Option<&SharedString> {
        match self {
            Self::Channel(_)
            | Self::Listing(_)
            | Self::Pinned(_)
            | Self::Files(_)
            | Self::Search(_) => None,
            Self::Thread { root, .. } => Some(root),
        }
    }

    fn of(place: &PopOutPlace) -> Self {
        match &place.root_id {
            Some(root) => Self::Thread {
                root: root.clone().into(),
                channel: place.channel_id.clone().into(),
            },
            None => Self::Channel(place.channel_id.clone().into()),
        }
    }

    /// A listing or search in a pane, rather than a channel or thread.
    fn is_listing(&self) -> bool {
        matches!(
            self,
            Self::Listing(_) | Self::Pinned(_) | Self::Files(_) | Self::Search(_)
        )
    }

    /// Whether `place` saves this target on `server`.
    fn is(&self, server: &str, place: &PopOutPlace) -> bool {
        place.server == server && Self::of(place) == *self
    }
}

/// Something a pop-out asks of the main window, for the server it shows.
#[derive(Clone, Debug)]
pub struct Request {
    pub server: String,
    pub ask: Ask,
}

#[derive(Clone, Debug)]
pub enum Ask {
    /// Show the channel, at `post` when given.
    Show {
        channel: SharedString,
        post: Option<SharedString>,
    },
    OpenLink(SharedString),
    /// The direct message with this user id.
    OpenDirect(SharedString),
    /// "Reply privately" (#1502): the author, the post and its quote.
    ReplyPrivately {
        user_id: SharedString,
        post: SharedString,
        quote: String,
    },
    /// "Continue in the channel" (#1731): the channel and the quote.
    ContinueInChannel {
        channel: SharedString,
        quote: crate::channel::QuoteCopy,
    },
    /// "Save these people as a mention list…" (#1751).
    SaveMentionList {
        name: String,
        ids: Vec<SharedString>,
        partial: bool,
    },
    ViewProfile(Box<UserProfile>),
    Pinned(SharedString),
    Info(SharedString),
    /// "Search in this channel" for this channel.
    SearchIn(SharedString),
    /// "My messages here" for this channel.
    SearchMineIn(SharedString),
    /// "Mentions of me here" for this channel (#1725).
    SearchMentionsIn(SharedString),
    /// "Threads here" for this channel (#1696).
    ThreadsIn(SharedString),
    /// "Saved here" for this channel (#1730).
    SavedIn(SharedString),
    /// "Search this day": the channel and the day.
    SearchDay(SharedString, SharedString),
    Files(SharedString),
    Forward {
        channel: SharedString,
        post: SharedString,
    },
    /// Messages picked in Select messages, to forward together (#1783).
    ForwardMany {
        channel: SharedString,
        posts: Vec<SharedString>,
    },
    Leave(SharedString),
    Archive(SharedString),
    /// Move this post's thread to another channel.
    MoveThread(SharedString),
    /// Move the user's own message to another channel (#1794).
    MoveMine(SharedString),
    /// Move the user's message into the thread above it (#1895).
    MoveIntoThread {
        post: SharedString,
        root: SharedString,
    },
    /// Reveal, burn now, or drop a burn-on-read post.
    Burn(crate::burn::BurnRequest),
    /// Offline, the user asked for this action (as sync names it).
    Offline(&'static str),
    /// A slash command for the main window: search, sign out, or a
    /// preference (#210).
    Slash(crate::slash::Request),
}

/// Where a [`PopOutView`] lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Host {
    /// A window of its own.
    Window,
    /// The second pane of the main window's split view.
    Split,
}

/// What a split pane tells the main window it sits in.
#[derive(Clone, Debug)]
pub enum PaneEvent {
    /// What a pop-out would ask of the main window.
    Ask(Ask),
    /// Open the thread under this root in the right pane.
    OpenThread(SharedString),
    /// A post landed or the list moved: check whether the channel now
    /// counts as viewed, which only the main window knows.
    CheckSeen,
    /// The header's "Swap panes".
    Swap,
    /// The header's "Close pane".
    ClosePane,
    /// Sync signed out: the pane goes, its place stays saved.
    Closed,
    /// Escape in the channel: mark it read.
    MarkRead,
}

/// Where pop-outs send their [`Request`]s; the main window subscribes.
pub struct Requests;

impl EventEmitter<Request> for Requests {}

/// The open pop-outs and what the app knows about them.
#[derive(Default)]
struct PopOuts {
    windows: Vec<WindowHandle<PopOutView>>,
    /// Pop-outs asked for whose windows have not opened yet, by server and
    /// target, so a second quick request doesn't open a second window.
    opening: Vec<(String, Target)>,
    /// Servers whose saved pop-outs opened again this run.
    restored: HashSet<String>,
    requests: Option<Entity<Requests>>,
    /// Pop-outs close with the last main window, keeping their places.
    _closed: Option<gpui_kit::Subscription>,
}

impl Global for PopOuts {}

fn pop_outs(cx: &mut App) -> &mut PopOuts {
    if !cx.has_global::<PopOuts>() {
        let closed = cx.on_window_closed(|cx, id| {
            crate::decoded_images::window_closed(id, cx);
            close_with_main_window(cx);
        });
        cx.set_global(PopOuts {
            _closed: Some(closed),
            ..PopOuts::default()
        });
    }
    cx.global_mut::<PopOuts>()
}

/// The entity the main window listens to for [`Request`]s.
pub fn requests(cx: &mut App) -> Entity<Requests> {
    if let Some(requests) = pop_outs(cx).requests.clone() {
        return requests;
    }
    let requests = cx.new(|_| Requests);
    pop_outs(cx).requests = Some(requests.clone());
    requests
}

/// The open pop-outs, each with what it shows and on which server.
/// Whether the window the user is in is a pop-out.
pub fn active(cx: &App) -> bool {
    let Some(active) = cx.active_window() else {
        return false;
    };
    cx.try_global::<PopOuts>().is_some_and(|pop_outs| {
        pop_outs
            .windows
            .iter()
            .any(|handle| AnyWindowHandle::from(*handle) == active)
    })
}

fn open_windows(cx: &App) -> Vec<(WindowHandle<PopOutView>, String, Target)> {
    let Some(pop_outs) = cx.try_global::<PopOuts>() else {
        return Vec::new();
    };
    pop_outs
        .windows
        .iter()
        .filter_map(|handle| {
            let view = handle.read(cx).ok()?;
            Some((*handle, view.server.clone(), view.target.clone()))
        })
        .collect()
}

/// Brings forward the pop-out showing `target` on `server`; `false` when
/// there is none.
fn activate(server: &str, target: &Target, cx: &mut App) -> bool {
    let Some((handle, ..)) = open_windows(cx)
        .into_iter()
        .find(|(_, shown, open)| shown == server && open == target)
    else {
        return false;
    };
    handle
        .update(cx, |_, window, _| window.activate_window())
        .is_ok()
}

/// Opens `target` in a window of its own, or brings forward the one that
/// already shows it. `live` is the main window's sync; without one only
/// the preview's fixtures can pop out.
pub fn open(live: Option<&Live>, target: Target, cx: &mut App) {
    if live.is_none() && !crate::preview::enabled() {
        return;
    }
    let server = live
        .map(|live| live.server().to_owned())
        .unwrap_or_default();
    if activate(&server, &target, cx) || is_opening(&server, &target, cx) {
        return;
    }
    let fork = live.map(Live::fork);
    cx.defer(move |cx| open_window(fork, server, target, None, cx));
}

/// Opens again the pop-outs saved for `live`'s server, once a run, when
/// its sidebar is in.
pub fn restore(live: &Live, cx: &mut App) {
    let server = live.server().to_owned();
    if !pop_outs(cx).restored.insert(server.clone()) {
        return;
    }
    let places: Vec<PopOutPlace> = SettingsStore::global(cx)
        .read(cx)
        .get()
        .popouts
        .iter()
        .filter(|place| place.server == server)
        .cloned()
        .collect();
    for place in places {
        let target = Target::of(&place);
        if activate(&server, &target, cx) {
            continue;
        }
        let fork = live.fork();
        let server = server.clone();
        cx.defer(move |cx| open_window(Some(fork), server, target, Some(place.bounds), cx));
    }
}

/// The notification policy's view of what the user sees, when a pop-out
/// has focus: its channel or thread, not the main window's.
pub fn seen_by_focused(app: matty_notify::AppState, cx: &App) -> matty_notify::AppState {
    let Some(active) = cx.active_window() else {
        return app;
    };
    let focused = open_windows(cx)
        .into_iter()
        .find(|(handle, ..)| AnyWindowHandle::from(*handle).window_id() == active.window_id());
    match focused {
        Some((_, _, target)) => matty_notify::AppState {
            focused: true,
            visible_channel: match &target {
                Target::Channel(channel) => Some(channel.to_string()),
                Target::Thread { .. }
                | Target::Listing(_)
                | Target::Pinned(_)
                | Target::Files(_)
                | Target::Search(_) => None,
            },
            visible_thread: target.root().map(ToString::to_string),
            ..app
        },
        None => app,
    }
}

/// Brings forward the pop-out a clicked notification is about: the
/// thread's window for a reply, else the channel's, at the post. `false`
/// when no pop-out shows it and the main window should.
pub fn show_notified(clicked: &matty_notify::Clicked, cx: &mut App) -> bool {
    let windows = open_windows(cx);
    let thread = windows.iter().find(|(_, _, target)| {
        !clicked.root_id.is_empty() && target.root().is_some_and(|root| *root == clicked.root_id)
    });
    let channel = windows.iter().find(|(_, _, target)| {
        matches!(target, Target::Channel(channel) if *channel == clicked.channel_id)
    });
    let Some((handle, _, target)) = thread.or(channel) else {
        return false;
    };
    let post: SharedString = match target {
        // With collapsed threads a reply is only in its thread; the
        // channel shows its root.
        Target::Channel(_) if !clicked.root_id.is_empty() => clicked.root_id.clone().into(),
        _ => clicked.post_id.clone().into(),
    };
    cx.activate(true);
    handle
        .update(cx, |view, window, cx| {
            window.activate_window();
            view.jump_to(post, cx);
        })
        .is_ok()
}

/// Closes every pop-out once no other window is left, keeping their
/// places for the next launch.
fn close_with_main_window(cx: &mut App) {
    let popped: Vec<_> = open_windows(cx)
        .into_iter()
        .map(|(handle, ..)| AnyWindowHandle::from(handle))
        .collect();
    let others = cx.windows().into_iter().any(|window| {
        popped
            .iter()
            .all(|pop| pop.window_id() != window.window_id())
    });
    if others || popped.is_empty() {
        return;
    }
    for handle in popped {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    }
}

fn window_options(saved: Option<WindowGeometry>, cx: &App) -> WindowOptions {
    let bounds = match saved {
        Some(geometry) => {
            let bounds = Bounds::new(
                point(px(geometry.x), px(geometry.y)),
                size(
                    px(geometry.width.max(MIN_SIZE.0)),
                    px(geometry.height.max(MIN_SIZE.1)),
                ),
            );
            if geometry.maximized {
                WindowBounds::Maximized(bounds)
            } else {
                WindowBounds::Windowed(bounds)
            }
        }
        None => WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(DEFAULT_SIZE.0), px(DEFAULT_SIZE.1)),
            cx,
        )),
    };
    WindowOptions {
        window_bounds: Some(bounds),
        window_min_size: Some(size(px(MIN_SIZE.0), px(MIN_SIZE.1))),
        app_id: Some(crate::APP_ID.into()),
        ..style::title_bar_window_options()
    }
}

fn open_window(
    live: Option<(Live, async_channel::Receiver<matty_sync::ChangeSet>)>,
    server: String,
    target: Target,
    saved: Option<WindowGeometry>,
    cx: &mut App,
) {
    let options = window_options(saved, cx);
    let shown = target.clone();
    let request = (server.clone(), target);
    pop_outs(cx).opening.push(request.clone());
    let opened = cx.open_window(options, |window, cx| {
        crate::apply_theme(window, cx);
        cx.new(|cx| PopOutView::new(shown, server, live, Host::Window, window, cx))
    });
    cx.spawn(async move |cx| match opened.await {
        Ok(handle) => cx.update(|cx| {
            pop_outs(cx).opening.retain(|opening| *opening != request);
            let windows = &mut pop_outs(cx).windows;
            windows.push(handle);
            // Closed windows' handles go as new ones come.
            let open: Vec<_> = std::mem::take(windows);
            let open = open
                .into_iter()
                .filter(|window| window.read(cx).is_ok())
                .collect();
            pop_outs(cx).windows = open;
        }),
        Err(error) => {
            cx.update(|cx| pop_outs(cx).opening.retain(|opening| *opening != request));
            tracing::warn!(%error, "could not open a window");
        }
    })
    .detach();
}

/// Whether a window for `target` on `server` was asked for and is still
/// opening.
fn is_opening(server: &str, target: &Target, cx: &mut App) -> bool {
    pop_outs(cx)
        .opening
        .iter()
        .any(|(shown, open)| shown == server && open == target)
}

/// What a pane pop-out shows before sync answers: the preview's
/// fixtures, or an empty listing.
fn first_content(target: &Target, preview: bool, live: Option<&Live>) -> Option<RightPaneContent> {
    let listed = |fixtures: fn() -> Vec<crate::right_pane::ListedPost>| {
        if preview { fixtures() } else { Vec::new() }
    };
    match target {
        Target::Thread { root, channel } => crate::preview::thread(channel, root)
            .filter(|_| preview)
            .map(|thread| RightPaneContent::Thread(std::rc::Rc::new(thread))),
        Target::Listing(PoppedListing::Saved) => {
            Some(RightPaneContent::Saved(listed(crate::preview::saved)))
        }
        Target::Listing(PoppedListing::Mentions) => {
            Some(RightPaneContent::Mentions(listed(crate::preview::mentions)))
        }
        Target::Pinned(channel) => {
            let model = crate::preview::channel(channel).filter(|_| preview);
            let channel_name = match (live.and_then(|live| live.row(channel)), &model) {
                (Some(row), _) => row.name.clone(),
                (None, Some(model)) => model.name.clone(),
                (None, None) => SharedString::default(),
            };
            Some(RightPaneContent::Pinned {
                channel_name,
                posts: model
                    .map(|model| crate::preview::pinned(&model))
                    .unwrap_or_default(),
            })
        }
        Target::Files(channel) => {
            let model = crate::preview::channel(channel).filter(|_| preview);
            Some(RightPaneContent::ChannelFiles {
                channel_name: match (live.and_then(|live| live.row(channel)), &model) {
                    (Some(row), _) => row.name.clone(),
                    (None, Some(model)) => model.name.clone(),
                    (None, None) => SharedString::default(),
                },
                // `None` while they load.
                files: model.map(|model| crate::preview::channel_files(&model)),
            })
        }
        Target::Listing(_) | Target::Search(_) | Target::Channel(_) => None,
    }
}

/// A search about to run, or the preview's results for it.
fn searching(query: &SharedString, live: Option<&Live>) -> crate::right_pane::SearchModel {
    let preview = crate::preview::enabled();
    crate::right_pane::SearchModel {
        files: Vec::new(),
        more: false,
        loading_more: false,
        results: if preview {
            crate::preview::search(query)
        } else {
            Vec::new()
        },
        searching: !preview,
        all_teams: live.and_then(Live::search_scope),
        query: query.clone(),
        muted: Default::default(),
        channel_names: Default::default(),
        channel_handles: Default::default(),
    }
}

/// What a pop-out draws under its title bar.
enum Content {
    Channel(Entity<ChannelView>),
    Thread(Entity<RightPaneView>),
}

/// A channel or thread in a window of its own.
pub struct PopOutView {
    target: Target,
    host: Host,
    /// The server it is on; empty in the preview.
    server: String,
    /// Its own view of sync; `None` in the preview.
    live: Option<Live>,
    content: Content,
    toasts: Entity<ToastState>,
    /// An integration's interactive dialog, when this window is where the
    /// user asked for it (#211).
    interactive_dialog: Entity<crate::interactive_dialog::InteractiveDialogView>,
    focus: FocusHandle,
    /// The channel opened with sync: its sidebar row was known.
    opened: bool,
    /// The user marked the channel unread here; it is not viewed again
    /// until the window closes (#146).
    kept_unread: bool,
    /// The file whose public link this window asked for, to copy when it
    /// comes.
    asked_public_link: Option<SharedString>,
    /// The connection is down for good; actions that need it are refused.
    offline: bool,
    _changes: Option<Task<()>>,
    _typing_task: Option<Task<()>>,
    _view_task: Option<Task<()>>,
}

impl EventEmitter<PaneEvent> for PopOutView {}

impl PopOutView {
    /// The draft its composer holds, a channel's or a thread's.
    pub(crate) fn draft_key(&self, cx: &App) -> Option<crate::composer_draft::DraftKey> {
        match &self.content {
            Content::Channel(view) => view.read(cx).draft_key(),
            Content::Thread(view) => view.read(cx).draft_key(),
        }
    }

    /// `channel` as the second pane of split view, in the main window.
    /// `live` is a fork of the main window's sync; `None` in the preview.
    /// Its toasts join the main window's `toasts`, so there is one stack.
    pub fn in_split(
        channel: SharedString,
        server: String,
        live: Option<(Live, async_channel::Receiver<matty_sync::ChangeSet>)>,
        toasts: Entity<ToastState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            toasts,
            ..Self::new(
                Target::Channel(channel),
                server,
                live,
                Host::Split,
                window,
                cx,
            )
        }
    }

    fn new(
        target: Target,
        server: String,
        live: Option<(Live, async_channel::Receiver<matty_sync::ChangeSet>)>,
        host: Host,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (live, changes) = match live {
            Some((live, changes)) => (Some(live), Some(changes)),
            None => (None, None),
        };
        // As sync names the user's posts, so a send's row keeps its header.
        let me: SharedString = match live.as_ref().and_then(Live::my_display_name) {
            Some(name) => name.into(),
            None if crate::preview::enabled() => "Arya".into(), // i18n-ignore: preview data
            None => t!("popout-you"),
        };
        let directory = match &live {
            Some(live) => live.directory(),
            None if crate::preview::enabled() => crate::preview::sidebar()
                .categories
                .into_iter()
                .flat_map(|category| category.rows)
                .collect(),
            None => std::sync::Arc::default(),
        };
        let content = match &target {
            Target::Channel(id) => {
                let model = (live.is_none())
                    .then(|| crate::preview::channel(id))
                    .flatten();
                let view = cx.new(|cx| ChannelView::new(model, me, window, cx));
                view.update(cx, |view, cx| view.set_directory(directory, cx));
                cx.subscribe_in(&view, window, Self::channel_event).detach();
                Content::Channel(view)
            }
            Target::Thread { .. }
            | Target::Listing(_)
            | Target::Pinned(_)
            | Target::Files(_)
            | Target::Search(_) => {
                let pane = cx.new(|cx| {
                    let mut pane = RightPaneView::new(me, window, cx);
                    pane.set_directory(directory);
                    pane
                });
                pane.update(cx, |pane, cx| {
                    pane.set_popped_out(true, cx);
                    let preview = live.is_none();
                    if let Target::Search(query) = &target {
                        if let Some(live) = &live {
                            pane.set_search_hints(live.search_hints());
                        }
                        let model = searching(query, live.as_ref());
                        pane.set_search(model, window, cx);
                    } else if preview || target.is_listing() {
                        pane.set_content(first_content(&target, preview, live.as_ref()), cx);
                    }
                    if !preview
                        && target.is_listing()
                        && !matches!(target, Target::Search(_) | Target::Files(_))
                    {
                        pane.set_loading(true, cx);
                    }
                });
                cx.subscribe_in(&pane, window, Self::pane_event).detach();
                Content::Thread(pane)
            }
        };
        cx.subscribe(
            &SettingsStore::global(cx),
            |_, _, _: &SettingsChanged, cx| cx.notify(),
        )
        .detach();
        // In split view the main window owns the window: its theme, place,
        // focus and close.
        if host == Host::Window {
            cx.observe_window_appearance(window, |_, window, cx| crate::apply_theme(window, cx))
                .detach();
            cx.observe_window_bounds(window, |this, window, cx| this.remember_place(window, cx))
                .detach();
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.view_if_seen(window, cx);
                }
            })
            .detach();
            // The OS's close button; the window's own forget their place too.
            window.on_window_should_close(cx, {
                let view = cx.weak_entity();
                move |_, cx| {
                    view.update(cx, |this, cx| this.forget_place(cx)).ok();
                    true
                }
            });
        }
        // Closing stops what this window held open with sync.
        cx.on_release(|this, _| {
            if let Some(live) = this.live.as_mut() {
                live.close_view();
            }
        })
        .detach();
        let toasts = cx.new(ToastState::new);
        let focus = cx.focus_handle();
        let interactive_dialog =
            cx.new(|_| crate::interactive_dialog::InteractiveDialogView::new());
        cx.subscribe(&interactive_dialog, |this: &mut Self, _, event, _| {
            if let Some(live) = &this.live {
                let channel = this.target.channel().to_string();
                let team = live.team().unwrap_or_default().to_owned();
                live.send(event.command(channel, team));
            }
        })
        .detach();
        let mut this = Self {
            target,
            host,
            server,
            live,
            content,
            toasts,
            interactive_dialog,
            focus,
            opened: false,
            kept_unread: false,
            asked_public_link: None,
            offline: false,
            _changes: None,
            _typing_task: None,
            _view_task: None,
        };
        if let Some(changes) = changes {
            this._changes = Some(cx.spawn_in(window, async move |this, cx| {
                while let Ok(change) = changes.recv().await {
                    let applied =
                        this.update_in(cx, |this, window, cx| this.apply(&change, window, cx));
                    if applied.is_err() {
                        break;
                    }
                }
            }));
        }
        // A pop-out window keeps its shortcuts when what held focus closes;
        // in split view the main window takes it back instead.
        if host != Host::Split {
            cx.on_focus_lost(window, |this: &mut Self, window, cx| {
                window.focus(&this.focus, cx);
            })
            .detach();
        }
        this.open_with_sync(window, cx);
        this.set_title(window, cx);
        this.remember_place(window, cx);
        this
    }

    /// Opens the channel or thread with sync, once the channel's sidebar
    /// row is known for a channel.
    fn open_with_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        if self.opened {
            return;
        }
        match (&self.target, &self.content) {
            (Target::Channel(id), Content::Channel(view)) => {
                let Some(row) = live.row(id) else {
                    return;
                };
                let model = live.open(row);
                view.update(cx, |view, cx| view.set_model(Some(model), window, cx));
            }
            (Target::Thread { root, .. }, Content::Thread(_)) => {
                live.open_thread(root);
            }
            (Target::Listing(PoppedListing::Saved), Content::Thread(_)) => live.show_saved(),
            (Target::Pinned(channel), Content::Thread(_)) => live.show_pinned(channel),
            (Target::Files(channel), Content::Thread(_)) => {
                if live.team().is_none() {
                    return;
                }
                live.show_files_of(channel);
            }
            // Mentions and search look in the shown team, known once the
            // sidebar is.
            (Target::Listing(PoppedListing::Mentions), Content::Thread(_)) => {
                if live.team().is_none() {
                    return;
                }
                live.show_mentions();
            }
            (Target::Search(query), Content::Thread(_)) => {
                if live.team().is_none() {
                    return;
                }
                live.search(query);
            }
            _ => return,
        }
        self.opened = true;
        self.set_title(window, cx);
    }

    /// The window's title: the channel's name, or the thread's channel.
    fn title(&self, cx: &App) -> SharedString {
        let channel = self.target.channel();
        let name = self
            .live
            .as_ref()
            .and_then(|live| live.row(channel))
            .map(|row| (row.name.clone(), row.kind))
            .or_else(|| match &self.content {
                Content::Channel(view) => view
                    .read(cx)
                    .model()
                    .map(|model| (model.name.clone(), model.kind.clone())),
                Content::Thread(_) => None,
            });
        let shown = match name {
            Some((name, ChannelKind::Direct { .. } | ChannelKind::Group { .. })) => {
                name.to_string()
            }
            Some((name, _)) => format!("#{name}"),
            None => match &self.content {
                Content::Thread(pane) => match pane.read(cx).content() {
                    Some(RightPaneContent::Thread(thread)) => format!("#{}", thread.channel_name),
                    Some(
                        RightPaneContent::Pinned { channel_name, .. }
                        | RightPaneContent::ChannelFiles { channel_name, .. },
                    ) if !channel_name.is_empty() => format!("#{channel_name}"),
                    _ => String::new(),
                },
                Content::Channel(_) => String::new(),
            },
        };
        match (&self.target, shown.is_empty()) {
            (Target::Listing(PoppedListing::Mentions), _) => t!("popout-mentions"),
            (Target::Listing(_), _) => t!("popout-saved"),
            // The search typed here last, else the one it opened with.
            (Target::Search(query), _) => {
                let shown = match &self.content {
                    Content::Thread(pane) => match pane.read(cx).content() {
                        Some(RightPaneContent::Search(model)) => model.query.clone(),
                        _ => query.clone(),
                    },
                    Content::Channel(_) => query.clone(),
                };
                t!("popout-search", query = shown.to_string())
            }
            (Target::Files(_), true) => t!("popout-files"),
            (Target::Files(_), false) => t!("popout-files-in", place = shown),
            (Target::Pinned(_), true) => t!("popout-pinned"),
            (Target::Pinned(_), false) => t!("popout-pinned-in", place = shown),
            (Target::Thread { .. }, true) => t!("popout-thread"),
            (Target::Thread { .. }, false) => t!("popout-thread-in", place = shown),
            (Target::Channel(_), true) => "Matty".into(), // i18n-ignore: product name
            (Target::Channel(_), false) => shown.into(),
        }
    }

    fn set_title(&self, window: &mut Window, cx: &App) {
        if self.host == Host::Window {
            window.set_window_title(&self.title(cx));
        }
    }

    /// Saves where this pop-out is, so it opens there at the next launch.
    fn remember_place(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.host == Host::Split
            || self.live.is_none()
            || window.is_fullscreen()
            || self.target.is_listing()
        {
            return;
        }
        let bounds = window.window_bounds().get_bounds();
        let place = PopOutPlace {
            server: self.server.clone(),
            channel_id: self.target.channel().to_string(),
            root_id: self.target.root().map(ToString::to_string),
            bounds: WindowGeometry {
                x: f32::from(bounds.origin.x),
                y: f32::from(bounds.origin.y),
                width: f32::from(bounds.size.width),
                height: f32::from(bounds.size.height),
                maximized: window.is_maximized(),
                fullscreen: false,
            },
        };
        let (server, target) = (self.server.clone(), self.target.clone());
        SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(cx, |settings| {
                match settings
                    .popouts
                    .iter_mut()
                    .find(|saved| target.is(&server, saved))
                {
                    Some(saved) => *saved = place,
                    None => settings.popouts.push(place),
                }
            })
        });
    }

    /// The user closed this pop-out: it does not open again at launch.
    fn forget_place(&mut self, cx: &mut Context<Self>) {
        let (server, target) = (self.server.clone(), self.target.clone());
        SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(cx, |settings| {
                settings.popouts.retain(|saved| !target.is(&server, saved))
            })
        });
    }

    /// Closes the window from Cmd/Ctrl+W, the title bar or sign-out. A
    /// split pane only says so: the main window takes it away.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.host == Host::Split {
            return cx.emit(PaneEvent::Closed);
        }
        self.forget_place(cx);
        window.remove_window();
    }

    /// Whether focus is somewhere in this view.
    pub fn contains_focus(&self, window: &Window, cx: &App) -> bool {
        self.focus.contains_focused(window, cx)
    }

    /// The server it is on; empty in the preview.
    pub fn server(&self) -> &str {
        &self.server
    }

    /// The channel it shows.
    pub fn channel_id(&self) -> &SharedString {
        self.target.channel()
    }

    /// Whether the channel's list shows its newest post.
    pub fn at_newest(&self, cx: &App) -> bool {
        match &self.content {
            Content::Channel(view) => view.read(cx).at_newest(cx),
            Content::Thread(_) => false,
        }
    }

    /// The user marked the channel unread here (#146).
    pub fn kept_unread(&self) -> bool {
        self.kept_unread
    }

    /// Puts the caret in the composer.
    pub fn focus_composer(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Content::Channel(view) = &self.content {
            view.update(cx, |view, cx| view.focus_composer(window, cx));
        }
    }

    /// Opens find in the channel shown here.
    pub fn open_find(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Content::Channel(view) = &self.content {
            view.update(cx, |view, cx| view.open_find(window, cx));
        }
    }

    /// Shows or hides the header's split view buttons.
    pub fn set_split_controls(&self, shown: bool, cx: &mut Context<Self>) {
        if let Content::Channel(view) = &self.content {
            view.update(cx, |view, cx| view.set_split_controls(shown, cx));
        }
    }

    /// Scrolls to `post` and tints it, as a notification's click asks.
    pub fn jump_to(&mut self, post: SharedString, cx: &mut Context<Self>) {
        match (&self.content, &self.target) {
            (Content::Channel(view), _) => view.update(cx, |view, cx| view.jump_to(post, cx)),
            (Content::Thread(pane), Target::Thread { root, .. }) => {
                let root = root.clone();
                pane.update(cx, |pane, cx| pane.jump_to(root, post, cx))
            }
            _ => {}
        }
    }

    fn apply(
        &mut self,
        change: &matty_sync::ChangeSet,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        if let Some(change) = crate::interactive_dialog::DialogChange::from_change(change) {
            let here = cx.active_window() == Some(window.window_handle());
            let sources = || live.menu_sources();
            self.interactive_dialog.update(cx, |dialog, cx| {
                dialog.apply(change, here, sources, window, cx)
            });
        }
        let update = live.apply(change);
        self.apply_update(update, window, cx);
        self.slash_change(change, window, cx);
    }

    /// Shows what sync's latest change means for this window.
    fn apply_update(
        &mut self,
        mut update: crate::live::Update,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if update.signed_out {
            return self.close(window, cx);
        }
        if let Some(image) = update.copy_image.take() {
            self.copy_image(&image, cx);
        }
        if update.copy_failed {
            self.toasts
                .update(cx, crate::main_window::copy_image_failed);
        }
        if update.categories.is_some() {
            self.open_with_sync(window, cx);
            let directory = self.live.as_ref().map(Live::directory).unwrap_or_default();
            match &self.content {
                Content::Channel(view) => {
                    view.update(cx, |view, cx| view.set_directory(directory, cx))
                }
                Content::Thread(pane) => pane.update(cx, |pane, _| pane.set_directory(directory)),
            }
            self.set_title(window, cx);
        }
        if let Some(state) = &update.connection {
            let away = *state != crate::main_window::ConnectionState::Online;
            self.offline = *state == crate::main_window::ConnectionState::Offline;
            let offline = self.offline;
            match &self.content {
                Content::Channel(view) => view.update(cx, |view, cx| {
                    view.set_offline(offline);
                    view.set_away(away, cx);
                }),
                Content::Thread(pane) => pane.update(cx, |pane, cx| {
                    pane.set_offline(offline, cx);
                    pane.set_away(away, cx);
                }),
            }
        }
        let mut retitle = false;
        let mut typing = update
            .typing
            .as_ref()
            .is_some_and(|names| !names.is_empty());
        match &self.content {
            Content::Channel(view) => Self::show_channel(view, &mut update, window, cx),
            Content::Thread(pane) => {
                if let Some(thread) = update.thread {
                    pane.update(cx, |pane, cx| pane.set_thread(thread, cx));
                    retitle = true;
                }
                // Only while the pane shows the listing, not a thread
                // opened from it.
                if let Some(listing) = update.listing.take()
                    && self.target.is_listing()
                    && matches!(
                        pane.read(cx).content(),
                        Some(
                            RightPaneContent::Saved(_)
                                | RightPaneContent::Mentions(_)
                                | RightPaneContent::Pinned { .. }
                        )
                    )
                {
                    pane.update(cx, |pane, cx| pane.set_content(Some(listing), cx));
                }
                if let Some(files) = update.channel_files.take()
                    && let Some(RightPaneContent::ChannelFiles { channel_name, .. }) =
                        pane.read(cx).content()
                {
                    let content = RightPaneContent::ChannelFiles {
                        channel_name: channel_name.clone(),
                        files: Some(files),
                    };
                    pane.update(cx, |pane, cx| pane.set_content(Some(content), cx));
                }
                // Only while the pane still shows that search.
                if let Some(model) = update.search.take()
                    && matches!(
                        pane.read(cx).content(),
                        Some(RightPaneContent::Search(shown)) if shown.query == model.query
                    )
                {
                    pane.update(cx, |pane, cx| pane.set_search(model, window, cx));
                }
                if let Some(names) = update.thread_typing {
                    typing |= !names.is_empty();
                    pane.update(cx, |pane, cx| pane.set_typing(names, cx));
                }
                if let Some((term, people)) = update.suggested {
                    pane.update(cx, |pane, cx| pane.set_suggested(term, people, cx));
                }
                if let Some((url, card)) = update.link_preview {
                    pane.update(cx, |pane, cx| pane.set_link_preview(&url, card, cx));
                }
                if let Some((id, image)) = update.full_image {
                    pane.update(cx, |pane, cx| pane.set_full_image(&id, image, cx));
                }
                if let Some(bytes) = update.max_file_size {
                    pane.update(cx, |pane, _| pane.set_max_file_size(bytes));
                }
            }
        }
        if typing {
            self.expire_typing_later(cx);
        }
        if retitle {
            self.set_title(window, cx);
        }
        if let Some((file_id, state)) = update.download {
            self.show_download(file_id, state, cx);
        }
        if let Some((id, status)) = update.upload {
            self.set_upload_status(&id, status, window, cx);
        }
        for id in update.resume_uploads {
            if let Some(job) = self.live.as_ref().and_then(|live| live.upload_job(&id)) {
                let sending = crate::attachments::AttachmentStatus::Uploading(0.);
                self.set_upload_status(&id, sending, window, cx);
                self.start_upload(id, job, window, cx);
            }
        }
        if let Some(arrival) = &update.arrived
            && matches!(&self.target, Target::Channel(id) if *id == arrival.event.channel_id)
        {
            self.view_later(window, cx);
        }
        if let Some(action) = update.offline_refused {
            self.ask(Ask::Offline(action), cx);
        }
        if let Some(error) = update.action_refused {
            let text = t!("notice-integration-refused", error = error.to_string());
            self.toast("pop-out.action-refused", text, cx);
        }
        if let Some(text) = update.refused.take() {
            self.toast("pop-out.refused", text, cx);
        }
        if let Some((file_id, link)) = update.public_link.take()
            && self.asked_public_link.as_deref() == Some(file_id.as_str())
        {
            self.asked_public_link = None;
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(link));
            self.toast("copy-link", t!("notice-link-copied"), cx);
        }
        if let Some(url) = update.navigate.take() {
            self.ask(Ask::OpenLink(url), cx);
        }
    }

    /// The channel view's part of an update.
    fn show_channel(
        view: &Entity<ChannelView>,
        update: &mut crate::live::Update,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        view.update(cx, |view, cx| {
            match update.channel.take() {
                Some(ChannelUpdate::Replace(model)) => view.set_model(Some(*model), window, cx),
                Some(ChannelUpdate::Patch {
                    removed,
                    deleted,
                    prepended,
                    updated,
                    appended,
                }) => {
                    // The composer's own "Sending…" rows give way to sync's
                    // copy of the same send, which this patch carries.
                    let local: Vec<SharedString> = view
                        .model()
                        .into_iter()
                        .flat_map(|model| &model.posts)
                        .filter(|post| post.id.starts_with("pending-"))
                        .map(|post| post.id.clone())
                        .collect();
                    view.mark_deleted(&deleted, cx);
                    view.remove_posts(&[local, removed].concat(), cx);
                    for post in updated {
                        view.update_post(post, cx);
                    }
                    if !prepended.is_empty() {
                        view.prepend_posts(prepended, cx);
                    }
                    view.append_posts(appended, cx);
                }
                None => {}
            }
            if let Some((at_start, at_end, failed)) = update.history {
                view.set_history(at_start, at_end, failed, cx);
            }
            if let Some(details) = update.details.take() {
                view.set_details(details, cx);
            }
            if let Some((muted, notifications)) = update.notifications.take() {
                view.set_notifications(muted, notifications, cx);
            }
            if let Some(profiles) = update.profiles.take() {
                view.set_profiles(profiles, cx);
            }
            if let Some(post) = update.date_jump.take() {
                view.date_found(post, window, cx);
            }
            if let Some(teams) = update.convert_teams.take() {
                view.set_convert_teams(teams, None, cx);
            }
            if let Some(names) = update.typing.clone() {
                view.set_typing(names, cx);
            }
            if let Some((term, people)) = update.suggested.take() {
                view.set_suggested(term, people, cx);
            }
            if let Some((url, card)) = update.link_preview.take() {
                view.set_link_preview(&url, card, cx);
            }
            if let Some((id, image)) = update.full_image.take() {
                view.set_full_image(id, image, cx);
            }
            if let Some(bytes) = update.max_file_size {
                view.set_max_file_size(bytes);
            }
        });
    }

    /// Keeps a download's card in step; the main window opens the file and
    /// says where it went.
    fn show_download(
        &mut self,
        file_id: SharedString,
        state: matty_sync::DownloadState,
        cx: &mut Context<Self>,
    ) {
        use crate::attachments::{Downloads, FileDownload};
        let state = match state {
            matty_sync::DownloadState::Progress { received, total } => {
                FileDownload::Downloading { received, total }
            }
            matty_sync::DownloadState::Done(path) => FileDownload::Saved(path),
            matty_sync::DownloadState::Failed(_) => FileDownload::Failed,
        };
        Downloads::set(cx, file_id, state);
        self.notify_content(cx);
    }

    fn notify_content(&self, cx: &mut Context<Self>) {
        match &self.content {
            Content::Channel(view) => view.update(cx, |_, cx| cx.notify()),
            Content::Thread(pane) => pane.update(cx, |_, cx| cx.notify()),
        }
    }

    /// Clears typing notices as they run out.
    fn expire_typing_later(&mut self, cx: &mut Context<Self>) {
        self._typing_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(crate::live::TYPING_FOR / 2)
                    .await;
                let left = this.update(cx, |this, cx| {
                    let live = this.live.as_mut()?;
                    let (names, thread, _) = live.expire_typing(web_time::Instant::now());
                    let left = live.is_typing();
                    match &this.content {
                        Content::Channel(view) => {
                            if let Some(names) = names {
                                view.update(cx, |view, cx| view.set_typing(names, cx));
                            }
                        }
                        Content::Thread(pane) => {
                            if let Some(names) = thread {
                                pane.update(cx, |pane, cx| pane.set_typing(names, cx));
                            }
                        }
                    }
                    Some(left)
                });
                if !matches!(left, Ok(Some(true))) {
                    break;
                }
            }
        }));
    }

    fn view_later(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self._view_task = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(VIEW_DEBOUNCE).await;
            this.update_in(cx, |this, window, cx| this.view_if_seen(window, cx))
                .ok();
        }));
    }

    /// Views the channel on the server when this window has focus and
    /// shows its newest post, so a channel only counts as read while the
    /// user can see it (#145). In split view the main window decides,
    /// since only it knows which pane has focus.
    fn view_if_seen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.host == Host::Split {
            return cx.emit(PaneEvent::CheckSeen);
        }
        let (Target::Channel(id), Content::Channel(view)) = (&self.target, &self.content) else {
            return;
        };
        let Some(live) = &self.live else {
            return;
        };
        let unread = live.row(id).is_some_and(|row| row.unread);
        if unread && !self.kept_unread && window.is_window_active() && view.read(cx).at_newest(cx) {
            live.send(matty_sync::Command::ViewChannel {
                channel_id: id.to_string(),
                prev_channel_id: String::new(),
            });
        }
    }

    /// Hands `ask` to the main window.
    fn ask(&self, ask: Ask, cx: &mut Context<Self>) {
        if self.host == Host::Split {
            return cx.emit(PaneEvent::Ask(ask));
        }
        let request = Request {
            server: self.server.clone(),
            ask,
        };
        requests(cx).update(cx, |_, cx| cx.emit(request));
    }

    fn toast(&self, id: &'static str, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let notice = Notice::new(text).timeout(std::time::Duration::from_secs(4));
        self.toasts
            .update(cx, |toasts, cx| toasts.push(id, notice, cx));
    }

    /// A post's permalink, from the channel or thread on screen.
    fn permalink(&self, post_id: &str) -> Option<String> {
        let live = self.live.as_ref()?;
        let channel = live
            .post_channel(post_id)
            .unwrap_or_else(|| self.target.channel().to_string());
        live.permalink(&channel, post_id)
    }

    fn copy_quote(&mut self, quote: &crate::channel::QuoteCopy, cx: &mut Context<Self>) {
        let link = self.permalink(&quote.post);
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
            quote.text(link.as_deref()),
        ));
        self.toast("copy-link", t!("notice-quote-copied"), cx);
    }

    fn copy_link(&mut self, post_id: &str, cx: &mut Context<Self>) {
        match self.permalink(post_id) {
            Some(link) => {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(link));
                self.toast("copy-link", t!("notice-link-copied"), cx);
            }
            None => self.toast("copy-link", t!("notice-link-failed"), cx),
        }
    }

    fn copy_titled_links(&mut self, links: &[(SharedString, String)], cx: &mut Context<Self>) {
        let lines: Option<Vec<String>> = links
            .iter()
            .map(|(post, text)| {
                self.permalink(post)
                    .map(|link| crate::channel::titled_link(text, &link))
            })
            .collect();
        match lines {
            Some(lines) => {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(lines.join("\n")));
                self.toast("copy-link", t!("notice-links-copied"), cx);
            }
            None => self.toast("copy-link", t!("notice-link-failed"), cx),
        }
    }

    fn copy_titled_link(&mut self, post_id: &str, text: &str, cx: &mut Context<Self>) {
        match self.permalink(post_id) {
            Some(link) => {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                    crate::channel::titled_link(text, &link),
                ));
                self.toast("copy-link", t!("notice-link-copied"), cx);
            }
            None => self.toast("copy-link", t!("notice-link-failed"), cx),
        }
    }

    fn remind(&mut self, post_id: &str, at: crate::channel::RemindAt, cx: &mut Context<Self>) {
        if self.offline {
            return self.ask(Ask::Offline("set reminder"), cx); // i18n-ignore: an offline key
        }
        let Some(live) = &self.live else {
            return;
        };
        live.remind(post_id, at);
        self.toast("reminder", reminder_notice(at, cx), cx);
    }

    fn mark_unread(&mut self, post_id: &str, cx: &mut Context<Self>) {
        if self.offline {
            return self.ask(Ask::Offline("mark unread"), cx); // i18n-ignore: an offline key
        }
        if let Some(live) = &self.live {
            live.send(matty_sync::Command::MarkUnread {
                post_id: post_id.to_string(),
            });
        }
        self.kept_unread = true;
    }

    /// Copy image for a file, at full resolution, as the main window does.
    fn copy_file_image(&mut self, file_id: &SharedString, cx: &mut Context<Self>) {
        if let Some(image) = self
            .live
            .as_mut()
            .and_then(|live| live.copy_original(file_id))
        {
            self.copy_image(&image, cx);
        }
    }

    /// Puts `image` on the clipboard, or says in this window it couldn't.
    fn copy_image(&self, image: &std::sync::Arc<gpui_kit::Image>, cx: &mut Context<Self>) {
        let toasts = self.toasts.downgrade();
        crate::post_row::copy_image(
            image,
            move |cx| {
                toasts
                    .update(cx, crate::main_window::copy_image_failed)
                    .ok();
            },
            cx,
        );
    }

    /// Asks the server for a file's public link; it's copied when it comes.
    fn copy_public_link(&mut self, file_id: &SharedString, cx: &mut Context<Self>) {
        let Some(live) = &self.live else {
            return;
        };
        self.asked_public_link = Some(file_id.clone());
        live.send(matty_sync::Command::FileLink {
            file_id: file_id.to_string(),
        });
        cx.notify();
    }

    fn download_file(&mut self, file_id: &SharedString, cx: &mut Context<Self>) {
        use crate::attachments::{Downloads, FileDownload};
        if let Some(FileDownload::Downloading { .. }) = Downloads::get(cx, file_id) {
            return;
        }
        let Some(live) = &self.live else {
            return;
        };
        let Some(name) = live.file_name(file_id) else {
            tracing::warn!(%file_id, "no such file on screen");
            return;
        };
        let folder = crate::main_window::download_folder(
            SettingsStore::global(cx)
                .read(cx)
                .get()
                .download_folder
                .clone(),
        );
        crate::attachments::RecentDownloads::started(cx, file_id.clone(), name.clone().into());
        live.send(matty_sync::Command::Download {
            file_id: file_id.to_string(),
            folder,
            name,
        });
        let starting = FileDownload::Downloading {
            received: 0,
            total: None,
        };
        Downloads::set(cx, file_id.clone(), starting);
        self.notify_content(cx);
    }

    /// Reads a tray file off the UI thread and hands its bytes to sync, as
    /// the main window does.
    fn start_upload(
        &mut self,
        id: SharedString,
        job: crate::live::UploadJob,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = &mut self.live else {
            return;
        };
        live.track_upload(&id, job.clone());
        if live.is_offline() {
            // The file waits here and goes with its post through the
            // outbox, or uploads once the connection is back (#194).
            match crate::attachments::keep_for_outbox(&id, &job.name, &job.source) {
                Ok(path) => {
                    live.queue_upload(&id, path);
                    match &self.content {
                        Content::Channel(view) => {
                            view.update(cx, |view, cx| view.set_upload_queued(&id, window, cx))
                        }
                        Content::Thread(pane) => {
                            pane.update(cx, |pane, cx| pane.set_upload_queued(&id, window, cx))
                        }
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "could not keep a file to upload later");
                    let failed = crate::attachments::AttachmentStatus::Failed;
                    self.set_upload_status(&id, failed, window, cx);
                }
            }
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            let bytes = cx.background_spawn(async move { job.source.read() }).await;
            this.update_in(cx, |this, window, cx| {
                // Removed from the tray while it was being read.
                let Some(live) = this
                    .live
                    .as_ref()
                    .filter(|live| live.upload_job(&id).is_some())
                else {
                    return;
                };
                match bytes {
                    Ok(bytes) => live.send(matty_sync::Command::Upload {
                        upload_id: id.to_string(),
                        channel_id: job.channel_id,
                        file_name: job.name,
                        bytes,
                    }),
                    Err(error) => {
                        tracing::warn!(%error, "could not read a file to upload");
                        let failed = crate::attachments::AttachmentStatus::Failed;
                        this.set_upload_status(&id, failed, window, cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    fn set_upload_status(
        &mut self,
        id: &str,
        status: crate::attachments::AttachmentStatus,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match &self.content {
            Content::Channel(view) => view.update(cx, |view, cx| {
                view.set_upload_status(id, status, window, cx)
            }),
            Content::Thread(pane) => pane.update(cx, |pane, cx| {
                pane.set_upload_status(id, status, window, cx)
            }),
        }
    }

    /// The thread under `root` in a window of its own, from this one.
    fn pop_out_thread(&mut self, root: SharedString, cx: &mut Context<Self>) {
        let channel = self.target.channel().clone();
        open(self.live.as_ref(), Target::Thread { root, channel }, cx);
    }

    /// What the channel view asks for. Sync answers what it can here; a
    /// trip elsewhere in Matty is the main window's.
    fn channel_event(
        &mut self,
        view: &Entity<ChannelView>,
        event: &ChannelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let channel = self.target.channel().clone();
        // A newer edit here: the main window's Undo for the post must not
        // put an older text back over it.
        if let ChannelEvent::SaveEdit { post, .. } = event {
            crate::edit_undo::superseded(post, cx);
        }
        match event {
            // A split pane's threads open in the right pane, as the main
            // pane's do.
            ChannelEvent::OpenThread(root) if self.host == Host::Split => {
                return cx.emit(PaneEvent::OpenThread(root.clone()));
            }
            ChannelEvent::OpenThread(root)
            | ChannelEvent::OpenThreadWindow(root)
            | ChannelEvent::ReplyWith { root, .. } => {
                return self.pop_out_thread(root.clone(), cx);
            }
            ChannelEvent::SwapPanes => return cx.emit(PaneEvent::Swap),
            ChannelEvent::Slash(request) => return self.slash(request, cx),
            ChannelEvent::ClosePane => return cx.emit(PaneEvent::ClosePane),
            _ => {}
        }
        let ask = match event {
            ChannelEvent::Offline(action) => Some(Ask::Offline(action)),
            ChannelEvent::OpenLink(url) => Some(Ask::OpenLink(url.clone())),
            ChannelEvent::OpenPinned => Some(Ask::Pinned(channel.clone())),
            ChannelEvent::OpenFiles => Some(Ask::Files(channel.clone())),
            ChannelEvent::OpenInfo => Some(Ask::Info(channel.clone())),
            ChannelEvent::SearchHere => Some(Ask::SearchIn(channel.clone())),
            ChannelEvent::SearchMineHere => Some(Ask::SearchMineIn(channel.clone())),
            ChannelEvent::SearchMentionsHere => Some(Ask::SearchMentionsIn(channel.clone())),
            ChannelEvent::ThreadsHere => Some(Ask::ThreadsIn(channel.clone())),
            ChannelEvent::SavedHere => Some(Ask::SavedIn(channel.clone())),
            ChannelEvent::SearchDay(day) => Some(Ask::SearchDay(channel.clone(), day.clone())),
            ChannelEvent::OpenDirect { user_id, .. } => Some(Ask::OpenDirect(user_id.clone())),
            ChannelEvent::ReplyPrivately {
                user_id,
                post,
                quote,
            } => Some(Ask::ReplyPrivately {
                user_id: user_id.clone(),
                post: post.clone(),
                quote: quote.clone(),
            }),
            ChannelEvent::ViewProfile(profile) => Some(Ask::ViewProfile(Box::new(profile.clone()))),
            ChannelEvent::OpenPermalink { channel, post } => Some(Ask::Show {
                channel: channel.clone(),
                post: Some(post.clone()),
            }),
            ChannelEvent::Forward(post) => Some(Ask::Forward {
                channel: channel.clone(),
                post: post.clone(),
            }),
            ChannelEvent::ForwardMany(posts) => Some(Ask::ForwardMany {
                channel: channel.clone(),
                posts: posts.clone(),
            }),
            ChannelEvent::MoveThread(post) => Some(Ask::MoveThread(post.clone())),
            ChannelEvent::MoveMine(post) => Some(Ask::MoveMine(post.clone())),
            ChannelEvent::MoveIntoThread { post, root } => Some(Ask::MoveIntoThread {
                post: post.clone(),
                root: root.clone(),
            }),
            ChannelEvent::Burn(request) => Some(Ask::Burn(request.clone())),
            ChannelEvent::Leave => Some(Ask::Leave(channel.clone())),
            ChannelEvent::Archive => Some(Ask::Archive(channel.clone())),
            _ => None,
        };
        if let Some(ask) = ask {
            return self.ask(ask, cx);
        }
        match event {
            ChannelEvent::CopyLink(post) => return self.copy_link(post, cx),
            ChannelEvent::CopyTitledLink { post, text } => {
                return self.copy_titled_link(post, text, cx);
            }
            ChannelEvent::CopyTitledLinks(links) => return self.copy_titled_links(links, cx),
            ChannelEvent::CopyQuote(quote) => return self.copy_quote(quote, cx),
            ChannelEvent::OpenInBrowser(post) => {
                if let Some(link) = self.permalink(post) {
                    cx.open_url(&link);
                }
                return;
            }
            ChannelEvent::MarkUnread(post) => return self.mark_unread(post, cx),
            ChannelEvent::Notice(text) => {
                let text = text.clone();
                return self.toasts.update(cx, |toasts, cx| {
                    toasts.push(
                        "channel-notice",
                        Notice::new(text).timeout(std::time::Duration::from_secs(4)),
                        cx,
                    );
                });
            }
            ChannelEvent::MarkRead => {
                if let (Some(live), Target::Channel(id)) = (&self.live, &self.target) {
                    live.send(matty_sync::Command::ViewChannel {
                        channel_id: id.to_string(),
                        prev_channel_id: String::new(),
                    });
                }
                self.kept_unread = false;
                return;
            }
            ChannelEvent::Remind { post, at } => return self.remind(post, *at, cx),
            ChannelEvent::OpenFile(id) => return self.download_file(id, cx),
            // A popped-out channel downloads and opens; it keeps no quiet
            // download of its own.
            ChannelEvent::SaveFile(id) => return self.download_file(id, cx),
            ChannelEvent::CopyPublicLink(id) => return self.copy_public_link(id, cx),
            ChannelEvent::CopyImage { file, .. } => return self.copy_file_image(file, cx),
            ChannelEvent::CopyLoadedImage(image) => return self.copy_image(image, cx),
            ChannelEvent::Upload { id, name, source } => {
                let job = crate::live::UploadJob::new(
                    channel.to_string(),
                    name.to_string(),
                    source.clone(),
                );
                return self.start_upload(id.clone(), job, window, cx);
            }
            ChannelEvent::RetryUpload(id) => {
                if let Some(job) = self.live.as_ref().and_then(|live| live.upload_job(id)) {
                    self.start_upload(id.clone(), job, window, cx);
                }
                return;
            }
            _ => {}
        }
        let Some(live) = self.live.as_mut() else {
            if let ChannelEvent::PreviewLink(url) = event {
                let card = crate::preview::link_card(url);
                view.update(cx, |view, cx| view.set_link_preview(url, card, cx));
            }
            return;
        };
        match event {
            ChannelEvent::PostAction(choice) => {
                let update = live.run_post_action(choice);
                return self.apply_update(update, window, cx);
            }
            ChannelEvent::DismissEphemeral(post) => {
                let update = live.dismiss_ephemeral(post);
                return self.apply_update(update, window, cx);
            }
            ChannelEvent::Bookmark(ask) => return live.bookmark(ask),
            ChannelEvent::App(ask) => return live.run_app(ask),
            // The user asked not to show others when they type.
            ChannelEvent::Typing { .. }
                if !SettingsStore::global(cx).read(cx).get().send_typing =>
            {
                return;
            }
            _ => {}
        }
        let channel_id = channel.to_string();
        let command = match event {
            ChannelEvent::Schedule {
                text,
                files,
                at,
                priority,
                weeks,
            } => {
                let (file_ids, _) = live.take_files(files);
                // One a week (#1784); the files go with the first only.
                let mut times = crate::scheduled::weekly(*at, *weeks).into_iter();
                let first = times.next().unwrap_or(*at);
                for time in times {
                    live.send(matty_sync::Command::Schedule(Box::new(
                        matty_api::models::ScheduledPost {
                            channel_id: channel_id.clone(),
                            message: text.to_string(),
                            scheduled_at: time,
                            metadata: matty_api::models::ScheduledMetadata {
                                priority: priority.clone(),
                            },
                            ..Default::default()
                        },
                    )));
                }
                matty_sync::Command::Schedule(Box::new(matty_api::models::ScheduledPost {
                    channel_id,
                    message: text.to_string(),
                    file_ids,
                    scheduled_at: first,
                    metadata: matty_api::models::ScheduledMetadata {
                        priority: priority.clone(),
                    },
                    ..Default::default()
                }))
            }
            ChannelEvent::Send {
                text,
                files,
                unfurl,
                priority,
                burn,
                remind,
            } => {
                let (file_ids, local_files) = live.take_files(files);
                let pending = match (remind, live.me_user()) {
                    (Some(due), Some(me)) => {
                        let pending = crate::nudges::pending_id(&me.id);
                        crate::nudges::arm_pending(&pending, &channel_id, "", text, *due, cx);
                        pending
                    }
                    _ => String::new(),
                };
                matty_sync::Command::SendPost {
                    pending_post_id: pending,
                    channel_id,
                    root_id: String::new(),
                    message: text.to_string(),
                    file_ids,
                    local_files,
                    props: crate::embeds::send_props(*unfurl),
                    kind: if *burn {
                        "burn_on_read".into()
                    } else {
                        String::new()
                    },
                    priority: priority.clone().map(Box::new),
                }
            }
            ChannelEvent::Typing { root } => matty_sync::Command::Typing {
                channel_id,
                parent_id: root.as_ref().map(ToString::to_string).unwrap_or_default(),
            },
            ChannelEvent::JumpToDate {
                days,
                time_zone_offset,
            } => matty_sync::Command::JumpToDate {
                team_id: live
                    .team_of(&channel_id)
                    .or(live.team())
                    .unwrap_or_default()
                    .to_string(),
                channel_id,
                days: days.clone(),
                time_zone_offset: *time_zone_offset,
                collapsed_threads: live.threads_collapsed(),
            },
            ChannelEvent::SuggestPeople(term) => matty_sync::Command::SuggestPeople {
                term: term.to_string(),
                team_id: live.team().map(str::to_string),
                channel_id: Some(channel_id),
            },
            ChannelEvent::PreviewLink(url) if live.link_previews() => {
                matty_sync::Command::LoadLinkPreview {
                    url: url.to_string(),
                }
            }
            ChannelEvent::SaveDraft(save) => matty_sync::Command::SaveDraft {
                channel_id: save.key.channel_id.to_string(),
                root_id: save.key.root_id.to_string(),
                message: save.text.to_string(),
                file_ids: live.file_ids(&save.files),
            },
            ChannelEvent::CancelUpload(id) => return live.cancel_upload(id),
            // A popped-out channel doesn't fetch PDFs yet: the viewer gives
            // way and the file opens.
            ChannelEvent::ViewPdf(id) => {
                return view.update(cx, |view, cx| view.pdf_unavailable(id, window, cx));
            }
            ChannelEvent::ViewImages(ids) => {
                for (id, image) in live.full_images(ids) {
                    view.update(cx, |view, cx| view.set_full_image(id, image, cx));
                }
                return;
            }
            ChannelEvent::Acknowledge { post, acknowledged } => matty_sync::Command::Acknowledge {
                post_id: post.to_string(),
                acknowledged: *acknowledged,
            },
            ChannelEvent::ToggleReaction { post, emoji } => matty_sync::Command::ToggleReaction {
                post_id: post.to_string(),
                emoji_name: crate::transcript::emoji_name(emoji),
            },
            ChannelEvent::ToggleSave(post) => {
                let saved = !live.is_saved(post);
                return live.set_saved(post, saved);
            }
            ChannelEvent::TogglePin(post) => {
                // The view has already flipped the post.
                let pinned = view
                    .read(cx)
                    .model()
                    .and_then(|model| model.posts.iter().find(|shown| shown.id == *post))
                    .map(|shown| shown.pinned);
                if let Some(pinned) = pinned {
                    live.set_pinned(post, pinned);
                }
                return;
            }
            ChannelEvent::ToggleFollow { post, following } => {
                return live.follow_thread(post, *following);
            }
            ChannelEvent::SaveEdit {
                post,
                text,
                file_ids,
                uploads,
            } => matty_sync::Command::EditPost {
                post_id: post.to_string(),
                message: text.to_string(),
                file_ids: live.edit_files(file_ids.clone(), uploads),
            },
            ChannelEvent::Delete(post) => {
                crate::held_deletes::delete_command(post, live.post_is_mine(post), cx)
            }
            ChannelEvent::Retry(post) => matty_sync::Command::Retry {
                pending_post_id: post.to_string(),
            },
            ChannelEvent::Discard(post) => {
                crate::nudges::cancel(post, cx);
                matty_sync::Command::Discard {
                    pending_post_id: post.to_string(),
                }
            }
            ChannelEvent::NearTop => matty_sync::Command::LoadOlder { channel_id },
            ChannelEvent::NearBottom => matty_sync::Command::LoadNewer { channel_id },
            ChannelEvent::JumpMissing(post) => matty_sync::Command::LoadAround {
                channel_id,
                post_id: post.to_string(),
            },
            ChannelEvent::JumpLatest => matty_sync::Command::LoadLatest { channel_id },
            ChannelEvent::ToggleFavorite(favorite) => matty_sync::Command::SetFavorite {
                channel_id,
                favorite: *favorite,
            },
            ChannelEvent::Rename { name, url } => matty_sync::Command::PatchChannel {
                channel_id,
                patch: matty_api::ChannelPatch {
                    display_name: Some(name.to_string()),
                    name: url.as_ref().map(ToString::to_string),
                    ..Default::default()
                },
            },
            ChannelEvent::SetHeader(text) => matty_sync::Command::PatchChannel {
                channel_id,
                patch: matty_api::ChannelPatch {
                    header: Some(text.to_string()),
                    ..Default::default()
                },
            },
            ChannelEvent::SetPurpose(text) => matty_sync::Command::PatchChannel {
                channel_id,
                patch: matty_api::ChannelPatch {
                    purpose: Some(text.to_string()),
                    ..Default::default()
                },
            },
            ChannelEvent::SetBanner(banner) => matty_sync::Command::PatchChannel {
                channel_id,
                patch: matty_api::ChannelPatch {
                    banner_info: Some(banner.clone()),
                    ..Default::default()
                },
            },
            ChannelEvent::SetNotifications {
                muted,
                notifications,
            } => matty_sync::Command::SetChannelNotifications {
                channel_id,
                props: crate::live::notify_props(*muted, notifications),
            },
            ChannelEvent::AddMembers(people) => matty_sync::Command::AddMembers {
                channel_id,
                user_ids: people.iter().map(|p| p.user_id.to_string()).collect(),
            },
            ChannelEvent::ConvertToPrivate => matty_sync::Command::ConvertToPrivate { channel_id },
            ChannelEvent::ConvertToPublic => matty_sync::Command::ConvertToPublic { channel_id },
            ChannelEvent::ConvertGroup { name, team_id } => matty_sync::Command::ConvertGroup {
                channel_id,
                team_id: team_id.to_string(),
                name: crate::directory::channel_handle(name),
                display_name: name.to_string(),
            },
            ChannelEvent::Close => matty_sync::Command::CloseDirect { channel_id },
            ChannelEvent::FindCommonTeams => matty_sync::Command::CommonTeams { channel_id },
            _ => return,
        };
        live.send(command);
    }

    /// A search typed in a popped-out search's box runs here.
    fn search(
        &mut self,
        pane: &Entity<RightPaneView>,
        query: &SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(live) = self.live.as_mut() {
            live.close_thread();
            if !query.is_empty() && !self.offline {
                live.search(query);
            }
        }
        let mut model = searching(query, self.live.as_ref());
        model.searching &= !query.is_empty() && !self.offline;
        pane.update(cx, |pane, cx| pane.set_search(model, window, cx));
        self.set_title(window, cx);
    }

    /// What the thread pane asks for.
    fn pane_event(
        &mut self,
        pane: &Entity<RightPaneView>,
        event: &RightPaneEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let channel = self.target.channel().clone();
        // As for the channel's edits: a newer one supersedes Undo.
        if let RightPaneEvent::SaveEdit { post, .. } = event {
            crate::edit_undo::superseded(post, cx);
        }
        // A listing's own threads open and close in its window.
        match event {
            RightPaneEvent::OpenThread(root) => {
                // Sync lets the listing go while its thread shows, as in
                // the main window, so a refresh can't replace the thread.
                if let Some(live) = self.live.as_mut() {
                    live.close_listing();
                    live.open_thread(root);
                }
                return;
            }
            RightPaneEvent::Back => {
                if let Some(live) = self.live.as_mut() {
                    live.close_thread();
                }
                // The pane shows its copy of the listing; sync loads it
                // fresh. A search stays as it was.
                if !matches!(self.target, Target::Search(_)) {
                    self.opened = false;
                    self.open_with_sync(window, cx);
                }
                return;
            }
            RightPaneEvent::Search(query) => return self.search(pane, query, window, cx),
            RightPaneEvent::SearchMine => {
                let query = self
                    .live
                    .as_ref()
                    .and_then(|live| crate::main_window::mine_query(live, None));
                if let Some(query) = query {
                    self.search(pane, &query.into(), window, cx);
                }
                return;
            }
            RightPaneEvent::SearchScope { all, query } => {
                if let Some(live) = self.live.as_mut() {
                    live.set_search_all_teams(*all);
                }
                return self.search(pane, query, window, cx);
            }
            RightPaneEvent::SearchMore => {
                if let Some(model) = self.live.as_mut().and_then(Live::search_more) {
                    pane.update(cx, |pane, cx| pane.set_search(model, window, cx));
                }
                return;
            }
            _ => {}
        }
        let ask = match event {
            RightPaneEvent::WaitingPutAway(root) => {
                let root = root.clone();
                return self.toasts.update(cx, |toasts, cx| {
                    toasts.push(
                        "waiting-put-away",
                        Notice::new(crate::t!("notice-waiting-put-away"))
                            .action(crate::t!("notice-undo"), move |_, cx| {
                                crate::right_pane::set_waiting_shown(&root, true, cx)
                            })
                            .timeout(std::time::Duration::from_secs(6)),
                        cx,
                    );
                });
            }
            RightPaneEvent::MentionsHandled(ids) => {
                let ids = ids.clone();
                let count = ids.len();
                return self.toasts.update(cx, |toasts, cx| {
                    toasts.push(
                        "mentions-handled",
                        Notice::new(crate::t!("pane-mentions-handled-all", count = count))
                            .action(crate::t!("pane-undo"), move |_, cx| {
                                crate::saved_done::set_mentions(&ids, false, cx)
                            })
                            .timeout(std::time::Duration::from_secs(8)),
                        cx,
                    );
                });
            }
            RightPaneEvent::Notice(text) => {
                let text = text.clone();
                return self.toasts.update(cx, |toasts, cx| {
                    toasts.push(
                        "channel-notice",
                        Notice::new(text).timeout(std::time::Duration::from_secs(4)),
                        cx,
                    );
                });
            }
            RightPaneEvent::CopyThreadEmails { ids, partial } => {
                let Some(live) = self.live.as_ref() else {
                    return;
                };
                let found = crate::main_window::thread_emails(live, ids);
                if !found.0.is_empty() {
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(found.0.join(", ")));
                }
                let text = crate::main_window::thread_emails_notice(&found, *partial);
                self.toast("channel-notice", text, cx);
                return;
            }
            RightPaneEvent::MentionPeople { ids, partial } => {
                let Some(live) = self.live.as_ref() else {
                    return;
                };
                match crate::main_window::thread_mentions(live, ids) {
                    Some((text, cut)) => {
                        pane.update(cx, |pane, cx| pane.append_to_reply(&text, window, cx));
                        if cut {
                            self.toast("channel-notice", t!("notice-mention-cut"), cx);
                        } else if *partial {
                            self.toast("channel-notice", t!("notice-mention-loaded"), cx);
                        }
                    }
                    None => self.toast("channel-notice", t!("notice-mention-nobody"), cx),
                }
                return;
            }
            RightPaneEvent::Close => return self.close(window, cx),
            RightPaneEvent::Slash(request) => return self.slash(request, cx),
            RightPaneEvent::Offline(action) => Some(Ask::Offline(action)),
            RightPaneEvent::OpenLink(url) => Some(Ask::OpenLink(url.clone())),
            RightPaneEvent::OpenDirect { user_id, .. } => Some(Ask::OpenDirect(user_id.clone())),
            RightPaneEvent::ReplyPrivately {
                user_id,
                post,
                quote,
            } => Some(Ask::ReplyPrivately {
                user_id: user_id.clone(),
                post: post.clone(),
                quote: quote.clone(),
            }),
            RightPaneEvent::ViewProfile(profile) => {
                Some(Ask::ViewProfile(Box::new(profile.clone())))
            }
            RightPaneEvent::Forward(post) => Some(Ask::Forward {
                channel: self
                    .live
                    .as_ref()
                    .and_then(|live| live.post_channel(post))
                    .map_or_else(|| channel.clone(), SharedString::from),
                post: post.clone(),
            }),
            RightPaneEvent::Jump { channel, post } => Some(Ask::Show {
                channel: channel.clone(),
                post: Some(post.clone()),
            }),
            RightPaneEvent::Burn(request) => Some(Ask::Burn(request.clone())),
            RightPaneEvent::ContinueInChannel { channel, quote } => Some(Ask::ContinueInChannel {
                channel: channel.clone(),
                quote: quote.clone(),
            }),
            RightPaneEvent::SaveMentionList { name, ids, partial } => Some(Ask::SaveMentionList {
                name: name.clone(),
                ids: ids.clone(),
                partial: *partial,
            }),
            _ => None,
        };
        if let Some(ask) = ask {
            return self.ask(ask, cx);
        }
        match event {
            RightPaneEvent::CopyLink(post) => return self.copy_link(post, cx),
            RightPaneEvent::CopyTitledLink { post, text } => {
                return self.copy_titled_link(post, text, cx);
            }
            RightPaneEvent::CopyTitledLinks(links) => return self.copy_titled_links(links, cx),
            RightPaneEvent::CopyChecklist(items) => {
                match crate::channel::checklist(items, |post| self.permalink(post)) {
                    Some(text) => {
                        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
                        self.toast("copy-link", t!("notice-checklist-copied"), cx);
                    }
                    None => self.toast("copy-link", t!("notice-link-failed"), cx),
                }
                return;
            }
            RightPaneEvent::CopyQuote(quote) => return self.copy_quote(quote, cx),
            RightPaneEvent::OpenInBrowser(post) => {
                if let Some(link) = self.permalink(post) {
                    cx.open_url(&link);
                }
                return;
            }
            RightPaneEvent::MarkUnread(post) => return self.mark_unread(post, cx),
            RightPaneEvent::Remind { post, at } => return self.remind(post, *at, cx),
            RightPaneEvent::OpenFile(id) => return self.download_file(id, cx),
            RightPaneEvent::CopyPublicLink(id) => return self.copy_public_link(id, cx),
            RightPaneEvent::CopyImage { file, .. } => return self.copy_file_image(file, cx),
            RightPaneEvent::CopyLoadedImage(image) => return self.copy_image(image, cx),
            RightPaneEvent::Upload { id, name, source } => {
                let job = crate::live::UploadJob::new(
                    channel.to_string(),
                    name.to_string(),
                    source.clone(),
                );
                return self.start_upload(id.clone(), job, window, cx);
            }
            RightPaneEvent::RetryUpload(id) => {
                if let Some(job) = self.live.as_ref().and_then(|live| live.upload_job(id)) {
                    self.start_upload(id.clone(), job, window, cx);
                }
                return;
            }
            _ => {}
        }
        let Some(live) = self.live.as_mut() else {
            if let RightPaneEvent::PreviewLink(url) = event {
                let card = crate::preview::link_card(url);
                pane.update(cx, |pane, cx| pane.set_link_preview(url, card, cx));
            }
            return;
        };
        let command = match event {
            RightPaneEvent::Reply {
                root,
                text,
                files,
                unfurl,
                remind,
                to_channel,
            } => {
                let channel_id = live.thread_channel().unwrap_or_else(|| channel.to_string());
                // "Reply and send to the channel" (#2029): the copy first,
                // without the files, which stay in the thread.
                if to_channel.is_some() && !text.trim().is_empty() {
                    live.send(matty_sync::Command::SendPost {
                        pending_post_id: String::new(),
                        channel_id: channel_id.clone(),
                        root_id: String::new(),
                        message: text.to_string(),
                        file_ids: Vec::new(),
                        local_files: Vec::new(),
                        props: crate::embeds::send_props(*unfurl),
                        kind: String::new(),
                        priority: None,
                    });
                }
                let (file_ids, local_files) = live.take_files(files);
                let pending = match (remind, live.me_user()) {
                    (Some(due), Some(me)) => {
                        let pending = crate::nudges::pending_id(&me.id);
                        crate::nudges::arm_pending(&pending, &channel_id, root, text, *due, cx);
                        pending
                    }
                    _ => String::new(),
                };
                matty_sync::Command::SendPost {
                    pending_post_id: pending,
                    channel_id,
                    root_id: root.to_string(),
                    message: text.to_string(),
                    file_ids,
                    local_files,
                    props: crate::embeds::send_props(*unfurl),
                    kind: String::new(),
                    priority: None,
                }
            }
            RightPaneEvent::Schedule {
                channel,
                root,
                text,
                files,
                at,
            } => {
                let (file_ids, _) = live.take_files(files);
                matty_sync::Command::Schedule(Box::new(matty_api::models::ScheduledPost {
                    channel_id: channel.to_string(),
                    root_id: root.to_string(),
                    message: text.to_string(),
                    file_ids,
                    scheduled_at: *at,
                    ..Default::default()
                }))
            }
            RightPaneEvent::SuggestAuthors(term) => matty_sync::Command::SuggestPeople {
                term: term.to_string(),
                team_id: live.team().map(str::to_string),
                channel_id: None,
            },
            RightPaneEvent::SuggestPeople(term) => matty_sync::Command::SuggestPeople {
                term: term.to_string(),
                team_id: live.team().map(str::to_string),
                channel_id: live.thread_channel(),
            },
            RightPaneEvent::PreviewLink(url) if live.link_previews() => {
                matty_sync::Command::LoadLinkPreview {
                    url: url.to_string(),
                }
            }
            RightPaneEvent::SaveDraft(save) => matty_sync::Command::SaveDraft {
                channel_id: save.key.channel_id.to_string(),
                root_id: save.key.root_id.to_string(),
                message: save.text.to_string(),
                file_ids: live.file_ids(&save.files),
            },
            RightPaneEvent::CancelUpload(id) => return live.cancel_upload(id),
            RightPaneEvent::ViewImages(ids) => {
                for (id, image) in live.full_images(ids) {
                    pane.update(cx, |pane, cx| pane.set_full_image(&id, image, cx));
                }
                return;
            }
            RightPaneEvent::SetSaved { post, saved } => return live.set_saved(post, *saved),
            RightPaneEvent::SetPinned { post, pinned } => return live.set_pinned(post, *pinned),
            RightPaneEvent::ToggleFollow { root, following } => {
                return live.follow_thread(root, *following);
            }
            RightPaneEvent::LoadOlderReplies(root) => return live.load_older_replies(root),
            RightPaneEvent::PostAction(choice) => {
                let update = live.run_post_action(choice);
                return self.apply_update(update, window, cx);
            }
            RightPaneEvent::DismissEphemeral(post) => {
                let update = live.dismiss_ephemeral(post);
                return self.apply_update(update, window, cx);
            }
            RightPaneEvent::Acknowledge { post, acknowledged } => {
                matty_sync::Command::Acknowledge {
                    post_id: post.to_string(),
                    acknowledged: *acknowledged,
                }
            }
            RightPaneEvent::ToggleReaction { post, emoji } => matty_sync::Command::ToggleReaction {
                post_id: post.to_string(),
                emoji_name: crate::transcript::emoji_name(emoji),
            },
            RightPaneEvent::SaveEdit {
                post,
                text,
                file_ids,
                uploads,
            } => matty_sync::Command::EditPost {
                post_id: post.to_string(),
                message: text.to_string(),
                file_ids: live.edit_files(file_ids.clone(), uploads),
            },
            RightPaneEvent::Delete(post) => {
                crate::held_deletes::delete_command(post, live.post_is_mine(post), cx)
            }
            RightPaneEvent::Retry(post) => matty_sync::Command::Retry {
                pending_post_id: post.to_string(),
            },
            RightPaneEvent::Discard(post) => {
                crate::nudges::cancel(post, cx);
                matty_sync::Command::Discard {
                    pending_post_id: post.to_string(),
                }
            }
            _ => return,
        };
        live.send(command);
    }

    /// The channel view.
    pub fn channel_view(&self) -> Option<&Entity<ChannelView>> {
        match &self.content {
            Content::Channel(view) => Some(view),
            Content::Thread(_) => None,
        }
    }
}

impl Render for PopOutView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Split panes share the main window's frame.
        if self.host != Host::Split {
            crate::decoded_images::frame_drawn(window, cx);
        }
        let theme = UiTheme::read(cx).clone();
        if self.host == Host::Split {
            // The main window's selection root and toasts are around it.
            let content = match &self.content {
                Content::Channel(view) => crate::main_window::channel_pane(view),
                Content::Thread(pane) => crate::main_window::cached_pane(pane),
            };
            return div()
                .key_context(actions::SPLIT_PANE)
                .track_focus(&self.focus)
                .on_action(cx.listener(|this, _: &actions::MarkChannelRead, _, cx| {
                    this.kept_unread = false;
                    cx.emit(PaneEvent::MarkRead);
                }))
                .size_full()
                .relative()
                .flex()
                .flex_col()
                .child(content)
                .into_any_element();
        }
        let title = self.title(cx);
        let view = cx.weak_entity();
        let content = match &self.content {
            Content::Channel(view) => crate::main_window::channel_pane(view),
            Content::Thread(pane) => crate::main_window::cached_pane(pane),
        };
        let root = div()
            .key_context(actions::POP_OUT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &CloseWindow, window, cx| this.close(window, cx)))
            .on_action(|_: &actions::ToggleFullScreen, window, _| window.toggle_fullscreen())
            .on_action(|_: &actions::ToggleDarkMode, _, cx| crate::toggle_dark_mode(cx))
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(theme.colors.background)
            .text_color(theme.colors.foreground)
            .font_family(theme.fonts.body.clone())
            .type_style(style::UI, &theme)
            .color_emoji()
            .child(
                TitleBar::new()
                    .page(true)
                    .h(px(style::metrics::TITLE_BAR_HEIGHT))
                    .on_close(move |_, window, cx| {
                        view.update(cx, |this, cx| this.close(window, cx)).ok();
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .justify_center()
                            .truncate()
                            .text_color(theme.colors.muted_foreground)
                            .child(title),
                    ),
            )
            .child(
                div().flex_1().min_h_0().w_full().child(
                    selection_root("pop-out.selection")
                        .size_full()
                        .child(content),
                ),
            )
            .child(self.interactive_dialog.clone())
            .child(self.toasts.clone());
        crate::chrome::window_frame(root).into_any_element()
    }
}

/// What the toast says once a reminder is set, in the main window or a
/// pop-out.
pub(crate) fn reminder_notice(at: crate::channel::RemindAt, cx: &App) -> SharedString {
    use crate::channel::RemindAt;
    match at {
        RemindAt::At(at) => crate::scheduled::reminder_label(
            at * 1000,
            &crate::clock::now(),
            crate::settings::ClockFormat::current(cx),
        ),
        RemindAt::In30Minutes => t!("notice-reminder-30-minutes"),
        RemindAt::In1Hour => t!("notice-reminder-1-hour"),
        RemindAt::In2Hours => t!("notice-reminder-2-hours"),
        RemindAt::Tomorrow => t!("notice-reminder-tomorrow"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::TestAppContext;

    #[test]
    fn a_saved_place_names_its_target() {
        let bounds = WindowGeometry {
            x: 10.,
            y: 20.,
            width: 700.,
            height: 600.,
            maximized: false,
            fullscreen: false,
        };
        let channel = PopOutPlace {
            server: "https://a".into(),
            channel_id: "c".into(),
            root_id: None,
            bounds,
        };
        let thread = PopOutPlace {
            root_id: Some("r".into()),
            ..channel.clone()
        };
        assert_eq!(Target::of(&channel), Target::Channel("c".into()));
        assert_eq!(
            Target::of(&thread),
            Target::Thread {
                root: "r".into(),
                channel: "c".into()
            }
        );
        assert!(Target::Channel("c".into()).is("https://a", &channel));
        assert!(!Target::Channel("c".into()).is("https://b", &channel));
        assert!(!Target::Channel("c".into()).is("https://a", &thread));
    }

    #[gpui_kit::test]
    fn a_popped_out_channel_sees_new_posts_like_the_main_window(cx: &mut TestAppContext) {
        use std::sync::Arc;

        cx.update(crate::test_support::init);
        let mut main = Live::with_channel_for_tests();
        let (fork, _) = main.fork();
        // The engine's own stream stays out of it: the test hands both
        // windows the same change sets.
        let (_keep, quiet) = async_channel::unbounded();
        let model = main.open(main.row("c").unwrap());
        let main_window =
            cx.add_window(|window, cx| ChannelView::new(Some(model), "me", window, cx));
        let server = main.server().to_owned();
        let popped = cx.add_window(|window, cx| {
            PopOutView::new(
                Target::Channel("c".into()),
                server,
                Some((fork, quiet)),
                Host::Window,
                window,
                cx,
            )
        });
        cx.run_until_parked();

        let bodies = |cx: &mut TestAppContext| {
            let main = main_window
                .update(cx, |view, _, _| {
                    view.model().map(|model| {
                        model
                            .posts
                            .iter()
                            .map(|p| p.body.to_string())
                            .collect::<Vec<_>>()
                    })
                })
                .unwrap()
                .unwrap_or_default();
            let popped = popped
                .update(cx, |view, _, cx| {
                    let channel = view.channel_view().unwrap().read(cx);
                    channel
                        .model()
                        .map(|model| {
                            model
                                .posts
                                .iter()
                                .map(|p| p.body.to_string())
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default()
                })
                .unwrap();
            (main, popped)
        };
        let post = |id: &str, channel_id: &str, message: &str| matty_api::models::Post {
            id: id.into(),
            channel_id: channel_id.into(),
            user_id: "someone".into(),
            message: message.into(),
            create_at: 1_700_000_000_000,
            ..Default::default()
        };
        let mut posts = vec![post("p1", "c", "hello")];
        for next in [None, Some(post("p2", "c", "a new message"))] {
            posts.extend(next);
            let change = matty_sync::ChangeSet::Posts {
                channel_id: "c".into(),
                posts: Arc::from(posts.clone()),
            };
            // The main window applies it as `MainWindow::apply_update` does.
            let update = main.apply(&change);
            main_window
                .update(cx, |view, window, cx| match update.channel {
                    Some(ChannelUpdate::Replace(model)) => view.set_model(Some(*model), window, cx),
                    Some(ChannelUpdate::Patch { appended, .. }) => view.append_posts(appended, cx),
                    None => {}
                })
                .unwrap();
            popped
                .update(cx, |view, window, cx| view.apply(&change, window, cx))
                .unwrap();
            cx.run_until_parked();
        }
        let (main_bodies, popped_bodies) = bodies(cx);
        assert_eq!(main_bodies, ["hello", "a new message"]);
        assert_eq!(popped_bodies, main_bodies);

        // The window saved its place, and closing it forgets it.
        let saved = |cx: &mut TestAppContext| {
            cx.update(|cx| SettingsStore::global(cx).read(cx).get().popouts.len())
        };
        assert_eq!(saved(cx), 1);
        popped
            .update(cx, |view, window, cx| view.close(window, cx))
            .unwrap();
        cx.run_until_parked();
        assert_eq!(saved(cx), 0);
    }

    /// A Copy image that can't be had says so in the pop-out, in its own
    /// toast stack, as the main window does.
    #[gpui_kit::test]
    fn a_failed_copy_image_shows_a_toast_in_the_pop_out(cx: &mut TestAppContext) {
        cx.update(crate::test_support::init);
        let main = Live::with_channel_for_tests();
        let (fork, _) = main.fork();
        let (_keep, quiet) = async_channel::unbounded();
        let server = main.server().to_owned();
        let popped = cx.add_window(|window, cx| {
            PopOutView::new(
                Target::Channel("c".into()),
                server,
                Some((fork, quiet)),
                Host::Window,
                window,
                cx,
            )
        });
        cx.run_until_parked();
        let toast_shown = |cx: &mut TestAppContext| {
            popped
                .update(cx, |view, _, cx| {
                    view.toasts.read(cx).contains("copy-image")
                })
                .unwrap()
        };
        popped
            .update(cx, |view, _, cx| view.copy_file_image(&"f1".into(), cx))
            .unwrap();
        assert!(!toast_shown(cx), "the original is on its way");
        let missing = matty_sync::ChangeSet::ImageMissing {
            file_id: "f1".into(),
            size: matty_sync::ImageSize::Original,
        };
        popped
            .update(cx, |view, window, cx| view.apply(&missing, window, cx))
            .unwrap();
        assert!(toast_shown(cx), "Couldn't copy the image");
    }
}
