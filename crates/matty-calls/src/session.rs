//! One call from joining to its end, on a thread of its own.

use std::{rc::Rc, time::Duration};

use futures_util::FutureExt as _;
use matty_api::{
    Client,
    models::{CallEvent, CallState, CallsIceServer},
};
use tokio::{
    sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    time::{Instant, sleep, timeout},
};

use crate::{
    call::{Call, End, Microphone, Phase, Roster},
    media::{self, Audio, MediaFactory},
    speech,
    transport::{Ask, Link, Stop, Tell, Transport},
    v1::{V1, stop_for},
};

/// Which call to join, and how.
#[derive(Clone, Debug)]
pub struct Options {
    /// The user's session on the server.
    pub client: Client,
    /// The channel, whose call is joined, or started when there is none.
    pub channel_id: String,
    /// The call the user meant to join. When it is over by the time the
    /// server is asked, joining ends with [`End::Over`] instead of starting
    /// a new call. `None` starts one if need be.
    pub call_id: Option<String>,
    /// The thread a new call belongs to; empty for one of its own.
    pub thread_id: String,
    /// Join with the microphone off.
    pub muted: bool,
    /// The devices.
    pub audio: Audio,
}

/// What a call tells the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Update {
    /// The call as it is now.
    Call(Call),
    /// The user has been talking for a moment while muted. Their microphone
    /// was measured on this computer; nothing of it was sent.
    TalkingMuted,
    /// It is over; nothing follows, and nothing of it is left running.
    Ended(End),
}

/// The app's hold on a call. Dropping it leaves the call.
#[derive(Clone, Debug)]
pub struct CallHandle {
    asks: UnboundedSender<Ask>,
}

impl CallHandle {
    /// Switches the microphone.
    pub fn set_muted(&self, muted: bool) {
        let _ = self.asks.send(Ask::Mute(muted));
    }

    /// Moves the call to other devices.
    pub fn set_audio(&self, audio: Audio) {
        let _ = self.asks.send(Ask::Audio(audio));
    }

    /// Leaves; [`Update::Ended`] follows.
    pub fn leave(&self) {
        let _ = self.asks.send(Ask::Leave);
    }
}

/// How long a call waits for things. Shorter in tests.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Timing {
    /// To join and connect.
    pub(crate) join: Duration,
    /// For a dropped connection to come back before joining again. The
    /// server keeps a session for 10 seconds.
    pub(crate) resume: Duration,
    /// Longer after each failed attempt to come back.
    pub(crate) redial: Duration,
    /// For a lost call to be joined again before giving up.
    pub(crate) rejoin: Duration,
    /// Between looks at the media while in a call.
    pub(crate) tend: Duration,
    /// For the server to be told of leaving.
    pub(crate) leave: Duration,
    /// Between looks at whether a muted user talks.
    pub(crate) listen: Duration,
    /// Before saying again that a muted user talks.
    pub(crate) listen_again: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            join: Duration::from_secs(20),
            resume: Duration::from_secs(9),
            redial: Duration::from_millis(500),
            rejoin: Duration::from_secs(60),
            tend: Duration::from_secs(4),
            leave: Duration::from_secs(1),
            listen: speech::LOOK,
            listen_again: Duration::from_secs(30),
        }
    }
}

/// Joins a call. Everything it needs runs until [`Update::Ended`].
pub fn start(options: Options) -> (CallHandle, async_channel::Receiver<Update>) {
    start_with(options, media::engine, Timing::default())
}

/// [`start`] with another media engine, made on the call's thread, and
/// other waits.
pub(crate) fn start_with(
    options: Options,
    engine: impl FnOnce() -> Option<Box<dyn MediaFactory>> + Send + 'static,
    timing: Timing,
) -> (CallHandle, async_channel::Receiver<Update>) {
    let (asks, asked) = unbounded_channel();
    let (updates, updated) = async_channel::unbounded();
    let handle = CallHandle { asks };
    let failed = updates.clone();
    let spawned = std::thread::Builder::new()
        .name("matty-call".into())
        .spawn(move || {
            let end = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime.block_on(async {
                    match engine() {
                        Some(engine) => {
                            Session::new(options, engine.into(), timing, updates.clone())
                                .run(asked)
                                .await
                        }
                        None => End::Unsupported,
                    }
                }),
                Err(error) => {
                    tracing::warn!(%error, "could not start the call's runtime");
                    End::Audio
                }
            };
            tracing::info!(?end, "the call is over");
            // The runtime, the engine and the devices are gone by now.
            let _ = updates.send_blocking(Update::Ended(end));
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "could not start the call's thread");
        let _ = failed.try_send(Update::Ended(End::Audio));
    }
    (handle, updated)
}

