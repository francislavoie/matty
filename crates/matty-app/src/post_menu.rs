//! A message's menu, the same wherever the message is shown: the channel,
//! split view's second pane, a pop-out window and the thread pane. A row is
//! added here once. What one place leaves out is in [`EXCEPTIONS`], with
//! the reason; what the user may not do there is in [`Place`].

use std::rc::Rc;

use gpui_icons::LucideIcon;
use gpui_kit::{App, ClipboardItem, Context, Pixels, Point, SharedString, WeakEntity, Window};

use crate::channel::{
    ChannelCommand, Post, PostKind, PostStatus, QuoteCopy, RemindAt, code_text, deletable,
    editable_now, follow_icon, hideable, local_day, movable_mine, pin_icon, plain_text, quotable,
    reactor_mentions, save_icon, selection_search, table_text, tick_tasks, waiting_to_send,
    zoned_time,
};
use crate::flag::FlagTarget;
use crate::menu_commands;
use crate::style::id;
use crate::surface::PostHost;
use crate::t;
use crate::ui::menu::MenuItem;

/// What the view with the menu does for a row of it. What needs nothing of
/// the view, such as copying the text, is done here.
#[derive(Clone, Debug)]
pub(crate) enum Act {
    /// Opens the emoji picker, at the pointer when it picked the row.
    React(Option<Point<Pixels>>),
    Reply,
    /// Reply with this saved reply (#1727).
    ReplyWith(SharedString),
    Forward,
    Save,
    Unread,
    Remind(RemindAt),
    RemindCustom,
    CopyLink,
    CopyTitledLink(String),
    CopyQuote(QuoteCopy),
    Edit,
    /// Asks first; a message still waiting to send is discarded.
    Delete,
    Retry,
    Dismiss,
    Pin,
    Follow,
    ThreadWindow,
    Quote,
    ReplyPrivately,
    /// Puts text in the message box.
    Insert(String),
    /// Puts text in the message box ahead of what is there.
    PutBack(String),
    Notice(SharedString),
    /// Shows this Markdown; `wide` for its tables and code alone.
    Source {
        body: SharedString,
        wide: bool,
    },
    SearchDay(SharedString),
    Search(String),
    Select,
    SelectToNewest,
    ReadToHere,
    History,
    OpenIssue(String),
    Move,
    MoveMine,
    /// Moves the user's message into the thread under this root (#1895).
    MoveIntoThread(SharedString),
    Flag(FlagTarget),
    App(crate::apps::AppAsk),
    Tick,
    /// Highlights this person's messages (#1871), by id and name.
    Spotlight(SharedString, SharedString),
    Thread(ThreadAct),
}

/// What a row about the open thread as a whole does.
#[derive(Clone, Debug)]
pub(crate) enum ThreadAct {
    ContinueInChannel(QuoteCopy),
    /// Shows this person's replies alone, by id and name.
    Only(SharedString, SharedString),
    Copy {
        markdown: bool,
    },
    #[cfg(not(target_family = "wasm"))]
    SaveFile,
    Links,
    MentionEveryone,
    MentionList,
    Emails,
}

/// Where a message's menu opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum At {
    #[default]
    Channel,
    Thread,
    /// The right pane's lists: saved and pinned messages, search results.
    Listing,
}

/// Where the menu opens and what the user may do there.
#[derive(Clone, Debug, Default)]
pub(crate) struct Place {
    pub at: At,
    pub channel: SharedString,
    pub channel_name: SharedString,
    /// The server is out of reach: a message on its way waits.
    pub away: bool,
    /// Delete other people's posts.
    pub delete_others: bool,
    /// Move a thread to another channel.
    pub move_thread: bool,
    pub react: bool,
    /// Report posts for review.
    pub flag: bool,
    /// Write: the message box, or the thread's reply box, is open.
    pub write: bool,
    /// Reply privately to a post's author: not in a direct or group
    /// message.
    pub private_reply: bool,
    /// The thread just above the post the menu is for, and who started it,
    /// when the user's message could move into it (#1895).
    pub thread_above: Option<(SharedString, SharedString)>,
    /// The user follows the open thread.
    pub following: bool,
    /// The message is a version in the edit history of this one, which can
    /// only be copied; its link and ID are this one's.
    pub version_of: Option<SharedString>,
    /// The thread is in a window of its own already.
    pub own_window: bool,
    /// The thread's "Waiting on" line was put away (#1624).
    pub waiting_hidden: bool,
}

const POSTS: &[At] = &[At::Channel, At::Thread];

/// The rows that are not in every place's menu: where they are, and why
/// they make no sense elsewhere. Anything else is in all of them.
const EXCEPTIONS: [(&[At], &[&str]); 7] = [
    // A thread has "Show only their replies" for the first; its messages
    // have no thread above them to move into.
    (&[At::Channel], &["spotlight", "move-into-thread"]),
    // About the open thread, or a way out of it.
    (
        &[At::Thread],
        &[
            "continue-in-channel",
            "only-their-replies",
            "this-thread",
            "copy-thread",
            "save-thread",
            "show-waiting",
            "links",
            "mention-thread",
            "thread-mention-list",
            "thread-emails",
        ],
    ),
    // A listing shows copies of messages from anywhere: none of them can be
    // changed in place,
    (POSTS, &["react", "edit", "tick-tasks", "follow"]),
    // it has no message box,
    (
        POSTS,
        &[
            "reply-with",
            "quote",
            "reply-privately",
            "mention-reactors",
            "new-list-unfinished",
        ],
    ),
    // it doesn't know what the user may do in the message's channel,
    (POSTS, &["delete", "flag", "move", "move-mine", "app"]),
    // it is no conversation to pick from or read on in,
    (
        POSTS,
        &["select-messages", "select-to-newest", "read-to-here"],
    ),
    // and it mixes channels.
    (POSTS, &["search-day"]),
];

