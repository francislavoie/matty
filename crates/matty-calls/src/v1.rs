//! Calls 1.x: signalling over a Mattermost WebSocket of the call's own,
//! media straight to the plugin's server (or `rtcd`). docs/calls.md has the
//! protocol.

use std::{collections::VecDeque, future::pending, time::Duration};

use futures_util::{FutureExt as _, future::LocalBoxFuture};
use matty_api::{
    ApiError, Client,
    models::{CALLS_PREFIX, CallEvent, CallsIceServer},
    ws::{Hello, RawEvent, Resume, WsConfig, WsConnection, WsMessage},
};
use serde_json::{Value, json};
use tokio::{
    sync::mpsc::UnboundedReceiver,
    time::{Instant, MissedTickBehavior, sleep, sleep_until, timeout},
};

use crate::{
    call::{End, Microphone},
    media::{Audio, Media, MediaEvent, MediaFactory},
    session::Timing,
    signal::{self, Signal},
    speech::Speech,
    transport::{Ask, Link, Stop, Tell, Transport},
};

/// The call's WebSocket notices a dead network well within the time the
/// server keeps a session for it, which the app's own does not need to.
const LIVENESS: WsConfig = WsConfig {
    ping_interval: Duration::from_secs(4),
    pong_timeout: Duration::from_secs(4),
};

/// A socket that stayed up this long is brought back at once when it drops;
/// one that keeps dropping waits longer each time.
const SETTLED: Duration = Duration::from_secs(10);

/// What joining needs.
pub(crate) struct V1 {
    pub(crate) client: Client,
    pub(crate) channel_id: String,
    /// The call's thread, when it is started from one.
    pub(crate) thread_id: String,
    pub(crate) ice_servers: Vec<CallsIceServer>,
    pub(crate) factory: std::rc::Rc<dyn MediaFactory>,
    pub(crate) muted: bool,
    pub(crate) audio: Audio,
    pub(crate) timing: Timing,
}

type Opened = (Box<dyn Media>, UnboundedReceiver<MediaEvent>);
type Dialed = Result<(WsConnection, UnboundedReceiver<WsMessage>), ApiError>;

impl Transport for V1 {
    fn run(self: Box<Self>, link: Link) -> LocalBoxFuture<'static, Stop> {
        async move {
            // Before joining, which starts the call and rings for it.
            let opened = match self.factory.open(&self.ice_servers, &self.audio) {
                Ok(opened) => opened,
                Err(error) => {
                    tracing::warn!(%error, "could not open the call's audio");
                    return Stop::End(End::Audio);
                }
            };
            let (socket, messages) = match WsConnection::connect_with(&self.client, LIVENESS).await
            {
                Ok(opened) => opened,
                Err(error) => return stop_for(&error),
            };
            Running::new(*self, link, opened, socket, messages)
                .run()
                .await
        }
        .boxed_local()
    }
}

/// What a failure to reach the server means for the call.
pub(crate) fn stop_for(error: &ApiError) -> Stop {
    match error {
        ApiError::Server { status: 401, .. } => Stop::End(End::SignedOut),
        // Without the error's text: it can name the server.
        _ => Stop::Lost,
    }
}

struct Running {
    joining: V1,
    link: Link,
    socket: WsConnection,
    /// The socket's messages; `None` while it is down.
    messages: Option<UnboundedReceiver<WsMessage>>,
    /// The first connection's id, which is the call's session id.
    session_id: String,
    /// The current connection's id.
    connection_id: String,
    /// The sequence number of the next event.
    next_seq: i64,
    /// The media engine, until the server accepts the join.
    opened: Option<Opened>,
    media: Option<Box<dyn Media>>,
    media_events: Option<UnboundedReceiver<MediaEvent>>,
    /// Signals that came before the offer was made.
    early: VecDeque<Signal>,
    /// The media connected.
    media_up: bool,
    /// The socket is being brought back.
    dialing: Option<LocalBoxFuture<'static, Dialed>>,
    /// How many times in a row, each later than the last.
    dials: u32,
    /// When it last came back.
    back_at: Option<Instant>,
    /// When to give up joining, connecting or coming back.
    deadline: Option<Instant>,
    /// Hears whether the muted user talks.
    speech: Speech,
    /// Not before this: it was said a moment ago.
    listen_from: Option<Instant>,
    /// There is a microphone to listen to.
    microphone: bool,
}

