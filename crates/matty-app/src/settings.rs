//! Local app settings: the "Local to Matty" column of PLAN §7.
//!
//! Stored as JSON in the OS config directory. Writes are atomic (temporary
//! file, then rename) and normally run on the background executor. Unknown
//! keys are kept, so an older Matty never drops a newer one's settings.
//! Server-synced preferences live in the store; the few that
//! Preferences shows (message display, clock, name format, send key) are
//! mirrored here too, so they apply before sync connects (#156, #157).

pub use matty_notify::add_words;
#[cfg(not(target_family = "wasm"))]
use std::sync::{Arc, Mutex};
use std::{
    io,
    path::{Path, PathBuf},
    time::Duration,
};

use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, Global, Task};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Sidebar width limits from PLAN §4.1.
pub const SIDEBAR_MIN: f32 = 200.;
pub const SIDEBAR_MAX: f32 = 400.;
pub const SIDEBAR_DEFAULT: f32 = 240.;
/// Right pane width limits from PLAN §4.1.
pub const RIGHT_PANE_MIN: f32 = 320.;
pub const RIGHT_PANE_MAX: f32 = 640.;
pub const RIGHT_PANE_DEFAULT: f32 = 400.;
pub const ZOOM_MIN: f32 = 0.5;
pub const ZOOM_MAX: f32 = 2.;
pub const ZOOM_STEP: f32 = 0.1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChoice {
    #[default]
    System,
    Light,
    Dark,
}

/// Whose colors Matty shows (#214): its own, or the Mattermost theme the
/// account keeps on the server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeSource {
    /// Matty's default Graphite colors, light or dark as [`ThemeChoice`]
    /// says.
    #[default]
    Matty,
    /// Matty's Porcelain colors, light or dark as [`ThemeChoice`] says.
    Porcelain,
    /// Matty's other built-in themes (#855), each light or dark as
    /// [`ThemeChoice`] says.
    Harbor,
    Linen,
    Tide,
    Dusk,
    Ember,
    /// The person's own style, [`Settings::custom_style`] (#705).
    Custom,
    /// The account's Mattermost theme for the team on screen, which is
    /// light or dark by itself.
    Mattermost,
}

impl ThemeSource {
    /// The built-in theme this names, if it names one. The Mattermost
    /// theme and a person's own style are neither.
    pub fn preset(self) -> Option<crate::style::Preset> {
        use crate::style::Preset;
        Some(match self {
            Self::Matty => Preset::Graphite,
            Self::Porcelain => Preset::Porcelain,
            Self::Harbor => Preset::Harbor,
            Self::Linen => Preset::Linen,
            Self::Tide => Preset::Tide,
            Self::Dusk => Preset::Dusk,
            Self::Ember => Preset::Ember,
            Self::Custom | Self::Mattermost => return None,
        })
    }

    /// The source that shows `preset`.
    pub fn of(preset: crate::style::Preset) -> Self {
        use crate::style::Preset;
        match preset {
            Preset::Graphite => Self::Matty,
            Preset::Porcelain => Self::Porcelain,
            Preset::Harbor => Self::Harbor,
            Preset::Linen => Self::Linen,
            Preset::Tide => Self::Tide,
            Preset::Dusk => Self::Dusk,
            Preset::Ember => Self::Ember,
        }
    }
}

pub use matty_api::models::NameFormat;
pub use matty_update::Channel as UpdateChannel;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteImages {
    /// Load remote Markdown images directly, as the webapp does.
    #[default]
    Always,
    /// Show a click-to-load placeholder.
    Ask,
}

/// Which key sends a message from the composer; the other inserts a
/// newline. Mirrors the account's `advanced_settings/send_on_ctrl_enter`
/// and `code_block_ctrl_enter` (#157).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SendKey {
    #[default]
    Enter,
    /// Ctrl+Enter, or Cmd+Enter on macOS.
    ModEnter,
    /// Enter, except in a code block that is still open, where Enter starts
    /// a new line and Ctrl+Enter sends.
    CodeBlocks,
}

impl SendKey {
    /// Whether Enter sends `text` as typed so far.
    pub fn submits_on_enter(self, text: &str) -> bool {
        match self {
            Self::Enter => true,
            Self::ModEnter => false,
            Self::CodeBlocks => !matty_markdown::Fences::open_at_end(text),
        }
    }
}

/// How much room a message row takes (PLAN §4.2 display).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageDisplay {
    /// Avatar, a name and time line, then the body.
    #[default]
    Standard,
    /// One line per post with the time in the gutter, as Mattermost's
    /// compact mode.
    Compact,
}

/// How post times read: "8:02 PM" or "20:02".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClockFormat {
    TwelveHour,
    #[default]
    TwentyFourHour,
}

impl ClockFormat {
    /// Formats minutes since local midnight.
    pub fn format(self, minutes: u16) -> String {
        let (hour, minute) = ((minutes / 60) % 24, minutes % 60);
        match self {
            Self::TwentyFourHour => format!("{hour:02}:{minute:02}"),
            Self::TwelveHour => {
                let suffix = if hour < 12 { "AM" } else { "PM" };
                let hour = match hour % 12 {
                    0 => 12,
                    hour => hour,
                };
                format!("{hour}:{minute:02} {suffix}")
            }
        }
    }

    /// The format the user chose, for views that print a time.
    pub fn current(cx: &App) -> Self {
        SettingsStore::global(cx).read(cx).get().clock
    }
}

/// The day weeks start on, in calendars and "This week" (#1752).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WeekStart {
    /// As where the computer says it is: Sunday in the United States,
    /// Monday in most of Europe.
    #[default]
    System,
    Monday,
    Sunday,
}

impl WeekStart {
    /// The choice in force; System outside an app (in tests).
    pub fn current(cx: &App) -> Self {
        SettingsStore::try_global(cx).map_or(Self::System, |store| store.read(cx).get().week_start)
    }

    /// Days after Sunday the week starts: 0 Sunday, 1 Monday, 6 Saturday.
    pub fn first_day(self) -> u8 {
        match self {
            Self::System => region_first_day(crate::i18n::requested().as_deref().unwrap_or("")),
            Self::Monday => 1,
            Self::Sunday => 0,
        }
    }

    /// The first day for a gpuicn calendar.
    pub fn calendar_weekday(self) -> crate::ui::calendar::Weekday {
        use crate::ui::calendar::Weekday;
        match self.first_day() {
            0 => Weekday::Sunday,
            6 => Weekday::Saturday,
            _ => Weekday::Monday,
        }
    }
}

/// The first day of the week where a locale's region is, as Unicode's
/// CLDR has it: Sunday or Saturday in the places listed, else Monday.
pub fn region_first_day(locale: &str) -> u8 {
    const SUNDAY: &[&str] = &[
        "AG", "AS", "BD", "BR", "BS", "BT", "BW", "BZ", "CA", "CO", "DM", "DO", "ET", "GT", "GU",
        "HK", "HN", "ID", "IL", "IN", "JM", "JP", "KE", "KH", "KR", "LA", "MH", "MM", "MO", "MT",
        "MX", "MZ", "NI", "NP", "PA", "PE", "PH", "PK", "PR", "PY", "SA", "SG", "SV", "TH", "TT",
        "TW", "UM", "US", "VE", "VI", "WS", "YE", "ZA", "ZW",
    ];
    const SATURDAY: &[&str] = &[
        "AE", "AF", "BH", "DJ", "DZ", "EG", "IQ", "IR", "JO", "KW", "LY", "OM", "QA", "SD", "SY",
    ];
    match region(locale).as_deref() {
        Some(region) if SUNDAY.contains(&region) => 0,
        Some(region) if SATURDAY.contains(&region) => 6,
        _ => 1,
    }
}

/// How dates read where a locale's region is: the month first in the places
/// listed, else the day. With no region, the language says: English, or none
/// at all, puts the month first.
pub fn region_date_style(locale: &str) -> crate::clock::DateStyle {
    const MONTH: &[&str] = &[
        "AS", "CA", "CN", "FM", "GU", "HU", "JP", "KP", "KR", "LT", "MH", "MN", "MP", "PH", "PR",
        "PW", "TW", "UM", "US", "VI",
    ];
    match region(locale).as_deref() {
        Some(region) if MONTH.contains(&region) => crate::clock::DateStyle::MonthFirst,
        Some(_) => crate::clock::DateStyle::DayFirst,
        None => match locale.split(['.', '@', '-', '_']).next().unwrap_or("") {
            "" | "C" | "POSIX" | "en" => crate::clock::DateStyle::MonthFirst,
            _ => crate::clock::DateStyle::DayFirst,
        },
    }
}

/// The two-letter region a locale names, in capitals: "US" of "en_US.UTF-8".
fn region(locale: &str) -> Option<String> {
    let locale = locale.split(['.', '@']).next().unwrap_or("");
    locale
        .split(['-', '_'])
        .skip(1)
        .find(|part| part.len() == 2 && part.chars().all(|c| c.is_ascii_alphabetic()))
        .map(str::to_ascii_uppercase)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    Error,
    Warn,
    #[default]
    Info,
    Debug,
    Trace,
}

/// The window's last position and size, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowGeometry {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub maximized: bool,
    /// The main window was full screen when it last changed; it goes full
    /// screen again at launch, and leaves it for the size above.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fullscreen: bool,
}

/// A channel or thread popped out into its own window, to open again at
/// launch (#222): the server it is on, the channel, the thread's root post
/// when it is a thread, and where the window was.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PopOutPlace {
    pub server: String,
    pub channel_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_id: Option<String>,
    pub bounds: WindowGeometry,
}

/// Where the user last was on a server: the team on screen, and the
/// place last open in each team by its sidebar id (a channel, Threads or
/// Drafts), as the official client remembers them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerPlaces {
    pub team: String,
    pub places: std::collections::BTreeMap<String, String>,
}

/// Split view's second channel on a server, to open again at launch
/// (#222), and where the divider was: the first pane's share of the two.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SplitPlace {
    pub server: String,
    pub channel_id: String,
    #[serde(default = "half")]
    pub ratio: f32,
}

fn half() -> f32 {
    0.5
}

/// A server the user signed in to, so its cache can open at launch. Holds
/// no secret: the session token belongs in the keychain (#77). The fields
/// after `display_name` came with multiple servers (#206); a file without
/// them gets them from [`crate::servers`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedAccount {
    pub server: String,
    pub user_id: String,
    pub username: String,
    pub display_name: String,
    /// The server's name on the rail: its `SiteName`, or its host.
    #[serde(default)]
    pub name: String,
    /// Names this account's database and media folder.
    #[serde(default)]
    pub data_key: String,
    /// Names this account's item in the system's credential store.
    #[serde(default)]
    pub keychain_key: String,
}

/// A server whose check went through, for the sign-in card's server step.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentServer {
    /// The normalized URL Matty checked, like `https://chat.example.com`.
    pub url: String,
    /// The server's `SiteName`, or its host when it has none.
    pub name: String,
}

/// How many servers the server step remembers.
pub const RECENT_SERVERS: usize = 3;

/// Whether `text` is one http(s) link with no spaces, for the meeting
/// link setting (#1739).
pub fn is_web_link(text: &str) -> bool {
    let rest = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"));
    rest.is_some_and(|rest| !rest.is_empty() && !rest.contains(char::is_whitespace))
}

/// Issue keys as links (#1507): `prefix` then digits, as in `PROJ-123`,
/// opens `url` with `{id}` the digits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkRule {
    pub prefix: String,
    pub url: String,
}

/// Channels whose name starts with `prefix` go to the custom category
/// named `category` as they appear in the sidebar's Channels (#1682).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryRule {
    pub prefix: String,
    pub category: String,
}

/// How many category rules a computer keeps.
pub const CATEGORY_RULES_MAX: usize = 20;

/// How many channels the rules remember having filed.
pub const CATEGORY_RULED_MAX: usize = 1000;

impl CategoryRule {
    /// A rule from what the settings field holds: the start of the
    /// channel names, a space, and the category's name, as
    /// `proj- Projects`.
    pub fn parse(typed: &str) -> Option<Self> {
        let typed = typed.trim();
        let (prefix, category) = typed.split_once(char::is_whitespace)?;
        let category = category.trim();
        (!prefix.is_empty()
            && prefix.chars().count() <= 64
            && !category.is_empty()
            && category.chars().count() <= 22)
            .then(|| Self {
                prefix: prefix.to_lowercase(),
                category: category.to_string(),
            })
    }

    /// What the settings show for the rule.
    pub fn label(&self) -> String {
        format!("{}… → {}", self.prefix, self.category) // i18n-ignore
    }
}

/// A list of people of the user's own (#1693): typing `@name` offers
/// it, and choosing it writes each person's `@username`, so the server
/// notifies them as usual. Nothing is made on the server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MentionList {
    pub name: String,
    pub people: Vec<String>,
}

/// How many mention lists a computer keeps.
pub const MENTION_LISTS_MAX: usize = 20;

pub const MENTION_LIST_PEOPLE_MAX: usize = 50;

