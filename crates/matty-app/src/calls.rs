//! Calls (audio, Mattermost's Calls plugin): the one call the user is in,
//! the calls going on in every saved server's channels, and what shows
//! them. The call itself runs in `matty-calls`, on its own thread and with
//! its own connection, so it outlives a switch to another server.
//!
//! [`Calls`] exists only in a build that can join calls (the `calls`
//! feature), in the preview and in tests. Without it every function here
//! gives nothing, and a call's post opens in the browser as any plugin's
//! post does; the web build has `calls_web.rs` instead.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_icons::{LucideIcon, lucide};
use gpui_kit::base::ElementExt as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, AvailableSpace, Bounds, Context, ElementId, Entity,
    EventEmitter, Global, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render,
    Rgba, SharedString, Size, StatefulInteractiveElement as _, Styled as _, Subscription, Task,
    Window, div, px, size,
};
use matty_api::models::CallState;
use matty_calls::{Audio, Call, CallHandle, End, Microphone, Participant, Phase};
use matty_sync::{CallsCommand, Command, Request, ServerCalls, SyncHandle};

use crate::actions::{self, LeaveCall, ToggleCallMute};
use crate::settings;
use crate::style::{self, TypeStyleExt as _, metrics, scaled};
use crate::t;
use crate::ui::{
    avatar::{Avatar, AvatarSize},
    button::{Button, ButtonSize, ButtonVariant, contrast_ratio, tint_colors},
    theme::UiTheme,
    tooltip::{AnchoredTooltip as _, text_tooltip},
};

/// This build joins calls.
pub const AVAILABLE: bool = matty_calls::AVAILABLE;

/// How long a call rings.
const RING: Duration = Duration::from_secs(30);

/// How long the browser has to join after "Open in browser". Later, another
/// connection of the user's is one of its own.
const HANDOFF: Duration = Duration::from_secs(120);

/// What the microphone hears this soon after a key is the keyboard.
const TYPING: Duration = Duration::from_secs(1);

/// A channel on a server. The server is a saved account's data key.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Place {
    pub server: String,
    pub channel_id: String,
}

/// A channel's kind and name, for the header's button.
#[derive(Clone, Debug)]
pub struct Channel<'a> {
    pub id: &'a str,
    pub name: &'a SharedString,
    /// Mattermost's letter: `D` for a direct message.
    pub kind: &'static str,
}

/// What a post of a call shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CallPost {
    pub post_id: SharedString,
    pub channel_id: SharedString,
    /// Milliseconds since the epoch.
    pub started_at: i64,
    /// When it ended, 0 while it goes on.
    pub ended_at: i64,
}

impl CallPost {
    /// Reads a `custom_calls` post.
    pub fn of(post: &matty_api::models::Post) -> Option<Self> {
        if post.kind != "custom_calls" {
            return None;
        }
        let time = |key: &str| {
            let value = post.props.get(key)?;
            // Whole numbers, which JSON may also write as 1.7e12.
            value
                .as_i64()
                .or_else(|| value.as_f64().map(|value| value as i64))
        };
        Some(Self {
            post_id: post.id.clone().into(),
            channel_id: post.channel_id.clone().into(),
            started_at: time("start_at").unwrap_or(post.create_at),
            ended_at: time("end_at").unwrap_or_default(),
        })
    }
}

/// A call ringing for the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ring {
    pub place: Place,
    pub call_id: String,
    /// Who calls.
    pub caller: String,
    /// The call's card in the channel.
    pub post_id: String,
}

/// What the window does about calls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallsEvent {
    /// A call starts ringing.
    Ring(Ring),
    /// It stops: answered, ignored, over, or long enough.
    RingStopped { call_id: String },
    /// The user's call is over.
    Ended {
        place: Place,
        name: SharedString,
        end: End,
    },
    /// The microphone does not work.
    Microphone(Microphone),
    /// The user talks while muted, or is no longer to be told so.
    TalkingMuted(bool),
    /// The call's name was clicked.
    Show(Place),
    /// The web app is to join the call too.
    OpenInBrowser(Place),
    /// It did, after the user asked, and this one left.
    Continued,
}

struct Server {
    sync: Option<SyncHandle>,
    calls: Arc<ServerCalls>,
    admin: bool,
    /// People's names, for those in its calls.
    names: HashMap<String, SharedString>,
    /// Whose names were asked for.
    asked: HashSet<String>,
    /// What to call the channels with calls.
    places: HashMap<String, SharedString>,
}

struct Active {
    place: Place,
    name: SharedString,
    call: Call,
    handle: Option<CallHandle>,
    clock: Entity<Clock>,
    handoff: Option<Handoff>,
    /// The user was told that they talk while muted.
    told_muted: bool,
    /// When a key was last pressed in Matty.
    typed: Option<Instant>,
    _keys: Subscription,
    _task: Task<()>,
}

/// The user opened the call in the browser, which may want a sign-in
/// first: this one goes on until the browser is in the call.
struct Handoff {
    /// The user's connections that are not the browser's: this one, and
    /// those of other devices from before.
    known: HashSet<String>,
    _timeout: Task<()>,
}

/// Every server's calls, and the user's.
pub struct Calls {
    servers: BTreeMap<String, Server>,
    /// The server the window shows.
    shown: String,
    active: Option<Active>,
    ringing: Vec<(Ring, Task<()>)>,
    /// Calls that rang, so none rings twice.
    rung: HashSet<String>,
    /// Goes up when what channels show changes: which have a call, who is in
    /// it, and what they are called. Who talks or is muted is only for the
    /// bar ([`Bar`]), which hears of everything.
    revision: u64,
}

impl EventEmitter<CallsEvent> for Calls {}

struct GlobalCalls {
    calls: Entity<Calls>,
    bar: Entity<Bar>,
    pill: Entity<Bar>,
}
impl Global for GlobalCalls {}

/// Sets calls up where this build has them.
pub fn init(cx: &mut App) {
    if AVAILABLE || crate::preview::call() {
        install(cx);
    }
}

/// Sets calls up. Nothing runs until there is a call.
pub(crate) fn install(cx: &mut App) -> Entity<Calls> {
    if let Some(calls) = entity(cx) {
        return calls;
    }
    let calls = cx.new(|cx| {
        cx.on_app_quit(|this: &mut Calls, cx| {
            // The server hears of it at once instead of missing the user.
            let left = this.active.take().and_then(|active| active.handle);
            let wait = left.map(|handle| {
                handle.leave();
                cx.background_executor().timer(Duration::from_millis(150))
            });
            async move {
                if let Some(wait) = wait {
                    wait.await;
                }
            }
        })
        .detach();
        Calls {
            servers: BTreeMap::new(),
            shown: String::new(),
            active: None,
            ringing: Vec::new(),
            rung: HashSet::new(),
            revision: 0,
        }
    });
    let bar = cx.new(|cx| Bar::new(&calls, false, cx));
    let pill = cx.new(|cx| Bar::new(&calls, true, cx));
    cx.set_global(GlobalCalls {
        calls: calls.clone(),
        bar,
        pill,
    });
    // These work in every window, so also with Settings or a pop-out in
    // front.
    cx.on_action(|_: &ToggleCallMute, cx| {
        with(cx, |calls, cx| calls.toggle_mute(cx));
    });
    cx.on_action(|_: &LeaveCall, cx| with(cx, |calls, cx| calls.leave(cx)));
    calls
}

/// The calls, where this build has them.
pub fn entity(cx: &App) -> Option<Entity<Calls>> {
    cx.try_global::<GlobalCalls>()
        .map(|global| global.calls.clone())
}

fn with(cx: &mut App, change: impl FnOnce(&mut Calls, &mut Context<Calls>)) {
    if let Some(calls) = entity(cx) {
        calls.update(cx, change);
    }
}

/// Runs `changed` on a view when what channels show of the calls changes.
pub fn follow<T: 'static>(
    cx: &mut Context<T>,
    changed: impl Fn(&mut T, &mut Context<T>) + 'static,
) {
    let Some(calls) = entity(cx) else {
        return;
    };
    let mut seen = calls.read(cx).revision;
    cx.observe(&calls, move |this, calls, cx| {
        let revision = calls.read(cx).revision;
        if std::mem::replace(&mut seen, revision) != revision {
            changed(this, cx);
        }
    })
    .detach();
}

/// Everyone in a server's calls, and who started them.
pub fn people_in(calls: &ServerCalls) -> Vec<String> {
    let calls = calls.channels.values().filter_map(|c| c.call.as_ref());
    calls
        .flat_map(|call| {
            let people = call.sessions.iter().map(|session| &session.user_id);
            people.chain([&call.owner_id])
        })
        .filter(|id| !id.is_empty())
        .cloned()
        .collect()
}

/// Milliseconds since the epoch.
fn now() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

/// The devices Settings chose. `MATTY_CALLS_AUDIO=synthetic` sends a test
/// tone and plays nothing, for trying calls without touching a device.
fn audio(cx: &App) -> Audio {
    if std::env::var_os("MATTY_CALLS_AUDIO").is_some_and(|value| value == "synthetic") {
        return Audio::Synthetic;
    }
    let settings = settings::get(cx);
    if settings.call_microphone.is_none() && settings.call_speaker.is_none() {
        return Audio::System;
    }
    let id = |device: &Option<crate::settings::SoundDevice>| {
        device.as_ref().map(|device| device.id.clone())
    };
    Audio::Chosen {
        microphone: id(&settings.call_microphone),
        speaker: id(&settings.call_speaker),
    }
}

