//! Split view (#222, PLAN §3 M3): a second channel beside the open one, in
//! the main window. The second pane is a [`PopOutView`] hosted in the
//! window ([`Host::Split`](crate::popout::Host)): its own channel view,
//! composer and sync fork, as a pop-out has.
//!
//! One pane has focus at a time. Sidebar clicks open in it, the sidebar
//! marks its channel, and a channel counts as read only while it shows in
//! the focused pane of a focused window. Threads from either pane open in
//! the right pane. The second channel and the divider's place are saved per
//! server and come back at launch.

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::base::v_flex;
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _,
    IntoElement, ParentElement as _, Pixels, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Window, div, px,
};

use super::{Layout, MainWindow, SPLIT_HANDLE, Seen};
use crate::actions::{ClosePane, FocusOtherPane, OpenInSplitView, SwapPanes};
use crate::channel::ChannelEvent;
use crate::live::Live;
use crate::popout::{Ask, PaneEvent, PopOutView};
use crate::right_pane::RightPaneContent;
use crate::settings::SplitPlace;
use crate::style::TypeStyleExt as _;
use crate::surface::PostHost as _;
use crate::ui::{
    resizable::{PaneLimits, Resizable},
    theme::UiTheme,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Pane {
    /// The main window's own channel view, on the left.
    #[default]
    Main,
    /// The second channel, on the right.
    Second,
}

/// The main window's split view state.
pub(super) struct Split {
    pub(super) pane: Option<Entity<PopOutView>>,
    focused: Pane,
    main_focus: FocusHandle,
    second_focus: FocusHandle,
    /// The server whose saved split was looked at, so it opens once.
    restored: Option<String>,
    _pane_events: Option<Subscription>,
}

impl Split {
    pub(super) fn new(window: &mut Window, cx: &mut Context<MainWindow>) -> Self {
        let main_focus = cx.focus_handle();
        let second_focus = cx.focus_handle();
        // Tab, a click or a shortcut moving focus into a pane makes it the
        // focused one.
        cx.on_focus_in(&main_focus, window, |this, window, cx| {
            this.focus_pane(Pane::Main, window, cx)
        })
        .detach();
        cx.on_focus_in(&second_focus, window, |this, window, cx| {
            this.focus_pane(Pane::Second, window, cx)
        })
        .detach();
        Self {
            pane: None,
            focused: Pane::Main,
            main_focus,
            second_focus,
            restored: None,
            _pane_events: None,
        }
    }

    /// Whether the main pane is the one with focus; always, without a split.
    pub(super) fn main_focused(&self) -> bool {
        self.pane.is_none() || self.focused == Pane::Main
    }
}

/// What a channel's title and its buttons take of a header, beside the
/// navigation.
const TITLE: f32 = 520.;

impl MainWindow {
    /// The split's second pane when it shows: not over Threads or Drafts.
    pub(super) fn shown_split(&self) -> Option<&Entity<PopOutView>> {
        self.split
            .pane
            .as_ref()
            .filter(|_| !self.threads_open && !self.drafts_open && self.login.is_none())
    }

    /// The sidebar's model, as drawn.
    pub(crate) fn sidebar_model_for_tests<'a>(
        &'a self,
        cx: &'a gpui_kit::App,
    ) -> &'a crate::sidebar::SidebarModel {
        self.sidebar.read(cx).model()
    }

    pub(crate) fn messaging_help_open_for_tests(&self, cx: &gpui_kit::App) -> bool {
        self.messaging_help.read(cx).handle.is_open()
    }

    pub(crate) fn palette_commands_for_tests(
        &self,
        cx: &gpui_kit::App,
    ) -> Vec<(String, String, Option<String>)> {
        self.palette.read(cx).commands_for_tests()
    }

    /// Whether the second pane shows and has focus.
    pub(crate) fn second_focused(&self) -> bool {
        self.shown_split().is_some() && self.split.focused == Pane::Second
    }

    /// The server a split is saved under; empty in the preview.
    fn split_server(&self) -> String {
        self.live
            .as_ref()
            .map(|live| live.server().to_owned())
            .unwrap_or_default()
    }

    pub(super) fn on_split_actions(root: gpui_kit::Div, cx: &mut Context<Self>) -> gpui_kit::Div {
        root.on_action(
            cx.listener(|this, _: &OpenInSplitView, window, cx| this.split_from_keys(window, cx)),
        )
        .on_action(
            cx.listener(|this, _: &FocusOtherPane, window, cx| this.focus_other_pane(window, cx)),
        )
        .on_action(cx.listener(|this, _: &SwapPanes, window, cx| this.swap_panes(window, cx)))
        .on_action(
            cx.listener(|this, _: &ClosePane, window, cx| this.close_focused_pane(window, cx)),
        )
    }

    /// Cmd/Ctrl+\: with a split, focus its second pane; otherwise open the
    /// channel before this one beside it, or this one when there is none.
    fn split_from_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A held switch first shows the channel it switches to.
        self.end_pending_open(window, cx);
        if self.shown_split().is_some() {
            return self.focus_pane_composer(Pane::Second, window, cx);
        }
        let Some(current) = self.selected_channel.clone() else {
            return;
        };
        let previous = self.history[..self.history_at.min(self.history.len())]
            .iter()
            .rev()
            .find(|id| **id != current)
            .cloned();
        self.open_in_split(previous.unwrap_or(current), window, cx);
    }

    /// Opens `id` in the second pane, starting split view when there is
    /// none, and puts focus there.
    pub(super) fn open_in_split(
        &mut self,
        id: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.login.is_some() {
            return;
        }
        // A held switch first shows the channel it switches to.
        self.end_pending_open(window, cx);
        // Split view sits beside a channel, not Threads or Drafts.
        if (self.threads_open || self.drafts_open)
            && let Some(main) = self.selected_channel.clone()
        {
            self.show_channel(main, window, cx);
        }
        let same = self
            .split
            .pane
            .as_ref()
            .is_some_and(|pane| *pane.read(cx).channel_id() == id);
        // As in the main pane: a channel kept unread (#1852) opens without
        // being viewed, and with "Mark read only at the newest message"
        // (#1897) an unread one waits for the user to scroll to its end.
        let settings = crate::settings::get(cx);
        let keep = settings.keeps_unread(&id);
        let wait =
            !same && !keep && settings.read_at_bottom && self.sidebar.read(cx).is_unread(&id);
        if !same {
            self.mount_split(id.clone(), window, cx);
            self.save_split(cx);
            if wait {
                // Focus alone views a channel, so this pane has it already.
                self.split.focused = Pane::Second;
                if let Some(view) = self
                    .split
                    .pane
                    .as_ref()
                    .and_then(|pane| pane.read(cx).channel_view().cloned())
                {
                    view.update(cx, |view, cx| view.wait_for_newest(true, cx));
                }
            } else if !keep {
                self.view_channels(std::slice::from_ref(&id));
            }
            self.notifier.withdraw(&id);
        }
        self.focus_pane_composer(Pane::Second, window, cx);
        self.sidebar.update(cx, |sidebar, cx| {
            if wait {
                sidebar.highlight(Some(id), cx)
            } else {
                sidebar.select(Some(id), cx)
            }
        });
    }

    /// A sidebar click, a link or the switcher: the channel opens in the
    /// focused pane.
    pub(super) fn open_in_focused_pane(
        &mut self,
        id: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.second_focused() {
            self.open_in_split(id, window, cx);
        } else {
            self.open_channel(id, window, cx);
        }
    }

    /// Puts the caret in the focused pane's composer (Cmd/Ctrl+Shift+L, or
    /// after a sidebar click).
    pub(super) fn focus_composer_in_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pane = if self.second_focused() {
            Pane::Second
        } else {
            Pane::Main
        };
        self.focus_pane_composer(pane, window, cx);
    }

    /// Opens find in the focused pane's channel, unless Threads, Drafts
    /// or the expanded right pane cover the channel.
    pub(super) fn find_in_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.threads_open || self.drafts_open || self.right_pane_expanded() {
            return;
        }
        match self.split.pane.clone() {
            Some(second) if self.second_focused() => {
                second.update(cx, |second, cx| second.open_find(window, cx))
            }
            _ => self
                .channel
                .update(cx, |channel, cx| channel.open_find(window, cx)),
        }
    }

    fn focus_pane_composer(&mut self, pane: Pane, window: &mut Window, cx: &mut Context<Self>) {
        match (pane, self.split.pane.clone()) {
            (Pane::Second, Some(second)) => {
                second.update(cx, |second, cx| second.focus_composer(window, cx))
            }
            _ => self
                .channel
                .update(cx, |channel, cx| channel.focus_composer(window, cx)),
        }
        self.focus_pane(pane, window, cx);
    }

    /// Makes `id` the second pane's channel, with a fresh fork of sync.
    fn mount_split(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let fork = self.live.as_ref().map(Live::fork);
        let server = self.split_server();
        let toasts = self.toasts.clone();
        let pane = cx.new(|cx| PopOutView::in_split(id, server, fork, toasts, window, cx));
        self.channel
            .update(cx, |channel, cx| channel.set_split_controls(true, cx));
        self.split._pane_events = Some(cx.subscribe_in(&pane, window, Self::split_pane_event));
        // The old pane, if any, closes its channel with sync as it goes.
        self.split.pane = Some(pane);
        cx.notify();
    }

    /// Ends split view. `forget` drops its saved place, as the user closing
    /// it does; signing out keeps it for next time.
    fn close_split(&mut self, forget: bool, window: &mut Window, cx: &mut Context<Self>) {
        // A held switch first shows the channel it switches to.
        self.end_pending_open(window, cx);
        let Some(pane) = self.split.pane.take() else {
            return;
        };
        self.split._pane_events = None;
        let had_focus = pane.read(cx).contains_focus(window, cx);
        drop(pane);
        self.split.focused = Pane::Main;
        self.channel
            .update(cx, |channel, cx| channel.set_split_controls(false, cx));
        if forget {
            self.save_split(cx);
        }
        if !self.threads_open && !self.drafts_open {
            let selected = self.selected_channel.clone();
            self.sidebar
                .update(cx, |sidebar, cx| sidebar.highlight(selected, cx));
        }
        if had_focus {
            self.channel
                .update(cx, |channel, cx| channel.focus_composer(window, cx));
        }
        cx.notify();
    }

    /// The channel `id` was left or archived: the second pane, if it shows
    /// it, closes and the split is forgotten.
    pub(super) fn close_split_showing(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .split
            .pane
            .as_ref()
            .is_some_and(|pane| *pane.read(cx).channel_id() == id)
        {
            self.close_split(true, window, cx);
        }
    }

    /// A clicked notification about the second pane's channel focuses
    /// that pane, at the post or with a reply's thread open, rather than
    /// opening the channel in the main pane too. `false` when the second
    /// pane does not show it.
    pub(super) fn show_notified_in_split(
        &mut self,
        clicked: &matty_notify::Clicked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let server = self.split_server();
        let Some(pane) = self.split.pane.clone().filter(|pane| {
            let pane = pane.read(cx);
            *pane.channel_id() == clicked.channel_id.as_str() && pane.server() == server
        }) else {
            return false;
        };
        let id = pane.read(cx).channel_id().clone();
        // Over Threads or Drafts the split is hidden; this brings it back.
        self.open_in_split(id.clone(), window, cx);
        self.notifier.withdraw(&id);
        if !clicked.root_id.is_empty() {
            // As in the main pane: the channel goes to the root and the
            // thread opens at the reply.
            let root: SharedString = clicked.root_id.clone().into();
            let post: SharedString = if clicked.post_id.is_empty() {
                root.clone()
            } else {
                clicked.post_id.clone().into()
            };
            pane.update(cx, |pane, cx| pane.jump_to(root.clone(), cx));
            self.open_split_thread(&pane, root.clone(), cx);
            self.right_pane
                .update(cx, |right, cx| right.jump_to(root, post, cx));
        } else if !clicked.post_id.is_empty() {
            let post: SharedString = clicked.post_id.clone().into();
            pane.update(cx, |pane, cx| pane.jump_to(post, cx));
        }
        true
    }

    /// Cmd/Ctrl+Alt+W: closes the focused pane, and the other one fills
    /// the window.
    fn close_focused_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shown_split().is_none() {
            return;
        }
        match self.split.focused {
            Pane::Second => self.close_split(true, window, cx),
            Pane::Main => self.close_main_pane(window, cx),
        }
    }

    /// The main pane's "Close pane": the second channel moves into it.
    pub(super) fn close_main_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(second) = self
            .split
            .pane
            .as_ref()
            .map(|pane| pane.read(cx).channel_id().clone())
        else {
            return;
        };
        self.close_split(true, window, cx);
        self.open_channel(second, window, cx);
        self.channel
            .update(cx, |channel, cx| channel.focus_composer(window, cx));
    }

    /// Cmd/Ctrl+Alt+\ or the header's "Swap panes": the two channels trade
    /// places, and focus stays on the same side.
    pub(super) fn swap_panes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A held switch first shows the channel it switches to.
        self.end_pending_open(window, cx);
        let (Some(second), Some(main)) = (
            self.shown_split()
                .map(|pane| pane.read(cx).channel_id().clone()),
            self.selected_channel.clone(),
        ) else {
            return;
        };
        if second == main {
            return;
        }
        let focused = self.split.focused;
        self.mount_split(main, window, cx);
        self.open_channel(second, window, cx);
        self.save_split(cx);
        self.split.focused = Pane::Main;
        self.focus_pane_composer(focused, window, cx);
    }

    /// F6: focus moves to the other pane's composer.
    fn focus_other_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shown_split().is_none() {
            return;
        }
        let other = match self.split.focused {
            Pane::Main => Pane::Second,
            Pane::Second => Pane::Main,
        };
        self.focus_pane_composer(other, window, cx);
    }

    /// Makes `pane` the focused one: the sidebar marks its channel, and
    /// its channel counts as read if the user can see its newest post.
    fn focus_pane(&mut self, pane: Pane, window: &mut Window, cx: &mut Context<Self>) {
        // A held switch first shows the channel it switches to.
        self.end_pending_open(window, cx);
        if self.shown_split().is_none() || self.split.focused == pane {
            return;
        }
        self.split.focused = pane;
        let shown = match pane {
            Pane::Main => self.selected_channel.clone(),
            Pane::Second => self
                .split
                .pane
                .as_ref()
                .map(|pane| pane.read(cx).channel_id().clone()),
        };
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.highlight(shown, cx));
        match pane {
            Pane::Main => self.view_if_seen(window, cx),
            Pane::Second => self.view_split_if_seen(window, cx),
        }
        cx.notify();
    }

    /// Views the second pane's channel when it has unread posts the user
    /// can see: the window and the pane have focus, nothing covers it, and
    /// it shows its newest post (#145).
    pub(super) fn view_split_if_seen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = self.split.pane.as_ref() else {
            return;
        };
        let pane = pane.read(cx);
        let id = pane.channel_id().clone();
        let seen = Seen {
            focused: window.is_window_active() && self.split.focused == Pane::Second,
            channel_shown: !self.threads_open && !self.drafts_open,
            covered: self.transcript_covered(cx) || pane.any_dialog_open(cx),
            at_newest: pane.at_newest(cx),
            unread: self.sidebar.read(cx).is_unread(&id),
            kept_unread: pane.kept_unread(),
        };
        if seen.views() {
            self.mark_pane_read(&id, cx);
        }
    }

    /// The notification policy's view of what the user sees: the focused
    /// pane's channel.
    pub(super) fn split_seen(
        &self,
        app: matty_notify::AppState,
        cx: &gpui_kit::App,
    ) -> matty_notify::AppState {
        match self.shown_split().filter(|_| self.second_focused()) {
            Some(pane) => matty_notify::AppState {
                visible_channel: Some(pane.read(cx).channel_id().to_string()),
                ..app
            },
            None => app,
        }
    }

    /// Opens again the split saved for the shown server, once, when its
    /// sidebar is in (or at start in the preview). A split of another
    /// server goes, keeping its place.
    pub(super) fn restore_split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.live.is_none() && !crate::preview::enabled() {
            return;
        }
        let server = self.split_server();
        if let Some(pane) = &self.split.pane {
            if pane.read(cx).server() == server {
                return;
            }
            self.close_split(false, window, cx);
        }
        if self.split.restored.as_deref() == Some(server.as_str()) {
            return;
        }
        self.split.restored = Some(server.clone());
        let saved = crate::settings::get(cx)
            .splits
            .iter()
            .find(|place| place.server == server)
            .map(|place| SharedString::from(place.channel_id.clone()));
        if let Some(id) = saved {
            self.mount_split(id, window, cx);
        }
    }

    /// Saves the second pane's channel for this server, or forgets it.
    fn save_split(&mut self, cx: &mut Context<Self>) {
        let server = self.split_server();
        let channel = self
            .split
            .pane
            .as_ref()
            .map(|pane| pane.read(cx).channel_id().to_string());
        crate::settings::change(cx, |settings| {
            let at = settings
                .splits
                .iter()
                .position(|place| place.server == server);
            match (channel, at) {
                (Some(channel_id), Some(at)) => settings.splits[at].channel_id = channel_id,
                (Some(channel_id), None) => settings.splits.push(SplitPlace {
                    server,
                    channel_id,
                    ratio: 0.5,
                }),
                (None, Some(at)) => {
                    settings.splits.remove(at);
                }
                (None, None) => {}
            }
        });
    }

    /// What the second pane asks of the main window.
    pub(super) fn split_pane_event(
        &mut self,
        pane: &Entity<PopOutView>,
        event: &PaneEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let channel = pane.read(cx).channel_id().clone();
        match event {
            PaneEvent::Ask(Ask::Show {
                channel: shown,
                post,
                ..
            }) if *shown == channel => {
                pane.update(cx, |pane, cx| pane.jump_to(post.clone(), cx));
            }
            // Its channel's pinned list, info and files, not the main pane's.
            PaneEvent::Ask(Ask::Pinned(id)) if *id == channel => self.show_split_pinned(pane, cx),
            PaneEvent::Ask(Ask::Info(id)) if *id == channel => {
                if let Some(view) = pane.read(cx).channel_view().cloned() {
                    self.show_info_of(&view, cx);
                }
            }
            PaneEvent::Ask(Ask::Files(id)) if *id == channel => {
                if let Some(view) = pane.read(cx).channel_view().cloned() {
                    self.show_files_of(&view, cx);
                }
            }
            PaneEvent::Ask(Ask::Show { channel, post, .. }) => {
                // Elsewhere in Matty opens where the user is: this pane.
                self.open_in_split(channel.clone(), window, cx);
                if let Some(pane) = self.split.pane.clone() {
                    pane.update(cx, |pane, cx| pane.jump_to(post.clone(), cx));
                }
            }
            // A direct message asked for here opens here.
            PaneEvent::Ask(Ask::OpenDirect(user_id)) => {
                if let Some(id) = self.direct_channel(user_id, cx) {
                    self.open_in_split(id, window, cx);
                } else {
                    self.open_direct(user_id.clone(), window, cx);
                }
            }
            // Forwarding leaves the main pane on its own channel.
            PaneEvent::Ask(Ask::Forward { channel, post }) => {
                self.start_forward_from(
                    Some(channel.clone()),
                    std::slice::from_ref(post),
                    window,
                    cx,
                );
            }
            PaneEvent::Ask(Ask::ForwardMany { channel, posts }) => {
                self.start_forward_from(Some(channel.clone()), posts, window, cx);
            }
            PaneEvent::Ask(ask) => self.answer_ask(ask.clone(), window, cx),
            PaneEvent::OpenThread(root) => {
                self.open_split_thread(pane, root.clone(), cx);
                self.right_pane
                    .update(cx, |right, cx| right.focus_reply(cx));
            }
            PaneEvent::ReplyWith { root, text } => {
                self.open_split_thread(pane, root.clone(), cx);
                self.right_pane.update(cx, |right, cx| {
                    right.reply_with(root.clone(), text.to_string(), cx);
                    right.focus_reply(cx);
                });
            }
            PaneEvent::CheckSeen => self.view_split_if_seen(window, cx),
            PaneEvent::Swap => self.swap_panes(window, cx),
            PaneEvent::ClosePane => self.close_split(true, window, cx),
            PaneEvent::Closed => {
                // Signed out: the split comes back with the next sign-in.
                self.close_split(false, window, cx);
                self.split.restored = None;
            }
            PaneEvent::MarkRead => {
                if self.right_pane_open {
                    self.right_pane_open = false;
                    return cx.notify();
                }
                self.mark_pane_read(&channel, cx);
            }
        }
    }

    /// Marks a pane's `channel` read, here and on the server.
    pub(super) fn mark_pane_read(&mut self, channel: &SharedString, cx: &mut Context<Self>) {
        self.view_channels(std::slice::from_ref(channel));
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.mark_read(channel, cx));
    }

    /// The thread under `root` from the second pane, in the right pane.
    fn open_split_thread(
        &mut self,
        pane: &Entity<PopOutView>,
        root: SharedString,
        cx: &mut Context<Self>,
    ) {
        self.thread_left_unread = None;
        let channel = pane
            .read(cx)
            .channel_view()
            .and_then(|view| view.read(cx).model());
        let profiles = channel
            .map(|model| model.profiles.clone())
            .unwrap_or_default();
        let thread = channel
            .filter(|_| self.live.is_none() && crate::preview::enabled())
            .and_then(|model| crate::preview::thread_in(model, &root));
        self.right_pane.update(cx, |right, cx| {
            right.set_profiles(profiles, cx);
            right.set_typing(Vec::new(), cx);
        });
        if let Some(live) = &mut self.live {
            live.open_thread(&root);
            self.right_pane
                .update(cx, |right, cx| right.set_content(None, cx));
        } else {
            self.right_pane.update(cx, |right, cx| {
                right.set_content(
                    thread.map(|thread| RightPaneContent::Thread(std::rc::Rc::new(thread))),
                    cx,
                );
            });
        }
        self.right_pane_open = true;
        cx.notify();
    }

    fn show_split_pinned(&mut self, pane: &Entity<PopOutView>, cx: &mut Context<Self>) {
        let Some(channel) = pane
            .read(cx)
            .channel_view()
            .and_then(|view| view.read(cx).model().cloned())
        else {
            return;
        };
        let posts = if crate::preview::enabled() {
            crate::preview::pinned(&channel)
        } else {
            vec![]
        };
        self.show_listing(
            RightPaneContent::Pinned {
                channel_name: channel.name.clone(),
                direct: channel.kind.is_direct(),
                posts,
            },
            cx,
        );
        if let Some(live) = self.live.as_mut() {
            live.show_pinned(&channel.id);
            self.right_pane
                .update(cx, |right, cx| right.set_loading(true, cx));
        }
    }

    /// Tells the main pane's channel view the width it is about to get, so
    /// that it lays out for it in the same frame. Beside a second pane its
    /// share is the user's, and the view measures it.
    pub(super) fn expect_channel_width(&self, layout: Layout, cx: &mut Context<Self>) {
        if self.shown_split().is_some() && layout.split {
            return;
        }
        self.channel
            .update(cx, |channel, _| channel.expect_width(px(layout.channels)));
    }

    /// The channel view, or both panes side by side with gpuicn's
    /// Resizable between them. The divider's place is kept as the first
    /// pane's share, so it holds as the window changes size.
    pub(super) fn channel_area(&self, layout: Layout, cx: &mut Context<Self>) -> AnyElement {
        let Some(second) = self.shown_split().cloned() else {
            return super::cached_pane(&self.channel);
        };
        if !layout.split {
            return if self.second_focused() {
                super::cached_pane(&second)
            } else {
                super::cached_pane(&self.channel)
            };
        }
        let settings = crate::settings::get(cx);
        let server = self.split_server();
        let ratio = settings
            .splits
            .iter()
            .find(|place| place.server == server)
            .map_or(0.5, |place| place.ratio);
        let extent = layout.channels - SPLIT_HANDLE;
        let main_name = self
            .channel
            .read(cx)
            .model()
            .map(|model| model.name.clone());
        let second_name = second
            .read(cx)
            .channel_view()
            .and_then(|view| view.read(cx).model().map(|model| model.name.clone()));
        let main = self.pane_frame(Pane::Main, main_name, super::cached_pane(&self.channel), cx);
        let second = self.pane_frame(Pane::Second, second_name, super::cached_pane(&second), cx);
        let store = self.settings.clone();
        Resizable::new(
            "main.channel-split",
            "Resize split view",
            px(extent * ratio),
        )
        .first(main)
        .second(second)
        .first_limits(PaneLimits::new(px(layout.minimum), px(100_000.)))
        .second_limits(PaneLimits::new(px(layout.minimum), px(100_000.)))
        .on_resize(move |width: &Pixels, _, cx| {
            let ratio = (f32::from(*width) / extent).clamp(0.1, 0.9);
            let server = server.clone();
            store.update(cx, |store, cx| {
                store.update(cx, |settings| {
                    if let Some(place) = settings
                        .splits
                        .iter_mut()
                        .find(|place| place.server == server)
                    {
                        place.ratio = ratio;
                    }
                })
            });
        })
        .into_any_element()
    }

    /// One pane of the split: a line along its top in the focus color
    /// while it has focus, and a name that says so to screen readers.
    fn pane_frame(
        &self,
        which: Pane,
        name: Option<SharedString>,
        content: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = UiTheme::read(cx);
        let focused = self.split.focused == which;
        let (id, focus, side) = match which {
            Pane::Main => ("split.main", &self.split.main_focus, "Left pane"),
            Pane::Second => ("split.second", &self.split.second_focus, "Right pane"),
        };
        let label = match (name, focused) {
            (Some(name), true) => format!("{side}, {name}, focused"),
            (Some(name), false) => format!("{side}, {name}"),
            (None, true) => format!("{side}, focused"),
            (None, false) => side.to_string(),
        };
        let line = if focused {
            theme.colors.ring
        } else {
            gpui_kit::Rgba {
                a: 0.,
                ..theme.colors.ring
            }
        };
        v_flex()
            .id(id)
            .test_support()
            .track_focus(focus)
            .role(gpui_kit::Role::Group)
            .aria_label(label)
            .size_full()
            .min_w_0()
            .border_t_2()
            .border_color(line)
            .capture_any_mouse_down(
                cx.listener(move |this, _, window, cx| this.focus_pane(which, window, cx)),
            )
            .child(div().fill_h().w_full().child(content))
            .into_any_element()
    }
}

