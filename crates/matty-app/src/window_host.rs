//! What a window does for the channel and the thread it shows, the same in
//! the main window and in a pop-out or split pane ([`crate::popout`]).
//!
//! Both windows hear the same [`ChannelEvent`]s and [`RightPaneEvent`]s.
//! Most are answered from the window's own sync and shown in its own
//! toasts, whichever window it is: those are here. The few that differ, as
//! going somewhere else in Matty, each window answers itself.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{App, ClipboardItem, Context, Entity, Image, SharedString, Task, Window};
use matty_api::ChannelPatch;
use matty_sync::{Command, Request};

use crate::attachments::{AttachmentStatus, Downloads, FileDownload};
use crate::channel::{ChannelEvent, ChannelView, RemindAt};
use crate::embeds::send_props;
use crate::live::{ChannelUpdate, Live, TYPING_FOR, TypingLeft, Update, UploadJob};
use crate::main_window::PREVIEW_SERVER;
use crate::right_pane::{RightPaneContent, RightPaneEvent, RightPaneView};
use crate::send_online::Keep;
use crate::surface::{PostEvent, PostHost};
use crate::ui::toast::{Notice, ToastState};
use crate::{channel, main_window, nudges, preview, send_online, settings, t};

/// A message on its way out of a composer.
pub(crate) struct Outgoing<'a> {
    pub channel: String,
    /// The thread it replies in; empty for a message of its own.
    pub root: SharedString,
    pub text: &'a SharedString,
    pub files: &'a [SharedString],
    pub unfurl: bool,
    pub remind: Option<i64>,
    pub burn: bool,
    pub priority: Option<matty_api::models::PostPriority>,
}

/// An event came to a window that has no arm for it: [`WindowHost`] lists it
/// as the window's own, so this is a mistake there.
pub(crate) fn unanswered() {
    tracing::error!("a view asked for something its window doesn't answer");
}

/// Shows sync's change to the open channel's posts.
pub(crate) fn update_posts(
    view: &mut ChannelView,
    update: ChannelUpdate,
    window: &mut Window,
    cx: &mut Context<ChannelView>,
) {
    match update {
        ChannelUpdate::Replace(model) => view.set_model(Some(*model), window, cx),
        ChannelUpdate::Patch {
            removed,
            deleted,
            prepended,
            updated,
            appended,
        } => {
            // The composer's own "Sending…" rows give way to sync's copy
            // of the same send, which this patch carries.
            let local: Vec<SharedString> = view
                .model()
                .into_iter()
                .flat_map(|model| &model.posts)
                .filter(|post| post.id.starts_with("pending-"))
                .map(|post| post.id.clone())
                .collect();
            view.mark_deleted(&deleted, cx);
            view.remove_posts(&[local, removed].concat(), cx);
            for post in updated {
                view.update_post(post, cx);
            }
            if !prepended.is_empty() {
                view.prepend_posts(prepended, cx);
            }
            view.append_posts(appended, cx);
        }
    }
}

/// Fills the channel's files `pane` lists, while it still lists them.
pub(crate) fn show_files(
    pane: &Entity<RightPaneView>,
    files: Vec<crate::right_pane::FoundFile>,
    cx: &mut App,
) {
    pane.update(cx, |pane, cx| {
        let Some(RightPaneContent::ChannelFiles {
            channel_name,
            direct,
            ..
        }) = pane.content()
        else {
            return;
        };
        let content = RightPaneContent::ChannelFiles {
            channel_name: channel_name.clone(),
            direct: *direct,
            files: Some(files),
        };
        pane.set_content(Some(content), cx);
    });
}

/// Fills the search `pane` shows or goes Back to, while it is still that one.
pub(crate) fn show_search(
    pane: &Entity<RightPaneView>,
    model: crate::right_pane::SearchModel,
    window: &mut Window,
    cx: &mut App,
) {
    pane.update(cx, |pane, cx| pane.answer_search(model, window, cx));
}

/// A pane waiting on a PDF's bytes: the file, and what hands them over
/// (`None` when they can't be had).
pub(crate) type PdfWaiter = (
    SharedString,
    Box<dyn FnOnce(Option<Arc<[u8]>>, &mut Window, &mut App)>,
);

