//! Whole calls against a small Mattermost with Calls 1.x, and media that is
//! not there.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};

use futures_util::{FutureExt as _, SinkExt as _, StreamExt as _, future::LocalBoxFuture};
use matty_api::{
    Client,
    models::{CALLS_PREFIX, CallsIceServer},
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::{TcpListener, TcpStream},
    sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
};
use tokio_tungstenite::{WebSocketStream, tungstenite::Message};

use crate::{
    Audio, Call, CallHandle, End, Microphone, Options, Phase, Update,
    media::{Media, MediaError, MediaEvent, MediaFactory},
    session::{Timing, start_with},
    signal::{self, Candidate},
    speech::Loudness,
};

const CHANNEL: &str = "c1";

fn quick() -> Timing {
    Timing {
        join: Duration::from_millis(1500),
        resume: Duration::from_millis(600),
        redial: Duration::from_millis(20),
        rejoin: Duration::from_millis(1200),
        tend: Duration::from_millis(50),
        leave: Duration::from_millis(300),
        listen: Duration::from_millis(10),
        listen_again: Duration::from_millis(400),
    }
}

/// What the media was told, and a way to speak for it.
#[derive(Clone, Default)]
struct Fake {
    log: Arc<Mutex<Vec<String>>>,
    events: Arc<Mutex<Option<UnboundedSender<MediaEvent>>>>,
    fails: bool,
    /// How loud the microphone was so far; `talks` makes it louder.
    voice: Arc<Mutex<Loudness>>,
    talks: Arc<AtomicBool>,
    looks: Arc<AtomicU32>,
}

impl Fake {
    fn note(&self, what: impl Into<String>) {
        self.log.lock().unwrap().push(what.into());
    }

    fn noted(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }

    fn says(&self, event: MediaEvent) {
        let events = self.events.lock().unwrap();
        events.as_ref().unwrap().send(event).unwrap();
    }
}

impl MediaFactory for Fake {
    fn open(
        &self,
        ice_servers: &[CallsIceServer],
        _audio: &Audio,
    ) -> Result<(Box<dyn Media>, UnboundedReceiver<MediaEvent>), MediaError> {
        if self.fails {
            return Err(MediaError("no audio".into()));
        }
        self.note(format!("open {}", ice_servers.len()));
        let (events, received) = unbounded_channel();
        *self.events.lock().unwrap() = Some(events);
        Ok((Box::new(FakePeer(self.clone())), received))
    }
}

struct FakePeer(Fake);

impl Drop for FakePeer {
    fn drop(&mut self) {
        self.0.note("closed");
    }
}

impl Media for FakePeer {
    fn offer(&self) -> LocalBoxFuture<'_, Result<String, MediaError>> {
        async { Ok("our offer".to_owned()) }.boxed_local()
    }
    fn accept(&self, answer: String) -> LocalBoxFuture<'_, Result<(), MediaError>> {
        self.0.note(format!("accept {answer}"));
        self.0.says(MediaEvent::Candidate(Candidate {
            candidate: "candidate:ours".into(),
            mid: "0".into(),
            index: 0,
        }));
        self.0.says(MediaEvent::Connected);
        async { Ok(()) }.boxed_local()
    }
    fn answer(&self, offer: String) -> LocalBoxFuture<'_, Result<String, MediaError>> {
        self.0
            .note(format!("answer {}", offer.replace("\r\n", "|")));
        async { Ok("our answer".to_owned()) }.boxed_local()
    }
    fn add_candidate(&self, candidate: Candidate) -> LocalBoxFuture<'_, Result<(), MediaError>> {
        self.0.note(format!("candidate {}", candidate.candidate));
        async { Ok(()) }.boxed_local()
    }
    fn set_muted(&self, muted: bool) {
        self.0.note(format!("muted {muted}"));
    }
    fn set_audio(&self, _audio: &Audio) {
        self.0.note("audio");
    }
    fn tend(&self) -> LocalBoxFuture<'_, ()> {
        async {}.boxed_local()
    }
    fn loudness(&self) -> LocalBoxFuture<'_, Option<Loudness>> {
        let mut voice = self.0.voice.lock().unwrap();
        voice.seconds += 0.2;
        if self.0.talks.load(Ordering::Relaxed) {
            voice.microphone += 0.01;
        }
        let voice = *voice;
        self.0.looks.fetch_add(1, Ordering::Relaxed);
        async move { Some(voice) }.boxed_local()
    }
}

