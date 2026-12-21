//! The channel sidebar: the view model sync fills and the view that draws it
//! (DESIGN.md §4). Categories collapse, unread rows are stronger, mentions
//! are `primary` pills, muted rows fade, and direct messages show presence.

use crate::timed_mute::MuteFor;
use gpui_icons::{LucideIcon, lucide};
use gpui_kit::base::ElementExt as _;
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    div, px,
};
pub use matty_model::choices::ColorTag;
pub use matty_model::presence::Presence;
use matty_model::rights::DEFAULT_CHANNEL;
pub use matty_model::sections::{CategoryKind, Sorting};
use matty_sync::Command;

use crate::menu_commands;
use crate::style::{
    self, Palette, TypeStyleExt as _, glyph, id, metrics, outline_sm, primary_sm, scaled,
};
use crate::t;
use crate::ui::{
    avatar::{Avatar, AvatarSize},
    badge::{Badge, BadgeVariant},
    button::{Button, ButtonSize, ButtonVariant, style_button},
    collapsible::collapsible_trigger,
    item::Reveal,
    menu::{Menu, MenuItem, MenuState},
    scroll_area::RowsInView,
    sidebar::{Sidebar, SidebarItem, SidebarItemSize, sidebar_menu_action, sidebar_menu_skeleton},
    sortable::{Sortable, SortableGroup, SortableMove, SortableRow, move_group},
    theme::{UiTheme, transition_value},
    toggle::{Toggle, ToggleSize},
};

/// The hover group of a category header: its + and options show while
/// the pointer is over it or keyboard focus is on it.
const SECTION_GROUP: &str = "sidebar-section";

/// Section names: sentence case, 12px Medium (spec §2.4).
const SECTION: style::TypeStyle = style::TypeStyle {
    size: 12.,
    line: 16.,
    weight: gpui_kit::FontWeight::MEDIUM,
};

/// "· 2 unread" after a collapsed section's name, and the unread pill.
const SECTION_NOTE: style::TypeStyle = style::TypeStyle {
    size: 11.5,
    line: 16.,
    weight: gpui_kit::FontWeight::NORMAL,
};

/// An unread row's place in the tree's scrolling content, in px from its
/// top, in the last frame, in view or not: what the "N unread below" pill
/// counts.
#[derive(Clone, Debug)]
struct PaintedRow {
    top: f32,
    bottom: f32,
}

/// What the pill points at: how many unread rows are out of view that way
/// and the nearest one's place.
#[derive(Clone, Copy, Debug, PartialEq)]
struct OutOfView {
    count: usize,
    /// The content offset to scroll to so the nearest such row shows.
    target: f32,
}

/// What a sidebar row points at, which decides its icon.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ChannelKind {
    #[default]
    Public,
    Private,
    Direct {
        presence: Presence,
    },
    Group {
        members: usize,
    },
}

impl ChannelKind {
    /// A direct or group message, named by its people rather than `#name`.
    pub fn is_direct(&self) -> bool {
        matches!(self, Self::Direct { .. } | Self::Group { .. })
    }
}

/// One row in a category.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelRow {
    pub id: SharedString,
    pub name: SharedString,
    pub kind: ChannelKind,
    pub unread: bool,
    /// How many messages are unread, shown in place of the dot when the
    /// user asks for it (#1879).
    pub unread_count: usize,
    pub mentions: usize,
    /// In a muted channel, those of `mentions` that only `@channel`, `@all`
    /// or `@here` made: the app icon's badge leaves them out unless the
    /// user counts them.
    pub wide_mentions: usize,
    /// One of the mentions is in an urgent message: the count turns red,
    /// as the official client's does.
    pub urgent: bool,
    pub muted: bool,
    /// A direct message's other person, whose picture the row shows.
    pub person: Option<SharedString>,
    /// A direct message's other person's username, so the quick switcher
    /// finds the row by it whatever the name format shows (#156); for a
    /// channel, its URL name, which `~` mentions use.
    pub handle: Option<SharedString>,
    /// A direct message's other person's custom status: its emoji after
    /// the name (#221), its text in the emoji's tooltip (#681).
    pub status: Option<crate::custom_status::StatusLine>,
    /// A favorite shown in Unreads, away from the Favorites category.
    pub favorite: bool,
    /// A direct message's other person is a bot or a guest: the quick
    /// switcher tags the row, as the official one does.
    pub tag: Option<crate::profile::AuthorTag>,
    /// A direct message's other person was deactivated: the row shows an
    /// archive box instead of their picture, as Mattermost's does.
    pub deactivated: bool,
    /// Shared with other servers: the row shows two linked circles in place
    /// of `#` or the lock, as Mattermost's does.
    pub shared: bool,
    /// The row's own name, when `name` is one the user gave it for
    /// themselves (#1591).
    pub real_name: Option<SharedString>,
    /// The color the user tagged the row with for themselves (#1598).
    pub color: Option<ColorTag>,
    /// When the channel last saw a message (Unix ms), shown at the row's
    /// end when the user asks for it (#1699); 0 when unknown.
    pub active_at: i64,
    /// A direct message's person's job title, which the switcher finds
    /// them by (#1709).
    pub position: Option<SharedString>,
    /// A channel's purpose, which the switcher also finds it by (#1762).
    pub purpose: Option<SharedString>,
}

/// When `millis` was, as short as a row's end allows (#1699): "now",
/// "5m", "3h" within a day, the weekday within a week, then the date.
/// `None` when unknown.
pub(crate) fn short_ago(millis: i64, now: &jiff::Zoned) -> Option<SharedString> {
    if millis <= 0 {
        return None;
    }
    let at = jiff::Timestamp::from_millisecond(millis).ok()?;
    let seconds = (now.timestamp().as_second() - at.as_second()).max(0);
    if seconds < 60 {
        return Some(t!("sidebar-ago-now"));
    }
    if seconds < 60 * 60 {
        return Some(t!("sidebar-ago-minutes", count = seconds / 60));
    }
    if seconds < 24 * 60 * 60 {
        return Some(t!("sidebar-ago-hours", count = seconds / (60 * 60)));
    }
    let then = at.to_zoned(now.time_zone().clone());
    let days = now
        .date()
        .since(then.date())
        .map(|span| span.get_days())
        .unwrap_or_default();
    Some(if days < 7 {
        then.strftime("%a").to_string().into()
    } else if then.year() == now.year() {
        crate::clock::short_date(then.date()).into()
    } else {
        then.strftime("%b %Y").to_string().into()
    })
}

/// How a color tag shows on a sidebar row: a dot after its name (#1598).
pub trait TagLook {
    fn label(self) -> SharedString;
    fn color(self) -> gpui_kit::Hsla;
    /// The dot itself, for the row and the menu.
    fn dot(self, theme: &UiTheme) -> gpui_kit::Div;
}

impl TagLook for ColorTag {
    fn label(self) -> SharedString {
        match self {
            Self::Red => t!("sidebar-tag-red"),
            Self::Orange => t!("sidebar-tag-orange"),
            Self::Yellow => t!("sidebar-tag-yellow"),
            Self::Green => t!("sidebar-tag-green"),
            Self::Blue => t!("sidebar-tag-blue"),
            Self::Purple => t!("sidebar-tag-purple"),
        }
    }

    fn color(self) -> gpui_kit::Hsla {
        gpui_kit::rgb(self.rgb()).into()
    }

    fn dot(self, theme: &UiTheme) -> gpui_kit::Div {
        div()
            .flex_none()
            .size(scaled(theme, 8.))
            .rounded_full()
            .bg(self.color())
    }
}

/// Gives each row the color tag the user picked for it, if any.
pub(crate) fn tag_rows(model: &mut SidebarModel, tags: &std::collections::HashMap<String, String>) {
    for row in model.rows_mut() {
        row.color = tags
            .get(row.id.as_ref())
            .and_then(|name| ColorTag::from_name(name));
    }
}

/// Shows each row under the name the user gave it, if any, keeping its own
/// in `real_name`; again on the same model only changes what changed.
pub(crate) fn name_rows(
    model: &mut SidebarModel,
    aliases: &std::collections::HashMap<String, SharedString>,
) {
    for row in model.rows_mut() {
        if let Some(real) = row.real_name.take() {
            row.name = real;
        }
        if let Some(alias) = aliases.get(row.id.as_ref()) {
            row.real_name = Some(std::mem::replace(&mut row.name, alias.clone()));
        }
    }
}

impl ChannelRow {
    /// Its name as everyone knows it, whatever the user calls it.
    pub fn own_name(&self) -> &SharedString {
        self.real_name.as_ref().unwrap_or(&self.name)
    }

    /// All it goes by, lowercased: its name, its own one and its handle.
    pub fn names(&self) -> Vec<String> {
        let names = [
            Some(&self.name),
            self.real_name.as_ref(),
            self.handle.as_ref(),
        ];
        let names = names.into_iter().flatten();
        names.map(|name| name.to_lowercase()).collect()
    }

    /// Nothing in it is left to read.
    fn clear(&mut self) {
        self.unread = false;
        self.unread_count = 0;
        self.mentions = 0;
    }

    pub fn new(
        id: impl Into<SharedString>,
        name: impl Into<SharedString>,
        kind: ChannelKind,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            kind,
            ..Self::default()
        }
    }

    /// The direct message's other person, by user id.
    pub fn person(mut self, user_id: impl Into<SharedString>) -> Self {
        self.person = Some(user_id.into());
        self
    }

    /// The other person's custom status.
    pub fn status(mut self, status: crate::custom_status::StatusLine) -> Self {
        self.status = Some(status);
        self
    }

    /// The direct message's other person's username.
    pub fn handle(mut self, username: impl Into<SharedString>) -> Self {
        self.handle = Some(username.into());
        self
    }

    pub fn unread(mut self) -> Self {
        self.unread = true;
        self
    }

    pub fn mentions(mut self, count: usize) -> Self {
        self.mentions = count;
        self.unread |= count > 0;
        self
    }

    pub fn muted(mut self) -> Self {
        self.muted = true;
        self
    }
}

/// A server-side category (Favorites, Channels, Direct messages, custom).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Category {
    pub id: SharedString,
    pub name: SharedString,
    pub collapsed: bool,
    /// Which of Mattermost's kinds it is; only custom ones can be renamed
    /// and deleted (#208).
    pub kind: CategoryKind,
    /// How its rows are ordered; they arrive in that order.
    pub sorting: Sorting,
    /// Muted as a whole: its channels, and any that join it later.
    pub muted: bool,
    pub rows: Vec<ChannelRow>,
}

impl Category {
    pub fn new(
        id: impl Into<SharedString>,
        name: impl Into<SharedString>,
        rows: Vec<ChannelRow>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            rows,
            ..Self::default()
        }
    }

    /// The row of the channel `id`, which was at `index` when it was drawn.
    fn row(&self, index: usize, id: &SharedString) -> Option<&ChannelRow> {
        self.rows
            .get(index)
            .filter(|row| &row.id == id)
            .or_else(|| self.rows.iter().find(|row| &row.id == id))
    }
}

/// Everything the sidebar draws. Sync replaces it whole; the view keeps no
/// other state than which categories the user collapsed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SidebarModel {
    /// True before the first snapshot; the view shows loading rows.
    pub loading: bool,
    pub selected: Option<SharedString>,
    /// Followed threads with replies the user has not read.
    pub unread_threads: usize,
    /// Mentions of the user in those threads' unread replies (#124).
    pub thread_mentions: usize,
    /// Unsent drafts, channels' and threads', for the Drafts row's count.
    pub drafts: usize,
    /// Channels whose composer holds a draft; their rows show a pencil.
    pub drafted: std::collections::HashSet<SharedString>,
    pub categories: Vec<Category>,
}

/// Which way Alt+Up/Down walks the sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Previous,
    Next,
}

impl SidebarModel {
    /// The model before anything has loaded.
    pub fn loading() -> Self {
        Self {
            loading: true,
            ..Self::default()
        }
    }

    /// Every row in sidebar order, collapsed categories included, as
    /// Mattermost's Alt+Up/Down does.
    pub(crate) fn rows(&self) -> impl Iterator<Item = &ChannelRow> {
        self.categories
            .iter()
            .flat_map(|category| category.rows.iter())
    }

    fn rows_mut(&mut self) -> impl Iterator<Item = &mut ChannelRow> {
        self.categories
            .iter_mut()
            .flat_map(|category| category.rows.iter_mut())
    }

    /// Every row, one per channel: a channel the user put in two of their
    /// categories has a row in each, as in the web app, but counts and
    /// lists of channels name it once, where it comes first.
    pub fn channels(&self) -> impl Iterator<Item = &ChannelRow> {
        let mut seen = std::collections::HashSet::new();
        self.rows().filter(move |row| seen.insert(row.id.clone()))
    }

    /// The row one `step` away from the selection, wrapping at the ends.
    pub fn neighbor(&self, step: Step) -> Option<SharedString> {
        // Where a channel comes first, when it is in two categories.
        let mut places = std::collections::HashMap::new();
        for (at, row) in self.rows().enumerate() {
            places.entry(&row.id).or_insert(at);
        }
        let place = |id: &SharedString| places.get(id).copied();
        let candidates: Vec<usize> = self.channels().filter_map(|row| place(&row.id)).collect();
        let (first, last) = (candidates.first()?, candidates.last()?);
        let next = match (self.selected.as_ref().and_then(place), step) {
            (None, Step::Next) => first,
            (None, Step::Previous) => last,
            (Some(at), Step::Next) => candidates.iter().find(|to| **to > at).unwrap_or(first),
            (Some(at), Step::Previous) => candidates.iter().rfind(|to| **to < at).unwrap_or(last),
        };
        self.rows().nth(*next).map(|row| row.id.clone())
    }

    /// The nearest unread row past the selection in `step`'s direction,
    /// then on from the other end, leaving out the selection itself and
    /// what `skip` names; from no selection, the first (or last) one.
    /// Muted channels never count as unread.
    pub fn next_unread(
        &self,
        step: Step,
        skip: impl Fn(&SharedString) -> bool,
    ) -> Option<SharedString> {
        let rows: Vec<&ChannelRow> = self.rows().collect();
        let at = self
            .selected
            .as_ref()
            .and_then(|id| rows.iter().position(|row| &row.id == id));
        let (before, after) = match at {
            Some(at) => (&rows[..at], &rows[at + 1..]),
            None => (&rows[..0], &rows[..]),
        };
        let unread = |row: &&&ChannelRow| {
            row.unread && !row.muted && self.selected.as_ref() != Some(&row.id) && !skip(&row.id)
        };
        match step {
            Step::Next => after.iter().chain(before).find(unread),
            Step::Previous => before.iter().rev().chain(after.iter().rev()).find(unread),
        }
        .map(|row| row.id.clone())
    }

    /// What the Unreads filter shows (PLAN §4.4): rows with unread posts
    /// (muted ones only for a mention) and the open channel, in their
    /// categories; categories left empty drop out. Rows that ask for the
    /// user, a mention or an unread direct or group message, come first in
    /// a group of their own (#1707).
    pub fn unreads(&self) -> SidebarModel {
        let mut model = self.clone();
        let mut important = Vec::new();
        let mut muted = Vec::new();
        // A channel in two categories shows in the first alone.
        let mut seen = std::collections::HashSet::new();
        for category in &mut model.categories {
            category.rows.retain(|row| {
                ((row.unread && !row.muted)
                    || row.mentions > 0
                    || self.selected.as_ref() == Some(&row.id))
                    && seen.insert(row.id.clone())
            });
            let (asks, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut category.rows)
                .into_iter()
                .partition(asks_for_user);
            category.rows = rest;
            // A mention in a muted channel waits apart, under the rest
            // (#2168): the user chose not to be pulled there.
            let (quiet, loud): (Vec<_>, Vec<_>) = asks.into_iter().partition(|row| row.muted);
            important.extend(loud);
            muted.extend(quiet);
        }
        model
            .categories
            .retain(|category| !category.rows.is_empty());
        let group = |id: &'static str, name: SharedString, rows| Category {
            kind: CategoryKind::Unreads,
            ..Category::new(id, name, rows)
        };
        if !important.is_empty() {
            let important = group(IMPORTANT_ID, t!("sidebar-important"), important);
            model.categories.insert(0, important);
        }
        if !muted.is_empty() {
            let muted = group(MUTED_MENTIONS_ID, t!("sidebar-muted-mentions"), muted);
            model.categories.push(muted);
        }
        model
    }

    /// No row needs reading; the open channel does not count.
    pub fn caught_up(&self) -> bool {
        self.rows().all(|row| {
            self.selected.as_ref() == Some(&row.id)
                || (!row.unread || row.muted) && row.mentions == 0
        })
    }

    pub(crate) fn row(&self, id: &str) -> Option<&ChannelRow> {
        self.rows().find(|row| row.id.as_ref() == id)
    }

    /// Changes every row of the channel `id`; false when it has none.
    fn change_rows(&mut self, id: &str, change: impl Fn(&mut ChannelRow)) -> bool {
        let mut found = false;
        for row in self.rows_mut().filter(|row| row.id.as_ref() == id) {
            change(row);
            found = true;
        }
        found
    }

    /// The indices of the categories the sidebar draws: all but an empty
    /// Favorites, which Mattermost hides until a channel is starred.
    pub fn drawn_categories(&self) -> impl Iterator<Item = usize> + '_ {
        self.categories
            .iter()
            .enumerate()
            .filter(|(_, category)| {
                !(category.kind == CategoryKind::Favorites && category.rows.is_empty())
            })
            .map(|(index, _)| index)
    }

    /// Whether `id` is a favorite, also while it shows in Unreads.
    pub fn is_favorite(&self, id: &str) -> bool {
        self.categories.iter().any(|category| {
            category.rows.iter().any(|row| {
                row.id.as_ref() == id && (category.kind == CategoryKind::Favorites || row.favorite)
            })
        })
    }

    /// Takes `id` out of whatever category holds it.
    pub fn remove(&mut self, id: &str) -> Option<ChannelRow> {
        self.take_from(id, None)
    }

    /// Takes `id` out of the first category that holds it, or of `kind`
    /// alone when given.
    fn take_from(&mut self, id: &str, kind: Option<CategoryKind>) -> Option<ChannelRow> {
        for category in &mut self.categories {
            if kind.is_some_and(|kind| category.kind != kind) {
                continue;
            }
            if let Some(index) = category.rows.iter().position(|row| row.id.as_ref() == id) {
                return Some(category.rows.remove(index));
            }
        }
        None
    }

    /// Moves `id` into Favorites, or back to the category its kind lives
    /// in (`channels` or `direct`), appending at the end as Mattermost does.
    /// Missing categories are created so the row never disappears. A
    /// channel another category holds too leaves Favorites for that
    /// category, as the engine writes the server (#2463).
    pub fn set_favorite(&mut self, id: &str, favorite: bool) {
        let row = if favorite {
            let Some(row) = self.remove(id) else { return };
            row
        } else {
            // Out of Favorites alone.
            let Some(row) = self
                .take_from(id, Some(CategoryKind::Favorites))
                .or_else(|| self.remove(id))
            else {
                return;
            };
            if self.row(id).is_some() {
                return;
            }
            row
        };
        let (target_kind, target_id, target_name) = if favorite {
            (
                CategoryKind::Favorites,
                FAVORITES_ID,
                t!("sidebar-favorites"),
            )
        } else if row.kind.is_direct() {
            (
                CategoryKind::Direct,
                DIRECT_ID,
                t!("sidebar-direct-messages"),
            )
        } else {
            (CategoryKind::Channels, CHANNELS_ID, t!("sidebar-channels"))
        };
        // By kind, not id: the server's categories are named per user and
        // team (`favorites_<user>_<team>`), so looking for `favorites` made
        // a second Favorites the first time a channel was starred.
        match self.categories.iter_mut().find(|c| c.kind == target_kind) {
            Some(category) => category.rows.push(row),
            None => {
                let mut category = Category::new(target_id, target_name, vec![row]);
                category.kind = target_kind;
                if favorite {
                    self.categories.insert(0, category);
                } else {
                    self.categories.push(category);
                }
            }
        }
    }

    /// The channels with unread messages or mentions, in sidebar order,
    /// for Mark all read to view on the server.
    pub fn unread_ids(&self) -> Vec<SharedString> {
        self.channels()
            .filter(|row| row.unread || row.mentions > 0)
            .map(|row| row.id.clone())
            .collect()
    }

    /// The channels the unread digest lists, in sidebar order: unread
    /// ones that are not muted, and any with a mention (#223).
    pub fn digest_ids(&self) -> Vec<SharedString> {
        self.channels()
            .filter(|row| (row.unread && !row.muted) || row.mentions > 0)
            .map(|row| row.id.clone())
            .collect()
    }

    /// The unread channels "Mark read except mentions" clears (#1704):
    /// public and private channels with no mention of the user, not muted
    /// and not hidden. Direct and group messages stay unread.
    pub fn unread_without_mentions(
        &self,
        hidden: &std::collections::HashSet<String>,
    ) -> Vec<SharedString> {
        self.channels()
            .filter(|row| row.unread && !row.muted && row.mentions == 0)
            .filter(|row| !row.kind.is_direct() && !hidden.contains(row.id.as_ref()))
            .map(|row| row.id.clone())
            .collect()
    }

    pub fn mark_read(&mut self, ids: &[SharedString]) {
        for row in self.rows_mut().filter(|row| ids.contains(&row.id)) {
            row.unread = false;
            row.unread_count = 0;
        }
    }

    /// Clears every unread mark and mention count.
    pub fn mark_all_read(&mut self) {
        self.rows_mut().for_each(ChannelRow::clear);
        self.unread_threads = 0;
        self.thread_mentions = 0;
    }

    /// The Threads entry's count: its mentions as a channel row shows
    /// them, otherwise how many threads are unread (#124).
    pub fn threads_count(&self) -> EntryCount {
        if self.thread_mentions > 0 {
            EntryCount::Mentions(self.thread_mentions)
        } else if self.unread_threads > 0 {
            EntryCount::Count(self.unread_threads)
        } else {
            EntryCount::None
        }
    }
}

