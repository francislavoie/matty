//! The quick switcher (Cmd/Ctrl+K): a command palette over the sidebar's
//! channels and people, DESIGN.md §4, with the user's other teams and
//! their channels (#90) and, on request, other servers' channels (#206).
//! Typing filters by name and keyword; Enter opens the highlighted row.

use gpui_icons::LucideIcon;
use gpui_kit::InteractiveElement as _;
use gpui_kit::base::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Context, Entity, EventEmitter, IntoElement, ParentElement as _, SharedString, Styled as _,
    Subscription, Window, div,
};

use crate::palette::CommandList;
use crate::sidebar::{ChannelKind, Presence, SidebarModel, TagLook as _};
use crate::style::{self, id, muted_icon, row};
use crate::t;
use crate::ui::{
    badge::Badge,
    button::{Button, ButtonSize, ButtonVariant},
    command::{CommandEvent, CommandItem, CommandState},
    theme::UiTheme,
};

mod places;

pub(crate) use places::RECENT;
use places::{ALL_SERVERS, NO_SERVER_MATCH, SERVER_PREFIX, TEAM_PREFIX};
pub use places::{Elsewhere, RecentThread, ServerChannels, TeamChannels};

/// What the switcher asks the window to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SwitcherEvent {
    /// The user picked a channel by id, of any of their teams on the shown
    /// server.
    Open(SharedString),
    /// The user picked one of their other teams (#90).
    Team(SharedString),
    /// The user picked a channel of another saved server, by the server's
    /// key on the rail (#206).
    OpenOnServer {
        server: SharedString,
        channel: SharedString,
    },
    /// The user chose "Search messages for …" with this query.
    Search(SharedString),
    /// The user chose "Create channel …" with the typed name (#1658).
    CreateChannel(SharedString),
    /// The user picked the channel the switcher was opened to ask for.
    Picked { pick: Pick, channel: SharedString },
    /// The user picked a channel on another saved server, by its key on
    /// the rail, to forward `post` to as a quote (#1679).
    ForwardToServer {
        post: SharedString,
        server: SharedString,
        channel: SharedString,
    },
    /// The user pasted a link and chose "Open link" (#85).
    OpenLink(SharedString),
    /// The user picked a channel with Ctrl/Cmd+Enter: open it in a window
    /// of its own (#1559).
    PopOut(SharedString),
    /// The user picked a channel with Alt+Enter: open it in split view
    /// (#1561).
    OpenInSplit(SharedString),
    /// "Send to …" (#1702): post `text` in `channel` and stay put.
    SendTo {
        channel: SharedString,
        name: SharedString,
        text: SharedString,
    },
    /// The user picked a direct message closed this session, by the
    /// other person's id (#1736).
    Reopen(SharedString),
    /// The user picked a recent thread (#1636).
    OpenThread {
        channel: SharedString,
        root: SharedString,
    },
}

/// What `list` holds for the row `value`.
fn of<T: Copy>(list: &[(SharedString, T)], value: &SharedString) -> Option<T> {
    let found = list.iter().find(|(of, _)| of == value);
    found.map(|(_, what)| *what)
}

/// The value of the search row; the query follows it.
const SEARCH_PREFIX: &str = "~search:";
const CREATE_PREFIX: &str = "~create:";
/// The value of a recent thread's row; its place in the list follows it.
const THREAD_PREFIX: &str = "~thread:";
/// The value of a closed conversation's row; the person's id follows it.
const CLOSED_PREFIX: &str = "~closed:";
/// The value of the open-link row; the link follows it.
const LINK_PREFIX: &str = "~link:";
/// The value of a "Send to …" row: the channel id, `:`, then the text.
const SEND_PREFIX: &str = "~send:";

