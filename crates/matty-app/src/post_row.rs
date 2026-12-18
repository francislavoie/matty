//! One post row for every pane that shows posts (#684): the channel (and
//! its pop-out) and the thread pane. Each pane implements [`PostHost`] for
//! what a row's controls do there; [`post_message`] builds the row and
//! [`hover_actions`] its toolbar, so the panes can't drift apart again.

use crate::attachments::PostFile;
use std::rc::Rc;

use gpui_icons::LucideIcon;
use gpui_kit::{
    AnyElement, App, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, Point, SharedString, Styled as _, WeakEntity, Window, div, prelude::FluentBuilder as _,
};

use crate::channel::{
    Post, PostKind, PostStatus, copy_prefix, message_density, post_editor, post_markers, post_time,
    queued, queued_marker, quick_reaction_buttons, reaction_tooltip,
};
use crate::interactive::{ActionChoice, Menus};
use crate::style::{self, TypeStyleExt as _};
use crate::t;
use crate::ui::menu::MenuItem;
use crate::ui::{
    attachment::{Attachment, AttachmentStatus},
    button::{Button, ButtonSize, ButtonVariant},
    composer::ComposerState,
    embed::MessageEmbed,
    message::{Message, MessageHighlight, MessageStatus, message_action, message_actions},
    theme::UiTheme,
};

/// What a row's controls do in the pane that shows it.
pub(crate) trait PostHost: Sized + 'static {
    /// The start of the row's element ids: `post` in the channel, `thread`
    /// in the thread pane.
    const PREFIX: &'static str;

    /// Sends a failed post again.
    fn retry_post(&mut self, id: SharedString, cx: &mut Context<Self>);
    /// Deletes a failed post, or dismisses an ephemeral one.
    fn discard_post(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>);
    /// Adds or removes the user's `emoji` on post `id`.
    fn react_to(&mut self, id: SharedString, emoji: SharedString, cx: &mut Context<Self>);
    /// Opens the emoji picker to react to post `id` beside `at`, the
    /// pointer on the button that asked for it, or closes it when it is
    /// already open for `id`.
    fn pick_reaction(
        &mut self,
        id: SharedString,
        at: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    );
    /// Opens the emoji picker for the post being edited, `id`, beside `at`,
    /// or closes it when it is already open for it; a pick goes into the
    /// edit box.
    fn pick_edit_emoji(
        &mut self,
        id: SharedString,
        at: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    );
    /// Whether the user may react to posts here; a moderated channel can
    /// take that away.
    fn may_react(&self) -> bool {
        true
    }
    /// Whether the pane's post menu or a post's reaction picker is open,
    /// which hides the toolbar's tooltips so they don't sit over it.
    fn post_menu_open(&self, cx: &App) -> bool;
    /// Opens the More menu for `post` at `at`.
    fn open_post_menu_at(
        &mut self,
        post: &Post,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    );
    /// Opens a link in a post's text.
    fn open_post_link(&mut self, url: SharedString, cx: &mut Context<Self>);
    /// Asks before opening a link whose text names another site (#1644).
    fn confirm_link(
        &mut self,
        url: SharedString,
        mismatch: crate::link_check::Mismatch,
        window: &mut Window,
        cx: &mut Context<Self>,
    );
    /// Opens the right-click menu of post `id` for a link `url` in its
    /// text: [`link_items`] first, then the post's own menu (#757).
    fn open_link_menu(
        &mut self,
        id: SharedString,
        url: SharedString,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    );
    /// Opens or downloads one of a post's files.
    fn open_post_file(&mut self, file: SharedString, cx: &mut Context<Self>);
    /// Whether a click on a file card can preview the file here (a PDF in
    /// the viewer), so the card gets a Download button of its own.
    const PREVIEWS_FILES: bool = false;
    /// The Download button on a card that previews: saves the file without
    /// opening it.
    fn save_post_file(&mut self, file: SharedString, cx: &mut Context<Self>) {
        self.open_post_file(file, cx);
    }
    /// A click on one of a post's file cards: a view that can show the
    /// file itself (a PDF in the viewer) does; else it opens or downloads.
    fn view_post_file(&mut self, file: SharedString, _window: &mut Window, cx: &mut Context<Self>) {
        self.open_post_file(file, cx);
    }
    /// Copies a public link to one of a post's files.
    fn copy_post_file_link(&mut self, file: SharedString, cx: &mut Context<Self>);
    /// Copies one of a post's images at full resolution (`copy_image`
    /// once the original is here).
    fn copy_post_image(&mut self, file: SharedString, cx: &mut Context<Self>);
    /// Opens the right-click menu of post `id` for its `file`:
    /// [`file_items`] first, then the post's own menu.
    fn open_file_menu(
        &mut self,
        id: SharedString,
        file: SharedString,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    );
    /// Reveals a burn-on-read post, which starts its countdown.
    fn reveal_post(&mut self, id: SharedString, cx: &mut Context<Self>);
    /// Asks to burn a burn-on-read post now: for the reader, or for
    /// everyone when `mine`.
    fn burn_post_now(&mut self, id: SharedString, mine: bool, cx: &mut Context<Self>);
    /// Opens a post the client can't draw in the browser.
    fn open_in_browser(&mut self, post: SharedString, cx: &mut Context<Self>);
    /// Opens the image viewer at a post's `index`th file image.
    fn open_post_image(
        &mut self,
        post: &Post,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    );
    /// Opens the image viewer at a linked image of a post.
    fn open_linked_post_image(
        &mut self,
        post: &Post,
        url: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    );
    /// Acknowledges a priority post, or takes the acknowledgement back.
    fn acknowledge_post(&mut self, post: SharedString, acknowledged: bool, cx: &mut Context<Self>);
    /// Runs an attachment button or menu choice.
    fn run_post_action(&mut self, choice: ActionChoice, cx: &mut Context<Self>);
    /// Shows a quoted post in its channel.
    fn jump_to_post(&mut self, channel: SharedString, post: SharedString, cx: &mut Context<Self>);
    /// Takes the link preview off the user's own post `post`.
    fn remove_link_preview(&mut self, post: SharedString, cx: &mut Context<Self>);
    /// Collapses or expands a post's link previews.
    fn collapse_post_previews(
        &mut self,
        post: SharedString,
        collapsed: bool,
        cx: &mut Context<Self>,
    );
    /// Leaves the inline editor without saving.
    fn cancel_post_edit(&mut self, window: &mut Window, cx: &mut Context<Self>);
    /// Saves the inline editor's text.
    fn save_post_edit(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>);
    /// Takes `file` off the post being edited; it goes when the edit is
    /// saved, as in Mattermost's edit box. A file the edit added is
    /// dropped and stops uploading.
    fn remove_edit_file(&mut self, file: SharedString, cx: &mut Context<Self>);
    /// Opens the edit history of the user's post `id`.
    fn open_edit_history(&mut self, id: SharedString, cx: &mut Context<Self>);
    /// Opens the file picker to add files to the post being edited.
    fn attach_edit_files(&mut self, window: &mut Window, cx: &mut Context<Self>);
    /// Uploads a file added to the edit box again after it failed.
    fn retry_edit_upload(&mut self, file: SharedString, cx: &mut Context<Self>);
}

