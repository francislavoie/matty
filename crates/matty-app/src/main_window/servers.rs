//! Opening, adding, switching and removing saved servers (#206). Every
//! saved server's sync keeps running (see [`super::background`]); the
//! window shows one at a time, and switching shows another over its
//! running sync.

use crate::window_host::WindowHost as _;
use gpui_kit::base::AlertDialog;
use gpui_kit::{App, AppContext as _, Context, Div, Entity, IntoElement, SharedString, Window};
use std::path::PathBuf;
use std::time::Duration;

use super::settings_pages::field_dialog;
use super::settings_view::NameField;
use super::{ConnectionState, MainWindow};
use crate::confirm::Confirm;
use crate::directory::AddMembersEvent;
use crate::login::{LoginEvent, LoginModel, LoginView};
use crate::secrets::Saved;
use crate::settings::SavedAccount;
use crate::sidebar::{ChannelKind, SidebarModel};
use crate::teams::{Server, TeamsEvent};
use crate::ui::dialog::DialogHandle;
use crate::{live, preview, secrets, settings, t};
use matty_api::Client;
use matty_sync::{Command, Request};

/// The dialog with the authentication secret of `account`'s server, filled
/// with the one saved.
pub(super) fn secret_dialog(
    field: &mut NameField,
    handle: &DialogHandle,
    server: String,
    account: Option<SavedAccount>,
    id: &'static str,
    window: &mut Window,
    cx: &mut Context<MainWindow>,
) -> AlertDialog {
    let saved = match &account {
        Some(account) if handle.is_open() && !field.filled => {
            match secrets::load_preauth(account) {
                Saved::Now(secret) => secret.unwrap_or_default(),
                Saved::Later(_) => String::new(),
            }
        }
        _ => String::new(),
    };
    let confirm = Confirm {
        id: id.into(),
        host: Some(format!("{id}.dialog").into()),
        title: t!("prefs-server-secret-title", server = server),
        detail: t!("prefs-server-secret-detail"),
        cancel: t!("prefs-cancel"),
        action: t!("prefs-server-secret-save"),
        ..Default::default()
    };
    field_dialog(
        field,
        handle,
        saved,
        confirm,
        t!("login-secret"),
        move |this, secret, cx| {
            if let Some(account) = &account {
                this.set_server_secret(account, &secret, cx);
            }
        },
        window,
        cx,
    )
}

impl MainWindow {
    /// Opens `account` at launch or after a switch: its cache alone with
    /// `matty --offline`, otherwise its cache and a connection with the
    /// saved session, unless its sync is connected already. `false` when it
    /// has no session to connect with.
    pub(super) fn open_server(
        &mut self,
        account: &SavedAccount,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if crate::offline() {
            self.login = None;
            self.start_live(account, window, cx);
            // Tells the views too, so they refuse what needs the server (#163).
            self.set_connection(ConnectionState::Offline, cx);
            self.send(Command::ShowCache);
            return true;
        }
        let saved = secrets::load(account);
        if matches!(saved, Saved::Now(None)) {
            return false;
        }
        let Ok(client) = Client::new(&account.server) else {
            return false;
        };
        self.login = None;
        if self.start_live(account, window, cx) {
            if self.watches.is_locked(&account.data_key()) {
                self.set_connection(ConnectionState::Locked, cx);
            }
            return true;
        }
        let opens_on = settings::get(cx).opens_on.get(&account.data_key()).cloned();
        if let Some(live) = &mut self.live {
            // Opened before the cached sidebar is published, so its cached
            // posts come with it, not a round trip later (#791).
            if let Some(channel_id) = &opens_on {
                live.open_early(channel_id.clone());
            }
            if let Saved::Now(Some(session)) = saved {
                live.send(Command::Connect {
                    client: session.sign_in(&client),
                });
                if let Some(channel_id) = opens_on {
                    live.send(Command::Prefetch { channel_id });
                }
                return true;
            }
            live.send(Command::ShowCache);
        }
        self.set_connection(ConnectionState::Locked, cx);
        self.connect_later(account, client, opens_on, saved, cx);
        true
    }

