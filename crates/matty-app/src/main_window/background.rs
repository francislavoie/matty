//! Every saved server stays connected (#206, PLAN §3 M2). Each runs its own
//! sync engine, followed by a [`ServerWatch`] for the rail's badges, the
//! dock's total and its notifications; the shown server's [`Live`] runs
//! over the same engine, so a switch shows the other server at once, from
//! what its watch kept, with no new connection.

use crate::window_host::WindowHost as _;
use gpui_kit::{App, Context, Task, Window};
use matty_sync::{ChangeSet, Command, SyncHandle};

use super::{ConnectionState, MainWindow};
use crate::live::Live;
use crate::people_lists::{DndAllow, Kind as _, Vip, names_in};
use crate::secrets::Saved;
use crate::settings::SavedAccount;
use crate::switcher::ServerChannels;
use crate::watch::{Heard, ServerWatch};
use crate::why_notified::Reason;
use crate::{hidden_users, live, preview, secrets, settings};
use jiff::Timestamp;
use matty_notify::AppState;

/// The saved servers' engines.
#[derive(Default)]
pub(super) struct Watches {
    running: Vec<Running>,
    /// Saved servers with no session to connect with, left alone until
    /// they sign in again.
    idle: std::collections::HashSet<String>,
    /// Saved servers that show their cache until the credential store hands
    /// out their session. Dropping one stops its waiting.
    locked: std::collections::HashMap<String, Task<()>>,
    /// The latest notifications from servers not shown, by post id, with
    /// the server each came from, so a click switches to it.
    notified: std::collections::VecDeque<(String, String)>,
}

/// Notifications remembered for a click; older ones open on the shown
/// server, as before #206.
const NOTIFIED: usize = 200;

struct Running {
    watch: ServerWatch,
    _task: Task<()>,
}

impl Watches {
    pub(super) fn get(&self, data_key: &str) -> Option<&ServerWatch> {
        self.running
            .iter()
            .map(|running| &running.watch)
            .find(|watch| watch.data_key() == data_key)
    }

    fn get_mut(&mut self, data_key: &str) -> Option<&mut ServerWatch> {
        self.running
            .iter_mut()
            .map(|running| &mut running.watch)
            .find(|watch| watch.data_key() == data_key)
    }

    /// Whether the server still waits for its session.
    pub(super) fn is_locked(&self, data_key: &str) -> bool {
        self.locked.contains_key(data_key)
    }

    /// The server has its session, or needs none any more.
    pub(super) fn unlocked(&mut self, data_key: &str) {
        self.locked.remove(data_key);
    }

    /// Stops following the server; its engine stops once no window shows
    /// it either, closing its database.
    pub(super) fn stop(&mut self, data_key: &str) {
        self.unlocked(data_key);
        self.running
            .retain(|running| running.watch.data_key() != data_key);
    }

    /// The server's mentions and whether it has unreads, while it runs
    /// (see [`ServerWatch::unreads`]).
    pub(super) fn unreads(&self, data_key: &str, count_wide: bool) -> Option<(usize, bool)> {
        self.get(data_key).map(|watch| watch.unreads(count_wide))
    }
}

/// The launch server's engine, started by [`start_early`] before the main
/// window exists, so opening its database and running migrations overlap
/// the window's setup (#791). The window takes it the first time it shows
/// that server.
struct EarlySync {
    key: String,
    sync: SyncHandle,
}

impl gpui_kit::Global for EarlySync {}

/// Starts the engine of the server the window will open at launch.
pub(crate) fn start_early(cx: &mut App) {
    if preview::enabled() || cx.has_global::<EarlySync>() {
        return;
    }
    let Some(account) = crate::settings::SettingsStore::global(cx)
        .update(cx, |settings, cx| settings.launch_server(cx))
    else {
        return;
    };
    let path = live::database_path(&account);
    match matty_sync::spawn_at(path, live::media_dir(&account)) {
        Ok(sync) => cx.set_global(EarlySync {
            key: account.data_key(),
            sync,
        }),
        // The window tries again and says so.
        Err(error) => tracing::warn!(%error, "could not start sync early"),
    }
}