impl MentionList {
    /// A list from what the settings field holds: its name, then the
    /// people's usernames, as `oncall @ada @ken.thompson` (the `@` and
    /// commas are optional).
    pub fn parse(typed: &str) -> Option<Self> {
        let handle = |word: &str| {
            let word = word.trim().trim_start_matches('@').to_lowercase();
            (!word.is_empty()
                && word.chars().count() <= 64
                && word
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')))
            .then_some(word)
        };
        let typed = typed.trim();
        let (name, rest) = typed.split_once(|c: char| c.is_whitespace() || c == ':')?;
        let name = handle(name).filter(|name| name.chars().count() <= 22)?;
        let mut people: Vec<String> = Vec::new();
        for word in rest.split(|c: char| c.is_whitespace() || c == ',') {
            if word.trim().is_empty() {
                continue;
            }
            let person = handle(word)?;
            if !people.contains(&person) {
                people.push(person);
            }
        }
        (!people.is_empty() && people.len() <= MENTION_LIST_PEOPLE_MAX)
            .then_some(Self { name, people })
    }

    /// What the settings show for the list.
    pub fn label(&self) -> String {
        format!("@{}: {}", self.name, self.mentions()) // i18n-ignore
    }

    /// Lists someone shared (#1799), one per line as Copy lists writes
    /// them, that `kept` lacks: a name already kept stays as it is, and
    /// the lists stop at the cap. None when no line reads as a list.
    pub fn shared(text: &str, kept: &[MentionList]) -> Option<Vec<Self>> {
        let lists: Vec<Self> = text.lines().filter_map(Self::parse).collect();
        if lists.is_empty() {
            return None;
        }
        let room = MENTION_LISTS_MAX.saturating_sub(kept.len());
        let mut added: Vec<Self> = Vec::new();
        for list in lists {
            let known = kept.iter().chain(&added).any(|old| old.name == list.name);
            if !known && added.len() < room {
                added.push(list);
            }
        }
        Some(added)
    }

    /// What choosing the list writes: each person's mention.
    pub fn mentions(&self) -> String {
        self.people
            .iter()
            .map(|person| format!("@{person}")) // i18n-ignore
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// How many link rules a computer keeps.
pub const LINK_RULES_MAX: usize = 20;

/// At most this many sites without previews; the oldest goes first.
pub const PREVIEW_MUTED_MAX: usize = 100;

/// Whether `host` is `site` or one of its subdomains. Hosts compare whole
/// labels, so `example.com` spares `notexample.com`.
pub fn on_site(host: &str, site: &str) -> bool {
    host == site
        || host
            .strip_suffix(site)
            .is_some_and(|rest| rest.ends_with('.'))
}

/// The lowercase host of a web link, without a leading `www.`, which
/// names the site its previews are muted by.
pub fn preview_host(url: &str) -> Option<String> {
    matty_model::links::web_host(url).filter(|host| !host.is_empty())
}

impl LinkRule {
    /// A rule from what the settings field holds: the prefix and the
    /// address, apart by a space, as `PROJ- https://tracker.example/PROJ-{id}`.
    /// The prefix starts with a letter and has no spaces; the address is a
    /// web address with `{id}` in it.
    pub fn parse(typed: &str) -> Option<Self> {
        let mut parts = typed.split_whitespace();
        let (prefix, url) = (parts.next()?, parts.next()?);
        let prefix_ok = prefix.chars().next().is_some_and(char::is_alphabetic)
            && prefix.len() <= 20
            && prefix
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '#' | '/'))
            && !prefix.ends_with(|c: char| c.is_ascii_digit());
        let url_ok = (url.starts_with("https://") || url.starts_with("http://"))
            && url.contains("{id}")
            && !url.contains([')', '(', '<', '>']);
        (parts.next().is_none() && prefix_ok && url_ok).then(|| Self {
            prefix: prefix.to_string(),
            url: url.to_string(),
        })
    }

    /// Rules typed or pasted together (#1729): prefix and address pairs,
    /// one after another, on lines or not. `None` unless every pair is a
    /// rule.
    pub fn parse_many(typed: &str) -> Option<Vec<Self>> {
        let words: Vec<&str> = typed.split_whitespace().collect();
        if words.is_empty() || !words.len().is_multiple_of(2) {
            return None;
        }
        words
            .chunks(2)
            .map(|pair| Self::parse(&pair.join(" ")))
            .collect()
    }

    /// The rule as it is typed, to copy and paste elsewhere (#1729).
    pub fn text(&self) -> String {
        format!("{} {}", self.prefix, self.url)
    }

    /// What the settings show for the rule.
    pub fn label(&self) -> String {
        format!("{}123 → {}", self.prefix, self.url.replace("{id}", "123"))
    }
}

/// A status the user kept to set in one click (#1834): its emoji, text,
/// how long it lasts by the server's name for it, and whether it pauses
/// notifications.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatusPreset {
    pub emoji: String,
    pub text: String,
    pub duration: String,
    pub pauses: bool,
}

/// How many status presets are kept.
pub const STATUS_PRESETS_MAX: usize = 6;

/// Which buttons a message's hover toolbar holds besides reactions and
/// More (#1663). Each is still in the message menu either way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HoverButtons {
    pub reply: bool,
    pub save: bool,
    pub forward: bool,
    pub copy_link: bool,
    pub mark_unread: bool,
    pub pin: bool,
}

impl Default for HoverButtons {
    fn default() -> Self {
        Self {
            reply: true,
            save: true,
            forward: false,
            copy_link: false,
            mark_unread: false,
            pin: false,
        }
    }
}

/// A sound device picked for calls.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoundDevice {
    pub id: String,
    /// What to call it while it is not connected.
    pub name: String,
}

/// The form of the links Matty copies to messages and channels (#2446).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CopiedLinks {
    /// `https://`, which opens in a browser anywhere.
    #[default]
    Web,
    /// `mattermost://`, which opens in Matty or the Mattermost desktop app.
    App,
}

impl CopiedLinks {
    /// `web`, the address of a page of the server, in this form.
    pub fn form(self, web: String) -> String {
        match self {
            Self::Web => web,
            Self::App => matty_model::deeplink::app_link(&web),
        }
    }
}

/// Where links that leave Matty go (#2458).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinksSettings {
    /// The browser other links open in while Matty is the system's
    /// default one, by bundle identifier; `None` picks one.
    pub browser: Option<String>,
}