impl Calls {
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.revision = self.revision.wrapping_add(1);
        cx.notify();
    }

    /// The window shows this server now.
    pub fn show_server(&mut self, server: &str, cx: &mut Context<Self>) {
        if self.shown != server {
            self.shown = server.to_owned();
            self.changed(cx);
        }
    }

    /// A server's engine started: follow its calls.
    pub fn add_server(&mut self, server: &str, sync: SyncHandle) {
        sync.send(Command::Calls(CallsCommand::Follow));
        self.servers.insert(
            server.to_owned(),
            Server {
                sync: Some(sync),
                calls: Arc::default(),
                admin: false,
                names: HashMap::new(),
                asked: HashSet::new(),
                places: HashMap::new(),
            },
        );
    }

    /// A server is signed out of, expired or no longer saved: its call ends
    /// and nothing of it rings.
    pub fn remove_server(&mut self, server: &str, cx: &mut Context<Self>) {
        if self
            .active
            .as_ref()
            .is_some_and(|active| active.place.server == server)
        {
            self.leave(cx);
        }
        if self.servers.remove(server).is_some() {
            self.ring(cx);
            self.changed(cx);
        }
    }

    /// The preview's calls, on a server that is not there.
    pub(crate) fn seed(
        &mut self,
        calls: ServerCalls,
        names: HashMap<String, SharedString>,
        cx: &mut Context<Self>,
    ) {
        let server = Server {
            sync: None,
            calls: Arc::new(calls),
            admin: false,
            names,
            asked: HashSet::new(),
            places: HashMap::new(),
        };
        self.servers.insert(self.shown.clone(), server);
        // Once there is a window to show it.
        cx.spawn(async move |this, cx| {
            this.update(cx, |this, cx| {
                this.ring(cx);
                this.changed(cx);
            })
            .ok();
        })
        .detach();
    }

    /// The preview is in a call as soon as it asks: with those in it, the
    /// first of them talking.
    fn preview_join(&mut self, place: Place, name: SharedString, cx: &mut Context<Self>) {
        let muted = settings::get(cx).call_start_muted && !crate::preview::call_mode("unmuted"); // i18n-ignore: a preview
        let known = self
            .servers
            .get(&place.server)
            .and_then(|server| server.calls.call(&place.channel_id).cloned());
        let mut call = Call {
            channel_id: place.channel_id.clone(),
            phase: Phase::Connected,
            started_at: known.as_ref().map_or_else(now, |call| call.start_at),
            host_id: known
                .as_ref()
                .map_or_else(|| "u-arya".into(), |call| call.host_id.clone()),
            muted,
            ..Call::default()
        };
        let others = known.iter().flat_map(|call| call.sessions.iter());
        call.participants.extend(others.map(|session| {
            Participant {
                session_id: session.session_id.clone(),
                user_id: session.user_id.clone(),
                muted: !session.unmuted,
                sharing: known
                    .as_ref()
                    .is_some_and(|call| call.screen_sharing_session_id == session.session_id),
                ..Participant::default()
            }
        }));
        let talking = crate::preview::call_talking();
        let mut voices = call.participants.iter_mut().filter(|p| !p.muted);
        for person in voices.by_ref().take(talking) {
            person.talking = true;
        }
        call.participants.push(Participant {
            session_id: "s-here".into(),
            user_id: "u-arya".into(),
            here: true,
            muted,
            ..Participant::default()
        });
        self.begin(place, name, muted, Task::ready(()), cx);
        self.update_call(call, cx);
        // i18n-ignore: a preview
        if crate::preview::call_mode("notice") {
            // Once there is a window to show it.
            cx.spawn(async move |this, cx| {
                this.update(cx, |this, cx| this.talking_muted(cx)).ok();
            })
            .detach();
        }
    }

    /// Whether the user administers the server, who may start calls while
    /// the plugin is being tried out.
    pub fn set_admin(&mut self, server: &str, admin: bool, cx: &mut Context<Self>) {
        if let Some(server) = self.servers.get_mut(server)
            && server.admin != admin
        {
            server.admin = admin;
            self.changed(cx);
        }
    }

    /// A server's calls changed.
    pub fn set_calls(&mut self, server: &str, calls: Arc<ServerCalls>, cx: &mut Context<Self>) {
        let Some(known) = self.servers.get_mut(server) else {
            return;
        };
        known.calls = calls;
        self.ring(cx);
        if server == self.shown {
            self.changed(cx);
        }
    }

    /// The people in a server's calls whose names are not known yet.
    pub fn nameless(&self, server: &str) -> Vec<String> {
        let Some(known) = self.servers.get(server) else {
            return Vec::new();
        };
        let watched = people_in(&known.calls);
        let mine = self
            .active
            .iter()
            .filter(|active| active.place.server == server)
            .flat_map(|active| active.call.participants.iter())
            .map(|person| person.user_id.clone());
        let mut people: Vec<String> = watched
            .into_iter()
            .chain(mine)
            .filter(|id| !known.names.contains_key(id))
            .collect();
        people.sort();
        people.dedup();
        people
    }

    /// Learns people's names.
    pub fn set_names(
        &mut self,
        server: &str,
        names: impl IntoIterator<Item = (String, SharedString)>,
        cx: &mut Context<Self>,
    ) {
        let Some(known) = self.servers.get_mut(server) else {
            return;
        };
        let mut news = false;
        for (id, name) in names {
            news |= known.names.insert(id, name.clone()) != Some(name);
        }
        if news {
            self.changed(cx);
        }
    }

    /// Those of `people` whose names were not asked for before.
    pub fn not_asked(&mut self, server: &str, people: Vec<String>) -> Vec<String> {
        let Some(known) = self.servers.get_mut(server) else {
            return Vec::new();
        };
        let asked = &mut known.asked;
        people
            .into_iter()
            .filter(|id| asked.insert(id.clone()))
            .collect()
    }

    /// Learns what to call channels with calls.
    pub fn set_places(
        &mut self,
        server: &str,
        places: impl IntoIterator<Item = (String, SharedString)>,
    ) {
        if let Some(known) = self.servers.get_mut(server) {
            known.places.extend(places);
        }
    }

    pub(crate) fn place_name(&self, place: &Place) -> Option<SharedString> {
        let server = self.servers.get(&place.server)?;
        server.places.get(&place.channel_id).cloned()
    }

    /// The servers followed.
    pub fn servers(&self) -> impl Iterator<Item = &str> {
        self.servers.keys().map(String::as_str)
    }

    pub(crate) fn name(&self, server: &str, user_id: &str) -> Option<SharedString> {
        self.servers.get(server)?.names.get(user_id).cloned()
    }

    /// The call the user is in.
    pub fn current(&self) -> Option<(&Place, &Call)> {
        self.active
            .as_ref()
            .map(|active| (&active.place, &active.call))
    }

    fn is_in(&self, place: &Place) -> bool {
        self.active
            .as_ref()
            .is_some_and(|active| active.place == *place)
    }

    /// A channel's call, on the server the window shows.
    fn call_in(&self, channel_id: &str) -> Option<&Arc<CallState>> {
        self.servers.get(&self.shown)?.calls.call(channel_id)
    }

    fn here(&self, channel_id: &str) -> Place {
        Place {
            server: self.shown.clone(),
            channel_id: channel_id.to_owned(),
        }
    }

    /// Starts and stops ringing as the calls changed.
    fn ring(&mut self, cx: &mut Context<Self>) {
        let mut rings: Vec<(Ring, bool)> = Vec::new();
        for (key, server) in &self.servers {
            for (channel_id, channel, call) in server.calls.ringing() {
                let recent = (now() - call.start_at).abs() < RING.as_millis() as i64;
                let ring = Ring {
                    place: Place {
                        server: key.clone(),
                        channel_id: channel_id.to_owned(),
                    },
                    call_id: call.id.clone(),
                    caller: call.owner_id.clone(),
                    post_id: call.post_id.clone(),
                };
                rings.push((ring, channel.began_here || recent));
            }
        }
        let over: Vec<String> = self
            .ringing
            .iter()
            .filter(|(ring, _)| !rings.iter().any(|(now, _)| now.call_id == ring.call_id))
            .map(|(ring, _)| ring.call_id.clone())
            .collect();
        for call_id in over {
            self.stop_ringing(&call_id, cx);
        }
        for (ring, starts) in rings {
            if !starts || self.is_in(&ring.place) || !self.rung.insert(ring.call_id.clone()) {
                continue;
            }
            let call_id = ring.call_id.clone();
            let stop = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(RING).await;
                this.update(cx, |this, cx| this.stop_ringing(&call_id, cx))
                    .ok();
            });
            self.ringing.push((ring.clone(), stop));
            cx.emit(CallsEvent::Ring(ring));
        }
    }

    fn stop_ringing(&mut self, call_id: &str, cx: &mut Context<Self>) {
        let before = self.ringing.len();
        self.ringing.retain(|(ring, _)| ring.call_id != call_id);
        if self.ringing.len() != before {
            cx.emit(CallsEvent::RingStopped {
                call_id: call_id.to_owned(),
            });
        }
    }

    /// The user ignores a ringing call, here and on their other devices.
    pub fn ignore(&mut self, ring: &Ring, cx: &mut Context<Self>) {
        self.stop_ringing(&ring.call_id, cx);
        if let Some(sync) = self
            .servers
            .get(&ring.place.server)
            .and_then(|server| server.sync.as_ref())
        {
            sync.send(Request::IgnoreCall {
                channel_id: ring.place.channel_id.clone(),
            });
        }
    }

    /// Joins `place`'s call, leaving the one the user is in. With a
    /// `call_id`, only that call: if it is over by then, no new one starts.
    pub fn join(
        &mut self,
        place: Place,
        name: SharedString,
        call_id: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.is_in(&place) {
            return;
        }
        self.leave(cx);
        let ringing: Vec<String> = self
            .ringing
            .iter()
            .filter(|(ring, _)| ring.place == place)
            .map(|(ring, _)| ring.call_id.clone())
            .collect();
        for call_id in ringing {
            self.stop_ringing(&call_id, cx);
        }
        if crate::preview::enabled() {
            return self.preview_join(place, name, cx);
        }
        let muted = settings::get(cx).call_start_muted;
        let sync = self
            .servers
            .get(&place.server)
            .and_then(|server| server.sync.clone());
        let audio = audio(cx);
        let channel_id = place.channel_id.clone();
        let task = cx.spawn(async move |this, cx| {
            let end = async {
                let (answer, client) = async_channel::bounded(1);
                sync?.send(Command::Calls(CallsCommand::Client(answer)));
                // Closed without an answer while signed out.
                let client = client.recv().await.ok()?;
                let (handle, updates) = matty_calls::start(matty_calls::Options {
                    client,
                    channel_id,
                    call_id,
                    thread_id: String::new(),
                    muted,
                    audio,
                });
                this.update(cx, |this, _| {
                    if let Some(active) = &mut this.active {
                        // Switched while it was starting.
                        if active.call.muted != muted {
                            handle.set_muted(active.call.muted);
                        }
                        active.handle = Some(handle);
                    }
                })
                .ok()?;
                while let Ok(update) = updates.recv().await {
                    match update {
                        matty_calls::Update::Call(call) => {
                            this.update(cx, |this, cx| this.update_call(call, cx))
                                .ok()?;
                        }
                        matty_calls::Update::TalkingMuted => {
                            this.update(cx, |this, cx| this.talking_muted(cx)).ok()?;
                        }
                        matty_calls::Update::Ended(end) => return Some(end),
                    }
                }
                None
            }
            .await
            .unwrap_or(End::Unreachable);
            this.update(cx, |this, cx| this.ended(end, cx)).ok();
        });
        self.begin(place, name, muted, task, cx);
    }

    fn begin(
        &mut self,
        place: Place,
        name: SharedString,
        muted: bool,
        task: Task<()>,
        cx: &mut Context<Self>,
    ) {
        let call = Call {
            channel_id: place.channel_id.clone(),
            muted,
            ..Call::default()
        };
        let keys = cx.observe_keystrokes(|this, event, _, _| {
            // Not a shortcut, such as the one that mutes.
            let types = event.keystroke.key_char.is_some();
            if let Some(active) = this.active.as_mut().filter(|_| types) {
                active.typed = Some(Instant::now());
            }
        });
        self.active = Some(Active {
            place,
            name,
            call,
            handle: None,
            clock: cx.new(|_| Clock::default()),
            handoff: None,
            told_muted: false,
            typed: None,
            _keys: keys,
            _task: task,
        });
        self.changed(cx);
    }

    fn update_call(&mut self, call: Call, cx: &mut Context<Self>) {
        let Some(active) = &mut self.active else {
            return;
        };
        let people = |call: &Call| -> Vec<(String, String)> {
            let people = call.participants.iter();
            people
                .map(|person| (person.session_id.clone(), person.user_id.clone()))
                .collect()
        };
        let same_people = people(&active.call) == people(&call);
        if active.call.microphone != call.microphone && call.microphone != Microphone::Ready {
            cx.emit(CallsEvent::Microphone(call.microphone));
        }
        let (phase, started_at) = (call.phase, call.started_at);
        active.clock.update(cx, |clock, cx| {
            // Counts from what this computer's clock says, which the
            // server's may not agree with, but never below zero.
            clock.run((phase == Phase::Connected).then_some(started_at), cx)
        });
        active.call = call;
        if same_people {
            cx.notify();
        } else {
            self.changed(cx);
            self.hand_off(cx);
        }
    }

    /// Opens the call in the browser, for what Matty does not do: seeing a
    /// shared screen, or sharing one.
    pub fn open_in_browser(&mut self, cx: &mut Context<Self>) {
        let known = self.own_sessions();
        let Some(active) = &mut self.active else {
            return;
        };
        let timeout = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HANDOFF).await;
            this.update(cx, |this, _| {
                if let Some(active) = &mut this.active {
                    active.handoff = None;
                }
            })
            .ok();
        });
        active.handoff = Some(Handoff {
            known: known.into_iter().map(|(session, _)| session).collect(),
            _timeout: timeout,
        });
        let place = active.place.clone();
        cx.emit(CallsEvent::OpenInBrowser(place));
    }

    /// The user's connections to the call, and whether each is this one.
    fn own_sessions(&self) -> Vec<(String, bool)> {
        let Some(active) = &self.active else {
            return Vec::new();
        };
        let me = self.me(active);
        let people = active.call.participants.iter();
        people
            .filter(|person| person.here || Some(person.user_id.as_str()) == me)
            .map(|person| (person.session_id.clone(), person.here))
            .collect()
    }

    fn me(&self, active: &Active) -> Option<&str> {
        let server = self.servers.get(&active.place.server)?;
        Some(server.calls.me.as_str()).filter(|me| !me.is_empty())
    }

    /// Leaves once the browser the user opened is in the call: both would
    /// play everyone twice, and hear each other.
    fn hand_off(&mut self, cx: &mut Context<Self>) {
        let own = self.own_sessions();
        let Some(handoff) = self.active.as_mut().and_then(|a| a.handoff.as_mut()) else {
            return;
        };
        let mut joined = false;
        for (session, here) in own {
            // This one has a new id after a long time offline.
            if here {
                handoff.known.insert(session);
            } else {
                joined |= !handoff.known.contains(&session);
            }
        }
        if joined {
            self.leave(cx);
            cx.emit(CallsEvent::Continued);
        }
    }

    /// The user talks, and nobody hears it: they are told, unless they turned
    /// that off.
    pub(crate) fn talking_muted(&mut self, cx: &mut Context<Self>) {
        let wanted = settings::get(cx).call_muted_notice;
        // A keyboard beside the microphone sounds as loud as a voice, and
        // for as long.
        let types = |active: &Active| active.typed.is_some_and(|at| at.elapsed() < TYPING);
        let told = |active: &&mut Active| {
            let heard_by = active.call.participants.iter().any(|person| !person.here);
            wanted && active.call.muted && heard_by && !types(active)
        };
        if let Some(active) = self.active.as_mut().filter(told) {
            active.told_muted = true;
            cx.emit(CallsEvent::TalkingMuted(true));
        }
    }

    /// Unmuted, or out of the call.
    fn forget_talking_muted(&mut self, cx: &mut Context<Self>) {
        let told = self.active.as_mut().map(|active| &mut active.told_muted);
        if told.is_some_and(std::mem::take) {
            cx.emit(CallsEvent::TalkingMuted(false));
        }
    }

    fn ended(&mut self, end: End, cx: &mut Context<Self>) {
        self.forget_talking_muted(cx);
        if let Some(active) = self.active.take() {
            cx.emit(CallsEvent::Ended {
                place: active.place,
                name: active.name,
                end,
            });
            self.changed(cx);
        }
    }

    /// Leaves the call, off the screen at once.
    pub fn leave(&mut self, cx: &mut Context<Self>) {
        self.forget_talking_muted(cx);
        let Some(active) = self.active.take() else {
            return;
        };
        if let Some(handle) = active.handle {
            // Its thread says goodbye to the server and ends by itself.
            handle.leave();
        }
        self.changed(cx);
    }

    /// Mutes or unmutes the user, on screen at once.
    pub fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        let Some(active) = &mut self.active else {
            return;
        };
        if active.call.muted && active.call.microphone == Microphone::Missing {
            let microphone = active.call.microphone;
            cx.emit(CallsEvent::Microphone(microphone));
            return;
        }
        active.call.muted = !active.call.muted;
        let muted = active.call.muted;
        for person in &mut active.call.participants {
            if person.here {
                person.muted = muted;
                person.talking &= !muted;
            }
        }
        if let Some(handle) = &active.handle {
            handle.set_muted(muted);
        }
        if !muted {
            self.forget_talking_muted(cx);
        }
        cx.notify();
    }

    /// Unmutes the user, if they still are muted.
    pub fn unmute(&mut self, cx: &mut Context<Self>) {
        if self.active.as_ref().is_some_and(|a| a.call.muted) {
            self.toggle_mute(cx);
        }
    }

    /// Settings chose other devices: the call moves to them.
    pub fn use_devices(&mut self, cx: &mut Context<Self>) {
        let audio = audio(cx);
        if let Some(handle) = self.active.as_ref().and_then(|a| a.handle.as_ref()) {
            handle.set_audio(audio);
        }
    }

    /// Whether a channel of the shown server offers a call: `None` when it
    /// does not, else whether one is going on.
    fn offer(&self, channel: &Channel) -> Option<bool> {
        let place = self.here(channel.id);
        if self.is_in(&place) {
            return None;
        }
        if self.call_in(channel.id).is_some() {
            return Some(true);
        }
        let server = self.servers.get(&self.shown)?;
        // Starting one would end the call the user is in, by one click.
        (self.active.is_none()
            && server
                .calls
                .can_start(channel.id, channel.kind, server.admin))
        .then_some(false)
    }

    /// Starts or joins the call in a channel of the shown server, as its
    /// header's button does; nothing where the button does not show.
    pub fn start_or_join(&mut self, channel: &Channel, cx: &mut Context<Self>) {
        if self.offer(channel).is_none() {
            return;
        }
        let call_id = self.call_in(channel.id).map(|call| call.id.clone());
        let place = self.here(channel.id);
        self.join(place, channel.name.clone(), call_id, cx);
    }
}

