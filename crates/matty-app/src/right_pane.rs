//! The right pane (DESIGN.md §4): threads first, later search results,
//! saved, pinned, mentions and channel info. It shares the headers' 48px
//! height, separates from the channel with a hairline, and closes on
//! Escape.

mod schedule;
mod slash;

use std::rc::Rc;

use gpui_icons::{LucideIcon, lucide};
use gpui_kit::base::ElementExt as _;
use gpui_kit::base::input::{MoveDown, MoveUp};
use gpui_kit::{
    App, AppContext as _, ClipboardEntry, Context, Entity, EventEmitter, ExternalPaths,
    FocusHandle, Focusable, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};

use crate::actions::{self, CloseRightPane, UploadFiles};
use crate::attachments::{AttachmentStatus, PostFile, SendGate, UploadSource, UploadTray};
use crate::channel::{
    ChannelModel, Post, PostKind, PostStatus, delete_popup, edit_composer, plain_text, tick_tasks,
    waiting_to_send,
};
use crate::channel_settings::ChannelField;
use crate::post_menu::{self, Act, At, MenuHost, Place, ThreadAct};
use crate::post_row::{self, PostHost, RowParts, post_message};
use crate::profile::{ProfileActions, UserProfile, profile_card, profile_pane};
use crate::settings::{ClockFormat, SettingsChanged, SettingsStore};
use crate::sidebar::{ChannelKind, Presence};
use crate::style::{self, TypeStyleExt as _, metrics, scaled};
use crate::t;
use crate::ui::{
    alert_dialog::{alert_dialog, alert_dialog_action, alert_dialog_cancel},
    attachment::Attachment,
    avatar::{Avatar, AvatarSize},
    badge::{Badge, BadgeVariant},
    button::{Button, ButtonSize, ButtonVariant},
    composer::{ComposerEvent, ComposerState, ComposerSuggestion},
    dialog::{DialogHandle, dialog_description, dialog_popup, dialog_title},
    emoji_picker::{EmojiPickerEvent, EmojiPickerState},
    input::{Input, InputEvent, InputState},
    lightbox::{LightboxImage, LightboxState, lightbox},
    menu::{MenuItem, MenuState},
    message::{MessageHighlight, new_messages_divider},
    message_list::{MessageList, MessageListState},
    popover::{hover_popover, popover},
    spinner::Spinner,
    theme::UiTheme,
};

/// A post's author's presence (none for a bot) and time zone, when the
/// pane knows them.
type Author = Option<(Option<Presence>, Option<SharedString>)>;

/// The reply tray's upload ids start with this, so the window can tell
/// them from the channel tray's.
pub const UPLOAD_PREFIX: &str = "thread-upload";
/// Where the edit box's added files' upload ids start; under
/// [`UPLOAD_PREFIX`], so their progress comes to the pane.
const EDIT_UPLOAD_PREFIX: &str = "thread-upload-edit";

/// An earlier version's comparison with the next (#1524).
type VersionChanges = std::rc::Rc<Vec<(matty_markdown::Change, String)>>;

/// A thread: its root post and the replies loaded for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadModel {
    /// The thread's channel, where its reply draft belongs.
    pub channel_id: SharedString,
    pub channel_name: SharedString,
    /// The channel is a direct or group message: its name shows as a
    /// person's, without `#`.
    pub direct: bool,
    /// Why no reply can be posted (an archived channel, or a deactivated
    /// person's direct message), shown in place of the composer.
    pub closed: Option<SharedString>,
    pub root: Post,
    pub replies: Vec<Post>,
    pub following: bool,
    /// The first reply the user hadn't read when the thread opened: a
    /// "New messages" line goes above it.
    pub new_from: Option<SharedString>,
    /// The thread's replies on the server, loaded or not.
    pub reply_count: usize,
    /// Older replies than the first in `replies` are on the server; the
    /// row above the replies pages them in (#122).
    pub older: bool,
    /// The last older page failed; that row offers Retry.
    pub failed_older: bool,
    /// A moderated channel took `add_reaction` from the user: no
    /// reacting in the thread either.
    pub no_reactions: bool,
    pub rights: ThreadRights,
    /// On the user's own root: the people it @mentions who have not
    /// replied, by username; empty while older replies are unloaded,
    /// which may hold their answers.
    pub waiting_on: Vec<SharedString>,
    /// Who wrote the loaded posts, the latest reply's author first: for
    /// their presence dots and cards, and, the user left out, for `@` in
    /// the reply box (#1847).
    pub people: Vec<UserProfile>,
}

/// What the user may do with messages in the thread's channel, for their
/// menus; known while that channel is the open one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ThreadRights {
    /// Delete other people's.
    pub delete_others: bool,
    /// Move a thread to another channel.
    pub move_thread: bool,
    /// Report them for review.
    pub flag: bool,
}

impl ThreadModel {
    fn remove_reply(&mut self, id: &SharedString) {
        if let Some(index) = self.replies.iter().position(|post| &post.id == id) {
            let removed = self.replies.remove(index);
            if !removed.continues
                && let Some(next) = self.replies.get_mut(index)
            {
                next.continues = false;
            }
        }
    }

    /// Where the thread is, as its header names it: `#channel`, or a
    /// direct or group message's people as they are.
    pub fn place(&self) -> SharedString {
        place_label(&self.channel_name, self.direct)
    }
}

/// A conversation's name as text: `#name` for a channel, public or
/// private, and a direct or group message's people as they are. Decided
/// by the conversation's kind, never by its name (#2141).
pub fn place_label(name: &str, direct: bool) -> SharedString {
    if direct || name.is_empty() {
        name.to_string().into()
    } else {
        format!("#{name}").into()
    }
}

/// A listed post's place with the user's own name for its channel in
/// place of the channel's name (#1845).
fn own_place(item: &ListedPost, cx: &App) -> String {
    let place = item.channel_name.to_string();
    if item.plain_name.is_empty() {
        return place;
    }
    let own = crate::user_notes::own_name(&item.channel_id, item.plain_name.clone(), cx);
    place.replacen(item.plain_name.as_ref(), own.as_ref(), 1)
}

/// A post listed outside its channel: saved, pinned or a mention.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedPost {
    pub channel_id: SharedString,
    pub channel_name: SharedString,
    /// The channel's sidebar name inside `channel_name`, so the user's
    /// own name for it can stand in (#1845); empty when unknown.
    pub plain_name: SharedString,
    pub post: Post,
}

impl ListedPost {
    /// The posts a listing shows, if `content` is one.
    pub fn of(content: &RightPaneContent) -> &[ListedPost] {
        match content {
            RightPaneContent::Pinned { posts, .. }
            | RightPaneContent::Saved(posts)
            | RightPaneContent::Mentions(posts)
            | RightPaneContent::Unreads(posts)
            | RightPaneContent::EditHistory(posts) => posts,
            _ => &[],
        }
    }
}

/// The tick on the search date chip in use (#2169).
fn date_tick(theme: &UiTheme) -> impl IntoElement {
    lucide(LucideIcon::Check)
        .size(scaled(theme, metrics::ICON_SMALL))
        .flex_shrink_0()
}

/// The kinds of file the Files lists filter by, as in Mattermost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FileKind {
    All,
    Documents,
    Spreadsheets,
    Presentations,
    Code,
    Images,
    Audio,
    Video,
}

impl FileKind {
    const ALL: [Self; 8] = [
        Self::All,
        Self::Documents,
        Self::Spreadsheets,
        Self::Presentations,
        Self::Code,
        Self::Images,
        Self::Audio,
        Self::Video,
    ];

    fn id(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Documents => "documents",
            Self::Spreadsheets => "spreadsheets",
            Self::Presentations => "presentations",
            Self::Code => "code",
            Self::Images => "images",
            Self::Audio => "audio",
            Self::Video => "video",
        }
    }

    fn of_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }

    fn label(self) -> SharedString {
        match self {
            Self::All => t!("pane-file-kind-all"),
            Self::Documents => t!("pane-file-kind-documents"),
            Self::Spreadsheets => t!("pane-file-kind-spreadsheets"),
            Self::Presentations => t!("pane-file-kind-presentations"),
            Self::Code => t!("pane-file-kind-code"),
            Self::Images => t!("pane-file-kind-images"),
            Self::Audio => t!("pane-file-kind-audio"),
            Self::Video => t!("pane-file-kind-video"),
        }
    }

    /// Whether a file named `name` is of this kind, by its extension, with
    /// Mattermost's lists of extensions per kind.
    fn matches(self, name: &str) -> bool {
        let extension = std::path::Path::new(name)
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let listed: &[&str] = match self {
            Self::All => return true,
            Self::Documents => &["doc", "docx", "odt", "pdf", "txt", "rtf", "md"],
            Self::Spreadsheets => &["xls", "xlsx", "ods", "csv"],
            Self::Presentations => &["ppt", "pptx", "odp", "key"],
            Self::Code => {
                return crate::file_preview::language(std::path::Path::new(name))
                    .is_some_and(|language| !language.is_empty() && language != "markdown");
            }
            Self::Images => &[
                "png", "jpg", "jpeg", "gif", "bmp", "webp", "svg", "heic", "tif", "tiff",
            ],
            Self::Audio => &["mp3", "m4a", "wav", "ogg", "flac", "aac"],
            Self::Video => &["mp4", "mov", "webm", "avi", "mkv", "m4v"],
        };
        listed.contains(&extension.as_str())
    }
}

/// When the mentions Recent mentions shows were posted, as the official
/// client's mention filters offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MentionDate {
    Any,
    Today,
    LastWeek,
}

impl MentionDate {
    const ALL: [Self; 3] = [Self::Any, Self::Today, Self::LastWeek];

    fn id(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Today => "today",
            Self::LastWeek => "week",
        }
    }

    fn label(self) -> SharedString {
        match self {
            Self::Any => t!("pane-mentions-date-any"),
            Self::Today => t!("pane-mentions-date-today"),
            Self::LastWeek => t!("pane-mentions-date-week"),
        }
    }

    /// The earliest post time shown, in milliseconds, given `now` on the
    /// user's clock: today starts at local midnight, the week six days
    /// before it.
    fn since(self, now: &jiff::Zoned) -> Option<i64> {
        let days = match self {
            Self::Any => return None,
            Self::Today => 0,
            Self::LastWeek => 6,
        };
        let start = now.start_of_day().ok()?;
        let start = start.checked_sub(jiff::Span::new().days(days)).ok()?;
        Some(start.timestamp().as_millisecond())
    }
}

/// Why a post mentions the user, as the official client's mention filters
/// split them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MentionType {
    All,
    Direct,
    Group,
    Keyword,
}

impl MentionType {
    const ALL: [Self; 4] = [Self::All, Self::Direct, Self::Group, Self::Keyword];

    fn id(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Direct => "direct",
            Self::Group => "group",
            Self::Keyword => "keyword",
        }
    }

    fn label(self) -> SharedString {
        match self {
            Self::All => t!("pane-mentions-type-all"),
            Self::Direct => t!("pane-mentions-type-direct"),
            Self::Group => t!("pane-mentions-type-group"),
            Self::Keyword => t!("pane-mentions-type-keyword"),
        }
    }

    /// Why `post` mentions the user: their `@username` first, then
    /// `@channel`, `@all`, `@here` or one of their groups, else a keyword
    /// or their first name, which is all the server matches besides.
    fn of(post: &Post) -> Self {
        use matty_notify::mention::{has_word, without_code};
        let own = &post.own_mentions;
        let body = without_code(&post.body);
        if !own.username.is_empty() && has_word(&body, &format!("@{}", own.username)) {
            Self::Direct
        } else if ["@channel", "@all", "@here"]
            .into_iter()
            .any(|key| has_word(&body, key))
            || own
                .groups
                .iter()
                .any(|group| has_word(&body, &format!("@{group}")))
        {
            Self::Group
        } else {
            Self::Keyword
        }
    }
}

/// A file a search found (#207), with where and when it was posted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundFile {
    pub file: crate::attachments::PostFile,
    pub channel_id: SharedString,
    pub channel_name: SharedString,
    /// Posted in a direct or group message, named without `#`.
    pub direct: bool,
    pub post_id: SharedString,
    pub author: SharedString,
    pub day: SharedString,
}

/// A message search and what came back (PLAN §3 M1 "Search").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchModel {
    /// The files that matched, from the first page (#207).
    pub files: Vec<FoundFile>,
    pub query: SharedString,
    pub results: Vec<ListedPost>,
    /// True while sync runs the query.
    pub searching: bool,
    /// Another page of results may follow.
    pub more: bool,
    /// The next page is on its way.
    pub loading_more: bool,
    /// Whether the search covers every team, for someone on more than
    /// one; `None` leaves the choice out.
    pub all_teams: Option<bool>,
    /// The channels among the results that the user muted.
    pub muted: std::collections::HashSet<SharedString>,
    /// The results' channels by their plain sidebar names, for the
    /// channel buttons (#1665).
    pub channel_names: std::collections::HashMap<SharedString, SharedString>,
    /// The URL handles of the results' public and private channels, for
    /// leaving one out with `-in:` (#1841).
    pub channel_handles: std::collections::HashMap<SharedString, SharedString>,
}

/// What search's `in:` and `from:` suggest: channels as (handle, shown
/// name) pairs, people as (handle, shown name, user id) for their picture.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchHints {
    pub channels: Vec<(SharedString, SharedString)>,
    pub people: Vec<(SharedString, SharedString, SharedString)>,
    /// Today in the user's time zone, for the dates `on:`, `before:` and
    /// `after:` suggest (#207).
    pub today: Option<jiff::civil::Date>,
}

/// One suggestion under the search field: what replaces the word being
/// typed, and how it reads.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Suggestion {
    insert: SharedString,
    label: SharedString,
    detail: SharedString,
    /// The person a `from:` suggestion names, for their picture.
    user_id: Option<SharedString>,
}

/// Where the highlight lands after one arrow press among `count` rows:
/// down from nothing starts at the top, up from nothing at the bottom, and
/// both wrap around.
fn step(at: Option<usize>, count: usize, down: bool) -> Option<usize> {
    if count == 0 {
        return None;
    }
    Some(match (at, down) {
        (None, true) => 0,
        (None, false) => count - 1,
        (Some(at), true) => (at + 1) % count,
        (Some(at), false) => (at + count - 1) % count,
    })
}

/// At most this many suggestions show at once.
const SUGGESTIONS: usize = 6;

/// The date modifiers search takes, as the server reads them (#207).
const DATE_MODIFIERS: [&str; 3] = ["on:", "before:", "after:"];

/// The suggestions for a date modifier: today, yesterday and the five days
/// before, by name, each inserting the date as the server reads it
/// (`on:2026-11-05`). What was typed narrows them by name or by date.
/// A weekday's name in the user's language.
fn weekday(day: jiff::civil::Weekday) -> SharedString {
    use jiff::civil::Weekday::*;
    match day {
        Monday => t!("pane-weekday-monday"),
        Tuesday => t!("pane-weekday-tuesday"),
        Wednesday => t!("pane-weekday-wednesday"),
        Thursday => t!("pane-weekday-thursday"),
        Friday => t!("pane-weekday-friday"),
        Saturday => t!("pane-weekday-saturday"),
        Sunday => t!("pane-weekday-sunday"),
    }
}

fn date_suggestions(prefix: &str, typed: &str, today: jiff::civil::Date) -> Vec<Suggestion> {
    let typed = typed.to_lowercase();
    (0..7)
        .filter_map(|back| {
            let date = today.checked_sub(jiff::Span::new().days(back)).ok()?;
            let label = match back {
                0 => t!("pane-today").to_string(),
                1 => t!("pane-yesterday").to_string(),
                _ => weekday(date.weekday()).to_string(),
            };
            let iso = date.strftime("%Y-%m-%d").to_string();
            (iso.starts_with(&typed) || label.to_lowercase().starts_with(&typed)).then(|| {
                Suggestion {
                    insert: format!("{prefix}{iso}").into(),
                    label: label.into(),
                    detail: crate::clock::long_date(date, false, false).into(),
                    user_id: None,
                }
            })
        })
        .filter(|suggestion| suggestion.insert.as_ref() != format!("{prefix}{typed}"))
        .take(SUGGESTIONS)
        .collect()
}

/// Which kinds of loaded search results to keep (#1750).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct SearchWith {
    files: bool,
    links: bool,
    /// Loaded results read oldest first (#1754).
    oldest: bool,
    /// Posts by bots and integrations left out (#1764).
    no_bots: bool,
    /// One result per thread: a long thread's matches stop filling the
    /// list (#1793).
    per_thread: bool,
}

/// Keeps the first of `shown` from each thread, a root and its replies
/// being one (#1793); how many it folded away.
fn one_per_thread(shown: &mut Vec<ListedPost>) -> usize {
    let before = shown.len();
    let mut seen = std::collections::HashSet::new();
    shown.retain(|item| {
        let thread = if item.post.root_id.is_empty() {
            &item.post.id
        } else {
            &item.post.root_id
        };
        seen.insert(thread.clone())
    });
    before - shown.len()
}

/// Whether `post` came from a bot or an integration, and not the user.
pub(crate) fn by_bot(post: &crate::channel::Post) -> bool {
    !post.mine && (post.webhook.is_some() || post.tag == Some(crate::profile::AuthorTag::Bot))
}

impl SearchWith {
    /// A new search's filters: none, but for the ones the user keeps on
    /// (#2045). With files, links and the order belong to one search.
    fn remembered(cx: &App) -> Self {
        let (no_bots, per_thread) = SettingsStore::try_global(cx).map_or((false, false), |store| {
            let settings = store.read(cx).get();
            (settings.search_no_bots, settings.search_per_thread)
        });
        Self {
            no_bots,
            per_thread,
            ..Self::default()
        }
    }

    fn keeps(self, post: &crate::channel::Post) -> bool {
        (!self.no_bots || !by_bot(post))
            && (!self.files || !post.files.is_empty())
            && (!self.links
                || !matty_markdown::web_links(&matty_markdown::parse(&post.body)).is_empty())
    }
}

/// A date preset under the search field (#1710).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DatePreset {
    Today,
    Week,
    Month,
}

impl DatePreset {
    const ALL: [Self; 3] = [Self::Today, Self::Week, Self::Month];

    /// The term it adds, as the server reads it: `after:` leaves its own
    /// day out, so a week that starts on Monday is after the Sunday. The
    /// week starts `first` days after Sunday (#1752).
    fn term(self, today: jiff::civil::Date, first: u8) -> Option<String> {
        let day = |date: jiff::civil::Date| date.strftime("%Y-%m-%d").to_string();
        Some(match self {
            Self::Today => format!("on:{}", day(today)),
            Self::Week => {
                let since = (i64::from(today.weekday().to_sunday_zero_offset()) - i64::from(first))
                    .rem_euclid(7);
                let back = since + 1;
                format!(
                    "after:{}",
                    day(today.checked_sub(jiff::Span::new().days(back)).ok()?)
                )
            }
            Self::Month => format!("after:{}", day(today.first_of_month().yesterday().ok()?)),
        })
    }

    fn label(self) -> SharedString {
        match self {
            Self::Today => t!("pane-today"),
            Self::Week => t!("pane-search-this-week"),
            Self::Month => t!("pane-search-this-month"),
        }
    }
}

/// `query` with its date terms swapped for `term`, so a preset replaces
/// the date it had rather than stacking a second one.
fn with_date(query: &str, term: &str) -> String {
    query
        .split_whitespace()
        .filter(|word| {
            !DATE_MODIFIERS
                .iter()
                .any(|modifier| word.starts_with(modifier))
        })
        .chain(std::iter::once(term))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The suggestions for `query`'s last word when it starts with `from:` or
/// `in:` (#129), or a date modifier (#207).
fn suggestions(query: &str, hints: &SearchHints) -> Vec<Suggestion> {
    if query.ends_with(char::is_whitespace) {
        return Vec::new();
    }
    let word = query.rsplit(char::is_whitespace).next().unwrap_or("");
    if let Some(today) = hints.today
        && let Some((prefix, typed)) = DATE_MODIFIERS
            .iter()
            .find_map(|prefix| Some((*prefix, word.strip_prefix(prefix)?)))
    {
        return date_suggestions(prefix, typed, today);
    }
    // `-from:` and `-in:` leave a person or a channel out, and suggest the
    // same names.
    let (minus, word) = match word.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", word),
    };
    let (prefix, typed, options): (_, _, Vec<_>) = if let Some(typed) = word.strip_prefix("from:") {
        (
            "from:",
            typed.trim_start_matches('@'),
            hints
                .people
                .iter()
                .map(|(handle, shown, id)| (handle, shown, Some(id)))
                .collect(),
        )
    } else if let Some(typed) = word.strip_prefix("in:") {
        (
            "in:",
            typed.trim_start_matches(['~', '#']),
            hints
                .channels
                .iter()
                .map(|(handle, shown)| (handle, shown, None))
                .collect(),
        )
    } else {
        return Vec::new();
    };
    let typed = typed.to_lowercase();
    options
        .into_iter()
        .filter(|(handle, shown, _)| {
            handle.to_lowercase().starts_with(&typed)
                || shown
                    .to_lowercase()
                    .split_whitespace()
                    .any(|part| part.starts_with(&typed))
        })
        .filter(|(handle, _, _)| handle.as_ref() != typed)
        .take(SUGGESTIONS)
        .map(|(handle, shown, user_id)| Suggestion {
            insert: format!("{minus}{prefix}{handle}").into(),
            label: shown.clone(),
            detail: if prefix == "from:" {
                format!("@{handle}").into()
            } else {
                format!("~{handle}").into()
            },
            user_id: user_id.cloned(),
        })
        .collect()
}

/// The name typed after `from:` in `query`'s last word, which the server
/// can suggest more people for than Matty has seen.
fn typed_author(query: &str) -> Option<&str> {
    if query.ends_with(char::is_whitespace) {
        return None;
    }
    let word = query.rsplit(char::is_whitespace).next()?;
    let word = word.strip_prefix('-').unwrap_or(word);
    Some(word.strip_prefix("from:")?.trim_start_matches('@'))
}

/// Search results to save as a file (#1868): the query, how many the
/// server found, and those shown, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedResults {
    pub query: SharedString,
    pub found: usize,
    pub results: Vec<SavedResult>,
}

/// One search result in a saved file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedResult {
    pub post_id: SharedString,
    pub author: SharedString,
    pub channel: SharedString,
    pub created_ms: i64,
    pub body: SharedString,
}

/// What the pane shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RightPaneContent {
    Thread(std::rc::Rc<ThreadModel>),
    ChannelInfo(ChannelModel),
    /// The current channel's files, newest first (#208); `None` while
    /// they load.
    ChannelFiles {
        channel_name: SharedString,
        /// A direct or group message's, named without `#`.
        direct: bool,
        files: Option<Vec<FoundFile>>,
    },
    /// The current channel's pinned posts, newest first.
    Pinned {
        channel_name: SharedString,
        /// A direct or group message's, named without `#`.
        direct: bool,
        posts: Vec<ListedPost>,
    },
    /// The user's saved posts across channels, newest first.
    Saved(Vec<ListedPost>),
    /// Posts that mention the user, newest first.
    Mentions(Vec<ListedPost>),
    /// The unread digest (#223): each unread channel's first unread
    /// posts, channel by channel.
    Unreads(Vec<ListedPost>),
    Search(SearchModel),
    /// Someone's profile (#212).
    Profile(UserProfile),
    /// One of the user's posts as it is now, then its earlier versions,
    /// newest first (#963).
    EditHistory(Vec<ListedPost>),
}

impl RightPaneContent {
    /// The listing this is, when it can move to a window of its own.
    pub fn popped_listing(&self) -> Option<PoppedListing> {
        match self {
            Self::Saved(_) => Some(PoppedListing::Saved),
            Self::Mentions(_) => Some(PoppedListing::Mentions),
            Self::Pinned { .. } => Some(PoppedListing::Pinned),
            Self::ChannelFiles { .. } => Some(PoppedListing::Files),
            Self::Search(model) if !model.query.is_empty() => Some(PoppedListing::Search),
            _ => None,
        }
    }
}

/// A listing that can move to a window of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PoppedListing {
    Saved,
    Mentions,
    /// The open channel's pinned messages.
    Pinned,
    /// The search results shown.
    Search,
    /// The open channel's files.
    Files,
}

/// What the pane asks the window to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RightPaneEvent {
    /// See all on the thread's scheduled-messages note.
    OpenScheduled,
    /// A short notice for the window to show, such as "nothing to jump to".
    Notice(SharedString),
    /// "Mark all handled" marked these mentions, for the window's Undo
    /// (#1715).
    MentionsHandled(Vec<String>),
    /// "Copy e-mail addresses" for a thread (#1719): who wrote in it,
    /// for the window to look up; `partial` when older replies are not
    /// loaded.
    CopyThreadEmails {
        ids: Vec<SharedString>,
        partial: bool,
    },
    /// "Mention everyone in this thread": the user ids of who wrote in
    /// it, first post first, for the window to name by username; `partial`
    /// when older replies are not loaded.
    /// The user put away a thread's "Waiting on" line (#1624): the
    /// window offers Undo.
    WaitingPutAway(SharedString),
    MentionPeople {
        ids: Vec<SharedString>,
        partial: bool,
    },
    /// "Save as mention list…" (#1751): these people, under a suggested
    /// name, go into Settings' mention list field to be checked and added.
    SaveMentionList {
        name: String,
        ids: Vec<SharedString>,
        partial: bool,
    },
    /// Offline, the user asked for this action (as sync names it), which
    /// needs the server; nothing changed, and the window says so (#163).
    Offline(&'static str),
    Close,
    /// Expand in the header: the pane takes the channel's place, or goes
    /// back beside it.
    ToggleExpand,
    /// The user confirmed deleting their sent reply; the pane already
    /// dropped it.
    Delete(SharedString),
    /// "Remove from channel" on a member in the channel info (#208).
    /// Every channel info action names the channel its pane showed when
    /// it was drawn: a menu can outlive the pane's channel.
    RemoveMember {
        channel_id: SharedString,
        user_id: SharedString,
    },
    /// "Make channel admin" or "Remove channel admin" on a member (#208).
    SetChannelAdmin {
        channel_id: SharedString,
        user_id: SharedString,
        admin: bool,
    },
    /// The user submitted a message search; sync runs it and calls
    /// `set_search` with the results.
    Search(SharedString),
    /// "My messages" on the empty search: everything the user wrote,
    /// newest first.
    SearchMine,
    /// The user asked for the search's next page.
    SearchMore,
    /// The user picked This team or All teams; `query` runs again.
    SearchScope {
        all: bool,
        query: SharedString,
    },
    /// The reply composer typed `@` and this much of a name; sync asks
    /// the server and [`RightPaneView::set_suggested`] takes the answer.
    SuggestPeople(SharedString),
    /// Asks the server for people on the team whose name starts with this,
    /// for search's `from:`.
    SuggestAuthors(SharedString),
    /// Message menu actions on a thread post, as in the channel (#213).
    CopyLink(SharedString),
    CopyTitledLink {
        post: SharedString,
        text: String,
    },
    /// "Copy links" on the Select messages bar (#1627).
    CopyTitledLinks(Vec<(SharedString, String)>),
    /// "Copy as checklist" on Saved messages.
    CopyChecklist(Vec<crate::channel::ChecklistItem>),
    CopyQuote(crate::channel::QuoteCopy),
    /// "Continue in the channel" (#1731): this reply quoted in its
    /// channel's composer.
    ContinueInChannel {
        channel: SharedString,
        quote: crate::channel::QuoteCopy,
    },
    SetSaved {
        post: SharedString,
        saved: bool,
    },
    SetPinned {
        post: SharedString,
        pinned: bool,
    },
    Forward(SharedString),
    /// The rest of the message menu, as `ChannelEvent`'s of the same names.
    SearchDay {
        channel: SharedString,
        day: SharedString,
    },
    OpenIssue {
        post: SharedString,
        text: String,
    },
    MoveThread(SharedString),
    MoveMine(SharedString),
    Flag(crate::flag::FlagTarget),
    App(crate::apps::AppAsk),
    /// Mark the channel unread from this reply on.
    MarkUnread(SharedString),
    /// Mark the thread under this root read to its last reply (#1865).
    ReadThread(SharedString),
    /// Save the search results shown as a Markdown file (#1868).
    SaveResults(SavedResults),
    Remind {
        post: SharedString,
        at: crate::channel::RemindAt,
    },
    /// The user replied under `root`; the pane already shows the reply
    /// pending (PLAN §4.3).
    Reply {
        root: SharedString,
        text: SharedString,
        /// Tray ids of the reply's files, all uploaded.
        files: Vec<SharedString>,
        /// False when the user removed the link's preview while replying.
        unfurl: bool,
        /// Remind the user at this time (ms) if no one replies (#1603).
        remind: Option<i64>,
        /// Also post the text in the thread's channel, named so (#2029).
        to_channel: Option<SharedString>,
    },
    /// The user scheduled the reply composer's text and these uploads for
    /// `at` (ms since the epoch) under `root` in `channel` (#220); the
    /// composer is already clear.
    Schedule {
        channel: SharedString,
        root: SharedString,
        text: SharedString,
        files: Vec<SharedString>,
        at: i64,
    },
    /// A file went into the reply tray; sync uploads it to the thread's
    /// channel and reports back through `set_upload_status`.
    Upload {
        id: SharedString,
        name: SharedString,
        source: UploadSource,
    },
    /// A file left the reply tray; sync stops its upload.
    CancelUpload(SharedString),
    /// The user asked to upload a failed reply file again.
    RetryUpload(SharedString),
    /// The reply draft has this link; sync asks the server for its
    /// preview and calls `set_link_preview` (#188).
    PreviewLink(SharedString),
    /// The reply draft changed, after a pause in typing, on leaving the
    /// thread or on sending; sync stores it (#114).
    SaveDraft(crate::composer_draft::DraftSave),
    /// Retry a reply that failed; the pane shows it pending again.
    Retry(SharedString),
    /// The user edited a reply waiting to send; it goes with this text
    /// (#195).
    SaveEdit {
        post: SharedString,
        text: SharedString,
        /// The ids of the post's files it keeps, when the edit removed or
        /// added some.
        file_ids: Option<Vec<String>>,
        /// The upload ids of the files it adds.
        uploads: Vec<SharedString>,
    },
    /// The user discarded a reply the server never got; the row is
    /// already gone and sync drops it from the outbox (#195).
    Discard(SharedString),
    /// The user opened the thread under a listed root post.
    OpenThread(SharedString),
    /// The user went back from a thread to the listing it was opened from.
    Back,
    /// The user toggled following the thread under `root`.
    ToggleFollow {
        root: SharedString,
        following: bool,
    },
    /// The user acknowledged a post that asked for it, or took it back
    /// (#220).
    Acknowledge {
        post: SharedString,
        acknowledged: bool,
    },
    ToggleReaction {
        post: SharedString,
        emoji: SharedString,
    },
    /// Jump to `post` in `channel` from a listing.
    Jump {
        channel: SharedString,
        post: SharedString,
    },
    /// The user clicked a file on a post; sync opens or downloads it.
    OpenFile(SharedString),
    /// The user asked for a file's public link, to copy.
    CopyPublicLink(SharedString),
    /// Copy image for a file, as `ChannelEvent::CopyImage`.
    CopyImage {
        file: SharedString,
        preview: Option<std::sync::Arc<gpui_kit::Image>>,
    },
    /// Copy image for a picture already here whole, as
    /// `ChannelEvent::CopyLoadedImage`.
    CopyLoadedImage(std::sync::Arc<gpui_kit::Image>),
    /// The lightbox opened on these image files; the window hands their
    /// full size back through `set_full_image`.
    ViewImages(Vec<SharedString>),
    /// The lightbox draws this image file larger than the server's
    /// preview; the window hands its original back through
    /// `set_full_image`.
    ViewOriginal(SharedString),
    /// The channel info pane asked for the channel's pinned listing.
    OpenPinned(SharedString),
    /// "View edit history" on one of the user's edited posts (#963).
    OpenEditHistory(SharedString),
    /// "Restore" on an earlier version in the edit history (#963).
    RestoreVersion {
        post: SharedString,
        text: SharedString,
        /// The body it replaces, for Undo.
        current: SharedString,
    },
    /// "Files" in the channel info (#208).
    OpenChannelFiles(SharedString),
    /// "Copy link" in the channel info: the channel's address.
    CopyChannelLink(SharedString),
    /// "Notifications" in the channel info: the channel's preferences.
    OpenChannelNotifications(SharedString),
    /// "Add members" in the channel info (#208).
    AddMembers(SharedString),
    /// "Add a channel purpose" or "Add a channel header" in the channel
    /// info, where it has none.
    EditChannel(SharedString, crate::channel_settings::ChannelField),
    /// Convert, archive and the rest of what changes this channel.
    ChannelTask(SharedString, crate::channel::ChannelTask),
    /// Unarchive on an archived channel's info.
    Unarchive(SharedString),
    /// The user clicked a link or an entity chip in a message (#103).
    /// A slash command in the reply composer needs the server or the
    /// window (#210).
    Slash(crate::slash::Request),
    OpenLink(SharedString),
    /// Open a post the client can't draw in the browser.
    OpenInBrowser(SharedString),
    /// Reveal, burn now, or drop a burn-on-read post.
    Burn(crate::burn::BurnRequest),
    /// View profile on a member's profile card; the window shows it here.
    ViewProfile(UserProfile),
    /// A profile card opened: load the person's custom attributes.
    ProfileShown(SharedString),
    /// "Add to channel" on a profile card or the profile pane (#212).
    AddToChannel(UserProfile),
    /// "Reply privately" (#1502) to a post in the thread.
    ReplyPrivately {
        user_id: SharedString,
        post: SharedString,
        quote: String,
    },
    /// Message on a member's profile card.
    OpenDirect {
        user_id: SharedString,
        username: SharedString,
        display_name: SharedString,
    },
    /// Mention on a member's profile card; the window puts `@username `
    /// in the channel composer.
    Mention(SharedString),
    /// The info pane starred or unstarred the channel; it already shows it.
    ToggleFavorite {
        channel: SharedString,
        favorite: bool,
    },
    /// The info pane muted or unmuted the channel; it already shows it.
    ToggleMute {
        channel: SharedString,
        muted: bool,
    },
    /// The user confirmed leaving the channel.
    Leave(SharedString),
    /// The pane lists only the loaded profiles; sync fetches the rest.
    LoadMembers(SharedString),
    /// The thread transcript reached its oldest loaded reply under `root`;
    /// sync pages in the replies before it (#122).
    LoadOlderReplies(SharedString),
    /// "Open in new window" on the thread under `root` (#222).
    PopOut(SharedString),
    /// "Open in new window" on Saved messages, Recent mentions, pinned
    /// messages or search results.
    PopOutListing(PoppedListing),
    /// A button pressed or a menu option picked on an attachment in the
    /// thread (#211); sync runs it as it does from the channel.
    PostAction(crate::interactive::ActionChoice),
    /// Take the link preview off the user's own post.
    RemoveLinkPreview(SharedString),
    /// The user dismissed an ephemeral reply; the pane already dropped it.
    DismissEphemeral(SharedString),
}

/// Rows of the thread transcript before the replies: the root, the
/// replies divider, and the row that pages in older replies (#122).
const THREAD_HEAD: usize = 3;

/// What a lightbox image is.
#[derive(Clone, Debug, PartialEq, Eq)]
enum LightboxItem {
    /// A file on the post, by id.
    File(SharedString),
    /// An image the message links to, by URL.
    Link(SharedString),
    /// A file in the composer's tray, by its upload's id.
    Upload(SharedString),
}

/// Undoes one of the user's own choices for a channel (#1820).
type ResetMine = Rc<dyn Fn(&mut App)>;

/// One of the user's own choices for a channel (#1820): the switch's
/// name, what it says, whether it follows the account (else it is this
/// computer's), and what undoes it.
pub(crate) struct OwnChoice {
    pub name: &'static str,
    pub label: SharedString,
    pub account: bool,
    pub undo: ResetMine,
}

/// The choices the user made for `channel_id` alone, as Channel info's
/// "Only for me" lists them and Settings gathers them (#1827).
/// The channels the user made choices of their own for (#1827), each
/// once.
pub(crate) fn channels_with_own_choices(cx: &App) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    ids.extend(crate::user_notes::aliases(cx).into_keys());
    ids.extend(crate::user_notes::tags(cx).into_keys());
    ids.extend(crate::user_notes::hidden(cx));
    if let Some(store) = SettingsStore::try_global(cx) {
        let settings = store.read(cx).get();
        for list in [
            &settings.guarded_channels,
            &settings.keep_unread,
            &settings.notify_spaced,
            &settings.keywords_ignored,
            &settings.integrations_hidden,
            &settings.activity_hidden,
            &settings.changes_hidden,
            &settings.previews_collapsed_in,
            &settings.notes_on_composer,
        ] {
            ids.extend(list.iter().cloned());
        }
        ids.extend(settings.reply_pins.keys().cloned());
    }
    ids.sort();
    ids.dedup();
    ids.retain(|id| !own_choices(id, cx).is_empty());
    ids
}

pub(crate) fn own_choices(channel_id: &str, cx: &App) -> Vec<OwnChoice> {
    enum Undo {
        Note(String),
        Local(fn(&mut crate::settings::Settings, &str)),
    }
    let id = channel_id.to_string();
    let mut rows: Vec<(&'static str, SharedString, Undo)> = Vec::new();
    if let Some(alias) = crate::user_notes::alias(&id, cx) {
        rows.push((
            "alias",
            t!("pane-mine-alias", name = alias.to_string()),
            Undo::Note(crate::user_notes::alias_key(&id)),
        ));
    }
    if let Some(tag) = crate::user_notes::tags(cx)
        .get(&id)
        .and_then(|tag| crate::sidebar::ColorTag::from_name(tag))
    {
        rows.push((
            "tag",
            t!("pane-mine-tag", color = tag.label().to_string()),
            Undo::Note(crate::user_notes::tag_key(&id)),
        ));
    }
    if crate::user_notes::hidden(cx).contains(&id) {
        rows.push((
            "hidden",
            if crate::user_notes::hidden_until_new(cx).contains(&id) {
                t!("pane-mine-hidden-until-new")
            } else {
                t!("pane-mine-hidden")
            },
            Undo::Note(crate::user_notes::hidden_key(&id)),
        ));
    }
    if let Some(store) = SettingsStore::try_global(cx) {
        let settings = store.read(cx).get();
        let has = |list: &[String]| list.iter().any(|kept| kept == &id);
        type Lists = [(
            &'static str,
            SharedString,
            bool,
            fn(&mut crate::settings::Settings, &str),
        ); 10];
        let lists: Lists = [
            (
                "guard",
                t!("pane-mine-guard"),
                settings.guards(&id),
                // Back to the default, which may still ask where
                // guests can read (#1812).
                |s, id| {
                    s.guarded_channels.retain(|kept| kept != id);
                    s.unguarded_channels.retain(|kept| kept != id);
                },
            ),
            (
                "keep-unread",
                t!("pane-mine-keep-unread"),
                settings.keeps_unread(&id),
                |s, id| s.keep_unread.retain(|kept| kept != id),
            ),
            (
                "spaced",
                t!(
                    "pane-mine-spaced",
                    minutes = crate::main_window::NOTIFY_SPACING_MINUTES
                ),
                has(&settings.notify_spaced),
                |s, id| s.notify_spaced.retain(|kept| kept != id),
            ),
            (
                "keywords",
                t!("pane-mine-keywords"),
                has(&settings.keywords_ignored),
                |s, id| s.keywords_ignored.retain(|kept| kept != id),
            ),
            (
                "integrations",
                t!("pane-mine-integrations"),
                has(&settings.integrations_hidden),
                |s, id| s.integrations_hidden.retain(|kept| kept != id),
            ),
            (
                "activity",
                t!("pane-mine-activity"),
                has(&settings.activity_hidden),
                |s, id| s.activity_hidden.retain(|kept| kept != id),
            ),
            (
                "changes",
                t!("pane-mine-changes"),
                has(&settings.changes_hidden),
                |s, id| s.changes_hidden.retain(|kept| kept != id),
            ),
            (
                "previews",
                t!("pane-mine-previews"),
                has(&settings.previews_collapsed_in),
                |s, id| s.previews_collapsed_in.retain(|kept| kept != id),
            ),
            (
                "note",
                t!("pane-mine-note"),
                has(&settings.notes_on_composer),
                |s, id| s.notes_on_composer.retain(|kept| kept != id),
            ),
            (
                "replies",
                t!("pane-mine-replies", count = settings.reply_pins(&id).len()),
                !settings.reply_pins(&id).is_empty(),
                |s, id| {
                    s.reply_pins.remove(id);
                },
            ),
        ];
        for (name, label, on, undo) in lists {
            if on {
                rows.push((name, label, Undo::Local(undo)));
            }
        }
    }
    rows.into_iter()
        .map(|(name, label, undo)| match undo {
            Undo::Note(key) => OwnChoice {
                name,
                label,
                account: true,
                undo: Rc::new(move |cx: &mut App| crate::user_notes::set(&key, "", cx)),
            },
            Undo::Local(undo) => {
                let id = id.clone();
                OwnChoice {
                    name,
                    label,
                    account: false,
                    undo: Rc::new(move |cx: &mut App| {
                        if let Some(store) = SettingsStore::try_global(cx) {
                            let id = id.clone();
                            store.update(cx, |store, cx| store.update(cx, |s| undo(s, &id)));
                        }
                    }),
                }
            }
        })
        .collect()
}

#[derive(Clone)]
enum InfoEntry {
    ArchivedNote,
    About,
    Actions,
    LocalTimes,
    MembersHeader,
    MembersFilter,
    MembersGuestHint,
    SectionHeading(SharedString),
    Member {
        profile_ix: usize,
        admin: bool,
        roles: bool,
        removable: bool,
    },
    LoadAllMembers,
}

/// Keeps a list's scroll place when only its length changed, such as a
/// "More results" page or "Load all members" appending rows, or a row
/// removed: the rows past the old end are new, the rest keep their place.
/// A new query or kind of list resets it instead.
pub(crate) fn fit_list(list: &gpui_kit::ListState, count: usize) {
    let old = list.item_count();
    if count > old {
        list.splice(old..old, count - old);
    } else if count < old {
        list.splice(count..old, 0);
    }
}

#[cfg(test)]
mod fit_list_tests {
    use gpui_kit::{ListAlignment, ListOffset, ListState, px};

    #[test]
    fn a_longer_or_shorter_list_keeps_its_place() {
        let list = ListState::new(10, ListAlignment::Top, px(500.));
        list.scroll_to(ListOffset {
            item_ix: 6,
            offset_in_item: px(0.),
        });

        super::fit_list(&list, 15);
        assert_eq!(
            (list.item_count(), list.logical_scroll_top().item_ix),
            (15, 6)
        );

        super::fit_list(&list, 12);
        assert_eq!(
            (list.item_count(), list.logical_scroll_top().item_ix),
            (12, 6)
        );

        list.reset(12);
        assert_eq!(list.logical_scroll_top().item_ix, 0);
    }
}

type ListingKey = (&'static str, Option<SharedString>);
type FilesKey = (bool, Option<SharedString>, Option<SharedString>);
type InfoKey = (SharedString, Option<String>, bool);

type ClockCacheEntry = (
    SharedString,
    u64,
    i64,
    Vec<crate::profile::LocalTime>,
    Option<Option<(u16, u16)>>,
);

pub struct RightPaneView {
    /// Its part in the window's chrome (`crate::chrome`).
    chrome: crate::chrome::PaneChrome,
    /// The text selected when a post's menu opened, for its Quote: the
    /// click on the menu item clears the window's selection first.
    menu_selection: String,
    /// `style::composer_cap` as of the last render.
    composer_cap: gpui_kit::Pixels,
    content: Option<RightPaneContent>,
    /// Redraws revealed burn-on-read posts' countdowns.
    burn_ticker: crate::burn::Ticker,
    /// Moves channel info's local times on each minute (#1532).
    info_clock: Option<gpui_kit::Task<()>>,
    list: Entity<MessageListState>,
    composer: Entity<ComposerState>,
    /// The formatting row's text style menu over `composer`.
    heading_menu: Entity<MenuState>,
    focus: FocusHandle,
    /// Focus of the thread transcript while a row is keyboard-selected.
    thread_focus: FocusHandle,
    /// The keyboard-selected row of the thread transcript (PLAN §4.2).
    selection: Option<usize>,
    /// The selection before a post's menu opened on its row and selected
    /// it, given back when the menu closes.
    selection_before_menu: Option<Option<usize>>,
    /// The part of the selected row that shows, as last painted.
    selected_at: gpui_kit::Bounds<gpui_kit::Pixels>,
    /// Where the link under the pointer goes.
    link_status: Entity<crate::link_status::LinkStatus>,
    /// Where the thread was scrolled at the last render, to tell a scroll.
    link_scroll_top: std::cell::Cell<Option<(usize, gpui_kit::Pixels)>>,
    /// "Select messages" in a thread: the posts picked to copy or quote
    /// together, while the user is picking (#1617).
    picking: Option<Vec<SharedString>>,
    /// Links in this thread (#1623).
    links_dialog: Entity<crate::channel::links_dialog::LinksDialog>,
    /// An older page of the thread's replies is on its way (#122).
    loading_older: bool,
    /// The shared right-click menu over thread rows.
    menu: Entity<MenuState>,
    /// The current user's display name, for optimistic rows.
    me: SharedString,
    /// The current user's username once the server named them, so the
    /// member list leaves their own row alone.
    me_username: SharedString,
    /// The open channel's people, for the presence dots of a listing's
    /// authors (#135) and of a thread's who are not in
    /// [`ThreadModel::people`]; the window keeps it in step with the
    /// channel's.
    profiles: Vec<UserProfile>,
    /// Part of every profile card's id: bumping it after a card's action
    /// closes the card, since a new id starts closed.
    profile_cards: usize,
    /// What the server said about names typed after `@` in a reply.
    people: crate::channel::PeopleAsk,
    /// The server's people for the name typed after search's `from:`.
    authors: crate::channel::PeopleAsk,
    /// The channels `~` can complete in a reply.
    directory: std::sync::Arc<[crate::sidebar::ChannelRow]>,
    /// Who is typing a reply in the thread (#137).
    typing: Vec<SharedString>,
    draft_len: usize,
    /// "Send, remind me if no reply" (#1603), as in the channel's
    /// composer: set for the next reply, kept through its checks.
    remind_next: Option<i64>,
    remind_send: Option<i64>,
    /// "Reply and send to the channel" (#2029): set for the next reply, and
    /// what it carries to the channel.
    to_channel_next: bool,
    to_channel_send: bool,
    /// Whether the reply's preview shows above its composer (#906).
    previewing: bool,
    /// Which thread's draft the composer holds, and what was saved of it.
    draft: crate::composer_draft::ComposerDraft,
    _draft_task: Option<gpui_kit::Task<()>>,
    /// This pane's window, to put a thread's draft in the composer once the
    /// pane switches threads.
    window: gpui_kit::AnyWindowHandle,
    /// The preview above the reply composer (#188).
    link: crate::draft_link::DraftLink,
    /// Files waiting to go with the reply, and a reply waiting on them.
    tray: UploadTray,
    _link_task: Option<gpui_kit::Task<()>>,
    pending_seq: usize,
    /// Which of the user's replies still look sent while on their way.
    send_grace: crate::post_row::SendGrace,
    /// The search field at the top of the Search listing.
    search: Entity<InputState>,
    /// Channel info's member search, and the channel it was typed for:
    /// another channel's list shows unfiltered.
    member_filter: Entity<InputState>,
    member_filter_channel: SharedString,
    /// Narrows Saved messages and Pinned messages to the posts that hold
    /// every word typed (#1511).
    list_filter: Entity<InputState>,
    /// The pane changed listings; the next frame, which has the window,
    /// empties `list_filter`.
    clear_list_filter: bool,
    /// Which listing `list_filter` was typed for.
    list_filter_for: Option<SharedString>,
    /// Saved messages shows the ones marked done (#1529).
    saved_done_tab: bool,
    /// Recent mentions shows those marked handled (#1638).
    mentions_done_tab: bool,
    /// ... or those snoozed till later (#1825), and the timer that brings
    /// the next one back, with when.
    mentions_later_tab: bool,
    mention_wake: Option<(i64, gpui_kit::Task<()>)>,
    /// Each listed post's lowercased searchable text, by post id, made once
    /// per listing rather than every frame.
    listed_text: std::collections::HashMap<SharedString, String>,
    /// Earlier versions in the edit history showing what changed, by
    /// their post id (#1524).
    /// The comparison is made once, when it is asked for.
    history_changes: std::collections::HashMap<SharedString, Option<VersionChanges>>,
    /// The channel whose member list shows each person's role menu, after
    /// Manage in Channel info, as Mattermost's members pane has it.
    managing_members: Option<SharedString>,
    /// The channel whose member list was just copied (#1562).
    members_copied: Option<SharedString>,
    /// The listing a thread was opened from, by its root, for the thread
    /// header's Back button, as in Mattermost.
    back: Option<(SharedString, RightPaneContent)>,
    /// The root of the thread whose files show in place of its
    /// conversation (#1723).
    thread_files: Option<SharedString>,
    /// The saved, pinned or mentions listing has yet to come from sync.
    loading: bool,
    /// The reply box takes the caret once the thread is on screen: a thread
    /// opened to reply arrives from sync after the pane opens.
    focus_reply: bool,
    /// Text for the reply box of the thread under the root once it shows
    /// with its draft (#1727).
    reply_with: Option<(SharedString, String)>,
    /// Saved messages show only this channel's, by id and name (#1730).
    saved_in: Option<(SharedString, SharedString)>,
    /// The thread under this root shows only this person's replies, by
    /// root, user id and name (#1735).
    thread_only: Option<(SharedString, SharedString, SharedString)>,
    /// What `from:` and `in:` can suggest, and what they suggest now.
    hints: SearchHints,
    /// The search shows its Files tab, not its Messages one (#207).
    search_files_tab: bool,
    /// The one channel search results are narrowed to (#1665).
    search_channel: Option<SharedString>,
    /// Keep only loaded results with files, or with web links (#1750).
    search_with: SearchWith,
    filters_open: bool,
    /// Which kinds of file the Files lists show (#1006).
    file_kind: Entity<crate::ui::select::SelectState>,
    /// Files lists show only this person's files (#1790), chosen from a
    /// file's caption; cleared when the list is another channel's or
    /// another search's.
    file_author: Option<SharedString>,
    /// When the mentions Recent mentions shows were posted.
    mention_date: Entity<crate::ui::select::SelectState>,
    /// Why the mentions Recent mentions shows mention the user.
    mention_type: Entity<crate::ui::select::SelectState>,
    /// Recent mentions leave out bots and integrations (#1778).
    mention_no_bots: bool,
    /// The Unreads list keeps to messages that mention the user (#1859).
    unreads_mentions: bool,
    suggestions: Vec<Suggestion>,
    /// The suggestion the arrow keys point at, which Enter picks.
    suggestion_at: Option<usize>,
    /// The image viewer over a post's images.
    lightbox: Entity<LightboxState>,
    _tray_preview: Option<gpui_kit::Subscription>,
    lightbox_handle: DialogHandle,
    /// What each lightbox image is: a file id to download, or the URL of
    /// an image the message links to (#683).
    lightbox_items: Vec<LightboxItem>,
    /// The file in the lightbox whose original was last asked for.
    original_asked: Option<SharedString>,
    /// The "Leave channel?" confirmation.
    leave: DialogHandle,
    /// Asks before a link whose text names another site opens (#1644).
    link_check: crate::link_check::LinkCheck,
    /// "Between…" under the search field (#1872), and the query it adds
    /// its dates to.
    between: Entity<crate::search_between::SearchBetween>,
    between_query: SharedString,
    /// The pinned search being named, and its field (#1884).
    naming: Option<(String, Entity<InputState>, gpui_kit::Subscription)>,
    /// "View source": the dialog, and the text it shows.
    source: DialogHandle,
    ticks: tick_tasks::Ticks,
    source_body: Option<SharedString>,
    /// The source dialog shows the tables and code wide (#1664).
    source_wide: bool,
    /// The connection is down, so pending replies wait for it (#195).
    away: bool,
    /// The banner says the user is offline: actions that need the server
    /// are refused before the pane changes, and empty listings say why
    /// (#163).
    offline: bool,
    /// The reply being edited in place, waiting to send (#195).
    editing: Option<ReplyEdit>,
    /// "Discard this message?" and the reply it is about.
    discard: DialogHandle,
    discarding: Option<SharedString>,
    /// "Send without a file?" (#1492) and the reply it holds.
    no_attachment: DialogHandle,
    /// "You just sent this" before a repeated reply (#1537).
    duplicate: DialogHandle,
    held_reply: Option<SharedString>,
    /// "This looks like a secret" (#1504), holding `held_reply`.
    secret_check: DialogHandle,
    /// "Send to this channel?" (#1669), holding `held_reply`.
    send_guard: DialogHandle,
    /// "Reply to a quiet thread?" (#1810), holding `held_reply`, and
    /// how many days the thread has been quiet.
    quiet_thread: DialogHandle,
    quiet_days: i64,
    /// "Reset your choices here?" (#1820), and what resetting undoes.
    reset_mine: DialogHandle,
    resetting: Vec<ResetMine>,
    /// Renames a tray file (#1497).
    file_rename: Entity<crate::file_rename::FileRename>,
    reply_editor: Entity<crate::saved_replies::ReplyEditor>,
    /// Find in thread (#1498).
    find: Option<crate::find_bar::FindBar>,
    /// The reply a notification opened the thread at, tinted for a few
    /// seconds as the channel tints a permalink's post (#141).
    permalink: Option<SharedString>,
    _permalink_task: Option<gpui_kit::Task<()>>,
    /// A jump waiting for its thread to arrive: the root and the post.
    pending_jump: Option<(SharedString, SharedString)>,
    /// The pane is a pop-out window's whole content (#222): its header
    /// offers neither Expand nor another window.
    popped_out: bool,
    /// The pane shows in the channel's place; its header offers Collapse.
    expanded: bool,
    /// The menus on the thread's attachments (#211).
    action_menus: std::rc::Rc<std::cell::RefCell<crate::interactive::Menus>>,
    /// Cached dialog host so closed dialogs skip rebuilding every frame.
    dialogs: Option<Entity<crate::dialog_layer::DialogLayer<Self>>>,
    /// Cached thread transcript view isolated from composer/dialog redraws.
    thread_transcript: Option<Entity<ThreadTranscript>>,
    /// Generation bumped only when thread transcript state changes.
    thread_gen: u64,
    /// `thread_gen` at which `action_menus` was last synchronized.
    menus_gen: u64,
    /// Generation bumped when channel info profiles change.
    profiles_gen: u64,
    /// Cached `(channel_id, profiles_gen, minute_bucket, local_times, work_hours)`.
    clock_cache: std::cell::RefCell<Option<ClockCacheEntry>>,
    /// Virtualized list states for listings, files, and channel info.
    listing_state: std::cell::RefCell<(ListingKey, gpui_kit::ListState)>,
    files_state: std::cell::RefCell<(FilesKey, gpui_kit::ListState)>,
    info_state: std::cell::RefCell<(InfoKey, gpui_kit::ListState)>,
    /// Slash commands typed in the reply composer (#210).
    slash: crate::slash::Slash,
    /// Picks a custom time for "Schedule message" (#220).
    schedule_dialog: Entity<crate::scheduled::ScheduleDialog>,
    /// Picks the time for "Remind me → Custom…" (#1021).
    remind_dialog: Entity<crate::scheduled::ScheduleDialog>,
    /// The command palette's Insert a date.
    date_dialog: Entity<crate::channel::jump_date::JumpDateDialog>,
    /// The reply the reminder dialog is for.
    remind_post: Option<SharedString>,
    /// Where Ctrl+Up has got to in the sent messages (#1023).
    sent: crate::composer_history::Browse,
    /// The full emoji picker, on the reply composer's emoji button, for the
    /// reply or for a reaction, as in the channel (#679).
    picker: Entity<EmojiPickerState>,
    /// The picker's GIFs tab, when the server offers GIFs (#958).
    gifs: Entity<crate::gifs::ComposerGifs>,
    picker_open: bool,
    /// Where a post's reaction picker opened, beside the button that asked;
    /// `None` opens it at the composer's emoji button.
    /// The picker is open for the edit box, not to react.
    picker_edits: bool,
    picker_at: Option<gpui_kit::Point<gpui_kit::Pixels>>,
    /// The post and press that last closed the reaction picker from outside.
    picker_closed_by: Option<(SharedString, gpui_kit::Point<gpui_kit::Pixels>)>,
    /// The post the picker reacts to; `None` types into the reply.
    picker_target: Option<SharedString>,
    _subscriptions: Vec<gpui_kit::Subscription>,
}

/// A reply open in its in-place editor.
struct ReplyEdit {
    post: SharedString,
    composer: Entity<ComposerState>,
    heading: Entity<MenuState>,
    /// Files taken off the reply, which go when the edit is saved.
    removed: Vec<SharedString>,
    /// Files added to the reply, uploading until the edit is saved.
    added: UploadTray,
    _subscription: gpui_kit::Subscription,
}

impl EventEmitter<RightPaneEvent> for RightPaneView {}

impl Focusable for RightPaneView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The thread's list of `rows`: a thread too short to fill the pane sits at
/// its bottom, above the reply box, as a conversation does, with the space
/// above the root post. A longer one scrolls the same either way.
fn thread_list(rows: usize, cx: &mut Context<MessageListState>) -> MessageListState {
    MessageListState::new(rows, cx).with_alignment(gpui_kit::ListAlignment::Bottom)
}

impl RightPaneView {
    /// The widest an inline image shows in a post here: docked, the pane's
    /// width less the row's avatar and padding.
    fn inline_image_width(&self, cx: &App) -> f32 {
        let widest = crate::links::INLINE_IMAGE_MAX_WIDTH;
        if self.popped_out || self.expanded {
            return widest;
        }
        let pane = SettingsStore::global(cx).read(cx).get().right_pane_width;
        (pane - 96.).clamp(160., widest)
    }
}

impl RightPaneView {
    /// The hover toolbar with the buttons picked in Settings (#1663, #1674), as
    /// in the channel; Reply is left out, the thread being open.
    fn hover_actions(
        view: &gpui_kit::WeakEntity<Self>,
        post: &Post,
        cx: &mut App,
    ) -> gpui_kit::AnyElement {
        let id = post.id.clone();
        let buttons = SettingsStore::try_global(cx)
            .map(|store| store.read(cx).get().hover_buttons)
            .unwrap_or_default();
        let emit = |part: &str, icon: LucideIcon, label: SharedString, event: RightPaneEvent| {
            post_row::extra_action(
                view,
                &id,
                part,
                icon,
                label,
                move |_, _, cx| cx.emit(event.clone()),
                cx,
            )
        };
        let mut extra = Vec::new();
        if post.status == PostStatus::Sent {
            if buttons.forward {
                extra.push(emit(
                    "forward",
                    LucideIcon::Forward,
                    t!("chan-forward"),
                    RightPaneEvent::Forward(id.clone()),
                ));
            }
            if buttons.copy_link {
                extra.push(emit(
                    "copy-link",
                    LucideIcon::Link,
                    t!("chan-copy-link"),
                    RightPaneEvent::CopyLink(id.clone()),
                ));
            }
            if buttons.mark_unread {
                extra.push(emit(
                    "unread",
                    LucideIcon::MailOpen,
                    t!("chan-mark-unread"),
                    RightPaneEvent::MarkUnread(id.clone()),
                ));
            }
            if buttons.pin {
                extra.push(emit(
                    "pin",
                    if post.pinned {
                        LucideIcon::PinOff
                    } else {
                        LucideIcon::Pin
                    },
                    if post.pinned {
                        t!("chan-unpin")
                    } else {
                        t!("chan-pin")
                    },
                    RightPaneEvent::SetPinned {
                        post: id.clone(),
                        pinned: !post.pinned,
                    },
                ));
            }
            if buttons.save {
                extra.push(emit(
                    "save",
                    if post.saved {
                        LucideIcon::BookmarkCheck
                    } else {
                        LucideIcon::Bookmark
                    },
                    if post.saved {
                        t!("chan-unsave")
                    } else {
                        t!("chan-save")
                    },
                    RightPaneEvent::SetSaved {
                        post: id.clone(),
                        saved: !post.saved,
                    },
                ));
            }
        }
        post_row::hover_actions(view, post, extra, cx)
    }
}

impl RightPaneView {
    /// The image viewer, with a right-click menu for the image it shows, as
    /// in the channel.
    fn new_lightbox(cx: &mut Context<Self>) -> Entity<LightboxState> {
        let view = cx.weak_entity();
        cx.new(|cx| {
            let mut lightbox = LightboxState::new([]);
            lightbox.set_context_menu(
                move |index, _, _, cx| {
                    view.upgrade()
                        .map(|this| this.read(cx).lightbox_menu(&view, index, cx))
                        .unwrap_or_default()
                },
                cx,
            );
            lightbox
        })
    }

    /// The thread's posts, whose images the lightbox shows.
    fn lightbox_posts(&self) -> Vec<&Post> {
        match &self.content {
            Some(RightPaneContent::Thread(thread)) => std::iter::once(&thread.root)
                .chain(thread.replies.iter())
                .collect(),
            _ => Vec::new(),
        }
    }

    /// A right-click on the lightbox's image `index`: Copy image (a file's
    /// original, fetched if need be), then what the file or link offers.
    fn lightbox_menu(
        &self,
        view: &gpui_kit::WeakEntity<Self>,
        index: usize,
        cx: &App,
    ) -> Vec<crate::ui::menu::MenuItem> {
        let posts = self.lightbox_posts();
        let menu = match self.lightbox_items.get(index) {
            Some(LightboxItem::File(file)) => {
                let action = |run: fn(&mut Self, SharedString, &mut Context<Self>)| {
                    let (view, file) = (view.clone(), file.clone());
                    Rc::new(move |cx: &mut App| {
                        view.update(cx, |this, cx| run(this, file.clone(), cx)).ok();
                    }) as crate::post_row::MenuAction
                };
                crate::post_row::LightboxMenu {
                    copy: Some(action(Self::copy_post_image)),
                    download: Some(action(Self::open_post_file)),
                    public_link: crate::priority::Features::read(cx)
                        .public_links
                        .then(|| action(Self::copy_post_file_link)),
                    address: None,
                }
            }
            Some(LightboxItem::Link(url)) => crate::post_row::LightboxMenu {
                copy: posts
                    .iter()
                    .flat_map(|post| post.embeds.iter())
                    .find_map(|embed| match embed {
                        crate::embeds::Embed::Image(image) if image.url == *url => {
                            image.loaded.clone()
                        }
                        _ => None,
                    })
                    .map(|image| {
                        let view = view.clone();
                        Rc::new(move |cx: &mut App| {
                            let image = image.clone();
                            view.update(cx, |_, cx| {
                                cx.emit(RightPaneEvent::CopyLoadedImage(image))
                            })
                            .ok();
                        }) as crate::post_row::MenuAction
                    }),
                download: None,
                public_link: None,
                address: Some(url.clone()),
            },
            Some(LightboxItem::Upload(_)) | None => return Vec::new(),
        };
        menu.items("thread")
    }
}

impl crate::channel::CopyHost for RightPaneView {
    fn copy_post(&self, id: &str) -> Option<&Post> {
        crate::find_bar::FindHost::find_post(self, id)
    }
}

impl PostHost for RightPaneView {
    const PREFIX: &'static str = "thread";

    fn retry_post(&mut self, id: SharedString, cx: &mut Context<Self>) {
        self.retry(id, cx);
    }

    fn discard_post(&mut self, id: SharedString, _: &mut Window, cx: &mut Context<Self>) {
        let ephemeral = self
            .thread_post(&id)
            .is_some_and(|post| post.status == PostStatus::Ephemeral);
        if ephemeral {
            self.dismiss(id, cx);
        } else {
            self.discard(id, cx);
        }
    }

    fn react_to(&mut self, id: SharedString, emoji: SharedString, cx: &mut Context<Self>) {
        self.toggle_reaction(id, emoji, cx);
    }

    fn may_react(&self) -> bool {
        match &self.content {
            Some(RightPaneContent::Thread(thread)) => !thread.no_reactions,
            _ => true,
        }
    }

    fn pick_reaction(
        &mut self,
        id: SharedString,
        at: Option<gpui_kit::Point<gpui_kit::Pixels>>,
        cx: &mut Context<Self>,
    ) {
        if crate::post_row::closed_by_press(self.picker_closed_by.take(), &id, at) {
            return;
        }
        if self.picker_open && self.picker_target.as_ref() == Some(&id) {
            self.picker_open = false;
            self.picker_target = None;
            self.picker_at = None;
            cx.notify();
            return;
        }
        self.open_picker(Some(id), cx);
        self.picker_at = at;
    }

    fn pick_edit_emoji(
        &mut self,
        id: SharedString,
        at: Option<gpui_kit::Point<gpui_kit::Pixels>>,
        cx: &mut Context<Self>,
    ) {
        let edits = !(self.picker_open && self.picker_target.as_ref() == Some(&id));
        self.pick_reaction(id, at, cx);
        self.picker_edits = edits && self.picker_open;
    }

    fn post_menu_open(&self, cx: &App) -> bool {
        // A post's reaction picker counts too: its button's tooltip would
        // sit over it.
        self.menu.read(cx).is_open() || (self.picker_open && self.picker_at.is_some())
    }

    fn open_post_menu_at(
        &mut self,
        post: &Post,
        at: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        post_menu::open(self, post, Vec::new(), true, at, window, cx);
    }

    fn open_post_link(&mut self, url: SharedString, cx: &mut Context<Self>) {
        cx.emit(RightPaneEvent::OpenLink(url));
    }

    fn confirm_link(
        &mut self,
        url: SharedString,
        mismatch: crate::link_check::Mismatch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.link_check.ask(url, mismatch, window, cx);
        cx.notify();
    }

    fn open_link_menu(
        &mut self,
        id: SharedString,
        url: SharedString,
        at: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(post) = self.thread_post(&id).cloned() else {
            return;
        };
        let items = post_row::link_items(&cx.entity().downgrade(), &url, &post, cx);
        self.select_for_menu(&id, window, cx);
        post_menu::open(self, &post, items, false, at, window, cx);
    }

    fn open_post_file(&mut self, file: SharedString, cx: &mut Context<Self>) {
        cx.emit(RightPaneEvent::OpenFile(file));
    }

    fn copy_post_file_link(&mut self, file: SharedString, cx: &mut Context<Self>) {
        cx.emit(RightPaneEvent::CopyPublicLink(file));
    }

    fn copy_post_image(&mut self, file: SharedString, cx: &mut Context<Self>) {
        let preview = self.lightbox_posts().into_iter().find_map(|post| {
            post.files
                .iter()
                .find(|shown| shown.id == file)
                .and_then(|shown| match &shown.preview {
                    Some(crate::attachments::UploadSource::Image(image)) => Some(image.clone()),
                    _ => None,
                })
        });
        cx.emit(RightPaneEvent::CopyImage { file, preview });
    }

    fn open_file_menu(
        &mut self,
        id: SharedString,
        file: SharedString,
        at: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(post) = self.thread_post(&id).cloned() else {
            return;
        };
        let items = post_row::file_items(&cx.entity().downgrade(), &file, &post.files, cx);
        self.select_for_menu(&id, window, cx);
        post_menu::open(self, &post, items, false, at, window, cx);
    }

    fn open_in_browser(&mut self, post: SharedString, cx: &mut Context<Self>) {
        cx.emit(RightPaneEvent::OpenInBrowser(post));
    }

    fn reveal_post(&mut self, id: SharedString, cx: &mut Context<Self>) {
        cx.emit(RightPaneEvent::Burn(crate::burn::BurnRequest::Reveal(id)));
    }

    fn burn_post_now(&mut self, post: SharedString, mine: bool, cx: &mut Context<Self>) {
        cx.emit(RightPaneEvent::Burn(crate::burn::BurnRequest::Now {
            post,
            mine,
        }));
    }

    fn open_post_image(
        &mut self,
        post: &Post,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_lightbox(post, index, window, cx);
    }

    fn open_linked_post_image(
        &mut self,
        post: &Post,
        url: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_linked_image(post, url, window, cx);
    }

    fn acknowledge_post(&mut self, post: SharedString, acknowledged: bool, cx: &mut Context<Self>) {
        cx.emit(RightPaneEvent::Acknowledge { post, acknowledged });
    }

    fn remove_link_preview(&mut self, post: SharedString, cx: &mut Context<Self>) {
        let key = "remove link preview"; // i18n-ignore: an offline key
        if !self.refused_offline(key, cx) {
            cx.emit(RightPaneEvent::RemoveLinkPreview(post));
        }
    }

    fn run_post_action(
        &mut self,
        choice: crate::interactive::ActionChoice,
        cx: &mut Context<Self>,
    ) {
        self.run_action(choice, cx);
    }

    fn jump_to_post(&mut self, channel: SharedString, post: SharedString, cx: &mut Context<Self>) {
        cx.emit(RightPaneEvent::Jump { channel, post });
    }

    fn collapse_post_previews(
        &mut self,
        post: SharedString,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) {
        // Remembered with the channel's choice for the same post; the pane
        // remeasures on the settings change.
        let store = SettingsStore::global(cx);
        if store.read(cx).get().previews_collapsed(&post, None) != collapsed {
            store.update(cx, |store, cx| {
                store.update(cx, |settings| {
                    settings.choose_previews(&post, None, collapsed)
                })
            });
        }
    }

    fn cancel_post_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_edit(window, cx);
    }

    fn save_post_edit(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.save_edit(text, window, cx);
    }

    fn remove_edit_file(&mut self, file: SharedString, cx: &mut Context<Self>) {
        let Some(editing) = self.editing.as_mut() else {
            return;
        };
        if editing
            .added
            .uploads()
            .iter()
            .any(|upload| upload.id == file)
        {
            editing.added.remove(&file);
            cx.emit(RightPaneEvent::CancelUpload(file));
        } else {
            editing.removed.push(file);
        }
        self.list.update(cx, |list, cx| list.remeasure(cx));
        self.notify_thread(cx);
    }

    fn open_edit_history(&mut self, id: SharedString, cx: &mut Context<Self>) {
        cx.emit(RightPaneEvent::OpenEditHistory(id));
    }

    fn attach_edit_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::attachments::pick_files(window, cx, |this: &mut Self, files, cx| {
            this.add_edit_sources(files, cx)
        });
    }

    fn retry_edit_upload(&mut self, file: SharedString, cx: &mut Context<Self>) {
        if let Some(editing) = self.editing.as_mut()
            && editing
                .added
                .uploads()
                .iter()
                .any(|upload| upload.id == file)
        {
            editing
                .added
                .set_status(&file, AttachmentStatus::Uploading(0.));
            cx.emit(RightPaneEvent::RetryUpload(file));
            self.notify_thread(cx);
        }
    }
}

impl MenuHost for RightPaneView {
    fn menu_place(&self, _: &Post, cx: &App) -> Place {
        let place = Place {
            away: self.away,
            react: self.may_react(),
            own_window: self.popped_out,
            ..Place::default()
        };
        let Some(RightPaneContent::Thread(thread)) = &self.content else {
            return Place {
                at: At::Listing,
                version: matches!(&self.content, Some(RightPaneContent::EditHistory(_))),
                ..place
            };
        };
        Place {
            at: At::Thread,
            channel: thread.channel_id.clone(),
            channel_name: thread.channel_name.clone(),
            delete_others: thread.rights.delete_others,
            move_thread: thread.rights.move_thread,
            flag: thread.rights.flag,
            write: self.may_quote(),
            private_reply: !thread.direct,
            following: thread.following,
            waiting_hidden: !thread.waiting_on.is_empty() && waiting_dismissed(&thread.root.id, cx),
            ..place
        }
    }

    fn menu_act(&mut self, post: &Post, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        let id = post.id.clone();
        let in_thread = matches!(&self.content, Some(RightPaneContent::Thread(_)));
        cx.emit(match act {
            Act::React(at) => return self.pick_reaction(id, at, cx),
            Act::Reply if in_thread => {
                self.selection = None;
                return self.focus_reply(cx);
            }
            Act::Reply => return self.open_listed_thread(post.thread_root(), cx),
            Act::ReplyWith(text) => {
                self.reply_with(post.thread_root(), text.to_string(), cx);
                return self.focus_reply(cx);
            }
            Act::Forward => RightPaneEvent::Forward(id),
            Act::Save => RightPaneEvent::SetSaved {
                post: id,
                saved: !post.saved,
            },
            Act::Unread => RightPaneEvent::MarkUnread(id),
            Act::Remind(at) => RightPaneEvent::Remind { post: id, at },
            Act::RemindCustom => {
                self.remind_post = Some(id);
                return self
                    .remind_dialog
                    .update(cx, |dialog, cx| dialog.open(None, None, window, cx));
            }
            Act::CopyLink => RightPaneEvent::CopyLink(id),
            Act::CopyTitledLink(text) => RightPaneEvent::CopyTitledLink { post: id, text },
            Act::CopyQuote(quote) => RightPaneEvent::CopyQuote(quote),
            Act::Edit => return self.start_edit(id, window, cx),
            Act::Delete => return self.ask_discard(id, window, cx),
            Act::Retry => return self.retry(id, cx),
            Act::Dismiss => return self.dismiss(id, cx),
            Act::Pin => RightPaneEvent::SetPinned {
                post: id,
                pinned: !post.pinned,
            },
            Act::Follow => return self.toggle_follow(cx),
            Act::ThreadWindow => RightPaneEvent::PopOut(post.thread_root()),
            Act::Quote => return self.quote(&id, window, cx),
            Act::ReplyPrivately => return self.reply_privately(&id, window, cx),
            Act::Insert(text) => {
                return self.composer.update(cx, |composer, cx| {
                    composer.insert(text, window, cx);
                    composer.focus(window, cx);
                });
            }
            Act::PutBack(text) => {
                return crate::channel::put_back_into(&self.composer, &text, window, cx);
            }
            Act::Notice(text) => RightPaneEvent::Notice(text),
            Act::Source { body, wide } => {
                self.source_body = Some(body);
                self.source_wide = wide;
                self.source.open(window, cx);
                return cx.notify();
            }
            Act::SearchDay(day) => RightPaneEvent::SearchDay {
                channel: self.menu_place(post, cx).channel,
                day,
            },
            Act::Search(query) => RightPaneEvent::Search(query.into()),
            Act::Select => return self.start_picking(id, window, cx),
            Act::SelectToNewest => return self.start_picking_to_newest(id, window, cx),
            Act::ReadToHere => return self.read_up_to(&id, cx),
            Act::History => RightPaneEvent::OpenEditHistory(id),
            Act::OpenIssue(text) => RightPaneEvent::OpenIssue { post: id, text },
            Act::Move => RightPaneEvent::MoveThread(post.thread_root()),
            Act::MoveMine => RightPaneEvent::MoveMine(id),
            Act::Flag(target) => RightPaneEvent::Flag(target),
            Act::App(ask) => RightPaneEvent::App(ask),
            Act::Tick => return tick_tasks::start(self, post, window, cx),
            // The channel's.
            Act::Spotlight(..) | Act::MoveIntoThread(_) => return,
            Act::Thread(act) => match act {
                ThreadAct::ContinueInChannel(quote) => RightPaneEvent::ContinueInChannel {
                    channel: self.menu_place(post, cx).channel,
                    quote,
                },
                ThreadAct::Only(person, name) => {
                    return self.set_thread_only(Some((person, name)), cx);
                }
                ThreadAct::Copy { markdown } => return self.copy_thread(markdown, cx),
                #[cfg(not(target_family = "wasm"))]
                ThreadAct::SaveFile => return self.save_thread(cx),
                ThreadAct::Links => return self.open_links(window, cx),
                ThreadAct::MentionEveryone => return self.mention_everyone(cx),
                ThreadAct::MentionList => return self.save_thread_people(cx),
                ThreadAct::Emails => return self.copy_thread_emails(cx),
            },
        })
    }

    fn show_menu(
        &mut self,
        post: &Post,
        (selected, _): (String, bool),
        items: Vec<MenuItem>,
        at: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu_selection = selected;
        self.open_menu(post.id.clone(), items, at, window, cx);
    }
}

impl tick_tasks::TickHost for RightPaneView {
    fn ticks(&mut self) -> &mut tick_tasks::Ticks {
        &mut self.ticks
    }

    fn save_ticked(&mut self, post: SharedString, body: SharedString, cx: &mut Context<Self>) {
        if self.refused_offline("edit", cx) {
            return;
        }
        if body.chars().count() > crate::channel::DEFAULT_MAX_POST_SIZE {
            cx.emit(RightPaneEvent::Notice(t!("chan-tick-tasks-too-long")));
            return;
        }
        self.mutate_reply(
            &post,
            |post| {
                post.body = body.clone();
                post.edited = true;
            },
            cx,
        );
        cx.emit(RightPaneEvent::SaveEdit {
            post,
            text: body,
            file_ids: None,
            uploads: Vec::new(),
        });
    }
}

impl RightPaneView {
    /// Whether a post can be quoted into the reply box: a thread whose
    /// reply box is open.
    fn may_quote(&self) -> bool {
        matches!(&self.content, Some(RightPaneContent::Thread(thread)) if thread.closed.is_none())
    }

    /// "Reply privately" (#1502): the post, or the part selected, goes
    /// to its author's direct message as a quote.
    fn reply_privately(&mut self, id: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let Some(post) = self.thread_post(id) else {
            return;
        };
        let (user_id, body) = (post.author_id.clone(), post.body.clone());
        let mut selected = crate::channel::selected_text(window, cx);
        if selected.trim().is_empty() {
            selected = std::mem::take(&mut self.menu_selection);
        }
        cx.emit(RightPaneEvent::ReplyPrivately {
            user_id,
            post: id.clone(),
            quote: crate::channel::quote_source(&body, &selected),
        });
    }

    /// Quote: the post's Markdown, quoted, at the end of the reply box.
    /// Asks the window to mention who wrote in the open thread.
    fn mention_everyone(&mut self, cx: &mut Context<Self>) {
        let Some(RightPaneContent::Thread(thread)) = self.content.as_ref() else {
            return;
        };
        cx.emit(RightPaneEvent::MentionPeople {
            ids: thread_people(thread),
            partial: thread.older,
        });
    }

    /// Offers who wrote in the open thread as a mention list (#1751).
    fn save_thread_people(&mut self, cx: &mut Context<Self>) {
        let Some(RightPaneContent::Thread(thread)) = self.content.as_ref() else {
            return;
        };
        cx.emit(RightPaneEvent::SaveMentionList {
            name: "thread".to_string(), // i18n-ignore
            ids: thread_people(thread),
            partial: thread.older,
        });
    }

    /// Asks the window to copy the e-mail addresses of who wrote in the
    /// open thread (#1719).
    fn copy_thread_emails(&mut self, cx: &mut Context<Self>) {
        let Some(RightPaneContent::Thread(thread)) = self.content.as_ref() else {
            return;
        };
        cx.emit(RightPaneEvent::CopyThreadEmails {
            ids: thread_people(thread),
            partial: thread.older,
        });
    }

    /// Adds `text` to the end of the reply draft and focuses it.
    pub fn append_to_reply(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |composer, cx| {
            let existing = composer.value(cx).to_string();
            let end = existing.len();
            let lead = if existing.is_empty() || existing.ends_with(char::is_whitespace) {
                ""
            } else {
                " "
            };
            composer.set_selection(end..end, cx);
            composer.insert(format!("{lead}{text} "), window, cx);
            composer.focus(window, cx);
        });
    }

    fn quote(&mut self, id: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let Some(body) = self.thread_post(id).map(|post| post.body.clone()) else {
            return;
        };
        let mut selected = crate::channel::selected_text(window, cx);
        if selected.trim().is_empty() {
            selected = std::mem::take(&mut self.menu_selection);
        }
        let body = crate::channel::quote_source(&body, &selected);
        self.composer.update(cx, |composer, cx| {
            let existing = composer.value(cx).to_string();
            let end = existing.len();
            composer.set_selection(end..end, cx);
            composer.insert(crate::channel::quoted(&existing, &body), window, cx);
            composer.focus(window, cx);
        });
    }

    pub fn new(me: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // A copy of a whole message looks its post up here.
        crate::channel::register_copy_host(cx);
        let between = cx.new(crate::search_between::SearchBetween::new);
        cx.subscribe(
            &between,
            |this: &mut Self, _, event: &crate::search_between::SearchBetweenEvent, cx| {
                let terms = crate::search_between::between_terms(event.from, event.to);
                let query = with_date(&this.between_query, &terms);
                cx.emit(RightPaneEvent::Search(query.into()));
            },
        )
        .detach();
        // Hiding someone, or showing one of their posts, changes rows'
        // heights (#1490).
        cx.observe_global::<crate::hidden_users::HiddenUsers>(|this, cx| {
            this.list.update(cx, |list, cx| list.remeasure(cx));
            this.notify_thread(cx);
        })
        .detach();
        // Undo after a just-edited message's Edited marker comes and goes.
        cx.observe_global::<crate::edit_undo::EditUndo>(|this, cx| {
            this.list.update(cx, |list, cx| list.remeasure(cx));
            this.notify_thread(cx);
        })
        .detach();
        // A channel's note shows in its info (#1526).
        cx.observe_global::<crate::user_notes::UserNotes>(|_, cx| cx.notify())
            .detach();
        cx.observe_global::<crate::saved_done::SavedDone>(|_, cx| cx.notify())
            .detach();
        cx.observe_global::<crate::thread_snooze::ThreadSnooze>(|_, cx| cx.notify())
            .detach();
        cx.subscribe(
            &SettingsStore::global(cx),
            |this, store, _: &SettingsChanged, cx| {
                let send_on = store.read(cx).get().send_on;
                crate::channel::follow_send_key(&this.composer, send_on, cx);
                this.list.update(cx, |list, cx| list.remeasure(cx));
                this.notify_thread(cx);
            },
        )
        .detach();
        let send_on = SettingsStore::global(cx).read(cx).get().send_on;
        let list = cx.new(|cx| thread_list(0, cx));
        let keys = cx.weak_entity();
        let paste = cx.weak_entity();
        let composer = cx.new(|cx| {
            let mut state = ComposerState::new(6, window, cx);
            state.set_placeholder(t!("pane-reply-placeholder"), window, cx);
            state.set_triggers(['@', '~', ':', '/'], cx);
            // Avatars and emoji beside the suggestions, as in the channel's.
            state.set_suggestion_leading(crate::channel::suggestion_leading(Self::suggested_id(
                keys.clone(),
            )));
            state.set_submit_on_enter(send_on.submits_on_enter(""));
            let input = state.input().clone();
            // Ctrl+Enter (Cmd+Enter on macOS) always sends; see ChannelView.
            state.set_on_key(move |keystroke, window, cx| {
                if let Some(composer) = keys.upgrade().map(|view| view.read(cx).composer.clone())
                    && (crate::channel::format_bar::indent_key(
                        &composer, &input, keystroke, window, cx,
                    ) || crate::channel::format_bar::wrap_typed_mark(
                        &composer, &input, keystroke, window, cx,
                    ) || crate::channel::apply_format(&composer, keystroke, window, cx))
                {
                    return true;
                }
                // Ctrl+Shift+Tab is Previous server.
                if keystroke.key == "tab"
                    && keystroke.modifiers.shift
                    && !keystroke.modifiers.control
                {
                    // Shift+Tab leaves the composer for keyboard selection of
                    // the thread's rows, as in the channel (PLAN §4.2).
                    return keys
                        .update(cx, |this, cx| {
                            this.select_newest(window, cx);
                            true
                        })
                        .unwrap_or(false);
                }
                if let Some(older) = crate::composer_history::direction(keystroke) {
                    // The key arrives from inside the composer's own update,
                    // so the composer changes once it has let go.
                    return keys
                        .update(cx, |this, cx| {
                            if !this.sent.claims(this.draft_len == 0) {
                                return false;
                            }
                            let view = cx.weak_entity();
                            window.defer(cx, move |window, cx| {
                                view.update(cx, |this, cx| this.browse_history(older, window, cx))
                                    .ok();
                            });
                            true
                        })
                        .unwrap_or(false);
                }
                // Cmd/Ctrl+Z in an empty reply box takes back the edit just
                // saved while its Undo shows in the thread; see ChannelView.
                if crate::edit_undo::is_key(keystroke) {
                    return keys
                        .update(cx, |this, cx| {
                            let Some(post) = crate::edit_undo::offered_post(cx).filter(|post| {
                                this.draft_len == 0 && this.thread_post(post).is_some()
                            }) else {
                                return false;
                            };
                            window.defer(cx, move |_, cx| crate::edit_undo::undo(&post, cx));
                            true
                        })
                        .unwrap_or(false);
                }
                // Up in an empty reply box edits the user's latest reply in
                // the thread, as Up in the channel's composer does
                // (`actions::EditLastMessage`); the editor would take it.
                let mods = &keystroke.modifiers;
                if keystroke.key == "up"
                    && !(mods.shift || mods.alt || mods.control || mods.platform)
                {
                    return keys
                        .update(cx, |this, cx| {
                            if this.draft_len > 0 {
                                return false;
                            }
                            if let Some(id) = this.last_own_reply() {
                                this.start_edit(id, window, cx);
                            }
                            true
                        })
                        .unwrap_or(false);
                }
                if keystroke.key != "enter"
                    || !(keystroke.modifiers.control || keystroke.modifiers.platform)
                {
                    return false;
                }
                // Inside the composer's own update, as above.
                keys.update(cx, |_, cx| {
                    let view = cx.weak_entity();
                    window.defer(cx, move |window, cx| {
                        view.update(cx, |this, cx| {
                            let text = this.composer.read(cx).value(cx);
                            this.reply(text, window, cx);
                        })
                        .ok();
                    });
                    true
                })
                .unwrap_or(false)
            });
            // Images and files on the clipboard go to the tray, and a web
            // address over selected text links it, as in the channel
            // composer.
            state.set_on_paste(move |item, window, cx| {
                if let Some(composer) = paste.upgrade().map(|view| view.read(cx).composer.clone())
                    && (crate::channel::format_bar::paste_link_over_selection(
                        &composer, item, window, cx,
                    ) || crate::channel::format_bar::paste_table(&composer, item, window, cx)
                        || crate::channel::format_bar::paste_code(&composer, item, window, cx)
                        || crate::channel::format_bar::paste_clean_link(
                            &composer, item, window, cx,
                        ))
                {
                    return true;
                }
                let sources: Vec<UploadSource> = item
                    .entries()
                    .iter()
                    .flat_map(|entry| match entry {
                        ClipboardEntry::Image(image) => {
                            vec![UploadSource::Image(std::sync::Arc::new(image.clone()))]
                        }
                        ClipboardEntry::ExternalPaths(paths) => paths
                            .paths()
                            .iter()
                            .cloned()
                            .map(UploadSource::Path)
                            .collect(),
                        ClipboardEntry::String(_) => vec![],
                    })
                    .collect();
                if sources.is_empty() {
                    return false;
                }
                paste
                    .update(cx, |this, cx| this.add_sources(sources, cx))
                    .is_ok()
            });
            state
        });
        crate::updater::watch_composer(&composer, cx);
        #[cfg(not(target_family = "wasm"))]
        crate::spelling::check(&composer, cx);
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("pane-search-placeholder")));
        let member_filter =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("pane-search-members")));
        let list_filter =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("pane-filter-placeholder")));
        let (schedule_dialog, scheduling) = schedule::schedule_dialog(window, cx);
        let (remind_dialog, reminding) = schedule::remind_dialog(window, cx);
        let composer_input = composer.read(cx).input().clone();
        let picker = cx.new(|cx| EmojiPickerState::new(crate::emoji::categories(), window, cx));
        let gifs = cx.new(|cx| crate::gifs::ComposerGifs::new(window, cx));
        let file_kind = cx.new(|cx| {
            let mut state = crate::ui::select::SelectState::new(
                FileKind::ALL
                    .map(|kind| crate::ui::select::SelectItem::new(kind.id(), kind.label())),
                window,
                cx,
            );
            state.set_value(Some(FileKind::All.id().into()), window, cx);
            state
        });
        let mention_date = cx.new(|cx| {
            let mut state = crate::ui::select::SelectState::new(
                MentionDate::ALL
                    .map(|date| crate::ui::select::SelectItem::new(date.id(), date.label())),
                window,
                cx,
            );
            state.set_value(Some(MentionDate::Any.id().into()), window, cx);
            state
        });
        let mention_type = cx.new(|cx| {
            let mut state = crate::ui::select::SelectState::new(
                MentionType::ALL
                    .map(|kind| crate::ui::select::SelectItem::new(kind.id(), kind.label())),
                window,
                cx,
            );
            state.set_value(Some(MentionType::All.id().into()), window, cx);
            state
        });
        let links_dialog = cx.new(|cx| crate::channel::links_dialog::LinksDialog::new(window, cx));
        let menu = cx.new(|cx| MenuState::new([], cx).compact().consume_dismissing_press());
        let link_status = cx.new(|cx| crate::link_status::LinkStatus::new(window, cx));
        let subscriptions = vec![
            // A post keeps the selection its menu gave it only while the
            // menu shows.
            cx.observe(&menu, |this, menu, cx| {
                if !menu.read(cx).is_open()
                    && let Some(before) = this.selection_before_menu.take()
                {
                    this.selection = before;
                    this.notify_thread(cx);
                }
            }),
            cx.subscribe(
                &links_dialog,
                |this: &mut Self, _, event: &crate::channel::links_dialog::LinksEvent, cx| {
                    use crate::channel::links_dialog::LinksEvent;
                    match event {
                        LinksEvent::Open(url) => cx.emit(RightPaneEvent::OpenLink(url.clone())),
                        LinksEvent::Jump(post) => {
                            if let Some(RightPaneContent::Thread(thread)) = &this.content {
                                let root = thread.root.id.clone();
                                this.jump_to(root, post.clone(), cx);
                            }
                        }
                    }
                },
            ),
            cx.subscribe(&list_filter, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.subscribe(&member_filter, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    if let Some(RightPaneContent::ChannelInfo(channel)) = &this.content {
                        this.member_filter_channel = channel.id.clone();
                    }
                    cx.notify();
                }
            }),
            cx.subscribe(
                &file_kind,
                |_, _, _: &crate::ui::select::SelectEvent, cx| cx.notify(),
            ),
            cx.subscribe(
                &mention_date,
                |_, _, _: &crate::ui::select::SelectEvent, cx| cx.notify(),
            ),
            cx.subscribe(
                &mention_type,
                |_, _, _: &crate::ui::select::SelectEvent, cx| cx.notify(),
            ),
            cx.subscribe_in(
                &picker,
                window,
                |this, _, event: &EmojiPickerEvent, window, cx| match event {
                    EmojiPickerEvent::Pick(name) => this.pick_emoji(name.clone(), window, cx),
                    EmojiPickerEvent::Cancel => this.close_picker(window, cx),
                    EmojiPickerEvent::SkinTone(tone) => crate::emoji::save_skin_tone(*tone, cx),
                },
            ),
            cx.subscribe_in(
                &gifs,
                window,
                |this, _, event: &crate::gifs::ComposerGifsEvent, window, cx| match event {
                    crate::gifs::ComposerGifsEvent::Pick(markdown) => {
                        this.composer.update(cx, |composer, cx| {
                            composer.insert(format!("{markdown} "), window, cx);
                        });
                        this.close_picker(window, cx);
                    }
                    crate::gifs::ComposerGifsEvent::Cancel => this.close_picker(window, cx),
                },
            ),
            // Typed or set (a draft, a send, a cleared command): the slash
            // command line's suggestions follow the text.
            cx.observe(&composer_input, |this, input, cx| {
                let text = input.read(cx).value().to_string();
                this.slash_line(&text, cx);
            }),
            scheduling,
            reminding,
            cx.subscribe_in(
                &composer,
                window,
                |this, composer, event: &ComposerEvent, window, cx| match event {
                    ComposerEvent::Change => {
                        let send_on = SettingsStore::global(cx).read(cx).get().send_on;
                        crate::channel::follow_send_key(composer, send_on, cx);
                        let text = composer.read(cx).value(cx);
                        this.draft_len = text.chars().count();
                        this.sent.edited(&text);
                        this.draft_changed(&text, cx);
                        this.slash.edited(&text);
                        // A restored draft is not the user typing.
                        if !this.draft.is_saved(&text) {
                            this.schedule_draft_save(cx);
                        }
                        cx.notify();
                    }
                    ComposerEvent::Submit(text) => this.reply(text.clone(), window, cx),
                    ComposerEvent::Autocomplete {
                        trigger: '/',
                        query,
                    } => this.slash_typing(query, cx),
                    ComposerEvent::AutocompleteClosed => this.slash.closed(),
                    ComposerEvent::Autocomplete { trigger, query } => {
                        this.slash.closed();
                        if let Some(term) = this.people.ask(*trigger, query) {
                            cx.emit(RightPaneEvent::SuggestPeople(term.into()));
                        }
                        let suggestions = this.reply_suggestions(*trigger, query, cx);
                        composer
                            .update(cx, |composer, cx| composer.set_suggestions(suggestions, cx));
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &search,
                window,
                |this, input, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { .. } => {
                        if let Some(pick) =
                            this.suggestion_at.and_then(|at| this.suggestions.get(at))
                        {
                            let insert = pick.insert.clone();
                            this.accept_suggestion(insert, window, cx);
                            return;
                        }
                        this.suggestions.clear();
                        this.submit_search(cx);
                    }
                    InputEvent::Change => {
                        let query = input.read(cx).value().to_string();
                        let term =
                            typed_author(&query).and_then(|typed| this.authors.ask('@', typed));
                        if let Some(term) = term {
                            cx.emit(RightPaneEvent::SuggestAuthors(term.into()));
                        }
                        this.suggestions = suggestions(&query, &this.hints);
                        this.suggestion_at = None;
                        cx.notify();
                    }
                    _ => {}
                },
            ),
        ];
        let file_rename = cx.new(|cx| crate::file_rename::FileRename::new(window, cx));
        let reply_editor = cx.new(|cx| crate::saved_replies::ReplyEditor::new(window, cx));
        cx.subscribe(
            &file_rename,
            |this, _, renamed: &crate::file_rename::FileRenamed, cx| {
                this.rename_upload(renamed, cx)
            },
        )
        .detach();
        cx.subscribe(
            &file_rename,
            |this, _, moved: &crate::file_rename::FileMoved, cx| this.move_upload(moved, cx),
        )
        .detach();
        Self {
            chrome: Default::default(),
            menu_selection: String::new(),
            burn_ticker: Default::default(),
            info_clock: None,
            expanded: false,
            composer_cap: px(320.),
            content: None,
            list,
            heading_menu: crate::channel::format_bar::heading_menu(&composer, cx),
            composer,
            focus: cx.focus_handle(),
            thread_focus: cx.focus_handle(),
            selection: None,
            selection_before_menu: None,
            selected_at: Default::default(),
            link_status,
            link_scroll_top: Default::default(),
            picking: None,
            links_dialog,
            loading_older: false,
            menu,
            me: me.into(),
            me_username: SharedString::default(),
            profiles: Vec::new(),
            profile_cards: 0,
            people: crate::channel::PeopleAsk::default(),
            authors: crate::channel::PeopleAsk::default(),
            directory: std::sync::Arc::default(),
            typing: Vec::new(),
            draft_len: 0,
            remind_next: None,
            remind_send: None,
            to_channel_next: false,
            to_channel_send: false,
            previewing: false,
            draft: Default::default(),
            _draft_task: None,
            window: window.window_handle(),
            link: Default::default(),
            tray: UploadTray::new(UPLOAD_PREFIX),
            _link_task: None,
            pending_seq: 0,
            send_grace: Default::default(),
            search,
            member_filter,
            member_filter_channel: SharedString::default(),
            list_filter,
            clear_list_filter: false,
            list_filter_for: None,
            saved_done_tab: false,
            mentions_done_tab: false,
            mentions_later_tab: false,
            mention_wake: None,
            listed_text: std::collections::HashMap::new(),
            history_changes: std::collections::HashMap::new(),
            managing_members: None,
            members_copied: None,
            back: None,
            thread_files: None,
            loading: false,
            focus_reply: false,
            reply_with: None,
            saved_in: None,
            thread_only: None,
            hints: SearchHints::default(),
            search_files_tab: false,
            search_channel: None,
            search_with: SearchWith::remembered(cx),
            filters_open: false,
            file_kind,
            file_author: None,
            mention_date,
            mention_type,
            mention_no_bots: SearchWith::remembered(cx).no_bots,
            unreads_mentions: false,
            suggestions: Vec::new(),
            suggestion_at: None,
            lightbox: Self::new_lightbox(cx),
            _tray_preview: None,
            lightbox_handle: DialogHandle::new(false),
            lightbox_items: Vec::new(),
            original_asked: None,
            leave: DialogHandle::new(false),
            link_check: Default::default(),
            between,
            between_query: SharedString::default(),
            naming: None,
            source: DialogHandle::new(false),
            ticks: tick_tasks::Ticks::default(),
            source_body: None,
            source_wide: false,
            away: crate::preview::connection() != crate::main_window::ConnectionState::Online,
            offline: crate::preview::connection() == crate::main_window::ConnectionState::Offline,
            editing: None,
            discard: DialogHandle::new(false),
            discarding: None,
            no_attachment: DialogHandle::new(false),
            duplicate: DialogHandle::new(false),
            secret_check: DialogHandle::new(false),
            send_guard: DialogHandle::new(false),
            quiet_thread: DialogHandle::new(false),
            quiet_days: 0,
            reset_mine: DialogHandle::new(false),
            resetting: Vec::new(),
            held_reply: None,
            file_rename,
            reply_editor,
            find: None,
            permalink: None,
            popped_out: false,
            action_menus: Default::default(),
            dialogs: None,
            thread_transcript: None,
            thread_gen: 0,
            menus_gen: u64::MAX,
            profiles_gen: 0,
            clock_cache: std::cell::RefCell::new(None),
            listing_state: std::cell::RefCell::new((
                ("", None),
                gpui_kit::ListState::new(0, gpui_kit::ListAlignment::Top, px(500.)),
            )),
            files_state: std::cell::RefCell::new((
                (false, None, None),
                gpui_kit::ListState::new(0, gpui_kit::ListAlignment::Top, px(500.)),
            )),
            info_state: std::cell::RefCell::new((
                (SharedString::default(), None, false),
                gpui_kit::ListState::new(0, gpui_kit::ListAlignment::Top, px(600.)),
            )),
            slash: Default::default(),
            schedule_dialog,
            remind_dialog,
            date_dialog: cx.new(crate::channel::jump_date::JumpDateDialog::new),
            remind_post: None,
            sent: Default::default(),
            picker,
            gifs,
            picker_open: false,
            picker_at: None,
            picker_edits: false,
            picker_closed_by: None,
            picker_target: None,
            _permalink_task: None,
            pending_jump: None,
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn notify_thread(&mut self, cx: &mut Context<Self>) {
        self.thread_gen = self.thread_gen.wrapping_add(1);
        cx.notify();
    }

    fn mutate_info(&mut self, change: impl FnOnce(&mut ChannelModel), cx: &mut Context<Self>) {
        if let Some(RightPaneContent::ChannelInfo(channel)) = self.content.as_mut() {
            change(channel);
            self.profiles_gen = self.profiles_gen.wrapping_add(1);
            cx.notify();
        }
    }

    /// Opens the lightbox over `post`'s images at image `index`: its image
    /// files first, then the images its message links to, as the channel
    /// does.
    fn open_lightbox(
        &mut self,
        post: &Post,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut caption = Self::caption(post, cx);
        // A thread's images say where they were shared, as the channel's
        // do; a direct or group message's name is only the people in it.
        if let Some(RightPaneContent::Thread(thread)) = self.content.as_ref()
            && !thread.direct
        {
            caption = format!(
                "{caption} · {}",
                t!(
                    "lightbox-shared-in",
                    channel = thread.channel_name.to_string()
                )
            )
            .into();
        }
        let mut items = Vec::new();
        let mut images = Self::file_images(&post.files, &caption, &mut items);
        for embed in &post.embeds {
            if let crate::embeds::Embed::Image(image) = embed
                && let Some(loaded) = &image.loaded
                && !crate::embeds::preview_muted(embed, cx)
            {
                items.push(LightboxItem::Link(image.url.clone()));
                images.push(
                    LightboxImage::new(
                        crate::decoded_images::source(loaded, crate::decoded_images::Fit::Full),
                        crate::embeds::image_name(&image.url),
                    )
                    .dimensions(image.width, image.height)
                    .caption(caption.clone()),
                );
            }
        }
        self.show_images(items, images, index, window, cx);
    }

    /// Opens the lightbox at the image `url` that `post` links to; one
    /// still loading opens in the browser.
    fn open_linked_image(
        &mut self,
        post: &Post,
        url: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let files = post
            .files
            .iter()
            .filter(|file| file.image().is_some())
            .count();
        let index = post
            .embeds
            .iter()
            .filter_map(|embed| match embed {
                crate::embeds::Embed::Image(image)
                    if image.loaded.is_some() && !crate::embeds::preview_muted(embed, cx) =>
                {
                    Some(&image.url)
                }
                _ => None,
            })
            .position(|linked| *linked == url);
        match index {
            Some(index) => self.open_lightbox(post, files + index, window, cx),
            None => cx.open_url(&url),
        }
    }

    fn caption(post: &Post, cx: &App) -> SharedString {
        format!(
            "{} · {}",
            post.author,
            ClockFormat::current(cx).format(post.time)
        )
        .into()
    }

    /// `files`' images for the lightbox, each under `caption`, noting each
    /// in `items`.
    fn file_images(
        files: &[crate::attachments::PostFile],
        caption: &SharedString,
        items: &mut Vec<LightboxItem>,
    ) -> Vec<LightboxImage> {
        files
            .iter()
            .filter_map(|file| {
                let image = file.image()?;
                items.push(LightboxItem::File(file.id.clone()));
                Some(
                    LightboxImage::new(image, file.name.clone())
                        .dimensions(file.width, file.height)
                        .caption(caption.clone()),
                )
            })
            .collect()
    }

    /// Opens `files`' images in the lightbox at the `index`th, each under
    /// `caption`.
    fn open_images(
        &mut self,
        files: &[crate::attachments::PostFile],
        caption: SharedString,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut items = Vec::new();
        let images = Self::file_images(files, &caption, &mut items);
        self.show_images(items, images, index, window, cx);
    }

    fn show_images(
        &mut self,
        items: Vec<LightboxItem>,
        images: Vec<LightboxImage>,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if images.is_empty() {
            return;
        }
        let files: Vec<SharedString> = items
            .iter()
            .filter_map(|item| match item {
                LightboxItem::File(id) => Some(id.clone()),
                LightboxItem::Link(_) | LightboxItem::Upload(_) => None,
            })
            .collect();
        self._tray_preview = None;
        self.original_asked = None;
        self.lightbox_items = items;
        self.lightbox
            .update(cx, |lightbox, cx| lightbox.set_images(images, index, cx));
        self.lightbox_handle.open(window, cx);
        if !files.is_empty() {
            cx.emit(RightPaneEvent::ViewImages(files));
        }
        cx.notify();
    }

    /// Sync fetched a file's full-size image; the lightbox swaps it in for
    /// the thumbnail when it shows that file.
    pub fn set_full_image(
        &mut self,
        file_id: &SharedString,
        image: std::sync::Arc<gpui_kit::Image>,
        cx: &mut Context<Self>,
    ) {
        let Some(position) = self
            .lightbox_items
            .iter()
            .position(|item| *item == LightboxItem::File(file_id.clone()))
        else {
            return;
        };
        self.lightbox.update(cx, |lightbox, cx| {
            let mut images = lightbox.images().to_vec();
            if let Some(entry) = images.get_mut(position) {
                entry.source =
                    crate::decoded_images::source(&image, crate::decoded_images::Fit::Full);
                // In place, so a zoom made meanwhile stays.
                lightbox.replace_images(images, cx);
            }
        });
    }

    fn lightbox(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.lightbox_handle.is_open() {
            return lightbox(
                "right-pane.lightbox",
                &self.lightbox_handle,
                &self.lightbox,
                Vec::new(),
                window,
                cx,
            );
        }
        let theme = UiTheme::read(cx).clone();
        let index = self.lightbox.read(cx).index();
        if crate::attachments::sharpen_lightbox(&self.lightbox, window, cx)
            && let Some(LightboxItem::File(id)) = self.lightbox_items.get(index)
            && self.original_asked.as_ref() != Some(id)
        {
            self.original_asked = Some(id.clone());
            cx.emit(RightPaneEvent::ViewOriginal(id.clone()));
        }
        if let Some(LightboxItem::Upload(id)) = self.lightbox_items.get(index).cloned() {
            let rename = self.tray.renamable(&id).then(|| {
                Button::new("right-pane.lightbox.rename")
                    .size(ButtonSize::Icon)
                    .variant(ButtonVariant::Ghost)
                    .aria_label(t!("file-rename-title"))
                    .child(
                        lucide(LucideIcon::Pencil)
                            .size(theme.space(4.5))
                            .text_color(gpui_kit::white()),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.lightbox_handle.close(window, cx);
                        this.ask_new_name(&id, window, cx);
                    }))
                    .into_any_element()
            });
            return lightbox(
                "right-pane.lightbox",
                &self.lightbox_handle,
                &self.lightbox,
                rename,
                window,
                cx,
            );
        }
        let open = Button::new("right-pane.lightbox.open")
            .size(ButtonSize::Icon)
            .variant(ButtonVariant::Ghost)
            .aria_label(t!("pane-download"))
            .child(
                lucide(LucideIcon::Download)
                    .size(theme.space(4.5))
                    .text_color(gpui_kit::white()),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                let index = this.lightbox.read(cx).index();
                match this.lightbox_items.get(index) {
                    Some(LightboxItem::File(id)) => cx.emit(RightPaneEvent::OpenFile(id.clone())),
                    Some(LightboxItem::Link(url)) => cx.open_url(url),
                    Some(LightboxItem::Upload(_)) | None => {}
                }
            }))
            .into_any_element();
        let file = match self.lightbox_items.get(index) {
            Some(LightboxItem::File(id)) => Some(id.clone()),
            _ => None,
        };
        let public_link = file
            .filter(|_| crate::priority::Features::read(cx).public_links)
            .map(|id| {
                Button::new("right-pane.lightbox.public-link")
                    .size(ButtonSize::Icon)
                    .variant(ButtonVariant::Ghost)
                    .aria_label(t!("chan-copy-public-link"))
                    .child(
                        lucide(LucideIcon::Link)
                            .size(theme.space(4.5))
                            .text_color(gpui_kit::white()),
                    )
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(RightPaneEvent::CopyPublicLink(id.clone()));
                    }))
                    .into_any_element()
            });
        lightbox(
            "right-pane.lightbox",
            &self.lightbox_handle,
            &self.lightbox,
            public_link.into_iter().chain([open]),
            window,
            cx,
        )
    }

    /// "Message scheduled for …" above the reply composer.
    fn scheduled_hint(&self, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        let RightPaneContent::Thread(thread) = self.content.as_ref()? else {
            return None;
        };
        let view = cx.entity().downgrade();
        crate::scheduled::composer_hint(
            "right-pane.scheduled.all",
            &thread.channel_id,
            &thread.root.id,
            move |_, cx| {
                view.update(cx, |_, cx| cx.emit(RightPaneEvent::OpenScheduled))
                    .ok();
            },
            cx,
        )
    }

    /// "Mark as read up to here" on a reply (#1865): the thread turns
    /// unread from the next reply on, or read when this is the last.
    fn read_up_to(&mut self, post: &str, cx: &mut Context<Self>) {
        let Some(RightPaneContent::Thread(thread)) = self.content.as_ref() else {
            return;
        };
        match next_reply(thread, post) {
            Some(next) => cx.emit(RightPaneEvent::MarkUnread(next)),
            None => cx.emit(RightPaneEvent::ReadThread(thread.root.id.clone())),
        }
    }

    /// Times the user's replies that still look sent ([`SendGrace`]).
    ///
    /// [`SendGrace`]: crate::post_row::SendGrace
    fn watch_sends(&mut self, cx: &mut Context<Self>) {
        let replies = match &self.content {
            Some(RightPaneContent::Thread(thread)) => &thread.replies[..],
            _ => &[],
        };
        // Unsent replies sit at the bottom.
        let recent = &replies[replies.len().saturating_sub(50)..];
        self.send_grace
            .watch(recent, cx, |this| &mut this.send_grace, Self::send_is_slow);
    }

    /// A reply ran out of its grace: the thread, drawn on its own, shows
    /// it pending.
    fn send_is_slow(&mut self, cx: &mut Context<Self>) {
        self.watch_sends(cx);
        self.notify_thread(cx);
    }

    fn thread_mut(&mut self) -> Option<&mut ThreadModel> {
        match self.content.as_mut()? {
            RightPaneContent::Thread(thread) => Some(std::rc::Rc::make_mut(thread)),
            _ => None,
        }
    }

    /// Appends the text and the tray's files as a pending reply by the
    /// current user, clears the composer and tells sync. Blank text with no
    /// files stays in the composer; Enter while files upload waits for them.
    /// Ctrl+Up or Ctrl+Down in the reply box, as in the channel (#1023).
    /// As [`crate::channel::ChannelView`]'s.
    fn sent_message_key(&mut self, older: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.sent.claims(self.draft_len == 0) {
            self.browse_history(older, window, cx);
        } else {
            cx.propagate();
        }
    }

    fn browse_history(&mut self, older: bool, window: &mut Window, cx: &mut Context<Self>) {
        let draft = self.composer.read(cx).value(cx);
        if let Some(text) = self.sent.step(&draft, older, cx) {
            self.composer
                .update(cx, |composer, cx| composer.set_value(text, window, cx));
        }
    }

    fn reply(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.remind_send = self.remind_next.take();
        self.to_channel_send = std::mem::take(&mut self.to_channel_next);
        crate::composer_history::record(&text, cx);
        self.sent.reset();
        if self.run_slash(&text, window, cx) {
            return;
        }
        // `+:name:` reacts to the thread's latest message, as in Mattermost.
        if let Some((add, emoji)) = crate::channel::reaction_shortcut(&text, cx)
            && let Some(RightPaneContent::Thread(thread)) = &self.content
            && let Some(post) = crate::channel::latest_reactable(
                std::iter::once(&thread.root).chain(thread.replies.iter()),
            )
        {
            let id = post.id.clone();
            if add != crate::channel::has_my_reaction(post, &emoji) {
                self.toggle_reaction(id, emoji, cx);
            }
            self._draft_task = None;
            if let Some(cleared) = self.draft.sent(cx) {
                cx.emit(RightPaneEvent::SaveDraft(cleared));
            }
            self.composer
                .update(cx, |composer, cx| composer.set_value("", window, cx));
            self.draft_len = 0;
            return;
        }
        // `s/old/new/` fixes the user's last message in the thread (#1501).
        if self.tray.is_empty()
            && let Some(RightPaneContent::Thread(thread)) = &self.content
            && let Some((id, body)) = crate::channel::substitution_edit(
                std::iter::once(&thread.root).chain(thread.replies.iter()),
                &text,
                crate::channel::DEFAULT_MAX_POST_SIZE,
                cx,
            )
        {
            if self.refused_offline("edit", cx) {
                return;
            }
            self.mutate_reply(
                &id,
                |post| {
                    post.body = body.clone();
                    post.edited = true;
                },
                cx,
            );
            cx.emit(RightPaneEvent::SaveEdit {
                post: id,
                text: body,
                file_ids: None,
                uploads: Vec::new(),
            });
            self._draft_task = None;
            if let Some(cleared) = self.draft.sent(cx) {
                cx.emit(RightPaneEvent::SaveDraft(cleared));
            }
            self.composer
                .update(cx, |composer, cx| composer.set_value("", window, cx));
            self.draft_len = 0;
            return;
        }
        if self.guarded_channel(cx).is_some() {
            self.held_reply = Some(text);
            self.send_guard.open(window, cx);
            return;
        }
        self.reply_past_guard(text, window, cx);
    }

    /// The thread's channel's own name, when the user asked to confirm
    /// each message there (#1669).
    fn guarded_channel(&self, cx: &App) -> Option<SharedString> {
        let Some(RightPaneContent::Thread(thread)) = &self.content else {
            return None;
        };
        SettingsStore::global(cx)
            .read(cx)
            .get()
            .guards(&thread.channel_id)
            .then(|| thread.channel_name.clone())
    }

    /// Sends a reply past "Send to this channel?": the secret check, then
    /// the rest.
    fn reply_past_guard(
        &mut self,
        text: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if SettingsStore::global(cx).read(cx).get().secret_check
            && crate::channel::mentions_secret(&text)
        {
            self.held_reply = Some(text);
            self.secret_check.open(window, cx);
            return;
        }
        self.reply_past_secret(text, window, cx);
    }

    /// Sends a reply past the secret check (#1504).
    fn reply_past_secret(
        &mut self,
        text: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tray.is_empty()
            && SettingsStore::global(cx).read(cx).get().attachment_check
            && crate::channel::mentions_attachment(&text)
        {
            self.held_reply = Some(text);
            self.no_attachment.open(window, cx);
            return;
        }
        self.reply_checked(text, window, cx);
    }

    /// Sends a reply past the attachment check: the quiet thread check
    /// (#1810), then the rest.
    fn reply_checked(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let quiet = match &self.content {
            Some(RightPaneContent::Thread(thread)) if !thread.replies.is_empty() => {
                let last = std::iter::once(&thread.root)
                    .chain(thread.replies.iter())
                    .map(|post| post.created_ms)
                    .max()
                    .unwrap_or_default();
                quiet_days(last, jiff::Timestamp::now().as_millisecond())
            }
            _ => None,
        };
        if let Some(days) = quiet
            && SettingsStore::global(cx).read(cx).get().quiet_thread_check
        {
            self.quiet_days = days;
            self.held_reply = Some(text);
            self.quiet_thread.open(window, cx);
            return;
        }
        self.reply_past_quiet(text, window, cx);
    }

    /// Sends a reply past the quiet thread check: the duplicate check
    /// (#1537), then the reply.
    fn reply_past_quiet(
        &mut self,
        text: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let repeats = match &self.content {
            Some(RightPaneContent::Thread(thread)) => crate::channel::repeats_recent(
                std::iter::once(&thread.root).chain(thread.replies.iter()),
                &text,
                jiff::Timestamp::now().as_millisecond(),
            ),
            _ => false,
        };
        if repeats
            && self.tray.is_empty()
            && SettingsStore::global(cx).read(cx).get().duplicate_check
        {
            self.held_reply = Some(text);
            self.duplicate.open(window, cx);
            return;
        }
        self.reply_unchecked(text, window, cx);
    }

    /// Sends a reply past every check.
    fn reply_unchecked(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let body: SharedString = text.trim().to_string().into();
        if self.thread_mut().is_none() {
            return;
        }
        if self.tray.request_send(!body.is_empty()) != SendGate::Now {
            cx.notify();
            return;
        }
        let files: Vec<PostFile> = self
            .tray
            .take()
            .into_iter()
            .map(PostFile::from_upload)
            .collect();
        let file_ids: Vec<SharedString> = files.iter().map(|file| file.id.clone()).collect();
        self.pending_seq += 1;
        let (me, seq) = (self.me.clone(), self.pending_seq);
        let Some(thread) = self.thread_mut() else {
            return;
        };
        let root = thread.root.id.clone();
        let thread_channel_name = Some(thread.channel_name.clone());
        let mut own = crate::channel::own_id(&thread.replies);
        if own.is_empty() && thread.root.mine {
            own = thread.root.author_id.clone();
        }
        let now = crate::channel::now_ms();
        let (time, day, date, continues) = crate::channel::outgoing_stamp(&thread.replies, now);
        let reply = Post {
            ai_generated: None,
            burn: None,
            remote: false,
            webhook: None,
            tag: None,
            author_status: None,
            created_ms: now,
            id: format!("{root}-pending-{seq}").into(),
            author: me.clone(),
            author_id: own,
            kind: crate::channel::PostKind::Regular,
            time,
            day,
            date,
            body: body.clone(),
            reactions: vec![],
            mentions_me: false,
            channel_mentions: Default::default(),
            own_mentions: Default::default(),
            edited: false,
            edited_since_read: false,
            continues,
            mine: true,
            saved: false,
            pinned: false,
            status: PostStatus::outgoing(),
            not_sent: None,
            replies: None,
            follow_message: None,
            root_id: root.clone(),
            reply_to: None,
            files,
            embeds: vec![],
            image_sizes: vec![],
            priority: None,
        };
        // A reply answers the mentions of the user in the thread so far
        // (#1643): they move to Recent mentions' Handled tab.
        let answered = answered_mentions(thread);
        thread.replies.push(reply);
        // Only the new row joins the list: rebuilding it would measure every
        // row again in the frame that should only add this one.
        self.list.update(cx, |list, cx| {
            list.append(1, cx);
            list.scroll_to_end(cx);
        });
        self.notify_thread(cx);
        if !answered.is_empty() {
            crate::saved_done::set_mentions(&answered, true, cx);
        }
        self._draft_task = None;
        if let Some(cleared) = self.draft.sent(cx) {
            cx.emit(RightPaneEvent::SaveDraft(cleared));
        }
        self.composer
            .update(cx, |composer, cx| composer.set_value("", window, cx));
        self.draft_len = 0;
        let unfurl = self.link.sent(&body);
        self._link_task = None;
        crate::settings::note_mentions(&body, cx);
        cx.emit(RightPaneEvent::Reply {
            root,
            text: body,
            files: file_ids,
            unfurl,
            remind: self.remind_send.take(),
            to_channel: std::mem::take(&mut self.to_channel_send)
                .then(|| thread_channel_name.clone())
                .flatten(),
        });
    }

    /// The server's `MaxFileSize`, for checking files before they upload.
    pub fn set_max_file_size(&mut self, bytes: u64) {
        self.tray.set_max_file_size(bytes);
    }

    /// Whether a thread is open, so files can go into its reply.
    pub fn has_thread(&self) -> bool {
        matches!(self.content, Some(RightPaneContent::Thread(_)))
    }

    /// Opens the file picker for the reply; in preview it fills the tray
    /// with fixtures, as the channel composer does.
    pub fn choose_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_thread() {
            return;
        }
        if crate::preview::enabled() {
            self.tray.extend(crate::preview::uploads());
            self.tray.admit(vec![crate::preview::oversize_upload()]);
            cx.notify();
            return;
        }
        crate::attachments::pick_files(window, cx, |this, files, cx| this.add_sources(files, cx));
    }

    /// Adds what passes the size and count checks to the reply tray and
    /// asks sync to upload it.
    pub(crate) fn add_sources(
        &mut self,
        sources: impl IntoIterator<Item = UploadSource>,
        cx: &mut Context<Self>,
    ) {
        if !self.has_thread() {
            return;
        }
        if crate::priority::Features::read(cx).no_attachments {
            self.tray.refuse_all();
            cx.notify();
            return;
        }
        for upload in self.tray.add(sources) {
            cx.emit(RightPaneEvent::Upload {
                id: upload.id,
                name: upload.name,
                source: upload.source,
            });
        }
        cx.notify();
    }

    /// Sync reports progress for a reply file; a reply that waited on it
    /// goes once the last one is up. Ids from another tray are ignored.
    pub fn set_upload_status(
        &mut self,
        id: &str,
        status: AttachmentStatus,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(editing) = self
            .editing
            .as_mut()
            .filter(|editing| editing.added.uploads().iter().any(|upload| upload.id == id))
        {
            editing.added.set_status(id, status);
            self.notify_thread(cx);
            return;
        }
        if !self.tray.uploads().iter().any(|upload| upload.id == id) {
            // A file in another thread's draft.
            if let Some(save) = crate::composer_draft::DraftBook::set_upload_status(id, status, cx)
            {
                cx.emit(RightPaneEvent::SaveDraft(save));
            }
            return;
        }
        if self.tray.set_status(id, status) {
            self.send_queued(window, cx);
        } else if status == AttachmentStatus::Ready {
            self.schedule_draft_save(cx);
        }
        cx.notify();
    }

    /// Sync is offline: the file waits in the tray, queued (#194).
    pub fn set_upload_queued(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.tray.set_queued(id) {
            self.send_queued(window, cx);
        }
        cx.notify();
    }

    fn remove_upload(&mut self, id: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let due = self.tray.remove(id);
        self.schedule_draft_save(cx);
        cx.emit(RightPaneEvent::CancelUpload(id.clone()));
        if due {
            self.send_queued(window, cx);
        }
        cx.notify();
    }

    /// Adds what passes the size and count checks to the edit box and
    /// asks sync to upload it.
    fn add_edit_sources(&mut self, sources: Vec<UploadSource>, cx: &mut Context<Self>) {
        let Some(editing) = self.editing.as_mut() else {
            return;
        };
        if crate::priority::Features::read(cx).no_attachments {
            return;
        }
        for upload in editing.added.add(sources) {
            cx.emit(RightPaneEvent::Upload {
                id: upload.id,
                name: upload.name,
                source: upload.source,
            });
        }
        self.list.update(cx, |list, cx| list.remeasure(cx));
        self.notify_thread(cx);
    }

    fn retry_upload(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        self.tray.set_status(id, AttachmentStatus::Uploading(0.));
        cx.emit(RightPaneEvent::RetryUpload(id.clone()));
        cx.notify();
    }

    fn send_queued(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).value(cx);
        self.reply(text, window, cx);
    }

    /// A reply tray chip with its remove and Retry wired to this pane.
    fn upload_chip(
        &self,
        upload: &crate::attachments::Upload,
        cx: &mut Context<Self>,
    ) -> Attachment {
        let (remove, retry) = (upload.id.clone(), upload.id.clone());
        let (open, rename) = (upload.id.clone(), upload.id.clone());
        let renamable = self.tray.renamable(&upload.id);
        upload
            .chip(
                "right-pane.upload",
                // The chip has a click of its own, so these stop here.
                cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.remove_upload(&remove, window, cx)
                }),
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.retry_upload(&retry, cx)
                }),
            )
            // A click shows the file in the lightbox, as the official client
            // does, and a right-click renames it (#1497). A file that came
            // back with a saved draft has its bytes on the server, not here,
            // so it cannot be renamed.
            .on_click(
                cx.listener(move |this, _, window, cx| this.preview_upload(&open, window, cx)),
            )
            .when(renamable, |chip| {
                chip.on_secondary_click(
                    cx.listener(move |this, _, window, cx| this.ask_new_name(&rename, window, cx)),
                )
            })
    }

    /// Opens the lightbox over the tray's files, at the file `id`.
    fn preview_upload(&mut self, id: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let uploads = self.tray.uploads();
        let Some(index) = uploads.iter().position(|upload| &upload.id == id) else {
            return;
        };
        let items = uploads
            .iter()
            .map(|upload| LightboxItem::Upload(upload.id.clone()))
            .collect();
        self.lightbox_items = items;
        self._tray_preview = Some(
            self.tray
                .preview(index, &self.lightbox, |view| &view.tray, cx),
        );
        self.lightbox_handle.open(window, cx);
        cx.notify();
    }

    /// Opens the rename dialog on the tray file `id` (#1497).
    fn ask_new_name(&mut self, id: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let Some(upload) = self.tray.uploads().iter().find(|upload| &upload.id == id) else {
            return;
        };
        let name = upload.name.clone();
        let place = self.tray.place(id).unwrap_or((0, 1));
        self.file_rename.update(cx, |dialog, cx| {
            dialog.open(id.clone(), name, place, window, cx)
        });
    }

    /// Moves a tray file one place earlier or later (#1766).
    fn move_upload(&mut self, moved: &crate::file_rename::FileMoved, cx: &mut Context<Self>) {
        let Some(place) = self.tray.move_upload(&moved.id, moved.earlier) else {
            return;
        };
        self.file_rename
            .update(cx, |dialog, cx| dialog.set_place(place, cx));
        self.schedule_draft_save(cx);
        cx.notify();
    }

    /// Uploads the tray file `id` again under the name the user gave it.
    fn rename_upload(&mut self, renamed: &crate::file_rename::FileRenamed, cx: &mut Context<Self>) {
        let Some(upload) = self.tray.rename(&renamed.id, renamed.name.clone()) else {
            return;
        };
        cx.emit(RightPaneEvent::CancelUpload(renamed.id.clone()));
        cx.emit(RightPaneEvent::Upload {
            id: upload.id,
            name: upload.name,
            source: upload.source,
        });
        self.schedule_draft_save(cx);
        cx.notify();
    }

    /// Follows the reply draft's first link, asked about after a pause in
    /// typing like the channel composer's.
    fn draft_changed(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(url) = self.link.follow(text) else {
            if !self.link.has_link() {
                self._link_task = None;
            }
            return;
        };
        self._link_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(crate::draft_link::PAUSE)
                .await;
            this.update(cx, |_, cx| cx.emit(RightPaneEvent::PreviewLink(url)))
                .ok();
        }));
    }

    /// What the server read from `url`; ignored once the draft moved on.
    pub fn set_link_preview(
        &mut self,
        url: &str,
        card: Option<crate::embeds::LinkCard>,
        cx: &mut Context<Self>,
    ) {
        if self.link.answer(url, card) {
            cx.notify();
        }
    }

    /// Applies `change` to the reply with `id`, if it is loaded, and redraws.
    fn mutate_reply(
        &mut self,
        id: &SharedString,
        change: impl FnOnce(&mut Post),
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(thread) = self.thread_mut() else {
            return false;
        };
        let Some(post) = std::iter::once(&mut thread.root)
            .chain(thread.replies.iter_mut())
            .find(|post| &post.id == id)
        else {
            return false;
        };
        change(post);
        self.notify_thread(cx);
        true
    }

    fn retry(&mut self, id: SharedString, cx: &mut Context<Self>) {
        let changed = self.mutate_reply(&id, |post| post.status = PostStatus::Pending, cx);
        if changed {
            cx.emit(RightPaneEvent::Retry(id));
        }
    }

    /// Removes a reply that never reached the server and tells sync.
    fn discard(&mut self, id: SharedString, cx: &mut Context<Self>) {
        let Some(thread) = self.thread_mut() else {
            return;
        };
        // The root goes, and its thread with it, once the server says so.
        if thread.root.id == id {
            cx.emit(RightPaneEvent::Delete(id));
            return;
        }
        let sent = thread
            .replies
            .iter()
            .any(|post| post.id == id && post.status == PostStatus::Sent);
        let mine = thread.replies.iter().any(|post| post.id == id && post.mine);
        // Held for Undo (#1542): it stays, dimmed, until sync lets it go.
        if sent && crate::held_deletes::waits(mine, cx) {
            cx.emit(RightPaneEvent::Delete(id));
            return;
        }
        thread.remove_reply(&id);
        if self
            .editing
            .as_ref()
            .is_some_and(|editing| editing.post == id)
        {
            self.editing = None;
        }
        let content = self.content.clone();
        self.set_content(content, cx);
        cx.emit(if sent {
            RightPaneEvent::Delete(id)
        } else {
            RightPaneEvent::Discard(id)
        });
    }

    /// Runs a button or menu choice on an attachment (#211), unless
    /// offline.
    fn run_action(&mut self, choice: crate::interactive::ActionChoice, cx: &mut Context<Self>) {
        let key = "run action"; // i18n-ignore: an offline key
        if !self.refused_offline(key, cx) {
            cx.emit(RightPaneEvent::PostAction(choice));
        }
    }

    /// Drops an ephemeral reply the user dismissed and tells the window,
    /// which forgets it.
    fn dismiss(&mut self, id: SharedString, cx: &mut Context<Self>) {
        let Some(thread) = self.thread_mut() else {
            return;
        };
        thread.remove_reply(&id);
        let content = self.content.clone();
        self.set_content(content, cx);
        cx.emit(RightPaneEvent::DismissEphemeral(id));
    }

    /// The banner went to or from "You're offline" (#163).
    pub fn set_offline(&mut self, offline: bool, cx: &mut Context<Self>) {
        if self.offline != offline {
            self.offline = offline;
            // The older-replies row changes, and asks for its page once back.
            self.list.update(cx, |list, cx| list.remeasure(cx));
            self.notify_thread(cx);
        }
    }

    /// Offline, refuses an action that needs the server before anything
    /// changes here, and asks the window to say so; `true` when refused.
    fn refused_offline(&self, action: &'static str, cx: &mut Context<Self>) -> bool {
        if self.offline {
            cx.emit(RightPaneEvent::Offline(action));
        }
        self.offline
    }

    /// The thread's root or one of its replies.
    fn thread_post(&self, id: &SharedString) -> Option<&Post> {
        match self.content.as_ref()? {
            RightPaneContent::Thread(thread) => std::iter::once(&thread.root)
                .chain(thread.replies.iter())
                .find(|post| &post.id == id),
            _ => None,
        }
    }

    /// The connection went down or came back: waiting replies read "Will
    /// send when back online" meanwhile (#195).
    pub fn set_away(&mut self, away: bool, cx: &mut Context<Self>) {
        if self.away != away {
            self.away = away;
            self.list.update(cx, |list, cx| list.remeasure(cx));
            self.notify_thread(cx);
        }
    }

    /// Opens "Discard this message?" for a reply waiting to send, or
    /// "Delete this message?" for one sent.
    fn ask_discard(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        // A waiting reply is discarded here; a sent one needs the server.
        let sent = self
            .thread_post(&id)
            .is_some_and(|post| post.status == PostStatus::Sent);
        if sent && self.refused_offline("delete", cx) {
            return;
        }
        // Undo delete's hold already takes back the user's own reply, so
        // it isn't asked about as well (#2145).
        let held = sent
            && self
                .thread_post(&id)
                .is_some_and(|post| post.mine && crate::channel::Remote::of(post).is_none())
            && !matches!(&self.content, Some(RightPaneContent::Thread(thread))
                if thread.root.id == id && thread.reply_count.max(thread.replies.len()) > 0)
            && crate::held_deletes::waits(true, cx);
        if held {
            self.discard(id, cx);
            return;
        }
        self.discarding = Some(id);
        self.discard.open(window, cx);
        cx.notify();
    }

    /// A post's author among the thread's people, then the channel's:
    /// their presence dot and time zone, for their clock in the time's
    /// tooltip (#1786). A thread opened from the Threads view has no
    /// channel's people behind it (#2225).
    fn author_of(&self, author: &str) -> Author {
        self.thread_people()
            .chain(self.profiles.iter())
            .find(|profile| profile.display_name == author)
            .map(|profile| {
                (
                    style::shown_presence(profile.presence, profile.tag),
                    profile.time_zone.clone(),
                )
            })
    }

    /// [`Self::author_of`] from a row drawn outside the pane's own render;
    /// inside it the pane is being updated and cannot be read.
    fn author_in(view: &gpui_kit::WeakEntity<Self>, author: &str, cx: &App) -> Author {
        view.upgrade()
            .and_then(|pane| pane.read(cx).author_of(author))
    }

    /// The profile of whoever wrote as `user_id` in the open thread, for
    /// their avatar's and name's card: among the thread's people first
    /// (#1847), then the channel's.
    fn profile_of(&self, user_id: &str) -> Option<UserProfile> {
        self.thread_people()
            .chain(self.profiles.iter())
            .find(|profile| profile.user_id.as_ref() == user_id)
            .cloned()
    }

    /// Finds the user id of someone an `@` suggestion names, for their
    /// picture: among the thread's people, the server's matches, then the
    /// channel's.
    fn suggested_id(
        view: gpui_kit::WeakEntity<Self>,
    ) -> impl Fn(&str, &App) -> Option<SharedString> + 'static {
        move |username, cx| {
            let pane = view.upgrade()?;
            let pane = pane.read(cx);
            pane.thread_people()
                .chain(pane.people.found())
                .chain(pane.profiles.iter())
                .find(|profile| profile.username.as_ref() == username)
                .map(|profile| profile.user_id.clone())
        }
    }

    /// [`Self::profile_of`] with the card count, for a row drawn outside
    /// the pane's own render; `None` for an author nobody knows.
    fn author_profile(
        view: &gpui_kit::WeakEntity<Self>,
        post: &Post,
        cx: &App,
    ) -> Option<(UserProfile, usize)> {
        view.upgrade().and_then(|pane| {
            let pane = pane.read(cx);
            pane.profile_of(&post.author_id)
                .map(|profile| (profile, pane.profile_cards))
        })
    }

    /// `trigger` wrapped in the author's profile card: resting on it opens
    /// the card, and a click or Enter pins it (gpuicn's hover popover,
    /// #118), as in the channel. `slot` keeps the avatar's card and the
    /// name's apart, and `card` is the pane's card count, so an action's
    /// bump closes it. The click that pins the card must not reach the row
    /// (#680).
    fn profile_popover(
        view: &gpui_kit::WeakEntity<Self>,
        id: &str,
        slot: &str,
        card: usize,
        label: impl Into<SharedString>,
        trigger: impl IntoElement,
        profile: UserProfile,
    ) -> gpui_kit::AnyElement {
        let view = view.clone();
        let card_id: SharedString = format!("thread.{id}.{slot}.{card}").into();
        let popover = hover_popover(gpui_kit::ElementId::Name(card_id.clone()), label)
            .trigger(trigger)
            .content(move |_, cx| {
                if profile.attributes.is_none() {
                    let (view, user_id) = (view.clone(), profile.user_id.clone());
                    cx.defer(move |cx| {
                        view.update(cx, |_, cx| cx.emit(RightPaneEvent::ProfileShown(user_id)))
                            .ok();
                    });
                }
                // Each action closes the card by giving it a fresh id.
                let close = |view: &gpui_kit::WeakEntity<Self>, cx: &mut App| {
                    view.update(cx, |this, cx| {
                        this.profile_cards += 1;
                        cx.notify();
                    })
                    .ok();
                };
                let (message, mention, view_view, add, status) = (
                    view.clone(),
                    view.clone(),
                    view.clone(),
                    view.clone(),
                    view.clone(),
                );
                let (message_profile, mention_profile, view_profile, add_profile) = (
                    profile.clone(),
                    profile.clone(),
                    profile.clone(),
                    profile.clone(),
                );
                let own = profile.own;
                profile_card(
                    &card_id,
                    &profile,
                    ProfileActions {
                        on_message: Box::new(move |_, cx| {
                            close(&message, cx);
                            let event = RightPaneEvent::OpenDirect {
                                user_id: message_profile.user_id.clone(),
                                username: message_profile.username.clone(),
                                display_name: message_profile.display_name.clone(),
                            };
                            message.update(cx, |_, cx| cx.emit(event)).ok();
                        }),
                        on_mention: Box::new(move |window, cx| {
                            close(&mention, cx);
                            if own {
                                window.dispatch_action(Box::new(crate::profile::EditProfile), cx);
                                return;
                            }
                            let event = RightPaneEvent::Mention(mention_profile.username.clone());
                            mention.update(cx, |_, cx| cx.emit(event)).ok();
                        }),
                        on_view: Some(Box::new(move |_, cx| {
                            close(&view_view, cx);
                            let event = RightPaneEvent::ViewProfile(view_profile.clone());
                            view_view.update(cx, |_, cx| cx.emit(event)).ok();
                        })),
                        on_add_to_channel: (!own).then(|| -> crate::profile::ProfileAction {
                            Box::new(move |_, cx| {
                                close(&add, cx);
                                let event = RightPaneEvent::AddToChannel(add_profile.clone());
                                add.update(cx, |_, cx| cx.emit(event)).ok();
                            })
                        }),
                        on_set_status: own.then(|| -> crate::profile::ProfileAction {
                            Box::new(move |window, cx| {
                                close(&status, cx);
                                window.dispatch_action(Box::new(crate::profile::SetStatus), cx);
                            })
                        }),
                        on_close: Box::new({
                            let view = view.clone();
                            move |_, cx| close(&view, cx)
                        }),
                        channel: Some(Box::new({
                            let view = view.clone();
                            move |cx| match &view.upgrade()?.read(cx).content {
                                Some(RightPaneContent::ChannelInfo(channel)) => {
                                    Some(channel.id.clone())
                                }
                                Some(RightPaneContent::Thread(thread)) => {
                                    Some(thread.channel_id.clone())
                                }
                                _ => None,
                            }
                        })),
                    },
                    cx,
                )
            });
        div()
            .id(gpui_kit::ElementId::Name(
                format!("thread.{id}.{slot}.click").into(),
            ))
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(popover)
            .into_any_element()
    }

    /// The reply box's key context: a composer, empty while nothing is
    /// typed in it and it has focus itself (not a menu of the box), for the
    /// bindings `actions::COMPOSER` and `actions::COMPOSER_EMPTY` name.
    fn composer_context(&self, window: &Window, cx: &App) -> gpui_kit::KeyContext {
        let mut key = gpui_kit::KeyContext::new_with_defaults(cx.platform_info().os);
        key.add(actions::COMPOSER);
        let text = gpui_kit::Focusable::focus_handle(self.composer.read(cx), cx);
        if self.draft_len == 0 && text.contains_focused(window, cx) {
            key.add("empty"); // i18n-ignore: a key context
        }
        key
    }

    /// The user's latest reply in the thread that Up in the empty reply box
    /// edits: sent, or waiting to send, as in the channel. The root takes E on its
    /// row, or its menu.
    fn last_own_reply(&self) -> Option<SharedString> {
        let Some(RightPaneContent::Thread(thread)) = &self.content else {
            return None;
        };
        thread.replies.iter().rev().find_map(|post| {
            (post.mine
                && post.kind == PostKind::Regular
                && (post.status == PostStatus::Sent || waiting_to_send(post, self.away)))
            .then(|| post.id.clone())
        })
    }

    /// Turns the user's reply, sent or waiting to send, into a composer
    /// holding its text, as in the channel (#117, #195). Enter saves,
    /// Escape cancels.
    fn start_edit(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let Some(post) = self.thread_post(&id).filter(|post| {
            post.mine
                && post.kind == PostKind::Regular
                && ((post.status == PostStatus::Sent && crate::channel::editable_now(post, cx))
                    || waiting_to_send(post, self.away))
        }) else {
            return;
        };
        let view = cx.weak_entity();
        let composer = edit_composer(
            post.body.clone(),
            move |window, cx| {
                view.update(cx, |this, cx| this.cancel_edit(window, cx))
                    .ok();
            },
            window,
            cx,
        );
        let people = cx.weak_entity();
        composer.update(cx, |state, _| {
            state.set_suggestion_leading(crate::channel::suggestion_leading(Self::suggested_id(
                people,
            )))
        });
        let subscription = cx.subscribe_in(
            &composer,
            window,
            |this, composer, event: &ComposerEvent, window, cx| match event {
                ComposerEvent::Submit(text) => this.save_edit(text.clone(), window, cx),
                // `@`, `~` and `:` complete here as in the reply box.
                ComposerEvent::Autocomplete { trigger, query } if *trigger != '/' => {
                    let suggestions = this.reply_suggestions(*trigger, query, cx);
                    composer.update(cx, |composer, cx| composer.set_suggestions(suggestions, cx));
                }
                _ => {}
            },
        );
        self.editing = Some(ReplyEdit {
            post: id,
            heading: crate::channel::format_bar::heading_menu(&composer, cx),
            composer,
            removed: Vec::new(),
            added: UploadTray::new(EDIT_UPLOAD_PREFIX),
            _subscription: subscription,
        });
        self.list.update(cx, |list, cx| list.remeasure(cx));
        self.notify_thread(cx);
    }

    fn cancel_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editing) = self.editing.take() {
            for upload in editing.added.uploads() {
                cx.emit(RightPaneEvent::CancelUpload(upload.id.clone()));
            }
            self.composer
                .update(cx, |composer, cx| composer.focus(window, cx));
            self.list.update(cx, |list, cx| list.remeasure(cx));
            self.notify_thread(cx);
        }
    }

    /// Keeps the new text and tells sync; an unchanged body just closes the
    /// editor and an emptied one asks to delete.
    fn save_edit(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editing) = self.editing.as_ref() else {
            return;
        };
        let id = editing.post.clone();
        let removed = editing.removed.clone();
        let added = editing.added.uploads().to_vec();
        if added.iter().any(|upload| !upload.is_ready()) {
            // Files are still uploading: the editor stays open until they
            // are up, or are removed.
            return;
        }
        let body: SharedString = text.trim().to_string().into();
        let stored = self.thread_post(&id);
        let unchanged =
            stored.is_none_or(|post| post.body == body) && removed.is_empty() && added.is_empty();
        let files = stored.map_or(&[][..], |post| post.files.as_slice());
        let file_ids = crate::post_row::kept_files(files, &removed, !added.is_empty());
        if body.is_empty() && crate::post_row::left_after(files, &removed) == 0 && added.is_empty()
        {
            // Emptying a message, files and all, asks to delete it, as the
            // webapp does.
            self.cancel_edit(window, cx);
            self.ask_discard(id, window, cx);
            return;
        }
        if unchanged {
            self.cancel_edit(window, cx);
            return;
        }
        // Offline a sent reply keeps its editor open for another try.
        let sent = self
            .thread_post(&id)
            .is_some_and(|post| post.status == PostStatus::Sent);
        if sent && self.refused_offline("edit", cx) {
            return;
        }
        // A waiting send just goes with the new text, without "Edited".
        let uploads = added.iter().map(|upload| upload.id.clone()).collect();
        // They go with the edit, so closing the editor doesn't stop them.
        if let Some(editing) = self.editing.as_mut() {
            editing.added.take();
        }
        self.mutate_reply(
            &id,
            |post| {
                post.body = body.clone();
                post.files.retain(|file| !removed.contains(&file.id));
                post.files.extend(
                    added
                        .into_iter()
                        .map(crate::attachments::PostFile::from_upload),
                );
                post.edited = post.status == PostStatus::Sent;
            },
            cx,
        );
        cx.emit(RightPaneEvent::SaveEdit {
            post: id,
            text: body,
            file_ids,
            uploads,
        });
        self.cancel_edit(window, cx);
    }

    fn discard_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let thread = match self.content.as_ref() {
            Some(RightPaneContent::Thread(thread)) => Some(thread),
            _ => None,
        };
        let unsent = self.discarding.as_ref().is_none_or(|id| {
            self.thread_post(id)
                .is_none_or(|post| post.status != PostStatus::Sent)
        });
        let place: SharedString = thread
            .map(|thread| thread.place())
            .unwrap_or_else(|| t!("pane-discard-place"));
        let remote = self
            .discarding
            .as_ref()
            .and_then(|id| crate::channel::Remote::of(self.thread_post(id)?));
        let mine = self
            .discarding
            .as_ref()
            .and_then(|id| self.thread_post(id))
            .is_some_and(|post| post.mine);
        // The thread goes with its root.
        let replies = thread
            .filter(|thread| self.discarding.as_ref() == Some(&thread.root.id))
            .map_or(0, |thread| thread.reply_count.max(thread.replies.len()));
        let popup = delete_popup("thread.discard", unsent, &place, replies, remote, mine, cx);
        let view = cx.entity().downgrade();
        alert_dialog("thread.discard", &self.discard, popup, window, cx).on_ok(move |_, _, cx| {
            view.update(cx, |this, cx| {
                if let Some(id) = this.discarding.take() {
                    this.discard(id, cx);
                }
            })
            .ok();
            true
        })
    }

    fn toggle_reaction(&mut self, id: SharedString, emoji: SharedString, cx: &mut Context<Self>) {
        if !self.may_react() {
            return;
        }
        let mine = self.thread_post(&id).is_some_and(|post| {
            post.reactions
                .iter()
                .any(|reaction| reaction.emoji == emoji && reaction.mine)
        });
        if self.refused_offline(
            if mine {
                "remove reaction" // i18n-ignore: an offline key
            } else {
                "add reaction" // i18n-ignore: an offline key
            },
            cx,
        ) {
            return;
        }
        let changed = self.mutate_reply(
            &id,
            |post| {
                if let Some(at) = post.reactions.iter().position(|r| r.emoji == emoji) {
                    let reaction = &mut post.reactions[at];
                    if reaction.mine {
                        reaction.count -= 1;
                        reaction.mine = false;
                        if reaction.count == 0 {
                            post.reactions.remove(at);
                        }
                    } else {
                        reaction.count += 1;
                        reaction.mine = true;
                    }
                } else {
                    // A new emoji on this post (#620).
                    post.reactions.push(crate::channel::PostReaction {
                        emoji: emoji.clone(),
                        count: 1,
                        mine: true,
                        users: vec![],
                        usernames: vec![],
                    });
                }
            },
            cx,
        );
        if changed {
            cx.emit(RightPaneEvent::ToggleReaction { post: id, emoji });
        }
    }

    fn toggle_follow(&mut self, cx: &mut Context<Self>) {
        let following = match self.content.as_ref() {
            Some(RightPaneContent::Thread(thread)) => thread.following,
            _ => return,
        };
        if self.refused_offline(
            if following {
                "unfollow thread" // i18n-ignore: an offline key
            } else {
                "follow thread" // i18n-ignore: an offline key
            },
            cx,
        ) {
            return;
        }
        // An unfollowed thread doesn't notify anyway: its mute goes (#1720).
        if following
            && let Some(RightPaneContent::Thread(thread)) = self.content.as_ref()
            && let Some(store) = SettingsStore::try_global(cx)
        {
            let root = thread.root.id.to_string();
            store.update(cx, |store, cx| {
                store.update(cx, |settings| settings.mute_thread(&root, false))
            });
        }
        let Some(thread) = self.thread_mut() else {
            return;
        };
        thread.following = !thread.following;
        let event = RightPaneEvent::ToggleFollow {
            root: thread.root.id.clone(),
            following: thread.following,
        };
        self.notify_thread(cx);
        cx.emit(event);
    }

    /// Undo send (#1489): a taken-back reply goes back into the reply box
    /// when its thread is still open. `false` when it is not.
    pub fn put_back(
        &mut self,
        root: &str,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !matches!(&self.content, Some(RightPaneContent::Thread(thread)) if thread.root.id == root)
        {
            return false;
        }
        crate::channel::put_back_into(&self.composer, text, window, cx);
        true
    }

    pub fn content(&self) -> Option<&RightPaneContent> {
        self.content.as_ref()
    }

    /// Replaces what the pane shows and resets the transcript to its end.
    /// Sets what search's `from:` and `in:` suggest.
    pub fn set_search_hints(&mut self, hints: SearchHints) {
        self.hints = hints;
    }

    /// Puts a suggestion in place of the word being typed.
    fn accept_suggestion(
        &mut self,
        insert: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.search.update(cx, |input, cx| {
            let value = input.value().to_string();
            let keep = value
                .rfind(char::is_whitespace)
                .map_or("", |at| &value[..=at]);
            input.set_value(format!("{keep}{insert} "), window, cx);
            input.focus(window, cx);
        });
        self.suggestions.clear();
        self.suggestion_at = None;
        cx.notify();
    }

    /// Moves the highlight through the suggestions with the arrow keys,
    /// leaving the keys to the field when nothing is suggested.
    fn step_suggestion(&mut self, down: bool, cx: &mut Context<Self>) {
        let count = self.suggestions.len();
        if count == 0 {
            cx.propagate();
            return;
        }
        self.suggestion_at = step(self.suggestion_at, count, down);
        cx.stop_propagation();
        cx.notify();
    }

    /// Whether the thread's reply box has the caret.
    pub fn reply_focused(&self, window: &Window, cx: &App) -> bool {
        use gpui_kit::Focusable as _;
        self.composer
            .read(cx)
            .focus_handle(cx)
            .contains_focused(window, cx)
    }

    /// Puts the caret in the thread's reply box, now or as soon as the
    /// thread is on screen. Whoever opens a thread to reply (a click on its
    /// replies, Reply, Shift+Up) types next, and the keys went to the
    /// channel's composer or nowhere.
    /// Adds `text` to the reply box of the thread under `root` once that
    /// thread shows, after its draft is back (#1727).
    pub fn reply_with(&mut self, root: SharedString, text: String, cx: &mut Context<Self>) {
        self.reply_with = Some((root, text));
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn reply_with_for_tests(&self) -> Option<&(SharedString, String)> {
        self.reply_with.as_ref()
    }

    /// Shows only `channel`'s saved messages, or all of them (#1730).
    pub fn set_saved_in(
        &mut self,
        channel: Option<(SharedString, SharedString)>,
        cx: &mut Context<Self>,
    ) {
        if self.saved_in != channel {
            self.saved_in = channel;
            cx.notify();
        }
    }

    /// "Only #channel ✕" above Saved messages (#1730).
    fn saved_in_chip(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (_, name) = self.saved_in.as_ref()?;
        let theme = UiTheme::read(cx).clone();
        let shown = name.to_string();
        Some(
            div()
                .px(theme.space(4.))
                .pb(theme.space(1.))
                .flex()
                .items_center()
                .gap(theme.space(1.))
                .child(
                    div()
                        .type_style(style::META, &theme)
                        .text_color(theme.colors.muted_foreground)
                        .child(t!("pane-saved-only", channel = shown.clone())),
                )
                .child(
                    Button::new("right-pane.saved-in.clear")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::IconSm)
                        .aria_label(t!("pane-saved-only-clear", channel = shown))
                        .child(
                            lucide(LucideIcon::X)
                                .size(scaled(&theme, metrics::ICON_SMALL))
                                .text_color(theme.colors.muted_foreground),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.set_saved_in(None, cx))),
                ),
        )
    }

    pub fn focus_reply(&mut self, cx: &mut Context<Self>) {
        self.focus_reply = true;
        cx.notify();
    }

    /// Puts text at the reply box's caret and focuses it, for a character
    /// typed with focus resting on the thread's pane.
    pub fn type_reply(
        &mut self,
        text: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = text.into();
        self.composer.update(cx, |composer, cx| {
            composer.insert(text, window, cx);
            composer.focus(window, cx);
        });
    }

    /// Marks the listing on screen as still loading, so an empty one reads
    /// "Loading…" rather than its empty state.
    pub fn set_loading(&mut self, loading: bool, cx: &mut Context<Self>) {
        self.loading = loading;
        cx.notify();
    }

    /// Keeps No bots and One per thread for the next search (#2045).
    fn remember_search_with(&self, cx: &mut Context<Self>) {
        let with = self.search_with;
        if let Some(store) = SettingsStore::try_global(cx) {
            store.update(cx, |store, cx| {
                store.update(cx, |settings| {
                    settings.search_no_bots = with.no_bots;
                    settings.search_per_thread = with.per_thread;
                })
            });
        }
    }

    /// Cmd+F on an open search: back to its field with the query selected,
    /// keeping the results and anything typed but not yet searched (#2165).
    pub fn focus_search_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |input, cx| {
            input.select_all(window, cx);
            input.focus(window, cx);
        });
        cx.notify();
    }

    /// Shows a search: the field takes the query and focus, the listing the
    /// results. Sync calls this again when results arrive.
    pub fn set_search(&mut self, model: SearchModel, window: &mut Window, cx: &mut Context<Self>) {
        let focus = model.query.is_empty() || model.searching;
        // A new search starts on its messages, or on its files when only
        // files matched.
        if model.searching {
            self.search_files_tab = false;
            self.search_channel = None;
            self.search_with = SearchWith::remembered(cx);
            self.filters_open = false;
        } else if model.results.is_empty() && !model.files.is_empty() {
            self.search_files_tab = true;
        }
        self.search.update(cx, |input, cx| {
            if input.value() != model.query {
                input.set_value(model.query.clone(), window, cx);
            }
        });
        self.set_content(Some(RightPaneContent::Search(model)), cx);
        if focus {
            let handle = self.search.read(cx).focus_handle(cx);
            window.on_next_frame(move |window, cx| window.focus(&handle, cx));
        }
    }

    /// Types `text` into the search field, caret at its end, and focuses
    /// it without searching.
    pub fn type_search(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |input, cx| input.set_value(text, window, cx));
        let handle = self.search.read(cx).focus_handle(cx);
        window.on_next_frame(move |window, cx| window.focus(&handle, cx));
    }

    fn submit_search(&mut self, cx: &mut Context<Self>) {
        let query: SharedString = self.search.read(cx).value().trim().to_string().into();
        if query.is_empty() {
            return;
        }
        if let Some(RightPaneContent::Search(model)) = self.content.as_mut() {
            model.query = query.clone();
            model.searching = true;
            cx.notify();
        }
        cx.emit(RightPaneEvent::Search(query));
    }

    /// Puts channel `id`'s members list in manage mode.
    pub fn manage_members(&mut self, id: SharedString, cx: &mut Context<Self>) {
        self.managing_members = Some(id);
        cx.notify();
    }

    fn revealed_burns(&self) -> Vec<(SharedString, i64)> {
        match &self.content {
            Some(RightPaneContent::Thread(thread)) => {
                crate::burn::revealed(std::iter::once(&thread.root).chain(&thread.replies))
            }
            _ => Vec::new(),
        }
    }

    fn watch_burns(&mut self, cx: &mut Context<Self>) {
        let counting = self.revealed_burns();
        self.burn_ticker.watch(
            &counting,
            cx,
            |this| &mut this.burn_ticker,
            Self::revealed_burns,
            |this, cx| {
                this.list.update(cx, |list, cx| list.remeasure(cx));
                this.notify_thread(cx);
            },
            |_, id, cx| cx.emit(RightPaneEvent::Burn(crate::burn::BurnRequest::Expired(id))),
        );
    }

    pub fn set_content(&mut self, content: Option<RightPaneContent>, cx: &mut Context<Self>) {
        self.loading = false;
        // The link the pointer was on may go with what the pane showed.
        crate::link_status::clear(&self.link_status, cx);
        // Back stays while the thread opened from a listing loads and
        // shows, and goes with anything else.
        let keep_back = match &content {
            None => true,
            Some(RightPaneContent::Thread(thread)) => self
                .back
                .as_ref()
                .is_some_and(|(root, _)| *root == thread.root.id),
            Some(_) => false,
        };
        if !keep_back {
            self.back = None;
        }
        if !matches!(content, Some(RightPaneContent::EditHistory(_))) {
            self.history_changes.clear();
        }
        // A thread opened from a listing, and Back to it, keep the
        // listing's tab (#2169).
        let to_thread = keep_back && matches!(content, Some(RightPaneContent::Thread(_)));
        if !to_thread && !matches!(content, Some(RightPaneContent::Saved(_))) {
            self.saved_done_tab = false;
        }
        if !to_thread && !matches!(content, Some(RightPaneContent::Mentions(_))) {
            self.mentions_done_tab = false;
            self.mentions_later_tab = false;
        }
        if matches!(content, Some(RightPaneContent::ChannelInfo(_))) {
            self.profiles_gen = self.profiles_gen.wrapping_add(1);
            if self.info_clock.is_none() {
                self.info_clock = Some(cx.spawn(async move |this, cx| {
                    loop {
                        let past = jiff::Timestamp::now().as_second().rem_euclid(60);
                        cx.background_executor()
                            .timer(std::time::Duration::from_secs((60 - past) as u64))
                            .await;
                        if this.update(cx, |this, cx| this.notify_thread(cx)).is_err() {
                            break;
                        }
                    }
                }));
            }
        } else {
            self.info_clock = None;
        }
        let rows = match &content {
            Some(RightPaneContent::Thread(thread)) => thread.replies.len() + THREAD_HEAD,
            _ => 0,
        };
        let same_thread = match (&self.content, &content) {
            (Some(RightPaneContent::Thread(a)), Some(RightPaneContent::Thread(b))) => {
                a.root.id == b.root.id
            }
            _ => false,
        };
        let place = self.reading_place(cx).filter(|_| same_thread);
        self.list = cx.new(|cx| thread_list(rows, cx));
        if !same_thread {
            self.find = None;
            self.picking = None;
            self.link = Default::default();
            self._link_task = None;
            self.editing = None;
            self.permalink = None;
            self._permalink_task = None;
        }
        // A saved reply waits for its thread, not past another one.
        if let (Some(RightPaneContent::Thread(thread)), Some((root, _))) =
            (&content, &self.reply_with)
            && thread.root.id != *root
        {
            self.reply_with = None;
        }
        // A jump waits through an empty pane, not past another thread.
        if let (Some(RightPaneContent::Thread(thread)), Some((root, _))) =
            (&content, &self.pending_jump)
            && thread.root.id != *root
        {
            self.pending_jump = None;
        }
        // A listing took the pane before the thread came.
        if !matches!(content, None | Some(RightPaneContent::Thread(_))) {
            self.focus_reply = false;
        }
        // The filter belongs to one listing: a thread opened from it and
        // Back keep it, another listing empties it.
        let listing_key = match &content {
            Some(RightPaneContent::Saved(_)) => Some(SharedString::from("saved")),
            Some(RightPaneContent::Mentions(_)) => Some(SharedString::from("mentions")),
            Some(RightPaneContent::Unreads(_)) => Some(SharedString::from("unreads")),
            Some(RightPaneContent::ChannelFiles { channel_name, .. }) => {
                Some(format!("files:{channel_name}").into())
            }
            Some(RightPaneContent::Pinned { channel_name, .. }) => {
                Some(format!("pinned:{channel_name}").into())
            }
            _ => None,
        };
        // Closed, not passing through on the way to a thread opened from
        // the listing.
        if content.is_none() && self.back.is_none() {
            self.list_filter_for = None;
        }
        if let Some(key) = listing_key
            && self.list_filter_for.as_ref() != Some(&key)
        {
            self.clear_list_filter = true;
            self.unreads_mentions = false;
            self.list_filter_for = Some(key);
        }
        if let Some(
            RightPaneContent::Saved(posts)
            | RightPaneContent::Pinned { posts, .. }
            | RightPaneContent::Mentions(posts),
        ) = &content
        {
            self.listed_text = posts
                .iter()
                .map(|item| (item.post.id.clone(), listed_text(item)))
                .collect();
        }
        let same_files = match (&self.content, &content) {
            (
                Some(RightPaneContent::ChannelFiles { channel_name, .. }),
                Some(RightPaneContent::ChannelFiles {
                    channel_name: next, ..
                }),
            ) => channel_name == next,
            (Some(RightPaneContent::Search(search)), Some(RightPaneContent::Search(next))) => {
                search.query == next.query
            }
            _ => false,
        };
        if !same_files {
            self.file_author = None;
        }
        self.content = content;
        self.selection = None;
        self.loading_older = false;
        // A reply went: the matches follow (#1498).
        if same_thread && self.find.is_some() {
            self.refresh_find_tint();
        }
        if !same_thread {
            self.scroll_to_new_replies(cx);
        } else if let Some(place) = place {
            self.back_to_place(place, cx);
        }
        self.apply_pending_jump(cx);
        let key = self.draft_key();
        let moved = self.draft.key() != key.as_ref();
        if moved
            && self
                .draft
                .switches_quietly(key.as_ref(), &self.composer, cx)
        {
            // Nothing typed and nothing to restore: switch now, without
            // touching the window (an update there redraws it).
            self.switch_draft(key, None, cx);
        } else if moved {
            // The composer needs the window to change its text.
            let window = self.window;
            let this = cx.weak_entity();
            cx.defer(move |cx| {
                window
                    .update(cx, |_, window, cx| {
                        this.update(cx, |this, cx| this.sync_draft(window, cx))
                    })
                    .ok();
            });
        }
        self.notify_thread(cx);
    }

    /// Where the composer's draft belongs: the shown thread.
    pub(crate) fn draft_files_match(
        &self,
        key: &crate::composer_draft::DraftKey,
        expected: &[SharedString],
    ) -> bool {
        self.draft.files_match(key, &self.tray, expected)
    }

    /// The draft the reply box holds: the shown thread's.
    pub(crate) fn draft_key(&self) -> Option<crate::composer_draft::DraftKey> {
        match &self.content {
            Some(RightPaneContent::Thread(thread)) => {
                Some(crate::composer_draft::DraftKey::thread(
                    thread.channel_id.clone(),
                    thread.root.id.clone(),
                ))
            }
            _ => None,
        }
    }

    /// Puts the composer on the shown thread's draft, saving the one it
    /// leaves.
    fn sync_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = self.draft_key();
        if self.draft.key() == key.as_ref() {
            return;
        }
        self.switch_draft(key, Some(window), cx);
    }

    fn switch_draft(
        &mut self,
        key: Option<crate::composer_draft::DraftKey>,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        self._draft_task = None;
        self.slash.reset();
        let left = self
            .draft
            .switch(key, &self.composer, &mut self.tray, window, cx);
        if let Some(left) = left {
            cx.emit(RightPaneEvent::SaveDraft(left));
        }
        self.draft_len = self.composer.read(cx).value(cx).chars().count();
        cx.notify();
    }

    /// Saves the reply draft once typing pauses (#114).
    fn schedule_draft_save(&mut self, cx: &mut Context<Self>) {
        self._draft_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(crate::composer_draft::SAVE_PAUSE)
                .await;
            this.update(cx, |this, cx| this.save_draft(cx)).ok();
        }));
    }

    /// What the composer holds that is not saved yet, now taken as saved.
    pub(crate) fn unsaved_draft(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<crate::composer_draft::DraftSave> {
        self._draft_task = None;
        self.draft.save(&self.composer, &self.tray, cx)
    }

    fn save_draft(&mut self, cx: &mut Context<Self>) {
        if let Some(save) = self.unsaved_draft(cx) {
            cx.emit(RightPaneEvent::SaveDraft(save));
        }
    }

    /// The thread's draft changed elsewhere; the composer follows unless
    /// the user has typed since it was saved.
    /// Whether the composer shows `key`'s draft with something in it.
    pub fn shows_draft(&self, key: &crate::composer_draft::DraftKey, cx: &gpui_kit::App) -> bool {
        self.draft.key() == Some(key)
            && (!self.composer.read(cx).value(cx).trim().is_empty() || !self.tray.is_empty())
    }

    pub fn refresh_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .draft
            .refresh(&self.composer, &mut self.tray, window, cx)
        {
            self.draft_len = self.composer.read(cx).value(cx).chars().count();
            cx.notify();
        }
    }

    /// Sync's latest of the open thread. The same thread keeps its scroll
    /// and its composer; new replies join the end of the list, and an
    /// older page goes in above the first reply without moving what the
    /// reader sees (#122).
    pub fn set_thread(&mut self, thread: ThreadModel, cx: &mut Context<Self>) {
        let Some(RightPaneContent::Thread(shown)) = &self.content else {
            self.set_content(Some(RightPaneContent::Thread(std::rc::Rc::new(thread))), cx);
            return;
        };
        if shown.root.id != thread.root.id {
            self.set_content(Some(RightPaneContent::Thread(std::rc::Rc::new(thread))), cx);
            return;
        }
        // Replies before the one that was first came from an older page.
        let older = match shown.replies.first() {
            Some(first) => thread.replies.iter().position(|reply| reply.id == first.id),
            None => Some(0),
        };
        let Some(older) = older.filter(|older| shown.replies.len() + older <= thread.replies.len())
        else {
            self.set_content(Some(RightPaneContent::Thread(std::rc::Rc::new(thread))), cx);
            return;
        };
        let newer = thread.replies.len() - shown.replies.len() - older;
        // It showed with its root alone until its replies came.
        let opening = shown.replies.is_empty() && !thread.replies.is_empty();
        let paged = older > 0 || !thread.older || thread.failed_older;
        // Sync publishes a thread again as it fetches it, mostly unchanged:
        // measuring every row anew would drop their heights and the thread
        // would jump. The head rows are cheap; of the replies, only those
        // that changed. What every row shows changing measures them all.
        let changed: Option<Vec<usize>> = (shown.new_from == thread.new_from
            && shown.no_reactions == thread.no_reactions
            && shown.waiting_on == thread.waiting_on)
            .then(|| {
                shown
                    .replies
                    .iter()
                    .zip(&thread.replies[older..])
                    .enumerate()
                    .filter(|(_, (was, now))| was != now)
                    .map(|(index, _)| THREAD_HEAD + older + index)
                    .collect()
            });
        self.content = Some(RightPaneContent::Thread(std::rc::Rc::new(thread)));
        if paged {
            self.loading_older = false;
        }
        if older > 0 {
            self.selection = self
                .selection
                .map(|row| if row >= THREAD_HEAD { row + older } else { row });
        }
        self.list.update(cx, |list, cx| {
            if older > 0 {
                // The list keeps the row at the top of the viewport where
                // it was, so the reader's place holds.
                list.splice(THREAD_HEAD..THREAD_HEAD, older, cx);
            }
            match &changed {
                Some(rows) => {
                    list.remeasure_items(0..THREAD_HEAD, cx);
                    for &row in rows {
                        list.remeasure_items(row..row + 1, cx);
                    }
                }
                None => list.remeasure(cx),
            }
            if newer > 0 {
                list.append(newer, cx);
            }
        });
        if self.find.is_some() {
            self.refresh_find_tint();
        }
        if opening {
            self.scroll_to_new_replies(cx);
        }
        self.apply_pending_jump(cx);
        self.notify_thread(cx);
    }

    /// Recounts find's matches; the tint moves to the shown one, and a
    /// jump's tint stays while nothing matches.
    fn refresh_find_tint(&mut self) {
        if let shown @ Some(_) = crate::find_bar::refresh(self) {
            self.permalink = shown;
        }
    }

    /// Scrolls the thread under `root` to `post` and tints it for a few
    /// seconds, as a notification's click asks (#141). Until that thread
    /// is shown with the post in it, the jump waits for sync to bring it.
    pub fn jump_to(&mut self, root: SharedString, post: SharedString, cx: &mut Context<Self>) {
        self.pending_jump = Some((root, post));
        self.apply_pending_jump(cx);
    }

    /// Ctrl/Cmd+Shift+G in a thread: its newest message of the user's.
    fn go_to_my_last_reply(&mut self, cx: &mut Context<Self>) {
        let Some(RightPaneContent::Thread(thread)) = &self.content else {
            cx.propagate();
            return;
        };
        let own = |post: &Post| {
            post.mine && post.status == PostStatus::Sent && post.kind == PostKind::Regular
        };
        let row = match thread.replies.iter().rposition(own) {
            Some(index) => index + THREAD_HEAD,
            None if own(&thread.root) => 0,
            None => {
                cx.emit(RightPaneEvent::Notice(t!("notice-no-own-reply")));
                return;
            }
        };
        self.flash_row(row, cx);
    }

    /// Ctrl/Cmd+Alt+U in a thread: back to its "New messages" line.
    fn jump_to_new_replies(&mut self, cx: &mut Context<Self>) {
        let Some(RightPaneContent::Thread(thread)) = &self.content else {
            cx.propagate();
            return;
        };
        match new_replies_row(thread) {
            Some(row) => {
                self.list
                    .update(cx, |list, cx| list.scroll_to_item(row, cx));
                self.notify_thread(cx);
            }
            None => cx.emit(RightPaneEvent::Notice(t!("notice-no-new-replies"))),
        }
    }

    /// The post at the top of the thread, and how far into it the pane is
    /// scrolled; none at the end, which the thread keeps to by itself.
    fn reading_place(&self, cx: &App) -> Option<(SharedString, gpui_kit::Pixels)> {
        let list = self.list.read(cx);
        let top = list.logical_scroll_top();
        if list.is_following_tail() || top.item_ix >= list.item_count() {
            return None;
        }
        let post = self.row_post(top.item_ix)?;
        Some((post.id.clone(), top.offset_in_item))
    }

    /// Scrolls the thread back to a [`Self::reading_place`]. Sync shows a
    /// long thread whole from the cache, then from the oldest reply the
    /// server's first page has: the list is another one, and the reader
    /// stays where they were.
    fn back_to_place(
        &mut self,
        (post, offset): (SharedString, gpui_kit::Pixels),
        cx: &mut Context<Self>,
    ) {
        let Some(RightPaneContent::Thread(thread)) = &self.content else {
            return;
        };
        let row = if thread.root.id == post {
            Some(0)
        } else {
            thread
                .replies
                .iter()
                .position(|reply| reply.id == post)
                .map(|index| index + THREAD_HEAD)
        };
        let Some(item_ix) = row else {
            return self.scroll_to_new_replies(cx);
        };
        self.list.update(cx, |list, cx| {
            list.scroll_to_offset(
                gpui_kit::ListOffset {
                    item_ix,
                    offset_in_item: offset,
                },
                cx,
            )
        });
    }

    /// A thread opens at its "New messages" line, as a channel does, unless
    /// it is set to open at the newest message (#1773).
    pub fn scroll_to_new_replies(&mut self, cx: &mut Context<Self>) {
        let Some(RightPaneContent::Thread(thread)) = &self.content else {
            return;
        };
        let at_end = SettingsStore::try_global(cx).is_some_and(|store| {
            let settings = store.read(cx).get();
            settings
                .opens_at_newest(&thread.channel_id)
                .unwrap_or(settings.open_at_newest)
        });
        if let Some(row) = new_replies_row(thread).filter(|_| !at_end) {
            self.list
                .update(cx, |list, cx| list.scroll_to_item(row, cx));
        }
    }

    /// Scrolls to thread row `row` and highlights its message a moment,
    /// as a permalink does.
    fn flash_row(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(post) = self.row_post(row).map(|post| post.id.clone()) else {
            return;
        };
        self.list
            .update(cx, |list, cx| list.scroll_to_item(row, cx));
        self.permalink = Some(post);
        self._permalink_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(4))
                .await;
            this.update(cx, |this, cx| {
                this.permalink = None;
                this.notify_thread(cx);
            })
            .ok();
        }));
        self.notify_thread(cx);
    }

    fn apply_pending_jump(&mut self, cx: &mut Context<Self>) {
        let Some((root, post)) = self.pending_jump.clone() else {
            return;
        };
        let Some(RightPaneContent::Thread(thread)) = &self.content else {
            return;
        };
        if thread.root.id != root {
            return;
        }
        let row = if thread.root.id == post {
            Some(0)
        } else {
            thread
                .replies
                .iter()
                .position(|reply| reply.id == post)
                .map(|index| index + THREAD_HEAD)
        };
        let Some(row) = row else {
            return;
        };
        self.pending_jump = None;
        self.flash_row(row, cx);
    }

    /// Makes the pane a pop-out window's content (#222).
    pub fn set_popped_out(&mut self, popped_out: bool, cx: &mut Context<Self>) {
        self.popped_out = popped_out;
        cx.notify();
    }

    /// The post a notification opened the thread at, while it is tinted.
    pub fn permalink(&self) -> Option<&SharedString> {
        self.permalink.as_ref()
    }

    /// Asks for the replies before the oldest loaded one when the row
    /// above the replies shows and nothing stops it.
    fn request_older(&mut self, cx: &mut Context<Self>) {
        let Some(RightPaneContent::Thread(thread)) = &self.content else {
            return;
        };
        // Offline the page could only fail: the row waits instead (#163).
        if !thread.older || thread.failed_older || self.loading_older || self.offline {
            return;
        }
        self.loading_older = true;
        cx.emit(RightPaneEvent::LoadOlderReplies(thread.root.id.clone()));
        // This runs while the list lays out the row, so the remeasure
        // waits until the list has let go of its state.
        let view = cx.entity().downgrade();
        cx.defer(move |cx| {
            view.update(cx, |this, cx| {
                this.list.update(cx, |list, cx| {
                    list.remeasure_items(THREAD_HEAD - 1..THREAD_HEAD, cx)
                });
                this.notify_thread(cx);
            })
            .ok();
        });
    }

    /// The row between the divider and the replies: nothing once every
    /// reply is loaded, otherwise the older page's progress.
    fn older_row(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let Some(RightPaneContent::Thread(thread)) = &self.content else {
            return div().into_any_element();
        };
        if !thread.older {
            return div().into_any_element();
        }
        let row = div()
            .flex()
            .items_center()
            .justify_center()
            .gap(theme.space(2.))
            .px(theme.space(4.))
            .py(theme.space(3.))
            .text_size(theme.text(12.))
            .text_color(theme.colors.muted_foreground)
            .debug_selector(|| "right-pane.older".into());
        if self.offline && !self.loading_older {
            // Not a spinner that never ends: what is cached shows, and the
            // rest when the connection is back (#163).
            row.child(
                lucide(LucideIcon::WifiOff)
                    .size(theme.space(3.5))
                    .text_color(theme.colors.muted_foreground),
            )
            .child(t!("pane-older-offline"))
            .into_any_element()
        } else if thread.failed_older {
            row.child(t!("pane-older-failed"))
                .child(
                    div()
                        .debug_selector(|| "right-pane.older.retry".into())
                        .child(
                            Button::new("right-pane.older.retry")
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Sm)
                                .label(t!("pane-older-retry"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(RightPaneContent::Thread(thread)) =
                                        &mut this.content
                                    {
                                        std::rc::Rc::make_mut(thread).failed_older = false;
                                    }
                                    this.request_older(cx);
                                })),
                        ),
                )
                .into_any_element()
        } else {
            row.child(
                Spinner::new("right-pane.older.spinner")
                    .label(t!("pane-older-loading"))
                    .size(gpui_kit::px(14.)),
            )
            .child(t!("pane-older-loading-text"))
            .into_any_element()
        }
    }

    /// Rows of the thread transcript: the root, the divider, then replies.
    fn thread_rows(&self) -> usize {
        match &self.content {
            Some(RightPaneContent::Thread(thread)) => thread.replies.len() + THREAD_HEAD,
            _ => 0,
        }
    }

    fn select_row(&mut self, index: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.selection = index;
        if index.is_none() {
            self.composer
                .update(cx, |composer, cx| composer.focus(window, cx));
        }
        self.notify_thread(cx);
    }

    /// The post on thread row `row`: the root, or a reply after the
    /// divider.
    fn row_post(&self, row: usize) -> Option<&Post> {
        let Some(RightPaneContent::Thread(thread)) = &self.content else {
            return None;
        };
        match row {
            0 => Some(&thread.root),
            row => thread.replies.get(row.checked_sub(THREAD_HEAD)?),
        }
    }

    /// Single keys on the selected row, as in the channel (#107): R
    /// replies, E edits and Delete removes the user's own reply, P pins, S
    /// saves, U marks unread, F forwards, T follows the thread, C copies
    /// the text, L the link and Q quotes it in the reply box.
    fn selection_key(
        &mut self,
        keystroke: &gpui_kit::Keystroke,
        selected: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let modifiers = keystroke.modifiers;
        if modifiers.control || modifiers.platform || modifiers.alt {
            return false;
        }
        let Some(row) = selected else {
            return false;
        };
        let Some(post) = self.row_post(row).cloned() else {
            return false;
        };
        let own = post.mine && post.kind == PostKind::Regular;
        let sent = post.status == PostStatus::Sent;
        let id = post.id.clone();
        match keystroke.key.as_str() {
            // Shift+R pops the thread out, as on a channel message.
            "r" | "R" if modifiers.shift => match &self.content {
                Some(RightPaneContent::Thread(thread)) => {
                    cx.emit(RightPaneEvent::PopOut(thread.root.id.clone()))
                }
                _ => return false,
            },
            "u" | "U" if modifiers.shift => self.read_up_to(&id, cx),
            "r" => self.select_row(None, window, cx),
            "e" if own
                && ((sent && crate::channel::editable_now(&post, cx))
                    || waiting_to_send(&post, self.away)) =>
            {
                self.selection = None;
                self.start_edit(id, window, cx);
            }
            "delete" | "backspace"
                if crate::channel::deletable(
                    &post,
                    self.away,
                    self.menu_place(&post, cx).delete_others,
                ) =>
            {
                self.ask_discard(id, window, cx)
            }
            "p" if sent => cx.emit(RightPaneEvent::SetPinned {
                post: id,
                pinned: !post.pinned,
            }),
            "s" if sent => cx.emit(RightPaneEvent::SetSaved {
                post: id,
                saved: !post.saved,
            }),
            "u" if sent => cx.emit(RightPaneEvent::MarkUnread(id)),
            "f" if sent => cx.emit(RightPaneEvent::Forward(id)),
            "t" => self.toggle_follow(cx),
            "c" => {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(post.body.to_string()))
            }
            "l" if sent => cx.emit(RightPaneEvent::CopyLink(id)),
            "w" => {
                let Some(RightPaneContent::Thread(thread)) = &self.content else {
                    return false;
                };
                let channel = thread.channel_id.clone();
                match crate::nudges::toggle_default(&post, &channel, cx) {
                    Some(false) => cx.emit(RightPaneEvent::Notice(t!("nudge-cancelled"))),
                    Some(true) => {}
                    None => return false,
                }
            }
            "o" => match crate::channel::first_web_link(&post, cx) {
                Some(url) => cx.emit(RightPaneEvent::OpenLink(url)),
                None => return false,
            },
            "h" if crate::channel::hideable(&post) => crate::hidden_users::hide_post(&id, true, cx),
            "q" if self.may_quote() && crate::channel::quotable(&post) => {
                self.selection = None;
                self.quote(&id, window, cx);
            }
            _ if self.picking.is_none() && crate::pointer_menu::is_menu_key(keystroke) => {
                let at = crate::pointer_menu::at_row(self.selected_at, cx);
                post_menu::open(self, &post, Vec::new(), false, at, window, cx);
            }
            _ => return false,
        }
        self.notify_thread(cx);
        true
    }

    /// Selects the newest reply, or the root when there is none.
    fn select_newest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.thread_rows();
        if rows == 0 {
            return;
        }
        self.selection = Some(if rows > THREAD_HEAD { rows - 1 } else { 0 });
        window.focus(&self.thread_focus, cx);
        self.notify_thread(cx);
    }

    /// Links in this thread (#1623): the links in its root and loaded
    /// replies, as the channel's Links dialog (#1621) lists them.
    fn open_links(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(RightPaneContent::Thread(thread)) = &self.content else {
            return;
        };
        let posts: Vec<Post> = std::iter::once(thread.root.clone())
            .chain(thread.replies.iter().cloned())
            .collect();
        let found = crate::channel::links_dialog::links(&posts, cx);
        if found.is_empty() {
            cx.emit(RightPaneEvent::Notice(t!("chan-links-none")));
            return;
        }
        // Earlier replies not loaded yet are not searched: say so.
        let placeholder = if thread.older {
            t!("pane-links-placeholder-older")
        } else {
            t!("pane-links-placeholder")
        };
        self.links_dialog
            .update(cx, |dialog, cx| dialog.open(found, placeholder, window, cx));
    }

    /// "Select messages" from a thread post's menu (#1617), as in the
    /// channel (#1499): picking starts with that post, and a click on a
    /// row picks or unpicks it.
    fn start_picking(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.picking = Some(vec![id]);
        self.selection = None;
        // The reply box goes while picking: Escape needs focus in the pane.
        window.focus(&self.thread_focus, cx);
        self.list.update(cx, |list, cx| list.remeasure(cx));
        self.notify_thread(cx);
    }

    /// "Select from here to newest", as in the channel (#2026): that post
    /// and every one shown below it.
    fn start_picking_to_newest(
        &mut self,
        id: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let only = self.thread_person().map(|(person, _)| person.clone());
        let picked: Vec<_> = match &self.content {
            Some(RightPaneContent::Thread(thread)) => std::iter::once(&thread.root)
                .chain(thread.replies.iter())
                .skip_while(|post| post.id != id)
                .filter(|post| post.kind == PostKind::Regular)
                .filter(|post| {
                    post.id == id || only.as_ref().is_none_or(|only| *only == post.author_id)
                })
                .map(|post| post.id.clone())
                .collect(),
            _ => Vec::new(),
        };
        self.start_picking(id, window, cx);
        if !picked.is_empty() {
            self.picking = Some(picked);
        }
    }

    fn toggle_picked(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        let Some(picked) = self.picking.as_mut() else {
            return;
        };
        match picked.iter().position(|picked| picked == id) {
            Some(index) => {
                picked.remove(index);
            }
            None => picked.push(id.clone()),
        }
        self.list.update(cx, |list, cx| list.remeasure(cx));
        self.notify_thread(cx);
    }

    fn stop_picking(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.picking = None;
        self.list.update(cx, |list, cx| list.remeasure(cx));
        self.composer
            .update(cx, |composer, cx| composer.focus(window, cx));
        self.notify_thread(cx);
    }

    /// The thread's picked posts, root first, in thread order.
    fn picked_posts(&self) -> Vec<&Post> {
        let (Some(picked), Some(RightPaneContent::Thread(thread))) =
            (self.picking.as_ref(), &self.content)
        else {
            return Vec::new();
        };
        std::iter::once(&thread.root)
            .chain(thread.replies.iter())
            .filter(|post| picked.contains(&post.id))
            .collect()
    }

    fn copy_picked_links(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let links: Vec<(SharedString, String)> = self
            .picked_posts()
            .into_iter()
            .filter(|post| post.status == PostStatus::Sent)
            .map(|post| (post.id.clone(), plain_text(&post.body)))
            .collect();
        if links.is_empty() {
            return;
        }
        cx.emit(RightPaneEvent::CopyTitledLinks(links));
        self.stop_picking(window, cx);
    }

    /// Saves every picked reply not saved yet (#1627), as the channel's
    /// bar does (#1618).
    fn save_picked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ids: Vec<SharedString> = self
            .picked_posts()
            .into_iter()
            .filter(|post| {
                !post.saved
                    && post.status == PostStatus::Sent
                    && !matches!(post.kind, PostKind::System { .. })
            })
            .map(|post| post.id.clone())
            .collect();
        for id in &ids {
            cx.emit(RightPaneEvent::SetSaved {
                post: id.clone(),
                saved: true,
            });
        }
        cx.emit(RightPaneEvent::Notice(t!(
            "notice-saved-picked",
            count = ids.len()
        )));
        self.stop_picking(window, cx);
    }

    /// Saves the picked messages as a Markdown file (#1831).
    fn save_picked_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(not(target_family = "wasm"))]
        {
            let posts: Vec<Post> = self.picked_posts().into_iter().cloned().collect();
            let saved = crate::channel::save_picked_file(&posts, cx);
            cx.spawn(async move |this, cx| {
                if let Some(notice) = saved.await {
                    this.update(cx, |_, cx| cx.emit(RightPaneEvent::Notice(notice)))
                        .ok();
                }
            })
            .detach();
        }
        self.stop_picking(window, cx);
    }

    fn copy_picked(&mut self, markdown: bool, window: &mut Window, cx: &mut Context<Self>) {
        let posts: Vec<Post> = self.picked_posts().into_iter().cloned().collect();
        let ids: Vec<SharedString> = posts.iter().map(|post| post.id.clone()).collect();
        let text = crate::channel::picked_text(&posts, &ids, markdown, cx);
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
        self.stop_picking(window, cx);
    }

    /// Quotes every picked message into the reply box, each with who
    /// wrote it and when, for one reply to several messages.
    fn quote_picked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let quotes: Vec<String> = self
            .picked_posts()
            .into_iter()
            .filter(|post| crate::channel::quotable(post))
            .map(|post| crate::channel::QuoteCopy::new(post, cx).text(None))
            .collect();
        if quotes.is_empty() {
            return;
        }
        let quotes = format!("{}\n\n", quotes.join("\n\n"));
        let existing = self.composer.read(cx).value(cx).to_string();
        let lead = match existing.as_str() {
            text if text.trim().is_empty() || text.ends_with("\n\n") => "",
            text if text.ends_with('\n') => "\n",
            _ => "\n\n",
        };
        // Cut short, a quote would misquote: say so and keep the draft.
        // The server counts characters, not bytes.
        let length = existing.chars().count() + lead.chars().count() + quotes.chars().count();
        if length > crate::channel::DEFAULT_MAX_POST_SIZE {
            cx.emit(RightPaneEvent::Notice(t!("notice-quote-too-long")));
            return;
        }
        self.stop_picking(window, cx);
        self.composer.update(cx, |composer, cx| {
            let end = existing.len();
            composer.set_selection(end..end, cx);
            composer.insert(format!("{lead}{quotes}"), window, cx);
            composer.focus(window, cx);
        });
    }

    /// The bar in place of the reply box while picking messages.
    fn picking_bar(&self, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        let count = self.picking.as_ref()?.len();
        let theme = UiTheme::read(cx).clone();
        Some(
            div()
                .id("right-pane.picking")
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .mb_3()
                .rounded_lg()
                .border_1()
                .border_color(theme.colors.border)
                .bg(theme.colors.background)
                .child(
                    div()
                        .flex_1()
                        .type_style(style::BODY, &theme)
                        .text_color(theme.colors.foreground)
                        .child(t!("chan-picked", count = count)),
                )
                .child(
                    Button::new("right-pane.picking.quote")
                        .size(ButtonSize::Sm)
                        .disabled(count == 0)
                        .label(t!("chan-quote"))
                        .on_click(cx.listener(|this, _, window, cx| this.quote_picked(window, cx))),
                )
                .child(
                    Button::new("right-pane.picking.save")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .disabled(count == 0)
                        .label(t!("chan-save"))
                        .on_click(cx.listener(|this, _, window, cx| this.save_picked(window, cx))),
                )
                .child(
                    Button::new("right-pane.picking.copy-links")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .disabled(count == 0)
                        .label(t!("chan-copy-links"))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.copy_picked_links(window, cx)),
                        ),
                )
                .when(cfg!(not(target_family = "wasm")), |bar| {
                    bar.child(
                        Button::new("right-pane.picking.save-file")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .disabled(count == 0)
                            .label(t!("chan-save-picked-file"))
                            .on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.save_picked_file(window, cx)
                                }),
                            ),
                    )
                })
                .child(
                    Button::new("right-pane.picking.copy")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .disabled(count == 0)
                        .label(t!("chan-copy-text"))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.copy_picked(false, window, cx)),
                        ),
                )
                .child(
                    Button::new("right-pane.picking.copy-markdown")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .disabled(count == 0)
                        .label(t!("chan-copy-markdown"))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.copy_picked(true, window, cx)),
                        ),
                )
                .child(
                    Button::new("right-pane.picking.cancel")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .label(t!("chan-cancel"))
                        .on_click(cx.listener(|this, _, window, cx| this.stop_picking(window, cx))),
                )
                .into_any_element(),
        )
    }

    /// Selects the row showing `id`.
    /// Selects `id`'s row for the menu about to open on it, unless the
    /// press is closing that menu; [`Self::selection_before_menu`] comes
    /// back when the menu closes.
    fn select_for_menu(&mut self, id: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        if crate::pointer_menu::closes(&self.menu, id, window, cx) {
            return;
        }
        if self.selection_before_menu.is_none() {
            self.selection_before_menu = Some(self.selection);
        }
        self.select_post(id, window, cx);
    }

    fn select_post(&mut self, id: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let Some(RightPaneContent::Thread(thread)) = &self.content else {
            return;
        };
        let row = if thread.root.id == *id {
            Some(0)
        } else {
            thread
                .replies
                .iter()
                .position(|post| post.id == *id)
                .map(|index| index + THREAD_HEAD)
        };
        if row.is_some() {
            self.selection = row;
            window.focus(&self.thread_focus, cx);
            self.notify_thread(cx);
        }
    }

    /// "Send, remind me if no reply" for the reply box (#1603).
    pub(super) fn send_and_remind_items(
        &self,
        heading: bool,
        cx: &mut Context<Self>,
    ) -> Vec<MenuItem> {
        let view = cx.entity().downgrade();
        let mut items =
            crate::nudges::send_menu_items("right-pane", heading, move |due, window, cx| {
                view.update(cx, |this, cx| {
                    this.remind_next = Some(due);
                    let text = this.composer.read(cx).value(cx);
                    this.reply(text, window, cx)
                })
                .ok();
            });
        let open = match &self.content {
            Some(RightPaneContent::Thread(thread)) => thread.closed.is_none(),
            _ => false,
        };
        if open {
            let view = cx.entity().downgrade();
            items.push(MenuItem::separator());
            items.push(
                MenuItem::new("right-pane.send.to-channel", t!("pane-reply-to-channel")).on_click(
                    move |_, window, cx| {
                        view.update(cx, |this, cx| {
                            this.to_channel_next = true;
                            let text = this.composer.read(cx).value(cx);
                            this.reply(text, window, cx)
                        })
                        .ok();
                    },
                ),
            );
        }
        items
    }

    /// Opens the shared menu at the pointer with `items`, or closes it
    /// when that press found it open for `target` (see
    /// [`crate::pointer_menu`]).
    pub(super) fn open_menu(
        &mut self,
        target: impl Into<SharedString>,
        items: Vec<MenuItem>,
        at: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        crate::pointer_menu::open_at(&self.menu, target, items, at, window, cx);
    }

    /// Opens the picker for `target` (a post to react to, or the reply).
    fn open_picker(&mut self, target: Option<SharedString>, cx: &mut Context<Self>) {
        if target.is_some() && crate::priority::Features::read(cx).no_emoji_picker {
            return;
        }
        self.picker.update(cx, crate::emoji::prepare_picker);
        self.picker_target = target;
        self.picker_at = None;
        self.picker_edits = false;
        self.picker_open = true;
        cx.notify();
    }

    fn close_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.picker_open {
            self.gifs.update(cx, |gifs, cx| gifs.closed(cx));
            self.picker_open = false;
            self.picker_target = None;
            self.picker_at = None;
            let composer = match self.editing.as_ref() {
                Some(editing) if std::mem::take(&mut self.picker_edits) => &editing.composer,
                _ => &self.composer,
            };
            composer.update(cx, |composer, cx| composer.focus(window, cx));
            cx.notify();
        }
    }

    /// The reaction picker of a post, open beside the button that asked
    /// for it; a picker opened from the keyboard uses the composer's.
    fn post_picker(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        let at = self.picker_at.filter(|_| self.picker_open)?;
        let view = cx.entity().downgrade();
        Some(crate::post_row::reaction_picker(
            &self.picker,
            at,
            move |pressed, window, cx| {
                view.update(cx, |this, cx| {
                    this.picker_closed_by = this.picker_target.clone().map(|id| (id, pressed));
                    this.close_picker(window, cx);
                })
                .ok();
            },
            window,
            cx,
        ))
    }

    /// The user's name as sync writes it on their posts, for the rows of
    /// their replies.
    pub fn set_my_name(&mut self, name: SharedString) {
        self.me = name;
    }

    /// The signed-in user's username, from the server.
    pub fn set_me_username(&mut self, username: SharedString, cx: &mut Context<Self>) {
        self.me_username = username;
        self.notify_thread(cx);
    }

    fn pick_emoji(&mut self, name: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let glyph = crate::emoji::glyph(&name).unwrap_or_else(|| format!(":{name}:").into());
        if self.picker_edits {
            crate::emoji::record_pick(&name, cx);
            if let Some(editing) = self.editing.as_ref() {
                editing.composer.update(cx, |composer, cx| {
                    composer.insert(format!("{glyph} "), window, cx);
                });
            }
            self.close_picker(window, cx);
            return;
        }
        match self.picker_target.take() {
            // Reacting counts the pick itself.
            Some(post) => self.toggle_reaction(post, glyph, cx),
            None => {
                crate::emoji::record_pick(&name, cx);
                self.composer.update(cx, |composer, cx| {
                    composer.insert(format!("{glyph} "), window, cx);
                })
            }
        }
        self.close_picker(window, cx);
    }

    /// Puts the whole thread on the clipboard (#1517).
    fn copy_thread(&self, markdown: bool, cx: &mut Context<Self>) {
        let Some(RightPaneContent::Thread(thread)) = &self.content else {
            return;
        };
        let loaded = thread
            .replies
            .iter()
            .filter(|reply| reply.status == PostStatus::Sent)
            .count();
        let unloaded = if thread.older {
            thread.reply_count.saturating_sub(loaded)
        } else {
            0
        };
        let text =
            crate::channel::thread_text(&thread.root, &thread.replies, unloaded, markdown, cx);
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
    }

    /// Saves the whole thread as a Markdown file (#1780).
    #[cfg(not(target_family = "wasm"))]
    fn save_thread(&self, cx: &mut Context<Self>) {
        let Some(RightPaneContent::Thread(thread)) = &self.content else {
            return;
        };
        let loaded = thread
            .replies
            .iter()
            .filter(|reply| reply.status == PostStatus::Sent)
            .count();
        let unloaded = if thread.older {
            thread.reply_count.saturating_sub(loaded)
        } else {
            0
        };
        let text = crate::channel::thread_text(&thread.root, &thread.replies, unloaded, true, cx);
        let saved = crate::channel::save_as("thread.md", text, cx); // i18n-ignore
        cx.spawn(async move |this, cx| {
            let notice = match saved.await {
                None => return,
                Some(Ok(file)) if unloaded > 0 => {
                    t!("pane-save-thread-partial", file = file, count = unloaded)
                }
                Some(Ok(file)) => t!("pane-save-thread-done", file = file),
                Some(Err(())) => t!("pane-save-thread-failed"),
            };
            this.update(cx, |_, cx| cx.emit(RightPaneEvent::Notice(notice)))
                .ok();
        })
        .detach();
    }

    /// What the reply box's own controls do, for the command palette.
    pub fn composer_commands(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<(SharedString, Vec<crate::channel::ChannelCommand>)> {
        if !self.may_quote() {
            return None;
        }
        let editing = self.editing.as_ref().map(|editing| &editing.composer);
        let editing = editing.filter(|editor| {
            gpui_kit::Focusable::focus_handle(editor.read(cx), cx).contains_focused(window, cx)
        });
        let composer = editing.unwrap_or(&self.composer);
        let mut commands = crate::channel::format_bar::commands(composer, cx);
        commands.push(crate::channel::jump_date::insert_command(
            &self.date_dialog,
            composer,
        ));
        if editing.is_none() && crate::saved_replies::editable(cx) {
            commands.extend(crate::menu_commands::record(|| {
                self.saved_replies_items(cx)
            }));
        }
        Some((t!("palette-group-composer"), commands))
    }

    /// The selected message's menu, for the command palette (#1589).
    pub fn selected_commands(
        &self,
        cx: &Context<Self>,
    ) -> Option<(SharedString, Vec<crate::channel::ChannelCommand>)> {
        let row = self.selection?;
        let post = self.row_post(row)?;
        let place = self.menu_place(post, cx);
        let view = cx.entity().downgrade();
        let commands = post_menu::commands(&view, post, &place, cx);
        Some((t!("palette-group-message"), commands))
    }

    /// The header as the window's top edge where this pane has a part in
    /// the chrome (`crate::chrome`).
    fn chromed_header(
        &self,
        window: &mut Window,
        title: SharedString,
        subtitle: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let header = self.header(title, subtitle, cx);
        crate::chrome::frame("pane.header", self.chrome, header, window, cx)
    }

    /// Opens the thread under a listed root, remembering the listing for
    /// the thread's Back button.
    fn open_listed_thread(&mut self, root: SharedString, cx: &mut Context<Self>) {
        self.back = self.content.clone().map(|content| (root.clone(), content));
        cx.emit(RightPaneEvent::OpenThread(root));
    }

    /// Back from a thread to the listing it was opened from.
    fn go_back(&mut self, cx: &mut Context<Self>) {
        if let Some((_, listing)) = self.back.take() {
            self.set_content(Some(listing), cx);
            cx.emit(RightPaneEvent::Back);
        }
    }

    /// Whether the pane shows in the channel's place.
    pub fn set_expanded(&mut self, expanded: bool, cx: &mut Context<Self>) {
        if self.expanded != expanded {
            self.expanded = expanded;
            cx.notify();
        }
    }

    /// Gives the pane its part in the window's chrome.
    pub fn set_chrome(&mut self, chrome: crate::chrome::PaneChrome, cx: &mut Context<Self>) {
        if self.chrome != chrome {
            self.chrome = chrome;
            cx.notify();
        }
    }

    fn header(
        &self,
        title: SharedString,
        subtitle: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let muted = theme.colors.muted_foreground;
        // A thread can move to its own window, unless it is in one (#222).
        let thread_root = match &self.content {
            _ if gpui_kit::is_mobile() => None,
            Some(RightPaneContent::Thread(thread)) if !self.popped_out => {
                Some(thread.root.id.clone())
            }
            _ => None,
        };
        let place_jump = match &self.content {
            Some(RightPaneContent::Thread(thread)) if !self.popped_out => {
                Some((thread.channel_id.clone(), thread.root.id.clone()))
            }
            _ => None,
        };
        let listing = match &self.content {
            _ if self.popped_out || gpui_kit::is_mobile() => None,
            Some(content) => content.popped_listing(),
            None => None,
        };
        let has_back = self.back.is_some()
            && matches!(&self.content, Some(RightPaneContent::Thread(_)) | None);
        // Named for where it goes, as Mattermost's "Back to search results".
        let back_label = match self.back.as_ref().map(|(_, listing)| listing) {
            Some(RightPaneContent::Search(_)) => t!("pane-back-search"),
            Some(RightPaneContent::Saved(_)) => t!("pane-back-saved"),
            Some(RightPaneContent::Pinned { .. }) => t!("pane-back-pinned"),
            Some(RightPaneContent::Mentions(_)) => t!("pane-back-mentions"),
            Some(RightPaneContent::ChannelFiles { .. }) => t!("pane-back-files"),
            _ => t!("pane-back"),
        };
        let action = |id: &'static str, label: SharedString, glyph: LucideIcon| {
            Button::new(id)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::IconSm)
                .aria_label(label)
                .child(
                    lucide(glyph)
                        .size(scaled(&theme, metrics::ICON))
                        .text_color(muted),
                )
        };
        div()
            .flex_shrink_0()
            .h(scaled(&theme, metrics::HEADER_HEIGHT))
            .pl(theme.space(4.))
            .pr(theme.space(2.))
            .flex()
            .items_center()
            .justify_between()
            .gap(theme.space(2.))
            .border_b(style::hairline())
            .border_color(theme.colors.border)
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(theme.space(2.))
                    .min_w_0()
                    .when(has_back, |row| {
                        row.child(style::tipped(
                            "right-pane.back.tip",
                            back_label.clone(),
                            action("right-pane.back", back_label.clone(), LucideIcon::ArrowLeft)
                                .ml(-theme.space(2.))
                                .on_click(cx.listener(|this, _, _, cx| this.go_back(cx))),
                        ))
                    })
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .type_style(style::TITLE, &theme)
                            .text_color(theme.colors.foreground)
                            .child(title),
                    )
                    .children(subtitle.map(|text| {
                        div()
                            .id("right-pane.place")
                            .min_w_0()
                            // The place gives up its room before the title.
                            .flex_shrink(style::YIELD_FIRST)
                            .truncate()
                            .type_style(style::META, &theme)
                            .text_color(muted)
                            .child(text)
                            // A thread's channel goes to the thread in it,
                            // as Mattermost's thread header does.
                            .when_some(place_jump, |place, (channel, post)| {
                                // A link in the header: a press that wobbles
                                // stays its click, not the start of a window
                                // drag.
                                crate::ui::theme::primitives::press::claim(place)
                                    .cursor_pointer()
                                    .hover(|style| style.underline())
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        cx.emit(RightPaneEvent::Jump {
                                            channel: channel.clone(),
                                            post: post.clone(),
                                        })
                                    }))
                            })
                    })),
            )
            .child(
                crate::chrome::exclude_from_drag(div())
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .gap(theme.space(0.5))
                    .when_some(thread_root, |row, root| {
                        row.child(style::tipped(
                            "right-pane.pop-out.tip",
                            actions::tooltip_text(&t!("pane-open-in-window"), "Open in new window"),
                            action(
                                "right-pane.pop-out",
                                t!("pane-open-in-window"),
                                LucideIcon::SquareArrowUpRightExit,
                            )
                            .on_click(cx.listener(
                                move |_, _, _, cx| cx.emit(RightPaneEvent::PopOut(root.clone())),
                            )),
                        ))
                    })
                    .when_some(listing, |row, listing| {
                        row.child(style::tipped(
                            "right-pane.pop-out-listing.tip",
                            t!("pane-open-in-window"),
                            action(
                                "right-pane.pop-out-listing",
                                t!("pane-open-in-window"),
                                LucideIcon::SquareArrowUpRightExit,
                            )
                            .on_click(cx.listener(
                                move |_, _, _, cx| cx.emit(RightPaneEvent::PopOutListing(listing)),
                            )),
                        ))
                    })
                    // A compact thread already fills the pane. Only
                    // explicitly expanded panes can collapse to a split.
                    .when(
                        !self.popped_out
                            && !gpui_kit::is_mobile()
                            && (!self.chrome.leading || self.expanded),
                        |row| {
                            let (label, glyph) = if self.expanded {
                                (t!("pane-collapse"), LucideIcon::Minimize2)
                            } else {
                                (t!("pane-expand"), LucideIcon::Maximize2)
                            };
                            row.child(style::tipped(
                                "right-pane.expand.tip",
                                actions::tooltip_text(
                                    &label,
                                    "Expand right pane", // i18n-ignore: a keymap row
                                ),
                                action("right-pane.expand", label, glyph).on_click(
                                    cx.listener(|_, _, _, cx| {
                                        cx.emit(RightPaneEvent::ToggleExpand)
                                    }),
                                ),
                            ))
                        },
                    )
                    .child(style::tipped(
                        "right-pane.close.tip",
                        actions::tooltip_text(&t!("pane-close"), "Close right pane"),
                        action("right-pane.close", t!("pane-close"), LucideIcon::X)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(RightPaneEvent::Close))),
                    )),
            )
    }

    /// Who is typing a reply in the open thread.
    pub fn set_typing(&mut self, names: Vec<SharedString>, cx: &mut Context<Self>) {
        if self.typing != names {
            self.typing = names;
            cx.notify();
        }
    }

    /// The people who wrote in the open thread (#1847), the user too.
    fn thread_people(&self) -> impl Iterator<Item = &UserProfile> {
        let people: &[UserProfile] = match &self.content {
            Some(RightPaneContent::Thread(thread)) => &thread.people,
            _ => &[],
        };
        people.iter()
    }

    /// Keeps the people whose presence the thread's avatars show.
    /// Suggestions for the reply composer's triggers, as in the channel's;
    /// the server's matches stand in for the thread's people.
    fn reply_suggestions(&self, trigger: char, query: &str, cx: &App) -> Vec<ComposerSuggestion> {
        // The thread's own people come first, under their own heading
        // (#1847): the one a reply names is nearly always among them.
        let in_thread: Vec<&UserProfile> = self
            .thread_people()
            .filter(|profile| !profile.own)
            .collect();
        let mut found = crate::channel::composer_suggestions(
            trigger,
            query,
            in_thread.iter().copied(),
            &self.people,
            &self.directory,
            &crate::channel::OtherChannels::read(cx),
            true,
            crate::user_groups::UserGroups::read(cx),
            &crate::emoji::frequent(cx),
            &crate::emoji::custom_names(cx),
            Some(&crate::channel::SuggestClock::now(cx)),
        );
        if trigger != '@' {
            return found;
        }
        for suggestion in &mut found {
            let in_this_thread = suggestion.value.strip_prefix('@').is_some_and(|username| {
                in_thread
                    .iter()
                    .any(|profile| profile.username.as_ref() == username)
            });
            if in_this_thread {
                suggestion.section = Some(t!("chan-suggest-thread"));
            }
        }
        crate::channel::with_mention_lists(
            found,
            query,
            &crate::settings::SettingsStore::global(cx)
                .read(cx)
                .get()
                .mention_lists,
            crate::user_groups::UserGroups::read(cx),
        )
    }

    /// Takes the server's matches for `term` and, while the reply composer
    /// still asks for it, shows them.
    pub fn set_suggested(
        &mut self,
        term: String,
        people: Vec<UserProfile>,
        cx: &mut Context<Self>,
    ) {
        if self.authors.answer(&term, people.clone()) {
            for person in &people {
                if !self
                    .hints
                    .people
                    .iter()
                    .any(|(handle, ..)| *handle == person.username)
                {
                    self.hints.people.push((
                        person.username.clone(),
                        person.display_name.clone(),
                        person.user_id.clone(),
                    ));
                }
            }
            self.hints.people.sort();
            let query = self.search.read(cx).value().to_string();
            self.suggestions = suggestions(&query, &self.hints);
            self.suggestion_at = None;
            cx.notify();
        }
        if self.people.answer(&term, people) {
            let suggestions = self.reply_suggestions('@', &term, cx);
            self.composer
                .update(cx, |composer, cx| composer.set_suggestions(suggestions, cx));
        }
    }

    /// The channels `~` can complete in a reply.
    pub fn set_directory(&mut self, rows: std::sync::Arc<[crate::sidebar::ChannelRow]>) {
        self.directory = rows;
    }

    /// Shows `profile` in place of the same person's, once their custom
    /// attributes loaded.
    pub fn refresh_profile(&mut self, profile: UserProfile, cx: &mut Context<Self>) {
        if let Some(RightPaneContent::Profile(shown)) = &mut self.content
            && shown.user_id == profile.user_id
            && *shown != profile
        {
            *shown = profile;
            self.notify_thread(cx);
        }
    }

    pub fn set_profiles(&mut self, profiles: Vec<UserProfile>, cx: &mut Context<Self>) {
        if self.profiles != profiles {
            self.profiles = profiles.clone();
            self.notify_thread(cx);
        }
        self.mutate_info(|channel| channel.profiles = profiles, cx);
    }

    /// The open channel's admins, once its full member list loaded (#208).
    pub fn set_admins(&mut self, admins: Vec<SharedString>, cx: &mut Context<Self>) {
        // Admins come with the full member list alone.
        self.mutate_info(
            |channel| {
                channel.admins = admins;
                channel.members_loaded = true;
            },
            cx,
        );
    }

    /// A post's avatar, with the author's presence dot when the author is
    /// a known person (#135), and in the author's profile card when their
    /// profile is: resting on it opens the card, a click pins it, as in
    /// the channel.
    fn avatar(
        view: &gpui_kit::WeakEntity<Self>,
        id: &str,
        post: &Post,
        presence: Option<Presence>,
        initial: String,
        profile: Option<(UserProfile, usize)>,
        cx: &mut App,
    ) -> gpui_kit::AnyElement {
        if let Some(webhook) = &post.webhook {
            let id = format!("thread.{id}.avatar").into();
            return crate::webhooks::avatar(id, webhook, &post.author, cx);
        }
        let avatar = crate::avatars::with_picture(
            Avatar::new(gpui_kit::ElementId::Name(
                format!("thread.{id}.avatar").into(),
            ))
            .size(AvatarSize::Default)
            .initials(initial),
            &post.author_id,
            cx,
        );
        let presence = style::transcript_presence(presence);
        let avatar = match presence {
            Some(presence) => style::with_presence(
                avatar.aria_label(post.author.clone()),
                32.,
                Some(presence),
                UiTheme::read(cx).colors.background,
                cx,
            )
            .into_any_element(),
            None => avatar.aria_label(post.author.clone()).into_any_element(),
        };
        let Some((profile, card)) = profile else {
            return avatar;
        };
        let label = match presence {
            Some(presence) => style::presence_name(&post.author, presence),
            None => post.author.clone(),
        };
        Self::profile_popover(view, id, "avatar", card, label, avatar, profile)
    }

    /// The author's name as a trigger for the same profile card as the
    /// avatar, reachable with Tab, as in the channel (#212); the row's
    /// tag, status emoji and AI mark follow it. `None` keeps the row's
    /// plain name: a webhook's, or an author nobody knows.
    fn author_name(
        view: &gpui_kit::WeakEntity<Self>,
        id: &str,
        post: &Post,
        profile: Option<(UserProfile, usize)>,
        cx: &mut App,
    ) -> Option<gpui_kit::AnyElement> {
        if post.webhook.is_some() {
            return None;
        }
        let (profile, card) = profile?;
        let name = post.author.clone();
        let popover = Self::profile_popover(
            view,
            id,
            "author",
            card,
            name.clone(),
            div().child(name),
            profile.clone(),
        );
        let tag = post.tag.or(profile.tag);
        let status = post_row::author_status(Self::PREFIX, post, cx);
        if tag.is_none() && status.is_none() && post.ai_generated.is_none() {
            return Some(popover);
        }
        Some(
            div()
                .flex()
                .items_center()
                .gap(UiTheme::read(cx).space(1.5))
                .child(popover)
                .children(status)
                .children(tag.map(|tag| crate::profile::author_tag(tag, cx)))
                .children(
                    post.ai_generated
                        .clone()
                        .map(|tip| crate::profile::ai_mark(tip, cx)),
                )
                .into_any_element(),
        )
    }

    fn post_row(
        view: &gpui_kit::WeakEntity<Self>,
        post: &Post,
        root: bool,
        highlight: MessageHighlight,
        ((away, settling), editor, menus, in_thread, image_width): (
            (bool, bool),
            Option<&crate::post_row::EditBox>,
            Option<&crate::interactive::Menus>,
            bool,
            f32,
        ),
        // Presence and time zone (#135), and the profile whose card the
        // avatar and name open: given for the pane's thread alone, so the
        // listings' rows keep their plain avatars.
        author: (Author, Option<(UserProfile, usize)>),
        cx: &mut App,
    ) -> impl IntoElement + use<> {
        let (author, profile) = author;
        let (presence, zone) = author.unzip();
        let (presence, zone) = (presence.flatten(), zone.flatten());
        let theme = UiTheme::read(cx).clone();
        let id = post.id.clone();
        let initial = post.author.to_string();
        // The thread's posts get the hover toolbar, as in the channel
        // (#620). Listings' don't: their posts are not the pane's thread.
        // Both show cards when given menus.
        let collapsed = SettingsStore::global(cx)
            .read(cx)
            .get()
            .previews_collapsed(&id, None);
        let picking = in_thread
            && view
                .upgrade()
                .is_some_and(|pane| pane.read(cx).picking.is_some());
        let row = post_message(
            view,
            post,
            RowParts {
                away,
                highlight,
                continuation: post.continues && !root,
                avatar: Self::avatar(view, &id, post, presence, initial, profile.clone(), cx),
                author: Self::author_name(view, &id, post, profile, cx),
                editor,
                above_body: None,
                embeds: menus.map(|menus| (menus, collapsed)),
                reactable: in_thread
                    && post.status == PostStatus::Sent
                    && view.upgrade().is_none_or(|pane| pane.read(cx).may_react()),
                image_width,
                author_zone: zone.as_deref(),
                settling,
            },
            cx,
        )
        // The hover toolbar is built only for the hovered or selected row
        // (#674). A phone uses a long press instead.
        // No toolbar while picking messages: a click picks (#1617).
        .when(in_thread && !picking && !gpui_kit::is_mobile(), |row| {
            let (view, post) = (view.clone(), post.clone());
            row.actions_with(move |_, cx| Self::hover_actions(&view, &post, cx))
        })
        // Alt+click marks the message unread, as in the channel (#1004);
        // while picking messages, a click picks (#1617).
        .when(
            in_thread && post.status == PostStatus::Sent && editor.is_none(),
            |row| {
                let (view, unread) = (view.clone(), id.clone());
                row.on_click(move |event, _, cx| {
                    if view
                        .upgrade()
                        .is_some_and(|pane| pane.read(cx).picking.is_some())
                    {
                        view.update(cx, |this, cx| this.toggle_picked(&unread, cx))
                            .ok();
                    } else if event.modifiers().alt {
                        view.update(cx, |_, cx| {
                            cx.emit(RightPaneEvent::MarkUnread(unread.clone()))
                        })
                        .ok();
                    }
                })
            },
        )
        .px(theme.space(4.));
        // Right-click selects the row and opens its menu (design-42).
        // Menus are built when they open, not for every row on every frame
        // (#674).
        let menu_post = std::rc::Rc::new(post.clone());
        let at_view = view.clone();
        let menu_view = view.clone();
        let selector = format!("thread.{id}");
        div()
            .debug_selector(move || selector.clone())
            .when(highlight == MessageHighlight::Selected, |row| {
                // Where a key opens its menu ([`Self::selection_key`]).
                row.on_prepaint(move |bounds, window, cx| {
                    let shown = bounds.intersect(&window.content_mask().bounds);
                    at_view.update(cx, |this, _| this.selected_at = shown).ok();
                })
            })
            // On release, after a link under the pointer has had the
            // chance to open its own menu instead (#757).
            .on_mouse_up(
                gpui_kit::MouseButton::Right,
                move |event: &gpui_kit::MouseUpEvent, window, cx| {
                    menu_view
                        .update(cx, |this, cx| {
                            if this.picking.is_none() {
                                this.select_for_menu(&menu_post.id, window, cx);
                                let first = Vec::new();
                                let at = event.position;
                                post_menu::open(this, &menu_post, first, false, at, window, cx);
                            }
                        })
                        .ok();
                },
            )
            .child(row)
    }

    fn replies_divider(
        view: &gpui_kit::WeakEntity<Self>,
        thread: &ThreadModel,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let view = view.clone();
        // Older replies may not be loaded yet; the server's count holds.
        let count = thread.reply_count.max(thread.replies.len());
        let label = t!("pane-replies", count = count);
        let files = thread_files(thread).len();
        let dismissed = waiting_dismissed(&thread.root.id, cx);
        let waiting = (!thread.waiting_on.is_empty() && !dismissed).then(|| {
            let names: Vec<String> = thread
                .waiting_on
                .iter()
                .map(|name| format!("@{name}"))
                .collect();
            div()
                .id("right-pane.waiting-on")
                .px(theme.space(4.))
                .pt(theme.space(2.))
                .flex()
                .items_center()
                .gap(theme.space(1.5))
                .type_style(style::META, &theme)
                .text_color(theme.colors.muted_foreground)
                .child(
                    lucide(LucideIcon::Hourglass)
                        .size(theme.space(3.5))
                        .text_color(theme.colors.muted_foreground),
                )
                .child(t!("pane-waiting-on", names = names.join(", ")))
                // The next step: ask them again, by name, where a reply
                // can be written.
                .when(thread.closed.is_none(), |line| {
                    let view = view.clone();
                    let mentions = names.join(" ");
                    let button = Button::new("right-pane.ask-again")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Xs)
                        .label(t!("pane-ask-again"))
                        .aria_label(t!("pane-ask-again-label", names = names.join(", ")))
                        .on_click(move |_, window, cx| {
                            view.update(cx, |this, cx| this.append_to_reply(&mentions, window, cx))
                                .ok();
                        });
                    line.child(button)
                })
                // An FYI mention ("thanks @ada") waits on nobody: the
                // line can go for this thread.
                .child({
                    let (view, root) = (view.clone(), thread.root.id.clone());
                    Button::new("right-pane.waiting-dismiss")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::IconSm)
                        .aria_label(t!("pane-waiting-dismiss-label", names = names.join(", ")))
                        .child(
                            lucide(LucideIcon::X)
                                .size(theme.space(3.5))
                                .text_color(theme.colors.muted_foreground),
                        )
                        .on_click(move |_, _, cx| {
                            set_waiting_shown(&root, false, cx);
                            // A mis-click can be undone (#1624).
                            view.update(cx, |_, cx| {
                                cx.emit(RightPaneEvent::WaitingPutAway(root.clone()))
                            })
                            .ok();
                        })
                })
        });
        div().flex().flex_col().children(waiting).child(
            div()
                .flex()
                .items_center()
                .gap(theme.space(3.))
                .px(theme.space(4.))
                .py(theme.space(2.))
                .child(
                    div()
                        .type_style(style::META, &theme)
                        .text_color(theme.colors.muted_foreground)
                        .child(label),
                )
                .child(div().flex_1().h(style::hairline()).bg(theme.colors.border))
                .when(files > 0, |row| {
                    use crate::ui::tooltip::AnchoredTooltip as _;
                    let (view, root) = (view.clone(), thread.root.id.clone());
                    let tip = t!("pane-thread-files-count", count = files);
                    row.child(
                        Button::new("right-pane.thread-files")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Xs)
                            .aria_label(tip.clone())
                            .child(
                                lucide(LucideIcon::Paperclip)
                                    .size(scaled(&theme, metrics::ICON_SMALL))
                                    .text_color(theme.colors.muted_foreground),
                            )
                            .label(files.to_string())
                            .on_click(move |_, _, cx| {
                                let root = root.clone();
                                view.update(cx, |this, cx| this.show_thread_files(Some(root), cx))
                                    .ok();
                            })
                            .anchored_tooltip(move |_, cx| {
                                crate::ui::tooltip::text_tooltip(tip.clone(), cx)
                            }),
                    )
                })
                .when(thread.following, |row| {
                    use crate::ui::tooltip::AnchoredTooltip as _;
                    let root = thread.root.id.to_string();
                    let muted = SettingsStore::try_global(cx)
                        .is_some_and(|store| store.read(cx).get().muted_threads.contains(&root));
                    let label = if muted {
                        t!("pane-thread-unmute")
                    } else {
                        t!("pane-thread-mute")
                    };
                    let tip = label.clone();
                    row.child(
                        Button::new("right-pane.thread-mute")
                            .variant(if muted {
                                ButtonVariant::Secondary
                            } else {
                                ButtonVariant::Ghost
                            })
                            .size(ButtonSize::IconSm)
                            .aria_label(label)
                            .child(
                                lucide(if muted {
                                    LucideIcon::BellOff
                                } else {
                                    LucideIcon::Bell
                                })
                                .size(scaled(&theme, metrics::ICON_SMALL))
                                .text_color(theme.colors.muted_foreground),
                            )
                            .on_click(move |_, _, cx| {
                                if let Some(store) = SettingsStore::try_global(cx) {
                                    let root = root.clone();
                                    store.update(cx, |store, cx| {
                                        store.update(cx, |settings| {
                                            settings.mute_thread(&root, !muted)
                                        })
                                    });
                                }
                            })
                            .anchored_tooltip(move |_, cx| {
                                crate::ui::tooltip::text_tooltip(tip.clone(), cx)
                            }),
                    )
                })
                .child(
                    Button::new("right-pane.follow")
                        .variant(if thread.following {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Outline
                        })
                        .size(ButtonSize::Xs)
                        .label(if thread.following {
                            t!("pane-following")
                        } else {
                            t!("pane-follow")
                        })
                        .on_click(move |_, _, cx| {
                            view.update(cx, |this, cx| this.toggle_follow(cx)).ok();
                        }),
                ),
        )
    }

    /// Narrows the open thread to one person's replies, by user id and
    /// name, or shows every reply again (#1735). The rows stay, so
    /// selection and find keep their places; the others draw nothing.
    fn set_thread_only(
        &mut self,
        person: Option<(SharedString, SharedString)>,
        cx: &mut Context<Self>,
    ) {
        let Some(RightPaneContent::Thread(thread)) = &self.content else {
            return;
        };
        let only = person.map(|(id, name)| (thread.root.id.clone(), id, name));
        if self.thread_only == only {
            return;
        }
        self.thread_only = only;
        if let Some(row) = self.selection
            && row >= THREAD_HEAD
            && !self
                .row_post(row)
                .is_some_and(|post| self.shows_reply(post))
        {
            self.selection = None;
        }
        self.list.update(cx, |list, cx| list.remeasure(cx));
        self.notify_thread(cx);
    }

    /// The person the open thread is narrowed to, by user id and name.
    fn thread_person(&self) -> Option<(&SharedString, &SharedString)> {
        let Some(RightPaneContent::Thread(thread)) = &self.content else {
            return None;
        };
        self.thread_only
            .as_ref()
            .filter(|(root, _, _)| *root == thread.root.id)
            .map(|(_, id, name)| (id, name))
    }

    fn shows_reply(&self, reply: &Post) -> bool {
        self.thread_person()
            .is_none_or(|(id, _)| *id == reply.author_id)
    }

    /// "Only Grace's replies ✕" over a narrowed thread (#1735), and a
    /// word when older replies aren't loaded, so the list may be partial.
    fn thread_only_chip(
        &self,
        thread: &ThreadModel,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let (_, name) = self.thread_person()?;
        let theme = UiTheme::read(cx).clone();
        let count = thread
            .replies
            .iter()
            .filter(|reply| self.shows_reply(reply))
            .count();
        Some(
            div()
                .px(theme.space(4.))
                .pb(theme.space(1.))
                .flex()
                .items_center()
                .gap(theme.space(1.))
                .child(
                    div()
                        .type_style(style::META, &theme)
                        .text_color(theme.colors.muted_foreground)
                        .child(t!(
                            "pane-thread-only",
                            name = name.to_string(),
                            count = count
                        ))
                        .when(thread.older, |line| {
                            line.child(SharedString::from(format!(
                                " · {}",
                                t!("pane-thread-only-partial")
                            )))
                        }),
                )
                .child(
                    Button::new("right-pane.thread-only.clear")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::IconSm)
                        .aria_label(t!("pane-thread-only-clear"))
                        .child(
                            lucide(LucideIcon::X)
                                .size(scaled(&theme, metrics::ICON_SMALL))
                                .text_color(theme.colors.muted_foreground),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.set_thread_only(None, cx))),
                ),
        )
    }

    /// Shows the thread's files in place of its conversation, or the
    /// conversation again (#1723).
    fn show_thread_files(&mut self, root: Option<SharedString>, cx: &mut Context<Self>) {
        if self.thread_files != root {
            self.thread_files = root;
            self.notify_thread(cx);
        }
    }

    /// Above a thread's files: how many, and the way back to the thread.
    fn thread_files_bar(
        &self,
        thread: &ThreadModel,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let files = thread_files(thread);
        let count = files.len();
        let ids: Vec<SharedString> = files.iter().map(|found| found.file.id.clone()).collect();
        div()
            .flex_shrink_0()
            .px(theme.space(2.))
            .py(theme.space(1.))
            .flex()
            .items_center()
            .justify_between()
            .gap(theme.space(2.))
            .child(
                Button::new("right-pane.thread-files.back")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .child(
                        lucide(LucideIcon::ArrowLeft)
                            .size(scaled(&theme, metrics::ICON_SMALL))
                            .text_color(theme.colors.muted_foreground),
                    )
                    .label(t!("pane-back-thread"))
                    .on_click(cx.listener(|this, _, _, cx| this.show_thread_files(None, cx))),
            )
            .child(
                div()
                    .pr(theme.space(2.))
                    .type_style(style::META, &theme)
                    .text_color(theme.colors.muted_foreground)
                    .child(t!("pane-thread-files-count", count = count)),
            )
            // Every file of the loaded thread, quietly (#1823).
            .when(count > 1, |bar| {
                bar.child(
                    Button::new("right-pane.thread-files.download-all")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .label(t!("pane-thread-files-download"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            for file in crate::post_row::quiet_downloads(&ids, cx) {
                                this.open_post_file(file, cx);
                            }
                        })),
                )
            })
    }

    fn thread_transcript_body(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let Some(RightPaneContent::Thread(thread)) = &self.content else {
            return div().into_any_element();
        };
        let top = self.list.read(cx).logical_scroll_top();
        let at = (top.item_ix, top.offset_in_item);
        if self
            .link_scroll_top
            .replace(Some(at))
            .is_some_and(|before| before != at)
        {
            crate::link_status::scrolled(&self.link_status, cx);
        }
        let theme = UiTheme::read(cx).clone();
        let model = std::rc::Rc::clone(thread);
        let view = cx.entity().downgrade();
        let selection = self.selection;
        let permalink = self.permalink.clone();
        let picking = self.picking.clone();
        let highlight = move |index: usize, post: &Post| {
            if let Some(picked) = &picking {
                if picked.contains(&post.id) {
                    MessageHighlight::Selected
                } else {
                    MessageHighlight::None
                }
            } else if selection == Some(index) {
                MessageHighlight::Selected
            } else if permalink.as_ref() == Some(&post.id) {
                MessageHighlight::Permalink
            } else {
                MessageHighlight::None
            }
        };
        let away = self.away;
        let slow_through = self.send_grace.slow_through();
        let editing = self.editing.as_ref().map(|editing| {
            (
                editing.post.clone(),
                crate::post_row::EditBox {
                    composer: editing.composer.clone(),
                    heading: editing.heading.clone(),
                    date: self.date_dialog.clone(),
                    cap: self.composer_cap,
                    removed: editing.removed.clone(),
                    added: editing.added.uploads().to_vec(),
                },
            )
        });
        let menus = self.action_menus.clone();
        let image_width = self.inline_image_width(cx);
        let only = self.thread_person().map(|(id, _)| id.clone());
        let only_rows = only.clone();
        let selectable_model = std::rc::Rc::clone(&model);
        MessageList::new(
            "right-pane.thread",
            &self.list,
            move |index, _, cx| match index {
                0 => Self::post_row(
                    &view,
                    &model.root,
                    true,
                    highlight(0, &model.root),
                    (
                        (away, false),
                        editor_on(editing.as_ref(), &model.root),
                        Some(&menus.borrow()),
                        true,
                        image_width,
                    ),
                    (
                        Self::author_in(&view, &model.root.author, cx),
                        Self::author_profile(&view, &model.root, cx),
                    ),
                    cx,
                )
                .into_any_element(),
                // A closed thread with nothing in it, as after its root
                // was deleted, has no count or Follow to offer.
                1 if model.closed.is_some()
                    && model.replies.is_empty()
                    && model.reply_count == 0 =>
                {
                    div().into_any_element()
                }
                1 => Self::replies_divider(&view, &model, cx).into_any_element(),
                2 => view
                    .update(cx, |this, cx| {
                        this.request_older(cx);
                        this.older_row(cx).into_any_element()
                    })
                    .unwrap_or_else(|_| div().into_any_element()),
                index => match model.replies.get(index - THREAD_HEAD) {
                    Some(reply) if only_rows.as_ref().is_some_and(|id| *id != reply.author_id) => {
                        div().into_any_element()
                    }
                    Some(reply) => {
                        let row = Self::post_row(
                            &view,
                            reply,
                            false,
                            highlight(index, reply),
                            (
                                (away, crate::post_row::settling(reply, away, slow_through)),
                                editor_on(editing.as_ref(), reply),
                                Some(&menus.borrow()),
                                true,
                                image_width,
                            ),
                            (
                                Self::author_in(&view, &reply.author, cx),
                                Self::author_profile(&view, reply, cx),
                            ),
                            cx,
                        );
                        if model.new_from.as_ref() == Some(&reply.id) {
                            div()
                                .child(new_messages_divider(
                                    "thread-new-messages",
                                    crate::t!("chan-new-messages"),
                                    cx,
                                ))
                                .child(row)
                                .into_any_element()
                        } else {
                            row.into_any_element()
                        }
                    }
                    None => div().into_any_element(),
                },
            },
        )
        .size_full()
        .pt(theme.space(2.))
        .track_focus(&self.thread_focus)
        .selected(self.selection)
        .selectable(move |index, _| {
            index == 0
                || (index >= THREAD_HEAD
                    && selectable_model
                        .replies
                        .get(index - THREAD_HEAD)
                        .is_some_and(|reply| only.as_ref().is_none_or(|id| *id == reply.author_id)))
        })
        .on_select({
            let view = cx.entity().downgrade();
            move |&index, window, cx| {
                view.update(cx, |this, cx| this.select_row(index, window, cx))
                    .ok();
            }
        })
        .on_key({
            let view = cx.entity().downgrade();
            move |event, selected, window, cx| {
                view.update(cx, |this, cx| {
                    this.selection_key(&event.keystroke, selected, window, cx)
                })
                .unwrap_or(false)
            }
        })
        .into_any_element()
    }

    fn thread(
        &mut self,
        thread: &std::rc::Rc<ThreadModel>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let thread_gen = self.thread_gen;
        let transcript = self
            .thread_transcript
            .get_or_insert_with(|| {
                let pane = cx.entity();
                cx.new(|cx| ThreadTranscript::new(pane, thread_gen, cx))
            })
            .clone()
            .cached(gpui_kit::StyleRefinement::default().size_full());
        let send_on = SettingsStore::global(cx).read(cx).get().send_on;
        let send = Button::new("right-pane.send")
            .variant(ButtonVariant::Default)
            .size(ButtonSize::IconSm)
            .aria_label(t!("pane-reply"))
            .disabled(self.tray.gate(self.draft_len > 0) != SendGate::Now)
            .on_click(cx.listener(|this, _, window, cx| {
                let text = this.composer.read(cx).value(cx);
                this.reply(text, window, cx)
            }))
            .child(if self.tray.is_queued() {
                Spinner::new("right-pane.send.spinner")
                    .color(theme.colors.primary_foreground)
                    .into_any_element()
            } else {
                lucide(LucideIcon::SendHorizontal)
                    .size(scaled(&theme, metrics::ICON))
                    .text_color(theme.colors.primary_foreground)
                    .into_any_element()
            });
        let chips: Vec<Attachment> = self
            .tray
            .uploads()
            .iter()
            .map(|upload| self.upload_chip(upload, cx))
            .collect();
        let tray = crate::attachments::upload_tray("right-pane", &self.tray, chips, cx);
        // Files dropped anywhere on the thread go into the reply (#150).
        let overlay = crate::attachments::drop_overlay(
            "right-pane.drop",
            crate::attachments::drop_title(&thread.channel_name, thread.direct),
            t!("pane-drop"),
            crate::attachments::preview_drop(),
            cx,
        );
        let emoji = crate::channel::composer_emoji(
            &self.picker,
            &self.gifs,
            self.picker_target.is_some(),
            self.picker_open && self.picker_at.is_none(),
            cx.listener(|this, open: &bool, window, cx| {
                if *open {
                    this.open_picker(None, cx);
                } else {
                    this.close_picker(window, cx);
                }
            }),
            cx,
        );
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.add_sources(paths.paths().iter().cloned().map(UploadSource::Path), cx)
            }))
            .children(crate::find_bar::bar(self, "pane", cx))
            .child(crate::channel::transcript_area(
                div()
                    .size_full()
                    .relative()
                    .child(self.link_status.read(cx).area())
                    .child(transcript),
                self.picker_open && self.picker_at.is_none(),
            ))
            .map(|pane| match (self.picking_bar(cx), &thread.closed) {
                (Some(bar), _) => pane
                    .child(div().px(theme.space(4.)).pt(theme.space(1.)).child(bar))
                    .child(
                        crate::channel::typing_line(&self.typing, cx)
                            .relative()
                            .child(crate::link_status::over_line(
                                &self.link_status,
                                theme.space(4.),
                                cx,
                            )),
                    ),
                // An archived channel, or a deactivated person's direct
                // message, takes no replies: a note stands in for the
                // composer, as in the channel.
                (None, Some(note)) => pane.child(closed_note(note.clone(), &theme)).child(
                    crate::channel::typing_line(&self.typing, cx)
                        .relative()
                        .child(crate::link_status::over_line(
                            &self.link_status,
                            theme.space(4.),
                            cx,
                        )),
                ),
                (None, None) => pane.child(
                    div()
                        .flex_shrink_0()
                        // The reply box is a composer as the channel's is:
                        // its shortcuts in `actions::bindings()` reach it,
                        // and Up in it empty edits the user's latest reply.
                        .key_context(self.composer_context(window, cx))
                        .on_action(
                            cx.listener(|this, _: &actions::EditLastMessage, window, cx| {
                                if let Some(id) = this.last_own_reply() {
                                    this.start_edit(id, window, cx);
                                }
                            }),
                        )
                        .on_action(cx.listener(|this, _: &actions::UndoEdit, window, cx| {
                            let Some(post) = crate::edit_undo::offered_post(cx).filter(|post| {
                                this.draft_len == 0 && this.thread_post(post).is_some()
                            }) else {
                                return;
                            };
                            window.defer(cx, move |_, cx| crate::edit_undo::undo(&post, cx));
                        }))
                        .on_action(cx.listener(|this, _: &UploadFiles, window, cx| {
                            this.choose_files(window, cx)
                        }))
                        .on_action(cx.listener(|this, _: &actions::TogglePreview, _, cx| {
                            this.previewing = !this.previewing;
                            cx.notify();
                        }))
                        .on_action(
                            cx.listener(|this, _: &actions::PastePlainText, window, cx| {
                                crate::channel::format_bar::paste_plain(&this.composer, window, cx)
                            }),
                        )
                        .on_action(cx.listener(|this, _: &actions::PasteAsQuote, window, cx| {
                            crate::channel::format_bar::paste_quote(&this.composer, window, cx)
                        }))
                        .on_action(cx.listener(
                            |this, _: &actions::ToggleEmojiPicker, window, cx| {
                                let features = crate::priority::Features::read(cx);
                                if features.no_emoji_picker && !features.gifs {
                                    return;
                                }
                                if this.picker_open {
                                    this.close_picker(window, cx);
                                } else {
                                    this.open_picker(None, cx);
                                }
                            },
                        ))
                        .on_action(cx.listener(
                            |this, _: &actions::PreviousSentMessage, window, cx| {
                                this.sent_message_key(true, window, cx)
                            },
                        ))
                        .on_action(
                            cx.listener(|this, _: &actions::NextSentMessage, window, cx| {
                                this.sent_message_key(false, window, cx)
                            }),
                        )
                        .on_action(|_: &actions::ToggleFormatting, _, cx| {
                            crate::channel::composer_box::toggle_format_bar(cx)
                        })
                        .px(theme.space(4.))
                        .pt(theme.space(1.))
                        .children(self.scheduled_hint(cx))
                        .children(self.link.preview(
                            "right-pane.link-preview",
                            cx,
                            cx.listener(|this, _, _, cx| {
                                this.link.remove();
                                cx.notify();
                            }),
                            cx.listener(|this, _, window, cx| {
                                if let Some((range, titled)) = this.link.titled() {
                                    crate::channel::format_bar::replace_range(
                                        &this.composer,
                                        range,
                                        titled,
                                        window,
                                        cx,
                                    );
                                    this.composer
                                        .update(cx, |composer, cx| composer.focus(window, cx));
                                }
                            }),
                        ))
                        .children(tray)
                        .children(crate::channel::format_bar::preview_box(
                            "right-pane.preview",
                            self.composer_cap,
                            self.previewing,
                            &self.composer,
                            cx,
                        ))
                        .children(crate::slash::error_line(
                            "right-pane.command-error",
                            self.slash.error(),
                            cx,
                        ))
                        .children(
                            crate::edit_undo::offered_post(cx)
                                .filter(|post| self.thread_post(post).is_some())
                                .map(|_| crate::edit_undo::status("right-pane.edit-undo")),
                        )
                        .child(
                            crate::channel::composer_box::ComposerBox::new(
                                "right-pane",
                                &self.composer,
                                self.composer_cap,
                            )
                            .tools(crate::channel::format_bar::format_tools(
                                &self.composer,
                                &self.heading_menu,
                                &self.date_dialog,
                            ))
                            .tools([
                                {
                                    let view = cx.entity().downgrade();
                                    crate::channel::composer_box::Tool::in_menu(
                                        crate::channel::composer_box::Section::Message,
                                        move |cx| view.upgrade()?.read(cx).saved_replies_row(cx),
                                    )
                                },
                                crate::channel::composer_box::preview_tool(self.previewing),
                                crate::channel::composer_box::help_tool(),
                            ])
                            .attach(
                                cx.listener(|this, _, window, cx| this.choose_files(window, cx)),
                            )
                            .trailing(emoji)
                            .trailing(self.schedule_button(cx))
                            .trailing(Some(
                                style::tipped(
                                    "right-pane.send.tip",
                                    actions::send_tooltip(&t!("pane-reply"), send_on),
                                    send,
                                )
                                // Right-click: send and remind me if no reply.
                                .on_mouse_down(
                                    gpui_kit::MouseButton::Right,
                                    cx.listener(
                                        |this, event: &gpui_kit::MouseDownEvent, window, cx| {
                                            if this.draft_len == 0 {
                                                return;
                                            }
                                            let items = this.send_and_remind_items(true, cx);
                                            this.open_menu(
                                                "composer.send",
                                                items,
                                                event.position,
                                                window,
                                                cx,
                                            );
                                        },
                                    ),
                                ),
                            )),
                        )
                        .child(
                            crate::channel::composer_footer(&self.typing, Vec::new(), cx)
                                .px_0()
                                .relative()
                                .child(crate::link_status::over_line(
                                    &self.link_status,
                                    gpui_kit::px(0.),
                                    cx,
                                )),
                        ),
                ),
            })
            .children(overlay)
    }

    /// Whether the reply's preview is drawn: on, over a reply with text.
    pub(crate) fn previewed_for_tests(&self, cx: &App) -> bool {
        self.previewing && !self.composer.read(cx).value(cx).is_empty()
    }

    /// Nothing open: one line on how to get a thread here.
    fn empty(cx: &App) -> impl IntoElement + use<> {
        style::centered_empty(
            LucideIcon::MessageSquareReply,
            t!("pane-no-thread"),
            t!("pane-no-thread-detail"),
            cx,
        )
    }

    /// The search's message results: a count, then the listing.
    fn search_messages(
        &self,
        body: gpui_kit::Div,
        model: &SearchModel,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let theme = UiTheme::read(cx).clone();
        let hide_muted = SettingsStore::try_global(cx)
            .is_some_and(|store| store.read(cx).get().search_hide_muted);
        let (mut shown, hidden) = without_muted(&model.results, &model.muted, hide_muted);
        let mut channels = result_channels(&shown);
        for (id, name, _) in &mut channels {
            if let Some(plain) = model.channel_names.get(id) {
                *name = crate::user_notes::own_name(id, plain.clone(), cx);
            }
        }
        let total = shown.len();
        channels.truncate(SEARCH_CHANNEL_CHIPS);
        // A channel picked before muted ones were hidden may be gone.
        let narrowed = self
            .search_channel
            .clone()
            .filter(|id| channels.iter().any(|(channel, _, _)| channel == id));
        if let Some(channel) = &narrowed {
            shown.retain(|item| &item.channel_id == channel);
        }
        let before_with = shown.len();
        let with = self.search_with;
        shown.retain(|item| with.keeps(&item.post));
        if with.oldest {
            shown.sort_by_key(|item| item.post.created_ms);
        }
        if with.per_thread {
            one_per_thread(&mut shown);
        }
        let hidden_by_with = before_with - shown.len();
        let in_muted = model
            .results
            .iter()
            .filter(|item| model.muted.contains(&item.channel_id))
            .count();
        body.when(
            !model.results.is_empty() && model.files.is_empty(),
            |body| {
                // Both exports use the visible results in the same order.
                // Parse and format the link titles only when Copy is chosen.
                let saved = Rc::new(SavedResults {
                    query: model.query.clone(),
                    found: model.results.len(),
                    results: shown
                        .iter()
                        .map(|item| SavedResult {
                            post_id: item.post.id.clone(),
                            author: item.post.author.clone(),
                            channel: model
                                .channel_names
                                .get(&item.channel_id)
                                .unwrap_or(&item.channel_name)
                                .clone(),
                            created_ms: item.post.created_ms,
                            body: item.post.body.clone(),
                        })
                        .collect(),
                });
                let copy = saved.clone();
                body.child(
                    div()
                        .px(theme.space(4.))
                        .pt(theme.space(2.))
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .justify_between()
                        .gap(theme.space(2.))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .type_style(style::META, &theme)
                                .text_color(theme.colors.muted_foreground)
                                .child(t!(
                                    "pane-search-count",
                                    count = shown.len(),
                                    query = model.query.to_string(),
                                )),
                        )
                        .when(!shown.is_empty(), |row| {
                            row.child(
                                div()
                                    .flex()
                                    .flex_shrink_0()
                                    .items_center()
                                    .when(cfg!(not(target_family = "wasm")), |buttons| {
                                        buttons.child(
                                            Button::new("right-pane.search.save")
                                                .variant(ButtonVariant::Ghost)
                                                .size(ButtonSize::Xs)
                                                .label(t!("pane-search-save"))
                                                .aria_label(t!(
                                                    "pane-search-save-detail",
                                                    count = saved.results.len()
                                                ))
                                                .on_click(cx.listener(move |_, _, _, cx| {
                                                    cx.emit(RightPaneEvent::SaveResults(
                                                        (*saved).clone(),
                                                    ))
                                                })),
                                        )
                                    })
                                    .child(
                                        Button::new("right-pane.search.copy")
                                            .variant(ButtonVariant::Ghost)
                                            .size(ButtonSize::Xs)
                                            .flex_shrink_0()
                                            .label(t!("pane-search-copy"))
                                            .aria_label(t!(
                                                "pane-search-copy-detail",
                                                count = copy.results.len()
                                            ))
                                            .on_click(cx.listener(move |_, _, _, cx| {
                                                let links = copy
                                                    .results
                                                    .iter()
                                                    .map(|item| {
                                                        let text = plain_text(&item.body)
                                                            .split_whitespace()
                                                            .collect::<Vec<_>>()
                                                            .join(" ");
                                                        (
                                                            item.post_id.clone(),
                                                            t!(
                                                                "pane-search-copy-line",
                                                                author = item.author.to_string(),
                                                                channel = item.channel.to_string(),
                                                                text = text
                                                            )
                                                            .to_string(),
                                                        )
                                                    })
                                                    .collect();
                                                cx.emit(RightPaneEvent::CopyTitledLinks(links))
                                            })),
                                    ),
                            )
                        }),
                )
            },
        )
        .when(self.filters_open && in_muted > 0, |body| {
            body.child(
                div()
                    .px(theme.space(4.))
                    .pt(theme.space(2.))
                    .flex()
                    .items_center()
                    .gap(theme.space(2.))
                    .child(
                        crate::ui::checkbox::Checkbox::new("right-pane.search.hide-muted")
                            .checked(hide_muted)
                            .aria_label(t!("pane-search-hide-muted", count = in_muted))
                            .on_change(|&next, _, cx| {
                                if let Some(store) = SettingsStore::try_global(cx) {
                                    store.update(cx, |store, cx| {
                                        store.update(cx, |settings| {
                                            settings.search_hide_muted = next
                                        })
                                    });
                                }
                            }),
                    )
                    .child(
                        div()
                            .type_style(style::META, &theme)
                            .text_color(theme.colors.muted_foreground)
                            .child(t!("pane-search-hide-muted", count = in_muted)),
                    ),
            )
        })
        .when(self.filters_open && channels.len() > 1, |body| {
            let handle = narrowed.as_ref().and_then(|id| {
                let handle = model.channel_handles.get(id)?.clone();
                let name = channels
                    .iter()
                    .find(|(channel, _, _)| channel == id)
                    .map(|(_, name, _)| name.clone())?;
                Some((handle, name))
            });
            body.child(self.channel_chips(&channels, total, narrowed.as_ref(), handle, cx))
        })
        .when(self.filters_open && !model.results.is_empty(), |body| {
            body.child(self.with_chips(hidden_by_with, model.more, cx))
        })
        .child(self.listing(
            "right-pane.search",
            &shown,
            if hidden > 0 {
                (
                    LucideIcon::BellOff,
                    t!("pane-search-all-muted"),
                    t!("pane-search-all-muted-detail"),
                )
            } else {
                (
                    LucideIcon::SearchX,
                    t!("pane-search-nothing"),
                    t!("pane-search-nothing-detail"),
                )
            },
            model.more.then_some(model.loading_more),
            cx,
        ))
    }

    /// One button per channel the loaded results are in, with its count,
    /// to narrow them to that channel; All widens them again (#1665).
    fn channel_chips(
        &self,
        channels: &[(SharedString, SharedString, usize)],
        total: usize,
        narrowed: Option<&SharedString>,
        handle: Option<(SharedString, SharedString)>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let chip = |id: SharedString,
                    label: SharedString,
                    picked: bool,
                    channel: Option<SharedString>,
                    cx: &mut Context<Self>| {
            Button::new(gpui_kit::ElementId::Name(id))
                .variant(if picked {
                    ButtonVariant::Secondary
                } else {
                    ButtonVariant::Ghost
                })
                .size(ButtonSize::Sm)
                .label(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.search_channel = channel.clone();
                    cx.notify();
                }))
        };
        let mut row = div()
            .px(theme.space(4.))
            .pt(theme.space(2.))
            .flex()
            .flex_wrap()
            .gap(theme.space(1.))
            .child(chip(
                "right-pane.search.channel.all".into(),
                t!("pane-search-all-channels", count = total),
                narrowed.is_none(),
                None,
                cx,
            ));
        for (id, name, count) in channels {
            row = row.child(chip(
                format!("right-pane.search.channel.{id}").into(),
                t!(
                    "pane-search-in-channel",
                    channel = name.to_string(),
                    count = *count
                ),
                narrowed == Some(id),
                Some(id.clone()),
                cx,
            ));
        }
        // The picked channel can be left out instead (#1841): the search
        // runs again with `-in:` it.
        if let Some((handle, name)) = handle {
            row = row.child(
                Button::new("right-pane.search.channel.leave-out")
                    .variant(ButtonVariant::Outline)
                    .size(ButtonSize::Sm)
                    .label(t!("pane-search-leave-out", channel = name.to_string()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.search_without(format!("-in:{handle}"), window, cx);
                    })),
            );
        }
        row
    }

    /// Searches again with `term` added, such as `-in:random` (#1841).
    fn search_without(&mut self, term: String, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().trim().to_string();
        if query.split_whitespace().any(|word| word == term) {
            return;
        }
        let query = format!("{query} {term}");
        self.search
            .update(cx, |input, cx| input.set_value(query, window, cx));
        self.search_channel = None;
        self.submit_search(cx);
    }

    /// "With files" and "With links" (#1750): narrow the loaded results,
    /// and say how many that hides.
    fn with_chips(
        &self,
        hidden: usize,
        more: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let with = self.search_with;
        let view = cx.entity().downgrade();
        let chip = |id: &'static str,
                    label: SharedString,
                    glyph: LucideIcon,
                    on: bool,
                    flip: fn(&mut SearchWith)| {
            let view = view.clone();
            crate::ui::toggle::Toggle::new(id)
                .variant(crate::ui::toggle::ToggleVariant::Outline)
                .size(crate::ui::toggle::ToggleSize::Sm)
                .pressed(on)
                .aria_label(label.clone())
                .on_change(move |_, _, cx| {
                    view.update(cx, |this, cx| {
                        flip(&mut this.search_with);
                        this.remember_search_with(cx);
                        cx.notify();
                    })
                    .ok();
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(theme.space(1.5))
                        .child(
                            lucide(glyph)
                                .size(px(14.))
                                .text_color(theme.colors.muted_foreground),
                        )
                        .child(label),
                )
        };
        div()
            .px(theme.space(4.))
            .pt(theme.space(1.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(theme.space(1.))
            .child(chip(
                "right-pane.search.with-files",
                t!("pane-search-with-files"),
                LucideIcon::Paperclip,
                with.files,
                |with| with.files = !with.files,
            ))
            .child(chip(
                "right-pane.search.with-links",
                t!("pane-search-with-links"),
                LucideIcon::Link,
                with.links,
                |with| with.links = !with.links,
            ))
            .child(chip(
                "right-pane.search.oldest",
                t!("pane-search-oldest"),
                LucideIcon::ArrowUpNarrowWide,
                with.oldest,
                |with| with.oldest = !with.oldest,
            ))
            .child(chip(
                "right-pane.search.no-bots",
                t!("pane-search-no-bots"),
                LucideIcon::BotOff,
                with.no_bots,
                |with| with.no_bots = !with.no_bots,
            ))
            .child(chip(
                "right-pane.search.per-thread",
                t!("pane-search-per-thread"),
                LucideIcon::ListCollapse,
                with.per_thread,
                |with| with.per_thread = !with.per_thread,
            ))
            .when(hidden > 0, |row| {
                row.child(
                    div()
                        .pl(theme.space(1.))
                        .type_style(style::META, &theme)
                        .text_color(theme.colors.muted_foreground)
                        .child(t!("pane-search-with-hidden", count = hidden)),
                )
            })
            // Only loaded results turn around: older ones may wait below.
            .when(with.oldest && more, |row| {
                row.child(
                    div()
                        .pl(theme.space(1.))
                        .type_style(style::META, &theme)
                        .text_color(theme.colors.muted_foreground)
                        .child(t!("pane-search-oldest-loaded")),
                )
            })
    }

    /// Messages and Files, with their counts, once a search found files
    /// (#207).
    fn search_tabs(&self, model: &SearchModel, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let view = cx.entity().downgrade();
        let more = if model.more { "+" } else { "" };
        div().px(theme.space(4.)).pt(theme.space(2.)).child(
            crate::ui::tabs::Tabs::new("right-pane.search.tabs")
                .aria_label(t!("pane-search-results"))
                .selected(if self.search_files_tab {
                    "files"
                } else {
                    "messages"
                })
                .item(crate::ui::tabs::Tab::new(
                    "right-pane.search.tabs.messages",
                    "messages",
                    t!(
                        "pane-search-messages-tab",
                        count = model.results.len(),
                        more = more,
                    ),
                ))
                .item(crate::ui::tabs::Tab::new(
                    "right-pane.search.tabs.files",
                    "files",
                    t!("pane-search-files-tab", count = model.files.len()),
                ))
                .on_change(move |value, _, cx| {
                    view.update(cx, |this, cx| {
                        this.search_files_tab = value == "files";
                        cx.notify();
                    })
                    .ok();
                }),
        )
    }

    /// Channel files (#208): loading, empty, or the files under who posted
    /// them and when.
    fn channel_files(
        &self,
        files: Option<&[FoundFile]>,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = UiTheme::read(cx).clone();
        match files {
            None if self.offline => {
                let (title, text) = crate::offline::pane_empty("files");
                style::centered_empty(LucideIcon::WifiOff, title, text, cx).into_any_element()
            }
            None => div()
                .flex_1()
                .px(theme.space(4.))
                .py(theme.space(3.))
                .type_style(style::META, &theme)
                .text_color(theme.colors.muted_foreground)
                .child(t!("pane-loading"))
                .into_any_element(),
            Some([]) => style::centered_empty(
                LucideIcon::Paperclip,
                t!("pane-files-empty"),
                t!("pane-files-empty-detail"),
                cx,
            )
            .into_any_element(),
            Some(files) => div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(self.list_filter_row(cx))
                .child(self.found_files(files, false, cx))
                .into_any_element(),
        }
    }

    /// The files a search found (#207): each under its channel, who posted
    /// it and when, with Jump to its message. An image opens the lightbox
    /// and any other file downloads, as in the transcript.
    /// Channel files leaves out the channel, which its header names.
    fn found_files(
        &self,
        files: &[FoundFile],
        with_channel: bool,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = UiTheme::read(cx).clone();
        let view = cx.entity().downgrade();
        let kind = self
            .file_kind
            .read(cx)
            .value()
            .and_then(|id| FileKind::of_id(id))
            .unwrap_or(FileKind::All);
        let author = self.file_author.clone();
        // Channel files narrow by typed words in the name (#1800); a
        // search has its own words.
        let typed = (!with_channel)
            .then(|| self.list_filter.read(cx).value().trim().to_lowercase())
            .filter(|typed| !typed.is_empty());
        let shown: Vec<&FoundFile> = files
            .iter()
            .filter(|found| kind.matches(&found.file.name))
            .filter(|found| {
                typed
                    .as_ref()
                    .is_none_or(|typed| listed_matches(&found.file.name.to_lowercase(), typed))
            })
            .filter(|found| author.as_ref().is_none_or(|author| found.author == *author))
            .collect();
        let filter = div()
            .px(theme.space(4.))
            .pb(theme.space(1.))
            .flex()
            .items_center()
            .gap(theme.space(2.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .children(author.map(|author| {
                        Button::new("right-pane.files.author")
                            .variant(ButtonVariant::Secondary)
                            .size(ButtonSize::Sm)
                            .aria_label(t!("pane-files-from-clear", name = author.to_string()))
                            .child(t!("pane-files-from", name = author.to_string()))
                            .child(
                                lucide(LucideIcon::X)
                                    .size(px(12.))
                                    .text_color(theme.colors.foreground),
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.file_author = None;
                                cx.notify();
                            }))
                    })),
            )
            .child(div().w(theme.space(44.)).child(
                crate::ui::select::Select::new(&self.file_kind).aria_label(t!("pane-file-kind")),
            ));
        let empty = shown.is_empty().then(|| {
            div()
                .py(theme.space(6.))
                .text_center()
                .type_style(style::UI, &theme)
                .text_color(theme.colors.muted_foreground)
                .child(t!("pane-file-kind-none"))
        });
        let files_key: FilesKey = (
            with_channel,
            self.file_author.clone(),
            typed.as_deref().map(|s| SharedString::from(s.to_owned())),
        );
        let shown_files: std::rc::Rc<Vec<FoundFile>> =
            std::rc::Rc::new(shown.into_iter().cloned().collect());
        if shown_files.is_empty() {
            return div()
                .id("right-pane.search.files")
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .py(theme.space(2.))
                .child(filter.flex_shrink_0())
                .children(empty)
                .into_any_element();
        }
        let files_list = {
            let mut slot = self.files_state.borrow_mut();
            if slot.0 != files_key {
                slot.0 = files_key;
                slot.1.reset(shown_files.len());
            } else {
                fit_list(&slot.1, shown_files.len());
            }
            slot.1.clone()
        };
        let total_files = shown_files.len();
        let bottom_pad = theme.space(2.);
        div()
            .id("right-pane.search.files")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .pt(theme.space(2.))
            .child(filter.flex_shrink_0())
            .child(
                gpui_kit::list(files_list, move |index, _, cx| {
                    let Some(found) = shown_files.get(index) else {
                        return div().into_any_element();
                    };
                    let view = view.clone();
                    let theme = theme.clone();
                    let channel = place_label(&found.channel_name, found.direct).to_string();
                    let (jump_channel, jump_post) =
                        (found.channel_id.clone(), found.post_id.clone());
                    let (jump_view, image_view, file_view) =
                        (view.clone(), view.clone(), view.clone());
                    let image_files = vec![found.file.clone()];
                    let caption: SharedString = format!("{} · {}", found.author, found.day).into();
                    let (author_view, author) = (view.clone(), found.author.clone());
                    div()
                        .pb(theme.space(2.))
                        .mb(theme.space(2.))
                        .border_b(style::hairline())
                        .border_color(theme.colors.border)
                        .child(
                            div()
                                .px(theme.space(4.))
                                .pb(theme.space(1.))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(theme.space(2.))
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap(theme.space(1.))
                                        .type_style(style::META, &theme)
                                        .text_color(theme.colors.muted_foreground)
                                        .when(with_channel, |line| {
                                            line.child(
                                                div().flex_shrink_0().child(format!("{channel} ·")),
                                            )
                                        })
                                        // Their name narrows the list to their
                                        // files (#1790).
                                        .child(
                                            Button::new(gpui_kit::ElementId::Name(
                                                format!(
                                                    "right-pane.search.files.{}.author",
                                                    found.file.id
                                                )
                                                .into(),
                                            ))
                                            .variant(ButtonVariant::Link)
                                            .size(ButtonSize::Xs)
                                            .label(found.author.clone())
                                            .aria_label(t!(
                                                "pane-files-only-from",
                                                name = found.author.to_string()
                                            ))
                                            .on_click(move |_, _, cx| {
                                                let author = author.clone();
                                                author_view
                                                    .update(cx, |this, cx| {
                                                        this.file_author = Some(author);
                                                        cx.notify();
                                                    })
                                                    .ok();
                                            }),
                                        )
                                        .child(
                                            div()
                                                .min_w_0()
                                                .truncate()
                                                .child(format!("· {}", found.day)),
                                        ),
                                )
                                .child(
                                    Button::new(gpui_kit::ElementId::Name(
                                        format!("right-pane.search.files.{}.jump", found.file.id)
                                            .into(),
                                    ))
                                    .variant(ButtonVariant::Link)
                                    .size(ButtonSize::Xs)
                                    .label(t!("pane-jump"))
                                    .on_click(
                                        move |_, _, cx| {
                                            let event = RightPaneEvent::Jump {
                                                channel: jump_channel.clone(),
                                                post: jump_post.clone(),
                                            };
                                            jump_view.update(cx, |_, cx| cx.emit(event)).ok();
                                        },
                                    ),
                                ),
                        )
                        .child(
                            div()
                                .px(theme.space(4.))
                                .child(crate::attachments::listed_file(
                                    gpui_kit::ElementId::Name(
                                        format!("right-pane.search.files.{}", found.file.id).into(),
                                    ),
                                    &found.file,
                                    move |window, cx| {
                                        let (files, caption) =
                                            (image_files.clone(), caption.clone());
                                        image_view
                                            .update(cx, |this, cx| {
                                                this.open_images(&files, caption, 0, window, cx)
                                            })
                                            .ok();
                                    },
                                    move |file, _, cx| {
                                        file_view
                                            .update(cx, |_, cx| {
                                                cx.emit(RightPaneEvent::OpenFile(file))
                                            })
                                            .ok();
                                    },
                                    cx,
                                )),
                        )
                        .when(index + 1 == total_files, |item| item.pb(bottom_pad))
                        .into_any_element()
                })
                .flex_1()
                .min_h_0(),
            )
            .into_any_element()
    }

    /// The edit history: the post as it is now, then each earlier version
    /// under its time with Restore, as the web app's Edit history panel.
    fn edit_history(
        &self,
        versions: &[ListedPost],
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = UiTheme::read(cx).clone();
        if versions.is_empty() {
            return div()
                .flex_1()
                .px(theme.space(4.))
                .py(theme.space(3.))
                .type_style(style::META, &theme)
                .text_color(theme.colors.muted_foreground)
                .child(t!("pane-loading"))
                .into_any_element();
        }
        let view = cx.entity().downgrade();
        let current = versions.first().map(|item| item.post.id.clone());
        let current_body = versions
            .first()
            .map(|item| item.post.body.clone())
            .unwrap_or_default();
        div()
            .id("right-pane.edit-history")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .py(theme.space(2.))
            .children(versions.iter().enumerate().map(|(index, item)| {
                let caption = if index == 0 {
                    t!("pane-current-version")
                } else {
                    t!("pane-earlier-version")
                };
                let restore = (index > 0).then(|| {
                    let (view, post, text, current) = (
                        view.clone(),
                        current.clone().unwrap_or_default(),
                        item.post.body.clone(),
                        current_body.clone(),
                    );
                    Button::new(gpui_kit::ElementId::Name(
                        format!("right-pane.edit-history.{index}.restore").into(),
                    ))
                    .variant(ButtonVariant::Link)
                    .size(ButtonSize::Xs)
                    .label(t!("pane-restore"))
                    .on_click(move |_, _, cx| {
                        let event = RightPaneEvent::RestoreVersion {
                            post: post.clone(),
                            text: text.clone(),
                            current: current.clone(),
                        };
                        view.update(cx, |_, cx| cx.emit(event)).ok();
                    })
                });
                // An earlier version against the one that replaced it.
                let newer = index
                    .checked_sub(1)
                    .and_then(|newer| versions.get(newer))
                    .map(|newer| newer.post.body.clone());
                let showing = newer.is_some() && self.history_changes.contains_key(&item.post.id);
                let toggle = newer.clone().map(|newer| {
                    let (view, id, older) =
                        (view.clone(), item.post.id.clone(), item.post.body.clone());
                    Button::new(gpui_kit::ElementId::Name(
                        format!("right-pane.edit-history.{index}.changes").into(),
                    ))
                    .variant(ButtonVariant::Link)
                    .size(ButtonSize::Xs)
                    .label(if showing {
                        t!("pane-hide-changes")
                    } else {
                        t!("pane-show-changes")
                    })
                    .on_click(move |_, _, cx| {
                        let id = id.clone();
                        view.update(cx, |this, cx| {
                            if this.history_changes.remove(&id).is_none() {
                                let changes = matty_markdown::word_diff(&older, &newer);
                                this.history_changes
                                    .insert(id, changes.map(std::rc::Rc::new));
                            }
                            cx.notify();
                        })
                        .ok();
                    })
                });
                let changes = self
                    .history_changes
                    .get(&item.post.id)
                    .filter(|_| showing)
                    .map(|pieces| {
                        Self::version_changes(
                            pieces.as_ref().map(|pieces| pieces.as_slice()),
                            &theme,
                        )
                    });
                div()
                    .pb(theme.space(2.))
                    .mb(theme.space(2.))
                    .border_b(style::hairline())
                    .border_color(theme.colors.border)
                    .child(
                        div()
                            .px(theme.space(4.))
                            .pb(theme.space(1.))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .type_style(style::META, &theme)
                                    .text_color(theme.colors.muted_foreground)
                                    .child(caption),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(theme.space(3.))
                                    .children(toggle)
                                    .children(restore),
                            ),
                    )
                    .children(changes)
                    .when(!showing, |this| {
                        this.child(Self::post_row(
                            &view,
                            &Post {
                                continues: false,
                                // An earlier version has no actions of its own.
                                mine: index == 0 && item.post.mine,
                                ..item.post.clone()
                            },
                            true,
                            MessageHighlight::None,
                            (
                                (false, false),
                                None,
                                None,
                                false,
                                self.inline_image_width(cx),
                            ),
                            (self.author_of(&item.post.author), None),
                            cx,
                        ))
                    })
            }))
            .into_any_element()
    }

    /// An earlier version's text with what the next version changed:
    /// added words tinted, removed ones struck through (#1524). The
    /// Markdown shows as typed, since a change may be in its marks.
    fn version_changes(
        pieces: Option<&[(matty_markdown::Change, String)]>,
        theme: &UiTheme,
    ) -> gpui_kit::AnyElement {
        let body = div()
            .px(theme.space(4.))
            .pl(scaled(theme, metrics::GUTTER) + theme.space(9.5))
            .type_style(style::BODY, theme)
            .whitespace_normal();
        let Some(pieces) = pieces else {
            return body
                .text_color(theme.colors.muted_foreground)
                .child(t!("pane-changes-too-long"))
                .into_any_element();
        };
        let added = gpui_kit::HighlightStyle {
            background_color: Some(theme.colors.success.opacity(0.22).into()),
            ..Default::default()
        };
        let removed = gpui_kit::HighlightStyle {
            background_color: Some(theme.colors.destructive.opacity(0.16).into()),
            strikethrough: Some(gpui_kit::StrikethroughStyle {
                thickness: gpui_kit::px(1.),
                color: None,
            }),
            ..Default::default()
        };
        let mut text = String::new();
        let mut highlights = Vec::new();
        for (change, piece) in pieces {
            let start = text.len();
            text.push_str(piece);
            match change {
                matty_markdown::Change::Same => {}
                matty_markdown::Change::Added => highlights.push((start..text.len(), added)),
                matty_markdown::Change::Removed => highlights.push((start..text.len(), removed)),
            }
        }
        body.child(gpui_kit::StyledText::new(text).with_highlights(highlights))
            .into_any_element()
    }

    /// Saved, pinned and mention listings: each post under a caption with
    /// its channel and a Jump link, separated by hairlines.
    /// Under a listed root with replies: how many, opening its thread
    /// with a way back, and Follow, as Mattermost's lists show them.
    fn listed_replies(
        root: &SharedString,
        summary: &crate::channel::ReplySummary,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let (open_root, follow_root) = (root.clone(), root.clone());
        let following = summary.following;
        div()
            .pl(scaled(&theme, metrics::GUTTER) + theme.space(8.))
            .pr(theme.space(4.))
            .flex()
            .items_center()
            .gap(theme.space(2.))
            .child(
                Button::new(gpui_kit::ElementId::Name(
                    format!("listed.{root}.replies").into(),
                ))
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .aria_label(t!("chan-replies", count = summary.count))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(theme.space(1.))
                        .text_color(theme.colors.link())
                        .child(
                            lucide(LucideIcon::MessageSquare)
                                .size(scaled(&theme, metrics::ICON_SMALL))
                                .text_color(theme.colors.link()),
                        )
                        .child(t!("chan-replies", count = summary.count)),
                )
                .on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.open_listed_thread(open_root.clone(), cx)
                    }),
                ),
            )
            .child(
                Button::new(gpui_kit::ElementId::Name(
                    format!("listed.{root}.follow").into(),
                ))
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .label(if following {
                    t!("chan-following")
                } else {
                    t!("chan-follow")
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_listed_following(&follow_root, !following, cx);
                    cx.emit(RightPaneEvent::ToggleFollow {
                        root: follow_root.clone(),
                        following: !following,
                    });
                })),
            )
    }

    /// Shows a listed root as followed or not at once; the server has the
    /// last word the next time the listing loads.
    fn set_listed_following(&mut self, root: &str, following: bool, cx: &mut Context<Self>) {
        let posts: &mut [ListedPost] = match self.content.as_mut() {
            Some(RightPaneContent::Search(model)) => &mut model.results,
            Some(
                RightPaneContent::Pinned { posts, .. }
                | RightPaneContent::Saved(posts)
                | RightPaneContent::Mentions(posts)
                | RightPaneContent::Unreads(posts)
                | RightPaneContent::EditHistory(posts),
            ) => posts,
            _ => return,
        };
        for listed in posts
            .iter_mut()
            .filter(|listed| listed.post.id.as_ref() == root)
        {
            if let Some(summary) = listed.post.replies.as_mut() {
                summary.following = following;
            }
        }
        cx.notify();
    }

    /// The mentions the filters let through, and whether any filter is set.
    fn filtered_mentions(&self, posts: &[ListedPost], cx: &App) -> (Vec<ListedPost>, bool) {
        let date = self
            .mention_date
            .read(cx)
            .value()
            .and_then(|id| {
                MentionDate::ALL
                    .into_iter()
                    .find(|date| date.id() == id.as_ref())
            })
            .unwrap_or(MentionDate::Any);
        let kind = self
            .mention_type
            .read(cx)
            .value()
            .and_then(|id| {
                MentionType::ALL
                    .into_iter()
                    .find(|kind| kind.id() == id.as_ref())
            })
            .unwrap_or(MentionType::All);
        let since = date.since(&crate::clock::now());
        let shown = posts
            .iter()
            .filter(|item| since.is_none_or(|since| item.post.created_ms >= since))
            .filter(|item| kind == MentionType::All || MentionType::of(&item.post) == kind)
            .filter(|item| !self.mention_no_bots || !by_bot(&item.post))
            .cloned()
            .collect::<Vec<_>>();
        // Typed words narrow them too (#1800).
        let (shown, typed) = self.filtered_listing(&shown, cx);
        (
            shown,
            typed || date != MentionDate::Any || kind != MentionType::All || self.mention_no_bots,
        )
    }

    /// The date and mention type filters above Recent mentions, clear of the
    /// header when they come `first`, with no tabs above them.
    fn mention_filters(&self, first: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let view = cx.entity().downgrade();
        let label = t!("pane-search-no-bots");
        let no_bots = crate::ui::toggle::Toggle::new("right-pane.mentions.no-bots")
            .variant(crate::ui::toggle::ToggleVariant::Outline)
            .pressed(self.mention_no_bots)
            .aria_label(label.clone())
            .on_change(move |_, _, cx| {
                view.update(cx, |this, cx| {
                    this.mention_no_bots = !this.mention_no_bots;
                    let no_bots = this.mention_no_bots;
                    if let Some(store) = SettingsStore::try_global(cx) {
                        store.update(cx, |store, cx| {
                            store.update(cx, |settings| settings.search_no_bots = no_bots)
                        });
                    }
                    cx.notify();
                })
                .ok();
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme.space(1.5))
                    .child(
                        lucide(LucideIcon::BotOff)
                            .size(px(14.))
                            .text_color(theme.colors.muted_foreground),
                    )
                    .child(label),
            );
        div()
            .px(theme.space(4.))
            .pt(theme.space(if first { 3. } else { 1. }))
            .pb(theme.space(1.))
            .flex()
            .gap(theme.space(2.))
            .child(
                div().flex_1().min_w_0().child(
                    crate::ui::select::Select::new(&self.mention_date)
                        .aria_label(t!("pane-mentions-date")),
                ),
            )
            .child(
                div().flex_1().min_w_0().child(
                    crate::ui::select::Select::new(&self.mention_type)
                        .aria_label(t!("pane-mentions-type")),
                ),
            )
            .child(no_bots)
    }

    /// The Unreads list's filter field and its Mentions toggle (#1859).
    fn unreads_filters(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let label = t!("pane-unreads-mentions");
        let view = cx.entity().downgrade();
        let mentions = crate::ui::toggle::Toggle::new("right-pane.unreads.mentions")
            .variant(crate::ui::toggle::ToggleVariant::Outline)
            .pressed(self.unreads_mentions)
            .aria_label(label.clone())
            .on_change(move |_, _, cx| {
                view.update(cx, |this, cx| {
                    this.unreads_mentions = !this.unreads_mentions;
                    cx.notify();
                })
                .ok();
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme.space(1.5))
                    .child(
                        lucide(LucideIcon::AtSign)
                            .size(px(14.))
                            .text_color(theme.colors.muted_foreground),
                    )
                    .child(label),
            );
        div()
            .px(theme.space(4.))
            .py(theme.space(1.))
            .flex()
            .items_center()
            .gap(theme.space(2.))
            .child(div().flex_1().min_w_0().child(self.list_filter_input(cx)))
            .child(mentions)
    }

    /// The filter field over Saved, Pinned, Recent mentions (#1511) and
    /// Channel files (#1800).
    fn list_filter_row(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx);
        div()
            .px(theme.space(4.))
            .py(theme.space(1.))
            .child(self.list_filter_input(cx))
    }

    fn list_filter_input(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        use crate::ui::input_group::{
            InputGroup, InputGroupAddon, InputGroupAddonAlignment, InputGroupButton,
        };
        let theme = UiTheme::read(cx);
        InputGroup::new("right-pane.filter", Input::new(&self.list_filter))
            .aria_label(t!("pane-filter-placeholder"))
            .when(!self.list_filter.read(cx).value().is_empty(), |field| {
                field.addon(
                    InputGroupAddon::new("right-pane.filter.actions")
                        .align(InputGroupAddonAlignment::InlineEnd)
                        .button(
                            InputGroupButton::new("right-pane.filter.clear")
                                .aria_label(t!("pane-filter-clear"))
                                .child(
                                    lucide(LucideIcon::X)
                                        .size(theme.space(3.5))
                                        .text_color(theme.colors.foreground),
                                )
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.list_filter.update(cx, |input, cx| {
                                        input.set_value("", window, cx);
                                        input.focus(window, cx);
                                    });
                                    cx.notify();
                                })),
                        ),
                )
            })
    }

    /// `posts` narrowed by the filter, and whether it narrowed them.
    fn filtered_listing(&self, posts: &[ListedPost], cx: &App) -> (Vec<ListedPost>, bool) {
        let query = self.list_filter.read(cx).value().trim().to_lowercase();
        if query.is_empty() {
            return (posts.to_vec(), false);
        }
        let shown = posts
            .iter()
            .filter(|item| {
                let made;
                let text = match self.listed_text.get(&item.post.id) {
                    Some(text) => text,
                    None => {
                        made = listed_text(item);
                        &made
                    }
                };
                // A saved message's note counts as its text (#1535).
                match crate::user_notes::note(&crate::user_notes::saved_key(&item.post.id), cx) {
                    Some(note) => {
                        listed_matches(&format!("{text} {}", note.to_lowercase()), &query)
                    }
                    None => listed_matches(text, &query),
                }
            })
            .cloned()
            .collect();
        (shown, true)
    }

    fn listing(
        &self,
        id: &'static str,
        items: &[ListedPost],
        empty: (LucideIcon, SharedString, SharedString),
        more: Option<bool>,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = UiTheme::read(cx).clone();
        // A filter that matches nothing says so, loading or offline.
        let filtered = empty.0 == LucideIcon::Funnel;
        if items.is_empty() && self.loading && !filtered {
            return div()
                .flex_1()
                .px(theme.space(4.))
                .py(theme.space(3.))
                .type_style(style::META, &theme)
                .text_color(theme.colors.muted_foreground)
                .child(t!("pane-loading"))
                .into_any_element();
        }
        if items.is_empty() && self.offline && !filtered {
            let (title, text) = crate::offline::pane_empty(id.rsplit('.').next().unwrap_or(id));
            return style::centered_empty(LucideIcon::WifiOff, title, text, cx).into_any_element();
        }
        if items.is_empty() {
            return style::centered_empty(empty.0, empty.1, empty.2, cx).into_any_element();
        }
        let total = items.len() + usize::from(more.is_some());
        let listing_key: ListingKey = (id, items.first().map(|item| item.post.id.clone()));
        let list = {
            let mut slot = self.listing_state.borrow_mut();
            if slot.0 != listing_key {
                slot.0 = listing_key;
                slot.1.reset(total);
            } else {
                fit_list(&slot.1, total);
            }
            slot.1.clone()
        };
        let items_rc: std::rc::Rc<Vec<ListedPost>> = std::rc::Rc::new(items.to_vec());
        let view = cx.entity().downgrade();
        let pad_y = theme.space(2.);
        let image_width = self.inline_image_width(cx);
        div()
            .id(id)
            .flex_1()
            .min_h_0()
            .child(
                gpui_kit::list(
                    list,
                    cx.processor(move |this, index, _, cx| {
                        if let Some(loading) = more.filter(|_| index == items_rc.len()) {
                            return div()
                                .px(theme.space(4.))
                                .pb(pad_y)
                                .when(index == 0, |item| item.pt(pad_y))
                                .child(
                                    Button::new(gpui_kit::ElementId::Name(
                                        format!("{id}.more").into(),
                                    ))
                                    .variant(ButtonVariant::Outline)
                                    .size(ButtonSize::Sm)
                                    .w_full()
                                    .disabled(loading)
                                    .label(if loading {
                                        t!("pane-search-loading-more")
                                    } else {
                                        t!("pane-search-more")
                                    })
                                    .on_click(cx.listener(
                                        |_, _, _, cx| cx.emit(RightPaneEvent::SearchMore),
                                    )),
                                )
                                .into_any_element();
                        }
                        let Some(item) = items_rc.get(index) else {
                            return div().into_any_element();
                        };
                        let view = view.clone();
                        let theme = theme.clone();
                        let listing_menus = crate::interactive::Menus::default();
                        let channel = own_place(item, cx);
                        let tag_dot = crate::user_notes::tag_dot(&item.channel_id, cx);
                        let (jump_channel, jump_post) =
                            (item.channel_id.clone(), item.post.id.clone());
                        let jump_view = view.clone();
                        let saved = id == "right-pane.saved";
                        let later = (id == "right-pane.mentions"
                            && crate::thread_snooze::editable(cx)
                            && !crate::saved_done::mention_done(&item.post.id, cx))
                        .then(|| Self::mention_later(id, &item.post, cx));
                        let mark = if id == "right-pane.mentions" {
                            crate::saved_done::editable(cx)
                                .then(|| Self::mention_mark(id, &item.post, cx).into_any_element())
                        } else {
                            (saved && crate::saved_done::editable(cx))
                                .then(|| Self::saved_mark(id, &item.post.id, cx).into_any_element())
                        };
                        // A do-by date on a saved message still to do (#1742).
                        let due_button = (saved
                            && crate::user_notes::editable(cx)
                            && !crate::saved_done::done(&item.post.id, cx))
                        .then(|| Self::due_button(id, &item.post.id, cx));
                        let note_key = crate::user_notes::saved_key(&item.post.id);
                        let note = saved
                            .then(|| crate::user_notes::note(&note_key, cx))
                            .flatten();
                        let note_button = (saved && crate::user_notes::editable(cx)).then(|| {
                            let (key, author) = (note_key.clone(), item.post.author.clone());
                            Button::new(gpui_kit::ElementId::Name(
                                format!("{id}.{}.note", item.post.id).into(),
                            ))
                            .variant(ButtonVariant::Link)
                            .size(ButtonSize::Xs)
                            .label(if note.is_some() {
                                t!("pane-saved-note-edit")
                            } else {
                                t!("pane-saved-note-add")
                            })
                            .on_click(move |_, window, cx| {
                                crate::user_notes::edit(
                                    key.clone().into(),
                                    author.clone(),
                                    window,
                                    cx,
                                )
                            })
                        });
                        div()
                            .pb(theme.space(2.))
                            .mb(theme.space(2.))
                            .border_b(style::hairline())
                            .border_color(theme.colors.border)
                            .child(
                                div()
                                    .px(theme.space(4.))
                                    .pb(theme.space(1.))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(theme.space(2.))
                                    .children(tag_dot)
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .type_style(style::META, &theme)
                                            .text_color(theme.colors.muted_foreground)
                                            .child(if channel.is_empty() {
                                                item.post.day.to_string()
                                            } else {
                                                format!("{channel} · {}", item.post.day)
                                            }),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .flex_shrink_0()
                                            .gap(theme.space(3.))
                                            .children(due_button)
                                            .children(note_button)
                                            .children(later)
                                            .children(mark)
                                            .child(
                                                Button::new(gpui_kit::ElementId::Name(
                                                    format!("{id}.{}.jump", item.post.id).into(),
                                                ))
                                                .variant(ButtonVariant::Link)
                                                .size(ButtonSize::Xs)
                                                .label(t!("pane-jump"))
                                                .on_click(move |_, _, cx| {
                                                    let event = RightPaneEvent::Jump {
                                                        channel: jump_channel.clone(),
                                                        post: jump_post.clone(),
                                                    };
                                                    jump_view
                                                        .update(cx, |_, cx| cx.emit(event))
                                                        .ok();
                                                }),
                                            ),
                                    ),
                            )
                            .children(note.map(|note| {
                                div()
                                    .mx(theme.space(4.))
                                    .mb(theme.space(1.))
                                    .flex()
                                    .items_center()
                                    .gap(theme.space(1.5))
                                    .type_style(style::META, &theme)
                                    .text_color(theme.colors.muted_foreground)
                                    .child(
                                        lucide(LucideIcon::StickyNote)
                                            .size(scaled(&theme, metrics::ICON_TINY))
                                            .text_color(theme.colors.muted_foreground),
                                    )
                                    .child(div().min_w_0().child(note))
                            }))
                            .child(Self::post_row(
                                &view,
                                &Post {
                                    continues: false,
                                    ..item.post.clone()
                                },
                                true,
                                MessageHighlight::None,
                                // Cards show as in Mattermost's lists: a permalink's
                                // preview, attachments, link previews. Their menus
                                // keep no state here.
                                (
                                    (false, false),
                                    None,
                                    Some(&listing_menus),
                                    false,
                                    image_width,
                                ),
                                (this.author_of(&item.post.author), None),
                                cx,
                            ))
                            .children(
                                item.post.replies.as_ref().map(|summary| {
                                    Self::listed_replies(&item.post.id, summary, cx)
                                }),
                            )
                            .when(index == 0, |row| row.pt(pad_y))
                            .when(index + 1 == total, |row| row.pb(pad_y))
                            .into_any_element()
                    }),
                )
                .size_full(),
            )
            .into_any_element()
    }

    /// The Search listing: the field, a hint about modifiers, then the
    /// results under a count, or the state the search is in.
    fn search(&self, model: &SearchModel, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let muted = theme.colors.muted_foreground;
        let (recent, pinned) = {
            let settings = SettingsStore::global(cx).read(cx).get();
            (
                settings.recent_searches.clone(),
                settings.pinned_searches.clone(),
            )
        };
        let scope = model
            .all_teams
            .map(|all| self.search_scope(all, model.query.clone(), cx));
        let presets = self
            .hints
            .today
            .filter(|_| !model.query.trim().is_empty())
            .map(|today| self.date_presets(&model.query, today, cx));
        let shortcuts = (model.query.is_empty() && self.suggestions.is_empty()).then(|| {
            let filter = |id: &'static str,
                          label: SharedString,
                          prefix: &'static str,
                          cx: &mut Context<Self>| {
                Button::new(id)
                    .variant(ButtonVariant::Outline)
                    .size(ButtonSize::Sm)
                    .label(label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let current = this.search.read(cx).value().trim_end().to_string();
                        let text = if current.is_empty() {
                            prefix.to_string()
                        } else {
                            format!("{current} {prefix}")
                        };
                        this.suggestions = suggestions(&text, &this.hints);
                        this.suggestion_at = None;
                        this.type_search(text.into(), window, cx);
                        cx.notify();
                    }))
            };
            div()
                .flex()
                .flex_wrap()
                .gap(theme.space(2.))
                .px(theme.space(4.))
                .pt(theme.space(3.))
                .child(filter(
                    "right-pane.search-from",
                    t!("pane-search-from"),
                    "from:",
                    cx,
                ))
                .child(filter(
                    "right-pane.search-in",
                    t!("pane-search-in"),
                    "in:",
                    cx,
                ))
                .child(
                    Button::new("right-pane.search-mine")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .label(t!("pane-search-mine"))
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(RightPaneEvent::SearchMine))),
                )
        });
        let body = if model.query.is_empty() && !(recent.is_empty() && pinned.is_empty()) {
            self.recent_searches(&recent, &pinned, cx)
                .into_any_element()
        } else if model.query.is_empty() {
            style::centered_empty(
                LucideIcon::Search,
                t!("pane-search-empty"),
                t!("pane-search-empty-detail"),
                cx,
            )
            .into_any_element()
        } else if model.searching {
            div()
                .flex_1()
                .px(theme.space(4.))
                .py(theme.space(3.))
                .type_style(style::META, &theme)
                .text_color(muted)
                .child(t!("pane-searching", query = model.query.to_string()))
                .into_any_element()
        } else {
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .when(!model.files.is_empty(), |body| {
                    body.child(self.search_tabs(model, cx))
                })
                .when(self.search_files_tab && !model.files.is_empty(), |body| {
                    body.child(self.found_files(&model.files, true, cx))
                })
                .when(!self.search_files_tab || model.files.is_empty(), |body| {
                    self.search_messages(body, model, cx)
                })
                .into_any_element()
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_shrink_0()
                    .px(theme.space(4.))
                    .pt(theme.space(3.))
                    .pb(theme.space(2.))
                    .flex()
                    .flex_col()
                    .gap(theme.space(1.5))
                    .border_b(style::hairline())
                    .border_color(theme.colors.border)
                    // Caught on the way down, before the field moves its cursor.
                    .capture_action(
                        cx.listener(|this, _: &MoveDown, _, cx| this.step_suggestion(true, cx)),
                    )
                    .capture_action(
                        cx.listener(|this, _: &MoveUp, _, cx| this.step_suggestion(false, cx)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(theme.space(2.))
                            .child(div().flex_1().min_w_0().child(
                                Input::new(&self.search).aria_label(t!("pane-search-placeholder")),
                            ))
                            .when(!model.query.is_empty(), |row| {
                                row.child(
                                    Button::new("right-pane.search-reset")
                                        .variant(ButtonVariant::Ghost)
                                        .size(ButtonSize::IconSm)
                                        .aria_label(t!("pane-search-reset"))
                                        .child(
                                            lucide(LucideIcon::X)
                                                .size(theme.space(4.))
                                                .text_color(muted),
                                        )
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.search
                                                .update(cx, |input, cx| input.focus(window, cx));
                                            this.suggestions.clear();
                                            this.suggestion_at = None;
                                            cx.emit(
                                                RightPaneEvent::Search(SharedString::default()),
                                            );
                                        })),
                                )
                            })
                            .when(
                                !model.results.is_empty()
                                    && (!self.search_files_tab || model.files.is_empty()),
                                |row| {
                                    let with = self.search_with;
                                    let muted = !model.muted.is_empty()
                                        && SettingsStore::try_global(cx)
                                            .is_some_and(|s| s.read(cx).get().search_hide_muted);
                                    let active = [
                                        with.files,
                                        with.links,
                                        with.oldest,
                                        with.no_bots,
                                        with.per_thread,
                                        self.search_channel.is_some(),
                                        muted,
                                    ]
                                    .into_iter()
                                    .filter(|on| *on)
                                    .count();
                                    row.child(
                                        style::filters(
                                            "search.filters",
                                            self.filters_open,
                                            active,
                                            &theme,
                                        )
                                        .on_change(
                                            cx.listener(|this, &open, _, cx| {
                                                this.filters_open = open;
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                },
                            ),
                    )
                    .when(!self.suggestions.is_empty(), |field| {
                        field.child(self.suggestion_list(cx))
                    })
                    .children(scope)
                    .children(presets),
            )
            .children(shortcuts)
            .child(body)
    }

    /// To do and Done in Saved messages, with Clear done on the Done tab
    /// (#1529).
    fn saved_tabs(
        &self,
        done_tab: bool,
        (to_do, done): (usize, usize),
        can_copy: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx);
        let view = cx.entity().downgrade();
        let tabs = crate::ui::toggle_group::ToggleGroup::new("right-pane.saved.tabs")
            .aria_label(t!("pane-saved"))
            .segmented(true)
            .value([SharedString::from(if done_tab { "done" } else { "to-do" })])
            .item(
                crate::ui::toggle_group::ToggleGroupItem::new(
                    "right-pane.saved.tabs.to-do",
                    "to-do",
                )
                .aria_label(t!("pane-saved-to-do", count = to_do))
                .child(t!("pane-saved-to-do", count = to_do)),
            )
            .item(
                crate::ui::toggle_group::ToggleGroupItem::new("right-pane.saved.tabs.done", "done")
                    .aria_label(t!("pane-saved-done", count = done))
                    .child(t!("pane-saved-done", count = done)),
            )
            .on_change({
                let view = view.clone();
                move |next, _, cx| {
                    let Some(value) = next.first() else {
                        return;
                    };
                    let done = value.as_ref() == "done";
                    view.update(cx, |pane, cx| {
                        pane.saved_done_tab = done;
                        cx.notify();
                    })
                    .ok();
                }
            });
        div()
            .px(theme.space(4.))
            .pt(theme.space(2.))
            .pb(theme.space(1.))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(theme.space(2.))
            .child(tabs)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme.space(1.))
                    .when(done_tab && done > 0, |row| {
                        let view = view.clone();
                        row.child(
                            Button::new("right-pane.saved.clear-done")
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Sm)
                                .label(t!("pane-saved-clear-done"))
                                .on_click(move |_, _, cx| {
                                    view.update(cx, |pane, cx| pane.clear_done(cx)).ok();
                                }),
                        )
                    })
                    .child({
                        use crate::ui::tooltip::AnchoredTooltip as _;
                        Button::new("right-pane.saved.copy-checklist")
                            .disabled(!can_copy)
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::IconSm)
                            .aria_label(t!("pane-saved-copy-checklist"))
                            .child(
                                lucide(LucideIcon::ListChecks)
                                    .size(scaled(theme, metrics::ICON))
                                    .text_color(theme.colors.muted_foreground),
                            )
                            .on_click(move |_, _, cx| {
                                view.update(cx, |pane, cx| pane.copy_checklist(cx)).ok();
                            })
                            .anchored_tooltip(|_, cx| {
                                crate::ui::tooltip::text_tooltip(
                                    t!("pane-saved-copy-checklist"),
                                    cx,
                                )
                            })
                    }),
            )
    }

    /// Both tabs, within the same channel and text filters as the list.
    fn matching_saved(&self, cx: &App) -> (Vec<ListedPost>, bool) {
        let Some(RightPaneContent::Saved(posts)) = &self.content else {
            return (Vec::new(), false);
        };
        let (mut matches, filtered) = self.filtered_listing(posts, cx);
        if let Some((channel, _)) = &self.saved_in {
            matches.retain(|item| item.channel_id == *channel);
        }
        (matches, filtered)
    }

    /// Copy matching messages as a Markdown task list, To do before Done.
    fn copy_checklist(&mut self, cx: &mut Context<Self>) {
        let mut items: Vec<crate::channel::ChecklistItem> = self
            .matching_saved(cx)
            .0
            .iter()
            .filter(|item| item.post.status == PostStatus::Sent)
            .map(|item| crate::channel::ChecklistItem {
                post: item.post.id.clone(),
                text: plain_text(&item.post.body),
                done: crate::saved_done::done(&item.post.id, cx),
                note: crate::user_notes::note(&crate::user_notes::saved_key(&item.post.id), cx),
            })
            .collect();
        items.sort_by_key(|item| item.done);
        if !items.is_empty() {
            cx.emit(RightPaneEvent::CopyChecklist(items));
        }
    }

    /// Marks go once the saved list changes, so an unsave refused offline keeps them.
    fn clear_done(&mut self, cx: &mut Context<Self>) {
        for item in self.matching_saved(cx).0 {
            if crate::saved_done::done(&item.post.id, cx) {
                cx.emit(RightPaneEvent::SetSaved {
                    post: item.post.id,
                    saved: false,
                });
            }
        }
    }

    /// Done, or Undo on the Done tab, beside a saved message's Jump.
    /// "Do by" on a saved message (#1742): its date once set, in the
    /// warning tone when it has passed, and a menu of dates.
    fn due_button(
        id: &str,
        post_id: &SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let today = crate::clock::now().date();
        let due = crate::user_notes::due(post_id, cx);
        let label = match due {
            Some(date) => t!(
                "pane-saved-due-on",
                date = due_label(date, today).to_string()
            ),
            None => t!("pane-saved-due"),
        };
        let late = due.is_some_and(|date| date < today);
        let view = cx.entity().downgrade();
        let post = post_id.to_string();
        Button::new(gpui_kit::ElementId::Name(
            format!("{id}.{post_id}.due").into(),
        ))
        .variant(ButtonVariant::Link)
        .size(ButtonSize::Xs)
        .when(late, |button| button.text_color(theme.colors.warning))
        .label(label)
        .opens_menu()
        .on_click(move |event: &gpui_kit::ClickEvent, window, cx| {
            let at = event.position();
            let items = due_menu(&post, due, today);
            view.update(cx, |this, cx| {
                this.open_menu(format!("due.{post}"), items, at, window, cx)
            })
            .ok();
        })
    }

    fn saved_mark(id: &str, post_id: &SharedString, cx: &App) -> Button {
        let done = crate::saved_done::done(post_id, cx);
        let post = post_id.to_string();
        Button::new(gpui_kit::ElementId::Name(
            format!("{id}.{post_id}.done").into(),
        ))
        .variant(ButtonVariant::Link)
        .size(ButtonSize::Xs)
        .label(if done {
            t!("pane-saved-undo-done")
        } else {
            t!("pane-saved-mark-done")
        })
        .on_click(move |_, _, cx| crate::saved_done::set(std::slice::from_ref(&post), !done, cx))
    }

    /// Later, which snoozes a mention to a time picked from a menu, or on
    /// the Later tab "Until 09:00 tomorrow", which brings it back (#1825).
    fn mention_later(
        id: &str,
        post: &crate::channel::Post,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let now = crate::clock::now();
        let until =
            crate::thread_snooze::mention_until(&post.id, now.timestamp().as_millisecond(), cx);
        let view = cx.entity().downgrade();
        let post_id = post.id.to_string();
        let label = match until.and_then(|until| {
            crate::timed_mute::until_label(until, &now, crate::settings::ClockFormat::current(cx))
        }) {
            // "until tomorrow, 09:00" reads as a description; as a
            // button it starts with a capital.
            Some(until) => {
                let mut chars = until.chars();
                chars
                    .next()
                    .map(|first| first.to_uppercase().chain(chars).collect::<String>().into())
                    .unwrap_or(until)
            }
            None if until.is_some() => t!("pane-mentions-wake"),
            None => t!("pane-mentions-later"),
        };
        Button::new(gpui_kit::ElementId::Name(
            format!("{id}.{}.later", post.id).into(),
        ))
        .variant(ButtonVariant::Link)
        .size(ButtonSize::Xs)
        .label(label)
        .aria_label(if until.is_some() {
            t!("pane-mentions-wake-label", author = post.author.to_string())
        } else {
            t!(
                "pane-mentions-later-label",
                author = post.author.to_string()
            )
        })
        .when(until.is_none(), |button| button.opens_menu())
        .on_click(move |event: &gpui_kit::ClickEvent, window, cx| {
            if until.is_some() {
                crate::thread_snooze::set_mention(&post_id, None, cx);
                return;
            }
            let now = crate::clock::now();
            let items = crate::nudges::After::offered(&now)
                .into_iter()
                .map(|after| {
                    let (post, at) = (post_id.clone(), after.due_ms(&now));
                    MenuItem::new(
                        gpui_kit::ElementId::Name(
                            format!("right-pane.mentions.later.{}", after.key()).into(),
                        ),
                        after.label(&now),
                    )
                    .on_click(move |_, _, cx| {
                        crate::thread_snooze::set_mention(&post, Some(at), cx)
                    })
                })
                .collect();
            let at = event.position();
            view.update(cx, |this, cx| {
                this.open_menu(format!("later.{post_id}"), items, at, window, cx)
            })
            .ok();
        })
    }

    /// Draws Recent mentions again when the next snoozed mention comes
    /// back (#1825), checking at least every minute since the executor's
    /// clock stops while the computer sleeps.
    fn time_mention_wake(&mut self, now: i64, cx: &mut Context<Self>) {
        let Some(next) = crate::thread_snooze::next_mention_wake(now, cx) else {
            self.mention_wake = None;
            return;
        };
        if self
            .mention_wake
            .as_ref()
            .is_some_and(|(at, _)| *at == next)
        {
            return;
        }
        let wait = (next - now).clamp(0, 60_000) as u64;
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(wait))
                .await;
            this.update(cx, |this, cx| {
                this.mention_wake = None;
                cx.notify();
            })
            .ok();
        });
        self.mention_wake = Some((next, task));
    }

    /// Mark handled, or Undo on the Handled tab, beside a mention's Jump
    /// (#1638). Its label names whose message it is, as every row has one.
    fn mention_mark(id: &str, post: &crate::channel::Post, cx: &App) -> impl IntoElement + use<> {
        let done = crate::saved_done::mention_done(&post.id, cx);
        let post_id = post.id.to_string();
        let button = Button::new(gpui_kit::ElementId::Name(
            format!("{id}.{}.done", post.id).into(),
        ))
        .variant(ButtonVariant::Link)
        .size(ButtonSize::Xs)
        .label(if done {
            t!("pane-saved-undo-done")
        } else {
            t!("pane-mentions-mark-done")
        })
        .aria_label(if done {
            t!(
                "pane-mentions-undo-done-label",
                author = post.author.to_string()
            )
        } else {
            t!(
                "pane-mentions-mark-done-label",
                author = post.author.to_string()
            )
        })
        .on_click(move |_, _, cx| {
            crate::saved_done::set_mentions(std::slice::from_ref(&post_id), !done, cx)
        });
        style::tipped(
            gpui_kit::ElementId::Name(format!("{id}.{}.done.tip", post.id).into()),
            if done {
                t!("pane-mentions-undo-done-tip")
            } else {
                t!("pane-mentions-mark-done-tip")
            },
            button,
        )
    }

    /// Recent, Handled and Later in Recent mentions (#1638), once something
    /// is handled or put off; until then all of it is recent. Recent carries
    /// no count: mentions answered from the phone or in the channel look
    /// unanswered here, so a number would be a backlog that isn't one.
    fn mention_tabs(
        &self,
        done_tab: bool,
        later_tab: bool,
        (done, later): (usize, usize),
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::Div> {
        if done + later == 0 {
            return None;
        }
        let theme = UiTheme::read(cx);
        let view = cx.entity().downgrade();
        let tabs = crate::ui::toggle_group::ToggleGroup::new("right-pane.mentions.tabs")
            .aria_label(t!("pane-mentions"))
            .segmented(true)
            .value([SharedString::from(if later_tab {
                "later"
            } else if done_tab {
                "done"
            } else {
                "recent"
            })])
            .item(
                crate::ui::toggle_group::ToggleGroupItem::new(
                    "right-pane.mentions.tabs.recent",
                    "recent",
                )
                .aria_label(t!("pane-mentions-recent"))
                .child(t!("pane-mentions-recent")),
            )
            .when(done > 0, |tabs| {
                tabs.item(
                    crate::ui::toggle_group::ToggleGroupItem::new(
                        "right-pane.mentions.tabs.done",
                        "done",
                    )
                    .aria_label(t!("pane-mentions-done", count = done))
                    .child(t!("pane-mentions-done", count = done)),
                )
            })
            // Snoozed ones (#1825), while there are any.
            .when(later > 0, |tabs| {
                tabs.item(
                    crate::ui::toggle_group::ToggleGroupItem::new(
                        "right-pane.mentions.tabs.later",
                        "later",
                    )
                    .aria_label(t!("pane-mentions-later-tab", count = later))
                    .child(t!("pane-mentions-later-tab", count = later)),
                )
            })
            .on_change(move |next, _, cx| {
                let Some(value) = next.first() else {
                    return;
                };
                let (done, later) = (value.as_ref() == "done", value.as_ref() == "later");
                view.update(cx, |pane, cx| {
                    pane.mentions_done_tab = done;
                    pane.mentions_later_tab = later;
                    cx.notify();
                })
                .ok();
            });
        Some(
            div()
                .px(theme.space(4.))
                .pt(theme.space(2.))
                .pb(theme.space(1.))
                .flex()
                .child(tabs),
        )
    }

    /// Recent mentions' filter field and, where `handle` counts mentions to
    /// mark (how many show, and whether filters narrowed them), a "…" menu
    /// that marks them all: seldom needed, so not a button of its own.
    fn mention_filter_row(
        &self,
        handle: Option<(usize, bool)>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        // Counted and done on the same mentions, those the filters show
        // (#2169).
        let handle = handle.filter(|(shown, filtered)| *shown > usize::from(!filtered));
        div()
            .px(theme.space(4.))
            .py(theme.space(1.))
            .flex()
            .items_center()
            .gap(theme.space(2.))
            .child(div().flex_1().min_w_0().child(self.list_filter_input(cx)))
            .when_some(handle, |row, (shown, filtered)| {
                let label = if filtered {
                    t!("pane-mentions-handle-shown", count = shown)
                } else {
                    t!("pane-mentions-handle-all")
                };
                let more = t!("pane-mentions-more");
                row.child(style::tipped(
                    "right-pane.mentions.more.tip",
                    more.clone(),
                    Button::new("right-pane.mentions.more")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Icon)
                        .aria_label(more)
                        .child(
                            lucide(LucideIcon::Ellipsis)
                                .size(scaled(&theme, metrics::ICON))
                                .text_color(theme.colors.muted_foreground),
                        )
                        .opens_menu()
                        .on_click(cx.listener(
                            move |this, event: &gpui_kit::ClickEvent, window, cx| {
                                let view = cx.entity().downgrade();
                                let item =
                                    MenuItem::new("right-pane.mentions.handle-all", label.clone())
                                        .on_click(move |_, _, cx| {
                                            view.update(cx, |pane, cx| {
                                                pane.handle_all_mentions(cx)
                                            })
                                            .ok();
                                        });
                                this.open_menu(
                                    "mentions.more",
                                    vec![item],
                                    event.position(),
                                    window,
                                    cx,
                                )
                            },
                        )),
                ))
            })
    }

    /// Marks every mention on Recent handled, those the filters show
    /// and that are loaded, and asks the window to offer Undo (#1715).
    fn handle_all_mentions(&mut self, cx: &mut Context<Self>) {
        let Some(RightPaneContent::Mentions(posts)) = &self.content else {
            return;
        };
        let now = crate::channel::now_ms();
        let to_do: Vec<ListedPost> = posts
            .iter()
            .filter(|item| {
                !crate::saved_done::mention_done(&item.post.id, cx)
                    && crate::thread_snooze::mention_until(&item.post.id, now, cx).is_none()
            })
            .cloned()
            .collect();
        let (shown, _) = self.filtered_mentions(&to_do, cx);
        let ids: Vec<String> = shown.iter().map(|item| item.post.id.to_string()).collect();
        if ids.is_empty() {
            return;
        }
        crate::saved_done::set_mentions(&ids, true, cx);
        cx.emit(RightPaneEvent::MentionsHandled(ids));
        cx.notify();
    }

    /// Today, This week and This month: each runs the search again with
    /// that date, the one in use marked (#1710).
    fn date_presets(
        &self,
        query: &SharedString,
        today: jiff::civil::Date,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let first = crate::settings::WeekStart::current(cx).first_day();
        let theme = UiTheme::read(cx).clone();
        div()
            .flex()
            .flex_wrap()
            .gap(theme.space(1.5))
            .children(DatePreset::ALL.into_iter().filter_map(|preset| {
                let term = preset.term(today, first)?;
                let on = query.split_whitespace().any(|word| word == term);
                let run = with_date(query, &term);
                Some(
                    Button::new(gpui_kit::ElementId::Name(
                        format!("right-pane.search.date.{preset:?}").into(),
                    ))
                    .variant(if on {
                        ButtonVariant::Secondary
                    } else {
                        ButtonVariant::Outline
                    })
                    .size(ButtonSize::Sm)
                    // The date in use shows a tick as well as its fill (#2169).
                    .when(on, |chip| chip.child(date_tick(&theme)))
                    .label(preset.label())
                    .aria_label(t!("pane-search-date", date = preset.label().to_string()))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(RightPaneEvent::Search(run.clone().into()))
                    })),
                )
            }))
            .child({
                let words: Vec<&str> = query.split_whitespace().collect();
                let on = words.iter().any(|word| word.starts_with("after:"))
                    && words.iter().any(|word| word.starts_with("before:"));
                let query = query.clone();
                Button::new("right-pane.search.date.between")
                    .variant(if on {
                        ButtonVariant::Secondary
                    } else {
                        ButtonVariant::Outline
                    })
                    .size(ButtonSize::Sm)
                    .when(on, |chip| chip.child(date_tick(&theme)))
                    .label(t!("search-between"))
                    .aria_label(t!("search-between-title"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.between_query = query.clone();
                        this.between
                            .update(cx, |between, cx| between.open(window, cx));
                    }))
            })
    }

    /// This team or All teams, as the web app's search offers someone on
    /// more than one team.
    fn search_scope(
        &self,
        all: bool,
        query: SharedString,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let view = cx.entity().downgrade();
        crate::ui::toggle_group::ToggleGroup::new("right-pane.search.scope")
            .aria_label(t!("pane-search-scope"))
            .segmented(true)
            .value([SharedString::from(if all { "all" } else { "team" })])
            .item(
                crate::ui::toggle_group::ToggleGroupItem::new(
                    "right-pane.search.scope.team",
                    "team",
                )
                .child(t!("pane-search-this-team")),
            )
            .item(
                crate::ui::toggle_group::ToggleGroupItem::new("right-pane.search.scope.all", "all")
                    .child(t!("pane-search-all-teams")),
            )
            .on_change({
                move |next, _, cx| {
                    let Some(value) = next.first() else {
                        return;
                    };
                    let all = value.as_ref() == "all";
                    let query = query.clone();
                    view.update(cx, |_, cx| {
                        cx.emit(RightPaneEvent::SearchScope { all, query })
                    })
                    .ok();
                }
            })
    }

    /// The people or channels the word being typed could name.
    fn suggestion_list(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let muted = theme.colors.muted_foreground;
        div()
            .flex()
            .flex_col()
            .children(
                self.suggestions
                    .iter()
                    .enumerate()
                    .map(|(index, suggestion)| {
                        let insert = suggestion.insert.clone();
                        Button::new(gpui_kit::ElementId::Name(
                            format!("right-pane.search.suggestion.{index}").into(),
                        ))
                        .variant(if self.suggestion_at == Some(index) {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Ghost
                        })
                        .w_full()
                        .justify_start()
                        .aria_label(t!(
                            "pane-search-suggestion",
                            query = suggestion.insert.to_string()
                        ))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(theme.space(2.))
                                .min_w_0()
                                .when_some(suggestion.user_id.clone(), |row, user_id| {
                                    let initial = suggestion.label.to_string();
                                    row.child(crate::avatars::with_picture(
                                        Avatar::new(gpui_kit::ElementId::Name(
                                            format!("right-pane.search.suggestion.{index}.avatar")
                                                .into(),
                                        ))
                                        .size(AvatarSize::Sm)
                                        .initials(initial)
                                        .aria_label(suggestion.label.clone()),
                                        &user_id,
                                        cx,
                                    ))
                                })
                                .child(div().truncate().child(suggestion.label.clone()))
                                .child(
                                    div()
                                        .type_style(style::META, &theme)
                                        .text_color(muted)
                                        .child(suggestion.detail.clone()),
                                ),
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.accept_suggestion(insert.clone(), window, cx)
                            },
                        ))
                    }),
            )
    }

    /// The pinned searches, then the last ones, newest first, each one
    /// click from running again and one more from (un)pinning (#1590).
    /// Opens a field in place of a pinned search's row to name it (#1884).
    fn start_naming(&mut self, query: String, window: &mut Window, cx: &mut Context<Self>) {
        let name = SettingsStore::global(cx)
            .read(cx)
            .get()
            .search_name(&query)
            .unwrap_or_default()
            .to_owned();
        let input = cx.new(|cx| {
            let mut input =
                InputState::new(window, cx).placeholder(t!("pane-search-name-placeholder"));
            input.set_value(name, window, cx);
            input
        });
        let subscription = cx.subscribe(&input, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                let name = input.read(cx).value().to_string();
                if let Some((query, _, _)) = this.naming.take() {
                    SettingsStore::global(cx).update(cx, |store, cx| {
                        store.update(cx, |settings| settings.name_search(&query, &name))
                    });
                }
                cx.notify();
            }
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        self.naming = Some((query, input, subscription));
        cx.notify();
    }

    fn recent_searches(
        &self,
        recent: &[String],
        pinned: &[String],
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        use crate::ui::tooltip::AnchoredTooltip as _;
        let theme = UiTheme::read(cx).clone();
        let muted = theme.colors.muted_foreground;
        let heading = |label: SharedString| {
            div()
                .type_style(style::LABEL, &theme)
                .text_color(muted)
                .child(label)
        };
        let full = pinned.len() >= crate::settings::PINNED_SEARCHES;
        let names: Vec<Option<String>> = {
            let settings = SettingsStore::global(cx).read(cx).get();
            pinned
                .iter()
                .map(|query| settings.search_name(query).map(str::to_owned))
                .collect()
        };
        let naming = self
            .naming
            .as_ref()
            .map(|(query, input, _)| (query.clone(), input.clone()));
        let row = |list: &str,
                   index: usize,
                   query: &String,
                   is_pinned: bool,
                   name: Option<String>,
                   cx: &mut Context<Self>| {
            let run: SharedString = query.clone().into();
            let toggle = query.clone();
            let rename = query.clone();
            let editing = naming
                .as_ref()
                .filter(|(named, _)| is_pinned && named == query)
                .map(|(_, input)| input.clone());
            div()
                .w_full()
                .flex()
                .items_center()
                .gap(theme.space(1.))
                .when_some(editing.clone(), |this, input| {
                    this.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&input).aria_label(t!("pane-search-name-label"))),
                    )
                })
                .when(editing.is_none(), |this| {
                    this.child(
                        Button::new(gpui_kit::ElementId::Name(
                            format!("right-pane.{list}.{index}").into(),
                        ))
                        .variant(ButtonVariant::Ghost)
                        .flex_1()
                        .min_w_0()
                        .justify_start()
                        .aria_label(t!("pane-recent-again", query = query.clone()))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(theme.space(2.))
                                .min_w_0()
                                .child(
                                    lucide(if is_pinned {
                                        LucideIcon::Pin
                                    } else {
                                        LucideIcon::Clock
                                    })
                                    .size(theme.space(4.))
                                    .text_color(muted),
                                )
                                .map(|label| match &name {
                                    // The name, then the query it runs (#1884).
                                    Some(name) => label
                                        .child(div().flex_shrink_0().child(name.clone()))
                                        .child(
                                            div()
                                                .min_w_0()
                                                .truncate()
                                                .text_color(muted)
                                                .child(query.clone()),
                                        ),
                                    None => label.child(div().truncate().child(query.clone())),
                                }),
                        )
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(RightPaneEvent::Search(run.clone()))
                        })),
                    )
                })
                .when(is_pinned && editing.is_none(), |this| {
                    this.child(
                        Button::new(gpui_kit::ElementId::Name(
                            format!("right-pane.{list}.{index}.name").into(),
                        ))
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::IconSm)
                        .aria_label(t!("pane-search-name"))
                        .child(
                            lucide(LucideIcon::Pencil)
                                .size(theme.space(3.5))
                                .text_color(muted),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.start_naming(rename.clone(), window, cx)
                        }))
                        .anchored_tooltip(|_, cx| {
                            crate::ui::tooltip::text_tooltip(t!("pane-search-name"), cx)
                        }),
                    )
                })
                // A full pinned list takes no more (#1590).
                .when(is_pinned || !full, |this| {
                    this.child({
                        let tip = if is_pinned {
                            t!("pane-search-unpin")
                        } else {
                            t!("pane-search-pin")
                        };
                        Button::new(gpui_kit::ElementId::Name(
                            format!("right-pane.{list}.{index}.pin").into(),
                        ))
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::IconSm)
                        .aria_label(if is_pinned {
                            t!("pane-search-unpin")
                        } else {
                            t!("pane-search-pin")
                        })
                        .child(
                            lucide(if is_pinned {
                                LucideIcon::PinOff
                            } else {
                                LucideIcon::Pin
                            })
                            .size(theme.space(3.5))
                            .text_color(muted),
                        )
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let toggle = toggle.clone();
                            SettingsStore::global(cx).update(cx, |store, cx| {
                                store
                                    .update(cx, |settings| settings.pin_search(&toggle, !is_pinned))
                            });
                            cx.notify();
                        }))
                        .anchored_tooltip(move |_, cx| {
                            crate::ui::tooltip::text_tooltip(tip.clone(), cx)
                        })
                    })
                })
        };
        let pinned_rows: Vec<_> = pinned
            .iter()
            .zip(names)
            .enumerate()
            .map(|(index, (query, name))| row("pinned-searches", index, query, true, name, cx))
            .collect();
        let recent_rows: Vec<_> = recent
            .iter()
            .enumerate()
            .map(|(index, query)| row("recent-searches", index, query, false, None, cx))
            .collect();
        div()
            .id("right-pane.recent-searches")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(theme.space(2.))
            .py(theme.space(2.))
            .flex()
            .flex_col()
            .when(!pinned.is_empty(), |list| {
                list.child(
                    div()
                        .px(theme.space(2.))
                        .pb(theme.space(1.))
                        .child(heading(t!("pane-pinned-searches"))),
                )
                .children(pinned_rows)
                .when(!recent.is_empty(), |list| {
                    list.child(div().h(theme.space(3.)))
                })
            })
            .when(!recent.is_empty(), |list| {
                list.child(
                    div()
                        .px(theme.space(2.))
                        .pb(theme.space(1.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(heading(t!("pane-recent-searches")))
                        .child(
                            Button::new("right-pane.recent-searches.clear")
                                .variant(ButtonVariant::Link)
                                .size(ButtonSize::Xs)
                                .label(t!("pane-recent-clear"))
                                .on_click(cx.listener(|_, _, _, cx| {
                                    SettingsStore::global(cx).update(cx, |store, cx| {
                                        store
                                            .update(cx, |settings| settings.recent_searches.clear())
                                    });
                                    cx.notify();
                                })),
                        ),
                )
                .children(recent_rows)
            })
    }

    /// "Only for me" (#1753): every personal choice in force for this
    /// channel, each with a switch to undo it, and whether it follows the
    /// account or stays on this computer. Nothing shows while sharing the
    /// screen, or when nothing is set.
    fn only_for_me(
        channel: &ChannelModel,
        theme: &UiTheme,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        if crate::user_notes::sharing(cx) {
            return None;
        }
        let rows = own_choices(&channel.id, cx);
        if rows.is_empty() {
            return None;
        }
        let mut undos: Vec<ResetMine> = Vec::new();
        let mut items = Vec::new();
        for OwnChoice {
            name,
            label,
            account,
            undo: on_change,
        } in rows
        {
            let place = if account {
                t!("pane-mine-account")
            } else {
                t!("pane-mine-computer")
            };
            undos.push(on_change.clone());
            items.push(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(theme.space(2.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .type_style(style::UI, theme)
                                    .text_color(theme.colors.foreground)
                                    .child(label.clone()),
                            )
                            .child(
                                div()
                                    .type_style(style::META, theme)
                                    .text_color(theme.colors.muted_foreground)
                                    .child(place),
                            ),
                    )
                    .child(
                        crate::ui::switch::Switch::new(gpui_kit::ElementId::Name(
                            format!("info.mine.{name}").into(),
                        ))
                        .checked(true)
                        .aria_label(label)
                        .on_change(move |&next, window, cx| {
                            if !next {
                                on_change(cx);
                                window.refresh();
                            }
                        }),
                    ),
            );
        }
        let count = undos.len();
        let title = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .type_style(style::LABEL, theme)
                    .text_color(theme.colors.muted_foreground)
                    .child(t!("pane-mine-title").to_uppercase()),
            )
            .when(count >= 2, |title| {
                title.child(
                    Button::new("info.mine.reset")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .label(t!("pane-mine-reset"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.resetting = undos.clone();
                            this.reset_mine.open(window, cx);
                            cx.notify();
                        })),
                )
            });
        Some(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(theme.space(1.5))
                .pt(theme.space(1.))
                .child(title)
                .children(items)
                .into_any_element(),
        )
    }

    /// "Reset your choices here?" (#1820): what the Reset button in "Only
    /// for me" undoes, all at once.
    fn reset_mine_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let view = cx.entity().downgrade();
        let texts = crate::channel::CheckTexts {
            title: t!("pane-mine-reset-title"),
            description: t!("pane-mine-reset-detail", count = self.resetting.len()),
            back: t!("chan-no-file-back"),
            send: t!("pane-mine-reset"),
        };
        crate::channel::check_dialog("pane.reset-mine", &self.reset_mine, texts, window, cx).on_ok(
            move |_, window, cx| {
                let undos = view
                    .update(cx, |this, _| std::mem::take(&mut this.resetting))
                    .unwrap_or_default();
                for undo in undos {
                    undo(cx);
                }
                window.refresh();
                true
            },
        )
    }

    /// Channel info (PLAN §3 M1 navigation): what the channel is for, the
    /// actions on it, then its members with their presence.
    /// The user's private note on the channel (#1526), seen by no one
    /// else, with a way to add or edit it. The editor is the main window's,
    /// also from a pop-out.
    fn channel_note(
        channel: &ChannelModel,
        theme: &UiTheme,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let key = crate::user_notes::channel_key(&channel.id);
        let note = crate::user_notes::note(&key, cx);
        let label = if note.is_some() {
            t!("pane-note-edit")
        } else {
            t!("pane-note-add")
        };
        let has_note = note.is_some();
        let name = channel.name.clone();
        div()
            .w_full()
            .flex()
            .when(has_note, |row| row.items_start())
            .when(!has_note, |row| row.items_center())
            .gap(theme.space(2.))
            .child(
                lucide(LucideIcon::StickyNote)
                    .size(scaled(theme, metrics::ICON_SMALL))
                    .text_color(theme.colors.muted_foreground),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(theme.space(0.5))
                    .children(note.map(|note| {
                        div()
                            .whitespace_normal()
                            .type_style(style::META, theme)
                            .child(note)
                    }))
                    .child(
                        div()
                            .flex()
                            .gap(theme.space(3.))
                            .child(
                                Button::new("info.note")
                                    .variant(ButtonVariant::Link)
                                    .size(ButtonSize::Sm)
                                    .h_auto()
                                    .px_0()
                                    .aria_label(label.clone())
                                    .child(label)
                                    .on_click(move |_, window, cx| {
                                        crate::user_notes::edit(
                                            key.clone().into(),
                                            name.clone(),
                                            window,
                                            cx,
                                        )
                                    }),
                            )
                            .when(has_note, |row| {
                                row.child(Self::note_on_composer_button(&channel.id, cx))
                            }),
                    ),
            )
            .into_any_element()
    }

    /// "Show above the message box" for the channel's note (#1732), or
    /// "Hide from the message box" once it shows there.
    fn note_on_composer_button(channel_id: &str, cx: &App) -> Button {
        let shown = crate::settings::SettingsStore::try_global(cx).is_some_and(|store| {
            store
                .read(cx)
                .get()
                .notes_on_composer
                .iter()
                .any(|id| id == channel_id)
        });
        let label = if shown {
            t!("pane-note-composer-hide")
        } else {
            t!("pane-note-composer-show")
        };
        let id = channel_id.to_string();
        Button::new("info.note-composer")
            .variant(ButtonVariant::Link)
            .size(ButtonSize::Sm)
            .h_auto()
            .px_0()
            .aria_label(label.clone())
            .child(label)
            .on_click(move |_, _, cx| {
                crate::settings::SettingsStore::global(cx).update(cx, |store, cx| {
                    store.update(cx, |settings| {
                        let list = &mut settings.notes_on_composer;
                        let show = !list.contains(&id);
                        list.retain(|other| *other != id);
                        if show {
                            list.push(id.clone());
                        }
                    });
                });
            })
    }

    fn channel_info_about(&self, channel: &ChannelModel, cx: &mut Context<Self>) -> gpui_kit::Div {
        let theme = UiTheme::read(cx).clone();
        let muted = theme.colors.muted_foreground;
        let kind_icon = match channel.kind {
            ChannelKind::Public => Some(LucideIcon::Hash),
            ChannelKind::Private => Some(LucideIcon::Lock),
            ChannelKind::Direct { .. } | ChannelKind::Group { .. } => None,
        };
        let may_edit = !channel.archived
            && match channel.kind {
                ChannelKind::Public | ChannelKind::Private => channel.rights.edit,
                ChannelKind::Group { .. } => true,
                ChannelKind::Direct { .. } => false,
            };
        // Every action here names this channel: a click can come after the
        // pane moved on to another.
        let info_id = channel.id.clone();
        let add_text = |id: &'static str, field: ChannelField, cx: &mut Context<Self>| {
            let edited = info_id.clone();
            Button::new(id)
                .variant(ButtonVariant::Link)
                .size(ButtonSize::Sm)
                .px_0()
                .label(match field {
                    ChannelField::Purpose => t!("pane-add-purpose"),
                    _ => t!("pane-add-header"),
                })
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(RightPaneEvent::EditChannel(edited.clone(), field))
                }))
        };
        let pencil = |group: &'static str, field: ChannelField, cx: &mut Context<Self>| {
            let edited = info_id.clone();
            let label = match field {
                ChannelField::Name => t!("pane-rename-channel"),
                ChannelField::Purpose => t!("pane-edit-purpose"),
                _ => t!("pane-edit-header"),
            };
            // Always in view: this is where a channel is renamed and its
            // header and purpose are edited.
            div().flex_none().child(
                Button::new(gpui_kit::ElementId::Name(format!("{group}.edit").into()))
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::IconSm)
                    .aria_label(label)
                    .child(
                        lucide(LucideIcon::Pencil)
                            .size(scaled(&theme, metrics::ICON_SMALL))
                            .text_color(muted),
                    )
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(RightPaneEvent::EditChannel(edited.clone(), field))
                    })),
            )
        };
        let person = match channel.kind {
            ChannelKind::Direct { .. } => channel.person.as_deref().cloned(),
            _ => None,
        };
        let direct = person.is_some();
        div()
            .flex()
            .flex_col()
            .gap(theme.space(2.))
            .children(person.map(|person| {
                let initial = person.display_name.to_string();
                div()
                    .flex()
                    .items_center()
                    .gap(theme.space(3.))
                    .child(style::with_presence(
                        crate::avatars::with_picture(
                            Avatar::new("info.person.avatar")
                                .size(AvatarSize::Lg)
                                .initials(initial)
                                .aria_label(person.display_name.clone()),
                            &person.user_id,
                            cx,
                        ),
                        40.,
                        style::shown_presence(person.presence, person.tag),
                        theme.colors.background,
                        cx,
                    ))
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .truncate()
                                    .type_style(style::TITLE, &theme)
                                    .text_color(theme.colors.foreground)
                                    .child(person.display_name.clone()),
                            )
                            .children(person.position.clone().map(|position| {
                                div()
                                    .truncate()
                                    .type_style(style::UI, &theme)
                                    .text_color(muted)
                                    .child(position)
                            })),
                    )
            }))
            .when(!direct, |about| {
                about.child(
                    div()
                        .group("info-name")
                        .flex()
                        .items_center()
                        .gap(theme.space(1.5))
                        .type_style(style::TITLE, &theme)
                        .text_color(theme.colors.foreground)
                        .children(kind_icon.map(|glyph| {
                            lucide(glyph)
                                .size(scaled(&theme, metrics::ICON))
                                .text_color(muted)
                        }))
                        .child(div().min_w_0().child(channel.name.clone()))
                        .when(may_edit && kind_icon.is_some(), |row| {
                            row.child(pencil("info-name", ChannelField::Name, cx))
                        }),
                )
            })
            .children(channel.purpose.clone().map(|text| {
                div()
                    .group("info-purpose")
                    .flex()
                    .items_start()
                    .gap(theme.space(1.5))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .type_style(style::BODY, &theme)
                            .text_color(theme.colors.foreground)
                            .child(text),
                    )
                    .when(may_edit && kind_icon.is_some(), |row| {
                        row.child(pencil("info-purpose", ChannelField::Purpose, cx))
                    })
            }))
            .when(
                may_edit && kind_icon.is_some() && channel.purpose.is_none(),
                |about| {
                    about.child(div().flex().child(add_text(
                        "info.add-purpose",
                        ChannelField::Purpose,
                        cx,
                    )))
                },
            )
            .children(channel.header.clone().map(|text| {
                // Rendered, as Mattermost shows it, not its Markdown source.
                let link_view = cx.weak_entity();
                div()
                    .group("info-header")
                    .flex()
                    .items_start()
                    .gap(theme.space(1.5))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .type_style(style::UI, &theme)
                            .text_color(muted)
                            .child(crate::links::markdown_body(
                                "info.header.body",
                                &text,
                                &[],
                                move |url, _, cx| {
                                    let url = url.clone();
                                    link_view
                                        .update(cx, |this, cx| this.open_post_link(url, cx))
                                        .ok();
                                },
                                None,
                                cx,
                            )),
                    )
                    .when(may_edit, |row| {
                        row.child(pencil("info-header", ChannelField::Header, cx))
                    })
            }))
            .when(may_edit && channel.header.is_none(), |about| {
                about.child(div().flex().child(add_text(
                    "info.add-header",
                    ChannelField::Header,
                    cx,
                )))
            })
            // The end of its address, which Rename channel edits, as the
            // official About area shows it.
            .children(
                channel
                    .link
                    .as_ref()
                    .filter(|_| kind_icon.is_some())
                    .and_then(|link| link.rsplit('/').next())
                    .filter(|handle| !handle.is_empty())
                    .map(|handle| {
                        div()
                            .type_style(style::META, &theme)
                            .text_color(muted)
                            .child(t!("pane-channel-handle", handle = handle.to_string()))
                    }),
            )
            // Who made it and when (#1567), which Mattermost shows only at
            // the very top of the channel's history.
            .children(channel.created.clone().map(|line| {
                div()
                    .type_style(style::META, &theme)
                    .text_color(muted)
                    .child(line)
            }))
            // As in Mattermost, for people who script against the API or
            // report a problem.
            .child(
                div()
                    .type_style(style::META, &theme)
                    .text_color(muted)
                    .child(t!("pane-channel-id", id = channel.id.to_string())),
            )
    }

    fn channel_info_actions(
        &self,
        channel: &ChannelModel,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        // Every action here names this channel: a click can come after the
        // pane moved on to another.
        let info_id = channel.id.clone();
        let theme = UiTheme::read(cx).clone();
        let muted = theme.colors.muted_foreground;
        let kind_icon = match channel.kind {
            ChannelKind::Public => Some(LucideIcon::Hash),
            ChannelKind::Private => Some(LucideIcon::Lock),
            ChannelKind::Direct { .. } | ChannelKind::Group { .. } => None,
        };
        let chip = |id: &'static str, text: SharedString, glyph: LucideIcon, on: bool| {
            Button::new(id)
                .variant(if on {
                    ButtonVariant::Secondary
                } else {
                    ButtonVariant::Outline
                })
                .size(ButtonSize::Sm)
                .aria_label(text.clone())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(theme.space(1.5))
                        .child(
                            lucide(glyph)
                                .size(scaled(&theme, metrics::ICON_SMALL))
                                .text_color(if on { theme.colors.foreground } else { muted }),
                        )
                        .child(text),
                )
        };
        let channel_id = channel.id.clone();
        let (favorite_id, mute_id) = (channel_id.clone(), channel_id.clone());
        let (favorite, is_muted) = (channel.favorite, channel.muted);
        let leave = self.leave.clone();
        let actions = div()
            .flex()
            .flex_wrap()
            .gap(theme.space(2.))
            .child(
                chip(
                    "info.favorite",
                    if favorite {
                        t!("pane-favorited")
                    } else {
                        t!("pane-favorite")
                    },
                    LucideIcon::Star,
                    favorite,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let favorite = !favorite;
                    this.mutate_info(|channel| channel.favorite = favorite, cx);
                    cx.emit(RightPaneEvent::ToggleFavorite {
                        channel: favorite_id.clone(),
                        favorite,
                    });
                })),
            )
            .child(
                chip(
                    "info.mute",
                    if is_muted {
                        t!("pane-muted")
                    } else {
                        t!("pane-mute")
                    },
                    if is_muted {
                        LucideIcon::BellOff
                    } else {
                        LucideIcon::Bell
                    },
                    is_muted,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let muted = !is_muted;
                    this.mutate_info(|channel| channel.muted = muted, cx);
                    cx.emit(RightPaneEvent::ToggleMute {
                        channel: mute_id.clone(),
                        muted,
                    });
                })),
            )
            .child(
                chip(
                    "info.pinned",
                    t!("pane-pinned-count", count = channel.pinned),
                    LucideIcon::Pin,
                    false,
                )
                .on_click(cx.listener({
                    let id = info_id.clone();
                    move |_, _, _, cx| cx.emit(RightPaneEvent::OpenPinned(id.clone()))
                })),
            )
            .child(
                chip(
                    "info.files",
                    if channel.files > 0 {
                        t!("pane-files-count", count = channel.files)
                    } else {
                        t!("pane-files")
                    },
                    LucideIcon::Paperclip,
                    false,
                )
                .on_click(cx.listener({
                    let id = info_id.clone();
                    move |_, _, _, cx| cx.emit(RightPaneEvent::OpenChannelFiles(id.clone()))
                })),
            )
            // As in Mattermost's channel info: its notification preferences
            // and its link.
            .child(
                chip(
                    "info.notifications",
                    t!("pane-notifications"),
                    LucideIcon::BellRing,
                    false,
                )
                .on_click(cx.listener({
                    let id = info_id.clone();
                    move |_, _, _, cx| cx.emit(RightPaneEvent::OpenChannelNotifications(id.clone()))
                })),
            )
            .child({
                let channel_id = channel_id.clone();
                chip(
                    "info.copy-link",
                    t!("pane-copy-link"),
                    LucideIcon::Link,
                    false,
                )
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(RightPaneEvent::CopyChannelLink(channel_id.clone()))
                }))
            });
        let note = crate::user_notes::editable(cx).then(|| Self::channel_note(channel, &theme, cx));
        let only_for_me = Self::only_for_me(channel, &theme, cx);
        let tasks = Self::channel_tasks(channel, &theme, cx);
        // Leaving sits on its own line, away from the toggles.
        div()
            .flex()
            .flex_col()
            .gap(theme.space(2.))
            .items_start()
            .child(actions)
            .children(note)
            .children(only_for_me)
            .children(tasks)
            .when(kind_icon.is_some() && channel.rights.leave, |actions| {
                actions.child(
                    Button::new("info.leave")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .aria_label(t!("pane-leave-channel"))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(theme.space(1.5))
                                .text_color(theme.colors.destructive)
                                .child(
                                    lucide(LucideIcon::LogOut)
                                        .size(scaled(&theme, metrics::ICON_SMALL))
                                        .text_color(theme.colors.destructive),
                                )
                                .child(t!("pane-leave")),
                        )
                        .on_click(move |_, window, cx| leave.open(window, cx)),
                )
            })
    }

    /// What changes the channel as a whole, one to a line, as Mattermost's
    /// channel settings have them; only what this user may do.
    fn channel_tasks(
        channel: &ChannelModel,
        theme: &UiTheme,
        cx: &mut Context<Self>,
    ) -> Vec<Button> {
        crate::channel::ChannelTask::of(channel)
            .into_iter()
            .map(|task| {
                let id = channel.id.clone();
                let color = if task == crate::channel::ChannelTask::Archive {
                    theme.colors.destructive
                } else {
                    theme.colors.foreground
                };
                let label = task.label(Some(channel));
                Button::new(gpui_kit::ElementId::Name(
                    format!("info.task.{task:?}").into(),
                ))
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Sm)
                .aria_label(label.clone())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(theme.space(1.5))
                        .text_color(color)
                        .children(task.icon().map(|glyph| {
                            lucide(glyph)
                                .size(scaled(theme, metrics::ICON_SMALL))
                                .text_color(color)
                        }))
                        .child(label),
                )
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(RightPaneEvent::ChannelTask(id.clone(), task))
                }))
            })
            .collect()
    }

    fn channel_info_members_header(
        &self,
        channel: &ChannelModel,
        managing: bool,
        manageable: bool,
        add_members: bool,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let theme = UiTheme::read(cx).clone();
        let muted = theme.colors.muted_foreground;
        let label = |text: String| {
            div()
                .type_style(style::LABEL, &theme)
                .text_color(muted)
                .child(text.to_uppercase())
        };
        let manage_channel = channel.id.clone();
        div()
            .flex()
            .items_center()
            .justify_between()
            .pb(theme.space(1.))
            .child(label(
                t!("pane-members", count = channel.members).to_string(),
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .min_w_0()
                    .items_center()
                    .gap(theme.space(1.))
                    // Only a whole list is copied: with some still
                    // to load, "all members" below comes first.
                    .when(channel.members_loaded, |row| {
                        let copied = self.members_copied.as_ref() == Some(&channel.id);
                        let copied_channel = channel.id.clone();
                        row.child(
                            Button::new("info.members.copy")
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Xs)
                                .aria_label(t!("pane-copy-members"))
                                .label(if copied {
                                    t!("pane-copied")
                                } else {
                                    t!("pane-copy-list")
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    // Made on the click, not on every draw.
                                    let Some(RightPaneContent::ChannelInfo(channel)) =
                                        &this.content
                                    else {
                                        return;
                                    };
                                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                                        member_list(&channel.profiles),
                                    ));
                                    this.members_copied = Some(copied_channel.clone());
                                    cx.notify();
                                    cx.spawn(async move |this, cx| {
                                        cx.background_executor()
                                            .timer(std::time::Duration::from_secs(2))
                                            .await;
                                        this.update(cx, |this, cx| {
                                            this.members_copied = None;
                                            cx.notify();
                                        })
                                        .ok();
                                    })
                                    .detach();
                                })),
                        )
                    })
                    .when(
                        channel.members_loaded && channel.profiles.len() > 1,
                        |row| {
                            let name = list_name(&channel.name);
                            row.child(
                                Button::new("info.members.mention-list")
                                    .variant(ButtonVariant::Ghost)
                                    .size(ButtonSize::Xs)
                                    .label(t!("pane-save-mention-list-short"))
                                    .aria_label(t!("pane-save-mention-list"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let Some(RightPaneContent::ChannelInfo(channel)) =
                                            &this.content
                                        else {
                                            return;
                                        };
                                        let ids = channel
                                            .profiles
                                            .iter()
                                            .map(|profile| profile.user_id.clone())
                                            .collect();
                                        cx.emit(RightPaneEvent::SaveMentionList {
                                            name: name.clone(),
                                            ids,
                                            partial: false,
                                        });
                                    })),
                            )
                        },
                    )
                    .when_some(
                        channel
                            .members_loaded
                            .then(|| email_list(&channel.profiles))
                            .filter(|(addresses, _)| !addresses.is_empty()),
                        |row, (_, missing)| {
                            let key: SharedString = format!("emails:{}", channel.id).into();
                            let copied = self.members_copied.as_ref() == Some(&key);
                            row.child(
                                Button::new("info.members.copy-emails")
                                    .variant(ButtonVariant::Ghost)
                                    .size(ButtonSize::Xs)
                                    .aria_label(t!("pane-copy-emails-detail"))
                                    .label(if !copied {
                                        t!("pane-copy-emails")
                                    } else if missing > 0 {
                                        t!("pane-emails-copied-some", missing = missing)
                                    } else {
                                        t!("pane-copied")
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        let Some(RightPaneContent::ChannelInfo(channel)) =
                                            &this.content
                                        else {
                                            return;
                                        };
                                        let (addresses, _) = email_list(&channel.profiles);
                                        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                                            addresses.join(", "),
                                        ));
                                        this.members_copied = Some(key.clone());
                                        cx.notify();
                                        cx.spawn(async move |this, cx| {
                                            cx.background_executor()
                                                .timer(std::time::Duration::from_secs(3))
                                                .await;
                                            this.update(cx, |this, cx| {
                                                this.members_copied = None;
                                                cx.notify();
                                            })
                                            .ok();
                                        })
                                        .detach();
                                    })),
                            )
                        },
                    )
                    .when(manageable, |row| {
                        row.child(
                            Button::new("info.members.manage")
                                .variant(if managing {
                                    ButtonVariant::Secondary
                                } else {
                                    ButtonVariant::Ghost
                                })
                                .size(ButtonSize::Xs)
                                .label(if managing {
                                    t!("pane-manage-done")
                                } else {
                                    t!("pane-manage")
                                })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.managing_members = if managing {
                                        None
                                    } else {
                                        Some(manage_channel.clone())
                                    };
                                    cx.notify();
                                })),
                        )
                    })
                    .when(add_members, |row| {
                        row.child(
                            Button::new("info.members.add")
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Xs)
                                .aria_label(t!("pane-add-members"))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(theme.space(1.))
                                        .child(
                                            lucide(LucideIcon::UserPlus)
                                                .size(scaled(&theme, metrics::ICON_SMALL))
                                                .text_color(theme.colors.foreground),
                                        )
                                        .child(t!("pane-add")),
                                )
                                .on_click(cx.listener({
                                    let add_to = channel.id.clone();
                                    move |_, _, _, cx| {
                                        cx.emit(RightPaneEvent::AddMembers(add_to.clone()))
                                    }
                                })),
                        )
                    }),
            )
    }

    fn channel_info(
        &self,
        channel: &ChannelModel,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let muted = theme.colors.muted_foreground;
        let is_channel = matches!(channel.kind, ChannelKind::Public | ChannelKind::Private);
        let direct = matches!(channel.kind, ChannelKind::Direct { .. }) && channel.person.is_some();
        let manage_members = is_channel && channel.rights.members && !channel.archived;
        let add_members =
            manage_members || matches!(channel.kind, crate::sidebar::ChannelKind::Group { .. });
        let me = self.me.clone();
        let me_username = self.me_username.clone();
        let can_manage = channel.rights.roles && !channel.archived;
        let manageable = is_channel && (can_manage || manage_members);
        let managing = manageable && self.managing_members.as_ref() == Some(&channel.id);
        let typed = self.member_filter.read(cx).value().trim().to_lowercase();
        let query = (is_channel && self.member_filter_channel == channel.id).then_some(typed);
        let admin_ids: std::collections::HashSet<&str> =
            channel.admins.iter().map(AsRef::as_ref).collect();
        let mut shown: Vec<(usize, bool)> = channel
            .profiles
            .iter()
            .enumerate()
            .filter(|(_, profile)| {
                query.as_deref().is_none_or(|query| {
                    profile.display_name.to_lowercase().contains(query)
                        || profile.username.to_lowercase().contains(query)
                })
            })
            .map(|(ix, profile)| (ix, admin_ids.contains(profile.user_id.as_str())))
            .collect();
        shown.sort_by_cached_key(|&(ix, _)| channel.profiles[ix].display_name.to_lowercase());
        let (admins, others): (Vec<_>, Vec<_>) = shown.into_iter().partition(|(_, admin)| *admin);
        let sections = if is_channel {
            let (online, offline): (Vec<_>, Vec<_>) = others
                .into_iter()
                .partition(|&(ix, _)| around(channel.profiles[ix].presence));
            vec![
                (t!("pane-channel-admins"), admins),
                (t!("pane-members-online", count = online.len()), online),
                (t!("pane-members-offline", count = offline.len()), offline),
            ]
        } else {
            vec![(
                SharedString::default(),
                admins.into_iter().chain(others).collect(),
            )]
        };
        let has_local_times = !direct && self.local_times(channel, cx).is_some();
        let mut entries: Vec<InfoEntry> = Vec::new();
        if channel.archived {
            entries.push(InfoEntry::ArchivedNote);
        }
        entries.push(InfoEntry::About);
        entries.push(InfoEntry::Actions);
        if !direct {
            if has_local_times {
                entries.push(InfoEntry::LocalTimes);
            }
            entries.push(InfoEntry::MembersHeader);
            if is_channel {
                entries.push(InfoEntry::MembersFilter);
            }
            if managing && channel.rights.guests_only_removable {
                entries.push(InfoEntry::MembersGuestHint);
            }
            for (title, profiles) in sections {
                if !profiles.is_empty() && !title.is_empty() {
                    entries.push(InfoEntry::SectionHeading(title));
                }
                for (profile_ix, admin) in profiles {
                    let profile = &channel.profiles[profile_ix];
                    let others = if me_username.is_empty() {
                        profile.display_name != me
                    } else {
                        profile.username != me_username
                    };
                    let roles = can_manage && others;
                    let removable = manage_members
                        && others
                        && (!channel.rights.group_synced
                            || profile.tag == Some(crate::profile::AuthorTag::Bot))
                        && (!channel.rights.guests_only_removable
                            || profile.tag == Some(crate::profile::AuthorTag::Guest));
                    entries.push(InfoEntry::Member {
                        profile_ix,
                        admin,
                        roles,
                        removable,
                    });
                }
            }
            if channel.profiles.len() < channel.members {
                entries.push(InfoEntry::LoadAllMembers);
            }
        }
        let total = entries.len();
        let info_key: InfoKey = (channel.id.clone(), query, managing);
        let info_list = {
            let mut slot = self.info_state.borrow_mut();
            if slot.0 != info_key {
                slot.0 = info_key;
                slot.1.reset(total);
            } else {
                fit_list(&slot.1, total);
            }
            slot.1.clone()
        };
        let entries_rc = std::rc::Rc::new(entries);
        let channel_rc = std::rc::Rc::new(channel.clone());
        let view = cx.entity().downgrade();
        let pad_edge = theme.space(4.);
        let gap_section = theme.space(5.);
        let gap_row = theme.space(1.);
        div().id("right-pane.info").size_full().child(
            gpui_kit::list(
                info_list,
                cx.processor(move |this, index, _, cx| {
                    let Some(entry) = entries_rc.get(index) else {
                        return div().into_any_element();
                    };
                    let top = if index == 0 { pad_edge } else { px(0.) };
                    let bottom = if index + 1 == total { pad_edge } else { px(0.) };
                    let body: gpui_kit::AnyElement = match entry {
                        InfoEntry::ArchivedNote => div()
                            .pb(gap_section)
                            .child(archived_note(
                                channel_rc.id.clone(),
                                channel_rc.rights.unarchive,
                                &theme,
                                cx,
                            ))
                            .into_any_element(),
                        InfoEntry::About => div()
                            .pb(gap_section)
                            .child(this.channel_info_about(&channel_rc, cx))
                            .into_any_element(),
                        InfoEntry::Actions => div()
                            .when(!direct, |el| el.pb(gap_section))
                            .child(this.channel_info_actions(&channel_rc, cx))
                            .into_any_element(),
                        InfoEntry::LocalTimes => div()
                            .when_some(this.local_times(&channel_rc, cx), |el, times| {
                                el.pb(gap_section).child(times)
                            })
                            .into_any_element(),
                        InfoEntry::MembersHeader => div()
                            .pb(gap_row)
                            .child(this.channel_info_members_header(
                                &channel_rc,
                                managing,
                                manageable,
                                add_members,
                                cx,
                            ))
                            .into_any_element(),
                        InfoEntry::MembersFilter => div()
                            .pb(gap_row)
                            .child(
                                Input::new(&this.member_filter)
                                    .aria_label(t!("pane-search-members"))
                                    .mb(theme.space(1.)),
                            )
                            .into_any_element(),
                        InfoEntry::MembersGuestHint => div()
                            .pb(gap_row)
                            .mb(theme.space(1.))
                            .type_style(style::META, &theme)
                            .text_color(theme.colors.muted_foreground)
                            .child(t!("pane-guests-only-removable"))
                            .into_any_element(),
                        InfoEntry::SectionHeading(title) => div()
                            .pt(theme.space(2.))
                            .pb(gap_row)
                            .child(
                                div()
                                    .type_style(style::LABEL, &theme)
                                    .text_color(muted)
                                    .child(title.to_uppercase()),
                            )
                            .into_any_element(),
                        InfoEntry::Member {
                            profile_ix,
                            admin,
                            roles,
                            removable,
                        } => {
                            let Some(profile) = channel_rc.profiles.get(*profile_ix) else {
                                return div().into_any_element();
                            };
                            div()
                                .pb(gap_row)
                                .child(Self::member_row(
                                    profile,
                                    &channel_rc.id,
                                    *admin,
                                    (*roles, *removable),
                                    managing,
                                    &view,
                                    cx,
                                ))
                                .into_any_element()
                        }
                        InfoEntry::LoadAllMembers => {
                            let cid = channel_rc.id.clone();
                            div()
                                .pt(gap_row)
                                .child(
                                    Button::new("info.members.all")
                                        .variant(ButtonVariant::Ghost)
                                        .size(ButtonSize::Sm)
                                        .label(t!("pane-all-members", count = channel_rc.members))
                                        .on_click(cx.listener(move |_, _, _, cx| {
                                            cx.emit(RightPaneEvent::LoadMembers(cid.clone()))
                                        })),
                                )
                                .into_any_element()
                        }
                    };
                    div()
                        .w_full()
                        .px(pad_edge)
                        .pt(top)
                        .pb(bottom)
                        .child(body)
                        .into_any_element()
                }),
            )
            .size_full(),
        )
    }

    /// The members' clocks, grouped, when they are in more than one
    /// (#1532); night-time ones dimmed with a moon. It counts only the
    /// members loaded with a time zone, and says so when that is not all of
    /// them.
    fn local_times(&self, channel: &ChannelModel, cx: &App) -> Option<gpui_kit::Div> {
        let now = jiff::Timestamp::now();
        let bucket = now.as_second().div_euclid(60);
        let (times, overlap) = {
            let mut cache = self.clock_cache.borrow_mut();
            if let Some((id, cached_gen, cached_bucket, times, overlap)) = cache.as_ref()
                && *id == channel.id
                && *cached_gen == self.profiles_gen
                && *cached_bucket == bucket
            {
                (times.clone(), *overlap)
            } else {
                let (times, overlap) = crate::profile::channel_clock_summary(
                    &channel.profiles,
                    now,
                    crate::clock::now().time_zone(),
                );
                *cache = Some((
                    channel.id.clone(),
                    self.profiles_gen,
                    bucket,
                    times.clone(),
                    overlap,
                ));
                (times, overlap)
            }
        };
        if times.len() < 2 {
            return None;
        }
        let theme = UiTheme::read(cx);
        let clock = crate::settings::ClockFormat::current(cx);
        let muted = theme.colors.muted_foreground;
        let known: usize = times.iter().map(|time| time.people).sum();
        let partial = known < channel.members;
        Some(
            div()
                .flex()
                .flex_col()
                .gap(theme.space(1.5))
                .child(
                    div()
                        .type_style(style::LABEL, theme)
                        .text_color(muted)
                        .child(t!("pane-local-times").to_uppercase()),
                )
                .child(div().flex().flex_wrap().gap(theme.space(1.5)).children(
                    times.into_iter().map(|time| {
                        let color = if time.late {
                            muted
                        } else {
                            theme.colors.foreground
                        };
                        div()
                            .flex()
                            .items_center()
                            .gap(theme.space(1.))
                            .px(theme.space(2.))
                            .py(theme.space(0.5))
                            .rounded(theme.radius.md)
                            .border_1()
                            .border_color(theme.colors.border)
                            .type_style(style::META, theme)
                            .text_color(color)
                            .child(
                                lucide(if time.late {
                                    LucideIcon::Moon
                                } else {
                                    LucideIcon::Sun
                                })
                                .size(scaled(theme, metrics::ICON_TINY))
                                .text_color(muted),
                            )
                            .child(t!(
                                "pane-local-time",
                                time = clock.format(time.minutes),
                                count = time.people
                            ))
                    }),
                ))
                // The hours everyone here is at work (#1803).
                .children(overlap.map(|hours| {
                    div()
                        .flex()
                        .items_center()
                        .gap(theme.space(1.))
                        .type_style(style::META, theme)
                        .text_color(muted)
                        .child(
                            lucide(LucideIcon::Briefcase)
                                .size(scaled(theme, metrics::ICON_TINY))
                                .text_color(muted),
                        )
                        .child(match hours {
                            Some((start, end)) => t!(
                                "pane-work-hours",
                                start = clock.format(start),
                                end = clock.format(end)
                            ),
                            None => t!("pane-work-hours-none"),
                        })
                }))
                .when(partial, |block| {
                    block.child(
                        div()
                            .type_style(style::META, theme)
                            .text_color(muted)
                            .child(t!(
                                "pane-local-times-partial",
                                known = known,
                                count = channel.members
                            )),
                    )
                }),
        )
    }

    /// One member: avatar with presence, name and handle, opening the
    /// profile card.
    /// The right-click menu of a member the user manages: their admin role
    /// and removing them (#208).
    fn member_items(
        view: &gpui_kit::WeakEntity<Self>,
        channel_id: &SharedString,
        profile: &UserProfile,
        admin: bool,
        (roles, removable): (bool, bool),
    ) -> Vec<MenuItem> {
        let (role_view, role_user) = (view.clone(), profile.user_id.clone());
        let (view, user_id) = (view.clone(), profile.user_id.clone());
        let (role_channel, channel_id) = (channel_id.clone(), channel_id.clone());
        let role = if admin {
            t!("pane-remove-admin")
        } else {
            t!("pane-make-admin")
        };
        let mut items = Vec::new();
        if roles {
            items.push(
                MenuItem::new("info.member.admin", role).on_click(move |_, _, cx| {
                    let event = RightPaneEvent::SetChannelAdmin {
                        channel_id: role_channel.clone(),
                        user_id: role_user.clone(),
                        admin: !admin,
                    };
                    role_view.update(cx, |_, cx| cx.emit(event)).ok();
                }),
            );
        }
        if removable {
            items.push(
                MenuItem::new("info.member.remove", t!("pane-remove-member"))
                    .destructive()
                    .on_click(move |_, _, cx| {
                        let event = RightPaneEvent::RemoveMember {
                            channel_id: channel_id.clone(),
                            user_id: user_id.clone(),
                        };
                        view.update(cx, |_, cx| cx.emit(event)).ok();
                    }),
            );
        }
        items
    }

    /// One member, with an Admin badge for a channel admin. `roles` (a
    /// channel admin's) and `removable` (managing members) fill its
    /// right-click menu, [`Self::member_items`].
    #[allow(clippy::too_many_arguments)]
    fn member_row(
        profile: &UserProfile,
        channel_id: &SharedString,
        admin: bool,
        (roles, removable): (bool, bool),
        managing: bool,
        view: &gpui_kit::WeakEntity<Self>,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let menu_view = view.clone();
        let menu_profile = profile.clone();
        let menu_channel = channel_id.clone();
        let theme = UiTheme::read(cx).clone();
        let initial = profile.display_name.to_string();
        let username = profile.username.clone();
        let (row_profile, card_profile) = (profile.clone(), profile.clone());
        let (message_view, mention_view) = (view.clone(), view.clone());
        popover(gpui_kit::ElementId::Name(
            format!("info.member.{username}.popover").into(),
        ))
        .offset(px(4.))
        .trigger_with(move |_, _, cx| {
            let (role_view, role_profile) = (menu_view.clone(), menu_profile.clone());
            let (menu_view, menu_profile) = (menu_view.clone(), menu_profile.clone());
            let (role_channel, menu_channel) = (menu_channel.clone(), menu_channel.clone());
            div()
                .id(gpui_kit::ElementId::Name(
                    format!("info.member.{}", row_profile.username).into(),
                ))
                .when(roles || removable, |row| {
                    row.on_mouse_down(
                        gpui_kit::MouseButton::Right,
                        move |event: &gpui_kit::MouseDownEvent, window, cx| {
                            let items = Self::member_items(
                                &menu_view,
                                &menu_channel,
                                &menu_profile,
                                admin,
                                (roles, removable),
                            );
                            let at = event.position;
                            menu_view
                                .update(cx, |this, cx| {
                                    this.open_menu(
                                        format!("member.{}", menu_profile.user_id),
                                        items,
                                        at,
                                        window,
                                        cx,
                                    )
                                })
                                .ok();
                        },
                    )
                })
                .h(scaled(&theme, metrics::ROW_HEIGHT + 8.))
                .px(theme.space(2.))
                .rounded(theme.radius.md)
                .flex()
                .items_center()
                .gap(theme.space(3.))
                .cursor_pointer()
                .hover(|style| style.bg(theme.colors.accent))
                .child(style::with_presence(
                    crate::avatars::with_picture(
                        Avatar::new(gpui_kit::ElementId::Name(
                            format!("info.member.{}.avatar", row_profile.username).into(),
                        ))
                        .size(AvatarSize::Sm)
                        .initials(initial.clone())
                        .aria_label(row_profile.display_name.clone()),
                        &row_profile.user_id,
                        cx,
                    ),
                    24.,
                    style::shown_presence(row_profile.presence, row_profile.tag),
                    theme.colors.background,
                    cx,
                ))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .type_style(style::UI, &theme)
                        .text_color(theme.colors.foreground)
                        .child(row_profile.display_name.clone()),
                )
                .children(crate::profile::note_mark(&row_profile.user_id, cx))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .type_style(style::META, &theme)
                        .text_color(theme.colors.muted_foreground)
                        .child(format!("@{}", row_profile.username)),
                )
                .when(managing && (roles || removable), |row| {
                    let (menu_view, menu_profile) = (role_view, role_profile);
                    let menu_channel = role_channel;
                    // The row's own press opens the profile card; the role
                    // button keeps its press to itself.
                    row.child(div().flex_1()).child(
                        div()
                            .flex_shrink_0()
                            .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation()
                            })
                            .child(
                                Button::new(gpui_kit::ElementId::Name(
                                    format!("info.member.{}.role", row_profile.username).into(),
                                ))
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Xs)
                                .flex_shrink_0()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(theme.space(1.))
                                        .child(if admin {
                                            t!("pane-admin")
                                        } else {
                                            t!("pane-member")
                                        })
                                        .child(
                                            lucide(LucideIcon::ChevronDown)
                                                .size(scaled(&theme, metrics::ICON_SMALL))
                                                .text_color(theme.colors.muted_foreground),
                                        ),
                                )
                                .opens_menu()
                                .on_click(
                                    move |event: &gpui_kit::ClickEvent, window, cx| {
                                        cx.stop_propagation();
                                        let items = Self::member_items(
                                            &menu_view,
                                            &menu_channel,
                                            &menu_profile,
                                            admin,
                                            (roles, removable),
                                        );
                                        let at = event.position();
                                        menu_view
                                            .update(cx, |this, cx| {
                                                this.open_menu(
                                                    format!("member.{}", menu_profile.user_id),
                                                    items,
                                                    at,
                                                    window,
                                                    cx,
                                                )
                                            })
                                            .ok();
                                    },
                                ),
                            ),
                    )
                })
                .when(admin && !(managing && (roles || removable)), |row| {
                    row.child(
                        Badge::new(t!("pane-admin"))
                            .variant(BadgeVariant::Secondary)
                            .flex_shrink_0()
                            .h(theme.space(4.5))
                            .px(theme.space(1.5))
                            .text_size(theme.text(10.)),
                    )
                })
                // Their clock, where it differs from the user's, so whom to
                // ask is clear without opening each card (#1713).
                .when_some(
                    (!managing)
                        .then(|| row_profile.time_zone.clone())
                        .flatten()
                        .filter(|_| row_profile.tag != Some(crate::profile::AuthorTag::Bot))
                        .and_then(|zone| {
                            crate::profile::clock_elsewhere(
                                &zone,
                                &crate::clock::zone(),
                                jiff::Timestamp::now(),
                            )
                        }),
                    |row, (minutes, late)| {
                        let time = crate::settings::ClockFormat::current(cx).format(minutes);
                        row.child(div().flex_1()).child(
                            div()
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .gap(theme.space(1.))
                                .type_style(style::META, &theme)
                                .text_color(theme.colors.muted_foreground)
                                .when(late, |time| {
                                    time.child(
                                        lucide(LucideIcon::Moon)
                                            .size(scaled(&theme, metrics::ICON_SMALL)),
                                    )
                                })
                                .child(t!("pane-member-local-time", time = time)),
                        )
                    },
                )
                .into_any_element()
        })
        .content(move |_, _, cx| {
            let (message_profile, mention_profile) = (card_profile.clone(), card_profile.clone());
            let (message_view, mention_view) = (message_view.clone(), mention_view.clone());
            let channel_view = mention_view.clone();
            if card_profile.attributes.is_none() {
                let (view, user_id) = (message_view.clone(), card_profile.user_id.clone());
                cx.defer(move |cx| {
                    view.update(cx, |_, cx| cx.emit(RightPaneEvent::ProfileShown(user_id)))
                        .ok();
                });
            }
            let (close_message, close_mention, close_view) =
                (cx.entity(), cx.entity(), cx.entity());
            let (view_view, view_profile) = (mention_view.clone(), card_profile.clone());
            let (add_view, add_profile, close_add) =
                (mention_view.clone(), card_profile.clone(), cx.entity());
            let own = card_profile.own;
            let (close_status, close_card) = (cx.entity(), cx.entity());
            profile_card(
                &username,
                &card_profile,
                ProfileActions {
                    on_message: Box::new(move |window, cx| {
                        close_message.update(cx, |state, cx| state.dismiss(window, cx));
                        let event = RightPaneEvent::OpenDirect {
                            user_id: message_profile.user_id.clone(),
                            username: message_profile.username.clone(),
                            display_name: message_profile.display_name.clone(),
                        };
                        message_view.update(cx, |_, cx| cx.emit(event)).ok();
                    }),
                    on_mention: Box::new(move |window, cx| {
                        close_mention.update(cx, |state, cx| state.dismiss(window, cx));
                        if own {
                            window.dispatch_action(Box::new(crate::profile::EditProfile), cx);
                            return;
                        }
                        let event = RightPaneEvent::Mention(mention_profile.username.clone());
                        mention_view.update(cx, |_, cx| cx.emit(event)).ok();
                    }),
                    on_view: Some(Box::new(move |window, cx| {
                        close_view.update(cx, |state, cx| state.dismiss(window, cx));
                        let event = RightPaneEvent::ViewProfile(view_profile.clone());
                        view_view.update(cx, |_, cx| cx.emit(event)).ok();
                    })),
                    on_add_to_channel: (!own).then(|| -> crate::profile::ProfileAction {
                        Box::new(move |window, cx| {
                            close_add.update(cx, |state, cx| state.dismiss(window, cx));
                            let event = RightPaneEvent::AddToChannel(add_profile.clone());
                            add_view.update(cx, |_, cx| cx.emit(event)).ok();
                        })
                    }),
                    on_set_status: own.then(|| -> crate::profile::ProfileAction {
                        Box::new(move |window, cx| {
                            close_status.update(cx, |state, cx| state.dismiss(window, cx));
                            window.dispatch_action(Box::new(crate::profile::SetStatus), cx);
                        })
                    }),
                    on_close: Box::new(move |window, cx| {
                        close_card.update(cx, |state, cx| state.dismiss(window, cx));
                    }),
                    channel: Some(Box::new({
                        let view = channel_view;
                        move |cx| match &view.upgrade()?.read(cx).content {
                            Some(RightPaneContent::ChannelInfo(channel)) => {
                                Some(channel.id.clone())
                            }
                            Some(RightPaneContent::Thread(thread)) => {
                                Some(thread.channel_id.clone())
                            }
                            _ => None,
                        }
                    })),
                },
                cx,
            )
        })
    }

    /// "Send without a file?" before a reply that mentions one (#1492).
    fn no_attachment_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let view = cx.entity().downgrade();
        crate::channel::check_dialog(
            "pane.no-file",
            &self.no_attachment,
            crate::channel::CheckTexts::no_file(),
            window,
            cx,
        )
        .on_ok(move |_, window, cx| {
            view.update(cx, |this, cx| {
                if let Some(text) = this.held_reply.take() {
                    this.reply_checked(text, window, cx);
                }
            })
            .ok();
            true
        })
    }

    /// "You just sent this" before a repeated reply (#1537).
    fn duplicate_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let view = cx.entity().downgrade();
        crate::channel::check_dialog(
            "pane.duplicate",
            &self.duplicate,
            crate::channel::CheckTexts::duplicate(),
            window,
            cx,
        )
        .on_ok(move |_, window, cx| {
            view.update(cx, |this, cx| {
                if let Some(text) = this.held_reply.take() {
                    this.reply_unchecked(text, window, cx);
                }
            })
            .ok();
            true
        })
    }

    /// "Reply to a quiet thread?" (#1810).
    fn quiet_thread_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let view = cx.entity().downgrade();
        let days = self.quiet_days;
        let texts = crate::channel::CheckTexts {
            title: t!("pane-quiet-title"),
            description: if days >= 60 {
                t!("pane-quiet-months", count = days / 30)
            } else {
                t!("pane-quiet-days", count = days)
            },
            back: t!("chan-no-file-back"),
            send: t!("pane-quiet-send"),
        };
        crate::channel::check_dialog("pane.quiet", &self.quiet_thread, texts, window, cx).on_ok(
            move |_, window, cx| {
                view.update(cx, |this, cx| {
                    if let Some(text) = this.held_reply.take() {
                        this.reply_past_quiet(text, window, cx);
                    }
                })
                .ok();
                true
            },
        )
    }

    /// "Send to this channel?" before a reply (#1669).
    fn guard_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let view = cx.entity().downgrade();
        let name = self.guarded_channel(cx).unwrap_or_default().to_string();
        let texts = crate::channel::CheckTexts {
            title: t!("chan-guard-title", channel = name.clone()),
            description: t!("chan-guard-description", channel = name),
            back: t!("chan-no-file-back"),
            send: t!("chan-guard-send"),
        };
        crate::channel::check_dialog("pane.guard", &self.send_guard, texts, window, cx).on_ok(
            move |_, window, cx| {
                view.update(cx, |this, cx| {
                    if let Some(text) = this.held_reply.take() {
                        this.reply_past_guard(text, window, cx);
                    }
                })
                .ok();
                true
            },
        )
    }

    /// "This looks like a secret" before a reply (#1504).
    fn secret_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let view = cx.entity().downgrade();
        crate::channel::check_dialog(
            "pane.secret",
            &self.secret_check,
            crate::channel::CheckTexts::secret(),
            window,
            cx,
        )
        .on_ok(move |_, window, cx| {
            view.update(cx, |this, cx| {
                if let Some(text) = this.held_reply.take() {
                    this.reply_past_secret(text, window, cx);
                }
            })
            .ok();
            true
        })
    }

    /// "Leave #design?" with the action named in the button.
    fn leave_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let name: SharedString = match self.content.as_ref() {
            Some(RightPaneContent::ChannelInfo(channel)) => format!("#{}", channel.name).into(),
            _ => t!("pane-leave-this-channel"),
        };
        // A private channel needs an invite to come back (#2043).
        let (private, mute_id) = match self.content.as_ref() {
            Some(RightPaneContent::ChannelInfo(channel)) => (
                channel.kind == ChannelKind::Private,
                (!channel.muted).then(|| channel.id.clone()),
            ),
            _ => (false, None),
        };
        let mute_id = mute_id.filter(|_| private);
        let handle = self.leave.clone();
        let popup = dialog_popup("channel.leave.popup", t!("pane-leave-channel"), cx)
            .child(
                dialog_title("channel.leave.title", cx)
                    .child(t!("pane-leave-title", name = name.to_string())),
            )
            .child(
                dialog_description("channel.leave.description", cx).child(if private {
                    t!("pane-leave-description-private")
                } else {
                    t!("pane-leave-description")
                }),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(theme.space(2.))
                    .pt(theme.space(2.))
                    .child(
                        alert_dialog_cancel("channel.leave.cancel")
                            .variant(ButtonVariant::Outline)
                            .label(t!("pane-leave-cancel")),
                    )
                    .when_some(mute_id, |row, channel| {
                        row.child(
                            Button::new("channel.leave.mute")
                                .variant(ButtonVariant::Outline)
                                .label(t!("pane-leave-mute-instead"))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    handle.close(window, cx);
                                    this.mutate_info(|channel| channel.muted = true, cx);
                                    cx.emit(RightPaneEvent::ToggleMute {
                                        channel: channel.clone(),
                                        muted: true,
                                    });
                                })),
                        )
                    })
                    .child(
                        alert_dialog_action("channel.leave.confirm")
                            .variant(ButtonVariant::Destructive)
                            .label(t!("pane-leave")),
                    ),
            );
        let view = cx.entity().downgrade();
        alert_dialog("channel.leave", &self.leave, popup, window, cx).on_ok(move |_, _, cx| {
            view.update(cx, |this, cx| {
                if let Some(RightPaneContent::ChannelInfo(channel)) = this.content.as_ref() {
                    cx.emit(RightPaneEvent::Leave(channel.id.clone()));
                }
            })
            .ok();
            true
        })
    }
}

/// What a filtered Saved or Pinned list says when nothing matches.
fn filter_empty() -> (LucideIcon, SharedString, SharedString) {
    (
        LucideIcon::Funnel,
        t!("pane-filter-empty"),
        t!("pane-filter-empty-detail"),
    )
}

/// A listed post's text, author and channel, lowercased, for the filter
/// (#1511). A concealed burn-on-read post's text stays out, as in Find.
fn listed_text(item: &ListedPost) -> String {
    let post = &item.post;
    let body = if post.burn == Some(crate::channel::Burn::Concealed) {
        String::new()
    } else {
        crate::channel::plain_text(&post.body)
    };
    format!("{}\n{}\n{}", item.channel_name, post.author, body).to_lowercase()
}

/// Whether someone with `presence` is around: on, away for a moment, or
/// busy, but not signed off or out of office.
fn around(presence: crate::sidebar::Presence) -> bool {
    !matches!(
        presence,
        crate::sidebar::Presence::Offline | crate::sidebar::Presence::OutOfOffice
    )
}

/// Whether `text` holds every word of `query` (lowercased).
/// How long a thread whose last post was at `last_ms` has been quiet,
/// in days, once that is a month or more (#1810).
fn quiet_days(last_ms: i64, now_ms: i64) -> Option<i64> {
    const MONTH_DAYS: i64 = 30;
    let days = (now_ms - last_ms) / 86_400_000;
    (last_ms > 0 && days >= MONTH_DAYS).then_some(days)
}

fn listed_matches(text: &str, query: &str) -> bool {
    query.split_whitespace().all(|word| text.contains(word))
}

/// Cached view for [`RightPaneView`]'s thread transcript so composer typing
/// and dialog updates do not rebuild the message list.
struct ThreadTranscript {
    pane: gpui_kit::WeakEntity<RightPaneView>,
    last_gen: u64,
    _follow: gpui_kit::Subscription,
}

impl ThreadTranscript {
    fn new(pane: Entity<RightPaneView>, last_gen: u64, cx: &mut Context<Self>) -> Self {
        Self {
            last_gen,
            _follow: cx.observe(&pane, |this, pane, cx| {
                let current = pane.read(cx).thread_gen;
                if current != this.last_gen {
                    this.last_gen = current;
                    cx.notify();
                }
            }),
            pane: pane.downgrade(),
        }
    }
}

impl Render for ThreadTranscript {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(pane) = self.pane.upgrade() else {
            return div().into_any_element();
        };
        pane.update(cx, |this, cx| this.thread_transcript_body(cx))
    }
}

impl RightPaneView {
    pub(crate) fn any_dialog_open(&self, cx: &gpui_kit::App) -> bool {
        self.leave.is_open()
            || self.date_dialog.read(cx).is_open()
            || self.link_check.is_open()
            || self.source.is_open()
            || self.no_attachment.is_open()
            || self.duplicate.is_open()
            || self.quiet_thread.is_open()
            || self.reset_mine.is_open()
            || self.secret_check.is_open()
            || self.send_guard.is_open()
            || self.file_rename.read(cx).handle().is_open()
            || self.reply_editor.read(cx).handle().is_open()
            || self.discard.is_open()
            || self.ticks.is_open()
    }

    fn render_dialogs(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        div()
            .child(self.leave_dialog(window, cx))
            .child(self.link_check.dialog(
                "right-pane.link-check",
                cx.entity().downgrade(),
                |this| &mut this.link_check,
                Self::open_post_link,
                window,
                cx,
            ))
            .child(crate::source_view::source_dialog(
                "right-pane.source",
                &self.source,
                self.source_body.as_ref(),
                self.source_wide,
                window,
                cx,
            ))
            .child(self.no_attachment_dialog(window, cx))
            .child(self.duplicate_dialog(window, cx))
            .child(self.quiet_thread_dialog(window, cx))
            .child(self.reset_mine_dialog(window, cx))
            .child(self.secret_dialog(window, cx))
            .child(self.guard_dialog(window, cx))
            .child({
                let handle = self.file_rename.read(cx).handle().clone();
                let popup = dialog_popup("pane.file-rename.popup", t!("file-rename-title"), cx)
                    .child(self.file_rename.clone());
                crate::ui::dialog::dialog("pane.file-rename", &handle, popup, window, cx)
            })
            .child({
                let handle = self.reply_editor.read(cx).handle().clone();
                let popup = dialog_popup(
                    "saved-replies.editor.popup",
                    t!("saved-replies-edit-title"),
                    cx,
                )
                .child(self.reply_editor.clone());
                crate::ui::dialog::dialog("saved-replies.editor", &handle, popup, window, cx)
            })
            .child(self.discard_dialog(window, cx))
            .child(tick_tasks::dialog(self, window, cx))
            .into_any_element()
    }
}

impl Render for RightPaneView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.composer_cap = style::composer_cap(window, self.previewing);
        self.watch_burns(cx);
        if std::mem::take(&mut self.clear_list_filter) {
            self.list_filter
                .update(cx, |filter, cx| filter.set_value("", window, cx));
        }
        let ready = match (&self.content, &self.reply_with) {
            (Some(RightPaneContent::Thread(thread)), Some((root, _))) => {
                thread.root.id == *root && self.draft.key() == self.draft_key().as_ref()
            }
            _ => false,
        };
        if ready && let Some((_, text)) = self.reply_with.take() {
            self.append_to_reply(&text, window, cx);
        }
        if self.focus_reply && matches!(self.content, Some(RightPaneContent::Thread(_))) {
            self.focus_reply = false;
            self.composer
                .update(cx, |composer, cx| composer.focus(window, cx));
        }
        let theme = UiTheme::read(cx).clone();
        let root = div()
            .child(self.between.clone())
            .child(self.lightbox(window, cx))
            .child({
                let was_open = self.any_dialog_open(cx);
                crate::dialog_layer::DialogLayer::cached(
                    &mut self.dialogs,
                    cx,
                    was_open,
                    Self::any_dialog_open,
                    Self::render_dialogs,
                )
            })
            .child(self.schedule_dialog.clone())
            .child(self.remind_dialog.clone())
            .child(self.date_dialog.clone())
            .child(self.links_dialog.clone())
            .children(self.post_picker(window, cx))
            .child(crate::pointer_menu::host(
                &self.menu,
                t!("pane-message-actions"),
            ))
            .key_context(actions::RIGHT_PANE)
            .track_focus(&self.focus)
            // Escape closes find in the thread before the pane.
            .on_action(cx.listener(|this, _: &CloseRightPane, window, cx| {
                if this.picking.is_some() {
                    this.stop_picking(window, cx);
                } else if this.find.is_some() {
                    crate::find_bar::FindHost::close_find(this, window, cx);
                } else {
                    cx.emit(RightPaneEvent::Close)
                }
            }))
            // In a thread, these keys act on the thread, not the channel
            // behind it.
            .on_action(cx.listener(|this, _: &actions::GoToMyLastMessage, _, cx| {
                this.go_to_my_last_reply(cx)
            }))
            .on_action(cx.listener(|this, _: &actions::JumpToNewMessages, _, cx| {
                this.jump_to_new_replies(cx)
            }))
            .on_action(cx.listener(|this, _: &actions::FindInChannel, window, cx| {
                if matches!(this.content, Some(RightPaneContent::Thread(_))) {
                    crate::find_bar::open(this, window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .size_full()
            .min_w_0()
            .flex()
            .flex_col()
            // No border of its own: the split's line, the drawer's edge or
            // the sidebar's line beside it already draws one.
            .bg(theme.colors.background);
        self.watch_sends(cx);
        if let Some(RightPaneContent::Thread(thread)) = &self.content
            && self.menus_gen != self.thread_gen
        {
            self.menus_gen = self.thread_gen;
            let has_embeds = std::iter::once(&thread.root)
                .chain(&thread.replies)
                .any(|post| !post.embeds.is_empty());
            if has_embeds {
                let posts: Vec<Post> = std::iter::once(&thread.root)
                    .chain(&thread.replies)
                    .filter(|post| !post.embeds.is_empty())
                    .cloned()
                    .collect();
                self.action_menus
                    .borrow_mut()
                    .sync(&posts, window, cx, |this, choice, cx| {
                        this.run_action(choice, cx)
                    });
            } else {
                self.action_menus
                    .borrow_mut()
                    .sync(&[], window, cx, |this, choice, cx| {
                        this.run_action(choice, cx)
                    });
            }
        }
        let cloned_content = match &self.content {
            Some(RightPaneContent::Thread(thread)) => {
                Some(RightPaneContent::Thread(std::rc::Rc::clone(thread)))
            }
            other => other.clone(),
        };
        match cloned_content {
            Some(RightPaneContent::Thread(thread))
                if self.thread_files.as_ref() == Some(&thread.root.id) =>
            {
                root.child(self.chromed_header(
                    window,
                    t!("pane-thread-files"),
                    Some(thread.place()),
                    cx,
                ))
                .child(self.thread_files_bar(&thread, cx))
                .child(self.found_files(&thread_files(&thread), false, cx))
            }
            Some(RightPaneContent::Thread(thread)) => root
                .child(self.chromed_header(window, t!("pane-thread"), Some(thread.place()), cx))
                .children(self.thread_only_chip(&thread, cx))
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .child(self.thread(&thread, window, cx)),
                ),
            Some(RightPaneContent::ChannelInfo(channel)) => root
                .child(self.chromed_header(window, t!("pane-channel-info"), None, cx))
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .child(self.channel_info(&channel, cx)),
                ),
            Some(RightPaneContent::ChannelFiles {
                channel_name,
                direct,
                files,
            }) => root
                .child(self.chromed_header(
                    window,
                    t!("pane-files"),
                    Some(place_label(&channel_name, direct)),
                    cx,
                ))
                .child(self.channel_files(files.as_deref(), cx)),
            Some(RightPaneContent::Pinned {
                channel_name,
                direct,
                posts,
            }) => root
                .child(self.chromed_header(
                    window,
                    t!("pane-pinned"),
                    Some(place_label(&channel_name, direct)),
                    cx,
                ))
                .when(!posts.is_empty(), |root| {
                    root.child(self.list_filter_row(cx))
                })
                .child({
                    let (shown, filtered) = self.filtered_listing(&posts, cx);
                    self.listing(
                        "right-pane.pinned",
                        &shown,
                        if filtered {
                            filter_empty()
                        } else {
                            (
                                LucideIcon::Pin,
                                t!("pane-pinned-empty"),
                                t!("pane-pinned-empty-detail"),
                            )
                        },
                        None,
                        cx,
                    )
                }),
            Some(RightPaneContent::EditHistory(versions)) => root
                .child(self.chromed_header(window, t!("pane-edit-history"), None, cx))
                .child(self.edit_history(&versions, cx)),
            Some(RightPaneContent::Saved(posts)) => {
                let (matches, filtered) = self.matching_saved(cx);
                let can_copy = matches
                    .iter()
                    .any(|item| item.post.status == PostStatus::Sent);
                let (done, to_do): (Vec<ListedPost>, Vec<ListedPost>) = matches
                    .into_iter()
                    .partition(|item| crate::saved_done::done(&item.post.id, cx));
                let done_tab = self.saved_done_tab;
                let counts = (to_do.len(), done.len());
                // Dated ones first, soonest first (#1742); the rest keep
                // their order. Only what is loaded can be ordered.
                let mut to_do = to_do;
                to_do.sort_by_key(|item| {
                    crate::user_notes::due(&item.post.id, cx)
                        .map_or((1, None), |date| (0, Some(date)))
                });
                let shown = if done_tab { done } else { to_do };
                root.child(self.chromed_header(window, t!("pane-saved"), None, cx))
                    .children(self.saved_in_chip(cx))
                    .when(!posts.is_empty(), |root| {
                        root.child(self.saved_tabs(done_tab, counts, can_copy, cx))
                            .child(self.list_filter_row(cx))
                    })
                    .child({
                        self.listing(
                            "right-pane.saved",
                            &shown,
                            if filtered {
                                filter_empty()
                            } else if posts.is_empty() {
                                (
                                    LucideIcon::Bookmark,
                                    t!("pane-saved-empty"),
                                    t!("pane-saved-empty-detail"),
                                )
                            } else if done_tab {
                                (
                                    LucideIcon::CircleCheck,
                                    t!("pane-saved-done-empty"),
                                    t!("pane-saved-done-empty-detail"),
                                )
                            } else {
                                (
                                    LucideIcon::CircleCheck,
                                    t!("pane-saved-to-do-empty"),
                                    t!("pane-saved-to-do-empty-detail"),
                                )
                            },
                            None,
                            cx,
                        )
                    })
            }
            Some(RightPaneContent::Mentions(posts)) => {
                let (done, to_do): (Vec<ListedPost>, Vec<ListedPost>) = posts
                    .iter()
                    .cloned()
                    .partition(|item| crate::saved_done::mention_done(&item.post.id, cx));
                let now = crate::channel::now_ms();
                let (later, to_do): (Vec<ListedPost>, Vec<ListedPost>) =
                    to_do.into_iter().partition(|item| {
                        crate::thread_snooze::mention_until(&item.post.id, now, cx).is_some()
                    });
                self.time_mention_wake(now, cx);
                let later_tab = self.mentions_later_tab && !later.is_empty();
                let done_tab = self.mentions_done_tab && !later_tab && !done.is_empty();
                // A tab that lost its last mention is left for good: marking
                // another must not jump back to it.
                if !posts.is_empty() {
                    self.mentions_done_tab = done_tab;
                    self.mentions_later_tab = later_tab;
                }
                let counts = (done.len(), later.len());
                let tab = if later_tab {
                    later
                } else if done_tab {
                    done
                } else {
                    to_do
                };
                let (shown, filtered) = self.filtered_mentions(&tab, cx);
                let empty = if filtered {
                    (
                        LucideIcon::Funnel,
                        t!("pane-mentions-filtered-empty"),
                        t!("pane-mentions-filtered-empty-detail"),
                    )
                } else {
                    (
                        LucideIcon::AtSign,
                        t!("pane-mentions-empty"),
                        t!("pane-mentions-empty-detail"),
                    )
                };
                let empty = if posts.is_empty() || filtered {
                    empty
                } else {
                    (
                        LucideIcon::CircleCheck,
                        t!("pane-mentions-recent-empty"),
                        t!("pane-mentions-recent-empty-detail"),
                    )
                };
                let marking = crate::saved_done::editable(cx);
                root.child(self.chromed_header(window, t!("pane-mentions"), None, cx))
                    .when(!posts.is_empty() && marking, |root| {
                        root.children(self.mention_tabs(done_tab, later_tab, counts, cx))
                    })
                    .when(!posts.is_empty(), |root| {
                        let handle =
                            (marking && !done_tab && !later_tab).then_some((shown.len(), filtered));
                        root.child(self.mention_filters(!marking || counts == (0, 0), cx))
                            .child(self.mention_filter_row(handle, cx))
                    })
                    .child(self.listing("right-pane.mentions", &shown, empty, None, cx))
            }
            Some(RightPaneContent::Unreads(posts)) => {
                // Typing narrows it, and Mentions keeps to what asks
                // for the user (#1859).
                let (shown, typed) = self.filtered_listing(&posts, cx);
                let shown: Vec<ListedPost> = shown
                    .into_iter()
                    .filter(|item| !self.unreads_mentions || item.post.mentions_me)
                    .collect();
                let filtered = typed || self.unreads_mentions;
                root.child(self.chromed_header(window, t!("pane-unreads"), None, cx))
                    .when(!posts.is_empty(), |root| {
                        root.child(self.unreads_filters(cx))
                    })
                    .child(self.listing(
                        "right-pane.unreads",
                        &shown,
                        if filtered && !posts.is_empty() {
                            filter_empty()
                        } else {
                            (
                                LucideIcon::Inbox,
                                t!("pane-unreads-empty"),
                                t!("pane-unreads-empty-detail"),
                            )
                        },
                        None,
                        cx,
                    ))
            }
            Some(RightPaneContent::Search(model)) => root
                .child(self.chromed_header(window, t!("pane-search"), None, cx))
                .child(self.search(&model, cx)),
            Some(RightPaneContent::Profile(profile)) => {
                let (message_view, mention_view) =
                    (cx.entity().downgrade(), cx.entity().downgrade());
                let (message_profile, username) = (profile.clone(), profile.username.clone());
                let own = profile.own;
                root.child(self.chromed_header(window, t!("pane-profile"), None, cx))
                    .child(div().flex_1().min_h_0().child(profile_pane(
                        &profile,
                        Box::new(move |_, cx| {
                            let event = RightPaneEvent::OpenDirect {
                                user_id: message_profile.user_id.clone(),
                                username: message_profile.username.clone(),
                                display_name: message_profile.display_name.clone(),
                            };
                            message_view.update(cx, |_, cx| cx.emit(event)).ok();
                        }),
                        Box::new(move |window, cx| {
                            if own {
                                window.dispatch_action(Box::new(crate::profile::EditProfile), cx);
                                return;
                            }
                            let event = RightPaneEvent::Mention(username.clone());
                            mention_view.update(cx, |_, cx| cx.emit(event)).ok();
                        }),
                        (!own).then(|| -> crate::profile::ProfileAction {
                            let (add_view, add_profile) =
                                (cx.entity().downgrade(), profile.clone());
                            Box::new(move |_, cx| {
                                let event = RightPaneEvent::AddToChannel(add_profile.clone());
                                add_view.update(cx, |_, cx| cx.emit(event)).ok();
                            })
                        }),
                        cx,
                    )))
            }
            // Offline, a thread that is not cached never arrives (#163).
            None if self.offline => {
                let (title, text) = crate::offline::pane_empty("thread");
                root.child(self.chromed_header(window, t!("pane-thread"), None, cx))
                    .child(style::centered_empty(LucideIcon::WifiOff, title, text, cx))
            }
            None => root
                .child(self.chromed_header(window, t!("pane-thread"), None, cx))
                .child(Self::empty(cx)),
        }
    }
}

/// The note a thread shows in place of its composer when no reply can be
/// posted.
fn closed_note(note: SharedString, theme: &UiTheme) -> impl IntoElement + use<> {
    div()
        .flex_shrink_0()
        .mx(theme.space(4.))
        .mb(theme.space(4.))
        .px(theme.space(4.))
        .py(theme.space(3.))
        .rounded(theme.radius.lg)
        .border_1()
        .border_color(theme.colors.border)
        .bg(theme.colors.muted)
        .type_style(style::UI, theme)
        .text_color(theme.colors.foreground)
        .child(note)
}

/// The official Channel info's note on an archived channel, with
/// Unarchive for those who may.
fn archived_note(
    channel_id: SharedString,
    may_unarchive: bool,
    theme: &UiTheme,
    cx: &mut Context<RightPaneView>,
) -> impl IntoElement + use<> {
    div()
        .px(theme.space(3.))
        .py(theme.space(2.5))
        .rounded(theme.radius.lg)
        .border_1()
        .border_color(theme.colors.border)
        .bg(theme.colors.muted)
        .flex()
        .items_center()
        .gap(theme.space(2.5))
        .child(
            lucide(LucideIcon::Archive)
                .size(scaled(theme, metrics::ICON_SMALL))
                .text_color(theme.colors.muted_foreground),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .type_style(style::UI, theme)
                .text_color(theme.colors.foreground)
                .child(t!("pane-archived")),
        )
        .when(may_unarchive, |note| {
            note.child(
                Button::new("info.unarchive")
                    .variant(ButtonVariant::Outline)
                    .size(ButtonSize::Sm)
                    .label(t!("chan-unarchive"))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(RightPaneEvent::Unarchive(channel_id.clone()))
                    })),
            )
        })
}

impl crate::find_bar::FindHost for RightPaneView {
    fn find_post(&self, id: &str) -> Option<&Post> {
        let Some(RightPaneContent::Thread(thread)) = &self.content else {
            return None;
        };
        std::iter::once(&thread.root)
            .chain(thread.replies.iter())
            .find(|post| post.id.as_ref() == id)
    }

    fn find(&self) -> Option<&crate::find_bar::FindBar> {
        self.find.as_ref()
    }

    fn find_mut(&mut self) -> Option<&mut crate::find_bar::FindBar> {
        self.find.as_mut()
    }

    fn set_find(&mut self, find: Option<crate::find_bar::FindBar>) {
        self.find = find;
    }

    /// The thread's posts the reader can read, root first.
    fn find_matches(
        &self,
        query: &str,
        options: crate::find_bar::FindOptions,
    ) -> Vec<SharedString> {
        let Some(RightPaneContent::Thread(thread)) = &self.content else {
            return Vec::new();
        };
        crate::find_bar::matching(
            std::iter::once(&thread.root)
                .chain(thread.replies.iter())
                .filter(|post| {
                    !matches!(
                        post.kind,
                        PostKind::System { .. } | PostKind::Unsupported(_)
                    ) && post.burn != Some(crate::channel::Burn::Concealed)
                })
                .map(|post| (&post.id, post.body.as_ref()))
                .collect::<Vec<_>>()
                .into_iter(),
            query,
            options,
        )
    }

    fn show_find_match(&mut self, cx: &mut Context<Self>) {
        let post = self.find.as_ref().and_then(|find| find.shown().cloned());
        let row = match (&self.content, &post) {
            (Some(RightPaneContent::Thread(thread)), Some(post)) => {
                if thread.root.id == *post {
                    Some(0)
                } else {
                    thread
                        .replies
                        .iter()
                        .position(|reply| reply.id == *post)
                        .map(|index| index + THREAD_HEAD)
                }
            }
            _ => None,
        };
        match row {
            Some(row) => {
                self.list
                    .update(cx, |list, cx| list.scroll_to_item(row, cx));
                // Tinted for as long as it is the match shown.
                self.permalink = post;
                self._permalink_task = None;
            }
            None => self.permalink = None,
        }
        self.notify_thread(cx);
    }

    /// Closes the find bar and goes back to the reply box.
    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.take().is_some() {
            self.permalink = None;
            self.composer
                .update(cx, |composer, cx| composer.focus(window, cx));
            self.notify_thread(cx);
        }
    }
}

/// "Copy list" in a channel's members (#1562): one person a line, A to Z,
/// as "Ada Lovelace (@ada)", for an invite or meeting notes.
/// Search results without those from `muted` channels when `hide` is on,
/// and how many that left out.
/// At most this many channel buttons above search results; the rest are
/// under All.
const SEARCH_CHANNEL_CHIPS: usize = 8;

/// The channels `results` are in, most results first: (id, name, count).
fn result_channels(results: &[ListedPost]) -> Vec<(SharedString, SharedString, usize)> {
    let mut channels: Vec<(SharedString, SharedString, usize)> = Vec::new();
    for item in results {
        match channels
            .iter_mut()
            .find(|(id, _, _)| *id == item.channel_id)
        {
            Some((_, _, count)) => *count += 1,
            None => channels.push((item.channel_id.clone(), item.channel_name.clone(), 1)),
        }
    }
    // Stable: channels with as many results keep the order they first
    // appear in, newest first.
    channels.sort_by_key(|channel| std::cmp::Reverse(channel.2));
    channels
}

fn without_muted(
    results: &[ListedPost],
    muted: &std::collections::HashSet<SharedString>,
    hide: bool,
) -> (Vec<ListedPost>, usize) {
    if !hide || muted.is_empty() {
        return (results.to_vec(), 0);
    }
    let shown: Vec<ListedPost> = results
        .iter()
        .filter(|item| !muted.contains(&item.channel_id))
        .cloned()
        .collect();
    let hidden = results.len() - shown.len();
    (shown, hidden)
}

/// The members' e-mail addresses, for a meeting invite (#1712): people
/// only, without the user, and how many of them the server kept the
/// address of.
/// A mention list name from a channel's name (#1751): lowercase
/// letters, digits and dashes, as Settings takes them.
fn list_name(channel: &str) -> String {
    let mut name = String::new();
    for c in channel.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            name.push(c);
        } else if !name.is_empty() && !name.ends_with('-') {
            name.push('-');
        }
    }
    let name: String = name.trim_end_matches('-').chars().take(22).collect();
    let name = name.trim_end_matches('-');
    if name.is_empty() {
        "people".to_string() // i18n-ignore
    } else {
        name.to_string()
    }
}

fn email_list(profiles: &[crate::profile::UserProfile]) -> (Vec<String>, usize) {
    let people = profiles
        .iter()
        .filter(|profile| !profile.own && profile.tag != Some(crate::profile::AuthorTag::Bot));
    let mut addresses = Vec::new();
    let mut missing = 0;
    for profile in people {
        match profile.email.as_ref().filter(|email| !email.is_empty()) {
            Some(email) if !addresses.contains(&email.to_string()) => {
                addresses.push(email.to_string())
            }
            Some(_) => {}
            None => missing += 1,
        }
    }
    (addresses, missing)
}

fn member_list(profiles: &[crate::profile::UserProfile]) -> String {
    let mut people: Vec<_> = profiles.iter().collect();
    people.sort_by_cached_key(|profile| {
        if profile.display_name.is_empty() {
            profile.username.to_lowercase()
        } else {
            profile.display_name.to_lowercase()
        }
    });
    people
        .into_iter()
        .map(|profile| {
            if profile.display_name.is_empty() || profile.display_name == profile.username {
                format!("@{}", profile.username)
            } else {
                format!("{} (@{})", profile.display_name, profile.username)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The edit box for `post`'s row, while that message is being edited.
fn editor_on<'a>(
    editing: Option<&'a (SharedString, post_row::EditBox)>,
    post: &Post,
) -> Option<&'a post_row::EditBox> {
    editing
        .filter(|(id, _)| *id == post.id)
        .map(|(_, editor)| editor)
}

/// Whether the user put away the "Waiting on" line of the thread `root`
/// (#1619).
fn waiting_dismissed(root: &str, cx: &App) -> bool {
    SettingsStore::try_global(cx).is_some_and(|store| {
        store
            .read(cx)
            .get()
            .waiting_dismissed
            .iter()
            .any(|id| id == root)
    })
}

/// Puts away the "Waiting on" line of the thread `root` (#1619), or shows
/// it again (#1624). Open panes remeasure on the settings change.
pub(crate) fn set_waiting_shown(root: &str, shown: bool, cx: &mut App) {
    let Some(store) = SettingsStore::try_global(cx) else {
        return;
    };
    store.update(cx, |store, cx| {
        store.update(cx, |settings| {
            if shown {
                settings.show_waiting(root);
            } else {
                settings.dismiss_waiting(root);
            }
        })
    });
}

/// Who wrote in `thread`, first post first: people, not integrations or
/// system messages.
/// A saved search as Markdown (#1868): the query, when it was saved and
/// how many results, then each message in full under who wrote it, where
/// and when, with a link to it when `link` can make one.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn results_text(
    saved: &SavedResults,
    now: &jiff::Zoned,
    clock: crate::settings::ClockFormat,
    link: impl Fn(&str) -> Option<String>,
) -> String {
    let when = |ms: i64| {
        jiff::Timestamp::from_millisecond(ms)
            .map(|at| {
                let at = at.to_zoned(now.time_zone().clone());
                format!(
                    "{} {}",
                    at.strftime("%Y-%m-%d"),
                    clock.format(at.hour() as u16 * 60 + at.minute() as u16)
                )
            })
            .unwrap_or_default()
    };
    let mut text = format!(
        "# {}\n\n{}\n",
        t!("pane-search-file-title", query = saved.query.to_string()),
        t!(
            "pane-search-file-summary",
            date = when(now.timestamp().as_millisecond()),
            shown = saved.results.len(),
            found = saved.found
        )
    );
    for result in &saved.results {
        text.push_str(&format!(
            "\n## {}\n\n{}\n",
            t!(
                "pane-search-file-heading",
                author = result.author.to_string(),
                channel = result.channel.to_string(),
                when = when(result.created_ms)
            ),
            result.body.trim_end()
        ));
        if let Some(link) = link(&result.post_id) {
            text.push_str(&format!("\n[{}]({link})\n", t!("pane-search-file-link")));
        }
    }
    text
}

/// The row of the first reply under a thread's "New messages" line.
fn new_replies_row(thread: &ThreadModel) -> Option<usize> {
    let first = thread.new_from.as_ref()?;
    let index = thread.replies.iter().position(|reply| reply.id == *first)?;
    Some(index + THREAD_HEAD)
}

/// The reply after `post` in `thread` that the server has, for "Mark as
/// read up to here" (#1865); `None` after the last.
fn next_reply(thread: &ThreadModel, post: &str) -> Option<SharedString> {
    let sent = |reply: &&Post| reply.status == PostStatus::Sent;
    if thread.root.id == post {
        return thread
            .replies
            .iter()
            .find(sent)
            .map(|reply| reply.id.clone());
    }
    thread
        .replies
        .iter()
        .skip_while(|reply| reply.id != post)
        .skip(1)
        .find(sent)
        .map(|reply| reply.id.clone())
}

fn thread_people(thread: &ThreadModel) -> Vec<SharedString> {
    let mut ids: Vec<SharedString> = Vec::new();
    for post in std::iter::once(&thread.root).chain(&thread.replies) {
        let person = post.status == PostStatus::Sent
            && post.webhook.is_none()
            && !matches!(post.kind, crate::channel::PostKind::System { .. })
            && !post.author_id.is_empty();
        if person && !ids.contains(&post.author_id) {
            ids.push(post.author_id.clone());
        }
    }
    ids
}

/// The files in `thread`, newest first (#1723).
fn thread_files(thread: &ThreadModel) -> Vec<FoundFile> {
    let mut posts: Vec<&Post> = std::iter::once(&thread.root)
        .chain(&thread.replies)
        .filter(|post| post.status == PostStatus::Sent)
        .collect();
    posts.sort_by_key(|post| std::cmp::Reverse(post.created_ms));
    posts
        .into_iter()
        .flat_map(|post| {
            post.files.iter().map(|file| FoundFile {
                file: file.clone(),
                channel_id: thread.channel_id.clone(),
                channel_name: thread.channel_name.clone(),
                direct: thread.direct,
                post_id: post.id.clone(),
                author: post.author.clone(),
                day: post.day.clone(),
            })
        })
        .collect()
}

/// The posts in `thread` that mention the user and aren't theirs, which a
/// reply there answers (#1643).
fn answered_mentions(thread: &ThreadModel) -> Vec<String> {
    std::iter::once(&thread.root)
        .chain(&thread.replies)
        .filter(|post| post.mentions_me && !post.mine)
        .map(|post| post.id.to_string())
        .collect()
}

/// A do-by date as the Saved list says it: Today, Tomorrow, or the date.
fn due_label(date: jiff::civil::Date, today: jiff::civil::Date) -> SharedString {
    if date == today {
        t!("pane-saved-due-today")
    } else if Some(date) == today.tomorrow().ok() {
        t!("pane-saved-due-tomorrow")
    } else {
        crate::clock::short_date(date).into()
    }
}

/// The dates "Do by" offers (#1742): today, tomorrow, next Monday, in
/// a week, and Clear once one is set.
fn due_menu(post: &str, due: Option<jiff::civil::Date>, today: jiff::civil::Date) -> Vec<MenuItem> {
    let monday = (1..=7)
        .filter_map(|days| today.checked_add(jiff::Span::new().days(days)).ok())
        .find(|date| date.weekday() == jiff::civil::Weekday::Monday);
    let choices = [
        ("today", t!("pane-saved-due-today"), Some(today)),
        (
            "tomorrow",
            t!("pane-saved-due-tomorrow"),
            today.tomorrow().ok(),
        ),
        ("monday", t!("pane-saved-due-monday"), monday),
        (
            "week",
            t!("pane-saved-due-week"),
            today.checked_add(jiff::Span::new().weeks(1)).ok(),
        ),
    ];
    let mut items: Vec<MenuItem> = choices
        .into_iter()
        .filter_map(|(name, label, date)| {
            let date = date?;
            let post = post.to_string();
            Some(
                MenuItem::new(
                    gpui_kit::ElementId::Name(format!("saved.due.{name}").into()),
                    label,
                )
                .description(SharedString::from(date.strftime("%a %b %-d").to_string()))
                .on_click(move |_, _, cx| crate::user_notes::set_due(&post, Some(date), cx)),
            )
        })
        .collect();
    if due.is_some() {
        let post = post.to_string();
        items.push(MenuItem::separator());
        items.push(
            MenuItem::new("saved.due.clear", t!("pane-saved-due-clear"))
                .on_click(move |_, _, cx| crate::user_notes::set_due(&post, None, cx)),
        );
    }
    items
}

#[cfg(test)]
mod tests {
    #[test]
    fn places_are_named_by_kind_not_by_spaces() {
        use super::place_label;
        // A public channel whose name has a space keeps its `#` (#2141).
        assert_eq!(
            place_label("Formatting Tour", false).as_ref(),
            "#Formatting Tour"
        );
        assert_eq!(place_label("design", false).as_ref(), "#design");
        // A one-word group or direct message gets none.
        assert_eq!(place_label("ada", true).as_ref(), "ada");
        assert_eq!(place_label("Ada Lovelace", true).as_ref(), "Ada Lovelace");
        assert_eq!(place_label("", false).as_ref(), "");
    }

    #[test]
    fn the_member_list_is_one_person_a_line() {
        let person = |username: &str, display_name: &str| UserProfile {
            attributes: None,
            user_id: username.into(),
            username: username.into(),
            display_name: display_name.into(),
            position: None,
            presence: Presence::Online,
            status: None,
            time_zone: None,
            tag: None,
            email: None,
            last_active: None,
            full_name: None,
            role: None,
            own: false,
        };
        assert_eq!(
            super::member_list(&[
                person("sam", "Sam Okafor"),
                person("ada", "Ada Lovelace"),
                person("bot", "bot"),
            ]),
            "Ada Lovelace (@ada)\n@bot\nSam Okafor (@sam)"
        );
    }

    #[test]
    fn copied_emails_leave_out_the_user_bots_and_count_hidden_ones() {
        let person = |name: &str, email: Option<&str>| UserProfile {
            attributes: None,
            user_id: name.into(),
            username: name.into(),
            display_name: name.into(),
            position: None,
            presence: Presence::Online,
            status: None,
            time_zone: None,
            tag: None,
            email: email.map(Into::into),
            last_active: None,
            full_name: None,
            role: None,
            own: false,
        };
        let me = UserProfile {
            own: true,
            ..person("ada", Some("ada@example.com"))
        };
        let bot = UserProfile {
            tag: Some(crate::profile::AuthorTag::Bot),
            ..person("buildbot", Some("bot@example.com"))
        };
        let (addresses, missing) = super::email_list(&[
            me,
            person("grace", Some("grace@example.com")),
            bot,
            person("alan", None),
            person("linus", Some("linus@example.com")),
        ]);
        assert_eq!(addresses, ["grace@example.com", "linus@example.com"]);
        assert_eq!(missing, 1);
    }

    #[test]
    fn a_listing_filter_matches_every_word_and_skips_concealed_text() {
        let item = |body: &str, burn| ListedPost {
            channel_id: "c".into(),
            channel_name: "Town Square".into(),
            plain_name: SharedString::default(),
            post: Post {
                author: "ada.lovelace".into(),
                body: body.to_string().into(),
                burn,
                ..crate::preview::threads().threads.remove(0).thread.root
            },
        };
        let plain = listed_text(&item("Release **notes** for Friday", None));
        assert!(listed_matches(&plain, "town notes"));
        assert!(listed_matches(&plain, "ada friday"));
        assert!(!listed_matches(&plain, "notes monday"));
        let hidden = listed_text(&item("secret plans", Some(crate::channel::Burn::Concealed)));
        assert!(!listed_matches(&hidden, "secret"));
        assert!(listed_matches(&hidden, "ada"));
    }

    use super::*;

    #[test]
    fn a_date_preset_replaces_the_date_already_in_the_query() {
        let today = jiff::civil::date(2026, 12, 10); // a Thursday
        assert_eq!(
            DatePreset::Today.term(today, 1).as_deref(),
            Some("on:2026-12-10")
        );
        assert_eq!(
            DatePreset::Week.term(today, 1).as_deref(),
            Some("after:2026-12-06")
        );
        assert_eq!(
            DatePreset::Week.term(today, 0).as_deref(),
            Some("after:2026-12-05")
        );
        assert_eq!(
            DatePreset::Week
                .term(jiff::civil::date(2026, 12, 6), 1)
                .as_deref(),
            Some("after:2026-11-29")
        );
        assert_eq!(
            DatePreset::Month.term(today, 1).as_deref(),
            Some("after:2026-11-30")
        );
        let monday = jiff::civil::date(2026, 12, 7);
        assert_eq!(
            DatePreset::Week.term(monday, 1).as_deref(),
            Some("after:2026-12-06")
        );
        assert_eq!(
            with_date(
                "deploy before:2026-01-01 from:ada on:2025-05-05",
                "on:2026-12-10"
            ),
            "deploy from:ada on:2026-12-10"
        );
    }
    use crate::channel::queued;

    #[test]
    fn arrows_walk_the_suggestions_and_wrap() {
        assert_eq!(step(None, 3, true), Some(0));
        assert_eq!(step(None, 3, false), Some(2));
        assert_eq!(step(Some(2), 3, true), Some(0));
        assert_eq!(step(Some(0), 3, false), Some(2));
        assert_eq!(step(Some(1), 3, true), Some(2));
        assert_eq!(step(None, 0, true), None);
    }

    #[test]
    fn from_and_in_suggest_people_and_channels_for_the_last_word() {
        let hints = SearchHints {
            channels: vec![
                ("town-square".into(), "Town Square".into()),
                ("random".into(), "Random".into()),
            ],
            people: vec![
                ("ada".into(), "Ada Lovelace".into(), "u1".into()),
                ("alan".into(), "Alan Turing".into(), "u2".into()),
            ],
            today: None,
        };
        let inserts = |query: &str| {
            suggestions(query, &hints)
                .into_iter()
                .map(|s| s.insert.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(inserts("deploy from:a"), ["from:ada", "from:alan"]);
        assert_eq!(inserts("from:@tur"), ["from:alan"]);
        assert_eq!(inserts("in:squ"), ["in:town-square"]);
        assert_eq!(inserts("in:#squ"), ["in:town-square"]);
        assert_eq!(inserts("in:"), ["in:town-square", "in:random"]);
        // A finished word, a plain word and an exact match suggest nothing.
        assert!(inserts("from:ada ").is_empty());
        assert!(inserts("lunch").is_empty());
        assert!(inserts("in:random").is_empty());
        assert_eq!(typed_author("deploy from:@ad"), Some("ad"));
        assert_eq!(typed_author("from:ada "), None);
        assert_eq!(typed_author("in:ra"), None);
        // Leaving someone or a channel out suggests the same names.
        assert_eq!(inserts("deploy -from:al"), ["-from:alan"]);
        assert_eq!(inserts("-in:ran"), ["-in:random"]);
        assert!(inserts("-in:random").is_empty());
        assert_eq!(typed_author("-from:@ad"), Some("ad"));
    }

    #[test]
    fn date_modifiers_suggest_recent_days() {
        let hints = SearchHints {
            today: Some(jiff::civil::date(2026, 11, 5)),
            ..SearchHints::default()
        };
        let shown = |query: &str| {
            suggestions(query, &hints)
                .into_iter()
                .map(|s| format!("{} {}", s.insert, s.label))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            shown("deploy on:")[..3],
            [
                "on:2026-11-05 Today",
                "on:2026-11-04 Yesterday",
                "on:2026-11-03 Tuesday"
            ]
        );
        assert_eq!(shown("on:").len(), SUGGESTIONS);
        // By name or by date, for each modifier.
        assert_eq!(shown("before:yes"), ["before:2026-11-04 Yesterday"]);
        // November 5 back to November 1.
        assert_eq!(shown("after:2026-11-0").len(), 5);
        assert_eq!(shown("on:mon"), ["on:2026-11-02 Monday"]);
        // A whole date, or one further back, suggests nothing.
        assert!(shown("on:2026-11-05").is_empty());
        assert!(shown("on:2025").is_empty());
        // Without today, the modifiers suggest nothing.
        assert!(suggestions("on:", &SearchHints::default()).is_empty());
    }

    use std::cell::RefCell;
    use std::rc::Rc;

    fn post(id: &str) -> Post {
        Post {
            ai_generated: None,
            burn: None,
            remote: false,
            webhook: None,
            tag: None,
            author_status: None,
            created_ms: 0,
            id: id.to_string().into(),
            author: "Ada".into(),
            author_id: SharedString::default(),
            kind: crate::channel::PostKind::Regular,
            time: 600,
            day: "Today".into(),
            date: SharedString::default(),
            body: format!("Reply {id}").into(),
            reactions: vec![],
            mentions_me: false,
            channel_mentions: Default::default(),
            own_mentions: Default::default(),
            edited: false,
            edited_since_read: false,
            continues: false,
            mine: false,
            saved: false,
            pinned: false,
            status: PostStatus::Sent,
            not_sent: None,
            replies: None,
            follow_message: None,
            root_id: "root".into(),
            reply_to: None,
            files: vec![],
            embeds: vec![],
            image_sizes: vec![],
            priority: None,
        }
    }

    #[test]
    fn a_threads_files_come_newest_first_without_failed_posts() {
        let file = |name: &str| crate::attachments::PostFile {
            id: name.to_string().into(),
            name: name.to_string().into(),
            size: 1,
            preview: None,
            width: 0,
            height: 0,
            missing: false,
        };
        let mut model = thread(0..3, false, false);
        model.root.files = vec![file("spec.pdf")];
        model.root.created_ms = 1;
        model.replies[0].files = vec![file("a.png"), file("b.png")];
        model.replies[0].created_ms = 2;
        model.replies[1].files = vec![file("lost.log")];
        model.replies[1].status = PostStatus::Failed;
        let names: Vec<String> = thread_files(&model)
            .iter()
            .map(|found| format!("{}:{}", found.post_id, found.file.name))
            .collect();
        assert_eq!(names, vec!["r0:a.png", "r0:b.png", "root:spec.pdf"]);
    }

    #[test]
    fn a_reply_answers_the_threads_mentions_of_others() {
        let mut model = thread(0..3, false, false);
        model.root.mentions_me = true;
        model.replies[1].mentions_me = true;
        model.replies[2].mentions_me = true;
        model.replies[2].mine = true;
        assert_eq!(answered_mentions(&model), vec!["root", "r1"]);
    }

    #[test]
    fn saved_search_results_read_as_markdown() {
        let saved = SavedResults {
            query: "outage".into(),
            found: 7,
            results: vec![SavedResult {
                post_id: "p1".into(),
                author: "ada".into(),
                channel: "town-square".into(),
                created_ms: 1_796_900_000_000,
                body: "The outage is over.\n".into(),
            }],
        };
        let now = jiff::Timestamp::from_millisecond(1_796_950_000_000)
            .unwrap()
            .to_zoned(jiff::tz::TimeZone::UTC);
        let text = results_text(
            &saved,
            &now,
            crate::settings::ClockFormat::TwentyFourHour,
            |post| Some(format!("https://chat.example.com/pl/{post}")),
        );
        assert_eq!(
            text,
            "# Search: outage\n\nSaved 2026-12-11 00:46. 1 result shown of 7 found; more may be on the server.\n\
             \n## ada in town-square, 2026-12-10 10:53\n\nThe outage is over.\n\
             \n[Open the message](https://chat.example.com/pl/p1)\n"
        );
    }

    #[test]
    fn read_up_to_here_in_a_thread_unreads_from_the_next_reply() {
        let mut model = thread(0..4, false, false);
        model.replies[2].status = PostStatus::Failed;
        assert_eq!(next_reply(&model, "root").as_deref(), Some("r0"));
        assert_eq!(next_reply(&model, "r1").as_deref(), Some("r3"));
        assert_eq!(next_reply(&model, "r3"), None);
    }

    /// The thread with replies `r{from}` to `r{to - 1}` of 500 loaded.
    fn thread(replies: std::ops::Range<usize>, older: bool, failed: bool) -> ThreadModel {
        ThreadModel {
            channel_id: "c-town".into(),
            channel_name: "town".into(),
            direct: false,
            closed: None,
            root: Post {
                root_id: SharedString::default(),
                ..post("root")
            },
            replies: replies.map(|i| post(&format!("r{i}"))).collect(),
            following: false,
            new_from: None,
            reply_count: 500,
            older,
            failed_older: failed,
            no_reactions: false,
            rights: ThreadRights::default(),
            waiting_on: Vec::new(),
            people: Vec::new(),
        }
    }

    /// A member's menu names the channel its info showed when the menu
    /// opened: chosen after the pane moved on to another channel, Remove
    /// and Make admin still act on that one.
    #[gpui_kit::test]
    fn a_member_menu_acts_on_the_channel_it_opened_on(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::test::TestQueryExt as _;
        let (view, events, mut cx) = pane(cx);
        let info = |id: &str| {
            let mut channel = crate::preview::channel("general").unwrap();
            channel.id = id.into();
            channel
        };
        let person = info("town").profiles[0].clone();
        let draw = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.run_until_parked();
        };
        cx.update(|window, cx| {
            view.update(cx, |pane, cx| {
                pane.set_content(Some(RightPaneContent::ChannelInfo(info("town"))), cx);
                let items = RightPaneView::member_items(
                    &cx.entity().downgrade(),
                    &"town".into(),
                    &person,
                    false,
                    (true, true),
                );
                pane.open_menu(
                    "member",
                    items,
                    gpui_kit::point(px(40.), px(40.)),
                    window,
                    cx,
                );
            })
        });
        draw(&mut cx);
        // The pane moves on to another channel before the user chooses.
        cx.update(|_, cx| {
            view.update(cx, |pane, cx| {
                pane.set_content(Some(RightPaneContent::ChannelInfo(info("general"))), cx)
            })
        });
        draw(&mut cx);
        let remove = cx.update(|window, _| window.find_by_label("Remove from channel").bounds());
        cx.simulate_click(remove.center(), Default::default());
        draw(&mut cx);
        let named: Vec<String> = events
            .borrow()
            .iter()
            .filter_map(|event| match event {
                RightPaneEvent::RemoveMember { channel_id, .. }
                | RightPaneEvent::SetChannelAdmin { channel_id, .. } => {
                    Some(channel_id.to_string())
                }
                _ => None,
            })
            .collect();
        assert_eq!(named, ["town"]);
    }

    fn pane(
        cx: &mut gpui_kit::TestAppContext,
    ) -> (
        Entity<RightPaneView>,
        Rc<RefCell<Vec<RightPaneEvent>>>,
        gpui_kit::VisualTestContext,
    ) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let window = cx.add_window(|window, cx| RightPaneView::new("me", window, cx));
        let view = window.root(cx).unwrap();
        let events = Rc::new(RefCell::new(Vec::new()));
        cx.update(|cx| {
            let events = events.clone();
            cx.subscribe(&view, move |_, event: &RightPaneEvent, _| {
                events.borrow_mut().push(event.clone());
            })
            .detach();
        });
        let cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        (view, events, cx)
    }

    fn draw(cx: &mut gpui_kit::VisualTestContext) {
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    #[gpui_kit::test]
    fn saved_bulk_actions_respect_both_channel_and_text(cx: &mut gpui_kit::TestAppContext) {
        let (view, events, mut cx) = pane(cx);
        let saved = |channel: &'static str, id: &str| ListedPost {
            channel_id: channel.into(),
            channel_name: channel.into(),
            plain_name: SharedString::default(),
            post: post(id),
        };
        let posts = vec![
            saved("design", "plan-a"),
            saved("design", "notes"),
            saved("general", "plan-b"),
        ];
        cx.update(|_, cx| {
            cx.set_global(crate::saved_done::SavedDone::default());
            crate::saved_done::set(
                &["plan-a".into(), "notes".into(), "plan-b".into()],
                true,
                cx,
            );
            view.update(cx, |pane, cx| {
                pane.set_content(Some(RightPaneContent::Saved(posts)), cx);
                pane.set_saved_in(Some(("design".into(), "design".into())), cx);
                pane.saved_done_tab = true;
            });
        });
        draw(&mut cx);
        cx.update(|window, cx| {
            view.update(cx, |pane, cx| {
                pane.list_filter
                    .update(cx, |input, cx| input.set_value("plan", window, cx));
                pane.copy_checklist(cx);
                pane.clear_done(cx);
            });
        });
        assert!(matches!(
            events.borrow().as_slice(),
            [RightPaneEvent::CopyChecklist(items), RightPaneEvent::SetSaved { post, saved: false }]
                if items.len() == 1 && items[0].post.as_ref() == "plan-a" && post.as_ref() == "plan-a"
        ));
    }

    /// A listing draws inside the pane's own render, where the pane cannot
    /// read itself: its authors' presence comes from the pane directly.
    /// Before, opening Saved, Pinned, Mentions or a search with results
    /// panicked.
    #[gpui_kit::test]
    fn a_listing_draws_with_its_authors_presence(cx: &mut gpui_kit::TestAppContext) {
        let (view, _, mut cx) = pane(cx);
        cx.update(|_, cx| {
            view.update(cx, |pane, cx| {
                pane.set_profiles(
                    vec![UserProfile {
                        attributes: None,
                        user_id: "ada".into(),
                        username: "ada".into(),
                        display_name: "Ada".into(),
                        position: None,
                        presence: Presence::Online,
                        status: None,
                        time_zone: None,
                        tag: None,
                        email: None,
                        last_active: None,
                        full_name: None,
                        role: None,
                        own: false,
                    }],
                    cx,
                );
                pane.set_content(
                    Some(RightPaneContent::Saved(vec![ListedPost {
                        channel_id: "c-town".into(),
                        channel_name: "town".into(),
                        plain_name: SharedString::default(),
                        post: post("s1"),
                    }])),
                    cx,
                );
            })
        });
        draw(&mut cx);
        assert_eq!(
            view.read_with(&cx, |pane, _| pane
                .author_of("Ada")
                .and_then(|(presence, _)| presence)),
            Some(Presence::Online)
        );
    }

    /// A thread too short to fill the pane sits at its bottom, its last
    /// reply right above the reply box, from the first frame; a long one
    /// opens at its newest reply, as before.
    #[gpui_kit::test]
    fn a_short_thread_sits_above_the_reply_box(cx: &mut gpui_kit::TestAppContext) {
        let (view, _, mut cx) = pane(cx);
        cx.simulate_resize(gpui_kit::size(gpui_kit::px(400.), gpui_kit::px(800.)));
        let reply_box = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, _| {
                use gpui_kit::test::TestQueryExt as _;
                window
                    .elements()
                    .into_iter()
                    .find(|element| element.label().is_some_and(|label| label == "Message"))
                    .expect("the reply box is drawn")
                    .bounds()
            })
        };
        for (replies, last) in [(0..2, "thread.r1"), (0..60, "thread.r59")] {
            cx.update(|_, cx| {
                view.update(cx, |pane, cx| {
                    pane.set_thread(thread(replies.clone(), false, false), cx)
                })
            });
            // The first frame the thread shows in.
            draw(&mut cx);
            let row = cx.debug_bounds(last).expect("the last reply is drawn");
            let gap = reply_box(&mut cx).top() - row.bottom();
            assert!(
                gap >= gpui_kit::px(0.) && gap < gpui_kit::px(120.),
                "{} replies: {gap:?} between the last one and the reply box",
                replies.len()
            );
        }
    }

    /// With unread replies a thread opens at its "New messages" line when
    /// that is out of view, also when its replies come after its root, or
    /// again as sync fetches them; one set to open at the newest does not.
    #[gpui_kit::test]
    fn an_unread_thread_opens_at_its_new_messages_line(cx: &mut gpui_kit::TestAppContext) {
        let (view, _, mut cx) = pane(cx);
        cx.simulate_resize(gpui_kit::size(gpui_kit::px(400.), gpui_kit::px(800.)));
        let unread = |root: &str| ThreadModel {
            root: post(root),
            new_from: Some("r10".into()),
            ..thread(0..60, false, false)
        };
        let show = |model: ThreadModel, cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| view.update(cx, |pane, cx| pane.set_thread(model, cx)));
            draw(cx);
        };
        let drawn = |cx: &mut gpui_kit::VisualTestContext| {
            (
                cx.debug_bounds("thread.r10").is_some(),
                cx.debug_bounds("thread.r59").is_some(),
            )
        };
        show(unread("a"), &mut cx);
        assert_eq!(drawn(&mut cx), (true, false), "at the line");
        show(unread("a"), &mut cx);
        assert_eq!(drawn(&mut cx), (true, false), "published again");
        // The server's first page starts below what the cache had.
        let page = ThreadModel {
            new_from: Some("r10".into()),
            root: post("a"),
            ..thread(5..60, true, false)
        };
        show(page, &mut cx);
        assert_eq!(drawn(&mut cx), (true, false), "cut to a page");
        let alone = ThreadModel {
            replies: Vec::new(),
            new_from: None,
            ..unread("b")
        };
        show(alone, &mut cx);
        show(unread("b"), &mut cx);
        assert_eq!(drawn(&mut cx), (true, false), "after its root");
        cx.update(|_, cx| {
            SettingsStore::global(cx).clone().update(cx, |store, cx| {
                store.update(cx, |settings| settings.open_at_newest = true)
            })
        });
        show(unread("c"), &mut cx);
        assert_eq!(drawn(&mut cx), (false, true), "at the newest");
    }

    /// #620, #680: a thread post shows the channel's hover toolbar, and
    /// its add-reaction button opens the full emoji picker.
    #[gpui_kit::test]
    fn a_thread_post_can_be_reacted_to_from_its_hover_toolbar(cx: &mut gpui_kit::TestAppContext) {
        let (view, _, mut cx) = pane(cx);
        cx.update(|_, cx| {
            view.update(cx, |pane, cx| {
                pane.set_thread(thread(0..2, false, false), cx)
            })
        });
        draw(&mut cx);
        let row = cx.debug_bounds("thread.r1").expect("the reply is drawn");
        cx.simulate_mouse_move(row.center(), None, Default::default());
        draw(&mut cx);
        let react = cx
            .debug_bounds("thread.r1.react")
            .expect("hovering shows the add-reaction button");
        cx.simulate_click(react.center(), Default::default());
        assert!(view.read_with(&cx, |pane, _| pane.picker_open));
    }

    /// The thread's avatar and name open the author's profile card, as in
    /// the channel (#118, #212): a click pins it, resting on the name opens
    /// it, and the card asks for the person's attributes.
    #[gpui_kit::test]
    fn a_thread_avatar_opens_the_authors_profile_card(cx: &mut gpui_kit::TestAppContext) {
        let (view, events, mut cx) = pane(cx);
        let ada = crate::preview::profiles().remove(0);
        let mut model = thread(0..1, false, false);
        model.root.author = ada.display_name.clone();
        model.root.author_id = ada.user_id.clone();
        model.people = vec![ada.clone()];
        cx.update(|_, cx| view.update(cx, |pane, cx| pane.set_thread(model, cx)));
        draw(&mut cx);
        // The popover's trigger is gpuicn's button: found by the id it gives
        // the card's, with a card count of zero.
        let trigger = |cx: &mut gpui_kit::VisualTestContext, slot: &str| {
            use gpui_kit::test::TestWindowExt as _;
            let id = gpui_kit::ElementId::NamedChild(
                std::sync::Arc::new(gpui_kit::ElementId::Name(
                    format!("thread.root.{slot}.0").into(),
                )),
                "trigger".into(),
            );
            cx.update(|window, _| window.find(id).bounds())
        };
        let with_presence = style::presence_name(&ada.display_name, ada.presence);
        let open_cards = |cx: &mut gpui_kit::VisualTestContext| {
            use gpui_kit::test::TestQueryExt as _;
            cx.update(|window, _| {
                window
                    .find_all_by_role(gpui_kit::Role::Dialog)
                    .into_iter()
                    .filter(|card| {
                        // The avatar's card says how they are too.
                        card.label() == Some(ada.display_name.as_ref())
                            || card.label() == Some(with_presence.as_ref())
                    })
                    .count()
            })
        };
        let avatar = trigger(&mut cx, "avatar");
        let name = trigger(&mut cx, "author");
        assert_eq!(open_cards(&mut cx), 0, "no card before the pointer comes");
        cx.simulate_click(avatar.center(), Default::default());
        draw(&mut cx);
        cx.run_until_parked();
        // Asked for on every frame the card draws without them, as the
        // channel asks; the window dedupes the request.
        assert!(
            !events.borrow().is_empty()
                && events.borrow().iter().all(
                    |event| matches!(event, RightPaneEvent::ProfileShown(id) if *id == ada.user_id)
                ),
            "a click on the avatar opens the card, which asks for the attributes: {:?}",
            events.borrow()
        );
        assert_eq!(open_cards(&mut cx), 1, "the click pins the avatar's card");
        events.borrow_mut().clear();
        cx.simulate_mouse_move(name.center(), None, Default::default());
        // gpuicn opens a hover popover after a rest of half a second.
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        draw(&mut cx);
        assert!(
            events.borrow().iter().any(
                |event| matches!(event, RightPaneEvent::ProfileShown(id) if *id == ada.user_id)
            ),
            "resting on the name opens the card too"
        );
        assert_eq!(open_cards(&mut cx), 2, "the avatar's stays pinned");
        // Someone unknown keeps a plain avatar: no card to open.
        assert!(view.read_with(&cx, |pane, _| pane.profile_of("nobody").is_none()));
    }

    /// #2225: a thread opened from the Threads view has no open channel's
    /// people behind it; its avatars show its own people's presence.
    #[gpui_kit::test]
    fn a_thread_shows_presence_without_an_open_channel(cx: &mut gpui_kit::TestAppContext) {
        let (view, _, mut cx) = pane(cx);
        let mut ada = crate::preview::profiles().remove(0);
        ada.presence = Presence::Away;
        let mut model = thread(0..1, false, false);
        model.root.author = ada.display_name.clone();
        model.root.author_id = ada.user_id.clone();
        model.people = vec![ada.clone()];
        cx.update(|_, cx| view.update(cx, |pane, cx| pane.set_thread(model, cx)));
        draw(&mut cx);
        view.read_with(&cx, |pane, _| {
            assert!(pane.profiles.is_empty(), "no channel is open");
            assert_eq!(
                pane.author_of(&ada.display_name)
                    .and_then(|(presence, _)| presence),
                Some(Presence::Away)
            );
        });
    }

    /// #2223: the reply box's `@` suggestions show each person's picture,
    /// as the channel's do, and never the user themselves.
    #[gpui_kit::test]
    fn reply_suggestions_have_pictures(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;
        let (view, _, mut cx) = pane(cx);
        let mut people = crate::preview::profiles();
        people.truncate(2);
        people[0].own = false;
        people[1].own = true;
        let mut model = thread(0..1, false, false);
        model.people = people.clone();
        cx.update(|window, cx| {
            view.update(cx, |pane, cx| pane.set_thread(model, cx));
            let input = view.read(cx).composer.read(cx).input().clone();
            input.read(cx).focus_handle(cx).focus(window, cx);
        });
        draw(&mut cx);
        cx.simulate_input("@");
        cx.run_until_parked();
        draw(&mut cx);
        let picture = |cx: &mut gpui_kit::VisualTestContext, username: &str| {
            let id = gpui_kit::ElementId::Name(format!("suggest.{username}").into());
            cx.update(|window, _| window.find_all(id).len())
        };
        assert_eq!(picture(&mut cx, &people[0].username), 1);
        assert_eq!(picture(&mut cx, &people[1].username), 0, "not the user");
        cx.update(|_, cx| {
            let id = RightPaneView::suggested_id(view.downgrade());
            assert_eq!(
                id(&people[0].username, cx).as_ref(),
                Some(&people[0].user_id)
            );
        });
    }

    /// #620: a reaction a reply doesn't have yet shows at once and is
    /// sent. Before, only an emoji already on the reply could be added.
    #[gpui_kit::test]
    fn a_new_reaction_on_a_reply_shows_and_is_sent(cx: &mut gpui_kit::TestAppContext) {
        let (view, events, mut cx) = pane(cx);
        cx.update(|_, cx| {
            view.update(cx, |pane, cx| {
                pane.set_thread(thread(0..2, false, false), cx);
                pane.toggle_reaction("r1".into(), "👍".into(), cx);
            })
        });
        let reactions = view.read_with(&cx, |pane, _| {
            pane.thread_post(&"r1".into())
                .map(|post| post.reactions.clone())
                .unwrap_or_default()
        });
        assert_eq!(reactions.len(), 1);
        assert_eq!(
            (
                reactions[0].emoji.as_ref(),
                reactions[0].count,
                reactions[0].mine
            ),
            ("👍", 1, true)
        );
        assert_eq!(
            *events.borrow(),
            [RightPaneEvent::ToggleReaction {
                post: "r1".into(),
                emoji: "👍".into()
            }]
        );
    }

    /// #163: offline, a reaction or an edit to a sent reply is refused
    /// before the thread changes, and older replies wait for the
    /// connection instead of a spinner that never ends.
    #[gpui_kit::test]
    fn offline_the_thread_refuses_server_actions_and_waits(cx: &mut gpui_kit::TestAppContext) {
        let (view, events, mut cx) = pane(cx);
        cx.update(|_, cx| {
            view.update(cx, |pane, cx| {
                pane.set_offline(true, cx);
                pane.set_thread(thread(0..3, true, false), cx);
            })
        });
        draw(&mut cx);
        cx.update(|window, cx| {
            view.update(cx, |pane, cx| {
                pane.toggle_reaction("r1".into(), "👍".into(), cx);
                pane.toggle_follow(cx);
                pane.ask_discard("r2".into(), window, cx);
                assert_eq!(pane.discarding, None);
            })
        });
        assert_eq!(
            *events.borrow(),
            [
                RightPaneEvent::Offline("add reaction"),
                RightPaneEvent::Offline("follow thread"),
                RightPaneEvent::Offline("delete"),
            ],
            "no page of older replies was asked for"
        );
        assert!(view.read_with(&cx, |pane, _| !pane.loading_older));

        // Back online, the older page is asked for.
        events.borrow_mut().clear();
        cx.update(|_, cx| view.update(cx, |pane, cx| pane.set_offline(false, cx)));
        draw(&mut cx);
        assert_eq!(
            *events.borrow(),
            [RightPaneEvent::LoadOlderReplies("root".into())]
        );
    }

    /// #122, with S1's measurement: a 500-reply thread opens on its newest
    /// 50, and the 450 older ones go in above without moving the reply the
    /// reader is looking at.
    #[gpui_kit::test]
    fn an_older_page_goes_in_without_moving_the_reader(cx: &mut gpui_kit::TestAppContext) {
        let (view, events, mut cx) = pane(cx);
        cx.update(|_, cx| {
            view.update(cx, |pane, cx| {
                pane.set_thread(thread(450..500, true, false), cx)
            })
        });
        draw(&mut cx);
        // Opened at the newest reply, far from the oldest loaded one.
        assert!(events.borrow().is_empty(), "{:?}", events.borrow());

        let list = view.read_with(&cx, |pane, _| pane.list.clone());
        cx.update(|_, cx| list.update(cx, |list, cx| list.scroll_to_item(THREAD_HEAD + 20, cx)));
        draw(&mut cx);
        let before = list.read_with(&cx, |list, _| list.logical_scroll_top());
        assert_eq!(before.item_ix, THREAD_HEAD + 20);

        cx.update(|_, cx| {
            view.update(cx, |pane, cx| {
                pane.set_thread(thread(0..500, false, false), cx)
            })
        });
        draw(&mut cx);
        let after = list.read_with(&cx, |list, _| list.logical_scroll_top());
        assert_eq!(after.item_ix, before.item_ix + 450);
        assert_eq!(after.offset_in_item, before.offset_in_item);
        let shown = view.read_with(&cx, |pane, _| match &pane.content {
            Some(RightPaneContent::Thread(thread)) => {
                thread.replies[after.item_ix - THREAD_HEAD].id.clone()
            }
            _ => SharedString::default(),
        });
        assert_eq!(shown.as_ref(), "r470", "the same reply is at the top");
        assert_eq!(list.read_with(&cx, |list, _| list.item_count()), 503);
    }

    /// Reaching the oldest loaded reply asks once for the page before it;
    /// a failed page offers Retry instead of asking again.
    /// #141: a notification's click opens the thread before sync has
    /// sent it; once it arrives the pane scrolls to the reply and tints it.
    #[gpui_kit::test]
    fn a_jump_waits_for_its_thread_and_tints_the_reply(cx: &mut gpui_kit::TestAppContext) {
        let (view, _, mut cx) = pane(cx);
        cx.update(|_, cx| {
            view.update(cx, |pane, cx| {
                pane.set_content(None, cx);
                pane.jump_to("root".into(), "r10".into(), cx);
            })
        });
        draw(&mut cx);
        assert_eq!(
            view.read_with(&cx, |pane, _| pane.permalink().cloned()),
            None
        );

        // Another thread does not take the jump.
        cx.update(|_, cx| {
            view.update(cx, |pane, cx| {
                pane.set_thread(
                    ThreadModel {
                        root: Post {
                            root_id: SharedString::default(),
                            ..post("other")
                        },
                        ..thread(0..50, false, false)
                    },
                    cx,
                )
            })
        });
        assert_eq!(
            view.read_with(&cx, |pane, _| pane.permalink().cloned()),
            None
        );

        cx.update(|_, cx| {
            view.update(cx, |pane, cx| {
                pane.set_content(None, cx);
                pane.jump_to("root".into(), "r10".into(), cx);
                pane.set_thread(thread(0..200, false, false), cx);
            })
        });
        draw(&mut cx);
        assert_eq!(
            view.read_with(&cx, |pane, _| pane.permalink().cloned()),
            Some("r10".into())
        );
        let list = view.read_with(&cx, |pane, _| pane.list.clone());
        let top = list.read_with(&cx, |list, _| list.logical_scroll_top());
        assert_eq!(top.item_ix, THREAD_HEAD + 10);
    }

    #[gpui_kit::test]
    fn the_oldest_reply_asks_for_the_page_before_it(cx: &mut gpui_kit::TestAppContext) {
        let (view, events, mut cx) = pane(cx);
        cx.update(|_, cx| {
            view.update(cx, |pane, cx| {
                pane.set_thread(thread(498..500, true, false), cx)
            })
        });
        draw(&mut cx);
        draw(&mut cx);
        let asked = |events: &[RightPaneEvent]| {
            events
                .iter()
                .filter(|event| matches!(event, RightPaneEvent::LoadOlderReplies(root) if root == "root"))
                .count()
        };
        assert_eq!(asked(&events.borrow()), 1);
        assert!(view.read_with(&cx, |pane, _| pane.loading_older));
        assert!(cx.debug_bounds("right-pane.older").is_some());

        cx.update(|_, cx| {
            view.update(cx, |pane, cx| {
                pane.set_thread(thread(498..500, true, true), cx)
            })
        });
        draw(&mut cx);
        assert_eq!(asked(&events.borrow()), 1, "a failed page waits for Retry");
        let retry = cx
            .debug_bounds("right-pane.older.retry")
            .expect("Retry shows");
        cx.simulate_click(retry.center(), Default::default());
        draw(&mut cx);
        assert_eq!(asked(&events.borrow()), 2);

        cx.update(|_, cx| {
            view.update(cx, |pane, cx| {
                pane.set_thread(thread(0..500, false, false), cx)
            })
        });
        draw(&mut cx);
        assert_eq!(
            asked(&events.borrow()),
            2,
            "at the root: nothing more to ask"
        );
        assert!(cx.debug_bounds("right-pane.older").is_none());
    }

    /// #107: single keys act on the selected thread row as in the channel.
    #[gpui_kit::test]
    fn single_keys_act_on_the_selected_reply(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let thread = ThreadModel {
            channel_id: "c-town".into(),
            channel_name: "town".into(),
            direct: false,
            closed: None,
            root: post("root"),
            replies: vec![Post {
                mine: true,
                status: PostStatus::Sent,
                ..post("r1")
            }],
            following: true,
            new_from: None,
            reply_count: 1,
            older: false,
            failed_older: false,
            no_reactions: false,
            rights: ThreadRights::default(),
            waiting_on: Vec::new(),
            people: Vec::new(),
        };
        let window = cx.add_window(|window, cx| RightPaneView::new("me", window, cx));
        let view = window.root(cx).unwrap();
        let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        cx.update(|cx| {
            let events = events.clone();
            cx.subscribe(&view, move |_, event: &RightPaneEvent, _| {
                if matches!(
                    event,
                    RightPaneEvent::SetPinned { .. }
                        | RightPaneEvent::SetSaved { .. }
                        | RightPaneEvent::MarkUnread(_)
                ) {
                    events.borrow_mut().push(event.clone());
                }
            })
            .detach();
        });
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        let key = |k: &'static str| gpui_kit::Keystroke::parse(k).unwrap();
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.set_content(Some(RightPaneContent::Thread(std::rc::Rc::new(thread))), cx);
                let reply = Some(THREAD_HEAD);
                assert!(view.selection_key(&key("p"), reply, window, cx));
                assert!(view.selection_key(&key("s"), reply, window, cx));
                assert!(view.selection_key(&key("u"), Some(0), window, cx));
                // Someone else's root is not the user's to edit; a modifier
                // leaves the key to the app.
                assert!(!view.selection_key(&key("e"), Some(0), window, cx));
                assert!(!view.selection_key(&key("ctrl-p"), reply, window, cx));
                assert!(view.selection_key(&key("e"), reply, window, cx));
                assert!(view.editing.is_some());
                assert_eq!(view.selection, None);
            })
        });
        let events = events.borrow();
        assert!(
            matches!(&events[0], RightPaneEvent::SetPinned { post, pinned: true } if post == "r1")
        );
        assert!(
            matches!(&events[1], RightPaneEvent::SetSaved { post, saved: true } if post == "r1")
        );
        assert!(matches!(&events[2], RightPaneEvent::MarkUnread(post) if post == "root"));
        assert_eq!(events.len(), 3);
    }

    /// The user's own root is edited and deleted from its thread too, and
    /// deleting it says how many replies go with it. Shift+U reads up to a
    /// reply, as the menu's key says.
    #[gpui_kit::test]
    fn the_root_is_the_users_to_change_in_its_thread(cx: &mut gpui_kit::TestAppContext) {
        let (view, events, mut cx) = pane(cx);
        let key = |k: &'static str| gpui_kit::Keystroke::parse(k).unwrap();
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                let mut model = thread(0..3, false, false);
                model.root.mine = true;
                view.set_content(Some(RightPaneContent::Thread(std::rc::Rc::new(model))), cx);
                assert!(view.selection_key(&key("shift-u"), Some(THREAD_HEAD), window, cx));
                assert!(view.selection_key(&key("e"), Some(0), window, cx));
                assert!(view.editing.is_some());
                view.save_edit("Changed.".into(), window, cx);
                assert!(view.thread_post(&"root".into()).unwrap().edited);
                assert!(view.selection_key(&key("delete"), Some(0), window, cx));
                assert_eq!(view.discarding.as_deref(), Some("root"));
                view.discard("root".into(), cx);
                assert!(view.thread_post(&"root".into()).is_some(), "sync drops it");
            })
        });
        draw(&mut cx);
        let events = events.borrow();
        let has = |wanted: RightPaneEvent| events.contains(&wanted);
        assert!(has(RightPaneEvent::MarkUnread("r1".into())));
        assert!(has(RightPaneEvent::Delete("root".into())));
        assert!(has(RightPaneEvent::SaveEdit {
            post: "root".into(),
            text: "Changed.".into(),
            file_ids: None,
            uploads: Vec::new(),
        }));
    }

    /// #117, #118: the user's sent reply is edited in place, marked
    /// edited, and emptying it asks to delete it for everyone.
    #[gpui_kit::test]
    fn a_sent_reply_is_edited_or_deleted(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let mine = Post {
            mine: true,
            status: PostStatus::Sent,
            body: "Shipping today.".into(),
            ..post("r1")
        };
        let thread = ThreadModel {
            channel_id: "c-town".into(),
            channel_name: "town".into(),
            direct: false,
            closed: None,
            root: Post {
                mine: true,
                ..post("root")
            },
            replies: vec![mine],
            following: true,
            new_from: None,
            reply_count: 1,
            older: false,
            failed_older: false,
            no_reactions: false,
            rights: ThreadRights::default(),
            waiting_on: Vec::new(),
            people: Vec::new(),
        };
        let window = cx.add_window(|window, cx| RightPaneView::new("me", window, cx));
        let view = window.root(cx).unwrap();
        let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        cx.update(|cx| {
            let events = events.clone();
            cx.subscribe(&view, move |_, event: &RightPaneEvent, _| {
                if matches!(
                    event,
                    RightPaneEvent::SaveEdit { .. }
                        | RightPaneEvent::Delete(_)
                        | RightPaneEvent::Discard(_)
                ) {
                    events.borrow_mut().push(event.clone());
                }
            })
            .detach();
        });
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.set_content(Some(RightPaneContent::Thread(std::rc::Rc::new(thread))), cx);
                // Their own root is theirs to edit here too.
                view.start_edit("root".into(), window, cx);
                assert!(view.editing.is_some());
                view.cancel_edit(window, cx);
                view.start_edit("r1".into(), window, cx);
                assert!(view.editing.is_some());
                view.save_edit("Shipping tomorrow.".into(), window, cx);
                let reply = view.thread_post(&"r1".into()).unwrap();
                assert_eq!(reply.body.as_ref(), "Shipping tomorrow.");
                assert!(reply.edited);

                view.start_edit("r1".into(), window, cx);
                view.save_edit("  ".into(), window, cx);
                assert!(view.editing.is_none());
                assert_eq!(view.discarding.as_deref(), Some("r1"));
                let id = view.discarding.take().unwrap();
                view.discard(id, cx);
                assert!(view.thread_post(&"r1".into()).is_none());
            })
        });
        let events = events.borrow();
        assert!(matches!(&events[0], RightPaneEvent::SaveEdit { post, .. } if post == "r1"));
        assert!(matches!(&events[1], RightPaneEvent::Delete(post) if post == "r1"));
        assert_eq!(events.len(), 2);
    }

    /// The edit box adds files to a sent reply: their uploads report to the
    /// pane by id, and the save sends them with the reply's own files.
    #[gpui_kit::test]
    fn an_edit_adds_files_to_a_reply(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let mine = Post {
            mine: true,
            status: PostStatus::Sent,
            body: "Slides attached.".into(),
            files: vec![crate::attachments::PostFile {
                id: "f1".into(),
                name: "slides.pdf".into(),
                size: 10,
                preview: None,
                width: 0,
                height: 0,
                missing: false,
            }],
            ..post("r1")
        };
        let thread = ThreadModel {
            channel_id: "c-town".into(),
            channel_name: "town".into(),
            direct: false,
            closed: None,
            root: post("root"),
            replies: vec![mine],
            following: true,
            new_from: None,
            reply_count: 1,
            older: false,
            failed_older: false,
            no_reactions: false,
            rights: ThreadRights::default(),
            waiting_on: Vec::new(),
            people: Vec::new(),
        };
        let window = cx.add_window(|window, cx| RightPaneView::new("me", window, cx));
        let view = window.root(cx).unwrap();
        let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        cx.update(|cx| {
            let events = events.clone();
            cx.subscribe(&view, move |_, event: &RightPaneEvent, _| {
                if let RightPaneEvent::SaveEdit { .. } = event {
                    events.borrow_mut().push(event.clone());
                }
            })
            .detach();
        });
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.set_content(Some(RightPaneContent::Thread(std::rc::Rc::new(thread))), cx);
                view.start_edit("r1".into(), window, cx);
                view.add_edit_sources(
                    vec![UploadSource::Path(std::path::PathBuf::from(
                        "/tmp/notes.txt",
                    ))],
                    cx,
                );
                let id = "thread-upload-edit-1";
                assert!(id.starts_with(UPLOAD_PREFIX));
                view.set_upload_status(id, AttachmentStatus::Ready, window, cx);
                view.save_edit("Slides attached.".into(), window, cx);
                assert!(view.editing.is_none());
                assert_eq!(view.thread_post(&"r1".into()).unwrap().files.len(), 2);
            })
        });
        assert_eq!(
            *events.borrow(),
            [RightPaneEvent::SaveEdit {
                post: "r1".into(),
                text: "Slides attached.".into(),
                file_ids: Some(vec!["f1".to_owned()]),
                uploads: vec!["thread-upload-edit-1".into()],
            }]
        );
    }

    /// #195: a reply queued while offline is edited in place or discarded
    /// from the thread, as in the channel, and sync hears of both.
    #[gpui_kit::test]
    fn a_queued_reply_can_be_edited_or_discarded(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let waiting = |id: &str, body: &str| Post {
            mine: true,
            status: PostStatus::Pending,
            body: body.to_owned().into(),
            // Grouped under the reply before it, which is also the user's.
            continues: true,
            ..post(id)
        };
        let thread = ThreadModel {
            channel_id: "c-town".into(),
            channel_name: "town".into(),
            direct: false,
            closed: None,
            root: post("root"),
            replies: vec![
                Post {
                    continues: false,
                    ..waiting("me:1", "First.")
                },
                waiting("me:2", "Pushing the fix now."),
            ],
            following: true,
            new_from: None,
            reply_count: 2,
            older: false,
            failed_older: false,
            no_reactions: false,
            rights: ThreadRights::default(),
            waiting_on: Vec::new(),
            people: Vec::new(),
        };
        let window = cx.add_window(|window, cx| RightPaneView::new("me", window, cx));
        let view = window.root(cx).unwrap();
        let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        cx.update(|cx| {
            let events = events.clone();
            cx.subscribe(&view, move |_, event: &RightPaneEvent, _| {
                if matches!(
                    event,
                    RightPaneEvent::SaveEdit { .. } | RightPaneEvent::Discard(_)
                ) {
                    events.borrow_mut().push(event.clone());
                }
            })
            .detach();
        });
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        let body = |view: &RightPaneView, id: &str| {
            view.thread_post(&id.into())
                .map(|post| (post.body.to_string(), post.edited))
        };
        let waiting_rows = |view: &RightPaneView, post: &Post, cx: &mut Context<RightPaneView>| {
            let place = view.menu_place(post, cx);
            post_menu::commands(&cx.entity().downgrade(), post, &place, cx)
                .into_iter()
                .map(|command| command.id.to_string())
                .filter(|id| id.ends_with(".edit") || id.ends_with(".discard"))
                .collect::<Vec<_>>()
        };
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.set_content(Some(RightPaneContent::Thread(std::rc::Rc::new(thread))), cx);
                // Online, it is on its way: no menu items, no editor.
                view.set_away(false, cx);
                let reply = view.thread_post(&"me:2".into()).unwrap().clone();
                assert!(!queued(&reply, view.away));
                assert!(waiting_rows(view, &reply, cx).is_empty());
                view.start_edit("me:2".into(), window, cx);
                assert!(view.editing.is_none());

                // Offline, it waits: the menu offers Edit and Discard…,
                // and the row keeps its header for the clock.
                view.set_away(true, cx);
                assert!(queued(&reply, view.away));
                assert_eq!(
                    waiting_rows(view, &reply, cx),
                    ["thread.context.edit", "thread.context.discard"]
                );
                view.start_edit("me:2".into(), window, cx);
                assert!(view.editing.is_some());
                view.save_edit("Pushing the fix tonight.".into(), window, cx);
                assert!(view.editing.is_none());
                assert_eq!(
                    body(view, "me:2"),
                    Some(("Pushing the fix tonight.".to_owned(), false))
                );

                // Discard asks first, then the row goes and sync drops it.
                view.ask_discard("me:1".into(), window, cx);
                assert_eq!(view.discarding.as_deref(), Some("me:1"));
                let id = view.discarding.take().unwrap();
                view.discard(id, cx);
                assert_eq!(body(view, "me:1"), None);
                assert!(!view.thread_post(&"me:2".into()).unwrap().continues);
            })
        });
        // The thread draws with the queued reply in it.
        cx.run_until_parked();
        assert_eq!(
            *events.borrow(),
            [
                RightPaneEvent::SaveEdit {
                    post: "me:2".into(),
                    text: "Pushing the fix tonight.".into(),
                    file_ids: None,
                    uploads: vec![],
                },
                RightPaneEvent::Discard("me:1".into()),
            ]
        );
    }

    /// #114: each thread keeps its own reply draft; switching threads saves
    /// the one left and restores the one opened, and replying clears it.
    #[gpui_kit::test]
    fn a_threads_reply_draft_survives_switching_threads(cx: &mut gpui_kit::TestAppContext) {
        use crate::composer_draft::SAVE_PAUSE;
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let posts = crate::preview::channel("general").unwrap().posts;
        let thread = |index: usize| {
            RightPaneContent::Thread(std::rc::Rc::new(
                crate::preview::thread("general", &posts[index].id).unwrap(),
            ))
        };
        let (first, second) = (thread(0), thread(1));
        let (pane, cx) = cx.add_window_view(|window, cx| RightPaneView::new("me", window, cx));
        let saves = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        cx.update(|_, cx| {
            let saves = saves.clone();
            cx.subscribe(&pane, move |_, event: &RightPaneEvent, _| {
                if let RightPaneEvent::SaveDraft(save) = event {
                    saves
                        .borrow_mut()
                        .push((save.key.root_id.to_string(), save.text.to_string()));
                }
            })
            .detach();
        });
        let show = |content: &RightPaneContent, cx: &mut gpui_kit::VisualTestContext| {
            let content = content.clone();
            cx.update(|_, cx| pane.update(cx, |pane, cx| pane.set_content(Some(content), cx)));
            cx.run_until_parked();
        };
        let focus = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, cx| {
                let composer = pane.read(cx).composer.clone();
                composer.update(cx, |composer, cx| composer.focus(window, cx));
            });
        };
        let text = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| pane.read(cx).composer.read(cx).value(cx).to_string())
        };
        let root = |content: &RightPaneContent| match content {
            RightPaneContent::Thread(thread) => thread.root.id.to_string(),
            _ => unreachable!(),
        };

        show(&first, cx);
        focus(cx);
        cx.simulate_input("on it");
        cx.executor().advance_clock(SAVE_PAUSE);
        cx.run_until_parked();
        assert_eq!(
            saves.borrow_mut().drain(..).collect::<Vec<_>>(),
            [(root(&first), "on it".to_owned())]
        );

        show(&second, cx);
        assert_eq!(text(cx), "");
        show(&first, cx);
        assert_eq!(text(cx), "on it");
        assert!(saves.borrow().is_empty(), "restoring saves nothing");

        cx.update(|window, cx| {
            pane.update(cx, |pane, cx| {
                let text = pane.composer.read(cx).value(cx);
                pane.reply(text, window, cx);
            })
        });
        cx.run_until_parked();
        assert_eq!(text(cx), "");
        assert_eq!(
            saves.borrow_mut().drain(..).collect::<Vec<_>>(),
            [(root(&first), String::new())]
        );
    }

    /// #188: the reply composer asks about its link once typing pauses,
    /// and a reply whose preview was removed goes without one.
    #[gpui_kit::test]
    fn a_reply_drafts_link_is_previewed_once_and_can_be_removed(cx: &mut gpui_kit::TestAppContext) {
        use crate::draft_link::PAUSE;
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let posts = crate::preview::channel("general").unwrap().posts;
        let thread = RightPaneContent::Thread(std::rc::Rc::new(
            crate::preview::thread("general", &posts[0].id).unwrap(),
        ));
        let (pane, cx) = cx.add_window_view(|window, cx| RightPaneView::new("me", window, cx));
        let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        cx.update(|window, cx| {
            let events = events.clone();
            cx.subscribe(&pane, move |_, event: &RightPaneEvent, _| match event {
                RightPaneEvent::PreviewLink(_) | RightPaneEvent::Reply { .. } => {
                    events.borrow_mut().push(event.clone());
                }
                _ => {}
            })
            .detach();
            pane.update(cx, |pane, cx| pane.set_content(Some(thread), cx));
            let composer = pane.read(cx).composer.clone();
            composer.update(cx, |composer, cx| composer.focus(window, cx));
        });
        cx.run_until_parked();
        let url = "https://github.com/karyalabs/matty";

        cx.simulate_input("see https://github.com/karyalabs/matty");
        cx.executor().advance_clock(PAUSE / 2);
        cx.run_until_parked();
        assert!(events.borrow().is_empty(), "nothing before the pause");
        cx.executor().advance_clock(PAUSE);
        cx.run_until_parked();
        cx.simulate_input(" too");
        cx.executor().advance_clock(PAUSE * 2);
        cx.run_until_parked();
        assert_eq!(
            events.borrow_mut().drain(..).collect::<Vec<_>>(),
            [RightPaneEvent::PreviewLink(url.into())],
            "one ask for the link"
        );

        let card = crate::embeds::LinkCard {
            url: url.into(),
            site_name: "GitHub".into(),
            title: "karyalabs/matty".into(),
            description: SharedString::default(),
            image: None,
        };
        let shown = cx.update(|_, cx| {
            pane.update(cx, |pane, cx| {
                pane.set_link_preview(url, Some(card), cx);
                pane.link
                    .preview("thread.link-preview", cx, |_, _, _| {}, |_, _, _| {})
                    .is_some()
            })
        });
        assert!(shown, "the card shows above the reply composer");

        cx.update(|window, cx| {
            pane.update(cx, |pane, cx| {
                pane.link.remove();
                let text = pane.composer.read(cx).value(cx);
                pane.reply(text, window, cx);
            })
        });
        cx.run_until_parked();
        assert!(matches!(
            events.borrow().as_slice(),
            [RightPaneEvent::Reply { unfurl: false, .. }]
        ));
    }

    /// #2029: "Reply and send to the channel" names the thread's channel on
    /// that reply only.
    #[gpui_kit::test]
    fn a_reply_can_also_go_to_the_channel_once(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let posts = crate::preview::channel("general").unwrap().posts;
        let model = crate::preview::thread("general", &posts[0].id).unwrap();
        let name = model.channel_name.clone();
        let thread = RightPaneContent::Thread(std::rc::Rc::new(model));
        let (pane, cx) = cx.add_window_view(|window, cx| RightPaneView::new("me", window, cx));
        let sent = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        cx.update(|window, cx| {
            let sent = sent.clone();
            cx.subscribe(&pane, move |_, event: &RightPaneEvent, _| {
                if let RightPaneEvent::Reply { to_channel, .. } = event {
                    sent.borrow_mut().push(to_channel.clone());
                }
            })
            .detach();
            pane.update(cx, |pane, cx| pane.set_content(Some(thread), cx));
            let composer = pane.read(cx).composer.clone();
            composer.update(cx, |composer, cx| composer.focus(window, cx));
        });
        cx.run_until_parked();
        for (to_channel, text) in [(true, "Shipped it"), (false, "Thanks all")] {
            cx.simulate_input(text);
            cx.update(|window, cx| {
                pane.update(cx, |pane, cx| {
                    pane.to_channel_next = to_channel;
                    let text = pane.composer.read(cx).value(cx);
                    pane.reply(text, window, cx);
                })
            });
            cx.run_until_parked();
        }
        assert_eq!(*sent.borrow(), [Some(name), None]);
    }

    /// A reply whose attachment has an Approve button and a region menu.
    fn interactive_reply() -> Post {
        let api: matty_api::models::Post = serde_json::from_value(serde_json::json!({
            "id": "r1",
            "props": {"attachments": [{
                "text": "Deploy?",
                "actions": [
                    {"id": "go", "type": "button", "name": "Approve", "cookie": "k1"},
                    {"id": "where", "type": "select", "name": "Region",
                     "options": [{"text": "EU", "value": "eu"}]}
                ]
            }]}
        }))
        .unwrap();
        Post {
            embeds: crate::embeds::from_post(&api),
            ..post("r1")
        }
    }

    /// #211: a thread reply draws its attachment's buttons, and a press
    /// asks the window to run the action, as in the channel; offline it is
    /// refused first.
    #[gpui_kit::test]
    fn a_button_in_the_thread_runs_its_action(cx: &mut gpui_kit::TestAppContext) {
        let (view, events, mut cx) = pane(cx);
        cx.update(|_, cx| {
            view.update(cx, |pane, cx| {
                let mut thread = thread(0..0, false, false);
                thread.replies = vec![interactive_reply()];
                pane.set_thread(thread, cx);
            })
        });
        draw(&mut cx);
        draw(&mut cx);
        let press = |cx: &mut gpui_kit::VisualTestContext| {
            let bounds = cx
                .debug_bounds("post-action-go")
                .expect("the thread draws the button");
            cx.simulate_click(bounds.center(), Default::default());
        };
        press(&mut cx);
        assert_eq!(
            *events.borrow(),
            [RightPaneEvent::PostAction(
                crate::interactive::ActionChoice {
                    post_id: "r1".into(),
                    action_id: "go".into(),
                    selected: None,
                    cookie: "k1".into(),
                }
            )]
        );
        events.borrow_mut().clear();
        cx.update(|_, cx| view.update(cx, |pane, cx| pane.set_offline(true, cx)));
        draw(&mut cx);
        press(&mut cx);
        assert_eq!(*events.borrow(), [RightPaneEvent::Offline("run action")]);
    }

    /// #211: dismissing an ephemeral reply drops it here and tells the
    /// window.
    #[gpui_kit::test]
    fn an_ephemeral_reply_can_be_dismissed(cx: &mut gpui_kit::TestAppContext) {
        let (view, events, mut cx) = pane(cx);
        cx.update(|_, cx| {
            view.update(cx, |pane, cx| {
                let mut thread = thread(0..1, false, false);
                thread.replies.push(Post {
                    status: PostStatus::Ephemeral,
                    ..post("e1")
                });
                pane.set_thread(thread, cx);
                pane.dismiss("e1".into(), cx);
            })
        });
        draw(&mut cx);
        let replies = view.read_with(&cx, |pane, _| match pane.content() {
            Some(RightPaneContent::Thread(thread)) => thread.replies.len(),
            _ => 0,
        });
        assert_eq!(replies, 1);
        assert_eq!(
            *events.borrow(),
            [RightPaneEvent::DismissEphemeral("e1".into())]
        );
    }

    #[test]
    fn mentions_split_by_why_they_mention_the_user() {
        let with = |body: &str| {
            let mut post = post("p1");
            post.body = body.to_owned().into();
            post.own_mentions = crate::links::OwnMentions {
                username: "ada".into(),
                channel_wide: true,
                groups: vec!["developers".to_owned()].into(),
                ..Default::default()
            };
            MentionType::of(&post)
        };
        assert_eq!(with("@ada and @channel, look"), MentionType::Direct);
        assert_eq!(with("@channel the demo moved"), MentionType::Group);
        assert_eq!(with("thanks @developers"), MentionType::Group);
        assert_eq!(with("the deploy is done, `@ada`"), MentionType::Keyword);
    }

    #[test]
    fn a_thread_is_quiet_after_a_month() {
        let day = 86_400_000;
        let now = 1_000 * day;
        assert_eq!(quiet_days(now - 29 * day, now), None);
        assert_eq!(quiet_days(now - 30 * day, now), Some(30));
        assert_eq!(quiet_days(now - 240 * day - 5, now), Some(240));
        assert_eq!(quiet_days(0, now), None);
    }

    #[test]
    fn one_per_thread_keeps_the_first_of_each() {
        let listed = |id: &str, root: &str| ListedPost {
            channel_id: "town".into(),
            channel_name: "town".into(),
            plain_name: SharedString::default(),
            post: Post {
                root_id: root.to_string().into(),
                ..post(id)
            },
        };
        let mut shown = vec![
            listed("r2", "root"),
            listed("solo", ""),
            listed("root", ""),
            listed("r1", "root"),
        ];
        assert_eq!(one_per_thread(&mut shown), 2);
        let ids: Vec<&str> = shown.iter().map(|item| item.post.id.as_ref()).collect();
        assert_eq!(ids, ["r2", "solo"]);
    }

    #[test]
    fn hiding_muted_leaves_out_their_results() {
        let listed = |channel: &str| ListedPost {
            channel_id: channel.to_string().into(),
            channel_name: channel.to_string().into(),
            plain_name: SharedString::default(),
            post: post("p"),
        };
        let results = vec![listed("alerts"), listed("town"), listed("alerts")];
        let muted: std::collections::HashSet<SharedString> = ["alerts".into()].into();
        let (shown, hidden) = without_muted(&results, &muted, true);
        assert_eq!(hidden, 2);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].channel_id.as_ref(), "town");
        assert_eq!(without_muted(&results, &muted, false).1, 0);
    }

    #[test]
    fn result_channels_count_most_first() {
        let listed = |channel: &str| ListedPost {
            channel_id: channel.to_string().into(),
            channel_name: format!("#{channel}").into(),
            plain_name: SharedString::default(),
            post: post("p"),
        };
        let results = vec![
            listed("town"),
            listed("alerts"),
            listed("alerts"),
            listed("dev"),
        ];
        let channels: Vec<(String, usize)> = result_channels(&results)
            .into_iter()
            .map(|(_, name, count)| (name.to_string(), count))
            .collect();
        assert_eq!(
            channels,
            [
                ("#alerts".into(), 2),
                ("#town".into(), 1),
                ("#dev".into(), 1)
            ]
        );
    }

    #[test]
    fn mention_dates_start_at_local_midnight() {
        let now: jiff::Zoned = "2026-12-03T15:30:00+01:00[Europe/Berlin]".parse().unwrap();
        let midnight: jiff::Zoned = "2026-12-03T00:00:00+01:00[Europe/Berlin]".parse().unwrap();
        let week: jiff::Zoned = "2026-11-27T00:00:00+01:00[Europe/Berlin]".parse().unwrap();
        assert_eq!(MentionDate::Any.since(&now), None);
        assert_eq!(
            MentionDate::Today.since(&now),
            Some(midnight.timestamp().as_millisecond())
        );
        assert_eq!(
            MentionDate::LastWeek.since(&now),
            Some(week.timestamp().as_millisecond())
        );
    }
}