/// The ids of the post's files an edit keeps, when it removed or added
/// any; None leaves the post's files alone.
pub(crate) fn kept_files(
    files: &[PostFile],
    removed: &[SharedString],
    adding: bool,
) -> Option<Vec<String>> {
    (adding || !removed.is_empty()).then(|| {
        files
            .iter()
            .filter(|file| !removed.contains(&file.id))
            .map(|file| file.id.to_string())
            .collect()
    })
}

/// How many of `files` an edit leaves on the post.
pub(crate) fn left_after(files: &[PostFile], removed: &[SharedString]) -> usize {
    files
        .iter()
        .filter(|file| !removed.contains(&file.id))
        .count()
}

/// A row's inline editor: its composer, the composer's height cap, the
/// files the edit has taken off the post so far and the ones it adds.
pub(crate) struct EditBox {
    pub composer: Entity<ComposerState>,
    /// The formatting row's text style menu over `composer`.
    pub heading: Entity<crate::ui::menu::MenuState>,
    pub cap: Pixels,
    pub removed: Vec<SharedString>,
    pub added: Vec<crate::attachments::Upload>,
}

/// What differs between rows, beyond the post itself.
pub(crate) struct RowParts<'a> {
    /// Offline: unsent posts wait to send.
    pub away: bool,
    pub highlight: MessageHighlight,
    /// Joins the previous post's header.
    pub continuation: bool,
    pub avatar: AnyElement,
    /// Replaces the author's plain name, as the channel's profile card does.
    pub author: Option<AnyElement>,
    /// The inline editor while the post is being edited.
    pub editor: Option<&'a EditBox>,
    /// Shown above the text, as the channel's "replying to" line.
    pub above_body: Option<AnyElement>,
    /// The attachment menus and whether link previews are collapsed;
    /// without them the post's cards are left out (search listings).
    pub embeds: Option<(&'a Menus, bool)>,
    /// Whether reactions can be added here: the chip row's add button.
    pub reactable: bool,
    /// The widest an inline image in the text shows. An inline image is
    /// measured once, not against the column, so a narrow pane gives less.
    pub image_width: f32,
    /// The author's time zone, for their clock in the time's tooltip
    /// (#1786); `None` for the user's own posts or an unknown zone.
    pub author_zone: Option<&'a str>,
    /// A send still in its [`SendGrace`]: drawn as sent.
    pub settling: bool,
}

/// How long a send shows as sent before it dims as pending: a server that
/// takes it sooner changes nothing on screen.
pub(crate) const SEND_GRACE_MS: i64 = 1_500;

/// Which of a pane's unsent posts still look sent. A send looks sent from
/// the moment Enter is pressed, as the official client's does; only one
/// the server hasn't taken within [`SEND_GRACE_MS`] dims and reads
/// "Sending…". A send waiting for the connection dims at once.
///
/// Posts are told apart by when they were made, which the composer's row,
/// sync's copy and the server's post share closely, rather than by id,
/// which changes on the way.
pub(crate) struct SendGrace {
    /// Unsent posts made at or before this time (ms) look pending.
    slow_through: i64,
    /// The post time the timer waits on, and the timer.
    waiting: Option<(i64, gpui_kit::Task<()>)>,
}

impl Default for SendGrace {
    /// Unsent posts from before the pane opened, such as a queue kept over a
    /// restart, look pending at once.
    fn default() -> Self {
        Self {
            slow_through: crate::channel::now_ms(),
            waiting: None,
        }
    }
}

impl SendGrace {
    /// The time through which unsent posts look pending, for [`settling`].
    pub(crate) fn slow_through(&self) -> i64 {
        self.slow_through
    }

    /// Times the next post still settling among `posts`; when its grace
    /// ends, `grace` finds this on the host, which draws again and calls
    /// `rewatch` to time the next one.
    pub(crate) fn watch<'a, V: 'static>(
        &mut self,
        posts: impl IntoIterator<Item = &'a Post>,
        cx: &mut Context<V>,
        grace: fn(&mut V) -> &mut SendGrace,
        rewatch: fn(&mut V, &mut Context<V>),
    ) {
        let next = posts
            .into_iter()
            .filter(|post| {
                post.status == PostStatus::Pending && post.created_ms > self.slow_through
            })
            .map(|post| post.created_ms)
            .min();
        let Some(at) = next else {
            self.waiting = None;
            return;
        };
        if self
            .waiting
            .as_ref()
            .is_some_and(|(waiting, _)| *waiting == at)
        {
            return;
        }
        let left = at + SEND_GRACE_MS - crate::channel::now_ms();
        let wait = std::time::Duration::from_millis(u64::try_from(left).unwrap_or(0));
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, |this, cx| {
                let grace = grace(this);
                grace.slow_through = grace.slow_through.max(at);
                grace.waiting = None;
                rewatch(this, cx);
                cx.notify();
            })
            .ok();
        });
        self.waiting = Some((at, task));
    }
}

/// Whether `post` is a send still in its grace, so drawn as sent:
/// `slow_through` is [`SendGrace::slow_through`], `away` that the
/// connection is down.
pub(crate) fn settling(post: &Post, away: bool, slow_through: i64) -> bool {
    post.status == PostStatus::Pending && !away && post.created_ms > slow_through
}

/// "Tuesday, November 3, 2026 at 09:05", with the author's own clock
/// after it when theirs reads differently (#1786).
fn sent_at(post: &Post, time: &str, author_zone: Option<&str>, cx: &App) -> SharedString {
    let theirs = author_zone
        .filter(|_| !post.mine && post.created_ms > 0)
        .and_then(|zone| {
            let at = jiff::Timestamp::from_millisecond(post.created_ms).ok()?;
            crate::profile::their_clock(
                zone,
                &crate::clock::zone(),
                at,
                crate::settings::ClockFormat::current(cx),
            )
        });
    match theirs {
        Some(theirs) => t!(
            "chan-sent-at-theirs",
            date = post.date.to_string(),
            time = time.to_string(),
            theirs = theirs,
            name = post.author.to_string()
        ),
        None => t!(
            "chan-sent-at",
            date = post.date.to_string(),
            time = time.to_string()
        ),
    }
}

fn element_id<H: PostHost>(id: &str, part: &str) -> gpui_kit::ElementId {
    gpui_kit::ElementId::Name(format!("{}.{id}.{part}", H::PREFIX).into())
}

/// Runs `f` on the host behind `view`, if it is still there.
fn with<H: PostHost>(view: &WeakEntity<H>, cx: &mut App, f: impl FnOnce(&mut H, &mut Context<H>)) {
    view.update(cx, f).ok();
}

