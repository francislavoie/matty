//! Mattermost Calls, audio only: joining a call, its signalling, its media
//! and who is in it. Plain Rust: this crate must never depend on GPUI, and
//! it is not part of the web build.
//!
//! [`start`] joins a call on a thread of its own and hands back a
//! [`CallHandle`] and a stream of [`Update`]s. Everything a call needs (the
//! thread, its WebSocket, the media engine's threads, the audio devices)
//! starts there and is gone once [`Update::Ended`] arrives, so an app with
//! no call runs none of it.
//!
//! The layers, from the top:
//!
//! - `session`: one call from the user's side. It keeps the
//!   [`Call`] the app draws, and joins again when a call's connection is
//!   lost for good.
//! - `transport`: how one connection to a call works. Calls 1.x is `v1`;
//!   Calls 2.x (LiveKit) will be another.
//! - `media`: one WebRTC peer connection with the microphone and speakers,
//!   by libwebrtc with the `webrtc` feature and by a fake in tests.
//!
//! `speech` tells whether a muted user talks, for the app to say so.
//!
//! The Calls plugin, `rtcd` and `calls-common` are AGPL. This crate follows
//! the protocol's observable behaviour (wire captures against the
//! development server) and the Apache-2.0 mobile app, and takes nothing from
//! those sources. Keep it that way: docs/calls.md has the protocol notes.

mod call;
mod media;
mod session;
mod signal;
mod speech;
#[cfg(test)]
mod tests;
mod transport;
mod v1;

pub use call::{Call, End, Microphone, Participant, Phase};
pub use media::{Audio, Device, DeviceError, Devices, devices};
pub use session::{CallHandle, Options, Update, start};

/// This build can join calls: it has the `webrtc` feature.
pub const AVAILABLE: bool = cfg!(feature = "webrtc");