/// The badge on a fixed sidebar entry (DESIGN.md §4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryCount {
    /// Nothing to read or finish.
    None,
    /// Things to read or finish, as a `secondary` badge.
    Count(usize),
    /// Mentions, as the `primary` pill a channel row's mentions use.
    Mentions(usize),
}

/// The channel a peek card shows, its newest posts, and the authors whose
/// picture had loaded when they arrived.
struct Peek {
    channel: SharedString,
    posts: Vec<crate::channel::Post>,
    pictured: std::collections::HashSet<SharedString>,
}

/// How many posts a peek card shows (spec §2.5).
const PEEK_POSTS: usize = 3;
/// How long the pointer rests on a row before its card opens, and how long
/// the card stays after the pointer leaves it (spec §2.5).
const PEEK_OPEN_DELAY: std::time::Duration = std::time::Duration::from_millis(380);
const PEEK_CLOSE_DELAY: std::time::Duration = std::time::Duration::from_millis(220);

/// The sidebar header's height (spec §2.1).
const SIDEBAR_HEADER: f32 = 40.;
/// What an unread button covers at an edge of the tree: its height, and the
/// gap to the edge.
const PILL_ROOM: f32 = 30.;

/// Whether the tree has rows scrolled away above and below.
fn more_to_scroll(scroll: &gpui_kit::ScrollHandle) -> (bool, bool) {
    let (offset, max) = (
        -f32::from(scroll.offset().y),
        f32::from(scroll.max_offset().y),
    );
    (offset > 1., offset < max - 1.)
}

/// The unread rows out of view above and below the tree's visible part, from
/// last frame's places and this frame's offset. A row where the unread button
/// floats, `room` from an edge with more past it, is out of view too.
fn out_of_view(
    painted: &[PaintedRow],
    scroll: &gpui_kit::ScrollHandle,
    room: f32,
) -> (Option<OutOfView>, Option<OutOfView>) {
    let viewport = scroll.bounds().size.height;
    let height = f32::from(viewport);
    if height <= 0. {
        return (None, None);
    }
    let (more_above, more_below) = more_to_scroll(scroll);
    let top = -f32::from(scroll.offset().y);
    let bottom = top + height - if more_below { room } else { 0. };
    let top = top + if more_above { room } else { 0. };
    let margin = 8. + room;
    let (above, rest): (Vec<_>, Vec<_>) = painted.iter().partition(|row| row.bottom <= top + 0.5);
    let below: Vec<_> = rest
        .into_iter()
        .filter(|row| row.top >= bottom - 0.5)
        .collect();
    // Rows come in tree order: the last one above is nearest, and the
    // first below.
    (
        above.last().map(|row| OutOfView {
            count: above.len(),
            target: (row.top - margin).max(0.),
        }),
        below.first().map(|row| OutOfView {
            count: below.len(),
            target: row.bottom + margin - height,
        }),
    )
}

fn element_id(prefix: &str, id: &SharedString) -> gpui_kit::ElementId {
    id!("{prefix}.{id}")
}

/// The `selected` id that marks the Threads row, which is not a channel.
pub const THREADS_ID: &str = "~threads";
/// The hover group of a channel row: its options button shows and its
/// count hides while the pointer is over the row.
const ROW_GROUP: &str = "sidebar-row";
/// The Favorites category, as Mattermost names it.
pub const FAVORITES_ID: &str = "favorites";
/// The default category for channels.
pub const CHANNELS_ID: &str = "channels";
/// The default category for direct and group messages.
pub const DIRECT_ID: &str = "direct";
/// The `selected` id that marks the Drafts row.
pub const DRAFTS_ID: &str = "~drafts";

/// What the sidebar asks the window to do.
#[derive(Clone)]
pub enum SidebarEvent {
    /// The model changed in nothing the sidebar draws (a row's last
    /// activity, say), so there was no redraw to tell its observers.
    ModelChanged,
    /// The user opened the Threads entry above the categories.
    OpenThreads,
    /// The user opened the Drafts entry above the categories.
    OpenDrafts,
    /// The user activated a channel row.
    Select(SharedString),
    /// "Copy link" from a row's menu (#754).
    CopyLink(SharedString),
    /// "Copy channel list" on a category (#1743): its public channels,
    /// by id and real name.
    CopyChannelList(Vec<(SharedString, SharedString)>),
    /// "Search in this category" (#1759): the category's channels, by id.
    SearchCategory(Vec<SharedString>),
    /// "Copy channel ID" from a row's menu, for webhooks, commands and
    /// the API (#1550).
    CopyId(SharedString),
    /// "Add members" from a channel row's menu.
    AddMembers(SharedString),
    /// "New message" from the sidebar's plus menu.
    NewMessage,
    /// "Browse channels" from the sidebar's plus menu.
    BrowseChannels,
    /// "Create channel" from the sidebar's plus menu.
    CreateChannel,
    /// "Invite people…" from the sidebar's plus menu, to the team shown.
    InvitePeople,
    /// "Mark as read" from a row's menu or its peek card.
    MarkRead(SharedString),
    /// "Mark as unread" from a read row's menu: unread from its newest
    /// message.
    MarkUnread(SharedString),
    /// Favorite or unfavorite a channel from its row menu.
    SetFavorite { id: SharedString, favorite: bool },
    /// "Unmute channel" from its row menu.
    Unmute(SharedString),
    /// "Mute channel" for a while, or until unmuted, from its row menu.
    MuteFor { id: SharedString, choice: MuteFor },
    /// "Open in new window" from a row's menu (#222).
    PopOut(SharedString),
    /// "Open in split view" from a row's menu (#222).
    OpenInSplit(SharedString),
    /// "Leave channel" from a channel row's menu.
    Leave(SharedString),
    /// "Close conversation" from a direct or group message row's menu.
    Close(SharedString),
    /// "Close read conversations" from the Direct messages category's
    /// menu (#1560): the rows with nothing unread, no draft, and not open.
    CloseRead(Vec<SharedString>),
    /// "Create new category" from the plus menu, or "New category…" in a
    /// row's Move to menu, which moves that channel into it (#208).
    NewCategory { channel_id: Option<SharedString> },
    /// "Rename category" from a custom category's menu.
    RenameCategory {
        id: SharedString,
        name: SharedString,
    },
    /// "Delete category" from a custom category's menu.
    DeleteCategory {
        id: SharedString,
        name: SharedString,
    },
    /// "Unmute category" from its menu.
    UnmuteCategory(SharedString),
    /// A choice under a category's "Mute category" (#1763): for a while,
    /// or until unmuted.
    MuteCategoryFor { id: SharedString, choice: MuteFor },
    /// "Mark category as read" from its menu; its rows are already clear.
    MarkCategoryRead(Vec<SharedString>),
    /// Something for sync alone: a row or category moved or sorted, which
    /// the sidebar already shows, or a peek card's messages, which the
    /// window answers with [`SidebarView::set_peek`].
    Sync(Command),
}

pub struct SidebarView {
    _aliases: gpui_kit::Subscription,
    _clock: gpui_kit::Task<()>,
    model: SidebarModel,
    team_name: SharedString,
    /// The teams and servers the header's team name switches between.
    switcher: Option<Entity<crate::teams::TeamsModel>>,
    /// The plus menu: new message, browse, create.
    menu: Entity<MenuState>,
    /// What the plus menu offers, from the team's roles (#1282).
    rights: crate::teams::TeamRights,
    /// The per-row options menu, refilled for the row it opens on.
    row_menu: Entity<MenuState>,
    /// The Unreads filter is on: only rows that need reading show.
    unreads_only: bool,
    /// Cached filtered model while `unreads_only` is active.
    unreads_cache: Option<SidebarModel>,
    /// Bumped whenever `model` or `unreads_only` changes, so observers skip hover/scroll notifies.
    model_version: u64,
    /// The row the middle button went down on, so that only a full
    /// middle click on one row pops it out.
    middle_down: Option<SharedString>,
    /// A collapsed category hides its unread rows too (the setting, read
    /// each frame).
    collapse_unreads: bool,
    /// Channels the user hid from the sidebar (#1676), drawn only while
    /// open or mentioning them; the model keeps them, for badges and the
    /// switcher.
    hidden_rows: std::rc::Rc<std::collections::HashSet<String>>,
    /// The hidden rows that come back on any new message (#1863).
    hidden_until_new: std::rc::Rc<std::collections::HashSet<String>>,
    /// Screen sharing mode hides direct and group messages (#1822).
    hide_direct: bool,
    /// The signed-in user, drawn in the footer.
    account: Option<Entity<crate::account::AccountView>>,
    /// The tree's scroll position, for the unread pills.
    scroll: gpui_kit::ScrollHandle,
    /// The unread rows' places in the last frame, in tree order.
    painted: std::rc::Rc<std::cell::RefCell<Vec<PaintedRow>>>,
    /// The pills this frame drew; a paint that finds them stale redraws.
    pills: std::rc::Rc<std::cell::Cell<(Option<OutOfView>, Option<OutOfView>)>>,
    /// Whether this frame drew the fades above and below, likewise.
    more: std::rc::Rc<std::cell::Cell<(bool, bool)>>,
    /// The newest posts of the channel last peeked at (spec §2.5): the
    /// card shows only once they are here.
    peek: Option<Peek>,
    /// The row whose card Space asked for, opened in the next frame.
    peek_request: std::cell::RefCell<Option<SharedString>>,
    /// Rows picked with Ctrl (Cmd on macOS) and a click, as in Mattermost:
    /// a picked row's menu moves or marks them all at once.
    picked: Vec<SharedString>,
    /// The sidebar floats over the content under the pane headers, peeked
    /// at while hidden: it is not the window's top edge then.
    floating: bool,
    navigation: crate::chrome::PaneChrome,
    /// Channels where someone is typing a message, each with who; their
    /// rows show it, as Discord's and Telegram's lists do.
    typing: std::collections::HashMap<SharedString, Vec<SharedString>>,
}

impl EventEmitter<SidebarEvent> for SidebarView {}