/// The engine [`start_early`] started for `key`, once.
fn take_early(key: &str, cx: &mut App) -> Option<SyncHandle> {
    if cx.try_global::<EarlySync>()?.key != key {
        return None;
    }
    Some(cx.remove_global::<EarlySync>().sync)
}

impl MainWindow {
    /// A [`Live`] for `account` over its running engine, or a new engine.
    /// With `true`, the engine had already started and the window has been
    /// brought up to date with it; otherwise the caller connects it.
    pub(super) fn watched_live(
        &mut self,
        account: &SavedAccount,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = account.data_key();
        self.watches.idle.remove(&key);
        if self.watches.get(&key).is_none() {
            let path = live::database_path(account);
            let started = match take_early(&key, cx) {
                Some(sync) => Ok(sync),
                None => matty_sync::spawn_at(path, live::media_dir(account)),
            };
            match started {
                Ok(sync) => self.follow(sync, account, cx),
                Err(error) => {
                    tracing::error!(%error, "could not start sync");
                    return false;
                }
            }
        }
        let Some(watch) = self.watches.get(&key) else {
            return false;
        };
        let started = watch.started();
        let replay = if started { watch.replay() } else { Vec::new() };
        let sync = watch.sync();
        self.run_live(account, Live::start_with(sync, account), window, cx);
        if started {
            for change in &replay {
                self.apply(change, window, cx);
            }
            self.send(Command::ShowCache);
        }
        started
    }

    /// Starts an engine for each saved server that has none and a session
    /// to connect with, and stops those of servers no longer saved.
    pub(super) fn watch_servers(&mut self, cx: &mut Context<Self>) {
        if preview::enabled() || crate::demo() {
            return;
        }
        let servers = settings::get(cx).servers.clone();
        let saved = |key: &str| servers.iter().any(|server| server.data_key() == key);
        self.watches
            .running
            .retain(|running| saved(running.watch.data_key()));
        self.watches.idle.retain(|key| saved(key));
        for account in &servers {
            let key = account.data_key();
            if self.watches.get(&key).is_some() || self.watches.idle.contains(&key) {
                continue;
            }
            if !self.watch_server(account, cx) {
                self.watches.idle.insert(key);
            }
        }
    }

    /// Connects `account` in the background with its saved session;
    /// `matty --offline` shows its cache alone. `false` when it has no
    /// session.
    fn watch_server(&mut self, account: &SavedAccount, cx: &mut Context<Self>) -> bool {
        let client = if crate::offline() {
            None
        } else {
            let saved = secrets::load(account);
            if matches!(saved, Saved::Now(None)) {
                return false;
            }
            let Ok(client) = matty_api::Client::new(&account.server) else {
                return false;
            };
            Some((client, saved))
        };
        let path = live::database_path(account);
        let sync = match matty_sync::spawn_at(path, live::media_dir(account)) {
            Ok(sync) => sync,
            Err(error) => {
                tracing::warn!(%error, "could not start a saved server's sync");
                return false;
            }
        };
        self.follow(sync, account, cx);
        let command = match client {
            Some((client, Saved::Now(Some(session)))) => Command::Connect {
                client: session.sign_in(&client),
            },
            Some((client, saved)) => {
                self.connect_later(account, client, None, saved, cx);
                Command::ShowCache
            }
            None => Command::ShowCache,
        };
        if let Some(watch) = self.watches.get(&account.data_key()) {
            watch.send(command);
        }
        true
    }

