//! The calls going on in a server's channels, as the Calls plugin tells
//! them. Joining one is `matty-calls`' work; this only watches.

use std::{collections::BTreeMap, sync::Arc};

use matty_api::{
    ApiError, Client,
    models::{CallEvent, CallSession, CallState, CallsChannel, CallsConfig},
};
use tokio::sync::mpsc;

use crate::load::Loaded;

/// What the app asks of the engine about calls. Ignoring one is a
/// [`Request`](crate::Request).
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum CallsCommand {
    /// Watch the server's calls from now on, publishing
    /// [`ChangeSet::Calls`](crate::ChangeSet::Calls). An app that cannot
    /// join calls never asks, and then nothing is fetched.
    Follow,
    /// Hand over the session's client, to join a call with. Nothing is sent
    /// while signed out.
    Client(async_channel::Sender<Client>),
}

/// A channel's call and setting.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChannelCall {
    /// Whether calls are allowed, when someone chose for this channel.
    pub enabled: Option<bool>,
    /// The call going on, with at least one person in it.
    pub call: Option<Arc<CallState>>,
    /// The call began while the app watched, rather than before.
    pub began_here: bool,
    /// It is a direct or group message, whose calls ring.
    pub direct: bool,
}

/// A server's calls.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerCalls {
    /// The signed-in user.
    pub me: String,
    /// The plugin's settings; `None` when the server has no Calls, or one
    /// the app cannot join.
    pub config: Option<CallsConfig>,
    /// Channels with a call or a setting of their own.
    pub channels: BTreeMap<String, ChannelCall>,
}

impl ServerCalls {
    /// The call going on in a channel.
    pub fn call(&self, channel_id: &str) -> Option<&Arc<CallState>> {
        self.config.as_ref()?;
        self.channels.get(channel_id)?.call.as_ref()
    }

    /// Whether the user can start a call in a channel of this `kind`
    /// (`D` for a direct message). The server has the
    /// last word.
    pub fn can_start(&self, channel_id: &str, kind: &str, admin: bool) -> bool {
        let Some(config) = &self.config else {
            return false;
        };
        // Without a license, calls are between two people.
        if !config.group_calls_allowed && kind != "D" {
            return false;
        }
        let chosen = self.channels.get(channel_id).and_then(|c| c.enabled);
        // With calls off by default the plugin is being tried out, which is
        // for admins.
        chosen.unwrap_or(config.default_enabled || admin)
    }

    /// The channels whose call should ring for the user: someone else's, in
    /// a direct or group message, that the user is not in and did not
    /// ignore. How long it rings is the app's to say.
    pub fn ringing(&self) -> impl Iterator<Item = (&str, &ChannelCall, &Arc<CallState>)> {
        let on = self
            .config
            .as_ref()
            .is_some_and(|config| config.enable_ringing);
        self.channels
            .iter()
            .filter(move |_| on)
            .filter_map(|(channel_id, channel)| {
                let call = channel.call.as_ref()?;
                let answered = call.sessions.iter().any(|s| s.user_id == self.me);
                let ignored = call.dismissed_notification.get(&self.me) == Some(&true);
                (channel.direct && call.owner_id != self.me && !answered && !ignored).then_some((
                    channel_id.as_str(),
                    channel,
                    call,
                ))
            })
    }
}

/// What the server answered.
#[derive(Debug)]
pub(crate) struct Fetched {
    config: Option<CallsConfig>,
    channels: Vec<CallsChannel>,
}

/// The engine's side.
#[derive(Debug, Default)]
pub(crate) struct Watch {
    following: bool,
    now: ServerCalls,
    /// Something to publish.
    changed: bool,
    fetching: bool,
    /// Something happened while the server was answering, which its answer
    /// may not have.
    stale: bool,
}

impl Watch {
    pub(crate) fn follow(&mut self) {
        self.following = true;
    }

    /// The account changed or signed out: its calls are gone.
    pub(crate) fn clear(&mut self) {
        self.changed |= self.now != ServerCalls::default();
        self.now = ServerCalls::default();
        self.fetching = false;
        self.stale = false;
    }

    /// Asks the server for everything, once the account has loaded and
    /// after each time events may have been missed.
    pub(crate) fn fetch(&mut self, client: &Client, loaded: &mpsc::UnboundedSender<Loaded>) {
        if !self.following {
            return;
        }
        if self.fetching {
            self.stale = true;
            return;
        }
        self.fetching = true;
        self.stale = false;
        let (client, loaded) = (client.clone(), loaded.clone());
        matty_api::rt::spawn(async move {
            let fetched = match fetch(&client).await {
                Ok(fetched) => Some(fetched),
                Err(error) => {
                    tracing::warn!(%error, "could not ask for the calls");
                    None
                }
            };
            let _ = loaded.send(Loaded::Calls(fetched));
        });
    }

