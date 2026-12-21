//! The Matty GPUI app: windows, views, actions, keymap and settings.
//!
//! Every reusable component comes from gpuicn through [`ui`]; Mattermost
//! models, API calls and app state live in the plain-Rust crates below this
//! one (PLAN §2, §6.1).

#![allow(missing_docs)]

pub mod about;
pub mod account;
pub mod actions;
pub mod apps;
pub mod attachments;
pub mod avatars;
pub mod badge;
pub mod bookmarks;
pub mod browser;
#[cfg(target_family = "wasm")]
mod browser_decode;
pub mod burn;
#[cfg(not(target_family = "wasm"))]
mod calls;
#[cfg(target_family = "wasm")]
#[path = "calls_web.rs"]
mod calls;
pub mod categories;
pub mod channel;
pub mod channel_settings;
pub mod chrome;
pub mod clock;
#[cfg(not(target_family = "wasm"))]
mod code_colors;
pub mod composer_draft;
pub mod composer_history;
mod confirm;
pub mod contrast;
pub mod crash;
pub mod custom_status;
pub mod decoded_images;
pub mod deeplink;
mod dialog_layer;
pub mod directory;
pub mod dnd;
pub mod draft_link;
pub mod drafts;
pub mod edit_undo;
pub mod embeds;
pub mod emoji;
pub mod emoji_manager;
pub mod fd_limit;
pub mod fields;
pub mod file_preview;
pub mod file_rename;
pub mod find_bar;
pub mod flag;
pub mod fonts;
pub mod forward;
pub mod gifs;
pub mod held_deletes;
pub mod hidden_users;
pub mod i18n;
pub mod idle;
#[cfg(not(target_family = "wasm"))]
pub mod instance;
pub mod integrations;
pub mod interactive;
pub mod interactive_dialog;
#[cfg(target_os = "ios")]
mod ios_files;
pub mod issue_link;
mod later;
pub mod link_check;
mod link_status;
pub mod links;
pub mod live;
#[cfg(test)]
mod lockfile;
pub mod logging;
pub mod login;
pub mod login_item;
#[cfg(target_os = "macos")]
mod macos_close;
mod main_window;
pub mod mattermost_theme;
pub mod meetings;
mod memory_pressure;
pub mod memos;
pub mod menu;
pub mod menu_commands;
pub mod messaging_help;
pub mod nudges;
pub mod offline;
pub mod palette;
mod pane_part;
pub mod paused_summary;
pub mod pdf_viewer;
pub mod people_lists;
pub mod perf;
mod pointer_menu;
pub mod popout;
mod post_menu;
mod post_row;
pub mod preview;
pub mod priority;
pub mod profile;
pub mod profile_editor;
pub mod quiet_hours;
pub mod remote_images;
pub mod report;
pub mod right_pane;
pub mod saved_done;
pub mod saved_replies;
pub mod scheduled;
pub mod search_between;
pub mod secrets;
pub mod security;
mod selection_scope;
pub mod self_note;
pub mod send_online;
pub mod server_links;
pub mod servers;
pub mod settings;
pub mod sidebar;
mod site;
pub mod slash;
pub mod source_view;
#[cfg(not(target_family = "wasm"))]
mod spelling;
pub mod style;
pub mod surface;
pub mod switcher;
pub mod team_members;
pub mod team_settings;
pub mod teams;
pub mod thread_snooze;
pub mod threads;
pub mod timed_mute;
mod touch;
pub mod transcript;
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub mod tray;
#[cfg(target_os = "windows")]
mod tray_window;
mod ui;
#[cfg(not(target_family = "wasm"))]
mod updater;
#[cfg(target_family = "wasm")]
#[path = "updater_web.rs"]
mod updater;
pub mod url_handler;
mod usage;
pub mod user_groups;
pub mod user_notes;
pub mod watch;
#[cfg(target_family = "wasm")]
pub mod web_files;
mod web_keys;
#[cfg_attr(not(target_family = "wasm"), allow(dead_code))]
mod web_route;
#[cfg(target_family = "wasm")]
pub mod web_storage;
pub mod webhooks;
pub mod welcome;
mod when;
pub mod why_notified;
mod window_host;

use gpui_icons::LucideAssetSource;
use gpui_kit::{
    App, AppContext as _, Bounds, Entity, Task, Window, WindowAppearance, WindowBounds,
    WindowHandle, WindowOptions, point, px, size,
};
use settings::{SettingsStore, ThemeChoice, ThemeSource};
use style::title_bar_window_options;
use ui::theme::{ThemeMode, UiTheme};

/// This build's version, with the release tag's pre-release suffix.
pub const VERSION: &str = matty_update::CURRENT_VERSION;

/// The smallest window PLAN §4.1 supports.
pub const MIN_WINDOW: (f32, f32) = (480., 400.);
const DEFAULT_WINDOW: (f32, f32) = (1200., 800.);

static OFFLINE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The system started Matty at login ([`login_item::AT_LOGIN`]).
static AT_LOGIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static DEMO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static DEMO_SNAPSHOT: std::sync::OnceLock<&'static [u8]> = std::sync::OnceLock::new();
/// The IBM Plex files the web page downloaded beside the app (`fonts::plex`).
#[cfg(target_family = "wasm")]
static WEB_FONTS: std::sync::OnceLock<Vec<&'static [u8]>> = std::sync::OnceLock::new();
#[cfg(target_family = "wasm")]
static DEMO_CONNECT_URL: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Whether `matty --offline` started the app, or the web demo is open: the
/// cache shows without signing in, and nothing connects.
pub fn offline() -> bool {
    OFFLINE.load(std::sync::atomic::Ordering::Relaxed) || demo()
}

