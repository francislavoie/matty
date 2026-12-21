//! A call as the app shows it, kept current from the plugin's events.

use matty_api::models::{CallEvent, CallSession, CallState};

/// Where a call's connection stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// Joining, not heard yet.
    #[default]
    Connecting,
    /// In the call.
    Connected,
    /// The connection dropped and is being brought back.
    Reconnecting,
}

/// What the microphone is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Microphone {
    /// It works, as far as anyone can tell.
    #[default]
    Ready,
    /// This computer has none.
    Missing,
    /// It could not be opened, or sends nothing at all: usually the system
    /// keeps it from this app.
    Blocked,
}

/// One connection in the call.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Participant {
    /// The connection; a person on two devices has two.
    pub session_id: String,
    /// Whose it is.
    pub user_id: String,
    /// It is this one.
    pub here: bool,
    /// The microphone is off.
    pub muted: bool,
    /// They are talking, as the server hears it.
    pub talking: bool,
    /// When the hand went up, in milliseconds since the epoch; 0 while down.
    pub raised_hand: i64,
    /// They share their screen; one person at a time does.
    pub sharing: bool,
}

/// The call the user is in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Call {
    /// The channel.
    pub channel_id: String,
    /// The call; empty until the server says.
    pub call_id: String,
    /// The connection.
    pub phase: Phase,
    /// When the call began, in milliseconds since the epoch; 0 until known.
    pub started_at: i64,
    /// Who hosts it.
    pub host_id: String,
    /// Everyone in it, the host first, then in the order they joined.
    pub participants: Vec<Participant>,
    /// The user's microphone is off.
    pub muted: bool,
    /// The user's microphone.
    pub microphone: Microphone,
}

/// Why a call is over for the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// They left.
    Left,
    /// It ended for everyone.
    Over,
    /// The host removed them.
    Removed,
    /// Their session on the server is no longer good.
    SignedOut,
    /// The server refused the join, in its words.
    Refused(String),
    /// The server could not be reached, or its media server could not.
    Unreachable,
    /// The connection dropped and did not come back in time.
    Lost,
    /// The server runs a Calls version this build has no transport for, or
    /// this build has no media engine.
    Unsupported,
    /// No audio device could be opened, or the media engine failed.
    Audio,
}

/// The call's people, and which of them is this connection.
#[derive(Debug, Default)]
pub(crate) struct Roster {
    pub(crate) call: Call,
    /// This connection's session id, once joined.
    session_id: String,
}

impl Roster {
    pub(crate) fn new(channel_id: &str, muted: bool) -> Self {
        Self {
            call: Call {
                channel_id: channel_id.to_owned(),
                muted,
                ..Call::default()
            },
            session_id: String::new(),
        }
    }

    /// This connection joined as `session_id`.
    pub(crate) fn joined_as(&mut self, session_id: &str) {
        self.session_id = session_id.to_owned();
        self.mark_here();
    }

    pub(crate) fn session_id(&self) -> &str {
        &self.session_id
    }

    /// Takes the server's whole view of the call. Who is talking is only
    /// ever told as it changes, so it is kept.
    pub(crate) fn replace(&mut self, call: &CallState) {
        let talking: Vec<String> = self
            .call
            .participants
            .iter()
            .filter(|person| person.talking)
            .map(|person| person.session_id.clone())
            .collect();
        self.call.call_id.clone_from(&call.id);
        self.call.started_at = call.start_at;
        self.call.host_id.clone_from(&call.host_id);
        self.call.participants = call
            .sessions
            .iter()
            .map(|session| Participant {
                talking: talking.contains(&session.session_id),
                sharing: session.session_id == call.screen_sharing_session_id,
                ..participant(session)
            })
            .collect();
        self.mark_here();
    }

