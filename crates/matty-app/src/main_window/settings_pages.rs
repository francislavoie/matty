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

use gpui_icons::{LucideIcon, lucide};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Div, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};
use matty_api::models::Preference;

use super::settings_view::PageSelects;
use super::{MainWindow, TEXT_SIZES};
use crate::actions::{self, Platform};
use crate::clock::DateStyle;
use crate::dnd;
use crate::mattermost_theme::ServerThemes;
use crate::settings::{
    ClockFormat, MessageDisplay, NameFormat, RemoteImages, SendKey, Settings, ThemeChoice,
    ThemeSource, UpdateChannel, WeekStart,
};
use crate::sidebar::Presence;
use crate::style::{self, TypeStyleExt as _, metrics, scaled};
use crate::t;
use crate::ui::{
    alert_dialog::{alert_dialog, alert_dialog_action, alert_dialog_cancel},
    button::{Button, ButtonSize, ButtonVariant, style_button},
    collapsible::collapsible,
    dialog::{DialogHandle, dialog_description, dialog_popup, dialog_title},
    input::{Input, InputEvent, InputState},
    item::{Item, ItemGroup, ItemSeparator, ItemSize, ItemVariant},
    kbd::Kbd,
    menu::{Menu, MenuItem, MenuState},
    select::Select,
    sidebar::{Sidebar, SidebarItem},
    sortable::{Sortable, SortableGroup, SortableRow},
    switch::Switch,
    tag::{Tag, TagVariant},
    theme::UiTheme,
    toggle_group::{ToggleGroup, ToggleGroupItem},
};

/// The Mattermost preference categories Settings mirrors.
const DISPLAY: &str = "display_settings";
const ADVANCED: &str = "advanced_settings";
const SIDEBAR: &str = "sidebar_settings";

/// How many channels and people with choices of their own show before the
/// rest fold.
const OWN_CHOICES_SHOWN: usize = 4;

/// The cache size limits Advanced offers, in MB.
const CACHE_SIZES: [u32; 4] = [250, 500, 1000, 2000];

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
    /// Desktop notifications and what counts as a mention.
    Notifications,
    /// Saved servers and the teams on this one.
    Servers,
    /// Every keyboard shortcut.
    Keyboard,
    /// Logs, the cache and resetting.
    Advanced,
}

impl Section {
    /// The sections in list order.
    pub(crate) const ALL: [Self; 7] = [
        Self::General,
        Self::Appearance,
        Self::Messages,
        Self::Notifications,
        Self::Servers,
        Self::Keyboard,
        Self::Advanced,
    ];