/// Whether the web demo's sample workspace is open.
pub(crate) fn demo() -> bool {
    DEMO.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn set_demo(on: bool) {
    DEMO.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The web demo's snapshot, which opens when no account is saved.
pub(crate) fn demo_snapshot() -> Option<&'static [u8]> {
    DEMO_SNAPSHOT.get().copied()
}

/// Leaves the web demo for the page where you sign in to your own server
/// (`https://karyalabs.dev/matty/app/` from the demo's host), when the page named
/// one. False when there is none, and the demo shows the sign-in card itself.
pub(crate) fn open_app_from_demo() -> bool {
    #[cfg(target_family = "wasm")]
    if let Some(url) = DEMO_CONNECT_URL.get() {
        return web_sys::window().is_some_and(|window| window.location().set_href(url).is_ok());
    }
    false
}

/// [`run`] with the cache of the last account and no network.
#[cfg(not(target_family = "wasm"))]
pub fn run_offline() {
    OFFLINE.store(true, std::sync::atomic::Ordering::Relaxed);
    run();
}

/// [`run`] for the login item's launch, which starts minimized when the
/// person asked for that.
#[cfg(not(target_family = "wasm"))]
pub fn run_at_login() {
    AT_LOGIN.store(true, std::sync::atomic::Ordering::Relaxed);
    run();
}

/// Starts the GPUI application and opens the main window. Blocks until the
/// app quits.
#[cfg(not(target_family = "wasm"))]
pub fn run() {
    run_with_links(Vec::new());
}

/// [`run`] over a sample workspace `matty-demo` wrote (the web demo's
/// `demo.sqlite`) instead of a saved account: nothing connects. For
/// screenshots and simulator runs without a server.
#[cfg(not(target_family = "wasm"))]
pub fn run_demo(snapshot: &'static [u8]) {
    let _ = DEMO_SNAPSHOT.set(snapshot);
    run_with_links(Vec::new());
}

/// [`run`], then handles `links` (a `mattermost://` or `matty://` URL given
/// on the command line) as if the OS had opened them. Links the OS opens
/// later arrive the same way, and so do later launches' links, through
/// [`instance`] (#84).
#[cfg(not(target_family = "wasm"))]
pub fn run_with_links(links: Vec<String>) {
    let (links_tx, links_rx) = async_channel::unbounded::<String>();
    for link in links {
        let _ = links_tx.try_send(link);
    }
    instance::listen(links_tx.clone());
    // GPUI Kit compiles its platform re-export out on iOS and Android, so a
    // mobile build opens GPUI's own platform.
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    let app = gpui_kit::platform::application().with_assets(LucideAssetSource);
    #[cfg(any(target_os = "ios", target_os = "android"))]
    let app = gpui_platform::application().with_assets(LucideAssetSource);
    // macOS calls this for a URL-scheme open, at launch or while running.
    app.on_open_urls(move |urls| {
        for url in urls {
            // The line that says where it opens comes from the channel's
            // reader, with the links a later launch or the command line
            // hands over.
            tracing::info!(link = %deeplink::redacted(&url), "the system opened a link");
            let _ = links_tx.try_send(url);
        }
    });
    // A dock click, while the app runs with its window closed, brings the
    // main window back (#614).
    app.on_reopen(|cx| {
        if cx.has_global::<MainHandle>() {
            show_main_window(cx, |_, _, _| {});
        }
    });
    app.run(move |cx: &mut App| {
        // Debug builds check that no image is fetched or read from the
        // media cache on this thread (#153).
        matty_api::rt::mark_ui_thread();
        launch(links_rx, cx);
    });
}

/// The web build's entry point: the same app on GPUI's browser platform,
/// drawn into the page's canvas. Returns at once; the browser drives it.
///
/// GPUI's web text system has no system fonts and falls back to IBM Plex
/// Sans for `.SystemUIFont`, which inputs use before the first render sets
/// Matty's own Plex. [`fonts::load`] adds the bundled Plex, the same files
/// as the desktop app's, in `launch` before any window opens, so the page
/// embeds no second copy of it. `webgl` skips WebGPU.
///
/// `demo` is a sample workspace `matty-demo` wrote; it opens instead of the
/// sign-in card while no account is saved. `connect_url` is the page its
/// "Connect your server" opens instead of the sign-in card. `fonts` are the
/// IBM Plex files the page downloaded beside the app. `site` is the text of
/// the host's `config.json` ([`site`](mod@site)).
///
/// `threads` runs GPUI's background tasks on web workers. It is off by
/// default: the main thread may not block in the browser, so when it meets a
/// lock a worker holds (GPUI Kit's text views share a channel with their
/// background parser), `Atomics.wait` traps and the app stops for good.
#[cfg(target_family = "wasm")]
pub fn run_web(
    webgl: bool,
    threads: bool,
    demo: Option<&'static [u8]>,
    connect_url: Option<String>,
    fonts: Vec<&'static [u8]>,
    site: Option<String>,
) {
    if let Some(site) = site {
        site::set(&site);
    }
    let _ = WEB_FONTS.set(fonts);
    if let Some(demo) = demo {
        let _ = DEMO_SNAPSHOT.set(demo);
    }
    if let Some(url) = connect_url {
        let _ = DEMO_CONNECT_URL.set(url);
    }
    gpui_kit::platform::web_init();
    web_keys::mend_option_keys();
    let backend = if webgl {
        gpui_kit::platform::WebBackendPreference::WebGl
    } else {
        gpui_kit::platform::WebBackendPreference::Auto
    };
    let platform = gpui_kit::web::WebPlatform::new_with_backend(threads, backend);
    // Image URLs load through the browser's fetch.
    let http_client = std::sync::Arc::new(platform.fetch_http_client());
    let app = gpui_kit::Application::with_platform(std::rc::Rc::new(platform))
        .with_http_client(http_client)
        .with_assets(LucideAssetSource);
    std::mem::forget(app.run_embedded(move |cx: &mut App| {
        // The browser opens no `mattermost://` links.
        let (_, links_rx) = async_channel::unbounded::<String>();
        launch(links_rx, cx);
    }));
}

/// Sets the app up and opens the main window, on either platform. `links`
/// are the `mattermost://` URLs to open.
fn launch(links: async_channel::Receiver<String>, cx: &mut App) {
    // Settings load after this, so their level applies just below.
    let logs = logging::init(logging::default_dir().as_deref(), Default::default());
    tracing::info!(version = VERSION, "matty starting");
    crash::install();
    i18n::init();
    // Every saved server runs its own engine, each with its own files.
    #[cfg(not(target_family = "wasm"))]
    fd_limit::raise();
    #[cfg(not(target_family = "wasm"))]
    code_colors::limit_search();
    // A cached pane keeps the cached views inside it when it redraws (the
    // messages while the composer changes, #818). Every cached view in Matty
    // observes the state it draws from.
    cx.set_nested_view_caching(
        std::env::var_os("MATTY_NESTED_VIEW_CACHING").is_none_or(|value| value != "0"),
    );
    ui::theme::init(cx);
    calm_caret(cx);
    i18n::install_builtin(cx);
    style::install_style(&style::Preset::default().style(), ThemeMode::Light, cx);
    let settings = SettingsStore::init(settings::default_path(), cx);
    // The browser other links go to while Matty is the default one.
    browser::set_chosen(settings.read(cx).get().links.browser.clone());
    #[cfg(target_family = "wasm")]
    settings::flush_on_page_hide();
    // The cache opens on the sync thread while the rest of the app and the
    // window set up (#791).
    main_window::start_early(cx);
    fonts::load(cx);
    memory_pressure::watch(cx);
    if let Some(logs) = logs {
        follow_log_level(&settings, logs, cx);
    }
    #[cfg(not(target_family = "wasm"))]
    follow_launch_at_login(&settings, cx);
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    follow_close_to_tray(&settings, cx);
    actions::bind(cx);
    calls::init(cx);
    report::init(cx);
    // Before the main window records this version as the last to run.
    if site::allows_usage_count() {
        usage::start(cx);
    }
    welcome::init(cx);
    #[cfg(not(target_family = "wasm"))]
    menu::init(cx);
    open_main_window(cx);
    cx.activate(true);
    follow_links(links, cx);
}

/// How long the caret blinks after the last keystroke, click or focus.
const CARET_BLINKS_FOR: std::time::Duration = std::time::Duration::from_secs(10);

/// The caret blinks for a while after each edit, then stays lit: a caret
/// that blinks forever redraws the window twice a second for as long as
/// the composer has focus, which is most of the time Matty is open (#795).
/// GTK stops after ten seconds by default too.
fn calm_caret(cx: &mut App) {
    use gpui_kit::component::Theme;
    Theme::global_mut(cx).cursor_blink =
        gpui_kit::base::input::CursorBlink::default().with_idle_timeout(CARET_BLINKS_FOR);
    Theme::sync_base(cx);
}

/// The main window while one is open. Closing it keeps the app running on
/// macOS, so a link or a dock click opens it again (#614).
struct MainHandle {
    window: gpui_kit::AnyWindowHandle,
    view: gpui_kit::WeakEntity<main_window::MainWindow>,
}

impl gpui_kit::Global for MainHandle {}

/// A test's stand-in for hiding the app when the main window closes, as
/// macOS does.
struct CloseHides {
    hide: std::rc::Rc<dyn Fn(&mut App)>,
}

impl gpui_kit::Global for CloseHides {}

/// Whether closing the main window hides the app instead.
fn close_hides(cx: &App) -> bool {
    cfg!(target_os = "macos") || cx.has_global::<CloseHides>()
}

struct ClosingFullscreen;
impl gpui_kit::Global for ClosingFullscreen {}

/// AppKit can ignore a hide while the window owns a full-screen Space.
/// Keep repeated close requests from toggling the window back into it.
fn exit_fullscreen_for_close(window: &Window, cx: &mut App) {
    cx.set_global(ClosingFullscreen);
    let (done, exited) = async_channel::bounded(1);
    #[cfg(target_os = "macos")]
    let observer = if cx.has_global::<CloseHides>() {
        None
    } else {
        macos_close::observe_exit(window, done.clone())
    };
    window.toggle_fullscreen();
    // The test platform completes the transition synchronously.
    if !window.is_fullscreen() {
        let _ = done.try_send(());
    }

    // Release the observer and allow another attempt if AppKit cancels.
    let timeout = cx
        .background_executor()
        .timer(std::time::Duration::from_secs(5));
    let watchdog = cx.spawn(async move |_| {
        timeout.await;
        done.close();
    });
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let _ = exited.recv().await;
        drop(watchdog);
        #[cfg(target_os = "macos")]
        drop(observer);
        cx.update(|cx| {
            cx.remove_global::<ClosingFullscreen>();
            let _ = handle.update(cx, |_, window, cx| {
                if !window.is_fullscreen() {
                    hide_for_close(cx);
                }
            });
        });
    })
    .detach();
}