impl SidebarView {
    /// The plus menu's entries for what the team's roles allow: a guest
    /// gets no Browse, Create or Invite (#1282).
    fn plus_items(rights: crate::teams::TeamRights, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let item = |id: &str, label: SharedString, icon: LucideIcon, event: SidebarEvent| {
            MenuItem::new(id!("sidebar.{id}"), label)
                .icon(icon)
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(event.clone())))
        };
        let mut items = vec![item(
            "new-message",
            t!("sidebar-new-message"),
            LucideIcon::SquarePen,
            SidebarEvent::NewMessage,
        )];
        if rights.browse || rights.create() {
            items.push(MenuItem::separator());
        }
        if rights.browse {
            items.push(item(
                "browse-channels",
                t!("sidebar-browse-channels"),
                LucideIcon::Globe,
                SidebarEvent::BrowseChannels,
            ));
        }
        if rights.create() {
            items.push(item(
                "create-channel",
                t!("sidebar-create-channel"),
                LucideIcon::Plus,
                SidebarEvent::CreateChannel,
            ));
        }
        items.push(MenuItem::separator());
        items.push(item(
            "create-category",
            t!("sidebar-create-category"),
            LucideIcon::FolderPlus,
            SidebarEvent::NewCategory { channel_id: None },
        ));
        if rights.invite {
            // As in Mattermost's plus menu, besides the team menu's.
            items.push(MenuItem::separator());
            items.push(item(
                "invite-people",
                t!("teams-invite"),
                LucideIcon::UserPlus,
                SidebarEvent::InvitePeople,
            ));
        }
        items
    }

    /// What the shown team's roles allow, as the switcher's model knows.
    fn team_rights(&self, cx: &App) -> crate::teams::TeamRights {
        let team = self.switcher.as_ref().map(|model| model.read(cx));
        let team = team.and_then(crate::teams::TeamsModel::current_team);
        team.map(|team| team.rights).unwrap_or_default()
    }

    /// Refills the plus menu when the team's rights change.
    fn sync_plus_menu(&mut self, cx: &mut Context<Self>) {
        let rights = self.team_rights(cx);
        if rights != self.rights {
            self.rights = rights;
            let items = Self::plus_items(rights, cx);
            self.menu.update(cx, |menu, cx| menu.set_items(items, cx));
        }
    }

    pub fn new(
        team_name: impl Into<SharedString>,
        model: SidebarModel,
        cx: &mut Context<Self>,
    ) -> Self {
        let items = Self::plus_items(crate::teams::TeamRights::default(), cx);
        let menu = cx.new(|cx| {
            MenuState::new(items, cx)
                .compact()
                .consume_dismissing_press()
        });
        let row_menu = cx.new(|cx| MenuState::new([], cx).compact().consume_dismissing_press());
        // Rows the user renames for themselves follow at once (#1591).
        let aliases = cx.observe_global::<crate::user_notes::UserNotes>(|this, cx| {
            let mut model = this.model.clone();
            name_rows(&mut model, &crate::user_notes::aliases(cx));
            tag_rows(&mut model, &crate::user_notes::tags(cx));
            let hidden = crate::user_notes::hidden(cx);
            let hide_direct = hides_direct(cx);
            if this.hide_direct != hide_direct {
                this.hide_direct = hide_direct;
                cx.notify();
            }
            if *this.hidden_rows != hidden {
                this.hidden_rows = std::rc::Rc::new(hidden);
                cx.notify();
            }
            let until_new = crate::user_notes::hidden_until_new(cx);
            if *this.hidden_until_new != until_new {
                this.hidden_until_new = std::rc::Rc::new(until_new);
                cx.notify();
            }
            if model != this.model {
                this.model = model;
                this.changed(cx);
            }
        });
        // Row times age with the clock (#1699): a redraw a minute, only
        // while they show.
        let clock = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(60))
                    .await;
                let alive = this.update(cx, |_, cx| {
                    if crate::settings::get(cx).sidebar_times {
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        Self {
            _clock: clock,
            _aliases: aliases,
            model,
            team_name: team_name.into(),
            switcher: None,
            menu,
            rights: crate::teams::TeamRights::default(),
            row_menu,
            unreads_only: false,
            unreads_cache: None,
            model_version: 0,
            middle_down: None,
            collapse_unreads: false,
            hidden_rows: std::rc::Rc::new(crate::user_notes::hidden(cx)),
            hidden_until_new: std::rc::Rc::new(crate::user_notes::hidden_until_new(cx)),
            hide_direct: hides_direct(cx),
            account: None,
            scroll: gpui_kit::ScrollHandle::new(),
            painted: Default::default(),
            pills: Default::default(),
            more: Default::default(),
            peek: None,
            peek_request: Default::default(),
            picked: Vec::new(),
            floating: false,
            navigation: Default::default(),
            typing: Default::default(),
        }
    }

    pub(crate) fn set_navigation(
        &mut self,
        nav: crate::chrome::PaneChrome,
        cx: &mut Context<Self>,
    ) {
        if self.navigation != nav {
            self.navigation = nav;
            cx.notify();
        }
    }

    /// Whether the sidebar floats over the content, as it does while the
    /// hidden sidebar is peeked at.
    pub fn set_floating(&mut self, floating: bool, cx: &mut Context<Self>) {
        if self.floating != floating {
            self.floating = floating;
            cx.notify();
        }
    }

    /// Whether one of the sidebar's menus is open or a row is being
    /// dragged: the peeked sidebar stays while it is.
    pub fn busy(&self, cx: &App) -> bool {
        cx.has_active_drag()
            || self.menu.read(cx).is_open()
            || self.row_menu.read(cx).is_open()
            || self
                .switcher
                .as_ref()
                .is_some_and(|switcher| switcher.read(cx).menu_open(cx))
    }

    /// The newest posts of `id` for its peek card, oldest first.
    pub fn set_peek(
        &mut self,
        id: SharedString,
        mut posts: Vec<crate::channel::Post>,
        cx: &mut Context<Self>,
    ) {
        crate::settings::keep_newest(&mut posts, PEEK_POSTS);
        // Faces whose picture is here now; the rest keep their initial
        // while the card is open rather than swap in under the pointer.
        let pictured = posts
            .iter()
            .filter(|post| crate::avatars::image(&post.author_id, cx).is_some())
            .map(|post| post.author_id.clone())
            .collect();
        self.peek = Some(Peek {
            channel: id,
            posts,
            pictured,
        });
        cx.notify();
    }

    /// The signed-in user the footer shows; the footer redraws as they
    /// change presence or status.
    pub fn set_account(
        &mut self,
        account: Entity<crate::account::AccountView>,
        cx: &mut Context<Self>,
    ) {
        cx.observe(&account, |_, _, cx| cx.notify()).detach();
        self.account = Some(account);
        cx.notify();
    }

    /// Turns the Unreads filter on or off (`Cmd+Shift+U` or the header
    /// toggle).
    pub fn toggle_unreads(&mut self, cx: &mut Context<Self>) {
        self.set_unreads_only(!self.unreads_only, cx);
    }

    fn model_changed(&mut self) {
        self.model_version = self.model_version.wrapping_add(1);
        self.unreads_cache = self.unreads_only.then(|| self.model.unreads());
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.model_changed();
        cx.notify();
    }

    pub fn model_version(&self) -> u64 {
        self.model_version
    }

    pub(crate) fn set_unreads_only(&mut self, on: bool, cx: &mut Context<Self>) {
        self.unreads_only = on;
        self.changed(cx);
    }

    /// The rows as the keyboard walks them: what the user sees, without
    /// the direct messages screen sharing mode hides (#1822) and the rows
    /// the user hid (#1676).
    pub fn shown(&self) -> std::borrow::Cow<'_, SidebarModel> {
        let mut shown = std::borrow::Cow::Borrowed(self.filtered());
        if self.hide_direct || !self.hidden_rows.is_empty() {
            let open = self.model.selected.as_ref();
            for category in &mut shown.to_mut().categories {
                category
                    .rows
                    .retain(|row| open == Some(&row.id) || !self.out_of_sight(row));
            }
        }
        shown
    }

    /// Whether `row` is kept from the list while it is not open.
    pub fn out_of_sight(&self, row: &ChannelRow) -> bool {
        self.hide_direct && row.kind.is_direct()
            || is_hidden(row, &self.hidden_rows, &self.hidden_until_new)
    }

    /// The whole model, or what the Unreads filter leaves.
    fn filtered(&self) -> &SidebarModel {
        self.unreads_cache.as_ref().unwrap_or(&self.model)
    }

    /// Clears one row's unread mark, as "Mark as read" does.
    pub fn mark_read(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.model.change_rows(id, ChannelRow::clear) {
            self.changed(cx);
        }
    }

    pub fn set_muted(&mut self, id: &str, muted: bool, cx: &mut Context<Self>) {
        if self.model.change_rows(id, |row| row.muted = muted) {
            self.changed(cx);
        }
    }

    /// Who is typing where now.
    pub fn set_typing(
        &mut self,
        typing: std::collections::HashMap<SharedString, Vec<SharedString>>,
        cx: &mut Context<Self>,
    ) {
        // The open channel says who is typing itself; its row does not.
        let open = self.model.selected.as_ref();
        let elsewhere = |typing: &std::collections::HashMap<SharedString, Vec<SharedString>>| {
            typing.len() - usize::from(open.is_some_and(|id| typing.contains_key(id)))
        };
        let drawn = elsewhere(&self.typing) != elsewhere(&typing)
            || typing
                .iter()
                .any(|(id, names)| open != Some(id) && self.typing.get(id) != Some(names));
        self.typing = typing;
        if drawn {
            cx.notify();
        }
    }

    pub fn set_favorite(&mut self, id: &str, favorite: bool, cx: &mut Context<Self>) {
        self.model.set_favorite(id, favorite);
        self.changed(cx);
    }

    /// The icon for a row or category menu action, by id; choices (mute
    /// durations, destination categories) have none.
    pub(crate) fn menu_icon(id: &str) -> Option<LucideIcon> {
        Some(match id {
            "sidebar.row.read" | "sidebar.category.read" => LucideIcon::CheckCheck,
            "sidebar.row.unread" => LucideIcon::MailOpen,
            "sidebar.row.favorite" => LucideIcon::Star,
            "sidebar.row.mute" | "sidebar.category.mute" => LucideIcon::BellOff,
            "sidebar.row.copy-link" => LucideIcon::Link,
            "sidebar.row.copy-id" => LucideIcon::Hash,
            "sidebar.row.add-members" => LucideIcon::UserPlus,
            "sidebar.row.split" => LucideIcon::Columns2,
            "sidebar.row.pop-out" => LucideIcon::AppWindow,
            "sidebar.row.close" => LucideIcon::X,
            "sidebar.row.leave" => LucideIcon::LogOut,
            "sidebar.row.move.new" | "sidebar.category.new" => LucideIcon::FolderPlus,
            "sidebar.category.close-read" => LucideIcon::X,
            "sidebar.category.copy-list" => LucideIcon::Copy,
            "sidebar.category.search" => LucideIcon::Search,
            "sidebar.category.rename" => LucideIcon::Pencil,
            "sidebar.category.delete" => LucideIcon::Trash2,
            _ => return None,
        })
    }

    /// The row menu's items for `row`: mark read or unread, favorite,
    /// mute, move, open in a new window, then leave or close.
    fn row_items(&self, row: &ChannelRow, cx: &Context<Self>) -> Vec<MenuItem> {
        let view = cx.weak_entity();
        let emit = |id: &'static str, label: SharedString, event: SidebarEvent| {
            let view = view.clone();
            let item = menu_commands::act(id, label, move |_, _, cx| {
                view.update(cx, |_, cx| cx.emit(event.clone())).ok();
            });
            match Self::menu_icon(id) {
                Some(icon) => item.icon(icon),
                None => item,
            }
        };
        let direct = row.kind.is_direct();
        let favorite = self.model.is_favorite(&row.id);
        let mut items = Vec::new();
        items.push(if row.unread {
            emit(
                "sidebar.row.read",
                t!("sidebar-mark-read"),
                SidebarEvent::MarkRead(row.id.clone()),
            )
        } else {
            emit(
                "sidebar.row.unread",
                t!("sidebar-mark-unread"),
                SidebarEvent::MarkUnread(row.id.clone()),
            )
        });
        items.push(emit(
            "sidebar.row.favorite",
            if favorite {
                t!("sidebar-favorite-remove")
            } else {
                t!("sidebar-favorite-add")
            },
            SidebarEvent::SetFavorite {
                id: row.id.clone(),
                favorite: !favorite,
            },
        ));
        items.push(if row.muted {
            let unmute = emit(
                "sidebar.row.mute",
                if direct {
                    t!("sidebar-unmute-conversation")
                } else {
                    t!("sidebar-unmute-channel")
                },
                SidebarEvent::Unmute(row.id.clone()),
            );
            let ends = crate::timed_mute::ends(&row.id, cx);
            match ends.and_then(|until| crate::timed_mute::until_now(until, cx)) {
                Some(until) => unmute.description(until),
                None => unmute,
            }
        } else {
            let choices = MuteFor::ALL.map(|choice| {
                let (view, id) = (view.clone(), row.id.clone());
                menu_commands::act(
                    choice.id("sidebar.row.mute"),
                    choice.label(),
                    move |_, _, cx| {
                        view.update(cx, |_, cx| {
                            cx.emit(SidebarEvent::MuteFor {
                                id: id.clone(),
                                choice,
                            })
                        })
                        .ok();
                    },
                )
            });
            MenuItem::submenu(
                "sidebar.row.mute",
                if direct {
                    t!("sidebar-mute-conversation")
                } else {
                    t!("sidebar-mute-channel")
                },
                choices,
            )
            .icon(LucideIcon::BellOff)
        });
        items.push(self.move_to(row, cx));
        items.push(emit(
            "sidebar.row.copy-link",
            t!("sidebar-copy-link"),
            SidebarEvent::CopyLink(row.id.clone()),
        ));
        items.push(emit(
            "sidebar.row.copy-id",
            t!("sidebar-copy-id"),
            SidebarEvent::CopyId(row.id.clone()),
        ));
        if crate::user_notes::offered(cx) {
            let key: SharedString = crate::user_notes::alias_key(&row.id).into();
            let name = row.own_name().clone();
            items.push(
                menu_commands::act(
                    "sidebar.row.rename",
                    t!("sidebar-rename-for-me"),
                    move |_, window, cx| {
                        crate::user_notes::edit(key.clone(), name.clone(), window, cx)
                    },
                )
                .icon(LucideIcon::Pencil),
            );
            items.push(Self::tag_menu(row, cx));
            let key = crate::user_notes::hidden_key(&row.id);
            let hide = |id: &'static str, label, value: &'static str| {
                let key = key.clone();
                let icon = match value {
                    "" => LucideIcon::Eye,
                    _ => LucideIcon::EyeOff,
                };
                menu_commands::act(id, label, move |_, _, cx| {
                    crate::user_notes::set(&key, value, cx)
                })
                .icon(icon)
            };
            if self.hidden_rows.contains(row.id.as_ref()) {
                items.push(hide("sidebar.row.hide", t!("sidebar-show-row"), ""));
            } else {
                items.push(hide(
                    "sidebar.row.hide",
                    t!("sidebar-hide-row"),
                    crate::user_notes::HIDDEN,
                ));
                items.push(hide(
                    "sidebar.row.hide-until-new",
                    t!("sidebar-hide-row-until-new"),
                    crate::user_notes::HIDDEN_UNTIL_NEW,
                ));
            }
        }
        if !direct && row.handle.as_deref() != Some(DEFAULT_CHANNEL) {
            items.push(emit(
                "sidebar.row.add-members",
                t!("sidebar-add-members"),
                SidebarEvent::AddMembers(row.id.clone()),
            ));
        }
        // A phone has one window and no room to split it.
        if !gpui_kit::is_mobile() {
            items.push(emit(
                "sidebar.row.split",
                t!("sidebar-open-split"),
                SidebarEvent::OpenInSplit(row.id.clone()),
            ));
            if crate::popout::available() {
                items.push(emit(
                    "sidebar.row.pop-out",
                    t!("sidebar-open-window"),
                    SidebarEvent::PopOut(row.id.clone()),
                ));
            }
        }
        if direct {
            items.push(MenuItem::separator());
            items.push(emit(
                "sidebar.row.close",
                t!("sidebar-close-conversation"),
                SidebarEvent::Close(row.id.clone()),
            ));
        } else if row.handle.as_deref() != Some(DEFAULT_CHANNEL) {
            items.push(MenuItem::separator());
            items.push(
                emit(
                    "sidebar.row.leave",
                    t!("sidebar-leave-channel"),
                    SidebarEvent::Leave(row.id.clone()),
                )
                .destructive(),
            );
        }
        items
    }

    /// "Move to": every other category, then a new one.
    fn move_to(&self, row: &ChannelRow, cx: &Context<Self>) -> MenuItem {
        let view = cx.weak_entity();
        let emit = |id: String, label: SharedString, event: SidebarEvent| {
            let view = view.clone();
            let menu = t!("sidebar-move-to");
            let item = menu_commands::act_in(&menu, id.clone(), label, move |_, _, cx| {
                view.update(cx, |_, cx| cx.emit(event.clone())).ok();
            });
            match Self::menu_icon(&id) {
                Some(icon) => item.icon(icon),
                None => item,
            }
        };
        let mut items: Vec<MenuItem> = Vec::new();
        let mut categories = self.model.categories.iter();
        let place = categories.find_map(|c| Some((c, c.rows.iter().position(|o| o.id == row.id)?)));
        if let Some((category, at)) = place.filter(|(c, _)| c.kind != CategoryKind::Unreads) {
            for (up, id, label, listed, icon, end) in [
                (
                    true,
                    "sidebar.row.up",
                    t!("sidebar-move-up"),
                    t!("palette-row-up"),
                    LucideIcon::ArrowUp,
                    at == 0,
                ),
                (
                    false,
                    "sidebar.row.down",
                    t!("sidebar-move-down"),
                    t!("palette-row-down"),
                    LucideIcon::ArrowDown,
                    at + 1 >= category.rows.len(),
                ),
            ] {
                let item = if end {
                    MenuItem::new(id, label).disabled(true)
                } else {
                    let view = view.clone();
                    let event = SidebarEvent::Sync(Command::MoveChannel {
                        category_id: category.id.to_string(),
                        channel_id: row.id.to_string(),
                        up,
                    });
                    menu_commands::act_as(id, label, listed, move |_, _, cx| {
                        view.update(cx, |_, cx| cx.emit(event.clone())).ok();
                    })
                };
                items.push(item.icon(icon));
            }
            items.push(MenuItem::separator());
        }
        let before = items.len();
        items.extend(
            self.model
                .categories
                .iter()
                .filter(|category| {
                    category.kind.takes(row.kind.is_direct())
                        && !category.rows.iter().any(|other| other.id == row.id)
                })
                .map(|category| {
                    emit(
                        format!("sidebar.row.move.{}", category.id),
                        category.name.clone(),
                        SidebarEvent::Sync(Command::MoveToCategory {
                            channel_ids: vec![row.id.to_string()],
                            category_id: category.id.to_string(),
                        }),
                    )
                }),
        );
        if items.len() > before {
            items.push(MenuItem::separator());
        }
        items.push(emit(
            "sidebar.row.move.new".into(),
            t!("sidebar-new-category"),
            SidebarEvent::NewCategory {
                channel_id: Some(row.id.clone()),
            },
        ));
        MenuItem::submenu("sidebar.row.move", t!("sidebar-move-to"), items)
            .icon(LucideIcon::FolderInput)
    }

    /// A category's menu: move it, and for a custom one rename or delete it.
    fn open_category_menu(
        &mut self,
        id: &SharedString,
        at: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let categories = &self.model.categories;
        let Some(index) = categories.iter().position(|category| &category.id == id) else {
            return;
        };
        let category = &categories[index];
        if category.kind == CategoryKind::Unreads {
            return;
        }
        let custom = category.kind == CategoryKind::Custom;
        let emit = |id: &'static str, label: SharedString, event: SidebarEvent| {
            let item = MenuItem::new(id, label)
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(event.clone())));
            match Self::menu_icon(id) {
                Some(icon) => item.icon(icon),
                None => item,
            }
        };
        let target = format!("category.{id}");
        let (id, name) = (category.id.clone(), category.name.clone());
        let unread: Vec<SharedString> = category
            .rows
            .iter()
            .filter(|row| row.unread || row.mentions > 0)
            .map(|row| row.id.clone())
            .collect();
        let mut items = vec![
            MenuItem::new("sidebar.category.unreads", t!("sidebar-show-unread-only"))
                .icon(LucideIcon::ListFilter)
                .checked(self.unreads_only)
                .on_click(|_, window, cx| {
                    window.dispatch_action(Box::new(crate::actions::UnreadsFilter), cx)
                }),
            MenuItem::separator(),
            {
                let read = unread.clone();
                MenuItem::new("sidebar.category.read", t!("sidebar-mark-category-read"))
                    .icon(LucideIcon::CheckCheck)
                    .disabled(unread.is_empty())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        for id in &read {
                            this.mark_read(id, cx);
                        }
                        cx.emit(SidebarEvent::MarkCategoryRead(read.clone()));
                    }))
            },
        ];
        if category.kind == CategoryKind::Direct {
            let read: Vec<SharedString> = category
                .rows
                .iter()
                .filter(|row| {
                    row.kind.is_direct()
                        && !row.unread
                        && row.mentions == 0
                        && !self.model.drafted.contains(&row.id)
                        && self.model.selected.as_ref() != Some(&row.id)
                })
                .map(|row| row.id.clone())
                .collect();
            items.push(
                emit(
                    "sidebar.category.close-read",
                    t!("sidebar-close-read", count = read.len()),
                    SidebarEvent::CloseRead(read.clone()),
                )
                .disabled(read.is_empty()),
            );
        }
        // Its public channels as links to share (#1743); private ones
        // stay out, so their names don't reach people outside them.
        if category.kind != CategoryKind::Direct {
            let public: Vec<(SharedString, SharedString)> = category
                .rows
                .iter()
                .filter(|row| row.kind == ChannelKind::Public)
                .map(|row| (row.id.clone(), row.own_name().clone()))
                .collect();
            items.push(
                emit(
                    "sidebar.category.copy-list",
                    t!("sidebar-copy-channel-list"),
                    SidebarEvent::CopyChannelList(public.clone()),
                )
                .disabled(public.is_empty()),
            );
        }
        let ids: Vec<SharedString> = category.rows.iter().map(|row| row.id.clone()).collect();
        items.push(
            emit(
                "sidebar.category.search",
                t!("sidebar-search-category"),
                SidebarEvent::SearchCategory(ids.clone()),
            )
            .disabled(ids.is_empty()),
        );
        // As in the web app, the direct messages category can't be muted.
        if category.kind != CategoryKind::Direct && category.muted {
            let unmute = emit(
                "sidebar.category.mute",
                t!("sidebar-unmute-category"),
                SidebarEvent::UnmuteCategory(id.clone()),
            );
            let ends = crate::settings::get(cx).category_mute_end(&id);
            items.push(
                match ends.and_then(|until| crate::timed_mute::until_now(until, cx)) {
                    Some(until) => unmute.description(until),
                    None => unmute,
                },
            );
        } else if category.kind != CategoryKind::Direct {
            // For a while, as a channel can be (#1763).
            let choices = MuteFor::ALL.map(|choice| {
                let id = id.clone();
                MenuItem::new(choice.id("sidebar.category.mute"), choice.label()).on_click(
                    cx.listener(move |_, _, _, cx| {
                        cx.emit(SidebarEvent::MuteCategoryFor {
                            id: id.clone(),
                            choice,
                        })
                    }),
                )
            });
            items.push(
                MenuItem::submenu(
                    "sidebar.category.mute",
                    t!("sidebar-mute-category"),
                    choices,
                )
                .icon(LucideIcon::BellOff),
            );
        }
        if custom {
            items.push(emit(
                "sidebar.category.rename",
                t!("sidebar-rename-category"),
                SidebarEvent::RenameCategory {
                    id: id.clone(),
                    name: name.clone(),
                },
            ));
        }
        // As in the web app, Direct messages sort only by name or activity.
        let choices: &[Sorting] = if category.kind == CategoryKind::Direct {
            &[Sorting::Alphabetical, Sorting::Recent]
        } else {
            &[Sorting::Alphabetical, Sorting::Recent, Sorting::Manual]
        };
        let sorts: Vec<MenuItem> = choices
            .iter()
            .map(|&sorting| {
                let (item, label) = match sorting {
                    Sorting::Alphabetical => {
                        ("sidebar.category.sort.alpha", t!("sidebar-sort-alpha"))
                    }
                    Sorting::Recent => ("sidebar.category.sort.recent", t!("sidebar-sort-recent")),
                    Sorting::Manual => ("sidebar.category.sort.manual", t!("sidebar-sort-manual")),
                };
                emit(
                    item,
                    label,
                    SidebarEvent::Sync(Command::SortCategory {
                        category_id: id.to_string(),
                        sorting: sorting.server_name().to_owned(),
                    }),
                )
                .checked(category.sorting == sorting)
            })
            .collect();
        items.push(
            MenuItem::submenu("sidebar.category.sort", t!("sidebar-sort"), sorts)
                .icon(LucideIcon::ArrowUpDown),
        );
        let (label, icon) = if category.collapsed {
            (t!("sidebar-expand-all"), LucideIcon::ChevronsUpDown)
        } else {
            (t!("sidebar-collapse-all"), LucideIcon::ChevronsDownUp)
        };
        let fold_id = id.clone();
        items.push(MenuItem::separator());
        items.push(
            MenuItem::new("sidebar.category.fold-all", label)
                .icon(icon)
                .shortcut("alt-click")
                .on_click(
                    cx.listener(move |this, _, _, cx| this.toggle_all_categories(&fold_id, cx)),
                ),
        );
        items.push(MenuItem::separator());
        items.push(emit(
            "sidebar.category.new",
            t!("sidebar-create-category"),
            SidebarEvent::NewCategory { channel_id: None },
        ));
        items.push(MenuItem::separator());
        let mut places = (self.model.drawn_categories())
            .filter(|&at| categories[at].kind != CategoryKind::Unreads);
        let first = places.next() == Some(index);
        let last = places.last().is_none_or(|last| last == index);
        for (item, label, up, end) in [
            (
                "sidebar.category.up",
                t!("sidebar-category-up"),
                true,
                first,
            ),
            (
                "sidebar.category.down",
                t!("sidebar-category-down"),
                false,
                last,
            ),
        ] {
            let id = id.clone();
            items.push(
                MenuItem::new(item, label)
                    .icon(if up {
                        LucideIcon::ArrowUp
                    } else {
                        LucideIcon::ArrowDown
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.step_category(&id, up, cx)))
                    .disabled(end),
            );
        }
        if custom {
            items.push(MenuItem::separator());
            items.push(
                emit(
                    "sidebar.category.delete",
                    t!("sidebar-delete-category"),
                    SidebarEvent::DeleteCategory { id, name },
                )
                .destructive(),
            );
        }
        crate::pointer_menu::open_at(&self.row_menu, target, items, at, window, cx);
    }

    /// What the row menu of `id` offers, for the command palette.
    pub fn row_commands(
        &self,
        id: &SharedString,
        cx: &Context<Self>,
    ) -> Vec<crate::channel::ChannelCommand> {
        match self.model.row(id) {
            Some(row) => menu_commands::record(|| self.row_items(row, cx)),
            None => Vec::new(),
        }
    }

    fn open_row_menu(
        &mut self,
        id: &SharedString,
        at: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self.model.rows().find(|row| &row.id == id).cloned() else {
            return;
        };
        let items = if self.picked.len() > 1 && self.picked.contains(id) {
            self.picked_items(cx)
        } else {
            self.row_items(&row, cx)
        };
        crate::pointer_menu::open_at(&self.row_menu, id.clone(), items, at, window, cx);
    }

    pub fn model(&self) -> &SidebarModel {
        &self.model
    }

    /// Ctrl or Cmd and a click picks `id`, or puts it back: the first
    /// pick takes the open channel with it, as Mattermost's does.
    fn toggle_picked(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        if self.picked.is_empty()
            && let Some(open) = self.model.selected.clone()
            && &open != id
            && self.model.row(&open).is_some()
        {
            self.picked.push(open);
        }
        crate::fields::toggle(&mut self.picked, id.clone());
        cx.notify();
    }

    /// Shift and a click picks every row from the first picked one (or the
    /// open channel) through `id`, as Mattermost's does, when both are in
    /// one category; otherwise it picks `id` as Ctrl and a click would.
    fn pick_through(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        let Some(anchor) = self
            .picked
            .first()
            .or(self.model.selected.as_ref())
            .cloned()
        else {
            self.toggle_picked(id, cx);
            return;
        };
        let range = self.shown().categories.iter().find_map(|category| {
            let rows = self.shown_rows(category);
            let from = rows.iter().position(|row| row.id == anchor)?;
            let to = rows.iter().position(|row| &row.id == id)?;
            let (low, high) = (from.min(to), from.max(to));
            let mut picked: Vec<SharedString> =
                rows[low..=high].iter().map(|row| row.id.clone()).collect();
            // The anchor stays first, so the next Shift-click extends from it.
            if from > to {
                picked.reverse();
            }
            Some(picked)
        });
        match range {
            Some(picked) => {
                self.picked = picked;
                cx.notify();
            }
            None => self.toggle_picked(id, cx),
        }
    }

    /// The menu of a picked row while several are picked: how many, then
    /// what applies to them all.
    fn picked_items(&self, cx: &Context<Self>) -> Vec<MenuItem> {
        let rows: Vec<ChannelRow> = self
            .picked
            .iter()
            .filter_map(|id| self.model.row(id).cloned())
            .collect();
        let unread: Vec<SharedString> = rows
            .iter()
            .filter(|row| row.unread)
            .map(|row| row.id.clone())
            .collect();
        let mut items = vec![
            MenuItem::new(
                "sidebar.picked.count",
                t!("sidebar-picked", count = rows.len()),
            )
            .disabled(true),
            MenuItem::separator(),
        ];
        items.push(
            MenuItem::new("sidebar.picked.read", t!("sidebar-mark-read"))
                .icon(LucideIcon::CheckCheck)
                .disabled(unread.is_empty())
                .on_click(cx.listener(move |this, _, _, cx| {
                    for id in &unread {
                        this.mark_read(id, cx);
                    }
                    this.picked.clear();
                    cx.emit(SidebarEvent::MarkCategoryRead(unread.clone()));
                    cx.notify();
                })),
        );
        let targets: Vec<MenuItem> = self
            .model
            .categories
            .iter()
            .filter(|category| {
                rows.iter()
                    .all(|row| category.kind.takes(row.kind.is_direct()))
                    && !rows
                        .iter()
                        .all(|row| category.rows.iter().any(|other| other.id == row.id))
            })
            .map(|category| {
                let category_id = category.id.clone();
                let ids: Vec<SharedString> = rows.iter().map(|row| row.id.clone()).collect();
                MenuItem::new(
                    SharedString::from(format!("sidebar.picked.move.{}", category.id)),
                    category.name.clone(),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.picked.clear();
                    cx.emit(SidebarEvent::Sync(Command::MoveToCategory {
                        channel_ids: ids.iter().map(ToString::to_string).collect(),
                        category_id: category_id.to_string(),
                    }));
                    cx.notify();
                }))
            })
            .collect();
        if !targets.is_empty() {
            items.push(
                MenuItem::submenu("sidebar.picked.move", t!("sidebar-move-to"), targets)
                    .icon(LucideIcon::FolderInput),
            );
        }
        items
    }

    /// Makes the header's team name the team and server switcher.
    pub fn set_switcher(
        &mut self,
        model: Entity<crate::teams::TeamsModel>,
        cx: &mut Context<Self>,
    ) {
        cx.observe(&model, |this, _, cx| {
            this.sync_plus_menu(cx);
            cx.notify()
        })
        .detach();
        self.switcher = Some(model);
        self.sync_plus_menu(cx);
        cx.notify();
    }

    /// The team name in the header.
    pub fn set_team_name(&mut self, name: impl Into<SharedString>, cx: &mut Context<Self>) {
        let name = name.into();
        if self.team_name != name {
            self.team_name = name;
            cx.notify();
        }
    }

    /// Replaces the model, keeping the user's collapsed categories. Says
    /// whether anything changed; a model that draws the same does not
    /// redraw (#787).
    pub fn set_model(&mut self, mut model: SidebarModel, cx: &mut Context<Self>) -> bool {
        name_rows(&mut model, &crate::user_notes::aliases(cx));
        tag_rows(&mut model, &crate::user_notes::tags(cx));
        for category in &mut model.categories {
            if let Some(old) = self.model.categories.iter().find(|c| c.id == category.id) {
                category.collapsed = old.collapsed;
            }
        }
        if model == self.model {
            return false;
        }
        let mut old = std::mem::replace(&mut self.model, model);
        self.model_changed();
        // Every message moves its channel's last activity and count of
        // unread ones, which show only when the user asks for them.
        let settings = crate::settings::get(cx);
        for (old, new) in old.rows_mut().zip(self.model.rows()) {
            if !settings.sidebar_times {
                old.active_at = new.active_at;
            }
            if !settings.sidebar_unread_counts {
                old.unread_count = new.unread_count;
            }
        }
        if old == self.model {
            cx.emit(SidebarEvent::ModelChanged);
        } else {
            cx.notify();
        }
        true
    }

    /// Selects `id` and clears its unread mark, as viewing a channel does;
    /// sync confirms the view with the server.
    pub fn select(&mut self, id: Option<SharedString>, cx: &mut Context<Self>) {
        if let Some(id) = &id {
            self.model.change_rows(id, ChannelRow::clear);
        }
        self.model.selected = id;
        self.changed(cx);
    }

    /// Marks `id` as the one shown, leaving its unread mark: split view's
    /// focus moved to a pane that already shows it (#222).
    pub fn highlight(&mut self, id: Option<SharedString>, cx: &mut Context<Self>) {
        if self.model.selected != id {
            self.model.selected = id;
            self.changed(cx);
        }
    }

    /// Marks one row unread, as U on a selected post does.
    pub fn mark_unread(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.model.change_rows(id, |row| row.unread = true) {
            self.changed(cx);
        }
    }

    /// Whether `id` shows unread messages or mentions.
    pub fn is_unread(&self, id: &str) -> bool {
        self.model
            .rows()
            .any(|row| row.id.as_ref() == id && (row.unread || row.mentions > 0))
    }

    /// The shown team's channels, by id and name, with whether each is
    /// public, sorted by name, for picking one (#1071).
    pub fn channel_choices(&self) -> Vec<(SharedString, SharedString, bool)> {
        let channels = self.model.channels().filter(|row| !row.kind.is_direct());
        // Shared settings pick by the name everyone knows.
        let mut choices: Vec<(SharedString, SharedString, bool)> = channels
            .map(|row| {
                let public = row.kind == ChannelKind::Public;
                (row.id.clone(), row.own_name().clone(), public)
            })
            .collect();
        choices.sort_by_key(|(_, name, _)| name.to_lowercase());
        choices
    }

    pub fn mark_all_read(&mut self, cx: &mut Context<Self>) {
        self.model.mark_all_read();
        self.changed(cx);
    }

    /// See [`SidebarModel::unread_without_mentions`].
    pub fn unread_without_mentions(&self) -> Vec<SharedString> {
        self.model.unread_without_mentions(&self.hidden_rows)
    }

    pub fn mark_many_read(&mut self, ids: &[SharedString], cx: &mut Context<Self>) {
        self.model.mark_read(ids);
        self.changed(cx);
    }

    fn toggle_category(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        // Unreads holds only rows a collapsed category shows anyway, so it
        // stays open, as in the web app.
        if let Some(category) = self
            .model
            .categories
            .iter_mut()
            .find(|c| &c.id == id && c.kind != CategoryKind::Unreads)
        {
            category.collapsed = !category.collapsed;
            self.changed(cx);
        }
    }

    /// Folds every category, or opens them all when `id` was folded: an
    /// Alt+click on a category's name. Unreads stays open, as it does for
    /// a plain click.
    fn toggle_all_categories(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        let Some(clicked) = self.model.categories.iter().find(|c| &c.id == id) else {
            return;
        };
        let collapse = !clicked.collapsed;
        for category in &mut self.model.categories {
            if category.kind != CategoryKind::Unreads {
                category.collapsed = collapse;
            }
        }
        self.changed(cx);
    }

    /// The server button (docs/specs/sidebar-places-and-switching.md §6),
    /// then the team tabs when the server has more than one team (§7).
    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let width = f32::from(self.navigation.navigation_width);
        let (server, tabs) = match &self.switcher {
            Some(switcher) => {
                let name = self.team_name.clone();
                switcher.update(cx, |model, cx| {
                    (
                        model.header_button(name, false, cx),
                        model.team_tabs(width - 16., cx),
                    )
                })
            }
            None => (div().into_any_element(), None),
        };
        let loading = self.model.loading;
        let button_theme = theme.clone();
        let compose = Menu::new(&self.menu, t!("sidebar-new"))
            .trigger(glyph(
                LucideIcon::SquarePen,
                metrics::ICON,
                theme.colors.sidebar_muted_foreground(),
                &theme,
            ))
            .trigger_style_with(move |button| {
                style_button(
                    button.aria_label(t!("sidebar-new-label")).disabled(loading),
                    false,
                    ButtonVariant::Sidebar,
                    ButtonSize::IconSm,
                    &button_theme,
                )
                .size(scaled(&button_theme, 30.))
                .rounded(scaled(&button_theme, 7.))
            });
        v_flex()
            .child(
                h_flex()
                    .h(scaled(&theme, SIDEBAR_HEADER))
                    .px(theme.space(2.))
                    .child(
                        crate::chrome::exclude_from_drag(div())
                            .fill_w()
                            .flex()
                            .child(server),
                    )
                    .child(style::tipped(t!("sidebar-new-label"), compose)),
            )
            .children(tabs.map(|tabs| {
                crate::chrome::exclude_from_drag(div())
                    .pb(theme.space(1.5))
                    .child(tabs)
            }))
    }

    /// Spec §2.2: a search field look-alike that opens the quick switcher,
    /// which finds messages too, and the unread filter.
    fn jump_row(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let loading = self.model.loading;
        let platform = crate::actions::Platform::current();
        let height = scaled(&theme, 30.);
        let keys = crate::actions::shortcut_for("Quick switcher").unwrap_or_default(); // i18n-ignore
        // A field on the sidebar: the page's color where the sidebar is the
        // page's mode, else a wash of the sidebar's own text color (#855).
        let palette = Palette::read(cx);
        let quiet = theme.colors.sidebar_muted_foreground();
        // The filter, the magnifier, gaps and insets leave the rest for the
        // words and the shortcut; the tooltip has it where they don't fit.
        let show_shortcut =
            f32::from(self.navigation.navigation_width) >= 64. + 176. * theme.text_scale;
        let jump = Button::new("sidebar.jump")
            .variant(ButtonVariant::Sidebar)
            .border_color(theme.colors.sidebar_border)
            .size(ButtonSize::Sm)
            .aria_label(t!("sidebar-jump-label", keys = keys.to_string()))
            .on_click(|_, window, cx| {
                window.dispatch_action(Box::new(crate::actions::QuickSwitcher), cx)
            })
            .fill_w()
            .h(height)
            .pl(theme.space(2.))
            .pr(theme.space(1.))
            .gap(theme.space(1.5))
            .rounded(scaled(&theme, 7.))
            .justify_start()
            .bg(palette.sidebar_field)
            .text_color(quiet)
            .font_weight(gpui_kit::FontWeight::NORMAL)
            .child(
                lucide(LucideIcon::Search)
                    .flex_none()
                    .size(scaled(&theme, metrics::ICON_SMALL))
                    .text_color(quiet),
            )
            .child(
                div()
                    .fill_w()
                    .truncate()
                    .text_left()
                    .child(t!("sidebar-jump")),
            )
            .when(show_shortcut && !gpui_kit::is_mobile(), |button| {
                button.child(
                    crate::ui::kbd::Kbd::new(match platform {
                        crate::actions::Platform::MacOs => "⌘K",     // i18n-ignore
                        crate::actions::Platform::Other => "Ctrl K", // i18n-ignore
                    })
                    .bg(theme.colors.sidebar_accent)
                    .text_color(quiet),
                )
            });
        // The unread filter as a visible toggle (it was the Unreads row and
        // a section menu item; docs/specs/sidebar-places-and-switching.md §4).
        let on = self.unreads_only;
        // A dot while the filter would show something that asks for the
        // user. On, the list itself says so.
        let waiting = !on
            && self
                .model
                .rows()
                .any(|row| !row.muted && asks_for_user(row));
        let filter_label = if waiting {
            t!("sidebar-show-unread-waiting")
        } else {
            t!("sidebar-show-unread-only")
        };
        let filter_tip = crate::actions::tooltip_text(&filter_label, "Unreads filter"); // i18n-ignore: a keymap row's label
        let filter = Toggle::new("sidebar.filter")
            .variant(crate::ui::toggle::ToggleVariant::Sidebar)
            .size(ToggleSize::Sm)
            .pressed(on)
            .px_0()
            .disabled(loading)
            .aria_label(filter_label.clone())
            .w(height)
            .h(height)
            .rounded(scaled(&theme, 7.))
            // Pressed is a state, not a call to act: neutral, as the
            // selected row is.
            .when(on, |toggle| toggle.bg(theme.colors.sidebar_accent))
            .on_change(|_, window, cx| {
                window.dispatch_action(Box::new(crate::actions::UnreadsFilter), cx)
            })
            .child(glyph(
                LucideIcon::ListFilter,
                metrics::ICON,
                if on {
                    theme.colors.sidebar_foreground
                } else {
                    quiet
                },
                &theme,
            ))
            .when(waiting, |toggle| {
                toggle.child(
                    div()
                        .absolute()
                        .top(scaled(&theme, 4.))
                        .right(scaled(&theme, 4.))
                        .size(scaled(&theme, 6.))
                        .rounded_full()
                        .bg(theme.colors.sidebar_foreground)
                        .debug_selector(|| "sidebar.filter.dot".into()),
                )
            });
        style::row(&theme, 1.5)
            .px(scaled(&theme, 10.))
            .pb(theme.space(2.))
            .child(
                style::tipped(
                    crate::actions::tooltip_text(&t!("sidebar-jump-tip"), "Quick switcher"),
                    jump.w_full(),
                )
                .fill_w(),
            )
            .child(style::tipped(filter_tip, filter))
    }

    /// The drawer's top row: room for the window controls, then Close.
    fn drawer_top(&self, window: &mut Window, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let theme = UiTheme::read(cx).clone();
        let close = crate::chrome::icon_button(
            "sidebar.drawer-close",
            t!("sidebar-close-drawer"),
            LucideIcon::X,
            Box::new(crate::actions::ToggleSidebar),
            false,
            &theme,
        );
        crate::ui::title_bar::window_drag_area(
            "sidebar.drawer-top.drag",
            h_flex()
                .id("sidebar.drawer-top")
                .h(scaled(&theme, metrics::HEADER_HEIGHT))
                .w_full()
                .justify_end()
                .pr(theme.space(2.))
                .border_b(style::hairline())
                .border_color(theme.colors.sidebar_border)
                .child(
                    crate::chrome::exclude_from_drag(div())
                        .child(style::tipped(t!("sidebar-close-drawer"), close)),
                ),
            window,
            cx,
        )
        .into_any_element()
    }

    /// The account button and Settings
    /// (`docs/specs/sidebar-places-and-switching.md` §5); Do not disturb and
    /// Help live in the account menu.
    fn footer(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let settings = crate::chrome::icon_button(
            "sidebar.settings",
            t!("sidebar-settings"),
            LucideIcon::SlidersHorizontal,
            Box::new(crate::actions::OpenSettings),
            false,
            &theme,
        );
        style::row(&theme, 0.5)
            .h(scaled(&theme, 48.))
            .w_full()
            .pl(theme.space(2.))
            .pr(theme.space(2.))
            .border_t_1()
            .border_color(theme.colors.sidebar_border)
            .child(div().fill_w().flex().children(self.account.clone()))
            .child(style::tipped(
                crate::actions::tooltip_text(&t!("sidebar-settings"), "Settings"),
                settings,
            ))
    }

    /// The "N unread above" or "below" pill (spec §2.4).
    fn unread_pill(&self, up: bool, at: OutOfView, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let (side, label, icon) = if up {
            let label = t!("sidebar-unread-above", count = at.count);
            ("above", label, LucideIcon::ArrowUp)
        } else {
            let label = t!("sidebar-unread-below", count = at.count);
            ("below", label, LucideIcon::ArrowDown)
        };
        let scroll = self.scroll.clone();
        let target = at.target;
        let pill = Button::new(id!("sidebar.unread-{side}"))
            .variant(ButtonVariant::Default)
            .size(ButtonSize::Xs)
            .aria_label(label.clone())
            .h(scaled(&theme, 24.))
            .px(theme.space(2.5))
            .gap(theme.space(1.))
            .rounded_full()
            .type_style(
                style::TypeStyle {
                    weight: gpui_kit::FontWeight::MEDIUM,
                    ..SECTION_NOTE
                },
                &theme,
            )
            .shadow_md()
            .on_click(cx.listener(move |_, _, _, cx| {
                let max = f32::from(scroll.max_offset().y).max(0.);
                let mut offset = scroll.offset();
                offset.y = px(-target.clamp(0., max));
                scroll.set_offset(offset);
                cx.notify();
            }))
            .child(glyph(
                icon,
                metrics::ICON_TINY,
                theme.colors.primary_foreground,
                &theme,
            ))
            .child(label);
        let place = div().absolute().left_0().right_0().flex().justify_center();
        // It keeps its clicks from the row under it.
        let pill = div()
            .debug_selector(move || format!("sidebar.pill-{side}"))
            .occlude()
            .child(pill);
        if up {
            place.top(theme.space(1.)).child(pill)
        } else {
            place.bottom(theme.space(1.)).child(pill)
        }
    }

    /// Over the tree's edges: a fade where there is more to scroll to, and
    /// the unread buttons on it.
    fn edges(
        &self,
        (above, below): (Option<OutOfView>, Option<OutOfView>),
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let (more_above, more_below) = self.more.get();
        let fade = |up: bool| {
            let color = theme.colors.sidebar;
            let edge = div()
                .debug_selector(move || {
                    format!("sidebar.fade-{}", if up { "above" } else { "below" })
                })
                .absolute()
                .left_0()
                .right_0()
                .h(theme.space(8.))
                .bg(gpui_kit::linear_gradient(
                    if up { 180. } else { 0. },
                    gpui_kit::linear_color_stop(color, 0.),
                    gpui_kit::linear_color_stop(color.opacity(0.), 1.),
                ));
            if up { edge.top_0() } else { edge.bottom_0() }
        };
        div()
            .absolute()
            .inset_0()
            .when(more_above, |edges| edges.child(fade(true)))
            .when(more_below, |edges| edges.child(fade(false)))
            .children(above.map(|at| self.unread_pill(true, at, cx)))
            .children(below.map(|at| self.unread_pill(false, at, cx)))
    }

    /// `row`, with its peek card when it is unread and not open (spec
    /// §2.5): resting the pointer on it or pressing Space opens the card.
    fn peekable(&self, row: &ChannelRow, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let drawn = self.row(row, cx);
        let selected = self.model.selected.as_ref() == Some(&row.id);
        if !(row.unread && !row.muted) || selected {
            return drawn.into_any_element();
        }
        let mut request = self.peek_request.borrow_mut();
        let requested = request.take_if(|asked| *asked == row.id).is_some();
        drop(request);
        let id = row.id.clone();
        let view = cx.entity().downgrade();
        let card = {
            let (view, row) = (view.clone(), row.clone());
            move |window: &mut Window, cx: &mut App| {
                view.update(cx, |this, cx| this.peek_card(&row, window, cx))
                    .unwrap_or_else(|_| div().into_any_element())
            }
        };
        let space = {
            let (view, id) = (view.clone(), id.clone());
            move |event: &gpui_kit::KeyDownEvent, _: &mut Window, cx: &mut App| {
                if event.keystroke.key == "space" && !event.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    view.update(cx, |this, cx| {
                        *this.peek_request.borrow_mut() = Some(id.clone());
                        cx.emit(peek(&id));
                        cx.notify();
                    })
                    .ok();
                }
            }
        };
        let opened = {
            let (view, id) = (view, id.clone());
            move |open: &bool, _: &mut Window, cx: &mut App| {
                if *open {
                    view.update(cx, |_, cx| cx.emit(peek(&id))).ok();
                }
            }
        };
        // No card pops up over the rows while a sidebar menu is open or a
        // row is being dragged (spec §2.5).
        let busy = {
            let menus = [self.menu.clone(), self.row_menu.clone()];
            let switcher = self.switcher.clone();
            move |_: &Window, cx: &App| {
                cx.has_active_drag()
                    || menus.iter().any(|menu| menu.read(cx).is_open())
                    || switcher
                        .as_ref()
                        .is_some_and(|switcher| switcher.read(cx).menu_open(cx))
            }
        };
        crate::ui::popover::hover_popover(element_id("sidebar.peek", &id), row.name.clone())
            .passive()
            .open_requested(requested)
            .suppress_hover_when(busy)
            .open_on_hover(PEEK_OPEN_DELAY, PEEK_CLOSE_DELAY)
            .placement(gpui_kit::base::Placement::Right)
            .align(gpui_kit::base::Align::Start)
            .on_open_change(opened)
            .w_full()
            .trigger(div().w_full().capture_key_down(space).child(drawn))
            .content(card)
            .into_any_element()
    }

    /// The card a peek opens: the channel, its newest posts as plain text,
    /// and Mark read and Open. Nothing until the posts are here.
    fn peek_card(
        &mut self,
        row: &ChannelRow,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let Some(peek) = self.peek.as_ref().filter(|peek| peek.channel == row.id) else {
            return div().into_any_element();
        };
        let (posts, pictured) = (&peek.posts, &peek.pictured);
        let theme = UiTheme::read(cx).clone();
        let clock = crate::settings::ClockFormat::current(cx);
        let note = if row.mentions > 0 {
            t!("sidebar-peek-mentions", count = row.mentions)
        } else {
            t!("sidebar-peek-unread")
        };
        let header = style::row(&theme, 2.)
            .child(Self::row_icon(row, &theme, theme.colors.popover, false, cx))
            .child(
                div()
                    .fill_w()
                    .truncate()
                    .text(style::UI_STRONG, theme.colors.popover_foreground, &theme)
                    .child(row.name.clone()),
            )
            .child(div().flex_shrink_0().muted(&theme).child(note));
        let posts = posts.iter().map(|post| {
            let initial = post.author.to_string();
            div()
                .flex()
                .gap(theme.space(2.))
                .child({
                    let face = Avatar::new(element_id("sidebar.peek.avatar", &post.id))
                        .size(AvatarSize::Sm)
                        .w(scaled(&theme, 20.))
                        .h(scaled(&theme, 20.))
                        .initials(initial);
                    if pictured.contains(&post.author_id) {
                        crate::avatars::with_picture(face, &post.author_id, cx)
                    } else {
                        face
                    }
                })
                .child(
                    v_flex()
                        .fill_w()
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap(theme.space(1.5))
                                .child(
                                    div()
                                        .truncate()
                                        .type_style(style::UI, &theme)
                                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                                        .text_color(theme.colors.popover_foreground)
                                        .child(post.author.clone()),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .muted(&theme)
                                        .child(clock.format(post.time)),
                                ),
                        )
                        .child(
                            div()
                                .text(style::UI, theme.colors.popover_foreground, &theme)
                                .line_clamp(3)
                                // One paragraph: the clamp counts lines, not
                                // the gaps between them.
                                .child(
                                    crate::channel::plain_text(&post.body)
                                        .split_whitespace()
                                        .collect::<Vec<_>>()
                                        .join(" "),
                                ),
                        ),
                )
        });
        let (read, open) = (row.id.clone(), row.id.clone());
        let footer = div()
            .flex()
            .justify_end()
            .gap(theme.space(2.))
            .child(
                outline_sm("sidebar.peek.read", t!("sidebar-peek-read")).on_click(
                    cx.listener(move |_, _, _, cx| cx.emit(SidebarEvent::MarkRead(read.clone()))),
                ),
            )
            .child(
                primary_sm("sidebar.peek.open", t!("sidebar-peek-open")).on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.model.selected = Some(open.clone());
                        cx.emit(SidebarEvent::Select(open.clone()));
                        window.dispatch_action(Box::new(crate::actions::FocusComposer), cx);
                        cx.notify();
                    },
                )),
            );
        crate::ui::preview_card::preview_card_popup(element_id("sidebar.peek.card", &row.id), cx)
            .w(scaled(&theme, 300.))
            // The popover keeps 4px from the row; the card wants 10.
            .ml(px(6.))
            .flex()
            .flex_col()
            .gap(theme.space(3.))
            .child(header)
            .children(posts)
            .child(footer)
            .into_any_element()
    }

    /// A category's `header`, which records where the unread ones among the
    /// `rows` right under it are in the tree's content space. Only rows in
    /// view are drawn, so the places follow from the header's and the rows'
    /// one `height`.
    fn track_unread(
        &self,
        rows: &DrawnRows,
        header: impl IntoElement,
        height: gpui_kit::Pixels,
    ) -> gpui_kit::AnyElement {
        if rows.unread.borrow().is_empty() {
            return header.into_any_element();
        }
        let height = f32::from(height);
        let (painted, scroll) = (self.painted.clone(), self.scroll.clone());
        let unread = rows.unread.clone();
        div()
            .w_full()
            .on_prepaint(move |bounds, _, _| {
                let origin = f32::from(scroll.bounds().top()) + f32::from(scroll.offset().y);
                let first = f32::from(bounds.bottom()) - origin;
                // Taken, so the copy of a header that is dragged adds none.
                painted
                    .borrow_mut()
                    .extend(unread.take().into_iter().map(|index| {
                        let top = first + index as f32 * height;
                        PaintedRow {
                            top,
                            bottom: top + height,
                        }
                    }));
            })
            .child(header)
            .into_any_element()
    }

    /// The chip that says the Unreads filter is on and turns it off.
    fn filter_chip(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        h_flex()
            .h(scaled(&theme, 24.))
            .mb(theme.space(2.))
            .px(theme.space(1.))
            .child(
                Button::new("sidebar.filter-chip")
                    .variant(ButtonVariant::Secondary)
                    .size(ButtonSize::Xs)
                    .aria_label(t!("sidebar-filter-off"))
                    .h(scaled(&theme, 22.))
                    .px(theme.space(2.))
                    .gap(theme.space(1.))
                    .rounded_full()
                    .type_style(style::META, &theme)
                    .on_click(cx.listener(|this, _, _, cx| this.set_unreads_only(false, cx)))
                    .child(t!("sidebar-unread-only"))
                    .child(glyph(
                        LucideIcon::X,
                        metrics::ICON_TINY,
                        theme.colors.secondary_foreground,
                        &theme,
                    )),
            )
    }

    /// "Color tag" and its colors, the current one ticked, and a way to
    /// take it off (#1598).
    fn tag_menu(row: &ChannelRow, cx: &App) -> MenuItem {
        let theme = UiTheme::read(cx).clone();
        let key: SharedString = crate::user_notes::tag_key(&row.id).into();
        let mut items: Vec<MenuItem> = ColorTag::ALL
            .into_iter()
            .map(|tag| {
                let key = key.clone();
                let theme = theme.clone();
                menu_commands::act_in(
                    &t!("sidebar-tag"),
                    format!("sidebar.row.tag.{}", tag.name()),
                    tag.label(),
                    move |_, _, cx| crate::user_notes::set(&key, tag.name(), cx),
                )
                .leading(move |_, _| tag.dot(&theme).into_any_element())
                .checked(row.color == Some(tag))
            })
            .collect();
        if row.color.is_some() {
            items.push(MenuItem::separator());
            items.push(menu_commands::act_in(
                &t!("sidebar-tag"),
                "sidebar.row.tag.none",
                t!("sidebar-tag-none"),
                move |_, _, cx| crate::user_notes::set(&key, "", cx),
            ));
        }
        MenuItem::submenu("sidebar.row.tag", t!("sidebar-tag"), items).icon(LucideIcon::Tag)
    }

    fn slot_icon(icon: LucideIcon, theme: &UiTheme) -> impl IntoElement + use<> {
        div()
            .size(scaled(theme, metrics::ROW_SLOT))
            .centered()
            .child(glyph(
                icon,
                metrics::ICON,
                theme.colors.sidebar_muted_foreground(),
                theme,
            ))
    }

    /// The icon slot: `#` and lock for channels, an avatar with a presence
    /// badge for people, a member count for group messages. `surface` is
    /// the row's fill, which the badge is cut out of. A `faint` icon is
    /// dimmed with its muted channel's name.
    fn row_icon(
        row: &ChannelRow,
        theme: &UiTheme,
        surface: gpui_kit::Rgba,
        faint: bool,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let icon_size = scaled(theme, metrics::ICON);
        let slot = scaled(theme, metrics::ROW_SLOT);
        let color = if faint {
            Palette::read(cx).sidebar_faint
        } else {
            theme.colors.sidebar_muted_foreground()
        };
        let boxed = div().size(slot).centered();
        let icon = match &row.kind {
            ChannelKind::Public | ChannelKind::Private if row.shared => LucideIcon::Blend,
            ChannelKind::Public => LucideIcon::Hash,
            ChannelKind::Private => LucideIcon::Lock,
            ChannelKind::Direct { .. } if row.deactivated => LucideIcon::Archive,
            ChannelKind::Group { members } => {
                let count = div()
                    .size(icon_size)
                    .rounded(theme.radius.sm)
                    .bg(theme.colors.sidebar_accent)
                    .centered()
                    .text_size(theme.text(10.))
                    .line_height(theme.text(10.))
                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                    .text_color(color)
                    .child(members.to_string());
                return boxed.child(count).into_any_element();
            }
            ChannelKind::Direct { presence } => {
                return div()
                    .relative()
                    .size(slot)
                    // A picture can't take the faint color; it fades instead.
                    .when(faint, |slot| slot.opacity(0.5))
                    .child(crate::style::with_sidebar_presence(
                        crate::avatars::small(
                            element_id("sidebar.avatar", &row.id),
                            &row.name,
                            row.person.as_deref().unwrap_or_default(),
                            cx,
                        )
                        .w(slot)
                        .h(slot)
                        .text_size(theme.text(9.)),
                        metrics::ROW_SLOT,
                        crate::style::shown_presence(*presence, row.tag),
                        surface,
                        cx,
                    ))
                    .into_any_element();
            }
        };
        boxed
            .child(lucide(icon).size(icon_size).text_color(color))
            .into_any_element()
    }

    /// "5m", "3h", "Mon" or "Dec 3": when the row's channel last had a
    /// message, when the user asked for it (#1699).
    fn row_time(
        &self,
        row: &ChannelRow,
        theme: &UiTheme,
        palette: &Palette,
        cx: &App,
    ) -> Option<gpui_kit::AnyElement> {
        if !crate::settings::get(cx).sidebar_times {
            return None;
        }
        let label = short_ago(row.active_at, &crate::clock::now())?;
        Some(
            div()
                .text_size(theme.text(11.))
                .line_height(theme.text(11.))
                .text_color(if row.unread && !row.muted {
                    theme.colors.sidebar_foreground
                } else {
                    palette.sidebar_faint
                })
                .child(label)
                .into_any_element(),
        )
    }

    fn row(&self, row: &ChannelRow, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        crate::perf::drew(crate::perf::Drawn::SidebarRow);
        let theme = UiTheme::read(cx).clone();
        let palette = Palette::read(cx);
        let selected = self.model.selected.as_ref() == Some(&row.id)
            || self.picked.iter().any(|picked| picked == &row.id);
        let strong = row.unread && !row.muted;
        let id = row.id.clone();
        let mut item = SidebarItem::new(element_id("sidebar.channel", &row.id), row.name.clone())
            .size(SidebarItemSize::Small)
            .selected(selected)
            .icon(if self.model.drafted.contains(&row.id) && !selected {
                // An unsent draft takes the icon's place, as in Mattermost
                // (#114).
                Self::slot_icon(LucideIcon::Pencil, &theme).into_any_element()
            } else {
                let surface = if selected {
                    palette.sidebar_selected
                } else {
                    theme.colors.sidebar
                };
                Self::row_icon(row, &theme, surface, row.muted && !selected, cx).into_any_element()
            })
            .type_style(if strong { style::UI_STRONG } else { style::UI }, &theme)
            .on_activate(
                cx.listener(move |this, event: &gpui_kit::ClickEvent, window, cx| {
                    if !event.is_keyboard() && event.modifiers().secondary(cx) {
                        this.toggle_picked(&id, cx);
                        return;
                    }
                    if !event.is_keyboard() && event.modifiers().shift {
                        this.pick_through(&id, cx);
                        return;
                    }
                    this.picked.clear();
                    this.model.selected = Some(id.clone());
                    cx.emit(SidebarEvent::Select(id.clone()));
                    // A click lands in the composer, as in Mattermost, so the
                    // row keeps focus (and Alt+Shift+Up/Down moves it) only
                    // when the list was reached from the keyboard.
                    if !event.is_keyboard() {
                        window.dispatch_action(Box::new(crate::actions::FocusComposer), cx);
                    }
                    cx.notify();
                }),
            );
        if !strong && !selected {
            item = item.text_color(theme.colors.sidebar_muted_foreground());
        }
        // A muted channel is the quietest text on the sidebar, at a color
        // that still reads (3:1 or more), not an opacity that may not.
        if row.muted && !selected {
            item = item.text_color(palette.sidebar_faint);
        }
        if selected {
            item = item.bg(palette.sidebar_selected);
        }
        // The status emoji follows the name, where the options button never
        // covers it, and its tooltip reads the status (#681).
        if let (None, Some(tag)) = (&row.status, row.color) {
            item = item
                .label_suffix(tag.dot(&theme))
                .label_suffix_tooltip(t!("sidebar-tag-tip", color = tag.label().to_string()));
        }
        if let Some(status) = &row.status {
            let mut tooltip = status.label();
            let until = status.until_label(
                &crate::clock::now(),
                crate::settings::ClockFormat::current(cx),
            );
            if let Some(until) = &until {
                tooltip = format!("{tooltip} · {until}");
            }
            // The tooltip is a card like a reaction's (#753): the emoji
            // large, the status under it, when it clears muted.
            let name = status.emoji.clone();
            let text: SharedString = if status.text.is_empty() {
                status.label().into()
            } else {
                status.text.clone()
            };
            let hint: Option<SharedString> = until;
            item = item
                .label_suffix(
                    style::row(&theme, 1.5)
                        .child(crate::custom_status::emoji(
                            &status.emoji,
                            scaled(&theme, metrics::ICON_SMALL),
                            cx,
                        ))
                        .when_some(row.color, |this, tag| this.child(tag.dot(&theme))),
                )
                .label_suffix_tooltip(tooltip)
                .label_suffix_tooltip_view(move |_, cx| {
                    let glyph = crate::emoji::glyph_or_code(&name);
                    let image = crate::emoji::custom_source(&name, cx);
                    crate::ui::message::emoji_tooltip(glyph, image, text.clone(), hint.clone(), cx)
                });
        }
        let mut trailing: Vec<gpui_kit::AnyElement> = Vec::new();
        // The open channel says so under its composer.
        if let Some(names) = self.typing.get(&row.id).filter(|_| !selected) {
            let label = SharedString::from(crate::channel::typing_text(names));
            trailing.push(
                div()
                    .id(element_id("sidebar.channel.typing", &row.id))
                    .aria_label(label)
                    .child(
                        // Still, not pulsing: an animation would redraw the
                        // window every frame for as long as anyone types.
                        glyph(
                            LucideIcon::MessageCircleMore,
                            metrics::ICON_SMALL,
                            theme.colors.sidebar_foreground.opacity(0.7),
                            &theme,
                        ),
                    )
                    .into_any_element(),
            );
        }
        if row.mentions > 0 {
            let badge = style::count_pill(Badge::count(row.mentions, 99), &theme);
            trailing.push(if row.urgent {
                use crate::ui::tooltip::AnchoredTooltip as _;
                div()
                    .id(element_id("sidebar.channel.urgent", &row.id))
                    .child(badge.bg(palette.sidebar_dnd).text_color(gpui_kit::white()))
                    .anchored_tooltip(|_, cx| {
                        crate::ui::tooltip::text_tooltip(t!("sidebar-urgent-mention"), cx)
                    })
                    .into_any_element()
            } else {
                badge
                    .bg(theme.colors.sidebar_badge())
                    .text_color(theme.colors.sidebar_badge_foreground())
                    .into_any_element()
            });
        } else {
            trailing.extend(self.row_time(row, &theme, &palette, cx));
        }
        if strong && row.mentions == 0 {
            let counted = row.unread_count > 0 && crate::settings::get(cx).sidebar_unread_counts;
            trailing.push(if counted {
                // Plain text, apart from the mention badge's pill (#1879).
                div()
                    .text_size(theme.text(11.))
                    .line_height(theme.text(11.))
                    .text_color(theme.colors.sidebar_foreground)
                    .mr(theme.space(1.))
                    .child(unread_count_label(row.unread_count))
                    .into_any_element()
            } else {
                div()
                    .size(theme.space(1.5))
                    .rounded_full()
                    .bg(theme.colors.sidebar_foreground)
                    .mr(theme.space(1.))
                    .into_any_element()
            });
        }
        // The count or dot hides while the row is hovered,
        // where the options button takes their place, as in Mattermost.
        if !trailing.is_empty() {
            item = item.trailing(
                style::row(&theme, 1.5)
                    .group_hover(ROW_GROUP, |style| style.invisible())
                    .children(trailing),
            );
        }
        let menu_id = row.id.clone();
        let context_id = row.id.clone();
        let pop_out_id = row.id.clone();
        // The Menu key or Shift+F10 on the focused row opens its menu.
        let place = std::rc::Rc::new(std::cell::Cell::new(gpui_kit::Bounds::default()));
        let (painted_at, key_id) = (place.clone(), row.id.clone());
        let options = sidebar_menu_action(
            element_id("sidebar.channel.options", &row.id),
            t!("sidebar-row-options", name = row.name.to_string()),
            cx,
        )
        .child(glyph(
            LucideIcon::Ellipsis,
            metrics::ICON_SMALL,
            theme.colors.sidebar_muted_foreground(),
            &theme,
        ))
        .opens_menu()
        .on_click(
            cx.listener(move |this, event: &gpui_kit::ClickEvent, window, cx| {
                // The button floats over the row, whose own click would
                // otherwise fire too and open the channel.
                cx.stop_propagation();
                this.open_row_menu(&menu_id, event.position(), window, cx)
            }),
        );
        div()
            .id(element_id("sidebar.channel.row", &row.id))
            .group(ROW_GROUP)
            .relative()
            .w_full()
            .on_prepaint(move |bounds, _, _| painted_at.set(bounds))
            .on_key_down(
                cx.listener(move |this, event: &gpui_kit::KeyDownEvent, window, cx| {
                    if crate::pointer_menu::is_menu_key(&event.keystroke) {
                        cx.stop_propagation();
                        this.open_row_menu(&key_id, place.get().bottom_left(), window, cx);
                    }
                }),
            )
            .on_mouse_down(
                gpui_kit::MouseButton::Right,
                cx.listener(move |this, event: &gpui_kit::MouseDownEvent, window, cx| {
                    this.open_row_menu(&context_id, event.position, window, cx)
                }),
            )
            // A middle click opens the channel in its own window, as it
            // opens a link in a new tab in a browser. Stopping it here keeps
            // Linux from also pasting the primary selection.
            .on_mouse_down(gpui_kit::MouseButton::Middle, {
                let id = row.id.clone();
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.middle_down = Some(id.clone());
                })
            })
            .on_mouse_up(
                gpui_kit::MouseButton::Middle,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if this.middle_down.take().as_ref() == Some(&pop_out_id) {
                        cx.emit(SidebarEvent::PopOut(pop_out_id.clone()));
                    }
                }),
            )
            .child(item)
            .child(
                // Opaque, in the row's fill under the pointer, so a long name
                // stops short of the button instead of showing through it.
                h_flex()
                    .absolute()
                    .right(theme.space(1.))
                    .top(px(1.))
                    .bottom(px(1.))
                    .pl(theme.space(1.))
                    .rounded(theme.radius.md)
                    .bg(if selected {
                        palette.sidebar_selected
                    } else {
                        theme.colors.sidebar_accent
                    })
                    .invisible()
                    .group_hover(ROW_GROUP, |style| style.visible())
                    .child(options),
            )
    }

    /// The places above the tree (`docs/specs/sidebar-places-and-switching.md`
    /// §2): Threads always, Drafts while there are drafts, drawn like
    /// channel rows with a count badge where there is something to read or
    /// finish. Listings (mentions, saved) are panels, not rows.
    fn fixed_entries(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let entry = |id: &'static str,
                     label: SharedString,
                     icon: LucideIcon,
                     count: EntryCount,
                     selected: bool,
                     opens: SidebarEvent,
                     cx: &mut Context<Self>| {
            let strong = count != EntryCount::None;
            let mut item = SidebarItem::new(id, label)
                .size(SidebarItemSize::Small)
                .selected(selected)
                .icon(Self::slot_icon(icon, &theme))
                .type_style(if strong { style::UI_STRONG } else { style::UI }, &theme);
            if selected {
                item = item.bg(Palette::read(cx).sidebar_selected);
            }
            item = item.on_activate(cx.listener(move |_, _, _, cx| cx.emit(opens.clone())));
            let badge = match count {
                EntryCount::None => None,
                // A plain count is a quiet chip in the sidebar's own colors,
                // so it reads on a dark sidebar beside a light page too.
                EntryCount::Count(count) => Some(
                    Badge::new(count.to_string())
                        .variant(BadgeVariant::Secondary)
                        .bg(theme.colors.sidebar_accent)
                        .text_color(theme.colors.sidebar_accent_foreground),
                ),
                EntryCount::Mentions(count) => Some(
                    Badge::count(count, 99)
                        .bg(theme.colors.sidebar_badge())
                        .text_color(theme.colors.sidebar_badge_foreground()),
                ),
            };
            if let Some(badge) = badge {
                let chip = div()
                    .debug_selector(move || format!("{id}.count"))
                    .child(style::count_pill(badge, &theme));
                item = if id == THREADS_ID {
                    let label = match count {
                        EntryCount::Mentions(n) => t!("threads-mention-count", count = n),
                        _ => t!("threads-unread-count", count = self.model.unread_threads),
                    };
                    item.trailing(
                        style::tipped(label.clone(), chip)
                            .id("sidebar.threads.count")
                            .role(gpui_kit::Role::Status)
                            .aria_label(label),
                    )
                } else {
                    item.trailing(chip)
                };
            } else if !selected {
                item = item.text_color(theme.colors.sidebar_muted_foreground());
            }
            item
        };
        let selected = |id: &str| self.model.selected.as_deref() == Some(id);
        let drafts = match self.model.drafts {
            0 => EntryCount::None,
            count => EntryCount::Count(count),
        };
        let mut rows = vec![entry(
            THREADS_ID,
            t!("sidebar-threads"),
            LucideIcon::MessageSquareText,
            self.model.threads_count(),
            selected(THREADS_ID),
            SidebarEvent::OpenThreads,
            cx,
        )];
        // Drafts is a place only while there is something to finish
        // (spec §2), or while its view is open.
        if self.model.drafts > 0 || selected(DRAFTS_ID) {
            rows.push(entry(
                DRAFTS_ID,
                t!("sidebar-drafts"),
                LucideIcon::FilePenLine,
                drafts,
                selected(DRAFTS_ID),
                SidebarEvent::OpenDrafts,
                cx,
            ));
        }
        v_flex()
            .gap(px(1.))
            .px(theme.space(2.))
            .pb(theme.space(3.))
            .children(rows)
    }

    /// A category's header: the collapsible trigger, which also opens the
    /// category's menu and is the handle for dragging the category.
    fn category_header(
        &self,
        category: &Category,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let open = !category.collapsed;
        let id = category.id.clone();
        let menu_id = category.id.clone();
        let turn = transition_value(
            element_id("sidebar.category.chevron", &category.id),
            if open { 1. } else { 0. },
            theme.motion.fast,
            window,
            cx,
        );
        let unread = if open {
            0
        } else {
            category
                .rows
                .iter()
                .filter(|row| row.unread && !row.muted)
                .count()
        };
        let trigger = collapsible_trigger(element_id("sidebar.category", &category.id), open, cx)
            .aria_label(category.name.clone())
            .w_full()
            .h(theme.space(6.))
            .px(theme.space(2.))
            .py(px(0.))
            .flex()
            .items_center()
            .justify_start()
            .gap(theme.space(1.))
            .text(SECTION, theme.colors.sidebar_muted_foreground(), &theme)
            // Alt+click folds or opens every category at once (#1549), as
            // Slack does with its sections.
            .on_click(
                cx.listener(move |this, event: &gpui_kit::ClickEvent, _, cx| {
                    if event.modifiers().alt {
                        this.toggle_all_categories(&id, cx)
                    } else {
                        this.toggle_category(&id, cx)
                    }
                }),
            )
            .on_mouse_down(
                gpui_kit::MouseButton::Right,
                cx.listener(move |this, event: &gpui_kit::MouseDownEvent, window, cx| {
                    this.open_category_menu(&menu_id, event.position, window, cx)
                }),
            )
            .child(
                // The chevron turns from right to down as the category opens
                // (DESIGN.md §1 motion), snapping under reduced motion.
                // Unreads does not collapse; its blank keeps the name in line.
                glyph(
                    LucideIcon::ChevronRight,
                    metrics::ICON_TINY,
                    if category.kind == CategoryKind::Unreads {
                        gpui_kit::transparent_black().into()
                    } else {
                        theme.colors.sidebar_muted_foreground()
                    },
                    &theme,
                )
                .with_transformation(gpui_kit::Transformation::rotate(
                    gpui_kit::radians(turn * std::f32::consts::FRAC_PI_2),
                )),
            )
            .child(div().truncate().child(category.name.clone()))
            .when(unread > 0, |trigger| {
                trigger.child(
                    div()
                        .flex_shrink_0()
                        .type_style(SECTION_NOTE, &theme)
                        .child(t!("sidebar-section-unread", count = unread)),
                )
            });
        // + and options show on hover, and on focus for the keyboard
        // (spec §2.4); Favorites takes nothing new.
        let add = match category.kind {
            CategoryKind::Favorites | CategoryKind::Unreads => None,
            CategoryKind::Direct => Some((t!("sidebar-new-message"), SidebarEvent::NewMessage)),
            CategoryKind::Channels | CategoryKind::Custom if self.rights.browse => {
                Some((t!("sidebar-browse-channels"), SidebarEvent::BrowseChannels))
            }
            CategoryKind::Channels | CategoryKind::Custom if self.rights.create() => {
                Some((t!("sidebar-create-channel"), SidebarEvent::CreateChannel))
            }
            CategoryKind::Channels | CategoryKind::Custom => None,
        };
        let ghost = |id: gpui_kit::ElementId, label: SharedString, glyph: LucideIcon| {
            sidebar_menu_action(id, label, cx)
                .w(scaled(&theme, 22.))
                .h(scaled(&theme, 22.))
                .child(crate::style::glyph(
                    glyph,
                    metrics::ICON_SMALL,
                    theme.colors.sidebar_muted_foreground(),
                    &theme,
                ))
        };
        let options_id = category.id.clone();
        let options = ghost(
            element_id("sidebar.category.options", &category.id),
            t!("sidebar-section-options", name = category.name.to_string()),
            LucideIcon::Ellipsis,
        )
        .opens_menu()
        .on_click(
            cx.listener(move |this, event: &gpui_kit::ClickEvent, window, cx| {
                cx.stop_propagation();
                this.open_category_menu(&options_id, event.position(), window, cx)
            }),
        );
        let add = add.map(|(label, event)| {
            ghost(
                element_id("sidebar.category.add", &category.id),
                t!(
                    "sidebar-section-add",
                    name = category.name.to_string(),
                    action = label.to_string()
                ),
                LucideIcon::Plus,
            )
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(event.clone())
            }))
        });
        // Shift+F10 or the context-menu key on the focused header opens the
        // same menu. The + and options show on hover, and while keyboard
        // focus is on the header or on them (gpuicn#187).
        let focus = window
            .use_keyed_state(
                element_id("sidebar.category.focus", &category.id),
                cx,
                |_, cx| cx.focus_handle(),
            )
            .read(cx)
            .clone();
        let place = std::rc::Rc::new(std::cell::Cell::new(gpui_kit::Bounds::default()));
        let (painted_at, key_id) = (place.clone(), category.id.clone());
        div()
            .id(element_id("sidebar.category.head", &category.id))
            .group(SECTION_GROUP)
            .track_focus(&focus)
            .relative()
            .w_full()
            .on_prepaint(move |bounds, _, _| painted_at.set(bounds))
            .on_key_down(
                cx.listener(move |this, event: &gpui_kit::KeyDownEvent, window, cx| {
                    if crate::pointer_menu::is_menu_key(&event.keystroke) {
                        let at = place.get();
                        cx.stop_propagation();
                        this.open_category_menu(&key_id, at.bottom_left(), window, cx);
                    }
                }),
            )
            .child(trigger)
            .child(
                Reveal::new(
                    element_id("sidebar.category.actions", &category.id),
                    SECTION_GROUP,
                )
                .focus_within(&focus)
                .absolute()
                .right(theme.space(1.))
                .top_0()
                .bottom_0()
                .gap(px(2.))
                .children(add)
                .when(category.kind != CategoryKind::Unreads, |row| {
                    row.child(options)
                }),
            )
    }

    fn shown_rows<'a>(&self, category: &'a Category) -> Vec<&'a ChannelRow> {
        let mut rows = shown_rows(
            category,
            self.model.selected.as_ref(),
            self.collapse_unreads,
            &self.hidden_rows,
            &self.hidden_until_new,
        );
        if self.hide_direct {
            let open = self.model.selected.as_ref();
            rows.retain(|row| open == Some(&row.id) || !row.kind.is_direct());
        }
        rows
    }

    /// `category`'s [`Self::shown_rows`], as the list draws them.
    fn drawn_rows(&self, category: &Category) -> DrawnRows {
        let shown = self.shown_rows(category);
        let open = self.model.selected.as_ref();
        DrawnRows {
            open: shown.iter().position(|row| Some(&row.id) == open),
            unread: std::rc::Rc::new(std::cell::RefCell::new(
                shown
                    .iter()
                    .enumerate()
                    .filter(|(_, row)| row.unread && !row.muted)
                    .map(|(index, _)| index)
                    .collect(),
            )),
            rows: shown
                .into_iter()
                .map(|row| DrawnRow {
                    index: category.rows.element_offset(row).unwrap_or_default(),
                    id: row.id.clone(),
                    name: row.name.clone(),
                })
                .collect(),
        }
    }

    /// The categories as one list whose rows and headers drag, or move
    /// with Alt+Shift+Up and Down (#121).
    fn sortable(&self, window: &Window, cx: &mut Context<Self>) -> Sortable {
        let view = cx.entity();
        let height = row_height(UiTheme::read(cx), window);
        // An empty Favorites is not drawn, as in Mattermost; the drag
        // handlers get model indices back through `drawn`.
        let drawn: std::rc::Rc<[usize]> = self.model.drawn_categories().collect();
        let groups = drawn
            .iter()
            .filter_map(|&index| self.model.categories.get(index).map(|cat| (index, cat)))
            .map(|(cat_ix, category)| {
                let list = self.drawn_rows(category);
                let (rows, open) = (list.rows.clone(), list.open);
                let header = {
                    let view = view.clone();
                    move |window: &mut Window, cx: &mut App| {
                        view.update(cx, |this, cx| {
                            let Some(category) = this.model.categories.get(cat_ix) else {
                                return div().into_any_element();
                            };
                            let header = this.category_header(category, window, cx);
                            this.track_unread(&list, header, height)
                        })
                    }
                };
                let view = view.clone();
                SortableGroup::new(
                    element_id("sidebar.group", &category.id),
                    category.name.clone(),
                )
                .header(header)
                .rows_in_view(rows.len(), height, open, move |index, _| {
                    let row = rows[index].clone();
                    let view = view.clone();
                    SortableRow::new(
                        element_id("sidebar.drag", &row.id),
                        row.name.clone(),
                        move |_: &mut Window, cx: &mut App| {
                            view.update(cx, |this, cx| {
                                let category = this.model.categories.get(cat_ix);
                                let row = category.and_then(|cat| cat.row(row.index, &row.id));
                                // The 1px under each row keeps the static list's spacing.
                                div()
                                    .pb(px(1.))
                                    .children(row.map(|row| this.peekable(row, cx)))
                            })
                        },
                    )
                })
            });
        let (rows, groups_moved) = (view.downgrade(), view.downgrade());
        let (rows_drawn, groups_drawn) = (drawn.clone(), drawn.clone());
        let theme = UiTheme::read(cx);
        Sortable::new("sidebar.categories", t!("sidebar-categories"))
            .gap(theme.space(3.))
            .reorder_groups(true)
            .groups(groups.collect::<Vec<_>>())
            .on_reorder(move |movement, _, cx| {
                let (Some(&from), Some(&to)) = (
                    rows_drawn.get(movement.from.group),
                    rows_drawn.get(movement.to.group),
                ) else {
                    return;
                };
                let mut movement = *movement;
                movement.from.group = from;
                movement.to.group = to;
                rows.update(cx, |this, cx| this.place_channel(&movement, cx))
                    .ok();
            })
            .on_reorder_group(move |from, to, _, cx| {
                let (Some(&from), Some(&to)) = (groups_drawn.get(from), groups_drawn.get(to))
                else {
                    return;
                };
                groups_moved
                    .update(cx, |this, cx| this.place_category(from, to, cx))
                    .ok();
            })
    }

    /// Applies a dragged or Alt+Shift-moved row to the model and asks the
    /// window to save it. Rows a category may not hold stay put.
    fn place_channel(&mut self, movement: &SortableMove, cx: &mut Context<Self>) {
        let categories = &self.model.categories;
        let (Some(from), Some(to)) = (
            categories.get(movement.from.group),
            categories.get(movement.to.group),
        ) else {
            return;
        };
        let Some(row) = self
            .shown_rows(from)
            .get(movement.from.index)
            .map(|row| (*row).clone())
        else {
            return;
        };
        if from.kind == CategoryKind::Unreads
            || (from.id != to.id && !to.kind.takes(row.kind.is_direct()))
        {
            return;
        }
        let full: Vec<SharedString> = to
            .rows
            .iter()
            .filter(|other| other.id != row.id)
            .map(|other| other.id.clone())
            .collect();
        let shown: Vec<SharedString> = self
            .shown_rows(to)
            .into_iter()
            .filter(|other| other.id != row.id)
            .map(|other| other.id.clone())
            .collect();
        let index = placed_index(&full, &shown, movement.to.index);
        let source_id = from.id.to_string();
        let category_id = to.id.clone();
        // The dragged row leaves, and the one its new category may have.
        for group in [movement.from.group, movement.to.group] {
            self.model.categories[group]
                .rows
                .retain(|other| other.id != row.id);
        }
        let channel_id = row.id.clone();
        if let Some(category) = self.model.categories.get_mut(movement.to.group) {
            let index = index.min(category.rows.len());
            category.rows.insert(index, row);
        }
        self.model_changed();
        cx.emit(SidebarEvent::Sync(Command::PlaceChannel {
            source_id,
            channel_id: channel_id.to_string(),
            category_id: category_id.to_string(),
            index,
        }));
        cx.notify();
    }

    /// Moves category `id` past the next one drawn above or below it.
    fn step_category(&mut self, id: &SharedString, up: bool, cx: &mut Context<Self>) {
        let categories = &self.model.categories;
        let drawn: Vec<usize> = self.model.drawn_categories().collect();
        let Some(at) = drawn.iter().position(|&index| &categories[index].id == id) else {
            return;
        };
        let to = if up { at.checked_sub(1) } else { Some(at + 1) };
        if let Some(&to) = to.and_then(|to| drawn.get(to)) {
            self.place_category(drawn[at], to, cx);
        }
    }

    /// Applies a dragged, Alt+Shift-moved or stepped category header.
    fn place_category(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if from >= self.model.categories.len() {
            return;
        }
        // Unreads stays on top, and the server does not know it: its
        // categories' places count from below it.
        let unreads = usize::from(
            self.model.categories.first().map(|category| category.kind)
                == Some(CategoryKind::Unreads),
        );
        if from < unreads || to < unreads {
            return;
        }
        let id = self.model.categories[from].id.clone();
        move_group(&mut self.model.categories, from, to);
        self.model_changed();
        cx.emit(SidebarEvent::Sync(Command::PlaceCategory {
            category_id: id.to_string(),
            index: to - unreads,
        }));
        cx.notify();
    }
}