/// The row for `post`: header, text or editor, cards, files, reactions and
/// the controls every pane shares. The caller adds its own padding, toolbar
/// and click handlers.
pub(crate) fn post_message<H: PostHost>(
    view: &WeakEntity<H>,
    post: &Post,
    parts: RowParts,
    cx: &App,
) -> Message {
    let theme = UiTheme::read(cx).clone();
    let id = post.id.clone();
    let away = parts.away;
    let status = if parts.settling {
        PostStatus::Sent
    } else {
        post.status
    };
    let time = post_time(post, status, away, cx);
    let held = post.status == PostStatus::Sent && crate::held_deletes::held(&id, cx);
    let waiting = post
        .mine
        .then(|| crate::nudges::due(&post.id, cx))
        .flatten();
    let tasks = matches!(post.kind, PostKind::Regular)
        .then(|| crate::channel::task_progress(&post.body))
        .flatten();
    let shown_time = crate::channel::shown_time(post, status, &time, cx);
    let row = Message::new(gpui_kit::ElementId::Name(
        format!("{}.{id}", H::PREFIX).into(),
    ))
    .author(post.author.clone())
    .when_some(
        parts.author.or_else(|| {
            // Where the host draws no name of its own (the thread pane and
            // listings), a bot, guest or out-of-office reply still carries
            // its tag.
            let status = author_status(H::PREFIX, post, cx);
            (post.tag.is_some() || status.is_some() || post.ai_generated.is_some()).then(|| {
                gpui_kit::div()
                    .flex()
                    .items_center()
                    .gap(theme.space(1.5))
                    .child(post.author.clone())
                    .children(status)
                    .children(post.tag.map(|tag| crate::profile::author_tag(tag, cx)))
                    .children(
                        post.ai_generated
                            .clone()
                            .map(|tip| crate::profile::ai_mark(tip, cx)),
                    )
                    .into_any_element()
            })
        }),
        |row, name| row.author_element(name),
    )
    .timestamp(shown_time.clone())
    .gutter_time(shown_time)
    .copy_prefix(copy_prefix(post, cx))
    .when(
        matches!(status, PostStatus::Sent | PostStatus::Ephemeral) && !post.date.is_empty(),
        |row| row.timestamp_tooltip(sent_at(post, &time, parts.author_zone, cx)),
    )
    // A queued post (#195), or one waiting for a reply, keeps its header so its
    // clock shows, as does a checklist for its count (#1733).
    .continuation(parts.continuation && !queued(post, away) && waiting.is_none() && tasks.is_none())
    .density(message_density(cx))
    .highlight(parts.highlight)
    // A faint tint on the user's own messages (#1645), under any other
    // highlight; continuation rows get it too, so a run reads as one block.
    .when(
        post.mine
            && parts.highlight == MessageHighlight::None
            && crate::settings::SettingsStore::try_global(cx)
                .is_some_and(|store| store.read(cx).get().tint_own),
        |row| row.bg(theme.colors.primary.opacity(0.05)),
    )
    .avatar(parts.avatar)
    .status(match status {
        // Dimmed while its delete waits (#1542).
        PostStatus::Sent if held => MessageStatus::Pending,
        PostStatus::Sent | PostStatus::Ephemeral => MessageStatus::Sent,
        PostStatus::Pending => MessageStatus::Pending,
        PostStatus::Failed => MessageStatus::Failed,
    })
    .on_retry({
        let (view, id) = (view.clone(), id.clone());
        move |_, _, cx| with(&view, cx, |this, cx| this.retry_post(id.clone(), cx))
    })
    .on_delete({
        let (view, id) = (view.clone(), id.clone());
        move |_, window, cx| {
            with(&view, cx, |this, cx| {
                this.discard_post(id.clone(), window, cx)
            })
        }
    })
    .reactions(
        post.reactions.iter().map(|reaction| {
            crate::emoji::reaction(&reaction.emoji, reaction.count, reaction.mine, cx)
        }),
    )
    .reaction_tooltip(reaction_tooltip(post.reactions.clone()))
    .on_reaction({
        let (view, id) = (view.clone(), id.clone());
        move |emoji, _, cx| {
            let emoji = emoji.clone();
            with(&view, cx, |this, cx| this.react_to(id.clone(), emoji, cx))
        }
    })
    .children(parts.above_body);
    // A hidden person's post folds to one line (#1490).
    let folded = (!post.mine && matches!(post.kind, PostKind::Regular) && parts.editor.is_none())
        .then(|| crate::hidden_users::folds(&post.author_id, &post.id, &post.body, cx))
        .flatten();
    if let Some(fold) = folded {
        return row.child(folded_body::<H>(&id, fold, cx));
    }
    let mut row = row.child(body(view, post, parts.editor, parts.image_width, cx));
    if queued(post, away) {
        // Queued: a clock marks "Will send when back online" (#195).
        row = row.header_child(queued_marker(&theme));
    }
    if let Some(label) = crate::priority::label(post.priority.as_ref(), cx) {
        row = row.header_child(label);
    }
    if let Some((done, total)) = tasks {
        row = row.header_child(crate::channel::task_marker(done, total, &theme));
    }
    for marker in post_markers(post, &theme) {
        row = row.header_child(marker);
    }
    if let Some(due_ms) = waiting {
        row = row.header_child(waiting_marker::<H>(&id, due_ms, &theme, cx));
    }
    if let Some(burn) = post.burn {
        let (burn_view, burn_id) = (view.clone(), id.clone());
        let mine = burn == crate::channel::Burn::Mine;
        if let Some(chip) = crate::burn::chip(
            element_id::<H>(&id, "burn-chip"),
            burn,
            crate::channel::now_ms(),
            move |_, cx| {
                with(&burn_view, cx, |this, cx| {
                    this.burn_post_now(burn_id.clone(), mine, cx)
                })
            },
            cx,
        ) {
            row = row.header_child(chip);
        }
    }
    if post.edited && !edited_in_text(post, cx) && parts.editor.is_none() {
        let (history, history_id) = (view.clone(), id.clone());
        let open_history = post.mine.then(|| {
            Rc::new(move |_: &mut Window, cx: &mut App| {
                with(&history, cx, |this, cx| {
                    this.open_edit_history(history_id.clone(), cx)
                })
            }) as crate::channel::OpenEditHistory
        });
        row = row.header_child(crate::channel::edited_hint(
            element_id::<H>(&id, "edited"),
            open_history,
            post.edited_since_read,
            undo_offered(post, cx).then(|| id.clone()),
            &theme,
        ));
    }
    let ack_view = view.clone();
    let ack_post = id.clone();
    row = row.children(crate::priority::ack_bar(
        &format!("{}.{id}", H::PREFIX),
        post.priority.as_ref(),
        post.status == PostStatus::Sent,
        Rc::new(move |acknowledged, _, cx| {
            with(&ack_view, cx, |this, cx| {
                this.acknowledge_post(ack_post.clone(), acknowledged, cx)
            })
        }),
        cx,
    ));
    let can_react = crate::priority::Features::read(cx).can_react_anew(post.reactions.len());
    if parts.reactable && !post.reactions.is_empty() && can_react {
        // The chip row gets an add button; posts without reactions use the
        // hover toolbar, so the transcript stays quiet.
        let (view, id) = (view.clone(), id.clone());
        row = row.on_add_reaction(move |event, _, cx| {
            let at = pointer(event);
            with(&view, cx, |this, cx| this.pick_reaction(id.clone(), at, cx))
        });
    }
    // A meeting link gets a Join button (#1706), opened the way a click
    // on the link opens it.
    if status == PostStatus::Sent
        && post.burn.is_none()
        && parts.editor.is_none()
        && let Some((provider, url)) = crate::meetings::in_message(&post.body)
    {
        let join_view = view.clone();
        row = row.child(
            gpui_kit::div().pt(theme.space(1.)).child(
                Button::new(element_id::<H>(&id, "join-meeting"))
                    .variant(ButtonVariant::Outline)
                    .size(ButtonSize::Sm)
                    .child(
                        gpui_kit::div()
                            .flex()
                            .items_center()
                            .gap(theme.space(1.5))
                            .child(
                                gpui_icons::lucide(LucideIcon::Video)
                                    .size(style::scaled(&theme, style::metrics::ICON_SMALL))
                                    .text_color(theme.colors.foreground),
                            )
                            .child(provider.join_label()),
                    )
                    .on_click(move |_, _, cx| {
                        let url = url.clone();
                        with(&join_view, cx, |this, cx| this.open_post_link(url, cx))
                    }),
            ),
        );
    }
    if let Some((menus, collapsed)) = parts.embeds.filter(|_| !post.embeds.is_empty()) {
        let shown = crate::embeds::shown_embeds(&post.embeds, cx);
        if !shown.is_empty() {
            row = row.child(embeds(view, post, &shown, menus, collapsed, cx));
        }
    }
    // While editing, the files are in the edit box, where they can go.
    if !post.files.is_empty() && parts.editor.is_none() {
        let (image_view, image_post) = (view.clone(), post.clone());
        let (file_view, download_view) = (view.clone(), view.clone());
        let (menu_view, menu_post) = (view.clone(), id.clone());
        let menu: Rc<crate::attachments::FileMenu> = Rc::new(move |file, at, window, cx| {
            with(&menu_view, cx, |this, cx| {
                this.open_file_menu(menu_post.clone(), file, at, window, cx)
            })
        });
        row = row.child(crate::attachments::post_files_with_menu(
            &format!("{}.{id}", H::PREFIX),
            &post.files,
            move |index, window, cx| {
                with(&image_view, cx, |this, cx| {
                    this.open_post_image(&image_post, index, window, cx)
                })
            },
            move |file, window, cx| {
                file_view
                    .update(cx, |this, cx| this.view_post_file(file, window, cx))
                    .ok();
            },
            Some(menu),
            H::PREVIEWS_FILES.then(|| {
                let view = download_view.clone();
                Rc::new(move |file: SharedString, _: &mut Window, cx: &mut App| {
                    with(&view, cx, |this, cx| this.save_post_file(file, cx))
                }) as Rc<crate::attachments::FileHandler>
            }),
            cx,
        ));
    }
    if held {
        row = row.child(deleting_bar::<H>(&id, &post.body, &theme));
    }
    row
}