/// Hides the app in place of closing the main window, once the close
/// event is over: AppKit sends deactivation events while it hides, and
/// they must not arrive while the app is borrowed.
fn hide_for_close(cx: &mut App) {
    cx.defer(|cx| match cx.try_global::<CloseHides>() {
        Some(close) => (close.hide.clone())(cx),
        None => cx.hide(),
    });
}

/// What runs in the main window once it is up.
type InMainWindow = Box<
    dyn FnOnce(
            &mut main_window::MainWindow,
            &mut Window,
            &mut gpui_kit::Context<main_window::MainWindow>,
        ) + Send,
>;
/// Waiting for the main window, which is closed or still opening: each
/// runs in it before its first frame.
static WAITING_FOR_WINDOW: std::sync::Mutex<Vec<InMainWindow>> = std::sync::Mutex::new(Vec::new());
/// The main window is on its way up: nothing opens a second one.
static WINDOW_OPENING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Brings the main window forward, opening a new one if the user closed
/// it, and runs `then` in it: at once in a window that is up, otherwise
/// before the new one's first frame, so nothing is dropped on the way and
/// nothing is drawn that the link is about to replace.
pub(crate) fn show_main_window(
    cx: &mut App,
    then: impl FnOnce(
        &mut main_window::MainWindow,
        &mut Window,
        &mut gpui_kit::Context<main_window::MainWindow>,
    ) + Send
    + 'static,
) {
    let open = cx
        .try_global::<MainHandle>()
        .is_some_and(|main| main.view.upgrade().is_some() && cx.windows().contains(&main.window));
    if !open {
        WAITING_FOR_WINDOW
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(Box::new(then));
        if !WINDOW_OPENING.swap(true, std::sync::atomic::Ordering::SeqCst) {
            open_main_window(cx);
        }
        cx.activate(true);
        return;
    }
    let Some((handle, view)) = cx
        .try_global::<MainHandle>()
        .map(|main| (main.window, main.view.clone()))
    else {
        return;
    };
    cx.activate(true);
    let _ = handle.update(cx, |_, window, cx| {
        #[cfg(target_os = "windows")]
        tray_window::show_if_hidden(window);
        window.activate_window();
        let _ = view.update(cx, |main, cx| then(main, window, cx));
    });
}