/// The settings, each declared once: its type, what a new install starts
/// with where that isn't the type's own default, and `local` when it
/// belongs to one computer ([`Settings::take_local`]).
macro_rules! settings {
    (@default) => { Default::default() };
    (@default $value:expr) => { $value };
    (@local $to:tt $from:ident $field:ident) => { $to.$field = $from.$field.clone() };
    ($($(#[$meta:meta])* $field:ident: $type:ty $(= $default:expr)? $(, $local:ident)?;)*) => {
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(default = "Settings::before_1_1")]
        pub struct Settings {
            $($(#[$meta])* pub $field: $type,)*
        }

        impl Default for Settings {
            fn default() -> Self {
                Self {
                    $($field: settings!(@default $($default)?),)*
                }
            }
        }

        impl Settings {
            /// Copies from `from` what belongs to one computer: its windows,
            /// folders and login item, its servers and accounts, what it keeps
            /// about their messages and places, and the copies of account
            /// preferences, which the server owns and sends back on sign-in.
            fn take_local(&mut self, from: &Self) {
                // A settings file from elsewhere never turns the count back on.
                self.usage_count &= from.usage_count;
                $($(settings!(@$local self from $field);)?)*
            }
        }
    };
}

settings! {
    window: Option<WindowGeometry>, local;
    sidebar_width: f32 = SIDEBAR_DEFAULT;
    right_pane_width: f32 = RIGHT_PANE_DEFAULT;
    /// The Threads view's list column, before the zoom.
    threads_list_width: f32 = crate::style::metrics::THREADS_LIST_WIDTH;
    theme: ThemeChoice;
    /// One of Matty's presets or the account's Mattermost theme (#214).
    theme_source: ThemeSource;
    /// Whether this file has been past the move back to Graphite as the
    /// default. Betas 10 to 13 defaulted to the Mattermost theme and wrote
    /// it to every file, so a file without this flag goes back to Graphite
    /// once (#727). Missing in old files, so `false` there.
    #[serde(default)]
    graphite_default_restored: bool = true, local;
    /// The Mattermost theme last shown, as the server's preference value,
    /// so Matty starts in it before sync connects (#214). Dropped on
    /// signing out.
    mattermost_theme: Option<String>, local;
    /// The person's own style, used when [`theme_source`](Self::theme_source)
    /// is [`ThemeSource::Custom`] (#705). Kept when they switch away, so
    /// switching back finds it.
    custom_style: Option<crate::style::StyleSpec>;
    /// The interface and reading font family, or `None` for IBM Plex Sans
    /// (#706). Applies to every style.
    ui_font: Option<String>;
    /// The code font family, or `None` for IBM Plex Mono (#706).
    code_font: Option<String>;
    /// Styles the person saved under a name, in the order they saved them,
    /// at most [`SAVED_MAX`](crate::style::share::SAVED_MAX) (#707).
    saved_styles: Vec<crate::style::share::SavedStyle>;
    /// The saved style in use, by name, while
    /// [`theme_source`](Self::theme_source) is [`ThemeSource::Custom`]:
    /// editing the style edits it in place (#733).
    selected_style: Option<String>;
    text_scale: f32 = 1.;
    /// Window zoom from Cmd+= / Cmd+- / Cmd+0, scaling text and spacing.
    zoom: f32 = 1.;
    launch_at_login: bool, local;
    /// Opening at login leaves the window minimized (hidden on macOS), as
    /// the Mattermost desktop app's "Launch app minimized" does.
    launch_minimized: bool, local;
    close_to_tray: bool, local;
    /// A notification while Matty is in the background also bounces its
    /// Dock icon (macOS) or flashes its taskbar button (Windows), as the
    /// Mattermost desktop app does.
    get_attention: bool = true;
    /// A notification when someone reacts to the user's message (#1495).
    reaction_notifications: bool = true;
    /// Desktop notifications pause on a schedule.
    quiet_hours: crate::quiet_hours::QuietHours;
    /// The app icon's badge shows a dot for unread messages without a
    /// mention, as the Mattermost desktop app's "Show red badge … to
    /// indicate unread messages" does; off, it shows mention counts only.
    unread_badge: bool = true;
    /// The app icon's badge counts `@channel`, `@all` and `@here` in muted
    /// channels too; off, only mentions of the user by name count there.
    badge_muted_channel_wide: bool;
    /// The line under the composer says who is typing; off, as with the
    /// official client's "Disable 'User is typing…' messages", it stays
    /// empty.
    show_typing: bool = true;
    /// The user's own messages get a faint background (#1645), to find
    /// their side of a long exchange at a glance.
    tint_own: bool;
    /// Each author's job title beside their name in a channel (#1705).
    show_positions: bool;
    /// Sidebar rows end with when the channel last had a message (#1699),
    /// as mail lists do.
    sidebar_times: bool;
    /// Unread rows end with how many messages are new, in place of the
    /// dot (#1879).
    sidebar_unread_counts: bool;
    /// A channel opened with more new messages than fit stays unread until
    /// the user scrolls down to its newest message (#1897).
    read_at_bottom: bool;
    /// The end of a channel offers the next unread one (#1857); off, it
    /// ends at the newest message, and only the shortcut goes on.
    next_unread_link: bool = true;
    /// Runs of bot and integration posts fold into one line with Show
    /// (#1724). Off, each of them shows on its own.
    fold_bot_posts: bool;
    /// Once a day in each team, read threads quiet for a month are
    /// unfollowed (#1899).
    auto_unfollow_quiet: bool;
    /// The day that last happened, as `YYYY-MM-DD`, then the ids of the teams
    /// it happened in that day.
    quiet_unfollowed_on: String;
    /// Threads brought back with Undo, never unfollowed by themselves
    /// again, newest last.
    keep_followed: Vec<String>;
    /// Search results leave out messages from muted channels.
    search_hide_muted: bool;
    /// Search and Recent mentions leave out bots and integrations until
    /// the user turns it off (#2045).
    search_no_bots: bool;
    /// Search shows one result per thread until the user turns it off
    /// (#2045).
    search_per_thread: bool;
    /// Bots and webhooks notify only when they name the user or write to
    /// them directly.
    quiet_bots: bool;
    /// Servers whose desktop notifications are paused on this computer,
    /// by data key, each until a time in milliseconds ([`i64::MAX`] until
    /// turned back on).
    paused_servers: std::collections::BTreeMap<String, i64>, local;
    /// The message hover toolbar's buttons (#1663).
    hover_buttons: HoverButtons;
    /// Collapsing a sidebar category hides its unread channels too, as
    /// the official client's "Collapse category with unread channels".
    collapse_unreads: bool;
    cache_size_mb: u32 = 500;
    download_folder: Option<PathBuf>, local;
    update_channel: UpdateChannel = UpdateChannel::default_for(matty_update::CURRENT_VERSION);
    /// The Matty version that last ran here, so an update can say what is
    /// new once (#1775). `None` before the first launch that kept it.
    last_version: Option<String>, local;
    /// Status changes go to every signed-in server, not only the shown
    /// one (#1785). On this computer.
    status_everywhere: bool, local;
    /// The sound for direct messages and for marked people, by Mattermost
    /// sound name (#1791); `None` plays the usual one. On this computer.
    direct_sound: Option<String>, local;
    vip_sound: Option<String>, local;
    /// Notifications play the Mattermost apps' own sound files instead of
    /// the computer's sounds, for ears trained on them. On this computer.
    mattermost_sounds: bool, local;
    /// Checks for updates on its own every few hours, as the desktop
    /// app's "Automatically check for updates". Off, only Check now does.
    check_updates_automatically: bool = true;
    /// Sends the anonymous usage count once a day (docs/usage-count.md,
    /// `matty_update::usage`).
    usage_count: bool = true;
    /// The two dates the usage count keeps, and whether the person was
    /// told about it. On this computer.
    usage: matty_update::usage::UsageState, local;
    log_level: LogLevel;
    load_remote_images: RemoteImages;
    // What Mattermost shows an account that never chose: sync keeps
    // the clock with the account.
    clock: ClockFormat = ClockFormat::TwelveHour;
    /// How dates read (#2042).
    // Only on this computer, so as where the computer says it is.
    date_style: crate::clock::DateStyle = region_date_style(crate::i18n::requested().as_deref().unwrap_or(""));
    /// The day weeks start on (#1752).
    week_start: WeekStart;
    /// Enter sends by default; Ctrl+Enter for people who write in paragraphs.
    send_on: SendKey;
    /// G and then a letter go to Threads, Drafts and other places while
    /// focus is in no text field (#2136).
    go_to_keys: bool;
    /// Seconds a sent message waits, with Undo, before it goes; 0 sends at
    /// once (#1489).
    undo_send: u8;
    /// Asks before a message that mentions an attachment goes without
    /// one (#1492).
    attachment_check: bool = true;
    /// Seconds a deleted message waits, dimmed with Undo, before it goes;
    /// 0 deletes at once (#1542).
    undo_delete: u8;
    /// Asks before the same message goes twice in a row (#1537).
    duplicate_check: bool = true;
    /// Asks "Did you mean @…?" before a mention that nearly names a
    /// member goes (#1853).
    mention_check: bool = true;
    /// Joining a meeting from a message offers "In a meeting" (#1861).
    meeting_status_offer: bool = true;
    /// Asks before a reply wakes a thread quiet for a month (#1810).
    quiet_thread_check: bool;
    /// Pasted links lose their tracking parameters (#1505).
    clean_links: bool = true;
    /// The form of copied links to messages and channels (#2446).
    copied_links: CopiedLinks;
    /// Pasted code goes in as a fenced code block (#1544).
    paste_code_blocks: bool = true;
    /// Issue keys such as `PROJ-123` that show as links (#1507).
    link_rules: Vec<LinkRule>;
    /// The user's own meeting room (Zoom, Meet, Teams…), for "Insert my
    /// meeting link" (#1739); empty when not set.
    meeting_link: String;
    /// The tracker's new-issue address for "Open an issue" (#1876), with
    /// `{title}`, `{text}` and `{link}`; empty when not set.
    issue_link: String;
    /// Rules that file new channels into categories by name (#1682).
    category_rules: Vec<CategoryRule>;
    /// The user's own lists of people to mention at once (#1693).
    mention_lists: Vec<MentionList>;
    /// A built-in style for one saved server, by its data key, over the
    /// style chosen for every server (#1694).
    server_styles: std::collections::BTreeMap<String, String>, local;
    /// Channels the rules have filed, oldest first, so a channel the user
    /// moves back is left where they put it (#1682).
    category_ruled: Vec<String>, local;
    /// Sites whose links show no preview card or image, lowercase hosts
    /// (#1522).
    preview_muted_sites: Vec<String>;
    /// Sites whose pictures load even with "Load remote images: Ask",
    /// lowercase hosts (#1774).
    image_sites: Vec<String>;
    /// The user's messages waiting for a reply (#1525).
    nudges: Vec<crate::nudges::Nudge>, local;
    /// "Remind me in a while" (#1700): lines to show when their time
    /// comes, on this computer.
    memos: Vec<crate::memos::Memo>, local;
    /// Direct messages waiting for their reader to come online (#1641).
    held_for_online: Vec<crate::send_online::HeldMessage>, local;
    /// Drafts set aside from their composers (#1886), oldest first.
    drafts_aside: Vec<crate::drafts::AsideDraft>, local;
    /// When the W key's reply reminder comes due, by
    /// [`crate::nudges::After::key`] (#1625).
    nudge_default: String = "tomorrow".into();
    /// Hours after which a mention not yet handled is brought up again
    /// once (#1691); 0 never does.
    mention_reminder_hours: u32;
    /// How long a newly muted word stays muted, in hours; 0 for good
    /// (#1819).
    muted_word_hours: u32;
    /// Muted words that come off the list by themselves: the word and
    /// when, in ms (#1819).
    muted_word_ends: Vec<(String, i64)>;
    /// The unanswered reminder covers direct and group messages too,
    /// until the user writes back there (#1815).
    direct_reminder: bool;
    /// A question the user sends gets the default reply reminder (#2039).
    remind_questions: bool;
    /// While on Do not disturb, the first direct message from each
    /// person gets one automatic answer (#2041).
    dnd_reply: bool;
    /// Words that let a direct message or a mention of the user notify
    /// during Do not disturb and quiet hours (#2047).
    urgent_words: Vec<String>;
    /// Asks before a message that looks like it holds a key or token
    /// goes (#1504).
    secret_check: bool = true;
    /// One notification sums up what Do not disturb or quiet hours held
    /// back, when they end (#1509).
    paused_summary: bool = true;
    /// One notification sums up what arrived while the computer sat idle
    /// half an hour or more, when the user is back (#1795).
    away_summary: bool = true;
    /// Screen sharing mode holds notifications back, summed up when it
    /// ends (#1813).
    sharing_quiet: bool = true;
    /// Screen sharing mode hides direct and group messages in the
    /// sidebar (#1822).
    sharing_hides_direct: bool = true;
    /// Notifications quote the message; off, they say only who wrote
    /// and where, for sharing a screen (#1600).
    // Hidden for screen sharing here; another computer's file must not
    // show it again.
    notification_text: bool = true, local;
    /// Others see when the user is typing; off, Matty sends no typing
    /// events, while still showing other people's.
    send_typing: bool = true, local;
    /// The composer's formatting bar is hidden (Aa, Cmd/Ctrl+Alt+T), as
    /// Mattermost's "advanced_text_editor" preference (#219).
    hide_formatting: bool;
    /// Misspelled words in drafts get a wavy underline, as the desktop
    /// app's "Check spelling" does.
    check_spelling: bool = true;
    /// The installed dictionary to check with (`en_GB`), or `None` for the
    /// system language, as the desktop app's spell checker languages.
    spelling_language: Option<String>;
    /// Words added with "Add to Dictionary": never underlined.
    dictionary: Vec<String>;
    /// The statuses kept as presets in the status dialog (#1834).
    status_presets: Vec<StatusPreset>;
    display: MessageDisplay;
    /// How people's names read in messages, threads and profiles.
    name_format: NameFormat, local;
    /// Turns off the eases on panes, banners and disclosures (DESIGN.md §1)
    /// and holds animated emoji still; the OS reduced-motion setting does
    /// the same on its own.
    reduce_motion: bool;
    /// Link previews start collapsed: the account's `collapse_previews`
    /// display setting (#187).
    collapse_previews: bool, local;
    /// Website link previews show at all: the account's
    /// `display_settings/link_previews` (#998).
    link_previews: bool = true, local;
    /// Joins and leaves show: the account's `advanced_settings/join_leave`
    /// (#967).
    join_leave: bool = true, local;
    /// Seconds between notification emails: the account's
    /// `notifications/email_interval` (#999); 30 is immediately.
    email_interval: u32 = 30, local;
    /// How many direct messages the sidebar shows: the account's
    /// `sidebar_settings/limit_visible_dms_gms` (#966); 10000 is "All".
    visible_dms: usize = 40, local;
    /// How many show while the account never chose: 40, as in Mattermost,
    /// and 20 where Matty was used before it said 40.
    visible_dms_unset: usize = 40, local;
    /// Unread channels gather in their own section at the top of the
    /// sidebar: the account's `sidebar_settings/show_unread_section`
    /// (#966).
    unread_section: bool, local;
    /// A message's hover bar offers recent emoji as one-click reactions:
    /// the account's `display_settings/one_click_reactions_enabled`.
    quick_reactions: bool = true, local;
    /// Avatars on messages show their author's availability: the
    /// account's `display_settings/availability_status_on_posts`.
    avatar_status: bool = true, local;
    /// Names in compact messages take a color of their own: the
    /// account's `display_settings/colorize_usernames`.
    colorize_names: bool = true, local;
    /// A message from the last hour shows "12 min" for its time (#1805);
    /// on this computer.
    relative_times: bool, local;
    /// Shift+Esc asks before it marks the whole team read; off once the
    /// user ticks "Don't ask me again".
    ask_mark_all_read: bool = true;
    /// Welcome to Matty has been shown on this computer.
    welcome_seen: bool, local;
    /// An unread channel opens at its newest message rather than at the
    /// "New messages" line: the account's
    /// `advanced_settings/unread_scroll_position` is `start_from_newest`.
    open_at_newest: bool, local;
    /// A click on a message opens its thread: the account's
    /// `display_settings/click_to_reply`.
    click_to_reply: bool = true, local;
    /// Messages and the composer keep to a centered column: the account's
    /// `display_settings/channel_display_mode` is `centered`.
    centered: bool, local;
    /// Messages render their Markdown: the account's
    /// `advanced_settings/formatting`. Off, they show as typed.
    formatting: bool = true, local;
    /// Emoticons such as `:)` show as emoji: the account's
    /// `display_settings/render_emoticons_as_emoji`.
    emoticons: bool = true, local;
    /// Drafts sync to the server and the user's other devices: the
    /// account's `advanced_settings/sync_drafts`.
    sync_drafts: bool = true, local;
    /// Posts whose previews the user opened or closed against
    /// [`collapse_previews`](Self::collapse_previews), oldest first, at most
    /// [`PREVIEW_CHOICES`].
    preview_choices: Vec<PreviewChoice>, local;
    /// The server shown now, one of [`servers`](Self::servers).
    account: Option<SavedAccount>, local;
    /// Every server signed in to, in rail order (#206).
    servers: Vec<SavedAccount>, local;
    /// Servers whose check went through, newest first.
    recent_servers: Vec<RecentServer>, local;
    /// The channel last shown on each server, by account
    /// [`data_key`](SavedAccount::data_key): sync fetches its posts with the
    /// account at the next launch, before the sidebar has picked it.
    opens_on: std::collections::BTreeMap<String, String>, local;
    /// Where the user last was on each server, by account
    /// [`data_key`](SavedAccount::data_key): the next launch opens there.
    last_places: std::collections::BTreeMap<String, ServerPlaces>, local;
    /// The last searches, newest first, at most [`RECENT_SEARCHES`] (#129).
    recent_searches: Vec<String>, local;
    /// Who the user mentioned lately, as (account, username), newest last,
    /// at most [`RECENT_MENTIONS`] (#1892).
    recent_mentions: Vec<(String, String)>, local;
    /// The palette's last picks, newest first, by their stable value (a
    /// keymap row's English label or a menu id), at most
    /// [`crate::palette::RECENT`] (#1714).
    recent_commands: Vec<String>;
    /// Searches pinned above the recent ones, at most [`PINNED_SEARCHES`]
    /// (#1590); they never rotate out, and a full list takes no more.
    pinned_searches: Vec<String>, local;
    /// The names the user gave pinned searches, as (query, name) (#1884).
    search_names: Vec<(String, String)>, local;
    /// Messages the user hid on this device, oldest first, at most
    /// [`HIDDEN_POSTS`] (#1566).
    hidden_posts: Vec<String>, local;
    /// Channels where a message waits for "Send here?" before it goes,
    /// by channel id (#1669).
    guarded_channels: Vec<String>, local;
    /// Asks before each message in a channel with guests or shared with
    /// another organization (#1812).
    guard_outside: bool, local;
    /// Channels where the user turned that question off (#1812).
    unguarded_channels: Vec<String>, local;
    /// Channels that stay unread when opened, until marked read, by
    /// channel id (#1852).
    keep_unread: Vec<String>, local;
    /// Channels whose header changes notify, by channel id (#2032).
    header_watch: Vec<String>, local;
    /// Channels where someone joining notifies, by channel id (#2036).
    join_watch: Vec<String>, local;
    /// Teams muted for the user, by id (#1855): no unread mark, and only
    /// mentions notify.
    muted_teams: Vec<String>, local;
    /// For a while only this channel notifies (#1898): its id, its name,
    /// and when that ends, in Unix milliseconds.
    notify_only: Option<(String, String, i64)>, local;
    /// Channels where the user's keywords don't notify, by channel id
    /// (#1672).
    keywords_ignored: Vec<String>, local;
    /// Channels that notify at most once every
    /// [`crate::main_window::NOTIFY_SPACING_MINUTES`], by channel id
    /// (#1711).
    notify_spaced: Vec<String>, local;
    /// Followed threads whose replies don't notify, by root post id,
    /// newest last, at most [`MUTED_THREADS`] (#1720).
    muted_threads: Vec<String>, local;
    /// Channels whose bot and integration posts the user hid, by channel
    /// id (#1678).
    integrations_hidden: Vec<String>, local;
    /// Channels whose join and leave messages the user hid, by channel
    /// id (#1722).
    activity_hidden: Vec<String>, local;
    /// Channels whose header, purpose and name change notes the user hid,
    /// by channel id (#1758); their own changes still show.
    changes_hidden: Vec<String>, local;
    /// Categories muted for a while on this computer (#1763): the
    /// category id and when its mute ends, in Unix milliseconds.
    category_mutes: Vec<(String, i64)>, local;
    /// Words that notify the user in one channel only (#1769), by
    /// channel id; on this computer.
    channel_keywords: Vec<(String, Vec<String>)>, local;
    /// Where an unread channel opens, by channel id, over
    /// `open_at_newest` (#1773): true at the newest message, false where
    /// the user left off. On this computer.
    opens_at: Vec<(String, bool)>, local;
    /// How messages show in one channel, by channel id, over `display`
    /// (#1804). On this computer.
    display_here: Vec<(String, MessageDisplay)>, local;
    /// People whose channel messages don't notify on this computer, by
    /// user id (#1740); their direct messages and mentions still do.
    quiet_people: Vec<String>, local;
    /// The day (`YYYY-MM-DD`) this computer last said which saved
    /// messages were due (#1744), so it says so once a day.
    due_told_on: String, local;
    /// Since when Do not disturb with no end has been on, as (account,
    /// ms), and the day it was last pointed out (#1893).
    dnd_since: Option<(String, i64)>, local;
    dnd_told_on: String, local;
    /// Users, by id, whose Do not disturb came on with their status, so
    /// clearing the status turns it off again (#1802).
    paused_by_status: Vec<String>, local;
    /// Channels whose private note shows above the message box, by
    /// channel id (#1732).
    notes_on_composer: Vec<String>, local;
    /// Channels whose link previews start collapsed, whatever
    /// [`collapse_previews`](Self::collapse_previews) says, by channel id
    /// (#1718).
    previews_collapsed_in: Vec<String>, local;
    /// Saved replies pinned to a channel, first in its picker: channel id
    /// to the replies' slots, in the order pinned (#1681).
    reply_pins: std::collections::BTreeMap<String, Vec<i64>>, local;
    /// Threads whose "Waiting on" line the user put away, by root id,
    /// oldest first, at most [`WAITING_DISMISSED`] (#1619). An edit that
    /// names new people does not bring the line back: the user said the
    /// thread needs no answer.
    waiting_dismissed: Vec<String>, local;
    /// Emoji picked, most used first and the latest first among equals,
    /// at most [`EMOJI_USAGE`] (#209). Names are in the default tone.
    emoji_usage: Vec<EmojiUse>, local;
    /// The picker's skin tone, 0 the lightest; `None` is the default
    /// yellow (#209).
    skin_tone: Option<usize>;
    /// Calls' microphone and speakers, by the system's id and with the
    /// name it had, or `None` for the system's own choice.
    call_microphone: Option<SoundDevice>, local;
    call_speaker: Option<SoundDevice>, local;
    /// Calls start with the microphone off.
    call_start_muted: bool = true;
    /// Calls in direct and group messages ring.
    call_ring: bool = true;
    /// Say so when the user talks in a call while muted.
    call_muted_notice: bool = true;
    /// Channels and threads in their own windows (#222).
    popouts: Vec<PopOutPlace>, local;
    /// Split view's second pane, one per server (#222).
    splits: Vec<SplitPlace>, local;
    /// Other links' browser, on this computer (#2458).
    links: LinksSettings, local;
    /// Keys written by another Matty version, kept as they were.
    #[serde(flatten)]
    unknown: serde_json::Map<String, serde_json::Value>, local;
}

/// How many searches the Search pane offers again.
pub const RECENT_SEARCHES: usize = 10;
/// The longest name a pinned search takes, in characters (#1884).
pub const SEARCH_NAME_MAX: usize = 60;

/// How many searches [`Settings::pinned_searches`] keeps.
pub const PINNED_SEARCHES: usize = 20;

/// How many hidden messages [`Settings::hidden_posts`] keeps.
pub const HIDDEN_POSTS: usize = 200;

/// How many threads [`Settings::waiting_dismissed`] keeps.
pub const WAITING_DISMISSED: usize = 200;

/// How often an emoji was picked (#209).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmojiUse {
    pub name: String,
    pub count: u32,
}

/// How many picked emoji [`Settings::emoji_usage`] remembers.
pub const EMOJI_USAGE: usize = 100;

/// Whether `list` has `id`.
pub(crate) fn listed(list: &[String], id: &str) -> bool {
    list.iter().any(|kept| kept == id)
}

/// Puts `id` last in `list`, once, or takes it out.
pub(crate) fn list(list: &mut Vec<String>, id: &str, on: bool) {
    list.retain(|kept| kept != id);
    if on {
        list.push(id.to_owned());
    }
}

/// Drops the oldest of `list`, its first, past `most`.
pub(crate) fn keep_newest<T>(list: &mut Vec<T>, most: usize) {
    list.drain(..list.len().saturating_sub(most));
}

fn chosen<'a, T>(choices: &'a [(String, T)], id: &str) -> Option<&'a T> {
    let mut choices = choices.iter();
    choices.find_map(|(kept, choice)| (kept == id).then_some(choice))
}

/// Sets what `choices` holds for `id`, or forgets it.
pub(crate) fn choose<T>(choices: &mut Vec<(String, T)>, id: &str, choice: Option<T>) {
    choices.retain(|(kept, _)| kept != id);
    choices.extend(choice.map(|choice| (id.to_owned(), choice)));
}