/// What the crate's integration tests read of split view.
impl MainWindow {
    pub(crate) fn is_unread_for_tests(&self, id: &str, cx: &gpui_kit::App) -> bool {
        self.sidebar.read(cx).is_unread(id)
    }

    /// Whether the channel view counts itself shown to the user (#2006).
    pub(crate) fn channel_in_view_for_tests(&self, cx: &gpui_kit::App) -> bool {
        self.channel.read(cx).in_view()
    }

    /// The second pane's channel and the bodies of its posts.
    pub(crate) fn split_for_tests(&self, cx: &gpui_kit::App) -> Option<(String, Vec<String>)> {
        let pane = self.split.pane.as_ref()?.read(cx);
        let posts = pane
            .channel_view()
            .and_then(|view| view.read(cx).model())
            .map(|model| {
                model
                    .posts
                    .iter()
                    .map(|post| post.body.to_string())
                    .collect()
            })
            .unwrap_or_default();
        Some((pane.channel_id().to_string(), posts))
    }

    /// Sync's teams changed to `teams`, the first one now on screen, and
    /// its sidebar came in the same update, as when the user left the team
    /// on screen.
    pub(crate) fn sync_teams_for_tests(
        &mut self,
        teams: Vec<crate::teams::Team>,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        let current = teams.first().map(|team| team.id.clone());
        let categories = current
            .as_ref()
            .map(|team| crate::preview::team_sidebar(team).categories);
        let update = crate::live::Update {
            teams: Some((teams, current)),
            categories,
            ..Default::default()
        };
        self.apply_update(update, window, cx);
    }