impl Running {
    fn new(
        joining: V1,
        link: Link,
        opened: Opened,
        socket: WsConnection,
        messages: UnboundedReceiver<WsMessage>,
    ) -> Self {
        let session_id = socket.hello().connection_id.clone();
        let deadline = Some(Instant::now() + joining.timing.join);
        Self {
            joining,
            link,
            socket,
            messages: Some(messages),
            connection_id: session_id.clone(),
            session_id,
            next_seq: 1,
            opened: Some(opened),
            media: None,
            media_events: None,
            early: VecDeque::new(),
            media_up: false,
            dialing: None,
            dials: 0,
            back_at: None,
            deadline,
            speech: Speech::default(),
            listen_from: None,
            microphone: true,
        }
    }

    async fn run(mut self) -> Stop {
        self.request(
            "join",
            json!({
                "channelID": self.joining.channel_id,
                "threadID": self.joining.thread_id,
                "av1Support": false,
                "dcSignaling": false,
            }),
        );
        let mut tend = tokio::time::interval(self.joining.timing.tend);
        let mut listen = tokio::time::interval(self.joining.timing.listen);
        listen.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            // Every branch only waits; what follows runs to its end.
            let step = tokio::select! {
                ask = self.link.asks.recv() => Step::Ask(ask.unwrap_or(Ask::Leave)),
                message = next(&mut self.messages) => Step::Message(message),
                event = next(&mut self.media_events) => Step::Media(event),
                dialed = dialed(&mut self.dialing) => Step::Dialed(Box::new(dialed)),
                () = expired(self.deadline) => Step::Expired,
                _ = tend.tick(), if self.media_up => Step::Tend,
                _ = listen.tick(), if self.listens() => Step::Listen,
            };
            let stop = match step {
                Step::Ask(ask) => self.on_ask(ask),
                Step::Message(Some(WsMessage::Event(event))) => self.on_event(event).await,
                Step::Message(Some(WsMessage::Hello(hello))) => {
                    self.rejoin_as(&hello);
                    None
                }
                Step::Message(Some(WsMessage::Disconnected { reason })) => {
                    tracing::info!(?reason, "the call's WebSocket dropped");
                    self.redial();
                    None
                }
                Step::Message(None) => {
                    self.redial();
                    None
                }
                Step::Media(Some(event)) => self.on_media(event),
                // The engine only closes the channel when it is gone.
                Step::Media(None) => Some(Stop::Lost),
                Step::Dialed(dialed) => self.on_dialed(*dialed).await,
                Step::Expired => Some(Stop::Lost),
                Step::Tend => {
                    if let Some(media) = &self.media {
                        media.tend().await;
                    }
                    None
                }
                Step::Listen => {
                    self.listen().await;
                    None
                }
            };
            if let Some(stop) = stop {
                self.close().await;
                return stop;
            }
        }
    }

    /// Whether to look for a voice in the muted microphone.
    fn listens(&self) -> bool {
        self.media_up
            && self.joining.muted
            && self.microphone
            && self.listen_from.is_none_or(|from| from <= Instant::now())
    }

    async fn listen(&mut self) {
        let Some(media) = &self.media else {
            return;
        };
        if let Some(now) = media.loudness().await
            && self.speech.hear(now)
        {
            self.speech.pause();
            self.listen_from = Some(Instant::now() + self.joining.timing.listen_again);
            self.link.tell(Tell::TalkingMuted);
        }
    }

    /// Leaves, so that the server ends the session at once rather than when
    /// it misses the connection, and waits for that to be sent: nothing of
    /// the call runs once this returns.
    async fn close(self) {
        self.request("leave", json!({}));
        let Self {
            socket,
            messages,
            joining,
            opened,
            media,
            ..
        } = self;
        drop((opened, media));
        // The socket sends what is queued, closes and says so.
        drop(socket);
        if let Some(mut messages) = messages {
            let closed = async { while messages.recv().await.is_some() {} };
            let _ = timeout(joining.timing.leave, closed).await;
        }
    }

    /// Sends the plugin a request. A failure shows as the socket dropping.
    fn request(&self, kind: &str, data: Value) {
        let _ = self.socket.queue(&format!("{CALLS_PREFIX}{kind}"), data);
    }

    fn describe(&self, kind: &str, sdp: &str) -> Option<Stop> {
        let sent = signal::pack(kind, sdp)
            .map_err(|error| ApiError::Io(error.to_string()))
            .and_then(|bytes| {
                self.socket
                    .queue_bytes(&format!("{CALLS_PREFIX}sdp"), bytes)
            });
        // One too large for the server can never be sent; a closed socket
        // shows as the socket dropping.
        if let Err(ApiError::Decode(error) | ApiError::Io(error)) = sent {
            tracing::warn!(%error, "could not send a session description");
            return Some(Stop::End(End::Unreachable));
        }
        None
    }

    fn on_ask(&mut self, ask: Ask) -> Option<Stop> {
        match ask {
            Ask::Mute(muted) => {
                self.joining.muted = muted;
                self.speech.pause();
                if let Some(media) = &self.media {
                    media.set_muted(muted);
                }
                if self.media_up {
                    self.say_muted();
                }
            }
            Ask::Audio(audio) => {
                let opened = self.opened.as_ref().map(|(media, _)| media);
                if let Some(media) = self.media.as_ref().or(opened) {
                    media.set_audio(&audio);
                }
                self.joining.audio = audio;
            }
            Ask::Leave => return Some(Stop::End(End::Left)),
        }
        None
    }

    fn say_muted(&self) {
        let kind = if self.joining.muted { "mute" } else { "unmute" };
        self.request(kind, json!({}));
    }

    async fn on_event(&mut self, raw: RawEvent) -> Option<Stop> {
        self.next_seq = raw.seq + 1;
        let event = CallEvent::decode(&raw.event, &raw.data, &raw.broadcast.channel_id)?;
        match event {
            CallEvent::Accepted { connection_id } if self.is_here(&connection_id) => {
                self.link.tell(Tell::Joined {
                    session_id: self.session_id.clone(),
                });
                return self.offer().await;
            }
            CallEvent::Signal {
                connection_id,
                data,
            } if self.is_here(&connection_id) => {
                if let Some(signal) = signal::read(&data) {
                    return self.on_signal(signal).await;
                }
            }
            CallEvent::Error {
                connection_id,
                message,
            } if self.is_here(&connection_id) => {
                return Some(Stop::End(End::Refused(message)));
            }
            CallEvent::Ended { channel_id } if channel_id == self.joining.channel_id => {
                return Some(Stop::End(End::Over));
            }
            CallEvent::HostRemoved { session_id } if session_id == self.session_id => {
                return Some(Stop::End(End::Removed));
            }
            CallEvent::Accepted { .. } | CallEvent::Signal { .. } | CallEvent::Error { .. } => {}
            event => self.link.tell(Tell::Call(event)),
        }
        None
    }

    /// Whether an event for `connection` is for this session, which keeps
    /// its first id through reconnects.
    fn is_here(&self, connection: &str) -> bool {
        connection == self.session_id || connection == self.connection_id
    }

    async fn offer(&mut self) -> Option<Stop> {
        let (media, events) = self.opened.take()?;
        media.set_muted(self.joining.muted);
        let offer = media.offer().await;
        self.media = Some(media);
        self.media_events = Some(events);
        let stop = match offer {
            Ok(sdp) => self.describe("offer", &sdp),
            Err(error) => {
                tracing::warn!(%error, "could not make the call's offer");
                Some(Stop::End(End::Audio))
            }
        };
        if stop.is_some() {
            return stop;
        }
        while let Some(signal) = self.early.pop_front() {
            let stop = self.on_signal(signal).await;
            if stop.is_some() {
                return stop;
            }
        }
        None
    }

    async fn on_signal(&mut self, signal: Signal) -> Option<Stop> {
        let Some(media) = &self.media else {
            self.early.push_back(signal);
            return None;
        };
        let done = match signal {
            Signal::Answer(sdp) => media.accept(sdp).await,
            Signal::Offer(sdp) => match media.answer(signal::keep_ice_role(&sdp)).await {
                Ok(answer) => return self.describe("answer", &answer),
                Err(error) => Err(error),
            },
            Signal::Candidate(candidate) => {
                // One bad candidate leaves the others to try.
                if let Err(error) = media.add_candidate(candidate).await {
                    tracing::debug!(%error, "skipped a candidate");
                }
                Ok(())
            }
        };
        done.err().map(|error| {
            tracing::warn!(%error, "the call's negotiation failed");
            Stop::Lost
        })
    }

    fn on_media(&mut self, event: MediaEvent) -> Option<Stop> {
        match event {
            MediaEvent::Candidate(candidate) => self.request("ice", signal::ice(&candidate)),
            MediaEvent::Connected => {
                let first = !self.media_up;
                self.media_up = true;
                if first {
                    // The server takes everyone as muted when they join.
                    self.say_muted();
                }
                if self.dialing.is_none() {
                    self.deadline = None;
                    self.link.tell(Tell::Connected);
                }
            }
            MediaEvent::Interrupted => {
                self.link.tell(Tell::Interrupted);
                self.deadline
                    .get_or_insert(Instant::now() + self.joining.timing.resume);
            }
            MediaEvent::Failed => return Some(Stop::Lost),
            MediaEvent::Microphone(state) => {
                self.microphone = state != Microphone::Missing;
                if state == Microphone::Missing {
                    self.joining.muted = true;
                }
                self.link.tell(Tell::Microphone(state));
            }
        }
        None
    }

    /// The socket dropped: brings it back while the server still keeps the
    /// session. The audio, which does not go through it, goes on meanwhile.
    fn redial(&mut self) {
        self.messages = None;
        if self.back_at.is_none_or(|at| at.elapsed() > SETTLED) {
            self.dials = 0;
        }
        self.link.tell(Tell::Interrupted);
        self.deadline
            .get_or_insert(Instant::now() + self.joining.timing.resume);
        self.dial();
    }

    fn dial(&mut self) {
        let client = self.joining.client.clone();
        let resume = Resume {
            connection_id: self.connection_id.clone(),
            sequence_number: self.next_seq,
        };
        let wait = self.joining.timing.redial * self.dials.min(4);
        self.dials += 1;
        self.dialing = Some(
            async move {
                sleep(wait).await;
                let (socket, messages) =
                    WsConnection::resume(&client, LIVENESS, Some(&resume)).await?;
                // A resumed connection opens without a word from the server.
                // Its answer shows that it is there, and comes after the
                // `hello` of one it could not resume.
                socket.send("ping", Value::Null).await?;
                Ok((socket, messages))
            }
            .boxed_local(),
        );
    }

    async fn on_dialed(&mut self, dialed: Dialed) -> Option<Stop> {
        self.dialing = None;
        match dialed {
            Ok((socket, mut messages)) => {
                let mut hello = socket.hello().clone();
                let mut missed = Vec::new();
                while let Ok(message) = messages.try_recv() {
                    match message {
                        WsMessage::Hello(new) => hello = new,
                        WsMessage::Event(event) => missed.push(event),
                        // Its channel closes with it, which redials.
                        WsMessage::Disconnected { .. } => {}
                    }
                }
                self.socket = socket;
                self.messages = Some(messages);
                self.back_at = Some(Instant::now());
                self.rejoin_as(&hello);
                if self.media_up {
                    // It may have changed while the socket was away.
                    self.say_muted();
                    self.deadline = None;
                    self.link.tell(Tell::Connected);
                }
                for event in missed {
                    let stop = self.on_event(event).await;
                    if stop.is_some() {
                        return stop;
                    }
                }
                None
            }
            Err(error) => match stop_for(&error) {
                Stop::Lost => {
                    self.dial();
                    None
                }
                stop => Some(stop),
            },
        }
    }

    /// Tells the plugin which session a new connection carries on.
    fn rejoin_as(&mut self, hello: &Hello) {
        let previous = self.connection_id.clone();
        if !hello.connection_id.is_empty() && hello.connection_id != previous {
            self.connection_id.clone_from(&hello.connection_id);
            self.next_seq = 1;
        }
        self.request(
            "reconnect",
            json!({
                "channelID": self.joining.channel_id,
                "originalConnID": self.session_id,
                "prevConnID": previous,
            }),
        );
    }
}

enum Step {
    Ask(Ask),
    Message(Option<WsMessage>),
    Media(Option<MediaEvent>),
    Dialed(Box<Dialed>),
    Expired,
    Tend,
    Listen,
}

/// The next item, or never without a channel.
async fn next<T>(channel: &mut Option<UnboundedReceiver<T>>) -> Option<T> {
    match channel {
        Some(channel) => channel.recv().await,
        None => pending().await,
    }
}

async fn dialed(dialing: &mut Option<LocalBoxFuture<'static, Dialed>>) -> Dialed {
    match dialing {
        Some(dialing) => dialing.await,
        None => pending().await,
    }
}

async fn expired(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => sleep_until(deadline).await,
        None => pending().await,
    }
}
