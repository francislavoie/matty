//! Recent notifications (#1635): the desktop notifications Matty showed
//! this session, newest first, each a click from its message, for the one
//! that vanished before it could be read. Kept in memory only, so nothing
//! about messages reaches the settings file, and forgotten on sign-out.

use std::collections::VecDeque;

use gpui_icons::LucideIcon;
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, IntoElement, Render, Styled as _, Subscription,
    Window,
};

use super::MainWindow;
use crate::style::{self, TypeStyleExt as _};
use crate::t;
use crate::ui::{
    command::{CommandEvent, CommandItem, CommandState, command_dialog_popup},
    dialog::{DialogHandle, dialog},
    theme::UiTheme,
};

/// How many the list keeps.
const KEPT: usize = 30;

/// One notification as it was shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recent {
    pub title: String,
    pub body: String,
    pub channel_id: String,
    pub post_id: String,
    pub root_id: String,
    /// When it was shown, in ms.
    pub at: i64,
}

/// Puts a message's notification first, keeping [`KEPT`]. One that names
/// no message ("Session expired") has nowhere to go and stays out.
/// Whether a spaced channel that last notified at `last` (Unix ms) is
/// still quiet at `now` (#1711).
pub fn too_soon(last: Option<i64>, now: i64) -> bool {
    last.is_some_and(|last| now - last < super::NOTIFY_SPACING_MINUTES * 60_000)
}

pub fn remember(recent: &mut VecDeque<Recent>, notification: &matty_notify::Notification, at: i64) {
    if notification.channel_id.is_empty() || notification.post_id.is_empty() {
        return;
    }
    recent.retain(|seen| seen.post_id != notification.post_id);
    recent.push_front(Recent {
        title: notification.title.clone(),
        body: notification.body.clone(),
        channel_id: notification.channel_id.clone(),
        post_id: notification.post_id.clone(),
        root_id: notification.root_id.clone(),
        at,
    });
    recent.truncate(KEPT);
}

/// The two rows under the list (#1689), by value; a post id never
/// starts with a space.
const MARK_READ: &str = " mark-read";
const CLEAR: &str = " clear";

/// What the dialog asks of the window besides opening a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecentEvent {
    Open(matty_notify::Clicked),
    /// Mark these channels read (#1689).
    MarkRead(Vec<String>),
    /// Empty the list (#1689).
    Clear,
}

/// The channels of `recent`, each once, in the order they came.
pub fn channels(recent: &[Recent]) -> Vec<String> {
    let mut channels: Vec<String> = Vec::new();
    for seen in recent {
        if !channels.contains(&seen.channel_id) {
            channels.push(seen.channel_id.clone());
        }
    }
    channels
}

/// A mention notified this session (#1691), waiting to be handled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unanswered {
    pub channel_id: String,
    pub post_id: String,
    pub root_id: String,
    pub body: String,
    /// When it was notified, in ms.
    pub at: i64,
    /// Brought up once already: never again.
    pub reminded: bool,
    /// A direct or group message (#1815), answered by writing back.
    pub direct: bool,
}

/// How many mentions the reminder keeps track of.
const UNANSWERED_KEPT: usize = 50;

/// The mentions to bring up at `now`, oldest first: once one not yet
/// reminded nor handled is `hours` old, it and every other such mention
/// at least half that old, so mentions that came close together come up
/// in one reminder rather than one after another.
pub fn due_unanswered(
    unanswered: &[Unanswered],
    hours: u32,
    now: i64,
    handled: impl Fn(&str) -> bool,
) -> Vec<usize> {
    if hours == 0 {
        return Vec::new();
    }
    let wait = i64::from(hours) * 3_600_000;
    let open: Vec<usize> = unanswered
        .iter()
        .enumerate()
        .filter(|(_, mention)| !mention.reminded && !handled(&mention.post_id))
        .map(|(index, _)| index)
        .collect();
    if !open.iter().any(|index| unanswered[*index].at + wait <= now) {
        return Vec::new();
    }
    let mut due: Vec<usize> = open
        .into_iter()
        .filter(|index| unanswered[*index].at + wait / 2 <= now)
        .collect();
    due.sort_by_key(|index| unanswered[*index].at);
    due
}

pub struct RecentDialog {
    handle: DialogHandle,
    command: Entity<CommandState>,
    recent: Vec<Recent>,
    focus_field: bool,
    _subscription: Subscription,
}