struct Session {
    options: Options,
    engine: Rc<dyn MediaFactory>,
    timing: Timing,
    updates: async_channel::Sender<Update>,
    roster: Roster,
    /// What the app last heard.
    told: Option<Call>,
    /// When the call was lost, until it is back.
    lost_at: Option<Instant>,
}

impl Session {
    fn new(
        options: Options,
        engine: Rc<dyn MediaFactory>,
        timing: Timing,
        updates: async_channel::Sender<Update>,
    ) -> Self {
        let roster = Roster::new(&options.channel_id, options.muted);
        Self {
            options,
            engine,
            timing,
            updates,
            roster,
            told: None,
            lost_at: None,
        }
    }

    async fn run(mut self, mut asked: UnboundedReceiver<Ask>) -> End {
        self.tell();
        // Connections of this thread's: the app's belong to its own runtime.
        match self.options.client.with_own_connections() {
            Ok(client) => self.options.client = client,
            Err(_) => return End::Unreachable,
        }
        loop {
            let connected_before = self.roster.call.phase != Phase::Connecting;
            let stop = self.connection(&mut asked).await;
            if let Stop::End(end) = stop {
                return end;
            }
            let was_in = connected_before || self.roster.call.phase != Phase::Connecting;
            if !was_in {
                return End::Unreachable;
            }
            let since = *self.lost_at.get_or_insert_with(Instant::now);
            if since.elapsed() >= self.timing.rejoin {
                return End::Lost;
            }
            self.roster.call.phase = Phase::Reconnecting;
            self.tell();
            if let Some(end) = self.pause(&mut asked).await {
                return end;
            }
        }
    }

    /// A moment before joining again, during which the user can still act.
    async fn pause(&mut self, asked: &mut UnboundedReceiver<Ask>) -> Option<End> {
        let wait = sleep(self.timing.redial * 2);
        tokio::pin!(wait);
        loop {
            tokio::select! {
                () = &mut wait => return None,
                ask = asked.recv() => {
                    if self.note(ask.as_ref().unwrap_or(&Ask::Leave)) {
                        return Some(End::Left);
                    }
                }
            }
        }
    }

    /// Remembers what the user asked, for the app and for joining again;
    /// `true` when it is to leave.
    fn note(&mut self, ask: &Ask) -> bool {
        match ask {
            Ask::Mute(muted) => {
                self.options.muted = *muted;
                self.roster.set_muted(*muted);
                self.tell();
            }
            Ask::Audio(audio) => self.options.audio = audio.clone(),
            Ask::Leave => return true,
        }
        false
    }

    /// One connection to the call, from joining to however it stops.
    async fn connection(&mut self, asked: &mut UnboundedReceiver<Ask>) -> Stop {
        let again = self.roster.call.phase != Phase::Connecting;
        let preparing = prepare(
            self.options.client.clone(),
            self.options.channel_id.clone(),
            if again {
                Some(self.roster.call.call_id.clone()).filter(|id| !id.is_empty())
            } else {
                self.options.call_id.clone()
            },
        );
        tokio::pin!(preparing);
        let ice_servers = loop {
            tokio::select! {
                prepared = timeout(self.timing.join, &mut preparing) => match prepared {
                    Ok(Ok(servers)) => break servers,
                    Ok(Err(stop)) => return stop,
                    Err(_) => return Stop::Lost,
                },
                ask = asked.recv() => {
                    if self.note(ask.as_ref().unwrap_or(&Ask::Leave)) {
                        return Stop::End(End::Left);
                    }
                }
            }
        };
        let transport = Box::new(V1 {
            client: self.options.client.clone(),
            channel_id: self.options.channel_id.clone(),
            thread_id: self.options.thread_id.clone(),
            ice_servers,
            factory: self.engine.clone(),
            muted: self.options.muted,
            audio: self.options.audio.clone(),
            timing: self.timing,
        });
        self.follow(transport, asked).await
    }

