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

mod host;
mod slash;

use std::collections::HashSet;
use std::time::Duration;

use gpui_kit::base::v_flex;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, EventEmitter, FocusHandle,
    Global, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, SharedString,
    Styled as _, Task, WeakEntity, Window, WindowBounds, WindowHandle, WindowOptions, div, point,
    px, size,
};

use crate::actions::{self, CloseWindow};
use crate::channel::{ChannelEvent, ChannelView};
use crate::composer_draft::{DraftBook, DraftKey};
use crate::interactive_dialog::InteractiveDialogView;
use crate::live::{Live, Update};
use crate::main_window::ConnectionState;
use crate::messaging_help::MessagingHelpView;
use crate::right_pane::{
    PoppedListing, RightPaneContent, RightPaneEvent, RightPaneView, SearchModel,
};
use crate::settings::{PopOutPlace, SettingsChanged, SettingsStore, WindowGeometry};
use crate::sidebar::ChannelKind;
use crate::style::{self, TypeStyleExt as _};
use crate::surface::{PostEvent, PostHost as _};
use crate::ui::{markdown::selection_root, theme::UiTheme, title_bar::TitleBar, toast::ToastState};
use crate::window_host::{WindowHost as _, show_files, show_search};
use crate::{decoded_images, main_window, preview, settings, t};
use matty_notify::AppState;
use matty_sync::{ChangeSet, Command, DownloadState};

const DEFAULT_SIZE: (f32, f32) = (720., 760.);
/// The smallest a pop-out gets: one column of messages and a composer.
const MIN_SIZE: (f32, f32) = (400., 360.);
/// How long a pop-out waits after a post before it checks whether the
/// user saw it, as the main window does (#145).
const VIEW_DEBOUNCE: Duration = Duration::from_secs(1);

/// What a pop-out shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Channel(SharedString),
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
            Self::Thread { root, .. } => Some(root),
            _ => None,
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
    /// The pop-out that asks, whose window says how it went.
    pub from: WeakEntity<PopOutView>,
}

#[derive(Clone, Debug)]
pub enum Ask {
    /// Show the channel at `post`, and the thread under `root` for a reply
    /// the channel leaves to its thread.
    Show {
        channel: SharedString,
        post: SharedString,
        root: Option<SharedString>,
    },
    OpenLink(SharedString),
    /// The direct message with this user id.
    OpenDirect(SharedString),
    Pinned(SharedString),
    Info(SharedString),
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
    /// Offline, the user asked for this action (as sync names it).
    Offline(&'static str),
    /// A slash command for the main window: search, sign out, or a
    /// preference (#210).
    Slash(crate::slash::Request),
    /// What a channel view asks that only the main window does, for that
    /// view's channel.
    Channel {
        view: Entity<ChannelView>,
        event: Box<ChannelEvent>,
    },
    /// The same for a thread or listing.
    Pane {
        pane: Entity<RightPaneView>,
        event: Box<RightPaneEvent>,
    },
    /// Text typed here was held or set aside in the settings, whichever
    /// server is shown: its timer and the Drafts list follow.
    TextKept,
}

impl Ask {
    /// Whether it takes the user to the main window: somewhere to go or a
    /// dialog there. The rest leaves them in the window they are in.
    pub(crate) fn brings_forward(&self) -> bool {
        use crate::burn::BurnRequest;
        match self {
            Self::Show { .. }
            | Self::OpenLink(_)
            | Self::OpenDirect(_)
            | Self::Pinned(_)
            | Self::Info(_)
            | Self::Files(_)
            | Self::Forward { .. }
            | Self::ForwardMany { .. } => true,
            Self::Offline(_) | Self::TextKept => false,
            Self::Slash(request) => !matches!(request, crate::slash::Request::CollapsePreviews(_)),
            Self::Channel { event, .. } => !matches!(
                **event,
                ChannelEvent::SetMuted(_)
                    | ChannelEvent::MuteFor(_)
                    | ChannelEvent::NotifyOnly(..)
                    | ChannelEvent::AlsoSend { .. }
                    | ChannelEvent::MoveIntoThread { .. }
                    | ChannelEvent::Post(PostEvent::Burn(
                        BurnRequest::Reveal(_) | BurnRequest::Expired(_)
                    ))
                    | ChannelEvent::WantChannels
            ),
            Self::Pane { event, .. } => !matches!(
                **event,
                RightPaneEvent::SaveResults(_)
                    | RightPaneEvent::Post(PostEvent::Burn(
                        BurnRequest::Reveal(_) | BurnRequest::Expired(_)
                    ))
            ),
        }
    }

