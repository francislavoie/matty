//! What the channel view and the thread pane share: both show posts over a
//! composer. [`Surface`] holds the state they have alike, [`PostHost`] what
//! they do alike, with the few hooks where the two differ, and
//! [`PostEvent`] what both ask the window to do. The post rows themselves
//! are [`crate::post_row`]'s.

use std::collections::HashMap;
use std::ops::DerefMut;
use std::sync::Arc;

use gpui_icons::LucideIcon;
use gpui_kit::base::h_flex;
use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, ClipboardEntry, ClipboardItem, Context, Div,
    DraggedText, Entity, EventEmitter, ExternalPaths, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement, KeyContext, Keystroke, MouseButton, MouseDownEvent,
    ParentElement as _, Pixels, Point, SharedString, Stateful, StatefulInteractiveElement as _,
    Styled as _, Subscription, Task, WeakEntity, Window, div, prelude::FluentBuilder as _, px,
};

use crate::actions;
use crate::attachments::{AttachmentStatus, PostFile, SendGate, Upload, UploadSource, UploadTray};
use crate::channel::{
    self, Post, PostKind, PostReaction, PostStatus, QuoteCopy, RemindAt, composer_box,
    edit_composer, format_bar, jump_date::JumpDateDialog, links_dialog, tick_tasks,
    waiting_to_send,
};
use crate::composer_draft::{DraftBook, DraftKey, DraftSave};
use crate::confirm::Confirm;
use crate::embeds::Embed;
use crate::fields::TextEntity as _;
use crate::file_rename::{FileMoved, FileRename, FileRenamed};
use crate::gifs::{ComposerGifs, ComposerGifsEvent};
use crate::later::Later as _;
use crate::pdf_viewer::{self, PdfViewer, PdfViewerEvent};
use crate::post_menu::{self, Act};
use crate::post_row;
use crate::profile::{ProfileAction, ProfileActions, UserProfile, profile_card};
use crate::saved_replies;
use crate::scheduled::{ScheduleDialog, ScheduleDialogEvent};
use crate::settings::{ClockFormat, SettingsChanged, SettingsStore};
use crate::sidebar::ChannelRow;
use crate::slash::{Change, Line, Local, Place, Request};
use crate::style::{self, TypeStyleExt as _, ghost_sm, glyph, id, metrics, outline, outline_sm};
use crate::t;
use crate::ui::{
    attachment::Attachment,
    button::{Button, ButtonSize, ButtonVariant},
    composer::{ComposerEvent, ComposerState, ComposerSuggestion},
    dialog::{Dialog, DialogHandle, dialog, dialog_popup},
    emoji_picker::{EmojiPickerEvent, EmojiPickerState},
    lightbox::{LightboxImage, LightboxState, lightbox},
    menu::{MenuItem, MenuState},
    message_list::{MessageList, MessageListState},
    popover::hover_popover,
    spinner::Spinner,
    theme::UiTheme,
};

