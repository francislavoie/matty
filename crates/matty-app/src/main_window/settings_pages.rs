//! Settings' pages (#732, docs/specs/settings-window-and-team-switcher.md
//! §1.2–1.4). Each section is data: groups of rows, each row a title, an
//! optional description and one control. The page and the search results
//! both render from that one table, in the grammar the spec sets: a page
//! title, a META sentence, then groups (a label, an optional "Synced" tag
//! and one gpuicn `ItemGroup` card of `Item` rows).
//!
//! The account's display and advanced settings (#156, #157) are mirrored
//! into the local settings file: [`mirror`] takes what the server sent, and
//! the setters here write both the file and the server's preference.

use crate::window_host::WindowHost as _;
use gpui_icons::LucideIcon;
use gpui_kit::base::{AlertDialog, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, AppContext as _, ClickEvent, ClipboardItem, Context, Div, Entity, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _,
};
use matty_api::models::Preference;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::LazyLock;

use super::settings_view::{NameField, PageSelects};
use super::{MainWindow, TEXT_SIZES};
use crate::actions::{self, Platform};
use crate::clock::DateStyle;
use crate::confirm::Confirm;
use crate::fields::{FocusSoon as _, TextEntity as _};
use crate::mattermost_theme::ServerThemes;
use crate::nudges::After;
use crate::people_lists::preference;
use crate::priority::Features;
use crate::quiet_hours::HOURS;
use crate::settings::{
    CategoryRule, ClockFormat, CopiedLinks, LinkRule, MentionList, MessageDisplay, NameFormat,
    RemoteImages, SendKey, Settings, ThemeChoice, ThemeSource, UpdateChannel, WeekStart,
};
use crate::sidebar::{ChannelRow, ColorTag, Presence, TagLook as _};
use crate::style::{
    self, Preset, StyleSpec, TypeStyleExt as _, col, ghost_icon, ghost_sm, glyph, id, link_sm,
    metrics, muted_icon, outline_sm, scaled, share,
};
use crate::t;
use crate::ui::{
    button::{Button, ButtonSize, ButtonVariant, style_button},
    collapsible::collapsible,
    dialog::DialogHandle,
    input::{Input, InputEvent, InputState},
    item::{Item, ItemGroup, ItemSeparator, ItemSize, ItemVariant},
    kbd::{Kbd, kbd_group},
    menu::{Menu, MenuItem, MenuState},
    select::{Select, SelectState},
    sidebar::{Sidebar, SidebarItem},
    sortable::{Sortable, SortableGroup, SortableRow},
    switch::Switch,
    tag::{Tag, TagVariant},
    theme::UiTheme,
    toggle_group::{ToggleGroup, ToggleGroupItem},
};
use crate::updater::UpdateStatus;
use crate::{
    channel, clock, dnd, hidden_users, issue_link, nudges, profile, right_pane, settings, teams,
    user_notes,
};
use jiff::Timestamp;
use matty_notify::{KeywordList, Level, Permission};
use matty_sync::{Command, Request};

/// The Mattermost preference categories Settings mirrors.
const DISPLAY: &str = "display_settings";
const ADVANCED: &str = "advanced_settings";
const SIDEBAR: &str = "sidebar_settings";

/// How many channels and people with choices of their own show before the
/// rest fold.
const OWN_CHOICES_SHOWN: usize = 4;

/// The cache size limits Advanced offers, in MB, with their select values.
const CACHE_SIZES: [(u32, &str); 4] = [(250, "250"), (500, "500"), (1000, "1000"), (2000, "2000")];

/// One page of Settings, picked from the section list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Section {
    /// Start-up, downloads and updates.
    #[default]
    General,
    /// Light or dark, the style, fonts, text size and motion.
    Appearance,
    /// Reading, writing and remote images.
    Messages,
    /// Links from other apps, and where other links go.
    Links,
    /// Desktop notifications and what counts as a mention.
    Notifications,
    /// Calls' sound devices and ringing.
    Calls,
    /// Saved servers and the teams on this one.
    Servers,
    /// Every keyboard shortcut.
    Keyboard,
    /// Logs, the cache and resetting.
    Advanced,
}

impl Section {
    /// The sections in list order. Links is macOS's: only there does the
    /// system hand Matty links from other apps.
    #[cfg(target_os = "macos")]
    pub(crate) const ALL: [Self; 9] = [
        Self::General,
        Self::Appearance,
        Self::Messages,
        Self::Links,
        Self::Notifications,
        Self::Calls,
        Self::Servers,
        Self::Keyboard,
        Self::Advanced,
    ];
    #[cfg(not(target_os = "macos"))]
    pub(crate) const ALL: [Self; 8] = [
        Self::General,
        Self::Appearance,
        Self::Messages,
        Self::Notifications,
        Self::Calls,
        Self::Servers,
        Self::Keyboard,
        Self::Advanced,
    ];

    /// The sections this build lists. Links is left out of one that takes
    /// no links from other apps: there is nothing to choose on it (#2458).
    /// So is Calls of one without them.
    pub(crate) fn shown() -> impl Iterator<Item = Self> {
        Self::ALL
            .into_iter()
            .filter(|section| *section != Self::Links || crate::browser::matty_takes_web_links())
            .filter(|section| *section != Self::Calls || crate::calls::AVAILABLE)
    }

    pub(crate) fn label(self) -> SharedString {
        match self {
            Self::General => t!("prefs-section-general"),
            Self::Appearance => t!("prefs-section-appearance"),
            Self::Messages => t!("prefs-section-messages"),
            Self::Links => t!("prefs-section-links"),
            Self::Notifications => t!("prefs-section-notifications"),
            Self::Calls => t!("prefs-section-calls"),
            Self::Servers => t!("prefs-section-servers"),
            Self::Keyboard => t!("prefs-section-keyboard"),
            Self::Advanced => t!("prefs-section-advanced"),
        }
    }

    /// The META sentence under the page title.
    fn summary(self) -> SharedString {
        match self {
            Self::General if cfg!(target_family = "wasm") => t!("prefs-summary-general-web"),
            Self::General => t!("prefs-summary-general"),
            Self::Appearance => t!("prefs-summary-appearance"),
            Self::Messages => t!("prefs-summary-messages"),
            // A build that takes no links from other apps has nothing to
            // say about where other links go (#2458).
            Self::Links if !crate::browser::matty_takes_web_links() => {
                t!("prefs-summary-links-cannot")
            }
            Self::Links => t!("prefs-summary-links"),
            Self::Notifications => t!("prefs-summary-notifications"),
            Self::Calls => t!("prefs-summary-calls"),
            Self::Servers => t!("prefs-summary-servers"),
            Self::Keyboard => t!("prefs-summary-keyboard"),
            Self::Advanced => t!("prefs-summary-advanced"),
        }
    }

    /// Where the section is in [`Self::ALL`].
    pub(crate) fn index(self) -> usize {
        Self::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::General => "preferences.section.general",
            Self::Appearance => "preferences.section.appearance",
            Self::Messages => "preferences.section.messages",
            Self::Links => "preferences.section.links",
            Self::Notifications => "preferences.section.notifications",
            Self::Calls => "preferences.section.calls",
            Self::Servers => "preferences.section.servers",
            Self::Keyboard => "preferences.section.keyboard",
            Self::Advanced => "preferences.section.advanced",
        }
    }

    fn icon(self) -> LucideIcon {
        match self {
            Self::General => LucideIcon::SlidersHorizontal,
            Self::Appearance => LucideIcon::Palette,
            Self::Messages => LucideIcon::MessageSquare,
            Self::Links => LucideIcon::Link,
            Self::Notifications => LucideIcon::Bell,
            Self::Calls => LucideIcon::Phone,
            Self::Servers => LucideIcon::Server,
            Self::Keyboard => LucideIcon::Keyboard,
            Self::Advanced => LucideIcon::Wrench,
        }
    }
}