    /// Takes [`Watch::fetch`]'s answer; `true` to fetch again. A failure
    /// leaves what was known.
    pub(crate) fn fetched(
        &mut self,
        fetched: Option<Fetched>,
        me: &str,
        is_direct: impl Fn(&str) -> bool,
    ) -> bool {
        self.fetching = false;
        let again = std::mem::take(&mut self.stale);
        let Some(fetched) = fetched else {
            return false;
        };
        let channels = fetched
            .channels
            .into_iter()
            .map(|channel| {
                let known = self.now.channels.get(&channel.channel_id);
                let call = channel.call.filter(|call| !call.sessions.is_empty());
                let began_here = known.is_some_and(|known| {
                    known.began_here
                        && known.call.as_ref().map(|c| &c.id) == call.as_ref().map(|c| &c.id)
                });
                let entry = ChannelCall {
                    enabled: channel.enabled,
                    call: call.map(Arc::new),
                    began_here,
                    direct: is_direct(&channel.channel_id),
                };
                (channel.channel_id, entry)
            })
            .collect();
        let now = ServerCalls {
            me: me.to_owned(),
            config: fetched.config,
            channels,
        };
        self.changed |= now != self.now;
        self.now = now;
        again && self.now.config.is_some()
    }

    /// Applies an event; `true` when only asking the server again tells
    /// what it means.
    pub(crate) fn apply(&mut self, event: CallEvent, is_direct: impl Fn(&str) -> bool) -> bool {
        if !self.following {
            return false;
        }
        if self.fetching {
            self.stale = true;
        }
        if self.now.config.is_none() {
            // Not loaded, or a plugin turned on since: its first call says.
            return matches!(event, CallEvent::Started { .. }) && !self.fetching;
        }
        let channels = &mut self.now.channels;
        match event {
            CallEvent::Started { channel_id, call } => {
                let direct = is_direct(&channel_id);
                let entry = channels.entry(channel_id).or_default();
                entry.direct = direct;
                entry.began_here = true;
                entry.call = Some(Arc::new(*call));
                self.changed = true;
            }
            CallEvent::State { channel_id, call } => {
                let entry = channels.entry(channel_id).or_default();
                entry.call = Some(Arc::new(*call));
                self.changed = true;
            }
            CallEvent::Ended { channel_id } => self.end(&channel_id),
            CallEvent::Joined {
                channel_id,
                session_id,
                user_id,
            } => {
                let Some(call) = self.call_in(&channel_id) else {
                    // A call that began unseen.
                    return true;
                };
                if !call.sessions.iter().any(|s| s.session_id == session_id) {
                    call.sessions.push(CallSession {
                        session_id,
                        user_id,
                        ..CallSession::default()
                    });
                    self.changed = true;
                }
            }
            CallEvent::Left {
                channel_id,
                session_id,
                ..
            } => {
                if let Some(call) = self.call_in(&channel_id) {
                    call.sessions.retain(|s| s.session_id != session_id);
                    // The plugin says nothing more when the last one leaves.
                    let over = call.sessions.is_empty();
                    self.changed = true;
                    if over {
                        self.end(&channel_id);
                    }
                }
            }
            CallEvent::Host {
                channel_id,
                host_id,
            } => {
                if let Some(call) = self.call_in(&channel_id) {
                    call.host_id = host_id;
                    self.changed = true;
                }
            }
            CallEvent::Dismissed { user_id, call_id } => {
                let calls = channels.values_mut().filter_map(|c| c.call.as_mut());
                if let Some(call) = calls.into_iter().find(|call| call.id == call_id) {
                    let ignored = &mut Arc::make_mut(call).dismissed_notification;
                    ignored.insert(user_id, true);
                    self.changed = true;
                }
            }
            CallEvent::Enabled {
                channel_id,
                enabled,
            } => {
                channels.entry(channel_id).or_default().enabled = Some(enabled);
                self.changed = true;
            }
            // Who talks and who is muted matters inside a call, which hears
            // it on its own connection.
            _ => {}
        }
        false
    }

    fn end(&mut self, channel_id: &str) {
        if let Some(channel) = self.now.channels.get_mut(channel_id) {
            channel.call = None;
            channel.began_here = false;
            self.changed = true;
        }
    }

    fn call_in(&mut self, channel_id: &str) -> Option<&mut CallState> {
        let call = self.now.channels.get_mut(channel_id)?.call.as_mut()?;
        Some(Arc::make_mut(call))
    }

    /// The calls, when they changed since the last time.
    pub(crate) fn take_change(&mut self) -> Option<Arc<ServerCalls>> {
        std::mem::take(&mut self.changed).then(|| Arc::new(self.now.clone()))
    }

    /// The calls, for a new subscriber.
    pub(crate) fn show_again(&mut self) {
        self.changed |= self.now != ServerCalls::default();
    }
}

