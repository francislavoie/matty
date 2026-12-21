//! What the main window does about calls: tells [`crate::calls`] of each
//! server's calls and people, rings, says how a call ended, and goes to
//! its channel.

use std::time::Duration;

use gpui_kit::{AppContext as _, Context, Entity, SharedString, Subscription, Task, Window};
use matty_calls::{End, Microphone};
use matty_sync::{ChangeSet, Command};

use super::MainWindow;
use super::settings_pages::{Group, Row, USUAL, flag, local_row, local_switch};
use crate::actions::StartOrJoinCall;
use crate::calls::{self, CallsEvent, Place, Ring};
use crate::settings::{self, Settings, SoundDevice};
use crate::t;
use crate::transcript::display_name_as;
use crate::ui::select::{SelectEvent, SelectItem, SelectState};
use crate::ui::toast::{Notice, NoticeDismissal, ToastPlacement};
use crate::window_host::WindowHost as _;

/// The toast that tells of talking while muted.
const MUTED: &str = "calls.talking-muted";

/// The toast of a ringing call.
fn ring_id(call_id: &str) -> SharedString {
    format!("calls.ring.{call_id}").into()
}

/// A call's notice that waits for an answer or says what went wrong: at the
/// top of the window, below the header, away from the call bar and the
/// composer.
fn asking(notice: Notice) -> Notice {
    notice.placement(ToastPlacement::TopCenter)
}

impl MainWindow {
    /// Follows the calls, where this build has them.
    pub(super) fn follow_calls(window: &mut Window, cx: &mut Context<Self>) {
        let Some(calls) = calls::entity(cx) else {
            return;
        };
        // The headers make room for a call.
        let mut in_call = false;
        cx.observe(&calls, move |_, _, cx| {
            let now = calls::in_call(cx);
            if std::mem::replace(&mut in_call, now) != now {
                cx.notify();
            }
        })
        .detach();
        cx.subscribe_in(&calls, window, |this, _, event, window, cx| {
            this.on_calls_event(event, window, cx)
        })
        .detach();
    }

    /// A server's engine started.
    pub(super) fn add_calls_server(
        &self,
        key: &str,
        sync: matty_sync::SyncHandle,
        cx: &mut Context<Self>,
    ) {
        if let Some(calls) = calls::entity(cx) {
            calls.update(cx, |calls, _| calls.add_server(key, sync));
        }
    }

    /// The saved servers or the shown one changed: calls of those no longer
    /// followed end.
    pub(super) fn sync_calls_servers(&self, cx: &mut Context<Self>) {
        let Some(calls) = calls::entity(cx).filter(|_| !crate::preview::enabled()) else {
            return;
        };
        let account = settings::get(cx).account.clone();
        let shown = account.map(|account| account.data_key());
        let gone: Vec<String> = calls
            .read(cx)
            .servers()
            .filter(|key| self.watches.get(key).is_none())
            .map(str::to_owned)
            .collect();
        calls.update(cx, |calls, cx| {
            for key in gone {
                calls.remove_server(&key, cx);
            }
            if let Some(shown) = shown {
                calls.show_server(&shown, cx);
            }
        });
    }

    /// Leaves a server's call before the session it uses ends.
    pub(super) fn leave_calls_of(&self, key: &str, cx: &mut Context<Self>) {
        if let Some(calls) = calls::entity(cx) {
            calls.update(cx, |calls, cx| calls.remove_server(key, cx));
        }
    }

    /// Passes on what a server's engine said about calls and the people in
    /// them, after its watch took it.
    pub(super) fn heard_calls(&self, key: &str, change: &ChangeSet, cx: &mut Context<Self>) {
        let Some(calls) = calls::entity(cx) else {
            return;
        };
        match change {
            ChangeSet::Me(user) => {
                let admin = user.roles.split(' ').any(|role| role == "system_admin");
                calls.update(cx, |calls, cx| calls.set_admin(key, admin, cx));
            }
            // Names first, so a call that rings has its caller's.
            ChangeSet::Calls(server) => {
                let people = crate::calls::people_in(server);
                self.name_callers(key, people, cx);
                let places = server
                    .channels
                    .iter()
                    .filter(|(_, channel)| channel.call.is_some())
                    .filter_map(|(id, _)| Some((id.clone(), self.call_place(key, id, cx)?)))
                    .collect::<Vec<_>>();
                let server = server.clone();
                calls.update(cx, |calls, cx| {
                    calls.set_places(key, places);
                    calls.set_calls(key, server, cx);
                });
            }
            ChangeSet::Users(_) => {
                let people = calls.read(cx).nameless(key);
                if !people.is_empty() {
                    self.name_callers(key, people, cx);
                }
            }
            _ => {}
        }
    }

