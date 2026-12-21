//! Mattermost Calls (the bundled `com.mattermost.calls` plugin): its
//! configuration, who is in a channel's call, and its WebSocket events.
//!
//! The plugin's server and web app are AGPL. These types follow what its
//! REST answers and events look like on the wire, and the Apache-2.0 mobile
//! app; nothing here is taken from the AGPL sources.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::null_as_default;

/// What the plugin's WebSocket events and requests start with.
pub const CALLS_PREFIX: &str = "custom_com.mattermost.calls_";

/// `GET version`: which Calls the server runs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct CallsVersion {
    /// The plugin's version, such as `1.9.2`.
    pub version: String,
}

impl CallsVersion {
    /// Calls 2 hands the media to a LiveKit server, which needs a transport
    /// of its own.
    pub fn uses_livekit(&self) -> bool {
        self.version
            .trim_start_matches('v')
            .split('.')
            .next()
            .and_then(|major| major.parse::<u32>().ok())
            .is_some_and(|major| major >= 2)
    }
}

/// A STUN or TURN server from the plugin's configuration.
#[derive(Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct CallsIceServer {
    /// `stun:` and `turn:` addresses.
    #[serde(deserialize_with = "null_as_default")]
    pub urls: Vec<String>,
    /// The TURN user, if any.
    #[serde(deserialize_with = "null_as_default")]
    pub username: String,
    /// The TURN password, if any.
    #[serde(deserialize_with = "null_as_default")]
    pub credential: String,
}

impl std::fmt::Debug for CallsIceServer {
    // Never shows the TURN credentials.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CallsIceServer")
            .field("urls", &self.urls)
            .finish_non_exhaustive()
    }
}

/// `GET config`: the settings a client needs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct CallsConfig {
    /// STUN and TURN servers.
    #[serde(rename = "ICEServersConfigs", deserialize_with = "null_as_default")]
    pub ice_servers: Vec<CallsIceServer>,
    /// `turn-credentials` hands out short-lived TURN servers to add.
    #[serde(rename = "NeedsTURNCredentials")]
    pub needs_turn_credentials: bool,
    /// Calls in direct and group messages ring.
    #[serde(rename = "EnableRinging")]
    pub enable_ringing: bool,
    /// Calls are on in channels that never chose. Off, the plugin is in its
    /// test mode, where only admins start calls.
    #[serde(rename = "DefaultEnabled")]
    pub default_enabled: bool,
    /// Calls work outside direct messages, which needs a license.
    #[serde(rename = "GroupCallsAllowed")]
    pub group_calls_allowed: bool,
    /// The most people in a call; 0 for no limit.
    #[serde(rename = "MaxCallParticipants")]
    pub max_participants: i64,
    /// The server can renegotiate over the DataChannel.
    #[serde(rename = "EnableDCSignaling")]
    pub enable_dc_signaling: bool,
}

/// One connection in a call. A person in the call on two devices has two.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct CallSession {
    /// The id of the WebSocket connection that joined.
    pub session_id: String,
    /// Whose connection it is.
    pub user_id: String,
    /// The microphone is on.
    pub unmuted: bool,
    /// When the hand went up, in milliseconds since the epoch; 0 while down.
    pub raised_hand: i64,
}

/// A call in progress.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct CallState {
    /// The call.
    pub id: String,
    /// Milliseconds since the epoch.
    pub start_at: i64,
    /// Who is in it.
    #[serde(deserialize_with = "null_as_default")]
    pub sessions: Vec<CallSession>,
    /// The thread its chat goes to.
    pub thread_id: String,
    /// The `custom_calls` post it shows as.
    pub post_id: String,
    /// Who started it.
    pub owner_id: String,
    /// Who hosts it now.
    pub host_id: String,
    /// The connection sharing its screen; empty while nobody does.
    pub screen_sharing_session_id: String,
    /// Who chose Ignore, by user id.
    #[serde(deserialize_with = "null_as_default")]
    pub dismissed_notification: HashMap<String, bool>,
}

/// `GET channels` and `GET {channel_id}`: a channel's call, if any.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct CallsChannel {
    /// The channel.
    pub channel_id: String,
    /// Whether calls are allowed in it, when someone chose; otherwise
    /// [`CallsConfig::default_enabled`] says.
    pub enabled: Option<bool>,
    /// The call in progress.
    pub call: Option<CallState>,
}