    /// The main pane's channel.
    pub(crate) fn main_channel_for_tests(&self) -> Option<String> {
        self.selected_channel.as_ref().map(ToString::to_string)
    }

    /// Whether the right pane's reply box shows its preview.
    pub(crate) fn reply_previewed_for_tests(&self, cx: &gpui_kit::App) -> bool {
        self.right_pane.read(cx).previewed_for_tests(cx)
    }

    /// Whether the main window's toast area holds a toast.
    pub(crate) fn toasts_shown_for_tests(&self, cx: &gpui_kit::App) -> bool {
        !self.toasts.read(cx).is_empty()
    }

    pub(crate) fn click_notification_for_tests(
        &mut self,
        channel: &str,
        post: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let clicked = matty_notify::Clicked {
            channel_id: channel.into(),
            post_id: post.into(),
            root_id: String::new(),
            activation_token: None,
        };
        self.open_notification(clicked, window, cx);
    }

    /// The second pane asks the main window for `ask`, as its menus do.
    pub(crate) fn split_ask_for_tests(&mut self, ask: Ask, cx: &mut Context<Self>) {
        if let Some(pane) = self.split.pane.clone() {
            pane.update(cx, |_, cx| cx.emit(PaneEvent::Ask(ask)));
        }
    }

    /// The second pane's channel view asks to copy `post`'s link.
    pub(crate) fn split_event_for_tests(&mut self, event: ChannelEvent, cx: &mut Context<Self>) {
        let view = self
            .split
            .pane
            .as_ref()
            .and_then(|pane| pane.read(cx).channel_view().cloned());
        if let Some(view) = view {
            view.update(cx, |_, cx| cx.emit(event));
        }
    }
}