/// "ada: running late" (#1702): the one conversation the words before
/// the colon name, and the text after it. Only an unambiguous match
/// counts: one row named exactly that, or failing that, the only row
/// whose name starts with it. Channels that ask before a send, and
/// deactivated people, are never offered.
fn send_target<'a>(
    query: &str,
    model: &'a SidebarModel,
    guarded: impl Fn(&str) -> bool,
) -> Option<(&'a crate::sidebar::ChannelRow, String)> {
    if crate::links::looks_like_link(query) {
        return None;
    }
    let (target, text) = query.split_once(':')?;
    let target = target
        .trim()
        .trim_start_matches(['@', '~', '#'])
        .to_lowercase();
    let text = text.trim();
    if target.is_empty() || text.is_empty() || target.chars().count() > 64 {
        return None;
    }
    let rows: Vec<_> = model.channels().collect();
    let named = |fits: &dyn Fn(&String) -> bool| -> Vec<&'a crate::sidebar::ChannelRow> {
        let rows = rows.iter().copied();
        rows.filter(|row| row.names().iter().any(fits)).collect()
    };
    let mut found = named(&|name| *name == target);
    if found.is_empty() {
        found = named(&|name| name.starts_with(&target));
    }
    let [row] = found[..] else {
        return None;
    };
    (!row.deactivated && !guarded(&row.id)).then(|| (row, text.to_string()))
}

/// "Create channel “…”" for typed words no channel of the team is named,
/// by its name or its URL handle (#1658). A link or something too long
/// for a channel name gets none.
fn create_item(query: &str, model: &SidebarModel) -> Option<CommandItem> {
    // "~" and "#" only say a channel is meant (#1840).
    let name = query.trim().trim_start_matches(['~', '#']).trim_start();
    // "@" looks for people only (#1840): no channel to make.
    // One or two letters are a search for a channel, not a name for one
    // (#2170).
    if name.chars().count() < 3
        || name.starts_with('@')
        || name.chars().count() > crate::directory::CHANNEL_NAME_MAX
        || crate::links::looks_like_link(name)
    {
        return None;
    }
    let wanted = name.to_lowercase();
    let taken = model.rows().filter(|row| !row.kind.is_direct()).any(|row| {
        row.name.to_lowercase() == wanted
            || row
                .handle
                .as_ref()
                .is_some_and(|handle| handle.to_lowercase() == wanted)
    });
    (!taken).then(|| {
        CommandItem::new(
            format!("{CREATE_PREFIX}{name}"),
            t!("switcher-create-channel", name = name.to_string()),
        )
        .group(t!("switcher-group-create"))
        .icon(LucideIcon::Plus)
    })
}

/// Keeps the rows of public and private channels: people join channels,
/// not conversations (#212).
fn only_channels(model: &SidebarModel, items: &mut Vec<CommandItem>) {
    let channels: std::collections::HashSet<&SharedString> = model
        .rows()
        .filter(|row| !row.kind.is_direct())
        .map(|row| &row.id)
        .collect();
    items.retain(|item| channels.contains(&item.value));
}

/// The row of keys under the switcher's list (#2170): what Enter and its
/// modified forms do, and the "name: message" quick send.
fn key_hints(theme: &UiTheme) -> impl IntoElement {
    let split = "Open result in split view"; // i18n-ignore: a keymap label
    let window = "Open result in new window"; // i18n-ignore: a keymap label
    let hints = [
        // The browser build's font has no Enter arrow, which drew as an
        // empty box there.
        Some((
            if cfg!(target_family = "wasm") {
                "Enter".into() // i18n-ignore: a key's name
            } else {
                "↵".into() // i18n-ignore
            },
            t!("switcher-hint-open"),
        )),
        crate::actions::shortcut_for(split).map(|keys| (keys, t!("switcher-hint-split"))),
        crate::actions::shortcut_for(window)
            .filter(|_| crate::popout::available())
            .map(|keys| (keys, t!("switcher-hint-window"))),
        Some((t!("switcher-hint-send-keys"), t!("switcher-hint-send"))),
    ];
    h_flex()
        .debug_selector(|| "switcher.hints".into())
        .flex_wrap()
        .gap_x(theme.space(3.))
        .gap_y(theme.space(1.))
        .px(theme.space(3.))
        .py(theme.space(2.))
        .border_t_1()
        .border_color(theme.colors.border)
        .text_size(theme.text(12.))
        .text_color(theme.colors.muted_foreground)
        .children(
            hints
                .into_iter()
                .flatten()
                .map(|(keys, what)| key_hint(keys, what, theme)),
        )
}

/// One key and what it does, in the switcher's key row. Not inlined: the
/// web build counts every byte (#2170).
#[inline(never)]
fn key_hint(keys: SharedString, what: SharedString, theme: &UiTheme) -> gpui_kit::AnyElement {
    row(theme, 1.)
        .child(crate::ui::kbd::Kbd::new(keys))
        .child(what)
        .into_any_element()
}

