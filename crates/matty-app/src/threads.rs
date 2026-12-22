//! The Threads view (PLAN §4.4, DESIGN.md §4): every thread the user
//! follows, newest activity first, with the selected one open beside the
//! list. It replaces the channel view when the sidebar's Threads row is
//! chosen and never opens the right pane.

use gpui_icons::{LucideIcon, lucide};
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    div, prelude::FluentBuilder as _, px,
};

use crate::channel::ReplySummary;
use crate::right_pane::{RightPaneContent, RightPaneEvent, RightPaneView, ThreadModel};
use crate::settings::{ClockFormat, SettingsChanged, SettingsStore};
use crate::style::{self, TypeStyleExt as _, metrics, scaled};
use crate::t;
use crate::ui::{
    avatar::{Avatar, AvatarSize},
    badge::Badge,
    button::{Button, ButtonSize, ButtonVariant},
    input::{Input, InputEvent, InputState},
    input_group::{InputGroup, InputGroupAddon, InputGroupAddonAlignment, InputGroupButton},
    menu::{MenuItem, MenuState},
    spinner::Spinner,
    theme::UiTheme,
    toggle::{Toggle, ToggleSize},
    toggle_group::{ToggleGroup, ToggleGroupItem},
};

/// One followed thread, as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadRow {
    pub channel_id: SharedString,
    pub thread: ThreadModel,
    pub summary: ReplySummary,
}

impl ThreadRow {
    fn id(&self) -> &SharedString {
        &self.thread.root.id
    }
}

/// How long a read thread goes without a reply before "Unfollow quiet
/// threads" offers to let it go.
pub const QUIET_DAYS: i64 = 30;

/// Whether a thread whose last reply came at `last_at` (ms) is quiet at
/// `now` (ms). A thread with no time is never quiet.
pub fn is_quiet(last_at: i64, now: i64) -> bool {
    last_at > 0 && now - last_at >= QUIET_DAYS * 24 * 60 * 60 * 1000
}

/// The user's followed threads, newest reply first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThreadsModel {
    pub threads: Vec<ThreadRow>,
    pub loading: bool,
    /// The server follows more threads than `threads` lists; reaching the
    /// end of the list pages them in (#122).
    pub more: bool,
    /// The last page failed; the list's last row offers Retry.
    pub failed: bool,
}

impl ThreadsModel {
    /// Threads with replies the user has not read.
    pub fn unread(&self) -> usize {
        self.threads
            .iter()
            .filter(|row| row.summary.unread())
            .count()
    }

    /// Mentions of the user in unread replies, across the threads (#124).
    pub fn mentions(&self) -> usize {
        self.threads
            .iter()
            .map(|row| row.summary.unread_mentions)
            .sum()
    }
}

/// What the view asks the window to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThreadsEvent {
    /// Run the filter words against messages beyond the followed threads.
    Search(SharedString),
    /// The user read every thread; sync marks them on the server.
    MarkAllRead,
    /// The user stopped following `root`.
    Unfollow(SharedString),
    /// "Unfollow quiet threads": the user stopped following these.
    UnfollowMany(Vec<SharedString>),
    /// The thread under `root` opened beside the list; `unread` when it
    /// had replies the user had not read, which opening reads.
    Open { root: SharedString, unread: bool },
    /// The list reached its last row while the server follows more
    /// threads; sync pages them in (#122).
    LoadMore,
    /// Show the thread's root in its channel (#1014).
    OpenInChannel {
        channel: SharedString,
        root: SharedString,
    },
    /// Open the thread in a window of its own, as the official client's
    /// thread menu offers.
    OpenInWindow {
        channel: SharedString,
        root: SharedString,
    },
    /// Copy the root's permalink (#1014).
    CopyLink {
        channel: SharedString,
        root: SharedString,
    },
    /// Read the thread's replies without opening it (#1014).
    Read(SharedString),
    /// Count the thread's newest reply unread again (#1106).
    Unread(SharedString),
    /// Save or unsave the thread's root post (#1106).
    Save { root: SharedString, saved: bool },
}

/// Groups a row with its options button, which shows on hover.
const ROW_GROUP: &str = "threads-row";

/// How close to the end of the list, in pixels, the next page is asked for.
const LOAD_MORE_ROWS: usize = 12;

/// One row of the Threads list.
#[derive(Clone)]
enum ListEntry {
    /// "N snoozed" at the top.
    Snoozed(usize),
    /// The quiet threads' offer to unfollow them.
    Quiet,
    Thread(usize, SharedString),
    /// Under a filtered list: no matches, or load more to search them.
    FilteredEnd(bool),
    /// Loading or Retry while the server has more.
    More,
    /// Every thread is listed.
    End,
}

impl ListEntry {
    fn key(&self) -> SharedString {
        match self {
            Self::Snoozed(_) => "snoozed".into(),
            Self::Quiet => "quiet".into(),
            Self::Thread(_, id) => id.clone(),
            Self::FilteredEnd(_) => "filtered-end".into(),
            Self::More => "more".into(),
            Self::End => "end".into(),
        }
    }
}

/// The longest a picked thread waits for its replies before it shows with
/// its root alone ([`PendingThread`]).
const THREAD_HOLD: std::time::Duration = std::time::Duration::from_millis(150);

/// A thread picked in the list whose replies sync hasn't sent yet. The
/// detail pane keeps the thread it showed (or the "pick a thread" page)
/// and shows the new one whole in the frame its replies come in; after
/// [`THREAD_HOLD`] it shows the root alone, as before.
struct PendingThread {
    root: SharedString,
    _timeout: gpui_kit::Task<()>,
}

pub struct ThreadsView {
    /// Its part in the window's chrome (`crate::chrome`).
    chrome: crate::chrome::PaneChrome,
    model: ThreadsModel,
    selected: Option<SharedString>,
    /// The open thread was marked unread from inside it (#1869): keep it
    /// unread while it stays open, until the user picks it again.
    left_unread: bool,
    unread_only: bool,
    filters_open: bool,
    /// Only threads the user started (#1675).
    mine: bool,
    /// Only threads that mention the user: in the root, or among the
    /// unread replies (#1675).
    mentions: bool,
    /// Leaves out threads a bot or webhook started, unless they mention
    /// the user (#1787).
    no_bots: bool,
    /// The signed-in user's id, for `mine`.
    my_id: SharedString,
    /// The open thread, drawn by the same view as the right pane.
    detail: Entity<RightPaneView>,
    /// The thread `detail` shows. While the selected thread's replies are
    /// on their way ([`PendingThread`]) it is still the one before.
    shown: Option<SharedString>,
    /// A thread picked whose replies sync hasn't sent yet.
    pending: Option<PendingThread>,
    /// A narrow view shows the list or the thread. Explicit expansion is
    /// separate so widening the window restores the split automatically.
    compact: bool,
    expanded: bool,
    /// The list, virtualized: only the rows on screen are built and laid
    /// out, and each row's height is kept once measured, so scrolling a
    /// long list costs what scrolling a short one does.
    list: gpui_kit::ListState,
    /// What the list shows, row by row, as of the last render.
    items: std::rc::Rc<Vec<ListEntry>>,
    /// `items` by identity, to tell the list which rows changed.
    listed: Vec<SharedString>,
    /// A page of threads is on its way (#122).
    loading_more: bool,
    /// A row's options, from its ⋯ button or a right click (#1014).
    row_menu: Entity<MenuState>,
    /// The row the middle button went down on (#1565).
    middle_down: Option<SharedString>,
    /// Whether the user saved a post, for a row menu's Save or Unsave.
    is_saved: Option<SavedLookup>,
    /// Narrows the list to threads whose channel, people or root message
    /// hold the words typed (#1510).
    filter: Entity<InputState>,
    /// Each thread's searchable text, lowercased, built with the model so
    /// filtering doesn't parse every root on every frame.
    haystacks: Vec<String>,
    /// Precomputed plain-text root snippet kept 1:1 with `model.threads`.
    previews: Vec<SharedString>,
    /// The rows Unfollow took out and where they were, for Undo (#1571).
    unfollowed: Vec<(usize, ThreadRow)>,
    /// Snoozed threads show in the list, each saying when it comes back
    /// (#1640).
    show_snoozed: bool,
    /// Redraws the list when the next snoozed thread comes back.
    snooze_wake: Option<(i64, gpui_kit::Task<()>)>,
    /// "Threads here" (#1696): only this channel's threads, by id, with
    /// its name for the line that says so.
    channel: Option<(SharedString, SharedString)>,
}

/// Answers whether the user saved the post with this id.
pub type SavedLookup = std::rc::Rc<dyn Fn(&str, &gpui_kit::App) -> bool>;

impl EventEmitter<ThreadsEvent> for ThreadsView {}