/// The section list: a gpuicn `Sidebar` whose rows are one tab stop, Up
/// and Down move between them and Enter or a click opens one. `dimmed`
/// while a search is shown.
pub(crate) fn section_list(
    selected: Section,
    dimmed: bool,
    on_select: impl Fn(Section, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Sidebar {
    let theme = UiTheme::read(cx);
    let on_select = Rc::new(on_select);
    let mut list = Sidebar::new("preferences.sections", t!("prefs-sections"))
        .roving_focus(true)
        .surface(true);
    for section in Section::shown() {
        let on_select = on_select.clone();
        let current = section == selected && !dimmed;
        let color = if current {
            theme.colors.primary
        } else {
            theme.colors.muted_foreground
        };
        list = list.child(
            SidebarItem::new(section.id(), section.label())
                .icon(glyph(section.icon(), metrics::ICON, color, theme))
                .surface(true)
                .selected(current)
                // Selection is a neutral fill two steps from the list, as on
                // the sidebar, never the accent (DESIGN.md §2).
                .when(current, |item| {
                    item.bg(theme.colors.foreground.opacity(0.08))
                        .text_color(theme.colors.foreground)
                })
                .when(dimmed, |item| item.opacity(0.6))
                .on_activate(move |_, window, cx| on_select(section, window, cx)),
        );
    }
    list
}

/// What a group says beside its label.
#[derive(Clone)]
pub(super) enum GroupTag {
    /// Nothing.
    None,
    /// "Synced with your Mattermost account": the server keeps these.
    Synced,
    /// A plain note, such as where a style comes from.
    Note(SharedString),
}

/// One of what a setting can be: the value, its name in element ids, and
/// its label.
pub(crate) type Choice<T> = (T, &'static str, SharedString);

/// What a control lists: each choice's name and label.
type Options = Vec<(&'static str, SharedString)>;

/// `choices` as a control takes them, by name: the options with their
/// labels, the name of `current`, and the value a name stands for.
fn by_name<T: Clone + PartialEq>(
    choices: &[Choice<T>],
    current: &T,
) -> (Options, &'static str, impl Fn(&str) -> Option<T> + use<T>) {
    let options = choices
        .iter()
        .map(|(_, name, label)| (*name, label.clone()))
        .collect();
    let shown = choices.iter().find(|(value, ..)| value == current);
    let choices = choices.to_vec();
    (
        options,
        shown.map_or("", |(_, name, _)| *name),
        move |picked| {
            let choice = choices.iter().find(|(_, name, _)| *name == picked);
            choice.map(|(value, ..)| value.clone())
        },
    )
}

thread_local! {
    /// What each control's choices say, in lower case, by its id, which is
    /// its row's: the controls themselves cannot be asked.
    static OPTIONS: RefCell<HashMap<SharedString, String>> =
        RefCell::default();
}

/// Keeps what the choices of the control `id` say, for [`Row::matches`].
pub(super) fn note_options(id: &SharedString, options: &[(&'static str, SharedString)]) {
    OPTIONS.with_borrow_mut(|kept| {
        let labels: Vec<&str> = options.iter().map(|(_, label)| label.as_ref()).collect();
        kept.insert(id.clone(), labels.join("\n").to_lowercase());
    });
}

/// "Ctrl+K", "ctrl k" and "ctrl-k" as one text.
fn plain_keys(keys: &str) -> String {
    keys.to_lowercase()
        .replace("control", "ctrl")
        .replace(['+', '-', ' '], "")
}

impl Kept {
    fn text(self) -> Option<SharedString> {
        match self {
            Self::AsCard => None,
            Self::Here => Some(t!("prefs-kept-here")),
            Self::Account => Some(t!("prefs-kept-account")),
        }
    }
}

/// Other words people search for a row or a card by, in lower case.
fn words(id: &str) -> Option<SharedString> {
    Some(match id {
        "preferences.style" => t!("prefs-words-style"),
        "preferences.theme" => t!("prefs-words-mode"),
        "preferences.font-interface" | "preferences.font-code" => t!("prefs-words-font"),
        "preferences.text-size" => t!("prefs-words-text-size"),
        "preferences.clock" => t!("prefs-words-clock"),
        "preferences.usage-count" => t!("prefs-words-usage"),
        "preferences.format-bar" => t!("prefs-words-format-bar"),
        "preferences.check-spelling" | "preferences.spelling-language" => {
            t!("prefs-words-spelling")
        }
        "preferences.reduce-motion" => t!("prefs-words-motion"),
        // What a channel's own notifications were called.
        "preferences.desktop" => t!("prefs-words-notifications"),
        "preferences.launch-at-login" => t!("prefs-words-launch"),
        _ => return None,
    })
}

type PendingSelect =
    Box<dyn FnOnce(&mut PageSelects, &mut Window, &mut Context<MainWindow>) -> Entity<SelectState>>;

/// One row: a title, an optional description and its control.
pub(super) struct Row {
    pub(super) id: SharedString,
    pub(super) title: SharedString,
    pub(super) description: Option<SharedString>,
    /// An icon or avatar before the copy.
    pub(super) media: Option<AnyElement>,
    pub(super) control: Option<AnyElement>,
    /// Its control is this select, once the page is built.
    select: Option<PendingSelect>,
    /// The control goes under the copy, full width.
    pub(super) stacked: bool,
    /// Its select takes no other choice now.
    disabled: bool,
    /// A compact row, as in the shortcut table.
    pub(super) small: bool,
    /// The key it shows, for the search: "ctrl-k".
    keys: SharedString,
    /// What else the search finds it by: the name of the card it was in
    /// before cards were merged, such as "App icon".
    also: SharedString,
    /// Where it is kept, when that is not what its card says.
    kept: Kept,
    /// Behind the card's "More options": few people change it.
    rare: bool,
    /// It differs from its default, which "More options" counts.
    changed: bool,
}

/// Where a row's setting is kept, marked when its card says otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kept {
    /// As the card says.
    AsCard,
    /// On this computer, in a synced card.
    Here,
    /// With the Mattermost account, in a card of this computer's settings.
    Account,
}

impl Row {
    pub(super) fn new(id: impl Into<SharedString>, title: SharedString) -> Self {
        Self {
            id: id.into(),
            title,
            media: None,
            description: None,
            control: None,
            select: None,
            stacked: false,
            disabled: false,
            small: false,
            keys: SharedString::default(),
            also: SharedString::default(),
            kept: Kept::AsCard,
            rare: false,
            changed: false,
        }
    }

    /// Folds the row behind its card's "More options", which says how many
    /// of its rows are `changed` from their defaults.
    pub(super) fn rare(mut self, changed: bool) -> Self {
        self.rare = true;
        self.changed = changed;
        self
    }

    /// Folds the row, counted as changed when its switch is.
    pub(super) fn fold(mut self) -> Self {
        self.rare = true;
        self
    }

    /// Marks a setting of this computer, said in a synced card.
    pub(super) fn local(mut self) -> Self {
        self.kept = Kept::Here;
        self
    }

    /// Marks a setting of the account, said in a card of this computer's.
    pub(super) fn account(mut self) -> Self {
        self.kept = Kept::Account;
        self
    }

    /// Another name the search finds the row by.
    pub(super) fn also(mut self, name: SharedString) -> Self {
        self.also = name;
        self
    }

    /// A shortcut, drawn as `kbd` and found by `keys`.
    fn shortcut(mut self, keys: impl Into<SharedString>, kbd: impl IntoElement) -> Self {
        self.keys = keys.into();
        self.small = true;
        self.control(kbd)
    }

    /// Greys out the select that [`Self::select`] adds next.
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub(super) fn description(mut self, text: impl Into<SharedString>) -> Self {
        self.description = Some(text.into());
        self
    }

    pub(super) fn media(mut self, media: impl IntoElement) -> Self {
        self.media = Some(media.into_any_element());
        self
    }

    pub(super) fn control(mut self, control: impl IntoElement) -> Self {
        self.control = Some(control.into_any_element());
        self
    }

    /// The row's setting as a select of `choices`, showing `current`.
    fn select<T: Clone + PartialEq + 'static>(
        self,
        choices: &[Choice<T>],
        current: T,
        on_pick: impl Fn(T, &mut MainWindow, &mut Context<MainWindow>) + 'static,
    ) -> Self {
        let (options, shown, value_of) = by_name(choices, &current);
        self.select_named(&options, shown, move |name, this, cx| {
            if let Some(value) = value_of(name) {
                on_pick(value, this, cx);
            }
        })
    }

    /// The row's setting as a select of `options` by name, showing `value`.
    fn select_named(
        mut self,
        options: &[(&'static str, SharedString)],
        value: &str,
        on_change: impl Fn(&str, &mut MainWindow, &mut Context<MainWindow>) + 'static,
    ) -> Self {
        let (id, options, value) = (self.id.clone(), options.to_vec(), value.to_owned());
        self.select = Some(Box::new(move |selects, window, cx| {
            selects.get(id, &options, &value, on_change, window, cx)
        }));
        self
    }

    /// The row's setting as the select `state`, which the page keeps.
    #[cfg(not(target_family = "wasm"))]
    pub(super) fn select_from(mut self, state: gpui_kit::Entity<SelectState>) -> Self {
        self.select = Some(Box::new(move |_, _, _| state));
        self
    }

    /// Draws what [`Self::select`] asked for, sized to its options,
    /// 160–220px wide.
    fn draw_select(
        &mut self,
        selects: &mut PageSelects,
        window: &mut Window,
        cx: &mut Context<MainWindow>,
    ) {
        let Some(state) = self.select.take() else {
            return;
        };
        let state = state(selects, window, cx);
        let theme = UiTheme::read(cx);
        let select = Select::new(&state)
            .aria_label(self.title.clone())
            .disabled(self.disabled);
        self.control = Some(
            div()
                .flex_shrink_0()
                .min_w(scaled(theme, 160.))
                .max_w(scaled(theme, 220.))
                .child(select)
                .into_any_element(),
        );
    }

    /// The row's setting as [`choices`] side by side.
    fn segmented<T: Clone + PartialEq + 'static>(
        self,
        options: &[Choice<T>],
        current: T,
        on_pick: impl Fn(T, &mut App) + 'static,
    ) -> Self {
        let group = choices(
            self.id.clone(),
            self.title.clone(),
            options,
            &current,
            on_pick,
        );
        self.control(group)
    }

    pub(super) fn stacked(mut self) -> Self {
        self.stacked = true;
        self
    }

    /// Whether the search `query`, in lower case, is for this row: by what
    /// it says, what its choices say, the key it shows, or another word for
    /// it ([`words`]).
    fn matches(&self, query: &str) -> bool {
        self.title.to_lowercase().contains(query)
            || self
                .description
                .as_ref()
                .is_some_and(|d| d.to_lowercase().contains(query))
            || OPTIONS.with_borrow(|options| {
                options
                    .get(self.id.as_ref())
                    .is_some_and(|options| options.contains(query))
            })
            || words(&self.id).is_some_and(|words| words.contains(query))
            || self.also.to_lowercase().contains(query)
            || {
                let query = plain_keys(query);
                !query.is_empty() && plain_keys(&self.keys).contains(&query)
            }
    }

    fn render(self, theme: &UiTheme) -> Item {
        // Where it is kept ends the description, which then wraps in full:
        // an `Item` cuts its own after two lines.
        let (description, kept) = match (self.description, self.kept.text()) {
            (Some(detail), Some(kept)) => (None, Some(format!("{detail} {kept}").into())), // i18n-ignore
            (detail, kept) => (detail, kept),
        };
        Item::new(self.id)
            .title(self.title)
            .when_some(self.media, |item, media| item.media(media))
            .when_some(description, |item, d| item.description(d))
            .when_some(self.control, |item, control| item.actions(control))
            .stacked(self.stacked)
            .when(self.small, |item| item.size(ItemSize::Sm))
            .children(kept.map(|text: SharedString| div().muted(theme).child(text)))
    }
}

/// A labelled card of rows, with anything that goes under the card.
pub(super) struct Group {
    pub(super) id: SharedString,
    pub(super) label: SharedString,
    pub(super) tag: GroupTag,
    pub(super) rows: Vec<Row>,
    /// Under the card, such as "Add server…".
    pub(super) after: Option<AnyElement>,
    /// Rows drag to reorder, reported as `(from, to)` with `to` counted
    /// after the row has left `from`.
    pub(super) reorder: Option<Reorder>,
    /// Goes to the card on its page, from a search result.
    go: Option<Go>,
}

type Go = Rc<dyn Fn(&mut Window, &mut App)>;
type Reorder = Rc<dyn Fn(usize, usize, &mut Window, &mut App)>;

impl Group {
    pub(super) fn new(id: impl Into<SharedString>, label: SharedString) -> Self {
        Self {
            id: id.into(),
            label,
            tag: GroupTag::None,
            rows: Vec::new(),
            after: None,
            reorder: None,
            go: None,
        }
    }

    pub(super) fn synced(mut self) -> Self {
        self.tag = GroupTag::Synced;
        self
    }

    pub(super) fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.tag = GroupTag::Note(note.into());
        self
    }

    pub(super) fn row(mut self, mut row: Row) -> Self {
        // A row says where it is kept only where its card does not.
        let as_card = match self.tag {
            GroupTag::Synced => Kept::Account,
            _ => Kept::Here,
        };
        if row.kept == as_card {
            row.kept = Kept::AsCard;
        }
        self.rows.push(row);
        self
    }

    /// A row that [folds](Row::fold).
    fn fold(self, row: Row) -> Self {
        self.row(row.fold())
    }

    pub(super) fn rows(self, rows: impl IntoIterator<Item = Row>) -> Self {
        rows.into_iter().fold(self, Self::row)
    }

    pub(super) fn after(mut self, element: impl IntoElement) -> Self {
        self.after = Some(element.into_any_element());
        self
    }

    /// Lets the rows be dragged into a new order (and moved with
    /// Alt+Shift+Up and Down), as gpuicn's `Sortable` does.
    pub(super) fn reorder(
        mut self,
        handler: impl Fn(usize, usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.reorder = Some(Rc::new(handler));
        self
    }
}

/// A group's label row: the label, then its tag at the right.
fn group_label(label: SharedString, tag: &GroupTag, theme: &UiTheme) -> Div {
    let tag = match tag {
        GroupTag::None => None,
        GroupTag::Synced => Some(
            style::row(theme, 1.)
                .child(muted_icon(LucideIcon::Cloud, metrics::ICON_TINY, theme))
                .child(t!("prefs-synced")),
        ),
        GroupTag::Note(note) => Some(div().child(note.clone())),
    };
    h_flex()
        .justify_between()
        .gap(theme.space(3.))
        .child(
            div()
                .text(style::GROUP_LABEL, theme.colors.foreground, theme)
                .child(label),
        )
        .children(tag.map(|tag| tag.muted(theme).truncate()))
}

/// What a card needs to draw its "More options": which are open, and what
/// to redraw when one opens or closes. Without it, as in search results,
/// every row shows.
#[derive(Clone)]
struct Folds {
    open: super::settings_view::OpenFolds,
    view: gpui_kit::WeakEntity<MainWindow>,
}

/// A row's place in the page, watched while Settings goes to it.
type Watched = Option<(SharedString, super::settings_view::Arrive)>;

fn arriving(id: &SharedString, watched: &Watched, element: impl IntoElement) -> AnyElement {
    use gpui_kit::base::ElementExt as _;
    match watched {
        Some((target, arrive)) if target == id => {
            let arrive = arrive.clone();
            div()
                .on_prepaint(move |bounds, window, cx| arrive(bounds, window, cx))
                .child(element)
                .into_any_element()
        }
        _ => element.into_any_element(),
    }
}

/// One group: its label row, then its card.
fn render_group(
    mut group: Group,
    folds: Option<&Folds>,
    watched: &Watched,
    narrow: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = UiTheme::read(cx).clone();
    if narrow {
        for row in &mut group.rows {
            row.stacked |= row.control.is_some();
        }
    }
    let group_id = group.id.clone();
    // Where a row has the card's id, the row is the place to go to: two
    // places would pull the page back and forth.
    let row_arrives = watched
        .as_ref()
        .is_some_and(|(target, _)| group.rows.iter().any(|row| row.id == *target));
    let card = match group.reorder {
        Some(reorder) if group.rows.len() > 1 => Some(sortable_card(
            group.id,
            group.label.clone(),
            group.rows,
            reorder,
            watched,
            &theme,
        )),
        _ => (!group.rows.is_empty()).then(|| {
            let (rare, shown): (Vec<Row>, Vec<Row>) = group
                .rows
                .into_iter()
                .partition(|row| folds.is_some() && row.rare);
            let mut card = ItemGroup::new(group.id.clone());
            for row in shown {
                card = card.child(arriving(&row.id.clone(), watched, row.render(&theme)));
            }
            if let Some(folds) = folds
                && !rare.is_empty()
            {
                card = card.child(more_options(
                    &group.id,
                    &group.label,
                    rare,
                    folds,
                    watched,
                    window,
                    cx,
                ));
            }
            card.into_any_element()
        }),
    };
    let label = match group.go {
        Some(go) => group_link(&group_id, group.label, go),
        None => group_label(group.label, &group.tag, &theme),
    };
    let whole = col(&theme, 2.)
        .child(label)
        .children(card)
        .children(group.after.map(|after| div().flex().child(after)));
    if row_arrives {
        return whole.into_any_element();
    }
    arriving(&group_id, watched, whole)
}

/// A card's rare rows behind "More options", closed until asked for. It
/// says how many of them the user has changed.
fn more_options(
    group: &SharedString,
    label: &SharedString,
    rows: Vec<Row>,
    folds: &Folds,
    watched: &Watched,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let id = SharedString::from(format!("{group}.more"));
    let open = folds.open.borrow().contains(group);
    let changed = rows.iter().filter(|row| row.changed).count();
    let trigger = {
        let (folds, group) = (folds.clone(), group.clone());
        style::more_options_trigger(id.clone(), label, open, changed, cx)
            .px(gpui_kit::px(16.))
            .rounded_none()
            .on_click(move |_, _, cx| {
                {
                    let mut open = folds.open.borrow_mut();
                    if !open.remove(&group) {
                        open.insert(group.clone());
                    }
                }
                folds.view.update(cx, |_, cx| cx.notify()).ok();
            })
    };
    let mut list =
        ItemGroup::new(SharedString::from(format!("{id}.rows"))).variant(ItemVariant::Default);
    if open {
        let theme = &UiTheme::read(cx).clone();
        for row in rows {
            list = list.child(arriving(&row.id.clone(), watched, row.render(theme)));
        }
    }
    v_flex().child(trigger).child(
        collapsible(SharedString::from(format!("{id}.region")), open, window, cx)
            // Closed, it would draw a second line on the card's edge.
            .when(open, |region| region.child(ItemSeparator::new()))
            .child(list),
    )
}

/// A search result's heading, which goes to the card on its page.
fn group_link(id: &SharedString, label: SharedString, go: Go) -> Div {
    div().flex().child(
        link_sm(SharedString::from(format!("{id}.go")), label.clone())
            .px(gpui_kit::px(0.))
            .aria_label(t!("settings-search-go", place = label.to_string()))
            .on_click(move |_, window, cx| go(window, cx)),
    )
}

/// A card whose rows drag into a new order, drawn like an `ItemGroup`.
fn sortable_card(
    id: SharedString,
    label: SharedString,
    rows: Vec<Row>,
    reorder: Reorder,
    watched: &Watched,
    theme: &UiTheme,
) -> AnyElement {
    let border = theme.colors.border;
    let (card, radius) = (theme.colors.card, theme.radius.lg);
    let rows = rows.into_iter().enumerate().map(|(index, row)| {
        let drag_id = SharedString::from(format!("{}.drag", row.id));
        let (title, description) = (row.title.clone(), row.description.clone());
        let preview_id = SharedString::from(format!("{}.preview", row.id));
        // The row is built once per frame with its live controls; the drag
        // preview, drawn later from the same closure, gets a plain copy.
        let row = arriving(&row.id.clone(), watched, row.render(theme));
        let item = RefCell::new(Some(row));
        SortableRow::new(
            drag_id,
            title.clone(),
            move |_: &mut Window, _: &mut App| {
                let item = item.borrow_mut().take().unwrap_or_else(|| {
                    Item::new(preview_id.clone())
                        .title(title.clone())
                        .when_some(description.clone(), |item, d| item.description(d))
                        .bg(card)
                        .border_1()
                        .border_color(border)
                        .rounded(radius)
                        .shadow_md()
                        .into_any_element()
                });
                div()
                    .when(index > 0, |row| row.border_t_1().border_color(border))
                    .child(item)
            },
        )
    });
    div()
        .w_full()
        .border_1()
        .border_color(border)
        .rounded(theme.radius.lg)
        .bg(theme.colors.card)
        .overflow_hidden()
        .child(
            Sortable::new(id.clone(), label.clone())
                // One group, so no group header of its own: the page's
                // label row names it.
                .group(
                    SortableGroup::new(id, label)
                        .header(|_, _| div())
                        .rows(rows),
                )
                .on_reorder(move |movement, window, cx| {
                    reorder(movement.from.index, movement.to.index, window, cx)
                }),
        )
        .into_any_element()
}

/// The widest a Settings page gets: a bit more than it has in the window at
/// its default size, so that size looks as before.
const PAGE_MAX_WIDTH: f32 = 760.;

/// A page: its title, one sentence, then its groups 24px apart.
fn render_page(
    title: SharedString,
    summary: Option<SharedString>,
    groups: impl IntoIterator<Item = AnyElement>,
    narrow: bool,
    theme: &UiTheme,
) -> Div {
    let page = v_flex()
        .w_full()
        .max_w(scaled(theme, PAGE_MAX_WIDTH))
        .px(theme.space(if narrow { 4. } else { 8. }))
        .py(theme.space(if narrow { 4. } else { 7. }))
        .child(
            div()
                .id("preferences.section-title")
                .role(Role::Heading)
                .aria_level(2)
                .text(style::PAGE_TITLE, theme.colors.foreground, theme)
                .child(title),
        )
        .children(summary.map(|summary| div().mt(theme.space(1.)).muted(theme).child(summary)))
        .child(col(theme, 6.).mt(theme.space(6.)).children(groups));
    // Centred in a wide window (the web page, a maximised window) rather
    // than stretched across it.
    div().w_full().flex().justify_center().child(page)
}

/// Whether the user chose when their phone notifies: servers start accounts
/// at "online" or, as Mattermost's apps read an unset one, "away".
fn push_status_changed(props: &HashMap<String, String>) -> bool {
    props
        .get("push_status")
        .is_some_and(|status| !matches!(status.as_str(), "online" | "away" | ""))
}

/// Opens the "More options" that holds `row`, if one does.
fn open_fold_of(row: &SharedString, groups: &[Group], folds: &super::settings_view::OpenFolds) {
    let holder = groups
        .iter()
        .find(|group| group.rows.iter().any(|r| r.rare && r.id == *row));
    if let Some(group) = holder {
        folds.borrow_mut().insert(group.id.clone());
    }
}

// Mirroring the account's settings (#156, #157).

fn find<'a>(preferences: &'a [Preference], category: &str, name: &str) -> Option<&'a str> {
    preferences
        .iter()
        .find(|p| p.category == category && p.name == name)
        .map(|p| p.value.as_str())
}

/// A yes or no setting that the account keeps as a preference.
pub(crate) struct Synced {
    category: &'static str,
    name: &'static str,
    /// What the server holds for on and for off.
    on: &'static str,
    off: &'static str,
    /// What any other value means: the web app's default.
    otherwise: bool,
    is: fn(&Settings) -> bool,
    set: fn(&mut Settings, bool),
}

impl Synced {
    fn read(&self, value: &str) -> bool {
        value == self.on || (self.otherwise && value != self.off)
    }

    fn preference(&self, settings: &Settings) -> Preference {
        let value = if (self.is)(settings) {
            self.on
        } else {
            self.off
        };
        preference(self.category, self.name, value)
    }
}

/// One row per [`Synced`]: its field of [`Settings`], the preference, the
/// values for on and off, and what any other value means.
macro_rules! synced {
    ($($(#[$doc:meta])* $switch:ident: $field:ident, $category:ident, $name:literal, $on:literal, $off:literal, $otherwise:literal;)+) => {
        $($(#[$doc])* pub(crate) const $switch: Synced = Synced {
            category: $category,
            name: $name,
            on: $on,
            off: $off,
            otherwise: $otherwise,
            is: |settings| settings.$field,
            set: |settings, on| settings.$field = on,
        };)+
        const SYNCED: &[Synced] = &[$($switch),+];
    };
}

synced! {
    /// Whether link previews start collapsed.
    COLLAPSE_PREVIEWS: collapse_previews, DISPLAY, "collapse_previews", "true", "false", false;
    /// Whether website link previews show.
    LINK_PREVIEWS: link_previews, DISPLAY, "link_previews", "true", "false", true;
    /// Whether joins and leaves show.
    JOIN_LEAVE: join_leave, ADVANCED, "join_leave", "true", "false", true;
    /// One-click reactions in the hover bar.
    QUICK_REACTIONS: quick_reactions, DISPLAY, "one_click_reactions_enabled", "true", "false", true;
    /// Where an unread channel opens.
    OPEN_AT_NEWEST: open_at_newest, ADVANCED, "unread_scroll_position", "start_from_newest", "start_from_left_off", false;
    /// Rendering Markdown in messages.
    FORMATTING: formatting, ADVANCED, "formatting", "true", "false", true;
    /// Emoticons as emoji.
    EMOTICONS: emoticons, DISPLAY, "render_emoticons_as_emoji", "true", "false", true;
    /// Syncing drafts to the server.
    SYNC_DRAFTS: sync_drafts, ADVANCED, "sync_drafts", "true", "false", true;
    /// Opening a thread with a click on a message.
    CLICK_TO_REPLY: click_to_reply, DISPLAY, "click_to_reply", "true", "false", true;
    /// Centered rather than full width messages.
    CENTERED: centered, DISPLAY, "channel_display_mode", "centered", "full", false;
    /// Colored names in compact messages.
    COLORIZE_NAMES: colorize_names, DISPLAY, "colorize_usernames", "true", "false", true;
    /// Availability on message avatars.
    AVATAR_STATUS: avatar_status, DISPLAY, "availability_status_on_posts", "true", "false", true;
    /// The sidebar's Unreads section.
    UNREAD_SECTION: unread_section, SIDEBAR, "show_unread_section", "true", "false", false;
}

/// Whether a local setting is on, what changes it, and whether that is not
/// how Matty comes.
type Flag = (bool, fn(&mut Settings, bool), bool);

/// What a setting is when nobody touched it.
pub(super) static USUAL: LazyLock<Settings> = LazyLock::new(Settings::default);

/// A local switch's [`Flag`]: `flag!(settings.tint_own)`.
macro_rules! flag {
    ($settings:ident.$($field:tt)+) => {
        (
            $settings.$($field)+,
            |settings: &mut Settings, on| settings.$($field)+ = on,
            $settings.$($field)+ != USUAL.$($field)+,
        )
    };
}

#[cfg(not(target_family = "wasm"))]
pub(super) use flag;

/// A row with a switch for a local setting.
pub(super) fn local_row(
    id: &'static str,
    title: SharedString,
    detail: SharedString,
    flag: Flag,
) -> Row {
    let changed = flag.2;
    let row = Row::new(id, title.clone()).description(detail).local();
    Row {
        changed,
        ..row.control(local_switch(id!("{id}.switch"), title, flag))
    }
}

/// A row with a switch for a setting the account keeps.
fn synced_row(
    id: &'static str,
    title: SharedString,
    detail: SharedString,
    switch: &'static Synced,
    cx: &Context<MainWindow>,
) -> Row {
    let on = (switch.is)(settings::get(cx));
    let control = Switch::new(id!("{id}.switch"))
        .checked(on)
        .aria_label(title.clone())
        .on_change(cx.listener(move |this, &on, _, cx| this.set_switch(switch, on, cx)));
    Row {
        changed: on != (switch.is)(&USUAL),
        ..Row::new(id, title)
            .description(detail)
            .account()
            .control(control)
    }
}

/// A switch for a local setting.
pub(super) fn local_switch(
    id: impl Into<gpui_kit::ElementId>,
    label: SharedString,
    (checked, write, _): Flag,
) -> Switch {
    Switch::new(id)
        .checked(checked)
        .aria_label(label)
        .on_change(move |&next, _, cx| settings::change(cx, |s| write(s, next)))
}

/// Takes the account's message display, clock, name format and send key
/// from `preferences` into `settings`. A preference the user never set on
/// the server leaves the local choice as it is.
pub(crate) fn mirror(preferences: &[Preference], settings: &mut Settings) {
    if let Some(value) = find(preferences, DISPLAY, "message_display") {
        settings.display = match value {
            "compact" => MessageDisplay::Compact,
            _ => MessageDisplay::Standard,
        };
    }
    if let Some(value) = find(preferences, DISPLAY, "use_military_time") {
        settings.clock = match value {
            "true" => ClockFormat::TwentyFourHour,
            _ => ClockFormat::TwelveHour,
        };
    }
    for switch in SYNCED {
        if let Some(value) = find(preferences, switch.category, switch.name) {
            (switch.set)(settings, switch.read(value));
        }
    }
    if let Some(value) = find(preferences, "notifications", "email_interval") {
        settings.email_interval = value.parse().unwrap_or(30);
    }
    if let Some(limit) = find(preferences, SIDEBAR, "limit_visible_dms_gms")
        .and_then(|value| value.trim().parse().ok())
        .filter(|limit| *limit > 0)
    {
        settings.visible_dms = limit;
    }
    if let Some(value) = find(preferences, DISPLAY, "name_format") {
        settings.name_format =
            NameFormat::from_server(value).unwrap_or(NameFormat::NicknameFullName);
    }
    let ctrl = find(preferences, ADVANCED, "send_on_ctrl_enter");
    let code = find(preferences, ADVANCED, "code_block_ctrl_enter");
    if ctrl.is_some() || code.is_some() {
        // The web app's defaults: off for every message, on for code blocks.
        settings.send_on = match (ctrl.unwrap_or("false"), code.unwrap_or("true")) {
            ("true", _) => SendKey::ModEnter,
            (_, "true") => SendKey::CodeBlocks,
            _ => SendKey::Enter,
        };
    }
}

/// Asks for one file, or for one folder with `directories`. Says so when
/// the system has no file picker to show.
pub(super) fn pick_path(
    directories: bool,
    prompt: SharedString,
    cx: &App,
) -> impl Future<Output = Option<std::path::PathBuf>> + use<> {
    let answer = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
        files: !directories,
        directories,
        multiple: false,
        prompt: Some(prompt),
    });
    let picked = crate::attachments::dialog_answer(answer, super::style_library::say_error, cx);
    async move { picked.await?.into_iter().next() }
}

pub(crate) fn display_preference(display: MessageDisplay) -> Vec<Preference> {
    let value = match display {
        MessageDisplay::Standard => "clean",
        MessageDisplay::Compact => "compact",
    };
    vec![preference(DISPLAY, "message_display", value)]
}

/// The server preference for how often notification emails come.
pub(crate) fn email_interval_preference(seconds: u32) -> Vec<Preference> {
    vec![preference("notifications", "email_interval", seconds)]
}

/// The server preference for how many direct messages the sidebar shows.
pub(crate) fn visible_dms_preference(limit: usize) -> Vec<Preference> {
    vec![preference(SIDEBAR, "limit_visible_dms_gms", limit)]
}

pub(crate) fn clock_preference(clock: ClockFormat) -> Vec<Preference> {
    let value = match clock {
        ClockFormat::TwelveHour => "false",
        ClockFormat::TwentyFourHour => "true",
    };
    vec![preference(DISPLAY, "use_military_time", value)]
}

pub(crate) fn name_format_preference(format: NameFormat) -> Vec<Preference> {
    let value = match format {
        NameFormat::Username => "username",
        NameFormat::NicknameFullName => "nickname_full_name",
        NameFormat::FullName => "full_name",
    };
    vec![preference(DISPLAY, "name_format", value)]
}

/// The server preferences for a send key, both written as the web app
/// writes them.
pub(crate) fn send_key_preferences(send_on: SendKey) -> Vec<Preference> {
    let (ctrl, code) = match send_on {
        SendKey::Enter => ("false", "false"),
        SendKey::ModEnter => ("true", "true"),
        SendKey::CodeBlocks => ("false", "true"),
    };
    vec![
        preference(ADVANCED, "send_on_ctrl_enter", ctrl),
        preference(ADVANCED, "code_block_ctrl_enter", code),
    ]
}

impl MainWindow {
    /// Changes a setting the account keeps too: the local file now, the
    /// server's preference behind it.
    pub(super) fn set_synced(
        &mut self,
        change: impl FnOnce(&mut Settings),
        preferences: impl FnOnce(&Settings) -> Vec<Preference>,
        cx: &mut Context<Self>,
    ) {
        let before = settings::get(cx).clone();
        settings::change(cx, change);
        let after = settings::get(cx).clone();
        if after == before {
            return;
        }
        self.send(Command::SetPreferences {
            preferences: preferences(&after),
        });
    }

    /// Turns a [`Synced`] setting on or off, here and on the server.
    pub(super) fn set_switch(&mut self, switch: &'static Synced, on: bool, cx: &mut Context<Self>) {
        self.set_synced(
            |settings| (switch.set)(settings, on),
            |settings| vec![switch.preference(settings)],
            cx,
        );
    }

    /// Takes the account's settings the server sent into the local file.
    pub(super) fn mirror_account_preferences(
        &mut self,
        preferences: &[Preference],
        cx: &mut Context<Self>,
    ) {
        // An account that never chose sees join and leave messages the
        // server's way (`EnableJoinLeaveMessageByDefault`).
        let join_leave_default = (find(preferences, ADVANCED, "join_leave").is_none())
            .then(|| !Features::read(cx).join_leave_hidden_by_default);
        let unread_section_default = (find(preferences, SIDEBAR, "show_unread_section").is_none())
            .then(|| Features::read(cx).unread_section_default);
        settings::change(cx, |s| {
            mirror(preferences, s);
            if let Some(default) = join_leave_default {
                s.join_leave = default;
            }
            if let Some(default) = unread_section_default {
                s.unread_section = default;
            }
        });
        self.account_chose_names = find(preferences, DISPLAY, "name_format").is_some();
        self.adopt_server_names(cx);
    }

    /// Shows names the server's way where the account never chose one, or
    /// where the server locks it, as the web app does. Only the local
    /// setting changes: the account keeps no choice it did not make.
    pub(super) fn adopt_server_names(&mut self, cx: &mut Context<Self>) {
        let features = Features::read(cx);
        if !features.teammate_name_display_locked && self.account_chose_names {
            return;
        }
        let Some(format) = features.names else {
            return;
        };
        settings::change(cx, |s| s.name_format = format);
    }

    /// Keeps the account's Mattermost theme for the team on screen current
    /// (#214): `preferences`, when sync sent them, hold every account
    /// preference, themes among them. Reinstalls the theme when the one to
    /// show changed and Preferences says to use it.
    pub(super) fn sync_server_theme(
        &mut self,
        preferences: Option<&[Preference]>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let signed_in = self.live.is_some();
        let changed = match &self.live {
            Some(live) => {
                let team = live.team().map(str::to_owned);
                ServerThemes::update(cx, preferences, team.as_deref())
            }
            None => ServerThemes::clear(cx),
        };
        // The theme is cached for the next start, and dropped on signing
        // out; writing settings reapplies the theme.
        if changed || !signed_in {
            let value = ServerThemes::current_value(cx).map(str::to_owned);
            settings::change(cx, |s| s.mattermost_theme = value);
        }
        if changed {
            crate::apply_theme(window, cx);
            cx.notify();
        }
    }

    /// Adds the keywords typed in `list`'s field, then empties it (#192).
    pub(super) fn add_keywords(
        &mut self,
        list: KeywordList,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = match list {
            KeywordList::Mention => self.keywords.clone(),
            KeywordList::Highlight => self.highlight_keywords.clone(),
        };
        let typed = input.read(cx).value().to_string();
        if typed.trim().is_empty() {
            return;
        }
        let Some(props) = &self.notify_props else {
            return;
        };
        let next = matty_notify::mention::add_keywords(&self.username(cx), props, list, &typed);
        input.set_text("", window, cx);
        self.write_notify_props(next, cx);
    }

    /// Takes `keyword` out of `list` (#192).
    fn remove_keyword(&mut self, list: KeywordList, keyword: &str, cx: &mut Context<Self>) {
        let Some(props) = &self.notify_props else {
            return;
        };
        let next = matty_notify::mention::remove_keyword(props, list, keyword);
        self.write_notify_props(next, cx);
    }

    /// Writes one of the user's `notify_props` to the server (#158). The
    /// server sends the user back, which updates the policy's preferences.
    pub(super) fn set_notify_prop(&mut self, key: &str, value: &str, cx: &mut Context<Self>) {
        let Some(props) = &self.notify_props else {
            return;
        };
        let mut next = props.clone();
        next.insert(key.to_owned(), value.to_owned());
        self.write_notify_props(next, cx);
    }

    /// Turns the automatic reply on or off, with the message typed (#969).
    /// The server sets the user's status to Out of office while it is on.
    pub(super) fn set_auto_reply(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some(props) = &self.notify_props else {
            return;
        };
        let mut next = props.clone();
        next.insert("auto_responder_active".into(), on.to_string());
        next.insert("auto_responder_message".into(), self.auto_reply_message(cx));
        self.write_notify_props(next, cx);
    }

    /// Saves the automatic reply's message when the field loses focus or
    /// takes Enter.
    pub(super) fn save_auto_reply(&mut self, cx: &mut Context<Self>) {
        let message = self.auto_reply_message(cx);
        self.set_notify_prop("auto_responder_message", &message, cx);
    }

    /// The message typed, or the default the field shows when it is empty.
    fn auto_reply_message(&self, cx: &App) -> String {
        let typed = self.auto_reply.read(cx).value().trim().to_owned();
        if typed.is_empty() {
            t!("prefs-auto-reply-default").to_string()
        } else {
            typed
        }
    }

    /// Shows the server's automatic reply message in its field, unless the
    /// user is typing there.
    pub(super) fn show_auto_reply(
        &mut self,
        props: &HashMap<String, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let message = props
            .get("auto_responder_message")
            .map_or("", String::as_str);
        let input = self.auto_reply.clone();
        if Focusable::focus_handle(input.read(cx), cx).is_focused(window)
            || input.read(cx).value().as_ref() == message
        {
            return;
        }
        input.set_text(message.to_owned(), window, cx);
    }

    /// Sends `next` as the user's `notify_props` when it changes them.
    fn write_notify_props(&mut self, next: HashMap<String, String>, cx: &mut Context<Self>) {
        if self.notify_props.as_ref() == Some(&next) {
            return;
        }
        self.send(Request::SetNotifyProps {
            notify_props: next.clone(),
        });
        self.notify_props = Some(next);
        cx.notify();
    }

    /// Turns collapsed reply threads on or off for the user (#157). The
    /// server's preferences come back and every count follows.
    fn set_collapsed_threads(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some((choice, current)) = self.collapsed_threads else {
            return;
        };
        if current == on {
            return;
        }
        self.send(Command::SetCollapsedThreads { on });
        self.collapsed_threads = Some((choice, on));
        cx.notify();
    }

    /// Asks for a folder and saves downloads there from now on (#160).
    fn choose_download_folder(&mut self, cx: &mut Context<Self>) {
        let answer = pick_path(true, t!("prefs-download-folder-choose"), cx);
        cx.spawn(async move |_, cx| {
            let Some(folder) = answer.await else {
                return;
            };
            cx.update(|cx| settings::change(cx, |s| s.download_folder = Some(folder)));
        })
        .detach();
    }
}

impl MainWindow {
    /// "Reset all local settings". What the account decides is not local:
    /// its copy here is put back from the server's.
    fn reset_all(&mut self, cx: &mut Context<Self>) {
        settings::change(cx, reset_all_local);
        let shown = self.shown_server(cx);
        if let Some(preferences) = self
            .watches
            .get(&shown)
            .map(|watch| watch.account_preferences().to_vec())
        {
            self.mirror_account_preferences(&preferences, cx);
        }
    }

    pub(super) fn settings_page(
        &mut self,
        section: Section,
        selects: &mut PageSelects,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = UiTheme::read(cx).clone();
        let narrow = window.viewport_size().width < scaled(&theme, 480.);
        let groups = self.settings_groups(section, selects, window, cx);
        if let Some(row) = selects.goto.as_ref() {
            open_fold_of(row, &groups, &selects.folds);
        }
        let watched = selects.goto.clone().zip(selects.arrive.clone());
        let folds = Folds {
            open: selects.folds.clone(),
            view: cx.entity().downgrade(),
        };
        let dialogs = self.settings_dialogs(selects, window, cx);
        let groups: Vec<AnyElement> = groups
            .into_iter()
            .map(|group| render_group(group, Some(&folds), &watched, narrow, window, cx))
            .collect();
        render_page(
            section.label(),
            Some(section.summary()),
            groups,
            narrow,
            &theme,
        )
        .child(dialogs)
        .into_any_element()
    }

    /// The cards with a matching row, each headed by its section and its own
    /// name, so a result says where it is kept.
    pub(super) fn settings_search(
        &mut self,
        query: &str,
        selects: &mut PageSelects,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = UiTheme::read(cx).clone();
        let query = query.to_lowercase();
        let narrow = window.viewport_size().width < scaled(&theme, 480.);
        let go = selects.go.clone();
        let mut cards = Vec::new();
        for (section, mut group) in self.found_groups(&query, selects, window, cx) {
            // The first row found is the one to show there; a card found by
            // its own name shows from its top.
            let named = group.label.to_lowercase().contains(&query);
            let target = match group.rows.first() {
                Some(row) if !named => row.id.clone(),
                _ => group.id.clone(),
            };
            group.label = t!(
                "settings-search-place",
                section = section.label().to_string(),
                card = group.label.to_string()
            );
            group.go = go.clone().map(|go| -> Go {
                Rc::new(move |window, cx| go(section, target.clone(), window, cx))
            });
            cards.push(render_group(group, None, &None, narrow, window, cx));
        }
        let dialogs = self.settings_dialogs(selects, window, cx);
        if cards.is_empty() {
            return div()
                .size_full()
                .centered()
                .p(theme.space(8.))
                .child(style::empty_state(
                    LucideIcon::Search,
                    t!("settings-search-none", query = query.clone()),
                    t!("settings-search-none-detail"),
                    cx,
                ))
                .child(dialogs)
                .into_any_element();
        }
        render_page(t!("settings-search-results"), None, cards, narrow, &theme)
            .child(dialogs)
            .into_any_element()
    }

    /// The cards with what `query`, in lower case, finds, each with its
    /// section and only the rows that match, whether they are folded on
    /// their page or not.
    fn found_groups(
        &mut self,
        query: &str,
        selects: &mut PageSelects,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<(Section, Group)> {
        let mut found = Vec::new();
        for section in Section::shown() {
            let whole = section.label().to_lowercase().contains(query);
            for mut group in self.settings_groups(section, selects, window, cx) {
                // A card that matches shows whole, with what is under it,
                // such as the themes to pick from.
                if !(whole
                    || group.label.to_lowercase().contains(query)
                    || words(&group.id).is_some_and(|words| words.contains(query)))
                {
                    group.rows.retain(|row| row.matches(query));
                    group.after = None;
                    group.reorder = None;
                }
                if !group.rows.is_empty() || group.after.is_some() {
                    found.push((section, group));
                }
            }
        }
        found
    }

    /// How many rows the pages have, how many of them are folded, and the
    /// ones the search doesn't find by their own title.
    pub(crate) fn unfound_settings_for_tests(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (usize, usize, Vec<String>) {
        let selects = &mut PageSelects::default();
        let (mut rows, mut folded, mut unfound) = (0, 0, Vec::new());
        for section in Section::shown() {
            let titles: Vec<(SharedString, SharedString, bool)> = self
                .settings_groups(section, selects, window, cx)
                .into_iter()
                .flat_map(|group| group.rows)
                .map(|row| (row.id, row.title, row.rare))
                .collect();
            for (id, title, rare) in titles {
                rows += 1;
                folded += usize::from(rare);
                let found = self.found_groups(&title.to_lowercase(), selects, window, cx);
                if !found.iter().any(|(place, group)| {
                    *place == section && group.rows.iter().any(|row| row.id == id)
                }) {
                    unfound.push(format!("{title} ({id})")); // i18n-ignore
                }
            }
        }
        (rows, folded, unfound)
    }

    pub(super) fn settings_groups(
        &mut self,
        section: Section,
        selects: &mut PageSelects,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Group> {
        let mut groups = match section {
            Section::General => self.general(cx),
            Section::Appearance => self.appearance(selects, window, cx),
            Section::Messages => self.messages(selects, window, cx),
            Section::Links => self.links(selects, window, cx),
            Section::Notifications => self.notifications(selects, window, cx),
            #[cfg(not(target_family = "wasm"))]
            Section::Calls => self.calls_page(window, cx),
            #[cfg(target_family = "wasm")]
            Section::Calls => Vec::new(),
            Section::Servers => self.servers_page(selects, cx),
            Section::Keyboard => keyboard(settings::get(cx), cx),
            Section::Advanced => self.advanced(selects, cx),
        };
        for row in groups.iter_mut().flat_map(|group| &mut group.rows) {
            row.draw_select(selects, window, cx);
        }
        groups
    }

    /// Muted words (#1493): posts that hold one fold and don't notify.
    fn muted_words_rows(&self, cx: &mut Context<Self>) -> [Row; 2] {
        let theme = UiTheme::read(cx).clone();
        let label = t!("prefs-muted-words");
        let view = cx.entity().downgrade();
        let settings = settings::get(cx);
        let hours = settings.muted_word_hours;
        let ends = muted_word_ends_label(&settings.muted_word_ends, cx);
        let kept = hidden_users::words(cx);
        [
            Row::new("preferences.muted-words", label.clone())
                .description(t!("prefs-muted-words-detail"))
                .stacked()
                .control(keyword_editor(
                    "preferences.muted-words",
                    label,
                    &self.muted_words,
                    kept,
                    move |word, cx| {
                        let word = word.to_lowercase();
                        let mut words = hidden_users::words(cx);
                        words.retain(|kept| *kept != word);
                        hidden_users::set_words(words, cx);
                        settings::change(cx, |s| {
                            s.muted_word_ends.retain(|(kept, _)| *kept != word)
                        });
                        view.update(cx, |_, cx| cx.notify()).ok();
                    },
                    &theme,
                )),
            Row::new("preferences.muted-words.for", t!("prefs-muted-words-for"))
                .description(ends.unwrap_or_else(|| t!("prefs-muted-words-for-detail")))
                .select(
                    &[
                        (0, "0", t!("prefs-muted-words-for-good")),
                        (24, "24", t!("prefs-muted-words-for-day")),
                        (168, "168", t!("prefs-muted-words-for-week")),
                    ],
                    if matches!(hours, 24 | 168) { hours } else { 0 },
                    |hours, _, cx| settings::change(cx, |s| s.muted_word_hours = hours),
                )
                .local(),
        ]
    }

    /// Hidden people and messages (#1574): what the user hid, and a way
    /// back that doesn't mean finding each card or row again.
    /// Hidden people need the synced preferences; hidden messages are this
    /// computer's and show without them.
    fn hidden_rows(&self, people: bool, cx: &mut Context<Self>) -> Vec<Row> {
        let mut rows = Vec::new();
        if people {
            rows.push(self.hidden_people_row(cx));
        }
        let posts = settings::get(cx).hidden_posts.len();
        if posts > 0 {
            let label = t!("prefs-hidden-messages");
            rows.push(
                Row::new("preferences.hidden-messages", label)
                    .description(t!("prefs-hidden-messages-detail", count = posts))
                    .control(
                        outline_sm(
                            "preferences.hidden-messages.show",
                            t!("prefs-hidden-messages-show"),
                        )
                        .on_click(cx.listener(|_, _, _, cx| {
                            hidden_users::show_all_posts(cx);
                            cx.notify();
                        })),
                    )
                    .local()
                    // Folded, but nothing the user set.
                    .rare(false),
            );
        }
        rows
    }

    fn hidden_people_row(&self, cx: &mut Context<Self>) -> Row {
        let tags: Vec<Div> = hidden_users::people(cx)
            .into_iter()
            .map(|id| {
                let tag_id = format!("preferences.hidden-people.{id}").into();
                let name = self.person_name(&id);
                let remove = cx.listener(move |_, _, _, cx| {
                    hidden_users::set(&id, false, cx);
                    cx.notify();
                });
                removable(tag_id, name, None, remove)
            })
            .collect();
        let any = !tags.is_empty();
        collected(
            Row::new("preferences.hidden-people", t!("prefs-hidden-people")),
            tags,
            t!("prefs-hidden-people-none"),
            t!("prefs-hidden-people-detail"),
            cx,
        )
        .rare(any)
    }

    /// `@ada`, for a person the user made a choice about.
    fn person_name(&self, id: &str) -> SharedString {
        let profile = self.live.as_ref().and_then(|live| live.profile_by_id(id));
        match profile {
            Some(profile) if profile.username.is_empty() => profile.display_name,
            Some(profile) => format!("@{}", profile.username).into(),
            None => t!("prefs-hidden-someone"),
        }
    }

    /// The sidebar row `id` on any team, and whether every team's sidebar
    /// is here to say that there is none.
    fn row_anywhere(&self, id: &str) -> (Option<ChannelRow>, bool) {
        self.live
            .as_ref()
            .map_or((None, false), |live| live.row_on_any_team(id))
    }

    /// The Reminders card: its settings, then the messages waiting for a
    /// reply (#1594): what "Remind me if no reply" armed for the signed-in
    /// account, soonest first, each with where, when, and a way to stop
    /// waiting.
    fn reply_reminders_group(&self, cx: &mut Context<Self>) -> Group {
        let settings = settings::get(cx).clone();
        let account = self.shown_server(cx);
        let now = clock::now();
        let clock = ClockFormat::current(cx);
        let theme = UiTheme::read(cx).clone();
        let group = Group::new("preferences.reply-reminders", t!("prefs-reminders-card"))
            .note(t!("prefs-this-computer"))
            .row(local_row(
                "preferences.paused-summary",
                t!("prefs-paused-summary"),
                t!("prefs-paused-summary-detail"),
                flag!(settings.paused_summary),
            ))
            .row(local_row(
                "preferences.away-summary",
                t!("prefs-away-summary"),
                t!("prefs-away-summary-detail"),
                flag!(settings.away_summary),
            ))
            .row(
                Row::new(
                    "preferences.reply-reminders.mentions",
                    t!("prefs-mention-reminder"),
                )
                .description(t!("prefs-mention-reminder-detail"))
                // Unanswered mentions (#1691).
                .select(
                    &[
                        (0, "0", t!("prefs-mention-reminder-off")),
                        (1, "1", t!("prefs-mention-reminder-after", hours = 1)),
                        (2, "2", t!("prefs-mention-reminder-after", hours = 2)),
                        (4, "4", t!("prefs-mention-reminder-after", hours = 4)),
                        (8, "8", t!("prefs-mention-reminder-after", hours = 8)),
                    ],
                    match settings.mention_reminder_hours {
                        hours @ (1 | 2 | 4 | 8) => hours,
                        _ => 0,
                    },
                    |hours, this, cx| {
                        settings::change(cx, |s| s.mention_reminder_hours = hours);
                        this.time_mentions(cx);
                    },
                ),
            );
        let mut group = if settings.mention_reminder_hours > 0 {
            group.row(local_row(
                "preferences.reply-reminders.direct",
                t!("prefs-direct-reminder"),
                t!("prefs-direct-reminder-detail"),
                flag!(settings.direct_reminder),
            ))
        } else {
            group
        };
        group = group
            .row(
                Row::new(
                    "preferences.reply-reminders.default",
                    t!("prefs-reminders-default"),
                )
                .description(t!("prefs-reminders-default-detail"))
                // What the W key sets (#1625).
                .select(
                    &After::ALL.map(|after| (after, after.key(), after.label(&now))),
                    After::from_key(&settings.nudge_default).unwrap_or(After::TomorrowMorning),
                    |after, _, cx| settings::change(cx, |s| s.nudge_default = after.key().into()),
                )
                .also(t!("prefs-reminders"))
                .rare(settings.nudge_default != USUAL.nudge_default),
            )
            .fold(
                local_row(
                    "preferences.reply-reminders.questions",
                    t!("prefs-remind-questions"),
                    t!("prefs-remind-questions-detail"),
                    flag!(settings.remind_questions),
                )
                .also(t!("prefs-reminders")),
            );
        for nudge in settings
            .nudges
            .iter()
            .filter(|nudge| nudge.account == account)
        {
            let place = self
                .row_anywhere(&nudge.channel_id)
                .0
                .map(|row| row.real_name.unwrap_or(row.name).to_string())
                .unwrap_or_default();
            let when = if nudge.due_ms <= now.timestamp().as_millisecond() {
                t!("prefs-reminders-overdue")
            } else {
                crate::scheduled::when_label(nudge.due_ms, &now, clock)
            };
            let excerpt = match nudge.excerpt.trim() {
                "" => t!("prefs-reminders-no-text"),
                text => SharedString::from(text.to_string()),
            };
            let post = nudge.post_id.clone();
            let view = cx.entity().downgrade();
            group = group.row(
                Row::new(
                    SharedString::from(format!("preferences.reply-reminders.{post}")),
                    excerpt,
                )
                .also(t!("prefs-reminders"))
                .description({
                    let line = if place.is_empty() {
                        t!("prefs-reminders-when", when = when.to_string())
                    } else {
                        t!(
                            "prefs-reminders-where",
                            channel = place,
                            when = when.to_string()
                        )
                    };
                    // Whose reply it waits for, when it asked by name.
                    let awaited: Vec<String> = nudge
                        .awaited
                        .iter()
                        .filter_map(|id| self.live.as_ref()?.user(id))
                        .map(|user| format!("@{}", user.username))
                        .collect();
                    if awaited.is_empty() {
                        line
                    } else {
                        t!(
                            "prefs-reminders-awaited",
                            line = line.to_string(),
                            people = awaited.join(" ")
                        )
                    }
                })
                .control(
                    style::row(&theme, 2.)
                        // One still on a pending id has no message to show.
                        .when(!nudges::unsent(nudge), |buttons| {
                            let clicked = matty_notify::Clicked {
                                channel_id: nudge.channel_id.clone(),
                                post_id: nudge.post_id.clone(),
                                root_id: if nudge.thread == nudge.post_id {
                                    String::new()
                                } else {
                                    nudge.thread.clone()
                                },
                                activation_token: None,
                            };
                            buttons.child(
                                outline_sm(
                                    SharedString::from(format!(
                                        "preferences.reply-reminders.{post}.open"
                                    )),
                                    t!("prefs-reminders-open"),
                                )
                                .aria_label(t!(
                                    "prefs-reminders-open-label",
                                    excerpt = nudge.excerpt.clone()
                                ))
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        this.open_notification(clicked.clone(), window, cx)
                                    },
                                )),
                            )
                        })
                        .child(
                            outline_sm(
                                SharedString::from(format!(
                                    "preferences.reply-reminders.{post}.cancel"
                                )),
                                t!("prefs-reminders-cancel"),
                            )
                            .aria_label(t!(
                                "prefs-reminders-cancel-label",
                                excerpt = nudge.excerpt.clone()
                            ))
                            .on_click(move |_, _, cx| {
                                nudges::cancel(&post, cx);
                                view.update(cx, |_, cx| cx.notify()).ok();
                            }),
                        ),
                ),
            );
        }
        group
    }

    /// The names the user gave sidebar rows for themselves (#1593), each
    /// with the real name and a way to drop it; a row the user is no
    /// longer in says so.
    fn aliases_row(&self, cx: &mut Context<Self>) -> Row {
        let mut aliases: Vec<(String, SharedString)> = user_notes::aliases(cx)
            .into_iter()
            .map(|(id, alias)| {
                let (row, loaded) = self.row_anywhere(&id);
                let label = match row {
                    Some(row) => t!(
                        "prefs-aliases-tag",
                        alias = alias.to_string(),
                        name = row.name.to_string()
                    ),
                    // Gone only once every team's sidebar is here to say so.
                    None if loaded => t!("prefs-aliases-gone", alias = alias.to_string()),
                    None => alias,
                };
                (id, label)
            })
            .collect();
        aliases.sort_by_key(|a| a.1.to_lowercase());
        let tags = aliases.into_iter().map(|(id, name)| {
            let tag_id = format!("preferences.aliases.{id}").into();
            let remove = cx.listener(move |_, _, _, cx| {
                user_notes::set(&user_notes::alias_key(&id), "", cx);
                cx.notify();
            });
            removable(tag_id, name, None, remove)
        });
        collected(
            Row::new("preferences.aliases", t!("prefs-aliases")),
            tags.collect(),
            t!("prefs-aliases-none"),
            t!("prefs-aliases-detail"),
            cx,
        )
    }

    /// The color tags the user put on sidebar rows (#1598), each named
    /// with its row and color, and a way to take it off.
    fn color_tags_row(&self, cx: &mut Context<Self>) -> Row {
        let mut tagged: Vec<(String, ColorTag, SharedString)> = user_notes::tags(cx)
            .into_iter()
            .filter_map(|(id, name)| {
                let color = ColorTag::from_name(&name)?;
                let (row, loaded) = self.row_anywhere(&id);
                let label = match row {
                    Some(row) => t!(
                        "prefs-color-tags-tag",
                        name = row.name.to_string(),
                        color = color.label().to_string()
                    ),
                    None if loaded => {
                        t!("prefs-color-tags-gone", color = color.label().to_string())
                    }
                    None => color.label(),
                };
                Some((id, color, label))
            })
            .collect();
        tagged.sort_by_key(|tag| {
            let order = ColorTag::ALL
                .iter()
                .position(|c| *c == tag.1)
                .unwrap_or(usize::MAX);
            (order, tag.2.to_lowercase())
        });
        let tags = tagged.into_iter().map(|(id, color, name)| {
            let tag_id = format!("preferences.color-tags.{id}").into();
            let remove = cx.listener(move |_, _, _, cx| {
                user_notes::set(&user_notes::tag_key(&id), "", cx);
                cx.notify();
            });
            removable(tag_id, name, Some(color.color().into()), remove)
        });
        collected(
            Row::new("preferences.color-tags", t!("prefs-color-tags")),
            tags.collect(),
            t!("prefs-color-tags-none"),
            t!("prefs-color-tags-detail"),
            cx,
        )
    }

    /// Adds what the muted-words field holds, split at commas (#1493).
    pub(super) fn add_muted_words(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.muted_words.read(cx).value().to_string();
        if typed.trim().is_empty() {
            return;
        }
        let before = hidden_users::words(cx);
        let mut words = before.clone();
        words.extend(hidden_users::parse_words(&typed.replace(',', "\n")));
        let words = hidden_users::parse_words(&words.join("\n"));
        let added: Vec<String> = words
            .iter()
            .filter(|word| !before.contains(word))
            .cloned()
            .collect();
        if hidden_users::set_words(words, cx) {
            if !added.is_empty() {
                settings::change(cx, |s| {
                    // An end left from an earlier time on the list goes.
                    s.muted_word_ends.retain(|(word, _)| !added.contains(word));
                    if s.muted_word_hours > 0 {
                        let end = channel::now_ms() + i64::from(s.muted_word_hours) * 3_600_000;
                        s.muted_word_ends
                            .extend(added.iter().map(|word| (word.clone(), end)));
                    }
                });
            }
            self.muted_words.set_text("", window, cx);
        } else {
            self.push_error(t!("prefs-muted-words-full").to_string(), cx);
        }
        cx.notify();
    }

    /// Takes muted words whose time is up off the list (#1819). A word
    /// not on the list, as before the lists load, is left to a later look.
    pub(super) fn expire_muted_words(&mut self, cx: &mut Context<Self>) {
        let now = channel::now_ms();
        let ends = &settings::get(cx).muted_word_ends;
        if !ends.iter().any(|(_, end)| *end <= now) {
            return;
        }
        let mut words = hidden_users::words(cx);
        let due: Vec<String> = ends
            .iter()
            .filter(|(word, end)| *end <= now && words.contains(word))
            .map(|(word, _)| word.clone())
            .collect();
        if due.is_empty() {
            return;
        }
        words.retain(|word| !due.contains(word));
        if hidden_users::set_words(words, cx) {
            settings::change(cx, |s| {
                s.muted_word_ends.retain(|(word, _)| !due.contains(word))
            });
            cx.notify();
        }
    }

    /// Adds what the urgent-words field holds, split at commas (#2047).
    pub(super) fn add_urgent_words(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.urgent_words.read(cx).value().to_string();
        if typed.trim().is_empty() {
            return;
        }
        settings::change(cx, |s| settings::add_words(&mut s.urgent_words, &typed));
        self.urgent_words.set_text("", window, cx);
        cx.notify();
    }

    /// Urgent words (#2047): direct messages and mentions with one get
    /// through Do not disturb and quiet hours.
    fn urgent_words_row(&self, cx: &mut Context<Self>) -> Row {
        let theme = UiTheme::read(cx).clone();
        let label = t!("prefs-urgent-words");
        let view = cx.entity().downgrade();
        let words = settings::get(cx).urgent_words.clone();
        let changed = !words.is_empty();
        Row::new("preferences.urgent-words", label.clone())
            .description(t!("prefs-urgent-words-detail"))
            .stacked()
            .control(keyword_editor(
                "preferences.urgent-words",
                label,
                &self.urgent_words,
                words,
                move |word, cx| {
                    settings::change(cx, |s| s.urgent_words.retain(|kept| kept != word));
                    view.update(cx, |_, cx| cx.notify()).ok();
                },
                &theme,
            ))
            .also(t!("prefs-dnd-reply-group"))
            .local()
            .rare(changed)
    }

    /// Quiet hours (#1486): this computer's notification schedule.
    fn quiet_hours_rows(
        &mut self,
        selects: &mut PageSelects,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Row> {
        let settings = settings::get(cx).clone();
        let quiet = settings.quiet_hours;
        let theme = UiTheme::read(cx).clone();
        let label = t!("prefs-quiet-hours-label");
        let schedule = Row::new("preferences.quiet-hours", label.clone())
            .also(t!("prefs-quiet-hours"))
            .description(if quiet.on && quiet.holds_now() {
                t!("prefs-quiet-hours-now")
            } else {
                t!("prefs-quiet-hours-detail")
            })
            .control(local_switch(
                "preferences.quiet-hours.switch",
                label,
                flag!(settings.quiet_hours.on),
            ));
        if !quiet.on {
            return vec![schedule];
        }
        let clock = settings.clock;
        let hours: Vec<(&'static str, SharedString)> = HOURS
            .iter()
            .map(|value| {
                let minutes = value.parse().unwrap_or_default();
                (*value, SharedString::from(clock.format(minutes)))
            })
            .collect();
        let chosen = |minutes: u16| HOURS.get(usize::from(minutes / 60)).copied().unwrap_or("0");
        let set = |write: fn(&mut Settings, u16)| {
            move |value: &str, _: &mut Self, cx: &mut Context<Self>| {
                let minutes = value.parse().unwrap_or_default();
                settings::change(cx, |s| write(s, minutes));
            }
        };
        let from = selects.get(
            "preferences.quiet-hours.from",
            &hours,
            chosen(quiet.from),
            set(|s, minutes| s.quiet_hours.from = minutes),
            window,
            cx,
        );
        let until = selects.get(
            "preferences.quiet-hours.until",
            &hours,
            chosen(quiet.until),
            set(|s, minutes| s.quiet_hours.until = minutes),
            window,
            cx,
        );
        vec![
            schedule,
            Row::new("preferences.quiet-hours.span", t!("prefs-quiet-hours-span")).control(
                style::row(&theme, 2.)
                    .child(
                        div()
                            .w(scaled(&theme, 120.))
                            .child(Select::new(&from).aria_label(t!("prefs-quiet-hours-from"))),
                    )
                    .child(t!("prefs-quiet-hours-to"))
                    .child(
                        div()
                            .w(scaled(&theme, 120.))
                            .child(Select::new(&until).aria_label(t!("prefs-quiet-hours-until"))),
                    ),
            ),
            Row::new(
                "preferences.quiet-hours.days-off",
                t!("prefs-quiet-hours-days-off"),
            )
            .description(t!("prefs-quiet-hours-days-off-detail"))
            .control(self.days_off(quiet, cx)),
            local_row(
                "preferences.quiet-hours.show-dnd",
                t!("prefs-quiet-hours-show-dnd"),
                t!("prefs-quiet-hours-show-dnd-detail"),
                flag!(settings.quiet_hours.show_dnd),
            )
            .rare(quiet.show_dnd),
        ]
    }

    /// Screen sharing's part in quiet time.
    fn sharing_rows(cx: &App) -> [Row; 2] {
        let settings = settings::get(cx);
        [
            local_row(
                "preferences.sharing-quiet",
                t!("prefs-sharing-quiet"),
                t!("prefs-sharing-quiet-detail"),
                flag!(settings.sharing_quiet),
            )
            .fold(),
            local_row(
                "preferences.sharing-hides-direct",
                t!("prefs-sharing-hides-direct"),
                t!("prefs-sharing-hides-direct-detail"),
                flag!(settings.sharing_hides_direct),
            )
            .fold(),
        ]
    }

    /// The week as toggles, from the day it starts, each pressed when that
    /// day is quiet all day (#1828).
    fn days_off(&self, quiet: crate::quiet_hours::QuietHours, cx: &App) -> impl IntoElement {
        use jiff::civil::Weekday;
        let theme = UiTheme::read(cx).clone();
        let first = WeekStart::current(cx).first_day();
        let mut day = Weekday::from_sunday_zero_offset(first as i8).unwrap_or(Weekday::Monday);
        let mut row = div().flex().flex_wrap().gap(theme.space(1.));
        for _ in 0..7 {
            let short = match day {
                Weekday::Monday => t!("prefs-day-short-monday"),
                Weekday::Tuesday => t!("prefs-day-short-tuesday"),
                Weekday::Wednesday => t!("prefs-day-short-wednesday"),
                Weekday::Thursday => t!("prefs-day-short-thursday"),
                Weekday::Friday => t!("prefs-day-short-friday"),
                Weekday::Saturday => t!("prefs-day-short-saturday"),
                Weekday::Sunday => t!("prefs-day-short-sunday"),
            };
            let this_day = day;
            row = row.child(
                crate::ui::toggle::Toggle::new(id!("preferences.quiet-hours.off.{day:?}"))
                    .variant(crate::ui::toggle::ToggleVariant::Outline)
                    .size(crate::ui::toggle::ToggleSize::Sm)
                    .pressed(quiet.is_off(day))
                    .aria_label(right_pane::weekday(day))
                    .on_change(move |&pressed, _, cx| {
                        settings::change(cx, |s| {
                            s.quiet_hours = s.quiet_hours.with_day_off(this_day, pressed)
                        })
                    })
                    .child(short),
            );
            day = day.next();
        }
        row
    }

    fn general(&self, cx: &mut Context<Self>) -> Vec<Group> {
        // A browser tab has no login items, tray, download folder or
        // updater: the page loads the latest Matty each time.
        if cfg!(target_family = "wasm") {
            let counted = settings::get(cx).usage_count;
            return vec![
                Group::new("preferences.updates", t!("prefs-updates")).row(
                    Row::new(
                        "preferences.version",
                        t!("prefs-version", version = crate::VERSION),
                    )
                    .description(t!("prefs-update-web")),
                ),
                self.usage_group(counted),
            ];
        }
        let settings = settings::get(cx).clone();
        let download_folder = settings
            .download_folder
            .clone()
            .or_else(dirs::download_dir)
            .map(|path| SharedString::from(path.display().to_string()))
            .unwrap_or_else(|| t!("prefs-download-folder-default"));
        let mut startup = Group::new("preferences.startup", t!("prefs-window"));
        let opens_at_login = crate::login_item::is_supported();
        if opens_at_login {
            startup = startup.row(local_row(
                "preferences.launch-at-login",
                t!("prefs-launch-at-login"),
                t!("prefs-launch-at-login-detail"),
                flag!(settings.launch_at_login),
            ));
        }
        if opens_at_login && settings.launch_at_login {
            startup = startup.row(local_row(
                "preferences.launch-minimized",
                t!("prefs-launch-minimized"),
                t!("prefs-launch-minimized-detail"),
                flag!(settings.launch_minimized),
            ));
        }
        // macOS keeps Matty in the dock when its window closes, so only
        // Linux and Windows have a tray to keep it in.
        if !cfg!(target_os = "macos") {
            startup = startup.row(local_row(
                "preferences.close-to-tray",
                t!("prefs-close-to-tray"),
                t!("prefs-close-to-tray-detail"),
                flag!(settings.close_to_tray),
            ));
        }
        let files = Group::new("preferences.files", t!("prefs-files")).row(
            Row::new("preferences.download-folder", t!("prefs-download-folder"))
                .description(download_folder)
                .control(
                    outline_sm(
                        "preferences.download-folder.change",
                        t!("prefs-download-folder-change"),
                    )
                    .aria_label(t!("prefs-download-folder-change-label"))
                    .on_click(cx.listener(|this, _, _, cx| this.choose_download_folder(cx))),
                ),
        );
        let status = self.updater.read(cx).status();
        let updates_itself = !matches!(status, UpdateStatus::Unsupported);
        let status_text = match status {
            UpdateStatus::Unsupported => t!("prefs-update-status-unsupported"),
            UpdateStatus::NotChecked if settings.check_updates_automatically => {
                t!("prefs-update-status-not-checked")
            }
            UpdateStatus::NotChecked => t!("prefs-update-status-manual"),
            UpdateStatus::Checking => t!("prefs-update-status-checking"),
            UpdateStatus::UpToDate { minutes } => {
                t!("prefs-update-status-up-to-date", minutes = minutes)
            }
            UpdateStatus::Failed => t!("prefs-update-status-failed"),
            UpdateStatus::Ready(version) => {
                t!("prefs-update-status-ready", version = version)
            }
        };
        let mut updates = Group::new("preferences.updates", t!("prefs-updates")).row(
            Row::new(
                "preferences.check-updates",
                t!("prefs-version", version = crate::VERSION),
            )
            .description(status_text)
            .control(
                outline_sm(
                    "preferences.check-updates.button",
                    t!("prefs-check-updates-button"),
                )
                .aria_label(t!("prefs-check-updates"))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.updater
                        .update(cx, |updater, cx| updater.check_now(window, cx))
                })),
            ),
        );
        if updates_itself {
            updates = updates.row(local_row(
                "preferences.auto-updates",
                t!("prefs-auto-updates"),
                t!("prefs-auto-updates-detail"),
                flag!(settings.check_updates_automatically),
            ));
        }
        let updates = updates.row(
            Row::new("preferences.update-channel", t!("prefs-update-channel"))
                .description(match settings.update_channel {
                    UpdateChannel::Stable => t!("prefs-update-stable-hint"),
                    UpdateChannel::Beta => t!("prefs-update-beta-hint"),
                })
                .select(
                    &[
                        (UpdateChannel::Stable, "stable", t!("prefs-update-stable")),
                        (UpdateChannel::Beta, "beta", t!("prefs-update-beta")),
                    ],
                    settings.update_channel,
                    |channel, _, cx| settings::change(cx, |s| s.update_channel = channel),
                ),
        );
        let privacy = self.usage_group(settings.usage_count);
        vec![startup, files, updates, privacy]
    }

    /// The anonymous usage count: its switch, or what turned it off, and
    /// the page that says what is sent.
    fn usage_group(&self, on: bool) -> Group {
        let blocked_by = crate::usage::blocked_by();
        let site_allows = crate::site::allows_usage_count();
        Group::new("preferences.usage", t!("prefs-privacy"))
            .row(
                Row::new("preferences.usage-count", t!("prefs-usage-count"))
                    .description(match blocked_by {
                        Some(signal) if cfg!(target_family = "wasm") => {
                            t!("prefs-usage-count-browser", signal = signal)
                        }
                        Some(variable) => t!("prefs-usage-count-env", variable = variable),
                        None if !site_allows => t!("prefs-usage-count-site"),
                        None => t!("prefs-usage-count-detail"),
                    })
                    .control(
                        local_switch(
                            "preferences.usage-count.switch",
                            t!("prefs-usage-count"),
                            (
                                on && blocked_by.is_none() && site_allows,
                                |s, v| s.usage_count = v,
                                false,
                            ),
                        )
                        .disabled(blocked_by.is_some() || !site_allows),
                    ),
            )
            .row(
                Row::new("preferences.usage-what", t!("prefs-usage-what"))
                    .description(t!("prefs-usage-what-detail"))
                    .control(
                        outline_sm(
                            "preferences.usage-what.button",
                            t!("prefs-usage-what-button"),
                        )
                        .aria_label(t!("prefs-usage-what-label"))
                        .on_click(|_, _, cx| crate::browser::open(crate::usage::PRIVACY_URL, cx)),
                    ),
            )
    }

    /// The Links page (#2458): whether the system hands Matty links from
    /// other apps, and where every other link goes while it does. Every
    /// state has a row with words in it: nothing to pick is said, not left
    /// blank.
    pub(super) fn links(
        &mut self,
        _selects: &mut PageSelects,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Group> {
        #[cfg(not(target_os = "macos"))]
        let (groups, _) = (Vec::new(), cx);
        #[cfg(target_os = "macos")]
        let mut groups = Vec::new();
        #[cfg(target_os = "macos")]
        let chosen_before = settings::get(cx).links.browser.clone();
        #[cfg(target_os = "macos")]
        {
            let takes = crate::browser::matty_takes_web_links();
            let label = t!("prefs-links-outside");
            let state = links_state(
                takes,
                crate::browser::matty_is_default(),
                crate::browser::default_browser().map(|browser| browser.name),
            );
            let (line, can_change) = match &state {
                LinksState::Cannot => (t!("prefs-links-outside-cannot"), false),
                LinksState::Default => (t!("prefs-links-outside-default"), false),
                LinksState::Other {
                    browser: Some(browser),
                } => (
                    t!("prefs-links-outside-other", browser = browser.clone()),
                    true,
                ),
                LinksState::Other { browser: None } => (t!("prefs-links-outside-nodefault"), true),
            };
            let mut row = Row::new("preferences.links.outside", t!("prefs-links-default-row"))
                .description(line);
            if can_change {
                // The button is wide and the line is long, so the button
                // goes under the copy: beside it, a row cuts its line after
                // two narrow lines, mid-word at the narrowest page width.
                // The row is in System Settings' Desktop & Dock pane, which
                // has no address of its own: the pane opens, the row is at
                // its bottom.
                row = row.stacked().control(
                    Button::new("preferences.links.system-settings")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .label(t!("prefs-make-default"))
                        .on_click(|_, _, cx| {
                            crate::browser::open(
                                "x-apple.systempreferences:com.apple.Desktop-Settings.extension",
                                cx,
                            )
                        }),
                );
            }
            groups.push(
                Group::new("preferences.links.outside", label.clone())
                    .note(t!("prefs-this-computer"))
                    .row(row),
            );
        }
        // The browser other links go to, whenever this build takes web
        // links: it matters once Matty is the default one, and is chosen
        // ahead of time.
        #[cfg(target_os = "macos")]
        if crate::browser::matty_takes_web_links() {
            let options: Vec<(&'static str, SharedString)> = crate::browser::installed()
                .iter()
                .map(|browser| (browser.id, browser.name.clone().into()))
                .collect();
            let label = t!("prefs-other-links");
            let mut group = Group::new("preferences.links.browser", label.clone())
                .note(t!("prefs-this-computer"));
            if options.is_empty() {
                group = group.row(
                    Row::new("preferences.links.browser", t!("prefs-other-links-row"))
                        .description(t!("prefs-other-links-none")),
                );
            } else {
                // The chosen browser, else the one other links go to now,
                // else the first one found: the picker always shows one.
                let chosen = chosen_before
                    .filter(|id| options.iter().any(|(other, _)| other == id))
                    .or_else(|| {
                        crate::browser::other_links().and_then(|browser| {
                            options
                                .iter()
                                .any(|(other, _)| *other == browser.id)
                                .then(|| browser.id.to_owned())
                        })
                    })
                    .unwrap_or_else(|| options[0].0.to_owned());
                group = group.row(
                    Row::new("preferences.links.browser", t!("prefs-other-links-row"))
                        .description(t!("prefs-other-links-detail"))
                        .select_named(&options, &chosen, |value, _, cx| {
                            crate::browser::set_chosen(Some(value.to_owned()));
                            settings::change(cx, |s| s.links.browser = Some(value.to_owned()));
                        }),
                );
            }
            groups.push(group);
        }
        groups
    }

    fn messages(
        &mut self,
        selects: &mut PageSelects,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Group> {
        let theme = UiTheme::read(cx).clone();
        let settings = settings::get(cx).clone();
        let names_locked = Features::read(cx).teammate_name_display_locked;
        let mut reading = Group::new("preferences.reading", t!("prefs-reading"))
            .synced()
            .row(
                Row::new("preferences.display", t!("prefs-display"))
                    .description(match settings.display {
                        MessageDisplay::Standard => t!("prefs-display-standard-hint"),
                        MessageDisplay::Compact => t!("prefs-display-compact-hint"),
                    })
                    .select(
                        &[
                            (
                                MessageDisplay::Standard,
                                "standard",
                                t!("prefs-display-standard"),
                            ),
                            (
                                MessageDisplay::Compact,
                                "compact",
                                t!("prefs-display-compact"),
                            ),
                        ],
                        settings.display,
                        |display, this, cx| {
                            this.set_synced(
                                |s| s.display = display,
                                |s| display_preference(s.display),
                                cx,
                            )
                        },
                    ),
            );
        if settings.display == MessageDisplay::Compact {
            reading = reading.row(synced_row(
                "preferences.colorize-names",
                t!("prefs-colorize-names"),
                t!("prefs-colorize-names-detail"),
                &COLORIZE_NAMES,
                cx,
            ));
        }
        let reading = reading
            .row(
                Row::new("preferences.width", t!("prefs-width"))
                    .description(t!("prefs-width-detail"))
                    .select(
                        &[
                            (false, "full", t!("prefs-width-full")),
                            (true, "centered", t!("prefs-width-centered")),
                        ],
                        settings.centered,
                        |centered, this, cx| this.set_switch(&CENTERED, centered, cx),
                    ),
            )
            .row(
                Row::new("preferences.names", t!("prefs-names-label"))
                    .description(if names_locked {
                        t!("prefs-names-locked")
                    } else {
                        match settings.name_format {
                            NameFormat::NicknameFullName => t!("prefs-names-nickname-hint"),
                            NameFormat::FullName => t!("prefs-names-full-hint"),
                            NameFormat::Username => t!("prefs-names-username-hint"),
                        }
                    })
                    .disabled(names_locked)
                    .select(
                        &[
                            (
                                NameFormat::NicknameFullName,
                                "nickname",
                                t!("prefs-names-nickname"),
                            ),
                            (NameFormat::FullName, "full", t!("prefs-names-full")),
                            (NameFormat::Username, "username", t!("prefs-names-username")),
                        ],
                        settings.name_format,
                        |format, this, cx| {
                            this.account_chose_names = true;
                            this.set_synced(
                                |s| s.name_format = format,
                                |s| name_format_preference(s.name_format),
                                cx,
                            )
                        },
                    ),
            )
            .row(synced_row(
                "preferences.link-previews",
                t!("prefs-link-previews"),
                t!("prefs-link-previews-detail"),
                &LINK_PREVIEWS,
                cx,
            ))
            .fold(synced_row(
                "preferences.collapse-previews",
                t!("prefs-collapse-previews"),
                t!("prefs-collapse-previews-detail"),
                &COLLAPSE_PREVIEWS,
                cx,
            ))
            .row(
                Row::new("preferences.preview-muted", t!("prefs-preview-muted"))
                    .description(t!("prefs-preview-muted-detail"))
                    .stacked()
                    .control(site_tags(
                        "preferences.preview-muted",
                        &settings.preview_muted_sites,
                        |settings, site| settings.mute_previews(site, false),
                        &theme,
                    ))
                    .local()
                    .rare(!settings.preview_muted_sites.is_empty()),
            )
            .fold(synced_row(
                "preferences.formatting",
                t!("prefs-formatting"),
                t!("prefs-formatting-detail"),
                &FORMATTING,
                cx,
            ))
            .fold(synced_row(
                "preferences.emoticons",
                t!("prefs-emoticons"),
                t!("prefs-emoticons-detail"),
                &EMOTICONS,
                cx,
            ))
            .fold(synced_row(
                "preferences.avatar-status",
                t!("prefs-avatar-status"),
                t!("prefs-avatar-status-detail"),
                &AVATAR_STATUS,
                cx,
            ))
            .fold(local_row(
                "preferences.show-positions",
                t!("prefs-show-positions"),
                t!("prefs-show-positions-detail"),
                flag!(settings.show_positions),
            ))
            .fold(local_row(
                "preferences.tint-own",
                t!("prefs-tint-own"),
                t!("prefs-tint-own-detail"),
                flag!(settings.tint_own),
            ))
            .fold(synced_row(
                "preferences.join-leave",
                t!("prefs-join-leave"),
                t!("prefs-join-leave-detail"),
                &JOIN_LEAVE,
                cx,
            ))
            .fold(local_row(
                "preferences.show-typing",
                t!("prefs-show-typing"),
                t!("prefs-show-typing-detail"),
                flag!(settings.show_typing),
            ));
        let zone = self.zone_row(selects, window, cx);
        let view = cx.entity().downgrade();
        let dates = Group::new("preferences.dates", t!("prefs-dates"))
            .note(t!("prefs-this-computer"))
            .row(
                Row::new("preferences.clock", t!("prefs-clock"))
                    .segmented(
                        &[
                            (ClockFormat::TwelveHour, "12", t!("prefs-clock-12")),
                            (ClockFormat::TwentyFourHour, "24", t!("prefs-clock-24")),
                        ],
                        settings.clock,
                        move |clock, cx| {
                            view.update(cx, |this, cx| {
                                this.set_synced(
                                    |s| s.clock = clock,
                                    |s| clock_preference(s.clock),
                                    cx,
                                )
                            })
                            .ok();
                        },
                    )
                    .account(),
            )
            .row(
                Row::new("preferences.date-style", t!("prefs-date-style"))
                    .description(t!("prefs-date-style-detail"))
                    .segmented(
                        &[
                            (DateStyle::MonthFirst, "month", t!("prefs-date-style-month")),
                            (DateStyle::DayFirst, "day", t!("prefs-date-style-day")),
                            (DateStyle::Iso, "iso", t!("prefs-date-style-iso")),
                        ],
                        settings.date_style,
                        |style, cx| settings::change(cx, |s| s.date_style = style),
                    )
                    .rare(settings.changed(|s| s.date_style)),
            )
            .fold(local_row(
                "preferences.relative-times",
                t!("prefs-relative-times"),
                t!("prefs-relative-times-detail"),
                flag!(settings.relative_times),
            ))
            .row(
                Row::new("preferences.week-start", t!("prefs-week-start"))
                    .description(t!("prefs-week-start-detail"))
                    .segmented(
                        &[
                            (WeekStart::System, "system", t!("prefs-week-start-system")),
                            (WeekStart::Monday, "monday", t!("prefs-week-start-monday")),
                            (WeekStart::Sunday, "sunday", t!("prefs-week-start-sunday")),
                        ],
                        settings.week_start,
                        |start, cx| settings::change(cx, |s| s.week_start = start),
                    )
                    .rare(settings.week_start != USUAL.week_start),
            )
            .rows(zone.map(Row::account));
        let mut unread = Group::new("preferences.unread", t!("prefs-unread-threads"))
            .synced()
            .row(
                Row::new("preferences.open-at", t!("prefs-open-at"))
                    .description(t!("prefs-open-at-detail"))
                    .select(
                        &[
                            (false, "left-off", t!("prefs-open-at-left-off")),
                            (true, "newest", t!("prefs-open-at-newest")),
                        ],
                        settings.open_at_newest,
                        |newest, this, cx| this.set_switch(&OPEN_AT_NEWEST, newest, cx),
                    ),
            );
        let mut threads_on = false;
        if let Some((true, on)) = self.collapsed_threads {
            threads_on = on;
            unread = unread.row(
                Row::new(
                    "preferences.collapsed-threads",
                    t!("prefs-collapsed-threads"),
                )
                .description(t!("prefs-collapsed-threads-detail"))
                .control(
                    Switch::new("preferences.collapsed-threads.switch")
                        .checked(on)
                        .aria_label(t!("prefs-collapsed-threads"))
                        .on_change(cx.listener(move |this, &next, _, cx| {
                            this.set_collapsed_threads(next, cx)
                        })),
                ),
            );
        }
        unread = unread
            .row(synced_row(
                "preferences.click-to-reply",
                t!("prefs-click-to-reply"),
                t!("prefs-click-to-reply-detail"),
                &CLICK_TO_REPLY,
                cx,
            ))
            .fold(local_row(
                "preferences.read-at-bottom",
                t!("prefs-read-at-bottom"),
                t!("prefs-read-at-bottom-detail"),
                flag!(settings.read_at_bottom),
            ))
            .fold(local_row(
                "preferences.next-unread",
                t!("prefs-next-unread"),
                t!("prefs-next-unread-detail"),
                flag!(settings.next_unread_link),
            ))
            .row(local_row(
                "preferences.fold-bot-posts",
                t!("prefs-fold-bot-posts"),
                t!("prefs-fold-bot-posts-detail"),
                flag!(settings.fold_bot_posts),
            ));
        if threads_on {
            unread = unread.fold(local_row(
                "preferences.auto-unfollow-quiet",
                t!("prefs-auto-unfollow-quiet"),
                t!(
                    "prefs-auto-unfollow-quiet-detail",
                    days = crate::threads::QUIET_DAYS
                ),
                flag!(settings.auto_unfollow_quiet),
            ));
        }
        let toolbar = Group::new("preferences.hover-buttons", t!("prefs-hover-buttons"))
            .note(t!("prefs-this-computer"))
            .row(synced_row(
                "preferences.quick-reactions",
                t!("prefs-quick-reactions"),
                t!("prefs-quick-reactions-detail"),
                &QUICK_REACTIONS,
                cx,
            ))
            .rows(Self::hover_button_rows(cx));
        let mod_enter = match Platform::current() {
            Platform::MacOs => t!("prefs-send-cmd-enter"),
            Platform::Other => t!("prefs-send-ctrl-enter"),
        };
        let seconds = |seconds: u32| t!("prefs-undo-send-seconds", seconds = seconds);
        let mut writing = Group::new("preferences.writing", t!("prefs-writing"))
            .note(t!("prefs-this-computer"))
            .row(
                Row::new("preferences.send", t!("prefs-send"))
                    .description(match settings.send_on {
                        SendKey::Enter => t!("prefs-send-enter-hint"),
                        SendKey::ModEnter => t!("prefs-send-mod-enter-hint"),
                        SendKey::CodeBlocks => {
                            t!("prefs-send-code-blocks-hint", key = mod_enter.to_string())
                        }
                    })
                    .select(
                        &[
                            (SendKey::Enter, "enter", t!("prefs-send-enter")),
                            (SendKey::ModEnter, "mod-enter", mod_enter),
                            (
                                SendKey::CodeBlocks,
                                "code-blocks",
                                t!("prefs-send-code-blocks"),
                            ),
                        ],
                        settings.send_on,
                        |send_on, this, cx| {
                            this.set_synced(
                                |s| s.send_on = send_on,
                                |s| send_key_preferences(s.send_on),
                                cx,
                            )
                        },
                    )
                    .account(),
            )
            .row(local_row(
                "preferences.format-bar",
                t!("prefs-format-bar"),
                t!("prefs-format-bar-detail"),
                (
                    !settings.hide_formatting,
                    |s, v| s.hide_formatting = !v,
                    settings.hide_formatting,
                ),
            ));
        // The web has no dictionary to check with.
        if !cfg!(target_arch = "wasm32") {
            writing = writing.row(local_row(
                "preferences.check-spelling",
                t!("prefs-check-spelling"),
                t!("prefs-check-spelling-detail"),
                flag!(settings.check_spelling),
            ));
        }
        let writing = writing
            .row(
                Row::new("preferences.undo-send", t!("prefs-undo-send"))
                    .description(t!("prefs-undo-send-detail"))
                    .select(
                        &[
                            (0, "0", t!("prefs-undo-send-off")),
                            (5, "5", seconds(5)),
                            (10, "10", seconds(10)),
                            (20, "20", seconds(20)),
                        ],
                        match settings.undo_send {
                            0 => 0,
                            1..=5 => 5,
                            6..=10 => 10,
                            _ => 20,
                        },
                        |seconds, _, cx| settings::change(cx, |s| s.undo_send = seconds),
                    ),
            )
            .row(
                Row::new("preferences.undo-delete", t!("prefs-undo-delete"))
                    .description(t!("prefs-undo-delete-detail"))
                    .select(
                        &[
                            (0, "0", t!("prefs-undo-send-off")),
                            (5, "5", seconds(5)),
                            (10, "10", seconds(10)),
                        ],
                        match settings.undo_delete {
                            0 => 0,
                            1..=5 => 5,
                            _ => 10,
                        },
                        |seconds, _, cx| settings::change(cx, |s| s.undo_delete = seconds),
                    )
                    .rare(settings.undo_delete != USUAL.undo_delete),
            )
            .fold(synced_row(
                "preferences.sync-drafts",
                t!("prefs-sync-drafts"),
                t!("prefs-sync-drafts-detail"),
                &SYNC_DRAFTS,
                cx,
            ))
            .rows(Self::spelling_language_row(&settings))
            .rows(self.dictionary_row(&settings, cx))
            .fold(local_row(
                "preferences.clean-links",
                t!("prefs-clean-links"),
                t!("prefs-clean-links-detail"),
                flag!(settings.clean_links),
            ))
            .fold(local_row(
                "preferences.paste-code",
                t!("prefs-paste-code"),
                t!("prefs-paste-code-detail"),
                flag!(settings.paste_code_blocks),
            ))
            .row(
                Row::new("preferences.skin-tone", t!("prefs-skin-tone"))
                    .description(t!("prefs-skin-tone-detail"))
                    .control(skin_tones(settings.skin_tone, &theme))
                    .rare(settings.skin_tone != USUAL.skin_tone),
            );
        let checks = Group::new("preferences.checks", t!("prefs-checks"))
            .note(t!("prefs-this-computer"))
            .row(local_row(
                "preferences.attachment-check",
                t!("prefs-attachment-check"),
                t!("prefs-attachment-check-detail"),
                flag!(settings.attachment_check),
            ))
            .row(local_row(
                "preferences.secret-check",
                t!("prefs-secret-check"),
                t!("prefs-secret-check-detail"),
                flag!(settings.secret_check),
            ))
            .row(local_row(
                "preferences.mention-check",
                t!("prefs-mention-check"),
                t!("prefs-mention-check-detail"),
                flag!(settings.mention_check),
            ))
            .fold(local_row(
                "preferences.duplicate-check",
                t!("prefs-duplicate-check"),
                t!("prefs-duplicate-check-detail"),
                flag!(settings.duplicate_check),
            ))
            .row(
                local_row(
                    "preferences.quiet-thread-check",
                    t!("prefs-quiet-thread-check"),
                    t!("prefs-quiet-thread-check-detail"),
                    flag!(settings.quiet_thread_check),
                )
                .rare(settings.changed(|s| s.quiet_thread_check)),
            )
            .fold(local_row(
                "preferences.guard-outside",
                t!("prefs-guard-outside"),
                t!("prefs-guard-outside-detail"),
                flag!(settings.guard_outside),
            ));
        let privacy = Group::new("preferences.privacy", t!("prefs-privacy"))
            .note(t!("prefs-this-computer"))
            .row(
                Row::new("preferences.remote-images", t!("prefs-remote-images"))
                    .description(match settings.load_remote_images {
                        RemoteImages::Always => t!("prefs-remote-images-always-hint"),
                        RemoteImages::Ask => t!("prefs-remote-images-ask-hint"),
                    })
                    .select(
                        &[
                            (
                                RemoteImages::Always,
                                "always",
                                t!("prefs-remote-images-always"),
                            ),
                            (RemoteImages::Ask, "ask", t!("prefs-remote-images-ask")),
                        ],
                        settings.load_remote_images,
                        |choice, _, cx| settings::change(cx, |s| s.load_remote_images = choice),
                    ),
            )
            .rows((settings.load_remote_images == RemoteImages::Ask).then(|| {
                Row::new("preferences.image-sites", t!("prefs-image-sites"))
                    .description(t!("prefs-image-sites-detail"))
                    .stacked()
                    .control(site_tags(
                        "preferences.image-sites",
                        &settings.image_sites,
                        |settings, site| settings.trust_images(site, false),
                        &theme,
                    ))
            }))
            .row(local_row(
                "preferences.send-typing",
                t!("prefs-send-typing"),
                t!("prefs-send-typing-detail"),
                flag!(settings.send_typing),
            ))
            .rows(
                Features::read(cx)
                    .last_active
                    .then(|| self.last_active_row(cx)),
            );
        vec![
            reading,
            dates,
            unread,
            toolbar,
            writing,
            checks,
            self.links_group(cx),
            self.own_choices_group(cx),
            privacy,
        ]
    }

    /// Whether others see when the user was last online.
    fn last_active_row(&self, cx: &mut Context<Self>) -> Row {
        let on = self
            .live
            .as_ref()
            .is_none_or(|live| live.shares_last_active());
        Row::new("preferences.last-active", t!("prefs-last-active"))
            .description(t!("prefs-last-active-detail"))
            .control(
                Switch::new("preferences.last-active.switch")
                    .checked(on)
                    .aria_label(t!("prefs-last-active"))
                    .on_change(cx.listener(move |this, &next, _, cx| {
                        if let Some(live) = this.live.as_mut() {
                            live.set_my_prop(
                                "show_last_active",
                                if next { "true" } else { "false" },
                            );
                        }
                        cx.notify();
                    })),
            )
            .account()
    }

    /// The form of copied links, and what the user typed in for messages to
    /// use: their meeting link, their lists of people, and links for issue
    /// keys.
    fn links_group(&self, cx: &mut Context<Self>) -> Group {
        let settings = settings::get(cx);
        let (copied, issue_link, rules) = (
            settings.copied_links,
            !settings.issue_link.is_empty(),
            !settings.link_rules.is_empty(),
        );
        let mut rows = self.link_rule_rows(cx).into_iter();
        Group::new("preferences.links", t!("prefs-links"))
            .note(t!("prefs-this-computer"))
            .row(
                Row::new("preferences.copied-links", t!("prefs-copied-links"))
                    .description(match copied {
                        CopiedLinks::Web => t!("prefs-copied-links-web-hint"),
                        CopiedLinks::App => t!("prefs-copied-links-app-hint"),
                    })
                    .select(
                        &[
                            (CopiedLinks::Web, "web", t!("prefs-copied-links-web")),
                            (CopiedLinks::App, "app", t!("prefs-copied-links-app")),
                        ],
                        copied,
                        |form, _, cx| settings::change(cx, |s| s.copied_links = form),
                    ),
            )
            .row(self.meeting_link_row(cx))
            .rows(self.mention_list_rows(cx))
            .rows(rows.next().map(|row| row.rare(rules)))
            // Copying and pasting rules is part of the same setting.
            .rows(rows.map(|row| row.rare(false)))
            .row(self.issue_link_row(cx).rare(issue_link))
    }

    /// The channels with choices of the user's own (#1827), each with what
    /// they are, Open and Reset.
    fn own_choices_group(&self, cx: &mut Context<Self>) -> Group {
        let mut group = Group::new("preferences.own-choices", t!("prefs-own-choices-card"));
        let mut rows = self.channel_choice_rows(cx);
        rows.extend(self.people_choice_rows(cx));
        for (index, row) in rows.into_iter().enumerate() {
            group = group.row(if index < OWN_CHOICES_SHOWN {
                row
            } else {
                // Folded because there are many.
                row.rare(false)
            });
        }
        group
    }

    fn channel_choice_rows(&self, cx: &mut Context<Self>) -> Vec<Row> {
        let ids = right_pane::channels_with_own_choices(cx);
        if ids.is_empty() {
            return vec![
                Row::new("preferences.own-choices", t!("prefs-own-choices"))
                    .description(t!("prefs-own-choices-none")),
            ];
        }
        let mut rows: Vec<(SharedString, String, bool)> = ids
            .into_iter()
            .map(|id| match self.row_anywhere(&id) {
                (Some(row), _) => (row.name, id, true),
                (None, true) => (t!("prefs-own-choices-gone"), id, false),
                (None, false) => (id.clone().into(), id, false),
            })
            .collect();
        rows.sort_by_key(|row| row.0.to_lowercase());
        rows.into_iter()
            .map(|(name, id, here)| {
                let row_id: SharedString = format!("preferences.own-choices.{id}").into();
                let choices = (right_pane::own_choices(&id, cx).into_iter())
                    .map(|c| profile::PersonChoice {
                        label: c.label,
                        undo: c.undo,
                    })
                    .collect();
                let channel: SharedString = id.into();
                let open = here.then(|| {
                    outline_sm(id!("{row_id}.open"), t!("prefs-own-choices-open")).on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.open_in_focused_pane(channel.clone(), window, cx)
                        }),
                    )
                });
                choice_row(row_id, name, t!("prefs-own-choices"), choices, open, cx)
            })
            .collect()
    }

    /// The people with choices of the user's own (#1887), each with what
    /// they are and Reset.
    fn people_choice_rows(&self, cx: &mut Context<Self>) -> Vec<Row> {
        let ids = profile::people_with_own_choices(cx);
        if ids.is_empty() {
            return vec![
                Row::new("preferences.people-choices", t!("prefs-people-choices"))
                    .description(t!("prefs-people-choices-none")),
            ];
        }
        let mut rows: Vec<(SharedString, String)> = ids
            .into_iter()
            .map(|id| (self.person_name(&id), id))
            .collect();
        rows.sort_by_key(|row| row.0.to_lowercase());
        rows.into_iter()
            .filter_map(|(name, id)| {
                let choices = profile::person_choices(&id, cx);
                let row_id = format!("preferences.people-choices.{id}").into();
                let label = t!("prefs-people-choices");
                (!choices.is_empty()).then(|| choice_row(row_id, name, label, choices, None, cx))
            })
            .collect()
    }

    /// "My meeting link" (#1739): the room "Insert my meeting link" puts
    /// in a message.
    fn meeting_link_row(&self, cx: &App) -> Row {
        let typed = self.meeting_link.typed(cx);
        let detail = if typed.is_empty() || settings::is_web_link(&typed) {
            t!("prefs-meeting-link-detail")
        } else {
            t!("prefs-meeting-link-invalid")
        };
        let label = t!("prefs-meeting-link");
        Row::new("preferences.meeting-link", label.clone())
            .description(detail)
            .stacked()
            .control(Input::new(&self.meeting_link).aria_label(label))
    }

    /// "New issue link" (#1876): where "Open an issue" on a message goes.
    fn issue_link_row(&self, cx: &App) -> Row {
        let typed = self.issue_link.typed(cx);
        let detail = if typed.is_empty() || issue_link::usable(&typed) {
            t!("prefs-issue-link-detail")
        } else {
            t!("prefs-issue-link-invalid")
        };
        let label = t!("prefs-issue-link");
        Row::new("preferences.issue-link", label.clone())
            .description(detail)
            .stacked()
            .control(Input::new(&self.issue_link).aria_label(label))
    }

    /// Keeps the new-issue link typed in Settings when it can make an
    /// issue, or clears it when the field is empty (#1876).
    pub(super) fn save_issue_link(&mut self, cx: &mut Context<Self>) {
        let typed = self.issue_link.typed(cx);
        if typed.is_empty() || issue_link::usable(&typed) {
            settings::change(cx, |settings| settings.issue_link = typed);
        }
        cx.notify();
    }

    /// Shows the links as saved when something other than their fields
    /// changed them, such as an import; a link half typed stays.
    pub(super) fn refill_links(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = settings::get(cx);
        let saved = [settings.meeting_link.clone(), settings.issue_link.clone()];
        let shown = std::mem::replace(&mut self.saved_links, saved.clone());
        let fields = [self.meeting_link.clone(), self.issue_link.clone()];
        for ((field, saved), shown) in fields.iter().zip(saved).zip(shown) {
            if saved != shown && field.typed(cx) != saved {
                field.set_text(saved, window, cx);
            }
        }
    }

    /// Keeps the meeting link typed in Settings when it is a web link, or
    /// clears it when the field is empty (#1739).
    pub(super) fn save_meeting_link(&mut self, cx: &mut Context<Self>) {
        let typed = self.meeting_link.typed(cx);
        if typed.is_empty() || settings::is_web_link(&typed) {
            settings::change(cx, |settings| settings.meeting_link = typed);
        }
        cx.notify();
    }

    /// The user's own mention lists (#1693), one per line, each with a
    /// way to remove it.
    fn mention_list_rows(&self, cx: &mut Context<Self>) -> Vec<Row> {
        let theme = UiTheme::read(cx).clone();
        let label = t!("prefs-mention-lists");
        let lists = settings::get(cx).mention_lists.clone();
        let labels: Vec<String> = lists.iter().map(MentionList::label).collect();
        let labels_text = labels.join("\n");
        vec![
            Row::new("preferences.mention-lists", label.clone())
                .description(t!("prefs-mention-lists-detail"))
                .stacked()
                .control(keyword_editor(
                    "preferences.mention-lists",
                    label,
                    &self.mention_lists,
                    labels,
                    move |removed, cx| {
                        settings::change(cx, |s| {
                            s.mention_lists.retain(|list| list.label() != removed)
                        });
                    },
                    &theme,
                )),
            Row::new(
                "preferences.mention-lists.share",
                t!("prefs-mention-lists-share"),
            )
            .description(t!("prefs-mention-lists-share-detail"))
            .control(copy_and_paste(
                "preferences.mention-lists",
                labels_text,
                (
                    t!("prefs-mention-lists-copy"),
                    t!("prefs-mention-lists-copied"),
                ),
                t!("prefs-mention-lists-paste"),
                Self::paste_mention_lists,
                cx,
            ))
            .rare(false),
        ]
    }

    /// "Paste lists" (#1799): the lists on the clipboard, one per line.
    /// A name already kept stays as it is.
    fn paste_mention_lists(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        let kept = settings::get(cx).mention_lists.clone();
        let Some(added) = MentionList::shared(&text, &kept) else {
            self.push_error(t!("prefs-mention-lists-invalid").to_string(), cx);
            return;
        };
        let count = added.len();
        if count > 0 {
            settings::change(cx, |s| s.mention_lists.extend(added));
        }
        super::style_library::say(t!("prefs-mention-lists-pasted", count = count), false, cx);
        cx.notify();
    }

    /// Adds the mention list the field holds (#1693), or says what is
    /// wrong with it. A list of the same name takes the new people.
    pub(super) fn add_mention_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.mention_lists.read(cx).value().to_string();
        if typed.trim().is_empty() {
            return;
        }
        let Some(list) = MentionList::parse(&typed) else {
            self.push_error(t!("prefs-mention-lists-invalid").to_string(), cx);
            return;
        };
        let lists = &settings::get(cx).mention_lists;
        let replaces = lists.iter().any(|kept| kept.name == list.name);
        if !replaces && lists.len() >= crate::settings::MENTION_LISTS_MAX {
            self.push_error(t!("prefs-mention-lists-full").to_string(), cx);
            return;
        }
        settings::change(cx, |s| {
            s.mention_lists.retain(|kept| kept.name != list.name);
            s.mention_lists.push(list);
        });
        self.mention_lists.set_text("", window, cx);
        cx.notify();
    }

    /// Which buttons a message's hover toolbar holds (#1663).
    fn hover_button_rows(cx: &App) -> Vec<Row> {
        let settings = settings::get(cx);
        let rows: [(&'static str, SharedString, Flag); 6] = [
            (
                "preferences.hover-reply",
                t!("prefs-hover-reply"),
                flag!(settings.hover_buttons.reply),
            ),
            (
                "preferences.hover-save",
                t!("prefs-hover-save"),
                flag!(settings.hover_buttons.save),
            ),
            (
                "preferences.hover-forward",
                t!("prefs-hover-forward"),
                flag!(settings.hover_buttons.forward),
            ),
            (
                "preferences.hover-copy-link",
                t!("prefs-hover-copy-link"),
                flag!(settings.hover_buttons.copy_link),
            ),
            (
                "preferences.hover-mark-unread",
                t!("prefs-hover-mark-unread"),
                flag!(settings.hover_buttons.mark_unread),
            ),
            (
                "preferences.hover-pin",
                t!("prefs-hover-pin"),
                flag!(settings.hover_buttons.pin),
            ),
        ];
        rows.into_iter()
            .map(|(id, label, flag)| {
                Row::new(id, label.clone())
                    .rare(flag.2)
                    .control(local_switch(id!("{id}.switch"), label, flag))
            })
            .collect()
    }

    /// Issue keys as links (#1507): the rules, each a tag, and a field to
    /// add one.
    fn link_rule_rows(&self, cx: &mut Context<Self>) -> Vec<Row> {
        let theme = UiTheme::read(cx).clone();
        let label = t!("prefs-link-rules");
        let rules = settings::get(cx).link_rules.clone();
        let labels: Vec<String> = rules.iter().map(LinkRule::label).collect();
        let kept = Row::new("preferences.link-rules", label.clone())
            .description(t!("prefs-link-rules-detail"))
            .stacked()
            .control(keyword_editor(
                "preferences.link-rules",
                label,
                &self.link_rules,
                labels,
                move |removed, cx| {
                    settings::change(cx, |s| s.link_rules.retain(|rule| rule.label() != removed));
                },
                &theme,
            ));
        let text = rules
            .iter()
            .map(LinkRule::text)
            .collect::<Vec<_>>()
            .join("\n");
        vec![
            kept,
            Row::new("preferences.link-rules.share", t!("prefs-link-rules-share"))
                .description(t!("prefs-link-rules-share-detail"))
                .control(copy_and_paste(
                    "preferences.link-rules",
                    text,
                    (t!("prefs-link-rules-copy"), t!("prefs-link-rules-copied")),
                    t!("prefs-link-rules-paste"),
                    Self::paste_link_rules,
                    cx,
                )),
        ]
    }

    /// Category rules (#1682): each a tag, and a field to add one.
    fn category_rules_row(&self, cx: &mut Context<Self>) -> Row {
        let theme = UiTheme::read(cx).clone();
        let label = t!("prefs-category-rules");
        let rules = settings::get(cx).category_rules.clone();
        let labels: Vec<String> = rules.iter().map(CategoryRule::label).collect();
        Row::new("preferences.category-rules", label.clone())
            .description(t!("prefs-category-rules-detail"))
            .stacked()
            .control(keyword_editor(
                "preferences.category-rules",
                label,
                &self.category_rules,
                labels,
                move |removed, cx| {
                    settings::change(cx, |s| {
                        s.category_rules.retain(|rule| rule.label() != removed)
                    });
                },
                &theme,
            ))
    }

    /// Adds the category rule the field holds (#1682), or says what is
    /// wrong with it. It files the channels already in Channels at once.
    pub(super) fn add_category_rule(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.category_rules.read(cx).value().to_string();
        if typed.trim().is_empty() {
            return;
        }
        let Some(rule) = CategoryRule::parse(&typed) else {
            self.push_error(t!("prefs-category-rules-invalid").to_string(), cx);
            return;
        };
        let rules = &settings::get(cx).category_rules;
        let replaces = rules.iter().any(|kept| kept.prefix == rule.prefix);
        if !replaces && rules.len() >= crate::settings::CATEGORY_RULES_MAX {
            self.push_error(t!("prefs-category-rules-full").to_string(), cx);
            return;
        }
        settings::change(cx, |s| {
            s.category_rules.retain(|kept| kept.prefix != rule.prefix);
            s.category_rules.push(rule);
        });
        self.category_rules.set_text("", window, cx);
        let categories = self.sidebar.read(cx).model().categories.clone();
        self.file_by_rules(&categories, cx);
        cx.notify();
    }

    /// Adds the link rule the field holds (#1507), or says what is wrong
    /// with it.
    pub(super) fn add_link_rule(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.link_rules.read(cx).value().to_string();
        if typed.trim().is_empty() {
            return;
        }
        if self.add_link_rules(&typed, cx) {
            self.link_rules.set_text("", window, cx);
        }
        cx.notify();
    }

    /// "Paste rules" (#1729): the rules on the clipboard, lines and all,
    /// which the one-line field would run together.
    fn paste_link_rules(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        if self.add_link_rules(&text, cx) {
            super::style_library::say(t!("prefs-link-rules-pasted"), false, cx);
        }
        cx.notify();
    }

    /// Adds the rules in `typed`, or says what is wrong with them; true
    /// when they went in. Several at once (#1729) go in together, or none
    /// do.
    fn add_link_rules(&mut self, typed: &str, cx: &mut Context<Self>) -> bool {
        let Some(added) = LinkRule::parse_many(typed) else {
            self.push_error(t!("prefs-link-rules-invalid").to_string(), cx);
            return false;
        };
        let rules = &settings::get(cx).link_rules;
        let kept = rules
            .iter()
            .filter(|kept| !added.iter().any(|rule| rule.prefix == kept.prefix))
            .count();
        let mut prefixes: Vec<&str> = added.iter().map(|rule| rule.prefix.as_str()).collect();
        prefixes.sort_unstable();
        prefixes.dedup();
        if kept + prefixes.len() > crate::settings::LINK_RULES_MAX {
            self.push_error(t!("prefs-link-rules-full").to_string(), cx);
            return false;
        }
        settings::change(cx, |s| {
            for rule in added {
                // A prefix already set takes the new address.
                s.link_rules.retain(|kept| kept.prefix != rule.prefix);
                s.link_rules.push(rule);
            }
        });
        true
    }

    /// The words "Add to Dictionary" kept (#1830), each with a way to take
    /// it out again; none on the web, with checking off, or before any.
    fn dictionary_row(&self, settings: &Settings, cx: &mut Context<Self>) -> Option<Row> {
        if cfg!(target_arch = "wasm32")
            || !settings.check_spelling
            || settings.dictionary.is_empty()
        {
            return None;
        }
        let theme = UiTheme::read(cx).clone();
        let mut words = settings.dictionary.clone();
        words.sort_by_key(|word| word.to_lowercase());
        let tags = words.into_iter().map(|word| {
            let tag_id: SharedString = format!("preferences.dictionary.{word}").into();
            Tag::new(tag_id, SharedString::from(word.clone())).on_remove(move |_, _, cx| {
                let word = word.clone();
                settings::change(cx, |s| s.dictionary.retain(|kept| *kept != word));
            })
        });
        Some(
            Row::new("preferences.dictionary", t!("prefs-dictionary"))
                .description(t!("prefs-dictionary-detail"))
                .stacked()
                .control(style::row(&theme, 1.5).w_full().flex_wrap().children(tags))
                .rare(true),
        )
    }

    /// Which installed dictionary checks spelling, as the desktop app's
    /// spell checker languages: Linux and Windows, while checking is on
    /// and a dictionary is installed. macOS's checker follows the system.
    fn spelling_language_row(settings: &Settings) -> Option<Row> {
        #[cfg(target_family = "wasm")]
        {
            let _ = settings;
            None
        }
        #[cfg(not(target_family = "wasm"))]
        {
            let installed = crate::spelling::installed_languages();
            if installed.is_empty() || !settings.check_spelling {
                return None;
            }
            let mut options = vec![("automatic", t!("prefs-spelling-automatic"))];
            options.extend(
                installed
                    .iter()
                    .map(|language| (language.as_str(), language.replace('_', "-").into())),
            );
            let value = settings
                .spelling_language
                .as_deref()
                .and_then(|chosen| installed.iter().find(|language| *language == chosen))
                .map_or("automatic", String::as_str);
            Some(
                Row::new(
                    "preferences.spelling-language",
                    t!("prefs-spelling-language"),
                )
                .description(t!("prefs-spelling-language-detail"))
                .select_named(&options, value, |value, _, cx| {
                    let chosen = (value != "automatic").then(|| value.to_owned());
                    settings::change(cx, |s| s.spelling_language = chosen);
                })
                .rare(settings.spelling_language.is_some()),
            )
        }
    }

    /// Time zone (#1016): automatic follows the device, as the official
    /// clients do, or a zone picked by hand. Others see the user's local
    /// time from it.
    fn zone_row(
        &mut self,
        selects: &mut PageSelects,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Row> {
        let props = self.live.as_ref()?.me_user()?.timezone.clone();
        let theme = UiTheme::read(cx).clone();
        let device = profile::device_zone().unwrap_or_default();
        let automatic = props
            .get("useAutomaticTimezone")
            .is_none_or(|v| v != "false");
        let chosen = if automatic {
            "automatic".to_string()
        } else {
            props.get("manualTimezone").cloned().unwrap_or_default()
        };
        let mut options: Vec<(&'static str, SharedString)> = vec![(
            "automatic",
            if device.is_empty() {
                t!("prefs-zone-automatic")
            } else {
                t!(
                    "prefs-zone-automatic-named",
                    zone = device.replace('_', " ")
                )
            },
        )];
        options.extend(
            profile::zones()
                .iter()
                .map(|zone| (*zone, SharedString::from(zone.replace('_', " ")))),
        );
        let state = selects.get(
            "preferences.zone",
            &options,
            &chosen,
            move |value, this, cx| {
                let Some(live) = &this.live else {
                    return;
                };
                let Some(me) = live.me_user() else {
                    return;
                };
                let zone = (value != "automatic").then(|| value.to_string());
                let timezone = profile::chosen_zone(&me.timezone, zone, profile::device_zone());
                live.send(Request::UpdateProfile {
                    patch: matty_api::ProfilePatch {
                        timezone: Some(Box::new(timezone)),
                        ..Default::default()
                    },
                });
                cx.notify();
            },
            window,
            cx,
        );
        Some(
            Row::new("preferences.zone", t!("prefs-zone"))
                .description(t!("prefs-zone-detail"))
                .control(
                    div()
                        .flex_shrink_0()
                        .w(scaled(&theme, 260.))
                        .child(crate::ui::combobox::combobox(&state).aria_label(t!("prefs-zone"))),
                )
                .rare(!automatic),
        )
    }

    /// The Notifications section, from the user's `notify_props` with
    /// Mattermost's defaults (#158).
    fn notifications(
        &mut self,
        selects: &mut PageSelects,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Group> {
        let theme = UiTheme::read(cx).clone();
        let local = settings::get(cx).clone();
        let dnd = self.dnd_row(cx).account().also(t!("prefs-status"));
        let dnd_reply = local_row(
            "preferences.dnd-reply",
            t!("prefs-dnd-reply"),
            t!("prefs-dnd-reply-detail"),
            flag!(local.dnd_reply),
        )
        .also(t!("prefs-dnd-reply-group"))
        .fold();
        let urgent_words = self.urgent_words_row(cx);
        let Some(props) = self.notify_props.clone() else {
            let offline = Group::new("preferences.desktop", t!("prefs-what-notifies"))
                .rows(self.browser_permission_row(cx))
                .row(Row::new(
                    "preferences.desktop.offline",
                    t!("prefs-notifications-offline"),
                ));
            let quiet = Group::new("preferences.quiet-time", t!("prefs-quiet-time"))
                .note(t!("prefs-this-computer"))
                .row(dnd)
                .row(urgent_words)
                .row(dnd_reply);
            return vec![offline, quiet];
        };
        let user = matty_notify::UserPrefs::from_props(&self.username(cx), "", &props);
        let sound = selects.get(
            "preferences.notification-sound",
            &super::sounds::options(),
            &super::sounds::chosen(Some(&props)),
            |value, this, cx| this.choose_sound(value, cx),
            window,
            cx,
        );
        // Followed-thread replies only mean something with collapsed reply
        // threads on; with them off, Mattermost's `comments` decides which
        // replies notify, on every device.
        let threads_on = self.collapsed_threads.is_none_or(|(_, on)| on);
        let view = cx.entity().downgrade();
        let on = |key: &str, default: bool| props.get(key).map_or(default, |v| v == "true");
        // The switch of the row `id`, for the notify prop `key`, which is
        // `values.0` when on.
        let switch = |id: &'static str,
                      label: SharedString,
                      checked: bool,
                      key: &'static str,
                      values: (&'static str, &'static str)| {
            let view = view.clone();
            Switch::new(id!("{id}.switch"))
                .checked(checked)
                .aria_label(label)
                .on_change(move |&next, _, cx| {
                    let value = if next { values.0 } else { values.1 };
                    view.update(cx, |this, cx| this.set_notify_prop(key, value, cx))
                        .ok();
                })
        };
        const ON: (&str, &str) = ("true", "false");
        const THREADS: (&str, &str) = ("all", "mention");
        let switch_row = |id, title: SharedString, checked, key, values| {
            Row::new(id, title.clone()).control(switch(id, title, checked, key, values))
        };
        let replies_row = if threads_on {
            switch_row(
                "preferences.desktop-threads",
                t!("prefs-desktop-threads"),
                user.desktop_threads == Level::All,
                "desktop_threads",
                THREADS,
            )
            .description(t!("prefs-desktop-threads-detail"))
        } else {
            Row::new("preferences.replies", t!("prefs-replies"))
                .description(t!("prefs-replies-detail"))
                .select_named(
                    &[
                        ("any", t!("prefs-replies-any")),
                        ("root", t!("prefs-replies-root")),
                        ("never", t!("prefs-replies-never")),
                    ],
                    match props.get("comments").map(String::as_str) {
                        Some("any") => "any",
                        Some("root") => "root",
                        _ => "never",
                    },
                    |value, this, cx| this.set_notify_prop("comments", value, cx),
                )
        };
        let levels = [
            ("all", t!("prefs-desktop-all")),
            ("mention", t!("prefs-desktop-mention")),
            ("none", t!("prefs-desktop-none")),
        ];
        let what = Group::new("preferences.desktop", t!("prefs-what-notifies"))
            .synced()
            .rows(self.browser_permission_row(cx))
            .row(
                Row::new("preferences.desktop", t!("prefs-desktop-label"))
                    .select_named(
                        &levels,
                        match user.desktop {
                            Level::All => "all",
                            Level::Mention => "mention",
                            Level::None => "none",
                        },
                        |value, this, cx| this.set_notify_prop("desktop", value, cx),
                    )
                    .also(t!("prefs-desktop")),
            )
            .row(replies_row)
            .row(
                local_row(
                    "preferences.reactions",
                    t!("prefs-reactions-label"),
                    t!("prefs-reactions-detail"),
                    flag!(local.reaction_notifications),
                )
                .also(t!("prefs-reactions")),
            )
            .row(
                local_row(
                    "preferences.quiet-bots",
                    t!("prefs-quiet-bots"),
                    t!("prefs-quiet-bots-detail"),
                    flag!(local.quiet_bots),
                )
                .also(t!("prefs-quiet-bots-group")),
            )
            .row(self.test_notification_row(cx));
        let sound_row = Row::new("preferences.desktop-sound", t!("prefs-sound"))
            .description(t!("prefs-sound-detail"))
            .control(
                style::row(&theme, 3.)
                    .child(
                        div().w(scaled(&theme, metrics::FIELD_NARROW_WIDTH)).child(
                            Select::new(&sound)
                                .aria_label(t!("prefs-notification-sound"))
                                .disabled(!user.desktop_sound),
                        ),
                    )
                    .child(switch(
                        "preferences.desktop-sound",
                        t!("prefs-sound"),
                        user.desktop_sound,
                        "desktop_sound",
                        ON,
                    )),
            )
            .account();
        // Only where the system's notification rules still decide
        // (matty_notify::MATTERMOST_SOUNDS): not in the browser, which plays
        // its own chimes, nor on Windows.
        let own_sounds = matty_notify::MATTERMOST_SOUNDS.then(|| {
            Row::new(
                "preferences.mattermost-sounds",
                t!("prefs-mattermost-sounds"),
            )
            .description(t!("prefs-mattermost-sounds-detail"))
            .control(
                Switch::new("preferences.mattermost-sounds.switch")
                    .checked(local.mattermost_sounds)
                    .disabled(!user.desktop_sound)
                    .aria_label(t!("prefs-mattermost-sounds"))
                    .on_change(
                        cx.listener(move |this, &next, _, cx| this.choose_sound_style(next, cx)),
                    ),
            )
            .rare(local.mattermost_sounds != USUAL.mattermost_sounds)
        });
        // The account's own first name notifies, whatever name is shown.
        let first_name = self
            .live
            .as_ref()
            .and_then(|live| live.me_user())
            .map(|user| user.first_name.trim().to_owned())
            .unwrap_or_default();
        let first_name_title: SharedString = if first_name.is_empty() {
            t!("prefs-first-name")
        } else {
            t!("prefs-first-name-named", name = first_name)
        };
        let mut mentions = Group::new("preferences.mentions", t!("prefs-words-people"))
            .synced()
            .row(self.keyword_row(KeywordList::Mention, &props, cx))
            .row(
                switch_row(
                    "preferences.first-name",
                    first_name_title,
                    on("first_name", false),
                    "first_name",
                    ON,
                )
                .description(t!("prefs-first-name-detail")),
            )
            .row(
                switch_row(
                    "preferences.channel-wide",
                    t!("prefs-channel-wide"),
                    on("channel", true),
                    "channel",
                    ON,
                )
                .description(t!("prefs-channel-wide-detail")),
            )
            .row(
                switch_row(
                    "preferences.channel-wide-follow",
                    t!("prefs-channel-wide-follow"),
                    on("channel_mention_auto_follow_threads", true),
                    "channel_mention_auto_follow_threads",
                    ON,
                )
                .description(t!("prefs-channel-wide-follow-detail"))
                .rare(!on("channel_mention_auto_follow_threads", true)),
            );
        if self.highlight_keys {
            let list = KeywordList::Highlight;
            let any = !matty_notify::mention::keywords(&self.username(cx), &props, list).is_empty();
            mentions = mentions.row(
                self.keyword_row(list, &props, cx)
                    .also(t!("prefs-highlights"))
                    .rare(any),
            );
        }
        let synced = hidden_users::editable(cx);
        if synced {
            mentions = mentions.rows(self.muted_words_rows(cx));
        }
        mentions = mentions.rows(self.hidden_rows(synced, cx));
        let features = cx.try_global::<Features>().copied().unwrap_or_default();
        let direct_sound = selects.get(
            "preferences.direct-sound",
            &super::sounds::local_options(),
            local.direct_sound.as_deref().unwrap_or(""),
            |value, this, cx| this.choose_local_sound(value, |s, v| s.direct_sound = v, cx),
            window,
            cx,
        );
        let vip_sound = selects.get(
            "preferences.vip-sound",
            &super::sounds::local_options(),
            local.vip_sound.as_deref().unwrap_or(""),
            |value, this, cx| this.choose_local_sound(value, |s, v| s.vip_sound = v, cx),
            window,
            cx,
        );
        let sound_select = |state: &Entity<SelectState>, label: SharedString| {
            div().w(scaled(&theme, metrics::FIELD_NARROW_WIDTH)).child(
                Select::new(state)
                    .aria_label(label)
                    .disabled(!user.desktop_sound),
            )
        };
        let mut sounds = Group::new("preferences.sounds", t!("prefs-how-notified"))
            .note(t!("prefs-this-computer"))
            .row(sound_row)
            .row(
                local_row(
                    "preferences.notification-text",
                    t!("prefs-notification-text"),
                    t!("prefs-notification-text-detail"),
                    flag!(local.notification_text),
                )
                .also(t!("prefs-notification-privacy")),
            )
            // Who it is from picks the sound (#1791).
            .row(
                Row::new("preferences.direct-sound", t!("prefs-direct-sound"))
                    .description(t!("prefs-direct-sound-detail"))
                    .control(sound_select(&direct_sound, t!("prefs-direct-sound")))
                    .also(t!("prefs-sounds-by-sender"))
                    .rare(local.direct_sound.is_some()),
            )
            .row(
                Row::new("preferences.vip-sound", t!("prefs-vip-sound"))
                    .description(t!("prefs-vip-sound-detail"))
                    .control(sound_select(&vip_sound, t!("prefs-vip-sound")))
                    .also(t!("prefs-sounds-by-sender"))
                    .rare(local.vip_sound.is_some()),
            )
            .rows(own_sounds);
        // GPUI asks for attention on macOS and Windows only.
        if cfg!(any(target_os = "macos", target_os = "windows")) {
            let (label, detail) = if cfg!(target_os = "macos") {
                (
                    t!("prefs-attention-dock"),
                    t!("prefs-attention-dock-detail"),
                )
            } else {
                (
                    t!("prefs-attention-taskbar"),
                    t!("prefs-attention-taskbar-detail"),
                )
            };
            sounds = sounds.row(
                local_row(
                    "preferences.attention",
                    label,
                    detail,
                    flag!(local.get_attention),
                )
                .also(t!("prefs-attention"))
                .fold(),
            );
        }
        // A browser tab marks unread messages in its title and icon instead.
        if cfg!(not(target_family = "wasm")) {
            let label = if cfg!(target_os = "macos") {
                t!("prefs-unread-badge-dock")
            } else {
                t!("prefs-unread-badge")
            };
            sounds = sounds
                .fold(
                    local_row(
                        "preferences.unread-badge",
                        label,
                        t!("prefs-unread-badge-detail"),
                        flag!(local.unread_badge),
                    )
                    .also(t!("prefs-badge")),
                )
                .fold(
                    local_row(
                        "preferences.badge-muted-wide",
                        t!("prefs-badge-muted-wide"),
                        t!("prefs-badge-muted-wide-detail"),
                        flag!(local.badge_muted_channel_wide),
                    )
                    .also(t!("prefs-badge")),
                );
        }
        let mut quiet = Group::new("preferences.quiet-time", t!("prefs-quiet-time"))
            .note(t!("prefs-this-computer"))
            .row(dnd)
            .rows(self.quiet_hours_rows(selects, window, cx))
            .row(urgent_words)
            .row(dnd_reply);
        if features.automatic_replies {
            let active = on("auto_responder_active", false);
            quiet = quiet
                .row(
                    Row::new("preferences.auto-reply", t!("prefs-auto-reply-label"))
                        .description(t!("prefs-auto-reply-detail"))
                        .control(
                            Switch::new("preferences.auto-reply.switch")
                                .checked(active)
                                .aria_label(t!("prefs-auto-reply-label"))
                                .on_change(cx.listener(move |this, &next, _, cx| {
                                    this.set_auto_reply(next, cx)
                                })),
                        )
                        .also(t!("prefs-auto-reply"))
                        .account(),
                )
                .row(
                    Row::new(
                        "preferences.auto-reply-message",
                        t!("prefs-auto-reply-message"),
                    )
                    .stacked()
                    .control(
                        Input::new(&self.auto_reply).aria_label(t!("prefs-auto-reply-message")),
                    )
                    .also(t!("prefs-auto-reply"))
                    .account(),
                );
        }
        let quiet = quiet.rows(Self::sharing_rows(cx));
        // Phone and email: the server decides whether it sends either.
        let mut away = Group::new("preferences.push", t!("prefs-phone-email")).synced();
        let mut away_rare = Vec::new();
        if features.push_notifications {
            away = away.row(
                Row::new("preferences.push", t!("prefs-push-label"))
                    .select_named(
                        &levels,
                        props.get("push").map_or("mention", String::as_str),
                        |value, this, cx| this.set_notify_prop("push", value, cx),
                    )
                    .also(t!("prefs-push")),
            );
            if threads_on {
                let all = props.get("push_threads").is_none_or(|v| v == "all");
                away_rare.push(
                    switch_row(
                        "preferences.push-threads",
                        t!("prefs-push-threads"),
                        all,
                        "push_threads",
                        THREADS,
                    )
                    .description(t!("prefs-desktop-threads-detail"))
                    .also(t!("prefs-push"))
                    .rare(!all),
                );
            }
            away_rare.push(
                Row::new("preferences.push-status", t!("prefs-push-status"))
                    .description(t!("prefs-push-status-detail"))
                    .select_named(
                        &[
                            ("online", t!("prefs-push-online")),
                            ("away", t!("prefs-push-away")),
                            ("offline", t!("prefs-push-offline")),
                        ],
                        props.get("push_status").map_or("away", String::as_str),
                        |value, this, cx| this.set_notify_prop("push_status", value, cx),
                    )
                    .also(t!("prefs-push"))
                    .rare(push_status_changed(&props)),
            );
        }
        if features.email_notifications {
            away = away.row(
                switch_row(
                    "preferences.email",
                    t!("prefs-email-label"),
                    on("email", true),
                    "email",
                    ON,
                )
                .description(t!("prefs-email-detail"))
                .also(t!("prefs-email")),
            );
            if threads_on && on("email", true) {
                let all = props.get("email_threads").is_none_or(|v| v == "all");
                away_rare.push(
                    switch_row(
                        "preferences.email-threads",
                        t!("prefs-email-threads"),
                        all,
                        "email_threads",
                        THREADS,
                    )
                    .description(t!("prefs-desktop-threads-detail"))
                    .also(t!("prefs-email"))
                    .rare(!all),
                );
            }
            if features.email_batching && on("email", true) {
                let interval = settings::get(cx).email_interval;
                away_rare.push(
                    Row::new("preferences.email-interval", t!("prefs-email-interval"))
                        .description(t!("prefs-email-interval-detail"))
                        .select(
                            &[
                                (30, "30", t!("prefs-email-immediately")),
                                (900, "900", t!("prefs-email-fifteen")),
                                (3600, "3600", t!("prefs-email-hourly")),
                            ],
                            if matches!(interval, 900 | 3600) {
                                interval
                            } else {
                                30
                            },
                            |seconds, this, cx| {
                                this.set_synced(
                                    |s| s.email_interval = seconds,
                                    |s| email_interval_preference(s.email_interval),
                                    cx,
                                )
                            },
                        )
                        .also(t!("prefs-email"))
                        .rare(interval != USUAL.email_interval),
                );
            }
        }
        let away = away.rows(away_rare);
        let mut groups = vec![what, mentions, sounds, quiet];
        if !away.rows.is_empty() {
            groups.push(away);
        }
        groups.push(self.reply_reminders_group(cx));
        groups
    }

    /// Mattermost's "Troubleshooting notifications": the server's system
    /// bot sends the user a direct message that notifies on every device.
    fn test_notification_row(&self, cx: &mut Context<Self>) -> Row {
        let sent = self.test_notification_sent;
        Row::new(
            "preferences.test-notification",
            t!("prefs-test-notification"),
        )
        .description(if sent {
            t!("prefs-test-notification-sent")
        } else {
            t!("prefs-test-notification-detail")
        })
        .control(
            outline_sm(
                "preferences.test-notification.button",
                t!("prefs-test-notification-send"),
            )
            .disabled(sent)
            .on_click(cx.listener(|this, _, _, cx| {
                let action = "send a test notification"; // i18n-ignore: an action key
                if this.refused_offline(action, cx) {
                    return;
                }
                if let Some(live) = &this.live {
                    live.send(Request::SendTestNotification);
                    this.test_notification_sent = true;
                    cx.notify();
                }
            })),
        )
        .also(t!("prefs-troubleshoot"))
    }

    /// In the browser, why no notifications show when it has not allowed
    /// them, as the web app's Notifications settings say.
    fn browser_permission_row(&self, cx: &mut Context<Self>) -> Option<Row> {
        let row = match matty_notify::permission() {
            Permission::Allowed => return None,
            Permission::Blocked => Row::new(
                "preferences.browser-permission",
                t!("prefs-browser-blocked"),
            )
            .description(t!("prefs-browser-blocked-detail")),
            Permission::NotAsked => {
                Row::new("preferences.browser-permission", t!("prefs-browser-off"))
                    .description(t!("prefs-browser-off-detail"))
                    .control(
                        outline_sm(
                            "preferences.browser-permission.button",
                            t!("prefs-browser-allow"),
                        )
                        .on_click(cx.listener(|_, _, _, cx| {
                            cx.spawn(async move |this, cx| {
                                matty_notify::ask_permission().await;
                                this.update(cx, |_, cx| cx.notify()).ok();
                            })
                            .detach();
                        })),
                    )
            }
        };
        Some(row)
    }

    /// Do not disturb as the status menu set it, with a switch (#158). On
    /// turns it on until the user turns it off; a set time is the status
    /// menu's job, with its durations and custom picker (#190).
    fn dnd_row(&self, cx: &mut Context<Self>) -> Row {
        let account = self.account.read(cx).account();
        let dnd = account.presence == Presence::Dnd;
        let now = clock::now();
        let on = dnd::is_on(dnd, account.dnd_end, &now);
        let detail = dnd::preferences_detail(dnd, account.dnd_end, &now, ClockFormat::current(cx));
        let (view, account) = (cx.entity().downgrade(), self.account.clone());
        Row::new("preferences.dnd", t!("prefs-dnd"))
            .description(detail)
            .control(
                Switch::new("preferences.dnd.switch")
                    .checked(on)
                    .aria_label(t!("prefs-dnd"))
                    .on_change(move |&next, _, cx| {
                        let presence = if next {
                            Presence::Dnd
                        } else {
                            Presence::Online
                        };
                        account.update(cx, |account, cx| account.set_presence(presence, None, cx));
                        view.update(cx, |_, cx| cx.notify()).ok();
                    }),
            )
    }

    /// A keyword list as a stacked row: its tags inline with the field
    /// that adds more (#192).
    fn keyword_row(
        &self,
        list: KeywordList,
        props: &HashMap<String, String>,
        cx: &mut Context<Self>,
    ) -> Row {
        let theme = UiTheme::read(cx).clone();
        let keywords = matty_notify::mention::keywords(&self.username(cx), props, list);
        let (id, label, description, input) = match list {
            KeywordList::Mention => (
                "preferences.keywords",
                t!("prefs-keywords"),
                t!("prefs-keywords-detail"),
                &self.keywords,
            ),
            KeywordList::Highlight => (
                "preferences.highlight-keywords",
                t!("prefs-highlight-keywords"),
                t!("prefs-highlight-keywords-detail"),
                &self.highlight_keywords,
            ),
        };
        let view = cx.entity().downgrade();
        Row::new(id, label.clone())
            .description(description)
            .stacked()
            .control(keyword_editor(
                id,
                label,
                input,
                keywords,
                move |keyword, cx| {
                    view.update(cx, |this, cx| this.remove_keyword(list, keyword, cx))
                        .ok();
                },
                &theme,
            ))
    }

    fn advanced(&self, selects: &PageSelects, cx: &mut Context<Self>) -> Vec<Group> {
        let theme = UiTheme::read(cx).clone();
        let settings = settings::get(cx).clone();
        let logs = Group::new("preferences.logs", t!("prefs-logs"))
            .row(
                Row::new("preferences.log-detail", t!("prefs-log-detail"))
                    .description(t!("prefs-log-detail-hint"))
                    .select(
                        &super::LOG_LEVELS.map(|(level, name, label)| (level, name, label.into())),
                        settings.log_level,
                        |level, _, cx| settings::change(cx, |s| s.log_level = level),
                    ),
            )
            .row(
                Row::new("preferences.open-logs", t!("prefs-logs"))
                    .description(t!("prefs-logs-detail"))
                    .control(
                        outline_sm("preferences.open-logs.button", t!("prefs-open-logs"))
                            .aria_label(t!("prefs-open-logs-label"))
                            .on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(crate::menu::OpenLogs), cx)
                            }),
                    ),
            );
        let nearest = CACHE_SIZES
            .map(|(mb, _)| mb)
            .into_iter()
            .min_by_key(|mb| mb.abs_diff(settings.cache_size_mb))
            .unwrap_or(500);
        let clear = selects.clear_cache.clone();
        let reset_all = selects.reset_all.clone();
        let storage = Group::new("preferences.storage", t!("prefs-storage"))
            .row(
                Row::new("preferences.cache-size", t!("prefs-cache-size"))
                    .description(t!("prefs-cache-size-detail"))
                    .select(
                        &CACHE_SIZES.map(|(mb, value)| (mb, value, cache_label(mb))),
                        nearest,
                        |mb, _, cx| settings::change(cx, |s| s.cache_size_mb = mb),
                    ),
            )
            .row(
                Row::new("preferences.clear-cache", t!("prefs-clear-cache"))
                    .description(t!("prefs-clear-cache-detail"))
                    .control(
                        outline_sm(
                            "preferences.clear-cache.button",
                            t!("prefs-clear-cache-button"),
                        )
                        .on_click(move |_, window, cx| clear.open(window, cx)),
                    ),
            );
        let reset = Group::new("preferences.reset", t!("prefs-reset"))
            .row(
                Row::new("preferences.reset-appearance", t!("prefs-reset-appearance"))
                    .description(t!("prefs-reset-appearance-detail"))
                    .control(
                        outline_sm(
                            "preferences.reset-appearance.button",
                            t!("prefs-reset-button"),
                        )
                        .on_click(cx.listener(|_, _, _, cx| {
                            // At once, with Undo (#2145).
                            let before = settings::get(cx).clone();
                            settings::change(cx, reset_appearance);
                            super::style_library::say_with_undo(
                                t!("prefs-reset-appearance-done"),
                                move |cx| {
                                    let before = before.clone();
                                    settings::change(cx, |settings| {
                                        restore_appearance(settings, &before)
                                    });
                                },
                                cx,
                            );
                        })),
                    ),
            )
            .row(
                Row::new("preferences.reset-all", t!("prefs-reset-all"))
                    .description(t!("prefs-reset-all-detail"))
                    .control(
                        outline_sm("preferences.reset-all.button", t!("prefs-reset-all-button"))
                            .on_click(move |_, window, cx| reset_all.open(window, cx)),
                    ),
            );
        let mut groups = vec![logs, storage];
        // A browser has no files to save to here.
        if !cfg!(target_family = "wasm") {
            groups.push(
                Group::new("preferences.transfer", t!("prefs-transfer")).row(
                    Row::new("preferences.transfer", t!("prefs-transfer-row"))
                        .description(t!("prefs-transfer-detail"))
                        .control(
                            div()
                                .flex()
                                .gap(theme.space(2.))
                                .child(
                                    outline_sm(
                                        "preferences.transfer.save",
                                        t!("prefs-transfer-save"),
                                    )
                                    .on_click(
                                        move |_, _, cx| {
                                            super::style_library::save_settings_file(cx)
                                        },
                                    ),
                                )
                                .child(
                                    outline_sm(
                                        "preferences.transfer.open",
                                        t!("prefs-transfer-open"),
                                    )
                                    .on_click(
                                        move |_, _, cx| {
                                            super::style_library::open_settings_file(cx)
                                        },
                                    ),
                                ),
                        ),
                ),
            );
        }
        groups.push(reset);
        groups
    }

    /// The confirmations Advanced's buttons open, drawn in the Settings
    /// window.
    fn settings_dialogs(
        &mut self,
        selects: &mut PageSelects,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // `host` with its parts, all red.
        let ask = |host: &'static str, title, detail, action| Confirm {
            id: host.into(),
            title,
            detail,
            cancel: t!("prefs-cancel"),
            action,
            destructive: true,
            ..Default::default()
        };
        let clear = ask(
            "preferences.clear-cache.dialog",
            t!("prefs-clear-cache-confirm-title"),
            t!("prefs-clear-cache-confirm-detail"),
            t!("prefs-clear-cache-confirm"),
        )
        .ask(&selects.clear_cache, window, cx, move |this, _, _| {
            this.send(Command::ClearMedia);
        });
        let reset = ask(
            "preferences.reset-all.dialog",
            t!("prefs-reset-all-confirm-title"),
            t!("prefs-reset-all-confirm-detail"),
            t!("prefs-reset-all-confirm"),
        )
        .ask(&selects.reset_all, window, cx, move |this, _, cx| {
            this.reset_all(cx)
        });
        let server = selects
            .server_action
            .get()
            .and_then(|index| self.teams_model.read(cx).servers().get(index).cloned())
            .map(|server| server.name.to_string())
            .unwrap_or_default();
        let chosen = selects.server_action.clone();
        let remove = ask(
            "preferences.remove-server.dialog",
            t!("prefs-remove-title", server = server.clone()),
            t!("prefs-remove-detail"),
            t!("prefs-remove"),
        )
        .ask(&selects.remove_server, window, cx, move |this, _, cx| {
            if let Some(index) = chosen.take() {
                this.in_main_window(cx, move |this, window, cx| {
                    this.remove_server(index, window, cx)
                });
            }
        });
        let chosen = selects.server_action.clone();
        let sign_out = ask(
            "preferences.sign-out.dialog",
            t!("prefs-sign-out-title", server = server.clone()),
            t!("prefs-sign-out-detail"),
            t!("prefs-sign-out"),
        )
        .ask(&selects.sign_out, window, cx, move |this, _, cx| {
            chosen.take();
            this.in_main_window(cx, |this, window, cx| this.sign_out(window, cx));
        });
        let team_name = selects
            .team_action
            .borrow()
            .as_ref()
            .map(|(_, name)| name.to_string())
            .unwrap_or_default();
        let chosen = selects.team_action.clone();
        let leave_team = ask(
            "preferences.leave-team.dialog",
            t!("teams-leave-title", team = team_name),
            t!("teams-leave-detail"),
            t!("teams-leave-confirm"),
        )
        .ask(&selects.leave_team, window, cx, move |this, window, cx| {
            if let Some((team, _)) = chosen.borrow_mut().take() {
                this.leave_team(team, window, cx);
            }
        });
        let style_name = selects.style_target.borrow().clone().unwrap_or_default();
        let target = selects.style_target.clone();
        let delete_style = ask(
            "preferences.delete-style.dialog",
            t!("prefs-style-delete-title", name = style_name.clone()),
            t!("prefs-style-delete-detail"),
            t!("prefs-style-delete-confirm"),
        )
        .ask(&selects.delete_style, window, cx, move |_, _, cx| {
            if let Some(name) = target.borrow_mut().take() {
                super::style_library::delete(&name, cx);
            }
        });
        let target = selects.style_target.clone();
        let rename_style = field_dialog(
            &mut selects.style_name,
            &selects.rename_style,
            style_name,
            Confirm {
                id: "preferences.rename-style".into(),
                host: Some("preferences.rename-style.dialog".into()),
                title: t!("prefs-style-rename-title"),
                cancel: t!("prefs-cancel"),
                action: t!("prefs-style-rename-confirm"),
                ..Default::default()
            },
            t!("prefs-styles-name"),
            move |_, to, cx| {
                if let Some(from) = target.borrow_mut().take() {
                    super::style_library::rename(&from, &to, cx);
                }
            },
            window,
            cx,
        );
        // An empty name goes back to the server's own.
        let chosen = selects.server_action.clone();
        let rename_server = field_dialog(
            &mut selects.server_name,
            &selects.rename_server,
            server.clone(),
            Confirm {
                id: "preferences.rename-server".into(),
                host: Some("preferences.rename-server.dialog".into()),
                title: t!("prefs-server-rename-title", server = server.clone()),
                detail: t!("prefs-server-rename-detail"),
                cancel: t!("prefs-cancel"),
                action: t!("prefs-server-rename-confirm"),
                ..Default::default()
            },
            t!("prefs-server-rename-label"),
            move |this, name, cx| {
                if let Some(index) = chosen.take() {
                    this.rename_server(index, &name, cx);
                }
            },
            window,
            cx,
        );
        let account = (selects.server_action.get())
            .and_then(|index| settings::get(cx).servers.get(index).cloned());
        let server_secret = super::servers::secret_dialog(
            &mut selects.secret_field,
            &selects.server_secret,
            server,
            account,
            "preferences.server-secret",
            window,
            cx,
        );
        div()
            .child(clear)
            .child(reset)
            .child(remove)
            .child(sign_out)
            .child(leave_team)
            .child(delete_style)
            .child(rename_style)
            .child(rename_server)
            .child(server_secret)
            .into_any_element()
    }
}