/// The call's length, which ticks on its own so the rest is not drawn again
/// every second.
#[derive(Default)]
struct Clock {
    started_at: Option<i64>,
    tick: Option<Task<()>>,
}

impl Clock {
    fn run(&mut self, started_at: Option<i64>, cx: &mut Context<Self>) {
        if self.started_at == started_at {
            return;
        }
        self.started_at = started_at;
        self.tick = started_at.map(|_| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }
            })
        });
        cx.notify();
    }
}

impl Render for Clock {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().children(
            self.started_at
                .filter(|at| *at > 0)
                .map(|at| length(now() - at)),
        )
    }
}

/// `4:07` or `1:04:07`.
fn length(ms: i64) -> SharedString {
    let seconds = (ms / 1000).max(0);
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}").into()
    } else {
        format!("{minutes}:{seconds:02}").into()
    }
}

/// What the bar is drawn on, whose colors its controls take: the sidebar may
/// be dark beside a light page.
#[derive(Clone, Copy, PartialEq, Eq)]
enum On {
    Sidebar,
    Page,
}

impl On {
    fn variant(self) -> ButtonVariant {
        match self {
            Self::Sidebar => ButtonVariant::Sidebar,
            Self::Page => ButtonVariant::Ghost,
        }
    }

    fn text(self, theme: &UiTheme) -> Rgba {
        match self {
            Self::Sidebar => theme.colors.sidebar_foreground,
            Self::Page => theme.colors.foreground,
        }
    }

    fn quiet(self, theme: &UiTheme) -> Rgba {
        match self {
            Self::Sidebar => theme.colors.sidebar_muted_foreground(),
            Self::Page => theme.colors.muted_foreground,
        }
    }
}

/// How many names of people talking at once show in the bar and in the
/// header; the rest are counted.
const TALKING: usize = 2;
const TALKING_IN_HEADER: usize = 1;

/// What the call says of itself in a line.
#[derive(Debug, PartialEq)]
enum Status {
    Text(SharedString),
    /// Who talks, and how many more do.
    Talking(Vec<SharedString>, usize),
}

fn status(calls: &Calls, active: &Active, most: usize) -> Status {
    match active.call.phase {
        Phase::Connecting => return Status::Text(t!("calls-connecting")),
        Phase::Reconnecting => return Status::Text(t!("calls-reconnecting")),
        Phase::Connected => {}
    }
    let others = active.call.participants.iter().filter(|p| !p.here);
    let mut talking: Vec<&str> = others
        .filter(|person| person.talking)
        .map(|person| person.user_id.as_str())
        .collect();
    // On two devices they are still one voice.
    let mut seen = HashSet::new();
    talking.retain(|person| seen.insert(*person));
    if !talking.is_empty() {
        let names = talking.iter().take(most).map(|person| {
            calls
                .name(&active.place.server, person)
                .unwrap_or_else(|| t!("calls-someone"))
        });
        let more = talking.len().saturating_sub(most);
        return Status::Talking(names.collect(), more);
    }
    Status::Text(match active.call.microphone {
        Microphone::Missing => t!("calls-no-microphone"),
        Microphone::Blocked if !active.call.muted => t!("calls-no-sound"),
        _ if active.call.participants.len() < 2 => t!("calls-alone"),
        _ => t!("calls-people", count = active.call.participants.len()),
    })
}

/// The status, as high whatever it says: people start and stop talking all
/// the time. Long names share the width.
fn status_line(status: Status, on: On, theme: &UiTheme) -> gpui_kit::Div {
    let quiet = on.quiet(theme);
    let line = div()
        .w_full()
        .min_w_0()
        .h(scaled(theme, style::META.line))
        .flex()
        .items_center()
        .gap(theme.space(1.))
        .type_style(style::META, theme)
        .text_color(quiet);
    let (names, more) = match status {
        Status::Text(text) => return line.child(div().min_w_0().truncate().child(text)),
        Status::Talking(names, more) => (names, more),
    };
    let last = names.len().saturating_sub(1);
    // As wide as a space, less what a name's box is rounded up by.
    let names = names.into_iter().enumerate().map(|(index, name)| {
        // The comma goes with a name that is cut off.
        let shown = if index < last {
            t!("calls-talking-and-more", name = name.to_string())
        } else {
            name.clone()
        };
        div()
            .debug_selector(move || format!("calls.talking: {name}"))
            .min_w_0()
            .truncate()
            .child(shown)
    });
    line.text_color(on.text(theme))
        .child(div().min_w_0().flex().gap(theme.space(0.5)).children(names))
        .when(more > 0, |line| {
            line.child(div().flex_shrink_0().child(t!("calls-more", count = more)))
        })
}

/// Who shares their screen.
#[derive(Clone, Debug, PartialEq)]
enum Sharing {
    /// The user, from another of their devices.
    Own,
    /// Someone else: their name, unless it is not to be shown.
    Other(Option<SharedString>),
}

impl Sharing {
    /// The whole of it, for a screen reader.
    fn said(&self) -> SharedString {
        match self {
            Self::Own => t!("calls-sharing-you"),
            Self::Other(_) => t!("calls-sharing", name = self.name().to_string()),
        }
    }

    fn name(&self) -> SharedString {
        match self {
            Self::Own => t!("calls-sharing-own-name"),
            Self::Other(name) => name.clone().unwrap_or_else(|| t!("calls-someone")),
        }
    }

    /// What opening the browser is for.
    fn view(&self) -> Option<SharedString> {
        match self {
            Self::Own => None,
            Self::Other(Some(name)) => Some(t!("calls-view-screen", name = name.to_string())),
            Self::Other(None) => Some(t!("calls-view-screen-someone")),
        }
    }
}

/// Who shares. Screen sharing mode keeps the name off the user's own shared
/// screen, as it does for a ring.
fn sharing(calls: &Calls, active: &Active, cx: &App) -> Option<Sharing> {
    let person = active.call.participants.iter().find(|p| p.sharing)?;
    if person.here || Some(person.user_id.as_str()) == calls.me(active) {
        return Some(Sharing::Own);
    }
    let name = calls.name(&active.place.server, &person.user_id);
    Some(Sharing::Other(
        name.filter(|_| !crate::user_notes::sharing(cx)),
    ))
}

