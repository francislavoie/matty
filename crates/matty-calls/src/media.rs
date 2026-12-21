//! One WebRTC peer connection with the user's voice on it, and the audio
//! devices.

use std::fmt;

use futures_util::future::LocalBoxFuture;
use matty_api::models::CallsIceServer;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::{call::Microphone, signal::Candidate, speech::Loudness};

#[cfg(feature = "webrtc")]
mod webrtc;

/// Where a call's audio comes from and goes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Audio {
    /// The system's devices.
    #[default]
    System,
    /// Chosen devices, by [`Device::id`]. A device that is not there is
    /// replaced by the system's default; `None` is that default.
    Chosen {
        /// The microphone.
        microphone: Option<String>,
        /// The speakers.
        speaker: Option<String>,
    },
    /// A tone in bursts goes out, and what arrives is heard by nobody: for
    /// tests, which must never open a real device.
    Synthetic,
}

/// An audio device.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Device {
    /// What to remember it by.
    pub id: String,
    /// What to call it.
    pub name: String,
}

/// The computer's audio devices.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Devices {
    /// What records.
    pub microphones: Vec<Device>,
    /// What plays.
    pub speakers: Vec<Device>,
}

/// Why the devices could not be listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceError {
    /// The system's audio could not be reached.
    Unavailable,
    /// This build has no media engine.
    Unsupported,
}

/// Lists the audio devices. It blocks for as long as the system takes, so
/// call it away from the UI, and it opens none of them.
pub fn devices() -> Result<Devices, DeviceError> {
    #[cfg(feature = "webrtc")]
    return webrtc::devices();
    #[cfg(not(feature = "webrtc"))]
    Err(DeviceError::Unsupported)
}

/// What went wrong in the media engine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MediaError(pub(crate) String);

impl fmt::Display for MediaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for MediaError {}

/// What a peer connection says while it runs.
#[cfg_attr(not(feature = "webrtc"), allow(dead_code))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MediaEvent {
    /// An ICE candidate for the server.
    Candidate(Candidate),
    /// Audio can flow.
    Connected,
    /// The connection stopped answering. It may recover by itself.
    Interrupted,
    /// The connection is gone for good.
    Failed,
    /// The microphone's state changed.
    Microphone(Microphone),
}

/// One peer connection.
pub(crate) trait Media {
    /// Makes and applies the first offer.
    fn offer(&self) -> LocalBoxFuture<'_, Result<String, MediaError>>;
    /// Applies the server's answer to [`Media::offer`].
    fn accept(&self, answer: String) -> LocalBoxFuture<'_, Result<(), MediaError>>;
    /// Applies an offer from the server and answers it.
    fn answer(&self, offer: String) -> LocalBoxFuture<'_, Result<String, MediaError>>;
    /// Adds a candidate of the server's.
    fn add_candidate(&self, candidate: Candidate) -> LocalBoxFuture<'_, Result<(), MediaError>>;
    /// Switches the microphone. Muted, no audio of the user's is sent.
    fn set_muted(&self, muted: bool);
    /// Moves to other devices.
    fn set_audio(&self, audio: &Audio);
    /// Called every few seconds in a call: keeps the data channel alive and
    /// looks at whether the microphone works.
    fn tend(&self) -> LocalBoxFuture<'_, ()>;
    /// How loud the call was so far, the microphone also while muted.
    fn loudness(&self) -> LocalBoxFuture<'_, Option<Loudness>>;
}

/// Opens peer connections. The media ends, and the devices close, when the
/// [`Media`] is dropped.
pub(crate) trait MediaFactory: Send {
    /// A new peer connection with the microphone on it, muted.
    fn open(
        &self,
        ice_servers: &[CallsIceServer],
        audio: &Audio,
    ) -> Result<(Box<dyn Media>, UnboundedReceiver<MediaEvent>), MediaError>;
}

/// The media engine this build has.
pub(crate) fn engine() -> Option<Box<dyn MediaFactory>> {
    #[cfg(feature = "webrtc")]
    return Some(Box::new(webrtc::Engine));
    #[cfg(not(feature = "webrtc"))]
    None
}