/// "Deleting… Undo · Delete now" under a post whose delete waits (#1542).
fn deleting_bar<H: PostHost>(id: &SharedString, body: &str, theme: &UiTheme) -> AnyElement {
    // Spoken names say which message, as two may wait at once.
    let excerpt: String = {
        let line = body.lines().next().unwrap_or_default();
        let mut short: String = line.chars().take(40).collect();
        if line.chars().count() > 40 {
            short.push('…');
        }
        short
    };
    let button = |part: &str, label: SharedString, spoken: SharedString, now: bool| {
        let post = id.clone();
        Button::new(element_id::<H>(id, part))
            .variant(ButtonVariant::Link)
            .size(ButtonSize::Sm)
            .label(label)
            .aria_label(spoken)
            .on_click(move |_, _, cx| {
                // The row under it opens the thread on a click.
                cx.stop_propagation();
                if now {
                    crate::held_deletes::delete_now(&post, cx);
                } else {
                    crate::held_deletes::keep(&post, cx);
                }
            })
    };
    div()
        .flex()
        .items_center()
        .gap(theme.space(2.))
        .type_style(style::META, theme)
        .text_color(theme.colors.muted_foreground)
        .child(t!("chan-deleting"))
        .child(button(
            "deleting.undo",
            t!("chan-deleting-undo"),
            t!("chan-deleting-undo-label", text = excerpt.clone()),
            false,
        ))
        .child(button(
            "deleting.now",
            t!("chan-deleting-now"),
            t!("chan-deleting-now-label", text = excerpt.clone()),
            true,
        ))
        .into_any_element()
}

/// The inline editor for `post`: its text, its files and the ones being
/// added, each removable, and the emoji and attach buttons, as in
/// Mattermost's edit box.
fn edit_box<H: PostHost>(
    view: &WeakEntity<H>,
    post: &Post,
    editor: &EditBox,
    cx: &App,
) -> AnyElement {
    let theme = UiTheme::read(cx).clone();
    let features = crate::priority::Features::read(cx);
    let (cancel, save) = (view.clone(), view.clone());
    let prefix = format!("{}.edit", H::PREFIX);
    // Only a sent post's files can change: a waiting one is sent as queued.
    let sent = post.status == PostStatus::Sent;
    let mut files: Vec<Attachment> = post
        .files
        .iter()
        .filter(|file| !editor.removed.contains(&file.id))
        .map(|file| {
            let remove = view.clone();
            let file_id = file.id.clone();
            let mut chip = Attachment::new(
                gpui_kit::ElementId::Name(format!("{prefix}.file.{}", file.id).into()),
                file.name.clone(),
            )
            .meta(file.meta())
            .icon(crate::attachments::icon_for(&file.name))
            .status(AttachmentStatus::Ready);
            if sent {
                chip = chip.on_remove(move |_, _, cx| {
                    with(&remove, cx, |this, cx| {
                        this.remove_edit_file(file_id.clone(), cx)
                    })
                });
            }
            if let Some(image) = file.image() {
                chip = chip.image(image);
            }
            chip
        })
        .collect();
    files.extend(editor.added.iter().map(|upload| {
        let (remove, retry) = (view.clone(), view.clone());
        let (remove_id, retry_id) = (upload.id.clone(), upload.id.clone());
        upload.chip(
            &prefix,
            move |_, _, cx| {
                with(&remove, cx, |this, cx| {
                    this.remove_edit_file(remove_id.clone(), cx)
                })
            },
            move |_, _, cx| {
                with(&retry, cx, |this, cx| {
                    this.retry_edit_upload(retry_id.clone(), cx)
                })
            },
        )
    }));
    let attach = (sent && !features.no_attachments).then(|| {
        let attach = view.clone();
        Box::new(
            move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                with(&attach, cx, |this, cx| this.attach_edit_files(window, cx))
            },
        ) as crate::channel::EditAttach
    });
    let emoji = (!features.no_emoji_picker).then(|| {
        let (emoji, emoji_id) = (view.clone(), post.id.clone());
        edit_tool(
            &prefix,
            "emoji",
            t!("chan-emoji"),
            LucideIcon::FaceSlightlySmiling,
            move |event, _, cx| {
                let at = pointer(event);
                with(&emoji, cx, |this, cx| {
                    this.pick_edit_emoji(emoji_id.clone(), at, cx)
                })
            },
            &theme,
        )
    });
    post_editor(
        &prefix,
        editor,
        files,
        crate::channel::EditTools { attach, emoji },
        move |window, cx| with(&cancel, cx, |this, cx| this.cancel_post_edit(window, cx)),
        move |text, window, cx| with(&save, cx, |this, cx| this.save_post_edit(text, window, cx)),
        cx,
    )
    .into_any_element()
}

/// An alarm clock on the user's own message while "Remind me if no reply"
/// waits on it, its tip saying when (#1597).
fn waiting_marker<H: PostHost>(id: &str, due_ms: i64, theme: &UiTheme, cx: &App) -> AnyElement {
    let now = crate::clock::now();
    let tip = if due_ms <= now.timestamp().as_millisecond() {
        t!("nudge-marker-due")
    } else {
        let when =
            crate::scheduled::when_label(due_ms, &now, crate::settings::ClockFormat::current(cx));
        t!("nudge-marker-tip", when = when.to_string())
    };
    let muted = theme.colors.muted_foreground;
    style::tipped(
        element_id::<H>(id, "nudge-marker"),
        tip,
        div()
            .flex()
            .items_center()
            .gap(theme.space(1.))
            .type_style(style::META, theme)
            .text_color(muted)
            .child(
                gpui_icons::lucide(LucideIcon::AlarmClock)
                    .size(style::scaled(theme, style::metrics::ICON_TINY))
                    .text_color(muted),
            )
            .child(t!("nudge-marker")),
    )
    .into_any_element()
}