/// `confirm` with a field filled with `name` each time it opens; Enter or
/// its action runs `save` with what the field holds.
#[allow(clippy::too_many_arguments)]
pub(super) fn field_dialog(
    field: &mut NameField,
    handle: &DialogHandle,
    name: String,
    confirm: Confirm,
    label: SharedString,
    save: impl Fn(&mut MainWindow, String, &mut Context<MainWindow>) + 'static,
    window: &mut Window,
    cx: &mut Context<MainWindow>,
) -> AlertDialog {
    let save = Rc::new(save);
    let masked = field.masked;
    let (input, _) = field.input.get_or_insert_with(|| {
        let input = cx.new(|cx| InputState::new(window, cx).masked(masked));
        let (save, dialog) = (save.clone(), handle.clone());
        let enter = cx.subscribe_in(&input, window, move |this, input, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                save(this, input.read(cx).value().to_string(), cx);
                dialog.close(window, cx);
            }
        });
        (input, enter)
    });
    if !handle.is_open() {
        field.filled = false;
    } else if !field.filled {
        field.filled = true;
        input.set_text(name, window, cx);
        // Once the dialog has drawn and taken focus for itself.
        input.focus_soon(window, cx);
    }
    let input = input.clone();
    Confirm {
        body: Some(Input::new(&input).aria_label(label).into_any_element()),
        ..confirm
    }
    .ask(handle, window, cx, move |this, _, cx| {
        save(this, input.read(cx).value().to_string(), cx)
    })
}