impl ThreadsView {
    pub fn new(
        model: ThreadsModel,
        me: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.subscribe(
            &SettingsStore::global(cx),
            |_, _, _: &SettingsChanged, cx| cx.notify(),
        )
        .detach();
        let detail = cx.new(|cx| RightPaneView::new(me, window, cx));
        cx.subscribe(&detail, |this, _, event: &RightPaneEvent, _| {
            if matches!(event, RightPaneEvent::MarkUnread(_)) {
                this.left_unread = true;
            }
        })
        .detach();
        let filter =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("threads-filter-placeholder")));
        cx.subscribe(&filter, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        let mut this = Self {
            chrome: Default::default(),
            model: ThreadsModel::default(),
            selected: None,
            shown: None,
            pending: None,
            left_unread: false,
            unread_only: false,
            filters_open: false,
            mine: false,
            mentions: false,
            no_bots: false,
            my_id: SharedString::default(),
            detail,
            compact: false,
            expanded: false,
            list: {
                let list = gpui_kit::ListState::new(0, gpui_kit::ListAlignment::Top, px(400.));
                // Scrolling the list draws it again without rendering the
                // view; near its end, the view renders to ask for more.
                let view = cx.weak_entity();
                list.set_scroll_handler(move |event, _, cx| {
                    if event.visible_range.end + LOAD_MORE_ROWS >= event.count {
                        view.update(cx, |_, cx| cx.notify()).ok();
                    }
                });
                list
            },
            items: std::rc::Rc::default(),
            listed: Vec::new(),
            loading_more: false,
            row_menu: cx.new(|cx| MenuState::new([], cx).compact().consume_dismissing_press()),
            middle_down: None,
            is_saved: None,
            filter,
            haystacks: Vec::new(),
            previews: Vec::new(),
            unfollowed: Vec::new(),
            show_snoozed: false,
            snooze_wake: None,
            channel: None,
        };
        cx.observe_global::<crate::thread_snooze::ThreadSnooze>(|_, cx| cx.notify())
            .detach();
        this.set_model(model, cx);
        this
    }

    /// Where a row menu learns whether the thread's root is saved.
    pub fn set_saved_lookup(&mut self, lookup: SavedLookup) {
        self.is_saved = Some(lookup);
    }

    pub fn model(&self) -> &ThreadsModel {
        &self.model
    }

    /// Replaces the list and keeps the selection when its thread is still
    /// there. Nothing opens by itself: a thread opens, and its replies are
    /// read, only when the user picks it
    /// (docs/specs/sidebar-places-and-switching.md §1).
    pub fn set_model(&mut self, model: ThreadsModel, cx: &mut Context<Self>) {
        self.model = model;
        self.haystacks = self.model.threads.iter().map(haystack).collect();
        self.previews = self
            .model
            .threads
            .iter()
            .map(|row| snippet(&row.thread.root.body).into())
            .collect();
        self.loading_more = false;
        let keep = self
            .selected
            .as_ref()
            .filter(|id| self.model.threads.iter().any(|row| row.id() == *id))
            .cloned();
        // New replies to the open thread are not read here: the list may be
        // behind a channel or another window. The window knows, and hands
        // over the thread it shows as read ([`Self::reading`]).
        if keep.is_none() {
            self.select(None, cx);
        }
        cx.notify();
        self.unfollow_quiet_by_themselves(cx);
    }

    /// With "Unfollow quiet threads by themselves" (#1899), once a day:
    /// the quiet threads go, except those the user brought back before.
    fn unfollow_quiet_by_themselves(&mut self, cx: &mut Context<Self>) {
        if crate::offline() || self.model.threads.is_empty() {
            return;
        }
        let Some(store) = SettingsStore::try_global(cx) else {
            return;
        };
        let today = crate::clock::now().date().to_string();
        let (on, done, kept) = {
            let settings = store.read(cx).get();
            (
                settings.auto_unfollow_quiet,
                settings.quiet_unfollowed_on == today,
                settings.keep_followed.clone(),
            )
        };
        if !on || done {
            return;
        }
        store.update(cx, |store, cx| {
            store.update(cx, |settings| settings.quiet_unfollowed_on = today)
        });
        let quiet: Vec<SharedString> = self
            .quiet(cx)
            .into_iter()
            .filter(|root| !kept.iter().any(|kept| kept == root.as_ref()))
            .collect();
        self.unfollow(quiet, cx);
    }

    /// Undo on "Unfollowed thread" (#1571): the row is back where it was
    /// until the server's list follows.
    pub fn restore(&mut self, root: &str, cx: &mut Context<Self>) {
        let Some(at) = self.unfollowed.iter().position(|(_, row)| row.id() == root) else {
            return;
        };
        let (index, row) = self.unfollowed.remove(at);
        if self.model.threads.iter().any(|shown| shown.id() == root) {
            return;
        }
        let index = index.min(self.model.threads.len());
        self.haystacks
            .insert(index.min(self.haystacks.len()), haystack(&row));
        self.previews.insert(
            index.min(self.previews.len()),
            snippet(&row.thread.root.body).into(),
        );
        self.model.threads.insert(index, row);
        cx.notify();
    }

    /// Arriving at Threads starts with no thread open, so nothing is read
    /// before the user picks one.
    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.select(None, cx);
    }

    fn select(&mut self, id: Option<SharedString>, cx: &mut Context<Self>) {
        let changed = self.selected != id;
        if changed {
            self.left_unread = false;
            self.pending = None;
        }
        self.selected = id.clone();
        let row = id.and_then(|id| self.model.threads.iter_mut().find(|row| *row.id() == id));
        let Some(row) = row else {
            self.expanded = false;
            self.shown = None;
            self.detail
                .update(cx, |pane, cx| pane.set_content(None, cx));
            cx.notify();
            return;
        };
        // Opening a thread reads its replies, unless the user just marked
        // it unread from inside (#1869).
        let unread = row.summary.unread() && !self.left_unread;
        if unread {
            row.summary.mark_read();
        }
        let root = row.id().clone();
        // A thread whose replies aren't here yet keeps what the pane shows
        // until sync sends them, rather than its root alone for a frame or
        // two; the window hands over a thread kept from before at once.
        let thread = row.thread.clone();
        let waits = thread.replies.is_empty() && thread.reply_count > 0;
        if changed && waits {
            let timeout = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(THREAD_HOLD).await;
                this.update(cx, |this, cx| this.show_pending(cx)).ok();
            });
            self.pending = Some(PendingThread {
                root: root.clone(),
                _timeout: timeout,
            });
        } else if changed {
            self.show(thread, cx);
        }
        if changed || unread {
            cx.emit(ThreadsEvent::Open { root, unread });
        }
        cx.notify();
    }

    /// The open thread, whose new replies are read while the user sees
    /// it; none once it was marked unread from inside (#1869).
    pub fn reading(&self) -> Option<&SharedString> {
        self.selected.as_ref().filter(|_| !self.left_unread)
    }

    /// Picks `root` as a click on its row does.
    #[cfg(test)]
    pub(crate) fn pick_for_tests(&mut self, root: &str, cx: &mut Context<Self>) {
        self.left_unread = false;
        self.select(Some(root.to_owned().into()), cx);
    }

    /// The open thread's root, for the window to open it in sync again
    /// when the view comes back.
    pub fn selected(&self) -> Option<&SharedString> {
        self.selected.as_ref()
    }

    /// The pane the open thread is drawn in, for the window to handle its
    /// replies and actions as it does the right pane's.
    pub fn detail(&self) -> &Entity<RightPaneView> {
        &self.detail
    }

    /// Sync's latest of the open thread, with its replies.
    pub fn set_thread(&mut self, thread: ThreadModel, cx: &mut Context<Self>) {
        if self.selected.as_ref() != Some(&thread.root.id) {
            return;
        }
        if self.pending.take().is_some() || self.shown.as_ref() != Some(&thread.root.id) {
            self.show(thread, cx);
        } else {
            self.detail
                .update(cx, |pane, cx| pane.set_thread(thread, cx));
        }
    }

    /// Shows `thread` in the detail pane.
    fn show(&mut self, thread: ThreadModel, cx: &mut Context<Self>) {
        self.shown = Some(thread.root.id.clone());
        let content = Some(RightPaneContent::Thread(std::rc::Rc::new(thread)));
        self.detail
            .update(cx, |pane, cx| pane.set_content(content, cx));
        cx.notify();
    }

    /// The pending thread's replies took too long: it shows with what the
    /// list has of it, and they follow when they come.
    fn show_pending(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = self.pending.take() else {
            return;
        };
        if let Some(thread) = self
            .model
            .threads
            .iter()
            .find(|row| *row.id() == pending.root)
            .map(|row| row.thread.clone())
        {
            self.show(thread, cx);
        }
    }

    /// The thread the detail pane shows, which a held pick can leave behind
    /// the selected one for a moment.
    pub fn shown(&self) -> Option<&SharedString> {
        self.shown.as_ref()
    }

    /// Asks for the next page when the list's end is in reach and nothing
    /// stops it (#122). Before the list is laid out its scroll is unknown,
    /// so the check waits a frame.
    fn request_more(&mut self, filtered: bool, window: &mut Window, cx: &mut Context<Self>) {
        // A filtered list is short, so its end is always in reach: paging
        // waits for the user to ask (#1510).
        if !self.model.more || self.model.failed || self.loading_more || filtered {
            return;
        }
        // Before the list is laid out its scroll is unknown, so the check
        // waits a frame.
        if self.list.viewport_bounds().size.height <= px(0.) {
            window.request_animation_frame();
            return;
        }
        let top = self.list.logical_scroll_top().item_ix;
        if self.items.len().saturating_sub(top) > LOAD_MORE_ROWS {
            return;
        }
        self.loading_more = true;
        cx.emit(ThreadsEvent::LoadMore);
    }

    /// Tells the list which of its rows changed since the last render: the
    /// run between the rows that stayed at the start and those that stayed
    /// at the end. Rows paged in at the end, or one unfollowed, keep the
    /// rest measured and the list where it was.
    fn sync_list(&mut self, items: Vec<ListEntry>) {
        let keys: Vec<SharedString> = items.iter().map(ListEntry::key).collect();
        if keys != self.listed {
            let old = &self.listed;
            let start = old.iter().zip(&keys).take_while(|(a, b)| a == b).count();
            let end = old[start..]
                .iter()
                .rev()
                .zip(keys[start..].iter().rev())
                .take_while(|(a, b)| a == b)
                .count();
            self.list
                .splice(start..old.len() - end, keys.len() - start - end);
            self.listed = keys;
        }
        self.items = std::rc::Rc::new(items);
    }

    /// Row `index` of the list.
    fn list_entry(&mut self, index: usize, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let theme = UiTheme::read(cx).clone();
        let items = self.items.clone();
        let entry = match items.get(index) {
            Some(ListEntry::Snoozed(count)) => Some(self.snoozed_row(*count, cx)),
            Some(ListEntry::Quiet) => self.quiet_row(cx),
            Some(ListEntry::Thread(ix, _)) => self.model.threads.get(*ix).map(|row| {
                let preview = self
                    .previews
                    .get(*ix)
                    .map(SharedString::as_ref)
                    .unwrap_or("");
                self.row(row, preview, cx).into_any_element()
            }),
            Some(ListEntry::FilteredEnd(none)) => self.filtered_end(*none, cx),
            Some(ListEntry::More) => self.more_row(cx),
            Some(ListEntry::End) => self.end_row(cx),
            None => None,
        };
        // The list's padding and the gap between rows ride on the rows.
        div()
            .when(index == 0, |row| row.pt(theme.space(2.)))
            .pb(if index + 1 == items.len() {
                theme.space(2.)
            } else {
                theme.space(0.5)
            })
            .children(entry)
            .into_any_element()
    }

    fn more_row(&self, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        if !self.model.more {
            return None;
        }
        let theme = UiTheme::read(cx).clone();
        let row = div()
            .flex()
            .items_center()
            .justify_center()
            .gap(theme.space(2.))
            .px(theme.space(3.))
            .py(theme.space(3.))
            .text_size(theme.text(12.))
            .text_color(theme.colors.muted_foreground)
            .debug_selector(|| "threads.more".into());
        Some(if self.model.failed {
            row.child(t!("threads-more-failed"))
                .child(
                    div().debug_selector(|| "threads.more.retry".into()).child(
                        Button::new("threads.more.retry")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .label(t!("threads-retry"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.model.failed = false;
                                this.loading_more = true;
                                cx.emit(ThreadsEvent::LoadMore);
                                cx.notify();
                            })),
                    ),
                )
                .into_any_element()
        } else {
            row.child(
                Spinner::new("threads.more.spinner")
                    .label(t!("threads-loading-more"))
                    .size(px(14.)),
            )
            .child(t!("threads-loading-more-text"))
            .into_any_element()
        })
    }

    /// The filter's words, lowercased (#1510).
    fn query(&self, cx: &App) -> String {
        self.filter.read(cx).value().trim().to_lowercase()
    }

    /// Who is signed in, for Mine.
    pub fn set_my_id(&mut self, id: SharedString) {
        self.my_id = id;
    }

    /// Shows only `channel`'s threads (#1696), or every channel's again
    /// with `None`.
    pub fn set_channel(
        &mut self,
        channel: Option<(SharedString, SharedString)>,
        cx: &mut Context<Self>,
    ) {
        self.channel = channel;
        cx.notify();
    }

    /// Whether `row` passes the Mine and Mentions switches and the channel
    /// "Threads here" chose.
    fn narrows_to(&self, row: &ThreadRow) -> bool {
        self.channel
            .as_ref()
            .is_none_or(|(id, _)| row.thread.channel_id == *id)
            && (!self.mine || row.thread.root.author_id == self.my_id)
            && (!self.mentions || row.summary.unread_mentions > 0 || row.thread.root.mentions_me)
            && (!self.no_bots
                || !crate::right_pane::by_bot(&row.thread.root)
                || row.summary.unread_mentions > 0
                || row.thread.root.mentions_me)
    }

    /// One of the switches beside the filter field.
    fn narrow_toggle(
        &self,
        id: &'static str,
        text: gpui_kit::AnyElement,
        label: SharedString,
        on: bool,
        set: fn(&mut Self, bool),
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        use crate::ui::tooltip::AnchoredTooltip as _;
        let theme = UiTheme::read(cx).clone();
        let tip = label.clone();
        let view = cx.entity().downgrade();
        Toggle::new(id)
            .size(ToggleSize::Sm)
            .h(scaled(&theme, 30.))
            .px(theme.space(2.5))
            .aria_label(label)
            .pressed(on)
            .when(on, |toggle| toggle.bg(theme.colors.accent))
            .on_change(move |&pressed, _, cx| {
                view.update(cx, |this, cx| {
                    set(this, pressed);
                    cx.notify();
                })
                .ok();
            })
            .child(text)
            .anchored_tooltip(move |_, cx| crate::ui::tooltip::text_tooltip(tip.clone(), cx))
    }

    /// The filter field under the header, with a button that clears it.
    fn filter_row(&self, filtering: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let label = t!("threads-filter-placeholder");
        let mut field = InputGroup::new(
            "threads.filter-text",
            Input::new(&self.filter).aria_label(label),
        )
        .addon(
            InputGroupAddon::new("threads.filter-text.icon").child(
                lucide(LucideIcon::Search)
                    .size(scaled(&theme, metrics::ICON_SMALL))
                    .text_color(theme.colors.muted_foreground),
            ),
        )
        .h(scaled(&theme, 30.));
        if filtering {
            let clear = t!("threads-filter-clear");
            field = field.addon(
                InputGroupAddon::new("threads.filter-text.clear")
                    .align(InputGroupAddonAlignment::InlineEnd)
                    .button(
                        InputGroupButton::new("threads.filter-text.clear")
                            .aria_label(clear)
                            .child(
                                lucide(LucideIcon::X)
                                    .size(scaled(&theme, metrics::ICON_SMALL))
                                    .text_color(theme.colors.muted_foreground),
                            )
                            .on_click({
                                let view = cx.entity().downgrade();
                                move |_, window, cx| {
                                    view.update(cx, |this, cx| {
                                        this.filter.update(cx, |filter, cx| {
                                            filter.set_value("", window, cx)
                                        });
                                        cx.notify();
                                    })
                                    .ok();
                                }
                            }),
                    ),
            );
        }
        // "Threads here" (#1696): which channel, and a way back to all.
        let channel = self.channel.as_ref().map(|(_, name)| {
            div()
                .flex()
                .items_center()
                .gap(theme.space(1.))
                .min_w_0()
                .text_size(theme.text(12.))
                .text_color(theme.colors.muted_foreground)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(t!("threads-channel-only", channel = name.to_string())),
                )
                .child(
                    Button::new("threads.channel.all")
                        .variant(ButtonVariant::Link)
                        .size(ButtonSize::Sm)
                        .label(t!("threads-channel-all"))
                        .on_click(cx.listener(|this, _, _, cx| this.set_channel(None, cx))),
                )
        });
        let active = [self.mine, self.mentions, self.no_bots]
            .into_iter()
            .filter(|on| *on)
            .count();
        let fields = div()
            .flex()
            .items_center()
            .gap(theme.space(2.))
            .child(div().flex_1().min_w_0().child(field))
            .child(
                style::filters("threads.filters", self.filters_open, active, &theme).on_change(
                    cx.listener(|this, &open, _, cx| {
                        this.filters_open = open;
                        cx.notify();
                    }),
                ),
            );
        let options = self.filters_open.then(|| {
            div()
                .flex()
                .items_center()
                .flex_wrap()
                .gap(theme.space(1.))
                .child(self.narrow_toggle(
                    "threads.filter.mine",
                    t!("threads-filter-mine").into_any_element(),
                    t!("threads-filter-mine-label"),
                    self.mine,
                    |this, on| this.mine = on,
                    cx,
                ))
                .child(self.narrow_toggle(
                    "threads.filter.mentions",
                    t!("threads-filter-mentions").into_any_element(),
                    t!("threads-filter-mentions-label"),
                    self.mentions,
                    |this, on| this.mentions = on,
                    cx,
                ))
                .child(
                    self.narrow_toggle(
                        "threads.filter.no-bots",
                        lucide(LucideIcon::BotOff)
                            .size(theme.text(14.))
                            .text_color(theme.colors.foreground)
                            .into_any_element(),
                        t!("threads-filter-no-bots-label"),
                        self.no_bots,
                        |this, on| this.no_bots = on,
                        cx,
                    ),
                )
        });
        div()
            .flex_shrink_0()
            .px(scaled(&theme, metrics::GUTTER))
            .py(theme.space(2.))
            .border_b(style::hairline())
            .border_color(theme.colors.border)
            .flex()
            .flex_col()
            .gap(theme.space(1.))
            .child(fields)
            .children(options)
            .children(channel)
    }

    fn clear_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.unread_only = false;
        self.mine = false;
        self.mentions = false;
        self.no_bots = false;
        self.channel = None;
        self.filter.update(cx, |filter, cx| {
            filter.set_value("", window, cx);
            filter.focus(window, cx);
        });
        cx.notify();
    }

    fn search_button(cx: &mut Context<Self>) -> Button {
        Button::new("threads.search")
            .variant(ButtonVariant::Link)
            .size(ButtonSize::Sm)
            .label(t!("threads-search"))
            .on_click(cx.listener(|this, _, _, cx| {
                let query: SharedString = this.filter.read(cx).value().trim().to_owned().into();
                cx.emit(ThreadsEvent::Search(query));
            }))
    }

    /// Under a filtered list: the filter sees only the threads loaded so
    /// far, so while the server has more it offers to load them (#1510).
    fn filtered_end(
        &self,
        no_matches: bool,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        if !self.model.more {
            return None;
        }
        if self.loading_more || self.model.failed {
            return self.more_row(cx);
        }
        let theme = UiTheme::read(cx).clone();
        let row = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(theme.space(1.))
            .px(theme.space(3.))
            .py(theme.space(4.))
            .text_size(theme.text(12.))
            .text_color(theme.colors.muted_foreground)
            .debug_selector(|| "threads.filtered-end".into())
            .when(no_matches, |row| {
                row.child(
                    div()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .child(t!("threads-no-match")),
                )
            });
        Some(
            row.child(t!(
                "threads-filter-loaded",
                count = self.model.threads.len()
            ))
            .child(
                div()
                    .debug_selector(|| "threads.filter.load-more".into())
                    .child(
                        Button::new("threads.filter.load-more")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .label(t!("threads-filter-load-more"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.loading_more = true;
                                cx.emit(ThreadsEvent::LoadMore);
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element(),
        )
    }

    /// Under the last thread once none are left to load: where older
    /// conversations are, as the web app's Threads list ends.
    fn end_row(&self, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        if self.model.more || self.unread_only {
            return None;
        }
        let theme = UiTheme::read(cx).clone();
        Some(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(theme.space(1.))
                .px(theme.space(3.))
                .py(theme.space(4.))
                .text_size(theme.text(12.))
                .text_color(theme.colors.muted_foreground)
                .debug_selector(|| "threads.end".into())
                .child(
                    div()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .child(t!("threads-end")),
                )
                .child(Self::search_button(cx))
                .into_any_element(),
        )
    }

    /// Atop the list while some read threads have had no reply in
    /// [`QUIET_DAYS`]: how many, and Unfollow, which lets them all go with
    /// one Undo. Offline it waits, rather than half-finish.
    fn quiet_row(&self, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        if crate::offline() {
            return None;
        }
        let count = self.quiet(cx).len();
        if count == 0 {
            return None;
        }
        let theme = UiTheme::read(cx).clone();
        Some(
            div()
                .flex()
                .items_center()
                .gap(theme.space(1.5))
                .px(theme.space(5.))
                .pb(theme.space(1.))
                .type_style(style::META, &theme)
                .text_color(theme.colors.muted_foreground)
                .child(
                    lucide(LucideIcon::BellMinus)
                        .size(scaled(&theme, metrics::ICON_SMALL))
                        .text_color(theme.colors.muted_foreground),
                )
                .child(div().min_w_0().truncate().child(t!(
                    "threads-quiet-count",
                    count = count,
                    days = QUIET_DAYS
                )))
                .child(
                    Button::new("threads.unfollow-quiet")
                        .variant(ButtonVariant::Link)
                        .size(ButtonSize::Xs)
                        .label(t!("threads-unfollow-quiet"))
                        .on_click(cx.listener(|this, _, _, cx| this.unfollow_quiet(cx))),
                )
                .into_any_element(),
        )
    }

    /// Atop the list while threads are snoozed: how many, and a button
    /// that shows or hides them (#1640).
    fn snoozed_row(&self, count: usize, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let theme = UiTheme::read(cx).clone();
        div()
            .flex()
            .items_center()
            .gap(theme.space(1.5))
            .px(theme.space(5.))
            .pb(theme.space(1.))
            .type_style(style::META, &theme)
            .text_color(theme.colors.muted_foreground)
            .child(
                lucide(LucideIcon::AlarmClock)
                    .size(scaled(&theme, metrics::ICON_SMALL))
                    .text_color(theme.colors.muted_foreground),
            )
            .child(t!("threads-snoozed-count", count = count))
            .child(
                Button::new("threads.snoozed.toggle")
                    .variant(ButtonVariant::Link)
                    .size(ButtonSize::Xs)
                    .label(if self.show_snoozed {
                        t!("threads-snoozed-hide")
                    } else {
                        t!("threads-snoozed-show")
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_snoozed = !this.show_snoozed;
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    /// Redraws the list when the next snoozed thread comes back.
    fn wake_for_snoozes(&mut self, now_ms: i64, cx: &mut Context<Self>) {
        let Some(next) = crate::thread_snooze::next_wake(now_ms, cx) else {
            self.snooze_wake = None;
            return;
        };
        if self.snooze_wake.as_ref().is_some_and(|(at, _)| *at == next) {
            return;
        }
        let wait = std::time::Duration::from_millis((next - now_ms).max(0) as u64 + 500);
        let timer = cx.background_executor().timer(wait);
        let task = cx.spawn(async move |this, cx| {
            timer.await;
            this.update(cx, |this, cx| {
                this.snooze_wake = None;
                cx.notify();
            })
            .ok();
        });
        self.snooze_wake = Some((next, task));
    }

    /// The loaded threads with no reply in [`QUIET_DAYS`]: read, and
    /// neither pinned nor snoozed.
    fn quiet(&self, cx: &App) -> Vec<SharedString> {
        let now = crate::clock::now().timestamp().as_millisecond();
        self.model
            .threads
            .iter()
            .filter(|row| {
                let root = row.id().as_ref();
                !row.summary.unread()
                    && is_quiet(row.summary.last_at, now)
                    && crate::thread_snooze::pinned_at(root, cx).is_none()
                    && crate::thread_snooze::until(root, now, cx).is_none()
            })
            .map(|row| row.id().clone())
            .collect()
    }

    /// Unfollows every quiet thread at once, with one Undo for them all.
    fn unfollow_quiet(&mut self, cx: &mut Context<Self>) {
        let quiet = self.quiet(cx);
        self.unfollow(quiet, cx);
    }

    /// Unfollows `quiet`, with one Undo for them all.
    fn unfollow(&mut self, quiet: Vec<SharedString>, cx: &mut Context<Self>) {
        if quiet.is_empty() {
            return;
        }
        let mut unfollowed = Vec::new();
        let mut index = 0;
        while index < self.model.threads.len() {
            if quiet.contains(self.model.threads[index].id()) {
                let row = self.model.threads.remove(index);
                if index < self.haystacks.len() {
                    self.haystacks.remove(index);
                }
                if index < self.previews.len() {
                    self.previews.remove(index);
                }
                // Where it sat in the full list, so Undo, restoring in
                // this order, puts each back in place.
                unfollowed.push((index + unfollowed.len(), row));
            } else {
                index += 1;
            }
        }
        self.unfollowed = unfollowed;
        if self.selected.as_ref().is_some_and(|id| quiet.contains(id)) {
            self.selected = None;
        }
        cx.emit(ThreadsEvent::UnfollowMany(quiet));
        cx.notify();
    }

    fn mark_all_read(&mut self, cx: &mut Context<Self>) {
        // "Threads here" marks that channel's threads only (#1807).
        if let Some((channel, _)) = self.channel.clone() {
            for row in &mut self.model.threads {
                if row.thread.channel_id == channel && row.summary.unread() {
                    row.summary.mark_read();
                    cx.emit(ThreadsEvent::Read(row.id().clone()));
                }
            }
            cx.notify();
            return;
        }
        for row in &mut self.model.threads {
            row.summary.mark_read();
        }
        cx.emit(ThreadsEvent::MarkAllRead);
        cx.notify();
    }

    /// Unread threads the header's button would mark: all of them, or
    /// with "Threads here" on, that channel's.
    fn markable(&self) -> usize {
        match &self.channel {
            Some((channel, _)) => self
                .model
                .threads
                .iter()
                .filter(|row| row.thread.channel_id == *channel && row.summary.unread())
                .count(),
            None => self.model.unread(),
        }
    }

    /// Gives the view its part in the window's chrome.
    pub fn set_chrome(
        &mut self,
        chrome: crate::chrome::PaneChrome,
        width: gpui_kit::Pixels,
        cx: &mut Context<Self>,
    ) {
        let compact = width
            < scaled(
                UiTheme::read(cx),
                metrics::THREADS_LIST_WIDTH + crate::settings::RIGHT_PANE_MIN,
            );
        if self.chrome != chrome || self.compact != compact {
            self.chrome = chrome;
            self.compact = compact;
            cx.notify();
        }
    }

    pub(crate) fn toggle_expanded(&mut self, cx: &mut Context<Self>) {
        if self.selected.is_some() && !self.compact {
            self.expanded = !self.expanded;
            cx.notify();
        }
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let unread = self.markable();
        let here = self.channel.as_ref().map(|(_, name)| name.to_string());
        let filter: SharedString = if self.unread_only { "unread" } else { "all" }.into();
        let item = |id: &'static str, value: &'static str, text: SharedString| {
            ToggleGroupItem::new(id, value)
                .aria_label(text.clone())
                .px(theme.space(2.5))
                .child(text)
        };
        div()
            .flex_shrink_0()
            .min_h(scaled(&theme, metrics::HEADER_HEIGHT))
            .px(scaled(&theme, metrics::GUTTER))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(theme.space(3.))
            .border_b(style::hairline())
            .border_color(theme.colors.border)
            .child(
                crate::chrome::exclude_from_drag(div())
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(theme.space(3.))
                    .child(
                        div()
                            .type_style(style::TITLE, &theme)
                            .text_color(theme.colors.foreground)
                            .child(t!("threads-title")),
                    )
                    .child(
                        ToggleGroup::new("threads.filter")
                            .aria_label(t!("threads-filter"))
                            .segmented(true)
                            .value([filter])
                            .item(item("threads.filter.all", "all", t!("threads-filter-all")))
                            .item(if unread > 0 {
                                let label = t!("threads-unread-count", count = unread);
                                ToggleGroupItem::new("threads.filter.unread", "unread")
                                    .aria_label(label.clone())
                                    .px(theme.space(2.5))
                                    .child(style::tipped(
                                        "threads.filter.unread.tip",
                                        label,
                                        t!("threads-filter-unread-count", count = unread),
                                    ))
                            } else {
                                item(
                                    "threads.filter.unread",
                                    "unread",
                                    t!("threads-filter-unread"),
                                )
                            })
                            .on_change({
                                let view = cx.entity().downgrade();
                                move |values: &[SharedString], _, cx| {
                                    let unread_only =
                                        values.first().is_some_and(|value| value == "unread");
                                    view.update(cx, |this, cx| {
                                        this.unread_only = unread_only;
                                        cx.notify();
                                    })
                                    .ok();
                                }
                            }),
                    ),
            )
            .when(unread > 0, |this| {
                // An icon, so the header fits beside a thread in longer
                // languages (#568); the words are in its tooltip and name.
                let label = match here {
                    Some(channel) => t!("threads-mark-here-read", channel = channel),
                    None => t!("threads-mark-all-read"),
                };
                let button = style::tipped(
                    "threads.mark-all-read.tip",
                    label.clone(),
                    Button::new("threads.mark-all-read")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Icon)
                        .aria_label(label)
                        .child(
                            lucide(LucideIcon::CheckCheck)
                                .size(scaled(&theme, metrics::ICON))
                                .text_color(theme.colors.muted_foreground),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.mark_all_read(cx))),
                );
                this.child(crate::chrome::exclude_from_drag(div()).child(button))
            })
    }

    /// What the detail side shows before a thread is picked: like the
    /// official client, it says how many threads have unread replies and
    /// offers to show only those.
    fn pick_a_thread(&self, indices: &[usize], cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let unread = indices
            .iter()
            .filter(|&&ix| self.model.threads[ix].summary.unread())
            .count();
        let state = if indices.is_empty() {
            style::empty_state(
                LucideIcon::Search,
                t!("threads-search-title"),
                t!("threads-search-hint"),
                cx,
            )
            .content(gpuicn::empty::EmptyContent::new().child(Self::search_button(cx)))
        } else if unread == 0 {
            style::empty_state(
                LucideIcon::MessageSquareText,
                t!("threads-pick"),
                t!("threads-pick-hint"),
                cx,
            )
        } else {
            // The next step, one click on (#2171): the first unread thread
            // in the list's order, and, from All, only the unread ones.
            let first = indices
                .iter()
                .map(|&ix| &self.model.threads[ix])
                .find(|row| row.summary.unread())
                .map(|row| row.id().clone());
            let open = first.map(|root| {
                Button::new("threads.open-first-unread")
                    .variant(ButtonVariant::Default)
                    .size(ButtonSize::Sm)
                    .label(t!("threads-open-first-unread"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.left_unread = false;
                        this.select(Some(root.clone()), cx);
                    }))
            });
            let show = (!self.unread_only).then(|| {
                Button::new("threads.show-unread")
                    .variant(ButtonVariant::Outline)
                    .size(ButtonSize::Sm)
                    .label(t!("threads-show-unread"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.unread_only = true;
                        cx.notify();
                    }))
            });
            let theme = UiTheme::read(cx).clone();
            style::empty_state(
                LucideIcon::MessageSquareText,
                t!("threads-catch-up"),
                t!("threads-catch-up-hint", count = unread),
                cx,
            )
            .content(
                gpuicn::empty::EmptyContent::new().child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(theme.space(3.))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .justify_center()
                                .gap(theme.space(2.))
                                .children(open)
                                .children(show),
                        )
                        .child(
                            div()
                                .type_style(style::META, &theme)
                                .text_color(theme.colors.muted_foreground)
                                .child(t!("threads-pick-hint")),
                        ),
                ),
            )
        };
        let theme = UiTheme::read(cx);
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(theme.space(6.))
            .child(state)
            .into_any_element()
    }

    /// Opens the options of the thread under `root` at `at`.
    fn open_row_menu(
        &mut self,
        root: &SharedString,
        at: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(row) = self.model.threads.iter().find(|row| row.id() == root) else {
            return;
        };
        let view = cx.entity().downgrade();
        let saved = self
            .is_saved
            .as_ref()
            .is_some_and(|is_saved| is_saved(row.id(), cx));
        let emit = |id: &'static str, label: SharedString, event: ThreadsEvent| {
            let view = view.clone();
            let item = MenuItem::new(id, label).on_click(move |_, _, cx| {
                view.update(cx, |this, cx| this.on_row_menu(event.clone(), cx))
                    .ok();
            });
            match id {
                "threads.row.open-in-channel" => item.icon(LucideIcon::MessageSquareShare),
                "threads.row.open-in-window" => item.icon(LucideIcon::AppWindow),
                "threads.row.copy-link" => item.icon(LucideIcon::Link),
                "threads.row.read" => item.icon(LucideIcon::CheckCheck),
                "threads.row.unread" => item.icon(LucideIcon::MailOpen),
                "threads.row.save" => item.icon(crate::channel::save_icon(saved)),
                "threads.row.unfollow" => item.icon(crate::channel::follow_icon(true)),
                _ => item,
            }
        };
        let (channel, root) = (row.channel_id.clone(), row.id().clone());
        let mut items = vec![
            emit(
                "threads.row.open-in-channel",
                t!("threads-open-in-channel"),
                ThreadsEvent::OpenInChannel {
                    channel: channel.clone(),
                    root: root.clone(),
                },
            ),
            emit(
                "threads.row.copy-link",
                t!("threads-copy-link"),
                ThreadsEvent::CopyLink {
                    channel: channel.clone(),
                    root: root.clone(),
                },
            ),
        ];
        // A phone has one window.
        if !gpui_kit::is_mobile() {
            items.insert(
                1,
                emit(
                    "threads.row.open-in-window",
                    t!("threads-open-in-window"),
                    ThreadsEvent::OpenInWindow {
                        channel: channel.clone(),
                        root: root.clone(),
                    },
                ),
            );
        }
        items.push(if row.summary.unread() {
            emit(
                "threads.row.read",
                t!("threads-mark-read"),
                ThreadsEvent::Read(root.clone()),
            )
        } else {
            emit(
                "threads.row.unread",
                t!("threads-mark-unread"),
                ThreadsEvent::Unread(root.clone()),
            )
        });
        items.push(emit(
            "threads.row.save",
            if saved {
                t!("threads-unsave")
            } else {
                t!("threads-save")
            },
            ThreadsEvent::Save {
                root: root.clone(),
                saved: !saved,
            },
        ));
        if crate::thread_snooze::editable(cx) {
            let pin_root = root.to_string();
            items.push(if crate::thread_snooze::pinned_at(&root, cx).is_some() {
                MenuItem::new("threads.row.unpin", t!("threads-unpin"))
                    .icon(crate::channel::pin_icon(true))
                    .on_click(move |_, _, cx| crate::thread_snooze::set_pin(&pin_root, None, cx))
            } else {
                MenuItem::new("threads.row.pin", t!("threads-pin"))
                    .icon(crate::channel::pin_icon(false))
                    .on_click(move |_, _, cx| {
                        let now = jiff::Timestamp::now().as_millisecond();
                        crate::thread_snooze::set_pin(&pin_root, Some(now), cx)
                    })
            });
            let now = crate::clock::now();
            items.push(
                if crate::thread_snooze::until(&root, now.timestamp().as_millisecond(), cx)
                    .is_some()
                {
                    let root = root.to_string();
                    MenuItem::new("threads.row.unsnooze", t!("threads-unsnooze"))
                        .icon(LucideIcon::AlarmClockOff)
                        .on_click(move |_, _, cx| crate::thread_snooze::set(&root, None, cx))
                } else {
                    let choices = crate::nudges::After::offered(&now)
                        .into_iter()
                        .map(|after| {
                            let (root, until) = (root.to_string(), after.due_ms(&now));
                            MenuItem::new(
                                gpui_kit::ElementId::Name(
                                    format!("threads.row.snooze.{}", after.key()).into(),
                                ),
                                after.label(&now),
                            )
                            .on_click(move |_, _, cx| {
                                crate::thread_snooze::set(&root, Some(until), cx)
                            })
                        })
                        .collect::<Vec<_>>();
                    MenuItem::submenu("threads.row.snooze", t!("threads-snooze"), choices)
                        .icon(LucideIcon::AlarmClock)
                },
            );
        }
        items.push(MenuItem::separator());
        items.push(emit(
            "threads.row.unfollow",
            t!("threads-unfollow"),
            ThreadsEvent::Unfollow(root.clone()),
        ));
        crate::pointer_menu::open_at(&self.row_menu, root, items, at, window, cx);
    }

    fn on_row_menu(&mut self, event: ThreadsEvent, cx: &mut Context<Self>) {
        match &event {
            ThreadsEvent::Read(root) => {
                if let Some(row) = self.model.threads.iter_mut().find(|row| row.id() == root) {
                    row.summary.unread_replies = 0;
                    row.summary.unread_mentions = 0;
                }
            }
            ThreadsEvent::Unread(root) => {
                if let Some(row) = self.model.threads.iter_mut().find(|row| row.id() == root) {
                    row.summary.unread_replies = row.summary.unread_replies.max(1);
                }
            }
            ThreadsEvent::Unfollow(root) => {
                if let Some(index) = self.model.threads.iter().position(|row| row.id() == root) {
                    let row = self.model.threads.remove(index);
                    if index < self.haystacks.len() {
                        self.haystacks.remove(index);
                    }
                    if index < self.previews.len() {
                        self.previews.remove(index);
                    }
                    // Only the latest has an Undo.
                    self.unfollowed = vec![(index, row)];
                }
                if self.selected.as_ref() == Some(root) {
                    self.selected = None;
                }
            }
            _ => {}
        }
        cx.emit(event);
        cx.notify();
    }

    fn row(
        &self,
        row: &ThreadRow,
        preview: &str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let clock = ClockFormat::current(cx);
        let root = &row.thread.root;
        let selected = self.selected.as_ref() == Some(row.id());
        let id = row.id().clone();
        let id_for_badge = id.clone();
        let (menu_id, context_id) = (id.clone(), id.clone());
        let (press_id, release_id) = (id.clone(), id.clone());
        let thread_channel = row.channel_id.clone();
        let initial = root.author.to_string();
        // The row's own name and color tag, as the sidebar shows them
        // (#1845).
        let channel =
            crate::user_notes::own_name(&row.channel_id, row.thread.place(), cx).to_string();
        let tag_dot = crate::user_notes::tag_dot(&row.channel_id, cx);
        let replies = replies_label(&row.summary);
        let unread = row.summary.unread();
        let mentions = row.summary.unread_mentions;
        let pinned = crate::thread_snooze::pinned_at(id.as_ref(), cx).is_some();
        let now = crate::clock::now();
        let snoozed =
            crate::thread_snooze::until(id.as_ref(), now.timestamp().as_millisecond(), cx)
                .and_then(|until| crate::scheduled::when(until, &now, clock))
                .map(|(day, date, time)| {
                    t!("threads-snoozed-until", day = day, date = date, time = time)
                });
        let id_for_waiting = id.clone();
        let waiting = crate::nudges::due(id.as_ref(), cx).map(|due_ms| {
            if due_ms <= now.timestamp().as_millisecond() {
                t!("nudge-marker-due")
            } else {
                let when = crate::scheduled::when_label(due_ms, &now, clock);
                t!("nudge-marker-tip", when = when.to_string())
            }
        });
        div()
            .id(gpui_kit::ElementId::Name(format!("threads.{id}").into()))
            .role(gpui_kit::Role::Button)
            .aria_label(t!(
                "threads-row-label",
                author = root.author.to_string(),
                replies = replies.to_string(),
                mentions = mentions,
                channel = channel.clone()
            ))
            .mx(theme.space(2.))
            .px(theme.space(3.))
            .py(theme.space(2.5))
            .rounded(theme.radius.md)
            .flex()
            .gap(theme.space(3.))
            .cursor_pointer()
            .when(selected, |this| this.bg(theme.colors.accent))
            .when(!selected, |this| {
                this.hover(|style| style.bg(theme.colors.accent.opacity(0.6)))
            })
            .group(ROW_GROUP)
            .relative()
            .on_mouse_down(
                gpui_kit::MouseButton::Right,
                cx.listener(move |this, event: &gpui_kit::MouseDownEvent, window, cx| {
                    this.open_row_menu(&context_id, event.position, window, cx)
                }),
            )
            // A middle click opens the thread in a window of its own
            // (#1565), as one on a sidebar row or a thread footer does;
            // the list stays as it was and nothing is read.
            .on_mouse_down(
                gpui_kit::MouseButton::Middle,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.middle_down = Some(press_id.clone());
                }),
            )
            .on_mouse_up(
                gpui_kit::MouseButton::Middle,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if this.middle_down.take().as_ref() == Some(&release_id) {
                        cx.emit(ThreadsEvent::OpenInWindow {
                            channel: thread_channel.clone(),
                            root: release_id.clone(),
                        });
                    }
                }),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.left_unread = false;
                this.select(Some(id.clone()), cx);
                this.detail.update(cx, |detail, cx| detail.focus_reply(cx));
            }))
            .child(
                div()
                    .absolute()
                    .top(theme.space(1.))
                    .right(theme.space(2.))
                    .invisible()
                    .group_hover(ROW_GROUP, |style| style.visible())
                    .child(
                        Button::new(gpui_kit::ElementId::Name(
                            format!("threads.{}.options", row.id()).into(),
                        ))
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::IconSm)
                        .aria_label(t!("threads-options"))
                        .child(
                            lucide(LucideIcon::Ellipsis)
                                .size(scaled(&theme, metrics::ICON_SMALL))
                                .text_color(theme.colors.foreground),
                        )
                        .opens_menu()
                        .on_click(cx.listener(
                            move |this, event: &gpui_kit::ClickEvent, window, cx| {
                                cx.stop_propagation();
                                this.open_row_menu(&menu_id, event.position(), window, cx)
                            },
                        )),
                    ),
            )
            .child(crate::avatars::with_picture(
                Avatar::new(gpui_kit::ElementId::Name(
                    format!("threads.{}.avatar", row.id()).into(),
                ))
                .size(AvatarSize::Default)
                .initials(initial)
                .aria_label(root.author.clone()),
                &root.author_id,
                cx,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(theme.space(1.))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(theme.space(1.5))
                            .when(pinned, |line| {
                                line.child(
                                    div()
                                        .flex_shrink_0()
                                        .self_center()
                                        .debug_selector(|| "threads.row.pinned".into())
                                        .child(
                                            lucide(LucideIcon::Pin)
                                                .size(scaled(&theme, metrics::ICON_TINY))
                                                .text_color(theme.colors.muted_foreground),
                                        ),
                                )
                            })
                            .child(
                                div()
                                    .type_style(style::UI_STRONG, &theme)
                                    .text_color(theme.colors.foreground)
                                    .child(root.author.clone()),
                            )
                            .children(tag_dot.map(|dot| dot.self_center()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .type_style(style::META, &theme)
                                    .text_color(theme.colors.muted_foreground)
                                    .child(t!("threads-in-channel", channel = channel.clone())),
                            )
                            .child(
                                // The options button takes its place on hover.
                                div()
                                    .type_style(style::META, &theme)
                                    .text_color(theme.colors.muted_foreground)
                                    .group_hover(ROW_GROUP, |style| style.invisible())
                                    .child(last_reply_ago(
                                        &row.summary,
                                        &crate::clock::now(),
                                        clock,
                                    )),
                            ),
                    )
                    .child(
                        // Two whole lines, the second ending in an ellipsis
                        // (#2142): a fixed height cut the second line
                        // mid-glyph.
                        div()
                            .type_style(style::UI, &theme)
                            .line_clamp(2)
                            .text_ellipsis()
                            .text_color(theme.colors.muted_foreground)
                            .child(root_preview(root, preview, &theme)),
                    )
                    // What is new, when the thread's replies are here
                    // (#2171): the latest one, on a line.
                    .children(latest_reply(row).map(|(author, text)| {
                        div()
                            .debug_selector(|| "threads.row.latest".into())
                            .flex()
                            .gap(theme.space(1.))
                            .min_w_0()
                            .type_style(style::META, &theme)
                            .text_color(theme.colors.muted_foreground)
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                    .text_color(theme.colors.foreground)
                                    .child(t!("threads-latest-by", name = author.to_string())),
                            )
                            .child(div().flex_1().min_w_0().truncate().child(text))
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(theme.space(2.))
                            .pt(theme.space(0.5))
                            .child(
                                crate::avatars::group(
                                    &format!("threads.{}.people", row.id()),
                                    row.summary.participants.iter().zip(
                                        row.summary
                                            .participant_ids
                                            .iter()
                                            .map(SharedString::as_ref)
                                            .chain(std::iter::repeat("")),
                                    ),
                                    cx,
                                )
                                .max(3),
                            )
                            .child(
                                div()
                                    .type_style(
                                        if unread {
                                            style::UI_STRONG
                                        } else {
                                            style::META
                                        },
                                        &theme,
                                    )
                                    .text_color(if unread {
                                        crate::contrast::new_replies(&theme.colors)
                                    } else {
                                        theme.colors.muted_foreground
                                    })
                                    .child(replies),
                            )
                            // A reply reminder on the root (#1746), as its
                            // message shows it.
                            .children(waiting.map(|tip| {
                                style::tipped(
                                    gpui_kit::ElementId::Name(
                                        format!("threads.{id_for_waiting}.waiting").into(),
                                    ),
                                    tip,
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(theme.space(1.))
                                        .type_style(style::META, &theme)
                                        .text_color(theme.colors.muted_foreground)
                                        .child(
                                            lucide(LucideIcon::AlarmClock)
                                                .size(scaled(&theme, metrics::ICON_TINY))
                                                .text_color(theme.colors.muted_foreground),
                                        )
                                        .child(t!("nudge-marker")),
                                )
                            })),
                    )
                    .children(snoozed.map(|snoozed| {
                        div()
                            .flex()
                            .items_center()
                            .gap(theme.space(1.))
                            .type_style(style::META, &theme)
                            .text_color(theme.colors.muted_foreground)
                            .child(
                                lucide(LucideIcon::AlarmClock)
                                    .size(scaled(&theme, metrics::ICON_SMALL))
                                    .text_color(theme.colors.muted_foreground),
                            )
                            .child(snoozed)
                    })),
            )
            .when(mentions > 0, |this| {
                // Mentions show as a channel row shows them: a count pill
                // in place of the unread dot.
                this.child(
                    div()
                        .flex_shrink_0()
                        .group_hover(ROW_GROUP, |style| style.invisible())
                        .debug_selector(move || format!("threads.{}.mentions", id_for_badge))
                        .child(
                            Badge::count(mentions, 99)
                                .h(theme.space(4.5))
                                .min_w(theme.space(4.5))
                                .px(theme.space(1.5))
                                .text_size(theme.text(11.))
                                .line_height(theme.text(11.)),
                        ),
                )
            })
            .when(unread && mentions == 0, |this| {
                this.child(
                    div()
                        .flex_shrink_0()
                        .group_hover(ROW_GROUP, |style| style.invisible())
                        .mt(theme.space(1.5))
                        .size(theme.space(2.))
                        .rounded_full()
                        .bg(theme.colors.primary),
                )
            })
    }

    fn empty(&self, filtered: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (title, description) =
            if !self.query(cx).is_empty() || self.channel.is_some() || self.no_bots {
                (t!("threads-no-match"), t!("threads-no-match-hint"))
            } else if self.mentions {
                (
                    t!("threads-empty-mentions"),
                    t!("threads-empty-mentions-hint"),
                )
            } else if self.mine {
                (t!("threads-empty-mine"), t!("threads-empty-mine-hint"))
            } else if self.unread_only {
                (t!("threads-empty-unread"), t!("threads-empty-unread-hint"))
            } else {
                (t!("threads-empty"), t!("threads-empty-hint"))
            };
        let theme = UiTheme::read(cx).clone();
        let actions = gpuicn::empty::EmptyContent::new()
            .when(filtered || self.unread_only, |actions| {
                actions.child(
                    Button::new("threads.reset")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .label(t!("threads-clear-filters"))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.clear_filters(window, cx)),
                        ),
                )
            })
            .when(self.compact || self.selected.is_some(), |actions| {
                actions.child(Self::search_button(cx))
            });
        div()
            .id("threads.empty")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .p(theme.space(4.))
            .child(div().flex_1())
            .child(
                div().flex_shrink_0().child(
                    style::empty_state(LucideIcon::MessagesSquare, title, description, cx)
                        .content(actions),
                ),
            )
            .child(div().flex_1())
    }
}