    /// Empties what the window showed of the shown server, before it shows
    /// another. The server's sync runs on for its badges.
    pub(super) fn leave_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(live) = self.live.take() {
            live.release();
        }
        // Another server is shown now; the expired one asks when shown.
        self.expired_behind_card = false;
        self._live_task = None;
        self._typing_task = None;
        self._view_task = None;
        cx.set_global(crate::avatars::Avatars::default());
        cx.set_global(crate::composer_draft::DraftBook::default());
        cx.set_global(crate::scheduled::Scheduled::default());
        self.forget_server_about(cx);
        self.selected_channel = None;
        self.history.clear();
        self.history_at = 0;
        self.kept_unread = None;
        self.link_asked = None;
        self.link_join_offer = None;
        self.link_jump = None;
        self.right_pane_open = false;
        self.right_pane.update(cx, |pane, _| pane.forget_filters());
        self.threads_open = false;
        self.drafts_open = false;
        self.notify_props = None;
        self.collapsed_threads = None;
        self.highlight_keys = false;
        self.test_notification_sent = false;
        self.set_connection(ConnectionState::Online, cx);
        self.sidebar.update(cx, |sidebar, cx| {
            sidebar.set_model(SidebarModel::loading(), cx)
        });
        self.channel
            .update(cx, |channel, cx| channel.set_model(None, window, cx));
    }

    /// Shows the sign-in card to add a server, over the server shown now,
    /// which stays connected until the new one signs in. With `server`,
    /// the card checks that address at once, as when a saved server's
    /// session is gone.
    pub(super) fn add_server(
        &mut self,
        server: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.login.is_some() {
            return;
        }
        let model = LoginModel {
            adding: true,
            ..LoginModel::default()
        };
        let view = cx.new(|cx| LoginView::new(model, window, cx));
        cx.subscribe_in(&view, window, Self::on_login_event)
            .detach();
        self.login = Some(view.clone());
        if let Some(url) = server {
            Self::on_login_event(self, &view, &LoginEvent::CheckServer(url), window, cx);
        }
        cx.notify();
    }

    /// Cancel on the card that adds a server: back to the one shown.
    pub(super) fn cancel_add_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self
            .login
            .as_ref()
            .is_some_and(|login| login.read(cx).model().adding)
        {
            return;
        }
        self.cancel_sso();
        self.signing_in = None;
        self.login = None;
        self.login_server = None;
        self.pending_page = None;
        // The server shown behind the card lost its session meanwhile.
        if std::mem::take(&mut self.expired_behind_card) {
            return self.session_expired(window, cx);
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Sync says the shown server refused its session.
    pub(crate) fn expire_session_for_tests(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let expired = crate::live::Update {
            expired: true,
            ..Default::default()
        };
        self.apply_update(expired, window, cx);
    }

    /// The sign-in card up, if any: whether it adds a server, and its error.
    pub(crate) fn login_card_for_tests(&self, cx: &App) -> Option<(bool, Option<String>)> {
        let login = self.login.as_ref()?.read(cx).model();
        Some((login.adding, login.error.as_ref().map(ToString::to_string)))
    }

    /// Cmd/Ctrl+number or a click on the rail: shows the `index`th saved
    /// server. One whose session is gone asks to sign in to it again.
    pub(super) fn switch_server(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.login.is_some() {
            return;
        }
        if preview::enabled() {
            let servers = self.teams_model.read(cx).servers().len();
            if index < servers {
                self.teams_model.update(cx, |rail, cx| {
                    rail.set_servers(preview::servers(), Some(index), cx)
                });
            }
            return;
        }
        let settings = settings::get(cx);
        if settings.current_server() == Some(index) {
            return;
        }
        let Some(account) = settings.servers.get(index).cloned() else {
            return;
        };
        if !crate::offline() && matches!(secrets::load(&account), Saved::Now(None)) {
            return self.add_server(Some(account.server), window, cx);
        }
        settings::change(cx, |s| {
            s.select_server(index);
        });
        self.open_server(&account, window, cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Switches to the saved server below the current one (`forward`) or
    /// above it, wrapping around, as the desktop app's Ctrl+Tab does.
    fn step_server(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let rail = self.teams_model.read(cx);
        let count = rail.servers().len();
        let Some(current) = rail.current_server() else {
            return;
        };
        if count < 2 {
            return;
        }
        let next = if forward {
            (current + 1) % count
        } else {
            (current + count - 1) % count
        };
        self.switch_server(next, window, cx);
    }

    /// Removes the `index`th saved server and deletes its data. The shown
    /// one signs out, as the account menu does, and the next saved server
    /// opens; another is signed out on its server in the background.
    pub(super) fn remove_server(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if preview::enabled() {
            return;
        }
        let settings = settings::get(cx);
        let Some(account) = settings.servers.get(index).cloned() else {
            return;
        };
        if settings.current_server() == Some(index) {
            return self.sign_out(window, cx);
        }
        let saved = secrets::load(&account);
        if let Ok(client) = Client::new(&account.server) {
            drop(matty_sync::io::run(async move {
                let Some(session) = saved.wait().await else {
                    return;
                };
                if let Err(error) = session.sign_in(&client).logout().await {
                    tracing::info!(%error, "could not end a removed server's session");
                }
            }));
        }
        secrets::forget(&account);
        self.watches.stop(&account.data_key());
        settings::change(cx, |s| {
            s.remove_server(&account.data_key());
        });
        forget_files(live::database_path(&account), live::media_dir(&account), cx);
    }

    /// Pauses desktop notifications from the server `data_key` names
    /// until `until` (milliseconds), or resumes them with `None` (#1661).
    pub(super) fn pause_server(
        &mut self,
        data_key: &str,
        until: Option<i64>,
        cx: &mut Context<Self>,
    ) {
        let now = jiff::Timestamp::now().as_millisecond();
        settings::change(cx, |settings| {
            settings.paused_servers.retain(|_, at| *at > now);
            match until {
                Some(until) => {
                    settings.paused_servers.insert(data_key.to_owned(), until);
                }
                None => {
                    settings.paused_servers.remove(data_key);
                }
            }
        });
        cx.notify();
    }

    /// Saves the servers' new order after a move or a drag; the preview
    /// saves none, so it reorders its own list.
    pub(super) fn move_server(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if preview::enabled() {
            self.teams_model.update(cx, |model, cx| {
                let mut servers = model.servers().to_vec();
                if from >= servers.len() || to >= servers.len() {
                    return;
                }
                let shown = model.current_server().map(|at| servers[at].key.clone());
                let server = servers.remove(from);
                servers.insert(to, server);
                let current = shown.and_then(|key| servers.iter().position(|s| s.key == key));
                model.set_servers(servers, current, cx);
            });
            return;
        }
        settings::change(cx, |s| s.move_server(from, to));
    }

    /// Saves `secret` as the authentication secret of `account`'s server, or
    /// none if it is empty, and connects with it.
    pub(super) fn set_server_secret(
        &mut self,
        account: &SavedAccount,
        secret: &str,
        cx: &mut Context<Self>,
    ) {
        let secret = secret.trim();
        // A store that is still locked could not fill the field, so an empty
        // one says nothing.
        if secret.is_empty() && matches!(secrets::load_preauth(account), Saved::Later(_)) {
            return;
        }
        secrets::save_preauth(account, secret);
        if !crate::offline()
            && self.watches.get(&account.data_key()).is_some()
            && let Ok(client) = Client::new(&account.server)
        {
            self.connect_later(account, client, None, secrets::load(account), cx);
        }
    }

    /// The shown server's authentication secret, asked for from the banner.
    pub(super) fn banner_secret_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let account = settings::get(cx).account.clone();
        let server = account.as_ref().map_or("", |account| account.label());
        let server = server.to_owned();
        let handle = self.secret_dialog.clone();
        secret_dialog(
            &mut self.secret_field,
            &handle,
            server,
            account,
            "banner.secret",
            window,
            cx,
        )
    }

    /// Names the `index`th saved server on this computer; the preview
    /// saves none, so it renames its own list.
    pub(super) fn rename_server(&mut self, index: usize, name: &str, cx: &mut Context<Self>) {
        if preview::enabled() {
            let name = name.trim().to_owned();
            self.teams_model.update(cx, |model, cx| {
                let mut servers = model.servers().to_vec();
                let current = model.current_server();
                if let Some(server) = servers.get_mut(index) {
                    server.name = if name.is_empty() {
                        server.host.clone()
                    } else {
                        name.into()
                    };
                }
                model.set_servers(servers, current, cx);
            });
            return;
        }
        settings::change(cx, |s| s.rename_server(index, name));
    }

    /// After signing out of the shown server, opens the next saved one;
    /// `false` when there is none, or none with a session.
    pub(super) fn open_next_server(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let next = self
            .settings
            .update(cx, |settings, cx| settings.launch_server(cx));
        next.is_some_and(|account| self.open_server(&account, window, cx))
    }

    /// The rail follows the saved servers, each of which stays connected.
    pub(super) fn refresh_servers(&mut self, cx: &mut Context<Self>) {
        self.watch_servers(cx);
        self.show_servers(cx);
    }

    /// The rail's servers, with the unreads and mentions of those not shown.
    pub(super) fn show_servers(&mut self, cx: &mut Context<Self>) {
        let (servers, current) = if preview::enabled() {
            let servers = preview::servers();
            let current = self.teams_model.read(cx).current_server().or(Some(0));
            (servers, current)
        } else {
            let settings = settings::get(cx);
            let count_wide = settings.badge_muted_channel_wide;
            let current = settings.current_server();
            let servers = settings
                .servers
                .iter()
                .enumerate()
                .map(|(index, server)| {
                    let rail = Server::new(server.label().to_owned())
                        .key(server.data_key())
                        .host(live::url_host(&server.server).to_owned());
                    match self.watches.unreads(&server.data_key(), count_wide) {
                        Some((mentions, unread)) if current != Some(index) => {
                            rail.unread(unread).mentions(mentions)
                        }
                        _ => rail,
                    }
                })
                .collect();
            (servers, current)
        };
        self.teams_model
            .update(cx, |rail, cx| rail.set_servers(servers, current, cx));
        self.sync_calls_servers(cx);
    }

    pub(super) fn on_teams_event(
        &mut self,
        _: &Entity<crate::teams::TeamsModel>,
        event: &TeamsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TeamsEvent::SelectServer(index) => self.switch_server(*index, window, cx),
            TeamsEvent::AddServer => self.add_server(None, window, cx),
            TeamsEvent::Select(team) => self.switch_team(team.clone(), window, cx),
            TeamsEvent::Join => self.join_team(window, cx),
            TeamsEvent::Invite { id, name } => {
                self.invite_to_team(id.clone(), name.clone(), window, cx)
            }
            TeamsEvent::Settings { id } => self.open_team_settings(id.clone(), window, cx),
            TeamsEvent::Integrations { id } => self.open_integrations(id.clone(), window, cx),
            TeamsEvent::Members { id, name, manage } => {
                let group_synced = self
                    .live
                    .as_ref()
                    .is_some_and(|live| live.team_group_synced(id));
                self.team_members.update(cx, |view, cx| {
                    view.open(id.clone(), name.clone(), *manage, window, cx);
                    view.set_group_synced(group_synced, cx);
                });
                self.send(Request::TeamPeople {
                    team_id: id.to_string(),
                });
            }
            TeamsEvent::Leave { id, name } => {
                self.ask_leave_team(id.clone(), name.clone(), window, cx)
            }
            TeamsEvent::ManageServers => {
                self.open_settings(super::settings_pages::Section::Servers, window, cx)
            }
            TeamsEvent::Muted { name, muted } => {
                let text = if *muted {
                    t!("teams-muted", team = name.to_string())
                } else {
                    t!("teams-unmuted", team = name.to_string())
                };
                self.show_notice(
                    "team-muted",
                    crate::ui::toast::Notice::new(text).timeout(Duration::from_secs(4)),
                    cx,
                );
                self.update_badge(cx);
            }
        }
    }

    /// Join another team (#745): the Join a team dialog over this window,
    /// listing the shown server's open teams, with a field for an invite
    /// link. From Settings, Settings closes so the dialog is in front.
    pub(super) fn join_team(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let url = {
            let settings = settings::get(cx);
            settings
                .current_server()
                .and_then(|index| settings.servers.get(index))
                .map(|account| account.server.clone())
                .unwrap_or_default()
        };
        // The name the server menu shows: its `SiteName`, or its host.
        let name = {
            let model = self.teams_model.read(cx);
            model
                .current_server()
                .and_then(|index| model.servers().get(index))
                .map(|server| server.name.clone())
                .unwrap_or_else(|| "Matty".into()) // i18n-ignore
        };
        let site_url = self.live.as_ref().and_then(|live| live.site_url());
        if self.settings_host.view.is_some() {
            self.close_settings(window, cx);
        }
        window.activate_window();
        self.join_team_view
            .update(cx, |view, cx| view.open(name, url, site_url, window, cx));
        if let Some(live) = &self.live {
            live.send(Request::BrowseTeams);
        } else if preview::enabled() {
            let mine = self.teams_model.read(cx).teams().to_vec();
            let teams = preview::joinable_teams()
                .into_iter()
                .filter(|team| !mine.iter().any(|joined| joined.id == team.id))
                .collect();
            self.join_team_view.update(cx, |view, cx| {
                view.set_teams(crate::directory::JoinableTeams::Loaded(teams), cx)
            });
        }
    }

    pub(super) fn on_join_team_event(
        &mut self,
        _: &Entity<crate::directory::JoinTeamView>,
        event: &crate::directory::JoinTeamEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::directory::{JoinTeamEvent, JoinableTeams};
        if let Some(live) = &self.live {
            // Sync joins and loads the team; the window switches to it once
            // it is in the team list.
            match event {
                JoinTeamEvent::Join(id) => live.send(Request::JoinTeam {
                    team_id: id.to_string(),
                }),
                JoinTeamEvent::Invite(invite_id) => live.send(Request::JoinTeamByInvite {
                    invite_id: invite_id.to_string(),
                }),
                JoinTeamEvent::Create { display_name, name } => live.send(Request::CreateTeam {
                    display_name: display_name.to_string(),
                    name: name.clone(),
                }),
            }
            return;
        }
        // The preview joins at once, with the first team's channels.
        let JoinTeamEvent::Join(id) = event else {
            return;
        };
        let JoinableTeams::Loaded(joinable) = self.join_team_view.read(cx).teams().clone() else {
            return;
        };
        let Some(joined) = joinable.into_iter().find(|team| &team.id == id) else {
            return;
        };
        let (mut teams, current) = {
            let model = self.teams_model.read(cx);
            (model.teams().to_vec(), model.current().cloned())
        };
        if !teams.iter().any(|team| team.id == joined.id) {
            teams.push(crate::teams::Team::new(joined.id.clone(), joined.name));
        }
        self.teams_model
            .update(cx, |model, cx| model.set_teams(teams, current, cx));
        self.switch_team(joined.id, window, cx);
    }

    /// Shows the team sync just joined once it is in the team list, as
    /// Mattermost does after a join.
    pub(super) fn arrive_in_joined_team(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.joining.clone() else {
            return;
        };
        if self.teams_model.read(cx).team(&id).is_some() {
            self.joining = None;
            self.switch_team(id, window, cx);
        }
    }

    /// Invite people (#962): the server's people not on `team`, a field
    /// for email invites, and the team's invite link once sync has them.
    pub(super) fn invite_to_current_team(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.team_rights(cx).invite {
            return;
        }
        let team = self.current_team(cx).and_then(|id| {
            let name = self.teams_model.read(cx).team(&id)?.name.clone();
            Some((id, name))
        });
        if let Some((id, name)) = team {
            self.invite_to_team(id, name, window, cx);
        }
    }

    pub(super) fn invite_to_team(
        &mut self,
        id: SharedString,
        name: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let people = preview::enabled().then(preview::profiles);
        let channels = match self.live.as_ref() {
            Some(live) => live.team_channels(&id),
            // The preview lets guests into the sidebar's channels.
            None if preview::enabled() => self
                .sidebar
                .read(cx)
                .model()
                .rows()
                .filter_map(|row| {
                    let private = match row.kind {
                        ChannelKind::Public => false,
                        ChannelKind::Private => true,
                        _ => return None,
                    };
                    Some(crate::directory::GuestChannel {
                        id: row.id.clone(),
                        name: row.name.clone(),
                        private,
                    })
                })
                .collect(),
            None => Vec::new(),
        };
        let group_synced = self
            .live
            .as_ref()
            .is_some_and(|live| live.team_group_synced(&id));
        self.inviting_team = Some(id.clone());
        self.team_invite_view.update(cx, |view, cx| {
            view.open_for_team(name, people, channels, group_synced, window, cx)
        });
        self.send(Request::TeamNonMembers {
            team_id: id.to_string(),
            group_constrained: group_synced,
        });
    }

    pub(super) fn on_team_invite_event(
        &mut self,
        _: &Entity<crate::directory::AddMembersView>,
        event: &AddMembersEvent,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        let AddMembersEvent::InviteToTeam {
            people,
            emails,
            guest_channels,
            message,
        } = event
        else {
            return;
        };
        let (Some(live), Some(team_id)) = (&self.live, self.inviting_team.take()) else {
            return;
        };
        if !people.is_empty() {
            live.send(Request::AddTeamMembers {
                team_id: team_id.to_string(),
                user_ids: people
                    .iter()
                    .map(|person| person.user_id.to_string())
                    .collect(),
            });
        }
        if !emails.is_empty() {
            live.send(Request::InviteByEmail {
                team_id: team_id.to_string(),
                emails: emails.clone(),
                guest_channels: guest_channels.clone(),
                message: message.clone(),
            });
        }
    }

    /// Team settings (#987) over this window: what the rail knows at
    /// once, then the server's answer with the description and invite link.
    pub(super) fn open_team_settings(
        &mut self,
        id: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (name, icon) = self
            .teams_model
            .read(cx)
            .team(&id)
            .map(|team| (team.name.clone(), team.icon))
            .unwrap_or_default();
        let team = crate::team_settings::TeamSettings {
            id: id.clone(),
            name,
            description: SharedString::default(),
            open: false,
            domains: SharedString::default(),
            icon,
            link: None,
            group_synced: false,
        };
        self.team_settings
            .update(cx, |view, cx| view.open(team, window, cx));
        self.send(Request::TeamSettings {
            team_id: id.to_string(),
        });
    }

    /// Integrations (#1071) for the shown team, with its channels from the
    /// sidebar for a webhook's channel.
    pub(super) fn open_integrations(
        &mut self,
        id: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = &self.live else {
            return;
        };
        let server = live.server().to_owned();
        live.send(Request::Integrations {
            team_id: id.to_string(),
        });
        let channels = self.sidebar.read(cx).channel_choices();
        // Only a system admin's apps can skip the consent screen; the
        // server quietly drops Trusted for anyone else.
        let may_trust = live.is_system_admin();
        self.integrations.update(cx, |view, cx| {
            view.may_trust = may_trust;
            view.open(id.to_string(), server, channels, window, cx)
        });
    }

    pub(super) fn on_team_members_event(
        &mut self,
        _: &Entity<crate::team_members::TeamMembersView>,
        event: &crate::team_members::TeamMembersEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::team_members::TeamMembersEvent;
        match event {
            TeamMembersEvent::Message(profile) => self.message(profile, window, cx),
            TeamMembersEvent::EditGroup { group_id, people } => {
                let group = crate::user_groups::UserGroups::read(cx)
                    .iter()
                    .find(|group| group.id == group_id.as_ref())
                    .cloned();
                if group.is_some() {
                    self.edit_group(group, people.clone(), window, cx);
                }
            }
        }
    }

    /// Asks "Leave {team}?" over this window, from a team tab's menu.
    pub(super) fn ask_leave_team(
        &mut self,
        id: SharedString,
        name: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leaving = Some((id, name));
        self.leave_team_dialog.open(window, cx);
        cx.notify();
    }

    /// Leaves `team` once the user confirmed: sync tells the server, and
    /// the team drops out of the list when it agrees. Leaving the team on
    /// screen moves the window to the next one.
    pub(super) fn leave_team(
        &mut self,
        team: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(live) = &self.live {
            return live.send(Request::LeaveTeam {
                team_id: team.to_string(),
            });
        }
        if preview::enabled() {
            let teams: Vec<_> = self
                .teams_model
                .read(cx)
                .teams()
                .iter()
                .filter(|kept| kept.id != team)
                .cloned()
                .collect();
            let current = self.teams_model.read(cx).current().cloned();
            let next = teams.first().map(|next| next.id.clone());
            if current.as_ref() == Some(&team)
                && let Some(next) = next
            {
                self.switch_team(next, window, cx);
            }
            let current = self.teams_model.read(cx).current().cloned();
            self.teams_model
                .update(cx, |model, cx| model.set_teams(teams, current, cx));
        }
    }

    /// Cmd/Ctrl+1…9 and Add server, on the window's root.
    pub(super) fn on_server_actions(root: Div, cx: &mut Context<Self>) -> Div {
        use crate::actions::*;
        use gpui_kit::InteractiveElement as _;
        macro_rules! switch {
            ($root:expr, $($action:ident => $index:literal),*) => {
                $root$(.on_action(cx.listener(|this, _: &$action, window, cx| {
                    this.switch_server($index, window, cx)
                })))*
            };
        }
        let root = root
            .on_action(
                cx.listener(|this, _: &AddServer, window, cx| this.add_server(None, window, cx)),
            )
            .on_action(cx.listener(|this, _: &PreviousServer, window, cx| {
                this.step_server(false, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &NextServer, window, cx| this.step_server(true, window, cx)),
            );
        switch!(
            root,
            SwitchServer1 => 0,
            SwitchServer2 => 1,
            SwitchServer3 => 2,
            SwitchServer4 => 3,
            SwitchServer5 => 4,
            SwitchServer6 => 5,
            SwitchServer7 => 6,
            SwitchServer8 => 7,
            SwitchServer9 => 8
        )
    }
}

/// Deletes an account's database and media folder in the background. Its
/// sync may still be closing the database, so a failed delete is tried
/// again for a few seconds.
pub(super) fn forget_files(database: PathBuf, media: Option<PathBuf>, cx: &mut App) {
    let executor = cx.background_executor().clone();
    cx.background_executor()
        .spawn(async move {
            // Copies of files whose messages never went.
            std::fs::remove_dir_all(matty_sync::outbox_dir(&database)).ok();
            for _ in 0..20 {
                match matty_sync::forget_account(&database, media.as_deref()) {
                    Ok(()) => return,
                    Err(error) => {
                        tracing::debug!(%error, "the cache is still in use");
                        executor.timer(Duration::from_millis(250)).await;
                    }
                }
            }
            tracing::warn!(path = %database.display(), "could not delete a signed-out cache");
        })
        .detach();
}