    /// Applies an event; `true` when the call changed.
    pub(crate) fn apply(&mut self, event: &CallEvent) -> bool {
        let before = self.call.clone();
        match event {
            CallEvent::State { channel_id, call } if self.here(channel_id) => self.replace(call),
            CallEvent::Started { channel_id, call } if self.here(channel_id) => {
                self.call.call_id.clone_from(&call.id);
                self.call.started_at = call.start_at;
                self.call.host_id.clone_from(&call.host_id);
            }
            CallEvent::Joined {
                channel_id,
                session_id,
                user_id,
            } if self.here(channel_id) => {
                if self.person(session_id).is_none() {
                    self.call.participants.push(Participant {
                        session_id: session_id.clone(),
                        user_id: user_id.clone(),
                        // The server takes everyone as muted until they say.
                        muted: true,
                        ..Participant::default()
                    });
                }
            }
            CallEvent::Left {
                channel_id,
                session_id,
                ..
            } if self.here(channel_id) => self
                .call
                .participants
                .retain(|person| person.session_id != *session_id),
            CallEvent::Muted { session_id, muted } => {
                if let Some(person) = self.person(session_id) {
                    person.muted = *muted;
                    person.talking &= !*muted;
                }
            }
            CallEvent::Voice {
                session_id,
                talking,
            } => {
                if let Some(person) = self.person(session_id) {
                    person.talking = *talking;
                }
            }
            CallEvent::Screen {
                channel_id,
                session_id,
                sharing,
            } if self.here(channel_id) => {
                for person in &mut self.call.participants {
                    if person.session_id == *session_id {
                        person.sharing = *sharing;
                    } else if *sharing {
                        person.sharing = false;
                    }
                }
            }
            CallEvent::Hand {
                session_id,
                raised_at,
            } => {
                if let Some(person) = self.person(session_id) {
                    person.raised_hand = *raised_at;
                }
            }
            CallEvent::Host {
                channel_id,
                host_id,
            } if self.here(channel_id) => self.call.host_id.clone_from(host_id),
            _ => {}
        }
        self.mark_here();
        self.call != before
    }

    fn here(&self, channel_id: &str) -> bool {
        self.call.channel_id == channel_id
    }

    fn person(&mut self, session_id: &str) -> Option<&mut Participant> {
        self.call
            .participants
            .iter_mut()
            .find(|person| person.session_id == session_id)
    }

    /// Marks this connection's row, whose switch the user sees at once
    /// rather than when the server repeats it, and puts the host first.
    fn mark_here(&mut self) {
        for person in &mut self.call.participants {
            person.here = !self.session_id.is_empty() && person.session_id == self.session_id;
            if person.here {
                person.muted = self.call.muted;
                person.talking &= !self.call.muted;
            }
        }
        // A stable sort keeps the order of joining behind the host.
        let host = &self.call.host_id;
        self.call
            .participants
            .sort_by_key(|person| person.user_id != *host);
    }

    /// The user's own switch.
    pub(crate) fn set_muted(&mut self, muted: bool) {
        self.call.muted = muted;
        self.mark_here();
    }
}