    /// Gives the calls the names of `people`, asking the server for those
    /// not known; [`ChangeSet::Users`] brings them.
    fn name_callers(&self, key: &str, people: Vec<String>, cx: &mut Context<Self>) {
        let (Some(calls), Some(watch)) = (calls::entity(cx), self.watches.get(key)) else {
            return;
        };
        let format = settings::get(cx).name_format;
        let mut names = Vec::new();
        let mut unknown = Vec::new();
        for id in people {
            match watch.user(&id) {
                Some(user) => {
                    let name = display_name_as(user, format).into();
                    names.push((id, name));
                }
                None => unknown.push(id),
            }
        }
        // Each is asked for once: the calls remember who is awaited.
        let unknown = calls.update(cx, |calls, cx| {
            calls.set_names(key, names, cx);
            calls.not_asked(key, unknown)
        });
        if !unknown.is_empty() {
            watch.send(Command::WatchUsers { ids: unknown });
        }
    }

    /// What to call a channel in a server's call.
    fn call_place(&self, key: &str, channel_id: &str, cx: &Context<Self>) -> Option<SharedString> {
        if self.is_shown(key, cx)
            && let Some(live) = &self.live
            && let Some(row) = live.row_on_any_team(channel_id).0
        {
            return Some(row.name);
        }
        let format = settings::get(cx).name_format;
        self.watches.get(key)?.channel_name(channel_id, format)
    }