/// The colors of a shared screen: a little of the theme's information color
/// on what it is drawn on, and what reads on that.
struct ShareColors {
    fill: Rgba,
    text: Rgba,
    quiet: Rgba,
    strong: Rgba,
}

fn share_colors(on: On, theme: &UiTheme) -> ShareColors {
    let surface = match on {
        On::Sidebar => theme.colors.sidebar,
        On::Page => theme.colors.background,
    };
    let fill = theme.opaque(surface).blend(theme.colors.info.opacity(0.12));
    let text = fill.blend(on.text(theme));
    // Toward the text until it reads.
    let reads = |color: Rgba| {
        let mut color = fill.blend(color);
        for _ in 0..10 {
            if contrast_ratio(color, fill) >= 4.5 {
                break;
            }
            color = color.blend(text.opacity(0.2));
        }
        color
    };
    ShareColors {
        quiet: reads(on.quiet(theme)),
        strong: reads(theme.colors.info),
        fill,
        text,
    }
}

/// The way to the web app, which shows and shares screens. While someone
/// shares, it stands out and says whose screen it opens.
fn browser_button(
    id: &'static str,
    sharing: Option<&Sharing>,
    on: On,
    theme: &UiTheme,
) -> AnyElement {
    let view = sharing.and_then(Sharing::view);
    let colors = view.is_some().then(|| share_colors(on, theme));
    let tip = view.unwrap_or_else(|| t!("calls-open-in-browser-to-share"));
    let color = colors
        .as_ref()
        .map_or_else(|| on.quiet(theme), |colors| colors.strong);
    style::tipped(
        SharedString::from(format!("{id}.tip")),
        tip.clone(),
        Button::new(id)
            .variant(on.variant())
            .size(ButtonSize::IconSm)
            .when_some(colors, |button, colors| button.bg(colors.fill))
            .aria_label(tip)
            .on_click(|_, _, cx| with(cx, |calls, cx| calls.open_in_browser(cx)))
            .child(
                lucide(LucideIcon::ScreenShare)
                    .size(scaled(theme, metrics::ICON))
                    .text_color(color),
            ),
    )
    .into_any_element()
}

/// One line of a button that is `height` tall: `kept`, and `extra` beside it
/// where there is room; where there is none it wraps out of sight.
fn one_line(
    height: gpui_kit::Pixels,
    kept: impl IntoElement,
    extra: impl IntoElement,
) -> gpui_kit::Div {
    let part = || div().h(height).flex().items_center();
    div()
        .min_w_0()
        .h(height)
        .overflow_hidden()
        .flex()
        .flex_wrap()
        .justify_center()
        .child(part().child(kept))
        .child(part().child(extra))
}

/// Who shares their screen and the way to it, as a strip above the controls.
/// The name gives way first where it is narrow, then the button's icon.
fn sharing_strip(sharing: &Sharing, theme: &UiTheme) -> AnyElement {
    let colors = share_colors(On::Sidebar, theme);
    let said = sharing.said();
    let name = sharing.name();
    let (detail, room) = match sharing {
        Sharing::Own => (t!("calls-sharing-own-detail"), 132.),
        Sharing::Other(_) => (t!("calls-sharing-detail"), 116.),
    };
    let line = scaled(theme, style::META.line);
    let copy = div()
        .id("calls.bar.sharing.copy")
        .flex_grow(1.)
        .flex_shrink(1.)
        .flex_basis(scaled(theme, room))
        .min_w_0()
        .type_style(style::META, theme)
        .child(
            div()
                .debug_selector(|| "calls.sharing.name".into())
                .truncate()
                .font_weight(gpui_kit::FontWeight::MEDIUM)
                .text_color(colors.text)
                .child(name.clone()),
        )
        .child(
            div()
                .debug_selector(|| "calls.sharing.detail".into())
                .truncate()
                .text_color(colors.quiet)
                .child(detail),
        )
        .anchored_tooltip(move |_, cx| text_tooltip(name.clone(), cx));
    let view = sharing.view().map(|tip| {
        let button = Button::new("calls.bar.view")
            .variant(ButtonVariant::Sidebar)
            .size(ButtonSize::Xs)
            .aria_label(tip.clone())
            .w(scaled(theme, 62.))
            .min_w(scaled(theme, 42.))
            .flex_shrink(1.)
            .px(theme.space(1.5))
            .border_color(colors.strong.opacity(0.5))
            .text_color(colors.text)
            .on_click(|_, _, cx| with(cx, |calls, cx| calls.open_in_browser(cx)))
            .child(one_line(
                line,
                div()
                    .debug_selector(|| "calls.view.word".into())
                    .child(t!("calls-view")),
                lucide(LucideIcon::ExternalLink)
                    .size(scaled(theme, 12.))
                    .ml(theme.space(1.))
                    .text_color(colors.strong),
            ));
        // The first to give way, long before the text beside it does.
        style::tipped("calls.bar.view.tip", tip, button)
            .flex_shrink(1000.)
            .min_w(scaled(theme, 42.))
    });
    div()
        .id("calls.bar.sharing")
        .debug_selector({
            let said = said.clone();
            move || format!("calls.sharing: {said}")
        })
        .role(gpui_kit::Role::Status)
        .aria_label(said)
        .w_full()
        .flex()
        .items_center()
        .gap(theme.space(1.))
        .px(theme.space(1.5))
        .py(theme.space(1.))
        .rounded(theme.radius.md)
        .bg(colors.fill)
        .child(
            lucide(LucideIcon::ScreenShare)
                .flex_shrink_0()
                .size(scaled(theme, metrics::ICON_SMALL))
                .text_color(colors.strong),
        )
        .child(copy)
        .children(view)
        .into_any_element()
}

/// The fill of the muted button and the color of what is on it: the theme's
/// warning color, moved away from its text until that reads at 4.5:1 also
/// under the pointer, where a filled button moves toward it.
fn muted_colors(theme: &UiTheme) -> (Rgba, Rgba) {
    let (mut fill, _, text) = tint_colors(theme.colors.warning, theme);
    let away = if text == theme.colors.foreground {
        theme.colors.background
    } else {
        theme.colors.foreground
    };
    for _ in 0..10 {
        let (_, hover, now) = tint_colors(fill, theme);
        if now == text && contrast_ratio(hover, text) >= 4.5 {
            break;
        }
        fill = fill.blend(away.opacity(0.1));
    }
    (fill, text)
}

/// The microphone's button. Muted it is filled, in the theme's warning color
/// with the text that reads on it, so it is neither missed nor taken for the
/// red Leave. Its word goes where there is no room for it.
fn mute_button(id: &'static str, call: &Call, word: bool, on: On, theme: &UiTheme) -> AnyElement {
    let label = if call.muted {
        t!("calls-unmute")
    } else {
        t!("calls-mute")
    };
    let broken = call.microphone != Microphone::Ready;
    let color = if call.muted {
        muted_colors(theme).1
    } else if broken {
        theme.colors.destructive
    } else {
        on.text(theme)
    };
    let line = scaled(theme, 20.);
    let icon = lucide(if call.muted {
        LucideIcon::MicOff
    } else {
        LucideIcon::Mic
    })
    .size(scaled(theme, metrics::ICON))
    .text_color(color);
    let shown = if call.muted {
        t!("calls-muted")
    } else {
        t!("calls-mute")
    };
    let button = Button::new(id)
        .variant(on.variant())
        .size(ButtonSize::Sm)
        .when(call.muted, |button| button.tint(muted_colors(theme).0))
        .aria_label(label.clone())
        .px(theme.space(1.5))
        .min_w(scaled(theme, 28.))
        .on_click(|_, _, cx| with(cx, |calls, cx| calls.toggle_mute(cx)));
    let button = if word {
        button
            // Steady as it switches.
            .w(scaled(theme, 80.))
            .flex_shrink(1.)
            .child(
                one_line(
                    line,
                    icon,
                    div()
                        .debug_selector(|| "calls.mute.word".into())
                        .pl(theme.space(1.5))
                        .child(shown),
                )
                .debug_selector(|| "calls.mute.face".into()),
            )
    } else {
        button.child(icon)
    };
    style::tipped(
        SharedString::from(format!("{id}.tip")),
        actions::tooltip_text(&label, "Mute in a call"), // i18n-ignore: a keymap row
        button,
    )
    .when(word, |tipped| tipped.flex_shrink(1.).min_w_0())
    .into_any_element()
}

fn leave_button(id: &'static str, on: On, theme: &UiTheme) -> AnyElement {
    style::tipped(
        SharedString::from(format!("{id}.tip")),
        t!("calls-leave"),
        Button::new(id)
            .variant(on.variant())
            .size(ButtonSize::IconSm)
            .aria_label(t!("calls-leave"))
            .on_click(|_, _, cx| with(cx, |calls, cx| calls.leave(cx)))
            .child(
                lucide(LucideIcon::PhoneOff)
                    .size(scaled(theme, metrics::ICON))
                    .text_color(theme.colors.destructive),
            ),
    )
    .into_any_element()
}

/// The name of the call's channel, which goes there.
fn place_button(id: &'static str, active: &Active, on: On, theme: &UiTheme) -> Button {
    let place = active.place.clone();
    Button::new(id)
        .variant(on.variant())
        .size(ButtonSize::Sm)
        .aria_label(t!("calls-show", name = active.name.to_string()))
        .min_w_0()
        .px(theme.space(1.))
        .on_click(move |_, _, cx| {
            let place = place.clone();
            with(cx, |_, cx| cx.emit(CallsEvent::Show(place)));
        })
}

/// The call, above the account in the sidebar: where and how long, who
/// talks, who shares a screen, and the controls, each on a row of its own.
fn bar_rows(cx: &App) -> Option<AnyElement> {
    let calls = entity(cx)?;
    let calls = calls.read(cx);
    let active = calls.active.as_ref()?;
    let theme = UiTheme::read(cx).clone();
    let on = On::Sidebar;
    let sharing = sharing(calls, active, cx);
    let connected = active.call.phase == Phase::Connected;
    let status = status(calls, active, TALKING);
    let place = place_button("calls.bar.place", active, on, &theme)
        .w_full()
        .h_auto()
        .py(theme.space(0.5))
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(theme.space(2.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .type_style(style::UI_STRONG, &theme)
                                .text_color(on.text(&theme))
                                .child(active.name.clone()),
                        )
                        .when(connected, |line| {
                            line.child(
                                div()
                                    .flex_shrink_0()
                                    .type_style(style::META, &theme)
                                    .text_color(on.quiet(&theme))
                                    .child(active.clock.clone()),
                            )
                        }),
                )
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(theme.space(1.))
                        .when(matches!(status, Status::Talking(..)), |line| {
                            line.child(
                                lucide(LucideIcon::Volume2)
                                    .flex_shrink_0()
                                    .size(scaled(&theme, 12.))
                                    .text_color(on.quiet(&theme)),
                            )
                        })
                        .child(status_line(status, on, &theme)),
                ),
        );
    let controls = div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(theme.space(1.))
        .child(mute_button(
            "calls.bar.mute",
            &active.call,
            true,
            on,
            &theme,
        ))
        .child(people_button("calls.bar.people", on, cx))
        .child(browser_button("calls.bar.browser", None, on, &theme))
        .child(leave_button("calls.bar.leave", on, &theme));
    Some(
        div()
            .id("calls.bar")
            .debug_selector(|| "calls.bar".into())
            .role(gpui_kit::Role::Group)
            .aria_label(t!("calls-bar", name = active.name.to_string()))
            .w_full()
            .flex()
            .flex_col()
            .gap(theme.space(1.))
            .px(theme.space(2.))
            .py(theme.space(1.5))
            .border_t_1()
            .border_color(theme.colors.sidebar_border)
            .child(place)
            // Over the controls, which stay under the pointer: the bar
            // grows upward.
            .children(sharing.map(|sharing| sharing_strip(&sharing, &theme)))
            .child(controls)
            .into_any_element(),
    )
}