    pub(crate) fn label(self) -> SharedString {
        match self {
            Self::General => t!("prefs-section-general"),
            Self::Appearance => t!("prefs-section-appearance"),
            Self::Messages => t!("prefs-section-messages"),
            Self::Notifications => t!("prefs-section-notifications"),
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
            Self::Notifications => t!("prefs-summary-notifications"),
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
            Self::Notifications => "preferences.section.notifications",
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
            Self::Notifications => LucideIcon::Bell,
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
    let on_select = std::rc::Rc::new(on_select);
    let mut list = Sidebar::new("preferences.sections", t!("prefs-sections"))
        .roving_focus(true)
        .surface(true);
    for section in Section::ALL {
        let on_select = on_select.clone();
        let current = section == selected && !dimmed;
        let color = if current {
            theme.colors.primary
        } else {
            theme.colors.muted_foreground
        };
        list = list.child(
            SidebarItem::new(section.id(), section.label())
                .icon(
                    lucide(section.icon())
                        .size(scaled(theme, metrics::ICON))
                        .text_color(color),
                )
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
#[derive(Clone, Default)]
pub(super) enum GroupTag {
    /// Nothing.
    #[default]
    None,
    /// "Synced with your Mattermost account": the server keeps these.
    Synced,
    /// A plain note, such as where a style comes from.
    Note(SharedString),
}

thread_local! {
    /// What each control's choices say, in lower case, by its id, which is
    /// its row's: the controls themselves cannot be asked.
    static OPTIONS: std::cell::RefCell<std::collections::HashMap<&'static str, String>> =
        std::cell::RefCell::default();
}

/// Keeps what the choices of the control `id` say, for [`Row::matches`].
pub(super) fn note_options(id: &'static str, options: &[(&'static str, SharedString)]) {
    OPTIONS.with_borrow_mut(|kept| {
        let labels: Vec<&str> = options.iter().map(|(_, label)| label.as_ref()).collect();
        kept.insert(id, labels.join("\n").to_lowercase());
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

/// One row: a title, an optional description and its control.
pub(super) struct Row {
    pub(super) id: SharedString,
    pub(super) title: SharedString,
    pub(super) description: Option<SharedString>,
    /// An icon or avatar before the copy.
    pub(super) media: Option<AnyElement>,
    pub(super) control: Option<AnyElement>,
    /// The control goes under the copy, full width.
    pub(super) stacked: bool,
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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Kept {
    /// As the card says.
    #[default]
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
            stacked: false,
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

    /// Marks a setting of this computer in a synced card.
    pub(super) fn local(mut self) -> Self {
        self.kept = Kept::Here;
        self
    }

    /// Marks a setting of the account in a card of this computer's.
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
    fn shortcut(mut self, keys: impl Into<SharedString>, kbd: Kbd) -> Self {
        self.keys = keys.into();
        self.small().control(kbd)
    }

    pub(super) fn small(mut self) -> Self {
        self.small = true;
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
            .children(kept.map(|text: SharedString| {
                div()
                    .type_style(style::META, theme)
                    .text_color(theme.colors.muted_foreground)
                    .child(text)
            }))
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

type Go = std::rc::Rc<dyn Fn(&mut Window, &mut App)>;
type Reorder = std::rc::Rc<dyn Fn(usize, usize, &mut Window, &mut App)>;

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

    pub(super) fn row(mut self, row: Row) -> Self {
        self.rows.push(row);
        self
    }

    pub(super) fn rows(mut self, rows: impl IntoIterator<Item = Row>) -> Self {
        self.rows.extend(rows);
        self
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
        self.reorder = Some(std::rc::Rc::new(handler));
        self
    }
}

/// A group's label row: the label, then its tag at the right.
fn group_label(label: SharedString, tag: &GroupTag, theme: &UiTheme) -> Div {
    let tag = match tag {
        GroupTag::None => None,
        GroupTag::Synced => Some(
            div()
                .flex()
                .items_center()
                .gap(theme.space(1.))
                .child(
                    lucide(LucideIcon::Cloud)
                        .size(scaled(theme, metrics::ICON_TINY))
                        .text_color(theme.colors.muted_foreground),
                )
                .child(t!("prefs-synced")),
        ),
        GroupTag::Note(note) => Some(div().child(note.clone())),
    };
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(theme.space(3.))
        .child(
            div()
                .type_style(style::GROUP_LABEL, theme)
                .text_color(theme.colors.foreground)
                .child(label),
        )
        .children(tag.map(|tag| {
            tag.type_style(style::META, theme)
                .text_color(theme.colors.muted_foreground)
                .truncate()
        }))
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
    let whole = div()
        .flex()
        .flex_col()
        .gap(theme.space(2.))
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
    div().flex().flex_col().child(trigger).child(
        collapsible(SharedString::from(format!("{id}.region")), open, window, cx)
            // Closed, it would draw a second line on the card's edge.
            .when(open, |region| region.child(ItemSeparator::new()))
            .child(list),
    )
}

/// A search result's heading, which goes to the card on its page.
fn group_link(id: &SharedString, label: SharedString, go: Go) -> Div {
    div().flex().child(
        Button::new(SharedString::from(format!("{id}.go")))
            .variant(ButtonVariant::Link)
            .size(ButtonSize::Sm)
            .px(gpui_kit::px(0.))
            .aria_label(t!("settings-search-go", place = label.to_string()))
            .label(label)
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
        let item = std::cell::RefCell::new(Some(row));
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

/// A page: its title, one sentence, then its groups 24px apart.
/// The widest a Settings page gets: a bit more than it has in the window at
/// its default size, so that size looks as before.
const PAGE_MAX_WIDTH: f32 = 760.;

fn render_page(
    title: SharedString,
    summary: Option<SharedString>,
    groups: impl IntoIterator<Item = AnyElement>,
    narrow: bool,
    theme: &UiTheme,
) -> Div {
    let page = div()
        .w_full()
        .max_w(scaled(theme, PAGE_MAX_WIDTH))
        .flex()
        .flex_col()
        .px(theme.space(if narrow { 4. } else { 8. }))
        .py(theme.space(if narrow { 4. } else { 7. }))
        .child(
            div()
                .id("preferences.section-title")
                .role(gpui_kit::Role::Heading)
                .aria_level(2)
                .type_style(style::PAGE_TITLE, theme)
                .text_color(theme.colors.foreground)
                .child(title),
        )
        .children(summary.map(|summary| {
            div()
                .mt(theme.space(1.))
                .type_style(style::META, theme)
                .text_color(theme.colors.muted_foreground)
                .child(summary)
        }))
        .child(
            div()
                .mt(theme.space(6.))
                .flex()
                .flex_col()
                .gap(theme.space(6.))
                .children(groups),
        );
    // Centred in a wide window (the web page, a maximised window) rather
    // than stretched across it.
    div().w_full().flex().justify_center().child(page)
}

/// Whether the user chose when their phone notifies: servers start accounts
/// at "online" or, as Mattermost's apps read an unset one, "away".
fn push_status_changed(props: &std::collections::HashMap<String, String>) -> bool {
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
    if let Some(value) = find(preferences, DISPLAY, "collapse_previews") {
        settings.collapse_previews = value == "true";
    }
    if let Some(value) = find(preferences, "notifications", "email_interval") {
        settings.email_interval = value.parse().unwrap_or(30);
    }
    if let Some(value) = find(preferences, DISPLAY, "link_previews") {
        settings.link_previews = value != "false";
    }
    if let Some(value) = find(preferences, ADVANCED, "join_leave") {
        settings.join_leave = value != "false";
    }
    if let Some(value) = find(preferences, DISPLAY, "one_click_reactions_enabled") {
        settings.quick_reactions = value != "false";
    }
    if let Some(value) = find(preferences, ADVANCED, "unread_scroll_position") {
        settings.open_at_newest = value == "start_from_newest";
    }
    if let Some(value) = find(preferences, ADVANCED, "formatting") {
        settings.formatting = value != "false";
    }
    if let Some(value) = find(preferences, DISPLAY, "render_emoticons_as_emoji") {
        settings.emoticons = value != "false";
    }
    if let Some(value) = find(preferences, ADVANCED, "sync_drafts") {
        settings.sync_drafts = value != "false";
    }
    if let Some(value) = find(preferences, DISPLAY, "click_to_reply") {
        settings.click_to_reply = value != "false";
    }
    if let Some(value) = find(preferences, DISPLAY, "channel_display_mode") {
        settings.centered = value == "centered";
    }
    if let Some(value) = find(preferences, DISPLAY, "colorize_usernames") {
        settings.colorize_names = value != "false";
    }
    if let Some(value) = find(preferences, DISPLAY, "availability_status_on_posts") {
        settings.avatar_status = value != "false";
    }
    if let Some(value) = find(preferences, SIDEBAR, "show_unread_section") {
        settings.unread_section = value == "true";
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

fn preference(category: &str, name: &str, value: &str) -> Preference {
    Preference {
        category: category.into(),
        name: name.into(),
        value: value.into(),
        ..Preference::default()
    }
}

/// The server preference for a message display.
pub(crate) fn display_preference(display: MessageDisplay) -> Vec<Preference> {
    let value = match display {
        MessageDisplay::Standard => "clean",
        MessageDisplay::Compact => "compact",
    };
    vec![preference(DISPLAY, "message_display", value)]
}

/// The server preference for whether link previews start collapsed.
pub(crate) fn collapse_previews_preference(collapsed: bool) -> Vec<Preference> {
    vec![preference(
        DISPLAY,
        "collapse_previews",
        if collapsed { "true" } else { "false" },
    )]
}

/// The server preference for whether website link previews show.
pub(crate) fn link_previews_preference(on: bool) -> Vec<Preference> {
    vec![preference(
        DISPLAY,
        "link_previews",
        if on { "true" } else { "false" },
    )]
}

/// The server preference for how often notification emails come.
pub(crate) fn email_interval_preference(seconds: u32) -> Vec<Preference> {
    vec![preference(
        "notifications",
        "email_interval",
        &seconds.to_string(),
    )]
}

/// The server preference for showing joins and leaves.
pub(crate) fn join_leave_preference(on: bool) -> Vec<Preference> {
    vec![preference(
        ADVANCED,
        "join_leave",
        if on { "true" } else { "false" },
    )]
}

/// The server preference for one-click reactions in the hover bar.
pub(crate) fn quick_reactions_preference(on: bool) -> Vec<Preference> {
    vec![preference(
        DISPLAY,
        "one_click_reactions_enabled",
        if on { "true" } else { "false" },
    )]
}

/// The server preference for where an unread channel opens.
pub(crate) fn open_at_newest_preference(newest: bool) -> Vec<Preference> {
    vec![preference(
        ADVANCED,
        "unread_scroll_position",
        if newest {
            "start_from_newest"
        } else {
            "start_from_left_off"
        },
    )]
}

/// The server preference for rendering Markdown in messages.
pub(crate) fn formatting_preference(on: bool) -> Vec<Preference> {
    vec![preference(
        ADVANCED,
        "formatting",
        if on { "true" } else { "false" },
    )]
}

/// The server preference for showing emoticons as emoji.
pub(crate) fn emoticons_preference(on: bool) -> Vec<Preference> {
    vec![preference(
        DISPLAY,
        "render_emoticons_as_emoji",
        if on { "true" } else { "false" },
    )]
}

/// The server preference for syncing drafts to the server.
pub(crate) fn sync_drafts_preference(on: bool) -> Vec<Preference> {
    vec![preference(
        ADVANCED,
        "sync_drafts",
        if on { "true" } else { "false" },
    )]
}

/// The server preference for opening a thread with a click on a message.
pub(crate) fn click_to_reply_preference(on: bool) -> Vec<Preference> {
    vec![preference(
        DISPLAY,
        "click_to_reply",
        if on { "true" } else { "false" },
    )]
}

/// The server preference for full width or centered messages.
pub(crate) fn centered_preference(centered: bool) -> Vec<Preference> {
    vec![preference(
        DISPLAY,
        "channel_display_mode",
        if centered { "centered" } else { "full" },
    )]
}

/// The server preference for colored names in compact messages.
pub(crate) fn colorize_names_preference(on: bool) -> Vec<Preference> {
    vec![preference(
        DISPLAY,
        "colorize_usernames",
        if on { "true" } else { "false" },
    )]
}

/// The server preference for availability on message avatars.
pub(crate) fn avatar_status_preference(on: bool) -> Vec<Preference> {
    vec![preference(
        DISPLAY,
        "availability_status_on_posts",
        if on { "true" } else { "false" },
    )]
}

/// The server preference for the sidebar's Unreads section.
pub(crate) fn unread_section_preference(on: bool) -> Vec<Preference> {
    vec![preference(
        SIDEBAR,
        "show_unread_section",
        if on { "true" } else { "false" },
    )]
}

/// The server preference for how many direct messages the sidebar shows.
pub(crate) fn visible_dms_preference(limit: usize) -> Vec<Preference> {
    vec![preference(
        SIDEBAR,
        "limit_visible_dms_gms",
        &limit.to_string(),
    )]
}

/// The server preference for a clock.
pub(crate) fn clock_preference(clock: ClockFormat) -> Vec<Preference> {
    let value = match clock {
        ClockFormat::TwelveHour => "false",
        ClockFormat::TwentyFourHour => "true",
    };
    vec![preference(DISPLAY, "use_military_time", value)]
}

/// The server preference for a name format.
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
        let before = self.settings.read(cx).get().clone();
        self.settings
            .update(cx, |store, cx| store.update(cx, change));
        let after = self.settings.read(cx).get().clone();
        if after == before {
            return;
        }
        if let Some(live) = &self.live {
            live.send(matty_sync::Command::SetPreferences {
                preferences: preferences(&after),
            });
        }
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
            .then(|| !crate::priority::Features::read(cx).join_leave_hidden_by_default);
        let unread_section_default = (find(preferences, SIDEBAR, "show_unread_section").is_none())
            .then(|| crate::priority::Features::read(cx).unread_section_by_default);
        self.settings.update(cx, |store, cx| {
            store.update(cx, |s| {
                mirror(preferences, s);
                if let Some(default) = join_leave_default {
                    s.join_leave = default;
                }
                if let Some(default) = unread_section_default {
                    s.unread_section = default;
                }
            })
        });
        self.account_chose_names = find(preferences, DISPLAY, "name_format").is_some();
        self.adopt_server_names(cx);
    }

    /// Shows names the server's way where the account never chose one, or
    /// where the server locks it, as the web app does. Only the local
    /// setting changes: the account keeps no choice it did not make.
    pub(super) fn adopt_server_names(&mut self, cx: &mut Context<Self>) {
        let features = crate::priority::Features::read(cx);
        if !features.names_locked && self.account_chose_names {
            return;
        }
        let Some(format) = features.names else {
            return;
        };
        if self.settings.read(cx).get().name_format != format {
            self.settings
                .update(cx, |store, cx| store.update(cx, |s| s.name_format = format));
        }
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
            if value != self.settings.read(cx).get().mattermost_theme {
                self.settings.update(cx, |store, cx| {
                    store.update(cx, |s| s.mattermost_theme = value)
                });
            }
        }
        if changed {
            crate::apply_theme(window, cx);
            cx.notify();
        }
    }

    /// Adds the keywords typed in `list`'s field, then empties it (#192).
    pub(super) fn add_keywords(
        &mut self,
        list: matty_notify::KeywordList,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = match list {
            matty_notify::KeywordList::Mention => self.keywords.clone(),
            matty_notify::KeywordList::Highlight => self.highlight_keywords.clone(),
        };
        let typed = input.read(cx).value().to_string();
        if typed.trim().is_empty() {
            return;
        }
        let Some(props) = &self.notify_props else {
            return;
        };
        let next = matty_notify::mention::add_keywords(&self.username(cx), props, list, &typed);
        input.update(cx, |input, cx| input.set_value("", window, cx));
        self.write_notify_props(next, cx);
    }

    /// Takes `keyword` out of `list` (#192).
    fn remove_keyword(
        &mut self,
        list: matty_notify::KeywordList,
        keyword: &str,
        cx: &mut Context<Self>,
    ) {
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
        if props.get(key).map(String::as_str) == Some(value) {
            return;
        }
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
        props: &std::collections::HashMap<String, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let message = props
            .get("auto_responder_message")
            .map_or("", String::as_str);
        let input = self.auto_reply.clone();
        if gpui_kit::Focusable::focus_handle(input.read(cx), cx).is_focused(window)
            || input.read(cx).value().as_ref() == message
        {
            return;
        }
        input.update(cx, |input, cx| {
            input.set_value(message.to_owned(), window, cx)
        });
    }

    /// Sends `next` as the user's `notify_props` when it changes them.
    fn write_notify_props(
        &mut self,
        next: std::collections::HashMap<String, String>,
        cx: &mut Context<Self>,
    ) {
        if self.notify_props.as_ref() == Some(&next) {
            return;
        }
        if let Some(live) = &self.live {
            live.send(matty_sync::Command::SetNotifyProps {
                notify_props: next.clone(),
            });
        }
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
        if let Some(live) = &self.live {
            live.send(matty_sync::Command::SetCollapsedThreads { on });
        }
        self.collapsed_threads = Some((choice, on));
        cx.notify();
    }

    /// Asks for a folder and saves downloads there from now on (#160).
    fn choose_download_folder(&mut self, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(t!("prefs-download-folder-choose")),
        });
        let settings = self.settings.clone();
        cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(paths))) = answer.await else {
                return;
            };
            let Some(folder) = paths.into_iter().next() else {
                return;
            };
            settings.update(cx, |store, cx| {
                store.update(cx, |s| s.download_folder = Some(folder))
            });
        })
        .detach();
    }
}

impl MainWindow {
    /// The page for `section`, in Settings.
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
        let extra = self.settings_extra(section, window, cx);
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
        .children(extra)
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
                std::rc::Rc::new(move |window, cx| go(section, target.clone(), window, cx))
            });
            cards.push(render_group(group, None, &None, narrow, window, cx));
        }
        let dialogs = self.settings_dialogs(selects, window, cx);
        if cards.is_empty() {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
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
        for section in Section::ALL {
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
        for section in Section::ALL {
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

    /// The groups of `section`, as data.
    pub(super) fn settings_groups(
        &mut self,
        section: Section,
        selects: &mut PageSelects,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Group> {
        match section {
            Section::General => self.general(selects, window, cx),
            Section::Appearance => self.appearance(selects, window, cx),
            Section::Messages => self.messages(selects, window, cx),
            Section::Notifications => self.notifications(selects, window, cx),
            Section::Servers => self.servers_page(selects, window, cx),
            Section::Keyboard => keyboard(),
            Section::Advanced => self.advanced(selects, window, cx),
        }
    }

    /// What a page shows besides its groups.
    fn settings_extra(
        &mut self,
        section: Section,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        match section {
            Section::Appearance => Some(self.appearance_extra(window, cx)),
            _ => None,
        }
    }

    /// Muted words (#1493): posts that hold one fold and don't notify.
    fn muted_words_rows(
        &self,
        selects: &mut PageSelects,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> [Row; 2] {
        let theme = UiTheme::read(cx).clone();
        let label = t!("prefs-muted-words");
        let view = cx.entity().downgrade();
        let settings = self.settings.read(cx).get();
        let choices: Vec<(&'static str, SharedString)> = vec![
            ("0", t!("prefs-muted-words-for-good")),
            ("24", t!("prefs-muted-words-for-day")),
            ("168", t!("prefs-muted-words-for-week")),
        ];
        let chosen = choices
            .iter()
            .map(|(key, _)| *key)
            .find(|key| *key == settings.muted_word_hours.to_string())
            .unwrap_or("0");
        let ends = muted_word_ends_label(&settings.muted_word_ends, cx);
        let lasting = selects.get(
            "preferences.muted-words.for",
            &choices,
            chosen,
            |value, this, cx| {
                let hours = value.parse().unwrap_or(0);
                this.settings.update(cx, |store, cx| {
                    store.update(cx, |s| s.muted_word_hours = hours)
                });
            },
            window,
            cx,
        );
        let store = self.settings.clone();
        let for_label = t!("prefs-muted-words-for");
        let kept = crate::hidden_users::words(cx);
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
                        let mut words = crate::hidden_users::words(cx);
                        words.retain(|kept| *kept != word);
                        crate::hidden_users::set_words(words, cx);
                        store.update(cx, |store, cx| {
                            store
                                .update(cx, |s| s.muted_word_ends.retain(|(kept, _)| *kept != word))
                        });
                        view.update(cx, |_, cx| cx.notify()).ok();
                    },
                    &theme,
                )),
            Row::new("preferences.muted-words.for", for_label.clone())
                .description(ends.unwrap_or_else(|| t!("prefs-muted-words-for-detail")))
                .control(select(&lasting, for_label, &theme))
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
        let posts = crate::hidden_users::hidden_posts(cx);
        if posts > 0 {
            let label = t!("prefs-hidden-messages");
            rows.push(
                Row::new("preferences.hidden-messages", label)
                    .description(t!("prefs-hidden-messages-detail", count = posts))
                    .control(
                        Button::new("preferences.hidden-messages.show")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .label(t!("prefs-hidden-messages-show"))
                            .on_click(cx.listener(|_, _, _, cx| {
                                crate::hidden_users::show_all_posts(cx);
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
        let theme = UiTheme::read(cx).clone();
        let view = cx.entity().downgrade();
        let people: Vec<(String, SharedString)> = crate::hidden_users::people(cx)
            .into_iter()
            .map(|id| {
                let name = self
                    .live
                    .as_ref()
                    .and_then(|live| live.profile_by_id(&id))
                    .map(|profile| {
                        if profile.username.is_empty() {
                            profile.display_name
                        } else {
                            format!("@{}", profile.username).into()
                        }
                    })
                    .unwrap_or_else(|| t!("prefs-hidden-someone"));
                (id, name)
            })
            .collect();
        let label = t!("prefs-hidden-people");
        let mut row = Row::new("preferences.hidden-people", label)
            .rare(!people.is_empty())
            .description(if people.is_empty() {
                t!("prefs-hidden-people-none")
            } else {
                t!("prefs-hidden-people-detail")
            });
        if !people.is_empty() {
            let tags = people.into_iter().map(|(id, name)| {
                let view = view.clone();
                let tag_id: SharedString = format!("preferences.hidden-people.{id}").into();
                div()
                    .debug_selector({
                        let tag_id = tag_id.clone();
                        move || tag_id.to_string()
                    })
                    .child(Tag::new(tag_id, name).on_remove(move |_, _, cx| {
                        crate::hidden_users::set(&id, false, cx);
                        view.update(cx, |_, cx| cx.notify()).ok();
                    }))
            });
            row = row.stacked().control(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(theme.space(1.5))
                    .children(tags),
            );
        }
        row
    }

    /// The messages waiting for a reply (#1594): what "Remind me if no
    /// reply" armed for the signed-in account, soonest first, each with
    /// where, when, and a way to stop waiting. None when there are none.
    fn reply_reminders_group(
        &self,
        selects: &mut PageSelects,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Group {
        let settings = self.settings.read(cx).get().clone();
        let account = settings
            .account
            .as_ref()
            .map(|account| account.data_key())
            .unwrap_or_default();
        let now = crate::clock::now();
        let clock = crate::settings::ClockFormat::current(cx);
        let theme = UiTheme::read(cx).clone();
        // What the W key sets (#1625).
        let choices: Vec<(&'static str, SharedString)> = crate::nudges::After::ALL
            .into_iter()
            .map(|after| (after.key(), after.label(&now)))
            .collect();
        let chosen = crate::nudges::After::from_key(&settings.nudge_default)
            .unwrap_or(crate::nudges::After::TomorrowMorning)
            .key();
        let default = selects.get(
            "preferences.reply-reminders.default",
            &choices,
            chosen,
            |value, this, cx| {
                let value = value.to_string();
                this.settings.update(cx, |store, cx| {
                    store.update(cx, |s| s.nudge_default = value)
                });
            },
            window,
            cx,
        );
        // Unanswered mentions (#1691).
        let mention_choices: Vec<(&'static str, SharedString)> = vec![
            ("0", t!("prefs-mention-reminder-off")),
            ("1", t!("prefs-mention-reminder-after", hours = 1)),
            ("2", t!("prefs-mention-reminder-after", hours = 2)),
            ("4", t!("prefs-mention-reminder-after", hours = 4)),
            ("8", t!("prefs-mention-reminder-after", hours = 8)),
        ];
        let mention_chosen = mention_choices
            .iter()
            .map(|(key, _)| *key)
            .find(|key| *key == settings.mention_reminder_hours.to_string())
            .unwrap_or("0");
        let mentions = selects.get(
            "preferences.reply-reminders.mentions",
            &mention_choices,
            mention_chosen,
            |value, this, cx| {
                let hours = value.parse().unwrap_or(0);
                this.settings.update(cx, |store, cx| {
                    store.update(cx, |s| s.mention_reminder_hours = hours)
                });
                this.time_mentions(cx);
            },
            window,
            cx,
        );
        let usual = Settings::default();
        let group = Group::new("preferences.reply-reminders", t!("prefs-reminders-card"))
            .note(t!("prefs-this-computer"))
            .row(self.local_row(
                "preferences.paused-summary",
                t!("prefs-paused-summary"),
                t!("prefs-paused-summary-detail"),
                settings.paused_summary,
                |s, v| s.paused_summary = v,
            ))
            .row(self.local_row(
                "preferences.away-summary",
                t!("prefs-away-summary"),
                t!("prefs-away-summary-detail"),
                settings.away_summary,
                |s, v| s.away_summary = v,
            ))
            .row(
                Row::new(
                    "preferences.reply-reminders.mentions",
                    t!("prefs-mention-reminder"),
                )
                .description(t!("prefs-mention-reminder-detail"))
                .control(select(&mentions, t!("prefs-mention-reminder"), &theme)),
            );
        let mut group = if settings.mention_reminder_hours > 0 {
            group.row(self.local_row(
                "preferences.reply-reminders.direct",
                t!("prefs-direct-reminder"),
                t!("prefs-direct-reminder-detail"),
                settings.direct_reminder,
                |s, v| s.direct_reminder = v,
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
                .control(select(&default, t!("prefs-reminders-default"), &theme))
                .also(t!("prefs-reminders"))
                .rare(settings.nudge_default != usual.nudge_default),
            )
            .row(
                self.local_row(
                    "preferences.reply-reminders.questions",
                    t!("prefs-remind-questions"),
                    t!("prefs-remind-questions-detail"),
                    settings.remind_questions,
                    |s, v| s.remind_questions = v,
                )
                .also(t!("prefs-reminders"))
                .rare(settings.remind_questions != usual.remind_questions),
            );
        for nudge in settings
            .nudges
            .iter()
            .filter(|nudge| nudge.account == account)
        {
            let place = self
                .live
                .as_ref()
                .and_then(|live| live.row_on_any_team(&nudge.channel_id).0)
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
                    div()
                        .flex()
                        .items_center()
                        .gap(theme.space(2.))
                        // One still on a pending id has no message to show.
                        .when(!crate::nudges::unsent(nudge), |buttons| {
                            let view = view.clone();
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
                                Button::new(SharedString::from(format!(
                                    "preferences.reply-reminders.{post}.open"
                                )))
                                .variant(ButtonVariant::Outline)
                                .size(ButtonSize::Sm)
                                .label(t!("prefs-reminders-open"))
                                .aria_label(t!(
                                    "prefs-reminders-open-label",
                                    excerpt = nudge.excerpt.clone()
                                ))
                                .on_click(move |_, _, cx| {
                                    let clicked = clicked.clone();
                                    view.update(cx, |this, cx| {
                                        this.in_main_window(cx, move |this, window, cx| {
                                            this.open_notification(clicked, window, cx)
                                        })
                                    })
                                    .ok();
                                }),
                            )
                        })
                        .child(
                            Button::new(SharedString::from(format!(
                                "preferences.reply-reminders.{post}.cancel"
                            )))
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .label(t!("prefs-reminders-cancel"))
                            .aria_label(t!(
                                "prefs-reminders-cancel-label",
                                excerpt = nudge.excerpt.clone()
                            ))
                            .on_click(move |_, _, cx| {
                                crate::nudges::cancel(&post, cx);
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
        let theme = UiTheme::read(cx).clone();
        let view = cx.entity().downgrade();
        let mut aliases: Vec<(String, SharedString)> = crate::user_notes::aliases(cx)
            .into_iter()
            .map(|(id, alias)| {
                let (row, loaded) = self
                    .live
                    .as_ref()
                    .map_or((None, false), |live| live.row_on_any_team(&id));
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
        let label = t!("prefs-aliases");
        let mut row = Row::new("preferences.aliases", label).description(if aliases.is_empty() {
            t!("prefs-aliases-none")
        } else {
            t!("prefs-aliases-detail")
        });
        if !aliases.is_empty() {
            let tags = aliases.into_iter().map(|(id, name)| {
                let view = view.clone();
                let tag_id: SharedString = format!("preferences.aliases.{id}").into();
                div()
                    .debug_selector({
                        let tag_id = tag_id.clone();
                        move || tag_id.to_string()
                    })
                    .child(Tag::new(tag_id, name).on_remove(move |_, _, cx| {
                        crate::user_notes::set(&crate::user_notes::alias_key(&id), "", cx);
                        view.update(cx, |_, cx| cx.notify()).ok();
                    }))
            });
            row = row.stacked().control(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(theme.space(1.5))
                    .children(tags),
            );
        }
        row
    }

    /// The color tags the user put on sidebar rows (#1598), each named
    /// with its row and color, and a way to take it off.
    fn color_tags_row(&self, cx: &mut Context<Self>) -> Row {
        let theme = UiTheme::read(cx).clone();
        let view = cx.entity().downgrade();
        let mut tagged: Vec<(String, crate::sidebar::ColorTag, SharedString)> =
            crate::user_notes::tags(cx)
                .into_iter()
                .filter_map(|(id, name)| {
                    let color = crate::sidebar::ColorTag::from_name(&name)?;
                    let (row, loaded) = self
                        .live
                        .as_ref()
                        .map_or((None, false), |live| live.row_on_any_team(&id));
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
            let order = crate::sidebar::ColorTag::ALL
                .iter()
                .position(|c| *c == tag.1)
                .unwrap_or(usize::MAX);
            (order, tag.2.to_lowercase())
        });
        let label = t!("prefs-color-tags");
        let mut row = Row::new("preferences.color-tags", label).description(if tagged.is_empty() {
            t!("prefs-color-tags-none")
        } else {
            t!("prefs-color-tags-detail")
        });
        if !tagged.is_empty() {
            let tags =
                tagged.into_iter().map(|(id, color, name)| {
                    let view = view.clone();
                    let tag_id: SharedString = format!("preferences.color-tags.{id}").into();
                    div()
                        .debug_selector({
                            let tag_id = tag_id.clone();
                            move || tag_id.to_string()
                        })
                        .child(Tag::new(tag_id, name).dot(color.color()).on_remove(
                            move |_, _, cx| {
                                crate::user_notes::set(&crate::user_notes::tag_key(&id), "", cx);
                                view.update(cx, |_, cx| cx.notify()).ok();
                            },
                        ))
                });
            row = row.stacked().control(
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(theme.space(1.5))
                    .children(tags),
            );
        }
        row
    }

    /// Adds what the muted-words field holds, split at commas (#1493).
    pub(super) fn add_muted_words(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.muted_words.read(cx).value().to_string();
        if typed.trim().is_empty() {
            return;
        }
        let before = crate::hidden_users::words(cx);
        let mut words = before.clone();
        words.extend(crate::hidden_users::parse_words(&typed.replace(',', "\n")));
        let words = crate::hidden_users::parse_words(&words.join("\n"));
        let added: Vec<String> = words
            .iter()
            .filter(|word| !before.contains(word))
            .cloned()
            .collect();
        if crate::hidden_users::set_words(words, cx) {
            let hours = self.settings.read(cx).get().muted_word_hours;
            if hours > 0 && !added.is_empty() {
                let end = crate::channel::now_ms() + i64::from(hours) * 3_600_000;
                self.settings.update(cx, |store, cx| {
                    store.update(cx, |s| {
                        s.muted_word_ends.retain(|(word, _)| !added.contains(word));
                        s.muted_word_ends
                            .extend(added.iter().map(|word| (word.clone(), end)));
                    })
                });
            }
            self.muted_words
                .update(cx, |input, cx| input.set_value("", window, cx));
        } else {
            self.push_error(t!("prefs-muted-words-full").to_string(), cx);
        }
        cx.notify();
    }

    /// Takes muted words whose time is up off the list (#1819). A word
    /// not on the list, as before the lists load, is left to a later look.
    pub(super) fn expire_muted_words(&mut self, cx: &mut Context<Self>) {
        let now = crate::channel::now_ms();
        let ends = &self.settings.read(cx).get().muted_word_ends;
        if !ends.iter().any(|(_, end)| *end <= now) {
            return;
        }
        let mut words = crate::hidden_users::words(cx);
        let due: Vec<String> = ends
            .iter()
            .filter(|(word, end)| *end <= now && words.contains(word))
            .map(|(word, _)| word.clone())
            .collect();
        if due.is_empty() {
            return;
        }
        words.retain(|word| !due.contains(word));
        if crate::hidden_users::set_words(words, cx) {
            self.settings.update(cx, |store, cx| {
                store.update(cx, |s| {
                    s.muted_word_ends.retain(|(word, _)| !due.contains(word))
                })
            });
            cx.notify();
        }
    }

    /// Quiet hours (#1486): this computer's notification schedule.
    fn quiet_hours_rows(
        &mut self,
        selects: &mut PageSelects,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Row> {
        let quiet = self.settings.read(cx).get().quiet_hours;
        let theme = UiTheme::read(cx).clone();
        let label = t!("prefs-quiet-hours-label");
        let schedule = Row::new("preferences.quiet-hours", label.clone())
            .also(t!("prefs-quiet-hours"))
            .description(if quiet.on && quiet.holds_now() {
                t!("prefs-quiet-hours-now")
            } else {
                t!("prefs-quiet-hours-detail")
            })
            .control(self.local_switch(
                "preferences.quiet-hours.switch",
                label,
                quiet.on,
                |s, v| s.quiet_hours.on = v,
            ));
        if !quiet.on {
            return vec![schedule];
        }
        let clock = self.settings.read(cx).get().clock;
        let hours: Vec<(&'static str, SharedString)> = crate::quiet_hours::HOURS
            .iter()
            .map(|value| {
                let minutes = value.parse().unwrap_or_default();
                (*value, SharedString::from(clock.format(minutes)))
            })
            .collect();
        let chosen = |minutes: u16| {
            crate::quiet_hours::HOURS
                .get(usize::from(minutes / 60))
                .copied()
                .unwrap_or("0")
        };
        let set = |write: fn(&mut Settings, u16)| {
            move |value: &str, this: &mut Self, cx: &mut Context<Self>| {
                let minutes = value.parse().unwrap_or_default();
                this.settings
                    .update(cx, |store, cx| store.update(cx, |s| write(s, minutes)));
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
                div()
                    .flex()
                    .items_center()
                    .gap(theme.space(2.))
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
            self.local_row(
                "preferences.quiet-hours.show-dnd",
                t!("prefs-quiet-hours-show-dnd"),
                t!("prefs-quiet-hours-show-dnd-detail"),
                quiet.show_dnd,
                |s, v| s.quiet_hours.show_dnd = v,
            )
            .rare(quiet.show_dnd),
        ]
    }

    /// Screen sharing's part in quiet time.
    fn sharing_rows(&self, cx: &App) -> [Row; 2] {
        let (settings, usual) = (self.settings.read(cx).get(), Settings::default());
        [
            self.local_row(
                "preferences.sharing-quiet",
                t!("prefs-sharing-quiet"),
                t!("prefs-sharing-quiet-detail"),
                settings.sharing_quiet,
                |s, v| s.sharing_quiet = v,
            )
            .rare(settings.sharing_quiet != usual.sharing_quiet),
            self.local_row(
                "preferences.sharing-hides-direct",
                t!("prefs-sharing-hides-direct"),
                t!("prefs-sharing-hides-direct-detail"),
                settings.sharing_hides_direct,
                |s, v| s.sharing_hides_direct = v,
            )
            .rare(settings.sharing_hides_direct != usual.sharing_hides_direct),
        ]
    }

    /// The week as toggles, from the day it starts, each pressed when that
    /// day is quiet all day (#1828).
    fn days_off(&self, quiet: crate::quiet_hours::QuietHours, cx: &App) -> impl IntoElement {
        use jiff::civil::Weekday;
        let theme = UiTheme::read(cx).clone();
        let first = crate::settings::WeekStart::current(cx).first_day();
        let mut day = match first {
            0 => Weekday::Sunday,
            6 => Weekday::Saturday,
            _ => Weekday::Monday,
        };
        let mut row = div().flex().flex_wrap().gap(theme.space(1.));
        for _ in 0..7 {
            let (id, short, long) = match day {
                Weekday::Monday => (
                    "preferences.quiet-hours.off.monday",
                    t!("prefs-day-short-monday"),
                    t!("pane-weekday-monday"),
                ),
                Weekday::Tuesday => (
                    "preferences.quiet-hours.off.tuesday",
                    t!("prefs-day-short-tuesday"),
                    t!("pane-weekday-tuesday"),
                ),
                Weekday::Wednesday => (
                    "preferences.quiet-hours.off.wednesday",
                    t!("prefs-day-short-wednesday"),
                    t!("pane-weekday-wednesday"),
                ),
                Weekday::Thursday => (
                    "preferences.quiet-hours.off.thursday",
                    t!("prefs-day-short-thursday"),
                    t!("pane-weekday-thursday"),
                ),
                Weekday::Friday => (
                    "preferences.quiet-hours.off.friday",
                    t!("prefs-day-short-friday"),
                    t!("pane-weekday-friday"),
                ),
                Weekday::Saturday => (
                    "preferences.quiet-hours.off.saturday",
                    t!("prefs-day-short-saturday"),
                    t!("pane-weekday-saturday"),
                ),
                Weekday::Sunday => (
                    "preferences.quiet-hours.off.sunday",
                    t!("prefs-day-short-sunday"),
                    t!("pane-weekday-sunday"),
                ),
            };
            let store = self.settings.clone();
            let this_day = day;
            row = row.child(
                crate::ui::toggle::Toggle::new(id)
                    .variant(crate::ui::toggle::ToggleVariant::Outline)
                    .size(crate::ui::toggle::ToggleSize::Sm)
                    .pressed(quiet.is_off(day))
                    .aria_label(long)
                    .on_change(move |&pressed, _, cx| {
                        store.update(cx, |store, cx| {
                            store.update(cx, |s| {
                                s.quiet_hours = s.quiet_hours.with_day_off(this_day, pressed)
                            })
                        })
                    })
                    .child(short),
            );
            day = day.next();
        }
        row
    }

    /// A row with a switch for a local setting.
    fn local_row(
        &self,
        id: &'static str,
        title: SharedString,
        detail: SharedString,
        checked: bool,
        write: fn(&mut Settings, bool),
    ) -> Row {
        let switch = SharedString::from(format!("{id}.switch"));
        Row::new(id, title.clone())
            .description(detail)
            .control(self.local_switch(switch, title, checked, write))
    }

    /// A switch for a local setting.
    fn local_switch(
        &self,
        id: impl Into<gpui_kit::ElementId>,
        label: SharedString,
        checked: bool,
        write: fn(&mut Settings, bool),
    ) -> Switch {
        let store = self.settings.clone();
        Switch::new(id)
            .checked(checked)
            .aria_label(label)
            .on_change(move |&next, _, cx| {
                store.update(cx, |store, cx| store.update(cx, |s| write(s, next)))
            })
    }

    fn general(
        &mut self,
        selects: &mut PageSelects,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Group> {
        // A browser tab has no login items, tray, download folder or
        // updater: the page loads the latest Matty each time.
        if cfg!(target_family = "wasm") {
            return vec![
                Group::new("preferences.updates", t!("prefs-updates")).row(
                    Row::new(
                        "preferences.version",
                        t!("prefs-version", version = crate::VERSION),
                    )
                    .description(t!("prefs-update-web")),
                ),
            ];
        }
        let settings = self.settings.read(cx).get().clone();
        let download_folder = settings
            .download_folder
            .clone()
            .or_else(dirs::download_dir)
            .map(|path| SharedString::from(path.display().to_string()))
            .unwrap_or_else(|| t!("prefs-download-folder-default"));
        let mut startup = Group::new("preferences.startup", t!("prefs-window")).row(
            Row::new("preferences.launch-at-login", t!("prefs-launch-at-login"))
                .description(t!("prefs-launch-at-login-detail"))
                .control(self.local_switch(
                    "preferences.launch-at-login.switch",
                    t!("prefs-launch-at-login"),
                    settings.launch_at_login,
                    |s, v| s.launch_at_login = v,
                )),
        );
        if settings.launch_at_login {
            startup = startup.row(
                Row::new("preferences.launch-minimized", t!("prefs-launch-minimized"))
                    .description(t!("prefs-launch-minimized-detail"))
                    .control(self.local_switch(
                        "preferences.launch-minimized.switch",
                        t!("prefs-launch-minimized"),
                        settings.launch_minimized,
                        |s, v| s.launch_minimized = v,
                    )),
            );
        }
        // macOS keeps Matty in the dock when its window closes, so only
        // Linux and Windows have a tray to keep it in.
        if !cfg!(target_os = "macos") {
            startup = startup.row(
                Row::new("preferences.close-to-tray", t!("prefs-close-to-tray"))
                    .description(t!("prefs-close-to-tray-detail"))
                    .control(self.local_switch(
                        "preferences.close-to-tray.switch",
                        t!("prefs-close-to-tray"),
                        settings.close_to_tray,
                        |s, v| s.close_to_tray = v,
                    )),
            );
        }
        let files = Group::new("preferences.files", t!("prefs-files")).row(
            Row::new("preferences.download-folder", t!("prefs-download-folder"))
                .description(download_folder)
                .control(
                    Button::new("preferences.download-folder.change")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .aria_label(t!("prefs-download-folder-change-label"))
                        .label(t!("prefs-download-folder-change"))
                        .on_click(cx.listener(|this, _, _, cx| this.choose_download_folder(cx))),
                ),
        );
        let status = self.updater.read(cx).status();
        let updates_itself = !matches!(status, crate::updater::UpdateStatus::Unsupported);
        let status_text = match status {
            crate::updater::UpdateStatus::Unsupported => t!("prefs-update-status-unsupported"),
            crate::updater::UpdateStatus::NotChecked if settings.check_updates_automatically => {
                t!("prefs-update-status-not-checked")
            }
            crate::updater::UpdateStatus::NotChecked => t!("prefs-update-status-manual"),
            crate::updater::UpdateStatus::Checking => t!("prefs-update-status-checking"),
            crate::updater::UpdateStatus::UpToDate { minutes } => {
                t!("prefs-update-status-up-to-date", minutes = minutes)
            }
            crate::updater::UpdateStatus::Failed => t!("prefs-update-status-failed"),
            crate::updater::UpdateStatus::Ready(version) => {
                t!("prefs-update-status-ready", version = version)
            }
        };
        let channel = selects.get(
            "preferences.update-channel",
            &[
                ("stable", t!("prefs-update-stable")),
                ("beta", t!("prefs-update-beta")),
            ],
            match settings.update_channel {
                UpdateChannel::Stable => "stable",
                UpdateChannel::Beta => "beta",
            },
            |value, this, cx| {
                let channel = match value {
                    "beta" => UpdateChannel::Beta,
                    _ => UpdateChannel::Stable,
                };
                this.settings.update(cx, |store, cx| {
                    store.update(cx, |s| s.update_channel = channel)
                });
            },
            window,
            cx,
        );
        let mut updates = Group::new("preferences.updates", t!("prefs-updates")).row(
            Row::new(
                "preferences.check-updates",
                t!("prefs-version", version = crate::VERSION),
            )
            .description(status_text)
            .control(
                Button::new("preferences.check-updates.button")
                    .variant(ButtonVariant::Outline)
                    .size(ButtonSize::Sm)
                    .aria_label(t!("prefs-check-updates"))
                    .label(t!("prefs-check-updates-button"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.updater
                            .update(cx, |updater, cx| updater.check_now(window, cx))
                    })),
            ),
        );
        if updates_itself {
            updates = updates.row(
                Row::new("preferences.auto-updates", t!("prefs-auto-updates"))
                    .description(t!("prefs-auto-updates-detail"))
                    .control(self.local_switch(
                        "preferences.auto-updates.switch",
                        t!("prefs-auto-updates"),
                        settings.check_updates_automatically,
                        |s, v| s.check_updates_automatically = v,
                    )),
            );
        }
        let updates = updates.row(
            Row::new("preferences.update-channel", t!("prefs-update-channel"))
                .description(match settings.update_channel {
                    UpdateChannel::Stable => t!("prefs-update-stable-hint"),
                    UpdateChannel::Beta => t!("prefs-update-beta-hint"),
                })
                .control(select(
                    &channel,
                    t!("prefs-update-channel"),
                    &self.theme_of(cx),
                )),
        );
        let blocked_by = matty_update::usage::opted_out_by_env();
        let privacy = Group::new("preferences.usage", t!("prefs-privacy"))
            .row(
                Row::new("preferences.usage-count", t!("prefs-usage-count"))
                    .description(match blocked_by {
                        Some(variable) => t!("prefs-usage-count-env", variable = variable),
                        None => t!("prefs-usage-count-detail"),
                    })
                    .control(
                        self.local_switch(
                            "preferences.usage-count.switch",
                            t!("prefs-usage-count"),
                            settings.usage_count && blocked_by.is_none(),
                            |s, v| s.usage_count = v,
                        )
                        .disabled(blocked_by.is_some()),
                    ),
            )
            .row(
                Row::new("preferences.usage-what", t!("prefs-usage-what"))
                    .description(t!("prefs-usage-what-detail"))
                    .control(
                        Button::new("preferences.usage-what.button")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .aria_label(t!("prefs-usage-what-label"))
                            .label(t!("prefs-usage-what-button"))
                            .on_click(|_, _, cx| cx.open_url(crate::usage::PRIVACY_URL)),
                    ),
            );
        vec![startup, files, updates, privacy]
    }

    fn theme_of(&self, cx: &App) -> UiTheme {
        UiTheme::read(cx).clone()
    }

    fn messages(
        &mut self,
        selects: &mut PageSelects,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Group> {
        let theme = UiTheme::read(cx).clone();
        let settings = self.settings.read(cx).get().clone();
        let display = selects.get(
            "preferences.display",
            &[
                ("standard", t!("prefs-display-standard")),
                ("compact", t!("prefs-display-compact")),
            ],
            match settings.display {
                MessageDisplay::Standard => "standard",
                MessageDisplay::Compact => "compact",
            },
            |value, this, cx| {
                let display = match value {
                    "compact" => MessageDisplay::Compact,
                    _ => MessageDisplay::Standard,
                };
                this.set_synced(
                    |s| s.display = display,
                    |s| display_preference(s.display),
                    cx,
                )
            },
            window,
            cx,
        );
        let view = cx.entity().downgrade();
        let clock = choices(
            "preferences.clock",
            t!("prefs-clock"),
            match settings.clock {
                ClockFormat::TwelveHour => "12",
                ClockFormat::TwentyFourHour => "24",
            },
            &[("12", t!("prefs-clock-12")), ("24", t!("prefs-clock-24"))],
            {
                let view = view.clone();
                move |value, cx| {
                    let clock = match value {
                        "12" => ClockFormat::TwelveHour,
                        _ => ClockFormat::TwentyFourHour,
                    };
                    view.update(cx, |this, cx| {
                        this.set_synced(|s| s.clock = clock, |s| clock_preference(s.clock), cx)
                    })
                    .ok();
                }
            },
        );
        let date_style = choices(
            "preferences.date-style",
            t!("prefs-date-style"),
            match settings.date_style {
                DateStyle::MonthFirst => "month",
                DateStyle::DayFirst => "day",
                DateStyle::Iso => "iso",
            },
            &[
                ("month", t!("prefs-date-style-month")),
                ("day", t!("prefs-date-style-day")),
                ("iso", t!("prefs-date-style-iso")),
            ],
            {
                let view = view.clone();
                move |value, cx| {
                    let style = match value {
                        "day" => DateStyle::DayFirst,
                        "iso" => DateStyle::Iso,
                        _ => DateStyle::MonthFirst,
                    };
                    view.update(cx, |this, cx| {
                        this.settings
                            .update(cx, |store, cx| store.update(cx, |s| s.date_style = style));
                        cx.notify();
                    })
                    .ok();
                }
            },
        );
        let week_start = choices(
            "preferences.week-start",
            t!("prefs-week-start"),
            match settings.week_start {
                WeekStart::System => "system",
                WeekStart::Monday => "monday",
                WeekStart::Sunday => "sunday",
            },
            &[
                ("system", t!("prefs-week-start-system")),
                ("monday", t!("prefs-week-start-monday")),
                ("sunday", t!("prefs-week-start-sunday")),
            ],
            {
                let view = view.clone();
                move |value, cx| {
                    let start = match value {
                        "monday" => WeekStart::Monday,
                        "sunday" => WeekStart::Sunday,
                        _ => WeekStart::System,
                    };
                    view.update(cx, |this, cx| {
                        this.settings
                            .update(cx, |store, cx| store.update(cx, |s| s.week_start = start));
                        cx.notify();
                    })
                    .ok();
                }
            },
        );
        let names_locked = crate::priority::Features::read(cx).names_locked;
        let names = selects.get(
            "preferences.names",
            &[
                ("nickname", t!("prefs-names-nickname")),
                ("full", t!("prefs-names-full")),
                ("username", t!("prefs-names-username")),
            ],
            match settings.name_format {
                NameFormat::NicknameFullName => "nickname",
                NameFormat::FullName => "full",
                NameFormat::Username => "username",
            },
            |value, this, cx| {
                let format = match value {
                    "full" => NameFormat::FullName,
                    "username" => NameFormat::Username,
                    _ => NameFormat::NicknameFullName,
                };
                this.account_chose_names = true;
                this.set_synced(
                    |s| s.name_format = format,
                    |s| name_format_preference(s.name_format),
                    cx,
                )
            },
            window,
            cx,
        );
        let show_previews = Switch::new("preferences.link-previews.switch")
            .checked(settings.link_previews)
            .aria_label(t!("prefs-link-previews"))
            .on_change({
                let view = view.clone();
                move |&next, _, cx| {
                    view.update(cx, |this, cx| {
                        this.set_synced(
                            |s| s.link_previews = next,
                            |s| link_previews_preference(s.link_previews),
                            cx,
                        )
                    })
                    .ok();
                }
            });
        let previews = Switch::new("preferences.collapse-previews.switch")
            .checked(settings.collapse_previews)
            .aria_label(t!("prefs-collapse-previews"))
            .on_change({
                let view = view.clone();
                move |&next, _, cx| {
                    view.update(cx, |this, cx| {
                        this.set_synced(
                            |s| s.collapse_previews = next,
                            |s| collapse_previews_preference(s.collapse_previews),
                            cx,
                        )
                    })
                    .ok();
                }
            });
        let join_leave = Switch::new("preferences.join-leave.switch")
            .checked(settings.join_leave)
            .aria_label(t!("prefs-join-leave"))
            .on_change({
                let view = view.clone();
                move |&next, _, cx| {
                    view.update(cx, |this, cx| {
                        this.set_synced(
                            |s| s.join_leave = next,
                            |s| join_leave_preference(s.join_leave),
                            cx,
                        )
                    })
                    .ok();
                }
            });
        let quick_reactions = Switch::new("preferences.quick-reactions.switch")
            .checked(settings.quick_reactions)
            .aria_label(t!("prefs-quick-reactions"))
            .on_change({
                let view = view.clone();
                move |&next, _, cx| {
                    view.update(cx, |this, cx| {
                        this.set_synced(
                            |s| s.quick_reactions = next,
                            |s| quick_reactions_preference(s.quick_reactions),
                            cx,
                        )
                    })
                    .ok();
                }
            });
        let colorize_names = Switch::new("preferences.colorize-names.switch")
            .checked(settings.colorize_names)
            .aria_label(t!("prefs-colorize-names"))
            .on_change({
                let view = view.clone();
                move |&next, _, cx| {
                    view.update(cx, |this, cx| {
                        this.set_synced(
                            |s| s.colorize_names = next,
                            |s| colorize_names_preference(s.colorize_names),
                            cx,
                        )
                    })
                    .ok();
                }
            });
        let formatting = Switch::new("preferences.formatting.switch")
            .checked(settings.formatting)
            .aria_label(t!("prefs-formatting"))
            .on_change({
                let view = view.clone();
                move |&next, _, cx| {
                    view.update(cx, |this, cx| {
                        this.set_synced(
                            |s| s.formatting = next,
                            |s| formatting_preference(s.formatting),
                            cx,
                        )
                    })
                    .ok();
                }
            });
        let emoticons = Switch::new("preferences.emoticons.switch")
            .checked(settings.emoticons)
            .aria_label(t!("prefs-emoticons"))
            .on_change({
                let view = view.clone();
                move |&next, _, cx| {
                    view.update(cx, |this, cx| {
                        this.set_synced(
                            |s| s.emoticons = next,
                            |s| emoticons_preference(s.emoticons),
                            cx,
                        )
                    })
                    .ok();
                }
            });
        let click_to_reply = Switch::new("preferences.click-to-reply.switch")
            .checked(settings.click_to_reply)
            .aria_label(t!("prefs-click-to-reply"))
            .on_change({
                let view = view.clone();
                move |&next, _, cx| {
                    view.update(cx, |this, cx| {
                        this.set_synced(
                            |s| s.click_to_reply = next,
                            |s| click_to_reply_preference(s.click_to_reply),
                            cx,
                        )
                    })
                    .ok();
                }
            });
        let avatar_status = Switch::new("preferences.avatar-status.switch")
            .checked(settings.avatar_status)
            .aria_label(t!("prefs-avatar-status"))
            .on_change({
                let view = view.clone();
                move |&next, _, cx| {
                    view.update(cx, |this, cx| {
                        this.set_synced(
                            |s| s.avatar_status = next,
                            |s| avatar_status_preference(s.avatar_status),
                            cx,
                        )
                    })
                    .ok();
                }
            });
        let open_at = selects.get(
            "preferences.open-at",
            &[
                ("left-off", t!("prefs-open-at-left-off")),
                ("newest", t!("prefs-open-at-newest")),
            ],
            if settings.open_at_newest {
                "newest"
            } else {
                "left-off"
            },
            |value, this, cx| {
                let newest = value == "newest";
                this.set_synced(
                    |s| s.open_at_newest = newest,
                    |s| open_at_newest_preference(s.open_at_newest),
                    cx,
                )
            },
            window,
            cx,
        );
        let width = selects.get(
            "preferences.width",
            &[
                ("full", t!("prefs-width-full")),
                ("centered", t!("prefs-width-centered")),
            ],
            if settings.centered {
                "centered"
            } else {
                "full"
            },
            |value, this, cx| {
                let centered = value == "centered";
                this.set_synced(
                    |s| s.centered = centered,
                    |s| centered_preference(s.centered),
                    cx,
                )
            },
            window,
            cx,
        );
        // What a setting is when nobody touched it, for "More options".
        let usual = Settings::default();
        let mut reading = Group::new("preferences.reading", t!("prefs-reading"))
            .synced()
            .row(
                Row::new("preferences.display", t!("prefs-display"))
                    .description(match settings.display {
                        MessageDisplay::Standard => t!("prefs-display-standard-hint"),
                        MessageDisplay::Compact => t!("prefs-display-compact-hint"),
                    })
                    .control(select(&display, t!("prefs-display"), &theme)),
            );
        if settings.display == MessageDisplay::Compact {
            reading = reading.row(
                Row::new("preferences.colorize-names", t!("prefs-colorize-names"))
                    .description(t!("prefs-colorize-names-detail"))
                    .control(colorize_names),
            );
        }
        let reading = reading
            .row(
                Row::new("preferences.width", t!("prefs-width"))
                    .description(t!("prefs-width-detail"))
                    .control(select(&width, t!("prefs-width"), &theme)),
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
                    .control(
                        div()
                            .flex_shrink_0()
                            .min_w(scaled(&theme, 160.))
                            .max_w(scaled(&theme, 220.))
                            .child(
                                Select::new(&names)
                                    .aria_label(t!("prefs-names-label"))
                                    .disabled(names_locked),
                            ),
                    ),
            )
            .row(
                Row::new("preferences.link-previews", t!("prefs-link-previews"))
                    .description(t!("prefs-link-previews-detail"))
                    .control(show_previews),
            )
            .row(
                Row::new(
                    "preferences.collapse-previews",
                    t!("prefs-collapse-previews"),
                )
                .description(t!("prefs-collapse-previews-detail"))
                .control(previews)
                .rare(settings.collapse_previews != usual.collapse_previews),
            )
            .row(
                Row::new("preferences.preview-muted", t!("prefs-preview-muted"))
                    .description(t!("prefs-preview-muted-detail"))
                    .stacked()
                    .control(site_tags(
                        "preferences.preview-muted",
                        &settings.preview_muted_sites,
                        self.settings.clone(),
                        |settings, site| settings.mute_previews(site, false),
                        &theme,
                    ))
                    .local()
                    .rare(!settings.preview_muted_sites.is_empty()),
            )
            .row(
                Row::new("preferences.formatting", t!("prefs-formatting"))
                    .description(t!("prefs-formatting-detail"))
                    .control(formatting)
                    .rare(settings.formatting != usual.formatting),
            )
            .row(
                Row::new("preferences.emoticons", t!("prefs-emoticons"))
                    .description(t!("prefs-emoticons-detail"))
                    .control(emoticons)
                    .rare(settings.emoticons != usual.emoticons),
            )
            .row(
                Row::new("preferences.avatar-status", t!("prefs-avatar-status"))
                    .description(t!("prefs-avatar-status-detail"))
                    .control(avatar_status)
                    .rare(settings.avatar_status != usual.avatar_status),
            )
            .row(
                self.local_row(
                    "preferences.show-positions",
                    t!("prefs-show-positions"),
                    t!("prefs-show-positions-detail"),
                    settings.show_positions,
                    |s, v| s.show_positions = v,
                )
                .local()
                .rare(settings.show_positions != usual.show_positions),
            )
            .row(
                self.local_row(
                    "preferences.tint-own",
                    t!("prefs-tint-own"),
                    t!("prefs-tint-own-detail"),
                    settings.tint_own,
                    |s, v| s.tint_own = v,
                )
                .local()
                .rare(settings.tint_own != usual.tint_own),
            )
            .row(
                Row::new("preferences.join-leave", t!("prefs-join-leave"))
                    .description(t!("prefs-join-leave-detail"))
                    .control(join_leave)
                    .rare(settings.join_leave != usual.join_leave),
            )
            .row(
                self.local_row(
                    "preferences.show-typing",
                    t!("prefs-show-typing"),
                    t!("prefs-show-typing-detail"),
                    settings.show_typing,
                    |s, v| s.show_typing = v,
                )
                .local()
                .rare(settings.show_typing != usual.show_typing),
            );
        let zone = self.zone_row(selects, window, cx);
        let dates = Group::new("preferences.dates", t!("prefs-dates"))
            .note(t!("prefs-this-computer"))
            .row(
                Row::new("preferences.clock", t!("prefs-clock"))
                    .control(clock)
                    .account(),
            )
            .row(
                Row::new("preferences.date-style", t!("prefs-date-style"))
                    .description(t!("prefs-date-style-detail"))
                    .control(date_style)
                    .rare(settings.changed(|s| s.date_style)),
            )
            .row(
                self.local_row(
                    "preferences.relative-times",
                    t!("prefs-relative-times"),
                    t!("prefs-relative-times-detail"),
                    settings.relative_times,
                    |s, v| s.relative_times = v,
                )
                .rare(settings.relative_times != usual.relative_times),
            )
            .row(
                Row::new("preferences.week-start", t!("prefs-week-start"))
                    .description(t!("prefs-week-start-detail"))
                    .control(week_start)
                    .rare(settings.week_start != usual.week_start),
            )
            .rows(zone.map(Row::account));
        let mut unread = Group::new("preferences.unread", t!("prefs-unread-threads"))
            .synced()
            .row(
                Row::new("preferences.open-at", t!("prefs-open-at"))
                    .description(t!("prefs-open-at-detail"))
                    .control(select(&open_at, t!("prefs-open-at"), &theme)),
            );
        let mut threads_on = false;
        if let Some((true, on)) = self.collapsed_threads {
            threads_on = on;
            let view = view.clone();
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
                        .on_change(move |&next, _, cx| {
                            view.update(cx, |this, cx| this.set_collapsed_threads(next, cx))
                                .ok();
                        }),
                ),
            );
        }
        unread = unread
            .row(
                Row::new("preferences.click-to-reply", t!("prefs-click-to-reply"))
                    .description(t!("prefs-click-to-reply-detail"))
                    .control(click_to_reply),
            )
            .row(
                self.local_row(
                    "preferences.read-at-bottom",
                    t!("prefs-read-at-bottom"),
                    t!("prefs-read-at-bottom-detail"),
                    settings.read_at_bottom,
                    |s, v| s.read_at_bottom = v,
                )
                .local()
                .rare(settings.read_at_bottom != usual.read_at_bottom),
            )
            .row(
                self.local_row(
                    "preferences.next-unread",
                    t!("prefs-next-unread"),
                    t!("prefs-next-unread-detail"),
                    settings.next_unread_link,
                    |s, v| s.next_unread_link = v,
                )
                .local()
                .rare(settings.next_unread_link != usual.next_unread_link),
            );
        if threads_on {
            unread = unread.row(
                self.local_row(
                    "preferences.auto-unfollow-quiet",
                    t!("prefs-auto-unfollow-quiet"),
                    t!(
                        "prefs-auto-unfollow-quiet-detail",
                        days = crate::threads::QUIET_DAYS
                    ),
                    settings.auto_unfollow_quiet,
                    |s, v| s.auto_unfollow_quiet = v,
                )
                .local()
                .rare(settings.auto_unfollow_quiet != usual.auto_unfollow_quiet),
            );
        }
        let toolbar = Group::new("preferences.hover-buttons", t!("prefs-hover-buttons"))
            .note(t!("prefs-this-computer"))
            .row(
                Row::new("preferences.quick-reactions", t!("prefs-quick-reactions"))
                    .description(t!("prefs-quick-reactions-detail"))
                    .control(quick_reactions)
                    .account(),
            )
            .rows(self.hover_button_rows(cx));
        let mod_enter = match Platform::current() {
            Platform::MacOs => t!("prefs-send-cmd-enter"),
            Platform::Other => t!("prefs-send-ctrl-enter"),
        };
        let send = selects.get(
            "preferences.send",
            &[
                ("enter", t!("prefs-send-enter")),
                ("mod-enter", mod_enter.clone()),
                ("code-blocks", t!("prefs-send-code-blocks")),
            ],
            match settings.send_on {
                SendKey::Enter => "enter",
                SendKey::ModEnter => "mod-enter",
                SendKey::CodeBlocks => "code-blocks",
            },
            |value, this, cx| {
                let send_on = match value {
                    "mod-enter" => SendKey::ModEnter,
                    "code-blocks" => SendKey::CodeBlocks,
                    _ => SendKey::Enter,
                };
                this.set_synced(
                    |s| s.send_on = send_on,
                    |s| send_key_preferences(s.send_on),
                    cx,
                )
            },
            window,
            cx,
        );
        let undo = selects.get(
            "preferences.undo-send",
            &[
                ("0", t!("prefs-undo-send-off")),
                ("5", t!("prefs-undo-send-seconds", seconds = 5)),
                ("10", t!("prefs-undo-send-seconds", seconds = 10)),
                ("20", t!("prefs-undo-send-seconds", seconds = 20)),
            ],
            match settings.undo_send {
                0 => "0",
                1..=5 => "5",
                6..=10 => "10",
                _ => "20",
            },
            |value, this, cx| {
                let seconds = value.parse().unwrap_or(0);
                this.settings
                    .update(cx, |store, cx| store.update(cx, |s| s.undo_send = seconds));
            },
            window,
            cx,
        );
        let undo_delete = selects.get(
            "preferences.undo-delete",
            &[
                ("0", t!("prefs-undo-send-off")),
                ("5", t!("prefs-undo-send-seconds", seconds = 5)),
                ("10", t!("prefs-undo-send-seconds", seconds = 10)),
            ],
            match settings.undo_delete {
                0 => "0",
                1..=5 => "5",
                _ => "10",
            },
            |value, this, cx| {
                let seconds = value.parse().unwrap_or(0);
                this.settings.update(cx, |store, cx| {
                    store.update(cx, |s| s.undo_delete = seconds)
                });
            },
            window,
            cx,
        );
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
                    .control(select(&send, t!("prefs-send"), &theme))
                    .account(),
            )
            .row(self.local_row(
                "preferences.format-bar",
                t!("prefs-format-bar"),
                t!("prefs-format-bar-detail"),
                !settings.hide_formatting,
                |s, v| s.hide_formatting = !v,
            ));
        // The web has no dictionary to check with.
        if !cfg!(target_arch = "wasm32") {
            writing = writing.row(self.local_row(
                "preferences.check-spelling",
                t!("prefs-check-spelling"),
                t!("prefs-check-spelling-detail"),
                settings.check_spelling,
                |s, v| s.check_spelling = v,
            ));
        }
        let writing = writing
            .row(
                Row::new("preferences.undo-send", t!("prefs-undo-send"))
                    .description(t!("prefs-undo-send-detail"))
                    .control(select(&undo, t!("prefs-undo-send"), &theme)),
            )
            .row(
                Row::new("preferences.undo-delete", t!("prefs-undo-delete"))
                    .description(t!("prefs-undo-delete-detail"))
                    .control(select(&undo_delete, t!("prefs-undo-delete"), &theme))
                    .rare(settings.undo_delete != usual.undo_delete),
            )
            .row(
                Row::new("preferences.sync-drafts", t!("prefs-sync-drafts"))
                    .description(t!("prefs-sync-drafts-detail"))
                    .control({
                        let view = view.clone();
                        Switch::new("preferences.sync-drafts.switch")
                            .checked(settings.sync_drafts)
                            .aria_label(t!("prefs-sync-drafts"))
                            .on_change(move |&next, _, cx| {
                                view.update(cx, |this, cx| {
                                    this.set_synced(
                                        |s| s.sync_drafts = next,
                                        |s| sync_drafts_preference(s.sync_drafts),
                                        cx,
                                    )
                                })
                                .ok();
                            })
                    })
                    .account()
                    .rare(settings.sync_drafts != usual.sync_drafts),
            )
            .rows(self.spelling_language_row(&settings, selects, window, cx))
            .rows(self.dictionary_row(&settings, cx))
            .row(
                self.local_row(
                    "preferences.clean-links",
                    t!("prefs-clean-links"),
                    t!("prefs-clean-links-detail"),
                    settings.clean_links,
                    |s, v| s.clean_links = v,
                )
                .rare(settings.clean_links != usual.clean_links),
            )
            .row(
                self.local_row(
                    "preferences.paste-code",
                    t!("prefs-paste-code"),
                    t!("prefs-paste-code-detail"),
                    settings.paste_code_blocks,
                    |s, v| s.paste_code_blocks = v,
                )
                .rare(settings.paste_code_blocks != usual.paste_code_blocks),
            )
            .row(
                Row::new("preferences.skin-tone", t!("prefs-skin-tone"))
                    .description(t!("prefs-skin-tone-detail"))
                    .control(skin_tones(settings.skin_tone, &theme))
                    .rare(settings.skin_tone != usual.skin_tone),
            );
        let checks = Group::new("preferences.checks", t!("prefs-checks"))
            .note(t!("prefs-this-computer"))
            .row(self.local_row(
                "preferences.attachment-check",
                t!("prefs-attachment-check"),
                t!("prefs-attachment-check-detail"),
                settings.attachment_check,
                |s, v| s.attachment_check = v,
            ))
            .row(self.local_row(
                "preferences.secret-check",
                t!("prefs-secret-check"),
                t!("prefs-secret-check-detail"),
                settings.secret_check,
                |s, v| s.secret_check = v,
            ))
            .row(self.local_row(
                "preferences.mention-check",
                t!("prefs-mention-check"),
                t!("prefs-mention-check-detail"),
                settings.mention_check,
                |s, v| s.mention_check = v,
            ))
            .row(
                self.local_row(
                    "preferences.duplicate-check",
                    t!("prefs-duplicate-check"),
                    t!("prefs-duplicate-check-detail"),
                    settings.duplicate_check,
                    |s, v| s.duplicate_check = v,
                )
                .rare(settings.duplicate_check != usual.duplicate_check),
            )
            .row(
                self.local_row(
                    "preferences.quiet-thread-check",
                    t!("prefs-quiet-thread-check"),
                    t!("prefs-quiet-thread-check-detail"),
                    settings.quiet_thread_check,
                    |s, v| s.quiet_thread_check = v,
                )
                .rare(settings.changed(|s| s.quiet_thread_check)),
            )
            .row(
                self.local_row(
                    "preferences.guard-outside",
                    t!("prefs-guard-outside"),
                    t!("prefs-guard-outside-detail"),
                    settings.guard_outside,
                    |s, v| s.guard_outside = v,
                )
                .rare(settings.guard_outside != usual.guard_outside),
            );
        let images = selects.get(
            "preferences.remote-images",
            &[
                ("always", t!("prefs-remote-images-always")),
                ("ask", t!("prefs-remote-images-ask")),
            ],
            match settings.load_remote_images {
                RemoteImages::Always => "always",
                RemoteImages::Ask => "ask",
            },
            |value, this, cx| {
                let choice = match value {
                    "ask" => RemoteImages::Ask,
                    _ => RemoteImages::Always,
                };
                this.settings.update(cx, |store, cx| {
                    store.update(cx, |s| s.load_remote_images = choice)
                });
            },
            window,
            cx,
        );
        let privacy = Group::new("preferences.privacy", t!("prefs-privacy"))
            .note(t!("prefs-this-computer"))
            .row(
                Row::new("preferences.remote-images", t!("prefs-remote-images"))
                    .description(match settings.load_remote_images {
                        RemoteImages::Always => t!("prefs-remote-images-always-hint"),
                        RemoteImages::Ask => t!("prefs-remote-images-ask-hint"),
                    })
                    .control(select(&images, t!("prefs-remote-images"), &theme)),
            )
            .rows((settings.load_remote_images == RemoteImages::Ask).then(|| {
                Row::new("preferences.image-sites", t!("prefs-image-sites"))
                    .description(t!("prefs-image-sites-detail"))
                    .stacked()
                    .control(site_tags(
                        "preferences.image-sites",
                        &settings.image_sites,
                        self.settings.clone(),
                        |settings, site| settings.trust_images(site, false),
                        &theme,
                    ))
            }))
            .row(self.local_row(
                "preferences.send-typing",
                t!("prefs-send-typing"),
                t!("prefs-send-typing-detail"),
                settings.send_typing,
                |s, v| s.send_typing = v,
            ))
            .rows(
                crate::priority::Features::read(cx)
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
        let view = cx.entity().downgrade();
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
                    .on_change(move |&next, _, cx| {
                        view.update(cx, |this, cx| {
                            if let Some(live) = this.live.as_mut() {
                                live.set_my_prop(
                                    "show_last_active",
                                    if next { "true" } else { "false" },
                                );
                            }
                            cx.notify();
                        })
                        .ok();
                    }),
            )
            .account()
    }

    /// What the user typed in for messages to use: their meeting link,
    /// their lists of people, and links for issue keys.
    fn links_group(&self, cx: &mut Context<Self>) -> Group {
        let settings = self.settings.read(cx).get();
        let (issue_link, rules) = (
            !settings.issue_link.is_empty(),
            !settings.link_rules.is_empty(),
        );
        let mut rows = self.link_rule_rows(cx).into_iter();
        Group::new("preferences.links", t!("prefs-links"))
            .note(t!("prefs-this-computer"))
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
        let label = t!("prefs-own-choices");
        let mut group = Vec::new();
        let ids = crate::right_pane::channels_with_own_choices(cx);
        if ids.is_empty() {
            return vec![
                Row::new("preferences.own-choices", label)
                    .description(t!("prefs-own-choices-none")),
            ];
        }
        let mut rows: Vec<(
            SharedString,
            String,
            Vec<crate::right_pane::OwnChoice>,
            bool,
        )> = ids
            .into_iter()
            .map(|id| {
                let (row, loaded) = self
                    .live
                    .as_ref()
                    .map_or((None, false), |live| live.row_on_any_team(&id));
                let here = row.is_some();
                let name = match row {
                    Some(row) => row.name.clone(),
                    None if loaded => t!("prefs-own-choices-gone"),
                    None => id.clone().into(),
                };
                let choices = crate::right_pane::own_choices(&id, cx);
                (name, id, choices, here)
            })
            .collect();
        rows.sort_by_key(|row| row.0.to_lowercase());
        let view = cx.entity().downgrade();
        for (name, id, choices, here) in rows {
            let summary: Vec<String> = choices
                .iter()
                .map(|choice| choice.label.to_string())
                .collect();
            let undos: Vec<_> = choices.into_iter().map(|choice| choice.undo).collect();
            let row_id: SharedString = format!("preferences.own-choices.{id}").into();
            let open_view = view.clone();
            let reset_view = view.clone();
            let channel: SharedString = id.clone().into();
            group.push(
                Row::new(row_id.clone(), name)
                    .also(label.clone())
                    .description(summary.join(" · "))
                    .control(
                        div()
                            .flex()
                            .items_center()
                            .gap(gpui_kit::px(6.))
                            .when(here, |buttons| {
                                buttons.child(
                                    Button::new(gpui_kit::ElementId::Name(
                                        format!("{row_id}.open").into(),
                                    ))
                                    .variant(ButtonVariant::Outline)
                                    .size(ButtonSize::Sm)
                                    .label(t!("prefs-own-choices-open"))
                                    .on_click(
                                        move |_, window, cx| {
                                            let channel = channel.clone();
                                            open_view
                                                .update(cx, |this, cx| {
                                                    this.open_in_focused_pane(channel, window, cx)
                                                })
                                                .ok();
                                        },
                                    ),
                                )
                            })
                            .child(
                                Button::new(gpui_kit::ElementId::Name(
                                    format!("{row_id}.reset").into(),
                                ))
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Sm)
                                .label(t!("prefs-own-choices-reset"))
                                .on_click(move |_, _, cx| {
                                    for undo in &undos {
                                        undo(cx);
                                    }
                                    reset_view.update(cx, |_, cx| cx.notify()).ok();
                                }),
                            ),
                    ),
            );
        }
        group
    }

    /// The people with choices of the user's own (#1887), each with what
    /// they are and Reset.
    fn people_choice_rows(&self, cx: &mut Context<Self>) -> Vec<Row> {
        let label = t!("prefs-people-choices");
        let mut group = Vec::new();
        let ids = crate::profile::people_with_own_choices(cx);
        if ids.is_empty() {
            return vec![
                Row::new("preferences.people-choices", label)
                    .description(t!("prefs-people-choices-none")),
            ];
        }
        let mut rows: Vec<(SharedString, String)> = ids
            .into_iter()
            .map(|id| {
                let name = self
                    .live
                    .as_ref()
                    .and_then(|live| live.profile_by_id(&id))
                    .map(|profile| {
                        if profile.username.is_empty() {
                            profile.display_name
                        } else {
                            format!("@{}", profile.username).into()
                        }
                    })
                    .unwrap_or_else(|| t!("prefs-hidden-someone"));
                (name, id)
            })
            .collect();
        rows.sort_by_key(|row| row.0.to_lowercase());
        let view = cx.entity().downgrade();
        for (name, id) in rows {
            let choices = crate::profile::person_choices(&id, cx);
            if choices.is_empty() {
                continue;
            }
            let summary: Vec<String> = choices
                .iter()
                .map(|choice| choice.label.to_string())
                .collect();
            let undos: Vec<_> = choices.into_iter().map(|choice| choice.undo).collect();
            let row_id: SharedString = format!("preferences.people-choices.{id}").into();
            let reset_view = view.clone();
            group.push(
                Row::new(row_id.clone(), name)
                    .also(label.clone())
                    .description(summary.join(" · "))
                    .control(
                        Button::new(gpui_kit::ElementId::Name(format!("{row_id}.reset").into()))
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .label(t!("prefs-own-choices-reset"))
                            .on_click(move |_, _, cx| {
                                for undo in &undos {
                                    undo(cx);
                                }
                                reset_view.update(cx, |_, cx| cx.notify()).ok();
                            }),
                    ),
            );
        }
        group
    }

    /// "My meeting link" (#1739): the room "Insert my meeting link" puts
    /// in a message.
    fn meeting_link_row(&self, cx: &mut Context<Self>) -> Row {
        let label = t!("prefs-meeting-link");
        let typed = self.meeting_link.read(cx).value().trim().to_string();
        let mut row = Row::new("preferences.meeting-link", label.clone())
            .description(t!("prefs-meeting-link-detail"))
            .stacked()
            .control(Input::new(&self.meeting_link).aria_label(label));
        if !typed.is_empty() && !crate::settings::is_web_link(&typed) {
            row = row.description(t!("prefs-meeting-link-invalid"));
        }
        row
    }

    /// "New issue link" (#1876): where "Open an issue" on a message goes.
    fn issue_link_row(&self, cx: &mut Context<Self>) -> Row {
        let label = t!("prefs-issue-link");
        let typed = self.issue_link.read(cx).value().trim().to_string();
        let mut row = Row::new("preferences.issue-link", label.clone())
            .description(t!("prefs-issue-link-detail"))
            .stacked()
            .control(Input::new(&self.issue_link).aria_label(label));
        if !typed.is_empty() && !crate::issue_link::usable(&typed) {
            row = row.description(t!("prefs-issue-link-invalid"));
        }
        row
    }

    /// Keeps the new-issue link typed in Settings when it can make an
    /// issue, or clears it when the field is empty (#1876).
    pub(super) fn save_issue_link(&mut self, cx: &mut Context<Self>) {
        let typed = self.issue_link.read(cx).value().trim().to_string();
        if !typed.is_empty() && !crate::issue_link::usable(&typed) {
            cx.notify();
            return;
        }
        self.settings.update(cx, |store, cx| {
            store.update(cx, |settings| settings.issue_link = typed)
        });
        cx.notify();
    }

    /// Keeps the meeting link typed in Settings when it is a web link, or
    /// clears it when the field is empty (#1739).
    pub(super) fn save_meeting_link(&mut self, cx: &mut Context<Self>) {
        let typed = self.meeting_link.read(cx).value().trim().to_string();
        if !typed.is_empty() && !crate::settings::is_web_link(&typed) {
            cx.notify();
            return;
        }
        self.settings.update(cx, |store, cx| {
            store.update(cx, |settings| settings.meeting_link = typed)
        });
        cx.notify();
    }

    /// The user's own mention lists (#1693), one per line, each with a
    /// way to remove it.
    fn mention_list_rows(&self, cx: &mut Context<Self>) -> Vec<Row> {
        let theme = UiTheme::read(cx).clone();
        let label = t!("prefs-mention-lists");
        let lists = self.settings.read(cx).get().mention_lists.clone();
        let labels: Vec<String> = lists
            .iter()
            .map(crate::settings::MentionList::label)
            .collect();
        let labels_text = labels.join("\n");
        let store = self.settings.clone();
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
                        store.update(cx, |store, cx| {
                            store.update(cx, |s| {
                                s.mention_lists.retain(|list| list.label() != removed)
                            })
                        });
                    },
                    &theme,
                )),
            Row::new(
                "preferences.mention-lists.share",
                t!("prefs-mention-lists-share"),
            )
            .description(t!("prefs-mention-lists-share-detail"))
            .control(
                div()
                    .flex()
                    .gap(theme.space(2.))
                    .children((!labels_text.is_empty()).then(|| {
                        Button::new("preferences.mention-lists.copy")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .label(t!("prefs-mention-lists-copy"))
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                                    labels_text.clone(),
                                ));
                                super::style_library::say(
                                    t!("prefs-mention-lists-copied"),
                                    false,
                                    cx,
                                );
                            })
                    }))
                    .child(
                        Button::new("preferences.mention-lists.paste")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .label(t!("prefs-mention-lists-paste"))
                            .on_click(cx.listener(|this, _, _, cx| this.paste_mention_lists(cx))),
                    ),
            )
            .rare(false),
        ]
    }

    /// "Paste lists" (#1799): the lists on the clipboard, one per line.
    /// A name already kept stays as it is.
    fn paste_mention_lists(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        let kept = self.settings.read(cx).get().mention_lists.clone();
        let Some(added) = crate::settings::MentionList::shared(&text, &kept) else {
            self.push_error(t!("prefs-mention-lists-invalid").to_string(), cx);
            return;
        };
        let count = added.len();
        if count > 0 {
            self.settings.update(cx, |store, cx| {
                store.update(cx, |s| s.mention_lists.extend(added))
            });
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
        let Some(list) = crate::settings::MentionList::parse(&typed) else {
            self.push_error(t!("prefs-mention-lists-invalid").to_string(), cx);
            return;
        };
        let lists = &self.settings.read(cx).get().mention_lists;
        let replaces = lists.iter().any(|kept| kept.name == list.name);
        if !replaces && lists.len() >= crate::settings::MENTION_LISTS_MAX {
            self.push_error(t!("prefs-mention-lists-full").to_string(), cx);
            return;
        }
        self.settings.update(cx, |store, cx| {
            store.update(cx, |s| {
                s.mention_lists.retain(|kept| kept.name != list.name);
                s.mention_lists.push(list);
            })
        });
        self.mention_lists
            .update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();
    }

    /// Which buttons a message's hover toolbar holds (#1663).
    fn hover_button_rows(&self, cx: &App) -> Vec<Row> {
        let buttons = self.settings.read(cx).get().hover_buttons;
        type Write = fn(&mut Settings, bool);
        let rows: [(&'static str, &'static str, SharedString, bool, Write); 6] = [
            (
                "preferences.hover-reply",
                "preferences.hover-reply.switch",
                t!("prefs-hover-reply"),
                buttons.reply,
                |s, v| s.hover_buttons.reply = v,
            ),
            (
                "preferences.hover-save",
                "preferences.hover-save.switch",
                t!("prefs-hover-save"),
                buttons.save,
                |s, v| s.hover_buttons.save = v,
            ),
            (
                "preferences.hover-forward",
                "preferences.hover-forward.switch",
                t!("prefs-hover-forward"),
                buttons.forward,
                |s, v| s.hover_buttons.forward = v,
            ),
            (
                "preferences.hover-copy-link",
                "preferences.hover-copy-link.switch",
                t!("prefs-hover-copy-link"),
                buttons.copy_link,
                |s, v| s.hover_buttons.copy_link = v,
            ),
            (
                "preferences.hover-mark-unread",
                "preferences.hover-mark-unread.switch",
                t!("prefs-hover-mark-unread"),
                buttons.mark_unread,
                |s, v| s.hover_buttons.mark_unread = v,
            ),
            (
                "preferences.hover-pin",
                "preferences.hover-pin.switch",
                t!("prefs-hover-pin"),
                buttons.pin,
                |s, v| s.hover_buttons.pin = v,
            ),
        ];
        let usual = crate::settings::HoverButtons::default();
        let usual = [
            usual.reply,
            usual.save,
            usual.forward,
            usual.copy_link,
            usual.mark_unread,
            usual.pin,
        ];
        rows.into_iter()
            .zip(usual)
            .map(|((row, switch, label, on, write), usual)| {
                Row::new(row, label.clone())
                    .control(self.local_switch(switch, label, on, write))
                    .rare(on != usual)
            })
            .collect()
    }

    /// Issue keys as links (#1507): the rules, each a tag, and a field to
    /// add one.
    fn link_rule_rows(&self, cx: &mut Context<Self>) -> Vec<Row> {
        let theme = UiTheme::read(cx).clone();
        let label = t!("prefs-link-rules");
        let rules = self.settings.read(cx).get().link_rules.clone();
        let labels: Vec<String> = rules.iter().map(crate::settings::LinkRule::label).collect();
        let store = self.settings.clone();
        let kept = Row::new("preferences.link-rules", label.clone())
            .description(t!("prefs-link-rules-detail"))
            .stacked()
            .control(keyword_editor(
                "preferences.link-rules",
                label,
                &self.link_rules,
                labels,
                move |removed, cx| {
                    store.update(cx, |store, cx| {
                        store.update(cx, |s| s.link_rules.retain(|rule| rule.label() != removed))
                    });
                },
                &theme,
            ));
        let text = rules
            .iter()
            .map(crate::settings::LinkRule::text)
            .collect::<Vec<_>>()
            .join("\n");
        let copy = (!rules.is_empty()).then(|| {
            Button::new("preferences.link-rules.copy")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Sm)
                .label(t!("prefs-link-rules-copy"))
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text.clone()));
                    super::style_library::say(t!("prefs-link-rules-copied"), false, cx);
                })
        });
        vec![
            kept,
            Row::new("preferences.link-rules.share", t!("prefs-link-rules-share"))
                .description(t!("prefs-link-rules-share-detail"))
                .control(
                    div().flex().gap(theme.space(2.)).children(copy).child(
                        Button::new("preferences.link-rules.paste")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .label(t!("prefs-link-rules-paste"))
                            .on_click(cx.listener(|this, _, _, cx| this.paste_link_rules(cx))),
                    ),
                ),
        ]
    }

    /// Category rules (#1682): each a tag, and a field to add one.
    fn category_rules_row(&self, cx: &mut Context<Self>) -> Row {
        let theme = UiTheme::read(cx).clone();
        let label = t!("prefs-category-rules");
        let rules = self.settings.read(cx).get().category_rules.clone();
        let labels: Vec<String> = rules
            .iter()
            .map(crate::settings::CategoryRule::label)
            .collect();
        let store = self.settings.clone();
        Row::new("preferences.category-rules", label.clone())
            .description(t!("prefs-category-rules-detail"))
            .stacked()
            .control(keyword_editor(
                "preferences.category-rules",
                label,
                &self.category_rules,
                labels,
                move |removed, cx| {
                    store.update(cx, |store, cx| {
                        store.update(cx, |s| {
                            s.category_rules.retain(|rule| rule.label() != removed)
                        })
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
        let Some(rule) = crate::settings::CategoryRule::parse(&typed) else {
            self.push_error(t!("prefs-category-rules-invalid").to_string(), cx);
            return;
        };
        let rules = &self.settings.read(cx).get().category_rules;
        let replaces = rules.iter().any(|kept| kept.prefix == rule.prefix);
        if !replaces && rules.len() >= crate::settings::CATEGORY_RULES_MAX {
            self.push_error(t!("prefs-category-rules-full").to_string(), cx);
            return;
        }
        self.settings.update(cx, |store, cx| {
            store.update(cx, |s| {
                s.category_rules.retain(|kept| kept.prefix != rule.prefix);
                s.category_rules.push(rule);
            })
        });
        self.category_rules
            .update(cx, |input, cx| input.set_value("", window, cx));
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
            self.link_rules
                .update(cx, |input, cx| input.set_value("", window, cx));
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
        let Some(added) = crate::settings::LinkRule::parse_many(typed) else {
            self.push_error(t!("prefs-link-rules-invalid").to_string(), cx);
            return false;
        };
        let rules = &self.settings.read(cx).get().link_rules;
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
        self.settings.update(cx, |store, cx| {
            store.update(cx, |s| {
                for rule in added {
                    // A prefix already set takes the new address.
                    s.link_rules.retain(|kept| kept.prefix != rule.prefix);
                    s.link_rules.push(rule);
                }
            })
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
            let store = self.settings.clone();
            let tag_id: SharedString = format!("preferences.dictionary.{word}").into();
            Tag::new(tag_id, SharedString::from(word.clone())).on_remove(move |_, _, cx| {
                let word = word.clone();
                store.update(cx, |store, cx| {
                    store.update(cx, |s| s.dictionary.retain(|kept| *kept != word))
                });
            })
        });
        Some(
            Row::new("preferences.dictionary", t!("prefs-dictionary"))
                .description(t!("prefs-dictionary-detail"))
                .stacked()
                .control(
                    div()
                        .w_full()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(theme.space(1.5))
                        .children(tags),
                )
                .rare(true),
        )
    }

    /// Which installed dictionary checks spelling, as the desktop app's
    /// spell checker languages: Linux and Windows, while checking is on
    /// and a dictionary is installed. macOS's checker follows the system.
    fn spelling_language_row(
        &mut self,
        settings: &Settings,
        selects: &mut PageSelects,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Row> {
        #[cfg(target_family = "wasm")]
        {
            let _ = (settings, selects, window, cx);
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
            let state = selects.get(
                "preferences.spelling-language",
                &options,
                value,
                |value, this, cx| {
                    let chosen = (value != "automatic").then(|| value.to_owned());
                    this.settings.update(cx, |store, cx| {
                        store.update(cx, |s| s.spelling_language = chosen)
                    });
                },
                window,
                cx,
            );
            let theme = UiTheme::read(cx).clone();
            Some(
                Row::new(
                    "preferences.spelling-language",
                    t!("prefs-spelling-language"),
                )
                .description(t!("prefs-spelling-language-detail"))
                .control(select(&state, t!("prefs-spelling-language"), &theme))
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
        let device = crate::profile::device_zone().unwrap_or_default();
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
            crate::profile::zones()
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
                let mut timezone = me.timezone.clone();
                if value == "automatic" {
                    timezone.insert("useAutomaticTimezone".into(), "true".into());
                    if let Some(device) = crate::profile::device_zone() {
                        timezone.insert("automaticTimezone".into(), device);
                    }
                } else {
                    timezone.insert("useAutomaticTimezone".into(), "false".into());
                    timezone.insert("manualTimezone".into(), value.to_string());
                }
                timezone.entry("automaticTimezone".into()).or_default();
                timezone.entry("manualTimezone".into()).or_default();
                live.send(matty_sync::Command::UpdateProfile {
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
        let local = self.settings.read(cx).get().clone();
        let usual = Settings::default();
        let dnd = self.dnd_row(cx).account().also(t!("prefs-status"));
        let dnd_reply = self
            .local_row(
                "preferences.dnd-reply",
                t!("prefs-dnd-reply"),
                t!("prefs-dnd-reply-detail"),
                local.dnd_reply,
                |s, v| s.dnd_reply = v,
            )
            .also(t!("prefs-dnd-reply-group"))
            .rare(local.dnd_reply != usual.dnd_reply);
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
                .row(dnd_reply);
            return vec![offline, quiet];
        };
        let user = matty_notify::UserPrefs::from_props(&self.username(cx), "", &props);
        let level = match user.desktop {
            matty_notify::Level::All => "all",
            matty_notify::Level::Mention => "mention",
            matty_notify::Level::None => "none",
        };
        let desktop = selects.get(
            "preferences.desktop",
            &[
                ("all", t!("prefs-desktop-all")),
                ("mention", t!("prefs-desktop-mention")),
                ("none", t!("prefs-desktop-none")),
            ],
            level,
            |value, this, cx| this.set_notify_prop("desktop", value, cx),
            window,
            cx,
        );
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
        let replies = selects.get(
            "preferences.replies",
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
            window,
            cx,
        );
        let view = cx.entity().downgrade();
        let on = |key: &str, default: bool| props.get(key).map_or(default, |v| v == "true");
        let switch = |id: &'static str,
                      label: SharedString,
                      checked: bool,
                      key: &'static str,
                      values: (&'static str, &'static str)| {
            let view = view.clone();
            Switch::new(id)
                .checked(checked)
                .aria_label(label)
                .on_change(move |&next, _, cx| {
                    let value = if next { values.0 } else { values.1 };
                    view.update(cx, |this, cx| this.set_notify_prop(key, value, cx))
                        .ok();
                })
        };
        let replies_row = if threads_on {
            Row::new("preferences.desktop-threads", t!("prefs-desktop-threads"))
                .description(t!("prefs-desktop-threads-detail"))
                .control(switch(
                    "preferences.desktop-threads.switch",
                    t!("prefs-desktop-threads"),
                    user.desktop_threads == matty_notify::Level::All,
                    "desktop_threads",
                    ("all", "mention"),
                ))
        } else {
            Row::new("preferences.replies", t!("prefs-replies"))
                .description(t!("prefs-replies-detail"))
                .control(select(&replies, t!("prefs-replies"), &theme))
        };
        let what = Group::new("preferences.desktop", t!("prefs-what-notifies"))
            .synced()
            .rows(self.browser_permission_row(cx))
            .row(
                Row::new("preferences.desktop", t!("prefs-desktop-label"))
                    .control(select(&desktop, t!("prefs-desktop-label"), &theme))
                    .also(t!("prefs-desktop")),
            )
            .row(replies_row)
            .row(
                self.local_row(
                    "preferences.reactions",
                    t!("prefs-reactions-label"),
                    t!("prefs-reactions-detail"),
                    local.reaction_notifications,
                    |s, v| s.reaction_notifications = v,
                )
                .also(t!("prefs-reactions"))
                .local(),
            )
            .row(
                self.local_row(
                    "preferences.quiet-bots",
                    t!("prefs-quiet-bots"),
                    t!("prefs-quiet-bots-detail"),
                    local.quiet_bots,
                    |s, v| s.quiet_bots = v,
                )
                .also(t!("prefs-quiet-bots-group"))
                .local(),
            )
            .row(self.test_notification_row(cx));
        let sound_row = Row::new("preferences.desktop-sound", t!("prefs-sound"))
            .description(t!("prefs-sound-detail"))
            .control(
                div()
                    .flex()
                    .items_center()
                    .gap(theme.space(3.))
                    .child(
                        div().w(scaled(&theme, metrics::FIELD_NARROW_WIDTH)).child(
                            Select::new(&sound)
                                .aria_label(t!("prefs-notification-sound"))
                                .disabled(!user.desktop_sound),
                        ),
                    )
                    .child(switch(
                        "preferences.desktop-sound.switch",
                        t!("prefs-sound"),
                        user.desktop_sound,
                        "desktop_sound",
                        ("true", "false"),
                    )),
            )
            .account();
        // Only where the system's notification rules still decide
        // (matty_notify::MATTERMOST_SOUNDS): not in the browser, which plays
        // its own chimes, nor on Windows.
        let own_sounds = matty_notify::MATTERMOST_SOUNDS.then(|| {
            let view = view.clone();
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
                    .on_change(move |&next, _, cx| {
                        view.update(cx, |this, cx| this.choose_sound_style(next, cx))
                            .ok();
                    }),
            )
            .rare(local.mattermost_sounds != usual.mattermost_sounds)
        });
        let first_name = self.account.read(cx).account().display_name.clone();
        let first_name = first_name
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_owned();
        let first_name_title: SharedString = if first_name.is_empty() {
            t!("prefs-first-name")
        } else {
            t!("prefs-first-name-named", name = first_name)
        };
        let mut mentions = Group::new("preferences.mentions", t!("prefs-words-people"))
            .synced()
            .row(self.keyword_row(matty_notify::KeywordList::Mention, &props, cx))
            .row(
                Row::new("preferences.first-name", first_name_title.clone())
                    .description(t!("prefs-first-name-detail"))
                    .control(switch(
                        "preferences.first-name.switch",
                        first_name_title,
                        on("first_name", false),
                        "first_name",
                        ("true", "false"),
                    )),
            )
            .row(
                Row::new("preferences.channel-wide", t!("prefs-channel-wide"))
                    .description(t!("prefs-channel-wide-detail"))
                    .control(switch(
                        "preferences.channel-wide.switch",
                        t!("prefs-channel-wide"),
                        on("channel", true),
                        "channel",
                        ("true", "false"),
                    )),
            )
            .row(
                Row::new(
                    "preferences.channel-wide-follow",
                    t!("prefs-channel-wide-follow"),
                )
                .description(t!("prefs-channel-wide-follow-detail"))
                .control(switch(
                    "preferences.channel-wide-follow.switch",
                    t!("prefs-channel-wide-follow"),
                    on("channel_mention_auto_follow_threads", true),
                    "channel_mention_auto_follow_threads",
                    ("true", "false"),
                ))
                .rare(!on("channel_mention_auto_follow_threads", true)),
            );
        if self.highlight_keys {
            let list = matty_notify::KeywordList::Highlight;
            let any = !matty_notify::mention::keywords(&self.username(cx), &props, list).is_empty();
            mentions = mentions.row(
                self.keyword_row(list, &props, cx)
                    .also(t!("prefs-highlights"))
                    .rare(any),
            );
        }
        let synced = crate::hidden_users::editable(cx);
        if synced {
            mentions = mentions.rows(self.muted_words_rows(selects, window, cx));
        }
        mentions = mentions.rows(self.hidden_rows(synced, cx));
        let features = cx
            .try_global::<crate::priority::Features>()
            .copied()
            .unwrap_or_default();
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
        let sound_select = |state: &Entity<crate::ui::select::SelectState>, label: SharedString| {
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
                self.local_row(
                    "preferences.notification-text",
                    t!("prefs-notification-text"),
                    t!("prefs-notification-text-detail"),
                    local.notification_text,
                    |s, v| s.notification_text = v,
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
                self.local_row(
                    "preferences.attention",
                    label,
                    detail,
                    local.get_attention,
                    |s, v| s.get_attention = v,
                )
                .also(t!("prefs-attention"))
                .rare(local.get_attention != usual.get_attention),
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
                .row(
                    self.local_row(
                        "preferences.unread-badge",
                        label,
                        t!("prefs-unread-badge-detail"),
                        local.unread_badge,
                        |s, v| s.unread_badge = v,
                    )
                    .also(t!("prefs-badge"))
                    .rare(local.unread_badge != usual.unread_badge),
                )
                .row(
                    self.local_row(
                        "preferences.badge-muted-wide",
                        t!("prefs-badge-muted-wide"),
                        t!("prefs-badge-muted-wide-detail"),
                        local.badge_muted_channel_wide,
                        |s, v| s.badge_muted_channel_wide = v,
                    )
                    .also(t!("prefs-badge"))
                    .rare(local.badge_muted_channel_wide != usual.badge_muted_channel_wide),
                );
        }
        let mut quiet = Group::new("preferences.quiet-time", t!("prefs-quiet-time"))
            .note(t!("prefs-this-computer"))
            .row(dnd)
            .rows(self.quiet_hours_rows(selects, window, cx))
            .row(dnd_reply);
        if features.automatic_replies {
            let active = on("auto_responder_active", false);
            let view = view.clone();
            quiet = quiet
                .row(
                    Row::new("preferences.auto-reply", t!("prefs-auto-reply-label"))
                        .description(t!("prefs-auto-reply-detail"))
                        .control(
                            Switch::new("preferences.auto-reply.switch")
                                .checked(active)
                                .aria_label(t!("prefs-auto-reply-label"))
                                .on_change(move |&next, _, cx| {
                                    view.update(cx, |this, cx| this.set_auto_reply(next, cx))
                                        .ok();
                                }),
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
        let quiet = quiet.rows(self.sharing_rows(cx));
        // Phone and email: the server decides whether it sends either.
        let mut away = Group::new("preferences.push", t!("prefs-phone-email")).synced();
        let mut away_rare = Vec::new();
        if features.push {
            let push = selects.get(
                "preferences.push",
                &[
                    ("all", t!("prefs-desktop-all")),
                    ("mention", t!("prefs-desktop-mention")),
                    ("none", t!("prefs-desktop-none")),
                ],
                props.get("push").map_or("mention", String::as_str),
                |value, this, cx| this.set_notify_prop("push", value, cx),
                window,
                cx,
            );
            let push_status = selects.get(
                "preferences.push-status",
                &[
                    ("online", t!("prefs-push-online")),
                    ("away", t!("prefs-push-away")),
                    ("offline", t!("prefs-push-offline")),
                ],
                props.get("push_status").map_or("away", String::as_str),
                |value, this, cx| this.set_notify_prop("push_status", value, cx),
                window,
                cx,
            );
            away = away.row(
                Row::new("preferences.push", t!("prefs-push-label"))
                    .control(select(&push, t!("prefs-push-label"), &theme))
                    .also(t!("prefs-push")),
            );
            if threads_on {
                let all = props.get("push_threads").is_none_or(|v| v == "all");
                away_rare.push(
                    Row::new("preferences.push-threads", t!("prefs-push-threads"))
                        .description(t!("prefs-desktop-threads-detail"))
                        .control(switch(
                            "preferences.push-threads.switch",
                            t!("prefs-push-threads"),
                            all,
                            "push_threads",
                            ("all", "mention"),
                        ))
                        .also(t!("prefs-push"))
                        .rare(!all),
                );
            }
            away_rare.push(
                Row::new("preferences.push-status", t!("prefs-push-status"))
                    .description(t!("prefs-push-status-detail"))
                    .control(select(&push_status, t!("prefs-push-status"), &theme))
                    .also(t!("prefs-push"))
                    .rare(push_status_changed(&props)),
            );
        }
        if features.email {
            away = away.row(
                Row::new("preferences.email", t!("prefs-email-label"))
                    .description(t!("prefs-email-detail"))
                    .control(switch(
                        "preferences.email.switch",
                        t!("prefs-email-label"),
                        on("email", true),
                        "email",
                        ("true", "false"),
                    ))
                    .also(t!("prefs-email")),
            );
            if threads_on && on("email", true) {
                let all = props.get("email_threads").is_none_or(|v| v == "all");
                away_rare.push(
                    Row::new("preferences.email-threads", t!("prefs-email-threads"))
                        .description(t!("prefs-desktop-threads-detail"))
                        .control(switch(
                            "preferences.email-threads.switch",
                            t!("prefs-email-threads"),
                            all,
                            "email_threads",
                            ("all", "mention"),
                        ))
                        .also(t!("prefs-email"))
                        .rare(!all),
                );
            }
            if features.email_batching && on("email", true) {
                let interval = self.settings.read(cx).get().email_interval;
                let how_often = selects.get(
                    "preferences.email-interval",
                    &[
                        ("30", t!("prefs-email-immediately")),
                        ("900", t!("prefs-email-fifteen")),
                        ("3600", t!("prefs-email-hourly")),
                    ],
                    match interval {
                        900 => "900",
                        3600 => "3600",
                        _ => "30",
                    },
                    |value, this, cx| {
                        let seconds = value.parse().unwrap_or(30);
                        this.set_synced(
                            |s| s.email_interval = seconds,
                            |s| email_interval_preference(s.email_interval),
                            cx,
                        )
                    },
                    window,
                    cx,
                );
                away_rare.push(
                    Row::new("preferences.email-interval", t!("prefs-email-interval"))
                        .description(t!("prefs-email-interval-detail"))
                        .control(select(&how_often, t!("prefs-email-interval"), &theme))
                        .also(t!("prefs-email"))
                        .rare(interval != usual.email_interval),
                );
            }
        }
        let away = away.rows(away_rare);
        let mut groups = vec![what, mentions, sounds, quiet];
        if !away.rows.is_empty() {
            groups.push(away);
        }
        groups.push(self.reply_reminders_group(selects, window, cx));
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
            Button::new("preferences.test-notification.button")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Sm)
                .disabled(sent)
                .label(t!("prefs-test-notification-send"))
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(live) = &this.live {
                        live.send(matty_sync::Command::SendTestNotification);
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
            matty_notify::Permission::Allowed => return None,
            matty_notify::Permission::Blocked => Row::new(
                "preferences.browser-permission",
                t!("prefs-browser-blocked"),
            )
            .description(t!("prefs-browser-blocked-detail")),
            matty_notify::Permission::NotAsked => {
                Row::new("preferences.browser-permission", t!("prefs-browser-off"))
                    .description(t!("prefs-browser-off-detail"))
                    .control(
                        Button::new("preferences.browser-permission.button")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .label(t!("prefs-browser-allow"))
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
        let now = crate::clock::now();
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
        list: matty_notify::KeywordList,
        props: &std::collections::HashMap<String, String>,
        cx: &mut Context<Self>,
    ) -> Row {
        let theme = UiTheme::read(cx).clone();
        let keywords = matty_notify::mention::keywords(&self.username(cx), props, list);
        let (id, label, description, input) = match list {
            matty_notify::KeywordList::Mention => (
                "preferences.keywords",
                t!("prefs-keywords"),
                t!("prefs-keywords-detail"),
                &self.keywords,
            ),
            matty_notify::KeywordList::Highlight => (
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

    fn advanced(
        &mut self,
        selects: &mut PageSelects,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Group> {
        let theme = UiTheme::read(cx).clone();
        let settings = self.settings.read(cx).get().clone();
        let level = selects.get(
            "preferences.log-detail",
            &super::LOG_LEVELS.map(|(_, value, label)| (value, SharedString::from(label))),
            super::LOG_LEVELS
                .iter()
                .find(|(level, _, _)| *level == settings.log_level)
                .map_or("info", |(_, value, _)| *value),
            |value, this, cx| {
                if let Some((level, _, _)) = super::LOG_LEVELS.iter().find(|(_, v, _)| *v == value)
                {
                    let level = *level;
                    this.settings
                        .update(cx, |store, cx| store.update(cx, |s| s.log_level = level));
                }
            },
            window,
            cx,
        );
        let logs = Group::new("preferences.logs", t!("prefs-logs"))
            .row(
                Row::new("preferences.log-detail", t!("prefs-log-detail"))
                    .description(t!("prefs-log-detail-hint"))
                    .control(select(&level, t!("prefs-log-detail"), &theme)),
            )
            .row(
                Row::new("preferences.open-logs", t!("prefs-logs"))
                    .description(t!("prefs-logs-detail"))
                    .control(
                        Button::new("preferences.open-logs.button")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .aria_label(t!("prefs-open-logs-label"))
                            .label(t!("prefs-open-logs"))
                            .on_click(|_, _, cx| {
                                if let Some(dir) = crate::logging::default_dir() {
                                    let _ = std::fs::create_dir_all(&dir);
                                    cx.open_with_system(&dir);
                                }
                            }),
                    ),
            );
        let sizes: Vec<(&'static str, SharedString)> = CACHE_SIZES
            .iter()
            .map(|mb| (cache_value(*mb), cache_label(*mb)))
            .collect();
        let current = CACHE_SIZES
            .iter()
            .min_by_key(|mb| mb.abs_diff(settings.cache_size_mb))
            .copied()
            .unwrap_or(500);
        let cache = selects.get(
            "preferences.cache-size",
            &sizes,
            cache_value(current),
            |value, this, cx| {
                if let Ok(mb) = value.parse::<u32>() {
                    this.settings
                        .update(cx, |store, cx| store.update(cx, |s| s.cache_size_mb = mb));
                }
            },
            window,
            cx,
        );
        let clear = selects.clear_cache.clone();
        let reset_all = selects.reset_all.clone();
        let storage = Group::new("preferences.storage", t!("prefs-storage"))
            .row(
                Row::new("preferences.cache-size", t!("prefs-cache-size"))
                    .description(t!("prefs-cache-size-detail"))
                    .control(select(&cache, t!("prefs-cache-size"), &theme)),
            )
            .row(
                Row::new("preferences.clear-cache", t!("prefs-clear-cache"))
                    .description(t!("prefs-clear-cache-detail"))
                    .control(
                        Button::new("preferences.clear-cache.button")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .label(t!("prefs-clear-cache-button"))
                            .on_click(move |_, window, cx| clear.open(window, cx)),
                    ),
            );
        let reset = Group::new("preferences.reset", t!("prefs-reset"))
            .row(
                Row::new("preferences.reset-appearance", t!("prefs-reset-appearance"))
                    .description(t!("prefs-reset-appearance-detail"))
                    .control(
                        Button::new("preferences.reset-appearance.button")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .label(t!("prefs-reset-button"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                // At once, with Undo (#2145).
                                let before = this.settings.read(cx).get().clone();
                                this.settings
                                    .update(cx, |store, cx| store.update(cx, reset_appearance));
                                let settings = this.settings.downgrade();
                                super::style_library::say_with_undo(
                                    t!("prefs-reset-appearance-done"),
                                    move |cx| {
                                        let before = before.clone();
                                        settings
                                            .update(cx, |store, cx| {
                                                store.update(cx, |settings| {
                                                    restore_appearance(settings, &before)
                                                })
                                            })
                                            .ok();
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
                        Button::new("preferences.reset-all.button")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .label(t!("prefs-reset-all-button"))
                            .on_click(move |_, window, cx| reset_all.open(window, cx)),
                    ),
            );
        let mut groups = vec![logs, storage];
        // A browser has no files to save to here.
        if !cfg!(target_family = "wasm") {
            let (save_store, open_store) = (self.settings.clone(), self.settings.clone());
            groups.push(
                Group::new("preferences.transfer", t!("prefs-transfer")).row(
                    Row::new("preferences.transfer", t!("prefs-transfer-row"))
                        .description(t!("prefs-transfer-detail"))
                        .control(
                            div()
                                .flex()
                                .gap(theme.space(2.))
                                .child(
                                    Button::new("preferences.transfer.save")
                                        .variant(ButtonVariant::Outline)
                                        .size(ButtonSize::Sm)
                                        .label(t!("prefs-transfer-save"))
                                        .on_click(move |_, _, cx| {
                                            super::style_library::save_settings_file(
                                                &save_store,
                                                cx,
                                            )
                                        }),
                                )
                                .child(
                                    Button::new("preferences.transfer.open")
                                        .variant(ButtonVariant::Outline)
                                        .size(ButtonSize::Sm)
                                        .label(t!("prefs-transfer-open"))
                                        .on_click(move |_, _, cx| {
                                            super::style_library::open_settings_file(
                                                &open_store,
                                                cx,
                                            )
                                        }),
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
        let clear_popup = confirm_popup(
            "preferences.clear-cache.dialog",
            t!("prefs-clear-cache-confirm-title"),
            t!("prefs-clear-cache-confirm-detail"),
            t!("prefs-clear-cache-confirm"),
            cx,
        );
        let reset_popup = confirm_popup(
            "preferences.reset-all.dialog",
            t!("prefs-reset-all-confirm-title"),
            t!("prefs-reset-all-confirm-detail"),
            t!("prefs-reset-all-confirm"),
            cx,
        );
        let view = cx.entity().downgrade();
        let clear = alert_dialog(
            "preferences.clear-cache.dialog",
            &selects.clear_cache,
            clear_popup,
            window,
            cx,
        )
        .on_ok({
            let view = view.clone();
            move |_, _, cx| {
                view.update(cx, |this, _| {
                    if let Some(live) = &this.live {
                        live.send(matty_sync::Command::ClearMedia);
                    }
                })
                .ok();
                true
            }
        });
        let reset = alert_dialog(
            "preferences.reset-all.dialog",
            &selects.reset_all,
            reset_popup,
            window,
            cx,
        )
        .on_ok(move |_, _, cx| {
            view.update(cx, |this, cx| {
                this.settings
                    .update(cx, |store, cx| store.update(cx, reset_all_local))
            })
            .ok();
            true
        });
        let server = selects
            .server_action
            .get()
            .and_then(|index| self.teams_model.read(cx).servers().get(index).cloned())
            .map(|server| server.name.to_string())
            .unwrap_or_default();
        let server_title = server.clone();
        let remove_popup = confirm_popup(
            "preferences.remove-server.dialog",
            t!("prefs-remove-title", server = server.clone()),
            t!("prefs-remove-detail"),
            t!("prefs-remove"),
            cx,
        );
        let sign_out_popup = confirm_popup(
            "preferences.sign-out.dialog",
            t!("prefs-sign-out-title", server = server),
            t!("prefs-sign-out-detail"),
            t!("prefs-sign-out"),
            cx,
        );
        let chosen = selects.server_action.clone();
        let remove = alert_dialog(
            "preferences.remove-server.dialog",
            &selects.remove_server,
            remove_popup,
            window,
            cx,
        )
        .on_ok({
            let main = cx.entity().downgrade();
            let chosen = chosen.clone();
            move |_, _, cx| {
                if let Some(index) = chosen.take() {
                    main.update(cx, |this, cx| {
                        this.in_main_window(cx, move |this, window, cx| {
                            this.remove_server(index, window, cx)
                        })
                    })
                    .ok();
                }
                true
            }
        });
        let sign_out = alert_dialog(
            "preferences.sign-out.dialog",
            &selects.sign_out,
            sign_out_popup,
            window,
            cx,
        )
        .on_ok({
            let main = cx.entity().downgrade();
            move |_, _, cx| {
                chosen.take();
                main.update(cx, |this, cx| {
                    this.in_main_window(cx, |this, window, cx| this.sign_out(window, cx))
                })
                .ok();
                true
            }
        });
        let team_name = selects
            .team_action
            .borrow()
            .as_ref()
            .map(|(_, name)| name.to_string())
            .unwrap_or_default();
        let leave_popup = confirm_popup(
            "preferences.leave-team.dialog",
            t!("teams-leave-title", team = team_name),
            t!("teams-leave-detail"),
            t!("teams-leave-confirm"),
            cx,
        );
        let leave_team = alert_dialog(
            "preferences.leave-team.dialog",
            &selects.leave_team,
            leave_popup,
            window,
            cx,
        )
        .on_ok({
            let main = cx.entity().downgrade();
            let chosen = selects.team_action.clone();
            move |_, _, cx| {
                if let Some((team, _)) = chosen.borrow_mut().take() {
                    main.update(cx, |this, cx| {
                        this.in_main_window(cx, move |this, window, cx| {
                            this.leave_team(team, window, cx)
                        })
                    })
                    .ok();
                }
                true
            }
        });
        let rename_server = self.rename_server_dialog(selects, server_title, window, cx);
        let style_name = selects.style_target.borrow().clone().unwrap_or_default();
        let delete_popup = confirm_popup(
            "preferences.delete-style.dialog",
            t!("prefs-style-delete-title", name = style_name.clone()),
            t!("prefs-style-delete-detail"),
            t!("prefs-style-delete-confirm"),
            cx,
        );
        let store = self.settings.clone();
        let target = selects.style_target.clone();
        let delete_style = alert_dialog(
            "preferences.delete-style.dialog",
            &selects.delete_style,
            delete_popup,
            window,
            cx,
        )
        .on_ok({
            let store = store.clone();
            let target = target.clone();
            move |_, _, cx| {
                if let Some(name) = target.borrow_mut().take() {
                    super::style_library::delete(&store, &name, cx);
                }
                true
            }
        });
        if selects.rename_input.is_none() {
            let input = cx.new(|cx| InputState::new(window, cx));
            let (store, target, dialog) = (
                self.settings.clone(),
                selects.style_target.clone(),
                selects.rename_style.clone(),
            );
            // Enter renames, as the Rename button does.
            let subscription = cx.subscribe_in(
                &input,
                window,
                move |_, input: &Entity<InputState>, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        let to = input.read(cx).value().to_string();
                        if let Some(from) = target.borrow_mut().take() {
                            super::style_library::rename(&store, &from, &to, cx);
                        }
                        dialog.close(window, cx);
                    }
                },
            );
            selects.rename_input = Some((input, subscription));
        }
        let input = selects
            .rename_input
            .as_ref()
            .map(|(input, _)| input.clone())
            .expect("made above"); // i18n-ignore
        let theme = UiTheme::read(cx).clone();
        let rename_popup = dialog_popup(
            "preferences.rename-style.popup",
            t!("prefs-style-rename-title"),
            cx,
        )
        .child(
            dialog_title("preferences.rename-style.title", cx)
                .child(t!("prefs-style-rename-title")),
        )
        .child(Input::new(&input).aria_label(t!("prefs-styles-name")))
        .child(
            div()
                .flex()
                .justify_end()
                .gap(theme.space(2.))
                .pt(theme.space(2.))
                .child(
                    alert_dialog_cancel("preferences.rename-style.cancel")
                        .variant(ButtonVariant::Outline)
                        .label(t!("prefs-cancel")),
                )
                .child(
                    alert_dialog_action("preferences.rename-style.confirm")
                        .label(t!("prefs-style-rename-confirm")),
                ),
        );
        // The field starts with the name, once per opening.
        if !selects.rename_style.is_open() {
            selects.rename_for = None;
        } else if selects.rename_for.as_deref() != Some(style_name.as_str()) {
            selects.rename_for = Some(style_name.clone());
            input.update(cx, |input, cx| {
                input.set_value(style_name.clone(), window, cx)
            });
            // Once the dialog has drawn and taken focus for itself.
            let focus = gpui_kit::Focusable::focus_handle(input.read(cx), cx);
            window.on_next_frame(move |window, cx| window.focus(&focus, cx));
        }
        let rename_style = alert_dialog(
            "preferences.rename-style.dialog",
            &selects.rename_style,
            rename_popup,
            window,
            cx,
        )
        .on_ok(move |_, _, cx| {
            let to = input.read(cx).value().to_string();
            if let Some(from) = target.borrow_mut().take() {
                super::style_library::rename(&store, &from, &to, cx);
            }
            true
        });
        div()
            .child(clear)
            .child(reset)
            .child(remove)
            .child(sign_out)
            .child(leave_team)
            .child(delete_style)
            .child(rename_style)
            .child(rename_server)
            .into_any_element()
    }

    /// "Rename {server}": a name field filled with the server's name each
    /// time it opens; Enter or Rename saves it, an empty one goes back to
    /// the server's own name.
    fn rename_server_dialog(
        &mut self,
        selects: &mut PageSelects,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let chosen = selects.server_action.clone();
        let main = cx.entity().downgrade();
        let save = move |name: String, cx: &mut App| {
            if let Some(index) = chosen.take() {
                main.update(cx, |this, cx| this.rename_server(index, &name, cx))
                    .ok();
            }
        };
        if selects.server_name_input.is_none() {
            let input = cx.new(|cx| InputState::new(window, cx));
            let (chosen, dialog) = (selects.server_action.clone(), selects.rename_server.clone());
            // Enter renames, as the Rename button does. This runs inside
            // the main window's own update, so it renames through `this`.
            let subscription = cx.subscribe_in(
                &input,
                window,
                move |this, input: &Entity<InputState>, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        if let Some(index) = chosen.take() {
                            let name = input.read(cx).value().to_string();
                            this.rename_server(index, &name, cx);
                        }
                        dialog.close(window, cx);
                    }
                },
            );
            selects.server_name_input = Some((input, subscription));
        }
        let Some(input) = selects
            .server_name_input
            .as_ref()
            .map(|(input, _)| input.clone())
        else {
            return div().into_any_element();
        };
        let theme = UiTheme::read(cx).clone();
        let title = t!("prefs-server-rename-title", server = server.clone());
        let popup = dialog_popup("preferences.rename-server.popup", title.clone(), cx)
            .child(dialog_title("preferences.rename-server.title", cx).child(title))
            .child(
                dialog_description("preferences.rename-server.description", cx)
                    .child(t!("prefs-server-rename-detail")),
            )
            .child(Input::new(&input).aria_label(t!("prefs-server-rename-label")))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(theme.space(2.))
                    .pt(theme.space(2.))
                    .child(
                        alert_dialog_cancel("preferences.rename-server.cancel")
                            .variant(ButtonVariant::Outline)
                            .label(t!("prefs-cancel")),
                    )
                    .child(
                        alert_dialog_action("preferences.rename-server.confirm")
                            .label(t!("prefs-server-rename-confirm")),
                    ),
            );
        // The field starts with the name, once per opening.
        let index = selects.server_action.get();
        if !selects.rename_server.is_open() {
            selects.server_name_for = None;
        } else if selects.server_name_for != index {
            selects.server_name_for = index;
            input.update(cx, |input, cx| input.set_value(server, window, cx));
            // Once the dialog has drawn and taken focus for itself.
            let focus = gpui_kit::Focusable::focus_handle(input.read(cx), cx);
            window.on_next_frame(move |window, cx| window.focus(&focus, cx));
        }
        alert_dialog(
            "preferences.rename-server.dialog",
            &selects.rename_server,
            popup,
            window,
            cx,
        )
        .on_ok(move |_, _, cx| {
            save(input.read(cx).value().to_string(), cx);
            true
        })
        .into_any_element()
    }
}

/// The select value for a cache limit.
fn cache_value(mb: u32) -> &'static str {
    match mb {
        250 => "250",
        1000 => "1000",
        2000 => "2000",
        _ => "500",
    }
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
    let defaults = Settings::default();
    settings.custom_style = None;
    settings.selected_style = None;
    settings.ui_font = None;
    settings.code_font = None;
    settings.text_scale = defaults.text_scale;
    settings.theme_source = defaults.theme_source;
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
/// styles and window places, what the user wrote or collected, which is
/// data rather than a setting, and their answer about the usage count.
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
        usage_count: kept.usage_count,
        usage: kept.usage,
        unknown: kept.unknown,
        ..Settings::default()
    };
}

/// A select sized to its options, 160–220px wide.
fn select(
    state: &gpui_kit::Entity<crate::ui::select::SelectState>,
    label: SharedString,
    theme: &UiTheme,
) -> Div {
    div()
        .flex_shrink_0()
        .min_w(scaled(theme, 160.))
        .max_w(scaled(theme, 220.))
        .child(Select::new(state).aria_label(label))
}

/// The emoji pickers' skin tones as round swatches: the default yellow,
/// then Mattermost's five, lightest first (#209).
fn skin_tones(chosen: Option<usize>, theme: &UiTheme) -> gpui_kit::Stateful<Div> {
    const HANDS: [&str; 6] = ["👋", "👋🏻", "👋🏼", "👋🏽", "👋🏾", "👋🏿"];
    let mut row = div()
        .id("preferences.skin-tone.swatches")
        .role(gpui_kit::Role::RadioGroup)
        .aria_label(t!("prefs-skin-tone"))
        .flex()
        .items_center()
        .gap(theme.space(1.5));
    for (index, hand) in HANDS.iter().enumerate() {
        let tone = index.checked_sub(1);
        let selected = tone == chosen;
        row = row.child(
            Button::new(gpui_kit::ElementId::Name(
                format!("preferences.skin-tone.{index}").into(),
            ))
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::IconSm)
            .aria_label(t!("prefs-skin-tone-option", tone = index))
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
/// message's keys in one of their own; read only.
fn keyboard() -> Vec<Group> {
    let platform = Platform::current();
    let mut navigation = Group::new("preferences.keys.navigation", t!("prefs-keys-navigation"));
    let mut messages = Group::new("preferences.keys.messages", t!("prefs-keys-messages"));
    let mut teams = Group::new("preferences.keys.teams", t!("prefs-keys-teams"));
    let mut windows = Group::new("preferences.keys.window", t!("prefs-keys-window"));
    for binding in actions::bindings() {
        // A browser tab never sees these, so the web build leaves them out.
        if actions::browser_keeps(binding.keys(platform)) {
            continue;
        }
        let keys = binding.keys(platform);
        let row = Row::new(binding.label, binding.name()).shortcut(keys, Kbd::shortcut(keys));
        match binding.group() {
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
    let server_keys = match platform {
        Platform::MacOs => "cmd-1",
        Platform::Other => "ctrl-1",
    };
    if !actions::browser_keeps(server_keys) {
        teams = teams.row(
            Row::new("keys.servers-1-9", t!("shortcuts-servers"))
                .shortcut(first_server.clone(), Kbd::new(format!("{first_server}–9"))),
        );
    }
    let mut selected = Group::new("preferences.keys.selected", t!("prefs-keys-selected"));
    for (key, label) in actions::MESSAGE_KEYS {
        selected = selected
            .row(Row::new(label, actions::message_key_name(label)).shortcut(key, Kbd::new(key)));
    }
    vec![navigation, messages, selected, teams, windows]
}

/// A joined toggle group of `options` (value, text) with `value` chosen,
/// sized to its content; `change` gets the value picked.
pub(crate) fn choices(
    id: &'static str,
    label: SharedString,
    value: &'static str,
    options: &[(&'static str, SharedString)],
    change: impl Fn(&str, &mut App) + 'static,
) -> ToggleGroup {
    note_options(id, options);
    let mut group = ToggleGroup::new(id)
        .aria_label(label)
        .segmented(true)
        .value([SharedString::from(value)]);
    for (option, text) in options {
        group = group.item(
            ToggleGroupItem::new(
                gpui_kit::ElementId::Name(format!("{id}.{option}").into()),
                *option,
            )
            .aria_label(text.clone())
            .child(text.clone()),
        );
    }
    group.on_change(move |next, _, cx| {
        if let Some(value) = next.first() {
            change(value, cx);
        }
    })
}

/// A list of sites, as the ones whose links show no preview (#1522) or
/// whose pictures always load (#1774), each a tag whose remove button
/// calls `remove`.
fn site_tags(
    id: &'static str,
    sites: &[String],
    store: gpui_kit::Entity<crate::settings::SettingsStore>,
    remove: fn(&mut crate::settings::Settings, &str),
    theme: &UiTheme,
) -> Div {
    let theme_muted = theme.colors.muted_foreground;
    div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(theme.space(1.5))
        .when(sites.is_empty(), |list| {
            list.child(
                div()
                    .text_color(theme_muted)
                    .child(t!("prefs-preview-muted-none")),
            )
        })
        .children(sites.iter().map(|site| {
            let tag_id: SharedString = format!("{id}.{site}").into();
            let (store, site) = (store.clone(), site.clone());
            div()
                .debug_selector({
                    let tag_id = tag_id.clone();
                    move || tag_id.to_string()
                })
                .child(Tag::new(tag_id, site.clone()).on_remove(move |_, _, cx| {
                    store.update(cx, |store, cx| store.update(cx, |s| remove(s, &site)));
                }))
        }))
}

/// A keyword list as removable tags, then the field that adds more, in
/// one wrapping line (#192). Each tag's remove button calls `on_remove`.
/// "release until Fri 11 Dec, 14:00": when the words muted for a while
/// come off the list (#1819), or `None` when none will.
fn muted_word_ends_label(ends: &[(String, i64)], cx: &App) -> Option<SharedString> {
    let now = crate::clock::now();
    let clock = crate::settings::ClockFormat::current(cx);
    let words: Vec<String> = ends
        .iter()
        .filter_map(|(word, end)| {
            let end = jiff::Timestamp::from_millisecond(*end)
                .ok()?
                .to_zoned(now.time_zone().clone());
            let time = clock.format(end.hour() as u16 * 60 + end.minute() as u16);
            let day = format!(
                "{} {}",
                end.strftime("%a"),
                crate::clock::short_date(end.date())
            );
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

fn keyword_editor(
    id: &'static str,
    label: SharedString,
    input: &gpui_kit::Entity<crate::ui::input::InputState>,
    keywords: Vec<String>,
    on_remove: impl Fn(&str, &mut App) + 'static,
    theme: &UiTheme,
) -> Div {
    let on_remove = std::rc::Rc::new(on_remove);
    let tags = keywords.into_iter().map(|keyword| {
        let on_remove = on_remove.clone();
        // Keywords are unique ignoring case, so the keyword names its tag.
        let tag_id: SharedString = format!("{id}.{}", keyword.to_lowercase()).into();
        let removed = keyword.clone();
        div()
            .debug_selector({
                let tag_id = tag_id.clone();
                move || tag_id.to_string()
            })
            .child(Tag::new(tag_id, keyword).on_remove(move |_, _, cx| on_remove(&removed, cx)))
    });
    div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(theme.space(1.5))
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
        let settings = self.settings.read(cx).get().clone();
        let store = self.settings.clone();
        let theme_value: SharedString = match settings.theme {
            ThemeChoice::System => "system",
            ThemeChoice::Light => "light",
            ThemeChoice::Dark => "dark",
        }
        .into();
        let use_imported = settings.theme_source == ThemeSource::Mattermost;
        let pasted = crate::style::share::pasted_theme(&settings);
        // A server style of its own shows instead of the pasted theme, and
        // takes light or dark from here.
        let pasted_shown = crate::style::share::pasted_theme_shown(&settings);
        let theme_item =
            |id: &'static str, value: &'static str, glyph: LucideIcon, text: SharedString| {
                ToggleGroupItem::new(id, value)
                    .aria_label(text.clone())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(theme.space(1.5))
                            .child(lucide(glyph).size(scaled(&theme, metrics::ICON_SMALL)))
                            .child(text),
                    )
            };
        let theme_store = store.clone();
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
                let choice = match next.first().map(|v| v.as_ref()) {
                    Some("light") => ThemeChoice::Light,
                    Some("dark") => ThemeChoice::Dark,
                    _ => ThemeChoice::System,
                };
                theme_store.update(cx, |store, cx| store.update(cx, |s| s.theme = choice));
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
            .get_or_insert_with(|| {
                cx.new(|cx| {
                    MenuState::new(super::style_library::share_items(&store), cx)
                        .compact()
                        .consume_dismissing_press()
                })
            })
            .clone();
        let (_, shown_name) = super::style_library::shown(&settings, cx);
        let button = |id: &'static str, label: SharedString| {
            Button::new(id)
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Sm)
                .label(label)
        };
        let (new_store, paste_store, open_store) = (store.clone(), store.clone(), store.clone());
        let share_theme = theme.clone();
        let actions = div()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(theme.space(2.))
            .child(
                button(
                    "preferences.style.new",
                    t!("prefs-style-new", name = shown_name.clone()),
                )
                .on_click(move |_, _, cx| super::style_library::new_style(&new_store, cx)),
            )
            .child(
                button("preferences.style.paste", t!("prefs-styles-paste"))
                    .on_click(move |_, _, cx| super::style_library::paste_style(&paste_store, cx)),
            )
            .when(!cfg!(target_family = "wasm"), |row| {
                row.child(
                    button("preferences.style.open", t!("prefs-styles-open"))
                        .on_click(move |_, _, cx| super::style_library::open_file(&open_store, cx)),
                )
            })
            .child(div().flex_1())
            .child(
                Menu::new(&share, t!("prefs-style-share"))
                    .trigger(
                        div()
                            .flex()
                            .items_center()
                            .gap(theme.space(1.))
                            .child(t!("prefs-style-share"))
                            .child(
                                lucide(LucideIcon::ChevronDown)
                                    .size(scaled(&theme, metrics::ICON_SMALL))
                                    .text_color(theme.colors.muted_foreground),
                            ),
                    )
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
        let gallery = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(theme.space(4.))
            .child(super::style_library::gallery(&store, cards, columns, cx))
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
        let editor = super::style_editor::editor(&store, cx);
        // The accent as a hex color (#855): it shows the accent, and takes
        // a typed or pasted one, such as a brand color.
        let accent_hex = super::style_editor::accent_hex(&settings, cx);
        if selects.accent_hex.is_none() {
            let input = cx.new(|cx| InputState::new(window, cx));
            let hex_store = store.clone();
            let subscription = cx.subscribe_in(
                &input,
                window,
                move |_, input: &Entity<InputState>, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        let typed = input.read(cx).value().to_string();
                        super::style_editor::set_accent_hex(&hex_store, &typed, cx);
                    }
                },
            );
            selects.accent_hex = Some((input, subscription));
        }
        let hex_input = selects.accent_hex.as_ref().map(|(input, _)| input.clone());
        if let Some(input) = &hex_input
            && selects.accent_hex_shown.as_deref() != Some(accent_hex.as_str())
        {
            // A color typed here stays as typed; one picked elsewhere shows.
            if !gpui_kit::Focusable::focus_handle(input.read(cx), cx).is_focused(window) {
                input.update(cx, |input, cx| {
                    input.set_value(accent_hex.clone(), window, cx)
                });
            }
            selects.accent_hex_shown = Some(accent_hex);
        }
        let accent = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(theme.space(4.))
            .child(editor.accent)
            .when_some(hex_input, |accent, input| {
                accent.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(theme.space(3.))
                        .child(
                            div()
                                .w(scaled(&theme, 120.))
                                .child(Input::new(&input).aria_label(t!("prefs-accent-hex"))),
                        )
                        .child(
                            div()
                                .type_style(style::META, &theme)
                                .text_color(theme.colors.muted_foreground)
                                .child(t!("prefs-accent-hex-detail")),
                        ),
                )
            });
        let (ui_font, code_font, fonts_under) = self.font_controls(window, cx);
        let size_value: SharedString = TEXT_SIZES
            .iter()
            .min_by(|a, b| {
                (a.1 - settings.text_scale)
                    .abs()
                    .total_cmp(&(b.1 - settings.text_scale).abs())
            })
            .map(|(name, _)| *name)
            .unwrap_or("default")
            .into();
        let size_store = store.clone();
        let mut size_group = ToggleGroup::new("preferences.text-size")
            .aria_label(t!("prefs-text-size"))
            .segmented(true)
            .value([size_value]);
        for (name, scale) in TEXT_SIZES {
            let text = format!("{}%", (scale * 100.).round());
            size_group = size_group.item(
                ToggleGroupItem::new(
                    gpui_kit::ElementId::Name(format!("preferences.text-size.{name}").into()),
                    *name,
                )
                .aria_label(t!("prefs-text-size-option", size = text.clone()))
                .child(text),
            );
        }
        let size_group = size_group.on_change(move |next, _, cx| {
            let scale = TEXT_SIZES
                .iter()
                .find(|(name, _)| next.first().map(|v| v.as_ref()) == Some(*name))
                .map(|(_, scale)| *scale)
                .unwrap_or(1.);
            size_store.update(cx, |store, cx| store.update(cx, |s| s.text_scale = scale));
        });
        let forks = super::style_library::forks(&settings);
        let readable = editor.readability.failing.is_empty();
        // A theme edited or made here can differ from the one Matty starts
        // with; a built-in one is as it comes.
        let own = (settings.theme_source == ThemeSource::Custom)
            .then_some(settings.custom_style)
            .flatten();
        let plain = crate::style::Preset::default().style();
        let differs = |same: fn(&crate::style::StyleSpec, &crate::style::StyleSpec) -> bool| {
            own.is_some_and(|own| !same(&own, &plain))
        };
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
            .row(Row::new("preferences.text-size", t!("prefs-text-size")).control(size_group))
            .row(
                self.local_row(
                    "preferences.reduce-motion",
                    t!("prefs-reduce-motion"),
                    t!("prefs-reduce-motion-detail"),
                    settings.reduce_motion,
                    |s, v| s.reduce_motion = v,
                )
                .also(t!("prefs-motion")),
            )
            .after(fonts_under);
        let sidebar = self.sidebar_group(selects, window, cx);
        vec![light_dark, style, customise, text, sidebar]
    }

    /// What the sidebar shows, and the names, tags and rules the user gave
    /// its rows.
    fn sidebar_group(
        &mut self,
        selects: &mut PageSelects,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Group {
        let theme = UiTheme::read(cx).clone();
        let settings = self.settings.read(cx).get().clone();
        let usual = Settings::default();
        let view = cx.entity().downgrade();
        let unread_section = Switch::new("preferences.unread-section.switch")
            .checked(settings.unread_section)
            .aria_label(t!("prefs-unread-section"))
            .on_change({
                let view = view.clone();
                move |&next, _, cx| {
                    view.update(cx, |this, cx| {
                        this.set_synced(
                            |s| s.unread_section = next,
                            |s| unread_section_preference(s.unread_section),
                            cx,
                        )
                    })
                    .ok();
                }
            });
        let dm_value = match settings.visible_dms {
            10 => "10",
            15 => "15",
            40 => "40",
            limit if limit >= 10_000 => "all",
            _ => "20",
        };
        let visible_dms = selects.get(
            "preferences.visible-dms",
            &[
                ("10", "10".into()),
                ("15", "15".into()),
                ("20", "20".into()),
                ("40", "40".into()),
                ("all", t!("prefs-visible-dms-all")),
            ],
            dm_value,
            |value, this, cx| {
                let limit = match value {
                    "all" => 10_000,
                    other => other.parse().unwrap_or(20),
                };
                this.set_synced(
                    |s| s.visible_dms = limit,
                    |s| visible_dms_preference(s.visible_dms),
                    cx,
                )
            },
            window,
            cx,
        );
        let mut sidebar = Group::new("preferences.sidebar", t!("prefs-sidebar"))
            .note(t!("prefs-this-computer"))
            .row(
                Row::new("preferences.unread-section", t!("prefs-unread-section"))
                    .description(t!("prefs-unread-section-detail"))
                    .control(unread_section)
                    .account(),
            )
            .row(
                Row::new("preferences.visible-dms", t!("prefs-visible-dms"))
                    .description(t!("prefs-visible-dms-detail"))
                    .control(select(&visible_dms, t!("prefs-visible-dms"), &theme))
                    .account(),
            )
            .row(self.local_row(
                "preferences.sidebar-unread-counts",
                t!("prefs-sidebar-unread-counts"),
                t!("prefs-sidebar-unread-counts-detail"),
                settings.sidebar_unread_counts,
                |s, v| s.sidebar_unread_counts = v,
            ))
            .row(self.local_row(
                "preferences.sidebar-times",
                t!("prefs-sidebar-times"),
                t!("prefs-sidebar-times-detail"),
                settings.sidebar_times,
                |s, v| s.sidebar_times = v,
            ))
            .row(
                self.local_row(
                    "preferences.collapse-unreads",
                    t!("prefs-collapse-unreads"),
                    t!("prefs-collapse-unreads-detail"),
                    settings.collapse_unreads,
                    |s, v| s.collapse_unreads = v,
                )
                .rare(settings.collapse_unreads != usual.collapse_unreads),
            )
            .row(
                self.category_rules_row(cx)
                    .rare(!settings.category_rules.is_empty()),
            );
        if crate::user_notes::editable(cx) {
            sidebar = sidebar
                .row(
                    self.aliases_row(cx)
                        .account()
                        .rare(!crate::user_notes::aliases(cx).is_empty()),
                )
                .row(
                    self.color_tags_row(cx)
                        .account()
                        .rare(!crate::user_notes::tags(cx).is_empty()),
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
        let menu = cx.new(|cx| {
            MenuState::new(items, cx)
                .compact()
                .consume_dismissing_press()
        });
        selects.style_menus.insert(name.to_owned(), menu.clone());
        menu
    }

    /// Appearance's extras beside its groups: none yet.
    fn appearance_extra(&mut self, _: &mut Window, _: &mut Context<Self>) -> AnyElement {
        div().into_any_element()
    }

    /// The Servers page: the saved servers, then Add server.
    /// Servers (spec §1.3): the saved servers, in the order the team menu
    /// and Cmd/Ctrl+1–9 use, with Switch to and a ⋯ menu to move, sign out
    /// or remove one; then the current server's teams.
    fn servers_page(
        &mut self,
        selects: &mut PageSelects,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Group> {
        let settings = self.settings.read(cx).get().clone();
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
                        if settings.server_paused(
                            &server.data_key(),
                            jiff::Timestamp::now().as_millisecond(),
                        ) {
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
                    .and_then(|s| crate::teams::unread_badge(s.mentions, s.unread, cx));
                let controls = div()
                    .flex()
                    .items_center()
                    .gap(UiTheme::read(cx).space(2.))
                    .children(badge)
                    .when(!shown, |row| {
                        row.child(
                            Button::new(gpui_kit::ElementId::Name(format!("{id}.switch").into()))
                                .variant(ButtonVariant::Outline)
                                .size(ButtonSize::Sm)
                                .label(t!("prefs-server-switch"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.in_main_window(cx, move |this, window, cx| {
                                        this.switch_server(index, window, cx)
                                    })
                                })),
                        )
                    })
                    .child(
                        Menu::new(&menu, t!("prefs-server-options", server = name.to_string()))
                            .trigger(
                                lucide(LucideIcon::Ellipsis)
                                    .size(scaled(UiTheme::read(cx), metrics::ICON))
                                    .text_color(UiTheme::read(cx).colors.muted_foreground),
                            )
                            .trigger_style_with({
                                let theme = UiTheme::read(cx).clone();
                                move |button| {
                                    style_button(
                                        button,
                                        false,
                                        ButtonVariant::Ghost,
                                        ButtonSize::IconSm,
                                        &theme,
                                    )
                                }
                            }),
                    );
                Row::new(id, name.clone())
                    .media(crate::teams::server_icon(name, cx))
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
                .after(
                    div().child(
                        Button::new("preferences.add-server")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .label(t!("prefs-add-server"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.in_main_window(cx, |this, window, cx| {
                                    this.add_server(None, window, cx)
                                })
                            })),
                    ),
                ),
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
                    .then(|| crate::teams::unread_badge(team.mentions, team.unread, cx))
                    .flatten();
                let menu = self.team_menu(selects, team, cx);
                let mut row = Row::new(id.clone(), team.name.clone())
                    .media(crate::teams::team_icon(team, cx));
                if shown {
                    row = row.description(t!("prefs-team-current"));
                }
                row.control(
                    div()
                        .flex()
                        .items_center()
                        .gap(UiTheme::read(cx).space(2.))
                        .children(badge)
                        .when(!shown, |controls| {
                            controls.child(
                                Button::new(gpui_kit::ElementId::Name(
                                    format!("{id}.switch").into(),
                                ))
                                .variant(ButtonVariant::Outline)
                                .size(ButtonSize::Sm)
                                .label(t!("prefs-team-switch"))
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        let team = team_id.clone();
                                        this.in_main_window(cx, move |this, window, cx| {
                                            this.switch_team(team, window, cx)
                                        })
                                    },
                                )),
                            )
                        })
                        // A primary team's menu would hold nothing.
                        .when(team.leavable(), |controls| {
                            controls.child(
                                Menu::new(&menu, t!("teams-options", team = team.name.to_string()))
                                    .trigger(
                                        lucide(LucideIcon::Ellipsis)
                                            .size(scaled(UiTheme::read(cx), metrics::ICON))
                                            .text_color(UiTheme::read(cx).colors.muted_foreground),
                                    )
                                    .trigger_style_with({
                                        let theme = UiTheme::read(cx).clone();
                                        move |button| {
                                            style_button(
                                                button,
                                                false,
                                                ButtonVariant::Ghost,
                                                ButtonSize::IconSm,
                                                &theme,
                                            )
                                        }
                                    }),
                            )
                        }),
                )
            })
            .collect();
        let may_join = crate::teams::may_join(&teams);
        groups.push(
            Group::new("preferences.teams", t!("prefs-teams", server = server_name))
                .rows(team_rows)
                .after(div().when(may_join, |after| {
                    after.child(
                        Button::new("preferences.join-team")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .label(t!("prefs-join-team"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.in_main_window(cx, |this, window, cx| {
                                    this.join_team(window, cx)
                                })
                            })),
                    )
                })),
        );
        groups
    }

    /// A team's ⋯ menu: Leave team…, which asks first (#745).
    fn team_menu(
        &mut self,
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
        match selects.team_menus.get(&team.id) {
            Some(menu) => {
                let menu = menu.clone();
                menu.update(cx, |menu, cx| menu.set_items(items, cx));
                menu
            }
            None => {
                let menu = cx.new(|cx| {
                    MenuState::new(items, cx)
                        .compact()
                        .consume_dismissing_press()
                });
                selects.team_menus.insert(team.id.clone(), menu.clone());
                menu
            }
        }
    }

    /// A saved server's ⋯ menu: Move up and down, then Sign out… for the
    /// shown server or Remove… for another. Built once per place.
    fn server_menu(
        &mut self,
        selects: &mut PageSelects,
        index: usize,
        count: usize,
        shown: bool,
        key: &SharedString,
        cx: &mut Context<Self>,
    ) -> Entity<MenuState> {
        let paused = self
            .settings
            .read(cx)
            .get()
            .server_paused(key, jiff::Timestamp::now().as_millisecond());
        let style = self
            .settings
            .read(cx)
            .get()
            .server_styles
            .get(key.as_ref())
            .cloned();
        let built = (index, count, shown, paused, style.clone());
        if let Some((menu, at)) = selects.server_menus.get(key)
            && *at == built
        {
            return menu.clone();
        }
        let main = cx.entity().downgrade();
        let moved = move |to: usize| {
            let main = main.clone();
            move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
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
        // Pausing one server's notifications (#1661).
        let pause = |until: Option<i64>| {
            let (main, key) = (cx.entity().downgrade(), key.to_string());
            move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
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
            let morning = crate::nudges::After::TomorrowMorning.due_ms(&crate::clock::now());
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
        let set_style = |preset: Option<crate::style::Preset>| {
            let (main, key) = (cx.entity().downgrade(), key.to_string());
            move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
                main.update(cx, |this, cx| {
                    let key = key.clone();
                    this.settings.update(cx, |store, cx| {
                        store.update(cx, |s| match preset {
                            Some(preset) => {
                                s.server_styles.insert(key, preset.id().to_owned());
                            }
                            None => {
                                s.server_styles.remove(&key);
                            }
                        })
                    });
                })
                .ok();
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
        looks.extend(crate::style::Preset::ALL.into_iter().map(|preset| {
            MenuItem::new(
                gpui_kit::ElementId::Name(
                    format!("preferences.server.style.{}", preset.id()).into(),
                ),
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
        let menu = match selects.server_menus.get(key) {
            Some((menu, _)) => {
                let menu = menu.clone();
                menu.update(cx, |menu, cx| menu.set_items(items, cx));
                menu
            }
            None => cx.new(|cx| {
                MenuState::new(items, cx)
                    .compact()
                    .consume_dismissing_press()
            }),
        };
        selects
            .server_menus
            .insert(key.clone(), (menu.clone(), built));
        menu
    }
}

/// A confirmation's popup: its title, what it does, Cancel and a
/// destructive `action` button.
pub(super) fn confirm_popup(
    id: &'static str,
    title: SharedString,
    description: SharedString,
    action: SharedString,
    cx: &mut App,
) -> gpui_kit::Stateful<Div> {
    let theme = UiTheme::read(cx).clone();
    dialog_popup(
        gpui_kit::ElementId::Name(format!("{id}.popup").into()),
        title.clone(),
        cx,
    )
    .child(dialog_title(gpui_kit::ElementId::Name(format!("{id}.title").into()), cx).child(title))
    .child(
        dialog_description(
            gpui_kit::ElementId::Name(format!("{id}.description").into()),
            cx,
        )
        .child(description),
    )
    .child(
        div()
            .flex()
            .justify_end()
            .gap(theme.space(2.))
            .pt(theme.space(2.))
            .child(
                alert_dialog_cancel(gpui_kit::ElementId::Name(format!("{id}.cancel").into()))
                    .variant(ButtonVariant::Outline)
                    .label(t!("prefs-cancel")),
            )
            .child(
                alert_dialog_action(gpui_kit::ElementId::Name(format!("{id}.confirm").into()))
                    .variant(ButtonVariant::Destructive)
                    .label(action),
            ),
    )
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
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap(theme.space(1.5))
        .child(
            Tag::new("preferences.colors.contrast", t!("prefs-contrast-tag"))
                .variant(TagVariant::Destructive)
                .icon(LucideIcon::TriangleExclamationPoint),
        )
        .child(
            div()
                .type_style(style::META, theme)
                .text_color(theme.colors.muted_foreground)
                .child(t!(
                    "prefs-contrast-warning",
                    count = failing.len(),
                    examples = examples,
                )),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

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
            "usage_count": false,
            "later_setting": 1
        }))
        .unwrap();
        let before = settings.clone();
        reset_all_local(&mut settings);
        assert_eq!(settings.zoom, 1.);
        assert!(!settings.tint_own);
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
            collapse_previews_preference(false)[0].value,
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

    #[test]
    fn a_shortcut_is_found_by_its_key_however_it_is_written() {
        let find = |query: &str| -> Vec<String> {
            keyboard()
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
        assert!(find("shift+f10").contains(&"Open its menu".to_string()));
        assert!(find("+").len() < bindings.len(), "a sign alone is no key");
    }

    #[test]
    fn a_row_is_found_by_its_choices() {
        note_options("test.clock", &[("24", "24-Hour".into())]);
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
                        .into_iter()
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
        cx.update(|cx| {
            crate::settings::SettingsStore::global(cx).update(cx, |store, cx| {
                store.update(cx, |s| *s = Settings::before_1_1())
            })
        });
        assert_eq!(changed(cx), Vec::<SharedString>::new());
        cx.update(|cx| {
            crate::settings::SettingsStore::global(cx).update(cx, |store, cx| {
                store.update(cx, |s| {
                    s.tint_own = true;
                    s.week_start = WeekStart::Monday;
                    s.hover_buttons.pin = true;
                    s.date_style = crate::clock::DateStyle::Iso;
                })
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

    #[test]
    fn the_sections_are_the_specs_seven_in_order() {
        let labels: Vec<_> = Section::ALL.iter().map(|s| s.label()).collect();
        assert_eq!(
            labels,
            [
                "General",
                "Appearance",
                "Messages",
                "Notifications",
                "Servers",
                "Keyboard",
                "Advanced"
            ]
        );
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
            let view = cx.entity().downgrade();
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
                            move |section, _, cx| {
                                view.update(cx, |probe, cx| {
                                    probe.selected = section;
                                    cx.notify();
                                })
                                .ok();
                            },
                            cx,
                        )),
                )
        }
    }

    #[gpui_kit::test]
    fn the_keyboard_walks_the_section_list(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let window = cx.add_window(|window, cx| {
            window.activate_window();
            Probe {
                selected: Section::General,
                before: cx.focus_handle(),
            }
        });
        let probe = window.root(cx).unwrap();
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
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
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let window = cx.add_window(|window, cx| Keywords {
            input: gpui_kit::AppContext::new(cx, |cx| {
                crate::ui::input::InputState::new(window, cx)
            }),
            keywords: vec!["Deploy".into(), "on-call".into()],
        });
        let probe = window.root(cx).unwrap();
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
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