/// A channel the switcher picks for something other than opening it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Where to forward this post (#213).
    Forward(SharedString),
    /// A channel to add this person to (#212): the team's channels only.
    AddTo(Box<crate::profile::UserProfile>),
    /// Where to move this post's thread: anywhere but where it is.
    MoveThread {
        post: SharedString,
        from: SharedString,
    },
    /// Where to move the draft now in this channel.
    MoveDraft(SharedString),
    /// Where the user's own message goes, anywhere but where it is.
    MoveMine {
        post: SharedString,
        from: SharedString,
    },
    /// Where the message being sent in this channel also goes (#1737).
    AlsoSend(SharedString),
}

impl Pick {
    fn placeholder(&self) -> SharedString {
        match self {
            Self::Forward(_) => t!("switcher-forward-placeholder"),
            Self::MoveThread { .. } => t!("switcher-move-placeholder"),
            Self::MoveMine { .. } => t!("switcher-move-mine-placeholder"),
            Self::AlsoSend(_) => t!("switcher-also-send-placeholder"),
            Self::MoveDraft(_) => t!("switcher-move-draft-placeholder"),
            Self::AddTo(user) => t!(
                "switcher-add-to-placeholder",
                name = user.display_name.to_string()
            ),
        }
    }
}

pub struct Switcher {
    list: CommandList,
    /// The shown team's sidebar.
    model: SidebarModel,
    /// Other teams, recent channels and other servers, from the window.
    elsewhere: Elsewhere,
    /// "Search all servers" was chosen: other servers' channels list too.
    all_servers: bool,
    query: SharedString,
    /// What the switcher picks a channel for, instead of opening one.
    forwarding: Option<Pick>,
    /// The sidebar changed while closed: the rows wait for the next open.
    stale: bool,
    /// What the rows are drawn from, gathered once for a sidebar, the
    /// other teams and servers, and whether it lists other servers'
    /// channels and whether it is forwarding (#793).
    places: Option<((u8, bool), places::Places)>,
    /// The rows' own names last applied to `model` (#1591).
    aliases: std::collections::HashMap<String, SharedString>,
    /// The color tags last applied to `model` (#1598).
    tags: std::collections::HashMap<String, String>,
    /// The user's notes on people, which find their conversations
    /// (#1765).
    notes: std::collections::HashMap<String, SharedString>,
    _subscription: Subscription,
}

impl EventEmitter<SwitcherEvent> for Switcher {}

impl Switcher {
    pub fn new(model: &SidebarModel, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let list = CommandList::new(t!("switcher-placeholder"), window, cx);
        // The switcher matches and ranks the rows itself.
        list.command
            .update(cx, |state, cx| state.set_filter(false, cx));
        let subscription = cx.subscribe_in(
            &list.command,
            window,
            |this: &mut Self, _, event, window, cx| match event {
                CommandEvent::Confirm(value) if value.as_ref() == ALL_SERVERS => {
                    // Stays open, now listing the other servers' channels.
                    this.all_servers = true;
                    this.refresh(cx);
                }
                CommandEvent::Confirm(value) if value.as_ref() == NO_SERVER_MATCH => {}
                CommandEvent::Confirm(value) => {
                    this.list.handle.close(window, cx);
                    if let Some(event) = this.event_for(value) {
                        cx.emit(event);
                    }
                    this.reset(window, cx);
                }
                CommandEvent::Cancel => {
                    this.list.handle.close(window, cx);
                    this.forwarding = None;
                    this.reset(window, cx);
                }
                CommandEvent::Query(query) => {
                    this.query = query.clone();
                    this.refresh(cx);
                }
            },
        );
        let mut switcher = Self {
            list,
            model: model.clone(),
            elsewhere: Elsewhere::default(),
            all_servers: false,
            query: SharedString::default(),
            forwarding: None,
            stale: false,
            places: None,
            aliases: Default::default(),
            tags: Default::default(),
            notes: Default::default(),
            _subscription: subscription,
        };
        switcher.refresh(cx);
        switcher
    }