impl EventEmitter<RecentEvent> for RecentDialog {}

impl RecentDialog {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let handle = DialogHandle::new(false);
        let command = cx.new(|cx| {
            let mut state = CommandState::new(Vec::new(), window, cx);
            state.set_placeholder(t!("recent-notifications-placeholder"), window, cx);
            state
        });
        let close = handle.clone();
        let subscription = cx.subscribe_in(
            &command,
            window,
            move |this: &mut Self, _, event, window, cx| match event {
                CommandEvent::Confirm(post) => {
                    close.close(window, cx);
                    this.reset(window, cx);
                    if post.as_ref() == MARK_READ {
                        return cx.emit(RecentEvent::MarkRead(channels(&this.recent)));
                    }
                    if post.as_ref() == CLEAR {
                        return cx.emit(RecentEvent::Clear);
                    }
                    if let Some(recent) =
                        this.recent.iter().find(|recent| *recent.post_id == **post)
                    {
                        cx.emit(RecentEvent::Open(matty_notify::Clicked {
                            channel_id: recent.channel_id.clone(),
                            post_id: recent.post_id.clone(),
                            root_id: recent.root_id.clone(),
                            activation_token: None,
                        }));
                    }
                }
                CommandEvent::Cancel => {
                    close.close(window, cx);
                    this.reset(window, cx);
                }
                CommandEvent::Query(_) => {}
            },
        );
        Self {
            handle,
            command,
            recent: Vec::new(),
            focus_field: false,
            _subscription: subscription,
        }
    }

    /// Lists `recent`, with each text only when `show_text` (Settings >
    /// Notifications > Show message text) still allows it.
    pub fn open(
        &mut self,
        recent: Vec<Recent>,
        show_text: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = crate::clock::now();
        let mut items: Vec<CommandItem> = recent
            .iter()
            .map(|recent| {
                let ago = crate::threads::ago(recent.at, &now).unwrap_or_default();
                let description = if show_text && !recent.body.is_empty() {
                    format!("{ago} · {}", recent.body) // i18n-ignore
                } else {
                    ago.to_string()
                };
                CommandItem::new(recent.post_id.clone(), recent.title.clone())
                    .description(description)
                    .icon(LucideIcon::Bell)
            })
            .collect();
        // Acting on the list as a small inbox (#1689). Marking read is
        // per channel, so the row says so.
        if !recent.is_empty() {
            let group = t!("recent-notifications-actions");
            items.push(
                CommandItem::new(
                    MARK_READ,
                    t!(
                        "recent-notifications-mark-read",
                        count = channels(&recent).len()
                    ),
                )
                .icon(LucideIcon::CheckCheck)
                .group(group.clone()),
            );
            items.push(
                CommandItem::new(CLEAR, t!("recent-notifications-clear"))
                    .icon(LucideIcon::Trash2)
                    .group(group),
            );
        }
        self.recent = recent;
        self.command
            .update(cx, |state, cx| state.set_items(items, cx));
        self.handle.open(window, cx);
        self.focus_field = true;
        cx.notify();
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.command
            .update(cx, |state, cx| state.set_query("", window, cx));
    }
}

impl Render for RecentDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let popup = command_dialog_popup("recent-notifications.popup", &self.command, cx)
            .max_w(style::scaled(&theme, style::metrics::SWITCHER_MAX_WIDTH))
            .type_style(style::UI, &theme);
        let element = dialog("recent-notifications", &self.handle, popup, window, cx);
        if std::mem::take(&mut self.focus_field) && self.handle.is_open() {
            let field = gpui_kit::Focusable::focus_handle(self.command.read(cx), cx);
            window.focus(&field, cx);
        }
        element
    }
}