/// An icon button in the edit box's bar, with its tooltip.
fn edit_tool(
    prefix: &str,
    name: &str,
    label: SharedString,
    icon: LucideIcon,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
    theme: &UiTheme,
) -> AnyElement {
    style::tipped(
        gpui_kit::ElementId::Name(format!("{prefix}.{name}.tip").into()),
        label.clone(),
        Button::new(gpui_kit::ElementId::Name(format!("{prefix}.{name}").into()))
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::IconSm)
            .aria_label(label)
            .child(
                gpui_icons::lucide(icon)
                    .size(style::scaled(theme, style::metrics::ICON_SMALL))
                    .text_color(theme.colors.muted_foreground),
            )
            .on_click(on_click),
    )
    .into_any_element()
}

/// The post's text, its inline editor, or a card for a type the client
/// can't draw.
fn body<H: PostHost>(
    view: &WeakEntity<H>,
    post: &Post,
    editor: Option<&EditBox>,
    image_width: f32,
    cx: &App,
) -> AnyElement {
    let id = &post.id;
    if let Some(editor) = editor {
        return edit_box(view, post, editor, cx);
    }
    if let PostKind::Unsupported(_) = &post.kind {
        return unsupported_card(view, id, cx).into_any_element();
    }
    if post.burn == Some(crate::channel::Burn::Concealed) {
        let (view, reveal) = (view.clone(), id.clone());
        return crate::burn::concealed(
            element_id::<H>(id, "burn"),
            element_id::<H>(id, "reveal"),
            &post.author,
            crate::priority::Features::read(cx).burn_on_read,
            move |_, cx| with(&view, cx, |this, cx| this.reveal_post(reveal.clone(), cx)),
            cx,
        );
    }
    let link_view = view.clone();
    let (menu_view, menu_id) = (view.clone(), id.clone());
    let link_menu: crate::links::LinkMenu = std::sync::Arc::new(move |url, at, window, cx| {
        let url = url.clone();
        with(&menu_view, cx, |this, cx| {
            this.open_link_menu(menu_id.clone(), url, at, window, cx)
        })
    });
    crate::links::message_body(
        element_id::<H>(id, "body"),
        &post.body,
        &post.image_sizes,
        {
            let body = post.body.clone();
            move |url, window, cx| {
                let url = url.clone();
                match crate::link_check::mismatch(&body, &url) {
                    Some(mismatch) => {
                        link_view
                            .update(cx, |this, cx| this.confirm_link(url, mismatch, window, cx))
                            .ok();
                    }
                    None => with(&link_view, cx, |this, cx| this.open_post_link(url, cx)),
                }
            }
        },
        Some(link_menu),
        &post.own_mentions,
        edited_in_text(post, cx).then(|| {
            let history = view.clone();
            let history_id = id.clone();
            crate::links::EditedMark::new(post.mine.then(|| {
                let open: crate::links::OpenHistory = std::sync::Arc::new(move |_, cx| {
                    with(&history, cx, |this, cx| {
                        this.open_edit_history(history_id.clone(), cx)
                    })
                });
                open
            }))
            .since_read(post.edited_since_read)
            .undo(undo_offered(post, cx).then(|| id.clone()))
        }),
        &post.channel_mentions,
        image_width,
        cx,
    )
    .into_any_element()
}

/// A hidden person's post: a muted line and Show, which shows it for this
/// session.
fn folded_body<H: PostHost>(
    id: &SharedString,
    fold: crate::hidden_users::Fold,
    cx: &App,
) -> AnyElement {
    let theme = UiTheme::read(cx).clone();
    let post = id.clone();
    gpui_kit::div()
        .flex()
        .items_center()
        .gap(theme.space(2.))
        .type_style(style::META, &theme)
        .text_color(theme.colors.muted_foreground)
        .child(match fold {
            crate::hidden_users::Fold::Person => t!("hidden-post"),
            crate::hidden_users::Fold::Word => t!("hidden-post-word"),
            crate::hidden_users::Fold::Message => t!("hidden-post-message"),
        })
        .child(
            Button::new(element_id::<H>(id, "show-hidden"))
                .variant(ButtonVariant::Link)
                .size(ButtonSize::Sm)
                .label(t!("hidden-post-show"))
                .on_click(move |_, _, cx| match fold {
                    // A message the user hid comes back for good.
                    crate::hidden_users::Fold::Message => {
                        crate::hidden_users::hide_post(&post, false, cx)
                    }
                    _ => crate::hidden_users::show(&post, cx),
                }),
        )
        .into_any_element()
}

/// Whether Undo follows the Edited marker of the user's post, just edited.
fn undo_offered(post: &Post, cx: &App) -> bool {
    post.mine && crate::edit_undo::offered(&post.id, cx)
}

/// Whether an edited post says so after its words, as Mattermost does;
/// else (no words, or Markdown off) the header says it.
fn edited_in_text(post: &Post, cx: &App) -> bool {
    post.edited
        && !post.body.trim().is_empty()
        && !matches!(post.kind, PostKind::Unsupported(_))
        && crate::settings::SettingsStore::try_global(cx)
            .is_none_or(|store| store.read(cx).get().formatting)
}

/// A post type the client can't draw yet, with a way to see it on the web.
fn unsupported_card<H: PostHost>(
    view: &WeakEntity<H>,
    id: &SharedString,
    cx: &App,
) -> impl IntoElement + use<H> {
    let theme = UiTheme::read(cx).clone();
    let (view, open) = (view.clone(), id.clone());
    MessageEmbed::new(element_id::<H>(id, "unsupported"))
        .density(message_density(cx))
        .mt(theme.space(1.))
        .body(
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(theme.space(2.))
                .child(
                    div()
                        .text_color(theme.colors.muted_foreground)
                        .child(t!("chan-unsupported")),
                )
                .child(
                    Button::new(element_id::<H>(id, "open-in-browser"))
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Sm)
                        .label(t!("chan-open-in-browser"))
                        .on_click(move |_, _, cx| {
                            with(&view, cx, |this, cx| this.open_in_browser(open.clone(), cx))
                        }),
                ),
        )
}