/// Runs what waited for the window, in it, before its first frame.
fn run_waiting_for_window(
    main: &gpui_kit::Entity<main_window::MainWindow>,
    window: &mut Window,
    cx: &mut App,
) {
    let waiting = std::mem::take(
        &mut *WAITING_FOR_WINDOW
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
    );
    for then in waiting {
        main.update(cx, |main, cx| then(main, window, cx));
    }
}

/// Where a link the OS or a later launch hands over goes, sorted before
/// the window moves (#2458): a page of the server shown or of a saved one,
/// a `matty://` link or an SSO hand-off is Matty's to show; a page of any
/// other site goes to the browser without the window coming forward, or
/// opening at all; anything else is ignored, with a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HandOver {
    Show,
    Forward,
    Ignore,
}

fn hand_over(link: &str, cx: &App) -> HandOver {
    // A second launch or a dock click with no link brings the window
    // forward, as before (#84, #614).
    if link.is_empty() {
        return HandOver::Show;
    }
    let Some(parsed) = deeplink::DeepLink::parse(link) else {
        tracing::info!(link = %deeplink::redacted(link), "ignored a link Matty does not handle");
        return HandOver::Ignore;
    };
    match parsed {
        deeplink::DeepLink::WebPage { host, path, .. } => {
            // The preview has one server and no saved ones, as the window
            // reads it (MainWindow::page_server).
            let (saved, shown) = if crate::preview::enabled() {
                (Vec::new(), Some(main_window::PREVIEW_SERVER.to_owned()))
            } else {
                page_inputs(cx)
            };
            let saved: Vec<&str> = saved.iter().map(String::as_str).collect();
            if matches!(
                server_links::page_server(&host, &path, shown.as_deref(), &saved),
                server_links::PageServer::Unsaved { .. }
            ) {
                HandOver::Forward
            } else {
                HandOver::Show
            }
        }
        _ => HandOver::Show,
    }
}

/// The servers saved in Settings and the one shown, by address.
fn page_inputs(cx: &App) -> (Vec<String>, Option<String>) {
    let store = settings::SettingsStore::global(cx);
    let settings = store.read(cx).get();
    let saved: Vec<String> = settings
        .servers
        .iter()
        .map(|server| server.server.clone())
        .collect();
    let shown = settings
        .current_server()
        .and_then(|index| saved.get(index).cloned());
    (saved, shown)
}

/// Hands each link the OS or a later launch opens to the main window, for
/// as long as the app runs, so a closed window does not drop them. A page
/// of another site goes straight to the browser.
fn follow_links(links: async_channel::Receiver<String>, cx: &mut App) {
    cx.spawn(async move |cx| {
        while let Ok(link) = links.recv().await {
            cx.update(|cx| match hand_over(&link, cx) {
                HandOver::Forward => browser::open(&link, cx),
                HandOver::Show => show_main_window(cx, move |main, window, cx| {
                    main.open_deep_link(&link, window, cx)
                }),
                HandOver::Ignore => {}
            });
        }
    })
    .detach();
}

/// The theme and in-memory settings, which every view reads as it draws.
#[cfg(test)]
pub(crate) fn init_for_tests(cx: &mut gpui_kit::App) {
    ui::theme::init(cx);
    settings::SettingsStore::init(None, cx);
}

/// Hooks for the crate's integration tests: the app set up as `launch` does
/// it, without logging, menus or a real window. Not part of Matty's API.
#[doc(hidden)]
pub mod test_support {
    use gpui_kit::{AnyView, App, AppContext as _, Window};

    pub(crate) struct TestWindow;
    impl gpui_kit::Global for TestWindow {}