/// The user is in a call.
pub fn in_call(cx: &App) -> bool {
    entity(cx).is_some_and(|calls| calls.read(cx).active.is_some())
}

/// The call above the account in the sidebar, or as a pill in the header of
/// the first pane while the sidebar is hidden.
///
/// Someone starts or stops talking all the time and the clock ticks every
/// second, and a view that is drawn again draws again every view it is in:
/// the whole sidebar, or the channel. So the pane only keeps a [`Room`] free,
/// and the window draws the bar over it.
struct Bar {
    pill: bool,
    /// The pill's header is narrow: only the length and the buttons fit.
    compact: bool,
    room: Entity<Room>,
}

impl Bar {
    fn new(calls: &Entity<Calls>, pill: bool, cx: &mut Context<Self>) -> Self {
        let room = cx.new(|_| Room {
            pill,
            size: Size::default(),
            at: Rc::default(),
        });
        let mut was_in = false;
        cx.observe(calls, move |this: &mut Self, calls, cx| {
            let is_in = calls.read(cx).active.is_some();
            if std::mem::replace(&mut was_in, is_in) != is_in {
                this.room.update(cx, |_, cx| cx.notify());
            }
            cx.notify();
        })
        .detach();
        Self {
            pill,
            compact: false,
            room,
        }
    }
}

impl Render for Bar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().children(match self.pill {
            true => pill_row(self.compact, cx),
            false => bar_rows(cx),
        })
    }
}

/// The room a pane keeps for a [`Bar`], as large as that last was.
struct Room {
    pill: bool,
    size: Size<Pixels>,
    /// Where it was drawn.
    at: Rc<Cell<Bounds<Pixels>>>,
}

impl Render for Room {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let at = self.at.clone();
        div().when(in_call(cx), |room| {
            room.h(self.size.height)
                .map(|room| match self.pill {
                    true => room.w(self.size.width),
                    false => room.w_full(),
                })
                .on_prepaint(move |bounds, _, _| at.set(bounds))
        })
    }
}

/// The sidebar's room for the call.
pub fn bar_room(cx: &App) -> Option<AnyElement> {
    let bar = &cx.try_global::<GlobalCalls>()?.bar;
    Some(bar.read(cx).room.clone().into_any_element())
}

/// The header's room for the call.
pub fn pill_room(cx: &App) -> Option<AnyElement> {
    let pill = &cx.try_global::<GlobalCalls>()?.pill;
    Some(pill.read(cx).room.clone().into_any_element())
}

/// The call, over the room the sidebar kept for it. It goes after the
/// sidebar, in the same place.
pub fn bar(cx: &App) -> Option<AnyElement> {
    let bar = cx.try_global::<GlobalCalls>()?.bar.clone();
    in_call(cx).then(|| over(bar))
}

/// The call, over the room the first pane's header kept for it.
pub fn pill(compact: bool, cx: &mut App) -> Option<AnyElement> {
    let pill = cx.try_global::<GlobalCalls>()?.pill.clone();
    if !in_call(cx) {
        return None;
    }
    // The window, which draws it next, asks.
    pill.update(cx, |pill, _| pill.compact = compact);
    Some(over(pill))
}

/// Draws `bar` over its room, and gives the room its size when that changed.
fn over(bar: Entity<Bar>) -> AnyElement {
    gpui_kit::canvas(
        move |_, window, cx| {
            let room = bar.read(cx).room.clone();
            let (at, was) = room.read_with(cx, |room, _| (room.at.get(), room.size));
            let width = match bar.read(cx).pill {
                true => AvailableSpace::MaxContent,
                false => AvailableSpace::Definite(at.size.width),
            };
            let mut bar = bar.into_any_element();
            let size = bar.layout_as_root(size(width, AvailableSpace::MinContent), window, cx);
            if size != was {
                window.defer(cx, move |_, cx| {
                    room.update(cx, |room, cx| {
                        room.size = size;
                        cx.notify();
                    });
                });
            }
            bar.prepaint_at(at.origin, window, cx);
            bar
        },
        |_, mut bar, window, cx| bar.paint(window, cx),
    )
    .absolute()
    .size_0()
    .into_any_element()
}

fn pill_row(compact: bool, cx: &App) -> Option<AnyElement> {
    let calls = entity(cx)?;
    let calls = calls.read(cx);
    let active = calls.active.as_ref()?;
    let theme = UiTheme::read(cx).clone();
    let on = On::Page;
    let connected = active.call.phase == Phase::Connected;
    // Who talks, else where: one place of one width, so nothing moves.
    let line = match status(calls, active, TALKING_IN_HEADER) {
        Status::Text(text) if connected => {
            let quiet = active.call.microphone == Microphone::Ready;
            Status::Text(if quiet { active.name.clone() } else { text })
        }
        status => status,
    };
    Some(
        div()
            .id("calls.pill")
            .debug_selector(|| "calls.pill".into())
            .role(gpui_kit::Role::Group)
            .aria_label(t!("calls-bar", name = active.name.to_string()))
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(theme.space(0.5))
            .px(theme.space(1.))
            .child(
                place_button("calls.pill.place", active, on, &theme)
                    .type_style(style::META, &theme)
                    .child(
                        lucide(if matches!(line, Status::Talking(..)) {
                            LucideIcon::Volume2
                        } else {
                            LucideIcon::PhoneCall
                        })
                        .size(scaled(&theme, metrics::ICON_SMALL))
                        .text_color(on.quiet(&theme)),
                    )
                    .when(!compact, |place| {
                        place.child(status_line(line, on, &theme).w(scaled(&theme, 136.)))
                    })
                    .when(connected, |place| place.child(active.clock.clone())),
            )
            .child(mute_button(
                "calls.pill.mute",
                &active.call,
                !compact,
                on,
                &theme,
            ))
            .child(browser_button(
                "calls.pill.browser",
                sharing(calls, active, cx).as_ref(),
                on,
                &theme,
            ))
            .child(leave_button("calls.pill.leave", on, &theme))
            .into_any_element(),
    )
}

/// Whose people a list shows.
#[derive(Clone)]
enum Whose {
    /// The user's call.
    Active,
    /// The call in a channel of the shown server.
    Channel(SharedString),
}

/// Everyone in a call, its server and its host.
fn people_of(calls: &Calls, whose: &Whose) -> Option<(Vec<Participant>, String, String)> {
    let active = calls.active.as_ref().filter(|active| match whose {
        Whose::Active => true,
        // Its own connection hears first of who comes and goes.
        Whose::Channel(id) => {
            active.place == calls.here(id) && !active.call.participants.is_empty()
        }
    });
    if let Some(active) = active {
        let call = &active.call;
        let server = active.place.server.clone();
        return Some((call.participants.clone(), server, call.host_id.clone()));
    }
    let Whose::Channel(id) = whose else {
        return None;
    };
    let call = calls.call_in(id)?;
    let people = call.sessions.iter().map(|session| Participant {
        session_id: session.session_id.clone(),
        user_id: session.user_id.clone(),
        muted: !session.unmuted,
        raised_hand: session.raised_hand,
        ..Participant::default()
    });
    Some((people.collect(), calls.shown.clone(), call.host_id.clone()))
}

/// How many are in the call, opening the list of them.
fn people_button(id: &'static str, on: On, cx: &App) -> AnyElement {
    let count = entity(cx)
        .and_then(|calls| {
            let calls = calls.read(cx);
            Some(calls.active.as_ref()?.call.participants.len())
        })
        .unwrap_or_default();
    let label = t!("calls-people", count = count);
    let tip = label.clone();
    people_list(id.into(), label, Whose::Active, move |open, cx| {
        let theme = UiTheme::read(cx).clone();
        let button = Button::new(SharedString::from(format!("{id}.button")))
            .variant(on.variant())
            .size(ButtonSize::Sm)
            .aria_label(tip.clone())
            .px(theme.space(1.))
            .gap(theme.space(1.))
            .type_style(style::META, &theme)
            .text_color(on.quiet(&theme))
            .when(open, |button| {
                button.bg(match on {
                    On::Sidebar => theme.colors.sidebar_accent,
                    On::Page => theme.colors.accent,
                })
            })
            .child(
                lucide(LucideIcon::Users)
                    .size(scaled(&theme, metrics::ICON_SMALL))
                    .text_color(on.quiet(&theme)),
            )
            .child(count.to_string());
        style::tipped_when(
            !open,
            SharedString::from(format!("{id}.tip")),
            tip.clone(),
            button,
        )
        .into_any_element()
    })
}