/// Whether the menu at `at` may have the row `name`.
fn offered(name: &str, at: At) -> bool {
    EXCEPTIONS
        .iter()
        .find(|(_, rows)| rows.contains(&name))
        .is_none_or(|(places, _)| places.contains(&at))
}

/// Opens `post`'s menu at `at`, with `first` (a link's or a file's own
/// rows) ahead of it. The hover toolbar's More opens the same one.
pub(crate) fn open<H: PostHost>(
    host: &mut H,
    post: &Post,
    first: Vec<MenuItem>,
    from_bar: bool,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut Context<H>,
) {
    let selected = crate::ui::message::selection_copy_text(window, cx);
    let place = host.menu_place(post, cx);
    let mut rows = Vec::new();
    // First, as it is about the words the user just picked (#1557). The
    // palette leaves it out: the menu names them.
    if let Some((query, shown)) = selection_search(&selected) {
        let (view, post) = (cx.entity().downgrade(), post.clone());
        rows.push(
            MenuItem::new(
                id!("{}.search-selection", prefix(place.at)),
                t!("chan-search-selection", text = shown),
            )
            .icon(LucideIcon::Search)
            .on_click(move |_, window, cx| {
                let act = Act::Search(query.clone());
                view.update(cx, |host, cx| host.menu_act(&post, act, window, cx))
                    .ok();
            }),
        );
    }
    rows.extend(first);
    rows.extend(items(&cx.entity().downgrade(), post, &place, cx));
    host.show_menu(post, (selected, from_bar), rows, at, window, cx);
}

/// `post`'s menu as commands for the palette, the most used first.
pub(crate) fn commands<H: PostHost>(
    view: &WeakEntity<H>,
    post: &Post,
    place: &Place,
    cx: &App,
) -> Vec<ChannelCommand> {
    in_menu_order(menu_commands::record(|| items(view, post, place, cx)))
}

fn prefix(at: At) -> &'static str {
    match at {
        At::Channel => "post.menu",
        At::Thread | At::Listing => "thread.context",
    }
}

fn items<H: PostHost>(view: &WeakEntity<H>, post: &Post, place: &Place, cx: &App) -> Vec<MenuItem> {
    grouped(rows(view, post, place, cx))
}

fn rows<H: PostHost>(view: &WeakEntity<H>, post: &Post, place: &Place, cx: &App) -> Vec<Vec<Row>> {
    let mut post = post.clone();
    if let Some(current) = &place.version_of {
        post.id = current.clone();
    }
    let menu = Builder {
        view,
        post: &Rc::new(post.clone()),
        place,
        cx,
    };
    if place.version_of.is_some() {
        vec![menu.copying()]
    } else if post.status == PostStatus::Sent {
        menu.sent()
    } else {
        menu.unsent()
    }
}

/// The groups that have rows, with a separator between them.
fn grouped(groups: Vec<Vec<Row>>) -> Vec<MenuItem> {
    let mut items = Vec::new();
    for group in groups.into_iter().filter(|group| !group.is_empty()) {
        if !items.is_empty() {
            items.push(MenuItem::separator());
        }
        items.extend(group.into_iter().map(|row| row.item));
    }
    items
}

/// A row of the menu, with what a test wants to know of it.
struct Row {
    #[cfg_attr(not(test), allow(dead_code))]
    name: &'static str,
    #[cfg_attr(not(test), allow(dead_code))]
    key: Option<&'static str>,
    /// The names of the rows in its submenu, and in theirs.
    #[cfg_attr(not(test), allow(dead_code))]
    inside: Vec<&'static str>,
    item: MenuItem,
}

impl Row {
    /// A row another module built.
    fn of(name: &'static str, item: MenuItem) -> Self {
        Self {
            name,
            key: None,
            inside: Vec::new(),
            item,
        }
    }
}

fn copy(text: String, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(text));
}

struct Builder<'a, H> {
    view: &'a WeakEntity<H>,
    post: &'a Rc<Post>,
    place: &'a Place,
    cx: &'a App,
}