    /// Themes, fonts, settings (in memory) and key bindings.
    pub fn init(cx: &mut App) {
        cx.set_global(TestWindow);
        crate::ui::theme::init(cx);
        crate::style::install_style(
            &crate::style::Preset::default().style(),
            crate::ui::theme::ThemeMode::Light,
            cx,
        );
        crate::fonts::load(cx);
        let settings = crate::settings::SettingsStore::init(None, cx);
        crate::browser::set_chosen(settings.read(cx).get().links.browser.clone());
        crate::actions::bind(cx);
        crate::calls::init(cx);
    }

    /// The main window's root view, for a test window to draw.
    pub fn main_window(window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|cx| crate::main_window::MainWindow::new(window, cx))
            .into()
    }

    /// Makes closing the main window hide the app, as on macOS, on any
    /// platform; the returned count goes up instead of hiding the test app.
    pub fn close_hides(cx: &mut App) -> std::rc::Rc<std::cell::Cell<usize>> {
        let hidden = std::rc::Rc::new(std::cell::Cell::new(0));
        let count = hidden.clone();
        cx.set_global(crate::CloseHides {
            hide: std::rc::Rc::new(move |_| count.set(count.get() + 1)),
        });
        hidden
    }

    /// Puts a stand-in tray icon up, as "close to tray" does on Linux and
    /// Windows when the desktop has a tray.
    /// The returned count goes up each time closing would send the window
    /// to the tray.
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    pub fn tray_up(cx: &mut App) -> std::rc::Rc<std::cell::Cell<usize>> {
        cx.set_global(crate::Shown {
            up: true,
            tray: None,
            badge: matty_notify::Badge::Clear,
            detail: String::new(),
        });
        let sent_to_tray = std::rc::Rc::new(std::cell::Cell::new(0));
        let count = sent_to_tray.clone();
        cx.set_global(crate::TrayClose(std::rc::Rc::new(move || {
            count.set(count.get() + 1)
        })));
        sent_to_tray
    }

    /// How many settings there are, how many are behind "More options", and
    /// those the search doesn't find by their title.
    pub fn unfound_settings(
        view: &AnyView,
        window: &mut Window,
        cx: &mut App,
    ) -> (usize, usize, Vec<String>) {
        main(view).update(cx, |main, cx| main.unfound_settings_for_tests(window, cx))
    }

    /// Whether the main window's sidebar marks `id` unread.
    pub fn is_unread(view: &AnyView, id: &str, cx: &App) -> bool {
        main(view).read(cx).is_unread_for_tests(id, cx)
    }

    /// Whether the main window's channel view counts itself shown: on
    /// screen, uncovered and focused, as for marking it read (#2006).
    pub fn channel_in_view(view: &AnyView, cx: &App) -> bool {
        main(view).read(cx).channel_in_view_for_tests(cx)
    }

    /// Split view's second channel and the bodies of its posts (#222).
    pub fn split(view: &AnyView, cx: &App) -> Option<(String, Vec<String>)> {
        main(view).read(cx).split_for_tests(cx)
    }

    fn main(view: &AnyView) -> gpui_kit::Entity<crate::main_window::MainWindow> {
        view.clone()
            .downcast::<crate::main_window::MainWindow>()
            .unwrap_or_else(|_| panic!("not the main window"))
    }

    /// Sync says the shown server's session expired.
    pub fn expire_session(view: &AnyView, window: &mut Window, cx: &mut App) {
        main(view).update(cx, |main, cx| main.expire_session_for_tests(window, cx));
    }

    /// The sign-in card up, if any: whether it adds a server, and its error.
    pub fn login_card(view: &AnyView, cx: &App) -> Option<(bool, Option<String>)> {
        main(view).read(cx).login_card_for_tests(cx)
    }

    /// Sync's teams became `teams` (by id, from the preview's), the first
    /// on screen with its sidebar.
    pub fn sync_teams(view: &AnyView, teams: &[&str], window: &mut Window, cx: &mut App) {
        let teams = crate::preview::teams()
            .into_iter()
            .filter(|team| teams.contains(&team.id.as_ref()))
            .collect();
        main(view).update(cx, |main, cx| main.sync_teams_for_tests(teams, window, cx));
    }

    /// The menu commands the palette last opened with: id, label and key.
    pub fn palette_commands(view: &AnyView, cx: &App) -> Vec<(String, String, Option<String>)> {
        main(view).read(cx).palette_commands_for_tests(cx)
    }

    /// The main pane's channel.
    pub fn main_channel(view: &AnyView, cx: &App) -> Option<String> {
        main(view).read(cx).main_channel_for_tests()
    }

    /// Whether the right pane's reply box shows its preview (#906).
    pub fn reply_previewed(view: &AnyView, cx: &App) -> bool {
        main(view).read(cx).reply_previewed_for_tests(cx)
    }

    /// The channels the sidebar marks with a draft, and its Drafts count.
    pub fn sidebar_drafts(view: &AnyView, cx: &App) -> (Vec<String>, usize) {
        let main = main(view).read(cx);
        let model = main.sidebar_model_for_tests(cx);
        let mut drafted: Vec<String> = model.drafted.iter().map(|id| id.to_string()).collect();
        drafted.sort();
        (drafted, model.drafts)
    }

    pub fn messaging_help_open(view: &AnyView, cx: &App) -> bool {
        main(view).read(cx).messaging_help_open_for_tests(cx)
    }

    /// Whether split view's second pane shows and has focus.
    pub fn second_pane_focused(view: &AnyView, cx: &App) -> bool {
        main(view).read(cx).second_focused()
    }

    /// Whether the main window's toast area holds a toast.
    pub fn toasts_shown(view: &AnyView, cx: &App) -> bool {
        main(view).read(cx).toasts_shown_for_tests(cx)
    }

    pub fn click_notification(
        view: &AnyView,
        channel: &str,
        post: &str,
        window: &mut Window,
        cx: &mut App,
    ) {
        main(view).update(cx, |main, cx| {
            main.click_notification_for_tests(channel, post, window, cx)
        });
    }

    /// Split view's second pane asks the main window for `ask`.
    pub fn split_ask(view: &AnyView, ask: crate::popout::Ask, cx: &mut App) {
        main(view).update(cx, |main, cx| main.split_ask_for_tests(ask, cx));
    }

    /// The channel in split view's second pane asks for `event`.
    pub fn split_event(view: &AnyView, event: crate::channel::ChannelEvent, cx: &mut App) {
        main(view).update(cx, |main, cx| main.split_event_for_tests(event, cx));
    }
}