/// How a cache limit reads: "500 MB", "1 GB".
fn cache_label(mb: u32) -> SharedString {
    if mb >= 1000 {
        t!("prefs-cache-gb", size = mb / 1000)
    } else {
        t!("prefs-cache-mb", size = mb)
    }
}

/// Clears the look back to Matty's defaults, keeping saved styles.
pub(super) fn reset_appearance(settings: &mut Settings) {
    restore_appearance(settings, &Settings::default());
}

/// Undo for [`reset_appearance`]: the appearance `before` it.
fn restore_appearance(settings: &mut Settings, before: &Settings) {
    settings.custom_style = before.custom_style;
    settings.selected_style = before.selected_style.clone();
    settings.ui_font = before.ui_font.clone();
    settings.code_font = before.code_font.clone();
    settings.text_scale = before.text_scale;
    settings.theme_source = before.theme_source;
}

/// Every local setting back to its default, keeping the accounts, saved
/// styles and window places, what the user wrote, collected or set up for
/// one channel, search or word, which is data rather than a setting, and
/// their answer about the usage count.
///
/// [`Settings::with_imported`] keeps far more to this computer, such as its
/// folders and sounds, which a reset is there to undo.
pub(super) fn reset_all_local(settings: &mut Settings) {
    let kept = settings.clone();
    *settings = Settings {
        account: kept.account,
        servers: kept.servers,
        recent_servers: kept.recent_servers,
        saved_styles: kept.saved_styles,
        window: kept.window,
        popouts: kept.popouts,
        mattermost_theme: kept.mattermost_theme,
        held_for_online: kept.held_for_online,
        drafts_aside: kept.drafts_aside,
        memos: kept.memos,
        nudges: kept.nudges,
        mention_lists: kept.mention_lists,
        status_presets: kept.status_presets,
        dictionary: kept.dictionary,
        hidden_posts: kept.hidden_posts,
        urgent_words: kept.urgent_words,
        pinned_searches: kept.pinned_searches,
        search_names: kept.search_names,
        category_rules: kept.category_rules,
        category_ruled: kept.category_ruled,
        category_mutes: kept.category_mutes,
        link_rules: kept.link_rules,
        channel_keywords: kept.channel_keywords,
        muted_word_ends: kept.muted_word_ends,
        reply_pins: kept.reply_pins,
        meeting_link: kept.meeting_link,
        issue_link: kept.issue_link,
        splits: kept.splits,
        usage_count: kept.usage_count,
        usage: kept.usage,
        unknown: kept.unknown,
        ..Settings::default()
    };
}