fn participant(session: &CallSession) -> Participant {
    Participant {
        session_id: session.session_id.clone(),
        user_id: session.user_id.clone(),
        here: false,
        muted: !session.unmuted,
        talking: false,
        raised_hand: session.raised_hand,
        sharing: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn joined(session: &str, user: &str) -> CallEvent {
        CallEvent::Joined {
            channel_id: "c1".into(),
            session_id: session.into(),
            user_id: user.into(),
        }
    }

    fn roster() -> Roster {
        let mut roster = Roster::new("c1", true);
        roster.joined_as("s1");
        roster.apply(&joined("s1", "ada"));
        roster.apply(&joined("s2", "ben"));
        roster
    }

    fn people(roster: &Roster) -> Vec<&str> {
        let people = &roster.call.participants;
        people.iter().map(|p| p.session_id.as_str()).collect()
    }

    #[test]
    fn people_join_talk_mute_and_leave() {
        let mut roster = roster();
        assert_eq!(people(&roster), ["s1", "s2"]);
        assert!(roster.call.participants[0].here && !roster.call.participants[1].here);
        assert!(roster.call.participants[1].muted, "muted until they say");
        assert!(!roster.apply(&joined("s2", "ben")), "a repeat adds no one");

        roster.apply(&CallEvent::Muted {
            session_id: "s2".into(),
            muted: false,
        });
        assert!(roster.apply(&CallEvent::Voice {
            session_id: "s2".into(),
            talking: true
        }));
        assert!(roster.call.participants[1].talking);
        // Muting ends the talking mark, whatever order the server says so.
        roster.apply(&CallEvent::Muted {
            session_id: "s2".into(),
            muted: true,
        });
        assert!(!roster.call.participants[1].talking);

        roster.apply(&CallEvent::Left {
            channel_id: "c1".into(),
            session_id: "s2".into(),
            user_id: "ben".into(),
        });
        assert_eq!(people(&roster), ["s1"]);
    }

    #[test]
    fn other_channels_calls_change_nothing() {
        let mut roster = roster();
        assert!(!roster.apply(&CallEvent::Joined {
            channel_id: "c2".into(),
            session_id: "s9".into(),
            user_id: "cleo".into(),
        }));
        assert!(!roster.apply(&CallEvent::Voice {
            session_id: "s9".into(),
            talking: true
        }));
    }

    #[test]
    fn the_host_comes_first_and_the_whole_state_keeps_who_talks() {
        let mut roster = roster();
        roster.apply(&CallEvent::Voice {
            session_id: "s2".into(),
            talking: true,
        });
        let session = |id: &str, user: &str| CallSession {
            session_id: id.into(),
            user_id: user.into(),
            unmuted: true,
            raised_hand: 0,
        };
        roster.apply(&CallEvent::State {
            channel_id: "c1".into(),
            call: Box::new(CallState {
                id: "call1".into(),
                start_at: 7,
                host_id: "cleo".into(),
                sessions: vec![
                    session("s1", "ada"),
                    session("s2", "ben"),
                    session("s3", "cleo"),
                ],
                ..CallState::default()
            }),
        });
        assert_eq!(people(&roster), ["s3", "s1", "s2"]);
        assert_eq!(roster.call.started_at, 7);
        assert!(roster.call.participants[2].talking);
        // The user's own switch wins over what the server still thinks.
        assert!(roster.call.participants[1].muted);
        roster.set_muted(false);
        assert!(!roster.call.participants[1].muted);
    }

    fn sharing(roster: &Roster) -> Vec<&str> {
        let people = roster.call.participants.iter().filter(|p| p.sharing);
        people.map(|p| p.session_id.as_str()).collect()
    }

    #[test]
    fn one_person_shares_until_they_stop_or_leave() {
        let mut roster = roster();
        let screen = |session: &str, sharing| CallEvent::Screen {
            channel_id: "c1".into(),
            session_id: session.into(),
            sharing,
        };
        assert!(roster.apply(&screen("s2", true)));
        assert_eq!(sharing(&roster), ["s2"]);
        // The last to start is the one who shares.
        roster.apply(&screen("s1", true));
        assert_eq!(sharing(&roster), ["s1"]);
        assert!(!roster.apply(&screen("s2", false)), "s2 no longer did");
        roster.apply(&screen("s1", false));
        assert!(sharing(&roster).is_empty());

        roster.apply(&screen("s2", true));
        roster.apply(&CallEvent::Left {
            channel_id: "c1".into(),
            session_id: "s2".into(),
            user_id: "ben".into(),
        });
        assert!(sharing(&roster).is_empty());
    }

    #[test]
    fn a_share_from_before_joining_is_known() {
        let mut roster = roster();
        let session = |id: &str| CallSession {
            session_id: id.into(),
            user_id: id.into(),
            ..CallSession::default()
        };
        let mut state = CallState {
            sessions: vec![session("s1"), session("s2")],
            screen_sharing_session_id: "s2".into(),
            ..CallState::default()
        };
        roster.replace(&state);
        assert_eq!(sharing(&roster), ["s2"]);
        // Stopped while this connection was away.
        state.screen_sharing_session_id.clear();
        roster.replace(&state);
        assert!(sharing(&roster).is_empty());
    }

    #[test]
    fn the_same_person_on_two_devices_is_two_rows_and_one_is_here() {
        let mut roster = roster();
        roster.apply(&joined("s3", "ada"));
        let here: Vec<_> = roster.call.participants.iter().filter(|p| p.here).collect();
        assert_eq!(here.len(), 1);
        assert_eq!(here[0].session_id, "s1");
        assert_eq!(roster.call.participants.len(), 3);
    }
}