    /// What picking the row `value` asks of the window.
    fn event_for(&mut self, value: &SharedString) -> Option<SwitcherEvent> {
        let channel = value.clone();
        if let Some(pick) = self.forwarding.take() {
            if let Pick::Forward(post) = &pick
                && let Some(rest) = value.strip_prefix(SERVER_PREFIX)
                && rest.contains(':')
            {
                let (server, channel) = self.on_server(rest)?;
                return Some(SwitcherEvent::ForwardToServer {
                    post: post.clone(),
                    server,
                    channel,
                });
            }
            return Some(SwitcherEvent::Picked { pick, channel });
        }
        Some(if let Some(query) = value.strip_prefix(SEARCH_PREFIX) {
            SwitcherEvent::Search(query.into())
        } else if let Some(name) = value.strip_prefix(CREATE_PREFIX) {
            SwitcherEvent::CreateChannel(name.into())
        } else if let Some(rest) = value.strip_prefix(SEND_PREFIX) {
            let (channel, text) = rest.split_once(':')?;
            let name = self.model.row(channel)?.own_name().clone();
            SwitcherEvent::SendTo {
                channel: channel.to_string().into(),
                name,
                text: text.to_string().into(),
            }
        } else if let Some(user) = value.strip_prefix(CLOSED_PREFIX) {
            SwitcherEvent::Reopen(user.to_string().into())
        } else if let Some(index) = value.strip_prefix(THREAD_PREFIX) {
            let thread = self.elsewhere.threads.get(index.parse::<usize>().ok()?)?;
            SwitcherEvent::OpenThread {
                channel: thread.channel.clone(),
                root: thread.root.clone(),
            }
        } else if let Some(url) = value.strip_prefix(LINK_PREFIX) {
            SwitcherEvent::OpenLink(url.into())
        } else if let Some(team) = value.strip_prefix(TEAM_PREFIX) {
            SwitcherEvent::Team(team.into())
        } else if let Some(rest) = value.strip_prefix(SERVER_PREFIX) {
            let (server, channel) = self.on_server(rest)?;
            SwitcherEvent::OpenOnServer { server, channel }
        } else {
            SwitcherEvent::Open(value.clone())
        })
    }

    /// The server and channel that "index:channel" names.
    fn on_server(&self, value: &str) -> Option<(SharedString, SharedString)> {
        let (index, channel) = value.split_once(':')?;
        let server = self.elsewhere.servers.get(index.parse::<usize>().ok()?)?;
        Some((server.key.clone(), channel.to_string().into()))
    }

    /// Ctrl/Cmd+Enter (#1559) and Alt+Enter (#1561): the highlighted
    /// channel opens in a window of its own or in split view. A row that
    /// is not a channel of the shown team, such as another team's or
    /// server's, a search or a link, does what Enter does.
    fn open_highlighted(
        &mut self,
        how: fn(SharedString) -> SwitcherEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let command = self.list.command.read(cx);
        let Some(value) = command.highlighted().map(|item| item.value.clone()) else {
            return;
        };
        if value.as_ref() == ALL_SERVERS || value.as_ref() == NO_SERVER_MATCH {
            return;
        }
        self.list.handle.close(window, cx);
        let event = match self.event_for(&value) {
            Some(SwitcherEvent::Open(id)) if self.model.row(&id).is_some() => Some(how(id)),
            other => other,
        };
        if let Some(event) = event {
            cx.emit(event);
        }
        self.reset(window, cx);
    }