impl Settings {
    /// Keeps `roots` followed from now on (#1899), the newest 200.
    pub fn keep_followed(&mut self, roots: &[gpui_kit::SharedString]) {
        for root in roots {
            list(&mut self.keep_followed, root, true);
        }
        keep_newest(&mut self.keep_followed, KEEP_FOLLOWED);
    }

    /// The channel that alone notifies right now (#1898), if any.
    pub fn notify_only_from(&self, now_ms: i64) -> Option<&str> {
        self.notify_only
            .as_ref()
            .filter(|(_, _, until)| *until > now_ms)
            .map(|(channel, _, _)| channel.as_str())
    }

    /// Whether the server `data_key` names has its notifications paused
    /// at `now_ms`.
    pub fn server_paused(&self, data_key: &str, now_ms: i64) -> bool {
        self.paused_servers
            .get(data_key)
            .is_some_and(|until| *until > now_ms)
    }

    /// Counts a pick of `name`: it moves ahead of every emoji picked as
    /// often or less, so ties go to the latest.
    pub fn count_emoji(&mut self, name: &str) {
        let count = match self.emoji_usage.iter().position(|seen| seen.name == name) {
            Some(at) => self.emoji_usage.remove(at).count + 1,
            None => 1,
        };
        let at = self
            .emoji_usage
            .iter()
            .position(|seen| seen.count <= count)
            .unwrap_or(self.emoji_usage.len());
        self.emoji_usage.insert(
            at,
            EmojiUse {
                name: name.to_owned(),
                count,
            },
        );
        self.emoji_usage.truncate(EMOJI_USAGE);
    }

    /// Puts away the "Waiting on" line of the thread `root_id`; past
    /// [`WAITING_DISMISSED`] the oldest comes back.
    pub fn dismiss_waiting(&mut self, root_id: &str) {
        if !listed(&self.waiting_dismissed, root_id) {
            self.waiting_dismissed.push(root_id.to_owned());
            keep_newest(&mut self.waiting_dismissed, WAITING_DISMISSED);
        }
    }

    /// Shows the "Waiting on" line of the thread `root_id` again (#1624).
    pub fn show_waiting(&mut self, root_id: &str) {
        list(&mut self.waiting_dismissed, root_id, false);
    }

    /// Hides the message `post_id` on this device, or shows it again;
    /// past [`HIDDEN_POSTS`] the oldest comes back.
    pub fn hide_post(&mut self, post_id: &str, hide: bool) {
        list(&mut self.hidden_posts, post_id, hide);
        keep_newest(&mut self.hidden_posts, HIDDEN_POSTS);
    }

    /// When the category `id`'s mute ends, if it was muted for a while
    /// (#1763).
    pub fn category_mute_end(&self, id: &str) -> Option<i64> {
        chosen(&self.category_mutes, id).copied()
    }

    /// Whether a message to `channel_id` asks before it goes (#1669).
    pub fn guards(&self, channel_id: &str) -> bool {
        listed(&self.guarded_channels, channel_id)
    }

    /// Whether a message to `channel_id` asks before it goes, counting
    /// the rule for channels others can read (#1812): `outside` when
    /// it has guests or is shared with another organization.
    pub fn guards_in(&self, channel_id: &str, outside: bool) -> bool {
        self.guards(channel_id)
            || (self.guard_outside && outside && !listed(&self.unguarded_channels, channel_id))
    }

    /// Asks before sending to `channel_id`, or stops asking; stopping
    /// also overrides the rule for channels others can read (#1812).
    pub fn guard_channel(&mut self, channel_id: &str, guard: bool) {
        list(&mut self.guarded_channels, channel_id, guard);
        list(&mut self.unguarded_channels, channel_id, !guard);
    }

    /// Whether opening `channel_id` leaves it unread (#1852).
    pub fn keeps_unread(&self, channel_id: &str) -> bool {
        listed(&self.keep_unread, channel_id)
    }

    /// Whether quiet threads were unfollowed in `team` on `day`.
    pub fn quiet_unfollowed(&self, day: &str, team: &str) -> bool {
        let mut done = self.quiet_unfollowed_on.split(' ');
        done.next() == Some(day) && done.any(|id| id == team)
    }

    /// Notes that quiet threads were unfollowed in `team` on `day`.
    pub fn set_quiet_unfollowed(&mut self, day: &str, team: &str) {
        if self.quiet_unfollowed_on.split(' ').next() != Some(day) {
            self.quiet_unfollowed_on = day.to_owned();
        }
        self.quiet_unfollowed_on = format!("{} {team}", self.quiet_unfollowed_on);
    }

    /// Keeps `channel_id` unread when opened, or stops (#1852).
    pub fn set_keep_unread(&mut self, channel_id: &str, keep: bool) {
        list(&mut self.keep_unread, channel_id, keep);
    }

    /// Whether a header change in `channel_id` notifies (#2032).
    pub fn watches_header(&self, channel_id: &str) -> bool {
        listed(&self.header_watch, channel_id)
    }

    /// Whether someone joining `channel_id` notifies (#2036).
    pub fn watches_joins(&self, channel_id: &str) -> bool {
        listed(&self.join_watch, channel_id)
    }

    /// Notifies about people joining `channel_id`, or stops (#2036).
    pub fn set_join_watch(&mut self, channel_id: &str, watch: bool) {
        list(&mut self.join_watch, channel_id, watch);
    }

    /// Notifies about header changes in `channel_id`, or stops (#2032).
    pub fn set_header_watch(&mut self, channel_id: &str, watch: bool) {
        list(&mut self.header_watch, channel_id, watch);
    }

    /// The saved replies pinned to `channel_id`, in the order pinned.
    pub fn reply_pins(&self, channel_id: &str) -> &[i64] {
        self.reply_pins
            .get(channel_id)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    pub fn pin_reply(&mut self, channel_id: &str, slot: i64, pin: bool) {
        let pins = self.reply_pins.entry(channel_id.to_owned()).or_default();
        pins.retain(|pinned| *pinned != slot);
        if pin {
            pins.push(slot);
        }
        if pins.is_empty() {
            self.reply_pins.remove(channel_id);
        }
    }

    /// Forgets the deleted reply in `slot` wherever it was pinned.
    pub fn drop_reply_pins(&mut self, slot: i64) {
        for pins in self.reply_pins.values_mut() {
            pins.retain(|pinned| *pinned != slot);
        }
        self.reply_pins.retain(|_, pins| !pins.is_empty());
    }

    /// Mutes or unmutes the thread under `root_id`; the oldest mutes go
    /// first past [`MUTED_THREADS`].
    pub fn mute_thread(&mut self, root_id: &str, muted: bool) {
        list(&mut self.muted_threads, root_id, muted);
        keep_newest(&mut self.muted_threads, MUTED_THREADS);
    }

    /// Where `channel_id` opens when unread (#1773): `Some(true)` at the
    /// newest message, `Some(false)` where the user left off, `None` as
    /// `open_at_newest` says.
    pub fn opens_at_newest(&self, channel_id: &str) -> Option<bool> {
        chosen(&self.opens_at, channel_id).copied()
    }

    /// Sets where `channel_id` opens; `None` follows the default again.
    pub fn set_opens_at(&mut self, channel_id: &str, newest: Option<bool>) {
        choose(&mut self.opens_at, channel_id, newest);
    }

    /// How messages show in `channel_id` (#1804); `None` follows
    /// `display`.
    pub fn display_in(&self, channel_id: &str) -> Option<MessageDisplay> {
        chosen(&self.display_here, channel_id).copied()
    }

    /// Sets how messages show in `channel_id`; `None` follows `display`.
    pub fn set_display_in(&mut self, channel_id: &str, display: Option<MessageDisplay>) {
        choose(&mut self.display_here, channel_id, display);
    }

    /// The words that notify the user in `channel_id` only (#1769).
    pub fn channel_words(&self, channel_id: &str) -> Vec<String> {
        let words = chosen(&self.channel_keywords, channel_id);
        words.cloned().unwrap_or_default()
    }

    /// Sets the words that notify the user in `channel_id` only, from
    /// what the field holds: separated by commas, blanks and repeats
    /// left out.
    pub fn set_channel_words(&mut self, channel_id: &str, typed: &str) {
        let words = matty_notify::typed_words(typed);
        let words = (!words.is_empty()).then_some(words);
        choose(&mut self.channel_keywords, channel_id, words);
    }

    /// Puts `query` first among the recent searches, once, ignoring case.
    pub fn remember_search(&mut self, query: &str) {
        let query = query.trim();
        if query.is_empty() {
            return;
        }
        self.recent_searches
            .retain(|seen| !seen.eq_ignore_ascii_case(query));
        // A pinned search already has its place.
        if self
            .pinned_searches
            .iter()
            .any(|pinned| pinned.eq_ignore_ascii_case(query))
        {
            return;
        }
        self.recent_searches.insert(0, query.to_owned());
        self.recent_searches.truncate(RECENT_SEARCHES);
    }

    /// Pins `query` above the recent searches, or puts it back among them.
    pub fn pin_search(&mut self, query: &str, pin: bool) {
        let query = query.trim();
        if query.is_empty() {
            return;
        }
        if pin && self.pinned_searches.len() >= PINNED_SEARCHES {
            return;
        }
        self.pinned_searches
            .retain(|seen| !seen.eq_ignore_ascii_case(query));
        if !pin {
            self.name_search(query, "");
        }
        if pin {
            self.recent_searches
                .retain(|seen| !seen.eq_ignore_ascii_case(query));
            self.pinned_searches.push(query.to_owned());
        } else {
            self.remember_search(query);
        }
    }

    /// The name the user gave the pinned search `query`, if any (#1884).
    pub fn search_name(&self, query: &str) -> Option<&str> {
        self.search_names
            .iter()
            .find(|(named, _)| named.eq_ignore_ascii_case(query.trim()))
            .map(|(_, name)| name.as_str())
    }

    /// Names the search `query`, or takes its name away when `name` is
    /// empty.
    pub fn name_search(&mut self, query: &str, name: &str) {
        let (query, name) = (query.trim(), name.trim());
        self.search_names
            .retain(|(named, _)| !named.eq_ignore_ascii_case(query));
        if !query.is_empty() && !name.is_empty() {
            let name: String = name.chars().take(SEARCH_NAME_MAX).collect();
            self.search_names.push((query.to_owned(), name));
        }
    }

    /// Puts `url` first among the recent servers under `name`, dropping
    /// its older entry and any past [`RECENT_SERVERS`].
    pub fn remember_server(&mut self, url: &str, name: &str) {
        self.recent_servers
            .retain(|server| !server.url.eq_ignore_ascii_case(url));
        self.recent_servers.insert(
            0,
            RecentServer {
                url: url.to_string(),
                name: name.to_string(),
            },
        );
        self.recent_servers.truncate(RECENT_SERVERS);
    }

    /// The sounds notifications play here: the system's where the
    /// Mattermost ones would not keep to its notification rules
    /// ([`matty_notify::MATTERMOST_SOUNDS`]), whatever was saved.
    pub fn sound_style(&self) -> matty_notify::SoundStyle {
        if self.mattermost_sounds && matty_notify::MATTERMOST_SOUNDS {
            matty_notify::SoundStyle::Mattermost
        } else {
            matty_notify::SoundStyle::System
        }
    }

    /// The defaults Matty 1.0 had, for someone who used it before: what a
    /// settings file does not say, and what a file that cannot be read gets.
    /// [`Settings::default`] is what a new install starts with.
    pub fn before_1_1() -> Self {
        Self {
            clock: ClockFormat::TwentyFourHour,
            date_style: crate::clock::DateStyle::MonthFirst,
            quiet_thread_check: true,
            visible_dms: 20,
            visible_dms_unset: 20,
            ..Self::default()
        }
    }

    /// Whether someone changed what `of` reads: it is neither today's
    /// default nor the one Matty 1.0 left them with.
    pub fn changed<T: PartialEq>(&self, of: impl Fn(&Self) -> T) -> bool {
        let value = of(self);
        value != of(&Self::default()) && value != of(&Self::before_1_1())
    }

    /// The settings another computer can take (#1587): everything but
    /// what [`take_local`](Self::take_local) keeps to this one.
    pub fn portable(&self) -> Self {
        let mut portable = self.clone();
        portable.take_local(&Settings::default());
        portable
    }

    /// `imported`, with what stays on this computer taken from `self`.
    pub fn with_imported(&self, mut imported: Self) -> Self {
        imported.take_local(self);
        imported.sanitize()
    }

    /// Clamps values a hand-edited file could put out of range.
    fn sanitize(mut self) -> Self {
        let clamp = |value: f32, min: f32, max: f32, default: f32| {
            if value.is_finite() {
                value.clamp(min, max)
            } else {
                default
            }
        };
        self.sidebar_width = clamp(
            self.sidebar_width,
            SIDEBAR_MIN,
            SIDEBAR_MAX,
            SIDEBAR_DEFAULT,
        );
        self.right_pane_width = clamp(
            self.right_pane_width,
            RIGHT_PANE_MIN,
            RIGHT_PANE_MAX,
            RIGHT_PANE_DEFAULT,
        );
        self.threads_list_width = clamp(
            self.threads_list_width,
            crate::style::metrics::THREADS_LIST_MIN,
            f32::MAX,
            crate::style::metrics::THREADS_LIST_WIDTH,
        );
        self.text_scale = clamp(self.text_scale, 0.8, 1.5, 1.);
        self.zoom = clamp(self.zoom, ZOOM_MIN, ZOOM_MAX, 1.);
        for split in &mut self.splits {
            split.ratio = clamp(split.ratio, 0.1, 0.9, 0.5);
        }
        self.recent_servers.truncate(RECENT_SERVERS);
        self.migrate_servers();
        if !self.graphite_default_restored {
            if self.theme_source == ThemeSource::Mattermost {
                self.theme_source = ThemeSource::Matty;
            }
            self.graphite_default_restored = true;
        }
        keep_newest(&mut self.preview_choices, PREVIEW_CHOICES);
        self
    }

    /// Whether `post_id`'s link previews show collapsed, in `channel_id`
    /// when it is known: the post's own choice, else the channel's, else
    /// the account's default.
    pub fn previews_collapsed(&self, post_id: &str, channel_id: Option<&str>) -> bool {
        self.preview_choices
            .iter()
            .find(|choice| choice.post_id == post_id)
            .map_or(self.previews_collapsed_by_default(channel_id), |choice| {
                choice.collapsed
            })
    }

    /// Whether previews in `channel_id` start collapsed (#1718).
    pub fn previews_collapsed_by_default(&self, channel_id: Option<&str>) -> bool {
        self.collapse_previews
            || channel_id.is_some_and(|id| listed(&self.previews_collapsed_in, id))
    }

    /// Whether links to `url`'s site show no preview: its host, or one it
    /// is a subdomain of, is muted. Hosts compare whole labels, so
    /// muting `example.com` spares `notexample.com`.
    pub fn preview_muted(&self, url: &str) -> bool {
        let Some(host) = preview_host(url) else {
            return false;
        };
        self.preview_muted_sites
            .iter()
            .any(|site| on_site(&host, site))
    }

    /// Always loads, or again asks before loading, pictures from `host`'s
    /// site (#1774).
    pub fn trust_images(&mut self, host: &str, trusted: bool) {
        let on = trusted && !host.is_empty();
        list(&mut self.image_sites, &host.to_lowercase(), on);
        keep_newest(&mut self.image_sites, PREVIEW_MUTED_MAX);
    }

    /// Stops or restarts previews of links to `host`'s site.
    pub fn mute_previews(&mut self, host: &str, muted: bool) {
        let on = muted && !host.is_empty();
        list(&mut self.preview_muted_sites, &host.to_lowercase(), on);
        keep_newest(&mut self.preview_muted_sites, PREVIEW_MUTED_MAX);
    }

    /// Remembers that the user collapsed or expanded `post_id`'s previews.
    /// A choice that matches the default is forgotten.
    pub fn choose_previews(&mut self, post_id: &str, channel_id: Option<&str>, collapsed: bool) {
        self.preview_choices
            .retain(|choice| choice.post_id != post_id);
        if collapsed != self.previews_collapsed_by_default(channel_id) {
            self.preview_choices.push(PreviewChoice {
                post_id: post_id.to_string(),
                collapsed,
            });
        }
        keep_newest(&mut self.preview_choices, PREVIEW_CHOICES);
    }
}

/// How many muted threads are kept (#1720); the oldest go first.
pub const MUTED_THREADS: usize = 200;

/// How many posts' preview choices are kept; the oldest go first.
pub const PREVIEW_CHOICES: usize = 500;

/// One post's previews, opened or closed by the user.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewChoice {
    pub post_id: String,
    pub collapsed: bool,
}