/// The emoji pickers' skin tones as round swatches: the default yellow,
/// then Mattermost's five, lightest first (#209).
fn skin_tones(chosen: Option<usize>, theme: &UiTheme) -> gpui_kit::Stateful<Div> {
    const HANDS: [&str; 6] = ["👋", "👋🏻", "👋🏼", "👋🏽", "👋🏾", "👋🏿"];
    let mut row = style::row(theme, 1.5)
        .id("preferences.skin-tone.swatches")
        .role(Role::RadioGroup)
        .aria_label(t!("prefs-skin-tone"));
    for (index, hand) in HANDS.iter().enumerate() {
        let tone = index.checked_sub(1);
        let selected = tone == chosen;
        row = row.child(
            ghost_icon(
                id!("preferences.skin-tone.{index}"),
                t!("prefs-skin-tone-option", tone = index),
            )
            .rounded_full()
            .border_2()
            .border_color(if selected {
                theme.colors.primary
            } else {
                theme.colors.border.opacity(0.)
            })
            .child(*hand)
            .on_click(move |_, _, cx| crate::emoji::save_skin_tone(tone, cx)),
        );
    }
    row
}

/// The Keyboard page: every binding, in four groups, and a selected
/// message's keys in one of their own; read only but for the switch that
/// turns the go-to keys on (#2136), which lists them while they are.
fn keyboard(settings: &Settings, cx: &App) -> Vec<Group> {
    let platform = Platform::current();
    let mut navigation = Group::new("preferences.keys.navigation", t!("prefs-keys-navigation"));
    let mut go_to = Group::new("preferences.keys.go-to", t!("prefs-keys-go-to")).row(local_row(
        "preferences.go-to-keys",
        t!("prefs-go-to-keys"),
        t!("prefs-go-to-keys-detail"),
        flag!(settings.go_to_keys),
    ));
    let mut messages = Group::new("preferences.keys.messages", t!("prefs-keys-messages"));
    let mut teams = Group::new("preferences.keys.teams", t!("prefs-keys-teams"));
    let mut windows = Group::new("preferences.keys.window", t!("prefs-keys-window"));
    for binding in actions::bindings() {
        // A browser tab never sees these, so the web build leaves them out.
        if actions::browser_keeps(binding.keys(platform)) {
            continue;
        }
        // Nor does a tab open windows.
        if actions::opens_a_window(binding.label) && !crate::popout::available() {
            continue;
        }
        let keys = binding.keys(platform);
        // A sequence of keys (`g t`) gets a cap for each.
        let caps = kbd_group(keys.split(' ').map(Kbd::shortcut), cx);
        let row = Row::new(binding.label, binding.name()).shortcut(keys, caps);
        match binding.group() {
            actions::KeyGroup::GoTo if !settings.go_to_keys => {}
            actions::KeyGroup::GoTo => go_to = go_to.row(row),
            actions::KeyGroup::Navigation => navigation = navigation.row(row),
            actions::KeyGroup::Messages => messages = messages.row(row),
            actions::KeyGroup::TeamsAndServers => teams = teams.row(row),
            actions::KeyGroup::Window => windows = windows.row(row),
        }
    }
    let first_team = actions::format_keys("cmd-alt-1", "ctrl-alt-1");
    let first_server = actions::format_keys("cmd-1", "ctrl-1");
    teams = teams.row(
        Row::new("keys.teams-1-9", t!("prefs-keys-teams-by-number"))
            .shortcut(first_team.clone(), Kbd::new(format!("{first_team}–9"))),
    );
    if !actions::browser_keeps("ctrl-1") {
        teams = teams.row(
            Row::new("keys.servers-1-9", t!("shortcuts-servers"))
                .shortcut(first_server.clone(), Kbd::new(format!("{first_server}–9"))),
        );
    }
    let mut selected = Group::new("preferences.keys.selected", t!("prefs-keys-selected"));
    for (key, label) in actions::MESSAGE_KEYS {
        if actions::opens_a_window(label) && !crate::popout::available() {
            continue;
        }
        selected = selected
            .row(Row::new(label, actions::message_key_name(label)).shortcut(key, Kbd::new(key)));
    }
    vec![navigation, go_to, messages, selected, teams, windows]
}