/// What a row says of its replies: how many are unread, or how many
/// there are once all are read (#124).
fn replies_label(summary: &ReplySummary) -> SharedString {
    match summary.unread_replies {
        0 => t!("threads-replies", count = summary.count),
        n => t!("threads-new-replies", count = n),
    }
}

/// When a thread last moved, the way Mattermost's Threads list says it:
/// "5 minutes ago", "yesterday", "last week". Falls back to the reply
/// footer's time or day when the moment is unknown.
fn last_reply_ago(summary: &ReplySummary, now: &jiff::Zoned, clock: ClockFormat) -> SharedString {
    ago(summary.last_at, now).unwrap_or_else(|| summary.last_reply_label(clock))
}

/// How long before `now` the moment `millis` (Unix milliseconds) was, as
/// Mattermost's lists say it: "now", "5 minutes ago", "yesterday", "last
/// week". `None` when the moment is unknown.
pub(crate) fn ago(millis: i64, now: &jiff::Zoned) -> Option<SharedString> {
    if millis <= 0 {
        return None;
    }
    let at = jiff::Timestamp::from_millisecond(millis).ok()?;
    let seconds = now.timestamp().as_second() - at.as_second();
    if seconds < 60 {
        return Some(t!("threads-ago-now"));
    }
    if seconds < 60 * 60 {
        return Some(t!("threads-ago-minutes", count = seconds / 60));
    }
    if seconds < 24 * 60 * 60 {
        return Some(t!("threads-ago-hours", count = seconds / (60 * 60)));
    }
    let then = at.to_zoned(now.time_zone().clone()).date();
    let days = i64::from(
        now.date()
            .since(then)
            .map(|span| span.get_days())
            .unwrap_or_default(),
    );
    Some(if days < 7 {
        t!("threads-ago-days", count = days.max(1))
    } else if days < 30 {
        t!("threads-ago-weeks", count = days / 7)
    } else if days < 365 {
        t!("threads-ago-months", count = (days / 30).max(1))
    } else {
        t!("threads-ago-years", count = days / 365)
    })
}