    /// Connects `account`, whose cache shows already, once the credential
    /// store hands out its session. Without one it asks to sign in again if
    /// it is shown, as at launch.
    pub(super) fn connect_later(
        &mut self,
        account: &SavedAccount,
        client: matty_api::Client,
        prefetch: Option<String>,
        saved: Saved,
        cx: &mut Context<Self>,
    ) {
        let key = account.data_key();
        let window = self.window_handle;
        let task = cx.spawn({
            let key = key.clone();
            async move |this, cx| {
                let client = saved.wait().await.map(|session| session.sign_in(&client));
                let _ = window.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        let shown = this.is_shown(&key, cx);
                        if shown {
                            this.set_connection(ConnectionState::Online, cx);
                        }
                        if let Some(client) = client {
                            if let Some(watch) = this.watches.get(&key) {
                                watch.send(Command::Connect { client });
                                if let Some(channel_id) = prefetch {
                                    watch.send(Command::Prefetch { channel_id });
                                }
                            }
                            // Last: it drops this task.
                            this.watches.unlocked(&key);
                        } else {
                            this.watches.idle.insert(key.clone());
                            if shown {
                                this.sign_in_again(window, cx);
                            }
                            this.show_servers(cx);
                            this.watches.stop(&key);
                        }
                    });
                });
            }
        });
        self.watches.locked.insert(key, task);
    }

    pub(super) fn follow(
        &mut self,
        sync: SyncHandle,
        account: &SavedAccount,
        cx: &mut Context<Self>,
    ) {
        self.add_calls_server(&account.data_key(), sync.clone(), cx);
        let (watch, changes) = ServerWatch::new(sync, account);
        let key = account.data_key();
        let task = cx.spawn(async move |this, cx| {
            while let Ok(change) = changes.recv().await {
                if this
                    .update(cx, |this, cx| this.heard(&key, &change, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        self.watches.running.push(Running { watch, _task: task });
    }

    /// Shows a notification for a post on a server that is not shown, as
    /// its preferences and this computer's settings say, its title naming
    /// the server. No channel of it is on screen.
    pub(super) fn notify_from(
        &mut self,
        data_key: &str,
        arrival: &crate::live::Arrival,
        cx: &mut Context<Self>,
    ) {
        let Some(watch) = self.watches.get(data_key) else {
            return;
        };
        let event = &arrival.event;
        let preferences = watch.account_preferences();
        if hidden_users::hides(preferences, &event.author_id, &event.message) {
            return;
        }
        // The people the user picked on that server, not on the shown one.
        let vips = names_in(preferences, Vip::CATEGORY);
        let vip = vips.contains(&event.author_id);
        let raised = vip.then(|| arrival.raised(false, false));
        let arrival = raised.as_ref().unwrap_or(arrival);
        let app = AppState {
            dnd: watch.dnd(Timestamp::now().as_second())
                || settings::get(cx).quiet_hours.holds_now()
                || settings::get(cx).server_paused(data_key, Timestamp::now().as_millisecond()),
            dnd_allowed: names_in(preferences, DndAllow::CATEGORY)
                .into_iter()
                .collect(),
            urgent_words: settings::get(cx).urgent_words.clone(),
            show_preview: super::shows_text(cx),
            quiet_bots: settings::get(cx).quiet_bots,
            keywords_ignored: settings::get(cx).keywords_ignored.clone(),
            ..AppState::default()
        };
        let app = AppState {
            vips: vips.into_iter().collect(),
            ..super::sounds::with_local_sounds(app, cx)
        };
        // Only quiet hours, which the summary watches for its end; this
        // server's own Do not disturb isn't.
        if settings::get(cx).quiet_hours.holds_now()
            && let Some(held) = crate::paused_summary::held(arrival, &app, data_key)
        {
            self.paused.hold(held);
        }
        let Some(mut notification) = arrival.decide(app) else {
            return;
        };
        let held = self.quieted_here(arrival, &notification, vip, false, cx);
        let settings = settings::get(cx);
        if let Some(server) = settings
            .servers
            .iter()
            .find(|server| server.data_key() == data_key)
        {
            notification.title = format!("{} · {}", notification.title, server.label());
        }
        // As for the shown server.
        if let Some(reason) = held {
            if reason != Reason::MutedTeam {
                self.remember_notification(&notification);
            }
            return;
        }
        // As for the shown server (#1813): the summary counts it.
        if self.sharing_holds(cx) {
            self.paused.hold(crate::paused_summary::shown(
                arrival,
                &notification,
                data_key,
            ));
            self.remember_notification(&notification);
            return;
        }
        self.notifier.show(&notification);
        self.remember_notification(&notification);
        self.shown_notifications
            .shown(data_key, &notification, arrival.collapsed_threads);
        self.notified_on(data_key, &notification.post_id);
    }

    /// Remembers the server a notification about `post_id` came from, for a
    /// click on it.
    pub(super) fn notified_on(&mut self, data_key: &str, post_id: &str) {
        if post_id.is_empty() {
            return;
        }
        let notified = &mut self.watches.notified;
        notified.push_back((post_id.to_owned(), data_key.to_owned()));
        while notified.len() > NOTIFIED {
            notified.pop_front();
        }
    }

    /// The channels the other saved servers' caches hold, for the
    /// switcher's "Search all servers" (#206), keyed as the rail keys them.
    pub(super) fn other_server_channels(&self, cx: &Context<Self>) -> Vec<ServerChannels> {
        let settings = settings::get(cx);
        let current = settings.current_server();
        settings
            .servers
            .iter()
            .enumerate()
            .filter(|(index, _)| Some(*index) != current)
            .filter_map(|(_, server)| {
                let key = server.data_key();
                let watch = self.watches.get(&key)?;
                Some(ServerChannels {
                    key: key.into(),
                    name: server.label().to_owned().into(),
                    channels: watch.switcher_channels(),
                })
            })
            .collect()
    }

    /// Before a clicked notification opens its post: switches to the server
    /// it came from when that is not the one shown. `false` when that
    /// server could not be shown, as when it needs signing in again.
    pub(super) fn show_notified_server(
        &mut self,
        clicked: &matty_notify::Clicked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(data_key) = self
            .watches
            .notified
            .iter()
            .rev()
            .find(|(post_id, _)| *post_id == clicked.post_id)
            .map(|(_, data_key)| data_key.clone())
        else {
            return true;
        };
        if self.is_shown(&data_key, cx) {
            return true;
        }
        let index = settings::get(cx)
            .servers
            .iter()
            .position(|server| server.data_key() == data_key);
        let Some(index) = index else {
            return false;
        };
        self.switch_server(index, window, cx);
        self.is_shown(&data_key, cx) && self.live.is_some()
    }

    /// Tells every signed-in server whether the user is at the computer,
    /// for its automatic Away: the shown one through the window's sync,
    /// the rest through their watches.
    pub(super) fn report_activity(&self, active: bool, cx: &Context<Self>) {
        self.send(Command::Activity { active });
        for running in &self.watches.running {
            if !self.is_shown(running.watch.data_key(), cx) {
                running.watch.send(Command::Activity { active });
            }
        }
    }

    /// Sends what `change` makes to the shown server, and to every other
    /// signed-in one with "Use my status on all my servers" on (#1785).
    pub(super) fn change_status(
        &self,
        change: impl Fn() -> matty_sync::Request,
        cx: &Context<Self>,
    ) {
        self.send(change());
        if !settings::get(cx).status_everywhere {
            return;
        }
        for running in &self.watches.running {
            if !self.is_shown(running.watch.data_key(), cx) {
                running.watch.send(change());
            }
        }
    }

    /// Whether `data_key` names the server the window shows.
    pub(super) fn is_shown(&self, data_key: &str, cx: &Context<Self>) -> bool {
        self.account_key(cx).as_deref() == Some(data_key)
    }

    pub(super) fn heard(&mut self, data_key: &str, change: &ChangeSet, cx: &mut Context<Self>) {
        let Some(watch) = self.watches.get_mut(data_key) else {
            return;
        };
        let heard = watch.apply(change);
        self.heard_calls(data_key, change, cx);
        match heard {
            Heard::Nothing => {}
            Heard::Arrived(arrival) => {
                if !self.is_shown(data_key, cx) {
                    self.notify_from(data_key, &arrival, cx);
                }
            }
            Heard::Unreads => {
                if !self.is_shown(data_key, cx) {
                    self.show_servers(cx);
                }
            }
            Heard::Ended => {
                self.watches.stop(data_key);
                self.refresh_about(cx);
                // The shown server's own sync asks to sign in again; another
                // asks when the user switches to it.
                if !self.is_shown(data_key, cx) {
                    let settings = settings::get(cx);
                    if let Some(account) = settings
                        .servers
                        .iter()
                        .find(|server| server.data_key() == data_key)
                    {
                        secrets::delete(account);
                    }
                    self.watches.idle.insert(data_key.to_owned());
                }
                self.show_servers(cx);
            }
        }
    }
}
