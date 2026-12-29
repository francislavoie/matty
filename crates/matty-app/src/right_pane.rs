//! The right pane (DESIGN.md §4): threads first, later search results,
//! saved, pinned, mentions and channel info. It shares the headers' 48px
//! height, separates from the channel with a hairline, and closes on
//! Escape.

mod schedule;

use std::ops::{Deref, DerefMut};
use std::rc::Rc;

use gpui_icons::{LucideIcon, lucide};
use gpui_kit::base::ElementExt as _;
use gpui_kit::base::input::{MoveDown, MoveUp};
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _, px,
};
use matty_model::file_kinds::FileKind as Kind;
use matty_model::search_terms::{self, DatePreset, Naming, with_date};

use crate::actions::{self, CloseRightPane};
use crate::attachments::SendGate;
use crate::channel::{
    ChannelModel, Post, PostKind, PostStatus, delete_confirm, plain_text, waiting_to_send,
};
use crate::channel_settings::ChannelField;
use crate::confirm::Confirm;
use crate::fields::{FocusSoon as _, TextEntity as _};
use crate::later::Later as _;
use crate::post_menu::{self, Act, At, Place, ThreadAct};
use crate::post_row::{self, RowParts, post_message};
use crate::profile::{UserProfile, profile_card, profile_pane};
use crate::sidebar::{ChannelKind, Presence, TagLook as _};
use crate::style::{
    self, TypeStyleExt as _, col, ghost_icon, ghost_sm, glyph, id, link_sm, link_xs, metrics,
    muted_icon, one_line, outline_sm, row, scaled,
};
use crate::surface::{PostEvent, PostHost, Surface, choices, file_images, ghost_xs, sends};
use crate::t;
use crate::ui::{
    avatar::{Avatar, AvatarSize},
    badge::{Badge, BadgeVariant},
    button::{Button, ButtonSize, ButtonVariant},
    composer::ComposerSuggestion,
    dialog::DialogHandle,
    input::{Input, InputEvent, InputState},
    menu::MenuItem,
    message::{MessageHighlight, new_messages_divider},
    message_list::{MessageList, MessageListState},
    popover::popover,
    spinner::Spinner,
    theme::UiTheme,
    toggle_group::{ToggleGroup, ToggleGroupItem},
    tooltip::{AnchoredTooltip as _, text_tooltip},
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
type VersionChanges = Vec<(matty_markdown::Change, String)>;

/// A thread: its root post and the replies loaded for it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThreadModel {
    /// The thread's channel, where its reply draft belongs.
    pub channel_id: SharedString,
    pub channel_name: SharedString,
    /// How many guests read the channel, once known, and whether another
    /// organization does (#1812).
    pub guests: usize,
    pub shared: bool,
    /// The channel is a direct or group message: its name shows as a
    /// person's, without `#`.
    pub direct: bool,
    /// Why no reply can be posted (an archived channel, or a deactivated
    /// person's direct message), shown in place of the composer.
    pub closed: Option<SharedString>,
    /// The longest reply the server takes, in characters, once known.
    pub max_post_size: Option<usize>,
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

/// A filter over a list that is on or off: its icon and words.
fn filter_toggle(
    id: &'static str,
    label: SharedString,
    icon: LucideIcon,
    on: bool,
    theme: &UiTheme,
) -> crate::ui::toggle::Toggle {
    crate::ui::toggle::Toggle::new(id)
        .variant(crate::ui::toggle::ToggleVariant::Outline)
        .pressed(on)
        .aria_label(label.clone())
        .child(
            row(theme, 1.5)
                .child(
                    lucide(icon)
                        .size(px(14.))
                        .text_color(theme.colors.muted_foreground),
                )
                .child(label),
        )
}

/// "Loading…" in place of a list.
fn loading_note(theme: &UiTheme) -> gpui_kit::AnyElement {
    waiting_note(t!("pane-loading"), theme)
}

fn waiting_note(words: SharedString, theme: &UiTheme) -> gpui_kit::AnyElement {
    div()
        .flex_1()
        .px(theme.space(4.))
        .py(theme.space(3.))
        .muted(theme)
        .child(words)
        .into_any_element()
}

/// The tick on the search date chip in use (#2169).
fn date_tick(theme: &UiTheme) -> impl IntoElement {
    lucide(LucideIcon::Check)
        .size(scaled(theme, metrics::ICON_SMALL))
        .flex_shrink_0()
        .text_color(theme.colors.secondary_foreground)
}

choices! {
    /// The kinds of file the Files lists filter by, as in Mattermost.
    enum FileKind {
        All = "all", t!("pane-file-kind-all");
        Documents = "documents", t!("pane-file-kind-documents");
        Spreadsheets = "spreadsheets", t!("pane-file-kind-spreadsheets");
        Presentations = "presentations", t!("pane-file-kind-presentations");
        Code = "code", t!("pane-file-kind-code");
        Images = "images", t!("pane-file-kind-images");
        Audio = "audio", t!("pane-file-kind-audio");
        Video = "video", t!("pane-file-kind-video");
    }
}

impl FileKind {
    /// Whether a file named `name` is of this kind.
    fn matches(self, name: &str) -> bool {
        let kind = match self {
            Self::All => return true,
            Self::Documents => Kind::Document,
            Self::Spreadsheets => Kind::Spreadsheet,
            Self::Presentations => Kind::Presentation,
            Self::Code => Kind::Code,
            Self::Images => Kind::Image,
            Self::Audio => Kind::Audio,
            Self::Video => Kind::Video,
        };
        kind.holds(name)
    }
}

choices! {
    /// When the mentions Recent mentions shows were posted, as the official
    /// client's mention filters offer.
    enum MentionDate {
        Any = "any", t!("pane-mentions-date-any");
        Today = "today", t!("pane-mentions-date-today");
        LastWeek = "week", t!("pane-mentions-date-week");
    }
}

impl MentionDate {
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

choices! {
    /// Why a post mentions the user, as the official client's mention filters
    /// split them.
    enum MentionType {
        All = "all", t!("pane-mentions-type-all");
        Direct = "direct", t!("pane-mentions-type-direct");
        Group = "group", t!("pane-mentions-type-group");
        Keyword = "keyword", t!("pane-mentions-type-keyword");
    }
}

impl MentionType {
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
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchModel {
    /// The files that matched, from the first page (#207).
    pub files: Vec<FoundFile>,
    pub query: SharedString,
    pub results: Vec<ListedPost>,
    /// True until the server answers. `results` may already hold the
    /// matches this computer has.
    pub searching: bool,
    /// The results are only what this computer has: the server did not
    /// answer, or there is none.
    pub this_computer: bool,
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

/// A weekday's name in the user's language.
pub(crate) fn weekday(day: jiff::civil::Weekday) -> SharedString {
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

/// The suggestions for a date modifier, at most [`SUGGESTIONS`] of today,
/// yesterday and the five days before, by name, each inserting the date as
/// the server reads it (`on:2026-11-05`). What was typed narrows them by
/// name or by date.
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
        let (no_bots, per_thread) = {
            let settings = crate::settings::get(cx);
            (settings.search_no_bots, settings.search_per_thread)
        };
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

/// What a date preset under the search field says (#1710).
fn preset_label(preset: DatePreset) -> SharedString {
    match preset {
        DatePreset::Today => t!("pane-today"),
        DatePreset::Week => t!("pane-search-this-week"),
        DatePreset::Month => t!("pane-search-this-month"),
    }
}

/// The suggestions for `query`'s last word when it starts with `from:` or
/// `in:` (#129), or a date modifier (#207).
fn suggestions(query: &str, hints: &SearchHints) -> Vec<Suggestion> {
    let Some(typed) = search_terms::typed(query) else {
        return Vec::new();
    };
    // `-from:` and `-in:` leave a person or a channel out, and suggest the
    // same names.
    let (mark, options): (_, Vec<_>) = match typed.naming {
        Naming::Day => {
            return hints.today.map_or_else(Vec::new, |today| {
                date_suggestions(typed.term, typed.name, today)
            });
        }
        Naming::Person => {
            let people = hints.people.iter();
            let people = people.map(|(handle, shown, id)| (handle, shown, Some(id)));
            ('@', people.collect())
        }
        Naming::Channel => {
            let channels = hints.channels.iter();
            let channels = channels.map(|(handle, shown)| (handle, shown, None));
            ('~', channels.collect())
        }
    };
    options
        .into_iter()
        .filter(|(handle, shown, _)| typed.suggests(handle, shown).is_some())
        .take(SUGGESTIONS)
        .map(|(handle, shown, user_id)| Suggestion {
            insert: format!("{}{handle}", typed.term).into(),
            label: shown.clone(),
            detail: format!("{mark}{handle}").into(),
            user_id: user_id.cloned(),
        })
        .collect()
}

/// The name typed after `from:` in `query`'s last word, which the server
/// can suggest more people for than Matty has seen.
fn typed_author(query: &str) -> Option<&str> {
    let typed = search_terms::typed(query)?;
    (typed.naming == Naming::Person).then_some(typed.name)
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
    /// The posts of Pinned, Saved and the other plain lists, to change.
    fn listed_mut(&mut self) -> Option<&mut Vec<ListedPost>> {
        match self {
            Self::Pinned { posts, .. }
            | Self::Saved(posts)
            | Self::Mentions(posts)
            | Self::Unreads(posts)
            | Self::EditHistory(posts) => Some(posts),
            _ => None,
        }
    }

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
    /// What the channel and the thread pane both ask.
    Post(PostEvent),
    /// The user types a reply in the thread under this root.
    Typing(SharedString),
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
    /// The user put away a thread's "Waiting on" line (#1624): the
    /// window offers Undo.
    WaitingPutAway(SharedString),
    /// "Mention everyone in this thread": the user ids of who wrote in
    /// it, first post first, for the window to name by username; `partial`
    /// when older replies are not loaded.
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
    Close,
    /// Expand in the header: the pane takes the channel's place, or goes
    /// back beside it.
    ToggleExpand,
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
    /// Asks the server for people on the team whose name starts with this,
    /// for search's `from:`.
    SuggestAuthors(SharedString),
    /// "Copy as checklist" on Saved messages.
    CopyChecklist(Vec<crate::channel::ChecklistItem>),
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
    /// Search the channel for `day`'s messages, as `ChannelEvent`'s of the
    /// same name.
    SearchDay {
        channel: SharedString,
        day: SharedString,
    },
    /// Mark the thread under this root read to its last reply (#1865).
    ReadThread(SharedString),
    /// Save the search results shown as a Markdown file (#1868).
    SaveResults(SavedResults),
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
    /// The user opened the thread under a listed root post.
    OpenThread(SharedString),
    /// The user went back from a thread to the listing it was opened from.
    Back,
    /// The user toggled following the thread under `root`.
    ToggleFollow {
        root: SharedString,
        following: bool,
    },
    /// Jump to `post` in `channel` from a listing.
    Jump {
        channel: SharedString,
        post: SharedString,
    },
    /// The channel info pane asked for the channel's pinned listing.
    OpenPinned(SharedString),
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
    /// The user asked again for the thread under `root`, which did not load.
    RetryThread(SharedString),
    /// "Open in new window" on the thread under `root` (#222).
    PopOut(SharedString),
    /// "Open in new window" on Saved messages, Recent mentions, pinned
    /// messages or search results.
    PopOutListing(PoppedListing),
}

impl From<PostEvent> for RightPaneEvent {
    fn from(event: PostEvent) -> Self {
        Self::Post(event)
    }
}

/// Rows of the thread transcript before the replies: the root, the
/// replies divider, and the row that pages in older replies (#122).
const THREAD_HEAD: usize = 3;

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

/// The channels the user made choices of their own for (#1827), each
/// once.
pub(crate) fn channels_with_own_choices(cx: &App) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    ids.extend(crate::user_notes::aliases(cx).into_keys());
    ids.extend(crate::user_notes::tags(cx).into_keys());
    ids.extend(crate::user_notes::hidden(cx));
    let settings = crate::settings::get(cx);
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
        &settings.header_watch,
        &settings.join_watch,
    ] {
        ids.extend(list.iter().cloned());
    }
    ids.extend(settings.opens_at.iter().map(|(id, _)| id.clone()));
    ids.extend(settings.display_here.iter().map(|(id, _)| id.clone()));
    ids.extend(settings.channel_keywords.iter().map(|(id, _)| id.clone()));
    ids.extend(settings.reply_pins.keys().cloned());
    ids.sort();
    ids.dedup();
    ids.retain(|id| !own_choices(id, cx).is_empty());
    ids
}

/// The choices the user made for `channel_id` alone, as Channel info's
/// "Only for me" lists them and Settings gathers them (#1827).
pub(crate) fn own_choices(channel_id: &str, cx: &App) -> Vec<OwnChoice> {
    let id = channel_id.to_string();
    let note = |name, label, key: String| OwnChoice {
        name,
        label,
        account: true,
        undo: Rc::new(move |cx: &mut App| crate::user_notes::set(&key, "", cx)),
    };
    let mut rows = Vec::new();
    if let Some(alias) = crate::user_notes::alias(&id, cx) {
        rows.push(note(
            "alias",
            t!("pane-mine-alias", name = alias.to_string()),
            crate::user_notes::alias_key(&id),
        ));
    }
    if let Some(tag) = crate::user_notes::tags(cx)
        .get(&id)
        .and_then(|tag| crate::sidebar::ColorTag::from_name(tag))
    {
        rows.push(note(
            "tag",
            t!("pane-mine-tag", color = tag.label().to_string()),
            crate::user_notes::tag_key(&id),
        ));
    }
    if crate::user_notes::hidden(cx).contains(&id) {
        rows.push(note(
            "hidden",
            if crate::user_notes::hidden_until_new(cx).contains(&id) {
                t!("pane-mine-hidden-until-new")
            } else {
                t!("pane-mine-hidden")
            },
            crate::user_notes::hidden_key(&id),
        ));
    }
    let settings = crate::settings::get(cx);
    let has = |list: &[String]| list.iter().any(|kept| kept == &id);
    type Local = (
        &'static str,
        SharedString,
        bool,
        fn(&mut crate::settings::Settings, &str),
    );
    // A setting that lists the channels it is on for.
    macro_rules! listed {
        ($name:literal, $list:ident, $label:expr) => {
            ($name, $label, has(&settings.$list), |s, id| {
                s.$list.retain(|kept| kept != id)
            })
        };
    }
    let minutes = crate::main_window::NOTIFY_SPACING_MINUTES;
    let replies = settings.reply_pins(&id).len();
    let words = settings.channel_words(&id);
    let opens_at = settings.opens_at_newest(&id);
    let display = settings.display_in(&id);
    let locals: [Local; 15] = [
        (
            "opens-at",
            if opens_at == Some(true) {
                t!("pane-mine-opens-newest")
            } else {
                t!("pane-mine-opens-left-off")
            },
            opens_at.is_some(),
            |s, id| s.set_opens_at(id, None),
        ),
        (
            "display",
            if display == Some(crate::settings::MessageDisplay::Compact) {
                t!("pane-mine-display-compact")
            } else {
                t!("pane-mine-display-standard")
            },
            display.is_some(),
            |s, id| s.set_display_in(id, None),
        ),
        (
            "own-keywords",
            t!("pane-mine-own-keywords", words = words.join(", ")),
            !words.is_empty(),
            |s, id| s.set_channel_words(id, ""),
        ),
        listed!("header-watch", header_watch, t!("pane-mine-header-watch")),
        listed!("join-watch", join_watch, t!("pane-mine-join-watch")),
        // Back to the default, which may still ask where guests can read
        // (#1812).
        (
            "guard",
            t!("pane-mine-guard"),
            settings.guards(&id),
            |s, id| {
                s.guarded_channels.retain(|kept| kept != id);
                s.unguarded_channels.retain(|kept| kept != id);
            },
        ),
        listed!("keep-unread", keep_unread, t!("pane-mine-keep-unread")),
        listed!(
            "spaced",
            notify_spaced,
            t!("pane-mine-spaced", minutes = minutes)
        ),
        listed!("keywords", keywords_ignored, t!("pane-mine-keywords")),
        listed!(
            "integrations",
            integrations_hidden,
            t!("pane-mine-integrations")
        ),
        listed!("activity", activity_hidden, t!("pane-mine-activity")),
        listed!("changes", changes_hidden, t!("pane-mine-changes")),
        listed!("previews", previews_collapsed_in, t!("pane-mine-previews")),
        listed!("note", notes_on_composer, t!("pane-mine-note")),
        (
            "replies",
            t!("pane-mine-replies", count = replies),
            replies > 0,
            |s, id| {
                s.reply_pins.remove(id);
            },
        ),
    ];
    for (name, label, on, undo) in locals {
        if on {
            let id = id.clone();
            rows.push(OwnChoice {
                name,
                label,
                account: false,
                undo: Rc::new(move |cx: &mut App| crate::settings::change(cx, |s| undo(s, &id))),
            });
        }
    }
    rows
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

/// The kept list for `count` rows of what `key` names: from its top for
/// another key, else where it was scrolled to.
pub(crate) fn list_for<K: PartialEq>(
    kept: &std::cell::RefCell<(K, gpui_kit::ListState)>,
    key: K,
    count: usize,
) -> gpui_kit::ListState {
    let mut kept = kept.borrow_mut();
    if kept.0 != key {
        kept.0 = key;
        kept.1.reset(count);
    } else {
        fit_list(&kept.1, count);
    }
    kept.1.clone()
}

/// Keeps a list's scroll place when only its length changed, such as a
/// "More results" page or "Load all members" appending rows, or a row
/// removed: the rows past the old end are new, the rest keep their place.
/// A new query or kind of list resets it instead.
pub(crate) fn fit_list(list: &gpui_kit::ListState, count: usize) {
    let old = list.item_count();
    if old == 0 && count > 0 {
        // Rows added at the place an empty list is at would go above it.
        list.reset(count);
    } else if count > old {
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
    }

    /// Rows that load after an empty list was drawn show from their top.
    #[test]
    fn a_list_that_was_empty_starts_at_its_top() {
        let list = ListState::new(0, ListAlignment::Top, px(500.));
        list.scroll_to(ListOffset::default());
        super::fit_list(&list, 1000);
        assert_eq!(
            (list.item_count(), list.logical_scroll_top().item_ix),
            (1000, 0)
        );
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
    surface: Surface,
    content: Option<RightPaneContent>,
    /// Moves channel info's local times on each minute (#1532).
    info_clock: Option<gpui_kit::Task<()>>,
    focus: FocusHandle,
    /// Where the thread was scrolled at the last render, to tell a scroll.
    link_scroll_top: std::cell::Cell<Option<(usize, gpui_kit::Pixels)>>,
    /// An older page of the thread's replies is on its way (#122).
    loading_older: bool,
    /// The current user's username once the server named them, so the
    /// member list leaves their own row alone.
    me_username: SharedString,
    /// The open channel's people, for the presence dots of a listing's
    /// authors (#135) and of a thread's who are not in
    /// [`ThreadModel::people`]; the window keeps it in step with the
    /// channel's.
    profiles: Vec<UserProfile>,
    /// The server's people for the name typed after search's `from:`.
    authors: crate::channel::PeopleAsk,
    /// Who is typing a reply in the thread (#137).
    typing: Vec<SharedString>,
    /// "Reply and send to the channel" (#2029): set for the next reply, and
    /// what it carries to the channel.
    to_channel_next: bool,
    to_channel_send: bool,
    /// This pane's window, to put a thread's draft in the composer once the
    /// pane switches threads.
    window: gpui_kit::AnyWindowHandle,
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
    /// The channel whose member list was just copied (#1562), until the
    /// timer ends.
    members_copied: Option<(SharedString, gpui_kit::Task<()>)>,
    /// The listing a thread was opened from, by its root, for the thread
    /// header's Back button, as in Mattermost.
    back: Option<(SharedString, RightPaneContent)>,
    /// The root of the thread whose files show in place of its
    /// conversation (#1723).
    thread_files: Option<SharedString>,
    /// The saved, pinned or mentions listing has yet to come from sync, or
    /// a thread asked for again.
    loading: bool,
    /// The root of the thread that did not load, while the pane is empty.
    failed_thread: Option<SharedString>,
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
    /// The Unreads list keeps to messages that mention the user (#1859).
    unreads_mentions: bool,
    suggestions: Vec<Suggestion>,
    /// The suggestion the arrow keys point at, which Enter picks.
    suggestion_at: Option<usize>,
    /// The "Leave channel?" confirmation.
    leave: DialogHandle,
    /// "Between…" under the search field (#1872), and the query it adds
    /// its dates to.
    between: Entity<crate::search_between::SearchBetween>,
    between_query: SharedString,
    /// The pinned search being named, and its field (#1884).
    naming: Option<(String, Entity<InputState>, gpui_kit::Subscription)>,
    /// "Reply to a quiet thread?" (#1810), holding `held_send`, and
    /// how many days the thread has been quiet.
    quiet_thread: DialogHandle,
    quiet_days: i64,
    /// "Reset your choices here?" (#1820), and what resetting undoes.
    reset_mine: DialogHandle,
    resetting: Vec<ResetMine>,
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
    /// The posts of the listing last drawn, and where to put them back at
    /// the next draw: the posts from the top one on, and how far the top one
    /// was scrolled.
    listing_ids: std::cell::RefCell<Vec<SharedString>>,
    listing_place: std::cell::RefCell<Option<(Vec<SharedString>, gpui_kit::Pixels)>>,
    files_state: std::cell::RefCell<(FilesKey, gpui_kit::ListState)>,
    info_state: std::cell::RefCell<(InfoKey, gpui_kit::ListState)>,
    /// The command palette's Insert a date.
    date_dialog: Entity<crate::channel::jump_date::JumpDateDialog>,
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

/// Tabs side by side at the top of a listing, each a name and its text.
fn tab_strip(
    id: &str,
    label: SharedString,
    tabs: &[(&'static str, SharedString)],
    shown: &'static str,
    on_pick: impl Fn(&mut RightPaneView, &str, &mut Context<RightPaneView>) + 'static,
    cx: &Context<RightPaneView>,
) -> ToggleGroup {
    let view = cx.entity().downgrade();
    let mut strip = ToggleGroup::new(SharedString::from(id.to_owned()))
        .aria_label(label)
        .segmented(true)
        .value([SharedString::from(shown)]);
    for (name, text) in tabs {
        strip = strip.item(
            ToggleGroupItem::new(id!("{id}.{name}"), *name)
                .aria_label(text.clone())
                .child(text.clone()),
        );
    }
    strip.on_change(move |next, _, cx| {
        if let Some(tab) = next.first() {
            view.update(cx, |pane, cx| on_pick(pane, tab, cx)).ok();
        }
    })
}

impl RightPaneView {
    /// The widest an inline image shows in a post here: docked, the pane's
    /// width less the row's avatar and padding.
    fn inline_image_width(&self, cx: &App) -> f32 {
        let widest = crate::links::INLINE_IMAGE_MAX_WIDTH;
        if self.popped_out || self.expanded {
            return widest;
        }
        let pane = crate::settings::get(cx).right_pane_width;
        (pane - 96.).clamp(160., widest)
    }
}

impl Deref for RightPaneView {
    type Target = Surface;

    fn deref(&self) -> &Surface {
        &self.surface
    }
}

impl DerefMut for RightPaneView {
    fn deref_mut(&mut self) -> &mut Surface {
        &mut self.surface
    }
}

/// The thread's posts: none while the pane shows anything else.
impl PostHost for RightPaneView {
    type Event = RightPaneEvent;
    const PREFIX: &'static str = "thread";
    const VIEW: &'static str = "right-pane";
    const COMPOSER: &'static str = "right-pane";
    const UPLOADS: &'static str = UPLOAD_PREFIX;
    const EDIT_UPLOADS: &'static str = EDIT_UPLOAD_PREFIX;
    const COMMANDS: crate::slash::Place = crate::slash::Place::Thread;

    fn posts(&self) -> impl DoubleEndedIterator<Item = &Post> {
        self.open_thread()
            .into_iter()
            .flat_map(|thread| std::iter::once(&thread.root).chain(&thread.replies))
    }

    fn post_mut(&mut self, id: &str) -> Option<&mut Post> {
        let thread = self.thread_mut()?;
        std::iter::once(&mut thread.root)
            .chain(&mut thread.replies)
            .find(|post| post.id == id)
    }

    /// Bumps `thread_gen` so [`ThreadTranscript`] draws again.
    fn notify_posts(&mut self, cx: &mut Context<Self>) {
        self.thread_gen = self.thread_gen.wrapping_add(1);
        cx.notify();
    }

    fn select_post(&mut self, id: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let row = self.row_of(id);
        if row.is_some() {
            self.selection = row;
            window.focus(&self.list_focus, cx);
            self.notify_posts(cx);
        }
    }

    fn select_newest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.thread_rows();
        if rows == 0 {
            return;
        }
        let newest = if rows > THREAD_HEAD { rows - 1 } else { 0 };
        self.selection = Some(newest);
        window.focus(&self.list_focus, cx);
        self.list
            .update(cx, |list, cx| list.scroll_to_item(newest, cx));
        self.notify_posts(cx);
    }

    fn jump_to_shown(&mut self, id: SharedString, cx: &mut Context<Self>) {
        if let Some(thread) = self.open_thread() {
            let root = thread.root.id.clone();
            self.jump_to(root, id, cx);
        }
    }

    fn place_ids(&self) -> Option<(SharedString, SharedString)> {
        let thread = self.open_thread()?;
        Some((thread.channel_id.clone(), thread.root.id.clone()))
    }

    fn shared_in(&self) -> Option<SharedString> {
        self.open_thread()
            .filter(|thread| !thread.direct)
            .map(|thread| thread.channel_name.clone())
    }

    fn known_people(&self) -> impl Iterator<Item = &UserProfile> {
        self.thread_people()
            .chain(self.people.found())
            .chain(self.profiles.iter())
    }

    fn suggestions(&self, trigger: char, query: &str, cx: &App) -> Vec<ComposerSuggestion> {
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
            &crate::settings::get(cx).mention_lists,
            crate::user_groups::UserGroups::read(cx),
        )
    }

    fn composer_changed(&mut self, text: &str, cx: &mut Context<Self>) {
        self.count_draft(text, cx);
        self.sent.edited(text);
        self.draft_changed(text, cx);
        self.slash.edited(text);
        // A restored draft is not the user typing.
        if !self.draft.is_saved(text) {
            self.schedule_draft_save(cx);
            if let Some(thread) = self.open_thread()
                && self.draft_len > 0
            {
                cx.emit(RightPaneEvent::Typing(thread.root.id.clone()));
            }
        }
        cx.notify();
    }

    /// Sent, or waiting to send. The root takes E on its row, or its menu.
    fn last_own_post(&self) -> Option<SharedString> {
        self.open_thread()?.replies.iter().rev().find_map(|post| {
            (post.mine
                && post.kind == PostKind::Regular
                && (post.status == PostStatus::Sent || waiting_to_send(post, self.away)))
            .then(|| post.id.clone())
        })
    }

    fn take_send_options(&mut self, _: &str, _: &mut Context<Self>) {
        self.remind_send = self.remind_next.take();
        self.to_channel_send = std::mem::take(&mut self.to_channel_next);
    }

    fn guard_question(&self, cx: &App) -> Option<(SharedString, SharedString)> {
        let thread = self.open_thread()?;
        crate::surface::guard_question(
            &thread.channel_id,
            &thread.channel_name,
            thread.guests,
            thread.shared,
            cx,
        )
    }

    /// The quiet thread check (#1810), then the rest.
    fn send_checked(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let quiet = self
            .open_thread()
            .filter(|thread| !thread.replies.is_empty())
            .and_then(|_| {
                let last = self.posts().map(|post| post.created_ms).max();
                quiet_days(last.unwrap_or_default(), crate::channel::now_ms())
            });
        if let Some(days) = quiet
            && crate::settings::get(cx).quiet_thread_check
        {
            self.quiet_days = days;
            self.held_send = Some(text);
            self.quiet_thread.open(window, cx);
            return;
        }
        self.send_unless_repeated(text, window, cx);
    }

    fn max_post_size(&self) -> usize {
        self.open_thread()
            .and_then(|thread| thread.max_post_size)
            .unwrap_or(crate::channel::DEFAULT_MAX_POST_SIZE)
    }

    fn send_past_mistyped(
        &mut self,
        text: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reply_unchecked(text, window, cx);
    }

    fn send_uploaded(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.reply_unchecked(text, window, cx);
    }

    fn schedule_unchecked(&mut self, at: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.schedule_reply(at, window, cx);
    }

    fn discard_post(&mut self, id: SharedString, _: &mut Window, cx: &mut Context<Self>) {
        self.discard(id, cx);
    }

    fn has_replies(&self, post: &Post) -> bool {
        self.open_thread().is_some_and(|thread| {
            thread.root.id == post.id && thread.reply_count.max(thread.replies.len()) > 0
        })
    }

    fn jump_to_post(&mut self, channel: SharedString, post: SharedString, cx: &mut Context<Self>) {
        cx.emit(RightPaneEvent::Jump { channel, post });
    }

    /// Runs a button or menu choice on an attachment (#211), unless
    /// offline.
    fn run_post_action(
        &mut self,
        choice: crate::interactive::ActionChoice,
        cx: &mut Context<Self>,
    ) {
        let key = "run action"; // i18n-ignore: an offline key
        if !self.refused_offline(key, cx) {
            cx.emit(PostEvent::PostAction(choice).into());
        }
    }

    fn collapse_post_previews(
        &mut self,
        post: SharedString,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) {
        // Remembered with the channel's choice for the same post; the pane
        // remeasures on the settings change.
        let channel = match &self.content {
            Some(RightPaneContent::Thread(thread)) => Some(thread.channel_id.clone()),
            Some(content) => match content {
                RightPaneContent::Search(model) => &model.results,
                _ => ListedPost::of(content),
            }
            .iter()
            .find(|item| item.post.id == post)
            .map(|item| item.channel_id.clone()),
            None => None,
        };
        let channel = channel.as_deref();
        if crate::settings::get(cx).previews_collapsed(&post, channel) != collapsed {
            crate::settings::change(cx, |settings| {
                settings.choose_previews(&post, channel, collapsed)
            });
        }
    }

    fn mention(&mut self, username: &str, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(RightPaneEvent::Mention(username.to_string().into()));
    }

    fn row_post(&self, row: usize) -> Option<&Post> {
        let thread = self.open_thread()?;
        match row {
            0 => Some(&thread.root),
            row => thread.replies.get(row.checked_sub(THREAD_HEAD)?),
        }
    }

    fn reply_place(&self) -> crate::saved_replies::Place {
        let Some(thread) = self.open_thread() else {
            return Default::default();
        };
        crate::saved_replies::Place {
            channel: thread.channel_id.to_string(),
            channel_name: thread.channel_name.to_string(),
            person: (!thread.root.mine).then(|| thread.root.author.to_string()),
        }
    }

    fn schedule_button(&self, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        let ready = self.draft_len > 0
            && self.draft_len <= self.max_post_size()
            && self.tray.gate(true) == SendGate::Now;
        self.schedule_menu(ready, false, None, cx)
    }

    /// "Send to the channel too" (#1603).
    fn more_sends(&self, cx: &mut Context<Self>) -> Vec<MenuItem> {
        if !self.may_quote() {
            return Vec::new();
        }
        let send = cx.listener(|this, _, window, cx| {
            this.to_channel_next = true;
            let text = this.composer.read(cx).value(cx);
            this.send(text, window, cx)
        });
        vec![
            MenuItem::separator(),
            MenuItem::new("right-pane.send.to-channel", t!("pane-reply-to-channel")).on_click(send),
        ]
    }

    fn menu_place(&self, _: &Post, cx: &App) -> Place {
        let place = Place {
            away: self.away,
            react: self.may_react(),
            own_window: self.popped_out,
            ..Place::default()
        };
        let Some(thread) = self.open_thread() else {
            return Place {
                at: At::Listing,
                version_of: match &self.content {
                    Some(RightPaneContent::EditHistory(versions)) => {
                        versions.first().map(|current| current.post.id.clone())
                    }
                    _ => None,
                },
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

    fn act_here(&mut self, post: &Post, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        let id = post.id.clone();
        cx.emit(match act {
            Act::Reply if self.has_thread() => {
                self.selection = None;
                return self.focus_reply(cx);
            }
            Act::Reply => return self.open_listed_thread(post.thread_root(), cx),
            Act::ReplyWith(text) => {
                self.reply_with(post.thread_root(), text.to_string(), cx);
                return self.focus_reply(cx);
            }
            Act::Save => RightPaneEvent::SetSaved {
                post: id,
                saved: !post.saved,
            },
            Act::Pin => RightPaneEvent::SetPinned {
                post: id,
                pinned: !post.pinned,
            },
            Act::Follow => return self.toggle_follow(cx),
            Act::ThreadWindow => RightPaneEvent::PopOut(post.thread_root()),
            Act::SearchDay(day) => RightPaneEvent::SearchDay {
                channel: self.menu_place(post, cx).channel,
                day,
            },
            Act::Search(query) => RightPaneEvent::Search(query.into()),
            Act::ReadToHere => return self.read_up_to(&id, cx),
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
            // The channel's, or done alike in both.
            _ => return,
        })
    }

    fn posts_from(&self, id: &str) -> Vec<SharedString> {
        let only = self.thread_person().map(|(person, _)| person);
        self.posts()
            .skip_while(|post| post.id != id)
            .filter(|post| post.kind == PostKind::Regular)
            .filter(|post| post.id == id || only.is_none_or(|only| *only == post.author_id))
            .map(|post| post.id.clone())
            .collect()
    }

    fn picking_actions(&self, cx: &mut Context<Self>) -> Vec<Button> {
        let mut actions = vec![
            self.picked_action("save", t!("chan-save"), Self::save_picked, cx),
            self.picked_action(
                "copy-links",
                t!("chan-copy-links"),
                Self::copy_picked_links,
                cx,
            ),
        ];
        if cfg!(not(target_family = "wasm")) {
            let label = t!("chan-save-picked-file");
            actions.push(self.picked_action("save-file", label, Self::save_picked_file, cx));
        }
        actions.extend([
            self.picked_action("copy", t!("chan-copy-text"), Self::copy_picked_text, cx),
            self.picked_action(
                "copy-markdown",
                t!("chan-copy-markdown"),
                Self::copy_picked_markdown,
                cx,
            ),
        ]);
        actions
    }

    fn show_find_match(&mut self, cx: &mut Context<Self>) {
        let post = self.find.as_ref().and_then(|find| find.shown().cloned());
        match post.as_ref().and_then(|post| self.row_of(post)) {
            Some(row) => {
                self.list
                    .update(cx, |list, cx| list.scroll_to_item(row, cx));
                // Tinted for as long as it is the match shown.
                self.permalink = post;
                self._permalink_task = None;
            }
            None => self.permalink = None,
        }
        self.notify_posts(cx);
    }

    /// Closes the find bar and goes back to the reply box.
    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.take().is_some() {
            self.permalink = None;
            self.composer
                .update(cx, |composer, cx| composer.focus(window, cx));
            self.notify_posts(cx);
        }
    }

    fn takes_files(&self) -> bool {
        self.has_thread()
    }

    fn may_react(&self) -> bool {
        self.open_thread().is_none_or(|thread| !thread.no_reactions)
    }

    fn card_channel(&self) -> Option<SharedString> {
        match self.content.as_ref()? {
            RightPaneContent::ChannelInfo(channel) => Some(channel.id.clone()),
            _ => self.open_thread().map(|thread| thread.channel_id.clone()),
        }
    }
}

impl RightPaneView {
    /// Whether a post can be quoted into the reply box: a thread whose
    /// reply box is open.
    fn may_quote(&self) -> bool {
        matches!(&self.content, Some(RightPaneContent::Thread(thread)) if thread.closed.is_none())
    }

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

    pub fn new(me: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let between = cx.new(crate::search_between::SearchBetween::new);
        cx.subscribe(
            &between,
            |this: &mut Self, _, event: &crate::search_between::SearchBetweenEvent, cx| {
                let day = |day: crate::ui::calendar::CalendarDate| day.to_string().parse().ok();
                let terms = day(event.from)
                    .zip(day(event.to))
                    .and_then(|(from, to)| search_terms::between(from, to));
                if let Some(terms) = terms {
                    let query = with_date(&this.between_query, &terms);
                    cx.emit(RightPaneEvent::Search(query.into()));
                }
            },
        )
        .detach();
        // A channel's note shows in its info (#1526).
        cx.observe_global::<crate::user_notes::UserNotes>(|_, cx| cx.notify())
            .detach();
        cx.observe_global::<crate::saved_done::SavedDone>(|_, cx| cx.notify())
            .detach();
        cx.observe_global::<crate::thread_snooze::ThreadSnooze>(|_, cx| cx.notify())
            .detach();
        let list = cx.new(|cx| thread_list(0, cx));
        let schedule_dialog = cx.new(|cx| crate::scheduled::ScheduleDialog::new(window, cx));
        let mut surface = Surface::new(me.into(), list, 6, schedule_dialog, window, cx);
        surface.composer.update(cx, |composer, cx| {
            composer.set_placeholder(t!("pane-reply-placeholder"), window, cx)
        });
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("pane-search-placeholder")));
        let member_filter =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("pane-search-members")));
        let list_filter =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("pane-filter-placeholder")));
        let file_kind = picker(
            FileKind::ALL.map(|pick| (pick.id(), pick.label())),
            window,
            cx,
        );
        let mention_date = picker(
            MentionDate::ALL.map(|pick| (pick.id(), pick.label())),
            window,
            cx,
        );
        let mention_type = picker(
            MentionType::ALL.map(|pick| (pick.id(), pick.label())),
            window,
            cx,
        );
        for picker in [&file_kind, &mention_date, &mention_type] {
            let redraw = |_: &mut Self,
                          _,
                          _: &crate::ui::select::SelectEvent,
                          cx: &mut Context<Self>| { cx.notify() };
            surface._subscriptions.push(cx.subscribe(picker, redraw));
        }
        surface._subscriptions.extend([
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
        ]);
        Self {
            surface,
            info_clock: None,
            expanded: false,
            content: None,
            focus: cx.focus_handle(),
            link_scroll_top: Default::default(),
            loading_older: false,
            me_username: SharedString::default(),
            profiles: Vec::new(),
            authors: crate::channel::PeopleAsk::default(),
            typing: Vec::new(),
            to_channel_next: false,
            to_channel_send: false,
            window: window.window_handle(),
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
            failed_thread: None,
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
            unreads_mentions: false,
            suggestions: Vec::new(),
            suggestion_at: None,
            leave: DialogHandle::new(false),
            between,
            between_query: SharedString::default(),
            naming: None,
            quiet_thread: DialogHandle::new(false),
            quiet_days: 0,
            reset_mine: DialogHandle::new(false),
            resetting: Vec::new(),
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
            listing_ids: Default::default(),
            listing_place: Default::default(),
            files_state: std::cell::RefCell::new((
                (false, None, None),
                gpui_kit::ListState::new(0, gpui_kit::ListAlignment::Top, px(500.)),
            )),
            info_state: std::cell::RefCell::new((
                (SharedString::default(), None, false),
                gpui_kit::ListState::new(0, gpui_kit::ListAlignment::Top, px(600.)),
            )),
            date_dialog: cx.new(crate::channel::jump_date::JumpDateDialog::new),
            pending_jump: None,
        }
    }

    fn mutate_info(&mut self, change: impl FnOnce(&mut ChannelModel), cx: &mut Context<Self>) {
        if let Some(RightPaneContent::ChannelInfo(channel)) = self.content.as_mut() {
            change(channel);
            self.profiles_gen = self.profiles_gen.wrapping_add(1);
            cx.notify();
        }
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
        let images = file_images(files, &caption, &mut items);
        self.show_images(items, images, index, window, cx);
    }

    /// "Message scheduled for …" above the reply composer.
    fn scheduled_hint(&self, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        let thread = self.open_thread()?;
        let view = cx.entity().downgrade();
        crate::scheduled::composer_hint(
            "right-pane.scheduled.all",
            &thread.channel_id,
            &thread.root.id,
            move |_, cx| {
                view.update(cx, |_, cx| cx.emit(PostEvent::OpenScheduled.into()))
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
            Some(next) => cx.emit(PostEvent::MarkUnread(next).into()),
            None => cx.emit(RightPaneEvent::ReadThread(thread.root.id.clone())),
        }
    }

    /// The thread shown, if the pane shows one.
    fn open_thread(&self) -> Option<&ThreadModel> {
        match self.content.as_ref()? {
            RightPaneContent::Thread(thread) => Some(thread),
            _ => None,
        }
    }

    fn thread_mut(&mut self) -> Option<&mut ThreadModel> {
        match self.content.as_mut()? {
            RightPaneContent::Thread(thread) => Some(std::rc::Rc::make_mut(thread)),
            _ => None,
        }
    }

    /// Sends a reply past every check.
    fn reply_unchecked(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let body: SharedString = text.trim().to_string().into();
        // Too long to send: the count under the reply box says so.
        if self.thread_mut().is_none() || body.chars().count() > self.max_post_size() {
            return;
        }
        let Some(files) = self.take_files(!body.is_empty(), cx) else {
            return;
        };
        let file_ids: Vec<SharedString> = files.iter().map(|file| file.id.clone()).collect();
        self.pending_seq += 1;
        let (me, seq) = (self.me.clone(), self.pending_seq);
        let Some(thread) = self.thread_mut() else {
            return;
        };
        let root = thread.root.id.clone();
        let channel_name = thread.channel_name.clone();
        let mut own = crate::channel::own_id(&thread.replies);
        if own.is_empty() && thread.root.mine {
            own = thread.root.author_id.clone();
        }
        let now = crate::channel::now_ms();
        let (time, day, date, continues) = crate::channel::outgoing_stamp(&thread.replies, now);
        let reply = Post {
            created_ms: now,
            id: format!("{root}-pending-{seq}").into(),
            author: me.clone(),
            author_id: own,
            kind: crate::channel::PostKind::Regular,
            time,
            day,
            date,
            body: body.clone(),
            continues,
            mine: true,
            status: PostStatus::outgoing(),
            root_id: root.clone(),
            files,
            ..Default::default()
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
        self.notify_posts(cx);
        if !answered.is_empty() {
            crate::saved_done::set_mentions(&answered, true, cx);
        }
        let unfurl = self.clear_sent(&body, window, cx);
        crate::settings::note_mentions(&body, cx);
        cx.emit(RightPaneEvent::Reply {
            root,
            text: body,
            files: file_ids,
            unfurl,
            remind: self.remind_send.take(),
            to_channel: std::mem::take(&mut self.to_channel_send).then_some(channel_name),
        });
    }

    /// Undo send (#1489): a taken-back reply goes back into the reply box
    /// when its thread is still open. `false` when it is not.
    pub fn put_back_reply(
        &mut self,
        root: &str,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let open = self
            .open_thread()
            .is_some_and(|thread| thread.root.id == root);
        if open {
            self.put_back(text, window, cx);
        }
        open
    }

    /// Whether a thread is open, so files can go into its reply.
    pub fn has_thread(&self) -> bool {
        self.open_thread().is_some()
    }

    /// Removes a reply that never reached the server and tells sync.
    fn discard(&mut self, id: SharedString, cx: &mut Context<Self>) {
        let Some(thread) = self.thread_mut() else {
            return;
        };
        // The root goes, and its thread with it, once the server says so.
        if thread.root.id == id {
            cx.emit(PostEvent::Delete(id).into());
            return;
        }
        let reply = thread.replies.iter().find(|post| post.id == id);
        let status = reply.map(|post| post.status);
        let mine = reply.is_some_and(|post| post.mine);
        // Held for Undo (#1542): it stays, dimmed, until sync lets it go.
        if status == Some(PostStatus::Sent) && crate::held_deletes::waits(mine, cx) {
            cx.emit(PostEvent::Delete(id).into());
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
        cx.emit(RightPaneEvent::Post(match status {
            Some(PostStatus::Sent) => PostEvent::Delete(id),
            Some(PostStatus::Ephemeral) => PostEvent::DismissEphemeral(id),
            _ => PostEvent::Discard(id),
        }));
    }

    pub(crate) fn is_offline(&self) -> bool {
        self.offline
    }

    pub(crate) fn is_away(&self) -> bool {
        self.away
    }

    /// The banner went to or from "You're offline" (#163).
    pub fn set_offline(&mut self, offline: bool, cx: &mut Context<Self>) {
        if self.offline != offline {
            self.offline = offline;
            // The older-replies row changes, and asks for its page once back.
            self.list.update(cx, |list, cx| list.remeasure(cx));
            self.notify_posts(cx);
        }
    }

    /// A post's author among the thread's people, then the channel's:
    /// their presence dot and time zone, for their clock in the time's
    /// tooltip (#1786). A thread opened from the Threads view has no
    /// channel's people behind it (#2225).
    fn author_of(&self, author_id: &str) -> Author {
        self.thread_people()
            .chain(self.profiles.iter())
            .find(|profile| profile.user_id == author_id)
            .map(|profile| {
                (
                    style::shown_presence(profile.presence, profile.tag),
                    profile.time_zone.clone(),
                )
            })
    }

    /// [`Self::author_of`] from a row drawn outside the pane's own render;
    /// inside it the pane is being updated and cannot be read.
    fn author_in(view: &gpui_kit::WeakEntity<Self>, author_id: &str, cx: &App) -> Author {
        view.upgrade()
            .and_then(|pane| pane.read(cx).author_of(author_id))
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

    fn discard_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let thread = self.open_thread();
        let post = self.deleting.as_ref().and_then(|id| self.shown_post(id));
        let place = thread
            .map(|thread| thread.place())
            .unwrap_or_else(|| t!("pane-discard-place"));
        // The thread goes with its root.
        let replies = thread
            .filter(|thread| self.deleting.as_ref() == Some(&thread.root.id))
            .map_or(0, |thread| thread.reply_count.max(thread.replies.len()));
        let unsent = post.is_none_or(|post| post.status != PostStatus::Sent);
        delete_confirm("thread.discard", post, unsent, &place, replies, cx).ask(
            &self.delete,
            window,
            cx,
            |this, _, cx| {
                if let Some(id) = this.deleting.take() {
                    this.discard(id, cx);
                }
            },
        )
    }

    fn toggle_follow(&mut self, cx: &mut Context<Self>) {
        let Some(following) = self.open_thread().map(|thread| thread.following) else {
            return;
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
        if following && let Some(RightPaneContent::Thread(thread)) = self.content.as_ref() {
            let root = thread.root.id.to_string();
            crate::settings::change(cx, |settings| settings.mute_thread(&root, false));
        }
        let Some(thread) = self.thread_mut() else {
            return;
        };
        thread.following = !thread.following;
        let event = RightPaneEvent::ToggleFollow {
            root: thread.root.id.clone(),
            following: thread.following,
        };
        self.notify_posts(cx);
        cx.emit(event);
    }

    pub fn content(&self) -> Option<&RightPaneContent> {
        self.content.as_ref()
    }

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
            row(&theme, 1.)
                .px(theme.space(4.))
                .pb(theme.space(1.))
                .child(
                    div()
                        .muted(&theme)
                        .child(t!("pane-saved-only", channel = shown.clone())),
                )
                .child(
                    ghost_icon(
                        "right-pane.saved-in.clear",
                        t!("pane-saved-only-clear", channel = shown),
                    )
                    .child(muted_icon(LucideIcon::X, metrics::ICON_SMALL, &theme))
                    .on_click(cx.listener(|this, _, _, cx| this.set_saved_in(None, cx))),
                ),
        )
    }

    /// Puts the caret in the thread's reply box, now or as soon as the
    /// thread is on screen. Whoever opens a thread to reply (a click on its
    /// replies, Reply, Shift+Up) types next, and the keys went to the
    /// channel's composer or nowhere.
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

    /// The thread under `root` did not load and there is nothing of it to
    /// show: says so, with Retry.
    pub fn thread_failed(&mut self, root: SharedString, cx: &mut Context<Self>) {
        if self.content.is_none() {
            self.loading = false;
            self.failed_thread = Some(root);
            self.notify_posts(cx);
        }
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
        crate::settings::change(cx, |settings| {
            settings.search_no_bots = with.no_bots;
            settings.search_per_thread = with.per_thread;
        });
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
    /// results. Sync calls this again when results arrive: this computer's
    /// first, then the server's in their place.
    pub fn set_search(&mut self, model: SearchModel, window: &mut Window, cx: &mut Context<Self>) {
        let starts = model.searching && model.results.is_empty();
        let focus = model.query.is_empty() || starts;
        let same = matches!(
            &self.content,
            Some(RightPaneContent::Search(shown)) if shown.query == model.query
        );
        *self.listing_place.borrow_mut() = None;
        if same && !starts {
            self.keep_listing_place();
        }
        // A new search starts on its messages, or on its files when only
        // files matched.
        if starts {
            // From the top, even where it finds what the last one did.
            self.listing_state.borrow_mut().0 = ("", None);
            self.listing_ids.borrow_mut().clear();
            self.search_files_tab = false;
            self.search_channel = None;
            self.search_with = SearchWith::remembered(cx);
            self.filters_open = false;
        } else if model.results.is_empty() && !model.files.is_empty() {
            self.search_files_tab = true;
        }
        // Results leave alone what the user has typed since.
        if starts || !same {
            self.search.update(cx, |input, cx| {
                if input.value() != model.query {
                    input.set_value(model.query.clone(), window, cx);
                }
            });
        }
        self.set_content(Some(RightPaneContent::Search(model)), cx);
        if focus {
            self.search.focus_soon(window, cx);
        }
    }

    /// Results for the search the pane shows, or for the one Back returns to
    /// from a thread opened from it.
    pub fn answer_search(
        &mut self,
        model: SearchModel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match (&self.content, &mut self.back) {
            (Some(RightPaneContent::Search(shown)), _) => {
                if shown.query == model.query {
                    self.set_search(model, window, cx);
                }
            }
            (_, Some((_, RightPaneContent::Search(kept)))) if kept.query == model.query => {
                *kept = model;
                self.keep_listing_place();
            }
            _ => {}
        }
    }

    /// Results that take the place of others leave the post at the top of
    /// the pane where it is, unless that is the first one.
    fn keep_listing_place(&self) {
        let top = self.listing_state.borrow().1.logical_scroll_top();
        if top.item_ix == 0 && top.offset_in_item <= px(0.) {
            return;
        }
        let ids = self.listing_ids.borrow();
        let from_top = ids.get(top.item_ix..).unwrap_or_default();
        *self.listing_place.borrow_mut() = Some((from_top.to_vec(), top.offset_in_item));
    }

    /// Types `text` into the search field, caret at its end, and focuses
    /// it without searching.
    pub fn type_search(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |input, cx| input.set_value(text, window, cx));
        self.search.focus_soon(window, cx);
    }

    fn submit_search(&mut self, cx: &mut Context<Self>) {
        let query: SharedString = self.search.typed(cx).into();
        if query.is_empty() {
            return;
        }
        if let Some(RightPaneContent::Search(model)) = self.content.as_mut() {
            model.query = query.clone();
            model.searching = true;
            model.results.clear();
            cx.notify();
        }
        cx.emit(RightPaneEvent::Search(query));
    }

    /// Puts channel `id`'s members list in manage mode.
    pub fn manage_members(&mut self, id: SharedString, cx: &mut Context<Self>) {
        self.managing_members = Some(id);
        cx.notify();
    }

    /// The team changed: a list opened next starts unfiltered, even with a
    /// channel of the same name.
    pub fn forget_filters(&mut self) {
        self.list_filter_for = None;
        self.file_author = None;
    }

    /// Replaces what the pane shows and resets the transcript to its end.
    pub fn set_content(&mut self, content: Option<RightPaneContent>, cx: &mut Context<Self>) {
        self.loading = false;
        self.failed_thread = None;
        // The link the pointer was on may go with what the pane showed.
        crate::link_status::clear(&self.link_status, cx);
        // Back stays while the thread opened from a listing loads and
        // shows, and goes with anything else.
        let thread = match &content {
            Some(RightPaneContent::Thread(thread)) => Some(thread.clone()),
            _ => None,
        };
        // Whether something kept for the thread under `root` waits for
        // another one than comes now.
        let for_another = |root: Option<&SharedString>| {
            let come = thread.as_ref().map(|thread| &thread.root.id);
            come.is_some() && root.is_some() && come != root
        };
        let keep_back = match (&content, &thread) {
            (None, _) => true,
            (_, Some(thread)) => self
                .back
                .as_ref()
                .is_some_and(|(root, _)| *root == thread.root.id),
            _ => false,
        };
        if !keep_back {
            self.back = None;
        }
        if !matches!(content, Some(RightPaneContent::EditHistory(_))) {
            self.history_changes.clear();
        }
        // A thread opened from a listing, and Back to it, keep the
        // listing's tab (#2169).
        let to_thread = keep_back && thread.is_some();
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
                        if this.update(cx, |this, cx| this.notify_posts(cx)).is_err() {
                            break;
                        }
                    }
                }));
            }
        } else {
            self.info_clock = None;
        }
        let rows = thread
            .as_ref()
            .map_or(0, |thread| thread.replies.len() + THREAD_HEAD);
        let same_thread = match (&self.content, &thread) {
            (Some(RightPaneContent::Thread(shown)), Some(next)) => shown.root.id == next.root.id,
            _ => false,
        };
        let place = self.reading_place(cx).filter(|_| same_thread);
        self.list = cx.new(|cx| thread_list(rows, cx));
        if !same_thread {
            self.find = None;
            self.picking = None;
            self.link = Default::default();
            self._link_task = None;
            self.keep_edit(cx);
            self.editing = None;
            self.permalink = None;
            self._permalink_task = None;
        }
        // A saved reply waits for its thread, not past another one.
        if for_another(self.reply_with.as_ref().map(|(root, _)| root)) {
            self.reply_with = None;
        }
        // A jump waits through an empty pane, not past another thread.
        if for_another(self.pending_jump.as_ref().map(|(root, _)| root)) {
            self.pending_jump = None;
        }
        // A listing took the pane before the thread came.
        if content.is_some() && thread.is_none() {
            self.focus_reply = false;
        }
        // The filter belongs to one listing: a thread opened from it and
        // Back keep it, another listing empties it.
        let listing_key: Option<SharedString> = match &content {
            Some(RightPaneContent::Saved(_)) => Some("saved".into()),
            Some(RightPaneContent::Mentions(_)) => Some("mentions".into()),
            Some(RightPaneContent::Unreads(_)) => Some("unreads".into()),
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
        self.notify_posts(cx);
    }

    /// The draft the reply box holds: the shown thread's.
    pub(crate) fn draft_key(&self) -> Option<crate::composer_draft::DraftKey> {
        let thread = self.open_thread()?;
        Some(crate::composer_draft::DraftKey::thread(
            thread.channel_id.clone(),
            thread.root.id.clone(),
        ))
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

    /// Sync's latest of the open thread. The same thread keeps its scroll
    /// and its composer; new replies join the end of the list, and an
    /// older page goes in above the first reply without moving what the
    /// reader sees (#122).
    pub fn set_thread(&mut self, thread: ThreadModel, cx: &mut Context<Self>) {
        let Some(RightPaneContent::Thread(shown)) = &self.content else {
            self.set_content(Some(RightPaneContent::Thread(Rc::new(thread))), cx);
            return;
        };
        if shown.root.id != thread.root.id {
            self.set_content(Some(RightPaneContent::Thread(Rc::new(thread))), cx);
            return;
        }
        // Unless a page came back empty, there is nothing to draw again.
        if **shown == thread && !self.loading_older {
            return;
        }
        // Replies before the one that was first came from an older page.
        let older = match shown.replies.first() {
            Some(first) => thread.replies.iter().position(|reply| reply.id == first.id),
            None => Some(0),
        };
        let Some(older) = older.filter(|older| shown.replies.len() + older <= thread.replies.len())
        else {
            self.set_content(Some(RightPaneContent::Thread(Rc::new(thread))), cx);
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
        self.content = Some(RightPaneContent::Thread(Rc::new(thread)));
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
        self.notify_posts(cx);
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
                cx.emit(PostEvent::Notice(t!("notice-no-own-reply")).into());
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
                self.notify_posts(cx);
            }
            None => cx.emit(PostEvent::Notice(t!("notice-no-new-replies")).into()),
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
        let Some(item_ix) = self.row_of(&post) else {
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
        let settings = crate::settings::get(cx);
        let at_end = settings
            .opens_at_newest(&thread.channel_id)
            .unwrap_or(settings.open_at_newest);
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
        self.tint(post, cx);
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
        let Some(row) = self.row_of(&post) else {
            // Further up than what is loaded: page by page until it comes.
            return self.request_older(cx);
        };
        self.pending_jump = None;
        self.flash_row(row, cx);
    }

    /// Makes the pane a pop-out window's content (#222).
    pub fn set_popped_out(&mut self, popped_out: bool, cx: &mut Context<Self>) {
        self.popped_out = popped_out;
        cx.notify();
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
                this.notify_posts(cx);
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
        let row = style::more_row(&theme)
            .px(theme.space(4.))
            .debug_selector(|| "right-pane.older".into());
        if self.offline && !self.loading_older {
            // Not a spinner that never ends: what is cached shows, and the
            // rest when the connection is back (#163).
            row.child(muted_icon(LucideIcon::WifiOff, 14., &theme))
                .child(t!("pane-older-offline"))
                .into_any_element()
        } else if thread.failed_older {
            row.child(t!("pane-older-failed"))
                .child(
                    div()
                        .debug_selector(|| "right-pane.older.retry".into())
                        .child(
                            ghost_sm("right-pane.older.retry", t!("pane-older-retry")).on_click(
                                cx.listener(|this, _, _, cx| {
                                    if let Some(thread) = this.thread_mut() {
                                        thread.failed_older = false;
                                    }
                                    this.request_older(cx);
                                }),
                            ),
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
        self.open_thread()
            .map_or(0, |thread| thread.replies.len() + THREAD_HEAD)
    }

    fn row_of(&self, id: &str) -> Option<usize> {
        let at = self.posts().position(|post| post.id == id)?;
        Some(if at == 0 { 0 } else { at - 1 + THREAD_HEAD })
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
            cx.emit(PostEvent::Notice(t!("chan-links-none")).into());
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

    /// The signed-in user's username, from the server.
    pub fn set_me_username(&mut self, username: SharedString, cx: &mut Context<Self>) {
        self.me_username = username;
        self.notify_posts(cx);
    }

    /// The open thread's text, and how many of its replies are not loaded.
    fn thread_text(&self, markdown: bool, cx: &App) -> Option<(String, usize)> {
        let thread = self.open_thread()?;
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
        Some((text, unloaded))
    }

    /// Puts the whole thread on the clipboard (#1517).
    fn copy_thread(&self, markdown: bool, cx: &mut Context<Self>) {
        if let Some((text, _)) = self.thread_text(markdown, cx) {
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
        }
    }

    /// Saves the whole thread as a Markdown file (#1780).
    #[cfg(not(target_family = "wasm"))]
    fn save_thread(&self, cx: &mut Context<Self>) {
        let Some((text, unloaded)) = self.thread_text(true, cx) else {
            return;
        };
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
            this.update(cx, |_, cx| cx.emit(PostEvent::Notice(notice).into()))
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

    fn header(
        &self,
        title: SharedString,
        subtitle: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let muted = theme.colors.muted_foreground;
        let place_jump = match &self.content {
            Some(RightPaneContent::Thread(thread)) if !self.popped_out => {
                Some(RightPaneEvent::Jump {
                    channel: thread.channel_id.clone(),
                    post: thread.root.id.clone(),
                })
            }
            _ => None,
        };
        // A thread or a listing can move to its own window, unless it is
        // in one (#222).
        let pop_out = match &self.content {
            _ if self.popped_out || !crate::popout::available() => None,
            Some(RightPaneContent::Thread(thread)) => Some((
                "right-pane.pop-out",
                actions::tooltip_text(&t!("pane-open-in-window"), "Open in new window"),
                RightPaneEvent::PopOut(thread.root.id.clone()),
            )),
            Some(content) => content.popped_listing().map(|listing| {
                let open = RightPaneEvent::PopOutListing(listing);
                (
                    "right-pane.pop-out-listing",
                    t!("pane-open-in-window"),
                    open,
                )
            }),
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
            ghost_icon(id, label).child(style::glyph(glyph, metrics::ICON, muted, &theme))
        };
        style::row(&theme, 2.)
            .flex_shrink_0()
            .h(scaled(&theme, metrics::HEADER_HEIGHT))
            .pl(theme.space(4.))
            .pr(theme.space(2.))
            .justify_between()
            .border_b(style::hairline())
            .border_color(theme.colors.border)
            .child(
                style::row(&theme, 2.)
                    .min_w_0()
                    .when(has_back, |row| {
                        row.child(style::tipped(
                            back_label.clone(),
                            action("right-pane.back", back_label.clone(), LucideIcon::ArrowLeft)
                                .ml(-theme.space(2.))
                                .on_click(cx.listener(|this, _, _, cx| this.go_back(cx))),
                        ))
                    })
                    .child(one_line(title).text(style::TITLE, theme.colors.foreground, &theme))
                    .children(subtitle.map(|text| {
                        div()
                            .id("right-pane.place")
                            .min_w_0()
                            // The place gives up its room before the title.
                            .flex_shrink(style::YIELD_FIRST)
                            .truncate()
                            .text(style::META, muted, &theme)
                            .child(text)
                            // A thread's channel goes to the thread in it,
                            // as Mattermost's thread header does.
                            .when_some(place_jump, |place, jump| {
                                // A link in the header: a press that wobbles
                                // stays its click, not the start of a window
                                // drag.
                                crate::ui::theme::primitives::press::claim(place)
                                    .cursor_pointer()
                                    .hover(|style| style.underline())
                                    .on_click(sends(jump, cx))
                            })
                    })),
            )
            .child(
                crate::chrome::exclude_from_drag(div())
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .gap(theme.space(0.5))
                    .when_some(pop_out, |row, (id, tip, open)| {
                        let (label, icon) = (
                            t!("pane-open-in-window"),
                            LucideIcon::SquareArrowUpRightExit,
                        );
                        row.child(style::tipped(
                            tip,
                            action(id, label, icon).on_click(sends(open, cx)),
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
                                actions::tooltip_text(
                                    &label,
                                    "Expand right pane", // i18n-ignore: a keymap row
                                ),
                                action("right-pane.expand", label, glyph)
                                    .on_click(sends(RightPaneEvent::ToggleExpand, cx)),
                            ))
                        },
                    )
                    .child(style::tipped(
                        actions::tooltip_text(&t!("pane-close"), "Close right pane"),
                        action("right-pane.close", t!("pane-close"), LucideIcon::X)
                            .on_click(sends(RightPaneEvent::Close, cx)),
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
        self.open_thread()
            .into_iter()
            .flat_map(|thread| &thread.people)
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
        self.learn_handles(&people);
        if self.people.answer(&term, people) {
            let suggestions = self.suggestions('@', &term, cx);
            self.composer
                .update(cx, |composer, cx| composer.set_suggestions(suggestions, cx));
        }
    }

    /// Shows `profile` in place of the same person's, once their custom
    /// attributes loaded.
    pub fn refresh_profile(&mut self, profile: UserProfile, cx: &mut Context<Self>) {
        if let Some(RightPaneContent::Profile(shown)) = &mut self.content
            && shown.user_id == profile.user_id
            && *shown != profile
        {
            *shown = profile;
            self.notify_posts(cx);
        }
    }

    pub fn set_profiles(&mut self, profiles: Vec<UserProfile>, cx: &mut Context<Self>) {
        if self.profiles != profiles {
            self.profiles = profiles.clone();
            // An empty pane shows nobody, so the window isn't drawn for it.
            if self.content.is_some() {
                self.notify_posts(cx);
            }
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
    /// a known person (#135) and the user didn't turn it off, and in the
    /// author's profile card when their profile is: resting on it opens
    /// the card, a click pins it, as in the channel.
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
            Avatar::new(id!("thread.{id}.avatar"))
                .size(AvatarSize::Default)
                .initials(initial),
            &post.author_id,
            cx,
        );
        let presence = style::transcript_presence(presence, cx);
        let avatar = style::with_presence(
            avatar.aria_label(post.author.clone()),
            32.,
            presence,
            UiTheme::read(cx).colors.background,
            cx,
        )
        .into_any_element();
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
        let status = post_row::author_status(post, cx);
        if tag.is_none() && status.is_none() && post.ai_generated.is_none() {
            return Some(popover);
        }
        Some(
            row(UiTheme::read(cx), 1.5)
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
        (post, channel): (&Post, &SharedString),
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
        let collapsed = crate::settings::get(cx).previews_collapsed(&id, Some(channel));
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
                density: crate::channel::message_density(cx),
            },
            cx,
        )
        // The hover toolbar is built only for the hovered or selected row
        // (#674). A phone uses a long press instead.
        // No toolbar while picking messages: a click picks (#1617).
        .when(in_thread && !picking && !gpui_kit::is_mobile(), |row| {
            let (view, post) = (view.clone(), post.clone());
            row.actions_with(move |_, cx| post_row::hover_actions(&view, &post, cx))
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
                            cx.emit(PostEvent::MarkUnread(unread.clone()).into())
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
            style::row(&theme, 1.5)
                .id("right-pane.waiting-on")
                .px(theme.space(4.))
                .pt(theme.space(2.))
                .muted(&theme)
                .child(muted_icon(LucideIcon::Hourglass, 14., &theme))
                .child(t!("pane-waiting-on", names = names.join(", ")))
                // The next step: ask them again, by name, where a reply
                // can be written.
                .when(thread.closed.is_none(), |line| {
                    let view = view.clone();
                    let mentions = names.join(" ");
                    let button = ghost_xs("right-pane.ask-again", t!("pane-ask-again"))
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
                    ghost_icon(
                        "right-pane.waiting-dismiss",
                        t!("pane-waiting-dismiss-label", names = names.join(", ")),
                    )
                    .child(muted_icon(LucideIcon::X, 14., &theme))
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
        v_flex().children(waiting).child(
            style::row(&theme, 3.)
                .px(theme.space(4.))
                .py(theme.space(2.))
                .child(div().muted(&theme).child(label))
                .child(div().flex_1().h(style::hairline()).bg(theme.colors.border))
                .when(files > 0, |row| {
                    let (view, root) = (view.clone(), thread.root.id.clone());
                    let tip = t!("pane-thread-files-count", count = files);
                    row.child(
                        Button::new("right-pane.thread-files")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Xs)
                            .aria_label(tip.clone())
                            .child(muted_icon(
                                LucideIcon::Paperclip,
                                metrics::ICON_SMALL,
                                &theme,
                            ))
                            .label(files.to_string())
                            .on_click(move |_, _, cx| {
                                let root = root.clone();
                                view.update(cx, |this, cx| this.show_thread_files(Some(root), cx))
                                    .ok();
                            })
                            .anchored_tooltip(move |_, cx| text_tooltip(tip.clone(), cx)),
                    )
                })
                .when(thread.following, |row| {
                    let root = thread.root.id.to_string();
                    let muted = crate::settings::get(cx).muted_threads.contains(&root);
                    let label = if muted {
                        t!("pane-thread-unmute")
                    } else {
                        t!("pane-thread-mute")
                    };
                    let tip = label.clone();
                    row.child(
                        Button::new("right-pane.thread-mute")
                            .variant(lit(muted, ButtonVariant::Ghost))
                            .size(ButtonSize::IconSm)
                            .aria_label(label)
                            .child(muted_icon(
                                if muted {
                                    LucideIcon::BellOff
                                } else {
                                    LucideIcon::Bell
                                },
                                metrics::ICON_SMALL,
                                &theme,
                            ))
                            .on_click(move |_, _, cx| {
                                let root = root.clone();
                                crate::settings::change(cx, |settings| {
                                    settings.mute_thread(&root, !muted)
                                });
                            })
                            .anchored_tooltip(move |_, cx| text_tooltip(tip.clone(), cx)),
                    )
                })
                .child(
                    Button::new("right-pane.follow")
                        .variant(lit(thread.following, ButtonVariant::Outline))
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
        self.notify_posts(cx);
    }

    /// The person the open thread is narrowed to, by user id and name.
    fn thread_person(&self) -> Option<(&SharedString, &SharedString)> {
        let thread = self.open_thread()?;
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
            row(&theme, 1.)
                .px(theme.space(4.))
                .pb(theme.space(1.))
                .child(
                    div()
                        .muted(&theme)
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
                    ghost_icon("right-pane.thread-only.clear", t!("pane-thread-only-clear"))
                        .child(muted_icon(LucideIcon::X, metrics::ICON_SMALL, &theme))
                        .on_click(cx.listener(|this, _, _, cx| this.set_thread_only(None, cx))),
                ),
        )
    }

    /// Shows the thread's files in place of its conversation, or the
    /// conversation again (#1723).
    fn show_thread_files(&mut self, root: Option<SharedString>, cx: &mut Context<Self>) {
        if self.thread_files != root {
            self.thread_files = root;
            self.notify_posts(cx);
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
        row(&theme, 2.)
            .flex_shrink_0()
            .px(theme.space(2.))
            .py(theme.space(1.))
            .justify_between()
            .child(
                Button::new("right-pane.thread-files.back")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .child(muted_icon(
                        LucideIcon::ArrowLeft,
                        metrics::ICON_SMALL,
                        &theme,
                    ))
                    .label(t!("pane-back-thread"))
                    .on_click(cx.listener(|this, _, _, cx| this.show_thread_files(None, cx))),
            )
            .child(
                div()
                    .pr(theme.space(2.))
                    .muted(&theme)
                    .child(t!("pane-thread-files-count", count = count)),
            )
            // Every file of the loaded thread, quietly (#1823).
            .when(count > 1, |bar| {
                bar.child(
                    ghost_sm(
                        "right-pane.thread-files.download-all",
                        t!("pane-thread-files-download"),
                    )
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
        let highlight = move |index: usize, post: &Post| match &picking {
            Some(picked) if picked.contains(&post.id) => MessageHighlight::Selected,
            Some(_) => MessageHighlight::None,
            None if selection == Some(index) => MessageHighlight::Selected,
            None if permalink.as_ref() == Some(&post.id) => MessageHighlight::Permalink,
            None => MessageHighlight::None,
        };
        let away = self.away;
        let slow_through = self.send_grace.slow_through();
        let editing = self.editing.as_ref().and_then(|editing| {
            let edit_box = self.edit_box(&editing.post, &self.date_dialog)?;
            Some((editing.post.clone(), edit_box))
        });
        let menus = self.action_menus.clone();
        let image_width = self.inline_image_width(cx);
        // Shown alone when the thread is narrowed to one person.
        let only = self.thread_person().map(|(id, _)| id.clone());
        let shows = move |reply: &Post| only.as_ref().is_none_or(|id| *id == reply.author_id);
        let (selectable, selectable_model) = (shows.clone(), model.clone());
        let channel = model.channel_id.clone();
        let post_row = move |index: usize, post: &Post, settling: bool, cx: &mut App| {
            Self::post_row(
                &view,
                (post, &channel),
                index == 0,
                highlight(index, post),
                (
                    (away, settling),
                    editor_on(editing.as_ref(), post),
                    Some(&menus.borrow()),
                    true,
                    image_width,
                ),
                (
                    Self::author_in(&view, &post.author_id, cx),
                    Self::author_profile(&view, post, cx),
                ),
                cx,
            )
        };
        let view = cx.entity().downgrade();
        MessageList::new(
            "right-pane.thread",
            &self.list,
            move |index, _, cx| match index {
                0 => post_row(0, &model.root, false, cx).into_any_element(),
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
                    Some(reply) if shows(reply) => {
                        crate::perf::drew(crate::perf::Drawn::Reply);
                        let settling = crate::post_row::settling(reply, away, slow_through);
                        let row = post_row(index, reply, settling, cx);
                        if model.new_from.as_ref() != Some(&reply.id) {
                            return row.into_any_element();
                        }
                        let label = t!("chan-new-messages");
                        div()
                            .child(new_messages_divider("thread-new-messages", label, cx))
                            .child(row)
                            .into_any_element()
                    }
                    _ => div().into_any_element(),
                },
            },
        )
        .size_full()
        .pt(theme.space(2.))
        .selectable(move |index, _| {
            let reply = index
                .checked_sub(THREAD_HEAD)
                .and_then(|at| selectable_model.replies.get(at));
            index == 0 || reply.is_some_and(&selectable)
        })
        .map(|list| self.selecting(list, cx))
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
        let overlay = crate::attachments::drop_overlay(
            "right-pane.drop",
            crate::attachments::drop_title(&thread.channel_name, thread.direct),
            t!("pane-drop"),
            crate::attachments::preview_drop(),
            cx,
        );
        let pane = v_flex().size_full().relative();
        self.takes_drops(pane, thread.closed.is_none(), cx)
            .children(crate::find_bar::bar(self, cx))
            .child(crate::channel::transcript_area(
                div()
                    .size_full()
                    .relative()
                    .child(self.link_status.read(cx).area())
                    .child(transcript),
                self.picker_open && self.picker_at.is_none(),
            ))
            .map(|pane| {
                let link_status = self.link_status.clone();
                let status = |inset, cx: &mut App| {
                    crate::link_status::over_line(&link_status, inset, cx).into_any_element()
                };
                let below = match (self.picking_bar(cx), &thread.closed) {
                    (Some(bar), _) => div()
                        .px(theme.space(4.))
                        .pt(theme.space(1.))
                        .child(bar.flex_wrap())
                        .into_any_element(),
                    // An archived channel, or a deactivated person's direct
                    // message, takes no replies: a note stands in for the
                    // composer, as in the channel.
                    (None, Some(note)) => closed_note(note.clone(), &theme).into_any_element(),
                    (None, None) => {
                        let undo = crate::edit_undo::offered_post(cx)
                            .filter(|post| self.shown_post(post).is_some())
                            .map(|_| crate::edit_undo::status("right-pane.edit-undo"));
                        let max = self.max_post_size();
                        let ready = self.draft_len <= max
                            && self.tray.gate(self.draft_len > 0) == SendGate::Now;
                        let count = crate::channel::length_count(self.draft_len, max, cx);
                        let count = count.map(IntoElement::into_any_element);
                        let label = t!("pane-reply");
                        return pane.child(
                            self.compose_area(window, cx)
                                .px(theme.space(4.))
                                .children(self.scheduled_hint(cx))
                                .children(self.over_composer(cx).into_iter().flatten())
                                .children(undo)
                                .child(self.composer_box(
                                    &self.date_dialog,
                                    vec![],
                                    label,
                                    ready,
                                    cx,
                                ))
                                .child(
                                    crate::channel::composer_footer(
                                        &self.typing,
                                        count.into_iter().collect(),
                                        cx,
                                    )
                                    .px_0()
                                    .relative()
                                    .child(status(gpui_kit::px(0.), cx)),
                                ),
                        );
                    }
                };
                pane.child(below).child(
                    crate::channel::typing_line(&self.typing, cx)
                        .relative()
                        .child(status(theme.space(4.), cx)),
                )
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

    /// The thread under `root` did not load.
    fn thread_failure(root: SharedString, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let retry = outline_sm("right-pane.thread.retry", t!("pane-older-retry")).on_click(
            cx.listener(move |this, _, _, cx| {
                this.failed_thread = None;
                this.loading = true;
                cx.emit(RightPaneEvent::RetryThread(root.clone()));
                this.notify_posts(cx);
            }),
        );
        let retry = div()
            .debug_selector(|| "right-pane.thread.retry".into())
            .child(retry);
        div()
            .fill_h()
            .centered()
            .child(
                style::empty_state(
                    LucideIcon::MessageSquareReply,
                    t!("pane-thread-failed"),
                    t!("pane-thread-failed-detail"),
                    cx,
                )
                .content(gpuicn::empty::EmptyContent::new().child(retry)),
            )
            .into_any_element()
    }

    /// The search's message results: a count, then the listing.
    fn search_messages(
        &self,
        body: gpui_kit::Div,
        model: &SearchModel,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let theme = UiTheme::read(cx).clone();
        let hide_muted = crate::settings::get(cx).search_hide_muted;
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
        // Offline, the server's answer may never come.
        let this_computer = model.this_computer || (model.searching && self.offline);
        let searching = model.searching && !this_computer;
        body.when(
            !model.results.is_empty() && model.files.is_empty(),
            |body| {
                let query = model.query.to_string();
                let count = one_line(if searching {
                    t!("pane-searching", query = query)
                } else {
                    t!("pane-search-count", count = shown.len(), query = query)
                });
                body.child(
                    style::row(&theme, 2.)
                        .px(theme.space(4.))
                        .pt(theme.space(2.))
                        .flex_wrap()
                        .justify_between()
                        .when(searching, |row| {
                            row.debug_selector(|| "right-pane.search.searching".into())
                        })
                        .child(count.muted(&theme))
                        .when(!shown.is_empty(), |row| {
                            row.child(Self::export_buttons(model, &shown, cx))
                        }),
                )
            },
        )
        .when(!model.results.is_empty() && this_computer, |body| {
            body.child(
                style::row(&theme, 1.5)
                    .px(theme.space(4.))
                    .pt(theme.space(1.))
                    .debug_selector(|| "right-pane.search.this-computer".into())
                    .child(muted_icon(LucideIcon::WifiOff, 14., &theme))
                    .child(
                        div()
                            .min_w_0()
                            .muted(&theme)
                            .child(t!("pane-search-this-computer")),
                    ),
            )
        })
        .when(self.filters_open && in_muted > 0, |body| {
            body.child(
                style::row(&theme, 2.)
                    .px(theme.space(4.))
                    .pt(theme.space(2.))
                    .child(
                        crate::ui::checkbox::Checkbox::new("right-pane.search.hide-muted")
                            .checked(hide_muted)
                            .aria_label(t!("pane-search-hide-muted", count = in_muted))
                            .on_change(|&next, _, cx| {
                                crate::settings::change(cx, |settings| {
                                    settings.search_hide_muted = next
                                });
                            }),
                    )
                    .child(
                        div()
                            .muted(&theme)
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
            } else if model.this_computer {
                (
                    LucideIcon::SearchX,
                    t!("pane-search-nothing-here"),
                    t!("pane-search-nothing-here-detail"),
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

    /// Save and Copy for the visible results, in the order they show.
    fn export_buttons(
        model: &SearchModel,
        shown: &[ListedPost],
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let results = shown.iter().map(|item| SavedResult {
            post_id: item.post.id.clone(),
            author: item.post.author.clone(),
            channel: model
                .channel_names
                .get(&item.channel_id)
                .unwrap_or(&item.channel_name)
                .clone(),
            created_ms: item.post.created_ms,
            body: item.post.body.clone(),
        });
        let saved = Rc::new(SavedResults {
            query: model.query.clone(),
            found: model.results.len(),
            results: results.collect(),
        });
        let copy = saved.clone();
        // The link titles are parsed and formatted only when Copy is chosen.
        let title = |item: &SavedResult| {
            let text = plain_text(&item.body);
            t!(
                "pane-search-copy-line",
                author = item.author.to_string(),
                channel = item.channel.to_string(),
                text = text.split_whitespace().collect::<Vec<_>>().join(" ")
            )
            .to_string()
        };
        h_flex()
            .flex_shrink_0()
            .when(cfg!(not(target_family = "wasm")), |buttons| {
                buttons.child(
                    ghost_xs("right-pane.search.save", t!("pane-search-save"))
                        .aria_label(t!("pane-search-save-detail", count = saved.results.len()))
                        .on_click(sends(RightPaneEvent::SaveResults((*saved).clone()), cx)),
                )
            })
            .child(
                ghost_xs("right-pane.search.copy", t!("pane-search-copy"))
                    .flex_shrink_0()
                    .aria_label(t!("pane-search-copy-detail", count = copy.results.len()))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        let links = copy
                            .results
                            .iter()
                            .map(|item| (item.post_id.clone(), title(item)))
                            .collect();
                        cx.emit(PostEvent::CopyTitledLinks(links).into())
                    })),
            )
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
                .variant(lit(picked, ButtonVariant::Ghost))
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
                outline_sm(
                    "right-pane.search.channel.leave-out",
                    t!("pane-search-leave-out", channel = name.to_string()),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.search_without(format!("-in:{handle}"), window, cx);
                })),
            );
        }
        row
    }

    /// Searches again with `term` added, such as `-in:random` (#1841).
    fn search_without(&mut self, term: String, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.search.typed(cx);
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
        let chip = |id: &'static str,
                    label: SharedString,
                    icon: LucideIcon,
                    flag: fn(&mut SearchWith) -> &mut bool| {
            let on = *flag(&mut with.clone());
            filter_toggle(id, label, icon, on, &theme)
                .size(crate::ui::toggle::ToggleSize::Sm)
                .on_change(cx.listener(move |this, _, _, cx| {
                    let flag = flag(&mut this.search_with);
                    *flag = !*flag;
                    this.remember_search_with(cx);
                    cx.notify();
                }))
        };
        let note = |words: SharedString| div().pl(theme.space(1.)).muted(&theme).child(words);
        style::row(&theme, 1.)
            .px(theme.space(4.))
            .pt(theme.space(1.))
            .flex_wrap()
            .child(chip(
                "right-pane.search.with-files",
                t!("pane-search-with-files"),
                LucideIcon::Paperclip,
                |with| &mut with.files,
            ))
            .child(chip(
                "right-pane.search.with-links",
                t!("pane-search-with-links"),
                LucideIcon::Link,
                |with| &mut with.links,
            ))
            .child(chip(
                "right-pane.search.oldest",
                t!("pane-search-oldest"),
                LucideIcon::ArrowUpNarrowWide,
                |with| &mut with.oldest,
            ))
            .child(chip(
                "right-pane.search.no-bots",
                t!("pane-search-no-bots"),
                LucideIcon::BotOff,
                |with| &mut with.no_bots,
            ))
            .child(chip(
                "right-pane.search.per-thread",
                t!("pane-search-per-thread"),
                LucideIcon::ListCollapse,
                |with| &mut with.per_thread,
            ))
            .children((hidden > 0).then(|| note(t!("pane-search-with-hidden", count = hidden))))
            // Only loaded results turn around: older ones may wait below.
            .children((with.oldest && more).then(|| note(t!("pane-search-oldest-loaded"))))
    }

    /// Messages and Files, with their counts, once a search found files
    /// (#207).
    fn search_tabs(&self, model: &SearchModel, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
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
                .on_change(cx.listener(move |this, value, _, cx| {
                    this.search_files_tab = value == "files";
                    cx.notify();
                })),
        )
    }

    /// Channel files (#208): loading, empty, or the files under who posted
    /// them and when.
    fn channel_files(
        &self,
        files: Option<&[FoundFile]>,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        match files {
            None if self.offline => {
                let (title, text) = crate::offline::pane_empty("files");
                style::centered_empty(LucideIcon::WifiOff, title, text, cx).into_any_element()
            }
            None => loading_note(UiTheme::read(cx)),
            Some([]) => style::centered_empty(
                LucideIcon::Paperclip,
                t!("pane-files-empty"),
                t!("pane-files-empty-detail"),
                cx,
            )
            .into_any_element(),
            Some(files) => v_flex()
                .fill_h()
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
        let kind = self
            .file_kind
            .read(cx)
            .value()
            .and_then(|id| FileKind::of_id(id))
            .unwrap_or(FileKind::All);
        let author = self.file_author.clone();
        // Channel files narrow by typed words in the name (#1800); a search
        // has its own words, and a thread's files show no box to type in.
        let typed = matches!(self.content, Some(RightPaneContent::ChannelFiles { .. }))
            .then(|| self.list_filter.read(cx).value().trim().to_lowercase())
            .filter(|typed| !typed.is_empty());
        let shown: Vec<FoundFile> = files
            .iter()
            .filter(|found| {
                let name = &found.file.name;
                kind.matches(name)
                    && typed
                        .as_ref()
                        .is_none_or(|typed| listed_matches(&name.to_lowercase(), typed))
                    && author.as_ref().is_none_or(|author| found.author == *author)
            })
            .cloned()
            .collect();
        let filter = row(&theme, 2.)
            .px(theme.space(4.))
            .pb(theme.space(1.))
            .child(div().fill_w().flex().children(author.map(|author| {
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
            })))
            .child(div().w(theme.space(44.)).child(
                crate::ui::select::Select::new(&self.file_kind).aria_label(t!("pane-file-kind")),
            ));
        let files_key: FilesKey = (
            with_channel,
            self.file_author.clone(),
            typed.as_deref().map(|s| SharedString::from(s.to_owned())),
        );
        let pane = v_flex()
            .id("right-pane.search.files")
            .fill_h()
            .pt(theme.space(2.))
            .child(filter.flex_shrink_0());
        if shown.is_empty() {
            return pane
                .pb(theme.space(2.))
                .child(style::empty_list(t!("pane-file-kind-none"), &theme))
                .into_any_element();
        }
        let total = shown.len();
        let files_list = list_for(&self.files_state, files_key, total);
        let bottom_pad = theme.space(2.);
        let rows = cx.processor(move |_, index: usize, _, cx| {
            let Some(found) = shown.get(index) else {
                return div().into_any_element();
            };
            let file = &found.file;
            let author = found.author.clone();
            // Their name narrows the list to their files (#1790).
            let only_from = link_xs(
                id!("right-pane.search.files.{}.author", file.id),
                author.clone(),
            )
            .aria_label(t!("pane-files-only-from", name = author.to_string()))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.file_author = Some(author.clone());
                cx.notify();
            }));
            let jump = link_xs(
                id!("right-pane.search.files.{}.jump", file.id),
                t!("pane-jump"),
            )
            .on_click(sends(
                RightPaneEvent::Jump {
                    channel: found.channel_id.clone(),
                    post: found.post_id.clone(),
                },
                cx,
            ));
            let place = place_label(&found.channel_name, found.direct);
            let place = with_channel.then(|| div().flex_shrink_0().child(format!("{place} ·")));
            let caption: SharedString = format!("{} · {}", found.author, found.day).into();
            let image_files = vec![file.clone()];
            let (image_view, file_view) = (cx.weak_entity(), cx.weak_entity());
            listed_item(&theme)
                .child(
                    row(&theme, 2.)
                        .px(theme.space(4.))
                        .pb(theme.space(1.))
                        .justify_between()
                        .child(
                            row(&theme, 1.)
                                .min_w_0()
                                .muted(&theme)
                                .children(place)
                                .child(only_from)
                                .child(one_line(format!("· {}", found.day))),
                        )
                        .child(jump),
                )
                .child(
                    div()
                        .px(theme.space(4.))
                        .child(crate::attachments::listed_file(
                            id!("right-pane.search.files.{}", file.id),
                            file,
                            move |window, cx| {
                                image_view
                                    .update(cx, |this, cx| {
                                        let caption = caption.clone();
                                        this.open_images(&image_files, caption, 0, window, cx)
                                    })
                                    .ok();
                            },
                            move |file, _, cx| {
                                file_view
                                    .update(cx, |_, cx| cx.emit(PostEvent::OpenFile(file).into()))
                                    .ok();
                            },
                            cx,
                        )),
                )
                .when(index + 1 == total, |item| item.pb(bottom_pad))
                .into_any_element()
        });
        pane.child(gpui_kit::list(files_list, rows).fill_h())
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
        let Some(current) = versions.first().map(|item| &item.post) else {
            if self.loading {
                return loading_note(&theme);
            }
            return waiting_note(t!("pane-edit-history-failed"), &theme);
        };
        let view = cx.entity().downgrade();
        div()
            .id("right-pane.edit-history")
            .fill_h()
            .overflow_y_scroll()
            .py(theme.space(2.))
            .children(versions.iter().enumerate().map(|(index, item)| {
                let caption = if index == 0 {
                    t!("pane-current-version")
                } else {
                    t!("pane-earlier-version")
                };
                let restore = (index > 0).then(|| {
                    let event = RightPaneEvent::RestoreVersion {
                        post: current.id.clone(),
                        text: item.post.body.clone(),
                        current: current.body.clone(),
                    };
                    link_xs(
                        id!("right-pane.edit-history.{index}.restore"),
                        t!("pane-restore"),
                    )
                    .on_click(sends(event.clone(), cx))
                });
                // An earlier version against the one that replaced it.
                let newer = index
                    .checked_sub(1)
                    .and_then(|newer| versions.get(newer))
                    .map(|newer| newer.post.body.clone());
                let showing = newer.is_some() && self.history_changes.contains_key(&item.post.id);
                let toggle = newer.clone().map(|newer| {
                    let (id, older) = (item.post.id.clone(), item.post.body.clone());
                    link_xs(
                        id!("right-pane.edit-history.{index}.changes"),
                        if showing {
                            t!("pane-hide-changes")
                        } else {
                            t!("pane-show-changes")
                        },
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let id = id.clone();
                        if this.history_changes.remove(&id).is_none() {
                            let changes = matty_markdown::word_diff(&older, &newer);
                            this.history_changes.insert(id, changes);
                        }
                        cx.notify();
                    }))
                });
                let changes = self
                    .history_changes
                    .get(&item.post.id)
                    .filter(|_| showing)
                    .map(|pieces| Self::version_changes(pieces.as_deref(), &theme));
                listed_item(&theme)
                    .child(
                        h_flex()
                            .px(theme.space(4.))
                            .pb(theme.space(1.))
                            .justify_between()
                            .child(div().muted(&theme).child(caption))
                            .child(row(&theme, 3.).children(toggle).children(restore)),
                    )
                    .children(changes)
                    .when(!showing, |this| {
                        this.child(Self::post_row(
                            &view,
                            (
                                &Post {
                                    continues: false,
                                    // An earlier version has no actions of its own.
                                    mine: index == 0 && item.post.mine,
                                    ..item.post.clone()
                                },
                                &item.channel_id,
                            ),
                            true,
                            MessageHighlight::None,
                            (
                                (false, false),
                                None,
                                None,
                                false,
                                self.inline_image_width(cx),
                            ),
                            (self.author_of(&item.post.author_id), None),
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
        row(&theme, 2.)
            .pl(scaled(&theme, metrics::GUTTER) + theme.space(8.))
            .pr(theme.space(4.))
            .child(
                Button::new(id!("listed.{root}.replies"))
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Xs)
                    .aria_label(t!("chan-replies", count = summary.count))
                    .child(
                        row(&theme, 1.)
                            .text_color(theme.colors.link())
                            .child(glyph(
                                LucideIcon::MessageSquare,
                                metrics::ICON_SMALL,
                                theme.colors.link(),
                                &theme,
                            ))
                            .child(t!("chan-replies", count = summary.count)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_listed_thread(open_root.clone(), cx)
                    })),
            )
            .child(
                Button::new(id!("listed.{root}.follow"))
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
        let posts = match self.content.as_mut() {
            Some(RightPaneContent::Search(model)) => &mut model.results,
            Some(content) => match content.listed_mut() {
                Some(posts) => posts,
                None => return,
            },
            None => return,
        };
        for listed in posts.iter_mut().filter(|listed| listed.post.id == root) {
            if let Some(summary) = listed.post.replies.as_mut() {
                summary.following = following;
            }
        }
        cx.notify();
    }

    /// The mentions the filters let through, and whether any filter is set.
    fn filtered_mentions(&self, posts: &[ListedPost], cx: &App) -> (Vec<ListedPost>, bool) {
        let date = self.mention_date.read(cx).value();
        let date = date
            .and_then(|id| MentionDate::of_id(id))
            .unwrap_or(MentionDate::Any);
        let kind = self.mention_type.read(cx).value();
        let kind = kind
            .and_then(|id| MentionType::of_id(id))
            .unwrap_or(MentionType::All);
        let since = date.since(&crate::clock::now());
        let no_bots = crate::settings::get(cx).search_no_bots;
        let shown = posts
            .iter()
            .filter(|item| since.is_none_or(|since| item.post.created_ms >= since))
            .filter(|item| kind == MentionType::All || MentionType::of(&item.post) == kind)
            .filter(|item| !no_bots || !by_bot(&item.post))
            .cloned()
            .collect::<Vec<_>>();
        // Typed words narrow them too (#1800).
        let (shown, typed) = self.filtered_listing(&shown, cx);
        (
            shown,
            typed || date != MentionDate::Any || kind != MentionType::All || no_bots,
        )
    }

    /// The date and mention type filters above Recent mentions, clear of the
    /// header when they come `first`, with no tabs above them.
    fn mention_filters(&self, first: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let no_bots = filter_toggle(
            "right-pane.mentions.no-bots",
            t!("pane-search-no-bots"),
            LucideIcon::BotOff,
            crate::settings::get(cx).search_no_bots,
            &theme,
        )
        .on_change(cx.listener(move |_, _, _, cx| {
            crate::settings::change(cx, |settings| {
                settings.search_no_bots = !settings.search_no_bots
            });
            cx.notify();
        }));
        div()
            .px(theme.space(4.))
            .pt(theme.space(if first { 3. } else { 1. }))
            .pb(theme.space(1.))
            .flex()
            .gap(theme.space(2.))
            .child(
                div().fill_w().child(
                    crate::ui::select::Select::new(&self.mention_date)
                        .aria_label(t!("pane-mentions-date")),
                ),
            )
            .child(
                div().fill_w().child(
                    crate::ui::select::Select::new(&self.mention_type)
                        .aria_label(t!("pane-mentions-type")),
                ),
            )
            .child(no_bots)
    }

    /// The Unreads list's filter field and its Mentions toggle (#1859).
    fn unreads_filters(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let mentions = filter_toggle(
            "right-pane.unreads.mentions",
            t!("pane-unreads-mentions"),
            LucideIcon::AtSign,
            self.unreads_mentions,
            &theme,
        )
        .on_change(cx.listener(move |this, _, _, cx| {
            this.unreads_mentions = !this.unreads_mentions;
            cx.notify();
        }));
        row(&theme, 2.)
            .px(theme.space(4.))
            .py(theme.space(1.))
            .child(div().fill_w().child(self.list_filter_input(cx)))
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
                                .child(glyph(LucideIcon::X, 14., theme.colors.foreground, theme))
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

    /// Saved, pinned and mention listings: each post under a caption with
    /// its channel and a Jump link, separated by hairlines.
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
            return loading_note(&theme);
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
        let list = list_for(&self.listing_state, listing_key, total);
        if let Some((ids, offset)) = self.listing_place.take() {
            let place = ids.iter().enumerate().find_map(|(ix, id)| {
                let item_ix = items.iter().position(|item| item.post.id == *id)?;
                let offset_in_item = if ix == 0 { offset } else { px(0.) };
                Some(gpui_kit::ListOffset {
                    item_ix,
                    offset_in_item,
                })
            });
            if let Some(place) = place {
                list.scroll_to(place);
            }
        }
        *self.listing_ids.borrow_mut() = items.iter().map(|item| item.post.id.clone()).collect();
        let items = items.to_vec();
        let pad_y = theme.space(2.);
        let rows = cx.processor(move |this, index, _, cx| {
            let row = match items.get(index) {
                Some(item) => this.listed_row(id, item, cx),
                None => {
                    let loading = more.unwrap_or(false);
                    let label = if loading {
                        t!("pane-search-loading-more")
                    } else {
                        t!("pane-search-more")
                    };
                    div().px(theme.space(4.)).pb(pad_y).child(
                        outline_sm(id!("{id}.more"), label)
                            .w_full()
                            .disabled(loading)
                            .on_click(sends(RightPaneEvent::SearchMore, cx)),
                    )
                }
            };
            row.when(index == 0, |row| row.pt(pad_y))
                .when(index + 1 == total, |row| row.pb(pad_y))
                .into_any_element()
        });
        div()
            .id(id)
            .fill_h()
            .child(gpui_kit::list(list, rows).size_full())
            .into_any_element()
    }

    /// One post of the listing `id`: its channel and day with what can be
    /// done about it, the post, and its replies.
    fn listed_row(
        &self,
        id: &'static str,
        item: &ListedPost,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let theme = UiTheme::read(cx).clone();
        let channel = own_place(item, cx);
        let place = if channel.is_empty() {
            item.post.day.to_string()
        } else {
            format!("{channel} · {}", item.post.day)
        };
        let note = (id == "right-pane.saved")
            .then(|| crate::user_notes::note(&crate::user_notes::saved_key(&item.post.id), cx))
            .flatten();
        let jump = RightPaneEvent::Jump {
            channel: item.channel_id.clone(),
            post: item.post.id.clone(),
        };
        let jump = link_xs(id!("{id}.{}.jump", item.post.id), t!("pane-jump"))
            .on_click(sends(jump.clone(), cx));
        let actions = Self::listed_actions(id, &item.post, note.is_some(), cx);
        listed_item(&theme)
            .child(
                style::row(&theme, 2.)
                    .px(theme.space(4.))
                    .pb(theme.space(1.))
                    .justify_between()
                    .children(crate::user_notes::tag_dot(&item.channel_id, cx))
                    .child(div().fill_w().truncate().muted(&theme).child(place))
                    .child(
                        style::row(&theme, 3.)
                            .flex_shrink_0()
                            .children(actions)
                            .child(jump),
                    ),
            )
            .children(note.map(|note| {
                let icon = muted_icon(LucideIcon::StickyNote, metrics::ICON_TINY, &theme);
                style::row(&theme, 1.5)
                    .mx(theme.space(4.))
                    .mb(theme.space(1.))
                    .muted(&theme)
                    .child(icon)
                    .child(div().min_w_0().child(note))
            }))
            .child(Self::post_row(
                &cx.entity().downgrade(),
                (
                    &Post {
                        continues: false,
                        ..item.post.clone()
                    },
                    &item.channel_id,
                ),
                true,
                MessageHighlight::None,
                // Cards show as in Mattermost's lists: a permalink's
                // preview, attachments, link previews. Their menus
                // keep no state here.
                (
                    (false, false),
                    None,
                    Some(&crate::interactive::Menus::default()),
                    false,
                    self.inline_image_width(cx),
                ),
                (self.author_of(&item.post.author_id), None),
                cx,
            ))
            .children(
                item.post
                    .replies
                    .as_ref()
                    .map(|summary| Self::listed_replies(&item.post.id, summary, cx)),
            )
    }

    /// What a saved message or a mention offers before Jump: a do-by date
    /// while it is still to do (#1742) and a note, or Later; then Done.
    fn listed_actions(
        id: &str,
        post: &Post,
        noted: bool,
        cx: &mut Context<Self>,
    ) -> Vec<gpui_kit::AnyElement> {
        use crate::{saved_done, user_notes};
        let mut actions = Vec::new();
        match id {
            "right-pane.saved" => {
                if user_notes::editable(cx) && !saved_done::done(&post.id, cx) {
                    actions.push(Self::due_button(id, &post.id, cx).into_any_element());
                }
                if user_notes::offered(cx) {
                    let (key, author) = (user_notes::saved_key(&post.id), post.author.clone());
                    let label = if noted {
                        t!("pane-saved-note-edit")
                    } else {
                        t!("pane-saved-note-add")
                    };
                    let edit = link_xs(id!("{id}.{}.note", post.id), label).on_click(
                        move |_, window, cx| {
                            user_notes::edit(key.clone().into(), author.clone(), window, cx)
                        },
                    );
                    actions.push(edit.into_any_element());
                }
                if saved_done::editable(cx) {
                    actions.push(Self::saved_mark(id, &post.id, cx).into_any_element());
                }
            }
            "right-pane.mentions" => {
                if crate::thread_snooze::editable(cx) && !saved_done::mention_done(&post.id, cx) {
                    actions.push(Self::mention_later(id, post, cx).into_any_element());
                }
                if saved_done::editable(cx) {
                    actions.push(Self::mention_mark(id, post, cx).into_any_element());
                }
            }
            _ => {}
        }
        actions
    }

    /// The Search listing: the field, a hint about modifiers, then the
    /// results under a count, or the state the search is in.
    fn search(&self, model: &SearchModel, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let muted = theme.colors.muted_foreground;
        let settings = crate::settings::get(cx);
        let recent = settings.recent_searches.clone();
        let pinned = settings.pinned_searches.clone();
        let hide_muted = settings.search_hide_muted;
        // The Messages tab is open, or no files were found.
        let messages = !self.search_files_tab || model.files.is_empty();
        let scope = model
            .all_teams
            .map(|all| self.search_scope(all, model.query.clone(), cx));
        let presets = self
            .hints
            .today
            .filter(|_| !model.query.trim().is_empty())
            .map(|today| self.date_presets(&model.query, today, cx));
        let shortcuts = (model.query.is_empty() && self.suggestions.is_empty()).then(|| {
            let filter = |id: &'static str, label: SharedString, prefix: &'static str| {
                outline_sm(id, label).on_click(cx.listener(move |this, _, window, cx| {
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
                ))
                .child(filter("right-pane.search-in", t!("pane-search-in"), "in:"))
                .child(
                    outline_sm("right-pane.search-mine", t!("pane-search-mine"))
                        .on_click(sends(RightPaneEvent::SearchMine, cx)),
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
        } else if model.searching && model.results.is_empty() && !self.offline {
            waiting_note(
                t!("pane-searching", query = model.query.to_string()),
                &theme,
            )
        } else {
            v_flex()
                .fill_h()
                .when(!model.files.is_empty(), |body| {
                    body.child(self.search_tabs(model, cx))
                })
                .map(|body| match messages {
                    true => self.search_messages(body, model, cx),
                    false => body.child(self.found_files(&model.files, true, cx)),
                })
                .into_any_element()
        };
        let with = self.search_with;
        let active = [
            with.files,
            with.links,
            with.oldest,
            with.no_bots,
            with.per_thread,
            self.search_channel.is_some(),
            !model.muted.is_empty() && hide_muted,
        ];
        let active = active.into_iter().filter(|on| *on).count();
        let filters = style::filters("search.filters", self.filters_open, active, &theme)
            .on_change(cx.listener(|this, &open, _, cx| {
                this.filters_open = open;
                cx.notify();
            }));
        v_flex()
            .fill_h()
            .child(
                col(&theme, 1.5)
                    .flex_shrink_0()
                    .px(theme.space(4.))
                    .pt(theme.space(3.))
                    .pb(theme.space(2.))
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
                        style::row(&theme, 2.)
                            .child(div().fill_w().child(
                                Input::new(&self.search).aria_label(t!("pane-search-placeholder")),
                            ))
                            .when(!model.query.is_empty(), |row| {
                                row.child(
                                    ghost_icon("right-pane.search-reset", t!("pane-search-reset"))
                                        .child(glyph(LucideIcon::X, 16., muted, &theme))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            let search = this.search.clone();
                                            search.update(cx, |input, cx| input.focus(window, cx));
                                            this.suggestions.clear();
                                            this.suggestion_at = None;
                                            cx.emit(RightPaneEvent::Search("".into()));
                                        })),
                                )
                            })
                            .when(!model.results.is_empty() && messages, |row| {
                                row.child(filters)
                            }),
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
        let tabs = tab_strip(
            "right-pane.saved.tabs",
            t!("pane-saved"),
            &[
                ("to-do", t!("pane-saved-to-do", count = to_do)),
                ("done", t!("pane-saved-done", count = done)),
            ],
            if done_tab { "done" } else { "to-do" },
            |pane, tab, cx| {
                pane.saved_done_tab = tab == "done";
                cx.notify();
            },
            cx,
        );
        style::row(theme, 2.)
            .px(theme.space(4.))
            .pt(theme.space(2.))
            .pb(theme.space(1.))
            .flex_wrap()
            .justify_between()
            .child(tabs)
            .child(
                style::row(theme, 1.)
                    .when(done_tab && done > 0, |row| {
                        row.child(
                            ghost_sm("right-pane.saved.clear-done", t!("pane-saved-clear-done"))
                                .on_click(cx.listener(move |pane, _, _, cx| pane.clear_done(cx))),
                        )
                    })
                    .child({
                        ghost_icon(
                            "right-pane.saved.copy-checklist",
                            t!("pane-saved-copy-checklist"),
                        )
                        .disabled(!can_copy)
                        .child(muted_icon(LucideIcon::ListChecks, metrics::ICON, theme))
                        .on_click(cx.listener(move |pane, _, _, cx| pane.copy_checklist(cx)))
                        .anchored_tooltip(|_, cx| text_tooltip(t!("pane-saved-copy-checklist"), cx))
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
        let post = post_id.to_string();
        link_xs(id!("{id}.{post_id}.due"), label)
            .when(late, |button| button.text_color(theme.colors.warning))
            .opens_menu()
            .on_click(
                cx.listener(move |this, event: &gpui_kit::ClickEvent, window, cx| {
                    let items = due_menu(&post, due, today);
                    this.open_menu(format!("due.{post}"), items, event.position(), window, cx)
                }),
            )
    }

    /// Done, or Undo on the Done tab, beside a saved message's Jump.
    fn saved_mark(id: &str, post_id: &SharedString, cx: &App) -> Button {
        let done = crate::saved_done::done(post_id, cx);
        let post = post_id.to_string();
        link_xs(
            id!("{id}.{post_id}.done"),
            if done {
                t!("pane-saved-undo-done")
            } else {
                t!("pane-saved-mark-done")
            },
        )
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
            let clock = crate::settings::ClockFormat::current(cx);
            crate::dnd::until_label(until / 1000, &now, clock)
        }) {
            Some(until) => until,
            None if until.is_some() => t!("pane-mentions-wake"),
            None => t!("pane-mentions-later"),
        };
        link_xs(id!("{id}.{}.later", post.id), label)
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
                            id!("right-pane.mentions.later.{}", after.key()),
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
        let wait = std::time::Duration::from_millis((next - now).clamp(0, 60_000) as u64);
        let task = cx.after(wait, |this, cx| {
            this.mention_wake = None;
            cx.notify();
        });
        self.mention_wake = Some((next, task));
    }

    /// Mark handled, or Undo on the Handled tab, beside a mention's Jump
    /// (#1638). Its label names whose message it is, as every row has one.
    fn mention_mark(id: &str, post: &crate::channel::Post, cx: &App) -> impl IntoElement + use<> {
        let done = crate::saved_done::mention_done(&post.id, cx);
        let post_id = post.id.to_string();
        let author = post.author.to_string();
        let (label, spoken, tip) = if done {
            (
                t!("pane-saved-undo-done"),
                t!("pane-mentions-undo-done-label", author = author),
                t!("pane-mentions-undo-done-tip"),
            )
        } else {
            (
                t!("pane-mentions-mark-done"),
                t!("pane-mentions-mark-done-label", author = author),
                t!("pane-mentions-mark-done-tip"),
            )
        };
        let button = link_xs(id!("{id}.{}.done", post.id), label)
            .aria_label(spoken)
            .on_click(move |_, _, cx| {
                crate::saved_done::set_mentions(std::slice::from_ref(&post_id), !done, cx)
            });
        style::tipped(tip, button)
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
        let mut tabs = vec![("recent", t!("pane-mentions-recent"))];
        if done > 0 {
            tabs.push(("done", t!("pane-mentions-done", count = done)));
        }
        // Snoozed ones (#1825), while there are any.
        if later > 0 {
            tabs.push(("later", t!("pane-mentions-later-tab", count = later)));
        }
        let shown = match (later_tab, done_tab) {
            (true, _) => "later",
            (_, true) => "done",
            _ => "recent",
        };
        let tabs = tab_strip(
            "right-pane.mentions.tabs",
            t!("pane-mentions"),
            &tabs,
            shown,
            |pane, tab, cx| {
                pane.mentions_done_tab = tab == "done";
                pane.mentions_later_tab = tab == "later";
                cx.notify();
            },
            cx,
        );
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
        style::row(&theme, 2.)
            .px(theme.space(4.))
            .py(theme.space(1.))
            .child(div().fill_w().child(self.list_filter_input(cx)))
            .when_some(handle, |row, (shown, filtered)| {
                let label = if filtered {
                    t!("pane-mentions-handle-shown", count = shown)
                } else {
                    t!("pane-mentions-handle-all")
                };
                let more = t!("pane-mentions-more");
                row.child(style::tipped(
                    more.clone(),
                    Button::new("right-pane.mentions.more")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Icon)
                        .aria_label(more)
                        .child(muted_icon(LucideIcon::Ellipsis, metrics::ICON, &theme))
                        .opens_menu()
                        .on_click(cx.listener(
                            move |this, event: &gpui_kit::ClickEvent, window, cx| {
                                let item =
                                    MenuItem::new("right-pane.mentions.handle-all", label.clone())
                                        .on_click(cx.listener(move |pane, _, _, cx| {
                                            pane.handle_all_mentions(cx)
                                        }));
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
                    Button::new(id!("right-pane.search.date.{preset:?}"))
                        .variant(lit(on, ButtonVariant::Outline))
                        .size(ButtonSize::Sm)
                        // The date in use shows a tick as well as its fill (#2169).
                        .when(on, |chip| chip.child(date_tick(&theme)))
                        .label(preset_label(preset))
                        .aria_label(t!(
                            "pane-search-date",
                            date = preset_label(preset).to_string()
                        ))
                        .on_click(sends(RightPaneEvent::Search(run.clone().into()), cx)),
                )
            }))
            .child({
                let words: Vec<&str> = query.split_whitespace().collect();
                let on = words.iter().any(|word| word.starts_with("after:"))
                    && words.iter().any(|word| word.starts_with("before:"));
                let query = query.clone();
                Button::new("right-pane.search.date.between")
                    .variant(lit(on, ButtonVariant::Outline))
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
        tab_strip(
            "right-pane.search.scope",
            t!("pane-search-scope"),
            &[
                ("team", t!("pane-search-this-team")),
                ("all", t!("pane-search-all-teams")),
            ],
            if all { "all" } else { "team" },
            move |_, tab, cx| {
                let (all, query) = (tab == "all", query.clone());
                cx.emit(RightPaneEvent::SearchScope { all, query })
            },
            cx,
        )
    }

    /// The people or channels the word being typed could name.
    fn suggestion_list(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let muted = theme.colors.muted_foreground;
        v_flex().children(
            self.suggestions
                .iter()
                .enumerate()
                .map(|(index, suggestion)| {
                    let insert = suggestion.insert.clone();
                    Button::new(id!("right-pane.search.suggestion.{index}"))
                        .variant(lit(self.suggestion_at == Some(index), ButtonVariant::Ghost))
                        .w_full()
                        .justify_start()
                        .aria_label(t!(
                            "pane-search-suggestion",
                            query = suggestion.insert.to_string()
                        ))
                        .child(
                            style::row(&theme, 2.)
                                .min_w_0()
                                .when_some(suggestion.user_id.clone(), |row, user_id| {
                                    row.child(crate::avatars::small(
                                        id!("right-pane.search.suggestion.{index}.avatar"),
                                        &suggestion.label,
                                        &user_id,
                                        cx,
                                    ))
                                })
                                .child(div().truncate().child(suggestion.label.clone()))
                                .child(
                                    div()
                                        .text(style::META, muted, &theme)
                                        .child(suggestion.detail.clone()),
                                ),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.accept_suggestion(insert.clone(), window, cx)
                        }))
                }),
        )
    }

    /// Opens a field in place of a pinned search's row to name it (#1884).
    fn start_naming(&mut self, query: String, window: &mut Window, cx: &mut Context<Self>) {
        let name = crate::settings::get(cx)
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
                    crate::settings::change(cx, |settings| settings.name_search(&query, &name));
                }
                cx.notify();
            }
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        self.naming = Some((query, input, subscription));
        cx.notify();
    }

    /// The pinned searches, then the last ones, newest first, each one
    /// click from running again and one more from (un)pinning (#1590).
    fn recent_searches(
        &self,
        recent: &[String],
        pinned: &[String],
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let muted = theme.colors.muted_foreground;
        let heading = |label: SharedString| div().text(style::LABEL, muted, &theme).child(label);
        // A full pinned list takes no more (#1590).
        let full = pinned.len() >= crate::settings::PINNED_SEARCHES;
        let pinned_rows: Vec<_> = pinned
            .iter()
            .enumerate()
            .map(|(index, query)| {
                let naming = self.naming.as_ref().filter(|(named, ..)| named == query);
                if let Some((_, input, _)) = naming {
                    let input = Input::new(input).aria_label(t!("pane-search-name-label"));
                    row(&theme, 1.).w_full().child(div().fill_w().child(input))
                } else {
                    let name = crate::settings::get(cx)
                        .search_name(query)
                        .map(str::to_owned);
                    let id = format!("right-pane.pinned-searches.{index}");
                    let rename = query.clone();
                    Self::search_again(&id, LucideIcon::Pin, query, name, cx).child(
                        ghost_icon(id!("{id}.name"), t!("pane-search-name"))
                            .child(muted_icon(LucideIcon::Pencil, 14., &theme))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.start_naming(rename.clone(), window, cx)
                            }))
                            .anchored_tooltip(|_, cx| text_tooltip(t!("pane-search-name"), cx)),
                    )
                }
                .child(Self::pin_search(index, query, true, cx))
            })
            .collect();
        let recent_rows: Vec<_> = recent
            .iter()
            .enumerate()
            .map(|(index, query)| {
                let id = format!("right-pane.recent-searches.{index}");
                Self::search_again(&id, LucideIcon::Clock, query, None, cx)
                    .children((!full).then(|| Self::pin_search(index, query, false, cx)))
            })
            .collect();
        v_flex()
            .id("right-pane.recent-searches")
            .fill_h()
            .overflow_y_scroll()
            .px(theme.space(2.))
            .py(theme.space(2.))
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
                let clear = link_xs("right-pane.recent-searches.clear", t!("pane-recent-clear"))
                    .on_click(cx.listener(|_, _, _, cx| {
                        crate::settings::change(cx, |settings| settings.recent_searches.clear());
                        cx.notify();
                    }));
                list.child(
                    h_flex()
                        .px(theme.space(2.))
                        .pb(theme.space(1.))
                        .justify_between()
                        .child(heading(t!("pane-recent-searches")))
                        .child(clear),
                )
                .children(recent_rows)
            })
    }

    /// The row that runs `query` again, by its `name` when it has one.
    fn search_again(
        id: &str,
        icon: LucideIcon,
        query: &str,
        name: Option<String>,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let theme = UiTheme::read(cx).clone();
        let label = row(&theme, 2.)
            .min_w_0()
            .child(muted_icon(icon, 16., &theme));
        let label = match name {
            // The name, then the query it runs (#1884).
            Some(name) => label
                .child(div().flex_shrink_0().child(name))
                .child(one_line(query.to_string()).text_color(theme.colors.muted_foreground)),
            None => label.child(div().truncate().child(query.to_string())),
        };
        row(&theme, 1.).w_full().child(
            Button::new(id!("{id}"))
                .variant(ButtonVariant::Ghost)
                .fill_w()
                .justify_start()
                .aria_label(t!("pane-recent-again", query = query.to_string()))
                .child(label)
                .on_click(sends(RightPaneEvent::Search(query.to_string().into()), cx)),
        )
    }

    /// Pins the recent search `query`, or unpins it (#1590).
    fn pin_search(index: usize, query: &str, pinned: bool, cx: &mut Context<Self>) -> Button {
        let theme = UiTheme::read(cx).clone();
        let (list, icon, tip) = if pinned {
            ("pinned", LucideIcon::PinOff, t!("pane-search-unpin"))
        } else {
            ("recent", LucideIcon::Pin, t!("pane-search-pin"))
        };
        let query = query.to_string();
        ghost_icon(id!("right-pane.{list}-searches.{index}.pin"), tip.clone())
            .child(muted_icon(icon, 14., &theme))
            .on_click(cx.listener(move |_, _, _, cx| {
                crate::settings::change(cx, |settings| settings.pin_search(&query, !pinned));
                cx.notify();
            }))
            .anchored_tooltip(move |_, cx| text_tooltip(tip.clone(), cx))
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
                row(theme, 2.)
                    .w_full()
                    .child(
                        v_flex()
                            .fill_w()
                            .child(
                                div()
                                    .text(style::UI, theme.colors.foreground, theme)
                                    .child(label.clone()),
                            )
                            .child(div().muted(theme).child(place)),
                    )
                    .child(
                        crate::ui::switch::Switch::new(id!("info.mine.{name}"))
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
        let title = h_flex()
            .w_full()
            .justify_between()
            .child(label_caps(t!("pane-mine-title"), theme))
            .when(count >= 2, |title| {
                title.child(ghost_sm("info.mine.reset", t!("pane-mine-reset")).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.resetting = undos.clone();
                        this.reset_mine.open(window, cx);
                        cx.notify();
                    }),
                ))
            });
        Some(
            col(theme, 1.5)
                .w_full()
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
        Confirm {
            id: "pane.reset-mine".into(),
            title: t!("pane-mine-reset-title"),
            detail: t!("pane-mine-reset-detail", count = self.resetting.len()),
            cancel: t!("chan-no-file-back"),
            action: t!("pane-mine-reset"),
            ..Default::default()
        }
        .show(&self.reset_mine, window, cx)
        .on_ok(move |_, window, cx| {
            let undos = view
                .update(cx, |this, _| std::mem::take(&mut this.resetting))
                .unwrap_or_default();
            for undo in undos {
                undo(cx);
            }
            window.refresh();
            true
        })
    }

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
            .child(muted_icon(
                LucideIcon::StickyNote,
                metrics::ICON_SMALL,
                theme,
            ))
            .child(
                col(theme, 0.5)
                    .fill_w()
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
                            .child(link_sm("info.note", label).h_auto().px_0().on_click(
                                move |_, window, cx| {
                                    crate::user_notes::edit(
                                        key.clone().into(),
                                        name.clone(),
                                        window,
                                        cx,
                                    )
                                },
                            ))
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
        let shown = crate::settings::get(cx)
            .notes_on_composer
            .iter()
            .any(|id| id == channel_id);
        let label = if shown {
            t!("pane-note-composer-hide")
        } else {
            t!("pane-note-composer-show")
        };
        let id = channel_id.to_string();
        link_sm("info.note-composer", label)
            .h_auto()
            .px_0()
            .on_click(move |_, _, cx| {
                crate::settings::change(cx, |settings| {
                    crate::fields::toggle(&mut settings.notes_on_composer, id.clone());
                });
            })
    }

    fn channel_info_about(&self, channel: &ChannelModel, cx: &mut Context<Self>) -> gpui_kit::Div {
        let theme = UiTheme::read(cx).clone();
        let muted = theme.colors.muted_foreground;
        let icon = kind_icon(channel);
        let may_edit = !channel.archived
            && match channel.kind {
                ChannelKind::Public | ChannelKind::Private => channel.rights.edit,
                ChannelKind::Group { .. } => true,
                ChannelKind::Direct { .. } => false,
            };
        // A direct or group message has no name or purpose to edit.
        let may_name = may_edit && icon.is_some();
        // Every action here names this channel: a click can come after the
        // pane moved on to another.
        let edit = |field, cx: &Context<Self>| {
            sends(RightPaneEvent::EditChannel(channel.id.clone(), field), cx)
        };
        let add_text = |id: &'static str, label: SharedString, field, cx: &Context<Self>| {
            let link = link_sm(id, label).px_0().on_click(edit(field, cx));
            div().flex().child(link)
        };
        // Always in view: this is where a channel is renamed and its
        // header and purpose are edited.
        let pencil = |id: &'static str, label: SharedString, field, cx: &Context<Self>| {
            let icon = muted_icon(LucideIcon::Pencil, metrics::ICON_SMALL, &theme);
            div()
                .flex_none()
                .child(ghost_icon(id, label).child(icon).on_click(edit(field, cx)))
        };
        let line = |text: SharedString| div().text(style::META, muted, &theme).child(text);
        let person = match channel.kind {
            ChannelKind::Direct { .. } => channel.person.as_deref(),
            _ => None,
        };
        let title = if let Some(person) = person {
            let avatar = Avatar::new("info.person.avatar")
                .size(AvatarSize::Lg)
                .initials(person.display_name.to_string())
                .aria_label(person.display_name.clone());
            let name = div()
                .truncate()
                .text(style::TITLE, theme.colors.foreground, &theme)
                .child(person.display_name.clone());
            let position = person.position.clone().map(|position| {
                div()
                    .truncate()
                    .text(style::UI, muted, &theme)
                    .child(position)
            });
            row(&theme, 3.)
                .child(style::with_presence(
                    crate::avatars::with_picture(avatar, &person.user_id, cx),
                    40.,
                    style::shown_presence(person.presence, person.tag),
                    theme.colors.background,
                    cx,
                ))
                .child(v_flex().min_w_0().child(name).children(position))
        } else {
            row(&theme, 1.5)
                .group("info-name")
                .text(style::TITLE, theme.colors.foreground, &theme)
                .children(icon.map(|icon| muted_icon(icon, metrics::ICON, &theme)))
                .child(div().min_w_0().child(channel.name.clone()))
                .when(may_name, |row| {
                    let label = t!("pane-rename-channel");
                    row.child(pencil("info-name.edit", label, ChannelField::Name, cx))
                })
        };
        let purpose = match &channel.purpose {
            Some(text) => Some(
                div()
                    .group("info-purpose")
                    .flex()
                    .items_start()
                    .gap(theme.space(1.5))
                    .child(
                        div()
                            .fill_w()
                            .text(style::BODY, theme.colors.foreground, &theme)
                            .child(text.clone()),
                    )
                    .when(may_name, |row| {
                        let label = t!("pane-edit-purpose");
                        row.child(pencil(
                            "info-purpose.edit",
                            label,
                            ChannelField::Purpose,
                            cx,
                        ))
                    }),
            ),
            None => may_name.then(|| {
                let label = t!("pane-add-purpose");
                add_text("info.add-purpose", label, ChannelField::Purpose, cx)
            }),
        };
        let header = match &channel.header {
            Some(text) => {
                let view = cx.weak_entity();
                let open = move |url: &_, _: &mut Window, cx: &mut App| {
                    let url = Clone::clone(url);
                    view.update(cx, |this, cx| this.open_post_link(url, cx))
                        .ok();
                };
                // Rendered, as Mattermost shows it, not its Markdown source.
                let body =
                    crate::links::markdown_body("info.header.body", text, &[], open, None, cx);
                Some(
                    div()
                        .group("info-header")
                        .flex()
                        .items_start()
                        .gap(theme.space(1.5))
                        .child(div().fill_w().text(style::UI, muted, &theme).child(body))
                        .when(may_edit, |row| {
                            let label = t!("pane-edit-header");
                            row.child(pencil("info-header.edit", label, ChannelField::Header, cx))
                        }),
                )
            }
            None => may_edit.then(|| {
                let label = t!("pane-add-header");
                add_text("info.add-header", label, ChannelField::Header, cx)
            }),
        };
        // The end of its address, which Rename channel edits, as the
        // official About area shows it.
        let handle = channel
            .link
            .as_ref()
            .filter(|_| icon.is_some())
            .and_then(|link| link.rsplit('/').next())
            .filter(|handle| !handle.is_empty());
        col(&theme, 2.)
            .child(title)
            .children(purpose)
            .children(header)
            .children(
                handle.map(|handle| line(t!("pane-channel-handle", handle = handle.to_string()))),
            )
            // Who made it and when (#1567), which Mattermost shows only at
            // the very top of the channel's history.
            .children(channel.created.clone().map(line))
            // As in Mattermost, for people who script against the API or
            // report a problem.
            .child(line(t!("pane-channel-id", id = channel.id.to_string())))
    }

    fn channel_info_actions(
        &self,
        channel: &ChannelModel,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        // Every action here names this channel: a click can come after the
        // pane moved on to another.
        let id = channel.id.clone();
        let theme = UiTheme::read(cx).clone();
        let chip = |id: &'static str, text: SharedString, icon: LucideIcon, on: bool| {
            let (variant, color) = if on {
                (ButtonVariant::Secondary, theme.colors.foreground)
            } else {
                (ButtonVariant::Outline, theme.colors.muted_foreground)
            };
            Button::new(id)
                .variant(variant)
                .size(ButtonSize::Sm)
                .gap(theme.space(1.5))
                .child(glyph(icon, metrics::ICON_SMALL, color, &theme))
                .label(text)
        };
        let (favorite, muted) = (channel.favorite, channel.muted);
        let favorite_label = if favorite {
            t!("pane-favorited")
        } else {
            t!("pane-favorite")
        };
        let (mute_label, bell) = if muted {
            (t!("pane-muted"), LucideIcon::BellOff)
        } else {
            (t!("pane-mute"), LucideIcon::Bell)
        };
        let files_label = if channel.files > 0 {
            t!("pane-files-count", count = channel.files)
        } else {
            t!("pane-files")
        };
        let pinned_label = t!("pane-pinned-count", count = channel.pinned);
        let (favorite_id, mute_id) = (id.clone(), id.clone());
        let toggle_favorite = cx.listener(move |this, _, _, cx| {
            this.mutate_info(|channel| channel.favorite = !favorite, cx);
            cx.emit(RightPaneEvent::ToggleFavorite {
                channel: favorite_id.clone(),
                favorite: !favorite,
            });
        });
        let toggle_mute = cx.listener(move |this, _, _, cx| {
            this.mutate_info(|channel| channel.muted = !muted, cx);
            cx.emit(RightPaneEvent::ToggleMute {
                channel: mute_id.clone(),
                muted: !muted,
            });
        });
        let actions = div()
            .flex()
            .flex_wrap()
            .gap(theme.space(2.))
            .child(
                chip("info.favorite", favorite_label, LucideIcon::Star, favorite)
                    .on_click(toggle_favorite),
            )
            .child(chip("info.mute", mute_label, bell, muted).on_click(toggle_mute))
            .child(
                chip("info.pinned", pinned_label, LucideIcon::Pin, false)
                    .on_click(sends(RightPaneEvent::OpenPinned(id.clone()), cx)),
            )
            .child(
                chip("info.files", files_label, LucideIcon::Paperclip, false)
                    .on_click(sends(RightPaneEvent::OpenChannelFiles(id.clone()), cx)),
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
                .on_click(sends(
                    RightPaneEvent::OpenChannelNotifications(id.clone()),
                    cx,
                )),
            )
            .child(
                chip(
                    "info.copy-link",
                    t!("pane-copy-link"),
                    LucideIcon::Link,
                    false,
                )
                .on_click(sends(RightPaneEvent::CopyChannelLink(id), cx)),
            );
        let note = crate::user_notes::offered(cx).then(|| Self::channel_note(channel, &theme, cx));
        let only_for_me = Self::only_for_me(channel, &theme, cx);
        let tasks = Self::channel_tasks(channel, &theme, cx);
        let leave = (kind_icon(channel).is_some() && channel.rights.leave).then(|| {
            let (icon, color) = (LucideIcon::LogOut, theme.colors.destructive);
            let leave = self.leave.clone();
            Button::new("info.leave")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Sm)
                .aria_label(t!("pane-leave-channel"))
                .gap(theme.space(1.5))
                .child(glyph(icon, metrics::ICON_SMALL, color, &theme))
                // On the words, as hovering resets the button's own color.
                .child(div().text_color(color).child(t!("pane-leave")))
                .on_click(move |_, window, cx| leave.open(window, cx))
        });
        // Leaving sits on its own line, away from the toggles.
        col(&theme, 2.)
            .items_start()
            .child(actions)
            .children(note)
            .children(only_for_me)
            .children(tasks)
            .children(leave)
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
                Button::new(id!("info.task.{task:?}"))
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .aria_label(label.clone())
                    .gap(theme.space(1.5))
                    .children(
                        task.icon()
                            .map(|icon| glyph(icon, metrics::ICON_SMALL, color, theme)),
                    )
                    .child(div().text_color(color).child(label))
                    .on_click(sends(RightPaneEvent::ChannelTask(id.clone(), task), cx))
            })
            .collect()
    }

    /// Copies `text` from the channel info and says so on the button of
    /// `key` for some `seconds`.
    fn copy_members(
        &mut self,
        key: SharedString,
        text: String,
        seconds: u64,
        cx: &mut Context<Self>,
    ) {
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
        let wait = std::time::Duration::from_secs(seconds);
        let clear = cx.after(wait, |this, cx| {
            this.members_copied = None;
            cx.notify();
        });
        self.members_copied = Some((key, clear));
        cx.notify();
    }

    fn members_copied_for(&self, key: &SharedString) -> bool {
        matches!(&self.members_copied, Some((copied, _)) if copied == key)
    }

    /// The members of the channel whose info shows.
    fn info_profiles(&self) -> Option<&[UserProfile]> {
        match &self.content {
            Some(RightPaneContent::ChannelInfo(channel)) => Some(&channel.profiles),
            _ => None,
        }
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
        let mut buttons: Vec<Button> = Vec::new();
        // Only a whole list is copied: with some still to load, "all
        // members" below comes first. Each is made on the click, not on
        // every draw.
        if channel.members_loaded {
            let key = channel.id.clone();
            let label = if self.members_copied_for(&key) {
                t!("pane-copied")
            } else {
                t!("pane-copy-list")
            };
            buttons.push(
                ghost_xs("info.members.copy", label)
                    .aria_label(t!("pane-copy-members"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(text) = this.info_profiles().map(member_list) {
                            this.copy_members(key.clone(), text, 2, cx);
                        }
                    })),
            );
            if channel.profiles.len() > 1 {
                let name = list_name(&channel.name);
                let label = t!("pane-save-mention-list-short");
                buttons.push(
                    ghost_xs("info.members.mention-list", label)
                        .aria_label(t!("pane-save-mention-list"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let Some(profiles) = this.info_profiles() else {
                                return;
                            };
                            let ids = profiles.iter().map(|person| person.user_id.clone());
                            cx.emit(RightPaneEvent::SaveMentionList {
                                name: name.clone(),
                                ids: ids.collect(),
                                partial: false,
                            });
                        })),
                );
            }
            let (addresses, missing) = email_list(&channel.profiles);
            if !addresses.is_empty() {
                let key: SharedString = format!("emails:{}", channel.id).into();
                let label = if !self.members_copied_for(&key) {
                    t!("pane-copy-emails")
                } else if missing > 0 {
                    t!("pane-emails-copied-some", missing = missing)
                } else {
                    t!("pane-copied")
                };
                buttons.push(
                    ghost_xs("info.members.copy-emails", label)
                        .aria_label(t!("pane-copy-emails-detail"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some((addresses, _)) = this.info_profiles().map(email_list) {
                                this.copy_members(key.clone(), addresses.join(", "), 3, cx);
                            }
                        })),
                );
            }
        }
        if manageable {
            let (variant, label) = if managing {
                (ButtonVariant::Secondary, t!("pane-manage-done"))
            } else {
                (ButtonVariant::Ghost, t!("pane-manage"))
            };
            let next = (!managing).then(|| channel.id.clone());
            buttons.push(
                ghost_xs("info.members.manage", label)
                    .variant(variant)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.managing_members = next.clone();
                        cx.notify();
                    })),
            );
        }
        if add_members {
            let color = theme.colors.foreground;
            let plus = glyph(LucideIcon::UserPlus, metrics::ICON_SMALL, color, &theme);
            buttons.push(
                Button::new("info.members.add")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Xs)
                    .aria_label(t!("pane-add-members"))
                    .child(row(&theme, 1.).child(plus).child(t!("pane-add")))
                    .on_click(sends(RightPaneEvent::AddMembers(channel.id.clone()), cx)),
            );
        }
        h_flex()
            .justify_between()
            .pb(theme.space(1.))
            .child(label_caps(
                t!("pane-members", count = channel.members),
                &theme,
            ))
            .child(
                row(&theme, 1.)
                    .flex_wrap()
                    .justify_end()
                    .min_w_0()
                    .children(buttons),
            )
    }

    fn channel_info(
        &self,
        channel: &ChannelModel,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let is_channel = !channel.kind.is_direct();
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
        let info_list = list_for(&self.info_state, info_key, total);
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
                    let body = match entry {
                        InfoEntry::ArchivedNote => {
                            let may_unarchive = channel_rc.rights.unarchive;
                            let id = channel_rc.id.clone();
                            div().pb(gap_section).child(archived_note(
                                id,
                                may_unarchive,
                                &theme,
                                cx,
                            ))
                        }
                        InfoEntry::About => div()
                            .pb(gap_section)
                            .child(this.channel_info_about(&channel_rc, cx)),
                        InfoEntry::Actions => div()
                            .when(!direct, |el| el.pb(gap_section))
                            .child(this.channel_info_actions(&channel_rc, cx)),
                        InfoEntry::LocalTimes => {
                            let times = this.local_times(&channel_rc, cx);
                            div().when_some(times, |el, times| el.pb(gap_section).child(times))
                        }
                        InfoEntry::MembersHeader => {
                            div().pb(gap_row).child(this.channel_info_members_header(
                                &channel_rc,
                                managing,
                                manageable,
                                add_members,
                                cx,
                            ))
                        }
                        InfoEntry::MembersFilter => div().pb(gap_row).child(
                            Input::new(&this.member_filter)
                                .aria_label(t!("pane-search-members"))
                                .mb(theme.space(1.)),
                        ),
                        InfoEntry::MembersGuestHint => div()
                            .pb(gap_row)
                            .mb(theme.space(1.))
                            .muted(&theme)
                            .child(t!("pane-guests-only-removable")),
                        InfoEntry::SectionHeading(title) => div()
                            .pt(theme.space(2.))
                            .pb(gap_row)
                            .child(label_caps(title.clone(), &theme)),
                        InfoEntry::Member {
                            profile_ix,
                            admin,
                            roles,
                            removable,
                        } => div().pb(gap_row).child(Self::member_row(
                            &channel_rc.profiles[*profile_ix],
                            &channel_rc.id,
                            *admin,
                            (*roles, *removable),
                            managing,
                            &view,
                            cx,
                        )),
                        InfoEntry::LoadAllMembers => {
                            let label = t!("pane-all-members", count = channel_rc.members);
                            let load = RightPaneEvent::LoadMembers(channel_rc.id.clone());
                            div().pt(gap_row).child(
                                ghost_sm("info.members.all", label).on_click(sends(load, cx)),
                            )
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
            col(theme, 1.5)
                .child(label_caps(t!("pane-local-times"), theme))
                .child(div().flex().flex_wrap().gap(theme.space(1.5)).children(
                    times.into_iter().map(|time| {
                        let color = if time.late {
                            muted
                        } else {
                            theme.colors.foreground
                        };
                        h_flex()
                            .gap(theme.space(1.))
                            .px(theme.space(2.))
                            .py(theme.space(0.5))
                            .rounded(theme.radius.md)
                            .border_1()
                            .border_color(theme.colors.border)
                            .text(style::META, color, theme)
                            .child(glyph(
                                if time.late {
                                    LucideIcon::Moon
                                } else {
                                    LucideIcon::Sun
                                },
                                metrics::ICON_TINY,
                                muted,
                                theme,
                            ))
                            .child(t!(
                                "pane-local-time",
                                time = clock.format(time.minutes),
                                count = time.people
                            ))
                    }),
                ))
                // The hours everyone here is at work (#1803).
                .children(overlap.map(|hours| {
                    h_flex()
                        .gap(theme.space(1.))
                        .text(style::META, muted, theme)
                        .child(glyph(
                            LucideIcon::Briefcase,
                            metrics::ICON_TINY,
                            muted,
                            theme,
                        ))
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
                    block.child(div().text(style::META, muted, theme).child(t!(
                        "pane-local-times-partial",
                        known = known,
                        count = channel.members
                    )))
                }),
        )
    }

    /// The right-click menu of a member the user manages: their admin role
    /// and removing them (#208).
    fn member_items(
        view: &gpui_kit::WeakEntity<Self>,
        channel_id: &SharedString,
        profile: &UserProfile,
        admin: bool,
        (roles, removable): (bool, bool),
    ) -> Vec<MenuItem> {
        let send = |event: RightPaneEvent| {
            let view = view.clone();
            move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
                view.update(cx, |_, cx| cx.emit(event.clone())).ok();
            }
        };
        let role = if admin {
            t!("pane-remove-admin")
        } else {
            t!("pane-make-admin")
        };
        let mut items = Vec::new();
        if roles {
            let click = send(RightPaneEvent::SetChannelAdmin {
                channel_id: channel_id.clone(),
                user_id: profile.user_id.clone(),
                admin: !admin,
            });
            items.push(MenuItem::new("info.member.admin", role).on_click(click));
        }
        if removable {
            let click = send(RightPaneEvent::RemoveMember {
                channel_id: channel_id.clone(),
                user_id: profile.user_id.clone(),
            });
            items.push(
                MenuItem::new("info.member.remove", t!("pane-remove-member"))
                    .destructive()
                    .on_click(click),
            );
        }
        items
    }

    /// One member: avatar with presence, name and handle, opening the
    /// profile card, with an Admin badge for a channel admin. `roles` (a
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
        let theme = UiTheme::read(cx).clone();
        let username = profile.username.clone();
        let (person, card_profile) = (profile.clone(), profile.clone());
        let card_view = view.clone();
        let open_menu = {
            let (view, channel, person) = (view.clone(), channel_id.clone(), profile.clone());
            move |at: gpui_kit::Point<gpui_kit::Pixels>, window: &mut Window, cx: &mut App| {
                let may = (roles, removable);
                let items = Self::member_items(&view, &channel, &person, admin, may);
                let id = format!("member.{}", person.user_id);
                view.update(cx, |this, cx| this.open_menu(id, items, at, window, cx))
                    .ok();
            }
        };
        popover(id!("info.member.{username}.popover"))
            .offset(px(4.))
            .trigger_with(move |_, _, cx| {
                let (from_row, from_button) = (open_menu.clone(), open_menu.clone());
                let has_menu = roles || removable;
                let avatar = Avatar::new(id!("info.member.{}.avatar", person.username))
                    .size(AvatarSize::Sm)
                    .initials(person.display_name.to_string())
                    .aria_label(person.display_name.clone());
                let name = one_line(person.display_name.clone());
                // Their clock, where it differs from the user's, so whom to
                // ask is clear without opening each card (#1713).
                let bot = person.tag == Some(crate::profile::AuthorTag::Bot);
                let clock = person
                    .time_zone
                    .as_ref()
                    .filter(|_| !managing && !bot)
                    .and_then(|zone| {
                        let now = jiff::Timestamp::now();
                        crate::profile::clock_elsewhere(zone, &crate::clock::zone(), now)
                    });
                row(&theme, 3.)
                    .id(id!("info.member.{}", person.username))
                    .when(has_menu, |row| {
                        row.on_mouse_down(
                            gpui_kit::MouseButton::Right,
                            move |event: &gpui_kit::MouseDownEvent, window, cx| {
                                from_row(event.position, window, cx)
                            },
                        )
                    })
                    .h(scaled(&theme, metrics::ROW_HEIGHT + 8.))
                    .px(theme.space(2.))
                    .rounded(theme.radius.md)
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.colors.accent))
                    .child(style::with_presence(
                        crate::avatars::with_picture(avatar, &person.user_id, cx),
                        24.,
                        style::shown_presence(person.presence, person.tag),
                        theme.colors.background,
                        cx,
                    ))
                    .child(name.text(style::UI, theme.colors.foreground, &theme))
                    .children(crate::profile::note_mark(&person.user_id, cx))
                    .child(one_line(format!("@{}", person.username)).muted(&theme))
                    .when(managing && has_menu, |row| {
                        let role = if admin {
                            t!("pane-admin")
                        } else {
                            t!("pane-member")
                        };
                        let chevron =
                            muted_icon(LucideIcon::ChevronDown, metrics::ICON_SMALL, &theme);
                        let button = Button::new(id!("info.member.{}.role", person.username))
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Xs)
                            .flex_shrink_0()
                            .aria_label(role.clone())
                            .child(style::row(&theme, 1.).child(role).child(chevron))
                            .opens_menu()
                            .on_click(move |event: &gpui_kit::ClickEvent, window, cx| {
                                cx.stop_propagation();
                                from_button(event.position(), window, cx);
                            });
                        // The row's own press opens the profile card; the role
                        // button keeps its press to itself.
                        row.child(div().flex_1()).child(
                            div()
                                .flex_shrink_0()
                                .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| {
                                    cx.stop_propagation()
                                })
                                .child(button),
                        )
                    })
                    .when(admin && !(managing && has_menu), |row| {
                        row.child(
                            Badge::new(t!("pane-admin"))
                                .variant(BadgeVariant::Secondary)
                                .flex_shrink_0()
                                .h(theme.space(4.5))
                                .px(theme.space(1.5))
                                .text_size(theme.text(10.)),
                        )
                    })
                    .when_some(clock, |row, (minutes, late)| {
                        let time = crate::settings::ClockFormat::current(cx).format(minutes);
                        let moon = muted_icon(LucideIcon::Moon, metrics::ICON_SMALL, &theme);
                        row.child(div().flex_1()).child(
                            style::row(&theme, 1.)
                                .flex_shrink_0()
                                .muted(&theme)
                                .when(late, |time| time.child(moon))
                                .child(t!("pane-member-local-time", time = time)),
                        )
                    })
                    .into_any_element()
            })
            .content(move |_, _, cx| {
                Self::ask_profile(&card_view, &card_profile, cx);
                let popover = cx.entity();
                // Each action closes the card first.
                let actions = Self::card_actions(&card_view, &card_profile, |run| {
                    let (popover, view) = (popover.clone(), card_view.clone());
                    Box::new(move |window, cx| {
                        popover.update(cx, |state, cx| state.dismiss(window, cx));
                        view.update(cx, |this, cx| run(this, window, cx)).ok();
                    })
                });
                profile_card(&username, &card_profile, actions, cx)
            })
    }

    /// "Reply to a quiet thread?" (#1810).
    fn quiet_thread_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let days = self.quiet_days;
        Confirm {
            id: "pane.quiet".into(),
            title: t!("pane-quiet-title"),
            detail: if days >= 60 {
                t!("pane-quiet-months", count = days / 30)
            } else {
                t!("pane-quiet-days", count = days)
            },
            cancel: t!("chan-no-file-back"),
            action: t!("pane-quiet-send"),
            ..Default::default()
        }
        .ask(&self.quiet_thread, window, cx, |this, window, cx| {
            if let Some(text) = this.held_send.take() {
                this.send_unless_repeated(text, window, cx);
            }
        })
    }

    /// "Leave #design?" with the action named in the button.
    fn leave_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
        let mute = mute_id.map(|channel| {
            cx.listener(move |this, _: &gpui_kit::ClickEvent, window, cx| {
                this.leave.close(window, cx);
                this.mutate_info(|channel| channel.muted = true, cx);
                cx.emit(RightPaneEvent::ToggleMute {
                    channel: channel.clone(),
                    muted: true,
                });
            })
        });
        crate::channel::leave_confirm(&name, private, mute).ask(
            &self.leave,
            window,
            cx,
            |this, _, cx| {
                if let Some(RightPaneContent::ChannelInfo(channel)) = this.content.as_ref() {
                    cx.emit(RightPaneEvent::Leave(channel.id.clone()));
                }
            },
        )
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