impl<H: PostHost> Builder<'_, H> {
    fn id(&self, name: &str) -> SharedString {
        format!("{}.{name}", prefix(self.place.at)).into()
    }

    /// The row `name`, listed in the palette as `listed`, that runs `run`;
    /// `None` where [`EXCEPTIONS`] leaves it out.
    fn row_as(
        &self,
        name: &'static str,
        label: SharedString,
        listed: SharedString,
        run: impl Fn(&mut H, &Post, &mut Window, &mut Context<H>) + 'static,
    ) -> Option<Row> {
        if !offered(name, self.place.at) {
            return None;
        }
        let (view, post) = (self.view.clone(), self.post.clone());
        let mut item = menu_commands::act_as(self.id(name), label, listed, move |_, window, cx| {
            view.update(cx, |host, cx| run(host, &post, window, cx))
                .ok();
        });
        if let Some(icon) = menu_icon(name) {
            item = item.icon(icon);
        }
        // The open menu runs the row by its key, as the selected message
        // does without one.
        let key = menu_key(name);
        if let Some(key) = key {
            item = item.shortcut(key);
        }
        Some(Row {
            key,
            ..Row::of(name, item)
        })
    }

    fn row(
        &self,
        name: &'static str,
        label: SharedString,
        run: impl Fn(&mut H, &Post, &mut Window, &mut Context<H>) + 'static,
    ) -> Option<Row> {
        self.row_as(name, label.clone(), label, run)
    }

    fn act(&self, name: &'static str, label: SharedString, act: Act) -> Option<Row> {
        self.row(name, label, move |host, post, window, cx| {
            host.menu_act(post, act.clone(), window, cx)
        })
    }

    fn act_with_icon(
        &self,
        name: &'static str,
        label: SharedString,
        icon: LucideIcon,
        act: Act,
    ) -> Option<Row> {
        self.act(name, label, act).map(|row| Row {
            item: row.item.icon(icon),
            ..row
        })
    }

    /// A row of "Copy as": short there, `listed` in full in the palette.
    fn copy_as(
        &self,
        name: &'static str,
        label: SharedString,
        listed: SharedString,
        text: String,
    ) -> Option<Row> {
        self.row_as(name, label, listed, move |_, _, _, cx| {
            copy(text.clone(), cx)
        })
    }

    fn submenu(
        &self,
        name: &'static str,
        label: SharedString,
        icon: LucideIcon,
        groups: Vec<Vec<Row>>,
    ) -> Option<Row> {
        let inside: Vec<_> = groups
            .iter()
            .flatten()
            .flat_map(|row| row.inside.iter().copied().chain([row.name]))
            .collect();
        (!inside.is_empty()).then(|| Row {
            inside,
            ..Row::of(
                name,
                MenuItem::submenu(self.id(name), label, grouped(groups)).icon(icon),
            )
        })
    }

    /// The menu of a message the server has.
    fn sent(&self) -> Vec<Vec<Row>> {
        let post = self.post;
        let first = [
            // A closed thread takes no reply.
            (self.place.at != At::Thread || self.place.write)
                .then(|| {
                    // In the thread itself it goes to the reply box.
                    let label = match self.place.at {
                        At::Thread => t!("pane-reply"),
                        _ => t!("chan-reply-in-thread"),
                    };
                    self.act("reply", label, Act::Reply)
                })
                .flatten(),
            self.react(),
            self.act("forward", t!("chan-forward"), Act::Forward),
            self.act_with_icon(
                "save",
                if post.saved {
                    t!("chan-unsave")
                } else {
                    t!("chan-save")
                },
                save_icon(post.saved),
                Act::Save,
            ),
            self.act("unread", t!("chan-mark-unread"), Act::Unread),
            Some(self.remind()),
        ];
        let copying = [
            self.copy_text(),
            self.act("copy-link", t!("chan-copy-link"), Act::CopyLink),
        ];
        let edit = editable_now(post, self.cx)
            .then(|| self.act("edit", t!("chan-edit"), Act::Edit))
            .flatten();
        let more = self.submenu(
            "more",
            t!("chan-more-menu"),
            LucideIcon::Ellipsis,
            self.more(),
        );
        let delete = deletable(post, self.place.away, self.place.delete_others)
            .then(|| self.act("delete", t!("chan-delete-menu"), Act::Delete))
            .flatten()
            .map(|row| Row {
                item: row.item.destructive(),
                ..row
            });
        vec![
            first.into_iter().flatten().collect(),
            copying.into_iter().flatten().collect(),
            [edit, more, delete].into_iter().flatten().collect(),
        ]
    }

    /// The menu of a message only this computer has: one that failed, waits
    /// to send (#195) or is on its way, or a note only the user sees.
    fn unsent(&self) -> Vec<Vec<Row>> {
        let post = self.post;
        let waiting = waiting_to_send(post, self.place.away);
        let retry = (post.status == PostStatus::Failed)
            .then(|| self.act("retry", t!("chan-retry"), Act::Retry))
            .flatten();
        let edit = waiting
            .then(|| self.act("edit", t!("chan-edit"), Act::Edit))
            .flatten();
        let last = if post.status == PostStatus::Ephemeral {
            self.act("dismiss", t!("chan-dismiss"), Act::Dismiss)
        } else {
            waiting
                .then(|| self.act("discard", t!("chan-discard-menu"), Act::Delete))
                .flatten()
        };
        vec![
            [retry, edit].into_iter().flatten().collect(),
            self.copying(),
            last.into_iter().collect(),
        ]
    }

    /// Copying alone, for a message that can't be answered.
    fn copying(&self) -> Vec<Row> {
        let mut rows: Vec<Row> = self.copy_text().into_iter().collect();
        rows.extend(self.copy_and_view());
        rows
    }

    fn react(&self) -> Option<Row> {
        if !self.place.react
            || !offered("react", self.place.at)
            || !crate::priority::Features::read(self.cx).can_react_anew(self.post.reactions.len())
        {
            return None;
        }
        let (view, post) = (self.view.clone(), self.post.clone());
        let item = menu_commands::act(
            self.id("react"),
            t!("chan-add-reaction-menu"),
            move |event, window, cx| {
                // The picker opens where the menu was, not at the composer.
                let act = Act::React(crate::post_row::pointer(event));
                view.update(cx, |host, cx| host.menu_act(&post, act, window, cx))
                    .ok();
            },
        )
        .icon(LucideIcon::FaceSlightlySmilingPlus);
        Some(Row::of("react", item))
    }

    fn remind(&self) -> Row {
        let menu = t!("chan-remind");
        let choice = |id: String, label: SharedString, act: Act| {
            let (view, post) = (self.view.clone(), self.post.clone());
            menu_commands::act_in(&menu, self.id(&id), label, move |_, window, cx| {
                let act = act.clone();
                view.update(cx, |host, cx| host.menu_act(&post, act, window, cx))
                    .ok();
            })
        };
        let choices = RemindAt::ALL
            .into_iter()
            .map(|at| choice(format!("remind.{at:?}"), at.label(), Act::Remind(at)))
            .chain([choice(
                "remind.custom".into(),
                t!("chan-remind-custom"),
                Act::RemindCustom,
            )])
            .collect::<Vec<_>>();
        let item =
            MenuItem::submenu(self.id("remind"), menu.clone(), choices).icon(LucideIcon::Clock);
        Row::of("remind", item)
    }

    /// The text as written, Markdown and all, as Mattermost copies it.
    fn copy_text(&self) -> Option<Row> {
        self.row("copy", t!("chan-copy-text"), |_, post, _, cx| {
            copy(post.body.to_string(), cx)
        })
    }

    /// Everything else, the message's own actions first and what concerns
    /// the whole thread toward the end.
    fn more(&self) -> Vec<Vec<Row>> {
        let mut groups = vec![self.keep(), self.answer(), self.copy_and_view()];
        groups.extend([self.organize(), self.change(), self.thread()]);
        let (ask, root) = (
            self.view.clone(),
            (!self.post.root_id.is_empty()).then_some(&self.post.root_id),
        );
        if offered("app", self.place.at) {
            let post = self.post.clone();
            groups.push(
                crate::apps::post_menu_items(
                    &self.place.channel,
                    &self.post.id,
                    root,
                    &self.id("app"),
                    move |app, window, cx| {
                        let act = Act::App(app);
                        ask.update(cx, |host, cx| host.menu_act(&post, act, window, cx))
                            .ok();
                    },
                    self.cx,
                )
                .into_iter()
                .map(|item| Row::of("app", item.icon(LucideIcon::Blocks)))
                .collect(),
            );
        }
        if self.place.flag && self.post.kind == PostKind::Regular {
            let target = FlagTarget {
                post: self.post.id.clone(),
                author: self.post.author.clone(),
                body: self.post.body.clone(),
            };
            let flag = self.act("flag", t!("chan-flag"), Act::Flag(target));
            groups.push(
                flag.map(|row| Row {
                    item: row.item.destructive(),
                    ..row
                })
                .into_iter()
                .collect(),
            );
        }
        groups
    }

    /// Pin, then Follow.
    fn keep(&self) -> Vec<Row> {
        let post = self.post;
        let pin = self.act_with_icon(
            "pin",
            if post.pinned {
                t!("chan-unpin")
            } else {
                t!("chan-pin")
            },
            pin_icon(post.pinned),
            Act::Pin,
        );
        let follow = match (&post.replies, post.follow_message) {
            _ if self.place.at == At::Thread => Some((self.place.following, false)),
            (Some(replies), _) => Some((replies.following, false)),
            (None, Some(following)) => Some((following, true)),
            (None, None) => None,
        };
        let follow = follow.and_then(|(following, message)| {
            let label = match (following, message) {
                (true, false) => t!("chan-unfollow-thread"),
                (false, false) => t!("chan-follow-thread"),
                (true, true) => t!("chan-unfollow-message"),
                (false, true) => t!("chan-follow-message"),
            };
            self.act_with_icon("follow", label, follow_icon(following), Act::Follow)
        });
        pin.into_iter().chain(follow).collect()
    }

    /// Other ways to answer it.
    fn answer(&self) -> Vec<Row> {
        let post = self.post;
        let mut rows = Vec::new();
        if self.place.write && offered("reply-with", self.place.at) {
            let place = crate::saved_replies::Place {
                channel: self.place.channel.to_string(),
                channel_name: self.place.channel_name.to_string(),
                person: (!post.mine).then(|| post.author.to_string()),
            };
            let (view, post) = (self.view.clone(), post.clone());
            rows.extend(
                crate::saved_replies::reply_with_menu(
                    &place,
                    move |text, window, cx| {
                        let act = Act::ReplyWith(text);
                        view.update(cx, |host, cx| host.menu_act(&post, act, window, cx))
                            .ok();
                    },
                    self.cx,
                )
                .map(|item| Row::of("reply-with", item)),
            );
        }
        if self.place.write && quotable(post) {
            rows.extend(self.act("quote", t!("chan-quote"), Act::Quote));
        }
        if !post.mine
            && self.place.private_reply
            && post.webhook.is_none()
            && post.tag != Some(crate::profile::AuthorTag::Bot)
            && quotable(post)
        {
            rows.extend(self.act(
                "reply-privately",
                t!("chan-reply-privately"),
                Act::ReplyPrivately,
            ));
        }
        // A reply, not the root: its side topic can go on in the channel.
        if !post.root_id.is_empty() && !self.place.channel.is_empty() && quotable(post) {
            rows.extend(self.act(
                "continue-in-channel",
                t!("pane-continue-in-channel"),
                Act::Thread(ThreadAct::ContinueInChannel(QuoteCopy::new(post, self.cx))),
            ));
        }
        if self.place.write
            && let Some((mentions, partial)) = reactor_mentions(&post.reactions)
        {
            rows.extend(self.row(
                "mention-reactors",
                t!("chan-mention-reactors"),
                move |host, post, window, cx| {
                    host.menu_act(post, Act::Insert(format!("{mentions} ")), window, cx);
                    if partial {
                        let note = Act::Notice(t!("chan-mention-reactors-partial"));
                        host.menu_act(post, note, window, cx);
                    }
                },
            ));
        }
        rows
    }

    /// "Copy as", then the ways to look at the message and keep parts of it
    /// as a file.
    fn copy_and_view(&self) -> Vec<Row> {
        let post = self.post;
        let sent = post.status == PostStatus::Sent;
        let mut copies = vec![self.copy_as(
            "copy-plain",
            t!("chan-copy-as-plain"),
            t!("chan-copy-plain"),
            plain_text(&post.body),
        )];
        if quotable(post) {
            let quote = Act::CopyQuote(QuoteCopy::new(post, self.cx));
            copies.push(self.row_as(
                "copy-quote",
                t!("chan-copy-as-quote"),
                t!("chan-copy-quote"),
                move |host, post, window, cx| host.menu_act(post, quote.clone(), window, cx),
            ));
        }
        if sent {
            copies.push(self.row_as(
                "copy-titled-link",
                t!("chan-copy-as-link"),
                t!("chan-copy-titled-link"),
                |host, post, window, cx| {
                    let act = Act::CopyTitledLink(plain_text(&post.body));
                    host.menu_act(post, act, window, cx)
                },
            ));
        }
        if let Some((code, count)) = code_text(&post.body) {
            copies.push(self.copy_as(
                "copy-code",
                t!("chan-copy-as-code", count = count),
                t!("chan-copy-code", count = count),
                code,
            ));
        }
        if let Some(tsv) = table_text(&post.body) {
            copies.push(self.copy_as(
                "copy-table",
                t!("chan-copy-as-table"),
                t!("chan-copy-table"),
                tsv,
            ));
        }
        if let Some(list) = self.unfinished() {
            copies.push(self.row_as(
                "copy-unfinished",
                t!("chan-copy-as-unfinished"),
                t!("chan-copy-unfinished"),
                move |host, post, window, cx| {
                    copy(list.clone(), cx);
                    let note = Act::Notice(t!("chan-copy-unfinished-done"));
                    host.menu_act(post, note, window, cx);
                },
            ));
        }
        // A post the server has not taken yet has a local placeholder id.
        if sent {
            copies.push(self.copy_as(
                "copy-id",
                t!("chan-copy-as-id"),
                t!("chan-copy-id"),
                post.id.to_string(),
            ));
        }
        let mut rows: Vec<Row> = self
            .submenu(
                "copy-as",
                t!("chan-copy-as"),
                LucideIcon::Files,
                vec![copies.into_iter().flatten().collect()],
            )
            .into_iter()
            .collect();
        rows.extend(self.act(
            "view-source",
            t!("chan-view-source"),
            Act::Source {
                body: post.body.clone(),
                wide: false,
            },
        ));
        let wide = matty_markdown::wide_blocks(&post.body);
        if !wide.is_empty() {
            rows.extend(self.act(
                "view-wide",
                t!("chan-view-wide"),
                Act::Source {
                    body: wide.join("\n\n").into(),
                    wide: true,
                },
            ));
        }
        #[cfg(not(target_family = "wasm"))]
        rows.extend(self.save_parts());
        if let Some((label, time)) = zoned_time(post, self.cx) {
            rows.extend(self.copy_as("zoned-time", label.clone(), label, time));
        }
        if let Some(day) = local_day(post.created_ms) {
            rows.extend(self.act("search-day", t!("chan-search-day"), Act::SearchDay(day)));
        }
        rows
    }

    /// The message's first code block (#1755) and table (#1818) as files.
    /// Not on the web, which has no save dialog.
    #[cfg(not(target_family = "wasm"))]
    fn save_parts(&self) -> Vec<Row> {
        use crate::channel::{code_file_name, table_csv};
        let mut rows = Vec::new();
        let blocks = matty_markdown::code_blocks(&self.post.body);
        let more = blocks.len() > 1;
        if let Some((language, code)) = blocks.into_iter().next() {
            let done = move |saved: Result<String, ()>| match saved {
                Ok(file) if more => t!("chan-save-code-first", file = file),
                Ok(file) => t!("chan-save-code-done", file = file),
                Err(()) => t!("chan-save-code-failed"),
            };
            let name = code_file_name(language.as_deref());
            rows.extend(self.row(
                "save-code",
                t!("chan-save-code"),
                move |_, post, window, cx| save_file(&name, &code, post, done, window, cx),
            ));
        }
        if let Some((csv, more)) = table_csv(&self.post.body) {
            let done = move |saved: Result<String, ()>| match saved {
                Ok(file) if more => t!("chan-save-table-first", file = file),
                Ok(file) => t!("chan-save-code-done", file = file),
                Err(()) => t!("chan-save-table-failed"),
            };
            rows.extend(self.row(
                "save-table",
                t!("chan-save-table"),
                move |_, post, window, cx| {
                    save_file("table.csv", &csv, post, done, window, cx) // i18n-ignore
                },
            ));
        }
        rows
    }

    /// Picking, reading and sorting out messages.
    fn organize(&self) -> Vec<Row> {
        let post = self.post;
        let mut rows = vec![
            self.act("select-messages", t!("chan-select-messages"), Act::Select),
            self.act(
                "select-to-newest",
                t!("chan-select-to-newest"),
                Act::SelectToNewest,
            ),
            self.act(
                "read-to-here",
                t!("chan-mark-read-to-here"),
                Act::ReadToHere,
            ),
            crate::nudges::menu_item(prefix(self.place.at), post, &self.place.channel, self.cx)
                .map(|item| Row::of("nudge", item)),
        ];
        if !post.mine && post.webhook.is_none() && !post.author_id.is_empty() {
            let (person, name) = (post.author_id.clone(), post.author.clone());
            rows.push(self.act(
                "spotlight",
                t!("chan-spotlight", name = name.to_string()),
                Act::Spotlight(person, name),
            ));
        }
        if !post.root_id.is_empty() && !post.author_id.is_empty() {
            let (person, name) = (post.author_id.clone(), post.author.clone());
            rows.push(self.act(
                "only-their-replies",
                t!("pane-thread-only-show"),
                Act::Thread(ThreadAct::Only(person, name)),
            ));
        }
        // Only a post that arrived this session has a reason (#1875).
        if let Some(reason) = (!post.mine)
            .then(|| crate::why_notified::reason(&post.id, self.cx))
            .flatten()
        {
            rows.push(self.act(
                "why-notified",
                reason.question(),
                Act::Notice(reason.answer()),
            ));
        }
        if hideable(post) {
            rows.push(self.row("hide", t!("chan-hide-message"), |_, post, _, cx| {
                crate::hidden_users::hide_post(&post.id, true, cx)
            }));
        }
        rows.into_iter().flatten().collect()
    }

    /// What changes the message, or takes it elsewhere.
    fn change(&self) -> Vec<Row> {
        let (post, place) = (self.post, self.place);
        let mut rows = Vec::new();
        if post.mine && post.edited {
            rows.push(self.act("history", t!("chan-edit-history"), Act::History));
        }
        if tick_tasks::can_tick(post, self.cx) {
            rows.push(self.act("tick-tasks", t!("chan-tick-tasks"), Act::Tick));
        }
        if let Some(list) = self.unfinished().filter(|_| post.mine && place.write) {
            rows.push(self.act(
                "new-list-unfinished",
                t!("chan-new-list-unfinished"),
                Act::PutBack(format!("{list}\n")),
            ));
        }
        if place.move_thread && post.kind == PostKind::Regular {
            rows.push(self.act("move", t!("chan-move-thread"), Act::Move));
        } else if movable_mine(post) {
            rows.push(self.act("move-mine", t!("chan-move-mine"), Act::MoveMine));
        }
        if let Some((root, name)) = place.thread_above.clone()
            && movable_mine(post)
        {
            rows.push(self.act(
                "move-into-thread",
                t!("chan-move-into-thread", name = name.to_string()),
                Act::MoveIntoThread(root),
            ));
        }
        let issue_link = crate::settings::SettingsStore::try_global(self.cx)
            .is_some_and(|store| crate::issue_link::usable(&store.read(self.cx).get().issue_link));
        if issue_link && !post.body.trim().is_empty() {
            rows.push(self.act(
                "open-issue",
                t!("chan-open-issue"),
                Act::OpenIssue(plain_text(&post.body)),
            ));
        }
        rows.into_iter().flatten().collect()
    }

    /// The thread in a window of its own and, in it, what concerns the
    /// whole thread and not the one message.
    fn thread(&self) -> Vec<Row> {
        // A phone has one window, and so has a browser tab.
        let window = (crate::popout::available() && !self.place.own_window)
            .then(|| self.act("thread-window", t!("chan-thread-window"), Act::ThreadWindow))
            .flatten();
        let this = (self.place.at == At::Thread)
            .then(|| {
                let rows = self.this_thread();
                let label = t!("pane-this-thread");
                self.submenu("this-thread", label, LucideIcon::MessagesSquare, vec![rows])
            })
            .flatten();
        window.into_iter().chain(this).collect()
    }

    fn this_thread(&self) -> Vec<Row> {
        let act = |name, label, act| self.act(name, label, Act::Thread(act));
        let mut rows = vec![Some(self.copy_thread())];
        #[cfg(not(target_family = "wasm"))]
        rows.push(act(
            "save-thread",
            t!("pane-save-thread"),
            ThreadAct::SaveFile,
        ));
        rows.push(act("links", t!("pane-links-thread"), ThreadAct::Links));
        // A "Waiting on" line put away comes back from here (#1624).
        if self.place.waiting_hidden {
            rows.push(
                self.row("show-waiting", t!("pane-waiting-show"), |_, post, _, cx| {
                    crate::right_pane::set_waiting_shown(&post.thread_root(), true, cx)
                }),
            );
        }
        // The names go into the reply box.
        if self.place.write {
            rows.push(act(
                "mention-thread",
                t!("pane-mention-thread"),
                ThreadAct::MentionEveryone,
            ));
        }
        rows.push(act(
            "thread-mention-list",
            t!("pane-save-mention-list"),
            ThreadAct::MentionList,
        ));
        rows.push(act(
            "thread-emails",
            t!("pane-thread-emails"),
            ThreadAct::Emails,
        ));
        rows.into_iter().flatten().collect()
    }

    /// "Copy thread" (#1517), as text or Markdown.
    fn copy_thread(&self) -> Row {
        let menu = t!("pane-copy-thread");
        let choices = [
            ("text", t!("chan-copy-text"), false),
            ("markdown", t!("chan-copy-markdown"), true),
        ]
        .map(|(name, label, markdown)| {
            let (view, post) = (self.view.clone(), self.post.clone());
            menu_commands::act_in(
                &menu,
                self.id(&format!("copy-thread.{name}")),
                label,
                move |_, window, cx| {
                    let act = Act::Thread(ThreadAct::Copy { markdown });
                    view.update(cx, |host, cx| host.menu_act(&post, act, window, cx))
                        .ok();
                },
            )
        });
        let item = MenuItem::submenu(self.id("copy-thread"), menu.clone(), choices)
            .icon(LucideIcon::ClipboardCopy);
        Row::of("copy-thread", item)
    }

    /// The checklist items not ticked yet, as a list.
    fn unfinished(&self) -> Option<String> {
        (self.post.kind == PostKind::Regular && self.post.status == PostStatus::Sent)
            .then(|| tick_tasks::unfinished(&self.post.body))
            .flatten()
    }
}