async fn fetch(client: &Client) -> Result<Fetched, ApiError> {
    let none = Fetched {
        config: None,
        channels: Vec::new(),
    };
    let version = match client.calls_version().await {
        Ok(version) => version,
        // No Calls: nothing more to ask.
        Err(error) if error.is_not_found() => return Ok(none),
        Err(error) => return Err(error),
    };
    if version.uses_livekit() {
        tracing::info!(version = %version.version, "this Calls version is not supported");
        return Ok(none);
    }
    let (config, channels) = tokio::join!(client.calls_config(), client.calls_channels());
    Ok(Fetched {
        config: Some(config?),
        channels: channels?,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn call(id: &str, owner: &str, people: &[&str]) -> CallState {
        CallState {
            id: id.into(),
            owner_id: owner.into(),
            host_id: owner.into(),
            sessions: people
                .iter()
                .map(|user| CallSession {
                    session_id: format!("s-{user}"),
                    user_id: (*user).into(),
                    ..CallSession::default()
                })
                .collect(),
            ..CallState::default()
        }
    }

    fn watch() -> Watch {
        let mut watch = Watch::default();
        watch.follow();
        let fetched = Fetched {
            config: Some(CallsConfig {
                enable_ringing: true,
                default_enabled: true,
                ..CallsConfig::default()
            }),
            channels: Vec::new(),
        };
        assert!(!watch.fetched(Some(fetched), "me", |_| true));
        watch
    }

    fn started(watch: &mut Watch, channel: &str, owner: &str) {
        watch.apply(
            CallEvent::Started {
                channel_id: channel.into(),
                call: Box::new(call("call1", owner, &[])),
            },
            |id| id != "town",
        );
        joined(watch, channel, owner);
    }

    fn joined(watch: &mut Watch, channel: &str, user: &str) -> bool {
        let event = CallEvent::Joined {
            channel_id: channel.into(),
            session_id: format!("s-{user}"),
            user_id: user.into(),
        };
        watch.apply(event, |_| true)
    }

    fn left(watch: &mut Watch, channel: &str, user: &str) {
        let event = CallEvent::Left {
            channel_id: channel.into(),
            session_id: format!("s-{user}"),
            user_id: user.into(),
        };
        watch.apply(event, |_| true);
    }

    fn rings(watch: &Watch) -> Vec<&str> {
        watch.now.ringing().map(|(channel, ..)| channel).collect()
    }

    #[test]
    fn a_direct_call_rings_until_answered_ignored_or_over() {
        let mut watch = watch();
        started(&mut watch, "dm", "ben");
        assert_eq!(rings(&watch), ["dm"]);
        // Answered on another device.
        joined(&mut watch, "dm", "me");
        assert!(rings(&watch).is_empty());

        started(&mut watch, "dm", "ben");
        let ignored = CallEvent::Dismissed {
            user_id: "me".into(),
            call_id: "call1".into(),
        };
        watch.apply(ignored, |_| true);
        assert!(rings(&watch).is_empty());

        started(&mut watch, "dm", "ben");
        // The plugin does not say a call is over when the last one leaves.
        left(&mut watch, "dm", "ben");
        assert!(rings(&watch).is_empty());
        assert!(watch.now.call("dm").is_none());
    }

    #[test]
    fn channels_and_ones_own_calls_do_not_ring() {
        let mut watch = watch();
        started(&mut watch, "town", "ben");
        started(&mut watch, "dm", "me");
        assert!(rings(&watch).is_empty());
        assert!(watch.now.call("town").is_some());
        started(&mut watch, "dm", "ben");
        watch.now.config.as_mut().unwrap().enable_ringing = false;
        assert!(rings(&watch).is_empty(), "the server has ringing off");
    }

    #[test]
    fn who_can_start_follows_the_server() {
        let mut watch = watch();
        let direct = "D";
        let open = "O";
        assert!(watch.now.can_start("dm", direct, false));
        assert!(!watch.now.can_start("town", open, true), "no license");
        watch.now.config.as_mut().unwrap().group_calls_allowed = true;
        assert!(watch.now.can_start("town", open, false));
        let off = CallEvent::Enabled {
            channel_id: "town".into(),
            enabled: false,
        };
        watch.apply(off, |_| false);
        assert!(!watch.now.can_start("town", open, true));
        watch.now.config.as_mut().unwrap().default_enabled = false;
        assert!(!watch.now.can_start("dm", direct, false));
        assert!(watch.now.can_start("dm", direct, true), "trying it out");
        assert!(!ServerCalls::default().can_start("dm", direct, true));
    }

    #[test]
    fn an_answer_older_than_an_event_is_asked_for_again() {
        let mut watch = watch();
        watch.fetching = true;
        started(&mut watch, "dm", "ben");
        let empty = Fetched {
            config: watch.now.config.clone(),
            channels: Vec::new(),
        };
        assert!(watch.fetched(Some(empty), "me", |_| true));
        // Someone joining an unknown call asks too.
        assert!(joined(&mut watch, "dm", "ben"));
    }

    #[test]
    fn nothing_is_kept_unless_followed() {
        let mut watch = Watch::default();
        started(&mut watch, "dm", "ben");
        assert_eq!(watch.now, ServerCalls::default());
        assert!(watch.take_change().is_none());
    }
}