/// A joined toggle group of `options` (value, text) with `value` chosen,
/// sized to its content; `change` gets the value picked.
pub(crate) fn choices<T: Clone + PartialEq + 'static>(
    id: impl Into<SharedString>,
    label: SharedString,
    choices: &[Choice<T>],
    current: &T,
    on_pick: impl Fn(T, &mut App) + 'static,
) -> ToggleGroup {
    let id = id.into();
    let (options, shown, value_of) = by_name(choices, current);
    note_options(&id, &options);
    let mut group = ToggleGroup::new(id.clone())
        .aria_label(label)
        .segmented(true)
        .value([SharedString::from(shown)]);
    for (name, text) in options {
        group = group.item(
            ToggleGroupItem::new(id!("{id}.{name}"), name)
                .aria_label(text.clone())
                .child(text),
        );
    }
    group.on_change(move |next, _, cx| {
        if let Some(value) = next.first().and_then(|name| value_of(name)) {
            on_pick(value, cx);
        }
    })
}

/// A list of sites, as the ones whose links show no preview (#1522) or
/// whose pictures always load (#1774), each a tag whose remove button
/// calls `remove`.
fn site_tags(
    id: &'static str,
    sites: &[String],
    remove: fn(&mut Settings, &str),
    theme: &UiTheme,
) -> Div {
    let theme_muted = theme.colors.muted_foreground;
    style::row(theme, 1.5)
        .w_full()
        .flex_wrap()
        .when(sites.is_empty(), |list| {
            list.child(
                div()
                    .text_color(theme_muted)
                    .child(t!("prefs-preview-muted-none")),
            )
        })
        .children(sites.iter().map(|site| {
            let tag_id: SharedString = format!("{id}.{site}").into();
            let site = site.clone();
            removable(tag_id, site.clone(), None, move |_, _, cx| {
                settings::change(cx, |s| remove(s, &site))
            })
        }))
}