/// A control that opens the list of a call's people.
fn people_list(
    id: SharedString,
    label: SharedString,
    whose: Whose,
    trigger: impl Fn(bool, &App) -> AnyElement + 'static,
) -> AnyElement {
    crate::ui::popover::popover(id.clone())
        .anchor(gpui_kit::Anchor::BottomLeft)
        .offset(px(6.))
        .trigger_with(move |open, _, cx| trigger(open, cx))
        .content(move |_, _, cx| {
            let theme = UiTheme::read(cx).clone();
            let rows = people(&whose, cx);
            crate::ui::popover::popover_popup(
                SharedString::from(format!("{id}.popup")),
                label.clone(),
                cx,
            )
            .w(scaled(&theme, 260.))
            .gap(theme.space(1.))
            .child(crate::ui::popover::popover_title(cx).child(label.clone()))
            .child(
                div()
                    .id("calls.people")
                    .role(gpui_kit::Role::List)
                    .aria_label(label.clone())
                    .max_h(scaled(&theme, 320.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .children(rows),
            )
        })
        .into_any_element()
}

fn people(whose: &Whose, cx: &App) -> Vec<AnyElement> {
    let Some(calls) = entity(cx) else {
        return Vec::new();
    };
    let calls = calls.read(cx);
    let Some((people, server, host)) = people_of(calls, whose) else {
        return Vec::new();
    };
    let shown = server == calls.shown;
    people
        .iter()
        .map(|person| {
            let name = calls
                .name(&server, &person.user_id)
                .unwrap_or_else(|| t!("calls-someone"));
            person_row(person, name, person.user_id == host, shown, cx)
        })
        .collect()
}

/// Faces a call's card shows before it counts the rest.
const FACES: usize = 5;

/// How many slots a stack of `people` faces has: at most [`FACES`] faces,
/// and one more for the count. The stack shows a face where the count would
/// be one.
fn face_slots(people: usize) -> usize {
    if people == FACES + 1 {
        FACES
    } else {
        FACES + 1
    }
}

/// How many names a card is read with at most; its list has everyone.
const NAMES: usize = 10;

/// "Ana, Ben and Cy", or "Ana, Ben and 30 more" when they are many.
fn spoken_names(mut names: Vec<SharedString>, cx: &App) -> SharedString {
    if let Some(rest) = names.len().checked_sub(NAMES).filter(|rest| *rest > 1) {
        names.truncate(NAMES);
        names.push(t!("calls-more-people", count = rest));
    }
    crate::ui::theme::locale::text(cx, crate::ui::theme::UiText::Names(names))
}

/// Who is in a channel's call, on its card: their faces and how many they
/// are. The pointer shows the names; a press lists everyone, which is how
/// the keyboard gets there.
fn card_people(id: SharedString, channel_id: &SharedString, cx: &App) -> Option<AnyElement> {
    let calls = entity(cx)?;
    let calls = calls.read(cx);
    let whose = Whose::Channel(channel_id.clone());
    let (people, server, _) = people_of(calls, &whose)?;
    let people: Vec<(SharedString, SharedString)> = people
        .into_iter()
        .map(|person| {
            let name = calls.name(&server, &person.user_id);
            let name = name.unwrap_or_else(|| t!("calls-someone"));
            (name, person.user_id.into())
        })
        .collect();
    let count = people.len();
    let label = t!("calls-people", count = count);
    let names: Vec<SharedString> = people.iter().map(|(name, _)| name.clone()).collect();
    let names = spoken_names(names, cx);
    let spoken = t!(
        "calls-people-named",
        people = label.to_string(),
        names = names.to_string()
    );
    let shown = label.clone();
    Some(people_list(id.clone(), label, whose, move |open, cx| {
        let theme = UiTheme::read(cx).clone();
        let faces = crate::avatars::group(
            &format!("{id}.faces"),
            people
                .iter()
                .map(|(name, user_id)| (name, user_id.as_ref())),
            cx,
        );
        Button::new(SharedString::from(format!("{id}.button")))
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Sm)
            .aria_label(spoken.clone())
            .h_auto()
            .min_w_0()
            .p_0()
            .pr(theme.space(1.5))
            .rounded_full()
            // The first face starts where the title above does, past the
            // button's border and the ring around the face.
            .ml(-(px(1.) + theme.space(0.5)))
            .gap(theme.space(1.5))
            .type_style(style::META, &theme)
            .text_color(theme.colors.muted_foreground)
            .when(open, |button| button.bg(theme.colors.accent))
            .child(
                faces
                    .max(face_slots(count))
                    .face_tooltips(true)
                    .ring_color(theme.colors.card)
                    .flex_shrink_0(),
            )
            .child(div().min_w_0().truncate().child(shown.clone()))
            .into_any_element()
    }))
}

/// Someone's avatar. Pictures are the shown server's, so others have their
/// initials.
fn face(id: ElementId, shown: bool, user_id: &str, name: &SharedString, cx: &App) -> Avatar {
    let avatar = Avatar::new(id).initials(name.clone());
    if shown {
        crate::avatars::with_picture(avatar, user_id, cx)
    } else {
        avatar
    }
}

/// The face of who calls, for the card that rings.
pub(crate) fn caller_face(ring: &Ring, name: &SharedString, cx: &App) -> impl IntoElement + use<> {
    let shown = entity(cx).is_some_and(|calls| calls.read(cx).shown == ring.place.server);
    let id = ElementId::Name(format!("calls.ring.{}.face", ring.call_id).into());
    div()
        .debug_selector(|| "calls.ring.face".into())
        .child(face(id, shown, &ring.caller, name, cx))
}

fn person_row(
    person: &Participant,
    name: SharedString,
    host: bool,
    shown: bool,
    cx: &App,
) -> AnyElement {
    let theme = UiTheme::read(cx).clone();
    let muted = theme.colors.muted_foreground;
    let talking = crate::style::Palette::read(cx).online;
    let note = match (person.here, host) {
        (true, true) => Some(t!("calls-you-host")),
        (true, false) => Some(t!("calls-you")),
        (false, true) => Some(t!("calls-host")),
        (false, false) => None,
    };
    let state = if person.talking {
        t!("calls-state-talking")
    } else if person.muted {
        t!("calls-state-muted")
    } else {
        t!("calls-state-unmuted")
    };
    let id =
        |part: &str| ElementId::Name(format!("calls.person.{}{part}", person.session_id).into());
    let avatar = face(id(".avatar"), shown, &person.user_id, &name, cx).size(AvatarSize::Sm);
    let mut spoken = vec![name.to_string()];
    spoken.extend(note.iter().map(ToString::to_string));
    spoken.push(state.to_string());
    if person.raised_hand > 0 {
        spoken.push(t!("calls-state-hand").to_string());
    }
    let spoken = SharedString::from(spoken.join(", "));
    div()
        .id(id(""))
        .debug_selector({
            let spoken = spoken.clone();
            move || format!("calls.person: {spoken}")
        })
        .role(gpui_kit::Role::ListItem)
        .aria_label(spoken)
        .flex()
        .items_center()
        .gap(theme.space(2.))
        .px(theme.space(1.))
        .py(theme.space(1.))
        .child(
            div()
                .flex_shrink_0()
                .rounded_full()
                .border_2()
                // Always there, so a voice moves nothing.
                .border_color(if person.talking {
                    talking
                } else {
                    theme.colors.popover
                })
                .child(avatar),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .type_style(style::UI, &theme)
                .text_color(theme.colors.popover_foreground)
                .child(name),
        )
        .children(note.map(|note| {
            div()
                .flex_shrink_0()
                .type_style(style::META, &theme)
                .text_color(muted)
                .child(note)
        }))
        .child(div().flex_1())
        .when(person.raised_hand > 0, |row| {
            row.child(
                lucide(LucideIcon::Hand)
                    .size(scaled(&theme, metrics::ICON_SMALL))
                    .text_color(muted),
            )
        })
        .child(
            lucide(if person.muted {
                LucideIcon::MicOff
            } else {
                LucideIcon::Mic
            })
            .flex_shrink_0()
            .size(scaled(&theme, metrics::ICON_SMALL))
            .text_color(if person.talking { talking } else { muted }),
        )
        .into_any_element()
}

/// A channel header's button: Join while a call goes on in it, else Start
/// where the user can.
pub fn header_button(channel: &Channel, compact: bool, cx: &App) -> Option<AnyElement> {
    let calls = entity(cx)?;
    let calls = calls.read(cx);
    let going_on = calls.offer(channel)?;
    let theme = UiTheme::read(cx).clone();
    let (id, name) = (channel.id.to_owned(), channel.name.clone());
    let kind = channel.kind;
    let click = move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
        let channel = Channel {
            id: &id,
            name: &name,
            kind,
        };
        with(cx, |calls, cx| calls.start_or_join(&channel, cx));
    };
    let label = if going_on {
        let people = calls
            .call_in(channel.id)
            .map_or(0, |call| call.sessions.len());
        t!("calls-join-count", count = people)
    } else {
        t!("calls-start")
    };
    let button = Button::new("channel.call").aria_label(label.clone());
    let button = if going_on {
        button
            .variant(ButtonVariant::Default)
            .size(ButtonSize::Sm)
            .h(scaled(&theme, 28.))
            .child(
                lucide(LucideIcon::Phone)
                    .size(scaled(&theme, metrics::ICON_SMALL))
                    .text_color(theme.colors.primary_foreground),
            )
            .when(!compact, |button| button.child(t!("calls-join")))
    } else {
        button
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::IconSm)
            .child(
                lucide(LucideIcon::Phone)
                    .size(scaled(&theme, metrics::ICON))
                    .text_color(theme.colors.muted_foreground),
            )
    };
    Some(
        style::tipped(
            "channel.call.tip",
            actions::tooltip_text(&label, "Start or join a call"), // i18n-ignore: a keymap row
            button.on_click(click),
        )
        .into_any_element(),
    )
}

