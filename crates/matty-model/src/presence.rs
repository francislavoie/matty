//! Whether people are there: online, away, typing, and the user's own
//! connection.

use std::collections::HashMap;
use std::time::Duration;

/// How long a typing notice lasts without another.
pub const TYPING_FOR: Duration = Duration::from_secs(5);

/// Reconnect attempts that read as a blip; after them the app says it is
/// offline (#162). The backoff waits about 1, 2 and 4 seconds before these,
/// so a dropped Wi-Fi shows as offline within ten seconds.
pub const OFFLINE_AFTER: u32 = 3;

/// A user's presence, as Mattermost reports it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Presence {
    /// There now.
    Online,
    /// Not seen for a while.
    Away,
    /// Do not disturb.
    Dnd,
    /// Not there.
    #[default]
    Offline,
    /// The server's `ooo`: an automatic reply is on (#979). Only the
    /// server sets it.
    OutOfOffice,
}

impl Presence {
    /// The presence the server calls `status`.
    pub fn from_server(status: &str) -> Self {
        match status {
            "online" => Self::Online,
            "away" => Self::Away,
            "dnd" => Self::Dnd,
            "ooo" => Self::OutOfOffice,
            _ => Self::Offline,
        }
    }

    /// The server's name for it.
    pub fn server_name(self) -> &'static str {
        match self {
            Self::Online => "online",
            Self::Away => "away",
            Self::Dnd => "dnd",
            Self::Offline => "offline",
            Self::OutOfOffice => "ooo",
        }
    }
}

/// The zone a user's `timezone` props name: the automatic one when they
/// chose it, else the manual one; `None` when neither is set.
pub fn time_zone(props: &HashMap<String, String>) -> Option<&str> {
    let automatic = props
        .get("useAutomaticTimezone")
        .is_some_and(|v| v == "true");
    let key = if automatic {
        "automaticTimezone"
    } else {
        "manualTimezone"
    };
    props
        .get(key)
        .filter(|zone| !zone.is_empty())
        .map(String::as_str)
}