/// How long a thread whose last post was at `last_ms` has been quiet,
/// in days, once that is a month or more (#1810).
fn quiet_days(last_ms: i64, now_ms: i64) -> Option<i64> {
    const MONTH_DAYS: i64 = 30;
    let days = (now_ms - last_ms) / 86_400_000;
    (last_ms > 0 && days >= MONTH_DAYS).then_some(days)
}

/// Whether `text` holds every word of `query` (lowercased).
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
        crate::perf::drew(crate::perf::Drawn::Thread);
        pane.update(cx, |this, cx| this.thread_transcript_body(cx))
    }
}

impl RightPaneView {
    pub(crate) fn any_dialog_open(&self, cx: &gpui_kit::App) -> bool {
        self.shared_dialog_open(cx)
            || self.leave.is_open()
            || self.date_dialog.read(cx).is_open()
            || self.between.read(cx).is_open()
            || self.quiet_thread.is_open()
            || self.reset_mine.is_open()
    }

    fn render_dialogs(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        div()
            .children(self.shared_dialogs(window, cx))
            .child(self.leave_dialog(window, cx))
            .child(self.quiet_thread_dialog(window, cx))
            .child(self.reset_mine_dialog(window, cx))
            .child(self.discard_dialog(window, cx))
            .into_any_element()
    }
}