/// What the plugin's REST API answers.
#[derive(Clone)]
struct Rest {
    version: Option<&'static str>,
    call: Value,
}

impl Default for Rest {
    fn default() -> Self {
        Self {
            version: Some("1.9.2"),
            call: json!({"id": "call1", "start_at": 5, "host_id": "ben", "owner_id": "ben",
            "sessions": [
                {"session_id": "s1", "user_id": "ada", "unmuted": false},
                {"session_id": "s2", "user_id": "ben", "unmuted": true}
            ]}),
        }
    }
}

struct Server {
    client: Client,
    rest: Arc<Mutex<Rest>>,
    /// WebSockets, with the query they were opened with.
    sockets: UnboundedReceiver<(Socket, String)>,
}

struct Socket {
    stream: WebSocketStream<TcpStream>,
    seq: i64,
}

impl Server {
    async fn start(rest: Rest) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let rest = Arc::new(Mutex::new(rest));
        let (opened, sockets) = unbounded_channel();
        let answers = rest.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let (opened, answers) = (opened.clone(), answers.clone());
                tokio::spawn(async move { serve(stream, &opened, &answers).await });
            }
        });
        Self {
            client: Client::new(url).unwrap().with_token("token"),
            rest,
            sockets,
        }
    }

    async fn socket(&mut self) -> (Socket, String) {
        within(self.sockets.recv()).await.unwrap()
    }

    fn join(&self, media: &Fake, call_id: Option<&str>) -> (CallHandle, Updates) {
        let options = Options {
            client: self.client.clone(),
            channel_id: CHANNEL.into(),
            call_id: call_id.map(Into::into),
            thread_id: String::new(),
            muted: true,
            audio: Audio::Synthetic,
        };
        let media = media.clone();
        let (handle, updates) =
            start_with(options, move || Some(Box::new(media) as Box<_>), quick());
        (handle, Updates(updates))
    }
}

async fn serve(
    mut stream: TcpStream,
    opened: &UnboundedSender<(Socket, String)>,
    rest: &Mutex<Rest>,
) {
    let mut head = [0u8; 4096];
    let mut length = 0;
    while !head[..length].ends_with(b"\r\n\r\n") {
        length = stream.peek(&mut head).await.unwrap();
        if length == 0 {
            return;
        }
    }
    let head = String::from_utf8_lossy(&head[..length]).into_owned();
    let path = head.split(' ').nth(1).unwrap().to_owned();
    if path.contains("/websocket") {
        let stream = tokio_tungstenite::accept_async(stream).await.unwrap();
        let _ = opened.send((Socket { stream, seq: 0 }, path));
        return;
    }
    let mut sink = vec![0; length];
    stream.read_exact(&mut sink).await.unwrap();
    let rest = rest.lock().unwrap().clone();
    let body = match path.split('?').next().unwrap().rsplit('/').next().unwrap() {
        _ if rest.version.is_none() => None,
        "version" => Some(json!({"version": rest.version})),
        "config" => Some(json!({"ICEServersConfigs": [{"urls": ["stun:stun.example.com"]}]})),
        CHANNEL => Some(json!({"channel_id": CHANNEL, "call": rest.call})),
        other => panic!("asked for {other}"),
    };
    let (status, body) = match body {
        Some(body) => ("200 OK", body.to_string()),
        None => ("404 Not Found", "{}".to_owned()),
    };
    let answer = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(answer.as_bytes()).await.unwrap();
}

async fn within<F: Future>(future: F) -> F::Output {
    tokio::time::timeout(Duration::from_secs(5), future)
        .await
        .expect("took too long")
}

impl Socket {
    async fn send(&mut self, value: Value) {
        let _ = self.stream.send(Message::text(value.to_string())).await;
    }

    /// Greets the client, whose challenge may come before or after.
    async fn hello(&mut self, connection: &str) {
        self.event(
            "hello",
            json!({"connection_id": connection, "server_version": "10.5"}),
        )
        .await;
    }

    async fn event(&mut self, name: &str, data: Value) {
        let event = json!({"event": name, "data": data, "seq": self.seq,
            "broadcast": {"channel_id": CHANNEL}});
        self.seq += 1;
        self.send(event).await;
    }

