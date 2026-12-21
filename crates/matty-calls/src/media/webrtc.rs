//! libwebrtc, through LiveKit's crates.

use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    f32::consts::TAU,
    time::Duration,
};

use futures_util::{FutureExt as _, future::LocalBoxFuture};
use libwebrtc::{
    audio_frame::AudioFrame,
    audio_source::{AudioSourceOptions, native::NativeAudioSource},
    audio_track::RtcAudioTrack,
    data_channel::{DataChannel, DataChannelInit},
    ice_candidate::IceCandidate,
    media_stream_track::MediaStreamTrack,
    peer_connection::{AnswerOptions, OfferOptions, PeerConnection, PeerConnectionState},
    peer_connection_factory::{
        ContinualGatheringPolicy, IceServer, PeerConnectionFactory, RtcConfiguration,
        native::PeerConnectionFactoryExt as _,
    },
    session_description::{SdpType, SessionDescription},
    stats::RtcStats,
};
use matty_api::models::CallsIceServer;
use tokio::{
    sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    task::AbortHandle,
};

use super::{Audio, Device, DeviceError, Devices, Media, MediaError, MediaEvent, MediaFactory};
use crate::{
    call::Microphone,
    signal::{Candidate, DATA_CHANNEL},
    speech::Loudness,
};

/// The type of a ping on the data channel, a msgpack `uint8`.
const PING: [u8; 2] = [0xcc, 1];

/// An unmuted microphone this many looks in a row without a single sound,
/// not even noise, is one the system keeps from the app.
const SILENT_LOOKS: u32 = 2;

fn failed(error: impl std::fmt::Debug) -> MediaError {
    MediaError(format!("{error:?}"))
}

/// Lists the devices without opening one.
pub(super) fn devices() -> Result<Devices, DeviceError> {
    let factory = PeerConnectionFactory::default();
    if !factory.acquire_platform_adm() {
        return Err(DeviceError::Unavailable);
    }
    let only = |listed: Vec<(u16, Device)>| listed.into_iter().map(|(_, device)| device).collect();
    let found = Devices {
        microphones: only(microphones(&factory)),
        speakers: only(speakers(&factory)),
    };
    factory.release_platform_adm();
    Ok(found)
}

fn microphones(factory: &PeerConnectionFactory) -> Vec<(u16, Device)> {
    listed(factory.recording_devices(), |index| Device {
        id: factory.recording_device_guid(index),
        name: factory.recording_device_name(index),
    })
}

fn speakers(factory: &PeerConnectionFactory) -> Vec<(u16, Device)> {
    listed(factory.playout_devices(), |index| Device {
        id: factory.playout_device_guid(index),
        name: factory.playout_device_name(index),
    })
}

/// The devices with where libwebrtc has them.
fn listed(count: i16, at: impl Fn(u16) -> Device) -> Vec<(u16, Device)> {
    let mut devices: Vec<(u16, Device)> = Vec::new();
    for index in 0..u16::try_from(count).unwrap_or(0) {
        let mut device = at(index);
        // PulseAudio and macOS put the default first, under a name of its
        // own; "System default" stands for it.
        let first = device.name.to_lowercase();
        if index == 0 && (first.starts_with("default: ") || first.starts_with("default (")) {
            continue;
        }
        // Where the system has no ids this is the device's place in the
        // list, which is another device's after one is unplugged.
        if device.id.is_empty() || device.id.starts_with("index:") {
            device.id.clone_from(&device.name);
        }
        if !device.id.is_empty() && !devices.iter().any(|(_, other)| other.id == device.id) {
            devices.push((index, device));
        }
    }
    devices
}

/// Makes a factory, with its threads, for each connection.
pub(super) struct Engine;

impl MediaFactory for Engine {
    fn open(
        &self,
        ice_servers: &[CallsIceServer],
        audio: &Audio,
    ) -> Result<(Box<dyn Media>, UnboundedReceiver<MediaEvent>), MediaError> {
        let (events, received) = unbounded_channel();
        let peer = Peer::open(ice_servers, audio, events)?;
        Ok((Box::new(peer), received))
    }
}

struct Peer {
    // Dropped in this order: the connection before what it uses.
    connection: PeerConnection,
    channel: DataChannel,
    voice: RtcAudioTrack,
    factory: PeerConnectionFactory,
    events: UnboundedSender<MediaEvent>,
    /// The system's devices are open.
    platform: bool,
    /// Sends the synthetic tone.
    tone: Option<AbortHandle>,
    muted: Cell<bool>,
    microphone: Cell<Microphone>,
    /// Looks in a row at a silent microphone, and its energy at the last.
    silent: Cell<u32>,
    energy: Cell<f64>,
    audio: RefCell<Audio>,
}