    /// Lists the rows for the query: the channels ranked, a pasted link's
    /// "Open link" first, and "Search messages for …" last.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.stale = false;
        let query = self.query.trim().to_string();
        let wanted = query.to_lowercase();
        // Picking a place looks among the shown team's conversations
        // alone, but a forward may also go to another server (#1679).
        let none = Elsewhere::default();
        let switching = self.forwarding.is_none();
        let (elsewhere, servers, pick) = match &self.forwarding {
            None => (&self.elsewhere, &self.elsewhere.servers, 0),
            Some(Pick::Forward(_)) => (&none, &self.elsewhere.servers, 1),
            Some(_) => (&none, &none.servers, 2),
        };
        let key = (pick, self.all_servers);
        if self.places.as_ref().is_none_or(|(built, _)| *built != key) {
            let places = places::Places::new(
                &self.model,
                &elsewhere.teams,
                servers,
                self.all_servers,
                &self.aliases,
                &self.tags,
                &self.notes,
            );
            self.places = Some((key, places));
        }
        let Some((_, places)) = &self.places else {
            return;
        };
        let (mut items, trailing) =
            places.items(self.model.selected.as_ref(), &elsewhere.recent, &query);
        let colors = places.colors();
        match &self.forwarding {
            Some(Pick::AddTo(_)) => only_channels(&self.model, &mut items),
            Some(
                Pick::MoveThread { from, .. } | Pick::MoveDraft(from) | Pick::MoveMine { from, .. },
            ) => items.retain(|item| item.value != *from),
            // Channels that ask before a send stay out: the copy goes
            // without asking (#1737).
            Some(Pick::AlsoSend(from)) => {
                let settings = crate::settings::get(cx);
                items.retain(|item| item.value != *from && !settings.guards(&item.value))
            }
            _ => {}
        }
        if switching {
            self.add_actions(&query, &wanted, &mut items, cx);
        }
        self.list
            .command
            .update(cx, |state, cx| state.set_items(items, cx));
        Self::install_slots(&self.list.command, &self.model, trailing, colors, cx);
    }

    /// Adds what the switcher offers besides places when it is there to go
    /// somewhere: a link to open, a message to send, a channel to make,
    /// searches, and conversations and threads left lately. `wanted` is
    /// `query` in lowercase.
    fn add_actions(
        &self,
        query: &str,
        wanted: &str,
        items: &mut Vec<CommandItem>,
        cx: &mut Context<Self>,
    ) {
        let settings = crate::settings::get(cx);
        if crate::links::looks_like_link(query) {
            items.insert(
                0,
                CommandItem::new(format!("{LINK_PREFIX}{query}"), t!("switcher-open-link"))
                    .group(t!("switcher-group-link"))
                    .icon(LucideIcon::Link),
            );
        }
        // "ada: running late" sends without going there (#1702).
        if let Some((row, text)) = send_target(query, &self.model, |id| settings.guards(id))
            && !(settings.secret_check && crate::channel::mentions_secret(&text))
        {
            let id = format!("{SEND_PREFIX}{}:{text}", row.id);
            let name = row.real_name.as_ref().unwrap_or(&row.name).to_string();
            items.insert(
                0,
                CommandItem::new(id, t!("switcher-send-to", name = name, text = text))
                    .group(t!("switcher-group-send"))
                    .icon(LucideIcon::Send)
                    .description(t!("switcher-send-stay")),
            );
        }
        if !query.is_empty() {
            let label = t!("switcher-search-messages", query = query.to_string());
            items.push(
                CommandItem::new(format!("{SEARCH_PREFIX}{query}"), label)
                    .group(t!("switcher-group-messages"))
                    .icon(LucideIcon::Search),
            );
        }
        if self.elsewhere.can_create {
            items.extend(create_item(query, &self.model));
        }
        // Pinned searches, one Enter from running (#1592).
        for pin in &settings.pinned_searches {
            let (name, lower) = (settings.search_name(pin), pin.to_lowercase());
            // A named search is found by its name too (#1884).
            let named = name.is_some_and(|name| name.to_lowercase().contains(wanted));
            if lower == wanted || !(lower.contains(wanted) || named) {
                continue;
            }
            let pin = SharedString::from(pin.clone());
            let id = format!("{SEARCH_PREFIX}{pin}");
            let name = name.map(|name| SharedString::from(name.to_owned()));
            let label = name.clone().unwrap_or_else(|| pin.clone());
            let item = CommandItem::new(id, label)
                .group(t!("switcher-group-pinned-searches"))
                .icon(LucideIcon::Pin);
            items.push(match name {
                Some(_) => item.description(pin),
                None => item,
            });
        }
        if wanted.is_empty() {
            // Conversations closed this session, first in the empty
            // switcher (#1736); typing finds the person anyway.
            let closed = self.elsewhere.closed.iter().take(5).map(|(user, name)| {
                CommandItem::new(format!("{CLOSED_PREFIX}{user}"), name.clone())
                    .group(t!("switcher-group-closed"))
                    .icon(LucideIcon::RotateCcw)
            });
            items.splice(0..0, closed);
            return;
        }
        // Recent searches the typed words find, once something is typed:
        // the empty switcher stays about channels.
        let pinned = |search: &str| {
            let mut pins = settings.pinned_searches.iter();
            pins.any(|pin| pin.to_lowercase() == search)
        };
        let recent = settings.recent_searches.iter().filter(|search| {
            let search = search.to_lowercase();
            search != wanted && search.contains(wanted) && !pinned(&search)
        });
        items.extend(recent.take(3).map(|search| {
            CommandItem::new(format!("{SEARCH_PREFIX}{search}"), search.clone())
                .group(t!("switcher-group-recent-searches"))
                .icon(LucideIcon::Clock)
        }));
        // Threads opened lately whose first words match (#1636).
        let threads = self.elsewhere.threads.iter().enumerate();
        let threads = threads.filter(|(_, thread)| {
            let words = thread.excerpt.to_lowercase();
            wanted.split_whitespace().all(|word| words.contains(word))
        });
        items.extend(threads.take(3).map(|(index, thread)| {
            CommandItem::new(format!("{THREAD_PREFIX}{index}"), thread.excerpt.clone())
                .group(t!("switcher-group-recent-threads"))
                .icon(LucideIcon::MessageSquareText)
                .description(thread.channel_name.clone())
        }));
    }

    /// Takes a new sidebar snapshot. The rows are rebuilt now only while
    /// the switcher is open; closed, the next opening builds them (#787).
    pub fn set_model(&mut self, model: &SidebarModel, cx: &mut Context<Self>) {
        self.model = model.clone();
        self.places = None;
        if self.list.handle.is_open() {
            self.refresh(cx);
        } else {
            self.stale = true;
        }
    }

    /// Takes what the window gathered of other teams, recent channels and
    /// other servers, as the switcher opens.
    pub fn set_elsewhere(&mut self, elsewhere: Elsewhere, cx: &mut Context<Self>) {
        // Opened again with nothing new to list: the rows are as they were
        // (#793).
        if self.elsewhere == elsewhere && !self.stale {
            return;
        }
        if self.elsewhere.teams != elsewhere.teams || self.elsewhere.servers != elsewhere.servers {
            self.places = None;
        }
        self.elsewhere = elsewhere;
        self.refresh(cx);
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Rows renamed, tagged (#1598) or noted (#1765) since the sidebar
        // last changed.
        let aliases = crate::user_notes::aliases(cx);
        let tags = crate::user_notes::tags(cx);
        let notes = crate::user_notes::person_notes(cx);
        if aliases != self.aliases || tags != self.tags || notes != self.notes {
            crate::sidebar::name_rows(&mut self.model, &aliases);
            crate::sidebar::tag_rows(&mut self.model, &tags);
            (self.aliases, self.tags, self.notes) = (aliases, tags, notes);
            self.places = None;
            self.stale = true;
        }
        if self.stale {
            self.refresh(cx);
        }
        self.list.open(window, cx);
        crate::perf::switcher_opened();
        cx.notify();
    }

    /// Opens the switcher to pick a channel for `pick`.
    pub fn open_to(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = pick.placeholder();
        self.forwarding = Some(pick);
        self.refresh(cx);
        self.list.command.update(cx, |state, cx| {
            state.set_placeholder(placeholder, window, cx)
        });
        self.open(window, cx);
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.all_servers = false;
        // Setting the field's text sends no query event, so the rows are
        // listed again here: the next opening shows them for no query, not
        // the last pick's matches.
        self.query = SharedString::default();
        self.list.command.update(cx, |state, cx| {
            state.set_query("", window, cx);
            state.set_placeholder(t!("switcher-placeholder"), window, cx);
        });
        // Rebuilt at the next opening, not in the frame that switches
        // channel (#793): the pick changes the selection and the recent
        // channels, so those rows would be rebuilt again then anyway.
        self.stale = true;
    }

    /// Direct messages lead with the person's avatar; mention counts sit
    /// at the trailing edge, after the team a row from another names as its
    /// description.
    fn install_slots(
        command: &Entity<CommandState>,
        model: &SidebarModel,
        trailing: Vec<(SharedString, usize)>,
        colors: Vec<(SharedString, crate::sidebar::ColorTag)>,
        cx: &mut App,
    ) {
        // Direct messages lead with the person's avatar and presence (#135),
        // unless a draft's pencil stands in for it.
        let people: Vec<(SharedString, SharedString, Option<Presence>, SharedString)> = model
            .rows()
            .filter(|row| {
                !model.drafted.contains(&row.id) || model.selected.as_ref() == Some(&row.id)
            })
            .filter_map(|row| match row.kind {
                ChannelKind::Direct { presence } => Some((
                    row.id.clone(),
                    row.name.clone(),
                    style::shown_presence(presence, row.tag),
                    row.person.clone().unwrap_or_default(),
                )),
                _ => None,
            })
            .collect();
        // A bot or guest's direct message is tagged, as the official
        // switcher does.
        let tags: Vec<(SharedString, crate::profile::AuthorTag)> = model
            .rows()
            .filter_map(|row| Some((row.id.clone(), row.tag?)))
            .collect();
        command.update(cx, |state, cx| {
            state.set_leading(
                move |item, _, cx| {
                    let (id, name, presence, person) =
                        people.iter().find(|(id, ..)| *id == item.value)?;
                    let theme = UiTheme::read(cx);
                    let slot = style::scaled(theme, 18.);
                    Some(
                        div()
                            .relative()
                            .size(slot)
                            .flex_shrink_0()
                            .child(style::with_presence(
                                crate::avatars::small(
                                    id!("switcher.avatar.{id}"),
                                    name,
                                    person,
                                    cx,
                                )
                                .w(slot)
                                .h(slot)
                                .text_size(theme.text(9.)),
                                18.,
                                *presence,
                                theme.colors.popover,
                                cx,
                            ))
                            .into_any_element(),
                    )
                },
                cx,
            );
            state.set_trailing(
                move |item, _, cx| {
                    let theme = UiTheme::read(cx);
                    let tag = of(&tags, &item.value);
                    let mentions = of(&trailing, &item.value);
                    let color = of(&colors, &item.value);
                    if tag.is_none() && mentions.is_none() && color.is_none() {
                        return None;
                    }
                    Some(
                        style::row(theme, 1.5)
                            .children(color.map(|color| color.dot(theme)))
                            .children(tag.map(|tag| crate::profile::author_tag(tag, cx)))
                            .children(mentions.map(|mentions| {
                                style::count_pill(Badge::count(mentions, 99), theme)
                            }))
                            .into_any_element(),
                    )
                },
                cx,
            );
        });
    }

    /// Leaves the switcher for a search of the messages, for what is typed
    /// if anything is.
    fn search_messages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.query.clone();
        self.list.handle.close(window, cx);
        cx.emit(SwitcherEvent::Search(query));
        self.reset(window, cx);
    }

    /// "Search messages" under the empty switcher's list, always in view:
    /// the sidebar's one field opens this for channels and messages alike.
    fn search_row(theme: &UiTheme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let keys = crate::actions::shortcut_for("Search"); // i18n-ignore: a keymap label
        div()
            .p(theme.space(1.))
            .border_t_1()
            .border_color(theme.colors.border)
            .child(
                Button::new("switcher.search")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .w_full()
                    .justify_start()
                    .px(theme.space(2.))
                    .gap(theme.space(2.))
                    .font_weight(gpui_kit::FontWeight::NORMAL)
                    .aria_label(t!("switcher-search"))
                    .child(muted_icon(
                        LucideIcon::TextSearch,
                        style::metrics::ICON,
                        theme,
                    ))
                    .child(div().flex_1().text_left().child(t!("switcher-search")))
                    .when_some(keys.filter(|_| !gpui_kit::is_mobile()), |button, keys| {
                        button.child(crate::ui::kbd::Kbd::new(keys))
                    })
                    .on_click(cx.listener(|this, _, window, cx| this.search_messages(window, cx))),
            )
    }

    /// The dialog element; the window mounts it every frame so focus
    /// returns to the right place when it closes.
    pub fn element(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let popup = self
            .list
            .popup("switcher.popup", cx)
            .key_context("Switcher") // i18n-ignore: a key context
            .on_action(cx.listener(
                |this, _: &crate::actions::OpenResultInNewWindow, window, cx| {
                    this.open_highlighted(SwitcherEvent::PopOut, window, cx)
                },
            ))
            .on_action(
                cx.listener(|this, _: &crate::actions::OpenResultInSplit, window, cx| {
                    this.open_highlighted(SwitcherEvent::OpenInSplit, window, cx)
                }),
            )
            .when(self.forwarding.is_none(), |popup| {
                popup
                    .on_action(cx.listener(|this, _: &crate::actions::Search, window, cx| {
                        this.search_messages(window, cx)
                    }))
                    // Typing adds "Search messages for …" to the list instead.
                    .when(self.query.is_empty(), |popup| {
                        popup.child(Self::search_row(&theme, cx))
                    })
                    .when(!gpui_kit::is_mobile(), |popup| {
                        popup.child(key_hints(&theme))
                    })
            });
        let element = self.list.element("switcher", popup, window, cx);
        if self.list.handle.is_open() {
            element.accessibility_label(t!("keymap-quick-switcher"))
        } else {
            element
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sidebar::{Category, ChannelRow, Presence};

    #[test]
    fn a_send_row_needs_exactly_one_conversation_before_the_colon() {
        let ada = ChannelRow::new(
            "d1",
            "Ada Lovelace",
            ChannelKind::Direct {
                presence: Presence::Online,
            },
        )
        .handle("ada");
        let model = SidebarModel {
            categories: vec![
                Category::new(
                    "channels",
                    "Channels",
                    vec![
                        ChannelRow::new("c1", "Design", ChannelKind::Public).handle("design"),
                        ChannelRow::new("c2", "Design Reviews", ChannelKind::Public)
                            .handle("design-reviews"),
                        ChannelRow::new("c3", "Town Square", ChannelKind::Public)
                            .handle("town-square"),
                        ada.clone(),
                    ],
                ),
                Category::new("favorites", "Favorites", vec![ada]),
            ],
            ..SidebarModel::default()
        };
        let target = |query: &str| {
            send_target(query, &model, |id| id == "c3")
                .map(|(row, text)| (row.id.to_string(), text))
        };
        assert_eq!(
            target("ada: running late"),
            Some(("d1".into(), "running late".into()))
        );
        assert_eq!(target("@ada:  hi "), Some(("d1".into(), "hi".into())));
        // "design" names one channel exactly, though two start with it.
        assert_eq!(
            target("design: ship it"),
            Some(("c1".into(), "ship it".into()))
        );
        assert_eq!(target("design rev: ok"), Some(("c2".into(), "ok".into())));
        assert_eq!(target("des: ambiguous"), None);
        assert_eq!(target("town: guarded"), None);
        assert_eq!(target("ada:"), None);
        assert_eq!(target("nobody: hi"), None);
        assert_eq!(target("https://example.com/a:b"), None);
    }

    #[test]
    fn typed_words_no_channel_has_offer_to_create_one() {
        let model = SidebarModel {
            categories: vec![Category::new(
                "channels",
                "Channels",
                vec![
                    ChannelRow::new("c1", "Town Square", ChannelKind::Public).handle("town-square"),
                ],
            )],
            ..SidebarModel::default()
        };
        let made = create_item(" design reviews ", &model).expect("offered");
        assert_eq!(made.value.as_ref(), "~create:design reviews");
        assert!(create_item("town square", &model).is_none());
        assert!(create_item("Town-Square", &model).is_none());
        assert!(create_item("  ", &model).is_none());
        assert!(create_item("https://example.com/x", &model).is_none());
        // #2170: one or two letters look for a channel; no Create row.
        assert!(create_item("la", &model).is_none());
        assert!(create_item("#ab", &model).is_none());
        assert!(create_item("lab", &model).is_some());
        assert!(create_item(&"x".repeat(65), &model).is_none());
    }

    #[test]
    fn adding_someone_to_a_channel_lists_channels_only() {
        let rows = vec![
            ChannelRow::new("c1", "design", ChannelKind::Public),
            ChannelRow::new("c2", "secret", ChannelKind::Private),
            ChannelRow::new(
                "d1",
                "Ada Lovelace",
                ChannelKind::Direct {
                    presence: Presence::Online,
                },
            ),
        ];
        let model = SidebarModel {
            categories: vec![Category::new("all", "Channels", rows)],
            ..SidebarModel::default()
        };
        let (mut items, _) = places::items(&model, &Elsewhere::default(), "", false);
        only_channels(&model, &mut items);
        let values: Vec<_> = items.iter().map(|item| item.value.to_string()).collect();
        assert_eq!(values.len(), 2, "{values:?}");
        assert!(values.contains(&"c1".to_string()) && values.contains(&"c2".to_string()));
    }
}