impl MainWindow {
    /// Whether the first pane's header has room for a call's name or speaker
    /// beside the title; `None` without a call.
    pub(super) fn call_room(&self, layout: Layout, cx: &Context<Self>) -> Option<bool> {
        let title = layout.sidebar + (TITLE + 340.) * UiTheme::read(cx).text_scale;
        let room = layout.channels >= title && !layout.split && !self.threads_open;
        crate::calls::in_call(cx).then_some(room)
    }

    /// Gives each pane its part in the window's chrome (`crate::chrome`):
    /// the view that starts the top row leads with Toggle sidebar, Back and
    /// Forward, the one that ends it carries the window controls, and every
    /// header drags the window.
    pub(super) fn sync_chrome(
        &mut self,
        layout: Layout,
        navigation_inset: Pixels,
        cx: &mut Context<Self>,
    ) {
        use crate::chrome::{PaneChrome, Panel};
        let full = self.threads_open || self.drafts_open;
        let right = layout.docked;
        // The Mentions, Saved, Pinned and Info buttons show pressed while
        // their pane is open beside the place, drawer or docked.
        let panel = if self.right_pane_open && !full {
            match self.right_pane.read(cx).content() {
                Some(RightPaneContent::Mentions(_)) => Some(Panel::Mentions),
                Some(RightPaneContent::Saved(_)) => Some(Panel::Saved),
                Some(RightPaneContent::Pinned { .. }) => Some(Panel::Pinned),
                Some(RightPaneContent::ChannelInfo(_)) => Some(Panel::Info),
                Some(RightPaneContent::ChannelFiles { .. }) => Some(Panel::Files),
                _ => None,
            }
        } else {
            None
        };
        // A call takes some of the title's row.
        let call = if crate::calls::in_call(cx) { 170. } else { 0. };
        let title = layout.sidebar + (TITLE + call) * UiTheme::read(cx).text_scale;
        let nav = PaneChrome {
            leading: true,
            call_room: self.call_room(layout, cx),
            navigation_width: layout.sidebar.round() as u16,
            navigation_inset,
            stacked: layout.channels < title || layout.split || self.threads_open,
            folded_split: self.shown_split().is_some() && !layout.split,
            destinations: !self.threads_open,
            back: self.history_at > 0,
            forward: self.history_at + 1 < self.history.len(),
            sidebar_hidden: !self.sidebar_shown() || layout.sidebar_drawer,
            controls: false,
            controls_row: false,
            drag: true,
            hidden_mentions: match self.badge.unwrap_or_default() {
                matty_notify::Badge::Mentions(count) => count,
                _ => 0,
            },
            hidden_unread: self
                .badge
                .is_some_and(|badge| badge != matty_notify::Badge::Clear),
            panel,
        };
        self.sidebar
            .update(cx, |sidebar, cx| sidebar.set_navigation(nav, cx));
        let plain = PaneChrome {
            drag: true,
            ..PaneChrome::default()
        };
        let ends = |chrome: PaneChrome| PaneChrome {
            controls: true,
            ..chrome
        };
        let split = self.shown_split().cloned();
        let (mut main, mut second, mut pane) = (nav, plain, plain);
        if self.right_pane_expanded() {
            // Alone in the channel's place, the pane is the whole top row.
            // Its header stays under the controls' row, so Collapse is
            // where Expand was.
            pane = ends(PaneChrome {
                controls_row: true,
                ..nav
            });
        } else if !full {
            if right {
                main.destinations = false;
                pane = ends(PaneChrome {
                    destinations: true,
                    controls_row: true,
                    panel,
                    ..pane
                });
            } else if layout.split {
                // The window's Mentions and Saved stay at its trailing
                // edge, in the second pane's header (#2162).
                main.destinations = false;
                second = ends(PaneChrome {
                    destinations: nav.destinations,
                    panel,
                    ..second
                });
            } else {
                main = ends(main);
            }
        }
        // Threads and Drafts keep them too: either opens its listing back
        // beside the last channel (#2162).
        let view = ends(PaneChrome {
            destinations: true,
            ..nav
        });
        if !layout.split && self.second_focused() && !self.right_pane_expanded() {
            second = main;
        }
        let width = px(layout.body);
        self.threads
            .update(cx, |threads, cx| threads.set_chrome(view, width, cx));
        self.drafts
            .update(cx, |drafts, cx| drafts.set_chrome(view, cx));
        self.channel
            .update(cx, |channel, cx| channel.set_chrome(main, cx));
        self.right_pane
            .update(cx, |right, cx| right.set_chrome(pane, cx));
        // Side by side, the pane without focus recedes (#2160).
        let both = layout.split && split.is_some() && !full && !self.right_pane_expanded();
        let focused = self.split.focused;
        self.channel.update(cx, |channel, cx| {
            channel.set_dimmed(both && focused == Pane::Second, cx)
        });
        if let Some(split) = split
            && let Some(channel) = split.read(cx).channel_view().cloned()
        {
            channel.update(cx, |channel, cx| {
                channel.set_chrome(second, cx);
                channel.set_dimmed(both && focused == Pane::Main, cx);
            });
        }
    }
}