    async fn calls(&mut self, kind: &str, data: Value) {
        self.event(&format!("{CALLS_PREFIX}{kind}"), data).await;
    }

    /// The client's next request to the plugin, as its kind and data. A
    /// session description comes as its type and text.
    async fn asked(&mut self) -> (String, Value) {
        loop {
            match within(self.stream.next()).await.unwrap().unwrap() {
                Message::Text(text) => {
                    let request: Value = serde_json::from_str(&text).unwrap();
                    self.send(json!({"status": "OK", "seq_reply": request["seq"]}))
                        .await;
                    let action = request["action"].as_str().unwrap();
                    if let Some(kind) = action.strip_prefix(CALLS_PREFIX) {
                        return (kind.to_owned(), request["data"].clone());
                    }
                }
                Message::Binary(frame) => {
                    // The zlib stream is the last thing in the frame.
                    let at = frame
                        .windows(2)
                        .position(|two| two == [0x78, 0xda])
                        .unwrap();
                    let (kind, sdp) = signal::unpack(&frame[at..]).unwrap();
                    return ("sdp".into(), json!([kind, sdp]));
                }
                _ => {}
            }
        }
    }

    async fn expect(&mut self, kind: &str) -> Value {
        let (asked, data) = self.asked().await;
        assert_eq!(asked, kind, "{data}");
        data
    }

    /// Takes a client through joining to being connected.
    async fn accept(&mut self, connection: &str) {
        self.hello(connection).await;
        assert_eq!(self.expect("join").await["channelID"], CHANNEL);
        self.calls("join", json!({"connID": connection})).await;
        assert_eq!(self.expect("sdp").await, json!(["offer", "our offer"]));
        self.signal(connection, json!({"type": "answer", "sdp": "their answer"}))
            .await;
        let ice = self.expect("ice").await;
        let ice: Value = serde_json::from_str(ice["data"].as_str().unwrap()).unwrap();
        assert_eq!(ice["candidate"], "candidate:ours");
        self.expect("mute").await;
    }

    async fn signal(&mut self, connection: &str, signal: Value) {
        self.calls(
            "signal",
            json!({"connID": connection, "data": signal.to_string()}),
        )
        .await;
    }
}

struct Updates(async_channel::Receiver<Update>);

impl Updates {
    async fn until(&self, mut is: impl FnMut(&Call) -> bool) -> Call {
        loop {
            match within(self.0.recv()).await.unwrap() {
                Update::Call(call) if is(&call) => return call,
                Update::Call(_) | Update::TalkingMuted => {}
                Update::Ended(end) => panic!("ended early: {end:?}"),
            }
        }
    }

    /// How often the user was heard talking while muted, for this long.
    async fn talking_muted(&self, wait: u64) -> usize {
        let mut heard = 0;
        let _ = tokio::time::timeout(Duration::from_millis(wait), async {
            while let Ok(update) = self.0.recv().await {
                heard += usize::from(update == Update::TalkingMuted);
            }
        })
        .await;
        heard
    }

    async fn end(&self) -> End {
        loop {
            if let Update::Ended(end) = within(self.0.recv()).await.unwrap() {
                assert!(self.0.recv().await.is_err(), "nothing follows the end");
                return end;
            }
        }
    }
}

fn connected(call: &Call) -> bool {
    call.phase == Phase::Connected && call.participants.len() == 2
}