/// "release until Fri 11 Dec, 14:00": when the words muted for a while
/// come off the list (#1819), or `None` when none will.
fn muted_word_ends_label(ends: &[(String, i64)], cx: &App) -> Option<SharedString> {
    let now = clock::now();
    let clock = ClockFormat::current(cx);
    let words: Vec<String> = ends
        .iter()
        .filter_map(|(word, end)| {
            let end = Timestamp::from_millisecond(*end)
                .ok()?
                .to_zoned(now.time_zone().clone());
            let time = clock.format(end.hour() as u16 * 60 + end.minute() as u16);
            let day = format!("{} {}", end.strftime("%a"), clock::short_date(end.date()));
            Some(
                t!(
                    "prefs-muted-words-until",
                    word = word.clone(),
                    day = day,
                    time = time
                )
                .to_string(),
            )
        })
        .collect();
    (!words.is_empty()).then(|| words.join("; ").into())
}

/// What the user chose for one channel or person, with Reset after `open`.
fn choice_row(
    id: SharedString,
    name: SharedString,
    also: SharedString,
    choices: Vec<profile::PersonChoice>,
    open: Option<Button>,
    cx: &mut Context<MainWindow>,
) -> Row {
    let summary: Vec<String> = choices.iter().map(|c| c.label.to_string()).collect();
    let reset = ghost_sm(id!("{id}.reset"), t!("prefs-own-choices-reset")).on_click(cx.listener(
        move |_, _, _, cx| {
            for choice in &choices {
                (choice.undo)(cx);
            }
            cx.notify();
        },
    ));
    Row::new(id, name)
        .also(also)
        .description(summary.join(" · "))
        .control(h_flex().gap(gpui_kit::px(6.)).children(open).child(reset))
}

/// Copy, for the `text` of a list that is not empty, which then says that
/// it is copied, and Paste.
fn copy_and_paste(
    id: &'static str,
    text: String,
    (copy, copied): (SharedString, SharedString),
    paste: SharedString,
    on_paste: fn(&mut MainWindow, &mut Context<MainWindow>),
    cx: &mut Context<MainWindow>,
) -> Div {
    let copy = (!text.is_empty()).then(|| {
        outline_sm(id!("{id}.copy"), copy).on_click(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
            super::style_library::say(copied.clone(), false, cx);
        })
    });
    let paste = outline_sm(id!("{id}.paste"), paste)
        .on_click(cx.listener(move |this, _, _, cx| on_paste(this, cx)));
    let gap = UiTheme::read(cx).space(2.);
    div().flex().gap(gap).children(copy).child(paste)
}

/// A tag with a button that takes it out.
fn removable(
    id: SharedString,
    label: impl Into<SharedString>,
    dot: Option<gpui_kit::Rgba>,
    on_remove: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    let selector = id.to_string();
    let mut tag = Tag::new(id, label).on_remove(on_remove);
    if let Some(dot) = dot {
        tag = tag.dot(dot);
    }
    div().debug_selector(move || selector.clone()).child(tag)
}

/// What a row collected, as tags under its description; `none` says so
/// when there are none.
fn collected(row: Row, tags: Vec<Div>, none: SharedString, detail: SharedString, cx: &App) -> Row {
    if tags.is_empty() {
        return row.description(none);
    }
    let tags = style::row(UiTheme::read(cx), 1.5)
        .w_full()
        .flex_wrap()
        .children(tags);
    row.description(detail).stacked().control(tags)
}

/// A keyword list as removable tags, then the field that adds more, in
/// one wrapping line (#192). Each tag's remove button calls `on_remove`.
fn keyword_editor(
    id: &'static str,
    label: SharedString,
    input: &Entity<InputState>,
    keywords: Vec<String>,
    on_remove: impl Fn(&str, &mut App) + 'static,
    theme: &UiTheme,
) -> Div {
    let on_remove = Rc::new(on_remove);
    let tags = keywords.into_iter().map(|keyword| {
        let on_remove = on_remove.clone();
        // Keywords are unique ignoring case, so the keyword names its tag.
        let tag_id: SharedString = format!("{id}.{}", keyword.to_lowercase()).into();
        removable(tag_id, keyword.clone(), None, move |_, _, cx| {
            on_remove(&keyword, cx)
        })
    });
    style::row(theme, 1.5)
        .w_full()
        .flex_wrap()
        .children(tags)
        .child(
            div()
                .flex_1()
                .min_w(scaled(theme, 160.))
                .child(Input::new(input).aria_label(label)),
        )
}

impl MainWindow {
    fn appearance(
        &mut self,
        selects: &mut PageSelects,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Group> {
        let theme = UiTheme::read(cx).clone();
        let settings = settings::get(cx).clone();
        let theme_value: SharedString = match settings.theme {
            ThemeChoice::System => "system",
            ThemeChoice::Light => "light",
            ThemeChoice::Dark => "dark",
        }
        .into();
        let use_imported = settings.theme_source == ThemeSource::Mattermost;
        let pasted = share::pasted_theme(&settings);
        // A server style of its own shows instead of the pasted theme, and
        // takes light or dark from here.
        let pasted_shown = share::pasted_theme_shown(&settings);
        let chosen = theme_value.clone();
        let theme_item =
            |id: &'static str, value: &'static str, glyph: LucideIcon, text: SharedString| {
                // An icon is drawn only in a color of its own, so it takes the
                // one the segmented control gives its label.
                let color = if value == chosen.as_ref() {
                    theme.colors.foreground
                } else {
                    theme.colors.muted_foreground
                };
                ToggleGroupItem::new(id, value)
                    .aria_label(text.clone())
                    .child(
                        style::row(&theme, 1.5)
                            .child(style::glyph(glyph, metrics::ICON_SMALL, color, &theme))
                            .child(text),
                    )
            };
        let mode = ToggleGroup::new("preferences.theme")
            .aria_label(t!("prefs-theme"))
            .segmented(true)
            .disabled(use_imported || pasted_shown)
            .value([theme_value])
            .item(theme_item(
                "preferences.theme.system",
                "system",
                LucideIcon::Monitor,
                t!("prefs-theme-system"),
            ))
            .item(theme_item(
                "preferences.theme.light",
                "light",
                LucideIcon::Sun,
                t!("prefs-theme-light"),
            ))
            .item(theme_item(
                "preferences.theme.dark",
                "dark",
                LucideIcon::Moon,
                t!("prefs-theme-dark"),
            ))
            .on_change(move |next, _, cx| {
                // Choosing the chosen one again empties the value.
                let choice = match next.first().map(|v| v.as_ref()) {
                    Some("light") => ThemeChoice::Light,
                    Some("dark") => ThemeChoice::Dark,
                    Some(_) => ThemeChoice::System,
                    None => return,
                };
                settings::change(cx, |s| s.theme = choice);
            });
        let light_dark = Group::new("preferences.theme", t!("prefs-mode")).row(
            Row::new("preferences.theme", t!("prefs-light-dark"))
                .description(if use_imported {
                    t!("prefs-theme-from-mattermost")
                } else if pasted_shown {
                    t!("prefs-theme-from-pasted")
                } else {
                    t!("prefs-theme-detail")
                })
                .control(mode),
        );
        let imported = crate::mattermost_theme::shown(&settings, cx);
        let failing = imported
            .as_ref()
            .filter(|_| use_imported)
            .or(pasted.as_ref())
            .map(|imported| imported.warnings())
            .unwrap_or_default();
        // The gallery: 4 cards a row at the default width, 3 at the least.
        let columns = if f32::from(window.viewport_size().width) >= 840. {
            4
        } else {
            3
        };
        let mut cards = super::style_library::cards(&settings, cx);
        for card in &mut cards {
            if let super::style_library::Choice::Saved(name) = &card.choice {
                card.menu = Some(self.style_menu(selects, name, cx));
            }
        }
        let share = selects
            .share_menu
            .get_or_insert_with(|| menu_of(None, super::style_library::share_items(), cx))
            .clone();
        let (_, shown_name) = super::style_library::shown(&settings, cx);
        let button = |id: &'static str, label: SharedString| outline_sm(id, label);
        let share_theme = theme.clone();
        let actions = style::row(&theme, 2.)
            .w_full()
            .flex_wrap()
            .child(
                button(
                    "preferences.style.new",
                    t!("prefs-style-new", name = shown_name.clone()),
                )
                .on_click(move |_, _, cx| super::style_library::new_style(cx)),
            )
            .child(
                button("preferences.style.paste", t!("prefs-styles-paste"))
                    .on_click(move |_, _, cx| super::style_library::paste_style(cx)),
            )
            .when(!cfg!(target_family = "wasm"), |row| {
                row.child(
                    button("preferences.style.open", t!("prefs-styles-open"))
                        .on_click(move |_, _, cx| super::style_library::open_file(cx)),
                )
            })
            .child(div().flex_1())
            .child(
                Menu::new(&share, t!("prefs-style-share"))
                    .trigger(style::row(&theme, 1.).child(t!("prefs-style-share")).child(
                        style::muted_icon(LucideIcon::ChevronDown, metrics::ICON_SMALL, &theme),
                    ))
                    .trigger_style_with(move |button| {
                        style_button(
                            button,
                            false,
                            ButtonVariant::Outline,
                            ButtonSize::Sm,
                            &share_theme,
                        )
                    }),
            );
        let gallery = col(&theme, 4.)
            .w_full()
            .child(super::style_library::gallery(cards, columns, cx))
            .child(actions)
            .when(!failing.is_empty(), |gallery| {
                gallery.child(contrast_warning(&failing, &theme))
            });
        let mut style = Group::new("preferences.style", t!("prefs-style")).after(gallery);
        if use_imported {
            let name = imported
                .as_ref()
                .map(|theme| theme.name())
                .unwrap_or_else(|| shown_name.clone());
            style = style.note(t!("prefs-style-from-mattermost", name = name));
        } else {
            style = style.note(t!("prefs-this-computer"));
        }
        // The server shown has a style of its own (#1694): what is chosen
        // here shows on the other servers.
        if let Some(preset) = settings.server_style() {
            style = style.note(t!(
                "prefs-style-server-own",
                name = super::style_library::preset_name(preset).to_string()
            ));
        }
        let editor = super::style_editor::editor(cx);
        // The accent as a hex color (#855): it shows the accent, and takes
        // a typed or pasted one, such as a brand color.
        let accent_hex = super::style_editor::accent_hex(&settings, cx);
        let (hex_input, _) = selects.accent_hex.get_or_insert_with(|| {
            let input = cx.new(|cx| InputState::new(window, cx));
            let subscription = cx.subscribe_in(
                &input,
                window,
                move |_, input: &Entity<InputState>, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        let typed = input.read(cx).value().to_string();
                        super::style_editor::set_accent_hex(&typed, cx);
                    }
                },
            );
            (input, subscription)
        });
        let hex_input = hex_input.clone();
        if selects.accent_hex_shown.as_deref() != Some(accent_hex.as_str()) {
            // A color typed here stays as typed; one picked elsewhere shows.
            if !Focusable::focus_handle(hex_input.read(cx), cx).is_focused(window) {
                hex_input.set_text(accent_hex.clone(), window, cx);
            }
            selects.accent_hex_shown = Some(accent_hex);
        }
        let accent = col(&theme, 4.).w_full().child(editor.accent).child(
            h_flex()
                .gap(theme.space(3.))
                .child(
                    div()
                        .w(scaled(&theme, 120.))
                        .child(Input::new(&hex_input).aria_label(t!("prefs-accent-hex"))),
                )
                .child(div().muted(&theme).child(t!("prefs-accent-hex-detail"))),
        );
        let (ui_font, code_font, fonts_under) = self.font_controls(window, cx);
        let sizes: Vec<Choice<f32>> = TEXT_SIZES
            .iter()
            .map(|(name, scale)| (*scale, *name, format!("{}%", (scale * 100.).round()).into()))
            .collect();
        let off = |scale: f32| (scale - settings.text_scale).abs();
        let text_size = sizes
            .iter()
            .map(|(scale, ..)| *scale)
            .min_by(|a, b| off(*a).total_cmp(&off(*b)))
            .unwrap_or(1.);
        let forks = super::style_library::forks(&settings);
        let readable = editor.readability.failing.is_empty();
        // A theme edited or made here can differ from the one Matty starts
        // with; a built-in one is as it comes.
        let own = (settings.theme_source == ThemeSource::Custom)
            .then_some(settings.custom_style)
            .flatten();
        let plain = Preset::default().style();
        let differs =
            |same: fn(&StyleSpec, &StyleSpec) -> bool| own.is_some_and(|own| !same(&own, &plain));
        let verdict = if readable {
            Tag::new("preferences.readability.tag", t!("prefs-readability-good"))
                .variant(TagVariant::Outline)
                .icon(LucideIcon::CircleCheck)
                .text_color(theme.colors.success)
        } else {
            Tag::new("preferences.readability.tag", t!("prefs-contrast-tag"))
                .variant(TagVariant::Destructive)
                .icon(LucideIcon::TriangleExclamationPoint)
        };
        let customise = Group::new(
            "preferences.customise",
            t!("prefs-customise", name = shown_name.clone()),
        )
        .note(if forks {
            t!("prefs-customise-forks", name = shown_name.clone())
        } else {
            t!("prefs-this-computer")
        })
        .row(
            Row::new("preferences.preview", t!("prefs-preview"))
                .description(t!("prefs-preview-detail"))
                .stacked()
                .control(editor.preview),
        )
        .row(
            Row::new("preferences.accent", t!("prefs-accent"))
                .description(t!("prefs-accent-detail"))
                .stacked()
                .control(accent),
        )
        .row(
            Row::new("preferences.greys", t!("prefs-greys"))
                .description(t!("prefs-greys-detail"))
                .control(editor.background)
                .rare(differs(|a, b| a.greys() == b.greys())),
        )
        .row(
            Row::new("preferences.sidebar-fill", t!("prefs-sidebar-fill"))
                .description(t!("prefs-sidebar-fill-detail"))
                .control(editor.sidebar)
                .rare(differs(|a, b| a.colors.sidebar == b.colors.sidebar)),
        )
        .row(
            Row::new("preferences.contrast", t!("prefs-contrast"))
                .description(t!("prefs-contrast-detail"))
                .control(editor.contrast)
                .rare(differs(|a, b| a.colors.contrast == b.colors.contrast)),
        )
        .row(
            Row::new("preferences.corners", t!("prefs-corners"))
                .control(editor.corners)
                .rare(differs(|a, b| a.radius == b.radius)),
        )
        .row({
            let row = Row::new("preferences.readability", t!("prefs-readability"))
                .description(editor.readability.summary())
                .control(verdict);
            // A theme that is hard to read says so in the open.
            if readable { row.rare(false) } else { row }
        });
        let text = Group::new("preferences.text", t!("prefs-text-motion"))
            .note(t!("prefs-this-computer"))
            .row(
                Row::new("preferences.font-interface", t!("prefs-font-interface")).control(ui_font),
            )
            .row(Row::new("preferences.font-code", t!("prefs-font-code")).control(code_font))
            .row(
                Row::new("preferences.text-size", t!("prefs-text-size")).segmented(
                    &sizes,
                    text_size,
                    |scale, cx| settings::change(cx, |s| s.text_scale = scale),
                ),
            )
            .row(
                local_row(
                    "preferences.reduce-motion",
                    t!("prefs-reduce-motion"),
                    t!("prefs-reduce-motion-detail"),
                    flag!(settings.reduce_motion),
                )
                .also(t!("prefs-motion")),
            )
            .after(fonts_under);
        let sidebar = self.sidebar_group(cx);
        vec![light_dark, style, customise, text, sidebar]
    }

    /// What the sidebar shows, and the names, tags and rules the user gave
    /// its rows.
    fn sidebar_group(&self, cx: &mut Context<Self>) -> Group {
        let settings = settings::get(cx).clone();
        let mut sidebar = Group::new("preferences.sidebar", t!("prefs-sidebar"))
            .note(t!("prefs-this-computer"))
            .row(synced_row(
                "preferences.unread-section",
                t!("prefs-unread-section"),
                t!("prefs-unread-section-detail"),
                &UNREAD_SECTION,
                cx,
            ))
            .row(
                Row::new("preferences.visible-dms", t!("prefs-visible-dms"))
                    .description(t!("prefs-visible-dms-detail"))
                    .select(
                        &[
                            (10, "10", "10".into()),
                            (15, "15", "15".into()),
                            (20, "20", "20".into()),
                            (40, "40", "40".into()),
                            (10_000, "all", t!("prefs-visible-dms-all")),
                        ],
                        match settings.visible_dms {
                            limit @ (10 | 15 | 40) => limit,
                            10_000.. => 10_000,
                            _ => 20,
                        },
                        |limit, this, cx| {
                            this.set_synced(
                                |s| s.visible_dms = limit,
                                |s| visible_dms_preference(s.visible_dms),
                                cx,
                            )
                        },
                    )
                    .account(),
            )
            .row(local_row(
                "preferences.sidebar-unread-counts",
                t!("prefs-sidebar-unread-counts"),
                t!("prefs-sidebar-unread-counts-detail"),
                flag!(settings.sidebar_unread_counts),
            ))
            .row(local_row(
                "preferences.sidebar-times",
                t!("prefs-sidebar-times"),
                t!("prefs-sidebar-times-detail"),
                flag!(settings.sidebar_times),
            ))
            .fold(local_row(
                "preferences.collapse-unreads",
                t!("prefs-collapse-unreads"),
                t!("prefs-collapse-unreads-detail"),
                flag!(settings.collapse_unreads),
            ))
            .row(
                self.category_rules_row(cx)
                    .rare(!settings.category_rules.is_empty()),
            );
        if user_notes::editable(cx) {
            sidebar = sidebar
                .row(
                    self.aliases_row(cx)
                        .account()
                        .rare(!user_notes::aliases(cx).is_empty()),
                )
                .row(
                    self.color_tags_row(cx)
                        .account()
                        .rare(!user_notes::tags(cx).is_empty()),
                );
        }
        sidebar
    }

    /// A saved style's ⋯ menu: Rename… and Delete….
    fn style_menu(
        &mut self,
        selects: &mut PageSelects,
        name: &str,
        cx: &mut Context<Self>,
    ) -> Entity<MenuState> {
        if let Some(menu) = selects.style_menus.get(name) {
            return menu.clone();
        }
        let item = |id: &'static str, label: SharedString, dialog: DialogHandle| {
            let target = selects.style_target.clone();
            let name = name.to_owned();
            MenuItem::new(id, label).on_click(move |_, window, cx| {
                *target.borrow_mut() = Some(name.clone());
                dialog.open(window, cx);
            })
        };
        let items = [
            item(
                "preferences.style.rename",
                t!("prefs-style-rename"),
                selects.rename_style.clone(),
            ),
            item(
                "preferences.style.delete",
                t!("prefs-style-delete"),
                selects.delete_style.clone(),
            ),
        ];
        let menu = menu_of(None, items.into(), cx);
        selects.style_menus.insert(name.to_owned(), menu.clone());
        menu
    }

    /// Servers (spec §1.3): the saved servers, in the order the team menu
    /// and Cmd/Ctrl+1–9 use, with Switch to and a ⋯ menu to move, sign out
    /// or remove one; then the current server's teams.
    fn servers_page(&self, selects: &mut PageSelects, cx: &mut Context<Self>) -> Vec<Group> {
        let settings = settings::get(cx).clone();
        let main = cx.entity().downgrade();
        let model = self.teams_model.read(cx);
        let unread: Vec<_> = model.servers().to_vec();
        let teams: Vec<_> = model.teams().to_vec();
        let current_team = model.current().cloned();
        // The preview's servers are the model's; it saves none.
        let (servers, current): (Vec<(SharedString, SharedString, SharedString)>, _) =
            if crate::preview::enabled() {
                let entries = unread
                    .iter()
                    .map(|server| {
                        let detail = t!(
                            "prefs-server-detail",
                            host = server.host.to_string(),
                            username = "arya",
                        );
                        (server.key.clone(), server.name.clone(), detail)
                    })
                    .collect();
                (entries, model.current_server())
            } else {
                let entries = settings
                    .servers
                    .iter()
                    .map(|server| {
                        let mut detail = t!(
                            "prefs-server-detail",
                            host = crate::live::url_host(&server.server).to_owned(),
                            username = server.username.clone(),
                        );
                        if settings
                            .server_paused(&server.data_key(), Timestamp::now().as_millisecond())
                        {
                            detail = t!("prefs-server-detail-paused", detail = detail.to_string());
                        }
                        (
                            SharedString::from(server.data_key()),
                            SharedString::from(server.label().to_owned()),
                            detail,
                        )
                    })
                    .collect();
                (entries, settings.current_server())
            };
        let count = servers.len();
        let rows: Vec<Row> = servers
            .iter()
            .enumerate()
            .map(|(index, (key, name, detail))| {
                let id = SharedString::from(format!("preferences.server.{key}"));
                let shown = Some(index) == current;
                let menu = self.server_menu(selects, index, count, shown, key, cx);
                let badge = unread
                    .get(index)
                    .filter(|_| !shown)
                    .and_then(|s| teams::unread_badge(s.mentions, s.unread, cx));
                let controls = style::row(UiTheme::read(cx), 2.)
                    .children(badge)
                    .when(!shown, |row| {
                        row.child(
                            outline_sm(id!("{id}.switch"), t!("prefs-server-switch")).on_click(
                                cx.listener(move |this, _, window, cx| {
                                    this.switch_server(index, window, cx)
                                }),
                            ),
                        )
                    })
                    .child(style::options_menu(
                        &menu,
                        t!("prefs-server-options", server = name.to_string()),
                        metrics::ICON,
                        UiTheme::read(cx),
                    ));
                Row::new(id, name.clone())
                    .media(teams::server_icon(name, cx))
                    .description(detail.clone())
                    .control(controls)
            })
            .collect();
        let mut groups = vec![
            Group::new("preferences.servers", t!("prefs-servers"))
                .note(t!("prefs-this-computer"))
                .rows(rows)
                .reorder(move |from, to, _, cx| {
                    main.update(cx, |this, cx| this.move_server(from, to, cx))
                        .ok();
                })
                .after(div().child(
                    outline_sm("preferences.add-server", t!("prefs-add-server")).on_click(
                        cx.listener(|this, _, window, cx| this.add_server(None, window, cx)),
                    ),
                )),
        ];
        let server_name = current
            .and_then(|index| servers.get(index))
            .map(|(_, name, _)| name.to_string())
            .unwrap_or_else(|| "Matty".to_owned()); // i18n-ignore
        let team_rows: Vec<Row> = teams
            .iter()
            .map(|team| {
                let id = SharedString::from(format!("preferences.team.{}", team.id));
                let shown = current_team.as_ref() == Some(&team.id);
                let team_id = team.id.clone();
                let badge = (!shown)
                    .then(|| teams::unread_badge(team.mentions, team.unread, cx))
                    .flatten();
                let menu = self.team_menu(selects, team, cx);
                let mut row =
                    Row::new(id.clone(), team.name.clone()).media(teams::team_icon(team, cx));
                if shown {
                    row = row.description(t!("prefs-team-current"));
                }
                row.control(
                    style::row(UiTheme::read(cx), 2.)
                        .children(badge)
                        .when(!shown, |controls| {
                            controls.child(
                                outline_sm(id!("{id}.switch"), t!("prefs-team-switch")).on_click(
                                    cx.listener(move |this, _, window, cx| {
                                        this.switch_team(team_id.clone(), window, cx)
                                    }),
                                ),
                            )
                        })
                        // A primary team's menu would hold nothing.
                        .when(team.leavable(), |controls| {
                            controls.child(style::options_menu(
                                &menu,
                                t!("teams-options", team = team.name.to_string()),
                                metrics::ICON,
                                UiTheme::read(cx),
                            ))
                        }),
                )
            })
            .collect();
        let may_join = teams::may_join(&teams);
        groups.push(
            Group::new("preferences.teams", t!("prefs-teams", server = server_name))
                .rows(team_rows)
                .after(div().when(may_join, |after| {
                    after.child(
                        outline_sm("preferences.join-team", t!("prefs-join-team")).on_click(
                            cx.listener(|this, _, window, cx| this.join_team(window, cx)),
                        ),
                    )
                })),
        );
        groups
    }

    /// A team's ⋯ menu: Leave team…, which asks first (#745).
    fn team_menu(
        &self,
        selects: &mut PageSelects,
        team: &crate::teams::Team,
        cx: &mut Context<Self>,
    ) -> Entity<MenuState> {
        let action = selects.team_action.clone();
        let dialog = selects.leave_team.clone();
        let chosen = (team.id.clone(), team.name.clone());
        let items = vec![
            MenuItem::new("preferences.team.leave", t!("teams-leave"))
                .destructive()
                .icon(LucideIcon::LogOut)
                .on_click(move |_, window, cx| {
                    action.replace(Some(chosen.clone()));
                    dialog.open(window, cx);
                }),
        ];
        let menu = menu_of(selects.team_menus.get(&team.id), items, cx);
        selects.team_menus.insert(team.id.clone(), menu.clone());
        menu
    }

    /// A saved server's ⋯ menu: Move up and down, then Sign out… for the
    /// shown server or Remove… for another. Built once per place.
    fn server_menu(
        &self,
        selects: &mut PageSelects,
        index: usize,
        count: usize,
        shown: bool,
        key: &SharedString,
        cx: &mut Context<Self>,
    ) -> Entity<MenuState> {
        let paused = settings::get(cx).server_paused(key, Timestamp::now().as_millisecond());
        let style = settings::get(cx).server_styles.get(key.as_ref()).cloned();
        let built = (index, count, shown, paused, style.clone());
        if let Some((menu, at)) = selects.server_menus.get(key)
            && *at == built
        {
            return menu.clone();
        }
        let main = cx.entity().downgrade();
        let moved = move |to: usize| {
            let main = main.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                main.update(cx, |this, cx| this.move_server(index, to, cx))
                    .ok();
            }
        };
        let action = selects.server_action.clone();
        let dialog = if shown {
            selects.sign_out.clone()
        } else {
            selects.remove_server.clone()
        };
        let mut items = Vec::new();
        if index > 0 {
            items.push(
                MenuItem::new("preferences.server.up", t!("prefs-server-move-up"))
                    .icon(LucideIcon::ArrowUp)
                    .on_click(moved(index - 1)),
            );
        }
        if index + 1 < count {
            items.push(
                MenuItem::new("preferences.server.down", t!("prefs-server-move-down"))
                    .icon(LucideIcon::ArrowDown)
                    .on_click(moved(index + 1)),
            );
        }
        let rename = selects.rename_server.clone();
        let renaming = selects.server_action.clone();
        items.push(
            MenuItem::new("preferences.server.rename", t!("prefs-server-rename"))
                .icon(LucideIcon::Pencil)
                .on_click(move |_, window, cx| {
                    renaming.set(Some(index));
                    rename.open(window, cx);
                }),
        );
        #[cfg(not(target_family = "wasm"))]
        {
            let secret = selects.server_secret.clone();
            let asking = selects.server_action.clone();
            items.push(
                MenuItem::new("preferences.server.secret", t!("prefs-server-secret"))
                    .icon(LucideIcon::KeyRound)
                    .on_click(move |_, window, cx| {
                        asking.set(Some(index));
                        secret.open(window, cx);
                    }),
            );
        }
        // Pausing one server's notifications (#1661).
        let pause = |until: Option<i64>| {
            let (main, key) = (cx.entity().downgrade(), key.to_string());
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                main.update(cx, |this, cx| this.pause_server(&key, until, cx))
                    .ok();
            }
        };
        items.push(MenuItem::separator());
        if paused {
            items.push(
                MenuItem::new("preferences.server.resume", t!("prefs-server-resume"))
                    .icon(LucideIcon::Bell)
                    .on_click(pause(None)),
            );
        } else {
            let morning = After::TomorrowMorning.due_ms(&clock::now());
            items.push(
                MenuItem::new(
                    "preferences.server.pause-morning",
                    t!("prefs-server-pause-morning"),
                )
                .icon(LucideIcon::BellOff)
                .on_click(pause(Some(morning))),
            );
            items.push(
                MenuItem::new("preferences.server.pause", t!("prefs-server-pause"))
                    .icon(LucideIcon::BellOff)
                    .on_click(pause(Some(i64::MAX))),
            );
        }
        // A look of its own (#1694), so it is clear which server is shown.
        let set_style = |preset: Option<Preset>| {
            let key = key.to_string();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                settings::change(cx, |s| match preset {
                    Some(preset) => {
                        s.server_styles.insert(key.clone(), preset.id().to_owned());
                    }
                    None => {
                        s.server_styles.remove(&key);
                    }
                });
            }
        };
        let mut looks = vec![
            MenuItem::new(
                "preferences.server.style.same",
                t!("prefs-server-style-same"),
            )
            .checked(style.is_none())
            .on_click(set_style(None)),
            MenuItem::separator(),
        ];
        looks.extend(Preset::ALL.into_iter().map(|preset| {
            MenuItem::new(
                id!("preferences.server.style.{}", preset.id()),
                super::style_library::preset_name(preset),
            )
            .checked(style.as_deref() == Some(preset.id()))
            .on_click(set_style(Some(preset)))
        }));
        items.push(MenuItem::separator());
        items.push(
            MenuItem::submenu("preferences.server.style", t!("prefs-server-style"), looks)
                .icon(LucideIcon::Palette),
        );
        items.push(MenuItem::separator());
        let (id, label) = if shown {
            ("preferences.server.sign-out", t!("prefs-server-sign-out"))
        } else {
            ("preferences.server.remove", t!("prefs-server-remove"))
        };
        items.push(MenuItem::new(id, label).on_click(move |_, window, cx| {
            action.set(Some(index));
            dialog.open(window, cx);
        }));
        let menu = menu_of(
            selects.server_menus.get(key).map(|(menu, _)| menu),
            items,
            cx,
        );
        selects
            .server_menus
            .insert(key.clone(), (menu.clone(), built));
        menu
    }
}