/// A category's rows for one frame; only those in view are built.
struct DrawnRows {
    rows: std::rc::Rc<[DrawnRow]>,
    /// The open channel's row, drawn also out of view: Tab goes to it.
    open: Option<usize>,
    /// The unread rows the pills count.
    unread: std::rc::Rc<std::cell::RefCell<Vec<usize>>>,
}

/// One of a category's rows.
#[derive(Clone)]
struct DrawnRow {
    /// Its place among all of the category's rows.
    index: usize,
    id: SharedString,
    name: SharedString,
}

/// A channel row's height with the 1px under it, each in whole device pixels
/// as layout rounds them.
fn row_height(theme: &UiTheme, window: &Window) -> gpui_kit::Pixels {
    let scale = window.scale_factor();
    let round = |height: gpui_kit::Pixels| px((f32::from(height) * scale).round() / scale);
    round(theme.space(7.)) + round(px(1.))
}

/// Asks for the newest messages of the channel `id`, for its peek card.
fn peek(id: &SharedString) -> SidebarEvent {
    SidebarEvent::Sync(Command::Peek {
        channel_id: id.to_string(),
    })
}

/// Where a row dropped at `index` among a category's `shown` rows goes in
/// all of its rows, `full`; both leave the moved row out. Past the last
/// shown row, as on a collapsed category, it goes to the end.
fn placed_index(full: &[SharedString], shown: &[SharedString], index: usize) -> usize {
    shown
        .get(index)
        .and_then(|id| full.iter().position(|other| other == id))
        .unwrap_or(full.len())
}

