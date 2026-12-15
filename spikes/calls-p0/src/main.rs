//! Calls P0 spike: join a Mattermost Calls v1 call in a DM from Rust, on
//! LiveKit's `libwebrtc` crate (Google's libwebrtc, prebuilt).
//!
//! Signs in to the local dev server, opens the DM with the peer, joins the
//! call over a call-only WebSocket, and drives a raw libwebrtc
//! `PeerConnection` with the Calls v1 signalling: the client's offer, the
//! `calls-dc` DataChannel, trickled ICE, and the server's renegotiation
//! offers. It sends a tone or a WAV file through a `NativeAudioSource`, writes
//! each remote track to a WAV file from a `NativeAudioStream`, mutes and
//! unmutes, and leaves. With `--devices` it uses libwebrtc's platform audio
//! device module instead, with its echo cancellation, noise suppression and
//! gain control. Everything it sees goes to stderr as a timestamped log.
//!
//! Throwaway spike code, not Matty app code; see README.md.
//!
//! The Calls plugin, rtcd and calls-common are AGPL: this code was written
//! from the protocol's observable behaviour, the Apache-2.0 mobile client and
//! wire captures, never by copying or translating their code.

#![allow(missing_docs)]

mod api;
mod audio;
mod signal;

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::{SinkExt as _, StreamExt as _};
use libwebrtc::audio_source::native::NativeAudioSource;
use libwebrtc::audio_stream::native::NativeAudioStream;
use libwebrtc::peer_connection::TrackEvent;
use libwebrtc::peer_connection_factory::native::PeerConnectionFactoryExt as _;
use libwebrtc::prelude::*;
use libwebrtc::stats::RtcStats;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;

use crate::audio::Source;
use crate::signal::PREFIX;

pub type Res<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

macro_rules! log {
    ($($arg:tt)*) => {{
        let t = START.get_or_init(Instant::now).elapsed().as_secs_f64();
        eprintln!("[{t:8.3}] {}", format!($($arg)*));
    }};
}

const USAGE: &str = "\
usage:
  spike-calls-p0 call [options]       join the DM call with --peer
  spike-calls-p0 tone OUT.wav [HZ] [SECONDS]
                                      write a bursty test tone (for Chromium's fake mic)
  spike-calls-p0 analyze FILE.wav     RMS, peak and dominant frequency

call options:
  --server URL       default http://localhost:8065 (the dev server only)
  --login NAME       default spike
  --password PW      default Password1!
  --peer NAME        the DM partner, default browser
  --input tone|FILE  what to send: a 660 Hz tone in bursts (default) or a WAV file
  --hz HZ            tone frequency, default 660
  --out FILE         where to write the received audio, default received.wav
  --seconds S        stay connected this long, default 20
  --mute-at S        mute this many seconds after connecting, default 12
  --unmute-at S      unmute again, default 15
  --devices          the real microphone and speakers, through libwebrtc's audio
                     device module with echo cancellation (use headphones anyway)

debugging (environment):
  SPIKE_WEBRTC_LOG=warn|info|debug|trace   libwebrtc's own log
  SPIKE_DUMP_SDP=1                         print every session description (has IPs and ICE secrets)
  SPIKE_TRICKLE=all|none|ADDR              which local candidates to signal
  SPIKE_KEEP_LOOPBACK=1                    use the SFU's 127.0.0.1 candidate too
  SPIKE_NO_ICE_ROLE_FIX=1                  don't mark server offers ICE-lite (shows the ICE role bug)";

struct Options {
    server: String,
    login: String,
    password: String,
    peer: String,
    input: String,
    hz: f32,
    out: PathBuf,
    seconds: f64,
    mute_at: f64,
    unmute_at: f64,
    devices: bool,
}

impl Options {
    fn parse(args: &[String]) -> Res<Self> {
        let mut o = Self {
            server: "http://localhost:8065".into(),
            login: "spike".into(),
            password: "Password1!".into(),
            peer: "browser".into(),
            input: "tone".into(),
            hz: 660.0,
            out: "received.wav".into(),
            seconds: 20.0,
            mute_at: 12.0,
            unmute_at: 15.0,
            devices: false,
        };
        let mut it = args.iter();
        while let Some(arg) = it.next() {
            let mut value = || it.next().cloned().ok_or(format!("{arg} needs a value"));
            match arg.as_str() {
                "--server" => o.server = value()?,
                "--login" => o.login = value()?,
                "--password" => o.password = value()?,
                "--peer" => o.peer = value()?,
                "--input" => o.input = value()?,
                "--hz" => o.hz = value()?.parse()?,
                "--out" => o.out = value()?.into(),
                "--seconds" => o.seconds = value()?.parse()?,
                "--mute-at" => o.mute_at = value()?.parse()?,
                "--unmute-at" => o.unmute_at = value()?.parse()?,
                "--devices" => o.devices = true,
                _ => return Err(format!("unknown option {arg}\n{USAGE}").into()),
            }
        }
        let host = url_host(&o.server);
        if !matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]") {
            return Err(format!(
                "{host} is not the local dev server; this spike only talks to localhost"
            )
            .into());
        }
        Ok(o)
    }
}