    fn on_calls_event(&mut self, event: &CallsEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            CallsEvent::Ring(ring) => self.ring(ring, window, cx),
            CallsEvent::RingStopped { call_id } => {
                let id = ring_id(call_id);
                self.toasts.update(cx, |toasts, cx| toasts.dismiss(&id, cx));
            }
            CallsEvent::Ended { place, name, end } => self.call_ended(place, name, end, cx),
            CallsEvent::Microphone(state) => {
                let (title, detail) = match state {
                    Microphone::Missing => {
                        (t!("calls-no-microphone"), t!("calls-no-microphone-detail"))
                    }
                    Microphone::Blocked => (t!("calls-no-sound"), t!("calls-no-sound-detail")),
                    Microphone::Ready => return,
                };
                let notice = Notice::new(title)
                    .description(detail)
                    .cancel(t!("calls-dismiss"))
                    .timeout(Duration::from_secs(10));
                self.show_notice("calls.microphone", asking(notice), cx);
            }
            CallsEvent::TalkingMuted(true) => {
                let unmute = crate::actions::tooltip_text(
                    &t!("calls-unmute"),
                    "Mute in a call", // i18n-ignore: a keymap row
                );
                let notice = Notice::new(t!("calls-talking-muted"))
                    .description(t!("calls-talking-muted-detail"))
                    .action(unmute, |_, cx| {
                        if let Some(calls) = calls::entity(cx) {
                            calls.update(cx, |calls, cx| calls.unmute(cx));
                        }
                    })
                    .timeout(Duration::from_secs(8));
                self.show_notice(MUTED, asking(notice), cx);
            }
            CallsEvent::TalkingMuted(false) => {
                let id = MUTED.into();
                self.toasts.update(cx, |toasts, cx| toasts.dismiss(&id, cx));
            }
            CallsEvent::Show(place) => self.show_call(place, window, cx),
            CallsEvent::OpenInBrowser(place) => self.open_call_in_browser(place, window, cx),
            CallsEvent::Continued => {
                let notice = Notice::new(t!("calls-continued")).cancel(t!("calls-dismiss"));
                self.show_notice("calls.ended", notice.timeout(Duration::from_secs(5)), cx);
            }
        }
    }

    /// Someone calls: a card with Join and Ignore, and a notification while
    /// Matty is in the background. Do not disturb and quiet hours keep both
    /// away, as they do messages.
    fn ring(&mut self, ring: &Ring, window: &mut Window, cx: &mut Context<Self>) {
        let Some(calls) = calls::entity(cx) else {
            return;
        };
        let settings = settings::get(cx);
        let key = &ring.place.server;
        let now = jiff::Timestamp::now();
        let watch = self.watches.get(key);
        let quiet = !settings.call_ring
            || settings.quiet_hours.holds_now()
            || settings.server_paused(key, now.as_millisecond())
            || watch.is_some_and(|watch| watch.dnd(now.as_second()));
        if quiet {
            return;
        }
        let sharing = crate::user_notes::sharing(cx);
        let hidden = sharing || !settings.notification_text;
        let sound = watch.is_none_or(|watch| watch.calls_sound());
        let caller = calls
            .read(cx)
            .name(key, &ring.caller)
            .unwrap_or_else(|| t!("calls-someone"));
        let title = t!("calls-ringing", name = caller.to_string());
        let place = calls.read(cx).place_name(&ring.place);
        let name = place.clone().unwrap_or_else(|| caller.clone());
        // Where, when that is not the caller: a group, or another server.
        let mut detail: Vec<String> = place
            .filter(|place| *place != caller)
            .map(|place| place.to_string())
            .into_iter()
            .collect();
        if !self.is_shown(key, cx)
            && let Some(server) = self
                .settings
                .read(cx)
                .get()
                .servers
                .iter()
                .find(|server| server.data_key() == *key)
        {
            detail.push(server.label().to_owned());
        }
        let shown_title = if sharing {
            t!("calls-ringing", name = t!("calls-someone").to_string())
        } else {
            title.clone()
        };
        let mut notice = Notice::new(shown_title)
            .persistent()
            .cancel(t!("calls-ignore"))
            .action(t!("calls-join"), {
                let ring = ring.clone();
                move |_, cx| {
                    let (place, name) = (ring.place.clone(), name.clone());
                    let call_id = Some(ring.call_id.clone());
                    if let Some(calls) = calls::entity(cx) {
                        calls.update(cx, |calls, cx| calls.join(place, name, call_id, cx));
                    }
                }
            })
            .on_dismiss({
                let ring = ring.clone();
                move |why: NoticeDismissal, cx| {
                    if why.by_reader()
                        && let Some(calls) = calls::entity(cx)
                    {
                        calls.update(cx, |calls, cx| calls.ignore(&ring, cx));
                    }
                }
            });
        if !detail.is_empty() && !sharing {
            notice = notice.description(detail.join(" · "));
        }
        if !sharing {
            let (ring, caller) = (ring.clone(), caller.clone());
            notice = notice.media(move |_, cx| calls::caller_face(&ring, &caller, cx));
        }
        self.show_notice(ring_id(&ring.call_id), asking(notice), cx);
        if !window.is_window_active() {
            self.notified_on(key, &ring.post_id);
            self.notifier.show(&matty_notify::Notification {
                title: if hidden {
                    t!("calls-ringing-hidden").to_string()
                } else {
                    title.to_string()
                },
                body: if hidden {
                    String::new()
                } else {
                    detail.join(" · ")
                },
                // A click goes to the call's card, with the ring's over it.
                channel_id: ring.place.channel_id.clone(),
                post_id: ring.post_id.clone(),
                mention: true,
                sound: sound.then(matty_notify::Sound::default),
                ..matty_notify::Notification::default()
            });
        }
    }

    fn call_ended(
        &mut self,
        place: &Place,
        name: &SharedString,
        end: &End,
        cx: &mut Context<Self>,
    ) {
        let name = name.to_string();
        let (text, again) = match end {
            // The sign-in screen says the rest.
            End::Left | End::SignedOut => return,
            End::Over => (t!("calls-end-over", name = name.clone()), false),
            End::Removed => (t!("calls-end-removed", name = name.clone()), false),
            End::Refused(reason) if !reason.trim().is_empty() => {
                (t!("calls-end-refused", reason = reason.trim()), false)
            }
            End::Refused(_) | End::Unreachable => (t!("calls-end-unreachable"), true),
            End::Lost => (t!("calls-end-lost", name = name.clone()), true),
            End::Unsupported => (t!("calls-end-unsupported"), false),
            End::Audio => (t!("calls-end-audio"), true),
        };
        let mut notice = Notice::new(text).timeout(Duration::from_secs(10));
        notice = if again {
            let (place, name) = (place.clone(), SharedString::from(name));
            notice.action(t!("calls-try-again"), move |_, cx| {
                if let Some(calls) = calls::entity(cx) {
                    calls.update(cx, |calls, cx| {
                        calls.join(place.clone(), name.clone(), None, cx)
                    });
                }
            })
        } else {
            notice.cancel(t!("calls-dismiss"))
        };
        // A call that ended as calls do is no news worth the top.
        if !matches!(end, End::Over) {
            notice = asking(notice);
        }
        self.show_notice("calls.ended", notice, cx);
    }

    /// Goes to a call's channel, switching to its server first if need be.
    fn show_call(&mut self, place: &Place, window: &mut Window, cx: &mut Context<Self>) {
        if !crate::preview::enabled() && !self.is_shown(&place.server, cx) {
            let servers = &settings::get(cx).servers;
            let index = servers
                .iter()
                .position(|server| server.data_key() == place.server);
            let Some(index) = index else {
                return;
            };
            self.switch_server(index, window, cx);
            if !self.is_shown(&place.server, cx) {
                return;
            }
        }
        self.open_channel(place.channel_id.clone().into(), window, cx);
    }

    /// Opens the call's channel in the web app, which joins by itself.
    fn open_call_in_browser(&mut self, place: &Place, window: &mut Window, cx: &mut Context<Self>) {
        // The address has the team in it, which only the server on screen
        // knows.
        if !crate::preview::enabled() && !self.is_shown(&place.server, cx) {
            self.show_call(place, window, cx);
        }
        let link = self.is_shown(&place.server, cx).then(|| {
            let live = self.live.as_ref()?;
            live.channel_link(&place.channel_id)
        });
        let link = link.flatten().or_else(|| {
            let id = &place.channel_id;
            crate::preview::enabled()
                .then(|| format!("{}/matty/channels/{id}", super::PREVIEW_SERVER))
        });
        match link {
            Some(link) => cx.open_url(&format!("{link}?join_call=true")),
            // The server is still loading: its front page is a start.
            None => {
                let settings = settings::get(cx);
                let servers = &settings.servers;
                let server = servers.iter().find(|s| s.data_key() == place.server);
                if let Some(server) = server.map(|server| server.server.clone()) {
                    cx.open_url(&server);
                }
            }
        }
    }

    /// The shortcut: what the header's button of the channel in view does.
    pub(super) fn start_or_join_call(
        &mut self,
        _: &StartOrJoinCall,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(calls) = calls::entity(cx) else {
            return;
        };
        if self.threads_open || self.drafts_open {
            return;
        }
        self.channel.update(cx, |channel, cx| {
            if let Some(channel) = channel.call_channel() {
                calls.update(cx, |calls, cx| calls.start_or_join(&channel, cx));
            }
        });
    }
}