impl Peer {
    fn open(
        ice_servers: &[CallsIceServer],
        audio: &Audio,
        events: UnboundedSender<MediaEvent>,
    ) -> Result<Self, MediaError> {
        let factory = PeerConnectionFactory::default();
        let platform = *audio != Audio::Synthetic;
        let mut tone = None;
        let mut microphone = Microphone::Ready;
        let voice = if platform {
            if !factory.acquire_platform_adm() {
                return Err(MediaError("the system's audio could not be reached".into()));
            }
            choose(&factory, audio);
            // Before the track exists: libwebrtc starts recording once, and
            // starting it with recording off is remembered as off.
            if factory.recording_devices() > 0 {
                factory.set_adm_recording_enabled(true);
            } else {
                microphone = Microphone::Missing;
            }
            factory.set_adm_playout_enabled(true);
            factory.create_device_audio_track("voice")
        } else {
            let source = NativeAudioSource::new(AudioSourceOptions::default(), RATE, 1, 0);
            tone = Some(tokio::task::spawn(send_tone(source.clone())).abort_handle());
            factory.create_audio_track("voice", source)
        };
        voice.set_enabled(false);

        let opened = connect(&factory, ice_servers, &voice, &events);
        let (connection, channel) = match opened {
            Ok(opened) => opened,
            Err(error) => {
                if let Some(tone) = tone {
                    tone.abort();
                }
                if platform {
                    factory.release_platform_adm();
                }
                return Err(error);
            }
        };
        if microphone == Microphone::Missing {
            let _ = events.send(MediaEvent::Microphone(microphone));
        }
        Ok(Self {
            connection,
            channel,
            voice,
            factory,
            events,
            platform,
            tone,
            muted: Cell::new(true),
            microphone: Cell::new(microphone),
            silent: Cell::new(0),
            energy: Cell::new(0.0),
            audio: RefCell::new(audio.clone()),
        })
    }

    fn set_microphone(&self, state: Microphone) {
        if self.microphone.replace(state) != state {
            let _ = self.events.send(MediaEvent::Microphone(state));
        }
    }

    /// Looks at what the microphone gave since the last look.
    async fn look(&self) {
        let Ok(stats) = self.connection.get_stats().await else {
            return;
        };
        let mut energy = None;
        for stat in &stats {
            match stat {
                RtcStats::MediaSource(source) if source.source.kind == "audio" => {
                    energy = Some(source.audio.total_audio_energy);
                }
                RtcStats::InboundRtp(inbound) if inbound.stream.kind == "audio" => {
                    tracing::debug!(
                        track = %inbound.inbound.track_identifier,
                        level = inbound.inbound.audio_level,
                        energy = inbound.inbound.total_audio_energy,
                        packets = inbound.received.packets_received,
                        "heard"
                    );
                }
                _ => {}
            }
        }
        let before = self.energy.replace(energy.unwrap_or_default());
        if self.muted.get() || self.microphone.get() == Microphone::Missing {
            self.silent.set(0);
            return;
        }
        if energy.is_some_and(|energy| energy > before) {
            self.silent.set(0);
            self.set_microphone(Microphone::Ready);
        } else {
            self.silent.set(self.silent.get() + 1);
            if self.silent.get() >= SILENT_LOOKS {
                self.set_microphone(Microphone::Blocked);
            }
        }
    }
}

impl Drop for Peer {
    fn drop(&mut self) {
        self.voice.set_enabled(false);
        self.connection.close();
        if let Some(tone) = &self.tone {
            tone.abort();
        }
        if self.platform {
            self.factory.set_adm_recording_enabled(false);
            self.factory.set_adm_playout_enabled(false);
            self.factory.release_platform_adm();
        }
    }
}

/// Points the factory at the chosen devices. One that is not there leaves
/// the system's default.
fn choose(factory: &PeerConnectionFactory, audio: &Audio) {
    let Audio::Chosen {
        microphone,
        speaker,
    } = audio
    else {
        return;
    };
    let place = |id: &Option<String>, devices: Vec<(u16, Device)>| {
        let id = id.as_ref()?;
        let found = devices.into_iter().find(|(_, device)| device.id == *id);
        found.map(|(index, _)| index)
    };
    if let Some(index) = place(microphone, microphones(factory)) {
        factory.set_recording_device(index);
    }
    if let Some(index) = place(speaker, speakers(factory)) {
        factory.set_playout_device(index);
    }
}