/// A fixed set of choices, each with the `id` a menu or setting keeps it
/// by and the `label` people read: the enum, and `ALL` of it in order.
macro_rules! choices {
    ($(#[$meta:meta])* $vis:vis enum $name:ident {
        $($(#[$doc:meta])* $choice:ident = $id:literal, $label:expr;)+
    }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        $vis enum $name {
            $($(#[$doc])* $choice,)+
        }

        impl $name {
            $vis const ALL: [Self; [$($id),+].len()] = [$(Self::$choice),+];

            $vis fn id(self) -> &'static str {
                match self {
                    $(Self::$choice => $id,)+
                }
            }

            // Not every set is looked up by id.
            #[allow(dead_code)]
            $vis fn of_id(id: &str) -> Option<Self> {
                Self::ALL.into_iter().find(|choice| choice.id() == id)
            }

            $vis fn label(self) -> SharedString {
                match self {
                    $(Self::$choice => $label,)+
                }
            }
        }
    };
}
pub(crate) use choices;

/// What a click that sends `event` to the window does.
pub(crate) fn sends<V, E>(
    event: E,
    cx: &Context<V>,
) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static + use<V, E>
where
    V: EventEmitter<E>,
    E: Clone + 'static,
{
    let view = cx.weak_entity();
    move |_, _, cx| {
        view.update(cx, |_, cx| cx.emit(event.clone())).ok();
    }
}

/// The smallest text button without a frame.
pub(crate) fn ghost_xs(
    id: impl Into<gpui_kit::ElementId>,
    label: impl Into<SharedString>,
) -> Button {
    Button::new(id)
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Xs)
        .label(label)
}

/// What the channel view and the thread pane both ask the window to do;
/// each sends it inside its own event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PostEvent {
    /// Offline, the user asked for this action (as sync names it), which
    /// needs the server; nothing changed, and the window says so (#163).
    Offline(&'static str),
    /// The user typed `@` and this much of a name; sync asks the server who
    /// matches and `set_suggested` takes the answer.
    SuggestPeople(SharedString),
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
    /// the channel or thread, or on sending; sync stores it (#114).
    SaveDraft(crate::composer_draft::DraftSave),
    /// The user removed a file from the tray before sending.
    CancelUpload(SharedString),
    /// The user asked to upload a failed file again.
    RetryUpload(SharedString),
    /// The user clicked a file on a post; sync opens or downloads it.
    OpenFile(SharedString),
    /// Download on a file card whose click previews the file: sync saves
    /// it to the download folder without opening it.
    SaveFile(SharedString),
    /// The PDF viewer opened on this file; the window fetches its bytes
    /// and hands them back through `set_pdf`.
    ViewPdf(SharedString),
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
    /// A short notice for the window to show, such as "nothing to jump to".
    Notice(SharedString),
    /// U on a selected post: unread from this post on (PLAN §4.2); sync
    /// tells the server.
    MarkUnread(SharedString),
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
    /// "View edit history" on one of the user's edited posts (#963).
    OpenEditHistory(SharedString),
    /// The user clicked a link or an entity chip in a message (#103).
    OpenLink(SharedString),
    /// The user chose something an App added (#226).
    App(crate::apps::AppAsk),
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
    /// The user wants to forward `post` to another channel (#213).
    Forward(SharedString),
    /// The user wants to move `post`'s thread to another channel, as
    /// licensed servers allow.
    MoveThread(SharedString),
    /// The user wants their own message moved to another channel where the
    /// server can't move threads (#1794): posted there, then deleted here.
    MoveMine(SharedString),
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
}

impl PostEvent {
    fn upload(upload: Upload) -> Self {
        Self::Upload {
            id: upload.id,
            name: upload.name,
            source: upload.source,
        }
    }
}

/// A post open in its in-place editor: its own composer sits where the body
/// was (PLAN §4.3 edit).
pub(crate) struct Editing {
    pub(crate) post: SharedString,
    /// The post's text as the edit began.
    body: SharedString,
    pub(crate) composer: Entity<ComposerState>,
    pub(crate) heading: Entity<MenuState>,
    /// Files taken off the post, which go when the edit is saved.
    pub(crate) removed: Vec<SharedString>,
    /// Files added to the post, uploading until the edit is saved.
    pub(crate) added: UploadTray,
    _subscription: Subscription,
}

/// Edits left for another message or place before they were saved, by post
/// id: the post's text as the edit began, and what was typed. Editing the
/// post again goes on from there; held in memory, so a restart lets them
/// go.
#[derive(Default)]
struct LeftEdits(HashMap<SharedString, (SharedString, SharedString)>);

impl gpui_kit::Global for LeftEdits {}

/// What is behind an image in the lightbox, for its actions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LightboxItem {
    /// A file on the post, by id.
    File(SharedString),
    /// An image the message links to, by URL.
    Link(SharedString),
    /// A file in the composer's tray, by its upload's id.
    Upload(SharedString),
}

/// The state the channel view and the thread pane have alike; both deref to
/// it.
pub struct Surface {
    /// Its part in the window's chrome (`crate::chrome`).
    pub(crate) chrome: crate::chrome::PaneChrome,
    /// The current user's display name, for optimistic rows.
    pub(crate) me: SharedString,
    /// The connection is down: sends wait, and their rows say so (#195).
    pub(crate) away: bool,
    /// The banner says the user is offline: actions that need the server
    /// are refused before anything changes here (#163).
    pub(crate) offline: bool,
    pub(crate) list: Entity<MessageListState>,
    /// Focus of the posts while a row is keyboard-selected.
    pub(crate) list_focus: FocusHandle,
    /// The row chosen with the keyboard (PLAN §4.2); single keys act on it.
    pub(crate) selection: Option<usize>,
    /// The selection before a post's menu opened on its row and selected
    /// it, given back when the menu closes.
    pub(crate) selection_before_menu: Option<Option<usize>>,
    /// The part of the selected row that shows, as last painted.
    pub(crate) selected_at: Bounds<Pixels>,
    /// "Select messages" (#1499): the posts picked to copy or quote
    /// together, while the user is picking.
    pub(crate) picking: Option<Vec<SharedString>>,
    /// The post jumped to from a listing, a link or a notification, tinted
    /// until the timer below clears it (#141).
    pub(crate) permalink: Option<SharedString>,
    pub(crate) _permalink_task: Option<Task<()>>,
    /// Find's bar, while open (#1498).
    pub(crate) find: Option<crate::find_bar::FindBar>,
    /// One menu for every post: its items are set when it opens.
    pub(crate) menu: Entity<MenuState>,
    /// The text selected when a post's menu opened, for its Quote: the
    /// click on the menu item clears the window's selection first.
    pub(crate) menu_selection: String,
    /// Where the link under the pointer goes, over the line under the
    /// composer.
    pub(crate) link_status: Entity<crate::link_status::LinkStatus>,
    /// Asks before a link whose text names another site opens (#1644).
    pub(crate) link_check: crate::link_check::LinkCheck,
    /// The links in the posts shown (#1621).
    pub(crate) links_dialog: Entity<links_dialog::LinksDialog>,
    /// Redraws revealed burn-on-read posts' countdowns.
    pub(crate) burn_ticker: crate::burn::Ticker,
    /// Part of every profile card's id: bumping it after a card's action
    /// closes the card, since a new id starts closed.
    pub(crate) profile_cards: usize,

    pub(crate) composer: Entity<ComposerState>,
    /// The formatting row's text style menu over `composer`.
    pub(crate) heading_menu: Entity<MenuState>,
    /// `style::composer_cap` as of the last render.
    pub(crate) composer_cap: Pixels,
    /// Characters in the composer, for the Send button and the counter.
    pub(crate) draft_len: usize,
    /// The message shows as it will post, above the composer (#219).
    pub(crate) previewing: bool,
    /// Whose draft the composer holds, and what was saved of it.
    pub(crate) draft: crate::composer_draft::ComposerDraft,
    pub(crate) _draft_task: Option<Task<()>>,
    /// The preview above the composer (#188): the draft's first link and
    /// its card once the server has read it; links the user removed from
    /// this draft stay removed.
    pub(crate) link: crate::draft_link::DraftLink,
    pub(crate) _link_task: Option<Task<()>>,
    /// Files waiting in the composer tray, and a send waiting on them.
    pub(crate) tray: UploadTray,
    /// Renames a tray file (#1497).
    pub(crate) file_rename: Entity<FileRename>,
    pub(crate) reply_editor: Entity<crate::saved_replies::ReplyEditor>,
    /// What the server said about typed `@` names.
    pub(crate) people: channel::PeopleAsk,
    /// The sidebar's channels, for `~` autocomplete.
    pub(crate) directory: Arc<[ChannelRow]>,
    /// Slash commands typed in the composer (#210).
    pub(crate) slash: crate::slash::Slash,
    /// Where Ctrl+Up has got to in the sent messages (#1023).
    pub(crate) sent: crate::composer_history::Browse,
    /// Picks a custom time for "Schedule message" (#220).
    pub(crate) schedule_dialog: Entity<ScheduleDialog>,

    /// Numbers the optimistic rows until sync assigns ids.
    pub(crate) pending_seq: usize,
    /// Which of the user's sends still look sent while on their way.
    pub(crate) send_grace: post_row::SendGrace,
    /// "Send and remind me if no reply" (#1601): when the reminder comes
    /// due (ms), for the next send; taken by it, kept through its checks,
    /// and given to the message that goes.
    pub(crate) remind_next: Option<i64>,
    pub(crate) remind_send: Option<i64>,
    /// The message a question below holds until its answer, or the time it
    /// was to be scheduled for.
    pub(crate) held_send: Option<SharedString>,
    pub(crate) held_schedule: Option<i64>,
    /// The weeks running the message being scheduled posts (#1784).
    pub(crate) schedule_weeks: u8,
    /// "Send to this channel?" (#1669), for a channel the user asked to
    /// confirm each message in.
    send_guard: DialogHandle,
    /// Asks before a message that looks like it holds a secret goes
    /// (#1504).
    secret_check: DialogHandle,
    /// Asks before a message that mentions an attachment goes without one
    /// (#1492).
    no_attachment: DialogHandle,
    /// Asks before the same message goes twice in a row (#1537).
    duplicate: DialogHandle,

    /// The post whose body is a composer right now.
    pub(crate) editing: Option<Editing>,
    /// The delete dialog, and the post it asks about.
    pub(crate) delete: DialogHandle,
    pub(crate) deleting: Option<SharedString>,
    /// "View source": the dialog, and the text it shows.
    source: DialogHandle,
    source_body: Option<SharedString>,
    /// The source dialog shows the tables and code wide (#1664).
    source_wide: bool,
    /// "Tick tasks" on the user's own checklist (#1734).
    pub(crate) ticks: tick_tasks::Ticks,
    /// Picks the time for "Remind me → Custom…" (#1021), and the post it
    /// is for.
    pub(crate) remind_dialog: Entity<ScheduleDialog>,
    remind_post: Option<SharedString>,

    /// The full emoji picker, in a popover on the composer's emoji button.
    pub(crate) picker: Entity<EmojiPickerState>,
    /// The picker's GIFs tab, when the server offers GIFs (#958).
    pub(crate) gifs: Entity<ComposerGifs>,
    /// "Share a link to a private message?" (#2035) and the place the link
    /// leads to.
    private_link_check: DialogHandle,
    private_link: Option<SharedString>,
    /// Asks "Did you mean @…?" before a mention that names nobody here
    /// but nearly names a member goes (#1853), holding the message in
    /// `held_send` and the handle typed and meant in `mistyped`.
    mistyped_check: DialogHandle,
    mistyped: Option<(String, String)>,
    /// The channel and thread whose [`channel::MemberNames`] were asked
    /// for as a mention was typed, so they are asked once.
    pub(crate) members_asked: Option<(SharedString, SharedString)>,
    /// Everyone the server named for a typed `@` here, by lowercase
    /// username, so the draft's reach names only real people (#1531).
    pub(crate) known_people: HashMap<String, SharedString>,
    pub(crate) picker_open: bool,
    /// The picker is open for the edit box, not to react.
    pub(crate) picker_edits: bool,
    /// Where a post's reaction picker opened, beside the button that asked;
    /// `None` opens it at the composer's emoji button.
    pub(crate) picker_at: Option<Point<Pixels>>,
    /// The post and press that last closed the reaction picker from outside.
    picker_closed_by: Option<(SharedString, Point<Pixels>)>,
    /// The post a pick reacts to; `None` inserts into the composer.
    pub(crate) picker_target: Option<SharedString>,

    /// The image viewer over the clicked post's images.
    pub(crate) lightbox: Entity<LightboxState>,
    _tray_preview: Option<Subscription>,
    pub(crate) lightbox_handle: DialogHandle,
    /// What is behind each of the lightbox's images, for its actions.
    pub(crate) lightbox_items: Vec<LightboxItem>,
    /// The file in the lightbox whose original was last asked for.
    original_asked: Option<SharedString>,
    /// The PDF open in place of the lightbox's images.
    pub(crate) pdf: Option<(Entity<PdfViewer>, Subscription)>,
    pub(crate) _subscriptions: Vec<Subscription>,
}

impl Surface {
    /// What the editor of `post` draws, while it is being edited.
    pub(crate) fn edit_box(
        &self,
        post: &str,
        date: &Entity<JumpDateDialog>,
    ) -> Option<crate::post_row::EditBox> {
        let editing = self.editing.as_ref().filter(|edit| edit.post == post)?;
        Some(crate::post_row::EditBox {
            composer: editing.composer.clone(),
            heading: editing.heading.clone(),
            date: date.clone(),
            cap: self.composer_cap,
            removed: editing.removed.clone(),
            added: editing.added.uploads().to_vec(),
        })
    }

    /// The state for a view that shows `list`, with a composer up to
    /// `rows` tall, wired to that view.
    pub(crate) fn new<H: PostHost>(
        me: SharedString,
        list: Entity<MessageListState>,
        rows: usize,
        schedule_dialog: Entity<ScheduleDialog>,
        window: &mut Window,
        cx: &mut Context<H>,
    ) -> Self {
        // A copy of a whole message looks its post up here.
        channel::register_copy_host(H::shown_post, cx);
        let composer = Self::composer(rows, window, cx);
        let menu = cx.new(|cx| MenuState::new([], cx).compact().consume_dismissing_press());
        let picker = cx.new(|cx| crate::emoji::new_picker(window, cx));
        let gifs = cx.new(|cx| ComposerGifs::new(window, cx));
        let file_rename = cx.new(|cx| FileRename::new(window, cx));
        let links_dialog = cx.new(|cx| links_dialog::LinksDialog::new(window, cx));
        let remind_dialog = cx.new(|cx| ScheduleDialog::new(window, cx).for_reminder());
        let composer_input = composer.read(cx).input().clone();
        // A call's post is a card of who is in it.
        crate::calls::follow(cx, |this: &mut H, cx| {
            if this.posts().any(|post| post.call.is_some()) {
                this.remeasure(cx);
            }
        });
        let subscriptions = vec![
            // Hiding someone, or showing one of their posts, changes rows'
            // heights (#1490).
            cx.observe_global::<crate::hidden_users::HiddenUsers>(H::remeasure),
            // Undo after a just-edited message's Edited marker comes and goes.
            cx.observe_global::<crate::edit_undo::EditUndo>(H::remeasure),
            cx.subscribe(
                &SettingsStore::global(cx),
                |this: &mut H, store, _: &SettingsChanged, cx| {
                    let send_on = store.read(cx).get().send_on;
                    channel::follow_send_key(&this.composer, send_on, cx);
                    // Display density changes every row's height.
                    this.remeasure(cx);
                },
            ),
            // A post keeps the selection its menu gave it only while the
            // menu shows, as the web app highlights a post while its menu
            // is open.
            cx.observe(&menu, |this: &mut H, menu, cx| {
                if !menu.read(cx).is_open()
                    && let Some(before) = this.selection_before_menu.take()
                {
                    this.selection = before;
                    this.notify_posts(cx);
                }
            }),
            cx.subscribe(
                &links_dialog,
                |this: &mut H, _, event: &links_dialog::LinksEvent, cx| match event {
                    links_dialog::LinksEvent::Open(url) => this.open_post_link(url.clone(), cx),
                    links_dialog::LinksEvent::Jump(post) => this.jump_to_shown(post.clone(), cx),
                },
            ),
            // Typed or set (a draft, a send, a cleared command): the slash
            // command line's suggestions follow the text.
            cx.observe(&composer_input, |this: &mut H, input, cx| {
                let text = input.read(cx).value().to_string();
                this.slash_line(&text, cx);
            }),
            cx.subscribe_in(&composer, window, Self::composer_event::<H>),
            cx.subscribe_in(
                &picker,
                window,
                |this: &mut H, _, event: &EmojiPickerEvent, window, cx| match event {
                    EmojiPickerEvent::Pick(name) => this.pick_emoji(name.clone(), window, cx),
                    EmojiPickerEvent::Cancel => this.close_picker(window, cx),
                    EmojiPickerEvent::SkinTone(tone) => crate::emoji::save_skin_tone(*tone, cx),
                },
            ),
            cx.subscribe_in(
                &gifs,
                window,
                |this: &mut H, _, event: &ComposerGifsEvent, window, cx| match event {
                    ComposerGifsEvent::Pick(markdown) => {
                        this.composer.update(cx, |composer, cx| {
                            composer.insert(format!("{markdown} "), window, cx);
                        });
                        this.close_picker(window, cx);
                    }
                    ComposerGifsEvent::Cancel => this.close_picker(window, cx),
                },
            ),
            cx.subscribe(&file_rename, |this: &mut H, _, renamed, cx| {
                this.rename_upload(renamed, cx)
            }),
            cx.subscribe(&file_rename, |this: &mut H, _, moved, cx| {
                this.move_upload(moved, cx)
            }),
            cx.subscribe_in(
                &schedule_dialog,
                window,
                |this: &mut H, _, event: &ScheduleDialogEvent, window, cx| {
                    let ScheduleDialogEvent::Confirm { at, weeks, .. } = event;
                    this.schedule_weekly(*at, *weeks, window, cx);
                },
            ),
            cx.subscribe(
                &remind_dialog,
                |this: &mut H, _, event: &ScheduleDialogEvent, cx| {
                    let ScheduleDialogEvent::Confirm { at, .. } = event;
                    if let Some(post) = this.remind_post.take() {
                        let at = RemindAt::At(at / 1000);
                        cx.emit(PostEvent::Remind { post, at }.into());
                    }
                },
            ),
        ];
        let connection = crate::preview::connection();
        Self {
            chrome: Default::default(),
            me,
            away: connection != crate::main_window::ConnectionState::Online,
            offline: connection == crate::main_window::ConnectionState::Offline,
            list,
            list_focus: cx.focus_handle(),
            selection: None,
            selection_before_menu: None,
            selected_at: Default::default(),
            picking: None,
            permalink: None,
            _permalink_task: None,
            find: None,
            menu,
            menu_selection: String::new(),
            link_status: cx.new(|cx| crate::link_status::LinkStatus::new(window, cx)),
            link_check: Default::default(),
            links_dialog,
            burn_ticker: Default::default(),
            profile_cards: 0,
            heading_menu: format_bar::heading_menu(&composer, cx),
            composer,
            composer_cap: px(320.),
            draft_len: 0,
            previewing: false,
            draft: Default::default(),
            _draft_task: None,
            link: Default::default(),
            _link_task: None,
            tray: UploadTray::new(H::UPLOADS),
            file_rename,
            reply_editor: cx.new(|cx| crate::saved_replies::ReplyEditor::new(window, cx)),
            people: Default::default(),
            directory: Arc::default(),
            slash: Default::default(),
            sent: Default::default(),
            schedule_dialog,
            pending_seq: 0,
            send_grace: Default::default(),
            remind_next: None,
            remind_send: None,
            held_send: None,
            held_schedule: None,
            schedule_weeks: 1,
            send_guard: DialogHandle::new(false),
            secret_check: DialogHandle::new(false),
            no_attachment: DialogHandle::new(false),
            duplicate: DialogHandle::new(false),
            private_link_check: DialogHandle::new(false),
            private_link: None,
            mistyped_check: DialogHandle::new(false),
            mistyped: None,
            members_asked: None,
            known_people: HashMap::new(),
            editing: None,
            delete: DialogHandle::new(false),
            deleting: None,
            source: DialogHandle::new(false),
            source_body: None,
            source_wide: false,
            ticks: Default::default(),
            remind_dialog,
            remind_post: None,
            picker,
            gifs,
            picker_open: false,
            picker_edits: false,
            picker_at: None,
            picker_closed_by: None,
            picker_target: None,
            lightbox: Self::lightbox(cx),
            _tray_preview: None,
            lightbox_handle: DialogHandle::new(false),
            lightbox_items: Vec::new(),
            original_asked: None,
            pdf: None,
            _subscriptions: subscriptions,
        }
    }

    fn composer<H: PostHost>(
        rows: usize,
        window: &mut Window,
        cx: &mut Context<H>,
    ) -> Entity<ComposerState> {
        let send_on = crate::settings::get(cx).send_on;
        let view = cx.weak_entity();
        let composer = cx.new(|cx| {
            let mut state = ComposerState::new(rows, window, cx);
            state.set_triggers(['@', '~', ':', '/'], cx);
            state.set_submit_on_enter(send_on.submits_on_enter(""));
            let input = state.input().clone();
            let keys = view.clone();
            state.set_on_key(move |keystroke, window, cx| {
                if let Some(composer) = keys.upgrade().map(|view| view.read(cx).composer.clone())
                    && (format_bar::indent_key(&composer, &input, keystroke, window, cx)
                        || format_bar::wrap_typed_mark(&composer, &input, keystroke, window, cx)
                        || channel::apply_format(&composer, keystroke, window, cx))
                {
                    return true;
                }
                keys.update(cx, |this, cx| this.composer_key(keystroke, window, cx))
                    .unwrap_or(false)
            });
            // Images and files on the clipboard go to the tray, a web
            // address over selected text links it; text pastes as usual.
            let paste = view.clone();
            state.set_on_paste(move |item, window, cx| {
                if let Some(composer) = paste.upgrade().map(|view| view.read(cx).composer.clone())
                    && format_bar::paste_text(&composer, item, window, cx)
                {
                    return true;
                }
                let sources: Vec<UploadSource> = item
                    .entries()
                    .iter()
                    .flat_map(|entry| match entry {
                        // In a browser the page's own listener takes pasted
                        // files, pictures too, with their names
                        // (`web_files`).
                        ClipboardEntry::Image(_) if cfg!(target_family = "wasm") => vec![],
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
                paste
                    .update(cx, |this, cx| this.add_sources(sources, cx))
                    .is_ok()
            });
            // People get their avatar, emoji their glyph; channels keep the
            // suggestion's icon.
            state.set_suggestion_leading(channel::suggestion_leading(suggested_id(view)));
            state
        });
        crate::updater::watch_composer(&composer, cx);
        format_bar::drop_as_paste(&composer, cx);
        #[cfg(not(target_family = "wasm"))]
        crate::spelling::check(&composer, cx);
        composer
    }

    fn composer_event<H: PostHost>(
        this: &mut H,
        composer: &Entity<ComposerState>,
        event: &ComposerEvent,
        window: &mut Window,
        cx: &mut Context<H>,
    ) {
        match event {
            ComposerEvent::Change => {
                let send_on = crate::settings::get(cx).send_on;
                channel::follow_send_key(composer, send_on, cx);
                let text = composer.read(cx).value(cx);
                this.composer_changed(&text, cx);
            }
            ComposerEvent::Submit(text) => this.send(text.clone(), window, cx),
            ComposerEvent::Autocomplete {
                trigger: '/',
                query,
            } => this.slash_typing(query, cx),
            ComposerEvent::AutocompleteClosed => this.slash.closed(),
            ComposerEvent::Autocomplete { trigger, query } => {
                this.slash.closed();
                if let Some(term) = this.people.ask(*trigger, query) {
                    cx.emit(PostEvent::SuggestPeople(term.into()).into());
                }
                this.completing(*trigger, cx);
                let suggestions = this.suggestions(*trigger, query, cx);
                composer.update(cx, |composer, cx| composer.set_suggestions(suggestions, cx));
            }
            _ => {}
        }
    }

    pub fn set_my_name(&mut self, name: SharedString) {
        self.me = name;
    }

    /// Before the open edit goes without a save or a Cancel: what was typed
    /// waits in [`LeftEdits`].
    pub(crate) fn keep_edit(&self, cx: &mut App) {
        let Some(editing) = self.editing.as_ref() else {
            return;
        };
        let typed = editing.composer.read(cx).value(cx);
        if typed != editing.body {
            cx.default_global::<LeftEdits>()
                .0
                .insert(editing.post.clone(), (editing.body.clone(), typed));
        }
    }

    /// Remembers the people the server named for a typed `@`.
    pub(crate) fn learn_handles(&mut self, people: &[UserProfile]) {
        for person in people {
            self.known_people
                .insert(person.username.to_lowercase(), person.display_name.clone());
        }
    }

    /// A mention in `text` that is a slip away from the name of a member
    /// of `channel` (#1853). Only asked once the channel's whole member
    /// list is known, so someone who simply hasn't posted isn't taken for
    /// a slip.
    fn mistyped_mention(&self, text: &str, channel: &str, cx: &App) -> Option<(String, String)> {
        if !text.contains('@') || !crate::settings::get(cx).mention_check {
            return None;
        }
        let members = cx
            .try_global::<channel::MemberNames>()?
            .0
            .get(channel)?
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>();
        // Groups, and people the server named for an `@` query, are real
        // handles even when not members.
        let others: Vec<&str> = crate::user_groups::UserGroups::read(cx)
            .iter()
            .map(|group| group.name.as_str())
            .chain(self.known_people.keys().map(String::as_str))
            .collect();
        channel::mistyped_mention(text, &members, &others)
    }

    pub fn set_directory(&mut self, rows: Arc<[ChannelRow]>) {
        self.directory = rows;
    }

    /// The image viewer, with a right-click menu for the image it shows.
    fn lightbox<H: PostHost>(cx: &mut Context<H>) -> Entity<LightboxState> {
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
}

/// The user id behind a suggested username, for the suggestion's avatar.
pub(crate) fn suggested_id<H: PostHost>(
    view: WeakEntity<H>,
) -> impl Fn(&str, &App) -> Option<SharedString> + 'static {
    move |username, cx| {
        view.upgrade()?
            .read(cx)
            .known_people()
            .find(|profile| profile.username.as_ref() == username)
            .map(|profile| profile.user_id.clone())
    }
}

/// What a button on a profile card does in its view.
type CardAction<V> = Box<dyn Fn(&mut V, &mut Window, &mut Context<V>)>;

/// What to ask before a message goes to the channel `id`, if the user
/// wants to be asked there: its name and why (#1669, #1812).
pub(crate) fn guard_question(
    id: &str,
    name: &SharedString,
    guests: usize,
    shared: bool,
    cx: &App,
) -> Option<(SharedString, SharedString)> {
    let settings = crate::settings::get(cx);
    if !settings.guards_in(id, guests > 0 || shared) {
        return None;
    }
    let channel = name.to_string();
    // Asked by the rule for channels others read (#1812): say why.
    let detail = if settings.guards(id) {
        t!("chan-guard-description", channel = channel)
    } else if shared {
        t!("chan-guard-shared", channel = channel)
    } else {
        t!("chan-guard-guests", channel = channel, count = guests)
    };
    Some((name.clone(), detail))
}

/// A view that shows posts over a composer: the channel, or the thread
/// pane. The required items are where the two differ; everything else is
/// the same in both.
pub(crate) trait PostHost:
    DerefMut<Target = Surface> + EventEmitter<Self::Event> + Sized + 'static
{
    type Event: From<PostEvent>;

    /// The start of the row's element ids: `post` in the channel, `thread`
    /// in the thread pane.
    const PREFIX: &'static str;
    /// The start of the ids of what the view draws around its posts.
    const VIEW: &'static str;
    /// What the ids of the composer's parts start with.
    const COMPOSER: &'static str;
    /// What the ids of the tray's uploads and their chips start with, and
    /// those of the edit box's uploads.
    const UPLOADS: &'static str;
    const EDIT_UPLOADS: &'static str;
    /// Where its slash commands run.
    const COMMANDS: Place;
    /// Whether a post's hover bar offers Reply; a thread is open already.
    const REPLIES: bool = false;

    /// The posts shown, oldest first.
    fn posts(&self) -> impl DoubleEndedIterator<Item = &Post>;
    fn post_mut(&mut self, id: &str) -> Option<&mut Post>;
    fn notify_posts(&mut self, cx: &mut Context<Self>);
    fn row_post(&self, row: usize) -> Option<&Post>;
    /// Selects the row of post `id`, if it has one, and focuses the posts.
    fn select_post(&mut self, id: &SharedString, window: &mut Window, cx: &mut Context<Self>);
    /// Selects the newest post, from Shift+Tab in the composer.
    fn select_newest(&mut self, window: &mut Window, cx: &mut Context<Self>);
    /// Scrolls to post `id`, picked among the posts shown.
    fn jump_to_shown(&mut self, id: SharedString, cx: &mut Context<Self>);
    /// The channel the posts are in, and the thread's root (blank in the
    /// channel itself).
    fn place_ids(&self) -> Option<(SharedString, SharedString)>;
    /// The channel's name, unless it is only the people in it.
    fn shared_in(&self) -> Option<SharedString>;
    /// The people `@` can name without asking the server, for their
    /// avatars beside the suggestions.
    fn known_people(&self) -> impl Iterator<Item = &UserProfile>;
    fn suggestions(&self, trigger: char, query: &str, cx: &App) -> Vec<ComposerSuggestion>;
    /// The composer's text is now `text`, typed or set.
    fn composer_changed(&mut self, text: &str, cx: &mut Context<Self>);
    /// The user's newest post that Up in an empty composer edits.
    fn last_own_post(&self) -> Option<SharedString>;

    /// Notes what the next send was asked to do besides (a reminder, a
    /// copy elsewhere) and clears it for the one after.
    fn take_send_options(&mut self, text: &str, cx: &mut Context<Self>);
    /// The channel's name and what "Send to this channel?" says of it
    /// (#1669), when the user asked to confirm each message there.
    fn guard_question(&self, cx: &App) -> Option<(SharedString, SharedString)>;
    /// Sends past the mistyped mention check: the view's own questions,
    /// then the message.
    fn send_past_mistyped(
        &mut self,
        text: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    );
    /// Sends past the private link check: the mistyped mention check
    /// (#1853), then the rest.
    fn send_past_private_link(
        &mut self,
        text: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fix = self
            .place_ids()
            .and_then(|(here, _)| self.mistyped_mention(&text, &here, cx));
        if let Some(fix) = fix {
            self.held_send = Some(text);
            self.mistyped = Some(fix);
            self.mistyped_check.open(window, cx);
            return;
        }
        self.send_past_mistyped(text, window, cx);
    }
    /// Sends past the duplicate check (#1537): the private link check
    /// (#2035), then the rest.
    fn send_past_duplicate(
        &mut self,
        text: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let elsewhere = self.place_ids().and_then(|(here, _)| {
            let links = cx.try_global::<channel::PrivateLinks>()?;
            channel::private_link_elsewhere(&text, &here, &links.0)
        });
        if let Some(name) = elsewhere {
            self.held_send = Some(text);
            self.private_link = Some(name.into());
            self.private_link_check.open(window, cx);
            return;
        }
        self.send_past_private_link(text, window, cx);
    }
    /// Sends the composer's text once its files are up.
    fn send_uploaded(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>);
    /// Schedules the composer's message past every question.
    fn schedule_unchecked(&mut self, at: i64, window: &mut Window, cx: &mut Context<Self>);

    /// Deletes a failed post, or dismisses an ephemeral one.
    fn discard_post(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>);
    /// Shows a quoted post in its channel.
    fn jump_to_post(&mut self, channel: SharedString, post: SharedString, cx: &mut Context<Self>);
    /// Runs an attachment button or menu choice.
    fn run_post_action(&mut self, choice: crate::interactive::ActionChoice, cx: &mut Context<Self>);
    /// Collapses or expands a post's link previews.
    fn collapse_post_previews(
        &mut self,
        post: SharedString,
        collapsed: bool,
        cx: &mut Context<Self>,
    );
    /// "Mention" on a profile card.
    fn mention(&mut self, username: &str, window: &mut Window, cx: &mut Context<Self>);

    // A post's menu (see `crate::post_menu`).

    /// Where the menu opens and what the user may do with `post` there.
    fn menu_place(&self, post: &Post, cx: &App) -> post_menu::Place;
    /// Does the choices of a post's menu that differ here.
    fn act_here(&mut self, post: &Post, act: Act, window: &mut Window, cx: &mut Context<Self>);
    /// The ids of the posts from `id` to the newest one.
    fn posts_from(&self, id: &str) -> Vec<SharedString>;

    /// The buttons between Quote and Cancel while picking messages.
    fn picking_actions(&self, cx: &mut Context<Self>) -> Vec<Button>;

    // Find (see `crate::find_bar`).

    /// Scrolls to and tints the match shown, or clears the tint.
    fn show_find_match(&mut self, cx: &mut Context<Self>);
    /// Closes the bar and puts focus back.
    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>);

    // Hooks with an answer that suits one of the two.

    /// Whether there is anything to add files to.
    fn takes_files(&self) -> bool {
        true
    }
    /// The longest message the server takes here, in characters.
    fn max_post_size(&self) -> usize {
        channel::DEFAULT_MAX_POST_SIZE
    }
    /// Whether the newest posts are loaded, so the last one is the last.
    fn shows_newest(&self) -> bool {
        true
    }
    /// Whether the user may react to posts here; a moderated channel can
    /// take that away.
    fn may_react(&self) -> bool;
    /// Whether `post`'s right-click menu is open, which holds the same
    /// actions as its hover bar: the bar hides meanwhile (#2148).
    fn context_menu_on(&self, _post: &str, _cx: &App) -> bool {
        false
    }
    /// An item of the view's own for the menu of link `url` in `post`.
    fn own_link_item(&self, _url: &SharedString, _post: &Post, _cx: &App) -> Option<MenuItem> {
        None
    }
    /// The composer completes `trigger`.
    fn completing(&mut self, _trigger: char, _cx: &mut Context<Self>) {}
    /// Post `id` just became an editor.
    fn edit_opened(&mut self, _id: &SharedString, _cx: &mut Context<Self>) {}
    /// Shift+Up in an empty composer; whether it did anything.
    fn reply_to_newest(&mut self, _cx: &mut Context<Self>) -> bool {
        false
    }
    /// Whether `post` takes replies with it when it is deleted.
    fn has_replies(&self, post: &Post) -> bool {
        post.replies
            .as_ref()
            .is_some_and(|summary| summary.count > 0)
    }
    /// Runs a slash command that changes the channel shown.
    fn run_channel_command(&mut self, _: Local, _: &mut Window, _: &mut Context<Self>) {}
    /// Counts the composer's text, for the Send button and the counter.
    fn count_draft(&mut self, text: &str, _cx: &mut Context<Self>) {
        self.draft_len = text.chars().count();
    }
    /// Sends past the attachment check.
    fn send_checked(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.send_unless_repeated(text, window, cx);
    }
    /// Draws the posts whose countdown runs again.
    fn redraw_burns(&mut self, cx: &mut Context<Self>) {
        self.remeasure(cx);
    }
    /// The start of the ids in the profile card on `slot` of post `id`.
    fn card_id(id: &str, slot: &str, card: usize) -> SharedString {
        format!("{}.{id}.{slot}.{card}", Self::PREFIX).into()
    }
    /// The channel a profile card opens in.
    fn card_channel(&self) -> Option<SharedString> {
        self.place_ids().map(|(channel, _)| channel)
    }
    /// What you react with leads the hover bar's quick reactions (#679).
    fn note_reaction(&self, emoji: &str, cx: &mut Context<Self>) {
        if let Some(name) = crate::emoji::name_for(emoji) {
            crate::emoji::record_pick(&name, cx);
        }
    }
    /// Notes that the menu of `post` opens, from its hover bar or not.
    fn note_menu(&mut self, _post: &Post, _from_bar: bool) {}
    /// A key only this view takes on the selected post; whether it did.
    fn own_key(
        &mut self,
        _post: &Post,
        _keystroke: &Keystroke,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> bool {
        false
    }
    /// The place a saved reply's `{channel}` and `{name}` stand for.
    fn reply_place(&self) -> saved_replies::Place;
    /// More ways to send, under "Send and remind me".
    fn more_sends(&self, _cx: &mut Context<Self>) -> Vec<MenuItem> {
        Vec::new()
    }
    /// "Schedule message" beside Send, through [`Self::schedule_menu`].
    fn schedule_button(&self, cx: &mut Context<Self>) -> Option<AnyElement>;
    /// The view's own items for that menu.
    fn more_schedules(&self, _items: &mut Vec<MenuItem>, _cx: &mut Context<Self>) {}
    /// What a right-click on Send offers; nothing with nothing to send.
    fn send_menu(&self, cx: &mut Context<Self>) -> Vec<MenuItem> {
        if self.draft_len == 0 {
            return Vec::new();
        }
        self.send_and_remind_items(true, cx)
    }

    // The posts.

    fn shown_post(&self, id: &str) -> Option<&Post> {
        self.posts().find(|post| post.id == id)
    }

    /// Changes post `id` at once, before the server answers; whether it is
    /// shown.
    fn mutate_post(
        &mut self,
        id: &SharedString,
        change: impl FnOnce(&mut Post),
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(post) = self.post_mut(id) else {
            return false;
        };
        change(post);
        self.notify_posts(cx);
        true
    }

    /// Something changed every row's height.
    fn remeasure(&mut self, cx: &mut Context<Self>) {
        self.list.update(cx, |list, cx| list.remeasure(cx));
        self.notify_posts(cx);
    }

    /// Whether the user is offline, which refuses `action` (as sync names
    /// it) and says so.
    fn refused_offline(&self, action: &'static str, cx: &mut Context<Self>) -> bool {
        if self.offline {
            cx.emit(PostEvent::Offline(action).into());
        }
        self.offline
    }

    /// Marks the connection down or up; what waits to send says so (#195).
    fn set_away(&mut self, away: bool, cx: &mut Context<Self>) {
        if self.away != away {
            self.away = away;
            self.remeasure(cx);
        }
    }

    /// How the view sits in the window's chrome.
    fn set_chrome(&mut self, chrome: crate::chrome::PaneChrome, cx: &mut Context<Self>) {
        if self.chrome != chrome {
            self.chrome = chrome;
            cx.notify();
        }
    }

    /// Selects row `index`, or goes back to the composer.
    fn select_row(&mut self, index: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.selection = index;
        if index.is_none() {
            self.composer
                .update(cx, |composer, cx| composer.focus(window, cx));
        }
        self.notify_posts(cx);
    }

    /// Times the next send still settling, to draw it pending when its
    /// grace ends.
    fn watch_sends(&mut self, cx: &mut Context<Self>) {
        let slow_through = self.send_grace.slow_through;
        // Unsent posts sit at the bottom.
        let recent = self.posts().rev().take(50);
        let next = recent
            .filter(|post| post_row::settling(post, false, slow_through))
            .map(|post| post.created_ms)
            .min();
        let waiting = &mut self.send_grace.waiting;
        let Some(at) = next else {
            *waiting = None;
            return;
        };
        if waiting.as_ref().is_some_and(|(waiting, _)| *waiting == at) {
            return;
        }
        let left = at + post_row::SEND_GRACE_MS - channel::now_ms();
        let wait = std::time::Duration::from_millis(u64::try_from(left).unwrap_or(0));
        let task = cx.after(wait, move |this, cx| {
            let grace = &mut this.send_grace;
            grace.slow_through = grace.slow_through.max(at);
            grace.waiting = None;
            this.watch_sends(cx);
            this.notify_posts(cx);
            cx.notify();
        });
        *waiting = Some((at, task));
    }

    /// Follows the countdowns of the revealed burn-on-read posts.
    fn watch_burns(&mut self, cx: &mut Context<Self>) {
        let counting = |this: &Self| crate::burn::revealed(this.posts());
        let now = counting(self);
        self.burn_ticker.watch(
            &now,
            cx,
            |this: &mut Self| &mut this.burn_ticker,
            counting,
            Self::redraw_burns,
            |_, id, cx| {
                cx.emit(PostEvent::Burn(crate::burn::BurnRequest::Expired(id)).into());
            },
        );
    }

    /// Opens "Delete message?" for `id` (PLAN §4.5), or "Discard this
    /// message?" for one waiting to send.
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
        let held = sent
            && self
                .shown_post(&id)
                .is_some_and(|post| post.mine && !post.remote && !self.has_replies(post))
            && crate::held_deletes::waits(true, cx);
        if held {
            self.discard_post(id, window, cx);
            return;
        }
        self.deleting = Some(id);
        self.delete.open(window, cx);
        cx.notify();
    }

    fn retry_post(&mut self, id: SharedString, cx: &mut Context<Self>) {
        if self.mutate_post(&id, |post| post.status = PostStatus::Pending, cx) {
            cx.emit(PostEvent::Retry(id).into());
        }
    }

    /// Adds or removes the user's `emoji` on post `id`.
    fn toggle_reaction(&mut self, id: SharedString, emoji: SharedString, cx: &mut Context<Self>) {
        if !self.may_react() {
            return;
        }
        let mine = self
            .shown_post(&id)
            .is_some_and(|post| channel::has_my_reaction(post, &emoji));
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
        if !mine {
            self.note_reaction(&emoji, cx);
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
                    // A new emoji on this post (#620).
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
            cx.emit(PostEvent::ToggleReaction { post: id, emoji }.into());
        }
    }

    /// Takes the link preview off the user's own post `post`.
    fn remove_link_preview(&mut self, post: SharedString, cx: &mut Context<Self>) {
        let key = "remove link preview"; // i18n-ignore: an offline key
        if !self.refused_offline(key, cx) {
            cx.emit(PostEvent::RemoveLinkPreview(post).into());
        }
    }

    /// Saves `body` as the text of the message `post` whose tasks were
    /// ticked, unless offline or too long.
    fn save_ticked(&mut self, post: SharedString, body: SharedString, cx: &mut Context<Self>) {
        if self.refused_offline("edit", cx) {
            return;
        }
        if body.chars().count() > self.max_post_size() {
            cx.emit(PostEvent::Notice(t!("chan-tick-tasks-too-long")).into());
            return;
        }
        self.set_body(post, body, cx);
    }

    /// Gives the user's own message `post` the text `body`.
    fn set_body(&mut self, post: SharedString, body: SharedString, cx: &mut Context<Self>) {
        self.mutate_post(
            &post,
            |post| {
                post.body = body.clone();
                post.edited = true;
            },
            cx,
        );
        cx.emit(
            PostEvent::SaveEdit {
                post,
                text: body,
                file_ids: None,
                uploads: Vec::new(),
            }
            .into(),
        );
    }

    // A post's menus and links.

    /// Whether the pane's post menu or a post's reaction picker is open,
    /// which hides the toolbar's tooltips so they don't sit over it.
    fn post_menu_open(&self, cx: &App) -> bool {
        self.menu.read(cx).is_open() || (self.picker_open && self.picker_at.is_some())
    }

    /// Opens the shared menu at the pointer with `items`, or closes it
    /// when that press found it open for `target` (see
    /// [`crate::pointer_menu`]).
    fn open_menu(
        &mut self,
        target: impl Into<SharedString>,
        items: Vec<MenuItem>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        crate::pointer_menu::open_at(&self.menu, target, items, at, window, cx);
    }

    /// Shows `items` as `post`'s menu at `at`. `selected` is the text
    /// selected when it opened, for Quote; `from_bar`, that the hover
    /// toolbar opened it, which then stays.
    fn show_menu(
        &mut self,
        post: &Post,
        (selected, from_bar): (String, bool),
        items: Vec<MenuItem>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.menu_selection = selected;
        self.note_menu(post, from_bar);
        self.open_menu(post.id.clone(), items, at, window, cx);
    }

    /// Opens the right-click menu of post `id` for a link `url` in its
    /// text: the link's own items first, then the post's (#757).
    fn open_link_menu(
        &mut self,
        id: SharedString,
        url: SharedString,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(post) = self.shown_post(&id).cloned() else {
            return;
        };
        self.select_for_menu(&id, window, cx);
        let mut items = post_row::link_items(&cx.weak_entity(), &url, &post, cx);
        if let Some(item) = self.own_link_item(&url, &post, cx) {
            items.insert(items.len().saturating_sub(1), item);
        }
        post_menu::open(self, &post, items, false, at, window, cx);
    }

    /// Opens the right-click menu of post `id` for its `file`: the file's
    /// own items first, then the post's.
    fn open_file_menu(
        &mut self,
        id: SharedString,
        file: SharedString,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(post) = self.shown_post(&id).cloned() else {
            return;
        };
        self.select_for_menu(&id, window, cx);
        let items = post_row::file_items(&cx.weak_entity(), &file, &post.files, cx);
        post_menu::open(self, &post, items, false, at, window, cx);
    }

    /// Does what the user picked for `post`.
    fn menu_act(&mut self, post: &Post, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        let id = post.id.clone();
        let event = match act {
            Act::React(at) => return self.pick_reaction(id, at, cx),
            Act::RemindCustom => return self.pick_reminder(id, window, cx),
            Act::Edit => return self.start_edit(id, window, cx),
            Act::Delete => return self.ask_delete(id, window, cx),
            Act::Retry => return self.retry_post(id, cx),
            Act::Dismiss => return self.discard_post(id, window, cx),
            Act::Quote => return self.quote(&id, window, cx),
            Act::ReplyPrivately => return self.reply_privately(id, window, cx),
            Act::Insert(text) => return self.insert_text(text, window, cx),
            Act::PutBack(text) => return self.put_back(&text, window, cx),
            Act::Source { body, wide } => return self.show_source(body, wide, window, cx),
            Act::Select => return self.start_picking(id, window, cx),
            Act::SelectToNewest => return self.start_picking_to_newest(id, window, cx),
            Act::Tick => return tick_tasks::start(self, post, window, cx),
            Act::Forward => PostEvent::Forward(id),
            Act::Unread => PostEvent::MarkUnread(id),
            Act::Remind(at) => PostEvent::Remind { post: id, at },
            Act::CopyLink => PostEvent::CopyLink(id),
            Act::CopyTitledLink(text) => PostEvent::CopyTitledLink { post: id, text },
            Act::CopyQuote(quote) => PostEvent::CopyQuote(quote),
            Act::Notice(text) => PostEvent::Notice(text),
            Act::History => PostEvent::OpenEditHistory(id),
            Act::OpenIssue(text) => PostEvent::OpenIssue { post: id, text },
            Act::Move => PostEvent::MoveThread(post.thread_root()),
            Act::MoveMine => PostEvent::MoveMine(id),
            Act::Flag(target) => PostEvent::Flag(target),
            Act::App(ask) => PostEvent::App(ask),
            act => return self.act_here(post, act, window, cx),
        };
        cx.emit(event.into());
    }

    /// Selects the row of `id` for its menu, noting the selection to give
    /// back once the menu closes.
    fn select_for_menu(&mut self, id: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        if crate::pointer_menu::closes(&self.menu, id, window, cx) {
            return;
        }
        if self.selection_before_menu.is_none() {
            self.selection_before_menu = Some(self.selection);
        }
        self.select_post(id, window, cx);
    }

    /// Asks before opening a link whose text names another site (#1644).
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

    fn open_post_link(&mut self, url: SharedString, cx: &mut Context<Self>) {
        cx.emit(PostEvent::OpenLink(url).into());
    }

    /// Opens or downloads one of a post's files.
    fn open_post_file(&mut self, file: SharedString, cx: &mut Context<Self>) {
        cx.emit(PostEvent::OpenFile(file).into());
    }

    /// A click on one of a post's file cards: a PDF opens in the viewer,
    /// anything else opens or downloads.
    fn view_post_file(&mut self, file: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open_pdf(&file, window, cx) {
            self.open_post_file(file, cx);
        }
    }

    /// Opens a post's file in the PDF viewer when it is a PDF this build
    /// can show; returns whether it did. Its bytes come through the window
    /// ([`PostEvent::ViewPdf`], then [`Self::set_pdf`]).
    fn open_pdf(
        &mut self,
        file: &SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((name, caption)) = self.posts().find_map(|post| {
            let shown = post.files.iter().find(|shown| shown.id == *file)?;
            pdf_viewer::opens(&shown.name, shown.size)
                .then(|| (shown.name.clone(), self.shared_caption(post, cx)))
        }) else {
            return false;
        };
        if pdf_viewer::too_slow(file, cx) {
            return false;
        }
        let handle = self.lightbox_handle.clone();
        let viewer = cx.new(|cx| PdfViewer::new(file.clone(), name, caption, handle, window, cx));
        let events = cx.subscribe(&viewer, |this, viewer, event, cx| {
            let file = viewer.read(cx).file().clone();
            match event {
                PdfViewerEvent::Download => this.save_post_file(file, cx),
                PdfViewerEvent::CopyPublicLink => this.copy_post_file_link(file, cx),
            }
        });
        self._tray_preview = None;
        self.original_asked = None;
        self.lightbox_items = Vec::new();
        self.pdf = Some((viewer, events));
        self.lightbox_handle.open(window, cx);
        cx.emit(PostEvent::ViewPdf(file.clone()).into());
        cx.notify();
        true
    }

    /// The bytes of the PDF the viewer waits for, or that they can't be had.
    fn set_pdf(
        &mut self,
        file: &SharedString,
        bytes: Option<Arc<[u8]>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((viewer, _)) = &self.pdf
            && viewer.read(cx).file() == file
        {
            viewer.update(cx, |viewer, cx| viewer.load(bytes, window, cx));
        }
    }

    /// The Download button on a card whose click previews the file: saves
    /// it without opening it.
    fn save_post_file(&mut self, file: SharedString, cx: &mut Context<Self>) {
        cx.emit(PostEvent::SaveFile(file).into());
    }

    /// Copies a public link to one of a post's files.
    fn copy_post_file_link(&mut self, file: SharedString, cx: &mut Context<Self>) {
        cx.emit(PostEvent::CopyPublicLink(file).into());
    }

    /// Copies one of a post's images at full resolution (`copy_image`
    /// once the original is here).
    fn copy_post_image(&mut self, file: SharedString, cx: &mut Context<Self>) {
        let preview = self
            .posts()
            .flat_map(|post| &post.files)
            .find(|shown| shown.id == file)
            .and_then(|shown| match &shown.preview {
                Some(UploadSource::Image(image)) => Some(image.clone()),
                _ => None,
            });
        cx.emit(PostEvent::CopyImage { file, preview }.into());
    }

    /// The text selected in `post`, or the whole of it, as a Markdown quote.
    fn quote_of(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let body = self.shown_post(id)?.body.clone();
        let mut selected = crate::ui::message::selection_copy_text(window, cx);
        if selected.trim().is_empty() {
            selected = std::mem::take(&mut self.menu_selection);
        }
        Some(channel::quote_source(&body, &selected))
    }

    /// Undo send (#1489): the taken-back message goes back into the
    /// composer, ahead of anything typed since.
    fn put_back(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |composer, cx| {
            let typed = composer.value(cx).to_string();
            let text = if typed.trim().is_empty() {
                text.to_string()
            } else {
                format!("{text}\n\n{typed}")
            };
            composer.set_selection(0..typed.len(), cx);
            composer.insert(text, window, cx);
            composer.focus(window, cx);
        });
    }

    /// Puts text at the caret and focuses the composer.
    fn insert_text(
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

    /// Quote: the post's Markdown, quoted, at the end of the composer.
    fn quote(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(body) = self.quote_of(id, window, cx) else {
            return;
        };
        self.composer.update(cx, |composer, cx| {
            let existing = composer.value(cx).to_string();
            let end = existing.len();
            composer.set_selection(end..end, cx);
            composer.insert(channel::quoted(&existing, &body), window, cx);
            composer.focus(window, cx);
        });
    }

    /// "Reply privately" (#1502): the post, or the part selected, goes to
    /// its author's direct message as a quote.
    fn reply_privately(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(quote) = self.quote_of(&id, window, cx)
            && let Some(user_id) = self.shown_post(&id).map(|post| post.author_id.clone())
        {
            cx.emit(
                PostEvent::ReplyPrivately {
                    user_id,
                    post: id,
                    quote,
                }
                .into(),
            );
        }
    }

    /// Opens the reminder dialog for `post` (#1021).
    fn pick_reminder(&mut self, post: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.remind_post = Some(post);
        self.remind_dialog
            .update(cx, |dialog, cx| dialog.open(None, None, window, cx));
    }

    /// "View source": shows `body` as it was written.
    fn show_source(
        &mut self,
        body: SharedString,
        wide: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.source_body = Some(body);
        self.source_wide = wide;
        self.source.open(window, cx);
        cx.notify();
    }

    /// Asks for the rest of `profile` when its card opens without it.
    fn ask_profile(view: &WeakEntity<Self>, profile: &UserProfile, cx: &mut App) {
        if profile.attributes.is_none() {
            let (view, user_id) = (view.clone(), profile.user_id.clone());
            cx.defer(move |cx| {
                view.update(cx, |_, cx| cx.emit(PostEvent::ProfileShown(user_id).into()))
                    .ok();
            });
        }
    }

    /// What the profile card of `profile` does. `closing` makes the action
    /// that closes the card and then runs what it is given.
    fn card_actions(
        view: &WeakEntity<Self>,
        profile: &UserProfile,
        closing: impl Fn(CardAction<Self>) -> ProfileAction,
    ) -> ProfileActions {
        let sends =
            |event: PostEvent| closing(Box::new(move |_, _, cx| cx.emit(event.clone().into())));
        let own = profile.own;
        let username = profile.username.clone();
        let view = view.clone();
        ProfileActions {
            on_message: sends(PostEvent::OpenDirect {
                user_id: profile.user_id.clone(),
                username: username.clone(),
                display_name: profile.display_name.clone(),
            }),
            on_mention: closing(Box::new(move |this, window, cx| {
                if own {
                    window.dispatch_action(Box::new(crate::profile::EditProfile), cx);
                } else {
                    this.mention(&username, window, cx);
                }
            })),
            on_view: sends(PostEvent::ViewProfile(profile.clone())),
            on_add_to_channel: (!own).then(|| sends(PostEvent::AddToChannel(profile.clone()))),
            on_set_status: own.then(|| {
                closing(Box::new(|_, window, cx| {
                    window.dispatch_action(Box::new(crate::profile::SetStatus), cx)
                }))
            }),
            on_close: closing(Box::new(|_, _, _| {})),
            channel: Some(Box::new(move |cx| view.upgrade()?.read(cx).card_channel())),
        }
    }

    /// `trigger` with the profile card of `profile`, on `slot` of post
    /// `id`; a hover opens it, a click pins it.
    fn profile_popover(
        view: &WeakEntity<Self>,
        id: &str,
        slot: &str,
        card: usize,
        label: impl Into<SharedString>,
        trigger: impl IntoElement,
        profile: UserProfile,
    ) -> AnyElement {
        let view = view.clone();
        let card_id = Self::card_id(id, slot, card);
        let popover = hover_popover(id!("{}.{id}.{slot}.{card}", Self::PREFIX), label)
            .trigger(trigger)
            .content(move |_, cx| {
                Self::ask_profile(&view, &profile, cx);
                // Each action closes the card by giving it a fresh id.
                let actions = Self::card_actions(&view, &profile, |run| {
                    let view = view.clone();
                    Box::new(move |window, cx| {
                        view.update(cx, |this, cx| {
                            this.profile_cards += 1;
                            this.notify_posts(cx);
                            run(this, window, cx);
                        })
                        .ok();
                    })
                });
                profile_card(&card_id, &profile, actions, cx)
            });
        // A click pins the card; it must not also reach the row, which
        // opens the thread (#680).
        div()
            .id(id!("{}.{id}.{slot}.click", Self::PREFIX))
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(popover)
            .into_any_element()
    }

    // The emoji picker.

    /// Opens the emoji picker to react to post `id` beside `at`, the
    /// pointer on the button that asked for it, or closes it when it is
    /// already open for `id`.
    fn pick_reaction(
        &mut self,
        id: SharedString,
        at: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        if post_row::closed_by_press(self.picker_closed_by.take(), &id, at) {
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

    /// Opens the emoji picker for the post being edited, `id`, beside `at`,
    /// or closes it when it is already open for it; a pick goes into the
    /// edit box.
    fn pick_edit_emoji(
        &mut self,
        id: SharedString,
        at: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) {
        let edits = !(self.picker_open && self.picker_target.as_ref() == Some(&id));
        self.pick_reaction(id, at, cx);
        self.picker_edits = edits && self.picker_open;
    }

    /// Opens the emoji picker for the composer, or to react to `target`.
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
            let edits = std::mem::take(&mut self.picker_edits);
            let composer = match self.editing.as_ref() {
                Some(editing) if edits => &editing.composer,
                _ => &self.composer,
            };
            // Opened from the picked message, it goes back to the message.
            if self.selection.is_some() && !edits {
                window.focus(&self.list_focus, cx);
            } else {
                composer.update(cx, |composer, cx| composer.focus(window, cx));
            }
            cx.notify();
        }
    }

    /// The reaction picker at the button that opened it, over everything
    /// else.
    fn post_picker(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let at = self.picker_at.filter(|_| self.picker_open)?;
        Some(post_row::reaction_picker(
            &self.picker,
            at,
            cx.processor(move |this, pressed, window, cx| {
                this.picker_closed_by = this.picker_target.clone().map(|id| (id, pressed));
                this.close_picker(window, cx);
            }),
            window,
            cx,
        ))
    }

    fn pick_emoji(&mut self, name: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let glyph = crate::emoji::glyph_or_code(&name);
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

    // The edit box.

    /// Puts post `id` in its in-place editor, when the user may still edit
    /// it or it waits to send (#195).
    fn start_edit(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        // Its editor is open already and keeps what was typed.
        if let Some(editing) = self.editing.as_ref().filter(|edit| edit.post == id) {
            let composer = editing.composer.clone();
            composer.update(cx, |composer, cx| composer.focus(window, cx));
            self.edit_opened(&id, cx);
            return;
        }
        let Some(post) = self.shown_post(&id).filter(|post| {
            post.mine
                && post.kind == PostKind::Regular
                && ((post.status == PostStatus::Sent && channel::editable_now(post, cx))
                    || waiting_to_send(post, self.away))
        }) else {
            return;
        };
        let body = post.body.clone();
        // An edit still open goes, and its uploads with it; its text waits.
        self.keep_edit(cx);
        self.cancel_edit(window, cx);
        // Not over a text that changed since, on another device.
        let typed = cx
            .default_global::<LeftEdits>()
            .0
            .remove(&id)
            .filter(|(began, _)| *began == body)
            .map_or_else(|| body.clone(), |(_, typed)| typed);
        let view = cx.weak_entity();
        let people = view.clone();
        let composer = edit_composer(
            typed,
            move |window, cx| {
                view.update(cx, |this, cx| this.cancel_edit(window, cx))
                    .ok();
            },
            window,
            cx,
        );
        composer.update(cx, |state, _| {
            state.set_suggestion_leading(channel::suggestion_leading(suggested_id(people)))
        });
        let subscription = cx.subscribe_in(
            &composer,
            window,
            |this, composer, event: &ComposerEvent, window, cx| match event {
                ComposerEvent::Submit(text) => this.save_edit(text.clone(), window, cx),
                // `@`, `~` and `:` complete here as in the message box, from
                // what is already known.
                ComposerEvent::Autocomplete { trigger, query } if *trigger != '/' => {
                    let suggestions = this.suggestions(*trigger, query, cx);
                    composer.update(cx, |composer, cx| composer.set_suggestions(suggestions, cx));
                }
                _ => {}
            },
        );
        self.editing = Some(Editing {
            post: id.clone(),
            body,
            heading: format_bar::heading_menu(&composer, cx),
            composer,
            removed: Vec::new(),
            added: UploadTray::new(Self::EDIT_UPLOADS),
            _subscription: subscription,
        });
        self.remeasure(cx);
        self.edit_opened(&id, cx);
    }

    /// Up in an empty composer: the edit still open, else the last own post.
    fn edit_last(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.editing.as_ref().map(|editing| editing.post.clone());
        if let Some(id) = open.or_else(|| self.last_own_post()) {
            self.start_edit(id, window, cx);
        }
    }

    /// Leaves the inline editor without saving.
    fn cancel_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editing) = self.editing.take() {
            for upload in editing.added.uploads() {
                cx.emit(PostEvent::CancelUpload(upload.id.clone()).into());
            }
            self.composer
                .update(cx, |composer, cx| composer.focus(window, cx));
            self.remeasure(cx);
        }
    }

    /// Saves the inline editor's text.
    fn save_edit(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editing) = self.editing.as_ref() else {
            return;
        };
        let id = editing.post.clone();
        let removed = editing.removed.clone();
        let added = editing.added.uploads().to_vec();
        if added.iter().any(|upload| !upload.is_ready()) || editing.added.has_queued() {
            // Files are still uploading, or wait for the connection: the
            // editor stays open until they are up, or are removed.
            cx.emit(PostEvent::Notice(t!("chan-edit-uploading")).into());
            return;
        }
        let body: SharedString = text.trim().to_string().into();
        let stored = self.shown_post(&id);
        let unchanged =
            stored.is_none_or(|post| post.body == body) && removed.is_empty() && added.is_empty();
        let sent = stored.is_some_and(|post| post.status == PostStatus::Sent);
        let files = stored.map_or(&[][..], |post| post.files.as_slice());
        let file_ids = post_row::kept_files(files, &removed, !added.is_empty());
        let none_left = files.iter().all(|file| removed.contains(&file.id));
        if body.is_empty() && none_left && added.is_empty() {
            // Emptying a message, files and all, asks to delete it, as the
            // webapp does.
            self.cancel_edit(window, cx);
            self.ask_delete(id, window, cx);
            return;
        }
        if unchanged {
            self.cancel_edit(window, cx);
            return;
        }
        if body.chars().count() > self.max_post_size() {
            // Too long to save: the editor keeps the text.
            let max = self.max_post_size();
            cx.emit(PostEvent::Notice(t!("chan-edit-too-long", max = max)).into());
            return;
        }
        // A waiting send takes the new text offline (#195); a sent one
        // keeps its editor open for another try.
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
                post.files
                    .extend(added.into_iter().map(PostFile::from_upload));
                // A waiting send just goes with the new text.
                post.edited = post.status == PostStatus::Sent;
            },
            cx,
        );
        cx.emit(
            PostEvent::SaveEdit {
                post: id,
                text: body,
                file_ids,
                uploads,
            }
            .into(),
        );
        self.cancel_edit(window, cx);
    }

    /// Cmd/Ctrl+Z in an empty composer takes back the edit just saved while
    /// its Undo shows here; whether it did.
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

    /// Takes `file` off the post being edited; it goes when the edit is
    /// saved, as in Mattermost's edit box. A file the edit added is
    /// dropped and stops uploading.
    fn remove_edit_file(&mut self, file: SharedString, cx: &mut Context<Self>) {
        let Some(editing) = self.editing.as_mut() else {
            return;
        };
        if editing.added.has(&file) {
            editing.added.remove(&file);
            cx.emit(PostEvent::CancelUpload(file).into());
        } else {
            editing.removed.push(file);
        }
        self.remeasure(cx);
    }

    /// Opens the file picker to add files to the post being edited.
    fn attach_edit_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::attachments::pick_files(window, cx, |this: &mut Self, files, cx| {
            this.add_edit_sources(files, cx)
        });
    }

    fn add_edit_sources(&mut self, sources: Vec<UploadSource>, cx: &mut Context<Self>) {
        let Some(editing) = self.editing.as_mut() else {
            return;
        };
        if crate::priority::Features::read(cx).no_attachments {
            return;
        }
        for upload in editing.added.add(sources) {
            cx.emit(PostEvent::upload(upload).into());
        }
        self.remeasure(cx);
    }

    /// Uploads a file added to the edit box again after it failed.
    fn retry_edit_upload(&mut self, file: SharedString, cx: &mut Context<Self>) {
        if let Some(editing) = self.editing.as_mut().filter(|edit| edit.added.has(&file)) {
            editing
                .added
                .set_status(&file, AttachmentStatus::Uploading(0.));
            cx.emit(PostEvent::RetryUpload(file).into());
            self.notify_posts(cx);
        }
    }

    // The composer's files.

    /// Sets the server's upload limit; larger files show as failed.
    fn set_max_file_size(&mut self, bytes: u64) {
        self.tray.set_max_file_size(bytes);
    }

    /// Opens the system file picker for the composer.
    fn choose_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.takes_files() {
            return;
        }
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
        crate::attachments::pick_files(window, cx, |this: &mut Self, files, cx| {
            this.add_sources(files, cx);
        });
    }

    /// Puts files in the tray and asks sync to upload them; how many it
    /// took.
    fn add_sources(
        &mut self,
        sources: impl IntoIterator<Item = UploadSource>,
        cx: &mut Context<Self>,
    ) -> usize {
        if !self.takes_files() {
            return 0;
        }
        if crate::priority::Features::read(cx).no_attachments {
            self.tray.refuse_all();
            cx.notify();
            return 0;
        }
        let uploads = self.tray.add(sources);
        let taken = uploads.len();
        for upload in uploads {
            cx.emit(PostEvent::upload(upload).into());
        }
        cx.notify();
        taken
    }

    /// Whether the file `id` is one added to the composer or the open edit.
    fn has_upload(&self, id: &str) -> bool {
        self.tray.has(id) || self.editing.as_ref().is_some_and(|edit| edit.added.has(id))
    }

    /// Sync reports an upload's progress; a send waiting on the files goes
    /// once the last one is up.
    fn set_upload_status(
        &mut self,
        id: &str,
        status: AttachmentStatus,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(editing) = self.editing.as_mut().filter(|edit| edit.added.has(id)) {
            editing.added.set_status(id, status);
            self.notify_posts(cx);
            return;
        }
        if !self.tray.has(id) {
            // A file in another place's draft.
            if let Some(save) = DraftBook::set_upload_status(id, status, cx) {
                cx.emit(PostEvent::SaveDraft(save).into());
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

    /// Sync could not reach the server for a file: it waits and uploads
    /// with the message once online (#195).
    fn set_upload_queued(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editing) = self.editing.as_mut().filter(|edit| edit.added.has(id)) {
            editing.added.set_queued(id);
            self.notify_posts(cx);
            return;
        }
        if !self.tray.has(id) {
            // A file in another place's draft.
            self.set_upload_status(id, AttachmentStatus::Ready, window, cx);
            return;
        }
        if self.tray.set_queued(id) {
            self.send_queued(window, cx);
        }
        cx.notify();
    }

    fn remove_upload(&mut self, id: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let due = self.tray.remove(id);
        self.schedule_draft_save(cx);
        cx.emit(PostEvent::CancelUpload(id.clone()).into());
        if due {
            self.send_queued(window, cx);
        }
        cx.notify();
    }

    fn retry_upload(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        self.tray.set_status(id, AttachmentStatus::Uploading(0.));
        cx.emit(PostEvent::RetryUpload(id.clone()).into());
        cx.notify();
    }

    /// Sends what the composer holds, once its files are up. The questions
    /// were settled before the send waited.
    fn send_queued(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).value(cx);
        self.send_uploaded(text, window, cx);
    }

    fn upload_chip(&self, upload: &Upload, cx: &mut Context<Self>) -> Attachment {
        let (remove, retry) = (upload.id.clone(), upload.id.clone());
        let (open, rename) = (upload.id.clone(), upload.id.clone());
        let renamable = self.tray.renamable(&upload.id);
        upload
            .chip(
                Self::UPLOADS,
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
        self.pdf = None;
        self.lightbox_items = items;
        self._tray_preview =
            Some(
                self.tray
                    .preview(index, &self.lightbox, |view: &Self| &view.tray, cx),
            );
        self.lightbox_handle.open(window, cx);
        cx.notify();
    }

    /// Asks what the tray file `id` should be called (#1497).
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

    /// Moves a tray file one place earlier or later in the message.
    fn move_upload(&mut self, moved: &FileMoved, cx: &mut Context<Self>) {
        let Some(place) = self.tray.move_upload(&moved.id, moved.earlier) else {
            return;
        };
        self.file_rename
            .update(cx, |dialog, cx| dialog.set_place(place, cx));
        self.schedule_draft_save(cx);
        cx.notify();
    }

    /// Uploads the tray file again under its new name (#1497).
    fn rename_upload(&mut self, renamed: &FileRenamed, cx: &mut Context<Self>) {
        let Some(upload) = self.tray.rename(&renamed.id, renamed.name.clone()) else {
            return;
        };
        cx.emit(PostEvent::CancelUpload(renamed.id.clone()).into());
        cx.emit(PostEvent::upload(upload).into());
        self.schedule_draft_save(cx);
        cx.notify();
    }

    // The composer's draft and its link.

    /// Saves the draft after a pause in typing.
    fn schedule_draft_save(&mut self, cx: &mut Context<Self>) {
        self._draft_task = Some(cx.after(crate::composer_draft::SAVE_PAUSE, |this, cx| {
            this.save_draft(cx)
        }));
    }

    /// The draft as it stands, if it changed since the last save.
    fn unsaved_draft(&mut self, cx: &mut Context<Self>) -> Option<DraftSave> {
        self._draft_task = None;
        let surface = &mut **self;
        surface.draft.save(&surface.composer, &surface.tray, cx)
    }

    fn save_draft(&mut self, cx: &mut Context<Self>) {
        if let Some(save) = self.unsaved_draft(cx) {
            cx.emit(PostEvent::SaveDraft(save).into());
        }
    }

    /// Whether the tray still holds the files a draft was saved with.
    fn draft_files_match(&self, key: &DraftKey, expected: &[SharedString]) -> bool {
        self.draft.files_match(key, &self.tray, expected)
    }

    /// Whether the composer holds a draft for `key` right now.
    fn shows_draft(&self, key: &DraftKey, cx: &App) -> bool {
        self.draft.key() == Some(key)
            && (!self.composer.read(cx).value(cx).trim().is_empty() || !self.tray.is_empty())
    }

    /// Takes a draft that changed elsewhere (another device, Drafts).
    fn refresh_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let surface = &mut **self;
        if surface
            .draft
            .refresh(&surface.composer, &mut surface.tray, window, cx)
        {
            let text = self.composer.read(cx).value(cx);
            self.count_draft(&text, cx);
            cx.notify();
        }
    }

    /// Puts the composer on `key`'s draft, saving the one it leaves.
    /// Without `window` the text must not change.
    fn switch_draft(
        &mut self,
        key: Option<DraftKey>,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        self._draft_task = None;
        self.slash.reset();
        let surface = &mut **self;
        let left = surface
            .draft
            .switch(key, &surface.composer, &mut surface.tray, window, cx);
        if let Some(left) = left {
            cx.emit(PostEvent::SaveDraft(left).into());
        }
        let text = self.composer.read(cx).value(cx);
        self.count_draft(&text, cx);
        self.link = Default::default();
        self._link_task = None;
        cx.notify();
    }

    /// Empties the composer once its text went.
    fn clear_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self._draft_task = None;
        if let Some(cleared) = self.draft.sent(cx) {
            cx.emit(PostEvent::SaveDraft(cleared).into());
        }
        self.composer.set_text("", window, cx);
        self.count_draft("", cx);
    }

    /// Follows the draft's first link (#188): after a pause in typing,
    /// asks for its preview.
    fn draft_changed(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(url) = self.link.follow(text) else {
            if !self.link.has_link() {
                self._link_task = None;
            }
            return;
        };
        self._link_task = Some(cx.after(crate::draft_link::PAUSE, |_, cx| {
            cx.emit(PostEvent::PreviewLink(url).into())
        }));
    }

    /// The server's preview for the draft's link; None when it has none.
    fn set_link_preview(
        &mut self,
        url: &str,
        card: Option<crate::embeds::LinkCard>,
        cx: &mut Context<Self>,
    ) {
        if self.link.answer(url, card) {
            cx.notify();
        }
    }

    // The composer's keys.

    /// A key pressed in the composer that is not an edit; whether it was
    /// taken. The editor sees arrows first, so the keymap rows alone never
    /// fire.
    fn composer_key(
        &mut self,
        keystroke: &gpui_kit::Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mods = &keystroke.modifiers;
        // Ctrl+Enter (Cmd+Enter on macOS) always sends, which is the only
        // way when the preference puts a newline on Enter.
        if keystroke.key == "enter" && (mods.control || mods.platform) {
            // The key arrives from inside the composer's own update
            // (gpuicn 0.14), so the text is read once it lets go.
            let view = cx.weak_entity();
            window.defer(cx, move |window, cx| {
                view.update(cx, |this, cx| {
                    let text = this.composer.read(cx).value(cx);
                    this.send(text, window, cx);
                })
                .ok();
            });
            return true;
        }
        // Shift+Tab leaves the composer for keyboard message selection
        // (PLAN §4.2). Ctrl+Shift+Tab is Previous server.
        if keystroke.key == "tab" && mods.shift && !mods.control {
            self.select_newest(window, cx);
            return true;
        }
        if let Some(older) = crate::composer_history::direction(keystroke) {
            if !self.sent.claims(self.draft_len == 0) {
                return false;
            }
            // As above: the composer changes once it has let go.
            let view = cx.weak_entity();
            window.defer(cx, move |window, cx| {
                view.update(cx, |this, cx| this.browse_history(older, window, cx))
                    .ok();
            });
            return true;
        }
        // The editor would take Cmd/Ctrl+Z.
        if crate::edit_undo::is_key(keystroke) {
            return self.undo_edit_here(window, cx);
        }
        // Up and Shift+Up only: Alt+Shift+Up is the unread jump.
        if keystroke.key != "up" || mods.alt || mods.control || mods.platform || self.draft_len > 0
        {
            return false;
        }
        if mods.shift {
            return self.reply_to_newest(cx);
        }
        self.edit_last(window, cx);
        true
    }

    /// Ctrl+Up and Ctrl+Down from the keymap: the sent messages (#1023).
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
            self.composer.set_text(text, window, cx);
        }
    }

    // Slash commands (#210); see `crate::slash`.

    /// Asks the server for its suggestions for `user_input`.
    fn ask_commands(&self, user_input: String, cx: &mut Context<Self>) {
        if let Some((channel_id, root_id)) = self.place_ids() {
            cx.emit(
                PostEvent::Slash(Request::Suggest {
                    channel_id,
                    root_id,
                    user_input,
                })
                .into(),
            );
        }
    }

    /// The composer shows `query` after `/`: the commands that match now,
    /// and the server is asked for its own.
    fn slash_typing(&mut self, query: &str, cx: &mut Context<Self>) {
        let online = !self.offline;
        for user_input in self.slash.typing(query, online) {
            self.ask_commands(user_input, cx);
        }
        self.show_commands(query, cx);
    }

    /// The composer's text changed, typed or set: past a command's name,
    /// the server is asked about the whole line and its suggestions show
    /// over it; otherwise they close.
    fn slash_line(&mut self, text: &str, cx: &mut Context<Self>) {
        if !self.slash.text_changed(text) {
            return;
        }
        let online = !self.offline;
        if let Some(user_input) = self.slash.line_typing(text, online) {
            self.ask_commands(user_input, cx);
        }
        crate::slash::show_line(&self.slash, &self.composer, cx);
    }

    fn show_commands(&self, query: &str, cx: &mut Context<Self>) {
        let rows = crate::slash::suggestions(&self.slash, query);
        self.composer
            .update(cx, |composer, cx| composer.set_suggestions(rows, cx));
    }

    /// Runs `text` when it is a slash command; `true` when it was, and it
    /// is not sent.
    fn run_slash(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match crate::slash::parse(text, Self::COMMANDS) {
            Line::Message => return false,
            Line::Local(local) => self.run_local(local, window, cx),
            Line::Server(command) => {
                // One at a time: Enter again while it runs does nothing.
                let action = "run command"; // i18n-ignore: an offline key
                if self.slash.running().is_some() || self.refused_offline(action, cx) {
                    return true;
                }
                if let Some((channel_id, root_id)) = self.place_ids() {
                    self.slash.started(&command);
                    cx.emit(
                        PostEvent::Slash(Request::Execute {
                            channel_id,
                            root_id,
                            command,
                        })
                        .into(),
                    );
                    cx.notify();
                }
            }
        }
        true
    }

    fn run_local(&mut self, local: Local, window: &mut Window, cx: &mut Context<Self>) {
        let request = match local {
            // A message like any other, so it waits in the outbox offline.
            Local::Code(block) => return self.send(block.into(), window, cx),
            Local::Leave | Local::Mute | Local::Header | Local::Purpose => {
                return self.run_channel_command(local, window, cx);
            }
            Local::Shortcuts => {
                self.clear_command(window, cx);
                return window.dispatch_action(Box::new(crate::actions::ShowShortcuts), cx);
            }
            Local::Settings => {
                self.clear_command(window, cx);
                return window.dispatch_action(Box::new(crate::actions::OpenSettings), cx);
            }
            Local::Search(terms) => Request::Search(terms),
            Local::Status(status) => Request::Status(status),
            Local::CollapsePreviews(collapsed) => Request::CollapsePreviews(collapsed),
            Local::SignOut => Request::SignOut,
        };
        self.clear_command(window, cx);
        cx.emit(PostEvent::Slash(request).into());
    }

    /// The composer empties, as after sending.
    fn clear_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_draft(window, cx);
        cx.notify();
    }

    /// Takes sync's answers about the commands typed here: suggestions,
    /// and the result of the one running.
    fn slash_change(
        &mut self,
        change: &matty_sync::ChangeSet,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((channel_id, root_id)) = self.place_ids() else {
            return;
        };
        match Change::of(change, &channel_id, &root_id) {
            Some(Change::Suggested {
                user_input,
                suggestions,
            }) => {
                let (shown, next) = self.slash.suggested(user_input, suggestions);
                if let Some(user_input) = next {
                    self.ask_commands(user_input, cx);
                }
                if shown && let Some(query) = self.slash.query().map(str::to_owned) {
                    self.show_commands(&query, cx);
                }
                if shown && self.slash.line().is_some() {
                    crate::slash::show_line(&self.slash, &self.composer, cx);
                }
            }
            Some(Change::Ran { command, outcome }) => {
                let Some(ran) = self.slash.ran(command, outcome) else {
                    return;
                };
                let text = self.composer.read(cx).value(cx);
                if ran.done.is_some_and(|done| text.trim() == done.trim()) {
                    self.clear_command(window, cx);
                }
                if let Some(goto) = ran.goto {
                    cx.emit(PostEvent::OpenLink(goto.into()).into());
                }
                cx.notify();
            }
            Some(Change::Lost) if self.slash.lost() => cx.notify(),
            Some(Change::Lost) | None => {}
        }
    }

    // Sending: each question goes on to the next once answered.

    /// Sends `text`: a slash command runs, `+:name:` reacts to the latest
    /// message, `s/old/new/` fixes the user's last one, and anything else
    /// posts, past the questions the user wants asked.
    fn send(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.take_send_options(&text, cx);
        crate::composer_history::record(&text, cx);
        self.sent.reset();
        if self.run_slash(&text, window, cx) {
            return;
        }
        if let Some((add, emoji)) = channel::reaction_shortcut(&text, cx)
            && let Some(post) = channel::latest_reactable(self.posts())
        {
            let id = post.id.clone();
            let changes = add != channel::has_my_reaction(post, &emoji);
            let refused = if !self.may_react() {
                Some(t!("chan-react-not-allowed"))
            } else if !self.shows_newest() {
                Some(t!("chan-react-not-newest"))
            } else {
                None
            };
            if let Some(refused) = refused {
                cx.emit(PostEvent::Notice(refused).into());
                return;
            }
            if changes {
                let action = if add {
                    "add reaction" // i18n-ignore: an offline key
                } else {
                    "remove reaction" // i18n-ignore: an offline key
                };
                if self.refused_offline(action, cx) {
                    return;
                }
                self.toggle_reaction(id, emoji, cx);
            }
            self.clear_draft(window, cx);
            return;
        }
        // With nothing to fix it goes out as written (#1501).
        if self.tray.is_empty()
            && self.shows_newest()
            && let Some((id, body)) =
                channel::substitution_edit(self.posts(), &text, self.max_post_size(), cx)
        {
            if self.refused_offline("edit", cx) {
                return;
            }
            self.set_body(id, body, cx);
            self.clear_draft(window, cx);
            return;
        }
        if self.guard_question(cx).is_some() {
            self.held_send = Some(text);
            self.held_schedule = None;
            self.send_guard.open(window, cx);
            return;
        }
        self.send_past_guard(text, window, cx);
    }

    /// Sends past "Send to this channel?": the secret check, then the rest.
    fn send_past_guard(&mut self, text: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        if crate::settings::get(cx).secret_check && channel::mentions_secret(&text) {
            self.held_send = Some(text);
            self.held_schedule = None;
            self.secret_check.open(window, cx);
            return;
        }
        self.send_past_secret(text, window, cx);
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
            && crate::settings::get(cx).attachment_check
            && channel::mentions_attachment(&text)
        {
            self.held_send = Some(text);
            self.no_attachment.open(window, cx);
            return;
        }
        self.send_checked(text, window, cx);
    }

    /// The duplicate check (#1537), then the rest.
    fn send_unless_repeated(
        &mut self,
        text: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tray.is_empty()
            && crate::settings::get(cx).duplicate_check
            && channel::repeats_recent(self.posts(), &text, channel::now_ms())
        {
            self.held_send = Some(text);
            self.duplicate.open(window, cx);
            return;
        }
        self.send_past_duplicate(text, window, cx);
    }

    /// Schedules the composer's message for `at` (ms).
    fn schedule(&mut self, at: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.schedule_weekly(at, 1, window, cx);
    }

    /// Schedules the composer's message for `at` and the same time in each
    /// of the next weeks, `weeks` in all (#1784), past the questions about
    /// the channel and secrets.
    fn schedule_weekly(&mut self, at: i64, weeks: u8, window: &mut Window, cx: &mut Context<Self>) {
        self.schedule_weeks = weeks;
        if self.guard_question(cx).is_some() {
            self.held_send = None;
            self.held_schedule = Some(at);
            self.send_guard.open(window, cx);
            return;
        }
        self.schedule_past_guard(at, window, cx);
    }

    fn schedule_past_guard(&mut self, at: i64, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).value(cx);
        if crate::settings::get(cx).secret_check && channel::mentions_secret(&text) {
            self.held_schedule = Some(at);
            self.secret_check.open(window, cx);
            return;
        }
        self.schedule_unchecked(at, window, cx);
    }

    // The keys and clicks on the rows.

    /// `list` with the selected row, and what a click or a key does there.
    fn selecting(&self, list: MessageList, cx: &mut Context<Self>) -> MessageList {
        let view = cx.entity().downgrade();
        list.track_focus(&self.list_focus)
            .selected(self.selection)
            .on_select(cx.listener(|this, &index, window, cx| this.select_row(index, window, cx)))
            .on_key(move |event, selected, window, cx| {
                view.update(cx, |this, cx| {
                    this.selection_key(&event.keystroke, selected, window, cx)
                })
                .unwrap_or(false)
            })
    }

    /// Single keys on the selected post, as in Discord, listed in the
    /// shortcut sheet from [`actions::MESSAGE_KEYS`]. Keys with a modifier
    /// are left to the keymap. Returns whether the key was used.
    fn selection_key(
        &mut self,
        keystroke: &Keystroke,
        selected: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let modifiers = keystroke.modifiers;
        if modifiers.control || modifiers.platform || modifiers.alt {
            return false;
        }
        let Some(post) = selected.and_then(|row| self.row_post(row)).cloned() else {
            return false;
        };
        let place = self.menu_place(&post, cx);
        let sent = post.status == PostStatus::Sent;
        let act = match keystroke.key.as_str() {
            // Some keyboards report the capital with Shift.
            "r" | "R" if modifiers.shift && sent => Act::ThreadWindow,
            "u" | "U" if modifiers.shift => Act::ReadToHere,
            "r" if sent => Act::Reply,
            "e" if channel::editable_now(&post, cx) || waiting_to_send(&post, self.away) => {
                self.selection = None;
                Act::Edit
            }
            "delete" | "backspace" if channel::deletable(&post, self.away, place.delete_others) => {
                Act::Delete
            }
            "p" if sent => Act::Pin,
            "s" if sent => Act::Save,
            "u" if sent => Act::Unread,
            "f" if sent => Act::Forward,
            "t" if post.replies.is_some()
                || post.follow_message.is_some()
                || place.at == post_menu::At::Thread =>
            {
                Act::Follow
            }
            "l" if sent => Act::CopyLink,
            "q" if place.write && channel::quotable(&post) => {
                self.selection = None;
                // Words picked for an earlier menu are not this quote.
                self.menu_selection.clear();
                Act::Quote
            }
            "w" => match crate::nudges::toggle_default(&post, &place.channel, cx) {
                Some(false) => Act::Notice(t!("nudge-cancelled")),
                Some(true) => {
                    self.notify_posts(cx);
                    return true;
                }
                None => return false,
            },
            "c" => {
                cx.write_to_clipboard(ClipboardItem::new_string(post.body.to_string()));
                self.notify_posts(cx);
                return true;
            }
            "o" => {
                let Some(url) = channel::first_web_link(&post, cx) else {
                    return false;
                };
                self.open_post_link(url, cx);
                return true;
            }
            "h" if channel::hideable(&post) => {
                crate::hidden_users::hide_post(&post.id, true, cx);
                self.notify_posts(cx);
                return true;
            }
            _ if self.picking.is_none() && crate::pointer_menu::is_menu_key(keystroke) => {
                let at = crate::pointer_menu::at_row(self.selected_at, cx);
                post_menu::open(self, &post, Vec::new(), false, at, window, cx);
                return true;
            }
            _ => return self.own_key(&post, keystroke, window, cx),
        };
        self.menu_act(&post, act, window, cx);
        self.notify_posts(cx);
        true
    }

    /// Marks `post` a moment, as a permalink to it does.
    fn tint(&mut self, post: SharedString, cx: &mut Context<Self>) {
        self.permalink = Some(post);
        self._permalink_task = Some(cx.after(std::time::Duration::from_secs(4), |this, cx| {
            this.permalink = None;
            this.notify_posts(cx);
        }));
        self.notify_posts(cx);
    }

    // The composer's box.

    /// `view`, which shows the conversation, taking what is dropped anywhere
    /// on it: files go in the tray (#150), and text from another app in at
    /// the composer's caret where `writable`. Text dropped on the composer
    /// itself goes where the pointer is.
    fn takes_drops(&self, view: Div, writable: bool, cx: &mut Context<Self>) -> Div {
        view.on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
            this.add_sources(paths.paths().iter().cloned().map(UploadSource::Path), cx);
        }))
        // Text dragged from Matty's own messages starts on the conversation,
        // where letting go of it must do nothing.
        .can_drop(|dragged, _, _| {
            dragged
                .downcast_ref::<DraggedText>()
                .is_none_or(|text| text.source().is_none())
        })
        // The composer goes while messages are being picked.
        .when(writable && self.picking.is_none(), |view| {
            view.on_drop(cx.listener(|this, text: &DraggedText, window, cx| {
                format_bar::drop_at_caret(&this.composer, text, window, cx)
            }))
        })
    }

    /// The area of the composer, whose shortcuts in `actions::bindings()`
    /// do their work here.
    fn compose_area(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let mut key = KeyContext::new_with_defaults(cx.platform_info().os);
        key.add(actions::COMPOSER);
        // Up and Shift+Up mean the last message only from the text itself,
        // not in a menu of the box.
        let text = self.composer.read(cx).focus_handle(cx);
        if self.draft_len == 0 && text.contains_focused(window, cx) {
            key.add("empty");
        }
        div()
            .key_context(key)
            .on_action(
                cx.listener(|this, _: &actions::EditLastMessage, window, cx| {
                    this.edit_last(window, cx)
                }),
            )
            .on_action(cx.listener(|this, _: &actions::UndoEdit, window, cx| {
                this.undo_edit_here(window, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::UploadFiles, window, cx| {
                this.choose_files(window, cx)
            }))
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
                    if !features.no_emoji_picker || features.gifs {
                        this.show_composer_picker(!this.picker_open, window, cx);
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
            .pt(UiTheme::read(cx).space(1.))
    }

    fn show_composer_picker(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if open {
            self.open_picker(None, cx);
        } else {
            self.close_picker(window, cx);
        }
    }

    /// What shows above the composer for its draft: the link's preview, the
    /// files, the formatted text and a refused command.
    fn over_composer(&self, cx: &mut Context<Self>) -> [Option<AnyElement>; 4] {
        let part = |part: &str| SharedString::from(format!("{}.{part}", Self::COMPOSER));
        let chips = self
            .tray
            .uploads()
            .iter()
            .map(|upload| self.upload_chip(upload, cx))
            .collect();
        [
            self.link.preview(
                part("link-preview"),
                cx,
                cx.listener(|this, _, _, cx| {
                    this.link.remove();
                    cx.notify();
                }),
                cx.listener(|this, _, window, cx| {
                    if let Some((range, titled)) = this.link.titled() {
                        format_bar::replace_range(&this.composer, range, titled, window, cx);
                        this.composer
                            .update(cx, |composer, cx| composer.focus(window, cx));
                    }
                }),
            ),
            crate::attachments::upload_tray(Self::COMPOSER, &self.tray, chips, cx)
                .map(|tray| tray.into_any_element()),
            format_bar::preview_box(
                part("preview"),
                self.composer_cap,
                self.previewing,
                &self.composer,
                cx,
            )
            .map(|preview| preview.into_any_element()),
            crate::slash::error_line(part("command-error"), self.slash.error(), cx),
        ]
    }

    /// The composer: its formatting tools, then `extra`, the emoji picker,
    /// Schedule and Send, named `label` and pressed only when `ready`.
    fn composer_box(
        &self,
        dates: &Entity<JumpDateDialog>,
        extra: Vec<composer_box::Tool>,
        label: SharedString,
        ready: bool,
        cx: &mut Context<Self>,
    ) -> composer_box::ComposerBox {
        let theme = UiTheme::read(cx).clone();
        let color = theme.colors.primary_foreground;
        let send_on = crate::settings::get(cx).send_on;
        let emoji = channel::composer_emoji(
            &self.picker,
            &self.gifs,
            self.picker_target.is_some(),
            self.picker_open && self.picker_at.is_none(),
            cx.listener(|this, open: &bool, window, cx| {
                this.show_composer_picker(*open, window, cx)
            }),
            cx,
        );
        let send = style::tipped(
            actions::send_tooltip(&label, send_on),
            Button::new(id!("{}.send", Self::COMPOSER))
                .variant(ButtonVariant::Default)
                .size(ButtonSize::IconSm)
                .aria_label(label)
                .disabled(!ready)
                .on_click(cx.listener(|this, _, window, cx| {
                    let text = this.composer.read(cx).value(cx);
                    this.send(text, window, cx)
                }))
                .child(if self.tray.is_queued() {
                    Spinner::new(id!("{}.send.spinner", Self::COMPOSER))
                        .color(color)
                        .into_any_element()
                } else {
                    glyph(LucideIcon::SendHorizontal, metrics::ICON, color, &theme)
                        .into_any_element()
                }),
        )
        // Right-click: send and remind me if no reply (#1601).
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, event: &MouseDownEvent, window, cx| {
                let items = this.send_menu(cx);
                if !items.is_empty() {
                    this.open_menu("composer.send", items, event.position, window, cx);
                }
            }),
        );
        let view = cx.entity().downgrade();
        composer_box::ComposerBox::new(Self::COMPOSER, &self.composer, self.composer_cap)
            .tools(format_bar::format_tools(
                &self.composer,
                &self.heading_menu,
                dates,
            ))
            .tools(extra)
            .tools([
                composer_box::Tool::in_menu(composer_box::Section::Message, move |cx| {
                    let view = view.upgrade()?;
                    saved_replies::composer_menu(|| view.read(cx).saved_replies_items(cx), cx)
                }),
                composer_box::preview_tool(self.previewing),
                composer_box::help_tool(),
            ])
            .attach(cx.listener(|this, _, window, cx| this.choose_files(window, cx)))
            .trailing(emoji)
            .trailing(self.schedule_button(cx))
            .trailing(Some(send))
    }

    /// What the saved replies menu holds for this place and draft: a reply
    /// goes in at the cursor, and what is typed can be saved as one.
    fn saved_replies_items(&self, cx: &App) -> Vec<MenuItem> {
        let draft = self.composer.read(cx).value(cx);
        let composer = self.composer.downgrade();
        let editor = self.reply_editor.downgrade();
        saved_replies::menu_items(
            &draft,
            &self.reply_place(),
            move |text, window, cx| {
                composer
                    .update(cx, |composer, cx| {
                        composer.insert(&text, window, cx);
                        composer.focus(window, cx);
                    })
                    .ok();
            },
            move |slot, window, cx| {
                editor
                    .update(cx, |editor, cx| editor.open(slot, window, cx))
                    .ok();
            },
            cx,
        )
    }

    /// "Send and remind me if no reply", and when (#1601).
    fn send_and_remind_items(&self, heading: bool, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let view = cx.entity().downgrade();
        let mut items =
            crate::nudges::send_menu_items(Self::COMPOSER, heading, move |due, window, cx| {
                view.update(cx, |this, cx| {
                    this.remind_next = Some(due);
                    let text = this.composer.read(cx).value(cx);
                    this.send(text, window, cx)
                })
                .ok();
            });
        items.extend(self.more_sends(cx));
        items
    }

    /// The button of "Schedule message": the presets, a time of
    /// `teammate`'s morning, and "Custom time…". `None` while the server
    /// does not allow scheduling, unless it can wait here, `local`.
    fn schedule_menu(
        &self,
        enabled: bool,
        local: bool,
        teammate: Option<Box<UserProfile>>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let view = cx.entity().downgrade();
        crate::scheduled::composer_button(
            id!("{}.schedule", Self::COMPOSER),
            enabled,
            local,
            move |at, window, cx| {
                let pick = view.clone();
                let mut items = crate::scheduled::menu_items(
                    move |time, window, cx| {
                        pick.update(cx, |this, cx| match time {
                            Some(time) => this.schedule(time, window, cx),
                            None => this
                                .schedule_dialog
                                .update(cx, |dialog, cx| dialog.open(None, None, window, cx)),
                        })
                        .ok();
                    },
                    teammate.as_deref(),
                    cx,
                );
                view.update(cx, |this, cx| {
                    items.push(MenuItem::separator());
                    items.push(
                        MenuItem::submenu(
                            id!("{}.send-remind", Self::COMPOSER),
                            t!("nudge-send-and-remind"),
                            this.send_and_remind_items(false, cx),
                        )
                        .icon(LucideIcon::Clock),
                    );
                    this.more_schedules(&mut items, cx);
                    this.open_menu("composer.schedule", items, at, window, cx)
                })
                .ok();
            },
            cx,
        )
    }

    // Sending.

    /// The composer's files, for a post on its way. `None` holds it back
    /// until they are up, or while there is nothing to send.
    fn take_files(&mut self, typed: bool, cx: &mut Context<Self>) -> Option<Vec<PostFile>> {
        if self.tray.request_send(typed) != SendGate::Now {
            cx.notify();
            return None;
        }
        let files = self.tray.take().into_iter().map(PostFile::from_upload);
        Some(files.collect())
    }

    /// Empties the composer once `body` went; whether its link shows a
    /// preview.
    fn clear_sent(&mut self, body: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.clear_draft(window, cx);
        self._link_task = None;
        self.link.sent(body)
    }

    // The dialogs both have.

    /// Whether a dialog both have is open.
    fn shared_dialog_open(&self, cx: &App) -> bool {
        self.link_check.is_open()
            || self.source.is_open()
            || self.send_guard.is_open()
            || self.secret_check.is_open()
            || self.no_attachment.is_open()
            || self.duplicate.is_open()
            || self.private_link_check.is_open()
            || self.mistyped_check.is_open()
            || self.ticks.is_open()
            || self.delete.is_open()
            || self.file_rename.read(cx).handle.is_open()
            || self.reply_editor.read(cx).handle.is_open()
            || self.schedule_dialog.read(cx).is_open()
            || self.remind_dialog.read(cx).is_open()
            || self.links_dialog.read(cx).is_open()
    }

    fn shared_dialogs(&mut self, window: &mut Window, cx: &mut Context<Self>) -> [AnyElement; 11] {
        let held = |step: fn(&mut Self, SharedString, &mut Window, &mut Context<Self>)| {
            move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                if let Some(text) = this.held_send.take() {
                    step(this, text, window, cx);
                }
            }
        };
        let (name, detail) = self.guard_question(cx).unwrap_or_default();
        let file_rename = self.file_rename.read(cx).handle.clone();
        let rename_popup = dialog_popup(
            id!("{}.file-rename.popup", Self::VIEW),
            t!("file-rename-title"),
            cx,
        )
        .child(self.file_rename.clone());
        let reply_editor = self.reply_editor.read(cx).handle.clone();
        let reply_popup = dialog_popup(
            "saved-replies.editor.popup",
            t!("saved-replies-edit-title"),
            cx,
        )
        .child(self.reply_editor.clone());
        let asks = |ask: &str| SharedString::from(format!("{}.{ask}", Self::VIEW));
        let (typed, meant) = self.mistyped.clone().unwrap_or_default();
        let as_written = outline(asks("mistyped.as-written"), t!("chan-mistyped-as-written"))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.mistyped_check.close(window, cx);
                this.mistyped = None;
                held(Self::send_past_mistyped)(this, window, cx);
            }));
        [
            self.link_check
                .dialog(
                    &format!("{}.link-check", Self::VIEW),
                    |this| &mut this.link_check,
                    Self::open_post_link,
                    window,
                    cx,
                )
                .into_any_element(),
            crate::source_view::source_dialog(
                format!("{}.source", Self::VIEW).into(),
                &self.source,
                self.source_body.as_ref(),
                self.source_wide,
                window,
                cx,
            )
            .into_any_element(),
            // Names the channel by its own name, not one the user gave it.
            Confirm {
                id: asks("guard"),
                title: t!("chan-guard-title", channel = name.to_string()),
                detail,
                cancel: t!("chan-no-file-back"),
                action: t!("chan-guard-send"),
                ..Default::default()
            }
            .ask(
                &self.send_guard,
                window,
                cx,
                move |this: &mut Self, window, cx| match this.held_schedule.take() {
                    Some(at) => this.schedule_past_guard(at, window, cx),
                    None => held(Self::send_past_guard)(this, window, cx),
                },
            )
            .into_any_element(),
            Confirm {
                id: asks("secret"),
                title: t!("chan-secret-title"),
                detail: t!("chan-secret-description"),
                cancel: t!("chan-no-file-back"),
                action: t!("chan-no-file-send"),
                ..Default::default()
            }
            .ask(
                &self.secret_check,
                window,
                cx,
                move |this: &mut Self, window, cx| match this.held_schedule.take() {
                    Some(at) => this.schedule_unchecked(at, window, cx),
                    None => held(Self::send_past_secret)(this, window, cx),
                },
            )
            .into_any_element(),
            Confirm {
                id: asks("no-file"),
                title: t!("chan-no-file-title"),
                detail: t!("chan-no-file-description"),
                cancel: t!("chan-no-file-back"),
                action: t!("chan-no-file-send"),
                ..Default::default()
            }
            .ask(&self.no_attachment, window, cx, held(Self::send_checked))
            .into_any_element(),
            Confirm {
                id: asks("duplicate"),
                title: t!("chan-duplicate-title"),
                detail: t!("chan-duplicate-description"),
                cancel: t!("chan-no-file-back"),
                action: t!("chan-duplicate-send"),
                ..Default::default()
            }
            .ask(&self.duplicate, window, cx, held(Self::send_past_duplicate))
            .into_any_element(),
            Confirm {
                id: asks("private-link"),
                title: t!("chan-private-link-title"),
                detail: t!(
                    "chan-private-link-description",
                    place = self.private_link.clone().unwrap_or_default().to_string()
                ),
                cancel: t!("chan-no-file-back"),
                action: t!("chan-private-link-send"),
                ..Default::default()
            }
            .ask(
                &self.private_link_check,
                window,
                cx,
                held(Self::send_past_private_link),
            )
            .into_any_element(),
            // Use @… sends the message with the mention fixed, Send as
            // written sends it as it is, Go back keeps it in the composer.
            Confirm {
                id: asks("mistyped"),
                title: t!("chan-mistyped-title", name = meant.clone()),
                detail: t!("chan-mistyped-description", typed = typed),
                cancel: t!("chan-no-file-back"),
                action: t!("chan-mistyped-fix", name = meant),
                other: Some(as_written.into_any_element()),
                ..Default::default()
            }
            .ask(
                &self.mistyped_check,
                window,
                cx,
                |this: &mut Self, window, cx| {
                    let fix = this.mistyped.take();
                    if let (Some(text), Some((typed, meant))) = (this.held_send.take(), fix) {
                        let fixed = channel::fix_mention(&text, &typed, &meant);
                        this.send_past_mistyped(fixed.into(), window, cx);
                    }
                },
            )
            .into_any_element(),
            dialog(asks("file-rename"), &file_rename, rename_popup, window, cx).into_any_element(),
            dialog(
                "saved-replies.editor",
                &reply_editor,
                reply_popup,
                window,
                cx,
            )
            .into_any_element(),
            tick_tasks::dialog(self, window, cx).into_any_element(),
        ]
    }

    // "Select messages" (#1499): the posts picked to act on together.

    /// Picking starts with post `id`, and a click on a row picks or unpicks
    /// it.
    fn start_picking(&mut self, id: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.picking = Some(vec![id]);
        self.selection = None;
        // The composer goes while picking: Escape needs focus in the view.
        window.focus(&self.list_focus, cx);
        self.remeasure(cx);
    }

    /// Picking starts with every message from `id` to the newest.
    fn start_picking_to_newest(
        &mut self,
        id: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let picked = self.posts_from(&id);
        self.start_picking(id, window, cx);
        if !picked.is_empty() {
            self.picking = Some(picked);
        }
    }

    fn toggle_picked(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        let Some(picked) = self.picking.as_mut() else {
            return;
        };
        crate::fields::toggle(picked, id.clone());
        self.remeasure(cx);
    }

    /// Leaves picking for the composer.
    fn stop_picking(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.picking = None;
        self.remeasure(cx);
        self.composer
            .update(cx, |composer, cx| composer.focus(window, cx));
    }

    /// The posts picked, oldest first.
    fn picked_posts(&self) -> Vec<&Post> {
        let picked = self.picking.as_deref().unwrap_or_default();
        self.posts()
            .filter(|post| picked.contains(&post.id))
            .collect()
    }

    /// The picked messages quoted at the end of the composer (#1617).
    fn quote_picked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let quotes: Vec<String> = self
            .picked_posts()
            .into_iter()
            .filter(|post| channel::quotable(post))
            .map(|post| QuoteCopy::new(post, cx).text(None))
            .collect();
        if quotes.is_empty() {
            return;
        }
        let quotes = format!("{}\n\n", quotes.join("\n\n"));
        let existing = self.composer.read(cx).value(cx).to_string();
        let lead = channel::blank_line_after(&existing);
        // Cut short, a quote would misquote: say so and keep the draft.
        // The server counts characters, not bytes.
        let length = existing.chars().count() + lead.chars().count() + quotes.chars().count();
        if length > self.max_post_size() {
            cx.emit(PostEvent::Notice(t!("notice-quote-too-long")).into());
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

    /// Saves the picked messages that can be.
    fn save_picked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let posts: Vec<Post> = self
            .picked_posts()
            .into_iter()
            .filter(|post| {
                !post.saved
                    && post.status == PostStatus::Sent
                    && !matches!(post.kind, PostKind::System { .. })
            })
            .cloned()
            .collect();
        let key = "save message"; // i18n-ignore: an offline key
        if !posts.is_empty() && self.refused_offline(key, cx) {
            return;
        }
        for post in &posts {
            self.act_here(post, Act::Save, window, cx);
        }
        cx.emit(PostEvent::Notice(t!("notice-saved-picked", count = posts.len())).into());
        self.stop_picking(window, cx);
    }

    /// Copies a titled link to each picked message (#1627).
    fn copy_picked_links(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let links: Vec<(SharedString, String)> = self
            .picked_posts()
            .into_iter()
            .filter(|post| post.status == PostStatus::Sent)
            .map(|post| (post.id.clone(), channel::plain_text(&post.body)))
            .collect();
        if links.is_empty() {
            return;
        }
        cx.emit(PostEvent::CopyTitledLinks(links).into());
        self.stop_picking(window, cx);
    }

    /// Saves the picked messages as a file (#1692).
    fn save_picked_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(not(target_family = "wasm"))]
        {
            let posts: Vec<Post> = self.picked_posts().into_iter().cloned().collect();
            let saved = channel::save_picked_file(&posts, cx);
            cx.spawn(async move |this, cx| {
                if let Some(notice) = saved.await {
                    this.update(cx, |_, cx| cx.emit(PostEvent::Notice(notice).into()))
                        .ok();
                }
            })
            .detach();
        }
        self.stop_picking(window, cx);
    }

    fn copy_picked_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.copy_picked(false, window, cx);
    }

    fn copy_picked_markdown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.copy_picked(true, window, cx);
    }

    fn copy_picked(&mut self, markdown: bool, window: &mut Window, cx: &mut Context<Self>) {
        let posts: Vec<Post> = self.picked_posts().into_iter().cloned().collect();
        let text = channel::picked_text(&posts, markdown, cx);
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
        self.stop_picking(window, cx);
    }

    /// A button of [`Self::picking_bar`] that needs a message picked.
    fn picked_action(
        &self,
        part: &str,
        label: SharedString,
        run: fn(&mut Self, &mut Window, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> Button {
        outline_sm(id!("{}.picking.{part}", Self::VIEW), label)
            .disabled(self.picking.as_ref().is_none_or(Vec::is_empty))
            .on_click(cx.listener(move |this, _, window, cx| run(this, window, cx)))
    }

    /// The bar in place of the composer while picking messages.
    fn picking_bar(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let count = self.picking.as_ref()?.len();
        let theme = UiTheme::read(cx).clone();
        let bar = h_flex()
            .id(id!("{}.picking", Self::VIEW))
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
                    .text(style::BODY, theme.colors.foreground, &theme)
                    .child(t!("chan-picked", count = count)),
            )
            .child(
                Button::new(id!("{}.picking.quote", Self::VIEW))
                    .size(ButtonSize::Sm)
                    .disabled(count == 0)
                    .label(t!("chan-quote"))
                    .on_click(cx.listener(|this, _, window, cx| this.quote_picked(window, cx))),
            )
            .children(self.picking_actions(cx))
            .child(
                ghost_sm(id!("{}.picking.cancel", Self::VIEW), t!("chan-cancel"))
                    .on_click(cx.listener(|this, _, window, cx| this.stop_picking(window, cx))),
            );
        Some(bar)
    }

    // The image viewer.

    /// Opens the lightbox over `post`'s images at image `index`: its image
    /// files first, then the images its message links to.
    fn open_post_image(
        &mut self,
        post: &Post,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (items, images) = self.lightbox_images(post, cx);
        self.show_images(items, images, index, window, cx);
    }

    /// Opens the lightbox at the image `url` that `post` links to, among
    /// the post's other images. One still loading opens in the browser.
    fn open_linked_post_image(
        &mut self,
        post: &Post,
        url: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (items, images) = self.lightbox_images(post, cx);
        let linked = LightboxItem::Link(url.clone());
        match items.iter().position(|item| *item == linked) {
            Some(index) => self.show_images(items, images, index, window, cx),
            None => crate::browser::open(&url, cx),
        }
    }

    /// Who posted `post`, when and where, under its files in the lightbox
    /// and the PDF viewer.
    fn shared_caption(&self, post: &Post, cx: &App) -> SharedString {
        let caption = post_caption(post, cx);
        // As the official viewer says where the image was shared; a direct
        // or group message's name is only the people in it.
        if let Some(channel) = self.shared_in() {
            return format!(
                "{caption} · {}",
                t!("lightbox-shared-in", channel = channel.to_string())
            )
            .into();
        }
        caption
    }

    fn lightbox_images(&self, post: &Post, cx: &App) -> (Vec<LightboxItem>, Vec<LightboxImage>) {
        let caption = self.shared_caption(post, cx);
        let mut items = Vec::new();
        let mut images = file_images(&post.files, &caption, &mut items);
        for embed in &post.embeds {
            if let Embed::Image(image) = embed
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
        (items, images)
    }

    /// Opens the lightbox over `images` at the `index`th, and asks for the
    /// files among them at full size.
    fn show_images(
        &mut self,
        items: Vec<LightboxItem>,
        images: Vec<LightboxImage>,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if images.is_empty() {
            return;
        }
        let files: Vec<SharedString> = items
            .iter()
            .filter_map(|item| match item {
                LightboxItem::File(id) => Some(id.clone()),
                LightboxItem::Link(_) | LightboxItem::Upload(_) => None,
            })
            .collect();
        self.pdf = None;
        self._tray_preview = None;
        self.original_asked = None;
        self.lightbox_items = items;
        self.lightbox
            .update(cx, |lightbox, cx| lightbox.set_images(images, index, cx));
        self.lightbox_handle.open(window, cx);
        if !files.is_empty() {
            cx.emit(PostEvent::ViewImages(files).into());
        }
        cx.notify();
    }

    /// Sync fetched a file's full-size image; the lightbox swaps it in for
    /// the thumbnail while it shows that file.
    fn set_full_image(
        &mut self,
        file_id: &SharedString,
        image: Arc<gpui_kit::Image>,
        cx: &mut Context<Self>,
    ) {
        let Some(position) = self
            .lightbox_items
            .iter()
            .position(|item| *item == LightboxItem::File(file_id.clone()))
        else {
            return;
        };
        self.lightbox.update(cx, |lightbox, cx| {
            let mut images = lightbox.images().to_vec();
            if let Some(entry) = images.get_mut(position) {
                entry.source =
                    crate::decoded_images::source(&image, crate::decoded_images::Fit::Full);
                // In place, so a zoom made meanwhile stays.
                lightbox.replace_images(images, cx);
            }
        });
    }

    /// A right-click on the lightbox's image `index`: Copy image (a file's
    /// original, fetched if need be), then what the file or link offers.
    fn lightbox_menu(&self, view: &WeakEntity<Self>, index: usize, cx: &App) -> Vec<MenuItem> {
        let item = |part: &str, label: SharedString, icon: LucideIcon| {
            MenuItem::new(id!("{}.lightbox.{part}", Self::PREFIX), label).icon(icon)
        };
        let copy_image = || item("copy-image", t!("chan-copy-image"), LucideIcon::Image);
        match self.lightbox_items.get(index) {
            Some(LightboxItem::File(file)) => {
                let runs =
                    |item: MenuItem, run: fn(&mut Self, SharedString, &mut Context<Self>)| {
                        let (view, file) = (view.clone(), file.clone());
                        item.on_click(move |_, _, cx| {
                            view.update(cx, |this, cx| run(this, file.clone(), cx)).ok();
                        })
                    };
                let mut items = vec![runs(copy_image(), Self::copy_post_image)];
                if crate::priority::Features::read(cx).public_links {
                    let link = item("public-link", t!("chan-copy-public-link"), LucideIcon::Link);
                    items.push(runs(link, Self::copy_post_file_link));
                }
                let download = item("download", t!("chan-download"), LucideIcon::Download);
                items.push(runs(download, Self::open_post_file));
                items
            }
            Some(LightboxItem::Link(url)) => {
                let loaded =
                    self.posts()
                        .flat_map(|post| &post.embeds)
                        .find_map(|embed| match embed {
                            Embed::Image(image) if image.url == *url => image.loaded.clone(),
                            _ => None,
                        });
                let copy = loaded.map(|image| {
                    let view = view.clone();
                    copy_image().on_click(move |_, _, cx| {
                        let event = PostEvent::CopyLoadedImage(image.clone());
                        view.update(cx, |_, cx| cx.emit(event.into())).ok();
                    })
                });
                let (address, page) = (url.to_string(), url.clone());
                let copy_address = item(
                    "copy-address",
                    t!("chan-copy-image-address"),
                    LucideIcon::Link,
                )
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(address.clone()))
                });
                let open = item("open", t!("chan-open-in-browser"), LucideIcon::ExternalLink)
                    .on_click(move |_, _, cx| crate::browser::open(&page, cx));
                copy.into_iter().chain([copy_address, open]).collect()
            }
            Some(LightboxItem::Upload(_)) | None => Vec::new(),
        }
    }

    /// The lightbox, with Download for a file and Copy link and Open in
    /// browser for an image the message links to.
    fn lightbox(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Dialog {
        let host = id!("{}.lightbox", Self::VIEW);
        if !self.lightbox_handle.is_open() {
            // A closed viewer lets go of its PDF, and the pages of the GPU.
            self.pdf = None;
            return lightbox(host, &self.lightbox_handle, &self.lightbox, [], window, cx);
        }
        if let Some((viewer, _)) = &self.pdf {
            return pdf_viewer::dialog(host, &self.lightbox_handle, viewer, window, cx);
        }
        let theme = UiTheme::read(cx).clone();
        let button = |part: &str, label: SharedString, icon: LucideIcon| {
            Button::new(id!("{host}.{part}"))
                .size(ButtonSize::Icon)
                .variant(ButtonVariant::Ghost)
                .aria_label(label)
                .child(glyph(icon, 18., gpui_kit::white(), &theme))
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
            && let Some(LightboxItem::File(id)) = self.lightbox_items.get(index).cloned()
            && self.original_asked.as_ref() != Some(&id)
        {
            self.original_asked = Some(id.clone());
            cx.emit(PostEvent::ViewOriginal(id).into());
        }
        let actions = match self.lightbox_items.get(index).cloned() {
            Some(LightboxItem::File(id)) => {
                let link = id.clone();
                let public_link = crate::priority::Features::read(cx).public_links.then(|| {
                    button("public-link", t!("chan-copy-public-link"), LucideIcon::Link)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.copy_post_file_link(link.clone(), cx)
                        }))
                        .into_any_element()
                });
                let download = hook(
                    "lightbox-download",
                    button("open", t!("chan-download"), LucideIcon::Download).on_click(
                        cx.listener(move |this, _, _, cx| this.open_post_file(id.clone(), cx)),
                    ),
                );
                public_link.into_iter().chain([download]).collect()
            }
            Some(LightboxItem::Link(url)) => {
                let copy = url.clone();
                vec![
                    hook(
                        "lightbox-copy-link",
                        button("copy-link", t!("chan-copy-link"), LucideIcon::Link).on_click(
                            move |_, _, cx| {
                                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                                    copy.to_string(),
                                ));
                            },
                        ),
                    ),
                    hook(
                        "lightbox-browser",
                        button(
                            "browser",
                            t!("chan-open-in-browser"),
                            LucideIcon::ExternalLink,
                        )
                        .on_click(move |_, _, cx| crate::browser::open(&url, cx)),
                    ),
                ]
            }
            Some(LightboxItem::Upload(id)) if self.tray.renamable(&id) => vec![
                button("rename", t!("file-rename-title"), LucideIcon::Pencil)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.lightbox_handle.close(window, cx);
                        this.ask_new_name(&id, window, cx);
                    }))
                    .into_any_element(),
            ],
            Some(LightboxItem::Upload(_)) | None => Vec::new(),
        };
        lightbox(
            host,
            &self.lightbox_handle,
            &self.lightbox,
            actions,
            window,
            cx,
        )
    }
}