/// What a row shows of its root: the first line of its message, or for a
/// root with no text, its first file's name and size, or its first message
/// attachment's title and text, as Mattermost's Threads list does.
fn root_preview(
    root: &crate::channel::Post,
    preview: &str,
    theme: &UiTheme,
) -> gpui_kit::AnyElement {
    if !preview.is_empty() {
        return div().child(preview.to_owned()).into_any_element();
    }
    if let Some(file) = root.files.first() {
        return div()
            .flex()
            .items_center()
            .gap(theme.space(1.5))
            .child(
                lucide(crate::attachments::icon_for(&file.name))
                    .size(scaled(theme, metrics::ICON_SMALL))
                    .text_color(theme.colors.muted_foreground)
                    .flex_shrink_0(),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.colors.foreground)
                    .child(file.name.clone()),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .type_style(style::META, theme)
                    .child(crate::attachments::format_size(file.size)),
            )
            .into_any_element();
    }
    let attachment = root.embeds.iter().find_map(|embed| match embed {
        crate::embeds::Embed::Attachment(card) => Some(card),
        _ => None,
    });
    let Some(card) = attachment else {
        return div().into_any_element();
    };
    let heading = [&card.author, &card.title]
        .into_iter()
        .filter(|part| !part.is_empty())
        .map(SharedString::as_ref)
        .collect::<Vec<_>>()
        .join(": ");
    let text = [&card.text, &card.pretext]
        .into_iter()
        .map(|text| snippet(text))
        .find(|text| !text.is_empty())
        .unwrap_or_default();
    div()
        .flex()
        .flex_col()
        .when(!heading.is_empty(), |card| {
            card.child(
                div()
                    .truncate()
                    .text_color(theme.colors.foreground)
                    .child(heading),
            )
        })
        .when(!text.is_empty(), |card| {
            card.child(div().truncate().child(text))
        })
        .into_any_element()
}