impl MainWindow {
    /// Opens Recent notifications, made on first use.
    pub(super) fn open_recent_notifications(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dialog = match &self.recent_dialog {
            Some((dialog, _)) => dialog.clone(),
            None => {
                let dialog = cx.new(|cx| RecentDialog::new(window, cx));
                let subscription = cx.subscribe_in(
                    &dialog,
                    window,
                    |this: &mut Self, _, event: &RecentEvent, window, cx| match event {
                        RecentEvent::Open(clicked) => {
                            this.open_notification(clicked.clone(), window, cx)
                        }
                        RecentEvent::MarkRead(channels) => this.read_recent(channels, cx),
                        RecentEvent::Clear => this.recent_notified.clear(),
                    },
                );
                self.recent_dialog = Some((dialog.clone(), subscription));
                dialog
            }
        };
        let recent: Vec<Recent> = self.recent_notified.iter().cloned().collect();
        let show_text = self.settings.read(cx).get().notification_text;
        dialog.update(cx, |dialog, cx| dialog.open(recent, show_text, window, cx));
        cx.notify();
    }

    /// Keeps a mention notification for the reminder about unanswered
    /// mentions (#1691): only mentions in a channel, since a direct
    /// message has no Recent mentions list to leave.
    pub(super) fn track_mention(
        &mut self,
        notification: &matty_notify::Notification,
        cx: &mut Context<Self>,
    ) {
        let settings = self.settings.read(cx).get();
        if settings.mention_reminder_hours == 0 {
            return;
        }
        let with_direct = settings.direct_reminder;
        let kind = self
            .live
            .as_ref()
            .and_then(|live| live.row_on_any_team(&notification.channel_id).0)
            .map(|row| row.kind);
        let direct = matches!(
            kind,
            Some(
                crate::sidebar::ChannelKind::Direct { .. }
                    | crate::sidebar::ChannelKind::Group { .. }
            )
        );
        let in_channel = notification.mention
            && matches!(
                kind,
                Some(crate::sidebar::ChannelKind::Public | crate::sidebar::ChannelKind::Private)
            );
        if !(in_channel || direct && with_direct)
            || self
                .unanswered
                .iter()
                .any(|mention| mention.post_id == notification.post_id)
        {
            return;
        }
        self.unanswered.push(Unanswered {
            channel_id: notification.channel_id.clone(),
            post_id: notification.post_id.clone(),
            root_id: notification.root_id.clone(),
            body: notification.body.clone(),
            at: crate::channel::now_ms(),
            reminded: false,
            direct,
        });
        let over = self.unanswered.len().saturating_sub(UNANSWERED_KEPT);
        self.unanswered.drain(..over);
        self.time_mentions(cx);
    }