    /// Whether a view asks by itself, so nobody waits for an answer.
    pub(crate) fn unasked(&self) -> bool {
        use crate::burn::BurnRequest::Expired;
        match self {
            Self::Channel { event, .. } => matches!(
                **event,
                ChannelEvent::WantChannels | ChannelEvent::Post(PostEvent::Burn(Expired(_)))
            ),
            Self::Pane { event, .. } => {
                matches!(**event, RightPaneEvent::Post(PostEvent::Burn(Expired(_))))
            }
            _ => false,
        }
    }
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
    /// The same, with this text in its reply box.
    ReplyWith {
        root: SharedString,
        text: SharedString,
    },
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

type WhenOpen = Box<dyn FnOnce(&mut App)>;

/// The open pop-outs and what the app knows about them.
#[derive(Default)]
struct PopOuts {
    windows: Vec<WindowHandle<PopOutView>>,
    /// Pop-outs asked for whose windows have not opened yet, by server and
    /// target, so a second quick request doesn't open a second window, with
    /// what waits for the window.
    opening: Vec<(String, Target, Vec<WhenOpen>)>,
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
            decoded_images::window_closed(id, cx);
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

/// Counts `window` among the open pop-outs, as [`open`] does.
#[cfg(test)]
pub(crate) fn opened_for_tests(window: WindowHandle<PopOutView>, cx: &mut App) {
    pop_outs(cx).windows.push(window);
}

/// Shows what the book has for `key` in the pop-outs whose composer holds
/// it. Files stay out: a window sends only those it knows from its own sync.
pub(crate) fn refresh_draft(key: &DraftKey, cx: &mut App) {
    if DraftBook::get(cx, key).is_some_and(|kept| !kept.uploads.is_empty()) {
        return;
    }
    for (handle, ..) in open_windows(cx) {
        handle
            .update(cx, |pop_out, window, cx| {
                if pop_out.draft_key(cx).as_ref() != Some(key) {
                    return;
                }
                match &pop_out.content {
                    Content::Channel(view) => {
                        view.update(cx, |view, cx| view.refresh_draft(window, cx))
                    }
                    Content::Thread(pane) => {
                        pane.update(cx, |pane, cx| pane.refresh_draft(window, cx))
                    }
                }
            })
            .ok();
    }
}

/// Whether a pop-out's composer holds `key`'s draft with something in it.
pub(crate) fn shows_draft(key: &DraftKey, cx: &App) -> bool {
    open_windows(cx).iter().any(|(handle, ..)| {
        handle.read(cx).is_ok_and(|pop_out| match &pop_out.content {
            Content::Channel(view) => view.read(cx).shows_draft(key, cx),
            Content::Thread(pane) => pane.read(cx).shows_draft(key, cx),
        })
    })
}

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

/// The open pop-outs, each with what it shows and on which server.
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

/// Runs `act` in the window `view` is in: its pop-out's, brought forward,
/// else `window`, the main one.
pub(crate) fn in_its_window(
    view: &Entity<ChannelView>,
    window: &mut Window,
    cx: &mut App,
    act: impl FnOnce(&mut Window, &mut App),
) {
    let popped = open_windows(cx).into_iter().find(|(handle, ..)| {
        handle
            .read(cx)
            .is_ok_and(|pop_out| pop_out.channel_view() == Some(view))
    });
    match popped {
        Some((handle, ..)) => {
            handle
                .update(cx, |_, window, cx| {
                    window.activate_window();
                    act(window, cx)
                })
                .ok();
        }
        None => act(window, cx),
    }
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

/// Whether Matty can open a second window here. A phone has one window, and
/// so has a browser tab: what offers one is left out there, since asking
/// for it did nothing.
pub fn available() -> bool {
    !cfg!(target_family = "wasm") && !gpui_kit::is_mobile()
}

/// Opens `target` in a window of its own, or brings forward the one that
/// already shows it. `live` is the main window's sync; without one only
/// the preview's fixtures can pop out.
pub fn open(live: Option<&Live>, target: Target, cx: &mut App) {
    open_then(live, target, cx, |_| {});
}

/// [`open`], then `shown` once a window shows `target`: what moves out of
/// the main window leaves it only when its window opened (#2166).
pub fn open_then(
    live: Option<&Live>,
    target: Target,
    cx: &mut App,
    shown: impl FnOnce(&mut App) + 'static,
) {
    if live.is_none() && !preview::enabled() {
        return;
    }
    let server = live
        .map(|live| live.server().to_owned())
        .unwrap_or_default();
    if activate(&server, &target, cx) {
        return shown(cx);
    }
    let mut opening = pop_outs(cx).opening.iter_mut();
    if let Some((.., waiting)) = opening.find(|(on, open, _)| *on == server && *open == target) {
        return waiting.push(Box::new(shown));
    }
    let fork = live.map(Live::fork);
    cx.defer(move |cx| open_window(fork, server, target, None, Box::new(shown), cx));
}

/// Opens again the pop-outs saved for `live`'s server, once a run, when
/// its sidebar is in.
pub fn restore(live: &Live, cx: &mut App) {
    let server = live.server().to_owned();
    if !pop_outs(cx).restored.insert(server.clone()) {
        return;
    }
    let places: Vec<PopOutPlace> = settings::get(cx)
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
        cx.defer(move |cx| {
            open_window(
                Some(fork),
                server,
                target,
                Some(place.bounds),
                Box::new(|_| {}),
                cx,
            )
        });
    }
}

/// The notification policy's view of what the user sees, when a pop-out
/// has focus: its channel or thread, not the main window's.
pub fn seen_by_focused(app: AppState, cx: &App) -> AppState {
    let Some(active) = cx.active_window() else {
        return app;
    };
    let focused = open_windows(cx)
        .into_iter()
        .find(|(handle, ..)| AnyWindowHandle::from(*handle).window_id() == active.window_id());
    match focused {
        Some((_, _, target)) => AppState {
            focused: true,
            visible_channel: match &target {
                Target::Channel(channel) => Some(channel.to_string()),
                _ => None,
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
            window.activate_window_with_token(clicked.activation_token.clone());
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

/// `bounds` moved and shrunk onto a display when its title bar is on
/// none of `displays`, as when the display it was saved on is gone
/// (#2166). The first display is the primary one.
fn on_a_display(bounds: Bounds<Pixels>, displays: &[Bounds<Pixels>]) -> Bounds<Pixels> {
    // The middle of the title bar, which the user drags the window by.
    let grip = point(bounds.center().x, bounds.origin.y + px(16.));
    if displays.is_empty() || displays.iter().any(|display| display.contains(&grip)) {
        return bounds;
    }
    let display = displays[0];
    let size = size(
        bounds.size.width.min(display.size.width),
        bounds.size.height.min(display.size.height),
    );
    Bounds::centered_at(display.center(), size)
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
            let mut displays: Vec<_> = cx
                .displays()
                .iter()
                .map(|display| display.bounds())
                .collect();
            if let Some(primary) = cx.primary_display() {
                displays.insert(0, primary.bounds());
            }
            let bounds = on_a_display(bounds, &displays);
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
    #[cfg(target_os = "windows")]
    let display_id = saved.and_then(|_| crate::display_of(bounds, cx));
    WindowOptions {
        #[cfg(target_os = "windows")]
        display_id,
        window_bounds: Some(bounds),
        window_min_size: Some(size(px(MIN_SIZE.0), px(MIN_SIZE.1))),
        app_id: Some(crate::APP_ID.into()),
        ..style::title_bar_window_options()
    }
}

fn open_window(
    live: Option<(Live, async_channel::Receiver<ChangeSet>)>,
    server: String,
    target: Target,
    saved: Option<WindowGeometry>,
    done: WhenOpen,
    cx: &mut App,
) {
    let options = window_options(saved, cx);
    let shown = target.clone();
    let request = (server.clone(), target);
    let waiting = (request.0.clone(), request.1.clone(), vec![done]);
    pop_outs(cx).opening.push(waiting);
    let opened = cx.open_window(options, |window, cx| {
        crate::apply_theme(window, cx);
        cx.new(|cx| PopOutView::new(shown, server, live, Host::Window, window, cx))
    });
    cx.spawn(async move |cx| match opened.await {
        Ok(handle) => cx.update(|cx| {
            let waiting = opened_or_failed(&request, cx);
            // Closed windows' handles go as new ones come.
            let mut windows = std::mem::take(&mut pop_outs(cx).windows);
            windows.push(handle);
            windows.retain(|window| window.read(cx).is_ok());
            pop_outs(cx).windows = windows;
            for done in waiting {
                done(cx);
            }
        }),
        Err(error) => {
            cx.update(|cx| opened_or_failed(&request, cx));
            tracing::warn!(%error, "could not open a window");
        }
    })
    .detach();
}

/// The window for `request` is no longer opening: what waited for it.
fn opened_or_failed((server, target): &(String, Target), cx: &mut App) -> Vec<WhenOpen> {
    pop_outs(cx)
        .opening
        .extract_if(.., |(on, open, _)| on == server && open == target)
        .flat_map(|(.., waiting)| waiting)
        .collect()
}

/// What a pane pop-out shows before sync answers: the preview's
/// fixtures, or an empty listing.
fn first_content(target: &Target, preview: bool, live: Option<&Live>) -> Option<RightPaneContent> {
    let listed = |fixtures: fn() -> Vec<crate::right_pane::ListedPost>| {
        if preview { fixtures() } else { Vec::new() }
    };
    match target {
        Target::Thread { root, channel } => preview::thread(channel, root)
            .map(|thread| RightPaneContent::Thread(std::rc::Rc::new(thread))),
        Target::Listing(PoppedListing::Saved) => {
            Some(RightPaneContent::Saved(listed(preview::saved)))
        }
        Target::Listing(PoppedListing::Mentions) => {
            Some(RightPaneContent::Mentions(listed(preview::mentions)))
        }
        Target::Pinned(channel) | Target::Files(channel) => {
            let model = preview::channel(channel).filter(|_| preview);
            let (channel_name, direct) = match (live.and_then(|live| live.row(channel)), &model) {
                (Some(row), _) => (row.name.clone(), row.kind.is_direct()),
                (None, Some(model)) => (model.name.clone(), model.kind.is_direct()),
                (None, None) => (SharedString::default(), false),
            };
            Some(if matches!(target, Target::Pinned(_)) {
                RightPaneContent::Pinned {
                    channel_name,
                    direct,
                    posts: model.as_ref().map(preview::pinned).unwrap_or_default(),
                }
            } else {
                RightPaneContent::ChannelFiles {
                    channel_name,
                    direct,
                    // `None` while they load.
                    files: model.as_ref().map(preview::channel_files),
                }
            })
        }
        Target::Listing(_) | Target::Search(_) | Target::Channel(_) => None,
    }
}

/// A search about to run, or the preview's results for it.
fn searching(query: &SharedString, live: Option<&Live>) -> SearchModel {
    let preview = preview::enabled();
    SearchModel {
        results: if preview {
            preview::search(query)
        } else {
            Vec::new()
        },
        searching: !preview,
        this_computer: false,
        all_teams: live.and_then(Live::search_scope),
        query: query.clone(),
        ..Default::default()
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
    interactive_dialog: Entity<InteractiveDialogView>,
    /// The message box's help, in a window of its own.
    messaging_help: Entity<MessagingHelpView>,
    focus: FocusHandle,
    /// The channel opened with sync: its sidebar row was known.
    opened: bool,
    /// The user marked the channel unread here; it is not viewed again
    /// until the window closes (#146).
    kept_unread: bool,
    /// The thread the user saw when this window last looked.
    thread_seen: Option<SharedString>,
    /// A dialog blocked the channel when this window was last drawn.
    was_covered: bool,
    /// The file whose public link this window asked for, to copy when it
    /// comes.
    asked_public_link: Option<SharedString>,
    /// The panes waiting on a PDF this window fetches for its viewer.
    pdf_waiters: Vec<crate::window_host::PdfWaiter>,
    /// The connection is down for good; actions that need it are refused.
    offline: bool,
    _changes: Option<Task<()>>,
    _typing_task: Option<Task<()>>,
    _view_task: Option<Task<()>>,
}

impl EventEmitter<PaneEvent> for PopOutView {}

impl PopOutView {
    /// The draft its composer holds, a channel's or a thread's.
    pub(crate) fn draft_key(&self, cx: &App) -> Option<DraftKey> {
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
        live: Option<(Live, async_channel::Receiver<ChangeSet>)>,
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

    /// The commands its sync sent that `pick` takes.
    #[cfg(test)]
    pub(crate) fn sent_for_tests<T>(&self, pick: impl Fn(&Command) -> Option<T>) -> Vec<T> {
        let live = self.live.as_ref().expect("signed in");
        live.sent.borrow().iter().filter_map(pick).collect()
    }

    /// Its server turns out not to schedule messages.
    #[cfg(test)]
    pub(crate) fn without_schedule_for_tests(&mut self) {
        let live = self.live.as_mut().expect("signed in");
        live.server_features_for_tests(crate::priority::Features::default());
    }

    pub(crate) fn new(
        target: Target,
        server: String,
        live: Option<(Live, async_channel::Receiver<ChangeSet>)>,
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
            None if preview::enabled() => "Arya".into(), // i18n-ignore: preview data
            None => t!("popout-you"),
        };
        let directory = match &live {
            Some(live) => live.directory(),
            None if preview::enabled() => preview::sidebar()
                .categories
                .into_iter()
                .flat_map(|category| category.rows)
                .collect(),
            None => std::sync::Arc::default(),
        };
        let categories = live.as_ref().map(Live::move_targets).unwrap_or_default();
        let content = match &target {
            Target::Channel(id) => {
                let model = (live.is_none()).then(|| preview::channel(id)).flatten();
                let view = cx.new(|cx| ChannelView::new(model, me, window, cx));
                view.update(cx, |view, cx| {
                    view.set_directory(directory);
                    view.set_categories(categories, cx);
                    view.set_split_controls(host == Host::Split, cx);
                });
                cx.subscribe_in(&view, window, Self::channel_event).detach();
                Content::Channel(view)
            }
            _ => {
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
        #[cfg(not(target_family = "wasm"))]
        cx.on_app_quit(|this: &mut Self, cx| this.save_draft_on_quit(cx))
            .detach();
        // Closing stops what this window held open with sync.
        cx.on_release(|this, _| {
            if let Some(live) = this.live.as_mut() {
                live.close_view();
            }
        })
        .detach();
        let toasts = cx.new(ToastState::new);
        let focus = cx.focus_handle();
        let interactive_dialog = cx.new(|_| InteractiveDialogView::new());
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
            messaging_help: cx.new(|_| MessagingHelpView::new()),
            focus,
            opened: false,
            kept_unread: false,
            thread_seen: None,
            was_covered: false,
            asked_public_link: None,
            pdf_waiters: Vec::new(),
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
                crate::dialog_layer::focus_lost(&this.focus, window, cx);
            })
            .detach();
        }
        this.kept_unread = this.keeps_unread(cx);
        this.open_with_sync(window, cx);
        this.set_title(window, cx);
        this.remember_place(window, cx);
        this
    }

    /// The app is quitting: what was typed since the last save goes now.
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn save_draft_on_quit(
        &mut self,
        cx: &mut Context<Self>,
    ) -> impl Future<Output = ()> + use<> {
        let left = match &self.content {
            Content::Channel(view) => view.update(cx, |view, cx| view.unsaved_draft(cx)),
            Content::Thread(pane) => pane.update(cx, |pane, cx| pane.unsaved_draft(cx)),
        };
        let saved = self
            .live
            .as_ref()
            .map(|live| live.save_on_quit(left.into_iter().collect()));
        async move {
            if let Some(saved) = saved {
                saved.await;
            }
        }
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
        match &self.target {
            // These look in the shown team, known once the sidebar is.
            Target::Files(_) | Target::Listing(PoppedListing::Mentions) | Target::Search(_)
                if live.team().is_none() =>
            {
                return;
            }
            Target::Channel(id) => {
                let (Some(row), Content::Channel(view)) = (live.row(id), &self.content) else {
                    return;
                };
                let model = live.open(row);
                view.update(cx, |view, cx| view.set_model(Some(model), window, cx));
            }
            Target::Thread { root, .. } => {
                live.open_thread(root);
            }
            Target::Listing(PoppedListing::Saved) => live.show_saved(),
            Target::Listing(PoppedListing::Mentions) => live.show_mentions(),
            Target::Pinned(channel) => live.show_pinned(channel),
            Target::Files(channel) => live.show_files_of(channel),
            Target::Search(query) => live.search(query),
            Target::Listing(_) => return,
        }
        self.opened = true;
        self.set_title(window, cx);
    }

    /// The window's title, followed by its server's name when more than
    /// one server is signed in to, so two servers' `#general` differ
    /// (#2166).
    fn title(&self, cx: &App) -> SharedString {
        let title = self.place_title(cx);
        let servers = &settings::get(cx).servers;
        match servers.iter().find(|saved| saved.server == self.server) {
            Some(saved) if servers.len() > 1 => t!(
                "popout-on-server",
                title = title.to_string(),
                server = saved.label().to_owned()
            ),
            _ => title,
        }
    }

    /// The channel's name, or the thread's channel.
    fn place_title(&self, cx: &App) -> SharedString {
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
        let listed = match &self.content {
            Content::Thread(pane) => pane.read(cx).content(),
            Content::Channel(_) => None,
        };
        let shown = match name {
            Some((name, ChannelKind::Direct { .. } | ChannelKind::Group { .. })) => {
                name.to_string()
            }
            Some((name, _)) => format!("#{name}"),
            None => match listed {
                Some(RightPaneContent::Thread(thread)) => thread.place().to_string(),
                Some(
                    RightPaneContent::Pinned {
                        channel_name,
                        direct,
                        ..
                    }
                    | RightPaneContent::ChannelFiles {
                        channel_name,
                        direct,
                        ..
                    },
                ) => crate::right_pane::place_label(channel_name, *direct).to_string(),
                _ => String::new(),
            },
        };
        match (&self.target, shown.is_empty()) {
            (Target::Listing(PoppedListing::Mentions), _) => t!("popout-mentions"),
            (Target::Listing(_), _) => t!("popout-saved"),
            // The search typed here last, else the one it opened with.
            (Target::Search(query), _) => {
                let shown = match listed {
                    Some(RightPaneContent::Search(model)) => &model.query,
                    _ => query,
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
        let maximized = window.is_maximized();
        #[cfg(target_os = "windows")]
        let Some(bounds) = main_window::window_geometry::bounds_to_save(window, maximized) else {
            return;
        };
        #[cfg(not(target_os = "windows"))]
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
                maximized,
                fullscreen: false,
            },
        };
        let (server, target) = (self.server.clone(), self.target.clone());
        settings::note(cx, |settings| {
            match settings
                .popouts
                .iter_mut()
                .find(|saved| target.is(&server, saved))
            {
                Some(saved) => *saved = place,
                None => settings.popouts.push(place),
            }
        });
    }

    /// The user closed this pop-out: it does not open again at launch.
    fn forget_place(&mut self, cx: &mut Context<Self>) {
        let (server, target) = (self.server.clone(), self.target.clone());
        settings::change(cx, |settings| {
            settings.popouts.retain(|saved| !target.is(&server, saved))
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

    /// Whether the user keeps this channel unread (#1852): read now, what
    /// comes next stays unread again.
    fn keeps_unread(&self, cx: &App) -> bool {
        matches!(&self.target, Target::Channel(id) if settings::get(cx).keeps_unread(id))
    }

    /// Puts the caret in the composer.
    pub fn focus_composer(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Content::Channel(view) = &self.content {
            view.update(cx, |view, cx| view.focus_composer(window, cx));
        }
    }

    pub fn open_find(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Content::Channel(view) = &self.content {
            view.update(cx, |view, cx| view.open_find(window, cx));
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

    fn apply(&mut self, change: &ChangeSet, window: &mut Window, cx: &mut Context<Self>) {
        let seen = matches!(change, ChangeSet::ThreadList { .. })
            .then(|| self.seen_thread(window, cx))
            .flatten();
        let Some(live) = self.live.as_mut() else {
            return;
        };
        if let Some(change) = crate::interactive_dialog::DialogChange::from_change(change) {
            // A split pane shares the main window, whose own dialog opens.
            let here =
                self.host == Host::Window && cx.active_window() == Some(window.window_handle());
            let sources = || live.menu_sources();
            self.interactive_dialog.update(cx, |dialog, cx| {
                dialog.apply(change, here, sources, window, cx)
            });
        }
        let update = live.apply_seeing(change, seen.as_deref());
        crate::offline::take_back(change, &self.toasts, cx);
        if let Some(view) = self.channel_view().cloned() {
            view.update(cx, |view, cx| view.date_refused(change, cx));
        }
        self.apply_update(update, window, cx);
        self.slash_change(change, window, cx);
    }

    /// Shows what sync's latest change means for this window.
    fn apply_update(&mut self, mut update: Update, window: &mut Window, cx: &mut Context<Self>) {
        if update.signed_out {
            return self.close(window, cx);
        }
        if update.categories.is_some() {
            self.open_with_sync(window, cx);
            let live = self.live.as_ref();
            let directory = live.map(Live::directory).unwrap_or_default();
            match &self.content {
                Content::Channel(view) => {
                    let categories = live.map(Live::move_targets).unwrap_or_default();
                    let favorite = live.is_some_and(|live| live.is_favorite(self.target.channel()));
                    view.update(cx, |view, cx| {
                        view.set_directory(directory);
                        view.set_categories(categories, cx);
                        view.set_favorite(favorite, cx);
                    })
                }
                Content::Thread(pane) => pane.update(cx, |pane, _| pane.set_directory(directory)),
            }
            self.set_title(window, cx);
        }
        if let Some(state) = &update.connection {
            let away = *state != ConnectionState::Online;
            self.offline = state.is_offline();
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
                if let Some(thread) = update.thread.take() {
                    pane.update(cx, |pane, cx| pane.set_thread(thread, cx));
                    retitle = true;
                }
                if let Some(root) = update.thread_failed.take() {
                    pane.update(cx, |pane, cx| pane.thread_failed(root, cx));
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
                if let Some(files) = update.channel_files.take() {
                    show_files(pane, files, cx);
                }
                if let Some(model) = update.search.take() {
                    show_search(pane, model, window, cx);
                }
                if let Some(names) = update.thread_typing.take() {
                    typing |= !names.is_empty();
                    pane.update(cx, |pane, cx| pane.set_typing(names, cx));
                }
                if let Some((term, people)) = update.suggested.take() {
                    pane.update(cx, |pane, cx| pane.set_suggested(term, people, cx));
                }
                if let Some((url, card)) = update.link_preview.take() {
                    pane.update(cx, |pane, cx| pane.set_link_preview(&url, card, cx));
                }
                if let Some((id, image)) = update.full_image.take() {
                    pane.update(cx, |pane, cx| pane.set_full_image(&id, image, cx));
                }
                if let Some(bytes) = update.max_file_size.take() {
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
        if let Some((file_id, state)) = update.download.take() {
            // The card keeps in step; the main window opens the file and says
            // where it went.
            use crate::attachments::FileDownload;
            let state = match state {
                DownloadState::Progress { received, total } => {
                    FileDownload::Downloading { received, total }
                }
                DownloadState::Done(path) => FileDownload::Saved(path),
                DownloadState::Failed(_) => FileDownload::Failed,
            };
            self.set_download(file_id, state, cx);
        }
        if let Some(arrival) = &update.arrived
            && matches!(&self.target, Target::Channel(id) if *id == arrival.event.channel_id)
        {
            self.view_later(window, cx);
        }
        self.apply_answers(&mut update, window, cx);
        if let Some(error) = update.action_refused {
            let text = t!("notice-integration-refused", error = error.to_string());
            self.say("pop-out.action-refused", text, cx);
        }
    }

    /// The channel view's part of an update.
    fn show_channel(
        view: &Entity<ChannelView>,
        update: &mut Update,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        view.update(cx, |view, cx| {
            if let Some(name) = update.renamed.take() {
                view.rename(name, window, cx);
            }
            if let Some(channel) = update.channel.take() {
                crate::window_host::update_posts(view, channel, window, cx);
            }
            if let Some((at_start, at_end, failed)) = update.history {
                view.set_history(at_start, at_end, failed, cx);
            }
            if let Some(failed) = update.posts_failed {
                view.set_load_failed(failed, cx);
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
            if let Some((date, post)) = update.date_jump.take() {
                view.date_found(&date, post, window, cx);
            }
            if let Some(people) = update.addable.take() {
                view.set_addable(people, cx);
            }
            if let Some((group_id, people, _)) = update.group_members.take() {
                let ids: Vec<_> = people.into_iter().map(|person| person.user_id).collect();
                view.set_group_members(&group_id, &ids, window, cx);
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
                view.set_full_image(&id, image, cx);
            }
            if let Some(bytes) = update.max_file_size {
                view.set_max_file_size(bytes);
            }
        });
    }

    /// Views the channel on the server when this window has focus and
    /// shows its newest post, so a channel only counts as read while the
    /// user can see it (#145). In split view the main window decides,
    /// since only it knows which pane has focus.
    fn view_if_seen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.host == Host::Split {
            return cx.emit(PaneEvent::CheckSeen);
        }
        self.see_thread(window, cx);
        let (Target::Channel(id), Content::Channel(view)) = (&self.target, &self.content) else {
            return;
        };
        let Some(live) = &self.live else {
            return;
        };
        let unread = live.row(id).is_some_and(|row| row.unread);
        if unread
            && !self.kept_unread
            && !self.any_dialog_open(cx)
            && window.is_window_active()
            && view.read(cx).at_newest(cx)
        {
            live.send(Command::ViewChannel {
                channel_id: id.to_string(),
                prev_channel_id: String::new(),
            });
        }
    }

    /// The thread the user sees in this window, whose new replies are read
    /// as they come, as in the main window's right pane.
    fn seen_thread(&self, window: &Window, cx: &App) -> Option<SharedString> {
        let Content::Thread(pane) = &self.content else {
            return None;
        };
        if !window.is_window_active() || self.kept_unread || self.any_dialog_open(cx) {
            return None;
        }
        match pane.read(cx).content() {
            Some(RightPaneContent::Thread(thread)) => Some(thread.root.id.clone()),
            _ => None,
        }
    }

    /// Reads the new replies of the thread the user sees.
    fn see_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let seen = self.seen_thread(window, cx);
        self.thread_seen.clone_from(&seen);
        if let (Some(root), Some(live)) = (seen, &mut self.live) {
            let update = live.see_thread(&root);
            self.apply_update(update, window, cx);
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
            from: cx.weak_entity(),
        };
        requests(cx).update(cx, |_, cx| cx.emit(request));
    }

    /// What the main window just asked of the server for this one is this
    /// one's to say when refused.
    pub(crate) fn claim_refusals(&self) {
        if let Some(live) = &self.live {
            live.claim_refusals();
        }
    }

    /// The main window shows another server, so it can't do what was asked
    /// here.
    pub(crate) fn say_other_server(&self, cx: &mut Context<Self>) {
        let server = settings::get(cx)
            .servers
            .iter()
            .find(|saved| saved.server == self.server)
            .map_or_else(|| self.server.clone(), |saved| saved.label().to_owned());
        let text = t!("popout-other-server", server = server);
        self.say("pop-out.other-server", text, cx);
    }

    /// The thread under `root` in a window of its own, from this one.
    fn pop_out_thread(&mut self, root: SharedString, cx: &mut Context<Self>) {
        let channel = self.target.channel().clone();
        open(self.live.as_ref(), Target::Thread { root, channel }, cx);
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
            if !query.is_empty() {
                live.search(query);
            }
        }
        let mut model = searching(query, self.live.as_ref());
        model.searching &= !query.is_empty();
        pane.update(cx, |pane, cx| pane.set_search(model, window, cx));
        self.set_title(window, cx);
    }

    /// A dialog of this pane blocks its transcript (#2164).
    pub fn any_dialog_open(&self, cx: &App) -> bool {
        self.interactive_dialog.read(cx).is_open()
            || self.messaging_help.read(cx).handle.is_open()
            || match &self.content {
                Content::Channel(view) => view.read(cx).any_dialog_open(cx),
                Content::Thread(pane) => pane.read(cx).any_dialog_open(cx),
            }
    }

    /// The thread or listing it shows.
    #[cfg(test)]
    pub(crate) fn pane(&self) -> Option<&Entity<RightPaneView>> {
        match &self.content {
            Content::Channel(_) => None,
            Content::Thread(pane) => Some(pane),
        }
    }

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
            decoded_images::frame_drawn(window, cx);
        }
        if self.seen_thread(window, cx) != self.thread_seen {
            cx.defer_in(window, |this, window, cx| this.see_thread(window, cx));
        }
        // A dialog closed over unread posts: they are seen now.
        let covered = self.any_dialog_open(cx);
        if std::mem::replace(&mut self.was_covered, covered) && !covered {
            self.view_later(window, cx);
        }
        let theme = UiTheme::read(cx).clone();
        let content = match &self.content {
            Content::Channel(view) => main_window::cached_pane(view),
            Content::Thread(pane) => main_window::cached_pane(pane),
        };
        if self.host == Host::Split {
            // The main window's selection root and toasts are around it.
            return v_flex()
                .key_context(actions::SPLIT_PANE)
                .track_focus(&self.focus)
                .on_action(cx.listener(|this, _: &actions::MarkChannelRead, _, cx| {
                    this.kept_unread = this.keeps_unread(cx);
                    cx.emit(PaneEvent::MarkRead);
                }))
                .size_full()
                .relative()
                .child(content)
                .into_any_element();
        }
        let title = self.title(cx);
        let root = v_flex()
            .key_context(actions::POP_OUT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &CloseWindow, window, cx| this.close(window, cx)))
            .on_action(|_: &actions::ToggleFullScreen, window, _| window.toggle_fullscreen())
            .on_action(|_: &actions::ToggleDarkMode, _, cx| crate::toggle_dark_mode(cx))
            .on_action(cx.listener(
                |this, _: &crate::messaging_help::ShowMessagingHelp, window, cx| {
                    this.messaging_help.update(cx, |help, cx| {
                        help.open(crate::messaging_help::Page::default(), window, cx)
                    });
                },
            ))
            .size_full()
            .relative()
            .bg(theme.colors.background)
            .text_color(theme.colors.foreground)
            .font_family(theme.fonts.body.clone())
            .type_style(style::UI, &theme)
            .color_emoji()
            .child(
                TitleBar::new()
                    .page(true)
                    .h(px(style::metrics::TITLE_BAR_HEIGHT))
                    .on_close(cx.listener(move |this, _, window, cx| this.close(window, cx)))
                    .child(
                        div()
                            .fill_w()
                            .flex()
                            .justify_center()
                            .truncate()
                            .text_color(theme.colors.muted_foreground)
                            .child(title),
                    ),
            )
            .child(
                div().fill_h().w_full().child(
                    selection_root("pop-out.selection")
                        .size_full()
                        .child(content),
                ),
            )
            .child(self.interactive_dialog.clone())
            .child(crate::messaging_help::help_dialog(
                &self.messaging_help,
                window,
                cx,
            ))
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
    use crate::live::ChannelUpdate;
    use gpui_kit::TestAppContext;

    #[test]
    fn a_saved_place_off_every_display_comes_back_onto_the_primary_one() {
        let primary = Bounds::new(point(px(0.), px(0.)), size(px(1440.), px(900.)));
        let side = Bounds::new(point(px(1440.), px(0.)), size(px(1920.), px(1080.)));
        let on_side = Bounds::new(point(px(2000.), px(100.)), size(px(720.), px(760.)));
        assert_eq!(on_a_display(on_side, &[primary, side]), on_side);
        // The side display is gone: the window opens centred on the primary,
        // no larger than it.
        let gone = Bounds::new(point(px(2000.), px(100.)), size(px(1600.), px(1000.)));
        let moved = on_a_display(gone, &[primary]);
        assert_eq!(moved.size, size(px(1440.), px(900.)));
        assert_eq!(moved.center(), primary.center());
        // A title bar above the display's top edge can't be dragged either.
        let above = Bounds::new(point(px(100.), px(-400.)), size(px(720.), px(760.)));
        assert!(primary.contains(&on_a_display(above, &[primary]).origin));
    }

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

        let bodies = |view: &ChannelView| -> Vec<String> {
            let posts = &view.model().unwrap().posts;
            posts.iter().map(|p| p.body.to_string()).collect()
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
        let main = main_window.update(cx, |view, _, _| bodies(view));
        assert_eq!(main.unwrap(), ["hello", "a new message"]);
        let popped_bodies = popped.update(cx, |view, _, cx| {
            bodies(view.channel_view().unwrap().read(cx))
        });
        assert_eq!(popped_bodies.unwrap(), ["hello", "a new message"]);

        // The window saved its place, and closing it forgets it.
        let saved =
            |cx: &mut TestAppContext| cx.update(|cx| crate::settings::get(cx).popouts.len());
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
            .update(cx, |view, _, cx| {
                view.copy_file_image(&"f1".into(), None, cx)
            })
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

    /// `c` popped out, or in split view, over a sync the test speaks for.
    fn shown(
        host: Host,
        cx: &mut TestAppContext,
    ) -> (WindowHandle<PopOutView>, gpui_kit::VisualTestContext) {
        cx.update(crate::test_support::init);
        let main = Live::with_channel_for_tests();
        let (fork, _) = main.fork();
        let (keep, quiet) = async_channel::unbounded();
        std::mem::forget(keep);
        let server = main.server().to_owned();
        let target = Target::Channel("c".into());
        let window = cx.add_window(|window, cx| {
            PopOutView::new(target, server, Some((fork, quiet)), host, window, cx)
        });
        window
            .update(cx, |_, window, _| window.activate_window())
            .unwrap();
        cx.run_until_parked();
        let cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        (window, cx)
    }

    fn sidebar(channel: matty_model::sidebar::SidebarChannel, favorite: bool) -> ChangeSet {
        use crate::live::tests::{change, section};
        let mut favorites = section("fav", Vec::new());
        favorites.kind = "favorites".into();
        let mut own = section("garden", Vec::new());
        if favorite {
            favorites.channels = vec![channel];
        } else {
            own.channels = vec![channel];
        }
        change::sidebar("t", [favorites, own])
    }

    /// A pop-out's header follows its channel: the star, the name, and the
    /// categories Move to offers.
    #[gpui_kit::test]
    fn a_pop_outs_header_follows_its_channel(cx: &mut TestAppContext) {
        let (window, mut cx) = shown(Host::Window, cx);
        let mut channel = crate::live::tests::channel("c", "O", 0, 0);
        let mut header = |change: &ChangeSet| {
            window
                .update(&mut cx, |pop_out, window, cx| {
                    pop_out.apply(change, window, cx);
                    let view = pop_out.channel_view().unwrap().clone();
                    let (_, commands) = view.update(cx, |view, cx| view.commands(cx));
                    let moves = commands
                        .iter()
                        .any(|command| command.id == "channel.menu.move.garden");
                    let model = view.read(cx).model().unwrap();
                    (model.favorite, model.name.to_string(), moves)
                })
                .unwrap()
        };
        assert_eq!(
            header(&sidebar(channel.clone(), false)),
            (false, "c".into(), false)
        );
        channel.display_name = "Garden Club".into();
        assert_eq!(
            header(&sidebar(channel, true)),
            (true, "Garden Club".into(), true)
        );
        let starred = window
            .update(&mut cx, |pop_out, window, cx| {
                let view = pop_out.channel_view().unwrap().clone();
                let event = ChannelEvent::ToggleFavorite(false);
                pop_out.own_channel_event(&view, &event, window, cx);
                view.read(cx).model().unwrap().favorite
            })
            .unwrap();
        assert!(!starred, "the star shows what was just chosen");
    }

    fn form() -> ChangeSet {
        ChangeSet::OpenDialog(std::sync::Arc::new(matty_api::models::OpenDialogRequest {
            url: "https://hook.example.com/submit".into(),
            ..Default::default()
        }))
    }

    /// An integration's dialog opens once: split view's second pane leaves
    /// it to the window it is in.
    #[gpui_kit::test]
    fn a_split_pane_leaves_dialogs_to_its_window(cx: &mut TestAppContext) {
        for (host, opens) in [(Host::Split, false), (Host::Window, true)] {
            let (window, mut cx) = shown(host, cx);
            window
                .update(&mut cx, |pane, window, cx| {
                    pane.apply(&form(), window, cx);
                    assert_eq!(pane.any_dialog_open(cx), opens);
                })
                .unwrap();
        }
    }

    /// A message that comes while a dialog covers the pop-out is read once
    /// the dialog is gone.
    #[gpui_kit::test]
    fn a_dialog_over_a_pop_out_keeps_new_messages_unread(cx: &mut TestAppContext) {
        use crate::live::tests::{change, channel, written};
        let (window, mut cx) = shown(Host::Window, cx);
        let viewed = |cx: &mut gpui_kit::VisualTestContext| {
            crate::surface::draw(cx);
            cx.executor().advance_clock(VIEW_DEBOUNCE * 2);
            cx.run_until_parked();
            window
                .update(cx, |pop_out, window, cx| {
                    pop_out.view_if_seen(window, cx);
                    let views = pop_out.sent_for_tests(|command| {
                        matches!(command, Command::ViewChannel { .. }).then_some(())
                    });
                    !views.is_empty()
                })
                .unwrap()
        };
        window
            .update(&mut cx, |pop_out, window, cx| {
                pop_out.apply(&form(), window, cx);
                let post = matty_api::models::Post {
                    create_at: 1_700_000_000_000,
                    ..written("p1", "c", "ada", "hello")
                };
                pop_out.apply(&change::posts("c", [post]), window, cx);
                pop_out.apply(&sidebar(channel("c", "O", 1, 0), false), window, cx);
            })
            .unwrap();
        assert!(!viewed(&mut cx), "the dialog covers it");
        window
            .update(&mut cx, |pop_out, window, cx| {
                let dialog = pop_out.interactive_dialog.clone();
                dialog.update(cx, |dialog, cx| dialog.cancel(window, cx));
            })
            .unwrap();
        assert!(viewed(&mut cx));
    }

    /// Text for a thread whose window is still opening waits for it.
    #[gpui_kit::test]
    fn everything_asked_of_an_opening_window_happens(cx: &mut TestAppContext) {
        cx.update(crate::test_support::init);
        // No sync: its thread would wake the window's as the test ends.
        preview::set("1".into());
        let done = std::rc::Rc::new(std::cell::Cell::new(0));
        for _ in 0..2 {
            let done = done.clone();
            cx.update(|cx| {
                open_then(None, Target::Channel("c".into()), cx, move |_| {
                    done.set(done.get() + 1)
                })
            });
        }
        cx.run_until_parked();
        assert_eq!(done.get(), 2);
        assert_eq!(cx.update(|cx| open_windows(cx).len()), 1);
    }
}