/// What the filter searches in `row`, lowercased: its channel's name, its
/// people's names and its root message (#1510). A concealed burn-on-read
/// root's text stays out, as in Find.
fn haystack(row: &ThreadRow) -> String {
    let root = &row.thread.root;
    let body = if root.burn == Some(crate::channel::Burn::Concealed) {
        String::new()
    } else {
        crate::channel::plain_text(&root.body)
    };
    format!(
        "{}\n{}\n{}\n{}",
        row.thread.channel_name,
        root.author,
        row.summary.participants.join("\n"),
        body
    )
    .to_lowercase()
}

/// Whether `haystack` holds every word of `query` (lowercased).
fn matches_filter(haystack: &str, query: &str) -> bool {
    query.split_whitespace().all(|word| haystack.contains(word))
}

/// The first line of a Markdown body as plain text, for a list row.
/// An unread thread's newest reply, when its replies are cached: who
/// wrote it and its first plain line (#2171).
fn latest_reply(row: &ThreadRow) -> Option<(SharedString, String)> {
    if !row.summary.unread() {
        return None;
    }
    let reply = row.thread.replies.last()?;
    let text = snippet(&reply.body);
    (!text.is_empty()).then(|| (reply.author.clone(), text))
}

fn snippet(body: &str) -> String {
    let line = body
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("```"))
        .unwrap_or("");
    // Rendered as the message would be, so entities read as characters and
    // HTML stays text, as in Mattermost.
    crate::channel::plain_text(line).trim().to_string()
}

