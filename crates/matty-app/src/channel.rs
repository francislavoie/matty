//! The channel view: header, transcript and composer (DESIGN.md §4). The
//! view draws a [`ChannelModel`] that sync will fill; until then it shows
//! the empty state, or the preview fixtures with `MATTY_PREVIEW=1`.

pub(crate) mod composer_box;
mod find;
pub(crate) mod format_bar;
pub(crate) mod jump_date;
pub(crate) mod links_dialog;
pub(crate) mod outgoing;
pub(crate) mod tick_tasks;
pub(crate) use outgoing::{
    fix_mention, mentions_attachment, mentions_secret, mistyped_mention, repeats_recent,
    substituted, substitution,
};

use gpui_icons::{LucideIcon, lucide};
use gpui_kit::base::TestSupportExt as _;
use std::collections::{HashMap, HashSet};
use std::ops::{Deref, DerefMut};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::base::ElementExt as _;
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window, div, prelude::FluentBuilder as _, px,
};
use matty_model::mentions::{CHANNEL_WIDE, channel_matches, person_match};
pub use matty_model::messages::Burn;

use crate::actions::{self, FocusComposer, MarkChannelRead, ReplyToLastMessage};
use crate::attachments::{PostFile, SendGate, UploadSource};
use crate::channel_settings::{
    ChannelEditEvent, ChannelEditView, ChannelField, NotificationsEvent, NotificationsView,
};
use crate::confirm::Confirm;
use crate::directory::{AddMembersEvent, AddMembersView};
use crate::dnd::{DndDuration, end_time};
use crate::later::Later as _;
use crate::menu_commands;
use crate::pane_part::PanePart;
use crate::post_menu::{self, Act, Place};
use crate::post_row::{self, RowParts, post_message};
use crate::profile::UserProfile;
use crate::settings::{
    ClockFormat, MessageDisplay, SendKey, Settings, SettingsChanged, SettingsStore, listed,
};
use crate::sidebar::{ChannelKind, ChannelRow, TagLook as _};
use crate::slash::Local;
use crate::style::{
    self, Palette, TypeStyleExt as _, col, ghost_icon, ghost_sm, glyph, id, link_sm, link_xs,
    metrics, muted_icon, one_line, outline, outline_sm, primary_sm, row, scaled,
};
use crate::surface::{PostEvent, PostHost, Surface, choices, sends};
use crate::t;
use crate::ui::{
    avatar::{Avatar, AvatarSize},
    badge::Badge,
    button::{Button, ButtonSize, ButtonVariant, style_button},
    composer::{ComposerState, ComposerSuggestion},
    dialog::{DialogHandle, dialog, dialog_popup},
    emoji_picker::{EmojiPicker, EmojiPickerState},
    empty::EmptyContent,
    menu::{Menu, MenuItem, MenuState},
    message::{
        Message, MessageDensity, MessageHighlight, Reaction, day_divider, message_emoji_action,
        new_messages_day_divider, new_messages_divider,
    },
    message_list::{MessageList, MessageListState},
    popover::{hover_popover, popover, popover_popup},
    skeleton::Skeleton,
    spinner::Spinner,
    theme::UiTheme,
};

/// One reaction chip under a post.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostReaction {
    pub emoji: SharedString,
    pub count: usize,
    /// Whether the current user is among the reactors.
    pub mine: bool,
    /// Display names of the other people who reacted, for the tooltip;
    /// may be shorter than `count` while sync is still loading them.
    pub users: Vec<SharedString>,
    /// The same people's usernames, for "Mention who reacted" (#1757);
    /// bots and deactivated people are left out.
    pub usernames: Vec<SharedString>,
}

/// "Mention who reacted" (#1757): the @usernames of everyone else who
/// reacted, once each, and whether some are missing (names still
/// loading, or bots and deactivated people). `None` when there is no one.
pub(crate) fn reactor_mentions(reactions: &[PostReaction]) -> Option<(String, bool)> {
    let mut names: Vec<&str> = Vec::new();
    let mut others = 0;
    for reaction in reactions {
        others += reaction.count - usize::from(reaction.mine);
        for name in &reaction.usernames {
            if !names.contains(&name.as_ref()) {
                names.push(name);
            }
        }
    }
    if names.is_empty() {
        return None;
    }
    let known: usize = reactions
        .iter()
        .map(|reaction| reaction.usernames.len())
        .sum();
    let mentions = names
        .iter()
        .map(|name| format!("@{name}")) // i18n-ignore
        .collect::<Vec<_>>()
        .join(" ");
    Some((mentions, known < others))
}

impl PostReaction {
    /// "You, Priya Nair and Sam Okafor reacted with 👍": everyone who
    /// reacted, by name (#621). People whose names have not loaded yet
    /// count as "and 2 others".
    pub fn summary(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.mine {
            parts.push(t!("chan-reaction-you").to_string());
        }
        parts.extend(self.users.iter().map(|user| user.to_string()));
        let unnamed = self.count.saturating_sub(parts.len());
        if unnamed > 0 {
            parts.push(t!("chan-reaction-others", count = unnamed).to_string());
        }
        let who = match parts.len() {
            0 | 1 => parts.pop().unwrap_or_default(),
            _ => {
                let last = parts.pop().unwrap_or_default();
                let rest = parts.join(&*t!("chan-list-separator"));
                t!("chan-list-and", rest = rest, last = last).to_string()
            }
        };
        t!(
            "chan-reacted-with",
            who = who,
            emoji = crate::emoji::shortcode(&self.emoji)
        )
        .to_string()
    }
}

/// A channel banner's background from its CSS `color`, with black or
/// white text, whichever reads on it, as the official client picks.
pub(crate) fn banner_colors(color: &str) -> Option<(gpui_kit::Rgba, gpui_kit::Hsla)> {
    let background = crate::mattermost_theme::parse_color(color)?;
    let gpui_kit::Rgba { r, g, b, a } = background;
    let foreground = if matty_model::colors::takes_black([r, g, b, a]) {
        gpui_kit::black()
    } else {
        gpui_kit::white()
    };
    Some((background, foreground))
}

/// The header markers after a post's time: "Pinned" and "Saved", in that
/// order, as Mattermost shows them. "Edited" follows a post's words
/// (`links::EditedMark`), or these markers when it has none. Pinned and Saved carry their
/// icon so they read at a glance without competing with the author. Each
/// is its own header child, which centres it on the name and time.
pub fn post_markers(post: &Post, theme: &UiTheme) -> Vec<gpui_kit::AnyElement> {
    let muted = theme.colors.muted_foreground;
    let label = |text: SharedString| {
        div()
            .text(style::META, muted, theme)
            .child(text)
            .into_any_element()
    };
    let icon = |icon: LucideIcon| glyph(icon, metrics::ICON_TINY, muted, theme).into_any_element();
    let mut markers = Vec::new();
    if post.status == PostStatus::Ephemeral {
        markers.extend([icon(LucideIcon::EyeOff), label(t!("chan-only-you"))]);
    }
    if post.pinned {
        markers.extend([icon(LucideIcon::Pin), label(t!("chan-pinned"))]);
    }
    if post.saved {
        markers.extend([icon(LucideIcon::Bookmark), label(t!("chan-saved"))]);
    }
    markers
}

/// How many of the tasks in a message's checklist are ticked, and how
/// many there are (#1733), or `None` when it has none. Tasks in code
/// blocks don't count; nested ones do.
pub fn task_progress(body: &str) -> Option<(usize, usize)> {
    if !body.contains("[ ]") && !body.contains("[x]") && !body.contains("[X]") {
        return None;
    }
    let tasks = tick_tasks::tasks(body);
    let done = tasks.iter().filter(|task| task.ticked).count();
    (!tasks.is_empty()).then_some((done, tasks.len()))
}

/// "3 of 5 done" in a message's header, for its checklist (#1733).
pub fn task_marker(done: usize, total: usize, theme: &UiTheme) -> gpui_kit::AnyElement {
    let muted = theme.colors.muted_foreground;
    let color = if done == total {
        theme.colors.success
    } else {
        muted
    };
    row(theme, 1.)
        .text(style::META, color, theme)
        .child(glyph(
            LucideIcon::ListChecks,
            metrics::ICON_TINY,
            color,
            theme,
        ))
        .child(t!(
            "chan-tasks-done",
            done = done.to_string(),
            total = total.to_string()
        ))
        .into_any_element()
}

/// Opens a post's edit history from its Edited hint.
pub type OpenEditHistory = Arc<dyn Fn(&mut Window, &mut App) + Send + Sync>;

/// Mattermost's "✎ Edited" hint, quieter than muted text: in the header
/// of a post with no text, and after a post's words (`links::EditedMark`).
/// On the user's own post it is a button that opens the edit history, as
/// in the webapp, and right after their edit Undo follows it
/// (`edit_undo`). Edited since the user last read the channel, it says
/// so in the link color (#2038). It is one text line tall with Undo or
/// without, so the line doesn't move when Undo comes and goes.
pub fn edited_hint(
    id: impl Into<gpui_kit::ElementId>,
    open_history: Option<OpenEditHistory>,
    since_read: bool,
    undo: Option<SharedString>,
    theme: &UiTheme,
) -> gpui_kit::AnyElement {
    let id = id.into();
    let line = theme.text(style::META.line);
    // Metadata, like the time beside the name: the muted color, which
    // reaches 4.5:1 (#2146; at 70% it fell to about 2.9:1), or the link
    // color when it is news since the last read.
    let quiet = if since_read {
        theme.colors.link()
    } else {
        theme.colors.muted_foreground
    };
    let marker = row(theme, 1.)
        .h(line)
        .text(style::META, quiet, theme)
        .child(glyph(LucideIcon::Pencil, metrics::ICON_TINY, quiet, theme))
        .child(if since_read {
            t!("chan-edited-since-read")
        } else {
            t!("chan-edited")
        });
    let marker = match open_history {
        None => marker.into_any_element(),
        Some(open_history) => {
            let hover = theme.colors.foreground;
            style::tipped(t!("chan-edit-history"), marker)
                .id(id.clone())
                .cursor_pointer()
                .hover(move |this| this.text_color(hover))
                // A press here starts no text selection in the message.
                .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| {
                    cx.stop_propagation()
                })
                .on_click(move |_, window, cx| {
                    // The row under it opens the thread on a click.
                    cx.stop_propagation();
                    open_history(window, cx)
                })
                .into_any_element()
        }
    };
    h_flex()
        .h(line)
        .child(marker)
        .children(undo.map(|post| undo_edit_button((id, "undo"), post, theme)))
        .into_any_element()
}

/// Undo after the Edited marker of the user's message for a few seconds
/// after they edit it (`edit_undo`): it puts the old text back. Its
/// tooltip names the key that does the same from an empty composer.
pub fn undo_edit_button(
    id: impl Into<gpui_kit::ElementId>,
    post: SharedString,
    theme: &UiTheme,
) -> gpui_kit::AnyElement {
    let id = id.into();
    let tip = actions::tooltip_text(&t!("chan-edit-undo-label"), "Undo edit");
    style::tipped(
        tip,
        div()
            .ml(theme.space(1.5))
            // A press here starts no text selection in the message.
            .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| {
                cx.stop_propagation()
            })
            .child(
                link_sm(id, t!("chan-edit-undo"))
                    // The hint's line, so Undo coming moves nothing.
                    .h(theme.text(style::META.line))
                    .text_size(theme.text(style::META.size))
                    .aria_label(t!("chan-edit-undo-label"))
                    .on_click(move |_, _, cx| {
                        // The row under it opens the thread on a click.
                        cx.stop_propagation();
                        crate::edit_undo::undo(&post, cx);
                    }),
            ),
    )
    .into_any_element()
}

/// Whether the post is the user's own and in the outbox but not on its
/// way: queued while offline, or refused. It can be edited in place or
/// discarded before it is sent (#195).
pub fn waiting_to_send(post: &Post, away: bool) -> bool {
    post.mine
        && post.kind == PostKind::Regular
        && match post.status {
            PostStatus::Sent | PostStatus::Ephemeral => false,
            PostStatus::Pending => away,
            PostStatus::Failed => true,
        }
}

/// Whether the post waits for the connection to come back (#195). It
/// never folds under the post before it, so its clock and "Will send
/// when back online" show even in a run of the user's own posts.
pub fn queued(post: &Post, away: bool) -> bool {
    post.status == PostStatus::Pending && away
}

/// Whether the user may still edit their sent `post` at `now_ms`: the
/// server's `PostEditTimeLimit` refuses an edit once it passes, so the web
/// app stops offering one.
pub(crate) fn editable(post: &Post, limit_secs: Option<u64>, now_ms: i64) -> bool {
    if !post.mine {
        return false;
    }
    match limit_secs {
        Some(limit) if post.created_ms > 0 => {
            let limit_ms = i64::try_from(limit.saturating_mul(1000)).unwrap_or(i64::MAX);
            now_ms.saturating_sub(post.created_ms) < limit_ms
        }
        _ => true,
    }
}

/// The loaded messages under the "New messages" line that mention the
/// user and are not theirs, oldest first (#1513). Older unread ones beyond
/// the loaded page are not counted: the pill never claims what the client
/// cannot see.
fn unread_mentions(model: &ChannelModel, rows: &[Row]) -> Vec<SharedString> {
    rows.iter()
        .skip_while(|row| **row != Row::NewMessages)
        .filter_map(|row| row.post(model))
        .filter(|post| post.mentions_me && !post.mine)
        .map(|post| post.id.clone())
        .collect()
}

/// Post `from` and every loaded message drawn below it, oldest first,
/// leaving out system messages (#2026).
fn posts_from(model: &ChannelModel, rows: &[Row], from: &str) -> Vec<SharedString> {
    rows.iter()
        .filter_map(|row| row.post(model))
        .skip_while(|post| post.id.as_ref() != from)
        .filter(|post| !post.is_system())
        .map(|post| post.id.clone())
        .collect()
}

/// The user's messages that didn't send, oldest first (#1882).
fn failed_posts(model: &ChannelModel) -> Vec<SharedString> {
    model
        .posts
        .iter()
        .filter(|post| post.mine && post.status == PostStatus::Failed)
        .map(|post| post.id.clone())
        .collect()
}

/// How many messages others wrote from the first unread on; system
/// posts and the user's own don't count (#1843).
fn unread_from(posts: &[Post], first: usize) -> usize {
    posts
        .iter()
        .skip(first)
        .filter(|post| !post.mine && !post.is_system())
        .count()
}

/// The "New messages" line's words: how many, and since when, as
/// "New messages · 12 since 09:05" (#1843). With newer pages not loaded
/// yet, the count says "12+".
fn new_messages_label(channel: &ChannelModel, at_end: bool, names: bool, cx: &App) -> SharedString {
    let unread = channel
        .first_unread
        .and_then(|first| Some((first, channel.posts.get(first)?)));
    let Some((first, post)) = unread else {
        return t!("chan-new-messages");
    };
    let count = unread_from(&channel.posts, first);
    if count == 0 {
        return t!("chan-new-messages");
    }
    let count = if at_end {
        count.to_string()
    } else {
        format!("{count}+")
    };
    let time = ClockFormat::current(cx).format(post.time);
    if !names {
        return t!("chan-new-messages-since", count = count, time = time);
    }
    // Who wrote them, most recent first (#1881).
    let (names, others) = unread_authors(&channel.posts, first, 2, |author| {
        crate::hidden_users::hidden(author, cx)
    });
    match names.as_slice() {
        [first] => t!(
            "chan-new-messages-from-one",
            count = count,
            time = time,
            first = first.to_string()
        ),
        [first, second] if others == 0 => t!(
            "chan-new-messages-from-two",
            count = count,
            time = time,
            first = first.to_string(),
            second = second.to_string()
        ),
        [first, second] => t!(
            "chan-new-messages-from-more",
            count = count,
            time = time,
            first = first.to_string(),
            second = second.to_string(),
            others = others
        ),
        _ => t!("chan-new-messages-since", count = count, time = time),
    }
}

/// The people who wrote from the first unread on, most recent first: up
/// to `shown` names and how many more (#1881). The user's own messages,
/// system messages and the people they hid don't count.
fn unread_authors(
    posts: &[Post],
    first: usize,
    shown: usize,
    hidden: impl Fn(&str) -> bool,
) -> (Vec<SharedString>, usize) {
    let mut authors = HashSet::new();
    let mut names = Vec::new();
    for post in posts.iter().skip(first).rev() {
        if post.mine || matches!(post.kind, PostKind::System { .. }) || hidden(&post.author_id) {
            continue;
        }
        if authors.insert(&post.author_id) && names.len() < shown {
            names.push(post.author.clone());
        }
    }
    let others = authors.len() - names.len();
    (names, others)
}

fn post_row(model: &ChannelModel, rows: &[Row], post: &str) -> Option<usize> {
    rows.iter()
        .position(|row| row.post(model).is_some_and(|shown| shown.id == post))
}

/// Now, in Unix milliseconds, for [`editable`].
pub(crate) fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

/// The icon beside a channel menu item, after Mattermost's channel menu.
pub(crate) fn header_menu_icon(id: &str) -> Option<LucideIcon> {
    Some(match id.strip_prefix("channel.menu.")? {
        "info" => LucideIcon::Info,
        "favorite" => LucideIcon::Star,
        "mute" => LucideIcon::BellOff,
        "copy-link" => LucideIcon::Link,
        "copy-new" => LucideIcon::ClipboardCopy,
        "jump-date" => LucideIcon::CalendarSearch,
        "links" => LucideIcon::ExternalLink,
        "search-here" => LucideIcon::Search,
        "search-mine-here" => LucideIcon::UserRoundSearch,
        "search-mentions-here" => LucideIcon::AtSign,
        "threads-here" => LucideIcon::MessagesSquare,
        "saved-here" => LucideIcon::Bookmark,
        "notifications" => LucideIcon::Bell,
        "next-message" => LucideIcon::BellDot,
        "notify-only" => LucideIcon::BellRing,
        "remind" => LucideIcon::Clock,
        "keep-unread" => LucideIcon::MailDot,
        "guard" => LucideIcon::ShieldCheck,
        "collapse-previews" => LucideIcon::ListCollapse,
        "integrations" => LucideIcon::Bot,
        "activity" => LucideIcon::UserRoundArrowLeft,
        "changes" => LucideIcon::FilePen,
        "header" | "purpose" => LucideIcon::Pencil,
        "rename" => LucideIcon::PencilLine,
        "banner" => LucideIcon::Flag,
        "add-members" => LucideIcon::UserPlus,
        "manage-members" => LucideIcon::Users,
        "create-like" => LucideIcon::CopyPlus,
        "convert" | "convert-group" => LucideIcon::Lock,
        "archive" => LucideIcon::Archive,
        "leave" => LucideIcon::LogOut,
        "close" => LucideIcon::X,
        _ => return None,
    })
}

/// What changes a channel as a whole, offered at the end of Channel info
/// and in the command palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelTask {
    Banner,
    CreateLike,
    Convert,
    ConvertGroup,
    Archive,
}

impl ChannelTask {
    /// The ones this user may do in `channel`, in order.
    pub fn of(channel: &ChannelModel) -> Vec<Self> {
        let rights = &channel.rights;
        // An archived channel stays as it is until it is unarchived.
        let open = !channel.archived;
        match channel.kind {
            ChannelKind::Public | ChannelKind::Private => [
                (
                    Self::Banner,
                    open && rights.banner && channel.banner.is_some(),
                ),
                (Self::CreateLike, true),
                (Self::Convert, open && rights.convert),
                (Self::Archive, open && rights.archive),
            ]
            .into_iter()
            .filter_map(|(task, may)| may.then_some(task))
            .collect(),
            ChannelKind::Group { .. } => vec![Self::ConvertGroup],
            ChannelKind::Direct { .. } => Vec::new(),
        }
    }

    fn menu_name(self) -> &'static str {
        match self {
            Self::Banner => "banner",
            Self::CreateLike => "create-like",
            Self::Convert => "convert",
            Self::ConvertGroup => "convert-group",
            Self::Archive => "archive",
        }
    }

    pub(crate) fn icon(self) -> Option<LucideIcon> {
        header_menu_icon(&format!("channel.menu.{}", self.menu_name()))
    }

    pub(crate) fn label(self, channel: Option<&ChannelModel>) -> SharedString {
        match self {
            Self::Banner => t!("chan-menu-banner"),
            Self::CreateLike => t!("chan-menu-create-like"),
            Self::Convert if channel.is_some_and(|c| c.kind == ChannelKind::Private) => {
                t!("chan-menu-convert-public")
            }
            Self::Convert => t!("chan-menu-convert"),
            Self::ConvertGroup => t!("chan-menu-convert-group"),
            Self::Archive => t!("chan-menu-archive"),
        }
    }
}

/// The icon a Save or Unsave item shows, as the hover bar's button.
pub(crate) fn save_icon(saved: bool) -> LucideIcon {
    if saved {
        LucideIcon::BookmarkCheck
    } else {
        LucideIcon::Bookmark
    }
}

/// The icon a Pin or Unpin item shows, as the hover bar's button.
pub(crate) fn pin_icon(pinned: bool) -> LucideIcon {
    if pinned {
        LucideIcon::PinOff
    } else {
        LucideIcon::Pin
    }
}

/// The icon a Follow or Unfollow item shows, as Mattermost's.
pub(crate) fn follow_icon(following: bool) -> LucideIcon {
    if following {
        LucideIcon::MessageSquareOff
    } else {
        LucideIcon::MessageSquareCheck
    }
}

/// Every web address `post` links to, in order; none while its text is
/// not on screen (folded, or burn-on-read not yet revealed).
fn links_on_screen(post: &Post, cx: &App) -> Vec<String> {
    if post.burn == Some(Burn::Concealed)
        || crate::hidden_users::folds(&post.author_id, &post.id, &post.body, cx).is_some()
    {
        return Vec::new();
    }
    matty_markdown::web_links(&matty_markdown::parse(&post.body))
}

/// The first web address `post` links to, for O on a selected message.
pub(crate) fn first_web_link(post: &Post, cx: &App) -> Option<SharedString> {
    links_on_screen(post, cx).into_iter().next().map(Into::into)
}

/// The distinct web addresses `post` links to, in order and at most
/// [`OPEN_ALL_LINKS`], for "Open all links" (#1901).
pub(crate) fn web_links(post: &Post, cx: &App) -> Vec<SharedString> {
    let mut seen = HashSet::new();
    links_on_screen(post, cx)
        .into_iter()
        .filter(|link| link.starts_with("http") && seen.insert(link.clone()))
        .take(OPEN_ALL_LINKS)
        .map(Into::into)
        .collect()
}

/// The most links "Open all links" opens at once (#1901).
const OPEN_ALL_LINKS: usize = 20;

/// Whether the post can be quoted into a composer that is open: a sent,
/// ordinary message with words, as the official client's Quote.
pub(crate) fn quotable(post: &Post) -> bool {
    post.status == PostStatus::Sent
        && post.kind == PostKind::Regular
        && post.burn.is_none()
        && !post.body.trim().is_empty()
}

/// A post as a Markdown quote naming who wrote it and when (#1530), for
/// pasting elsewhere. The window adds the permalink, which only it knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuoteCopy {
    pub post: SharedString,
    quote: String,
    author: SharedString,
    when: String,
}

impl QuoteCopy {
    /// The quote of `post`, with its full date so it still reads right
    /// tomorrow.
    pub(crate) fn new(post: &Post, cx: &App) -> Self {
        let clock = ClockFormat::current(cx).format(post.time);
        Self {
            post: post.id.clone(),
            quote: quoted("", &post.body).trim_end().to_string(),
            author: post.author.clone(),
            when: if post.date.is_empty() {
                clock.to_string()
            } else {
                t!(
                    "chan-sent-at",
                    date = post.date.to_string(),
                    time = clock.to_string()
                )
                .to_string()
            },
        }
    }

    /// The text copied: the quote, then "— Ada, [date at time](link)".
    pub fn text(&self, link: Option<&str>) -> String {
        let when = match link {
            Some(link) => format!("[{}]({link})", self.when),
            None => self.when.clone(),
        };
        format!("{}\n>\n> — {}, {when}", self.quote, self.author)
    }
}

/// Where "Back" returns after a jump (#1506).
#[derive(Clone, Debug, PartialEq)]
enum JumpedFrom {
    /// The newest messages, followed as they come.
    Newest,
    /// This post, this far into it from the list's top.
    Post(SharedString, Pixels),
}

/// "Reply privately" (#1502): the person whose direct message the quote
/// goes into, and the quote, until that conversation shows.
#[derive(Default)]
pub(crate) struct PrivateReply(pub Option<(SharedString, String)>);

impl gpui_kit::Global for PrivateReply {}

/// "Continue in the channel" (#1731): the channel whose composer a
/// thread reply's quote goes into, and the quote, until it shows.
#[derive(Default)]
pub(crate) struct ChannelQuote(pub Option<(SharedString, String)>);

impl gpui_kit::Global for ChannelQuote {}

/// `body` as a Markdown quote to add after `existing` composer text: each
/// line marked with `>`, apart from what was there by a blank line, with
/// a blank line after it for the reply.
pub(crate) fn quoted(existing: &str, body: &str) -> String {
    let quote = body
        .lines()
        .map(|line| {
            if line.is_empty() {
                ">".to_string()
            } else {
                format!("> {line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!("{}{quote}\n\n", blank_line_after(existing))
}

/// What sets text added after `existing` apart by a blank line.
pub(crate) fn blank_line_after(existing: &str) -> &'static str {
    if existing.trim().is_empty() || existing.ends_with("\n\n") {
        ""
    } else if existing.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    }
}

/// [`editable`] under the server's limit, now.
pub(crate) fn editable_now(post: &Post, cx: &App) -> bool {
    editable(
        post,
        crate::priority::Features::read(cx).edit_limit_secs,
        now_ms(),
    )
}

/// Whether "Move to another channel…" can repost `post` and delete it
/// here (#1794): the user's own sent message, alone, with nothing that
/// can't come along: no replies, reactions, files or burn-on-read.
pub(crate) fn movable_mine(post: &Post) -> bool {
    post.mine
        && post.status == PostStatus::Sent
        && post.kind == PostKind::Regular
        && post.root_id.is_empty()
        && post
            .replies
            .as_ref()
            .is_none_or(|replies| replies.count == 0)
        && post.reactions.is_empty()
        && post.files.is_empty()
        && post.burn.is_none()
        && post.priority.is_none()
}

/// The nearest earlier message in `posts` that `id` could become a reply
/// to (#1895): sent, an ordinary message, and not a burn-on-read one.
fn thread_above<'a>(posts: &'a [Post], id: &str) -> Option<&'a Post> {
    let at = posts.iter().position(|post| post.id.as_ref() == id)?;
    posts[..at].iter().rev().find(|post| {
        post.status == PostStatus::Sent && post.kind == PostKind::Regular && post.burn.is_none()
    })
}

/// Whether the user may delete the post: their own, sent or waiting to
/// send, or anyone's sent post when `delete_others` (#106).
pub(crate) fn deletable(post: &Post, away: bool, delete_others: bool) -> bool {
    if post.mine {
        return post.status == PostStatus::Sent || waiting_to_send(post, away);
    }
    delete_others && post.status == PostStatus::Sent && post.kind == PostKind::Regular
}

/// What a message copies before its text when a selection spans several
/// messages (#108): "Ada [12:24]: ", so each message reads as one line.
/// The clock time, even while the post is still sending.
pub(crate) fn copy_prefix(post: &Post, cx: &App) -> String {
    let time = ClockFormat::current(cx).format(post.time);
    format!("{} [{time}]: ", post.author)
}

/// `post` as one of several copied together, under its [`copy_prefix`].
fn copied(post: &Post, markdown: bool, cx: &App) -> String {
    let body = if markdown {
        post.body.to_string()
    } else {
        plain_text(&post.body)
    };
    crate::ui::message::join_copy_prefix(&copy_prefix(post, cx), &body)
}

/// Picked posts as one text, in channel order (#1499).
pub(crate) fn picked_text(posts: &[Post], markdown: bool, cx: &App) -> String {
    posts
        .iter()
        .map(|post| copied(post, markdown, cx))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether [`thread_text`] has the post.
fn copies(post: &Post) -> bool {
    post.status == PostStatus::Sent && !post.is_system() && post.burn != Some(Burn::Concealed)
}

/// A whole thread as one text (#1517): the root and the loaded replies,
/// each "Ada [12:24]: text", with a day line wherever the day changes when
/// the thread spans days. Unsent, system and unrevealed burn-on-read posts
/// stay out; `unloaded` earlier replies are named, never silently dropped.
pub(crate) fn thread_text<'a>(
    root: &'a Post,
    replies: &'a [Post],
    unloaded: usize,
    markdown: bool,
    cx: &App,
) -> String {
    let root = std::iter::once(root).filter(|post| copies(post));
    let replies: Vec<&Post> = replies.iter().filter(|post| copies(post)).collect();
    let days = root
        .clone()
        .chain(replies.iter().copied())
        .any(|post| replies.first().is_some_and(|first| first.day != post.day));
    let mut lines = Vec::new();
    let mut day: Option<&SharedString> = None;
    let mut line = |post: &'a Post, lines: &mut Vec<String>| {
        if days && day != Some(&post.day) {
            // The full date: "Yesterday" goes stale once pasted.
            let date = if post.date.is_empty() {
                &post.day
            } else {
                &post.date
            };
            lines.push(format!("— {date} —"));
            day = Some(&post.day);
        }
        lines.push(copied(post, markdown, cx));
    };
    for post in root {
        line(post, &mut lines);
    }
    if unloaded > 0 {
        lines.push(t!("pane-copy-thread-unloaded", count = unloaded).to_string());
    }
    for post in replies {
        line(post, &mut lines);
    }
    lines.join("\n")
}

/// How long ago `created_ms` was, while under an hour (#1805):
/// `Some(0)` for under a minute, else whole minutes.
pub(crate) fn minutes_ago(created_ms: i64, now_ms: i64) -> Option<i64> {
    let ago = now_ms - created_ms;
    (created_ms > 0 && (0..60 * 60_000).contains(&ago)).then_some(ago / 60_000)
}

/// A sent post's time as the header shows it: "now" or "12 min" for a
/// recent one when Preferences ask (#1805), else its clock time.
pub(crate) fn shown_time(
    post: &Post,
    status: PostStatus,
    clock: &SharedString,
    cx: &App,
) -> SharedString {
    if status != PostStatus::Sent || !crate::settings::get(cx).relative_times {
        return clock.clone();
    }
    let now = crate::clock::now().timestamp().as_millisecond();
    match minutes_ago(post.created_ms, now) {
        Some(0) => t!("chan-time-now"),
        Some(minutes) => t!("chan-time-minutes", minutes = minutes),
        None => clock.clone(),
    }
}

/// The time a row shows for `post`, drawn as `status` (see
/// [`crate::post_row::SendGrace`]).
pub(crate) fn post_time(post: &Post, status: PostStatus, away: bool, cx: &App) -> SharedString {
    match status {
        PostStatus::Sent | PostStatus::Ephemeral => {
            ClockFormat::current(cx).format(post.time).into()
        }
        PostStatus::Pending if away => t!("chan-pending-offline"),
        PostStatus::Pending => t!("chan-sending"),
        PostStatus::Failed => t!("chan-not-sent"),
    }
}

/// The picture beside an `@` suggestion, whose user id `user_id` finds by
/// username, and the emoji beside a `:` one; `~` and `/` rows and the group
/// mentions keep their icon. Shared by the channel and thread composers.
pub(crate) fn suggestion_leading(
    user_id: impl Fn(&str, &App) -> Option<SharedString> + 'static,
) -> impl Fn(&ComposerSuggestion, &mut Window, &mut App) -> Option<gpui_kit::AnyElement> + 'static {
    move |suggestion, _, cx| {
        let value = &suggestion.value;
        // Groups and @here, @channel and @all show their icon.
        if suggestion.icon.is_some() || value.starts_with(['~', '/']) {
            return None;
        }
        if let Some(username) = value.strip_prefix('@') {
            let avatar = Avatar::new(id!("suggest.{username}"))
                .size(AvatarSize::Sm)
                .initials(suggestion.label.to_string());
            let user_id = user_id(username, cx).unwrap_or_default();
            return Some(crate::avatars::with_picture(avatar, &user_id, cx).into_any_element());
        }
        let custom = value
            .strip_prefix(':')
            .and_then(|value| value.strip_suffix(':'));
        let Some(name) = custom else {
            return Some(div().child(value.clone()).into_any_element());
        };
        // A custom emoji, once its image has landed.
        crate::emoji::custom_source(name, cx).map(|source| {
            crate::ui::theme::primitives::image(source)
                .size(UiTheme::read(cx).text(18.))
                .into_any_element()
        })
    }
}

/// A composer holding `body` to edit a post in place: the format
/// shortcuts apply and Escape runs `cancel`.
pub(crate) fn edit_composer(
    body: SharedString,
    cancel: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Entity<ComposerState> {
    let composer = cx.new(|cx| {
        let this = cx.weak_entity();
        let mut state = ComposerState::new(12, window, cx);
        state.set_value(body, window, cx);
        let input = state.input().clone();
        state.set_on_key(move |keystroke, window, cx| {
            if keystroke.key == "escape" {
                cancel(window, cx);
                return true;
            }
            this.upgrade().is_some_and(|editor| {
                format_bar::indent_key(&editor, &input, keystroke, window, cx)
                    || apply_format(&editor, keystroke, window, cx)
            })
        });
        state
    });
    crate::updater::watch_composer(&composer, cx);
    #[cfg(not(target_family = "wasm"))]
    crate::spelling::check(&composer, cx);
    let focus = composer.clone();
    window.on_next_frame(move |window, cx| {
        focus.update(cx, |composer, cx| {
            let end = composer.value(cx).len();
            composer.set_selection(end..end, cx);
            composer.focus(window, cx);
        });
    });
    composer
}

/// What the edit box's paperclip does.
pub(crate) type EditAttach = Box<dyn Fn(&gpui_kit::ClickEvent, &mut Window, &mut App)>;

/// The edit box's own buttons beside its formatting: attach, while the
/// post's files can change, and emoji.
pub(crate) struct EditTools {
    pub attach: Option<EditAttach>,
    pub emoji: Option<gpui_kit::AnyElement>,
}

/// The in-place editor for a post, laid out as the composer: one box with
/// the text, the formatting bar and its Aa, attach and emoji, and Cancel
/// and Save at its right end; the post's files, the mention note and the
/// key hint under it. `prefix` scopes the ids.
pub(crate) fn post_editor(
    prefix: &str,
    editor: &crate::post_row::EditBox,
    files: Vec<crate::ui::attachment::Attachment>,
    tools: EditTools,
    cancel: impl Fn(&mut Window, &mut App) + 'static,
    save: impl Fn(SharedString, &mut Window, &mut App) + 'static,
    cx: &App,
) -> gpui_kit::Div {
    let theme = UiTheme::read(cx).clone();
    let (composer, cap) = (&editor.composer, editor.cap);
    let text = composer.clone();
    let cancel = ghost_sm(id!("{prefix}.cancel"), t!("chan-cancel"))
        .on_click(move |_, window, cx| cancel(window, cx));
    let save =
        primary_sm(id!("{prefix}.save"), t!("chan-save-edit")).on_click(move |_, window, cx| {
            let value = text.read(cx).value(cx);
            save(value, window, cx)
        });
    let mut box_ = composer_box::ComposerBox::new(prefix.to_owned(), composer, cap).tools(
        format_bar::format_tools(composer, &editor.heading, &editor.date),
    );
    if let Some(attach) = tools.attach {
        box_ = box_.attach(move |event, window, cx| attach(event, window, cx));
    }
    let box_ = box_
        .trailing(tools.emoji)
        .trailing(Some(div().w(theme.space(1.))))
        .trailing(Some(cancel))
        .trailing(Some(save));
    col(&theme, 2.)
        .key_context(actions::EDIT_BOX)
        // Aa's key works here as in the composer.
        .on_action(|_: &actions::ToggleFormatting, _, cx| composer_box::toggle_format_bar(cx))
        .pt(theme.space(1.))
        .child(box_)
        // The post's files, each removable, under the text as in
        // Mattermost's edit box.
        .children(
            (!files.is_empty())
                .then(|| crate::ui::attachment::attachment_group(id!("{prefix}.files"), files, cx)),
        )
        // An edit notifies nobody, so a mention in it says so, as
        // Mattermost's edit box does.
        .children(has_mention(&composer.read(cx).value(cx)).then(|| {
            row(&theme, 1.5)
                .muted(&theme)
                .child(
                    lucide(LucideIcon::Info)
                        .size(theme.text(14.))
                        .text_color(theme.colors.muted_foreground),
                )
                .child(t!("chan-edit-mention-note"))
        }))
        // The keys, under the box as Mattermost's "ENTER to Save, ESC to
        // Cancel".
        .child(div().muted(&theme).child(t!("chan-edit-hint")))
}

/// Whether `text` @mentions someone: an `@` at a word's start, followed by
/// a name.
fn has_mention(text: &str) -> bool {
    text.match_indices('@').any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + 1..].chars().next();
        before.is_none_or(|c| !c.is_alphanumeric() && c != '@')
            && after.is_some_and(char::is_alphanumeric)
    })
}

/// What deleting a sent post does: gone for everyone in `place`, and a
/// root takes its `replies` with it, as on the server (#118).
/// With Undo delete on (#1542) it says how long Undo lasts instead.
fn delete_description(place: &str, replies: usize, undo_seconds: u8) -> SharedString {
    if undo_seconds > 0 {
        return t!(
            "chan-delete-description-undo",
            place = place.to_string(),
            replies = replies,
            seconds = undo_seconds
        );
    }
    t!(
        "chan-delete-description",
        place = place.to_string(),
        replies = replies
    )
}

/// How long Undo lasts for a delete of the user's own post (`mine`) or
/// someone else's (#1542); 0 when it goes at once.
fn undo_seconds(mine: bool, cx: &App) -> u8 {
    if crate::held_deletes::waits(mine, cx) {
        crate::settings::get(cx).undo_delete
    } else {
        0
    }
}

/// "Delete this message?", or "Discard this message?" for one the server
/// never got (#195), naming `place` it is removed from. `id` scopes the
/// ids.
pub(crate) fn delete_confirm(
    id: &'static str,
    post: Option<&Post>,
    unsent: bool,
    place: &str,
    replies: usize,
    cx: &App,
) -> Confirm {
    use crate::ui::alert::{Alert, AlertVariant};
    let common = Confirm {
        id: id.into(),
        cancel: t!("chan-cancel"),
        destructive: true,
        ..Default::default()
    };
    if unsent {
        return Confirm {
            name: Some(t!("chan-discard-label")),
            title: t!("chan-discard-title"),
            detail: t!("chan-discard-description"),
            action: t!("chan-discard"),
            ..common
        };
    }
    // Deleting here leaves the other workspace's copy in place there.
    let shared = post.filter(|post| post.remote).map(|post| {
        Alert::new(id!("{id}.shared"))
            .variant(AlertVariant::Warning)
            .icon(LucideIcon::TriangleExclamationPoint)
            .title(t!("chan-delete-shared-title"))
            .description(if post.root_id.is_empty() {
                t!("chan-delete-shared-message")
            } else {
                t!("chan-delete-shared-reply")
            })
            .into_any_element()
    });
    let undo = undo_seconds(post.is_some_and(|post| post.mine), cx);
    Confirm {
        name: Some(t!("chan-delete-label")),
        title: t!("chan-delete-title"),
        detail: delete_description(place, replies, undo),
        action: t!("chan-delete"),
        body: shared,
        ..common
    }
}

/// "Leave …?", from the channel's menu and its info. `mute` is what the
/// offer to mute it instead does; a private channel needs an invite to
/// come back (#2043).
pub(crate) fn leave_confirm(
    name: &str,
    private: bool,
    mute: Option<impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static>,
) -> Confirm {
    Confirm {
        id: "channel.leave".into(),
        name: Some(t!("chan-leave-label")),
        title: t!("chan-leave-title", name = name.to_string()),
        detail: if private {
            t!("chan-leave-description-private")
        } else {
            t!("chan-leave-description")
        },
        cancel: t!("chan-cancel"),
        action: t!("chan-leave"),
        destructive: true,
        other: mute.map(|mute| {
            outline("channel.leave.mute", t!("chan-leave-mute-instead"))
                .on_click(mute)
                .into_any_element()
        }),
        ..Default::default()
    }
}

/// "Delete 3 messages?" for messages picked together (#1889).
fn delete_many_confirm(count: usize, place: &str, cx: &App) -> Confirm {
    let place = place.to_string();
    let undo = undo_seconds(true, cx);
    Confirm {
        id: "post.delete-many".into(),
        host: Some("post.delete".into()),
        name: Some(t!("chan-delete-many-label")),
        title: t!("chan-delete-many-title", count = count),
        detail: if undo > 0 {
            t!(
                "chan-delete-many-description-undo",
                place = place,
                seconds = undo
            )
        } else {
            t!("chan-delete-many-description", place = place)
        },
        cancel: t!("chan-cancel"),
        action: t!("chan-delete-many", count = count),
        destructive: true,
        ..Default::default()
    }
}

/// The tooltip builder for a message's reaction chips, looking each chip
/// up in `reactions` by emoji: the emoji large, who reacted with its
/// shortcode, and what a click does, as Mattermost's (#679).
pub fn reaction_tooltip(
    reactions: Vec<PostReaction>,
) -> impl Fn(&Reaction, &mut Window, &mut App) -> gpui_kit::AnyView + 'static {
    move |reaction, _, cx| {
        let found = reactions.iter().find(|r| r.emoji == reaction.emoji);
        let text = found.map(PostReaction::summary).unwrap_or_default();
        let hint = if reaction.reacted {
            t!("chan-reaction-click-remove")
        } else {
            t!("chan-reaction-click-add")
        };
        gpuicn::message::reaction_tooltip(reaction, text.into(), Some(hint), cx)
    }
}

/// Where a post is on its way to the server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PostStatus {
    #[default]
    Sent,
    /// In the outbox; drawn at reduced opacity.
    Pending,
    /// The send failed; the row offers Retry and Delete.
    Failed,
    /// Only the viewer sees it and the server does not keep it (#211):
    /// marked "Only visible to you", it can only be copied or dismissed.
    Ephemeral,
}

impl PostStatus {
    pub(crate) fn outgoing() -> Self {
        // Online fixtures have no sync response to replace the local row,
        // unless they stand in for one.
        if crate::preview::enabled()
            && crate::preview::queued() == 0
            && crate::preview::send_confirms_after().is_none()
        {
            Self::Sent
        } else {
            Self::Pending
        }
    }
}

/// The time, day and date of the composer's own row for a send made at
/// `now` (ms), and whether it joins the run of `posts` above it, as sync's
/// copy of the send and then the server's will have them: each takes the
/// row's place without changing it.
pub(crate) fn outgoing_stamp(posts: &[Post], now: i64) -> (u16, SharedString, SharedString, bool) {
    let zone = crate::clock::zone();
    let today = jiff::Timestamp::from_millisecond(now)
        .map(|at| at.to_zoned(zone.clone()).date())
        .unwrap_or_default();
    let (time, day, date) = crate::transcript::when(now, &zone, today);
    // As the transcript groups a run: the same author, under their own
    // name, the same day and a few minutes apart.
    let continues = posts.last().is_some_and(|last| {
        last.mine
            && last.kind == PostKind::Regular
            && last.status != PostStatus::Ephemeral
            && last.webhook.is_none()
            && last.ai_generated.is_none()
            && last.created_ms > 0
            && last.burn.is_none()
            && crate::transcript::within_group(last.created_ms, now)
            && last.day == day
    });
    (time, day, date, continues)
}

/// Where the edit box's added files' upload ids start.
const EDIT_UPLOAD_PREFIX: &str = "edit-upload";

/// Mattermost's default `MaxPostSize`, until the server's config arrives.
pub const DEFAULT_MAX_POST_SIZE: usize = 16383;

/// Characters from which the composer counts a draft's words (#1781).
const LONG_DRAFT: usize = 500;

/// The words in `text`, once it is long enough to show them (`chars`
/// characters); 0 before, which saves counting every keystroke.
fn draft_words(text: &str, chars: usize) -> usize {
    if chars < LONG_DRAFT {
        return 0;
    }
    text.split_whitespace().count()
}

/// How a post draws (#104).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PostKind {
    /// A message someone wrote.
    #[default]
    Regular,
    /// A system message, already worded in `body`: a muted line with no
    /// author, actions or reactions that ends the run of grouped posts.
    /// `activity` marks joins and leaves, which arrive combined into one
    /// row ("Ada, Sam and 3 others joined the channel.").
    /// `change` marks someone else's header, purpose or name change,
    /// which a channel can hide (#1758).
    System { activity: bool, change: bool },
    /// A type Matty does not draw yet, such as a plugin's `custom_*`
    /// post: a card that offers to open it in the browser. Holds the type.
    Unsupported(SharedString),
}

/// A `+:name:` or `-:name:` message: as in Mattermost, it adds or takes
/// off that reaction on the latest message instead of being sent. Gives
/// whether to add, and the emoji as a reaction holds it; `None` for any
/// other text or an emoji the server does not know.
pub(crate) fn reaction_shortcut(text: &str, cx: &App) -> Option<(bool, SharedString)> {
    let text = text.trim_end();
    let (add, rest) = match text.split_at_checked(1)? {
        ("+", rest) => (true, rest),
        ("-", rest) => (false, rest),
        _ => return None,
    };
    let name = rest.strip_prefix(':')?.strip_suffix(':')?;
    if name.is_empty() || name.contains([':', ' ', '\t', '\n']) {
        return None;
    }
    let emoji = match crate::emoji::glyph(name) {
        Some(glyph) => glyph,
        None => {
            let custom = cx.try_global::<crate::emoji::CustomEmoji>()?;
            custom.contains(name).then(|| format!(":{name}:").into())?
        }
    };
    Some((add, emoji))
}

/// The newest post a reaction shortcut reacts to: sent, and not a
/// system message.
pub(crate) fn latest_reactable<'a>(
    posts: impl DoubleEndedIterator<Item = &'a Post>,
) -> Option<&'a Post> {
    posts
        .rev()
        .find(|post| post.status == PostStatus::Sent && !post.is_system())
}

/// The edit `s/old/new/` makes (#1501): the user's latest message in
/// `posts`, with its new body, when that message is still editable and
/// holds `old`. Only the latest one, as in Slack and Discord.
pub(crate) fn substitution_edit<'a>(
    posts: impl DoubleEndedIterator<Item = &'a Post>,
    text: &str,
    max: usize,
    cx: &App,
) -> Option<(SharedString, SharedString)> {
    let (old, new) = substitution(text)?;
    // The latest one even while it is still sending: an older one is
    // never what the user meant.
    let post = posts
        .rev()
        .find(|post| post.mine && post.kind == PostKind::Regular)?;
    if post.status != PostStatus::Sent || !editable_now(post, cx) {
        return None;
    }
    let body = substituted(&post.body, old, new)?;
    (body != post.body.as_ref() && body.chars().count() <= max)
        .then(|| (post.id.clone(), body.into()))
}

/// Whether the user already reacted to `post` with `emoji`.
pub(crate) fn has_my_reaction(post: &Post, emoji: &str) -> bool {
    post.reactions
        .iter()
        .any(|reaction| reaction.emoji == emoji && reaction.mine)
}

/// "Write to Town Square", or to the person in a direct message, as
/// Mattermost's composer says.
fn composer_placeholder(model: Option<&ChannelModel>) -> SharedString {
    match model {
        Some(channel) => t!("chan-placeholder", name = channel.name.to_string()),
        None => t!("chan-placeholder-none"),
    }
}

/// A sidebar category as the channel name menu's Move to sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveTarget {
    pub id: SharedString,
    pub name: SharedString,
    pub kind: crate::sidebar::CategoryKind,
    /// The ids of the channels in it.
    pub channels: Vec<SharedString>,
}

/// The sidebar's categories, for the Move to menu.
pub(crate) fn move_targets(categories: &[crate::sidebar::Category]) -> Vec<MoveTarget> {
    categories
        .iter()
        .map(|category| MoveTarget {
            id: category.id.clone(),
            name: category.name.clone(),
            kind: category.kind,
            channels: category.rows.iter().map(|row| row.id.clone()).collect(),
        })
        .collect()
}

/// One post, already formatted for display: sync does the time zone and
/// Markdown rewriting, the view only draws.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Post {
    pub id: SharedString,
    pub author: SharedString,
    /// The author's user id, for their profile picture; empty when unknown.
    pub author_id: SharedString,
    pub kind: PostKind,
    /// Minutes since midnight in the user's zone; `ClockFormat` prints it.
    pub time: u16,
    /// The day divider label this post falls under ("Today", "Yesterday", a date).
    pub day: SharedString,
    /// The full date for the time's tooltip, such as "Tuesday, November 3,
    /// 2026"; the view adds " at " and the clock time. Empty while a send
    /// is pending.
    pub date: SharedString,
    /// Markdown body.
    pub body: SharedString,
    pub reactions: Vec<PostReaction>,
    pub mentions_me: bool,
    /// Which of the body's mentions are the viewer's, to fill as in
    /// Mattermost; other mentions read as links.
    pub own_mentions: crate::links::OwnMentions,
    /// The channels the server found the body mentions, which link even
    /// when the user is not in them.
    pub channel_mentions: crate::links::ChannelMentions,
    pub edited: bool,
    /// Someone else edited it after the user last read the channel
    /// (#2038).
    pub edited_since_read: bool,
    /// True when the previous post is from the same author within five
    /// minutes; the row then hides its avatar and header.
    pub continues: bool,
    /// Written by the current user: Edit and Delete appear in its menu.
    pub mine: bool,
    /// When it was posted, in Unix milliseconds, for the server's edit
    /// time limit; 0 while unknown or still sending.
    pub created_ms: i64,
    pub saved: bool,
    pub pinned: bool,
    pub status: PostStatus,
    /// Why a send failed, as a sentence, when that is known.
    pub not_sent: Option<SharedString>,
    /// The thread under this post, when it has one, for the reply footer
    /// (Collapsed Reply Threads, PLAN §4.4).
    pub replies: Option<ReplySummary>,
    /// Whether the user follows a root post nobody has answered yet, under
    /// collapsed reply threads: its menu offers Follow message, as the
    /// webapp's does.
    pub follow_message: Option<bool>,
    /// The root post's id when this post is a reply; empty for a root.
    pub root_id: SharedString,
    /// What a reply answers, drawn above it in the channel while collapsed
    /// reply threads are off (#123); `None` when the row above is already
    /// in the same thread.
    pub reply_to: Option<ReplyContext>,
    /// Files on the post (PLAN §4.6).
    pub files: Vec<PostFile>,
    /// Link previews and message attachments under the body (#187).
    pub embeds: Vec<crate::embeds::Embed>,
    /// Sizes the server measured for images in the body, by URL
    /// (`metadata.images`), so inline images keep their box before they
    /// load (#159).
    pub image_sizes: Vec<(SharedString, u32, u32)>,
    /// Its priority label and acknowledgements (#220).
    pub priority: Option<crate::priority::Shown>,
    /// The webhook it came from, whose icon it shows.
    pub webhook: Option<crate::webhooks::Webhook>,
    /// The tag beside its author's name, as in Mattermost: "Automatic
    /// reply" on the server's out-of-office reply for them
    /// (`system_auto_responder`), "Bot" for a bot or webhook, "Guest".
    pub tag: Option<crate::profile::AuthorTag>,
    /// The author's custom status, whose emoji follows their name as in
    /// Mattermost.
    pub author_status: Option<crate::custom_status::StatusLine>,
    /// A burn-on-read message (licensed servers): hidden until the reader
    /// reveals it, then gone once its time runs out.
    pub burn: Option<Burn>,
    /// Came from another workspace through a shared channel, so deleting
    /// it here leaves the other workspace's copy.
    pub remote: bool,
    /// The AI-generated mark's tooltip, when an AI agent wrote the post
    /// (`props.ai_generated_by`): "AI-generated", or who posted it for the
    /// agent, as in Mattermost 11.
    pub ai_generated: Option<SharedString>,
    /// The call this post is of, drawn as a card where this build joins
    /// calls.
    pub(crate) call: Option<crate::calls::CallPost>,
}

/// When "Remind me" brings a post back, as the webapp offers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemindAt {
    In30Minutes,
    In1Hour,
    In2Hours,
    /// Tomorrow at 9:00 in the user's zone.
    Tomorrow,
    /// A time picked in the "Custom…" dialog, in Unix seconds.
    At(i64),
}

impl RemindAt {
    pub const ALL: [Self; 4] = [
        Self::In30Minutes,
        Self::In1Hour,
        Self::In2Hours,
        Self::Tomorrow,
    ];

    pub fn label(self) -> SharedString {
        match self {
            Self::In30Minutes => t!("chan-remind-30-minutes"),
            Self::In1Hour => t!("chan-remind-1-hour"),
            Self::In2Hours => t!("chan-remind-2-hours"),
            Self::Tomorrow => t!("chan-remind-tomorrow"),
            Self::At(_) => t!("chan-remind-custom"),
        }
    }

    /// The moment it names, in Unix seconds, from `now` in `zone`.
    pub fn target(self, now: jiff::Timestamp, zone: &jiff::tz::TimeZone) -> i64 {
        let minutes = match self {
            Self::In30Minutes => 30,
            Self::In1Hour => 60,
            Self::In2Hours => 120,
            Self::At(at) => return at,
            Self::Tomorrow => {
                return end_time(DndDuration::Tomorrow, &now.to_zoned(zone.clone()))
                    .unwrap_or(now.as_second() + 24 * 3600);
            }
        };
        now.as_second() + minutes * 60
    }
}

/// The root a reply answers, for "Commented on Ada's message: …" above the
/// reply while collapsed reply threads are off (#123).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplyContext {
    /// The root author's display name.
    pub author: SharedString,
    /// The root's words as plain text, for one truncated line.
    pub excerpt: SharedString,
}

impl Row {
    /// The message this row shows, if it shows one.
    fn post<'a>(&self, model: &'a ChannelModel) -> Option<&'a Post> {
        match self {
            Self::Post(index) => model.posts.get(*index),
            _ => None,
        }
    }
}

impl Post {
    /// A line the server wrote about the channel, not a message.
    pub(crate) fn is_system(&self) -> bool {
        matches!(self.kind, PostKind::System { .. })
    }

    /// The thread this post opens: its root's, or its own.
    pub fn thread_root(&self) -> SharedString {
        if self.root_id.is_empty() {
            self.id.clone()
        } else {
            self.root_id.clone()
        }
    }
}

/// What the channel shows about a post's thread without loading it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplySummary {
    pub count: usize,
    /// `HH:MM` of the newest reply.
    /// Minutes since midnight in the user's zone.
    pub last_time: u16,
    /// The day divider label of the last reply ("Today", "Yesterday", a
    /// date); only a reply from today shows its time.
    pub last_day: SharedString,
    /// When the newest reply was posted, in Unix milliseconds; 0 when
    /// unknown.
    pub last_at: i64,
    /// Display names of the people who replied, newest first; the footer
    /// shows a few and counts the rest.
    pub participants: Vec<SharedString>,
    /// Their user ids, in the same order, for their pictures.
    pub participant_ids: Vec<SharedString>,
    pub following: bool,
    /// Replies the user has not read yet (#124).
    pub unread_replies: usize,
    /// Mentions of the user among them.
    pub unread_mentions: usize,
}

/// How far below a line of `size` text the baseline of a line of `larger`
/// text sits, both in boxes the same height: GPUI centres a line's glyphs
/// in its box, so smaller text set beside larger rides higher by this.
fn baseline_drop(theme: &UiTheme, larger: f32, size: f32, cx: &App) -> Pixels {
    let text = cx.text_system();
    let id = text.resolve_font(&gpui_kit::font(theme.fonts.body.clone()));
    // Font metrics give the descent below the baseline as a negative number.
    let middle = |size: Pixels| (text.ascent(id, size) - text.descent(id, size).abs()) / 2.;
    middle(theme.text(larger)) - middle(theme.text(size))
}

/// How many faces a thread's reply footer shows; more people show three
/// and a "+N", as in Mattermost.
const THREAD_FACES: usize = 4;

/// What the user may do to a channel, from the permissions their channel,
/// team and system roles grant (#208). Each is true until the roles are
/// known; the server has the last word either way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChannelRights {
    /// Make people channel admins or not: `manage_channel_roles`.
    pub roles: bool,
    /// Add and remove people: `manage_public_channel_members` or
    /// `manage_private_channel_members`.
    pub members: bool,
    /// Rename it and edit its header and purpose:
    /// `manage_public_channel_properties` or
    /// `manage_private_channel_properties`.
    pub edit: bool,
    /// Archive it: `delete_public_channel` or `delete_private_channel`.
    pub archive: bool,
    /// Set its banner: a licensed server's `manage_public_channel_banner`
    /// or `manage_private_channel_banner`.
    pub banner: bool,
    /// Make a public channel private (`convert_public_channel_to_private`)
    /// or a private one public (`convert_private_channel_to_public`).
    pub convert: bool,
    /// Unarchive it: `manage_team`, as the server asks (#965).
    pub unarchive: bool,
    /// Leave it. Nobody may leave a team's default channel, Town Square,
    /// and the server refuses to archive or convert it too.
    pub leave: bool,
    /// The user may not post here: a moderated, read-only channel takes
    /// `create_post` from its members' role, and the composer gives way
    /// to a note, as Mattermost's does.
    pub read_only: bool,
    /// Move a thread from here to another channel: the server's Move
    /// Thread feature is on (it needs a license) and lets this user move
    /// threads out of this kind of channel.
    pub move_thread: bool,
    /// Nobody but admins may react here: a moderated channel took
    /// `add_reaction` from its members' role.
    pub no_reactions: bool,
    /// @channel, @all and @here notify nobody here (moderation took
    /// `use_channel_mentions`), so sending them asks nothing.
    pub no_channel_mentions: bool,
    /// Group mentions notify nobody here (`use_group_mentions`).
    pub no_group_mentions: bool,
    /// Report messages to the team's content reviewers ("Quarantine for
    /// Review"): the server has content flagging on for this team.
    pub flag: bool,
    /// Membership follows linked LDAP or SAML groups: Add members finds
    /// only their members, and nobody but a bot is removed by hand.
    pub group_synced: bool,
    /// Town Square: everyone on the team is in it, so only guests can be
    /// removed (the server refuses anyone else).
    pub guests_only_removable: bool,
    /// A direct or group message with someone from another server, which
    /// the server doesn't let anyone post in (`EnableSharedChannelsDMs`
    /// off).
    pub remote_conversation: bool,
    /// A direct or group message with nobody left in a team the user is
    /// in, while the server keeps messages within teams
    /// (`RestrictDirectMessage` "team"): the composer gives way to a note,
    /// as the official client's does.
    pub no_shared_team: bool,
}

impl ChannelRights {
    const DEFAULT: Self = Self {
        roles: true,
        members: true,
        edit: true,
        archive: true,
        // Banners need a license, so this one waits for the server.
        banner: false,
        convert: true,
        unarchive: true,
        leave: true,
        read_only: false,
        move_thread: false,
        no_reactions: false,
        no_channel_mentions: false,
        no_group_mentions: false,
        flag: false,
        group_synced: false,
        guests_only_removable: false,
        remote_conversation: false,
        no_shared_team: false,
    };
    /// None of them, as for a conversation with people.
    pub const NONE: Self = Self {
        roles: false,
        members: false,
        edit: false,
        archive: false,
        convert: false,
        unarchive: false,
        leave: false,
        ..Self::DEFAULT
    };
}

impl Default for ChannelRights {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// A channel with the posts loaded for it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelModel {
    pub id: SharedString,
    pub name: SharedString,
    pub kind: ChannelKind,
    /// The channel header text, shown after the name when present.
    pub header: Option<SharedString>,
    pub members: usize,
    pub pinned: usize,
    /// How many files the channel holds, from its stats; 0 until they come.
    pub files: usize,
    /// How many guests are in it: the header says so, as Mattermost's does.
    pub guests: usize,
    /// How many time zones its members are in, for "Notify everyone?";
    /// 0 when unknown.
    pub timezones: usize,
    pub favorite: bool,
    /// Muted channels fade in the sidebar and skip notifications.
    pub muted: bool,
    /// The channel purpose, shown in the empty state.
    pub purpose: Option<SharedString>,
    /// Who made a channel and when, for the top of its history (#1147).
    pub created: Option<SharedString>,
    /// The channel's address, which Rename channel edits the end of.
    pub link: Option<SharedString>,
    /// A direct message's other person: the header shows their custom
    /// status and local time (#221).
    pub person: Option<Box<crate::profile::UserProfile>>,
    /// True while the first page of posts is on its way: skeleton rows
    /// instead of the empty state (PLAN §4.5).
    pub loading: bool,
    pub posts: Vec<Post>,
    /// Index of the first post after the user's last view, for the
    /// "New messages" line.
    pub first_unread: Option<usize>,
    /// The server's `MaxPostSize`; the composer counts down to it.
    pub max_post_size: usize,
    /// What the user may do to the channel, as their roles say (#208).
    pub rights: ChannelRights,
    /// The user may delete other people's posts: one of their roles has
    /// `delete_others_posts` (#106), as team and system admins' do by
    /// default. The server has the last word.
    pub delete_others: bool,
    /// Profiles of the people who posted, for the avatar card and `@`
    /// autocomplete.
    pub profiles: Vec<UserProfile>,
    /// `profiles` is the channel's whole member list, not the people who
    /// posted in what is loaded.
    pub members_loaded: bool,
    /// The ids of the channel's admins among `profiles`, once the full
    /// member list loaded (#208).
    pub admins: Vec<SharedString>,
    /// Display names of the people typing right now, for the line under
    /// the transcript.
    pub typing: Vec<SharedString>,
    /// The user's notification settings for this channel.
    pub notifications: ChannelNotifications,
    /// Matty is offline, so no posts may only mean none were saved here
    /// yet (#163).
    pub offline: bool,
    /// Archived (#965): it reads, and the composer gives way to a note.
    pub archived: bool,
    /// A direct message with a deactivated person (#993): it reads, and
    /// the composer gives way to a note, as when archived.
    pub deactivated: bool,
    /// The channel's banner as saved, shown or not, while the server's
    /// license offers banners (Enterprise Advanced); it shows under the
    /// header when on with text and a color.
    pub banner: Option<matty_api::models::ChannelBanner>,
    /// Shared with other servers: the header marks it, as Mattermost does.
    pub shared: bool,
}

choices! {
    /// When a channel notifies, per surface; `Default` follows the account
    /// setting.
    #[derive(Default)]
    pub enum NotifyLevel {
        #[default]
        Default = "default", t!("notify-level-default");
        All = "all", t!("notify-level-all");
        Mentions = "mentions", t!("notify-level-mentions");
        None = "none", t!("notify-level-none");
    }
}

/// A channel's notification preferences, as Mattermost stores them on
/// the membership.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChannelNotifications {
    pub desktop: NotifyLevel,
    pub mobile: NotifyLevel,
    /// Skip @channel, @here and @all in this channel.
    pub ignore_channel_mentions: bool,
    /// Only mentions make the channel bold in the sidebar.
    pub mark_unread_mentions_only: bool,
    /// Follow every new thread in the channel (#995).
    pub auto_follow_threads: bool,
    /// Replies in followed threads notify on the desktop while the channel
    /// notifies only for mentions; `None` follows the account setting.
    pub desktop_threads: Option<bool>,
    /// The same for mobile push notifications.
    pub mobile_threads: Option<bool>,
    /// Desktop notifications here play a sound; `None` follows the account.
    pub sound: Option<bool>,
    /// Which sound they play; `None` follows the account.
    pub sound_name: Option<matty_notify::Sound>,
}

/// How a group message notifies the user, for its intro, as the webapp
/// words it: the channel's desktop level, or the account's where the
/// channel keeps the default. A group message notifies for everything
/// when the account only asks for mentions, so that reads as all.
fn group_notice(muted: bool, level: NotifyLevel, account: Option<NotifyLevel>) -> SharedString {
    if muted {
        return t!("chan-intro-group-muted");
    }
    let level = match (level, account.unwrap_or(NotifyLevel::Mentions)) {
        (NotifyLevel::Default, NotifyLevel::Mentions | NotifyLevel::Default) => NotifyLevel::All,
        (NotifyLevel::Default, account) => account,
        (level, _) => level,
    };
    match level {
        NotifyLevel::Mentions => t!("chan-intro-group-mentions"),
        NotifyLevel::None => t!("chan-intro-group-none"),
        NotifyLevel::All | NotifyLevel::Default => t!("chan-intro-group-all"),
    }
}

/// The handle of the channel every team starts with for chatter, whose
/// intro Mattermost words differently.
const OFF_TOPIC: &str = "off-topic";

/// The day of the row at the top of the transcript: the nearest day
/// divider at or above `top`, or `None` while that divider is itself fully
/// on screen at the top (`into_top` is false), where a floating copy would
/// only cover it.
fn day_above(rows: &[Row], top: usize, into_top: bool) -> Option<SharedString> {
    let (index, label) = rows
        .iter()
        .enumerate()
        .take(top.saturating_add(1))
        .rev()
        .find_map(|(index, row)| match row {
            Row::Day(label) => Some((index, label.clone())),
            _ => None,
        })?;
    (index < top || into_top).then_some(label)
}

/// Whether the post at `index` keeps its hover bar inside its row: the
/// row above is a day or New messages divider, or a post that ends with a
/// code block, whose label or edge a bar over it would hide (#2148).
fn bar_inset(channel: &ChannelModel, index: usize) -> bool {
    let Some(post) = channel.posts.get(index) else {
        return false;
    };
    let Some(before) = index.checked_sub(1).and_then(|at| channel.posts.get(at)) else {
        return true;
    };
    before.day != post.day
        || channel.first_unread == Some(index)
        || before.files.is_empty() && before.embeds.is_empty() && ends_with_code_block(&before.body)
}

/// Whether Markdown `body` ends with a fenced code block.
fn ends_with_code_block(body: &str) -> bool {
    let last = body
        .trim_end()
        .lines()
        .next_back()
        .unwrap_or_default()
        .trim();
    last.len() >= 3 && (last.chars().all(|c| c == '`') || last.chars().all(|c| c == '~'))
}

/// A row in the transcript: posts interleaved with dividers.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Row {
    /// The top row: loading older messages, the start of the channel, or a
    /// failed page with Retry (PLAN §4.2 history).
    History,
    Day(SharedString),
    NewMessages,
    Post(usize),
    /// A system message (#104); never selectable.
    System(usize),
    /// The bottom row: loading newer messages after a jump into the past,
    /// or a failed page with Retry. Empty while the transcript runs to the
    /// newest post.
    Newer,
    /// Bot and integration posts `first..=last` folded into one line
    /// (#1724); never selectable.
    Fold {
        first: usize,
        last: usize,
    },
}

/// The fewest bot and integration posts in a row that fold (#1724); the
/// newest of them stays out of the fold.
const FOLD_RUN: usize = 4;

/// Start fetching with half a history page left to scroll. The list lays
/// out only 400 px beyond the viewport, too little for a network round trip
/// when scrolling quickly.
const HISTORY_PREFETCH_ROWS: usize = 30;
/// How long the pointer rests on a message's replies before they are
/// fetched: longer than it takes to pass over them.
const THREAD_HOVER: Duration = Duration::from_millis(50);
/// How long a channel is open before the replies to its newest message are
/// fetched: longer than channels passed on the way to another one are.
const CHANNEL_REST: Duration = Duration::from_millis(500);

/// Where the transcript stands in the channel's history.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct History {
    /// The oldest post is loaded; nothing more to ask for.
    pub at_start: bool,
    /// An older page is on its way.
    pub loading: bool,
    /// The last older page failed; the top row offers Retry.
    pub failed: bool,
    /// The newest post is loaded. False after a jump into the past, until
    /// newer pages reach the end.
    pub at_end: bool,
    /// A newer page is on its way.
    pub loading_newer: bool,
    /// The last newer page failed; the bottom row offers Retry.
    pub failed_newer: bool,
}

/// How the open channel's own posts are coming, which is not a page of its
/// history: nothing was asked for by scrolling.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum FirstLoad {
    #[default]
    Fine,
    /// The server didn't give them. What was kept from before still shows.
    Failed,
    /// The user asked again.
    Trying,
}

/// The Markdown a composer formatting shortcut wraps the selection in
/// (PLAN §4.3): Cmd/Ctrl+B bold, +I italic, +Alt+K link (Mattermost's
/// bindings), +Shift+X strikethrough and +Shift+C inline code (Slack's),
/// +Alt+Shift+C a code block (Mattermost's).
/// Cmd/Ctrl+K alone stays the quick switcher.
pub(crate) fn format_shortcut(
    keystroke: &gpui_kit::Keystroke,
) -> Option<(&'static str, &'static str)> {
    let mods = &keystroke.modifiers;
    if !(mods.control || mods.platform) || mods.function {
        return None;
    }
    match (keystroke.key.as_str(), mods.shift, mods.alt) {
        ("b", false, false) => Some(("**", "**")),
        ("i", false, false) => Some(("_", "_")),
        ("k", false, true) => Some(("[", "](url)")),
        ("x", true, false) => Some(("~~", "~~")),
        // Shift is Slack's, Alt is Mattermost's.
        ("c", true, false) | ("c", false, true) => Some(("`", "`")),
        // Mattermost's code block; Linux may report the capital.
        ("c" | "C", true, true) => Some((format_bar::FENCE_OPEN, format_bar::FENCE_CLOSE)),
        _ => None,
    }
}

/// The line format Shift+Alt and a digit puts on the selected lines, as in
/// the web app: 9 quotes, 8 bullets, 7 numbers.
pub(crate) fn line_shortcut(keystroke: &gpui_kit::Keystroke) -> Option<format_bar::LineFormat> {
    let mods = &keystroke.modifiers;
    if !mods.alt || mods.control || mods.platform || mods.function {
        return None;
    }
    // Linux reports the shifted character and may drop Shift from it.
    match (keystroke.key.as_str(), mods.shift) {
        ("9", true) | ("(", _) => Some(format_bar::LineFormat::Quote),
        ("8", true) | ("*", _) => Some(format_bar::LineFormat::Bullets),
        ("7", true) | ("&", _) => Some(format_bar::LineFormat::Numbers),
        _ => None,
    }
}

/// Applies a formatting shortcut to `composer` and reports whether the key
/// was one. A link leaves "url" selected so typing replaces it; a selection
/// already in that format loses it.
pub(crate) fn apply_format(
    composer: &Entity<ComposerState>,
    keystroke: &gpui_kit::Keystroke,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    if let Some(format) = line_shortcut(keystroke) {
        let composer = composer.clone();
        window.defer(cx, move |window, cx| {
            composer.update(cx, |composer, cx| {
                format_bar::toggle_lines(composer, format, window, cx)
            });
        });
        return true;
    }
    let mods = &keystroke.modifiers;
    // Only a key that makes a newline: a send held back (an @channel
    // check, an upload) would otherwise gain a marker per press.
    let newline = mods.shift || !crate::settings::get(cx).send_on.submits_on_enter("");
    if keystroke.key == "enter" && newline && !(mods.control || mods.platform || mods.alt) {
        // The editor takes the key on: once it has made the newline, the
        // list goes on from the new line.
        let composer = composer.clone();
        window.defer(cx, move |window, cx| {
            composer.update(cx, |composer, cx| {
                format_bar::continue_list_at_cursor(composer, window, cx)
            });
        });
        return false;
    }
    let Some((before, after)) = format_shortcut(keystroke) else {
        return false;
    };
    // The key arrives from inside the composer's own update, so the edit
    // waits until it has let go of its state.
    let composer = composer.clone();
    window.defer(cx, move |window, cx| {
        composer.update(cx, |composer, cx| {
            format_bar::toggle_format(composer, before, after, window, cx)
        });
    });
    true
}

/// The user's own id, from a post of theirs on screen, for a send that
/// has not come back from sync yet.
pub fn own_id(posts: &[Post]) -> SharedString {
    posts
        .iter()
        .rev()
        .find(|post| post.mine && !post.author_id.is_empty())
        .map(|post| post.author_id.clone())
        .unwrap_or_default()
}

impl ReplySummary {
    /// The thread has replies the user has not read.
    pub fn unread(&self) -> bool {
        self.unread_replies > 0 || self.unread_mentions > 0
    }

    /// Opening the thread reads it.
    pub fn mark_read(&mut self) {
        self.unread_replies = 0;
        self.unread_mentions = 0;
    }

    /// "08:13" for a reply from today, otherwise its day.
    pub fn last_reply_label(&self, clock: ClockFormat) -> SharedString {
        if self.last_day.as_ref() == TODAY {
            clock.format(self.last_time).into()
        } else {
            self.last_day.clone()
        }
    }
}

/// A row as it compares across edits: a post by its id, since its index
/// shifts when a post above it goes.
#[derive(Debug, PartialEq, Eq)]
enum RowKey {
    Post(SharedString),
    Other(Row),
}

/// A name for `url` among the user's own links (#1685): its
/// preview's title, its label in `post`, or the address without its
/// scheme.
fn my_link_label(url: &str, post: &Post) -> String {
    use crate::embeds::Embed;
    let titled = post.embeds.iter().find_map(|embed| match embed {
        Embed::Link(card) if card.url == url && !card.title.is_empty() => {
            Some(card.title.to_string())
        }
        _ => None,
    });
    let labelled = || {
        matty_markdown::link_labels(&matty_markdown::parse(&post.body))
            .into_iter()
            .find(|(address, label)| address == url && !label.trim().is_empty() && label != url)
            .map(|(_, label)| label)
    };
    let titled = titled.or_else(labelled);
    titled.unwrap_or_else(|| matty_model::choices::link_label(url))
}

/// The transcript's list of `rows`: a channel too short to fill the view
/// sits at its bottom, right above the composer, as in Mattermost, with the
/// space above its intro. A longer one scrolls the same either way.
fn transcript_list(rows: usize, cx: &mut Context<MessageListState>) -> MessageListState {
    MessageListState::new(rows, cx).with_alignment(gpui_kit::ListAlignment::Bottom)
}

/// The rows of `before` that differ from `after`, and how many rows of
/// `after` take their place: everything between the common head and tail.
fn changed_rows(before: &[RowKey], after: &[RowKey]) -> (std::ops::Range<usize>, usize) {
    let head = before
        .iter()
        .zip(after)
        .take_while(|(old, new)| old == new)
        .count();
    let tail = before[head..]
        .iter()
        .rev()
        .zip(after[head..].iter().rev())
        .take_while(|(old, new)| old == new)
        .count();
    (head..before.len() - tail, after.len() - head - tail)
}

/// A bot's or integration's post that "Hide bot and integration posts"
/// takes out (#1678): never the user's own, nor one that mentions them.
fn hides_as_integration(post: &Post) -> bool {
    (post.webhook.is_some() || post.tag == Some(crate::profile::AuthorTag::Bot))
        && !post.mine
        && !post.mentions_me
        && matches!(post.kind, PostKind::Regular)
}

/// Channels whose next message notifies whatever their settings
/// (#1768), once; held in memory, so a restart lets them go.
#[derive(Clone, Default)]
pub(crate) struct NextMessage(pub std::collections::HashSet<SharedString>);

impl gpui_kit::Global for NextMessage {}

/// "15:00 UTC is 20:30 your time" for a message holding a time written
/// with its zone (#2037), and the user's time to copy.
pub(crate) fn zoned_time(post: &Post, cx: &App) -> Option<(SharedString, String)> {
    let (written, minutes, offset) = outgoing::find_zoned_time(&post.body)?;
    let (mine, days) = outgoing::zoned_in(post.created_ms, minutes, offset, &crate::clock::zone())?;
    let clock = crate::settings::ClockFormat::current(cx).format(mine);
    let mine = match days {
        0 => clock,
        1 => t!("chan-time-next-day", time = clock).to_string(),
        _ => t!("chan-time-day-before", time = clock).to_string(),
    };
    let label = t!("chan-zoned-time", written = written, mine = mine.clone());
    Some((label, mine))
}

/// Links the user copied this session to messages in private channels
/// and direct or group messages (#2035): post id to the channel's id and
/// name.
#[derive(Clone, Default)]
pub(crate) struct PrivateLinks(pub HashMap<String, (String, String)>);

impl gpui_kit::Global for PrivateLinks {}

/// The usernames of everyone in a channel, by its id, once its whole
/// member list came: for the mistyped mention check (#1853).
#[derive(Default)]
pub(crate) struct MemberNames(pub HashMap<String, Vec<String>>);

impl gpui_kit::Global for MemberNames {}

pub(crate) fn remember_private_link(post_id: &str, channel: String, name: String, cx: &mut App) {
    let mut links = cx.try_global::<PrivateLinks>().cloned().unwrap_or_default();
    links.0.insert(post_id.to_owned(), (channel, name));
    cx.set_global(links);
}

/// The post ids of the permalinks in `text`: what follows `/pl/`.
fn linked_posts(text: &str) -> impl Iterator<Item = &str> {
    text.match_indices("/pl/").filter_map(|(at, _)| {
        let rest = &text[at + 4..];
        let end = rest
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(rest.len());
        (end > 0).then(|| &rest[..end])
    })
}

/// The name of the private place a link in `text` leads to, when it is
/// not `here` (#2035).
pub(crate) fn private_link_elsewhere(
    text: &str,
    here: &str,
    links: &HashMap<String, (String, String)>,
) -> Option<String> {
    linked_posts(text)
        .filter_map(|post| links.get(post))
        .find(|(channel, _)| channel != here)
        .map(|(_, name)| name.clone())
}

/// Whether `channel` alone notifies right now (#1898).
pub(crate) fn notifies_alone(channel: &str, cx: &App) -> bool {
    crate::settings::get(cx).notify_only_from(now_ms()) == Some(channel)
}

/// Whether the next message in `channel` will notify (#1768).
pub(crate) fn watching_next(channel: &str, cx: &App) -> bool {
    cx.try_global::<NextMessage>()
        .is_some_and(|next| next.0.iter().any(|id| id.as_ref() == channel))
}

/// What the user hid in one channel: bot and integration posts (#1678)
/// and join and leave messages (#1722).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Hidden {
    integrations: bool,
    activity: bool,
    /// Header, purpose and name change notes (#1758).
    changes: bool,
}

impl Hidden {
    fn any(self) -> bool {
        self.integrations || self.activity || self.changes
    }

    fn hides(self, post: &Post) -> bool {
        (self.integrations && hides_as_integration(post))
            || (self.activity && matches!(post.kind, PostKind::System { activity: true, .. }))
            || (self.changes && matches!(post.kind, PostKind::System { change: true, .. }))
    }
}

/// Whose avatar and card a post shows. A webhook posts under its own name;
/// its card names the person who made it.
fn author_profile<'a>(
    channel: &'a ChannelModel,
    index: &HashMap<SharedString, usize>,
    post: &Post,
) -> Option<&'a UserProfile> {
    // A row of the user's own before sync names its author.
    if post.author_id.is_empty() {
        let named = |profile: &&UserProfile| profile.display_name == post.author;
        return channel.profiles.iter().find(named);
    }
    channel.profiles.get(*index.get(&post.author_id)?)
}

/// Adds channel `id` to `list`, or takes it out.
fn toggle_listed(list: &mut Vec<String>, id: &str) {
    if listed(list, id) {
        list.retain(|listed| listed != id);
    } else {
        list.push(id.to_owned());
    }
}

/// Takes what `hidden` names out of `rows`, then, when `fold` is on, folds
/// runs of bot and integration posts unless those are hidden altogether.
fn shape(
    rows: &mut Vec<Row>,
    posts: &[Post],
    hidden: Hidden,
    fold: bool,
    unfolded: &HashSet<SharedString>,
) {
    if hidden.any() {
        drop_hidden_rows(rows, posts, hidden);
    }
    if fold && !hidden.integrations {
        fold_rows(rows, posts, unfolded);
    }
}

/// Folds each run of at least [`FOLD_RUN`] bot and integration posts in
/// `rows` into a [`Row::Fold`], leaving the run's newest post out of it,
/// unless the run's first post is in `unfolded` (#1724).
fn fold_rows(rows: &mut Vec<Row>, posts: &[Post], unfolded: &HashSet<SharedString>) {
    let folding = |row: &Row| match row {
        Row::Post(index) => posts.get(*index).filter(|post| hides_as_integration(post)),
        _ => None,
    };
    let mut shaped = Vec::with_capacity(rows.len());
    for run in rows.chunk_by(|a, b| folding(a).is_some() && folding(b).is_some()) {
        let open = folding(&run[0]).is_none_or(|post| unfolded.contains(&post.id));
        match run {
            [Row::Post(first), .., Row::Post(last), newest] if run.len() >= FOLD_RUN && !open => {
                let (first, last) = (*first, *last);
                shaped.extend([Row::Fold { first, last }, newest.clone()]);
            }
            _ => shaped.extend_from_slice(run),
        }
    }
    *rows = shaped;
}

/// Takes what `hidden` names out of `rows`, and the day dividers left
/// with nothing under them before the next day. The last day's divider
/// stays, so a later post that day still falls under it.
fn drop_hidden_rows(rows: &mut Vec<Row>, posts: &[Post], hidden: Hidden) {
    rows.retain(|row| match row {
        Row::Post(index) | Row::System(index) => {
            posts.get(*index).is_none_or(|post| !hidden.hides(post))
        }
        _ => true,
    });
    // A day, or the New messages line, with nothing left under it before
    // the next day goes too (#1758): going up, until a message is passed.
    let mut under = false;
    let mut kept: Vec<Row> = Vec::with_capacity(rows.len());
    for row in rows.drain(..).rev() {
        let day = matches!(row, Row::Day(_));
        if under || !(day || row == Row::NewMessages) {
            under |= matches!(row, Row::Post(_) | Row::System(_) | Row::Fold { .. });
            kept.push(row);
        }
        under &= !day;
    }
    kept.reverse();
    *rows = kept;
}

impl ChannelModel {
    fn row_keys(&self, rows: &[Row]) -> Vec<RowKey> {
        rows.iter()
            .map(|row| match row {
                Row::Post(index) | Row::System(index) => {
                    RowKey::Post(self.posts[*index].id.clone())
                }
                other => RowKey::Other(other.clone()),
            })
            .collect()
    }

    /// Whether the user may post here: the composer gives way to a note
    /// where not.
    fn writable(&self) -> bool {
        let rights = &self.rights;
        !(self.archived
            || self.deactivated
            || rights.read_only
            || rights.remote_conversation
            || rights.no_shared_team)
    }

    /// The newest post someone wrote, for Shift+Up's reply: system rows
    /// have no thread.
    fn last_message(&self) -> Option<&Post> {
        self.posts.iter().rev().find(|post| !post.is_system())
    }

    fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::with_capacity(self.posts.len() + 4);
        rows.push(Row::History);
        self.push_rows(&mut rows, 0);
        rows.push(Row::Newer);
        rows
    }

    /// Brings `rows`, made for the first `from` posts, up to all of them:
    /// day dividers and the New messages line only look back one post, so
    /// an append needs no pass over the posts already shown (#790).
    fn extend_rows(&self, rows: &mut Vec<Row>, from: usize) {
        if rows.last() != Some(&Row::Newer) {
            *rows = self.rows();
            return;
        }
        rows.pop();
        self.push_rows(rows, from);
        rows.push(Row::Newer);
    }

    /// The rows for the posts from `from` on.
    fn push_rows(&self, rows: &mut Vec<Row>, from: usize) {
        let mut day: Option<&SharedString> = from
            .checked_sub(1)
            .and_then(|last| self.posts.get(last))
            .map(|post| &post.day);
        for (index, post) in self.posts.iter().enumerate().skip(from) {
            if day != Some(&post.day) {
                rows.push(Row::Day(post.day.clone()));
                day = Some(&post.day);
            }
            if self.first_unread == Some(index) {
                rows.push(Row::NewMessages);
            }
            rows.push(match post.kind {
                PostKind::System { .. } => Row::System(index),
                _ => Row::Post(index),
            });
        }
    }

    /// Puts an older page before the loaded posts, skipping ids already
    /// shown, and returns how many were added. The unread marker moves with
    /// the post it sits on.
    fn prepend_posts(&mut self, posts: Vec<Post>) -> usize {
        let older: Vec<Post> = posts
            .into_iter()
            .filter(|post| !self.posts.iter().any(|known| known.id == post.id))
            .collect();
        let added = older.len();
        if added > 0 {
            self.posts.splice(0..0, older);
            if let Some(first_unread) = self.first_unread.as_mut() {
                *first_unread += added;
            }
        }
        added
    }
}

/// The channel bar's line of `header`: its first line with words, with
/// bold, italics, strikethrough, code and links marked as Mattermost
/// shows them; a link opens like one in a message.
fn header_line(
    channel_id: &SharedString,
    header: &str,
    theme: &UiTheme,
    cx: &mut Context<ChannelView>,
) -> gpui_kit::InteractiveText {
    let (line, spans) = matty_markdown::first_line(header);
    let highlights = spans.iter().map(|span| {
        let marks = &span.marks;
        let style = gpui_kit::HighlightStyle {
            color: marks.link.is_some().then(|| theme.colors.link().into()),
            font_weight: marks.strong.then_some(gpui_kit::FontWeight::BOLD),
            font_style: marks.emphasis.then_some(gpui_kit::FontStyle::Italic),
            background_color: marks.code.then(|| theme.colors.muted.into()),
            strikethrough: marks.strike.then(|| gpui_kit::StrikethroughStyle {
                thickness: gpui_kit::px(1.),
                color: None,
            }),
            ..Default::default()
        };
        (span.range.clone(), style)
    });
    let links: Vec<_> = spans
        .iter()
        .filter_map(|span| Some((span.range.clone(), span.marks.link.clone()?)))
        .collect();
    let ranges = links.iter().map(|(range, _)| range.clone()).collect();
    let urls: Vec<SharedString> = links.into_iter().map(|(_, url)| url.into()).collect();
    let view = cx.weak_entity();
    gpui_kit::InteractiveText::new(
        SharedString::from(format!("channel.header.{channel_id}.line")),
        gpui_kit::StyledText::new(line).with_highlights(highlights.collect::<Vec<_>>()),
    )
    .on_click(ranges, move |index, _, cx| {
        if let Some(url) = urls.get(index).cloned() {
            view.update(cx, |this, cx| this.open_post_link(url, cx))
                .ok();
        }
    })
}

/// Finds a shown post by id in one view, for a copy of whole messages:
/// `None` once the view is gone, `Some(None)` for a post it doesn't show.
type CopyLookup =
    Rc<dyn Fn(&str, &App) -> Option<Option<(SharedString, Vec<crate::embeds::QuotedPost>)>>>;

thread_local! {
    /// The views that draw message rows, by entity id
    /// ([`register_copy_host`]). Each holds only a weak handle to its view
    /// and no message text, and goes as its view is released.
    static COPY_HOSTS: std::cell::RefCell<HashMap<u64, CopyLookup>> = std::cell::RefCell::default();
}

/// Lets a copy of whole messages look posts up in the view `cx` belongs to,
/// for its whole life: its entry goes as the view is released (a pane or
/// pop-out closed, a sign-out), so the registry keeps nothing of a view
/// that is gone. Call it once, as the view is made.
pub(crate) fn register_copy_host<V: 'static>(
    find: for<'a> fn(&'a V, &str) -> Option<&'a Post>,
    cx: &mut Context<V>,
) {
    let host = cx.entity_id().as_u64();
    let view = cx.weak_entity();
    COPY_HOSTS.with_borrow_mut(|hosts| {
        hosts.insert(
            host,
            Rc::new(move |id: &str, cx: &App| {
                let view = view.upgrade()?;
                Some(find(view.read(cx), id).map(|post| {
                    let quoted = post
                        .embeds
                        .iter()
                        .filter_map(|embed| match embed {
                            crate::embeds::Embed::Permalink(quoted) => Some(quoted.clone()),
                            _ => None,
                        })
                        .collect();
                    (post.body.clone(), quoted)
                }))
            }),
        );
    });
    cx.on_release(move |_, _| {
        COPY_HOSTS.with_borrow_mut(|hosts| hosts.remove(&host));
    })
    .detach();
}

/// The [`crate::ui::message::Message::copy_source`] key of `post_id` drawn
/// by `view`, registered with [`register_copy_host`]: the post is looked up
/// in that view when a copy takes it whole, so a copy reads what the row
/// shows now, and only while the view is there.
pub(crate) fn copy_source_key<H: 'static>(
    view: &gpui_kit::WeakEntity<H>,
    post_id: &str,
) -> SharedString {
    format!("{}:{post_id}", view.entity_id().as_u64()).into()
}

/// What a copy of the whole message under `key` takes, from the view that
/// drew it; `None` when that view or post is gone.
fn resolve_copy_source(key: &str, cx: &App) -> Option<crate::ui::message::CopySource> {
    let (host, id) = key.split_once(':')?;
    let host: u64 = host.parse().ok()?;
    let lookup = COPY_HOSTS.with_borrow(|hosts| hosts.get(&host).cloned())?;
    let (body, quoted) = lookup(id, cx)??;
    // The text as it reads, to tell a selection that reaches the last word:
    // the body, then the quoted posts drawn under it.
    let text = std::iter::once(plain_text(&body))
        .chain(quoted.iter().map(|quoted| plain_text(&quoted.message)))
        .collect::<Vec<_>>()
        .join("\n");
    Some(crate::ui::message::CopySource {
        source: copy_source(&body, &quoted, cx),
        text,
    })
}

/// Makes a copy that takes in whole messages copy each one's Markdown as
/// written, as Copy Text does, with the posts it quotes as Markdown quotes.
/// Dragging a selection carries what a copy of it would.
pub(crate) fn install_copy_sources(cx: &mut App) {
    crate::ui::message::set_copy_sources(cx, resolve_copy_source);
    gpui_kit::base::TextSelection::set_drag_text(crate::ui::message::selection_copy_text, cx);
}

/// `body` followed by each quoted post as a Markdown quote under its author
/// and time, as its card shows them.
fn copy_source(body: &str, quoted: &[crate::embeds::QuotedPost], cx: &App) -> String {
    let mut text = body.trim_end().to_string();
    for quoted in quoted {
        // A display name is plain text: `*`, `_` and the like in it are
        // part of the name, not Markdown that would break the bold.
        let author = matty_markdown::escape_inline(&quoted.author);
        let header = match crate::embeds::quoted_time(quoted, cx) {
            Some(time) => format!("> **{author}** [{time}]:"),
            None => format!("> **{author}**:"),
        };
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        text.push_str(&header);
        for line in quoted.message.lines() {
            text.push('\n');
            text.push_str(format!("> {line}").trim_end());
        }
    }
    text
}

/// What Quote quotes from a post whose Markdown is `body`: the text
/// selected in the window when it lies inside the post, as the web app's
/// "Quote selection" does, else the whole post.
pub(crate) fn quote_source(body: &str, selected: &str) -> String {
    let selected = selected.trim();
    let squash = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    if !selected.is_empty() && squash(&plain_text(body)).contains(&squash(selected)) {
        selected.to_string()
    } else {
        body.to_string()
    }
}

/// A permalink as a Markdown link named by the post's first line, for
/// pasting into a ticket or a doc; the bare link when the post has no
/// words (an attachment alone).
pub fn titled_link(text: &str, link: &str) -> String {
    const MAX: usize = 80;
    let line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        // "Release checklist:" introduces what follows; as a title it
        // stands alone.
        .trim_end_matches([':', ' ']);
    if line.is_empty() {
        return link.to_string();
    }
    // A web address in the label would make a link inside the link.
    let address = ["http://", "https://"]
        .iter()
        .flat_map(|scheme| line.match_indices(scheme))
        .map(|(at, _)| at)
        .filter(|at| !line[..*at].ends_with(char::is_alphanumeric))
        .min();
    let line = match address {
        Some(0) | None => line,
        Some(at) => line[..at].trim_end(),
    };
    let mut label: String = line.chars().take(MAX).collect();
    if line.chars().count() > MAX {
        label = format!("{}…", label.trim_end()); // i18n-ignore
    }
    let label = label
        .replace('\\', "\\\\")
        .replace('[', "\\[")
        .replace(']', "\\]")
        .replace('*', "\\*")
        .replace('_', "\\_")
        .replace('`', "\\`")
        .replace('<', "\\<");
    format!("[{label}]({link})") // i18n-ignore
}

/// One saved message on a copied checklist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChecklistItem {
    pub post: SharedString,
    pub text: String,
    pub done: bool,
    pub note: Option<String>,
}

/// Saved messages as a Markdown task list: a titled link per message,
/// ticked when done, its note on the line below. `None` when a link can't
/// be made (no server address yet).
pub fn checklist(
    items: &[ChecklistItem],
    mut permalink: impl FnMut(&str) -> Option<String>,
) -> Option<String> {
    let mut lines = Vec::new();
    for item in items {
        let link = titled_link(&item.text, &permalink(&item.post)?);
        let mark = if item.done { "x" } else { " " };
        lines.push(format!("- [{mark}] {link}")); // i18n-ignore
        if let Some(note) = item
            .note
            .as_deref()
            .map(str::trim)
            .filter(|note| !note.is_empty())
        {
            lines.push(format!("  {note}")); // i18n-ignore
        }
    }
    Some(lines.join("\n"))
}

/// A post's words without the Markdown, for "Copy as plain text" and
/// wherever a line of a post stands alone.
pub fn plain_text(body: &str) -> String {
    matty_markdown::to_plain(&matty_markdown::parse(&matty_markdown::mattermost_strong(
        body,
    )))
}

/// A person's own color for their name in compact messages, as the web
/// app's "Colorize usernames": a hue from their id, light enough on a dark
/// theme and dark enough on a light one.
fn name_color(user_id: &str, dark: bool) -> gpui_kit::Hsla {
    // FNV-1a, so a person keeps their color across runs.
    let hash = user_id.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    let hue = (hash % 360) as f32 / 360.;
    gpui_kit::hsla(hue, 0.6, if dark { 0.7 } else { 0.38 }, 1.)
}

/// The day a post was made, as search's `on:` reads it, in this
/// computer's zone (the zone search is sent with).
pub fn local_day(created_ms: i64) -> Option<SharedString> {
    local_day_in(created_ms, &crate::clock::zone())
}

fn local_day_in(created_ms: i64, zone: &jiff::tz::TimeZone) -> Option<SharedString> {
    if created_ms <= 0 {
        return None;
    }
    let at = jiff::Timestamp::from_millisecond(created_ms).ok()?;
    Some(at.to_zoned(zone.clone()).date().to_string().into())
}

/// A file name for a code block in `language` (#1755): the usual
/// extension for common languages, else `.txt`.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn code_file_name(language: Option<&str>) -> String {
    let extension = match language.unwrap_or("") {
        "rust" | "rs" => "rs",
        "python" | "py" => "py",
        "javascript" | "js" => "js",
        "typescript" | "ts" => "ts",
        "yaml" | "yml" => "yaml",
        "sh" | "bash" | "shell" | "zsh" => "sh",
        "cpp" | "c++" => "cpp",
        same @ ("json" | "toml" | "go" | "java" | "c" | "html" | "css" | "sql" | "xml") => same,
        "diff" | "patch" => "diff",
        "markdown" | "md" => "md",
        _ => "txt",
    };
    format!("snippet.{extension}") // i18n-ignore
}

/// Asks where to save `contents`, offering `name` in the download folder, and
/// writes it there. Resolves to `None` when cancelled, else the saved
/// file's name, or `Err` when it could not be asked or written.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn save_as<T: AsRef<[u8]> + 'static>(
    name: &str,
    contents: T,
    cx: &mut gpui_kit::App,
) -> impl std::future::Future<Output = Option<Result<String, ()>>> + use<T> {
    let folder = crate::settings::get(cx)
        .download_folder
        .clone()
        .or_else(dirs::home_dir)
        .unwrap_or_default();
    let answer = cx.prompt_for_new_path(&folder, Some(name));
    async move {
        let path = match answer.await {
            Ok(Ok(Some(path))) => path,
            Ok(Ok(None)) | Err(_) => return None,
            Ok(Err(error)) => {
                tracing::warn!(%error, "could not ask where to save");
                return Some(Err(()));
            }
        };
        if let Err(error) = std::fs::write(&path, contents) {
            tracing::warn!(%error, "could not save the file");
            return Some(Err(()));
        }
        Some(Ok(path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()))
    }
}

/// Asks where to save the picked `posts` as Markdown, written as Save
/// thread writes a thread (#1831), and resolves to what to tell the user;
/// `None` when cancelled.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn save_picked_file(
    posts: &[Post],
    cx: &mut gpui_kit::App,
) -> impl std::future::Future<Output = Option<SharedString>> + 'static {
    let saved = posts.split_first().map(|(first, rest)| {
        save_as(
            "messages.md", // i18n-ignore
            thread_text(first, rest, 0, true, cx),
            cx,
        )
    });
    let count = posts.len();
    async move {
        Some(match saved?.await? {
            Ok(file) => t!("chan-save-picked-done", file = file, count = count),
            Err(()) => t!("chan-save-picked-failed"),
        })
    }
}

/// The code of a message's code blocks without their fences or
/// language tags (#1856), blocks apart by a blank line, and how many.
pub(crate) fn code_text(body: &str) -> Option<(String, usize)> {
    let blocks = matty_markdown::code_blocks(body);
    if blocks.is_empty() {
        return None;
    }
    let count = blocks.len();
    let code = blocks
        .into_iter()
        .map(|(_, code)| code.trim_end_matches('\n').to_owned())
        .collect::<Vec<_>>()
        .join("\n\n");
    Some((code, count))
}

/// A post's tables as tab-separated rows for a spreadsheet, or `None` when
/// it has none: "Copy table".
pub fn table_text(body: &str) -> Option<String> {
    matty_markdown::tables_tsv(&matty_markdown::parse(&matty_markdown::mattermost_strong(
        body,
    )))
}

/// A post's first table as CSV, and whether it has more (#1818).
pub fn table_csv(body: &str) -> Option<(String, bool)> {
    let document = matty_markdown::parse(&matty_markdown::mattermost_strong(body));
    let tables = matty_markdown::tables(&document);
    let first = tables.first()?;
    let more = tables.len() > 1;
    let cell = |cell: &str| {
        if cell.contains([',', '"', '\n', '\r']) {
            format!("\"{}\"", cell.replace('"', "\"\""))
        } else {
            cell.to_string()
        }
    };
    let mut csv = String::new();
    for line in first.split('\n') {
        let row: Vec<String> = line.split('\t').map(cell).collect();
        csv.push_str(&row.join(","));
        csv.push_str("\r\n");
    }
    Some((csv, more))
}

/// The column width for "Centered" channel display, as the web app's
/// `channel_display_mode`, or `None` for full width.
fn centered_width(cx: &App) -> Option<Pixels> {
    crate::settings::get(cx)
        .centered
        .then(|| scaled(UiTheme::read(cx), metrics::CENTERED_WIDTH))
}

/// A strip that says one thing about the channel, tinted, with what to do
/// about it at its end.
fn notice_bar(
    tint: gpui_kit::Rgba,
    icon: gpui_kit::Svg,
    words: SharedString,
    action: Button,
    theme: &UiTheme,
) -> gpui_kit::Div {
    row(theme, 2.)
        .flex_shrink_0()
        .px(theme.space(4.))
        .py(theme.space(1.))
        .bg(tint)
        .text(style::META, theme.colors.foreground, theme)
        .child(icon)
        .child(div().fill_w().truncate().child(words))
        .child(action)
}

/// Holds `element` to the centered column when there is one.
fn centered_row(width: Option<Pixels>, element: gpui_kit::AnyElement) -> gpui_kit::AnyElement {
    match width {
        Some(width) => div()
            .w_full()
            .flex()
            .justify_center()
            .child(div().w_full().max_w(width).child(element))
            .into_any_element(),
        None => element,
    }
}

/// The row density from Preferences (PLAN §4.2 display).
pub fn message_density(cx: &App) -> MessageDensity {
    density_of(crate::settings::get(cx).display)
}

/// The row density in `channel_id`: its own choice (#1804), else
/// Preferences'.
pub fn density_in(channel_id: &str, cx: &App) -> MessageDensity {
    let settings = crate::settings::get(cx);
    density_of(settings.display_in(channel_id).unwrap_or(settings.display))
}

fn density_of(display: MessageDisplay) -> MessageDensity {
    match display {
        MessageDisplay::Standard => MessageDensity::Standard,
        MessageDisplay::Compact => MessageDensity::Compact,
    }
}

/// The team's public channels the user is not in, for `~` to offer after
/// their own (Browse's list, asked for the first time `~` is typed).
#[derive(Default)]
pub struct OtherChannels(pub std::sync::Arc<[ChannelRow]>);

impl gpui_kit::Global for OtherChannels {}

impl OtherChannels {
    pub fn read(cx: &App) -> std::sync::Arc<[ChannelRow]> {
        cx.try_global::<Self>()
            .map(|others| others.0.clone())
            .unwrap_or_default()
    }
}

pub type CommandRun = Rc<dyn Fn(&mut Window, &mut App)>;

/// One of the channel name menu's commands, which the command palette
/// lists while the channel is open.
#[derive(Clone)]
pub struct ChannelCommand {
    pub id: SharedString,
    pub label: SharedString,
    pub run: CommandRun,
}

/// The unread place the end of a channel offers (#1857, #2168): where
/// Alt+Shift+Down goes next, with its name and mentions.
#[derive(Debug, Clone, PartialEq)]
pub struct NextUnread {
    pub name: SharedString,
    pub mentions: usize,
    pub place: UnreadPlace,
}

/// Whether the next unread step stays in the team on screen or goes to
/// another team or server.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UnreadPlace {
    Channel,
    Team,
    Server,
}

/// What the channel view asks the window to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChannelEvent {
    /// What the channel and the thread pane both ask.
    Post(PostEvent),
    /// The user typed `~` before the team's other public channels came:
    /// the window asks for them, and [`OtherChannels`] keeps them.
    WantChannels,
    /// The user changed the composer's text; sync tells the channel at
    /// most every few seconds. `root` is the thread when replying.
    Typing { root: Option<SharedString> },
    /// The user submitted the composer with this text and these uploads
    /// (ids from `Upload`), all of which the view showed as ready.
    Send {
        text: SharedString,
        files: Vec<SharedString>,
        /// False when the user removed the link's preview while composing,
        /// so the post shows none either (#188).
        unfurl: bool,
        /// The priority the user picked, as the server allows it (#220).
        priority: Option<matty_api::models::PostPriority>,
        /// A burn-on-read message.
        burn: bool,
        /// Remind the user at this time (ms) if no one replies (#1601).
        remind: Option<i64>,
    },
    /// "Send here and to…" (#1737): the message just sent here goes to
    /// `channel` too, as text; `files` says whether it had files, which
    /// stay here.
    AlsoSend {
        channel: SharedString,
        name: SharedString,
        text: SharedString,
        files: bool,
    },
    /// "Send here and to…" was chosen: the window asks where (#1737).
    PickAlsoSend,
    /// The user scheduled the composer's text and these uploads for `at`
    /// (ms since the epoch) (#220); the composer is already clear.
    Schedule {
        text: SharedString,
        files: Vec<SharedString>,
        at: i64,
        priority: Option<matty_api::models::PostPriority>,
        /// Weeks running, a week apart, from `at` (#1784); 1 once.
        weeks: u8,
    },
    /// Save a file to the download folder without opening it, or show it
    /// there when it is saved already: a file bookmark's Download.
    SaveFile(SharedString),
    /// The user asked to reply to this post in a thread.
    OpenThread(SharedString),
    /// The user looks about to open the thread under this root.
    PrepareThread(SharedString),
    /// "Reply with a saved reply" (#1727): the thread under `root`, with
    /// `text` added to its reply box.
    ReplyWith {
        root: SharedString,
        text: SharedString,
    },
    /// "Open thread in new window" on a post: the thread under this root
    /// gets a window of its own (#222).
    OpenThreadWindow(SharedString),
    /// Hold this message until the direct message's other person comes
    /// online (#1641).
    HoldForOnline {
        text: SharedString,
        priority: Option<matty_api::models::PostPriority>,
    },
    /// Hold the message on this computer until `at` (ms), for a server
    /// that can't schedule (#1890), and one more each of the next weeks,
    /// `weeks` in all (#1784).
    HoldUntil {
        text: SharedString,
        at: i64,
        priority: Option<matty_api::models::PostPriority>,
        weeks: u8,
    },
    /// Keep the composer's text as a draft of its own and clear the
    /// composer for something else (#1886).
    SetDraftAside(SharedString),
    /// Send the messages held here now (#1641).
    SendHeldNow,
    /// Drop the newest message held here (#1641), which the composer
    /// took back.
    CancelHeld,
    /// "Mark as read up to here" on the newest message: the whole channel.
    MarkRead,
    /// The user scrolled down to the newest message of a channel that
    /// waits for that before it is read (#1897).
    ReachedNewest,
    /// The reader is near the top and needs an older page. Sync
    /// answers with `prepend_posts` and `set_history`. Fired once per page:
    /// the view marks itself loading until one of those arrives.
    NearTop,
    /// The transcript showed its bottom row while it stops short of the
    /// newest post (after a jump into the past) and wants a newer page;
    /// sync answers with `append_posts` and `set_history`. Fired once per
    /// page.
    NearBottom,
    /// The channel's posts couldn't load and the user asks for them again.
    LoadAgain,
    /// A jump named a post the loaded channel does not hold; sync loads the
    /// posts around it and the jump lands when the new snapshot arrives.
    JumpMissing(SharedString),
    /// The jump pill was pressed while the transcript stops short of the
    /// newest post; sync drops the history window and sends the latest
    /// snapshot, which `set_model` opens at the end.
    JumpLatest,
    /// The user asked for the channel's pinned messages.
    OpenPinned,
    /// The user asked for the channel's files.
    OpenFiles,
    /// The user changed the channel's bookmarks (#226).
    Bookmark(crate::bookmarks::BookmarkAsk),
    /// The user asked for the channel info pane (header info button or the
    /// members count).
    OpenInfo,
    /// "Search in this channel": the search field, ready with `in:` and
    /// this channel's name.
    SearchHere,
    /// "My messages here": what the user wrote in this channel, newest
    /// first.
    SearchMineHere,
    /// "Mentions of me here" (#1725): messages in this channel that
    /// @-mention the user, newest first.
    SearchMentionsHere,
    /// "Threads here" (#1696): the Threads view with only this
    /// channel's threads.
    ThreadsHere,
    /// "Saved here" (#1730): Saved messages with only this channel's.
    SavedHere,
    /// "New channel like this" (#1688): the Create channel dialog with
    /// this channel's purpose, header, visibility and category.
    CreateLike,
    /// "Search this day" on a message: everything said in this channel on
    /// the message's day (`yyyy-mm-dd`, the user's own zone).
    SearchDay(SharedString),
    /// The user picked "Manage members": the info pane opens with its
    /// members list in manage mode, as Mattermost's does.
    ManageMembers,
    /// The user starred or unstarred the channel; the header shows it.
    ToggleFavorite(bool),
    /// Mute or unmute the channel from its name's menu (#1020).
    SetMuted(bool),
    /// "Mute channel" for a while, or until unmuted, from its name's menu.
    MuteFor(crate::timed_mute::MuteFor),
    /// Copy the channel's link from its name's menu (#1020).
    CopyChannelLink,
    /// Move the channel to another sidebar category from its name's menu.
    MoveToCategory(SharedString),
    /// Move the channel to a new sidebar category, named in a dialog.
    NewCategory,
    /// Saved or unsaved a post; the view already shows it.
    ToggleSave(SharedString),
    /// Pinned or unpinned a post to the channel; the view already shows it.
    TogglePin(SharedString),
    /// The user toggled following the thread under `post`.
    ToggleFollow { post: SharedString, following: bool },
    /// The user opened a quoted post: show it in its channel.
    OpenPermalink {
        channel: SharedString,
        post: SharedString,
    },
    /// The user wants to forward the messages picked in Select messages,
    /// oldest first, to one place (#1783).
    ForwardMany(Vec<SharedString>),
    /// The user wants their own message `post` to become a reply in the
    /// thread just above it, `root` (#1895): posted there, then deleted.
    MoveIntoThread {
        post: SharedString,
        root: SharedString,
    },
    /// "Only notify me from here for an hour" (#1898), or stop it: the
    /// channel's id and name.
    NotifyOnly(SharedString, SharedString),
    /// "Remind me about this channel" (#1835): the channel's id and name.
    RemindAbout(SharedString, SharedString),
    /// "Next unread" at the end of the channel (#1857): go where
    /// Alt+Shift+Down goes (#2168).
    OpenNextUnread,
    /// The user renamed the channel from its header menu; the view already
    /// shows the new name. `url` is a new handle for its address.
    Rename {
        name: SharedString,
        url: Option<SharedString>,
    },
    /// The user changed the header text; the view already shows it.
    SetHeader(SharedString),
    /// The user changed the purpose; the view already shows it.
    SetPurpose(SharedString),
    /// The user saved the channel's banner; the view already shows it.
    SetBanner(matty_api::models::ChannelBanner),
    /// The user confirmed leaving the channel from its header menu.
    Leave,
    /// "Archive channel" was confirmed (#208).
    Archive,
    /// "Unarchive" on an archived channel's note (#965).
    Unarchive,
    /// "Convert to private channel" was confirmed (#208).
    ConvertToPrivate,
    /// "Convert to public channel" was confirmed.
    ConvertToPublic,
    /// The user named the private channel this group message becomes,
    /// in `team_id`.
    ConvertGroup {
        name: SharedString,
        team_id: SharedString,
    },
    /// Convert to private channel opened; it wants the teams everyone in
    /// the group message is in.
    FindCommonTeams,
    /// Find the first post on the first of `days` (`YYYY-MM-DD` and its
    /// start in ms) that has any, for Jump to date.
    JumpToDate {
        days: Vec<(String, i64)>,
        time_zone_offset: i32,
    },
    /// "Close direct/group message" from the header menu; the sidebar
    /// row's Close conversation does the same.
    Close,
    /// The user saved the channel's notification preferences; `muted`
    /// is the mute switch from the same dialog.
    SetNotifications {
        muted: bool,
        notifications: ChannelNotifications,
    },
    /// The user added these people from the Add members dialog; the view
    /// already counts them.
    AddMembers(Vec<UserProfile>),
    /// Add members wants a user group's people (#1069).
    GroupMembers(String),
    /// Add members found nobody: open Invite people for the team.
    InvitePeople,
    /// "Add members" on a group message, whose members are fixed: the
    /// window opens New message with these, the other members, ticked, so
    /// the user starts a bigger group, as the web app does.
    ExtendGroup(Vec<UserProfile>),
    /// Add members opened: the window asks the server who is not in the
    /// channel yet, and answers with [`ChannelView::set_addable`] (#208).
    FindNonMembers,
    /// "Swap panes" in a split view header (#222).
    SwapPanes,
    /// "Close pane" in a split view header (#222).
    ClosePane,
}

impl From<PostEvent> for ChannelEvent {
    fn from(event: PostEvent) -> Self {
        Self::Post(event)
    }
}

/// The emoji a hover bar offers before anyone has reacted, as
/// Mattermost's defaults.
const DEFAULT_REACTIONS: [&str; 3] = ["👍", "😀", "👋"];

/// How many recent emoji a hover bar offers, as Mattermost's.
const QUICK_REACTION_COUNT: usize = 3;

/// The reactions one click away in a post's hover bar (#679): the emoji
/// the user picked most, then Mattermost's defaults, as reaction values (a
/// glyph, or `:name:` for a custom emoji).
pub(crate) fn quick_reactions(cx: &App) -> Vec<SharedString> {
    if !crate::settings::get(cx).quick_reactions {
        return Vec::new();
    }
    let mut quick: Vec<SharedString> = Vec::new();
    let picked = crate::emoji::frequent(cx)
        .into_iter()
        .map(|name| crate::emoji::glyph_or_code(&name));
    for emoji in picked.chain(DEFAULT_REACTIONS.map(SharedString::from)) {
        if quick.len() == QUICK_REACTION_COUNT {
            break;
        }
        if !quick.contains(&emoji) {
            quick.push(emoji);
        }
    }
    quick
}

/// A hover bar's one-click reaction buttons for `post`, each toggling its
/// emoji through `toggle` (#679).
pub(crate) fn quick_reaction_buttons(
    post: &SharedString,
    toggle: impl Fn(SharedString, &mut App) + Clone + 'static,
    cx: &App,
) -> Vec<gpui_kit::AnyElement> {
    use crate::ui::tooltip::AnchoredTooltip as _;
    quick_reactions(cx)
        .into_iter()
        .enumerate()
        .map(|(at, emoji)| {
            let name = crate::emoji::shortcode(&emoji);
            let label = t!("chan-react-with", emoji = name.clone());
            let image = crate::emoji::reaction(&emoji, 0, false, cx).image;
            let toggle = toggle.clone();
            // The emoji large over its name, as a reaction chip's tooltip.
            let (tip_emoji, tip_image, tip) = (emoji.clone(), image.clone(), label.clone());
            div()
                .id(id!("post.{post}.quick.{at}.tip"))
                .flex()
                .flex_shrink_0()
                .anchored_tooltip(move |_, cx| {
                    gpuicn::message::emoji_tooltip(
                        tip_emoji.clone(),
                        tip_image.clone(),
                        tip.clone(),
                        None,
                        cx,
                    )
                })
                .child(
                    message_emoji_action(
                        id!("post.{post}.quick.{at}"),
                        emoji.clone(),
                        image,
                        label,
                        cx,
                    )
                    .on_click(move |_, _, cx| toggle(emoji.clone(), cx)),
                )
                .into_any_element()
        })
        .collect()
}

pub struct ChannelView {
    surface: Surface,
    /// A split view pane without focus: its header and composer recede so
    /// the focused one stands out (#2160).
    dimmed: bool,
    /// Redraws now and then while times show as "5 min" (#1805).
    relative_tick: Option<gpui_kit::Task<()>>,
    /// The "Check where others can read" setting the menu was built
    /// with (#1812).
    guard_outside: bool,
    /// The "Group runs of bot posts" setting the rows were shaped with
    /// (#1724).
    fold_bots: bool,
    /// The post whose right-click menu was opened last; its hover bar
    /// hides while that menu is open, as the menu holds the same actions.
    context_post: Option<SharedString>,
    /// Shared with each frame's transcript rows, which read posts from it
    /// instead of copying the whole channel every frame; changes go through
    /// [`Rc::make_mut`].
    model: Option<Rc<ChannelModel>>,
    rows: Rc<Vec<Row>>,
    /// Where the reader left each channel scrolled up: the post at the top
    /// of the view and how far into it, as Telegram and Discord keep it.
    /// A channel left at its newest message has no entry and opens there.
    read_positions: HashMap<SharedString, (SharedString, Pixels)>,
    /// The open channel's place to go back to, once its post is loaded.
    restore_position: Option<(SharedString, Pixels)>,
    /// Where the reader was before following a link or a quoted reply to
    /// another place in the channel (#1506): "Back" returns there.
    jumped_from: Option<JumpedFrom>,
    /// The transcript's top row and offset when last drawn, to tell a
    /// scroll from a redraw for the floating date (#1546).
    day_scroll_top: Option<(usize, Pixels)>,
    /// The floating date shows: the transcript scrolled a moment ago.
    day_shown: bool,
    /// The pointer is on the floating date, which keeps it.
    day_hovered: bool,
    /// The thread footer the middle button went down on (#1551).
    middle_down: Option<SharedString>,
    _day_hide: Option<gpui_kit::Task<()>>,
    /// The thread [`Self::prepare_newest_thread`] had last.
    newest_thread: Option<SharedString>,
    /// See [`Self::prepare_thread`].
    _prepare_thread: Option<gpui_kit::Task<()>>,
    /// Unread messages that mention the user, oldest first, not yet on
    /// screen: the mentions pill steps through them (#1513).
    mention_hops: Vec<SharedString>,
    /// The channel `mention_hops` was gathered for, once its messages
    /// loaded.
    mention_hops_for: Option<SharedString>,
    /// Hops whose message came on screen during the last frame.
    seen_hops: Rc<std::cell::RefCell<Vec<SharedString>>>,
    /// [`Self::mentions_beside_next_unread`] as of this frame, for the row
    /// the list draws.
    mentions_beside: bool,
    /// Where the transcript was drawn, to tell when a hop shows.
    transcript_bounds: Rc<std::cell::Cell<gpui_kit::Bounds<Pixels>>>,
    /// The open channel's messages have been on screen: a jump before
    /// that opens the channel at a post, with nothing to go back to.
    shown_posts: bool,
    /// The person whose messages are highlighted in this channel, for
    /// this visit only (#1871): their id and name.
    spotlight: Option<(SharedString, SharedString)>,
    dialogs: Option<Entity<crate::dialog_layer::DialogLayer<Self>>>,
    /// The messages, drawn as a view of their own so that typing, which
    /// redraws the composer and this view, does not lay them out again.
    /// Made at the first render, when this view's entity exists.
    transcript: Option<Entity<Transcript>>,
    /// What is over and under the messages, kept while they scroll.
    above: Option<Entity<PanePart<Self>>>,
    below: Option<Entity<PanePart<Self>>>,
    /// The channel name's menu: rename, header, purpose, leave.
    header_menu: Entity<MenuState>,
    /// The sidebar's categories, for the name menu's Move to: each one's
    /// id, name, kind and channels.
    categories: Vec<MoveTarget>,
    edit: Entity<ChannelEditView>,
    banner_edit: Entity<crate::channel_settings::BannerView>,
    notifications: Entity<NotificationsView>,
    add_members: Entity<AddMembersView>,
    /// A channel whose Add members dialog opens once it has loaded, for
    /// the sidebar's row menu.
    add_members_for: Option<SharedString>,
    leave: DialogHandle,
    /// Asks before @all, @channel or @here notifies a big channel (#960),
    /// holding the message until the answer.
    channel_wide: DialogHandle,
    /// The unread place offered at the end of this one (#1857).
    next_unread: Option<NextUnread>,
    /// The first posts of the folded runs the user opened (#1724).
    unfolded: HashSet<SharedString>,
    /// "Send here and to…" (#1737): the other channel, by id and name,
    /// for the next send, taken and kept through its checks as with
    /// `remind_next`.
    also_next: Option<(SharedString, SharedString)>,
    also_send: Option<(SharedString, SharedString)>,
    /// Checks persistent notifications before an urgent post goes, as the
    /// web app does; `held_send` holds the message meanwhile.
    persistent: DialogHandle,
    persistent_ask: Option<matty_model::mentions::PersistentAsk>,
    /// Confirmations for archiving the channel and making it private.
    archive: DialogHandle,
    convert: DialogHandle,
    /// The name menu's commands, for the command palette to list.
    commands: Vec<ChannelCommand>,
    /// Posts that arrived while the reader was scrolled up; the jump pill
    /// counts them until the list is back at the end.
    unseen: usize,
    /// The message list's width at the last paint, for sizing inline
    /// images to the column; zero before the first.
    list_width: Rc<std::cell::Cell<f32>>,
    /// A jump whose post is not in the transcript yet; applied when it
    /// arrives with the channel or a later page.
    pending_jump: Option<SharedString>,
    /// The post a jump made with the keyboard goes to: once it is shown,
    /// it is picked and takes the keys.
    pick_jump: Option<SharedString>,
    /// The post sync was asked to load for a jump, so a snapshot that still
    /// lacks it does not ask again.
    jump_asked: Option<SharedString>,
    /// The top and bottom rows' state: loading, at an edge, or failed.
    history: History,
    first_load: FirstLoad,
    /// The picked messages "Delete" asks about (#1889).
    deleting_picked: Vec<SharedString>,
    /// The channel the user is writing in, and the server time of the
    /// newest post there they have had in view since they began: others'
    /// posts after it are "new since you started writing" (#1894).
    writing_seen: Option<outgoing::WritingSeen>,
    /// Whether the window is the active one: a post that lands while it is
    /// and the newest messages show has been seen.
    window_active: bool,
    /// Whether the window shows the channel: not Threads, Drafts or a drawer
    /// over it, and in split view the pane with the focus (#2006).
    in_view: bool,
    /// Words in the composer, counted once the draft is long (#1781).
    draft_words: usize,
    bookmarks_open: bool,
    /// Set by the jump pill so the latest snapshot opens at the end.
    open_at_end: bool,
    /// Tell the window when the newest message comes on screen (#1897):
    /// whether it was there at the last check, and whether a frame after
    /// layout already checked again.
    wait_for_newest: Option<(bool, bool)>,
    /// A server's sidebar is up, so with no channel open the view says
    /// none is picked rather than that Matty is not connected.
    connected: bool,
    /// Dedicated counter view so typing updates never redraw `ChannelView`.
    draft_counter: Entity<DraftCounter>,
    /// Generation bumped only when transcript-visible state changes.
    transcript_gen: u64,
    /// Where each person's profile sits, by user id, in the model's `profiles`,
    /// for the rows' avatars and cards: a lookup, not a scan of what can be
    /// the channel's whole member list (#790).
    profile_index: Rc<HashMap<SharedString, usize>>,
    /// The channel is one of split view's two panes: the header offers
    /// Swap panes and Close pane (#222).
    split_controls: bool,
    /// Interactive messages' menus (#211).
    action_menus: crate::interactive::Menus,
    menus_for: std::rc::Weak<ChannelModel>,
    /// The bookmarks bar under the header, and what Apps add here (#226).
    bookmarks: Entity<crate::bookmarks::BookmarksBar>,
    apps: crate::apps::ChannelApps,
    /// The priority the next post goes with (#220).
    priority: crate::priority::Choice,
    /// The next post is a burn-on-read message.
    burn: bool,
    /// Jump to date's calendar.
    jump_date: Entity<jump_date::JumpDateDialog>,
}

impl EventEmitter<ChannelEvent> for ChannelView {}

/// Points Enter in `composer` at sending or at a new line, for the send
/// key the user chose and the text typed so far (#157).
pub(crate) fn follow_send_key(
    composer: &Entity<ComposerState>,
    send_on: SendKey,
    cx: &mut gpui_kit::App,
) {
    composer.update(cx, |composer, cx| {
        let submit = send_on.submits_on_enter(&composer.value(cx));
        composer.set_submit_on_enter(submit);
    });
}

impl Deref for ChannelView {
    type Target = Surface;

    fn deref(&self) -> &Surface {
        &self.surface
    }
}

impl DerefMut for ChannelView {
    fn deref_mut(&mut self) -> &mut Surface {
        &mut self.surface
    }
}

impl PostHost for ChannelView {
    type Event = ChannelEvent;
    const PREFIX: &'static str = "post";
    const VIEW: &'static str = "channel";
    const COMPOSER: &'static str = "composer";
    const UPLOADS: &'static str = "upload";
    const EDIT_UPLOADS: &'static str = EDIT_UPLOAD_PREFIX;
    const COMMANDS: crate::slash::Place = crate::slash::Place::Channel;
    const REPLIES: bool = true;

    fn posts(&self) -> impl DoubleEndedIterator<Item = &Post> {
        self.model.iter().flat_map(|model| model.posts.iter())
    }

    /// Rows index posts, so nothing else moves when one changes.
    fn post_mut(&mut self, id: &str) -> Option<&mut Post> {
        Rc::make_mut(self.model.as_mut()?)
            .posts
            .iter_mut()
            .find(|post| post.id == id)
    }

    /// Bumps `transcript_gen` so [`Transcript`] draws again.
    fn notify_posts(&mut self, cx: &mut Context<Self>) {
        self.transcript_gen = self.transcript_gen.wrapping_add(1);
        cx.notify();
    }

    fn select_post(&mut self, id: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.select_shown(self.row_of(id), window, cx);
    }

    fn select_newest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let newest = self
            .rows
            .iter()
            .rposition(|row| matches!(row, Row::Post(_)));
        self.select_shown(newest, window, cx);
        // The view may be on older messages, or on the first unread ones.
        if let Some(row) = newest {
            self.scroll_to_row(row, cx);
        }
    }

    fn jump_to_shown(&mut self, id: SharedString, cx: &mut Context<Self>) {
        self.jump_to(id, cx);
    }

    fn place_ids(&self) -> Option<(SharedString, SharedString)> {
        let model = self.model.as_ref()?;
        Some((model.id.clone(), SharedString::default()))
    }

    fn shared_in(&self) -> Option<SharedString> {
        self.model
            .as_ref()
            .filter(|model| !model.kind.is_direct())
            .map(|model| model.name.clone())
    }

    fn known_people(&self) -> impl Iterator<Item = &UserProfile> {
        self.model
            .iter()
            .flat_map(|model| model.profiles.iter())
            .chain(self.people.found())
    }

    /// Suggestions for a composer trigger (PLAN §4.3): `@` people from the
    /// channel's profiles, `~` channels from the sidebar, `:` emoji from the
    /// catalog and the server's custom emoji once two characters narrow it.
    fn suggestions(&self, trigger: char, query: &str, cx: &App) -> Vec<ComposerSuggestion> {
        let user_groups = crate::user_groups::UserGroups::read(cx);
        let in_channel = self
            .model
            .as_ref()
            .is_some_and(|model| !model.kind.is_direct());
        // Never the user themselves, from the channel's members or the
        // server's people search (#2144), as the reply box already does.
        let me = self
            .model
            .iter()
            .flat_map(|model| model.profiles.iter())
            .find(|profile| profile.own)
            .map(|profile| format!("@{}", profile.username));
        let mut found = composer_suggestions(
            trigger,
            query,
            self.model
                .iter()
                .flat_map(|model| model.profiles.iter())
                .filter(|profile| !profile.own),
            &self.people,
            &self.directory,
            &OtherChannels::read(cx),
            in_channel,
            user_groups,
            &crate::emoji::frequent(cx),
            &crate::emoji::custom_names(cx),
            Some(&SuggestClock::now(cx)),
        );
        if let Some(me) = me {
            found.retain(|suggestion| suggestion.value.as_ref() != me);
        }
        if trigger != '@' {
            return found;
        }
        with_mention_lists(
            found,
            query,
            &crate::settings::get(cx).mention_lists,
            user_groups,
        )
    }

    fn composer_changed(&mut self, text: &str, cx: &mut Context<Self>) {
        crate::perf::composer_changed();
        // The box may take another line.
        if let Some(below) = &self.below {
            below.update(cx, PanePart::changed);
        }
        let chrome = self.composer_chrome();
        self.count_draft(text, cx);
        self.sent.edited(text);
        self.draft_changed(text, cx);
        let slash_changed = self.slash.edited(text);
        if self.draft_len == 0 && self.writing_seen.take().is_some() {
            cx.notify();
        }
        // A restored draft is not the user typing.
        if !self.draft.is_saved(text) {
            if self.draft_len > 0 {
                let began = self.writing_seen.as_ref().is_none_or(|seen| {
                    self.model
                        .as_ref()
                        .is_none_or(|model| model.id != seen.channel)
                });
                // Typing with the newest messages in view is reading what
                // arrived unseen.
                let caught_up = self
                    .writing_seen
                    .as_ref()
                    .is_some_and(outgoing::WritingSeen::missed)
                    && self.reading_here(cx);
                if began || caught_up {
                    self.seen_while_writing(cx);
                }
            }
            self.schedule_draft_save(cx);
            if self.draft_len > 0 {
                cx.emit(ChannelEvent::Typing { root: None });
            }
        }
        // The composer draws its own text. This view only draws again when
        // what it shows around the composer changed: a notify here would
        // lay the whole transcript out again on every keystroke.
        if slash_changed || self.composer_chrome() != chrome {
            cx.notify();
        }
    }

    fn last_own_post(&self) -> Option<SharedString> {
        self.posts()
            .rev()
            .find(|post| {
                post.mine
                    && post.kind == PostKind::Regular
                    && (post.status == PostStatus::Sent || waiting_to_send(post, self.away))
            })
            .map(|post| post.id.clone())
    }

    fn take_send_options(&mut self, text: &str, cx: &mut Context<Self>) {
        self.remind_send = self.remind_next.take().or_else(|| {
            // A question asks for an answer (#2039).
            let on = crate::settings::get(cx).remind_questions;
            (on && outgoing::asks_question(text)).then(|| {
                let now = crate::clock::now();
                crate::nudges::default_after(&now, cx).due_ms(&now)
            })
        });
        self.also_send = self.also_next.take();
    }

    fn guard_question(&self, cx: &App) -> Option<(SharedString, SharedString)> {
        let model = self.model.as_ref()?;
        crate::surface::guard_question(&model.id, &model.name, model.guests, model.shared, cx)
    }

    fn send_past_mistyped(
        &mut self,
        text: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(ask) = self.asks_persistent(&text, cx) {
            self.held_send = Some(text);
            self.persistent_ask = Some(ask);
            self.persistent.open(window, cx);
            return;
        }
        if self.asks_channel_wide(&text, cx) {
            self.held_send = Some(text);
            self.channel_wide.open(window, cx);
            return;
        }
        self.send_uploaded(text, window, cx);
    }

    fn send_uploaded(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let body: SharedString = text.trim().to_string().into();
        if body.chars().count() > self.max_post_size() {
            return;
        }
        // Enter while files upload waits for them (#149).
        let Some(files) = self.take_files(!body.is_empty(), cx) else {
            return;
        };
        let file_ids: Vec<SharedString> = files.iter().map(|file| file.id.clone()).collect();
        let Some(model) = self.model.as_deref() else {
            return;
        };
        let now = now_ms();
        let (time, day, date, continues) = outgoing_stamp(&model.posts, now);
        let author_id = own_id(&model.posts);
        let priority = self.take_priority(cx);
        let burn = std::mem::take(&mut self.burn) && self.may_burn(cx);
        self.pending_seq += 1;
        let post = Post {
            burn: burn.then_some(Burn::Mine),
            created_ms: now,
            id: format!("pending-{}", self.pending_seq).into(),
            author: self.me.clone(),
            author_id,
            kind: PostKind::Regular,
            time,
            day,
            date,
            body: body.clone(),
            continues,
            mine: true,
            status: PostStatus::outgoing(),
            files,
            priority: Self::shown_priority(priority.as_ref()),
            ..Default::default()
        };
        // Only the new row joins the list: rebuilding it would measure every
        // row again in the frame that should only add this one.
        self.append_posts(vec![post], cx);
        // Your own message always shows, as in Mattermost, even when the
        // list was scrolled up (#678).
        self.unseen = 0;
        self.jumped_from = None;
        if self.history.at_end {
            self.list.update(cx, |list, cx| list.scroll_to_end(cx));
        } else {
            self.jump_latest(cx);
        }
        let unfurl = self.clear_sent(&body, window, cx);
        let file_ids_empty = file_ids.is_empty();
        crate::settings::note_mentions(&body, cx);
        if let Some(after) = crate::preview::send_confirms_after() {
            let id: SharedString = format!("pending-{}", self.pending_seq).into();
            cx.after(after, |this, cx| this.confirm_in_preview(id, cx))
                .detach();
        }
        cx.emit(ChannelEvent::Send {
            text: body.clone(),
            files: file_ids,
            unfurl,
            priority,
            burn,
            remind: self.remind_send.take(),
        });
        if let Some((channel, name)) = self.also_send.take()
            && !burn
        {
            cx.emit(ChannelEvent::AlsoSend {
                channel,
                name,
                text: body.clone(),
                files: !file_ids_empty,
            });
        }
    }

    fn schedule_unchecked(&mut self, at: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.schedule_message(at, window, cx);
    }

    /// Removes the post from the transcript and tells sync.
    fn discard_post(&mut self, id: SharedString, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(post) = self.shown_post(&id) else {
            return;
        };
        let (status, mine) = (post.status, post.mine);
        // Held for Undo (#1542): it stays, dimmed, until sync lets it go.
        if status == PostStatus::Sent && crate::held_deletes::waits(mine, cx) {
            cx.emit(PostEvent::Delete(id).into());
            return;
        }
        self.remove_posts(std::slice::from_ref(&id), cx);
        let event = match status {
            PostStatus::Sent => PostEvent::Delete(id),
            PostStatus::Pending | PostStatus::Failed => PostEvent::Discard(id),
            PostStatus::Ephemeral => PostEvent::DismissEphemeral(id),
        };
        cx.emit(event.into());
    }

    fn jump_to_post(&mut self, channel: SharedString, post: SharedString, cx: &mut Context<Self>) {
        cx.emit(ChannelEvent::OpenPermalink { channel, post });
    }

    fn run_post_action(
        &mut self,
        choice: crate::interactive::ActionChoice,
        cx: &mut Context<Self>,
    ) {
        cx.emit(PostEvent::PostAction(choice).into());
    }

    fn collapse_post_previews(
        &mut self,
        id: SharedString,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) {
        // Remembered across restarts, against the account's default (#187).
        let channel = self.model.as_ref().map(|model| model.id.to_string());
        if crate::settings::get(cx).previews_collapsed(&id, channel.as_deref()) == collapsed {
            return;
        }
        crate::settings::change(cx, |settings| {
            settings.choose_previews(&id, channel.as_deref(), collapsed)
        });
        // The row's height changes, so the list measures it again.
        if let Some(row) = self.row_of(&id) {
            self.list
                .update(cx, |list, cx| list.remeasure_items(row..row + 1, cx));
        }
        self.notify_posts(cx);
    }

    fn mention(&mut self, username: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.insert_text(format!("@{username} "), window, cx);
    }

    fn row_post(&self, row: usize) -> Option<&Post> {
        self.rows.get(row)?.post(self.model.as_ref()?)
    }

    fn own_key(
        &mut self,
        post: &Post,
        keystroke: &gpui_kit::Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match keystroke.key.as_str() {
            "+" => {}
            "=" if keystroke.modifiers.shift => {}
            "enter" => return self.open_selected_images(post.id.clone(), window, cx),
            _ => return false,
        }
        self.open_picker(Some(post.id.clone()), cx);
        self.notify_posts(cx);
        true
    }

    fn reply_place(&self) -> crate::saved_replies::Place {
        let Some(model) = self.model.as_ref() else {
            return Default::default();
        };
        let person = model.person.as_ref();
        crate::saved_replies::Place {
            channel: model.id.to_string(),
            channel_name: model.name.to_string(),
            person: person.map(|person| person.display_name.to_string()),
        }
    }

    fn schedule_button(&self, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        // A scheduled post goes as a regular one.
        if self.burn {
            return None;
        }
        // Without the server's scheduling, the message waits here (#1890)
        // and its files can't.
        let held = !crate::priority::Features::read(cx).scheduled && !self.tray.is_empty();
        let teammate = self.model.as_ref().and_then(|model| model.person.clone());
        self.schedule_menu(
            self.can_send() && self.draft_len > 0 && !held,
            true,
            teammate,
            cx,
        )
    }

    fn more_schedules(&self, items: &mut Vec<MenuItem>, cx: &mut Context<Self>) {
        if !crate::priority::Features::read(cx).scheduled {
            items.insert(
                1,
                MenuItem::label("schedule.local", t!("chan-send-later-local")),
            );
        }
        items.extend(self.send_online_item(cx));
        items.extend(self.also_send_item(cx));
        items.extend(self.set_aside_item(cx));
    }

    fn send_menu(&self, cx: &mut Context<Self>) -> Vec<MenuItem> {
        if !self.can_send() || self.draft_len == 0 || self.burn {
            return Vec::new();
        }
        let mut items = self.send_and_remind_items(true, cx);
        items.push(MenuItem::separator());
        items.extend(self.also_send_item(cx));
        items.extend(self.send_online_item(cx));
        items.extend(self.set_aside_item(cx));
        items
    }

    fn menu_place(&self, post: &Post, _: &App) -> Place {
        let mut place = self.place();
        if place.write
            && movable_mine(post)
            && let Some(model) = self.model.as_ref()
        {
            place.thread_above = thread_above(&model.posts, &post.id)
                .map(|above| (above.thread_root(), above.author.clone()));
        }
        place
    }

    fn act_here(&mut self, post: &Post, act: Act, _: &mut Window, cx: &mut Context<Self>) {
        let id = post.id.clone();
        cx.emit(match act {
            Act::Reply => ChannelEvent::OpenThread(post.thread_root()),
            Act::ReplyWith(text) => ChannelEvent::ReplyWith {
                root: post.thread_root(),
                text,
            },
            Act::Save => return self.toggle_save(id, cx),
            Act::Pin => return self.toggle_pin(id, cx),
            Act::Follow => return self.toggle_follow(id, cx),
            Act::ThreadWindow => ChannelEvent::OpenThreadWindow(post.thread_root()),
            Act::SearchDay(day) => ChannelEvent::SearchDay(day),
            Act::Search(query) => PostEvent::Slash(crate::slash::Request::Search(query)).into(),
            Act::ReadToHere => return self.read_up_to(&id, cx),
            Act::MoveIntoThread(root) => ChannelEvent::MoveIntoThread { post: id, root },
            // Picked again for the same person, it stops.
            Act::Spotlight(person, name) => {
                let on = matches!(&self.spotlight, Some((id, _)) if *id == person);
                self.spotlight = (!on).then_some((person, name));
                return self.remeasure(cx);
            }
            // The thread pane's, or done alike in both.
            _ => return,
        })
    }

    fn posts_from(&self, id: &str) -> Vec<SharedString> {
        self.model
            .as_deref()
            .map(|model| posts_from(model, &self.rows, id))
            .unwrap_or_default()
    }

    fn picking_actions(&self, cx: &mut Context<Self>) -> Vec<Button> {
        let mut actions = vec![
            self.picked_action(
                "forward",
                t!("chan-forward-picked"),
                Self::forward_picked,
                cx,
            ),
            self.picked_action("save", t!("chan-save"), Self::save_picked, cx),
        ];
        if cfg!(not(target_family = "wasm")) {
            let label = t!("chan-save-picked-file");
            actions.push(self.picked_action("save-file", label, Self::save_picked_file, cx));
        }
        actions.extend([
            self.picked_action(
                "copy-links",
                t!("chan-copy-links"),
                Self::copy_picked_links,
                cx,
            ),
            self.picked_action("copy", t!("chan-copy-text"), Self::copy_picked_text, cx),
            self.picked_action(
                "copy-markdown",
                t!("chan-copy-markdown"),
                Self::copy_picked_markdown,
                cx,
            ),
        ]);
        // Only when every picked message is the user's own (#1889).
        if !self.away && !self.picked_deletable().is_empty() {
            let label = t!("chan-delete");
            let delete = self.picked_action("delete", label, Self::ask_delete_picked, cx);
            actions.push(delete.text_color(UiTheme::read(cx).colors.destructive));
        }
        actions
    }

    fn show_find_match(&mut self, cx: &mut Context<Self>) {
        let post = self.find.as_ref().and_then(|find| find.shown().cloned());
        match post {
            Some(post) if self.shown_post(&post).is_some() => {
                self.jump_to(post, cx);
                // Tinted for as long as it is the match shown.
                self._permalink_task = None;
            }
            _ => self.permalink = None,
        }
        cx.notify();
    }

    /// Closes the find bar and goes back to the composer.
    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.take().is_some() {
            self.permalink = None;
            self.pending_jump = None;
            self.pick_jump = None;
            self.jump_asked = None;
            self.focus_composer(window, cx);
            cx.notify();
        }
    }

    fn max_post_size(&self) -> usize {
        self.model
            .as_ref()
            .map_or(DEFAULT_MAX_POST_SIZE, |channel| channel.max_post_size)
    }

    fn shows_newest(&self) -> bool {
        self.history.at_end
    }

    fn may_react(&self) -> bool {
        self.model
            .as_ref()
            .is_none_or(|model| !model.rights.no_reactions)
    }

    fn context_menu_on(&self, post: &str, cx: &App) -> bool {
        self.context_post.as_deref() == Some(post) && self.menu.read(cx).is_open()
    }

    fn note_menu(&mut self, post: &Post, from_bar: bool) {
        self.context_post = (!from_bar).then(|| post.id.clone());
    }

    /// "Add to my links here" on a web link's menu (#1685), named for
    /// its preview's title, its label in the message, or itself.
    fn own_link_item(&self, url: &SharedString, post: &Post, cx: &App) -> Option<MenuItem> {
        if !(url.starts_with("https://") || url.starts_with("http://"))
            || !crate::user_notes::editable(cx)
        {
            return None;
        }
        let channel = self.model.as_ref()?.id.to_string();
        if crate::user_notes::my_links(&channel, cx)
            .iter()
            .any(|(_, kept)| kept == url.as_ref())
        {
            return None;
        }
        let label = my_link_label(url, post);
        let url = url.to_string();
        Some(
            MenuItem::new("channel.link.my-links", t!("chan-my-links-add"))
                .on_click(move |_, _, cx| crate::user_notes::add_link(&channel, &label, &url, cx)),
        )
    }

    /// `~` completes the channels the user has not joined too.
    fn completing(&mut self, trigger: char, cx: &mut Context<Self>) {
        if trigger == '~' && OtherChannels::read(cx).is_empty() {
            cx.emit(ChannelEvent::WantChannels);
        }
    }

    fn edit_opened(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        if let Some(row) = self.row_of(id) {
            self.scroll_to_row(row, cx);
        }
    }

    fn reply_to_newest(&mut self, cx: &mut Context<Self>) -> bool {
        if let Some(post) = self.model.as_ref().and_then(|model| model.last_message()) {
            cx.emit(ChannelEvent::OpenThread(post.thread_root()));
        }
        true
    }

    fn run_channel_command(&mut self, command: Local, window: &mut Window, cx: &mut Context<Self>) {
        if let Local::Mute = command {
            let action = "change notifications"; // i18n-ignore: an offline key
            if self.refused_offline(action, cx) {
                return;
            }
        }
        self.clear_command(window, cx);
        match command {
            Local::Leave => self.leave.open(window, cx),
            Local::Header => self.edit_channel(ChannelField::Header, window, cx),
            Local::Purpose => self.edit_channel(ChannelField::Purpose, window, cx),
            Local::Mute => {
                if let Some(model) = self.model_mut() {
                    model.muted = !model.muted;
                    // The server keeps both as one setting.
                    model.notifications.mark_unread_mentions_only &= model.muted;
                    let (muted, notifications) = (model.muted, model.notifications);
                    self.rebuild_header_menu(cx);
                    cx.emit(ChannelEvent::SetNotifications {
                        muted,
                        notifications,
                    });
                }
            }
            _ => {}
        }
    }

    fn count_draft(&mut self, text: &str, cx: &mut Context<Self>) {
        self.draft_len = text.chars().count();
        self.draft_words = draft_words(text, self.draft_len);
        self.sync_draft_counter(cx);
    }

    /// Redraws the rows that count down: the list keeps each row's last
    /// drawing until it is remeasured.
    fn redraw_burns(&mut self, cx: &mut Context<Self>) {
        let Some(model) = self.model.as_ref() else {
            return;
        };
        let rows: Vec<usize> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                row.post(model)
                    .is_some_and(|post| matches!(post.burn, Some(Burn::Revealed { .. })))
            })
            .map(|(at, _)| at)
            .collect();
        self.list.update(cx, |list, cx| {
            for row in rows {
                list.remeasure_items(row..row + 1, cx);
            }
        });
        self.notify_posts(cx);
    }

    fn card_id(id: &str, _: &str, _: usize) -> SharedString {
        id.to_string().into()
    }
}

impl ChannelView {
    /// What the user may do with this channel's messages.
    fn place(&self) -> Place {
        let place = Place {
            react: true,
            away: self.away,
            ..Place::default()
        };
        let Some(model) = self.model.as_ref() else {
            return place;
        };
        Place {
            channel: model.id.clone(),
            channel_name: model.name.clone(),
            delete_others: model.delete_others,
            move_thread: model.rights.move_thread,
            react: !model.rights.no_reactions,
            flag: model.rights.flag,
            write: model.writable(),
            private_reply: !model.kind.is_direct(),
            ..place
        }
    }

    pub fn new(
        model: Option<ChannelModel>,
        me: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe_window_activation(window, |this, window, _| {
            this.window_active = window.is_window_active();
        })
        .detach();
        // A color tag given or taken away shows beside the composer (#1667);
        // the name's menu lists the user's own links (#1685).
        cx.observe_global::<crate::user_notes::UserNotes>(|this, cx| {
            this.rebuild_header_menu(cx);
            this.notify_posts(cx);
        })
        .detach();
        // The header's button to start or join one.
        crate::calls::follow(cx, |_, cx| cx.notify());
        cx.subscribe(
            &SettingsStore::global(cx),
            |this, store, _: &SettingsChanged, cx| {
                // "Check where others can read" (#1812) turns the menu's
                // "Ask before I send here" around.
                let outside = store.read(cx).get().guard_outside;
                if this.guard_outside != outside {
                    this.guard_outside = outside;
                    this.rebuild_header_menu(cx);
                    cx.notify();
                }
                // "Group runs of bot posts" folds or opens them in place.
                let fold = store.read(cx).get().fold_bot_posts;
                if this.fold_bots != fold {
                    this.fold_bots = fold;
                    this.reshape(cx);
                }
            },
        )
        .detach();
        let rows = model.as_ref().map(ChannelModel::rows).unwrap_or_default();
        let list = cx.new(|cx| transcript_list(rows.len(), cx));
        let schedule_dialog =
            cx.new(|cx| crate::scheduled::ScheduleDialog::new(window, cx).with_repeat(window, cx));
        let mut surface = Surface::new(me.into(), list, 8, schedule_dialog, window, cx);
        let header_menu = cx.new(|cx| MenuState::new([], cx).compact().consume_dismissing_press());
        // The menu counts the posts it hides, so it is made again as it opens.
        let mut was_open = false;
        let opening = cx.observe(&header_menu, move |this: &mut Self, menu, cx| {
            let open = menu.read(cx).is_open();
            if std::mem::replace(&mut was_open, open) != open && open {
                this.rebuild_header_menu(cx);
            }
        });
        let transcript_bounds: Rc<std::cell::Cell<gpui_kit::Bounds<Pixels>>> = Rc::default();
        let edit = cx.new(|cx| ChannelEditView::new(window, cx));
        let banner_edit = cx.new(|cx| crate::channel_settings::BannerView::new(window, cx));
        let notifications = cx.new(|_| NotificationsView::new());
        let add_members = cx.new(|cx| AddMembersView::new(window, cx));
        let jump_date = cx.new(jump_date::JumpDateDialog::new);
        let jumping = cx.subscribe(
            &jump_date,
            |this: &mut Self, _, event: &jump_date::JumpDateEvent, cx| this.ask_date(event.0, cx),
        );
        let bookmarks = cx.new(|cx| crate::bookmarks::BookmarksBar::new(window, cx));
        let id = cx.entity_id();
        surface._subscriptions.extend([
            jumping,
            opening,
            cx.on_release(move |_, cx| crate::apps::forget(id, cx)),
            cx.subscribe(
                &bookmarks,
                |this, bar, event: &crate::bookmarks::BarEvent, cx| {
                    use crate::bookmarks::BarEvent;
                    let event = match event {
                        BarEvent::Ask(ask) if this.refused_offline(ask.action(), cx) => {
                            return bar.update(cx, |bar, cx| bar.take_back(cx));
                        }
                        BarEvent::Unreadable(name) => {
                            let notice = t!("bookmark-file-unreadable", name = name.to_string());
                            ChannelEvent::Post(PostEvent::Notice(notice))
                        }
                        BarEvent::Ask(ask) => ChannelEvent::Bookmark(ask.clone()),
                        BarEvent::OpenLink(url) => {
                            ChannelEvent::Post(PostEvent::OpenLink(url.clone()))
                        }
                        BarEvent::OpenFile(id) => {
                            ChannelEvent::Post(PostEvent::OpenFile(id.clone()))
                        }
                        BarEvent::SaveFile(id) => ChannelEvent::SaveFile(id.clone()),
                    };
                    cx.emit(event);
                },
            ),
            cx.subscribe(&edit, |this, _, event: &ChannelEditEvent, cx| {
                let ChannelEditEvent::Save {
                    field,
                    value,
                    team,
                    url,
                } = event;
                if *field == ChannelField::ConvertGroup {
                    if let Some(team_id) = team.clone() {
                        cx.emit(ChannelEvent::ConvertGroup {
                            name: value.clone(),
                            team_id,
                        });
                    }
                    return;
                }
                this.apply_edit(*field, value.clone(), url.clone(), cx);
            }),
            cx.subscribe(
                &banner_edit,
                |this, _, event: &crate::channel_settings::BannerEvent, cx| {
                    let crate::channel_settings::BannerEvent::Save(banner) = event;
                    this.apply_banner(banner.clone(), cx);
                },
            ),
            cx.subscribe(&add_members, |this, _, event: &AddMembersEvent, cx| {
                if let AddMembersEvent::GroupMembers(group_id) = event {
                    cx.emit(ChannelEvent::GroupMembers(group_id.clone()));
                    return;
                }
                if *event == AddMembersEvent::InviteToTeamInstead {
                    cx.emit(ChannelEvent::InvitePeople);
                    return;
                }
                let AddMembersEvent::Add(people) = event else {
                    return;
                };
                if let Some(model) = this.model_mut() {
                    model.members += people.len();
                }
                cx.notify();
                cx.emit(ChannelEvent::AddMembers(people.clone()));
            }),
            cx.subscribe(&notifications, |this, _, event: &NotificationsEvent, cx| {
                let NotificationsEvent::Save {
                    muted,
                    notifications,
                } = *event;
                if let Some(model) = this.model_mut() {
                    model.muted = muted;
                    model.notifications = notifications;
                }
                this.rebuild_header_menu(cx);
                this.notify_posts(cx);
                cx.emit(ChannelEvent::SetNotifications {
                    muted,
                    notifications,
                });
            }),
        ]);
        let mut this = Self {
            surface,
            dimmed: false,
            relative_tick: None,
            guard_outside: false,
            fold_bots: crate::settings::get(cx).fold_bot_posts,
            context_post: None,
            model: None,
            rows: Rc::new(rows),
            read_positions: HashMap::new(),
            restore_position: None,
            jumped_from: None,
            day_scroll_top: None,
            day_shown: false,
            day_hovered: false,
            middle_down: None,
            _day_hide: None,
            newest_thread: None,
            _prepare_thread: None,
            mention_hops: Vec::new(),
            mention_hops_for: None,
            seen_hops: Rc::default(),
            mentions_beside: false,
            transcript_bounds,
            shown_posts: false,
            spotlight: None,
            header_menu,
            categories: Vec::new(),
            edit,
            banner_edit,
            notifications,
            add_members,
            add_members_for: None,
            leave: DialogHandle::new(false),
            channel_wide: DialogHandle::new(false),
            next_unread: None,
            unfolded: HashSet::new(),
            also_next: None,
            also_send: None,
            persistent: DialogHandle::new(false),
            persistent_ask: None,
            archive: DialogHandle::new(false),
            commands: Vec::new(),
            convert: DialogHandle::new(false),
            dialogs: None,
            transcript: None,
            above: None,
            below: None,
            unseen: 0,
            list_width: Rc::default(),
            pending_jump: None,
            pick_jump: None,
            jump_asked: None,
            history: History::default(),
            first_load: FirstLoad::default(),
            deleting_picked: Vec::new(),
            writing_seen: None,
            window_active: window.is_window_active(),
            in_view: true,
            draft_words: 0,
            bookmarks_open: false,
            open_at_end: false,
            wait_for_newest: None,
            connected: crate::preview::enabled(),
            draft_counter: cx.new(|_| DraftCounter::new()),
            transcript_gen: 0,
            profile_index: Rc::default(),
            split_controls: false,
            action_menus: Default::default(),
            menus_for: Default::default(),
            bookmarks,
            apps: Default::default(),
            priority: crate::preview::composer_priority(),
            burn: false,
            jump_date,
        };
        this.set_model(model, window, cx);
        this
    }

    pub fn model(&self) -> Option<&ChannelModel> {
        self.model.as_deref()
    }

    /// Whether `id` is on screen, loaded and at its newest page: opening it
    /// again would only rebuild the transcript and lose the reader's place.
    pub fn shows_latest(&self, id: &str) -> bool {
        self.model
            .as_ref()
            .is_some_and(|model| model.id == id && !model.loading)
            && self.history.at_end
    }

    /// Keep the displayed transcript across demo navigation without
    /// copying every post in the long-channel benchmark.
    pub(crate) fn preview_snapshot(&self) -> Option<Rc<ChannelModel>> {
        self.model.clone()
    }

    /// Shows or hides the header's split view buttons (#222).
    pub fn set_split_controls(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.split_controls != shown {
            self.split_controls = shown;
            cx.notify();
        }
    }

    /// Puts the caret in the composer (Ctrl+Shift+L), leaving a picked
    /// message.
    pub fn focus_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.select_row(None, window, cx);
    }

    /// Takes the keys back when the pane beside the channel closes: the
    /// picked message, or else the composer.
    pub fn take_focus_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selection.is_some() {
            window.focus(&self.list_focus, cx);
        } else {
            self.focus_composer(window, cx);
        }
    }

    /// Replaces the channel and resets the transcript to its end.
    pub fn set_model(
        &mut self,
        model: Option<ChannelModel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        crate::perf::channel_shown(
            model.as_ref().map(|model| model.id.as_ref()),
            model.as_ref().is_some_and(|model| model.loading),
            model.as_ref().map_or(0, |model| model.posts.len()),
        );
        let switched = model.as_ref().map(|m| &m.id) != self.model.as_ref().map(|m| &m.id);
        let was_reading = self.reading_here(cx);
        if switched {
            // The link the pointer was on goes with the channel's posts.
            crate::link_status::clear(&self.link_status, cx);
            self.find = None;
            self.spotlight = None;
            self.picking = None;
            self.jumped_from = None;
            self.shown_posts = false;
            self.first_load = FirstLoad::Fine;
            self.bookmarks_open = false;
            self.remember_position(cx);
            self.restore_position = model
                .as_ref()
                .and_then(|model| self.read_positions.get(&model.id).cloned());
            self.mention_hops.clear();
            self.mention_hops_for = None;
            crate::apps::forget(cx.entity_id(), cx);
            self.apps = crate::apps::ChannelApps {
                channel_id: model.as_ref().map(|m| m.id.clone()).unwrap_or_default(),
                ..Default::default()
            };
            if let Some((bookmarks, apps)) = model
                .as_ref()
                .and_then(|model| crate::preview::bookmarks(&model.id))
            {
                crate::apps::remember(cx.entity_id(), &apps, cx);
                self.apps = apps;
                self.bookmarks
                    .update(cx, |bar, cx| bar.set_model(Some(bookmarks), cx));
            }
        }
        self.model = model.map(Rc::new);
        self.rows = self.shaped_rows(cx);
        self.rebuild_header_menu(cx);
        let add_members = self.add_members_for.take();
        let count = self.rows.len();
        self.list = cx.new(|cx| transcript_list(count, cx));
        self.day_scroll_top = None;
        self.day_shown = false;
        self.day_hovered = false;
        self._day_hide = None;
        self.unseen = 0;
        if switched {
            self.newest_thread = None;
            self._prepare_thread = None;
        }
        self.keep_edit(cx);
        self.editing = None;
        // Open at the "New messages" line when there is one, as Mattermost
        // does, so nothing unread scrolls past; the pill leads to the end.
        // A channel can open its own way (#1773).
        let at_end = std::mem::take(&mut self.open_at_end) || {
            let settings = crate::settings::get(cx);
            self.model
                .as_ref()
                .and_then(|model| settings.opens_at_newest(&model.id))
                .unwrap_or(settings.open_at_newest)
        };
        let divider = self.rows.iter().position(|row| *row == Row::NewMessages);
        if let Some(divider) = divider {
            // Something new since: the unread line, or the newest message,
            // wins over the old place.
            self.restore_position = None;
            if !at_end {
                self.scroll_to_row(divider, cx);
            }
        } else if let Some((post, offset)) = self.restore_position.clone()
            && let Some(row) = self.row_of(&post)
        {
            self.restore_position = None;
            self.scroll_into_row(row, offset, cx);
        }
        self.permalink = None;
        self.selection = None;
        // The server ranked its matches for the channel that was open.
        self.people = PeopleAsk::default();
        self.known_people.clear();
        // Preview has no server to page from, so it starts at the beginning.
        self.history = History {
            at_start: crate::preview::enabled(),
            at_end: true,
            ..History::default()
        };
        if crate::preview::show_activity() {
            self.schedule_preview_arrivals(cx);
        }
        self.name_composer(window, cx);
        let key = self
            .model
            .as_ref()
            .map(|model| crate::composer_draft::DraftKey::channel(model.id.clone()));
        if self.draft.key() != key.as_ref() {
            self.switch_draft(key, Some(window), cx);
        }
        self.sync_draft_counter(cx);
        self.refresh_mention_hops();
        self.take_private_reply(window, cx);
        self.watch_burns(cx);
        self.index_profiles();
        self.apply_pending_jump(cx);
        self.refresh_find();
        // Asked for another channel, which the user didn't wait for.
        let stale = switched
            && (self.model.as_ref()).is_some_and(|model| Some(&model.id) != add_members.as_ref());
        if let Some(id) = add_members.filter(|_| !stale) {
            self.add_members_to(id, window, cx);
        }
        if !switched {
            self.follow_meanwhile(was_reading, cx);
        }
        self.prepare_newest_thread(cx);
        self.notify_posts(cx);
    }

    /// Selects `row`, if there is one, for the keyboard.
    fn select_shown(&mut self, row: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if row.is_some() {
            self.selection = row;
            window.focus(&self.list_focus, cx);
            self.notify_posts(cx);
        }
    }

    fn row_of(&self, id: &str) -> Option<usize> {
        post_row(self.model.as_deref()?, &self.rows, id)
    }

    fn scroll_to_row(&self, row: usize, cx: &mut Context<Self>) {
        self.list
            .update(cx, |list, cx| list.scroll_to_item(row, cx));
    }

    /// Puts `row` at the top of the view, `offset` into it.
    fn scroll_into_row(&self, row: usize, offset: Pixels, cx: &mut Context<Self>) {
        let place = gpui_kit::ListOffset {
            item_ix: row,
            offset_in_item: offset,
        };
        self.list
            .update(cx, |list, cx| list.scroll_to_offset(place, cx));
    }

    /// Measures the transcript's last row again: what it shows changed.
    fn remeasure_last(&self, cx: &mut Context<Self>) {
        let last = self.rows.len();
        self.list.update(cx, |list, cx| {
            list.remeasure_items(last.saturating_sub(1)..last, cx)
        });
    }

    /// The open channel, to change it, and only when `changes` says it
    /// would: a shared model is copied for it (#790).
    fn model_if(&mut self, changes: impl Fn(&ChannelModel) -> bool) -> Option<&mut ChannelModel> {
        let model = self.model.as_mut().filter(|model| changes(model))?;
        Some(Rc::make_mut(model))
    }

    fn model_mut(&mut self) -> Option<&mut ChannelModel> {
        self.model_if(|_| true)
    }

    /// Names the channel in the composer's placeholder.
    fn name_composer(&self, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = composer_placeholder(self.model.as_deref());
        self.composer.update(cx, |composer, cx| {
            composer.set_placeholder(placeholder, window, cx);
        });
    }

    /// Keeps where the reader is in the open channel, for when they come
    /// back to it; at the newest message there is nothing to keep.
    fn remember_position(&mut self, cx: &App) {
        let Some(model) = self.model.as_ref() else {
            return;
        };
        let list = self.list.read(cx);
        let top = list.logical_scroll_top();
        let away = list.is_scrolled_up() && !list.is_following_tail();
        let post = self
            .rows
            .get(top.item_ix)
            .filter(|_| away)
            .and_then(|row| row.post(model));
        if let Some(post) = post {
            self.read_positions
                .insert(model.id.clone(), (post.id.clone(), top.offset_in_item));
        } else {
            self.read_positions.remove(&model.id);
        }
    }

    /// Keeps where the reader is for "Back" (#1506), before following a
    /// link to another message in this channel; the window calls it
    /// before the jump, which may reload the channel first.
    pub fn mark_jump_start(&mut self, cx: &App) {
        self.jumped_from = self.shown_posts.then(|| self.here(cx)).flatten();
    }

    /// [`Self::mark_jump_start`], unless a place is kept already.
    fn keep_jump_start(&mut self, cx: &App) {
        if self.jumped_from.is_none() {
            self.mark_jump_start(cx);
        }
    }

    /// Where the reader is now, for "Back" (#1506); nothing before the
    /// channel's messages show.
    fn here(&self, cx: &App) -> Option<JumpedFrom> {
        let model = self
            .model
            .as_ref()
            .filter(|model| !model.posts.is_empty())?;
        let list = self.list.read(cx);
        if self.history.at_end && (!list.is_scrolled_up() || list.is_following_tail()) {
            return Some(JumpedFrom::Newest);
        }
        let top = list.logical_scroll_top();
        // A divider at the top: the first message under it, at its top.
        self.rows
            .iter()
            .enumerate()
            .skip(top.item_ix)
            .find_map(|(at, row)| {
                let offset = if at == top.item_ix {
                    top.offset_in_item
                } else {
                    Pixels::default()
                };
                Some(JumpedFrom::Post(row.post(model)?.id.clone(), offset))
            })
    }

    /// Gathers the unread mentions when the messages load and again
    /// whenever the unread line moves, not on each reload (#1513). No
    /// unread line: nothing is unread.
    fn refresh_mention_hops(&mut self) {
        let Some(model) = self.model.as_deref().filter(|model| !model.loading) else {
            return;
        };
        let first_unread = self
            .rows
            .iter()
            .position(|row| *row == Row::NewMessages)
            .and_then(|divider| self.rows.get(divider + 1)?.post(model))
            .map(|post| SharedString::from(format!("{}:{}", model.id, post.id)));
        if first_unread.is_none() {
            self.mention_hops.clear();
        } else if self.mention_hops_for != first_unread {
            self.mention_hops = unread_mentions(model, &self.rows);
        } else if !self.mention_hops.is_empty() {
            // Only a previously gathered list can contain deleted mentions.
            // Check all pending hops in one pass without restoring seen ones.
            let mut missing: HashSet<_> = self.mention_hops.iter().cloned().collect();
            for post in self.rows.iter().filter_map(|row| row.post(model)) {
                if missing.remove(&post.id) && missing.is_empty() {
                    return;
                }
            }
            self.mention_hops.retain(|id| !missing.contains(id));
        }
        self.mention_hops_for = first_unread;
    }

    /// The mentions pill (#1513): goes to the next unread mention and
    /// tints it. The first hop keeps the place to come back to; later ones
    /// leave it.
    fn next_mention(&mut self, cx: &mut Context<Self>) {
        if self.mention_hops.is_empty() {
            return;
        }
        let post = self.mention_hops.remove(0);
        self.keep_jump_start(cx);
        self.jump_to(post, cx);
    }

    /// Forgets the mentions that came on screen: they have been seen.
    fn prune_seen_mentions(&mut self) {
        let seen = std::mem::take(&mut *self.seen_hops.borrow_mut());
        if !seen.is_empty() {
            self.mention_hops.retain(|post| !seen.contains(post));
        }
    }

    /// Whether the mentions pill goes beside Next unread, in the
    /// transcript's last row, rather than floating at the bottom: they
    /// would have the same place there.
    fn mentions_beside_next_unread(&self, cx: &App) -> bool {
        self.history.at_end
            && self.first_load == FirstLoad::Fine
            && !self.list.read(cx).is_scrolled_up()
            && self.offered_unread(cx).is_some()
    }

    /// "2 mentions ↓" at the bottom of the transcript while unread mentions
    /// are off screen (#1513), unless it is beside Next unread.
    fn mentions_pill(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if self.mentions_beside {
            return None;
        }
        let theme = UiTheme::read(cx).clone();
        // One set with Jump to latest (#2149): the same pill, centred, and
        // just above it while it shows.
        let jump_shows = !self.history.at_end || self.list.read(cx).is_scrolled_up();
        let bottom = if jump_shows {
            theme.space(3.) + theme.space(7.) + theme.space(2.)
        } else {
            theme.space(3.)
        };
        let place = div()
            .absolute()
            .bottom(bottom)
            .left_0()
            .right_0()
            .flex()
            .justify_center();
        let next = self.mention_hops.first()?;
        let top = self.list.read(cx).logical_scroll_top().item_ix;
        let above = self.row_of(next).is_some_and(|row| row < top);
        self.mentions_button(place, above, cx)
    }

    /// The mentions pill in `place`, which must not take room, its arrow
    /// up when the next mention is `above`; `None` with no unread mention to
    /// go to. A row draws it, so it can't ask the list, which is drawing.
    fn mentions_button(
        &self,
        place: gpui_kit::Div,
        above: bool,
        cx: &mut Context<Self>,
    ) -> Option<PaintWhen> {
        if self.compact(UiTheme::read(cx)) {
            return None;
        }
        let count = self.mention_hops.len();
        if count == 0 {
            return None;
        }
        let theme = UiTheme::read(cx).clone();
        // The rows tell which mentions came on screen as they lay out, after
        // this renders: the pill shows only if one is still off screen, so
        // a channel opened with its one mention in view never flashes it.
        let (hops, seen) = (self.mention_hops.clone(), self.seen_hops.clone());
        let off_screen = move || {
            let seen = seen.borrow();
            hops.iter().any(|hop| !seen.contains(hop))
        };
        let button = Button::new("channel.next-mention")
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Sm)
            .rounded_full()
            .shadow_md()
            .aria_label(t!("chan-mentions-pill-label", count = count))
            .child(glyph(
                if above {
                    LucideIcon::ArrowUp
                } else {
                    LucideIcon::ArrowDown
                },
                14.,
                theme.colors.secondary_foreground,
                &theme,
            ))
            .child(t!("chan-mentions-pill", count = count))
            .on_click(cx.listener(|this, _, _, cx| this.next_mention(cx)));
        Some(PaintWhen::new(
            off_screen,
            // A click on it is not also one on the message under it.
            place.child(
                div()
                    .debug_selector(|| "channel.mentions".into())
                    .block_mouse_except_scroll()
                    .child(button),
            ),
        ))
    }

    /// Scrolls to the reader's own newest message (#1553), keeping the
    /// place for "Back". Only loaded messages count.
    pub fn go_to_my_last_message(&mut self, cx: &mut Context<Self>) {
        let Some(post) = self.last_own_post() else {
            let notice = if self.history.at_start {
                t!("notice-no-own-message")
            } else {
                t!("notice-no-own-message-loaded")
            };
            cx.emit(PostEvent::Notice(notice).into());
            return;
        };
        self.keep_jump_start(cx);
        self.jump_to(post, cx);
    }

    /// Scrolls back to the "New messages" line (#1554), keeping the place
    /// for "Back".
    pub fn jump_to_new_messages(&mut self, cx: &mut Context<Self>) {
        let Some(divider) = self.rows.iter().position(|row| *row == Row::NewMessages) else {
            cx.emit(PostEvent::Notice(t!("notice-no-new-messages")).into());
            return;
        };
        self.keep_jump_start(cx);
        self.scroll_to_row(divider, cx);
        self.notify_posts(cx);
    }

    /// "Mark as read up to here" (#1555): the channel is unread from the
    /// next message on, so a backlog can be read in parts; with none after
    /// it, the whole channel is read. Under collapsed threads the
    /// transcript holds roots alone, which is what the server counts
    /// there; without them it counts replies too, and so does this.
    fn read_up_to(&mut self, post: &str, cx: &mut Context<Self>) {
        let Some(model) = self.model.as_ref() else {
            return;
        };
        let next = model
            .posts
            .iter()
            .skip_while(|candidate| candidate.id != post)
            .skip(1)
            .find(|candidate| {
                candidate.kind == PostKind::Regular && candidate.status == PostStatus::Sent
            })
            .map(|candidate| candidate.id.clone());
        match next {
            Some(next) => cx.emit(PostEvent::MarkUnread(next).into()),
            None if self.history.at_end => cx.emit(ChannelEvent::MarkRead),
            // Newer messages exist but are not loaded: which one comes
            // next is not known here.
            None => cx.emit(PostEvent::Notice(t!("notice-read-to-here-load")).into()),
        }
    }

    /// "Back" (#1506): returns to where the reader was before the jump.
    fn jump_back(&mut self, cx: &mut Context<Self>) {
        let Some(from) = self.jumped_from.take() else {
            return;
        };
        match from {
            JumpedFrom::Newest if self.history.at_end => {
                self.list.update(cx, |list, cx| list.scroll_to_end(cx));
            }
            JumpedFrom::Newest => self.jump_latest(cx),
            JumpedFrom::Post(post, offset) => match self.row_of(&post) {
                Some(row) => self.scroll_into_row(row, offset, cx),
                // Out of the loaded page: load it, as a jump does.
                None => self.jump_to(post, cx),
            },
        }
        self.notify_posts(cx);
    }

    /// The jump waiting for its post, the post asked of sync, and the post
    /// tinted as a permalink target.
    #[cfg(test)]
    pub(crate) fn jump_for_tests(
        &self,
    ) -> (
        Option<SharedString>,
        Option<SharedString>,
        Option<SharedString>,
    ) {
        (
            self.pending_jump.clone(),
            self.jump_asked.clone(),
            self.permalink.clone(),
        )
    }

    /// Scrolls to `post` and tints it as a permalink target for a few
    /// seconds (PLAN §4.2). When the post is not in the transcript, the
    /// jump waits for the channel or page that carries it; once the channel
    /// is loaded without it, `ChannelEvent::JumpMissing` asks sync for the
    /// posts around it.
    pub fn jump_to(&mut self, post: SharedString, cx: &mut Context<Self>) {
        let Some(row) = self.row_of(&post) else {
            let loaded = self.model.as_ref().is_some_and(|model| !model.loading);
            if loaded && self.jump_asked.as_ref() != Some(&post) {
                self.jump_asked = Some(post.clone());
                cx.emit(ChannelEvent::JumpMissing(post.clone()));
            }
            self.pending_jump = Some(post);
            return;
        };
        self.pending_jump = None;
        self.jump_asked = None;
        self.scroll_to_row(row, cx);
        self.tint(post, cx);
    }

    /// [`Self::jump_to`] with the keyboard: `post` is picked too, so its
    /// keys and the arrows go on from it.
    pub fn jump_to_and_pick(&mut self, post: SharedString, cx: &mut Context<Self>) {
        self.pick_jump = Some(post.clone());
        self.jump_to(post, cx);
        cx.notify();
    }

    /// Picks the post of [`Self::jump_to_and_pick`] once the jump landed.
    fn pick_jumped(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending_jump.is_some() {
            return;
        }
        let Some(post) = self.pick_jump.take() else {
            return;
        };
        // After this draw: the button focus leaves has to lose its ring.
        let view = cx.weak_entity();
        window.defer(cx, move |window, cx| {
            view.update(cx, |this, cx| {
                this.select_shown(this.row_of(&post), window, cx)
            })
            .ok();
        });
    }

    fn apply_pending_jump(&mut self, cx: &mut Context<Self>) {
        if let Some(post) = self.pending_jump.clone() {
            self.jump_to(post, cx);
        }
    }

    /// Adds posts that arrived from the server to the end of the transcript
    /// without disturbing the scroll position. While the reader is scrolled
    /// up, the jump pill counts them as "N new messages".
    pub fn append_posts(&mut self, posts: Vec<Post>, cx: &mut Context<Self>) {
        if posts.is_empty() {
            return;
        }
        let hide = self.hidden(cx);
        let Some(model) = self.model.as_mut().map(Rc::make_mut) else {
            return;
        };
        // Joins and other system rows are not messages to catch up on.
        let arrived = posts
            .iter()
            .filter(|post| !post.mine && !post.is_system())
            .count();
        let from = model.posts.len();
        model.posts.extend(posts);
        // Sync's first posts for a channel it had none of come as a patch.
        crate::perf::channel_shown(Some(&model.id), model.loading, model.posts.len());
        let before = self.rows.len();
        let rows = Rc::make_mut(&mut self.rows);
        model.extend_rows(rows, from);
        if hide.any() {
            drop_hidden_rows(rows, &model.posts, hide);
        }
        // Only the new rows fold (#1724): nothing already shown moves.
        if self.fold_bots && !hide.integrations {
            let mut fresh = rows.split_off(before.saturating_sub(1).min(rows.len()));
            fold_rows(&mut fresh, &model.posts, &self.unfolded);
            rows.append(&mut fresh);
        }
        #[cfg(test)]
        debug_assert!(
            hide.any()
                || self.rows.iter().any(|row| matches!(row, Row::Fold { .. }))
                || *self.rows == model.rows()
        );
        let added = self.rows.len().saturating_sub(before);
        self.history.loading_newer = false;
        self.refresh_mention_hops();
        let scrolled_up = self.list.read(cx).is_scrolled_up();
        self.list.update(cx, |list, cx| {
            list.append(added, cx);
            // The old bottom row was the Newer row; it is a post now.
            list.remeasure_items(before.saturating_sub(1)..before, cx);
        });
        if scrolled_up {
            self.unseen += arrived;
        }
        // Landed in view above the box the user is writing in, or not.
        let reading = self.window_active && self.in_view && !scrolled_up && self.history.at_end;
        self.follow_meanwhile(reading, cx);
        self.prepare_newest_thread(cx);
        self.apply_pending_jump(cx);
        self.refresh_find();
        self.keep_permalink(cx);
        self.notify_posts(cx);
    }

    /// The post a jump just marked stays where the jump put it while the
    /// channel's first page lands (#1015): a channel whose store held only
    /// a thread's root jumps there at once, then its latest page would pull
    /// the list down to the newest post, or sync leaves the root out as it
    /// is not next to that page, and the jump asks for the posts around it.
    fn keep_permalink(&mut self, cx: &mut Context<Self>) {
        // A find match stays tinted, but new posts don't pull the reader
        // back to it.
        if self.find.is_some() {
            return;
        }
        let Some(post) = self.permalink.clone() else {
            return;
        };
        match self.row_of(&post) {
            Some(row) => self.scroll_to_row(row, cx),
            None if self.pending_jump.is_none() => {
                self.permalink = None;
                self.jump_to(post, cx);
            }
            None => {}
        }
    }

    /// Puts an older page above the loaded posts, keeping the reader's place:
    /// gpuicn's list anchors the scroll on the row that was at the top.
    pub fn prepend_posts(&mut self, posts: Vec<Post>, cx: &mut Context<Self>) {
        self.history.loading = false;
        let before = self.rows.len();
        let Some(model) = self.model_mut() else {
            return;
        };
        if model.prepend_posts(posts) == 0 {
            self.list
                .update(cx, |list, cx| list.remeasure_items(0..1, cx));
            self.notify_posts(cx);
            return;
        }
        self.rows = self.shaped_rows(cx);
        let added = self.rows.len().saturating_sub(before);
        self.selection = self.selection.map(|row| row + added);
        self.list.update(cx, |list, cx| {
            list.prepend(added, cx);
            // The old top row may have been the History row or a day divider
            // that merged into the new page.
            list.remeasure_items(0..added + 1, cx);
        });
        self.apply_pending_jump(cx);
        self.refresh_find();
        self.notify_posts(cx);
    }

    /// Sync reports where the history stands after a page: at the start,
    /// at the end, or failed. A failure lands on the edge that was loading;
    /// either way both edges stop loading.
    pub fn set_history(
        &mut self,
        at_start: bool,
        at_end: bool,
        failed: bool,
        cx: &mut Context<Self>,
    ) {
        let newer = self.history.loading_newer && !self.history.loading;
        let history = History {
            at_start,
            at_end,
            loading: false,
            loading_newer: false,
            failed: failed && !newer,
            failed_newer: failed && newer,
        };
        let changed = std::mem::replace(&mut self.history, history) != history;
        let last = self.rows.len();
        // After the jump pill, sync's latest posts arrive as a patch that
        // swaps every row, so the scroll goes to the end here.
        let to_end = at_end && std::mem::take(&mut self.open_at_end);
        if !changed && !to_end {
            return;
        }
        self.list.update(cx, |list, cx| {
            list.remeasure_items(0..1, cx);
            list.remeasure_items(last.saturating_sub(1)..last, cx);
            if to_end {
                list.scroll_to_end(cx);
            }
        });
        self.notify_posts(cx);
    }

    /// The channel's own posts couldn't load, or came after all.
    pub fn set_load_failed(&mut self, failed: bool, cx: &mut Context<Self>) {
        self.set_first_load(
            if failed {
                FirstLoad::Failed
            } else {
                FirstLoad::Fine
            },
            cx,
        );
    }

    fn load_again(&mut self, cx: &mut Context<Self>) {
        self.set_first_load(FirstLoad::Trying, cx);
        cx.emit(ChannelEvent::LoadAgain);
    }

    fn set_first_load(&mut self, state: FirstLoad, cx: &mut Context<Self>) {
        if self.first_load == state {
            return;
        }
        self.first_load = state;
        self.remeasure_last(cx);
        self.notify_posts(cx);
    }

    /// The banner went to or from "You're offline" (#163).
    /// Whether a server's sidebar is up; see [`ChannelView::empty`].
    pub fn set_connected(&mut self, connected: bool, cx: &mut Context<Self>) {
        if self.connected != connected {
            self.connected = connected;
            self.notify_posts(cx);
        }
    }

    pub fn set_offline(&mut self, offline: bool) {
        self.offline = offline;
    }

    /// The screen reader's notice that an edit in this channel can be
    /// undone, while it can.
    fn edit_undo_status(&self, cx: &App) -> Option<gpui_kit::AnyElement> {
        crate::edit_undo::offered_post(cx)
            .filter(|post| self.shown_post(post).is_some())
            .map(|_| crate::edit_undo::status("composer.edit-undo"))
    }

    /// The jump pill while the newest posts are not loaded: asks sync for
    /// them and scrolls to the end once they are in (`set_history`, or
    /// `set_model` when they come as a new model).
    /// Whether the newest post is on screen: the list reaches the
    /// channel's end and is not scrolled up from it (#145).
    pub fn at_newest(&self, cx: &gpui_kit::App) -> bool {
        self.model.is_some() && self.history.at_end && !self.list.read(cx).is_scrolled_up()
    }

    /// Says [`ChannelEvent::ReachedNewest`] each time the newest message
    /// comes on screen (#1897), until told to stop.
    pub fn wait_for_newest(&mut self, wait: bool, cx: &mut Context<Self>) {
        self.wait_for_newest = wait.then_some((false, false));
        self.notify_posts(cx);
    }

    fn check_newest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((was_at_newest, rechecked)) = self.wait_for_newest else {
            return;
        };
        let at_newest = self.at_newest(cx);
        // A short channel's list settles at its end only once laid out,
        // which draws nothing new here.
        let recheck = !at_newest && !rechecked;
        self.wait_for_newest = Some((at_newest, rechecked || recheck));
        if at_newest && !was_at_newest {
            cx.on_next_frame(window, |_, _, cx| cx.emit(ChannelEvent::ReachedNewest));
        } else if recheck {
            cx.on_next_frame(window, |this, _, cx| this.notify_posts(cx));
        }
    }

    fn jump_latest(&mut self, cx: &mut Context<Self>) {
        self.jumped_from = None;
        self.open_at_end = true;
        cx.emit(ChannelEvent::JumpLatest);
    }

    /// Asks for a newer page when the bottom row shows after a jump into
    /// the past and nothing stops it.
    fn request_newer(&mut self, cx: &mut Context<Self>) {
        if self.model.is_none()
            || self.history.at_end
            || self.history.loading_newer
            || self.history.failed_newer
        {
            return;
        }
        self.history.loading_newer = true;
        cx.emit(ChannelEvent::NearBottom);
        let view = cx.entity().downgrade();
        cx.defer(move |cx| {
            view.update(cx, |this, cx| {
                this.remeasure_last(cx);
                this.notify_posts(cx);
            })
            .ok();
        });
    }

    /// The next unread channel, unless the reader turned its link off.
    fn offered_unread(&self, cx: &App) -> Option<&NextUnread> {
        let shown = crate::settings::get(cx).next_unread_link;
        self.next_unread.as_ref().filter(|_| shown)
    }

    /// The bottom row of the transcript: nothing while it runs to the newest
    /// post, otherwise the newer page's progress.
    fn newer_row(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let at_end = self.history.at_end;
        let first_load = at_end && self.first_load != FirstLoad::Fine;
        if at_end && !first_load {
            // Read to the end: the next unread channel, one click on
            // (#1857).
            let end = div().debug_selector(|| "channel.end".into());
            let Some(next) = self.offered_unread(cx).cloned() else {
                return end.into_any_element();
            };
            let name = next.name.to_string();
            let label = match (next.place, next.mentions) {
                (UnreadPlace::Channel, 0) => t!("chan-next-unread", channel = name),
                (UnreadPlace::Channel, count) => {
                    t!("chan-next-unread-mentions", channel = name, count = count)
                }
                (_, 0) => t!("chan-next-unread-elsewhere", place = name),
                (_, count) => t!(
                    "chan-next-unread-elsewhere-mentions",
                    place = name,
                    count = count
                ),
            };
            // Next to the button, which stays centred with or without it.
            let beside = self.mentions_beside.then(|| {
                let place = div()
                    .absolute()
                    .top_0()
                    .right(gpui_kit::relative(1.))
                    .mr(theme.space(2.));
                // At the end of the channel, so up is the only way.
                self.mentions_button(place, true, cx)
            });
            let beside = beside.flatten();
            return end
                .flex()
                .justify_center()
                .px(scaled(&theme, metrics::GUTTER))
                .pt(theme.space(2.))
                .child(style::tipped(
                    // i18n-ignore: keymap action name
                    actions::tooltip_text(&t!("chan-next-unread-tip"), "Next unread channel"),
                    div()
                        .debug_selector(|| "channel.next-unread".into())
                        .relative()
                        .when_some(beside, |row, pill| row.child(pill))
                        .child(
                            Button::new("channel.next-unread")
                                .variant(ButtonVariant::Secondary)
                                .size(ButtonSize::Sm)
                                .aria_label(label.clone())
                                .child(muted_icon(
                                    LucideIcon::ArrowDown,
                                    metrics::ICON_SMALL,
                                    &theme,
                                ))
                                .child(label)
                                .on_click(sends(ChannelEvent::OpenNextUnread, cx)),
                        ),
                ))
                .into_any_element();
        }
        let row = style::more_row(&theme).px(scaled(&theme, metrics::GUTTER));
        if self.history.loading_newer || (at_end && self.first_load == FirstLoad::Trying) {
            row.child(
                Spinner::new("channel.newer.spinner")
                    .label(t!("chan-loading-newer"))
                    .size(gpui_kit::px(14.)),
            )
            .child(t!("chan-loading-newer-text"))
            .into_any_element()
        } else if self.history.failed_newer || first_load {
            row.child(t!("chan-newer-failed"))
                .child(div().debug_selector(|| "channel.newer.retry".into()).child(
                    ghost_sm("channel.newer.retry", t!("chan-retry")).on_click(cx.listener(
                        move |this, _, _, cx| {
                            if first_load {
                                return this.load_again(cx);
                            }
                            this.history.failed_newer = false;
                            this.request_newer(cx);
                        },
                    )),
                ))
                .into_any_element()
        } else {
            // The request goes out as the row renders.
            div().h(theme.space(2.)).into_any_element()
        }
    }

    /// Asks for an older page as the reader approaches the top.
    fn request_older(&mut self, cx: &mut Context<Self>) {
        if self.model.is_none()
            || self.history.at_start
            || self.history.loading
            || self.history.failed
        {
            return;
        }
        self.history.loading = true;
        cx.emit(ChannelEvent::NearTop);
        // This can run while the list lays out its top row, so remeasurement
        // waits until the list has let go of its state.
        let view = cx.entity().downgrade();
        cx.defer(move |cx| {
            view.update(cx, |this, cx| {
                this.list
                    .update(cx, |list, cx| list.remeasure_items(0..1, cx));
                this.notify_posts(cx);
            })
            .ok();
        });
    }

    /// The top row of the transcript.
    fn history_row(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let row = style::more_row(&theme).px(scaled(&theme, metrics::GUTTER));
        if self.history.loading {
            row.child(
                Spinner::new("channel.history.spinner")
                    .label(t!("chan-loading-older"))
                    .size(gpui_kit::px(14.)),
            )
            .child(t!("chan-loading-older-text"))
            .into_any_element()
        } else if self.history.failed {
            row.child(t!("chan-older-failed"))
                .child(
                    ghost_sm("channel.history.retry", t!("chan-retry")).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.history.failed = false;
                            this.request_older(cx);
                        },
                    )),
                )
                .into_any_element()
        } else if let Some(channel) = self.model.clone().filter(|_| self.history.at_start) {
            Self::channel_intro(&channel, cx).into_any_element()
        } else {
            // Nothing to show yet; the request goes out as the row renders.
            div().h(theme.space(2.)).into_any_element()
        }
    }

    /// The top of a channel's whole history (#994): its name, where it
    /// starts and its purpose, with the first things to do there, as in
    /// the official client.
    fn channel_intro(channel: &ChannelModel, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let group = matches!(channel.kind, ChannelKind::Group { .. });
        let direct = channel.kind.is_direct();
        // A direct message opens on the person, as in Mattermost.
        let person = channel.person.as_ref().filter(|_| direct && !group);
        let name = channel.name.to_string();
        let hash = format!("#{name}");
        let (glyph, start) = match channel.kind {
            ChannelKind::Group { .. } => {
                let account = cx
                    .try_global::<crate::channel_settings::NotifyDefaults>()
                    .map(|defaults| defaults.desktop);
                let note = group_notice(channel.muted, channel.notifications.desktop, account);
                let start = format!("{} {note}", t!("chan-intro-group", name = name));
                (LucideIcon::MessageSquare, start.into())
            }
            ChannelKind::Direct { .. } => (
                LucideIcon::MessageSquare,
                t!("chan-intro-direct", name = name),
            ),
            ChannelKind::Private => {
                let start = t!("chan-start-of-private", name = hash.clone());
                (LucideIcon::Lock, start)
            }
            ChannelKind::Public => {
                let start = t!("chan-start-of-public", name = hash.clone());
                (LucideIcon::Hash, start)
            }
        };
        // The channels every team starts with are worded their own way.
        let handle = channel
            .link
            .as_deref()
            .filter(|_| !direct)
            .and_then(|link| link.trim_end_matches('/').rsplit('/').next());
        let start = match handle {
            Some(matty_model::rights::DEFAULT_CHANNEL) => t!("chan-start-of-default", name = hash),
            Some(OFF_TOPIC) => t!("chan-start-of-off-topic", name = hash),
            _ => start,
        };
        let action = |id: &'static str,
                      icon: LucideIcon,
                      label: SharedString,
                      run: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            Button::new(id)
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Sm)
                .aria_label(label.clone())
                .child(style::muted_icon(icon, metrics::ICON_SMALL, &theme))
                .child(label)
                .on_click(cx.listener(move |this, _, window, cx| run(this, window, cx)))
        };
        let favorite = if channel.favorite {
            t!("chan-remove-favorite")
        } else {
            t!("chan-add-favorite")
        };
        let mut actions = vec![action(
            "channel.intro.favorite",
            LucideIcon::Star,
            favorite,
            |this, _, cx| {
                let favorite = this.model().is_some_and(|model| model.favorite);
                cx.emit(ChannelEvent::ToggleFavorite(!favorite));
            },
        )];
        if group || (!direct && channel.rights.members) {
            actions.push(action(
                "channel.intro.add-members",
                LucideIcon::UserPlus,
                t!("chan-add-members"),
                Self::open_add_members,
            ));
        }
        // Anyone in a conversation may set its header.
        if channel.header.is_none() && (direct || channel.rights.edit) {
            actions.push(action(
                "channel.intro.header",
                LucideIcon::Pencil,
                t!("chan-intro-set-header"),
                |this, window, cx| this.edit_channel(ChannelField::Header, window, cx),
            ));
        }
        actions.push(action(
            "channel.intro.notifications",
            LucideIcon::Bell,
            t!("chan-intro-notifications"),
            Self::open_notifications,
        ));
        col(&theme, 2.)
            .px(scaled(&theme, metrics::GUTTER))
            .pt(theme.space(8.))
            .pb(theme.space(4.))
            .when_some(person, |intro, person| {
                intro.child(crate::avatars::with_large_picture(
                    Avatar::new("channel.intro.avatar")
                        .size(AvatarSize::Lg)
                        .w(scaled(&theme, 72.))
                        .h(scaled(&theme, 72.))
                        .initials(person.display_name.clone())
                        .aria_label(person.display_name.clone()),
                    &person.user_id,
                    cx,
                ))
            })
            .child(
                row(&theme, 2.)
                    .text(style::TITLE, theme.colors.foreground, &theme)
                    .when(person.is_none(), |title| {
                        title.child(style::muted_icon(glyph, metrics::ICON, &theme))
                    })
                    .child(channel.name.clone())
                    .children(
                        person
                            .and_then(|person| person.tag)
                            .map(|tag| crate::profile::author_tag(tag, cx)),
                    ),
            )
            .when_some(
                channel.created.clone().filter(|_| !direct),
                |intro, created| intro.child(div().muted(&theme).child(created)),
            )
            .child(
                div()
                    .text(style::UI, theme.colors.muted_foreground, &theme)
                    .child(start),
            )
            .when_some(
                channel.purpose.clone().filter(|_| !direct),
                |intro, purpose| {
                    intro.child(
                        div()
                            .text(style::UI, theme.colors.foreground, &theme)
                            .child(purpose),
                    )
                },
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(theme.space(2.))
                    .pt(theme.space(1.))
                    .children(actions),
            )
    }

    /// Replaces a post the server changed (edit, reaction, pin) in place.
    pub fn update_post(&mut self, post: Post, cx: &mut Context<Self>) {
        let id = post.id.clone();
        let counting = matches!(post.burn, Some(Burn::Revealed { .. }));
        self.mutate_post(&id, |current| *current = post, cx);
        self.refresh_find();
        if counting {
            self.watch_burns(cx);
        }
    }

    /// Leaves a line where each of `ids` was, saying whose message was
    /// deleted, until the channel is opened again (#1683). Nothing of
    /// the message is kept.
    pub fn mark_deleted(&mut self, ids: &[SharedString], cx: &mut Context<Self>) {
        let before = self.row_keys();
        let Some(model) = self.model_if(|_| !ids.is_empty()) else {
            return;
        };
        for at in 0..model.posts.len() {
            if !ids.contains(&model.posts[at].id) {
                continue;
            }
            let post = &mut model.posts[at];
            let author = post.author.to_string();
            post.kind = PostKind::System {
                activity: false,
                change: false,
            };
            post.body = t!("chan-post-deleted", name = author);
            post.reactions.clear();
            post.files.clear();
            post.embeds.clear();
            post.image_sizes.clear();
            post.replies = None;
            post.reply_to = None;
            post.follow_message = None;
            post.priority = None;
            post.burn = None;
            post.edited = false;
            post.mentions_me = false;
            post.own_mentions = Default::default();
            post.saved = false;
            post.pinned = false;
            if let Some(next) = model.posts.get_mut(at + 1) {
                next.continues = false;
            }
        }
        self.respread(&before, cx);
        self.posts_gone(ids, cx);
    }

    /// Takes `ids` out of the transcript, keeping the reader's place. Sync
    /// drops a page at a time from the far end of a long read (#786), so
    /// each run of neighbouring posts goes in one splice: rows above the
    /// viewport leave without moving it.
    pub fn remove_posts(&mut self, ids: &[SharedString], cx: &mut Context<Self>) {
        let Some(model) = self.model.as_ref() else {
            return;
        };
        let gone: std::collections::HashSet<&SharedString> = ids.iter().collect();
        let at: Vec<usize> = model
            .posts
            .iter()
            .enumerate()
            .filter(|(_, post)| gone.contains(&post.id))
            .map(|(at, _)| at)
            .collect();
        if at.is_empty() {
            return;
        }
        // Runs of neighbouring posts, last first, so earlier positions hold.
        let mut runs: Vec<std::ops::Range<usize>> = Vec::new();
        for i in at {
            match runs.last_mut() {
                Some(run) if run.end == i => run.end = i + 1,
                _ => runs.push(i..i + 1),
            }
        }
        for run in runs.into_iter().rev() {
            self.remove_run(run, cx);
        }
        self.posts_gone(ids, cx);
    }

    /// Leaves the edit of a post that went, and draws without them.
    fn posts_gone(&mut self, ids: &[SharedString], cx: &mut Context<Self>) {
        if let Some(editing) = &self.editing
            && ids.contains(&editing.post)
        {
            // It may be back with its page.
            self.keep_edit(cx);
            self.editing = None;
        }
        self.refresh_find();
        self.notify_posts(cx);
    }

    fn remove_run(&mut self, run: std::ops::Range<usize>, cx: &mut Context<Self>) {
        let before = self.row_keys();
        let Some(model) = self.model_mut() else {
            return;
        };
        model.posts.drain(run.clone());
        model.first_unread = model.first_unread.and_then(|first| {
            let first = if first >= run.end {
                first - run.len()
            } else {
                first.min(run.start)
            };
            (first < model.posts.len()).then_some(first)
        });
        let (range, count) = self.respread(&before, cx);
        self.selection = self.selection.and_then(|row| {
            if row < range.start {
                Some(row)
            } else if row >= range.end {
                Some(row + count - range.len())
            } else {
                None
            }
        });
    }

    /// In preview, a couple of posts land in #general a while after it
    /// opens, so the live path and the pill can be seen without a server.
    fn schedule_preview_arrivals(&self, cx: &mut Context<Self>) {
        let Some(id) = self.model.as_ref().map(|model| model.id.clone()) else {
            return;
        };
        let incoming = crate::preview::incoming(&id);
        if incoming.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(12))
                .await;
            this.update(cx, |this, cx| {
                if let Some(model) = this.model().filter(|model| model.id == id) {
                    // Sending or revisiting can schedule the same demo batch again.
                    // Stamped as they arrive, as the server stamps a post.
                    let fresh = incoming
                        .into_iter()
                        .filter(|post| !model.posts.iter().any(|seen| seen.id == post.id))
                        .map(|post| Post {
                            created_ms: now_ms(),
                            ..post
                        })
                        .collect();
                    this.append_posts(fresh, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Sync or the info pane changed the star; the header follows.
    pub fn set_favorite(&mut self, favorite: bool, cx: &mut Context<Self>) {
        if let Some(model) = self.model_mut().filter(|model| model.favorite != favorite) {
            model.favorite = favorite;
            self.rebuild_header_menu(cx);
            cx.notify();
        }
    }

    /// Sync loaded the channel's header, purpose and counts; the scroll
    /// stays where it is.
    /// Someone renamed the open channel: the header and the composer's
    /// placeholder take the new name, and the scroll stays.
    pub fn rename(&mut self, name: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(model) = self.model_mut() {
            model.name = name;
            self.name_composer(window, cx);
            self.notify_posts(cx);
        }
    }

    pub fn set_details(&mut self, details: crate::live::Details, cx: &mut Context<Self>) {
        // Each answer from the server as a channel opens brings the details
        // again, mostly as they are, or with new counts: those show in the
        // header alone, so the messages are not drawn again for them.
        let Some(model) = self.model.as_deref() else {
            return;
        };
        let rows_changed = model.header != details.header
            || model.purpose != details.purpose
            || model.created != details.created
            || model.rights != details.rights
            || model.delete_others != details.delete_others
            || self.apps != details.apps;
        let changed = rows_changed
            || model.members != details.members
            || model.pinned != details.pinned
            || model.files != details.files
            || model.guests != details.guests
            || model.timezones != details.timezones
            || self.bookmarks.read(cx).model() != details.bookmarks.as_ref();
        if !changed {
            return;
        }
        if let Some(model) = self.model_mut() {
            model.header = details.header;
            model.purpose = details.purpose;
            model.created = details.created;
            model.members = details.members;
            model.pinned = details.pinned;
            model.files = details.files;
            // "Ask before I send here" follows guests (#1812).
            let guests_changed = (model.guests > 0) != (details.guests > 0);
            model.guests = details.guests;
            model.timezones = details.timezones;
            let menu_changed = model.rights != details.rights || guests_changed;
            model.rights = details.rights;
            model.delete_others = details.delete_others;
            crate::apps::remember(cx.entity_id(), &details.apps, cx);
            self.apps = details.apps;
            self.bookmarks
                .update(cx, |bar, cx| bar.set_model(details.bookmarks, cx));
            if menu_changed {
                self.rebuild_header_menu(cx);
            }
            if rows_changed {
                self.notify_posts(cx);
            } else {
                cx.notify();
            }
        }
    }

    /// The user's notification preferences for the channel as the server
    /// has them, with its mute.
    pub fn set_notifications(
        &mut self,
        muted: bool,
        notifications: ChannelNotifications,
        cx: &mut Context<Self>,
    ) {
        if let Some(model) =
            self.model_if(|model| (model.muted, model.notifications) != (muted, notifications))
        {
            model.muted = muted;
            model.notifications = notifications;
            self.rebuild_header_menu(cx);
            cx.notify();
        }
    }

    /// The people typing in the channel now, for the line under the
    /// transcript.
    pub fn set_typing(&mut self, names: Vec<SharedString>, cx: &mut Context<Self>) {
        if let Some(model) = self.model_if(|model| model.typing != names) {
            model.typing = names;
            cx.notify();
        }
    }

    /// Profiles for the avatar card and `@` autocomplete, as sync learns
    /// of people.
    pub fn set_profiles(&mut self, profiles: Vec<UserProfile>, cx: &mut Context<Self>) {
        if let Some(model) = self.model_if(|model| model.profiles != profiles) {
            model.profiles = profiles;
            self.index_profiles();
            self.notify_posts(cx);
        }
    }

    fn index_profiles(&mut self) {
        let mut index = HashMap::new();
        for (at, profile) in self
            .model
            .iter()
            .flat_map(|model| model.profiles.iter())
            .enumerate()
        {
            index.insert(profile.user_id.clone(), at);
        }
        self.profile_index = Rc::new(index);
    }

    /// The channel's admins, once its full member list loaded (#208).
    /// The unread channel to offer at the end of this one (#1857); the
    /// window passes it as the sidebar changes.
    pub fn set_next_unread(&mut self, next: Option<NextUnread>, cx: &mut Context<Self>) {
        if self.next_unread != next {
            self.next_unread = next;
            self.remeasure_last(cx);
            self.notify_posts(cx);
        }
    }

    pub fn set_admins(&mut self, admins: Vec<SharedString>, cx: &mut Context<Self>) {
        // Admins come with the full member list alone.
        if let Some(model) = self.model_if(|model| model.admins != admins || !model.members_loaded)
        {
            model.admins = admins;
            model.members_loaded = true;
            self.notify_posts(cx);
        }
    }

    /// Sync or the info pane muted or unmuted the channel.
    pub fn set_muted(&mut self, muted: bool, cx: &mut Context<Self>) {
        if let Some(model) = self.model_mut() {
            model.muted = muted;
            self.rebuild_header_menu(cx);
            cx.notify();
        }
    }

    /// Whether a channel is open, so its composer is there to type in.
    pub fn can_type(&self) -> bool {
        self.model.is_some()
    }

    /// Opens the emoji picker to react to the channel's last message
    /// (Cmd/Ctrl+Shift+\).
    pub fn react_to_last_message(&mut self, cx: &mut Context<Self>) {
        let last = self
            .model
            .as_ref()
            .and_then(|model| model.last_message())
            .map(|post| post.id.clone());
        if let Some(id) = last {
            self.open_picker(Some(id), cx);
        }
    }

    /// Puts a private reply's quote in the composer once its direct
    /// message shows, after anything already drafted there.
    pub(crate) fn take_private_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(model) = self.model.as_ref() else {
            return;
        };
        let mut quote = cx
            .default_global::<ChannelQuote>()
            .0
            .take_if(|(channel, _)| *channel == model.id);
        if quote.is_none()
            && matches!(model.kind, ChannelKind::Direct { .. })
            && let Some(person) = model.person.as_ref()
        {
            quote = cx
                .default_global::<PrivateReply>()
                .0
                .take_if(|(user_id, _)| *user_id == person.user_id);
        }
        if let Some((_, quote)) = quote {
            self.add_quote(&quote, window, cx);
        }
    }

    /// Puts `quote` after anything drafted, apart by a blank line, and
    /// focuses the composer.
    fn add_quote(&mut self, quote: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |composer, cx| {
            let existing = composer.value(cx).to_string();
            let end = existing.len();
            composer.set_selection(end..end, cx);
            let lead = blank_line_after(&existing);
            composer.insert(format!("{lead}{quote}"), window, cx);
            composer.focus(window, cx);
        });
    }

    fn sync_draft_counter(&self, cx: &mut Context<Self>) {
        let (len, words, max) = (self.draft_len, self.draft_words, self.max_post_size());
        self.draft_counter
            .update(cx, |counter, cx| counter.set(len, words, max, cx));
    }

    /// What this view draws around the composer that depends on the
    /// draft: whether it is empty (the key context), whether it can be
    /// sent, whether the counter is shown, whether it exceeds the max length
    /// (Send as file), and the link it previews.
    fn composer_chrome(&self) -> (bool, bool, bool, bool, Option<SharedString>) {
        let max = self.max_post_size();
        (
            self.draft_len == 0,
            self.can_send(),
            DraftCounter::is_shown(self.draft_len, max),
            self.draft_len > max,
            self.link.url().cloned(),
        )
    }

    fn can_send(&self) -> bool {
        self.model.is_some()
            && self.tray.gate(self.draft_len > 0) == SendGate::Now
            && self.draft_len <= self.max_post_size()
    }

    /// Moves a draft too long to send into the tray as `message.txt`
    /// (#1491), leaving the composer empty for a line about it.
    fn draft_to_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).value(cx).to_string();
        if text.trim().is_empty() {
            return;
        }
        let file = crate::attachments::PickedFile::new("message.txt", text.into_bytes());
        // A full tray or a file over the server's limit keeps the draft.
        if self.add_sources([UploadSource::Picked(Arc::new(file))], cx) == 0 {
            return;
        }
        self.composer.update(cx, |composer, cx| {
            let end = composer.value(cx).len();
            composer.set_selection(0..end, cx);
            composer.insert("", window, cx);
            composer.focus(window, cx);
        });
    }

    /// Opens the lightbox on the selected post's first image, from Enter
    /// (#152). Returns whether the post has one.
    fn open_selected_images(
        &mut self,
        post: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(post) = self.shown_post(&post).cloned() else {
            return false;
        };
        let (items, images) = self.lightbox_images(&post, cx);
        let any = !images.is_empty();
        self.show_images(items, images, 0, window, cx);
        any
    }

    #[cfg(test)]
    pub(crate) fn composer_for_tests(&self) -> &Entity<ComposerState> {
        &self.composer
    }

    /// While recent times show as "5 min" (#1805), redraws every
    /// half minute so they count on.
    fn watch_relative_times(&mut self, cx: &mut Context<Self>) {
        let on = crate::settings::get(cx).relative_times;
        if !on {
            self.relative_tick = None;
            return;
        }
        if self.relative_tick.is_some() {
            return;
        }
        self.relative_tick = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(30))
                    .await;
                if this.update(cx, |this, cx| this.notify_posts(cx)).is_err() {
                    break;
                }
            }
        }));
    }

    /// Changes this channel's own entry in the settings, then says `notice`,
    /// if any.
    fn change_here(
        &mut self,
        notice: Option<SharedString>,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Settings, &str),
    ) {
        let Some(model) = self.model.clone() else {
            return;
        };
        crate::settings::change(cx, |settings| change(settings, &model.id));
        self.rebuild_header_menu(cx);
        if let Some(notice) = notice {
            cx.emit(PostEvent::Notice(notice).into());
        }
    }

    /// What `of` says of this channel in the settings; no without one.
    fn set_here(&self, cx: &App, of: impl Fn(&Settings, &str) -> bool) -> bool {
        self.model
            .as_ref()
            .is_some_and(|model| of(crate::settings::get(cx), &model.id))
    }

    /// How messages show in this channel (#1804).
    fn set_display_here(&mut self, display: Option<MessageDisplay>, cx: &mut Context<Self>) {
        self.change_here(None, cx, |settings, id| {
            settings.set_display_in(id, display)
        });
        self.notify_posts(cx);
    }

    /// Where this channel opens when unread (#1773).
    fn set_opens_at(&mut self, newest: Option<bool>, cx: &mut Context<Self>) {
        self.change_here(None, cx, |settings, id| settings.set_opens_at(id, newest));
    }

    /// "Collapse previews here" (#1718): this channel's link previews
    /// start collapsed, or follow the account's default again. The
    /// settings change remeasures every row.
    fn toggle_previews_here(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.change_here(None, cx, |settings, id| {
            toggle_listed(&mut settings.previews_collapsed_in, id)
        });
        self.notify_posts(cx);
    }

    /// Opens the folded run starting at post `first` (#1724).
    fn unfold(&mut self, first: SharedString, cx: &mut Context<Self>) {
        if self.unfolded.insert(first) {
            self.reshape(cx);
        }
    }

    /// Makes the rows again for the posts as they are now, less what is
    /// hidden and folded. The list keeps the rows around the ones that
    /// changed: which of the rows `before` went, and how many took their
    /// place.
    fn respread(
        &mut self,
        before: &[RowKey],
        cx: &mut Context<Self>,
    ) -> (std::ops::Range<usize>, usize) {
        self.rows = self.shaped_rows(cx);
        self.refresh_mention_hops();
        let after = self.row_keys();
        let (range, count) = changed_rows(before, &after);
        self.list.update(cx, |list, cx| {
            if !list.splice(range.clone(), count, cx) {
                list.reset(after.len(), cx);
            }
        });
        (range, count)
    }

    /// The open channel's rows, less what is hidden, runs of bot posts
    /// folded.
    fn shaped_rows(&self, cx: &App) -> Rc<Vec<Row>> {
        let mut rows = Vec::new();
        if let Some(model) = &self.model {
            rows = model.rows();
            shape(
                &mut rows,
                &model.posts,
                self.hidden(cx),
                self.fold_bots,
                &self.unfolded,
            );
        }
        Rc::new(rows)
    }

    fn row_keys(&self) -> Vec<RowKey> {
        self.model
            .as_ref()
            .map(|model| model.row_keys(&self.rows))
            .unwrap_or_default()
    }

    /// Lays the posts out again after what is hidden or folded changed,
    /// keeping the rows around.
    fn reshape(&mut self, cx: &mut Context<Self>) {
        if self.model.is_none() {
            return;
        }
        let (range, count) = self.respread(&self.row_keys(), cx);
        // The post after a fold joins its group again.
        let after = range.start + count;
        let end = (after + 1).min(self.rows.len());
        self.list
            .update(cx, |list, cx| list.remeasure_items(after..end, cx));
        self.selection = None;
        self.notify_posts(cx);
    }

    /// What the user hid in this channel (#1678, #1722, #1758).
    fn hidden(&self, cx: &App) -> Hidden {
        let hides = |list: fn(&Settings) -> &Vec<String>| {
            self.set_here(cx, |settings, id| listed(list(settings), id))
        };
        Hidden {
            integrations: hides(|settings| &settings.integrations_hidden),
            activity: hides(|settings| &settings.activity_hidden),
            changes: hides(|settings| &settings.changes_hidden),
        }
    }

    /// "Hide header and purpose changes here" (#1758), as with join and
    /// leave messages.
    fn toggle_changes(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_hidden(|settings| &mut settings.changes_hidden, cx);
    }

    /// "Hide bot and integration posts here" (#1678): takes them out of
    /// the transcript, or puts them back, keeping the rows around.
    fn toggle_integrations(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_hidden(|settings| &mut settings.integrations_hidden, cx);
    }

    /// "Hide join and leave messages here" (#1722), as with integrations.
    fn toggle_activity(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_hidden(|settings| &mut settings.activity_hidden, cx);
    }

    /// Adds this channel to the list `list` picks out of the settings, or
    /// takes it out, then rebuilds the rows with what is hidden now.
    fn toggle_hidden(
        &mut self,
        list: impl Fn(&mut Settings) -> &mut Vec<String>,
        cx: &mut Context<Self>,
    ) {
        self.change_here(None, cx, |settings, id| toggle_listed(list(settings), id));
        self.reshape(cx);
    }

    /// "Tell me about the next message here" (#1768): on or off for this
    /// channel, until that message comes.
    fn remind_about(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(model) = self.model.as_ref() {
            cx.emit(ChannelEvent::RemindAbout(
                model.id.clone(),
                model.name.clone(),
            ));
        }
    }

    fn toggle_notify_only(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(model) = &self.model {
            cx.emit(ChannelEvent::NotifyOnly(
                model.id.clone(),
                model.name.clone(),
            ));
        }
    }

    fn toggle_next_message(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.model.as_ref().map(|model| model.id.clone()) else {
            return;
        };
        let mut watched = cx
            .try_global::<NextMessage>()
            .map(|next| next.0.clone())
            .unwrap_or_default();
        let on = !watched.remove(&id);
        if on {
            watched.insert(id);
        }
        cx.set_global(NextMessage(watched));
        self.rebuild_header_menu(cx);
        cx.emit(
            PostEvent::Notice(if on {
                t!("chan-next-message-on")
            } else {
                t!("chan-next-message-off")
            })
            .into(),
        );
    }

    /// "Tell me when someone joins" (#2036): someone else joining or
    /// being added notifies, whatever the channel's settings. On this
    /// computer.
    fn toggle_join_watch(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let watch = !self.set_here(cx, Settings::watches_joins);
        let notice = if watch {
            t!("chan-join-watch-on")
        } else {
            t!("chan-join-watch-off")
        };
        self.change_here(Some(notice), cx, |settings, id| {
            settings.set_join_watch(id, watch)
        });
    }

    /// "Tell me when the header changes" (#2032): a header change by
    /// someone else notifies, whatever the channel's settings. On this
    /// computer.
    fn toggle_header_watch(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let watch = !self.set_here(cx, Settings::watches_header);
        let notice = if watch {
            t!("chan-header-watch-on")
        } else {
            t!("chan-header-watch-off")
        };
        self.change_here(Some(notice), cx, |settings, id| {
            settings.set_header_watch(id, watch)
        });
    }

    /// "Keep unread until I mark it read" (#1852): opening the channel
    /// leaves its unread messages and New messages line, as for a queue
    /// of requests; Mark as read clears it. On this computer.
    fn toggle_keep_unread(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let keep = !self.set_here(cx, Settings::keeps_unread);
        let notice = if keep {
            t!("chan-keep-unread-on")
        } else {
            t!("chan-keep-unread-off")
        };
        self.change_here(Some(notice), cx, |settings, id| {
            settings.set_keep_unread(id, keep)
        });
    }

    /// "Ask before I send here" (#1669): turns the question on or off
    /// for this channel, on this computer.
    fn toggle_guard(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let guard = self.guard_question(cx).is_none();
        let notice = if guard {
            t!("chan-guard-on")
        } else {
            t!("chan-guard-off")
        };
        self.change_here(Some(notice), cx, |settings, id| {
            settings.guard_channel(id, guard)
        });
    }

    /// The preview's stand-in for sync taking a send
    /// ([`crate::preview::send_confirms_after`]): the server's copy, under
    /// its own id, replaces the composer's row as sync's patch does.
    fn confirm_in_preview(&mut self, id: SharedString, cx: &mut Context<Self>) {
        let Some(model) = self.model.as_ref() else {
            return;
        };
        let Some(at) = model.posts.iter().position(|post| post.id == id) else {
            return;
        };
        let post = model.posts[at].clone();
        let sent = Post {
            id: format!("{id}-sent").into(),
            status: PostStatus::Sent,
            // Grouped as the transcript groups the server's posts.
            continues: outgoing_stamp(&model.posts[..at], post.created_ms).3,
            ..post
        };
        self.remove_posts(&[id], cx);
        self.append_posts(vec![sent], cx);
    }

    /// Whether the window shows this channel to the user, as it decides
    /// before marking the channel read: on screen, uncovered and, in split
    /// view, focused. A post arriving while it doesn't isn't seen.
    pub fn set_in_view(&mut self, in_view: bool) {
        self.in_view = in_view;
    }

    pub fn in_view(&self) -> bool {
        self.in_view
    }

    /// Takes the server's matches for `term` and, while the composer still
    /// asks for it, shows them after the channel's own people.
    pub fn set_suggested(
        &mut self,
        term: String,
        people: Vec<UserProfile>,
        cx: &mut Context<Self>,
    ) {
        self.learn_handles(&people);
        if self.people.answer(&term, people) {
            let suggestions = self.suggestions('@', &term, cx);
            self.composer
                .update(cx, |composer, cx| composer.set_suggestions(suggestions, cx));
        }
    }

    /// Forwards the picked messages that can be forwarded (#1783).
    fn forward_picked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(picked), Some(model)) = (self.picking.as_ref(), self.model.as_ref()) else {
            return;
        };
        let ids: Vec<SharedString> = model
            .posts
            .iter()
            .filter(|post| {
                picked.contains(&post.id) && post.status == PostStatus::Sent && !post.is_system()
            })
            .map(|post| post.id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        self.stop_picking(window, cx);
        cx.emit(ChannelEvent::ForwardMany(ids));
    }

    /// Copy new messages (#1637): every loaded message under the New
    /// messages line as Markdown, each "Ada [12:24]: text", with day lines
    /// when it spans days. Says when newer ones aren't loaded yet.
    fn copy_new(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(model) = self.model.as_ref() else {
            return;
        };
        let posts: Vec<Post> = model
            .first_unread
            .and_then(|first| model.posts.get(first..))
            .unwrap_or_default()
            .iter()
            .filter(|post| {
                copies(post)
                    && crate::hidden_users::folds(&post.author_id, &post.id, &post.body, cx)
                        .is_none()
            })
            .cloned()
            .collect();
        let Some((first, rest)) = posts.split_first() else {
            cx.emit(PostEvent::Notice(t!("chan-copy-new-none")).into());
            return;
        };
        let text = thread_text(first, rest, 0, true, cx);
        let count = posts.len();
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
        let notice = if self.history.at_end {
            t!("chan-copied-new", count = count)
        } else {
            t!("chan-copied-new-partial", count = count)
        };
        cx.emit(PostEvent::Notice(notice).into());
    }

    fn toggle_save(&mut self, id: SharedString, cx: &mut Context<Self>) {
        let saved = self.shown_post(&id).is_some_and(|post| post.saved);
        if self.refused_offline(
            if saved {
                "unsave message" // i18n-ignore: an offline key
            } else {
                "save message" // i18n-ignore: an offline key
            },
            cx,
        ) {
            return;
        }
        if self.mutate_post(&id, |post| post.saved = !post.saved, cx) {
            cx.emit(ChannelEvent::ToggleSave(id));
        }
    }

    fn toggle_pin(&mut self, id: SharedString, cx: &mut Context<Self>) {
        let pinned = self.shown_post(&id).is_some_and(|post| post.pinned);
        if self.refused_offline(
            if pinned {
                "unpin message" // i18n-ignore: an offline key
            } else {
                "pin message" // i18n-ignore: an offline key
            },
            cx,
        ) {
            return;
        }
        if self.mutate_post(&id, |post| post.pinned = !pinned, cx) {
            if let Some(channel) = self.model_mut() {
                channel.pinned = if pinned {
                    channel.pinned.saturating_sub(1)
                } else {
                    channel.pinned + 1
                };
            }
            cx.emit(ChannelEvent::TogglePin(id));
        }
    }

    /// Sends the composer's message here and, once its checks pass, to
    /// `channel` too (#1737).
    pub fn send_also(
        &mut self,
        channel: SharedString,
        name: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.also_next = Some((channel, name));
        let text = self.composer.read(cx).value(cx);
        self.send(text, window, cx);
        self.also_next = None;
    }

    /// Opens `id`'s menu at `at`, built from the post as it is now.
    fn open_post_menu(
        &mut self,
        id: &str,
        at: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(post) = self.shown_post(id).cloned() {
            post_menu::open(self, &post, Vec::new(), false, at, window, cx);
        }
    }

    /// "Delete message?" with the action named in the button (PLAN §4.5).
    fn delete_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let channel: SharedString = match self.model.as_ref() {
            Some(channel) if channel.kind.is_direct() => t!("chan-this-conversation"),
            Some(channel) => format!("#{}", channel.name).into(),
            None => t!("chan-the-channel"),
        };
        let confirm = match self.deleting.as_ref() {
            Some(id) => {
                let post = self.shown_post(id);
                let replies = post.and_then(|post| post.replies.as_ref());
                let replies = replies.map_or(0, |replies| replies.count);
                // A post the server never got is discarded, not deleted (#195).
                let unsent = post.is_some_and(|post| post.status != PostStatus::Sent);
                delete_confirm("post.delete", post, unsent, &channel, replies, cx)
            }
            None => delete_many_confirm(self.deleting_picked.len(), &channel, cx),
        };
        confirm.ask(&self.delete, window, cx, |this, window, cx| {
            if let Some(id) = this.deleting.take() {
                this.discard_post(id, window, cx);
                return;
            }
            this.stop_picking(window, cx);
            for id in std::mem::take(&mut this.deleting_picked) {
                this.discard_post(id, window, cx);
            }
        })
    }

    /// Takes the sidebar's categories for the name menu's Move to.
    pub fn set_categories(&mut self, categories: Vec<MoveTarget>, cx: &mut Context<Self>) {
        if self.categories != categories {
            self.categories = categories;
            self.rebuild_header_menu(cx);
        }
    }

    /// The keyboard-selected message's menu, for the command palette,
    /// under its own heading.
    pub fn selected_commands(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(SharedString, Vec<ChannelCommand>)> {
        // Words picked for an earlier menu are not this message's quote.
        self.menu_selection.clear();
        let Some(Row::Post(index)) = self.selection.and_then(|row| self.rows.get(row).cloned())
        else {
            return None;
        };
        let post = self.model.as_ref()?.posts.get(index)?.clone();
        let place = self.menu_place(&post, cx);
        let view = cx.entity().downgrade();
        let commands = post_menu::commands(&view, &post, &place, cx);
        Some((t!("palette-group-message"), commands))
    }

    /// What the channel name menu offers now, for the command palette,
    /// under a heading naming what kind of place this is.
    pub fn commands(&mut self, cx: &mut Context<Self>) -> (SharedString, Vec<ChannelCommand>) {
        let channel = self
            .model
            .as_ref()
            .is_none_or(|model| !model.kind.is_direct());
        let group = if channel {
            t!("palette-group-channel")
        } else {
            t!("palette-group-conversation")
        };
        let mut commands = self.commands.clone();
        // The channel's latest meeting link, one command away (#1706).
        let meeting = self.model.as_ref().and_then(|model| {
            model
                .posts
                .iter()
                .rev()
                .filter(|post| post.status == PostStatus::Sent && post.burn.is_none())
                .find_map(|post| crate::meetings::in_message(&post.body))
        });
        if let Some((provider, url)) = meeting {
            let view = cx.weak_entity();
            commands.insert(
                0,
                ChannelCommand {
                    id: "channel.join-meeting".into(),
                    label: t!("meeting-join-here", provider = provider.name()),
                    run: Rc::new(move |_, cx| {
                        let url = url.clone();
                        view.update(cx, |_, cx| cx.emit(PostEvent::OpenLink(url).into()))
                            .ok();
                    }),
                },
            );
        }
        // The header's Apps menu, which is not the name's.
        commands.extend(menu_commands::record(|| {
            crate::apps::header_items(&self.apps, &cx.weak_entity())
        }));
        // Each saved reply, found by typing its name (#2033).
        if let Some(model) = self.model.as_ref() {
            let place = self.reply_place();
            for (slot, title, text) in crate::saved_replies::palette(&model.id, cx) {
                let (composer, place) = (self.composer.downgrade(), place.clone());
                commands.push(ChannelCommand {
                    id: format!("channel.saved-reply.{slot}").into(),
                    label: t!("palette-saved-reply", name = title.to_string()),
                    run: Rc::new(move |window, cx| {
                        let text = crate::saved_replies::filled(&text, &place, cx);
                        composer
                            .update(cx, |composer, cx| {
                                composer.insert(&text, window, cx);
                                composer.focus(window, cx);
                            })
                            .ok();
                    }),
                });
            }
        }
        // Lines on the clipboard can go in as a list (#1726).
        let lines = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .map_or(0, |text| {
                text.lines().filter(|line| !line.trim().is_empty()).count()
            });
        if lines > 1 {
            let composer = self.composer.downgrade();
            commands.push(ChannelCommand {
                id: "channel.paste-list".into(),
                label: t!("chan-paste-list", count = lines),
                run: Rc::new(move |window, cx| {
                    if let Some(composer) = composer.upgrade() {
                        composer.update(cx, |composer, cx| composer.focus(window, cx));
                        format_bar::paste_list(&composer, window, cx);
                    }
                }),
            });
        }
        (group, commands)
    }

    /// Move to: the categories the channel may join, then a new one, as
    /// the sidebar row's menu offers them.
    fn move_to_menu(&self, model: &ChannelModel, cx: &mut Context<Self>) -> Option<MenuItem> {
        let view = cx.weak_entity();
        let menu = t!("sidebar-move-to");
        let emit = |id: String, label: SharedString, event: ChannelEvent| {
            let view = view.clone();
            menu_commands::act_in(&menu, id, label, move |_, _, cx| {
                view.update(cx, |_, cx| cx.emit(event.clone())).ok();
            })
        };
        if self.categories.is_empty() {
            return None;
        }
        let mut items: Vec<MenuItem> = self
            .categories
            .iter()
            .filter(|target| {
                target.kind.takes(model.kind.is_direct()) && !target.channels.contains(&model.id)
            })
            .map(|target| {
                emit(
                    format!("channel.menu.move.{}", target.id),
                    target.name.clone(),
                    ChannelEvent::MoveToCategory(target.id.clone()),
                )
            })
            .collect();
        if !items.is_empty() {
            items.push(MenuItem::separator());
        }
        items.push(emit(
            "channel.menu.move.new".into(),
            t!("sidebar-new-category"),
            ChannelEvent::NewCategory,
        ));
        Some(MenuItem::submenu("channel.menu.move", menu, items).icon(LucideIcon::FolderInput))
    }

    /// The user's own links for this channel (#1685): each opens; a
    /// submenu takes one off.
    fn my_links_menu(&self, view: &gpui_kit::WeakEntity<Self>, cx: &App) -> Option<MenuItem> {
        let channel = self.model.as_ref()?.id.to_string();
        let links = crate::user_notes::my_links(&channel, cx);
        if links.is_empty() {
            return None;
        }
        let (menu, remove) = (t!("chan-my-links"), t!("chan-my-links-remove"));
        let mut items: Vec<MenuItem> = links
            .iter()
            .enumerate()
            .map(|(at, (label, url))| {
                let url = SharedString::from(url.clone());
                let weak = view.clone();
                let host = crate::remote_images::host(&url);
                menu_commands::act_in(
                    &menu,
                    format!("channel.menu.my-links.{at}"),
                    SharedString::from(label.clone()),
                    move |_, _, cx| {
                        let url = url.clone();
                        weak.update(cx, |_, cx| cx.emit(PostEvent::OpenLink(url).into()))
                            .ok();
                    },
                )
                .icon(LucideIcon::Link)
                .description(host)
            })
            .collect();
        items.push(MenuItem::separator());
        items.push(
            MenuItem::submenu(
                "channel.menu.my-links.remove",
                remove.clone(),
                links
                    .iter()
                    .enumerate()
                    .map(|(at, (label, url))| {
                        let (channel, url) = (channel.clone(), url.clone());
                        menu_commands::act_in(
                            &remove,
                            format!("channel.menu.my-links.remove.{at}"),
                            SharedString::from(label.clone()),
                            move |_, _, cx| crate::user_notes::remove_link(&channel, &url, cx),
                        )
                        .destructive()
                    })
                    .collect::<Vec<_>>(),
            )
            .icon(LucideIcon::Trash2),
        );
        Some(MenuItem::submenu("channel.menu.my-links", menu, items))
    }

    /// An item of the name's menu that runs `run` on this view, with its icon.
    fn header_item(
        view: &gpui_kit::WeakEntity<Self>,
        name: &str,
        label: SharedString,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> MenuItem {
        let id = format!("channel.menu.{name}");
        let icon = header_menu_icon(&id);
        let view = view.clone();
        let item = menu_commands::act(id, label, move |_, window, cx| {
            view.update(cx, |this, cx| run(this, window, cx)).ok();
        });
        match icon {
            Some(icon) => item.icon(icon),
            None => item,
        }
    }

    /// A submenu of the name's menu that sets one of `choices` with `set`,
    /// `chosen` ticked.
    fn choice_menu<T: Copy + PartialEq + 'static, const N: usize>(
        view: &gpui_kit::WeakEntity<Self>,
        name: &str,
        label: SharedString,
        chosen: T,
        choices: [(&str, T, SharedString); N],
        set: fn(&mut Self, T, &mut Context<Self>),
    ) -> MenuItem {
        let items = choices.map(|(choice, value, item)| {
            let view = view.clone();
            let id = format!("channel.menu.{name}.{choice}");
            menu_commands::act_in(&label, id, item, move |_, _, cx| {
                view.update(cx, |this, cx| set(this, value, cx)).ok();
            })
            .checked(value == chosen)
        });
        MenuItem::submenu(id!("channel.menu.{name}"), label, items)
    }

    /// "Mute …", for a while or until unmuted, or "Unmute …" with when it
    /// ends.
    fn mute_item(
        view: &gpui_kit::WeakEntity<Self>,
        model: Option<&ChannelModel>,
        is_channel: bool,
        cx: &App,
    ) -> MenuItem {
        use crate::timed_mute::{MuteFor, ends, until_label};
        if model.is_some_and(|model| model.muted) {
            let label = if is_channel {
                t!("chan-menu-unmute-channel")
            } else {
                t!("chan-menu-unmute-conversation")
            };
            let unmute = Self::header_item(view, "mute", label, |_, _, cx| {
                cx.emit(ChannelEvent::SetMuted(false))
            });
            let until = model
                .and_then(|model| ends(&model.id, cx))
                .and_then(|end| until_label(end, &crate::clock::now(), ClockFormat::current(cx)));
            return match until {
                Some(until) => unmute.description(until),
                None => unmute,
            };
        }
        let menu = if is_channel {
            t!("chan-menu-mute-channel")
        } else {
            t!("chan-menu-mute-conversation")
        };
        let items = MuteFor::ALL.map(|choice| {
            let view = view.clone();
            let id = choice.id("channel.menu.mute");
            menu_commands::act_in(&menu, id, choice.label(), move |_, _, cx| {
                view.update(cx, |_, cx| cx.emit(ChannelEvent::MuteFor(choice)))
                    .ok();
            })
        });
        MenuItem::submenu("channel.menu.mute", menu, items).icon(LucideIcon::BellOff)
    }

    /// Rebuilds the channel name's menu, and with it what the palette
    /// offers: conversations with people cannot be renamed or left.
    pub(crate) fn rebuild_header_menu(&mut self, cx: &mut Context<Self>) {
        use ChannelEvent as Ask;
        let view = cx.weak_entity();
        let shared = self.model.clone();
        let model = shared.as_deref();
        // The palette runs what the menu offers.
        let recording = menu_commands::Recording::start();
        let run = |name: &str,
                   label: SharedString,
                   run: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            Self::header_item(&view, name, label, run)
        };
        let emit = |name: &str, label: SharedString, event: ChannelEvent| {
            Self::header_item(&view, name, label, move |_, _, cx| cx.emit(event.clone()))
        };
        // Named for what a click does while it is on, and while it is off.
        let toggle = |name: &str,
                      on: bool,
                      [when_on, when_off]: [SharedString; 2],
                      act: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            run(name, if on { when_on } else { when_off }, act)
        };
        let is_channel = model.is_some_and(|m| !m.kind.is_direct());
        let group = model.is_some_and(|m| matches!(m.kind, ChannelKind::Group { .. }));
        let rights = model.map(|m| m.rights).unwrap_or_default();
        let favorite = model.is_some_and(|m| m.favorite);
        // The official client's first block: info, favorite, mute,
        // notifications, link.
        let star = if favorite {
            t!("chan-remove-favorite")
        } else {
            t!("chan-add-favorite")
        };
        let mut items = vec![
            emit("info", t!("chan-info"), Ask::OpenInfo),
            emit("favorite", star, Ask::ToggleFavorite(!favorite)),
            Self::mute_item(&view, model, is_channel, cx),
            run(
                "notifications",
                t!("chan-menu-notifications"),
                Self::open_notifications,
            ),
            emit("copy-link", t!("chan-copy-link"), Ask::CopyChannelLink),
            MenuItem::separator(),
        ];
        // Finding things here, under one item, to keep the menu as short
        // as Mattermost's.
        let links = if is_channel {
            t!("chan-links-channel")
        } else {
            t!("chan-links-conversation")
        };
        let mut find = vec![
            run("jump-date", t!("chan-jump-date"), Self::open_jump_date),
            run("links", links, Self::open_links),
        ];
        find.extend(self.my_links_menu(&view, cx));
        // While there is a New messages line (#1637).
        if model.is_some_and(|model| model.first_unread.is_some()) {
            find.push(run("copy-new", t!("chan-copy-new"), Self::copy_new));
        }
        // A group message has no name for `in:` to take.
        if model.is_some() && !group {
            let search = if is_channel {
                t!("chan-search-here-channel")
            } else {
                t!("chan-search-here-conversation")
            };
            let (mine, mentions) = (t!("chan-search-mine-here"), t!("chan-search-mentions-here"));
            find.extend([
                emit("search-here", search, Ask::SearchHere),
                emit("search-mine-here", mine, Ask::SearchMineHere),
                emit("search-mentions-here", mentions, Ask::SearchMentionsHere),
                emit("threads-here", t!("chan-threads-here"), Ask::ThreadsHere),
                emit("saved-here", t!("chan-saved-here"), Ask::SavedHere),
            ]);
        }
        items.push(
            MenuItem::submenu("channel.menu.find", t!("chan-menu-find"), find)
                .icon(LucideIcon::Search),
        );
        items.extend(model.and_then(|model| self.move_to_menu(model, cx)));
        let settings = crate::settings::get(cx);
        let hidden = self.hidden(cx);
        let alerts = [
            toggle(
                "next-message",
                model.is_some_and(|model| watching_next(&model.id, cx)),
                [
                    t!("chan-menu-next-message-off"),
                    t!("chan-menu-next-message"),
                ],
                Self::toggle_next_message,
            ),
            toggle(
                "header-watch",
                self.set_here(cx, Settings::watches_header),
                [
                    t!("chan-menu-header-watch-off"),
                    t!("chan-menu-header-watch"),
                ],
                Self::toggle_header_watch,
            ),
            toggle(
                "join-watch",
                self.set_here(cx, Settings::watches_joins),
                [t!("chan-menu-join-watch-off"), t!("chan-menu-join-watch")],
                Self::toggle_join_watch,
            ),
            toggle(
                "notify-only",
                model.is_some_and(|model| notifies_alone(&model.id, cx)),
                [t!("chan-menu-notify-only-off"), t!("chan-menu-notify-only")],
                Self::toggle_notify_only,
            ),
            run("remind", t!("chan-menu-remind"), Self::remind_about),
            toggle(
                "keep-unread",
                self.set_here(cx, Settings::keeps_unread),
                [
                    t!("chan-menu-keep-unread-off"),
                    t!("chan-menu-keep-unread-on"),
                ],
                Self::toggle_keep_unread,
            ),
            toggle(
                "guard",
                self.guard_question(cx).is_some(),
                [t!("chan-menu-guard-off"), t!("chan-menu-guard-on")],
                Self::toggle_guard,
            ),
        ];
        // How this conversation looks, then what it tells the user.
        let mut shown = vec![
            Self::choice_menu(
                &view,
                "opens-at",
                t!("chan-menu-opens-at"),
                model.and_then(|model| settings.opens_at_newest(&model.id)),
                [
                    ("default", None, t!("chan-opens-at-default")),
                    ("left-off", Some(false), t!("chan-opens-at-left-off")),
                    ("newest", Some(true), t!("chan-opens-at-newest")),
                ],
                Self::set_opens_at,
            )
            .icon(LucideIcon::ArrowDownToLine),
            Self::choice_menu(
                &view,
                "display",
                t!("chan-menu-display"),
                model.and_then(|model| settings.display_in(&model.id)),
                [
                    ("default", None, t!("chan-display-default")),
                    (
                        "standard",
                        Some(MessageDisplay::Standard),
                        t!("chan-display-standard"),
                    ),
                    (
                        "compact",
                        Some(MessageDisplay::Compact),
                        t!("chan-display-compact"),
                    ),
                ],
                Self::set_display_here,
            )
            .icon(LucideIcon::MessageSquareText),
            toggle(
                "collapse-previews",
                self.set_here(cx, |settings, id| {
                    listed(&settings.previews_collapsed_in, id)
                }),
                [
                    t!("chan-menu-previews-expand"),
                    t!("chan-menu-previews-collapse"),
                ],
                Self::toggle_previews_here,
            ),
            toggle(
                "integrations",
                hidden.integrations,
                [
                    t!(
                        "chan-menu-integrations-show",
                        count = self
                            .posts()
                            .filter(|post| hides_as_integration(post))
                            .count()
                    ),
                    t!("chan-menu-integrations-hide"),
                ],
                Self::toggle_integrations,
            ),
        ];
        // Only while the account shows them at all (#1722).
        if settings.join_leave {
            shown.push(toggle(
                "activity",
                hidden.activity,
                [t!("chan-menu-activity-show"), t!("chan-menu-activity-hide")],
                Self::toggle_activity,
            ));
        }
        if is_channel {
            shown.push(toggle(
                "changes",
                hidden.changes,
                [t!("chan-menu-changes-show"), t!("chan-menu-changes-hide")],
                Self::toggle_changes,
            ));
        }
        shown.push(MenuItem::separator());
        shown.extend(alerts);
        items.push(
            MenuItem::submenu("channel.menu.view", t!("chan-menu-view"), shown)
                .icon(LucideIcon::Eye),
        );
        items.push(MenuItem::separator());
        let header = || {
            run("header", t!("chan-menu-header"), |this, window, cx| {
                this.edit_channel(ChannelField::Header, window, cx)
            })
        };
        // Anyone in a conversation may set its header, and Mattermost offers
        // it here.
        if !is_channel {
            items.push(header());
        }
        if group || is_channel && rights.members {
            let label = t!("chan-menu-add-members");
            items.push(run("add-members", label, Self::open_add_members));
        }
        if model.is_some() && !is_channel {
            let label = if group {
                t!("chan-menu-close-group")
            } else {
                t!("chan-menu-close-direct")
            };
            items.push(emit("close", label, Ask::Close));
        }
        if is_channel && rights.leave {
            let leave = run("leave", t!("chan-menu-leave"), |this, window, cx| {
                this.leave.open(window, cx)
            });
            items.push(leave.destructive());
        }
        // Changing the channel itself is Channel info's; the palette finds
        // each of these too.
        if is_channel && rights.edit {
            header();
            run("purpose", t!("chan-menu-purpose"), |this, window, cx| {
                this.edit_channel(ChannelField::Purpose, window, cx)
            });
            run("rename", t!("chan-menu-rename"), |this, window, cx| {
                this.edit_channel(ChannelField::Name, window, cx)
            });
        }
        if is_channel && (rights.members || rights.roles) {
            let label = t!("chan-menu-manage-members");
            emit("manage-members", label, Ask::ManageMembers);
        }
        for task in model.map(ChannelTask::of).unwrap_or_default() {
            Self::header_item(
                &view,
                task.menu_name(),
                task.label(model),
                move |this, window, cx| this.run_task(task, window, cx),
            );
        }
        self.commands = recording.finish();
        self.header_menu
            .update(cx, |menu, cx| menu.set_items(items, cx));
    }

    /// Starts one of Channel info's tasks here, where its dialog is.
    pub fn run_task(&mut self, task: ChannelTask, window: &mut Window, cx: &mut Context<Self>) {
        let offered = self
            .model
            .as_ref()
            .is_some_and(|model| ChannelTask::of(model).contains(&task));
        if !offered {
            return;
        }
        match task {
            ChannelTask::Banner => self.edit_banner(window, cx),
            ChannelTask::CreateLike => cx.emit(ChannelEvent::CreateLike),
            ChannelTask::Convert => self.convert.open(window, cx),
            ChannelTask::ConvertGroup => self.edit_channel(ChannelField::ConvertGroup, window, cx),
            ChannelTask::Archive => self.archive.open(window, cx),
        }
    }

    pub fn edit_channel(
        &mut self,
        field: ChannelField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(model) = self.model.as_ref() else {
            return;
        };
        // Conversations' headers are anyone's; a channel's need the right.
        let is_channel = !model.kind.is_direct();
        if is_channel && !model.rights.edit {
            return;
        }
        let current = match field {
            ChannelField::Name => model.name.to_string(),
            ChannelField::Header => model.header.clone().unwrap_or_default().to_string(),
            ChannelField::Purpose => model.purpose.clone().unwrap_or_default().to_string(),
            ChannelField::ConvertGroup => String::new(),
        };
        let link = (field == ChannelField::Name)
            .then(|| model.link.clone())
            .flatten();
        self.edit.update(cx, |edit, cx| {
            edit.open(field, &current, window, cx);
            if let Some(link) = link {
                edit.set_link(&link, window, cx);
            }
        });
        if field == ChannelField::ConvertGroup {
            cx.emit(ChannelEvent::FindCommonTeams);
        }
    }

    /// Opens Add members for channel `id` now, or once it has loaded.
    pub fn add_members_to(
        &mut self,
        id: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.model.as_ref().is_some_and(|model| model.id == id) {
            self.add_members_for = None;
            self.open_add_members(window, cx);
        } else {
            self.add_members_for = Some(id);
        }
    }

    /// Opens Add members. Connected, it lists who the server says is not
    /// in the channel yet; the preview offers its people.
    pub fn open_add_members(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(model) = self.model.as_ref() else {
            return;
        };
        let others: Vec<UserProfile> = model
            .profiles
            .iter()
            .filter(|profile| !profile.own)
            .cloned()
            .collect();
        if matches!(model.kind, ChannelKind::Group { .. }) {
            cx.emit(ChannelEvent::ExtendGroup(others));
            return;
        }
        let name = model.name.clone();
        let group_synced = model.rights.group_synced;
        let asks = !crate::preview::enabled();
        let (people, members) = if asks {
            (None, others)
        } else {
            (Some(others), Vec::new())
        };
        self.add_members.update(cx, |view, cx| {
            view.open(name, people, window, cx);
            view.set_members(members, cx);
            view.set_group_synced(group_synced, cx);
        });
        if asks {
            cx.emit(ChannelEvent::FindNonMembers);
        }
    }

    /// The teams Convert to private channel offers, as (id, name).
    pub fn set_convert_teams(
        &mut self,
        teams: Vec<(SharedString, SharedString)>,
        current: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        self.edit
            .update(cx, |edit, cx| edit.set_teams(teams, current, cx));
    }

    /// Who Add members offers, as the server found them (#208).
    pub fn set_addable(&mut self, people: Vec<UserProfile>, cx: &mut Context<Self>) {
        self.add_members
            .update(cx, |view, cx| view.set_profiles(people, cx));
    }

    /// A user group's people, for an Add members that picked the group.
    pub fn set_group_members(
        &mut self,
        group_id: &str,
        user_ids: &[SharedString],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.add_members.update(cx, |view, cx| {
            view.set_group_members(group_id, user_ids, window, cx)
        });
    }

    fn add_members_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let handle = self.add_members.read(cx).handle.clone();
        let popup = dialog_popup("channel.add-members.popup", t!("chan-add-members"), cx)
            .child(self.add_members.clone());
        dialog("channel.add-members", &handle, popup, window, cx)
    }

    pub fn open_notifications(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(model) = self.model.as_ref() else {
            return;
        };
        let (name, id, muted, prefs) = (
            model.name.clone(),
            model.id.clone(),
            model.muted,
            model.notifications,
        );
        self.notifications
            .update(cx, |view, cx| view.open(name, id, muted, prefs, window, cx));
    }

    fn notifications_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let handle = self.notifications.read(cx).handle.clone();
        let popup = dialog_popup("channel.notifications.popup", t!("chan-notifications"), cx)
            .max_h(UiTheme::read(cx).space(170.))
            .child(self.notifications.clone());
        dialog("channel.notifications", &handle, popup, window, cx)
    }

    /// Applies a saved edit to the model and tells sync.
    fn apply_edit(
        &mut self,
        field: ChannelField,
        value: SharedString,
        url: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let Some(model) = self.model_mut() else {
            return;
        };
        let mut optional = (!value.is_empty()).then(|| value.clone());
        let event = match field {
            ChannelField::Name if model.name == value && url.is_none() => return,
            ChannelField::Name => {
                if let (Some(url), Some(link)) = (&url, &model.link)
                    && let Some((prefix, _)) = link.rsplit_once('/')
                {
                    model.link = Some(format!("{prefix}/{url}").into());
                }
                model.name = value.clone();
                ChannelEvent::Rename { name: value, url }
            }
            ChannelField::Header | ChannelField::Purpose => {
                let (text, event) = if field == ChannelField::Header {
                    (&mut model.header, ChannelEvent::SetHeader(value))
                } else {
                    (&mut model.purpose, ChannelEvent::SetPurpose(value))
                };
                std::mem::swap(text, &mut optional);
                if *text == optional {
                    return;
                }
                event
            }
            ChannelField::ConvertGroup => return,
        };
        self.notify_posts(cx);
        cx.emit(event);
    }

    /// Opens the banner dialog on the channel's saved banner.
    fn edit_banner(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.model.as_ref().filter(|model| model.rights.banner);
        if let Some(banner) = model.and_then(|model| model.banner.clone()) {
            self.banner_edit
                .update(cx, |view, cx| view.open(banner, window, cx));
        }
    }

    /// Shows a saved banner now and tells sync.
    fn apply_banner(&mut self, banner: matty_api::models::ChannelBanner, cx: &mut Context<Self>) {
        if let Some(model) = self.model_if(|model| model.banner.as_ref() != Some(&banner)) {
            model.banner = Some(banner.clone());
            self.notify_posts(cx);
            cx.emit(ChannelEvent::SetBanner(banner));
        }
    }

    fn banner_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let handle = self.banner_edit.read(cx).handle.clone();
        let popup = dialog_popup("channel.banner-edit.popup", t!("channel-banner-title"), cx)
            .child(self.banner_edit.clone());
        dialog("channel.banner-edit", &handle, popup, window, cx)
    }

    fn edit_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let handle = self.edit.read(cx).handle.clone();
        let title = self.edit.read(cx).field().title();
        let popup = dialog_popup("channel.edit.popup", title, cx).child(self.edit.clone());
        dialog("channel.edit", &handle, popup, window, cx)
    }

    /// The channel's banner (Enterprise Advanced) under its header: one
    /// line in the admin's color, with black or white text, whichever
    /// reads on it, as the official client draws it. Its links open.
    fn banner(channel: &ChannelModel, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        let (text, color) = channel.banner.as_ref()?.shown()?;
        let theme = UiTheme::read(cx).clone();
        let (background, foreground) = banner_colors(color)?;
        let (plain, links) = crate::main_window::announcement_text(text);
        let underline = gpui_kit::HighlightStyle {
            underline: Some(gpui_kit::UnderlineStyle {
                thickness: gpui_kit::px(1.),
                color: Some(foreground),
                wavy: false,
            }),
            ..Default::default()
        };
        let ranges: Vec<_> = links.iter().map(|(range, _)| range.clone()).collect();
        let urls: Vec<SharedString> = links.into_iter().map(|(_, url)| url.into()).collect();
        let view = cx.entity().downgrade();
        let body = gpui_kit::InteractiveText::new(
            "channel.banner.text",
            gpui_kit::StyledText::new(plain)
                .with_highlights(ranges.iter().map(|range| (range.clone(), underline))),
        )
        .on_click(ranges, move |index, _, cx| {
            if let Some(url) = urls.get(index).cloned() {
                view.update(cx, |_, cx| cx.emit(PostEvent::OpenLink(url).into()))
                    .ok();
            }
        });
        let full = SharedString::from(text.to_owned());
        Some(
            div()
                .id("channel.banner")
                .flex_shrink_0()
                .w_full()
                .px(scaled(&theme, metrics::GUTTER))
                .py(theme.space(1.5))
                .flex()
                .justify_center()
                .bg(background)
                .text_color(foreground)
                .type_style(style::UI_STRONG, &theme)
                .child(one_line(body))
                .map(|banner| {
                    use crate::ui::tooltip::AnchoredTooltip as _;
                    banner.anchored_tooltip(move |_, cx| {
                        crate::ui::tooltip::text_tooltip(full.clone(), cx)
                    })
                })
                .into_any_element(),
        )
    }

    /// What an archived channel shows in place of the composer (#965):
    /// that it is archived, and Unarchive for those who may.
    fn archived_note(channel: &ChannelModel, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let rights = &channel.rights;
        let mut action = None;
        let (icon, note) = if channel.archived {
            action = rights.unarchive.then(|| {
                outline_sm("channel.unarchive", t!("chan-unarchive"))
                    .on_click(sends(ChannelEvent::Unarchive, cx))
            });
            (LucideIcon::Archive, t!("chan-archived-note"))
        } else if channel.deactivated {
            (LucideIcon::UserX, t!("chan-deactivated-note"))
        } else if rights.no_shared_team {
            let label = if matches!(channel.kind, ChannelKind::Group { .. }) {
                t!("chan-menu-close-group")
            } else {
                t!("chan-menu-close-direct")
            };
            action = Some(
                outline_sm("channel.close-unshared", label)
                    .on_click(sends(ChannelEvent::Close, cx)),
            );
            (LucideIcon::Building2, t!("chan-no-shared-team-note"))
        } else {
            (LucideIcon::Lock, t!("chan-read-only-note"))
        };
        // Nobody may post to another server's people, shared team or not.
        let remote = rights.remote_conversation && !channel.archived && !channel.deactivated;
        let (icon, note) = if remote {
            (LucideIcon::Globe, t!("chan-remote-conversation-note"))
        } else {
            (icon, note)
        };
        row(&theme, 3.)
            .mx(theme.space(4.))
            .mb(theme.space(4.))
            .px(theme.space(4.))
            .py(theme.space(3.))
            .rounded(theme.radius.lg)
            .border_1()
            .border_color(theme.colors.border)
            .bg(theme.colors.muted)
            .child(muted_icon(icon, metrics::ICON, &theme))
            .child(
                div()
                    .fill_w()
                    .text(style::UI, theme.colors.foreground, &theme)
                    .child(note),
            )
            .children(action)
    }

    fn archive_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        Confirm {
            id: "channel.archive".into(),
            title: t!(
                "chan-archive-title",
                name = self.channel_label().to_string()
            ),
            detail: t!("chan-archive-description"),
            cancel: t!("chan-cancel"),
            action: t!("chan-archive"),
            destructive: true,
            ..Default::default()
        }
        .ask(&self.archive, window, cx, |_, _, cx| {
            cx.emit(ChannelEvent::Archive)
        })
    }

    fn convert_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self.channel_label().to_string();
        let to_public = self.is_private();
        let (title, detail, action) = if to_public {
            (
                t!("chan-convert-public-title", name = name),
                t!("chan-convert-public-description"),
                t!("chan-convert-public"),
            )
        } else {
            (
                t!("chan-convert-title", name = name),
                t!("chan-convert-description"),
                t!("chan-convert"),
            )
        };
        Confirm {
            id: "channel.convert".into(),
            title,
            detail,
            cancel: t!("chan-cancel"),
            action,
            destructive: true,
            ..Default::default()
        }
        .ask(&self.convert, window, cx, move |_, _, cx| {
            cx.emit(if to_public {
                ChannelEvent::ConvertToPublic
            } else {
                ChannelEvent::ConvertToPrivate
            })
        })
    }

    fn is_private(&self) -> bool {
        self.model
            .as_ref()
            .is_some_and(|model| model.kind == ChannelKind::Private)
    }

    /// "#name", or "this channel" before the model arrives.
    fn channel_label(&self) -> SharedString {
        match self.model.as_ref() {
            Some(channel) => format!("#{}", channel.name).into(),
            None => t!("chan-this-channel"),
        }
    }

    fn leave_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self.channel_label();
        // Leaving a private channel can't be undone by the user alone
        // (#2043): say so, and offer muting, which is often what was meant.
        let private = self.is_private();
        let mute_instead = private && !self.model.as_ref().is_some_and(|channel| channel.muted);
        let mute = mute_instead.then(|| {
            cx.listener(|this, _: &gpui_kit::ClickEvent, window, cx| {
                this.leave.close(window, cx);
                cx.emit(ChannelEvent::SetMuted(true));
            })
        });
        leave_confirm(&name, private, mute).ask(&self.leave, window, cx, |_, _, cx| {
            cx.emit(ChannelEvent::Leave)
        })
    }

    /// The draft the composer holds: this channel's.
    pub(crate) fn draft_key(&self) -> Option<crate::composer_draft::DraftKey> {
        self.draft.key().cloned()
    }

    /// Dims the header and composer while another split pane has focus.
    pub fn set_dimmed(&mut self, dimmed: bool, cx: &mut Context<Self>) {
        if self.dimmed != dimmed {
            self.dimmed = dimmed;
            cx.notify();
        }
    }

    /// The width the window is about to give the view. The frame that
    /// changes it, as when the right pane opens, then lays the channel out
    /// for that width (a compact header, narrower images) instead of the
    /// one after, once the view has measured itself.
    pub fn expect_width(&mut self, width: Pixels) {
        self.list_width.set(f32::from(width));
    }

    fn compact(&self, theme: &UiTheme) -> bool {
        gpui_kit::is_mobile()
            || matches!(self.list_width.get(), width if width > 0. && width < f32::from(scaled(theme, 640.)))
            || (self.chrome.leading && self.chrome.sidebar_hidden && self.chrome.stacked)
    }

    /// The channel in view as calls know it, where one can take place.
    pub(crate) fn call_channel(&self) -> Option<crate::calls::Channel<'_>> {
        let channel = self.model.as_ref()?;
        if channel.archived || channel.deactivated || channel.offline {
            return None;
        }
        Some(crate::calls::Channel {
            id: &channel.id,
            name: &channel.name,
            kind: match channel.kind {
                ChannelKind::Public => "O",
                ChannelKind::Private => "P",
                ChannelKind::Direct { .. } => "D",
                ChannelKind::Group { .. } => "G",
            },
        })
    }

    /// Whether the header has room for its members, pinned and files
    /// buttons. They stay past the compact width, the name truncating
    /// first, and fold into the channel actions only when the header is too
    /// narrow to keep some of the name beside them.
    fn header_counts_shown(&self, theme: &UiTheme) -> bool {
        !matches!(self.list_width.get(), width if width > 0. && width < f32::from(scaled(theme, 440.)))
    }

    // Build the overflow only when requested. Channel settings and favorites
    // already live under the channel title on every layout.
    fn channel_actions(
        &mut self,
        event: &gpui_kit::ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(model) = self.model.as_ref() else {
            return;
        };
        let emit = |id: &'static str, label: SharedString, glyph, action: ChannelEvent| {
            MenuItem::new(id, label)
                .icon(glyph)
                .on_click(sends(action, cx))
        };
        let mut items = vec![
            emit(
                "channel.members",
                t!("chan-members-count", count = model.members),
                LucideIcon::Users,
                ChannelEvent::OpenInfo,
            ),
            emit(
                "channel.pinned",
                if model.pinned > 0 {
                    t!("chan-pinned-count", count = model.pinned)
                } else {
                    t!("chan-pinned-tip")
                },
                LucideIcon::Pin,
                ChannelEvent::OpenPinned,
            ),
            emit(
                "channel.files",
                t!("chan-files-tip"),
                LucideIcon::FileText,
                ChannelEvent::OpenFiles,
            ),
        ];
        let compact = self.compact(UiTheme::read(cx));
        if compact && !self.mention_hops.is_empty() {
            let count = self.mention_hops.len();
            items.push(
                MenuItem::new(
                    "channel.next-mention",
                    t!("chan-mentions-pill", count = count),
                )
                .icon(LucideIcon::AtSign)
                .on_click(cx.listener(|this, _, _, cx| this.next_mention(cx))),
            );
        }
        if compact && self.bookmarks.read(cx).shows(&model.id) {
            items.push(
                MenuItem::new("channel.bookmarks", t!("bookmark-bar-label"))
                    .icon(LucideIcon::Link)
                    .checked(self.bookmarks_open)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.bookmarks_open = !this.bookmarks_open;
                        cx.notify();
                    })),
            );
        }
        if self.apps.channel_id == model.id && !self.apps.channel_header.is_empty() {
            items.push(MenuItem::submenu(
                "channel.apps",
                t!("chan-apps"),
                crate::apps::header_items(&self.apps, &cx.weak_entity()),
            ));
        }
        if self.split_controls {
            items.extend([
                MenuItem::separator(),
                emit(
                    "channel.swap-panes",
                    t!("chan-swap-panes"),
                    LucideIcon::ArrowLeftRight,
                    ChannelEvent::SwapPanes,
                ),
                emit(
                    "channel.close-pane",
                    t!("chan-close-pane"),
                    LucideIcon::X,
                    ChannelEvent::ClosePane,
                ),
            ]);
        }
        let command =
            |id: &'static str, label: SharedString, glyph, action: Box<dyn gpui_kit::Action>| {
                MenuItem::new(id, label)
                    .icon(glyph)
                    .on_click(move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx))
            };
        if compact && self.chrome.destinations && gpui_kit::is_mobile() {
            items.extend([
                MenuItem::separator(),
                command(
                    "chrome.mentions",
                    t!("keymap-recent-mentions"),
                    LucideIcon::AtSign,
                    Box::new(actions::RecentMentions),
                ),
                command(
                    "chrome.saved",
                    t!("keymap-saved-messages"),
                    LucideIcon::Bookmark,
                    Box::new(actions::SavedMessages),
                ),
            ]);
        }
        if compact && self.chrome.leading && self.chrome.sidebar_hidden {
            if self.chrome.back {
                items.push(command(
                    "chrome.back",
                    t!("keymap-back"),
                    LucideIcon::ChevronLeft,
                    Box::new(actions::HistoryBack),
                ));
            }
            if self.chrome.forward {
                items.push(command(
                    "chrome.forward",
                    t!("keymap-forward"),
                    LucideIcon::ChevronRight,
                    Box::new(actions::HistoryForward),
                ));
            }
        }
        let mut at = event.position();
        at.y = at.y.max(scaled(UiTheme::read(cx), metrics::HEADER_HEIGHT));
        self.open_menu("chrome", items, at, window, cx);
    }

    fn header(
        &self,
        channel: &ChannelModel,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let muted = theme.colors.muted_foreground;
        let icon = |icon: LucideIcon| muted_icon(icon, metrics::ICON, &theme);
        let chevron = muted_icon(LucideIcon::ChevronDown, metrics::ICON_SMALL, &theme);
        let action = |id: &'static str, label: SharedString, glyph: LucideIcon| {
            ghost_icon(id, label).child(icon(glyph))
        };
        let favorite_label = if channel.favorite {
            t!("chan-remove-favorite")
        } else {
            t!("chan-add-favorite")
        };
        let kind_icon = crate::right_pane::kind_icon(channel);
        // A direct message's title leads with the person's picture and
        // presence, as in Mattermost.
        let (person_avatar, person_tag) = match (&channel.kind, &channel.person) {
            (ChannelKind::Direct { presence }, Some(person)) => {
                let avatar = Avatar::new(gpui_kit::ElementId::Name("channel.header.avatar".into()))
                    .size(AvatarSize::Sm)
                    .initials(person.display_name.clone());
                let avatar = style::with_presence(
                    crate::avatars::with_picture(avatar, &person.user_id, cx),
                    24.,
                    style::shown_presence(*presence, person.tag),
                    theme.colors.background,
                    cx,
                );
                let tag = person.tag.map(|tag| crate::profile::author_tag(tag, cx));
                (Some(avatar), tag)
            }
            _ => (None, None),
        };
        // A button whose pane is open shows pressed, as in Mattermost.
        let open = self.chrome.panel;
        // Members, pinned and files beside the name, as in Mattermost: each
        // opens its panel and shows pressed while it is open.
        let direct = matches!(channel.kind, ChannelKind::Direct { .. });
        let count = |id: &'static str,
                     (label, tip): (SharedString, SharedString),
                     icon: LucideIcon,
                     count: Option<usize>,
                     panel: crate::chrome::Panel,
                     event: ChannelEvent| {
            let pressed = open == Some(panel);
            let (color, toggled) = if pressed {
                let color = theme.colors.accent_foreground;
                (color, gpui_kit::Toggled::True)
            } else {
                (muted, gpui_kit::Toggled::False)
            };
            let button_theme = theme.clone();
            let button = Button::new(id)
                .aria_label(label)
                // Pressed for assistive technology too.
                .style_with(move |button| {
                    let (variant, size) = (ButtonVariant::Ghost, ButtonSize::Sm);
                    style_button(button, false, variant, size, &button_theme).aria_toggled(toggled)
                })
                .px(theme.space(1.))
                .gap(theme.space(1.))
                .text(style::META, color, &theme)
                .when(pressed, |button| button.bg(theme.colors.accent))
                .child(glyph(icon, metrics::ICON_SMALL, color, &theme))
                .children(count.map(|count| count.to_string()))
                .on_click(sends(event, cx));
            style::tipped(tip, button)
        };
        let counts = self.header_counts_shown(&theme).then(|| {
            let members = (!direct).then(|| {
                let label = t!("chan-members-count", count = channel.members);
                let tip = actions::tooltip_text(&label, "Channel info");
                count(
                    "channel.header.members",
                    (label, tip),
                    LucideIcon::Users,
                    Some(channel.members),
                    crate::chrome::Panel::Info,
                    ChannelEvent::OpenInfo,
                )
            });
            let pins = (channel.pinned > 0).then_some(channel.pinned);
            let label = match pins {
                Some(pinned) => t!("chan-pinned-count", count = pinned),
                None => t!("chan-pinned-tip"),
            };
            let pinned = count(
                "channel.header.pinned",
                (label, t!("chan-pinned-tip")),
                LucideIcon::Pin,
                pins,
                crate::chrome::Panel::Pinned,
                ChannelEvent::OpenPinned,
            );
            let files = count(
                "channel.header.files",
                (t!("chan-files-tip"), t!("chan-files-tip")),
                LucideIcon::FileText,
                None,
                crate::chrome::Panel::Files,
                ChannelEvent::OpenFiles,
            );
            members.into_iter().chain([pinned, files])
        });
        // Keep the guest warning in the fixed controls even when the topic
        // collapses. The tooltip and accessible name retain the total.
        let guests = (!gpui_kit::is_mobile() && channel.guests > 0 && !direct).then(|| {
            let total = t!("chan-members-count", count = channel.members);
            let guests = t!("chan-guest-count", count = channel.guests);
            Button::new("channel.guests")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Sm)
                .aria_label(format!("{total}, {guests}"))
                .px(theme.space(1.))
                .text(style::META, muted, &theme)
                .child(guests)
                .on_click(sends(ChannelEvent::OpenInfo, cx))
        });
        h_flex()
            .flex_shrink_0()
            .min_h(scaled(&theme, metrics::HEADER_HEIGHT))
            .px(scaled(&theme, metrics::GUTTER) - theme.space(2.))
            .when(!compact, |row| row.flex_wrap())
            .justify_between()
            .gap_x(theme.space(2.))
            .border_b(style::hairline())
            .border_color(theme.colors.border)
            .child(
                crate::chrome::exclude_from_drag(div())
                    .flex()
                    .items_center()
                    // Wrap the actions as a group before they crowd out the title.
                    .flex_basis(scaled(
                        &theme,
                        if channel.person.is_some() { 310. } else { 184. },
                    ))
                    .flex_grow(1.)
                    .min_w_0()
                    .overflow_hidden()
                    .gap(theme.space(1.))
                    .child(
                        Menu::new(&self.header_menu, t!("chan-menu"))
                            .min_w_0()
                            .trigger(
                                style::row(&theme, 1.5)
                                    .min_w_0()
                                    .text(style::TITLE, theme.colors.foreground, &theme)
                                    .children(person_avatar)
                                    .children(
                                        kind_icon
                                            .filter(|_| !channel.shared)
                                            .map(|kind| icon(kind).flex_shrink_0()),
                                    )
                                    .when(channel.shared && kind_icon.is_some(), |title| {
                                        use crate::ui::tooltip::AnchoredTooltip as _;
                                        title.child(
                                            div()
                                                .id("channel.header.shared")
                                                .flex()
                                                .child(icon(LucideIcon::Blend))
                                                .anchored_tooltip(|_, cx| {
                                                    crate::ui::tooltip::text_tooltip(
                                                        t!("chan-shared"),
                                                        cx,
                                                    )
                                                }),
                                        )
                                    })
                                    .child(name_title(&channel.name))
                                    .children(person_tag)
                                    .child(chevron.flex_shrink_0()),
                            )
                            .trigger_style_with({
                                let theme = theme.clone();
                                move |button| {
                                    style_button(
                                        button
                                            .aria_label(t!("chan-menu"))
                                            .px(theme.space(if compact { 0. } else { 2. })),
                                        false,
                                        ButtonVariant::Ghost,
                                        ButtonSize::Sm,
                                        &theme,
                                    )
                                    // After the button's own style, which
                                    // keeps it from shrinking: a long name
                                    // truncates instead of pushing the star
                                    // and the actions out of the header.
                                    .min_w_0()
                                    .max_w_full()
                                    .flex_shrink(1.)
                                }
                            }),
                    )
                    .when(!compact, |row| {
                        row.child(style::tipped(
                            favorite_label.clone(),
                            ghost_icon("channel.star", favorite_label)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let favorite = this.model.as_ref().is_some_and(|m| !m.favorite);
                                    this.set_favorite(favorite, cx);
                                    cx.emit(ChannelEvent::ToggleFavorite(favorite));
                                }))
                                .child(glyph(
                                    LucideIcon::Star,
                                    metrics::ICON_SMALL,
                                    if channel.favorite {
                                        Palette::read(cx).away
                                    } else {
                                        muted
                                    },
                                    &theme,
                                )),
                        ))
                    })
                    .children(counts.into_iter().flatten())
                    .when(!compact, |row| {
                        row.children(
                            channel
                                .person
                                .as_ref()
                                .and_then(|person| person_details(person, cx)),
                        )
                        .children(
                            channel
                                .header
                                .clone()
                                .map(|text| self.header_text(&channel.id, text, muted, cx)),
                        )
                    }),
            )
            .child(
                crate::chrome::exclude_from_drag(div())
                    .flex()
                    .items_center()
                    .flex_none()
                    .gap(theme.space(1.))
                    .children(guests)
                    .children(
                        self.call_channel()
                            .and_then(|channel| crate::calls::header_button(&channel, compact, cx)),
                    )
                    .when(self.chrome.folded_split, |row| {
                        row.child(style::tipped(
                            t!("keymap-focus-other-pane"),
                            action(
                                "channel.other-pane",
                                t!("keymap-focus-other-pane"),
                                LucideIcon::Columns2,
                            )
                            .on_click(|_, window, cx| {
                                window.dispatch_action(Box::new(actions::FocusOtherPane), cx)
                            }),
                        ))
                    })
                    .when(!compact, |row| {
                        row.child(style::tipped(
                            actions::tooltip_text(&t!("chan-info"), "Channel info"),
                            if open == Some(crate::chrome::Panel::Info) {
                                let color = theme.colors.accent_foreground;
                                ghost_icon("channel.info", t!("chan-info"))
                                    .bg(theme.colors.accent)
                                    .text_color(color)
                                    .child(glyph(LucideIcon::Info, metrics::ICON, color, &theme))
                            } else {
                                action("channel.info", t!("chan-info"), LucideIcon::Info)
                            }
                            .on_click(sends(ChannelEvent::OpenInfo, cx)),
                        ))
                    })
                    .child(style::tipped(
                        t!("chan-actions"),
                        action("channel.more", t!("chan-actions"), LucideIcon::Ellipsis)
                            .opens_menu()
                            .on_click(cx.listener(Self::channel_actions)),
                    )),
            )
    }

    /// The channel header in the bar: its first line, as Mattermost shows
    /// it, with the whole header as Markdown in a card on hover, so blank
    /// lines and links in a long header neither spill out of the bar nor
    /// get lost.
    fn header_text(
        &self,
        channel_id: &SharedString,
        text: SharedString,
        muted: gpui_kit::Rgba,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let link_view = cx.weak_entity();
        hover_popover(
            SharedString::from(format!("channel.header.{channel_id}")),
            t!("chan-header"),
        )
        .min_w_0()
        // The purpose gives up its room before the channel's name.
        .flex_shrink(style::YIELD_FIRST)
        // Passive: the header is text to read, not a control, so a click
        // leaves focus where it was and typing still reaches the composer.
        // Keyboard users find the whole header in Channel info.
        .passive()
        .trigger(
            one_line(header_line(channel_id, &text, &theme, cx))
                .pl(theme.space(2.))
                .border_l(style::hairline())
                .border_color(theme.colors.border)
                .text(style::UI, muted, &theme),
        )
        .content(move |_, cx| {
            popover_popup("channel.header.card", t!("chan-header"), cx)
                .w_auto()
                .max_w(scaled(&theme, 560.))
                .type_style(style::UI, &theme)
                .child(crate::links::markdown_body(
                    "channel.header.card.body",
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
                ))
        })
    }

    /// The avatar, wrapped in the profile popover when the author is known.
    fn avatar(
        id: SharedString,
        post: &Post,
        profile: Option<&UserProfile>,
        card: usize,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        if let Some(webhook) = &post.webhook {
            let avatar_id = format!("post.{id}.avatar").into();
            let avatar = crate::webhooks::avatar(avatar_id, webhook, &post.author, cx);
            return match profile {
                Some(profile) => {
                    Self::webhook_popover(&id, "avatar", post, webhook, avatar, profile, card)
                }
                None => avatar,
            };
        }
        let initial = post.author.to_string();
        let avatar = crate::avatars::with_picture(
            Avatar::new(id!("post.{id}.avatar"))
                .size(AvatarSize::Default)
                .initials(initial),
            &post.author_id,
            cx,
        );
        let Some(profile) = profile.cloned() else {
            return avatar.aria_label(post.author.clone()).into_any_element();
        };
        // The author's presence on the avatar (#135).
        let theme = UiTheme::read(cx);
        let presence =
            style::transcript_presence(style::shown_presence(profile.presence, profile.tag), cx);
        let avatar = style::with_presence(
            avatar.aria_label(post.author.clone()),
            32.,
            presence,
            theme.colors.background,
            cx,
        );
        let label = match presence {
            Some(presence) => style::presence_name(&post.author, presence),
            None => post.author.clone(),
        };
        Self::profile_popover(
            &cx.entity().downgrade(),
            &id,
            "profile",
            card,
            label,
            avatar,
            profile,
        )
    }

    /// The author's name as a trigger for the same profile card as the
    /// avatar (#212), reachable with Tab, or `None` when the author is not
    /// a known person.
    fn author_name(
        id: &SharedString,
        post: &Post,
        profile: Option<&UserProfile>,
        (card, density): (usize, MessageDensity),
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        use crate::profile::{AuthorTag, author_tag};
        let ai_mark = post
            .ai_generated
            .clone()
            .map(|tip| crate::profile::ai_mark(tip, cx));
        if let Some(webhook) = &post.webhook {
            let name = match profile {
                Some(profile) => Self::webhook_popover(
                    id,
                    "author",
                    post,
                    webhook,
                    post.author.clone(),
                    profile,
                    card,
                ),
                None => post.author.clone().into_any_element(),
            };
            return Some(
                row(UiTheme::read(cx), 1.5)
                    .child(name)
                    .child(author_tag(AuthorTag::Bot, cx))
                    .children(ai_mark)
                    .into_any_element(),
            );
        }
        let profile = profile.cloned()?;
        let tag = post.tag.or(profile.tag);
        let name = post.author.clone();
        let colorize =
            density == MessageDensity::Compact && crate::settings::get(cx).colorize_names;
        let trigger = div()
            .when(colorize, |trigger| {
                let dark = UiTheme::read(cx).mode == crate::ui::theme::ThemeMode::Dark;
                trigger.text_color(name_color(&post.author_id, dark))
            })
            .child(name.clone());
        // Job titles beside names (#1705), when asked for: people only.
        let position = profile
            .position
            .clone()
            .filter(|position| !position.trim().is_empty())
            .filter(|_| tag != Some(AuthorTag::Bot))
            .filter(|_| crate::settings::get(cx).show_positions);
        let note = crate::profile::note_mark(&profile.user_id, cx);
        let popover = Self::profile_popover(
            &cx.entity().downgrade(),
            id,
            "author",
            card,
            name,
            trigger,
            profile,
        );
        let status = post_row::author_status(post, cx);
        if tag.is_none()
            && status.is_none()
            && ai_mark.is_none()
            && position.is_none()
            && note.is_none()
        {
            return Some(popover);
        }
        let theme = UiTheme::read(cx).clone();
        let position = position.map(|position| {
            div()
                .min_w_0()
                .max_w(scaled(&theme, 220.))
                .truncate()
                .muted(&theme)
                .child(position)
        });
        Some(
            row(&theme, 1.5)
                .child(popover)
                .children(note)
                .children(position)
                .children(status)
                .children(tag.map(|tag| author_tag(tag, cx)))
                .children(ai_mark)
                .into_any_element(),
        )
    }

    /// `trigger` wrapped in a webhook post's card, which names the person
    /// who made the integration (`profile`) rather than offering to message
    /// them, as the webapp's does.
    fn webhook_popover(
        id: &SharedString,
        slot: &'static str,
        post: &Post,
        webhook: &crate::webhooks::Webhook,
        trigger: impl IntoElement,
        profile: &UserProfile,
        card: usize,
    ) -> gpui_kit::AnyElement {
        let (card_id, webhook, name, creator) = (
            id.clone(),
            webhook.clone(),
            post.author.clone(),
            profile.username.clone(),
        );
        let popover = hover_popover(id!("post.{id}.{slot}.{card}"), post.author.clone())
            .trigger(trigger)
            .content(move |_, cx| crate::webhooks::card(&card_id, &webhook, &name, &creator, cx));
        div()
            .id(id!("post.{id}.{slot}.click"))
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(popover)
            .into_any_element()
    }

    /// The widest an inline image shows: the column less the row's avatar
    /// and padding, at most an attachment's width.
    fn inline_image_width(&self) -> f32 {
        let widest = crate::links::INLINE_IMAGE_MAX_WIDTH;
        match self.list_width.get() {
            0. => widest,
            list => (list - 96.).clamp(160., widest),
        }
    }

    fn post_row(
        &self,
        (channel, post_index, continuation): (&Rc<ChannelModel>, usize, bool),
        profile: Option<&UserProfile>,
        editor: Option<&crate::post_row::EditBox>,
        highlight: MessageHighlight,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let post = &channel.posts[post_index];
        let theme = UiTheme::read(cx).clone();
        let id = post.id.clone();
        let away = self.away;
        let settling = post_row::settling(post, away, self.send_grace.slow_through());
        let previews_collapsed =
            crate::settings::get(cx).previews_collapsed(&id, Some(channel.id.as_ref()));
        let profile_card = self.profile_cards;
        let density = density_in(&channel.id, cx);
        let spotlight = matches!(&self.spotlight, Some((person, _)) if *person == post.author_id);
        let view = cx.entity().downgrade();
        let avatar = Self::avatar(id.clone(), post, profile, profile_card, cx);
        let author = Self::author_name(&id, post, profile, (profile_card, density), cx);
        let above_body = post
            .reply_to
            .as_ref()
            .map(|context| Self::reply_context(post, context, cx).into_any_element());
        let row = post_message(
            &view,
            post,
            RowParts {
                away,
                highlight,
                continuation,
                avatar,
                author,
                editor,
                above_body,
                embeds: Some((&self.action_menus, previews_collapsed)),
                reactable: self.may_react(),
                image_width: self.inline_image_width(),
                author_zone: profile.and_then(|profile| profile.time_zone.as_deref()),
                settling,
                density,
            },
            cx,
        )
        // Under a divider or a code block, the bar stays in the row: over
        // the row above it would hide the label or the block's edge (#2148).
        .actions_inset(bar_inset(channel, post_index))
        // The person picked with "Highlight their messages" (#1871), under
        // any other highlight and apart from the own-message tint.
        .when(spotlight && highlight == MessageHighlight::None, |row| {
            row.bg(theme.colors.warning.opacity(0.12))
        })
        .on_gutter_click({
            let id = id.clone();
            cx.listener(move |this, _, window, cx| {
                if this.picking.is_some() {
                    this.toggle_picked(&id, cx);
                } else {
                    this.select_post(&id, window, cx)
                }
            })
        })
        // A click on the message opens its thread, as in Mattermost
        // (#680), and Alt+click marks it unread (#1004); links, buttons
        // and a text selection keep their own.
        .when(post.status == PostStatus::Sent && editor.is_none(), |row| {
            let (view, root, unread) = (view.clone(), post.thread_root(), id.clone());
            let replies = crate::settings::get(cx).click_to_reply;
            row.on_click(move |event, _, cx| {
                let alt = event.modifiers().alt;
                view.update(cx, |this, cx| {
                    // While picking messages, a click picks (#1499).
                    if this.picking.is_some() {
                        this.toggle_picked(&unread, cx);
                        return;
                    }
                    if alt {
                        cx.emit(PostEvent::MarkUnread(unread.clone()).into());
                    } else if replies {
                        cx.emit(ChannelEvent::OpenThread(root.clone()));
                    }
                })
                .ok();
            })
        })
        // The hover toolbar is built only for the hovered or selected row
        // (#674). A phone uses a long press instead.
        // No toolbar while picking messages: a click picks (#1499).
        .when(self.picking.is_none() && !gpui_kit::is_mobile(), |row| {
            row.actions_with({
                // Keep the same snapshot as the row, without cloning a post
                // (including files and reactions) for every layout pass.
                let (view, channel) = (view.clone(), channel.clone());
                move |_, cx| post_row::hover_actions(&view, &channel.posts[post_index], cx)
            })
        })
        .px(scaled(&theme, metrics::GUTTER))
        // Under the reactions, as in Mattermost.
        .when_some(post.replies.as_ref(), |row, summary| {
            row.footer(Self::reply_footer(&id, summary, cx))
        });
        let at_view = cx.weak_entity();
        let pressed = post.replies.is_some().then(|| id.clone());
        // Right-click selects the row and opens the same actions as the
        // toolbar's "More" button, plus reply and react (PLAN §4.2). It
        // opens on release, after a link under the pointer has had the
        // chance to open its own menu instead (#757).
        div()
            .id(id!("post.{id}.row"))
            .when(highlight == MessageHighlight::Selected, |row| {
                // Where a key opens its menu ([`Self::selection_key`]).
                row.on_prepaint(move |bounds, window, cx| {
                    let shown = bounds.intersect(&window.content_mask().bounds);
                    at_view.update(cx, |this, _| this.selected_at = shown).ok();
                })
            })
            .on_mouse_up(
                gpui_kit::MouseButton::Right,
                cx.listener(move |this, event: &gpui_kit::MouseUpEvent, window, cx| {
                    if this.picking.is_some() {
                        return;
                    }
                    this.select_for_menu(&id, window, cx);
                    this.open_post_menu(&id, event.position, window, cx);
                }),
            )
            // The release opens the thread: its replies get a head start.
            .when_some(pressed, |row, id| {
                row.on_mouse_down(
                    gpui_kit::MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.prepare_thread(Some(id.clone()), Duration::ZERO, cx);
                    }),
                )
            })
            .child(row)
    }

    /// A folded run of bot and integration posts (#1724): who posted
    /// them, and Show.
    fn fold_row(posts: &[Post], cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let mut names: Vec<&SharedString> = Vec::new();
        for post in posts {
            if !names.contains(&&post.author) {
                names.push(&post.author);
            }
        }
        let id = posts.first().map_or("".into(), |post| post.id.clone());
        let label = t!(
            "chan-fold",
            count = posts.len(),
            name = names.first().map_or("", |name| name.as_ref()),
            others = names.len().saturating_sub(1)
        );
        row(&theme, 2.)
            .px(scaled(&theme, metrics::GUTTER))
            .py(theme.space(1.))
            .child(
                div()
                    .flex_shrink_0()
                    .w(scaled(&theme, metrics::ROW_SLOT))
                    .flex()
                    .justify_center()
                    .child(muted_icon(LucideIcon::Bot, metrics::ICON_SMALL, &theme)),
            )
            .child(one_line(label.clone()).muted(&theme))
            .child(
                crate::surface::ghost_xs(id!("fold.{id}"), t!("chan-fold-show"))
                    .aria_label(t!("chan-fold-show-label", what = label.to_string()))
                    .on_click(cx.listener(move |this, _, _, cx| this.unfold(id.clone(), cx))),
            )
    }

    /// A system message (#104, #624): an icon for the kind of change, then
    /// one line per event with the people in it set in the body color and
    /// the rest muted. The time shows in the gutter on hover, like a
    /// continuation, and there are no actions.
    fn system_row(
        post: &Post,
        density: MessageDensity,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let time: SharedString = ClockFormat::current(cx).format(post.time).into();
        let lines = post.body.lines().map(str::trim);
        let lines: Vec<&str> = lines.filter(|line| !line.is_empty()).collect();
        let icon = system_icon(&lines);
        Message::new(id!("post.{}", post.id))
            .continuation(true)
            .timestamp(time.clone())
            .gutter_time(time.clone())
            .when(!post.date.is_empty(), |row| {
                row.timestamp_tooltip(t!(
                    "chan-sent-at",
                    date = post.date.to_string(),
                    time = time.to_string()
                ))
            })
            .density(density)
            .px(scaled(&theme, metrics::GUTTER))
            .py(theme.space(1.))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(theme.space(2.))
                    .text_size(theme.text(13.))
                    .line_height(theme.text(20.))
                    .child(
                        div()
                            .flex_shrink_0()
                            .size(scaled(&theme, metrics::ROW_SLOT))
                            .rounded_full()
                            .bg(theme.colors.muted)
                            .centered()
                            .child(muted_icon(icon, metrics::ICON_TINY, &theme)),
                    )
                    .child(
                        v_flex()
                            .fill_w()
                            .children(lines.into_iter().enumerate().map(|(at, line)| {
                                let mut text = div().text_color(theme.colors.muted_foreground);
                                let spans = if at > 0 && icon == LucideIcon::Pencil {
                                    vec![(line.to_owned(), false)]
                                } else {
                                    system_spans(line)
                                };
                                for (span, people) in spans {
                                    text = text.child(if people {
                                        div()
                                            .text_color(theme.colors.foreground)
                                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                                            .child(span)
                                    } else {
                                        div().child(span)
                                    });
                                }
                                text.flex().flex_wrap()
                            })),
                    ),
            )
    }

    /// The line above a reply while collapsed reply threads are off
    /// (#123): "Commented on Ada's message: …", which opens the thread.
    fn reply_context(
        post: &Post,
        context: &ReplyContext,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let root = post.thread_root();
        let whose = t!("chan-replying-whose", name = context.author.to_string());
        row(&theme, 1.)
            .id(id!("post.{}.replying", post.id))
            .role(gpui_kit::Role::Button)
            .aria_label(t!(
                "chan-replying-label",
                name = context.author.to_string(),
                excerpt = context.excerpt.to_string(),
            ))
            .w_full()
            .min_w_0()
            .pb(theme.space(0.5))
            .cursor_pointer()
            .muted(&theme)
            .hover(|style| style.text_color(theme.colors.foreground))
            .on_click(sends(ChannelEvent::OpenThread(root.clone()), cx))
            .child(
                lucide(LucideIcon::MessageSquareReply)
                    .flex_shrink_0()
                    .size(scaled(&theme, metrics::ICON_TINY))
                    .text_color(theme.colors.muted_foreground),
            )
            .child(div().flex_shrink_0().child(t!("chan-replying-before")))
            .child(
                div()
                    .flex_shrink_0()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .child(whose),
            )
            .child(div().flex_shrink_0().child(t!("chan-replying-after")))
            .child(div().fill_w().truncate().child(context.excerpt.clone()))
    }

    /// Has the replies of the thread under `root` fetched before it opens,
    /// once `rest` passes without another call; `None` calls that off.
    fn prepare_thread(
        &mut self,
        root: Option<SharedString>,
        rest: Duration,
        cx: &mut Context<Self>,
    ) {
        self._prepare_thread = root.map(|root| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(rest).await;
                this.update(cx, |_, cx| cx.emit(ChannelEvent::PrepareThread(root)))
                    .ok();
            })
        });
    }

    /// The thread Shift+Up opens, when it has replies to fetch.
    fn prepare_newest_thread(&mut self, cx: &mut Context<Self>) {
        let newest = self.model.as_ref().and_then(|model| {
            let post = model.last_message()?;
            let root = post.thread_root();
            (post.replies.is_some() || root != post.id).then_some(root)
        });
        if newest != self.newest_thread {
            self.newest_thread = newest.clone();
            self.prepare_thread(newest, CHANNEL_REST, cx);
        }
    }

    /// The thread line under a post with replies: who replied, how many,
    /// when last, and Follow. Clicking it opens the thread.
    fn reply_footer(
        id: &SharedString,
        summary: &ReplySummary,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let label = t!("chan-replies", count = summary.count);
        let last = t!(
            "chan-last-reply",
            // "Last reply last week", as Mattermost says it.
            when = crate::threads::ago(summary.last_at, &crate::clock::now())
                .unwrap_or_else(|| summary.last_reply_label(ClockFormat::current(cx)))
                .to_string()
        );
        // A mention can be all that is known to be unread.
        let new = summary.unread().then(|| {
            t!(
                "chan-new-replies",
                count = summary.unread_replies.max(summary.unread_mentions)
            )
        });
        let mentions = summary.unread_mentions;
        let name = match &new {
            Some(new) => t!(
                "chan-open-thread-new",
                mentions = mentions,
                replies = label.to_string(),
                new = new.to_string(),
                last = last.to_string()
            ),
            None => t!(
                "chan-open-thread",
                replies = label.to_string(),
                last = last.to_string()
            ),
        };
        let open_id = id.clone();
        let follow_id = id.clone();
        let quiet = theme.colors.muted_foreground;
        let following = summary.following;
        let follow_theme = theme.clone();
        let (press_id, window_id) = (id.clone(), id.clone());
        let near_id = id.clone();
        row(&theme, 2.)
            .id(id!("post.{id}.thread"))
            // A middle click opens the thread in its own window (#1551),
            // as one on a sidebar row does for a channel: only a press and
            // release on the same footer counts.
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
                    if this.middle_down.take().as_ref() == Some(&window_id) {
                        cx.emit(ChannelEvent::OpenThreadWindow(window_id.clone()));
                    }
                }),
            )
            .role(gpui_kit::Role::Button)
            .test_support()
            .aria_label(name)
            .mt(theme.space(1.))
            .ml(px(-6.))
            .px(theme.space(1.5))
            .py(theme.space(1.))
            .rounded(theme.radius.md)
            .w_auto()
            .max_w_full()
            .cursor_pointer()
            .hover(|style| style.bg(theme.colors.accent))
            .on_hover(cx.listener(move |this, near: &bool, _, cx| {
                this.prepare_thread(near.then(|| near_id.clone()), THREAD_HOVER, cx);
            }))
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                cx.emit(ChannelEvent::OpenThread(open_id.clone()))
            }))
            // As in Mattermost: three faces and a "+N" for the rest, whose
            // pictures are never drawn, so never fetched.
            .child(
                crate::avatars::group(
                    &format!("post.{id}.thread.people"),
                    summary.participants.iter().zip(
                        summary
                            .participant_ids
                            .iter()
                            .map(SharedString::as_ref)
                            .chain(std::iter::repeat(""))
                            .enumerate()
                            .map(|(at, user)| if at < THREAD_FACES { user } else { "" }),
                    ),
                    cx,
                )
                .max(THREAD_FACES)
                .flex_shrink_0(),
            )
            // The count is quiet, with Mattermost's reply arrow: the row
            // is the button, not a link.
            .child(
                row(&theme, 1.5)
                    .flex_shrink_0()
                    .text(style::UI_STRONG, quiet, &theme)
                    .child(glyph(LucideIcon::Reply, metrics::ICON_SMALL, quiet, &theme))
                    .child(label),
            )
            // What is new, as the Threads list says it: a dot, or a count
            // pill for mentions, and how many.
            .children(new.map(|new| {
                // The dot is for new replies, as in Threads; mentions of the user
                // say so with an @, since a bare number beside "2 new" doesn't.
                let mark = div()
                    .size(theme.space(2.))
                    .rounded_full()
                    .bg(theme.colors.primary);
                let mentioned = (mentions > 0).then(|| {
                    let selector = format!("post.{id}.thread.mentions");
                    div().debug_selector(move || selector.clone()).child(
                        Badge::count(mentions, 99)
                            .icon(LucideIcon::AtSign)
                            .h(theme.space(4.5))
                            .px(theme.space(1.5))
                            .rounded_full()
                            .text_size(theme.text(11.))
                            .line_height(theme.text(11.)),
                    )
                });
                let selector = format!("post.{id}.thread.new");
                row(&theme, 1.5)
                    .debug_selector(move || selector.clone())
                    .flex_shrink_0()
                    .text(
                        style::UI_STRONG,
                        crate::contrast::new_replies(&theme.colors),
                        &theme,
                    )
                    .child(mark)
                    .child(new)
                    .children(mentioned)
            }))
            // Secondary to the count, as Mattermost's timestamps are:
            // smaller, regular and quieter (but 4.5:1), on its baseline. In a
            // narrow pane it gives way first, so Follow stays on the row, and
            // whole rather than as "La…": without the room for it, it wraps
            // to a second line, which is cut off.
            .child(
                div()
                    .min_w_0()
                    .h(theme.text(style::UI_STRONG.line))
                    .overflow_hidden()
                    .flex()
                    .flex_wrap()
                    .child(div().w(px(0.)).h_full())
                    .child(
                        div()
                            .debug_selector({
                                let selector = format!("post.{id}.thread.last");
                                move || selector.clone()
                            })
                            .flex_shrink_0()
                            .whitespace_nowrap()
                            .type_style(style::META, &theme)
                            .line_height(theme.text(style::UI_STRONG.line))
                            .relative()
                            .top(baseline_drop(
                                &theme,
                                style::UI_STRONG.size,
                                style::META.size,
                                cx,
                            ))
                            .text_color(crate::contrast::thread_last_reply(&theme.colors))
                            .child(last),
                    ),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .w(px(1.))
                    .h(theme.space(4.))
                    .bg(theme.colors.border),
            )
            // Follow in the text color; Following in the link color on a
            // tint of it, as in Mattermost.
            .child(
                Button::new(id!("post.{id}.thread.follow"))
                    .size(ButtonSize::Xs)
                    .style_with(move |base| {
                        let colors = follow_theme.colors;
                        let (color, hover) = match following {
                            true => (colors.link(), 0.2),
                            false => (colors.foreground, 0.08),
                        };
                        let (ghost, xs) = (ButtonVariant::Ghost, ButtonSize::Xs);
                        style_button(base, false, ghost, xs, &follow_theme)
                            .text_color(color)
                            .when(following, |button| button.bg(color.opacity(0.12)))
                            .hover(move |style| style.bg(color.opacity(hover)))
                    })
                    .label(if following {
                        t!("chan-following")
                    } else {
                        t!("chan-follow")
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_follow(follow_id.clone(), cx);
                        cx.stop_propagation();
                    })),
            )
    }

    fn toggle_follow(&mut self, id: SharedString, cx: &mut Context<Self>) {
        let following_now = self.shown_post(&id).is_some_and(|post| {
            post.replies
                .as_ref()
                .map_or(post.follow_message == Some(true), |summary| {
                    summary.following
                })
        });
        let ask = if following_now {
            "unfollow thread" // i18n-ignore: an offline key
        } else {
            "follow thread" // i18n-ignore: an offline key
        };
        if self.refused_offline(ask, cx) {
            return;
        }
        let mut following = None;
        self.mutate_post(
            &id,
            |post| {
                let follows = match &mut post.replies {
                    Some(summary) => Some(&mut summary.following),
                    None => post.follow_message.as_mut(),
                };
                if let Some(follows) = follows {
                    *follows = !*follows;
                    following = Some(*follows);
                }
            },
            cx,
        );
        if let Some(following) = following {
            cx.emit(ChannelEvent::ToggleFollow {
                post: id,
                following,
            });
        }
    }

    fn transcript(
        &self,
        channel: &Rc<ChannelModel>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let rows = self.rows.clone();
        let channel = channel.clone();
        let profiles = self.profile_index.clone();
        let view = cx.entity();
        let centered = centered_width(cx);
        // A narrow column keeps the line to one row: no names (#1881).
        let compact = self.compact(&theme);
        let at_end = self.history.at_end;
        let new_messages = std::cell::OnceCell::new();
        // A click on a day opens Jump to date, as in Slack.
        let jump_view = view.clone();
        let jump_day =
            move |id: gpui_kit::ElementId, day: &SharedString, divider: gpui_kit::AnyElement| {
                let view = jump_view.clone();
                div()
                    .id(id)
                    .role(gpui_kit::Role::Button)
                    .aria_label(t!("chan-day-jump", day = day.to_string()))
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        view.update(cx, |this, cx| this.open_jump_date(window, cx));
                    })
                    .child(divider)
                    .into_any_element()
            };
        MessageList::new("channel.transcript", &self.list, move |index, _, cx| {
            crate::perf::drew(crate::perf::Drawn::Message);
            centered_row(
                centered,
                match rows.get(index) {
                    Some(Row::History) => view.update(cx, |this, cx| {
                        this.request_older(cx);
                        this.history_row(cx).into_any_element()
                    }),
                    Some(Row::Newer) => view.update(cx, |this, cx| {
                        this.request_newer(cx);
                        this.newer_row(cx).into_any_element()
                    }),
                    // A day whose first message is the first unread draws
                    // one line with the New messages rule, below (#2150).
                    Some(Row::Day(_)) if rows.get(index + 1) == Some(&Row::NewMessages) => {
                        div().into_any_element()
                    }
                    Some(Row::Day(day)) => {
                        let divider = day_divider(id!("day.{day}"), day.clone(), cx);
                        jump_day(id!("day.jump.{day}"), day, divider.into_any_element())
                    }
                    Some(Row::NewMessages) => {
                        let label = new_messages
                            .get_or_init(|| new_messages_label(&channel, at_end, !compact, cx))
                            .clone();
                        match index.checked_sub(1).and_then(|at| rows.get(at)) {
                            Some(Row::Day(day)) => {
                                let id = "new-messages";
                                let divider = new_messages_day_divider(id, day.clone(), label, cx);
                                let id = "new-messages.day.jump".into();
                                jump_day(id, day, divider.into_any_element())
                            }
                            _ => new_messages_divider("new-messages", label, cx).into_any_element(),
                        }
                    }
                    Some(Row::System(post)) => {
                        let post = &channel.posts[*post];
                        view.update(cx, |_, cx| {
                            Self::system_row(post, density_in(&channel.id, cx), cx)
                                .into_any_element()
                        })
                    }
                    Some(Row::Fold { first, last }) => {
                        let posts = channel.posts.get(*first..=*last).unwrap_or_default();
                        view.update(cx, |_, cx| Self::fold_row(posts, cx).into_any_element())
                    }
                    Some(Row::Post(post_index)) => {
                        let post = &channel.posts[*post_index];
                        // The post after a fold heads its own group (#1724).
                        let continuation = post.continues
                            && !matches!(
                                index.checked_sub(1).and_then(|at| rows.get(at)),
                                Some(Row::Fold { .. })
                            );
                        let profile = author_profile(&channel, &profiles, post);
                        view.update(cx, |this, cx| {
                            let editor = this.edit_box(&post.id, &this.jump_date);
                            let row = this
                                .post_row(
                                    (&channel, *post_index, continuation),
                                    profile,
                                    editor.as_ref(),
                                    this.row_highlight(index, post),
                                    cx,
                                )
                                .into_any_element();
                            if !this.mention_hops.contains(&post.id) {
                                return row;
                            }
                            // A hop counts as seen once its middle shows.
                            let (id, seen, viewport) = (
                                post.id.clone(),
                                this.seen_hops.clone(),
                                this.transcript_bounds.clone(),
                            );
                            let view = cx.entity().downgrade();
                            div()
                                .child(row)
                                .on_prepaint(move |bounds, _, cx| {
                                    let viewport = viewport.get();
                                    let middle = bounds.center().y;
                                    if middle > viewport.top()
                                        && middle < viewport.bottom()
                                        && !seen.borrow().contains(&id)
                                    {
                                        seen.borrow_mut().push(id.clone());
                                        view.update(cx, |this, cx| this.notify_posts(cx)).ok();
                                    }
                                })
                                .into_any_element()
                        })
                    }
                    None => div().into_any_element(),
                },
            )
        })
        .unseen(self.unseen)
        .when(!self.history.at_end, |list| {
            let view = cx.entity().downgrade();
            list.show_jump(true).on_jump(move |_, cx| {
                view.update(cx, |this, cx| this.jump_latest(cx)).ok();
            })
        })
        .selectable({
            let rows = self.rows.clone();
            move |index, _| matches!(rows.get(index), Some(Row::Post(_)))
        })
        .map(|list| self.selecting(list, cx))
        .size_full()
        .pt(theme.space(2.))
        .pb(theme.space(1.))
    }

    /// The picked messages "Delete" can take (#1889): every one the user's
    /// own and sent, else none.
    fn picked_deletable(&self) -> Vec<SharedString> {
        let picked = self.picking.as_ref();
        let posts = || {
            self.posts()
                .filter(|post| picked.is_some_and(|picked| picked.contains(&post.id)))
        };
        if posts().any(|post| !post.mine || post.status != PostStatus::Sent) {
            return Vec::new();
        }
        posts().map(|post| post.id.clone()).collect()
    }

    /// Opens "Delete 3 messages?" for the picked messages (#1889).
    fn ask_delete_picked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = self.picked_deletable();
        if picked.is_empty() || self.refused_offline("delete", cx) {
            return;
        }
        self.deleting = None;
        self.deleting_picked = picked;
        self.delete.open(window, cx);
        cx.notify();
    }

    /// "3 messages not sent · Retry all" above the message box, when more
    /// than one is waiting (#1882).
    fn failed_bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let failed = failed_posts(self.model.as_ref()?);
        if failed.len() < 2 {
            return None;
        }
        let theme = UiTheme::read(cx).clone();
        let color = theme.colors.destructive;
        let words = t!("chan-not-sent-count", count = failed.len());
        let retry = link_xs("channel.failed.retry-all", t!("chan-retry-all")).on_click(
            // In the order written, so the channel keeps it.
            cx.listener(|this, _, _, cx| {
                for id in this.model().map(failed_posts).unwrap_or_default() {
                    this.retry_post(id, cx);
                }
            }),
        );
        let icon = glyph(LucideIcon::CircleAlert, metrics::ICON_SMALL, color, &theme);
        Some(notice_bar(color.opacity(0.08), icon, words, retry, &theme))
    }

    /// Above the transcript while one person's messages are highlighted
    /// (#1871): who, and Stop.
    fn spotlight_bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (_, name) = self.spotlight.as_ref()?;
        let theme = UiTheme::read(cx).clone();
        let words = t!("chan-spotlight-on", name = name.to_string());
        let stop = link_xs("channel.spotlight.stop", t!("chan-spotlight-stop-short")).on_click(
            cx.listener(|this, _, _, cx| {
                this.spotlight = None;
                this.remeasure(cx);
            }),
        );
        let icon = muted_icon(LucideIcon::Highlighter, metrics::ICON_SMALL, &theme);
        let tint = theme.colors.warning.opacity(0.12);
        Some(notice_bar(tint, icon, words, stop, &theme))
    }

    /// Selection wins over permalink: the reader's own choice comes first,
    /// then the row they asked for. A post that mentions the reader gets no
    /// row treatment, as in Mattermost; its mention chip is highlighted.
    fn row_highlight(&self, row: usize, post: &Post) -> MessageHighlight {
        let selected = match &self.picking {
            Some(picked) => picked.contains(&post.id),
            None => self.selection == Some(row),
        };
        if selected {
            MessageHighlight::Selected
        } else if self.picking.is_none() && self.permalink.as_ref() == Some(&post.id) {
            MessageHighlight::Permalink
        } else {
            MessageHighlight::None
        }
    }

    fn composer(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        self.compose_area(window, cx)
            .on_action(cx.listener(|this, _: &ReplyToLastMessage, _, cx| {
                this.reply_to_newest(cx);
            }))
            .px(scaled(&theme, metrics::GUTTER))
            .child(status_header(
                [
                    self.edit_undo_status(cx),
                    self.scheduled_hint(cx),
                    self.held_hint(cx),
                    self.old_draft_hint(cx),
                    self.note_hint(cx),
                    self.reach_hint(cx),
                    self.time_hint(cx),
                ],
                cx,
            ))
            .children(self.over_composer(cx).into_iter().flatten())
            .child({
                // The channel's color tag runs down the composer's side,
                // a reminder of where the message will go (#1667).
                let tag = self.model.as_ref().and_then(|model| {
                    crate::user_notes::tags(cx)
                        .get(model.id.as_ref())
                        .and_then(|name| crate::sidebar::ColorTag::from_name(name))
                });
                // After Mattermost's formatting: priority, which stays in
                // sight longest, as in the web app. The rest is in "More
                // formatting options"; the box's chips say what is on.
                let view = cx.entity().downgrade();
                let row = |row: fn(&Self, &mut Context<Self>) -> Option<MenuItem>| {
                    let view = view.clone();
                    move |cx: &mut gpui_kit::App| {
                        view.upgrade()?.update(cx, |this, cx| row(this, cx))
                    }
                };
                let button = view.clone();
                let priority = composer_box::Tool::new(
                    composer_box::EXTRAS,
                    2,
                    move |_, cx| {
                        button
                            .upgrade()?
                            .update(cx, |this, cx| this.priority_button(cx))
                    },
                    row(Self::priority_row),
                );
                let message = composer_box::Section::Message;
                let extra = vec![
                    priority,
                    composer_box::Tool::in_menu(message, row(Self::burn_row)),
                ];
                let ready = self.can_send();
                let field = self
                    .composer_box(&self.jump_date, extra, t!("chan-send"), ready, cx)
                    .header(self.priority_tag(cx))
                    .header(self.burn_tag(cx));
                div()
                    .flex()
                    .gap(theme.space(1.5))
                    .when_some(tag, |row, tag| {
                        row.child(
                            div()
                                .flex_none()
                                .w(scaled(&theme, 4.))
                                .rounded_full()
                                .bg(tag.color())
                                .debug_selector(|| "composer.color-tag".into()),
                        )
                    })
                    .child(div().fill_w().child(field))
            })
    }

    /// The line under the composer: who is typing, and the draft's length
    /// once it runs long.
    fn composer_footer(&self, channel: &ChannelModel, cx: &mut Context<Self>) -> gpui_kit::Div {
        let theme = UiTheme::read(cx).clone();
        let max = self.max_post_size();
        let over = self.draft_len > max;
        let counter = DraftCounter::is_shown(self.draft_len, max)
            .then(|| self.draft_counter.clone().into_any_element());
        // Too long to send: offer it as a text file instead, as Discord
        // and Slack do (#1491).
        let as_file = (over && !crate::priority::Features::read(cx).no_attachments).then(|| {
            link_xs("composer.send-as-file", t!("chan-send-as-file"))
                .on_click(cx.listener(|this, _, window, cx| this.draft_to_file(window, cx)))
                .into_any_element()
        });
        composer_footer(
            &channel.typing,
            self.written_meanwhile_hint(cx)
                .into_iter()
                .chain(counter)
                .chain(as_file)
                .collect(),
            cx,
        )
        .px(scaled(&theme, metrics::GUTTER))
        .relative()
        .child(crate::link_status::over_line(
            &self.link_status,
            scaled(&theme, metrics::GUTTER),
            cx,
        ))
    }

    /// Skeleton rows shaped like grouped posts, in place of a spinner.
    fn loading(cx: &App) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let gutter = scaled(&theme, metrics::GUTTER);
        let row = |index: usize, lines: &[f32]| {
            let avatar = scaled(&theme, metrics::AVATAR);
            div()
                .flex()
                .gap(theme.space(3.))
                .px(gutter)
                .py(theme.space(2.))
                .child(
                    Skeleton::new(id!("channel.loading.{index}.avatar"))
                        .size(avatar)
                        .rounded_full(),
                )
                .child(
                    col(&theme, 2.)
                        .flex_1()
                        .pt(theme.space(1.))
                        .child(
                            Skeleton::new(id!("channel.loading.{index}.author"))
                                .w(theme.space(28.))
                                .h(theme.space(3.)),
                        )
                        .children(lines.iter().enumerate().map(|(line, fraction)| {
                            Skeleton::new(id!("channel.loading.{index}.{line}"))
                                .w(gpui_kit::relative(*fraction))
                                .h(theme.space(3.))
                        })),
                )
        };
        v_flex()
            .size_full()
            .justify_end()
            .pb(theme.space(2.))
            .child(row(0, &[0.72, 0.4]))
            .child(row(1, &[0.55]))
            .child(row(2, &[0.8, 0.64, 0.3]))
            .child(row(3, &[0.46]))
    }

    /// A channel with nothing saved on this computer while offline: saying
    /// it is empty would be wrong, so it says why and that it will load.
    fn offline_channel(channel: &ChannelModel, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let place: SharedString = match channel.kind {
            ChannelKind::Direct { .. } => {
                t!("chan-offline-place-direct", name = channel.name.to_string())
            }
            _ => format!("#{}", channel.name).into(),
        };
        let empty = style::empty_state(
            LucideIcon::WifiOff,
            t!("chan-offline-title"),
            t!("chan-offline-description", place = place.to_string()),
            cx,
        );
        above_composer(empty, &theme)
    }

    /// A channel whose posts the server didn't give, with none kept from
    /// before: saying that it is new and empty would be wrong.
    fn failed_channel(cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let empty = style::empty_state(
            LucideIcon::CircleAlert,
            t!("chan-load-failed-title"),
            t!("chan-load-failed-description"),
            cx,
        )
        .content(
            EmptyContent::new().child(
                div().debug_selector(|| "channel.load-again".into()).child(
                    outline_sm("channel.load-again", t!("chan-load-again"))
                        .on_click(cx.listener(|this, _, _, cx| this.load_again(cx))),
                ),
            ),
        );
        above_composer(empty, &theme)
    }

    /// A channel with no posts yet: its purpose and a way to bring people in.
    fn empty_channel(channel: &ChannelModel, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let group = matches!(channel.kind, ChannelKind::Group { .. });
        let direct = channel.kind.is_direct();
        let title: SharedString = if direct {
            t!("chan-start-direct", name = channel.name.to_string())
        } else {
            t!("chan-welcome", name = channel.name.to_string())
        };
        let description: SharedString = channel.purpose.clone().unwrap_or_else(|| {
            if group {
                t!("chan-empty-group")
            } else if direct {
                t!("chan-empty-direct")
            } else {
                t!("chan-empty-channel")
            }
        });
        let glyph = if direct {
            LucideIcon::MessageSquare
        } else {
            LucideIcon::Hash
        };
        let mut empty = style::empty_state(glyph, title, description, cx);
        if !direct && channel.rights.members {
            empty = empty.content(
                EmptyContent::new().child(
                    Button::new("channel.empty.add-members")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .aria_label(t!("chan-add-members"))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.open_add_members(window, cx)),
                        )
                        .child(style::muted_icon(
                            LucideIcon::UserPlus,
                            metrics::ICON_SMALL,
                            &theme,
                        ))
                        .child(t!("chan-add-members")),
                ),
            );
        }
        above_composer(empty, &theme)
    }

    fn empty(connected: bool, cx: &App) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let header = row(&theme, 1.5)
            .flex_shrink_0()
            .h(scaled(&theme, metrics::HEADER_HEIGHT))
            .px(scaled(&theme, metrics::GUTTER))
            .border_b(style::hairline())
            .border_color(theme.colors.border)
            .text(style::TITLE, theme.colors.muted_foreground, &theme)
            .child(muted_icon(LucideIcon::Hash, metrics::ICON, &theme))
            .child(t!("chan-no-channel"));
        v_flex().size_full().child(header).child({
            let (title, text) = empty_text(connected);
            style::centered_empty(LucideIcon::MessagesSquare, title, text, cx)
        })
    }
}

/// A note that stands in for the posts, just above the composer.
fn above_composer(note: impl IntoElement, theme: &UiTheme) -> gpui_kit::Div {
    div()
        .size_full()
        .flex()
        .items_end()
        .justify_center()
        .p(theme.space(6.))
        .pb(theme.space(8.))
        .child(
            div()
                .max_w(scaled(theme, metrics::EMPTY_MAX_WIDTH))
                .child(note),
        )
}

/// `element` faded while its split pane lacks focus (#2160).
fn dim(dimmed: bool, element: impl IntoElement) -> gpui_kit::AnyElement {
    if dimmed {
        div()
            .flex_shrink_0()
            .w_full()
            .opacity(0.55)
            .child(element)
            .into_any_element()
    } else {
        element.into_any_element()
    }
}

/// What the view says with no channel open: that none is picked once a
/// server's sidebar is up, else that Matty is not connected yet.
fn empty_text(connected: bool) -> (SharedString, SharedString) {
    if connected {
        let keys = actions::shortcut_for("Quick switcher").unwrap_or_default(); // i18n-ignore: keymap row label
        (
            t!("chan-no-channel"),
            t!("chan-no-channel-detail", keys = keys.to_string()),
        )
    } else {
        (t!("chan-not-connected"), t!("chan-not-connected-detail"))
    }
}

impl ChannelView {
    pub(crate) fn any_dialog_open(&self, cx: &gpui_kit::App) -> bool {
        self.shared_dialog_open(cx)
            || self.edit.read(cx).handle.is_open()
            || self.banner_edit.read(cx).handle.is_open()
            || self.jump_date.read(cx).is_open()
            || self.notifications.read(cx).handle.is_open()
            || self.add_members.read(cx).handle.is_open()
            || self.leave.is_open()
            || self.channel_wide.is_open()
            || self.persistent.is_open()
            || self.archive.is_open()
            || self.convert.is_open()
    }

    fn render_dialogs(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        div()
            .children(self.shared_dialogs(window, cx))
            .child(self.delete_dialog(window, cx))
            .child(self.edit_dialog(window, cx))
            .child(self.banner_dialog(window, cx))
            .child(self.notifications_dialog(window, cx))
            .child(self.add_members_dialog(window, cx))
            .child(self.leave_dialog(window, cx))
            .child(self.channel_wide_dialog(window, cx))
            .child(self.persistent_dialog(window, cx))
            .child(self.archive_dialog(window, cx))
            .child(self.convert_dialog(window, cx))
            .into_any_element()
    }
}

impl Render for ChannelView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::perf::drew(crate::perf::Drawn::Channel);
        self.composer_cap = style::composer_cap(window, self.previewing);
        self.watch_relative_times(cx);
        self.pick_jumped(window, cx);
        let theme = UiTheme::read(cx).clone();
        let root = v_flex()
            .key_context(actions::CHANNEL_VIEW)
            .size_full()
            .min_w_0()
            .bg(theme.colors.background)
            .on_action(cx.listener(|this, _: &actions::FindInChannel, window, cx| {
                this.open_find(window, cx)
            }))
            // Escape ends an edit or a selection first; only then does it
            // reach the window, which marks the channel read (#147).
            .on_action(cx.listener(|this, _: &MarkChannelRead, window, cx| {
                if this.picking.is_some() {
                    this.stop_picking(window, cx);
                } else if this.find.is_some() {
                    this.close_find(window, cx);
                } else if this.editing.is_some() {
                    this.cancel_edit(window, cx);
                } else if this.selection.is_some() {
                    this.select_row(None, window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .on_action(
                cx.listener(|this, _: &FocusComposer, window, cx| this.focus_composer(window, cx)),
            )
            .on_action(cx.listener(|this, _: &actions::ReactToLastMessage, _, cx| {
                this.react_to_last_message(cx)
            }))
            .on_action(cx.listener(|this, _: &actions::GoToMyLastMessage, _, cx| {
                this.go_to_my_last_message(cx)
            }))
            .on_action(cx.listener(|this, _: &actions::JumpToNewMessages, _, cx| {
                this.jump_to_new_messages(cx)
            }));
        let Some(channel) = self.model.clone() else {
            return root.child(Self::empty(self.connected, cx));
        };
        let transcript_gen = self.transcript_gen;
        let transcript = self
            .transcript
            .get_or_insert_with(|| {
                let channel = cx.entity();
                cx.new(|cx| Transcript::new(channel, transcript_gen, cx))
            })
            .clone();
        let body = transcript.cached(gpui_kit::StyleRefinement::default().size_full());
        let overlay = crate::attachments::drop_overlay(
            "channel.drop",
            crate::attachments::drop_title(&channel.name, channel.kind.is_direct()),
            t!("chan-drop"),
            crate::attachments::preview_drop(),
            cx,
        );
        let width = self.list_width.clone();
        let pane_width = width.get();
        let view = cx.entity().downgrade();
        self.takes_drops(root.relative(), channel.writable(), cx)
            .on_prepaint(move |bounds, _, cx| {
                let painted = f32::from(bounds.size.width);
                if (width.get() - painted).abs() >= 1. {
                    width.set(painted);
                    view.update(cx, |this, cx| this.notify_posts(cx)).ok();
                }
            })
            .child(PanePart::draw(
                &mut self.above,
                pane_width,
                window,
                cx,
                Self::render_above,
            ))
            .child(transcript_area(
                body,
                self.picker_open && self.picker_at.is_none(),
            ))
            .child(PanePart::draw(
                &mut self.below,
                pane_width,
                window,
                cx,
                Self::render_below,
            ))
            .children(overlay)
            .children(self.post_picker(window, cx))
            // The shared post menu; it opens at the pointer.
            .child(crate::pointer_menu::host(
                &self.menu,
                t!("chan-message-actions"),
            ))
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
            .child(self.lightbox(window, cx))
            .child(self.schedule_dialog.clone())
            .child(self.jump_date.clone())
            .child(self.links_dialog.clone())
            .child(self.remind_dialog.clone())
    }
}

/// A click dismissing the composer's picker must not also open a thread,
/// link or day picker underneath it. Leave wheel events with the list.
pub(crate) fn transcript_area(body: impl IntoElement, picking: bool) -> impl IntoElement {
    div().relative().fill_h().child(body).when(picking, |area| {
        area.child(div().absolute().inset_0().block_mouse_except_scroll())
    })
}

/// Live draft character/word counter isolated as its own view so typing never
/// redraws `ChannelView` or `Transcript`.
#[derive(PartialEq)]
struct DraftCounter {
    len: usize,
    words: usize,
    max: usize,
}

impl DraftCounter {
    fn new() -> Self {
        Self {
            len: 0,
            words: 0,
            max: DEFAULT_MAX_POST_SIZE,
        }
    }

    fn is_shown(len: usize, max: usize) -> bool {
        len > max || len + max / 10 >= max || len >= LONG_DRAFT
    }

    fn set(&mut self, len: usize, words: usize, max: usize, cx: &mut Context<Self>) {
        let was = std::mem::replace(self, Self { len, words, max });
        if was != *self && (Self::is_shown(was.len, was.max) || Self::is_shown(len, max)) {
            cx.notify();
        }
    }
}

impl Render for DraftCounter {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(count) = length_count(self.len, self.max, cx) {
            return count.into_any_element();
        }
        if self.len < LONG_DRAFT {
            return div().into_any_element();
        }
        div()
            .text_color(UiTheme::read(cx).colors.muted_foreground)
            .child(t!(
                "chan-draft-count",
                words = self.words,
                characters = self.len
            ))
            .into_any_element()
    }
}

/// "15900 / 16383" once a draft of `len` characters nears the longest
/// message, and in red past it.
pub(crate) fn length_count(len: usize, max: usize, cx: &App) -> Option<gpui_kit::Div> {
    let theme = UiTheme::read(cx);
    (len + max / 10 >= max).then(|| {
        div()
            .text_color(if len > max {
                theme.colors.destructive
            } else {
                theme.colors.muted_foreground
            })
            .child(format!("{len} / {max}"))
    })
}

/// A [`ChannelView`]'s messages as a view of their own, drawn from the
/// channel view's state. GPUI reuses a cached view's last frame until that
/// view is notified, so this one follows transcript-affecting notifies of
/// the channel view, skipping composer-only and dialog-only redraws (#818).
pub struct Transcript {
    channel: gpui_kit::WeakEntity<ChannelView>,
    last_gen: u64,
    _follow: gpui_kit::Subscription,
}

impl Transcript {
    fn new(channel: Entity<ChannelView>, last_gen: u64, cx: &mut Context<Self>) -> Self {
        Self {
            last_gen,
            _follow: cx.observe(&channel, |this, channel, cx| {
                let current = channel.read(cx).transcript_gen;
                if current != this.last_gen {
                    this.last_gen = current;
                    cx.notify();
                }
            }),
            channel: channel.downgrade(),
        }
    }
}

impl Render for Transcript {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(channel) = self.channel.upgrade() else {
            return div().into_any_element();
        };
        crate::perf::drew(crate::perf::Drawn::Transcript);
        channel.update(cx, |this, cx| this.transcript_body(window, cx))
    }
}

impl ChannelView {
    /// The channel's header, and the bars under it.
    fn render_above(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        crate::perf::drew(crate::perf::Drawn::Above);
        let Some(channel) = self.model.clone() else {
            return div().into_any_element();
        };
        let compact = self.compact(UiTheme::read(cx));
        v_flex()
            .w_full()
            .child({
                let header = self.header(&channel, compact, cx);
                let frame =
                    crate::chrome::conversation_frame(self.chrome, header, compact, window, cx);
                dim(self.dimmed, frame)
            })
            .children(Self::banner(&channel, cx))
            .when(
                (!compact || self.bookmarks_open) && self.bookmarks.read(cx).shows(&channel.id),
                |view| view.child(self.bookmarks.clone()),
            )
            .children(self.find_bar(cx))
            .children(self.spotlight_bar(cx))
            .into_any_element()
    }

    /// The composer, and the lines around it.
    fn render_below(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        crate::perf::drew(crate::perf::Drawn::Below);
        let Some(channel) = self.model.clone() else {
            return div().into_any_element();
        };
        v_flex()
            .w_full()
            .children(self.failed_bar(cx))
            .map(|view| {
                let typing = |cx: &mut Context<Self>| {
                    typing_line(&channel.typing, cx)
                        .children(self.written_meanwhile_hint(cx))
                        .relative()
                        .child(crate::link_status::over_line(
                            &self.link_status,
                            UiTheme::read(cx).space(4.),
                            cx,
                        ))
                };
                if !channel.writable() {
                    view.child(Self::archived_note(&channel, cx))
                        .child(typing(cx))
                } else {
                    let schedule = (!self.burn
                        && self.can_send()
                        && self.draft_len > 0
                        && crate::priority::Features::read(cx).scheduled)
                        .then(|| cx.entity().downgrade());
                    view.children(
                        dm_notes(&channel, schedule, cx).map(|notes| {
                            centered_row(centered_width(cx), notes.into_any_element())
                        }),
                    )
                    .map(|view| match self.picking_bar(cx) {
                        Some(bar) => view
                            .child(centered_row(centered_width(cx), bar.into_any_element()))
                            .child(typing(cx)),
                        None => view
                            .child(dim(
                                self.dimmed,
                                centered_row(
                                    centered_width(cx),
                                    self.composer(window, cx).into_any_element(),
                                ),
                            ))
                            .child(centered_row(
                                centered_width(cx),
                                self.composer_footer(&channel, cx).into_any_element(),
                            )),
                    })
                }
            })
            .into_any_element()
    }

    /// The day of the messages at the top of the transcript, floating
    /// there while the reader scrolls back through older days (#1546),
    /// as the official clients show it. It fades a moment after the
    /// scrolling stops, and stays away at the newest messages and while
    /// the Back pill takes its place.
    fn floating_day(&mut self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let list = self.list.read(cx);
        let top = list.logical_scroll_top();
        let scrolled_up = list.is_scrolled_up();
        let at = (top.item_ix, top.offset_in_item);
        let moved = self
            .day_scroll_top
            .replace(at)
            .is_some_and(|before| before != at);
        if moved {
            crate::link_status::scrolled(&self.link_status, cx);
        }
        if moved && scrolled_up {
            self.day_shown = true;
            self._day_hide = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(1500))
                    .await;
                this.update(cx, |this, cx| {
                    this.day_shown = false;
                    this.notify_posts(cx);
                })
                .ok();
            }));
        }
        if !(self.day_shown || self.day_hovered) || !scrolled_up || self.jumped_from.is_some() {
            return None;
        }
        let label = day_above(&self.rows, top.item_ix, top.offset_in_item > px(0.))?;
        let theme = UiTheme::read(cx).clone();
        let background = theme.colors.background;
        // A band of the page's color behind the pill, fading out below it,
        // so the pill never sits on code or quotes (#2149). It takes no
        // pointer: the rows under it still hover.
        Some(
            v_flex()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .child(
                    div()
                        .h(theme.space(9.))
                        .bg(background)
                        .flex()
                        .justify_center()
                        .pt(theme.space(1.5))
                        .child(self.floating_day_pill(label, &theme, cx)),
                )
                .child(div().h(theme.space(3.)).bg(gpui_kit::linear_gradient(
                    180.,
                    gpui_kit::linear_color_stop(background, 0.),
                    gpui_kit::linear_color_stop(background.opacity(0.), 1.),
                ))),
        )
    }

    /// The floating date itself: a click opens Jump to date.
    fn floating_day_pill(
        &self,
        label: SharedString,
        theme: &UiTheme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        div().child(
            h_flex()
                .id("channel.floating-day")
                // The message under it neither hovers nor opens.
                .occlude()
                .role(gpui_kit::Role::Button)
                .aria_label(t!("chan-day-jump", day = label.to_string()))
                .cursor_pointer()
                // It stays while the pointer is on it, to be clicked.
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    this.day_hovered = *hovered;
                    this.notify_posts(cx);
                }))
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.day_hovered = false;
                    this.open_jump_date(window, cx);
                }))
                .px(theme.space(3.))
                .h(theme.space(6.))
                .rounded_full()
                .border_1()
                .border_color(theme.colors.border)
                .bg(theme.colors.background)
                .text_size(theme.text(12.))
                .font_weight(gpui_kit::FontWeight::MEDIUM)
                .text_color(theme.colors.foreground)
                .child(label),
        )
    }

    /// "Back to where you were" over the top of the list after a jump
    /// (#1506).
    fn back_pill(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        self.jumped_from.as_ref()?;
        let theme = UiTheme::read(cx).clone();
        Some(
            div()
                .absolute()
                .top(theme.space(3.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    Button::new("channel.jump-back")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .rounded_full()
                        .shadow_md()
                        .bg(theme.colors.background)
                        .aria_label(t!("chan-jump-back"))
                        .child(glyph(
                            LucideIcon::ArrowLeft,
                            metrics::ICON_SMALL,
                            theme.colors.foreground,
                            &theme,
                        ))
                        .child(t!("chan-jump-back"))
                        .on_click(cx.listener(|this, _, _, cx| this.jump_back(cx))),
                ),
        )
    }

    /// What [`Transcript`] draws: the messages, or what stands in for them.
    fn transcript_body(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let Some(channel) = self.model.clone() else {
            return div().into_any_element();
        };
        // Scrolling redraws this view without changing the posts. Rc::make_mut
        // detaches weak pointers even for an edit with no other strong owner.
        // A weak key also avoids forcing a clone of the entire channel on edit.
        if !std::ptr::eq(self.menus_for.as_ptr(), Rc::as_ptr(&channel)) {
            self.action_menus
                .sync(&channel.posts, window, cx, |_, choice, cx| {
                    cx.emit(PostEvent::PostAction(choice).into())
                });
            self.menus_for = Rc::downgrade(&channel);
        }
        // Back at the end, everything has been seen.
        if self.unseen > 0 && !self.list.read(cx).is_scrolled_up() {
            self.unseen = 0;
        }
        self.watch_sends(cx);
        self.prune_seen_mentions();
        self.mentions_beside = self.mentions_beside_next_unread(cx);
        let trying = self.first_load == FirstLoad::Trying;
        if (channel.loading || trying) && channel.posts.is_empty() {
            Self::loading(cx).into_any_element()
        } else if channel.posts.is_empty() && channel.offline {
            Self::offline_channel(&channel, cx).into_any_element()
        } else if channel.posts.is_empty() && self.first_load == FirstLoad::Failed {
            Self::failed_channel(cx).into_any_element()
        } else if channel.posts.is_empty() {
            Self::empty_channel(&channel, cx).into_any_element()
        } else {
            self.shown_posts = true;
            if !channel.loading {
                self.check_newest(window, cx);
                // Prefetch only away from the tail. Keep the History row's
                // own request for short lists and jumps straight to the top.
                let list = self.list.read(cx);
                if !self.history.at_start
                    && !self.history.loading_newer
                    && list.logical_scroll_top().item_ix <= HISTORY_PREFETCH_ROWS
                    && !list.is_following_tail()
                {
                    self.request_older(cx);
                }
            }
            // Back at the newest messages by hand: nothing to go back to,
            // once the jump's own scroll has settled (its tint shows).
            if self.jumped_from.is_some()
                && self.permalink.is_none()
                && self.pending_jump.is_none()
                && self.history.at_end
                && !self.list.read(cx).is_scrolled_up()
            {
                self.jumped_from = None;
            }
            let transcript_bounds = self.transcript_bounds.clone();
            div()
                .size_full()
                .on_prepaint(move |bounds, _, _| transcript_bounds.set(bounds))
                .relative()
                .child(self.link_status.read(cx).area())
                .child(self.transcript(&channel, cx))
                .when_some(self.floating_day(cx), |list, day| list.child(day))
                .when_some(self.back_pill(cx), |list, pill| list.child(pill))
                .when_some(self.mentions_pill(cx), |list, pill| list.child(pill))
                .into_any_element()
        }
    }
}

/// `child`, prepainted and painted only if `visible` says so when its turn
/// comes, after the elements before it: for an overlay that depends on
/// where the rows above it land in this very frame. It always takes its
/// layout, so it must not take room (an absolute overlay).
struct PaintWhen {
    visible: Box<dyn Fn() -> bool>,
    child: gpui_kit::AnyElement,
}

impl PaintWhen {
    fn new(visible: impl Fn() -> bool + 'static, child: impl IntoElement) -> Self {
        Self {
            visible: Box::new(visible),
            child: child.into_any_element(),
        }
    }
}

impl gpui_kit::Element for PaintWhen {
    type RequestLayoutState = ();
    type PrepaintState = bool;

    fn id(&self) -> Option<gpui_kit::ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&gpui_kit::GlobalElementId>,
        _: Option<&gpui_kit::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (gpui_kit::LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&gpui_kit::GlobalElementId>,
        _: Option<&gpui_kit::InspectorElementId>,
        _: gpui_kit::Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let visible = (self.visible)();
        if visible {
            self.child.prepaint(window, cx);
        }
        visible
    }

    fn paint(
        &mut self,
        _: Option<&gpui_kit::GlobalElementId>,
        _: Option<&gpui_kit::InspectorElementId>,
        _: gpui_kit::Bounds<Pixels>,
        _: &mut (),
        visible: &mut bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        if *visible {
            self.child.paint(window, cx);
        }
    }
}

/// A channel's name in its header: cut short with an ellipsis when the
/// header is too narrow for it, as a group message's list of names often
/// is, and whole in a tooltip.
fn name_title(name: &SharedString) -> impl IntoElement + use<> {
    use crate::ui::tooltip::AnchoredTooltip as _;
    let full = name.clone();
    div()
        .id("channel.header.name")
        .relative()
        .min_w_0()
        .truncate()
        .child(name.clone())
        .anchored_tooltip(move |_, cx| crate::ui::tooltip::text_tooltip(full.clone(), cx))
}

/// A direct message's header beside the name: the other person's custom
/// status and the time where they are (#221); `None` when neither is known.
fn person_details(person: &crate::profile::UserProfile, cx: &App) -> Option<gpui_kit::Div> {
    let theme = UiTheme::read(cx).clone();
    let muted = theme.colors.muted_foreground;
    let time = person.time_zone.as_ref().and_then(|zone| {
        crate::profile::local_time(zone, crate::settings::ClockFormat::current(cx))
    });
    let last_online = person
        .last_active
        .filter(|_| crate::priority::Features::read(cx).last_active)
        .and_then(|at| crate::profile::last_online(at.get(), &crate::clock::now()));
    if person.status.is_none() && time.is_none() && last_online.is_none() {
        return None;
    }
    Some(
        row(&theme, 3.)
            .min_w_0()
            .flex_shrink(style::YIELD_FIRST)
            .overflow_hidden()
            .pl(theme.space(2.))
            .border_l(style::hairline())
            .border_color(theme.colors.border)
            .text(style::UI, muted, &theme)
            .children(person.status.as_ref().map(|status| {
                row(&theme, 1.5)
                    .min_w_0()
                    .child(crate::custom_status::emoji(
                        &status.emoji,
                        scaled(&theme, metrics::ICON_SMALL),
                        cx,
                    ))
                    .child(one_line(status.text.clone()))
            }))
            .children(time.map(|time| {
                row(&theme, 1.)
                    .flex_shrink_0()
                    .child(glyph(LucideIcon::Clock, metrics::ICON_SMALL, muted, &theme))
                    .child(t!("chan-local-time", time = time.to_string()))
            }))
            .children(
                // Gives way first when the bar is narrow, rather than
                // running under the buttons on the right.
                last_online.map(|label| one_line(label)),
            ),
    )
}

/// Reactions share this picker but never offer GIFs.
pub(crate) fn composer_emoji<F: Fn(&bool, &mut Window, &mut App) + 'static>(
    picker: &Entity<EmojiPickerState>,
    gifs: &Entity<crate::gifs::ComposerGifs>,
    reacting: bool,
    open: bool,
    change: F,
    cx: &App,
) -> Option<impl IntoElement + use<F>> {
    let features = crate::priority::Features::read(cx);
    if features.no_emoji_picker && !features.gifs {
        return None;
    }
    let picker = picker.clone();
    let gifs = gifs.clone();
    let button = format_bar::tool(
        "composer.emoji",
        t!("chan-emoji"),
        LucideIcon::FaceSlightlySmiling,
        UiTheme::read(cx),
    );
    Some(
        popover("composer.emoji.popover")
            .open(open)
            .offset(px(6.))
            .trigger_with(move |_, _, _| {
                style::tipped_when(
                    !open,
                    actions::tooltip_text(&t!("chan-emoji"), "Emoji picker"),
                    button,
                )
                .into_any_element()
            })
            .on_open_change(change)
            .content(move |_, window, cx| {
                composer_emoji_popup(&picker, &gifs, reacting, window, cx)
            }),
    )
}

/// The composer's emoji picker, with the Emojis and GIFs tabs when the
/// server offers GIFs (#958). The picker showing keeps focus.
pub(crate) fn composer_emoji_popup(
    picker: &Entity<EmojiPickerState>,
    gifs: &Entity<crate::gifs::ComposerGifs>,
    reacting: bool,
    window: &mut Window,
    cx: &mut App,
) -> gpui_kit::AnyElement {
    if reacting || !crate::gifs::enabled(cx) {
        picker.update(cx, |picker, cx| picker.open(window, cx));
        return emoji_popup(EmojiPicker::new(picker).bordered(false), cx).into_any_element();
    }
    if gifs.read(cx).showing() {
        gifs.update(cx, |gifs, cx| gifs.open(window, cx));
    } else {
        picker.update(cx, |picker, cx| picker.open(window, cx));
    }
    emoji_popup(crate::gifs::ComposerGifs::popup(gifs, picker, cx), cx).into_any_element()
}

/// The picker's popover surface: gpuicn's popover colors and shadow around
/// the borderless picker.
pub(crate) fn emoji_popup<E: IntoElement>(picker: E, cx: &App) -> impl IntoElement + use<E> {
    let theme = UiTheme::read(cx);
    div()
        .rounded(theme.radius.xl)
        .border_1()
        .border_color(theme.colors.foreground.opacity(0.1))
        .bg(theme.colors.popover)
        .shadow(theme.shadows.md.to_vec())
        .overflow_hidden()
        .child(picker)
}

/// What the typing line says for `names`: "Ana is typing…", "Ana and Ben
/// are typing…", "Several people are typing…", or nothing.
pub(crate) fn typing_text(names: &[SharedString]) -> String {
    let first = |name: &SharedString| name.split(' ').next().unwrap_or(name).to_string();
    match names {
        [] => String::new(),
        [one] => t!("chan-typing-one", name = first(one)).to_string(),
        [one, two] => t!("chan-typing-two", first = first(one), second = first(two)).to_string(),
        _ => t!("chan-typing-many").to_string(),
    }
}

/// The hours the official client counts as late where the other person
/// is: from 10 PM to 6 AM.
const LATE_FROM: i8 = 22;
const LATE_UNTIL: i8 = 6;

/// Whether `hour` (0 to 23) is late at night.
pub(crate) fn late_hour(hour: i8) -> bool {
    !(LATE_UNTIL..LATE_FROM).contains(&hour)
}

/// Above a direct message's composer, as the official client: that the
/// other person is on Do Not Disturb, and the time where they are when it
/// is late there (#1286). `None` when neither applies, for a bot, and in
/// a note to self.
///
/// With `schedule`, the late line offers to send at the next 09:00 where
/// they are (#1866).
fn dm_notes(
    channel: &ChannelModel,
    schedule: Option<gpui_kit::WeakEntity<ChannelView>>,
    cx: &App,
) -> Option<gpui_kit::Div> {
    let person = channel.person.as_deref()?;
    if person.own || person.tag == Some(crate::profile::AuthorTag::Bot) {
        return None;
    }
    let theme = UiTheme::read(cx).clone();
    let dnd = person.presence == crate::sidebar::Presence::Dnd;
    let away = person.presence == crate::sidebar::Presence::OutOfOffice;
    let late = person.time_zone.as_ref().and_then(|zone| {
        let now = jiff::Timestamp::now().to_zoned(jiff::tz::TimeZone::get(zone).ok()?);
        late_hour(now.hour()).then(|| {
            crate::settings::ClockFormat::current(cx)
                .format(now.hour() as u16 * 60 + now.minute() as u16)
        })
    });
    let morning = schedule.filter(|_| late.is_some()).and_then(|view| {
        let zone = person.time_zone.as_deref()?;
        let at = crate::scheduled::their_morning(zone, jiff::Timestamp::now())?;
        let clock = crate::settings::ClockFormat::current(cx);
        let time = crate::scheduled::time_in(zone, at, clock)?;
        Some(
            Button::new("composer.schedule-their-morning")
                .variant(ButtonVariant::Link)
                .size(ButtonSize::Xs)
                .label(t!(
                    "chan-dm-late-schedule",
                    time = time,
                    user = person.display_name.to_string()
                ))
                .on_click(move |_, window, cx| {
                    view.update(cx, |this, cx| this.schedule(at, window, cx))
                        .ok();
                }),
        )
    });
    let name = person.display_name.to_string();
    let muted = theme.colors.muted_foreground;
    let line = |icon: LucideIcon, color: gpui_kit::Rgba, note: SharedString| {
        row(&theme, 1.5)
            .text(style::META, muted, &theme)
            .child(glyph(icon, metrics::ICON_SMALL, color, &theme))
            .child(note)
    };
    let mut notes = Vec::new();
    if dnd {
        let red = theme.colors.destructive;
        let note = t!("chan-dm-dnd", name = name.clone());
        notes.push(line(LucideIcon::CircleMinus, red, note));
    }
    if away {
        let note = t!("chan-dm-ooo", name = name.clone());
        notes.push(line(LucideIcon::Plane, muted, note));
    }
    if let Some(time) = late {
        let note = t!("chan-dm-late", name = name, time = time);
        notes.push(line(LucideIcon::Moon, muted, note).children(morning));
    }
    (!notes.is_empty()).then(|| {
        col(&theme, 0.5)
            .px(theme.space(4.))
            .pb(theme.space(1.))
            .children(notes)
    })
}

/// The typing line under the composer (#137), as in Mattermost. It is the
/// composer's bottom margin, so it keeps its height when nobody is typing
/// and the transcript does not jump, and no empty strip sits between the
/// last message and the composer (#678).
pub(crate) fn typing_line(names: &[SharedString], cx: &App) -> gpui_kit::Div {
    let theme = UiTheme::read(cx);
    row(theme, 2.)
        .flex_shrink_0()
        .h(scaled(theme, metrics::TYPING_LINE))
        .px(theme.space(4.))
        .muted(theme)
        .when(crate::settings::get(cx).show_typing, |line| {
            line.child(one_line(typing_text(names)))
        })
}

/// The line under a composer: who is typing, then `trailing` at the right
/// end. Help moved into the formatting bar (#2156), so the line is only as
/// tall as the typing line it extends.
pub(crate) fn composer_footer(
    names: &[SharedString],
    trailing: Vec<gpui_kit::AnyElement>,
    cx: &App,
) -> gpui_kit::Div {
    let theme = UiTheme::read(cx);
    typing_line(names, cx).child(row(theme, 2.).ml_auto().flex_none().children(trailing))
}

/// The notices about the channel above a composer (scheduled messages,
/// a held send, an old draft, a note, who it reaches, their time) as one
/// header: they share a line while they fit and wrap when they don't,
/// instead of a strip each (#2156).
fn status_header(
    notices: impl IntoIterator<Item = Option<gpui_kit::AnyElement>>,
    cx: &App,
) -> gpui_kit::Div {
    let theme = UiTheme::read(cx);
    h_flex()
        .flex_wrap()
        .gap_x(theme.space(4.))
        .min_w_0()
        .children(notices.into_iter().flatten())
}

/// `@here`, `@channel` and `@all`, after the people, as the webapp offers
/// them in a channel.
fn group_mentions(query: &str) -> Vec<ComposerSuggestion> {
    CHANNEL_WIDE
        .iter()
        .filter(|name| name.starts_with(query))
        .map(|name| {
            let what = if *name == "here" {
                t!("chan-mention-here")
            } else {
                t!("chan-mention-channel")
            };
            ComposerSuggestion::new(format!("@{name}"), format!("@{name}"))
                .description(what)
                .icon(LucideIcon::Users)
        })
        .collect()
}

/// Adds the user's own mention lists (#1693) whose name starts with
/// `query` to `found`. A person or group of the same name wins, since the
/// server would mention them.
pub(crate) fn with_mention_lists(
    mut found: Vec<ComposerSuggestion>,
    query: &str,
    lists: &[crate::settings::MentionList],
    user_groups: &[matty_api::models::Group],
) -> Vec<ComposerSuggestion> {
    let query = query.to_lowercase();
    let lists: Vec<ComposerSuggestion> = lists
        .iter()
        .filter(|list| list.name.starts_with(&query))
        .filter(|list| {
            let handle = format!("@{}", list.name); // i18n-ignore
            !found.iter().any(|shown| shown.value.as_ref() == handle)
                && !user_groups
                    .iter()
                    .any(|group| group.name.eq_ignore_ascii_case(&list.name))
        })
        .take(3)
        .map(|list| {
            ComposerSuggestion::new(list.mentions(), format!("@{}", list.name)) // i18n-ignore
                .description(t!("chan-suggest-list-people", count = list.people.len()))
                .icon(LucideIcon::Users)
                .section(t!("chan-suggest-lists"))
        })
        .collect();
    found.extend(lists);
    found
}

/// The `@` name a composer last asked the server about, and the answer.
pub(crate) type PeopleAsk = matty_model::mentions::PeopleAsk<UserProfile>;

/// Suggestions for a composer trigger (PLAN §4.3): `@` people from `local`
/// then the server's matches, plus the group mentions in a channel; `~`
/// channels from the sidebar; `:` emoji from the catalog and the server's
/// custom emoji once two characters narrow it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn composer_suggestions<'a>(
    trigger: char,
    query: &str,
    local: impl Iterator<Item = &'a UserProfile>,
    people: &'a PeopleAsk,
    directory: &[ChannelRow],
    others: &[ChannelRow],
    groups: bool,
    user_groups: &[matty_api::models::Group],
    frequent: &[SharedString],
    custom_emoji: &[String],
    clock: Option<&SuggestClock>,
) -> Vec<ComposerSuggestion> {
    const LIMIT: usize = 8;
    let query = query.to_lowercase();
    match trigger {
        '@' => {
            // The groups keep their rows even when many people match: user
            // groups (#1057), then @here, @channel and @all.
            // Each kind under its heading, as Mattermost groups them.
            let mut mentions: Vec<ComposerSuggestion> =
                crate::user_groups::suggestions(user_groups, &query, 3)
                    .into_iter()
                    .map(|group| group.section(t!("chan-suggest-groups")))
                    .collect();
            if groups {
                mentions.extend(
                    group_mentions(&query)
                        .into_iter()
                        .map(|group| group.section(t!("chan-suggest-special"))),
                );
            }
            // Local people first, then whoever the server found, each once.
            let local: Vec<&UserProfile> = local.collect();
            let members: HashSet<SharedString> = local
                .iter()
                .map(|profile| profile.username.clone())
                .collect();
            let mut seen = HashSet::new();
            let mut found = people_suggestions(
                local
                    .into_iter()
                    .chain(people.matches(&query))
                    .filter(|profile| seen.insert(profile.username.clone())),
                &query,
                LIMIT - mentions.len(),
                clock,
            );
            // Members before the others, keeping each one's order.
            let other = |suggestion: &ComposerSuggestion| {
                let username = suggestion.value.strip_prefix('@');
                !username.is_some_and(|username| members.contains(username))
            };
            found.sort_by_key(other);
            for suggestion in &mut found {
                suggestion.section = Some(if other(suggestion) {
                    t!("chan-suggest-others")
                } else {
                    t!("chan-suggest-members")
                });
            }
            found.extend(mentions);
            found
        }
        '~' => {
            let matches = |row: &&ChannelRow| {
                !row.kind.is_direct() && channel_matches(&query, &row.name, row.handle.as_deref())
            };
            let suggestion = |row: &ChannelRow, section: SharedString| {
                // Mattermost links `~url-name`, not the display name.
                let handle = row.handle.as_ref().unwrap_or(&row.name);
                ComposerSuggestion::new(format!("~{handle}"), row.name.clone())
                    .description(format!("~{handle}"))
                    .icon(match row.kind {
                        ChannelKind::Private => LucideIcon::Lock,
                        _ => LucideIcon::Hash,
                    })
                    .section(section)
            };
            // The user's channels, then the team's other public ones, each
            // under its heading as Mattermost's do.
            let mut found: Vec<ComposerSuggestion> = directory
                .iter()
                .filter(matches)
                .take(LIMIT)
                .map(|row| suggestion(row, t!("chan-suggest-my-channels")))
                .collect();
            let room = LIMIT.saturating_sub(found.len()).max(3);
            found.extend(
                others
                    .iter()
                    .filter(|row| directory.iter().all(|mine| mine.id != row.id))
                    .filter(matches)
                    .take(room)
                    .map(|row| suggestion(row, t!("chan-suggest-other-channels"))),
            );
            found
        }
        // A custom emoji goes in as its `:name:`, which the post shows as
        // its image.
        ':' => crate::emoji::suggest(&query, LIMIT, frequent, custom_emoji)
            .into_iter()
            .map(|(name, glyph)| {
                let code = format!(":{name}:");
                ComposerSuggestion::new(glyph.unwrap_or_else(|| code.clone().into()), code)
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Now and the user's clock, for the availability a person suggestion
/// shows (#1516), and who the user mentioned lately, newest first, which
/// the people come in (#1892).
pub(crate) struct SuggestClock {
    now: jiff::Zoned,
    format: ClockFormat,
    mentioned: Vec<String>,
}

impl SuggestClock {
    pub(crate) fn now(cx: &App) -> Self {
        let settings = crate::settings::get(cx);
        let mentioned = settings
            .account
            .as_ref()
            .map(|account| settings.mentioned_lately(&account.data_key()))
            .unwrap_or_default();
        Self {
            now: crate::clock::now(),
            format: ClockFormat::current(cx),
            mentioned,
        }
    }
}

/// "Do not disturb", "Out of office", or "02:40 their time" when their
/// clock reads night and differs from the user's (#1516). Nothing for
/// anyone available, offline or unknown: only what would stop a ping
/// being seen.
fn availability(profile: &UserProfile, clock: &SuggestClock) -> Option<SharedString> {
    match profile.presence {
        crate::sidebar::Presence::Dnd => return Some(t!("chan-suggest-dnd")),
        crate::sidebar::Presence::OutOfOffice => return Some(t!("chan-suggest-ooo")),
        _ => {}
    }
    if profile.tag == Some(crate::profile::AuthorTag::Bot) {
        return None;
    }
    let zone = profile.time_zone.as_deref()?;
    let (minutes, _) =
        crate::profile::clock_elsewhere(zone, clock.now.time_zone(), clock.now.timestamp())?;
    (!(7 * 60..21 * 60).contains(&minutes))
        .then(|| t!("chan-suggest-night", time = clock.format.format(minutes)))
}

/// `@` suggestions from `profiles` for `query` (lowercase): a person
/// matches by username prefix or anywhere in the name the user's format
/// shows (#156). The row reads that name, with the username under it
/// when it says something more.
fn people_suggestions<'a>(
    profiles: impl Iterator<Item = &'a UserProfile>,
    query: &str,
    limit: usize,
    clock: Option<&SuggestClock>,
) -> Vec<ComposerSuggestion> {
    // A job title finds people too (#1745), after every name match.
    let kind = |profile: &UserProfile| {
        let full_name = profile.full_name.as_deref();
        person_match(
            query,
            &profile.username,
            [profile.display_name.as_ref()].into_iter().chain(full_name),
            profile.position.as_deref().unwrap_or_default(),
        )
    };
    let mut found: Vec<(u8, &UserProfile)> = profiles
        .filter_map(|profile| Some((kind(profile)?, profile)))
        .collect();
    // Within each kind of name match, who the user mentioned lately comes
    // first (#1892); an exact username still leads.
    let mentioned = clock.map_or(&[][..], |clock| &clock.mentioned);
    found.sort_by_key(|(kind, profile)| {
        if *kind == 2 {
            return (*kind, false, None);
        }
        let username = profile.username.to_lowercase();
        let lately = mentioned.iter().position(|name| *name == username);
        (*kind, username != query, Some(lately.unwrap_or(usize::MAX)))
    });
    let description = |profile: &UserProfile| {
        let who = if profile.display_name != profile.username {
            Some(format!("@{}", profile.username))
        } else {
            // Names show as usernames: the full name says who it is.
            profile.full_name.as_ref().map(ToString::to_string)
        };
        // Their job title after who they are (#1745), cut short so the
        // rest fits.
        let title = profile.position.as_deref().map(str::trim);
        let title = title.filter(|title| !title.is_empty()).map(|title| {
            if title.chars().count() > 32 {
                format!("{}…", title.chars().take(31).collect::<String>())
            } else {
                title.to_string()
            }
        });
        // The availability first: the popup cuts long lines.
        let away = clock.and_then(|clock| availability(profile, clock));
        let parts = [away.map(|away| away.to_string()), who, title];
        parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
    };
    found
        .into_iter()
        .take(limit)
        .map(|(_, profile)| {
            let suggestion = ComposerSuggestion::new(
                format!("@{}", profile.username),
                profile.display_name.clone(),
            );
            match description(profile) {
                text if text.is_empty() => suggestion,
                text => suggestion.description(text),
            }
        })
        .collect()
}

/// The day key sync sends for today's posts.
const TODAY: &str = "Today"; // i18n-ignore: a key, not shown as is

// What system lines say, matched to style and pick an icon for them.
// `transcript.rs` words most of them (`Verb::words`, `system_text`), so the
// two change together; the server words the rest.
const JOINED: &str = " joined the "; // i18n-ignore
const LEFT: &str = " left the "; // i18n-ignore
const ADDED: &str = " added to the "; // i18n-ignore
const REMOVED: &str = " removed from the "; // i18n-ignore
const ARCHIVED: &str = " archived the channel"; // i18n-ignore
const UNARCHIVED: &str = " unarchived the channel"; // i18n-ignore
const CHANGED: &str = " the channel "; // i18n-ignore
const BY: &str = " by "; // i18n-ignore

/// The words that end the people at the start of a system line and begin
/// what happened to them.
const SYSTEM_VERBS: [&str; 11] = [
    " joined the ",            // i18n-ignore: matched in system lines
    " left the ",              // i18n-ignore: matched in system lines
    " were added to the ",     // i18n-ignore: matched in system lines
    " added to the ",          // i18n-ignore: matched in system lines
    " was removed from the ",  // i18n-ignore: matched in system lines
    " were removed from the ", // i18n-ignore: matched in system lines
    " updated the channel ",   // i18n-ignore: matched in system lines
    " removed the channel ",   // i18n-ignore: matched in system lines
    " archived the channel",   // i18n-ignore: matched in system lines
    " unarchived the channel", // i18n-ignore: matched in system lines
    " was added to the ",      // i18n-ignore: matched in system lines
];

/// A system line in spans, `true` for the people: the names before the
/// verb, and whoever did an add ("… by Ada."). A line without a known verb
/// is one plain span.
fn system_spans(line: &str) -> Vec<(String, bool)> {
    let verbs = SYSTEM_VERBS
        .iter()
        .filter_map(|verb| Some((line.find(verb)?, verb)));
    let Some((at, verb)) = verbs.min_by_key(|(at, _)| *at) else {
        return vec![(line.to_owned(), false)];
    };
    let mut spans = vec![(line[..at].to_owned(), true)];
    let rest = &line[at..];
    let by = verb.ends_with(ADDED).then(|| rest.rfind(BY)).flatten();
    match by {
        Some(by) => {
            let actor = rest[by + 4..].trim_end_matches('.');
            spans.push((rest[..by + 4].to_owned(), false));
            spans.push((actor.to_owned(), true));
            if rest.ends_with('.') {
                spans.push((".".to_owned(), false));
            }
        }
        None => spans.push((rest.to_owned(), false)),
    }
    spans
}

/// The icon beside a system row: someone arrived, someone left, the
/// channel changed, or a mix.
fn system_icon(lines: &[&str]) -> LucideIcon {
    let kinds = [
        (JOINED, LucideIcon::UserPlus),
        (ADDED, LucideIcon::UserPlus),
        (LEFT, LucideIcon::UserMinus),
        (REMOVED, LucideIcon::UserMinus),
        (UNARCHIVED, LucideIcon::ArchiveRestore),
        (ARCHIVED, LucideIcon::Archive),
        (CHANGED, LucideIcon::Pencil),
    ];
    // The first verb is what happened; a new header after it is any text.
    let kind = |line: &&str| {
        let found = kinds
            .iter()
            .filter_map(|(verb, icon)| Some((line.find(verb)?, *icon)));
        let first = found.min_by_key(|(at, _)| *at);
        first.map_or(LucideIcon::Info, |(_, icon)| icon)
    };
    let mut kinds = lines.iter().map(kind);
    match kinds.next() {
        None => LucideIcon::Info,
        // The lines after are the rest of the new text.
        Some(LucideIcon::Pencil) => LucideIcon::Pencil,
        Some(first) if kinds.all(|other| other == first) => first,
        Some(_) => LucideIcon::Users,
    }
}

/// Whether "Hide message" (#1566) is on a post's menu: someone else's
/// message, as the hidden-person fold takes only those.
pub(crate) fn hideable(post: &Post) -> bool {
    !post.mine && matches!(post.kind, PostKind::Regular) && post.status == PostStatus::Sent
}

/// "Search for …" on a post's menu while words in it are selected
/// (#1557): the query, as one line and a phrase when it has spaces, and
/// a short form for the menu.
pub(crate) fn selection_search(selected: &str) -> Option<(String, String)> {
    const SHOWN: usize = 30;
    const LONGEST: usize = 200;
    let words: Vec<&str> = selected.split_whitespace().collect();
    let text: String = words
        .join(" ")
        .chars()
        .filter(|c| *c != '"')
        .take(LONGEST)
        .collect();
    let text = text.trim().to_owned();
    if text.is_empty() {
        return None;
    }
    let shown = if text.chars().count() > SHOWN {
        let cut: String = text.chars().take(SHOWN - 1).collect();
        format!("{}…", cut.trim_end())
    } else {
        text.clone()
    };
    // A phrase, or anything Mattermost would read as a modifier, such
    // as `from:ada` or `-flag`, is quoted.
    let query = if text.chars().any(|c| !c.is_alphanumeric()) {
        format!("\"{text}\"")
    } else {
        text
    };
    Some((query, shown))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_table_saves_as_csv_with_awkward_cells_quoted() {
        let body = "| City | Note |\n| --- | --- |\n| Paris, FR | say \"hi\" |\n| Oslo | cold |\n\nand\n\n| A |\n| - |\n| 1 |";
        let (csv, more) = super::table_csv(body).expect("a table");
        assert_eq!(
            csv,
            "City,Note\r\n\"Paris, FR\",\"say \"\"hi\"\"\"\r\nOslo,cold\r\n"
        );
        assert!(more);
        assert_eq!(super::table_csv("no table here"), None);
        // An empty cell in a one-column table is a row, not the table's end.
        assert_eq!(
            super::table_csv("| Name |\n| --- |\n| Ada |\n|  |\n| Grace |\n|  |"),
            Some(("Name\r\nAda\r\n\r\nGrace\r\n\r\n".to_owned(), false))
        );
    }

    #[test]
    fn counts_a_checklists_ticked_tasks() {
        let body = "Release:\n- [x] Bump\n- [ ] Tag\n  * [X] nested\n1. [ ] numbered\n```\n- [x] code\n```\n- [link](x)\n- [ ]not a task";
        assert_eq!(task_progress(body), Some((2, 4)));
        assert_eq!(task_progress("no tasks [ ] here"), None);
    }

    #[test]
    fn checklist_ticks_done_and_keeps_notes() {
        let item = |post: &str, text: &str, done, note: Option<&str>| ChecklistItem {
            post: SharedString::from(post.to_string()),
            text: text.into(),
            done,
            note: note.map(Into::into),
        };
        let items = [
            item("a", "Ship the release", false, Some(" before Friday ")),
            item("b", "Fix login", true, Some("  ")),
        ];
        let link = |post: &str| Some(format!("https://chat.example/t/pl/{post}"));
        assert_eq!(
            checklist(&items, link).as_deref(),
            Some(
                "- [ ] [Ship the release](https://chat.example/t/pl/a)\n  before Friday\n\
                 - [x] [Fix login](https://chat.example/t/pl/b)"
            )
        );
        assert_eq!(checklist(&items, |_| None), None);
    }

    #[test]
    fn a_titled_link_is_named_by_the_first_line() {
        let link = "https://chat.example.com/team/pl/abc";
        assert_eq!(
            titled_link("\n  Ship [beta] today?\nmore", link),
            format!("[Ship \\[beta\\] today?]({link})")
        );
        assert_eq!(titled_link("  ", link), link);
        let long = "word ".repeat(30);
        let titled = titled_link(&long, link);
        assert!(titled.starts_with("[word word"));
        assert!(titled.contains("…]("));
        assert_eq!(
            titled_link("deploy_prod is *done*", link),
            format!("[deploy\\_prod is \\*done\\*]({link})")
        );
        assert_eq!(
            titled_link("Fix http client timeout", link),
            format!("[Fix http client timeout]({link})")
        );
        assert_eq!(
            titled_link("Notes at https://example.com/x", link),
            format!("[Notes at]({link})")
        );
    }
    use super::*;
    use crate::attachments::AttachmentStatus;
    use crate::surface::LightboxItem;
    use crate::ui::composer::ComposerEvent;
    use gpui_kit::test::TestQueryExt as _;
    use gpui_kit::{
        Bounds, ElementId, Focusable as _, Modifiers, MouseButton, Pixels, Point, TestAppContext,
        VisualTestContext, point,
    };
    use std::path::PathBuf;

    /// A public channel "c" with one member and `posts`.
    fn small(posts: Vec<Post>) -> ChannelModel {
        ChannelModel {
            max_post_size: DEFAULT_MAX_POST_SIZE,
            id: "c".into(),
            name: "c".into(),
            kind: ChannelKind::Public,
            members: 1,
            posts,
            rights: ChannelRights {
                roles: false,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    /// The posts of a stand-in view, for [`copy_sources_belong_to_their_view`].
    struct ShownPosts(Vec<Post>);

    impl ShownPosts {
        fn find(&self, id: &str) -> Option<&Post> {
            self.0.iter().find(|post| post.id.as_ref() == id)
        }
    }

    /// A copy of a whole message looks its post up in the view that drew
    /// the row, so two views showing posts with one id each copy their own,
    /// and a view that goes (signed out, closed) leaves nothing behind.
    #[gpui_kit::test]
    fn copy_sources_belong_to_their_view(cx: &mut TestAppContext) {
        cx.update(|cx| crate::settings::SettingsStore::init(None, cx));
        let shown = |body: &str| {
            ShownPosts(vec![Post {
                body: body.to_string().into(),
                ..post("p1", "Today")
            }])
        };
        let first = cx.new(|cx| {
            register_copy_host(ShownPosts::find, cx);
            shown("**first** view")
        });
        let second = cx.new(|cx| {
            register_copy_host(ShownPosts::find, cx);
            shown("`second` view")
        });
        let (first_key, second_key) = (
            copy_source_key(&first.downgrade(), "p1"),
            copy_source_key(&second.downgrade(), "p1"),
        );
        let source = |key: &SharedString, cx: &mut TestAppContext| {
            cx.update(|cx| resolve_copy_source(key, cx).map(|copy| copy.source))
        };
        assert_eq!(source(&first_key, cx).as_deref(), Some("**first** view"));
        assert_eq!(source(&second_key, cx).as_deref(), Some("`second` view"));
        // A post the view no longer shows copies its rendered text.
        first.update(cx, |first, _| first.0.clear());
        assert_eq!(source(&first_key, cx), None);
        assert!(COPY_HOSTS.with_borrow(|hosts| hosts.contains_key(&first.entity_id().as_u64())));
        // A view that goes takes its entry with it, with no copy needed to
        // notice (as when a pop-out closes), and its rows copy their text.
        let gone = second.entity_id().as_u64();
        drop(second);
        // The next effect cycle releases it.
        cx.update(|_| {});
        assert!(!COPY_HOSTS.with_borrow(|hosts| hosts.contains_key(&gone)));
        assert_eq!(source(&second_key, cx), None);
    }

    /// A copy of a whole message takes its Markdown as written, with each
    /// post it quotes as a Markdown quote under its author and time.
    #[gpui_kit::test]
    fn a_whole_message_copies_its_markdown_and_its_quoted_posts(cx: &mut TestAppContext) {
        cx.update(|cx| crate::settings::SettingsStore::init(None, cx));
        let quoted = crate::embeds::QuotedPost {
            post_id: "q1".into(),
            channel_id: "town-square".into(),
            channel_name: "~Town Square".into(),
            author_id: "lena".into(),
            author: "Lena Fischer".into(),
            message: "Mockups are up.\n\n- light\n- dark".into(),
            time: 9 * 60 + 12,
            day: "Today".into(),
            ..Default::default()
        };
        let (copied, time) = cx.update(|cx| {
            (
                copy_source(
                    "See ```rust\nlet x = 1;\n```\nhttps://chat.example.com/team/pl/q1",
                    std::slice::from_ref(&quoted),
                    cx,
                ),
                crate::embeds::quoted_time(&quoted, cx).expect("a day"),
            )
        });
        assert_eq!(
            copied,
            format!(
                "See ```rust\nlet x = 1;\n```\nhttps://chat.example.com/team/pl/q1\n\n\
                 > **Lena Fischer** [{time}]:\n> Mockups are up.\n>\n> - light\n> - dark"
            )
        );
    }

    /// A quoted author whose display name has Markdown's special characters
    /// in it copies as that name, in bold, not as markup.
    #[gpui_kit::test]
    fn a_quoted_authors_name_is_escaped_in_the_copy(cx: &mut TestAppContext) {
        cx.update(|cx| crate::settings::SettingsStore::init(None, cx));
        for name in [
            "Ada *the* Countess",
            "snake_case_name",
            "[Ops] Sam `dev`",
            "~Lena~ \\o/",
        ] {
            let quoted = crate::embeds::QuotedPost {
                post_id: "q1".into(),
                channel_id: "town-square".into(),
                channel_name: "~Town Square".into(),
                author_id: "lena".into(),
                author: name.into(),
                message: "Mockups are up.".into(),
                time: 9 * 60 + 12,
                day: "Today".into(),
                ..Default::default()
            };
            let copied = cx.update(|cx| copy_source("", std::slice::from_ref(&quoted), cx));
            let header = copied.lines().next().unwrap();
            let doc = matty_markdown::parse(header);
            let matty_markdown::Block::BlockQuote(blocks) = &doc.blocks[0] else {
                panic!("{header:?} is a quote");
            };
            let [matty_markdown::Block::Paragraph(inlines)] = blocks.as_slice() else {
                panic!("{header:?} is one paragraph");
            };
            let matty_markdown::Inline::Strong(bold) = &inlines[0] else {
                panic!("{header:?} starts in bold");
            };
            let bold = matty_markdown::Document {
                blocks: vec![matty_markdown::Block::Paragraph(bold.clone())],
            };
            assert_eq!(matty_markdown::to_plain(&bold).trim(), name, "{header:?}");
        }
    }

    #[test]
    fn late_is_from_ten_at_night_until_six_in_the_morning() {
        let late: Vec<i8> = (0..24).filter(|hour| late_hour(*hour)).collect();
        assert_eq!(late, [0, 1, 2, 3, 4, 5, 22, 23]);
    }

    #[test]
    fn a_quote_marks_each_line_and_leaves_room_to_reply() {
        assert_eq!(quoted("", "one\n\ntwo"), "> one\n>\n> two\n\n");
        assert_eq!(quoted("see", "hi"), "\n\n> hi\n\n");
        assert_eq!(quoted("see\n", "hi"), "\n> hi\n\n");
        assert_eq!(quoted("> a\n\n", "hi"), "> hi\n\n");
    }

    #[test]
    fn a_copied_quote_names_its_source_and_links_it() {
        let quote = QuoteCopy {
            post: "p1".into(),
            quote: quoted("", "one\n\n```\ncode\n```").trim_end().to_string(),
            author: "Ada Lovelace".into(),
            when: "Tuesday, November 3, 2026 at 10:42".into(),
        };
        assert_eq!(
            quote.text(Some("https://chat.example.com/dev/pl/p1")),
            "> one\n>\n> ```\n> code\n> ```\n>\n> — Ada Lovelace, \
             [Tuesday, November 3, 2026 at 10:42](https://chat.example.com/dev/pl/p1)"
        );
        assert!(
            quote
                .text(None)
                .ends_with("— Ada Lovelace, Tuesday, November 3, 2026 at 10:42")
        );
    }

    #[test]
    fn a_mention_starts_a_word() {
        assert!(has_mention("thanks @ada"));
        assert!(has_mention("@ada.lovelace look"));
        assert!(has_mention("(@sam)"));
        assert!(!has_mention("mail ada@example.com"));
        assert!(!has_mention("an @ alone"));
        assert!(!has_mention("no mention"));
    }

    /// The hover bar offers the emoji picked most, topped up with the
    /// defaults, without repeats (#679).
    #[gpui_kit::test]
    fn quick_reactions_lead_with_the_emoji_picked_most(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::settings::SettingsStore::init(None, cx);
            assert_eq!(
                quick_reactions(cx),
                DEFAULT_REACTIONS.map(SharedString::from)
            );
            crate::emoji::record_pick("tada", cx);
            crate::emoji::record_pick("tada", cx);
            crate::emoji::record_pick("+1", cx);
            assert_eq!(
                quick_reactions(cx),
                ["🎉", "👍", "😀"].map(SharedString::from),
                "most picked first, then the defaults not already there"
            );
        });
    }

    /// A copied thread names what it leaves out and marks new days (#1517).
    #[gpui_kit::test]
    fn a_copied_thread_reads_in_order_and_names_unloaded_replies(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::settings::SettingsStore::init(None, cx);
            let root = Post {
                body: "**Plan**".into(),
                ..post("r", "Monday")
            };
            let pending = Post {
                status: PostStatus::Pending,
                ..post("p", "Tuesday")
            };
            let hidden = Post {
                burn: Some(Burn::Concealed),
                ..post("b", "Tuesday")
            };
            let replies = [post("1", "Monday"), pending, hidden, post("2", "Tuesday")];
            assert_eq!(
                thread_text(&root, &replies, 3, false, cx),
                "— Monday —\na [10:00]: Plan\n(3 earlier replies not loaded)\n\
                 a [10:00]: hi\n— Tuesday —\na [10:00]: hi"
            );
            assert_eq!(
                thread_text(&root, &replies[..1], 0, true, cx),
                "a [10:00]: **Plan**\na [10:00]: hi"
            );
            // A message that starts with a code fence starts below its
            // sender and time, so the fence still opens a line.
            let fenced = Post {
                body: "```\nlet x = 1;\n```".into(),
                ..post("f", "Monday")
            };
            assert_eq!(
                thread_text(&fenced, &replies[..1], 0, true, cx),
                "a [10:00]:\n```\nlet x = 1;\n```\na [10:00]: hi"
            );
        });
    }

    /// Connected with nothing open, the view no longer says Matty is not
    /// connected; it asks for a channel.
    #[gpui_kit::test]
    fn an_empty_view_says_whether_matty_is_connected(cx: &mut TestAppContext) {
        assert_eq!(empty_text(false).0, "Not connected yet");
        assert_eq!(empty_text(true).0, "No channel open");
        let (view, cx) = open(None, cx);
        cx.update(|window, cx| {
            assert!(!view.read(cx).connected);
            window.draw(cx).clear(cx);
            view.update(cx, |view, cx| view.set_connected(true, cx));
            assert!(view.read(cx).connected);
            window.draw(cx).clear(cx);
        });
    }

    /// A thread's footer says how many replies are new, to the eye and to a
    /// screen reader, with the mentions among them; a read one says none.
    #[gpui_kit::test]
    fn a_thread_footer_says_what_is_new(cx: &mut gpui_kit::TestAppContext) {
        let mut model = crate::preview::channel("general").expect("a preview channel");
        model.first_unread = None;
        let replied = model
            .posts
            .iter()
            .find(|post| post.replies.is_some())
            .expect("a post with replies")
            .clone();
        model.posts = [(0, 0), (1, 0), (11, 2)]
            .into_iter()
            .map(|(unread_replies, unread_mentions)| Post {
                id: format!("new-{unread_replies}").into(),
                replies: replied.replies.clone().map(|replies| ReplySummary {
                    count: 16,
                    unread_replies,
                    unread_mentions,
                    ..replies
                }),
                ..replied.clone()
            })
            .collect();
        let (_, cx) = open(model, cx);
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let shown =
            |cx: &mut gpui_kit::VisualTestContext, id: &'static str| cx.debug_bounds(id).is_some();
        assert!(!shown(cx, "post.new-0.thread.new"));
        assert!(shown(cx, "post.new-1.thread.new"));
        assert!(shown(cx, "post.new-11.thread.new"));
        assert!(!shown(cx, "post.new-1.thread.mentions"));
        assert!(shown(cx, "post.new-11.thread.mentions"));
        let names: Vec<String> = cx.update(|window, _| {
            window
                .elements()
                .into_iter()
                .filter_map(|element| element.label().map(str::to_owned))
                .filter(|label| label.starts_with("Open thread, "))
                .collect()
        });
        for said in [
            "Open thread, 16 replies, Last reply",
            "Open thread, 16 replies, 1 new, Last reply",
            "Open thread, 16 replies, 11 new, 2 mentions, Last reply",
        ] {
            assert!(
                names.iter().any(|name| name.starts_with(said)),
                "{said}: {names:?}"
            );
        }
        // "Last reply" shows whole or not at all.
        let last_shows = |cx: &mut gpui_kit::VisualTestContext| {
            let new = cx.debug_bounds("post.new-11.thread.new").unwrap();
            let last = cx.debug_bounds("post.new-11.thread.last").unwrap();
            last.top() < new.bottom()
        };
        assert!(last_shows(cx));
        cx.simulate_resize(gpui_kit::size(px(400.), px(700.)));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(!last_shows(cx));
    }

    /// Back in a channel left scrolled up, the reader is where they were;
    /// one left at the newest message opens at the newest message.
    #[gpui_kit::test]
    fn a_channel_opens_where_the_reader_left_it(cx: &mut TestAppContext) {
        let channel = |id: &str| {
            let mut model = crate::preview::channel(id).expect("a preview channel");
            model.first_unread = None;
            // Enough messages to scroll through.
            let first = model.posts[0].clone();
            model.posts = (0..80)
                .map(|n| Post {
                    id: format!("{id}-{n}").into(),
                    ..first.clone()
                })
                .collect();
            model
        };
        let (view, cx) = open(None, cx);
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.set_model(Some(channel("general")), window, cx)
            });
            window.draw(cx).clear(cx);
            let rows = view.read(cx).rows.clone();
            let row = rows
                .iter()
                .position(|row| matches!(row, Row::Post(10)))
                .expect("a post row");
            assert!(
                !view.read(cx).list.read(cx).is_scrolled_up(),
                "opens at the end"
            );
            view.read(cx)
                .list
                .clone()
                .update(cx, |list, cx| list.scroll_to_item(row, cx));
            window.draw(cx).clear(cx);
            view.update(cx, |view, cx| {
                view.set_model(Some(channel("random")), window, cx)
            });
            assert!(view.read(cx).read_positions.contains_key("general"));
            window.draw(cx).clear(cx);
            view.update(cx, |view, cx| {
                view.set_model(Some(channel("general")), window, cx)
            });
            window.draw(cx).clear(cx);
            window.draw(cx).clear(cx);
            assert_eq!(
                view.read(cx).list.read(cx).logical_scroll_top().item_ix,
                row
            );
            assert!(!view.read(cx).list.read(cx).is_following_tail());

            // Left at the end, it opens at the end again.
            view.read(cx)
                .list
                .clone()
                .update(cx, |list, cx| list.scroll_to_end(cx));
            window.draw(cx).clear(cx);
            view.update(cx, |view, cx| {
                view.set_model(Some(channel("random")), window, cx)
            });
            window.draw(cx).clear(cx);
            assert!(!view.read(cx).read_positions.contains_key("general"));
        });
    }

    /// A channel a hundred messages long, `unread` of them new.
    fn long_channel(id: &str, unread: usize) -> ChannelModel {
        let posts = (0..100).map(|n| post(&format!("{id}-{n}"), "Today"));
        ChannelModel {
            id: id.to_string().into(),
            first_unread: (unread > 0).then_some(100 - unread),
            ..small(posts.collect())
        }
    }

    /// Scrolls `view` so post `at` is at the top.
    fn scroll_to_post(view: &Entity<ChannelView>, at: usize, cx: &mut VisualTestContext) -> usize {
        let row = view.update(cx, |view, cx| {
            let is_at = |row: &Row| *row == Row::Post(at);
            let row = view.rows.iter().position(is_at).unwrap();
            view.scroll_to_row(row, cx);
            row
        });
        draw(cx);
        row
    }

    /// With "Open unread channels at: The newest message" on, new messages
    /// win over the place the reader left.
    #[gpui_kit::test]
    fn an_unread_channel_opens_at_the_newest_message_when_asked(cx: &mut TestAppContext) {
        let (view, cx) = open(long_channel("general", 0), cx);
        cx.update(|_, cx| crate::settings::change(cx, |settings| settings.open_at_newest = true));
        draw(cx);
        scroll_to_post(&view, 10, cx);
        for model in [long_channel("random", 0), long_channel("general", 3)] {
            view.update_in(cx, |view, window, cx| {
                view.set_model(Some(model), window, cx)
            });
            draw(cx);
        }
        view.read_with(cx, |view, cx| {
            assert!(view.rows.contains(&Row::NewMessages));
            assert!(view.at_newest(cx), "it opens at the end");
        });
    }

    /// Deleting a message leaves the reader where they were, and the
    /// history as loaded as it was.
    #[gpui_kit::test]
    fn deleting_a_message_keeps_the_readers_place(cx: &mut TestAppContext) {
        let mut model = long_channel("general", 5);
        model.posts[45].mine = true;
        let (view, cx) = open(model, cx);
        draw(cx);
        view.update(cx, |view, cx| view.set_history(true, false, false, cx));
        let row = scroll_to_post(&view, 40, cx);
        view.update_in(cx, |view, window, cx| {
            view.discard_post("general-45".into(), window, cx)
        });
        draw(cx);
        view.read_with(cx, |view, cx| {
            assert!(view.shown_post("general-45").is_none());
            assert_eq!(view.list.read(cx).logical_scroll_top().item_ix, row);
            assert!(!view.history.at_end);
            assert_eq!(view.model.as_ref().unwrap().first_unread, Some(94));
        });
    }

    /// Up in the empty composer edits the newest message of the user's,
    /// one still waiting to send included, as in a thread.
    #[gpui_kit::test]
    fn the_last_own_message_may_still_wait_to_send(cx: &mut TestAppContext) {
        let mine = |id: &str, status| Post {
            mine: true,
            status,
            ..post(id, "Today")
        };
        let sent = mine("sent", PostStatus::Sent);
        let model = small(vec![sent.clone(), mine("failed", PostStatus::Failed)]);
        let (view, cx) = open(model, cx);
        assert_eq!(
            view.read_with(cx, |view, _| view.last_own_post())
                .as_deref(),
            Some("failed")
        );
        // One on its way can't be edited yet.
        let model = small(vec![sent, mine("pending", PostStatus::Pending)]);
        view.update_in(cx, |view, window, cx| {
            view.set_model(Some(model), window, cx)
        });
        let last = |away, cx: &mut VisualTestContext| {
            view.update(cx, |view, cx| {
                view.set_away(away, cx);
                view.last_own_post()
            })
        };
        assert_eq!(last(false, cx).as_deref(), Some("sent"));
        assert_eq!(last(true, cx).as_deref(), Some("pending"));
    }

    /// Two people may show the same name: each one's posts have their own
    /// profile.
    #[gpui_kit::test]
    fn namesakes_have_their_own_profiles(cx: &mut TestAppContext) {
        let named = |id: &str| UserProfile {
            user_id: id.to_string().into(),
            ..person("Ada Lovelace")
        };
        let by = |id: &str| Post {
            author: "Ada Lovelace".into(),
            author_id: id.to_string().into(),
            ..post(id, "Today")
        };
        let model = ChannelModel {
            profiles: vec![named("ada-1"), named("ada-2")],
            ..small(vec![by("ada-1"), by("ada-2"), by("")])
        };
        let (view, cx) = open(model, cx);
        view.read_with(cx, |view, _| {
            let model = view.model.as_ref().unwrap();
            let found = |at: usize| {
                author_profile(model, &view.profile_index, &model.posts[at])
                    .map(|profile| profile.user_id.to_string())
            };
            assert_eq!(found(0).as_deref(), Some("ada-1"));
            assert_eq!(found(1).as_deref(), Some("ada-2"));
            assert_eq!(found(2).as_deref(), Some("ada-1"), "by name without an id");
        });
    }

    /// A post landing under any of these dialogs isn't seen.
    #[gpui_kit::test]
    fn every_dialog_over_the_channel_covers_it(cx: &mut TestAppContext) {
        let link = Post {
            body: "https://example.com".into(),
            ..post("p1", "Today")
        };
        let (view, cx) = open(small(vec![link]), cx);
        let opens: [fn(&mut ChannelView, &mut Window, &mut Context<ChannelView>); 4] = [
            |view, window, cx| view.open_jump_date(window, cx),
            |view, window, cx| view.open_links(window, cx),
            |view, window, cx| {
                view.schedule_dialog
                    .update(cx, |dialog, cx| dialog.open(None, None, window, cx))
            },
            |view, window, cx| {
                view.remind_dialog
                    .update(cx, |dialog, cx| dialog.open(None, None, window, cx))
            },
        ];
        for (at, open) in opens.into_iter().enumerate() {
            let covered = |cx: &mut VisualTestContext| {
                draw(cx);
                view.read_with(cx, |view, cx| view.any_dialog_open(cx))
            };
            assert!(!covered(cx));
            view.update_in(cx, open);
            assert!(covered(cx), "dialog {at}");
            cx.simulate_keystrokes("escape");
        }
    }

    /// Join lines alone are nothing to copy: the clipboard keeps what it
    /// had.
    #[gpui_kit::test]
    fn copying_new_messages_without_any_leaves_the_clipboard(cx: &mut TestAppContext) {
        let model = ChannelModel {
            first_unread: Some(1),
            ..small(vec![post("p1", "Today"), system("joined", true, false)])
        };
        let (view, cx) = open(model, cx);
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("kept".into()));
        view.update_in(cx, |view, window, cx| view.copy_new(window, cx));
        assert_eq!(
            cx.read_from_clipboard().and_then(|item| item.text()),
            Some("kept".into())
        );
    }

    /// The label of the channel menu's item `id`, as the menu shows it.
    fn menu_label(view: &Entity<ChannelView>, id: &str, cx: &mut VisualTestContext) -> String {
        view.read_with(cx, |view, _| {
            let command = view.commands.iter().find(|command| command.id == id);
            command.expect(id).label.to_string()
        })
    }

    #[gpui_kit::test]
    fn the_channel_menu_follows_the_mute_command(cx: &mut TestAppContext) {
        let (view, cx) = open(small(vec![post("p1", "Today")]), cx);
        view.update_in(cx, |view, window, cx| {
            // Mute opens a submenu, which the palette doesn't list itself.
            assert!(
                view.commands
                    .iter()
                    .all(|command| command.id != "channel.menu.mute")
            );
            view.run_channel_command(Local::Mute, window, cx)
        });
        assert_eq!(menu_label(&view, "channel.menu.mute", cx), "Unmute channel");
    }

    #[gpui_kit::test]
    fn the_channel_menu_counts_the_bot_posts_hidden_now(cx: &mut TestAppContext) {
        let bot = |id: &str| Post {
            webhook: Some(Default::default()),
            ..post(id, "Today")
        };
        let (view, cx) = open(small(vec![post("p1", "Today"), bot("b1")]), cx);
        view.update_in(cx, |view, window, cx| view.toggle_integrations(window, cx));
        view.update(cx, |view, cx| view.append_posts(vec![bot("b2")], cx));
        let menu = view.read_with(cx, |view, _| view.header_menu.clone());
        cx.update(|window, cx| menu.update(cx, |menu, cx| menu.open(window, cx)));
        draw(cx);
        assert!(menu.read_with(cx, |menu, _| menu.is_open()));
        let label = menu_label(&view, "channel.menu.integrations", cx);
        assert!(label.contains("(2 hidden)"), "{label}");
    }

    /// Add members asked for on a channel that was loading goes with it
    /// when the user opens another one instead.
    #[gpui_kit::test]
    fn add_members_is_not_kept_for_a_later_visit(cx: &mut TestAppContext) {
        let (view, cx) = open(long_channel("general", 0), cx);
        let mut show = |id: &str| {
            view.update_in(cx, |view, window, cx| {
                view.set_model(Some(long_channel(id, 0)), window, cx);
                view.add_members.read(cx).handle.is_open()
            })
        };
        assert!(!show("general"));
        view.update_in(cx, |view, window, cx| {
            view.add_members_to("random".into(), window, cx);
            // The open channel changed while the other one loads.
            view.set_model(Some(long_channel("general", 0)), window, cx);
            view.set_model(Some(long_channel("random", 0)), window, cx);
            assert!(view.add_members.read(cx).handle.is_open());
            view.add_members.read(cx).handle.clone().close(window, cx);

            view.add_members_to("general".into(), window, cx);
            view.set_model(Some(long_channel("design", 0)), window, cx);
            view.set_model(Some(long_channel("general", 0)), window, cx);
            assert!(!view.add_members.read(cx).handle.is_open());
        });
    }

    #[gpui_kit::test]
    fn a_namesake_joins_the_new_group(cx: &mut TestAppContext) {
        let named = |id: &str, own| UserProfile {
            user_id: id.to_string().into(),
            own,
            ..person("me")
        };
        let model = ChannelModel {
            kind: ChannelKind::Group { members: 3 },
            profiles: vec![named("mine", true), named("theirs", false)],
            ..small(vec![post("p1", "Today")])
        };
        let (view, cx) = open(model, cx);
        let asked = cx.update(|_, cx| {
            crate::surface::heard(&view, cx, |event: &ChannelEvent| match event {
                ChannelEvent::ExtendGroup(people) => Some(people.clone()),
                _ => None,
            })
        });
        view.update_in(cx, |view, window, cx| view.open_add_members(window, cx));
        let asked = asked.borrow();
        let ids: Vec<&str> = asked[0].iter().map(|one| one.user_id.as_ref()).collect();
        assert_eq!(ids, ["theirs"]);
    }

    /// #1857: read to the end, a channel offers the next unread one; with
    /// the setting off it ends at the newest message, keeping no room.
    #[gpui_kit::test]
    fn next_unread_shows_at_the_end_unless_turned_off(cx: &mut TestAppContext) {
        let mut general = crate::preview::channel("general").unwrap();
        general.first_unread = None;
        let (view, cx) = open(None, cx);
        view.update_in(cx, |view, window, cx| {
            view.set_model(Some(general), window, cx)
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        scroll_to_end(&view, cx);
        let end = |cx: &mut VisualTestContext| {
            draw(cx);
            cx.debug_bounds("channel.end")
                .expect("the transcript drawn to its end")
                .size
                .height
        };
        assert_eq!(end(cx), px(0.), "nothing unread, nothing offered");
        view.update(cx, |view, cx| view.set_next_unread(next_unread(), cx));
        assert!(end(cx) > px(20.), "the link");
        let set = |on: bool, cx: &mut VisualTestContext| {
            cx.update(|_, cx| crate::settings::change(cx, |s| s.next_unread_link = on))
        };
        set(false, cx);
        assert_eq!(end(cx), px(0.), "turned off, it takes no room");
        set(true, cx);
        assert!(end(cx) > px(20.), "and comes back");
    }

    /// At the newest message with an unread mention further up, the pill
    /// for it is beside Next unread, clear of it and of the last message,
    /// and in the middle without it.
    #[gpui_kit::test]
    fn the_mentions_pill_keeps_clear_of_next_unread(cx: &mut TestAppContext) {
        let mut general = crate::preview::channel("general").unwrap();
        general.posts = (0..60)
            .map(|ix| Post {
                // Off screen where the channel opens, and at its end.
                mentions_me: ix == 30,
                ..post(&format!("p{ix}"), "Today")
            })
            .collect();
        general.first_unread = Some(1);
        let (view, cx) = open(None, cx);
        // In one update, before the transcript settles at the first unread.
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.set_model(Some(general), window, cx);
                view.set_next_unread(next_unread(), cx);
            });
            window.draw(cx).clear(cx);
            let list = view.read(cx).list.clone();
            list.update(cx, |list, cx| list.scroll_to_end(cx));
        });
        let drawn = |cx: &mut VisualTestContext| {
            draw(cx);
            cx.debug_bounds("channel.mentions").expect("the pill")
        };
        let pill = drawn(cx);
        let next = cx.debug_bounds("channel.next-unread").expect("Next unread");
        assert!(
            pill.right() < next.left() && pill.left() > px(0.),
            "the pill {pill:?} is not beside Next unread {next:?}"
        );
        assert_eq!(pill.top(), next.top(), "in one row");
        cx.update(|_, cx| crate::settings::change(cx, |s| s.next_unread_link = false));
        let alone = drawn(cx);
        assert!(alone.center().x > pill.right(), "back in the middle");
        assert!(cx.debug_bounds("channel.next-unread").is_none());
    }

    /// The pill over a message with a picture: a click goes to the mention
    /// and doesn't open the picture as well.
    #[gpui_kit::test]
    fn a_click_on_the_mentions_pill_reaches_nothing_under_it(cx: &mut TestAppContext) {
        let (view, cx) = general_view(cx);
        let mut channel = crate::preview::channel("general").unwrap();
        let picture = channel
            .posts
            .iter()
            .find(|post| !post.files.is_empty())
            .expect("a post with pictures")
            .clone();
        channel.posts = (0..60)
            .map(|ix| Post {
                id: format!("p{ix}").into(),
                mentions_me: ix > 30,
                ..picture.clone()
            })
            .collect();
        channel.first_unread = Some(1);
        view.update_in(cx, |view, window, cx| {
            view.set_model(Some(channel), window, cx)
        });
        let is_open = |cx: &mut VisualTestContext| {
            view.read_with(cx, |view, _| view.lightbox_handle.is_open())
        };
        let mut over_a_picture = 0;
        // Each height puts another part of a message under the pill.
        for height in (500..800).step_by(50) {
            cx.simulate_resize(gpui_kit::size(px(700.), px(height as f32)));
            view.update(cx, |view, cx| {
                view.list.update(cx, |list, cx| list.scroll_to_item(5, cx))
            });
            draw(cx);
            let pill = cx.debug_bounds("channel.mentions").expect("the pill");
            // Just beside the pill, to know what is there.
            cx.simulate_click(
                point(pill.left() - px(6.), pill.center().y),
                Default::default(),
            );
            draw(cx);
            if !is_open(cx) {
                continue;
            }
            over_a_picture += 1;
            cx.simulate_keystrokes("escape");
            draw(cx);
            assert!(!is_open(cx));
            let hops = view.read_with(cx, |view, _| view.mention_hops.len());
            let pill = cx.debug_bounds("channel.mentions").expect("the pill");
            cx.simulate_click(pill.center(), Default::default());
            draw(cx);
            assert!(!is_open(cx), "the picture under the pill opened");
            let left = view.read_with(cx, |view, _| view.mention_hops.len());
            assert!(left < hops, "the click went to the mention");
        }
        assert!(over_a_picture > 0, "no picture came under the pill");
    }

    #[test]
    fn reminders_land_at_the_offered_times() {
        let zone = jiff::tz::TimeZone::get("Asia/Kolkata").unwrap();
        // 2026-11-04 12:00 UTC is 17:30 in Kolkata.
        let now = jiff::Timestamp::from_second(1_793_793_600).unwrap();
        assert_eq!(
            RemindAt::In30Minutes.target(now, &zone),
            1_793_793_600 + 1800
        );
        assert_eq!(RemindAt::In2Hours.target(now, &zone), 1_793_793_600 + 7200);
        assert_eq!(
            RemindAt::At(1_800_000_000).target(now, &zone),
            1_800_000_000
        );
        // 2026-11-05 09:00 in Kolkata is 03:30 UTC.
        assert_eq!(
            RemindAt::Tomorrow.target(now, &zone),
            1_793_793_600 + 15 * 3600 + 1800
        );
    }

    #[test]
    fn tilde_inserts_the_channels_url_name() {
        let rows = [
            ChannelRow::new("c1", "Town Square", ChannelKind::Public).handle("town-square"),
            ChannelRow::new("c2", "Ops", ChannelKind::Private),
            ChannelRow::new(
                "d",
                "Ada",
                ChannelKind::Direct {
                    presence: crate::sidebar::Presence::Offline,
                },
            )
            .handle("ada"),
        ];
        let others = [
            ChannelRow::new("c3", "Running Club", ChannelKind::Public).handle("running-club"),
            ChannelRow::new("c1", "Town Square", ChannelKind::Public).handle("town-square"),
        ];
        let values = |query: &str| {
            composer_suggestions(
                '~',
                query,
                std::iter::empty(),
                &PeopleAsk::default(),
                &rows,
                &others,
                true,
                &[],
                &[],
                &[],
                None,
            )
            .into_iter()
            .map(|s| {
                (
                    s.value.to_string(),
                    s.section
                        .map(|section| section.to_string())
                        .unwrap_or_default(),
                )
            })
            .collect::<Vec<_>>()
        };
        let mine = t!("chan-suggest-my-channels").to_string();
        let other = t!("chan-suggest-other-channels").to_string();
        assert_eq!(values("town-"), [("~town-square".to_owned(), mine.clone())]);
        // A word's start matches, as in Mattermost: "s" finds Town Square
        // by "Square", and "o" finds Ops but not Town Square.
        assert_eq!(values("s"), [("~town-square".to_owned(), mine.clone())]);
        assert_eq!(values("o"), [("~Ops".to_owned(), mine.clone())]);
        // The team's other channels follow, without the user's own again.
        assert_eq!(values("r"), [("~running-club".to_owned(), other.clone())]);
        assert!(values("ada").is_empty());
    }

    #[test]
    fn deleting_a_root_names_the_replies_it_takes() {
        assert_eq!(
            delete_description("#town", 0, 0),
            "It is removed for everyone in #town. This cannot be undone."
        );
        assert_eq!(
            delete_description("#town", 1, 0),
            "It is removed for everyone in #town, along with its reply. This cannot be undone."
        );
        assert!(delete_description("#town", 3, 0).contains("along with its 3 replies"));
        assert!(delete_description("#town", 0, 5).contains("5 seconds"));
    }

    #[test]
    fn at_suggestions_sit_under_mattermosts_headings() {
        let member = person("ada");
        let mut people = PeopleAsk::default();
        people.ask('@', "a");
        // The server found a member and someone outside the channel.
        people.answer("a", vec![person("alan"), person("ada")]);
        let shown = composer_suggestions(
            '@',
            "a",
            std::iter::once(&member),
            &people,
            &[],
            &[],
            true,
            &[],
            &[],
            &[],
            None,
        )
        .into_iter()
        .map(|s| (s.value.to_string(), s.section.map(|s| s.to_string())))
        .collect::<Vec<_>>();
        assert_eq!(
            shown,
            [
                ("@ada".to_owned(), Some("Channel members".to_owned())),
                ("@alan".to_owned(), Some("Other members".to_owned())),
                ("@all".to_owned(), Some("Special mentions".to_owned())),
            ]
        );
    }

    #[test]
    fn group_mentions_follow_what_is_typed() {
        let values = |query: &str| {
            group_mentions(query)
                .into_iter()
                .map(|s| s.value.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(values(""), ["@here", "@channel", "@all"]);
        assert_eq!(values("ch"), ["@channel"]);
        assert_eq!(values("a"), ["@all"]);
        assert!(values("ada").is_empty());
    }

    #[test]
    fn mention_suggestions_name_people_in_the_users_format() {
        use crate::settings::NameFormat;
        let user = matty_api::models::User {
            id: "u1".into(),
            username: "ada".into(),
            first_name: "Ada".into(),
            last_name: "Lovelace".into(),
            nickname: "Countess".into(),
            ..Default::default()
        };
        let profile = |format| UserProfile {
            user_id: "u1".into(),
            username: "ada".into(),
            display_name: crate::transcript::display_name_as(&user, format).into(),
            ..Default::default()
        };
        let shown = |format, query: &str| {
            people_suggestions(std::iter::once(&profile(format)), query, 8, None)
                .into_iter()
                .map(|s| (s.value, s.label, s.description))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            shown(NameFormat::FullName, "love"),
            vec![("@ada".into(), "Ada Lovelace".into(), Some("@ada".into()))]
        );
        assert_eq!(
            shown(NameFormat::NicknameFullName, "ad"),
            vec![("@ada".into(), "Countess".into(), Some("@ada".into()))]
        );
        // The username alone needs no second line saying it again.
        assert_eq!(
            shown(NameFormat::Username, "ad"),
            vec![("@ada".into(), "ada".into(), None)]
        );
        // A name the format hides no longer matches.
        assert!(shown(NameFormat::Username, "love").is_empty());
        // Only the start of a word counts: "a" is not ivan.konrad's.
        let ivan = UserProfile {
            username: "ivan.konrad".into(),
            display_name: "ivan.konrad".into(),
            ..profile(NameFormat::Username)
        };
        assert!(people_suggestions(std::iter::once(&ivan), "a", 8, None).is_empty());
        assert_eq!(
            people_suggestions(std::iter::once(&ivan), "kon", 8, None).len(),
            1
        );
        // Shown by username, the full name says who it is, and matches.
        let named = UserProfile {
            full_name: Some("Ada Lovelace".into()),
            role: None,
            own: false,
            ..profile(NameFormat::Username)
        };
        let found = people_suggestions(std::iter::once(&named), "love", 8, None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].description, Some("Ada Lovelace".into()));

        // A job title shows, and finds people after the name matches
        // (#1745).
        let designer = UserProfile {
            username: "grace".into(),
            display_name: "grace".into(),
            position: Some("Product designer".into()),
            ..named.clone()
        };
        let products = UserProfile {
            username: "product.bot".into(),
            display_name: "product.bot".into(),
            position: None,
            full_name: None,
            ..named.clone()
        };
        let found = people_suggestions([&designer, &products].into_iter(), "prod", 8, None);
        assert_eq!(
            found
                .iter()
                .map(|found| found.value.to_string())
                .collect::<Vec<_>>(),
            ["@product.bot", "@grace"]
        );
        assert_eq!(
            found[1].description,
            Some("Ada Lovelace · Product designer".into())
        );

        // It says when the person will not see a ping (#1516).
        // 23:40 in Kolkata is 18:10 UTC.
        let clock = SuggestClock {
            now: "2026-12-09T18:10:00[UTC]".parse().unwrap(),
            format: ClockFormat::TwentyFourHour,
            mentioned: Vec::new(),
        };
        let ada = |presence, zone: Option<&str>| UserProfile {
            presence,
            time_zone: zone.map(Into::into),
            ..profile(NameFormat::Username)
        };
        use crate::sidebar::Presence;
        for (presence, zone, note) in [
            (Presence::Dnd, None, Some("Do not disturb")),
            (Presence::OutOfOffice, None, Some("Out of office")),
            (
                Presence::Online,
                Some("Asia/Kolkata"),
                Some("23:40 their time"),
            ),
            // Daytime there, or the user's own clock: nothing to say.
            (Presence::Online, Some("Europe/Berlin"), None),
            (Presence::Online, Some("UTC"), None),
            (Presence::Offline, None, None),
        ] {
            let ada = ada(presence, zone);
            let found = people_suggestions(std::iter::once(&ada), "ad", 8, Some(&clock)).remove(0);
            assert_eq!(found.description.as_deref(), note, "{presence:?} {zone:?}");
        }
    }

    #[test]
    fn reactors_are_mentioned_once_each() {
        let reaction = |count, mine, usernames: &[&str]| PostReaction {
            emoji: "👍".into(),
            count,
            mine,
            users: vec![],
            usernames: usernames
                .iter()
                .map(|u| SharedString::from(u.to_string()))
                .collect(),
        };
        assert_eq!(
            reactor_mentions(&[
                reaction(3, true, &["ana", "raj"]),
                reaction(1, false, &["ana"])
            ]),
            Some(("@ana @raj".to_string(), false))
        );
        assert_eq!(
            reactor_mentions(&[reaction(3, false, &["ana"])]),
            Some(("@ana".to_string(), true))
        );
        assert_eq!(reactor_mentions(&[reaction(1, true, &[])]), None);
    }

    #[test]
    fn reaction_summaries_read_like_a_sentence() {
        let reaction = |count, mine, users: &[&str]| PostReaction {
            emoji: "👍".into(),
            count,
            mine,
            users: users
                .iter()
                .map(|u| SharedString::from(u.to_string()))
                .collect(),
            usernames: vec![],
        };
        assert_eq!(reaction(1, true, &[]).summary(), "You reacted with :+1:");
        assert_eq!(
            reaction(2, false, &["Priya Nair", "Sam Okafor"]).summary(),
            "Priya Nair and Sam Okafor reacted with :+1:"
        );
        assert_eq!(
            reaction(4, true, &["Priya Nair", "Sam Okafor", "Lena Fischer"]).summary(),
            "You, Priya Nair, Sam Okafor and Lena Fischer reacted with :+1:"
        );
        // Everyone by name, however many (#621); only names still
        // loading are counted.
        let ten: Vec<String> = (1..=10).map(|n| format!("User {n}")).collect();
        let ten: Vec<&str> = ten.iter().map(String::as_str).collect();
        let all = reaction(10, false, &ten).summary();
        assert!(all.starts_with("User 1, User 2, "), "{all}");
        assert!(
            all.ends_with("User 9 and User 10 reacted with :+1:"),
            "{all}"
        );
        assert_eq!(
            reaction(5, false, &["Priya Nair", "Sam Okafor"]).summary(),
            "Priya Nair, Sam Okafor and 3 others reacted with :+1:"
        );
        // Sync has the count before the names.
        assert_eq!(
            reaction(3, false, &[]).summary(),
            "3 others reacted with :+1:"
        );
    }

    #[test]
    fn a_repeat_is_caught_only_while_fresh() {
        let now = 1_000_000;
        let mine = |body: &str, status: PostStatus, created_ms: i64| Post {
            body: body.to_string().into(),
            mine: true,
            status,
            created_ms,
            ..post("p", "Today")
        };
        let text = "Deploying now, hold merges";
        for (body, status, sent, typed, repeat) in [
            (text, PostStatus::Sent, now - 5_000, text, true),
            (
                text,
                PostStatus::Sent,
                now - 5_000,
                "  Deploying now, hold merges ",
                true,
            ),
            (text, PostStatus::Sent, now - 60_000, text, false),
            (text, PostStatus::Pending, 0, text, true),
            (text, PostStatus::Failed, 0, text, false),
            ("ok", PostStatus::Sent, now, "ok", false),
        ] {
            let posts = [mine(body, status, sent)];
            assert_eq!(
                repeats_recent(&posts, typed, now),
                repeat,
                "{typed:?} {status:?}"
            );
        }
        let theirs = Post {
            mine: false,
            ..mine(text, PostStatus::Sent, now)
        };
        assert!(!repeats_recent(&[theirs], text, now));
    }

    #[test]
    fn hiding_integrations_keeps_people_and_mentions() {
        let posts = vec![
            bot("b1", "Monday"),
            post("p1", "Tuesday"),
            bot("b2", "Tuesday"),
            Post {
                mentions_me: true,
                ..bot("b3", "Tuesday")
            },
            bot("b4", "Today"),
        ];
        let mut rows = vec![
            Row::History,
            Row::Day("Monday".into()),
            Row::Post(0),
            Row::Day("Tuesday".into()),
            Row::Post(1),
            Row::Post(2),
            Row::Post(3),
            Row::Day("Today".into()),
            Row::Post(4),
            Row::Newer,
        ];
        drop_hidden_rows(
            &mut rows,
            &posts,
            Hidden {
                integrations: true,
                ..Hidden::default()
            },
        );
        assert_eq!(
            rows,
            vec![
                Row::History,
                Row::Day("Tuesday".into()),
                Row::Post(1),
                Row::Post(3),
                Row::Newer,
            ]
        );
    }

    #[test]
    fn runs_of_four_bot_posts_fold_but_their_newest_stays() {
        let posts = vec![
            bot("b0", "Today"),
            bot("b1", "Today"),
            bot("b2", "Today"),
            bot("b3", "Today"),
            post("p4", "Today"),
            bot("b5", "Today"),
            bot("b6", "Today"),
            bot("b7", "Today"),
            post("p8", "Today"),
        ];
        let rows: Vec<Row> = std::iter::once(Row::Day("Today".into()))
            .chain((0..posts.len()).map(Row::Post))
            .collect();
        let mut folded = rows.clone();
        fold_rows(&mut folded, &posts, &HashSet::new());
        assert_eq!(
            folded,
            vec![
                Row::Day("Today".into()),
                Row::Fold { first: 0, last: 2 },
                Row::Post(3),
                Row::Post(4),
                Row::Post(5),
                Row::Post(6),
                Row::Post(7),
                Row::Post(8),
            ]
        );
        let mut opened = rows.clone();
        fold_rows(
            &mut opened,
            &posts,
            &HashSet::from([SharedString::from("b0")]),
        );
        assert_eq!(opened, rows);
    }

    #[test]
    fn bot_runs_fold_only_when_the_setting_is_on() {
        let posts: Vec<Post> = ["b0", "b1", "b2", "b3", "b4"]
            .map(|id| bot(id, "Today"))
            .into();
        let rows: Vec<Row> = std::iter::once(Row::Day("Today".into()))
            .chain((0..posts.len()).map(Row::Post))
            .collect();
        let mut shown = rows.clone();
        shape(
            &mut shown,
            &posts,
            Hidden::default(),
            false,
            &HashSet::new(),
        );
        assert_eq!(shown, rows);
        let mut folded = rows.clone();
        shape(
            &mut folded,
            &posts,
            Hidden::default(),
            true,
            &HashSet::new(),
        );
        assert_eq!(
            folded,
            vec![
                Row::Day("Today".into()),
                Row::Fold { first: 0, last: 3 },
                Row::Post(4),
            ]
        );
    }

    #[test]
    fn hiding_join_and_leave_keeps_other_system_lines() {
        let posts = vec![
            system("joined", true, false),
            system("header", false, false),
            post("p1", "Today"),
        ];
        let mut rows = vec![
            Row::Day("Today".into()),
            Row::System(0),
            Row::System(1),
            Row::Post(2),
        ];
        drop_hidden_rows(
            &mut rows,
            &posts,
            Hidden {
                activity: true,
                ..Hidden::default()
            },
        );
        assert_eq!(
            rows,
            vec![Row::Day("Today".into()), Row::System(1), Row::Post(2)]
        );
        // Someone else's header change goes with "changes" (#1758).
        let posts = vec![system("joined", true, false), system("header", false, true)];
        let mut rows = vec![Row::Day("Today".into()), Row::System(0), Row::System(1)];
        drop_hidden_rows(
            &mut rows,
            &posts,
            Hidden {
                changes: true,
                ..Hidden::default()
            },
        );
        assert_eq!(rows, vec![Row::Day("Today".into()), Row::System(0)]);
    }

    #[test]
    fn recent_times_count_minutes_for_an_hour() {
        let sent = 1_000_000_000_000;
        assert_eq!(minutes_ago(sent, sent + 20_000), Some(0));
        assert_eq!(minutes_ago(sent, sent + 12 * 60_000 + 5_000), Some(12));
        assert_eq!(minutes_ago(sent, sent + 60 * 60_000), None);
        assert_eq!(minutes_ago(sent, sent - 5_000), None);
        assert_eq!(minutes_ago(0, sent), None);
    }

    #[test]
    fn only_a_lone_message_of_mine_moves() {
        let mine = Post {
            mine: true,
            ..post("p", "Today")
        };
        assert!(movable_mine(&mine));
        assert!(!movable_mine(&post("p", "Today")));
        assert!(!movable_mine(&Post {
            root_id: "root".into(),
            ..mine.clone()
        }));
        assert!(!movable_mine(&Post {
            status: PostStatus::Pending,
            ..mine.clone()
        }));
    }

    #[gpui_kit::test]
    fn open_all_takes_each_web_link_once(cx: &mut TestAppContext) {
        cx.update(|cx| crate::settings::SettingsStore::init(None, cx));
        let post = Post {
            body: "[PR](https://example.com/pr/1), https://example.com/ci and \
                   https://example.com/pr/1 or mailto:ada@example.com"
                .into(),
            ..post("p", "Today")
        };
        let links = cx.update(|cx| web_links(&post, cx));
        assert_eq!(
            links,
            vec![
                SharedString::from("https://example.com/pr/1"),
                SharedString::from("https://example.com/ci"),
            ]
        );
    }

    #[test]
    fn a_message_moves_into_the_nearest_sent_thread_above() {
        let posts = vec![
            post("a", "Today"),
            Post {
                root_id: "a".into(),
                ..post("b", "Today")
            },
            Post {
                status: PostStatus::Pending,
                ..post("c", "Today")
            },
            post("d", "Today"),
        ];
        let above = thread_above(&posts, "d").map(Post::thread_root);
        assert_eq!(above.as_deref(), Some("a"));
        assert!(thread_above(&posts, "a").is_none());
        assert!(thread_above(&posts, "missing").is_none());
    }

    /// A window showing `model`.
    fn open(
        model: impl Into<Option<ChannelModel>>,
        cx: &mut TestAppContext,
    ) -> (Entity<ChannelView>, &mut VisualTestContext) {
        cx.update(crate::init_for_tests);
        let model = model.into();
        cx.add_window_view(|window, cx| ChannelView::new(model, "me", window, cx))
    }

    /// Lets what was started finish, then draws, twice so what the first
    /// frame measured is in the second.
    fn draw(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            window.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    }

    fn scroll_to_end(view: &Entity<ChannelView>, cx: &mut VisualTestContext) {
        let list = view.read_with(cx, |view, _| view.list.clone());
        list.update(cx, |list, cx| list.scroll_to_end(cx));
    }

    fn focus_composer(view: &Entity<ChannelView>, cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            let input = view.read(cx).composer.read(cx).input().clone();
            input.read(cx).focus_handle(cx).focus(window, cx);
        });
    }

    fn next_unread() -> Option<NextUnread> {
        Some(NextUnread {
            name: "random".into(),
            mentions: 0,
            place: UnreadPlace::Channel,
        })
    }

    fn system(id: &str, activity: bool, change: bool) -> Post {
        Post {
            kind: PostKind::System { activity, change },
            ..post(id, "Today")
        }
    }

    fn bot(id: &str, day: &str) -> Post {
        Post {
            tag: Some(crate::profile::AuthorTag::Bot),
            ..post(id, day)
        }
    }

    fn person(name: &str) -> UserProfile {
        UserProfile {
            user_id: name.to_owned().into(),
            username: name.to_owned().into(),
            display_name: name.to_owned().into(),
            ..Default::default()
        }
    }

    fn post(id: &str, day: &str) -> Post {
        Post {
            id: id.into(),
            author: "a".into(),
            time: 600,
            day: day.into(),
            body: "hi".into(),
            ..Default::default()
        }
    }

    #[test]
    fn copy_code_takes_every_block_without_fences() {
        assert_eq!(code_text("no code here"), None);
        let body = "Run this:\n\n```sh\ncargo test\n```\n\nthen\n\n```\nls -la\n```";
        assert_eq!(
            code_text(body),
            Some(("cargo test\n\nls -la".to_owned(), 2))
        );
    }

    #[test]
    fn the_new_messages_line_counts_others_messages_from_the_first_unread() {
        let posts = vec![
            post("old", "Today"),
            post("first", "Today"),
            Post {
                mine: true,
                ..post("mine", "Today")
            },
            system("joined", true, false),
            post("last", "Today"),
        ];
        assert_eq!(unread_from(&posts, 1), 2);
        assert_eq!(unread_from(&posts, 4), 1);
        assert_eq!(unread_from(&posts, 9), 0);
    }

    #[test]
    fn the_new_messages_line_names_who_wrote_most_recent_first() {
        let by = |id: &str, author: &str| Post {
            author_id: author.to_string().into(),
            author: author.to_string().into(),
            ..post(id, "Today")
        };
        let posts = vec![
            by("old", "zed"),
            by("a", "ana"),
            by("b", "raj"),
            Post {
                mine: true,
                ..by("c", "me")
            },
            by("d", "ana"),
            by("e", "lee"),
            by("f", "kim"),
        ];
        let none = |_: &str| false;
        let (names, others) = unread_authors(&posts, 1, 2, none);
        assert_eq!(names, vec!["kim", "lee"]);
        assert_eq!(others, 2);
        let (names, others) = unread_authors(&posts, 1, 2, |author| author == "kim");
        assert_eq!(names, vec!["lee", "ana"]);
        assert_eq!(others, 1);
        assert_eq!(unread_authors(&posts, 6, 2, none), (vec!["kim".into()], 0));
    }

    #[test]
    fn admins_may_delete_other_peoples_posts() {
        let theirs = post("p1", "Today");
        let mine = Post {
            mine: true,
            ..post("p2", "Today")
        };
        // A member deletes only their own.
        assert!(deletable(&mine, false, false));
        assert!(!deletable(&theirs, false, false));
        // A system admin deletes anyone's sent post.
        assert!(deletable(&theirs, false, true));
        // Not a system row, and not someone else's post still sending.
        let system = system("p3", false, false);
        assert!(!deletable(&system, false, true));
        let sending = Post {
            status: PostStatus::Pending,
            ..post("p4", "Today")
        };
        assert!(!deletable(&sending, false, true));
    }

    #[test]
    fn only_a_waiting_send_of_ones_own_can_be_changed() {
        let mine = |status| Post {
            mine: true,
            status,
            ..post("p", "Today")
        };
        // Offline, a pending send is queued; online it is on its way.
        assert!(waiting_to_send(&mine(PostStatus::Pending), true));
        assert!(!waiting_to_send(&mine(PostStatus::Pending), false));
        assert!(waiting_to_send(&mine(PostStatus::Failed), false));
        assert!(!waiting_to_send(&mine(PostStatus::Sent), true));
        let theirs = Post {
            status: PostStatus::Pending,
            ..post("p", "Today")
        };
        assert!(!waiting_to_send(&theirs, true));
    }

    /// Muting and "Mark unread for mentions only" are one setting on the
    /// server, so /mute in a muted channel turns off both.
    #[gpui_kit::test]
    fn slash_mute_unmutes_a_muted_channel(cx: &mut TestAppContext) {
        cx.update(crate::init_for_tests);
        let model = ChannelModel {
            muted: true,
            notifications: ChannelNotifications {
                mark_unread_mentions_only: true,
                ..Default::default()
            },
            ..small(Vec::new())
        };
        let window = cx.add_window(|window, cx| ChannelView::new(Some(model), "me", window, cx));
        let view = window.root(cx).unwrap();
        let sent = cx.update(|cx| {
            crate::surface::heard(&view, cx, |event: &ChannelEvent| match event {
                ChannelEvent::SetNotifications {
                    muted,
                    notifications,
                } => crate::live::notify_props(*muted, notifications).remove("mark_unread"),
                _ => None,
            })
        });
        for _ in 0..2 {
            window
                .update(cx, |view, window, cx| {
                    view.run_channel_command(Local::Mute, window, cx)
                })
                .unwrap();
        }
        assert_eq!(*sent.borrow(), ["all", "mention"]);
    }

    /// #113: `@` asks the server once per query, and its matches follow the
    /// channel's own posters without repeating anyone.
    #[gpui_kit::test]
    fn server_matches_follow_the_channels_people(cx: &mut TestAppContext) {
        cx.update(crate::init_for_tests);
        let model = ChannelModel {
            // The user, "greta", never suggests themselves (#2144).
            profiles: vec![
                person("grace"),
                UserProfile {
                    own: true,
                    ..person("greta")
                },
            ],
            members: 3,
            ..small(Vec::new())
        };
        let window = cx.add_window(|window, cx| ChannelView::new(Some(model), "me", window, cx));
        let view = window.root(cx).unwrap();
        let asked = cx.update(|cx| {
            crate::surface::heard(&view, cx, |event: &ChannelEvent| match event {
                ChannelEvent::Post(PostEvent::SuggestPeople(term)) => Some(term.to_string()),
                _ => None,
            })
        });
        let values = |view: &ChannelView, query: &str, cx: &App| {
            view.suggestions('@', query, cx)
                .into_iter()
                .map(|s| s.value.to_string())
                .collect::<Vec<_>>()
        };
        let complete = |trigger, query: &str, cx: &mut TestAppContext| {
            let query = SharedString::from(query.to_string());
            view.update(cx, |view, cx| {
                view.composer.update(cx, |_, cx| {
                    cx.emit(ComposerEvent::Autocomplete { trigger, query })
                })
            })
        };
        complete('@', "Gr", cx);
        complete('@', "gr", cx);
        complete(':', "gr", cx);
        cx.update(|cx| {
            view.update(cx, |view, cx| {
                assert_eq!(values(view, "gr", cx), ["@grace"]);
                view.set_suggested(
                    "gr".into(),
                    vec![person("grace"), person("greg"), person("greta")],
                    cx,
                );
                assert_eq!(values(view, "gr", cx), ["@grace", "@greg"]);
                // A longer query narrows what the server said.
                assert_eq!(values(view, "gre", cx), ["@greg"]);
            })
        });
        assert_eq!(*asked.borrow(), ["gr"]);
    }

    /// An older page going in above a bottom-aligned transcript keeps the
    /// reader's place: the same message at the top, as far into it.
    #[gpui_kit::test]
    fn an_older_page_keeps_the_readers_place(cx: &mut TestAppContext) {
        let posts = |range: std::ops::Range<usize>| -> Vec<Post> {
            range.map(|i| post(&format!("p{i:03}"), "Today")).collect()
        };
        let model = small(posts(40..100));
        let (view, cx) = open(model, cx);
        cx.simulate_resize(gpui_kit::size(px(800.), px(600.)));
        view.update(cx, |view, cx| view.set_history(false, true, false, cx));
        draw(cx);
        assert!(!cx.update(|_, cx| view.read(cx).history.loading));
        let top_post = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                let view = view.read(cx);
                let top = view.list.read(cx).logical_scroll_top();
                let model = view.model.as_ref().unwrap();
                let post = match view.rows.get(top.item_ix) {
                    Some(Row::Post(index)) => model.posts[*index].id.clone(),
                    row => panic!("not a post at the top: {row:?}"),
                };
                (post, top.offset_in_item)
            })
        };
        // Wheel input moves the actual viewport and redraws the cached
        // transcript. Stop well outside the list's 400 px overdraw.
        let position = cx.update(|_, cx| view.read(cx).transcript_bounds.get().center());
        let top_row = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| view.read(cx).list.read(cx).logical_scroll_top().item_ix)
        };
        for _ in 0..100 {
            if top_row(cx) <= 25 {
                break;
            }
            cx.simulate_event(gpui_kit::ScrollEvent {
                position,
                delta: gpui_kit::ScrollDelta::Pixels(point(px(0.), px(40.))),
                ..Default::default()
            });
            draw(cx);
        }
        assert!((20..=25).contains(&top_row(cx)));
        let before = top_post(cx);
        assert!(cx.update(|_, cx| view.read(cx).history.loading));
        view.update(cx, |view, cx| view.prepend_posts(posts(0..40), cx));
        draw(cx);
        assert_eq!(top_post(cx), before);
    }

    /// Mattermost's edit box takes files off a sent message and adds new
    /// ones: the save waits for uploads, then sends the ones kept and the
    /// added uploads (closing the editor doesn't cancel them), and taking the last file off an emptied
    /// message asks to delete it.
    #[gpui_kit::test]
    fn editing_removes_a_posts_files(cx: &mut TestAppContext) {
        let file = |id: &str| crate::attachments::PostFile {
            id: id.to_owned().into(),
            name: format!("{id}.pdf").into(),
            size: 10,
            ..Default::default()
        };
        let two = Post {
            mine: true,
            body: "Notes attached.".into(),
            files: vec![file("f1"), file("f2")],
            ..post("me:1", "Today")
        };
        let one = Post {
            mine: true,
            body: "".into(),
            files: vec![file("f3")],
            ..post("me:2", "Today")
        };
        let model = small(vec![two, one]);
        let (view, cx) = open(model, cx);
        let events = cx.update(|_, cx| {
            crate::surface::heard(&view, cx, |event: &ChannelEvent| match event {
                ChannelEvent::Post(PostEvent::SaveEdit { .. })
                | ChannelEvent::Post(PostEvent::CancelUpload(_)) => Some(event.clone()),
                _ => None,
            })
        });
        let id = view.update_in(cx, |view, window, cx| {
            view.set_away(false, cx);
            view.start_edit("me:1".into(), window, cx);
            view.remove_edit_file("f1".into(), cx);
            view.add_edit_sources(
                vec![UploadSource::Path(PathBuf::from("/tmp/minutes.pdf"))],
                cx,
            );
            // Still uploading: the editor stays open.
            view.save_edit("Notes attached.".into(), window, cx);
            assert!(view.editing.is_some());
            let id = view.editing.as_ref().unwrap().added.uploads()[0].id.clone();
            view.set_upload_status(&id, AttachmentStatus::Ready, window, cx);
            view.save_edit("Notes attached.".into(), window, cx);
            assert!(view.editing.is_none());
            let files: Vec<_> = view.model.as_ref().unwrap().posts[0]
                .files
                .iter()
                .map(|file| file.name.to_string())
                .collect();
            assert_eq!(files, ["f2.pdf", "minutes.pdf"]);

            view.start_edit("me:2".into(), window, cx);
            view.remove_edit_file("f3".into(), cx);
            view.save_edit("".into(), window, cx);
            assert_eq!(view.deleting.as_deref(), Some("me:2"));
            id
        });
        assert_eq!(
            *events.borrow(),
            [ChannelEvent::Post(PostEvent::SaveEdit {
                post: "me:1".into(),
                text: "Notes attached.".into(),
                file_ids: Some(vec!["f2".to_owned()]),
                uploads: vec![id],
            })]
        );
    }

    /// #195: a message queued while offline is edited in place, unmarked,
    /// or discarded, before it sends.
    #[gpui_kit::test]
    fn a_queued_post_can_be_edited_or_discarded(cx: &mut TestAppContext) {
        let queued = Post {
            mine: true,
            status: PostStatus::Pending,
            body: "Pushing the fix now.".into(),
            ..post("me:1", "Today")
        };
        let model = ChannelModel {
            offline: true,
            ..small(vec![post("1", "Today"), queued])
        };
        let (view, cx) = open(model, cx);
        let events = cx.update(|_, cx| {
            crate::surface::heard(&view, cx, |event: &ChannelEvent| match event {
                ChannelEvent::Post(PostEvent::SaveEdit { .. })
                | ChannelEvent::Post(PostEvent::Discard(_))
                | ChannelEvent::Post(PostEvent::Delete(_)) => Some(event.clone()),
                _ => None,
            })
        });
        let body = |view: &ChannelView| {
            view.model
                .as_ref()
                .and_then(|model| model.posts.iter().find(|post| post.id == "me:1"))
                .map(|post| (post.body.to_string(), post.edited))
        };

        // Online, it is on its way and cannot be edited.
        view.update_in(cx, |view, window, cx| {
            view.set_away(false, cx);
            view.start_edit("me:1".into(), window, cx);
            assert!(view.editing.is_none());
        });

        // Offline, it waits: the edit changes the text, not "Edited".
        view.update_in(cx, |view, window, cx| {
            view.set_away(true, cx);
            view.start_edit("me:1".into(), window, cx);
            assert!(view.editing.is_some());
            view.save_edit("Pushing the fix tonight.".into(), window, cx);
            assert_eq!(
                body(view),
                Some(("Pushing the fix tonight.".to_owned(), false))
            );
        });

        // Discard asks first, then the row goes and sync drops the send.
        view.update_in(cx, |view, window, cx| {
            view.ask_delete("me:1".into(), window, cx);
            assert_eq!(view.deleting.as_deref(), Some("me:1"));
            let id = view.deleting.take().unwrap();
            view.discard_post(id, window, cx);
            assert_eq!(body(view), None);
        });
        assert_eq!(
            *events.borrow(),
            [
                ChannelEvent::Post(PostEvent::SaveEdit {
                    post: "me:1".into(),
                    text: "Pushing the fix tonight.".into(),
                    file_ids: None,
                    uploads: vec![],
                }),
                ChannelEvent::Post(PostEvent::Discard("me:1".into())),
            ]
        );
    }

    /// #163: offline, reacting, saving, pinning, editing or deleting a sent
    /// message is refused before the transcript changes, and the window is
    /// asked to say so; back online they go through again.
    #[gpui_kit::test]
    fn offline_server_actions_are_refused_before_anything_changes(cx: &mut TestAppContext) {
        let mine = Post {
            mine: true,
            body: "Shipped.".into(),
            ..post("p1", "Today")
        };
        let model = small(vec![mine]);
        let (view, cx) = open(model, cx);
        let events = cx.update(|_, cx| {
            crate::surface::heard(&view, cx, |event: &ChannelEvent| Some(event.clone()))
        });
        let shown = |view: &ChannelView| view.shown_post("p1").cloned().unwrap();

        view.update_in(cx, |view, window, cx| {
            view.set_away(true, cx);
            view.set_offline(true);
            view.toggle_reaction("p1".into(), "👍".into(), cx);
            view.toggle_save("p1".into(), cx);
            view.toggle_pin("p1".into(), cx);
            view.ask_delete("p1".into(), window, cx);
            assert_eq!(view.deleting, None, "no confirmation for a refused delete");
            view.start_edit("p1".into(), window, cx);
            view.save_edit("Shipped today.".into(), window, cx);
            assert!(view.editing.is_some(), "the edit stays open to try again");
            let post = shown(view);
            assert!(post.reactions.is_empty() && !post.saved && !post.pinned);
            assert_eq!((post.body.as_ref(), post.edited), ("Shipped.", false));
        });
        assert_eq!(
            *events.borrow(),
            [
                ChannelEvent::Post(PostEvent::Offline("add reaction")),
                ChannelEvent::Post(PostEvent::Offline("save message")),
                ChannelEvent::Post(PostEvent::Offline("pin message")),
                ChannelEvent::Post(PostEvent::Offline("delete")),
                ChannelEvent::Post(PostEvent::Offline("edit")),
            ]
        );

        events.borrow_mut().clear();
        view.update(cx, |view, cx| {
            view.set_offline(false);
            view.toggle_reaction("p1".into(), "👍".into(), cx);
        });
        assert_eq!(
            *events.borrow(),
            [ChannelEvent::Post(PostEvent::ToggleReaction {
                post: "p1".into(),
                emoji: "👍".into(),
            })]
        );
    }

    /// `+:name:` reacts to the latest message and `-:name:` takes the
    /// reaction off, as in Mattermost; an unknown emoji is sent as text.
    #[gpui_kit::test]
    fn a_plus_emoji_message_reacts_to_the_latest_message(cx: &mut TestAppContext) {
        let model = small(vec![post("p1", "Today"), system("p2", true, false)]);
        let (view, cx) = open(model, cx);
        let events = cx.update(|_, cx| {
            crate::surface::heard(&view, cx, |event: &ChannelEvent| match event {
                ChannelEvent::Post(PostEvent::ToggleReaction { .. })
                | ChannelEvent::Send { .. } => Some(event.clone()),
                _ => None,
            })
        });
        let toggled = ChannelEvent::Post(PostEvent::ToggleReaction {
            post: "p1".into(),
            emoji: "👍".into(),
        });

        for text in ["+:thumbsup:", "+:+1: ", "-:+1:", "-:thumbsup:"] {
            view.update_in(cx, |view, window, cx| view.send(text.into(), window, cx));
        }
        assert_eq!(*events.borrow(), [toggled.clone(), toggled]);
        cx.update(|_, cx| {
            assert!(view.read(cx).shown_post("p1").unwrap().reactions.is_empty());
            assert_eq!(view.read(cx).composer.read(cx).value(cx), "");
        });

        events.borrow_mut().clear();
        view.update_in(cx, |view, window, cx| {
            view.send("+:not_an_emoji:".into(), window, cx)
        });
        assert!(matches!(
            events.borrow().as_slice(),
            [ChannelEvent::Send { text, .. }] if text == "+:not_an_emoji:"
        ));
    }

    /// `+:name:` reacts only where the latest message is on screen's list
    /// and the user may react; otherwise the text stays and a notice says
    /// why.
    #[gpui_kit::test]
    fn a_plus_emoji_that_cannot_react_keeps_its_text(cx: &mut TestAppContext) {
        let (view, cx) = open(small(vec![post("p1", "Today")]), cx);
        let events = cx.update(|_, cx| {
            crate::surface::heard(&view, cx, |event: &ChannelEvent| Some(event.clone()))
        });
        view.update_in(cx, |view, window, cx| {
            view.composer
                .update(cx, |composer, cx| composer.set_value("+:+1:", window, cx));
        });
        let send = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            events.borrow_mut().clear();
            view.update_in(cx, |view, window, cx| {
                view.send("+:+1:".into(), window, cx);
                assert_eq!(view.composer.read(cx).value(cx), "+:+1:");
            });
            events.borrow().clone()
        };

        // An older part of the channel is loaded.
        view.update(cx, |view, cx| view.set_history(false, false, false, cx));
        let heard = send(cx);
        assert!(
            matches!(&heard[..], [ChannelEvent::Post(PostEvent::Notice(_))]),
            "{heard:?}"
        );

        view.update(cx, |view, cx| {
            view.set_history(true, true, false, cx);
            view.set_offline(true);
        });
        assert_eq!(
            send(cx),
            [ChannelEvent::Post(PostEvent::Offline("add reaction"))]
        );

        view.update(cx, |view, _| {
            view.set_offline(false);
            view.model_mut().unwrap().rights.no_reactions = true;
        });
        let heard = send(cx);
        assert!(
            matches!(&heard[..], [ChannelEvent::Post(PostEvent::Notice(_))]),
            "{heard:?}"
        );
    }

    /// Up in the empty message box, and Edit on the message being edited,
    /// go back to the open edit with what was typed in it.
    #[gpui_kit::test]
    fn up_goes_back_to_the_open_edit(cx: &mut TestAppContext) {
        use crate::fields::TextEntity as _;
        let mine = |id: &str| Post {
            mine: true,
            ..post(id, "Today")
        };
        let (view, cx) = open(small(vec![mine("p1"), mine("p2")]), cx);
        for id in ["p2", "p1"] {
            view.update_in(cx, |view, window, cx| {
                view.start_edit(id.into(), window, cx)
            });
            draw(cx);
            cx.update(|window, cx| {
                let composer = view.read(cx).editing.as_ref().unwrap().composer.clone();
                composer.set_text("hi and more", window, cx);
            });
            let edit = |cx: &mut VisualTestContext| {
                cx.run_until_parked();
                cx.update(|window, cx| {
                    let editing = view.read(cx).editing.as_ref().unwrap();
                    let composer = editing.composer.read(cx);
                    let focused = composer.focus_handle(cx).contains_focused(window, cx);
                    (editing.post.clone(), composer.value(cx), focused)
                })
            };
            let typed = (SharedString::from(id), "hi and more".into(), true);

            focus_composer(&view, cx);
            draw(cx);
            cx.simulate_keystrokes("up");
            assert_eq!(edit(cx), typed);

            focus_composer(&view, cx);
            view.update_in(cx, |view, window, cx| {
                view.start_edit(id.into(), window, cx)
            });
            assert_eq!(edit(cx), typed);
        }
    }

    /// An edit left for another message or channel goes on where it was;
    /// Escape lets the text go, and a message changed since on another
    /// device shows its new text.
    #[gpui_kit::test]
    fn an_edit_left_for_another_keeps_its_text(cx: &mut TestAppContext) {
        use crate::fields::TextEntity as _;
        let mine = |id: &str| Post {
            mine: true,
            ..post(id, "Today")
        };
        let (view, cx) = open(small(vec![mine("p1"), mine("p2")]), cx);
        let edit = |id: &str, cx: &mut VisualTestContext| {
            view.update_in(cx, |view, window, cx| {
                view.start_edit(id.to_owned().into(), window, cx);
                let editing = view.editing.as_ref().unwrap();
                assert_eq!(editing.post, id);
                editing.composer.read(cx).value(cx).to_string()
            })
        };
        let type_text = |text: &str, cx: &mut VisualTestContext| {
            cx.update(|window, cx| {
                let composer = view.read(cx).editing.as_ref().unwrap().composer.clone();
                composer.set_text(text, window, cx);
            });
        };
        assert_eq!(edit("p1", cx), "hi");
        type_text("hi and more", cx);
        assert_eq!(edit("p2", cx), "hi");
        assert_eq!(edit("p1", cx), "hi and more");
        // Another channel, and back.
        view.update_in(cx, |view, window, cx| {
            view.set_model(None, window, cx);
            view.set_model(Some(small(vec![mine("p1"), mine("p2")])), window, cx);
        });
        assert_eq!(edit("p1", cx), "hi and more");
        view.update_in(cx, |view, window, cx| view.cancel_edit(window, cx));
        assert_eq!(edit("p1", cx), "hi");
        // Changed elsewhere meanwhile.
        type_text("hi and more", cx);
        edit("p2", cx);
        view.update(cx, |view, cx| {
            view.mutate_post(&"p1".into(), |post| post.body = "hello".into(), cx)
        });
        assert_eq!(edit("p1", cx), "hello");
    }

    /// An edit that cannot be saved yet says why and stays open, and one
    /// left for another message takes its uploads with it.
    #[gpui_kit::test]
    fn an_edit_says_why_it_is_not_saved_and_drops_its_uploads(cx: &mut TestAppContext) {
        let mine = |id: &str| Post {
            mine: true,
            ..post(id, "Today")
        };
        let (view, cx) = open(small(vec![mine("p1"), mine("p2")]), cx);
        let events = cx.update(|_, cx| {
            crate::surface::heard(&view, cx, |event: &ChannelEvent| match event {
                ChannelEvent::Post(PostEvent::Notice(_) | PostEvent::CancelUpload(_)) => {
                    Some(event.clone())
                }
                _ => None,
            })
        });
        let id = view.update_in(cx, |view, window, cx| {
            view.start_edit("p1".into(), window, cx);
            let long = "a".repeat(DEFAULT_MAX_POST_SIZE + 1);
            view.save_edit(long.into(), window, cx);
            assert!(view.editing.is_some());
            view.add_edit_sources(
                vec![UploadSource::Path(PathBuf::from("/tmp/minutes.pdf"))],
                cx,
            );
            view.save_edit("hello".into(), window, cx);
            assert!(view.editing.is_some());
            let added =
                |view: &ChannelView| view.editing.as_ref().unwrap().added.uploads()[0].clone();
            // Offline, the file waits for the connection.
            view.set_upload_queued(&added(view).id, window, cx);
            assert!(view.editing.as_ref().unwrap().added.has_queued());
            view.save_edit("hello".into(), window, cx);
            assert!(view.editing.is_some());
            let id = added(view).id;
            view.start_edit("p2".into(), window, cx);
            assert_eq!(view.editing.as_ref().unwrap().post, "p2");
            id
        });
        let events = events.borrow();
        let [notices @ .., cancelled] = &events[..] else {
            panic!("no events");
        };
        assert_eq!(notices.len(), 3);
        assert_ne!(notices[0], notices[1], "too long, then still uploading");
        assert_eq!(notices[1], notices[2]);
        assert_eq!(*cancelled, ChannelEvent::Post(PostEvent::CancelUpload(id)));
    }

    /// The keys on a selected message do what its menu offers: no reply to
    /// one the server does not have, following one nobody answered, and a
    /// quote of the message, not of words picked for an earlier menu.
    #[gpui_kit::test]
    fn message_keys_do_what_the_menu_offers(cx: &mut TestAppContext) {
        let failed = Post {
            mine: true,
            status: PostStatus::Failed,
            ..post("p1", "Today")
        };
        let quiet = Post {
            follow_message: Some(false),
            body: "Lunch at noon".into(),
            ..post("p2", "Today")
        };
        let (view, cx) = open(small(vec![failed, quiet]), cx);
        let key = |k: &'static str| gpui_kit::Keystroke::parse(k).unwrap();
        view.update_in(cx, |view, window, cx| {
            let row = |view: &ChannelView, id: &str| {
                (0..view.rows.len()).find(|row| {
                    view.row_post(*row)
                        .is_some_and(|post| post.id.as_ref() == id)
                })
            };
            let (failed, quiet) = (row(view, "p1"), row(view, "p2"));
            assert!(!view.selection_key(&key("r"), failed, window, cx));
            assert!(!view.selection_key(&key("shift-r"), failed, window, cx));
            assert!(view.selection_key(&key("r"), quiet, window, cx));
            assert!(view.selection_key(&key("t"), quiet, window, cx));
            view.menu_selection = "noon".into();
            assert!(view.selection_key(&key("q"), quiet, window, cx));
            assert_eq!(view.composer.read(cx).value(cx).trim(), "> Lunch at noon");
        });
    }

    /// Offline, a bookmark does not move: the bar shows what the server
    /// has, and the window says why.
    #[gpui_kit::test]
    fn offline_the_bookmarks_stay_as_they_are(cx: &mut TestAppContext) {
        use crate::bookmarks::{Bookmark, BookmarksModel, Target};
        let (view, cx) = open(small(vec![]), cx);
        let events = cx.update(|_, cx| {
            crate::surface::heard(&view, cx, |event: &ChannelEvent| Some(event.clone()))
        });
        let link = |id: &'static str| Bookmark {
            id: id.into(),
            name: id.into(),
            target: Target::Link("https://example.com".into()),
            emoji: None,
            icon_url: None,
        };
        let model = BookmarksModel {
            channel_id: "c".into(),
            bookmarks: vec![link("a"), link("b")],
            can_edit: true,
        };
        let bar = view.update(cx, |view, cx| {
            view.set_offline(true);
            view.bookmarks
                .update(cx, |bar, cx| bar.set_model(Some(model.clone()), cx));
            view.bookmarks.clone()
        });
        bar.update(cx, |bar, cx| bar.shift(&"a".into(), 1, cx));
        cx.run_until_parked();
        bar.read_with(cx, |bar, _| assert_eq!(bar.model(), Some(&model)));
        assert_eq!(
            *events.borrow(),
            [ChannelEvent::Post(PostEvent::Offline("move bookmark"))]
        );
    }

    #[test]
    fn the_mentions_pill_counts_loaded_unread_mentions_of_others() {
        let mention = |id: &str, mine: bool| Post {
            mentions_me: true,
            mine,
            ..post(id, "Today")
        };
        let mut channel = small(vec![
            mention("read", false),
            post("1", "Today"),
            mention("theirs", false),
            mention("mine", true),
            mention("later", false),
        ]);
        channel.first_unread = Some(1);
        let rows = channel.rows();
        assert_eq!(
            unread_mentions(&channel, &rows),
            vec![SharedString::from("theirs"), SharedString::from("later")]
        );
        channel.first_unread = None;
        assert!(unread_mentions(&channel, &channel.rows()).is_empty());
    }

    #[test]
    fn a_private_link_is_asked_about_only_outside_its_channel() {
        let links = HashMap::from([(
            "p1abc".to_owned(),
            ("secret".to_owned(), "Leads".to_owned()),
        )]);
        let text = "see https://chat.example.com/team/pl/p1abc, thanks";
        assert_eq!(
            private_link_elsewhere(text, "town", &links).as_deref(),
            Some("Leads")
        );
        assert_eq!(private_link_elsewhere(text, "secret", &links), None);
        assert_eq!(
            private_link_elsewhere("https://chat.example.com/team/pl/other", "town", &links),
            None
        );
        assert_eq!(private_link_elsewhere("a /pl/ alone", "town", &links), None);
    }

    #[test]
    fn picking_to_newest_takes_the_post_and_later_ones_but_no_system_lines() {
        let channel = small(vec![
            post("a", "Today"),
            post("b", "Today"),
            system("joined", true, false),
            post("c", "Today"),
        ]);
        let rows = channel.rows();
        assert_eq!(
            posts_from(&channel, &rows, "b"),
            vec![SharedString::from("b"), SharedString::from("c")]
        );
        assert!(posts_from(&channel, &rows, "gone").is_empty());
    }

    #[test]
    fn rows_interleave_day_and_new_message_dividers() {
        let channel = ChannelModel {
            first_unread: Some(2),
            ..small(vec![
                post("1", "Yesterday"),
                post("2", "Yesterday"),
                post("3", "Today"),
            ])
        };
        assert_eq!(
            channel.rows(),
            vec![
                Row::History,
                Row::Day("Yesterday".into()),
                Row::Post(0),
                Row::Post(1),
                Row::Day("Today".into()),
                Row::NewMessages,
                Row::Post(2),
                Row::Newer,
            ]
        );

        // Appending extends the rows to what a full pass makes (#790),
        // across a day and the New messages line.
        for split in 0..=channel.posts.len() {
            let mut shorter = channel.clone();
            shorter.posts.truncate(split);
            let mut rows = shorter.rows();
            channel.extend_rows(&mut rows, split);
            assert_eq!(rows, channel.rows(), "appended after {split}");
        }
    }

    #[test]
    fn removing_a_post_changes_only_its_rows() {
        let mut channel = ChannelModel {
            first_unread: Some(2),
            ..small(vec![
                post("1", "Yesterday"),
                post("2", "Today"),
                post("3", "Today"),
                post("4", "Today"),
            ])
        };
        let before = channel.row_keys(&channel.rows());
        // The post above the New messages line goes: one row, and the
        // marker stays on post 3.
        channel.posts.remove(1);
        channel.first_unread = Some(1);
        let after = channel.row_keys(&channel.rows());
        assert_eq!(changed_rows(&before, &after), (4..5, 0));
        // The only post of a day takes its divider with it.
        let before = after;
        channel.posts.remove(0);
        channel.first_unread = Some(0);
        let after = channel.row_keys(&channel.rows());
        assert_eq!(changed_rows(&before, &after), (1..3, 0));
    }

    #[test]
    fn system_lines_set_the_people_apart() {
        assert_eq!(
            system_spans("Sam, Lena and 3 others joined the channel."),
            [
                ("Sam, Lena and 3 others".to_owned(), true),
                (" joined the channel.".to_owned(), false),
            ]
        );
        assert_eq!(
            system_spans("You were added to the team by Ada Lovelace."),
            [
                ("You".to_owned(), true),
                (" were added to the team by ".to_owned(), false),
                ("Ada Lovelace".to_owned(), true),
                (".".to_owned(), false),
            ]
        );
        assert_eq!(
            system_spans("Priya updated the channel header to: hi"),
            [
                ("Priya".to_owned(), true),
                (" updated the channel header to: hi".to_owned(), false),
            ]
        );
        // What the header says may read like another system line.
        assert_eq!(
            system_spans("Priya updated the channel header to: tasks added to the board by Sam"),
            [
                ("Priya".to_owned(), true),
                (
                    " updated the channel header to: tasks added to the board by Sam".to_owned(),
                    false
                ),
            ]
        );
        assert_eq!(
            system_spans("Reminder from the server"),
            [("Reminder from the server".to_owned(), false)]
        );
    }

    #[test]
    fn system_rows_pick_an_icon_for_the_change() {
        assert_eq!(
            system_icon(&["Sam joined the channel."]),
            LucideIcon::UserPlus
        );
        assert_eq!(
            system_icon(&["retentionbot was removed from the team."]),
            LucideIcon::UserMinus
        );
        assert_eq!(
            system_icon(&["Sam joined the team.", "Ola left the team."]),
            LucideIcon::Users
        );
        assert_eq!(
            system_icon(&["Priya archived the channel"]),
            LucideIcon::Archive
        );
        assert_eq!(
            system_icon(&["Priya unarchived the channel"]),
            LucideIcon::ArchiveRestore
        );
        // The change is what the first line says, whatever the new text is.
        assert_eq!(
            system_icon(&[
                "Priya updated the channel header to: Sam left the team",
                "Ola joined the team"
            ]),
            LucideIcon::Pencil
        );
    }

    #[test]
    fn system_posts_get_their_own_rows_and_no_replies() {
        let system = |id: &str| Post {
            author: SharedString::default(),
            ..system(id, true, false)
        };
        let channel = small(vec![post("1", "Today"), system("2")]);
        assert_eq!(
            channel.rows(),
            vec![
                Row::History,
                Row::Day("Today".into()),
                Row::Post(0),
                Row::System(1),
                Row::Newer,
            ]
        );
        // Shift+Up replies to the newest message, not the join under it.
        assert_eq!(
            channel.last_message().map(|post| post.id.as_ref()),
            Some("1")
        );
    }

    #[test]
    fn edit_stops_at_the_servers_time_limit() {
        let mut own = post("p1", "Today");
        own.mine = true;
        own.created_ms = 1_000_000;
        assert!(editable(&own, None, i64::MAX));
        assert!(editable(&own, Some(300), 1_000_000 + 299_999));
        assert!(!editable(&own, Some(300), 1_000_000 + 300_000));
        // A post with no time yet (still sending) is not held to it.
        own.created_ms = 0;
        assert!(editable(&own, Some(300), i64::MAX));
        own.mine = false;
        assert!(!editable(&own, None, 0));
    }

    #[test]
    fn quote_takes_the_selection_inside_the_post() {
        let body = "Ship **2.4** on Friday.\nThen  the notes.";
        assert_eq!(quote_source(body, "2.4 on Friday"), "2.4 on Friday");
        // Line breaks and spacing in the selection need not match.
        assert_eq!(quote_source(body, " Friday. Then the "), "Friday. Then the");
        // Nothing selected, or a selection from elsewhere: the whole post.
        assert_eq!(quote_source(body, ""), body);
        assert_eq!(quote_source(body, "another message"), body);
    }

    #[test]
    fn formatting_shortcuts_follow_mattermost_and_slack() {
        fn wrap(keys: &'static str) -> Option<(&'static str, &'static str)> {
            format_shortcut(&gpui_kit::Keystroke::parse(keys).unwrap())
        }
        assert_eq!(wrap("cmd-b"), Some(("**", "**")));
        assert_eq!(wrap("ctrl-i"), Some(("_", "_")));
        assert_eq!(wrap("ctrl-alt-k"), Some(("[", "](url)")));
        assert_eq!(wrap("cmd-shift-x"), Some(("~~", "~~")));
        assert_eq!(wrap("ctrl-shift-c"), Some(("`", "`")));
        assert_eq!(wrap("cmd-alt-c"), Some(("`", "`")));
        assert_eq!(wrap("ctrl-alt-shift-c"), Some(("```\n", "\n```")));
        // Cmd+K is the quick switcher, Shift+B is just a capital letter.
        assert_eq!(wrap("cmd-k"), None);
        assert_eq!(wrap("shift-b"), None);
        assert_eq!(wrap("b"), None);
        let lines = |keys| line_shortcut(&gpui_kit::Keystroke::parse(keys).unwrap());
        assert_eq!(lines("shift-alt-9"), Some(format_bar::LineFormat::Quote));
        assert_eq!(lines("shift-alt-8"), Some(format_bar::LineFormat::Bullets));
        assert_eq!(lines("shift-alt-7"), Some(format_bar::LineFormat::Numbers));
        // A bare Shift+9 types "(", and Ctrl+Shift+Alt+9 is not the web's key.
        assert_eq!(lines("alt-("), Some(format_bar::LineFormat::Quote));
        assert_eq!(lines("alt-9"), None);
        assert_eq!(lines("shift-9"), None);
        assert_eq!(lines("ctrl-shift-alt-9"), None);
    }

    #[test]
    fn prepending_history_keeps_the_unread_marker_and_skips_known_posts() {
        let mut channel = ChannelModel {
            first_unread: Some(1),
            ..small(vec![post("3", "Today"), post("4", "Today")])
        };
        let added = channel.prepend_posts(vec![
            post("1", "Yesterday"),
            post("2", "Yesterday"),
            post("3", "Today"),
        ]);
        assert_eq!(added, 2);
        let ids: Vec<&str> = channel.posts.iter().map(|p| p.id.as_ref()).collect();
        assert_eq!(ids, ["1", "2", "3", "4"]);
        assert_eq!(channel.first_unread, Some(3));
        assert_eq!(channel.rows()[1], Row::Day("Yesterday".into()));
        assert_eq!(channel.prepend_posts(vec![post("1", "Yesterday")]), 0);
    }

    #[test]
    fn a_group_intro_says_how_it_notifies() {
        use NotifyLevel as L;
        let note = |muted, level, account| group_notice(muted, level, account).to_string();
        assert!(note(true, L::All, Some(L::All)).contains("muted"));
        // The default with mentions-only on the account still means all.
        assert!(note(false, L::Default, Some(L::Mentions)).contains("everything"));
        assert!(note(false, L::Default, None).contains("everything"));
        assert!(note(false, L::Default, Some(L::None)).contains("never"));
        assert!(note(false, L::Mentions, Some(L::All)).contains("only when mentioned"));
    }

    #[test]
    fn typing_text_names_one_two_or_several() {
        let names = |list: &[&str]| -> Vec<SharedString> {
            list.iter()
                .map(|name| SharedString::from(name.to_string()))
                .collect()
        };
        assert_eq!(typing_text(&[]), "");
        assert_eq!(typing_text(&names(&["Ana Lopez"])), "Ana is typing\u{2026}");
        assert_eq!(
            typing_text(&names(&["Ana Lopez", "Ben Ode"])),
            "Ana and Ben are typing\u{2026}"
        );
        assert_eq!(
            typing_text(&names(&["Ana", "Ben", "Cy"])),
            "Several people are typing\u{2026}"
        );
    }

    #[gpui_kit::test]
    fn enter_follows_the_send_key_as_the_text_changes(cx: &mut TestAppContext) {
        cx.update(crate::init_for_tests);
        let (composer, cx) =
            cx.add_window_view(|window, cx| super::ComposerState::new(4, window, cx));
        let sent = cx.update(|window, cx| {
            let input = composer.read(cx).input().clone();
            let focus = input.read(cx).focus_handle(cx);
            focus.focus(window, cx);
            crate::surface::heard(&composer, cx, |event| match event {
                ComposerEvent::Submit(text) => Some(text.to_string()),
                _ => None,
            })
        });
        let mut type_then_enter = |text: &str, send_on: super::SendKey| {
            cx.update(|window, cx| {
                composer.update(cx, |composer, cx| composer.set_value(text, window, cx));
                super::follow_send_key(&composer, send_on, cx);
                window.draw(cx).clear(cx);
            });
            cx.simulate_keystrokes("enter");
            sent.borrow_mut().pop()
        };
        assert_eq!(
            type_then_enter("hi", super::SendKey::Enter).as_deref(),
            Some("hi")
        );
        assert_eq!(type_then_enter("hi", super::SendKey::ModEnter), None);
        assert_eq!(
            type_then_enter("```rust", super::SendKey::CodeBlocks),
            None,
            "Enter is a new line in an open code block"
        );
        assert_eq!(
            type_then_enter("```\nfn x() {}\n```", super::SendKey::CodeBlocks).as_deref(),
            Some("```\nfn x() {}\n```")
        );
    }

    /// #114: what is typed stays with its channel: switching away saves it,
    /// switching back restores it with the caret at the end, and sending
    /// clears it.
    #[gpui_kit::test]
    fn a_channels_draft_survives_switching_and_sending_clears_it(cx: &mut TestAppContext) {
        use crate::composer_draft::{DraftBook, DraftKey, SAVE_PAUSE};
        let general = crate::preview::channel("general").unwrap();
        let design = crate::preview::channel("design").unwrap();
        let (view, cx) = open(general.clone(), cx);
        let saves = cx.update(|_, cx| {
            crate::surface::heard(&view, cx, |event: &ChannelEvent| match event {
                ChannelEvent::Post(PostEvent::SaveDraft(save)) => {
                    Some((save.key.channel_id.to_string(), save.text.to_string()))
                }
                _ => None,
            })
        });
        focus_composer(&view, cx);
        let text = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| view.read(cx).composer.read(cx).value(cx).to_string())
        };

        // Typing saves once it pauses.
        cx.simulate_input("half a thought");
        cx.run_until_parked();
        assert!(saves.borrow().is_empty(), "nothing before the pause");
        cx.executor().advance_clock(SAVE_PAUSE);
        cx.run_until_parked();
        assert_eq!(
            saves.borrow_mut().drain(..).collect::<Vec<_>>(),
            [("general".to_owned(), "half a thought".to_owned())]
        );

        // More typing, then leaving before the pause: saved on the way out.
        cx.simulate_input(" and more");
        view.update_in(cx, |view, window, cx| {
            view.set_model(Some(design.clone()), window, cx)
        });
        cx.run_until_parked();
        assert_eq!(text(cx), "");
        assert_eq!(
            saves.borrow_mut().drain(..).collect::<Vec<_>>(),
            [("general".to_owned(), "half a thought and more".to_owned())]
        );

        // Back again: the text returns, caret at the end, and is not saved
        // again or sent as typing.
        view.update_in(cx, |view, window, cx| {
            view.set_model(Some(general.clone()), window, cx)
        });
        cx.executor().advance_clock(SAVE_PAUSE);
        cx.run_until_parked();
        assert_eq!(text(cx), "half a thought and more");
        let caret = cx.update(|_, cx| view.read(cx).composer.read(cx).selection(cx));
        assert_eq!(caret, 23..23);
        assert!(saves.borrow().is_empty());
        assert!(cx.update(|_, cx| DraftBook::channels(cx).contains("general")));

        // Sending clears it here and in sync.
        view.update_in(cx, |view, window, cx| {
            let text = view.composer.read(cx).value(cx);
            view.send(text, window, cx);
        });
        cx.executor().advance_clock(SAVE_PAUSE);
        cx.run_until_parked();
        assert_eq!(text(cx), "");
        assert_eq!(
            saves.borrow_mut().drain(..).collect::<Vec<_>>(),
            [("general".to_owned(), String::new())]
        );
        assert!(cx.update(|_, cx| DraftBook::get(cx, &DraftKey::channel("general")).is_none()));
    }

    /// A channel view on the preview's #general with the composer focused.
    fn writing_in_general(
        cx: &mut TestAppContext,
    ) -> (Entity<ChannelView>, &mut VisualTestContext) {
        let general = crate::preview::channel("general").unwrap();
        let (view, cx) = open(general, cx);
        focus_composer(&view, cx);
        // At the newest messages, past the New messages line it opens at.
        scroll_to_end(&view, cx);
        cx.update(|window, cx| window.draw(cx).clear(cx));
        (view, cx)
    }

    /// A message from someone else, `ms` after the newest one in `view`.
    fn arrives(view: &Entity<ChannelView>, id: &str, ms: i64, cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                let model = view.model.as_ref().unwrap();
                let last = model.posts.iter().rfind(|post| !post.mine).unwrap();
                let post = Post {
                    id: id.to_string().into(),
                    body: "Are we still on for three?".into(),
                    created_ms: outgoing::newest_post_ms(&model.posts) + ms,
                    status: PostStatus::Sent,
                    continues: false,
                    ..last.clone()
                };
                view.append_posts(vec![post], cx);
            });
            window.draw(cx).clear(cx);
        });
    }

    /// #1894, reworked: a message that lands while the user writes with
    /// the newest messages in view is seen; one that lands while they look
    /// away counts until they type with it in view, and the line saying so
    /// takes the typing line's room, moving nothing.
    #[gpui_kit::test]
    fn new_messages_while_writing_count_only_what_was_out_of_view(cx: &mut TestAppContext) {
        let (view, cx) = writing_in_general(cx);
        let count =
            |cx: &mut VisualTestContext| cx.update(|_, cx| view.read(cx).written_meanwhile_count());
        let transcript =
            |cx: &mut VisualTestContext| cx.update(|_, cx| view.read(cx).transcript_bounds.get());
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        assert!(cx.update(|_, cx| view.read(cx).window_active));
        assert!(cx.update(|_, cx| view.read(cx).at_newest(cx)));
        cx.simulate_input("on it");
        assert_eq!(count(cx), 0);

        // Read as it lands, above the box.
        arrives(&view, "seen", 1_000, cx);
        assert_eq!(count(cx), 0);

        // Away in another window: it waits.
        let before = transcript(cx);
        cx.deactivate_window();
        arrives(&view, "missed", 2_000, cx);
        assert_eq!(count(cx), 1);
        assert_eq!(transcript(cx), before, "the line moves nothing");

        // Back, it still says so until the user types with it in view.
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        assert_eq!(count(cx), 1);
        cx.simulate_input(", see you");
        assert_eq!(count(cx), 0);
    }

    /// #2006: with Threads or Drafts over the channel, a message that
    /// arrives isn't seen, although the window is active and the list is at
    /// its end; back in the channel it counts until the user types.
    #[gpui_kit::test]
    fn new_messages_behind_threads_or_drafts_are_not_seen(cx: &mut TestAppContext) {
        let (view, cx) = writing_in_general(cx);
        let count =
            |cx: &mut VisualTestContext| cx.update(|_, cx| view.read(cx).written_meanwhile_count());
        // A full history window: 200 posts, the oldest dropped as one comes.
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                let mut model = (**view.model.as_ref().unwrap()).clone();
                let template = model.posts.iter().rfind(|post| !post.mine).unwrap().clone();
                let start = outgoing::newest_post_ms(&model.posts);
                let mut at = 0;
                while model.posts.len() < 200 {
                    at += 1;
                    model.posts.push(Post {
                        id: format!("filler-{at}").into(),
                        created_ms: start + at,
                        continues: false,
                        ..template.clone()
                    });
                }
                view.set_model(Some(model), window, cx);
                let list = view.list.clone();
                list.update(cx, |list, cx| list.scroll_to_end(cx));
            });
            window.draw(cx).clear(cx);
        });
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        cx.simulate_input("on it");

        // Threads opens over the channel: the window says so.
        cx.update(|_, cx| view.update(cx, |view, _| view.set_in_view(false)));
        // Sync's patch for the window: the oldest post out, the new one in.
        let oldest = cx.update(|_, cx| view.read(cx).model.as_ref().unwrap().posts[0].id.clone());
        view.update(cx, |view, cx| view.remove_posts(&[oldest], cx));
        arrives(&view, "behind", 1_000, cx);
        assert_eq!(
            cx.update(|_, cx| view.read(cx).model.as_ref().unwrap().posts.len()),
            200
        );
        assert!(cx.update(|_, cx| view.read(cx).at_newest(cx)));
        assert_eq!(count(cx), 1);

        // Back in the channel: still new until the user types there.
        cx.update(|_, cx| view.update(cx, |view, _| view.set_in_view(true)));
        assert_eq!(count(cx), 1);
        cx.simulate_input(" now");
        assert_eq!(count(cx), 0);
    }

    /// #1894: what the user has seen goes by the server's clock, so a
    /// message the server stamped ahead of this computer's clock, already on
    /// screen when writing began, isn't new.
    #[test]
    fn the_newest_post_seen_goes_by_the_servers_clock() {
        let post = |id: &str, created_ms, mine| Post {
            created_ms,
            mine,
            ..post(id, "Today")
        };
        let ahead = now_ms() + 30_000;
        let posts = [post("a", 1_000, false), post("b", ahead, false)];
        let seen = outgoing::newest_post_ms(&posts);
        assert_eq!(seen, ahead);
        assert_eq!(outgoing::written_meanwhile(&posts, seen), 0);
        let later = [
            posts[0].clone(),
            posts[1].clone(),
            post("c", ahead + 1, false),
        ];
        assert_eq!(outgoing::written_meanwhile(&later, seen), 1);
    }

    /// The composer's row for a send shows as sync's copy will: the time of
    /// the send, and in the run of the user's own posts above it.
    #[test]
    fn an_outgoing_row_is_stamped_as_its_synced_copy_will_be() {
        let now = now_ms();
        let zone = crate::clock::zone();
        let today = jiff::Timestamp::from_millisecond(now)
            .unwrap()
            .to_zoned(zone.clone())
            .date();
        let (time, day, date) = crate::transcript::when(now, &zone, today);
        let mine = |ago: i64| Post {
            mine: true,
            created_ms: now - ago,
            ..post("p", &day)
        };
        assert_eq!(
            outgoing_stamp(&[mine(60_000)], now),
            (time, day.clone(), date, true)
        );
        assert!(outgoing_stamp(&[mine(matty_model::messages::GROUP_MS)], now).3);
        assert!(!outgoing_stamp(&[mine(matty_model::messages::GROUP_MS + 1)], now).3);
        let theirs = Post {
            mine: false,
            ..mine(1_000)
        };
        assert!(!outgoing_stamp(&[theirs], now).3);
        assert!(!outgoing_stamp(&[], now).3);
    }

    /// Enter puts the message up as sent in the same update that empties
    /// the box, without rebuilding the list; sync's copy and the server's
    /// take its place without changing it, and only a send the server
    /// hasn't taken within the grace dims as pending.
    #[gpui_kit::test]
    fn a_send_looks_sent_at_once_and_dims_only_when_slow(cx: &mut TestAppContext) {
        use crate::post_row::{SEND_GRACE_MS, settling};
        let (view, cx) = writing_in_general(cx);
        // Sends made in the millisecond the pane opened count as older.
        std::thread::sleep(std::time::Duration::from_millis(2));
        let list = cx.update(|_, cx| view.read(cx).list.entity_id());
        let last = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                let view = view.read(cx);
                let post = view.model.as_ref().unwrap().posts.last().unwrap().clone();
                let looks_sent = settling(&post, false, view.send_grace.slow_through());
                (post, looks_sent, view.rows.len())
            })
        };

        // The name sync writes on the user's posts, as the window passes it.
        let own = cx.update(|_, cx| {
            let view = view.read(cx);
            let post = view
                .model
                .as_ref()
                .unwrap()
                .posts
                .iter()
                .find(|post| post.mine);
            post.unwrap().clone()
        });
        cx.update(|_, cx| view.update(cx, |view, _| view.set_my_name(own.author.clone())));
        let header = |post: &Post, cx: &mut VisualTestContext| {
            let profile = cx.update(|_, cx| {
                let view = view.read(cx);
                author_profile(view.model.as_ref().unwrap(), &view.profile_index, post).cloned()
            });
            (post.author.clone(), post.author_id.clone(), profile)
        };

        cx.simulate_input("Looks good, shipping it");
        cx.simulate_keystrokes("enter");
        let (sent, looks_sent, rows) = last(cx);
        assert_eq!(sent.body.as_ref(), "Looks good, shipping it");
        assert!(!sent.continues, "it heads a group, so its header shows");
        assert_eq!(
            header(&sent, cx),
            header(&own, cx),
            "the header names the user, with their avatar, as the server's post will"
        );
        assert!(header(&sent, cx).2.is_some());
        assert_eq!(sent.status, PostStatus::Pending);
        assert!(looks_sent, "drawn as sent from the start");
        assert_eq!(
            cx.update(|_, cx| view.read(cx).composer.read(cx).value(cx)),
            ""
        );
        assert_eq!(
            cx.update(|_, cx| view.read(cx).list.entity_id()),
            list,
            "the list stays"
        );
        draw(cx);

        // The server takes it within the grace: its post replaces the row
        // under a new id, with the same time and place in the run.
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(300));
        view.update(cx, |view, cx| {
            view.remove_posts(std::slice::from_ref(&sent.id), cx);
            view.append_posts(
                vec![Post {
                    id: "p-server".into(),
                    status: PostStatus::Sent,
                    // Before the next send, which the real clock times.
                    created_ms: sent.created_ms + 1,
                    // The server's post names its author as sync does.
                    author: own.author.clone(),
                    author_id: own.author_id.clone(),
                    ..sent.clone()
                }],
                cx,
            );
        });
        draw(cx);
        let (confirmed, _, rows_after) = last(cx);
        assert_eq!(rows_after, rows);
        assert_eq!(header(&confirmed, cx), header(&sent, cx));
        assert_eq!(
            (&confirmed.time, &confirmed.day, confirmed.continues),
            (&sent.time, &sent.day, sent.continues)
        );

        // One the server doesn't answer stays sent-looking through the
        // grace, then dims.
        cx.simulate_input("Release notes are in the doc");
        cx.simulate_keystrokes("enter");
        draw(cx);
        let (slow, looks_sent, _) = last(cx);
        assert!(looks_sent);
        assert!(
            slow.continues,
            "it joins the user's run, as sync's copy will"
        );
        let grace = u64::try_from(SEND_GRACE_MS).unwrap();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(grace - 200));
        cx.run_until_parked();
        assert!(last(cx).1);
        let drawn = cx.update(|_, cx| view.read(cx).transcript_gen);
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(400));
        cx.run_until_parked();
        assert!(!last(cx).1, "past the grace it reads Sending…");
        assert_ne!(
            cx.update(|_, cx| view.read(cx).transcript_gen),
            drawn,
            "the messages draw again to say so"
        );
    }

    /// #188: the draft's link is asked about once typing pauses, once per
    /// link; its card shows above the composer, Remove preview hides it,
    /// and the sent post goes without a preview.
    #[gpui_kit::test]
    fn a_drafts_link_is_previewed_once_and_removing_it_sends_without_one(cx: &mut TestAppContext) {
        use crate::draft_link::PAUSE;
        let general = crate::preview::channel("general").unwrap();
        let (view, cx) = open(general.clone(), cx);
        let events = cx.update(|_, cx| {
            crate::surface::heard(&view, cx, |event: &ChannelEvent| match event {
                ChannelEvent::Post(PostEvent::PreviewLink(_)) | ChannelEvent::Send { .. } => {
                    Some(event.clone())
                }
                _ => None,
            })
        });
        focus_composer(&view, cx);
        let url = "https://github.com/karyalabs/matty";
        let shown = |cx: &mut VisualTestContext| {
            view.update(cx, |view, cx| {
                view.link
                    .preview(
                        "composer.link-preview".into(),
                        cx,
                        |_, _, _| {},
                        |_, _, _| {},
                    )
                    .is_some()
            })
        };

        // Nothing is asked before typing pauses, then the link once.
        cx.simulate_input("see https://github.com/karyalabs/matty");
        cx.run_until_parked();
        cx.executor().advance_clock(PAUSE / 2);
        cx.run_until_parked();
        assert!(events.borrow().is_empty(), "nothing before the pause");
        cx.executor().advance_clock(PAUSE);
        cx.run_until_parked();
        assert_eq!(
            events.borrow_mut().drain(..).collect::<Vec<_>>(),
            [ChannelEvent::Post(PostEvent::PreviewLink(url.into()))]
        );

        // More words around the same link ask nothing more.
        cx.simulate_input(" today");
        cx.executor().advance_clock(PAUSE * 2);
        cx.run_until_parked();
        assert!(events.borrow().is_empty(), "same link, no new ask");

        // The answer shows the card; Remove preview hides it.
        assert!(!shown(cx), "no card before the answer");
        view.update(cx, |view, cx| {
            view.set_link_preview(
                url,
                Some(crate::embeds::LinkCard {
                    url: url.into(),
                    site_name: "GitHub".into(),
                    title: "karyalabs/matty".into(),
                    description: SharedString::default(),
                    image: None,
                }),
                cx,
            )
        });
        assert!(shown(cx));
        cx.update(|_, cx| view.update(cx, |view, _| view.link.remove()));
        assert!(!shown(cx));

        // Sent without its preview.
        view.update_in(cx, |view, window, cx| {
            let text = view.composer.read(cx).value(cx);
            view.send(text, window, cx);
        });
        cx.run_until_parked();
        assert!(matches!(
            events.borrow().as_slice(),
            [ChannelEvent::Send { unfurl: false, .. }]
        ));
    }

    /// A channel whose posts the server didn't give says so, with a way to
    /// ask again: over nothing it must not read as a new, empty channel, and
    /// over kept messages the line is at their end.
    #[gpui_kit::test]
    fn a_channel_that_could_not_load_says_so(cx: &mut TestAppContext) {
        let mut general = crate::preview::channel("general").unwrap();
        let mut kept = general.clone();
        kept.posts.truncate(2);
        kept.first_unread = None;
        general.posts.clear();
        let (view, cx) = open(general, cx);
        cx.simulate_resize(gpui_kit::size(px(800.), px(600.)));
        let asked = cx.update(|_, cx| {
            crate::surface::heard(&view, cx, |event| {
                matches!(event, ChannelEvent::LoadAgain).then_some(())
            })
        });
        let press = |id: &'static str, cx: &mut VisualTestContext| {
            cx.run_until_parked();
            let button = cx.debug_bounds(id).expect("a way to ask again").center();
            cx.simulate_click(button, Modifiers::default());
            cx.run_until_parked();
        };
        view.update(cx, |view, cx| view.set_load_failed(true, cx));
        press("channel.load-again", cx);
        assert_eq!(asked.borrow().len(), 1);
        assert_eq!(
            view.read_with(cx, |view, _| view.first_load),
            FirstLoad::Trying
        );
        view.update_in(cx, |view, window, cx| {
            view.set_model(Some(kept), window, cx);
            view.set_history(true, true, false, cx);
            view.set_load_failed(true, cx);
        });
        press("channel.newer.retry", cx);
        assert_eq!(asked.borrow().len(), 2);
        view.update(cx, |view, cx| view.set_load_failed(false, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("channel.newer.retry").is_none());
    }

    /// #114: a draft changed on another device replaces the composer only
    /// while the user has nothing unsaved in it.
    #[gpui_kit::test]
    fn a_draft_from_elsewhere_never_overwrites_unsaved_typing(cx: &mut TestAppContext) {
        use crate::composer_draft::{DraftBook, DraftKey, Kept};
        let general = crate::preview::channel("general").unwrap();
        let (view, cx) = open(general, cx);
        let remote = |text: &str, cx: &mut VisualTestContext| {
            let kept = Kept {
                text: text.to_owned().into(),
                ..Kept::default()
            };
            cx.update(|window, cx| {
                DraftBook::put(DraftKey::channel("general"), kept, cx);
                view.update(cx, |view, cx| view.refresh_draft(window, cx));
            });
            cx.run_until_parked();
            cx.update(|_, cx| view.read(cx).composer.read(cx).value(cx).to_string())
        };
        assert_eq!(remote("from the web app", cx), "from the web app");
        focus_composer(&view, cx);
        cx.simulate_input("!");
        cx.run_until_parked();
        assert_eq!(remote("edited again", cx), "from the web app!");
    }

    /// A channel view on the preview's #general, focus in its transcript.
    fn general_view(cx: &mut TestAppContext) -> (Entity<ChannelView>, &mut VisualTestContext) {
        open(crate::preview::channel("general").unwrap(), cx)
    }

    /// Selects `post` in the transcript, with focus there, as Up does.
    fn select_post(view: &Entity<ChannelView>, post: &str, cx: &mut VisualTestContext) {
        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                let posts = &this.model.as_ref().unwrap().posts;
                let row = this
                    .rows
                    .iter()
                    .position(|row| matches!(row, Row::Post(i) if posts[*i].id == post))
                    .unwrap();
                this.selection = Some(row);
                window.focus(&this.list_focus, cx);
                this.notify_posts(cx);
            });
            window.draw(cx).clear(cx);
        });
    }

    /// A PDF's card opens it over the window, on `bytes`, once the view has
    /// said what it is (pages, a password asked for, or a refusal).
    #[cfg(pdf)]
    fn open_pdf(view: &Entity<ChannelView>, bytes: &'static [u8], cx: &mut VisualTestContext) {
        use crate::surface::PostHost as _;
        // The PDF is read and drawn on threads of its own.
        cx.executor().allow_parking();
        // What a click on the card runs, and what the window then does.
        view.update_in(cx, |view, window, cx| {
            view.view_post_file("f-notes".into(), window, cx);
            view.set_pdf(&"f-notes".into(), Some(bytes.into()), window, cx);
        });
        settle_pdf(cx);
    }

    /// Draws until the PDF's threads have had time to answer.
    #[cfg(pdf)]
    fn settle_pdf(cx: &mut VisualTestContext) {
        for _ in 0..40 {
            draw(cx);
            // A field takes the focus on the next frame.
            cx.update(|window, cx| window.simulate_next_frame(cx));
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    /// #2086: a PDF opens inside Matty. The pages have the focus, so keys
    /// scroll them; the window's own Find and zoom shortcuts work on the
    /// document; Escape first closes the search, then the viewer.
    #[cfg(pdf)]
    #[gpui_kit::test]
    fn a_pdf_opens_over_the_window_and_takes_the_keys(cx: &mut TestAppContext) {
        let (view, cx) = general_view(cx);
        cx.update(|_, cx| crate::actions::bind(cx));
        cx.simulate_resize(gpui_kit::size(px(900.), px(700.)));
        open_pdf(&view, crate::preview::PDF_FIXTURE, cx);
        let pdf = |cx: &mut VisualTestContext| {
            view.read_with(cx, |view, cx| {
                view.pdf
                    .as_ref()
                    .map(|(viewer, _)| viewer.read(cx).state(cx))
            })
        };
        let opened = pdf(cx).expect("the viewer is open");
        assert_eq!((opened.page, opened.pages, opened.finding), (0, 12, false));

        cx.simulate_keystrokes("end");
        settle_pdf(cx);
        assert_eq!(pdf(cx).unwrap().page, 11, "End goes to the last page");

        cx.dispatch_action(crate::actions::ZoomIn);
        settle_pdf(cx);
        assert!(pdf(cx).unwrap().zoom > opened.zoom);

        cx.dispatch_action(crate::actions::FocusSearch);
        settle_pdf(cx);
        cx.simulate_input("review");
        settle_pdf(cx);
        let found = pdf(cx).unwrap();
        assert!(
            found.finding && found.summary.ends_with("of 27"),
            "{found:?}"
        );

        cx.simulate_keystrokes("escape");
        settle_pdf(cx);
        assert!(!pdf(cx).expect("still open").finding);
        cx.simulate_keystrokes("escape");
        settle_pdf(cx);
        assert!(pdf(cx).is_none(), "the document is let go");
        assert!(!view.read_with(cx, |view, _| view.lightbox_handle.is_open()));
    }

    /// A PDF that can't be shown says why, and Download still works.
    #[cfg(pdf)]
    #[gpui_kit::test]
    fn a_pdf_that_cannot_show_can_still_be_downloaded(cx: &mut TestAppContext) {
        let (view, cx) = general_view(cx);
        let saved = cx.update(|_, cx| {
            crate::surface::heard(&view, cx, |event: &ChannelEvent| match event {
                ChannelEvent::Post(PostEvent::SaveFile(file)) => Some(file.clone()),
                _ => None,
            })
        });
        open_pdf(&view, b"not a PDF", cx);
        let download = cx.debug_bounds("pdf-download").expect("Download");
        cx.simulate_click(download.center(), Default::default());
        draw(cx);
        assert_eq!(*saved.borrow(), [SharedString::from("f-notes")]);
        assert_eq!(
            view.read_with(cx, |view, cx| {
                let (viewer, _) = view.pdf.as_ref().expect("still open");
                viewer.read(cx).state(cx).notice
            }),
            Some(t!("pdf-unreadable"))
        );
    }

    /// A locked PDF asks for its password, with the focus in its field.
    #[cfg(pdf)]
    #[gpui_kit::test]
    fn a_locked_pdf_asks_for_its_password(cx: &mut TestAppContext) {
        let (view, cx) = general_view(cx);
        open_pdf(&view, include_bytes!("pdf_viewer/locked.pdf"), cx);
        let notice = |cx: &mut VisualTestContext| {
            view.read_with(cx, |view, cx| {
                let (viewer, _) = view.pdf.as_ref().expect("open");
                viewer.read(cx).state(cx).notice
            })
        };
        assert_eq!(notice(cx), Some(t!("pdf-locked")));
        for (password, opens) in [("wrong", false), ("matty", true)] {
            cx.simulate_input(password);
            cx.simulate_keystrokes("enter");
            settle_pdf(cx);
            assert_eq!(notice(cx).is_none(), opens, "{password}");
            cx.simulate_keystrokes("secondary-a");
        }
    }

    /// Cmd/Ctrl+P asks how to print, over the pages, and Escape closes only
    /// that. What is typed there never reaches the composer behind.
    #[cfg(all(pdf, not(windows)))]
    #[gpui_kit::test]
    fn a_pdf_asks_how_to_print(cx: &mut TestAppContext) {
        let (view, cx) = general_view(cx);
        cx.update(|_, cx| crate::actions::bind(cx));
        open_pdf(&view, crate::preview::PDF_FIXTURE, cx);
        cx.simulate_keystrokes("secondary-p");
        settle_pdf(cx);
        // Whatever printers this computer has.
        assert!(cx.debug_bounds("cancel-print").is_some());
        cx.simulate_input("1");
        cx.simulate_keystrokes("escape");
        settle_pdf(cx);
        assert!(cx.debug_bounds("cancel-print").is_none());
        view.read_with(cx, |view, cx| {
            assert!(view.lightbox_handle.is_open());
            assert_eq!(view.composer.read(cx).value(cx).to_string(), "");
        });
    }

    /// A form is filled in and a copy of it saved. Closing asks first while
    /// something in it isn't saved.
    #[cfg(pdf)]
    #[gpui_kit::test]
    fn a_form_is_filled_in_and_saved(cx: &mut TestAppContext) {
        let (view, cx) = general_view(cx);
        cx.update(|_, cx| crate::actions::bind(cx));
        open_pdf(&view, include_bytes!("pdf_viewer/form.pdf"), cx);
        let state = |cx: &mut VisualTestContext| {
            view.read_with(cx, |view, cx| {
                let (viewer, _) = view.pdf.as_ref().expect("open");
                viewer.read(cx).state(cx)
            })
        };
        assert!(cx.debug_bounds("pdf-save").is_none(), "nothing to save");
        // Its first field.
        cx.simulate_keystrokes("tab");
        settle_pdf(cx);
        cx.simulate_input("Gracex");
        cx.simulate_keystrokes("backspace");
        settle_pdf(cx);

        // Enter leaves the field. Escape would then lose what is in it.
        let close = |cx: &mut VisualTestContext| {
            cx.simulate_keystrokes("enter");
            settle_pdf(cx);
            cx.simulate_keystrokes("escape");
            settle_pdf(cx);
        };
        close(cx);
        let asked = state(cx);
        assert!(asked.edited && asked.asks_to_leave);
        cx.simulate_keystrokes("escape");
        settle_pdf(cx);
        assert!(!state(cx).asks_to_leave);

        let save = cx.debug_bounds("pdf-save").expect("Save a copy");
        cx.simulate_click(save.center(), Default::default());
        settle_pdf(cx);
        let folder = tempfile::tempdir().unwrap();
        let copy = folder.path().join("signed.pdf");
        cx.simulate_new_path_selection(|_| Some(copy.clone()));
        settle_pdf(cx);
        assert!(!state(cx).edited);
        let saved = blood_pdf_gpui::blood_pdf::Document::open(std::fs::read(&copy).unwrap());
        let fields = saved.unwrap().fields(0).unwrap();
        assert!(fields.iter().any(|field| field.value == "Grace"));

        cx.simulate_keystrokes("escape");
        settle_pdf(cx);
        assert!(!view.read_with(cx, |view, _| view.lightbox_handle.is_open()));
    }

    /// #152: the keyboard journey. Enter on a post with images opens the
    /// lightbox on its first, Left and Right move between the post's
    /// images, and Escape closes it with focus back on the same post.
    #[gpui_kit::test]
    fn the_lightbox_opens_moves_and_closes_back_on_the_post(cx: &mut TestAppContext) {
        let (view, cx) = general_view(cx);
        let state = |cx: &mut VisualTestContext| {
            cx.update(|window, cx| {
                let this = view.read(cx);
                let lightbox = this.lightbox.read(cx);
                (
                    this.lightbox_handle.is_open(),
                    lightbox.index(),
                    lightbox.current().map(|image| image.name.to_string()),
                    this.list_focus.is_focused(window),
                )
            })
        };
        let viewed = cx.update(|_, cx| {
            crate::surface::heard(&view, cx, |event: &ChannelEvent| match event {
                ChannelEvent::Post(PostEvent::ViewImages(ids)) => Some(ids.clone()),
                _ => None,
            })
        });

        // A post without images leaves Enter alone.
        select_post(&view, "p8", cx);
        cx.simulate_keystrokes("enter");
        draw(cx);
        assert!(!state(cx).0);

        // Two images and a PDF: the lightbox holds the two images.
        select_post(&view, "p8b", cx);
        let selected = cx.update(|_, cx| view.read(cx).selection);
        cx.simulate_keystrokes("enter");
        draw(cx);
        let name = |name: &str| Some(name.to_owned());
        assert_eq!(state(cx), (true, 0, name("sidebar-mockup.png"), false));
        assert_eq!(
            viewed.borrow().as_slice(),
            [vec![
                SharedString::from("f-mockup"),
                SharedString::from("f-mockup-dark")
            ]],
            "sync is asked for the full-size images"
        );

        cx.simulate_keystrokes("right");
        draw(cx);
        assert_eq!(state(cx), (true, 1, name("sidebar-mockup-dark.png"), false));
        cx.simulate_keystrokes("right");
        draw(cx);
        assert_eq!(state(cx).1, 0, "Right wraps to the first image");
        cx.simulate_keystrokes("left");
        draw(cx);
        assert_eq!(state(cx).1, 1, "Left wraps to the last image");

        cx.simulate_keystrokes("escape");
        draw(cx);
        assert_eq!(state(cx), (false, 1, name("sidebar-mockup-dark.png"), true));
        assert_eq!(
            cx.update(|_, cx| view.read(cx).selection),
            selected,
            "the post it opened from is still selected"
        );
    }

    /// A second click on a post's More button, or a right-click on the
    /// same post, closes the menu the first opened instead of reopening it.
    #[gpui_kit::test]
    fn post_menus_close_on_a_second_click(cx: &mut TestAppContext) {
        let (view, cx) = general_view(cx);
        select_post(&view, "p8", cx);
        let open =
            |cx: &mut VisualTestContext| cx.update(|_, cx| view.read(cx).menu.read(cx).is_open());
        press("More actions", (0., 0.), MouseButton::Left, cx);
        assert!(open(cx));
        press("More actions", (0., 0.), MouseButton::Left, cx);
        assert!(!open(cx), "the second click closes it");
        press("More actions", (0., 0.), MouseButton::Left, cx);
        assert!(open(cx));
        cx.simulate_keystrokes("escape");
        // On the post's text, left of its hover bar, which hides while the
        // right-click menu is open (#2148).
        let text = label_center("More actions", cx) - point(px(240.), px(0.));
        press_at(text, MouseButton::Right, cx);
        assert!(open(cx));
        assert!(
            cx.update(|window, _| window.try_find_by_label("More actions").is_none()),
            "the menu holds the bar's actions"
        );
        press_at(text, MouseButton::Right, cx);
        assert!(!open(cx), "the second right-click closes it");
    }

    #[test]
    fn channel_info_offers_only_what_the_user_may_do() {
        let mut channel = crate::preview::channel("general").unwrap();
        channel.rights = ChannelRights {
            archive: false,
            convert: false,
            ..ChannelRights::default()
        };
        channel.banner = Some(matty_api::models::ChannelBanner::default());
        assert_eq!(ChannelTask::of(&channel), [ChannelTask::CreateLike]);
        channel.rights.archive = true;
        channel.rights.convert = true;
        channel.rights.banner = true;
        assert_eq!(
            ChannelTask::of(&channel),
            [
                ChannelTask::Banner,
                ChannelTask::CreateLike,
                ChannelTask::Convert,
                ChannelTask::Archive
            ]
        );
        channel.archived = true;
        assert_eq!(ChannelTask::of(&channel), [ChannelTask::CreateLike]);
        channel.archived = false;
        channel.banner = None;
        assert!(!ChannelTask::of(&channel).contains(&ChannelTask::Banner));
    }

    /// The header's Channel actions and Channel menu buttons close their
    /// menu on a second click, in the main window, where the header also
    /// drags the window.
    #[gpui_kit::test]
    fn header_menus_close_on_a_second_click(cx: &mut TestAppContext) {
        let (view, cx) = general_view(cx);
        view.update(cx, |this, cx| {
            this.set_chrome(
                crate::chrome::PaneChrome {
                    drag: true,
                    controls: true,
                    ..Default::default()
                },
                cx,
            )
        });
        let open = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                let this = view.read(cx);
                (
                    this.menu.read(cx).is_open(),
                    this.header_menu.read(cx).is_open(),
                )
            })
        };
        press("Channel actions", (0., 0.), MouseButton::Left, cx);
        assert_eq!(open(cx), (true, false));
        press("Channel actions", (0., 0.), MouseButton::Left, cx);
        assert_eq!(open(cx), (false, false), "the second click closes it");
        press("Channel menu", (0., 0.), MouseButton::Left, cx);
        assert_eq!(open(cx), (false, true));
        press("Channel menu", (0., 0.), MouseButton::Left, cx);
        assert_eq!(open(cx), (false, false), "the second click closes it");
    }

    /// A post's hover bar goes once its menu closes and the pointer
    /// leaves the post, however the menu closed.
    #[gpui_kit::test]
    fn a_posts_hover_bar_goes_with_its_menu(cx: &mut TestAppContext) {
        let (_view, cx) = general_view(cx);
        // Onto p8's text, left of its code block's Copy button.
        let hover_post = |cx: &mut VisualTestContext| {
            draw(cx);
            let copy = cx.update(|window, _| window.find_by_label("Copy code").bounds());
            let at = copy.center() - point(px(300.), px(0.));
            cx.simulate_mouse_move(at, None, Modifiers::none());
            draw(cx);
        };
        let bar_after_leaving = |cx: &mut VisualTestContext| {
            draw(cx);
            cx.simulate_mouse_move(point(px(400.), px(4.)), None, Modifiers::none());
            draw(cx);
            cx.simulate_mouse_move(point(px(410.), px(6.)), None, Modifiers::none());
            draw(cx);
            cx.update(|window, _| window.try_find_by_label("More actions").is_some())
        };
        hover_post(cx);
        assert!(cx.update(|window, _| window.try_find_by_label("More actions").is_some()));
        press("More actions", (0., 0.), MouseButton::Left, cx);
        cx.simulate_keystrokes("escape");
        assert!(!bar_after_leaving(cx), "closed with Escape");

        hover_post(cx);
        press("More actions", (0., 0.), MouseButton::Left, cx);
        press("More actions", (0., 0.), MouseButton::Left, cx);
        assert!(!bar_after_leaving(cx), "closed with a second click");

        hover_post(cx);
        press("More actions", (0., 0.), MouseButton::Left, cx);
        press("Copy text", (0., 0.), MouseButton::Left, cx);
        assert!(!bar_after_leaving(cx), "closed by picking an item");

        hover_post(cx);
        let text = label_center("More actions", cx) - point(px(240.), px(0.));
        press_at(text, MouseButton::Right, cx);
        cx.simulate_keystrokes("escape");
        assert!(
            !bar_after_leaving(cx),
            "a right-click menu closed with Escape"
        );

        hover_post(cx);
        let text = label_center("More actions", cx) - point(px(240.), px(0.));
        press_at(text, MouseButton::Right, cx);
        press_at(text, MouseButton::Right, cx);
        assert!(
            !bar_after_leaving(cx),
            "a right-click menu closed by another"
        );
    }

    /// A left click that closes a post's menu only closes it, as a menu
    /// over the web app's backdrop does: the post it lands on does not open
    /// its thread until a further click.
    #[gpui_kit::test]
    fn the_click_that_closes_a_menu_opens_no_thread(cx: &mut TestAppContext) {
        let (view, cx) = general_view(cx);
        let opened = cx.update(|_, cx| {
            crate::surface::heard(&view, cx, |event| {
                matches!(event, ChannelEvent::OpenThread(_)).then_some(())
            })
        });
        let click = |at: Point<Pixels>, cx: &mut VisualTestContext| {
            press_at(at, MouseButton::Left, cx);
        };
        draw(cx);
        // The empty end of p6's first line, which opens its thread.
        let avatar = place("post.p6.avatar", cx).expect("p6 shows its avatar");
        let size = cx.update(|window, _| window.viewport_size());
        let thread_line = point(size.width - px(60.), avatar.center().y);
        click(thread_line, cx);
        assert_eq!(
            opened.borrow().len(),
            1,
            "a click on the post opens its thread"
        );

        // A right-click on p8, the next post, opens its menu.
        let p8 = place("post.p8.avatar", cx).expect("p8 shows its avatar");
        let on_p8 = point(size.width - px(60.), p8.center().y);
        press_at(on_p8, MouseButton::Right, cx);
        assert!(cx.update(|_, cx| view.read(cx).menu.read(cx).is_open()));
        click(thread_line, cx);
        assert!(!cx.update(|_, cx| view.read(cx).menu.read(cx).is_open()));
        assert_eq!(
            opened.borrow().len(),
            1,
            "the click that closed the menu opened a thread"
        );
        click(thread_line, cx);
        assert_eq!(opened.borrow().len(), 2, "a further click opens it");
    }

    /// The thread Shift+Up opens is fetched once the channel has been open
    /// for a moment, and another one as the pointer rests on its replies or
    /// presses on its message; passing by asks for nothing.
    #[gpui_kit::test]
    fn threads_about_to_open_are_prepared(cx: &mut TestAppContext) {
        let mut model = crate::preview::channel("general").unwrap();
        let replies = model.posts.iter().find_map(|post| post.replies.clone());
        let last = model.posts.len() - 1;
        let shown = [
            model.posts[last - 1].id.clone(),
            model.posts[last].id.clone(),
        ];
        for post in &mut model.posts[last - 1..] {
            post.kind = PostKind::default();
            post.replies = replies.clone();
        }
        let [other, newest] = shown;
        let (view, cx) = open(model, cx);
        let prepared = cx.update(|_, cx| {
            crate::surface::heard(&view, cx, |event| match event {
                ChannelEvent::PrepareThread(root) => Some(root.clone()),
                _ => None,
            })
        });
        let wait = |rest: Duration, cx: &mut VisualTestContext| {
            cx.executor().advance_clock(rest);
            draw(cx);
        };
        draw(cx);
        assert_eq!(prepared.take(), Vec::<SharedString>::new(), "just opened");
        wait(CHANNEL_REST, cx);
        assert_eq!(prepared.take(), [newest]);

        let footer = place(&format!("post.{other}.thread"), cx).expect("its replies show");
        cx.simulate_mouse_move(footer.center(), None, Modifiers::none());
        cx.simulate_mouse_move(point(px(1.), px(1.)), None, Modifiers::none());
        wait(THREAD_HOVER, cx);
        assert_eq!(prepared.take(), Vec::<SharedString>::new(), "passed by");
        cx.simulate_mouse_move(footer.center(), None, Modifiers::none());
        wait(THREAD_HOVER, cx);
        assert_eq!(prepared.take(), std::slice::from_ref(&other));

        let avatar = place(&format!("post.{other}.avatar"), cx).expect("the post shows");
        let width = cx.update(|window, _| window.viewport_size().width);
        let line = point(width - px(60.), avatar.center().y);
        cx.simulate_mouse_down(line, MouseButton::Left, Modifiers::none());
        wait(Duration::ZERO, cx);
        assert_eq!(prepared.take(), [other]);
    }

    /// With one post's menu open, a click on another post's More actions
    /// closes it and opens that post's menu in the same click; a second
    /// click there closes it. A press on one's own More still toggles.
    #[gpui_kit::test]
    fn a_click_on_another_posts_more_moves_its_menu_there(cx: &mut TestAppContext) {
        let (view, cx) = general_view(cx);
        let open =
            |cx: &mut VisualTestContext| cx.update(|_, cx| view.read(cx).menu.read(cx).is_open());
        // Hovers `post`, then clicks its More actions.
        let more = |post: &str, cx: &mut VisualTestContext| {
            draw(cx);
            let avatar = place(&format!("post.{post}.avatar"), cx).expect("the post is shown");
            let size = cx.update(|window, _| window.viewport_size());
            let on_post = point(size.width - px(300.), avatar.center().y);
            cx.simulate_mouse_move(on_post, None, Modifiers::none());
            draw(cx);
            let at = place(&format!("post.{post}.more"), cx)
                .expect("the post shows its hover bar")
                .center();
            press_at(at, MouseButton::Left, cx);
        };
        more("p6", cx);
        assert!(open(cx), "p6's menu opens");
        more("p8", cx);
        assert!(open(cx), "the click moved the menu to p8");
        more("p8", cx);
        assert!(!open(cx), "a second click on p8's More closes it");
    }

    /// A scroll of the transcript clears the line under the composer that
    /// names the hovered link: the link may have gone from under the
    /// pointer, or unloaded with its row, and says nothing more of itself.
    #[gpui_kit::test]
    fn a_scroll_clears_the_hovered_links_address(cx: &mut TestAppContext) {
        let (view, cx) = general_view(cx);
        draw(cx);
        cx.update(|window, cx| {
            crate::link_status::hover(Some(&"https://example.com/a".into()), window, cx)
        });
        draw(cx);
        assert!(
            cx.update(|window, cx| crate::link_status::hovered(window, cx))
                .is_some()
        );
        cx.update(|_, cx| {
            let list = view.read(cx).list.clone();
            list.update(cx, |list, cx| {
                list.scroll_to_offset(
                    gpui_kit::ListOffset {
                        item_ix: 0,
                        offset_in_item: px(0.),
                    },
                    cx,
                );
            });
            // The transcript draws again as it scrolls, as for its
            // floating day.
            view.update(cx, |this, cx| this.notify_posts(cx));
        });
        draw(cx);
        assert!(
            cx.update(|window, cx| crate::link_status::hovered(window, cx))
                .is_none(),
            "a scroll clears it"
        );
    }

    /// Copy text and C copy the message as written, Markdown and all, as
    /// Mattermost does; Copy as plain text drops the Markdown.
    #[gpui_kit::test]
    fn copy_text_copies_the_markdown(cx: &mut TestAppContext) {
        let (view, cx) = general_view(cx);
        let body = cx.update(|_, cx| {
            let this = view.read(cx);
            let posts = &this.model.as_ref().unwrap().posts;
            posts
                .iter()
                .find(|post| post.id == "p8")
                .unwrap()
                .body
                .to_string()
        });
        assert!(body.contains("```rust"));
        let copied = |cx: &mut VisualTestContext| {
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .unwrap_or_default()
        };
        select_post(&view, "p8", cx);
        cx.simulate_keystrokes("c");
        assert_eq!(copied(cx), body);
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(String::new()));
        press("More actions", (0., 0.), MouseButton::Left, cx);
        press("Copy text", (0., 0.), MouseButton::Left, cx);
        assert_eq!(copied(cx), body);
        assert!(!plain_text(&body).contains('`'));
    }

    fn place(id: &str, cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
        let id = ElementId::Name(id.to_owned().into());
        let seen = cx.update(|window, _| window.elements());
        let found = seen
            .iter()
            .find(|element| element.path().last() == Some(&id));
        found.map(|element| element.bounds())
    }

    /// The middle of the element named `label`, as drawn now.
    fn label_center(label: &str, cx: &mut VisualTestContext) -> Point<Pixels> {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.update(|window, _| window.find_by_label(label).bounds().center())
    }

    /// Presses and releases `button` at `at`.
    fn press_at(at: Point<Pixels>, button: MouseButton, cx: &mut VisualTestContext) {
        cx.simulate_mouse_move(at, None, Modifiers::none());
        cx.simulate_mouse_down(at, button, Modifiers::none());
        cx.simulate_mouse_up(at, button, Modifiers::none());
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    /// Presses and lets go of `button` at `offset` from the middle of the
    /// button labelled `label`.
    fn press(label: &str, offset: (f32, f32), button: MouseButton, cx: &mut VisualTestContext) {
        let at = label_center(label, cx) + point(px(offset.0), px(offset.1));
        press_at(at, button, cx);
    }

    /// A click on any file waiting in the tray shows it in the lightbox
    /// among the tray's other files, a card with its icon standing in for
    /// one Matty cannot draw. Rename is in the lightbox's bar and on a
    /// right-click.
    #[gpui_kit::test]
    fn a_tray_file_opens_in_the_lightbox(cx: &mut TestAppContext) {
        use crate::attachments::PickedFile;
        let (view, cx) = general_view(cx);
        let mockup = include_bytes!("../assets/preview/mockup.png").to_vec();
        let file = |name: &'static str, bytes: &[u8]| {
            UploadSource::Picked(Arc::new(PickedFile::new(name, bytes.to_vec())))
        };
        let files = vec![
            file("one.png", &mockup),
            file("demo.mp4", b"movie"),
            file("broken.png", b"not a picture"),
            file("two.png", &mockup),
        ];
        // The middle of a thumbnail, and of a card, from its Remove button.
        let (thumbnail, card) = ((-16., 16.), (-90., 0.));
        view.update(cx, |this, cx| {
            for upload in this.tray.add(files) {
                this.tray.set_status(&upload.id, AttachmentStatus::Ready);
            }
            cx.notify();
        });
        // The lightbox's picture, and the file being renamed.
        let shown = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                let this = view.read(cx);
                let current = this.lightbox.read(cx).current().cloned();
                (
                    current
                        .filter(|_| this.lightbox_handle.is_open())
                        .map(|image| image.name.to_string()),
                    this.file_rename.read(cx).handle.is_open(),
                )
            })
        };
        let size = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| view.read(cx).lightbox.read(cx).current().unwrap().size)
        };
        let mockup_size = image::load_from_memory(&mockup).unwrap();
        let mockup_size = gpui_kit::size(
            px(mockup_size.width() as f32),
            px(mockup_size.height() as f32),
        );
        let card_size = gpui_kit::size(px(480.), px(320.));

        press("Remove two.png", thumbnail, MouseButton::Left, cx);
        assert_eq!(shown(cx), (Some("two.png".into()), false));
        assert_eq!(size(cx), Some(mockup_size), "its own size");
        assert_eq!(
            cx.update(|_, cx| view.read(cx).lightbox.read(cx).images()[0].size),
            None,
            "the other picture has not been probed yet"
        );
        // Every file, round the end and back.
        cx.simulate_keystrokes("right");
        assert_eq!(shown(cx), (Some("one.png".into()), false));
        assert_eq!(size(cx), Some(mockup_size), "measured on first visit");
        cx.simulate_keystrokes("right");
        assert_eq!(shown(cx), (Some("demo.mp4".into()), false));
        assert_eq!(size(cx), Some(card_size));
        cx.simulate_keystrokes("right");
        assert_eq!(shown(cx), (Some("broken.png".into()), false));
        assert_eq!(size(cx), Some(card_size), "no blank for a broken one");
        cx.simulate_keystrokes("escape");
        assert_eq!(shown(cx), (None, false));

        press("Remove two.png", thumbnail, MouseButton::Left, cx);
        press("Rename file", (0., 0.), MouseButton::Left, cx);
        assert_eq!(shown(cx), (None, true));
        cx.simulate_keystrokes("escape");
        assert_eq!(shown(cx), (None, false));

        press("Remove two.png", thumbnail, MouseButton::Right, cx);
        assert_eq!(shown(cx), (None, true));
        cx.simulate_keystrokes("escape");
        press("Remove demo.mp4", card, MouseButton::Left, cx);
        assert_eq!(shown(cx), (Some("demo.mp4".into()), false));
        cx.simulate_keystrokes("escape");
        press("Remove demo.mp4", card, MouseButton::Right, cx);
        assert_eq!(shown(cx), (None, true));
    }

    /// #152: an image the message links to opens in the lightbox, with
    /// Copy link and Open in browser in place of Download, and closing it
    /// returns focus to where it was.
    #[gpui_kit::test]
    fn a_linked_image_opens_in_the_lightbox(cx: &mut TestAppContext) {
        let (view, cx) = general_view(cx);
        let url = SharedString::from("https://matty.example.com/shots/sidebar-unread.png");
        select_post(&view, "p4b", cx);
        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                let post = this.shown_post("p4b").unwrap().clone();
                this.open_linked_post_image(&post, url.clone(), window, cx)
            });
            window.draw(cx).clear(cx);
        });
        let (open, items, name) = cx.update(|_, cx| {
            let this = view.read(cx);
            (
                this.lightbox_handle.is_open(),
                this.lightbox_items.clone(),
                this.lightbox
                    .read(cx)
                    .current()
                    .map(|image| image.name.clone()),
            )
        });
        assert!(open);
        assert_eq!(items, [LightboxItem::Link(url.clone())]);
        assert_eq!(name.as_deref(), Some("sidebar-unread.png"));
        assert!(cx.debug_bounds("lightbox-browser").is_some());
        assert!(cx.debug_bounds("lightbox-download").is_none());
        let copy = cx.debug_bounds("lightbox-copy-link").unwrap();
        cx.simulate_click(copy.center(), Default::default());
        assert_eq!(
            cx.read_from_clipboard().and_then(|item| item.text()),
            Some(url.to_string())
        );

        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let (open, focused) = cx.update(|window, cx| {
            let this = view.read(cx);
            (
                this.lightbox_handle.is_open(),
                this.list_focus.is_focused(window),
            )
        });
        assert!(!open);
        assert!(focused, "focus is back in the transcript");
    }

    #[test]
    fn search_day_is_the_post_day_in_the_zone_given() {
        let zone = |name| jiff::tz::TimeZone::get(name).expect("zone");
        // 2026-03-04 23:30 UTC.
        let ms = 1_772_667_000_000;
        assert_eq!(
            local_day_in(ms, &zone("UTC")).as_deref(),
            Some("2026-03-04")
        );
        assert_eq!(
            local_day_in(ms, &zone("Asia/Kolkata")).as_deref(),
            Some("2026-03-05")
        );
        assert_eq!(local_day_in(0, &zone("UTC")), None);
    }

    #[test]
    fn a_selection_becomes_one_search() {
        assert_eq!(selection_search("  \n "), None);
        assert_eq!(
            selection_search("deploy"),
            Some(("deploy".to_owned(), "deploy".to_owned()))
        );
        assert_eq!(
            selection_search("staging\nserver  \"down\""),
            Some((
                "\"staging server down\"".to_owned(),
                "staging server down".to_owned()
            ))
        );
        assert_eq!(
            selection_search("from:ada").map(|(query, _)| query),
            Some("\"from:ada\"".to_owned())
        );
        let long = "a".repeat(40);
        let (query, shown) = selection_search(&long).unwrap();
        assert_eq!(query, long);
        assert_eq!(shown.chars().count(), 30);
        assert!(shown.ends_with('…'));
    }

    #[test]
    fn the_floating_day_names_the_day_above_and_never_covers_its_divider() {
        let rows = [
            Row::History,
            Row::Day("Monday".into()),
            Row::Post(0),
            Row::Post(1),
            Row::Day("Yesterday".into()),
            Row::Post(2),
        ];
        assert_eq!(day_above(&rows, 0, true), None);
        // The divider itself at the top: shown as it is, unless scrolled into.
        assert_eq!(day_above(&rows, 1, false), None);
        assert_eq!(day_above(&rows, 1, true).as_deref(), Some("Monday"));
        assert_eq!(day_above(&rows, 3, false).as_deref(), Some("Monday"));
        assert_eq!(day_above(&rows, 5, false).as_deref(), Some("Yesterday"));
        assert_eq!(day_above(&rows, 99, false).as_deref(), Some("Yesterday"));
    }

    #[test]
    fn people_mentioned_lately_come_first_among_equal_matches() {
        let (ada, alan, al) = (person("ada"), person("alan"), person("al"));
        let clock = SuggestClock {
            now: "2026-12-09T18:10:00[UTC]".parse().unwrap(),
            format: ClockFormat::TwentyFourHour,
            mentioned: vec!["alan".into(), "al".into()],
        };
        let order = |query: &str| {
            people_suggestions([&ada, &alan, &al].into_iter(), query, 8, Some(&clock))
                .into_iter()
                .map(|found| found.value.to_string())
                .collect::<Vec<_>>()
        };
        // Alan was mentioned last, so leads; ada was never mentioned.
        assert_eq!(order("a"), ["@alan", "@al", "@ada"]);
        // An exact username still comes first.
        assert_eq!(order("al"), ["@al", "@alan"]);
        // As it does before anyone was mentioned.
        let nobody = SuggestClock {
            mentioned: Vec::new(),
            ..clock
        };
        let found = people_suggestions([&alan, &al].into_iter(), "al", 8, Some(&nobody));
        assert_eq!(found[0].value.as_ref(), "@al");
    }

    /// A post that ends with a fenced block keeps the next row's hover bar
    /// off its edge (#2148).
    #[test]
    fn a_closing_fence_ends_a_post_with_code() {
        assert!(ends_with_code_block("Look:\n```rust\nlet a = 1;\n```"));
        assert!(ends_with_code_block("~~~\nplain\n~~~\n\n"));
        assert!(!ends_with_code_block("Use `code` inline"));
        assert!(!ends_with_code_block("```\ncode\n```\nThen words."));
        assert!(!ends_with_code_block(""));
    }
}