    /// Looks for mentions to bring up while any wait, as nudges do: at
    /// least every 20 seconds, since the executor's clock stops while the
    /// computer sleeps.
    pub(super) fn time_mentions(&mut self, cx: &mut Context<Self>) {
        let hours = self.settings.read(cx).get().mention_reminder_hours;
        let next = self
            .unanswered
            .iter()
            .filter(|mention| !mention.reminded)
            .map(|mention| mention.at + i64::from(hours) * 3_600_000)
            .min();
        let (Some(next), true) = (next, hours > 0) else {
            self.mention_timer = None;
            return;
        };
        let wait = (next - crate::channel::now_ms()).clamp(0, 20_000) as u64;
        self.mention_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(wait))
                .await;
            this.update(cx, |this, cx| {
                this.remind_mentions(cx);
                this.time_mentions(cx);
            })
            .ok();
        }));
    }

    /// One notification for every mention still unanswered, pointing at
    /// the oldest. Held, not dropped, while notifications are held.
    fn remind_mentions(&mut self, cx: &mut Context<Self>) {
        let hours = self.settings.read(cx).get().mention_reminder_hours;
        let now = crate::channel::now_ms();
        // Handled ones need no reminder, now or later.
        for mention in &mut self.unanswered {
            // A snoozed mention comes back on its own (#1825).
            if crate::saved_done::mention_done(&mention.post_id, cx)
                || crate::thread_snooze::mention_until(&mention.post_id, now, cx).is_some()
            {
                mention.reminded = true;
            }
        }
        let due = due_unanswered(&self.unanswered, hours, now, |_| false);
        if due.is_empty() || self.live.is_none() || self.holding_notifications(cx) {
            return;
        }
        for index in &due {
            self.unanswered[*index].reminded = true;
        }
        let Some(oldest) = due.first().map(|index| self.unanswered[*index].clone()) else {
            return;
        };
        let body = if self.settings.read(cx).get().notification_text {
            oldest.body.clone()
        } else {
            String::new()
        };
        let any_direct = due.iter().any(|index| self.unanswered[*index].direct);
        let title = if any_direct {
            t!("reply-reminder-title", count = due.len())
        } else {
            t!("mention-reminder-title", count = due.len())
        };
        let notification = matty_notify::Notification {
            title: title.to_string(),
            body,
            image: None,
            channel_id: oldest.channel_id,
            post_id: oldest.post_id,
            root_id: oldest.root_id,
            mention: false,
            sound: None,
        };
        self.notifier.show(&notification);
        self.remember_notification(&notification);
    }

    /// The user wrote in a direct or group message: what came in there
    /// before is answered (#1815).
    pub(super) fn answer_direct(&mut self, channel_id: &str) {
        for message in &mut self.unanswered {
            if message.direct && message.channel_id == channel_id {
                message.reminded = true;
            }
        }
    }

    /// Marks the listed channels read (#1689), each on this server only:
    /// one that is no longer a sidebar row, or belongs to another server,
    /// is left alone. They leave the list too.
    fn read_recent(&mut self, channels: &[String], cx: &mut Context<Self>) {
        let Some(live) = &self.live else {
            return;
        };
        let mine: Vec<String> = channels
            .iter()
            .filter(|id| live.row_on_any_team(id).0.is_some())
            .cloned()
            .collect();
        for id in &mine {
            live.send(matty_sync::Command::ViewChannel {
                channel_id: id.clone(),
                prev_channel_id: String::new(),
            });
            self.notifier.withdraw(id);
        }
        for id in &mine {
            self.sidebar
                .update(cx, |sidebar, cx| sidebar.mark_read(id, cx));
        }
        self.recent_notified
            .retain(|recent| !mine.contains(&recent.channel_id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spaced_channel_is_quiet_for_half_an_hour_after_it_notifies() {
        let minute = 60_000;
        assert!(!too_soon(None, 0));
        assert!(too_soon(Some(0), 29 * minute));
        assert!(!too_soon(Some(0), 30 * minute));
    }

    fn shown(post: &str) -> matty_notify::Notification {
        matty_notify::Notification {
            title: "#town-square".into(),
            body: format!("message {post}"),
            channel_id: "c".into(),
            post_id: post.into(),
            ..matty_notify::Notification::default()
        }
    }

    #[test]
    fn only_old_unhandled_mentions_come_up_once() {
        let mention = |post: &str, at: i64, reminded: bool| Unanswered {
            channel_id: "c".into(),
            post_id: post.into(),
            root_id: String::new(),
            body: String::new(),
            at,
            reminded,
            direct: false,
        };
        let hour = 3_600_000;
        let unanswered = vec![
            mention("close", 3 * hour, false),
            mention("early", 0, false),
            mention("young", 4 * hour, false),
            mention("done", 0, false),
            mention("told", 0, true),
        ];
        let handled = |post: &str| post == "done";
        assert!(due_unanswered(&unanswered, 4, 3 * hour, handled).is_empty());
        // "early" is due, and "close" at half the wait comes along.
        assert_eq!(
            due_unanswered(&unanswered, 4, 5 * hour, handled),
            vec![1, 0]
        );
        assert!(due_unanswered(&unanswered, 0, 9 * hour, handled).is_empty());
    }

    #[test]
    fn each_channel_is_marked_read_once() {
        let mut recent = VecDeque::new();
        for (post, channel) in [("1", "a"), ("2", "b"), ("3", "a")] {
            let mut shown = shown(post);
            shown.channel_id = channel.into();
            remember(&mut recent, &shown, 0);
        }
        let recent: Vec<Recent> = recent.into_iter().collect();
        assert_eq!(channels(&recent), vec!["a".to_string(), "b".to_string()]);
    }

    #[test]
    fn the_newest_are_kept_once_and_only_messages() {
        let mut recent = VecDeque::new();
        for post in 0..40 {
            remember(&mut recent, &shown(&post.to_string()), post);
        }
        remember(&mut recent, &shown("35"), 50);
        assert_eq!(recent.len(), KEPT);
        assert_eq!(recent[0].post_id, "35");
        assert_eq!(recent[0].at, 50);
        assert_eq!(recent[1].post_id, "39");
        assert_eq!(recent.iter().filter(|seen| seen.post_id == "35").count(), 1);
        remember(&mut recent, &matty_notify::Notification::default(), 60);
        assert_eq!(recent[0].post_id, "35", "session expired has no message");
    }
}