/// The cards under a post: link previews, quoted posts and attachments,
/// with an attachment's buttons and menus.
fn embeds<H: PostHost>(
    view: &WeakEntity<H>,
    post: &Post,
    shown: &[crate::embeds::Embed],
    menus: &Menus,
    collapsed: bool,
    cx: &App,
) -> AnyElement {
    // The real id: a choice names its post by it.
    let id = post.id.clone();
    let (toggle_view, toggle_id) = (view.clone(), id.clone());
    let (image_view, image_post) = (view.clone(), post.clone());
    let jump_view = view.clone();
    let action_view = view.clone();
    let remove = (post.mine && post.status == crate::channel::PostStatus::Sent).then(|| {
        let (remove_view, remove_id) = (view.clone(), id.clone());
        Rc::new(move |_: &mut Window, cx: &mut App| {
            with(&remove_view, cx, |this, cx| {
                this.remove_link_preview(remove_id.clone(), cx)
            })
        }) as crate::embeds::RemoveHandler
    });
    crate::embeds::post_embeds(
        &id,
        shown,
        collapsed,
        Rc::new(move |collapsed, _, cx| {
            with(&toggle_view, cx, |this, cx| {
                this.collapse_post_previews(toggle_id.clone(), collapsed, cx)
            })
        }),
        Rc::new(move |url, window, cx| {
            with(&image_view, cx, |this, cx| {
                this.open_linked_post_image(&image_post, url, window, cx)
            })
        }),
        Rc::new(move |channel, post, _, cx| {
            let (channel, post) = (channel.clone(), post.clone());
            with(&jump_view, cx, |this, cx| {
                this.jump_to_post(channel, post, cx)
            })
        }),
        remove,
        (
            menus,
            Rc::new(move |choice, _, cx| {
                with(&action_view, cx, |this, cx| {
                    this.run_post_action(choice, cx)
                })
            }),
        ),
        cx,
    )
    .into_any_element()
}

/// The author's custom status emoji, which follows their name as in
/// Mattermost; resting on it shows the status text.
pub(crate) fn author_status(prefix: &str, post: &Post, cx: &App) -> Option<AnyElement> {
    let status = post.author_status.as_ref()?;
    let theme = UiTheme::read(cx);
    let tip = if status.text.is_empty() {
        SharedString::from(format!(":{}:", status.emoji))
    } else {
        status.text.clone()
    };
    Some(
        crate::style::tipped(
            SharedString::from(format!("{prefix}.{}.status", post.id)),
            tip,
            crate::custom_status::emoji(&status.emoji, crate::style::scaled(theme, 14.0), cx),
        )
        .into_any_element(),
    )
}

/// A post's hover toolbar: Dismiss for an ephemeral post; for a sent one
/// the quick reactions, the emoji picker and the pane's `extra` actions;
/// then More.
pub(crate) fn hover_actions<H: PostHost>(
    view: &WeakEntity<H>,
    post: &Post,
    extra: Vec<AnyElement>,
    cx: &App,
) -> AnyElement {
    let id = post.id.clone();
    let menu_open = view
        .upgrade()
        .is_some_and(|host| host.read(cx).post_menu_open(cx));
    let may_react = view.upgrade().is_none_or(|host| host.read(cx).may_react());
    let ephemeral = post.status == PostStatus::Ephemeral;
    // A post whose delete waits takes no new reactions, replies or edits:
    // its bar has the only actions (#1542).
    if crate::held_deletes::held(&id, cx) {
        return message_actions(cx).into_any_element();
    }
    let sent = post.status == PostStatus::Sent;
    let tipped = |part: &str, label: SharedString, icon: LucideIcon, cx: &App| {
        let button = message_action(element_id::<H>(&id, part), icon, label.clone(), cx);
        (element_id::<H>(&id, &format!("{part}.tip")), label, button)
    };
    let mut actions = message_actions(cx);
    if ephemeral {
        let (tip, label, button) = tipped("dismiss", t!("chan-dismiss"), LucideIcon::X, cx);
        let (view, dismiss) = (view.clone(), id.clone());
        actions = actions.child(style::tipped_when(
            !menu_open,
            tip,
            label,
            button.on_click(move |_, window, cx| {
                with(&view, cx, |this, cx| {
                    this.discard_post(dismiss.clone(), window, cx)
                })
            }),
        ));
    }
    if sent {
        let quick_view = view.clone();
        let quick_id = id.clone();
        let quick = quick_reaction_buttons(
            &id,
            move |emoji, cx| {
                with(&quick_view, cx, |this, cx| {
                    this.react_to(quick_id.clone(), emoji, cx)
                })
            },
            cx,
        );
        let (tip, label, button) = tipped(
            "react",
            t!("chan-add-reaction"),
            LucideIcon::FaceSlightlySmilingPlus,
            cx,
        );
        let (react_view, react_id) = (view.clone(), id.clone());
        let selector = format!("{}.{id}.react", H::PREFIX);
        let picker =
            may_react && crate::priority::Features::read(cx).can_react_anew(post.reactions.len());
        actions = actions
            // Quick reactions add emoji the post may not have yet.
            .when(picker, |actions| actions.children(quick))
            .when(picker, |actions| {
                actions.child(
                    style::tipped_when(
                        !menu_open,
                        tip,
                        label,
                        button.on_click(move |event, _, cx| {
                            let at = pointer(event);
                            with(&react_view, cx, |this, cx| {
                                this.pick_reaction(react_id.clone(), at, cx)
                            })
                        }),
                    )
                    .debug_selector(move || selector.clone()),
                )
            })
            .children(extra);
    }
    let (tip, label, button) = tipped("more", t!("chan-more-actions"), LucideIcon::Ellipsis, cx);
    let (more_view, more_post) = (view.clone(), Rc::new(post.clone()));
    actions
        .child(style::tipped_when(
            !menu_open,
            tip,
            label,
            button
                .opens_menu()
                .on_click(move |event: &gpui_kit::ClickEvent, window, cx| {
                    let at = event.position();
                    with(&more_view, cx, |this, cx| {
                        this.open_post_menu_at(&more_post, at, window, cx)
                    })
                }),
        ))
        .into_any_element()
}

/// A toolbar button that `extra` can hold: `label` as tooltip, unless the
/// post menu is open.
pub(crate) fn extra_action<H: PostHost>(
    view: &WeakEntity<H>,
    post: &SharedString,
    part: &str,
    icon: LucideIcon,
    label: SharedString,
    on_click: impl Fn(&mut H, &mut Window, &mut Context<H>) + 'static,
    cx: &App,
) -> AnyElement {
    let menu_open = view
        .upgrade()
        .is_some_and(|host| host.read(cx).post_menu_open(cx));
    let view = view.clone();
    style::tipped_when(
        !menu_open,
        element_id::<H>(post, &format!("{part}.tip")),
        label.clone(),
        message_action(element_id::<H>(post, part), icon, label, cx)
            .on_click(move |_, window, cx| with(&view, cx, |this, cx| on_click(this, window, cx))),
    )
    .into_any_element()
}

