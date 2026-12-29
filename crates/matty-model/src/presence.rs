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

/// The zone this device is set to, by its IANA name.
pub fn device_zone() -> Option<String> {
    jiff::tz::TimeZone::system().iana_name().map(str::to_owned)
}

/// Every zone a user may pick, by IANA name, sorted.
pub fn zones() -> Vec<String> {
    let mut zones: Vec<String> = jiff::tz::db()
        .available()
        .map(|name| name.as_str().to_owned())
        .filter(|name| name.contains('/') && !name.starts_with("Etc/"))
        .collect();
    zones.sort_unstable();
    zones.dedup();
    zones
}

/// The `timezone` props that tell the server the device's zone, as the
/// official clients send at start (#1016): `None` when the user picked a
/// zone by hand or the server already has this one.
pub fn automatic_zone_update(
    props: &HashMap<String, String>,
    device: &str,
) -> Option<HashMap<String, String>> {
    let automatic = props.get("useAutomaticTimezone").map(String::as_str);
    if automatic == Some("false") || device.is_empty() {
        return None;
    }
    if automatic == Some("true")
        && props.get("automaticTimezone").map(String::as_str) == Some(device)
    {
        return None;
    }
    Some(chosen_zone(props, None, Some(device.to_owned())))
}

/// The `timezone` props once the user picks `zone`, or the device's with
/// `None`.
pub fn chosen_zone(
    props: &HashMap<String, String>,
    zone: Option<String>,
    device: Option<String>,
) -> HashMap<String, String> {
    let mut next = props.clone();
    next.insert("useAutomaticTimezone".into(), zone.is_none().to_string());
    match zone {
        Some(zone) => next.insert("manualTimezone".into(), zone),
        None => device.and_then(|device| next.insert("automaticTimezone".into(), device)),
    };
    // The server takes all three or none.
    next.entry("automaticTimezone".into()).or_default();
    next.entry("manualTimezone".into()).or_default();
    next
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