    async fn follow(
        &mut self,
        transport: Box<dyn Transport>,
        asked: &mut UnboundedReceiver<Ask>,
    ) -> Stop {
        let (asks, link_asks) = unbounded_channel();
        let (link_tells, mut tells) = unbounded_channel();
        let mut running = transport.run(Link {
            asks: link_asks,
            tells: link_tells,
        });
        let mut refresh = None;
        loop {
            tokio::select! {
                // What was told before it stopped comes first.
                biased;
                Some(tell) = tells.recv() => {
                    if let Tell::Connected = tell {
                        // Events only tell what changes, and some were
                        // missed if the connection was away.
                        let client = self.options.client.clone();
                        let channel_id = self.options.channel_id.clone();
                        refresh = Some(async move {
                            client.calls_channel(&channel_id).await
                        }.boxed_local());
                    }
                    if let Some(muted) = self.on_tell(tell) {
                        self.note(&Ask::Mute(muted));
                        let _ = asks.send(Ask::Mute(muted));
                    }
                    self.tell();
                }
                stop = &mut running => return stop,
                ask = asked.recv() => {
                    let ask = ask.unwrap_or(Ask::Leave);
                    let leaving = self.note(&ask);
                    let _ = asks.send(ask);
                    if leaving {
                        // Off the user's screen at once, whatever the
                        // network is doing.
                        let _ = timeout(self.timing.leave, &mut running).await;
                        return Stop::End(End::Left);
                    }
                }
                Some(fetched) = async {
                    match refresh.as_mut() {
                        Some(fetch) => Some(fetch.await),
                        None => std::future::pending().await,
                    }
                } => {
                    refresh = None;
                    if let Ok(channel) = fetched && let Some(call) = channel.call {
                        self.refreshed(&call);
                    }
                }
            }
        }
    }

    fn refreshed(&mut self, call: &CallState) {
        // One that no longer lists this session was read too early or late.
        if call
            .sessions
            .iter()
            .any(|session| session.session_id == self.roster.session_id())
        {
            self.roster.replace(call);
            self.tell();
        }
    }

    /// Takes what the connection said; returns a switch to make of the
    /// microphone.
    fn on_tell(&mut self, tell: Tell) -> Option<bool> {
        match tell {
            Tell::Joined { session_id } => self.roster.joined_as(&session_id),
            Tell::Connected => {
                self.roster.call.phase = Phase::Connected;
                self.lost_at = None;
            }
            Tell::Interrupted => {
                if self.roster.call.phase == Phase::Connected {
                    self.roster.call.phase = Phase::Reconnecting;
                }
            }
            Tell::Microphone(state) => {
                self.roster.call.microphone = state;
                if state == Microphone::Missing {
                    return Some(true);
                }
            }
            Tell::TalkingMuted => {
                // Unmuted since, or by the time the app hears.
                if self.roster.call.muted {
                    let _ = self.updates.try_send(Update::TalkingMuted);
                }
            }
            Tell::Call(CallEvent::HostMute { session_id })
                if session_id == self.roster.session_id() =>
            {
                return Some(true);
            }
            Tell::Call(event) => {
                self.roster.apply(&event);
            }
        }
        None
    }

    /// Tells the app of the call when it changed.
    fn tell(&mut self) {
        if self.told.as_ref() != Some(&self.roster.call) {
            self.told = Some(self.roster.call.clone());
            let _ = self
                .updates
                .try_send(Update::Call(self.roster.call.clone()));
        }
    }
}

/// Asks the server what joining takes: a version this build speaks, the
/// relays, and that `call_id` is still going.
async fn prepare(
    client: Client,
    channel_id: String,
    call_id: Option<String>,
) -> Result<Vec<CallsIceServer>, Stop> {
    let still_going = async {
        let Some(call_id) = call_id else {
            return Ok(true);
        };
        let channel = client.calls_channel(&channel_id).await?;
        Ok(channel
            .call
            .is_some_and(|call| call.id == call_id && !call.sessions.is_empty()))
    };
    let (version, config, still_going) =
        tokio::join!(client.calls_version(), client.calls_config(), still_going);
    let failed = |error| {
        // The server has no Calls, or no longer.
        if matty_api::ApiError::is_not_found(&error) {
            Stop::End(End::Unsupported)
        } else {
            stop_for(&error)
        }
    };
    if version.map_err(failed)?.uses_livekit() {
        return Err(Stop::End(End::Unsupported));
    }
    let config = config.map_err(failed)?;
    if !still_going.map_err(|error| stop_for(&error))? {
        return Err(Stop::End(End::Over));
    }
    let mut servers = config.ice_servers;
    if config.needs_turn_credentials {
        match client.calls_turn_credentials().await {
            Ok(relays) => servers.extend(relays),
            // Most networks need no relay.
            Err(error) => tracing::warn!(%error, "no TURN credentials"),
        }
    }
    Ok(servers)
}