/// A link's own menu items (#757): open it, copy it, then a separator
/// before the post's menu. `matty:` links (mentions, channels, hashtags)
/// only open.
pub(crate) fn link_items<H: PostHost>(
    view: &WeakEntity<H>,
    url: &SharedString,
    post: &Post,
    cx: &App,
) -> Vec<MenuItem> {
    let open = {
        let (view, url) = (view.clone(), url.clone());
        MenuItem::new(
            gpui_kit::ElementId::Name(format!("{}.link.open", H::PREFIX).into()),
            t!("chan-open-link"),
        )
        .icon(LucideIcon::ExternalLink)
        .on_click(move |_, _, cx| {
            let url = url.clone();
            with(&view, cx, |this, cx| this.open_post_link(url, cx))
        })
    };
    let mut items = vec![open];
    let all = crate::channel::web_links(post, cx);
    if all.len() >= 2 {
        let view = view.clone();
        let count = all.len();
        items.push(
            MenuItem::new(
                gpui_kit::ElementId::Name(format!("{}.link.open-all", H::PREFIX).into()),
                t!("chan-open-all-links", count = count),
            )
            .icon(LucideIcon::ExternalLink)
            .on_click(move |_, _, cx| {
                for url in &all {
                    let url = url.clone();
                    with(&view, cx, |this, cx| this.open_post_link(url, cx));
                }
            }),
        );
    }
    if !url.starts_with("matty:") {
        let url = url.clone();
        items.push(
            MenuItem::new(
                gpui_kit::ElementId::Name(format!("{}.link.copy", H::PREFIX).into()),
                t!("chan-copy-link-address"),
            )
            .icon(LucideIcon::Link)
            .on_click(move |_, _, cx| {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(url.to_string()))
            }),
        );
    }
    if let Some(host) = previewed_site(url, post, cx) {
        items.push(
            MenuItem::new(
                gpui_kit::ElementId::Name(format!("{}.link.mute-previews", H::PREFIX).into()),
                t!("chan-mute-previews", host = host.clone()),
            )
            .icon(LucideIcon::EyeOff)
            .on_click(move |_, _, cx| {
                let Some(store) = crate::settings::SettingsStore::try_global(cx) else {
                    return;
                };
                store.update(cx, |store, cx| {
                    store.update(cx, |s| s.mute_previews(&host, true))
                });
            }),
        );
    }
    if let Some(host) = asked_site(url, post, cx) {
        items.push(
            MenuItem::new(
                gpui_kit::ElementId::Name(format!("{}.link.trust-images", H::PREFIX).into()),
                t!("chan-trust-images", host = host.clone()),
            )
            .icon(LucideIcon::ShieldCheck)
            .on_click(move |_, _, cx| {
                let Some(store) = crate::settings::SettingsStore::try_global(cx) else {
                    return;
                };
                store.update(cx, |store, cx| {
                    store.update(cx, |s| s.trust_images(&host, true))
                });
            }),
        );
    }
    items.push(MenuItem::separator());
    items
}

/// The site of `url` when `post` shows a picture from it still waiting
/// for a click under "Load remote images: Ask" (#1774), which the link's
/// menu offers to always load.
fn asked_site(url: &str, post: &Post, cx: &App) -> Option<String> {
    let host = crate::settings::preview_host(url)?;
    post.embeds
        .iter()
        .filter_map(|embed| match embed {
            crate::embeds::Embed::Link(link) => link.image.as_ref(),
            crate::embeds::Embed::Image(image) => Some(image),
            _ => None,
        })
        .any(|picture| {
            crate::remote_images::waiting(&picture.url, cx)
                && crate::settings::preview_host(&picture.url)
                    .is_some_and(|site| crate::settings::on_site(&site, &host))
        })
        .then_some(host)
}

/// The site of `url` when `post` shows a preview of a link to it (#1522),
/// which the link's menu offers to stop. Only a preview the post shows
/// counts, so a permalink or a link without a card never offers it.
fn previewed_site(url: &str, post: &Post, cx: &App) -> Option<String> {
    let host = crate::settings::preview_host(url)?;
    post.embeds
        .iter()
        .filter(|embed| !crate::embeds::preview_muted(embed, cx))
        .filter_map(|embed| match embed {
            crate::embeds::Embed::Link(link) => Some(&link.url),
            crate::embeds::Embed::Image(image) => Some(&image.url),
            _ => None,
        })
        .any(|shown| crate::settings::preview_host(shown).as_deref() == Some(host.as_str()))
        .then_some(host)
}

/// The files of `ids` not yet saved nor on their way, marked to download
/// without opening: Download all, for a message or a thread (#1823).
pub fn quiet_downloads(ids: &[SharedString], cx: &mut App) -> Vec<SharedString> {
    let waiting: Vec<SharedString> = ids
        .iter()
        .filter(|id| {
            !matches!(
                crate::attachments::Downloads::get(cx, id),
                Some(
                    crate::attachments::FileDownload::Downloading { .. }
                        | crate::attachments::FileDownload::Saved(_)
                )
            )
        })
        .cloned()
        .collect();
    for file in &waiting {
        crate::attachments::QuietDownloads::mark(cx, file.clone());
    }
    waiting
}

/// The first entries of a file's right-click menu: Download, Copy image
/// for a shown image, as the desktop app's image menu has, and Copy public
/// link where the server allows them.
pub(crate) fn file_items<H: PostHost>(
    view: &WeakEntity<H>,
    file: &SharedString,
    files: &[crate::attachments::PostFile],
    cx: &App,
) -> Vec<MenuItem> {
    let download = {
        let (view, file) = (view.clone(), file.clone());
        MenuItem::new(
            gpui_kit::ElementId::Name(format!("{}.file.download", H::PREFIX).into()),
            t!("chan-download"),
        )
        .icon(LucideIcon::Download)
        .on_click(move |_, _, cx| {
            let file = file.clone();
            with(&view, cx, |this, cx| this.open_post_file(file, cx))
        })
    };
    let mut items = vec![download];
    // Every file of the post at once, as the official media gallery's
    // Download all; ones already saved or on their way are left alone, so
    // nothing opens.
    if files.len() > 1 {
        let view = view.clone();
        let ids: Vec<SharedString> = files.iter().map(|file| file.id.clone()).collect();
        items.push(
            MenuItem::new(
                gpui_kit::ElementId::Name(format!("{}.file.download-all", H::PREFIX).into()),
                t!("chan-download-all", count = files.len()),
            )
            .icon(LucideIcon::Download)
            .on_click(move |_, _, cx| {
                let waiting = quiet_downloads(&ids, cx);
                with(&view, cx, |this, cx| {
                    for file in waiting {
                        this.open_post_file(file, cx);
                    }
                })
            }),
        );
    }
    let is_image = files
        .iter()
        .find(|shown| shown.id == *file)
        .is_some_and(|shown| {
            matches!(
                shown.preview,
                Some(crate::attachments::UploadSource::Image(_))
            )
        });
    if is_image {
        let (view, file) = (view.clone(), file.clone());
        items.push(
            MenuItem::new(
                gpui_kit::ElementId::Name(format!("{}.file.copy-image", H::PREFIX).into()),
                t!("chan-copy-image"),
            )
            .icon(LucideIcon::Image)
            .on_click(move |_, _, cx| {
                let file = file.clone();
                with(&view, cx, |this, cx| this.copy_post_image(file, cx))
            }),
        );
    }
    if crate::priority::Features::read(cx).public_links {
        let (view, file) = (view.clone(), file.clone());
        items.push(
            MenuItem::new(
                gpui_kit::ElementId::Name(format!("{}.file.public-link", H::PREFIX).into()),
                t!("chan-copy-public-link"),
            )
            .icon(LucideIcon::Link)
            .on_click(move |_, _, cx| {
                let file = file.clone();
                with(&view, cx, |this, cx| this.copy_post_file_link(file, cx))
            }),
        );
    }
    items.push(MenuItem::separator());
    items
}