/// `menu` with `items` now, or a new menu of them.
fn menu_of(
    menu: Option<&Entity<MenuState>>,
    items: Vec<MenuItem>,
    cx: &mut App,
) -> Entity<MenuState> {
    match menu {
        Some(menu) => {
            menu.update(cx, |menu, cx| menu.set_items(items, cx));
            menu.clone()
        }
        None => cx.new(|cx| {
            MenuState::new(items, cx)
                .compact()
                .consume_dismissing_press()
        }),
    }
}

/// Says that some of a Mattermost theme's color pairs fall below WCAG AA
/// (#214, PLAN §8): a destructive tag, then how many and the three that
/// miss by most, with their ratios.
fn contrast_warning(failing: &[crate::contrast::Pair], theme: &UiTheme) -> Div {
    let mut worst: Vec<_> = failing.iter().collect();
    worst.sort_by(|a, b| (a.ratio() / a.kind.minimum()).total_cmp(&(b.ratio() / b.kind.minimum())));
    let named: Vec<String> = worst
        .iter()
        .take(3)
        .map(|pair| {
            t!(
                "prefs-contrast-pair",
                name = pair.label().to_string(),
                ratio = format!("{:.1}", pair.ratio()),
            )
            .to_string()
        })
        .collect();
    let examples = match named.as_slice() {
        [one] => one.clone(),
        [rest @ .., last] => t!(
            "prefs-list-and",
            rest = rest.join(&*t!("prefs-list-separator")),
            last = last.clone(),
        )
        .to_string(),
        [] => String::new(),
    };
    col(theme, 1.5)
        .items_start()
        .child(
            Tag::new("preferences.colors.contrast", t!("prefs-contrast-tag"))
                .variant(TagVariant::Destructive)
                .icon(LucideIcon::TriangleExclamationPoint),
        )
        .child(div().muted(theme).child(t!(
            "prefs-contrast-warning",
            count = failing.len(),
            examples = examples,
        )))
}

/// What the Links page says about links from other apps, from what is
/// known (#2458): one line for each state, and the way to System Settings
/// only where choosing Matty there changes something.
#[cfg(any(test, target_os = "macos"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum LinksState {
    /// This build does not take links from other apps.
    Cannot,
    /// Matty is the default browser.
    Default,
    /// Another app is, or no app is, by name.
    Other { browser: Option<String> },
}

#[cfg(any(test, target_os = "macos"))]
fn links_state(takes: bool, matty_default: bool, default: Option<String>) -> LinksState {
    if !takes {
        LinksState::Cannot
    } else if matty_default {
        LinksState::Default
    } else {
        LinksState::Other { browser: default }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #2458: the Links page has a line for every state of the system's
    /// default browser, and sends to System Settings only while Matty is
    /// not it.
    #[test]
    fn the_links_page_names_every_state_and_sends_to_settings_once() {
        let line = |takes: bool, matty: bool, default: Option<&str>| {
            links_state(takes, matty, default.map(str::to_owned))
        };
        assert_eq!(line(false, false, None), LinksState::Cannot);
        assert_eq!(
            line(false, true, None),
            LinksState::Cannot,
            "the build decides first"
        );
        assert_eq!(line(true, true, None), LinksState::Default);
        assert_eq!(
            line(true, false, Some("Safari")),
            LinksState::Other {
                browser: Some("Safari".to_owned())
            }
        );
        assert_eq!(
            line(true, false, None),
            LinksState::Other { browser: None },
            "no default browser named is a state of its own"
        );
    }

    fn server(pairs: &[(&str, &str, &str)]) -> Vec<Preference> {
        pairs
            .iter()
            .map(|(category, name, value)| preference(category, name, value))
            .collect()
    }

    /// A server starts an account at "online"; that is not the user's choice.
    #[test]
    fn a_new_accounts_phone_status_is_not_a_change() {
        let props = |status: &str| {
            std::collections::HashMap::from([("push_status".to_string(), status.to_string())])
        };
        assert!(!push_status_changed(&Default::default()));
        assert!(!push_status_changed(&props("online")));
        assert!(!push_status_changed(&props("away")));
        assert!(push_status_changed(&props("offline")));
    }

    /// A reset undoes choices. What the user wrote, and their no to the
    /// usage count, are not the reset's to drop.
    #[test]
    fn a_reset_keeps_the_users_own_data() {
        let mut settings: Settings = serde_json::from_value(serde_json::json!({
            "graphite_default_restored": true,
            "zoom": 1.5,
            "tint_own": true,
            "held_for_online": [{"account": "a", "channel_id": "c", "user_id": "u",
                                 "message": "hi", "held_ms": 1}],
            "drafts_aside": [{"account": "a", "channel_id": "c", "message": "later", "at": 1}],
            "memos": [{"text": "call", "due_ms": 1}],
            "nudges": [{"post_id": "p", "channel_id": "c", "thread": "p", "direct": true,
                        "excerpt": "hi", "armed_ms": 1, "due_ms": 2}],
            "mention_lists": [{"name": "oncall", "people": ["ada"]}],
            "status_presets": [{"emoji": "coffee", "text": "Break"}],
            "dictionary": ["matty"],
            "hidden_posts": ["p1"],
            "urgent_words": ["urgent"],
            "pinned_searches": ["from:ada"],
            "search_names": [["from:ada", "Ada"]],
            "category_rules": [{"prefix": "proj-", "category": "Projects"}],
            "category_ruled": ["c"],
            "link_rules": [{"prefix": "PROJ", "url": "https://example.com/{key}"}],
            "channel_keywords": [["c", ["deploy"]]],
            "reply_pins": {"c": [1]},
            "meeting_link": "https://example.com/room",
            "issue_link": "https://example.com/new?title={title}",
            "splits": [{"server": "s", "channel_id": "c", "ratio": 0.4}],
            "category_mutes": [["cat", 1]],
            "muted_word_ends": [["spoiler", 1]],
            "usage_count": false,
            "later_setting": 1
        }))
        .unwrap();
        let before = settings.clone();
        reset_all_local(&mut settings);
        let expected = Settings {
            zoom: 1.,
            tint_own: false,
            // The defaults a new install starts with, not the ones a file
            // from before them keeps.
            clock: settings.clock,
            date_style: settings.date_style,
            quiet_thread_check: false,
            visible_dms: 40,
            visible_dms_unset: 40,
            ..before
        };
        assert_eq!(settings, expected);
        assert_eq!(settings.held_for_online.len(), 1);
        assert_eq!(settings.memos.len(), 1);
        assert_eq!(settings.category_rules.len(), 1);
        assert_eq!(settings.link_rules.len(), 1);
        assert!(!settings.usage_count);
        assert_eq!(settings.unknown["later_setting"], 1);
    }

    #[test]
    fn the_accounts_settings_come_into_the_local_file() {
        let mut settings = Settings::default();
        mirror(
            &server(&[
                (DISPLAY, "message_display", "compact"),
                (DISPLAY, "use_military_time", "false"),
                (DISPLAY, "name_format", "username"),
                (DISPLAY, "collapse_previews", "true"),
                (ADVANCED, "send_on_ctrl_enter", "true"),
            ]),
            &mut settings,
        );
        assert_eq!(settings.display, MessageDisplay::Compact);
        assert_eq!(settings.clock, ClockFormat::TwelveHour);
        assert_eq!(settings.name_format, NameFormat::Username);
        assert_eq!(settings.send_on, SendKey::ModEnter);
        assert!(settings.collapse_previews);
        assert_eq!(
            COLLAPSE_PREVIEWS.preference(&Settings::default()).value,
            "false",
            "the switch writes the same preference back"
        );

        mirror(
            &server(&[
                (DISPLAY, "message_display", "clean"),
                (DISPLAY, "name_format", "full_name"),
                (ADVANCED, "send_on_ctrl_enter", "false"),
                (ADVANCED, "code_block_ctrl_enter", "true"),
            ]),
            &mut settings,
        );
        assert_eq!(settings.display, MessageDisplay::Standard);
        assert_eq!(settings.name_format, NameFormat::FullName);
        assert_eq!(settings.send_on, SendKey::CodeBlocks);
        assert_eq!(
            settings.clock,
            ClockFormat::TwelveHour,
            "a preference not sent keeps the last value"
        );
    }

    #[test]
    fn settings_never_set_on_the_server_stay_local() {
        let mut settings = Settings {
            display: MessageDisplay::Compact,
            send_on: SendKey::ModEnter,
            ..Settings::default()
        };
        let before = settings.clone();
        mirror(
            &server(&[("favorite_channel", "c1", "true")]),
            &mut settings,
        );
        assert_eq!(settings, before);
        // The web app turns Ctrl+Enter on for code blocks unless told not to.
        mirror(
            &server(&[(ADVANCED, "send_on_ctrl_enter", "false")]),
            &mut settings,
        );
        assert_eq!(settings.send_on, SendKey::CodeBlocks);
    }

    #[test]
    fn every_choice_round_trips_through_the_server() {
        for display in [MessageDisplay::Standard, MessageDisplay::Compact] {
            let mut settings = Settings::default();
            mirror(&display_preference(display), &mut settings);
            assert_eq!(settings.display, display);
        }
        for clock in [ClockFormat::TwelveHour, ClockFormat::TwentyFourHour] {
            let mut settings = Settings::default();
            mirror(&clock_preference(clock), &mut settings);
            assert_eq!(settings.clock, clock);
        }
        for format in [
            NameFormat::Username,
            NameFormat::NicknameFullName,
            NameFormat::FullName,
        ] {
            let mut settings = Settings::default();
            mirror(&name_format_preference(format), &mut settings);
            assert_eq!(settings.name_format, format);
        }
        for send_on in [SendKey::Enter, SendKey::ModEnter, SendKey::CodeBlocks] {
            let mut settings = Settings::default();
            mirror(&send_key_preferences(send_on), &mut settings);
            assert_eq!(settings.send_on, send_on);
        }
    }

    #[test]
    fn the_wire_values_are_mattermosts() {
        let values = |preferences: Vec<Preference>| -> Vec<(String, String, String)> {
            preferences
                .into_iter()
                .map(|p| (p.category, p.name, p.value))
                .collect()
        };
        assert_eq!(
            values(display_preference(MessageDisplay::Standard)),
            [(DISPLAY.into(), "message_display".into(), "clean".into())]
        );
        assert_eq!(
            values(name_format_preference(NameFormat::NicknameFullName)),
            [(
                DISPLAY.into(),
                "name_format".into(),
                "nickname_full_name".into()
            )]
        );
        assert_eq!(
            values(send_key_preferences(SendKey::CodeBlocks)),
            [
                (ADVANCED.into(), "send_on_ctrl_enter".into(), "false".into()),
                (
                    ADVANCED.into(),
                    "code_block_ctrl_enter".into(),
                    "true".into()
                ),
            ]
        );
    }

    #[gpui_kit::test]
    fn a_shortcut_is_found_by_its_key_however_it_is_written(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::test_support::init);
        let on = Settings {
            go_to_keys: true,
            ..Settings::default()
        };
        let cx = &*cx.app.borrow();
        let find = |query: &str| -> Vec<String> {
            keyboard(&on, cx)
                .into_iter()
                .flat_map(|group| group.rows)
                .filter(|row| row.matches(query))
                .map(|row| row.id.to_string())
                .collect()
        };
        let platform = Platform::current();
        let bindings = actions::bindings();
        let switcher = bindings
            .iter()
            .find(|binding| binding.label == "Quick switcher")
            .unwrap()
            .keys(platform);
        for query in [switcher.to_string(), switcher.replace('-', "+")] {
            assert_eq!(find(&query), ["Quick switcher"], "{query}");
        }
        assert_eq!(find(&switcher.replace('-', " ")), ["Quick switcher"]);
        assert_eq!(find("g t"), ["Go to Threads"]);
        assert!(find("shift+f10").contains(&"Open its menu".to_string()));
        assert!(find("+").len() < bindings.len(), "a sign alone is no key");
    }

    #[test]
    fn a_row_is_found_by_its_choices() {
        note_options(&"test.clock".into(), &[("24", "24-Hour".into())]);
        let row = Row::new("test.clock", "Clock".into());
        assert!(row.matches("24-hour"));
        assert!(!row.matches("12"));
    }

    /// "More options" counts what differs from its default, and nothing on
    /// a fresh install.
    #[gpui_kit::test]
    fn a_fold_counts_what_was_changed(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::test_support::init);
        let window = cx.add_window(MainWindow::new);
        let changed = |cx: &mut gpui_kit::TestAppContext| -> Vec<SharedString> {
            window
                .update(cx, |main, window, cx| {
                    let selects = &mut PageSelects::default();
                    Section::ALL
                        .iter()
                        .copied()
                        .flat_map(|section| main.settings_groups(section, selects, window, cx))
                        .flat_map(|group| group.rows)
                        .filter(|row| row.rare && row.changed)
                        .map(|row| row.id)
                        .collect()
                })
                .unwrap()
        };
        assert_eq!(changed(cx), Vec::<SharedString>::new());
        // Nor on an install from before 1.1, whose defaults were others.
        cx.update(|cx| crate::settings::change(cx, |s| *s = Settings::before_1_1()));
        assert_eq!(changed(cx), Vec::<SharedString>::new());
        cx.update(|cx| {
            crate::settings::change(cx, |s| {
                s.tint_own = true;
                s.week_start = WeekStart::Monday;
                s.hover_buttons.pin = true;
                s.date_style = crate::clock::DateStyle::Iso;
            })
        });
        assert_eq!(
            changed(cx),
            [
                "preferences.tint-own",
                "preferences.date-style",
                "preferences.week-start",
                "preferences.hover-pin"
            ]
        );
    }

    /// A signed-in window.
    fn signed_in(
        cx: &mut gpui_kit::TestAppContext,
    ) -> (
        gpui_kit::Entity<MainWindow>,
        &mut gpui_kit::VisualTestContext,
    ) {
        let (main, sender, cx) = super::super::switch_tests::launch(cx);
        // Closed, the queue would end the window's live task.
        std::mem::forget(sender);
        (main, cx)
    }

    /// The dialog says what the account keeps stays as it is.
    #[gpui_kit::test]
    fn a_reset_leaves_what_the_account_keeps(cx: &mut gpui_kit::TestAppContext) {
        let (main, cx) = signed_in(cx);
        let account = settings::SavedAccount {
            server: "http://localhost".into(),
            user_id: "me".into(),
            ..Default::default()
        };
        let kept = server(&[
            (DISPLAY, "message_display", "compact"),
            (ADVANCED, "send_on_ctrl_enter", "true"),
        ]);
        main.update(cx, |main, cx| {
            settings::change(cx, |s| {
                s.sign_in_server(account.clone());
                s.tint_own = true;
            });
            let store = matty_store::Store::open_in_memory().unwrap();
            main.follow(matty_sync::spawn(store).unwrap(), &account, cx);
            let change = matty_sync::ChangeSet::AccountPreferences(kept.clone().into());
            main.heard(&account.data_key(), &change, cx);
            main.mirror_account_preferences(&kept, cx);
            main.reset_all(cx);
            let settings = settings::get(cx);
            assert!(!settings.tint_own);
            assert_eq!(settings.display, MessageDisplay::Compact);
            assert_eq!(settings.send_on, SendKey::ModEnter);
        });
    }

    /// Only the first name on the profile notifies, so the switch names it,
    /// not the nickname.
    #[gpui_kit::test]
    fn the_first_name_switch_names_what_notifies(cx: &mut gpui_kit::TestAppContext) {
        let (main, cx) = signed_in(cx);
        let mut title = |first_name: &str| {
            let mut me = crate::live::tests::user("me", "ada");
            me.first_name = first_name.into();
            me.nickname = "Countess".into();
            me.notify_props = [("first_name".to_owned(), "true".to_owned())].into();
            let known = matty_sync::ChangeSet::Users([me.clone()].into());
            let me = matty_sync::ChangeSet::Me(std::sync::Arc::new(me));
            main.update_in(cx, |main, window, cx| {
                main.apply(&known, window, cx);
                main.apply(&me, window, cx);
                let selects = &mut PageSelects::default();
                main.settings_groups(Section::Notifications, selects, window, cx)
                    .into_iter()
                    .flat_map(|group| group.rows)
                    .find(|row| row.id == "preferences.first-name")
                    .map(|row| row.title.to_string())
            })
        };
        let named = title("Ada").expect("the switch shows");
        assert!(named.contains("Ada"), "{named}");
        assert_eq!(title("").unwrap(), t!("prefs-first-name").to_string());
    }

    /// A word muted again for good is not still on its old clock.
    #[gpui_kit::test]
    fn a_word_muted_for_good_stays(cx: &mut gpui_kit::TestAppContext) {
        let (main, cx) = signed_in(cx);
        main.update_in(cx, |main, window, cx| {
            settings::change(cx, |s| {
                s.muted_word_hours = 0;
                s.muted_word_ends = vec![("spoiler".into(), 1)];
            });
            main.muted_words.set_text("Spoiler", window, cx);
            main.add_muted_words(window, cx);
            assert_eq!(hidden_users::words(cx), ["spoiler"]);
            main.expire_muted_words(cx);
            assert_eq!(hidden_users::words(cx), ["spoiler"]);
        });
    }

    /// The link fields save what they hold when left, so they follow a link
    /// that changed elsewhere, as an import does.
    #[gpui_kit::test]
    fn the_link_fields_follow_an_import(cx: &mut gpui_kit::TestAppContext) {
        let (main, cx) = signed_in(cx);
        let mut import = |meeting: &str, issue: &str| {
            let (meeting, issue) = (meeting.to_owned(), issue.to_owned());
            cx.update(|_, cx| {
                settings::change(cx, |s| {
                    s.meeting_link = meeting;
                    s.issue_link = issue;
                })
            });
            cx.run_until_parked();
            main.read_with(cx, |main, cx| {
                (main.meeting_link.typed(cx), main.issue_link.typed(cx))
            })
        };
        let (meeting, issue) = ("https://example.com/room", "https://example.com/new");
        assert_eq!(import(meeting, issue), (meeting.into(), issue.into()));
        assert_eq!(import("", issue), (String::new(), issue.into()));
    }

    #[test]
    fn the_sections_are_the_specs_in_order() {
        let labels: Vec<_> = Section::ALL.iter().map(|s| s.label()).collect();
        #[cfg(target_os = "macos")]
        let expected = [
            "General",
            "Appearance",
            "Messages",
            "Links",
            "Notifications",
            "Calls",
            "Servers",
            "Keyboard",
            "Advanced",
        ];
        // Elsewhere the system does not hand Matty links, so there is no
        // Links page.
        #[cfg(not(target_os = "macos"))]
        let expected = [
            "General",
            "Appearance",
            "Messages",
            "Notifications",
            "Calls",
            "Servers",
            "Keyboard",
            "Advanced",
        ];
        assert_eq!(labels, expected);
        assert_eq!(Section::default(), Section::General);
    }

    /// Hosts the section list the way Preferences does, after a control
    /// that has focus first.
    struct Probe {
        selected: Section,
        before: gpui_kit::FocusHandle,
    }

    impl gpui_kit::Render for Probe {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .flex()
                .child(
                    div()
                        .id("before")
                        .track_focus(&self.before.clone().tab_stop(true))
                        .child("Before"),
                )
                .child(
                    div()
                        .w(gpui_kit::px(200.))
                        .h(gpui_kit::px(300.))
                        .child(section_list(
                            self.selected,
                            false,
                            cx.processor(move |probe, section, _, cx| {
                                probe.selected = section;
                                cx.notify();
                            }),
                            cx,
                        )),
                )
        }
    }

    #[gpui_kit::test]
    fn the_keyboard_walks_the_section_list(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::init_for_tests);
        let (probe, cx) = cx.add_window_view(|window, cx| {
            window.activate_window();
            Probe {
                selected: Section::General,
                before: cx.focus_handle(),
            }
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.update(|window, cx| {
            let before = probe.read(cx).before.clone();
            before.focus(window, cx);
            window.draw(cx).clear(cx);
        });
        let mut press = |keys: &'static str| {
            for key in keys.split(' ') {
                let keystroke = gpui_kit::Keystroke::parse(key).unwrap();
                cx.simulate_event(gpui_kit::KeyDownEvent {
                    keystroke: keystroke.clone(),
                    is_held: false,
                    prefer_character_input: false,
                });
                cx.simulate_event(gpui_kit::KeyUpEvent { keystroke });
                cx.update(|window, cx| window.draw(cx).clear(cx));
            }
            cx.update(|_, cx| probe.read(cx).selected)
        };
        // Tab lands on the selected row; Down moves on and Enter opens it.
        assert_eq!(press("tab down enter"), Section::Appearance);
        assert_eq!(press("down down enter"), Section::Notifications);
        // Up from the first row wraps to the last.
        assert_eq!(press("home up enter"), Section::Advanced);
        assert_eq!(press("up up enter"), Section::Servers);
    }

    /// Hosts a keyword editor the way the Notifications section does.
    struct Keywords {
        input: gpui_kit::Entity<crate::ui::input::InputState>,
        keywords: Vec<String>,
    }

    impl gpui_kit::Render for Keywords {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let theme = UiTheme::read(cx).clone();
            let view = cx.entity().downgrade();
            div().w(gpui_kit::px(600.)).child(keyword_editor(
                "preferences.keywords",
                "Keywords".into(),
                &self.input,
                self.keywords.clone(),
                move |keyword, cx| {
                    let keyword = keyword.to_owned();
                    view.update(cx, |this, cx| {
                        this.keywords.retain(|k| *k != keyword);
                        cx.notify();
                    })
                    .ok();
                },
                &theme,
            ))
        }
    }

    #[gpui_kit::test]
    fn a_keyword_tag_removes_its_keyword(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::init_for_tests);
        let (probe, cx) = cx.add_window_view(|window, cx| Keywords {
            input: gpui_kit::AppContext::new(cx, |cx| {
                crate::ui::input::InputState::new(window, cx)
            }),
            keywords: vec!["Deploy".into(), "on-call".into()],
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let deploy = cx
            .debug_bounds("preferences.keywords.deploy")
            .expect("a tag per keyword");
        let on_call = cx.debug_bounds("preferences.keywords.on-call").unwrap();
        assert!(deploy.origin.x < on_call.origin.x, "in the list's order");
        // The remove button ends the tag.
        let remove = gpui_kit::point(
            deploy.origin.x + deploy.size.width - gpui_kit::px(8.),
            deploy.center().y,
        );
        cx.simulate_click(remove, Default::default());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(
            cx.update(|_, cx| probe.read(cx).keywords.clone()),
            ["on-call"]
        );
        assert!(cx.debug_bounds("preferences.keywords.deploy").is_none());
    }
}