/// Keeps the logger's level in step with the `log_level` setting.
fn follow_log_level(settings: &Entity<SettingsStore>, logs: logging::LevelHandle, cx: &mut App) {
    logs.set(settings.read(cx).get().log_level);
    cx.subscribe(settings, move |store, _: &settings::SettingsChanged, cx| {
        logs.set(store.read(cx).get().log_level);
    })
    .detach();
}

/// Keeps the system's login item in step with the `launch_at_login`
/// setting. While it is on, each launch writes the item again so it names
/// this copy of Matty.
#[cfg(not(target_family = "wasm"))]
fn follow_launch_at_login(settings: &Entity<SettingsStore>, cx: &mut App) {
    let mut applied = settings.read(cx).get().launch_at_login;
    if applied {
        cx.background_spawn(async { login_item::apply(true) })
            .detach();
    }
    cx.subscribe(settings, move |store, _: &settings::SettingsChanged, cx| {
        let wanted = store.read(cx).get().launch_at_login;
        if wanted != applied {
            applied = wanted;
            cx.background_spawn(async move { login_item::apply(wanted) })
                .detach();
        }
    })
    .detach();
}

/// The tray icon while "close to tray" has one up.
#[cfg(any(target_os = "linux", target_os = "windows"))]
struct Shown {
    /// Whether an icon is up: the tray's, or a test's stand-in.
    up: bool,
    tray: Option<std::rc::Rc<tray::Tray>>,
    /// The badge the icon shows, for an icon that comes up later.
    badge: matty_notify::Badge,
    /// The tooltip's lines on what makes up the badge.
    detail: String,
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
impl gpui_kit::Global for Shown {}

/// Shows `badge` on the tray icon, when one is up, as the desktop app's
/// tray does.
#[cfg_attr(
    not(any(target_os = "linux", target_os = "windows")),
    allow(unused_variables)
)]
pub(crate) fn badge_tray(badge: matty_notify::Badge, detail: String, cx: &mut App) {
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    {
        // The icon may come up after the first badge.
        if !cx.has_global::<Shown>() {
            cx.set_global(Shown {
                up: false,
                tray: None,
                badge,
                detail,
            });
            return;
        }
        let shown = cx.global_mut::<Shown>();
        shown.badge = badge;
        shown.detail.clone_from(&detail);
        let Some(tray) = shown.tray.clone() else {
            return;
        };
        cx.spawn(async move |_| tray.set_badge(badge, detail).await)
            .detach();
    }
}

/// Whether the tray icon is up, so closing the main window should keep the
/// app running.
#[cfg_attr(
    not(any(target_os = "linux", target_os = "windows")),
    allow(unused_variables)
)]
fn tray_up(cx: &App) -> bool {
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    return cx.try_global::<Shown>().is_some_and(|shown| shown.up);
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    false
}

/// A test's counter in place of sending the window to the tray.
struct TrayClose(std::rc::Rc<dyn Fn()>);

impl gpui_kit::Global for TrayClose {}

/// Handles closing the main window without destroying it when Matty should
/// keep running. The window owns sync and notifications (#929, #932).
pub(crate) fn keep_running_on_close(window: &mut Window, cx: &mut App) -> bool {
    if close_hides(cx) {
        if cx.has_global::<ClosingFullscreen>() {
            return true;
        }
        if window.is_fullscreen() {
            exit_fullscreen_for_close(window, cx);
        } else {
            hide_for_close(cx);
        }
        return true;
    }
    if !tray_up(cx) {
        return false;
    }
    if let Some(hook) = cx.try_global::<TrayClose>() {
        (hook.0)();
        return true;
    }
    #[cfg(target_os = "windows")]
    if tray_window::hide(window) {
        return true;
    }
    // On Linux GPUI can minimize the window but cannot hide it.
    window.minimize_window();
    true
}