fn connect(
    factory: &PeerConnectionFactory,
    ice_servers: &[CallsIceServer],
    voice: &RtcAudioTrack,
    events: &UnboundedSender<MediaEvent>,
) -> Result<(PeerConnection, DataChannel), MediaError> {
    let mut config = RtcConfiguration::default();
    config.ice_servers = ice_servers
        .iter()
        .filter(|server| !server.urls.is_empty())
        .map(|server| IceServer {
            urls: server.urls.clone(),
            username: server.username.clone(),
            password: server.credential.clone(),
        })
        .collect();
    // Gathering for as long as the call lasts adds a pair for every network
    // interface that comes and goes, such as containers'.
    config.continual_gathering_policy = ContinualGatheringPolicy::GatherOnce;
    let connection = factory.create_peer_connection(config).map_err(failed)?;

    let tell = events.clone();
    connection.on_ice_candidate(Some(Box::new(move |candidate: IceCandidate| {
        let _ = tell.send(MediaEvent::Candidate(Candidate {
            candidate: candidate.candidate(),
            mid: candidate.sdp_mid(),
            index: candidate.sdp_mline_index(),
        }));
    })));
    let tell = events.clone();
    connection.on_connection_state_change(Some(Box::new(move |state| {
        let event = match state {
            PeerConnectionState::Connected => MediaEvent::Connected,
            PeerConnectionState::Disconnected => MediaEvent::Interrupted,
            PeerConnectionState::Failed => MediaEvent::Failed,
            _ => return,
        };
        let _ = tell.send(event);
    })));
    connection
        .add_track(MediaStreamTrack::Audio(voice.clone()), &["matty"])
        .map_err(failed)?;
    let channel = connection
        .create_data_channel(DATA_CHANNEL, DataChannelInit::default())
        .map_err(failed)?;
    Ok((connection, channel))
}

impl Media for Peer {
    fn offer(&self) -> LocalBoxFuture<'_, Result<String, MediaError>> {
        async {
            // LiveKit's defaults offer to send only, for good: the answer to
            // the server's later offers would refuse everyone's audio.
            let offer = self
                .connection
                .create_offer(OfferOptions {
                    offer_to_receive_audio: None,
                    offer_to_receive_video: None,
                    ..OfferOptions::default()
                })
                .await
                .map_err(failed)?;
            let sdp = offer.to_string();
            self.connection
                .set_local_description(offer)
                .await
                .map_err(failed)?;
            Ok(sdp)
        }
        .boxed_local()
    }

    fn accept(&self, answer: String) -> LocalBoxFuture<'_, Result<(), MediaError>> {
        async move {
            let answer = SessionDescription::parse(&answer, SdpType::Answer).map_err(failed)?;
            self.connection
                .set_remote_description(answer)
                .await
                .map_err(failed)
        }
        .boxed_local()
    }

    fn answer(&self, offer: String) -> LocalBoxFuture<'_, Result<String, MediaError>> {
        async move {
            let offer = SessionDescription::parse(&offer, SdpType::Offer).map_err(failed)?;
            self.connection
                .set_remote_description(offer)
                .await
                .map_err(failed)?;
            let answer = self
                .connection
                .create_answer(AnswerOptions::default())
                .await
                .map_err(failed)?;
            let sdp = answer.to_string();
            self.connection
                .set_local_description(answer)
                .await
                .map_err(failed)?;
            Ok(sdp)
        }
        .boxed_local()
    }

    fn add_candidate(&self, candidate: Candidate) -> LocalBoxFuture<'_, Result<(), MediaError>> {
        async move {
            let candidate =
                IceCandidate::parse(&candidate.mid, candidate.index, &candidate.candidate)
                    .map_err(failed)?;
            self.connection
                .add_ice_candidate(candidate)
                .await
                .map_err(failed)
        }
        .boxed_local()
    }

    fn set_muted(&self, muted: bool) {
        self.muted.set(muted);
        self.silent.set(0);
        // Off, libwebrtc sends silence whatever the microphone hears.
        self.voice.set_enabled(!muted);
    }

    fn set_audio(&self, audio: &Audio) {
        if !self.platform || *audio == Audio::Synthetic || *self.audio.borrow() == *audio {
            return;
        }
        *self.audio.borrow_mut() = audio.clone();
        let factory = &self.factory;
        // A device can only change while it is stopped.
        factory.stop_recording();
        factory.stop_playout();
        // What is not chosen goes back to the default.
        factory.set_recording_device(0);
        factory.set_playout_device(0);
        choose(factory, audio);
        factory.init_playout();
        factory.start_playout();
        if factory.recording_devices() > 0 {
            factory.set_adm_recording_enabled(true);
            factory.init_recording();
            factory.start_recording();
            self.silent.set(0);
            self.set_microphone(Microphone::Ready);
        } else {
            self.set_microphone(Microphone::Missing);
        }
    }

    fn tend(&self) -> LocalBoxFuture<'_, ()> {
        async {
            // Closed until it opens, a moment after the audio connects.
            let _ = self.channel.send(&PING, true);
            self.look().await;
        }
        .boxed_local()
    }

    fn loudness(&self) -> LocalBoxFuture<'_, Option<Loudness>> {
        async {
            let stats = self.connection.get_stats().await.ok()?;
            let mut heard = Loudness::default();
            for stat in &stats {
                match stat {
                    RtcStats::MediaSource(source) if source.source.kind == "audio" => {
                        heard.microphone = source.audio.total_audio_energy;
                        heard.seconds = source.audio.total_samples_duration;
                    }
                    RtcStats::InboundRtp(inbound) if inbound.stream.kind == "audio" => {
                        heard.others += inbound.inbound.total_audio_energy;
                    }
                    _ => {}
                }
            }
            Some(heard)
        }
        .boxed_local()
    }
}

