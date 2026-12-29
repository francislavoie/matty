//! The accounts that are not open. Each stays connected, so a list of servers
//! can say what is unread on them.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use matty_api::ws::ConnectionState;
use matty_model::sidebar::{SidebarSection, TeamWithUnreads, total_unreads};
use matty_sync::{ChangeSet, Command, Connection, SyncHandle};

use crate::api::account::Elsewhere;
use crate::notices::Notices;
use crate::session::{self, Workspace};

/// One account's sync engine, which stops once this is dropped.
struct Watch {
    sync: SyncHandle,
    thread: JoinHandle<()>,
}

/// By the account's key.
static WATCHES: Mutex<Option<HashMap<String, Watch>>> = Mutex::new(None);

fn watches<T>(change: impl FnOnce(&mut HashMap<String, Watch>) -> T) -> T {
    let mut watches = WATCHES.lock().unwrap_or_else(PoisonError::into_inner);
    change(watches.get_or_insert_default())
}

/// Connects an account and calls `emit` when what is unread on it changes,
/// until it returns `false`, the session ends or [`stop`] is called.
pub fn start(
    account: &str,
    files: &str,
    cache: &str,
    mut emit: impl FnMut(Elsewhere) -> bool + Send + 'static,
) -> Result<(), String> {
    let Workspace {
        key, client, sync, ..
    } = session::start(account, files, cache)?;
    let changes = sync.subscribe();
    let thread = std::thread::Builder::new()
        .name("matty-watch".into())
        .spawn(move || {
            let mut sidebars = HashMap::new();
            let mut joined: Arc<[TeamWithUnreads]> = Arc::default();
            let mut last = None;
            let mut notices = Notices::default();
            while let Ok(change) = changes.recv_blocking() {
                let mut ended = false;
                notices.learn(&change);
                match change {
                    ChangeSet::Arrived(arrived) => {
                        if let Some(notice) = notices.arrived(&arrived)
                            && let Some(last) = &last
                            && !emit(Elsewhere {
                                notice: Some(notice),
                                ..Elsewhere::clone(last)
                            })
                        {
                            return;
                        }
                        continue;
                    }
                    ChangeSet::Sidebar { team_id, sections } => {
                        sidebars.insert(team_id, sections);
                    }
                    // A team the user left takes its channels with it.
                    ChangeSet::Unreads { teams } => {
                        sidebars.retain(|id: &String, _| {
                            id.is_empty() || teams.iter().any(|team| &team.id == id)
                        });
                        joined = teams;
                    }
                    ChangeSet::Connection(
                        Connection::Expired
                        | Connection::SignedOut
                        | Connection::Socket(ConnectionState::Unauthorized),
                    ) => ended = true,
                    _ => continue,
                }
                let sections = sidebars.values().flat_map(|sections| sections.iter());
                let (mentions, unread) = count(&joined, sections);
                let now = Elsewhere {
                    mentions: i32::try_from(mentions).unwrap_or(i32::MAX),
                    unread,
                    ended,
                    notice: None,
                };
                if last.as_ref() != Some(&now) && !emit(now.clone()) || ended {
                    return;
                }
                last = Some(now);
            }
        })
        .map_err(|error| error.to_string())?;
    sync.send(Command::ShowCache);
    sync.send(Command::Connect { client });
    watches(|watches| watches.insert(key.clone(), Watch { sync, thread }));
    // It was opened meanwhile, which asked to stop this too early.
    if session::is_open(&key) {
        stop(&key);
    }
    Ok(())
}

/// The mentions on a server, and whether anything unmuted is unread. The teams
/// count those in their threads too, but no direct messages, which show in the
/// sidebar of each team. The app counts the same for the open account.
fn count<'a>(
    teams: &[TeamWithUnreads],
    sections: impl Iterator<Item = &'a SidebarSection> + Clone,
) -> (i64, bool) {
    let (_, unread) = total_unreads(sections.clone(), false);
    let mut seen = HashSet::new();
    let direct = sections
        .flat_map(|section| &section.channels)
        .filter(|channel| matches!(channel.kind.as_str(), "D" | "G") && seen.insert(&channel.id))
        .map(|channel| channel.unreads.mentions);
    // Without `@channel` and the like in muted channels.
    let named = teams.iter().map(|team| team.mentions - team.wide_mentions);
    let mentions = named.chain(direct).sum();
    (mentions, unread || mentions > 0)
}

/// Stops watching the account with this `key`.
pub fn stop(key: &str) {
    watches(|watches| watches.remove(key));
}

/// The same, and waits until its engine is gone, but not for long: a request
/// may still hold it.
pub fn close(key: &str) {
    let Some(Watch { sync, thread }) = watches(|watches| watches.remove(key)) else {
        return;
    };
    drop(sync);
    let limit = Instant::now() + Duration::from_secs(3);
    while !thread.is_finished() && Instant::now() < limit {
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Connects again at once, after the app was away.
pub fn reconnect() {
    watches(|watches| {
        for watch in watches.values() {
            watch.sync.send(Command::Reconnect);
        }
    });
}

#[cfg(test)]
mod tests {
    use matty_model::sidebar::{SidebarChannel, Unreads};

    use super::*;

    #[test]
    fn mentions_in_threads_count_and_direct_messages_count_once() {
        let team = |id: &str, mentions, wide_mentions| TeamWithUnreads {
            id: id.into(),
            name: id.into(),
            display_name: id.into(),
            has_unreads: true,
            mentions,
            wide_mentions,
            icon: 0,
            group_constrained: false,
        };
        let channel = |id: &str, kind: &str, mentions, wide_mentions| SidebarChannel {
            id: id.into(),
            kind: kind.into(),
            name: id.into(),
            display_name: id.into(),
            dm_user_id: None,
            dm_user: None,
            unreads: Unreads {
                messages: mentions,
                mentions,
                urgent_mentions: 0,
                wide_mentions,
            },
            muted: wide_mentions > 0,
            last_post_at: 0,
            active_at: 0,
            last_viewed_at: 0,
            shared: false,
            purpose: String::new(),
        };
        let sidebar = |channels| SidebarSection {
            id: String::new(),
            kind: "channels".into(),
            display_name: String::new(),
            sorting: String::new(),
            collapsed: false,
            muted: false,
            channels,
        };
        let direct = || channel("dm", "D", 4, 0);
        let sections = [
            // One is @channel in a muted channel.
            sidebar(vec![channel("design", "O", 3, 1), direct()]),
            sidebar(vec![channel("bench", "P", 0, 0), direct()]),
        ];
        // The first team has one more in a thread, and the second two.
        let teams = [team("team", 4, 1), team("lab", 2, 0)];
        assert_eq!(count(&teams, sections.iter()), (3 + 2 + 4, true));
        assert_eq!(count(&teams[1..], sections[1..].iter()), (2 + 4, true));
        assert_eq!(count(&[], [].iter()), (0, false));
    }
}