/// Keeps the tray icon (#634) in step with the "Keep running when closed"
/// setting. While the icon is up, closing the last window leaves Matty
/// running; without one, closing quits as usual.
#[cfg(any(target_os = "linux", target_os = "windows"))]
fn follow_close_to_tray(settings: &Entity<SettingsStore>, cx: &mut App) {
    let (events, picked) = async_channel::unbounded();
    cx.spawn(async move |cx| {
        while let Ok(event) = picked.recv().await {
            cx.update(|cx| match event {
                tray::TrayEvent::Open => show_main_window(cx, |_, _, _| {}),
                tray::TrayEvent::Settings => show_main_window(cx, |_, window, cx| {
                    window.dispatch_action(Box::new(actions::OpenSettings), cx)
                }),
                tray::TrayEvent::Quit => cx.quit(),
            });
        }
    })
    .detach();

    let apply = move |wanted: bool, cx: &mut App| {
        if !wanted {
            let (badge, detail) = cx
                .try_global::<Shown>()
                .map(|shown| (shown.badge, shown.detail.clone()))
                .unwrap_or_default();
            // Don't leave the main window hidden when its tray icon goes:
            // nothing would bring it back.
            #[cfg(target_os = "windows")]
            if let Some(handle) = cx.try_global::<MainHandle>().map(|main| main.window) {
                let _ = handle.update(cx, |_, window, _| tray_window::show_if_hidden(window));
            }
            cx.set_global(Shown {
                up: false,
                tray: None,
                badge,
                detail,
            });
            cx.set_quit_mode(gpui_kit::QuitMode::Default);
            return;
        }
        let events = events.clone();
        let settings = SettingsStore::global(cx);
        cx.spawn(async move |cx| {
            let shown = tray::show(events).await;
            cx.update(|cx| {
                // The switch may have gone off while the icon came up.
                if !settings.read(cx).get().close_to_tray {
                    return;
                }
                match shown {
                    Ok(tray) => {
                        let tray = std::rc::Rc::new(tray);
                        let (badge, detail) = cx
                            .try_global::<Shown>()
                            .map(|shown| (shown.badge, shown.detail.clone()))
                            .unwrap_or_default();
                        cx.set_global(Shown {
                            up: true,
                            tray: Some(tray.clone()),
                            badge,
                            detail: detail.clone(),
                        });
                        cx.spawn(async move |_| tray.set_badge(badge, detail).await)
                            .detach();
                        cx.set_quit_mode(gpui_kit::QuitMode::Explicit);
                    }
                    Err(error) => tracing::warn!(%error, "no tray icon; closing quits"),
                }
            });
        })
        .detach();
    };
    let mut applied = settings.read(cx).get().close_to_tray;
    if applied {
        apply(true, cx);
    }
    cx.subscribe(settings, move |store, _: &settings::SettingsChanged, cx| {
        let wanted = store.read(cx).get().close_to_tray;
        if wanted != applied {
            applied = wanted;
            apply(wanted, cx);
        }
    })
    .detach();
}

/// The app's id: the macOS bundle id, and on Linux the Wayland app id and
/// X11 class that desktops match to `packaging/linux/dev.arya.matty.desktop`.
pub const APP_ID: &str = "dev.arya.matty";

/// The display a window's saved bounds are on. The Windows backend checks
/// them against the selected display, not the whole desktop: without a
/// display ID it checks the primary monitor and discards positions saved
/// on other monitors.
#[cfg(target_os = "windows")]
pub(crate) fn display_of(bounds: WindowBounds, cx: &App) -> Option<gpui_kit::DisplayId> {
    let center = bounds.get_bounds().center();
    cx.displays()
        .into_iter()
        .find(|display| display.bounds().contains(&center))
        .map(|display| display.id())
}

fn window_options(cx: &App) -> WindowOptions {
    let saved = crate::settings::get(cx).window;
    let bounds = match saved {
        Some(geometry) => {
            let bounds = Bounds::new(
                point(px(geometry.x), px(geometry.y)),
                size(
                    px(geometry.width.max(MIN_WINDOW.0)),
                    px(geometry.height.max(MIN_WINDOW.1)),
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
            size(px(DEFAULT_WINDOW.0), px(DEFAULT_WINDOW.1)),
            cx,
        )),
    };
    #[cfg(target_os = "windows")]
    let display_id = saved.and_then(|_| display_of(bounds, cx));
    WindowOptions {
        window_bounds: Some(bounds),
        window_min_size: Some(size(px(MIN_WINDOW.0), px(MIN_WINDOW.1))),
        #[cfg(target_os = "windows")]
        display_id,
        app_id: Some(APP_ID.into()),
        ..title_bar_window_options()
    }
}

/// The window was full screen when Matty last quit. It opens at its
/// windowed size and goes full screen once drawn: X11 ignores full screen
/// asked for at creation.
fn reopen_full_screen(window: &mut Window, cx: &App) {
    let saved = crate::settings::get(cx).window;
    if saved.is_some_and(|geometry| geometry.fullscreen) {
        window.on_next_frame(|window, _| {
            if !window.is_fullscreen() {
                window.toggle_fullscreen();
            }
        });
    }
}

fn open_main_window(cx: &mut App) {
    let options = window_options(cx);
    if perf::enabled() {
        let opened = cx.open_window(options, |window, cx| {
            apply_theme(window, cx);
            let started = web_time::Instant::now();
            let main = cx.new(|cx| main_window::MainWindow::new(window, cx));
            perf::main_window_built(started);
            track_main_window(&main, window, cx);
            start_minimized_at_login(window, cx);
            reopen_full_screen(window, cx);
            #[cfg(feature = "gpui-profiler")]
            perf::start_gpui_profile(window, cx);
            cx.new(|cx| perf::PerfRoot::new(main, cx))
        });
        expect_opened(opened, cx);
    } else {
        let opened = cx.open_window(options, |window, cx| {
            apply_theme(window, cx);
            let main = cx.new(|cx| main_window::MainWindow::new(window, cx));
            track_main_window(&main, window, cx);
            start_minimized_at_login(window, cx);
            reopen_full_screen(window, cx);
            main
        });
        expect_opened(opened, cx);
    }
}

/// Matty cannot run without its main window, which GPUI opens on the next
/// turn of the event loop.
fn expect_opened<V: 'static>(opened: Task<gpui_kit::Result<WindowHandle<V>>>, cx: &App) {
    cx.foreground_executor()
        .spawn(async move {
            opened.await.expect("open the main window");
        })
        .detach();
}