/// The palette's Leave, while in a call; it has no keys of its own.
pub(super) fn commands(cx: &gpui_kit::App) -> Option<crate::channel::ChannelCommand> {
    calls::entity(cx)?.read(cx).current()?;
    Some(crate::channel::ChannelCommand {
        id: "calls.leave".into(),
        label: t!("calls-leave-command"),
        run: std::rc::Rc::new(|_, cx| {
            if let Some(calls) = calls::entity(cx) {
                calls.update(cx, |calls, cx| calls.leave(cx));
            }
        }),
    })
}

/// Settings' menus of this computer's devices, read each time its page
/// opens.
#[derive(Default)]
pub(super) struct DeviceMenus {
    devices: matty_calls::Devices,
    /// The system answered.
    known: bool,
    failed: bool,
    reading: Option<Task<()>>,
    menus: Option<[(Entity<SelectState>, Subscription); 2]>,
}

/// Which of a call's two devices.
#[derive(Clone, Copy)]
enum Role {
    Microphone,
    Speaker,
}

impl Role {
    fn setting(self, settings: &mut Settings) -> &mut Option<SoundDevice> {
        match self {
            Self::Microphone => &mut settings.call_microphone,
            Self::Speaker => &mut settings.call_speaker,
        }
    }

    fn found(self, devices: &matty_calls::Devices) -> &[matty_calls::Device] {
        match self {
            Self::Microphone => &devices.microphones,
            Self::Speaker => &devices.speakers,
        }
    }
}