#[tokio::test]
async fn a_call_is_joined_talked_in_and_left() {
    let mut server = Server::start(Rest::default()).await;
    let media = Fake::default();
    let (handle, updates) = server.join(&media, Some("call1"));
    let (mut socket, _) = server.socket().await;
    socket.accept("s1").await;

    let call = updates.until(connected).await;
    assert_eq!((call.call_id.as_str(), call.started_at), ("call1", 5));
    assert_eq!(call.participants[0].user_id, "ben", "the host comes first");
    assert!(call.participants[1].here && call.participants[1].muted);

    // Someone's audio is added: the server offers, and is answered.
    socket
        .signal("s1", json!({"type": "offer", "sdp": "v=0\r\nm=audio\r\n"}))
        .await;
    assert_eq!(socket.expect("sdp").await, json!(["answer", "our answer"]));
    // One for another connection is not ours to answer.
    socket
        .signal("s2", json!({"type": "offer", "sdp": "other"}))
        .await;

    socket
        .calls(
            "user_voice_on",
            json!({"session_id": "s2", "userID": "ben"}),
        )
        .await;
    updates.until(|call| call.participants[0].talking).await;
    socket
        .calls(
            "user_screen_on",
            json!({"channelID": CHANNEL, "session_id": "s2", "userID": "ben"}),
        )
        .await;
    updates.until(|call| call.participants[0].sharing).await;

    handle.set_muted(false);
    socket.expect("unmute").await;
    assert!(!updates.until(|call| !call.muted).await.participants[1].muted);
    handle.set_audio(Audio::System);

    handle.leave();
    socket.expect("leave").await;
    assert_eq!(updates.end().await, End::Left);
    assert_eq!(
        media.noted(),
        [
            "open 1",
            "muted true",
            "accept their answer",
            "answer v=0|a=ice-lite|m=audio|",
            "muted false",
            "audio",
            "closed"
        ]
    );
}

#[tokio::test]
async fn the_host_can_mute_remove_and_end() {
    for (event, data, end) in [
        ("call_end", json!({}), End::Over),
        ("host_removed", json!({"session_id": "s1"}), End::Removed),
    ] {
        let mut server = Server::start(Rest::default()).await;
        let media = Fake::default();
        let (handle, updates) = server.join(&media, None);
        let (mut socket, _) = server.socket().await;
        socket.accept("s1").await;
        updates.until(connected).await;
        handle.set_muted(false);
        socket.expect("unmute").await;

        socket.calls("host_mute", json!({"session_id": "s2"})).await;
        socket.calls("host_mute", json!({"session_id": "s1"})).await;
        socket.expect("mute").await;
        updates.until(|call| call.muted).await;

        socket.calls(event, data).await;
        assert_eq!(updates.end().await, end);
        assert_eq!(media.noted().last().unwrap(), "closed");
    }
}

#[tokio::test]
async fn a_dropped_socket_carries_the_session_on() {
    let mut server = Server::start(Rest::default()).await;
    let media = Fake::default();
    let (handle, updates) = server.join(&media, None);
    let (mut socket, _) = server.socket().await;
    socket.accept("s1").await;
    updates.until(connected).await;

    drop(socket);
    updates
        .until(|call| call.phase == Phase::Reconnecting)
        .await;
    // Muting works at once, whatever the network does.
    handle.set_muted(false);
    let (mut socket, query) = server.socket().await;
    assert!(query.contains("connection_id=s1"), "{query}");
    // The server could not resume, so the connection has a new id.
    socket.hello("s1-again").await;
    let mut asked = [socket.asked().await, socket.asked().await];
    asked.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(asked[0].0, "reconnect");
    assert_eq!(
        asked[0].1,
        json!({"channelID": CHANNEL, "originalConnID": "s1", "prevConnID": "s1"})
    );
    assert_eq!(asked[1].0, "unmute");
    updates.until(connected).await;
    // Signals still reach it, and the audio was never closed.
    socket
        .signal("s1-again", json!({"type": "offer", "sdp": "m"}))
        .await;
    socket.expect("sdp").await;
    assert!(!media.noted().contains(&"closed".to_owned()));
    drop(handle);
    socket.expect("leave").await;
    assert_eq!(updates.end().await, End::Left);
}

#[tokio::test]
async fn a_lost_call_is_joined_again_while_it_goes_on() {
    let mut server = Server::start(Rest::default()).await;
    let media = Fake::default();
    let (_handle, updates) = server.join(&media, None);
    let (mut socket, _) = server.socket().await;
    socket.accept("s1").await;
    updates.until(connected).await;

    media.says(MediaEvent::Failed);
    socket.expect("leave").await;
    updates
        .until(|call| call.phase == Phase::Reconnecting)
        .await;
    let (mut socket, query) = server.socket().await;
    assert!(!query.contains("connection_id"), "a new session: {query}");
    socket.accept("s1").await;
    updates.until(connected).await;

    // Over by the next time: it must not be started anew.
    server.rest.lock().unwrap().call = Value::Null;
    media.says(MediaEvent::Failed);
    socket.expect("leave").await;
    assert_eq!(updates.end().await, End::Over);
}

