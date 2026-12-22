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
    CheckTexts, check_dialog, mentions_attachment, mentions_secret, repeats_recent, substituted,
    substitution,
};
mod slash;

use gpui_icons::{LucideIcon, lucide};
use gpui_kit::base::TestSupportExt as _;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::ElementExt as _;
use gpui_kit::{
    App, AppContext as _, ClipboardEntry, Context, Entity, EventEmitter, ExternalPaths,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _, px,
};

use crate::actions::{
    self, EditLastMessage, FocusComposer, MarkChannelRead, ReplyToLastMessage, UploadFiles,
};
use crate::attachments::{AttachmentStatus, PostFile, SendGate, Upload, UploadSource, UploadTray};
use crate::channel_settings::{
    ChannelEditEvent, ChannelEditView, ChannelField, NotificationsEvent, NotificationsView,
};
use crate::directory::{AddMembersEvent, AddMembersView};
use crate::menu_commands;
use crate::post_menu::{self, Act, MenuHost, Place};
use crate::post_row::{self, PostHost, RowParts, extra_action, post_message};
use crate::profile::{ProfileActions, UserProfile, profile_card};
use crate::settings::{ClockFormat, MessageDisplay, SendKey, SettingsChanged, SettingsStore};
use crate::sidebar::{ChannelKind, ChannelRow};
use crate::style::{self, Palette, TypeStyleExt as _, metrics, scaled};
use crate::t;
use crate::ui::{
    alert_dialog::{alert_dialog, alert_dialog_action, alert_dialog_cancel, alert_dialog_with},
    attachment::Attachment,
    avatar::{Avatar, AvatarSize},
    badge::Badge,
    button::{Button, ButtonSize, ButtonVariant, style_button},
    composer::{ComposerEvent, ComposerState, ComposerSuggestion},
    dialog::{DialogHandle, dialog, dialog_description, dialog_popup, dialog_title},
    emoji_picker::{EmojiPicker, EmojiPickerEvent, EmojiPickerState},
    empty::EmptyContent,
    lightbox::{LightboxImage, LightboxState, lightbox},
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
            0 => t!("chan-reaction-nobody").to_string(),
            1 => parts.remove(0),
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

/// The header markers after a post's time: "Pinned" and "Saved", in that
/// order, as Mattermost shows them. "Edited" follows a post's words
/// (`links::EditedMark`), or these markers when it has none. Pinned and Saved carry their
/// icon so they read at a glance without competing with the author. Each
/// is its own header child, which centres it on the name and time.
/// A channel banner's background from its CSS `color`, with black or
/// white text, whichever reads on it, as the official client picks.
pub(crate) fn banner_colors(color: &str) -> Option<(gpui_kit::Rgba, gpui_kit::Hsla)> {
    let background = crate::mattermost_theme::parse_color(color)?;
    let luminance = 0.299 * background.r + 0.587 * background.g + 0.114 * background.b;
    let foreground = if luminance > 0.5 {
        gpui_kit::black()
    } else {
        gpui_kit::white()
    };
    Some((background, foreground))
}

pub fn post_markers(post: &Post, theme: &UiTheme) -> Vec<gpui_kit::AnyElement> {
    let muted = theme.colors.muted_foreground;
    let label = |text: SharedString| {
        div()
            .type_style(style::META, theme)
            .text_color(muted)
            .child(text)
            .into_any_element()
    };
    let icon = |icon: LucideIcon| {
        lucide(icon)
            .size(scaled(theme, metrics::ICON_TINY))
            .text_color(muted)
            .into_any_element()
    };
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
    div()
        .flex()
        .items_center()
        .gap(theme.space(1.))
        .type_style(style::META, theme)
        .text_color(color)
        .child(
            lucide(LucideIcon::ListChecks)
                .size(scaled(theme, metrics::ICON_TINY))
                .text_color(color),
        )
        .child(t!(
            "chan-tasks-done",
            done = done.to_string(),
            total = total.to_string()
        ))
        .into_any_element()
}

/// Opens a post's edit history from its Edited hint.
pub type OpenEditHistory = Rc<dyn Fn(&mut Window, &mut App)>;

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
    let marker = div()
        .flex()
        .items_center()
        .gap(theme.space(1.))
        .h(line)
        .type_style(style::META, theme)
        .text_color(quiet)
        .child(
            lucide(LucideIcon::Pencil)
                .size(scaled(theme, metrics::ICON_TINY))
                .text_color(quiet),
        )
        .child(if since_read {
            t!("chan-edited-since-read")
        } else {
            t!("chan-edited")
        });
    let marker = match open_history {
        None => marker.into_any_element(),
        Some(open_history) => {
            let hover = theme.colors.foreground;
            style::tipped(id.clone(), t!("chan-edit-history"), marker)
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
    div()
        .flex()
        .items_center()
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
        gpui_kit::ElementId::from((id.clone(), "tip")),
        tip,
        div()
            .ml(theme.space(1.5))
            // A press here starts no text selection in the message.
            .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| {
                cx.stop_propagation()
            })
            .child(
                Button::new(id)
                    .variant(ButtonVariant::Link)
                    .size(ButtonSize::Sm)
                    // The hint's line, so Undo coming moves nothing.
                    .h(theme.text(style::META.line))
                    .text_size(theme.text(style::META.size))
                    .label(t!("chan-edit-undo"))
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

/// Whether the user may delete the post: their own, sent or waiting to
/// send, or anyone's sent post when `delete_others` (#106).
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
fn unread_mentions(model: Option<&ChannelModel>, rows: &[Row]) -> Vec<SharedString> {
    let Some(model) = model else {
        return Vec::new();
    };
    rows.iter()
        .skip_while(|row| **row != Row::NewMessages)
        .filter_map(|row| match row {
            Row::Post(index) => model.posts.get(*index),
            _ => None,
        })
        .filter(|post| post.mentions_me && !post.mine)
        .map(|post| post.id.clone())
        .collect()
}

/// Post `from` and every loaded message drawn below it, oldest first,
/// leaving out system messages (#2026).
fn posts_from(model: Option<&ChannelModel>, rows: &[Row], from: &str) -> Vec<SharedString> {
    let Some(model) = model else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| match row {
            Row::Post(index) => model.posts.get(*index),
            _ => None,
        })
        .skip_while(|post| post.id.as_ref() != from)
        .filter(|post| !matches!(post.kind, PostKind::System { .. }))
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
        .filter(|post| !post.mine && !matches!(post.kind, PostKind::System { .. }))
        .count()
}

/// The "New messages" line's words: how many, and since when, as
/// "New messages · 12 since 09:05" (#1843). With newer pages not loaded
/// yet, the count says "12+".
fn new_messages_label(channel: &ChannelModel, at_end: bool, names: bool, cx: &App) -> SharedString {
    let Some(first) = channel.first_unread else {
        return t!("chan-new-messages");
    };
    let Some(post) = channel.posts.get(first) else {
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

/// The row that shows `post` in `rows`.
fn post_row(model: &ChannelModel, rows: &[Row], post: &str) -> Option<usize> {
    rows.iter().position(|row| {
        matches!(row, Row::Post(index) if model.posts.get(*index).is_some_and(|p| p.id == post))
    })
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

    fn menu_id(self) -> &'static str {
        match self {
            Self::Banner => "channel.menu.banner",
            Self::CreateLike => "channel.menu.create-like",
            Self::Convert => "channel.menu.convert",
            Self::ConvertGroup => "channel.menu.convert-group",
            Self::Archive => "channel.menu.archive",
        }
    }

    pub(crate) fn icon(self) -> Option<LucideIcon> {
        header_menu_icon(self.menu_id())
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

/// The first web address `post` links to, for O on a selected message;
/// none while its text is not on screen (folded, or burn-on-read not yet
/// revealed).
pub(crate) fn first_web_link(post: &Post, cx: &App) -> Option<SharedString> {
    if post.burn == Some(Burn::Concealed)
        || crate::hidden_users::folds(&post.author_id, &post.id, &post.body, cx).is_some()
    {
        return None;
    }
    matty_markdown::web_links(&matty_markdown::parse(&post.body))
        .into_iter()
        .next()
        .map(SharedString::from)
}

/// The distinct web addresses `post` links to, in order and at most
/// [`OPEN_ALL_LINKS`], for "Open all links" (#1901); none while its text
/// is not on screen.
pub(crate) fn web_links(post: &Post, cx: &App) -> Vec<SharedString> {
    if post.burn == Some(Burn::Concealed)
        || crate::hidden_users::folds(&post.author_id, &post.id, &post.body, cx).is_some()
    {
        return Vec::new();
    }
    let mut links: Vec<SharedString> = Vec::new();
    for link in matty_markdown::web_links(&matty_markdown::parse(&post.body)) {
        if links.len() == OPEN_ALL_LINKS {
            break;
        }
        if link.starts_with("http") && !links.iter().any(|seen| seen.as_ref() == link.as_str()) {
            links.push(link.into());
        }
    }
    links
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
    let lead = if existing.trim().is_empty() || existing.ends_with("\n\n") {
        ""
    } else if existing.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    format!("{lead}{quote}\n\n")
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

pub(crate) fn deletable(post: &Post, away: bool, delete_others: bool) -> bool {
    if post.mine {
        return post.status == PostStatus::Sent || waiting_to_send(post, away);
    }
    delete_others && post.status == PostStatus::Sent && post.kind == PostKind::Regular
}

/// The clock in a queued post's header (#195).
pub(crate) fn queued_marker(theme: &UiTheme) -> impl IntoElement + use<> {
    lucide(LucideIcon::Clock)
        .size(scaled(theme, metrics::ICON_TINY))
        .text_color(theme.colors.muted_foreground)
}

/// What a message copies before its text when a selection spans several
/// messages (#108): "Ada [12:24]: ", so each message reads as one line.
/// The clock time, even while the post is still sending.
pub(crate) fn copy_prefix(post: &Post, cx: &App) -> String {
    copy_line(&post.author, &ClockFormat::current(cx).format(post.time))
}

/// Picked posts as one text, in channel order (#1499).
pub(crate) fn picked_text(
    posts: &[Post],
    picked: &[SharedString],
    markdown: bool,
    cx: &App,
) -> String {
    posts
        .iter()
        .filter(|post| picked.contains(&post.id))
        .map(|post| {
            let body = if markdown {
                post.body.to_string()
            } else {
                plain_text(&post.body)
            };
            crate::ui::message::join_copy_prefix(&copy_prefix(post, cx), &body)
        })
        .collect::<Vec<_>>()
        .join("\n")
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
    let kept = |post: &&Post| {
        post.status == PostStatus::Sent
            && !matches!(post.kind, PostKind::System { .. })
            && post.burn != Some(Burn::Concealed)
    };
    let root = std::iter::once(root).filter(kept);
    let replies: Vec<&Post> = replies.iter().filter(kept).collect();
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
        let body = if markdown {
            post.body.to_string()
        } else {
            plain_text(&post.body)
        };
        lines.push(crate::ui::message::join_copy_prefix(
            &copy_prefix(post, cx),
            &body,
        ));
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

fn copy_line(author: &str, time: &str) -> String {
    format!("{author} [{time}]: ")
}

/// A post's header time, or where it is on its way to the server.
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
    let relative = status == PostStatus::Sent
        && SettingsStore::try_global(cx).is_some_and(|store| store.read(cx).get().relative_times);
    match relative
        .then(|| {
            minutes_ago(
                post.created_ms,
                crate::clock::now().timestamp().as_millisecond(),
            )
        })
        .flatten()
    {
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
        // Groups and @here, @channel and @all show their icon.
        if suggestion.icon.is_some() {
            None
        } else if let Some(username) = suggestion.value.strip_prefix('@') {
            let initial = suggestion.label.to_string();
            let user_id = user_id(username, cx).unwrap_or_default();
            Some(
                crate::avatars::with_picture(
                    Avatar::new(gpui_kit::ElementId::Name(
                        format!("suggest.{username}").into(),
                    ))
                    .size(AvatarSize::Sm)
                    .initials(initial),
                    &user_id,
                    cx,
                )
                .into_any_element(),
            )
        } else if suggestion.value.starts_with(['~', '/']) {
            None
        } else if let Some(name) = suggestion
            .value
            .strip_prefix(':')
            .and_then(|value| value.strip_suffix(':'))
        {
            // A custom emoji, once its image has landed.
            crate::emoji::custom_source(name, cx).map(|source| {
                crate::ui::theme::primitives::image(source)
                    .size(UiTheme::read(cx).text(18.))
                    .into_any_element()
            })
        } else {
            Some(div().child(suggestion.value.clone()).into_any_element())
        }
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
    let cancel = Button::new(gpui_kit::ElementId::Name(format!("{prefix}.cancel").into()))
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Sm)
        .label(t!("chan-cancel"))
        .on_click(move |_, window, cx| cancel(window, cx));
    let save = Button::new(gpui_kit::ElementId::Name(format!("{prefix}.save").into()))
        .variant(ButtonVariant::Default)
        .size(ButtonSize::Sm)
        .label(t!("chan-save-edit"))
        .on_click(move |_, window, cx| {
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
    div()
        .key_context(actions::EDIT_BOX)
        // Aa's key works here as in the composer.
        .on_action(|_: &actions::ToggleFormatting, _, cx| composer_box::toggle_format_bar(cx))
        .flex()
        .flex_col()
        .gap(theme.space(2.))
        .pt(theme.space(1.))
        .child(box_)
        // The post's files, each removable, under the text as in
        // Mattermost's edit box.
        .children((!files.is_empty()).then(|| {
            crate::ui::attachment::attachment_group(
                gpui_kit::ElementId::Name(format!("{prefix}.files").into()),
                files,
                cx,
            )
        }))
        // An edit notifies nobody, so a mention in it says so, as
        // Mattermost's edit box does.
        .children(has_mention(&composer.read(cx).value(cx)).then(|| {
            div()
                .flex()
                .items_center()
                .gap(theme.space(1.5))
                .type_style(style::META, &theme)
                .text_color(theme.colors.muted_foreground)
                .child(
                    lucide(LucideIcon::Info)
                        .size(theme.text(14.))
                        .text_color(theme.colors.muted_foreground),
                )
                .child(t!("chan-edit-mention-note"))
        }))
        // The keys, under the box as Mattermost's "ENTER to Save, ESC to
        // Cancel".
        .child(
            div()
                .type_style(style::META, &theme)
                .text_color(theme.colors.muted_foreground)
                .child(t!("chan-edit-hint")),
        )
}

/// Whether `text` @mentions someone: an `@` at a word's start, followed by
/// a name.
fn has_mention(text: &str) -> bool {
    let mut previous = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '@'
            && previous.is_none_or(|p: char| !p.is_alphanumeric() && p != '@')
            && chars.peek().is_some_and(|next| next.is_alphanumeric())
        {
            return true;
        }
        previous = Some(c);
    }
    false
}

/// "Delete this message?", or "Discard this message?" for one the server
/// never got (#195), naming `place` it is removed from. `prefix` scopes
/// the ids.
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

/// A post that came from another workspace through a shared channel, which
/// deleting here leaves in place there.
#[derive(Clone, Copy)]
pub(crate) enum Remote {
    Message,
    Reply,
}

impl Remote {
    pub(crate) fn of(post: &Post) -> Option<Self> {
        post.remote.then_some(if post.root_id.is_empty() {
            Self::Message
        } else {
            Self::Reply
        })
    }
}

pub(crate) fn delete_popup(
    prefix: &str,
    unsent: bool,
    place: &str,
    replies: usize,
    remote: Option<Remote>,
    mine: bool,
    cx: &App,
) -> impl IntoElement + use<> {
    let theme = UiTheme::read(cx).clone();
    let id = |part: &str| gpui_kit::ElementId::Name(format!("{prefix}.{part}").into());
    let (label, title, description, action): (_, _, SharedString, _) = if unsent {
        (
            t!("chan-discard-label"),
            t!("chan-discard-title"),
            t!("chan-discard-description"),
            t!("chan-discard"),
        )
    } else {
        (
            t!("chan-delete-label"),
            t!("chan-delete-title"),
            delete_description(
                place,
                replies,
                if crate::held_deletes::waits(mine, cx) {
                    SettingsStore::global(cx).read(cx).get().undo_delete
                } else {
                    0
                },
            ),
            t!("chan-delete"),
        )
    };
    dialog_popup(id("popup"), label, cx)
        .child(dialog_title(id("title"), cx).child(title))
        .child(dialog_description(id("description"), cx).child(description))
        .when_some(remote.filter(|_| !unsent), |this, remote| {
            this.child(
                crate::ui::alert::Alert::new(id("shared"))
                    .variant(crate::ui::alert::AlertVariant::Warning)
                    .icon(gpui_icons::LucideIcon::TriangleExclamationPoint)
                    .title(t!("chan-delete-shared-title"))
                    .description(match remote {
                        Remote::Message => t!("chan-delete-shared-message"),
                        Remote::Reply => t!("chan-delete-shared-reply"),
                    }),
            )
        })
        .child(
            div()
                .flex()
                .justify_end()
                .gap(theme.space(2.))
                .pt(theme.space(2.))
                .child(
                    alert_dialog_cancel(id("cancel"))
                        .variant(ButtonVariant::Outline)
                        .label(t!("chan-cancel")),
                )
                .child(
                    alert_dialog_action(id("confirm"))
                        .variant(ButtonVariant::Destructive)
                        .label(action),
                ),
        )
}

/// "Delete 3 messages?" for messages picked together (#1889).
fn delete_many_popup(count: usize, place: &str, cx: &App) -> impl IntoElement + use<> {
    let theme = UiTheme::read(cx).clone();
    let id = |part: &str| gpui_kit::ElementId::Name(format!("post.delete-many.{part}").into());
    let undo = if crate::held_deletes::waits(true, cx) {
        SettingsStore::global(cx).read(cx).get().undo_delete
    } else {
        0
    };
    let description = if undo > 0 {
        t!(
            "chan-delete-many-description-undo",
            place = place.to_string(),
            seconds = undo
        )
    } else {
        t!("chan-delete-many-description", place = place.to_string())
    };
    dialog_popup(id("popup"), t!("chan-delete-many-label"), cx)
        .child(dialog_title(id("title"), cx).child(t!("chan-delete-many-title", count = count)))
        .child(dialog_description(id("description"), cx).child(description))
        .child(
            div()
                .flex()
                .justify_end()
                .gap(theme.space(2.))
                .pt(theme.space(2.))
                .child(
                    alert_dialog_cancel(id("cancel"))
                        .variant(ButtonVariant::Outline)
                        .label(t!("chan-cancel")),
                )
                .child(
                    alert_dialog_action(id("confirm"))
                        .variant(ButtonVariant::Destructive)
                        .label(t!("chan-delete-many", count = count)),
                ),
        )
}

/// The tooltip builder for a message's reaction chips, looking each chip
/// up in `reactions` by emoji: the emoji large, who reacted with its
/// shortcode, and what a click does, as Mattermost's (#679).
pub fn reaction_tooltip(
    reactions: Vec<PostReaction>,
) -> impl Fn(&Reaction, &mut Window, &mut App) -> gpui_kit::AnyView + 'static {
    move |reaction, _, cx| {
        let found = reactions.iter().find(|r| r.emoji == reaction.emoji);
        let text = match found {
            Some(found) => found.summary(),
            None => t!(
                "chan-reacted-with",
                who = reaction.count.to_string(),
                emoji = crate::emoji::shortcode(&reaction.emoji)
            )
            .to_string(),
        };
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

/// Mattermost's default `MaxPostSize`, until the server's config arrives.
/// Where the edit box's added files' upload ids start.
const EDIT_UPLOAD_PREFIX: &str = "edit-upload";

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
    posts.rev().find(|post| {
        post.status == PostStatus::Sent && !matches!(post.kind, PostKind::System { .. })
    })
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

/// One post, already formatted for display: sync does the time zone and
/// Markdown rewriting, the view only draws.
#[derive(Clone, Debug, PartialEq, Eq)]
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
}

/// Where a burn-on-read message stands for the viewer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Burn {
    /// Not revealed yet: its words stay hidden.
    Concealed,
    /// Revealed: it burns for the viewer at this time, in milliseconds.
    Revealed { expire_at: i64 },
    /// The viewer sent it.
    Mine,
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
                let tomorrow = now
                    .to_zoned(zone.clone())
                    .date()
                    .tomorrow()
                    .ok()
                    .and_then(|day| day.at(9, 0, 0, 0).to_zoned(zone.clone()).ok());
                return tomorrow
                    .map_or(now.as_second() + 24 * 3600, |at| at.timestamp().as_second());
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

impl Post {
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
    /// None of them, as for a conversation with people.
    pub const NONE: Self = Self {
        roles: false,
        members: false,
        edit: false,
        archive: false,
        banner: false,
        convert: false,
        unarchive: false,
        leave: false,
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
}

impl Default for ChannelRights {
    fn default() -> Self {
        Self {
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
        }
    }
}

/// A channel with the posts loaded for it.
#[derive(Clone, Debug, PartialEq, Eq)]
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
    /// The user may delete other people's posts: a system admin, as
    /// Mattermost's default `delete_others_posts` allows (#106). Team
    /// admins may too, but their role is not kept. The server has the
    /// last word.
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

/// When a channel notifies, per surface; `Default` follows the account
/// setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NotifyLevel {
    #[default]
    Default,
    All,
    Mentions,
    None,
}

impl NotifyLevel {
    pub const ALL: [NotifyLevel; 4] = [Self::Default, Self::All, Self::Mentions, Self::None];

    pub fn id(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::All => "all",
            Self::Mentions => "mentions",
            Self::None => "none",
        }
    }

    pub fn from_id(id: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|level| level.id() == id)
            .unwrap_or_default()
    }

    pub fn label(self) -> SharedString {
        match self {
            Self::Default => crate::t!("notify-level-default"),
            Self::All => crate::t!("notify-level-all"),
            Self::Mentions => crate::t!("notify-level-mentions"),
            Self::None => crate::t!("notify-level-none"),
        }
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

/// When `selection` in `value` is already wrapped in `before` and `after`,
/// either just outside it or as its own ends: the wrapped range to replace
/// with its inside, and the selection after, so the shortcut toggles the
/// format off (#115). A one-character marker next to another of its kind
/// is part of a longer one, such as `` ` `` in a code fence, and stays.
fn unwrap_selection(
    value: &str,
    selection: std::ops::Range<usize>,
    before: &str,
    after: &str,
) -> Option<(std::ops::Range<usize>, std::ops::Range<usize>)> {
    let lone = |at: usize, marker: &str| {
        marker.chars().count() > 1
            || (!value[..at].ends_with(marker) && !value[at + marker.len()..].starts_with(marker))
    };
    // Markers just outside the selection: **|bold|**
    if let (Some(start), Some(end)) = (
        selection.start.checked_sub(before.len()),
        selection.end.checked_add(after.len()),
    ) && value.get(start..selection.start) == Some(before)
        && value.get(selection.end..end) == Some(after)
        && lone(start, before)
        && lone(selection.end, after)
    {
        return Some((start..end, start..selection.end - before.len()));
    }
    // The selection takes the markers in: |**bold**|
    let selected = value.get(selection.clone())?;
    if selected.len() >= before.len() + after.len()
        && selected.starts_with(before)
        && selected.ends_with(after)
    {
        let inner = selected.len() - before.len() - after.len();
        return Some((selection.clone(), selection.start..selection.start + inner));
    }
    None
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
    let newline = mods.shift
        || !SettingsStore::global(cx)
            .read(cx)
            .get()
            .send_on
            .submits_on_enter("");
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
    let titled = post.embeds.iter().find_map(|embed| match embed {
        crate::embeds::Embed::Link(card) if card.url.as_ref() == url && !card.title.is_empty() => {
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
    titled.or_else(labelled).unwrap_or_else(|| {
        url.trim_start_matches("https://")
            .trim_start_matches("http://")
            .trim_end_matches('/')
            .to_string()
    })
}

/// The host of `url`, under its name in the menu.
fn link_host(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_string))
        .unwrap_or_default()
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
fn private_link_elsewhere(
    text: &str,
    here: &str,
    links: &HashMap<String, (String, String)>,
) -> Option<String> {
    linked_posts(text)
        .filter_map(|post| links.get(post))
        .find(|(channel, _)| channel != here)
        .map(|(_, name)| name.clone())
}

/// Whether the next message in `channel` will notify (#1768).
/// Whether `channel` alone notifies right now (#1898).
pub(crate) fn notifies_alone(channel: &str, cx: &App) -> bool {
    SettingsStore::try_global(cx)
        .is_some_and(|store| store.read(cx).get().notify_only_from(now_ms()) == Some(channel))
}

/// Whether someone joining `channel` notifies (#2036).
pub(crate) fn watches_joins(channel: &str, cx: &App) -> bool {
    SettingsStore::try_global(cx).is_some_and(|store| store.read(cx).get().watches_joins(channel))
}

/// Whether a header change in `channel` notifies (#2032).
pub(crate) fn watches_header(channel: &str, cx: &App) -> bool {
    SettingsStore::try_global(cx).is_some_and(|store| store.read(cx).get().watches_header(channel))
}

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

/// Takes what `hidden` names out of `rows`, then folds runs of bot and
/// integration posts unless those are hidden altogether.
fn shape(rows: &mut Vec<Row>, posts: &[Post], hidden: Hidden, unfolded: &HashSet<SharedString>) {
    if hidden.any() {
        drop_hidden_rows(rows, posts, hidden);
    }
    if !hidden.integrations {
        fold_rows(rows, posts, unfolded);
    }
}

/// Folds each run of at least [`FOLD_RUN`] bot and integration posts in
/// `rows` into a [`Row::Fold`], leaving the run's newest post out of it,
/// unless the run's first post is in `unfolded` (#1724).
fn fold_rows(rows: &mut Vec<Row>, posts: &[Post], unfolded: &HashSet<SharedString>) {
    let folds = |index: usize| posts.get(index).is_some_and(hides_as_integration);
    let mut shaped = Vec::with_capacity(rows.len());
    let mut at = 0;
    while at < rows.len() {
        let mut end = at;
        while matches!(rows.get(end), Some(Row::Post(index)) if folds(*index)) {
            end += 1;
        }
        let run = end - at;
        let first = match rows.get(at) {
            Some(Row::Post(index)) => *index,
            _ => 0,
        };
        let open = posts
            .get(first)
            .is_some_and(|post| unfolded.contains(&post.id));
        if run >= FOLD_RUN && !open {
            if let Some(Row::Post(last)) = rows.get(end - 2) {
                shaped.push(Row::Fold { first, last: *last });
            }
            shaped.push(rows[end - 1].clone());
            at = end;
        } else if run > 0 {
            shaped.extend_from_slice(&rows[at..end]);
            at = end;
        } else {
            shaped.push(rows[at].clone());
            at += 1;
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
    // the next day goes too (#1758).
    let mut kept = Vec::with_capacity(rows.len());
    for (at, row) in rows.iter().enumerate() {
        let marker = matches!(row, Row::Day(_) | Row::NewMessages);
        let empty = marker
            && !rows[at + 1..]
                .iter()
                .take_while(|next| !matches!(next, Row::Day(_)))
                .any(|next| matches!(next, Row::Post(_) | Row::System(_) | Row::Fold { .. }));
        if !empty {
            kept.push(row.clone());
        }
    }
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

    /// The newest post someone wrote, for Shift+Up's reply: system rows
    /// have no thread.
    fn last_message(&self) -> Option<&Post> {
        self.posts
            .iter()
            .rev()
            .find(|post| !matches!(post.kind, PostKind::System { .. }))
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

/// The first line of a channel header with words in it, without the
/// Markdown: what the channel bar shows of it, as Mattermost does.
pub fn header_summary(header: &str) -> SharedString {
    let plain = plain_text(header);
    plain
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .to_owned()
        .into()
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

/// The window's selected text as a copy writes it: a message's name and
/// time as its "Ada [12:24]: " prefix, never as the markers that carry them,
/// and a message taken in whole as its Markdown ([`copy_source`]).
pub(crate) fn selected_text(window: &mut Window, cx: &mut App) -> String {
    crate::ui::message::selection_copy_text(window, cx)
}

/// A view whose rows a copy can take whole: it finds a post it shows by id.
pub(crate) trait CopyHost: 'static {
    fn copy_post(&self, id: &str) -> Option<&Post>;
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
pub(crate) fn register_copy_host<H: CopyHost>(cx: &mut Context<H>) {
    let host = cx.entity_id().as_u64();
    let view = cx.weak_entity();
    COPY_HOSTS.with_borrow_mut(|hosts| {
        hosts.insert(
            host,
            Rc::new(move |id: &str, cx: &App| {
                let view = view.upgrade()?;
                Some(view.read(cx).copy_post(id).map(|post| {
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
pub(crate) fn copy_source_key<H: CopyHost>(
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
pub(crate) fn install_copy_sources(cx: &mut App) {
    crate::ui::message::set_copy_sources(cx, resolve_copy_source);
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
    let line = match line.find("http") {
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
    permalink: impl Fn(&str) -> Option<String>,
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
        "json" => "json",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "sh" | "bash" | "shell" | "zsh" => "sh",
        "go" => "go",
        "java" => "java",
        "c" => "c",
        "cpp" | "c++" => "cpp",
        "html" => "html",
        "css" => "css",
        "sql" => "sql",
        "xml" => "xml",
        "diff" | "patch" => "diff",
        "markdown" | "md" => "md",
        _ => "txt",
    };
    format!("snippet.{extension}") // i18n-ignore
}

/// Asks where to save `text`, offering `name` in the download folder, and
/// writes it there. Resolves to `None` when cancelled, else the saved
/// file's name, or `Err` when it could not be asked or written.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn save_as(
    name: &str,
    text: String,
    cx: &mut gpui_kit::App,
) -> impl std::future::Future<Output = Option<Result<String, ()>>> + 'static {
    let folder = crate::settings::SettingsStore::try_global(cx)
        .and_then(|store| store.read(cx).get().download_folder.clone())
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
        if let Err(error) = std::fs::write(&path, text) {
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
    let tsv = table_text(body)?;
    let mut tables = tsv.split("\n\n");
    let first = tables.next()?;
    let more = tables.next().is_some();
    let cell = |cell: &str| {
        if cell.contains([',', '"', '\n', '\r']) {
            format!("\"{}\"", cell.replace('"', "\"\""))
        } else {
            cell.to_string()
        }
    };
    let mut csv = String::new();
    for line in first.lines() {
        let row: Vec<String> = line.split('\t').map(cell).collect();
        csv.push_str(&row.join(","));
        csv.push_str("\r\n");
    }
    Some((csv, more))
}

/// The column width for "Centered" channel display, as the web app's
/// `channel_display_mode`, or `None` for full width.
fn centered_width(cx: &App) -> Option<Pixels> {
    let store = SettingsStore::try_global(cx)?;
    store
        .read(cx)
        .get()
        .centered
        .then(|| scaled(UiTheme::read(cx), metrics::CENTERED_WIDTH))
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

/// Whether a click on a message opens its thread: the web app's
/// `click_to_reply`.
fn click_to_reply(cx: &App) -> bool {
    SettingsStore::try_global(cx).is_none_or(|store| store.read(cx).get().click_to_reply)
}

/// The row density from Preferences (PLAN §4.2 display).
pub fn message_density(cx: &App) -> MessageDensity {
    density_of(SettingsStore::global(cx).read(cx).get().display)
}

/// The row density in `channel_id`: its own choice (#1804), else
/// Preferences'.
pub fn density_in(channel_id: &str, cx: &App) -> MessageDensity {
    let settings = SettingsStore::global(cx).read(cx).get();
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

/// What a channel command does when run.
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
    /// Offline, the user asked for this action (as sync names it), which
    /// needs the server; nothing changed, and the window says so (#163).
    Offline(&'static str),
    /// The user typed `@` and this much of a name; sync asks the server who
    /// matches and [`ChannelView::set_suggested`] takes the answer.
    SuggestPeople(SharedString),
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
    /// "See all" on the composer's scheduled line: the Scheduled tab.
    OpenScheduled,
    /// The user picked, dropped or pasted a file; sync uploads it and
    /// reports back through `set_upload_status`.
    Upload {
        id: SharedString,
        name: SharedString,
        source: UploadSource,
    },
    /// The draft has this link; sync asks the server for its preview and
    /// the window hands it back through `set_link_preview`.
    PreviewLink(SharedString),
    /// The composer's draft changed, after a pause in typing, on leaving
    /// the channel or on sending; sync stores it (#114).
    SaveDraft(crate::composer_draft::DraftSave),
    /// The user removed a file from the tray before sending.
    CancelUpload(SharedString),
    /// The user asked to upload a failed file again.
    RetryUpload(SharedString),
    /// The user clicked a file on a post; sync opens or downloads it.
    OpenFile(SharedString),
    /// Save a file to the download folder without opening it, or show it
    /// there when it is saved already: a file bookmark's Download.
    SaveFile(SharedString),
    /// The user asked for a file's public link, to copy.
    CopyPublicLink(SharedString),
    /// Copy image for a file: its original, full resolution, which may
    /// have to be fetched; `preview` is the picture on screen, for the
    /// preview data, which has no server to fetch from.
    CopyImage {
        file: SharedString,
        preview: Option<Arc<gpui_kit::Image>>,
    },
    /// Copy image for a picture already here whole, such as a linked one.
    CopyLoadedImage(Arc<gpui_kit::Image>),
    /// The lightbox opened on these image files; sync fetches their full
    /// size and the window hands them back through `set_full_image`.
    ViewImages(Vec<SharedString>),
    /// The lightbox draws this image file larger than the server's
    /// preview; the window hands its original back through
    /// `set_full_image`.
    ViewOriginal(SharedString),
    /// The user asked to reply to this post in a thread.
    OpenThread(SharedString),
    /// "Reply with a saved reply" (#1727): the thread under `root`, with
    /// `text` added to its reply box.
    ReplyWith {
        root: SharedString,
        text: SharedString,
    },
    /// "Open thread in new window" on a post: the thread under this root
    /// gets a window of its own (#222).
    OpenThreadWindow(SharedString),
    /// A short notice for the window to show, such as "nothing to jump to".
    Notice(SharedString),
    /// Hold this message until the direct message's other person comes
    /// online (#1641).
    HoldForOnline(SharedString),
    /// Hold the message on this computer until `at` (ms), for a server
    /// that can't schedule (#1890).
    HoldUntil { text: SharedString, at: i64 },
    /// Keep the composer's text as a draft of its own and clear the
    /// composer for something else (#1886).
    SetDraftAside(SharedString),
    /// Send the messages held here now (#1641).
    SendHeldNow,
    /// Drop the newest message held here (#1641), which the composer
    /// took back.
    CancelHeld,
    /// U on a selected post: unread from this post on (PLAN §4.2); sync
    /// tells the server.
    MarkUnread(SharedString),
    /// "Mark as read up to here" on the newest message: the whole channel.
    MarkRead,
    /// The user scrolled down to the newest message of a channel that
    /// waits for that before it is read (#1897).
    ReachedNewest,
    /// "Copy link" on a post: the window puts its permalink on the
    /// clipboard, since only sync knows the server and the team (#133).
    CopyLink(SharedString),
    /// "Copy link with text": the permalink as a Markdown link named by
    /// the post's first line.
    CopyTitledLink { post: SharedString, text: String },
    /// "Open an issue" (#1876): the window fills the user's new-issue
    /// link from the post's text and permalink.
    OpenIssue { post: SharedString, text: String },
    /// "Copy links" on the Select messages bar (#1627): one titled link
    /// per picked post, in channel order.
    CopyTitledLinks(Vec<(SharedString, String)>),
    /// "Copy as quote" on a post: the window adds the permalink (#1530).
    CopyQuote(QuoteCopy),
    /// "Open in browser" on a post Matty cannot draw: the window opens its
    /// permalink (#104).
    OpenInBrowser(SharedString),
    /// Reveal, burn now, or drop a burn-on-read post.
    Burn(crate::burn::BurnRequest),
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
    /// "View edit history" on one of the user's edited posts (#963).
    OpenEditHistory(SharedString),
    /// The user clicked a link or an entity chip in a message (#103).
    OpenLink(SharedString),
    /// The user changed the channel's bookmarks (#226).
    Bookmark(crate::bookmarks::BookmarkAsk),
    /// The user chose something an App added (#226).
    App(crate::apps::AppAsk),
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
    /// The user chose View profile on someone's profile card (#212).
    ViewProfile(UserProfile),
    /// A profile card opened: load the person's custom attributes.
    ProfileShown(SharedString),
    /// "Add to channel" on someone's profile card (#212).
    AddToChannel(UserProfile),
    /// "Reply privately" (#1502): the quote goes into a direct message
    /// with the post's author, with a link back to the post.
    ReplyPrivately {
        user_id: SharedString,
        post: SharedString,
        quote: String,
    },
    /// The user chose Message on someone's profile card.
    OpenDirect {
        user_id: SharedString,
        username: SharedString,
        display_name: SharedString,
    },
    /// The user added or removed their reaction; the view already shows it.
    ToggleReaction {
        post: SharedString,
        emoji: SharedString,
    },
    /// Saved or unsaved a post; the view already shows it.
    ToggleSave(SharedString),
    /// Pinned or unpinned a post to the channel; the view already shows it.
    TogglePin(SharedString),
    /// The user saved an edit; the view already shows the new text with
    /// the "Edited" marker.
    SaveEdit {
        post: SharedString,
        text: SharedString,
        /// The ids of the post's files it keeps, when the edit removed or
        /// added some.
        file_ids: Option<Vec<String>>,
        /// The upload ids of the files it adds.
        uploads: Vec<SharedString>,
    },
    /// The user confirmed deleting their post; the view already removed it.
    Delete(SharedString),
    /// Retry a failed send; the view shows it pending again.
    Retry(SharedString),
    /// Delete on a send that never reached the server: sync drops it
    /// from the outbox. The row is already gone.
    Discard(SharedString),
    /// The user toggled following the thread under `post`.
    ToggleFollow { post: SharedString, following: bool },
    /// The user opened a quoted post: show it in its channel.
    OpenPermalink {
        channel: SharedString,
        post: SharedString,
    },
    /// The user wants to forward `post` to another channel (#213).
    Forward(SharedString),
    /// The user wants to forward the messages picked in Select messages,
    /// oldest first, to one place (#1783).
    ForwardMany(Vec<SharedString>),
    /// The user wants to move `post`'s thread to another channel, as
    /// licensed servers allow.
    MoveThread(SharedString),
    /// The user wants their own message moved to another channel where the
    /// server can't move threads (#1794): posted there, then deleted here.
    MoveMine(SharedString),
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
    /// The user wants to report `post` to the team's content reviewers.
    Flag(crate::flag::FlagTarget),
    /// The user pressed an interactive message's button or picked from its
    /// menu (#211).
    PostAction(crate::interactive::ActionChoice),
    /// Take the link preview off the user's own post.
    RemoveLinkPreview(SharedString),
    /// A slash command needs the server or the window (#210).
    Slash(crate::slash::Request),
    /// The user acknowledged a post that asked for it, or took it back
    /// (#220); sync shows it at once.
    Acknowledge {
        post: SharedString,
        acknowledged: bool,
    },
    /// The user dismissed an ephemeral message (#211); the row is gone.
    DismissEphemeral(SharedString),
    /// The user asked to be reminded of `post` (#213).
    Remind { post: SharedString, at: RemindAt },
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

/// A post being edited in place: its own composer sits where the body was.
struct Editing {
    post: SharedString,
    composer: Entity<ComposerState>,
    heading: Entity<MenuState>,
    /// Files taken off the post, which go when the edit is saved.
    removed: Vec<SharedString>,
    /// Files added to the post, uploading until the edit is saved.
    added: UploadTray,
    _subscription: gpui_kit::Subscription,
}

impl MenuHost for ChannelView {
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

    fn menu_act(&mut self, post: &Post, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        let id = post.id.clone();
        cx.emit(match act {
            Act::React(at) => return self.pick_reaction(id, at, cx),
            Act::Reply => ChannelEvent::OpenThread(post.thread_root()),
            Act::ReplyWith(text) => ChannelEvent::ReplyWith {
                root: post.thread_root(),
                text,
            },
            Act::Forward => ChannelEvent::Forward(id),
            Act::Save => return self.toggle_save(id, cx),
            Act::Unread => ChannelEvent::MarkUnread(id),
            Act::Remind(at) => ChannelEvent::Remind { post: id, at },
            Act::RemindCustom => return self.pick_reminder(id, window, cx),
            Act::CopyLink => ChannelEvent::CopyLink(id),
            Act::CopyTitledLink(text) => ChannelEvent::CopyTitledLink { post: id, text },
            Act::CopyQuote(quote) => ChannelEvent::CopyQuote(quote),
            Act::Edit => return self.start_edit(id, window, cx),
            Act::Delete => return self.ask_delete(id, window, cx),
            Act::Retry => return self.retry(id, cx),
            Act::Dismiss => return self.delete_post(id, window, cx),
            Act::Pin => return self.toggle_pin(id, cx),
            Act::Follow => return self.toggle_follow(id, cx),
            Act::ThreadWindow => ChannelEvent::OpenThreadWindow(post.thread_root()),
            Act::Quote => return self.quote(&id, window, cx),
            Act::ReplyPrivately => return self.reply_privately(&id, window, cx),
            Act::Insert(text) => return self.insert_text(text, window, cx),
            Act::PutBack(text) => return self.put_back(&text, window, cx),
            Act::Notice(text) => ChannelEvent::Notice(text),
            Act::Source { body, wide } => {
                self.source_body = Some(body);
                self.source_wide = wide;
                self.source.open(window, cx);
                return cx.notify();
            }
            Act::SearchDay(day) => ChannelEvent::SearchDay(day),
            Act::Search(query) => ChannelEvent::Slash(crate::slash::Request::Search(query)),
            Act::Select => return self.start_picking(id, window, cx),
            Act::SelectToNewest => return self.start_picking_to_newest(id, window, cx),
            Act::ReadToHere => return self.read_up_to(&id, cx),
            Act::History => ChannelEvent::OpenEditHistory(id),
            Act::OpenIssue(text) => ChannelEvent::OpenIssue { post: id, text },
            Act::Move => ChannelEvent::MoveThread(post.thread_root()),
            Act::MoveMine => ChannelEvent::MoveMine(id),
            Act::MoveIntoThread(root) => ChannelEvent::MoveIntoThread { post: id, root },
            Act::Flag(target) => ChannelEvent::Flag(target),
            Act::App(ask) => ChannelEvent::App(ask),
            Act::Tick => return tick_tasks::start(self, post, window, cx),
            // Picked again for the same person, it stops.
            Act::Spotlight(person, name) => {
                let on = matches!(&self.spotlight, Some((id, _)) if *id == person);
                self.spotlight = (!on).then_some((person, name));
                self.list.update(cx, |list, cx| list.remeasure(cx));
                return self.notify_transcript(cx);
            }
            // The thread pane's.
            Act::Thread(_) => return,
        })
    }

    fn show_menu(
        &mut self,
        post: &Post,
        (selected, from_bar): (String, bool),
        items: Vec<MenuItem>,
        at: gpui_kit::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu_selection = selected;
        self.context_post = (!from_bar).then(|| post.id.clone());
        self.open_menu(post.id.clone(), items, at, window, cx);
    }
}

impl tick_tasks::TickHost for ChannelView {
    fn ticks(&mut self) -> &mut tick_tasks::Ticks {
        &mut self.ticks
    }

    fn save_ticked(&mut self, post: SharedString, body: SharedString, cx: &mut Context<Self>) {
        if self.refused_offline("edit", cx) {
            return;
        }
        if body.chars().count() > self.max_post_size() {
            cx.emit(ChannelEvent::Notice(t!("chan-tick-tasks-too-long")));
            return;
        }
        self.mutate_post(
            &post,
            |post| {
                post.body = body.clone();
                post.edited = true;
            },
            cx,
        );
        cx.emit(ChannelEvent::SaveEdit {
            post,
            text: body,
            file_ids: None,
            uploads: Vec::new(),
        });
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
    if crate::settings::SettingsStore::try_global(cx)
        .is_some_and(|store| !store.read(cx).get().quick_reactions)
    {
        return Vec::new();
    }
    let mut quick: Vec<SharedString> = Vec::new();
    let picked = crate::emoji::frequent(cx)
        .into_iter()
        .map(|name| crate::emoji::glyph(&name).unwrap_or_else(|| format!(":{name}:").into()));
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
                .id(gpui_kit::ElementId::Name(
                    format!("post.{post}.quick.{at}.tip").into(),
                ))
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
                        gpui_kit::ElementId::Name(format!("post.{post}.quick.{at}").into()),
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

/// What is behind an image in the lightbox, for its actions.
#[derive(Clone, Debug, PartialEq)]
enum LightboxItem {
    /// A file on the post, by id.
    File(SharedString),
    /// An image the message links to, by URL.
    Link(SharedString),
    /// A file in the composer's tray, by its upload's id.
    Upload(SharedString),
}

pub struct ChannelView {
    /// Its part in the window's chrome (`crate::chrome`).
    chrome: crate::chrome::PaneChrome,
    /// A split view pane without focus: its header and composer recede so
    /// the focused one stands out (#2160).
    dimmed: bool,
    /// Redraws now and then while times show as "5 min" (#1805).
    relative_tick: Option<gpui_kit::Task<()>>,
    /// The "Check where others can read" setting the menu was built
    /// with (#1812).
    guard_outside: bool,
    /// The text selected when a post's menu opened, for its Quote: the
    /// click on the menu item clears the window's selection first.
    menu_selection: String,
    /// The post whose right-click menu was opened last; its hover bar
    /// hides while that menu is open, as the menu holds the same actions.
    context_post: Option<SharedString>,
    /// Shared with each frame's transcript rows, which read posts from it
    /// instead of copying the whole channel every frame; changes go through
    /// [`Rc::make_mut`].
    model: Option<Rc<ChannelModel>>,
    rows: Rc<Vec<Row>>,
    list: Entity<MessageListState>,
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
    /// Where the link under the pointer goes, over the line under the
    /// composer.
    link_status: Entity<crate::link_status::LinkStatus>,
    /// The open channel's messages have been on screen: a jump before
    /// that opens the channel at a post, with nothing to go back to.
    shown_posts: bool,
    /// Find in channel's bar, while open.
    find: Option<crate::find_bar::FindBar>,
    /// The person whose messages are highlighted in this channel, for
    /// this visit only (#1871): their id and name.
    spotlight: Option<(SharedString, SharedString)>,
    /// Redraws revealed burn-on-read posts' countdowns.
    burn_ticker: crate::burn::Ticker,
    dialogs: Option<Entity<crate::dialog_layer::DialogLayer<Self>>>,
    /// The messages, drawn as a view of their own so that typing, which
    /// redraws the composer and this view, does not lay them out again.
    /// Made at the first render, when this view's entity exists.
    transcript: Option<Entity<Transcript>>,
    composer: Entity<ComposerState>,
    /// The formatting row's text style menu over `composer`.
    heading_menu: Entity<MenuState>,
    /// One menu for every post: its items are set when it opens.
    menu: Entity<MenuState>,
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
    /// Asks before a message that mentions an attachment goes without one
    /// (#1492), holding it in `held_send`.
    no_attachment: DialogHandle,
    /// Asks before the same message goes twice in a row (#1537), holding
    /// it in `held_send`.
    duplicate: DialogHandle,
    /// "Share a link to a private message?" (#2035), and where it leads.
    private_link_check: DialogHandle,
    private_link: Option<SharedString>,
    /// Asks "Did you mean @…?" before a mention that names nobody here
    /// but nearly names a member goes (#1853), holding the message in
    /// `held_send` and the handle typed and meant in `mistyped`.
    mistyped_check: DialogHandle,
    mistyped: Option<(String, String)>,
    /// The unread place offered at the end of this one (#1857).
    next_unread: Option<NextUnread>,
    /// Asks before a link whose text names another site opens (#1644).
    link_check: crate::link_check::LinkCheck,
    /// Asks before a message that looks like it holds a secret goes
    /// (#1504), holding it in `held_send`, or the time it was to be
    /// scheduled for in `held_schedule`.
    secret_check: DialogHandle,
    /// "Send to this channel?" (#1669), for a channel the user asked to
    /// confirm each message in, holding it in `held_send` or the time it
    /// was to be scheduled for in `held_schedule`.
    send_guard: DialogHandle,
    held_schedule: Option<i64>,
    /// The weeks running the message being scheduled posts (#1784).
    schedule_weeks: u8,
    /// Renames a tray file (#1497).
    file_rename: Entity<crate::file_rename::FileRename>,
    /// The first posts of the folded runs the user opened (#1724).
    unfolded: HashSet<SharedString>,
    reply_editor: Entity<crate::saved_replies::ReplyEditor>,
    held_send: Option<SharedString>,
    /// "Send and remind me if no reply" (#1601): when the reminder comes
    /// due (ms), for the next send; taken by `send`, kept through its
    /// checks, and given to the message that goes.
    remind_next: Option<i64>,
    remind_send: Option<i64>,
    /// "Send here and to…" (#1737): the other channel, by id and name,
    /// for the next send, taken and kept through its checks as with
    /// `remind_next`.
    also_next: Option<(SharedString, SharedString)>,
    also_send: Option<(SharedString, SharedString)>,
    /// Checks persistent notifications before an urgent post goes, as the
    /// web app does; `held_send` holds the message meanwhile.
    persistent: DialogHandle,
    persistent_ask: Option<outgoing::PersistentAsk>,
    /// Confirmations for archiving the channel and making it private.
    archive: DialogHandle,
    convert: DialogHandle,
    /// "Tick tasks" on the user's own checklist (#1734).
    ticks: tick_tasks::Ticks,
    /// The name menu's commands, for the command palette to list.
    commands: Vec<ChannelCommand>,
    /// The full emoji picker, in a popover on the composer's emoji button.
    picker: Entity<EmojiPickerState>,
    /// The picker's GIFs tab, when the server offers GIFs (#958).
    gifs: Entity<crate::gifs::ComposerGifs>,
    picker_open: bool,
    /// Where a post's reaction picker opened, beside the button that asked;
    /// `None` opens it at the composer's emoji button.
    /// The picker is open for the edit box, not to react.
    picker_edits: bool,
    picker_at: Option<gpui_kit::Point<Pixels>>,
    /// The post and press that last closed the reaction picker from outside.
    picker_closed_by: Option<(SharedString, gpui_kit::Point<Pixels>)>,
    /// The post a pick reacts to; `None` inserts into the composer.
    picker_target: Option<SharedString>,
    /// Shortcodes picked this session, newest first, for the picker's
    /// Recent row; sync persists them later.
    /// The sidebar's channels, for `~` autocomplete.
    directory: std::sync::Arc<[ChannelRow]>,
    /// What the server said about typed `@` names.
    people: PeopleAsk,
    /// Everyone the server named for a typed `@` here, by lowercase
    /// username, so the draft's reach names only real people (#1531).
    known_people: std::collections::HashMap<String, SharedString>,
    /// Files waiting in the composer tray, and a send waiting on them.
    tray: UploadTray,
    /// The image viewer over the clicked post's images.
    lightbox: Entity<LightboxState>,
    _tray_preview: Option<gpui_kit::Subscription>,
    lightbox_handle: DialogHandle,
    /// What is behind each of the lightbox's images, for its actions.
    lightbox_items: Vec<LightboxItem>,
    /// The post the lightbox shows, and full-size images by file id as
    /// they come; until then the lightbox shows the thumbnail.
    lightbox_post: Option<SharedString>,
    full_images: HashMap<SharedString, Arc<gpui_kit::Image>>,
    /// The file in the lightbox whose original was last asked for.
    original_asked: Option<SharedString>,
    /// The post whose body is a composer right now (PLAN §4.3 edit).
    editing: Option<Editing>,
    /// Posts that arrived while the reader was scrolled up; the jump pill
    /// counts them until the list is back at the end.
    unseen: usize,
    /// The message list's width at the last paint, for sizing inline
    /// images to the column; zero before the first.
    list_width: Rc<std::cell::Cell<f32>>,
    /// The post the reader jumped to from a listing or a link, tinted as
    /// a permalink target until the timer below clears it.
    permalink: Option<SharedString>,
    _permalink_task: Option<gpui_kit::Task<()>>,
    /// The preview above the composer (#188): the draft's first link and
    /// its card once the server has read it; links the user removed from
    /// this draft stay removed.
    link: crate::draft_link::DraftLink,
    _link_task: Option<gpui_kit::Task<()>>,
    /// A jump whose post is not in the transcript yet; applied when it
    /// arrives with the channel or a later page.
    pending_jump: Option<SharedString>,
    /// The post sync was asked to load for a jump, so a snapshot that still
    /// lacks it does not ask again.
    jump_asked: Option<SharedString>,
    /// The row chosen with the keyboard (PLAN §4.2); single keys act on it.
    selection: Option<usize>,
    /// The selection before a post's menu opened on its row and selected
    /// it, given back when the menu closes.
    selection_before_menu: Option<Option<usize>>,
    /// The part of the selected row that shows, as last painted.
    selected_at: gpui_kit::Bounds<gpui_kit::Pixels>,
    /// "Select messages" (#1499): the posts picked to copy together, while
    /// the user is picking.
    picking: Option<Vec<SharedString>>,
    /// The top and bottom rows' state: loading, at an edge, or failed.
    history: History,
    first_load: FirstLoad,
    list_focus: gpui_kit::FocusHandle,
    delete: DialogHandle,
    /// "View source": the dialog, and the text it shows.
    source: DialogHandle,
    source_body: Option<SharedString>,
    /// The source dialog shows the tables and code wide (#1664).
    source_wide: bool,
    /// The post the delete dialog asks about.
    deleting: Option<SharedString>,
    /// The picked messages "Delete" asks about (#1889).
    deleting_picked: Vec<SharedString>,
    /// The current user's display name, for optimistic rows.
    me: SharedString,
    /// Characters in the composer, for the Send button and the counter.
    draft_len: usize,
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
    /// Which of the user's sends still look sent while on their way.
    send_grace: crate::post_row::SendGrace,
    /// Words in the composer, counted once the draft is long (#1781).
    draft_words: usize,
    /// The message shows as it will post, above the composer (#219).
    previewing: bool,
    bookmarks_open: bool,
    /// Which channel's draft the composer holds, and what was saved of it.
    draft: crate::composer_draft::ComposerDraft,
    _draft_task: Option<gpui_kit::Task<()>>,
    /// Numbers the optimistic rows until sync assigns ids.
    pending_seq: usize,
    /// Set by the jump pill so the latest snapshot opens at the end.
    open_at_end: bool,
    /// Tell the window when the newest message comes on screen (#1897):
    /// whether it was there at the last check, and whether a frame after
    /// layout already checked again.
    wait_for_newest: Option<(bool, bool)>,
    /// `style::composer_cap` as of the last render.
    composer_cap: Pixels,
    /// The connection is down: sends wait, and their rows say so.
    away: bool,
    /// The banner says the user is offline: actions that need the server
    /// are refused before the transcript changes (#163).
    offline: bool,
    /// A server's sidebar is up, so with no channel open the view says
    /// none is picked rather than that Matty is not connected.
    connected: bool,
    /// Part of every profile card's id: bumping it after a card's action
    /// closes the card, since a new id starts closed.
    profile_cards: usize,
    /// Dedicated counter view so typing updates never redraw `ChannelView`.
    draft_counter: Entity<DraftCounter>,
    /// Generation bumped only when transcript-visible state changes.
    transcript_gen: u64,
    /// Where each display name's profile sits in the model's `profiles`,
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
    /// Slash commands typed in the composer (#210).
    slash: crate::slash::Slash,
    /// The priority the next post goes with (#220).
    priority: crate::priority::Choice,
    /// The next post is a burn-on-read message.
    burn: bool,
    /// Picks a custom time for "Schedule message" (#220).
    schedule_dialog: Entity<crate::scheduled::ScheduleDialog>,
    /// Jump to date's calendar.
    jump_date: Entity<jump_date::JumpDateDialog>,
    /// Links in this channel (#1621).
    links_dialog: Entity<links_dialog::LinksDialog>,
    /// Picks the time for "Remind me → Custom…" (#1021).
    remind_dialog: Entity<crate::scheduled::ScheduleDialog>,
    /// The post the reminder dialog is for.
    remind_post: Option<SharedString>,
    /// Where Ctrl+Up has got to in the sent messages (#1023).
    sent: crate::composer_history::Browse,
    _subscriptions: Vec<gpui_kit::Subscription>,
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

impl CopyHost for ChannelView {
    fn copy_post(&self, id: &str) -> Option<&Post> {
        self.shown_post(id)
    }
}

impl PostHost for ChannelView {
    const PREFIX: &'static str = "post";

    fn retry_post(&mut self, id: SharedString, cx: &mut Context<Self>) {
        self.retry(id, cx);
    }

    fn discard_post(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.delete_post(id, window, cx);
    }

    fn react_to(&mut self, id: SharedString, emoji: SharedString, cx: &mut Context<Self>) {
        self.toggle_reaction(id, emoji, cx);
    }

    fn pick_reaction(
        &mut self,
        id: SharedString,
        at: Option<gpui_kit::Point<Pixels>>,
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

    fn may_react(&self) -> bool {
        self.model
            .as_ref()
            .is_none_or(|model| !model.rights.no_reactions)
    }

    fn context_menu_on(&self, post: &str, cx: &App) -> bool {
        self.context_post.as_deref() == Some(post) && self.menu.read(cx).is_open()
    }

    fn post_menu_open(&self, cx: &App) -> bool {
        // A post's reaction picker counts too: its button's tooltip would
        // sit over it.
        self.menu.read(cx).is_open() || (self.picker_open && self.picker_at.is_some())
    }

    fn open_post_menu_at(
        &mut self,
        post: &Post,
        at: gpui_kit::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        post_menu::open(self, post, Vec::new(), true, at, window, cx);
    }

    fn open_post_link(&mut self, url: SharedString, cx: &mut Context<Self>) {
        cx.emit(ChannelEvent::OpenLink(url));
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
        at: gpui_kit::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(post) = self.shown_post(&id).cloned() else {
            return;
        };
        self.select_for_menu(&id, window, cx);
        let mut items = post_row::link_items(&cx.entity().downgrade(), &url, &post, cx);
        if let Some(item) = self.add_my_link_item(&url, &post, cx) {
            items.insert(items.len().saturating_sub(1), item);
        }
        post_menu::open(self, &post, items, false, at, window, cx);
    }

    fn open_post_file(&mut self, file: SharedString, cx: &mut Context<Self>) {
        cx.emit(ChannelEvent::OpenFile(file));
    }

    fn copy_post_file_link(&mut self, file: SharedString, cx: &mut Context<Self>) {
        cx.emit(ChannelEvent::CopyPublicLink(file));
    }

    fn copy_post_image(&mut self, file: SharedString, cx: &mut Context<Self>) {
        let preview = self
            .model
            .iter()
            .flat_map(|model| model.posts.iter())
            .find_map(|post| {
                post.files
                    .iter()
                    .find(|shown| shown.id == file)
                    .and_then(|shown| match &shown.preview {
                        Some(crate::attachments::UploadSource::Image(image)) => Some(image.clone()),
                        _ => None,
                    })
            });
        cx.emit(ChannelEvent::CopyImage { file, preview });
    }

    fn open_file_menu(
        &mut self,
        id: SharedString,
        file: SharedString,
        at: gpui_kit::Point<gpui_kit::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(post) = self.shown_post(&id).cloned() else {
            return;
        };
        self.select_for_menu(&id, window, cx);
        let items = post_row::file_items(&cx.entity().downgrade(), &file, &post.files, cx);
        post_menu::open(self, &post, items, false, at, window, cx);
    }

    fn open_in_browser(&mut self, post: SharedString, cx: &mut Context<Self>) {
        cx.emit(ChannelEvent::OpenInBrowser(post));
    }

    fn reveal_post(&mut self, id: SharedString, cx: &mut Context<Self>) {
        cx.emit(ChannelEvent::Burn(crate::burn::BurnRequest::Reveal(id)));
    }

    fn burn_post_now(&mut self, post: SharedString, mine: bool, cx: &mut Context<Self>) {
        cx.emit(ChannelEvent::Burn(crate::burn::BurnRequest::Now {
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
        self.open_lightbox(post.id.clone(), index, window, cx);
    }

    fn open_linked_post_image(
        &mut self,
        post: &Post,
        url: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_linked_image(post.id.clone(), url, window, cx);
    }

    fn acknowledge_post(&mut self, post: SharedString, acknowledged: bool, cx: &mut Context<Self>) {
        self.acknowledge(post, acknowledged, cx);
    }

    fn remove_link_preview(&mut self, post: SharedString, cx: &mut Context<Self>) {
        let key = "remove link preview"; // i18n-ignore: an offline key
        if !self.refused_offline(key, cx) {
            cx.emit(ChannelEvent::RemoveLinkPreview(post));
        }
    }

    fn run_post_action(
        &mut self,
        choice: crate::interactive::ActionChoice,
        cx: &mut Context<Self>,
    ) {
        cx.emit(ChannelEvent::PostAction(choice));
    }

    fn jump_to_post(&mut self, channel: SharedString, post: SharedString, cx: &mut Context<Self>) {
        cx.emit(ChannelEvent::OpenPermalink { channel, post });
    }

    fn collapse_post_previews(
        &mut self,
        post: SharedString,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) {
        self.collapse_preview(post, collapsed, cx);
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
            cx.emit(ChannelEvent::CancelUpload(file));
        } else {
            editing.removed.push(file);
        }
        self.list.update(cx, |list, cx| list.remeasure(cx));
        self.notify_transcript(cx);
    }

    fn open_edit_history(&mut self, id: SharedString, cx: &mut Context<Self>) {
        cx.emit(ChannelEvent::OpenEditHistory(id));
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
            cx.emit(ChannelEvent::RetryUpload(file));
            self.notify_transcript(cx);
        }
    }
}

impl ChannelView {
    pub fn new(
        model: Option<ChannelModel>,
        me: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // A copy of a whole message looks its post up here.
        register_copy_host(cx);
        // Hiding someone, or showing one of their posts, changes rows'
        // heights (#1490).
        cx.observe_global::<crate::hidden_users::HiddenUsers>(|this, cx| {
            this.list.update(cx, |list, cx| list.remeasure(cx));
            this.notify_transcript(cx);
        })
        .detach();
        cx.observe_window_activation(window, |this, window, _| {
            this.window_active = window.is_window_active();
        })
        .detach();
        // Undo after a just-edited message's Edited marker comes and goes.
        cx.observe_global::<crate::edit_undo::EditUndo>(|this, cx| {
            this.list.update(cx, |list, cx| list.remeasure(cx));
            this.notify_transcript(cx);
        })
        .detach();
        // A color tag given or taken away shows beside the composer (#1667);
        // the name's menu lists the user's own links (#1685).
        cx.observe_global::<crate::user_notes::UserNotes>(|this, cx| {
            this.rebuild_header_menu(cx);
            this.notify_transcript(cx);
        })
        .detach();
        cx.subscribe(
            &SettingsStore::global(cx),
            |this, store, _: &SettingsChanged, cx| {
                let send_on = store.read(cx).get().send_on;
                crate::channel::follow_send_key(&this.composer, send_on, cx);
                // Display density changes every row's height.
                this.list.update(cx, |list, cx| list.remeasure(cx));
                // "Check where others can read" (#1812) turns the menu's
                // "Ask before I send here" around.
                let outside = store.read(cx).get().guard_outside;
                if this.guard_outside != outside {
                    this.guard_outside = outside;
                    this.rebuild_header_menu(cx);
                }
                this.notify_transcript(cx);
            },
        )
        .detach();
        let send_on = SettingsStore::global(cx).read(cx).get().send_on;
        let rows = model.as_ref().map(ChannelModel::rows).unwrap_or_default();
        let list = cx.new(|cx| transcript_list(rows.len(), cx));
        let view = cx.weak_entity();
        let keys = view.clone();
        let people = view.clone();
        let composer = cx.new(|cx| {
            let mut state = ComposerState::new(8, window, cx);
            state.set_triggers(['@', '~', ':', '/'], cx);
            state.set_submit_on_enter(send_on.submits_on_enter(""));
            let input = state.input().clone();
            // Up in an empty composer edits the last own post, Shift+Up
            // replies to the newest one; the editor sees arrows first, so
            // the keymap rows alone never fire. Ctrl+Enter (Cmd+Enter on
            // macOS) always sends, which is the only way when the
            // preference puts a newline on Enter.
            state.set_on_key(move |keystroke, window, cx| {
                if let Some(composer) = keys.upgrade().map(|view| view.read(cx).composer.clone())
                    && (format_bar::indent_key(&composer, &input, keystroke, window, cx)
                        || format_bar::wrap_typed_mark(&composer, &input, keystroke, window, cx)
                        || apply_format(&composer, keystroke, window, cx))
                {
                    return true;
                }
                if keystroke.key == "enter"
                    && (keystroke.modifiers.control || keystroke.modifiers.platform)
                {
                    // The key arrives from inside the composer's own update
                    // (gpuicn 0.14), so the text is read once it lets go.
                    return keys
                        .update(cx, |_, cx| {
                            let view = cx.weak_entity();
                            window.defer(cx, move |window, cx| {
                                view.update(cx, |this, cx| {
                                    let text = this.composer.read(cx).value(cx);
                                    this.send(text, window, cx);
                                })
                                .ok();
                            });
                            true
                        })
                        .unwrap_or(false);
                }
                // Ctrl+Shift+Tab is Previous server.
                if keystroke.key == "tab"
                    && keystroke.modifiers.shift
                    && !keystroke.modifiers.control
                {
                    // Shift+Tab leaves the composer for keyboard message
                    // selection (PLAN §4.2).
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
                // Cmd/Ctrl+Z in an empty composer takes back the edit just
                // saved while its Undo shows here; the editor would take it.
                if crate::edit_undo::is_key(keystroke) {
                    return keys
                        .update(cx, |this, cx| this.undo_edit_here(window, cx))
                        .unwrap_or(false);
                }
                // Up and Shift+Up only: Alt+Shift+Up is the unread jump.
                let mods = &keystroke.modifiers;
                if keystroke.key != "up" || mods.alt || mods.control || mods.platform {
                    return false;
                }
                keys.update(cx, |this, cx| {
                    if this.draft_len > 0 {
                        return false;
                    }
                    if keystroke.modifiers.shift {
                        if let Some(post) = this.model.as_ref().and_then(|m| m.last_message()) {
                            cx.emit(ChannelEvent::OpenThread(post.thread_root()));
                        }
                    } else if let Some(id) = this.last_own_post() {
                        this.start_edit(id, window, cx);
                    }
                    true
                })
                .unwrap_or(false)
            });
            // Images and files on the clipboard go to the tray, a web
            // address over selected text links it; text pastes as usual.
            let links = view.clone();
            state.set_on_paste(move |item, window, cx| {
                if let Some(composer) = links.upgrade().map(|view| view.read(cx).composer.clone())
                    && (format_bar::paste_link_over_selection(&composer, item, window, cx)
                        || format_bar::paste_table(&composer, item, window, cx)
                        || format_bar::paste_code(&composer, item, window, cx)
                        || format_bar::paste_clean_link(&composer, item, window, cx))
                {
                    return true;
                }
                let sources: Vec<UploadSource> = item
                    .entries()
                    .iter()
                    .flat_map(|entry| match entry {
                        ClipboardEntry::Image(image) => {
                            vec![UploadSource::Image(Arc::new(image.clone()))]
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
                view.update(cx, |this, cx| this.add_sources(sources, cx))
                    .is_ok()
            });
            // People get their avatar, emoji their glyph; channels keep the
            // suggestion's icon.
            state.set_suggestion_leading(suggestion_leading(Self::suggested_id(people)));
            state
        });
        crate::updater::watch_composer(&composer, cx);
        #[cfg(not(target_family = "wasm"))]
        crate::spelling::check(&composer, cx);
        let menu = cx.new(|cx| MenuState::new([], cx).compact().consume_dismissing_press());
        let header_menu = cx.new(|cx| MenuState::new([], cx).compact().consume_dismissing_press());
        let transcript_bounds: Rc<std::cell::Cell<gpui_kit::Bounds<Pixels>>> = Rc::default();
        let link_status = cx.new(|cx| crate::link_status::LinkStatus::new(window, cx));
        let edit = cx.new(|cx| ChannelEditView::new(window, cx));
        let banner_edit = cx.new(|cx| crate::channel_settings::BannerView::new(window, cx));
        let notifications = cx.new(|_| NotificationsView::new());
        let add_members = cx.new(|cx| AddMembersView::new(window, cx));
        let picker = cx.new(|cx| EmojiPickerState::new(crate::emoji::categories(), window, cx));
        let gifs = cx.new(|cx| crate::gifs::ComposerGifs::new(window, cx));
        let (schedule_dialog, scheduling) = outgoing::schedule_dialog(window, cx);
        let (remind_dialog, reminding) = outgoing::remind_dialog(window, cx);
        let jump_date = cx.new(jump_date::JumpDateDialog::new);
        let links_dialog = cx.new(|cx| links_dialog::LinksDialog::new(window, cx));
        let linking = cx.subscribe(
            &links_dialog,
            |this: &mut Self, _, event: &links_dialog::LinksEvent, cx| match event {
                links_dialog::LinksEvent::Open(url) => this.open_post_link(url.clone(), cx),
                links_dialog::LinksEvent::Jump(post) => this.jump_to(post.clone(), cx),
            },
        );
        let jumping = cx.subscribe(
            &jump_date,
            |this: &mut Self, _, event: &jump_date::JumpDateEvent, cx| this.ask_date(event.0, cx),
        );
        let bookmarks = cx.new(|cx| crate::bookmarks::BookmarksBar::new(window, cx));
        let composer_input = composer.read(cx).input().clone();
        let subscriptions = vec![
            // A post keeps the selection its menu gave it only while the
            // menu shows, as the web app highlights a post while its menu
            // is open.
            cx.observe(&menu, |this, menu, cx| {
                if !menu.read(cx).is_open()
                    && let Some(before) = this.selection_before_menu.take()
                {
                    this.selection = before;
                    this.notify_transcript(cx);
                }
            }),
            // Typed or set (a draft, a send, a cleared command): the slash
            // command line's suggestions follow the text.
            cx.observe(&composer_input, |this, input, cx| {
                let text = input.read(cx).value().to_string();
                this.slash_line(&text, cx);
            }),
            scheduling,
            jumping,
            linking,
            reminding,
            cx.subscribe(
                &bookmarks,
                |_, _, event: &crate::bookmarks::BarEvent, cx| {
                    use crate::bookmarks::BarEvent;
                    cx.emit(match event {
                        BarEvent::Ask(ask) => ChannelEvent::Bookmark(ask.clone()),
                        BarEvent::OpenLink(url) => ChannelEvent::OpenLink(url.clone()),
                        BarEvent::OpenFile(id) => ChannelEvent::OpenFile(id.clone()),
                        BarEvent::SaveFile(id) => ChannelEvent::SaveFile(id.clone()),
                    });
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
                if let Some(model) = this.model.as_mut().map(Rc::make_mut) {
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
                if let Some(model) = this.model.as_mut().map(Rc::make_mut) {
                    model.muted = muted;
                    model.notifications = notifications;
                }
                this.rebuild_header_menu(cx);
                this.notify_transcript(cx);
                cx.emit(ChannelEvent::SetNotifications {
                    muted,
                    notifications,
                });
            }),
            cx.subscribe_in(
                &composer,
                window,
                |this, composer, event: &ComposerEvent, window, cx| match event {
                    ComposerEvent::Change => {
                        crate::perf::composer_changed();
                        let send_on = SettingsStore::global(cx).read(cx).get().send_on;
                        follow_send_key(composer, send_on, cx);
                        let text = composer.read(cx).value(cx);
                        let chrome = this.composer_chrome();
                        this.draft_len = text.chars().count();
                        this.draft_words = draft_words(&text, this.draft_len);
                        this.sync_draft_counter(cx);
                        this.sent.edited(&text);
                        this.draft_changed(&text, cx);
                        let slash_changed = this.slash.edited(&text);
                        if this.draft_len == 0 && this.writing_seen.take().is_some() {
                            cx.notify();
                        }
                        // A restored draft is not the user typing.
                        if !this.draft.is_saved(&text) {
                            if this.draft_len > 0 {
                                let began = this.writing_seen.as_ref().is_none_or(|seen| {
                                    this.model
                                        .as_ref()
                                        .is_none_or(|model| model.id != seen.channel)
                                });
                                // Typing with the newest messages in view
                                // is reading what arrived unseen.
                                let caught_up = this
                                    .writing_seen
                                    .as_ref()
                                    .is_some_and(outgoing::WritingSeen::missed)
                                    && this.reading_here(cx);
                                if began || caught_up {
                                    this.seen_while_writing(cx);
                                }
                            }
                            this.schedule_draft_save(cx);
                            if this.draft_len > 0 {
                                cx.emit(ChannelEvent::Typing { root: None });
                            }
                        }
                        // The composer draws its own text. This view only
                        // draws again when what it shows around the
                        // composer changed: a notify here would lay the
                        // whole transcript out again on every keystroke.
                        if slash_changed || this.composer_chrome() != chrome {
                            cx.notify();
                        }
                    }
                    ComposerEvent::Submit(text) => this.send(text.clone(), window, cx),
                    ComposerEvent::Autocomplete {
                        trigger: '/',
                        query,
                    } => this.slash_typing(query, cx),
                    ComposerEvent::AutocompleteClosed => this.slash.closed(),
                    ComposerEvent::Autocomplete { trigger, query } => {
                        this.slash.closed();
                        this.ask_people(*trigger, query, cx);
                        if *trigger == '~' && OtherChannels::read(cx).is_empty() {
                            cx.emit(ChannelEvent::WantChannels);
                        }
                        let suggestions = this.suggestions(*trigger, query, cx);
                        composer
                            .update(cx, |composer, cx| composer.set_suggestions(suggestions, cx));
                    }
                    _ => {}
                },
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
        let mut this = Self {
            chrome: Default::default(),
            dimmed: false,
            relative_tick: None,
            guard_outside: false,
            menu_selection: String::new(),
            context_post: None,
            burn_ticker: Default::default(),
            model: None,
            rows: Rc::new(rows),
            list,
            read_positions: HashMap::new(),
            restore_position: None,
            jumped_from: None,
            day_scroll_top: None,
            day_shown: false,
            day_hovered: false,
            middle_down: None,
            _day_hide: None,
            mention_hops: Vec::new(),
            mention_hops_for: None,
            seen_hops: Rc::default(),
            mentions_beside: false,
            transcript_bounds,
            link_status,
            shown_posts: false,
            find: None,
            spotlight: None,
            heading_menu: format_bar::heading_menu(&composer, cx),
            composer,
            menu,
            header_menu,
            categories: Vec::new(),
            edit,
            banner_edit,
            notifications,
            add_members,
            add_members_for: None,
            leave: DialogHandle::new(false),
            channel_wide: DialogHandle::new(false),
            no_attachment: DialogHandle::new(false),
            duplicate: DialogHandle::new(false),
            private_link_check: DialogHandle::new(false),
            private_link: None,
            mistyped_check: DialogHandle::new(false),
            mistyped: None,
            next_unread: None,
            link_check: Default::default(),
            secret_check: DialogHandle::new(false),
            send_guard: DialogHandle::new(false),
            held_schedule: None,
            schedule_weeks: 1,
            file_rename,
            unfolded: HashSet::new(),
            reply_editor,
            held_send: None,
            remind_next: None,
            also_next: None,
            also_send: None,
            remind_send: None,
            persistent: DialogHandle::new(false),
            persistent_ask: None,
            archive: DialogHandle::new(false),
            commands: Vec::new(),
            convert: DialogHandle::new(false),
            ticks: tick_tasks::Ticks::default(),
            picker,
            gifs,
            picker_open: false,
            picker_at: None,
            picker_edits: false,
            picker_closed_by: None,
            picker_target: None,
            directory: std::sync::Arc::default(),
            people: PeopleAsk::default(),
            known_people: std::collections::HashMap::new(),
            tray: UploadTray::new("upload"),
            dialogs: None,
            transcript: None,
            lightbox: Self::new_lightbox(cx),
            _tray_preview: None,
            lightbox_handle: DialogHandle::new(false),
            lightbox_items: Vec::new(),
            lightbox_post: None,
            full_images: HashMap::new(),
            original_asked: None,
            editing: None,
            unseen: 0,
            list_width: Rc::default(),
            permalink: None,
            _permalink_task: None,
            link: Default::default(),
            _link_task: None,
            pending_jump: None,
            jump_asked: None,
            selection: None,
            selection_before_menu: None,
            selected_at: Default::default(),
            picking: None,
            history: History::default(),
            first_load: FirstLoad::default(),
            list_focus: cx.focus_handle(),
            delete: DialogHandle::new(false),
            source: DialogHandle::new(false),
            source_body: None,
            source_wide: false,
            deleting: None,
            deleting_picked: Vec::new(),
            me: me.into(),
            draft_len: 0,
            writing_seen: None,
            window_active: window.is_window_active(),
            in_view: true,
            send_grace: Default::default(),
            draft_words: 0,
            previewing: false,
            bookmarks_open: false,
            draft: Default::default(),
            _draft_task: None,
            pending_seq: 0,
            open_at_end: false,
            wait_for_newest: None,
            composer_cap: px(320.),
            away: crate::preview::connection() != crate::main_window::ConnectionState::Online,
            offline: crate::preview::connection() == crate::main_window::ConnectionState::Offline,
            connected: crate::preview::enabled(),
            profile_cards: 0,
            draft_counter: cx.new(|_| DraftCounter::new()),
            transcript_gen: 0,
            profile_index: Rc::default(),
            split_controls: false,
            action_menus: Default::default(),
            menus_for: Default::default(),
            bookmarks,
            apps: Default::default(),
            slash: Default::default(),
            priority: crate::preview::composer_priority(),
            burn: false,
            schedule_dialog,
            jump_date,
            links_dialog,
            remind_dialog,
            remind_post: None,
            sent: Default::default(),
            _subscriptions: subscriptions,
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

    /// Puts the caret in the composer (Ctrl+Shift+L).
    pub fn focus_composer(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.composer
            .update(cx, |composer, cx| composer.focus(window, cx))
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
        }
        self.rows = Rc::new(model.as_ref().map(ChannelModel::rows).unwrap_or_default());
        let hidden = self.hidden(cx);
        if let Some(model) = model.as_ref() {
            self.shape_rows(model, hidden);
        }
        if switched {
            crate::apps::forget(cx.entity_id(), cx);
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
        self.refresh_header_menu(model.as_ref(), cx);
        let add_members = self.add_members_for.take();
        let count = self.rows.len();
        self.list = cx.new(|cx| transcript_list(count, cx));
        self.day_scroll_top = None;
        self.day_shown = false;
        self.day_hovered = false;
        self._day_hide = None;
        self.unseen = 0;
        self.editing = None;
        // Open at the "New messages" line when there is one, as Mattermost
        // does, so nothing unread scrolls past; the pill leads to the end.
        // A channel can open its own way (#1773).
        let at_end = std::mem::take(&mut self.open_at_end)
            || SettingsStore::try_global(cx).is_some_and(|store| {
                let settings = store.read(cx).get();
                model
                    .as_ref()
                    .and_then(|model| settings.opens_at_newest(&model.id))
                    .unwrap_or(settings.open_at_newest)
            });
        let divider = self.rows.iter().position(|row| *row == Row::NewMessages);
        if switched {
            self.mention_hops.clear();
            self.mention_hops_for = None;
        }
        if let Some(divider) = divider.filter(|_| !at_end) {
            // Something new since: the unread line wins over the old place.
            self.restore_position = None;
            self.list.update(cx, |list, cx| {
                list.scroll_to_item(divider, cx);
            });
        } else if let Some((post, offset)) = self.restore_position.clone()
            && let Some(row) = model
                .as_ref()
                .and_then(|model| post_row(model, &self.rows, &post))
        {
            self.restore_position = None;
            self.list.update(cx, |list, cx| {
                list.scroll_to_offset(
                    gpui_kit::ListOffset {
                        item_ix: row,
                        offset_in_item: offset,
                    },
                    cx,
                );
            });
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
            self.schedule_preview_arrivals(model.as_ref(), cx);
        }
        let placeholder = composer_placeholder(model.as_ref());
        self.composer.update(cx, |composer, cx| {
            composer.set_placeholder(placeholder, window, cx);
        });
        let key = model
            .as_ref()
            .map(|model| crate::composer_draft::DraftKey::channel(model.id.clone()));
        if self.draft.key() != key.as_ref() {
            self.switch_draft(key, window, cx);
            self.slash.reset();
        }
        self.model = model.map(Rc::new);
        self.sync_draft_counter(cx);
        self.refresh_mention_hops();
        self.take_private_reply(window, cx);
        self.watch_burns(cx);
        self.index_profiles();
        self.apply_pending_jump(cx);
        self.refresh_find();
        if let Some(id) = add_members {
            self.add_members_to(id, window, cx);
        }
        if !switched {
            self.follow_meanwhile(was_reading, cx);
        }
        self.notify_transcript(cx);
    }

    /// Keeps where the reader is in the open channel, for when they come
    /// back to it; at the newest message there is nothing to keep.
    fn remember_position(&mut self, cx: &App) {
        let Some(model) = self.model.as_ref() else {
            return;
        };
        let list = self.list.read(cx);
        let top = list.logical_scroll_top();
        let post = (list.is_scrolled_up() && !list.is_following_tail())
            .then(|| match self.rows.get(top.item_ix) {
                Some(Row::Post(index)) => model.posts.get(*index).map(|post| post.id.clone()),
                _ => None,
            })
            .flatten();
        match post {
            Some(post) => {
                self.read_positions
                    .insert(model.id.clone(), (post, top.offset_in_item));
            }
            None => {
                self.read_positions.remove(&model.id);
            }
        }
    }

    /// Adds posts that arrived from the server to the end of the transcript
    /// without disturbing the scroll position. While the reader is scrolled
    /// up, the jump pill counts them as "N new messages".
    /// Scrolls to `post` and tints it as a permalink target for a few
    /// seconds (PLAN §4.2). When the post is not in the transcript, the
    /// jump waits for the channel or page that carries it; once the channel
    /// is loaded without it, `ChannelEvent::JumpMissing` asks sync for the
    /// posts around it.
    pub fn jump_to(&mut self, post: SharedString, cx: &mut Context<Self>) {
        self.jump_without_back(post, cx);
    }

    /// Keeps where the reader is for "Back" (#1506), before following a
    /// link to another message in this channel; the window calls it
    /// before the jump, which may reload the channel first.
    pub fn mark_jump_start(&mut self, cx: &App) {
        self.jumped_from = self.shown_posts.then(|| self.here(cx)).flatten();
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
            .find_map(|(at, row)| match row {
                Row::Post(index) => model.posts.get(*index).map(|post| {
                    let offset = if at == top.item_ix {
                        top.offset_in_item
                    } else {
                        Pixels::default()
                    };
                    JumpedFrom::Post(post.id.clone(), offset)
                }),
                _ => None,
            })
    }

    /// The mentions pill (#1513): goes to the next unread mention and
    /// tints it. The first hop keeps the place to come back to; later ones
    /// leave it.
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
            .and_then(|divider| self.rows.get(divider + 1))
            .and_then(|row| match row {
                Row::Post(index) => model.posts.get(*index),
                _ => None,
            })
            .map(|post| SharedString::from(format!("{}:{}", model.id, post.id)));
        if first_unread.is_none() {
            self.mention_hops.clear();
        } else if self.mention_hops_for != first_unread {
            self.mention_hops = unread_mentions(Some(model), &self.rows);
        } else if !self.mention_hops.is_empty() {
            // Only a previously gathered list can contain deleted mentions.
            // Check all pending hops in one pass without restoring seen ones.
            let mut missing: HashSet<_> = self.mention_hops.iter().cloned().collect();
            for row in self.rows.iter() {
                if let Row::Post(index) = row
                    && let Some(post) = model.posts.get(*index)
                    && missing.remove(&post.id)
                    && missing.is_empty()
                {
                    return;
                }
            }
            self.mention_hops.retain(|id| !missing.contains(id));
        }
        self.mention_hops_for = first_unread;
    }

    fn next_mention(&mut self, cx: &mut Context<Self>) {
        if self.mention_hops.is_empty() {
            return;
        }
        let post = self.mention_hops.remove(0);
        if self.jumped_from.is_none() {
            self.mark_jump_start(cx);
        }
        self.jump_without_back(post, cx);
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
        let above = post_row(self.model.as_ref()?, &self.rows, next).is_some_and(|row| row < top);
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
            .child(
                lucide(if above {
                    LucideIcon::ArrowUp
                } else {
                    LucideIcon::ArrowDown
                })
                .size(theme.space(3.5))
                .text_color(theme.colors.secondary_foreground),
            )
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
            cx.emit(ChannelEvent::Notice(notice));
            return;
        };
        if self.jumped_from.is_none() {
            self.mark_jump_start(cx);
        }
        self.jump_without_back(post, cx);
    }

    /// Scrolls back to the "New messages" line (#1554), keeping the place
    /// for "Back".
    pub fn jump_to_new_messages(&mut self, cx: &mut Context<Self>) {
        let Some(divider) = self.rows.iter().position(|row| *row == Row::NewMessages) else {
            cx.emit(ChannelEvent::Notice(t!("notice-no-new-messages")));
            return;
        };
        if self.jumped_from.is_none() {
            self.mark_jump_start(cx);
        }
        self.list
            .update(cx, |list, cx| list.scroll_to_item(divider, cx));
        self.notify_transcript(cx);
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
            Some(next) => cx.emit(ChannelEvent::MarkUnread(next)),
            None if self.history.at_end => cx.emit(ChannelEvent::MarkRead),
            // Newer messages exist but are not loaded: which one comes
            // next is not known here.
            None => cx.emit(ChannelEvent::Notice(t!("notice-read-to-here-load"))),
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
            JumpedFrom::Post(post, offset) => {
                let row = self
                    .model
                    .as_ref()
                    .and_then(|model| post_row(model, &self.rows, &post));
                match row {
                    Some(row) => {
                        self.list.update(cx, |list, cx| {
                            list.scroll_to_offset(
                                gpui_kit::ListOffset {
                                    item_ix: row,
                                    offset_in_item: offset,
                                },
                                cx,
                            );
                        });
                    }
                    // Out of the loaded page: load it, as a jump does.
                    None => self.jump_without_back(post, cx),
                }
            }
        }
        self.notify_transcript(cx);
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

    fn jump_without_back(&mut self, post: SharedString, cx: &mut Context<Self>) {
        let row = self.rows.iter().position(|row| {
            matches!(row, Row::Post(index)
                if self.model.as_ref().is_some_and(|m| m.posts[*index].id == post))
        });
        let Some(row) = row else {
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
        self.list
            .update(cx, |list, cx| list.scroll_to_item(row, cx));
        self.permalink = Some(post);
        self._permalink_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(4))
                .await;
            this.update(cx, |this, cx| {
                this.permalink = None;
                this.notify_transcript(cx);
            })
            .ok();
        }));
        self.notify_transcript(cx);
    }

    fn apply_pending_jump(&mut self, cx: &mut Context<Self>) {
        if let Some(post) = self.pending_jump.clone() {
            self.jump_to(post, cx);
        }
    }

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
            .filter(|post| !post.mine && !matches!(post.kind, PostKind::System { .. }))
            .count();
        let from = model.posts.len();
        model.posts.extend(posts);
        // Sync's first posts for a channel it had none of come as a patch.
        crate::perf::channel_shown(Some(&model.id), model.loading, model.posts.len());
        let before = self.rows.len();
        model.extend_rows(Rc::make_mut(&mut self.rows), from);
        if hide.any() {
            drop_hidden_rows(Rc::make_mut(&mut self.rows), &model.posts, hide);
        }
        // Only the new rows fold (#1724): nothing already shown moves.
        if !hide.integrations {
            let rows = Rc::make_mut(&mut self.rows);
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
        self.apply_pending_jump(cx);
        self.refresh_find();
        self.keep_permalink(cx);
        self.notify_transcript(cx);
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
        let row = self.rows.iter().position(|row| {
            matches!(row, Row::Post(index)
                if self.model.as_ref().is_some_and(|m| m.posts[*index].id == post))
        });
        match row {
            Some(row) => {
                self.list
                    .update(cx, |list, cx| list.scroll_to_item(row, cx));
            }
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
        let hide = self.hidden(cx);
        let Some(model) = self.model.as_mut().map(Rc::make_mut) else {
            return;
        };
        let before = self.rows.len();
        if model.prepend_posts(posts) == 0 {
            self.list
                .update(cx, |list, cx| list.remeasure_items(0..1, cx));
            self.notify_transcript(cx);
            return;
        }
        self.rows = Rc::new(model.rows());
        shape(
            Rc::make_mut(&mut self.rows),
            &model.posts,
            hide,
            &self.unfolded,
        );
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
        self.notify_transcript(cx);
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
        self.history = History {
            at_start,
            at_end,
            loading: false,
            loading_newer: false,
            failed: failed && !newer,
            failed_newer: failed && newer,
        };
        let last = self.rows.len();
        // After the jump pill, sync's latest posts arrive as a patch that
        // swaps every row, so the scroll goes to the end here.
        let to_end = at_end && std::mem::take(&mut self.open_at_end);
        self.list.update(cx, |list, cx| {
            list.remeasure_items(0..1, cx);
            list.remeasure_items(last.saturating_sub(1)..last, cx);
            if to_end {
                list.scroll_to_end(cx);
            }
        });
        self.notify_transcript(cx);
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
        let last = self.rows.len();
        self.list.update(cx, |list, cx| {
            list.remeasure_items(last.saturating_sub(1)..last, cx)
        });
        self.notify_transcript(cx);
        cx.notify();
    }

    /// The connection went down or came back: waiting sends read "Will
    /// send when back online" meanwhile (#195).
    pub fn set_away(&mut self, away: bool, cx: &mut Context<Self>) {
        if self.away != away {
            self.away = away;
            self.list.update(cx, |list, cx| list.remeasure(cx));
            self.notify_transcript(cx);
        }
    }

    /// The banner went to or from "You're offline" (#163).
    /// Whether a server's sidebar is up; see [`ChannelView::empty`].
    pub fn set_connected(&mut self, connected: bool, cx: &mut Context<Self>) {
        if self.connected != connected {
            self.connected = connected;
            self.notify_transcript(cx);
        }
    }

    pub fn set_offline(&mut self, offline: bool) {
        self.offline = offline;
    }

    /// Offline, refuses an action that needs the server before anything
    /// changes here, and asks the window to say so; `true` when refused.
    fn refused_offline(&self, action: &'static str, cx: &mut Context<Self>) -> bool {
        if self.offline {
            cx.emit(ChannelEvent::Offline(action));
        }
        self.offline
    }

    fn revealed_burns(&self) -> Vec<(SharedString, i64)> {
        self.model
            .as_ref()
            .map(|model| crate::burn::revealed(&model.posts))
            .unwrap_or_default()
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
            .filter_map(|(at, row)| match row {
                Row::Post(index) => model
                    .posts
                    .get(*index)
                    .is_some_and(|post| matches!(post.burn, Some(Burn::Revealed { .. })))
                    .then_some(at),
                _ => None,
            })
            .collect();
        self.list.update(cx, |list, cx| {
            for row in rows {
                list.remeasure_items(row..row + 1, cx);
            }
        });
        self.notify_transcript(cx);
    }

    fn watch_burns(&mut self, cx: &mut Context<Self>) {
        let counting = self.revealed_burns();
        self.burn_ticker.watch(
            &counting,
            cx,
            |this| &mut this.burn_ticker,
            Self::revealed_burns,
            Self::redraw_burns,
            |_, id, cx| cx.emit(ChannelEvent::Burn(crate::burn::BurnRequest::Expired(id))),
        );
    }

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
            write: !(model.archived
                || model.deactivated
                || model.rights.read_only
                || model.rights.remote_conversation
                || model.rights.no_shared_team),
            private_reply: !matches!(
                model.kind,
                ChannelKind::Direct { .. } | ChannelKind::Group { .. }
            ),
            ..place
        }
    }

    /// The post `id` in the model.
    fn shown_post(&self, id: &str) -> Option<&Post> {
        self.model.as_ref()?.posts.iter().find(|post| post.id == id)
    }

    /// The screen reader's notice that an edit in this channel can be
    /// undone, while it can.
    fn edit_undo_status(&self, cx: &App) -> Option<gpui_kit::AnyElement> {
        crate::edit_undo::offered_post(cx)
            .filter(|post| self.shown_post(post).is_some())
            .map(|_| crate::edit_undo::status("composer.edit-undo"))
    }

    /// Undo edit (`edit_undo`) from an empty composer: takes back the edit
    /// just saved when its message is in this channel. Returns whether it
    /// did.
    fn undo_edit_here(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(post) = crate::edit_undo::offered_post(cx)
            .filter(|post| self.draft_len == 0 && self.shown_post(post).is_some())
        else {
            return false;
        };
        // Putting the text back may redraw this view, which is busy here.
        window.defer(cx, move |_, cx| crate::edit_undo::undo(&post, cx));
        true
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
        self.notify_transcript(cx);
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
            cx.on_next_frame(window, |this, _, cx| this.notify_transcript(cx));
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
        let last = self.rows.len();
        let view = cx.entity().downgrade();
        cx.defer(move |cx| {
            view.update(cx, |this, cx| {
                this.list.update(cx, |list, cx| {
                    list.remeasure_items(last.saturating_sub(1)..last, cx)
                });
                this.notify_transcript(cx);
            })
            .ok();
        });
    }

    /// The next unread channel, unless the reader turned its link off.
    fn offered_unread(&self, cx: &App) -> Option<&NextUnread> {
        let shown =
            SettingsStore::try_global(cx).is_none_or(|store| store.read(cx).get().next_unread_link);
        self.next_unread.as_ref().filter(|_| shown)
    }

    /// The bottom row of the transcript: nothing while it runs to the newest
    /// post, otherwise the newer page's progress.
    fn newer_row(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let first_load = self
            .history
            .at_end
            .then_some(self.first_load)
            .filter(|load| *load != FirstLoad::Fine);
        if self.history.at_end && first_load.is_none() {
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
                (_, count) => {
                    t!(
                        "chan-next-unread-elsewhere-mentions",
                        place = name,
                        count = count
                    )
                }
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
                    "channel.next-unread.tip",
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
                                .child(
                                    lucide(LucideIcon::ArrowDown)
                                        .size(scaled(&theme, metrics::ICON_SMALL))
                                        .text_color(theme.colors.muted_foreground),
                                )
                                .child(label)
                                .on_click(cx.listener(|_, _, _, cx| {
                                    cx.emit(ChannelEvent::OpenNextUnread);
                                })),
                        ),
                ))
                .into_any_element();
        }
        let row = div()
            .flex()
            .items_center()
            .justify_center()
            .gap(theme.space(2.))
            .px(scaled(&theme, metrics::GUTTER))
            .py(theme.space(3.))
            .text_size(theme.text(12.))
            .text_color(theme.colors.muted_foreground);
        if self.history.loading_newer || first_load == Some(FirstLoad::Trying) {
            row.child(
                Spinner::new("channel.newer.spinner")
                    .label(t!("chan-loading-newer"))
                    .size(gpui_kit::px(14.)),
            )
            .child(t!("chan-loading-newer-text"))
            .into_any_element()
        } else if self.history.failed_newer || first_load.is_some() {
            row.child(t!("chan-newer-failed"))
                .child(
                    div().debug_selector(|| "channel.newer.retry".into()).child(
                        Button::new("channel.newer.retry")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .label(t!("chan-retry"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if first_load.is_some() {
                                    return this.load_again(cx);
                                }
                                this.history.failed_newer = false;
                                this.request_newer(cx);
                            })),
                    ),
                )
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
                this.notify_transcript(cx);
            })
            .ok();
        });
    }

    /// The top row of the transcript.
    fn history_row(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let row = div()
            .flex()
            .items_center()
            .justify_center()
            .gap(theme.space(2.))
            .px(scaled(&theme, metrics::GUTTER))
            .py(theme.space(3.))
            .text_size(theme.text(12.))
            .text_color(theme.colors.muted_foreground);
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
                    Button::new("channel.history.retry")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .label(t!("chan-retry"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.history.failed = false;
                            this.request_older(cx);
                        })),
                )
                .into_any_element()
        } else if self.history.at_start {
            match self.model.clone() {
                Some(channel) => Self::channel_intro(&channel, cx).into_any_element(),
                None => row
                    .child(t!(
                        "chan-start-of",
                        name = t!("chan-the-channel").to_string()
                    ))
                    .into_any_element(),
            }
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
        let direct = group || matches!(channel.kind, ChannelKind::Direct { .. });
        // A direct message opens on the person, as in Mattermost.
        let person = match channel.kind {
            ChannelKind::Direct { .. } => channel.person.clone(),
            _ => None,
        };
        let (glyph, start) = if direct {
            (
                LucideIcon::MessageSquare,
                if group {
                    let account = cx
                        .try_global::<crate::channel_settings::NotifyDefaults>()
                        .map(|defaults| defaults.desktop);
                    let note = group_notice(channel.muted, channel.notifications.desktop, account);
                    format!(
                        "{} {note}",
                        t!("chan-intro-group", name = channel.name.to_string())
                    )
                    .into()
                } else {
                    t!("chan-intro-direct", name = channel.name.to_string())
                },
            )
        } else {
            (
                if matches!(channel.kind, ChannelKind::Private) {
                    LucideIcon::Lock
                } else {
                    LucideIcon::Hash
                },
                {
                    let name = format!("#{}", channel.name);
                    let handle = channel
                        .link
                        .as_deref()
                        .and_then(|link| link.trim_end_matches('/').rsplit('/').next());
                    match handle {
                        Some(crate::sidebar::DEFAULT_CHANNEL) => {
                            t!("chan-start-of-default", name = name)
                        }
                        Some(OFF_TOPIC) => t!("chan-start-of-off-topic", name = name),
                        _ if matches!(channel.kind, ChannelKind::Private) => {
                            t!("chan-start-of-private", name = name)
                        }
                        _ => t!("chan-start-of-public", name = name),
                    }
                },
            )
        };
        let action = |id: &'static str, icon: LucideIcon, label: SharedString| {
            Button::new(id)
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Sm)
                .aria_label(label.clone())
                .child(
                    lucide(icon)
                        .size(scaled(&theme, metrics::ICON_SMALL))
                        .text_color(theme.colors.muted_foreground),
                )
                .child(label)
        };
        let mut actions = Vec::new();
        let favorite = channel.favorite;
        actions.push(
            action(
                "channel.intro.favorite",
                LucideIcon::Star,
                if favorite {
                    t!("chan-remove-favorite")
                } else {
                    t!("chan-add-favorite")
                },
            )
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(ChannelEvent::ToggleFavorite(!favorite));
            }))
            .into_any_element(),
        );
        if group || (!direct && channel.rights.members) {
            actions.push(
                action(
                    "channel.intro.add-members",
                    LucideIcon::UserPlus,
                    t!("chan-add-members"),
                )
                .on_click(cx.listener(|this, _, window, cx| this.open_add_members(window, cx)))
                .into_any_element(),
            );
        }
        // Anyone in a conversation may set its header.
        if channel.header.is_none() && (direct || channel.rights.edit) {
            actions.push(
                action(
                    "channel.intro.header",
                    LucideIcon::Pencil,
                    t!("chan-intro-set-header"),
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.edit_channel(ChannelField::Header, window, cx)
                }))
                .into_any_element(),
            );
        }
        actions.push(
            action(
                "channel.intro.notifications",
                LucideIcon::Bell,
                t!("chan-intro-notifications"),
            )
            .on_click(cx.listener(|this, _, window, cx| this.open_notifications(window, cx)))
            .into_any_element(),
        );
        div()
            .px(scaled(&theme, metrics::GUTTER))
            .pt(theme.space(8.))
            .pb(theme.space(4.))
            .flex()
            .flex_col()
            .gap(theme.space(2.))
            .when_some(person.clone(), |intro, person| {
                intro.child(crate::avatars::with_picture(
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
                div()
                    .flex()
                    .items_center()
                    .gap(theme.space(2.))
                    .type_style(style::TITLE, &theme)
                    .text_color(theme.colors.foreground)
                    .when(person.is_none(), |title| {
                        title.child(
                            lucide(glyph)
                                .size(scaled(&theme, metrics::ICON))
                                .text_color(theme.colors.muted_foreground),
                        )
                    })
                    .child(channel.name.clone())
                    .children(
                        person
                            .as_ref()
                            .and_then(|person| person.tag)
                            .map(|tag| crate::profile::author_tag(tag, cx)),
                    ),
            )
            .when_some(
                channel.created.clone().filter(|_| !direct),
                |intro, created| {
                    intro.child(
                        div()
                            .type_style(style::META, &theme)
                            .text_color(theme.colors.muted_foreground)
                            .child(created),
                    )
                },
            )
            .child(
                div()
                    .type_style(style::UI, &theme)
                    .text_color(theme.colors.muted_foreground)
                    .child(start),
            )
            .when_some(
                channel.purpose.clone().filter(|_| !direct),
                |intro, purpose| {
                    intro.child(
                        div()
                            .type_style(style::UI, &theme)
                            .text_color(theme.colors.foreground)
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
        if ids.is_empty() {
            return;
        }
        let hide = self.hidden(cx);
        let Some(model) = self.model.as_mut().map(Rc::make_mut) else {
            return;
        };
        let before = model.row_keys(&self.rows);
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
        self.rows = Rc::new(model.rows());
        shape(
            Rc::make_mut(&mut self.rows),
            &model.posts,
            hide,
            &self.unfolded,
        );
        let (range, count) = changed_rows(&before, &model.row_keys(&self.rows));
        let rows = self.rows.len();
        self.list.update(cx, |list, cx| {
            if !list.splice(range.clone(), count, cx) {
                list.reset(rows, cx);
            }
        });
        if self
            .editing
            .as_ref()
            .is_some_and(|editing| ids.contains(&editing.post))
        {
            self.editing = None;
        }
        self.refresh_find();
        self.notify_transcript(cx);
    }

    /// Removes a post the server deleted. Only its rows leave the list, so
    /// the scroll and the New messages line stay where they were (#164).
    pub fn remove_post(&mut self, id: &SharedString, _window: &mut Window, cx: &mut Context<Self>) {
        self.remove_posts(std::slice::from_ref(id), cx);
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
        if self
            .editing
            .as_ref()
            .is_some_and(|editing| gone.contains(&editing.post))
        {
            self.editing = None;
        }
        self.refresh_find();
        self.notify_transcript(cx);
    }

    fn remove_run(&mut self, run: std::ops::Range<usize>, cx: &mut Context<Self>) {
        let hide = self.hidden(cx);
        let Some(model) = self.model.as_mut().map(Rc::make_mut) else {
            return;
        };
        let before = model.row_keys(&self.rows);
        model.posts.drain(run.clone());
        model.first_unread = model.first_unread.and_then(|first| {
            let first = if first >= run.end {
                first - run.len()
            } else {
                first.min(run.start)
            };
            (first < model.posts.len()).then_some(first)
        });
        self.rows = Rc::new(model.rows());
        shape(
            Rc::make_mut(&mut self.rows),
            &model.posts,
            hide,
            &self.unfolded,
        );
        let (range, count) = changed_rows(&before, &model.row_keys(&self.rows));
        let rows = self.rows.len();
        self.refresh_mention_hops();
        self.list.update(cx, |list, cx| {
            if !list.splice(range.clone(), count, cx) {
                list.reset(rows, cx);
            }
        });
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
    fn schedule_preview_arrivals(&self, model: Option<&ChannelModel>, cx: &mut Context<Self>) {
        let Some(id) = model.map(|model| model.id.clone()) else {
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
        if let Some(model) = self.model.as_mut().map(Rc::make_mut) {
            model.favorite = favorite;
            self.rebuild_header_menu(cx);
            cx.notify();
        }
    }

    /// The name's menu labels favorite and mute by the current state.
    pub(crate) fn rebuild_header_menu(&mut self, cx: &mut Context<Self>) {
        let model = self.model.clone();
        self.refresh_header_menu(model.as_deref(), cx);
    }

    /// Sync loaded the channel's header, purpose and counts; the scroll
    /// stays where it is.
    /// Someone renamed the open channel: the header and the composer's
    /// placeholder take the new name, and the scroll stays.
    pub fn rename(&mut self, name: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let Some(model) = self.model.as_mut().map(Rc::make_mut) else {
            return;
        };
        model.name = name;
        let placeholder = composer_placeholder(Some(model));
        self.composer.update(cx, |composer, cx| {
            composer.set_placeholder(placeholder, window, cx);
        });
        self.notify_transcript(cx);
    }

    pub fn set_details(&mut self, details: crate::live::Details, cx: &mut Context<Self>) {
        if let Some(model) = self.model.as_mut().map(Rc::make_mut) {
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
                let model = self.model.clone();
                self.refresh_header_menu(model.as_deref(), cx);
            }
            self.notify_transcript(cx);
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
        if self
            .model
            .as_ref()
            .is_some_and(|model| (model.muted, model.notifications) != (muted, notifications))
            && let Some(model) = self.model.as_mut().map(Rc::make_mut)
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
        // Compare before `make_mut`, which copies a shared model (#790).
        if self
            .model
            .as_ref()
            .is_some_and(|model| model.typing != names)
            && let Some(model) = self.model.as_mut().map(Rc::make_mut)
        {
            model.typing = names;
            cx.notify();
        }
    }

    /// Profiles for the avatar card and `@` autocomplete, as sync learns
    /// of people.
    pub fn set_profiles(&mut self, profiles: Vec<UserProfile>, cx: &mut Context<Self>) {
        // Compare before `make_mut`, which copies a shared model (#790).
        if self
            .model
            .as_ref()
            .is_some_and(|model| model.profiles != profiles)
            && let Some(model) = self.model.as_mut().map(Rc::make_mut)
        {
            model.profiles = profiles;
            self.index_profiles();
            self.notify_transcript(cx);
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
            // The first of two people with one name, as a scan found.
            index.entry(profile.display_name.clone()).or_insert(at);
        }
        self.profile_index = Rc::new(index);
    }

    /// The channel's admins, once its full member list loaded (#208).
    /// The unread channel to offer at the end of this one (#1857); the
    /// window passes it as the sidebar changes.
    pub fn set_next_unread(&mut self, next: Option<NextUnread>, cx: &mut Context<Self>) {
        if self.next_unread != next {
            self.next_unread = next;
            let last = self.rows.len();
            if last > 0 {
                self.list
                    .update(cx, |list, cx| list.remeasure_items(last - 1..last, cx));
            }
            self.notify_transcript(cx);
        }
    }

    pub fn set_admins(&mut self, admins: Vec<SharedString>, cx: &mut Context<Self>) {
        // Compare before `make_mut`, which copies a shared model (#790).
        // Admins come with the full member list alone, which the
        // mistyped mention check needs (#1853).
        if self
            .model
            .as_ref()
            .is_some_and(|model| model.admins != admins || !model.members_loaded)
            && let Some(model) = self.model.as_mut().map(Rc::make_mut)
        {
            model.admins = admins;
            model.members_loaded = true;
            self.notify_transcript(cx);
        }
    }

    /// Sync or the info pane muted or unmuted the channel.
    pub fn set_muted(&mut self, muted: bool, cx: &mut Context<Self>) {
        if let Some(model) = self.model.as_mut().map(Rc::make_mut) {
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

    /// Undo send (#1489): the taken-back message goes back into the
    /// composer, ahead of anything typed since.
    pub fn put_back(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        put_back_into(&self.composer, text, window, cx);
    }

    /// Puts text at the caret and focuses the composer, for "Mention" on a
    /// profile card and for a character typed with focus outside it.
    pub fn insert_text(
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

    /// "Reply privately" (#1502): the post, or the part selected, goes
    /// to its author's direct message as a quote.
    fn reply_privately(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(post) = self.shown_post(id) else {
            return;
        };
        let (user_id, body) = (post.author_id.clone(), post.body.clone());
        let mut selected = crate::channel::selected_text(window, cx);
        if selected.trim().is_empty() {
            selected = std::mem::take(&mut self.menu_selection);
        }
        cx.emit(ChannelEvent::ReplyPrivately {
            user_id,
            post: id.to_string().into(),
            quote: quote_source(&body, &selected),
        });
    }

    /// Puts a private reply's quote in the composer once its direct
    /// message shows, after anything already drafted there.
    pub(crate) fn take_private_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.model.as_ref().map(|model| model.id.clone());
        let pending = cx
            .try_global::<ChannelQuote>()
            .and_then(|quote| quote.0.as_ref());
        if here.is_some()
            && pending.is_some_and(|(channel, _)| Some(channel) == here.as_ref())
            && let Some((_, quote)) = cx.global_mut::<ChannelQuote>().0.take()
        {
            self.add_quote(&quote, window, cx);
            return;
        }
        let person = self
            .model
            .as_ref()
            .filter(|model| matches!(model.kind, ChannelKind::Direct { .. }))
            .and_then(|model| model.person.as_ref())
            .map(|person| person.user_id.clone());
        let Some(person) = person else {
            return;
        };
        let pending = cx
            .try_global::<PrivateReply>()
            .and_then(|reply| reply.0.as_ref());
        if !pending.is_some_and(|(user_id, _)| *user_id == person) {
            return;
        }
        let Some((_, quote)) = cx.global_mut::<PrivateReply>().0.take() else {
            return;
        };
        self.add_quote(&quote, window, cx);
    }

    /// Puts `quote` after anything drafted, apart by a blank line, and
    /// focuses the composer.
    fn add_quote(&mut self, quote: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |composer, cx| {
            let existing = composer.value(cx).to_string();
            let end = existing.len();
            composer.set_selection(end..end, cx);
            let lead = if existing.trim().is_empty() || existing.ends_with("\n\n") {
                ""
            } else if existing.ends_with('\n') {
                "\n"
            } else {
                "\n\n"
            };
            composer.insert(format!("{lead}{quote}"), window, cx);
            composer.focus(window, cx);
        });
        let text = self.composer.read(cx).value(cx);
        self.draft_len = text.chars().count();
        self.draft_words = draft_words(&text, self.draft_len);
        self.sync_draft_counter(cx);
    }

    /// Quote: the post's Markdown, or the part of it selected, quoted, at
    /// the end of the composer.
    fn quote(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(body) = self.shown_post(id).map(|post| post.body.clone()) else {
            return;
        };
        let mut selected = crate::channel::selected_text(window, cx);
        if selected.trim().is_empty() {
            selected = std::mem::take(&mut self.menu_selection);
        }
        let body = quote_source(&body, &selected);
        self.composer.update(cx, |composer, cx| {
            let existing = composer.value(cx).to_string();
            let end = existing.len();
            composer.set_selection(end..end, cx);
            composer.insert(quoted(&existing, &body), window, cx);
            composer.focus(window, cx);
        });
    }

    fn max_post_size(&self) -> usize {
        self.model
            .as_ref()
            .map_or(DEFAULT_MAX_POST_SIZE, |channel| channel.max_post_size)
    }

    fn sync_draft_counter(&self, cx: &mut Context<Self>) {
        let (len, words, max) = (self.draft_len, self.draft_words, self.max_post_size());
        self.draft_counter
            .update(cx, |counter, cx| counter.set(len, words, max, cx));
    }

    pub(crate) fn notify_transcript(&mut self, cx: &mut Context<Self>) {
        self.transcript_gen = self.transcript_gen.wrapping_add(1);
        cx.notify();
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

    /// The server's `MaxFileSize`, for checking files before they upload.
    pub fn set_max_file_size(&mut self, bytes: u64) {
        self.tray.set_max_file_size(bytes);
    }

    /// Opens the file picker; in preview it fills the tray with fixtures
    /// instead, since no dialog can open there, and offers one file over
    /// the limit so the tray says why it stayed out.
    pub fn choose_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if crate::preview::enabled() {
            self.tray.extend(crate::preview::uploads());
            self.tray.admit(
                std::iter::once(crate::preview::oversize_upload())
                    .chain(crate::preview::empty_upload())
                    .collect(),
            );
            cx.notify();
            return;
        }
        crate::attachments::pick_files(window, cx, |this, files, cx| {
            this.add_sources(files, cx);
        });
    }

    /// Adds files to the tray and asks sync to upload them.
    pub fn add_paths(&mut self, paths: impl IntoIterator<Item = PathBuf>, cx: &mut Context<Self>) {
        self.add_sources(paths.into_iter().map(UploadSource::Path), cx);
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

    /// Adds what passes the size and count checks to the tray and asks
    /// sync to upload it; the tray says why the rest stayed out. Returns
    /// how many it took.
    pub(crate) fn add_sources(
        &mut self,
        sources: impl IntoIterator<Item = UploadSource>,
        cx: &mut Context<Self>,
    ) -> usize {
        if crate::priority::Features::read(cx).no_attachments {
            self.tray.refuse_all();
            cx.notify();
            return 0;
        }
        let uploads = self.tray.add(sources);
        let taken = uploads.len();
        for upload in uploads {
            cx.emit(ChannelEvent::Upload {
                id: upload.id,
                name: upload.name,
                source: upload.source,
            });
        }
        cx.notify();
        taken
    }

    /// Sync reports progress, completion or failure for a tray file; a
    /// send that waited on it goes once the last one is up.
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
            self.notify_transcript(cx);
            return;
        }
        if !self.tray.uploads().iter().any(|upload| upload.id == id) {
            // A file in another channel's draft.
            if let Some(save) = crate::composer_draft::DraftBook::set_upload_status(id, status, cx)
            {
                cx.emit(ChannelEvent::SaveDraft(save));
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
        cx.emit(ChannelEvent::CancelUpload(id.clone()));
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
            cx.emit(ChannelEvent::Upload {
                id: upload.id,
                name: upload.name,
                source: upload.source,
            });
        }
        self.list.update(cx, |list, cx| list.remeasure(cx));
        self.notify_transcript(cx);
    }

    fn retry_upload(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        self.tray.set_status(id, AttachmentStatus::Uploading(0.));
        cx.emit(ChannelEvent::RetryUpload(id.clone()));
        cx.notify();
    }

    /// Sends what the composer holds now, for a send that waited on uploads.
    fn send_queued(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).value(cx);
        // Slash commands and the channel-wide question were settled before
        // the send waited.
        self.send_confirmed(text, window, cx);
    }

    /// The image viewer, with a right-click menu for the image it shows.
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

    /// A right-click on the lightbox's image `index`: Copy image (a file's
    /// original, fetched if need be; a linked image as loaded), then what
    /// the file or link offers.
    fn lightbox_menu(
        &self,
        view: &gpui_kit::WeakEntity<Self>,
        index: usize,
        cx: &App,
    ) -> Vec<crate::ui::menu::MenuItem> {
        let post = self
            .lightbox_post
            .as_ref()
            .and_then(|id| self.shown_post(id));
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
                copy: post
                    .and_then(|post| {
                        post.embeds.iter().find_map(|embed| match embed {
                            crate::embeds::Embed::Image(image) if image.url == *url => {
                                image.loaded.clone()
                            }
                            _ => None,
                        })
                    })
                    .map(|image| {
                        let view = view.clone();
                        Rc::new(move |cx: &mut App| {
                            let image = image.clone();
                            view.update(cx, |_, cx| cx.emit(ChannelEvent::CopyLoadedImage(image)))
                                .ok();
                        }) as crate::post_row::MenuAction
                    }),
                download: None,
                public_link: None,
                address: Some(url.clone()),
            },
            Some(LightboxItem::Upload(_)) | None => return Vec::new(),
        };
        menu.items("post")
    }

    /// Opens the lightbox over the images of `post`, at image `index`:
    /// its image files first, then the images its message links to.
    fn open_lightbox(
        &mut self,
        post: SharedString,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((items, images)) = self.lightbox_images(&post, cx) else {
            return;
        };
        let files = items
            .iter()
            .filter_map(|item| match item {
                LightboxItem::File(id) => Some(id.clone()),
                LightboxItem::Link(_) | LightboxItem::Upload(_) => None,
            })
            .collect::<Vec<_>>();
        // Only this post's full-size images stay; the app still has the
        // others' bytes should their post open again.
        self.full_images.retain(|id, _| files.contains(id));
        self._tray_preview = None;
        self.original_asked = None;
        self.lightbox_items = items;
        self.lightbox_post = Some(post);
        self.lightbox
            .update(cx, |lightbox, cx| lightbox.set_images(images, index, cx));
        self.lightbox_handle.open(window, cx);
        if !files.is_empty() {
            cx.emit(ChannelEvent::ViewImages(files));
        }
        cx.notify();
    }

    /// Opens the lightbox at the image `url` that `post` links to, among
    /// the post's other images. One still loading opens in the browser.
    fn open_linked_image(
        &mut self,
        post: SharedString,
        url: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let index = self.lightbox_images(&post, cx).and_then(|(items, _)| {
            items
                .iter()
                .position(|item| *item == LightboxItem::Link(url.clone()))
        });
        match index {
            Some(index) => self.open_lightbox(post, index, window, cx),
            None => cx.open_url(&url),
        }
    }

    /// Opens the lightbox on the selected post's first image, from Enter
    /// (#152). Returns whether the post has one.
    fn open_selected_images(
        &mut self,
        post: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.lightbox_images(&post, cx).is_none() {
            return false;
        }
        self.open_lightbox(post, 0, window, cx);
        true
    }

    /// The images of `post` and their lightbox entries: its image files,
    /// full size where it has come, then the linked images sync has
    /// fetched.
    fn lightbox_images(
        &self,
        post: &SharedString,
        cx: &App,
    ) -> Option<(Vec<LightboxItem>, Vec<LightboxImage>)> {
        let post = self
            .model
            .as_ref()
            .and_then(|model| model.posts.iter().find(|p| &p.id == post))?;
        let mut caption = format!(
            "{} · {}",
            post.author,
            ClockFormat::current(cx).format(post.time)
        );
        // As the official viewer says where the image was shared; a direct
        // or group message's name is only the people in it.
        if let Some(model) = &self.model
            && matches!(model.kind, ChannelKind::Public | ChannelKind::Private)
        {
            caption.push_str(" · ");
            caption.push_str(&t!("lightbox-shared-in", channel = model.name.to_string()));
        }
        let caption: SharedString = caption.into();
        let mut items = Vec::new();
        let mut images: Vec<LightboxImage> = post
            .files
            .iter()
            .filter_map(|file| {
                let image = match self.full_images.get(&file.id) {
                    Some(full) => {
                        crate::decoded_images::source(full, crate::decoded_images::Fit::Full)
                    }
                    None => file.image()?,
                };
                items.push(LightboxItem::File(file.id.clone()));
                Some(
                    LightboxImage::new(image, file.name.clone())
                        .dimensions(file.width, file.height)
                        .caption(caption.clone()),
                )
            })
            .collect();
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
        (!images.is_empty()).then_some((items, images))
    }

    /// Sync fetched a file's full-size image; the lightbox swaps it in
    /// when it shows that file's post.
    pub fn set_full_image(
        &mut self,
        file_id: SharedString,
        image: Arc<gpui_kit::Image>,
        cx: &mut Context<Self>,
    ) {
        let showing = self
            .lightbox_items
            .contains(&LightboxItem::File(file_id.clone()));
        self.full_images.insert(file_id, image);
        if !showing {
            return;
        }
        let Some((_, images)) = self
            .lightbox_post
            .clone()
            .and_then(|post| self.lightbox_images(&post, cx))
        else {
            return;
        };
        self.lightbox.update(cx, |lightbox, cx| {
            // In place, so a zoom made meanwhile stays.
            lightbox.replace_images(images, cx);
        });
        cx.notify();
    }

    /// The lightbox, with Download for a file and Copy link and Open in
    /// browser for an image the message links to.
    fn lightbox(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.lightbox_handle.is_open() {
            return lightbox(
                "channel.lightbox",
                &self.lightbox_handle,
                &self.lightbox,
                Vec::new(),
                window,
                cx,
            );
        }
        let theme = UiTheme::read(cx).clone();
        let icon = |icon: LucideIcon| {
            lucide(icon)
                .size(theme.space(4.5))
                .text_color(gpui_kit::white())
        };
        // Test hooks for the buttons, which carry no selector of their own.
        let hook = |selector: &'static str, button: Button| {
            div()
                .debug_selector(move || selector.into())
                .child(button)
                .into_any_element()
        };
        let index = self.lightbox.read(cx).index();
        if crate::attachments::sharpen_lightbox(&self.lightbox, window, cx)
            && let Some(LightboxItem::File(id)) = self.lightbox_items.get(index)
            && self.original_asked.as_ref() != Some(id)
        {
            self.original_asked = Some(id.clone());
            cx.emit(ChannelEvent::ViewOriginal(id.clone()));
        }
        let actions: Vec<gpui_kit::AnyElement> = match self.lightbox_items.get(index).cloned() {
            Some(LightboxItem::File(id)) => {
                let link = id.clone();
                let mut actions = Vec::new();
                if crate::priority::Features::read(cx).public_links {
                    actions.push(hook(
                        "lightbox-public-link",
                        Button::new("channel.lightbox.public-link")
                            .size(ButtonSize::Icon)
                            .variant(ButtonVariant::Ghost)
                            .aria_label(t!("chan-copy-public-link"))
                            .child(icon(LucideIcon::Link))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(ChannelEvent::CopyPublicLink(link.clone()));
                            })),
                    ));
                }
                actions.push(hook(
                    "lightbox-download",
                    Button::new("channel.lightbox.open")
                        .size(ButtonSize::Icon)
                        .variant(ButtonVariant::Ghost)
                        .aria_label(t!("chan-download"))
                        .child(icon(LucideIcon::Download))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(ChannelEvent::OpenFile(id.clone()));
                        })),
                ));
                actions
            }
            Some(LightboxItem::Link(url)) => {
                let copy = url.clone();
                vec![
                    hook(
                        "lightbox-copy-link",
                        Button::new("channel.lightbox.copy-link")
                            .size(ButtonSize::Icon)
                            .variant(ButtonVariant::Ghost)
                            .aria_label(t!("chan-copy-link"))
                            .child(icon(LucideIcon::Link))
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                                    copy.to_string(),
                                ));
                            }),
                    ),
                    hook(
                        "lightbox-browser",
                        Button::new("channel.lightbox.browser")
                            .size(ButtonSize::Icon)
                            .variant(ButtonVariant::Ghost)
                            .aria_label(t!("chan-open-in-browser"))
                            .child(icon(LucideIcon::ExternalLink))
                            .on_click(move |_, _, cx| cx.open_url(&url)),
                    ),
                ]
            }
            Some(LightboxItem::Upload(id)) if self.tray.renamable(&id) => vec![hook(
                "lightbox-rename",
                Button::new("channel.lightbox.rename")
                    .size(ButtonSize::Icon)
                    .variant(ButtonVariant::Ghost)
                    .aria_label(t!("file-rename-title"))
                    .child(icon(LucideIcon::Pencil))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.lightbox_handle.close(window, cx);
                        this.ask_new_name(&id, window, cx);
                    })),
            )],
            Some(LightboxItem::Upload(_)) | None => Vec::new(),
        };
        lightbox(
            "channel.lightbox",
            &self.lightbox_handle,
            &self.lightbox,
            actions,
            window,
            cx,
        )
    }

    /// A tray chip with its remove and Retry wired to this view.
    fn upload_chip(&self, upload: &Upload, cx: &mut Context<Self>) -> Attachment {
        let (remove, retry) = (upload.id.clone(), upload.id.clone());
        let (open, rename) = (upload.id.clone(), upload.id.clone());
        let renamable = self.tray.renamable(&upload.id);
        upload
            .chip(
                "upload",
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
        self.lightbox_post = None;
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
        cx.emit(ChannelEvent::CancelUpload(renamed.id.clone()));
        cx.emit(ChannelEvent::Upload {
            id: upload.id,
            name: upload.name,
            source: upload.source,
        });
        self.schedule_draft_save(cx);
        cx.notify();
    }

    /// Puts the composer on `key`'s draft, saving the one it leaves.
    fn switch_draft(
        &mut self,
        key: Option<crate::composer_draft::DraftKey>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self._draft_task = None;
        let left = self
            .draft
            .switch(key, &self.composer, &mut self.tray, Some(window), cx);
        if let Some(left) = left {
            cx.emit(ChannelEvent::SaveDraft(left));
        }
        let text = self.composer.read(cx).value(cx);
        self.draft_len = text.chars().count();
        self.draft_words = draft_words(&text, self.draft_len);
        self.sync_draft_counter(cx);
        self.link = Default::default();
        self._link_task = None;
    }

    /// Saves the draft once typing pauses (#114).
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
            cx.emit(ChannelEvent::SaveDraft(save));
        }
    }

    pub(crate) fn draft_files_match(
        &self,
        key: &crate::composer_draft::DraftKey,
        expected: &[SharedString],
    ) -> bool {
        self.draft.files_match(key, &self.tray, expected)
    }

    /// The channel's draft changed elsewhere; the composer follows unless
    /// the user has typed since it was saved.
    #[cfg(test)]
    pub(crate) fn composer_for_tests(&self) -> &Entity<ComposerState> {
        &self.composer
    }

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
            let text = self.composer.read(cx).value(cx);
            self.draft_len = text.chars().count();
            self.draft_words = draft_words(&text, self.draft_len);
            self.sync_draft_counter(cx);
            cx.notify();
        }
    }

    /// Follows the draft's first link: a new one is asked about after a
    /// pause in typing, so a link being typed is not asked about letter by
    /// letter.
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
            this.update(cx, |_, cx| cx.emit(ChannelEvent::PreviewLink(url)))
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

    /// Appends the text as a pending post by the current user, clears the
    /// composer and tells sync (PLAN §4.3: optimistic send through the
    /// outbox). Blank text and text over the limit stay in the composer.
    fn send(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.remind_send = self.remind_next.take().or_else(|| {
            // A question asks for an answer (#2039).
            let on = SettingsStore::try_global(cx)
                .is_some_and(|store| store.read(cx).get().remind_questions);
            (on && outgoing::asks_question(&text)).then(|| {
                let now = crate::clock::now();
                crate::nudges::default_after(&now, cx).due_ms(&now)
            })
        });
        self.also_send = self.also_next.take();
        crate::composer_history::record(&text, cx);
        self.sent.reset();
        if self.run_slash(&text, window, cx) {
            return;
        }
        if let Some((add, emoji)) = reaction_shortcut(&text, cx)
            && let Some(post) = latest_reactable(self.model.iter().flat_map(|m| m.posts.iter()))
        {
            let id = post.id.clone();
            if add != has_my_reaction(post, &emoji) {
                self.toggle_reaction(id, emoji, cx);
            }
            self._draft_task = None;
            if let Some(cleared) = self.draft.sent(cx) {
                cx.emit(ChannelEvent::SaveDraft(cleared));
            }
            self.composer
                .update(cx, |composer, cx| composer.set_value("", window, cx));
            self.draft_len = 0;
            self.draft_words = 0;
            self.sync_draft_counter(cx);
            return;
        }
        // `s/old/new/` fixes the last message instead of posting (#1501);
        // with nothing to fix it goes out as written.
        // Only with the newest messages loaded, so "last" means last.
        if self.tray.is_empty()
            && self.history.at_end
            && let Some((id, body)) = substitution_edit(
                self.model.iter().flat_map(|m| m.posts.iter()),
                &text,
                self.max_post_size(),
                cx,
            )
        {
            if self.refused_offline("edit", cx) {
                return;
            }
            self.mutate_post(
                &id,
                |post| {
                    post.body = body.clone();
                    post.edited = true;
                },
                cx,
            );
            cx.emit(ChannelEvent::SaveEdit {
                post: id,
                text: body,
                file_ids: None,
                uploads: Vec::new(),
            });
            self._draft_task = None;
            if let Some(cleared) = self.draft.sent(cx) {
                cx.emit(ChannelEvent::SaveDraft(cleared));
            }
            self.composer
                .update(cx, |composer, cx| composer.set_value("", window, cx));
            self.draft_len = 0;
            self.draft_words = 0;
            self.sync_draft_counter(cx);
            return;
        }
        if self.guarded(cx) {
            self.held_send = Some(text);
            self.held_schedule = None;
            self.send_guard.open(window, cx);
            return;
        }
        self.send_past_guard(text, window, cx);
    }

    /// Whether the user asked to confirm each message here (#1669).
    pub(super) fn guarded(&self, cx: &App) -> bool {
        self.model.as_ref().is_some_and(|model| {
            SettingsStore::global(cx)
                .read(cx)
                .get()
                .guards_in(&model.id, model.guests > 0 || model.shared)
        })
    }

    /// Sends past "Send to this channel?": the secret check, then the
    /// rest.
    pub(super) fn send_past_guard(
        &mut self,
        text: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if SettingsStore::global(cx).read(cx).get().secret_check && mentions_secret(&text) {
            self.held_send = Some(text);
            self.held_schedule = None;
            self.secret_check.open(window, cx);
            return;
        }
        self.send_past_secret(text, window, cx);
    }

    /// Whether the user hid bot and integration posts here (#1678).
    fn integrations_hidden(&self, cx: &App) -> bool {
        self.model.as_ref().is_some_and(|model| {
            SettingsStore::try_global(cx).is_some_and(|store| {
                store
                    .read(cx)
                    .get()
                    .integrations_hidden
                    .iter()
                    .any(|id| *id == *model.id)
            })
        })
    }

    /// Whether this channel's previews start collapsed (#1718).
    fn previews_collapsed_here(&self, cx: &App) -> bool {
        self.model.as_ref().is_some_and(|model| {
            SettingsStore::try_global(cx).is_some_and(|store| {
                store
                    .read(cx)
                    .get()
                    .previews_collapsed_in
                    .iter()
                    .any(|id| *id == *model.id)
            })
        })
    }

    /// While recent times show as "5 min" (#1805), redraws every
    /// half minute so they count on.
    fn watch_relative_times(&mut self, cx: &mut Context<Self>) {
        let on =
            SettingsStore::try_global(cx).is_some_and(|store| store.read(cx).get().relative_times);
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
                if this
                    .update(cx, |this, cx| this.notify_transcript(cx))
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    /// How messages show in this channel (#1804).
    fn set_display_here(&mut self, display: Option<MessageDisplay>, cx: &mut Context<Self>) {
        let Some(id) = self.model.as_ref().map(|model| model.id.to_string()) else {
            return;
        };
        SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(cx, |settings| settings.set_display_in(&id, display))
        });
        self.rebuild_header_menu(cx);
        self.notify_transcript(cx);
    }

    /// Where this channel opens when unread (#1773).
    fn set_opens_at(&mut self, newest: Option<bool>, cx: &mut Context<Self>) {
        let Some(id) = self.model.as_ref().map(|model| model.id.to_string()) else {
            return;
        };
        SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(cx, |settings| settings.set_opens_at(&id, newest))
        });
        self.rebuild_header_menu(cx);
    }

    /// "Collapse previews here" (#1718): this channel's link previews
    /// start collapsed, or follow the account's default again. The
    /// settings change remeasures every row.
    fn toggle_previews_here(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.model.as_ref().map(|model| model.id.to_string()) else {
            return;
        };
        let collapse = !self.previews_collapsed_here(cx);
        SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(cx, |settings| {
                settings.previews_collapsed_in.retain(|other| *other != id);
                if collapse {
                    settings.previews_collapsed_in.push(id.clone());
                }
            })
        });
        self.rebuild_header_menu(cx);
        self.notify_transcript(cx);
    }

    /// How many loaded posts hiding bot and integration posts leaves out.
    fn integration_posts(&self) -> usize {
        self.model.as_ref().map_or(0, |model| {
            model
                .posts
                .iter()
                .filter(|post| hides_as_integration(post))
                .count()
        })
    }

    /// Shapes the freshly built rows for `model`: hidden rows out, runs of
    /// bot posts folded.
    fn shape_rows(&mut self, model: &ChannelModel, hidden: Hidden) {
        shape(
            Rc::make_mut(&mut self.rows),
            &model.posts,
            hidden,
            &self.unfolded,
        );
    }

    /// Opens the folded run starting at post `first` (#1724).
    fn unfold(&mut self, first: SharedString, cx: &mut Context<Self>) {
        let Some(model) = self.model.clone() else {
            return;
        };
        if !self.unfolded.insert(first) {
            return;
        }
        let before = model.row_keys(&self.rows);
        self.rows = Rc::new(model.rows());
        let hidden = self.hidden(cx);
        self.shape_rows(&model, hidden);
        let (range, count) = changed_rows(&before, &model.row_keys(&self.rows));
        let total = self.rows.len();
        self.selection = None;
        self.refresh_mention_hops();
        self.list.update(cx, |list, cx| {
            let after = range.start + count;
            if list.splice(range, count, cx) {
                // The post after the fold joins its group again.
                list.remeasure_items(after..(after + 1).min(total), cx);
            } else {
                list.reset(total, cx);
            }
        });
        self.notify_transcript(cx);
    }

    /// What the user hid in this channel (#1678, #1722).
    fn hidden(&self, cx: &App) -> Hidden {
        Hidden {
            integrations: self.integrations_hidden(cx),
            activity: self.activity_hidden(cx),
            changes: self.changes_hidden(cx),
        }
    }

    /// Whether the user hid header, purpose and name change notes here
    /// (#1758).
    fn changes_hidden(&self, cx: &App) -> bool {
        self.model.as_ref().is_some_and(|model| {
            SettingsStore::try_global(cx).is_some_and(|store| {
                store
                    .read(cx)
                    .get()
                    .changes_hidden
                    .iter()
                    .any(|id| *id == *model.id)
            })
        })
    }

    /// "Hide header and purpose changes here" (#1758), as with join and
    /// leave messages.
    fn toggle_changes(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.toggle_hidden(|settings| &mut settings.changes_hidden, cx);
    }

    /// Whether the user hid join and leave messages here (#1722).
    fn activity_hidden(&self, cx: &App) -> bool {
        self.model.as_ref().is_some_and(|model| {
            SettingsStore::try_global(cx).is_some_and(|store| {
                store
                    .read(cx)
                    .get()
                    .activity_hidden
                    .iter()
                    .any(|id| *id == *model.id)
            })
        })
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
        list: impl Fn(&mut crate::settings::Settings) -> &mut Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(model) = self.model.clone() else {
            return;
        };
        let id = model.id.to_string();
        SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(cx, |settings| {
                let list = list(settings);
                let hide = !list.contains(&id);
                list.retain(|other| *other != id);
                if hide {
                    list.push(id.clone());
                }
            })
        });
        let before = model.row_keys(&self.rows);
        self.rows = Rc::new(model.rows());
        let hidden = self.hidden(cx);
        self.shape_rows(&model, hidden);
        let (range, count) = changed_rows(&before, &model.row_keys(&self.rows));
        let total = self.rows.len();
        self.selection = None;
        self.refresh_mention_hops();
        self.list.update(cx, |list, cx| {
            if !list.splice(range, count, cx) {
                list.reset(total, cx);
            }
        });
        self.rebuild_header_menu(cx);
        self.notify_transcript(cx);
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
        cx.emit(ChannelEvent::Notice(if on {
            t!("chan-next-message-on")
        } else {
            t!("chan-next-message-off")
        }));
    }

    fn watches_joins(&self, cx: &App) -> bool {
        self.model
            .as_ref()
            .is_some_and(|model| watches_joins(&model.id, cx))
    }

    /// "Tell me when someone joins" (#2036): someone else joining or
    /// being added notifies, whatever the channel's settings. On this
    /// computer.
    fn toggle_join_watch(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.model.as_ref().map(|model| model.id.to_string()) else {
            return;
        };
        let watch = !self.watches_joins(cx);
        SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(cx, |settings| settings.set_join_watch(&id, watch))
        });
        self.rebuild_header_menu(cx);
        cx.emit(ChannelEvent::Notice(if watch {
            t!("chan-join-watch-on")
        } else {
            t!("chan-join-watch-off")
        }));
    }

    fn watches_header(&self, cx: &App) -> bool {
        self.model
            .as_ref()
            .is_some_and(|model| watches_header(&model.id, cx))
    }

    /// "Tell me when the header changes" (#2032): a header change by
    /// someone else notifies, whatever the channel's settings. On this
    /// computer.
    fn toggle_header_watch(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.model.as_ref().map(|model| model.id.to_string()) else {
            return;
        };
        let watch = !self.watches_header(cx);
        SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(cx, |settings| settings.set_header_watch(&id, watch))
        });
        self.rebuild_header_menu(cx);
        cx.emit(ChannelEvent::Notice(if watch {
            t!("chan-header-watch-on")
        } else {
            t!("chan-header-watch-off")
        }));
    }

    /// Whether this channel stays unread when opened (#1852).
    fn keeps_unread(&self, cx: &App) -> bool {
        self.model.as_ref().is_some_and(|model| {
            SettingsStore::try_global(cx)
                .is_some_and(|store| store.read(cx).get().keeps_unread(&model.id))
        })
    }

    /// "Keep unread until I mark it read" (#1852): opening the channel
    /// leaves its unread messages and New messages line, as for a queue
    /// of requests; Mark as read clears it. On this computer.
    fn toggle_keep_unread(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.model.as_ref().map(|model| model.id.to_string()) else {
            return;
        };
        let keep = !self.keeps_unread(cx);
        SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(cx, |settings| settings.set_keep_unread(&id, keep))
        });
        self.rebuild_header_menu(cx);
        cx.emit(ChannelEvent::Notice(if keep {
            t!("chan-keep-unread-on")
        } else {
            t!("chan-keep-unread-off")
        }));
    }

    /// "Ask before I send here" (#1669): turns the question on or off
    /// for this channel, on this computer.
    fn toggle_guard(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.model.as_ref().map(|model| model.id.to_string()) else {
            return;
        };
        let guard = !self.guarded(cx);
        SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(cx, |settings| settings.guard_channel(&id, guard))
        });
        self.rebuild_header_menu(cx);
        cx.emit(ChannelEvent::Notice(if guard {
            t!("chan-guard-on")
        } else {
            t!("chan-guard-off")
        }));
    }

    /// Sends past the secret check (#1504): the attachment check, then the
    /// rest.
    fn send_past_secret(
        &mut self,
        text: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Too long to send: the counter and Send as a file say so.
        if self.tray.is_empty()
            && text.trim().chars().count() <= self.max_post_size()
            && SettingsStore::global(cx).read(cx).get().attachment_check
            && outgoing::mentions_attachment(&text)
        {
            self.held_send = Some(text);
            self.no_attachment.open(window, cx);
            return;
        }
        self.send_checked(text, window, cx);
    }

    /// Sends past the attachment check: the duplicate check (#1537), the
    /// other questions, then the message.
    fn send_checked(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        if self.tray.is_empty()
            && SettingsStore::global(cx).read(cx).get().duplicate_check
            && outgoing::repeats_recent(
                self.model.iter().flat_map(|model| model.posts.iter()),
                &text,
                jiff::Timestamp::now().as_millisecond(),
            )
        {
            self.held_send = Some(text);
            self.duplicate.open(window, cx);
            return;
        }
        self.send_past_duplicate(text, window, cx);
    }

    /// Sends past the duplicate check: the private link check (#2035),
    /// the other questions, then the message.
    pub(super) fn send_past_duplicate(
        &mut self,
        text: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let elsewhere = self.model.as_ref().and_then(|model| {
            private_link_elsewhere(&text, &model.id, &cx.try_global::<PrivateLinks>()?.0)
        });
        if let Some(name) = elsewhere {
            self.held_send = Some(text);
            self.private_link = Some(name.into());
            self.private_link_check.open(window, cx);
            return;
        }
        self.send_past_private_link(text, window, cx);
    }

    /// Sends past the private link check: the mistyped mention check
    /// (#1853), the other questions, then the message.
    pub(super) fn send_past_private_link(
        &mut self,
        text: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(fix) = self.mistyped_mention(&text, cx) {
            self.held_send = Some(text);
            self.mistyped = Some(fix);
            self.mistyped_check.open(window, cx);
            return;
        }
        self.send_past_mistyped(text, window, cx);
    }

    /// A mention in `text` that is a slip away from a member's name
    /// (#1853). Only asked once the channel's whole member list is
    /// known, so someone who simply hasn't posted isn't taken for a slip.
    fn mistyped_mention(&self, text: &str, cx: &App) -> Option<(String, String)> {
        let model = self.model.as_ref()?;
        if !model.members_loaded
            || !SettingsStore::global(cx).read(cx).get().mention_check
            || !text.contains('@')
        {
            return None;
        }
        let names: Vec<&str> = model
            .profiles
            .iter()
            .map(|profile| profile.username.as_str())
            .collect();
        // Groups, and people the server named for an `@` query, are real
        // handles even when not members.
        let others: Vec<&str> = crate::user_groups::UserGroups::read(cx)
            .iter()
            .map(|group| group.name.as_str())
            .chain(self.known_people.keys().map(String::as_str))
            .collect();
        outgoing::mistyped_mention(text, &names, &others)
    }

    /// Sends past the mistyped mention check: the other questions, then
    /// the message.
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
        self.send_confirmed(text, window, cx);
    }

    /// Ctrl+Up or Ctrl+Down: the composer shows an older or newer sent
    /// message, unless it holds text the user typed.
    /// The Previous and Next sent message rows: in a draft of the user's
    /// own the key stays the editor's.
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

    fn send_confirmed(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let body: SharedString = text.trim().to_string().into();
        if body.chars().count() > self.max_post_size() {
            return;
        }
        // Enter while files upload waits for them (#149).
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
            ai_generated: None,
            burn: burn.then_some(Burn::Mine),
            remote: false,
            webhook: None,
            tag: None,
            author_status: None,
            created_ms: now,
            id: format!("pending-{}", self.pending_seq).into(),
            author: self.me.clone(),
            author_id,
            kind: PostKind::Regular,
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
            root_id: "".into(),
            reply_to: None,
            files,
            embeds: Vec::new(),
            image_sizes: Vec::new(),
            priority: Self::shown_priority(priority.as_ref()),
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
        self._draft_task = None;
        if let Some(cleared) = self.draft.sent(cx) {
            cx.emit(ChannelEvent::SaveDraft(cleared));
        }
        self.composer
            .update(cx, |composer, cx| composer.set_value("", window, cx));
        self.draft_len = 0;
        self.draft_words = 0;
        self.sync_draft_counter(cx);
        let unfurl = self.link.sent(&body);
        self._link_task = None;
        let file_ids_empty = file_ids.is_empty();
        crate::settings::note_mentions(&body, cx);
        if let Some(after) = crate::preview::send_confirms_after() {
            let id: SharedString = format!("pending-{}", self.pending_seq).into();
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(after).await;
                this.update(cx, |this, cx| this.confirm_in_preview(id, cx))
                    .ok();
            })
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

    fn retry(&mut self, id: SharedString, cx: &mut Context<Self>) {
        let changed = self.mutate_post(&id, |post| post.status = PostStatus::Pending, cx);
        if changed {
            cx.emit(ChannelEvent::Retry(id));
        }
    }

    /// The user's name as sync writes it on their posts, for the rows of
    /// their sends.
    pub fn set_my_name(&mut self, name: SharedString) {
        self.me = name;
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

    /// Times the user's sends that still look sent ([`SendGrace`]).
    ///
    /// [`SendGrace`]: crate::post_row::SendGrace
    fn watch_sends(&mut self, cx: &mut Context<Self>) {
        let posts = self
            .model
            .as_ref()
            .map(|model| &model.posts[..])
            .unwrap_or_default();
        // Unsent posts sit at the bottom.
        let recent = &posts[posts.len().saturating_sub(50)..];
        self.send_grace
            .watch(recent, cx, |this| &mut this.send_grace, Self::send_is_slow);
    }

    /// A send ran out of its grace: the messages, drawn on their own, show
    /// it pending.
    fn send_is_slow(&mut self, cx: &mut Context<Self>) {
        self.watch_sends(cx);
        self.notify_transcript(cx);
    }

    fn last_own_post(&self) -> Option<SharedString> {
        self.model.as_ref()?.posts.iter().rev().find_map(|post| {
            (post.mine && post.status == PostStatus::Sent && post.kind == PostKind::Regular)
                .then(|| post.id.clone())
        })
    }

    /// Turns the post's body into a composer holding its text. Enter saves,
    /// Escape cancels; only the user's own posts qualify, sent or waiting
    /// to send (#195).
    fn start_edit(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let Some(post) = self.model.as_ref().and_then(|model| {
            model.posts.iter().find(|post| {
                post.id == id
                    && post.mine
                    && post.kind == PostKind::Regular
                    && ((post.status == PostStatus::Sent && editable_now(post, cx))
                        || waiting_to_send(post, self.away))
            })
        }) else {
            return;
        };
        let body = post.body.clone();
        let view = cx.weak_entity();
        let composer = edit_composer(
            body,
            move |window, cx| {
                view.update(cx, |this, cx| this.cancel_edit(window, cx))
                    .ok();
            },
            window,
            cx,
        );
        let people = cx.weak_entity();
        composer.update(cx, |state, _| {
            state.set_suggestion_leading(suggestion_leading(Self::suggested_id(people)))
        });
        let subscription = cx.subscribe_in(
            &composer,
            window,
            |this, composer, event: &ComposerEvent, window, cx| match event {
                ComposerEvent::Submit(text) => this.save_edit(text.clone(), window, cx),
                // `@`, `~` and `:` complete here as in the message box, from
                // what the channel already knows.
                ComposerEvent::Autocomplete { trigger, query } if *trigger != '/' => {
                    let suggestions = this.suggestions(*trigger, query, cx);
                    composer.update(cx, |composer, cx| composer.set_suggestions(suggestions, cx));
                }
                _ => {}
            },
        );
        let row = self.rows.iter().position(|row| match row {
            Row::Post(index) => self
                .model
                .as_ref()
                .is_some_and(|model| model.posts[*index].id == id),
            _ => false,
        });
        self.editing = Some(Editing {
            post: id,
            heading: format_bar::heading_menu(&composer, cx),
            composer,
            removed: Vec::new(),
            added: UploadTray::new(EDIT_UPLOAD_PREFIX),
            _subscription: subscription,
        });
        self.list.update(cx, |list, cx| {
            list.remeasure(cx);
            if let Some(row) = row {
                list.scroll_to_item(row, cx);
            }
        });
        self.notify_transcript(cx);
    }

    fn cancel_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editing) = self.editing.take() {
            for upload in editing.added.uploads() {
                cx.emit(ChannelEvent::CancelUpload(upload.id.clone()));
            }
            self.composer
                .update(cx, |composer, cx| composer.focus(window, cx));
            self.list.update(cx, |list, cx| list.remeasure(cx));
            self.notify_transcript(cx);
        }
    }

    /// Keeps the new text and tells sync; an unchanged or emptied body just
    /// closes the editor, since deleting has its own confirmation.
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
        let stored = self
            .model
            .as_ref()
            .and_then(|model| model.posts.iter().find(|post| post.id == id));
        let unchanged =
            stored.is_none_or(|post| post.body == body) && removed.is_empty() && added.is_empty();
        let files = stored.map_or(&[][..], |post| post.files.as_slice());
        let file_ids = crate::post_row::kept_files(files, &removed, !added.is_empty());
        if body.is_empty() && crate::post_row::left_after(files, &removed) == 0 && added.is_empty()
        {
            // Emptying a message, files and all, asks to delete it, as the
            // webapp does.
            self.cancel_edit(window, cx);
            self.ask_delete(id, window, cx);
            return;
        }
        if body.chars().count() > self.max_post_size() || unchanged {
            self.cancel_edit(window, cx);
            return;
        }
        // A waiting send takes the new text offline (#195); a sent one
        // keeps its editor open for another try.
        let sent = self
            .shown_post(&id)
            .is_some_and(|post| post.status == PostStatus::Sent);
        if sent && self.refused_offline("edit", cx) {
            return;
        }
        let uploads = added.iter().map(|upload| upload.id.clone()).collect();
        // They go with the edit, so closing the editor doesn't stop them.
        if let Some(editing) = self.editing.as_mut() {
            editing.added.take();
        }
        self.mutate_post(
            &id,
            |post| {
                post.body = body.clone();
                post.files.retain(|file| !removed.contains(&file.id));
                post.files.extend(
                    added
                        .into_iter()
                        .map(crate::attachments::PostFile::from_upload),
                );
                // A waiting send just goes with the new text.
                post.edited = post.status == PostStatus::Sent;
            },
            cx,
        );
        cx.emit(ChannelEvent::SaveEdit {
            post: id,
            text: body,
            file_ids,
            uploads,
        });
        self.cancel_edit(window, cx);
    }

    /// Applies `change` to the post with `id`, if it is loaded, and redraws.
    /// Rows index posts, so nothing else moves.
    fn mutate_post(
        &mut self,
        id: &SharedString,
        change: impl FnOnce(&mut Post),
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(post) = self
            .model
            .as_mut()
            .map(Rc::make_mut)
            .and_then(|channel| channel.posts.iter_mut().find(|post| &post.id == id))
        else {
            return false;
        };
        change(post);
        self.notify_transcript(cx);
        true
    }

    /// Flips the user's reaction locally and tells sync. A chip that drops
    /// to zero disappears, as on the server.
    /// Asks the server who matches an `@` query the channel's own
    /// profiles may not cover, once per query.
    fn ask_people(&mut self, trigger: char, query: &str, cx: &mut Context<Self>) {
        if let Some(term) = self.people.ask(trigger, query) {
            cx.emit(ChannelEvent::SuggestPeople(term.into()));
        }
    }

    /// Takes the server's matches for `term` and, while the composer still
    /// asks for it, shows them after the channel's own people.
    pub fn set_suggested(
        &mut self,
        term: String,
        people: Vec<UserProfile>,
        cx: &mut Context<Self>,
    ) {
        for person in &people {
            self.known_people
                .insert(person.username.to_lowercase(), person.display_name.clone());
        }
        if self.people.answer(&term, people) {
            let suggestions = self.suggestions('@', &term, cx);
            self.composer
                .update(cx, |composer, cx| composer.set_suggestions(suggestions, cx));
        }
    }

    /// The channels `~` can complete; the window passes the sidebar's rows.
    pub fn set_directory(&mut self, rows: std::sync::Arc<[ChannelRow]>, cx: &mut Context<Self>) {
        self.directory = rows;
        cx.notify();
    }

    /// Finds the user id of someone an `@` suggestion names, for their
    /// picture: among the channel's people, then the server's matches.
    fn suggested_id(
        view: gpui_kit::WeakEntity<Self>,
    ) -> impl Fn(&str, &App) -> Option<SharedString> + 'static {
        move |username, cx| {
            let view = view.upgrade()?;
            let view = view.read(cx);
            view.model
                .iter()
                .flat_map(|model| model.profiles.iter())
                .chain(view.people.found())
                .find(|profile| profile.username.as_ref() == username)
                .map(|profile| profile.user_id.clone())
        }
    }

    /// Suggestions for a composer trigger (PLAN §4.3): `@` people from the
    /// channel's profiles, `~` channels from the sidebar, `:` emoji from the
    /// catalog and the server's custom emoji once two characters narrow it.
    fn suggestions(&self, trigger: char, query: &str, cx: &App) -> Vec<ComposerSuggestion> {
        let user_groups = crate::user_groups::UserGroups::read(cx);
        let found = self.suggestions_with(
            trigger,
            query,
            user_groups,
            &crate::emoji::frequent(cx),
            &crate::emoji::custom_names(cx),
            &OtherChannels::read(cx),
            Some(&SuggestClock::now(cx)),
        );
        if trigger != '@' {
            return found;
        }
        with_mention_lists(
            found,
            query,
            &crate::settings::SettingsStore::global(cx)
                .read(cx)
                .get()
                .mention_lists,
            user_groups,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn suggestions_with(
        &self,
        trigger: char,
        query: &str,
        user_groups: &[matty_api::models::Group],
        frequent: &[SharedString],
        custom_emoji: &[String],
        others: &[ChannelRow],
        clock: Option<&SuggestClock>,
    ) -> Vec<ComposerSuggestion> {
        let in_channel = self
            .model
            .as_ref()
            .is_some_and(|model| matches!(model.kind, ChannelKind::Public | ChannelKind::Private));
        // Never the user themselves, from the channel's members or the
        // server's people search (#2144), as the reply box already does.
        let me = self
            .model
            .iter()
            .flat_map(|model| model.profiles.iter())
            .find(|profile| profile.own)
            .map(|profile| format!("@{}", profile.username));
        let mut suggestions = composer_suggestions(
            trigger,
            query,
            self.model
                .iter()
                .flat_map(|model| model.profiles.iter())
                .filter(|profile| !profile.own),
            &self.people,
            &self.directory,
            others,
            in_channel,
            user_groups,
            frequent,
            custom_emoji,
            clock,
        );
        if let Some(me) = me {
            suggestions.retain(|suggestion| suggestion.value.as_ref() != me);
        }
        suggestions
    }

    /// Opens the picker for `target` (a post to react to, or the composer).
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

    fn toggle_reaction(&mut self, id: SharedString, emoji: SharedString, cx: &mut Context<Self>) {
        if !self.may_react() {
            return;
        }
        let mine = self.shown_post(&id).is_some_and(|post| {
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
        // What you react with leads the hover bar's quick reactions (#679).
        if !mine && let Some(name) = crate::emoji::name_for(&emoji) {
            crate::emoji::record_pick(&name, cx);
        }
        let changed = self.mutate_post(
            &id,
            |post| {
                if let Some(at) = post.reactions.iter().position(|r| r.emoji == emoji) {
                    let reaction = &mut post.reactions[at];
                    if reaction.mine {
                        reaction.mine = false;
                        reaction.count = reaction.count.saturating_sub(1);
                        if reaction.count == 0 {
                            post.reactions.remove(at);
                        }
                    } else {
                        reaction.mine = true;
                        reaction.count += 1;
                    }
                } else {
                    post.reactions.push(PostReaction {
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
            cx.emit(ChannelEvent::ToggleReaction { post: id, emoji });
        }
    }

    /// Collapses or expands the images in a post's previews; the row's
    /// height changes, so the list measures it again.
    fn collapse_preview(&mut self, id: SharedString, collapsed: bool, cx: &mut Context<Self>) {
        // Remembered across restarts, against the account's default (#187).
        let store = SettingsStore::global(cx);
        let channel = self.model.as_ref().map(|model| model.id.to_string());
        if store
            .read(cx)
            .get()
            .previews_collapsed(&id, channel.as_deref())
            == collapsed
        {
            return;
        }
        store.update(cx, |store, cx| {
            store.update(cx, |settings| {
                settings.choose_previews(&id, channel.as_deref(), collapsed)
            })
        });
        let posts = self.model.as_ref().map(|model| &model.posts);
        let row = self.rows.iter().position(|row| {
            matches!(row, Row::Post(index)
                if posts.and_then(|posts| posts.get(*index)).is_some_and(|post| post.id == id))
        });
        if let Some(row) = row {
            self.list
                .update(cx, |list, cx| list.remeasure_items(row..row + 1, cx));
        }
        self.notify_transcript(cx);
    }

    /// "Select messages" from a post's menu (#1499): picking starts with
    /// that post, and a click on a row picks or unpicks it.
    fn start_picking(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.picking = Some(vec![id]);
        // The composer goes while picking: Escape needs focus in the view.
        window.focus(&self.list_focus, cx);
        self.remeasure_all(cx);
    }

    /// "Select from here to newest" (#2026): picking starts with that post and
    /// every loaded one below it.
    fn start_picking_to_newest(
        &mut self,
        id: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let picked = posts_from(self.model.as_deref(), &self.rows, &id);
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
        self.remeasure_all(cx);
    }

    fn stop_picking(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.picking = None;
        self.remeasure_all(cx);
        self.focus_composer(window, cx);
    }

    fn remeasure_all(&mut self, cx: &mut Context<Self>) {
        let rows = self.list.read(cx).item_count();
        self.list
            .update(cx, |list, cx| list.remeasure_items(0..rows, cx));
        self.notify_transcript(cx);
    }

    /// The picked posts as one text, in channel order: each starts with
    /// its author and time, as a selection across messages copies them.
    fn picked_text(&self, markdown: bool, cx: &App) -> String {
        let (Some(picked), Some(model)) = (self.picking.as_ref(), self.model.as_ref()) else {
            return String::new();
        };
        picked_text(&model.posts, picked, markdown, cx)
    }

    /// Quotes every picked message into the composer, each with who
    /// wrote it and when, for one reply to several messages.
    fn quote_picked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(picked), Some(model)) = (self.picking.as_ref(), self.model.as_ref()) else {
            return;
        };
        let quotes: Vec<String> = model
            .posts
            .iter()
            .filter(|post| picked.contains(&post.id) && quotable(post))
            .map(|post| QuoteCopy::new(post, cx).text(None))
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
        if length > self.max_post_size() {
            cx.emit(ChannelEvent::Notice(t!("notice-quote-too-long")));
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

    /// Saves every picked message not saved yet (#1618): the few that make
    /// up a decision, in one click. Already saved ones stay saved.
    fn save_picked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(picked), Some(model)) = (self.picking.as_ref(), self.model.as_ref()) else {
            return;
        };
        let ids: Vec<SharedString> = model
            .posts
            .iter()
            .filter(|post| {
                picked.contains(&post.id)
                    && !post.saved
                    && post.status == PostStatus::Sent
                    && !matches!(post.kind, PostKind::System { .. })
            })
            .map(|post| post.id.clone())
            .collect();
        let key = "save message"; // i18n-ignore: an offline key
        if !ids.is_empty() && self.refused_offline(key, cx) {
            return;
        }
        for id in &ids {
            self.toggle_save(id.clone(), cx);
        }
        cx.emit(ChannelEvent::Notice(t!(
            "notice-saved-picked",
            count = ids.len()
        )));
        self.stop_picking(window, cx);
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
                picked.contains(&post.id)
                    && post.status == PostStatus::Sent
                    && !matches!(post.kind, PostKind::System { .. })
            })
            .map(|post| post.id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        self.stop_picking(window, cx);
        cx.emit(ChannelEvent::ForwardMany(ids));
    }

    fn copy_picked_links(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(picked), Some(model)) = (self.picking.as_ref(), self.model.as_ref()) else {
            return;
        };
        let links: Vec<(SharedString, String)> = model
            .posts
            .iter()
            .filter(|post| picked.contains(&post.id) && post.status == PostStatus::Sent)
            .map(|post| (post.id.clone(), plain_text(&post.body)))
            .collect();
        if links.is_empty() {
            return;
        }
        cx.emit(ChannelEvent::CopyTitledLinks(links));
        self.stop_picking(window, cx);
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
                crate::hidden_users::folds(&post.author_id, &post.id, &post.body, cx).is_none()
            })
            .cloned()
            .collect();
        let Some((first, rest)) = posts.split_first() else {
            cx.emit(ChannelEvent::Notice(t!("chan-copy-new-none")));
            return;
        };
        let text = thread_text(first, rest, 0, true, cx);
        let count = posts
            .iter()
            .filter(|post| {
                post.status == PostStatus::Sent
                    && !matches!(post.kind, PostKind::System { .. })
                    && post.burn != Some(Burn::Concealed)
            })
            .count();
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
        let notice = if self.history.at_end {
            t!("chan-copied-new", count = count)
        } else {
            t!("chan-copied-new-partial", count = count)
        };
        cx.emit(ChannelEvent::Notice(notice));
    }

    /// Saves the picked messages as a Markdown file (#1831).
    fn save_picked_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(not(target_family = "wasm"))]
        {
            let (Some(picked), Some(model)) = (self.picking.as_ref(), self.model.as_ref()) else {
                return;
            };
            let posts: Vec<Post> = model
                .posts
                .iter()
                .filter(|post| picked.contains(&post.id))
                .cloned()
                .collect();
            let saved = save_picked_file(&posts, cx);
            cx.spawn(async move |this, cx| {
                if let Some(notice) = saved.await {
                    this.update(cx, |_, cx| cx.emit(ChannelEvent::Notice(notice)))
                        .ok();
                }
            })
            .detach();
        }
        self.stop_picking(window, cx);
    }

    fn copy_picked(&mut self, markdown: bool, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.picked_text(markdown, cx);
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
        self.stop_picking(window, cx);
    }

    /// The bar in place of the composer while picking messages.
    fn picking_bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let count = self.picking.as_ref()?.len();
        let deletable = !self.away && !self.picked_deletable().is_empty();
        let theme = UiTheme::read(cx).clone();
        Some(
            div()
                .id("channel.picking")
                .flex()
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
                    Button::new("channel.picking.quote")
                        .size(ButtonSize::Sm)
                        .disabled(count == 0)
                        .label(t!("chan-quote"))
                        .on_click(cx.listener(|this, _, window, cx| this.quote_picked(window, cx))),
                )
                .child(
                    Button::new("channel.picking.forward")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .disabled(count == 0)
                        .label(t!("chan-forward-picked"))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.forward_picked(window, cx)),
                        ),
                )
                .child(
                    Button::new("channel.picking.save")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .disabled(count == 0)
                        .label(t!("chan-save"))
                        .on_click(cx.listener(|this, _, window, cx| this.save_picked(window, cx))),
                )
                .when(cfg!(not(target_family = "wasm")), |bar| {
                    bar.child(
                        Button::new("channel.picking.save-file")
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
                    Button::new("channel.picking.copy-links")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .disabled(count == 0)
                        .label(t!("chan-copy-links"))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.copy_picked_links(window, cx)),
                        ),
                )
                .child(
                    Button::new("channel.picking.copy")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .disabled(count == 0)
                        .label(t!("chan-copy-text"))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.copy_picked(false, window, cx)),
                        ),
                )
                .child(
                    Button::new("channel.picking.copy-markdown")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .disabled(count == 0)
                        .label(t!("chan-copy-markdown"))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.copy_picked(true, window, cx)),
                        ),
                )
                // Only when every picked message is the user's own (#1889).
                .when(deletable, |bar| {
                    bar.child(
                        Button::new("channel.picking.delete")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .label(t!("chan-delete"))
                            .text_color(theme.colors.destructive)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.ask_delete_picked(window, cx)
                            })),
                    )
                })
                .child(
                    Button::new("channel.picking.cancel")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .label(t!("chan-cancel"))
                        .on_click(cx.listener(|this, _, window, cx| this.stop_picking(window, cx))),
                ),
        )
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
        let mut now_pinned = false;
        let changed = self.mutate_post(
            &id,
            |post| {
                post.pinned = !post.pinned;
                now_pinned = post.pinned;
            },
            cx,
        );
        if changed {
            if let Some(channel) = self.model.as_mut().map(Rc::make_mut) {
                channel.pinned = if now_pinned {
                    channel.pinned + 1
                } else {
                    channel.pinned.saturating_sub(1)
                };
            }
            cx.emit(ChannelEvent::TogglePin(id));
        }
    }

    /// Removes the post from the transcript and tells sync. The rows are
    /// rebuilt because the dividers around it may go too.
    fn delete_post(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut model) = self.model.as_deref().cloned() else {
            return;
        };
        let Some(at) = model.posts.iter().position(|post| post.id == id) else {
            return;
        };
        let status = model.posts[at].status;
        // Held for Undo (#1542): it stays, dimmed, until sync lets it go.
        if status == PostStatus::Sent && crate::held_deletes::waits(model.posts[at].mine, cx) {
            cx.emit(ChannelEvent::Delete(id));
            return;
        }
        model.posts.remove(at);
        // The "New messages" line stays above the same post.
        model.first_unread = model.first_unread.and_then(|first| {
            let first = if at < first { first - 1 } else { first };
            (first < model.posts.len()).then_some(first)
        });
        self.set_model(Some(model), window, cx);
        match status {
            PostStatus::Sent => cx.emit(ChannelEvent::Delete(id)),
            PostStatus::Pending | PostStatus::Failed => cx.emit(ChannelEvent::Discard(id)),
            PostStatus::Ephemeral => cx.emit(ChannelEvent::DismissEphemeral(id)),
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

    /// "Send and remind me if no reply", and when (#1601).
    pub(super) fn send_and_remind_items(
        &self,
        heading: bool,
        cx: &mut Context<Self>,
    ) -> Vec<MenuItem> {
        let view = cx.entity().downgrade();
        crate::nudges::send_menu_items("composer", heading, move |due, window, cx| {
            view.update(cx, |this, cx| {
                this.remind_next = Some(due);
                let text = this.composer.read(cx).value(cx);
                this.send(text, window, cx)
            })
            .ok();
        })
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

    /// Selects the row that shows `id`, if it is in the transcript.
    fn select_post(&mut self, id: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let Some(posts) = self.model.as_ref().map(|model| &model.posts) else {
            return;
        };
        let row = self.rows.iter().position(|row| {
            matches!(row, Row::Post(index) if posts.get(*index).is_some_and(|post| &post.id == id))
        });
        if row.is_some() {
            self.selection = row;
            window.focus(&self.list_focus, cx);
            self.notify_transcript(cx);
        }
    }

    /// "Delete message?" with the action named in the button (PLAN §4.5).
    fn delete_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Built only while open: it scans the channel's posts (gpuicn#164).
        let popup = |_: &mut Window, cx: &mut App| {
            let channel: SharedString = match self.model.as_ref() {
                Some(channel) => match channel.kind {
                    ChannelKind::Direct { .. } | ChannelKind::Group { .. } => {
                        t!("chan-this-conversation")
                    }
                    _ => format!("#{}", channel.name).into(),
                },
                None => t!("chan-the-channel"),
            };
            // A post the server never got is discarded, not deleted (#195).
            let unsent = self.deleting.as_ref().is_some_and(|id| {
                self.model.as_ref().is_some_and(|model| {
                    model
                        .posts
                        .iter()
                        .any(|post| &post.id == id && post.status != PostStatus::Sent)
                })
            });
            let replies = self
                .deleting
                .as_ref()
                .and_then(|id| {
                    self.model
                        .as_ref()?
                        .posts
                        .iter()
                        .find(|post| &post.id == id)?
                        .replies
                        .as_ref()
                        .map(|summary| summary.count)
                })
                .unwrap_or(0);
            let remote = self.deleting.as_ref().and_then(|id| {
                Remote::of(
                    self.model
                        .as_ref()?
                        .posts
                        .iter()
                        .find(|post| &post.id == id)?,
                )
            });
            let mine = self.deleting.as_ref().is_some_and(|id| {
                self.model
                    .as_ref()
                    .is_some_and(|model| model.posts.iter().any(|post| &post.id == id && post.mine))
            });
            if !self.deleting_picked.is_empty() {
                return delete_many_popup(self.deleting_picked.len(), &channel, cx)
                    .into_any_element();
            }
            delete_popup("post.delete", unsent, &channel, replies, remote, mine, cx)
                .into_any_element()
        };
        let view = cx.entity().downgrade();
        alert_dialog_with("post.delete", &self.delete, popup, window, cx).on_ok(
            move |_, window, cx| {
                view.update(cx, |this, cx| {
                    let picked = std::mem::take(&mut this.deleting_picked);
                    if !picked.is_empty() {
                        this.stop_picking(window, cx);
                        for id in picked {
                            this.delete_post(id, window, cx);
                        }
                    } else if let Some(id) = this.deleting.take() {
                        this.delete_post(id, window, cx);
                    }
                })
                .ok();
                true
            },
        )
    }

    /// Rebuilds the channel name's menu for `model`: conversations with
    /// people cannot be renamed or left.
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
            .is_none_or(|model| matches!(model.kind, ChannelKind::Public | ChannelKind::Private));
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
                        view.update(cx, |_, cx| cx.emit(ChannelEvent::OpenLink(url)))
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
            let place = crate::saved_replies::Place {
                channel: model.id.to_string(),
                channel_name: model.name.to_string(),
                person: model
                    .person
                    .as_ref()
                    .map(|person| person.display_name.to_string()),
            };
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
            .filter(|target| target.kind.takes(&model.kind) && !target.channels.contains(&model.id))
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

    /// "Add to my links here" on a web link's menu (#1685), named for
    /// its preview's title, its label in the message, or itself.
    fn add_my_link_item(&self, url: &SharedString, post: &Post, cx: &App) -> Option<MenuItem> {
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
                let host = SharedString::from(link_host(&url));
                menu_commands::act_in(
                    &menu,
                    format!("channel.menu.my-links.{at}"),
                    SharedString::from(label.clone()),
                    move |_, _, cx| {
                        let url = url.clone();
                        weak.update(cx, |_, cx| cx.emit(ChannelEvent::OpenLink(url)))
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

    fn refresh_header_menu(&mut self, model: Option<&ChannelModel>, cx: &mut Context<Self>) {
        let view = cx.weak_entity();
        // The palette runs what the menu offers.
        let recording = menu_commands::Recording::start();
        let act = |menu: &str, id: SharedString, label: SharedString, run: CommandRun| {
            menu_commands::act_in(menu, id, label, move |_, window, cx| run(window, cx))
        };
        let listed = |id: &'static str, label: SharedString, run: CommandRun| {
            let item = menu_commands::act(id, label, move |_, window, cx| run(window, cx));
            match header_menu_icon(id) {
                Some(icon) => item.icon(icon),
                None => item,
            }
        };
        let on_view = |run: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let view = view.clone();
            Rc::new(move |window: &mut Window, cx: &mut App| {
                view.update(cx, |this, cx| run(this, window, cx)).ok();
            }) as CommandRun
        };
        let emitting = |event: ChannelEvent| {
            let view = view.clone();
            Rc::new(move |_: &mut Window, cx: &mut App| {
                view.update(cx, |_, cx| cx.emit(event.clone())).ok();
            }) as CommandRun
        };
        let edit = |id: &'static str, label: SharedString, field: ChannelField| {
            let view = view.clone();
            listed(
                id,
                label,
                Rc::new(move |window, cx| {
                    view.update(cx, |this, cx| this.edit_channel(field, window, cx))
                        .ok();
                }),
            )
        };
        let emit = |id: &'static str, label: SharedString, event: ChannelEvent| {
            listed(id, label, emitting(event))
        };
        let is_channel =
            model.is_some_and(|m| matches!(m.kind, ChannelKind::Public | ChannelKind::Private));
        let rights = model.map(|m| m.rights).unwrap_or_default();
        let favorite = model.is_some_and(|m| m.favorite);
        let muted = model.is_some_and(|m| m.muted);
        // The official client's first block: info, favorite, mute,
        // notifications, link.
        let mut items = vec![
            emit("channel.menu.info", t!("chan-info"), ChannelEvent::OpenInfo),
            emit(
                "channel.menu.favorite",
                if favorite {
                    t!("chan-remove-favorite")
                } else {
                    t!("chan-add-favorite")
                },
                ChannelEvent::ToggleFavorite(!favorite),
            ),
            if muted {
                let unmute = emit(
                    "channel.menu.mute",
                    if is_channel {
                        t!("chan-menu-unmute-channel")
                    } else {
                        t!("chan-menu-unmute-conversation")
                    },
                    ChannelEvent::SetMuted(false),
                );
                match model
                    .and_then(|model| crate::timed_mute::ends(&model.id, cx))
                    .and_then(|until| {
                        crate::timed_mute::until_label(
                            until,
                            &crate::clock::now(),
                            ClockFormat::current(cx),
                        )
                    }) {
                    Some(until) => unmute.description(until),
                    None => unmute,
                }
            } else {
                let mute = if is_channel {
                    t!("chan-menu-mute-channel")
                } else {
                    t!("chan-menu-mute-conversation")
                };
                MenuItem::submenu(
                    "channel.menu.mute",
                    mute.clone(),
                    crate::timed_mute::MuteFor::ALL.map(|choice| {
                        act(
                            &mute,
                            choice.id("channel.menu.mute"),
                            choice.label(),
                            emitting(ChannelEvent::MuteFor(choice)),
                        )
                    }),
                )
                .icon(LucideIcon::BellOff)
            },
            listed(
                "channel.menu.notifications",
                t!("chan-menu-notifications"),
                on_view(Self::open_notifications),
            ),
            emit(
                "channel.menu.copy-link",
                t!("chan-copy-link"),
                ChannelEvent::CopyChannelLink,
            ),
        ];
        // Finding things here, under one item, to keep the menu as short
        // as Mattermost's.
        let mut find = vec![
            listed(
                "channel.menu.jump-date",
                t!("chan-jump-date"),
                on_view(Self::open_jump_date),
            ),
            listed(
                "channel.menu.links",
                if is_channel {
                    t!("chan-links-channel")
                } else {
                    t!("chan-links-conversation")
                },
                on_view(Self::open_links),
            ),
        ];
        find.extend(self.my_links_menu(&view, cx));
        // While there is a New messages line (#1637).
        if model.is_some_and(|model| model.first_unread.is_some()) {
            find.push(listed(
                "channel.menu.copy-new",
                t!("chan-copy-new"),
                on_view(Self::copy_new),
            ));
        }
        // A group message has no name for `in:` to take.
        let direct = model.is_some_and(|m| matches!(m.kind, ChannelKind::Direct { .. }));
        if is_channel || direct {
            find.push(emit(
                "channel.menu.search-here",
                if is_channel {
                    t!("chan-search-here-channel")
                } else {
                    t!("chan-search-here-conversation")
                },
                ChannelEvent::SearchHere,
            ));
            find.push(emit(
                "channel.menu.search-mine-here",
                t!("chan-search-mine-here"),
                ChannelEvent::SearchMineHere,
            ));
            find.push(emit(
                "channel.menu.search-mentions-here",
                t!("chan-search-mentions-here"),
                ChannelEvent::SearchMentionsHere,
            ));
            find.push(emit(
                "channel.menu.threads-here",
                t!("chan-threads-here"),
                ChannelEvent::ThreadsHere,
            ));
            find.push(emit(
                "channel.menu.saved-here",
                t!("chan-saved-here"),
                ChannelEvent::SavedHere,
            ));
        }
        items.push(MenuItem::separator());
        items.push(
            MenuItem::submenu("channel.menu.find", t!("chan-menu-find"), find)
                .icon(LucideIcon::Search),
        );
        items.extend(model.and_then(|model| self.move_to_menu(model, cx)));
        let alerts = vec![
            listed(
                "channel.menu.next-message",
                if model.is_some_and(|model| watching_next(&model.id, cx)) {
                    t!("chan-menu-next-message-off")
                } else {
                    t!("chan-menu-next-message")
                },
                on_view(Self::toggle_next_message),
            ),
            listed(
                "channel.menu.header-watch",
                if self.watches_header(cx) {
                    t!("chan-menu-header-watch-off")
                } else {
                    t!("chan-menu-header-watch")
                },
                on_view(Self::toggle_header_watch),
            ),
            listed(
                "channel.menu.join-watch",
                if self.watches_joins(cx) {
                    t!("chan-menu-join-watch-off")
                } else {
                    t!("chan-menu-join-watch")
                },
                on_view(Self::toggle_join_watch),
            ),
            listed(
                "channel.menu.notify-only",
                if model.is_some_and(|model| notifies_alone(&model.id, cx)) {
                    t!("chan-menu-notify-only-off")
                } else {
                    t!("chan-menu-notify-only")
                },
                on_view(Self::toggle_notify_only),
            ),
            listed(
                "channel.menu.remind",
                t!("chan-menu-remind"),
                on_view(Self::remind_about),
            ),
            listed(
                "channel.menu.keep-unread",
                if self.keeps_unread(cx) {
                    t!("chan-menu-keep-unread-off")
                } else {
                    t!("chan-menu-keep-unread-on")
                },
                on_view(Self::toggle_keep_unread),
            ),
            listed(
                "channel.menu.guard",
                if self.guarded(cx) {
                    t!("chan-menu-guard-off")
                } else {
                    t!("chan-menu-guard-on")
                },
                on_view(Self::toggle_guard),
            ),
        ];
        let mut shown = vec![
            {
                let opens = model.and_then(|model| {
                    SettingsStore::try_global(cx)
                        .and_then(|store| store.read(cx).get().opens_at_newest(&model.id))
                });
                let label = t!("chan-menu-opens-at");
                MenuItem::submenu(
                    "channel.menu.opens-at",
                    label.clone(),
                    [
                        ("default", None, t!("chan-opens-at-default")),
                        ("left-off", Some(false), t!("chan-opens-at-left-off")),
                        ("newest", Some(true), t!("chan-opens-at-newest")),
                    ]
                    .map(|(name, choice, item)| {
                        let view = view.clone();
                        act(
                            &label,
                            format!("channel.menu.opens-at.{name}").into(),
                            item,
                            Rc::new(move |_: &mut Window, cx: &mut App| {
                                view.update(cx, |this, cx| this.set_opens_at(choice, cx))
                                    .ok();
                            }),
                        )
                        .checked(opens == choice)
                    }),
                )
                .icon(LucideIcon::ArrowDownToLine)
            },
            {
                let display = model.and_then(|model| {
                    SettingsStore::try_global(cx)
                        .and_then(|store| store.read(cx).get().display_in(&model.id))
                });
                let label = t!("chan-menu-display");
                MenuItem::submenu(
                    "channel.menu.display",
                    label.clone(),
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
                    ]
                    .map(|(name, choice, item)| {
                        let view = view.clone();
                        act(
                            &label,
                            format!("channel.menu.display.{name}").into(),
                            item,
                            Rc::new(move |_: &mut Window, cx: &mut App| {
                                view.update(cx, |this, cx| this.set_display_here(choice, cx))
                                    .ok();
                            }),
                        )
                        .checked(display == choice)
                    }),
                )
                .icon(LucideIcon::MessageSquareText)
            },
            listed(
                "channel.menu.collapse-previews",
                if self.previews_collapsed_here(cx) {
                    t!("chan-menu-previews-expand")
                } else {
                    t!("chan-menu-previews-collapse")
                },
                on_view(Self::toggle_previews_here),
            ),
            listed(
                "channel.menu.integrations",
                if self.integrations_hidden(cx) {
                    t!(
                        "chan-menu-integrations-show",
                        count = self.integration_posts()
                    )
                } else {
                    t!("chan-menu-integrations-hide")
                },
                on_view(Self::toggle_integrations),
            ),
        ];
        // Only while the account shows them at all (#1722).
        if SettingsStore::try_global(cx).is_some_and(|store| store.read(cx).get().join_leave) {
            shown.push(listed(
                "channel.menu.activity",
                if self.activity_hidden(cx) {
                    t!("chan-menu-activity-show")
                } else {
                    t!("chan-menu-activity-hide")
                },
                on_view(Self::toggle_activity),
            ));
        }
        if is_channel {
            shown.push(listed(
                "channel.menu.changes",
                if self.changes_hidden(cx) {
                    t!("chan-menu-changes-show")
                } else {
                    t!("chan-menu-changes-hide")
                },
                on_view(Self::toggle_changes),
            ));
        }
        // How this conversation looks, then what it tells the user.
        shown.push(MenuItem::separator());
        shown.extend(alerts);
        items.push(
            MenuItem::submenu("channel.menu.view", t!("chan-menu-view"), shown)
                .icon(LucideIcon::Eye),
        );
        items.push(MenuItem::separator());
        let group = model.is_some_and(|m| matches!(m.kind, ChannelKind::Group { .. }));
        // Anyone in a conversation may set its header, and Mattermost offers
        // it here.
        if !is_channel {
            items.push(edit(
                "channel.menu.header",
                t!("chan-menu-header"),
                ChannelField::Header,
            ));
        }
        if group || is_channel && rights.members {
            items.push(listed(
                "channel.menu.add-members",
                t!("chan-menu-add-members"),
                on_view(Self::open_add_members),
            ));
        }
        if model.is_some() && !is_channel {
            items.push(emit(
                "channel.menu.close",
                if group {
                    t!("chan-menu-close-group")
                } else {
                    t!("chan-menu-close-direct")
                },
                ChannelEvent::Close,
            ));
        }
        if is_channel && rights.leave {
            let leave = self.leave.clone();
            items.push(
                listed(
                    "channel.menu.leave",
                    t!("chan-menu-leave"),
                    Rc::new(move |window, cx| leave.open(window, cx)),
                )
                .destructive(),
            );
        }
        // Changing the channel itself is Channel info's; the palette finds
        // each of these too.
        if is_channel && rights.edit {
            for (id, label, field) in [
                (
                    "channel.menu.header",
                    t!("chan-menu-header"),
                    ChannelField::Header,
                ),
                (
                    "channel.menu.purpose",
                    t!("chan-menu-purpose"),
                    ChannelField::Purpose,
                ),
                (
                    "channel.menu.rename",
                    t!("chan-menu-rename"),
                    ChannelField::Name,
                ),
            ] {
                edit(id, label, field);
            }
        }
        if is_channel && (rights.members || rights.roles) {
            emit(
                "channel.menu.manage-members",
                t!("chan-menu-manage-members"),
                ChannelEvent::ManageMembers,
            );
        }
        for task in model.map(ChannelTask::of).unwrap_or_default() {
            let view = view.clone();
            listed(
                task.menu_id(),
                task.label(model),
                Rc::new(move |window, cx| {
                    view.update(cx, |this, cx| this.run_task(task, window, cx))
                        .ok();
                }),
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
        let is_channel = matches!(model.kind, ChannelKind::Public | ChannelKind::Private);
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

    /// Opens Add members. Connected, it lists who the server says is not
    /// in the channel yet; the preview offers its people.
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

    pub fn open_add_members(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(model) = self.model.as_ref() else {
            return;
        };
        let me = self.me.clone();
        if matches!(model.kind, ChannelKind::Group { .. }) {
            let others = model
                .profiles
                .iter()
                .filter(|profile| profile.display_name != me)
                .cloned()
                .collect();
            cx.emit(ChannelEvent::ExtendGroup(others));
            return;
        }
        let people = crate::preview::enabled().then(|| {
            model
                .profiles
                .iter()
                .filter(|profile| profile.display_name != me)
                .cloned()
                .collect()
        });
        let name = model.name.clone();
        let group_synced = model.rights.group_synced;
        let asks = people.is_none();
        let members = if asks {
            model
                .profiles
                .iter()
                .filter(|profile| profile.display_name != me)
                .cloned()
                .collect()
        } else {
            Vec::new()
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
        let handle = self.add_members.read(cx).handle().clone();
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
        let handle = self.notifications.read(cx).handle().clone();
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
        let Some(model) = self.model.as_mut().map(Rc::make_mut) else {
            return;
        };
        let optional = (!value.is_empty()).then(|| value.clone());
        let event = match field {
            ChannelField::Name => {
                if model.name == value && url.is_none() {
                    return;
                }
                if let (Some(url), Some(link)) = (&url, &model.link)
                    && let Some((prefix, _)) = link.rsplit_once('/')
                {
                    model.link = Some(format!("{prefix}/{url}").into());
                }
                model.name = value.clone();
                ChannelEvent::Rename { name: value, url }
            }
            ChannelField::Header => {
                if model.header == optional {
                    return;
                }
                model.header = optional;
                ChannelEvent::SetHeader(value)
            }
            ChannelField::Purpose => {
                if model.purpose == optional {
                    return;
                }
                model.purpose = optional;
                ChannelEvent::SetPurpose(value)
            }
            ChannelField::ConvertGroup => return,
        };
        self.notify_transcript(cx);
        cx.emit(event);
    }

    /// Opens the banner dialog on the channel's saved banner.
    fn edit_banner(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(model) = self.model.as_ref() else {
            return;
        };
        if !model.rights.banner {
            return;
        }
        let Some(banner) = model.banner.clone() else {
            return;
        };
        self.banner_edit
            .update(cx, |view, cx| view.open(banner, window, cx));
    }

    /// Shows a saved banner now and tells sync.
    fn apply_banner(&mut self, banner: matty_api::models::ChannelBanner, cx: &mut Context<Self>) {
        let Some(model) = self.model.as_mut().map(Rc::make_mut) else {
            return;
        };
        if model.banner.as_ref() == Some(&banner) {
            return;
        }
        model.banner = Some(banner.clone());
        self.notify_transcript(cx);
        cx.emit(ChannelEvent::SetBanner(banner));
    }

    fn banner_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let handle = self.banner_edit.read(cx).handle().clone();
        let popup = dialog_popup("channel.banner-edit.popup", t!("channel-banner-title"), cx)
            .child(self.banner_edit.clone());
        dialog("channel.banner-edit", &handle, popup, window, cx)
    }

    fn edit_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let handle = self.edit.read(cx).handle().clone();
        let title = self.edit.read(cx).field().title();
        let popup = dialog_popup("channel.edit.popup", title, cx).child(self.edit.clone());
        dialog("channel.edit", &handle, popup, window, cx)
    }

    /// A confirmation for a channel action: `title` over `description`,
    /// with Cancel and a destructive `action` that emits `event`.
    #[allow(clippy::too_many_arguments)]
    fn confirm_dialog(
        &self,
        id: &'static str,
        handle: &DialogHandle,
        title: SharedString,
        description: SharedString,
        action: SharedString,
        event: ChannelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let element_id = |part: &str| gpui_kit::ElementId::Name(format!("{id}.{part}").into());
        let popup = dialog_popup(element_id("popup"), title.clone(), cx)
            .child(dialog_title(element_id("title"), cx).child(title))
            .child(dialog_description(element_id("description"), cx).child(description))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(theme.space(2.))
                    .pt(theme.space(2.))
                    .child(
                        alert_dialog_cancel(element_id("cancel"))
                            .variant(ButtonVariant::Outline)
                            .label(t!("chan-cancel")),
                    )
                    .child(
                        alert_dialog_action(element_id("confirm"))
                            .variant(ButtonVariant::Destructive)
                            .label(action),
                    ),
            );
        let view = cx.entity().downgrade();
        alert_dialog(id, handle, popup, window, cx).on_ok(move |_, _, cx| {
            view.update(cx, |_, cx| cx.emit(event.clone())).ok();
            true
        })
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
                view.update(cx, |_, cx| cx.emit(ChannelEvent::OpenLink(url)))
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
                .child(div().min_w_0().truncate().child(body))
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
        div()
            .mx(theme.space(4.))
            .mb(theme.space(4.))
            .px(theme.space(4.))
            .py(theme.space(3.))
            .rounded(theme.radius.lg)
            .border_1()
            .border_color(theme.colors.border)
            .bg(theme.colors.muted)
            .flex()
            .items_center()
            .gap(theme.space(3.))
            .child(
                lucide(if channel.archived {
                    LucideIcon::Archive
                } else if channel.rights.remote_conversation && !channel.deactivated {
                    LucideIcon::Globe
                } else if channel.rights.no_shared_team && !channel.deactivated {
                    LucideIcon::Building2
                } else if channel.rights.read_only && !channel.deactivated {
                    LucideIcon::Lock
                } else {
                    LucideIcon::UserX
                })
                .size(scaled(&theme, metrics::ICON))
                .text_color(theme.colors.muted_foreground),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .type_style(style::UI, &theme)
                    .text_color(theme.colors.foreground)
                    .child(if channel.archived {
                        t!("chan-archived-note")
                    } else if channel.rights.remote_conversation && !channel.deactivated {
                        t!("chan-remote-conversation-note")
                    } else if channel.rights.no_shared_team && !channel.deactivated {
                        t!("chan-no-shared-team-note")
                    } else if channel.rights.read_only && !channel.deactivated {
                        t!("chan-read-only-note")
                    } else {
                        t!("chan-deactivated-note")
                    }),
            )
            .when(
                channel.rights.no_shared_team && !channel.archived && !channel.deactivated,
                |note| {
                    let group = matches!(channel.kind, ChannelKind::Group { .. });
                    note.child(
                        Button::new("channel.close-unshared")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .label(if group {
                                t!("chan-menu-close-group")
                            } else {
                                t!("chan-menu-close-direct")
                            })
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(ChannelEvent::Close))),
                    )
                },
            )
            .when(channel.archived && channel.rights.unarchive, |note| {
                note.child(
                    Button::new("channel.unarchive")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .label(t!("chan-unarchive"))
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(ChannelEvent::Unarchive))),
                )
            })
    }

    fn archive_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self.channel_label();
        self.confirm_dialog(
            "channel.archive",
            &self.archive.clone(),
            t!("chan-archive-title", name = name.to_string()),
            t!("chan-archive-description"),
            t!("chan-archive"),
            ChannelEvent::Archive,
            window,
            cx,
        )
    }

    fn convert_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self.channel_label().to_string();
        let to_public = self
            .model
            .as_ref()
            .is_some_and(|model| model.kind == ChannelKind::Private);
        let (title, description, confirm, event) = if to_public {
            (
                t!("chan-convert-public-title", name = name),
                t!("chan-convert-public-description"),
                t!("chan-convert-public"),
                ChannelEvent::ConvertToPublic,
            )
        } else {
            (
                t!("chan-convert-title", name = name),
                t!("chan-convert-description"),
                t!("chan-convert"),
                ChannelEvent::ConvertToPrivate,
            )
        };
        self.confirm_dialog(
            "channel.convert",
            &self.convert.clone(),
            title,
            description,
            confirm,
            event,
            window,
            cx,
        )
    }

    /// "#name", or "this channel" before the model arrives.
    fn channel_label(&self) -> SharedString {
        match self.model.as_ref() {
            Some(channel) => format!("#{}", channel.name).into(),
            None => t!("chan-this-channel"),
        }
    }

    fn leave_dialog(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let name: SharedString = match self.model.as_ref() {
            Some(channel) => format!("#{}", channel.name).into(),
            None => t!("chan-this-channel"),
        };
        // Leaving a private channel can't be undone by the user alone
        // (#2043): say so, and offer muting, which is often what was meant.
        let private = self
            .model
            .as_ref()
            .is_some_and(|channel| channel.kind == ChannelKind::Private);
        let mute_instead = private && !self.model.as_ref().is_some_and(|channel| channel.muted);
        let handle = self.leave.clone();
        let popup = dialog_popup("channel.leave.popup", t!("chan-leave-label"), cx)
            .child(
                dialog_title("channel.leave.title", cx)
                    .child(t!("chan-leave-title", name = name.to_string())),
            )
            .child(
                dialog_description("channel.leave.description", cx).child(if private {
                    t!("chan-leave-description-private")
                } else {
                    t!("chan-leave-description")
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
                            .label(t!("chan-cancel")),
                    )
                    .when(mute_instead, |row| {
                        row.child(
                            Button::new("channel.leave.mute")
                                .variant(ButtonVariant::Outline)
                                .label(t!("chan-leave-mute-instead"))
                                .on_click(cx.listener(move |_, _, window, cx| {
                                    handle.close(window, cx);
                                    cx.emit(ChannelEvent::SetMuted(true));
                                })),
                        )
                    })
                    .child(
                        alert_dialog_action("channel.leave.confirm")
                            .variant(ButtonVariant::Destructive)
                            .label(t!("chan-leave")),
                    ),
            );
        let view = cx.entity().downgrade();
        alert_dialog("channel.leave", &self.leave, popup, window, cx).on_ok(move |_, _, cx| {
            view.update(cx, |_, cx| cx.emit(ChannelEvent::Leave)).ok();
            true
        })
    }

    /// The draft the composer holds: this channel's.
    pub(crate) fn draft_key(&self) -> Option<crate::composer_draft::DraftKey> {
        self.draft.key().cloned()
    }

    /// Gives the view its part in the window's chrome.
    pub fn set_chrome(&mut self, chrome: crate::chrome::PaneChrome, cx: &mut Context<Self>) {
        if self.chrome != chrome {
            self.chrome = chrome;
            cx.notify();
        }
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
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(action.clone())))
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
        let icon = |glyph: LucideIcon| {
            lucide(glyph)
                .size(scaled(&theme, metrics::ICON))
                .text_color(muted)
        };
        let action = |id: &'static str, label: SharedString, glyph: LucideIcon| {
            Button::new(id)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::IconSm)
                .aria_label(label)
                .child(icon(glyph))
        };
        let favorite_label = if channel.favorite {
            t!("chan-remove-favorite")
        } else {
            t!("chan-add-favorite")
        };
        let kind_icon = match channel.kind {
            ChannelKind::Public => Some(LucideIcon::Hash),
            ChannelKind::Private => Some(LucideIcon::Lock),
            ChannelKind::Direct { .. } | ChannelKind::Group { .. } => None,
        };
        // A direct message's title leads with the person's picture and
        // presence, as in Mattermost.
        let person_avatar = match (&channel.kind, &channel.person) {
            (ChannelKind::Direct { presence }, Some(person)) => Some(style::with_presence(
                crate::avatars::with_picture(
                    Avatar::new(gpui_kit::ElementId::Name("channel.header.avatar".into()))
                        .size(AvatarSize::Sm)
                        .initials(person.display_name.clone()),
                    &person.user_id,
                    cx,
                ),
                24.,
                style::shown_presence(*presence, person.tag),
                theme.colors.background,
                cx,
            )),
            _ => None,
        };
        let person_tag = match (&channel.kind, &channel.person) {
            (ChannelKind::Direct { .. }, Some(person)) => {
                person.tag.map(|tag| crate::profile::author_tag(tag, cx))
            }
            _ => None,
        };
        // A button whose pane is open shows pressed, as in Mattermost.
        let open = self.chrome.panel;
        let pressed_colors = |button: Button, glyph: LucideIcon| {
            button
                .bg(theme.colors.accent)
                .text_color(theme.colors.accent_foreground)
                .child(
                    lucide(glyph)
                        .size(scaled(&theme, metrics::ICON))
                        .text_color(theme.colors.accent_foreground),
                )
        };
        // Members, pinned and files beside the name, as in Mattermost: each
        // opens its panel and shows pressed while it is open.
        let counts: Vec<gpui_kit::AnyElement> = if self.header_counts_shown(&theme) {
            let members = t!("chan-members-count", count = channel.members);
            let pinned = if channel.pinned > 0 {
                t!("chan-pinned-count", count = channel.pinned)
            } else {
                t!("chan-pinned-tip")
            };
            let direct = matches!(channel.kind, ChannelKind::Direct { .. });
            [
                (!direct).then(|| {
                    (
                        "channel.header.members",
                        members.clone(),
                        actions::tooltip_text(&members, "Channel info"),
                        LucideIcon::Users,
                        Some(channel.members),
                        crate::chrome::Panel::Info,
                        ChannelEvent::OpenInfo,
                    )
                }),
                Some((
                    "channel.header.pinned",
                    pinned.clone(),
                    t!("chan-pinned-tip"),
                    LucideIcon::Pin,
                    (channel.pinned > 0).then_some(channel.pinned),
                    crate::chrome::Panel::Pinned,
                    ChannelEvent::OpenPinned,
                )),
                Some((
                    "channel.header.files",
                    t!("chan-files-tip"),
                    t!("chan-files-tip"),
                    LucideIcon::FileText,
                    None,
                    crate::chrome::Panel::Files,
                    ChannelEvent::OpenFiles,
                )),
            ]
            .into_iter()
            .flatten()
            .map(|(id, label, tip, glyph, count, panel, event)| {
                let pressed = open == Some(panel);
                let color = if pressed {
                    theme.colors.accent_foreground
                } else {
                    muted
                };
                style::tipped(
                    SharedString::from(format!("{id}.tip")),
                    tip,
                    Button::new(id)
                        .aria_label(label)
                        // Pressed for assistive technology too.
                        .style_with({
                            let theme = theme.clone();
                            move |button| {
                                style_button(
                                    button,
                                    false,
                                    ButtonVariant::Ghost,
                                    ButtonSize::Sm,
                                    &theme,
                                )
                                .aria_toggled(if pressed {
                                    gpui_kit::Toggled::True
                                } else {
                                    gpui_kit::Toggled::False
                                })
                            }
                        })
                        .px(theme.space(1.))
                        .gap(theme.space(1.))
                        .type_style(style::META, &theme)
                        .text_color(color)
                        .when(pressed, |button| button.bg(theme.colors.accent))
                        .child(
                            lucide(glyph)
                                .size(scaled(&theme, metrics::ICON_SMALL))
                                .text_color(color),
                        )
                        .children(count.map(|count| count.to_string()))
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(event.clone()))),
                )
                .into_any_element()
            })
            .collect()
        } else {
            Vec::new()
        };
        // Keep the guest warning in the fixed controls even when the topic
        // collapses. The tooltip and accessible name retain the total.
        let total = t!("chan-members-count", count = channel.members);
        let (members, members_label) =
            if channel.guests > 0 && !matches!(channel.kind, ChannelKind::Direct { .. }) {
                let guests = t!("chan-guest-count", count = channel.guests);
                (guests.to_string(), format!("{total}, {guests}"))
            } else {
                (channel.members.to_string(), total.to_string())
            };
        div()
            .flex_shrink_0()
            .min_h(scaled(&theme, metrics::HEADER_HEIGHT))
            .px(scaled(&theme, metrics::GUTTER) - theme.space(2.))
            .flex()
            .items_center()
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
                                div()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .gap(theme.space(1.5))
                                    .type_style(style::TITLE, &theme)
                                    .text_color(theme.colors.foreground)
                                    .children(person_avatar)
                                    .children(kind_icon.filter(|_| !channel.shared).map(|glyph| {
                                        lucide(glyph)
                                            .flex_shrink_0()
                                            .size(scaled(&theme, metrics::ICON))
                                            .text_color(muted)
                                    }))
                                    .when(channel.shared && kind_icon.is_some(), |title| {
                                        use crate::ui::tooltip::AnchoredTooltip as _;
                                        title.child(
                                            div()
                                                .id("channel.header.shared")
                                                .flex()
                                                .child(
                                                    lucide(LucideIcon::Blend)
                                                        .size(scaled(&theme, metrics::ICON))
                                                        .text_color(muted),
                                                )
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
                                    .child(
                                        lucide(LucideIcon::ChevronDown)
                                            .flex_shrink_0()
                                            .size(scaled(&theme, metrics::ICON_SMALL))
                                            .text_color(muted),
                                    ),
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
                            "channel.star.tip",
                            favorite_label.clone(),
                            Button::new("channel.star")
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::IconSm)
                                .aria_label(favorite_label)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let favorite = this.model.as_ref().is_some_and(|m| !m.favorite);
                                    this.set_favorite(favorite, cx);
                                    cx.emit(ChannelEvent::ToggleFavorite(favorite));
                                }))
                                .child(
                                    lucide(LucideIcon::Star)
                                        .size(scaled(&theme, metrics::ICON_SMALL))
                                        .text_color(if channel.favorite {
                                            Palette::read(cx).away
                                        } else {
                                            muted
                                        }),
                                ),
                        ))
                    })
                    .children(counts)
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
                    .when(
                        !gpui_kit::is_mobile()
                            && channel.guests > 0
                            && !matches!(channel.kind, ChannelKind::Direct { .. }),
                        |row| {
                            row.child(
                                Button::new("channel.guests")
                                    .variant(ButtonVariant::Ghost)
                                    .size(ButtonSize::Sm)
                                    .aria_label(members_label.clone())
                                    .px(theme.space(1.))
                                    .type_style(style::META, &theme)
                                    .text_color(muted)
                                    .child(members.clone())
                                    .on_click(
                                        cx.listener(|_, _, _, cx| cx.emit(ChannelEvent::OpenInfo)),
                                    ),
                            )
                        },
                    )
                    .when(self.chrome.folded_split, |row| {
                        row.child(style::tipped(
                            "channel.other-pane.tip",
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
                            "channel.info.tip",
                            actions::tooltip_text(&t!("chan-info"), "Channel info"),
                            if open == Some(crate::chrome::Panel::Info) {
                                pressed_colors(
                                    Button::new("channel.info")
                                        .variant(ButtonVariant::Ghost)
                                        .size(ButtonSize::IconSm)
                                        .aria_label(t!("chan-info")),
                                    LucideIcon::Info,
                                )
                            } else {
                                action("channel.info", t!("chan-info"), LucideIcon::Info)
                            }
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(ChannelEvent::OpenInfo))),
                        ))
                    })
                    .child(style::tipped(
                        "channel.more.tip",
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
            div()
                .min_w_0()
                .truncate()
                .pl(theme.space(2.))
                .border_l(style::hairline())
                .border_color(theme.colors.border)
                .type_style(style::UI, &theme)
                .text_color(muted)
                .child(header_line(channel_id, &text, &theme, cx)),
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
                    Self::webhook_popover(&id, "avatar", post, webhook, avatar, profile, card, cx)
                }
                None => avatar,
            };
        }
        let initial = post.author.to_string();
        let avatar = crate::avatars::with_picture(
            Avatar::new(gpui_kit::ElementId::Name(
                format!("post.{id}.avatar").into(),
            ))
            .size(AvatarSize::Default)
            .initials(initial),
            &post.author_id,
            cx,
        );
        let Some(profile) = profile.cloned() else {
            return avatar.aria_label(post.author.clone()).into_any_element();
        };
        // The author's presence on the avatar (#135), unless the user
        // turned it off.
        let theme = UiTheme::read(cx);
        let shows_status = crate::settings::SettingsStore::try_global(cx)
            .is_none_or(|store| store.read(cx).get().avatar_status);
        let presence =
            style::transcript_presence(style::shown_presence(profile.presence, profile.tag));
        let avatar = style::with_presence(
            avatar.aria_label(post.author.clone()),
            32.,
            presence.filter(|_| shows_status),
            theme.colors.background,
            cx,
        );
        let label = match presence {
            Some(presence) => style::presence_name(&post.author, presence),
            None => post.author.clone(),
        };
        Self::profile_popover(&id, "profile", label, avatar, profile, card, cx)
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
                    cx,
                ),
                None => post.author.clone().into_any_element(),
            };
            return Some(
                div()
                    .flex()
                    .items_center()
                    .gap(UiTheme::read(cx).space(1.5))
                    .child(name)
                    .child(crate::profile::author_tag(
                        crate::profile::AuthorTag::Bot,
                        cx,
                    ))
                    .children(
                        post.ai_generated
                            .clone()
                            .map(|tip| crate::profile::ai_mark(tip, cx)),
                    )
                    .into_any_element(),
            );
        }
        let profile = profile.cloned()?;
        let tag = post.tag.or(profile.tag);
        let name = post.author.clone();
        let colorize = density == MessageDensity::Compact
            && SettingsStore::global(cx).read(cx).get().colorize_names;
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
            .filter(|_| tag != Some(crate::profile::AuthorTag::Bot))
            .filter(|_| SettingsStore::global(cx).read(cx).get().show_positions);
        let note = crate::profile::note_mark(&profile.user_id, cx);
        let popover = Self::profile_popover(id, "author", name, trigger, profile, card, cx);
        let status = post_row::author_status("post", post, cx);
        if tag.is_none()
            && status.is_none()
            && post.ai_generated.is_none()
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
                .type_style(style::META, &theme)
                .text_color(theme.colors.muted_foreground)
                .child(position)
        });
        Some(
            div()
                .flex()
                .items_center()
                .gap(UiTheme::read(cx).space(1.5))
                .child(popover)
                .children(note)
                .children(position)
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

    /// `trigger` wrapped in a webhook post's card, which names the person
    /// who made the integration (`profile`) rather than offering to message
    /// them, as the webapp's does.
    #[allow(clippy::too_many_arguments)]
    fn webhook_popover(
        id: &SharedString,
        slot: &'static str,
        post: &Post,
        webhook: &crate::webhooks::Webhook,
        trigger: impl IntoElement,
        profile: &UserProfile,
        card: usize,
        _cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let (card_id, webhook, name, creator) = (
            id.clone(),
            webhook.clone(),
            post.author.clone(),
            profile.username.clone(),
        );
        let popover = hover_popover(
            gpui_kit::ElementId::Name(format!("post.{id}.{slot}.{card}").into()),
            post.author.clone(),
        )
        .trigger(trigger)
        .content(move |_, cx| crate::webhooks::card(&card_id, &webhook, &name, &creator, cx));
        div()
            .id(gpui_kit::ElementId::Name(
                format!("post.{id}.{slot}.click").into(),
            ))
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(popover)
            .into_any_element()
    }

    /// `trigger` wrapped in the author's profile card: resting on it opens
    /// the card, and a click or Enter pins it (gpuicn's hover popover,
    /// #118). `slot` keeps the avatar's card and the name's apart.
    #[allow(clippy::too_many_arguments)]
    fn profile_popover(
        id: &SharedString,
        slot: &'static str,
        label: impl Into<SharedString>,
        trigger: impl IntoElement,
        profile: UserProfile,
        card: usize,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let label = label.into();
        let view = cx.entity().downgrade();
        let card_id = id.clone();
        let popover = hover_popover(
            gpui_kit::ElementId::Name(format!("post.{id}.{slot}.{card}").into()),
            label,
        )
        .trigger(trigger)
        .content(move |_, cx| {
            let (message_view, mention_view, view_view, add_view, status_view) = (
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
            let close_view = view.clone();
            if profile.attributes.is_none() {
                let (view, user_id) = (view.clone(), profile.user_id.clone());
                cx.defer(move |cx| {
                    view.update(cx, |_, cx| cx.emit(ChannelEvent::ProfileShown(user_id)))
                        .ok();
                });
            }
            // Each action closes the card and bumps its id so reopening starts clean.
            let close = |this: &mut Self, cx: &mut Context<Self>| {
                this.profile_cards += 1;
                this.notify_transcript(cx);
            };
            profile_card(
                &card_id,
                &profile,
                ProfileActions {
                    on_message: Box::new(move |_, cx| {
                        let event = ChannelEvent::OpenDirect {
                            user_id: message_profile.user_id.clone(),
                            username: message_profile.username.clone(),
                            display_name: message_profile.display_name.clone(),
                        };
                        message_view
                            .update(cx, |this, cx| {
                                close(this, cx);
                                cx.emit(event);
                            })
                            .ok();
                    }),
                    on_mention: Box::new(move |window, cx| {
                        if own {
                            mention_view.update(cx, |this, cx| close(this, cx)).ok();
                            window.dispatch_action(Box::new(crate::profile::EditProfile), cx);
                            return;
                        }
                        let text = format!("@{} ", mention_profile.username);
                        mention_view
                            .update(cx, |this, cx| {
                                close(this, cx);
                                this.composer.update(cx, |composer, cx| {
                                    composer.insert(text, window, cx);
                                    composer.focus(window, cx);
                                })
                            })
                            .ok();
                    }),
                    on_view: Some(Box::new(move |_, cx| {
                        let event = ChannelEvent::ViewProfile(view_profile.clone());
                        view_view
                            .update(cx, |this, cx| {
                                close(this, cx);
                                cx.emit(event);
                            })
                            .ok();
                    })),
                    on_set_status: own.then(|| -> crate::profile::ProfileAction {
                        Box::new(move |window, cx| {
                            status_view.update(cx, |this, cx| close(this, cx)).ok();
                            window.dispatch_action(Box::new(crate::profile::SetStatus), cx);
                        })
                    }),
                    on_add_to_channel: (!own).then(|| -> crate::profile::ProfileAction {
                        Box::new(move |_, cx| {
                            let event = ChannelEvent::AddToChannel(add_profile.clone());
                            add_view
                                .update(cx, |this, cx| {
                                    close(this, cx);
                                    cx.emit(event);
                                })
                                .ok();
                        })
                    }),
                    on_close: Box::new(move |_, cx| {
                        close_view.update(cx, |this, cx| close(this, cx)).ok();
                    }),
                    channel: Some(Box::new({
                        let view = view.clone();
                        move |cx| {
                            view.upgrade()?
                                .read(cx)
                                .model
                                .as_ref()
                                .map(|model| model.id.clone())
                        }
                    })),
                },
                cx,
            )
        });
        // A click pins the card; it must not also reach the row, which
        // opens the thread (#680).
        div()
            .id(gpui_kit::ElementId::Name(
                format!("post.{id}.{slot}.click").into(),
            ))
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

    #[allow(clippy::too_many_arguments)]
    fn post_row(
        (channel, post_index, continuation): (&Rc<ChannelModel>, usize, bool),
        profile: Option<&UserProfile>,
        editor: Option<&crate::post_row::EditBox>,
        highlight: MessageHighlight,
        (
            (away, settling),
            previews_collapsed,
            profile_card,
            no_reactions,
            image_width,
            picking,
            density,
            spotlight,
        ): (
            (bool, bool),
            bool,
            usize,
            bool,
            f32,
            bool,
            MessageDensity,
            bool,
        ),
        menus: &crate::interactive::Menus,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let post = &channel.posts[post_index];
        let theme = UiTheme::read(cx).clone();
        let id = post.id.clone();
        let view = cx.entity().downgrade();
        let avatar = Self::avatar(id.clone(), post, profile, profile_card, cx);
        let author = Self::author_name(&id, post, profile, (profile_card, density), cx);
        let above_body = post
            .reply_to
            .as_ref()
            .map(|context| Self::reply_context(post, context, cx).into_any_element());
        let sent = post.status == PostStatus::Sent;
        let mut row = post_message(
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
                embeds: Some((menus, previews_collapsed)),
                reactable: !no_reactions,
                image_width,
                author_zone: profile.and_then(|profile| profile.time_zone.as_deref()),
                settling,
            },
            cx,
        )
        .density(density)
        // Under a divider or a code block, the bar stays in the row: over
        // the row above it would hide the label or the block's edge (#2148).
        .actions_inset(bar_inset(channel, post_index))
        // The person picked with "Highlight their messages" (#1871), under
        // any other highlight and apart from the own-message tint.
        .when(spotlight && highlight == MessageHighlight::None, |row| {
            row.bg(theme.colors.warning.opacity(0.12))
        })
        .on_gutter_click({
            let (view, id) = (view.clone(), id.clone());
            move |_, window, cx| {
                view.update(cx, |this, cx| {
                    if this.picking.is_some() {
                        this.toggle_picked(&id, cx);
                    } else {
                        this.select_post(&id, window, cx)
                    }
                })
                .ok();
            }
        })
        // A click on the message opens its thread, as in Mattermost
        // (#680), and Alt+click marks it unread (#1004); links, buttons
        // and a text selection keep their own.
        .when(sent && editor.is_none(), |row| {
            let (view, root, unread) = (view.clone(), post.thread_root(), id.clone());
            let replies = click_to_reply(cx);
            row.on_click(move |event, _, cx| {
                let alt = event.modifiers().alt;
                view.update(cx, |this, cx| {
                    // While picking messages, a click picks (#1499).
                    if this.picking.is_some() {
                        this.toggle_picked(&unread, cx);
                        return;
                    }
                    let event = if alt {
                        ChannelEvent::MarkUnread(unread.clone())
                    } else if replies {
                        ChannelEvent::OpenThread(root.clone())
                    } else {
                        return;
                    };
                    cx.emit(event);
                })
                .ok();
            })
        })
        // The hover toolbar is built only for the hovered or selected row
        // (#674). A phone uses a long press instead.
        // No toolbar while picking messages: a click picks (#1499).
        .when(!picking && !gpui_kit::is_mobile(), |row| {
            row.actions_with({
                // Keep the same snapshot as the row, without cloning a post
                // (including files and reactions) for every layout pass.
                let (view, channel) = (view.clone(), channel.clone());
                move |_, cx| Self::hover_actions(&view, &channel.posts[post_index], cx)
            })
        })
        .px(scaled(&theme, metrics::GUTTER));
        if let Some(summary) = &post.replies {
            // Under the reactions, as in Mattermost.
            row = row.footer(Self::reply_footer(&id, summary, cx));
        }
        let at_view = cx.weak_entity();
        // Right-click selects the row and opens the same actions as the
        // toolbar's "More" button, plus reply and react (PLAN §4.2). It
        // opens on release, after a link under the pointer has had the
        // chance to open its own menu instead (#757).
        div()
            .id(gpui_kit::ElementId::Name(format!("post.{id}.row").into()))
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
            .child(row)
    }

    /// A post's hover toolbar: the shared one, with the buttons the user
    /// chose (#1663): reply in thread and save unless turned off, and
    /// forward, copy link, mark as unread and pin when turned on.
    fn hover_actions(
        view: &gpui_kit::WeakEntity<Self>,
        post: &Post,
        cx: &mut App,
    ) -> gpui_kit::AnyElement {
        let id = post.id.clone();
        let buttons = crate::settings::SettingsStore::try_global(cx)
            .map(|store| store.read(cx).get().hover_buttons)
            .unwrap_or_default();
        let mut extra = Vec::new();
        if buttons.reply {
            let root = post.thread_root();
            extra.push(extra_action(
                view,
                &id,
                "reply",
                LucideIcon::MessageSquareReply,
                t!("chan-reply-in-thread"),
                move |_, _, cx| cx.emit(ChannelEvent::OpenThread(root.clone())),
                cx,
            ));
        }
        if buttons.forward {
            let forward = id.clone();
            extra.push(extra_action(
                view,
                &id,
                "forward",
                LucideIcon::Forward,
                t!("chan-forward"),
                move |_, _, cx| cx.emit(ChannelEvent::Forward(forward.clone())),
                cx,
            ));
        }
        if buttons.copy_link {
            let link = id.clone();
            extra.push(extra_action(
                view,
                &id,
                "copy-link",
                LucideIcon::Link,
                t!("chan-copy-link"),
                move |_, _, cx| cx.emit(ChannelEvent::CopyLink(link.clone())),
                cx,
            ));
        }
        if buttons.mark_unread {
            let unread = id.clone();
            extra.push(extra_action(
                view,
                &id,
                "unread",
                LucideIcon::MailOpen,
                t!("chan-mark-unread"),
                move |_, _, cx| cx.emit(ChannelEvent::MarkUnread(unread.clone())),
                cx,
            ));
        }
        if buttons.pin {
            let pin = id.clone();
            extra.push(extra_action(
                view,
                &id,
                "pin",
                pin_icon(post.pinned),
                if post.pinned {
                    t!("chan-unpin")
                } else {
                    t!("chan-pin")
                },
                move |this, _, cx| this.toggle_pin(pin.clone(), cx),
                cx,
            ));
        }
        if buttons.save {
            let save = id.clone();
            extra.push(extra_action(
                view,
                &id,
                "save",
                save_icon(post.saved),
                if post.saved {
                    t!("chan-unsave")
                } else {
                    t!("chan-save")
                },
                move |this, _, cx| this.toggle_save(save.clone(), cx),
                cx,
            ));
        }
        post_row::hover_actions(view, post, extra, cx)
    }

    /// A system message (#104, #624): an icon for the kind of change, then
    /// one line per event with the people in it set in the body color and
    /// the rest muted. The time shows in the gutter on hover, like a
    /// continuation, and there are no actions.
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
        let first = names
            .first()
            .map(|name| name.to_string())
            .unwrap_or_default();
        let label = t!(
            "chan-fold",
            count = posts.len(),
            name = first,
            others = names.len().saturating_sub(1)
        );
        let id = posts
            .first()
            .map(|post| post.id.clone())
            .unwrap_or_default();
        let slot = scaled(&theme, metrics::ROW_SLOT);
        let open =
            cx.listener(move |this, _: &gpui_kit::ClickEvent, _, cx| this.unfold(id.clone(), cx));
        div()
            .px(scaled(&theme, metrics::GUTTER))
            .py(theme.space(1.))
            .flex()
            .items_center()
            .gap(theme.space(2.))
            .child(
                div().flex_shrink_0().w(slot).flex().justify_center().child(
                    lucide(LucideIcon::Bot)
                        .size(scaled(&theme, metrics::ICON_SMALL))
                        .text_color(theme.colors.muted_foreground),
                ),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .type_style(style::META, &theme)
                    .text_color(theme.colors.muted_foreground)
                    .child(label.clone()),
            )
            .child(
                Button::new(gpui_kit::ElementId::Name(
                    format!("fold.{}", posts.first().map_or("", |post| post.id.as_ref())).into(),
                ))
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .label(t!("chan-fold-show"))
                .aria_label(t!("chan-fold-show-label", what = label.to_string()))
                .on_click(open),
            )
    }

    fn system_row(
        post: &Post,
        density: MessageDensity,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let time: SharedString = ClockFormat::current(cx).format(post.time).into();
        let lines: Vec<&str> = post
            .body
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect();
        let icon = system_icon(&lines);
        let slot = scaled(&theme, metrics::ROW_SLOT);
        Message::new(gpui_kit::ElementId::Name(
            format!("post.{}", post.id).into(),
        ))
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
                        .size(slot)
                        .rounded_full()
                        .bg(theme.colors.muted)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            lucide(icon)
                                .size(scaled(&theme, metrics::ICON_TINY))
                                .text_color(theme.colors.muted_foreground),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .children(lines.into_iter().map(|line| {
                            let mut text = div().text_color(theme.colors.muted_foreground);
                            for (span, people) in system_spans(line) {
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

    /// The thread line under a post with replies: who replied, how many,
    /// when last, and Follow. Clicking it opens the thread.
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
        div()
            .id(gpui_kit::ElementId::Name(
                format!("post.{}.replying", post.id).into(),
            ))
            .role(gpui_kit::Role::Button)
            .aria_label(t!(
                "chan-replying-label",
                name = context.author.to_string(),
                excerpt = context.excerpt.to_string(),
            ))
            .w_full()
            .min_w_0()
            .flex()
            .items_center()
            .gap(theme.space(1.))
            .pb(theme.space(0.5))
            .cursor_pointer()
            .type_style(style::META, &theme)
            .text_color(theme.colors.muted_foreground)
            .hover(|style| style.text_color(theme.colors.foreground))
            .on_click(
                cx.listener(move |_, _, _, cx| cx.emit(ChannelEvent::OpenThread(root.clone()))),
            )
            .child(
                lucide(LucideIcon::MessageSquareReply)
                    .flex_shrink_0()
                    .size(scaled(&theme, metrics::ICON_TINY)),
            )
            .child(div().flex_shrink_0().child(t!("chan-replying-before")))
            .child(
                div()
                    .flex_shrink_0()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .child(whose),
            )
            .child(div().flex_shrink_0().child(t!("chan-replying-after")))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(context.excerpt.clone()),
            )
    }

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
        div()
            .id(gpui_kit::ElementId::Name(
                format!("post.{id}.thread").into(),
            ))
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
            .flex()
            .items_center()
            .gap(theme.space(2.))
            .cursor_pointer()
            .hover(|style| style.bg(theme.colors.accent))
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
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(theme.space(1.5))
                    .type_style(style::UI_STRONG, &theme)
                    .text_color(quiet)
                    .child(
                        lucide(LucideIcon::Reply)
                            .size(scaled(&theme, metrics::ICON_SMALL))
                            .text_color(quiet),
                    )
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
                div()
                    .debug_selector(move || selector.clone())
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(theme.space(1.5))
                    .type_style(style::UI_STRONG, &theme)
                    .text_color(crate::contrast::new_replies(&theme.colors))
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
                Button::new(gpui_kit::ElementId::Name(
                    format!("post.{id}.thread.follow").into(),
                ))
                .size(ButtonSize::Xs)
                .style_with(move |base| {
                    let colors = follow_theme.colors;
                    let ghost = style_button(
                        base,
                        false,
                        ButtonVariant::Ghost,
                        ButtonSize::Xs,
                        &follow_theme,
                    );
                    if following {
                        let link = colors.link();
                        ghost
                            .text_color(link)
                            .bg(link.opacity(0.12))
                            .hover(move |style| style.bg(link.opacity(0.2)))
                    } else {
                        let text = colors.foreground;
                        ghost
                            .text_color(text)
                            .hover(move |style| style.bg(text.opacity(0.08)))
                    }
                })
                .label(if summary.following {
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
        if self.refused_offline(
            if following_now {
                "unfollow thread" // i18n-ignore: an offline key
            } else {
                "follow thread" // i18n-ignore: an offline key
            },
            cx,
        ) {
            return;
        }
        let mut following = None;
        self.mutate_post(
            &id,
            |post| {
                if let Some(summary) = post.replies.as_mut() {
                    summary.following = !summary.following;
                    following = Some(summary.following);
                } else if let Some(follows) = post.follow_message.as_mut() {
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
        MessageList::new("channel.transcript", &self.list, move |index, _, cx| {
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
                    // A click on a day opens Jump to date, as in Slack.
                    Some(Row::Day(label)) => div()
                        .id(gpui_kit::ElementId::Name(
                            format!("day.jump.{label}").into(),
                        ))
                        .role(gpui_kit::Role::Button)
                        .aria_label(t!("chan-day-jump", day = label.to_string()))
                        .cursor_pointer()
                        .on_click({
                            let view = view.clone();
                            move |_, window, cx| {
                                view.update(cx, |this, cx| this.open_jump_date(window, cx));
                            }
                        })
                        .child(day_divider(
                            gpui_kit::ElementId::Name(format!("day.{label}").into()),
                            label.clone(),
                            cx,
                        ))
                        .into_any_element(),
                    Some(Row::NewMessages) => {
                        let label = new_messages
                            .get_or_init(|| new_messages_label(&channel, at_end, !compact, cx))
                            .clone();
                        match index.checked_sub(1).and_then(|at| rows.get(at)) {
                            Some(Row::Day(day)) => div()
                                .id("new-messages.day.jump")
                                .role(gpui_kit::Role::Button)
                                .aria_label(t!("chan-day-jump", day = day.to_string()))
                                .cursor_pointer()
                                .on_click({
                                    let view = view.clone();
                                    move |_, window, cx| {
                                        view.update(cx, |this, cx| this.open_jump_date(window, cx));
                                    }
                                })
                                .child(new_messages_day_divider(
                                    "new-messages",
                                    day.clone(),
                                    label,
                                    cx,
                                ))
                                .into_any_element(),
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
                        // A webhook posts under its own name; its card
                        // names the person who made it.
                        let profile = if post.webhook.is_some() {
                            channel
                                .profiles
                                .iter()
                                .find(|profile| profile.user_id == post.author_id)
                        } else {
                            profiles
                                .get(&post.author)
                                .and_then(|&at| channel.profiles.get(at))
                        };
                        view.update(cx, |this, cx| {
                            let editor = this
                                .editing
                                .as_ref()
                                .filter(|editing| editing.post == post.id)
                                .map(|editing| crate::post_row::EditBox {
                                    composer: editing.composer.clone(),
                                    heading: editing.heading.clone(),
                                    date: this.jump_date.clone(),
                                    cap: this.composer_cap,
                                    removed: editing.removed.clone(),
                                    added: editing.added.uploads().to_vec(),
                                });
                            let highlight = this.row_highlight(index, post);
                            let away = this.away;
                            let previews_collapsed =
                                SettingsStore::global(cx).read(cx).get().previews_collapsed(
                                    &post.id,
                                    this.model.as_ref().map(|model| model.id.as_ref()),
                                );
                            let settling = crate::post_row::settling(
                                post,
                                away,
                                this.send_grace.slow_through(),
                            );
                            let row = Self::post_row(
                                (&channel, *post_index, continuation),
                                profile,
                                editor.as_ref(),
                                highlight,
                                (
                                    (away, settling),
                                    previews_collapsed,
                                    this.profile_cards,
                                    !this.may_react(),
                                    this.inline_image_width(),
                                    this.picking.is_some(),
                                    density_in(&channel.id, cx),
                                    this.spotlight
                                        .as_ref()
                                        .is_some_and(|(id, _)| *id == post.author_id),
                                ),
                                &this.action_menus,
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
                                        view.update(cx, |this, cx| this.notify_transcript(cx)).ok();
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
        .track_focus(&self.list_focus)
        .selected(self.selection)
        .selectable({
            let rows = self.rows.clone();
            move |index, _| matches!(rows.get(index), Some(Row::Post(_)))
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
        .size_full()
        .pt(theme.space(2.))
        .pb(theme.space(1.))
    }

    /// Up, Down or Escape moved the selection; Escape hands focus back to
    /// the composer (PLAN §4.2).
    fn select_row(&mut self, index: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.selection = index;
        if index.is_none() {
            self.composer
                .update(cx, |composer, cx| composer.focus(window, cx));
        }
        self.notify_transcript(cx);
    }

    /// Enters selection mode on the newest post, from Shift+Tab in the
    /// composer or a gutter click.
    fn select_newest(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let newest = self
            .rows
            .iter()
            .rposition(|row| matches!(row, Row::Post(_)));
        if newest.is_some() {
            self.selection = newest;
            window.focus(&self.list_focus, cx);
            self.notify_transcript(cx);
        }
    }

    /// Single keys on the selected post, as in Discord, listed in the
    /// shortcut sheet from [`actions::MESSAGE_KEYS`]. Keys with a modifier
    /// are left to the keymap. Returns whether the key was used.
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
        let Some(Row::Post(index)) = selected.and_then(|row| self.rows.get(row).cloned()) else {
            return false;
        };
        let Some(post) = self
            .model
            .as_ref()
            .and_then(|m| m.posts.get(index))
            .cloned()
        else {
            return false;
        };
        let id = post.id.clone();
        match keystroke.key.as_str() {
            // Some keyboards report the capital with Shift.
            "r" | "R" if modifiers.shift => {
                cx.emit(ChannelEvent::OpenThreadWindow(post.thread_root()))
            }
            "u" | "U" if modifiers.shift => self.read_up_to(&id, cx),
            "r" => cx.emit(ChannelEvent::OpenThread(post.thread_root())),
            "e" if editable_now(&post, cx) => {
                self.selection = None;
                self.start_edit(id, window, cx);
            }
            "delete" | "backspace"
                if deletable(
                    &post,
                    self.away,
                    self.model.as_ref().is_some_and(|model| model.delete_others),
                ) =>
            {
                self.ask_delete(id, window, cx)
            }
            "+" | "=" if keystroke.key == "+" || modifiers.shift => self.open_picker(Some(id), cx),
            "p" => self.toggle_pin(id, cx),
            "s" => self.toggle_save(id, cx),
            "u" => cx.emit(ChannelEvent::MarkUnread(id)),
            "f" => cx.emit(ChannelEvent::Forward(id)),
            "t" if post.replies.is_some() => self.toggle_follow(id, cx),
            "c" => {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(post.body.to_string()))
            }
            "l" => cx.emit(ChannelEvent::CopyLink(id)),
            "w" => match crate::nudges::toggle_default(&post, &self.place().channel, cx) {
                Some(false) => cx.emit(ChannelEvent::Notice(t!("nudge-cancelled"))),
                Some(true) => {}
                None => return false,
            },
            "o" => match first_web_link(&post, cx) {
                Some(url) => self.open_post_link(url, cx),
                None => return false,
            },
            "h" if hideable(&post) => crate::hidden_users::hide_post(&id, true, cx),
            "q" if self.place().write && quotable(&post) => {
                self.selection = None;
                self.quote(&id, window, cx);
            }
            "enter" => return self.open_selected_images(id, window, cx),
            _ if crate::pointer_menu::is_menu_key(keystroke) => {
                let at = crate::pointer_menu::at_row(self.selected_at, cx);
                self.open_post_menu(&id, at, window, cx);
            }
            _ => return false,
        }
        self.notify_transcript(cx);
        true
    }

    /// The picked messages "Delete" can take (#1889): every one the user's
    /// own and sent, else none.
    fn picked_deletable(&self) -> Vec<SharedString> {
        let (Some(picked), Some(model)) = (self.picking.as_ref(), self.model.as_ref()) else {
            return Vec::new();
        };
        let posts: Vec<&Post> = model
            .posts
            .iter()
            .filter(|post| picked.contains(&post.id))
            .collect();
        if posts.is_empty()
            || posts
                .iter()
                .any(|post| !post.mine || post.status != PostStatus::Sent)
        {
            return Vec::new();
        }
        posts.into_iter().map(|post| post.id.clone()).collect()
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

    /// Opens "Delete message?" for `id` (PLAN §4.5).
    fn ask_delete(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        // A waiting send is discarded here; a sent one needs the server.
        let sent = self
            .shown_post(&id)
            .is_some_and(|post| post.status == PostStatus::Sent);
        if sent && self.refused_offline("delete", cx) {
            return;
        }
        // With Undo delete on, the user's own message without replies goes
        // straight into the hold, whose Undo takes it back: asking first as
        // well is two steps for one choice (#2145).
        let held =
            sent && self.shown_post(&id).is_some_and(|post| {
                post.mine
                    && Remote::of(post).is_none()
                    && post
                        .replies
                        .as_ref()
                        .is_none_or(|summary| summary.count == 0)
            }) && crate::held_deletes::waits(true, cx);
        if held {
            self.delete_post(id, window, cx);
            return;
        }
        self.deleting = Some(id);
        self.deleting_picked.clear();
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
        Some(
            div()
                .flex_shrink_0()
                .px(theme.space(4.))
                .py(theme.space(1.))
                .flex()
                .items_center()
                .gap(theme.space(2.))
                .bg(theme.colors.destructive.opacity(0.08))
                .type_style(style::META, &theme)
                .text_color(theme.colors.foreground)
                .child(
                    lucide(LucideIcon::CircleAlert)
                        .size(scaled(&theme, metrics::ICON_SMALL))
                        .text_color(theme.colors.destructive),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(t!("chan-not-sent-count", count = failed.len())),
                )
                .child(
                    Button::new("channel.failed.retry-all")
                        .variant(ButtonVariant::Link)
                        .size(ButtonSize::Xs)
                        .label(t!("chan-retry-all"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            // In the order written, so the channel keeps it.
                            let failed = this
                                .model
                                .as_ref()
                                .map(|model| failed_posts(model))
                                .unwrap_or_default();
                            for id in failed {
                                this.retry(id, cx);
                            }
                        })),
                ),
        )
    }

    /// Above the transcript while one person's messages are highlighted
    /// (#1871): who, and Stop.
    fn spotlight_bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (_, name) = self.spotlight.as_ref()?;
        let theme = UiTheme::read(cx).clone();
        Some(
            div()
                .flex_shrink_0()
                .px(theme.space(4.))
                .py(theme.space(1.))
                .flex()
                .items_center()
                .gap(theme.space(2.))
                .bg(theme.colors.warning.opacity(0.12))
                .type_style(style::META, &theme)
                .text_color(theme.colors.foreground)
                .child(
                    lucide(LucideIcon::Highlighter)
                        .size(scaled(&theme, metrics::ICON_SMALL))
                        .text_color(theme.colors.muted_foreground),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(t!("chan-spotlight-on", name = name.to_string())),
                )
                .child(
                    Button::new("channel.spotlight.stop")
                        .variant(ButtonVariant::Link)
                        .size(ButtonSize::Xs)
                        .label(t!("chan-spotlight-stop-short"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.spotlight = None;
                            this.list.update(cx, |list, cx| list.remeasure(cx));
                            this.notify_transcript(cx);
                        })),
                ),
        )
    }

    /// Selection wins over permalink: the reader's own choice comes first,
    /// then the row they asked for. A post that mentions the reader gets no
    /// row treatment, as in Mattermost; its mention chip is highlighted.
    fn row_highlight(&self, row: usize, post: &Post) -> MessageHighlight {
        if self
            .picking
            .as_ref()
            .is_some_and(|picked| picked.contains(&post.id))
        {
            MessageHighlight::Selected
        } else if self.picking.is_some() {
            MessageHighlight::None
        } else if self.selection == Some(row) {
            MessageHighlight::Selected
        } else if self.permalink.as_ref() == Some(&post.id) {
            MessageHighlight::Permalink
        } else {
            MessageHighlight::None
        }
    }

    fn composer(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let send_on = SettingsStore::global(cx).read(cx).get().send_on;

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
        let link_preview = self.link.preview(
            "composer.link-preview",
            cx,
            cx.listener(|this, _, _, cx| {
                this.link.remove();
                cx.notify();
            }),
            cx.listener(|this, _, window, cx| {
                if let Some((range, titled)) = this.link.titled() {
                    format_bar::replace_range(&this.composer, range, titled, window, cx);
                    this.focus_composer(window, cx);
                }
            }),
        );
        let chips: Vec<Attachment> = self
            .tray
            .uploads()
            .iter()
            .map(|upload| self.upload_chip(upload, cx))
            .collect();
        let tray = crate::attachments::upload_tray("composer", &self.tray, chips, cx);
        let mut key = gpui_kit::KeyContext::new_with_defaults(cx.platform_info().os);
        key.add("Composer"); // i18n-ignore: a key context
        // Up and Shift+Up mean the last message only from the text itself,
        // not in a menu of the box.
        let text = gpui_kit::Focusable::focus_handle(self.composer.read(cx), cx);
        if self.draft_len == 0 && text.contains_focused(window, cx) {
            key.add("empty");
        }
        div()
            .key_context(key)
            .on_action(cx.listener(|this, _: &EditLastMessage, window, cx| {
                if let Some(id) = this.last_own_post() {
                    this.start_edit(id, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &actions::UndoEdit, window, cx| {
                this.undo_edit_here(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ReplyToLastMessage, _, cx| {
                if let Some(post) = this.model.as_ref().and_then(|m| m.last_message()) {
                    cx.emit(ChannelEvent::OpenThread(post.thread_root()));
                }
            }))
            .on_action(
                cx.listener(|this, _: &UploadFiles, window, cx| this.choose_files(window, cx)),
            )
            .on_action(cx.listener(|this, _: &actions::TogglePreview, _, cx| {
                this.previewing = !this.previewing;
                cx.notify();
            }))
            .on_action(
                cx.listener(|this, _: &actions::PastePlainText, window, cx| {
                    format_bar::paste_plain(&this.composer, window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &actions::PasteAsQuote, window, cx| {
                format_bar::paste_quote(&this.composer, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &actions::ToggleEmojiPicker, window, cx| {
                    let features = crate::priority::Features::read(cx);
                    if features.no_emoji_picker && !features.gifs {
                        return;
                    }
                    if this.picker_open {
                        this.close_picker(window, cx);
                    } else {
                        this.open_picker(None, cx);
                    }
                }),
            )
            .on_action(
                cx.listener(|this, _: &actions::PreviousSentMessage, window, cx| {
                    this.sent_message_key(true, window, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &actions::NextSentMessage, window, cx| {
                    this.sent_message_key(false, window, cx)
                }),
            )
            .on_action(|_: &actions::ToggleFormatting, _, cx| composer_box::toggle_format_bar(cx))
            .flex_shrink_0()
            .px(scaled(&theme, metrics::GUTTER))
            .pt(theme.space(1.))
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
            .children(link_preview)
            .children(tray)
            .children(format_bar::preview_box(
                "composer.preview",
                self.composer_cap,
                self.previewing,
                &self.composer,
                cx,
            ))
            .children(crate::slash::error_line(
                "composer.command-error",
                self.slash.error(),
                cx,
            ))
            .child({
                // The channel's color tag runs down the composer's side,
                // a reminder of where the message will go (#1667).
                let tag = self.model.as_ref().and_then(|model| {
                    crate::user_notes::tags(cx)
                        .get(model.id.as_ref())
                        .and_then(|name| crate::sidebar::ColorTag::from_name(name))
                });
                let send = style::tipped(
                    "composer.send.tip",
                    actions::send_tooltip(&t!("chan-send"), send_on),
                    Button::new("composer.send")
                        .variant(ButtonVariant::Default)
                        .size(ButtonSize::IconSm)
                        .aria_label(t!("chan-send"))
                        .disabled(!self.can_send())
                        .on_click(cx.listener(|this, _, window, cx| {
                            let text = this.composer.read(cx).value(cx);
                            this.send(text, window, cx)
                        }))
                        .child(if self.tray.is_queued() {
                            Spinner::new("composer.send.spinner")
                                .color(theme.colors.primary_foreground)
                                .into_any_element()
                        } else {
                            lucide(LucideIcon::SendHorizontal)
                                .size(scaled(&theme, metrics::ICON))
                                .text_color(theme.colors.primary_foreground)
                                .into_any_element()
                        }),
                )
                // Right-click: send and remind me if no reply (#1601).
                .on_mouse_down(
                    gpui_kit::MouseButton::Right,
                    cx.listener(|this, event: &gpui_kit::MouseDownEvent, window, cx| {
                        if !this.can_send() || this.draft_len == 0 || this.burn {
                            return;
                        }
                        let mut items = this.send_and_remind_items(true, cx);
                        items.push(MenuItem::separator());
                        items.extend(this.also_send_item(cx));
                        items.extend(this.send_online_item(cx));
                        items.extend(this.set_aside_item(cx));
                        this.open_menu("composer.send", items, event.position, window, cx);
                    }),
                );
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
                let field =
                    composer_box::ComposerBox::new("composer", &self.composer, self.composer_cap)
                        .tools(format_bar::format_tools(
                            &self.composer,
                            &self.heading_menu,
                            &self.jump_date,
                        ))
                        .tools([
                            priority,
                            composer_box::Tool::in_menu(message, row(Self::burn_row)),
                            composer_box::Tool::in_menu(message, row(Self::saved_replies_row)),
                            composer_box::preview_tool(self.previewing),
                            composer_box::help_tool(),
                        ])
                        .header(self.priority_tag(cx))
                        .header(self.burn_tag(cx))
                        .attach(cx.listener(|this, _, window, cx| this.choose_files(window, cx)))
                        .trailing(emoji)
                        .trailing(self.schedule_button(cx))
                        .trailing(Some(send));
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
                    .child(div().flex_1().min_w_0().child(field))
            })
    }

    /// The line under the composer: who is typing, the draft's length once
    /// it runs long, and Help.
    fn composer_footer(&self, channel: &ChannelModel, cx: &mut Context<Self>) -> gpui_kit::Div {
        let theme = UiTheme::read(cx).clone();
        let max = self.max_post_size();
        let over = self.draft_len > max;
        let counter = DraftCounter::is_shown(self.draft_len, max)
            .then(|| self.draft_counter.clone().into_any_element());
        // Too long to send: offer it as a text file instead, as Discord
        // and Slack do (#1491).
        let as_file = (over && !crate::priority::Features::read(cx).no_attachments).then(|| {
            Button::new("composer.send-as-file")
                .variant(ButtonVariant::Link)
                .size(ButtonSize::Xs)
                .label(t!("chan-send-as-file"))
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
                    Skeleton::new(gpui_kit::ElementId::Name(
                        format!("channel.loading.{index}.avatar").into(),
                    ))
                    .size(avatar)
                    .rounded_full(),
                )
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(theme.space(2.))
                        .pt(theme.space(1.))
                        .child(
                            Skeleton::new(gpui_kit::ElementId::Name(
                                format!("channel.loading.{index}.author").into(),
                            ))
                            .w(theme.space(28.))
                            .h(theme.space(3.)),
                        )
                        .children(lines.iter().enumerate().map(|(line, fraction)| {
                            Skeleton::new(gpui_kit::ElementId::Name(
                                format!("channel.loading.{index}.{line}").into(),
                            ))
                            .w(gpui_kit::relative(*fraction))
                            .h(theme.space(3.))
                        })),
                )
        };
        div()
            .size_full()
            .flex()
            .flex_col()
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
        div()
            .size_full()
            .flex()
            .items_end()
            .justify_center()
            .p(theme.space(6.))
            .pb(theme.space(8.))
            .child(
                div()
                    .max_w(scaled(&theme, metrics::EMPTY_MAX_WIDTH))
                    .child(empty),
            )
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
                    Button::new("channel.load-again")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .label(t!("chan-load-again"))
                        .on_click(cx.listener(|this, _, _, cx| this.load_again(cx))),
                ),
            ),
        );
        div()
            .size_full()
            .flex()
            .items_end()
            .justify_center()
            .p(theme.space(6.))
            .pb(theme.space(8.))
            .child(
                div()
                    .max_w(scaled(&theme, metrics::EMPTY_MAX_WIDTH))
                    .child(empty),
            )
    }

    /// A channel with no posts yet: its purpose and a way to bring people in.
    fn empty_channel(channel: &ChannelModel, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let group = matches!(channel.kind, ChannelKind::Group { .. });
        let direct = group || matches!(channel.kind, ChannelKind::Direct { .. });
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
                        .child(
                            lucide(LucideIcon::UserPlus)
                                .size(scaled(&theme, metrics::ICON_SMALL))
                                .text_color(theme.colors.muted_foreground),
                        )
                        .child(t!("chan-add-members")),
                ),
            );
        }
        div()
            .size_full()
            .flex()
            .items_end()
            .justify_center()
            .p(theme.space(6.))
            .pb(theme.space(8.))
            .child(
                div()
                    .max_w(scaled(&theme, metrics::EMPTY_MAX_WIDTH))
                    .child(empty),
            )
    }

    fn empty(connected: bool, cx: &App) -> impl IntoElement + use<> {
        let theme = UiTheme::read(cx).clone();
        let header = div()
            .flex_shrink_0()
            .h(scaled(&theme, metrics::HEADER_HEIGHT))
            .px(scaled(&theme, metrics::GUTTER))
            .flex()
            .items_center()
            .gap(theme.space(1.5))
            .border_b(style::hairline())
            .border_color(theme.colors.border)
            .type_style(style::TITLE, &theme)
            .text_color(theme.colors.muted_foreground)
            .child(
                lucide(LucideIcon::Hash)
                    .size(scaled(&theme, metrics::ICON))
                    .text_color(theme.colors.muted_foreground),
            )
            .child(t!("chan-no-channel"));
        div().size_full().flex().flex_col().child(header).child({
            let (title, text) = empty_text(connected);
            style::centered_empty(LucideIcon::MessagesSquare, title, text, cx)
        })
    }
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
        self.delete.is_open()
            || self.source.is_open()
            || self.edit.read(cx).handle().is_open()
            || self.banner_edit.read(cx).handle().is_open()
            || self.notifications.read(cx).handle().is_open()
            || self.add_members.read(cx).handle().is_open()
            || self.leave.is_open()
            || self.channel_wide.is_open()
            || self.no_attachment.is_open()
            || self.duplicate.is_open()
            || self.private_link_check.is_open()
            || self.mistyped_check.is_open()
            || self.link_check.is_open()
            || self.secret_check.is_open()
            || self.send_guard.is_open()
            || self.file_rename.read(cx).handle().is_open()
            || self.reply_editor.read(cx).handle().is_open()
            || self.persistent.is_open()
            || self.archive.is_open()
            || self.ticks.is_open()
            || self.convert.is_open()
    }

    fn render_dialogs(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        div()
            .child(self.delete_dialog(window, cx))
            .child(crate::source_view::source_dialog(
                "channel.source",
                &self.source,
                self.source_body.as_ref(),
                self.source_wide,
                window,
                cx,
            ))
            .child(self.edit_dialog(window, cx))
            .child(self.banner_dialog(window, cx))
            .child(self.notifications_dialog(window, cx))
            .child(self.add_members_dialog(window, cx))
            .child(self.leave_dialog(window, cx))
            .child(self.channel_wide_dialog(window, cx))
            .child(self.no_attachment_dialog(window, cx))
            .child(self.duplicate_dialog(window, cx))
            .child(self.private_link_dialog(window, cx))
            .child(self.mistyped_dialog(window, cx))
            .child(self.link_check.dialog(
                "channel.link-check",
                cx.entity().downgrade(),
                |this| &mut this.link_check,
                Self::open_post_link,
                window,
                cx,
            ))
            .child(self.secret_dialog(window, cx))
            .child(self.guard_dialog(window, cx))
            .child({
                let handle = self.file_rename.read(cx).handle().clone();
                let popup = dialog_popup("file-rename.popup", t!("file-rename-title"), cx)
                    .child(self.file_rename.clone());
                crate::ui::dialog::dialog("file-rename", &handle, popup, window, cx)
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
            .child(self.persistent_dialog(window, cx))
            .child(self.archive_dialog(window, cx))
            .child(tick_tasks::dialog(self, window, cx))
            .child(self.convert_dialog(window, cx))
            .into_any_element()
    }
}

impl Render for ChannelView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.composer_cap = style::composer_cap(window, self.previewing);
        self.watch_relative_times(cx);
        let theme = UiTheme::read(cx).clone();
        let root = div()
            .key_context(actions::CHANNEL_VIEW)
            .size_full()
            .min_w_0()
            .flex()
            .flex_col()
            .bg(theme.colors.background)
            // Escape ends an edit or a selection first; only then does it
            // reach the window, which marks the channel read (#147).
            .on_action(cx.listener(|this, _: &actions::FindInChannel, window, cx| {
                this.open_find(window, cx)
            }))
            .on_action(cx.listener(|this, _: &MarkChannelRead, window, cx| {
                if this.picking.is_some() {
                    this.stop_picking(window, cx);
                } else if this.find.is_some() {
                    crate::find_bar::FindHost::close_find(this, window, cx);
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
        // Files dropped anywhere on the view go to its composer (#150).
        let overlay = crate::attachments::drop_overlay(
            "channel.drop",
            crate::attachments::drop_title(&channel.name, channel.kind.is_direct()),
            t!("chan-drop"),
            crate::attachments::preview_drop(),
            cx,
        );
        let compact = self.compact(UiTheme::read(cx));
        let width = self.list_width.clone();
        let view = cx.entity().downgrade();
        root.relative()
            .on_prepaint(move |bounds, _, cx| {
                let painted = f32::from(bounds.size.width);
                if (width.get() - painted).abs() >= 1. {
                    width.set(painted);
                    view.update(cx, |this, cx| this.notify_transcript(cx)).ok();
                }
            })
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.add_paths(paths.paths().iter().cloned(), cx)
            }))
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
            .child(transcript_area(
                body,
                self.picker_open && self.picker_at.is_none(),
            ))
            .children(self.failed_bar(cx))
            .map(|view| {
                if channel.archived
                    || channel.deactivated
                    || channel.rights.read_only
                    || channel.rights.remote_conversation
                    || channel.rights.no_shared_team
                {
                    view.child(Self::archived_note(&channel, cx)).child(
                        typing_line(&channel.typing, cx)
                            .children(self.written_meanwhile_hint(cx))
                            .relative()
                            .child(crate::link_status::over_line(
                                &self.link_status,
                                UiTheme::read(cx).space(4.),
                                cx,
                            )),
                    )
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
                            .child(
                                typing_line(&channel.typing, cx)
                                    .children(self.written_meanwhile_hint(cx))
                                    .relative()
                                    .child(crate::link_status::over_line(
                                        &self.link_status,
                                        UiTheme::read(cx).space(4.),
                                        cx,
                                    )),
                            ),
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
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .child(body)
        .when(picking, |area| {
            area.child(div().absolute().inset_0().block_mouse_except_scroll())
        })
}

/// Live draft character/word counter isolated as its own view so typing never
/// redraws `ChannelView` or `Transcript`.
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
        if self.len == len && self.words == words && self.max == max {
            return;
        }
        let was_shown = Self::is_shown(self.len, self.max);
        let now_shown = Self::is_shown(len, max);
        self.len = len;
        self.words = words;
        self.max = max;
        if was_shown || now_shown {
            cx.notify();
        }
    }
}

impl Render for DraftCounter {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let over = self.len > self.max;
        let near = over || self.len + self.max / 10 >= self.max;
        if !near && self.len < LONG_DRAFT {
            return div().into_any_element();
        }
        let theme = UiTheme::read(cx);
        div()
            .text_color(if over {
                theme.colors.destructive
            } else {
                theme.colors.muted_foreground
            })
            .child(if near {
                format!("{} / {}", self.len, self.max).into()
            } else {
                t!(
                    "chan-draft-count",
                    words = self.words,
                    characters = self.len
                )
            })
            .into_any_element()
    }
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
        channel.update(cx, |this, cx| this.transcript_body(window, cx))
    }
}

impl ChannelView {
    /// What [`Transcript`] draws: the messages, or what stands in for them.
    /// "Back to where you were" over the top of the list after a jump
    /// (#1506).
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
                    this.notify_transcript(cx);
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
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .flex()
                .flex_col()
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
            div()
                .id("channel.floating-day")
                // The message under it neither hovers nor opens.
                .occlude()
                .role(gpui_kit::Role::Button)
                .aria_label(t!("chan-day-jump", day = label.to_string()))
                .cursor_pointer()
                // It stays while the pointer is on it, to be clicked.
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    this.day_hovered = *hovered;
                    this.notify_transcript(cx);
                }))
                .on_click(cx.listener(|this, _, window, cx| {
                    cx.stop_propagation();
                    this.day_hovered = false;
                    this.open_jump_date(window, cx);
                }))
                .px(theme.space(3.))
                .h(theme.space(6.))
                .flex()
                .items_center()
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
                        .child(
                            lucide(LucideIcon::ArrowLeft)
                                .size(scaled(&theme, metrics::ICON_SMALL))
                                .text_color(theme.colors.foreground),
                        )
                        .child(t!("chan-jump-back"))
                        .on_click(cx.listener(|this, _, _, cx| this.jump_back(cx))),
                ),
        )
    }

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
                    cx.emit(ChannelEvent::PostAction(choice))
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

/// The picker's popover surface: gpuicn's popover colors and shadow around
/// the borderless picker.
/// A direct message's header beside the name: the other person's custom
/// status and the time where they are (#221); `None` when neither is known.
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
        div()
            .min_w_0()
            .flex_shrink(style::YIELD_FIRST)
            .overflow_hidden()
            .flex()
            .items_center()
            .gap(theme.space(3.))
            .pl(theme.space(2.))
            .border_l(style::hairline())
            .border_color(theme.colors.border)
            .type_style(style::UI, &theme)
            .text_color(muted)
            .children(person.status.as_ref().map(|status| {
                div()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(theme.space(1.5))
                    .child(crate::custom_status::emoji(
                        &status.emoji,
                        scaled(&theme, metrics::ICON_SMALL),
                        cx,
                    ))
                    .child(div().min_w_0().truncate().child(status.text.clone()))
            }))
            .children(time.map(|time| {
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(theme.space(1.))
                    .child(
                        lucide(LucideIcon::Clock)
                            .size(scaled(&theme, metrics::ICON_SMALL))
                            .text_color(muted),
                    )
                    .child(t!("chan-local-time", time = time.to_string()))
            }))
            .children(
                // Gives way first when the bar is narrow, rather than
                // running under the buttons on the right.
                last_online.map(|label| div().min_w_0().truncate().child(label)),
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
                    "composer.emoji.tip",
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
    if !dnd && !away && late.is_none() {
        return None;
    }
    let morning = schedule.filter(|_| late.is_some()).and_then(|view| {
        let zone = person.time_zone.as_deref()?;
        let at = crate::scheduled::their_morning(zone, jiff::Timestamp::now())?;
        let clock = crate::settings::ClockFormat::current(cx);
        let time = crate::scheduled::time_in(zone, at, clock)?;
        Some((view, at, time))
    });
    let muted = theme.colors.muted_foreground;
    let line = || {
        div()
            .flex()
            .items_center()
            .gap(theme.space(1.5))
            .type_style(style::META, &theme)
            .text_color(muted)
    };
    Some(
        div()
            .px(theme.space(4.))
            .pb(theme.space(1.))
            .flex()
            .flex_col()
            .gap(theme.space(0.5))
            .when(dnd, |notes| {
                notes.child(
                    line()
                        .child(
                            lucide(LucideIcon::CircleMinus)
                                .size(scaled(&theme, metrics::ICON_SMALL))
                                .text_color(theme.colors.destructive),
                        )
                        .child(t!("chan-dm-dnd", name = person.display_name.to_string())),
                )
            })
            .when(away, |notes| {
                notes.child(
                    line()
                        .child(
                            lucide(LucideIcon::Plane)
                                .size(scaled(&theme, metrics::ICON_SMALL))
                                .text_color(muted),
                        )
                        .child(t!("chan-dm-ooo", name = person.display_name.to_string())),
                )
            })
            .when_some(late, |notes, time| {
                notes.child(
                    line()
                        .child(
                            lucide(LucideIcon::Moon)
                                .size(scaled(&theme, metrics::ICON_SMALL))
                                .text_color(muted),
                        )
                        .child(t!(
                            "chan-dm-late",
                            name = person.display_name.to_string(),
                            time = time
                        ))
                        .when_some(morning, |line, (view, at, time)| {
                            line.child(
                                Button::new("composer.schedule-their-morning")
                                    .variant(ButtonVariant::Link)
                                    .size(ButtonSize::Xs)
                                    .child(t!(
                                        "chan-dm-late-schedule",
                                        time = time,
                                        user = person.display_name.to_string()
                                    ))
                                    .on_click(move |_, window, cx| {
                                        view.update(cx, |this, cx| this.schedule(at, window, cx))
                                            .ok();
                                    }),
                            )
                        }),
                )
            }),
    )
}

/// The typing line under the composer (#137), as in Mattermost. It is the
/// composer's bottom margin, so it keeps its height when nobody is typing
/// and the transcript does not jump, and no empty strip sits between the
/// last message and the composer (#678).
pub(crate) fn typing_line(names: &[SharedString], cx: &App) -> gpui_kit::Div {
    let theme = UiTheme::read(cx);
    div()
        .flex_shrink_0()
        .h(scaled(theme, metrics::TYPING_LINE))
        .px(theme.space(4.))
        .flex()
        .items_center()
        .gap(theme.space(2.))
        .type_style(style::META, theme)
        .text_color(theme.colors.muted_foreground)
        .when(
            SettingsStore::global(cx).read(cx).get().show_typing,
            |line| line.child(div().min_w_0().truncate().child(typing_text(names))),
        )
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
    typing_line(names, cx).child(
        div()
            .ml_auto()
            .flex()
            .flex_none()
            .items_center()
            .gap(theme.space(2.))
            .children(trailing),
    )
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
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(theme.space(4.))
        .min_w_0()
        .children(notices.into_iter().flatten())
}

/// `@` suggestions from `profiles` for `query` (lowercase): a person
/// matches by username prefix or anywhere in the name the user's format
/// shows (#156). The row reads that name, with the username under it
/// when it says something more.
/// `@here`, `@channel` and `@all`, after the people, as the webapp offers
/// them in a channel.
fn group_mentions(query: &str, limit: usize) -> Vec<ComposerSuggestion> {
    let groups = [
        ("here", t!("chan-mention-here")),
        ("channel", t!("chan-mention-channel")),
        ("all", t!("chan-mention-channel")),
    ];
    groups
        .iter()
        .filter(|(name, _)| name.starts_with(query))
        .take(limit)
        .map(|(name, what)| {
            ComposerSuggestion::new(format!("@{name}"), format!("@{name}"))
                .description(what.clone())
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
/// Shared by the channel and thread composers.
#[derive(Default)]
pub(crate) struct PeopleAsk {
    /// The `@` query the composer shows suggestions for, if any.
    asking: Option<String>,
    /// The server's matches for a typed `@name`, by what was typed.
    answer: Option<(String, Vec<UserProfile>)>,
}

impl PeopleAsk {
    /// Notes what the composer is completing; the term to ask the server
    /// about, once per `@` query.
    pub(crate) fn ask(&mut self, trigger: char, query: &str) -> Option<String> {
        if trigger != '@' {
            self.asking = None;
            return None;
        }
        let query = query.to_lowercase();
        if self.asking.as_deref() == Some(query.as_str()) {
            return None;
        }
        self.asking = Some(query.clone());
        self.answer
            .as_ref()
            .is_none_or(|(term, _)| *term != query)
            .then_some(query)
    }

    /// Keeps the server's matches for `term`; whether the composer still
    /// shows that query.
    pub(crate) fn answer(&mut self, term: &str, people: Vec<UserProfile>) -> bool {
        self.answer = Some((term.to_owned(), people));
        self.asking.as_deref() == Some(term)
    }

    /// Everyone the server last found.
    pub(crate) fn found(&self) -> impl Iterator<Item = &UserProfile> {
        self.answer.iter().flat_map(|(_, people)| people.iter())
    }

    /// The server's matches that still fit `query`.
    fn matches(&self, query: &str) -> impl Iterator<Item = &UserProfile> + use<'_> {
        let query = query.to_owned();
        self.answer
            .iter()
            .filter(move |(term, _)| query.starts_with(term.as_str()))
            .flat_map(|(_, people)| people.iter())
    }
}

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
                    group_mentions(&query, LIMIT - mentions.len())
                        .into_iter()
                        .map(|group| group.section(t!("chan-suggest-special"))),
                );
            }
            // Local people first, then whoever the server found, each once.
            let local: Vec<&UserProfile> = local.collect();
            let members: std::collections::HashSet<SharedString> = local
                .iter()
                .map(|profile| profile.username.clone())
                .collect();
            let mut seen = std::collections::HashSet::new();
            let mut found = people_suggestions(
                local
                    .into_iter()
                    .chain(people.matches(&query))
                    .filter(|profile| seen.insert(profile.username.clone())),
                &query,
                LIMIT - mentions.len(),
                clock,
            );
            for suggestion in &mut found {
                let member = suggestion
                    .value
                    .strip_prefix('@')
                    .is_some_and(|username| members.contains(username));
                suggestion.section = Some(if member {
                    t!("chan-suggest-members")
                } else {
                    t!("chan-suggest-others")
                });
            }
            // Members before the others, keeping each one's order.
            found.sort_by_key(|suggestion| {
                suggestion.section.as_ref() != Some(&t!("chan-suggest-members"))
            });
            found.extend(mentions);
            found
        }
        '~' => {
            // As Mattermost matches: the start of a word of the name or
            // of the URL name, so "r" finds Random, not Engineering.
            let starts_a_word = |text: &str| {
                text.to_lowercase()
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|word| word.starts_with(&query))
            };
            let matches = |row: &&ChannelRow| {
                matches!(row.kind, ChannelKind::Public | ChannelKind::Private)
                    && (starts_a_word(&row.name)
                        || row.handle.as_ref().is_some_and(|handle| {
                            handle.to_lowercase().starts_with(&query) || starts_a_word(handle)
                        }))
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
        let mentioned = SettingsStore::try_global(cx)
            .and_then(|store| {
                let settings = store.read(cx).get();
                let account = settings.account.as_ref()?.data_key();
                Some(settings.mentioned_lately(&account))
            })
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
    let zone = jiff::tz::TimeZone::get(profile.time_zone.as_deref()?).ok()?;
    let at = clock.now.timestamp();
    if zone.to_offset(at) == clock.now.time_zone().to_offset(at) {
        return None;
    }
    let theirs = at.to_zoned(zone);
    (theirs.hour() < 7 || theirs.hour() >= 21).then(|| {
        t!(
            "chan-suggest-night",
            time = clock
                .format
                .format(theirs.hour() as u16 * 60 + theirs.minute() as u16)
        )
    })
}

fn people_suggestions<'a>(
    profiles: impl Iterator<Item = &'a UserProfile>,
    query: &str,
    limit: usize,
    clock: Option<&SuggestClock>,
) -> Vec<ComposerSuggestion> {
    // As in Mattermost: a username, or a word of the name, that starts
    // with what was typed; "a" finds ada and Alan, not ivan.konrad.
    let starts_a_word = |text: &str| {
        text.to_lowercase()
            .split(|c: char| c.is_whitespace() || matches!(c, '.' | '-' | '_'))
            .any(|word| word.starts_with(query))
    };
    let by_name_or_username = |profile: &&UserProfile| {
        profile.username.to_lowercase().starts_with(query)
            || starts_a_word(&profile.display_name)
            || profile.full_name.as_deref().is_some_and(starts_a_word)
    };
    // A job title finds people too (#1745), after every name match.
    let (named, titled): (Vec<_>, Vec<_>) = profiles
        .filter(|profile| {
            by_name_or_username(profile) || profile.position.as_deref().is_some_and(starts_a_word)
        })
        .partition(by_name_or_username);
    let (mut by_username, mut by_name): (Vec<_>, Vec<_>) = named
        .into_iter()
        .partition(|profile| profile.username.to_lowercase().starts_with(query));
    // Within each kind of match, who the user mentioned lately comes first
    // (#1892); an exact username still leads.
    if let Some(clock) = clock.filter(|clock| !clock.mentioned.is_empty()) {
        let rank = |profile: &&UserProfile| {
            let username = profile.username.to_lowercase();
            let exact = username != query;
            let lately = clock
                .mentioned
                .iter()
                .position(|name| *name == username)
                .unwrap_or(usize::MAX);
            (exact, lately)
        };
        by_username.sort_by_key(rank);
        by_name.sort_by_key(rank);
    }
    by_username
        .into_iter()
        .chain(by_name)
        .chain(titled)
        .take(limit)
        .map(|profile| {
            let suggestion = ComposerSuggestion::new(
                format!("@{}", profile.username),
                profile.display_name.clone(),
            );
            let who = if profile.display_name != profile.username {
                Some(SharedString::from(format!("@{}", profile.username)))
            } else {
                // Names show as usernames: the full name says who it is.
                profile.full_name.clone()
            };
            // Their job title after who they are (#1745), cut short so
            // the rest fits.
            let who = match (who, profile.position.as_deref().map(str::trim)) {
                (who, Some(title)) if !title.is_empty() => {
                    let title: String = if title.chars().count() > 32 {
                        format!("{}…", title.chars().take(31).collect::<String>())
                    } else {
                        title.to_string()
                    };
                    Some(match who {
                        Some(who) => SharedString::from(format!("{who} · {title}")),
                        None => SharedString::from(title),
                    })
                }
                (who, _) => who,
            };
            let away = clock.and_then(|clock| availability(profile, clock));
            match (who, away) {
                // The availability first: the popup cuts long lines.
                (Some(who), Some(away)) => suggestion.description(format!("{away} · {who}")),
                (Some(text), None) | (None, Some(text)) => suggestion.description(text),
                (None, None) => suggestion,
            }
        })
        .collect()
}

/// The day key sync sends for today's posts.
const TODAY: &str = "Today"; // i18n-ignore: a key, not shown as is

// What the server's system lines say, matched to style and pick an icon
// for them; the lines themselves come from the server.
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
    " joined the ",            // i18n-ignore: matched in the server's text
    " left the ",              // i18n-ignore: matched in the server's text
    " were added to the ",     // i18n-ignore: matched in the server's text
    " added to the ",          // i18n-ignore: matched in the server's text
    " was removed from the ",  // i18n-ignore: matched in the server's text
    " were removed from the ", // i18n-ignore: matched in the server's text
    " updated the channel ",   // i18n-ignore: matched in the server's text
    " removed the channel ",   // i18n-ignore: matched in the server's text
    " archived the channel",   // i18n-ignore: matched in the server's text
    " unarchived the channel", // i18n-ignore: matched in the server's text
    " was added to the ",      // i18n-ignore: matched in the server's text
];

/// A system line in spans, `true` for the people: the names before the
/// verb, and whoever did an add ("… by Ada."). A line without a known verb
/// is one plain span.
fn system_spans(line: &str) -> Vec<(String, bool)> {
    let Some(at) = SYSTEM_VERBS.iter().filter_map(|verb| line.find(verb)).min() else {
        return vec![(line.to_owned(), false)];
    };
    let mut spans = vec![(line[..at].to_owned(), true)];
    let rest = &line[at..];
    let by = rest.contains(ADDED).then(|| rest.rfind(BY)).flatten();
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
    let kind = |line: &&str| {
        if line.contains(JOINED) || line.contains(ADDED) {
            LucideIcon::UserPlus
        } else if line.contains(LEFT) || line.contains(REMOVED) {
            LucideIcon::UserMinus
        } else if line.contains(UNARCHIVED) {
            LucideIcon::ArchiveRestore
        } else if line.contains(ARCHIVED) {
            LucideIcon::Archive
        } else if line.contains(CHANGED) {
            LucideIcon::Pencil
        } else {
            LucideIcon::Info
        }
    };
    let mut kinds = lines.iter().map(kind);
    match kinds.next() {
        None => LucideIcon::Info,
        Some(first) if kinds.all(|other| other == first) => first,
        Some(_) => LucideIcon::Users,
    }
}

/// Puts a taken-back message (undo send, #1489) at the start of
/// `composer`, a blank line before anything typed since, and focuses it.
pub(crate) fn put_back_into(
    composer: &Entity<ComposerState>,
    text: &str,
    window: &mut Window,
    cx: &mut App,
) {
    composer.update(cx, |composer, cx| {
        let typed = composer.value(cx).to_string();
        let text = if typed.trim().is_empty() {
            text.to_string()
        } else {
            format!("{text}\n\n{typed}")
        };
        let end = composer.value(cx).len();
        composer.set_selection(0..end, cx);
        composer.insert(text, window, cx);
        composer.focus(window, cx);
    });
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
            titled_link("Notes at https://example.com/x", link),
            format!("[Notes at]({link})")
        );
    }
    use super::*;

    /// The posts of a stand-in view, for [`copy_sources_belong_to_their_view`].
    struct ShownPosts(Vec<Post>);

    impl CopyHost for ShownPosts {
        fn copy_post(&self, id: &str) -> Option<&Post> {
            self.0.iter().find(|post| post.id.as_ref() == id)
        }
    }

    /// A copy of a whole message looks its post up in the view that drew
    /// the row, so two views showing posts with one id each copy their own,
    /// and a view that goes (signed out, closed) leaves nothing behind.
    #[gpui_kit::test]
    fn copy_sources_belong_to_their_view(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        cx.update(|cx| crate::settings::SettingsStore::init(None, cx));
        let shown = |body: &str| {
            ShownPosts(vec![Post {
                body: body.to_string().into(),
                ..post("p1", "Today")
            }])
        };
        let first = cx.new(|cx| {
            register_copy_host(cx);
            shown("**first** view")
        });
        let second = cx.new(|cx| {
            register_copy_host(cx);
            shown("`second` view")
        });
        let (first_key, second_key) = (
            copy_source_key(&first.downgrade(), "p1"),
            copy_source_key(&second.downgrade(), "p1"),
        );
        let source = |key: &SharedString, cx: &mut gpui_kit::TestAppContext| {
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
    fn a_whole_message_copies_its_markdown_and_its_quoted_posts(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| crate::settings::SettingsStore::init(None, cx));
        let quoted = crate::embeds::QuotedPost {
            post_id: "q1".into(),
            channel_id: "town-square".into(),
            channel_name: "~Town Square".into(),
            author_id: "lena".into(),
            author: "Lena Fischer".into(),
            message: "Mockups are up.\n\n- light\n- dark".into(),
            create_at: 0,
            time: 9 * 60 + 12,
            day: "Today".into(),
            files: Vec::new(),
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
    fn a_quoted_authors_name_is_escaped_in_the_copy(cx: &mut gpui_kit::TestAppContext) {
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
                create_at: 0,
                time: 9 * 60 + 12,
                day: "Today".into(),
                files: Vec::new(),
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

    /// A header with paragraphs shows its first line in the bar, as
    /// Mattermost does; the rest is in the hover card.
    #[test]
    fn the_bar_shows_a_headers_first_line() {
        assert_eq!(
            header_summary("Daily standup at 10\n\nRunbook: https://example.com/runbook"),
            "Daily standup at 10"
        );
        assert_eq!(header_summary("\n\n  **Ship** it  \nlater"), "Ship it");
        assert_eq!(header_summary(""), "");
    }

    /// The hover bar offers the emoji picked most, topped up with the
    /// defaults, without repeats (#679).
    #[gpui_kit::test]
    fn quick_reactions_lead_with_the_emoji_picked_most(cx: &mut gpui_kit::TestAppContext) {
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
    fn a_copied_thread_reads_in_order_and_names_unloaded_replies(
        cx: &mut gpui_kit::TestAppContext,
    ) {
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

    /// A copy across messages reads one line per message (#108).
    #[test]
    fn a_copied_message_starts_with_its_sender_and_time() {
        assert_eq!(copy_line("Ada", "12:24"), "Ada [12:24]: ");
    }

    /// Connected with nothing open, the view no longer says Matty is not
    /// connected; it asks for a channel.
    #[gpui_kit::test]
    fn an_empty_view_says_whether_matty_is_connected(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        assert_eq!(empty_text(false).0, "Not connected yet");
        assert_eq!(empty_text(true).0, "No channel open");
        let (view, cx) = cx.add_window_view(|window, cx| ChannelView::new(None, "me", window, cx));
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
        use gpui_kit::test::TestQueryExt as _;
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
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
        let (_, cx) =
            cx.add_window_view(|window, cx| ChannelView::new(Some(model), "me", window, cx));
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
    fn a_channel_opens_where_the_reader_left_it(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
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
        let (view, cx) = cx.add_window_view(|window, cx| ChannelView::new(None, "me", window, cx));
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

    /// #1857: read to the end, a channel offers the next unread one; with
    /// the setting off it ends at the newest message, keeping no room.
    #[gpui_kit::test]
    fn next_unread_shows_at_the_end_unless_turned_off(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let mut general = crate::preview::channel("general").unwrap();
        general.first_unread = None;
        let (view, cx) = cx.add_window_view(|window, cx| ChannelView::new(None, "me", window, cx));
        cx.update(|window, cx| {
            view.update(cx, |view, cx| view.set_model(Some(general), window, cx));
            window.draw(cx).clear(cx);
            view.read(cx)
                .list
                .clone()
                .update(cx, |list, cx| list.scroll_to_end(cx));
        });
        let end = |cx: &mut gpui_kit::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                window.draw(cx).clear(cx);
            });
            cx.debug_bounds("channel.end")
                .expect("the transcript drawn to its end")
                .size
                .height
        };
        assert_eq!(end(cx), px(0.), "nothing unread, nothing offered");
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                view.set_next_unread(
                    Some(NextUnread {
                        name: "random".into(),
                        mentions: 0,
                        place: UnreadPlace::Channel,
                    }),
                    cx,
                )
            })
        });
        assert!(end(cx) > px(20.), "the link");
        let set = |on: bool, cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| {
                SettingsStore::global(cx).update(cx, |store, cx| {
                    store.update(cx, |s| s.next_unread_link = on)
                })
            })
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
    fn the_mentions_pill_keeps_clear_of_next_unread(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let mut general = crate::preview::channel("general").unwrap();
        general.posts = (0..60)
            .map(|ix| Post {
                // Off screen where the channel opens, and at its end.
                mentions_me: ix == 30,
                ..post(&format!("p{ix}"), "Today")
            })
            .collect();
        general.first_unread = Some(1);
        let (view, cx) = cx.add_window_view(|window, cx| ChannelView::new(None, "me", window, cx));
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.set_model(Some(general), window, cx);
                view.set_next_unread(
                    Some(NextUnread {
                        name: "random".into(),
                        mentions: 0,
                        place: UnreadPlace::Channel,
                    }),
                    cx,
                );
            });
            window.draw(cx).clear(cx);
            view.read(cx)
                .list
                .clone()
                .update(cx, |list, cx| list.scroll_to_end(cx));
        });
        let drawn = |cx: &mut gpui_kit::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                window.draw(cx).clear(cx);
            });
            cx.debug_bounds("channel.mentions").expect("the pill")
        };
        let pill = drawn(cx);
        let next = cx.debug_bounds("channel.next-unread").expect("Next unread");
        assert!(
            pill.right() < next.left() && pill.left() > px(0.),
            "the pill {pill:?} is not beside Next unread {next:?}"
        );
        assert_eq!(pill.top(), next.top(), "in one row");
        cx.update(|_, cx| {
            SettingsStore::global(cx).update(cx, |store, cx| {
                store.update(cx, |s| s.next_unread_link = false)
            })
        });
        let alone = drawn(cx);
        assert!(alone.center().x > pill.right(), "back in the middle");
        assert!(cx.debug_bounds("channel.next-unread").is_none());
    }

    /// The pill over a message with a picture: a click goes to the mention
    /// and doesn't open the picture as well.
    #[gpui_kit::test]
    fn a_click_on_the_mentions_pill_reaches_nothing_under_it(cx: &mut gpui_kit::TestAppContext) {
        let (view, cx) = lightbox_view(cx);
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
        cx.update(|window, cx| {
            view.update(cx, |view, cx| view.set_model(Some(channel), window, cx));
        });
        let draw = |cx: &mut gpui_kit::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.draw(cx).clear(cx);
                window.draw(cx).clear(cx);
            });
        };
        let is_open = |cx: &mut gpui_kit::VisualTestContext| {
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
                gpui_kit::point(pill.left() - px(6.), pill.center().y),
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
            jiff::Timestamp::from_second(1_793_793_600 + 15 * 3600 + 1800)
                .unwrap()
                .as_second()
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
    fn a_format_shortcut_on_formatted_text_takes_the_format_off() {
        // Markers just outside the selection.
        assert_eq!(
            unwrap_selection("a **bold** b", 4..8, "**", "**"),
            Some((2..10, 2..6))
        );
        // Markers inside it.
        assert_eq!(
            unwrap_selection("a **bold** b", 2..10, "**", "**"),
            Some((2..10, 2..6))
        );
        assert_eq!(
            unwrap_selection("a `x` b", 3..4, "`", "`"),
            Some((2..5, 2..3))
        );
        // Not wrapped, or a lone marker that belongs to a longer one.
        assert_eq!(unwrap_selection("a bold b", 2..6, "**", "**"), None);
        assert_eq!(unwrap_selection("``x``", 2..3, "`", "`"), None);
        // A second Cmd+B on an empty pair takes it back out.
        assert_eq!(
            unwrap_selection("****", 2..2, "**", "**"),
            Some((0..4, 0..0))
        );
        assert_eq!(unwrap_selection("**", 0..2, "**", "**"), None);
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
        let person = |name: &str| UserProfile {
            attributes: None,
            user_id: name.into(),
            username: name.into(),
            display_name: name.into(),
            position: None,
            presence: crate::sidebar::Presence::Offline,
            status: None,
            time_zone: None,
            tag: None,
            email: None,
            last_active: None,
            full_name: None,
            role: None,
            own: false,
        };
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
        let values = |query: &str, limit| {
            group_mentions(query, limit)
                .into_iter()
                .map(|s| s.value.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(values("", 8), ["@here", "@channel", "@all"]);
        assert_eq!(values("ch", 8), ["@channel"]);
        assert_eq!(values("a", 8), ["@all"]);
        assert_eq!(values("", 1), ["@here"]);
        assert!(values("ada", 8).is_empty());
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
            attributes: None,
            user_id: "u1".into(),
            username: "ada".into(),
            display_name: crate::transcript::display_name_as(&user, format).into(),
            position: None,
            presence: crate::sidebar::Presence::Offline,
            status: None,
            time_zone: None,
            tag: None,
            email: None,
            last_active: None,
            full_name: None,
            role: None,
            own: false,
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
        let shown = |person: &UserProfile| {
            people_suggestions(std::iter::once(person), "ad", 8, Some(&clock))
                .remove(0)
                .description
                .map(|text| text.to_string())
        };
        assert_eq!(
            shown(&ada(crate::sidebar::Presence::Dnd, None)).as_deref(),
            Some("Do not disturb")
        );
        assert_eq!(
            shown(&ada(crate::sidebar::Presence::OutOfOffice, None)).as_deref(),
            Some("Out of office")
        );
        assert_eq!(
            shown(&ada(crate::sidebar::Presence::Online, Some("Asia/Kolkata"))).as_deref(),
            Some("23:40 their time")
        );
        // Daytime there, or the user's own clock: nothing to say.
        assert_eq!(
            shown(&ada(
                crate::sidebar::Presence::Online,
                Some("Europe/Berlin")
            )),
            None
        );
        assert_eq!(
            shown(&ada(crate::sidebar::Presence::Online, Some("UTC"))),
            None
        );
        assert_eq!(shown(&ada(crate::sidebar::Presence::Offline, None)), None);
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
        let sent = |ms| [mine(text, PostStatus::Sent, ms)];
        assert!(repeats_recent(&sent(now - 5_000), text, now));
        assert!(repeats_recent(
            &sent(now - 5_000),
            "  Deploying now, hold merges ",
            now
        ));
        assert!(!repeats_recent(&sent(now - 60_000), text, now));
        assert!(repeats_recent(
            &[mine(text, PostStatus::Pending, 0)],
            text,
            now
        ));
        assert!(!repeats_recent(
            &[mine(text, PostStatus::Failed, 0)],
            text,
            now
        ));
        assert!(!repeats_recent(
            &[mine("ok", PostStatus::Sent, now)],
            "ok",
            now
        ));
        let theirs = Post {
            mine: false,
            ..mine(text, PostStatus::Sent, now)
        };
        assert!(!repeats_recent(&[theirs], text, now));
    }

    #[test]
    fn hiding_integrations_keeps_people_and_mentions() {
        let bot = |id: &str, day: &str| Post {
            tag: Some(crate::profile::AuthorTag::Bot),
            ..post(id, day)
        };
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
                activity: false,
                changes: false,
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
        let bot = |id: &str| Post {
            tag: Some(crate::profile::AuthorTag::Bot),
            ..post(id, "Today")
        };
        let posts = vec![
            bot("b0"),
            bot("b1"),
            bot("b2"),
            bot("b3"),
            post("p4", "Today"),
            bot("b5"),
            bot("b6"),
            bot("b7"),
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
    fn hiding_join_and_leave_keeps_other_system_lines() {
        let system = |id: &str, activity: bool| Post {
            kind: PostKind::System {
                activity,
                change: false,
            },
            ..post(id, "Today")
        };
        let posts = vec![
            system("joined", true),
            system("header", false),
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
                integrations: false,
                activity: true,
                changes: false,
            },
        );
        assert_eq!(
            rows,
            vec![Row::Day("Today".into()), Row::System(1), Row::Post(2)]
        );
        // Someone else's header change goes with "changes" (#1758).
        let posts = vec![
            system("joined", true),
            Post {
                kind: PostKind::System {
                    activity: false,
                    change: true,
                },
                ..post("header", "Today")
            },
        ];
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
    fn open_all_takes_each_web_link_once(cx: &mut gpui_kit::TestAppContext) {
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

    fn post(id: &str, day: &str) -> Post {
        Post {
            ai_generated: None,
            burn: None,
            remote: false,
            webhook: None,
            tag: None,
            author_status: None,
            created_ms: 0,
            id: id.into(),
            author: "a".into(),
            author_id: SharedString::default(),
            kind: PostKind::Regular,
            time: 600,
            day: day.into(),
            date: SharedString::default(),
            body: "hi".into(),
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
            root_id: "".into(),
            reply_to: None,
            files: vec![],
            embeds: vec![],
            image_sizes: vec![],
            priority: None,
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
            Post {
                kind: PostKind::System {
                    activity: true,
                    change: false,
                },
                ..post("joined", "Today")
            },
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
        let system = Post {
            kind: PostKind::System {
                activity: false,
                change: false,
            },
            ..post("p3", "Today")
        };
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

    /// #113: `@` asks the server once per query, and its matches follow the
    /// channel's own posters without repeating anyone.
    #[gpui_kit::test]
    fn server_matches_follow_the_channels_people(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let person = |name: &str| UserProfile {
            attributes: None,
            user_id: name.to_owned().into(),
            username: name.to_owned().into(),
            display_name: name.to_owned().into(),
            position: None,
            presence: crate::sidebar::Presence::Offline,
            status: None,
            time_zone: None,
            tag: None,
            email: None,
            last_active: None,
            full_name: None,
            role: None,
            own: false,
        };
        let model = ChannelModel {
            members_loaded: false,
            link: None,
            purpose: None,
            created: None,
            person: None,
            offline: false,
            archived: false,
            deactivated: false,
            banner: None,
            shared: false,
            loading: false,
            max_post_size: DEFAULT_MAX_POST_SIZE,
            // The user, "greta", never suggests themselves (#2144).
            profiles: vec![
                person("grace"),
                UserProfile {
                    own: true,
                    ..person("greta")
                },
            ],
            typing: vec![],
            notifications: ChannelNotifications::default(),
            id: "c".into(),
            name: "c".into(),
            kind: ChannelKind::Public,
            header: None,
            members: 3,
            pinned: 0,
            files: 0,
            guests: 0,
            timezones: 0,
            favorite: false,
            muted: false,
            posts: vec![],
            first_unread: None,
            rights: crate::channel::ChannelRights {
                roles: false,
                ..Default::default()
            },
            delete_others: false,
            admins: Vec::new(),
        };
        let window = cx.add_window(|window, cx| ChannelView::new(Some(model), "me", window, cx));
        let view = window.root(cx).unwrap();
        let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        cx.update(|cx| {
            let asked = asked.clone();
            cx.subscribe(&view, move |_, event: &ChannelEvent, _| {
                if let ChannelEvent::SuggestPeople(term) = event {
                    asked.borrow_mut().push(term.to_string());
                }
            })
            .detach();
        });
        let values = |view: &ChannelView, query: &str| {
            view.suggestions_with('@', query, &[], &[], &[], &[], None)
                .into_iter()
                .map(|s| s.value.to_string())
                .collect::<Vec<_>>()
        };
        cx.update(|cx| {
            view.update(cx, |view, cx| {
                view.ask_people('@', "Gr", cx);
                view.ask_people('@', "gr", cx);
                view.ask_people(':', "gr", cx);
                assert_eq!(values(view, "gr"), ["@grace"]);
                view.set_suggested(
                    "gr".into(),
                    vec![person("grace"), person("greg"), person("greta")],
                    cx,
                );
                assert_eq!(values(view, "gr"), ["@grace", "@greg"]);
                // A longer query narrows what the server said.
                assert_eq!(values(view, "gre"), ["@greg"]);
            })
        });
        assert_eq!(*asked.borrow(), ["gr"]);
    }

    /// An older page going in above a bottom-aligned transcript keeps the
    /// reader's place: the same message at the top, as far into it.
    #[gpui_kit::test]
    fn an_older_page_keeps_the_readers_place(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let posts = |range: std::ops::Range<usize>| -> Vec<Post> {
            range.map(|i| post(&format!("p{i:03}"), "Today")).collect()
        };
        let model = ChannelModel {
            members_loaded: false,
            link: None,
            purpose: None,
            created: None,
            person: None,
            offline: false,
            archived: false,
            deactivated: false,
            banner: None,
            shared: false,
            loading: false,
            max_post_size: DEFAULT_MAX_POST_SIZE,
            profiles: vec![],
            typing: vec![],
            notifications: ChannelNotifications::default(),
            id: "c".into(),
            name: "c".into(),
            kind: ChannelKind::Public,
            header: None,
            members: 1,
            pinned: 0,
            files: 0,
            guests: 0,
            timezones: 0,
            favorite: false,
            muted: false,
            posts: posts(40..100),
            first_unread: None,
            rights: crate::channel::ChannelRights::default(),
            delete_others: false,
            admins: Vec::new(),
        };
        let window = cx.add_window(|window, cx| ChannelView::new(Some(model), "me", window, cx));
        let view = window.root(cx).unwrap();
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        cx.simulate_resize(gpui_kit::size(px(800.), px(600.)));
        let draw = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.run_until_parked();
        };
        cx.update(|_, cx| view.update(cx, |view, cx| view.set_history(false, true, false, cx)));
        draw(&mut cx);
        assert!(!cx.update(|_, cx| view.read(cx).history.loading));
        let top_post = |cx: &mut gpui_kit::VisualTestContext| {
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
        let top_row = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| view.read(cx).list.read(cx).logical_scroll_top().item_ix)
        };
        for _ in 0..100 {
            if top_row(&mut cx) <= 25 {
                break;
            }
            cx.simulate_event(gpui_kit::ScrollEvent {
                position,
                delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(40.))),
                ..Default::default()
            });
            draw(&mut cx);
        }
        assert!((20..=25).contains(&top_row(&mut cx)));
        let before = top_post(&mut cx);
        assert!(cx.update(|_, cx| view.read(cx).history.loading));
        cx.update(|_, cx| view.update(cx, |view, cx| view.prepend_posts(posts(0..40), cx)));
        draw(&mut cx);
        assert_eq!(top_post(&mut cx), before);
    }

    /// Mattermost's edit box takes files off a sent message and adds new
    /// ones: the save waits for uploads, then sends the ones kept and the
    /// added uploads (closing the editor doesn't cancel them), and taking the last file off an emptied
    /// message asks to delete it.
    #[gpui_kit::test]
    fn editing_removes_a_posts_files(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let file = |id: &str| crate::attachments::PostFile {
            id: id.to_owned().into(),
            name: format!("{id}.pdf").into(),
            size: 10,
            preview: None,
            width: 0,
            height: 0,
            missing: false,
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
        let model = ChannelModel {
            members_loaded: false,
            link: None,
            purpose: None,
            created: None,
            person: None,
            offline: false,
            archived: false,
            deactivated: false,
            banner: None,
            shared: false,
            loading: false,
            max_post_size: DEFAULT_MAX_POST_SIZE,
            profiles: vec![],
            typing: vec![],
            notifications: ChannelNotifications::default(),
            id: "c".into(),
            name: "c".into(),
            kind: ChannelKind::Public,
            header: None,
            members: 1,
            pinned: 0,
            files: 0,
            guests: 0,
            timezones: 0,
            favorite: false,
            muted: false,
            posts: vec![two, one],
            first_unread: None,
            rights: crate::channel::ChannelRights::default(),
            delete_others: false,
            admins: Vec::new(),
        };
        let window = cx.add_window(|window, cx| ChannelView::new(Some(model), "me", window, cx));
        let view = window.root(cx).unwrap();
        let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        cx.update(|cx| {
            let events = events.clone();
            cx.subscribe(&view, move |_, event: &ChannelEvent, _| {
                if let ChannelEvent::SaveEdit { .. } | ChannelEvent::CancelUpload(_) = event {
                    events.borrow_mut().push(event.clone());
                }
            })
            .detach();
        });
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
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
                view.set_upload_status("edit-upload-1", AttachmentStatus::Ready, window, cx);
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
            })
        });
        assert_eq!(
            *events.borrow(),
            [ChannelEvent::SaveEdit {
                post: "me:1".into(),
                text: "Notes attached.".into(),
                file_ids: Some(vec!["f2".to_owned()]),
                uploads: vec!["edit-upload-1".into()],
            }]
        );
    }

    /// #195: a message queued while offline is edited in place, unmarked,
    /// or discarded, before it sends.
    #[gpui_kit::test]
    fn a_queued_post_can_be_edited_or_discarded(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let queued = Post {
            mine: true,
            status: PostStatus::Pending,
            body: "Pushing the fix now.".into(),
            ..post("me:1", "Today")
        };
        let model = ChannelModel {
            members_loaded: false,
            link: None,
            purpose: None,
            created: None,
            person: None,
            offline: true,
            archived: false,
            deactivated: false,
            banner: None,
            shared: false,
            loading: false,
            max_post_size: DEFAULT_MAX_POST_SIZE,
            profiles: vec![],
            typing: vec![],
            notifications: ChannelNotifications::default(),
            id: "c".into(),
            name: "c".into(),
            kind: ChannelKind::Public,
            header: None,
            members: 1,
            pinned: 0,
            files: 0,
            guests: 0,
            timezones: 0,
            favorite: false,
            muted: false,
            posts: vec![post("1", "Today"), queued],
            first_unread: None,
            rights: crate::channel::ChannelRights {
                roles: false,
                ..Default::default()
            },
            delete_others: false,
            admins: Vec::new(),
        };
        let window = cx.add_window(|window, cx| ChannelView::new(Some(model), "me", window, cx));
        let view = window.root(cx).unwrap();
        let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        cx.update(|cx| {
            let events = events.clone();
            cx.subscribe(&view, move |_, event: &ChannelEvent, _| {
                if matches!(
                    event,
                    ChannelEvent::SaveEdit { .. }
                        | ChannelEvent::Discard(_)
                        | ChannelEvent::Delete(_)
                ) {
                    events.borrow_mut().push(event.clone());
                }
            })
            .detach();
        });
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        let body = |view: &ChannelView| {
            view.model
                .as_ref()
                .and_then(|model| model.posts.iter().find(|post| post.id == "me:1"))
                .map(|post| (post.body.to_string(), post.edited))
        };

        // Online, it is on its way and cannot be edited.
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.set_away(false, cx);
                view.start_edit("me:1".into(), window, cx);
                assert!(view.editing.is_none());
            })
        });

        // Offline, it waits: the edit changes the text, not "Edited".
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.set_away(true, cx);
                view.start_edit("me:1".into(), window, cx);
                assert!(view.editing.is_some());
                view.save_edit("Pushing the fix tonight.".into(), window, cx);
                assert_eq!(
                    body(view),
                    Some(("Pushing the fix tonight.".to_owned(), false))
                );
            })
        });

        // Discard asks first, then the row goes and sync drops the send.
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.ask_delete("me:1".into(), window, cx);
                assert_eq!(view.deleting.as_deref(), Some("me:1"));
                let id = view.deleting.take().unwrap();
                view.delete_post(id, window, cx);
                assert_eq!(body(view), None);
            })
        });
        assert_eq!(
            *events.borrow(),
            [
                ChannelEvent::SaveEdit {
                    post: "me:1".into(),
                    text: "Pushing the fix tonight.".into(),
                    file_ids: None,
                    uploads: vec![],
                },
                ChannelEvent::Discard("me:1".into()),
            ]
        );
    }

    /// #163: offline, reacting, saving, pinning, editing or deleting a sent
    /// message is refused before the transcript changes, and the window is
    /// asked to say so; back online they go through again.
    #[gpui_kit::test]
    fn offline_server_actions_are_refused_before_anything_changes(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let mine = Post {
            mine: true,
            body: "Shipped.".into(),
            ..post("p1", "Today")
        };
        let model = ChannelModel {
            members_loaded: false,
            link: None,
            purpose: None,
            created: None,
            person: None,
            offline: false,
            archived: false,
            deactivated: false,
            banner: None,
            shared: false,
            loading: false,
            max_post_size: DEFAULT_MAX_POST_SIZE,
            profiles: vec![],
            typing: vec![],
            notifications: ChannelNotifications::default(),
            id: "c".into(),
            name: "c".into(),
            kind: ChannelKind::Public,
            header: None,
            members: 1,
            pinned: 0,
            files: 0,
            guests: 0,
            timezones: 0,
            favorite: false,
            muted: false,
            posts: vec![mine],
            first_unread: None,
            rights: crate::channel::ChannelRights {
                roles: false,
                ..Default::default()
            },
            delete_others: false,
            admins: Vec::new(),
        };
        let window = cx.add_window(|window, cx| ChannelView::new(Some(model), "me", window, cx));
        let view = window.root(cx).unwrap();
        let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        cx.update(|cx| {
            let events = events.clone();
            cx.subscribe(&view, move |_, event: &ChannelEvent, _| {
                events.borrow_mut().push(event.clone());
            })
            .detach();
        });
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        let shown = |view: &ChannelView| view.shown_post("p1").cloned().unwrap();

        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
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
            })
        });
        assert_eq!(
            *events.borrow(),
            [
                ChannelEvent::Offline("add reaction"),
                ChannelEvent::Offline("save message"),
                ChannelEvent::Offline("pin message"),
                ChannelEvent::Offline("delete"),
                ChannelEvent::Offline("edit"),
            ]
        );

        events.borrow_mut().clear();
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                view.set_offline(false);
                view.toggle_reaction("p1".into(), "👍".into(), cx);
            })
        });
        assert_eq!(
            *events.borrow(),
            [ChannelEvent::ToggleReaction {
                post: "p1".into(),
                emoji: "👍".into(),
            }]
        );
    }

    /// `+:name:` reacts to the latest message and `-:name:` takes the
    /// reaction off, as in Mattermost; an unknown emoji is sent as text.
    #[gpui_kit::test]
    fn a_plus_emoji_message_reacts_to_the_latest_message(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let model = ChannelModel {
            members_loaded: false,
            link: None,
            purpose: None,
            created: None,
            person: None,
            offline: false,
            archived: false,
            deactivated: false,
            banner: None,
            shared: false,
            loading: false,
            max_post_size: DEFAULT_MAX_POST_SIZE,
            profiles: vec![],
            typing: vec![],
            notifications: ChannelNotifications::default(),
            id: "c".into(),
            name: "c".into(),
            kind: ChannelKind::Public,
            header: None,
            members: 1,
            pinned: 0,
            files: 0,
            guests: 0,
            timezones: 0,
            favorite: false,
            muted: false,
            posts: vec![
                post("p1", "Today"),
                Post {
                    kind: PostKind::System {
                        activity: true,
                        change: false,
                    },
                    ..post("p2", "Today")
                },
            ],
            first_unread: None,
            rights: crate::channel::ChannelRights::default(),
            delete_others: false,
            admins: Vec::new(),
        };
        let window = cx.add_window(|window, cx| ChannelView::new(Some(model), "me", window, cx));
        let view = window.root(cx).unwrap();
        let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        cx.update(|cx| {
            let events = events.clone();
            cx.subscribe(&view, move |_, event: &ChannelEvent, _| {
                if matches!(
                    event,
                    ChannelEvent::ToggleReaction { .. } | ChannelEvent::Send { .. }
                ) {
                    events.borrow_mut().push(event.clone());
                }
            })
            .detach();
        });
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        let toggled = ChannelEvent::ToggleReaction {
            post: "p1".into(),
            emoji: "👍".into(),
        };

        for text in ["+:thumbsup:", "+:+1: ", "-:+1:", "-:thumbsup:"] {
            cx.update(|window, cx| view.update(cx, |view, cx| view.send(text.into(), window, cx)));
        }
        assert_eq!(*events.borrow(), [toggled.clone(), toggled]);
        cx.update(|_, cx| {
            assert!(view.read(cx).shown_post("p1").unwrap().reactions.is_empty());
            assert_eq!(view.read(cx).composer.read(cx).value(cx), "");
        });

        events.borrow_mut().clear();
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.send("+:not_an_emoji:".into(), window, cx)
            })
        });
        assert!(matches!(
            events.borrow().as_slice(),
            [ChannelEvent::Send { text, .. }] if text == "+:not_an_emoji:"
        ));
    }

    #[test]
    fn the_mentions_pill_counts_loaded_unread_mentions_of_others() {
        let mut channel = crate::preview::channel("town-square")
            .or_else(|| crate::preview::channel("general"))
            .expect("a preview channel");
        let mention = |id: &str, mine: bool| Post {
            mentions_me: true,
            mine,
            ..post(id, "Today")
        };
        channel.posts = vec![
            mention("read", false),
            post("1", "Today"),
            mention("theirs", false),
            mention("mine", true),
            mention("later", false),
        ];
        channel.first_unread = Some(1);
        let rows = channel.rows();
        assert_eq!(
            unread_mentions(Some(&channel), &rows),
            vec![SharedString::from("theirs"), SharedString::from("later")]
        );
        channel.first_unread = None;
        assert!(unread_mentions(Some(&channel), &channel.rows()).is_empty());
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
        let mut channel = crate::preview::channel("town-square")
            .or_else(|| crate::preview::channel("general"))
            .expect("a preview channel");
        channel.posts = vec![
            post("a", "Today"),
            post("b", "Today"),
            Post {
                kind: PostKind::System {
                    activity: true,
                    change: false,
                },
                ..post("joined", "Today")
            },
            post("c", "Today"),
        ];
        channel.first_unread = None;
        let rows = channel.rows();
        assert_eq!(
            posts_from(Some(&channel), &rows, "b"),
            vec![SharedString::from("b"), SharedString::from("c")]
        );
        assert!(posts_from(Some(&channel), &rows, "gone").is_empty());
        assert!(posts_from(None, &rows, "a").is_empty());
    }

    #[test]
    fn rows_interleave_day_and_new_message_dividers() {
        let channel = ChannelModel {
            members_loaded: false,
            link: None,
            offline: false,
            archived: false,
            deactivated: false,
            banner: None,
            shared: false,
            purpose: None,
            created: None,
            person: None,
            loading: false,
            max_post_size: DEFAULT_MAX_POST_SIZE,
            rights: crate::channel::ChannelRights {
                roles: false,
                ..Default::default()
            },
            delete_others: false,
            admins: Vec::new(),
            profiles: vec![],
            typing: vec![],
            notifications: ChannelNotifications::default(),
            id: "c".into(),
            name: "c".into(),
            kind: ChannelKind::Public,
            header: None,
            members: 1,
            pinned: 0,
            files: 0,
            guests: 0,
            timezones: 0,
            favorite: false,
            muted: false,
            posts: vec![
                post("1", "Yesterday"),
                post("2", "Yesterday"),
                post("3", "Today"),
            ],
            first_unread: Some(2),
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
            members_loaded: false,
            link: None,
            purpose: None,
            created: None,
            person: None,
            offline: false,
            archived: false,
            deactivated: false,
            banner: None,
            shared: false,
            loading: false,
            max_post_size: DEFAULT_MAX_POST_SIZE,
            rights: crate::channel::ChannelRights {
                roles: false,
                ..Default::default()
            },
            delete_others: false,
            admins: Vec::new(),
            profiles: vec![],
            typing: vec![],
            notifications: ChannelNotifications::default(),
            id: "c".into(),
            name: "c".into(),
            kind: ChannelKind::Public,
            header: None,
            members: 1,
            pinned: 0,
            files: 0,
            guests: 0,
            timezones: 0,
            favorite: false,
            muted: false,
            posts: vec![
                post("1", "Yesterday"),
                post("2", "Today"),
                post("3", "Today"),
                post("4", "Today"),
            ],
            first_unread: Some(2),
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
    }

    #[test]
    fn system_posts_get_their_own_rows_and_no_replies() {
        let system = |id: &str| Post {
            kind: PostKind::System {
                activity: true,
                change: false,
            },
            author: SharedString::default(),
            ..post(id, "Today")
        };
        let channel = ChannelModel {
            members_loaded: false,
            link: None,
            purpose: None,
            created: None,
            person: None,
            offline: false,
            archived: false,
            deactivated: false,
            banner: None,
            shared: false,
            loading: false,
            max_post_size: DEFAULT_MAX_POST_SIZE,
            profiles: vec![],
            typing: vec![],
            notifications: ChannelNotifications::default(),
            id: "c".into(),
            name: "c".into(),
            kind: ChannelKind::Public,
            header: None,
            members: 1,
            pinned: 0,
            files: 0,
            guests: 0,
            timezones: 0,
            favorite: false,
            muted: false,
            posts: vec![post("1", "Today"), system("2")],
            first_unread: None,
            rights: crate::channel::ChannelRights {
                roles: false,
                ..Default::default()
            },
            delete_others: false,
            admins: Vec::new(),
        };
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
            members_loaded: false,
            link: None,
            offline: false,
            archived: false,
            deactivated: false,
            banner: None,
            shared: false,
            purpose: None,
            created: None,
            person: None,
            loading: false,
            max_post_size: DEFAULT_MAX_POST_SIZE,
            rights: crate::channel::ChannelRights {
                roles: false,
                ..Default::default()
            },
            delete_others: false,
            admins: Vec::new(),
            profiles: vec![],
            typing: vec![],
            notifications: ChannelNotifications::default(),
            id: "c".into(),
            name: "c".into(),
            kind: ChannelKind::Public,
            header: None,
            members: 1,
            pinned: 0,
            files: 0,
            guests: 0,
            timezones: 0,
            favorite: false,
            muted: false,
            posts: vec![post("3", "Today"), post("4", "Today")],
            first_unread: Some(1),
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
    fn enter_follows_the_send_key_as_the_text_changes(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::Focusable as _;
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let (composer, cx) =
            cx.add_window_view(|window, cx| super::ComposerState::new(4, window, cx));
        let sent = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        cx.update(|window, cx| {
            let sent = sent.clone();
            cx.subscribe(&composer, move |_, event: &super::ComposerEvent, _| {
                if let super::ComposerEvent::Submit(text) = event {
                    sent.borrow_mut().push(text.to_string());
                }
            })
            .detach();
            let input = composer.read(cx).input().clone();
            let focus = input.read(cx).focus_handle(cx);
            focus.focus(window, cx);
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
    fn a_channels_draft_survives_switching_and_sending_clears_it(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use crate::composer_draft::{DraftBook, DraftKey, SAVE_PAUSE};
        use gpui_kit::Focusable as _;
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let general = crate::preview::channel("general").unwrap();
        let design = crate::preview::channel("design").unwrap();
        let (view, cx) = cx.add_window_view(|window, cx| {
            ChannelView::new(Some(general.clone()), "me", window, cx)
        });
        let saves = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        cx.update(|window, cx| {
            let saves = saves.clone();
            cx.subscribe(&view, move |_, event: &ChannelEvent, _| {
                if let ChannelEvent::SaveDraft(save) = event {
                    saves
                        .borrow_mut()
                        .push((save.key.channel_id.to_string(), save.text.to_string()));
                }
            })
            .detach();
            let input = view.read(cx).composer.read(cx).input().clone();
            input.read(cx).focus_handle(cx).focus(window, cx);
        });
        let text = |cx: &mut gpui_kit::VisualTestContext| {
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
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.set_model(Some(design.clone()), window, cx)
            })
        });
        cx.run_until_parked();
        assert_eq!(text(cx), "");
        assert_eq!(
            saves.borrow_mut().drain(..).collect::<Vec<_>>(),
            [("general".to_owned(), "half a thought and more".to_owned())]
        );

        // Back again: the text returns, caret at the end, and is not saved
        // again or sent as typing.
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.set_model(Some(general.clone()), window, cx)
            })
        });
        cx.executor().advance_clock(SAVE_PAUSE);
        cx.run_until_parked();
        assert_eq!(text(cx), "half a thought and more");
        let caret = cx.update(|_, cx| view.read(cx).composer.read(cx).selection(cx));
        assert_eq!(caret, 23..23);
        assert!(saves.borrow().is_empty());
        assert!(cx.update(|_, cx| DraftBook::channels(cx).contains("general")));

        // Sending clears it here and in sync.
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                let text = view.composer.read(cx).value(cx);
                view.send(text, window, cx);
            })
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
        cx: &mut gpui_kit::TestAppContext,
    ) -> (Entity<ChannelView>, &mut gpui_kit::VisualTestContext) {
        use gpui_kit::Focusable as _;
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let general = crate::preview::channel("general").unwrap();
        let (view, cx) =
            cx.add_window_view(|window, cx| ChannelView::new(Some(general), "me", window, cx));
        cx.update(|window, cx| {
            let input = view.read(cx).composer.read(cx).input().clone();
            input.read(cx).focus_handle(cx).focus(window, cx);
            // At the newest messages, past the New messages line it opens at.
            let list = view.read(cx).list.clone();
            list.update(cx, |list, cx| list.scroll_to_end(cx));
            window.draw(cx).clear(cx);
        });
        (view, cx)
    }

    /// A message from someone else, `ms` after the newest one in `view`.
    fn arrives(
        view: &Entity<ChannelView>,
        id: &str,
        ms: i64,
        cx: &mut gpui_kit::VisualTestContext,
    ) {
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
    fn new_messages_while_writing_count_only_what_was_out_of_view(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let (view, cx) = writing_in_general(cx);
        let count = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| view.read(cx).written_meanwhile_count())
        };
        let transcript = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| view.read(cx).transcript_bounds.get())
        };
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
    fn new_messages_behind_threads_or_drafts_are_not_seen(cx: &mut gpui_kit::TestAppContext) {
        let (view, cx) = writing_in_general(cx);
        let count = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| view.read(cx).written_meanwhile_count())
        };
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
        cx.update(|_, cx| view.update(cx, |view, cx| view.remove_posts(&[oldest], cx)));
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
        assert!(outgoing_stamp(&[mine(crate::transcript::GROUP_MS)], now).3);
        assert!(!outgoing_stamp(&[mine(crate::transcript::GROUP_MS + 1)], now).3);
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
    fn a_send_looks_sent_at_once_and_dims_only_when_slow(cx: &mut gpui_kit::TestAppContext) {
        use crate::post_row::{SEND_GRACE_MS, settling};
        let (view, cx) = writing_in_general(cx);
        // Sends made in the millisecond the pane opened count as older.
        std::thread::sleep(std::time::Duration::from_millis(2));
        let list = cx.update(|_, cx| view.read(cx).list.entity_id());
        let last = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| {
                let view = view.read(cx);
                let post = view.model.as_ref().unwrap().posts.last().unwrap().clone();
                let looks_sent = settling(&post, false, view.send_grace.slow_through());
                (post, looks_sent, view.rows.len())
            })
        };
        let draw = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, cx| window.draw(cx).clear(cx))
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
        let header = |post: &Post, cx: &mut gpui_kit::VisualTestContext| {
            let profile = cx.update(|_, cx| view.read(cx).profile_index.get(&post.author).copied());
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
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                view.remove_posts(std::slice::from_ref(&sent.id), cx);
                view.append_posts(
                    vec![Post {
                        id: "p-server".into(),
                        status: PostStatus::Sent,
                        created_ms: sent.created_ms + 40,
                        // The server's post names its author as sync does.
                        author: own.author.clone(),
                        author_id: own.author_id.clone(),
                        ..sent.clone()
                    }],
                    cx,
                );
            })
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
    fn a_drafts_link_is_previewed_once_and_removing_it_sends_without_one(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        use crate::draft_link::PAUSE;
        use gpui_kit::Focusable as _;
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let general = crate::preview::channel("general").unwrap();
        let (view, cx) = cx.add_window_view(|window, cx| {
            ChannelView::new(Some(general.clone()), "me", window, cx)
        });
        let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        cx.update(|window, cx| {
            let events = events.clone();
            cx.subscribe(&view, move |_, event: &ChannelEvent, _| match event {
                ChannelEvent::PreviewLink(_) | ChannelEvent::Send { .. } => {
                    events.borrow_mut().push(event.clone());
                }
                _ => {}
            })
            .detach();
            let input = view.read(cx).composer.read(cx).input().clone();
            input.read(cx).focus_handle(cx).focus(window, cx);
        });
        let url = "https://github.com/karyalabs/matty";
        let shown = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| {
                view.update(cx, |view, cx| {
                    view.link
                        .preview("composer.link-preview", cx, |_, _, _| {}, |_, _, _| {})
                        .is_some()
                })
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
            [ChannelEvent::PreviewLink(url.into())]
        );

        // More words around the same link ask nothing more.
        cx.simulate_input(" today");
        cx.executor().advance_clock(PAUSE * 2);
        cx.run_until_parked();
        assert!(events.borrow().is_empty(), "same link, no new ask");

        // The answer shows the card; Remove preview hides it.
        assert!(!shown(cx), "no card before the answer");
        cx.update(|_, cx| {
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
            })
        });
        assert!(shown(cx));
        cx.update(|_, cx| view.update(cx, |view, _| view.link.remove()));
        assert!(!shown(cx));

        // Sent without its preview.
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                let text = view.composer.read(cx).value(cx);
                view.send(text, window, cx);
            })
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
    fn a_channel_that_could_not_load_says_so(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let mut general = crate::preview::channel("general").unwrap();
        let mut kept = general.clone();
        kept.posts.truncate(2);
        kept.first_unread = None;
        general.posts.clear();
        let (view, cx) =
            cx.add_window_view(|window, cx| ChannelView::new(Some(general), "me", window, cx));
        cx.simulate_resize(gpui_kit::size(px(800.), px(600.)));
        let asked = std::rc::Rc::new(std::cell::Cell::new(0));
        cx.update(|_, cx| {
            let asked = asked.clone();
            cx.subscribe(&view, move |_, event, _| {
                if matches!(event, ChannelEvent::LoadAgain) {
                    asked.set(asked.get() + 1);
                }
            })
            .detach();
        });
        let press = |id: &'static str, cx: &mut gpui_kit::VisualTestContext| {
            cx.run_until_parked();
            let button = cx.debug_bounds(id).expect("a way to ask again").center();
            cx.simulate_click(button, gpui_kit::Modifiers::default());
            cx.run_until_parked();
        };
        view.update(cx, |view, cx| view.set_load_failed(true, cx));
        press("channel.load-again", cx);
        assert_eq!(asked.get(), 1);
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
        assert_eq!(asked.get(), 2);
        view.update(cx, |view, cx| view.set_load_failed(false, cx));
        cx.run_until_parked();
        assert!(cx.debug_bounds("channel.newer.retry").is_none());
    }

    /// #114: a draft changed on another device replaces the composer only
    /// while the user has nothing unsaved in it.
    #[gpui_kit::test]
    fn a_draft_from_elsewhere_never_overwrites_unsaved_typing(cx: &mut gpui_kit::TestAppContext) {
        use crate::composer_draft::{DraftBook, DraftKey, Kept};
        use gpui_kit::Focusable as _;
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let general = crate::preview::channel("general").unwrap();
        let (view, cx) =
            cx.add_window_view(|window, cx| ChannelView::new(Some(general), "me", window, cx));
        let remote = |text: &str, cx: &mut gpui_kit::VisualTestContext| {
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
        cx.update(|window, cx| {
            let input = view.read(cx).composer.read(cx).input().clone();
            input.read(cx).focus_handle(cx).focus(window, cx);
        });
        cx.simulate_input("!");
        cx.run_until_parked();
        assert_eq!(remote("edited again", cx), "from the web app!");
    }

    /// A channel view on the preview's #general, focus in its transcript.
    fn lightbox_view(
        cx: &mut gpui_kit::TestAppContext,
    ) -> (Entity<ChannelView>, &mut gpui_kit::VisualTestContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let general = crate::preview::channel("general").unwrap();
        cx.add_window_view(|window, cx| ChannelView::new(Some(general), "me", window, cx))
    }

    /// Selects `post` in the transcript, with focus there, as Up does.
    fn select_post(view: &Entity<ChannelView>, post: &str, cx: &mut gpui_kit::VisualTestContext) {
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
                this.notify_transcript(cx);
            });
            window.draw(cx).clear(cx);
        });
    }

    /// #152: the keyboard journey. Enter on a post with images opens the
    /// lightbox on its first, Left and Right move between the post's
    /// images, and Escape closes it with focus back on the same post.
    #[gpui_kit::test]
    fn the_lightbox_opens_moves_and_closes_back_on_the_post(cx: &mut gpui_kit::TestAppContext) {
        let (view, cx) = lightbox_view(cx);
        let draw = |cx: &mut gpui_kit::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        };
        let state = |cx: &mut gpui_kit::VisualTestContext| {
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
        let viewed = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        cx.update(|_, cx| {
            let viewed = viewed.clone();
            cx.subscribe(&view, move |_, event: &ChannelEvent, _| {
                if let ChannelEvent::ViewImages(ids) = event {
                    viewed.borrow_mut().push(ids.clone());
                }
            })
            .detach();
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
    fn post_menus_close_on_a_second_click(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::MouseButton;
        let (view, cx) = lightbox_view(cx);
        select_post(&view, "p8", cx);
        let open = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| view.read(cx).menu.read(cx).is_open())
        };
        press("More actions", (0., 0.), MouseButton::Left, cx);
        assert!(open(cx));
        press("More actions", (0., 0.), MouseButton::Left, cx);
        assert!(!open(cx), "the second click closes it");
        press("More actions", (0., 0.), MouseButton::Left, cx);
        assert!(open(cx));
        cx.simulate_keystrokes("escape");
        // On the post's text, left of its hover bar, which hides while the
        // right-click menu is open (#2148).
        let text = label_center("More actions", cx) - gpui_kit::point(px(240.), px(0.));
        press_at(text, MouseButton::Right, cx);
        assert!(open(cx));
        assert!(
            cx.update(|window, _| {
                use gpui_kit::test::TestQueryExt as _;
                window.try_find_by_label("More actions").is_none()
            }),
            "the menu holds the bar's actions"
        );
        press_at(text, MouseButton::Right, cx);
        assert!(!open(cx), "the second right-click closes it");
    }

    /// The header's Channel actions and Channel menu buttons close their
    /// menu on a second click, in the main window, where the header also
    /// drags the window.
    #[test]
    fn channel_info_offers_only_what_the_user_may_do() {
        let mut channel = crate::preview::channel("general").unwrap();
        channel.rights = ChannelRights {
            archive: false,
            convert: false,
            banner: false,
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

    #[gpui_kit::test]
    fn header_menus_close_on_a_second_click(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::MouseButton;
        let (view, cx) = lightbox_view(cx);
        cx.update(|_, cx| {
            view.update(cx, |this, cx| {
                this.set_chrome(
                    crate::chrome::PaneChrome {
                        drag: true,
                        controls: true,
                        ..Default::default()
                    },
                    cx,
                )
            })
        });
        let open = |cx: &mut gpui_kit::VisualTestContext| {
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
    fn a_posts_hover_bar_goes_with_its_menu(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::MouseButton;
        use gpui_kit::test::TestQueryExt as _;
        let (_view, cx) = lightbox_view(cx);
        let draw = |cx: &mut gpui_kit::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        };
        // Onto p8's text, left of its code block's Copy button.
        let hover_post = |cx: &mut gpui_kit::VisualTestContext| {
            draw(cx);
            let copy = cx.update(|window, _| window.find_by_label("Copy code").bounds());
            let at = copy.center() - gpui_kit::point(px(300.), px(0.));
            cx.simulate_mouse_move(at, None, gpui_kit::Modifiers::none());
            draw(cx);
        };
        let bar_after_leaving = |cx: &mut gpui_kit::VisualTestContext| {
            draw(cx);
            cx.simulate_mouse_move(
                gpui_kit::point(px(400.), px(4.)),
                None,
                gpui_kit::Modifiers::none(),
            );
            draw(cx);
            cx.simulate_mouse_move(
                gpui_kit::point(px(410.), px(6.)),
                None,
                gpui_kit::Modifiers::none(),
            );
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
        let text = label_center("More actions", cx) - gpui_kit::point(px(240.), px(0.));
        press_at(text, MouseButton::Right, cx);
        cx.simulate_keystrokes("escape");
        assert!(
            !bar_after_leaving(cx),
            "a right-click menu closed with Escape"
        );

        hover_post(cx);
        let text = label_center("More actions", cx) - gpui_kit::point(px(240.), px(0.));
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
    fn the_click_that_closes_a_menu_opens_no_thread(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::MouseButton;
        use gpui_kit::test::TestQueryExt as _;
        let (view, cx) = lightbox_view(cx);
        let opened = std::rc::Rc::new(std::cell::Cell::new(0));
        cx.update(|_, cx| {
            let opened = opened.clone();
            cx.subscribe(&view, move |_, event: &ChannelEvent, _| {
                if matches!(event, ChannelEvent::OpenThread(_)) {
                    opened.set(opened.get() + 1);
                }
            })
            .detach();
        });
        let draw = |cx: &mut gpui_kit::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        };
        let click = |at: gpui_kit::Point<Pixels>, cx: &mut gpui_kit::VisualTestContext| {
            cx.simulate_mouse_move(at, None, gpui_kit::Modifiers::none());
            cx.simulate_mouse_down(at, MouseButton::Left, gpui_kit::Modifiers::none());
            cx.simulate_mouse_up(at, MouseButton::Left, gpui_kit::Modifiers::none());
            draw(cx);
        };
        draw(cx);
        // The empty end of p6's first line, which opens its thread.
        let avatar = cx.update(|window, _| {
            window
                .elements()
                .into_iter()
                .find(|element| {
                    element.path().last()
                        == Some(&gpui_kit::ElementId::Name("post.p6.avatar".into()))
                })
                .map(|element| element.bounds())
                .expect("p6 shows its avatar")
        });
        let size = cx.update(|window, _| window.viewport_size());
        let thread_line = gpui_kit::point(size.width - px(60.), avatar.center().y);
        click(thread_line, cx);
        assert_eq!(opened.get(), 1, "a click on the post opens its thread");

        // A right-click on p8, the next post, opens its menu.
        let p8 = cx.update(|window, _| {
            window
                .elements()
                .into_iter()
                .find(|element| {
                    element.path().last()
                        == Some(&gpui_kit::ElementId::Name("post.p8.avatar".into()))
                })
                .map(|element| element.bounds())
                .expect("p8 shows its avatar")
        });
        let on_p8 = gpui_kit::point(size.width - px(60.), p8.center().y);
        cx.simulate_mouse_move(on_p8, None, gpui_kit::Modifiers::none());
        cx.simulate_mouse_down(on_p8, MouseButton::Right, gpui_kit::Modifiers::none());
        cx.simulate_mouse_up(on_p8, MouseButton::Right, gpui_kit::Modifiers::none());
        draw(cx);
        assert!(cx.update(|_, cx| view.read(cx).menu.read(cx).is_open()));
        click(thread_line, cx);
        assert!(!cx.update(|_, cx| view.read(cx).menu.read(cx).is_open()));
        assert_eq!(
            opened.get(),
            1,
            "the click that closed the menu opened a thread"
        );
        click(thread_line, cx);
        assert_eq!(opened.get(), 2, "a further click opens it");
    }

    /// With one post's menu open, a click on another post's More actions
    /// closes it and opens that post's menu in the same click; a second
    /// click there closes it. A press on one's own More still toggles.
    #[gpui_kit::test]
    fn a_click_on_another_posts_more_moves_its_menu_there(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::MouseButton;
        use gpui_kit::test::TestQueryExt as _;
        let (view, cx) = lightbox_view(cx);
        let draw = |cx: &mut gpui_kit::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        };
        let bounds = |name: &str, cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|window, _| {
                window
                    .elements()
                    .into_iter()
                    .find(|element| {
                        element.path().last() == Some(&gpui_kit::ElementId::Name(name.into()))
                    })
                    .map(|element| element.bounds())
            })
        };
        let open = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| view.read(cx).menu.read(cx).is_open())
        };
        // Hovers `post`, then clicks its More actions.
        let more = |post: &str, cx: &mut gpui_kit::VisualTestContext| {
            draw(cx);
            let avatar = bounds(&format!("post.{post}.avatar"), cx).expect("the post is shown");
            let size = cx.update(|window, _| window.viewport_size());
            let on_post = gpui_kit::point(size.width - px(300.), avatar.center().y);
            cx.simulate_mouse_move(on_post, None, gpui_kit::Modifiers::none());
            draw(cx);
            let at = bounds(&format!("post.{post}.more"), cx)
                .expect("the post shows its hover bar")
                .center();
            cx.simulate_mouse_move(at, None, gpui_kit::Modifiers::none());
            cx.simulate_mouse_down(at, MouseButton::Left, gpui_kit::Modifiers::none());
            cx.simulate_mouse_up(at, MouseButton::Left, gpui_kit::Modifiers::none());
            draw(cx);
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
    fn a_scroll_clears_the_hovered_links_address(cx: &mut gpui_kit::TestAppContext) {
        let (view, cx) = lightbox_view(cx);
        let draw = |cx: &mut gpui_kit::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.run_until_parked();
        };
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
            view.update(cx, |this, cx| this.notify_transcript(cx));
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
    fn copy_text_copies_the_markdown(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::MouseButton;
        let (view, cx) = lightbox_view(cx);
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
        let copied = |cx: &mut gpui_kit::VisualTestContext| {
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

    /// Presses and lets go of `button` at `offset` from the middle of the
    /// button labelled `label`.
    /// The middle of the element named `label`, as drawn now.
    fn label_center(
        label: &str,
        cx: &mut gpui_kit::VisualTestContext,
    ) -> gpui_kit::Point<gpui_kit::Pixels> {
        use gpui_kit::test::TestQueryExt as _;
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.update(|window, _| window.find_by_label(label).bounds().center())
    }

    /// Presses and releases `button` at `at`.
    fn press_at(
        at: gpui_kit::Point<gpui_kit::Pixels>,
        button: gpui_kit::MouseButton,
        cx: &mut gpui_kit::VisualTestContext,
    ) {
        cx.simulate_mouse_move(at, None, gpui_kit::Modifiers::none());
        cx.simulate_mouse_down(at, button, gpui_kit::Modifiers::none());
        cx.simulate_mouse_up(at, button, gpui_kit::Modifiers::none());
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    fn press(
        label: &str,
        offset: (f32, f32),
        button: gpui_kit::MouseButton,
        cx: &mut gpui_kit::VisualTestContext,
    ) {
        use gpui_kit::test::TestQueryExt as _;
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let center = cx.update(|window, _| window.find_by_label(label).bounds().center());
        let at = center + gpui_kit::point(px(offset.0), px(offset.1));
        cx.simulate_mouse_move(at, None, gpui_kit::Modifiers::none());
        cx.simulate_mouse_down(at, button, gpui_kit::Modifiers::none());
        cx.simulate_mouse_up(at, button, gpui_kit::Modifiers::none());
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    /// A click on any file waiting in the tray shows it in the lightbox
    /// among the tray's other files, a card with its icon standing in for
    /// one Matty cannot draw. Rename is in the lightbox's bar and on a
    /// right-click.
    #[gpui_kit::test]
    fn a_tray_file_opens_in_the_lightbox(cx: &mut gpui_kit::TestAppContext) {
        use crate::attachments::PickedFile;
        use gpui_kit::MouseButton;
        let (view, cx) = lightbox_view(cx);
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
        let shown = |cx: &mut gpui_kit::VisualTestContext| {
            cx.update(|_, cx| {
                let this = view.read(cx);
                let current = this.lightbox.read(cx).current().cloned();
                (
                    current
                        .filter(|_| this.lightbox_handle.is_open())
                        .map(|image| image.name.to_string()),
                    this.file_rename.read(cx).handle().is_open(),
                )
            })
        };
        let size = |cx: &mut gpui_kit::VisualTestContext| {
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
    fn a_linked_image_opens_in_the_lightbox(cx: &mut gpui_kit::TestAppContext) {
        let (view, cx) = lightbox_view(cx);
        let url = SharedString::from("https://matty.example.com/shots/sidebar-unread.png");
        select_post(&view, "p4b", cx);
        cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                this.open_linked_image("p4b".into(), url.clone(), window, cx)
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
    if words.is_empty() {
        return None;
    }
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
mod selection_search_tests {
    use super::selection_search;

    #[test]
    fn search_day_is_the_post_day_in_the_zone_given() {
        let zone = |name| jiff::tz::TimeZone::get(name).expect("zone");
        // 2026-03-04 23:30 UTC.
        let ms = 1_772_667_000_000;
        assert_eq!(
            super::local_day_in(ms, &zone("UTC")).as_deref(),
            Some("2026-03-04")
        );
        assert_eq!(
            super::local_day_in(ms, &zone("Asia/Kolkata")).as_deref(),
            Some("2026-03-05")
        );
        assert_eq!(super::local_day_in(0, &zone("UTC")), None);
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
}

#[cfg(test)]
mod floating_day_tests {
    use super::{Row, day_above};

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
        let person = |username: &str| crate::profile::UserProfile {
            attributes: None,
            user_id: username.to_string().into(),
            username: username.to_string().into(),
            display_name: username.to_string().into(),
            position: None,
            presence: crate::sidebar::Presence::Offline,
            status: None,
            time_zone: None,
            tag: None,
            email: None,
            last_active: None,
            full_name: None,
            role: None,
            own: false,
        };
        let (ada, alan, al) = (person("ada"), person("alan"), person("al"));
        let clock = super::SuggestClock {
            now: "2026-12-09T18:10:00[UTC]".parse().unwrap(),
            format: crate::settings::ClockFormat::TwentyFourHour,
            mentioned: vec!["alan".into(), "al".into()],
        };
        let order = |query: &str| {
            super::people_suggestions([&ada, &alan, &al].into_iter(), query, 8, Some(&clock))
                .into_iter()
                .map(|found| found.value.to_string())
                .collect::<Vec<_>>()
        };
        // Alan was mentioned last, so leads; ada was never mentioned.
        assert_eq!(order("a"), ["@alan", "@al", "@ada"]);
        // An exact username still comes first.
        assert_eq!(order("al"), ["@al", "@alan"]);
    }
}

#[cfg(test)]
mod bar_inset_tests {
    use super::ends_with_code_block;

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