/// Something the plugin says over the WebSocket.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallEvent {
    /// `call_start`.
    Started {
        /// Where.
        channel_id: String,
        /// The call, with nobody in it yet.
        call: Box<CallState>,
    },
    /// `call_end`: the host ended it for everyone. A call everyone left
    /// ends without this.
    Ended {
        /// Where.
        channel_id: String,
    },
    /// `call_state`: the whole call, sent to a connection that joins.
    State {
        /// Where.
        channel_id: String,
        /// The call.
        call: Box<CallState>,
    },
    /// `user_joined`.
    Joined {
        /// Where.
        channel_id: String,
        /// The connection.
        session_id: String,
        /// Whose.
        user_id: String,
    },
    /// `user_left`.
    Left {
        /// Where.
        channel_id: String,
        /// The connection.
        session_id: String,
        /// Whose.
        user_id: String,
    },
    /// `user_muted` and `user_unmuted`.
    Muted {
        /// The connection.
        session_id: String,
        /// The microphone went off.
        muted: bool,
    },
    /// `user_voice_on` and `user_voice_off`.
    Voice {
        /// The connection.
        session_id: String,
        /// They are talking.
        talking: bool,
    },
    /// `user_screen_on` and `user_screen_off`.
    Screen {
        /// Where.
        channel_id: String,
        /// The connection.
        session_id: String,
        /// It shares its screen.
        sharing: bool,
    },
    /// `user_raise_hand` and `user_unraise_hand`.
    Hand {
        /// The connection.
        session_id: String,
        /// When the hand went up; 0 once down.
        raised_at: i64,
    },
    /// `call_host_changed`.
    Host {
        /// Where.
        channel_id: String,
        /// The new host.
        host_id: String,
    },
    /// `host_mute`: the host asks this connection to mute itself.
    HostMute {
        /// The connection.
        session_id: String,
    },
    /// `host_removed`: the host removed this connection.
    HostRemoved {
        /// The connection.
        session_id: String,
    },
    /// `user_dismissed_notification`: the user chose Ignore, here or on
    /// another device.
    Dismissed {
        /// Who.
        user_id: String,
        /// The call.
        call_id: String,
    },
    /// `channel_enable_voice` and `channel_disable_voice`.
    Enabled {
        /// Where.
        channel_id: String,
        /// Calls are allowed there now.
        enabled: bool,
    },
    /// `join`: the server took this connection's join.
    Accepted {
        /// The connection.
        connection_id: String,
    },
    /// `signal`: a session description or ICE candidate for a connection.
    Signal {
        /// The connection.
        connection_id: String,
        /// JSON.
        data: String,
    },
    /// `error`: why a join was refused, in the server's words.
    Error {
        /// The connection.
        connection_id: String,
        /// The words.
        message: String,
    },
    /// Anything else, such as recordings and reactions.
    Other,
}