/// Puts `image` on the clipboard as a PNG, which every platform's
/// clipboard and every app that pastes takes; another format is
/// converted first, off the main thread (a GIF gives its first frame).
/// `failed` runs when there is nothing to copy, such as an SVG, which
/// does not convert, so the window can say so.
pub(crate) fn copy_image(
    image: &std::sync::Arc<gpui_kit::Image>,
    failed: impl FnOnce(&mut App) + 'static,
    cx: &mut App,
) {
    // A shown picture is a handle without bytes (they wait in
    // decoded_images); the handle itself pastes as a 0 B file.
    let Some(image) = crate::decoded_images::bytes(image) else {
        tracing::warn!("copy image: its bytes have left the store");
        failed(cx);
        return;
    };
    if image.format == gpui_kit::ImageFormat::Png {
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_image(&image));
        return;
    }
    let png = cx
        .background_executor()
        .spawn(async move { png_bytes(&image.bytes) });
    cx.spawn(async move |cx| match png.await {
        Some(bytes) => cx.update(|cx| {
            let png = gpui_kit::Image::from_bytes(gpui_kit::ImageFormat::Png, bytes);
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_image(&png))
        }),
        None => {
            tracing::warn!("copy image: it could not be read");
            cx.update(failed);
        }
    })
    .detach();
}

/// `bytes`, an encoded picture, as a PNG.
fn png_bytes(bytes: &[u8]) -> Option<Vec<u8>> {
    let picture = image::load_from_memory(bytes).ok()?;
    let mut png = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

/// What one of [`LightboxMenu`]'s entries does.
pub(crate) type MenuAction = Rc<dyn Fn(&mut App)>;

/// What a right-click on a lightbox image offers, as its toolbar and the
/// file's own menu do: Copy image, then saving it, its public link, and
/// for a linked image its address and the page in the browser.
pub(crate) struct LightboxMenu {
    pub copy: Option<MenuAction>,
    pub download: Option<MenuAction>,
    pub public_link: Option<MenuAction>,
    pub address: Option<SharedString>,
}

impl LightboxMenu {
    pub(crate) fn items(self, prefix: &str) -> Vec<MenuItem> {
        let id = |part: &str| gpui_kit::ElementId::Name(format!("{prefix}.lightbox.{part}").into());
        let mut items = Vec::new();
        if let Some(copy) = self.copy {
            items.push(
                MenuItem::new(id("copy-image"), t!("chan-copy-image"))
                    .icon(LucideIcon::Image)
                    .on_click(move |_, _, cx| copy(cx)),
            );
        }
        if let Some(address) = self.address.clone() {
            items.push(
                MenuItem::new(id("copy-address"), t!("chan-copy-image-address"))
                    .icon(LucideIcon::Link)
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                            address.to_string(),
                        ))
                    }),
            );
        }
        if let Some(public_link) = self.public_link {
            items.push(
                MenuItem::new(id("public-link"), t!("chan-copy-public-link"))
                    .icon(LucideIcon::Link)
                    .on_click(move |_, _, cx| public_link(cx)),
            );
        }
        if let Some(download) = self.download {
            items.push(
                MenuItem::new(id("download"), t!("chan-download"))
                    .icon(LucideIcon::Download)
                    .on_click(move |_, _, cx| download(cx)),
            );
        }
        if let Some(address) = self.address {
            items.push(
                MenuItem::new(id("open"), t!("chan-open-in-browser"))
                    .icon(LucideIcon::ExternalLink)
                    .on_click(move |_, _, cx| cx.open_url(&address)),
            );
        }
        items
    }
}

/// Where a press `event` was, or `None` for a key press, which has no
/// pointer to open a picker beside.
pub(crate) fn pointer(event: &gpui_kit::ClickEvent) -> Option<Point<Pixels>> {
    (!event.is_keyboard()).then(|| event.position())
}

/// Whether the press `at` on post `id`'s reaction button is the press that
/// just closed its picker (`closed`): a press outside the picker closes it
/// before the button sees the click, so the button must not open it again.
pub(crate) fn closed_by_press(
    closed: Option<(SharedString, Point<Pixels>)>,
    id: &SharedString,
    at: Option<Point<Pixels>>,
) -> bool {
    let (Some((post, closed)), Some(at)) = (closed, at) else {
        return false;
    };
    let near = gpui_kit::px(4.);
    &post == id && (closed.x - at.x).abs() < near && (closed.y - at.y).abs() < near
}

/// A post's reaction picker, opened beside the button at `at` as in
/// Mattermost: below it in the top half of the window and above it in the
/// bottom half, toward the window's middle. A press outside it calls
/// `on_dismiss` with where the press was.
pub(crate) fn reaction_picker(
    picker: &Entity<crate::ui::emoji_picker::EmojiPickerState>,
    at: Point<Pixels>,
    on_dismiss: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    use gpui_kit::{Anchor, anchored, deferred, point, px};
    let viewport = window.viewport_size();
    let up = at.y > viewport.height / 2.;
    let left = at.x > viewport.width / 2.;
    // Clear of the button the pointer is on.
    let gap = px(18.);
    let corner = match (up, left) {
        (false, false) => Anchor::TopLeft,
        (false, true) => Anchor::TopRight,
        (true, false) => Anchor::BottomLeft,
        (true, true) => Anchor::BottomRight,
    };
    let position = point(at.x, if up { at.y - gap } else { at.y + gap });
    picker.update(cx, |picker, cx| picker.open(window, cx));
    let popup = crate::channel::emoji_popup(
        crate::ui::emoji_picker::EmojiPicker::new(picker).bordered(false),
        cx,
    );
    deferred(
        anchored()
            .position(position)
            .anchor(corner)
            .snap_to_window_with_margin(px(8.))
            .child(
                div()
                    .id("reaction-picker")
                    .occlude()
                    .on_mouse_down_out(move |event, window, cx| {
                        on_dismiss(event.position, window, cx)
                    })
                    .child(popup),
            ),
    )
    .with_priority(1)
    .into_any_element()
}

#[cfg(test)]
mod tests {
    /// Copy image puts a PNG on the clipboard whatever the picture was.
    #[gpui_kit::test]
    fn copy_image_puts_a_png_on_the_clipboard(cx: &mut gpui_kit::TestAppContext) {
        let mut jpeg = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(4, 3)
            .write_to(&mut jpeg, image::ImageFormat::Jpeg)
            .unwrap();
        let picture = std::sync::Arc::new(gpui_kit::Image::from_bytes(
            gpui_kit::ImageFormat::Jpeg,
            jpeg.into_inner(),
        ));
        let failed = std::rc::Rc::new(std::cell::Cell::new(false));
        let noted = failed.clone();
        cx.update(|cx| super::copy_image(&picture, move |_| noted.set(true), cx));
        cx.run_until_parked();
        assert!(!failed.get());
        let copied = cx.read_from_clipboard().expect("something was copied");
        let Some(gpui_kit::ClipboardEntry::Image(png)) = copied.entries().first() else {
            panic!("not an image: {copied:?}");
        };
        assert_eq!(png.format, gpui_kit::ImageFormat::Png);
        let decoded = image::load_from_memory(&png.bytes).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (4, 3));
    }

    /// A picture that won't convert to a PNG, such as an SVG original,
    /// copies nothing and says so.
    #[gpui_kit::test]
    fn a_picture_that_wont_convert_reports_the_failure(cx: &mut gpui_kit::TestAppContext) {
        let svg = std::sync::Arc::new(gpui_kit::Image::from_bytes(
            gpui_kit::ImageFormat::Svg,
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"/>"#.to_vec(),
        ));
        let failed = std::rc::Rc::new(std::cell::Cell::new(false));
        let noted = failed.clone();
        cx.update(|cx| super::copy_image(&svg, move |_| noted.set(true), cx));
        cx.run_until_parked();
        assert!(failed.get(), "the failure is reported");
        assert!(cx.read_from_clipboard().is_none(), "nothing was copied");
    }
}