/// What [`load`] found on disk.
#[derive(Debug, PartialEq)]
pub enum Loaded {
    /// No file yet: defaults.
    Missing,
    /// The file parsed.
    Read,
    /// The file is there but could not be read, so it must not be written.
    Unreadable,
    /// The file is not a settings object; it was moved aside to this path and defaults are used.
    Corrupt(PathBuf),
}

/// The default settings file: `<config dir>/Matty/settings.json`.
pub fn default_path() -> Option<PathBuf> {
    // On the web this names the `localStorage` entry instead.
    #[cfg(target_family = "wasm")]
    return Some(PathBuf::from("Matty/settings.json"));
    #[cfg(not(target_family = "wasm"))]
    dirs::config_dir().map(|dir| dir.join("Matty").join("settings.json"))
}

/// The key a settings export file carries, so a style or any other JSON
/// is not taken for one (a `Settings` reads any object, filling defaults).
const EXPORT_KEY: &str = "matty_settings";

pub fn export_text(settings: &Settings) -> String {
    let file = serde_json::json!({ EXPORT_KEY: 1, "settings": settings.portable() });
    serde_json::to_string_pretty(&file).unwrap_or_default()
}

/// The settings in an export file's `text`; `None` for anything else.
pub fn import_text(text: &str) -> Option<Settings> {
    let file: Value = serde_json::from_str(text).ok()?;
    file.get(EXPORT_KEY)?;
    from_json(file.get("settings")?).ok()
}

/// The settings in `value`, read back from its text: reading them straight
/// from a [`Value`] compiles a second copy of the largest function in the
/// web download.
fn from_json(value: &Value) -> Result<Settings, serde_json::Error> {
    serde_json::from_slice(&serde_json::to_vec(value)?)
}

/// `value` with as little left out as `ok` accepts: a setting only a newer
/// Matty knows goes alone, not the settings beside it. `None` when nothing
/// of it can stay.
fn salvage(value: Value, ok: &dyn Fn(&Value) -> bool) -> Option<Value> {
    if ok(&value) {
        return Some(value);
    }
    let kept = match value {
        Value::Object(map) if ok(&Value::Object(Default::default())) => {
            // Each key can stand alone, so each is tried alone.
            let one = |key: &str, value: &Value| {
                Value::Object([(key.to_owned(), value.clone())].into_iter().collect())
            };
            map.into_iter()
                .filter_map(|(key, value)| {
                    let kept = salvage(value, &|value| ok(&one(&key, value)))?;
                    Some((key, kept))
                })
                .collect()
        }
        // Some keys are required, as an account's address is: drop the one
        // it reads without.
        Value::Object(map) => map.keys().find_map(|key| {
            let mut rest = map.clone();
            rest.remove(key);
            Some(Value::Object(rest)).filter(ok)
        })?,
        Value::Array(items) if ok(&Value::Array(Vec::new())) => items
            .into_iter()
            .filter_map(|item| salvage(item, &|item| ok(&Value::Array(vec![item.clone()]))))
            .collect(),
        _ => return None,
    };
    Some(kept).filter(ok)
}

/// The settings in a file's `bytes`, without the values this version cannot
/// read. An error when the bytes are not a JSON object.
fn parse(bytes: &[u8]) -> Result<Settings, serde_json::Error> {
    let error = match serde_json::from_slice::<Settings>(bytes) {
        Ok(settings) => return Ok(settings),
        Err(error) => error,
    };
    let value: Value = serde_json::from_slice(bytes)?;
    let kept = value
        .is_object()
        .then(|| salvage(value, &|value| from_json(value).is_ok()))
        .flatten();
    match kept.as_ref().map(from_json) {
        Some(Ok(settings)) => {
            tracing::warn!(%error, "left out settings this version cannot read");
            Ok(settings)
        }
        _ => Err(error),
    }
}

/// Reads settings from `path`, without the values this version cannot read.
/// No file means a new install, which starts with today's defaults; anyone
/// with a file keeps the ones they had ([`Settings::before_1_1`]).
/// A file that is not JSON is renamed to
/// `settings.json.corrupt-<unix seconds>` so the user's data is not lost.
pub fn load(path: &Path) -> (Settings, Loaded) {
    #[cfg(target_family = "wasm")]
    let bytes = crate::web_storage::get(&path.to_string_lossy()).map(String::into_bytes);
    #[cfg(not(target_family = "wasm"))]
    let bytes = std::fs::read(path);
    let bytes = match bytes {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return (Settings::default(), Loaded::Missing);
        }
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "could not read settings; changes are not saved");
            return (Settings::before_1_1(), Loaded::Unreadable);
        }
    };
    #[cfg(target_family = "wasm")]
    web_pending::saw(String::from_utf8_lossy(&bytes).into_owned());
    match parse(&bytes) {
        Ok(settings) => (settings.sanitize(), Loaded::Read),
        Err(error) => {
            let stamp = web_time::SystemTime::now()
                .duration_since(web_time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_secs());
            let mut aside = path.as_os_str().to_owned();
            aside.push(format!(".corrupt-{stamp}"));
            let aside = PathBuf::from(aside);
            tracing::warn!(
                path = %path.display(),
                kept_as = %aside.display(),
                %error,
                "settings file is not valid; using defaults"
            );
            #[cfg(target_family = "wasm")]
            let moved =
                crate::web_storage::set(&aside.to_string_lossy(), &String::from_utf8_lossy(&bytes))
                    .and_then(|()| crate::web_storage::remove(&path.to_string_lossy()));
            #[cfg(not(target_family = "wasm"))]
            let moved = std::fs::rename(path, &aside);
            if let Err(error) = moved {
                tracing::warn!(%error, "could not move the corrupt settings aside");
            }
            (Settings::before_1_1(), Loaded::Corrupt(aside))
        }
    }
}

/// Settings that say where one window is, not how Matty behaves. Two tabs
/// of a browser each keep their own, and the last to save leaves its own
/// for the next launch.
#[cfg(any(target_family = "wasm", test))]
const PLACES: [&str; 4] = ["window", "last_places", "popouts", "splits"];

/// The settings to keep when two tabs of a browser both hold some, as
/// JSON: `theirs` is what the other tab saved, `ours` what this tab has,
/// and `base` what was saved when this tab last looked (`None`: nothing).
/// A setting this tab changed since then stays, and every other one is the
/// other tab's. A sign-in or sign-out in the other tab always stands: this
/// tab's older list of servers must not undo it.
///
/// `None` when either side is not a JSON object.
#[cfg(any(target_family = "wasm", test))]
fn merged(base: Option<&str>, ours: &str, theirs: &str) -> Option<String> {
    type Object = serde_json::Map<String, Value>;
    let object = |text: &str| match serde_json::from_str(text) {
        Ok(Value::Object(object)) => Some(object),
        _ => None,
    };
    let account = |account: &Value| {
        Some((
            account.get("server")?.as_str()?.to_owned(),
            account.get("user_id")?.as_str()?.to_owned(),
        ))
    };
    let signed_in = |settings: &Object| {
        let mut servers: Vec<_> = settings
            .get("servers")
            .and_then(Value::as_array)
            .map(|servers| servers.iter().filter_map(account).collect())
            .unwrap_or_default();
        servers.sort();
        servers
    };
    let ours = object(ours)?;
    let theirs = object(theirs)?;
    let base = match base {
        Some(base) => object(base)?,
        None => object(&serde_json::to_string(&Settings::default().sanitize()).ok()?)?,
    };
    let accounts_changed = signed_in(&base) != signed_in(&theirs);
    let mut merged = Object::new();
    for key in ours.keys().chain(theirs.keys()) {
        if merged.contains_key(key) {
            continue;
        }
        let mine = match key.as_str() {
            "account" => true,
            "servers" => !accounts_changed && ours.get(key) != base.get(key),
            key if PLACES.contains(&key) => true,
            _ => ours.get(key) != base.get(key),
        };
        let value = if mine { ours.get(key) } else { theirs.get(key) };
        if let Some(value) = value {
            merged.insert(key.clone(), value.clone());
        }
    }
    // The server on screen is this tab's own, while it is still signed in.
    let shown = merged.get("account").and_then(account);
    if !shown.is_some_and(|shown| signed_in(&merged).contains(&shown)) {
        match theirs.get("account") {
            Some(account) => merged.insert("account".to_owned(), account.clone()),
            None => merged.remove("account"),
        };
    }
    serde_json::to_string_pretty(&Value::Object(merged)).ok()
}

/// Writes settings atomically: a temporary file in the same directory, then a rename.
pub fn save(path: &Path, settings: &Settings) -> io::Result<()> {
    #[cfg(target_family = "wasm")]
    {
        let json = serde_json::to_string_pretty(settings).map_err(io::Error::other)?;
        crate::web_storage::set(&path.to_string_lossy(), &json)
    }
    #[cfg(not(target_family = "wasm"))]
    save_file(path, settings)
}

#[cfg(not(target_family = "wasm"))]
fn save_file(path: &Path, settings: &Settings) -> io::Result<()> {
    let dir = path.parent().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "settings path has no parent")
    })?;
    std::fs::create_dir_all(dir)?;
    let json = serde_json::to_vec_pretty(settings).map_err(io::Error::other)?;
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);
    std::fs::write(&temporary, json)?;
    std::fs::rename(&temporary, path)
}

#[cfg(not(target_family = "wasm"))]
#[derive(Default)]
struct NativeSave {
    revision: u64,
    written: Arc<Mutex<u64>>,
}

#[cfg(not(target_family = "wasm"))]
fn write_revision(
    written: &Mutex<u64>,
    revision: u64,
    path: &Path,
    settings: &Settings,
) -> io::Result<()> {
    // The mutex covers the shared temporary file as well as the revision.
    // A background write already in flight must not overwrite a newer save.
    let mut written = written.lock().unwrap_or_else(|error| error.into_inner());
    if revision > *written {
        save(path, settings)?;
        *written = revision;
    }
    Ok(())
}

/// Emitted once per change, after the in-memory settings are updated.
#[derive(Clone, Debug)]
pub struct SettingsChanged;

/// The app's settings, shared through a GPUI global.
pub struct SettingsStore {
    settings: Settings,
    path: Option<PathBuf>,
    /// The pending write. Replacing it cancels the previous one, so a window
    /// drag produces one write when it settles, not one per frame.
    save: Option<Task<()>>,
    #[cfg(not(target_family = "wasm"))]
    native_save: NativeSave,
    /// In the preview, the pop-outs and splits as the file had them. The
    /// preview's own, under no server, last for the run: every write puts
    /// these back in their place.
    kept_places: Option<(Vec<PopOutPlace>, Vec<SplitPlace>)>,
}

/// How long settings must stay unchanged before they are written.
const SAVE_DELAY: Duration = Duration::from_millis(400);

impl EventEmitter<SettingsChanged> for SettingsStore {}

struct GlobalSettings(Entity<SettingsStore>);
impl Global for GlobalSettings {}

/// The settings as they are now; the defaults where no store is installed
/// (views built in tests may have none).
pub fn get(cx: &App) -> &Settings {
    static DEFAULTS: std::sync::LazyLock<Settings> = std::sync::LazyLock::new(Settings::default);
    cx.try_global::<GlobalSettings>()
        .map_or_else(|| &*DEFAULTS, |store| store.0.read(cx).get())
}

/// Applies `change` to the settings, as [`SettingsStore::update`] does.
pub fn change(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    if let Some(store) = SettingsStore::try_global(cx) {
        store.update(cx, |store, cx| store.update(cx, change));
    }
}

/// Applies `change` as [`SettingsStore::note`] does: written, but told to
/// nobody, so nothing is redrawn for it.
pub fn note(cx: &mut App, change: impl FnOnce(&mut Settings)) {
    if let Some(store) = SettingsStore::try_global(cx) {
        store.update(cx, |store, cx| store.note(cx, change));
    }
}

impl SettingsStore {
    /// Loads settings from `path` (or keeps them in memory only when `None`)
    /// and installs the store as a global.
    pub fn init(path: Option<PathBuf>, cx: &mut App) -> Entity<Self> {
        Self::init_for(path, crate::preview::enabled(), cx)
    }