impl Render for RightPaneView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::drew(crate::perf::Drawn::RightPane);
        self.composer_cap = style::composer_cap(window, self.previewing);
        self.watch_burns(cx);
        if std::mem::take(&mut self.clear_list_filter) {
            self.list_filter
                .update(cx, |filter, cx| filter.set_value("", window, cx));
        }
        if let Some(RightPaneContent::Thread(thread)) = &self.content
            && let Some((root, _)) = &self.reply_with
            && thread.root.id == *root
            && self.draft.key() == self.draft_key().as_ref()
            && let Some((_, text)) = self.reply_with.take()
        {
            self.append_to_reply(&text, window, cx);
        }
        if self.focus_reply && matches!(self.content, Some(RightPaneContent::Thread(_))) {
            self.focus_reply = false;
            self.composer
                .update(cx, |composer, cx| composer.focus(window, cx));
        }
        let theme = UiTheme::read(cx).clone();
        let root = v_flex()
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
            // Escape closes find in the thread, or leaves a picked reply for
            // the reply box, before it closes the pane.
            .on_action(cx.listener(|this, _: &CloseRightPane, window, cx| {
                if this.picking.is_some() {
                    this.stop_picking(window, cx);
                } else if this.find.is_some() {
                    this.close_find(window, cx);
                } else if this.selection.is_some() && this.list_focus.is_focused(window) {
                    this.select_row(None, window, cx);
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
            // No border of its own: the split's line, the drawer's edge or
            // the sidebar's line beside it already draws one.
            .bg(theme.colors.background);
        self.watch_sends(cx);
        if let Some(RightPaneContent::Thread(thread)) = &self.content
            && self.menus_gen != self.thread_gen
        {
            self.menus_gen = self.thread_gen;
            let posts: Vec<Post> = std::iter::once(&thread.root)
                .chain(&thread.replies)
                .filter(|post| !post.embeds.is_empty())
                .cloned()
                .collect();
            self.action_menus
                .borrow_mut()
                .sync(&posts, window, cx, |this, choice, cx| {
                    this.run_post_action(choice, cx)
                });
        }
        match self.content.clone() {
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
                .child(div().fill_h().child(self.thread(&thread, window, cx))),
            Some(RightPaneContent::ChannelInfo(channel)) => root
                .child(self.chromed_header(window, t!("pane-channel-info"), None, cx))
                .child(div().fill_h().child(self.channel_info(&channel, cx))),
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
                let (done, mut to_do): (Vec<_>, Vec<_>) = matches
                    .into_iter()
                    .partition(|item| crate::saved_done::done(&item.post.id, cx));
                let done_tab = self.saved_done_tab;
                let counts = (to_do.len(), done.len());
                // Dated ones first, soonest first (#1742); the rest keep
                // their order. Only what is loaded can be ordered.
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
                    .child(self.listing(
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
                    ))
            }
            Some(RightPaneContent::Mentions(posts)) => {
                let (done, to_do): (Vec<_>, Vec<_>) = posts
                    .iter()
                    .cloned()
                    .partition(|item| crate::saved_done::mention_done(&item.post.id, cx));
                let now = crate::channel::now_ms();
                let (later, to_do): (Vec<_>, Vec<_>) = to_do.into_iter().partition(|item| {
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
                } else if !posts.is_empty() {
                    (
                        LucideIcon::CircleCheck,
                        t!("pane-mentions-recent-empty"),
                        t!("pane-mentions-recent-empty-detail"),
                    )
                } else {
                    (
                        LucideIcon::AtSign,
                        t!("pane-mentions-empty"),
                        t!("pane-mentions-empty-detail"),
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
                let view = cx.entity().downgrade();
                let actions = Self::card_actions(&view, &profile, |run| {
                    let view = view.clone();
                    Box::new(move |window, cx| {
                        view.update(cx, |this, cx| run(this, window, cx)).ok();
                    })
                });
                root.child(self.chromed_header(window, t!("pane-profile"), None, cx))
                    .child(div().fill_h().child(profile_pane(
                        &profile,
                        actions.on_message,
                        actions.on_mention,
                        actions.on_add_to_channel,
                        cx,
                    )))
            }
            // Offline, a thread that is not cached never arrives (#163).
            None if self.offline => {
                let (title, text) = crate::offline::pane_empty("thread");
                root.child(self.chromed_header(window, t!("pane-thread"), None, cx))
                    .child(style::centered_empty(LucideIcon::WifiOff, title, text, cx))
            }
            None => {
                let theme = UiTheme::read(cx).clone();
                let body = if self.loading {
                    loading_note(&theme)
                } else if let Some(failed) = self.failed_thread.clone() {
                    Self::thread_failure(failed, cx)
                } else {
                    Self::empty(cx).into_any_element()
                };
                root.child(self.chromed_header(window, t!("pane-thread"), None, cx))
                    .child(body)
            }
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
        .text(style::UI, theme.colors.foreground, theme)
        .child(note)
}

/// The sign of a public or private channel; None for a direct or group
/// message.
pub(crate) fn kind_icon(channel: &ChannelModel) -> Option<LucideIcon> {
    match channel.kind {
        ChannelKind::Public => Some(LucideIcon::Hash),
        ChannelKind::Private => Some(LucideIcon::Lock),
        ChannelKind::Direct { .. } | ChannelKind::Group { .. } => None,
    }
}

/// How a button looks that is filled while `on`, and `off` otherwise.
fn lit(on: bool, off: ButtonVariant) -> ButtonVariant {
    if on { ButtonVariant::Secondary } else { off }
}

/// A select over `choices`, on the first of them.
fn picker<const N: usize>(
    choices: [(&'static str, SharedString); N],
    window: &mut Window,
    cx: &mut App,
) -> gpui_kit::Entity<crate::ui::select::SelectState> {
    cx.new(|cx| {
        let first = choices.first().map(|(id, _)| (*id).into());
        let items = choices.map(|(id, label)| crate::ui::select::SelectItem::new(id, label));
        let mut state = crate::ui::select::SelectState::new(items, window, cx);
        state.set_value(first, window, cx);
        state
    })
}

/// The small capitals over a part of the pane.
fn label_caps(text: SharedString, theme: &UiTheme) -> gpui_kit::Div {
    div()
        .text(style::LABEL, theme.colors.muted_foreground, theme)
        .child(text.to_uppercase())
}

/// The official Channel info's note on an archived channel, with
/// Unarchive for those who may.
fn archived_note(
    channel_id: SharedString,
    may_unarchive: bool,
    theme: &UiTheme,
    cx: &mut Context<RightPaneView>,
) -> impl IntoElement + use<> {
    row(theme, 2.5)
        .px(theme.space(3.))
        .py(theme.space(2.5))
        .rounded(theme.radius.lg)
        .border_1()
        .border_color(theme.colors.border)
        .bg(theme.colors.muted)
        .child(muted_icon(LucideIcon::Archive, metrics::ICON_SMALL, theme))
        .child(
            div()
                .fill_w()
                .text(style::UI, theme.colors.foreground, theme)
                .child(t!("pane-archived")),
        )
        .when(may_unarchive, |note| {
            note.child(
                outline_sm("info.unarchive", t!("chan-unarchive"))
                    .on_click(sends(RightPaneEvent::Unarchive(channel_id.clone()), cx)),
            )
        })
}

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

/// Search results without those from `muted` channels when `hide` is on,
/// and how many that left out.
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

/// A mention list name from a channel's name (#1751): lowercase
/// letters, digits and dashes, as Settings takes them.
fn list_name(channel: &str) -> String {
    let mut name = matty_model::groups::handle_for(&channel.replace(['.', '_'], "-"));
    name.truncate(22);
    match name.trim_end_matches('-') {
        "" => "people".to_string(), // i18n-ignore
        name => name.to_string(),
    }
}

/// The members' e-mail addresses, for a meeting invite (#1712): people
/// only, without the user, and how many of them the server kept the
/// address of.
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

/// "Copy list" in a channel's members (#1562): one person a line, A to Z,
/// as "Ada Lovelace (@ada)", for an invite or meeting notes.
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
    crate::settings::get(cx)
        .waiting_dismissed
        .iter()
        .any(|id| id == root)
}

/// Puts away the "Waiting on" line of the thread `root` (#1619), or shows
/// it again (#1624). Open panes remeasure on the settings change.
pub(crate) fn set_waiting_shown(root: &str, shown: bool, cx: &mut App) {
    crate::settings::change(cx, |settings| {
        if shown {
            settings.show_waiting(root);
        } else {
            settings.dismiss_waiting(root);
        }
    });
}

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
    std::iter::once(&thread.root)
        .chain(&thread.replies)
        .skip_while(|reply| reply.id != post)
        .skip(1)
        .find(|reply| reply.status == PostStatus::Sent)
        .map(|reply| reply.id.clone())
}

/// The frame of an item in a list, over a hairline.
fn listed_item(theme: &UiTheme) -> gpui_kit::Div {
    div()
        .pb(theme.space(2.))
        .mb(theme.space(2.))
        .border_b(style::hairline())
        .border_color(theme.colors.border)
}

/// Who wrote in `thread`, first post first: people, not integrations or
/// system messages.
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
                MenuItem::new(id!("saved.due.{name}"), label)
                    .description(SharedString::from(crate::clock::day_and_date(date)))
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
    fn a_mention_lists_name_comes_from_the_channels() {
        use super::list_name;
        assert_eq!(list_name("_Release.notes__2026 "), "release-notes-2026");
        assert_eq!(
            list_name("customer-success-team-emea"),
            "customer-success-team"
        );
        assert_eq!(list_name("設計"), "people");
    }

    #[test]
    fn the_member_list_is_one_person_a_line() {
        let person = |username: &str, display_name: &str| UserProfile {
            user_id: username.into(),
            username: username.into(),
            display_name: display_name.into(),
            presence: Presence::Online,
            ..Default::default()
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
            user_id: name.into(),
            username: name.into(),
            display_name: name.into(),
            presence: Presence::Online,
            email: email.map(Into::into),
            ..Default::default()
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
    use crate::attachments::AttachmentStatus;
    use crate::attachments::UploadSource;
    use gpui_kit::{TestAppContext, VisualTestContext};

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
            id: id.to_string().into(),
            author: "Ada".into(),
            kind: crate::channel::PostKind::Regular,
            time: 600,
            day: "Today".into(),
            body: format!("Reply {id}").into(),
            status: PostStatus::Sent,
            root_id: "root".into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_threads_files_come_newest_first_without_failed_posts() {
        let file = |name: &str| crate::attachments::PostFile {
            id: name.to_string().into(),
            name: name.to_string().into(),
            size: 1,
            ..Default::default()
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

    /// A followed thread with every reply loaded.
    fn following(replies: Vec<Post>) -> ThreadModel {
        ThreadModel {
            channel_id: "c-town".into(),
            channel_name: "town".into(),
            root: post("root"),
            following: true,
            reply_count: replies.len(),
            replies,
            ..Default::default()
        }
    }

    /// The thread with replies `r{from}` to `r{to - 1}` of 500 loaded.
    fn thread(replies: std::ops::Range<usize>, older: bool, failed: bool) -> ThreadModel {
        ThreadModel {
            root: Post {
                root_id: SharedString::default(),
                ..post("root")
            },
            replies: replies.map(|i| post(&format!("r{i}"))).collect(),
            reply_count: 500,
            older,
            failed_older: failed,
            ..Default::default()
        }
    }

    /// A member's menu names the channel its info showed when the menu
    /// opened: chosen after the pane moved on to another channel, Remove
    /// and Make admin still act on that one.
    #[gpui_kit::test]
    fn a_member_menu_acts_on_the_channel_it_opened_on(cx: &mut TestAppContext) {
        use gpui_kit::test::TestQueryExt as _;
        let (view, events, cx) = pane(cx);
        let info = |id: &str| {
            let mut channel = crate::preview::channel("general").unwrap();
            channel.id = id.into();
            channel
        };
        let person = info("town").profiles[0].clone();
        let draw = |cx: &mut VisualTestContext| {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.run_until_parked();
        };
        view.update_in(cx, |pane, window, cx| {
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
        });
        draw(cx);
        // The pane moves on to another channel before the user chooses.
        view.update(cx, |pane, cx| {
            pane.set_content(Some(RightPaneContent::ChannelInfo(info("general"))), cx)
        });
        draw(cx);
        let remove = cx.update(|window, _| window.find_by_label("Remove from channel").bounds());
        cx.simulate_click(remove.center(), Default::default());
        draw(cx);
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
        cx: &mut TestAppContext,
    ) -> (
        Entity<RightPaneView>,
        Rc<RefCell<Vec<RightPaneEvent>>>,
        &mut VisualTestContext,
    ) {
        let (view, cx) = open(cx);
        let events = cx.update(|_, cx| {
            crate::surface::heard(&view, cx, |event: &RightPaneEvent| Some(event.clone()))
        });
        (view, events, cx)
    }

    fn open(cx: &mut TestAppContext) -> (Entity<RightPaneView>, &mut VisualTestContext) {
        cx.update(crate::init_for_tests);
        cx.add_window_view(|window, cx| RightPaneView::new("me", window, cx))
    }

    fn draw(cx: &mut VisualTestContext) {
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    /// Shows `model` in the pane, in the first frame it has.
    fn show(view: &Entity<RightPaneView>, model: ThreadModel, cx: &mut VisualTestContext) {
        view.update(cx, |pane, cx| pane.set_thread(model, cx));
        draw(cx);
    }

    fn focus_composer(view: &Entity<RightPaneView>, cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            let composer = view.read(cx).composer.clone();
            composer.update(cx, |composer, cx| composer.focus(window, cx));
        });
    }

    /// The preview's thread under post `index` of #general.
    fn preview_thread(index: usize) -> ThreadModel {
        let posts = crate::preview::channel("general").unwrap().posts;
        crate::preview::thread("general", &posts[index].id).unwrap()
    }

    #[gpui_kit::test]
    fn saved_bulk_actions_respect_both_channel_and_text(cx: &mut TestAppContext) {
        let (view, events, cx) = pane(cx);
        let posts = vec![
            listed("design", "plan-a"),
            listed("design", "notes"),
            listed("general", "plan-b"),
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
        draw(cx);
        view.update_in(cx, |pane, window, cx| {
            pane.list_filter
                .update(cx, |input, cx| input.set_value("plan", window, cx));
            pane.copy_checklist(cx);
            pane.clear_done(cx);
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
    fn a_listing_draws_with_its_authors_presence(cx: &mut TestAppContext) {
        let (view, _, cx) = pane(cx);
        view.update(cx, |pane, cx| {
            pane.set_profiles(
                vec![UserProfile {
                    user_id: "ada".into(),
                    username: "ada".into(),
                    display_name: "Ada".into(),
                    presence: Presence::Online,
                    ..Default::default()
                }],
                cx,
            );
            pane.set_content(
                Some(RightPaneContent::Saved(vec![listed("town", "s1")])),
                cx,
            );
        });
        draw(cx);
        assert_eq!(
            view.read_with(cx, |pane, _| pane
                .author_of("ada")
                .and_then(|(presence, _)| presence)),
            Some(Presence::Online)
        );
    }

    /// A search for "lunch" that found `results`.
    fn found(results: &[&str], searching: bool, this_computer: bool) -> SearchModel {
        SearchModel {
            files: Vec::new(),
            query: "lunch".into(),
            results: results.iter().map(|id| listed("town", id)).collect(),
            searching,
            this_computer,
            more: false,
            loading_more: false,
            all_teams: None,
            muted: Default::default(),
            channel_names: Default::default(),
            channel_handles: Default::default(),
        }
    }

    /// #2118: the server's results take the place of this computer's under
    /// the reader: the post at the top of the pane, the filters and what was
    /// typed since stay. A new search starts over.
    #[gpui_kit::test]
    fn the_servers_results_come_in_without_moving_the_reader(cx: &mut TestAppContext) {
        let (view, _, cx) = pane(cx);
        cx.simulate_resize(gpui_kit::size(px(400.), px(300.)));
        let set = |model: SearchModel, cx: &mut VisualTestContext| {
            view.update_in(cx, |pane, window, cx| pane.set_search(model, window, cx));
            draw(cx);
        };
        let top = |cx: &mut VisualTestContext| {
            view.read_with(cx, |pane, _| {
                let top = pane.listing_state.borrow().1.logical_scroll_top();
                let id = pane.listing_ids.borrow().get(top.item_ix).cloned();
                (id.unwrap_or_default().to_string(), top.offset_in_item)
            })
        };
        let cached = ["p8", "p7", "p6", "p5", "p4", "p3", "p2", "p1"];
        set(found(&[], true, false), cx);
        set(found(&cached, true, false), cx);
        assert!(cx.debug_bounds("right-pane.search.searching").is_some());
        assert!(
            cx.debug_bounds("right-pane.search.this-computer").is_none(),
            "the server is still to answer"
        );
        view.update_in(cx, |pane, window, cx| {
            pane.filters_open = true;
            pane.search
                .update(cx, |input, cx| input.set_value("lunch today", window, cx));
            let list = pane.listing_state.borrow().1.clone();
            list.scroll_to(gpui_kit::ListOffset {
                item_ix: 3,
                offset_in_item: px(5.),
            });
        });
        draw(cx);
        assert_eq!(top(cx), ("p5".into(), px(5.)));
        // Two the server alone had, and one it does not count.
        let served = [
            "p9", "p8", "p7", "p6b", "p6", "p5", "p4", "p2", "p1", "p0", "o9", "o8",
        ];
        set(found(&served, false, false), cx);
        assert_eq!(top(cx), ("p5".into(), px(5.)));
        assert!(cx.debug_bounds("right-pane.search.searching").is_none());
        view.read_with(cx, |pane, cx| {
            assert!(pane.filters_open);
            assert_eq!(pane.search.read(cx).value(), "lunch today");
        });
        // The same search again is a new one, from its top.
        set(found(&[], true, false), cx);
        set(found(&served[..9], true, false), cx);
        assert_eq!(top(cx), ("p9".into(), px(0.)));
        // A reader at the top stays there, on the newest.
        set(found(&cached, true, false), cx);
        set(found(&served, false, false), cx);
        assert_eq!(top(cx), ("p9".into(), px(0.)));
    }

    /// #2118: matches from this computer alone say so, also while offline
    /// before the server's silence is certain, and a search opened from
    /// Back has the answer that came meanwhile.
    #[gpui_kit::test]
    fn results_from_this_computer_alone_say_so(cx: &mut TestAppContext) {
        let (view, _, cx) = pane(cx);
        let note = "right-pane.search.this-computer";
        let set = |model: SearchModel, cx: &mut VisualTestContext| {
            view.update_in(cx, |pane, window, cx| pane.answer_search(model, window, cx));
            draw(cx);
        };
        view.update_in(cx, |pane, window, cx| {
            pane.set_search(found(&[], true, false), window, cx)
        });
        set(found(&["p1"], false, true), cx);
        assert!(cx.debug_bounds(note).is_some());
        set(found(&["p1"], true, false), cx);
        assert!(cx.debug_bounds(note).is_none());
        view.update(cx, |pane, cx| pane.set_offline(true, cx));
        draw(cx);
        assert!(cx.debug_bounds(note).is_some());

        view.update_in(cx, |pane, window, cx| {
            pane.open_listed_thread("root".into(), cx);
            pane.set_thread(thread(0..2, false, false), cx);
            pane.answer_search(found(&["p2", "p1"], false, false), window, cx);
            pane.go_back(cx);
        });
        view.read_with(cx, |pane, _| {
            let Some(RightPaneContent::Search(model)) = pane.content() else {
                panic!("back to the search");
            };
            assert!(!model.searching && model.results.len() == 2);
        });
    }

    /// A thread too short to fill the pane sits at its bottom, its last
    /// reply right above the reply box, from the first frame; a long one
    /// opens at its newest reply, as before.
    #[gpui_kit::test]
    fn a_short_thread_sits_above_the_reply_box(cx: &mut TestAppContext) {
        let (view, _, cx) = pane(cx);
        cx.simulate_resize(gpui_kit::size(gpui_kit::px(400.), gpui_kit::px(800.)));
        let reply_box = |cx: &mut VisualTestContext| {
            cx.update(|window, _| {
                use gpui_kit::test::TestQueryExt as _;
                window.find_all_by_label("Message")[0].bounds()
            })
        };
        for (replies, last) in [(0..2, "thread.r1"), (0..60, "thread.r59")] {
            view.update(cx, |pane, cx| {
                pane.set_thread(thread(replies.clone(), false, false), cx)
            });
            // The first frame the thread shows in.
            draw(cx);
            let row = cx.debug_bounds(last).expect("the last reply is drawn");
            let gap = reply_box(cx).top() - row.bottom();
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
        let (view, _, cx) = pane(cx);
        cx.simulate_resize(gpui_kit::size(gpui_kit::px(400.), gpui_kit::px(800.)));
        let unread = |root: &str| ThreadModel {
            root: post(root),
            new_from: Some("r10".into()),
            ..thread(0..60, false, false)
        };
        let drawn = |cx: &mut gpui_kit::VisualTestContext| {
            (
                cx.debug_bounds("thread.r10").is_some(),
                cx.debug_bounds("thread.r59").is_some(),
            )
        };
        show(&view, unread("a"), cx);
        assert_eq!(drawn(cx), (true, false), "at the line");
        show(&view, unread("a"), cx);
        assert_eq!(drawn(cx), (true, false), "published again");
        // The server's first page starts below what the cache had.
        let page = ThreadModel {
            new_from: Some("r10".into()),
            root: post("a"),
            ..thread(5..60, true, false)
        };
        show(&view, page, cx);
        assert_eq!(drawn(cx), (true, false), "cut to a page");
        let alone = ThreadModel {
            replies: Vec::new(),
            new_from: None,
            ..unread("b")
        };
        show(&view, alone, cx);
        show(&view, unread("b"), cx);
        assert_eq!(drawn(cx), (true, false), "after its root");
        cx.update(|_, cx| crate::settings::change(cx, |settings| settings.open_at_newest = true));
        show(&view, unread("c"), cx);
        assert_eq!(drawn(cx), (false, true), "at the newest");
    }

    /// #620, #680: a thread post shows the channel's hover toolbar, and
    /// its add-reaction button opens the full emoji picker.
    #[gpui_kit::test]
    fn a_thread_post_can_be_reacted_to_from_its_hover_toolbar(cx: &mut TestAppContext) {
        let (view, _, cx) = pane(cx);
        show(&view, thread(0..2, false, false), cx);
        let listed =
            |pane: &RightPaneView, cx: &gpui_kit::App| pane.picker.read(cx).visible_count();
        assert_eq!(view.read_with(cx, listed), 0, "filled as it opens");
        let row = cx.debug_bounds("thread.r1").expect("the reply is drawn");
        cx.simulate_mouse_move(row.center(), None, Default::default());
        draw(cx);
        let react = cx
            .debug_bounds("thread.r1.react")
            .expect("hovering shows the add-reaction button");
        cx.simulate_click(react.center(), Default::default());
        assert!(view.read_with(cx, |pane, _| pane.picker_open));
        assert!(view.read_with(cx, listed) > 1_000, "every emoji");
    }

    /// The thread's avatar and name open the author's profile card, as in
    /// the channel (#118, #212): a click pins it, resting on the name opens
    /// it, and the card asks for the person's attributes.
    #[gpui_kit::test]
    fn a_thread_avatar_opens_the_authors_profile_card(cx: &mut TestAppContext) {
        let (view, events, cx) = pane(cx);
        let ada = crate::preview::profiles().remove(0);
        let mut model = thread(0..1, false, false);
        model.root.author = ada.display_name.clone();
        model.root.author_id = ada.user_id.clone();
        model.people = vec![ada.clone()];
        show(&view, model, cx);
        // The popover's trigger is gpuicn's button: found by the id it gives
        // the card's, with a card count of zero.
        let trigger = |cx: &mut VisualTestContext, slot: &str| {
            use gpui_kit::test::TestWindowExt as _;
            let id = gpui_kit::ElementId::NamedChild(
                std::sync::Arc::new(id!("thread.root.{slot}.0")),
                "trigger".into(),
            );
            cx.update(|window, _| window.find(id).bounds())
        };
        let with_presence = style::presence_name(&ada.display_name, ada.presence);
        let open_cards = |cx: &mut VisualTestContext| {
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
        let avatar = trigger(cx, "avatar");
        let name = trigger(cx, "author");
        assert_eq!(open_cards(cx), 0, "no card before the pointer comes");
        cx.simulate_click(avatar.center(), Default::default());
        draw(cx);
        cx.run_until_parked();
        // Asked for on every frame the card draws without them, as the
        // channel asks; the window dedupes the request.
        assert!(
            !events.borrow().is_empty()
                && events.borrow().iter().all(
                    |event| matches!(event, RightPaneEvent::Post(PostEvent::ProfileShown(id)) if *id == ada.user_id)
                ),
            "a click on the avatar opens the card, which asks for the attributes: {:?}",
            events.borrow()
        );
        assert_eq!(open_cards(cx), 1, "the click pins the avatar's card");
        events.borrow_mut().clear();
        cx.simulate_mouse_move(name.center(), None, Default::default());
        // gpuicn opens a hover popover after a rest of half a second.
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        draw(cx);
        assert!(
            events.borrow().iter().any(
                |event| matches!(event, RightPaneEvent::Post(PostEvent::ProfileShown(id)) if *id == ada.user_id)
            ),
            "resting on the name opens the card too"
        );
        assert_eq!(open_cards(cx), 2, "the avatar's stays pinned");
        // Someone unknown keeps a plain avatar: no card to open.
        assert!(view.read_with(cx, |pane, _| pane.profile_of("nobody").is_none()));
    }

    /// #2225: a thread opened from the Threads view has no open channel's
    /// people behind it; its avatars show its own people's presence.
    #[gpui_kit::test]
    fn a_thread_shows_presence_without_an_open_channel(cx: &mut TestAppContext) {
        let (view, _, cx) = pane(cx);
        let mut ada = crate::preview::profiles().remove(0);
        ada.presence = Presence::Away;
        let mut model = thread(0..1, false, false);
        model.root.author = ada.display_name.clone();
        model.root.author_id = ada.user_id.clone();
        model.people = vec![ada.clone()];
        show(&view, model, cx);
        view.read_with(cx, |pane, _| {
            assert!(pane.profiles.is_empty(), "no channel is open");
            assert_eq!(
                pane.author_of(&ada.user_id)
                    .and_then(|(presence, _)| presence),
                Some(Presence::Away)
            );
        });
    }

    /// #2223: the reply box's `@` suggestions show each person's picture,
    /// as the channel's do, and never the user themselves.
    #[gpui_kit::test]
    fn suggestions_have_pictures(cx: &mut TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;
        let (view, _, cx) = pane(cx);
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
        draw(cx);
        cx.simulate_input("@");
        cx.run_until_parked();
        draw(cx);
        let picture = |cx: &mut VisualTestContext, username: &str| {
            let id = gpui_kit::ElementId::Name(format!("suggest.{username}").into());
            cx.update(|window, _| window.find_all(id).len())
        };
        assert_eq!(picture(cx, &people[0].username), 1);
        assert_eq!(picture(cx, &people[1].username), 0, "not the user");
        cx.update(|_, cx| {
            let id = crate::surface::suggested_id(view.downgrade());
            assert_eq!(
                id(&people[0].username, cx).as_ref(),
                Some(&people[0].user_id)
            );
        });
    }

    /// #620: a reaction a reply doesn't have yet shows at once and is
    /// sent. Before, only an emoji already on the reply could be added.
    #[gpui_kit::test]
    fn a_new_reaction_on_a_reply_shows_and_is_sent(cx: &mut TestAppContext) {
        let (view, events, cx) = pane(cx);
        view.update(cx, |pane, cx| {
            pane.set_thread(thread(0..2, false, false), cx);
            pane.toggle_reaction("r1".into(), "👍".into(), cx);
        });
        let reactions = view.read_with(cx, |pane, _| {
            pane.shown_post("r1")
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
            [RightPaneEvent::Post(PostEvent::ToggleReaction {
                post: "r1".into(),
                emoji: "👍".into()
            })]
        );
    }

    /// A reaction in a thread counts toward the user's most used emoji, as
    /// one in the channel does.
    #[gpui_kit::test]
    fn a_reaction_in_a_thread_counts_as_a_pick(cx: &mut TestAppContext) {
        cx.update(|cx| crate::settings::SettingsStore::init(None, cx));
        let (view, _, cx) = pane(cx);
        view.update(cx, |pane, cx| {
            pane.set_thread(thread(0..2, false, false), cx);
            pane.toggle_reaction("r1".into(), "🎉".into(), cx);
            assert_eq!(crate::emoji::frequent(cx), ["tada"]);
        });
    }

    /// #163: offline, a reaction or an edit to a sent reply is refused
    /// before the thread changes, and older replies wait for the
    /// connection instead of a spinner that never ends.
    #[gpui_kit::test]
    fn offline_the_thread_refuses_server_actions_and_waits(cx: &mut TestAppContext) {
        let (view, events, cx) = pane(cx);
        view.update(cx, |pane, cx| {
            pane.set_offline(true, cx);
            pane.set_thread(thread(0..3, true, false), cx);
        });
        draw(cx);
        view.update_in(cx, |pane, window, cx| {
            pane.toggle_reaction("r1".into(), "👍".into(), cx);
            pane.toggle_follow(cx);
            pane.ask_delete("r2".into(), window, cx);
            assert_eq!(pane.deleting, None);
        });
        assert_eq!(
            *events.borrow(),
            [
                RightPaneEvent::Post(PostEvent::Offline("add reaction")),
                RightPaneEvent::Post(PostEvent::Offline("follow thread")),
                RightPaneEvent::Post(PostEvent::Offline("delete")),
            ],
            "no page of older replies was asked for"
        );
        assert!(view.read_with(cx, |pane, _| !pane.loading_older));

        // Back online, the older page is asked for.
        events.borrow_mut().clear();
        view.update(cx, |pane, cx| pane.set_offline(false, cx));
        draw(cx);
        assert_eq!(
            *events.borrow(),
            [RightPaneEvent::LoadOlderReplies("root".into())]
        );
    }

    /// A link to a reply further up than the loaded ones asks for older
    /// pages until the reply comes, then goes to it.
    #[gpui_kit::test]
    fn a_jump_to_a_reply_not_loaded_asks_for_older_ones(cx: &mut TestAppContext) {
        let (view, events, cx) = pane(cx);
        view.update(cx, |pane, cx| {
            pane.set_thread(thread(40..50, true, false), cx);
            pane.jump_to("root".into(), "r5".into(), cx);
        });
        let asked = [RightPaneEvent::LoadOlderReplies("root".into())];
        assert_eq!(*events.borrow(), asked);
        events.borrow_mut().clear();
        view.update(cx, |pane, cx| {
            pane.set_thread(thread(20..50, true, false), cx)
        });
        assert_eq!(*events.borrow(), asked, "not in that page: the next one");
        view.update(cx, |pane, cx| {
            pane.set_thread(thread(0..50, false, false), cx);
            assert_eq!(pane.pending_jump, None);
            assert_eq!(pane.permalink.as_deref(), Some("r5"));
        });
    }

    /// A thread that did not load says so and is asked for again.
    #[gpui_kit::test]
    fn a_thread_that_did_not_load_offers_retry(cx: &mut TestAppContext) {
        let (view, events, cx) = pane(cx);
        view.update(cx, |pane, cx| {
            pane.set_content(None, cx);
            pane.thread_failed("root".into(), cx);
        });
        draw(cx);
        let retry = |cx: &mut VisualTestContext| cx.debug_bounds("right-pane.thread.retry");
        let button = retry(cx).expect("Retry shows");
        cx.simulate_click(button.center(), Default::default());
        draw(cx);
        assert_eq!(
            *events.borrow(),
            [RightPaneEvent::RetryThread("root".into())]
        );
        assert!(retry(cx).is_none(), "it is loading");

        view.update(cx, |pane, cx| {
            pane.set_thread(thread(0..2, false, false), cx)
        });
        view.update(cx, |pane, cx| pane.thread_failed("root".into(), cx));
        draw(cx);
        assert!(retry(cx).is_none(), "the thread on screen stays");
    }

    /// #122, with S1's measurement: a 500-reply thread opens on its newest
    /// 50, and the 450 older ones go in above without moving the reply the
    /// reader is looking at.
    #[gpui_kit::test]
    fn an_older_page_goes_in_without_moving_the_reader(cx: &mut TestAppContext) {
        let (view, events, cx) = pane(cx);
        show(&view, thread(450..500, true, false), cx);
        // Opened at the newest reply, far from the oldest loaded one.
        assert!(events.borrow().is_empty(), "{:?}", events.borrow());

        let list = view.read_with(cx, |pane, _| pane.list.clone());
        list.update(cx, |list, cx| list.scroll_to_item(THREAD_HEAD + 20, cx));
        draw(cx);
        let before = list.read_with(cx, |list, _| list.logical_scroll_top());
        assert_eq!(before.item_ix, THREAD_HEAD + 20);

        show(&view, thread(0..500, false, false), cx);
        let after = list.read_with(cx, |list, _| list.logical_scroll_top());
        assert_eq!(after.item_ix, before.item_ix + 450);
        assert_eq!(after.offset_in_item, before.offset_in_item);
        let shown = view.read_with(cx, |pane, _| match &pane.content {
            Some(RightPaneContent::Thread(thread)) => {
                thread.replies[after.item_ix - THREAD_HEAD].id.clone()
            }
            _ => SharedString::default(),
        });
        assert_eq!(shown.as_ref(), "r470", "the same reply is at the top");
        assert_eq!(list.read_with(cx, |list, _| list.item_count()), 503);
    }

    /// Scrolled up, a reader keeps their place, to the pixel, as the pane
    /// changes width and every reply wraps anew, and as a reply comes in.
    #[gpui_kit::test]
    fn a_new_width_or_reply_does_not_move_the_reader(cx: &mut TestAppContext) {
        let (view, _, cx) = pane(cx);
        let long = |replies: usize| {
            let mut model = thread(0..replies, false, false);
            for reply in &mut model.replies {
                reply.body = "word ".repeat(60).into();
            }
            model
        };
        let row = |cx: &mut VisualTestContext| cx.debug_bounds("thread.r20").expect("r20 is drawn");
        cx.simulate_resize(gpui_kit::size(px(800.), px(800.)));
        show(&view, long(60), cx);
        let list = view.read_with(cx, |pane, _| pane.list.clone());
        let top =
            |cx: &mut VisualTestContext| list.read_with(cx, |list, _| list.logical_scroll_top());
        let place = gpui_kit::ListOffset {
            item_ix: THREAD_HEAD + 20,
            offset_in_item: px(12.),
        };
        list.update(cx, |list, cx| list.scroll_to_offset(place, cx));
        // The transcript is a cached view; a real scroll asks for its frame.
        cx.update(|window, _| window.refresh());
        draw(cx);
        let wide = row(cx);

        cx.simulate_resize(gpui_kit::size(px(400.), px(800.)));
        draw(cx);
        let narrow = row(cx);
        assert!(narrow.size.height > wide.size.height, "the reply wraps");
        assert_eq!(top(cx), place);

        show(&view, long(61), cx);
        let rows = list.read_with(cx, |list, _| list.item_count());
        assert_eq!(rows, THREAD_HEAD + 61);
        assert_eq!((top(cx), row(cx)), (place, narrow));
    }

    /// #141: a notification's click opens the thread before sync has
    /// sent it; once it arrives the pane scrolls to the reply and tints it.
    #[gpui_kit::test]
    fn a_jump_waits_for_its_thread_and_tints_the_reply(cx: &mut TestAppContext) {
        let (view, _, cx) = pane(cx);
        view.update(cx, |pane, cx| {
            pane.set_content(None, cx);
            pane.jump_to("root".into(), "r10".into(), cx);
        });
        draw(cx);
        assert_eq!(view.read_with(cx, |pane, _| pane.permalink.clone()), None);

        // Another thread does not take the jump.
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
        });
        assert_eq!(view.read_with(cx, |pane, _| pane.permalink.clone()), None);

        view.update(cx, |pane, cx| {
            pane.set_content(None, cx);
            pane.jump_to("root".into(), "r10".into(), cx);
            pane.set_thread(thread(0..200, false, false), cx);
        });
        draw(cx);
        assert_eq!(
            view.read_with(cx, |pane, _| pane.permalink.clone()),
            Some("r10".into())
        );
        let list = view.read_with(cx, |pane, _| pane.list.clone());
        let top = list.read_with(cx, |list, _| list.logical_scroll_top());
        assert_eq!(top.item_ix, THREAD_HEAD + 10);
    }

    /// Reaching the oldest loaded reply asks once for the page before it;
    /// a failed page offers Retry instead of asking again.
    #[gpui_kit::test]
    fn the_oldest_reply_asks_for_the_page_before_it(cx: &mut TestAppContext) {
        let (view, events, cx) = pane(cx);
        show(&view, thread(498..500, true, false), cx);
        draw(cx);
        let asked = |events: &[RightPaneEvent]| {
            events
                .iter()
                .filter(|event| matches!(event, RightPaneEvent::LoadOlderReplies(root) if root == "root"))
                .count()
        };
        assert_eq!(asked(&events.borrow()), 1);
        assert!(view.read_with(cx, |pane, _| pane.loading_older));
        assert!(cx.debug_bounds("right-pane.older").is_some());

        show(&view, thread(498..500, true, true), cx);
        assert_eq!(asked(&events.borrow()), 1, "a failed page waits for Retry");
        let retry = cx
            .debug_bounds("right-pane.older.retry")
            .expect("Retry shows");
        cx.simulate_click(retry.center(), Default::default());
        draw(cx);
        assert_eq!(asked(&events.borrow()), 2);

        show(&view, thread(0..500, false, false), cx);
        assert_eq!(
            asked(&events.borrow()),
            2,
            "at the root: nothing more to ask"
        );
        assert!(cx.debug_bounds("right-pane.older").is_none());
    }

    /// #107: single keys act on the selected thread row as in the channel.
    #[gpui_kit::test]
    fn single_keys_act_on_the_selected_reply(cx: &mut TestAppContext) {
        let thread = following(vec![Post {
            mine: true,
            ..post("r1")
        }]);
        let (view, cx) = open(cx);
        let events = cx.update(|_, cx| {
            crate::surface::heard(&view, cx, |event: &RightPaneEvent| match event {
                RightPaneEvent::SetPinned { .. }
                | RightPaneEvent::SetSaved { .. }
                | RightPaneEvent::Post(PostEvent::MarkUnread(_)) => Some(event.clone()),
                _ => None,
            })
        });
        let key = |k: &'static str| gpui_kit::Keystroke::parse(k).unwrap();
        view.update_in(cx, |view, window, cx| {
            view.set_content(Some(RightPaneContent::Thread(Rc::new(thread))), cx);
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
        });
        let events = events.borrow();
        assert!(
            matches!(&events[0], RightPaneEvent::SetPinned { post, pinned: true } if post == "r1")
        );
        assert!(
            matches!(&events[1], RightPaneEvent::SetSaved { post, saved: true } if post == "r1")
        );
        assert!(
            matches!(&events[2], RightPaneEvent::Post(PostEvent::MarkUnread(post)) if post == "root")
        );
        assert_eq!(events.len(), 3);
    }

    /// The user's own root is edited and deleted from its thread too, and
    /// deleting it says how many replies go with it. Shift+U reads up to a
    /// reply, as the menu's key says.
    #[gpui_kit::test]
    fn the_root_is_the_users_to_change_in_its_thread(cx: &mut TestAppContext) {
        let (view, events, cx) = pane(cx);
        let key = |k: &'static str| gpui_kit::Keystroke::parse(k).unwrap();
        view.update_in(cx, |view, window, cx| {
            let mut model = thread(0..3, false, false);
            model.root.mine = true;
            view.set_content(Some(RightPaneContent::Thread(Rc::new(model))), cx);
            assert!(view.selection_key(&key("shift-u"), Some(THREAD_HEAD), window, cx));
            assert!(view.selection_key(&key("e"), Some(0), window, cx));
            assert!(view.editing.is_some());
            view.save_edit("Changed.".into(), window, cx);
            assert!(view.shown_post("root").unwrap().edited);
            assert!(view.selection_key(&key("delete"), Some(0), window, cx));
            assert_eq!(view.deleting.as_deref(), Some("root"));
            view.discard("root".into(), cx);
            assert!(view.shown_post("root").is_some(), "sync drops it");
        });
        draw(cx);
        let events = events.borrow();
        let has = |wanted: RightPaneEvent| events.contains(&wanted);
        assert!(has(RightPaneEvent::Post(PostEvent::MarkUnread(
            "r1".into()
        ))));
        assert!(has(RightPaneEvent::Post(PostEvent::Delete("root".into()))));
        assert!(has(RightPaneEvent::Post(PostEvent::SaveEdit {
            post: "root".into(),
            text: "Changed.".into(),
            file_ids: None,
            uploads: Vec::new(),
        })));
    }

    /// #117, #118: the user's sent reply is edited in place, marked
    /// edited, and emptying it asks to delete it for everyone.
    #[gpui_kit::test]
    fn a_sent_reply_is_edited_or_deleted(cx: &mut TestAppContext) {
        let mine = Post {
            mine: true,
            body: "Shipping today.".into(),
            ..post("r1")
        };
        let thread = ThreadModel {
            root: Post {
                mine: true,
                ..post("root")
            },
            ..following(vec![mine])
        };
        let (view, cx) = open(cx);
        let events = cx.update(|_, cx| {
            crate::surface::heard(&view, cx, |event: &RightPaneEvent| match event {
                RightPaneEvent::Post(PostEvent::SaveEdit { .. })
                | RightPaneEvent::Post(PostEvent::Delete(_))
                | RightPaneEvent::Post(PostEvent::Discard(_)) => Some(event.clone()),
                _ => None,
            })
        });
        view.update_in(cx, |view, window, cx| {
            view.set_content(Some(RightPaneContent::Thread(Rc::new(thread))), cx);
            // Their own root is theirs to edit here too.
            view.start_edit("root".into(), window, cx);
            assert!(view.editing.is_some());
            view.cancel_edit(window, cx);
            view.start_edit("r1".into(), window, cx);
            assert!(view.editing.is_some());
            view.save_edit("Shipping tomorrow.".into(), window, cx);
            let reply = view.shown_post("r1").unwrap();
            assert_eq!(reply.body.as_ref(), "Shipping tomorrow.");
            assert!(reply.edited);

            view.start_edit("r1".into(), window, cx);
            view.save_edit("  ".into(), window, cx);
            assert!(view.editing.is_none());
            assert_eq!(view.deleting.as_deref(), Some("r1"));
            let id = view.deleting.take().unwrap();
            view.discard(id, cx);
            assert!(view.shown_post("r1").is_none());
        });
        let events = events.borrow();
        assert!(
            matches!(&events[0], RightPaneEvent::Post(PostEvent::SaveEdit { post, .. }) if post == "r1")
        );
        assert!(
            matches!(&events[1], RightPaneEvent::Post(PostEvent::Delete(post)) if post == "r1")
        );
        assert_eq!(events.len(), 2);
    }

    /// The edit box adds files to a sent reply: their uploads report to the
    /// pane by id, and the save sends them with the reply's own files.
    #[gpui_kit::test]
    fn an_edit_adds_files_to_a_reply(cx: &mut TestAppContext) {
        let mine = Post {
            mine: true,
            body: "Slides attached.".into(),
            files: vec![crate::attachments::PostFile {
                id: "f1".into(),
                name: "slides.pdf".into(),
                size: 10,
                ..Default::default()
            }],
            ..post("r1")
        };
        let thread = following(vec![mine]);
        let (view, cx) = open(cx);
        let events = cx.update(|_, cx| {
            crate::surface::heard(&view, cx, |event: &RightPaneEvent| match event {
                RightPaneEvent::Post(PostEvent::SaveEdit { .. }) => Some(event.clone()),
                _ => None,
            })
        });
        let id = view.update_in(cx, |view, window, cx| {
            view.set_content(Some(RightPaneContent::Thread(Rc::new(thread))), cx);
            view.start_edit("r1".into(), window, cx);
            view.add_edit_sources(
                vec![UploadSource::Path(std::path::PathBuf::from(
                    "/tmp/notes.txt",
                ))],
                cx,
            );
            let id = view.editing.as_ref().unwrap().added.uploads()[0].id.clone();
            assert!(id.starts_with(UPLOAD_PREFIX));
            view.set_upload_status(&id, AttachmentStatus::Ready, window, cx);
            view.save_edit("Slides attached.".into(), window, cx);
            assert!(view.editing.is_none());
            assert_eq!(view.shown_post("r1").unwrap().files.len(), 2);
            id
        });
        assert_eq!(
            *events.borrow(),
            [RightPaneEvent::Post(PostEvent::SaveEdit {
                post: "r1".into(),
                text: "Slides attached.".into(),
                file_ids: Some(vec!["f1".to_owned()]),
                uploads: vec![id],
            })]
        );
    }

    /// #195: a reply queued while offline is edited in place or discarded
    /// from the thread, as in the channel, and sync hears of both.
    #[gpui_kit::test]
    fn a_queued_reply_can_be_edited_or_discarded(cx: &mut TestAppContext) {
        let waiting = |id: &str, body: &str| Post {
            mine: true,
            status: PostStatus::Pending,
            body: body.to_owned().into(),
            // Grouped under the reply before it, which is also the user's.
            continues: true,
            ..post(id)
        };
        let thread = following(vec![
            Post {
                continues: false,
                ..waiting("me:1", "First.")
            },
            waiting("me:2", "Pushing the fix now."),
        ]);
        let (view, cx) = open(cx);
        let events = cx.update(|_, cx| {
            crate::surface::heard(&view, cx, |event: &RightPaneEvent| match event {
                RightPaneEvent::Post(PostEvent::SaveEdit { .. })
                | RightPaneEvent::Post(PostEvent::Discard(_)) => Some(event.clone()),
                _ => None,
            })
        });
        let body = |view: &RightPaneView, id: &str| {
            view.shown_post(id)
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
        view.update_in(cx, |view, window, cx| {
            view.set_content(Some(RightPaneContent::Thread(Rc::new(thread))), cx);
            // Online, it is on its way: no menu items, no editor.
            view.set_away(false, cx);
            let reply = view.shown_post("me:2").unwrap().clone();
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
            view.ask_delete("me:1".into(), window, cx);
            assert_eq!(view.deleting.as_deref(), Some("me:1"));
            let id = view.deleting.take().unwrap();
            view.discard(id, cx);
            assert_eq!(body(view, "me:1"), None);
            assert!(!view.shown_post("me:2").unwrap().continues);
        });
        // The thread draws with the queued reply in it.
        cx.run_until_parked();
        assert_eq!(
            *events.borrow(),
            [
                RightPaneEvent::Post(PostEvent::SaveEdit {
                    post: "me:2".into(),
                    text: "Pushing the fix tonight.".into(),
                    file_ids: None,
                    uploads: vec![],
                }),
                RightPaneEvent::Post(PostEvent::Discard("me:1".into())),
            ]
        );
    }

    /// #114: each thread keeps its own reply draft; switching threads saves
    /// the one left and restores the one opened, and replying clears it.
    #[gpui_kit::test]
    fn a_threads_reply_draft_survives_switching_threads(cx: &mut TestAppContext) {
        use crate::composer_draft::SAVE_PAUSE;
        let thread = |index| RightPaneContent::Thread(Rc::new(preview_thread(index)));
        let (first, second) = (thread(0), thread(1));
        let (pane, cx) = open(cx);
        let saves = cx.update(|_, cx| {
            crate::surface::heard(&pane, cx, |event: &RightPaneEvent| match event {
                RightPaneEvent::Post(PostEvent::SaveDraft(save)) => {
                    Some((save.key.root_id.to_string(), save.text.to_string()))
                }
                _ => None,
            })
        });
        let show = |content: &RightPaneContent, cx: &mut VisualTestContext| {
            let content = content.clone();
            pane.update(cx, |pane, cx| pane.set_content(Some(content), cx));
            cx.run_until_parked();
        };
        let text = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| pane.read(cx).composer.read(cx).value(cx).to_string())
        };
        let root = |content: &RightPaneContent| match content {
            RightPaneContent::Thread(thread) => thread.root.id.to_string(),
            _ => unreachable!(),
        };

        show(&first, cx);
        focus_composer(&pane, cx);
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

        pane.update_in(cx, |pane, window, cx| {
            let text = pane.composer.read(cx).value(cx);
            pane.send(text, window, cx);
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
    fn a_reply_drafts_link_is_previewed_once_and_can_be_removed(cx: &mut TestAppContext) {
        use crate::draft_link::PAUSE;
        let thread = RightPaneContent::Thread(Rc::new(preview_thread(0)));
        let (pane, cx) = open(cx);
        let events = cx.update(|_, cx| {
            crate::surface::heard(&pane, cx, |event: &RightPaneEvent| match event {
                RightPaneEvent::Post(PostEvent::PreviewLink(_)) | RightPaneEvent::Reply { .. } => {
                    Some(event.clone())
                }
                _ => None,
            })
        });
        pane.update(cx, |pane, cx| pane.set_content(Some(thread), cx));
        focus_composer(&pane, cx);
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
            [RightPaneEvent::Post(PostEvent::PreviewLink(url.into()))],
            "one ask for the link"
        );

        let card = crate::embeds::LinkCard {
            url: url.into(),
            site_name: "GitHub".into(),
            title: "karyalabs/matty".into(),
            description: SharedString::default(),
            image: None,
        };
        let shown = pane.update(cx, |pane, cx| {
            pane.set_link_preview(url, Some(card), cx);
            pane.link
                .preview("thread.link-preview".into(), cx, |_, _, _| {}, |_, _, _| {})
                .is_some()
        });
        assert!(shown, "the card shows above the reply composer");

        pane.update_in(cx, |pane, window, cx| {
            pane.link.remove();
            let text = pane.composer.read(cx).value(cx);
            pane.send(text, window, cx);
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
    fn a_reply_can_also_go_to_the_channel_once(cx: &mut TestAppContext) {
        let model = preview_thread(0);
        let name = model.channel_name.clone();
        let thread = RightPaneContent::Thread(Rc::new(model));
        let (pane, cx) = open(cx);
        let sent = cx.update(|_, cx| {
            crate::surface::heard(&pane, cx, |event: &RightPaneEvent| match event {
                RightPaneEvent::Reply { to_channel, .. } => Some(to_channel.clone()),
                _ => None,
            })
        });
        pane.update(cx, |pane, cx| pane.set_content(Some(thread), cx));
        focus_composer(&pane, cx);
        cx.run_until_parked();
        for (to_channel, text) in [(true, "Shipped it"), (false, "Thanks all")] {
            cx.simulate_input(text);
            pane.update_in(cx, |pane, window, cx| {
                pane.to_channel_next = to_channel;
                let text = pane.composer.read(cx).value(cx);
                pane.send(text, window, cx);
            });
            cx.run_until_parked();
        }
        assert_eq!(*sent.borrow(), [Some(name), None]);
    }

    /// What is typed in the reply box, sent with Enter.
    fn reply(view: &Entity<RightPaneView>, text: &str, cx: &mut VisualTestContext) {
        focus_composer(view, cx);
        cx.simulate_input(text);
        view.update_in(cx, |pane, window, cx| {
            let text = pane.composer.read(cx).value(cx);
            pane.send(text, window, cx);
        });
        cx.run_until_parked();
    }

    fn replies(events: &Rc<RefCell<Vec<RightPaneEvent>>>) -> Vec<String> {
        let events = events.borrow();
        let sent = events.iter().filter_map(|event| match event {
            RightPaneEvent::Reply { text, .. } | RightPaneEvent::Schedule { text, .. } => {
                Some(text.to_string())
            }
            _ => None,
        });
        sent.collect()
    }

    /// A reply longer than the server takes stays in the reply box, sent or
    /// scheduled.
    #[gpui_kit::test]
    fn a_reply_too_long_stays_in_the_box(cx: &mut TestAppContext) {
        let (view, events, cx) = pane(cx);
        let mut model = thread(0..1, false, false);
        model.max_post_size = Some(10);
        show(&view, model, cx);
        reply(&view, "eleven here", cx);
        view.update_in(cx, |pane, window, cx| {
            pane.schedule(4_000_000_000_000, window, cx)
        });
        cx.run_until_parked();
        assert!(replies(&events).is_empty());
        let left = view.read_with(cx, |pane, cx| pane.composer.read(cx).value(cx));
        assert_eq!(left.as_ref(), "eleven here");
    }

    /// #2035: a link to a private message asks before it goes into another
    /// channel's thread, as in the channel.
    #[gpui_kit::test]
    fn a_reply_with_a_private_link_asks_first(cx: &mut TestAppContext) {
        use gpui_kit::test::TestQueryExt as _;
        let (view, events, cx) = pane(cx);
        cx.update(|_, cx| {
            let (channel, name) = ("secret".to_string(), "Secret Garden".to_string());
            crate::channel::remember_private_link("p9", channel, name, cx)
        });
        let mut model = thread(0..1, false, false);
        model.channel_id = "town".into();
        show(&view, model, cx);
        let text = "see https://chat.example.com/team/pl/p9";
        reply(&view, text, cx);
        assert!(replies(&events).is_empty(), "it asks first");
        draw(cx);
        let send = cx.update(|window, _| window.find_by_label("Send anyway").bounds());
        cx.simulate_click(send.center(), Default::default());
        cx.run_until_parked();
        assert_eq!(replies(&events), [text]);
    }

    /// #1853: a mention a letter off a member's name asks before the reply
    /// goes, as in the channel, and Use @… sends it with the name fixed.
    #[gpui_kit::test]
    fn a_reply_with_a_mistyped_mention_asks_first(cx: &mut TestAppContext) {
        use gpui_kit::test::TestQueryExt as _;
        let (view, events, cx) = pane(cx);
        cx.update(|_, cx| {
            let names = vec!["ada.lovelace".to_string(), "bob".into()];
            cx.default_global::<crate::channel::MemberNames>()
                .0
                .insert("town".into(), names);
        });
        let mut model = thread(0..1, false, false);
        model.channel_id = "town".into();
        show(&view, model, cx);
        for (button, sent) in [
            ("Use @ada.lovelace", "thanks @ada.lovelace"),
            ("Send as written", "thanks @ada.lovlace"),
        ] {
            let before = replies(&events).len();
            reply(&view, "thanks @ada.lovlace", cx);
            assert_eq!(replies(&events).len(), before, "it asks first");
            draw(cx);
            let button = cx.update(|window, _| window.find_by_label(button).bounds());
            cx.simulate_click(button.center(), Default::default());
            cx.run_until_parked();
            assert_eq!(replies(&events)[before..], [sent]);
        }
        reply(&view, "thanks @bob", cx);
        assert_eq!(replies(&events).len(), 3, "a right name just goes");
    }

    /// #1718: "Collapse previews" for a channel holds in its threads, and
    /// one opened there stays open.
    #[gpui_kit::test]
    fn a_threads_previews_follow_its_channel(cx: &mut TestAppContext) {
        let (view, _, cx) = pane(cx);
        cx.update(|_, cx| {
            crate::settings::change(cx, |settings| {
                settings.previews_collapsed_in = vec!["town".into()]
            })
        });
        let mut model = thread(0..1, false, false);
        model.channel_id = "town".into();
        show(&view, model, cx);
        view.update(cx, |pane, cx| {
            pane.collapse_post_previews("r0".into(), false, cx)
        });
        let settings = cx.update(|_, cx| crate::settings::get(cx).clone());
        assert!(!settings.previews_collapsed("r0", Some("town")));
        assert!(settings.previews_collapsed("root", Some("town")));
    }

    /// Schedule, Remind me and Links cover the thread, so its new replies
    /// wait unread.
    #[gpui_kit::test]
    fn every_dialog_over_a_thread_covers_it(cx: &mut TestAppContext) {
        type Open = fn(&RightPaneView, &mut Window, &mut App);
        let opens: [Open; 3] = [
            |pane, window, cx| {
                let dialog = &pane.schedule_dialog;
                dialog.update(cx, |dialog, cx| dialog.open(None, None, window, cx))
            },
            |pane, window, cx| {
                let dialog = &pane.remind_dialog;
                dialog.update(cx, |dialog, cx| dialog.open(None, None, window, cx))
            },
            |pane, window, cx| {
                pane.links_dialog.update(cx, |dialog, cx| {
                    dialog.open(Vec::new(), t!("chan-links-placeholder"), window, cx)
                })
            },
        ];
        let (_, cx) = open(cx);
        for open in opens {
            cx.update(|window, cx| {
                let pane = cx.new(|cx| RightPaneView::new("me", window, cx));
                assert!(!pane.read(cx).any_dialog_open(cx));
                pane.update(cx, |pane, cx| open(pane, window, cx));
                assert!(pane.read(cx).any_dialog_open(cx));
            });
        }
    }

    /// Two people with one name each keep their own dot.
    #[gpui_kit::test]
    fn people_with_the_same_name_keep_their_own_presence(cx: &mut TestAppContext) {
        let (view, _, cx) = pane(cx);
        let ada = |id: &str, presence| UserProfile {
            user_id: id.to_string().into(),
            username: id.to_string().into(),
            display_name: "Ada Lovelace".into(),
            presence,
            ..Default::default()
        };
        let mut model = thread(0..1, false, false);
        model.people = vec![ada("ada1", Presence::Online), ada("ada2", Presence::Away)];
        show(&view, model, cx);
        view.read_with(cx, |pane, _| {
            let presence = |id: &str| pane.author_of(id).and_then(|(presence, _)| presence);
            assert_eq!(presence("ada1"), Some(Presence::Online));
            assert_eq!(presence("ada2"), Some(Presence::Away));
        });
    }

    /// "Only for me" lists every choice made for one channel, and turning
    /// each off undoes it (#1820).
    #[gpui_kit::test]
    fn only_for_me_has_every_choice(cx: &mut TestAppContext) {
        cx.update(crate::init_for_tests);
        cx.update(|cx| {
            crate::settings::change(cx, |settings| {
                settings.set_opens_at("town", Some(true));
                let compact = crate::settings::MessageDisplay::Compact;
                settings.set_display_in("town", Some(compact));
                settings.set_channel_words("town", "launch, tea");
                settings.set_header_watch("town", true);
                settings.set_join_watch("town", true);
            });
            assert_eq!(channels_with_own_choices(cx), ["town"]);
            let choices = own_choices("town", cx);
            let names: Vec<_> = choices.iter().map(|choice| choice.name).collect();
            assert_eq!(
                names,
                [
                    "opens-at",
                    "display",
                    "own-keywords",
                    "header-watch",
                    "join-watch"
                ]
            );
            for choice in choices {
                (choice.undo)(cx);
            }
            assert!(own_choices("town", cx).is_empty());
        });
    }

    /// "No bots", turned on in Search, holds in Recent mentions at once.
    #[gpui_kit::test]
    fn no_bots_in_search_holds_in_mentions(cx: &mut TestAppContext) {
        let (view, _, cx) = pane(cx);
        let mut bot = listed("town", "b1");
        bot.post.tag = Some(crate::profile::AuthorTag::Bot);
        let posts = [listed("town", "p1"), bot];
        let shown = |cx: &mut VisualTestContext| {
            view.read_with(cx, |pane, cx| pane.filtered_mentions(&posts, cx).0.len())
        };
        assert_eq!(shown(cx), 2);
        cx.update(|_, cx| crate::settings::change(cx, |settings| settings.search_no_bots = true));
        assert_eq!(shown(cx), 1);
    }

    /// Copying a second thing right after the first shows "Copied" for its
    /// whole time.
    #[gpui_kit::test]
    fn the_last_copy_says_copied_for_its_whole_time(cx: &mut TestAppContext) {
        let (view, _, cx) = pane(cx);
        let second = |millis| std::time::Duration::from_millis(millis);
        view.update(cx, |pane, cx| {
            pane.copy_members("list".into(), "Ada".into(), 2, cx)
        });
        cx.executor().advance_clock(second(1500));
        view.update(cx, |pane, cx| {
            pane.copy_members("emails".into(), "ada@example.com".into(), 3, cx)
        });
        cx.executor().advance_clock(second(1000));
        cx.run_until_parked();
        assert!(view.read_with(cx, |pane, _| pane.members_copied.is_some()));
        cx.executor().advance_clock(second(2500));
        cx.run_until_parked();
        assert!(view.read_with(cx, |pane, _| pane.members_copied.is_none()));
    }

    /// What is copied from an earlier version leads to the message itself.
    #[gpui_kit::test]
    fn an_earlier_version_copies_the_messages_own_id(cx: &mut TestAppContext) {
        let (view, _, cx) = pane(cx);
        let versions = vec![listed("town", "now"), listed("town", "archived")];
        let earlier = versions[1].post.clone();
        view.update_in(cx, |pane, window, cx| {
            pane.set_content(Some(RightPaneContent::EditHistory(versions)), cx);
            let place = pane.menu_place(&earlier, cx);
            let commands = post_menu::commands(&cx.entity().downgrade(), &earlier, &place, cx);
            let copy = commands
                .iter()
                .find(|command| command.id.ends_with("copy-id"))
                .expect("a row to copy the ID");
            let run = copy.run.clone();
            window.defer(cx, move |window, cx| run(window, cx));
        });
        cx.run_until_parked();
        let copied = cx.update(|_, cx| cx.read_from_clipboard()).unwrap();
        assert_eq!(copied.text().as_deref(), Some("now"));
    }

    /// Words typed over a channel's files don't hide a thread's.
    #[gpui_kit::test]
    fn a_threads_files_ignore_the_channels_filter(cx: &mut TestAppContext) {
        use gpui_kit::test::TestQueryExt as _;
        let (view, _, cx) = pane(cx);
        let mut model = thread(0..1, false, false);
        model.replies[0].files = vec![crate::attachments::PostFile {
            id: "f1".into(),
            name: "roadmap.pdf".into(),
            ..Default::default()
        }];
        view.update_in(cx, |pane, _, cx| {
            let files = RightPaneContent::ChannelFiles {
                channel_name: "town".into(),
                direct: false,
                files: Some(thread_files(&model)),
            };
            pane.set_content(Some(files), cx);
        });
        draw(cx);
        view.update_in(cx, |pane, window, cx| {
            pane.list_filter
                .update(cx, |filter, cx| filter.set_value("budget", window, cx));
            pane.set_thread(model, cx);
            pane.show_thread_files(Some("root".into()), cx);
        });
        draw(cx);
        draw(cx);
        let jumps = cx.update(|window, _| window.find_all_by_label("Jump").len());
        assert_eq!(jumps, 1, "the thread's file shows");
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
    fn a_button_in_the_thread_runs_its_action(cx: &mut TestAppContext) {
        let (view, events, cx) = pane(cx);
        view.update(cx, |pane, cx| {
            let mut thread = thread(0..0, false, false);
            thread.replies = vec![interactive_reply()];
            pane.set_thread(thread, cx);
        });
        draw(cx);
        draw(cx);
        let press = |cx: &mut VisualTestContext| {
            let bounds = cx
                .debug_bounds("post-action-go")
                .expect("the thread draws the button");
            cx.simulate_click(bounds.center(), Default::default());
        };
        press(cx);
        assert_eq!(
            *events.borrow(),
            [RightPaneEvent::Post(PostEvent::PostAction(
                crate::interactive::ActionChoice {
                    post_id: "r1".into(),
                    action_id: "go".into(),
                    selected: None,
                    cookie: "k1".into(),
                }
            ))]
        );
        events.borrow_mut().clear();
        view.update(cx, |pane, cx| pane.set_offline(true, cx));
        draw(cx);
        press(cx);
        assert_eq!(
            *events.borrow(),
            [RightPaneEvent::Post(PostEvent::Offline("run action"))]
        );
    }

    /// #211: dismissing an ephemeral reply drops it here and tells the
    /// window.
    #[gpui_kit::test]
    fn an_ephemeral_reply_can_be_dismissed(cx: &mut TestAppContext) {
        let (view, events, cx) = pane(cx);
        view.update(cx, |pane, cx| {
            let mut thread = thread(0..1, false, false);
            thread.replies.push(Post {
                status: PostStatus::Ephemeral,
                ..post("e1")
            });
            pane.set_thread(thread, cx);
            pane.discard("e1".into(), cx);
        });
        draw(cx);
        let replies = view.read_with(cx, |pane, _| match pane.content() {
            Some(RightPaneContent::Thread(thread)) => thread.replies.len(),
            _ => 0,
        });
        assert_eq!(replies, 1);
        assert_eq!(
            *events.borrow(),
            [RightPaneEvent::Post(PostEvent::DismissEphemeral(
                "e1".into()
            ))]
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

    /// Message `id` as a listing shows it, in `channel`.
    fn listed(channel: &str, id: &str) -> ListedPost {
        ListedPost {
            channel_id: channel.to_string().into(),
            channel_name: channel.to_string().into(),
            plain_name: SharedString::default(),
            post: post(id),
        }
    }

    #[test]
    fn one_per_thread_keeps_the_first_of_each() {
        let listed = |id: &str, root: &str| {
            let mut item = listed("town", id);
            item.post.root_id = root.to_string().into();
            item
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
        let results = ["alerts", "town", "alerts"].map(|channel| listed(channel, "p"));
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