/// The system's own choice first, then each device; the chosen one also
/// while it is not connected, so Settings still says which it is.
fn device_items(
    found: &[matty_calls::Device],
    chosen: Option<&SoundDevice>,
    known: bool,
) -> Vec<SelectItem> {
    let mut items = vec![SelectItem::new("", t!("prefs-calls-system"))];
    items.extend(
        found
            .iter()
            .map(|device| SelectItem::new(device.id.clone(), device.name.clone())),
    );
    if let Some(chosen) = chosen
        && !found.iter().any(|device| device.id == chosen.id)
    {
        let label = if known {
            t!("prefs-calls-missing", name = chosen.name.clone())
        } else {
            chosen.name.clone().into()
        };
        items.push(SelectItem::new(chosen.id.clone(), label));
    }
    items
}

impl MainWindow {
    /// Settings' Calls page.
    pub(super) fn calls_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<Group> {
        if self.call_devices.menus.is_none() {
            self.read_call_devices(cx);
        }
        let microphone = self.device_menu(Role::Microphone, window, cx);
        let speaker = self.device_menu(Role::Speaker, window, cx);
        let settings = settings::get(cx);
        let mut first = Row::new("preferences.calls.microphone", t!("prefs-calls-microphone"))
            .select_from(microphone);
        if self.call_devices.failed {
            first = first.description(t!("prefs-calls-unavailable"));
        }
        let devices = Group::new("preferences.calls.devices", t!("prefs-calls-devices"))
            .note(t!("prefs-this-computer"))
            .row(first)
            .row(
                Row::new("preferences.calls.speaker", t!("prefs-calls-speaker"))
                    .select_from(speaker),
            );
        let muted = t!("prefs-calls-start-muted");
        let joining = Group::new("preferences.calls.joining", t!("prefs-calls-joining"))
            .note(t!("prefs-this-computer"))
            .row(
                Row::new("preferences.calls.start-muted", muted.clone()).control(local_switch(
                    "preferences.calls.start-muted.switch",
                    muted,
                    flag!(settings.call_start_muted),
                )),
            )
            .row(local_row(
                "preferences.calls.ring",
                t!("prefs-calls-ring"),
                t!("prefs-calls-ring-detail"),
                flag!(settings.call_ring),
            ))
            .row(
                local_row(
                    "preferences.calls.muted-notice",
                    t!("prefs-calls-muted-notice"),
                    t!("prefs-calls-muted-notice-detail"),
                    flag!(settings.call_muted_notice),
                )
                .fold(),
            );
        vec![devices, joining]
    }

    /// Settings closed: its next opening reads the devices again.
    pub(super) fn forget_call_devices(&mut self) {
        self.call_devices = DeviceMenus::default();
    }