    /// [`init`](Self::init), saying whether this is the preview: it opens
    /// with no saved pop-outs or splits and writes none.
    fn init_for(path: Option<PathBuf>, preview: bool, cx: &mut App) -> Entity<Self> {
        let (mut settings, loaded) = path
            .as_deref()
            // Kept in memory only (tests): nothing drawn hangs on the
            // computer's region.
            .map_or_else(|| (Settings::before_1_1(), Loaded::Missing), load);
        // The real file is still there: defaults must not replace it.
        let path = path.filter(|_| loaded != Loaded::Unreadable);
        let kept_places = preview.then(|| {
            (
                std::mem::take(&mut settings.popouts),
                std::mem::take(&mut settings.splits),
            )
        });
        let store = cx.new(|cx| {
            #[cfg(target_family = "wasm")]
            if path.is_some() && kept_places.is_none() {
                Self::follow_other_tabs(cx);
            }
            #[cfg(not(target_family = "wasm"))]
            cx.on_app_quit(|store: &mut Self, _| {
                store.flush_on_quit();
                std::future::ready(())
            })
            .detach();
            Self {
                settings,
                path,
                save: None,
                #[cfg(not(target_family = "wasm"))]
                native_save: NativeSave::default(),
                kept_places,
            }
        });
        crate::clock::set_date_style(store.read(cx).settings.date_style);
        cx.set_global(GlobalSettings(store.clone()));
        store
    }

    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalSettings>().0.clone()
    }

    /// The store, where one is installed (views built in tests may have none).
    pub fn try_global(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<GlobalSettings>()
            .map(|global| global.0.clone())
    }

    pub fn get(&self) -> &Settings {
        &self.settings
    }

    /// Applies `change`; if anything changed, emits one [`SettingsChanged`] and
    /// writes the file in the background. A sign-in or sign-out is written
    /// at once: a browser quit or killed in the next moments must still find
    /// the account on the next launch.
    pub fn update(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Settings)) {
        if self.change(cx, change) {
            cx.emit(SettingsChanged);
            cx.notify();
        }
    }

    /// Applies and writes `change` as [`Self::update`] does, without
    /// telling anyone: for what only the next launch reads, noted too often
    /// (each channel opened) to redraw every view for.
    pub fn note(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Settings)) {
        self.change(cx, change);
    }

    /// Applies `change` and schedules the write; `false` when nothing
    /// changed.
    fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Settings)) -> bool {
        #[cfg(target_family = "wasm")]
        self.adopt(cx);
        let mut next = self.settings.clone();
        change(&mut next);
        let next = next.sanitize();
        if next == self.settings {
            return false;
        }
        let at_once =
            next.account != self.settings.account || next.servers != self.settings.servers;
        crate::clock::set_date_style(next.date_style);
        self.settings = next;
        let Some(path) = self.path.clone() else {
            return true;
        };
        let settings = self.disk_snapshot();
        #[cfg(target_family = "wasm")]
        {
            // localStorage lives on the page, not in a worker, and a page
            // can be closed before any timer fires: the pending write waits
            // where `pagehide` can reach it too (see `flush_on_page_hide`).
            web_pending::put(path, settings);
            self.save = if at_once {
                web_pending::write();
                None
            } else {
                Some(cx.spawn(async move |store, cx| {
                    cx.background_executor().timer(SAVE_DELAY).await;
                    let _ = store.update(cx, |store, cx| store.adopt(cx));
                    web_pending::write();
                }))
            };
        }
        #[cfg(not(target_family = "wasm"))]
        {
            self.native_save.revision += 1;
            let revision = self.native_save.revision;
            let written = Arc::clone(&self.native_save.written);
            self.save = Some(cx.spawn(async move |_, cx| {
                if !at_once {
                    cx.background_executor().timer(SAVE_DELAY).await;
                }
                let result = cx
                    .background_spawn(async move {
                        write_revision(&written, revision, &path, &settings).map_err(|e| (path, e))
                    })
                    .await;
                if let Err((path, error)) = result {
                    tracing::warn!(path = %path.display(), %error, "could not save settings");
                }
            }));
        }
        true
    }

    /// Takes in what another tab of this browser saved since this one last
    /// looked: its changes become this tab's too, and this tab's own
    /// unsaved ones stay. When the other tab signed in or out, the page
    /// loads again, as that is the one way to a whole and honest window.
    #[cfg(target_family = "wasm")]
    fn adopt(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone() else {
            return;
        };
        if self.kept_places.is_some() {
            return;
        }
        let Ok(stored) = crate::web_storage::get(&path.to_string_lossy()) else {
            return;
        };
        let synced = web_pending::synced();
        if synced.as_deref() == Some(stored.as_str()) {
            return;
        }
        let merged = serde_json::to_string(&self.settings)
            .ok()
            .and_then(|ours| merged(synced.as_deref(), &ours, &stored));
        web_pending::saw(stored);
        let Some(next) = merged.and_then(|merged| parse(merged.as_bytes()).ok()) else {
            return;
        };
        let next = next.sanitize();
        if next == self.settings {
            return;
        }
        let signed_in = |settings: &Settings| {
            let mut servers: Vec<_> = settings
                .servers
                .iter()
                .map(|account| (account.server.clone(), account.user_id.clone()))
                .collect();
            servers.sort();
            servers
        };
        let accounts_changed = signed_in(&next) != signed_in(&self.settings);
        crate::clock::set_date_style(next.date_style);
        self.settings = next;
        web_pending::replace(path, self.disk_snapshot());
        if accounts_changed {
            if let Some(window) = web_sys::window() {
                let _ = window.location().reload();
            }
            return;
        }
        cx.emit(SettingsChanged);
        cx.notify();
    }

    /// Follows the browser's other tabs: each save of theirs reaches this
    /// one as a `storage` event.
    #[cfg(target_family = "wasm")]
    fn follow_other_tabs(cx: &mut Context<Self>) {
        use wasm_bindgen::{JsCast as _, closure::Closure};

        let Some(window) = web_sys::window() else {
            return;
        };
        let (sender, receiver) = async_channel::bounded::<()>(1);
        let listener = Closure::<dyn Fn()>::new(move || {
            // Full means a look is already on its way.
            let _ = sender.try_send(());
        });
        if window
            .add_event_listener_with_callback("storage", listener.as_ref().unchecked_ref())
            .is_err()
        {
            return;
        }
        // The page keeps the listener for its life.
        listener.forget();
        cx.spawn(async move |store, cx| {
            while receiver.recv().await.is_ok() {
                if store.update(cx, |store, cx| store.adopt(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn disk_snapshot(&self) -> Settings {
        let mut settings = self.settings.clone();
        if let Some((popouts, splits)) = &self.kept_places {
            settings.popouts = popouts.clone();
            settings.splits = splits.clone();
        }
        settings
    }

    #[cfg(not(target_family = "wasm"))]
    fn flush_on_quit(&mut self) {
        // Quit can precede the debounce timer. Cancel it and write the
        // latest revision before GPUI shuts down its executors.
        self.save = None;
        if let Some(path) = &self.path
            && let Err(error) = write_revision(
                &self.native_save.written,
                self.native_save.revision,
                path,
                &self.disk_snapshot(),
            )
        {
            tracing::warn!(path = %path.display(), %error, "could not save settings on quit");
        }
    }
}

/// On the web, the settings waiting to be written. The store's timer writes
/// them, and so does the page being hidden or closed, which needs no `App`.
#[cfg(target_family = "wasm")]
mod web_pending {
    use std::{cell::RefCell, path::PathBuf};

    use super::Settings;

    thread_local! {
        static PENDING: RefCell<Option<(PathBuf, Settings)>> = const { RefCell::new(None) };
        /// The settings in `localStorage` as this tab last read or wrote
        /// them. Text that differs from it is another tab's save.
        static SYNCED: RefCell<Option<String>> = const { RefCell::new(None) };
    }

    /// Makes `settings` the next write, replacing any older one.
    pub(super) fn put(path: PathBuf, settings: Settings) {
        PENDING.with_borrow_mut(|pending| *pending = Some((path, settings)));
    }

    /// Makes `settings` the next write where one is waiting.
    pub(super) fn replace(path: PathBuf, settings: Settings) {
        PENDING.with_borrow_mut(|pending| {
            if pending.is_some() {
                *pending = Some((path, settings));
            }
        });
    }

    /// Notes `text` as what `localStorage` holds.
    pub(super) fn saw(text: String) {
        SYNCED.with_borrow_mut(|synced| *synced = Some(text));
    }

    pub(super) fn synced() -> Option<String> {
        SYNCED.with_borrow(Clone::clone)
    }

    /// Writes the pending settings, if any. What another tab saved since
    /// this one last looked stays, but for the settings this tab changed.
    pub(super) fn write() {
        let Some((path, settings)) = PENDING.with_borrow_mut(Option::take) else {
            return;
        };
        let key = path.to_string_lossy();
        let ours = match serde_json::to_string_pretty(&settings) {
            Ok(ours) => ours,
            Err(error) => {
                tracing::warn!(%error, "could not write settings as JSON");
                return;
            }
        };
        let synced = synced();
        let theirs = crate::web_storage::get(&key)
            .ok()
            .filter(|stored| synced.as_ref() != Some(stored))
            .and_then(|stored| super::merged(synced.as_deref(), &ours, &stored));
        // After a merge the tab still has the other tab's changes to take
        // in (`SettingsStore::adopt`), so what it last saw stays as it was.
        let (text, seen) = match theirs {
            Some(merged) => (merged, false),
            None => (ours, true),
        };
        if let Err(error) = crate::web_storage::set(&key, &text) {
            tracing::warn!(path = %path.display(), %error, "could not save settings");
        } else if seen {
            saw(text);
        }
    }
}

/// Writes settings still waiting on their delay when the page is hidden or
/// closed. A tab switch, a closed tab and a quit browser all hide the page
/// first, and nothing on the page runs after that.
#[cfg(target_family = "wasm")]
pub fn flush_on_page_hide() {
    use wasm_bindgen::{JsCast as _, closure::Closure};

    let Some(window) = web_sys::window() else {
        return;
    };
    let flush = Closure::<dyn Fn()>::new(web_pending::write);
    let callback = flush.as_ref().unchecked_ref();
    let _ = window.add_event_listener_with_callback("pagehide", callback);
    if let Some(document) = window.document() {
        let _ = document.add_event_listener_with_callback("visibilitychange", callback);
    }
    // The page keeps the listener for its life.
    flush.forget();
}

/// How many mentions [`Settings::recent_mentions`] keeps, over all
/// accounts.
pub const RECENT_MENTIONS: usize = 60;

/// How many threads brought back with Undo stay followed for good (#1899).
const KEEP_FOLLOWED: usize = 200;

impl Settings {
    /// Notes the people `text` mentions on `account` as the newest (#1892).
    pub fn note_mentions(&mut self, account: &str, text: &str) {
        for name in matty_model::acknowledgements::mentioned_usernames(text) {
            if matches!(name.as_str(), "here" | "channel" | "all") {
                continue;
            }
            self.recent_mentions
                .retain(|(owner, other)| !(owner == account && *other == name));
            self.recent_mentions.push((account.to_string(), name));
        }
        keep_newest(&mut self.recent_mentions, RECENT_MENTIONS);
    }

    /// Who the user mentioned lately on `account`, newest first.
    pub fn mentioned_lately(&self, account: &str) -> Vec<String> {
        self.recent_mentions
            .iter()
            .rev()
            .filter(|(owner, _)| owner == account)
            .map(|(_, name)| name.clone())
            .collect()
    }
}

/// Notes who a message the user sends mentions (#1892).
pub fn note_mentions(text: &str, cx: &mut gpui_kit::App) {
    if !text.contains('@') {
        return;
    }
    let Some(account) = get(cx).account.as_ref().map(SavedAccount::data_key) else {
        return;
    };
    change(cx, |settings| settings.note_mentions(&account, text));
}

#[cfg(test)]
mod tests {

    /// Two tabs of a browser share one `localStorage` (#2679).
    mod two_tabs {
        use serde_json::{Value, json};

        fn merged(base: &Value, ours: &Value, theirs: &Value) -> Value {
            let text = super::super::merged(
                Some(&base.to_string()),
                &ours.to_string(),
                &theirs.to_string(),
            )
            .expect("objects merge");
            serde_json::from_str(&text).expect("JSON")
        }

        #[test]
        fn the_other_tabs_change_survives_this_tabs_save() {
            let base = json!({"theme": "system", "zoom": 1.0, "last_places": {"a": "x"}});
            let ours = json!({"theme": "system", "zoom": 1.0, "last_places": {"a": "y"}});
            let theirs = json!({"theme": "dark", "zoom": 1.0, "last_places": {"a": "z"}});
            assert_eq!(
                merged(&base, &ours, &theirs),
                json!({"theme": "dark", "zoom": 1.0, "last_places": {"a": "y"}}),
                "their theme, and this tab's own place",
            );
        }

        #[test]
        fn what_this_tab_changed_stays() {
            let base = json!({"theme": "system", "zoom": 1.0});
            let ours = json!({"theme": "system", "zoom": 1.1});
            let theirs = json!({"theme": "dark", "zoom": 1.0});
            assert_eq!(
                merged(&base, &ours, &theirs),
                json!({"theme": "dark", "zoom": 1.1}),
            );
        }

        #[test]
        fn a_sign_out_in_the_other_tab_is_not_undone() {
            let ada = json!({"server": "https://chat.example.com", "user_id": "ada"});
            let base = json!({"account": ada, "servers": [ada], "theme": "system"});
            // This tab renamed nothing but holds a changed copy all the same.
            let mut renamed = ada.clone();
            renamed["display_name"] = json!("Ada Lovelace");
            let ours = json!({"account": renamed, "servers": [renamed], "theme": "dark"});
            let theirs = json!({"account": null, "servers": [], "theme": "system"});
            assert_eq!(
                merged(&base, &ours, &theirs),
                json!({"account": null, "servers": [], "theme": "dark"}),
            );
        }

        #[test]
        fn each_tab_keeps_the_server_it_shows() {
            let ada = json!({"server": "https://chat.example.com", "user_id": "ada"});
            let bob = json!({"server": "https://other.example.com", "user_id": "bob"});
            let base = json!({"account": ada, "servers": [ada, bob]});
            let ours = base.clone();
            let theirs = json!({"account": bob, "servers": [ada, bob]});
            assert_eq!(merged(&base, &ours, &theirs)["account"], ada);
        }

        #[test]
        fn text_that_is_no_object_merges_with_nothing() {
            assert_eq!(super::super::merged(None, "{}", "not json"), None);
            assert_eq!(super::super::merged(None, "{}", "[]"), None);
        }
    }
    use super::*;

    #[test]
    fn typed_words_split_at_commas_without_repeats() {
        let mut words = vec!["Urgent".to_owned()];
        add_words(&mut words, " urgent, prod is down,, ÉTÉ, été ");
        assert_eq!(words, ["Urgent", "prod is down", "ÉTÉ"]);
    }

    /// A path for a settings file, gone with the folder returned.
    fn settings_file() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        (dir, path)
    }

    #[test]
    fn only_one_channel_notifies_until_its_time_is_up() {
        let mut settings = Settings::default();
        assert_eq!(settings.notify_only_from(1_000), None);
        settings.notify_only = Some(("c1".into(), "Incident".into(), 5_000));
        assert_eq!(settings.notify_only_from(1_000), Some("c1"));
        assert_eq!(settings.notify_only_from(5_000), None);
    }

    #[test]
    fn a_channel_kept_unread_is_kept_once_and_can_be_let_go() {
        let mut settings = Settings::default();
        assert!(!settings.keeps_unread("c1"));
        settings.set_keep_unread("c1", true);
        settings.set_keep_unread("c1", true);
        assert!(settings.keeps_unread("c1"));
        assert_eq!(settings.keep_unread, vec!["c1".to_owned()]);
        settings.set_keep_unread("c1", false);
        assert!(!settings.keeps_unread("c1"));
    }

    #[test]
    fn link_rules_paste_together_and_copy_back_as_typed() {
        let text = "PROJ- https://t.example/browse/PROJ-{id}\nOPS# https://o.example/{id}";
        let rules = LinkRule::parse_many(text).expect("two rules");
        assert_eq!(rules.len(), 2);
        assert_eq!(
            rules
                .iter()
                .map(LinkRule::text)
                .collect::<Vec<_>>()
                .join("\n"),
            text
        );
        assert!(LinkRule::parse_many("PROJ- https://t.example/{id} OPS#").is_none());
        assert!(LinkRule::parse_many("PROJ- https://t.example/{id} 9X https://x/{id}").is_none());
        assert!(LinkRule::parse_many("  ").is_none());
    }

    #[test]
    fn mention_lists_read_a_name_then_usernames() {
        let list = MentionList::parse("@OnCall: @ada, ken.thompson ada").expect("a list");
        assert_eq!(list.name, "oncall");
        assert_eq!(list.people, vec!["ada", "ken.thompson"]);
        assert_eq!(list.mentions(), "@ada @ken.thompson");
        assert_eq!(list.label(), "@oncall: @ada @ken.thompson");
        assert!(MentionList::parse("oncall").is_none());
        assert!(MentionList::parse("oncall ada bad/name").is_none());
    }

    #[test]
    fn shared_mention_lists_skip_names_already_kept() {
        let kept = vec![MentionList::parse("oncall @ada").expect("a list")];
        let text = "@oncall: @ken\n@design: @grace @ada\nhello, this/that\n@design: @linus\n";
        let added = MentionList::shared(text, &kept).expect("lists");
        assert_eq!(added.len(), 1);
        assert_eq!(added[0].label(), "@design: @grace @ada");
        let copied: Vec<String> = added.iter().map(MentionList::label).collect();
        assert_eq!(
            MentionList::shared(&copied.join("\n"), &[]).expect("lists"),
            added
        );
        let full: Vec<MentionList> = (0..MENTION_LISTS_MAX)
            .map(|n| MentionList::parse(&format!("list{n} @ada")).expect("a list"))
            .collect();
        assert_eq!(MentionList::shared(text, &full), Some(Vec::new()));
        assert_eq!(MentionList::shared("hello", &kept), None);
    }

    #[test]
    fn a_server_stays_paused_until_its_time() {
        let mut settings = Settings::default();
        settings.paused_servers.insert("work".into(), 2_000);
        settings.paused_servers.insert("club".into(), i64::MAX);
        assert!(settings.server_paused("work", 1_999));
        assert!(!settings.server_paused("work", 2_000));
        assert!(settings.server_paused("club", 9_000_000_000_000));
        assert!(!settings.server_paused("other", 0));
        // Paused on this computer only: an imported file keeps this one's.
        assert!(settings.portable().paused_servers.is_empty());
    }

    /// The system's sounds until the person picks Mattermost's, on this
    /// computer only.
    #[test]
    fn mattermost_sounds_are_chosen_on_each_computer() {
        let default = Settings::default();
        assert_eq!(default.sound_style(), matty_notify::SoundStyle::System);
        let chosen = Settings {
            mattermost_sounds: true,
            ..Settings::default()
        };
        // Windows keeps its own sound, so Focus Assist still silences it.
        let expected = if cfg!(any(target_os = "linux", target_os = "macos")) {
            matty_notify::SoundStyle::Mattermost
        } else {
            matty_notify::SoundStyle::System
        };
        assert_eq!(chosen.sound_style(), expected);
        assert!(!chosen.portable().mattermost_sounds);
    }

    #[test]
    fn emoji_usage_ranks_by_count_then_the_latest() {
        let mut settings = Settings::default();
        for name in ["a", "b", "a", "c"] {
            settings.count_emoji(name);
        }
        let names = |settings: &Settings| {
            settings
                .emoji_usage
                .iter()
                .map(|seen| (seen.name.clone(), seen.count))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(&settings),
            [("a".into(), 2), ("c".into(), 1), ("b".into(), 1)]
        );
        settings.count_emoji("b");
        assert_eq!(
            names(&settings),
            [("b".into(), 2), ("a".into(), 2), ("c".into(), 1)]
        );
    }

    fn memo(text: &str) -> crate::memos::Memo {
        crate::memos::Memo {
            text: text.into(),
            due_ms: 1,
            repeat: None,
            channel_id: None,
        }
    }

    #[test]
    fn an_export_carries_preferences_but_not_this_computers_accounts() {
        let mine = Settings {
            text_scale: 1.2,
            send_on: SendKey::ModEnter,
            recent_searches: vec!["deploy".into()],
            hidden_posts: vec!["p1".into()],
            memos: vec![memo("Water the plants")],
            servers: vec![SavedAccount {
                server: "https://chat.example.com".into(),
                ..SavedAccount::default()
            }],
            ..Settings::default()
        };
        let text = export_text(&mine);
        assert!(!text.contains("chat.example.com"));
        assert!(!text.contains("deploy"));
        let imported = import_text(&text).expect("an export reads back");
        assert_eq!(imported.send_on, SendKey::ModEnter);
        // Another computer keeps its own servers and takes the rest.
        let other = Settings {
            recent_searches: vec!["lunch".into()],
            memos: vec![memo("Call the bank")],
            ..Settings::default()
        };
        let merged = other.with_imported(imported);
        assert_eq!(merged.text_scale, 1.2);
        assert_eq!(merged.recent_searches, vec!["lunch".to_string()]);
        assert!(merged.servers.is_empty());
        assert_eq!(merged.memos, [memo("Call the bank")]);
        // Per-computer and server-owned choices never travel.
        let set_up = Settings {
            launch_at_login: true,
            click_to_reply: false,
            emoji_usage: vec![EmojiUse {
                name: "partyparrot".into(),
                count: 3,
            }],
            ..Settings::default()
        };
        let carried = import_text(&export_text(&set_up)).expect("reads back");
        let taken = Settings::default().with_imported(carried);
        assert!(!taken.launch_at_login);
        assert!(taken.click_to_reply);
        assert!(taken.emoji_usage.is_empty());
        // Nor do choices about one server's channels, teams and threads:
        // the file leaves them out, and a file from an older Matty that
        // has them doesn't replace this computer's.
        let ids = |id: &str| Settings {
            keep_unread: vec![id.into()],
            header_watch: vec![id.into()],
            join_watch: vec![id.into()],
            muted_teams: vec![id.into()],
            notify_only: Some((id.into(), "Incident".into(), 5_000)),
            notify_spaced: vec![id.into()],
            muted_threads: vec![id.into()],
            previews_collapsed_in: vec![id.into()],
            ..Settings::default()
        };
        assert_eq!(ids("theirs").portable(), Settings::default().portable());
        assert!(!export_text(&ids("theirs")).contains("theirs"));
        assert_eq!(ids("mine").with_imported(ids("theirs")), ids("mine"));
        // A style file, or any other JSON, is not an export.
        assert!(import_text("{}").is_none());
        assert!(import_text("{\"name\": \"Dusk\"}").is_none());
    }

    #[test]
    fn a_guarded_channel_asks_until_turned_off() {
        let mut settings = Settings::default();
        settings.guard_channel("c1", true);
        settings.guard_channel("c1", true);
        assert!(settings.guards("c1"));
        assert!(!settings.guards("c2"));
        assert_eq!(settings.guarded_channels.len(), 1);
        settings.guard_channel("c1", false);
        assert!(!settings.guards("c1"));
    }

    #[test]
    fn channels_others_read_ask_unless_turned_off_there() {
        let mut settings = Settings::default();
        assert!(!settings.guards_in("guests", true));
        settings.guard_outside = true;
        assert!(settings.guards_in("guests", true));
        assert!(!settings.guards_in("inside", false));
        settings.guard_channel("guests", false);
        assert!(!settings.guards_in("guests", true));
        settings.guard_channel("guests", true);
        assert!(settings.guards_in("guests", true));
        assert!(settings.unguarded_channels.is_empty());
    }

    #[test]
    fn hidden_messages_keep_the_newest_two_hundred() {
        let mut settings = Settings::default();
        for n in 0..=HIDDEN_POSTS {
            settings.hide_post(&format!("p{n}"), true);
        }
        assert_eq!(settings.hidden_posts.len(), HIDDEN_POSTS);
        for n in 0..=WAITING_DISMISSED {
            settings.dismiss_waiting(&format!("r{n}"));
        }
        settings.dismiss_waiting("r200");
        assert_eq!(settings.waiting_dismissed.len(), WAITING_DISMISSED);
        assert_eq!(settings.waiting_dismissed[0], "r1");
        assert_eq!(settings.hidden_posts[0], "p1");
        settings.hide_post("p1", true);
        assert_eq!(settings.hidden_posts.last().map(String::as_str), Some("p1"));
        settings.hide_post("p1", false);
        assert!(!settings.hidden_posts.iter().any(|id| id == "p1"));
    }

    #[test]
    fn a_pinned_search_keeps_its_name_until_unpinned() {
        let mut settings = Settings::default();
        settings.pin_search("in:ops failed", true);
        settings.name_search("in:ops failed", "  Failed deploys ");
        assert_eq!(
            settings.search_name("IN:OPS FAILED"),
            Some("Failed deploys")
        );
        settings.name_search("in:ops failed", "Broken builds");
        assert_eq!(settings.search_names.len(), 1);
        assert_eq!(settings.search_name("in:ops failed"), Some("Broken builds"));
        settings.name_search("in:ops failed", "");
        assert_eq!(settings.search_name("in:ops failed"), None);
        settings.name_search("in:ops failed", "Again");
        settings.pin_search("in:ops failed", false);
        assert_eq!(settings.search_name("in:ops failed"), None);
    }

    #[test]
    fn a_pinned_search_stays_out_of_the_recent_ones() {
        let mut settings = Settings::default();
        settings.remember_search("deploy");
        settings.remember_search("lunch");
        settings.pin_search("Deploy", true);
        assert_eq!(settings.pinned_searches, ["Deploy"]);
        assert_eq!(settings.recent_searches, ["lunch"]);
        // Running it again leaves it pinned and out of the recent list.
        settings.remember_search("deploy");
        assert_eq!(settings.recent_searches, ["lunch"]);
        settings.pin_search("deploy", false);
        assert!(settings.pinned_searches.is_empty());
        assert_eq!(settings.recent_searches, ["deploy", "lunch"]);
        // A full list takes no more rather than drop the oldest pin.
        for n in 0..=PINNED_SEARCHES {
            settings.pin_search(&format!("q{n}"), true);
        }
        assert_eq!(settings.pinned_searches.len(), PINNED_SEARCHES);
        assert_eq!(settings.pinned_searches[0], "q0");
    }

    #[test]
    fn recent_searches_put_the_newest_first_once_and_keep_ten() {
        let mut settings = Settings::default();
        for query in ["a", "b", "  ", "A"] {
            settings.remember_search(query);
        }
        assert_eq!(settings.recent_searches, ["A", "b"]);
        for n in 0..12 {
            settings.remember_search(&format!("q{n}"));
        }
        assert_eq!(settings.recent_searches.len(), RECENT_SEARCHES);
        assert_eq!(settings.recent_searches[0], "q11");
    }

    #[test]
    fn recent_servers_keep_the_newest_three_once_each() {
        let mut settings = Settings::default();
        for (url, name) in [
            ("https://a.example.com", "A"),
            ("https://b.example.com", "B"),
            ("https://c.example.com", "C"),
            ("https://A.example.com", "A again"),
            ("https://d.example.com", "D"),
        ] {
            settings.remember_server(url, name);
        }
        let names: Vec<_> = settings
            .recent_servers
            .iter()
            .map(|server| server.name.as_str())
            .collect();
        assert_eq!(names, ["D", "A again", "C"]);
    }

    #[test]
    fn graphite_is_the_default_again() {
        assert_eq!(Settings::default().theme_source, ThemeSource::Matty);
        // A file from betas 10 to 13 saved the Mattermost default: once,
        // it goes back to Graphite.
        let beta: Settings = serde_json::from_str(r#"{"theme_source": "mattermost"}"#).unwrap();
        let beta = beta.sanitize();
        assert_eq!(beta.theme_source, ThemeSource::Matty);
        assert!(beta.graphite_default_restored);
        // After that, picking the Mattermost theme sticks.
        let chosen: Settings = serde_json::from_str(
            r#"{"theme_source": "mattermost", "graphite_default_restored": true}"#,
        )
        .unwrap();
        assert_eq!(chosen.sanitize().theme_source, ThemeSource::Mattermost);
        // Other choices are left alone.
        let porcelain: Settings = serde_json::from_str(r#"{"theme_source": "porcelain"}"#).unwrap();
        assert_eq!(porcelain.sanitize().theme_source, ThemeSource::Porcelain);
    }

    #[test]
    fn a_saved_split_loads_with_its_divider_in_range() {
        let saved: Settings = serde_json::from_str(
            r#"{"splits": [
                {"server": "https://a", "channel_id": "c", "ratio": 4.0},
                {"server": "https://b", "channel_id": "d"}
            ]}"#,
        )
        .unwrap();
        let splits = saved.sanitize().splits;
        assert_eq!(splits[0].channel_id, "c");
        assert_eq!(splits[0].ratio, 0.9);
        assert_eq!(splits[1].ratio, 0.5, "a split without a ratio halves");
    }

    #[cfg(not(target_family = "wasm"))]
    #[gpui_kit::test]
    fn quitting_before_the_save_timer_keeps_the_window_geometry(cx: &mut gpui_kit::TestAppContext) {
        let (_dir, path) = settings_file();
        let store = cx.update(|cx| SettingsStore::init_for(Some(path.clone()), false, cx));
        let geometry = WindowGeometry {
            x: 143.,
            y: 157.,
            width: 1057.,
            height: 713.,
            maximized: false,
            fullscreen: false,
        };
        store.update(cx, |store, cx| {
            store.update(cx, |settings| settings.window = Some(geometry))
        });
        assert_eq!(load(&path).0.window, None, "the save timer has not fired");
        cx.update(|cx| cx.shutdown());
        assert_eq!(load(&path).0.window, Some(geometry));
    }

    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn a_stale_background_save_cannot_replace_the_final_revision() {
        let (_dir, path) = settings_file();
        let written = Mutex::new(0);
        let latest = Settings {
            zoom: 1.25,
            ..Default::default()
        };
        write_revision(&written, 2, &path, &latest).unwrap();
        write_revision(&written, 1, &path, &Settings::default()).unwrap();
        assert_eq!(load(&path).0.zoom, latest.zoom);
    }

    #[gpui_kit::test]
    fn the_preview_keeps_its_splits_and_pop_outs_out_of_the_file(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let (_dir, path) = settings_file();
        std::fs::write(
            &path,
            r#"{"splits": [{"server": "https://a", "channel_id": "c", "ratio": 0.3}],
                "popouts": [{"server": "https://a", "channel_id": "p",
                  "bounds": {"x": 1.0, "y": 2.0, "width": 300.0, "height": 400.0}}]}"#,
        )
        .unwrap();
        let store = cx.update(|cx| SettingsStore::init_for(Some(path.clone()), true, cx));
        // The preview opens with neither: they are the user's servers'.
        cx.read(|cx| {
            let settings = store.read(cx).get();
            assert!(settings.splits.is_empty() && settings.popouts.is_empty());
        });
        // Its own split, under no server, and another change it does save.
        store.update(cx, |store, cx| {
            store.update(cx, |settings| {
                settings.zoom = 1.25;
                settings.splits.push(SplitPlace {
                    server: String::new(),
                    channel_id: "town-square".into(),
                    ratio: 0.5,
                });
            })
        });
        cx.executor().advance_clock(SAVE_DELAY * 2);
        cx.run_until_parked();
        let written = load(&path).0;
        assert_eq!(written.zoom, 1.25);
        let splits: Vec<_> = written.splits.iter().map(|s| s.server.as_str()).collect();
        assert_eq!(
            splits,
            ["https://a"],
            "the file keeps the user's split only"
        );
        assert_eq!(written.popouts.len(), 1);
        assert_eq!(written.popouts[0].channel_id, "p");
    }

    #[test]
    fn round_trips_and_keeps_unknown_keys() {
        let (_dir, path) = settings_file();
        std::fs::write(
            &path,
            r#"{"sidebar_width": 320, "theme": "dark", "from_the_future": {"x": 1}}"#,
        )
        .unwrap();
        let (mut settings, loaded) = load(&path);
        assert_eq!(loaded, Loaded::Read);
        assert_eq!(settings.sidebar_width, 320.);
        assert_eq!(settings.theme, ThemeChoice::Dark);
        assert_eq!(settings.right_pane_width, RIGHT_PANE_DEFAULT);

        settings.right_pane_width = 500.;
        save(&path, &settings).unwrap();
        let (again, _) = load(&path);
        assert_eq!(again, settings);
        let raw: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(raw["from_the_future"]["x"], 1);
    }

    #[test]
    fn muted_threads_keep_the_newest() {
        let mut settings = Settings::default();
        for n in 0..MUTED_THREADS + 3 {
            settings.mute_thread(&format!("t{n}"), true);
        }
        assert_eq!(settings.muted_threads.len(), MUTED_THREADS);
        assert_eq!(settings.muted_threads[0], "t3");
        settings.mute_thread("t3", false);
        assert!(!settings.muted_threads.contains(&"t3".to_string()));
    }

    #[test]
    fn a_channel_can_collapse_its_previews_alone() {
        let mut settings = Settings::default();
        settings.previews_collapsed_in.push("busy".into());
        assert!(settings.previews_collapsed("p1", Some("busy")));
        assert!(!settings.previews_collapsed("p1", Some("quiet")));
        // Opening one post there is remembered against the channel's
        // default, and wins over it.
        settings.choose_previews("p1", Some("busy"), false);
        assert!(!settings.previews_collapsed("p1", Some("busy")));
        settings.choose_previews("p2", Some("busy"), true);
        assert_eq!(settings.preview_choices.len(), 1);
    }

    #[test]
    fn a_post_remembers_its_previews_against_the_default() {
        let mut settings = Settings::default();
        assert!(!settings.previews_collapsed("p1", None));
        settings.choose_previews("p1", None, true);
        assert!(settings.previews_collapsed("p1", None));
        assert!(!settings.previews_collapsed("p2", None));
        // Collapsing everything by default keeps p1's choice and leaves
        // the rest closed; opening p2 is remembered.
        settings.collapse_previews = true;
        settings.choose_previews("p2", None, false);
        assert!(!settings.previews_collapsed("p2", None));
        assert!(settings.previews_collapsed("p3", None));
        // A choice that matches the default is forgotten.
        settings.choose_previews("p1", None, true);
        assert_eq!(settings.preview_choices.len(), 1);
        // The oldest choices go first.
        settings.collapse_previews = false;
        for n in 0..PREVIEW_CHOICES + 5 {
            settings.choose_previews(&format!("q{n}"), None, true);
        }
        assert_eq!(settings.preview_choices.len(), PREVIEW_CHOICES);
        assert!(!settings.previews_collapsed("q0", None));
        assert!(settings.previews_collapsed(&format!("q{}", PREVIEW_CHOICES + 4), None));
    }

    #[test]
    fn the_update_channel_defaults_by_build_and_a_choice_sticks() {
        let (_dir, path) = settings_file();
        std::fs::write(&path, "{}").unwrap();
        let (settings, _) = load(&path);
        assert_eq!(
            settings.update_channel,
            UpdateChannel::default_for(matty_update::CURRENT_VERSION)
        );
        std::fs::write(&path, r#"{"update_channel": "beta"}"#).unwrap();
        assert_eq!(load(&path).0.update_channel, UpdateChannel::Beta);
        std::fs::write(&path, r#"{"update_channel": "stable"}"#).unwrap();
        assert_eq!(load(&path).0.update_channel, UpdateChannel::Stable);
    }

    #[test]
    fn code_blocks_only_holds_enter_inside_an_open_fence() {
        let key = SendKey::CodeBlocks;
        assert!(key.submits_on_enter("plain text"));
        assert!(!key.submits_on_enter("```rust\nfn main() {}"));
        assert!(key.submits_on_enter("```rust\nfn main() {}\n```"));
        assert!(SendKey::Enter.submits_on_enter("```"));
        // A long fence holds shorter ones: ``` lines inside it close
        // nothing, and only a fence as long closes it.
        assert!(!key.submits_on_enter("````\n```rust\nx\n```"));
        assert!(key.submits_on_enter("````\n```rust\nx\n```\n````"));
        assert!(key.submits_on_enter("~~~~\n```\n~~~~"));
        // A block in a nested list item sits four spaces in.
        assert!(!key.submits_on_enter("- a\n  - b\n    ```\n    code"));
        assert!(key.submits_on_enter("- a\n  - b\n    ```\n    code\n    ```"));
        assert!(!SendKey::ModEnter.submits_on_enter("plain"));
    }

    #[test]
    fn weeks_start_where_the_region_says() {
        assert_eq!(region_first_day("en_US.UTF-8"), 0);
        assert_eq!(region_first_day("en-GB"), 1);
        assert_eq!(region_first_day("de_DE@euro"), 1);
        assert_eq!(region_first_day("ar-EG"), 6);
        assert_eq!(region_first_day("zh-Hant-TW"), 0);
        assert_eq!(region_first_day("C"), 1);
        assert_eq!(region_first_day(""), 1);
    }

    #[test]
    fn clock_formats_both_ways() {
        assert_eq!(ClockFormat::TwentyFourHour.format(8 * 60 + 2), "08:02");
        assert_eq!(ClockFormat::TwentyFourHour.format(0), "00:00");
        assert_eq!(ClockFormat::TwelveHour.format(8 * 60 + 2), "8:02 AM");
        assert_eq!(ClockFormat::TwelveHour.format(0), "12:00 AM");
        assert_eq!(ClockFormat::TwelveHour.format(12 * 60), "12:00 PM");
        assert_eq!(ClockFormat::TwelveHour.format(20 * 60 + 2), "8:02 PM");
    }

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let (settings, loaded) = load(&dir.path().join("settings.json"));
        assert_eq!(loaded, Loaded::Missing);
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn only_a_new_install_gets_the_new_defaults() {
        let said = |s: &Settings| {
            (
                s.clock,
                s.quiet_thread_check,
                s.visible_dms,
                s.visible_dms_unset,
            )
        };
        let (_dir, path) = settings_file();
        let old = (ClockFormat::TwentyFourHour, true, 20, 20);
        let new = (ClockFormat::TwelveHour, false, 40, 40);

        // No file: new, and still so once it is written.
        let (fresh, _) = load(&path);
        assert_eq!(said(&fresh), new);
        save(&path, &fresh).unwrap();
        assert_eq!(said(&load(&path).0), new);

        // Files written before, whether they name the settings or not.
        let before = serde_json::json!({
            "theme": "dark",
            "clock": "twenty_four_hour",
            "date_style": "month_first",
            "quiet_thread_check": true,
            "visible_dms": 20,
        });
        for file in [r#"{"theme":"dark"}"#.to_owned(), before.to_string()] {
            std::fs::write(&path, file).unwrap();
            let (kept, loaded) = load(&path);
            assert_eq!(loaded, Loaded::Read);
            assert_eq!(said(&kept), old);
            assert_eq!(kept.date_style, crate::clock::DateStyle::MonthFirst);
        }

        // What someone chose stays chosen, and one value this version
        // cannot read takes nothing else along.
        std::fs::write(&path, r#"{"clock":"twelve_hour","visible_dms":"many"}"#).unwrap();
        assert_eq!(
            said(&load(&path).0),
            (ClockFormat::TwelveHour, true, 20, 20)
        );
    }

    #[test]
    fn dates_follow_the_region() {
        use crate::clock::DateStyle::{DayFirst, MonthFirst};
        for (locale, style) in [
            ("en_US.UTF-8", MonthFirst),
            ("en-GB", DayFirst),
            ("de_DE@euro", DayFirst),
            ("zh-Hant-TW", MonthFirst),
            ("fr-CA", MonthFirst),
            ("en", MonthFirst),
            ("en.UTF-8", MonthFirst),
            ("C", MonthFirst),
            ("C.UTF-8", MonthFirst),
            ("", MonthFirst),
            ("de", DayFirst),
            ("fr.UTF-8", DayFirst),
            ("es", DayFirst),
            ("sr-Latn", DayFirst),
        ] {
            assert_eq!(region_date_style(locale), style, "{locale}");
        }
    }

    #[test]
    fn corrupt_file_is_moved_aside_and_defaults_are_used() {
        let (_dir, path) = settings_file();
        std::fs::write(&path, b"{ not json").unwrap();
        let (settings, loaded) = load(&path);
        assert_eq!(settings, Settings::before_1_1());
        let Loaded::Corrupt(aside) = loaded else {
            panic!("expected the corrupt file to be moved aside");
        };
        assert!(!path.exists());
        assert_eq!(std::fs::read(aside).unwrap(), b"{ not json");
    }

    /// Going back a version must not cost more than the settings only the
    /// newer one knows: least of all the servers, which sign the user in.
    #[test]
    fn a_value_from_another_version_is_left_out_alone() {
        let (_dir, path) = settings_file();
        let account = |id: &str| {
            serde_json::json!({
                "server": "https://chat.example.com", "user_id": id,
                "username": id, "display_name": id, "data_key": id
            })
        };
        let mut odd = account("u2");
        odd["data_key"] = 7.into();
        let file = serde_json::json!({
            "theme": "from_a_newer_matty",
            "zoom": 1.3,
            "account": account("u1"),
            "servers": [account("u1"), odd, {"user_id": "no address"}],
            "hover_buttons": {"reply": "sometimes", "pin": true},
            "quiet_people": ["a", 5, "b"],
            "category_mutes": [["cat", 1], ["cat2", "soon"]],
            "later_setting": {"kept": true}
        });
        std::fs::write(&path, file.to_string()).unwrap();
        let (settings, loaded) = load(&path);
        assert_eq!(loaded, Loaded::Read);
        assert!(path.exists(), "the file stays where it is");
        assert_eq!(settings.theme, ThemeChoice::System);
        assert_eq!(settings.zoom, 1.3);
        assert_eq!(settings.account.as_ref().unwrap().user_id, "u1");
        let servers: Vec<_> = settings
            .servers
            .iter()
            .map(|server| (server.user_id.as_str(), server.data_key.as_str()))
            .collect();
        assert_eq!(servers, [("u1", "u1"), ("u2", "chat.example.com-u2")]);
        assert!(settings.hover_buttons.pin && settings.hover_buttons.reply);
        assert_eq!(settings.quiet_people, ["a", "b"]);
        assert_eq!(settings.category_mutes, [("cat".to_owned(), 1)]);
        assert_eq!(settings.unknown["later_setting"]["kept"], true);
        assert!(!settings.unknown.contains_key("theme"));
    }

    #[test]
    fn json_that_is_not_an_object_is_moved_aside() {
        let (_dir, path) = settings_file();
        std::fs::write(&path, b"[1, 2]").unwrap();
        assert!(matches!(load(&path).1, Loaded::Corrupt(_)));
        assert!(!path.exists());
    }

    /// A file that is there but cannot be read (permissions, a failing
    /// disk) must be there to read next time. A folder stands in for it.
    #[gpui_kit::test]
    fn an_unreadable_file_is_never_written(cx: &mut gpui_kit::TestAppContext) {
        let (dir, path) = settings_file();
        std::fs::create_dir(&path).unwrap();
        assert_eq!(load(&path).1, Loaded::Unreadable);
        let store = cx.update(|cx| SettingsStore::init_for(Some(path.clone()), false, cx));
        store.update(cx, |store, cx| {
            assert_eq!(store.path, None);
            store.update(cx, |s| s.zoom = 1.5)
        });
        cx.executor().advance_clock(SAVE_DELAY * 2);
        cx.run_until_parked();
        assert!(path.is_dir());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn muted_sites_match_whole_hosts() {
        let mut settings = Settings::default();
        settings.mute_previews("Grafana.Example.com", true);
        assert!(settings.preview_muted("https://grafana.example.com/d/1"));
        assert!(settings.preview_muted("https://eu.grafana.example.com/"));
        assert!(!settings.preview_muted("https://notgrafana.example.com/"));
        assert!(!settings.preview_muted("https://example.com/"));
        assert!(!settings.preview_muted("mailto:a@grafana.example.com"));
        assert_eq!(
            crate::settings::preview_host("https://WWW.Example.com./x").as_deref(),
            Some("example.com")
        );
        settings.mute_previews("example.com", true);
        assert!(settings.preview_muted("https://www.example.com/"));
        settings.mute_previews("grafana.example.com", false);
        assert_eq!(settings.preview_muted_sites, ["example.com"]);
    }

    #[test]
    fn out_of_range_widths_are_clamped() {
        let (_dir, path) = settings_file();
        std::fs::write(&path, r#"{"sidebar_width": 9000, "right_pane_width": 10}"#).unwrap();
        let (settings, _) = load(&path);
        assert_eq!(settings.sidebar_width, SIDEBAR_MAX);
        assert_eq!(settings.right_pane_width, RIGHT_PANE_MIN);
    }

    #[gpui_kit::test]
    fn one_change_emits_one_event(cx: &mut gpui_kit::TestAppContext) {
        let store = cx.update(|cx| SettingsStore::init(None, cx));
        let events = std::rc::Rc::new(std::cell::Cell::new(0));
        let seen = events.clone();
        cx.update(|cx| {
            cx.subscribe(&store, move |_, _: &SettingsChanged, _| {
                seen.set(seen.get() + 1)
            })
            .detach();
        });
        store.update(cx, |store, cx| store.update(cx, |s| s.sidebar_width = 300.));
        store.update(cx, |store, cx| store.update(cx, |s| s.sidebar_width = 300.));
        cx.run_until_parked();
        assert_eq!(events.get(), 1);
        store.read_with(cx, |store, _| assert_eq!(store.get().sidebar_width, 300.));
    }
}