/// Asks where to save `text`, offering `name`, and writes it there, saying
/// how it went as `done` puts it.
#[cfg(not(target_family = "wasm"))]
fn save_file<H: PostHost>(
    name: &str,
    text: &str,
    post: &Post,
    done: impl Fn(Result<String, ()>) -> SharedString + 'static,
    window: &mut Window,
    cx: &mut Context<H>,
) {
    let saved = crate::channel::save_as(name, text.to_owned(), cx);
    let post = post.clone();
    cx.spawn_in(window, async move |this, cx| {
        let Some(saved) = saved.await else {
            return;
        };
        let note = Act::Notice(done(saved));
        this.update_in(cx, |host, window, cx| {
            host.menu_act(&post, note, window, cx)
        })
        .ok();
    })
    .detach();
}

/// The single key a selected message answers to for a message menu item,
/// shown beside it as the web app's menu does; the open menu runs the item
/// when it is pressed.
///
/// None on a phone: it has no keys to press, and the hints crowd the menu.
pub(crate) fn menu_key(name: &str) -> Option<&'static str> {
    if gpui_kit::is_mobile() {
        return None;
    }
    Some(match name {
        "reply" => "r",
        "edit" => "e",
        "delete" => "delete",
        "forward" => "f",
        "follow" => "t",
        "unread" => "u",
        "save" => "s",
        "pin" => "p",
        "copy" => "c",
        "copy-link" => "l",
        "quote" => "q",
        "hide" => "h",
        "read-to-here" => "shift-u",
        "thread-window" => "shift-r",
        _ => return None,
    })
}