impl Render for SidebarView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::drew(crate::perf::Drawn::Sidebar);
        let theme = UiTheme::read(cx).clone();
        // Last frame's unread rows give this frame's pills; this frame
        // records them again as they paint.
        let room = f32::from(scaled(&theme, PILL_ROOM));
        let unread = out_of_view(&self.painted.borrow(), &self.scroll, room);
        self.pills.set(unread);
        self.more.set(more_to_scroll(&self.scroll));
        self.painted.borrow_mut().clear();
        self.collapse_unreads = crate::settings::get(cx).collapse_unreads;
        // A peek starts below the navigation row already in the pane.
        let strip = (!self.floating && !self.navigation.sidebar_hidden).then(|| {
            crate::ui::title_bar::window_drag_area(
                "sidebar.navigation.drag",
                h_flex()
                    .id("sidebar.navigation")
                    .h(scaled(&theme, metrics::HEADER_HEIGHT))
                    .w_full()
                    .border_b(style::hairline())
                    .border_color(theme.colors.sidebar_border)
                    .child(crate::chrome::navigation(self.navigation, cx)),
                window,
                cx,
            )
        });
        // As a narrow window's drawer: a top row that clears the macOS
        // window controls and holds an explicit Close (#2161).
        let drawer_top =
            (!self.floating && self.navigation.sidebar_hidden && !gpui_kit::is_mobile())
                .then(|| self.drawer_top(window, cx));
        let header = div().id("sidebar.header").child(self.header(cx));
        let top = v_flex()
            .children(strip)
            .children(drawer_top)
            .child(header)
            .child(self.jump_row(cx))
            .when(!self.model.loading, |top| top.child(self.fixed_entries(cx)));
        let mut sidebar = Sidebar::new("sidebar", t!("sidebar-channels"))
            .roving_focus(true)
            .track_scroll(&self.scroll)
            .header_padding(px(0.))
            .footer_padding(px(0.))
            .header(top)
            .overlay(self.edges(unread, cx))
            .footer(
                div()
                    // The call's bar goes here, drawn by the window.
                    .children(crate::calls::bar_room(cx))
                    .child(self.footer(cx)),
            );
        if self.model.loading {
            for (label, rows) in [
                (t!("sidebar-favorites"), 2),
                (t!("sidebar-channels"), 4),
                (t!("sidebar-direct-messages"), 3),
            ] {
                sidebar = sidebar.child(
                    v_flex()
                        .pb(theme.space(3.))
                        .child(
                            h_flex()
                                .h(theme.space(6.))
                                .px(theme.space(2.))
                                .text(SECTION, theme.colors.sidebar_muted_foreground(), &theme)
                                .child(label),
                        )
                        .children((0..rows).map(|row| sidebar_menu_skeleton(row % 2 == 0, cx))),
                );
            }
            return sidebar;
        }
        if self.unreads_only {
            sidebar = sidebar.child(self.filter_chip(cx));
            let height = row_height(&theme, window);
            // The filtered list leaves rows out, so it does not reorder.
            let open = self.model.selected.as_ref();
            for (cat_ix, category) in self.filtered().categories.iter().enumerate() {
                // Every row in it is hidden, so its heading goes too.
                let hidden = |row: &ChannelRow| open != Some(&row.id) && self.out_of_sight(row);
                if category.rows.iter().all(hidden) {
                    continue;
                }
                let list = self.drawn_rows(category);
                let header = self.category_header(category, window, cx);
                let header = self.track_unread(&list, header, height);
                let (rows, ids) = (list.rows.clone(), list.rows);
                let view = cx.entity();
                sidebar = sidebar.child(
                    v_flex()
                        // The last row has its own 1px under it.
                        .pb(theme.space(3.) - px(1.))
                        .child(header)
                        .child(
                            RowsInView::new(
                                element_id("sidebar.unreads", &category.id),
                                rows.len(),
                                height,
                                move |index, _| element_id("sidebar.channel", &ids[index].id),
                                move |index, _, cx| {
                                    view.update(cx, |this, cx| {
                                        let row = &rows[index];
                                        let shown = this.filtered();
                                        let category = shown.categories.get(cat_ix);
                                        let row =
                                            category.and_then(|cat| cat.row(row.index, &row.id));
                                        div().children(row.map(|row| this.peekable(row, cx)))
                                    })
                                },
                            )
                            .keep(list.open),
                        ),
                );
            }
        } else {
            sidebar = sidebar.child(
                div()
                    .key_context(crate::actions::SIDEBAR_SORTABLE)
                    .child(self.sortable(window, cx)),
            );
        }
        // Under the filter with nothing to read, only the open channel is
        // left; say so rather than look broken.
        if self.unreads_only && self.shown().caught_up() {
            sidebar = sidebar.child(div().pt(theme.space(4.)).child(style::empty_state(
                LucideIcon::CircleCheck,
                t!("sidebar-caught-up"),
                t!("sidebar-caught-up-hint"),
                cx,
            )));
        }
        // This sentinel paints after every row: when the rows just painted call for
        // other pills or fades than this frame drew (the first frame, a
        // resize, a row turning unread), draw again.
        let (painted, scroll, pills, more, view) = (
            self.painted.clone(),
            self.scroll.clone(),
            self.pills.clone(),
            self.more.clone(),
            cx.weak_entity(),
        );
        sidebar = sidebar.child(
            div()
                .flex_shrink_0()
                .h(px(1.))
                .on_prepaint(move |_, _, cx| {
                    let now = out_of_view(&painted.borrow(), &scroll, room);
                    let more_now = more_to_scroll(&scroll);
                    if now != pills.get() || more_now != more.get() {
                        pills.set(now);
                        more.set(more_now);
                        // Not during the paint itself: that frame is done.
                        let view = view.clone();
                        cx.defer(move |cx| {
                            view.update(cx, |_, cx| cx.notify()).ok();
                        });
                    }
                }),
        );
        sidebar.child(crate::pointer_menu::host(
            &self.row_menu,
            t!("sidebar-channel-options"),
        ))
    }
}