impl CallEvent {
    /// Reads the event called `name`, which is `None` for one that is not
    /// the plugin's. `channel_id` is the broadcast's, for the events whose
    /// data leaves the channel out.
    pub fn decode(name: &str, data: &Value, channel_id: &str) -> Option<Self> {
        let kind = name.strip_prefix(CALLS_PREFIX)?;
        // The plugin spells the same field two ways across its events.
        let text = |keys: &[&str]| {
            keys.iter()
                .find_map(|key| data.get(key).and_then(Value::as_str))
                .unwrap_or_default()
                .to_owned()
        };
        let number = |key: &str| data.get(key).and_then(Value::as_i64).unwrap_or_default();
        let channel = || {
            let own = text(&["channelID", "channel_id"]);
            if own.is_empty() {
                channel_id.to_owned()
            } else {
                own
            }
        };
        let session = || text(&["session_id", "sessionID"]);
        let user = || text(&["user_id", "userID"]);
        let connection = || text(&["connID"]);
        Some(match kind {
            "call_start" => Self::Started {
                channel_id: channel(),
                call: Box::new(CallState {
                    id: text(&["id"]),
                    start_at: number("start_at"),
                    thread_id: text(&["thread_id"]),
                    post_id: text(&["post_id"]),
                    owner_id: text(&["owner_id"]),
                    host_id: text(&["host_id"]),
                    ..CallState::default()
                }),
            },
            "call_end" => Self::Ended {
                channel_id: channel(),
            },
            "call_state" => {
                // The call is JSON in a string.
                let call = data.get("call").and_then(|call| match call {
                    Value::String(json) => serde_json::from_str(json).ok(),
                    other => serde_json::from_value(other.clone()).ok(),
                });
                match call {
                    Some(call) => Self::State {
                        channel_id: channel(),
                        call,
                    },
                    None => Self::Other,
                }
            }
            "user_joined" => Self::Joined {
                channel_id: channel(),
                session_id: session(),
                user_id: user(),
            },
            "user_left" => Self::Left {
                channel_id: channel(),
                session_id: session(),
                user_id: user(),
            },
            "user_muted" | "user_unmuted" => Self::Muted {
                session_id: session(),
                muted: kind == "user_muted",
            },
            "user_voice_on" | "user_voice_off" => Self::Voice {
                session_id: session(),
                talking: kind == "user_voice_on",
            },
            "user_screen_on" | "user_screen_off" => Self::Screen {
                channel_id: channel(),
                session_id: session(),
                sharing: kind == "user_screen_on",
            },
            "user_raise_hand" | "user_unraise_hand" => Self::Hand {
                session_id: session(),
                raised_at: if kind == "user_raise_hand" {
                    number("raised_hand")
                } else {
                    0
                },
            },
            "call_host_changed" => Self::Host {
                channel_id: channel(),
                host_id: text(&["hostID", "host_id"]),
            },
            "host_mute" => Self::HostMute {
                session_id: session(),
            },
            "host_removed" => Self::HostRemoved {
                session_id: session(),
            },
            "user_dismissed_notification" => Self::Dismissed {
                user_id: user(),
                call_id: text(&["callID", "call_id"]),
            },
            "channel_enable_voice" | "channel_disable_voice" => Self::Enabled {
                channel_id: channel(),
                enabled: kind == "channel_enable_voice",
            },
            "join" => Self::Accepted {
                connection_id: connection(),
            },
            "signal" => Self::Signal {
                connection_id: connection(),
                data: text(&["data"]),
            },
            "error" => Self::Error {
                connection_id: connection(),
                message: text(&["data"]),
            },
            _ => Self::Other,
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use serde_json::json;

    use super::*;

    fn decode(kind: &str, data: Value) -> CallEvent {
        CallEvent::decode(&format!("{CALLS_PREFIX}{kind}"), &data, "from-broadcast").unwrap()
    }

    #[test]
    fn versions_pick_the_transport() {
        let version = |text: &str| CallsVersion {
            version: text.into(),
        };
        assert!(!version("1.9.2").uses_livekit());
        assert!(!version("1.12.7").uses_livekit());
        assert!(version("2.0.0").uses_livekit());
        assert!(version("v2.1.0-rc1").uses_livekit());
        assert!(!version("").uses_livekit());
    }

    #[test]
    fn a_started_call_and_its_people_decode() {
        // As Calls 1.9.2 sends them.
        let started = decode(
            "call_start",
            json!({"channelID": "c1", "host_id": "u2", "id": "call1", "owner_id": "u2",
                   "post_id": "p1", "start_at": 1797893711899_i64, "thread_id": "p1"}),
        );
        let CallEvent::Started { channel_id, call } = started else {
            panic!("not a start: {started:?}");
        };
        assert_eq!(channel_id, "c1");
        assert_eq!((call.id.as_str(), call.owner_id.as_str()), ("call1", "u2"));
        assert_eq!(call.start_at, 1797893711899);
        assert!(call.sessions.is_empty());
        assert_eq!(
            decode(
                "user_joined",
                json!({"channelID": "c1", "session_id": "s1", "user_id": "u2"})
            ),
            CallEvent::Joined {
                channel_id: "c1".into(),
                session_id: "s1".into(),
                user_id: "u2".into()
            }
        );
        assert_eq!(
            decode("user_voice_on", json!({"userID": "u2", "session_id": "s1"})),
            CallEvent::Voice {
                session_id: "s1".into(),
                talking: true
            }
        );
        for (kind, sharing) in [("user_screen_on", true), ("user_screen_off", false)] {
            assert_eq!(
                decode(
                    kind,
                    json!({"channelID": "c1", "session_id": "s1", "userID": "u2"})
                ),
                CallEvent::Screen {
                    channel_id: "c1".into(),
                    session_id: "s1".into(),
                    sharing
                }
            );
        }
        assert_eq!(
            decode("call_end", json!({})),
            CallEvent::Ended {
                channel_id: "from-broadcast".into()
            }
        );
    }

    #[test]
    fn the_call_state_is_json_in_a_string() {
        let call = json!({"id": "call1", "start_at": 5, "host_id": "u1", "owner_id": "u1",
            "screen_sharing_session_id": "s1", "sessions": [{"session_id": "s1", "user_id": "u1", "unmuted": true, "raised_hand": 0}],
            "dismissed_notification": null});
        let event = decode("call_state", json!({"call": call.to_string()}));
        let CallEvent::State { channel_id, call } = event else {
            panic!("not a state: {event:?}");
        };
        assert_eq!(channel_id, "from-broadcast");
        assert!(call.sessions[0].unmuted);
        assert_eq!(call.screen_sharing_session_id, "s1");
        assert_eq!(
            decode("call_state", json!({"call": "{broken"})),
            CallEvent::Other
        );
    }

    #[test]
    fn other_events_are_not_the_plugins_or_not_known() {
        assert_eq!(CallEvent::decode("posted", &json!({}), ""), None);
        assert_eq!(decode("call_job_state", json!({})), CallEvent::Other);
    }

    #[test]
    fn turn_credentials_stay_out_of_logs() {
        let server = CallsIceServer {
            urls: vec!["turn:turn.example.com".into()],
            username: "someone".into(),
            credential: "hunter2".into(),
        };
        let shown = format!("{server:?}");
        assert!(shown.contains("turn.example.com"));
        assert!(!shown.contains("hunter2") && !shown.contains("someone"));
    }
}