#[tokio::test]
async fn a_server_that_stays_away_ends_the_call_as_lost() {
    let mut server = Server::start(Rest::default()).await;
    let media = Fake::default();
    let (_handle, updates) = server.join(&media, None);
    let (mut socket, _) = server.socket().await;
    socket.accept("s1").await;
    updates.until(connected).await;
    // Every new connection is dropped at once.
    server.sockets.close();
    drop(socket);
    assert_eq!(updates.end().await, End::Lost);
    assert_eq!(media.noted().last().unwrap(), "closed");
}

#[tokio::test]
async fn joining_fails_for_what_it_is() {
    // The call is over: joining would start another.
    let server = Server::start(Rest {
        call: Value::Null,
        ..Rest::default()
    })
    .await;
    let media = Fake::default();
    let (_handle, updates) = server.join(&media, Some("call1"));
    assert_eq!(updates.end().await, End::Over);

    // No Calls, and a Calls of another kind.
    for version in [None, Some("2.0.1")] {
        let server = Server::start(Rest {
            version,
            ..Rest::default()
        })
        .await;
        let (_handle, updates) = server.join(&media, None);
        assert_eq!(updates.end().await, End::Unsupported);
    }
    assert!(media.noted().is_empty(), "no audio was opened");

    // The server says no.
    let mut server = Server::start(Rest::default()).await;
    let (_handle, updates) = server.join(&media, None);
    let (mut socket, _) = server.socket().await;
    socket.hello("s1").await;
    socket.expect("join").await;
    socket
        .calls(
            "error",
            json!({"connID": "s1", "data": "calls are not enabled"}),
        )
        .await;
    assert_eq!(
        updates.end().await,
        End::Refused("calls are not enabled".into())
    );

    // No audio.
    let mut server = Server::start(Rest::default()).await;
    let broken = Fake {
        fails: true,
        ..Fake::default()
    };
    let (_handle, updates) = server.join(&broken, None);
    assert_eq!(updates.end().await, End::Audio);
    // Joining would have started a call, and rung for it.
    assert!(server.sockets.try_recv().is_err());

    // Nobody answers.
    let mut server = Server::start(Rest::default()).await;
    let (_handle, updates) = server.join(&media, None);
    let (mut socket, _) = server.socket().await;
    socket.hello("s1").await;
    assert_eq!(updates.end().await, End::Unreachable);
}

#[tokio::test]
async fn without_a_microphone_the_user_listens() {
    let mut server = Server::start(Rest::default()).await;
    let media = Fake::default();
    let (handle, updates) = server.join(&media, None);
    let (mut socket, _) = server.socket().await;
    socket.accept("s1").await;
    updates.until(connected).await;
    handle.set_muted(false);
    socket.expect("unmute").await;
    media.says(MediaEvent::Microphone(Microphone::Missing));
    let call = updates.until(|call| call.muted).await;
    assert_eq!(call.microphone, Microphone::Missing);
    assert_eq!(call.phase, Phase::Connected);
    socket.expect("mute").await;
}

#[tokio::test]
async fn talking_while_muted_is_said_now_and_then_and_sent_never() {
    let mut server = Server::start(Rest::default()).await;
    let media = Fake::default();
    let (handle, updates) = server.join(&media, None);
    let (mut socket, _) = server.socket().await;
    socket.accept("s1").await;
    updates.until(connected).await;
    assert_eq!(updates.talking_muted(100).await, 0, "a quiet room");

    media.talks.store(true, Ordering::Relaxed);
    assert_eq!(updates.talking_muted(250).await, 1);
    assert_eq!(updates.talking_muted(350).await, 1, "again after a while");

    // The microphone stayed off, and the server heard nothing of it.
    assert!(!media.noted().contains(&"muted false".to_owned()));
    let asked = tokio::time::timeout(Duration::from_millis(50), socket.asked()).await;
    assert!(asked.is_err(), "{asked:?}");

    // Unmuted, nobody listens for it.
    handle.set_muted(false);
    socket.expect("unmute").await;
    let looks = media.looks.load(Ordering::Relaxed);
    assert_eq!(updates.talking_muted(500).await, 0);
    assert_eq!(media.looks.load(Ordering::Relaxed), looks);
}