fn url_host(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    let authority = rest.split('/').next().unwrap_or(rest);
    match authority.rsplit_once(':') {
        Some((host, port)) if port.chars().all(|c| c.is_ascii_digit()) => host.to_owned(),
        _ => authority.to_owned(),
    }
}

/// libwebrtc's own log lines, at the level in `SPIKE_WEBRTC_LOG` (error,
/// warn, info, debug, trace), on stderr. Off by default.
struct WebrtcLog(log::LevelFilter);

impl log::Log for WebrtcLog {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= self.0
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            log!("[{} {}] {}", record.level(), record.target(), record.args());
        }
    }

    fn flush(&self) {}
}

fn main() {
    START.get_or_init(Instant::now);
    if let Some(level) = std::env::var("SPIKE_WEBRTC_LOG")
        .ok()
        .and_then(|l| l.parse::<log::LevelFilter>().ok())
    {
        let logger: &'static WebrtcLog = Box::leak(Box::new(WebrtcLog(level)));
        if log::set_logger(logger).is_ok() {
            log::set_max_level(level);
        }
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        // libwebrtc's own threads do the media work; the runtime only runs
        // signalling, timers and the audio push.
        Some("call") => Options::parse(&args[1..]).and_then(|o| {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?
                .block_on(call(o))
        }),
        Some("tone") => tone(&args[1..]),
        Some("analyze") => analyze(&args[1..]),
        _ => Err(USAGE.into()),
    };
    if let Err(e) = result {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn tone(args: &[String]) -> Res<()> {
    let out = args.first().ok_or(USAGE)?;
    let hz: f32 = args.get(1).map_or(Ok(440.0), |s| s.parse())?;
    let seconds: f32 = args.get(2).map_or(Ok(10.0), |s| s.parse())?;
    let samples = audio::Tone::new(hz).render((seconds * audio::RATE as f32) as usize);
    audio::write_wav(out.as_ref(), &samples)?;
    eprintln!("wrote {out}: {hz} Hz in 400/300 ms bursts, {seconds} s, 48 kHz mono");
    Ok(())
}

fn analyze(args: &[String]) -> Res<()> {
    let path = args.first().ok_or(USAGE)?;
    let samples: Vec<i16> = hound::WavReader::open(path)?
        .samples::<i16>()
        .collect::<Result<_, _>>()?;
    eprintln!("{path}: {}", audio::analyze(&samples));
    Ok(())
}

/// What libwebrtc's callbacks report, brought into the call loop. They run
/// on libwebrtc's signalling thread.
enum RtcEvent {
    Candidate {
        candidate: String,
        mid: String,
        index: i32,
    },
    IceState(IceConnectionState),
    PeerState(PeerConnectionState),
    Signaling(SignalingState),
    Track(TrackEvent),
    ChannelState(DataChannelState),
    ChannelMessage(Vec<u8>),
}

/// What the timeline does, relative to the moment the peer connects.
#[derive(Clone, Copy, Debug)]
enum Step {
    Unmute,
    Mute,
    Leave,
}

#[derive(Default)]
struct Timings {
    join_sent: Option<Instant>,
    join_ack: Option<Instant>,
    offer_sent: Option<Instant>,
    answer: Option<Instant>,
    ice_connected: Option<Instant>,
    peer_connected: Option<Instant>,
    first_track: Option<Instant>,
}

/// One remote audio track, filled by a task reading its `NativeAudioStream`.
struct Received {
    track_id: String,
    samples: Arc<Mutex<Vec<i16>>>,
    frames: Arc<Mutex<u64>>,
}

struct Call {
    api: api::Api,
    channel_id: String,
    users: HashMap<String, String>,
    ws: tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    ws_out: Vec<Message>,
    seq: i64,
    conn_id: Option<String>,
    factory: PeerConnectionFactory,
    pc: Option<PeerConnection>,
    events_tx: mpsc::UnboundedSender<RtcEvent>,
    events: mpsc::UnboundedReceiver<RtcEvent>,
    dc: Option<DataChannel>,
    voice: RtcAudioTrack,
    received: Vec<Received>,
    voice_events: Vec<String>,
    timings: Timings,
    steps: Vec<(f64, Step)>,
    left: bool,
}

async fn call(o: Options) -> Res<()> {
    let (api, me) = api::Api::login(&o.server, &o.login, &o.password).await?;
    let my_id = me["id"].as_str().ok_or("no user id")?.to_owned();
    log!("signed in as {} ({my_id})", o.login);
    let peer = api
        .get(&format!("/api/v4/users/username/{}", o.peer))
        .await?;
    let peer_id = peer["id"].as_str().ok_or("no peer id")?.to_owned();
    let dm = api
        .post("/api/v4/channels/direct", json!([my_id, peer_id]))
        .await?;
    let channel_id = dm["id"].as_str().ok_or("no channel id")?.to_owned();
    log!("DM with {} is {channel_id}", o.peer);

    let version = api.get("/plugins/com.mattermost.calls/version").await?;
    log!("GET /version: {version}");
    let config = api.get("/plugins/com.mattermost.calls/config").await?;
    log!("GET /config: {config}");
    let state = api
        .get(&format!(
            "/plugins/com.mattermost.calls/{channel_id}?mobilev2=true"
        ))
        .await;
    log!("GET /{{channel}} before joining: {}", show(&state));

    let started = Instant::now();
    let factory = PeerConnectionFactory::default();
    log!(
        "peer connection factory up in {:.0} ms",
        started.elapsed().as_secs_f64() * 1e3
    );

    // The microphone track: libwebrtc's device module, or frames we push.
    let (voice, pusher) = if o.devices {
        if !factory.acquire_platform_adm() {
            return Err("libwebrtc could not open the platform audio device module".into());
        }
        factory.set_adm_recording_enabled(true);
        factory.set_adm_playout_enabled(true);
        log!(
            "real devices: {} recording, {} playout; built-in AEC available: {}",
            factory.recording_devices(),
            factory.playout_devices(),
            factory.builtin_aec_is_available()
        );
        // The device track's source has echo cancellation, noise
        // suppression and gain control on (libwebrtc's audio processing).
        (factory.create_device_audio_track("voice"), None)
    } else {
        let source: Box<dyn Source> = if o.input == "tone" {
            log!("sending a {} Hz tone in 400/300 ms bursts", o.hz);
            Box::new(audio::Tone::new(o.hz))
        } else {
            log!("sending {}", o.input);
            Box::new(audio::WavFile::open(o.input.as_ref())?)
        };
        // A synthetic signal needs no processing.
        let native = NativeAudioSource::new(AudioSourceOptions::default(), audio::RATE, 1, 0);
        let track = factory.create_audio_track("voice", native.clone());
        (track, Some((native, source)))
    };
    // Start muted: a disabled track sends silence, which the SFU drops
    // anyway once the session is muted.
    voice.set_enabled(false);
    if let Some((native, source)) = pusher {
        tokio::spawn(push_audio(native, source));
    }

    let ws_url = format!("{}/api/v4/websocket", o.server.replacen("http", "ws", 1));
    let mut request = ws_url.as_str().into_client_request()?;
    request
        .headers_mut()
        .insert("Authorization", format!("Bearer {}", api.token).parse()?);
    let (ws, _) = tokio_tungstenite::connect_async(request).await?;
    log!("call WebSocket open");

    let mut users = HashMap::new();
    users.insert(my_id, o.login.clone());
    users.insert(peer_id, o.peer.clone());

    let mut steps = vec![
        (1.0, Step::Unmute),
        (o.mute_at, Step::Mute),
        (o.unmute_at, Step::Unmute),
        (o.seconds, Step::Leave),
    ];
    steps.sort_by(|a, b| a.0.total_cmp(&b.0));

    let (events_tx, events) = mpsc::unbounded_channel();
    let mut call = Call {
        api,
        channel_id,
        users,
        ws,
        ws_out: Vec::new(),
        seq: 1,
        conn_id: None,
        factory,
        pc: None,
        events_tx,
        events,
        dc: None,
        voice,
        received: Vec::new(),
        voice_events: Vec::new(),
        timings: Timings::default(),
        steps,
        left: false,
    };
    let result = call.run(Duration::from_secs_f64(o.seconds + 30.0)).await;
    if let Err(e) = &result {
        log!("call loop ended with an error: {e}");
    }
    if let Some(pc) = &call.pc {
        pc.close();
    }
    if o.devices {
        call.factory.release_platform_adm();
    }
    call.report(&o.out)?;
    result
}

/// Pushes 10 ms frames into the native source in real time. libwebrtc
/// encodes Opus and computes the RFC 6464 audio level from them.
async fn push_audio(native: NativeAudioSource, mut source: Box<dyn Source>) {
    let mut frame = [0i16; audio::FRAME];
    let mut tick = tokio::time::interval(Duration::from_millis(10));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Burst);
    let mut half = 0usize;
    loop {
        tick.tick().await;
        if half == 0 {
            source.fill(&mut frame);
        }
        let ten_ms = &frame[half * 480..(half + 1) * 480];
        half = 1 - half;
        let audio = AudioFrame {
            data: Cow::Borrowed(ten_ms),
            sample_rate: audio::RATE,
            num_channels: 1,
            samples_per_channel: 480,
        };
        if let Err(e) = native.capture_frame(&audio).await {
            log!("capture_frame: {e:?}");
            return;
        }
    }
}

fn show(v: &Res<Value>) -> String {
    match v {
        Ok(v) => v.to_string(),
        Err(e) => format!("error: {e}"),
    }
}

fn since_join(t: &Timings, now: Instant) -> String {
    t.join_sent.map_or(String::new(), |j| {
        format!(" {:.0} ms after join", (now - j).as_secs_f64() * 1e3)
    })
}

impl Call {
    fn label(&self, user_id: &str) -> String {
        self.users
            .get(user_id)
            .cloned()
            .unwrap_or_else(|| user_id.to_owned())
    }

    fn send(&mut self, kind: &str, data: Value) {
        let seq = self.seq;
        self.seq += 1;
        log!("-> {kind} {data}");
        self.ws_out.push(signal::text_request(seq, kind, data));
    }

    async fn flush(&mut self) -> Res<()> {
        for m in std::mem::take(&mut self.ws_out) {
            self.ws.send(m).await?;
        }
        Ok(())
    }

    async fn run(&mut self, limit: Duration) -> Res<()> {
        let deadline = tokio::time::Instant::now() + limit;
        let mut stats = tokio::time::interval(Duration::from_secs(5));
        let mut steps = tokio::time::interval(Duration::from_millis(100));
        loop {
            self.flush().await?;
            if self.left {
                return Ok(());
            }
            tokio::select! {
                m = self.ws.next() => match m {
                    Some(Ok(Message::Text(text))) => self.on_ws(&text).await?,
                    Some(Ok(Message::Close(frame))) => {
                        return Err(format!("WebSocket closed: {frame:?}").into())
                    }
                    Some(Ok(_)) => {}
                    Some(Err(e)) => return Err(e.into()),
                    None => return Err("WebSocket ended".into()),
                },
                Some(event) = self.events.recv() => self.on_rtc(event),
                _ = stats.tick() => self.log_stats().await,
                _ = steps.tick() => self.run_steps().await?,
                _ = tokio::time::sleep_until(deadline) => return Err("timed out".into()),
            }
        }
    }

    fn on_rtc(&mut self, event: RtcEvent) {
        let now = Instant::now();
        match event {
            RtcEvent::Candidate {
                candidate,
                mid,
                index,
            } => {
                // SPIKE_TRICKLE: "all" (default), "none", or an address:
                // only the candidates on that address.
                match std::env::var("SPIKE_TRICKLE").as_deref() {
                    Ok("none") => return,
                    Ok(addr) if addr != "all" && !candidate.contains(&format!(" {addr} ")) => {
                        return;
                    }
                    _ => {}
                }
                let ice = json!({ "candidate": candidate, "sdpMid": mid, "sdpMLineIndex": index });
                self.send("ice", json!({ "data": ice.to_string() }));
            }
            RtcEvent::IceState(state) => {
                log!("ICE state {state:?}");
                if matches!(
                    state,
                    IceConnectionState::Connected | IceConnectionState::Completed
                ) && self.timings.ice_connected.is_none()
                {
                    self.timings.ice_connected = Some(now);
                    log!("ICE connected{}", since_join(&self.timings, now));
                }
            }
            RtcEvent::PeerState(state) => {
                log!("peer connection state {state:?}");
                if state == PeerConnectionState::Connected && self.timings.peer_connected.is_none()
                {
                    self.timings.peer_connected = Some(now);
                    log!(
                        "peer connected (ICE + DTLS){}",
                        since_join(&self.timings, now)
                    );
                }
            }
            RtcEvent::Signaling(state) => log!("signaling state {state:?}"),
            RtcEvent::Track(event) => self.on_track(event, now),
            RtcEvent::ChannelState(state) => {
                log!("DataChannel calls-dc {state:?}");
                if state == DataChannelState::Open {
                    self.ping_dc();
                }
            }
            RtcEvent::ChannelMessage(bytes) => {
                log!("DataChannel <- {}", signal::dc::describe(&bytes));
            }
        }
    }

    fn on_track(&mut self, event: TrackEvent, now: Instant) {
        let MediaStreamTrack::Audio(track) = event.track else {
            log!("ignoring a video track");
            return;
        };
        let track_id = track.id();
        log!(
            "remote track {track_id} (streams {:?})",
            event.streams.iter().map(|s| s.id()).collect::<Vec<_>>()
        );
        if self.timings.first_track.is_none() {
            self.timings.first_track = Some(now);
        }
        let samples = Arc::new(Mutex::new(Vec::new()));
        let frames = Arc::new(Mutex::new(0u64));
        let mut stream = NativeAudioStream::new(track, audio::RATE as i32, 1);
        let (sink, count, id) = (samples.clone(), frames.clone(), track_id.clone());
        tokio::spawn(async move {
            let mut first = true;
            while let Some(frame) = stream.next().await {
                if first {
                    first = false;
                    log!(
                        "first audio from {id}: {} Hz, {} channel(s), {} samples per frame",
                        frame.sample_rate,
                        frame.num_channels,
                        frame.samples_per_channel
                    );
                }
                if let (Ok(mut s), Ok(mut c)) = (sink.lock(), count.lock()) {
                    s.extend_from_slice(&frame.data);
                    *c += 1;
                }
            }
        });
        self.received.push(Received {
            track_id,
            samples,
            frames,
        });
    }

    async fn on_ws(&mut self, text: &str) -> Res<()> {
        let msg: Value = serde_json::from_str(text)?;
        if let Some(reply) = msg.get("seq_reply") {
            if msg["status"] != "OK" {
                log!("<- reply to {reply}: {msg}");
            }
            return Ok(());
        }
        let event = msg["event"].as_str().unwrap_or_default();
        let data = &msg["data"];
        if event == "hello" {
            let id = data["connection_id"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            log!(
                "<- hello: connection {id}, server {}",
                data["server_version"]
            );
            if self.conn_id.is_none() {
                self.conn_id = Some(id);
                self.timings.join_sent = Some(Instant::now());
                self.send(
                    "join",
                    json!({ "channelID": self.channel_id, "av1Support": false, "dcSignaling": false }),
                );
            }
            return Ok(());
        }
        let Some(kind) = event.strip_prefix(PREFIX) else {
            return Ok(());
        };
        let ours = data["connID"].as_str() == self.conn_id.as_deref();
        match kind {
            "join" if ours => {
                self.timings.join_ack = Some(Instant::now());
                log!("<- join accepted");
                self.start_rtc().await?;
            }
            "signal" if ours => {
                self.on_signal(data["data"].as_str().unwrap_or_default())
                    .await?
            }
            "error" if ours => log!("<- error: {}", data["data"]),
            "user_voice_on" | "user_voice_off" => {
                let who = self.label(data["userID"].as_str().unwrap_or_default());
                let line = format!("{kind} {who}");
                log!("<- {line}");
                let t = START.get_or_init(Instant::now).elapsed().as_secs_f64();
                self.voice_events.push(format!("{t:.1}s {line}"));
            }
            "user_muted" | "user_unmuted" | "user_joined" | "user_left" => {
                let id = data["userID"]
                    .as_str()
                    .or(data["user_id"].as_str())
                    .unwrap_or_default();
                log!(
                    "<- {kind} {} session {}",
                    self.label(id),
                    data["session_id"]
                );
            }
            _ => log!("<- {kind} {data}"),
        }
        Ok(())
    }

    /// After the server accepts the join: the peer connection with the voice
    /// track (one send/receive audio m-line) and the `calls-dc`
    /// DataChannel, and the client's offer.
    async fn start_rtc(&mut self) -> Res<()> {
        // No ICE servers: the config's ICEServersConfigs is empty on the
        // dev server, and the SFU's host candidate is reachable. Gather
        // once: continual gathering keeps adding pairs on a machine with
        // many interfaces (here, dozens of Docker bridges).
        let mut config = RtcConfiguration::default();
        config.continual_gathering_policy = ContinualGatheringPolicy::GatherOnce;
        let pc = self.factory.create_peer_connection(config)?;
        let tx = self.events_tx.clone();
        pc.on_ice_candidate(Some(Box::new(move |c: IceCandidate| {
            let _ = tx.send(RtcEvent::Candidate {
                candidate: c.candidate(),
                mid: c.sdp_mid(),
                index: c.sdp_mline_index(),
            });
        })));
        let tx = self.events_tx.clone();
        pc.on_ice_connection_state_change(Some(Box::new(move |s| {
            let _ = tx.send(RtcEvent::IceState(s));
        })));
        let tx = self.events_tx.clone();
        pc.on_connection_state_change(Some(Box::new(move |s| {
            let _ = tx.send(RtcEvent::PeerState(s));
        })));
        let tx = self.events_tx.clone();
        pc.on_signaling_state_change(Some(Box::new(move |s| {
            let _ = tx.send(RtcEvent::Signaling(s));
        })));
        let tx = self.events_tx.clone();
        pc.on_track(Some(Box::new(move |e| {
            let _ = tx.send(RtcEvent::Track(e));
        })));
        // The server drives renegotiation; nothing to do when libwebrtc
        // says it is needed (it does, for the first offer).
        pc.on_negotiation_needed(Some(Box::new(|_| {})));

        pc.add_track(
            MediaStreamTrack::Audio(self.voice.clone()),
            &["matty-spike"],
        )?;
        let dc = pc.create_data_channel("calls-dc", DataChannelInit::default())?;
        let tx = self.events_tx.clone();
        dc.on_state_change(Some(Box::new(move |s| {
            let _ = tx.send(RtcEvent::ChannelState(s));
        })));
        let tx = self.events_tx.clone();
        dc.on_message(Some(Box::new(move |b: DataBuffer| {
            let _ = tx.send(RtcEvent::ChannelMessage(b.data.to_vec()));
        })));
        self.dc = Some(dc);

        // LiveKit's default OfferOptions set the legacy offerToReceiveAudio
        // to false (a publisher's offer), which turns every audio
        // transceiver send-only for good: the answer to the server's
        // renegotiation would then refuse the other participant's audio.
        let options = OfferOptions {
            offer_to_receive_audio: None,
            offer_to_receive_video: None,
            ..OfferOptions::default()
        };
        let offer = pc.create_offer(options).await?;
        pc.set_local_description(offer.clone()).await?;
        self.send_description("offer", &offer.to_string())?;
        self.timings.offer_sent = Some(Instant::now());
        self.pc = Some(pc);
        Ok(())
    }

    fn send_description(&mut self, kind: &str, sdp: &str) -> Res<()> {
        // The same filter as for trickled candidates (SPIKE_TRICKLE).
        let filtered;
        let sdp = match std::env::var("SPIKE_TRICKLE").as_deref() {
            Ok(addr) if addr != "all" => {
                filtered = sdp
                    .split("\r\n")
                    .filter(|l| {
                        !l.starts_with("a=candidate:")
                            || (addr != "none" && l.contains(&format!(" {addr} ")))
                    })
                    .collect::<Vec<_>>()
                    .join("\r\n");
                filtered.as_str()
            }
            _ => sdp,
        };
        let description = json!({ "type": kind, "sdp": sdp }).to_string();
        let seq = self.seq;
        self.seq += 1;
        let (frame, size) = signal::sdp_request(seq, &description)?;
        log!(
            "-> sdp ({kind}): {} bytes of JSON, {size} bytes as zlib in a msgpack binary frame: {}",
            description.len(),
            sdp_summary(sdp)
        );
        self.ws_out.push(frame);
        dump_sdp(&format!("local {kind}"), sdp);
        Ok(())
    }

    async fn on_signal(&mut self, payload: &str) -> Res<()> {
        let msg: Value = serde_json::from_str(payload)?;
        let Some(pc) = &self.pc else {
            return Ok(());
        };
        match msg["type"].as_str().unwrap_or_default() {
            "answer" => {
                let sdp = msg["sdp"].as_str().unwrap_or_default();
                log!(
                    "<- signal answer ({} bytes): {}",
                    sdp.len(),
                    sdp_summary(sdp)
                );
                dump_sdp("remote answer", sdp);
                let answer = SessionDescription::parse(sdp, SdpType::Answer)?;
                pc.set_remote_description(answer).await?;
                self.timings.answer = Some(Instant::now());
            }
            "offer" => {
                let sdp = msg["sdp"].as_str().unwrap_or_default();
                log!(
                    "<- signal offer (renegotiation, {} bytes): {}",
                    sdp.len(),
                    sdp_summary(sdp)
                );
                // The server is the impolite peer, and the spike never
                // offers after the first exchange, so there is no glare to
                // roll back.
                dump_sdp("remote offer", sdp);
                let marked;
                let sdp = if std::env::var_os("SPIKE_NO_ICE_ROLE_FIX").is_none() {
                    marked = keep_ice_role(sdp);
                    marked.as_str()
                } else {
                    sdp
                };
                let offer = SessionDescription::parse(sdp, SdpType::Offer)?;
                pc.set_remote_description(offer).await?;
                let answer = pc.create_answer(AnswerOptions::default()).await?;
                pc.set_local_description(answer.clone()).await?;
                self.send_description("answer", &answer.to_string())?;
            }
            "candidate" => {
                let c = &msg["candidate"];
                let line = c["candidate"].as_str().unwrap_or_default();
                if line.is_empty() {
                    log!("<- signal end of candidates");
                    return Ok(());
                }
                log!("<- signal candidate {line}");
                // The SFU also offers its container's loopback address, which
                // only ever reaches a client on the same host, and through
                // Docker's proxy at that.
                if line.contains(" 127.0.0.1 ") && std::env::var_os("SPIKE_KEEP_LOOPBACK").is_none()
                {
                    log!("   skipped: loopback");
                    return Ok(());
                }
                let mid = c["sdpMid"].as_str().unwrap_or("0");
                let index = c["sdpMLineIndex"].as_i64().unwrap_or(0) as i32;
                match IceCandidate::parse(mid, index, line) {
                    Ok(candidate) => {
                        if let Err(e) = pc.add_ice_candidate(candidate).await {
                            log!("   add_ice_candidate: {e:?}");
                        }
                    }
                    Err(e) => log!("   unparsed candidate: {e:?}"),
                }
            }
            other => log!("<- signal of unknown type {other}: {payload}"),
        }
        Ok(())
    }

    fn ping_dc(&self) {
        if let Some(dc) = &self.dc
            && dc.send(&signal::dc::encode(signal::dc::PING), true).is_ok()
        {
            log!("DataChannel -> Ping");
        }
    }

    async fn log_stats(&mut self) {
        let Some(pc) = &self.pc else {
            return;
        };
        self.ping_dc();
        let Ok(stats) = pc.get_stats().await else {
            return;
        };
        let mut candidates = HashMap::new();
        for s in &stats {
            match s {
                RtcStats::LocalCandidate(c) => {
                    let c2 = &c.local_candidate;
                    candidates.insert(
                        c.rtc.id.clone(),
                        format!("{}/{}:{}", c2.protocol, c2.address, c2.port),
                    );
                }
                RtcStats::RemoteCandidate(c) => {
                    let c2 = &c.remote_candidate;
                    candidates.insert(
                        c.rtc.id.clone(),
                        format!("{}/{}:{}", c2.protocol, c2.address, c2.port),
                    );
                }
                _ => {}
            }
        }
        let name = |id: &str| candidates.get(id).cloned().unwrap_or_else(|| id.to_owned());
        for s in stats {
            match s {
                RtcStats::OutboundRtp(o) if o.stream.kind == "audio" => log!(
                    "outbound audio mid {}: {} packets, {} bytes, target {:.0} bit/s",
                    o.outbound.mid,
                    o.sent.packets_sent,
                    o.sent.bytes_sent,
                    o.outbound.target_bitrate
                ),
                RtcStats::InboundRtp(i) if i.stream.kind == "audio" => log!(
                    "inbound audio mid {} ({}): {} packets, {} lost, jitter {:.3} s, level {:.3}, concealed {} of {} samples",
                    i.inbound.mid,
                    i.inbound.track_identifier,
                    i.received.packets_received,
                    i.received.packets_lost,
                    i.received.jitter,
                    i.inbound.audio_level,
                    i.inbound.concealed_samples,
                    i.inbound.total_samples_received
                ),
                RtcStats::MediaSource(m) if m.source.kind == "audio" => log!(
                    "audio source level {:.3}, {:.1} s captured",
                    m.audio.audio_level,
                    m.audio.total_samples_duration
                ),
                RtcStats::CandidatePair(p)
                    if p.candidate_pair.bytes_sent + p.candidate_pair.bytes_received > 0 =>
                {
                    let c = &p.candidate_pair;
                    log!(
                        "candidate pair {} -> {}: {:?}{}, rtt {:.1} ms, {} B sent, {} B received",
                        name(&c.local_candidate_id),
                        name(&c.remote_candidate_id),
                        c.state,
                        if c.nominated { " nominated" } else { "" },
                        c.current_round_trip_time * 1e3,
                        c.bytes_sent,
                        c.bytes_received
                    )
                }
                _ => {}
            }
        }
    }

    async fn run_steps(&mut self) -> Res<()> {
        let Some(connected) = self.timings.peer_connected else {
            return Ok(());
        };
        let since = connected.elapsed().as_secs_f64();
        while let Some(&(at, step)) = self.steps.first() {
            if since < at {
                break;
            }
            self.steps.remove(0);
            log!("step at +{at:.1} s: {step:?}");
            match step {
                Step::Unmute => {
                    self.voice.set_enabled(true);
                    self.send("unmute", json!({}));
                }
                Step::Mute => {
                    self.voice.set_enabled(false);
                    self.send("mute", json!({}));
                }
                Step::Leave => self.leave().await?,
            }
        }
        Ok(())
    }

    async fn leave(&mut self) -> Res<()> {
        let state = self
            .api
            .get(&format!(
                "/plugins/com.mattermost.calls/{}?mobilev2=true",
                self.channel_id
            ))
            .await;
        log!("GET /{{channel}} in the call: {}", show(&state));
        self.log_stats().await;
        self.voice.set_enabled(false);
        self.send("leave", json!({}));
        self.flush().await?;
        // Read what the server sends back for a moment (user_left, call_end).
        let until = tokio::time::Instant::now() + Duration::from_millis(1500);
        while let Ok(Some(Ok(m))) = tokio::time::timeout_at(until, self.ws.next()).await {
            if let Message::Text(text) = m {
                self.on_ws(&text).await?;
            }
        }
        if let Some(pc) = &self.pc {
            pc.close();
        }
        self.ws.close(None).await.ok();
        log!("left: peer connection and call WebSocket closed");
        self.left = true;
        Ok(())
    }

    fn report(&self, out: &std::path::Path) -> Res<()> {
        let t = &self.timings;
        let ms = |a: Option<Instant>, b: Option<Instant>| match (a, b) {
            (Some(a), Some(b)) => format!("{:.0} ms", (b - a).as_secs_f64() * 1e3),
            _ => "-".into(),
        };
        log!("== summary ==");
        log!("join -> join accepted: {}", ms(t.join_sent, t.join_ack));
        log!("join -> offer sent: {}", ms(t.join_sent, t.offer_sent));
        log!("join -> answer: {}", ms(t.join_sent, t.answer));
        log!(
            "join -> ICE connected: {}",
            ms(t.join_sent, t.ice_connected)
        );
        log!(
            "join -> peer connected (DTLS): {}",
            ms(t.join_sent, t.peer_connected)
        );
        log!(
            "join -> first remote track: {}",
            ms(t.join_sent, t.first_track)
        );
        log!("voice events: {:?}", self.voice_events);
        for (i, r) in self.received.iter().enumerate() {
            let samples = r.samples.lock().map(|s| s.clone()).unwrap_or_default();
            let frames = r.frames.lock().map(|f| *f).unwrap_or_default();
            log!("received track {}: {frames} frames", r.track_id);
            log!("  analysis: {}", audio::analyze(&samples));
            let path = if i == 0 {
                out.to_path_buf()
            } else {
                out.with_extension(format!("{i}.wav"))
            };
            audio::write_wav(&path, &samples)?;
            log!("  wrote {}", path.display());
        }
        if self.received.is_empty() {
            log!("received no audio track");
        }
        Ok(())
    }
}

/// Marks a server offer `a=ice-lite` so libwebrtc keeps the ICE role it has.
///
/// libwebrtc m150 (LiveKit's build, and Chromium of the same age) sets its
/// ICE role from the type of every local description it applies while it is
/// still controlling: answering the SFU's renegotiation offer turns it
/// controlled, although RFC 8445 §6.1.1 fixes the role for the whole ICE
/// session (fixed upstream since). The SFU (pion) is controlled too, and pion
/// silently drops binding requests from a peer in the same role instead of
/// answering 487, so libwebrtc's checks go unanswered and the pair turns
/// unwritable about 5 s later. With the remote side marked ICE-lite,
/// libwebrtc's role rules make the full-ICE answerer controlling again as the
/// answer is applied (`DetermineIceRole`). Pion stays controlled, as it always
/// is with a client that offered first, so nothing else changes.
fn keep_ice_role(sdp: &str) -> String {
    if sdp.contains("a=ice-lite") {
        return sdp.to_owned();
    }
    let mut out = String::with_capacity(sdp.len() + 14);
    let mut inserted = false;
    for line in sdp.split_inclusive('\n') {
        out.push_str(line);
        if !inserted && line.starts_with("t=") {
            out.push_str("a=ice-lite\r\n");
            inserted = true;
        }
    }
    out
}

/// The whole description on stderr when `SPIKE_DUMP_SDP` is set. It holds
/// addresses and ICE credentials, so never by default.
fn dump_sdp(what: &str, sdp: &str) {
    if std::env::var_os("SPIKE_DUMP_SDP").is_some() {
        eprintln!("----- {what}\n{}-----", sdp.replace("\r\n", "\n"));
    }
}

/// A one-line summary of a session description: m-lines with direction and
/// mid, the audio-level extension, the codecs, candidates.
fn sdp_summary(sdp: &str) -> String {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut candidates = 0;
    for line in sdp.lines() {
        if let Some(m) = line.strip_prefix("m=") {
            if !current.is_empty() {
                parts.push(std::mem::take(&mut current));
            }
            current = m.split(' ').next().unwrap_or_default().to_owned();
        } else if let Some(mid) = line.strip_prefix("a=mid:") {
            current.push_str(&format!(" mid={mid}"));
        } else if matches!(
            line,
            "a=sendrecv" | "a=sendonly" | "a=recvonly" | "a=inactive"
        ) {
            current.push_str(&format!(" {}", &line[2..]));
        } else if line.starts_with("a=extmap:") && line.contains("ssrc-audio-level") {
            current.push_str(" +audio-level");
        } else if let Some(rtpmap) = line.strip_prefix("a=rtpmap:")
            && rtpmap.to_ascii_lowercase().contains("opus")
        {
            current.push_str(&format!(" {rtpmap}"));
        } else if line.starts_with("a=candidate:") {
            candidates += 1;
        } else if let Some(msid) = line.strip_prefix("a=msid:") {
            current.push_str(&format!(" msid={msid}"));
        }
    }
    if !current.is_empty() {
        parts.push(current);
    }
    format!("{} ({candidates} candidates)", parts.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_localhost_is_accepted() {
        assert_eq!(url_host("http://localhost:8065"), "localhost");
        assert_eq!(url_host("https://chat.example.com/"), "chat.example.com");
        let args = |s: &str| vec!["--server".to_owned(), s.to_owned()];
        assert!(Options::parse(&args("http://localhost:8065")).is_ok());
        assert!(Options::parse(&args("https://chat.example.com")).is_err());
    }

    #[test]
    fn server_offers_are_marked_ice_lite_once() {
        let sdp = "v=0\r\no=- 1 2 IN IP4 0.0.0.0\r\ns=-\r\nt=0 0\r\na=group:BUNDLE 0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\n";
        let marked = keep_ice_role(sdp);
        assert_eq!(
            marked,
            "v=0\r\no=- 1 2 IN IP4 0.0.0.0\r\ns=-\r\nt=0 0\r\na=ice-lite\r\na=group:BUNDLE 0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\n"
        );
        assert_eq!(keep_ice_role(&marked), marked);
    }

    #[test]
    fn sdp_summary_lists_m_lines() {
        let sdp = "v=0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\na=mid:0\r\na=extmap:1 urn:ietf:params:rtp-hdrext:ssrc-audio-level\r\na=sendrecv\r\na=rtpmap:111 opus/48000/2\r\na=msid:s1 voice_abc_123\r\na=candidate:1 1 udp 1 192.0.2.1 9 typ host\r\nm=application 9 UDP/DTLS/SCTP webrtc-datachannel\r\na=mid:1\r\n";
        assert_eq!(
            sdp_summary(sdp),
            "audio mid=0 +audio-level sendrecv 111 opus/48000/2 msid=s1 voice_abc_123; application mid=1 (1 candidates)"
        );
    }
}