/// The Unreads filter's top group's id; no server category has it.
const IMPORTANT_ID: &str = "matty-important";
/// The Unreads filter's group of mentions in muted channels (#2168).
const MUTED_MENTIONS_ID: &str = "matty-muted-mentions";

/// A row that asks for the user: a mention, or an unread direct or group
/// message, which is written to them whether it names them or not.
fn asks_for_user(row: &ChannelRow) -> bool {
    row.mentions > 0 || row.unread && !row.muted && row.kind.is_direct()
}

/// Whether screen sharing mode hides direct and group messages now
/// (#1822).
fn hides_direct(cx: &App) -> bool {
    crate::user_notes::sharing(cx) && crate::settings::get(cx).sharing_hides_direct
}

/// The rows a category shows: all of them when open, and only unread or
/// mentioning rows and the open channel when collapsed, as Mattermost
/// does. With `collapse_unreads`, as Mattermost's "Collapse category with
/// unread channels", a collapsed category shows only the open channel. A row
/// in `hidden` shows only while open or mentioning the user (#1676).
fn shown_rows<'a>(
    category: &'a Category,
    selected: Option<&SharedString>,
    collapse_unreads: bool,
    hidden: &std::collections::HashSet<String>,
    until_new: &std::collections::HashSet<String>,
) -> Vec<&'a ChannelRow> {
    category
        .rows
        .iter()
        .filter(|row| {
            !category.collapsed
                || ((row.unread || row.mentions > 0) && !collapse_unreads)
                || selected == Some(&row.id)
        })
        .filter(|row| selected == Some(&row.id) || !is_hidden(row, hidden, until_new))
        .collect()
}

/// Whether the user hid `row` (#1676), and nothing in it brings it back.
fn is_hidden(
    row: &ChannelRow,
    hidden: &std::collections::HashSet<String>,
    until_new: &std::collections::HashSet<String>,
) -> bool {
    let id = row.id.as_ref();
    hidden.contains(id) && row.mentions == 0 && !(row.unread && until_new.contains(id))
}

/// The category a user filed `channel_id` in by hand, a custom one or
/// Favorites, for a new channel made like it (#1688); `None` while it sits
/// in the default Channels.
pub fn filed_in(categories: &[Category], channel_id: &str) -> Option<SharedString> {
    categories
        .iter()
        .find(|category| {
            matches!(
                category.kind,
                CategoryKind::Custom | CategoryKind::Favorites
            ) && category
                .rows
                .iter()
                .any(|row| row.id.as_ref() == channel_id)
        })
        .map(|category| category.id.clone())
}

/// Where the category rules file channels (#1682): each target
/// category's id with the channels to move there. Only channels still in
/// the default Channels category move, and never one filed before (in
/// `done`), so a channel the user put back stays put. A rule whose
/// category this team lacks does nothing; the first matching rule wins.
pub fn ruled_moves(
    categories: &[Category],
    rules: &[crate::settings::CategoryRule],
    done: &[String],
) -> Vec<(SharedString, Vec<SharedString>)> {
    let mut moves: Vec<(SharedString, Vec<SharedString>)> = Vec::new();
    if rules.is_empty() {
        return moves;
    }
    let rows = categories
        .iter()
        .filter(|category| category.kind == CategoryKind::Channels)
        .flat_map(|category| category.rows.iter())
        .filter(|row| !row.kind.is_direct())
        .filter(|row| !done.iter().any(|id| id == row.id.as_ref()));
    for row in rows {
        let names = row.names();
        let Some(rule) = rules
            .iter()
            .find(|rule| names.iter().any(|name| name.starts_with(&rule.prefix)))
        else {
            continue;
        };
        let Some(target) = categories.iter().find(|category| {
            category.kind == CategoryKind::Custom
                && category.name.to_lowercase() == rule.category.to_lowercase()
        }) else {
            continue;
        };
        match moves.iter_mut().find(|(id, _)| *id == target.id) {
            Some((_, ids)) => ids.push(row.id.clone()),
            None => moves.push((target.id.clone(), vec![row.id.clone()])),
        }
    }
    moves
}