    fn device_menu(
        &mut self,
        role: Role,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<SelectState> {
        let mut settings = settings::get(cx).clone();
        let chosen = role.setting(&mut settings).clone();
        let menus = &self.call_devices;
        let items = device_items(role.found(&menus.devices), chosen.as_ref(), menus.known);
        let menus = self.call_devices.menus.get_or_insert_with(|| {
            [Role::Microphone, Role::Speaker].map(|role| {
                let state = cx.new(|cx| SelectState::new(Vec::new(), window, cx));
                let changed = cx.subscribe(&state, move |this, state, event: &SelectEvent, cx| {
                    if let SelectEvent::Change(Some(id)) = event {
                        let items = state.read(cx).items();
                        let name = items.iter().find(|item| item.value == *id);
                        let name = name.map(|item| item.label.to_string());
                        this.pick_device(role, id, name.unwrap_or_default(), cx);
                    }
                });
                (state, changed)
            })
        });
        let [(microphone, _), (speaker, _)] = menus;
        let state = match role {
            Role::Microphone => microphone.clone(),
            Role::Speaker => speaker.clone(),
        };
        let value = SharedString::from(chosen.map(|device| device.id).unwrap_or_default());
        state.update(cx, |state, cx| {
            let same = state.items().len() == items.len()
                && state
                    .items()
                    .iter()
                    .zip(&items)
                    .all(|(a, b)| a.value == b.value && a.label == b.label);
            if !same {
                state.set_items(items, cx);
            }
            if state.value() != Some(&value) {
                state.set_value(Some(value), window, cx);
            }
        });
        state
    }

    fn pick_device(&mut self, role: Role, id: &str, name: String, cx: &mut Context<Self>) {
        let device = (!id.is_empty()).then(|| SoundDevice {
            id: id.to_owned(),
            name,
        });
        let mut settings = settings::get(cx).clone();
        if *role.setting(&mut settings) == device {
            return;
        }
        settings::change(cx, |settings| *role.setting(settings) = device);
        if let Some(calls) = calls::entity(cx) {
            calls.update(cx, |calls, cx| calls.use_devices(cx));
        }
    }

    /// Reads the devices, away from the UI: the system can take a while. It
    /// opens none of them.
    fn read_call_devices(&mut self, cx: &mut Context<Self>) {
        if self.call_devices.reading.is_some() {
            return;
        }
        if cx.has_global::<crate::test_support::TestWindow>() || crate::preview::enabled() {
            return;
        }
        let read = cx
            .background_executor()
            .spawn(async { matty_calls::devices() });
        self.call_devices.reading = Some(cx.spawn(async move |this, cx| {
            let found = read.await;
            this.update(cx, |this, cx| {
                this.call_devices.failed = found.is_err();
                if let Ok(devices) = found {
                    this.call_devices.devices = devices;
                    this.call_devices.known = true;
                }
                cx.notify();
            })
            .ok();
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chosen_device_stays_listed_while_unplugged() {
        let found = [matty_calls::Device {
            id: "a".into(),
            name: "Desk microphone".into(),
        }];
        let labels = |chosen: Option<&SoundDevice>, known| {
            device_items(&found, chosen, known)
                .iter()
                .map(|item| item.label.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(labels(None, true), ["System default", "Desk microphone"]);
        let headset = SoundDevice {
            id: "b".into(),
            name: "Headset".into(),
        };
        assert_eq!(labels(Some(&headset), true)[2], "Headset (not connected)");
        // Before the system answers, nobody knows.
        assert_eq!(labels(Some(&headset), false)[2], "Headset");
    }

    /// Keeps what would have been shown outside Matty.
    #[derive(Clone, Default)]
    struct Kept(std::rc::Rc<std::cell::RefCell<Vec<matty_notify::Notification>>>);

    impl matty_notify::Notifier for Kept {
        fn show(&self, notification: &matty_notify::Notification) {
            self.0.borrow_mut().push(notification.clone());
        }
        fn withdraw(&self, _: &str) {}
        fn set_badge(&self, _: matty_notify::Badge) {}
    }

    #[gpui_kit::test]
    fn a_click_on_a_rings_notification_opens_its_channel(cx: &mut gpui_kit::TestAppContext) {
        cx.update(calls::install);
        let (view, _sender, cx) = crate::main_window::switch_tests::launch(cx);
        let account = crate::settings::SavedAccount {
            server: "http://localhost".into(),
            user_id: "me".into(),
            ..Default::default()
        };
        let ring = Ring {
            place: Place {
                server: account.data_key(),
                channel_id: "general".into(),
            },
            call_id: "call".into(),
            caller: "ben".into(),
            post_id: "call-post".into(),
        };
        let kept = Kept::default();
        view.update_in(cx, |this, window, cx| {
            settings::change(cx, |s| s.account = Some(account));
            this.notifier = Box::new(kept.clone());
            this.open_channel("town".into(), window, cx);
            this.on_calls_event(&CallsEvent::Ring(ring.clone()), window, cx);
            assert!(this.toasts.read(cx).contains("calls.ring.call"));
        });
        let shown = kept.0.borrow().clone();
        assert_eq!(shown.len(), 1, "Matty is in the background");
        view.update_in(cx, |this, window, cx| {
            let clicked = matty_notify::Clicked {
                channel_id: shown[0].channel_id.clone(),
                post_id: shown[0].post_id.clone(),
                root_id: shown[0].root_id.clone(),
                activation_token: None,
            };
            this.open_notification(clicked, window, cx);
            assert_eq!(this.selected_channel.as_deref(), Some("general"));
            // Still to be answered.
            assert!(this.toasts.read(cx).contains("calls.ring.call"));
        });
    }
}