/// Who posted `post` and when, under its images in the lightbox.
pub(crate) fn post_caption(post: &Post, cx: &App) -> SharedString {
    format!(
        "{} · {}",
        post.author,
        ClockFormat::current(cx).format(post.time)
    )
    .into()
}

/// `files`' images for the lightbox, each under `caption`, noting each
/// file in `items`.
pub(crate) fn file_images(
    files: &[PostFile],
    caption: &SharedString,
    items: &mut Vec<LightboxItem>,
) -> Vec<LightboxImage> {
    files
        .iter()
        .filter_map(|file| {
            let image = file.image()?;
            items.push(LightboxItem::File(file.id.clone()));
            Some(
                LightboxImage::new(image, file.name.clone())
                    .dimensions(file.width, file.height)
                    .caption(caption.clone()),
            )
        })
        .collect()
}

/// What `keep` takes from each event `view` sends from now on.
#[cfg(test)]
pub(crate) fn heard<V: gpui_kit::EventEmitter<E>, E: 'static, T: 'static>(
    view: &Entity<V>,
    cx: &mut App,
    keep: impl Fn(&E) -> Option<T> + 'static,
) -> std::rc::Rc<std::cell::RefCell<Vec<T>>> {
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let kept = events.clone();
    cx.subscribe(view, move |_, event: &E, _| {
        kept.borrow_mut().extend(keep(event))
    })
    .detach();
    events
}

/// Draws the window with all that waits before and after it done.
#[cfg(test)]
pub(crate) fn draw(cx: &mut gpui_kit::VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
}

#[cfg(test)]
mod command_tests;
