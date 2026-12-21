//! How one connection to a call works, whatever the Calls version.

use futures_util::future::LocalBoxFuture;
use matty_api::models::CallEvent;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use crate::{
    call::{End, Microphone},
    media::Audio,
};

/// What the session asks of a running connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Ask {
    /// Switch the microphone.
    Mute(bool),
    /// Move to other devices.
    Audio(Audio),
    /// Leave the call and finish.
    Leave,
}

/// What a running connection tells the session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Tell {
    /// The server took the join; this connection's session is `session_id`.
    Joined {
        /// The session.
        session_id: String,
    },
    /// The user hears the call and can be heard.
    Connected,
    /// The media or the signalling dropped, and may come back.
    Interrupted,
    /// The call changed.
    Call(CallEvent),
    /// The microphone's state changed.
    Microphone(Microphone),
    /// The user talks, and is muted.
    TalkingMuted,
}

/// Why a connection finished.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    /// The call is over for the user.
    End(End),
    /// The connection is lost; joining again may work.
    Lost,
}

/// A running connection's ends of its two channels.
pub(crate) struct Link {
    pub(crate) asks: UnboundedReceiver<Ask>,
    pub(crate) tells: UnboundedSender<Tell>,
}

impl Link {
    pub(crate) fn tell(&self, tell: Tell) {
        // The session outlives what it runs.
        let _ = self.tells.send(tell);
    }
}

/// One way of joining a call.
pub(crate) trait Transport {
    /// Joins and stays until told to leave or the connection ends. Dropping
    /// the future closes everything at once.
    fn run(self: Box<Self>, link: Link) -> LocalBoxFuture<'static, Stop>;
}