impl Render for ThreadsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let single = self.compact || self.expanded;
        let show_detail = self.selected.is_some() && self.shown.is_some();
        let detail_chrome = if single {
            self.chrome
        } else {
            crate::chrome::PaneChrome {
                controls: self.chrome.controls,
                drag: self.chrome.drag,
                // Mentions and Saved at the window's edge, as beside a
                // channel (#2162).
                destinations: self.chrome.destinations,
                ..Default::default()
            }
        };
        self.detail.update(cx, |detail, cx| {
            detail.set_chrome(detail_chrome, cx);
            detail.set_expanded(self.expanded && !self.compact, cx);
        });
        if single && show_detail {
            return div()
                .size_full()
                .child(crate::main_window::cached_pane(&self.detail));
        }
        let theme = UiTheme::read(cx).clone();
        let query = self.query(cx);
        let filtering = !query.is_empty();
        let narrowed = self.mine || self.mentions || self.no_bots || self.channel.is_some();
        let filtered = filtering || narrowed;
        let now_ms = jiff::Timestamp::now().as_millisecond();
        self.wake_for_snoozes(now_ms, cx);
        let mut snoozed = 0;
        let mut row_indices: Vec<usize> = self
            .model
            .threads
            .iter()
            .enumerate()
            .zip(&self.haystacks)
            .filter(|((_, row), _)| !self.unread_only || row.summary.unread())
            .filter(|((_, row), _)| self.narrows_to(row))
            .filter(|(_, haystack)| matches_filter(haystack, &query))
            // A filter finds snoozed threads too, as it is a search.
            .filter(|((_, row), _)| {
                let away = crate::thread_snooze::until(row.id(), now_ms, cx).is_some();
                snoozed += usize::from(away);
                !away || self.show_snoozed || filtering
            })
            .map(|((ix, _), _)| ix)
            .collect();
        // Pinned threads first, the latest pinned on top (#1646); the
        // rest keep the server's order, newest reply first.
        row_indices.sort_by_key(|&ix| {
            std::cmp::Reverse(
                crate::thread_snooze::pinned_at(self.model.threads[ix].id(), cx)
                    .unwrap_or(i64::MIN),
            )
        });
        let mut items = Vec::with_capacity(row_indices.len() + 4);
        if snoozed > 0 && !filtering {
            items.push(ListEntry::Snoozed(snoozed));
        }
        if !filtered && self.quiet_row(cx).is_some() {
            items.push(ListEntry::Quiet);
        }
        let empty = row_indices.is_empty() && snoozed == 0;
        items.extend(
            row_indices
                .iter()
                .map(|&ix| ListEntry::Thread(ix, self.model.threads[ix].id().clone())),
        );
        if filtered {
            if self.filtered_end(empty, cx).is_some() {
                items.push(ListEntry::FilteredEnd(empty));
            }
        } else {
            if self.more_row(cx).is_some() {
                items.push(ListEntry::More);
            }
            if self.end_row(cx).is_some() {
                items.push(ListEntry::End);
            }
        }
        self.sync_list(items);
        self.request_more(filtered, window, cx);
        let list = div()
            .when(self.compact, |list| list.w_full())
            .when(!self.compact, |list| {
                list.w(scaled(&theme, metrics::THREADS_LIST_WIDTH))
            })
            .flex_shrink_0()
            .h_full()
            .flex()
            .flex_col()
            .border_r(style::hairline())
            .border_color(theme.colors.border)
            .child({
                let header = self.header(cx);
                let mut chrome = self.chrome;
                // Beside the detail side, the window controls end its top
                // row, at the window's edge, thread open or not.
                if !self.compact {
                    chrome.controls = false;
                    chrome.destinations = false;
                }
                crate::chrome::frame("threads.header", chrome, header, window, cx)
            })
            .child(self.filter_row(filtering, cx))
            .child(
                if row_indices.is_empty() && snoozed == 0 && !(filtered && self.model.more) {
                    self.empty(filtered, cx).into_any_element()
                } else {
                    div()
                        .id("threads.list")
                        .flex_1()
                        .min_h_0()
                        .child(
                            gpui_kit::list(
                                self.list.clone(),
                                cx.processor(|this, index, _, cx| this.list_entry(index, cx)),
                            )
                            .size_full(),
                        )
                        .into_any_element()
                },
            );
        div()
            .size_full()
            .min_w_0()
            .flex()
            .bg(theme.colors.background)
            .child(list)
            .child(crate::pointer_menu::host(
                &self.row_menu,
                t!("threads-options"),
            ))
            .when(!self.compact, |row| {
                row.child(div().flex_1().min_w_0().h_full().child(if show_detail {
                    crate::main_window::cached_pane(&self.detail)
                } else {
                    // An empty top row over the picker, as the thread's
                    // header would be, holds the window controls and drags
                    // the window.
                    let top = div()
                        .h(scaled(&theme, metrics::HEADER_HEIGHT))
                        .border_b(style::hairline())
                        .border_color(theme.colors.border);
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .child(crate::chrome::frame(
                            "threads.pick.header",
                            detail_chrome,
                            top,
                            window,
                            cx,
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .child(self.pick_a_thread(&row_indices, cx)),
                        )
                        .into_any_element()
                }))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn a_thread_is_quiet_after_thirty_days_without_a_reply() {
        let day = 24 * 60 * 60 * 1000;
        let now = 1_000 * day;
        assert!(is_quiet(now - 30 * day, now));
        assert!(!is_quiet(now - 29 * day, now));
        assert!(!is_quiet(0, now));
    }

    #[test]
    fn rows_say_how_long_ago_the_thread_moved() {
        let now: jiff::Zoned = "2026-12-01T12:00:00+00:00[UTC]".parse().unwrap();
        let ago = |at: &str| {
            let at: jiff::Zoned = at.parse().unwrap();
            let summary = ReplySummary {
                count: 1,
                last_time: 0,
                last_day: "Monday".into(),
                last_at: at.timestamp().as_millisecond(),
                participants: Vec::new(),
                participant_ids: Vec::new(),
                following: true,
                unread_replies: 0,
                unread_mentions: 0,
            };
            last_reply_ago(&summary, &now, ClockFormat::TwentyFourHour).to_string()
        };
        assert_eq!(ago("2026-12-01T11:59:30+00:00[UTC]"), "now");
        assert_eq!(ago("2026-12-01T11:55:00+00:00[UTC]"), "5 minutes ago");
        assert_eq!(ago("2026-12-01T09:00:00+00:00[UTC]"), "3 hours ago");
        assert_eq!(ago("2026-11-30T09:00:00+00:00[UTC]"), "yesterday");
        assert_eq!(ago("2026-11-27T09:00:00+00:00[UTC]"), "4 days ago");
        assert_eq!(ago("2026-11-22T09:00:00+00:00[UTC]"), "last week");
        assert_eq!(ago("2026-11-10T09:00:00+00:00[UTC]"), "3 weeks ago");
        assert_eq!(ago("2026-09-01T09:00:00+00:00[UTC]"), "3 months ago");
    }

    /// #122: a list that ends short of the server's threads asks for the
    /// next page once, shows its progress, and after a failure waits for
    /// Retry.
    /// #1899: with the setting on, quiet read threads go once a day,
    /// except one the user brought back before.
    #[gpui_kit::test]
    fn quiet_threads_are_unfollowed_by_themselves_once_a_day(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let long_ago = crate::clock::now().timestamp().as_millisecond() - 40 * 24 * 60 * 60 * 1000;
        let mut model = crate::preview::threads();
        for row in &mut model.threads {
            row.summary.last_at = long_ago;
            row.summary.unread_replies = 0;
            row.summary.unread_mentions = 0;
        }
        let roots: Vec<SharedString> = model.threads.iter().map(|row| row.id().clone()).collect();
        assert!(roots.len() >= 2);
        let kept = roots[0].clone();
        cx.update(|cx| {
            SettingsStore::global(cx).update(cx, |store, cx| {
                store.update(cx, |settings| {
                    settings.auto_unfollow_quiet = true;
                    settings.keep_followed(std::slice::from_ref(&kept));
                })
            })
        });
        let window =
            cx.add_window(|window, cx| ThreadsView::new(ThreadsModel::default(), "me", window, cx));
        let view = window.root(cx).unwrap();
        let unfollowed = Rc::new(RefCell::new(Vec::new()));
        cx.update(|cx| {
            let unfollowed = unfollowed.clone();
            cx.subscribe(&view, move |_, event: &ThreadsEvent, _| {
                if let ThreadsEvent::UnfollowMany(roots) = event {
                    unfollowed.borrow_mut().push(roots.clone());
                }
            })
            .detach();
        });
        cx.update(|cx| view.update(cx, |view, cx| view.set_model(model.clone(), cx)));
        cx.run_until_parked();
        cx.update(|cx| view.update(cx, |view, cx| view.set_model(model.clone(), cx)));
        cx.run_until_parked();
        let unfollowed = unfollowed.borrow();
        assert_eq!(unfollowed.len(), 1, "once a day");
        assert_eq!(unfollowed[0], roots[1..].to_vec());
    }

    /// `n` threads, the preview's over and over, each its own.
    fn many_threads(n: usize) -> ThreadsModel {
        let base = crate::preview::threads();
        let threads = (0..n)
            .map(|index| {
                let mut row = base.threads[index % base.threads.len()].clone();
                row.thread.root.id = format!("t{index}").into();
                row
            })
            .collect();
        ThreadsModel { threads, ..base }
    }

    /// The thread rows drawn in the last frame.
    fn drawn_rows(cx: &mut gpui_kit::VisualTestContext) -> Vec<String> {
        use gpui_kit::test::TestQueryExt as _;
        cx.update(|window, _| {
            window
                .elements()
                .into_iter()
                // Each row draws its author's avatar under its own id.
                .filter_map(|element| match element.path().last() {
                    Some(gpui_kit::ElementId::Name(name)) if name.starts_with("threads.t") => {
                        name.strip_suffix(".avatar").map(ToString::to_string)
                    }
                    _ => None,
                })
                .collect()
        })
    }

    /// A long list builds and lays out only the rows on screen, so a
    /// frame of scrolling costs the same with 300 threads as with 10.
    #[gpui_kit::test]
    fn a_long_list_builds_only_the_rows_on_screen(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let window =
            cx.add_window(|window, cx| ThreadsView::new(many_threads(300), "me", window, cx));
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        for _ in 0..2 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.run_until_parked();
        }
        let drawn = drawn_rows(&mut cx);
        assert!(
            drawn.iter().any(|row| row == "threads.t0"),
            "the first row shows"
        );
        assert!(
            (1..60).contains(&drawn.len()),
            "{} of 300 rows drawn",
            drawn.len()
        );
    }

    /// A thread picked before its replies are here keeps the thread the
    /// pane shows, rather than its root alone for a frame or two, and
    /// shows whole when they come; without them in time, it shows with
    /// what the list has of it.
    #[gpui_kit::test]
    fn a_picked_thread_shows_once_its_replies_come(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let mut model = many_threads(3);
        // t1 and t2 come from the server without their replies.
        for row in &mut model.threads[1..] {
            row.thread.replies.clear();
        }
        let full = |id: &str| {
            let mut thread = many_threads(3)
                .threads
                .iter()
                .find(|row| row.id().as_ref() == id)
                .unwrap()
                .thread
                .clone();
            thread.root.id = id.into();
            thread
        };
        let window = cx.add_window(|window, cx| ThreadsView::new(model, "me", window, cx));
        let view = window.root(cx).unwrap();
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        let shown = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| view.read(cx).shown().map(ToString::to_string))
        };
        let pick = |id: &str, cx: &mut gpui_kit::VisualTestContext| {
            let id = SharedString::from(id.to_string());
            cx.update(|_, cx| view.update(cx, |view, cx| view.select(Some(id), cx)));
        };

        pick("t0", &mut cx);
        assert_eq!(
            shown(&mut cx).as_deref(),
            Some("t0"),
            "its replies are here"
        );
        pick("t1", &mut cx);
        assert_eq!(
            shown(&mut cx).as_deref(),
            Some("t0"),
            "t0 stays until t1's replies come"
        );
        cx.update(|_, cx| view.update(cx, |view, cx| view.set_thread(full("t1"), cx)));
        assert_eq!(shown(&mut cx).as_deref(), Some("t1"));
        let replies = cx.update(|_, cx| match view.read(cx).detail().read(cx).content() {
            Some(RightPaneContent::Thread(thread)) => thread.replies.len(),
            _ => 0,
        });
        assert!(replies > 0, "t1 shows with its replies");

        pick("t2", &mut cx);
        assert_eq!(shown(&mut cx).as_deref(), Some("t1"));
        cx.executor().advance_clock(THREAD_HOLD);
        cx.run_until_parked();
        assert_eq!(
            shown(&mut cx).as_deref(),
            Some("t2"),
            "the root alone, in time"
        );
    }

    #[gpui_kit::test]
    fn the_end_of_the_list_asks_for_more_threads(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let model = |more, failed| ThreadsModel {
            more,
            failed,
            ..crate::preview::threads()
        };
        let window =
            cx.add_window(|window, cx| ThreadsView::new(model(true, false), "me", window, cx));
        let view = window.root(cx).unwrap();
        let events = Rc::new(RefCell::new(0));
        cx.update(|cx| {
            let events = events.clone();
            cx.subscribe(&view, move |_, event: &ThreadsEvent, _| {
                if matches!(event, ThreadsEvent::LoadMore) {
                    *events.borrow_mut() += 1;
                }
            })
            .detach();
        });
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        let draw = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.run_until_parked();
        };
        for _ in 0..3 {
            draw(&mut cx);
        }
        assert_eq!(*events.borrow(), 1, "asked once");
        assert!(cx.debug_bounds("threads.more").is_some());
        assert!(cx.debug_bounds("threads.end").is_none(), "more are coming");

        cx.update(|_, cx| view.update(cx, |view, cx| view.set_model(model(true, true), cx)));
        draw(&mut cx);
        assert_eq!(*events.borrow(), 1, "a failed page waits for Retry");
        let retry = cx.debug_bounds("threads.more.retry").expect("Retry shows");
        cx.simulate_click(retry.center(), Default::default());
        draw(&mut cx);
        assert_eq!(*events.borrow(), 2);

        cx.update(|_, cx| view.update(cx, |view, cx| view.set_model(model(false, false), cx)));
        draw(&mut cx);
        assert_eq!(*events.borrow(), 2, "every thread is listed");
        assert!(cx.debug_bounds("threads.more").is_none());
        assert!(cx.debug_bounds("threads.end").is_some(), "the end says so");
    }

    /// #1510: a filter narrows the loaded threads and waits for the user
    /// to load more instead of paging on its own.
    #[gpui_kit::test]
    fn a_filter_narrows_the_list_and_pages_only_when_asked(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let model = ThreadsModel {
            more: true,
            ..crate::preview::threads()
        };
        let window = cx.add_window(|window, cx| ThreadsView::new(model, "me", window, cx));
        let view = window.root(cx).unwrap();
        let events = Rc::new(RefCell::new(0));
        cx.update(|cx| {
            let events = events.clone();
            cx.subscribe(&view, move |_, event: &ThreadsEvent, _| {
                if matches!(event, ThreadsEvent::LoadMore) {
                    *events.borrow_mut() += 1;
                }
            })
            .detach();
        });
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.filter.update(cx, |filter, cx| {
                    filter.set_value("nothing matches this", window, cx)
                })
            })
        });
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.run_until_parked();
        }
        assert_eq!(
            *events.borrow(),
            0,
            "a filtered list does not page by itself"
        );
        assert!(cx.debug_bounds("threads.filtered-end").is_some());
        let more = cx
            .debug_bounds("threads.filter.load-more")
            .expect("Load more shows");
        cx.simulate_click(more.center(), Default::default());
        cx.run_until_parked();
        assert_eq!(*events.borrow(), 1);
    }

    #[test]
    fn the_filter_matches_every_word_anywhere_in_a_row() {
        let row = crate::preview::threads().threads.remove(0);
        let channel = row.thread.channel_name.to_lowercase();
        let author = row.thread.root.author.to_lowercase();
        let text = haystack(&row);
        assert!(matches_filter(&text, ""));
        assert!(matches_filter(&text, &format!("{channel} {author}")));
        assert!(!matches_filter(&text, &format!("{author} zzzqqq")));
        let concealed = ThreadRow {
            thread: ThreadModel {
                root: crate::channel::Post {
                    body: "secret plans".into(),
                    burn: Some(crate::channel::Burn::Concealed),
                    ..row.thread.root.clone()
                },
                ..row.thread.clone()
            },
            ..row.clone()
        };
        assert!(!matches_filter(&haystack(&concealed), "secret"));
    }

    /// #124: a row counts its unread replies, not all of them, and shows
    /// its mentions as a badge.
    #[gpui_kit::test]
    fn rows_count_unread_replies_and_badge_mentions(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let model = crate::preview::threads();
        let summary = |root: &str| {
            model
                .threads
                .iter()
                .find(|row| row.id().as_ref() == root)
                .map(|row| row.summary.clone())
                .unwrap()
        };
        assert_eq!(replies_label(&summary("p5")), "3 new replies");
        assert_eq!(replies_label(&summary("p2")), "1 new reply");
        assert_eq!(replies_label(&summary("p8")), "3 replies");
        assert_eq!((model.unread(), model.mentions()), (3, 1));

        let window = cx.add_window(|window, cx| ThreadsView::new(model, "me", window, cx));
        let view = window.root(cx).unwrap();
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        let draw = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.run_until_parked();
        };
        draw(&mut cx);
        // Nothing opens by itself, so nothing is read on arrival
        // (docs/specs/sidebar-places-and-switching.md §1).
        assert_eq!(
            view.read_with(&cx, |view, _| view.selected().cloned()),
            None
        );
        assert_eq!(view.read_with(&cx, |view, _| view.model().unread()), 3);
        assert!(cx.debug_bounds("threads.p6.mentions").is_some());
        assert!(cx.debug_bounds("threads.p5.mentions").is_none());

        // Opening the mentioned thread reads its mentions too.
        let mut target = cx.debug_bounds("threads.p6.mentions").unwrap().center();
        target.x -= px(80.); // Stay clear of Options, which replaces the badge on hover.
        cx.simulate_click(target, Default::default());
        draw(&mut cx);
        assert!(cx.update(|window, cx| view.read(cx).detail.read(cx).reply_focused(window, cx)));
        assert!(cx.debug_bounds("threads.p6.mentions").is_none());
        assert_eq!(view.read_with(&cx, |view, _| view.model().mentions()), 0);

        // The reply keeps the full content width once both panes cannot fit.
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                view.set_chrome(Default::default(), px(540.), cx)
            })
        });
        draw(&mut cx);
        use gpui_kit::test::TestQueryExt as _;
        cx.update(|window, _| {
            let elements = window.elements();
            // The list's row, not the thread's own "Sam Okafor, online".
            assert!(!elements.iter().any(|el| {
                el.label().is_some_and(|label| {
                    label.starts_with("Sam Okafor,") && label.contains(", in ")
                })
            }));
            assert!(elements.iter().any(|el| el.label() == Some("Reply")));
        });
    }

    #[test]
    fn snippet_takes_the_first_plain_line() {
        assert_eq!(
            snippet("Two small **comments**.\n\nMore"),
            "Two small comments."
        );
        assert_eq!(snippet("```rust\nlet x = 1;\n```"), "let x = 1;");
        assert_eq!(snippet(""), "");
        assert_eq!(snippet("> quoted"), "quoted");
        assert_eq!(
            snippet("<b>HTML is shown as text</b> & entities &amp; &lt;"),
            "<b>HTML is shown as text</b> & entities & <"
        );
        assert_eq!(snippet("# Heading with a_b"), "Heading with a_b");
    }
}