/// A selected message's `commands` with the ones used most in front, about
/// as its menu has them; in it a submenu's choices come between.
fn in_menu_order(mut commands: Vec<ChannelCommand>) -> Vec<ChannelCommand> {
    const FIRST: [&str; 9] = [
        "reply",
        "react",
        "forward",
        "save",
        "unread",
        "copy",
        "copy-link",
        "edit",
        "pin",
    ];
    commands.sort_by_key(|command| {
        let name = command.id.rsplit('.').next().unwrap_or_default();
        FIRST
            .iter()
            .position(|first| *first == name)
            .unwrap_or(FIRST.len())
    });
    commands
}

/// The icon beside a message menu item, as the web app's menu shows one
/// beside each action; the same as the hover bar's where it has the
/// action. Items whose icon follows a state (save, pin, follow) set theirs.
pub(crate) fn menu_icon(name: &str) -> Option<LucideIcon> {
    Some(match name {
        "reply" => LucideIcon::MessageSquareReply,
        "thread-window" => LucideIcon::AppWindow,
        "react" => LucideIcon::FaceSlightlySmilingPlus,
        "forward" => LucideIcon::Forward,
        "quote" => LucideIcon::Quote,
        "reply-privately" => LucideIcon::MessageSquareLock,
        "spotlight" => LucideIcon::Spotlight,
        "open-issue" => LucideIcon::TicketPlus,
        "why-notified" => LucideIcon::Info,
        "mention-reactors" => LucideIcon::AtSign,
        "select-messages" => LucideIcon::ListChecks,
        "select-to-newest" => LucideIcon::ListEnd,
        "unread" => LucideIcon::MailOpen,
        "read-to-here" => LucideIcon::CheckCheck,
        "hide" => LucideIcon::EyeOff,
        "history" => LucideIcon::RotateCcwClock,
        "move" | "move-mine" => LucideIcon::MoveRight,
        "move-into-thread" => LucideIcon::CornerDownRight,
        "copy-link" => LucideIcon::Link,
        "copy-titled-link" => LucideIcon::LinkHorizontal,
        "edit" => LucideIcon::Pencil,
        "retry" => LucideIcon::RotateCw,
        "discard" => LucideIcon::Trash2,
        "tick-tasks" => LucideIcon::ListTodo,
        "copy-unfinished" => LucideIcon::ClipboardList,
        "new-list-unfinished" => LucideIcon::ListPlus,
        "copy" => LucideIcon::Copy,
        "copy-plain" => LucideIcon::ClipboardType,
        "copy-quote" => LucideIcon::TextQuote,
        "view-source" => LucideIcon::CodeXml,
        "search-day" => LucideIcon::CalendarSearch,
        "view-wide" => LucideIcon::MoveHorizontal,
        "zoned-time" => LucideIcon::Clock,
        "save-code" => LucideIcon::FileDown,
        "copy-id" => LucideIcon::Hash,
        "copy-code" => LucideIcon::Code,
        "copy-table" => LucideIcon::Table,
        "save-table" => LucideIcon::FileSpreadsheet,
        "remind" => LucideIcon::Clock,
        // The thread pane's own.
        "continue-in-channel" => LucideIcon::MessageSquareShare,
        "only-their-replies" => LucideIcon::ListFilter,
        "show-waiting" => LucideIcon::ClockFading,
        "save-thread" => LucideIcon::BookmarkPlus,
        "links" => LucideIcon::ExternalLink,
        "mention-thread" => LucideIcon::AtSign,
        "thread-mention-list" => LucideIcon::Users,
        "thread-emails" => LucideIcon::Mail,
        "dismiss" => LucideIcon::X,
        // Mattermost's "Flag message" warns, as a report does.
        "flag" => LucideIcon::TriangleExclamationPoint,
        "delete" => LucideIcon::Trash2,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::channel::ChannelView;

    fn init(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::init_for_tests(cx);
            crate::settings::change(cx, |settings| {
                settings.issue_link = "https://example.com/new?title={title}".into();
            });
            let replies = crate::saved_replies::SavedReplies::new(Rc::new(|_, _, _| {}));
            cx.set_global(replies);
            crate::saved_replies::load(&[crate::saved_replies::preference(1, "On it.")], cx);
        });
    }

    fn post(mine: bool) -> Post {
        let model = crate::preview::channel("general").unwrap();
        Post {
            mine,
            edited: mine,
            kind: PostKind::Regular,
            status: PostStatus::Sent,
            body:
                "Notes\n\n- [ ] Ship\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```rust\nlet a = 1;\n```"
                    .into(),
            created_ms: crate::channel::now_ms(),
            webhook: None,
            tag: None,
            burn: None,
            ..model.posts[0].clone()
        }
    }

    /// Messages that between them have every row, but the ones the server
    /// or the session brings: an App's, why it notified, the reply reminder.
    fn samples() -> Vec<Post> {
        let lone = Post {
            reactions: Vec::new(),
            files: Vec::new(),
            replies: None,
            priority: None,
            root_id: "".into(),
            follow_message: Some(false),
            ..post(true)
        };
        let reply = Post {
            root_id: "root".into(),
            replies: None,
            reactions: vec![crate::channel::PostReaction {
                emoji: "\u{1F44D}".into(),
                count: 1,
                mine: false,
                users: vec!["Ada".into()],
                usernames: vec!["ada".into()],
            }],
            ..post(false)
        };
        vec![post(true), post(false), lone, reply]
    }

    /// A place where the user may do everything.
    fn place(at: At) -> Place {
        Place {
            at,
            channel: "c1".into(),
            channel_name: "general".into(),
            delete_others: true,
            react: true,
            flag: true,
            write: true,
            private_reply: true,
            thread_above: Some(("p0".into(), "Ada".into())),
            waiting_hidden: true,
            ..Place::default()
        }
    }

    fn built(post: &Post, place: &Place, cx: &App) -> Vec<Vec<Row>> {
        rows(&WeakEntity::<ChannelView>::new_invalid(), post, place, cx)
    }

    /// The menu's own rows, a `|` between groups.
    fn top(post: &Post, place: &Place, cx: &App) -> String {
        let groups = built(post, place, cx);
        let groups = groups.iter().filter(|group| !group.is_empty());
        let names = groups.map(|group| {
            let names: Vec<_> = group.iter().map(|row| row.name).collect();
            names.join(" ")
        });
        names.collect::<Vec<_>>().join(" | ")
    }

    #[gpui_kit::test]
    fn the_menu_is_short_and_in_one_order(cx: &mut gpui_kit::TestAppContext) {
        init(cx);
        cx.update(|cx| {
            for at in [At::Channel, At::Thread] {
                let place = place(at);
                let start = "reply react forward save unread remind | copy copy-link | ";
                assert_eq!(
                    top(&post(true), &place, cx),
                    format!("{start}edit more delete")
                );
                assert_eq!(top(&post(false), &place, cx), format!("{start}more delete"));
                let member = Place {
                    delete_others: false,
                    ..place.clone()
                };
                assert_eq!(top(&post(false), &member, cx), format!("{start}more"));
                let unsent = |status| Post {
                    status,
                    ..post(true)
                };
                let copying = "copy copy-as view-source view-wide save-code save-table search-day";
                assert_eq!(
                    top(&unsent(PostStatus::Failed), &place, cx),
                    format!("retry edit | {copying} | discard")
                );
                let version = Place {
                    at: At::Listing,
                    version_of: Some("p1".into()),
                    ..Place::default()
                };
                let earlier = top(&unsent(PostStatus::Sent), &version, cx);
                assert!(
                    earlier.starts_with("copy ") && !earlier.contains('|'),
                    "{earlier}"
                );
                assert_eq!(top(&unsent(PostStatus::Pending), &place, cx), copying);
                assert_eq!(
                    top(&unsent(PostStatus::Ephemeral), &place, cx),
                    format!("{copying} | dismiss")
                );
            }
        });
    }

    /// Pin leads More, with its key.
    #[gpui_kit::test]
    fn more_starts_with_pin(cx: &mut gpui_kit::TestAppContext) {
        init(cx);
        cx.update(|cx| {
            let (view, place) = (WeakEntity::<ChannelView>::new_invalid(), place(At::Thread));
            let post = Rc::new(post(false));
            let menu = Builder {
                view: &view,
                post: &post,
                place: &place,
                cx,
            };
            let more = menu.more();
            assert_eq!((more[0][0].name, more[0][0].key), ("pin", Some("p")));
            let rows: Vec<_> = more.iter().flatten().map(|row| row.name).collect();
            for name in ["reply-with", "copy-as", "view-source", "save-code"] {
                assert!(rows.contains(&name), "{name} is in More: {rows:?}");
            }
        });
    }

    /// The open menu runs a row by its key, so no two show the same one.
    #[gpui_kit::test]
    fn no_two_rows_show_the_same_key(cx: &mut gpui_kit::TestAppContext) {
        init(cx);
        cx.update(|cx| {
            for at in [At::Channel, At::Thread, At::Listing] {
                for post in samples() {
                    for status in [
                        PostStatus::Sent,
                        PostStatus::Failed,
                        PostStatus::Pending,
                        PostStatus::Ephemeral,
                    ] {
                        let post = Post {
                            status,
                            ..post.clone()
                        };
                        let mut seen = BTreeSet::new();
                        let rows = built(&post, &place(at), cx);
                        for key in rows.iter().flatten().filter_map(|row| row.key) {
                            assert!(seen.insert(key), "{at:?}, {status:?}: {key} twice");
                        }
                    }
                }
            }
        });
    }

    /// What can be done to a message in one place can be done in the
    /// others, but for [`EXCEPTIONS`], each of which is a row there is.
    #[gpui_kit::test]
    fn every_place_has_the_same_rows_but_the_exceptions(cx: &mut gpui_kit::TestAppContext) {
        init(cx);
        cx.update(|cx| {
            let names = |at| -> BTreeSet<&'static str> {
                let place = place(at);
                let moves = Place {
                    move_thread: true,
                    ..place.clone()
                };
                samples()
                    .iter()
                    .flat_map(|post| {
                        let mut groups = built(post, &place, cx);
                        groups.extend(built(post, &moves, cx));
                        groups
                    })
                    .flatten()
                    .flat_map(|row| row.inside.into_iter().chain([row.name]))
                    .collect()
            };
            let places = [At::Channel, At::Thread, At::Listing].map(|at| (at, names(at)));
            let every: BTreeSet<_> = places.iter().flat_map(|(_, names)| names).collect();
            for (at, names) in &places {
                let expected: BTreeSet<_> = every
                    .iter()
                    .map(|name| **name)
                    .filter(|name| offered(name, *at))
                    .collect();
                assert_eq!(*names, expected, "{at:?}");
            }
            for name in EXCEPTIONS.iter().flat_map(|(_, names)| *names) {
                // An App's rows come from the server.
                assert!(
                    *name == "app" || every.contains(name),
                    "no menu has {name:?}"
                );
            }
        });
    }
}