/// An unread count as a row shows it: "99+" past 99 (#1879).
fn unread_count_label(count: usize) -> SharedString {
    if count > 99 {
        "99+".into()
    } else {
        count.to_string().into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unread_counts_cap_at_ninety_nine() {
        assert_eq!(unread_count_label(7), "7");
        assert_eq!(unread_count_label(99), "99");
        assert_eq!(unread_count_label(250), "99+");
    }

    /// The unread buttons float over the list without taking room from it,
    /// a click brings the row clear of them, and the list fades only at an
    /// edge with more past it.
    #[gpui_kit::test]
    fn unread_buttons_float_on_the_lists_fades(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let with_unread = |unread: &[usize]| {
            let mut model = crate::preview::sidebar();
            model.categories.truncate(1);
            model.categories[0].collapsed = false;
            model.categories[0].rows = (0..60)
                .map(|ix| {
                    let row =
                        ChannelRow::new(format!("c{ix}"), format!("Row {ix}"), ChannelKind::Public);
                    if unread.contains(&ix) {
                        row.unread()
                    } else {
                        row
                    }
                })
                .collect();
            model.selected = Some("c0".into());
            model
        };
        let model = with_unread(&[40]);
        let (view, cx) = cx.add_window_view(|_, cx| SidebarView::new("Matty", model, cx));
        cx.simulate_resize(gpui_kit::size(px(260.), px(700.)));
        let draw = |cx: &mut gpui_kit::VisualTestContext| {
            for _ in 0..3 {
                cx.run_until_parked();
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
        };
        let list = |cx: &mut gpui_kit::VisualTestContext| {
            view.read_with(cx, |view, _| view.scroll.bounds())
        };
        draw(cx);
        let floating = list(cx);
        let pill = cx
            .debug_bounds("sidebar.pill-below")
            .expect("1 unread below");
        assert!(floating.contains(&pill.center()), "over the list");
        assert!(cx.debug_bounds("sidebar.pill-above").is_none());
        assert!(cx.debug_bounds("sidebar.fade-below").is_some());
        assert!(
            cx.debug_bounds("sidebar.fade-above").is_none(),
            "at the top"
        );

        cx.simulate_click(pill.center(), Default::default());
        draw(cx);
        let (row, top) = view.read_with(cx, |view, _| {
            let painted = view.painted.borrow();
            assert_eq!(painted.len(), 1);
            (painted[0].clone(), -f32::from(view.scroll.offset().y))
        });
        assert!(
            row.bottom <= top + f32::from(floating.size.height) - PILL_ROOM,
            "the row is clear of where the button was"
        );
        assert!(cx.debug_bounds("sidebar.pill-below").is_none());
        assert!(cx.debug_bounds("sidebar.fade-above").is_some());

        view.update(cx, |view, cx| {
            let end = view.scroll.max_offset().y;
            view.scroll.set_offset(gpui_kit::point(px(0.), -end));
            cx.notify();
        });
        draw(cx);
        assert!(cx.debug_bounds("sidebar.pill-above").is_some());
        assert!(
            cx.debug_bounds("sidebar.fade-below").is_none(),
            "at the end"
        );
        assert_eq!(list(cx), floating, "the buttons take no room");
    }

    /// Rows out of view are not drawn, so the pills' places for them come
    /// from the row height: they are where the rows show once scrolled to.
    #[gpui_kit::test]
    fn unread_rows_are_placed_where_they_draw(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::test::TestQueryExt as _;
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let rows = |range: std::ops::Range<usize>| -> Vec<ChannelRow> {
            range
                .map(|ix| {
                    let row =
                        ChannelRow::new(format!("c{ix}"), format!("Row {ix}"), ChannelKind::Public);
                    if ix % 4 == 1 { row.unread() } else { row }
                })
                .collect()
        };
        let model = SidebarModel {
            selected: Some("c1".into()),
            categories: vec![
                Category::new("one", "One", rows(0..30)),
                Category::new("two", "Two", rows(30..400)),
            ],
            ..Default::default()
        };
        let (view, cx) = cx.add_window_view(|_, cx| SidebarView::new("Matty", model, cx));
        cx.simulate_resize(gpui_kit::size(px(260.), px(700.)));
        for (zoom, unreads_only) in [(1., false), (1.1, false), (1.37, true)] {
            cx.update(|_, cx| {
                let mut theme = UiTheme::read(cx).clone();
                theme.spacing.unit = px(4. * zoom);
                theme.text_scale = zoom;
                UiTheme::set(cx, theme);
            });
            view.update(cx, |view, cx| view.set_unreads_only(unreads_only, cx));
            for (index, row) in [(0, 1), (7, 29), (8, 33), (99, 397)] {
                let place = view.read_with(cx, |view, _| view.painted.borrow().get(index).cloned());
                let top = place.map_or(0., |place| place.top - 100.);
                view.update(cx, |view, cx| {
                    view.scroll
                        .set_offset(gpui_kit::point(px(0.), px(-top.max(0.))));
                    cx.notify();
                });
                for _ in 0..3 {
                    cx.run_until_parked();
                    cx.update(|window, cx| window.draw(cx).clear(cx));
                }
                let label = format!("Row {row}");
                let drawn = cx.update(|window, _| {
                    let rows = window.find_all_by_role(gpui_kit::Role::Button);
                    let row = rows.iter().find(|row| {
                        row.label()
                            .is_some_and(|name| name.split(',').next() == Some(&label))
                    });
                    row.map(|row| row.bounds())
                });
                let drawn = drawn.unwrap_or_else(|| panic!("{label} is drawn at {zoom}"));
                view.read_with(cx, |view, _| {
                    let place = &view.painted.borrow()[index];
                    let origin = view.scroll.bounds().top() + view.scroll.offset().y;
                    let top = f32::from(drawn.top() - origin);
                    assert!(
                        (place.top - top).abs() < 0.01,
                        "{label} at {zoom}: {place:?}, {top}"
                    );
                    let bottom = f32::from(drawn.bottom() - origin) + 1.;
                    assert!(
                        (place.bottom - bottom).abs() < 0.01,
                        "{label} at {zoom}: {bottom}"
                    );
                });
            }
        }
    }

    /// The same numbers for the same seed (xorshift).
    struct Random(u64);

    impl Random {
        fn below(&mut self, end: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % end.max(1) as u64) as usize
        }

        fn one_in(&mut self, times: usize) -> bool {
            self.below(times) == 0
        }

        /// A row of the model, as its category and its place in it.
        fn row(&mut self, model: &SidebarModel) -> Option<(usize, usize)> {
            let category = self.below(model.categories.len());
            let rows = model.categories[category].rows.len();
            (rows > 0).then(|| (category, self.below(rows)))
        }
    }

    /// What a person can tell of the sidebar: the rows in view and where
    /// they are, the one with the keyboard, how far it is scrolled, the open
    /// channel, and the channels in order.
    #[derive(Debug, PartialEq)]
    struct Seen {
        rows: Vec<(String, [i32; 4])>,
        focused: Vec<String>,
        scroll: i32,
        unread: [Option<usize>; 2],
        selected: Option<SharedString>,
        order: Vec<Vec<SharedString>>,
    }

    fn seen(view: &Entity<SidebarView>, cx: &mut gpui_kit::VisualTestContext) -> Seen {
        use gpui_kit::test::TestQueryExt as _;
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let viewport = view.read_with(cx, |view, _| view.scroll.bounds());
        let (rows, focused) = cx.update(|window, _| {
            let buttons = window.find_all_by_role(gpui_kit::Role::Button);
            let name = |label: Option<&str>| label.unwrap_or_default().to_owned();
            let focused = buttons
                .iter()
                .filter(|button| button.focused() == Some(true));
            let focused = focused.map(|button| name(button.label())).collect();
            let shown = buttons.iter().filter(|button| {
                let bounds = button.bounds();
                bounds.intersects(&viewport) && bounds.size.height > px(0.)
            });
            let place = |bounds: gpui_kit::Bounds<gpui_kit::Pixels>| {
                [
                    bounds.left(),
                    bounds.top(),
                    bounds.size.width,
                    bounds.size.height,
                ]
                .map(|side| (f32::from(side) * 10.).round() as i32)
            };
            let mut rows: Vec<_> = shown
                .map(|button| (name(button.label()), place(button.bounds())))
                .collect();
            rows.sort_by_key(|(_, [left, top, ..])| (*top, *left));
            (rows, focused)
        });
        view.read_with(cx, |view, _| Seen {
            rows,
            focused,
            scroll: (f32::from(view.scroll.offset().y) * 10.).round() as i32,
            unread: {
                let (above, below) = view.pills.get();
                [above, below].map(|pill| pill.map(|pill| pill.count))
            },
            selected: view.model.selected.clone(),
            order: view
                .model
                .categories
                .iter()
                .map(|category| category.rows.iter().map(|row| row.id.clone()).collect())
                .collect(),
        })
    }

    /// Only the rows in view are built, except for a screen reader, which
    /// gets them all. Whatever a person does, with the pointer, the wheel or
    /// the keyboard, and whatever arrives meanwhile, both show and do the same.
    #[gpui_kit::test]
    fn rows_left_out_change_nothing_a_person_can_tell(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::{Modifiers, MouseButton, point};
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
            crate::actions::bind(cx);
        });
        for seed in [5_u64, 7] {
            let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let mut made = 0;
            let mut row = |random: &mut Random| {
                made += 1;
                let mut row = ChannelRow::new(
                    format!("c{made}"),
                    format!("Row {made}"),
                    ChannelKind::Public,
                );
                row.unread = random.one_in(6);
                row.muted = random.one_in(9);
                row
            };
            let categories = (0..2 + random.below(4)).map(|index| {
                let count = match random.below(4) {
                    0 => random.below(4),
                    _ => 10 + random.below(10),
                };
                let rows = (0..count).map(|_| row(&mut random)).collect();
                let mut category =
                    Category::new(format!("g{index}"), format!("Group {index}"), rows);
                category.kind = CategoryKind::Custom;
                category
            });
            let mut model = SidebarModel {
                categories: categories.collect(),
                ..Default::default()
            };
            model.selected = random
                .row(&model)
                .map(|(category, row)| model.categories[category].rows[row].id.clone());
            let mut sides: Vec<_> = [false, true]
                .into_iter()
                .map(|all| {
                    let model = model.clone();
                    let window = cx.add_window(|_, cx| SidebarView::new("Matty", model, cx));
                    let view = window.root(cx).unwrap();
                    let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
                    cx.simulate_resize(gpui_kit::size(px(260.), px(500.)));
                    if all {
                        cx.simulate_accessibility_activation();
                    }
                    (view, cx)
                })
                .collect();
            let mut log = Vec::new();
            for step in 0..15 {
                let [now, all] = [0, 1].map(|side| {
                    let (view, cx) = &mut sides[side];
                    seen(view, cx)
                });
                assert_eq!(now, all, "seed {seed}, before step {step}: {log:#?}");
                let model = sides[0].0.read_with(cx, |view, _| view.model.clone());
                let channels: Vec<_> = now
                    .rows
                    .iter()
                    .filter(|(name, _)| name.starts_with("Row "))
                    .collect();
                let place = |random: &mut Random| {
                    let (_, [left, top, width, height]) =
                        channels.get(random.below(channels.len()))?;
                    let x = (*left as f32 + *width as f32 / 3.) / 10.;
                    let y = (*top as f32 + *height as f32 * random.below(9) as f32 / 9.) / 10.;
                    (y > 60. && y < 440.).then(|| point(px(x), px(y)))
                };
                let mut changed = model.clone();
                match random.below(20) {
                    0..7 => {
                        let keys = [
                            "tab",
                            "shift-tab",
                            "down",
                            "down",
                            "down",
                            "up",
                            "up",
                            "home",
                            "end",
                            "pagedown",
                            "pageup",
                            "alt-shift-down",
                            "alt-shift-up",
                            "enter",
                            "escape",
                            "left",
                            "right",
                            "r",
                        ];
                        let key = keys[random.below(keys.len())];
                        let mut times = 1 + random.below(6);
                        if key.ends_with("tab") {
                            // Out of the rows. Back in, it goes to the open
                            // channel when the last row used is not drawn.
                            let on_row = now.focused.iter().any(|name| name.starts_with("Row "));
                            times = usize::from(on_row);
                        }
                        log.push(format!("{key} x{times}"));
                        for (_, cx) in &mut sides {
                            // Keys go to the active window only.
                            cx.update(|window, _| window.activate_window());
                            cx.run_until_parked();
                            for _ in 0..times {
                                cx.simulate_keystrokes(key);
                            }
                        }
                    }
                    7..10 => {
                        let by = random.below(1600) as f32 - 800.;
                        log.push(format!("wheel {by}"));
                        for (_, cx) in &mut sides {
                            cx.simulate_event(gpui_kit::ScrollEvent {
                                position: point(px(100.), px(250.)),
                                delta: gpui_kit::ScrollDelta::Pixels(point(px(0.), px(by))),
                                ..Default::default()
                            });
                        }
                    }
                    10 => {
                        let Some(at) = place(&mut random) else {
                            continue;
                        };
                        log.push(format!("click {at:?}"));
                        for (_, cx) in &mut sides {
                            cx.simulate_click(at, Modifiers::none());
                        }
                    }
                    11..13 => {
                        // Dragged, over other rows and maybe with the wheel.
                        let (Some(from), Some(to)) = (place(&mut random), place(&mut random))
                        else {
                            continue;
                        };
                        let wheel = random.one_in(2).then(|| random.below(1200) as f32 - 600.);
                        log.push(format!("drag {from:?} to {to:?} wheel {wheel:?}"));
                        for (_, cx) in &mut sides {
                            let left = MouseButton::Left;
                            cx.simulate_mouse_down(from, left, Modifiers::none());
                            cx.simulate_mouse_move(
                                from + point(px(0.), px(9.)),
                                left,
                                Modifiers::none(),
                            );
                            if let Some(by) = wheel {
                                cx.simulate_event(gpui_kit::ScrollEvent {
                                    position: to,
                                    delta: gpui_kit::ScrollDelta::Pixels(point(px(0.), px(by))),
                                    ..Default::default()
                                });
                                cx.run_until_parked();
                            }
                            for _ in 0..2 {
                                cx.simulate_mouse_move(to, left, Modifiers::none());
                                cx.run_until_parked();
                            }
                            cx.simulate_mouse_up(to, left, Modifiers::none());
                        }
                    }
                    13 => {
                        let Some((category, at)) = random.row(&model) else {
                            continue;
                        };
                        let id = model.categories[category].rows[at].id.clone();
                        log.push(format!("open {id}"));
                        for (view, cx) in &mut sides {
                            view.update(cx, |view, cx| view.select(Some(id.clone()), cx));
                        }
                    }
                    14 => {
                        let on = random.one_in(2);
                        log.push(format!("unreads only {on}"));
                        for (view, cx) in &mut sides {
                            // From its button, which takes the keyboard.
                            cx.update(|window, cx| window.blur(cx));
                            view.update(cx, |view, cx| view.set_unreads_only(on, cx));
                        }
                    }
                    15 => {
                        let height = 300. + random.below(500) as f32;
                        log.push(format!("height {height}"));
                        for (_, cx) in &mut sides {
                            cx.simulate_resize(gpui_kit::size(px(260.), px(height)));
                        }
                    }
                    what => {
                        let Some((category, at)) = random.row(&model) else {
                            continue;
                        };
                        let to = random.below(changed.categories.len());
                        match what {
                            16 => {
                                let row = &mut changed.categories[category].rows[at];
                                row.unread = !row.unread;
                                log.push(format!("unread {}", row.id));
                            }
                            17 => {
                                // A post moves it up, or it changes category.
                                let row = changed.categories[category].rows.remove(at);
                                log.push(format!("{} moves to {to}", row.id));
                                if to != category && now.focused == [row.name.as_ref()] {
                                    // Out of view it would lose the keyboard.
                                    for (_, cx) in &mut sides {
                                        cx.update(|window, cx| window.blur(cx));
                                    }
                                }
                                let rows = &mut changed.categories[to].rows;
                                rows.insert(random.below(rows.len() + 1), row);
                            }
                            18 => {
                                let gone = changed.categories[category].rows.remove(at);
                                log.push(format!("{} goes", gone.id));
                                let rows = &mut changed.categories[to].rows;
                                rows.insert(random.below(rows.len() + 1), row(&mut random));
                            }
                            _ => {
                                let category = &mut changed.categories[to];
                                category.collapsed = !category.collapsed;
                                log.push(format!("fold {}", category.id));
                            }
                        }
                        for (view, cx) in &mut sides {
                            let changed = changed.clone();
                            view.update(cx, |view, cx| view.set_model(changed, cx));
                        }
                    }
                }
            }
        }
    }

    /// The copy of a category's header that follows the pointer while it is
    /// dragged has no rows under it, so its unread ones count once.
    #[gpui_kit::test]
    fn a_dragged_category_counts_its_unread_rows_once(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::{Modifiers, MouseButton, test::TestQueryExt as _};
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let unread = |id: &str| ChannelRow::new(id, id, ChannelKind::Public).unread();
        let model = SidebarModel {
            categories: vec![
                Category::new("one", "One", vec![unread("a"), unread("b")]),
                Category::new("two", "Two", vec![unread("c")]),
            ],
            ..Default::default()
        };
        let (view, cx) = cx.add_window_view(|_, cx| SidebarView::new("Matty", model, cx));
        let draw = |cx: &mut gpui_kit::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        };
        draw(cx);
        let header = cx.update(|window, _| window.find_by_label("One").bounds().center());
        let left = MouseButton::Left;
        cx.simulate_mouse_down(header, left, Modifiers::none());
        for y in [10., 60.] {
            let to = header + gpui_kit::point(px(0.), px(y));
            cx.simulate_mouse_move(to, left, Modifiers::none());
            view.update(cx, |_, cx| cx.notify());
            draw(cx);
        }
        assert!(cx.update(|_, cx| cx.has_active_drag()));
        view.read_with(cx, |view, _| assert_eq!(view.painted.borrow().len(), 3));
    }

    #[test]
    fn read_except_mentions_keeps_mentions_people_muted_and_hidden() {
        let mut quiet = ChannelRow::new("c1", "Quiet", ChannelKind::Public).unread();
        quiet.mentions = 0;
        let mut mentioned = ChannelRow::new("c2", "Mentioned", ChannelKind::Private).unread();
        mentioned.mentions = 2;
        let mut muted = ChannelRow::new("c3", "Muted", ChannelKind::Public).unread();
        muted.muted = true;
        let hidden = ChannelRow::new("c4", "Hidden", ChannelKind::Public).unread();
        let dm = ChannelRow::new(
            "d1",
            "Ada",
            ChannelKind::Direct {
                presence: Presence::Online,
            },
        )
        .unread();
        let read = ChannelRow::new("c5", "Read", ChannelKind::Public);
        let mut model = SidebarModel {
            categories: vec![Category::new(
                "channels",
                "Channels",
                vec![quiet, mentioned, muted, hidden, dm, read],
            )],
            ..SidebarModel::default()
        };
        let hidden: std::collections::HashSet<String> = ["c4".to_string()].into();
        let ids = model.unread_without_mentions(&hidden);
        assert_eq!(ids, vec![SharedString::from("c1")]);
        model.mark_read(&ids);
        assert!(model.unread_without_mentions(&hidden).is_empty());
        assert!(model.rows().any(|row| row.id == "c2" && row.unread));
    }

    #[test]
    fn row_times_shrink_to_minutes_hours_weekdays_then_dates() {
        let now: jiff::Zoned = "2026-12-10T12:00:00+00:00[UTC]".parse().unwrap();
        let at = |text: &str| {
            let at: jiff::Zoned = text.parse().unwrap();
            short_ago(at.timestamp().as_millisecond(), &now).map(|label| label.to_string())
        };
        assert_eq!(short_ago(0, &now), None);
        assert_eq!(at("2026-12-10T11:59:30+00:00[UTC]").as_deref(), Some("now"));
        assert_eq!(at("2026-12-10T11:55:00+00:00[UTC]").as_deref(), Some("5m"));
        assert_eq!(at("2026-12-10T09:00:00+00:00[UTC]").as_deref(), Some("3h"));
        assert_eq!(at("2026-12-07T09:00:00+00:00[UTC]").as_deref(), Some("Mon"));
        assert_eq!(
            at("2026-11-23T09:00:00+00:00[UTC]").as_deref(),
            Some("Nov 23")
        );
        assert_eq!(
            at("2025-11-23T09:00:00+00:00[UTC]").as_deref(),
            Some("Nov 2025")
        );
    }

    #[test]
    fn a_channel_made_like_another_follows_only_a_hand_filed_category() {
        let mut projects = Category::new(
            "p",
            "Projects",
            vec![ChannelRow::new("a", "proj-alpha", ChannelKind::Public)],
        );
        projects.kind = CategoryKind::Custom;
        let categories = vec![
            Category::new(
                "c",
                "Channels",
                vec![ChannelRow::new("b", "town-square", ChannelKind::Public)],
            ),
            projects,
        ];
        assert_eq!(filed_in(&categories, "a"), Some("p".into()));
        assert_eq!(filed_in(&categories, "b"), None);
    }

    #[test]
    fn rules_file_new_channels_by_name_once() {
        let rule = |prefix: &str, category: &str| crate::settings::CategoryRule {
            prefix: prefix.into(),
            category: category.into(),
        };
        let mut projects = Category::new("p", "Projects", vec![]);
        projects.kind = CategoryKind::Custom;
        let categories = vec![
            Category::new(
                "c",
                "Channels",
                vec![
                    ChannelRow::new("a", "proj-alpha", ChannelKind::Public),
                    ChannelRow::new("b", "Proj-Beta", ChannelKind::Private),
                    ChannelRow::new("c", "town-square", ChannelKind::Public),
                    ChannelRow::new("d", "ops-pager", ChannelKind::Public),
                ],
            ),
            projects,
        ];
        let rules = [rule("proj-", "projects"), rule("ops-", "Ops")];
        assert_eq!(
            ruled_moves(&categories, &rules, &[]),
            vec![("p".into(), vec!["a".into(), "b".into()])]
        );
        assert_eq!(
            ruled_moves(&categories, &rules, &["a".to_string()]),
            vec![("p".into(), vec!["b".into()])]
        );
    }

    #[test]
    fn a_collapsed_category_can_hide_its_unread_rows_too() {
        let mut category = Category::new(
            "c",
            "Channels",
            vec![
                ChannelRow::new("a", "a", ChannelKind::Public),
                ChannelRow::new("b", "b", ChannelKind::Public).unread(),
                ChannelRow::new("c", "c", ChannelKind::Public).mentions(1),
                ChannelRow::new("d", "d", ChannelKind::Public),
            ],
        );
        // A mention the read mark has not caught up with still shows, as
        // the badge counts it.
        category.rows[2].unread = false;
        category.collapsed = true;
        let ids = |rows: Vec<&ChannelRow>| {
            rows.iter()
                .map(|row| row.id.to_string())
                .collect::<Vec<_>>()
        };
        let open = SharedString::from("d");
        let none = std::collections::HashSet::new();
        assert_eq!(
            ids(shown_rows(&category, Some(&open), false, &none, &none)),
            ["b", "c", "d"]
        );
        assert_eq!(
            ids(shown_rows(&category, Some(&open), true, &none, &none)),
            ["d"]
        );
        category.collapsed = false;
        assert_eq!(
            ids(shown_rows(&category, None, true, &none, &none)),
            ["a", "b", "c", "d"]
        );
        // Hidden rows show while open or mentioning the user.
        let hidden = ["a", "c", "d"].map(String::from).into_iter().collect();
        assert_eq!(
            ids(shown_rows(&category, Some(&open), true, &hidden, &none)),
            ["b", "c", "d"]
        );
        // A row hidden until something new shows once it is unread (#1863).
        let hidden = ["a", "b", "c", "d"].map(String::from).into_iter().collect();
        let until_new = ["a", "b"].map(String::from).into_iter().collect();
        assert_eq!(
            ids(shown_rows(&category, None, false, &hidden, &until_new)),
            ["b", "c"]
        );
    }

    #[test]
    fn rows_dropped_among_shown_rows_land_between_the_same_rows_in_the_full_list() {
        let ids = |ids: &[&str]| {
            ids.iter()
                .map(|id| SharedString::from(*id))
                .collect::<Vec<_>>()
        };
        let full = ids(&["a", "b", "c", "d"]);
        // An open category shows every row: the index is unchanged.
        assert_eq!(placed_index(&full, &full, 0), 0);
        assert_eq!(placed_index(&full, &full, 2), 2);
        assert_eq!(placed_index(&full, &full, 4), 4);
        // A collapsed one shows only b and d: before d is before d.
        let shown = ids(&["b", "d"]);
        assert_eq!(placed_index(&full, &shown, 0), 1);
        assert_eq!(placed_index(&full, &shown, 1), 3);
        // Past the last shown row, or into an empty group, is the end.
        assert_eq!(placed_index(&full, &shown, 2), 4);
        assert_eq!(placed_index(&full, &[], 0), 4);
    }

    #[test]
    fn favorite_moves_rows_between_categories() {
        fn kind(mut category: Category, kind: CategoryKind) -> Category {
            category.kind = kind;
            category
        }
        let mut model = SidebarModel {
            categories: vec![
                // Ids as the server names them, per user and team.
                kind(
                    Category::new("favorites_u_t", "Favorites", vec![]),
                    CategoryKind::Favorites,
                ),
                Category::new(
                    "channels_u_t",
                    "Channels",
                    vec![
                        ChannelRow::new("a", "a", ChannelKind::Public),
                        ChannelRow::new("b", "b", ChannelKind::Public),
                    ],
                ),
                kind(
                    Category::new(
                        "direct_messages_u_t",
                        "Direct messages",
                        vec![ChannelRow::new(
                            "d",
                            "Dana",
                            ChannelKind::Direct {
                                presence: Presence::Online,
                            },
                        )],
                    ),
                    CategoryKind::Direct,
                ),
            ],
            ..SidebarModel::default()
        };
        // An empty Favorites is not drawn, as in Mattermost.
        assert_eq!(model.drawn_categories().collect::<Vec<_>>(), [1, 2]);
        assert!(!model.is_favorite("a"));
        model.set_favorite("a", true);
        assert!(model.is_favorite("a"));
        assert_eq!(model.drawn_categories().collect::<Vec<_>>(), [0, 1, 2]);
        assert_eq!(model.categories[1].rows.len(), 1);
        model.set_favorite("d", true);
        assert_eq!(model.categories[0].rows.len(), 2);
        model.set_favorite("a", false);
        model.set_favorite("d", false);
        assert_eq!(model.categories[0].rows.len(), 0);
        // Back home, appended after the rows that stayed.
        assert_eq!(model.categories[1].rows[1].id, "a");
        assert_eq!(model.categories[2].rows[0].id, "d");
        assert_eq!(model.remove("b").map(|row| row.id), Some("b".into()));
        assert!(model.remove("b").is_none());
        assert_eq!(model.categories.len(), 3, "no category was added");
    }

    fn ids(model: &SidebarModel) -> Vec<Vec<&str>> {
        model
            .categories
            .iter()
            .map(|category| category.rows.iter().map(|row| row.id.as_ref()).collect())
            .collect()
    }

    #[test]
    fn unfavoriting_a_channel_a_folder_holds_too_leaves_it_in_the_folder() {
        fn kind(mut category: Category, kind: CategoryKind) -> Category {
            category.kind = kind;
            category
        }
        let mut model = SidebarModel {
            loading: false,
            selected: None,
            unread_threads: 0,
            thread_mentions: 0,
            drafts: 0,
            drafted: Default::default(),
            categories: vec![
                // The folder comes first, as the server may order it.
                kind(
                    Category::new(
                        "mine_u_t",
                        "Mine",
                        vec![ChannelRow::new("a", "a", ChannelKind::Public)],
                    ),
                    CategoryKind::Custom,
                ),
                kind(
                    Category::new(
                        "favorites_u_t",
                        "Favorites",
                        vec![ChannelRow::new("a", "a", ChannelKind::Public)],
                    ),
                    CategoryKind::Favorites,
                ),
                Category::new("channels_u_t", "Channels", vec![]),
            ],
        };
        assert!(model.is_favorite("a"));
        model.set_favorite("a", false);
        // Out of Favorites and in the folder alone: not in Channels too.
        assert!(!model.is_favorite("a"));
        assert_eq!(model.categories[0].rows.len(), 1);
        assert!(model.categories[1].rows.is_empty());
        assert!(model.categories[2].rows.is_empty());
        // Favoriting it again takes it out of the folder.
        model.set_favorite("a", true);
        assert!(model.is_favorite("a"));
        assert!(model.categories[0].rows.is_empty());
        assert_eq!(model.categories[1].rows.len(), 1);
    }

    #[test]
    fn the_unreads_filter_keeps_unread_rows_and_the_open_channel() {
        // Muted c is left out; the open channel stays though it is read.
        // Mentioned e leads, in a group of its own.
        assert_eq!(ids(&model("a").unreads()), [vec!["e"], vec!["a", "b"]]);
        assert_eq!(
            ids(&model("d").unreads()),
            [vec!["e"], vec!["b"], vec!["d"]]
        );
        // Alt+Down walks the filtered rows: from b straight to e.
        assert_eq!(model("b").unreads().neighbor(Step::Next), Some("e".into()));
        // A mention in muted c waits in a group of its own, last (#2168).
        let mut mentioned = model("a");
        mentioned.categories[1].rows[0].mentions = 1;
        let unreads = mentioned.unreads();
        assert_eq!(ids(&unreads), [vec!["e"], vec!["a", "b"], vec!["c"]]);
        assert_eq!(unreads.categories[2].id, MUTED_MENTIONS_ID);
    }

    /// A channel the user filed under two custom categories has a row in
    /// each, as in the web app; the lists and counts name it once.
    #[test]
    fn a_channel_in_two_categories_counts_once() {
        let twice = ChannelRow::new("b", "b", ChannelKind::Public)
            .unread()
            .mentions(1);
        let model = SidebarModel {
            categories: vec![
                Category::new("one", "One", vec![twice.clone()]),
                Category::new("two", "Two", vec![twice]),
            ],
            ..SidebarModel::default()
        };
        assert_eq!(model.unread_ids(), ["b"]);
        assert_eq!(model.digest_ids(), ["b"]);
        assert_eq!(
            model.unread_without_mentions(&Default::default()),
            Vec::<SharedString>::new()
        );
        assert_eq!(ids(&model.unreads()), [vec!["b"]]);
        // Both rows stay in the whole sidebar, one under each category.
        assert_eq!(ids(&model), [vec!["b"], vec!["b"]]);
    }

    #[test]
    fn the_unreads_filter_is_empty_when_everything_is_read() {
        let mut all_read = model("a");
        assert!(!all_read.caught_up());
        // Shift+Escape views every unread row on the server, muted ones too.
        assert_eq!(all_read.unread_ids(), ["b", "c", "e"]);
        all_read.mark_all_read();
        assert!(all_read.unread_ids().is_empty());
        // Only the open channel is left, and that is all caught up.
        assert_eq!(ids(&all_read.unreads()), [vec!["a"]]);
        assert!(all_read.caught_up());
        all_read.selected = None;
        assert!(all_read.unreads().categories.is_empty());
    }

    fn model(selected: &str) -> SidebarModel {
        SidebarModel {
            selected: Some(selected.into()),
            categories: vec![
                Category::new(
                    "fav",
                    "Favorites",
                    vec![
                        ChannelRow::new("a", "a", ChannelKind::Public),
                        ChannelRow::new("b", "b", ChannelKind::Public).unread(),
                    ],
                ),
                Category::new(
                    "ch",
                    "Channels",
                    vec![
                        ChannelRow::new("c", "c", ChannelKind::Public)
                            .unread()
                            .muted(),
                        ChannelRow::new("d", "d", ChannelKind::Public),
                        ChannelRow::new("e", "e", ChannelKind::Public).mentions(1),
                    ],
                ),
            ],
            ..SidebarModel::default()
        }
    }

    #[test]
    fn neighbor_walks_across_categories_and_wraps() {
        let m = model("b");
        assert_eq!(m.neighbor(Step::Next).as_deref(), Some("c"));
        assert_eq!(m.neighbor(Step::Previous).as_deref(), Some("a"));
        assert_eq!(model("e").neighbor(Step::Next).as_deref(), Some("a"));
        assert_eq!(model("a").neighbor(Step::Previous).as_deref(), Some("e"));
    }

    #[test]
    fn the_next_unread_wraps_and_leaves_out_the_selection() {
        // b and e are unread; the others are read or muted.
        let next = |from: &str, step| model(from).next_unread(step, |_| false);
        assert_eq!(next("a", Step::Next).as_deref(), Some("b"));
        assert_eq!(next("b", Step::Next).as_deref(), Some("e"));
        assert_eq!(next("e", Step::Next).as_deref(), Some("b"), "round the end");
        assert_eq!(next("b", Step::Previous).as_deref(), Some("e"));
        assert_eq!(
            model("e").next_unread(Step::Next, |id| id == "b"),
            None,
            "never the open channel, and never one left out"
        );
        let mut fresh = model("a");
        fresh.selected = None;
        assert_eq!(
            fresh.next_unread(Step::Next, |_| false).as_deref(),
            Some("b")
        );
        assert_eq!(
            fresh.next_unread(Step::Previous, |_| false).as_deref(),
            Some("e")
        );
    }

    /// #124: the Threads entry shows its mentions as channel rows do,
    /// otherwise how many threads are unread.
    #[test]
    fn the_threads_entry_counts_mentions_first() {
        let mut model = model("a");
        assert_eq!(model.threads_count(), EntryCount::None);
        model.unread_threads = 2;
        assert_eq!(model.threads_count(), EntryCount::Count(2));
        model.thread_mentions = 3;
        assert_eq!(model.threads_count(), EntryCount::Mentions(3));
        model.mark_all_read();
        assert_eq!(model.threads_count(), EntryCount::None);
    }

    /// A new model from the server keeps the categories the user folded.
    #[gpui_kit::test]
    fn set_model_keeps_collapse(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let model = |mentions: usize| {
            let row = ChannelRow::new("a", "a", ChannelKind::Public).mentions(mentions);
            let mut model = SidebarModel::default();
            model.categories.push(Category::new("c", "C", vec![row]));
            model
        };
        let mut folded = model(0);
        folded.categories[0].collapsed = true;
        let view = cx.new(|cx| SidebarView::new("Matty", folded, cx));
        view.update(cx, |view, cx| {
            assert!(view.set_model(model(3), cx), "a mention came");
            assert_eq!(view.model.categories[0].rows[0].mentions, 3);
            assert!(view.model.categories[0].collapsed);
        });
    }

    fn shown_in_a_view(
        model: SidebarModel,
        cx: &mut gpui_kit::TestAppContext,
    ) -> (Entity<SidebarView>, &mut gpui_kit::VisualTestContext) {
        cx.update(|cx| {
            crate::init_for_tests(cx);
            cx.set_global(crate::user_notes::UserNotes::default());
        });
        let (view, cx) = cx.add_window_view(|_, cx| SidebarView::new("Matty", model, cx));
        cx.simulate_resize(gpui_kit::size(px(260.), px(700.)));
        (view, cx)
    }

    /// The user's own name for a channel shows in the filtered list too.
    #[gpui_kit::test]
    fn ones_own_name_for_a_channel_reaches_the_unreads_filter(cx: &mut gpui_kit::TestAppContext) {
        let (view, cx) = shown_in_a_view(model("a"), cx);
        view.update(cx, |view, cx| view.set_unreads_only(true, cx));
        let key = crate::user_notes::alias_key("b");
        cx.update(|_, cx| crate::user_notes::set(&key, "Launch", cx));
        view.read_with(cx, |view, _| {
            assert_eq!(view.shown().row("b").unwrap().name, "Launch");
        });
    }

    /// The Unreads section is Matty's own, so its rows have no place to
    /// move to within it.
    #[gpui_kit::test]
    fn rows_in_the_unreads_section_do_not_move_up_or_down(cx: &mut gpui_kit::TestAppContext) {
        let mut model = model("a");
        let (view, cx) = shown_in_a_view(model.clone(), cx);
        let offered = |view: &Entity<SidebarView>, cx: &mut gpui_kit::VisualTestContext| {
            view.update(cx, |view, cx| {
                let commands = view.row_commands(&"d".into(), cx);
                let up = t!("palette-row-up");
                commands.iter().any(|one| one.label.contains(up.as_ref()))
            })
        };
        assert!(offered(&view, cx));
        model.categories[1].kind = CategoryKind::Unreads;
        view.update(cx, |view, cx| view.set_model(model, cx));
        assert!(!offered(&view, cx));
    }

    /// Shift and a click picks the rows between two in the filtered list,
    /// not the read ones it leaves out.
    #[gpui_kit::test]
    fn a_picked_range_holds_only_rows_the_filter_shows(cx: &mut gpui_kit::TestAppContext) {
        let row = |id: &str| ChannelRow::new(id.to_string(), id.to_string(), ChannelKind::Public);
        let rows = vec![
            row("a").unread(),
            row("read"),
            row("b").unread(),
            row("c").unread(),
        ];
        let model = SidebarModel {
            categories: vec![Category::new("ch", "Channels", rows)],
            ..SidebarModel::default()
        };
        let (view, cx) = shown_in_a_view(model, cx);
        view.update(cx, |view, cx| {
            view.set_unreads_only(true, cx);
            view.toggle_picked(&"a".into(), cx);
            view.pick_through(&"b".into(), cx);
            assert_eq!(view.picked, ["a", "b"]);
        });
    }

    /// A channel in two categories is one stop on the way, where it comes
    /// first.
    #[test]
    fn neighbor_counts_a_channel_in_two_categories_once() {
        let row = |id: &str| ChannelRow::new(id.to_string(), id.to_string(), ChannelKind::Public);
        let walked = |first: &[&str], second: &[&str], from: &str| {
            let rows = |ids: &[&str]| ids.iter().map(|id| row(id)).collect();
            let model = SidebarModel {
                selected: Some(from.to_string().into()),
                categories: vec![
                    Category::new("one", "One", rows(first)),
                    Category::new("two", "Two", rows(second)),
                ],
                ..SidebarModel::default()
            };
            model.neighbor(Step::Previous).unwrap()
        };
        assert_eq!(walked(&["a", "b", "c"], &["a"], "a"), "c");
        assert_eq!(walked(&["a", "b", "c", "d"], &["b", "e"], "e"), "d");
    }

    /// A channel in two categories is read, muted and unread in both.
    #[gpui_kit::test]
    fn a_change_reaches_every_row_of_a_channel(cx: &mut gpui_kit::TestAppContext) {
        let twice = ChannelRow::new("b", "b", ChannelKind::Public).unread();
        let model = SidebarModel {
            categories: vec![
                Category::new("one", "One", vec![twice.clone()]),
                Category::new("two", "Two", vec![twice]),
            ],
            ..SidebarModel::default()
        };
        let (view, cx) = shown_in_a_view(model, cx);
        view.update(cx, |view, cx| {
            let rows = |view: &SidebarView| -> Vec<(bool, bool)> {
                let rows = view.model.rows();
                rows.map(|row| (row.unread, row.muted)).collect()
            };
            view.mark_read("b", cx);
            assert_eq!(rows(view), [(false, false); 2]);
            view.set_muted("b", true, cx);
            assert_eq!(rows(view), [(false, true); 2]);
            view.mark_unread("b", cx);
            assert_eq!(rows(view), [(true, true); 2]);
            view.select(Some("b".into()), cx);
            assert_eq!(rows(view), [(false, true); 2]);
        });
    }

    /// The first category in sight can't move up past the Unreads section
    /// or an empty Favorites, which has no heading.
    #[gpui_kit::test]
    fn the_first_category_in_sight_does_not_move_up(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::test::TestQueryExt as _;
        for before in [CategoryKind::Unreads, CategoryKind::Favorites] {
            let mut model = model("a");
            let mut extra = Category::new("extra", "Extra", Vec::new());
            extra.kind = before;
            model.categories.insert(0, extra);
            let (view, cx) = shown_in_a_view(model, cx);
            let moves = cx.update(|_, cx| {
                crate::surface::heard(&view, cx, |event: &SidebarEvent| match event {
                    SidebarEvent::Sync(Command::PlaceCategory { category_id, .. }) => {
                        Some(category_id.clone())
                    }
                    _ => None,
                })
            });
            for id in ["fav", "ch"] {
                view.update_in(cx, |view, window, cx| {
                    let at = gpui_kit::point(px(20.), px(20.));
                    view.open_category_menu(&id.into(), at, window, cx);
                });
                cx.run_until_parked();
                cx.update(|window, cx| window.draw(cx).clear(cx));
                let up = t!("sidebar-category-up");
                let item = cx.update(|window, _| window.find_by_label(up.as_ref()).bounds());
                cx.simulate_click(item.center(), Default::default());
                cx.run_until_parked();
            }
            assert_eq!(*moves.borrow(), ["ch"], "{before:?}");
        }
    }

    /// Move up and Move down step past an empty Favorites, which has no
    /// heading, in one go.
    #[gpui_kit::test]
    fn a_category_moves_past_an_empty_favorites(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::test::TestQueryExt as _;
        let row = |id: &str| ChannelRow::new(id.to_string(), id.to_string(), ChannelKind::Public);
        for (id, label, order, place) in [
            ("two", t!("sidebar-category-up"), ["two", "one", "fav"], 0),
            ("one", t!("sidebar-category-down"), ["fav", "two", "one"], 2),
        ] {
            let mut favorites = Category::new("fav", "Favorites", Vec::new());
            favorites.kind = CategoryKind::Favorites;
            let model = SidebarModel {
                categories: vec![
                    Category::new("one", "One", vec![row("a")]),
                    favorites,
                    Category::new("two", "Two", vec![row("b")]),
                ],
                ..SidebarModel::default()
            };
            let (view, cx) = shown_in_a_view(model, cx);
            let placed = cx.update(|_, cx| {
                crate::surface::heard(&view, cx, |event: &SidebarEvent| match event {
                    SidebarEvent::Sync(Command::PlaceCategory { index, .. }) => Some(*index),
                    _ => None,
                })
            });
            view.update_in(cx, |view, window, cx| {
                let at = gpui_kit::point(px(20.), px(20.));
                view.open_category_menu(&id.into(), at, window, cx);
            });
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let item = cx.update(|window, _| window.find_by_label(label.as_ref()).bounds());
            cx.simulate_click(item.center(), Default::default());
            cx.run_until_parked();
            let shown: Vec<_> = view.read_with(cx, |view, _| {
                let categories = view.model.categories.iter();
                categories.map(|category| category.id.clone()).collect()
            });
            assert_eq!(shown, order);
            assert_eq!(*placed.borrow(), [place]);
        }
    }

    /// Dragging a channel's row in one category leaves its row in another
    /// alone, and a category holds it once.
    #[gpui_kit::test]
    fn dragging_a_channels_second_row_moves_that_row(cx: &mut gpui_kit::TestAppContext) {
        use crate::ui::sortable::SortablePosition as At;
        let row = |id: &str| ChannelRow::new(id.to_string(), id.to_string(), ChannelKind::Public);
        let model = SidebarModel {
            categories: vec![
                Category::new("one", "One", vec![row("a"), row("b")]),
                Category::new("two", "Two", vec![row("b"), row("c")]),
            ],
            ..SidebarModel::default()
        };
        let (view, cx) = shown_in_a_view(model, cx);
        let mut place = |from, to| {
            view.update(cx, |view, cx| {
                view.place_channel(&SortableMove { from, to }, cx);
                let model = view.model.clone();
                ids(&model).concat().join(" ")
            })
        };
        assert_eq!(place(At::new(1, 0), At::new(1, 1)), "a b c b");
        assert_eq!(place(At::new(0, 1), At::new(1, 0)), "a b c");
    }

    /// A hidden channel with something new leaves no bare heading under
    /// the Unreads filter: the user is all caught up.
    #[gpui_kit::test]
    fn the_unreads_filter_leaves_out_headings_with_nothing_in_sight(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use gpui_kit::test::TestQueryExt as _;
        let row = ChannelRow::new("b", "b", ChannelKind::Public).unread();
        let model = SidebarModel {
            categories: vec![Category::new("ch", "Projects", vec![row])],
            ..SidebarModel::default()
        };
        let (view, cx) = shown_in_a_view(model, cx);
        view.update(cx, |view, cx| view.set_unreads_only(true, cx));
        let heading = |cx: &mut gpui_kit::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.update(|window, _| {
                let buttons = window.find_all_by_role(gpui_kit::Role::Button);
                buttons.iter().any(|one| one.label() == Some("Projects"))
            })
        };
        assert!(heading(cx));
        let (key, hidden) = (
            crate::user_notes::hidden_key("b"),
            crate::user_notes::HIDDEN,
        );
        cx.update(|_, cx| crate::user_notes::set(&key, hidden, cx));
        assert!(!heading(cx));
        assert!(view.read_with(cx, |view, _| view.shown().caught_up()));
    }
}