/// Minimizes the main window after its first frame when the system opened
/// Matty at login and Launch minimized is on; macOS hides the app instead,
/// as the Mattermost desktop app does.
fn start_minimized_at_login(window: &Window, cx: &App) {
    let asked = AT_LOGIN.load(std::sync::atomic::Ordering::Relaxed)
        && crate::settings::get(cx).launch_minimized;
    if !asked {
        return;
    }
    tracing::info!("opened at login; starting minimized");
    window.on_next_frame(|window, cx| {
        if cfg!(target_os = "macos") {
            cx.hide();
        } else {
            window.minimize_window();
        }
    });
}

fn track_main_window(main: &Entity<main_window::MainWindow>, window: &mut Window, cx: &mut App) {
    cx.set_global(MainHandle {
        window: window.window_handle(),
        view: main.downgrade(),
    });
    WINDOW_OPENING.store(false, std::sync::atomic::Ordering::SeqCst);
    run_waiting_for_window(main, window, cx);
}

/// View → Toggle dark mode: the opposite of what's on screen, which
/// stops following the OS. A Mattermost theme, the account's or a pasted
/// one, is light or dark by itself, so it stays as it is, unless the
/// server shown has a style of its own on screen instead.
pub(crate) fn toggle_dark_mode(cx: &mut App) {
    let store = SettingsStore::global(cx);
    let settings = store.read(cx).get();
    if settings.theme_source == ThemeSource::Mattermost
        || style::share::pasted_theme_shown(settings)
    {
        return;
    }
    let choice = match UiTheme::read(cx).mode {
        ThemeMode::Dark => ThemeChoice::Light,
        ThemeMode::Light => ThemeChoice::Dark,
    };
    crate::settings::change(cx, |s| s.theme = choice);
}

/// Applies the theme choice from settings, following the OS when it is
/// `System`, and the text scale and zoom.
pub(crate) fn apply_theme(window: &Window, cx: &mut App) {
    let settings = crate::settings::get(cx).clone();
    let choice = settings.theme;
    let mode = match choice {
        ThemeChoice::Light => ThemeMode::Light,
        ThemeChoice::Dark => ThemeMode::Dark,
        ThemeChoice::System => match window.appearance() {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => ThemeMode::Dark,
            WindowAppearance::Light | WindowAppearance::VibrantLight => ThemeMode::Light,
        },
    };
    let text_scale = settings.text_scale * settings.zoom;
    let unit = px(4. * settings.zoom);
    let chosen = fonts::chosen(&settings, cx);
    let theme = UiTheme::read(cx);
    if theme.text_scale != text_scale
        || theme.spacing.unit != unit
        || theme.fonts.body != chosen.sans
        || theme.fonts.mono != chosen.mono
    {
        let mut theme = theme.clone();
        theme.text_scale = text_scale;
        theme.spacing.unit = unit;
        theme.fonts.body = chosen.sans.clone();
        theme.fonts.heading = chosen.sans;
        theme.fonts.mono = chosen.mono;
        UiTheme::set(cx, theme);
    }
    // A server with a style of its own (#1694) shows in it, light or
    // dark as chosen, whatever every other server shows.
    if let Some(preset) = settings.server_style() {
        style::install_style(&preset.style(), mode, cx);
    } else if let Some(imported) = match settings.theme_source {
        ThemeSource::Mattermost => mattermost_theme::shown(&settings, cx),
        // A pasted Mattermost theme shows exactly as the account's would.
        _ => style::share::pasted_theme(&settings),
    } {
        let (theme, palette) = imported.ui();
        style::install_theme(theme, palette, cx);
    } else {
        let style = match settings.theme_source.preset() {
            Some(preset) => preset.style(),
            None => settings
                .custom_style
                .filter(|_| settings.theme_source == ThemeSource::Custom)
                .unwrap_or_else(|| style::Preset::Graphite.style()),
        };
        style::install_style(&style, mode, cx);
    }
    // Cached views (the sidebar, the right pane) only redraw on their own
    // notify, and the theme is a global.
    cx.refresh_windows();
}

#[cfg(test)]
mod tests {
    /// #2458: a page of another site is not Matty's to show, so it goes to
    /// the browser without the window; a `matty://` link is; a mailto or
    /// a non-link is ignored, not handed to anyone.
    #[gpui_kit::test]
    fn a_page_of_another_site_goes_on_and_a_mailto_is_ignored(cx: &mut gpui_kit::TestAppContext) {
        use super::HandOver::{Forward, Ignore, Show};
        cx.update(|cx| {
            crate::test_support::init(cx);
            assert_eq!(
                super::hand_over("https://elsewhere.example.org/news", cx),
                Forward
            );
            assert_eq!(super::hand_over("https://chat.example.com", cx), Forward);
            assert_eq!(
                super::hand_over("", cx),
                Show,
                "a second launch with no link"
            );
            assert_eq!(super::hand_over("not a link", cx), Ignore);
            assert_eq!(super::hand_over("mailto:ana@example.com", cx), Ignore);
            assert_eq!(
                super::hand_over("matty://chat.example.com/matty/pl/abc", cx),
                Show
            );
            assert_eq!(
                super::hand_over(
                    "mattermost://chat.example.com/login/desktop?client_token=a&server_token=b",
                    cx
                ),
                Show
            );
        });
    }

    /// #795: the caret stops blinking a while after the last edit.
    #[gpui_kit::test]
    fn the_caret_stops_blinking_when_idle(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            super::calm_caret(cx);
            let blink = gpui_kit::base::Theme::global(cx).cursor_blink;
            assert_eq!(blink.idle_timeout(), Some(super::CARET_BLINKS_FOR));
        });
    }
}