const RATE: u32 = 48_000;
/// 10 ms, the only frame libwebrtc takes.
const FRAME: usize = 480;

/// A 440 Hz tone, 400 ms on and 300 ms off: the server hears talking in how
/// a voice's level changes, which a steady tone's does not.
async fn send_tone(source: NativeAudioSource) {
    let mut tick = tokio::time::interval(Duration::from_millis(10));
    let mut frame = [0i16; FRAME];
    let mut at = 0u32;
    loop {
        tick.tick().await;
        for sample in &mut frame {
            let in_burst = at % (RATE * 7 / 10);
            let on = in_burst < RATE * 4 / 10;
            let phase = TAU * 440.0 * (in_burst as f32) / RATE as f32;
            *sample = if on { (phase.sin() * 8000.0) as i16 } else { 0 };
            at = at.wrapping_add(1);
        }
        let audio = AudioFrame {
            data: Cow::Borrowed(&frame[..]),
            sample_rate: RATE,
            num_channels: 1,
            samples_per_channel: FRAME as u32,
        };
        if source.capture_frame(&audio).await.is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_without_ids_go_by_name_and_the_default_is_not_repeated() {
        let names = ["default: Desk", "Headset", "Desk"];
        let found = listed(3, |index| Device {
            id: format!("index:{index}"),
            name: names[usize::from(index)].into(),
        });
        let found: Vec<_> = found
            .iter()
            .map(|(index, device)| (*index, device.id.as_str()))
            .collect();
        assert_eq!(found, [(1, "Headset"), (2, "Desk")]);
        let found = listed(1, |_| Device {
            id: "{guid}".into(),
            name: "Default headset".into(),
        });
        assert_eq!(found[0].1.id, "{guid}");
        assert!(listed(-1, |_| Device::default()).is_empty());
    }

    type Opened = (Box<dyn Media>, UnboundedReceiver<MediaEvent>);

    /// Passes on what a connection says to the other, until it is quiet.
    async fn relay(from: &mut Opened, to: &Opened) {
        while let Ok(Some(event)) =
            tokio::time::timeout(Duration::from_millis(200), from.1.recv()).await
        {
            if let MediaEvent::Candidate(candidate) = event {
                to.0.add_candidate(candidate).await.unwrap();
            }
        }
    }

    /// What `peer` heard in a second.
    async fn heard(peer: &Opened) -> Loudness {
        let before = peer.0.loudness().await.unwrap();
        tokio::time::sleep(Duration::from_secs(1)).await;
        let after = peer.0.loudness().await.unwrap();
        Loudness {
            microphone: after.microphone - before.microphone,
            seconds: after.seconds - before.seconds,
            others: after.others - before.others,
        }
    }

    #[tokio::test]
    async fn a_muted_voice_is_measured_here_and_never_sent() {
        let mut ada = Engine.open(&[], &Audio::Synthetic).unwrap();
        let mut ben = Engine.open(&[], &Audio::Synthetic).unwrap();
        ada.0.set_muted(false);
        ben.0.set_muted(true);
        let offer = ada.0.offer().await.unwrap();
        let answer = ben.0.answer(offer).await.unwrap();
        ada.0.accept(answer).await.unwrap();
        relay(&mut ada, &ben).await;
        relay(&mut ben, &ada).await;
        tokio::time::sleep(Duration::from_secs(1)).await;

        let sound = heard(&ben).await;
        assert!(sound.others > 1e-3, "Ada's tone arrives: {sound:?}");
        ada.0.set_muted(true);
        // What was on its way arrives first.
        tokio::time::sleep(Duration::from_millis(500)).await;
        let (here, there) = (heard(&ada).await, heard(&ben).await);
        assert!(here.microphone > 1e-3 && here.seconds > 0.5, "{here:?}");
        assert!(there.others < 1e-9, "nothing of Ada's is sent: {there:?}");
    }
}