/// A window with its own sync, toasts, and a channel or thread.
pub(crate) trait WindowHost: Sized + 'static {
    /// This window's sync; `None` before sign-in and in the preview.
    fn live(&self) -> Option<&Live>;
    fn live_mut(&mut self) -> Option<&mut Live>;
    fn toasts(&self) -> &Entity<ToastState>;
    /// The account signed in here, for what the settings keep by account.
    fn account_key(&self, cx: &App) -> Option<String>;
    /// The channel `view` shows, which what it asks for is about.
    fn channel_of(&self, view: &Entity<ChannelView>, cx: &App) -> Option<SharedString>;
    /// The channel of a post sync doesn't know.
    fn fallback_channel(&self) -> Option<SharedString>;
    /// The file whose public link this window asked for.
    fn asked_public_link(&mut self) -> &mut Option<SharedString>;
    /// The panes waiting on a PDF this window fetches for its viewer.
    fn pdf_waiters(&mut self) -> &mut Vec<PdfWaiter>;

    /// Offline, refuses an action that needs the server and says so; `true`
    /// when refused (#163).
    fn refused_offline(&mut self, action: &'static str, cx: &mut Context<Self>) -> bool;
    /// "You're offline" and what did not happen.
    fn say_offline(&mut self, action: &'static str, cx: &mut Context<Self>);
    /// A link couldn't be copied.
    fn say_link_failed(&mut self, cx: &mut Context<Self>);
    /// A reminder was asked for without sync.
    fn remind_without_sync(&mut self, _at: RemindAt, _cx: &mut Context<Self>) {}
    /// Text was held or set aside from here: its timer and the Drafts list
    /// follow.
    fn text_kept(&mut self, cx: &mut Context<Self>);
    /// Before a message goes: the pending id it is held under for Undo, or
    /// an empty one.
    fn hold_send(&mut self, _send: &Outgoing<'_>, _cx: &mut Context<Self>) -> String {
        String::new()
    }
    /// The user changed something of the channel on screen.
    fn channel_changed(&mut self, _cx: &mut Context<Self>) {}

    fn show_update(&mut self, update: Update, window: &mut Window, cx: &mut Context<Self>);
    fn open_link(&mut self, url: SharedString, window: &mut Window, cx: &mut Context<Self>);
    fn mark_unread(&mut self, post: &str, cx: &mut Context<Self>);
    fn view_later(&mut self, window: &mut Window, cx: &mut Context<Self>);
    fn save_draft(&mut self, save: &crate::composer_draft::DraftSave, cx: &mut Context<Self>);
    fn save_edit(
        &mut self,
        post: &SharedString,
        text: &SharedString,
        file_ids: Option<Vec<String>>,
        uploads: &[SharedString],
        cx: &mut Context<Self>,
    );
    /// Hands a file's progress to the tray it came from.
    fn set_upload_status(
        &mut self,
        id: &str,
        status: AttachmentStatus,
        window: &mut Window,
        cx: &mut Context<Self>,
    );
    /// Who is typing in the channel, in the thread and elsewhere, for each
    /// where someone stopped.
    fn typing_ended(&mut self, left: TypingLeft, cx: &mut Context<Self>);
    fn typing_task(&mut self) -> &mut Option<Task<()>>;
    /// Tells the tray a file waits for the connection (#194).
    fn set_upload_queued(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>);
    /// Records where a download is and redraws the cards that show it.
    fn set_download(&mut self, file_id: SharedString, state: FileDownload, cx: &mut Context<Self>);

    /// "Reply and send to the channel" (#2029), once the reply went.
    fn also_reply_to(&mut self, name: &SharedString, reply: &Outgoing<'_>, cx: &mut Context<Self>);

    /// What only this window does on an event every window answers, before
    /// that answer.
    fn heed_channel_event(
        &mut self,
        _channel: Option<&SharedString>,
        _event: &ChannelEvent,
        _cx: &mut Context<Self>,
    ) {
    }
    /// An event each window answers its own way.
    fn own_channel_event(
        &mut self,
        view: &Entity<ChannelView>,
        event: &ChannelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    );
    fn own_pane_event(
        &mut self,
        pane: &Entity<RightPaneView>,
        event: &RightPaneEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    );

    /// Asks sync for `command`; without a session there is nobody to ask.
    fn send(&self, command: impl Into<Command>) {
        if let Some(live) = self.live() {
            live.send(command);
        }
    }

    /// Calls `ask` with sync; without a session there is nobody to ask.
    fn with_live(&self, ask: impl FnOnce(&Live)) {
        if let Some(live) = self.live() {
            ask(live);
        }
    }

    /// Asks sync for what `request` makes of `channel`.
    fn send_for<C: Into<Command>>(
        &self,
        channel: &Option<SharedString>,
        request: impl FnOnce(String) -> C,
    ) {
        if let (Some(live), Some(channel)) = (self.live(), channel) {
            live.send(request(channel.to_string()));
        }
    }

    /// Shows `notice`, over any other toast with the same `id`.
    fn show_notice(&self, id: impl Into<SharedString>, notice: Notice, cx: &mut Context<Self>) {
        self.toasts()
            .update(cx, |toasts, cx| toasts.push(id, notice, cx));
    }

    /// Says `text` for four seconds.
    fn say(&self, id: &'static str, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let notice = Notice::new(text).timeout(Duration::from_secs(4));
        self.show_notice(id, notice, cx);
    }

    /// Says `text` with Undo beside it.
    fn offer(
        &self,
        id: &'static str,
        text: SharedString,
        label: SharedString,
        seconds: u64,
        undo: impl Fn(&mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let notice = Notice::new(text)
            .action(label, move |_, cx| undo(cx))
            .timeout(Duration::from_secs(seconds));
        self.show_notice(id, notice, cx);
    }

    /// Puts `text` on the clipboard and says `done`.
    fn copy(&self, text: String, done: SharedString, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.say("copy-link", done, cx);
    }

    /// Copies `link` and says "Link copied", or says it couldn't.
    fn copy_found_link(&mut self, link: Option<String>, cx: &mut Context<Self>) {
        match link {
            Some(link) => self.copy(link, t!("notice-link-copied"), cx),
            None => self.say_link_failed(cx),
        }
    }

    /// A post's permalink, or the preview's stand-in.
    fn permalink(&self, post_id: &str) -> Option<String> {
        let link = self.live().and_then(|live| {
            let channel = live
                .post_channel(post_id)
                .or_else(|| self.fallback_channel().map(|id| id.to_string()))?;
            live.permalink(&channel, post_id)
        });
        link.or_else(|| {
            let server = PREVIEW_SERVER;
            preview::enabled().then(|| format!("{server}/matty/pl/{post_id}"))
        })
    }

    /// A post's permalink on its way to the clipboard. A private message's
    /// is remembered, to ask before it goes elsewhere (#2035). The link has
    /// the form the user picked (#2446).
    fn link_to_copy(&self, post_id: &str, cx: &mut Context<Self>) -> Option<String> {
        let link = settings::get(cx)
            .copied_links
            .form(self.permalink(post_id)?);
        let private = self.live().and_then(|live| {
            let channel = live
                .post_channel(post_id)
                .or_else(|| self.fallback_channel().map(|id| id.to_string()))?;
            let name = live.private_channel_name(&channel)?;
            Some((channel, name))
        });
        if let Some((channel, name)) = private {
            channel::remember_private_link(post_id, channel, name, cx);
        }
        Some(link)
    }

    /// Puts a post's permalink on the clipboard and says so (#133).
    fn copy_link(&mut self, post_id: &str, cx: &mut Context<Self>) {
        let link = self.link_to_copy(post_id, cx);
        self.copy_found_link(link, cx);
    }

    /// Puts a post's permalink on the clipboard as a Markdown link named
    /// by its first line.
    fn copy_titled_link(&mut self, post_id: &str, text: &str, cx: &mut Context<Self>) {
        let link = self
            .link_to_copy(post_id, cx)
            .map(|link| channel::titled_link(text, &link));
        self.copy_found_link(link, cx);
    }

    /// One titled link per line (#1627); none at all when any link is
    /// missing (offline), rather than half a list.
    fn copy_titled_links(&mut self, links: &[(SharedString, String)], cx: &mut Context<Self>) {
        let lines: Option<Vec<String>> = links
            .iter()
            .map(|(post, text)| {
                self.link_to_copy(post, cx)
                    .map(|link| channel::titled_link(text, &link))
            })
            .collect();
        match lines {
            Some(lines) => self.copy(lines.join("\n"), t!("notice-links-copied"), cx),
            None => self.say_link_failed(cx),
        }
    }

    fn copy_checklist(&mut self, items: &[crate::channel::ChecklistItem], cx: &mut Context<Self>) {
        match channel::checklist(items, |post| self.link_to_copy(post, cx)) {
            Some(text) => self.copy(text, t!("notice-checklist-copied"), cx),
            None => self.say_link_failed(cx),
        }
    }

    /// Puts a post on the clipboard as a quote with its source (#1530).
    /// Without a link (offline, say) the quote still names who and when.
    fn copy_quote(&mut self, quote: &crate::channel::QuoteCopy, cx: &mut Context<Self>) {
        let link = self.link_to_copy(&quote.post, cx);
        self.copy(quote.text(link.as_deref()), t!("notice-quote-copied"), cx);
    }

    /// Puts a channel's link on the clipboard and says so (#754).
    fn copy_channel_link(&mut self, channel_id: &str, cx: &mut Context<Self>) {
        let link = self
            .live()
            .and_then(|live| live.channel_link(channel_id))
            .or_else(|| {
                let server = PREVIEW_SERVER;
                preview::enabled().then(|| format!("{server}/matty/channels/{channel_id}"))
            })
            .map(|link| settings::get(cx).copied_links.form(link));
        self.copy_found_link(link, cx);
    }

    /// Opens a post Matty cannot draw in the web app (#104).
    fn open_in_browser(&mut self, post_id: &str, cx: &mut Context<Self>) {
        if let Some(link) = self.permalink(post_id) {
            crate::browser::open(&link, cx);
        }
    }

    /// Opens the user's new-issue link filled in from a post (#1876).
    fn open_issue(&mut self, post_id: &str, text: &str, cx: &mut Context<Self>) {
        let template = settings::get(cx).issue_link.clone();
        let link = self.permalink(post_id).unwrap_or_default();
        if let Some(url) = crate::issue_link::new_issue_url(&template, text, &link) {
            crate::browser::open(&url, cx);
        }
    }

    /// Asks the server to remind the user of a post, and says when.
    fn remind(&mut self, post_id: &str, at: RemindAt, cx: &mut Context<Self>) {
        let action = "set reminder"; // i18n-ignore: an action key
        if self.refused_offline(action, cx) {
            return;
        }
        let Some(live) = self.live() else {
            return self.remind_without_sync(at, cx);
        };
        live.remind(post_id, at);
        self.reminder_set(at, cx);
    }

    fn reminder_set(&mut self, at: RemindAt, cx: &mut Context<Self>) {
        self.say("reminder", crate::popout::reminder_notice(at, cx), cx);
    }

    /// An acknowledgement of `post` is on its way.
    fn acknowledged(&mut self, _post: &str) {}

    /// The user acknowledged a post, or took it back; sync shows it.
    fn acknowledge(&mut self, post: &SharedString, acknowledged: bool, cx: &mut Context<Self>) {
        let action = if acknowledged {
            "acknowledge"
        } else {
            "remove acknowledgement" // i18n-ignore: an action key
        };
        if !self.refused_offline(action, cx) {
            if acknowledged {
                self.acknowledged(post);
            }
            self.send(Command::Acknowledge {
                post_id: post.to_string(),
                acknowledged,
            });
        }
    }

    /// Copy image for a file: its original, at full resolution, now when
    /// Matty has it, else once sync has fetched it (`Update::copy_image`).
    /// The preview data has no server, so its picture is the file.
    fn copy_file_image(
        &mut self,
        file_id: &SharedString,
        preview: Option<Arc<Image>>,
        cx: &mut Context<Self>,
    ) {
        let image = match self.live_mut() {
            Some(live) => live.copy_original(file_id),
            None => preview,
        };
        if let Some(image) = image {
            self.copy_image(&image, cx);
        }
    }

    /// Puts `image` on the clipboard, or says it couldn't.
    fn copy_image(&self, image: &Arc<Image>, cx: &mut Context<Self>) {
        let toasts = self.toasts().downgrade();
        let failed = main_window::copy_image_failed;
        crate::post_row::copy_image(
            image,
            move |cx| {
                toasts.update(cx, failed).ok();
            },
            cx,
        );
    }

    /// Asks the server for a file's public link; it's copied when it comes.
    fn copy_public_link(&mut self, file_id: &SharedString, cx: &mut Context<Self>) {
        let action = "get a public link"; // i18n-ignore: an action key
        if self.live().is_none() || self.refused_offline(action, cx) {
            return;
        }
        *self.asked_public_link() = Some(file_id.clone());
        self.send(Request::FileLink {
            file_id: file_id.to_string(),
        });
    }

    /// Fetches a PDF for `view`'s viewer through sync's authenticated file
    /// path (as the lightbox's full-size images come), and hands it to
    /// `view` when it comes. The preview hands over its fixture.
    fn load_pdf<V: PostHost>(
        &mut self,
        view: &Entity<V>,
        file_id: &SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let waiting = view.downgrade();
        let file = file_id.clone();
        let give = move |bytes: Option<Arc<[u8]>>, window: &mut Window, cx: &mut App| {
            waiting
                .update(cx, |view, cx| view.set_pdf(&file, bytes, window, cx))
                .ok();
        };
        match self.live_mut() {
            Some(live) => {
                live.load_pdf(file_id);
                self.pdf_waiters().push((file_id.clone(), Box::new(give)));
            }
            None => give(crate::preview::pdf(file_id), window, cx),
        }
    }

    /// Saves a post's file to the download folder, or opens it when it is
    /// there already.
    fn download_file(&mut self, file_id: &SharedString, cx: &mut Context<Self>) {
        match Downloads::get(cx, file_id) {
            Some(FileDownload::Saved(path)) if path.exists() => {
                let path = path.clone();
                main_window::open_download(&path, cx);
            }
            _ => self.start_download(file_id, cx),
        }
    }

    /// Asks sync for a file, unless it is on its way already (#151).
    fn start_download(&mut self, file_id: &SharedString, cx: &mut Context<Self>) {
        if let Some(FileDownload::Downloading { .. }) = Downloads::get(cx, file_id) {
            return;
        }
        let Some(live) = self.live() else {
            return;
        };
        let Some(name) = live.file_name(file_id) else {
            tracing::warn!(%file_id, "no such file on screen");
            return;
        };
        let folder = main_window::download_folder(settings::get(cx).download_folder.clone());
        crate::attachments::RecentDownloads::started(cx, file_id.clone(), name.clone().into());
        live.send(Command::Download {
            file_id: file_id.to_string(),
            folder,
            name,
        });
        let starting = FileDownload::Downloading {
            received: 0,
            total: None,
        };
        self.set_download(file_id.clone(), starting, cx);
    }

    /// Downloads `file_id` without opening it, or shows it in its folder
    /// when it is saved already.
    fn save_file(&mut self, file_id: &SharedString, cx: &mut Context<Self>) {
        if main_window::starts_save(file_id, cx) {
            self.download_file(file_id, cx);
        }
    }

    fn cancel_upload(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        let outbox = self.outbox_dir(cx);
        if let Some(live) = self.live_mut() {
            // A file that went with its post is sync's.
            if live.upload_job(id).is_some() {
                crate::attachments::drop_kept(outbox.as_deref(), id);
            }
            live.cancel_upload(id);
        }
    }

    /// Where this account's copies of files added while offline are.
    fn outbox_dir(&self, cx: &App) -> Option<std::path::PathBuf> {
        let database = matty_sync::database_path_for_key(&self.account_key(cx)?)?;
        Some(matty_sync::outbox_dir(&database))
    }

    fn retry_upload(&mut self, id: &SharedString, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(job) = self.live().and_then(|live| live.upload_job(id)) {
            self.start_upload(id.clone(), job, window, cx);
        }
    }

    /// Hands a tray file to sync, which reports progress back through
    /// [`Live`].
    fn start_upload(
        &mut self,
        id: SharedString,
        job: UploadJob,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let outbox = self.outbox_dir(cx);
        let Some(live) = self.live_mut() else {
            return;
        };
        live.track_upload(&id, job.clone());
        if live.is_offline() {
            // Offline: the file waits here and goes with its post through
            // the outbox, or uploads when the connection is back (#194).
            // Keeping it can copy the whole file, so not on this thread.
            cx.spawn_in(window, async move |this, cx| {
                let (dir, file, copied) = (outbox.clone(), id.clone(), job.clone());
                let kept = cx
                    .background_executor()
                    .spawn(async move {
                        crate::attachments::keep_for_outbox(
                            dir.as_deref(),
                            &file,
                            &copied.name,
                            &copied.source,
                        )
                    })
                    .await;
                this.update_in(cx, |this, window, cx| {
                    let live = this.live_mut();
                    let Some((live, now)) =
                        live.and_then(|live| live.upload_job(&id).map(|now| (live, now)))
                    else {
                        // Removed from the tray while it was being copied.
                        crate::attachments::drop_kept(outbox.as_deref(), &id);
                        return;
                    };
                    // Renamed meanwhile: that name is being kept too.
                    if now.name != job.name {
                        return;
                    }
                    if !live.is_offline() {
                        this.start_upload(id, job, window, cx);
                        return;
                    }
                    match kept {
                        Ok(path) => {
                            live.queue_upload(&id, path);
                            this.set_upload_queued(&id, window, cx);
                        }
                        Err(error) => {
                            tracing::warn!(%error, "could not keep a file to upload later");
                            this.set_upload_status(&id, AttachmentStatus::Failed, window, cx);
                        }
                    }
                })
                .ok();
            })
            .detach();
            return;
        }
        crate::attachments::drop_kept(outbox.as_deref(), &id);
        cx.spawn(async move |this, cx| {
            // A pasted picture's bytes are copied, and a bitmap compressed,
            // so off the UI thread.
            let (contents, file_name) = cx
                .background_executor()
                .spawn(async move {
                    let (source, name) = job.source.compressed(job.name);
                    (source.contents(), name)
                })
                .await;
            this.update(cx, |this, _| {
                // Removed from the tray meanwhile.
                let Some(live) = this.live().filter(|live| live.upload_job(&id).is_some()) else {
                    return;
                };
                live.send(Command::Upload {
                    upload_id: id.to_string(),
                    channel_id: job.channel_id,
                    file_name,
                    contents,
                });
            })
            .ok();
        })
        .detach();
    }

    /// Clears typing notices once they run out, checking again while
    /// anyone is left.
    fn expire_typing_later(&mut self, cx: &mut Context<Self>) {
        *self.typing_task() = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TYPING_FOR / 2).await;
                let left = this.update(cx, |this, cx| {
                    let live = this.live_mut()?;
                    let ended = live.expire_typing(web_time::Instant::now());
                    let left = live.is_typing();
                    this.typing_ended(ended, cx);
                    Some(left)
                });
                if !matches!(left, Ok(Some(true))) {
                    break;
                }
            }
        }));
    }

    /// Keeps text `view`'s composer let go of, for `view`'s channel, or
    /// puts it back.
    fn keep_text(
        &mut self,
        view: &Entity<ChannelView>,
        text: &SharedString,
        how: Keep,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let account = self.account_key(cx);
        let live = self.live();
        if let Some(notice) = send_online::keep(view, text, how, account, live, window, cx) {
            self.say("kept-text", notice, cx);
        }
        self.text_kept(cx);
    }

    /// Keeps `text` until `at`, and once more each of the next weeks, `weeks`
    /// in all (#1784).
    fn keep_until(
        &mut self,
        view: &Entity<ChannelView>,
        text: &SharedString,
        (at, weeks): (i64, u8),
        priority: &Option<matty_api::models::PostPriority>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Nowhere to keep them puts the text back, once.
        let weeks = if self.account_key(cx).is_some() {
            weeks
        } else {
            1
        };
        if send_online::full(usize::from(weeks), cx) {
            view.update(cx, |view, cx| {
                view.put_back_held(text, priority.as_ref(), window, cx)
            });
            let notice = t!("notice-too-many-held", max = send_online::MAX);
            return self.say("kept-text", notice, cx);
        }
        for time in crate::scheduled::weekly(at, weeks) {
            let how = Keep::Until(time, priority.clone());
            self.keep_text(view, text, how, window, cx);
        }
    }

    /// Asks for `url`'s preview while composing; `show` takes the demo
    /// data's, which has no server to ask.
    fn preview_link(
        &self,
        url: &SharedString,
        cx: &mut Context<Self>,
        show: impl FnOnce(Option<crate::embeds::LinkCard>, &mut Context<Self>),
    ) {
        match self.live() {
            Some(live) if live.link_previews() => live.send(Command::LoadLinkPreview {
                url: url.to_string(),
            }),
            // The server makes no previews.
            Some(_) => {}
            None if preview::enabled() => show(preview::link_card(url), cx),
            None => {}
        }
    }

    /// The mistyped mention check (#1853) needs the whole member list:
    /// asks for it once as a mention is typed in `view`.
    fn ask_members<V: PostHost>(&self, view: &Entity<V>, cx: &mut Context<Self>) {
        let place = view.read(cx).place_ids();
        if place != view.read(cx).members_asked
            && let (Some((channel, _)), Some(live)) = (&place, self.live())
            && live.ask_member_names(channel)
        {
            view.update(cx, |view, _| view.members_asked = place);
        }
    }

    fn suggest_people(&self, term: &SharedString, channel_id: Option<String>) {
        if let Some(live) = self.live() {
            live.send(Request::SuggestPeople {
                term: term.to_string(),
                team_id: live.team().map(str::to_string),
                channel_id,
            });
        }
    }

    /// Sends a message, armed to remind the user when no one replies.
    fn send_post(&mut self, send: &Outgoing<'_>, cx: &mut Context<Self>) {
        let mut pending = self.hold_send(send, cx);
        // A reminder needs the id the message goes with.
        if let (Some(due), Some(live)) = (send.remind, self.live()) {
            if pending.is_empty() {
                pending = live
                    .me_user()
                    .map(|me| nudges::pending_id(&me.id))
                    .unwrap_or_default();
            }
            if !pending.is_empty() {
                nudges::arm_pending(&pending, &send.channel, &send.root, send.text, due, cx);
            }
        }
        let Some(live) = self.live_mut() else {
            return;
        };
        let (file_ids, local_files) = live.take_files(send.files);
        live.send(Command::SendPost {
            pending_post_id: pending,
            channel_id: send.channel.clone(),
            root_id: send.root.to_string(),
            message: send.text.to_string(),
            file_ids,
            local_files,
            props: send_props(send.unfurl),
            kind: if send.burn {
                "burn_on_read".into()
            } else {
                String::new()
            },
            priority: send.priority.clone().map(Box::new),
        });
    }

    fn react(&self, post: &SharedString, emoji: &str) {
        self.send(Command::ToggleReaction {
            post_id: post.to_string(),
            emoji_name: crate::transcript::emoji_name(emoji),
        });
    }

    fn delete(&self, post: &SharedString, cx: &mut Context<Self>) {
        if let Some(live) = self.live() {
            live.send(crate::held_deletes::delete_command(
                post,
                live.post_is_mine(post),
                cx,
            ));
        }
    }

    fn retry(&self, post: &SharedString) {
        self.send(Command::Retry {
            pending_post_id: post.to_string(),
        });
    }

    fn discard(&self, post: &SharedString, cx: &mut Context<Self>) {
        nudges::cancel(post, cx);
        self.send(Command::Discard {
            pending_post_id: post.to_string(),
        });
    }

    fn remove_link_preview(&self, post: &SharedString) {
        self.send(Request::RemoveLinkPreview {
            post_id: post.to_string(),
        });
    }

    /// Does what `act` asks of sync and shows what that changed.
    fn act(
        &mut self,
        act: impl FnOnce(&mut Live) -> Update,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(live) = self.live_mut() {
            let update = act(live);
            self.show_update(update, window, cx);
        }
    }

    fn patch_channel(&self, channel: &Option<SharedString>, patch: ChannelPatch) {
        self.send_for(channel, |channel_id| Request::PatchChannel {
            channel_id,
            patch,
        });
    }

    /// What the last change means for the uploads, copies and links this
    /// window asked for, and what the server refused it.
    fn apply_answers(&mut self, update: &mut Update, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((channel, names)) = update.member_names.take() {
            cx.default_global::<channel::MemberNames>()
                .0
                .insert(channel, names);
        }
        for (file, bytes) in std::mem::take(&mut update.pdfs) {
            let (now, later) = std::mem::take(self.pdf_waiters())
                .into_iter()
                .partition::<Vec<_>, _>(|(waits_for, _)| *waits_for == file);
            *self.pdf_waiters() = later;
            for (_, give) in now {
                give(bytes.clone(), window, cx);
            }
        }
        if let Some(image) = update.copy_image.take() {
            self.copy_image(&image, cx);
        }
        if update.copy_failed {
            self.toasts().update(cx, main_window::copy_image_failed);
        }
        if let Some((id, status)) = update.upload.take() {
            self.set_upload_status(&id, status, window, cx);
        }
        for id in std::mem::take(&mut update.resume_uploads) {
            if let Some(job) = self.live().and_then(|live| live.upload_job(&id)) {
                self.set_upload_status(&id, AttachmentStatus::Uploading(0.), window, cx);
                self.start_upload(id, job, window, cx);
            }
        }
        if let Some(action) = update.offline_refused.take() {
            self.say_offline(action, cx);
        }
        if let Some(text) = update.refused.take() {
            let notice = crate::offline::refused_toast(text.clone(), update.unsaved_edit.take());
            self.show_notice(format!("error.{text}"), notice, cx);
        }
        if let Some((file_id, link)) = update.public_link.take()
            && self.asked_public_link().as_deref() == Some(file_id.as_str())
        {
            *self.asked_public_link() = None;
            self.copy_found_link(Some(link), cx);
        }
        if let Some((url, external)) = update.navigate.take() {
            if external && crate::links::opens_directly(&url) {
                crate::browser::open(&url, cx);
            } else {
                self.open_link(url, window, cx);
            }
        }
    }

    /// What the channel and the thread pane both ask for about a message or
    /// the composer in `view`, for `channel`. False leaves it to the window
    /// itself.
    fn post_event<V: PostHost>(
        &mut self,
        view: &Entity<V>,
        channel: Option<String>,
        event: &PostEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // No `_` arm: a new event is decided here before it builds.
        match event {
            PostEvent::Notice(text) => self.say("channel-notice", text.clone(), cx),
            PostEvent::Offline(action) => self.say_offline(action, cx),
            PostEvent::CopyLink(post) => self.copy_link(post, cx),
            PostEvent::CopyTitledLink { post, text } => self.copy_titled_link(post, text, cx),
            PostEvent::CopyTitledLinks(links) => self.copy_titled_links(links, cx),
            PostEvent::CopyQuote(quote) => self.copy_quote(quote, cx),
            PostEvent::OpenIssue { post, text } => self.open_issue(post, text, cx),
            PostEvent::OpenLink(url) => self.open_link(url.clone(), window, cx),
            PostEvent::OpenInBrowser(post) => self.open_in_browser(post, cx),
            PostEvent::MarkUnread(post) => self.mark_unread(post, cx),
            PostEvent::Remind { post, at } => self.remind(post, *at, cx),
            PostEvent::Acknowledge { post, acknowledged } => {
                self.acknowledge(post, *acknowledged, cx)
            }
            PostEvent::SuggestPeople(term) => {
                self.ask_members(view, cx);
                self.suggest_people(term, channel)
            }
            PostEvent::App(ask) => self.with_live(|live| live.run_app(ask)),
            PostEvent::ProfileShown(user_id) => {
                self.with_live(|live| live.want_profile_attributes(user_id))
            }
            PostEvent::OpenFile(id) => self.download_file(id, cx),
            PostEvent::SaveFile(id) => self.save_file(id, cx),
            PostEvent::ViewPdf(id) => self.load_pdf(view, id, window, cx),
            PostEvent::CopyPublicLink(id) => self.copy_public_link(id, cx),
            PostEvent::CopyImage { file, preview } => {
                self.copy_file_image(file, preview.clone(), cx)
            }
            PostEvent::CopyLoadedImage(image) => self.copy_image(image, cx),
            PostEvent::ViewImages(ids) => {
                for (id, image) in self
                    .live()
                    .into_iter()
                    .flat_map(|live| live.full_images(ids))
                {
                    view.update(cx, |view, cx| view.set_full_image(&id, image, cx));
                }
            }
            PostEvent::ViewOriginal(id) => {
                let ids = std::slice::from_ref(id);
                for (id, image) in self
                    .live()
                    .into_iter()
                    .flat_map(|live| live.original_images(ids))
                {
                    view.update(cx, |view, cx| view.set_full_image(&id, image, cx));
                }
            }
            PostEvent::SaveDraft(save) => self.save_draft(save, cx),
            PostEvent::PreviewLink(url) => self.preview_link(url, cx, |card, cx| {
                view.update(cx, |view, cx| view.set_link_preview(url, card, cx))
            }),
            PostEvent::Upload { id, name, source } => {
                if let Some(channel) = channel {
                    let job = UploadJob::new(channel, name.to_string(), source.clone());
                    self.start_upload(id.clone(), job, window, cx);
                }
            }
            PostEvent::CancelUpload(id) => self.cancel_upload(id, cx),
            PostEvent::RetryUpload(id) => self.retry_upload(id, window, cx),
            PostEvent::Retry(post) => self.retry(post),
            PostEvent::SaveEdit {
                post,
                text,
                file_ids,
                uploads,
            } => self.save_edit(post, text, file_ids.clone(), uploads, cx),
            PostEvent::Delete(post) => self.delete(post, cx),
            PostEvent::Discard(post) => self.discard(post, cx),
            PostEvent::ToggleReaction { post, emoji } => self.react(post, emoji),
            PostEvent::RemoveLinkPreview(post) => self.remove_link_preview(post),
            PostEvent::PostAction(choice) => {
                self.act(|live| live.run_post_action(choice), window, cx)
            }
            PostEvent::DismissEphemeral(post) => {
                self.act(|live| live.dismiss_ephemeral(post), window, cx)
            }
            // Going somewhere else in Matty: each window does its own.
            PostEvent::OpenScheduled
            | PostEvent::Forward(_)
            | PostEvent::MoveThread(_)
            | PostEvent::MoveMine(_)
            | PostEvent::Flag(_)
            | PostEvent::Burn(_)
            | PostEvent::OpenEditHistory(_)
            | PostEvent::AddToChannel(_)
            | PostEvent::OpenDirect { .. }
            | PostEvent::ReplyPrivately { .. }
            | PostEvent::ViewProfile(_)
            | PostEvent::Slash(_) => return false,
        }
        true
    }

    /// What a channel view asks for, about the channel it shows.
    fn channel_event(
        &mut self,
        view: &Entity<ChannelView>,
        event: &ChannelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let here = self.channel_of(view, cx);
        self.heed_channel_event(here.as_ref(), event, cx);
        // No `_` arm: a new event is decided here before it builds.
        match event {
            ChannelEvent::Post(post) => {
                let channel = here.as_ref().map(ToString::to_string);
                if !self.post_event(view, channel, post, window, cx) {
                    self.own_channel_event(view, event, window, cx);
                }
            }
            ChannelEvent::HoldForOnline { text, priority } => {
                self.keep_text(view, text, Keep::Online(priority.clone()), window, cx)
            }
            ChannelEvent::HoldUntil {
                text,
                at,
                priority,
                weeks,
            } => self.keep_until(view, text, (*at, *weeks), priority, window, cx),
            ChannelEvent::SetDraftAside(text) => {
                self.keep_text(view, text, Keep::Aside, window, cx)
            }
            ChannelEvent::CancelHeld => {
                if let Some(channel) = &here {
                    send_online::drop_newest(channel, cx);
                }
            }
            ChannelEvent::CopyChannelLink => {
                if let Some(channel) = &here {
                    self.copy_channel_link(channel, cx);
                }
            }
            ChannelEvent::MoveToCategory(category_id) => {
                self.send_for(&here, |channel_id| Command::MoveToCategory {
                    channel_ids: vec![channel_id],
                    category_id: category_id.to_string(),
                });
            }
            ChannelEvent::Send {
                text,
                files,
                unfurl,
                priority,
                burn,
                remind,
            } => {
                if let Some(channel) = &here {
                    let send = Outgoing {
                        channel: channel.to_string(),
                        root: SharedString::default(),
                        text,
                        files,
                        unfurl: *unfurl,
                        remind: *remind,
                        burn: *burn,
                        priority: priority.clone(),
                    };
                    self.send_post(&send, cx);
                }
            }
            ChannelEvent::Typing { root } => {
                // The user may have asked not to show others when they type.
                if settings::get(cx).send_typing {
                    self.send_for(&here, |channel_id| Command::Typing {
                        channel_id,
                        parent_id: root.as_ref().map(ToString::to_string).unwrap_or_default(),
                    });
                }
            }
            ChannelEvent::Rename { name, url } => {
                let patch = ChannelPatch {
                    display_name: Some(name.to_string()),
                    name: url.as_ref().map(ToString::to_string),
                    ..Default::default()
                };
                self.patch_channel(&here, patch);
                self.channel_changed(cx);
            }
            ChannelEvent::SetHeader(text) => {
                let patch = ChannelPatch {
                    header: Some(text.to_string()),
                    ..Default::default()
                };
                self.patch_channel(&here, patch);
                self.channel_changed(cx);
            }
            ChannelEvent::SetPurpose(text) => {
                let patch = ChannelPatch {
                    purpose: Some(text.to_string()),
                    ..Default::default()
                };
                self.patch_channel(&here, patch);
                self.channel_changed(cx);
            }
            ChannelEvent::SetBanner(banner) => {
                let patch = ChannelPatch {
                    banner_info: Some(banner.clone()),
                    ..Default::default()
                };
                self.patch_channel(&here, patch);
                self.channel_changed(cx);
            }
            ChannelEvent::SetNotifications {
                muted,
                notifications,
            } => {
                self.send_for(&here, |channel_id| Request::SetChannelNotifications {
                    channel_id,
                    props: crate::live::notify_props(*muted, notifications),
                });
                self.channel_changed(cx);
            }
            ChannelEvent::AddMembers(people) => {
                self.send_for(&here, |channel_id| Request::AddMembers {
                    channel_id,
                    user_ids: people.iter().map(|p| p.user_id.to_string()).collect(),
                });
                self.channel_changed(cx);
            }
            ChannelEvent::FindNonMembers => {
                if let (Some(live), Some(channel)) = (self.live(), &here) {
                    live.find_non_members(channel);
                }
            }
            ChannelEvent::GroupMembers(group_id) => self.send(Request::GroupMembers {
                group_id: group_id.clone(),
            }),
            // The page comes back through Live as a prepend and a
            // `ChangeSet::History` (#352).
            ChannelEvent::NearTop => {
                self.send_for(&here, |channel_id| Command::LoadOlder { channel_id })
            }
            ChannelEvent::NearBottom => {
                self.send_for(&here, |channel_id| Command::LoadNewer { channel_id })
            }
            ChannelEvent::LoadAgain => self.with_live(|live| live.load_again()),
            ChannelEvent::JumpMissing(post) => {
                self.send_for(&here, |channel_id| Command::LoadAround {
                    channel_id,
                    post_id: post.to_string(),
                })
            }
            ChannelEvent::JumpLatest => {
                self.send_for(&here, |channel_id| Command::LoadLatest { channel_id })
            }
            ChannelEvent::JumpToDate {
                days,
                time_zone_offset,
            } => {
                if let (Some(live), Some(channel)) = (self.live(), &here) {
                    let team_id = live.team_of(channel).or(live.team()).unwrap_or_default();
                    live.send(Request::JumpToDate {
                        team_id: team_id.to_string(),
                        channel_id: channel.to_string(),
                        days: days.clone(),
                        time_zone_offset: *time_zone_offset,
                        collapsed_threads: live.threads_collapsed(),
                    });
                }
            }
            ChannelEvent::Unarchive => {
                self.send_for(&here, |channel_id| Request::UnarchiveChannel { channel_id })
            }
            ChannelEvent::ConvertToPrivate => {
                self.send_for(&here, |channel_id| Request::SetChannelPrivacy {
                    channel_id,
                    private: true,
                })
            }
            ChannelEvent::ConvertToPublic => {
                self.send_for(&here, |channel_id| Request::SetChannelPrivacy {
                    channel_id,
                    private: false,
                })
            }
            ChannelEvent::FindCommonTeams => {
                self.send_for(&here, |channel_id| Request::CommonTeams { channel_id })
            }
            ChannelEvent::ConvertGroup { name, team_id } => {
                self.send_for(&here, |channel_id| Request::ConvertGroup {
                    channel_id,
                    team_id: team_id.to_string(),
                    name: matty_api::channel_handle(name),
                    display_name: name.to_string(),
                })
            }
            ChannelEvent::Bookmark(ask) => self.with_live(|live| live.bookmark(ask)),
            // Checked again after a moment: a channel can show its end for
            // a frame before it scrolls to its New messages line.
            ChannelEvent::ReachedNewest => self.view_later(window, cx),
            ChannelEvent::SaveFile(id) => self.save_file(id, cx),
            ChannelEvent::ToggleSave(post) => {
                if let Some(live) = self.live_mut() {
                    let saved = !live.is_saved(post);
                    live.set_saved(post, saved);
                }
            }
            ChannelEvent::TogglePin(post) => {
                // The view has already flipped the post.
                let pinned = view
                    .read(cx)
                    .model()
                    .and_then(|model| model.posts.iter().find(|shown| shown.id == *post))
                    .map(|shown| shown.pinned);
                if let (Some(live), Some(pinned)) = (self.live_mut(), pinned) {
                    live.set_pinned(post, pinned);
                }
            }
            ChannelEvent::ToggleFollow { post, following } => {
                self.with_live(|live| live.follow_thread(post, *following))
            }
            ChannelEvent::OpenThread(_)
            | ChannelEvent::PrepareThread(_)
            | ChannelEvent::OpenThreadWindow(_)
            | ChannelEvent::ReplyWith { .. }
            | ChannelEvent::OpenPinned
            | ChannelEvent::OpenFiles
            | ChannelEvent::OpenInfo
            | ChannelEvent::OpenPermalink { .. }
            | ChannelEvent::OpenNextUnread
            | ChannelEvent::SendHeldNow
            | ChannelEvent::SearchHere
            | ChannelEvent::SearchMineHere
            | ChannelEvent::SearchMentionsHere
            | ChannelEvent::SearchDay(_)
            | ChannelEvent::ThreadsHere
            | ChannelEvent::SavedHere
            | ChannelEvent::CreateLike
            | ChannelEvent::PickAlsoSend
            | ChannelEvent::AlsoSend { .. }
            | ChannelEvent::ManageMembers
            | ChannelEvent::SetMuted(_)
            | ChannelEvent::MuteFor(_)
            | ChannelEvent::NewCategory
            | ChannelEvent::SwapPanes
            | ChannelEvent::ClosePane
            | ChannelEvent::Schedule { .. }
            | ChannelEvent::WantChannels
            | ChannelEvent::ToggleFavorite(_)
            | ChannelEvent::ExtendGroup(_)
            | ChannelEvent::InvitePeople
            | ChannelEvent::MarkRead
            | ChannelEvent::Leave
            | ChannelEvent::Archive
            | ChannelEvent::Close
            | ChannelEvent::ForwardMany(_)
            | ChannelEvent::MoveIntoThread { .. }
            | ChannelEvent::NotifyOnly(..)
            | ChannelEvent::RemindAbout(..) => self.own_channel_event(view, event, window, cx),
        }
    }

    /// What a thread or listing pane asks for.
    fn pane_event(
        &mut self,
        pane: &Entity<RightPaneView>,
        event: &RightPaneEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The channel of the thread the pane shows, which its composer and
        // tray belong to: Threads can keep one thread on screen for a moment
        // while sync opens the next (`threads::PendingThread`).
        let thread_channel = match pane.read(cx).content() {
            Some(RightPaneContent::Thread(thread)) => Some(thread.channel_id.to_string()),
            _ => self.live().and_then(Live::thread_channel),
        };
        // No `_` arm: a new event is decided here before it builds.
        match event {
            RightPaneEvent::Post(post) => {
                if !self.post_event(pane, thread_channel, post, window, cx) {
                    self.own_pane_event(pane, event, window, cx);
                }
            }
            RightPaneEvent::WaitingPutAway(root) => {
                let root = root.clone();
                self.offer(
                    "waiting-put-away",
                    t!("notice-waiting-put-away"),
                    t!("notice-undo"),
                    6,
                    move |cx| crate::right_pane::set_waiting_shown(&root, true, cx),
                    cx,
                );
            }
            RightPaneEvent::MentionsHandled(ids) => {
                let ids = ids.clone();
                self.offer(
                    "mentions-handled",
                    t!("pane-mentions-handled-all", count = ids.len()),
                    t!("pane-undo"),
                    8,
                    move |cx| crate::saved_done::set_mentions(&ids, false, cx),
                    cx,
                );
            }
            RightPaneEvent::CopyThreadEmails { ids, partial } => {
                let Some(live) = self.live() else {
                    return;
                };
                let found = main_window::thread_emails(live, ids);
                if !found.0.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(found.0.join(", ")));
                }
                let text = main_window::thread_emails_notice(&found, *partial);
                self.say("channel-notice", text, cx);
            }
            RightPaneEvent::MentionPeople { ids, partial } => {
                let Some(live) = self.live() else {
                    return;
                };
                let notice = match main_window::thread_mentions(live, ids) {
                    Some((text, cut)) => {
                        pane.update(cx, |pane, cx| pane.append_to_reply(&text, window, cx));
                        if cut {
                            Some(t!("notice-mention-cut"))
                        } else {
                            partial.then(|| t!("notice-mention-loaded"))
                        }
                    }
                    None => Some(t!("notice-mention-nobody")),
                };
                if let Some(text) = notice {
                    self.say("channel-notice", text, cx);
                }
            }
            RightPaneEvent::CopyChecklist(items) => self.copy_checklist(items, cx),
            RightPaneEvent::CopyChannelLink(id) => self.copy_channel_link(id, cx),
            RightPaneEvent::ReadThread(root) => self.with_live(|live| live.read_thread(root)),
            RightPaneEvent::SuggestAuthors(term) => self.suggest_people(term, None),
            RightPaneEvent::Unarchive(id) => self.send(Request::UnarchiveChannel {
                channel_id: id.to_string(),
            }),
            RightPaneEvent::SetChannelAdmin {
                channel_id,
                user_id,
                admin,
            } => self.with_live(|live| live.set_channel_admin(channel_id, user_id, *admin)),
            RightPaneEvent::LoadMembers(channel_id) => {
                self.with_live(|live| live.load_members(channel_id))
            }
            RightPaneEvent::Reply {
                root,
                text,
                files,
                unfurl,
                remind,
                to_channel,
            } => {
                if let Some(channel) = thread_channel {
                    let send = Outgoing {
                        channel,
                        root: root.clone(),
                        text,
                        files,
                        unfurl: *unfurl,
                        remind: *remind,
                        burn: false,
                        priority: None,
                    };
                    self.send_post(&send, cx);
                    if let Some(name) = to_channel {
                        self.also_reply_to(name, &send, cx);
                    }
                }
            }
            RightPaneEvent::Typing(root) => {
                if let Some(channel_id) = thread_channel
                    && settings::get(cx).send_typing
                {
                    self.send(Command::Typing {
                        channel_id,
                        parent_id: root.to_string(),
                    });
                }
            }
            RightPaneEvent::ToggleFollow { root, following } => {
                self.with_live(|live| live.follow_thread(root, *following))
            }
            RightPaneEvent::LoadOlderReplies(root) => {
                self.with_live(|live| live.load_older_replies(root))
            }
            RightPaneEvent::RetryThread(root) => self.with_live(|live| live.retry_thread(root)),
            RightPaneEvent::SearchMore => {
                if let Some(model) = self.live_mut().and_then(Live::search_more) {
                    pane.update(cx, |pane, cx| pane.set_search(model, window, cx));
                }
            }
            RightPaneEvent::Close
            | RightPaneEvent::ToggleExpand
            | RightPaneEvent::Search(_)
            | RightPaneEvent::SearchMine
            | RightPaneEvent::SearchScope { .. }
            | RightPaneEvent::SearchDay { .. }
            | RightPaneEvent::SaveMentionList { .. }
            | RightPaneEvent::SaveResults(_)
            | RightPaneEvent::PopOut(_)
            | RightPaneEvent::PopOutListing(_)
            | RightPaneEvent::ContinueInChannel { .. }
            | RightPaneEvent::SetSaved { .. }
            | RightPaneEvent::SetPinned { .. }
            | RightPaneEvent::OpenPinned(_)
            | RightPaneEvent::RestoreVersion { .. }
            | RightPaneEvent::OpenChannelFiles(_)
            | RightPaneEvent::OpenChannelNotifications(_)
            | RightPaneEvent::AddMembers(_)
            | RightPaneEvent::EditChannel(..)
            | RightPaneEvent::ChannelTask(..)
            | RightPaneEvent::RemoveMember { .. }
            | RightPaneEvent::Mention(_)
            | RightPaneEvent::ToggleFavorite { .. }
            | RightPaneEvent::ToggleMute { .. }
            | RightPaneEvent::Jump { .. }
            | RightPaneEvent::Leave(_)
            | RightPaneEvent::Schedule { .. }
            | RightPaneEvent::OpenThread(_)
            | RightPaneEvent::Back => self.own_pane_event(pane, event, window, cx),
        }
    }
}