/// A call's post, as a card; `None` where calls are not to be had, and the
/// post shows as any plugin's.
pub fn post_card(
    id: ElementId,
    button: ElementId,
    people: SharedString,
    post: &CallPost,
    cx: &App,
) -> Option<AnyElement> {
    let calls = entity(cx)?;
    let calls = calls.read(cx);
    calls.servers.get(&calls.shown)?.calls.config.as_ref()?;
    let theme = UiTheme::read(cx).clone();
    let going_on = calls
        .call_in(&post.channel_id)
        .filter(|call| post.ended_at == 0 && call.post_id == post.post_id.as_ref());
    let place = calls.here(&post.channel_id);
    let inside = going_on.is_some() && calls.is_in(&place);
    let (icon, title, detail) = match going_on {
        Some(_) => (
            LucideIcon::PhoneCall,
            t!("calls-post-going-on"),
            SharedString::default(),
        ),
        None if post.ended_at > post.started_at => (
            LucideIcon::Phone,
            t!("calls-post-ended"),
            t!(
                "calls-post-lasted",
                length = length(post.ended_at - post.started_at).to_string()
            ),
        ),
        // The server edits the post a moment after the last one leaves.
        None => (
            LucideIcon::Phone,
            t!("calls-post-ended"),
            SharedString::default(),
        ),
    };
    let people = going_on.and_then(|_| card_people(people, &post.channel_id, cx));
    let action = going_on.map(|call| {
        let call_id = call.id.clone();
        let button = Button::new(button).size(ButtonSize::Sm);
        if inside {
            button
                .variant(ButtonVariant::Outline)
                .label(t!("calls-leave"))
                .on_click(|_, _, cx| with(cx, |calls, cx| calls.leave(cx)))
        } else {
            let name = calls.place_name(&place).unwrap_or_else(|| t!("calls-call"));
            button
                .variant(ButtonVariant::Default)
                .label(t!("calls-join"))
                .on_click(move |_, _, cx| {
                    let (place, name) = (place.clone(), name.clone());
                    let call_id = Some(call_id.clone());
                    with(cx, |calls, cx| calls.join(place, name, call_id, cx));
                })
        }
    });
    Some(
        crate::ui::embed::MessageEmbed::new(id)
            .density(crate::channel::message_density(cx))
            .mt(theme.space(1.))
            .body(
                div()
                    // As tall with a button as without, so a call that ends
                    // moves no message.
                    .min_h(scaled(&theme, 48.))
                    .flex()
                    .items_center()
                    .gap(theme.space(3.))
                    .child(
                        lucide(icon)
                            .flex_shrink_0()
                            .size(scaled(&theme, metrics::ICON))
                            .text_color(theme.colors.muted_foreground),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .debug_selector(|| "calls.card.title".into())
                                    .truncate()
                                    .type_style(style::UI_STRONG, &theme)
                                    .child(title),
                            )
                            .child(match people {
                                Some(people) => div().flex().child(people),
                                None => div()
                                    .truncate()
                                    .type_style(style::META, &theme)
                                    .text_color(theme.colors.muted_foreground)
                                    .child(detail),
                            }),
                    )
                    .children(action),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const HOME: &str = "home";

    fn setup(cx: &mut gpui_kit::TestAppContext) -> Entity<Calls> {
        cx.update(|cx| {
            crate::test_support::init(cx);
            install(cx)
        })
    }

    fn calls(owner: &str, sessions: &[&str], started_ago: i64) -> Arc<ServerCalls> {
        let sessions = sessions.iter().map(|user| matty_api::models::CallSession {
            session_id: format!("s-{user}"),
            user_id: (*user).into(),
            ..Default::default()
        });
        let call = CallState {
            id: "call".into(),
            start_at: now() - started_ago,
            owner_id: owner.into(),
            sessions: sessions.collect(),
            ..CallState::default()
        };
        let channel = matty_sync::ChannelCall {
            call: Some(Arc::new(call)),
            direct: true,
            ..Default::default()
        };
        Arc::new(ServerCalls {
            me: "me".into(),
            config: Some(matty_api::models::CallsConfig {
                enable_ringing: true,
                default_enabled: true,
                ..Default::default()
            }),
            channels: [("dm".to_owned(), channel)].into(),
        })
    }

    fn add(calls: &Entity<Calls>, server: &str, cx: &mut gpui_kit::TestAppContext) {
        calls.update(cx, |calls, _| {
            calls.servers.insert(
                server.into(),
                Server {
                    sync: None,
                    calls: Arc::default(),
                    admin: false,
                    names: HashMap::new(),
                    asked: HashSet::new(),
                    places: HashMap::new(),
                },
            );
        });
    }

    fn heard(
        entity: &Entity<Calls>,
        cx: &mut gpui_kit::TestAppContext,
    ) -> std::rc::Rc<std::cell::RefCell<Vec<CallsEvent>>> {
        let events = std::rc::Rc::<std::cell::RefCell<Vec<CallsEvent>>>::default();
        let log = events.clone();
        cx.update(|cx| {
            cx.subscribe(entity, move |_, event: &CallsEvent, _| {
                log.borrow_mut().push(event.clone())
            })
            .detach();
        });
        events
    }

    #[gpui_kit::test]
    fn a_new_call_rings_once_until_answered_elsewhere(cx: &mut gpui_kit::TestAppContext) {
        let entity = setup(cx);
        add(&entity, HOME, cx);
        let events = heard(&entity, cx);
        let mut set = |calls: Arc<ServerCalls>| {
            entity.update(cx, |this, cx| this.set_calls(HOME, calls, cx));
            cx.run_until_parked();
            std::mem::take(&mut *events.borrow_mut())
        };
        // One from before Matty started, and long ago, does not ring.
        assert!(set(calls("ben", &["ben"], 120_000)).is_empty());
        assert!(matches!(
            set(calls("ben", &["ben"], 1_000))[..],
            [CallsEvent::Ring(_)]
        ));
        assert!(set(calls("ben", &["ben", "cleo"], 1_000)).is_empty());
        assert!(matches!(
            set(calls("ben", &["ben", "me"], 1_000))[..],
            [CallsEvent::RingStopped { .. }]
        ));
        // The other device left: the user knows of this call.
        assert!(set(calls("ben", &["ben"], 1_000)).is_empty());
    }

    #[gpui_kit::test]
    fn joining_without_a_connection_says_so_and_ends(cx: &mut gpui_kit::TestAppContext) {
        let entity = setup(cx);
        add(&entity, HOME, cx);
        let events = heard(&entity, cx);
        let place = Place {
            server: HOME.into(),
            channel_id: "dm".into(),
        };
        entity.update(cx, |this, cx| {
            this.join(place.clone(), "Ben".into(), None, cx);
            assert_eq!(this.current().unwrap().0, &place);
        });
        cx.run_until_parked();
        assert_eq!(
            *events.borrow(),
            [CallsEvent::Ended {
                place,
                name: "Ben".into(),
                end: End::Unreachable
            }]
        );
        assert!(entity.read_with(cx, |this, _| this.current().is_none()));
    }

    #[gpui_kit::test]
    fn signing_out_ends_only_that_servers_call(cx: &mut gpui_kit::TestAppContext) {
        let entity = setup(cx);
        add(&entity, HOME, cx);
        add(&entity, "work", cx);
        entity.update(cx, |this, cx| {
            let place = Place {
                server: HOME.into(),
                channel_id: "dm".into(),
            };
            this.begin(place, "Ben".into(), true, Task::ready(()), cx);
            this.remove_server("work", cx);
            assert!(this.current().is_some());
            this.remove_server(HOME, cx);
            assert!(this.current().is_none());
        });
    }

    /// The user in a call, as the call says who is in it.
    fn in_call(cx: &mut gpui_kit::TestAppContext) -> Entity<Calls> {
        let entity = setup(cx);
        add(&entity, HOME, cx);
        entity.update(cx, |this, cx| {
            this.set_calls(HOME, calls("me", &["me", "ben"], 1_000), cx);
            let place = Place {
                server: HOME.into(),
                channel_id: "dm".into(),
            };
            this.begin(place, "Ben".into(), true, Task::ready(()), cx);
        });
        people(&entity, &["here", "ben"], cx);
        entity
    }

    /// The call has these connections now: `here`, `ben`, or another of the
    /// user's by any other name.
    fn people(entity: &Entity<Calls>, sessions: &[&str], cx: &mut gpui_kit::TestAppContext) {
        let participants = sessions.iter().map(|session| Participant {
            session_id: (*session).into(),
            user_id: if *session == "ben" { "ben" } else { "me" }.into(),
            here: session.starts_with("here"),
            ..Participant::default()
        });
        let call = Call {
            channel_id: "dm".into(),
            phase: Phase::Connected,
            participants: participants.collect(),
            ..Call::default()
        };
        entity.update(cx, |this, cx| {
            if this.active.is_some() {
                this.update_call(call, cx);
            }
        });
        cx.run_until_parked();
    }

    fn still_in(entity: &Entity<Calls>, cx: &mut gpui_kit::TestAppContext) -> bool {
        entity.read_with(cx, |this, _| this.current().is_some())
    }

    #[gpui_kit::test]
    fn the_browser_takes_over_once_it_has_joined(cx: &mut gpui_kit::TestAppContext) {
        let entity = in_call(cx);
        // A phone that is already in the call is not the browser.
        people(&entity, &["here", "ben", "phone"], cx);
        let events = heard(&entity, cx);
        entity.update(cx, |this, cx| this.open_in_browser(cx));
        people(&entity, &["here", "phone"], cx);
        people(&entity, &["here", "phone", "ben"], cx);
        // Offline for long, this one comes back as another connection while
        // its old one is still listed.
        people(&entity, &["here", "here2", "ben"], cx);
        people(&entity, &["here2", "phone", "ben"], cx);
        assert!(still_in(&entity, cx), "the browser has not joined yet");
        people(&entity, &["here2", "phone", "ben", "browser"], cx);
        assert!(!still_in(&entity, cx));
        assert!(matches!(
            events.borrow()[..],
            [CallsEvent::OpenInBrowser(_), CallsEvent::Continued]
        ));
    }

    #[gpui_kit::test]
    fn another_device_alone_does_not_end_the_call_here(cx: &mut gpui_kit::TestAppContext) {
        let entity = in_call(cx);
        people(&entity, &["here", "ben", "phone"], cx);
        assert!(still_in(&entity, cx));

        // The browser never came; the phone joins much later.
        people(&entity, &["here", "ben"], cx);
        entity.update(cx, |this, cx| this.open_in_browser(cx));
        cx.executor()
            .advance_clock(HANDOFF + Duration::from_secs(1));
        cx.run_until_parked();
        people(&entity, &["here", "ben", "phone"], cx);
        assert!(still_in(&entity, cx));
    }

    #[gpui_kit::test]
    fn who_shares_is_said_without_the_name_in_screen_sharing_mode(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let entity = in_call(cx);
        entity.update(cx, |this, cx| {
            this.set_names(HOME, [("ben".to_owned(), "Ben".into())], cx)
        });
        let said = |cx: &mut gpui_kit::TestAppContext| {
            cx.update(|cx| {
                let calls = entity.read(cx);
                let sharing = sharing(calls, calls.active.as_ref().unwrap(), cx)?;
                Some(
                    [Some(sharing.said()), sharing.view()]
                        .map(|text| text.unwrap_or_default().to_string()),
                )
            })
        };
        let share = |who: &str, cx: &mut gpui_kit::TestAppContext| {
            entity.update(cx, |this, _| {
                for person in &mut this.active.as_mut().unwrap().call.participants {
                    person.sharing = person.session_id == who;
                }
            });
        };
        assert_eq!(said(cx), None);
        share("ben", cx);
        assert_eq!(
            said(cx).unwrap(),
            [
                "Ben is sharing their screen",
                "View Ben's screen in your browser"
            ]
        );
        cx.update(|cx| crate::user_notes::set_sharing(true, cx));
        assert_eq!(
            said(cx).unwrap(),
            [
                "Someone is sharing their screen",
                "View the shared screen in your browser"
            ]
        );
        people(&entity, &["here", "ben", "phone"], cx);
        share("phone", cx);
        assert_eq!(
            said(cx).unwrap(),
            ["You're sharing your screen from another device", ""]
        );
    }

    /// The bar in a sidebar this wide, or the header's pill.
    struct Shown {
        width: f32,
        pill: Option<bool>,
    }

    impl Render for Shown {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let shown = match self.pill {
                Some(compact) => pill_row(compact, cx),
                None => bar_rows(cx),
            };
            div().flex().flex_col().w(px(self.width)).children(shown)
        }
    }

    /// Puts the user in a call where `talking` talk among people of these
    /// names.
    pub(crate) fn put_in_call(
        names: &[&str],
        talking: usize,
        muted: bool,
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let entity = cx.update(|cx| entity(cx)).unwrap_or_else(|| {
            let entity = setup(cx);
            add(&entity, HOME, cx);
            entity
        });
        let user = |index: usize| format!("u{index}");
        entity.update(cx, |this, cx| {
            let known = names.iter().enumerate();
            let known = known.map(|(index, name)| (user(index), (*name).to_owned().into()));
            this.set_names(HOME, known, cx);
            let place = Place {
                server: HOME.into(),
                channel_id: "dm".into(),
            };
            this.begin(
                place,
                "design-and-research".into(),
                muted,
                Task::ready(()),
                cx,
            );
            let person = |session: String, index: usize| Participant {
                user_id: user(index),
                talking: index < talking,
                session_id: session,
                ..Participant::default()
            };
            let mut participants: Vec<_> = (0..names.len())
                .map(|index| person(format!("s{index}"), index))
                .collect();
            participants.push(Participant {
                here: true,
                talking: false,
                ..person("here".into(), names.len())
            });
            let call = Call {
                phase: Phase::Connected,
                started_at: now() - 3_847_000,
                participants,
                muted,
                ..Call::default()
            };
            this.update_call(call, cx);
        });
    }

    /// The call as the server says it is once `change` is made.
    pub(crate) fn change_call(cx: &mut App, change: impl FnOnce(&mut Call)) {
        with(cx, |calls, cx| {
            let mut call = calls.active.as_ref().unwrap().call.clone();
            change(&mut call);
            calls.update_call(call, cx);
        });
    }

    /// Draws a call where `talking` talk among people of these names.
    fn draw(
        shown: Shown,
        names: &[&str],
        talking: usize,
        muted: bool,
        cx: &mut gpui_kit::TestAppContext,
    ) -> gpui_kit::VisualTestContext {
        put_in_call(names, talking, muted, cx);
        let window = cx.add_window(|_, _| shown);
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx
    }

    fn sidebar(width: f32) -> Shown {
        Shown { width, pill: None }
    }

    type Box = gpui_kit::Bounds<gpui_kit::Pixels>;

    /// Where the bar's controls are, from the left.
    fn controls(cx: &mut gpui_kit::VisualTestContext) -> Vec<Box> {
        use gpui_kit::test::TestQueryExt as _;
        let names = [t!("calls-mute"), t!("calls-unmute"), t!("calls-leave")];
        let elements = cx.update(|window, _| window.elements());
        let mut found: Vec<Box> = elements
            .iter()
            .filter(|element| {
                element.label().is_some_and(|label| {
                    names.iter().any(|name| name == label)
                        || label.contains("in the call")
                        || label.contains("Open in browser")
                })
            })
            .map(|element| element.bounds())
            .collect();
        found.sort_by(|a, b| f32::from(a.left()).total_cmp(&f32::from(b.left())));
        found.dedup();
        found
    }

    use crate::settings::{SIDEBAR_DEFAULT, SIDEBAR_MAX, SIDEBAR_MIN};

    #[gpui_kit::test]
    fn who_talks_is_read_whole_at_the_default_width(cx: &mut gpui_kit::TestAppContext) {
        let names = ["Sam Okafor", "Lena Fischer", "Priya Nair", "Tom Becker"];
        let wide = |talking, cx: &mut gpui_kit::TestAppContext| {
            let mut cx = draw(sidebar(SIDEBAR_MAX), &names, talking, true, cx);
            cx.debug_bounds("calls.talking: Sam Okafor").unwrap().size
        };
        for talking in [1, 2, 3] {
            let whole = wide(talking, cx);
            let mut cx = draw(sidebar(SIDEBAR_DEFAULT), &names, talking, true, cx);
            let bar = cx.debug_bounds("calls.bar").unwrap();
            let name = cx.debug_bounds("calls.talking: Sam Okafor").unwrap();
            assert_eq!(name.size, whole, "{talking} talking");
            assert!(name.right() < bar.right());
            // Two names, then a count.
            assert_eq!(
                cx.debug_bounds("calls.talking: Lena Fischer").is_some(),
                talking > 1
            );
            assert!(cx.debug_bounds("calls.talking: Priya Nair").is_none());
        }
    }

    #[gpui_kit::test]
    fn the_controls_fit_and_never_overlap(cx: &mut gpui_kit::TestAppContext) {
        let long = "Maximiliana Konstantinopoulos-Featherstone";
        let names: Vec<&str> = std::iter::repeat_n(long, 14).collect();
        for width in [SIDEBAR_MIN, SIDEBAR_DEFAULT, SIDEBAR_MAX] {
            for muted in [true, false] {
                let mut cx = draw(sidebar(width), &names, 3, muted, cx);
                let bar = cx.debug_bounds("calls.bar").unwrap();
                let found = controls(&mut cx);
                assert_eq!(found.len(), 4, "{width}: {found:?}");
                for pair in found.windows(2) {
                    assert!(pair[0].right() <= pair[1].left(), "{width}: {pair:?}");
                }
                assert!(found[0].left() >= bar.left() && found[3].right() <= bar.right());
                // The word shows whole or not at all.
                let face = cx.debug_bounds("calls.mute.face").unwrap();
                let word = cx.debug_bounds("calls.mute.word").unwrap();
                let whole = word.bottom() <= face.bottom() && word.right() <= face.right();
                assert!(whole || word.top() >= face.bottom(), "{width}: {word:?}");
                assert!(whole || width < SIDEBAR_DEFAULT, "{width} has room");
            }
        }
    }

    #[gpui_kit::test]
    fn the_sharing_strip_is_one_strip_at_every_width(cx: &mut gpui_kit::TestAppContext) {
        let long = "Maximiliana Konstantinopoulos-Featherstone";
        let share = |cx: &mut gpui_kit::VisualTestContext, who: &str| {
            let entity = cx.update(|_, cx| entity(cx)).unwrap();
            entity.update(cx, |this, cx| {
                let mut call = this.active.as_ref().unwrap().call.clone();
                for person in &mut call.participants {
                    person.sharing = person.session_id == who;
                }
                this.update_call(call, cx);
            });
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx)
            });
        };
        let mut heights = HashSet::new();
        for width in [SIDEBAR_MAX, SIDEBAR_DEFAULT, SIDEBAR_MIN] {
            for name in ["Sam Okafor", long] {
                let mut cx = draw(sidebar(width), &[name, "Priya Nair"], 1, true, cx);
                let before = controls(&mut cx);
                share(&mut cx, "s0");
                let said = format!("calls.sharing: {name} is sharing their screen");
                let strip = cx.debug_bounds(said.leak()).unwrap();
                heights.insert(strip.size.height.to_string());
                let after = controls(&mut cx);
                // Its button is found with the controls, which are the same
                // but for the strip over them.
                let place = |all: &[Box]| {
                    all.iter()
                        .filter(|b| b.top() > strip.top() || all.len() == 4)
                        .map(|b| b.left().to_string())
                        .collect::<Vec<_>>()
                };
                assert_eq!(after.len(), 4, "{after:?}");
                assert_eq!(place(&before), place(&after));
                assert!(after.iter().all(|control| control.top() >= strip.bottom()));
                // As wide as the controls' row.
                assert_eq!(strip.left(), after[0].left());
                assert_eq!(strip.right(), after[3].right());

                let detail = cx.debug_bounds("calls.sharing.detail").unwrap();
                let shown = cx.debug_bounds("calls.sharing.name").unwrap();
                let word = cx.debug_bounds("calls.view.word").unwrap();
                assert!(shown.bottom() <= detail.top());
                assert!(detail.right() <= word.left() && word.right() < strip.right());
                assert!(word.top() >= strip.top() && word.bottom() <= strip.bottom());
                // "Sharing their screen" is 107px in the app's font, which
                // tests don't have.
                assert!(detail.size.width >= px(107.), "{width}: {detail:?}");
            }
        }
        assert_eq!(heights.len(), 1, "one height: {heights:?}");

        // The user's own, from another device, has no button.
        let mut cx = draw(sidebar(SIDEBAR_DEFAULT), &["Sam Okafor"], 0, true, cx);
        share(&mut cx, "here");
        let own = "calls.sharing: You're sharing your screen from another device";
        assert!(cx.debug_bounds(own).is_some());
        assert!(cx.debug_bounds("calls.view.word").is_none());
    }

    #[test]
    fn the_sharing_strip_reads_in_every_theme() {
        use crate::ui::theme::ThemeMode;
        for preset in crate::style::Preset::ALL {
            for mode in [ThemeMode::Light, ThemeMode::Dark] {
                let theme = crate::style::theme_for(preset, mode);
                for on in [On::Sidebar, On::Page] {
                    let colors = share_colors(on, &theme);
                    for color in [colors.text, colors.quiet, colors.strong] {
                        let ratio = contrast_ratio(color, colors.fill);
                        assert!(ratio >= 4.5, "{preset:?} {mode:?}: {ratio}");
                    }
                }
            }
        }
    }

    #[gpui_kit::test]
    fn nothing_moves_as_people_talk_or_mute(cx: &mut gpui_kit::TestAppContext) {
        let names = ["Sam Okafor", "Lena Fischer", "Priya Nair"];
        let mut seen = HashSet::new();
        for (talking, muted) in [(0, true), (1, true), (2, true), (3, true), (1, false)] {
            let mut cx = draw(sidebar(SIDEBAR_DEFAULT), &names, talking, muted, cx);
            let bar = cx.debug_bounds("calls.bar").unwrap();
            seen.insert(format!("{bar:?} {:?}", controls(&mut cx)));
        }
        assert_eq!(seen.len(), 1, "{seen:?}");
        let mut seen = HashSet::new();
        for (talking, muted) in [(0, true), (1, true), (3, true), (1, false)] {
            let shown = Shown {
                width: 700.,
                pill: Some(false),
            };
            let mut cx = draw(shown, &names, talking, muted, cx);
            seen.insert(format!("{:?}", controls(&mut cx)));
        }
        assert_eq!(seen.len(), 1, "{seen:?}");
    }

    #[test]
    fn muted_reads_in_every_theme_and_under_the_pointer() {
        use crate::ui::theme::ThemeMode;
        for preset in crate::style::Preset::ALL {
            for mode in [ThemeMode::Light, ThemeMode::Dark] {
                let theme = crate::style::theme_for(preset, mode);
                let (fill, text) = muted_colors(&theme);
                let (shown, hover, on_it) = tint_colors(fill, &theme);
                assert_eq!(on_it, text);
                for fill in [shown, hover] {
                    let ratio = contrast_ratio(fill, text);
                    assert!(ratio >= 4.5, "{preset:?} {mode:?}: {ratio}");
                }
                // Still a warning, and not Leave's red.
                assert_ne!(shown, theme.opaque(theme.colors.destructive));
            }
        }
    }

    #[gpui_kit::test]
    fn talking_while_muted_is_told_until_unmuted(cx: &mut gpui_kit::TestAppContext) {
        let entity = in_call(cx);
        let events = heard(&entity, cx);
        let mut after = |act: &dyn Fn(&mut Calls, &mut Context<Calls>)| {
            entity.update(cx, act);
            cx.run_until_parked();
            std::mem::take(&mut *events.borrow_mut())
        };
        // As one speaks up, just before it is heard.
        assert!(after(&|calls, cx| calls.talking_muted(cx)).is_empty());
        after(&|calls, cx| calls.toggle_mute(cx));
        // Typing is not talking.
        after(&|calls, _| calls.active.as_mut().unwrap().typed = Some(Instant::now()));
        assert!(after(&|calls, cx| calls.talking_muted(cx)).is_empty());
        after(&|calls, _| {
            calls.active.as_mut().unwrap().typed = Instant::now().checked_sub(TYPING)
        });
        assert_eq!(
            after(&|calls, cx| calls.talking_muted(cx)),
            [CallsEvent::TalkingMuted(true)]
        );
        assert_eq!(
            after(&|calls, cx| calls.unmute(cx)),
            [CallsEvent::TalkingMuted(false)]
        );
        after(&|calls, cx| {
            calls.unmute(cx);
            assert!(!calls.current().unwrap().1.muted, "it only unmutes");
            calls.toggle_mute(cx);
        });
        // Turned off in Settings, then on again.
        for wanted in [false, true] {
            after(&|_, cx| {
                settings::change(cx, |s| s.call_muted_notice = wanted);
            });
            let told = after(&|calls, cx| calls.talking_muted(cx));
            assert_eq!(told.len(), usize::from(wanted));
        }
        // Alone, there is nobody to hear it.
        after(&|calls, _| {
            let people = &mut calls.active.as_mut().unwrap().call.participants;
            people.retain(|person| person.here);
        });
        assert!(after(&|calls, cx| calls.talking_muted(cx)).is_empty());
    }

    #[test]
    fn a_card_shows_five_faces_and_counts_the_rest() {
        // The stack gives one slot to the count when it has too few.
        let faces = |people: usize| match face_slots(people) {
            slots if people > slots => (slots - 1, people - slots + 1),
            _ => (people, 0),
        };
        assert_eq!(faces(3), (3, 0));
        assert_eq!(faces(5), (5, 0));
        assert_eq!(faces(6), (4, 2));
        assert_eq!(faces(7), (5, 2));
        assert_eq!(faces(40), (5, 35));
    }

    #[gpui_kit::test]
    fn a_card_is_read_with_ten_names(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::test_support::init);
        let read = |count: usize| {
            let names = (0..count).map(|at| format!("P{at}").into()).collect();
            cx.update(|cx| spoken_names(names, cx))
        };
        assert_eq!(read(3), "P0, P1 and P2");
        assert!(read(11).ends_with("P9 and P10"), "no \"1 more\"");
        assert_eq!(
            read(40),
            "P0, P1, P2, P3, P4, P5, P6, P7, P8, P9 and 30 more"
        );
    }

    #[test]
    fn a_calls_post_is_read_and_others_are_not() {
        let mut post = matty_api::models::Post {
            id: "p".into(),
            channel_id: "c".into(),
            kind: "custom_calls".into(),
            create_at: 7,
            ..Default::default()
        };
        assert_eq!(CallPost::of(&post).unwrap().started_at, 7);
        post.props.insert("start_at".into(), 10.into());
        post.props
            .insert("end_at".into(), serde_json::json!(7.31e5));
        let read = CallPost::of(&post).unwrap();
        assert_eq!((read.started_at, read.ended_at), (10, 731_000));
        post.kind = "custom_poll".into();
        assert_eq!(CallPost::of(&post), None);
        assert_eq!(length(247_900), "4:07");
        assert_eq!(length(3_847_000), "1:04:07");
        assert_eq!(length(-5), "0:00");
    }
}
